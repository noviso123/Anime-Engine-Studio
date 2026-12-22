//! Destruição total do cenário (item 10A): prédios com integridade
//! por andar, colapso em cadeia por perda de apoio, escombros com
//! física própria (gravidade, rotação, quique, atrito, empilhamento
//! simples e dormência), postes/carros destrutíveis e crateras.
//!
//! Tudo determinístico (Rng com seed fixa): o mesmo roteiro gera o
//! mesmo desabamento, e seek para trás reconstrói o mundo intacto.

use anime_core::{Color, Rng, Vec2, GRAVITY};

/// Parâmetros vindos dos presets de catálogo (`buildings` e
/// `destruction_physics`). O padrão reproduz a cidade histórica.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DestructionParams {
    /// Escala de altura dos prédios (preset `buildings`: campo h).
    pub building_height_scale: f32,
    /// Escala de largura dos prédios (preset `buildings`: campo w).
    pub building_width_scale: f32,
    /// Resistência: >1 aguenta mais dano por andar.
    pub toughness: f32,
    /// Multiplicador de força das explosões (preset: campo f).
    pub force_scale: f32,
    /// Multiplicador da quantidade de escombros (preset: campo deb).
    pub debris_scale: f32,
    /// Multiplicador do tremor de câmera (preset: campo sh).
    pub shake_scale: f32,
}

impl Default for DestructionParams {
    fn default() -> Self {
        Self {
            building_height_scale: 1.0,
            building_width_scale: 1.0,
            toughness: 1.0,
            force_scale: 1.0,
            debris_scale: 1.0,
            shake_scale: 1.0,
        }
    }
}

