//! Ambiente e terreno vivos (P7/P8 do mapa de física): zonas de
//! água com empuxo e respingo, gelo escorregadio que racha e
//! quebra, e lama que prende e afunda. Nada é cenário morto
//! (princípio das 22h08): cada zona é animada, tem física
//! própria (tração, velocidade, afundamento, empuxo) e pode ser
//! danificada por golpe/explosão — o gelo quebra de verdade, a
//! água espirra e baixa, a lama espirra e aprofunda.
//!
//! Quem simula consulta `effect_at(x)` para os atores e entrega
//! as zonas aos corpos rígidos (`PhysicsWorld::terrain_zones` /
//! `water_zones`). Determinístico; seek para trás reconstrói.

use anime_core::{Color, Vec2};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainKind {
    Water,
    Ice,
    Mud,
    /// Rio com profundidade e correnteza (ordem 06h12): leito,
    /// margem, fluxo que leva objeto boiando e empurra quem
    /// atravessa, espuma nas pedras.
    River,
    /// Ponte de madeira sobre o rio: travessia seca em arco,
    /// com tablado, corrimão e pilares na água.
    Bridge,
    /// Cachoeira: penhasco com cortina de água caindo, bacia com
    /// espuma e névoa; quem entra embaixo é empurrado para baixo
    /// e para fora, objeto boiando é levado pela saída da bacia.
    Waterfall,
}

/// Material do chão num ponto (máscara de material, etapa 1
/// do mundo 3D): onde há água/lama NÃO existe asfalto embaixo
/// — é terreno escavado. Rua continua rua fora da zona.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainMaterial {
    Asphalt,
    Sidewalk,
    Grass,
    Dirt,
    Riverbed,
    Rock,
}

