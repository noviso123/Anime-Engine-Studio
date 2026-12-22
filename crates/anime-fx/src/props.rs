//! Objetos de rua vivos (P5 do mapa de física): hidrante com
//! jato de água que empurra gente e objeto, semáforo que cicla
//! verde/amarelo/vermelho, poste de luz com cone que pisca
//! quando danificado, placa que gira no poste, lixeira que
//! tomba e espalha lixo e árvore que balança, solta folha e
//! cai. Tudo com integridade própria: golpe/explosão fere,
//! inclina, quebra e derruba — nada é cenário morto.
//! Determinístico: mesmo passo de tempo, mesma trajetória;
//! seek para trás reconstrói.

use anime_core::{Color, Vec2};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreetObjectKind {
    Hydrant,
    TrafficLight,
    StreetLamp,
    Sign,
    TrashCan,
    Tree,
}

impl StreetObjectKind {
    /// Altura em px do roteiro (antes da escala).
    pub fn height(self) -> f32 {
        match self {
            StreetObjectKind::Hydrant => 78.0,
            StreetObjectKind::TrafficLight => 258.0,
            StreetObjectKind::StreetLamp => 306.0,
            StreetObjectKind::Sign => 176.0,
            StreetObjectKind::TrashCan => 92.0,
            StreetObjectKind::Tree => 336.0,
        }
    }
    /// Dano para quebrar (integridade 1): árvore aguenta mais
    /// que lixeira; chute (0,9) quebra lixeira/placa de uma vez,
    /// soco (0,45) só fere os duros.
    fn toughness(self) -> f32 {
        match self {
            StreetObjectKind::Hydrant => 0.85,
            StreetObjectKind::TrafficLight => 1.25,
            StreetObjectKind::StreetLamp => 1.05,
            StreetObjectKind::Sign => 0.62,
            StreetObjectKind::TrashCan => 0.48,
            StreetObjectKind::Tree => 1.65,
        }
    }
    /// Raio horizontal em que o golpe acerta.
    fn hit_radius(self) -> f32 {
        match self {
            StreetObjectKind::Tree => 86.0,
            StreetObjectKind::Hydrant | StreetObjectKind::TrashCan => 62.0,
            _ => 56.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrafficState {
    Green,
    Yellow,
    Red,
}

#[derive(Debug, Clone)]
struct Droplet {
    pos: Vec2,
    vel: Vec2,
    life: f32,
}

#[derive(Debug, Clone)]
struct Leaf {
    pos: Vec2,
    vel: Vec2,
    phase: f32,
    life: f32,
    tone: u8,
}

#[derive(Debug, Clone)]
pub struct StreetObject {
    pub kind: StreetObjectKind,
    /// Base no chão.
    pub x: f32,
    /// Direção que o objeto encara (+1 direita): jato do
    /// hidrante, braço do poste, queda ao quebrar.
    pub dir: f32,
    /// 1 inteiro; cai com dano, 0 quebra/derruba.
    pub integrity: f32,
    pub broken: bool,
    /// Inclinação atual (rad): dano inclina, quebrado tomba
    /// até deitar no chão com quique.
    pub angle: f32,
    ang_vel: f32,
    /// Hidrante: jato ligado. Poste: luz acesa.
    pub active: bool,
    /// Semáforo: tempo dentro do ciclo.
    pub traffic_t: f32,
    /// Placa: giro em torno do poste (rad) e velocidade.
    pub spin: f32,
    spin_vel: f32,
    /// Lixeira: quanto do lixo já espalhou (0..1).
    pub spill: f32,
    /// Árvore/placa: balanço extra após golpe/vento (decai).
    sway: f32,
    sway_vel: f32,
    pub seed: u32,
    emit_acc: f32,
    leaf_acc: f32,
}

impl StreetObject {
    pub fn traffic_state(&self) -> TrafficState {
        let t = self.traffic_t % 8.0;
        if t < 3.5 {
            TrafficState::Green
        } else if t < 4.5 {
            TrafficState::Yellow
        } else {
            TrafficState::Red
        }
    }
    /// Luz do poste acesa de verdade (ligada, inteira e sem
    /// piscar no instante `time`): dano faz piscar cada vez
    /// mais até apagar de vez ao quebrar.
    pub fn lamp_lit(&self, time: f32) -> bool {
        if self.kind != StreetObjectKind::StreetLamp || !self.active || self.broken {
            return false;
        }
        if self.integrity > 0.62 {
            return true;
        }
        let flicker = (time * 23.0 + self.seed as f32 * 7.0).sin()
            + (time * 7.3 + self.seed as f32).sin() * 0.6;
        flicker > (0.62 - self.integrity) * 2.4 - 0.5
    }
    /// Jato do hidrante: ligado pelo roteiro ou estourado
    /// (quebrado vira chafariz para cima, sem controle).
    pub fn jetting(&self) -> bool {
        self.kind == StreetObjectKind::Hydrant && (self.active || self.broken)
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PropReport {
    pub damage: f32,
    pub broken_now: bool,
    pub toggled: Option<StreetObjectKind>,
    pub pos: Option<Vec2>,
}

impl PropReport {
    pub fn any(&self) -> bool {
        self.damage > 0.01 || self.broken_now || self.toggled.is_some()
    }
}

const MAX_PROPS: usize = 10;
const MAX_DROPLETS: usize = 720;
const MAX_LEAVES: usize = 160;

#[derive(Debug, Clone)]
pub struct PropWorld {
    pub width: f32,
    pub ground_y: f32,
    pub scale: f32,
    pub props: Vec<StreetObject>,
    droplets: Vec<Droplet>,
    leaves: Vec<Leaf>,
    /// Vento do cenário (px/s): balança árvore/placa e carrega
    /// folha e gota.
    pub wind_x: f32,
    pub time: f32,
    next_seed: u32,
    rng: u32,
}

impl PropWorld {
    pub fn new(width: f32, ground_y: f32, scale: f32) -> Self {
        Self {
            width,
            ground_y,
            scale,
            props: Vec::new(),
            droplets: Vec::new(),
            leaves: Vec::new(),
            wind_x: 0.0,
            time: 0.0,
            next_seed: 0,
            rng: 0x9e37_79b9,
        }
    }

    fn rand(&mut self) -> f32 {
        // xorshift determinístico: mesma sequência em qualquer fps.
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn spawn(&mut self, kind: StreetObjectKind, x: f32, dir: f32) {
        if self.props.len() >= MAX_PROPS {
            self.props.remove(0);
        }
        let seed = self.next_seed;
        self.next_seed += 1;
        self.props.push(StreetObject {
            kind,
            x: x.clamp(
                30.0 * self.scale,
                (self.width - 30.0 * self.scale).max(31.0),
            ),
            dir: if dir < 0.0 { -1.0 } else { 1.0 },
            integrity: 1.0,
            broken: false,
            angle: 0.0,
            ang_vel: 0.0,
            active: kind == StreetObjectKind::StreetLamp,
            traffic_t: seed as f32 * 1.7,
            spin: 0.0,
            spin_vel: 0.0,
            spill: 0.0,
            sway: 0.0,
            sway_vel: 0.0,
            seed,
            emit_acc: 0.0,
            leaf_acc: 0.0,
        });
    }

    pub fn clear(&mut self) {
        self.props.clear();
        self.droplets.clear();
        self.leaves.clear();
    }

    pub fn droplet_count(&self) -> usize {
        self.droplets.len()
    }
    pub fn leaf_count(&self) -> usize {
        self.leaves.len()
    }

    /// Interage com o objeto mais perto de `near`: hidrante
    /// abre/fecha o jato, poste acende/apaga, semáforo avança
    /// o ciclo, placa gira, lixeira tomba (ou levanta) e
    /// árvore sacode soltando folha.
    pub fn toggle_nearest(&mut self, near: Vec2) -> PropReport {
        let mut report = PropReport::default();
        let Some(idx) = self
            .props
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                (a.x - near.x)
                    .abs()
                    .partial_cmp(&(b.x - near.x).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
        else {
            return report;
        };
        let s = self.scale;
        let kind = self.props[idx].kind;
        report.toggled = Some(kind);
        report.pos = Some(Vec2::new(
            self.props[idx].x,
            self.ground_y - kind.height() * 0.55 * s,
        ));
        match kind {
            StreetObjectKind::Hydrant => {
                if !self.props[idx].broken {
                    self.props[idx].active = !self.props[idx].active;
                }
            }
            StreetObjectKind::StreetLamp => {
                if !self.props[idx].broken {
                    self.props[idx].active = !self.props[idx].active;
                }
            }
            StreetObjectKind::TrafficLight => {
                // Avança para o próximo estado do ciclo.
                let t = self.props[idx].traffic_t % 8.0;
                let next = if t < 3.5 {
                    3.5
                } else if t < 4.5 {
                    4.5
                } else {
                    8.0
                };
                self.props[idx].traffic_t += next - t + 0.01;
            }
            StreetObjectKind::Sign => {
                let dir = self.props[idx].dir;
                self.props[idx].spin_vel += dir * 14.0;
            }
            StreetObjectKind::TrashCan => {
                let p = &mut self.props[idx];
                if p.angle.abs() > 0.6 {
                    // Levanta de volta (lixo espalhado fica).
                    p.angle = 0.0;
                    p.ang_vel = 0.0;
                    p.broken = false;
                    p.integrity = p.integrity.max(0.35);
                } else {
                    p.ang_vel += p.dir * 3.4;
                }
            }
            StreetObjectKind::Tree => {
                self.props[idx].sway_vel += 2.6 * self.props[idx].dir;
                self.shake_leaves(idx, 26);
            }
        }
        report
    }

    fn shake_leaves(&mut self, idx: usize, count: usize) {
        let s = self.scale;
        let (x, seed) = (self.props[idx].x, self.props[idx].seed);
        for i in 0..count {
            if self.leaves.len() >= MAX_LEAVES {
                break;
            }
            let a = self.rand() * std::f32::consts::TAU;
            let r = (30.0 + self.rand() * 95.0) * s;
            let (r1, r2, r3, r4, r5) = (
                self.rand(),
                self.rand(),
                self.rand(),
                self.rand(),
                self.rand(),
            );
            let ground = self.ground_y;
            self.leaves.push(Leaf {
                pos: Vec2::new(
                    x + a.cos() * r,
                    ground - (235.0 + r1 * 85.0) * s + a.sin() * r * 0.45,
                ),
                vel: Vec2::new((r2 - 0.5) * 90.0 * s, (20.0 + r3 * 50.0) * s),
                phase: r4 * std::f32::consts::TAU,
                life: 2.6 + r5 * 1.6,
                tone: ((seed as usize + i) % 3) as u8,
            });
        }
    }

    fn hurt(&mut self, idx: usize, damage: f32, dir: f32) -> PropReport {
        let s = self.scale;
        let mut report = PropReport::default();
        let kind = self.props[idx].kind;
        report.pos = Some(Vec2::new(
            self.props[idx].x,
            self.ground_y - kind.height() * 0.5 * s,
        ));
        if self.props[idx].broken {
            // Já caído: só empurra o entulho um pouco.
            self.props[idx].ang_vel += dir * damage * 0.5;
            return report;
        }
        let dealt = damage / kind.toughness();
        report.damage = dealt;
        let p = &mut self.props[idx];
        p.integrity = (p.integrity - dealt).max(0.0);
        p.sway_vel += dir * (1.2 + damage * 2.4);
        if kind == StreetObjectKind::Sign {
            p.spin_vel += dir * (6.0 + damage * 16.0);
        }
        if p.integrity <= 0.0 {
            p.broken = true;
            report.broken_now = true;
            // Tombando na direção do golpe, com velocidade
            // conforme a altura (árvore cai devagar e pesada).
            p.ang_vel = dir * (2.6 - (kind.height() / 336.0) * 1.1).max(1.2);
            if kind == StreetObjectKind::Hydrant {
                p.active = true;
            }
            if kind == StreetObjectKind::StreetLamp {
                p.active = false;
            }
        }
        if kind == StreetObjectKind::Tree {
            let n = (6.0 + damage * 30.0) as usize;
            self.shake_leaves(idx, n);
        }
        report
    }

    /// Golpe (soco 0,45 / chute 0,9) no ponto `pos`: acerta o
    /// objeto cuja base está perto e cuja altura alcança o golpe.
    pub fn apply_impact(&mut self, pos: Vec2, force: f32, dir: f32) -> PropReport {
        let s = self.scale;
        let mut best: Option<(usize, f32)> = None;
        for (i, p) in self.props.iter().enumerate() {
            let dx = (p.x - pos.x).abs();
            let top = self.ground_y - p.kind.height() * s;
            if dx < p.kind.hit_radius() * s
                && pos.y > top - 30.0 * s
                && pos.y < self.ground_y + 10.0 * s
            {
                let score = dx / (p.kind.hit_radius() * s);
                if best.map(|(_, b)| score < b).unwrap_or(true) {
                    best = Some((i, score));
                }
            }
        }
        match best {
            Some((idx, score)) => self.hurt(idx, force * (1.0 - score * 0.35), dir),
            None => PropReport::default(),
        }
    }

    /// Explosão: dano com falloff por distância do centro,
    /// queda sempre para longe da explosão.
    pub fn apply_blast(&mut self, center: Vec2, radius: f32, force: f32) -> PropReport {
        let s = self.scale;
        let mut total = PropReport::default();
        for idx in 0..self.props.len() {
            let p = &self.props[idx];
            let mid = Vec2::new(p.x, self.ground_y - p.kind.height() * 0.45 * s);
            let d = mid.distance(center);
            if d < radius {
                let falloff = 1.0 - d / radius.max(1.0);
                let dir = if p.x >= center.x { 1.0 } else { -1.0 };
                let r = self.hurt(idx, force * 0.7 * falloff, dir);
                total.damage += r.damage;
                total.broken_now |= r.broken_now;
                if r.pos.is_some() {
                    total.pos = r.pos;
                }
            }
        }
        total
    }

    /// Aceleração do jato de água sobre quem está no arco do
    /// hidrante (personagem ou objeto): empurra para longe e
    /// um pouco para cima, mais forte perto da boca.
    pub fn jet_push_at(&self, pos: Vec2) -> Vec2 {
        let s = self.scale;
        let mut push = Vec2::ZERO;
        for p in &self.props {
            if !p.jetting() {
                continue;
            }
            let (origin, vel) = self.jet_origin_vel(p);
            // Ponto do arco mais próximo na horizontal: tempo
            // até a água chegar à altura de `pos`.
            let dx = (pos.x - origin.x) * p.dir;
            if dx < -10.0 * s || dx > 330.0 * s {
                continue;
            }
            let t = (dx.max(0.0) / vel.x.abs().max(1.0)).min(1.2);
            let arc_y = origin.y + vel.y * t + 0.5 * 1500.0 * s * t * t;
            let dy = (pos.y - arc_y).abs();
            if dy < 95.0 * s {
                let strength = (1.0 - dx.max(0.0) / (330.0 * s)) * (1.0 - dy / (95.0 * s));
                push.x += p.dir * 950.0 * s * strength;
                push.y -= 260.0 * s * strength;
            }
        }
        push
    }

    fn jet_origin_vel(&self, p: &StreetObject) -> (Vec2, Vec2) {
        let s = self.scale;
        if p.broken {
            // Estourado: chafariz quase vertical da base.
            (
                Vec2::new(p.x, self.ground_y - 40.0 * s),
                Vec2::new(p.dir * 130.0 * s, -640.0 * s),
            )
        } else {
            (
                Vec2::new(p.x + p.dir * 30.0 * s, self.ground_y - 52.0 * s),
                Vec2::new(p.dir * 540.0 * s, -300.0 * s),
            )
        }
    }

    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        // Subpassos fixos: 24 Hz e 240 Hz dão o mesmo tombo.
        let steps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 64);
        let h = dt / steps as f32;
        for _ in 0..steps {
            self.step_fixed(h);
        }
    }

    fn step_fixed(&mut self, dt: f32) {
        self.time += dt;
        let s = self.scale;
        let wind = self.wind_x;
        for idx in 0..self.props.len() {
            // Emissão de gotas do jato/vazamento.
            let (jetting, leaking) = {
                let p = &self.props[idx];
                (
                    p.jetting(),
                    p.kind == StreetObjectKind::Hydrant && !p.broken && p.integrity < 0.75,
                )
            };
            if jetting || leaking {
                let rate = if jetting { 340.0 } else { 26.0 };
                self.props[idx].emit_acc += dt * rate;
                while self.props[idx].emit_acc >= 1.0 {
                    self.props[idx].emit_acc -= 1.0;
                    if self.droplets.len() >= MAX_DROPLETS {
                        break;
                    }
                    let p = &self.props[idx];
                    let (origin, vel) = if jetting {
                        self.jet_origin_vel(p)
                    } else {
                        (
                            Vec2::new(p.x + p.dir * 26.0 * s, self.ground_y - 44.0 * s),
                            Vec2::new(p.dir * 120.0 * s, -90.0 * s),
                        )
                    };
                    let spread = if jetting { 0.16 } else { 0.3 };
                    let jx = (self.rand() - 0.5) * 2.0 * spread;
                    let jy = (self.rand() - 0.5) * 2.0 * spread;
                    self.droplets.push(Droplet {
                        pos: origin,
                        vel: Vec2::new(vel.x * (1.0 + jx), vel.y * (1.0 + jy)),
                        life: 1.6,
                    });
                }
            }
            // Folha caindo sozinha no vento forte.
            if self.props[idx].kind == StreetObjectKind::Tree
                && !self.props[idx].broken
                && wind.abs() > 260.0 * s
            {
                self.props[idx].leaf_acc += dt * 3.0;
                while self.props[idx].leaf_acc >= 1.0 {
                    self.props[idx].leaf_acc -= 1.0;
                    self.shake_leaves(idx, 1);
                }
            }

            let p = &mut self.props[idx];
            if p.kind == StreetObjectKind::TrafficLight && !p.broken {
                p.traffic_t += dt;
            }
            // Balanço elástico (golpe/vento) com amortecimento.
            let wind_sway = match p.kind {
                StreetObjectKind::Tree => wind * 0.000_045,
                StreetObjectKind::Sign => wind * 0.000_02,
                _ => 0.0,
            };
            let sway_acc = -p.sway * 26.0 - p.sway_vel * 2.6 + wind_sway * 26.0;
            p.sway_vel += sway_acc * dt;
            p.sway += p.sway_vel * dt;
            // Placa gira e freia pelo atrito do poste.
            if p.broken {
                p.spin_vel = 0.0;
            } else if p.spin_vel.abs() > 0.001 {
                p.spin += p.spin_vel * dt;
                p.spin_vel *= (-dt * 0.95).exp();
                if p.spin_vel.abs() < 0.02 {
                    p.spin_vel = 0.0;
                }
            }
            // Tombo: quebrado (ou lixeira empurrada) cai até
            // deitar; dano parcial só inclina um pouco.
            let falling = p.broken || p.angle.abs() > 0.55 || p.ang_vel.abs() > 2.2;
            if falling {
                // Gravidade puxa para o lado que já inclinou
                // (senão o quique no chão virava queda ao contrário).
                let dir = if p.angle.abs() > 0.15 {
                    p.angle.signum()
                } else if p.ang_vel != 0.0 {
                    p.ang_vel.signum()
                } else {
                    p.dir
                };
                p.ang_vel += dir * (2.2 + p.angle.abs() * 6.5) * dt;
                p.angle += p.ang_vel * dt;
                let rest = 1.42;
                if p.angle.abs() >= rest {
                    p.angle = rest * dir;
                    // Quique pequeno ao bater no chão, depois para.
                    p.ang_vel = if p.ang_vel.abs() > 1.1 {
                        -p.ang_vel * 0.22
                    } else {
                        0.0
                    };
                }
            } else {
                // Inclinação permanente do dano + balanço.
                let lean = (1.0 - p.integrity) * 0.10 * p.dir;
                p.angle += ((lean + p.sway * 0.05) - p.angle) * (dt * 7.0).min(1.0);
            }
            // Lixo espalha conforme a lixeira deita.
            if p.kind == StreetObjectKind::TrashCan && p.angle.abs() > 0.7 {
                p.spill = (p.spill + dt * 0.9).min(1.0);
            }
        }

        // Gotas: gravidade, vento, morrem no chão.
        let ground = self.ground_y;
        for d in &mut self.droplets {
            d.vel.y += 1500.0 * s * dt;
            d.vel.x += wind * 0.35 * dt;
            d.pos += d.vel * dt;
            d.life -= dt;
            if d.pos.y >= ground {
                d.pos.y = ground;
                d.life = d.life.min(0.08);
                d.vel = Vec2::ZERO;
            }
        }
        self.droplets.retain(|d| d.life > 0.0);

        // Folhas: caem devagar balançando, vento carrega.
        for leaf in &mut self.leaves {
            leaf.phase += dt * 5.0;
            leaf.vel.y += (55.0 * s - leaf.vel.y) * dt * 1.8;
            leaf.vel.x += (wind * 0.55 + leaf.phase.sin() * 46.0 * s - leaf.vel.x) * dt * 1.4;
            leaf.pos += leaf.vel * dt;
            leaf.life -= dt;
            if leaf.pos.y >= ground - 2.0 * s {
                leaf.pos.y = ground - 2.0 * s;
                leaf.life = leaf.life.min(0.7);
            }
        }
        self.leaves.retain(|l| l.life > 0.0);
    }
}

// ---------- desenho ----------

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a));
    p.anti_alias = true;
    p
}

fn poly(pixmap: &mut Pixmap, pts: &[Vec2], fill: Color, outline: Option<(f32, Color)>) {
    if pts.len() < 3 {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].x, pts[0].y);
    for p in &pts[1..] {
        pb.line_to(p.x, p.y);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        pixmap.fill_path(
            &path,
            &paint(fill),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if let Some((w, c)) = outline {
            let stroke = Stroke {
                width: w,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
        }
    }
}

fn line(pixmap: &mut Pixmap, a: Vec2, b: Vec2, width: f32, color: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(a.x, a.y);
    pb.line_to(b.x, b.y);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
    }
}

fn circle(
    pixmap: &mut Pixmap,
    center: Vec2,
    radius: f32,
    fill: Color,
    outline: Option<(f32, Color)>,
) {
    if radius <= 0.0 {
        return;
    }
    if let Some(path) = PathBuilder::from_circle(center.x, center.y, radius) {
        pixmap.fill_path(
            &path,
            &paint(fill),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if let Some((w, c)) = outline {
            let stroke = Stroke {
                width: w,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
        }
    }
}

fn ellipse(pixmap: &mut Pixmap, cx: f32, cy: f32, rx: f32, ry: f32, color: Color) {
    let pts: Vec<Vec2> = (0..20)
        .map(|i| {
            let a = i as f32 / 20.0 * std::f32::consts::TAU;
            Vec2::new(cx + a.cos() * rx, cy + a.sin() * ry)
        })
        .collect();
    poly(pixmap, &pts, color, None);
}

/// Ponto local do objeto (x lateral, y para cima a partir da
/// base, px do roteiro) virado pela inclinação/tombo.
fn pt(world: &PropWorld, p: &StreetObject, lx: f32, ly: f32) -> Vec2 {
    let s = world.scale;
    let local = Vec2::new(lx * s, -ly * s).rotate(p.angle);
    Vec2::new(p.x, world.ground_y) + local
}

const OUTLINE: Color = Color::rgba(24, 22, 34, 220);

pub fn draw_props(pixmap: &mut Pixmap, world: &PropWorld, offset: Vec2, time: f32) {
    // Cone de luz do poste atrás de tudo do objeto.
    for p in &world.props {
        if p.lamp_lit(time) {
            let head = pt(world, p, p.dir * 62.0, 292.0) + offset;
            let s = world.scale;
            let ground = world.ground_y + offset.y;
            poly(
                pixmap,
                &[
                    head,
                    Vec2::new(head.x - 118.0 * s, ground),
                    Vec2::new(head.x + 118.0 * s, ground),
                ],
                Color::rgba(255, 214, 130, 54),
                None,
            );
            ellipse(
                pixmap,
                head.x,
                ground,
                118.0 * s,
                15.0 * s,
                Color::rgba(255, 214, 130, 62),
            );
            circle(pixmap, head, 34.0 * s, Color::rgba(255, 224, 150, 52), None);
        }
    }
    for p in &world.props {
        draw_one(pixmap, world, p, offset, time);
    }
    // Gotas do jato por cima.
    let s = world.scale;
    for d in &world.droplets {
        let pos = d.pos + offset;
        let tail = pos - d.vel * 0.016;
        line(pixmap, tail, pos, 3.4 * s, Color::rgba(150, 205, 255, 205));
        circle(pixmap, pos, 2.7 * s, Color::rgba(205, 235, 255, 220), None);
    }
    // Folhas caindo.
    for leaf in &world.leaves {
        let pos = leaf.pos + offset;
        let c = match leaf.tone {
            0 => Color::rgb(74, 158, 74),
            1 => Color::rgb(112, 184, 82),
            _ => Color::rgb(196, 164, 62),
        };
        let w = (5.0 + leaf.phase.cos().abs() * 4.0) * s;
        ellipse(pixmap, pos.x, pos.y, w, 3.4 * s, c);
    }
}

fn draw_one(pixmap: &mut Pixmap, world: &PropWorld, p: &StreetObject, offset: Vec2, time: f32) {
    let s = world.scale;
    // Sombra no chão (alongada quando tombado).
    let fallen = p.angle.abs() > 0.7;
    let shadow_w = if fallen {
        p.kind.height() * 0.55
    } else {
        match p.kind {
            StreetObjectKind::Tree => 118.0,
            StreetObjectKind::Hydrant | StreetObjectKind::TrashCan => 44.0,
            _ => 52.0,
        }
    };
    let shadow_cx = p.x
        + offset.x
        + if fallen {
            p.angle.signum() * p.kind.height() * 0.4 * s
        } else {
            0.0
        };
    ellipse(
        pixmap,
        shadow_cx,
        world.ground_y + offset.y + 4.0 * s,
        shadow_w * s,
        9.0 * s,
        Color::rgba(10, 12, 24, 86),
    );
    // Desloca o mundo inteiro pelo offset da câmera desenhando
    // numa cópia lógica: pt() usa world.ground_y; somamos o
    // offset em cada ponto via wrapper.
    let w = OffsetWorld { world, offset };
    match p.kind {
        StreetObjectKind::Hydrant => draw_hydrant(pixmap, &w, p, time),
        StreetObjectKind::TrafficLight => draw_traffic(pixmap, &w, p, time),
        StreetObjectKind::StreetLamp => draw_lamp(pixmap, &w, p, time),
        StreetObjectKind::Sign => draw_sign(pixmap, &w, p),
        StreetObjectKind::TrashCan => draw_trash(pixmap, &w, p),
        StreetObjectKind::Tree => draw_tree(pixmap, &w, p, time),
    }
}

/// Mundo + offset de câmera para o desenho (pt/rect_local
/// leem ground_y/scale daqui).
struct OffsetWorld<'a> {
    world: &'a PropWorld,
    offset: Vec2,
}

impl<'a> std::ops::Deref for OffsetWorld<'a> {
    type Target = PropWorld;
    fn deref(&self) -> &PropWorld {
        self.world
    }
}

fn pt_o(w: &OffsetWorld, p: &StreetObject, lx: f32, ly: f32) -> Vec2 {
    pt(w.world, p, lx, ly) + w.offset
}

// Helper interno de desenho: parâmetros são as coordenadas/cores
// da primitiva; agrupar em struct não melhora a leitura aqui.
#[allow(clippy::too_many_arguments)]
fn rect_o(
    pixmap: &mut Pixmap,
    w: &OffsetWorld,
    p: &StreetObject,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    fill: Color,
    outline: Option<(f32, Color)>,
) {
    poly(
        pixmap,
        &[
            pt_o(w, p, x0, y0),
            pt_o(w, p, x1, y0),
            pt_o(w, p, x1, y1),
            pt_o(w, p, x0, y1),
        ],
        fill,
        outline,
    );
}

fn draw_hydrant(pixmap: &mut Pixmap, w: &OffsetWorld, p: &StreetObject, _time: f32) {
    let s = w.scale;
    let red = Color::rgb(205, 44, 40);
    let red_dark = Color::rgb(150, 30, 32);
    let metal = Color::rgb(196, 200, 210);
    // Base flangeada com parafusos.
    rect_o(
        pixmap,
        w,
        p,
        -26.0,
        0.0,
        26.0,
        10.0,
        red_dark,
        Some((2.0 * s, OUTLINE)),
    );
    for bx in [-18.0, -6.0, 6.0, 18.0] {
        circle(pixmap, pt_o(w, p, bx, 5.0), 2.6 * s, metal, None);
    }
    // Corpo afunilado com faixa.
    poly(
        pixmap,
        &[
            pt_o(w, p, -19.0, 10.0),
            pt_o(w, p, 19.0, 10.0),
            pt_o(w, p, 15.0, 52.0),
            pt_o(w, p, -15.0, 52.0),
        ],
        red,
        Some((2.2 * s, OUTLINE)),
    );
    rect_o(
        pixmap,
        w,
        p,
        -16.5,
        30.0,
        16.5,
        37.0,
        Color::rgb(245, 196, 64),
        None,
    );
    // Brilho cel no lado da luz.
    poly(
        pixmap,
        &[
            pt_o(w, p, -13.0, 12.0),
            pt_o(w, p, -6.0, 12.0),
            pt_o(w, p, -5.0, 50.0),
            pt_o(w, p, -11.0, 50.0),
        ],
        Color::rgba(255, 255, 255, 56),
        None,
    );
    // Bocas laterais com tampa e corrente.
    for side in [-1.0, 1.0] {
        let cap = pt_o(w, p, side * 24.0, 44.0);
        circle(pixmap, cap, 10.0 * s, red_dark, Some((2.0 * s, OUTLINE)));
        circle(pixmap, cap, 5.0 * s, metal, None);
        let a = pt_o(w, p, side * 20.0, 36.0);
        let b = pt_o(w, p, side * 12.0, 22.0);
        let mid = (a + b) * 0.5 + Vec2::new(0.0, 7.0 * s);
        line(pixmap, a, mid, 2.0 * s, Color::rgb(90, 94, 106));
        line(pixmap, mid, b, 2.0 * s, Color::rgb(90, 94, 106));
    }
    // Boca frontal (de onde sai o jato).
    let front = pt_o(w, p, p.dir * 13.0, 52.0);
    circle(pixmap, front, 8.5 * s, metal, Some((2.0 * s, OUTLINE)));
    circle(pixmap, front, 4.0 * s, Color::rgb(70, 76, 90), None);
    // Cúpula + porca do topo.
    let dome: Vec<Vec2> = (0..=10)
        .map(|i| {
            let a = i as f32 / 10.0 * std::f32::consts::PI;
            pt_o(w, p, a.cos() * 15.0, 52.0 + a.sin() * 15.0)
        })
        .collect();
    poly(pixmap, &dome, red, Some((2.2 * s, OUTLINE)));
    rect_o(
        pixmap,
        w,
        p,
        -4.5,
        66.0,
        4.5,
        76.0,
        metal,
        Some((1.8 * s, OUTLINE)),
    );
    // Rachadura conforme o dano.
    if p.integrity < 0.8 && !p.broken {
        let a = pt_o(w, p, -8.0, 50.0);
        let b = pt_o(w, p, -2.0, 36.0);
        let c = pt_o(w, p, -7.0, 22.0);
        line(pixmap, a, b, 1.8 * s, OUTLINE);
        line(pixmap, b, c, 1.8 * s, OUTLINE);
    }
    // Arco translúcido do jato (o miolo da água, gotas por cima).
    if p.jetting() {
        let (origin, vel) = w.jet_origin_vel(p);
        let origin = origin + w.offset;
        let mut prev = origin;
        for i in 1..=14 {
            let tt = i as f32 / 14.0 * 0.85;
            let pos = Vec2::new(
                origin.x + vel.x * tt,
                (origin.y + vel.y * tt + 750.0 * s * tt * tt).min(w.ground_y + w.offset.y),
            );
            line(
                pixmap,
                prev,
                pos,
                (11.0 - i as f32 * 0.45) * s,
                Color::rgba(140, 200, 250, 74),
            );
            prev = pos;
        }
    }
    // Poça sob o jato/vazamento.
    if p.jetting() || p.integrity < 0.75 {
        let px = p.x + w.offset.x + p.dir * 150.0 * s;
        ellipse(
            pixmap,
            px,
            w.ground_y + w.offset.y + 3.0 * s,
            120.0 * s,
            10.0 * s,
            Color::rgba(110, 175, 235, 110),
        );
        ellipse(
            pixmap,
            px,
            w.ground_y + w.offset.y + 3.0 * s,
            70.0 * s,
            6.0 * s,
            Color::rgba(170, 215, 255, 110),
        );
    }
}

fn draw_traffic(pixmap: &mut Pixmap, w: &OffsetWorld, p: &StreetObject, time: f32) {
    let s = w.scale;
    let pole = Color::rgb(52, 58, 70);
    // Base + poste.
    rect_o(
        pixmap,
        w,
        p,
        -17.0,
        0.0,
        17.0,
        16.0,
        pole.darken(0.25),
        Some((2.0 * s, OUTLINE)),
    );
    rect_o(
        pixmap,
        w,
        p,
        -6.0,
        0.0,
        6.0,
        252.0,
        pole,
        Some((2.0 * s, OUTLINE)),
    );
    rect_o(
        pixmap,
        w,
        p,
        -6.0,
        0.0,
        -1.5,
        252.0,
        Color::rgba(255, 255, 255, 40),
        None,
    );
    // Caixa das luzes.
    rect_o(
        pixmap,
        w,
        p,
        -27.0,
        142.0,
        27.0,
        258.0,
        Color::rgb(30, 32, 40),
        Some((2.6 * s, OUTLINE)),
    );
    rect_o(
        pixmap,
        w,
        p,
        -27.0,
        142.0,
        -19.0,
        258.0,
        Color::rgba(255, 255, 255, 34),
        None,
    );
    let state = p.traffic_state();
    let flicker_off = p.broken || (p.integrity < 0.55 && (time * 9.0 + p.seed as f32).sin() > 0.55);
    let lights = [
        (228.0, Color::rgb(235, 52, 48), state == TrafficState::Red),
        (
            200.0,
            Color::rgb(248, 190, 44),
            state == TrafficState::Yellow,
        ),
        (172.0, Color::rgb(52, 205, 92), state == TrafficState::Green),
    ];
    for (ly, color, on) in lights {
        let c = pt_o(w, p, 0.0, ly);
        // Pala sobre cada luz.
        poly(
            pixmap,
            &[
                pt_o(w, p, -19.0, ly + 13.0),
                pt_o(w, p, 19.0, ly + 13.0),
                pt_o(w, p, 15.0, ly + 21.0),
                pt_o(w, p, -15.0, ly + 21.0),
            ],
            Color::rgb(22, 24, 32),
            None,
        );
        if on && !flicker_off {
            circle(pixmap, c, 26.0 * s, color.with_alpha(58), None);
            circle(pixmap, c, 15.5 * s, color, Some((2.2 * s, OUTLINE)));
            circle(
                pixmap,
                c + Vec2::new(-4.5 * s, -4.5 * s),
                5.0 * s,
                Color::rgba(255, 255, 255, 200),
                None,
            );
        } else {
            circle(
                pixmap,
                c,
                15.5 * s,
                color.darken(0.72),
                Some((2.2 * s, OUTLINE)),
            );
            circle(
                pixmap,
                c + Vec2::new(-4.5 * s, -4.5 * s),
                4.0 * s,
                Color::rgba(255, 255, 255, 46),
                None,
            );
        }
    }
    // Caixinha do pedestre com homenzinho aceso no verde.
    rect_o(
        pixmap,
        w,
        p,
        10.0,
        96.0,
        40.0,
        132.0,
        Color::rgb(30, 32, 40),
        Some((2.0 * s, OUTLINE)),
    );
    let ped = if state == TrafficState::Green && !flicker_off {
        Color::rgb(120, 235, 150)
    } else {
        Color::rgb(235, 90, 70)
    };
    let head = pt_o(w, p, 25.0, 122.0);
    circle(pixmap, head, 4.2 * s, ped, None);
    line(
        pixmap,
        pt_o(w, p, 25.0, 117.0),
        pt_o(w, p, 25.0, 106.0),
        3.4 * s,
        ped,
    );
    line(
        pixmap,
        pt_o(w, p, 25.0, 106.0),
        pt_o(w, p, 19.0, 99.0),
        3.0 * s,
        ped,
    );
    line(
        pixmap,
        pt_o(w, p, 25.0, 106.0),
        pt_o(w, p, 31.0, 100.0),
        3.0 * s,
        ped,
    );
    line(
        pixmap,
        pt_o(w, p, 25.0, 113.0),
        pt_o(w, p, 18.0, 108.0),
        3.0 * s,
        ped,
    );
    line(
        pixmap,
        pt_o(w, p, 25.0, 113.0),
        pt_o(w, p, 32.0, 109.0),
        3.0 * s,
        ped,
    );
    if p.integrity < 0.8 && !p.broken {
        line(
            pixmap,
            pt_o(w, p, -20.0, 250.0),
            pt_o(w, p, -6.0, 226.0),
            1.8 * s,
            OUTLINE,
        );
        line(
            pixmap,
            pt_o(w, p, -6.0, 226.0),
            pt_o(w, p, -14.0, 205.0),
            1.8 * s,
            OUTLINE,
        );
    }
}

fn draw_lamp(pixmap: &mut Pixmap, w: &OffsetWorld, p: &StreetObject, time: f32) {
    let s = w.scale;
    let pole = Color::rgb(44, 52, 66);
    rect_o(
        pixmap,
        w,
        p,
        -18.0,
        0.0,
        18.0,
        18.0,
        pole.darken(0.25),
        Some((2.0 * s, OUTLINE)),
    );
    rect_o(
        pixmap,
        w,
        p,
        -6.5,
        0.0,
        6.5,
        292.0,
        pole,
        Some((2.0 * s, OUTLINE)),
    );
    rect_o(
        pixmap,
        w,
        p,
        -6.5,
        0.0,
        -2.0,
        292.0,
        Color::rgba(255, 255, 255, 42),
        None,
    );
    // Braço curvo até a luminária.
    let arm: Vec<Vec2> = (0..=8)
        .map(|i| {
            let t = i as f32 / 8.0;
            pt_o(
                w,
                p,
                p.dir * 62.0 * t,
                292.0 + (t * std::f32::consts::FRAC_PI_2).sin() * 12.0,
            )
        })
        .collect();
    for pair in arm.windows(2) {
        line(pixmap, pair[0], pair[1], 9.0 * s, pole);
    }
    // Luminária: carcaça + vidro.
    let head = pt_o(w, p, p.dir * 62.0, 292.0);
    poly(
        pixmap,
        &[
            head + Vec2::new(-24.0 * s, -8.0 * s),
            head + Vec2::new(24.0 * s, -8.0 * s),
            head + Vec2::new(17.0 * s, 7.0 * s),
            head + Vec2::new(-17.0 * s, 7.0 * s),
        ],
        pole.darken(0.1),
        Some((2.2 * s, OUTLINE)),
    );
    let lit = p.lamp_lit(time);
    let glass = if lit {
        Color::rgb(255, 226, 150)
    } else if p.broken {
        Color::rgb(120, 128, 140)
    } else {
        Color::rgb(168, 182, 198)
    };
    ellipse(pixmap, head.x, head.y + 6.0 * s, 16.0 * s, 6.5 * s, glass);
    if lit {
        circle(
            pixmap,
            head + Vec2::new(0.0, 4.0 * s),
            13.0 * s,
            Color::rgba(255, 240, 190, 190),
            None,
        );
    }
    if p.broken {
        // Vidro quebrado: cacos pendurados.
        for i in 0..4 {
            let x = head.x + (-12.0 + i as f32 * 8.0) * s;
            poly(
                pixmap,
                &[
                    Vec2::new(x, head.y + 6.0 * s),
                    Vec2::new(x + 6.0 * s, head.y + 6.0 * s),
                    Vec2::new(x + 3.0 * s, head.y + (13.0 + (i % 2) as f32 * 5.0) * s),
                ],
                Color::rgba(190, 215, 235, 200),
                None,
            );
        }
    }
    if p.integrity < 0.8 && !p.broken {
        line(
            pixmap,
            pt_o(w, p, -6.0, 190.0),
            pt_o(w, p, 3.0, 164.0),
            1.8 * s,
            OUTLINE,
        );
        line(
            pixmap,
            pt_o(w, p, 3.0, 164.0),
            pt_o(w, p, -4.0, 140.0),
            1.8 * s,
            OUTLINE,
        );
    }
}

fn draw_sign(pixmap: &mut Pixmap, w: &OffsetWorld, p: &StreetObject) {
    let s = w.scale;
    let pole = Color::rgb(120, 126, 138);
    rect_o(
        pixmap,
        w,
        p,
        -14.0,
        0.0,
        14.0,
        10.0,
        pole.darken(0.3),
        Some((2.0 * s, OUTLINE)),
    );
    rect_o(
        pixmap,
        w,
        p,
        -4.5,
        0.0,
        4.5,
        176.0,
        pole,
        Some((2.0 * s, OUTLINE)),
    );
    // Placa octogonal girando no poste: largura aparente pelo
    // cosseno do giro (de perfil some, de frente aparece).
    let face = p.spin.cos();
    let half_w = 44.0 * face.abs().max(0.06);
    let center = pt_o(w, p, 0.0, 140.0);
    let oct = |hw: f32, hh: f32| -> Vec<Vec2> {
        let cut = 0.42;
        [
            (-hw, -hh * (1.0 - cut)),
            (-hw * (1.0 - cut), -hh),
            (hw * (1.0 - cut), -hh),
            (hw, -hh * (1.0 - cut)),
            (hw, hh * (1.0 - cut)),
            (hw * (1.0 - cut), hh),
            (-hw * (1.0 - cut), hh),
            (-hw, hh * (1.0 - cut)),
        ]
        .iter()
        .map(|(x, y)| center + Vec2::new(x * s, y * s).rotate(p.angle))
        .collect()
    };
    poly(
        pixmap,
        &oct(half_w + 4.0, 48.0),
        Color::rgb(245, 245, 248),
        Some((2.4 * s, OUTLINE)),
    );
    poly(pixmap, &oct(half_w, 44.0), Color::rgb(214, 40, 38), None);
    if face.abs() > 0.35 {
        // Faixa branca do PARE + parafusos.
        let bar_w = half_w * 0.78;
        poly(
            pixmap,
            &[
                center + Vec2::new(-bar_w * s, -7.0 * s).rotate(p.angle),
                center + Vec2::new(bar_w * s, -7.0 * s).rotate(p.angle),
                center + Vec2::new(bar_w * s, 7.0 * s).rotate(p.angle),
                center + Vec2::new(-bar_w * s, 7.0 * s).rotate(p.angle),
            ],
            Color::rgb(245, 245, 248),
            None,
        );
        for by in [-30.0, 30.0] {
            circle(
                pixmap,
                center + Vec2::new(0.0, by * s).rotate(p.angle),
                3.0 * s,
                pole,
                None,
            );
        }
    }
    if p.integrity < 0.8 && !p.broken {
        line(
            pixmap,
            pt_o(w, p, -4.0, 96.0),
            pt_o(w, p, 3.0, 74.0),
            1.8 * s,
            OUTLINE,
        );
    }
}

fn draw_trash(pixmap: &mut Pixmap, w: &OffsetWorld, p: &StreetObject) {
    let s = w.scale;
    let green = Color::rgb(46, 128, 92);
    let green_dark = Color::rgb(32, 96, 68);
    // Corpo afunilado com nervuras.
    poly(
        pixmap,
        &[
            pt_o(w, p, -27.0, 2.0),
            pt_o(w, p, 27.0, 2.0),
            pt_o(w, p, 33.0, 80.0),
            pt_o(w, p, -33.0, 80.0),
        ],
        green,
        Some((2.4 * s, OUTLINE)),
    );
    for i in -2..=2 {
        let x = i as f32 * 12.0;
        line(
            pixmap,
            pt_o(w, p, x * 0.82, 8.0),
            pt_o(w, p, x, 74.0),
            3.2 * s,
            green_dark,
        );
    }
    rect_o(
        pixmap,
        w,
        p,
        -31.0,
        58.0,
        31.0,
        66.0,
        Color::rgb(245, 196, 64),
        None,
    );
    // Brilho cel.
    poly(
        pixmap,
        &[
            pt_o(w, p, -24.0, 6.0),
            pt_o(w, p, -15.0, 6.0),
            pt_o(w, p, -18.0, 76.0),
            pt_o(w, p, -27.0, 76.0),
        ],
        Color::rgba(255, 255, 255, 44),
        None,
    );
    // Tampa: no lugar, ou caída ao lado quando tomba.
    if p.angle.abs() < 0.5 {
        rect_o(
            pixmap,
            w,
            p,
            -36.0,
            80.0,
            36.0,
            90.0,
            green_dark,
            Some((2.2 * s, OUTLINE)),
        );
        rect_o(
            pixmap,
            w,
            p,
            -10.0,
            90.0,
            10.0,
            96.0,
            green_dark,
            Some((2.0 * s, OUTLINE)),
        );
    } else {
        let lid_c = Vec2::new(
            p.x + w.offset.x + p.dir * 96.0 * s,
            w.ground_y + w.offset.y - 4.0 * s,
        );
        ellipse(pixmap, lid_c.x, lid_c.y, 34.0 * s, 8.0 * s, green_dark);
        ellipse(pixmap, lid_c.x, lid_c.y - 3.0 * s, 26.0 * s, 6.0 * s, green);
    }
    // Lixo espalhado: latas, garrafa, papel e casca de banana.
    if p.spill > 0.02 {
        let gy = w.ground_y + w.offset.y;
        let items: [(f32, u8); 7] = [
            (52.0, 0),
            (78.0, 1),
            (104.0, 2),
            (128.0, 0),
            (66.0, 2),
            (150.0, 1),
            (92.0, 3),
        ];
        for (i, (dist, kind)) in items.iter().enumerate() {
            if p.spill * 7.0 < i as f32 + 0.5 {
                continue;
            }
            let x = p.x + w.offset.x + p.dir * dist * s;
            match kind {
                0 => {
                    // Lata amassada.
                    poly(
                        pixmap,
                        &[
                            Vec2::new(x - 8.0 * s, gy),
                            Vec2::new(x + 8.0 * s, gy),
                            Vec2::new(x + 6.0 * s, gy - 15.0 * s),
                            Vec2::new(x - 6.0 * s, gy - 15.0 * s),
                        ],
                        Color::rgb(196, 200, 210),
                        Some((1.8 * s, OUTLINE)),
                    );
                    line(
                        pixmap,
                        Vec2::new(x - 7.0 * s, gy - 8.0 * s),
                        Vec2::new(x + 7.0 * s, gy - 8.0 * s),
                        3.0 * s,
                        Color::rgb(214, 60, 50),
                    );
                }
                1 => {
                    // Garrafa deitada.
                    ellipse(
                        pixmap,
                        x,
                        gy - 6.0 * s,
                        17.0 * s,
                        6.5 * s,
                        Color::rgba(70, 160, 110, 220),
                    );
                    rect_o_at(
                        pixmap,
                        x + p.dir * 15.0 * s,
                        gy - 9.0 * s,
                        9.0 * s,
                        5.0 * s,
                        Color::rgba(70, 160, 110, 220),
                    );
                }
                2 => {
                    // Bola de papel.
                    circle(
                        pixmap,
                        Vec2::new(x, gy - 7.0 * s),
                        8.0 * s,
                        Color::rgb(238, 236, 228),
                        Some((1.6 * s, OUTLINE)),
                    );
                    line(
                        pixmap,
                        Vec2::new(x - 5.0 * s, gy - 11.0 * s),
                        Vec2::new(x + 4.0 * s, gy - 4.0 * s),
                        1.4 * s,
                        Color::rgb(170, 168, 158),
                    );
                }
                _ => {
                    // Casca de banana.
                    for a in [-0.7f32, 0.0, 0.7] {
                        let tip =
                            Vec2::new(x + a.sin() * 16.0 * s, gy - (13.0 - a.abs() * 6.0) * s);
                        line(
                            pixmap,
                            Vec2::new(x, gy - 2.0 * s),
                            tip,
                            4.0 * s,
                            Color::rgb(248, 205, 64),
                        );
                    }
                }
            }
        }
    }
    if p.integrity < 0.8 && !p.broken && p.angle.abs() < 0.5 {
        // Amassado do golpe.
        ellipse(
            pixmap,
            pt_o(w, p, p.dir * 18.0, 44.0).x,
            pt_o(w, p, p.dir * 18.0, 44.0).y,
            11.0 * s,
            15.0 * s,
            green_dark.with_alpha(160),
        );
    }
}

fn rect_o_at(pixmap: &mut Pixmap, x: f32, y: f32, wdt: f32, hgt: f32, color: Color) {
    poly(
        pixmap,
        &[
            Vec2::new(x, y),
            Vec2::new(x + wdt, y),
            Vec2::new(x + wdt, y + hgt),
            Vec2::new(x, y + hgt),
        ],
        color,
        None,
    );
}

fn draw_tree(pixmap: &mut Pixmap, w: &OffsetWorld, p: &StreetObject, time: f32) {
    let s = w.scale;
    let bark = Color::rgb(104, 72, 48);
    let bark_dark = Color::rgb(78, 52, 34);
    // Raízes + tronco afunilado com textura.
    poly(
        pixmap,
        &[
            pt_o(w, p, -30.0, 0.0),
            pt_o(w, p, 30.0, 0.0),
            pt_o(w, p, 13.0, 150.0),
            pt_o(w, p, -13.0, 150.0),
        ],
        bark,
        Some((2.4 * s, OUTLINE)),
    );
    for i in 0..4 {
        let x = -14.0 + i as f32 * 9.0;
        line(
            pixmap,
            pt_o(w, p, x, 6.0),
            pt_o(w, p, x * 0.55, 138.0),
            2.4 * s,
            bark_dark,
        );
    }
    // Galhos.
    for (gx, gy, tx, ty) in [
        (-8.0, 128.0, -72.0, 205.0),
        (8.0, 138.0, 76.0, 212.0),
        (0.0, 148.0, -34.0, 238.0),
        (2.0, 150.0, 40.0, 244.0),
    ] {
        line(
            pixmap,
            pt_o(w, p, gx, gy),
            pt_o(w, p, tx, ty),
            11.0 * s,
            bark,
        );
        line(
            pixmap,
            pt_o(w, p, gx, gy),
            pt_o(w, p, tx, ty),
            5.0 * s,
            bark_dark,
        );
    }
    // Copa em tufos com balanço do vento/golpe.
    let sway_x = (time * 0.9 + p.seed as f32 * 1.7).sin() * 4.0
        + w.wind_x / s.max(0.01) * 0.012
        + p.sway * 26.0;
    let tufts: [(f32, f32, f32, u8); 9] = [
        (0.0, 282.0, 66.0, 1),
        (-62.0, 248.0, 52.0, 0),
        (62.0, 252.0, 54.0, 0),
        (-38.0, 296.0, 48.0, 2),
        (42.0, 300.0, 50.0, 2),
        (0.0, 322.0, 46.0, 2),
        (-84.0, 282.0, 38.0, 0),
        (86.0, 286.0, 40.0, 0),
        (0.0, 248.0, 56.0, 1),
    ];
    for (tx, ty, r, tone) in tufts {
        let c = match tone {
            0 => Color::rgb(44, 118, 58),
            1 => Color::rgb(62, 152, 72),
            _ => Color::rgb(92, 184, 88),
        };
        let center = pt_o(w, p, tx + sway_x * (ty / 300.0), ty);
        circle(pixmap, center, r * s, c, None);
    }
    // Brilho de cima + frutinhas.
    for (tx, ty, r) in [
        (-30.0, 306.0, 26.0),
        (36.0, 314.0, 22.0),
        (2.0, 330.0, 18.0),
    ] {
        let center = pt_o(w, p, tx + sway_x, ty);
        circle(pixmap, center, r * s, Color::rgba(170, 230, 140, 90), None);
    }
    for i in 0..7 {
        let a = i as f32 * 2.4 + p.seed as f32;
        let center = pt_o(w, p, a.cos() * 72.0 + sway_x, 278.0 + a.sin() * 42.0);
        circle(
            pixmap,
            center,
            5.5 * s,
            Color::rgb(232, 84, 60),
            Some((1.4 * s, OUTLINE)),
        );
    }
    if p.integrity < 0.8 && !p.broken {
        // Lasca no tronco.
        poly(
            pixmap,
            &[
                pt_o(w, p, p.dir * 10.0, 66.0),
                pt_o(w, p, p.dir * 22.0, 52.0),
                pt_o(w, p, p.dir * 11.0, 40.0),
            ],
            Color::rgb(214, 178, 128),
            Some((1.6 * s, OUTLINE)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> PropWorld {
        PropWorld::new(1280.0, 620.0, 1.0)
    }

    #[test]
    fn semaforo_cicla_verde_amarelo_vermelho() {
        let mut w = world();
        w.spawn(StreetObjectKind::TrafficLight, 400.0, 1.0);
        w.props[0].traffic_t = 0.0;
        assert_eq!(w.props[0].traffic_state(), TrafficState::Green);
        w.step(3.6);
        assert_eq!(w.props[0].traffic_state(), TrafficState::Yellow);
        w.step(1.0);
        assert_eq!(w.props[0].traffic_state(), TrafficState::Red);
        w.step(3.6);
        assert_eq!(
            w.props[0].traffic_state(),
            TrafficState::Green,
            "ciclo fecha"
        );
        // Toggle avança o estado na hora.
        w.toggle_nearest(Vec2::new(400.0, 620.0));
        assert_eq!(w.props[0].traffic_state(), TrafficState::Yellow);
    }

    #[test]
    fn hidrante_jato_empurra_e_solta_gotas() {
        let mut w = world();
        w.spawn(StreetObjectKind::Hydrant, 300.0, 1.0);
        assert_eq!(
            w.jet_push_at(Vec2::new(430.0, 540.0)),
            Vec2::ZERO,
            "fechado não empurra"
        );
        let report = w.toggle_nearest(Vec2::new(300.0, 620.0));
        assert_eq!(report.toggled, Some(StreetObjectKind::Hydrant));
        assert!(w.props[0].jetting());
        let push = w.jet_push_at(Vec2::new(430.0, 545.0));
        assert!(push.x > 250.0, "jato empurra quem está no arco: {push:?}");
        assert_eq!(
            w.jet_push_at(Vec2::new(180.0, 545.0)),
            Vec2::ZERO,
            "atrás não pega"
        );
        w.step(0.5);
        assert!(
            w.droplet_count() > 40,
            "gotas voando: {}",
            w.droplet_count()
        );
        // Fecha de novo e as gotas assentam.
        w.toggle_nearest(Vec2::new(300.0, 620.0));
        w.step(2.0);
        assert_eq!(w.droplet_count(), 0, "sem jato, poça seca");
    }

    #[test]
    fn golpe_quebra_poste_e_arvore_cai_devagar() {
        let mut w = world();
        w.spawn(StreetObjectKind::StreetLamp, 300.0, 1.0);
        w.spawn(StreetObjectKind::Tree, 800.0, 1.0);
        assert!(w.props[0].lamp_lit(0.0), "poste nasce aceso");
        // Soco fere mas não quebra; chute depois quebra.
        let r1 = w.apply_impact(Vec2::new(310.0, 500.0), 0.45, 1.0);
        assert!(r1.damage > 0.2 && !r1.broken_now);
        assert!(w.props[0].integrity < 0.75);
        let r2 = w.apply_impact(Vec2::new(310.0, 500.0), 0.9, 1.0);
        assert!(r2.broken_now, "segundo golpe derruba o poste");
        assert!(!w.props[0].lamp_lit(1.0), "quebrado apaga");
        // Árvore aguenta soco e chute, cai com explosão forte.
        w.apply_impact(Vec2::new(810.0, 520.0), 0.45, 1.0);
        w.apply_impact(Vec2::new(810.0, 520.0), 0.9, 1.0);
        assert!(!w.props[1].broken, "árvore é dura");
        assert!(w.leaf_count() > 0, "golpe solta folha");
        let blast = w.apply_blast(Vec2::new(790.0, 560.0), 320.0, 3.2);
        assert!(blast.broken_now, "explosão derruba a árvore");
        w.step(2.2);
        assert!(
            w.props[1].angle.abs() > 1.3,
            "árvore deitada: {}",
            w.props[1].angle
        );
        assert!(w.props[0].angle.abs() > 1.3, "poste deitado");
    }

    #[test]
    fn lixeira_tomba_espalha_e_levanta() {
        let mut w = world();
        w.spawn(StreetObjectKind::TrashCan, 500.0, 1.0);
        w.toggle_nearest(Vec2::new(500.0, 620.0));
        w.step(1.6);
        assert!(w.props[0].angle.abs() > 1.2, "tombou: {}", w.props[0].angle);
        assert!(
            w.props[0].spill > 0.6,
            "lixo espalhou: {}",
            w.props[0].spill
        );
        w.toggle_nearest(Vec2::new(500.0, 620.0));
        assert_eq!(w.props[0].angle, 0.0, "levanta de volta");
        assert!(w.props[0].spill > 0.6, "lixo espalhado fica no chão");
    }

    #[test]
    fn placa_gira_e_freia() {
        let mut w = world();
        w.spawn(StreetObjectKind::Sign, 500.0, 1.0);
        w.toggle_nearest(Vec2::new(500.0, 620.0));
        w.step(0.4);
        let spin_mid = w.props[0].spin;
        assert!(spin_mid > 2.5, "girou de verdade: {spin_mid}");
        w.step(6.0);
        let spin_end = w.props[0].spin;
        w.step(1.0);
        assert!(
            (w.props[0].spin - spin_end).abs() < 0.05,
            "atrito para o giro"
        );
    }

    #[test]
    fn hidrante_quebrado_vira_chafariz() {
        let mut w = world();
        w.spawn(StreetObjectKind::Hydrant, 400.0, 1.0);
        w.apply_impact(Vec2::new(410.0, 570.0), 0.45, 1.0);
        assert!(!w.props[0].broken);
        w.step(0.4);
        assert!(w.droplet_count() > 0, "danificado vaza");
        let r = w.apply_impact(Vec2::new(410.0, 570.0), 0.9, 1.0);
        assert!(r.broken_now);
        assert!(w.props[0].jetting(), "estourado jorra sem controle");
        let push = w.jet_push_at(Vec2::new(430.0, 470.0));
        assert!(push.x > 0.0, "chafariz também empurra");
    }

    #[test]
    fn passo_fixo_deterministico_entre_fps() {
        let build = || {
            let mut w = world();
            w.spawn(StreetObjectKind::Tree, 700.0, -1.0);
            w.spawn(StreetObjectKind::Hydrant, 300.0, 1.0);
            w.toggle_nearest(Vec2::new(300.0, 620.0));
            w.apply_blast(Vec2::new(680.0, 560.0), 300.0, 3.4);
            w.wind_x = -420.0;
            w
        };
        let mut a = build();
        for _ in 0..48 {
            a.step(1.0 / 24.0);
        }
        let mut b = build();
        for _ in 0..480 {
            b.step(1.0 / 240.0);
        }
        assert!(
            (a.props[0].angle - b.props[0].angle).abs() < 0.02,
            "tombo igual em qualquer fps: {} vs {}",
            a.props[0].angle,
            b.props[0].angle
        );
        assert_eq!(a.props[0].broken, b.props[0].broken);
    }
}