impl DestructionParams {
    pub fn sanitized(self) -> Self {
        Self {
            building_height_scale: self.building_height_scale.clamp(0.5, 2.2),
            building_width_scale: self.building_width_scale.clamp(0.5, 2.0),
            toughness: self.toughness.clamp(0.25, 4.0),
            force_scale: self.force_scale.clamp(0.1, 4.0),
            debris_scale: self.debris_scale.clamp(0.25, 3.0),
            shake_scale: self.shake_scale.clamp(0.0, 3.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropKind {
    Lamp,
    Car,
}

/// Poste ou carro da rua: integridade própria, entorta/amassa e cai.
#[derive(Debug, Clone)]
pub struct StreetProp {
    pub kind: PropKind,
    /// Centro da base no chão (coordenadas do mundo).
    pub x: f32,
    pub integrity: f32,
    /// Inclinação atual (rad); poste caído chega a ~±1.45.
    pub tilt: f32,
    pub tilt_vel: f32,
    pub color: Color,
    pub seed: u32,
}

impl StreetProp {
    pub fn destroyed(&self) -> bool {
        self.integrity <= 0.0
    }
    pub fn height(&self) -> f32 {
        match self.kind {
            PropKind::Lamp => 122.0,
            PropKind::Car => 46.0,
        }
    }
    pub fn half_width(&self) -> f32 {
        match self.kind {
            PropKind::Lamp => 8.0,
            PropKind::Car => 48.0,
        }
    }
}

/// Um andar do prédio. `integrity` 1 = intacto, 0 = destruído
/// (vira escombro e some da fachada, deixando o buraco).
#[derive(Debug, Clone, Copy)]
pub struct Floor {
    pub integrity: f32,
}

#[derive(Debug, Clone)]
pub struct Building {
    /// Borda esquerda e largura (coordenadas do mundo).
    pub x: f32,
    pub width: f32,
    pub floor_height: f32,
    /// Andares de baixo para cima (índice 0 = térreo).
    pub floors: Vec<Floor>,
    pub color: Color,
    pub seed: u32,
    /// Inclinação acumulada por dano assimétrico (rad, visual+estresse).
    pub lean: f32,
    pub standing: bool,
}

impl Building {
    pub fn height(&self) -> f32 {
        self.floor_height * self.floors.len() as f32
    }
    pub fn center_x(&self) -> f32 {
        self.x + self.width * 0.5
    }
    /// Integridade média dos andares (0..=1).
    pub fn integrity(&self) -> f32 {
        if self.floors.is_empty() {
            return 0.0;
        }
        self.floors.iter().map(|f| f.integrity).sum::<f32>() / self.floors.len() as f32
    }
    pub fn destroyed_floors(&self) -> usize {
        self.floors.iter().filter(|f| f.integrity <= 0.0).count()
    }
    /// Apoio de um andar: integridade média de tudo abaixo dele.
    fn support_below(&self, floor: usize) -> f32 {
        if floor == 0 {
            return 1.0;
        }
        let below = &self.floors[..floor];
        below.iter().map(|f| f.integrity).sum::<f32>() / below.len() as f32
    }
}

/// Pedaço de escombro: corpo rígido simples com massa proporcional
/// ao tamanho, rotação, quique amortecido e dormência no chão/pilha.
#[derive(Debug, Clone)]
pub struct Debris {
    pub pos: Vec2,
    pub vel: Vec2,
    /// Profundidade no mundo 3D (rodada 31): negativo = fundo
    /// (prédios), positivo = frente (rua/câmera). O escombro
    /// voa, quica e assenta também em z, não é só desenho.
    pub z: f32,
    pub vel_z: f32,
    pub angle: f32,
    pub ang_vel: f32,
    pub size: Vec2,
    pub color: Color,
    pub resting: bool,
    pub glass: bool,
}

impl Debris {
    pub fn mass(&self) -> f32 {
        (self.size.x * self.size.y / 900.0).max(0.05)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Crater {
    pub x: f32,
    pub radius: f32,
    pub depth: f32,
}

/// O que uma explosão/impacto fez — quem simula usa para poeira,
/// tremor e hitstop proporcionais, sem inventar efeito.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BlastReport {
    pub damage: f32,
    pub floors_destroyed: usize,
    pub buildings_collapsed: usize,
    pub props_destroyed: usize,
    pub debris_spawned: usize,
    pub crater_radius: f32,
}

impl BlastReport {
    pub fn any(&self) -> bool {
        self.damage > 0.001 || self.debris_spawned > 0 || self.crater_radius > 0.0
    }
    /// Tremor sugerido 0..=1 a partir do estrago real.
    pub fn trauma(&self) -> f32 {
        (0.25
            + self.damage * 0.35
            + self.buildings_collapsed as f32 * 0.45
            + self.crater_radius / 320.0)
            .clamp(0.0, 1.0)
    }
}

/// Evento pendente de desabamento (para poeira/tremor no instante
/// em que a estrutura cede, não só no instante da explosão).
#[derive(Debug, Clone, Copy)]
pub struct CollapseEvent {
    pub pos: Vec2,
    pub magnitude: f32,
}

const MAX_DEBRIS: usize = 420;

#[derive(Debug, Clone)]
pub struct DestructionWorld {
    pub buildings: Vec<Building>,
    pub props: Vec<StreetProp>,
    pub debris: Vec<Debris>,
    pub craters: Vec<Crater>,
    pub ground_y: f32,
    pub width: f32,
    pub scale: f32,
    pub params: DestructionParams,
    rng: Rng,
    pending: Vec<CollapseEvent>,
    pub total_collapsed: usize,
}

impl DestructionWorld {
    /// Cidade determinística cobrindo a tela e as bordas (o pan da
    /// câmera nunca revela vazio): prédios, postes e carros.
    pub fn new(width: f32, ground_y: f32, scale: f32, params: DestructionParams) -> Self {
        let params = params.sanitized();
        let s = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let mut buildings = Vec::new();
        let mut x = -260.0 * s;
        let mut idx = 0u32;
        while x < width + 280.0 * s {
            let bw = (88.0 + ((idx * 23) % 44) as f32) * params.building_width_scale * s;
            let target_h = (165.0 + ((idx * 53) % 165) as f32) * params.building_height_scale * s;
            let floor_height = 34.0 * s;
            let n_floors = ((target_h / floor_height).round() as usize).clamp(3, 16);
            buildings.push(Building {
                x,
                width: bw,
                floor_height,
                floors: vec![Floor { integrity: 1.0 }; n_floors],
                // Paleta de fachada variada (V3): tijolo, areia,
                // ardósia, verde-azulado, ameixa e grafite — a
                // rua deixa de ser um bloco azul único.
                color: match idx % 6 {
                    0 => Color::rgb(66, 72, 104),
                    1 => Color::rgb(104, 74, 78),
                    2 => Color::rgb(112, 96, 72),
                    3 => Color::rgb(62, 96, 102),
                    4 => Color::rgb(88, 76, 116),
                    _ => Color::rgb(76, 84, 96),
                },
                seed: idx,
                lean: 0.0,
                standing: true,
            });
            x += bw + (34.0 + ((idx * 17) % 30) as f32) * s;
            idx += 1;
        }
        let mut props = Vec::new();
        let car_colors = [
            Color::rgb(185, 42, 42),
            Color::rgb(42, 105, 185),
            Color::rgb(210, 175, 45),
        ];
        let mut lx = -180.0 * s;
        let mut cidx = 0u32;
        while lx < width + 220.0 * s {
            props.push(StreetProp {
                kind: PropKind::Lamp,
                x: lx,
                integrity: 1.0,
                tilt: 0.0,
                tilt_vel: 0.0,
                color: Color::rgb(35, 38, 52),
                seed: cidx,
            });
            props.push(StreetProp {
                kind: PropKind::Car,
                x: lx + 168.0 * s,
                integrity: 1.0,
                tilt: 0.0,
                tilt_vel: 0.0,
                color: car_colors[(cidx % 3) as usize],
                seed: cidx,
            });
            lx += 360.0 * s;
            cidx += 1;
        }
        Self {
            buildings,
            props,
            debris: Vec::new(),
            craters: Vec::new(),
            ground_y,
            width,
            scale: s,
            params,
            rng: Rng::new(0xDE57_2026),
            pending: Vec::new(),
            total_collapsed: 0,
        }
    }

    /// Integridade geral da cidade (prédios de pé + props), 0..=1.
    pub fn city_integrity(&self) -> f32 {
        let b: f32 = self
            .buildings
            .iter()
            .map(|b| if b.standing { b.integrity() } else { 0.0 })
            .sum();
        let p: f32 = self.props.iter().map(|p| p.integrity).sum();
        let n = (self.buildings.len() + self.props.len()) as f32;
        if n <= 0.0 {
            1.0
        } else {
            ((b + p) / n).clamp(0.0, 1.0)
        }
    }

    pub fn standing_buildings(&self) -> usize {
        self.buildings.iter().filter(|b| b.standing).count()
    }

    pub fn take_pending_collapses(&mut self) -> Vec<CollapseEvent> {
        std::mem::take(&mut self.pending)
    }

    fn spawn_debris(&mut self, pos: Vec2, vel: Vec2, size: Vec2, color: Color, glass: bool) {
        if self.debris.len() >= MAX_DEBRIS {
            // Recicla o escombro parado mais antigo: teto de performance
            // sem sumir com o que ainda está voando.
            if let Some(i) = self.debris.iter().position(|d| d.resting) {
                self.debris.remove(i);
            } else {
                return;
            }
        }
        let ang_vel = self.rng.range(-4.5, 4.5);
        let angle = self.rng.range(0.0, std::f32::consts::TAU);
        // Nasce no plano dos prédios e a explosão joga parte
        // para a frente (rua) e parte para o fundo.
        let z = self.rng.range(-300.0, -120.0);
        let vel_z = self.rng.range(-90.0, 260.0);
        self.debris.push(Debris {
            pos,
            vel,
            z,
            vel_z,
            angle,
            ang_vel,
            size,
            color,
            resting: false,
            glass,
        });
    }

    /// Explosão/onda de choque: dano com queda pela distância em cada
    /// andar, prop e escombro existente (impulso radial), cratera se
    /// o centro estiver perto do chão. `force` 1.0 ≈ derruba andares
    /// próximos; 2.5+ derruba prédio inteiro no centro.
    pub fn apply_blast(&mut self, center: Vec2, radius: f32, force: f32) -> BlastReport {
        let mut report = BlastReport::default();
        if !center.x.is_finite() || !center.y.is_finite() || radius <= 0.0 || force <= 0.0 {
            return report;
        }
        let radius = radius.clamp(10.0, 2400.0);
        let force = (force * self.params.force_scale).clamp(0.0, 12.0);
        let s = self.scale;
        let before_debris = self.debris.len();

        // Prédios: dano por andar conforme a distância do centro dele.
        let mut to_collapse: Vec<usize> = Vec::new();
        for (bi, b) in self.buildings.iter_mut().enumerate() {
            if !b.standing {
                continue;
            }
            let mut building_damage = 0.0f32;
            let bcx = b.center_x();
            let fh = b.floor_height;
            for (fi, floor) in b.floors.iter_mut().enumerate() {
                if floor.integrity <= 0.0 {
                    continue;
                }
                let fy = self.ground_y - (fi as f32 + 0.5) * fh;
                let d = Vec2::new(bcx, fy).distance(center);
                if d > radius {
                    continue;
                }
                let falloff = 1.0 - d / radius;
                let dmg = force * falloff * falloff * 1.35 / self.params.toughness;
                let applied = dmg.min(floor.integrity);
                floor.integrity = (floor.integrity - dmg).max(0.0);
                building_damage += applied;
                if floor.integrity <= 0.0 {
                    report.floors_destroyed += 1;
                }
            }
            if building_damage > 0.0 {
                report.damage += building_damage;
                // Dano assimétrico inclina o prédio para longe do centro.
                let dir = if b.center_x() >= center.x { 1.0 } else { -1.0 };
                b.lean = (b.lean + dir * building_damage * 0.012).clamp(-0.16, 0.16);
                if b.floors.first().map(|f| f.integrity).unwrap_or(0.0) <= 0.0
                    || b.integrity() < 0.22
                {
                    to_collapse.push(bi);
                }
            }
        }
        for bi in to_collapse {
            if self.collapse_building(bi, center) {
                report.buildings_collapsed += 1;
            }
        }

        // Escombros dos andares destruídos sem colapso total.
        if report.floors_destroyed > 0 && report.buildings_collapsed == 0 {
            let n = ((report.floors_destroyed as f32 * 5.0 * self.params.debris_scale).round()
                as usize)
                .clamp(2, 40);
            for _ in 0..n {
                let a = self.rng.range(0.0, std::f32::consts::TAU);
                let sp = self.rng.range(120.0, 520.0) * s * (0.5 + force * 0.35);
                let size = Vec2::new(
                    self.rng.range(10.0, 34.0) * s,
                    self.rng.range(8.0, 22.0) * s,
                );
                let glass = self.rng.next_f32() < 0.25;
                let color = if glass {
                    Color::rgba(170, 215, 255, 210)
                } else {
                    Color::rgb(52, 58, 82)
                };
                self.spawn_debris(
                    center,
                    Vec2::new(a.cos() * sp, a.sin() * sp - 160.0 * s),
                    size,
                    color,
                    glass,
                );
            }
        }

        // Props da rua.
        for p in self.props.iter_mut() {
            if p.destroyed() {
                continue;
            }
            let pc = Vec2::new(p.x, self.ground_y - p.height() * s * 0.5);
            let d = pc.distance(center);
            if d > radius {
                continue;
            }
            let falloff = 1.0 - d / radius;
            let dmg = force * falloff * 1.6 / self.params.toughness;
            let was = p.integrity;
            p.integrity = (p.integrity - dmg).max(0.0);
            report.damage += (was - p.integrity) * 0.5;
            let dir = if p.x >= center.x { 1.0 } else { -1.0 };
            p.tilt_vel += dir * force * falloff * 2.2;
            if p.destroyed() && was > 0.0 {
                report.props_destroyed += 1;
            }
        }

        // Impulso radial nos escombros já existentes (onda de choque).
        for d in self.debris.iter_mut() {
            let delta = d.pos - center;
            let dist = delta.length().max(1.0);
            if dist < radius {
                let impulse = force * (1.0 - dist / radius) * 620.0 * s / d.mass().sqrt();
                d.vel += delta * (impulse / dist);
                d.vel.y -= impulse * 0.35;
                // Onda de choque também empurra em profundidade:
                // escombro vem para a rua (frente) ao explodir.
                d.vel_z += impulse * 0.45;
                d.ang_vel += self.rng.range(-3.0, 3.0) * force;
                d.resting = false;
            }
        }

        // Cratera: só explosão perto do chão escava o asfalto.
        let ground_dist = (self.ground_y - center.y).abs();
        if ground_dist < radius * 0.55 && force >= 0.8 {
            let cr = (radius * 0.26 * (0.6 + force * 0.3)).clamp(26.0 * s, 190.0 * s);
            self.add_crater(center.x, cr, (cr * 0.16).clamp(6.0 * s, 30.0 * s));
            report.crater_radius = cr;
        }

        report.debris_spawned = self.debris.len().saturating_sub(before_debris);
        report
    }

    /// Impacto localizado (soco/chute/corpo arremessado): raio curto,
    /// sem cratera salvo força extrema no chão.
    pub fn apply_impact(&mut self, point: Vec2, force: f32, dir_x: f32) -> BlastReport {
        let center = point + Vec2::new(dir_x.signum() * 30.0 * self.scale, 0.0);
        self.apply_blast(center, 150.0 * self.scale, force)
    }

    /// Derruba o prédio de pé mais perto de `x` (evento collapse).
    pub fn collapse_nearest(&mut self, x: f32) -> BlastReport {
        let mut report = BlastReport::default();
        let target = self
            .buildings
            .iter()
            .enumerate()
            .filter(|(_, b)| b.standing)
            .min_by(|(_, a), (_, b)| {
                (a.center_x() - x)
                    .abs()
                    .partial_cmp(&(b.center_x() - x).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i);
        if let Some(bi) = target {
            let cx = self.buildings[bi].center_x();
            report.floors_destroyed = self.buildings[bi]
                .floors
                .iter()
                .filter(|f| f.integrity > 0.0)
                .count();
            report.damage = self.buildings[bi].integrity() * report.floors_destroyed as f32;
            if self.collapse_building(bi, Vec2::new(cx, self.ground_y)) {
                report.buildings_collapsed = 1;
            }
        }
        report
    }

    /// Transforma o prédio inteiro em escombros físicos: cada andar
    /// restante vira blocos que caem com a inclinação do prédio.
    fn collapse_building(&mut self, bi: usize, cause: Vec2) -> bool {
        if bi >= self.buildings.len() || !self.buildings[bi].standing {
            return false;
        }
        let b = self.buildings[bi].clone();
        self.buildings[bi].standing = false;
        for f in self.buildings[bi].floors.iter_mut() {
            f.integrity = 0.0;
        }
        self.total_collapsed += 1;
        let s = self.scale;
        let fall_dir = if b.lean.abs() > 0.01 {
            b.lean.signum()
        } else if b.center_x() >= cause.x {
            1.0
        } else {
            -1.0
        };
        let chunks_per_floor = ((3.0 * self.params.debris_scale).round() as usize).clamp(2, 7);
        for (fi, floor) in b.floors.iter().enumerate() {
            if floor.integrity <= 0.0 {
                continue;
            }
            let fy = self.ground_y - (fi as f32 + 0.5) * b.floor_height;
            for c in 0..chunks_per_floor {
                let fx = b.x + b.width * (c as f32 + 0.5) / chunks_per_floor as f32;
                // Andares altos caem mais longe na direção da inclinação.
                let vx = fall_dir * (30.0 + fi as f32 * 26.0) * s + self.rng.range(-45.0, 45.0) * s;
                let vy = self.rng.range(-30.0, 40.0) * s;
                let size = Vec2::new(
                    (b.width / chunks_per_floor as f32) * self.rng.range(0.55, 0.95),
                    b.floor_height * self.rng.range(0.45, 0.85),
                );
                let glass = self.rng.next_f32() < 0.18;
                let color = if glass {
                    Color::rgba(170, 215, 255, 210)
                } else {
                    b.color.lighten(self.rng.range(0.0, 0.25))
                };
                self.spawn_debris(Vec2::new(fx, fy), Vec2::new(vx, vy), size, color, glass);
            }
        }
        self.pending.push(CollapseEvent {
            pos: Vec2::new(b.center_x(), self.ground_y),
            magnitude: (b.height() / (330.0 * s)).clamp(0.4, 1.4),
        });
        true
    }

    pub fn add_crater(&mut self, x: f32, radius: f32, depth: f32) {
        // Crateras sobrepostas fundem na maior (sem empilhar desenho).
        for c in self.craters.iter_mut() {
            if (c.x - x).abs() < c.radius.max(radius) * 0.7 {
                c.radius = c.radius.max(radius);
                c.depth = c.depth.max(depth);
                return;
            }
        }
        self.craters.push(Crater { x, radius, depth });
    }

    /// Altura do chão efetiva em `x`: cratera afunda, pilha de
    /// escombro parado levanta (para escombro empilhar de verdade).
    fn ground_height_at(&self, x: f32, ignore: Option<usize>) -> f32 {
        let mut gy = self.ground_y;
        for c in &self.craters {
            let d = (x - c.x).abs();
            if d < c.radius {
                let t = 1.0 - d / c.radius;
                gy += c.depth * t * t;
            }
        }
        for (i, d) in self.debris.iter().enumerate() {
            if Some(i) == ignore || !d.resting {
                continue;
            }
            if (d.pos.x - x).abs() < d.size.x * 0.5 {
                gy = gy.min(d.pos.y - d.size.y * 0.5);
            }
        }
        gy
    }

    /// Avança a física do cenário: estresse estrutural (andar sem
    /// apoio racha e cede em cadeia), props tombando e escombros.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let steps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 64);
        let h = dt / steps as f32;
        for _ in 0..steps {
            self.step_once(h);
        }
        self.trim_settled_debris();
    }

    /// Bug 9: escombro assentado não acumula sem leitura na
    /// cena. Acima do teto visual, os menores assentados são
    /// recolhidos (determinístico); voando nunca some.
    fn trim_settled_debris(&mut self) {
        const VISUAL_CAP: usize = 260;
        while self.debris.len() > VISUAL_CAP {
            let victim = self
                .debris
                .iter()
                .enumerate()
                .filter(|(_, d)| d.resting)
                .min_by(|(_, a), (_, b)| {
                    (a.size.x * a.size.y)
                        .partial_cmp(&(b.size.x * b.size.y))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i);
            match victim {
                Some(i) => {
                    self.debris.remove(i);
                }
                None => break,
            }
        }
    }

    fn step_once(&mut self, dt: f32) {
        let s = self.scale;
        // Estresse: andar com apoio fraco sofre dano contínuo; quando
        // o térreo cede, o prédio inteiro desaba (cadeia completa).
        let mut collapse: Vec<usize> = Vec::new();
        for (bi, b) in self.buildings.iter_mut().enumerate() {
            if !b.standing {
                continue;
            }
            let mut stressed = false;
            for fi in 1..b.floors.len() {
                if b.floors[fi].integrity <= 0.0 {
                    continue;
                }
                let support = b.support_below(fi);
                if support < 0.45 {
                    let rate = (0.45 - support) * 1.9 / self.params.toughness;
                    b.floors[fi].integrity = (b.floors[fi].integrity - rate * dt).max(0.0);
                    stressed = true;
                }
            }
            if stressed {
                b.lean = (b.lean + b.lean.signum().max(0.2) * 0.02 * dt).clamp(-0.16, 0.16);
            }
            let ground_floor = b.floors.first().map(|f| f.integrity).unwrap_or(0.0);
            if ground_floor <= 0.0 || b.integrity() < 0.18 {
                collapse.push(bi);
            }
        }
        for bi in collapse {
            let cx = self.buildings[bi].center_x();
            self.collapse_building(bi, Vec2::new(cx, self.ground_y));
        }

        // Props: poste destruído tomba até o chão; carro amassado
        // inclina um pouco e para (suspensão cede).
        for p in self.props.iter_mut() {
            let target = if p.destroyed() {
                match p.kind {
                    PropKind::Lamp => 1.45 * if p.tilt_vel < 0.0 { -1.0 } else { 1.0 },
                    PropKind::Car => 0.14 * if p.tilt_vel < 0.0 { -1.0 } else { 1.0 },
                }
            } else if p.integrity < 0.6 {
                0.10 * (1.0 - p.integrity) * if p.tilt_vel < 0.0 { -1.0 } else { 1.0 }
            } else {
                0.0
            };
            // Mola amortecida rumo ao alvo + impulso inicial do dano.
            let acc = (target - p.tilt) * 7.0 - p.tilt_vel * 3.2;
            p.tilt_vel += acc * dt;
            p.tilt += p.tilt_vel * dt;
        }

        // Escombros: gravidade, quique, atrito, rotação e dormência.
        let n = self.debris.len();
        for i in 0..n {
            if self.debris[i].resting {
                continue;
            }
            let ground = self.ground_height_at(self.debris[i].pos.x, Some(i));
            let d = &mut self.debris[i];
            d.vel.y = (d.vel.y + GRAVITY * s * dt).min(1600.0 * s);
            d.vel.x *= (-0.25 * dt).exp();
            d.vel_z *= (-0.35 * dt).exp();
            d.pos += d.vel * dt;
            d.z = (d.z + d.vel_z * dt).clamp(-430.0, 280.0);
            d.angle += d.ang_vel * dt;
            let half_h = d.size.y * 0.5;
            if d.pos.y + half_h >= ground {
                d.pos.y = ground - half_h;
                if d.vel.y > 190.0 * s {
                    // Quique amortecido; vidro quica menos e gira mais.
                    let rest = if d.glass { 0.16 } else { 0.34 };
                    d.vel.y = -d.vel.y * rest;
                    d.vel.x *= 0.72;
                    d.vel_z *= 0.6;
                    d.ang_vel *= 0.55;
                } else {
                    d.vel.y = 0.0;
                    d.vel.x *= (-9.0 * dt).exp();
                    d.vel_z *= (-9.0 * dt).exp();
                    d.ang_vel *= (-9.0 * dt).exp();
                    // Assenta no ângulo reto mais próximo (bloco no chão).
                    let quarter = std::f32::consts::FRAC_PI_2;
                    let snapped = (d.angle / quarter).round() * quarter;
                    d.angle += (snapped - d.angle) * (1.0 - (-10.0 * dt).exp());
                    if d.vel.x.abs() < 9.0 * s && d.vel_z.abs() < 9.0 * s && d.ang_vel.abs() < 0.25
                    {
                        d.vel = Vec2::ZERO;
                        d.vel_z = 0.0;
                        d.ang_vel = 0.0;
                        d.resting = true;
                    }
                }
            }
            // Paredes do mundo: escombro não some da cena.
            let min_x = -320.0 * s;
            let max_x = self.width + 320.0 * s;
            if d.pos.x < min_x {
                d.pos.x = min_x;
                d.vel.x = d.vel.x.abs() * 0.4;
            } else if d.pos.x > max_x {
                d.pos.x = max_x;
                d.vel.x = -d.vel.x.abs() * 0.4;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> DestructionWorld {
        DestructionWorld::new(1280.0, 576.0, 1.0, DestructionParams::default())
    }

    #[test]
    fn cidade_comeca_inteira_e_deterministica() {
        let a = world();
        let b = world();
        assert!(a.buildings.len() >= 7, "prédios: {}", a.buildings.len());
        assert!(a.props.iter().any(|p| p.kind == PropKind::Car));
        assert!(a.props.iter().any(|p| p.kind == PropKind::Lamp));
        assert!((a.city_integrity() - 1.0).abs() < 1e-6);
        assert_eq!(a.buildings.len(), b.buildings.len());
        assert_eq!(a.buildings[3].x, b.buildings[3].x);
        assert_eq!(a.buildings[3].floors.len(), b.buildings[3].floors.len());
    }

    #[test]
    fn explosao_fraca_rachadura_forte_derruba_predio() {
        let mut w = world();
        let cx = w.buildings[4].center_x();
        // Soco localizado: dano, mas prédio continua de pé.
        let r = w.apply_impact(Vec2::new(cx, 520.0), 0.4, 1.0);
        assert!(r.damage > 0.0, "impacto sem dano: {r:?}");
        assert_eq!(r.buildings_collapsed, 0);
        assert!(w.buildings[4].standing);
        assert!(w.buildings[4].integrity() < 1.0);
        // Explosão forte no térreo: desaba e vira escombro físico.
        let before = w.standing_buildings();
        let r = w.apply_blast(Vec2::new(cx, 540.0), 340.0, 3.2);
        assert!(r.buildings_collapsed >= 1, "não desabou: {r:?}");
        assert!(w.standing_buildings() < before);
        assert!(w.debris.len() >= 12, "escombros: {}", w.debris.len());
        assert!(r.crater_radius > 0.0, "explosão no chão sem cratera");
        assert!(w.city_integrity() < 0.95);
    }

    #[test]
    fn colapso_em_cadeia_por_perda_de_apoio() {
        let mut w = world();
        // Destrói só o térreo+1º andar "na mão": o resto tem de ceder
        // pelo estresse, sem nova explosão.
        let bi = 4;
        w.buildings[bi].floors[0].integrity = 0.02;
        w.buildings[bi].floors[1].integrity = 0.05;
        for _ in 0..(24 * 6) {
            w.step(1.0 / 24.0);
            if !w.buildings[bi].standing {
                break;
            }
        }
        assert!(!w.buildings[bi].standing, "cadeia não desabou");
        assert!(!w.debris.is_empty());
        assert!(!w.take_pending_collapses().is_empty() || w.total_collapsed >= 1);
    }

    #[test]
    fn escombro_cai_quica_e_dorme_na_pilha() {
        let mut w = world();
        let cx = w.buildings[5].center_x();
        w.collapse_nearest(cx);
        assert!(w.debris.len() >= 12);
        let top_before = w.debris.iter().map(|d| d.pos.y).fold(f32::MAX, f32::min);
        for _ in 0..(24 * 8) {
            w.step(1.0 / 24.0);
        }
        let resting = w.debris.iter().filter(|d| d.resting).count();
        assert!(
            resting >= w.debris.len() * 3 / 4,
            "só {resting}/{} dormiram",
            w.debris.len()
        );
        assert!(
            w.debris.iter().all(|d| d.pos.y <= 576.0 + 1.0),
            "escombro sob o chão"
        );
        let top_after = w.debris.iter().map(|d| d.pos.y).fold(f32::MAX, f32::min);
        assert!(top_after > top_before, "escombro não caiu");
        // Pilha: algum escombro parou acima do nível do chão.
        assert!(
            w.debris
                .iter()
                .any(|d| d.resting && d.pos.y < 576.0 - d.size.y - 2.0),
            "nenhum escombro empilhado"
        );
    }

    #[test]
    fn poste_e_carro_destrutiveis_e_cratera_funde() {
        let mut w = world();
        let lamp_x = w.props.iter().find(|p| p.kind == PropKind::Lamp).unwrap().x;
        let r = w.apply_blast(Vec2::new(lamp_x, 520.0), 260.0, 2.6);
        assert!(r.props_destroyed >= 1, "nenhum prop destruído: {r:?}");
        for _ in 0..(24 * 4) {
            w.step(1.0 / 24.0);
        }
        let lamp = w.props.iter().find(|p| p.x == lamp_x).unwrap();
        assert!(lamp.destroyed());
        assert!(
            lamp.tilt.abs() > 0.9,
            "poste não tombou: tilt={}",
            lamp.tilt
        );
        // Crateras sobrepostas fundem; longe, nova cratera.
        let n = w.craters.len();
        w.add_crater(640.0, 90.0, 14.0);
        w.add_crater(660.0, 70.0, 10.0);
        assert_eq!(w.craters.len(), n + 1);
        w.add_crater(1100.0, 80.0, 12.0);
        assert_eq!(w.craters.len(), n + 2);
    }

    #[test]
    fn destruicao_total_e_params_do_preset() {
        // Preset resistente aguenta o que derruba o padrão.
        let tough = DestructionParams {
            toughness: 3.5,
            ..Default::default()
        };
        let mut w = DestructionWorld::new(1280.0, 576.0, 1.0, tough);
        let cx = w.buildings[4].center_x();
        let r = w.apply_blast(Vec2::new(cx, 540.0), 300.0, 1.6);
        assert_eq!(r.buildings_collapsed, 0, "prédio resistente caiu fácil");
        // Destruição total: explosões em sequência zeram a cidade.
        let mut w = world();
        for x in [80.0, 360.0, 640.0, 920.0, 1200.0] {
            w.apply_blast(Vec2::new(x, 500.0), 460.0, 4.5);
            for _ in 0..24 {
                w.step(1.0 / 24.0);
            }
        }
        assert_eq!(w.standing_buildings(), 0, "sobrou prédio de pé");
        assert!(
            w.city_integrity() < 0.12,
            "integridade {}",
            w.city_integrity()
        );
        assert!(w.debris.len() <= MAX_DEBRIS);
    }

    #[test]
    fn escombro_assentado_tem_teto_visual() {
        // Bug 9: pilha assentada acima do teto é recolhida aos
        // menores; escombro voando nunca some.
        let mut w = world();
        for i in 0..320 {
            w.debris.push(Debris {
                pos: Vec2::new(100.0 + i as f32, if i % 10 == 0 { 180.0 } else { 560.0 }),
                vel: Vec2::ZERO,
                z: -200.0,
                vel_z: 0.0,
                angle: 0.0,
                ang_vel: 0.0,
                size: Vec2::new(6.0 + (i % 20) as f32, 6.0),
                color: Color::rgb(120, 110, 100),
                resting: i % 10 != 0,
                glass: false,
            });
        }
        let flying = w.debris.iter().filter(|d| !d.resting).count();
        w.step(1.0 / 24.0);
        assert!(w.debris.len() <= 260, "restaram {}", w.debris.len());
        assert_eq!(w.debris.iter().filter(|d| !d.resting).count(), flying);
    }

    #[test]
    fn escombro_voa_e_assenta_em_profundidade_3d() {
        // Rodada 31: destruição 3D — escombro nasce no plano dos
        // prédios (z fundo), a explosão joga parte para a rua
        // (z frente) e tudo assenta com z espalhado, não chapado.
        let mut w = world();
        let cx = w.buildings[3].center_x();
        w.apply_blast(Vec2::new(cx, 420.0), 340.0, 3.2);
        assert!(!w.debris.is_empty(), "sem escombro");
        assert!(w.debris.iter().all(|d| d.z < -80.0), "nasce no fundo");
        for _ in 0..24 * 6 {
            w.step(1.0 / 24.0);
        }
        let zmin = w.debris.iter().map(|d| d.z).fold(f32::MAX, f32::min);
        let zmax = w.debris.iter().map(|d| d.z).fold(f32::MIN, f32::max);
        assert!(zmax - zmin > 120.0, "espalhou em z: {zmin}..{zmax}");
        assert!(zmax > -60.0, "parte chegou à rua: zmax {zmax}");
        assert!(w.debris.iter().all(|d| d.z >= -430.0 && d.z <= 280.0));
    }

    #[test]
    fn blast_invalido_nao_faz_nada() {
        let mut w = world();
        assert!(!w.apply_blast(Vec2::new(f32::NAN, 0.0), 300.0, 3.0).any());
        assert!(!w.apply_blast(Vec2::new(640.0, 500.0), 0.0, 3.0).any());
        assert!(!w.apply_blast(Vec2::new(640.0, 500.0), 300.0, 0.0).any());
        assert!((w.city_integrity() - 1.0).abs() < 1e-6);
    }
}