impl TerrainKind {
    /// Tração do chão: gelo quase não segura, lama segura demais.
    pub fn traction(self) -> f32 {
        match self {
            TerrainKind::Water => 0.45,
            TerrainKind::River => 0.50,
            TerrainKind::Ice => 0.10,
            TerrainKind::Mud => 2.6,
            TerrainKind::Bridge => 0.92,
            TerrainKind::Waterfall => 0.50,
        }
    }
    /// Fração da velocidade de roteiro que o terreno deixa andar.
    pub fn speed_factor(self) -> f32 {
        match self {
            TerrainKind::Water => 0.55,
            TerrainKind::River => 0.62,
            TerrainKind::Ice => 1.05,
            TerrainKind::Mud => 0.38,
            TerrainKind::Bridge => 1.0,
            TerrainKind::Waterfall => 0.50,
        }
    }
    /// Quanto o corpo afunda (fração da profundidade da zona).
    pub fn sink_factor(self) -> f32 {
        match self {
            TerrainKind::Water | TerrainKind::River => 0.0, // pés no leito
            TerrainKind::Ice => 0.0,
            TerrainKind::Mud => 0.45,
            TerrainKind::Bridge | TerrainKind::Waterfall => 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TerrainZone {
    pub kind: TerrainKind,
    pub center_x: f32,
    pub width: f32,
    /// Profundidade visual/física em px já escalados (superfície
    /// da água fica `depth` acima do chão; lama afunda nela).
    pub depth: f32,
    pub target_depth: f32,
    /// Gelo: 1 inteiro, rachaduras conforme cai, 0 quebra e some.
    /// Água/lama: só registra dano (espirro), não somem.
    pub integrity: f32,
    /// Rio: velocidade da correnteza em px/s já escalados
    /// (sinal = direção do fluxo). Outras zonas: 0.
    pub flow: f32,
    pub seed: u32,
    pub age: f32,
}

impl TerrainZone {
    pub fn left(&self) -> f32 {
        self.center_x - self.width * 0.5
    }
    pub fn right(&self) -> f32 {
        self.center_x + self.width * 0.5
    }
    pub fn contains(&self, x: f32) -> bool {
        x >= self.left() && x <= self.right()
    }
    /// 0 na borda, 1 no centro: efeito cheio só no miolo, para
    /// entrar/sair da zona sem salto seco de velocidade.
    pub fn strength_at(&self, x: f32) -> f32 {
        if !self.contains(x) {
            return 0.0;
        }
        let edge = (x - self.left()).min(self.right() - x);
        (edge / (90.0_f32).max(self.width * 0.18)).clamp(0.0, 1.0)
    }
}

/// Efeito do terreno num ponto, já misturado com o chão normal
/// pela força da zona (borda = transição suave).
#[derive(Debug, Clone, Copy)]
pub struct SurfaceEffect {
    pub kind: Option<TerrainKind>,
    pub traction: f32,
    pub speed_factor: f32,
    /// Afundamento visual do corpo em px (lama).
    pub sink_px: f32,
    /// Submersão 0..=1 (água): arrasto e empuxo no corpo.
    pub submersion: f32,
    pub strength: f32,
    /// Correnteza do rio no ponto (px/s escalados, com sinal).
    pub current_x: f32,
    /// Cachoeira: aceleração para baixo sobre quem está sob a
    /// cortina (px/s² escalados, 0 fora dela).
    pub fall_force: f32,
    /// Topo do tablado da ponte sob os pés (INFINITY = chão).
    pub support_y: f32,
}

impl Default for SurfaceEffect {
    fn default() -> Self {
        Self {
            kind: None,
            traction: 1.0,
            speed_factor: 1.0,
            sink_px: 0.0,
            submersion: 0.0,
            strength: 0.0,
            current_x: 0.0,
            fall_force: 0.0,
            support_y: f32::INFINITY,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TerrainReport {
    pub kind: Option<TerrainKind>,
    /// Gelo quebrou e a zona sumiu neste golpe.
    pub broken: bool,
    /// Força do respingo/espirro gerado (0 = nada).
    pub splash: f32,
}

#[derive(Debug, Clone)]
struct Ripple {
    x: f32,
    y: f32,
    radius: f32,
    life: f32,
    max_life: f32,
    kind: TerrainKind,
}

#[derive(Debug, Clone)]
struct Drop {
    pos: Vec2,
    vel: Vec2,
    life: f32,
    kind: TerrainKind,
    size: f32,
}

#[derive(Debug, Clone)]
pub struct EnvironmentWorld {
    pub width: f32,
    pub ground_y: f32,
    pub scale: f32,
    pub zones: Vec<TerrainZone>,
    pub bridges: Vec<TerrainZone>,
    ripples: Vec<Ripple>,
    drops: Vec<Drop>,
    pub time: f32,
    next_seed: u32,
    splash_counter: u32,
}

const MAX_ZONES: usize = 6;

impl EnvironmentWorld {
    pub fn new(width: f32, ground_y: f32, scale: f32) -> Self {
        Self {
            width,
            ground_y,
            scale,
            zones: Vec::new(),
            bridges: Vec::new(),
            ripples: Vec::new(),
            drops: Vec::new(),
            time: 0.0,
            next_seed: 0,
            splash_counter: 0,
        }
    }

    /// Nasce uma zona centrada em `x` (coordenadas já escaladas).
    /// Zona nova por cima de outra do mesmo lugar substitui a
    /// antiga (o roteiro manda no terreno, sem empilhar lama
    /// dentro da água no mesmo ponto).
    pub fn spawn(&mut self, kind: TerrainKind, x: f32, width: f32, depth: f32) -> bool {
        let width = width.clamp(120.0 * self.scale, self.width);
        let depth = depth.clamp(10.0 * self.scale, 150.0 * self.scale);
        self.zones
            .retain(|z| (z.center_x - x).abs() > (z.width + width) * 0.32);
        if self.zones.len() >= MAX_ZONES {
            self.zones.remove(0);
        }
        let seed = self.next_seed;
        self.next_seed += 1;
        self.zones.push(TerrainZone {
            kind,
            center_x: x.clamp(width * 0.5, (self.width - width * 0.5).max(width * 0.5)),
            width,
            depth,
            target_depth: depth,
            integrity: 1.0,
            flow: 0.0,
            seed,
            age: 0.0,
        });
        self.splash(x, 0.7);
        true
    }

    /// Rio com correnteza: `flow` em px/s do roteiro (sinal =
    /// direção; típico 90–220). Profundidade = altura da água.
    pub fn spawn_river(&mut self, x: f32, width: f32, depth: f32, flow: f32) -> bool {
        let ok = self.spawn(TerrainKind::River, x, width, depth);
        if let Some(z) = self.zones.last_mut() {
            z.flow = flow.clamp(-420.0, 420.0) * self.scale;
        }
        ok
    }

    /// Cachoeira: `depth` é a profundidade da bacia, `flow` a
    /// força da queda (sinal = direção da saída da bacia).
    pub fn spawn_waterfall(&mut self, x: f32, width: f32, depth: f32, flow: f32) -> bool {
        let ok = self.spawn(TerrainKind::Waterfall, x, width, depth);
        if let Some(z) = self.zones.last_mut() {
            z.flow = flow.clamp(-420.0, 420.0) * self.scale;
            if z.flow.abs() < 60.0 * self.scale {
                z.flow = 60.0 * self.scale;
            }
        }
        ok
    }

    /// Ponte em arco sobre o rio (não substitui a zona do rio:
    /// a correnteza continua correndo por baixo).
    pub fn spawn_bridge(&mut self, x: f32, width: f32, height: f32) -> bool {
        let width = width.clamp(200.0 * self.scale, self.width);
        self.bridges
            .retain(|z| (z.center_x - x).abs() > width * 0.5);
        let seed = self.next_seed;
        self.next_seed += 1;
        self.bridges.push(TerrainZone {
            kind: TerrainKind::Bridge,
            center_x: x.clamp(width * 0.5, (self.width - width * 0.5).max(width * 0.5)),
            width,
            depth: height.clamp(24.0 * self.scale, 110.0 * self.scale),
            target_depth: height,
            integrity: 1.0,
            flow: 0.0,
            seed,
            age: 0.0,
        });
        true
    }

    /// Altura do tablado da ponte em x (arco suave), se houver.
    pub fn bridge_deck_y(&self, x: f32) -> Option<f32> {
        let b = self.bridges.iter().rev().find(|z| z.contains(x))?;
        let frac = ((x - b.left()) / b.width).clamp(0.0, 1.0);
        Some(self.ground_y - 14.0 * self.scale - b.depth * (std::f32::consts::PI * frac).sin())
    }

    pub fn clear(&mut self) {
        self.zones.clear();
        self.bridges.clear();
        self.ripples.clear();
        self.drops.clear();
    }

    /// Máscara de material: material do chão em `x`, a
    /// `below_ground` px abaixo da linha do chão (0 = superfície).
    /// Zona natural (água/rio/lama/cachoeira) escava o terreno:
    /// margem de grama, terra e leito/pedra no miolo — nunca
    /// asfalto sob a água. Fora da zona: calçada perto do chão,
    /// asfalto mais abaixo (a rua continua rua).
    pub fn material_at(&self, x: f32, below_ground: f32) -> TerrainMaterial {
        for zone in self.zones.iter().rev() {
            if !matches!(
                zone.kind,
                TerrainKind::Water | TerrainKind::River | TerrainKind::Mud | TerrainKind::Waterfall
            ) {
                continue;
            }
            let half = zone.width * 0.5 + 96.0 * self.scale;
            let d = (x - zone.center_x).abs();
            if d > half {
                continue;
            }
            if below_ground < 8.0 * self.scale && d > zone.width * 0.5 {
                return TerrainMaterial::Grass;
            }
            if d <= zone.width * 0.34 {
                return if zone.kind == TerrainKind::Mud {
                    TerrainMaterial::Dirt
                } else {
                    TerrainMaterial::Riverbed
                };
            }
            if below_ground > 70.0 * self.scale {
                return TerrainMaterial::Rock;
            }
            return TerrainMaterial::Dirt;
        }
        if below_ground < 26.0 * self.scale {
            TerrainMaterial::Sidewalk
        } else {
            TerrainMaterial::Asphalt
        }
    }

    pub fn zone_at(&self, x: f32) -> Option<&TerrainZone> {
        self.zones.iter().rev().find(|z| z.contains(x))
    }

    pub fn effect_at(&self, x: f32) -> SurfaceEffect {
        // Sobre a ponte é seco: sem submersão nem correnteza,
        // pés no tablado em arco.
        if let Some(deck_y) = self.bridge_deck_y(x) {
            return SurfaceEffect {
                kind: Some(TerrainKind::Bridge),
                traction: TerrainKind::Bridge.traction(),
                speed_factor: 1.0,
                sink_px: 0.0,
                submersion: 0.0,
                strength: 1.0,
                current_x: 0.0,
                fall_force: 0.0,
                support_y: deck_y,
            };
        }
        let Some(zone) = self.zone_at(x) else {
            return SurfaceEffect::default();
        };
        let s = zone.strength_at(x);
        if s <= 0.0 {
            return SurfaceEffect::default();
        }
        let mix = |normal: f32, zoned: f32| normal + (zoned - normal) * s;
        SurfaceEffect {
            kind: Some(zone.kind),
            traction: mix(1.0, zone.kind.traction()),
            speed_factor: mix(1.0, zone.kind.speed_factor()),
            sink_px: zone.depth * zone.kind.sink_factor() * s,
            submersion: if matches!(
                zone.kind,
                TerrainKind::Water | TerrainKind::River | TerrainKind::Waterfall
            ) {
                (zone.depth / (85.0 * self.scale)).clamp(0.15, 1.0) * s
            } else {
                0.0
            },
            strength: s,
            current_x: match zone.kind {
                TerrainKind::River => zone.flow * s,
                // Saída da bacia da cachoeira leva para fora.
                TerrainKind::Waterfall => zone.flow * 0.38 * s,
                _ => 0.0,
            },
            fall_force: if zone.kind == TerrainKind::Waterfall {
                // Só sob a cortina (miolo da zona) a queda pesa.
                let curtain =
                    1.0 - ((x - zone.center_x).abs() / (zone.width * 0.24)).clamp(0.0, 1.0);
                curtain * curtain * (850.0 + zone.flow.abs() * 2.2) * self.scale
            } else {
                0.0
            },
            support_y: f32::INFINITY,
        }
    }

    /// Zonas para os corpos rígidos: (esquerda, direita, tração)
    /// do chão e (esquerda, direita, superfície_y, profundidade)
    /// da água para o empuxo.
    pub fn friction_zones(&self) -> Vec<(f32, f32, f32)> {
        self.zones
            .iter()
            .map(|z| (z.left(), z.right(), z.kind.traction()))
            .collect()
    }
    pub fn water_zones(&self) -> Vec<(f32, f32, f32, f32)> {
        self.zones
            .iter()
            .filter(|z| {
                matches!(
                    z.kind,
                    TerrainKind::Water | TerrainKind::River | TerrainKind::Waterfall
                )
            })
            .map(|z| (z.left(), z.right(), self.ground_y - z.depth, z.depth))
            .collect()
    }

    /// Correntezas para os corpos rígidos: (esquerda, direita,
    /// superfície_y, fluxo px/s). Objeto boiando é levado.
    pub fn current_zones(&self) -> Vec<(f32, f32, f32, f32)> {
        self.zones
            .iter()
            .filter(|z| matches!(z.kind, TerrainKind::River | TerrainKind::Waterfall))
            .map(|z| {
                (
                    z.left(),
                    z.right(),
                    self.ground_y - z.depth,
                    if z.kind == TerrainKind::Waterfall {
                        z.flow * 0.38
                    } else {
                        z.flow
                    },
                )
            })
            .collect()
    }

    /// Respingo/espirro determinístico no ponto (ator entrando,
    /// objeto caindo, golpe): ondulações + gotas com gravidade.
    pub fn splash(&mut self, x: f32, strength: f32) {
        let Some(zone) = self.zone_at(x).cloned() else {
            return;
        };
        let strength = strength.clamp(0.1, 3.0);
        let surface_y = match zone.kind {
            TerrainKind::Water | TerrainKind::River | TerrainKind::Waterfall => {
                self.ground_y - zone.depth
            }
            _ => self.ground_y - zone.depth * 0.25,
        };
        self.ripples.push(Ripple {
            x,
            y: surface_y,
            radius: 8.0 * self.scale,
            life: 0.9,
            max_life: 0.9,
            kind: zone.kind,
        });
        let count = (10.0 * strength) as usize;
        for i in 0..count {
            self.splash_counter = self.splash_counter.wrapping_add(1);
            let n = self.splash_counter as f32;
            let spread = ((n * 12.9898).sin() * 43758.547).fract() - 0.5;
            let up = 0.55 + ((n * 78.233).sin() * 12543.21).fract().abs() * 0.75;
            self.drops.push(Drop {
                pos: Vec2::new(x + spread * 46.0 * self.scale, surface_y),
                vel: Vec2::new(
                    spread * 340.0 * strength * self.scale,
                    -up * 330.0 * strength * self.scale,
                ),
                life: 0.75,
                kind: zone.kind,
                size: (2.2 + (i % 3) as f32) * self.scale,
            });
        }
        if self.drops.len() > 420 {
            self.drops.drain(..self.drops.len() - 420);
        }
        if self.ripples.len() > 60 {
            self.ripples.drain(..self.ripples.len() - 60);
        }
    }

    /// Golpe/explosão no terreno: gelo racha e quebra (some,
    /// virando respingo), água espirra e baixa um pouco, lama
    /// espirra e aprofunda. Devolve o que aconteceu p/ FX/som.
    pub fn damage_at(&mut self, x: f32, force: f32) -> TerrainReport {
        // Ponte destrutível: golpe forte racha e derruba o tablado.
        if let Some(bi) = self.bridges.iter().rposition(|z| z.contains(x)) {
            self.bridges[bi].integrity -= force.clamp(0.0, 12.0) * 0.16;
            let broken = self.bridges[bi].integrity <= 0.0;
            if broken {
                self.bridges.remove(bi);
            }
            return TerrainReport {
                kind: Some(TerrainKind::Bridge),
                broken,
                splash: force,
            };
        }
        let Some(idx) = self.zones.iter().rposition(|z| z.contains(x)) else {
            return TerrainReport::default();
        };
        let kind = self.zones[idx].kind;
        let force = force.clamp(0.0, 12.0);
        let mut report = TerrainReport {
            kind: Some(kind),
            broken: false,
            splash: force,
        };
        match kind {
            TerrainKind::Ice => {
                self.zones[idx].integrity -= force * 0.24;
                if self.zones[idx].integrity <= 0.0 {
                    self.zones.remove(idx);
                    report.broken = true;
                }
            }
            TerrainKind::Water | TerrainKind::River | TerrainKind::Waterfall => {
                let z = &mut self.zones[idx];
                z.depth = (z.depth - force * 4.0 * self.scale).max(14.0 * self.scale);
            }
            TerrainKind::Bridge => {}
            TerrainKind::Mud => {
                let z = &mut self.zones[idx];
                z.depth = (z.depth + force * 2.0 * self.scale).min(120.0 * self.scale);
                z.target_depth = z.depth;
            }
        }
        if kind != TerrainKind::Ice || report.broken {
            // Gelo só espirra quando quebra; rachando, só trinca.
            if report.broken {
                // Sem zona não há splash(): gotas de gelo direto.
                for i in 0..26 {
                    let n = (self.splash_counter + i as u32) as f32;
                    let spread = ((n * 12.9898).sin() * 43758.547).fract() - 0.5;
                    self.drops.push(Drop {
                        pos: Vec2::new(
                            x + spread * 160.0 * self.scale,
                            self.ground_y - 8.0 * self.scale,
                        ),
                        vel: Vec2::new(
                            spread * 520.0 * self.scale,
                            -(180.0 + (i % 5) as f32 * 55.0) * self.scale,
                        ),
                        life: 0.8,
                        kind: TerrainKind::Ice,
                        size: (2.4 + (i % 3) as f32) * self.scale,
                    });
                }
                self.splash_counter += 26;
            } else {
                self.splash(x, force * 0.8);
            }
        }
        report
    }

    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.time += dt;
        for zone in &mut self.zones {
            zone.age += dt;
            // Água volta ao nível devagar; gelo racha mas se
            // recongela devagar se ninguém continuar batendo.
            let k = 1.0 - (-0.25 * dt).exp();
            zone.depth += (zone.target_depth - zone.depth) * k;
            if zone.kind == TerrainKind::Ice && zone.integrity > 0.0 {
                zone.integrity = (zone.integrity + dt * 0.012).min(1.0);
            }
        }
        for ripple in &mut self.ripples {
            ripple.life -= dt;
            ripple.radius += dt * 95.0 * self.scale;
        }
        self.ripples.retain(|r| r.life > 0.0);
        // Névoa/respingo contínuo da cachoeira: gotas nascem na
        // base da cortina e sobem, determinísticas pelo contador.
        let falls: Vec<(f32, f32, f32)> = self
            .zones
            .iter()
            .filter(|z| z.kind == TerrainKind::Waterfall)
            .map(|z| (z.center_x, z.width, z.depth))
            .collect();
        for (cx, w, depth) in falls {
            for _ in 0..2 {
                self.splash_counter = self.splash_counter.wrapping_add(1);
                let n = self.splash_counter as f32;
                let spread = ((n * 12.9898).sin() * 43758.547).fract() - 0.5;
                self.drops.push(Drop {
                    pos: Vec2::new(cx + spread * w * 0.42, self.ground_y - depth * 0.7),
                    vel: Vec2::new(
                        spread * 190.0 * self.scale,
                        -(120.0 + ((n * 78.233).sin() * 12543.21).fract().abs() * 190.0)
                            * self.scale,
                    ),
                    life: 0.85,
                    kind: TerrainKind::Waterfall,
                    size: (2.6 + (self.splash_counter % 3) as f32) * self.scale,
                });
            }
        }
        if self.drops.len() > 520 {
            self.drops.drain(..self.drops.len() - 520);
        }
        let gravity = 1500.0 * self.scale;
        for drop in &mut self.drops {
            drop.life -= dt;
            drop.vel.y += gravity * dt;
            drop.pos += drop.vel * dt;
        }
        self.drops
            .retain(|d| d.life > 0.0 && d.pos.y < self.ground_y + 30.0 * self.scale);
    }
}

// ---------- desenho ----------

fn paint(color: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(tiny_skia::Color::from_rgba8(
        color.r, color.g, color.b, color.a,
    ));
    p.anti_alias = true;
    p
}

fn fill_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, h) {
        pixmap.fill_rect(rect, &paint(color), Transform::identity(), None);
    }
}

fn fill_ellipse(pixmap: &mut Pixmap, cx: f32, cy: f32, rx: f32, ry: f32, color: Color) {
    if rx <= 0.0 || ry <= 0.0 {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(cx - rx, cy);
    pb.cubic_to(
        cx - rx,
        cy - ry * 0.55,
        cx - rx * 0.55,
        cy - ry,
        cx,
        cy - ry,
    );
    pb.cubic_to(
        cx + rx * 0.55,
        cy - ry,
        cx + rx,
        cy - ry * 0.55,
        cx + rx,
        cy,
    );
    pb.cubic_to(
        cx + rx,
        cy + ry * 0.55,
        cx + rx * 0.55,
        cy + ry,
        cx,
        cy + ry,
    );
    pb.cubic_to(
        cx - rx * 0.55,
        cy + ry,
        cx - rx,
        cy + ry * 0.55,
        cx - rx,
        cy,
    );
    pb.close();
    if let Some(path) = pb.finish() {
        pixmap.fill_path(
            &path,
            &paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn fill_poly(pixmap: &mut Pixmap, points: &[Vec2], color: Color) {
    let mut pb = PathBuilder::new();
    if let Some(first) = points.first() {
        pb.move_to(first.x, first.y);
        for p in &points[1..] {
            pb.line_to(p.x, p.y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            pixmap.fill_path(
                &path,
                &paint(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
}

fn stroke_line(pixmap: &mut Pixmap, a: Vec2, b: Vec2, width: f32, color: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(a.x, a.y);
    pb.line_to(b.x, b.y);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: width.max(0.6),
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
    }
}

fn hash01(n: f32) -> f32 {
    ((n * 12.9898).sin() * 43758.547).fract().abs()
}

/// Camada de trás: a bacia do terreno sobre a rua, atrás dos
/// personagens e objetos (água profunda, placa de gelo, poça de
/// lama com bolhas).
/// Área natural própria da água/lama (correção 07h09 do
/// Jhonatan): lago/rio/lama/cachoeira NÃO ficam em cima do
/// asfalto. A zona nasce em terreno escavado com margem de
/// terra, grama e pedra, transição saindo da calçada e
/// meio-fio interrompido só ali — a rua continua rua dos
/// dois lados, sem faixa nem asfalto sob a água.
fn draw_natural_terrain(
    pixmap: &mut Pixmap,
    zone: &TerrainZone,
    offset: Vec2,
    ground: f32,
    scale: f32,
    time: f32,
) {
    let cx = zone.center_x + offset.x;
    let half = zone.width * 0.5 + 96.0 * scale;
    let left = cx - half;
    let right = cx + half;
    let bottom = ground + 190.0 * scale;
    // Terra escavada cobrindo o asfalto sob a zona (trapézio
    // com fuga: mais largo na frente, como o chão em perspectiva).
    fill_poly(
        pixmap,
        &[
            Vec2::new(left + 26.0 * scale, ground - 4.0 * scale),
            Vec2::new(right - 26.0 * scale, ground - 4.0 * scale),
            Vec2::new(right + 34.0 * scale, bottom),
            Vec2::new(left - 34.0 * scale, bottom),
        ],
        Color::rgb(92, 70, 46),
    );
    // Faixas de terra úmida e cascalho.
    for i in 0..5 {
        let t = i as f32 / 5.0;
        let y = ground + 14.0 * scale + t * 150.0 * scale;
        let spread = 26.0 * scale - t * 60.0 * scale;
        fill_rect(
            pixmap,
            left + spread,
            y,
            (right - left) - spread * 2.0,
            7.0 * scale,
            if i % 2 == 0 {
                Color::rgba(66, 50, 34, 150)
            } else {
                Color::rgba(128, 104, 72, 130)
            },
        );
    }
    // Margem de grama no topo e nas bordas, com tufos animados.
    fill_rect(
        pixmap,
        left + 18.0 * scale,
        ground - 10.0 * scale,
        (right - left) - 36.0 * scale,
        13.0 * scale,
        Color::rgb(62, 122, 64),
    );
    for i in 0..44 {
        let n = zone.seed as f32 * 41.0 + i as f32;
        let fx = hash01(n);
        let x = left + 24.0 * scale + fx * ((right - left) - 48.0 * scale);
        let sway = (time * 2.2 + n).sin() * 2.4 * scale;
        let hgt = (9.0 + hash01(n * 3.0) * 13.0) * scale;
        stroke_line(
            pixmap,
            Vec2::new(x, ground + 2.0 * scale),
            Vec2::new(x + sway, ground + 2.0 * scale - hgt),
            2.0 * scale,
            if i % 3 == 0 {
                Color::rgb(84, 152, 76)
            } else {
                Color::rgb(52, 110, 58)
            },
        );
    }
    // Pedras da margem e meio-fio interrompido com pedras de
    // transição saindo da calçada dos dois lados.
    for i in 0..18 {
        let n = zone.seed as f32 * 53.0 + i as f32;
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let x = cx + side * (zone.width * 0.5 + (18.0 + hash01(n) * 66.0) * scale);
        let y = ground + (6.0 + hash01(n * 7.0) * 96.0) * scale;
        fill_ellipse(
            pixmap,
            x,
            y,
            (9.0 + hash01(n * 11.0) * 13.0) * scale,
            (5.0 + hash01(n * 13.0) * 6.0) * scale,
            Color::rgb(104, 106, 112),
        );
        fill_ellipse(
            pixmap,
            x - 3.0 * scale,
            y - 3.0 * scale,
            6.0 * scale,
            3.0 * scale,
            Color::rgba(168, 172, 180, 190),
        );
    }
    for side in [-1.0f32, 1.0] {
        // Blocos do meio-fio quebrado na entrada do terreno.
        for i in 0..3 {
            let x = cx + side * (half - (8.0 + i as f32 * 24.0) * scale);
            fill_rect(
                pixmap,
                x - 10.0 * scale,
                ground + (16.0 + i as f32 * 7.0) * scale,
                20.0 * scale,
                8.0 * scale,
                Color::rgb(150, 148, 142),
            );
        }
    }
}

pub fn draw_environment_back(pixmap: &mut Pixmap, env: &EnvironmentWorld, offset: Vec2, time: f32) {
    let scale = env.scale;
    let ground = env.ground_y + offset.y;
    for zone in &env.zones {
        if matches!(
            zone.kind,
            TerrainKind::Water | TerrainKind::River | TerrainKind::Mud | TerrainKind::Waterfall
        ) {
            draw_natural_terrain(pixmap, zone, offset, ground, scale, time);
        }
        let left = zone.left() + offset.x;
        let right = zone.right() + offset.x;
        let cx = zone.center_x + offset.x;
        let w = zone.width;
        match zone.kind {
            TerrainKind::Water => {
                let surface = ground - zone.depth;
                // Bacia escavada: margens inclinadas de pedra
                // molhada, não um bloco retangular sobre a rua.
                let inset = 34.0 * scale;
                fill_ellipse(
                    pixmap,
                    cx,
                    ground + 18.0 * scale,
                    w * 0.53,
                    zone.depth * 0.55 + 22.0 * scale,
                    Color::rgba(52, 58, 62, 235),
                );
                fill_poly(
                    pixmap,
                    &[
                        Vec2::new(left + inset, surface),
                        Vec2::new(left + w - inset, surface),
                        Vec2::new(left + w - 6.0 * scale, ground + 20.0 * scale),
                        Vec2::new(left + 6.0 * scale, ground + 20.0 * scale),
                    ],
                    Color::rgba(20, 82, 128, 232),
                );
                // Margens: pedras e terra molhada nas bordas.
                for side in [left + 12.0 * scale, left + w - 12.0 * scale] {
                    for i in 0..4 {
                        let n = zone.seed as f32 * 7.0 + i as f32 + side;
                        fill_ellipse(
                            pixmap,
                            side + (hash01(n) - 0.5) * 22.0 * scale,
                            surface + 8.0 * scale + i as f32 * zone.depth * 0.22,
                            (13.0 + hash01(n + 1.0) * 10.0) * scale,
                            7.0 * scale,
                            Color::rgba(74, 80, 84, 240),
                        );
                    }
                }
                // Bandas de profundidade + cáusticas animadas.
                for band in 0..4 {
                    let y = surface + zone.depth * (0.22 + band as f32 * 0.2);
                    fill_rect(
                        pixmap,
                        left + 30.0 * scale,
                        y,
                        w - 60.0 * scale,
                        5.0 * scale,
                        Color::rgba(80, 175, 225, 75),
                    );
                }
                for i in 0..14 {
                    let n = zone.seed as f32 * 31.0 + i as f32;
                    let x = left
                        + hash01(n) * w
                        + (time * (18.0 + hash01(n + 9.0) * 22.0)) % (60.0 * scale);
                    let y = surface + 10.0 * scale + hash01(n + 4.0) * zone.depth * 0.8;
                    let len = (16.0 + hash01(n + 7.0) * 30.0) * scale;
                    stroke_line(
                        pixmap,
                        Vec2::new(x, y),
                        Vec2::new(x + len, y),
                        2.0 * scale,
                        Color::rgba(170, 225, 255, 95),
                    );
                }
                // Pedras do fundo.
                for i in 0..9 {
                    let n = zone.seed as f32 * 17.0 + i as f32 * 3.0;
                    fill_ellipse(
                        pixmap,
                        left + hash01(n) * w,
                        ground + 6.0 * scale,
                        (12.0 + hash01(n + 1.0) * 18.0) * scale,
                        6.0 * scale,
                        Color::rgba(44, 62, 78, 200),
                    );
                }
            }
            TerrainKind::River => {
                let surface = ground - zone.depth;
                // Leito escavado com margem de terra/pedra e
                // profundidade em bandas (claro na margem,
                // escuro no meio do canal).
                fill_ellipse(
                    pixmap,
                    cx,
                    ground + 20.0 * scale,
                    w * 0.54,
                    zone.depth * 0.58 + 24.0 * scale,
                    Color::rgba(62, 54, 40, 245),
                );
                fill_poly(
                    pixmap,
                    &[
                        Vec2::new(left + 26.0 * scale, surface),
                        Vec2::new(left + w - 26.0 * scale, surface),
                        Vec2::new(left + w - 4.0 * scale, ground + 22.0 * scale),
                        Vec2::new(left + 4.0 * scale, ground + 22.0 * scale),
                    ],
                    Color::rgba(16, 74, 118, 238),
                );
                // Plano da superfície em perspectiva (elipse):
                // o rio tem topo, não é parede azul.
                fill_ellipse(
                    pixmap,
                    cx,
                    surface + 7.0 * scale,
                    w * 0.475,
                    zone.depth * 0.17,
                    Color::rgba(86, 178, 226, 205),
                );
                fill_ellipse(
                    pixmap,
                    cx,
                    surface + 4.0 * scale,
                    w * 0.40,
                    zone.depth * 0.11,
                    Color::rgba(140, 212, 246, 150),
                );
                for band in 0..4 {
                    let inset = (0.30 - band as f32 * 0.07) * w;
                    let y = surface + zone.depth * (0.16 + band as f32 * 0.21);
                    fill_ellipse(
                        pixmap,
                        cx,
                        y,
                        (w * 0.5 - inset).max(10.0 * scale),
                        7.0 * scale,
                        Color::rgba(38 + band * 16, 116 + band * 18, 168, 88),
                    );
                }
                // Correnteza visível: riscos de fluxo viajando na
                // direção e velocidade reais do rio.
                let dir = if zone.flow >= 0.0 { 1.0 } else { -1.0 };
                for i in 0..26 {
                    let n = zone.seed as f32 * 43.0 + i as f32 * 3.7;
                    let speed = zone.flow.abs().max(30.0 * scale) * (0.55 + hash01(n + 5.0) * 0.7);
                    let travel = (hash01(n) * w + time * speed * dir).rem_euclid(w.max(1.0));
                    let x = left + travel;
                    let y = surface + 8.0 * scale + hash01(n + 2.0) * zone.depth * 0.82;
                    let len = (22.0 + hash01(n + 7.0) * 44.0) * scale;
                    stroke_line(
                        pixmap,
                        Vec2::new(x, y),
                        Vec2::new(x + len * dir, y + 1.5 * scale),
                        2.4 * scale,
                        Color::rgba(185, 232, 255, 130),
                    );
                }
                // Pedras no leito com espuma a jusante.
                for i in 0..8 {
                    let n = zone.seed as f32 * 29.0 + i as f32 * 5.1;
                    let x = left + (0.08 + hash01(n) * 0.84) * w;
                    let y = ground + 2.0 * scale - hash01(n + 3.0) * zone.depth * 0.35;
                    fill_ellipse(
                        pixmap,
                        x,
                        y,
                        (14.0 + hash01(n + 1.0) * 16.0) * scale,
                        8.0 * scale,
                        Color::rgba(78, 86, 92, 245),
                    );
                    fill_ellipse(
                        pixmap,
                        x - 4.0 * scale,
                        y - 4.0 * scale,
                        9.0 * scale,
                        4.0 * scale,
                        Color::rgba(118, 128, 134, 220),
                    );
                    for f in 0..4 {
                        let fx = x + dir
                            * (16.0 + f as f32 * 13.0 + (time * 26.0 + f as f32 * 7.0) % 9.0)
                            * scale;
                        fill_ellipse(
                            pixmap,
                            fx,
                            y - 5.0 * scale,
                            7.0 * scale,
                            2.6 * scale,
                            Color::rgba(240, 252, 255, 175),
                        );
                    }
                }
                // Margens com pedras e capim alto.
                for side in [left + 10.0 * scale, left + w - 10.0 * scale] {
                    for i in 0..5 {
                        let n = zone.seed as f32 * 61.0 + i as f32 + side;
                        fill_ellipse(
                            pixmap,
                            side + (hash01(n) - 0.5) * 34.0 * scale,
                            surface + 2.0 * scale + i as f32 * 9.0 * scale,
                            (15.0 + hash01(n + 1.0) * 13.0) * scale,
                            8.0 * scale,
                            Color::rgba(92, 98, 102, 248),
                        );
                    }
                    for i in 0..13 {
                        let n = zone.seed as f32 * 53.0 + i as f32 + side;
                        let gx = side + (hash01(n) - 0.5) * 30.0 * scale;
                        stroke_line(
                            pixmap,
                            Vec2::new(gx, surface + 6.0 * scale),
                            Vec2::new(
                                gx + (hash01(n + 2.0) - 0.5) * 14.0 * scale,
                                surface - (14.0 + hash01(n + 4.0) * 16.0) * scale,
                            ),
                            2.2 * scale,
                            Color::rgba(74, 150, 78, 230),
                        );
                    }
                }
            }
            TerrainKind::Waterfall => {
                // Penhasco de pedra dos dois lados + lábio no topo,
                // cortina de água caindo com riscos animados na
                // velocidade da queda, bacia com espuma e névoa.
                let surface = ground - zone.depth;
                let fall_h = 330.0 * scale;
                let top = surface - fall_h;
                let curtain_w = w * 0.44;
                let cl = cx - curtain_w * 0.5;
                // Bacia escavada.
                fill_ellipse(
                    pixmap,
                    cx,
                    ground + 18.0 * scale,
                    w * 0.54,
                    zone.depth * 0.55 + 24.0 * scale,
                    Color::rgba(46, 54, 58, 238),
                );
                fill_ellipse(
                    pixmap,
                    cx,
                    surface + 10.0 * scale,
                    w * 0.50,
                    zone.depth * 0.42 + 14.0 * scale,
                    Color::rgba(24, 96, 150, 242),
                );
                fill_ellipse(
                    pixmap,
                    cx,
                    surface + 6.0 * scale,
                    w * 0.44,
                    zone.depth * 0.34 + 10.0 * scale,
                    Color::rgba(46, 138, 196, 235),
                );
                // Penhascos com estratos e musgo.
                for side in [-1.0f32, 1.0] {
                    let outer = cx + side * w * 0.62;
                    let inner = cx + side * curtain_w * 0.52;
                    fill_poly(
                        pixmap,
                        &[
                            Vec2::new(outer, ground + 16.0 * scale),
                            Vec2::new(cx + side * w * 0.50, top + 26.0 * scale),
                            Vec2::new(inner, top + 8.0 * scale),
                            Vec2::new(inner + side * 16.0 * scale, ground + 10.0 * scale),
                        ],
                        Color::rgb(92, 80, 70),
                    );
                    for i in 0..7 {
                        let t = i as f32 / 7.0;
                        let y = top + 34.0 * scale + t * (ground - top - 40.0 * scale);
                        let x0 = inner + side * (6.0 + t * 30.0) * scale;
                        stroke_line(
                            pixmap,
                            Vec2::new(x0, y),
                            Vec2::new(cx + side * w * (0.56 - t * 0.05), y + 10.0 * scale),
                            3.0 * scale,
                            Color::rgba(38, 40, 48, 150),
                        );
                        if i % 2 == 0 {
                            fill_ellipse(
                                pixmap,
                                x0 + side * 26.0 * scale,
                                y - 4.0 * scale,
                                22.0 * scale,
                                7.0 * scale,
                                Color::rgba(62, 116, 66, 190),
                            );
                        }
                    }
                }
                // Riozinho no topo chegando ao lábio.
                fill_rect(
                    pixmap,
                    cl - 14.0 * scale,
                    top - 10.0 * scale,
                    curtain_w + 28.0 * scale,
                    14.0 * scale,
                    Color::rgb(96, 84, 74),
                );
                fill_rect(
                    pixmap,
                    cl,
                    top - 8.0 * scale,
                    curtain_w,
                    9.0 * scale,
                    Color::rgba(96, 180, 228, 245),
                );
                // Cortina: véu + riscos caindo (deslocamento por tempo).
                fill_rect(
                    pixmap,
                    cl,
                    top,
                    curtain_w,
                    surface - top + 8.0 * scale,
                    Color::rgba(126, 198, 242, 196),
                );
                fill_rect(
                    pixmap,
                    cl + curtain_w * 0.22,
                    top,
                    curtain_w * 0.56,
                    surface - top + 8.0 * scale,
                    Color::rgba(196, 234, 252, 170),
                );
                fill_rect(
                    pixmap,
                    cl + curtain_w * 0.40,
                    top,
                    curtain_w * 0.20,
                    surface - top + 8.0 * scale,
                    Color::rgba(244, 252, 255, 190),
                );
                let fall_speed = 620.0 + zone.flow.abs() * 1.6;
                for i in 0..26 {
                    let fx = (i as f32 + hash01(zone.seed as f32 * 31.0 + i as f32) * 0.7) / 26.0;
                    let x = cl + fx * curtain_w;
                    let len = (46.0 + hash01(i as f32 * 7.0 + zone.seed as f32) * 70.0) * scale;
                    let span = surface - top;
                    let y0 = top + ((hash01(i as f32 * 13.0) * span + time * fall_speed) % span);
                    let bright = i % 3 == 0;
                    stroke_line(
                        pixmap,
                        Vec2::new(x, y0),
                        Vec2::new(x + 2.0 * scale, (y0 + len).min(surface + 6.0 * scale)),
                        if bright { 3.4 } else { 2.0 } * scale,
                        if bright {
                            Color::rgba(240, 252, 255, 225)
                        } else {
                            Color::rgba(170, 222, 250, 165)
                        },
                    );
                }
                // Espuma e névoa na base.
                for i in 0..14 {
                    let n = zone.seed as f32 * 17.0 + i as f32;
                    let x = cx + (hash01(n) - 0.5) * curtain_w * 1.5;
                    let pulse = 0.6 + 0.4 * (time * 5.0 + n).sin().abs();
                    fill_ellipse(
                        pixmap,
                        x,
                        surface + 4.0 * scale,
                        (16.0 + hash01(n * 3.0) * 22.0) * scale * pulse,
                        6.0 * scale,
                        Color::rgba(242, 252, 255, 205),
                    );
                }
                for i in 0..6 {
                    let n = zone.seed as f32 * 23.0 + i as f32;
                    let x = cx + (hash01(n) - 0.5) * curtain_w * 1.7;
                    let rise = ((time * 26.0 + hash01(n * 5.0) * 90.0) % 90.0) * scale;
                    fill_ellipse(
                        pixmap,
                        x,
                        surface - rise,
                        (26.0 + hash01(n) * 26.0) * scale,
                        11.0 * scale,
                        Color::rgba(225, 244, 255, (58.0 * (1.0 - rise / (90.0 * scale))) as u8),
                    );
                }
            }
            TerrainKind::Bridge => {}
            TerrainKind::Ice => {
                let top = ground - 16.0 * scale;
                fill_ellipse(
                    pixmap,
                    cx,
                    ground + 14.0 * scale,
                    w * 0.53,
                    28.0 * scale,
                    Color::rgba(105, 165, 205, 220),
                );
                // Placa grossa: face frontal azulada + topo claro.
                fill_poly(
                    pixmap,
                    &[
                        Vec2::new(left + 14.0 * scale, top),
                        Vec2::new(left + w - 14.0 * scale, top),
                        Vec2::new(left + w, ground + 16.0 * scale),
                        Vec2::new(left, ground + 16.0 * scale),
                    ],
                    Color::rgba(130, 195, 235, 245),
                );
                fill_ellipse(
                    pixmap,
                    cx,
                    top + 3.0 * scale,
                    w * 0.49,
                    10.0 * scale,
                    Color::rgba(215, 242, 255, 250),
                );
                fill_rect(
                    pixmap,
                    left + 10.0 * scale,
                    top,
                    w - 20.0 * scale,
                    5.0 * scale,
                    Color::rgba(245, 253, 255, 250),
                );
                // Facetas e brilho diagonal.
                for i in 0..10 {
                    let n = zone.seed as f32 * 23.0 + i as f32;
                    let x = left + hash01(n) * w;
                    stroke_line(
                        pixmap,
                        Vec2::new(x, top + 3.0 * scale),
                        Vec2::new(x + 42.0 * scale, top + 15.0 * scale),
                        2.0 * scale,
                        Color::rgba(255, 255, 255, 130),
                    );
                }
                // Rachaduras proporcionais ao dano.
                let cracks = ((1.0 - zone.integrity) * 16.0) as usize;
                for i in 0..cracks {
                    let n = zone.seed as f32 * 41.0 + i as f32 * 7.0;
                    let x = left + hash01(n) * w;
                    let y = top + 5.0 * scale + hash01(n + 2.0) * 20.0 * scale;
                    let mut p = Vec2::new(x, y);
                    for seg in 0..3 {
                        let q = p + Vec2::new(
                            (hash01(n + seg as f32) - 0.3) * 54.0 * scale,
                            (hash01(n + seg as f32 + 5.0) - 0.5) * 9.0 * scale,
                        );
                        stroke_line(pixmap, p, q, 1.8 * scale, Color::rgba(70, 120, 160, 220));
                        p = q;
                    }
                }
            }
            TerrainKind::Mud => {
                fill_ellipse(
                    pixmap,
                    cx,
                    ground + 12.0 * scale,
                    w * 0.53,
                    zone.depth * 0.55 + 24.0 * scale,
                    Color::rgba(58, 36, 20, 245),
                );
                fill_ellipse(
                    pixmap,
                    cx,
                    ground - 2.0 * scale,
                    w * 0.48,
                    zone.depth * 0.5 + 16.0 * scale,
                    Color::rgba(96, 62, 34, 250),
                );
                fill_ellipse(
                    pixmap,
                    cx - w * 0.12,
                    ground - 8.0 * scale,
                    w * 0.31,
                    zone.depth * 0.36 + 10.0 * scale,
                    Color::rgba(128, 86, 46, 240),
                );
                // Pegadas afundadas na lama.
                for i in 0..7 {
                    let n = zone.seed as f32 * 37.0 + i as f32;
                    fill_ellipse(
                        pixmap,
                        left + hash01(n) * w,
                        ground + 4.0 * scale + hash01(n + 2.0) * 14.0 * scale,
                        13.0 * scale,
                        5.0 * scale,
                        Color::rgba(52, 32, 18, 220),
                    );
                }
                // Bolhas estourando devagar + brilho molhado.
                for i in 0..12 {
                    let n = zone.seed as f32 * 29.0 + i as f32;
                    let x = left + hash01(n) * w;
                    let phase = (time * (0.5 + hash01(n + 3.0)) + hash01(n + 6.0)).fract();
                    let r = (3.0 + phase * 7.0) * scale;
                    fill_ellipse(
                        pixmap,
                        x,
                        ground + 2.0 * scale + hash01(n + 8.0) * 16.0 * scale,
                        r,
                        r * 0.55,
                        Color::rgba(150, 108, 62, (170.0 * (1.0 - phase)) as u8),
                    );
                }
                for i in 0..7 {
                    let n = zone.seed as f32 * 13.0 + i as f32;
                    let x = left + hash01(n) * w;
                    stroke_line(
                        pixmap,
                        Vec2::new(x, ground - 2.0 * scale),
                        Vec2::new(x + 34.0 * scale, ground - 2.0 * scale),
                        2.4 * scale,
                        Color::rgba(210, 170, 115, 110),
                    );
                }
            }
        }
        let _ = right;
    }
    // Ponte de madeira em arco sobre o rio: pilares na água,
    // tablado de pranchas seguindo o arco, corrimão com postes
    // e sombra sobre a correnteza.
    for b in &env.bridges {
        let left = b.left() + offset.x;
        let deck =
            |frac: f32| ground - 14.0 * scale - b.depth * (std::f32::consts::PI * frac).sin();
        for frac in [0.22f32, 0.5, 0.78] {
            let x = left + b.width * frac;
            fill_rect(
                pixmap,
                x - 7.0 * scale,
                deck(frac),
                14.0 * scale,
                ground + 16.0 * scale - deck(frac),
                Color::rgb(96, 70, 44),
            );
            fill_ellipse(
                pixmap,
                x,
                ground - 6.0 * scale,
                22.0 * scale,
                5.0 * scale,
                Color::rgba(240, 252, 255, 120),
            );
        }
        let steps = 18;
        for i in 0..steps {
            let f0 = i as f32 / steps as f32;
            let f1 = (i + 1) as f32 / steps as f32;
            let (x0, y0) = (left + b.width * f0, deck(f0));
            let (x1, y1) = (left + b.width * f1, deck(f1));
            fill_poly(
                pixmap,
                &[
                    Vec2::new(x0, y0),
                    Vec2::new(x1, y1),
                    Vec2::new(x1, y1 + 13.0 * scale),
                    Vec2::new(x0, y0 + 13.0 * scale),
                ],
                if i % 2 == 0 {
                    Color::rgb(154, 112, 68)
                } else {
                    Color::rgb(138, 98, 58)
                },
            );
            stroke_line(
                pixmap,
                Vec2::new(x0, y0),
                Vec2::new(x1, y1),
                2.4 * scale,
                Color::rgb(196, 152, 96),
            );
        }
        // Corrimão: postes + duas travessas seguindo o arco.
        for i in 0..=9 {
            let frac = i as f32 / 9.0;
            let x = left + b.width * frac;
            stroke_line(
                pixmap,
                Vec2::new(x, deck(frac)),
                Vec2::new(x, deck(frac) - 46.0 * scale),
                4.5 * scale,
                Color::rgb(110, 80, 50),
            );
        }
        for lift in [46.0f32, 26.0] {
            for i in 0..steps {
                let f0 = i as f32 / steps as f32;
                let f1 = (i + 1) as f32 / steps as f32;
                stroke_line(
                    pixmap,
                    Vec2::new(left + b.width * f0, deck(f0) - lift * scale),
                    Vec2::new(left + b.width * f1, deck(f1) - lift * scale),
                    4.0 * scale,
                    Color::rgb(128, 94, 58),
                );
            }
        }
    }
}

/// Camada da frente: véu translúcido da água sobre as pernas de
/// quem está dentro (submersão visível), superfície ondulando,
/// ondulações, gotas do respingo e borda brilhante da lama.
pub fn draw_environment_front(
    pixmap: &mut Pixmap,
    env: &EnvironmentWorld,
    offset: Vec2,
    time: f32,
) {
    let scale = env.scale;
    let ground = env.ground_y + offset.y;
    for zone in &env.zones {
        let left = zone.left() + offset.x;
        let w = zone.width;
        match zone.kind {
            TerrainKind::Water | TerrainKind::River | TerrainKind::Waterfall => {
                let surface = ground - zone.depth;
                // Véu com borda superior ondulada (bug 5): nada de
                // retângulo de água sobre a rua.
                let mut veil: Vec<Vec2> = (0..=20)
                    .map(|i| {
                        let fx = i as f32 / 20.0;
                        Vec2::new(
                            left + 34.0 * scale + fx * (w - 68.0 * scale),
                            surface
                                + (fx * 17.0 + time * 4.2 + zone.seed as f32).sin() * 3.2 * scale,
                        )
                    })
                    .collect();
                veil.push(Vec2::new(left + w - 6.0 * scale, ground + 20.0 * scale));
                veil.push(Vec2::new(left + 6.0 * scale, ground + 20.0 * scale));
                fill_poly(pixmap, &veil, Color::rgba(52, 150, 215, 78));
                // Superfície ondulando (seno viajante) + espuma.
                let steps = 26;
                let mut prev: Option<Vec2> = None;
                for i in 0..=steps {
                    let fx = i as f32 / steps as f32;
                    let x = left + 34.0 * scale + fx * (w - 68.0 * scale);
                    let y =
                        surface + (fx * 17.0 + time * 4.2 + zone.seed as f32).sin() * 3.2 * scale;
                    if let Some(p) = prev {
                        stroke_line(
                            pixmap,
                            p,
                            Vec2::new(x, y),
                            3.2 * scale,
                            Color::rgba(205, 240, 255, 215),
                        );
                    }
                    prev = Some(Vec2::new(x, y));
                }
                for i in 0..10 {
                    let n = zone.seed as f32 * 19.0 + i as f32;
                    let x = left + ((hash01(n) + time * 0.03) % 1.0) * w;
                    fill_ellipse(
                        pixmap,
                        x,
                        surface + 3.0 * scale,
                        9.0 * scale,
                        3.0 * scale,
                        Color::rgba(235, 250, 255, 150),
                    );
                }
            }
            TerrainKind::Mud => {
                // Borda da lama por cima dos pés de quem afundou.
                fill_ellipse(
                    pixmap,
                    zone.center_x + offset.x,
                    ground + 10.0 * scale,
                    w * 0.46,
                    13.0 * scale,
                    Color::rgba(84, 54, 30, 190),
                );
            }
            TerrainKind::Bridge => {}
            TerrainKind::Ice => {
                // Reflexo escorregadio por cima da placa.
                let top = ground - 16.0 * scale;
                fill_rect(
                    pixmap,
                    left + 12.0 * scale,
                    top,
                    w - 24.0 * scale,
                    4.0 * scale,
                    Color::rgba(255, 255, 255, 140),
                );
            }
        }
    }
    for ripple in &env.ripples {
        let alpha = (ripple.life / ripple.max_life).clamp(0.0, 1.0);
        let color = match ripple.kind {
            TerrainKind::Water | TerrainKind::River | TerrainKind::Waterfall => {
                Color::rgba(215, 245, 255, (190.0 * alpha) as u8)
            }
            TerrainKind::Mud => Color::rgba(190, 145, 95, (170.0 * alpha) as u8),
            TerrainKind::Ice | TerrainKind::Bridge => {
                Color::rgba(240, 252, 255, (170.0 * alpha) as u8)
            }
        };
        let cx = ripple.x + offset.x;
        let cy = ripple.y + offset.y;
        let rx = ripple.radius;
        let ry = ripple.radius * 0.28;
        let mut pb = PathBuilder::new();
        pb.move_to(cx - rx, cy);
        pb.cubic_to(cx - rx, cy - ry, cx + rx, cy - ry, cx + rx, cy);
        pb.cubic_to(cx + rx, cy + ry, cx - rx, cy + ry, cx - rx, cy);
        if let Some(path) = pb.finish() {
            let stroke = Stroke {
                width: 2.2 * scale,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
        }
    }
    for drop in &env.drops {
        let color = match drop.kind {
            TerrainKind::Water | TerrainKind::River | TerrainKind::Waterfall => {
                Color::rgba(190, 232, 255, 230)
            }
            TerrainKind::Mud => Color::rgba(128, 88, 48, 240),
            TerrainKind::Ice | TerrainKind::Bridge => Color::rgba(225, 246, 255, 240),
        };
        fill_ellipse(
            pixmap,
            drop.pos.x + offset.x,
            drop.pos.y + offset.y,
            drop.size,
            drop.size * 1.35,
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> EnvironmentWorld {
        EnvironmentWorld::new(1280.0, 576.0, 1.0)
    }

    #[test]
    fn ponte_sobre_rio_eh_seca_e_em_arco() {
        let mut env = world();
        env.spawn_river(760.0, 520.0, 92.0, 175.0);
        assert!(env.effect_at(760.0).submersion > 0.5);
        env.spawn_bridge(760.0, 560.0, 62.0);
        let on = env.effect_at(760.0);
        assert_eq!(on.kind, Some(TerrainKind::Bridge));
        assert_eq!(on.submersion, 0.0, "sobre a ponte não molha");
        assert_eq!(on.current_x, 0.0, "correnteza não arrasta na ponte");
        assert!(
            on.support_y < env.ground_y - 50.0,
            "tablado em arco: {}",
            on.support_y
        );
        let edge = env.effect_at(500.0);
        assert!(edge.support_y > on.support_y, "arco desce nas bordas");
    }

    #[test]
    fn cachoeira_empurra_para_baixo_e_para_fora() {
        let mut env = world();
        env.spawn_waterfall(640.0, 560.0, 88.0, 220.0);
        let under = env.effect_at(640.0);
        assert_eq!(under.kind, Some(TerrainKind::Waterfall));
        assert!(under.fall_force > 900.0, "queda pesa: {}", under.fall_force);
        assert!(
            under.submersion > 0.5 && under.current_x > 40.0,
            "bacia submerge e leva para fora: {under:?}"
        );
        let edge = env.effect_at(400.0);
        assert!(
            edge.fall_force < under.fall_force * 0.2,
            "fora da cortina não pesa"
        );
        assert_eq!(env.water_zones().len(), 1);
        assert_eq!(env.current_zones().len(), 1);
        let drops_before = env.drops.len();
        for _ in 0..30 {
            env.step(1.0 / 24.0);
        }
        assert!(
            env.drops.len() > drops_before,
            "névoa/respingo contínuo da queda"
        );
    }

    #[test]
    fn agua_fica_em_terreno_natural_nao_no_asfalto() {
        // Correção 07h09: sob a zona tem terra/grama cobrindo o
        // asfalto, com margem natural além da largura da água.
        let mut env = world();
        env.spawn_river(640.0, 520.0, 92.0, 175.0);
        let mut pm = Pixmap::new(1280, 720).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(52, 55, 68, 255)); // asfalto
        draw_environment_back(&mut pm, &env, Vec2::ZERO, 1.0);
        let px = |x: u32, y: u32| {
            let i = ((y * 1280 + x) * 4) as usize;
            (pm.data()[i], pm.data()[i + 1], pm.data()[i + 2])
        };
        // Margem de grama logo fora da água, sobre onde era rua.
        let (r, g, b) = px(330, 572);
        assert!(g > r + 20 && g > b + 10, "margem de grama: ({r},{g},{b})");
        // Terra escavada abaixo da margem, sem asfalto cinza.
        let (r, g, b) = px(345, 640);
        assert!(r > b + 18 && g > b, "terra sob a zona: ({r},{g},{b})");
        // Longe da zona a rua continua asfalto.
        assert_eq!(px(60, 640), (52, 55, 68));
    }

    #[test]
    fn mascara_de_material_sem_asfalto_sob_a_agua() {
        let mut env = world();
        env.spawn_waterfall(830.0, 560.0, 90.0, 230.0);
        // Miolo da cachoeira: leito, nunca asfalto.
        assert_eq!(env.material_at(830.0, 30.0), TerrainMaterial::Riverbed);
        assert_eq!(env.material_at(830.0, 120.0), TerrainMaterial::Riverbed);
        // Margem natural: grama na superfície, terra/pedra abaixo.
        assert_eq!(env.material_at(530.0, 2.0), TerrainMaterial::Grass);
        assert_eq!(env.material_at(530.0, 40.0), TerrainMaterial::Dirt);
        assert_eq!(env.material_at(530.0, 110.0), TerrainMaterial::Rock);
        // Fora da zona a rua continua rua.
        assert_eq!(env.material_at(120.0, 10.0), TerrainMaterial::Sidewalk);
        assert_eq!(env.material_at(120.0, 80.0), TerrainMaterial::Asphalt);
    }

    #[test]
    fn efeito_por_terreno_e_borda_suave() {
        let mut env = world();
        env.spawn(TerrainKind::Ice, 400.0, 420.0, 30.0);
        let center = env.effect_at(400.0);
        assert_eq!(center.kind, Some(TerrainKind::Ice));
        assert!(
            center.traction < 0.15,
            "gelo escorrega: {}",
            center.traction
        );
        let edge = env.effect_at(205.0);
        assert!(
            edge.traction > center.traction && edge.traction < 1.0,
            "borda mistura: {}",
            edge.traction
        );
        assert_eq!(env.effect_at(900.0).kind, None);
        assert_eq!(env.effect_at(900.0).traction, 1.0);

        env.spawn(TerrainKind::Mud, 900.0, 360.0, 60.0);
        let mud = env.effect_at(900.0);
        assert!(
            mud.speed_factor < 0.45 && mud.sink_px > 20.0,
            "lama prende e afunda: {mud:?}"
        );
    }

    #[test]
    fn agua_submerge_e_baixa_com_golpe() {
        let mut env = world();
        env.spawn(TerrainKind::Water, 640.0, 460.0, 85.0);
        let effect = env.effect_at(640.0);
        assert!(effect.submersion > 0.9 && effect.speed_factor < 0.6);
        assert_eq!(env.water_zones().len(), 1);
        let before = env.zones[0].depth;
        let report = env.damage_at(640.0, 2.0);
        assert_eq!(report.kind, Some(TerrainKind::Water));
        assert!(env.zones[0].depth < before, "água baixa com o espirro");
        assert!(!env.drops.is_empty(), "respingo gerou gotas");
    }

    #[test]
    fn gelo_racha_quebra_e_recongela() {
        let mut env = world();
        env.spawn(TerrainKind::Ice, 500.0, 420.0, 26.0);
        let r1 = env.damage_at(500.0, 1.2);
        assert!(!r1.broken && env.zones[0].integrity < 0.8);
        // Recongela devagar se ninguém bater.
        let hurt = env.zones[0].integrity;
        for _ in 0..240 {
            env.step(1.0 / 24.0);
        }
        assert!(env.zones[0].integrity > hurt, "gelo recongela");
        let r2 = env.damage_at(500.0, 5.0);
        assert!(r2.broken && env.zones.is_empty(), "gelo quebrou e sumiu");
        assert!(!env.drops.is_empty(), "cacos voaram");
    }

    #[test]
    fn rio_tem_correnteza_e_submersao() {
        let mut env = world();
        env.spawn_river(640.0, 760.0, 92.0, 165.0);
        let effect = env.effect_at(640.0);
        assert_eq!(effect.kind, Some(TerrainKind::River));
        assert!(
            effect.current_x > 140.0,
            "correnteza fraca: {}",
            effect.current_x
        );
        assert!(
            effect.submersion > 0.9,
            "rio raso demais: {}",
            effect.submersion
        );
        assert_eq!(env.water_zones().len(), 1, "rio não entra no empuxo");
        let currents = env.current_zones();
        assert_eq!(currents.len(), 1);
        assert!(currents[0].3 > 140.0);
        // Na margem a correnteza some suave, sem salto.
        let edge = env.effect_at(275.0);
        assert!(edge.current_x < effect.current_x);
    }

    #[test]
    fn zona_nova_substitui_a_do_mesmo_lugar() {
        let mut env = world();
        env.spawn(TerrainKind::Water, 600.0, 420.0, 80.0);
        env.spawn(TerrainKind::Mud, 640.0, 420.0, 60.0);
        assert_eq!(env.zones.len(), 1);
        assert_eq!(env.zones[0].kind, TerrainKind::Mud);
        env.clear();
        assert!(env.zones.is_empty() && env.effect_at(640.0).kind.is_none());
    }
}
