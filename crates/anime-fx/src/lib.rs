pub mod construction;
pub mod cosmos;
pub mod destruction;
pub mod environment;
pub mod physics;
pub mod physics3d;
pub mod projectile;
pub mod props;
pub mod rocket;
pub mod rope;
pub mod sky;
pub mod vehicle;
pub use construction::{
    draw_house, draw_house_front, BuildStage, HouseDamageReport, HouseSite, MasonAction,
    MasonCommand, MasonPhase,
};
pub use cosmos::{Asteroid, CosmosReport, CosmosWorld, MoonFragment, SolarFragment};
pub use environment::{
    draw_environment_back, draw_environment_front, EnvironmentWorld, SurfaceEffect, TerrainKind,
    TerrainMaterial, TerrainReport, TerrainZone,
};
pub use physics::{
    body_is_front, carry_speed_factor, draw_physics, draw_physics_layer, throw_velocity, BodyKind,
    PhysicsReport, PhysicsWorld, RigidBody,
};
pub use physics3d::{pit_depth, Body3D, Body3DKind, Collider3D, Physics3DWorld, Pit3D};
pub use projectile::{
    draw_projectiles, ActorTarget, BodyTarget, Projectile, ProjectileHit, ProjectileWorld, Shield,
};
pub use props::{draw_props, PropReport, PropWorld, StreetObject, StreetObjectKind, TrafficState};
pub use rocket::{
    draw_rocket_back, draw_rocket_front, LandedOn, Rocket, RocketDamageReport, RocketDebris,
    RocketEnv, RocketMode,
};
pub use rope::{draw_platforms, draw_ropes, Platform, Rope, RopeKind, RopeReport, RopeWorld};
pub use sky::{Cloud, SkyReport, SkyWorld};
pub use vehicle::{draw_vehicle, Vehicle, VehicleDamageReport};
pub mod scene3d;
pub mod sprite_rig;
pub use destruction::{
    BlastReport, Building, Crater, Debris, DestructionParams, DestructionWorld, PropKind,
    StreetProp,
};
pub mod subtitle;
pub use sprite_rig::{draw_sprite_bone, draw_sprite_character, SpriteRig};

use anime_core::{Color, Rng, Vec2, Viseme};
use anime_rig::{Action, CharacterState, VisualStyle};
use serde::{Deserialize, Serialize};
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Tipo de partícula (item 9): cada um com física e desenho
/// próprios — poeira cresce e assenta, faísca voa com gravidade e
/// quica no chão, fumaça sobe expandindo, vapor dissipa, brasa de
/// aura sobe em espiral, fogo expande e esfria, anel é a onda.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticleKind {
    Dust,
    Spark,
    Smoke,
    Vapor,
    AuraMote,
    Fire,
    Ring,
}

impl ParticleKind {
    /// Gravidade px/s² (negativa = sobe: fumaça/vapor/aura).
    fn gravity(self) -> f32 {
        match self {
            ParticleKind::Spark => 1500.0,
            ParticleKind::Dust => 260.0,
            ParticleKind::Fire => -420.0,
            ParticleKind::Smoke => -160.0,
            ParticleKind::Vapor => -90.0,
            ParticleKind::AuraMote => -520.0,
            ParticleKind::Ring => 0.0,
        }
    }
    /// Arrasto exponencial /s (independente do fps).
    fn drag(self) -> f32 {
        match self {
            ParticleKind::Spark => 0.6,
            ParticleKind::Dust => 2.2,
            ParticleKind::Fire => 1.8,
            ParticleKind::Smoke => 0.9,
            ParticleKind::Vapor => 1.1,
            ParticleKind::AuraMote => 0.4,
            ParticleKind::Ring => 0.0,
        }
    }
    /// Crescimento do raio px/s.
    fn growth(self) -> f32 {
        match self {
            ParticleKind::Dust => 26.0,
            ParticleKind::Smoke => 34.0,
            ParticleKind::Vapor => 46.0,
            ParticleKind::Fire => 60.0,
            ParticleKind::Ring => 560.0,
            ParticleKind::Spark | ParticleKind::AuraMote => -2.0,
        }
    }
    /// Quanto o vento do cenário carrega a partícula (0..1).
    fn wind_factor(self) -> f32 {
        match self {
            ParticleKind::Dust => 0.55,
            ParticleKind::Smoke => 0.8,
            ParticleKind::Vapor => 0.9,
            ParticleKind::Fire => 0.25,
            ParticleKind::Spark | ParticleKind::AuraMote | ParticleKind::Ring => 0.05,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Particle {
    pub pos: Vec2,
    pub vel: Vec2,
    pub life: f32,
    pub max_life: f32,
    pub size: f32,
    pub color: Color,
    pub is_ring: bool,
    pub kind: ParticleKind,
    /// Fase própria (espiral da aura, tremulação do fogo).
    pub seed: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraMode {
    #[default]
    Wide,
    CloseUp,
    ImpactZoom,
}

#[derive(Debug, Clone)]
pub struct Camera {
    /// Pan do mundo (parallax e enquadramento largo): o mundo é
    /// desenhado deslocado de `-pos`.
    pub pos: Vec2,
    pub zoom: f32,
    pub target_zoom: f32,
    /// Centro do recorte de zoom, perseguindo o alvo com mola.
    pub focus: Vec2,
    pub mode: CameraMode,
    /// Trauma 0..=1: amplitude do shake é proporcional a shake².
    pub shake: f32,
    pub speed_lines: f32,
    pub impact_flash: f32,
    /// Órbita suave -1..=1: a câmera gira ao redor da cena e os
    /// planos se deslocam em parallax contrário (fundo anda
    /// pouco, primeiro plano anda muito), revelando volume 2.5D.
    pub orbit: f32,
    pub target_orbit: f32,
    focus_vel: Vec2,
    pos_vel: Vec2,
    zoom_vel: f32,
    orbit_vel: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pos: Vec2::new(0.0, 0.0),
            zoom: 1.0,
            target_zoom: 1.0,
            focus: Vec2::new(640.0, 360.0),
            mode: CameraMode::Wide,
            shake: 0.0,
            speed_lines: 0.0,
            impact_flash: 0.0,
            orbit: 0.0,
            target_orbit: 0.0,
            focus_vel: Vec2::ZERO,
            pos_vel: Vec2::ZERO,
            zoom_vel: 0.0,
            orbit_vel: 0.0,
        }
    }
}

impl Camera {
    /// Soma trauma de impacto (nunca passa de 1; impacto maior manda).
    pub fn add_trauma(&mut self, amount: f32) {
        self.shake = self.shake.max(amount.clamp(0.0, 1.0));
    }

    /// Deslocamento do shake no instante `time`: determinístico,
    /// amplitude proporcional a shake² (impacto leve mal treme,
    /// pesado treme de verdade).
    pub fn shake_offset(&self, time: f32) -> Vec2 {
        let amp = self.shake * self.shake;
        Vec2::new(
            (time * 95.0).sin() * amp * 22.0 + (time * 61.0).sin() * amp * 8.0,
            (time * 123.0).cos() * amp * 16.0,
        )
    }

    /// Avança a câmera um passo: foco e pan perseguem os alvos com
    /// mola criticamente amortecida (sem overshoot), zoom com mola
    /// levemente subamortecida no ImpactZoom (punch dramático) e
    /// shake/linhas/flash decaindo por segundo — tudo independente
    /// do fps, ao contrário do lerp por frame de antes.
    pub fn update(&mut self, dt: f32, desired_focus: Vec2, desired_pos: Vec2) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // Subpassos para a mola não explodir com dt grande.
        let steps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 64);
        let h = dt / steps as f32;
        let (stiff, damp) = match self.mode {
            CameraMode::ImpactZoom => (140.0, 17.0),
            CameraMode::CloseUp => (55.0, 15.0),
            CameraMode::Wide => (30.0, 11.0),
        };
        for _ in 0..steps {
            let acc = (desired_focus - self.focus) * stiff - self.focus_vel * damp;
            self.focus_vel += acc * h;
            self.focus += self.focus_vel * h;
            let acc = (desired_pos - self.pos) * 22.0 - self.pos_vel * 9.4;
            self.pos_vel += acc * h;
            self.pos += self.pos_vel * h;
            let zacc = (self.target_zoom - self.zoom) * stiff - self.zoom_vel * damp;
            self.zoom_vel += zacc * h;
            self.zoom = (self.zoom + self.zoom_vel * h).clamp(0.6, 2.2);
            // Órbita com mola suave (giro de câmera, sem tranco).
            let oacc =
                (self.target_orbit.clamp(-1.0, 1.0) - self.orbit) * 7.0 - self.orbit_vel * 4.6;
            self.orbit_vel += oacc * h;
            self.orbit = (self.orbit + self.orbit_vel * h).clamp(-1.15, 1.15);
        }
        self.shake *= (-5.5 * dt).exp();
        if self.shake < 0.002 {
            self.shake = 0.0;
        }
        self.speed_lines *= (-1.6 * dt).exp();
        self.impact_flash *= (-14.0 * dt).exp();
    }
}

#[derive(Debug, Clone)]
pub struct FxSystem {
    pub particles: Vec<Particle>,
    pub rng: Rng,
    /// Chão para faísca quicar e poeira assentar (0 = sem chão).
    pub ground_y: f32,
    /// Teto de partículas: acima dele recicla as mais velhas.
    pub cap: usize,
}

impl FxSystem {
    pub fn new(seed: u64) -> Self {
        Self {
            particles: Vec::new(),
            rng: Rng::new(seed),
            ground_y: 0.0,
            cap: 900,
        }
    }

    fn push(&mut self, p: Particle) {
        if self.particles.len() >= self.cap {
            // Recicla a mais perto de expirar (nunca estoura memória).
            if let Some((idx, _)) = self.particles.iter().enumerate().min_by(|a, b| {
                a.1.life
                    .partial_cmp(&b.1.life)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }) {
                self.particles.swap_remove(idx);
            }
        }
        self.particles.push(p);
    }

    fn make(
        kind: ParticleKind,
        pos: Vec2,
        vel: Vec2,
        life: f32,
        size: f32,
        color: Color,
    ) -> Particle {
        let seed = ((pos.x * 0.37
            + pos.y * 0.91
            + vel.x * 0.013
            + vel.y * 0.007
            + life * 13.7
            + size * 0.31)
            % std::f32::consts::TAU)
            .abs();
        Particle {
            pos,
            vel,
            life,
            max_life: life,
            size,
            color,
            is_ring: kind == ParticleKind::Ring,
            kind,
            seed,
        }
    }

    /// Impacto de golpe: anel de onda + faíscas na cor da aura.
    pub fn spawn_impact(&mut self, pos: Vec2, color: Color) {
        let ring = Self::make(ParticleKind::Ring, pos, Vec2::ZERO, 0.25, 16.0, color);
        self.push(ring);
        self.spawn_sparks(pos, color, 18, 0.0);
    }

    /// Faíscas direcionais: `dir` -1/0/1 concentra o leque para o
    /// lado do golpe (0 = explosão radial).
    pub fn spawn_sparks(&mut self, pos: Vec2, color: Color, count: usize, dir: f32) {
        for _ in 0..count {
            let angle = if dir.abs() > 0.01 {
                let base = if dir > 0.0 { 0.0 } else { std::f32::consts::PI };
                base + self.rng.range(-1.15, 1.15)
            } else {
                self.rng.range(0.0, std::f32::consts::TAU)
            };
            let speed = self.rng.range(280.0, 860.0);
            let vel = Vec2::new(angle.cos() * speed, angle.sin() * speed - 120.0);
            let life = self.rng.range(0.18, 0.45);
            let size = self.rng.range(2.2, 4.6);
            let p = Self::make(
                ParticleKind::Spark,
                pos,
                vel,
                life,
                size,
                color.lighten(0.35),
            );
            self.push(p);
        }
    }

    pub fn spawn_dust(&mut self, pos: Vec2, count: usize) {
        for _ in 0..count {
            let p = Self::make(
                ParticleKind::Dust,
                pos + Vec2::new(self.rng.range(-18.0, 18.0), self.rng.range(-6.0, 2.0)),
                Vec2::new(self.rng.range(-90.0, 90.0), self.rng.range(-90.0, -25.0)),
                self.rng.range(0.35, 0.8),
                self.rng.range(8.0, 18.0),
                Color::rgba(220, 210, 195, 150),
            );
            self.push(p);
        }
    }

    /// Poeira de corrida: jato para trás dos pés, proporcional à
    /// velocidade (quem corre levanta poeira, quem anda não).
    pub fn spawn_run_dust(&mut self, pos: Vec2, vel_x: f32, count: usize) {
        for _ in 0..count {
            let back = -vel_x.signum();
            let p = Self::make(
                ParticleKind::Dust,
                pos + Vec2::new(self.rng.range(-8.0, 8.0), self.rng.range(-4.0, 0.0)),
                Vec2::new(
                    back * self.rng.range(60.0, 190.0) + vel_x * 0.12,
                    self.rng.range(-70.0, -18.0),
                ),
                self.rng.range(0.3, 0.65),
                self.rng.range(6.0, 13.0),
                Color::rgba(214, 202, 186, 140),
            );
            self.push(p);
        }
    }

    /// Poeira de pouso: dois jatos horizontais rente ao chão,
    /// força proporcional à velocidade da queda.
    pub fn spawn_landing_dust(&mut self, pos: Vec2, fall_speed: f32) {
        let power = (fall_speed / 700.0).clamp(0.35, 2.2);
        let count = (10.0 * power) as usize;
        for i in 0..count {
            let dir = if i % 2 == 0 { -1.0 } else { 1.0 };
            let p = Self::make(
                ParticleKind::Dust,
                pos + Vec2::new(dir * self.rng.range(4.0, 30.0), self.rng.range(-5.0, 0.0)),
                Vec2::new(
                    dir * self.rng.range(140.0, 340.0) * power,
                    self.rng.range(-46.0, -8.0),
                ),
                self.rng.range(0.4, 0.9),
                self.rng.range(9.0, 20.0),
                Color::rgba(224, 212, 196, 165),
            );
            self.push(p);
        }
    }

    /// Fumaça de incêndio/desabamento: sobe, expande e escurece.
    pub fn spawn_smoke(&mut self, pos: Vec2, count: usize, dark: bool) {
        for _ in 0..count {
            let base = if dark { 52 } else { 120 };
            let p = Self::make(
                ParticleKind::Smoke,
                pos + Vec2::new(self.rng.range(-26.0, 26.0), self.rng.range(-10.0, 6.0)),
                Vec2::new(self.rng.range(-36.0, 36.0), self.rng.range(-130.0, -55.0)),
                self.rng.range(0.9, 2.0),
                self.rng.range(14.0, 30.0),
                Color::rgba(base, base + 4, base + 12, 128),
            );
            self.push(p);
        }
    }

    /// Vapor de nuvem dissipada: branco, expande rápido e some.
    pub fn spawn_vapor(&mut self, pos: Vec2, count: usize) {
        for _ in 0..count {
            let p = Self::make(
                ParticleKind::Vapor,
                pos + Vec2::new(self.rng.range(-70.0, 70.0), self.rng.range(-24.0, 24.0)),
                Vec2::new(self.rng.range(-160.0, 160.0), self.rng.range(-60.0, 30.0)),
                self.rng.range(0.7, 1.6),
                self.rng.range(18.0, 42.0),
                Color::rgba(242, 246, 252, 112),
            );
            self.push(p);
        }
    }

    /// Brasas de aura subindo em espiral ao redor do personagem.
    pub fn spawn_aura_motes(&mut self, pos: Vec2, color: Color, count: usize) {
        for _ in 0..count {
            let side = self.rng.range(-52.0, 52.0);
            let p = Self::make(
                ParticleKind::AuraMote,
                pos + Vec2::new(side, self.rng.range(-16.0, 4.0)),
                Vec2::new(side * -0.6, self.rng.range(-330.0, -170.0)),
                self.rng.range(0.45, 0.95),
                self.rng.range(2.6, 5.4),
                color.lighten(0.3),
            );
            self.push(p);
        }
    }

    /// Explosão completa: anel + fogo + faíscas + fumaça, escalada
    /// pela força (destruição do cenário usa isto).
    pub fn spawn_explosion(&mut self, pos: Vec2, force: f32) {
        let f = force.clamp(0.3, 4.0);
        let ring = Self::make(
            ParticleKind::Ring,
            pos,
            Vec2::ZERO,
            0.32,
            22.0,
            Color::rgba(255, 196, 96, 230),
        );
        self.push(ring);
        for _ in 0..(16.0 * f) as usize {
            let angle = self.rng.range(0.0, std::f32::consts::TAU);
            let speed = self.rng.range(60.0, 320.0) * f.sqrt();
            let p = Self::make(
                ParticleKind::Fire,
                pos + Vec2::new(self.rng.range(-14.0, 14.0), self.rng.range(-14.0, 14.0)),
                Vec2::new(angle.cos() * speed, angle.sin() * speed - 90.0),
                self.rng.range(0.3, 0.75),
                self.rng.range(14.0, 30.0) * f.sqrt(),
                Color::rgba(255, 150, 48, 205),
            );
            self.push(p);
        }
        self.spawn_sparks(
            pos,
            Color::rgba(255, 210, 110, 255),
            (14.0 * f) as usize,
            0.0,
        );
        self.spawn_smoke(pos, (8.0 * f) as usize, true);
    }

    /// Exaustão do foguete: jato de fogo + fumaça saindo do bocal
    /// na direção `dir` (contrária ao nariz), velocidade e tamanho
    /// proporcionais ao acelerador. Na rua a fumaça billow para os
    /// lados; no espaço o jato é reto e some rápido.
    pub fn spawn_exhaust(&mut self, pos: Vec2, dir: Vec2, count: usize, throttle: f32) {
        let t = throttle.clamp(0.0, 1.0);
        let perp = Vec2::new(-dir.y, dir.x);
        for i in 0..count {
            let spread = self.rng.range(-0.30, 0.30);
            let vel = (dir + perp * spread).normalized()
                * self.rng.range(320.0, 620.0)
                * (0.45 + 0.75 * t);
            if i % 3 == 2 {
                let p = Self::make(
                    ParticleKind::Smoke,
                    pos + perp * self.rng.range(-16.0, 16.0),
                    vel * 0.42
                        + Vec2::new(self.rng.range(-70.0, 70.0), self.rng.range(-16.0, 26.0)),
                    self.rng.range(0.8, 1.7),
                    self.rng.range(16.0, 32.0),
                    Color::rgba(196, 200, 210, 132),
                );
                self.push(p);
            } else {
                let p = Self::make(
                    ParticleKind::Fire,
                    pos + perp * self.rng.range(-11.0, 11.0),
                    vel,
                    self.rng.range(0.22, 0.48),
                    self.rng.range(11.0, 24.0) * (0.6 + 0.6 * t),
                    Color::rgba(255, 150, 48, 208),
                );
                self.push(p);
            }
        }
    }

    /// Quantas partículas de um tipo estão vivas (testes/GUI).
    pub fn count_kind(&self, kind: ParticleKind) -> usize {
        self.particles.iter().filter(|p| p.kind == kind).count()
    }

    pub fn step(&mut self, dt: f32) {
        self.step_with_wind(dt, Vec2::ZERO);
    }

    /// Passo com física por tipo: gravidade própria, arrasto
    /// exponencial (30 Hz ≈ 240 Hz), vento do cenário carregando
    /// poeira/fumaça/vapor, faísca quicando no chão e poeira
    /// assentando sem atravessar o piso.
    pub fn step_with_wind(&mut self, dt: f32, wind: Vec2) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // Subpassos limitam o erro de integração com dt grande.
        let steps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 32);
        let h = dt / steps as f32;
        for _ in 0..steps {
            for p in &mut self.particles {
                p.life -= h;
                if p.kind == ParticleKind::Ring {
                    p.size += p.kind.growth() * h;
                    continue;
                }
                let drag = (-p.kind.drag() * h).exp();
                p.vel = p.vel * drag;
                p.vel.y += p.kind.gravity() * h;
                p.vel += wind * (p.kind.wind_factor() * h);
                if p.kind == ParticleKind::AuraMote {
                    // Espiral: empurrão lateral senoidal próprio.
                    p.vel.x += (p.seed * 7.0 + (p.max_life - p.life) * 9.0).sin() * 260.0 * h;
                }
                p.pos += p.vel * h;
                p.size = (p.size + p.kind.growth() * h).max(0.6);
                if self.ground_y > 0.0 && p.pos.y > self.ground_y {
                    p.pos.y = self.ground_y;
                    match p.kind {
                        ParticleKind::Spark => {
                            // Quique amortecido com atrito.
                            p.vel.y = -p.vel.y * 0.42;
                            p.vel.x *= 0.72;
                            if p.vel.y.abs() < 40.0 {
                                p.vel.y = 0.0;
                            }
                        }
                        ParticleKind::Dust => {
                            p.vel.y = 0.0;
                            p.vel.x *= 0.86;
                        }
                        _ => {}
                    }
                }
            }
        }
        self.particles.retain(|p| p.life > 0.0);
    }
}

/// Perfil de desenho por seção (item 14): com ANIME_PROFILE=1,
/// acumula o tempo de cada seção do quadro e imprime a média a
/// cada 240 quadros no stderr. Desligado, custa só uma leitura
/// atômica por quadro e não muda pixel nenhum.
fn profile_enabled() -> bool {
    use std::sync::OnceLock;
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ANIME_PROFILE").is_some())
}

fn profile_sections(marks: [std::time::Instant; 9]) {
    use std::sync::Mutex;
    static ACC: Mutex<([u128; 8], u64)> = Mutex::new(([0; 8], 0));
    let mut acc = ACC.lock().unwrap();
    for i in 0..8 {
        acc.0[i] += marks[i + 1].duration_since(marks[i]).as_nanos();
    }
    acc.1 += 1;
    if acc.1.is_multiple_of(240) {
        let n = acc.1 as f64;
        let ms = |i: usize| acc.0[i] as f64 / n / 1e6;
        eprintln!(
            "perfil desenho ({} quadros): céu/rua {:.2} | prédios {:.2} | casa/terreno/rua-viva {:.2} | personagens/frente {:.2} | partículas/clima {:.2} | zoom {:.2} | pós {:.2} | legenda {:.2} ms/quadro",
            acc.1, ms(0), ms(1), ms(2), ms(3), ms(4), ms(5), ms(6), ms(7)
        );
    }
}

fn to_paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

fn stroke_w(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn draw_line(pixmap: &mut Pixmap, a: Vec2, b: Vec2, width: f32, color: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(a.x, a.y);
    pb.line_to(b.x, b.y);
    if let Some(path) = pb.finish() {
        pixmap.stroke_path(
            &path,
            &to_paint(color),
            &stroke_w(width),
            Transform::identity(),
            None,
        );
    }
}

fn draw_circle(
    pixmap: &mut Pixmap,
    center: Vec2,
    radius: f32,
    fill: Color,
    outline: Option<(f32, Color)>,
) {
    if let Some(path) = PathBuilder::from_circle(center.x, center.y, radius) {
        pixmap.fill_path(
            &path,
            &to_paint(fill),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if let Some((w, oc)) = outline {
            pixmap.stroke_path(
                &path,
                &to_paint(oc),
                &stroke_w(w),
                Transform::identity(),
                None,
            );
        }
    }
}

/// Parâmetros de cena vindos de um preset de cenário do catálogo.
/// O padrão reproduz exatamente o visual histórico do motor.
#[derive(Debug, Clone, Copy)]
pub struct SceneParams {
    pub sky_top: Option<Color>,
    pub sky_bottom: Option<Color>,
    pub ground_color: Option<Color>,
    /// 1.0 = chuva atual (42 traços); 0.0 = sem chuva.
    pub rain_intensity: f32,
    /// 1.0 = brasas atuais (14 pontos); 0.0 = sem brasas.
    pub ember_intensity: f32,
    /// 1.0 = estrelas atuais (26); 0.0 = sem estrelas.
    pub star_intensity: f32,
    /// 0.0 = sem neblina; 1.0 = véu forte sobre a cena.
    pub fog_density: f32,
    /// Vento do cenário (aceleração px/s² sobre cabelo/capa e
    /// inclinação da chuva). Padrão: brisa leve para a esquerda,
    /// combinando com a chuva diagonal histórica.
    pub wind: Vec2,
    /// Luz do dia 0..=1 (0 = noite fechada, 1 = meio-dia).
    /// Sol, Lua e estrelas obedecem a ela (bug 06h09 do Jhonatan:
    /// Sol e Lua cheios juntos no céu noturno com chuva).
    pub daylight: f32,
    /// Desfoque de profundidade 0..=1: fundo (topo/horizonte) e
    /// primeiro plano (base) desfocam, plano dos personagens
    /// fica nítido. 0 desliga.
    pub depth_of_field: f32,
    /// Cenário 3D de verdade (rodada 29): 0 = cenário 2D/2.5D
    /// histórico, 1 = malha 3D em perspectiva com personagem
    /// anime 2D dentro (decisão do Jhonatan, 22/12/2026).
    pub world3d: f32,
}

/// Visibilidade (sol, lua, estrelas) para uma luz do dia: de dia
/// só o Sol, à noite só Lua+estrelas, no crepúsculo/alvorada o Sol
/// baixo manda e a Lua é um resto pálido. Nunca Sol e Lua fortes
/// ao mesmo tempo.
pub fn celestial_visibility(daylight: f32) -> (f32, f32, f32) {
    let d = if daylight.is_finite() {
        daylight.clamp(0.0, 1.0)
    } else {
        0.45
    };
    let smooth = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    (
        smooth(0.28, 0.48, d),
        1.0 - smooth(0.26, 0.44, d),
        1.0 - smooth(0.15, 0.42, d),
    )
}

impl Default for SceneParams {
    fn default() -> Self {
        Self {
            sky_top: None,
            sky_bottom: None,
            ground_color: None,
            rain_intensity: 1.0,
            ember_intensity: 1.0,
            star_intensity: 1.0,
            fog_density: 0.0,
            wind: Vec2::new(-140.0, 0.0),
            daylight: 0.45,
            depth_of_field: 0.55,
            world3d: 0.0,
        }
    }
}

// Helper interno de desenho: parâmetros são as coordenadas/cores
// da primitiva; agrupar em struct não melhora a leitura aqui.
#[allow(clippy::too_many_arguments)]
pub fn render_frame(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    fx: &FxSystem,
    subtitle: Option<&str>,
) {
    render_frame_with_rigs(
        pixmap,
        width,
        height,
        ground_y,
        time,
        cam,
        characters,
        &[],
        fx,
        subtitle,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn render_frame_with_rigs_scene(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
    scene: &SceneParams,
) {
    render_frame_inner(
        pixmap, width, height, ground_y, time, cam, characters, rigs, fx, subtitle, scene, None,
        None, None, None, None, None, None, None, None, None, None, None,
    );
}

/// Frame com o cenário destrutível vivo (prédios/props/escombros do
/// `DestructionWorld` no lugar do skyline decorativo histórico).
#[allow(clippy::too_many_arguments)]
pub fn render_frame_with_world(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
    scene: &SceneParams,
    world: &DestructionWorld,
) {
    render_frame_inner(
        pixmap,
        width,
        height,
        ground_y,
        time,
        cam,
        characters,
        rigs,
        fx,
        subtitle,
        scene,
        Some(world),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    );
}

/// Frame completo: cenário destrutível + céu vivo (nuvens em
/// camadas destrutíveis, sol/lua, sombra de nuvem no chão).
#[allow(clippy::too_many_arguments)]
pub fn render_frame_with_world_sky(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
    scene: &SceneParams,
    world: &DestructionWorld,
    sky: &SkyWorld,
) {
    render_frame_inner(
        pixmap,
        width,
        height,
        ground_y,
        time,
        cam,
        characters,
        rigs,
        fx,
        subtitle,
        scene,
        Some(world),
        Some(sky),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    );
}

/// Frame completo + escala cósmica: altitude afunda a cidade,
/// escurece o céu, aproxima a Lua destrutível e traz fragmentos/
/// asteroides (E1/E2/E4). Sem altitude, idêntico ao frame comum.
#[allow(clippy::too_many_arguments)]
pub fn render_frame_with_cosmos(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
    scene: &SceneParams,
    world: &DestructionWorld,
    sky: &SkyWorld,
    cosmos: &CosmosWorld,
    house: &HouseSite,
    vehicle: &Vehicle,
    rocket: &Rocket,
    physics: &PhysicsWorld,
    projectiles: &ProjectileWorld,
) {
    render_frame_inner(
        pixmap,
        width,
        height,
        ground_y,
        time,
        cam,
        characters,
        rigs,
        fx,
        subtitle,
        scene,
        Some(world),
        Some(sky),
        Some(cosmos),
        Some(house),
        Some(vehicle),
        Some(rocket),
        Some(physics),
        Some(projectiles),
        None,
        None,
        None,
        None,
    );
}

/// Frame completo + terreno vivo (P7/P8): água/gelo/lama com
/// bacia atrás dos personagens e véu/respingo na frente.
#[allow(clippy::too_many_arguments)]
pub fn render_frame_with_environment(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
    scene: &SceneParams,
    world: &DestructionWorld,
    sky: &SkyWorld,
    cosmos: &CosmosWorld,
    house: &HouseSite,
    vehicle: &Vehicle,
    rocket: &Rocket,
    physics: &PhysicsWorld,
    projectiles: &ProjectileWorld,
    environment: &EnvironmentWorld,
) {
    render_frame_inner(
        pixmap,
        width,
        height,
        ground_y,
        time,
        cam,
        characters,
        rigs,
        fx,
        subtitle,
        scene,
        Some(world),
        Some(sky),
        Some(cosmos),
        Some(house),
        Some(vehicle),
        Some(rocket),
        Some(physics),
        Some(projectiles),
        Some(environment),
        None,
        None,
        None,
    );
}

/// Frame completo + cordas/correntes/plataformas (P9/P8):
/// plataforma atrás dos personagens, corda e peso na frente.
#[allow(clippy::too_many_arguments)]
pub fn render_frame_with_ropes(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
    scene: &SceneParams,
    world: &DestructionWorld,
    sky: &SkyWorld,
    cosmos: &CosmosWorld,
    house: &HouseSite,
    vehicle: &Vehicle,
    rocket: &Rocket,
    physics: &PhysicsWorld,
    projectiles: &ProjectileWorld,
    environment: &EnvironmentWorld,
    ropes: &RopeWorld,
) {
    render_frame_inner(
        pixmap,
        width,
        height,
        ground_y,
        time,
        cam,
        characters,
        rigs,
        fx,
        subtitle,
        scene,
        Some(world),
        Some(sky),
        Some(cosmos),
        Some(house),
        Some(vehicle),
        Some(rocket),
        Some(physics),
        Some(projectiles),
        Some(environment),
        Some(ropes),
        None,
        None,
    );
}

/// Frame completo + objetos de rua vivos (P5): hidrante com
/// jato, semáforo, poste de luz, placa, lixeira e árvore —
/// atrás dos personagens, gotas/folhas na frente.
#[allow(clippy::too_many_arguments)]
pub fn render_frame_with_props(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
    scene: &SceneParams,
    world: &DestructionWorld,
    sky: &SkyWorld,
    cosmos: &CosmosWorld,
    house: &HouseSite,
    vehicle: &Vehicle,
    rocket: &Rocket,
    physics: &PhysicsWorld,
    projectiles: &ProjectileWorld,
    environment: &EnvironmentWorld,
    ropes: &RopeWorld,
    props: &PropWorld,
    physics3d: &Physics3DWorld,
) {
    render_frame_inner(
        pixmap,
        width,
        height,
        ground_y,
        time,
        cam,
        characters,
        rigs,
        fx,
        subtitle,
        scene,
        Some(world),
        Some(sky),
        Some(cosmos),
        Some(house),
        Some(vehicle),
        Some(rocket),
        Some(physics),
        Some(projectiles),
        Some(environment),
        Some(ropes),
        Some(props),
        Some(physics3d),
    );
}

// Helper interno de desenho: parâmetros são as coordenadas/cores
// da primitiva; agrupar em struct não melhora a leitura aqui.
#[allow(clippy::too_many_arguments)]
pub fn render_frame_with_rigs(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
) {
    render_frame_inner(
        pixmap,
        width,
        height,
        ground_y,
        time,
        cam,
        characters,
        rigs,
        fx,
        subtitle,
        &SceneParams::default(),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_frame_inner(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
    scene: &SceneParams,
    world: Option<&DestructionWorld>,
    sky: Option<&SkyWorld>,
    cosmos: Option<&CosmosWorld>,
    house: Option<&HouseSite>,
    vehicle: Option<&Vehicle>,
    rocket: Option<&Rocket>,
    physics: Option<&PhysicsWorld>,
    projectiles: Option<&ProjectileWorld>,
    environment: Option<&EnvironmentWorld>,
    ropes: Option<&RopeWorld>,
    props: Option<&PropWorld>,
    physics3d: Option<&Physics3DWorld>,
) {
    let prof = profile_enabled();
    let m0 = std::time::Instant::now();
    // Altitude cósmica: a cidade/rua afunda para fora do quadro
    // conforme a câmera sobe (sem corte), e o céu escurece.
    let altitude = cosmos.map(|c| c.altitude).unwrap_or(0.0);
    let sink = altitude * height * 1.25;
    // Cenário 3D (rodada 29): malha em perspectiva real com
    // personagem anime 2D dentro; só perto do chão.
    let world3d = scene.world3d > 0.5 && altitude < 0.05;
    let mut cam3d: Option<scene3d::Camera3D> = None;
    // 1. Background / Impact Frame override
    if cam.impact_flash > 0.15 {
        pixmap.fill(tiny_skia::Color::from_rgba8(245, 245, 255, 255));
    } else if world3d {
        cam3d = Some(scene3d::draw_scene3d(
            pixmap,
            width,
            height,
            ground_y,
            time,
            cam.orbit,
            cam.pos.x,
            scene.daylight,
            world,
            house,
            environment,
            physics,
            vehicle,
            props,
            physics3d,
        ));
    } else {
        // Luz do Sol cósmico tinge o céu da rua: Sol ferido/morto
        // apaga o sol do céu mesmo depois de voltar à Terra.
        let sun_light = cosmos.map(|c| c.light_factor().min(1.0)).unwrap_or(1.0);
        draw_parallax_background(
            pixmap,
            width,
            height,
            ground_y + sink,
            cam,
            time,
            scene,
            world.is_some(),
            sky,
            altitude,
            sun_light,
        );
        if let Some(cosmos) = cosmos {
            if altitude > 0.01 || cosmos.sun_integrity < 0.999 {
                draw_cosmos(pixmap, width, height, time, cosmos);
            }
        }
    }
    let ma = std::time::Instant::now();
    let shake0 = cam.shake_offset(time);
    let world_offset = Vec2::new(-cam.pos.x + shake0.x, -cam.pos.y + shake0.y + sink);
    if let Some(world) = world {
        if cam.impact_flash <= 0.15 && !world3d {
            draw_destruction_back(pixmap, world, world_offset, time);
        }
    }
    let mb = std::time::Instant::now();
    // Profundidade (06h12): névoa atmosférica entre o plano
    // distante (montanhas/prédios do fundo) e o plano dos
    // personagens — o fundo desbota para a cor do céu perto do
    // horizonte e o primeiro plano fica nítido. Sem custo de
    // blur: 28 faixas com alpha em sino.
    if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
        let day = scene.daylight.clamp(0.0, 1.0);
        let fog_rgb = (
            (38.0 + 168.0 * day) as u8,
            (52.0 + 168.0 * day) as u8,
            (86.0 + 150.0 * day) as u8,
        );
        let peak = 0.24 + scene.fog_density.clamp(0.0, 1.0) * 0.30;
        let horizon = ground_y + sink - cam.pos.y;
        let top = horizon - height * 0.34;
        for i in 0..28 {
            let t = i as f32 / 27.0;
            let bell = (t * std::f32::consts::PI).sin().powf(1.4);
            let alpha = (peak * bell * 255.0) as u8;
            if alpha > 2 {
                fill_rect(
                    pixmap,
                    0.0,
                    top + t * height * 0.36,
                    width,
                    height * 0.36 / 28.0 + 1.0,
                    Color::rgba(fog_rgb.0, fog_rgb.1, fog_rgb.2, alpha),
                );
            }
        }
    }
    // Casa em construção/pronta (canteiro, tijolos, interior) atrás
    // dos personagens; a moldura da fachada volta por cima deles.
    if let Some(house) = house {
        if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
            draw_house(pixmap, house, world_offset, time);
        }
    }

    // 1a2. Terreno vivo (P7/P8): bacia de água/gelo/lama sobre
    // a rua, atrás de personagens e objetos.
    if let Some(environment) = environment {
        if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
            draw_environment_back(pixmap, environment, world_offset, time);
        }
    }

    // 1b. Foguete (E5): casco atrás dos ocupantes; a frente
    // (janelas/painel) fecha depois deles. Não afunda com a
    // altitude: é ele que sobe, a cidade é que fica.
    let rocket_offset = Vec2::new(-cam.pos.x + shake0.x, -cam.pos.y + shake0.y);
    if let Some(rocket) = rocket {
        if cam.impact_flash <= 0.15 {
            draw_rocket_back(pixmap, rocket, rocket_offset, time);
        }
    }

    // 1c. Plataformas móveis/quebráveis (P8) atrás dos
    // personagens: quem está em cima fica inteiro no quadro.
    if let Some(ropes) = ropes {
        if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
            draw_platforms(pixmap, ropes, world_offset, time);
        }
    }

    // 1d. Objetos de rua vivos (P5) atrás dos personagens:
    // hidrante/semáforo/poste/placa/lixeira/árvore na calçada.
    if let Some(props) = props {
        if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
            draw_props(pixmap, props, world_offset, time);
        }
    }

    // 1e. Profundidade (bug 3): escombro assentado e objeto
    // físico atrás dos pés desenham ANTES do personagem, que
    // nunca mais some atrás de caixa/pilha sem intenção.
    let feet_y = characters.iter().map(|c| c.pos.y).fold(ground_y, f32::max);
    if cam.impact_flash <= 0.15 && !world3d {
        if let Some(world) = world {
            draw_debris_layer(pixmap, world, world_offset, false);
        }
        if let Some(physics) = physics {
            if altitude < 0.5 && !world3d {
                draw_physics_layer(pixmap, physics, world_offset, Some(false), feet_y);
            }
        }
    }

    let m1 = std::time::Instant::now();
    // 2. Speed lines behind characters
    if cam.speed_lines > 0.05 {
        draw_speed_lines(pixmap, width, height, time, cam.speed_lines);
    }

    // 3. Characters
    let shake = cam.shake_offset(time);
    let offset = Vec2::new(-cam.pos.x + shake.x, -cam.pos.y + shake.y);

    // Ordem de desenho segue o plano de profundidade (K3):
    // quem está no fundo desenha antes, quem está na frente cobre.
    let mut order: Vec<usize> = (0..characters.len()).collect();
    order.sort_by(|&a, &b| {
        characters[a]
            .depth
            .partial_cmp(&characters[b].depth)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for i in order {
        let ch = &characters[i];
        if let Some(Some(rig)) = rigs.get(i) {
            if rig.has_any() {
                draw_sprite_character(pixmap, ch, rig, offset);
                continue;
            }
        }
        if let Some(cam3d) = &cam3d {
            // Billboard anime 2D dentro do mundo 3D: pés
            // projetados e escala do plano de profundidade.
            // Dirigindo: billboard no plano do carro (z da rua),
            // senão o motorista descola da cabine em 3D.
            // Entrando na casa aberta (rodada 33): o plano z
            // desliza suave da rua para o interior conforme o
            // personagem se aproxima — os dois entram juntos
            // sem pulo de plano nem corte na borda do quadro.
            let street_z = (ch.depth.clamp(0.0, 1.0) - 0.5) * 420.0;
            let z = if ch.action == Action::Drive {
                88.0
            } else {
                scene3d::actor_z_in_house(house, ch.pos.x, street_z)
            };
            // Motorista: corpo centrado na cabine (o assento é
            // o quadril; sem o recuo ele senta na borda do vidro).
            let draw_x = if ch.action == Action::Drive {
                ch.pos.x - ch.facing.signum() * 48.0
            } else {
                ch.pos.x
            };
            let (feet, rel) = scene3d::billboard_scale(cam3d, draw_x, z);
            let mut billboard = ch.clone();
            billboard.depth = (((rel - 0.68) / 0.64).clamp(0.0, 1.0)
                * if ch.action == Action::Drive {
                    0.05
                } else {
                    1.0
                })
            .clamp(0.0, 1.0);
            // Altura real dos pés: pulo sobe, assento do carro
            // desce (pos.y abaixo do chão) — motorista sentado
            // DENTRO da cabine, não ao lado dela (rodada 31).
            let lift = (ch.ground_y - ch.pos.y) * rel;
            billboard.pos = Vec2::new(feet.x, feet.y - lift);
            if ch.action == Action::Drive {
                if let Some(v) = vehicle {
                    let anchor = scene3d::driver_anchor(cam3d, v);
                    billboard.pos = Vec2::new(anchor.x, anchor.y - lift);
                    billboard.ground_y = anchor.y;
                }
            }
            billboard.ground_y = feet.y;
            // Pose acompanha o billboard projetado (rodada 31:
            // sem isto o motorista descolava da cabine).
            let delta = billboard.pos - ch.pos;
            billboard.pose.translate(delta);
            for chain in [&mut billboard.hair_chain, &mut billboard.cape_chain] {
                for node in &mut chain.nodes {
                    node.pos += delta;
                    node.prev += delta;
                }
            }
            billboard.cape_cloth.translate(delta);
            draw_character_depth(
                pixmap,
                &billboard,
                Vec2::ZERO,
                time,
                cam.impact_flash > 0.15,
            );
        } else {
            draw_character_depth(pixmap, ch, offset, time, cam.impact_flash > 0.15);
        }
    }

    // 3a0. Vidro da cabine por cima do motorista no mundo 3D:
    // ele senta dentro e o vidro fecha na frente dele.
    if let (Some(cam3d), Some(vehicle)) = (&cam3d, vehicle) {
        if cam.impact_flash <= 0.15 && altitude < 0.05 {
            scene3d::draw_vehicle_glass_front(pixmap, cam3d, vehicle, time);
        }
    }

    // 3a. Moldura da fachada no corte transversal (profundidade).
    if let Some(house) = house {
        if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
            draw_house_front(pixmap, house, offset + Vec2::new(0.0, sink));
        }
    }

    // 3a2. Carro por cima dos ocupantes: porta cobre as pernas,
    // vidro translúcido mostra cabeça/tronco de quem dirige.
    if let Some(vehicle) = vehicle {
        if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
            draw_vehicle(pixmap, vehicle, offset + Vec2::new(0.0, sink), time);
        }
    }

    // 3a3. Frente do foguete sobre os ocupantes (janelas).
    if let Some(rocket) = rocket {
        if cam.impact_flash <= 0.15 {
            draw_rocket_front(pixmap, rocket, rocket_offset, time);
        }
    }

    // 3b. Só escombro VOANDO passa na frente; assentado já foi
    // desenhado atrás (profundidade, bug 3/9).
    if let Some(world) = world {
        if cam.impact_flash <= 0.15 && !world3d {
            draw_debris_layer(pixmap, world, offset + Vec2::new(0.0, sink), true);
        }
    }

    // 3b2. Objetos físicos na frente só quando carregados ou
    // mais perto da câmera que os pés do personagem.
    if let Some(physics) = physics {
        if cam.impact_flash <= 0.15 && altitude < 0.5 && !world3d {
            draw_physics_layer(
                pixmap,
                physics,
                offset + Vec2::new(0.0, sink),
                Some(true),
                feet_y,
            );
        }
    }

    // 3b3. Projéteis e escudos de energia (P6): bolha sobre o
    // personagem, esferas com rastro na frente de tudo do mundo.
    if let Some(projectiles) = projectiles {
        if cam.impact_flash <= 0.15 {
            draw_projectiles(pixmap, projectiles, offset, time);
        }
    }

    // 3b4. Véu do terreno (P7/P8): água translúcida sobre as
    // pernas de quem está dentro, superfície ondulando,
    // ondulações e gotas do respingo.
    if let Some(environment) = environment {
        if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
            draw_environment_front(pixmap, environment, offset + Vec2::new(0.0, sink), time);
        }
    }

    // 3b5. Cordas/correntes com peso (P9) na frente: o
    // pêndulo passa por cima de quem estiver no caminho.
    if let Some(ropes) = ropes {
        if cam.impact_flash <= 0.15 && altitude < 0.05 {
            draw_ropes(pixmap, ropes, offset + Vec2::new(0.0, sink), time);
        }
    }

    // 3c. Primeiro plano (C8): postes/fios/folhas na frente da
    // câmera com parallax rápido, só perto do chão.
    if cam.impact_flash <= 0.15 && altitude < 0.05 && !world3d {
        draw_foreground(pixmap, width, height, ground_y + sink, cam, time);
    }
    // Desfoque de profundidade sobre o MUNDO (antes do HUD, que
    // fica sempre nítido e legível).
    if cam.impact_flash <= 0.15 && scene.depth_of_field > 0.02 && altitude < 0.05 && !world3d {
        apply_depth_of_field(pixmap, ground_y + sink, scene.depth_of_field);
    }
    // HUD por cima de tudo do mundo (antes de partículas/legenda).
    if cam.impact_flash <= 0.15 {
        for ch in characters {
            draw_hp_hud(pixmap, ch, offset, time);
        }
    }

    let m2 = std::time::Instant::now();
    // 4. Partículas por tipo: faísca é risco na direção da
    // velocidade, fogo tem núcleo claro, fumaça/vapor são véus
    // suaves que crescem, brasa de aura brilha, poeira assenta.
    for p in &fx.particles {
        let alpha_f = (p.life / p.max_life).clamp(0.0, 1.0);
        // Entra suave, sai suave (sem pop de spawn).
        let fade = (alpha_f * 3.0).min(1.0) * ((1.0 - alpha_f) * 6.0).clamp(0.25, 1.0);
        let c = p.color.with_alpha((p.color.a as f32 * fade) as u8);
        let pos = p.pos + offset;
        match p.kind {
            ParticleKind::Ring => {
                if let Some(path) = PathBuilder::from_circle(pos.x, pos.y, p.size) {
                    pixmap.stroke_path(
                        &path,
                        &to_paint(c),
                        &stroke_w(6.0 * alpha_f + 2.0),
                        Transform::identity(),
                        None,
                    );
                }
            }
            ParticleKind::Spark => {
                let tail = pos - p.vel * 0.028;
                draw_line(pixmap, tail, pos, (p.size * 0.9).max(1.2), c);
                draw_circle(pixmap, pos, p.size * 0.55, c.lighten(0.5), None);
            }
            ParticleKind::Fire => {
                let flicker = 0.85 + 0.3 * (time * 31.0 + p.seed * 9.0).sin().abs();
                draw_circle(pixmap, pos, p.size * flicker, c, None);
                draw_circle(
                    pixmap,
                    pos,
                    p.size * 0.55 * flicker,
                    Color::rgba(255, 216, 120, (200.0 * fade) as u8),
                    None,
                );
                draw_circle(
                    pixmap,
                    pos,
                    p.size * 0.26,
                    Color::rgba(255, 248, 220, (220.0 * fade) as u8),
                    None,
                );
            }
            ParticleKind::AuraMote => {
                draw_circle(
                    pixmap,
                    pos,
                    p.size * 2.1,
                    c.with_alpha((c.a as f32 * 0.30) as u8),
                    None,
                );
                draw_circle(pixmap, pos, p.size, c.lighten(0.45), None);
            }
            ParticleKind::Smoke | ParticleKind::Vapor => {
                draw_circle(
                    pixmap,
                    pos,
                    p.size,
                    c.with_alpha((c.a as f32 * 0.55) as u8),
                    None,
                );
                draw_circle(
                    pixmap,
                    pos + Vec2::new(p.size * 0.3, -p.size * 0.18),
                    p.size * 0.68,
                    c,
                    None,
                );
            }
            ParticleKind::Dust => {
                draw_circle(pixmap, pos, p.size * (0.5 + 0.5 * alpha_f), c, None);
            }
        }
    }

    // 4b. Atmospheric diagonal anime rain streaks + floating embers
    if cam.impact_flash <= 0.15 {
        for r in 0..(42.0 * scene.rain_intensity.clamp(0.0, 2.0)).round() as usize {
            let rx = ((r as f32 * 97.3 + time * 420.0) % (width + 160.0)) - 80.0;
            let ry = ((r as f32 * 131.7 + time * 980.0) % (height + 120.0)) - 60.0;
            let slant = (scene.wind.x * 0.06).clamp(-46.0, 46.0);
            draw_line(
                pixmap,
                Vec2::new(rx, ry),
                Vec2::new(rx + slant, ry + 34.0),
                1.4,
                Color::rgba(190, 220, 255, 72),
            );
        }
        for e in 0..(14.0 * scene.ember_intensity.clamp(0.0, 2.0)).round() as usize {
            let ex = ((e as f32 * 173.0 + time * 35.0) % width).abs();
            let ey = height - ((e as f32 * 89.0 + time * 48.0) % (height * 0.72));
            let pulse = 0.5 + 0.5 * (time * 6.0 + e as f32).sin();
            draw_circle(
                pixmap,
                Vec2::new(ex, ey),
                2.2 + pulse * 1.4,
                Color::rgba(140, 210, 255, (110.0 * pulse) as u8),
                None,
            );
        }
    }

    // 4c. Neblina do cenário (véu sobre a cena, antes do zoom/legenda)
    if scene.fog_density > 0.01 && cam.impact_flash <= 0.15 {
        let alpha = (scene.fog_density.clamp(0.0, 1.0) * 110.0) as u8;
        pixmap.fill_rect(
            tiny_skia::Rect::from_xywh(0.0, 0.0, width, height).unwrap(),
            &to_paint(Color::rgba(198, 210, 224, alpha)),
            Transform::identity(),
            None,
        );
    }

    let m3 = std::time::Instant::now();
    // 5. Apply cinematic camera zoom & focus cut (clamped so no dark edge strips ever appear)
    if cam.zoom > 1.02 {
        let z = cam.zoom.clamp(1.0, 2.2);
        let half_w = (width * 0.5) / z;
        let half_h = (height * 0.5) / z;
        let fx = cam.focus.x.clamp(half_w, width - half_w);
        let fy = cam.focus.y.clamp(half_h, height - half_h);
        let src_copy = pixmap.clone();
        let tf = Transform::from_translate(-fx, -fy)
            .post_scale(z, z)
            .post_translate(width * 0.5, height * 0.5);
        pixmap.fill(tiny_skia::Color::from_rgba8(14, 18, 34, 255));
        let paint = tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            opacity: 1.0,
            ..tiny_skia::PixmapPaint::default()
        };
        pixmap.draw_pixmap(0, 0, src_copy.as_ref(), &paint, tf, None);
    }
    let m4 = std::time::Instant::now();
    // 5b. Pós-processo cinematográfico (V4): vinheta + grão de filme
    // determinístico + grading quente leve. Antes da legenda, para a
    // legenda ficar limpa por cima de tudo.
    if cam.impact_flash <= 0.15 {
        apply_post_process(pixmap, width, height, time);
    }
    let m5 = std::time::Instant::now();
    // 6. Legenda por último (depois do zoom) para nunca ser cortada.
    if let Some(text) = subtitle {
        subtitle::draw_subtitle(pixmap, width, height, text);
    }
    if prof {
        profile_sections([m0, ma, mb, m1, m2, m3, m4, m5, std::time::Instant::now()]);
    }
}

/// Sol destrutível (E3): coroa com labaredas animadas (mais
/// violentas conforme racha), granulação, fissuras escuras pelo
/// dano e núcleo encolhendo; supernova vira anel de onda de
/// choque expandindo + plasma esfriando + resto apagado.
fn draw_sun_cosmos(pixmap: &mut Pixmap, time: f32, cosmos: &CosmosWorld) {
    let sp = cosmos.sun_pos();
    let sr = cosmos.sun_radius();
    // Plasma arrancado (antes e depois da supernova).
    for f in &cosmos.sun_fragments {
        let heat = f.heat();
        let a = (40.0 + 200.0 * heat) as u8;
        draw_circle(
            pixmap,
            f.pos,
            f.radius * 2.6,
            Color::rgba(255, 140, 40, (a as f32 * 0.40) as u8),
            None,
        );
        draw_circle(pixmap, f.pos, f.radius, Color::rgba(255, 170, 60, a), None);
        draw_circle(
            pixmap,
            f.pos,
            f.radius * 0.5,
            Color::rgba(255, 244, 200, a),
            None,
        );
    }
    if cosmos.altitude <= 0.02 {
        return; // no chão, o sol do céu (tingido) é quem aparece
    }
    if cosmos.sun_integrity > 0.0 {
        let integrity = cosmos.sun_integrity;
        let core_r = sr * (0.42 + 0.58 * integrity);
        let flare = cosmos.flare_intensity();
        // Halo + coroa.
        draw_circle(
            pixmap,
            sp,
            sr * 1.85,
            Color::rgba(255, 190, 80, (34.0 * integrity + 8.0) as u8),
            None,
        );
        draw_circle(
            pixmap,
            sp,
            sr * 1.38,
            Color::rgba(255, 214, 110, (58.0 * integrity + 10.0) as u8),
            None,
        );
        // Labaredas: arcos/línguas de fogo girando e pulsando.
        for k in 0..8 {
            let ang = k as f32 / 14.0 * std::f32::consts::TAU + time * 0.11;
            let wob = 0.6 + 0.4 * (time * 3.1 + k as f32 * 1.93).sin().abs();
            let len = sr * (0.22 + 0.62 * flare * wob * (0.55 + ((k * 37) % 10) as f32 / 14.0));
            let base = sp + Vec2::new(ang.cos() * core_r * 0.92, ang.sin() * core_r * 0.92);
            let tip = sp
                + Vec2::new(
                    (ang + 0.16 * wob).cos() * (core_r + len),
                    (ang + 0.16 * wob).sin() * (core_r + len),
                );
            let mid = sp
                + Vec2::new(
                    (ang - 0.10).cos() * (core_r + len * 0.55),
                    (ang - 0.10).sin() * (core_r + len * 0.55),
                );
            fill_poly(
                pixmap,
                &[base, mid, tip],
                Color::rgba(255, 150, 45, (130.0 * integrity + 35.0) as u8),
                None,
            );
            draw_line(
                pixmap,
                base,
                tip,
                3.5 + flare * 3.0,
                Color::rgba(255, 205, 95, 200),
            );
        }
        // Corpo: camadas quentes + granulação determinística.
        draw_circle(pixmap, sp, core_r, Color::rgba(255, 176, 64, 255), None);
        draw_circle(
            pixmap,
            sp + Vec2::new(-core_r * 0.16, -core_r * 0.18),
            core_r * 0.82,
            Color::rgba(255, 214, 110, 255),
            None,
        );
        draw_circle(
            pixmap,
            sp + Vec2::new(-core_r * 0.22, -core_r * 0.26),
            core_r * 0.55,
            Color::rgba(255, 244, 190, 255),
            None,
        );
        for i in 0..26 {
            // Granulação espalhada (hash determinístico, sem anel).
            let h1 = ((i as u32).wrapping_mul(2654435761) >> 8) as f32 / 16_777_216.0;
            let h2 = ((i as u32).wrapping_mul(2246822519) >> 8) as f32 / 16_777_216.0;
            let ang = h1 * std::f32::consts::TAU + time * 0.02;
            let dist = core_r * 0.82 * h2.sqrt();
            let gp = sp + Vec2::new(ang.cos() * dist, ang.sin() * dist);
            draw_circle(
                pixmap,
                gp,
                core_r * (0.035 + h1 * 0.05),
                Color::rgba(232, 128, 40, 110),
                None,
            );
        }
        // Fissuras escuras proporcionais ao dano.
        let damage = 1.0 - integrity;
        if damage > 0.04 {
            let cracks = (damage * 10.0).ceil() as usize;
            for i in 0..cracks {
                let ang = i as f32 * 2.399 + 1.1;
                let mut prev = sp + Vec2::new(ang.cos() * core_r * 0.10, ang.sin() * core_r * 0.10);
                for seg in 1..=4 {
                    let frac = seg as f32 / 4.0;
                    let wob = ((i * 17 + seg * 5) % 5) as f32 - 2.0;
                    let pt = sp
                        + Vec2::new(
                            (ang + wob * 0.07).cos() * core_r * frac * (0.35 + damage * 0.65),
                            (ang + wob * 0.07).sin() * core_r * frac * (0.35 + damage * 0.65),
                        );
                    draw_line(
                        pixmap,
                        prev,
                        pt,
                        2.0 + damage * 4.5,
                        Color::rgba(120, 42, 18, 240),
                    );
                    prev = pt;
                }
            }
        }
    } else if let Some(age) = cosmos.supernova_age {
        // Resto apagado + anéis da onda de choque expandindo.
        let fade = (-age * 0.45).exp();
        draw_circle(
            pixmap,
            sp,
            sr * 0.30,
            Color::rgba(255, 230, 190, (200.0 * fade) as u8),
            None,
        );
        draw_circle(pixmap, sp, sr * 0.16, Color::rgba(190, 200, 225, 190), None);
        for ring in 0..3 {
            let rr = cosmos.shockwave_radius - ring as f32 * 46.0;
            if rr > 10.0 {
                if let Some(path) = PathBuilder::from_circle(sp.x, sp.y, rr) {
                    let a = (235.0 * fade.sqrt() * (1.0 - ring as f32 * 0.28)) as u8;
                    pixmap.stroke_path(
                        &path,
                        &to_paint(Color::rgba(255, 205, 130, a)),
                        &stroke_w(13.0 - ring as f32 * 3.2),
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
    }
}

/// Escala cósmica (E1/E2/E4): véu do espaço escurecendo com a
/// altitude, estrelas cintilando, Lua grande com crateras e
/// rachaduras proporcionais ao dano (quebrada = só fragmentos),
/// fragmentos em órbita, asteroides com rastro e o arco da Terra
/// embaixo quando já está no espaço.
fn draw_cosmos(pixmap: &mut Pixmap, w: f32, h: f32, time: f32, cosmos: &CosmosWorld) {
    let dark = cosmos.darkness();
    if dark > 0.01 {
        pixmap.fill_rect(
            tiny_skia::Rect::from_xywh(0.0, 0.0, w, h).unwrap(),
            &to_paint(Color::rgba(4, 6, 20, (dark * 218.0) as u8)),
            Transform::identity(),
            None,
        );
    }
    // Estrelas: mais e mais brilhantes conforme o ar some.
    let stars = (26.0 + dark * 150.0) as usize;
    for i in 0..stars {
        let fx = ((i as f32 * 197.3) % w).abs();
        let fy = ((i as f32 * 113.7) % (h * 0.92)).abs();
        let tw = 0.45
            + 0.55
                * (time * (1.6 + (i % 5) as f32 * 0.5) + i as f32 * 1.7)
                    .sin()
                    .abs();
        let a = (dark * 235.0 * tw) as u8;
        if a > 8 {
            draw_circle(
                pixmap,
                Vec2::new(fx, fy),
                if i % 17 == 0 { 2.4 } else { 1.3 },
                Color::rgba(235, 242, 255, a),
                None,
            );
        }
    }
    // Arco da Terra embaixo (atmosfera azul) no espaço.
    if cosmos.altitude > 0.5 {
        let t = ((cosmos.altitude - 0.5) / 0.5).clamp(0.0, 1.0)
            * (1.0 - cosmos.moon_approach.clamp(0.0, 1.0));
        // Topo do arco só encosta na parte de baixo do quadro:
        // centro bem abaixo da tela, raio grande = curvatura suave.
        let earth_r = w * 1.58;
        let cy = h - 108.0 * t + earth_r;
        draw_circle(
            pixmap,
            Vec2::new(w * 0.5, cy),
            earth_r + 26.0,
            Color::rgba(70, 150, 255, (80.0 * t) as u8),
            None,
        );
        draw_circle(
            pixmap,
            Vec2::new(w * 0.5, cy),
            earth_r,
            Color::rgba(28, 84, 170, (235.0 * t) as u8),
            None,
        );
        // Continentes/nuvens da Terra como manchas claras.
        for i in 0..9 {
            let ex = w * (0.08 + 0.105 * i as f32);
            let ey = h - 34.0 * t - ((i * 37) % 26) as f32 * t;
            draw_circle(
                pixmap,
                Vec2::new(ex, ey),
                (26.0 + (i % 3) as f32 * 14.0) * t,
                Color::rgba(90, 190, 140, (120.0 * t) as u8),
                None,
            );
            draw_circle(
                pixmap,
                Vec2::new(ex + 30.0, ey + 4.0),
                20.0 * t,
                Color::rgba(240, 248, 255, (110.0 * t) as u8),
                None,
            );
        }
    }
    draw_sun_cosmos(pixmap, time, cosmos);
    // Lua: corpo com crateras; dano vira rachadura escura e o
    // lado quebrado perde pedaços (círculos do véu por cima).
    // Perto do chão quem desenha a Lua é o céu (sem duplicar).
    let mp = cosmos.moon_pos();
    let mr = cosmos.moon_radius();
    if cosmos.moon_integrity > 0.0 && cosmos.altitude > 0.02 {
        draw_circle(
            pixmap,
            mp,
            mr * 1.22,
            Color::rgba(210, 224, 255, (36.0 + dark * 40.0) as u8),
            None,
        );
        draw_circle(pixmap, mp, mr, Color::rgba(226, 232, 244, 255), None);
        draw_circle(
            pixmap,
            mp + Vec2::new(mr * 0.34, mr * 0.30),
            mr * 0.86,
            Color::rgba(178, 188, 210, 110),
            None,
        );
        let craters: [(f32, f32, f32); 7] = [
            (-0.38, -0.30, 0.17),
            (0.18, -0.44, 0.12),
            (0.42, 0.08, 0.20),
            (-0.12, 0.22, 0.14),
            (-0.52, 0.34, 0.10),
            (0.05, 0.52, 0.11),
            (0.58, -0.34, 0.09),
        ];
        for &(cx, cy, cr) in &craters {
            let c = mp + Vec2::new(cx * mr, cy * mr);
            draw_circle(pixmap, c, cr * mr, Color::rgba(150, 162, 188, 255), None);
            draw_circle(
                pixmap,
                c + Vec2::new(-cr * mr * 0.25, -cr * mr * 0.25),
                cr * mr * 0.72,
                Color::rgba(198, 208, 228, 255),
                None,
            );
        }
        let damage = 1.0 - cosmos.moon_integrity;
        if damage > 0.04 {
            // Rachaduras: linhas quebradas do centro para a borda,
            // quantidade/largura proporcionais ao dano.
            let cracks = (damage * 9.0).ceil() as usize;
            for i in 0..cracks {
                let ang = i as f32 * 2.399 + 0.6;
                let mut prev = mp + Vec2::new(ang.cos() * mr * 0.08, ang.sin() * mr * 0.08);
                for seg in 1..=4 {
                    let frac = seg as f32 / 4.0;
                    let wob = ((i * 13 + seg * 7) % 5) as f32 - 2.0;
                    let pt = mp
                        + Vec2::new(
                            (ang + wob * 0.06).cos() * mr * frac * (0.35 + damage * 0.65),
                            (ang + wob * 0.06).sin() * mr * frac * (0.35 + damage * 0.65),
                        );
                    draw_line(
                        pixmap,
                        prev,
                        pt,
                        1.6 + damage * 3.4,
                        Color::rgba(52, 58, 82, 235),
                    );
                    prev = pt;
                }
            }
            // Brilho quente nas fendas quando o dano é grave.
            if damage > 0.45 {
                draw_circle(
                    pixmap,
                    mp,
                    mr * 0.30,
                    Color::rgba(255, 170, 90, ((damage - 0.45) * 130.0) as u8),
                    None,
                );
            }
        }
    }
    // Fragmentos lunares: polígonos irregulares girando.
    for f in &cosmos.fragments {
        let mut pts = Vec::with_capacity(6);
        for k in 0..6 {
            let ang = f.angle + k as f32 / 6.0 * std::f32::consts::TAU;
            let rr = f.radius * (0.62 + ((f.seed as usize + k * 11) % 5) as f32 * 0.11);
            pts.push(f.pos + Vec2::new(ang.cos() * rr, ang.sin() * rr));
        }
        fill_poly(
            pixmap,
            &pts,
            Color::rgba(196, 206, 228, 255),
            Some((1.4, Color::rgba(90, 100, 130, 255))),
        );
        draw_circle(
            pixmap,
            f.pos,
            f.radius * 0.28,
            Color::rgba(150, 162, 188, 255),
            None,
        );
    }
    // Asteroides com rastro de fogo contra a velocidade.
    for a in &cosmos.asteroids {
        let tail = a.pos - a.vel.normalized() * a.radius * 4.2;
        draw_line(
            pixmap,
            tail,
            a.pos,
            a.radius * 0.55,
            Color::rgba(255, 150, 70, 120),
        );
        draw_line(
            pixmap,
            tail,
            a.pos,
            a.radius * 0.26,
            Color::rgba(255, 220, 150, 190),
        );
        let mut pts = Vec::with_capacity(7);
        for k in 0..7 {
            let ang = a.angle + k as f32 / 7.0 * std::f32::consts::TAU;
            let rr = a.radius * (0.66 + ((a.seed as usize + k * 7) % 5) as f32 * 0.10);
            pts.push(a.pos + Vec2::new(ang.cos() * rr, ang.sin() * rr));
        }
        fill_poly(
            pixmap,
            &pts,
            Color::rgba(128, 104, 92, 255),
            Some((1.6, Color::rgba(70, 54, 46, 255))),
        );
        draw_circle(
            pixmap,
            a.pos,
            a.radius * 0.34,
            Color::rgba(255, 190, 110, 220),
            None,
        );
    }
}

/// Céu vivo (C1/C2): sol com coroa animada, lua crescente, nuvens
/// em subcamadas (longe primeiro) com integridade visível — nuvem
/// rasgada perde os tufos, dissipada some e abre o céu — e sombra
/// projetada de cada nuvem no chão.
#[allow(clippy::too_many_arguments)]
fn draw_sky_world(
    pixmap: &mut Pixmap,
    w: f32,
    h: f32,
    ground_y: f32,
    cam: &Camera,
    time: f32,
    scene: &SceneParams,
    sky: &SkyWorld,
    altitude: f32,
    sun_light: f32,
) {
    // Subindo: sol/nuvens afundam para fora do quadro (a Lua
    // cósmica, desenhada à parte, é quem se aproxima).
    let sky_sink = altitude * h * 1.05;
    let sx = sky.sun.x - cam.pos.x * 0.03;
    let sy = sky.sun.y + sky_sink;
    // Coroa: raios curtos girando devagar + halo pulsante.
    // Sol cósmico ferido/morto apaga este sol junto (sun_light).
    let pulse = 1.0 + 0.05 * (time * 2.4).sin();
    // Hora do dia coerente: Sol só com luz do dia, e baixo no
    // horizonte quando ela é pouca (alvorada/crepúsculo).
    let (sun_vis, moon_vis, _stars_vis) = celestial_visibility(scene.daylight);
    let sl = sun_light.clamp(0.0, 1.0) * sun_vis;
    let sy = sy + (1.0 - sun_vis) * h * 0.16;
    // Acima de altitude ~0,02 quem desenha sol/lua é o cosmos
    // (nas mesmas posições iniciais): nunca dois sóis no quadro.
    let celestial = altitude < 0.02;
    if sl > 0.04 && celestial {
        draw_circle(
            pixmap,
            Vec2::new(sx, sy),
            96.0 * pulse * (0.4 + 0.6 * sl),
            Color::rgba(255, 226, 160, (70.0 * sl) as u8),
            None,
        );
        for k in 0..12 {
            let a = k as f32 / 12.0 * std::f32::consts::TAU + time * 0.07;
            let r0 = 66.0;
            let r1 = 84.0 + 10.0 * (time * 3.0 + k as f32 * 1.7).sin().abs();
            draw_line(
                pixmap,
                Vec2::new(sx + a.cos() * r0, sy + a.sin() * r0),
                Vec2::new(sx + a.cos() * r1, sy + a.sin() * r1),
                4.0,
                Color::rgba(255, 232, 170, (150.0 * sl) as u8),
            );
        }
        draw_circle(
            pixmap,
            Vec2::new(sx, sy),
            62.0 * (0.45 + 0.55 * sl),
            Color::rgba(255, 240, 195, (215.0 * sl) as u8),
            None,
        );
        draw_circle(
            pixmap,
            Vec2::new(sx, sy),
            50.0 * (0.45 + 0.55 * sl),
            Color::rgba(255, 250, 225, (255.0 * sl) as u8),
            None,
        );
    }

    // Lua crescente só à noite/crepúsculo, pálida na alvorada e
    // descendo para fora conforme o dia clareia. O recorte escuro
    // usa a cor do céu do preset (não um azul fixo que vira mancha).
    if celestial && moon_vis > 0.03 {
        let mx = sky.moon.x - cam.pos.x * 0.03;
        let my = sky.moon.y + sky_sink + (1.0 - moon_vis) * h * 0.10;
        let a = (235.0 * moon_vis) as u8;
        draw_circle(
            pixmap,
            Vec2::new(mx, my),
            34.0,
            Color::rgba(238, 242, 252, a),
            None,
        );
        let cut = scene.sky_top.unwrap_or(Color::rgb(38, 54, 102));
        draw_circle(
            pixmap,
            Vec2::new(mx + 14.0, my - 6.0),
            29.0,
            cut.with_alpha(a),
            None,
        );
    }

    // Nuvens longe → perto; sombra no chão antes do corpo da nuvem.
    let mut order: Vec<&Cloud> = sky.clouds.iter().collect();
    order.sort_by(|a, b| {
        a.layer
            .partial_cmp(&b.layer)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for c in &order {
        if c.integrity <= 0.02 {
            continue;
        }
        let x = c.pos.x - cam.pos.x * c.parallax();
        let shadow_a = (46.0 * c.integrity * (0.4 + c.layer * 0.6)) as u8;
        // Sombra elíptica deslocada a favor do vento.
        let shx = x + scene.wind.x * -0.05;
        for i in 0..14 {
            let a0 = i as f32 / 14.0 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / 14.0 * std::f32::consts::TAU;
            let pts = [
                Vec2::new(shx, ground_y + 10.0),
                Vec2::new(
                    shx + a0.cos() * c.radius() * 0.95,
                    ground_y + 10.0 + a0.sin() * 9.0,
                ),
                Vec2::new(
                    shx + a1.cos() * c.radius() * 0.95,
                    ground_y + 10.0 + a1.sin() * 9.0,
                ),
            ];
            fill_poly(pixmap, &pts, Color::rgba(10, 12, 24, shadow_a), None);
        }
    }
    for c in &order {
        if c.integrity <= 0.02 {
            continue;
        }
        let x = c.pos.x - cam.pos.x * c.parallax();
        let y = c.pos.y + sky_sink;
        let sc = c.scale;
        // Tempestade: cinza-azulada escura; comum: clara quente.
        let (cc, cs) = if c.storm {
            (Color::rgba(96, 104, 128, 245), Color::rgba(58, 64, 86, 245))
        } else {
            (
                Color::rgba(252, 240, 228, 245),
                Color::rgba(198, 178, 206, 245),
            )
        };
        // Tufos somem conforme a integridade cai (rasgo visível):
        // cada tufo tem um limiar próprio determinístico.
        let puffs: [(f32, f32, f32); 6] = [
            (0.0, 0.0, 36.0),
            (38.0, 5.0, 29.0),
            (-36.0, 6.0, 27.0),
            (18.0, -14.0, 26.0),
            (-18.0, -12.0, 24.0),
            (58.0, 12.0, 20.0),
        ];
        for (i, &(px, py, pr)) in puffs.iter().enumerate() {
            let threshold = ((c.seed as usize + i * 29) % 100) as f32 / 100.0;
            if c.integrity < threshold * 0.92 {
                continue;
            }
            let shrink = 0.45 + 0.55 * c.integrity;
            // Fade nas bordas do quadro e no topo: nuvem entrando/
            // saindo dissolve em vez de virar mancha cortada no canto.
            let edge = ((x + c.radius()) / (c.radius() * 1.4))
                .clamp(0.0, 1.0)
                .min(((w - x + c.radius()) / (c.radius() * 1.4)).clamp(0.0, 1.0))
                .min(((y + c.radius() * 0.7) / (c.radius() * 0.9)).clamp(0.0, 1.0));
            let alpha = (245.0 * (0.35 + 0.65 * c.integrity) * edge) as u8;
            draw_circle(
                pixmap,
                Vec2::new(x + px * sc, y + py * sc + 8.0 * sc),
                pr * sc * shrink,
                cs.with_alpha(alpha),
                None,
            );
            draw_circle(
                pixmap,
                Vec2::new(x + px * sc, y + py * sc),
                pr * sc * shrink,
                cc.with_alpha(alpha),
                None,
            );
        }
        // Barriga escura da tempestade prestes a chover.
        if c.storm && c.integrity > 0.4 {
            draw_circle(
                pixmap,
                Vec2::new(x, y + 16.0 * sc),
                30.0 * sc,
                Color::rgba(44, 50, 70, (120.0 * c.integrity) as u8),
                None,
            );
        }
    }
    let _ = (w, h);
}

// Helper interno de desenho: parâmetros são as coordenadas/cores
// da primitiva; agrupar em struct não melhora a leitura aqui.
#[allow(clippy::too_many_arguments)]
fn draw_parallax_background(
    pixmap: &mut Pixmap,
    w: f32,
    h: f32,
    ground_y: f32,
    cam: &Camera,
    time: f32,
    scene: &SceneParams,
    destructible: bool,
    sky: Option<&SkyWorld>,
    altitude: f32,
    sun_light: f32,
) {
    // Sky layers (cel-shaded sunset/sky bands); com preset de cenário, as
    // faixas interpolam entre sky_top e sky_bottom do preset.
    let lerp_color = |a: Color, b: Color, t: f32| {
        let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
        Color::rgb(m(a.r, b.r), m(a.g, b.g), m(a.b, b.b))
    };
    let bands = match (scene.sky_top, scene.sky_bottom) {
        (Some(top), Some(bottom)) => [
            (0.0, 0.30, top),
            (0.30, 0.55, lerp_color(top, bottom, 0.38)),
            (0.55, 0.78, lerp_color(top, bottom, 0.72)),
            (0.78, 1.0, bottom),
        ],
        _ => [
            (0.0, 0.30, Color::rgb(26, 42, 88)),
            (0.30, 0.55, Color::rgb(52, 84, 146)),
            (0.55, 0.78, Color::rgb(138, 128, 180)),
            (0.78, 1.0, Color::rgb(238, 174, 132)),
        ],
    };
    for (y0, y1, color) in bands {
        let mut pb = PathBuilder::new();
        pb.push_rect(tiny_skia::Rect::from_xywh(0.0, h * y0, w, h * (y1 - y0) + 2.0).unwrap());
        if let Some(path) = pb.finish() {
            pixmap.fill_path(
                &path,
                &to_paint(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    // Estrelas cintilando só com céu escuro (de dia/alvorada somem).
    let (_sv, _mv, stars_vis) = celestial_visibility(scene.daylight);
    for st in 0..(26.0 * scene.star_intensity.clamp(0.0, 2.0) * stars_vis).round() as usize {
        let sx = ((st as f32 * 113.7 + 47.0) % w).abs();
        let sy = ((st as f32 * 67.3 + 22.0) % (h * 0.42)).abs();
        let tw = 0.4 + 0.6 * (time * 3.2 + st as f32 * 1.7).sin().abs();
        draw_circle(
            pixmap,
            Vec2::new(sx, sy),
            1.4 + tw * 1.1,
            Color::rgba(245, 248, 255, (210.0 * tw) as u8),
            None,
        );
    }

    // Sol/lua/nuvens: com céu vivo (SkyWorld) são objetos físicos
    // em camadas destrutíveis; sem ele, o desenho histórico.
    if let Some(sky) = sky {
        draw_sky_world(
            pixmap, w, h, ground_y, cam, time, scene, sky, altitude, sun_light,
        );
    } else {
        let (sun_vis, _mv, _stv) = celestial_visibility(scene.daylight);
        let sun_x = w * 0.72 - cam.pos.x * 0.05;
        let sun_y = h * 0.28 + (1.0 - sun_vis) * h * 0.16;
        if sun_vis > 0.03 {
            draw_circle(
                pixmap,
                Vec2::new(sun_x, sun_y),
                78.0,
                Color::rgba(255, 240, 195, (210.0 * sun_vis) as u8),
                None,
            );
            draw_circle(
                pixmap,
                Vec2::new(sun_x, sun_y),
                58.0,
                Color::rgba(255, 250, 225, (255.0 * sun_vis) as u8),
                None,
            );
        }
        let cloud_drift = time * 12.0 - cam.pos.x * 0.08;
        let clouds = [
            (w * 0.18, h * 0.22, 1.0_f32),
            (w * 0.52, h * 0.16, 0.85_f32),
            (w * 0.88, h * 0.34, 0.92_f32),
        ];
        for (cx, cy, sc) in clouds {
            let x = (cx + cloud_drift).rem_euclid(w + 260.0) - 130.0;
            let cc = Color::rgb(252, 240, 228);
            let cs = Color::rgb(198, 178, 206);
            draw_circle(pixmap, Vec2::new(x, cy + 8.0), 34.0 * sc, cs, None);
            draw_circle(
                pixmap,
                Vec2::new(x + 34.0 * sc, cy + 10.0),
                28.0 * sc,
                cs,
                None,
            );
            draw_circle(
                pixmap,
                Vec2::new(x - 32.0 * sc, cy + 10.0),
                26.0 * sc,
                cs,
                None,
            );
            draw_circle(pixmap, Vec2::new(x, cy), 34.0 * sc, cc, None);
            draw_circle(
                pixmap,
                Vec2::new(x + 34.0 * sc, cy + 4.0),
                28.0 * sc,
                cc,
                None,
            );
            draw_circle(
                pixmap,
                Vec2::new(x - 32.0 * sc, cy + 4.0),
                26.0 * sc,
                cc,
                None,
            );
        }
    }

    // Montanhas distantes em duas silhuetas com névoa (bug 7:
    // triângulo chapado com faixa dura no horizonte): camada longe
    // pálida e baixa, camada perto mais escura, picos arredondados
    // por pontos intermediários e véu de névoa no pé.
    for (parallax, peak_h, valley_h, col) in [
        (0.12f32, 150.0f32, 70.0f32, Color::rgba(96, 110, 150, 150)),
        (0.20, 185.0, 88.0, Color::rgba(62, 74, 112, 172)),
    ] {
        let mut pb = PathBuilder::new();
        let shift = (-(cam.pos.x * parallax) - cam.orbit * 130.0 * parallax) % 360.0;
        pb.move_to(-360.0, ground_y);
        let mut x = shift - 360.0;
        let mut peak = true;
        while x < w + 420.0 {
            let py = if peak {
                ground_y - peak_h
            } else {
                ground_y - valley_h
            };
            // Ombro arredondado antes do pico/vale (sem ponta dura).
            pb.line_to(x - 46.0, py + 26.0);
            pb.line_to(x, py);
            pb.line_to(x + 46.0, py + 26.0);
            x += 180.0;
            peak = !peak;
        }
        pb.line_to(w + 420.0, ground_y);
        pb.close();
        if let Some(path) = pb.finish() {
            pixmap.fill_path(
                &path,
                &to_paint(col),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    // Véu de névoa no horizonte fundindo montanha e cidade.
    for i in 0..5 {
        let a = (52.0 * (1.0 - i as f32 / 5.0)) as u8;
        fill_rect(
            pixmap,
            0.0,
            ground_y - 58.0 + i as f32 * 12.0,
            w,
            12.0,
            Color::rgba(190, 200, 220, a),
        );
    }

    // Urban city skyline decorativo (só sem mundo destrutível: com
    // DestructionWorld, prédios/postes/carros reais são desenhados
    // por draw_destruction_back, com integridade e desabamento).
    if !destructible {
        // Urban city skyline with tall skyscrapers, lit window grids, and battle damage
        let sky_shift = (-(cam.pos.x * 0.45) - cam.orbit * 58.0) % 240.0;
        let mut sx = sky_shift - 240.0;
        let mut idx = 0;
        let dmg_phase = ((time - 12.0) / 45.0).clamp(0.0, 1.0);
        while sx < w + 260.0 {
            let bh = 165.0 + ((idx * 53) % 165) as f32;
            let bw = 88.0 + ((idx * 23) % 44) as f32;
            let crack_drop = if idx % 3 == 0 {
                dmg_phase * 48.0
            } else {
                dmg_phase * 14.0
            };
            let top_y = ground_y - (bh - crack_drop).max(80.0);
            let bcol = if idx % 2 == 0 {
                Color::rgb(30, 38, 66)
            } else {
                Color::rgb(42, 48, 78)
            };
            let mut bpb = PathBuilder::new();
            bpb.push_rect(tiny_skia::Rect::from_xywh(sx, top_y, bw, ground_y - top_y).unwrap());
            if let Some(path) = bpb.finish() {
                pixmap.fill_path(
                    &path,
                    &to_paint(bcol),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            // Roof antenna
            if idx % 2 == 1 {
                draw_line(
                    pixmap,
                    Vec2::new(sx + bw * 0.5, top_y),
                    Vec2::new(sx + bw * 0.5, top_y - 26.0),
                    2.5,
                    Color::rgb(90, 100, 130),
                );
                draw_circle(
                    pixmap,
                    Vec2::new(sx + bw * 0.5, top_y - 28.0),
                    3.0,
                    Color::rgba(255, 65, 65, 220),
                    None,
                );
            }
            // Window grid
            let mut wy = top_y + 16.0;
            while wy < ground_y - 28.0 {
                let mut wx = sx + 12.0;
                while wx < sx + bw - 14.0 {
                    let lit = ((idx * 7 + (wx as usize) + (wy as usize)) % 5) < 3;
                    if lit {
                        let mut wpb = PathBuilder::new();
                        wpb.push_rect(tiny_skia::Rect::from_xywh(wx, wy, 9.0, 12.0).unwrap());
                        if let Some(wp) = wpb.finish() {
                            pixmap.fill_path(
                                &wp,
                                &to_paint(Color::rgba(255, 224, 140, 190)),
                                FillRule::Winding,
                                Transform::identity(),
                                None,
                            );
                        }
                    }
                    wx += 18.0;
                }
                wy += 22.0;
            }
            // Battle damage cracks & rising smoke on damaged buildings
            if dmg_phase > 0.15 && idx % 3 == 0 {
                draw_line(
                    pixmap,
                    Vec2::new(sx + bw * 0.25, top_y + 12.0),
                    Vec2::new(sx + bw * 0.55, top_y + 52.0),
                    3.0,
                    Color::rgb(12, 14, 22),
                );
                draw_line(
                    pixmap,
                    Vec2::new(sx + bw * 0.55, top_y + 52.0),
                    Vec2::new(sx + bw * 0.35, top_y + 88.0),
                    2.5,
                    Color::rgb(12, 14, 22),
                );
                let puff_y = top_y - 10.0 - ((time * 28.0 + idx as f32 * 19.0) % 42.0);
                draw_circle(
                    pixmap,
                    Vec2::new(sx + bw * 0.5, puff_y),
                    16.0 + dmg_phase * 10.0,
                    Color::rgba(55, 58, 68, (140.0 * dmg_phase) as u8),
                    None,
                );
            }
            sx += 155.0;
            idx += 1;
        }

        // Streetlamps & parked cars (crumple/tilt with battle damage)
        let street_shift = (-(cam.pos.x * 0.85) - cam.orbit * 96.0) % 420.0;
        let mut lx = street_shift - 420.0;
        let mut cidx = 0;
        while lx < w + 420.0 {
            // Streetlamp
            draw_line(
                pixmap,
                Vec2::new(lx, ground_y),
                Vec2::new(lx, ground_y - 120.0),
                4.0,
                Color::rgb(35, 38, 52),
            );
            draw_circle(
                pixmap,
                Vec2::new(lx + 6.0, ground_y - 122.0),
                7.0,
                Color::rgba(255, 240, 180, 235),
                None,
            );
            draw_circle(
                pixmap,
                Vec2::new(lx + 6.0, ground_y - 122.0),
                22.0,
                Color::rgba(255, 230, 140, 45),
                None,
            );

            // Parked car
            let cx = lx + 120.0;
            let car_col = match cidx % 3 {
                0 => Color::rgb(185, 42, 42),
                1 => Color::rgb(42, 105, 185),
                _ => Color::rgb(210, 175, 45),
            };
            let dent = if cidx % 2 == 0 { dmg_phase * 9.0 } else { 0.0 };
            let cy = ground_y - 30.0 + dent;
            let mut cpb = PathBuilder::new();
            cpb.push_rect(tiny_skia::Rect::from_xywh(cx, cy, 96.0, 24.0 - dent * 0.4).unwrap());
            if let Some(cp) = cpb.finish() {
                pixmap.fill_path(
                    &cp,
                    &to_paint(car_col),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            let mut rpb = PathBuilder::new();
            rpb.push_rect(
                tiny_skia::Rect::from_xywh(
                    cx + 18.0,
                    cy - 16.0 + dent * 0.5,
                    52.0,
                    17.0 - dent * 0.3,
                )
                .unwrap(),
            );
            if let Some(rp) = rpb.finish() {
                pixmap.fill_path(
                    &rp,
                    &to_paint(Color::rgba(180, 220, 255, 210)),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            draw_circle(
                pixmap,
                Vec2::new(cx + 22.0, ground_y - 6.0),
                10.0,
                Color::rgb(22, 24, 30),
                None,
            );
            draw_circle(
                pixmap,
                Vec2::new(cx + 74.0, ground_y - 6.0),
                10.0,
                Color::rgb(22, 24, 30),
                None,
            );
            draw_circle(
                pixmap,
                Vec2::new(cx + 94.0, cy + 12.0),
                4.0,
                Color::rgba(255, 245, 175, 235),
                None,
            );
            if dent > 3.0 {
                let sy = cy - 18.0 - ((time * 24.0 + cidx as f32 * 13.0) % 28.0);
                draw_circle(
                    pixmap,
                    Vec2::new(cx + 76.0, sy),
                    11.0,
                    Color::rgba(70, 72, 82, 130),
                    None,
                );
            }
            lx += 360.0;
            cidx += 1;
        }
    } // fim do skyline decorativo

    // Ground plane (some quando a altitude afunda o chão para
    // fora do quadro — retângulo de altura negativa é inválido).
    if ground_y < h {
        let mut gpb = PathBuilder::new();
        if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, ground_y, w, h - ground_y) {
            gpb.push_rect(rect);
        }
        if let Some(path) = gpb.finish() {
            pixmap.fill_path(
                &path,
                &to_paint(scene.ground_color.unwrap_or(Color::rgb(68, 72, 92))),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    draw_line(
        pixmap,
        Vec2::new(0.0, ground_y),
        Vec2::new(w, ground_y),
        4.0,
        Color::rgb(28, 30, 42),
    );

    // Ground perspective speed markers (parallax 1.0)
    let marker_shift = -(cam.pos.x) % 140.0;
    let mut mx = marker_shift - 140.0;
    while mx < w + 140.0 {
        draw_line(
            pixmap,
            Vec2::new(mx, ground_y + 18.0),
            Vec2::new(mx - 48.0, h),
            3.0,
            Color::rgba(255, 255, 255, 28),
        );
        mx += 140.0;
    }
    // Rua de verdade por cima do chão chapado (V3/C5).
    draw_street_detail(pixmap, w, h, ground_y, cam, time);
}

/// Retângulo simples (x, y, largura, altura) — ignora tamanhos
/// inválidos em vez de panicar (chão fora do quadro etc.).
fn fill_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color) {
    if w <= 0.0 || h <= 0.0 || !x.is_finite() || !y.is_finite() {
        return;
    }
    if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, h) {
        pixmap.fill_rect(rect, &to_paint(color), Transform::identity(), None);
    }
}

/// Vários retângulos da MESMA cor num path só (item 14): granulação,
/// caixilhos e afins pagam um rasterizador em vez de um por forma.
/// Só usar com retângulos que não se sobrepõem (sobreposição com
/// alpha mudaria a mistura) e sem outra forma entre eles na ordem.
fn fill_rects(pixmap: &mut Pixmap, rects: &[(f32, f32, f32, f32)], color: Color) {
    if rects.is_empty() {
        return;
    }
    if rects.len() == 1 {
        let (x, y, w, h) = rects[0];
        fill_rect(pixmap, x, y, w, h, color);
        return;
    }
    let mut pb = PathBuilder::new();
    for &(x, y, w, h) in rects {
        if w > 0.0 && h > 0.0 {
            if let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, h) {
                pb.push_rect(rect);
            }
        }
    }
    if let Some(path) = pb.finish() {
        pixmap.fill_path(
            &path,
            &to_paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Vários segmentos da mesma largura/cor num stroke só (item 14):
/// pilastras, cruzetas e grades de sacada. Mesma regra do
/// `fill_rects`: segmentos sem sobreposição entre si.
fn stroke_lines(pixmap: &mut Pixmap, lines: &[(Vec2, Vec2)], width: f32, color: Color) {
    if lines.is_empty() {
        return;
    }
    let mut pb = PathBuilder::new();
    for &(a, b) in lines {
        pb.move_to(a.x, a.y);
        pb.line_to(b.x, b.y);
    }
    if let Some(path) = pb.finish() {
        pixmap.stroke_path(
            &path,
            &to_paint(color),
            &stroke_w(width),
            Transform::identity(),
            None,
        );
    }
}

/// Hash determinístico 0..1 para textura (asfalto, fachada):
/// mesma posição do mundo = mesma mancha, sem piscar entre frames.
fn tex_hash(a: i32, b: i32) -> f32 {
    let h = (a.wrapping_mul(374761393) ^ b.wrapping_mul(668265263)) as u32;
    ((h ^ (h >> 13)).wrapping_mul(1274126177) >> 8) as f32 / 16_777_216.0
}

/// Rua detalhada (V3/C5): calçada com juntas de placa e meio-fio,
/// asfalto com granulação, faixa central tracejada gasta, faixa de
/// pedestre, bueiro redondo, grelha de esgoto e poças refletindo o
/// céu com brilho tremulando. Tudo em coordenada do mundo
/// (parallax 1.0): anda junto com a câmera sem nadar.
fn draw_street_detail(pixmap: &mut Pixmap, w: f32, h: f32, ground_y: f32, cam: &Camera, time: f32) {
    if ground_y >= h - 8.0 {
        return;
    }
    let depth = h - ground_y;
    let walk_h = (depth * 0.20).clamp(14.0, 30.0);
    // Calçada: concreto claro com juntas verticais por placa.
    fill_rect(pixmap, 0.0, ground_y, w, walk_h, Color::rgb(112, 116, 130));
    fill_rect(
        pixmap,
        0.0,
        ground_y,
        w,
        3.0,
        Color::rgba(210, 214, 228, 160),
    );
    let slab = 92.0;
    let first = ((cam.pos.x / slab).floor() as i32) - 1;
    for i in first..first + (w / slab) as i32 + 3 {
        let x = i as f32 * slab - cam.pos.x;
        draw_line(
            pixmap,
            Vec2::new(x, ground_y + 2.0),
            Vec2::new(x - 6.0, ground_y + walk_h),
            2.0,
            Color::rgba(52, 56, 70, 170),
        );
        // Mancha de sujeira determinística na placa.
        let stain = tex_hash(i, 77);
        if stain > 0.55 {
            draw_circle(
                pixmap,
                Vec2::new(x + slab * stain, ground_y + walk_h * 0.6),
                7.0 + stain * 9.0,
                Color::rgba(60, 62, 74, 70),
                None,
            );
        }
    }
    // Meio-fio pintado (amarelo gasto) + sombra da calçada.
    fill_rect(
        pixmap,
        0.0,
        ground_y + walk_h,
        w,
        5.0,
        Color::rgb(196, 158, 62),
    );
    fill_rect(
        pixmap,
        0.0,
        ground_y + walk_h + 5.0,
        w,
        4.0,
        Color::rgba(12, 13, 20, 120),
    );
    // Asfalto com profundidade (K3/K4): bandas de luz do fundo
    // para a frente e juntas convergindo para o ponto de fuga.
    let asph_y = ground_y + walk_h + 9.0;
    fill_rect(pixmap, 0.0, asph_y, w, h - asph_y, Color::rgb(52, 55, 68));
    for band in 0..5 {
        let t = band as f32 / 5.0;
        let y = asph_y + (h - asph_y) * t * t;
        fill_rect(
            pixmap,
            0.0,
            y,
            w,
            3.0 + t * 7.0,
            Color::rgba(150, 162, 190, (10.0 + t * 26.0) as u8),
        );
    }
    let vanish_x = w * 0.5 - (cam.pos.x % 900.0) * 0.12 + cam.orbit * w * 0.16;
    for i in -6..=6 {
        let bx = w * 0.5 + i as f32 * w * 0.16;
        draw_line(
            pixmap,
            Vec2::new(vanish_x + i as f32 * 26.0, asph_y),
            Vec2::new(bx, h),
            1.6,
            Color::rgba(16, 18, 28, 74),
        );
    }
    let cell = 26.0;
    let cx0 = ((cam.pos.x / cell).floor() as i32) - 1;
    // Granulação agrupada por cor (item 14): uma forma por célula,
    // sem sobreposição entre células vizinhas.
    let (mut grains_light, mut grains_dark) = (Vec::new(), Vec::new());
    for gy in 0..((h - asph_y) / cell) as i32 + 1 {
        for gx in cx0..cx0 + (w / cell) as i32 + 3 {
            let t = tex_hash(gx, gy * 31 + 5);
            if t > 0.42 {
                let x = gx as f32 * cell - cam.pos.x + t * 18.0;
                let y = asph_y + gy as f32 * cell + tex_hash(gy, gx) * 16.0;
                if t > 0.8 {
                    grains_light.push((x, y, 3.0 + t * 5.0, 2.0));
                } else {
                    grains_dark.push((x, y, 3.0 + t * 5.0, 2.0));
                }
            }
        }
    }
    fill_rects(pixmap, &grains_dark, Color::rgba(24, 26, 36, 110));
    fill_rects(pixmap, &grains_light, Color::rgba(150, 156, 172, 90));
    // Faixa central tracejada gasta (perspectiva leve).
    let lane_y = asph_y + (h - asph_y) * 0.46;
    let dash = 120.0;
    let d0 = ((cam.pos.x / dash).floor() as i32) - 1;
    for i in d0..d0 + (w / dash) as i32 + 3 {
        let x = i as f32 * dash - cam.pos.x;
        let wear = 120.0 + tex_hash(i, 9) * 110.0;
        fill_poly(
            pixmap,
            &[
                Vec2::new(x, lane_y),
                Vec2::new(x + 62.0, lane_y),
                Vec2::new(x + 54.0, lane_y + 7.0),
                Vec2::new(x - 8.0, lane_y + 7.0),
            ],
            Color::rgba(238, 226, 170, wear as u8),
            None,
        );
    }
    // Faixa de pedestre a cada ~900px do mundo.
    let cross = 900.0;
    let c0 = ((cam.pos.x / cross).floor() as i32) - 1;
    for i in c0..c0 + (w / cross) as i32 + 3 {
        let bx = i as f32 * cross + 430.0 - cam.pos.x;
        for k in 0..5 {
            let x = bx + k as f32 * 30.0;
            fill_poly(
                pixmap,
                &[
                    Vec2::new(x, asph_y + 8.0),
                    Vec2::new(x + 18.0, asph_y + 8.0),
                    Vec2::new(x + 8.0, h - 6.0),
                    Vec2::new(x - 10.0, h - 6.0),
                ],
                Color::rgba(232, 236, 244, 150),
                None,
            );
        }
    }
    // Bueiro redondo + grelha junto ao meio-fio.
    let man = 640.0;
    let m0 = ((cam.pos.x / man).floor() as i32) - 1;
    for i in m0..m0 + (w / man) as i32 + 3 {
        let x = i as f32 * man + 210.0 - cam.pos.x;
        let y = asph_y + (h - asph_y) * 0.72;
        let mut pts = Vec::new();
        for k in 0..18 {
            let a = k as f32 / 18.0 * std::f32::consts::TAU;
            pts.push(Vec2::new(x + a.cos() * 30.0, y + a.sin() * 9.0));
        }
        fill_poly(
            pixmap,
            &pts,
            Color::rgb(38, 40, 50),
            Some((2.0, Color::rgb(96, 100, 114))),
        );
        draw_line(
            pixmap,
            Vec2::new(x - 20.0, y),
            Vec2::new(x + 20.0, y),
            2.0,
            Color::rgba(120, 126, 140, 160),
        );
        let gx = x + 190.0;
        fill_rect(pixmap, gx, asph_y + 3.0, 44.0, 9.0, Color::rgb(34, 36, 46));
        for k in 0..5 {
            fill_rect(
                pixmap,
                gx + 4.0 + k as f32 * 9.0,
                asph_y + 4.5,
                4.0,
                6.0,
                Color::rgb(96, 100, 114),
            );
        }
    }
    // Poças refletindo o céu: elipse azulada + brilho tremulando.
    let pud = 760.0;
    let p0 = ((cam.pos.x / pud).floor() as i32) - 1;
    for i in p0..p0 + (w / pud) as i32 + 3 {
        if tex_hash(i, 41) < 0.25 {
            continue;
        }
        let x = i as f32 * pud + 120.0 + tex_hash(i, 3) * 300.0 - cam.pos.x;
        let y = asph_y + (h - asph_y) * (0.30 + tex_hash(i, 8) * 0.45);
        let rx = 52.0 + tex_hash(i, 12) * 46.0;
        let mut pts = Vec::new();
        for k in 0..20 {
            let a = k as f32 / 20.0 * std::f32::consts::TAU;
            let wob = 1.0 + 0.16 * (a * 3.0 + i as f32).sin();
            pts.push(Vec2::new(
                x + a.cos() * rx * wob,
                y + a.sin() * rx * 0.20 * wob,
            ));
        }
        fill_poly(pixmap, &pts, Color::rgba(120, 168, 220, 105), None);
        let shimmer = 0.5 + 0.5 * (time * 2.6 + i as f32 * 2.1).sin();
        draw_line(
            pixmap,
            Vec2::new(x - rx * 0.55, y - 2.0),
            Vec2::new(x + rx * (0.1 + 0.4 * shimmer), y - 2.0),
            2.4,
            Color::rgba(235, 246, 255, (90.0 + 110.0 * shimmer) as u8),
        );
    }
}

/// Primeiro plano (C8): silhuetas escuras passando na frente da
/// câmera com parallax rápido (1,55) — postes com fios e folhas
/// no topo balançando. Oclusão parcial dramática sem tapar a ação:
/// elementos finos, alpha parcial e folhas só nas bordas de cima.
fn draw_foreground(pixmap: &mut Pixmap, w: f32, h: f32, ground_y: f32, cam: &Camera, time: f32) {
    // Primeiro plano é véu, não risco: poste/fio/folha translúcidos
    // para nunca riscar personagem/casa no foco da cena (bug 4).
    let dark = Color::rgba(10, 12, 22, 88);
    // Postes de primeiro plano + fios catenária entre eles.
    let spacing = 680.0;
    let off = cam.pos.x * 1.55 + cam.orbit * 210.0;
    let i0 = ((off / spacing).floor() as i32) - 1;
    let mut tops: Vec<Vec2> = Vec::new();
    for i in i0..i0 + (w / spacing) as i32 + 3 {
        let x = i as f32 * spacing + 240.0 - off;
        fill_rect(
            pixmap,
            x - 3.5,
            ground_y - 330.0,
            7.0,
            330.0 + (h - ground_y),
            dark,
        );
        fill_rect(pixmap, x - 34.0, ground_y - 322.0, 68.0, 7.0, dark);
        tops.push(Vec2::new(x - 30.0, ground_y - 318.0));
        tops.push(Vec2::new(x + 30.0, ground_y - 318.0));
    }
    for pair in tops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if (b.x - a.x).abs() < 80.0 {
            continue; // fio só entre postes vizinhos
        }
        let mut prev = a;
        for k in 1..=10 {
            let t = k as f32 / 10.0;
            let sag = (t * (1.0 - t) * 4.0) * 34.0;
            let pt = Vec2::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t + sag);
            draw_line(pixmap, prev, pt, 1.6, Color::rgba(10, 12, 22, 64));
            prev = pt;
        }
    }
    // Folhas no topo (galhos entrando pelo canto, balançando).
    for side in 0..2 {
        let base_x = if side == 0 { -30.0 } else { w + 30.0 };
        let dir = if side == 0 { 1.0 } else { -1.0 };
        for k in 0..14 {
            let t = tex_hash(k, side * 13 + 2);
            let sway = (time * 1.4 + k as f32 * 1.3).sin() * 5.0;
            let x = base_x + dir * (t * 150.0) + sway;
            let y = -22.0 + tex_hash(side, k * 7) * 54.0 + (time * 0.9 + k as f32).sin() * 3.0;
            draw_circle(
                pixmap,
                Vec2::new(x, y),
                11.0 + t * 14.0,
                Color::rgba(22, 44, 34, 68),
                None,
            );
        }
    }
}

fn fill_poly(pixmap: &mut Pixmap, pts: &[Vec2], color: Color, outline: Option<(f32, Color)>) {
    if pts.len() < 3 {
        return;
    }
    // Caminho rápido (item 14): polígono de 4 pontos que é um
    // retângulo alinhado aos eixos (fachada sem inclinação, vidro
    // de janela…) usa o fill_rect do tiny-skia, que tem conversor
    // de varredura próprio bem mais barato que o de path genérico.
    // Mesma geometria e mesmo paint com AA: pixel idêntico.
    if pts.len() == 4 {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for pt in pts {
            x0 = x0.min(pt.x);
            y0 = y0.min(pt.y);
            x1 = x1.max(pt.x);
            y1 = y1.max(pt.y);
        }
        let is_rect = pts
            .iter()
            .all(|pt| (pt.x == x0 || pt.x == x1) && (pt.y == y0 || pt.y == y1))
            && x1 > x0
            && y1 > y0;
        if is_rect {
            if let Some(rect) = tiny_skia::Rect::from_xywh(x0, y0, x1 - x0, y1 - y0) {
                pixmap.fill_rect(rect, &to_paint(color), Transform::identity(), None);
                if let Some((w, oc)) = outline {
                    let mut pb = PathBuilder::new();
                    pb.push_rect(rect);
                    if let Some(path) = pb.finish() {
                        pixmap.stroke_path(
                            &path,
                            &to_paint(oc),
                            &stroke_w(w),
                            Transform::identity(),
                            None,
                        );
                    }
                }
            }
            return;
        }
    }
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].x, pts[0].y);
    for pt in &pts[1..] {
        pb.line_to(pt.x, pt.y);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        pixmap.fill_path(
            &path,
            &to_paint(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if let Some((w, oc)) = outline {
            pixmap.stroke_path(
                &path,
                &to_paint(oc),
                &stroke_w(w),
                Transform::identity(),
                None,
            );
        }
    }
}

fn rot_around(pt: Vec2, center: Vec2, angle: f32) -> Vec2 {
    center + (pt - center).rotate(angle)
}

/// Prédios (por andar, com rachadura proporcional ao dano), crateras
/// e props da rua — atrás dos personagens.
fn draw_destruction_back(pixmap: &mut Pixmap, world: &DestructionWorld, offset: Vec2, time: f32) {
    let gy = world.ground_y + offset.y;
    let pw = pixmap.width() as f32;
    for b in &world.buildings {
        if !b.standing {
            continue;
        }
        // Culling (item 14): prédio totalmente fora do quadro (com
        // margem p/ inclinação, face lateral e fumaça) não desenha
        // nenhuma das ~200 formas do andar. Pixel idêntico: o
        // tiny-skia recortaria tudo de qualquer jeito.
        let bx = b.x + offset.x;
        let lean_px = (b.lean * b.height()).abs();
        if bx + b.width + 90.0 + lean_px < 0.0 || bx - 90.0 - lean_px > pw {
            continue;
        }
        let total_h = b.height();
        for (fi, floor) in b.floors.iter().enumerate() {
            let y_bot = gy - fi as f32 * b.floor_height;
            let y_top = y_bot - b.floor_height;
            // Cisalhamento da inclinação: topo desloca mais que a base.
            let shift_bot = b.lean * (fi as f32 * b.floor_height);
            let shift_top = b.lean * ((fi as f32 + 1.0) * b.floor_height);
            let x0 = b.x + offset.x;
            if floor.integrity <= 0.0 {
                // Andar destruído: só a laje quebrada e vergalhões.
                draw_line(
                    pixmap,
                    Vec2::new(x0 + shift_bot, y_bot),
                    Vec2::new(x0 + b.width + shift_bot, y_bot),
                    4.0,
                    Color::rgb(18, 20, 30),
                );
                for k in 0..4 {
                    let rx = x0 + shift_bot + b.width * (0.15 + 0.22 * k as f32);
                    draw_line(
                        pixmap,
                        Vec2::new(rx, y_bot),
                        Vec2::new(
                            rx + ((k * 37 + b.seed as usize) % 13) as f32 - 6.0,
                            y_bot - 13.0,
                        ),
                        2.0,
                        Color::rgb(90, 70, 60),
                    );
                }
                continue;
            }
            let dmg = 1.0 - floor.integrity;
            let col = b.color.darken(1.0 - dmg * 0.35);
            // Volume 2.5D (K4): face lateral mais funda e, no
            // último andar, topo em perspectiva com platibanda.
            let depth = 27.0;
            if fi + 1 == b.floors.len() {
                fill_poly(
                    pixmap,
                    &[
                        Vec2::new(x0 + shift_top, y_top),
                        Vec2::new(x0 + depth * 0.72 + shift_top, y_top - 13.0),
                        Vec2::new(x0 + b.width + depth + shift_top, y_top - 13.0),
                        Vec2::new(x0 + b.width + shift_top, y_top),
                    ],
                    col.lighten(0.34),
                    Some((1.6, Color::rgb(14, 16, 26))),
                );
            }
            fill_poly(
                pixmap,
                &[
                    Vec2::new(x0 + b.width + shift_bot, y_bot),
                    Vec2::new(x0 + b.width + depth + shift_bot, y_bot - 13.0),
                    Vec2::new(x0 + b.width + depth + shift_top, y_top - 13.0),
                    Vec2::new(x0 + b.width + shift_top, y_top),
                ],
                col.darken(0.52),
                Some((1.4, Color::rgb(14, 16, 26))),
            );
            // Janelinhas da lateral (apagadas, só volume).
            if fi % 2 == 0 {
                let lx = x0 + b.width + shift_bot + 4.0;
                fill_poly(
                    pixmap,
                    &[
                        Vec2::new(lx, y_bot - 9.0),
                        Vec2::new(lx + 7.0, y_bot - 13.0),
                        Vec2::new(lx + 7.0, y_bot - 24.0),
                        Vec2::new(lx, y_bot - 20.0),
                    ],
                    Color::rgba(150, 175, 210, 90),
                    None,
                );
            }
            fill_poly(
                pixmap,
                &[
                    Vec2::new(x0 + shift_bot, y_bot),
                    Vec2::new(x0 + b.width + shift_bot, y_bot),
                    Vec2::new(x0 + b.width + shift_top, y_top),
                    Vec2::new(x0 + shift_top, y_top),
                ],
                col,
                Some((1.6, Color::rgb(14, 16, 26))),
            );
            // Textura da fachada: laje clara entre andares,
            // pilastras verticais e granulação determinística.
            draw_line(
                pixmap,
                Vec2::new(x0 + shift_bot, y_bot - 1.5),
                Vec2::new(x0 + b.width + shift_bot, y_bot - 1.5),
                3.0,
                col.lighten(0.30).with_alpha(200),
            );
            // Pilastras e granulação agrupadas por cor (item 14):
            // formas sem sobreposição entre si, um rasterizador só.
            let mut pilasters: [(Vec2, Vec2); 8] = [(Vec2::ZERO, Vec2::ZERO); 8];
            let mut n_pil = 0usize;
            let mut px = 26.0f32;
            while px < b.width - 8.0 && n_pil < pilasters.len() {
                pilasters[n_pil] = (
                    Vec2::new(x0 + px + shift_bot, y_bot - 2.0),
                    Vec2::new(x0 + px + shift_top, y_top + 2.0),
                );
                n_pil += 1;
                px += 36.0;
            }
            stroke_lines(
                pixmap,
                &pilasters[..n_pil],
                2.2,
                col.darken(0.72).with_alpha(150),
            );
            let (mut grain_light, mut grain_dark) =
                ([(0.0, 0.0, 0.0, 0.0); 10], [(0.0, 0.0, 0.0, 0.0); 10]);
            let (mut n_light, mut n_dark) = (0usize, 0usize);
            for k in 0..10 {
                let t = tex_hash(b.seed as i32 * 131 + fi as i32 * 17, k * 7 + 3);
                let gx = x0 + shift_bot + 6.0 + t * (b.width - 12.0);
                let gy2 = y_top
                    + 4.0
                    + tex_hash(k, fi as i32 * 29 + b.seed as i32) * (b.floor_height - 8.0);
                if t > 0.5 {
                    grain_light[n_light] = (gx, gy2, 4.0, 2.0);
                    n_light += 1;
                } else {
                    grain_dark[n_dark] = (gx, gy2, 4.0, 2.0);
                    n_dark += 1;
                }
            }
            fill_rects(
                pixmap,
                &grain_dark[..n_dark],
                col.darken(0.66).with_alpha(130),
            );
            fill_rects(
                pixmap,
                &grain_light[..n_light],
                col.lighten(0.22).with_alpha(110),
            );
            // Térreo comercial: vitrine, toldo listrado, letreiro
            // luminoso e porta (só com o andar de pé).
            if fi == 0 && floor.integrity > 0.3 {
                let shop_x = x0 + shift_bot + 8.0;
                let shop_w = (b.width - 16.0).max(30.0);
                // Letreiro com barras de neon (cor por prédio).
                let neon = match b.seed % 4 {
                    0 => Color::rgb(255, 92, 140),
                    1 => Color::rgb(80, 220, 255),
                    2 => Color::rgb(255, 196, 64),
                    _ => Color::rgb(120, 255, 170),
                };
                let flicker = if (time * 7.0 + b.seed as f32 * 3.1).sin() > -0.92 {
                    235
                } else {
                    90
                };
                fill_rect(
                    pixmap,
                    shop_x,
                    y_top + 2.0,
                    shop_w,
                    9.0,
                    Color::rgb(18, 20, 32),
                );
                let mut bars = [(0.0, 0.0, 0.0, 0.0); 24];
                let mut n_bars = 0usize;
                let mut nx = shop_x + 5.0;
                let mut ni = 0usize;
                while nx < shop_x + shop_w - 8.0 && n_bars < bars.len() {
                    let bw2 = 5.0 + tex_hash(b.seed as i32, ni as i32 * 11) * 9.0;
                    bars[n_bars] = (nx, y_top + 4.5, bw2, 4.0);
                    n_bars += 1;
                    nx += bw2 + 5.0;
                    ni += 1;
                }
                fill_rects(pixmap, &bars[..n_bars], neon.with_alpha(flicker));
                // Toldo listrado inclinado.
                let mut tx = shop_x;
                let mut ti = 0usize;
                while tx < shop_x + shop_w {
                    let tw = 11.0f32.min(shop_x + shop_w - tx);
                    fill_poly(
                        pixmap,
                        &[
                            Vec2::new(tx, y_top + 13.0),
                            Vec2::new(tx + tw, y_top + 13.0),
                            Vec2::new(tx + tw + 3.0, y_top + 20.0),
                            Vec2::new(tx + 3.0, y_top + 20.0),
                        ],
                        if ti.is_multiple_of(2) {
                            neon.darken(0.72)
                        } else {
                            Color::rgb(232, 228, 220)
                        },
                        None,
                    );
                    tx += tw;
                    ti += 1;
                }
                // Vitrine acesa com reflexo + porta.
                fill_rect(
                    pixmap,
                    shop_x + 3.0,
                    y_top + 21.0,
                    shop_w * 0.62,
                    y_bot - y_top - 23.0,
                    Color::rgba(255, 214, 150, (200.0 * floor.integrity) as u8),
                );
                draw_line(
                    pixmap,
                    Vec2::new(shop_x + 10.0, y_bot - 3.0),
                    Vec2::new(shop_x + shop_w * 0.34, y_top + 22.0),
                    3.0,
                    Color::rgba(255, 248, 230, 130),
                );
                fill_rect(
                    pixmap,
                    shop_x + shop_w * 0.72,
                    y_top + 21.0,
                    shop_w * 0.20,
                    y_bot - y_top - 21.0,
                    Color::rgb(30, 34, 48),
                );
                draw_circle(
                    pixmap,
                    Vec2::new(shop_x + shop_w * 0.88, (y_top + y_bot) * 0.5 + 6.0),
                    1.8,
                    Color::rgb(220, 200, 140),
                    None,
                );
            }
            // Janelas com caixilho, cruzeta, cortina, ar-condicionado
            // e sacada em alguns andares; quebradas no danificado.
            // Agrupadas por fase/cor (item 14): janelas vizinhas não
            // se sobrepõem (passo 18, caixilho 12), então desenhar
            // todos os caixilhos, depois os vidros etc. mantém a
            // ordem dentro de cada janela e paga um rasterizador
            // por fase em vez de um por forma.
            if !(fi == 0 && floor.integrity > 0.3) {
                let (mut frames, mut glass_lit, mut glass_dark, mut glass_broken) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                let (mut cross_v, mut cross_h, mut curtains, mut reflexes) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                let (mut shards_a, mut shards_b, mut ac_boxes, mut ac_lines) =
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new());
                let mut wx = 10.0f32;
                let mut col_i = 0usize;
                while wx < b.width - 14.0 {
                    let lit_hash = (b.seed as usize * 31 + fi * 17 + col_i * 7) % 5;
                    let broken = dmg > 0.25 && (fi + col_i + b.seed as usize).is_multiple_of(3);
                    let sx = x0 + wx + shift_bot + (shift_top - shift_bot) * 0.5;
                    frames.push((sx - 1.5, y_bot - 21.5, 12.0, 15.0));
                    if broken {
                        glass_broken.push((sx, y_bot - 20.0, 9.0, 12.0));
                        shards_a.push((
                            Vec2::new(sx, y_bot - 20.0),
                            Vec2::new(sx + 5.0, y_bot - 13.0),
                        ));
                        shards_b.push((
                            Vec2::new(sx + 9.0, y_bot - 20.0),
                            Vec2::new(sx + 4.0, y_bot - 12.0),
                        ));
                    } else {
                        if lit_hash < 3 {
                            glass_lit.push((sx, y_bot - 20.0, 9.0, 12.0));
                        } else {
                            glass_dark.push((sx, y_bot - 20.0, 9.0, 12.0));
                            reflexes.push((
                                Vec2::new(sx + 1.5, y_bot - 9.0),
                                Vec2::new(sx + 7.5, y_bot - 19.0),
                            ));
                        }
                        cross_v.push((
                            Vec2::new(sx + 4.5, y_bot - 20.0),
                            Vec2::new(sx + 4.5, y_bot - 8.0),
                        ));
                        cross_h.push((
                            Vec2::new(sx, y_bot - 14.0),
                            Vec2::new(sx + 9.0, y_bot - 14.0),
                        ));
                        if lit_hash == 1 {
                            curtains.push((sx, y_bot - 20.0, 4.5, 12.0));
                        }
                        if (b.seed as usize + fi + col_i).is_multiple_of(3) {
                            ac_boxes.push((sx - 1.0, y_bot - 7.0, 11.0, 5.0));
                            ac_lines.push((
                                Vec2::new(sx + 1.0, y_bot - 4.5),
                                Vec2::new(sx + 8.0, y_bot - 4.5),
                            ));
                        }
                    }
                    wx += 18.0;
                    col_i += 1;
                }
                fill_rects(pixmap, &frames, col.lighten(0.38).with_alpha(220));
                fill_rects(
                    pixmap,
                    &glass_lit,
                    Color::rgba(255, 224, 140, (190.0 * floor.integrity.max(0.25)) as u8),
                );
                fill_rects(pixmap, &glass_dark, Color::rgba(120, 150, 190, 120));
                fill_rects(pixmap, &glass_broken, Color::rgba(10, 12, 20, 235));
                stroke_lines(pixmap, &cross_v, 1.2, Color::rgba(30, 34, 48, 170));
                stroke_lines(pixmap, &cross_h, 1.2, Color::rgba(30, 34, 48, 170));
                fill_rects(pixmap, &curtains, Color::rgba(238, 232, 224, 205));
                stroke_lines(pixmap, &reflexes, 1.6, Color::rgba(220, 236, 255, 110));
                stroke_lines(pixmap, &shards_a, 1.4, Color::rgba(200, 220, 240, 170));
                stroke_lines(pixmap, &shards_b, 1.4, Color::rgba(200, 220, 240, 140));
                fill_rects(pixmap, &ac_boxes, Color::rgb(168, 174, 186));
                stroke_lines(pixmap, &ac_lines, 1.1, Color::rgba(70, 76, 90, 200));
            }
            // Sacada corrida em andares alternados (grade + laje).
            if fi > 0 && fi % 2 == 1 && floor.integrity > 0.45 {
                let bx0 = x0 + shift_bot + 6.0;
                let bx1 = x0 + shift_bot + b.width - 6.0;
                fill_rect(pixmap, bx0, y_bot - 6.5, bx1 - bx0, 3.0, col.darken(0.6));
                let mut rails = [(Vec2::ZERO, Vec2::ZERO); 32];
                let mut n_rails = 0usize;
                let mut rx = bx0 + 3.0;
                while rx < bx1 - 2.0 && n_rails < rails.len() {
                    rails[n_rails] = (Vec2::new(rx, y_bot - 6.5), Vec2::new(rx, y_bot - 13.0));
                    n_rails += 1;
                    rx += 7.0;
                }
                stroke_lines(pixmap, &rails[..n_rails], 1.3, Color::rgba(20, 22, 32, 200));
                draw_line(
                    pixmap,
                    Vec2::new(bx0, y_bot - 13.0),
                    Vec2::new(bx1, y_bot - 13.0),
                    1.8,
                    Color::rgba(20, 22, 32, 220),
                );
            }
            // Rachaduras proporcionais ao dano do andar.
            if dmg > 0.12 {
                let cracks = 1 + (dmg * 3.0) as usize;
                for k in 0..cracks {
                    let seed = (b.seed as usize * 13 + fi * 29 + k * 41) as f32;
                    let cx = x0 + shift_bot + b.width * (0.2 + (seed % 60.0) / 100.0);
                    draw_line(
                        pixmap,
                        Vec2::new(cx, y_top + 3.0),
                        Vec2::new(cx + (seed % 17.0) - 8.0, y_top + b.floor_height * 0.55),
                        2.4,
                        Color::rgb(10, 11, 18),
                    );
                    draw_line(
                        pixmap,
                        Vec2::new(cx + (seed % 17.0) - 8.0, y_top + b.floor_height * 0.55),
                        Vec2::new(cx + (seed % 23.0) - 14.0, y_bot - 3.0),
                        1.8,
                        Color::rgb(10, 11, 18),
                    );
                }
            }
            let _ = total_h;
        }
        // Antena só se o topo sobreviveu; fumaça se está bem danificado.
        let top_ok = b.floors.last().map(|f| f.integrity > 0.4).unwrap_or(false);
        let top_y = gy - total_h;
        let top_shift = b.lean * total_h;
        if top_ok {
            // Platibanda + caixa d'água ou bloco de ar no telhado.
            let rx0 = b.x + offset.x + top_shift;
            fill_poly(
                pixmap,
                &[
                    Vec2::new(rx0 - 2.0, top_y),
                    Vec2::new(rx0 + b.width + 15.0, top_y - 9.0),
                    Vec2::new(rx0 + b.width + 15.0, top_y - 13.0),
                    Vec2::new(rx0 - 2.0, top_y - 4.0),
                ],
                b.color.darken(0.62),
                Some((1.3, Color::rgb(14, 16, 26))),
            );
            if b.seed % 3 == 0 {
                // Caixa d'água cilíndrica sobre cavalete.
                let tx = rx0 + b.width * 0.68;
                draw_line(
                    pixmap,
                    Vec2::new(tx - 9.0, top_y - 6.0),
                    Vec2::new(tx - 7.0, top_y - 18.0),
                    2.4,
                    Color::rgb(52, 56, 68),
                );
                draw_line(
                    pixmap,
                    Vec2::new(tx + 9.0, top_y - 6.0),
                    Vec2::new(tx + 7.0, top_y - 18.0),
                    2.4,
                    Color::rgb(52, 56, 68),
                );
                fill_rect(
                    pixmap,
                    tx - 13.0,
                    top_y - 36.0,
                    26.0,
                    19.0,
                    Color::rgb(96, 118, 140),
                );
                fill_poly(
                    pixmap,
                    &[
                        Vec2::new(tx - 14.0, top_y - 36.0),
                        Vec2::new(tx + 14.0, top_y - 36.0),
                        Vec2::new(tx, top_y - 44.0),
                    ],
                    Color::rgb(70, 88, 108),
                    None,
                );
            } else if b.seed % 3 == 1 {
                fill_rect(
                    pixmap,
                    rx0 + b.width * 0.58,
                    top_y - 20.0,
                    30.0,
                    15.0,
                    Color::rgb(140, 148, 162),
                );
                draw_circle(
                    pixmap,
                    Vec2::new(rx0 + b.width * 0.58 + 15.0, top_y - 12.5),
                    5.5,
                    Color::rgb(88, 94, 108),
                    Some((1.4, Color::rgb(52, 56, 68))),
                );
            }
        }
        if top_ok && b.seed % 2 == 1 {
            let ax = b.x + offset.x + b.width * 0.5 + top_shift;
            draw_line(
                pixmap,
                Vec2::new(ax, top_y),
                Vec2::new(ax + top_shift * 0.2, top_y - 26.0),
                2.5,
                Color::rgb(90, 100, 130),
            );
            let blink = if (time * 1.6 + b.seed as f32).sin() > 0.2 {
                230
            } else {
                60
            };
            draw_circle(
                pixmap,
                Vec2::new(ax + top_shift * 0.2, top_y - 28.0),
                3.0,
                Color::rgba(255, 65, 65, blink),
                None,
            );
        }
        if b.integrity() < 0.6 {
            for k in 0..3 {
                let puff_y =
                    top_y - 12.0 - ((time * 26.0 + b.seed as f32 * 19.0 + k as f32 * 17.0) % 52.0);
                let puff_x = b.x + offset.x + b.width * 0.5 + top_shift + (k as f32 - 1.0) * 13.0;
                draw_circle(
                    pixmap,
                    Vec2::new(puff_x, puff_y),
                    13.0 + k as f32 * 5.0,
                    Color::rgba(52, 54, 64, 105),
                    None,
                );
            }
        }
    }
    // Crateras: quebrar o chão mostra TERRA e PEDRA em estratos
    // (escavação), com pedaços de asfalto quebrado na borda —
    // nunca um buraco preto chapado sobre a rua.
    for c in &world.craters {
        let cx = c.x + offset.x;
        if cx + c.radius * 1.4 < 0.0 || cx - c.radius * 1.4 > pw {
            continue;
        }
        let mut pts = Vec::new();
        for i in 0..20 {
            let a = i as f32 / 20.0 * std::f32::consts::TAU;
            pts.push(Vec2::new(
                cx + a.cos() * c.radius,
                gy + 7.0 + a.sin() * (5.0 + c.depth * 0.55),
            ));
        }
        fill_poly(
            pixmap,
            &pts,
            Color::rgb(96, 72, 48),
            Some((2.5, Color::rgb(52, 38, 26))),
        );
        let mut inner = Vec::new();
        for i in 0..16 {
            let a = i as f32 / 16.0 * std::f32::consts::TAU;
            inner.push(Vec2::new(
                cx + a.cos() * c.radius * 0.55,
                gy + 8.0 + a.sin() * (3.0 + c.depth * 0.4),
            ));
        }
        fill_poly(pixmap, &inner, Color::rgb(64, 48, 34), None);
        // Estratos de terra/pedra e cascalho no fundo da cratera.
        for k in 0..7 {
            let fx = (k as f32 / 6.0 - 0.5) * 1.5;
            draw_circle(
                pixmap,
                Vec2::new(cx + fx * c.radius * 0.55, gy + 8.0 + (k % 3) as f32 * 2.5),
                3.0 + (k % 4) as f32 * 1.6,
                if k % 2 == 0 {
                    Color::rgb(122, 116, 110)
                } else {
                    Color::rgb(140, 108, 72)
                },
                None,
            );
        }
        // Pedaços de asfalto quebrado jogados na borda.
        for k in 0..8 {
            let a = k as f32 * 0.79 + c.x * 0.013;
            let bx = cx + a.cos() * c.radius * 1.12;
            let by = gy + 7.0 + a.sin() * (6.0 + c.depth * 0.4);
            fill_poly(
                pixmap,
                &[
                    Vec2::new(bx - 7.0, by + 3.0),
                    Vec2::new(bx - 2.0, by - 4.0),
                    Vec2::new(bx + 8.0, by - 2.0),
                    Vec2::new(bx + 5.0, by + 4.0),
                ],
                Color::rgb(44, 46, 58),
                None,
            );
        }
        for k in 0..6 {
            let a = k as f32 * 1.05 + c.x * 0.01;
            draw_line(
                pixmap,
                Vec2::new(cx + a.cos() * c.radius * 0.8, gy + 7.0 + a.sin() * 6.0),
                Vec2::new(cx + a.cos() * c.radius * 1.35, gy + 7.0 + a.sin() * 10.0),
                2.0,
                Color::rgb(22, 22, 30),
            );
        }
    }
    // Props da rua.
    for p in &world.props {
        let px = p.x + offset.x;
        if px < -140.0 || px > pw + 140.0 {
            continue;
        }
        let base = Vec2::new(p.x + offset.x, gy);
        match p.kind {
            PropKind::Lamp => {
                let top = base + Vec2::new(p.tilt.sin() * 122.0, -p.tilt.cos() * 122.0);
                draw_line(pixmap, base, top, 4.5, p.color);
                let arm_dir = if p.tilt < -0.2 { -1.0 } else { 1.0 };
                let lamp_pos = top + Vec2::new(arm_dir * 12.0, 3.0);
                draw_line(pixmap, top, lamp_pos, 3.5, p.color);
                if p.integrity > 0.25 {
                    draw_circle(pixmap, lamp_pos, 20.0, Color::rgba(255, 230, 140, 42), None);
                    draw_circle(pixmap, lamp_pos, 6.5, Color::rgba(255, 240, 180, 235), None);
                } else {
                    draw_circle(
                        pixmap,
                        lamp_pos,
                        5.0,
                        Color::rgb(60, 60, 70),
                        Some((1.5, Color::rgb(20, 20, 28))),
                    );
                }
            }
            PropKind::Car => {
                let s = world.scale;
                let dent = (1.0 - p.integrity) * 11.0 * s;
                let center = Vec2::new(base.x, gy - 22.0 * s + dent * 0.4);
                let body = [
                    Vec2::new(base.x - 48.0 * s, gy - 8.0 * s),
                    Vec2::new(base.x + 48.0 * s, gy - 8.0 * s),
                    Vec2::new(base.x + 44.0 * s, gy - 32.0 * s + dent),
                    Vec2::new(base.x - 44.0 * s, gy - 32.0 * s + dent * 0.5),
                ];
                let body: Vec<Vec2> = body
                    .iter()
                    .map(|pt| rot_around(*pt, center, p.tilt))
                    .collect();
                fill_poly(
                    pixmap,
                    &body,
                    p.color.darken(1.0 - (1.0 - p.integrity) * 0.3),
                    Some((2.2, Color::rgb(16, 18, 26))),
                );
                let cabin = [
                    Vec2::new(base.x - 28.0 * s, gy - 32.0 * s + dent * 0.6),
                    Vec2::new(base.x + 24.0 * s, gy - 32.0 * s + dent),
                    Vec2::new(base.x + 16.0 * s, gy - 48.0 * s + dent * 1.3),
                    Vec2::new(base.x - 18.0 * s, gy - 48.0 * s + dent * 0.9),
                ];
                let cabin: Vec<Vec2> = cabin
                    .iter()
                    .map(|pt| rot_around(*pt, center, p.tilt))
                    .collect();
                let glass = if p.integrity < 0.45 {
                    Color::rgba(40, 48, 66, 235)
                } else {
                    Color::rgba(180, 220, 255, 210)
                };
                fill_poly(pixmap, &cabin, glass, Some((2.0, Color::rgb(16, 18, 26))));
                for wx in [-26.0f32, 26.0] {
                    let wheel =
                        rot_around(Vec2::new(base.x + wx * s, gy - 7.0 * s), center, p.tilt);
                    draw_circle(pixmap, wheel, 10.0 * s, Color::rgb(22, 24, 30), None);
                    draw_circle(pixmap, wheel, 4.0 * s, Color::rgb(150, 155, 165), None);
                }
                if p.integrity < 0.55 {
                    let sy = gy - 56.0 * s - ((time * 24.0 + p.seed as f32 * 13.0) % 30.0);
                    draw_circle(
                        pixmap,
                        Vec2::new(base.x + 30.0 * s, sy),
                        11.0,
                        Color::rgba(70, 72, 82, 125),
                        None,
                    );
                }
            }
        }
    }
}

fn draw_debris_layer(pixmap: &mut Pixmap, world: &DestructionWorld, offset: Vec2, front: bool) {
    let (pw, ph) = (pixmap.width() as f32, pixmap.height() as f32);
    for d in &world.debris {
        // Assentado = camada de trás; voando = frente.
        if (!d.resting) != front {
            continue;
        }
        let c = d.pos + offset;
        let r = d.size.x.max(d.size.y);
        if c.x + r < 0.0 || c.x - r > pw || c.y + r < 0.0 || c.y - r > ph {
            continue;
        }
        let hw = d.size.x * 0.5;
        let hh = d.size.y * 0.5;
        let pts: Vec<Vec2> = [
            Vec2::new(-hw, -hh),
            Vec2::new(hw, -hh),
            Vec2::new(hw, hh),
            Vec2::new(-hw, hh),
        ]
        .iter()
        .map(|pt| c + pt.rotate(d.angle))
        .collect();
        fill_poly(
            pixmap,
            &pts,
            d.color,
            Some((1.6, Color::rgba(14, 16, 26, 220))),
        );
    }
}

fn draw_speed_lines(pixmap: &mut Pixmap, w: f32, h: f32, time: f32, intensity: f32) {
    let center = Vec2::new(w * 0.5, h * 0.5);
    let count = (26.0 * intensity) as usize;
    for i in 0..count {
        let angle =
            (i as f32 / count.max(1) as f32) * std::f32::consts::TAU + (time * 8.0).floor() * 0.37;
        let dir = Vec2::new(angle.cos(), angle.sin());
        let inner = center + dir * (w * 0.24 + ((i * 37) % 90) as f32);
        let outer = center + dir * (w * 0.72);
        draw_line(
            pixmap,
            inner,
            outer,
            2.5 + (i % 3) as f32,
            Color::rgba(255, 255, 255, (140.0 * intensity) as u8),
        );
    }
}

// ===== Salto visual V1/V2/V4 (cobrança do Jhonatan, 21/12 22h29) =====
// O desenho era vetor simples: um olho, membros = linhas grossas, sem
// expressão. Agora: rosto 3/4 com dois olhos e sobrancelha por ação,
// cabelo em camadas com mechas/brilho, membros afunilados com volume e
// cel-shading, rim light, roupa com dobra/lapela e pós-processo.

/// Expressão facial derivada da ação (sobrancelha/olhos/boca).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expression {
    Neutral,
    Determined,
    Happy,
    Hurt,
    Surprised,
}

fn expression_for(action: Action) -> Expression {
    match action {
        Action::Punch | Action::Kick | Action::PowerUp | Action::Run => Expression::Determined,
        Action::Wave | Action::Sit | Action::Build | Action::Drive => Expression::Happy,
        Action::HitReact | Action::KnockedOut => Expression::Hurt,
        Action::Dodge | Action::Jump => Expression::Surprised,
        _ => Expression::Neutral,
    }
}

/// Polígono de um membro afunilado: largo na origem (ombro/coxa),
/// estreito no fim (pulso/tornozelo) — volume, não linha grossa.
fn limb_polygon(a: Vec2, b: Vec2, w0: f32, w1: f32) -> [Vec2; 4] {
    let dir = (b - a).normalized();
    let perp = Vec2::new(-dir.y, dir.x);
    [
        a + perp * (w0 * 0.5),
        b + perp * (w1 * 0.5),
        b - perp * (w1 * 0.5),
        a - perp * (w0 * 0.5),
    ]
}

fn draw_ellipse(
    pixmap: &mut Pixmap,
    center: Vec2,
    rx: f32,
    ry: f32,
    fill: Color,
    outline: Option<(f32, Color)>,
) {
    if let Some(rect) = tiny_skia::Rect::from_xywh(center.x - rx, center.y - ry, rx * 2.0, ry * 2.0)
    {
        if let Some(path) = PathBuilder::from_oval(rect) {
            pixmap.fill_path(
                &path,
                &to_paint(fill),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            if let Some((w, oc)) = outline {
                pixmap.stroke_path(
                    &path,
                    &to_paint(oc),
                    &stroke_w(w),
                    Transform::identity(),
                    None,
                );
            }
        }
    }
}

/// Membro com volume: polígono afunilado + junta redonda + faixa de
/// sombra cel de um lado + rim light do lado da luz (cima/frente).
// Helper interno de desenho: parâmetros são as coordenadas/cores
// da primitiva; agrupar em struct não melhora a leitura aqui.
#[allow(clippy::too_many_arguments)]
fn draw_tapered_limb(
    pixmap: &mut Pixmap,
    a: Vec2,
    b: Vec2,
    w0: f32,
    w1: f32,
    fill: Color,
    outline_c: Color,
    rim: Color,
) {
    let pts = limb_polygon(a, b, w0, w1);
    fill_poly(pixmap, &pts, fill, Some((3.6, outline_c)));
    draw_circle(pixmap, a, w0 * 0.5, fill, None);
    draw_circle(pixmap, b, w1 * 0.5, fill, None);
    // Sombra cel: metade inferior do membro.
    let dir = (b - a).normalized();
    let perp = Vec2::new(-dir.y, dir.x);
    let shadow = [
        a + perp * (w0 * 0.06),
        b + perp * (w1 * 0.06),
        b - perp * (w1 * 0.46),
        a - perp * (w0 * 0.46),
    ];
    fill_poly(pixmap, &shadow, fill.darken(0.78), None);
    // Rim light na borda voltada para a luz.
    draw_line(pixmap, pts[0] - perp * 1.5, pts[1] - perp * 1.5, 2.6, rim);
}

/// Olho anime: branco vertical, íris com gradiente (topo escuro,
/// base clara), pupila, dois brilhos e pálpebra superior grossa.
// Helper interno de desenho: parâmetros são as coordenadas/cores
// da primitiva; agrupar em struct não melhora a leitura aqui.
#[allow(clippy::too_many_arguments)]
fn draw_eye(
    pixmap: &mut Pixmap,
    pos: Vec2,
    rx: f32,
    ry: f32,
    iris: Color,
    outline_c: Color,
    blink: f32,
    hurt: bool,
) {
    if hurt {
        // Olho apertado de dor: ><
        draw_line(
            pixmap,
            pos + Vec2::new(-rx, -ry * 0.55),
            pos + Vec2::new(rx * 0.4, 0.0),
            3.2,
            outline_c,
        );
        draw_line(
            pixmap,
            pos + Vec2::new(-rx, ry * 0.55),
            pos + Vec2::new(rx * 0.4, 0.0),
            3.2,
            outline_c,
        );
        return;
    }
    if blink > 0.6 {
        draw_line(
            pixmap,
            pos + Vec2::new(-rx, 0.0),
            pos + Vec2::new(rx, 1.5),
            3.2,
            outline_c,
        );
        return;
    }
    draw_ellipse(
        pixmap,
        pos,
        rx,
        ry,
        Color::rgb(252, 252, 255),
        Some((2.0, outline_c)),
    );
    draw_ellipse(
        pixmap,
        pos + Vec2::new(0.0, ry * 0.08),
        rx * 0.72,
        ry * 0.86,
        iris,
        None,
    );
    draw_ellipse(
        pixmap,
        pos + Vec2::new(0.0, ry * 0.42),
        rx * 0.58,
        ry * 0.46,
        iris.lighten(0.38),
        None,
    );
    draw_ellipse(
        pixmap,
        pos + Vec2::new(0.0, -ry * 0.30),
        rx * 0.66,
        ry * 0.42,
        iris.darken(0.55),
        None,
    );
    draw_ellipse(
        pixmap,
        pos,
        rx * 0.30,
        ry * 0.44,
        Color::rgb(12, 14, 22),
        None,
    );
    draw_circle(
        pixmap,
        pos + Vec2::new(rx * 0.30, -ry * 0.36),
        (rx * 0.26).max(1.2),
        Color::rgb(255, 255, 255),
        None,
    );
    draw_circle(
        pixmap,
        pos + Vec2::new(-rx * 0.28, ry * 0.40),
        (rx * 0.15).max(0.8),
        Color::rgba(255, 255, 255, 210),
        None,
    );
    // Pálpebra superior grossa (traço anime) + cílio no canto externo.
    draw_line(
        pixmap,
        pos + Vec2::new(-rx * 1.05, -ry * 0.62),
        pos + Vec2::new(rx * 1.05, -ry * 0.72),
        4.0,
        outline_c,
    );
}

/// Mão: punho fechado com nós dos dedos, ou aberta com dedos (Wave).
fn draw_hand(pixmap: &mut Pixmap, pos: Vec2, f: f32, skin: Color, outline_c: Color, open: bool) {
    if open {
        draw_circle(pixmap, pos, 9.5, skin, Some((3.2, outline_c)));
        for i in 0..4 {
            let dx = (i as f32 - 1.5) * 5.2;
            let base = pos + Vec2::new(dx, -7.0);
            let tip = pos
                + Vec2::new(
                    dx * 1.25 + f * 1.5,
                    -19.0 - (1.5 - (i as f32 - 1.5).abs()) * 2.5,
                );
            draw_line(pixmap, base, tip, 6.5, outline_c);
            draw_line(pixmap, base, tip, 4.2, skin);
        }
        draw_line(
            pixmap,
            pos + Vec2::new(f * 7.0, 2.0),
            pos + Vec2::new(f * 15.0, -5.0),
            6.5,
            outline_c,
        );
        draw_line(
            pixmap,
            pos + Vec2::new(f * 7.0, 2.0),
            pos + Vec2::new(f * 15.0, -5.0),
            4.2,
            skin,
        );
    } else {
        draw_circle(pixmap, pos, 11.0, skin, Some((3.4, outline_c)));
        draw_circle(
            pixmap,
            pos + Vec2::new(f * 3.0, -3.0),
            6.5,
            skin.lighten(0.10),
            None,
        );
        for i in 0..3 {
            let x = pos.x + f * (i as f32 * 5.0 - 4.0);
            draw_line(
                pixmap,
                Vec2::new(x, pos.y - 8.0),
                Vec2::new(x + f * 1.5, pos.y - 1.0),
                2.0,
                skin.darken(0.62),
            );
        }
        draw_line(
            pixmap,
            pos + Vec2::new(-f * 8.0, 4.0),
            pos + Vec2::new(f * 6.0, 6.5),
            2.2,
            skin.darken(0.62),
        );
    }
}

/// Bota com volume: cano, biqueira, salto, sola e brilho.
fn draw_boot(pixmap: &mut Pixmap, foot: Vec2, f: f32, boot_c: Color, outline_c: Color) {
    let pts = [
        foot + Vec2::new(-f * 9.0, -13.0),
        foot + Vec2::new(f * 7.0, -13.0),
        foot + Vec2::new(f * 10.0, -3.0),
        foot + Vec2::new(f * 24.0, 1.0),
        foot + Vec2::new(f * 25.0, 7.0),
        foot + Vec2::new(-f * 10.0, 7.0),
    ];
    fill_poly(pixmap, &pts, boot_c, Some((3.4, outline_c)));
    // Cano/faixa superior + brilho da biqueira.
    draw_line(
        pixmap,
        foot + Vec2::new(-f * 9.0, -9.0),
        foot + Vec2::new(f * 8.0, -9.0),
        4.5,
        boot_c.darken(0.68),
    );
    draw_line(
        pixmap,
        foot + Vec2::new(f * 9.0, -2.0),
        foot + Vec2::new(f * 21.0, 1.5),
        3.0,
        boot_c.lighten(0.35),
    );
    // Sola clara.
    draw_line(
        pixmap,
        foot + Vec2::new(-f * 10.0, 7.5),
        foot + Vec2::new(f * 25.0, 7.5),
        3.4,
        Color::rgb(228, 231, 238),
    );
}

/// Fator de vinheta: 1 no centro, ~0,62 nos cantos.
fn vignette_factor(x: f32, y: f32, w: f32, h: f32) -> f32 {
    let dx = (x / w - 0.5) * 2.0;
    let dy = (y / h - 0.5) * 2.0;
    let d = (dx * dx + dy * dy).sqrt() / std::f32::consts::SQRT_2;
    1.0 - 0.38 * (d * d * (3.0 - 2.0 * d)).clamp(0.0, 1.0)
}

/// Grão determinístico por pixel/quadro em [-7, +7].
fn film_grain(x: u32, y: u32, frame: u32) -> i32 {
    let mut h = x.wrapping_mul(374_761_393)
        ^ y.wrapping_mul(668_265_263)
        ^ frame.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h >> 24) % 15) as i32 - 7
}

/// Pós-processo V4 sobre o quadro inteiro: vinheta suave, grão de
/// filme leve e grading quente (sobe R, segura B) com saturação.
/// Tabela da vinheta por tamanho de quadro (item 14): o fator de
/// cada pixel é o MESMO em todo quadro (só depende de x/y/w/h),
/// então calcula uma vez e reusa — sem sqrt/divisão por pixel por
/// quadro. Valores bit a bit iguais aos da fórmula direta.
type VignetteCache = std::sync::Mutex<Option<((u32, u32, u32, u32), std::sync::Arc<Vec<f32>>)>>;

fn vignette_table(pw: u32, ph: u32, w: f32, h: f32) -> std::sync::Arc<Vec<f32>> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<VignetteCache> = OnceLock::new();
    let key = (pw, ph, w.to_bits(), h.to_bits());
    let mut cache = CACHE.get_or_init(|| Mutex::new(None)).lock().unwrap();
    if let Some((k, table)) = &*cache {
        if *k == key {
            return table.clone();
        }
    }
    let mut table = Vec::with_capacity((pw * ph) as usize);
    for y in 0..ph {
        let vf_row = vignette_factor(w * 0.5, y as f32, w, h);
        for x in 0..pw {
            table.push(vignette_factor(x as f32, y as f32, w, h).min(vf_row + 0.38));
        }
    }
    let table = std::sync::Arc::new(table);
    *cache = Some((key, table.clone()));
    table
}

/// Desfoque de profundidade: cópia reduzida (borrada de verdade
/// pelo reescalonamento bilinear) misturada por linha — longe do
/// plano de foco (chão dos personagens) mistura mais. Fundo e
/// primeiro plano desfocam; o miolo da cena fica nítido.
fn apply_depth_of_field(pixmap: &mut Pixmap, focus_y: f32, strength: f32) {
    let (pw, ph) = (pixmap.width(), pixmap.height());
    if pw < 64 || ph < 64 {
        return;
    }
    let strength = strength.clamp(0.0, 1.0);
    let (sw, sh) = (pw / 6, ph / 6);
    let Some(mut small) = Pixmap::new(sw, sh) else {
        return;
    };
    let paint = tiny_skia::PixmapPaint {
        quality: tiny_skia::FilterQuality::Bilinear,
        opacity: 1.0,
        ..tiny_skia::PixmapPaint::default()
    };
    small.draw_pixmap(
        0,
        0,
        pixmap.as_ref(),
        &paint,
        Transform::from_scale(sw as f32 / pw as f32, sh as f32 / ph as f32),
        None,
    );
    let Some(mut blurred) = Pixmap::new(pw, ph) else {
        return;
    };
    blurred.draw_pixmap(
        0,
        0,
        small.as_ref(),
        &paint,
        Transform::from_scale(pw as f32 / sw as f32, ph as f32 / sh as f32),
        None,
    );
    let focus = focus_y.clamp(ph as f32 * 0.35, ph as f32 * 0.95);
    let src = blurred.data();
    let stride = (pw * 4) as usize;
    for (y, row) in pixmap.data_mut().chunks_exact_mut(stride).enumerate() {
        // Distância normalizada do plano de foco: acima dele o
        // fundo desfoca rápido; abaixo, o primeiro plano também.
        let dy = y as f32 - focus;
        let dist = if dy < 0.0 {
            (-dy / (ph as f32 * 0.62)).clamp(0.0, 1.0)
        } else {
            (dy / (ph as f32 * 0.30)).clamp(0.0, 1.0)
        };
        // Zona nítida ao redor do foco (personagens inteiros).
        let t = ((dist - 0.34) / 0.66).clamp(0.0, 1.0);
        let mix = t * t * (3.0 - 2.0 * t) * 0.82 * strength;
        if mix < 0.01 {
            continue;
        }
        let brow = &src[y * stride..(y + 1) * stride];
        for (px, bp) in row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(brow.as_chunks::<4>().0.iter())
        {
            if px[3] == 0 {
                continue;
            }
            for c in 0..3 {
                px[c] = (px[c] as f32 + (bp[c] as f32 - px[c] as f32) * mix) as u8;
            }
        }
    }
}

fn apply_post_process(pixmap: &mut Pixmap, w: f32, h: f32, time: f32) {
    let (pw, ph) = (pixmap.width(), pixmap.height());
    let frame = (time * 24.0) as u32;
    let table = vignette_table(pw, ph, w, h);
    // Álgebra enxuta da mesma fórmula (item 14), por linha:
    // canal' = canal * (1,10 * ganho * vf) - lum * (0,10 * ganho * vf) + grão,
    // com ganhos 1,045/1,005/0,955. Diferença só de arredondamento
    // de float (≤1 nível), visualmente idêntico.
    let stride = (pw * 4) as usize;
    for (y, row) in pixmap.data_mut().chunks_exact_mut(stride).enumerate() {
        let vf_row = &table[y * pw as usize..(y + 1) * pw as usize];
        for (x, (px, &vf)) in row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(vf_row)
            .enumerate()
        {
            if px[3] == 0 {
                continue;
            }
            let g = film_grain(x as u32, y as u32, frame) as f32;
            let (r, gg, b) = (px[0] as f32, px[1] as f32, px[2] as f32);
            let lum = 0.299 * r + 0.587 * gg + 0.114 * b;
            px[0] = (r * (vf * 1.1495) - lum * (vf * 0.1045) + g).clamp(0.0, 255.0) as u8;
            px[1] = (gg * (vf * 1.1055) - lum * (vf * 0.1005) + g).clamp(0.0, 255.0) as u8;
            px[2] = (b * (vf * 1.0505) - lum * (vf * 0.0955) + g).clamp(0.0, 255.0) as u8;
        }
    }
}

/// Personagem no plano de profundidade dele (K3): escala real
/// (cabeça/membros juntos, via pixmap temporário escalado ao redor
/// dos pés), névoa e desfoque por distância no fundo. No plano
/// histórico (0,5) desenha direto, pixel igual ao de sempre.
fn draw_character_depth(
    pixmap: &mut Pixmap,
    ch: &CharacterState,
    offset: Vec2,
    time: f32,
    impact_bw: bool,
) {
    let scale = ch.depth_scale();
    if (scale - 1.0).abs() < 0.02 || impact_bw {
        draw_character(pixmap, ch, offset, time, impact_bw);
        return;
    }
    let (tw, th) = (512u32, 512u32);
    let Some(mut tmp) = Pixmap::new(tw, th) else {
        draw_character(pixmap, ch, offset, time, impact_bw);
        return;
    };
    let anchor = Vec2::new(256.0, 430.0);
    draw_character(&mut tmp, ch, anchor - ch.pos, time, false);
    let feet = ch.pos + offset;
    let fog = ch.depth_fog();
    let blit = |pixmap: &mut Pixmap, dx: f32, dy: f32, opacity: f32| {
        let tf = Transform::from_translate(
            feet.x + dx - anchor.x * scale,
            feet.y + dy - anchor.y * scale,
        )
        .pre_scale(scale, scale);
        let paint = tiny_skia::PixmapPaint {
            opacity,
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        };
        pixmap.draw_pixmap(0, 0, tmp.as_ref(), &paint, tf, None);
    };
    if fog > 0.04 {
        // Desfoque por distância: fantasmas deslocados de baixa
        // opacidade ao redor do corpo (sem custo de blur real).
        for (dx, dy) in [(-3.0, 0.0), (3.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
            blit(pixmap, dx, dy, 0.20);
        }
    }
    blit(pixmap, 0.0, 0.0, 1.0 - fog * 0.45);
    if fog > 0.04 {
        // Véu de névoa azulada sobre o plano do fundo.
        draw_ellipse(
            pixmap,
            feet + Vec2::new(0.0, -105.0 * scale),
            78.0 * scale,
            112.0 * scale,
            Color::rgba(176, 196, 222, (fog * 105.0) as u8),
            None,
        );
    }
}

fn draw_character(
    pixmap: &mut Pixmap,
    ch: &CharacterState,
    offset: Vec2,
    time: f32,
    impact_bw: bool,
) {
    let p = &ch.pose;
    let f = ch.facing;
    let outline_c = Color::rgb(16, 18, 26);
    let outline_w = match ch.config.style {
        VisualStyle::AnimeShonen => 4.2,
        VisualStyle::Cartoon2D => 5.6,
    };

    let skin = if impact_bw {
        Color::rgb(20, 20, 24)
    } else {
        ch.config.skin
    };
    let primary = if impact_bw {
        Color::rgb(15, 15, 18)
    } else {
        ch.config.outfit_primary
    };
    let secondary = if impact_bw {
        Color::rgb(30, 30, 34)
    } else {
        ch.config.outfit_secondary
    };
    let hair = if impact_bw {
        Color::rgb(10, 10, 14)
    } else {
        ch.config.hair
    };

    // Soft layered contact shadow on ground (penumbra + dark core)
    let shadow_x = ch.pos.x + offset.x;
    let shadow_y = ch.ground_y + offset.y + 4.0;
    let height_factor = (1.0 - (ch.ground_y - ch.pos.y) / 360.0).clamp(0.32, 1.0);
    // Sombra de contato elíptica em camadas (penumbra larga +
    // núcleo escuro sob os pés): luz direcional de verdade.
    for (rx, ry, a) in [(62.0, 13.0, 34.0), (46.0, 10.0, 58.0), (30.0, 7.0, 104.0)] {
        draw_ellipse(
            pixmap,
            Vec2::new(shadow_x + 7.0, shadow_y),
            rx * height_factor,
            ry * height_factor,
            Color::rgba(8, 10, 20, (a * height_factor) as u8),
            None,
        );
    }

    // Aura effect (Shonen PowerUp: layered flame spikes + energy arcs)
    if p.aura_intensity > 0.05 && !impact_bw {
        let base = ch.pos + offset + Vec2::new(0.0, -90.0);
        let a_col = ch
            .config
            .aura_color
            .with_alpha((ch.config.aura_color.a as f32 * p.aura_intensity * 0.55) as u8);
        let inner_col = a_col
            .lighten(0.45)
            .with_alpha((180.0 * p.aura_intensity) as u8);

        let mut pb = PathBuilder::new();
        let spikes = 16;
        for i in 0..=spikes {
            let u = i as f32 / spikes as f32;
            let angle = std::f32::consts::PI * (0.05 + 0.90 * u) + std::f32::consts::PI;
            let wave = (time * 22.0 + i as f32 * 1.9).sin() * 24.0;
            let r = if i % 2 == 0 {
                132.0 + wave
            } else {
                78.0 + wave * 0.5
            };
            let pt = base + Vec2::new(angle.cos() * r * 0.72, angle.sin() * r * 1.18);
            if i == 0 {
                pb.move_to(pt.x, pt.y);
            } else {
                pb.line_to(pt.x, pt.y);
            }
        }
        pb.line_to(base.x + 56.0, ch.pos.y + offset.y);
        pb.line_to(base.x - 56.0, ch.pos.y + offset.y);
        pb.close();
        if let Some(path) = pb.finish() {
            pixmap.fill_path(
                &path,
                &to_paint(a_col),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pixmap.stroke_path(
                &path,
                &to_paint(inner_col),
                &stroke_w(3.0),
                Transform::identity(),
                None,
            );
        }

        // Camada externa da aura: segunda chama maior e mais
        // transparente, defasada no tempo (profundidade).
        let mut opb = PathBuilder::new();
        for i in 0..=spikes {
            let u = i as f32 / spikes as f32;
            let angle = std::f32::consts::PI * (0.05 + 0.90 * u) + std::f32::consts::PI;
            let wave = (time * 17.0 + i as f32 * 2.6 + 1.3).sin() * 30.0;
            let r = if i % 2 == 0 {
                168.0 + wave
            } else {
                104.0 + wave * 0.5
            };
            let pt = base + Vec2::new(angle.cos() * r * 0.74, angle.sin() * r * 1.22);
            if i == 0 {
                opb.move_to(pt.x, pt.y);
            } else {
                opb.line_to(pt.x, pt.y);
            }
        }
        opb.line_to(base.x + 66.0, ch.pos.y + offset.y);
        opb.line_to(base.x - 66.0, ch.pos.y + offset.y);
        opb.close();
        if let Some(path) = opb.finish() {
            let outer = a_col.with_alpha((a_col.a as f32 * 0.38) as u8);
            pixmap.fill_path(
                &path,
                &to_paint(outer),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        // Núcleo branco-quente rente ao corpo.
        draw_circle(
            pixmap,
            base + Vec2::new(0.0, 18.0),
            54.0 * p.aura_intensity,
            Color::rgba(255, 252, 240, (52.0 * p.aura_intensity) as u8),
            None,
        );

        // Crackling energy arcs
        for k in 0..3 {
            let a0 = (time * 14.0 + k as f32 * 2.1).sin() * 48.0;
            let p1 = base + Vec2::new(a0 - 38.0, 42.0 - k as f32 * 26.0);
            let p2 = base + Vec2::new(a0 * 0.4 + 28.0, -8.0 - k as f32 * 30.0);
            let p3 = base + Vec2::new(a0 * 0.8 - 18.0, -56.0 - k as f32 * 22.0);
            draw_line(pixmap, p1, p2, 3.0, inner_col);
            draw_line(pixmap, p2, p3, 2.2, inner_col);
        }
    }

    // Capa como malha de pano (rodada 34): grade Verlet presa nos
    // ombros, cada quadrícula sombreada pela orientação dela — a
    // dobra é a grade ondulando, não linha desenhada por cima.
    // A largura da grade é a dos ombros; na projeção ela abre
    // para trás conforme desce, como capa de verdade no vento.
    if ch.config.has_cape && ch.cape_cloth.cols >= 2 && ch.cape_cloth.rows >= 2 {
        let cloth = &ch.cape_cloth;
        let proj = |col: usize, row: usize| -> Vec2 {
            let n = cloth.node(col, row) + offset;
            let center = cloth.node(cloth.cols / 2, row) + offset;
            // Abertura contida: a barra alarga pouco e cai atrás
            // do corpo; abertura grande lia como asa (rodada 35).
            let open = 1.0 + row as f32 * 0.16;
            Vec2::new(
                center.x + (n.x - center.x) * open - f * row as f32 * 1.4,
                n.y,
            )
        };
        for row in 0..cloth.rows - 1 {
            for col in 0..cloth.cols - 1 {
                let p00 = proj(col, row);
                let p10 = proj(col + 1, row);
                let p11 = proj(col + 1, row + 1);
                let p01 = proj(col, row + 1);
                // Luz pela inclinação da quadrícula: pano virado
                // para a luz clareia, dobra de costas escurece.
                let slope = ((p01.x - p00.x) * f).clamp(-14.0, 14.0) / 14.0;
                let shade = 0.86 + 0.30 * (0.5 + 0.5 * slope) - row as f32 * 0.012;
                let cape_c = secondary.lighten(0.20);
                let colr = if impact_bw {
                    secondary
                } else if shade >= 1.0 {
                    cape_c.lighten((shade - 1.0).min(0.35))
                } else {
                    cape_c.darken(shade.clamp(0.55, 1.0))
                };
                let mut pb = PathBuilder::new();
                pb.move_to(p00.x, p00.y);
                pb.line_to(p10.x, p10.y);
                pb.line_to(p11.x, p11.y);
                pb.line_to(p01.x, p01.y);
                pb.close();
                if let Some(path) = pb.finish() {
                    pixmap.fill_path(
                        &path,
                        &to_paint(colr),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
        if !impact_bw {
            // Contorno da barra e das laterais + costura da barra.
            let hem: Vec<Vec2> = (0..cloth.cols).map(|c| proj(c, cloth.rows - 1)).collect();
            for w in hem.windows(2) {
                draw_line(pixmap, w[0], w[1], outline_w * 0.8, outline_c);
                draw_line(
                    pixmap,
                    w[0] + Vec2::new(0.0, -4.0),
                    w[1] + Vec2::new(0.0, -4.0),
                    2.0,
                    secondary.lighten(0.25).with_alpha(170),
                );
            }
            for col in [0, cloth.cols - 1] {
                for row in 0..cloth.rows - 1 {
                    draw_line(
                        pixmap,
                        proj(col, row),
                        proj(col, row + 1),
                        outline_w * 0.8,
                        outline_c,
                    );
                }
            }
            // Fios da trama seguindo as colunas da grade.
            for col in 1..cloth.cols - 1 {
                for row in 0..cloth.rows - 1 {
                    draw_line(
                        pixmap,
                        proj(col, row),
                        proj(col, row + 1),
                        1.4,
                        secondary.darken(0.78).with_alpha(110),
                    );
                }
            }
        }
    }

    // Mecha de cabelo Verlet (atrás da cabeça, na frente da capa):
    // a corrente que antes era simulada e nunca desenhada.
    if ch.hair_chain.nodes.len() >= 2 {
        for (idx, w) in ch.hair_chain.nodes.windows(2).enumerate() {
            let width = (13.0 - idx as f32 * 2.4).max(3.5);
            draw_line(
                pixmap,
                w[0].pos + offset,
                w[1].pos + offset,
                width + 3.0,
                outline_c,
            );
            draw_line(pixmap, w[0].pos + offset, w[1].pos + offset, width, hair);
        }
    }

    let hip = p.hip + offset;
    let shoulder = p.shoulder + offset;
    let head = p.head + offset;

    let rim = Color::rgba(255, 236, 200, 190);
    let expr = expression_for(ch.action);

    // Membros de trás (mais escuros = profundidade), com volume.
    draw_tapered_limb(
        pixmap,
        hip,
        p.left_knee + offset,
        27.0,
        20.0,
        secondary.darken(0.80),
        outline_c,
        rim.with_alpha(90),
    );
    draw_tapered_limb(
        pixmap,
        p.left_knee + offset,
        p.left_foot + offset,
        20.0,
        14.0,
        secondary.darken(0.80),
        outline_c,
        rim.with_alpha(90),
    );
    draw_tapered_limb(
        pixmap,
        shoulder,
        p.left_elbow + offset,
        23.0,
        17.0,
        primary.darken(0.80),
        outline_c,
        rim.with_alpha(90),
    );
    draw_tapered_limb(
        pixmap,
        p.left_elbow + offset,
        p.left_hand + offset,
        16.0,
        12.0,
        skin.darken(0.84),
        outline_c,
        rim.with_alpha(90),
    );
    draw_hand(
        pixmap,
        p.left_hand + offset,
        f,
        skin.darken(0.84),
        outline_c,
        false,
    );

    // Pescoço com sombra do queixo.
    let neck_top = head + Vec2::new(-f * 2.0, 16.0);
    draw_tapered_limb(
        pixmap,
        shoulder + Vec2::new(0.0, 4.0),
        neck_top,
        17.0,
        14.0,
        skin.darken(0.92),
        outline_c,
        rim.with_alpha(0),
    );
    draw_line(
        pixmap,
        neck_top + Vec2::new(-f * 6.0, 2.0),
        neck_top + Vec2::new(f * 5.0, 5.0),
        5.0,
        skin.darken(0.70),
    );

    // Tronco com volume: ombros largos curvos, cintura marcada,
    // jaqueta aberta com camisa interna, lapelas, dobras e rim.
    let mut tpb = PathBuilder::new();
    tpb.move_to(shoulder.x - 30.0, shoulder.y - 4.0);
    tpb.cubic_to(
        shoulder.x - 32.0,
        shoulder.y + 22.0,
        hip.x - 21.0,
        hip.y - 26.0,
        hip.x - 19.0,
        hip.y + 10.0,
    );
    tpb.line_to(hip.x + 19.0, hip.y + 10.0);
    tpb.cubic_to(
        hip.x + 21.0,
        hip.y - 26.0,
        shoulder.x + 32.0,
        shoulder.y + 22.0,
        shoulder.x + 30.0,
        shoulder.y - 4.0,
    );
    tpb.cubic_to(
        shoulder.x + 14.0,
        shoulder.y - 13.0,
        shoulder.x - 14.0,
        shoulder.y - 13.0,
        shoulder.x - 30.0,
        shoulder.y - 4.0,
    );
    tpb.close();
    if let Some(path) = tpb.finish() {
        pixmap.fill_path(
            &path,
            &to_paint(primary),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        // Sombra cel do lado de trás.
        let mut spb = PathBuilder::new();
        spb.move_to(shoulder.x - f * 30.0, shoulder.y - 4.0);
        spb.line_to(shoulder.x - f * 9.0, shoulder.y - 8.0);
        spb.line_to(hip.x - f * 7.0, hip.y + 10.0);
        spb.line_to(hip.x - f * 19.0, hip.y + 10.0);
        spb.close();
        if let Some(sp) = spb.finish() {
            pixmap.fill_path(
                &sp,
                &to_paint(primary.darken(0.74)),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        pixmap.stroke_path(
            &path,
            &to_paint(outline_c),
            &stroke_w(outline_w),
            Transform::identity(),
            None,
        );
    }
    if !impact_bw {
        // Camisa interna em V + lapelas da jaqueta.
        let chest = shoulder + Vec2::new(f * 2.0, 34.0);
        fill_poly(
            pixmap,
            &[
                shoulder + Vec2::new(-13.0, -9.0),
                shoulder + Vec2::new(13.0, -9.0),
                chest,
            ],
            Color::rgb(238, 240, 246),
            Some((2.4, outline_c)),
        );
        fill_poly(
            pixmap,
            &[
                shoulder + Vec2::new(-13.0, -9.0),
                chest,
                shoulder + Vec2::new(-24.0, 16.0),
            ],
            primary.darken(0.86),
            Some((2.2, outline_c)),
        );
        fill_poly(
            pixmap,
            &[
                shoulder + Vec2::new(13.0, -9.0),
                shoulder + Vec2::new(24.0, 16.0),
                chest,
            ],
            primary.lighten(0.08),
            Some((2.2, outline_c)),
        );
        // Luz direcional no tronco: faixa quente do lado da luz,
        // trama do tecido (linhas diagonais finas) e camisa
        // molhada de suor quando o cansaço aperta.
        fill_poly(
            pixmap,
            &[
                shoulder + Vec2::new(f * 12.0, -8.0),
                shoulder + Vec2::new(f * 30.0, -2.0),
                hip + Vec2::new(f * 19.0, 8.0),
                hip + Vec2::new(f * 6.0, 8.0),
            ],
            primary.lighten(0.20).with_alpha(120),
            None,
        );
        for i in 0..6 {
            let x = -22.0 + i as f32 * 8.5;
            draw_line(
                pixmap,
                shoulder + Vec2::new(x, 6.0),
                hip + Vec2::new(x * 0.72, 2.0),
                1.3,
                primary.darken(0.82).with_alpha(90),
            );
        }
        if ch.sweat > 0.35 {
            draw_ellipse(
                pixmap,
                shoulder + Vec2::new(0.0, 30.0),
                17.0,
                24.0,
                primary.darken(0.62).with_alpha((150.0 * ch.sweat) as u8),
                None,
            );
        }
        // Dobras do tecido + linha do peitoral.
        for (dx, len) in [(-17.0f32, 34.0f32), (16.0, 28.0), (-6.0, 20.0)] {
            let a = shoulder + Vec2::new(dx, 20.0);
            draw_line(
                pixmap,
                a,
                a + Vec2::new(dx * -0.12, len),
                2.4,
                primary.darken(0.66),
            );
        }
        draw_line(
            pixmap,
            shoulder + Vec2::new(-20.0, 24.0),
            shoulder + Vec2::new(20.0, 24.0),
            2.2,
            primary.darken(0.72),
        );
        // Zíper da jaqueta com dentes + bolsos com aba
        // (rodada 33: roupa com detalhe de verdade).
        for k in 0..7 {
            let zy = 30.0 + k as f32 * 6.5;
            let zx = f * (2.0 - k as f32 * 0.22);
            draw_line(
                pixmap,
                shoulder + Vec2::new(zx - 2.6, zy),
                shoulder + Vec2::new(zx + 2.6, zy),
                1.8,
                Color::rgb(196, 202, 214),
            );
        }
        draw_circle(
            pixmap,
            shoulder + Vec2::new(f * 2.0, 27.0),
            3.0,
            Color::rgb(220, 226, 238),
            Some((1.4, outline_c)),
        );
        for side in [-1.0_f32, 1.0] {
            let px = hip.x + side * 13.0;
            let py = hip.y - 16.0;
            fill_poly(
                pixmap,
                &[
                    Vec2::new(px - 7.0, py),
                    Vec2::new(px + 7.0, py),
                    Vec2::new(px + 6.0, py + 11.0),
                    Vec2::new(px - 6.0, py + 11.0),
                ],
                primary.darken(0.84),
                Some((1.8, outline_c)),
            );
            draw_line(
                pixmap,
                Vec2::new(px - 7.0, py + 3.5),
                Vec2::new(px + 7.0, py + 3.5),
                1.8,
                primary.lighten(0.14),
            );
        }
        // Rim light no ombro/lateral voltados para a luz.
        draw_line(
            pixmap,
            shoulder + Vec2::new(f * 29.0, -2.0),
            hip + Vec2::new(f * 19.0, 4.0),
            3.4,
            rim,
        );
        draw_ellipse(
            pixmap,
            shoulder + Vec2::new(f * 23.0, 0.0),
            15.0,
            10.5,
            primary.lighten(0.06),
            Some((3.2, outline_c)),
        );
        // Anatomia (rodada 35): deltóide de trás sombreado,
        // trapézio do pescoço ao ombro e clavícula — o tronco
        // deixa de ser caixa e ganha estrutura de corpo.
        draw_ellipse(
            pixmap,
            shoulder + Vec2::new(-f * 24.0, 1.0),
            13.5,
            9.5,
            primary.darken(0.80),
            Some((2.8, outline_c)),
        );
        draw_line(
            pixmap,
            neck_top + Vec2::new(-f * 4.0, 6.0),
            shoulder + Vec2::new(-f * 24.0, -3.0),
            3.0,
            primary.darken(0.78),
        );
        draw_line(
            pixmap,
            neck_top + Vec2::new(f * 3.0, 8.0),
            shoulder + Vec2::new(f * 20.0, -4.0),
            2.4,
            primary.lighten(0.10),
        );
        // Dobras de tecido da jaqueta seguindo a cintura:
        // curvas curtas escuras + fio de luz ao lado.
        for (dx, dy, len) in [(-16.0, 30.0, 20.0), (15.0, 36.0, 17.0), (-9.0, 52.0, 15.0)] {
            let a = shoulder + Vec2::new(dx, dy);
            let b = a + Vec2::new(f * 3.0, len);
            draw_line(pixmap, a, b, 2.6, primary.darken(0.72).with_alpha(190));
            draw_line(
                pixmap,
                a + Vec2::new(3.0, 0.0),
                b + Vec2::new(3.0, 0.0),
                1.6,
                primary.lighten(0.12).with_alpha(170),
            );
        }
        // Cinto com fivela sobre a barra da jaqueta.
        draw_line(
            pixmap,
            hip + Vec2::new(-19.0, 8.0),
            hip + Vec2::new(19.0, 8.0),
            6.0,
            Color::rgb(38, 34, 40),
        );
        draw_ellipse(
            pixmap,
            hip + Vec2::new(f * 2.0, 8.0),
            5.5,
            4.0,
            Color::rgb(232, 196, 96),
            Some((1.6, outline_c)),
        );
    }

    // Perna da frente com volume (coxa larga, panturrilha afunilada).
    draw_tapered_limb(
        pixmap,
        hip,
        p.right_knee + offset,
        29.0,
        21.0,
        secondary,
        outline_c,
        rim,
    );
    draw_tapered_limb(
        pixmap,
        p.right_knee + offset,
        p.right_foot + offset,
        21.0,
        14.5,
        secondary,
        outline_c,
        rim,
    );
    draw_line(
        pixmap,
        p.right_knee + offset + Vec2::new(-7.0, 8.0),
        p.right_foot + offset + Vec2::new(-3.0, -16.0),
        2.4,
        secondary.darken(0.66),
    );

    // Smear de velocidade: fantasmas decrescentes do membro entre
    // a origem e o alvo + núcleo branco (rastro, não um risco só).
    if p.smear_active {
        for k in 0..4 {
            let t = k as f32 / 4.0;
            let a = p.smear_from.lerp(p.smear_to, t) + offset;
            let b = p.smear_from.lerp(p.smear_to, t + 0.30) + offset;
            draw_line(
                pixmap,
                a,
                b,
                26.0 - k as f32 * 4.5,
                Color::rgba(255, 255, 255, (52.0 + k as f32 * 34.0) as u8),
            );
        }
        draw_line(
            pixmap,
            p.smear_from + offset,
            p.smear_to + offset,
            9.0,
            Color::rgba(255, 255, 255, 205),
        );
    }

    // Braço da frente: manga com volume, antebraço, faixa e mão.
    draw_tapered_limb(
        pixmap,
        shoulder,
        p.right_elbow + offset,
        25.0,
        18.0,
        primary,
        outline_c,
        rim,
    );
    draw_tapered_limb(
        pixmap,
        p.right_elbow + offset,
        p.right_hand + offset,
        17.0,
        12.5,
        skin,
        outline_c,
        rim,
    );
    if !impact_bw {
        let wrap_a = p.right_elbow.lerp(p.right_hand, 0.42) + offset;
        let wrap_b = p.right_elbow.lerp(p.right_hand, 0.86) + offset;
        draw_tapered_limb(
            pixmap,
            wrap_a,
            wrap_b,
            17.5,
            15.5,
            Color::rgb(238, 242, 250),
            outline_c,
            rim.with_alpha(0),
        );
        draw_line(
            pixmap,
            wrap_a.lerp(wrap_b, 0.5) + Vec2::new(-6.0, -4.0),
            wrap_a.lerp(wrap_b, 0.5) + Vec2::new(6.0, 4.0),
            2.0,
            Color::rgb(178, 186, 202),
        );
    }
    draw_hand(
        pixmap,
        p.right_hand + offset,
        f,
        skin,
        outline_c,
        ch.action == Action::Wave,
    );

    // Pedreiro de verdade (ordem 06h32): colher com argamassa na
    // mão da frente e tijolo furado na de trás — ele assenta com
    // as próprias mãos, construção não é poder.
    if ch.action == Action::Build && !impact_bw {
        let hand = p.right_hand + offset;
        let elbow = p.right_elbow + offset;
        let dir = (hand - elbow).normalized();
        let perp = Vec2::new(-dir.y, dir.x);
        // Cabo curto + lâmina triangular da colher.
        draw_line(
            pixmap,
            hand - dir * 4.0,
            hand + dir * 12.0,
            6.0,
            Color::rgb(122, 84, 48),
        );
        let blade_base = hand + dir * 12.0;
        let blade_tip = hand + dir * 42.0;
        fill_poly(
            pixmap,
            &[
                blade_base - perp * 11.0,
                blade_base + perp * 11.0,
                blade_tip,
            ],
            Color::rgb(168, 176, 192),
            Some((1.8, outline_c)),
        );
        // Argamassa cinza sobre a lâmina.
        draw_circle(
            pixmap,
            hand + dir * 24.0,
            7.5,
            Color::rgb(168, 164, 156),
            None,
        );
        draw_circle(
            pixmap,
            hand + dir * 30.0 + perp * 3.0,
            5.0,
            Color::rgb(188, 184, 176),
            None,
        );
        // Tijolo com furos e sombra, segurado por baixo.
        let lh = p.left_hand + offset;
        fill_poly(
            pixmap,
            &[
                lh + Vec2::new(-19.0, -16.0),
                lh + Vec2::new(19.0, -16.0),
                lh + Vec2::new(19.0, 0.0),
                lh + Vec2::new(-19.0, 0.0),
            ],
            Color::rgb(184, 92, 60),
            Some((2.0, outline_c)),
        );
        for hx in [-11.0, 0.0, 11.0] {
            draw_circle(
                pixmap,
                lh + Vec2::new(hx, -8.0),
                3.2,
                Color::rgb(120, 54, 36),
                None,
            );
        }
        draw_line(
            pixmap,
            lh + Vec2::new(-19.0, -16.0),
            lh + Vec2::new(19.0, -16.0),
            2.4,
            Color::rgb(216, 128, 88),
        );
    }

    // Botas com volume nos dois pés.
    let boot_c = if impact_bw {
        Color::rgb(12, 12, 14)
    } else {
        Color::rgb(116, 68, 42)
    };
    draw_boot(
        pixmap,
        p.left_foot + offset,
        f,
        boot_c.darken(0.82),
        outline_c,
    );
    draw_boot(pixmap, p.right_foot + offset, f, boot_c, outline_c);

    // Belt accent on waist
    if !impact_bw {
        draw_line(
            pixmap,
            hip + Vec2::new(-18.0, -4.0),
            hip + Vec2::new(18.0, -4.0),
            9.0,
            outline_c,
        );
        draw_line(
            pixmap,
            hip + Vec2::new(-14.0, -4.0),
            hip + Vec2::new(14.0, -4.0),
            4.5,
            Color::rgb(235, 195, 70),
        );
        draw_circle(
            pixmap,
            hip + Vec2::new(f * 6.0, -4.0),
            4.0,
            Color::rgb(255, 230, 120),
            Some((1.5, outline_c)),
        );
    }

    // Cabeça anime: rosto 3/4 com queixo definido, sombra cel,
    // bochecha, dois olhos, sobrancelha por expressão e cabelo em
    // camadas (fundo escuro + mechas + brilho + costeletas).
    let head_r = match ch.config.style {
        VisualStyle::AnimeShonen => 29.0 * ch.config.height_scale,
        VisualStyle::Cartoon2D => 31.0 * ch.config.height_scale,
    };
    let mut face_pb = PathBuilder::new();
    face_pb.move_to(head.x - head_r * 0.92, head.y - head_r * 0.25);
    face_pb.cubic_to(
        head.x - head_r * 0.92,
        head.y - head_r * 1.05,
        head.x + head_r * 0.92,
        head.y - head_r * 1.05,
        head.x + head_r * 0.92,
        head.y - head_r * 0.20,
    );
    face_pb.cubic_to(
        head.x + head_r * 0.90,
        head.y + head_r * 0.45,
        head.x + f * head_r * 0.35,
        head.y + head_r * 0.98,
        head.x + f * 3.0,
        head.y + head_r * 1.04,
    );
    face_pb.cubic_to(
        head.x - f * head_r * 0.45,
        head.y + head_r * 0.92,
        head.x - head_r * 0.90,
        head.y + head_r * 0.40,
        head.x - head_r * 0.92,
        head.y - head_r * 0.25,
    );
    face_pb.close();
    if let Some(fp) = face_pb.finish() {
        pixmap.fill_path(
            &fp,
            &to_paint(skin),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if !impact_bw {
            // Sombra cel do lado de trás do rosto.
            let mut shb = PathBuilder::new();
            shb.move_to(head.x - f * head_r * 0.92, head.y - head_r * 0.25);
            shb.cubic_to(
                head.x - f * head_r * 0.92,
                head.y + head_r * 0.40,
                head.x - f * head_r * 0.45,
                head.y + head_r * 0.92,
                head.x + f * 1.0,
                head.y + head_r * 1.0,
            );
            shb.line_to(head.x - f * head_r * 0.34, head.y + head_r * 0.30);
            shb.line_to(head.x - f * head_r * 0.40, head.y - head_r * 0.55);
            shb.close();
            if let Some(sp) = shb.finish() {
                pixmap.fill_path(
                    &sp,
                    &to_paint(skin.darken(0.86)),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        pixmap.stroke_path(
            &fp,
            &to_paint(outline_c),
            &stroke_w(outline_w),
            Transform::identity(),
            None,
        );
    }
    // Suor do esforço: gotas escorrendo da testa/queixo,
    // animadas e proporcionais ao cansaço.
    if ch.sweat > 0.25 && !impact_bw {
        for i in 0..4 {
            let ph = (time * (1.1 + i as f32 * 0.37) + i as f32 * 0.61).fract();
            let dx = f * (10.0 + i as f32 * 6.0) - 8.0;
            let dy = -14.0 + ph * 34.0;
            draw_ellipse(
                pixmap,
                head + Vec2::new(dx, dy),
                2.6,
                3.8,
                Color::rgba(190, 228, 255, (210.0 * ch.sweat * (1.0 - ph * 0.5)) as u8),
                None,
            );
        }
        // Brilho úmido na testa.
        draw_ellipse(
            pixmap,
            head + Vec2::new(f * 8.0, -16.0),
            11.0,
            5.0,
            Color::rgba(255, 255, 255, (70.0 * ch.sweat) as u8),
            None,
        );
    }
    // Orelha com sombra interna.
    let ear_pos = head + Vec2::new(-f * (head_r * 0.86), 3.0);
    draw_circle(
        pixmap,
        ear_pos,
        7.5,
        skin.darken(0.94),
        Some((outline_w * 0.65, outline_c)),
    );
    draw_circle(
        pixmap,
        ear_pos + Vec2::new(f * 1.0, 0.5),
        3.2,
        skin.darken(0.76),
        None,
    );
    if !impact_bw {
        // Bochecha (rubor leve) + nariz + brilho do queixo.
        draw_ellipse(
            pixmap,
            head + Vec2::new(f * 15.0, 9.0),
            7.5,
            4.0,
            Color::rgba(244, 138, 120, 66),
            None,
        );
        draw_line(
            pixmap,
            head + Vec2::new(f * 14.0, 0.0),
            head + Vec2::new(f * 17.0, 6.5),
            2.4,
            skin.darken(0.64),
        );
        draw_line(
            pixmap,
            head + Vec2::new(f * 8.0, head_r * 0.82),
            head + Vec2::new(f * 14.0, head_r * 0.62),
            2.6,
            rim.with_alpha(120),
        );
        // Realismo de rosto (rodada 34): sombra suave sob a
        // mandíbula, volume da maçã do rosto em faixas, ponte do
        // nariz com brilho e narina, lábio inferior com cor.
        for (dy, alpha, w) in [(0.86f32, 46u8, 5.0f32), (0.94, 34, 4.0)] {
            draw_line(
                pixmap,
                head + Vec2::new(-f * head_r * 0.42, head_r * dy),
                head + Vec2::new(f * head_r * 0.30, head_r * (dy + 0.06)),
                w,
                skin.darken(0.78).with_alpha(alpha),
            );
        }
        draw_ellipse(
            pixmap,
            head + Vec2::new(f * 13.0, 4.0),
            9.0,
            5.5,
            skin.lighten(0.10).with_alpha(90),
            None,
        );
        draw_line(
            pixmap,
            head + Vec2::new(f * 11.5, -5.0),
            head + Vec2::new(f * 15.5, 4.5),
            2.0,
            skin.lighten(0.16).with_alpha(160),
        );
        draw_circle(
            pixmap,
            head + Vec2::new(f * 16.5, 7.5),
            1.6,
            skin.darken(0.55).with_alpha(200),
            None,
        );
        draw_line(
            pixmap,
            head + Vec2::new(f * 4.0, 17.5),
            head + Vec2::new(f * 13.0, 17.0),
            2.6,
            Color::rgba(198, 110, 96, 120),
        );
    }

    // Cabelo em camadas.
    if ch.config.style == VisualStyle::AnimeShonen {
        // Camada de fundo (mais escura e maior: profundidade).
        let back = [
            head + Vec2::new(-f * (head_r + 6.0), 8.0),
            head + Vec2::new(-f * (head_r + 24.0), -20.0),
            head + Vec2::new(-f * (head_r + 10.0), -34.0),
            head + Vec2::new(-f * 20.0, -head_r - 26.0),
            head + Vec2::new(-f * 4.0, -head_r - 8.0),
            head + Vec2::new(f * 7.0, -head_r - 34.0),
            head + Vec2::new(f * 20.0, -head_r - 6.0),
            head + Vec2::new(f * (head_r + 14.0), -head_r + 2.0),
            head + Vec2::new(f * (head_r + 2.0), -2.0),
            head + Vec2::new(f * 10.0, -12.0),
            head + Vec2::new(-f * 12.0, -10.0),
        ];
        fill_poly(
            pixmap,
            &back,
            hair.darken(0.72),
            Some((outline_w * 0.8, outline_c)),
        );
        // Camada da frente: mechas pontudas sobre a testa.
        let front = [
            head + Vec2::new(-f * head_r * 0.95, -2.0),
            head + Vec2::new(-f * (head_r + 20.0), -16.0),
            head + Vec2::new(-f * (head_r + 6.0), -30.0),
            head + Vec2::new(-f * 19.0, -head_r - 21.0),
            head + Vec2::new(-f * 6.0, -head_r - 5.0),
            head + Vec2::new(f * 6.0, -head_r - 29.0),
            head + Vec2::new(f * 16.0, -head_r - 3.0),
            head + Vec2::new(f * (head_r + 11.0), -head_r + 10.0),
            head + Vec2::new(f * (head_r - 2.0), -6.0),
            head + Vec2::new(f * 13.0, -15.0),
            head + Vec2::new(f * 4.0, -3.0),
            head + Vec2::new(-f * 3.0, -14.0),
            head + Vec2::new(-f * 11.0, -4.0),
            head + Vec2::new(-f * 17.0, -13.0),
        ];
        fill_poly(pixmap, &front, hair, Some((outline_w * 0.78, outline_c)));
        if !impact_bw {
            // Fios internos em curva + faixa de brilho em arco
            // + rim no topo (rodada 33: cabelo com mecha e
            // direção, não bloco chapado).
            for (dx, dy, bend) in [
                (-19.0f32, -26.0f32, -4.0f32),
                (-11.0, -34.0, -2.0),
                (-2.0, -39.0, 1.0),
                (7.0, -36.0, 3.0),
                (15.0, -29.0, 4.0),
                (21.0, -20.0, 4.0),
            ] {
                let a = head + Vec2::new(f * dx, dy + 15.0);
                let mid = head + Vec2::new(f * (dx + bend), dy + 7.0);
                let b = head + Vec2::new(f * (dx + bend * 1.7), dy);
                draw_line(pixmap, a, mid, 2.3, hair.darken(0.60));
                draw_line(pixmap, mid, b, 2.0, hair.darken(0.66));
                draw_line(
                    pixmap,
                    a + Vec2::new(f * 2.4, 1.0),
                    mid + Vec2::new(f * 2.4, 0.0),
                    1.4,
                    hair.lighten(0.22).with_alpha(150),
                );
            }
            // Brilho em arco seguindo a curva da cabeça.
            for k in 0..5 {
                let t0 = k as f32 / 5.0;
                let t1 = (k + 1) as f32 / 5.0;
                let arc = |t: f32| {
                    head + Vec2::new(
                        f * (-16.0 + t * 30.0),
                        -head_r + 3.0 + (t * std::f32::consts::PI).sin() * -4.0 + t * 5.0,
                    )
                };
                draw_line(
                    pixmap,
                    arc(t0),
                    arc(t1),
                    4.6 - (t0 - 0.5).abs() * 3.0,
                    hair.lighten(0.36).with_alpha(185),
                );
            }
            // Fios individuais soltos nas pontas das mechas
            // (rodada 34): cada fio sai da mecha e afina, com
            // balanço determinístico pelo tempo — cabelo não é
            // bloco, é fio sobre fio.
            for (i, (dx, dy)) in [
                (-24.0f32, -18.0f32),
                (-14.0, -30.0),
                (-3.0, -38.0),
                (8.0, -34.0),
                (18.0, -24.0),
                (25.0, -12.0),
            ]
            .iter()
            .enumerate()
            {
                let sway = (time * 2.3 + i as f32 * 1.7).sin() * 2.2;
                let a = head + Vec2::new(f * dx, dy + 10.0);
                let b = head + Vec2::new(f * (dx + 3.0) + sway, dy - 4.0);
                draw_line(pixmap, a, b, 2.6, hair.darken(0.82));
                draw_line(
                    pixmap,
                    a + Vec2::new(f * 1.6, 0.0),
                    b + Vec2::new(f * 1.2, 1.5),
                    1.3,
                    hair.lighten(0.28).with_alpha(170),
                );
            }
            // Costeletas dos dois lados do rosto.
            fill_poly(
                pixmap,
                &[
                    head + Vec2::new(-f * (head_r - 2.0), -14.0),
                    head + Vec2::new(-f * (head_r + 4.0), 12.0),
                    head + Vec2::new(-f * (head_r - 9.0), 20.0),
                    head + Vec2::new(-f * (head_r - 11.0), -8.0),
                ],
                hair,
                Some((2.6, outline_c)),
            );
            fill_poly(
                pixmap,
                &[
                    head + Vec2::new(f * (head_r - 3.0), -14.0),
                    head + Vec2::new(f * (head_r + 3.0), 8.0),
                    head + Vec2::new(f * (head_r - 8.0), 15.0),
                    head + Vec2::new(f * (head_r - 10.0), -8.0),
                ],
                hair,
                Some((2.6, outline_c)),
            );
        }
    } else {
        let mut hpb = PathBuilder::new();
        hpb.move_to(head.x - head_r * 0.9, head.y - 4.0);
        hpb.cubic_to(
            head.x - head_r * 1.1,
            head.y - head_r * 1.2,
            head.x + head_r * 0.9,
            head.y - head_r * 1.35,
            head.x + head_r * 0.9,
            head.y - head_r * 0.3,
        );
        hpb.line_to(head.x + f * 10.0, head.y - head_r * 0.48);
        hpb.line_to(head.x - f * 10.0, head.y - head_r * 0.25);
        hpb.close();
        if let Some(path) = hpb.finish() {
            pixmap.fill_path(
                &path,
                &to_paint(hair),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            pixmap.stroke_path(
                &path,
                &to_paint(outline_c),
                &stroke_w(outline_w * 0.75),
                Transform::identity(),
                None,
            );
        }
        if !impact_bw {
            draw_line(
                pixmap,
                head + Vec2::new(-f * 14.0, -head_r + 2.0),
                head + Vec2::new(f * 12.0, -head_r + 6.0),
                4.5,
                hair.lighten(0.30).with_alpha(190),
            );
        }
    }

    // Rosto: dois olhos (perto maior, longe menor = 3/4),
    // sobrancelha por expressão, boca por visema/expressão.
    if !impact_bw {
        let hurt = expr == Expression::Hurt;
        let near_eye = head + Vec2::new(f * 12.0, -1.0);
        let far_eye = head + Vec2::new(-f * 10.0, -1.0);
        draw_eye(
            pixmap,
            far_eye,
            4.6,
            7.6,
            ch.config.eye_color.darken(0.85),
            outline_c,
            p.blink,
            hurt,
        );
        draw_eye(
            pixmap,
            near_eye,
            6.4,
            9.6,
            ch.config.eye_color,
            outline_c,
            p.blink,
            hurt,
        );
        // Sobrancelhas: determinadas inclinam para o centro,
        // felizes sobem em arco, dor aperta, surpresa levanta.
        let brow = |pixmap: &mut Pixmap, eye: Vec2, inner_dx: f32, lift: f32, tilt: f32| {
            let inner = eye + Vec2::new(inner_dx, -13.0 + lift + tilt);
            let outer = eye + Vec2::new(-inner_dx * 1.15, -14.5 + lift - tilt * 0.4);
            draw_line(pixmap, outer, inner, 4.2, hair.darken(0.55));
        };
        let (lift, tilt) = match expr {
            Expression::Determined => (2.5, 4.5),
            Expression::Happy => (-2.5, -1.5),
            Expression::Hurt => (1.0, -4.0),
            Expression::Surprised => (-4.5, -0.5),
            Expression::Neutral => (0.0, 0.8),
        };
        brow(pixmap, near_eye, -f * 6.0, lift, tilt);
        brow(pixmap, far_eye, f * 4.5, lift, tilt);

        let mouth_pos = head + Vec2::new(f * 9.0, 13.0);
        match p.viseme {
            // MBP: lábios prensados (linha firme, sem sorriso).
            Viseme::MBP => {
                draw_line(
                    pixmap,
                    mouth_pos + Vec2::new(-6.0, 0.4),
                    mouth_pos + Vec2::new(6.5, 0.0),
                    3.6,
                    outline_c,
                );
            }
            Viseme::Closed => match expr {
                Expression::Happy => {
                    // Sorriso aberto.
                    let mut mpb = PathBuilder::new();
                    mpb.move_to(mouth_pos.x - 7.0, mouth_pos.y - 2.0);
                    mpb.cubic_to(
                        mouth_pos.x - 4.0,
                        mouth_pos.y + 7.0,
                        mouth_pos.x + 5.0,
                        mouth_pos.y + 7.0,
                        mouth_pos.x + 8.0,
                        mouth_pos.y - 2.5,
                    );
                    mpb.close();
                    if let Some(mp) = mpb.finish() {
                        pixmap.fill_path(
                            &mp,
                            &to_paint(Color::rgb(146, 44, 52)),
                            FillRule::Winding,
                            Transform::identity(),
                            None,
                        );
                        pixmap.stroke_path(
                            &mp,
                            &to_paint(outline_c),
                            &stroke_w(2.2),
                            Transform::identity(),
                            None,
                        );
                    }
                }
                Expression::Determined => {
                    // Sorriso de canto confiante.
                    draw_line(
                        pixmap,
                        mouth_pos + Vec2::new(-6.0, 1.5),
                        mouth_pos + Vec2::new(f * 7.0, -2.0),
                        3.0,
                        outline_c,
                    );
                }
                Expression::Hurt => {
                    draw_ellipse(
                        pixmap,
                        mouth_pos,
                        5.5,
                        7.0,
                        Color::rgb(130, 35, 45),
                        Some((2.2, outline_c)),
                    );
                }
                Expression::Surprised => {
                    draw_ellipse(
                        pixmap,
                        mouth_pos,
                        4.2,
                        5.6,
                        Color::rgb(130, 35, 45),
                        Some((2.2, outline_c)),
                    );
                }
                Expression::Neutral => {
                    draw_line(
                        pixmap,
                        mouth_pos + Vec2::new(-5.5, 0.0),
                        mouth_pos + Vec2::new(6.0, -0.5),
                        2.8,
                        outline_c,
                    );
                }
            },
            // Os 8 visemas com boca própria (item 11).
            Viseme::A => {
                // Aberta, com língua embaixo.
                draw_ellipse(
                    pixmap,
                    mouth_pos,
                    6.0,
                    7.6,
                    Color::rgb(130, 35, 45),
                    Some((2.2, outline_c)),
                );
                draw_ellipse(
                    pixmap,
                    mouth_pos + Vec2::new(0.0, 3.6),
                    4.0,
                    2.6,
                    Color::rgb(226, 110, 120),
                    None,
                );
            }
            Viseme::O => draw_ellipse(
                pixmap,
                mouth_pos,
                4.6,
                5.8,
                Color::rgb(130, 35, 45),
                Some((2.2, outline_c)),
            ),
            Viseme::U => {
                // Biquinho apertado e projetado.
                draw_ellipse(
                    pixmap,
                    mouth_pos + Vec2::new(f * 1.5, 0.5),
                    2.8,
                    3.4,
                    Color::rgb(150, 60, 70),
                    Some((2.4, outline_c)),
                );
            }
            Viseme::E => {
                draw_ellipse(
                    pixmap,
                    mouth_pos,
                    6.6,
                    3.8,
                    Color::rgb(252, 252, 255),
                    Some((2.2, outline_c)),
                );
                draw_line(
                    pixmap,
                    mouth_pos + Vec2::new(-6.6, 0.0),
                    mouth_pos + Vec2::new(6.6, 0.0),
                    1.8,
                    outline_c,
                );
            }
            Viseme::I => {
                // Largo e achatado, dentes cerrados.
                draw_ellipse(
                    pixmap,
                    mouth_pos,
                    7.6,
                    2.6,
                    Color::rgb(252, 252, 255),
                    Some((2.2, outline_c)),
                );
                draw_line(
                    pixmap,
                    mouth_pos + Vec2::new(-7.6, 0.0),
                    mouth_pos + Vec2::new(7.6, 0.0),
                    1.6,
                    outline_c,
                );
                draw_line(
                    pixmap,
                    mouth_pos + Vec2::new(-2.5, -2.2),
                    mouth_pos + Vec2::new(-2.5, 2.2),
                    1.2,
                    outline_c,
                );
                draw_line(
                    pixmap,
                    mouth_pos + Vec2::new(2.5, -2.2),
                    mouth_pos + Vec2::new(2.5, 2.2),
                    1.2,
                    outline_c,
                );
            }
            Viseme::FV => {
                // Dentes de cima mordendo o lábio de baixo.
                draw_ellipse(
                    pixmap,
                    mouth_pos + Vec2::new(0.0, -1.2),
                    6.2,
                    2.8,
                    Color::rgb(252, 252, 255),
                    Some((2.0, outline_c)),
                );
                draw_ellipse(
                    pixmap,
                    mouth_pos + Vec2::new(0.0, 2.6),
                    5.4,
                    2.2,
                    Color::rgb(196, 96, 104),
                    Some((1.8, outline_c)),
                );
            }
        }
        // Hematoma na bochecha conforme apanhou (item 12).
        if ch.bruises > 0 {
            let a = (70 + ch.bruises.min(6) * 26) as u8;
            draw_ellipse(
                pixmap,
                head + Vec2::new(f * 17.0, 7.0),
                7.5,
                5.5,
                Color::rgba(122, 74, 150, a),
                None,
            );
        }
    }
}

/// Barra de HP como HUD (bug 6): desenhada DEPOIS de objetos e
/// primeiro plano, sempre inteira e legível — nunca cortada atrás
/// de caixa/poste. Verde >50%, amarela >25%, vermelha piscando;
/// no KO zera e estrelas giram ao redor da cabeça caída.
fn draw_hp_hud(pixmap: &mut Pixmap, ch: &CharacterState, offset: Vec2, time: f32) {
    let ds = ch.depth_scale();
    let head = ch.pos + (ch.pose.head - ch.pos) * ds + offset;
    let outline_c = Color::rgb(16, 18, 26);
    if ch.hp < ch.max_hp - 0.01 {
        let frac = ch.hp_fraction();
        let bw = 92.0 * ds.clamp(0.7, 1.25);
        let bx = head.x - bw * 0.5;
        let by = head.y - 58.0 * ds;
        fill_poly(
            pixmap,
            &[
                Vec2::new(bx - 2.0, by - 2.0),
                Vec2::new(bx + bw + 2.0, by - 2.0),
                Vec2::new(bx + bw + 2.0, by + 11.0),
                Vec2::new(bx - 2.0, by + 11.0),
            ],
            Color::rgba(10, 12, 20, 215),
            Some((2.0, outline_c)),
        );
        if frac > 0.0 {
            let col = if frac > 0.5 {
                Color::rgb(72, 220, 110)
            } else if frac > 0.25 {
                Color::rgb(245, 200, 60)
            } else if (time * 6.0).sin() > 0.0 {
                Color::rgb(240, 70, 60)
            } else {
                Color::rgb(160, 35, 35)
            };
            fill_poly(
                pixmap,
                &[
                    Vec2::new(bx, by),
                    Vec2::new(bx + bw * frac, by),
                    Vec2::new(bx + bw * frac, by + 9.0),
                    Vec2::new(bx, by + 9.0),
                ],
                col,
                None,
            );
            draw_line(
                pixmap,
                Vec2::new(bx, by + 2.0),
                Vec2::new(bx + bw * frac, by + 2.0),
                2.4,
                col.lighten(0.45),
            );
        }
        if ch.is_ko() {
            for k in 0..3 {
                let ang = time * 3.4 + k as f32 * 2.094;
                let c = head + Vec2::new(ang.cos() * 34.0, -30.0 + ang.sin() * 9.0);
                for (dx, dy) in [(0.0f32, -8.0f32), (7.0, 5.0), (-7.0, 5.0)] {
                    draw_line(
                        pixmap,
                        c,
                        c + Vec2::new(dx, dy),
                        3.4,
                        Color::rgb(255, 214, 70),
                    );
                }
                draw_circle(pixmap, c, 3.2, Color::rgb(255, 240, 160), None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anime_rig::CharacterConfig;

    #[test]
    fn test_sol_lua_e_estrelas_obedecem_a_hora_do_dia() {
        // Noite: sem Sol, Lua e estrelas cheias.
        let (sun, moon, stars) = celestial_visibility(0.04);
        assert!(
            sun < 0.01 && moon > 0.99 && stars > 0.99,
            "{sun} {moon} {stars}"
        );
        // Meio-dia: só Sol.
        let (sun, moon, stars) = celestial_visibility(1.0);
        assert!(
            sun > 0.99 && moon < 0.01 && stars < 0.01,
            "{sun} {moon} {stars}"
        );
        // Alvorada: Sol manda, Lua é resto pálido, estrela quase nada.
        let (sun, moon, stars) = celestial_visibility(0.46);
        assert!(
            sun > 0.8 && moon < 0.4 && stars < 0.1,
            "{sun} {moon} {stars}"
        );
        // Em nenhuma hora Sol e Lua estão fortes juntos (bug 06h09).
        for i in 0..=100 {
            let (sun, moon, _) = celestial_visibility(i as f32 / 100.0);
            assert!(sun.min(moon) < 0.55, "sol {sun} e lua {moon} juntos em {i}");
        }
        assert_eq!(celestial_visibility(f32::NAN), celestial_visibility(0.45));
    }

    #[test]
    fn test_spawn_impact_cria_anel_e_particulas_e_step_expira() {
        let mut fx = FxSystem::new(42);
        fx.spawn_impact(Vec2::new(640.0, 500.0), Color::rgb(255, 180, 60));
        assert_eq!(fx.particles.len(), 19, "1 anel + 18 partículas");
        assert_eq!(fx.particles.iter().filter(|p| p.is_ring).count(), 1);

        let ring_size_before = fx.particles.iter().find(|p| p.is_ring).unwrap().size;
        fx.step(0.1);
        let ring = fx.particles.iter().find(|p| p.is_ring).unwrap();
        assert!(ring.size > ring_size_before, "anel deve expandir no step");

        // Depois da maior vida possível (0,45s), tudo expira.
        fx.step(1.0);
        assert!(fx.particles.is_empty(), "partículas devem expirar");
    }

    #[test]
    fn test_spawn_dust_e_cena_padrao() {
        let mut fx = FxSystem::new(7);
        fx.spawn_dust(Vec2::new(300.0, 576.0), 12);
        assert_eq!(fx.particles.len(), 12);
        assert!(fx.particles.iter().all(|p| !p.is_ring));

        let scene = SceneParams::default();
        assert_eq!(scene.rain_intensity, 1.0);
        assert_eq!(scene.ember_intensity, 1.0);
        assert_eq!(scene.star_intensity, 1.0);
        assert_eq!(scene.fog_density, 0.0);
        assert!(scene.sky_top.is_none() && scene.sky_bottom.is_none());

        let camera = Camera::default();
        assert_eq!(camera.mode, CameraMode::Wide);
        assert_eq!(camera.zoom, 1.0);
    }

    #[test]
    fn test_particulas_por_tipo_fisica_e_expiracao() {
        let mut fx = FxSystem::new(9);
        fx.ground_y = 576.0;
        fx.spawn_sparks(Vec2::new(640.0, 300.0), Color::rgb(255, 200, 80), 20, 1.0);
        fx.spawn_smoke(Vec2::new(640.0, 500.0), 10, true);
        fx.spawn_aura_motes(Vec2::new(400.0, 576.0), Color::rgb(80, 195, 255), 12);
        fx.spawn_landing_dust(Vec2::new(500.0, 576.0), 900.0);
        assert_eq!(fx.count_kind(ParticleKind::Spark), 20);
        assert_eq!(fx.count_kind(ParticleKind::Smoke), 10);
        assert_eq!(fx.count_kind(ParticleKind::AuraMote), 12);
        assert!(fx.count_kind(ParticleKind::Dust) >= 10);
        // Faíscas direcionais voam para o lado do golpe.
        let spark_vx: f32 = fx
            .particles
            .iter()
            .filter(|p| p.kind == ParticleKind::Spark)
            .map(|p| p.vel.x)
            .sum();
        assert!(spark_vx > 0.0, "faíscas deviam ir para +x: {spark_vx}");
        let smoke_y0: f32 = fx
            .particles
            .iter()
            .filter(|p| p.kind == ParticleKind::Smoke)
            .map(|p| p.pos.y)
            .sum();
        for _ in 0..48 {
            fx.step_with_wind(1.0 / 24.0, Vec2::new(-300.0, 0.0));
        }
        // Fumaça subiu e foi carregada pelo vento; faísca expirou.
        if fx.count_kind(ParticleKind::Smoke) > 0 {
            let smoke_y1: f32 = fx
                .particles
                .iter()
                .filter(|p| p.kind == ParticleKind::Smoke)
                .map(|p| p.pos.y)
                .sum::<f32>()
                / fx.count_kind(ParticleKind::Smoke) as f32;
            assert!(smoke_y1 < smoke_y0 / 10.0, "fumaça não subiu");
        }
        assert_eq!(
            fx.count_kind(ParticleKind::Spark),
            0,
            "faísca devia expirar"
        );
        // Poeira nunca atravessa o chão.
        assert!(fx
            .particles
            .iter()
            .filter(|p| p.kind == ParticleKind::Dust)
            .all(|p| p.pos.y <= 576.01));
        for _ in 0..96 {
            fx.step(1.0 / 24.0);
        }
        assert!(fx.particles.is_empty(), "tudo deve expirar");
    }

    #[test]
    fn test_explosao_e_teto_de_particulas() {
        let mut fx = FxSystem::new(3);
        fx.spawn_explosion(Vec2::new(640.0, 480.0), 2.5);
        assert_eq!(fx.count_kind(ParticleKind::Ring), 1);
        assert!(fx.count_kind(ParticleKind::Fire) >= 30);
        assert!(fx.count_kind(ParticleKind::Spark) >= 30);
        assert!(fx.count_kind(ParticleKind::Smoke) >= 15);
        // Teto: spawn massivo recicla em vez de crescer sem fim.
        fx.cap = 120;
        for _ in 0..40 {
            fx.spawn_dust(Vec2::new(100.0, 100.0), 20);
        }
        assert!(
            fx.particles.len() <= 120,
            "teto estourado: {}",
            fx.particles.len()
        );
        // Passo independe do fps (arrasto exponencial + subpassos).
        let run = |hz: f32| {
            let mut f = FxSystem::new(5);
            f.spawn_sparks(Vec2::new(0.0, 0.0), Color::rgb(255, 255, 255), 1, 1.0);
            for _ in 0..(0.3 * hz) as usize {
                f.step(1.0 / hz);
            }
            f.particles.first().map(|p| p.pos).unwrap_or(Vec2::ZERO)
        };
        let (a, b) = (run(30.0), run(240.0));
        assert!(
            a.distance(b) < 14.0,
            "partícula depende do fps: {a:?} vs {b:?}"
        );
    }

    #[test]
    fn test_camera_segue_alvo_sem_overshoot_e_sem_depender_do_fps() {
        let run = |hz: f32| {
            let mut cam = Camera {
                mode: CameraMode::CloseUp,
                target_zoom: 1.65,
                ..Camera::default()
            };
            let target = Vec2::new(1000.0, 300.0);
            for _ in 0..(2.0 * hz) as usize {
                cam.update(1.0 / hz, target, Vec2::new(80.0, 0.0));
            }
            (cam.focus, cam.pos, cam.zoom)
        };
        let (f30, p30, z30) = run(30.0);
        let (f240, p240, z240) = run(240.0);
        assert!(
            f30.distance(Vec2::new(1000.0, 300.0)) < 2.0,
            "foco 30Hz {f30:?}"
        );
        assert!(
            f30.distance(f240) < 3.0,
            "foco depende do fps: {f30:?} {f240:?}"
        );
        assert!(p30.distance(p240) < 3.0 && (p30.x - 80.0).abs() < 2.0);
        assert!((z30 - 1.65).abs() < 0.02 && (z30 - z240).abs() < 0.02);
    }

    #[test]
    fn test_camera_shake_proporcional_e_decaindo() {
        let mut leve = Camera::default();
        leve.add_trauma(0.3);
        let mut pesado = Camera::default();
        pesado.add_trauma(1.0);
        let max_off = |c: &Camera| {
            (0..240)
                .map(|i| c.shake_offset(i as f32 / 240.0).length())
                .fold(0.0f32, f32::max)
        };
        // shake²: trauma 0,3 treme muito menos que 1,0 (não 30%).
        assert!(max_off(&leve) < max_off(&pesado) * 0.2);
        assert!(max_off(&pesado) > 15.0);
        for _ in 0..120 {
            pesado.update(1.0 / 60.0, pesado.focus, pesado.pos);
        }
        assert_eq!(pesado.shake, 0.0, "shake deve expirar");
        // ImpactZoom: zoom chega perto do alvo rápido (punch).
        let mut cam = Camera {
            mode: CameraMode::ImpactZoom,
            target_zoom: 1.95,
            ..Camera::default()
        };
        for _ in 0..15 {
            cam.update(1.0 / 60.0, cam.focus, cam.pos);
        }
        assert!(cam.zoom > 1.7, "zoom do impacto lento: {}", cam.zoom);
    }

    #[test]
    fn test_frame_no_espaco_nao_panica_e_lua_quebrada_desenha() {
        // Regressão: altitude máxima afunda o chão para fora do
        // quadro (altura negativa) e o render panica no unwrap.
        let mut cosmos = CosmosWorld::new(1280.0, 720.0);
        cosmos.altitude = 1.0;
        cosmos.target_altitude = 1.0;
        cosmos.strike_moon(2.6);
        cosmos.meteor_shower(2.0);
        cosmos.step(0.5);
        let world = DestructionWorld::new(1280.0, 590.0, 1.0, DestructionParams::default());
        let sky = SkyWorld::new(1280.0, 720.0);
        let house = HouseSite::new(1280.0, 590.0, 1.0);
        let vehicle = Vehicle::new(1280.0, 590.0, 1.0);
        let rocket = Rocket::new(1280.0, 720.0, 1.0);
        let fx = FxSystem::new(1);
        let cam = Camera::default();
        let mut pixmap = Pixmap::new(1280, 720).unwrap();
        render_frame_with_cosmos(
            &mut pixmap,
            1280.0,
            720.0,
            590.0,
            3.0,
            &cam,
            &[],
            &[],
            &fx,
            Some("A Lua quebrou!"),
            &SceneParams::default(),
            &world,
            &sky,
            &cosmos,
            &house,
            &vehicle,
            &rocket,
            &PhysicsWorld::new(1280.0, 590.0, 1.0),
            &ProjectileWorld::new(1280.0, 590.0, 1.0),
        );
        // Espaço é escuro: canto superior quase preto.
        let px = pixmap.pixel(8, 8).unwrap();
        assert!(
            px.red() < 60 && px.green() < 70,
            "céu do espaço claro demais: {px:?}"
        );
    }
    #[test]
    fn test_foguete_desenha_casco_janelas_chama_e_exaustao() {
        let world = DestructionWorld::new(1280.0, 576.0, 1.0, DestructionParams::default());
        let sky = SkyWorld::new(1280.0, 720.0);
        let house = HouseSite::new(1280.0, 576.0, 1.0);
        let vehicle = Vehicle::new(1280.0, 576.0, 1.0);
        let cosmos = CosmosWorld::new(1280.0, 720.0);
        let mut rocket = Rocket::new(1280.0, 720.0, 1.0);
        rocket.spawn(640.0, 576.0);
        rocket.ignite(1.0);
        let mut fx = FxSystem::new(7);
        fx.spawn_exhaust(rocket.nozzle_pos(), Vec2::new(0.0, 1.0), 30, 1.0);
        assert!(fx.count_kind(ParticleKind::Fire) >= 15, "exaustão sem fogo");
        assert!(
            fx.count_kind(ParticleKind::Smoke) >= 8,
            "exaustão sem fumaça"
        );
        let mut pixmap = Pixmap::new(1280, 720).unwrap();
        render_frame_with_cosmos(
            &mut pixmap,
            1280.0,
            720.0,
            576.0,
            1.0,
            &Camera::default(),
            &[],
            &[],
            &fx,
            None,
            &SceneParams::default(),
            &world,
            &sky,
            &cosmos,
            &house,
            &vehicle,
            &rocket,
            &PhysicsWorld::new(1280.0, 590.0, 1.0),
            &ProjectileWorld::new(1280.0, 590.0, 1.0),
        );
        // Nariz vermelho no topo, casco claro no meio, chama quente
        // embaixo do bocal e janela azulada na cápsula.
        let nose = pixmap.pixel(640, 576 - 340).unwrap();
        assert!(
            nose.red() > 150 && nose.red() > nose.blue() + 60,
            "nariz não é vermelho: {nose:?}"
        );
        let hull = pixmap.pixel(612, 576 - 100).unwrap();
        assert!(
            hull.red() > 180 && hull.green() > 180,
            "casco não é claro: {hull:?}"
        );
        let flame = pixmap.pixel(640, 576 + 60).unwrap();
        assert!(
            flame.red() > 170 && flame.green() > 80,
            "chama fraca: {flame:?}"
        );
        let window = pixmap.pixel(640 - 42, 576 - 225).unwrap();
        assert!(
            window.blue() > window.red(),
            "janela não é azulada: {window:?}"
        );
    }
    #[test]
    fn test_sol_desenha_quente_e_supernova_apaga_o_centro() {
        let render = |cosmos: &CosmosWorld| {
            let world = DestructionWorld::new(1280.0, 590.0, 1.0, DestructionParams::default());
            let sky = SkyWorld::new(1280.0, 720.0);
            let house = HouseSite::new(1280.0, 590.0, 1.0);
            let vehicle = Vehicle::new(1280.0, 590.0, 1.0);
            let rocket = Rocket::new(1280.0, 720.0, 1.0);
            let fx = FxSystem::new(1);
            let mut pixmap = Pixmap::new(1280, 720).unwrap();
            render_frame_with_cosmos(
                &mut pixmap,
                1280.0,
                720.0,
                590.0,
                3.0,
                &Camera::default(),
                &[],
                &[],
                &fx,
                None,
                &SceneParams::default(),
                &world,
                &sky,
                cosmos,
                &house,
                &vehicle,
                &rocket,
                &PhysicsWorld::new(1280.0, 590.0, 1.0),
                &ProjectileWorld::new(1280.0, 590.0, 1.0),
            );
            pixmap
        };
        let mut cosmos = CosmosWorld::new(1280.0, 720.0);
        cosmos.altitude = 1.0;
        cosmos.target_altitude = 1.0;
        let sp = cosmos.sun_pos();
        let before = render(&cosmos);
        let px = before.pixel(sp.x as u32, sp.y as u32).unwrap();
        assert!(
            px.red() > 205 && px.green() > 145 && px.red() > px.blue() + 70,
            "centro do Sol não está quente: {px:?}"
        );
        // Supernova + alguns segundos: centro apaga (resto frio).
        cosmos.strike_sun(3.6);
        for _ in 0..24 * 4 {
            cosmos.step(1.0 / 24.0);
        }
        let after = render(&cosmos);
        let px = after.pixel(sp.x as u32, sp.y as u32).unwrap();
        assert!(px.red() < 215, "centro devia ter apagado: {px:?}");
    }

    #[test]
    fn test_cenario_v3_rua_fachada_e_primeiro_plano_em_pixels() {
        // Hash de textura determinístico e dentro de 0..1.
        for i in -50..50 {
            let t = tex_hash(i, i * 3);
            assert!((0.0..1.0).contains(&t));
            assert_eq!(t, tex_hash(i, i * 3));
        }
        let world = DestructionWorld::new(1280.0, 590.0, 1.0, DestructionParams::default());
        // Paleta variada: nem todos os prédios têm a mesma cor.
        let mut colors: Vec<(u8, u8, u8)> = world
            .buildings
            .iter()
            .map(|b| (b.color.r, b.color.g, b.color.b))
            .collect();
        colors.sort();
        colors.dedup();
        assert!(colors.len() >= 4, "fachadas monocromáticas: {colors:?}");
        let sky = SkyWorld::new(1280.0, 720.0);
        let house = HouseSite::new(1280.0, 590.0, 1.0);
        let vehicle = Vehicle::new(1280.0, 590.0, 1.0);
        let rocket = Rocket::new(1280.0, 720.0, 1.0);
        let cosmos = CosmosWorld::new(1280.0, 720.0);
        let mut pixmap = Pixmap::new(1280, 720).unwrap();
        render_frame_with_cosmos(
            &mut pixmap,
            1280.0,
            720.0,
            590.0,
            2.0,
            &Camera::default(),
            &[],
            &[],
            &FxSystem::new(1),
            None,
            &SceneParams::default(),
            &world,
            &sky,
            &cosmos,
            &house,
            &vehicle,
            &rocket,
            &PhysicsWorld::new(1280.0, 590.0, 1.0),
            &ProjectileWorld::new(1280.0, 590.0, 1.0),
        );
        // Rua detalhada: meio-fio amarelo e asfalto escuro abaixo,
        // calçada clara acima — três faixas distintas em pixels.
        let count_near = |y: u32, pred: &dyn Fn(u8, u8, u8) -> bool| {
            (0..1280u32)
                .filter(|&x| {
                    let px = pixmap.pixel(x, y).unwrap();
                    pred(px.red(), px.green(), px.blue())
                })
                .count()
        };
        assert!(
            count_near(596, &|r, g, b| r > 78
                && g > 78
                && (r as i32 - b as i32).abs() < 40)
                > 300,
            "calçada clara não apareceu"
        );
        assert!(
            count_near(618, &|r, g, b| r > 130 && g > 95 && b < 95) > 500,
            "meio-fio amarelo não apareceu"
        );
        assert!(
            count_near(690, &|r, g, b| r < 85 && g < 90 && b < 105) > 500,
            "asfalto escuro não apareceu"
        );
        // Letreiro/vitrine: pixels quentes de neon ou vitrine na
        // faixa do térreo dos prédios (acima da calçada).
        let mut warm = 0;
        for y in 545..590u32 {
            for x in 0..1280u32 {
                let px = pixmap.pixel(x, y).unwrap();
                if px.red() > 170 && px.green() > 110 && px.blue() < 190 {
                    warm += 1;
                }
            }
        }
        assert!(warm > 800, "vitrine/letreiro fracos: {warm} px quentes");
        // Primeiro plano: folhas escuras nos cantos superiores.
        let mut dark_corner = 0;
        for y in 0..70u32 {
            for x in (0..180u32).chain(1100..1280u32) {
                let px = pixmap.pixel(x, y).unwrap();
                if px.red() < 45 && px.green() < 60 && px.blue() < 60 {
                    dark_corner += 1;
                }
            }
        }
        assert!(
            dark_corner > 400,
            "folhas de primeiro plano ausentes: {dark_corner}"
        );
    }

    #[test]
    fn test_expressao_por_acao_e_membro_afunilado() {
        assert_eq!(expression_for(Action::Punch), Expression::Determined);
        assert_eq!(expression_for(Action::Wave), Expression::Happy);
        assert_eq!(expression_for(Action::HitReact), Expression::Hurt);
        assert_eq!(expression_for(Action::Dodge), Expression::Surprised);
        assert_eq!(expression_for(Action::Idle), Expression::Neutral);
        // Membro afunila: largura na origem > largura no fim.
        let pts = limb_polygon(Vec2::new(0.0, 0.0), Vec2::new(0.0, 100.0), 30.0, 14.0);
        let w0 = (pts[0] - pts[3]).length();
        let w1 = (pts[1] - pts[2]).length();
        assert!(
            (w0 - 30.0).abs() < 0.01 && (w1 - 14.0).abs() < 0.01,
            "{w0} {w1}"
        );
    }

    #[test]
    fn test_camera_orbita_suave_sem_overshoot_grande() {
        let mut cam = Camera {
            target_orbit: 1.0,
            ..Camera::default()
        };
        for _ in 0..240 {
            cam.update(1.0 / 24.0, Vec2::new(640.0, 360.0), Vec2::ZERO);
        }
        assert!(
            cam.orbit > 0.92 && cam.orbit < 1.1,
            "órbita assentou: {}",
            cam.orbit
        );
        cam.target_orbit = -1.0;
        for _ in 0..240 {
            cam.update(1.0 / 24.0, Vec2::new(640.0, 360.0), Vec2::ZERO);
        }
        assert!(cam.orbit < -0.92, "órbita voltou: {}", cam.orbit);
    }

    #[test]
    fn test_desfoque_profundidade_borra_fundo_e_mantem_foco() {
        // Xadrez fino: no foco continua contraste alto; no topo
        // (fundo longe) o desfoque apaga o contraste.
        let mut pm = Pixmap::new(320, 240).unwrap();
        for y in 0..240u32 {
            for x in 0..320u32 {
                let v = if (x / 4 + y / 4) % 2 == 0 {
                    240u8
                } else {
                    10u8
                };
                let i = ((y * 320 + x) * 4) as usize;
                pm.data_mut()[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        apply_depth_of_field(&mut pm, 190.0, 1.0);
        let px = |x: u32, y: u32| pm.data()[((y * 320 + x) * 4) as usize] as i32;
        let foco = (px(100, 188) - px(104, 188)).abs();
        let fundo = (px(100, 6) - px(104, 6)).abs();
        assert!(foco > 150, "plano de foco nítido: {foco}");
        assert!(fundo < 70, "fundo desfocado: {fundo}");
    }

    #[test]
    fn test_pos_processo_vinheta_grao_deterministico() {
        assert!(vignette_factor(640.0, 360.0, 1280.0, 720.0) > 0.99);
        assert!(vignette_factor(0.0, 0.0, 1280.0, 720.0) < 0.70);
        for x in 0..50u32 {
            let g = film_grain(x * 37, x * 91, 12);
            assert!((-7..=7).contains(&g));
            assert_eq!(g, film_grain(x * 37, x * 91, 12), "grão determinístico");
        }
        // Quadro branco: canto escurece pela vinheta, centro fica claro.
        let mut pixmap = Pixmap::new(1280, 720).unwrap();
        pixmap.fill(tiny_skia::Color::from_rgba8(240, 240, 240, 255));
        apply_post_process(&mut pixmap, 1280.0, 720.0, 1.0);
        let center = pixmap.pixel(640, 360).unwrap();
        let corner = pixmap.pixel(4, 4).unwrap();
        assert!(center.red() > 225, "centro {center:?}");
        assert!(
            corner.red() < center.red() - 45,
            "canto {corner:?} vs centro {center:?}"
        );
    }

    #[test]
    fn test_tabela_vinheta_igual_a_formula_e_reusada() {
        // Item 14: a tabela em cache tem que dar o MESMO fator da
        // fórmula direta em todo pixel, e reusar entre chamadas.
        let table = vignette_table(320, 180, 320.0, 180.0);
        for y in [0u32, 45, 90, 179] {
            let vf_row = vignette_factor(160.0, y as f32, 320.0, 180.0);
            for x in [0u32, 80, 160, 319] {
                let esperado = vignette_factor(x as f32, y as f32, 320.0, 180.0).min(vf_row + 0.38);
                assert_eq!(table[(y * 320 + x) as usize], esperado, "pixel {x},{y}");
            }
        }
        let again = vignette_table(320, 180, 320.0, 180.0);
        assert!(std::sync::Arc::ptr_eq(&table, &again), "cache reusado");
        // Tamanho diferente recalcula (e volta ao anterior sem erro).
        let other = vignette_table(160, 90, 160.0, 90.0);
        assert_eq!(other.len(), 160 * 90);
    }

    #[test]
    fn test_culling_predio_fora_da_tela_nao_muda_pixel() {
        // Item 14: prédio totalmente fora do quadro é pulado; o
        // quadro tem que sair idêntico ao sem esse prédio.
        let world = DestructionWorld::new(1280.0, 576.0, 1.0, DestructionParams::default());
        let mut with_extra = world.clone();
        let mut far = with_extra.buildings[0].clone();
        far.x = 6000.0;
        with_extra.buildings.push(far);
        let mut far_left = with_extra.buildings[0].clone();
        far_left.x = -6000.0;
        with_extra.buildings.push(far_left);
        let draw = |w: &DestructionWorld| {
            let mut pixmap = Pixmap::new(1280, 720).unwrap();
            pixmap.fill(tiny_skia::Color::from_rgba8(30, 34, 52, 255));
            draw_destruction_back(&mut pixmap, w, Vec2::ZERO, 2.0);
            pixmap.data().to_vec()
        };
        assert_eq!(draw(&world), draw(&with_extra));
    }

    #[test]
    fn test_personagem_com_dois_olhos_e_expressao_muda_o_rosto() {
        let render = |action: Action| {
            let mut ch = CharacterState::new(
                CharacterConfig::shonen_hero("kaito", "Kaito"),
                Vec2::new(640.0, 576.0),
                1.0,
                576.0,
            );
            ch.set_action(action);
            for _ in 0..30 {
                ch.step_physics(1.0 / 60.0);
            }
            let head = ch.pose.head;
            let mut pixmap = Pixmap::new(1280, 720).unwrap();
            render_frame(
                &mut pixmap,
                1280.0,
                720.0,
                576.0,
                2.0,
                &Camera::default(),
                &[ch],
                &FxSystem::new(3),
                None,
            );
            (pixmap, head)
        };
        let (idle, head) = render(Action::Idle);
        // Íris azul nos DOIS olhos (perto e longe do rosto 3/4).
        let count_iris = |cx: f32| {
            let mut n = 0;
            for y in (head.y as i32 - 10)..(head.y as i32 + 10) {
                for x in (cx as i32 - 8)..(cx as i32 + 8) {
                    let px = idle.pixel(x as u32, y as u32).unwrap();
                    if px.blue() > 150 && (px.blue() as i32) > (px.red() as i32) + 60 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(count_iris(head.x + 12.0) > 12, "olho perto sem íris");
        assert!(
            count_iris(head.x - 10.0) > 6,
            "olho longe sem íris (rosto de um olho só?)"
        );
        // Expressão muda pixels do rosto (Wave feliz x Punch determinado).
        let (wave, _) = render(Action::Wave);
        let (punch, _) = render(Action::Punch);
        let mut diff = 0;
        for y in (head.y as u32 - 30)..(head.y as u32 + 34) {
            for x in (head.x as u32 - 36)..(head.x as u32 + 40) {
                if wave.pixel(x, y) != punch.pixel(x, y) {
                    diff += 1;
                }
            }
        }
        assert!(diff > 60, "expressões quase iguais no rosto: {diff} px");
    }

    #[test]
    fn test_barra_de_hp_e_ko_mudam_o_frame() {
        assert_eq!(expression_for(Action::KnockedOut), Expression::Hurt);
        let render = |hurt: bool| {
            let mut ch = CharacterState::new(
                CharacterConfig::shonen_hero("kaito", "Kaito"),
                Vec2::new(640.0, 576.0),
                1.0,
                576.0,
            );
            if hurt {
                ch.apply_damage(55.0, Vec2::ZERO);
                ch.set_action(Action::Idle);
            }
            for _ in 0..20 {
                ch.step_physics(1.0 / 60.0);
            }
            let head = ch.pose.head;
            let mut pixmap = Pixmap::new(1280, 720).unwrap();
            render_frame(
                &mut pixmap,
                1280.0,
                720.0,
                576.0,
                2.0,
                &Camera::default(),
                &[ch],
                &FxSystem::new(3),
                None,
            );
            (pixmap, head)
        };
        let (full, head) = render(false);
        let (hurt, _) = render(true);
        // Barra amarela/vermelha acima da cabeça só quando machucado.
        let count_bar = |pm: &Pixmap| {
            let mut n = 0;
            for y in (head.y as i32 - 66)..(head.y as i32 - 44) {
                for x in (head.x as i32 - 52)..(head.x as i32 + 52) {
                    let px = pm.pixel(x as u32, y as u32).unwrap();
                    if px.red() > 170 && px.green() > 120 && px.blue() < 110 {
                        n += 1;
                    }
                }
            }
            n
        };
        assert!(
            count_bar(&hurt) > 120,
            "sem barra de HP: {} px",
            count_bar(&hurt)
        );
        assert!(
            count_bar(&full) < 60,
            "barra apareceu com HP cheio: {} px",
            count_bar(&full)
        );
    }

    #[test]
    fn test_profundidade_fundo_menor_que_frente() {
        let area = |depth: f32| {
            let mut ch = CharacterState::new(
                CharacterConfig::shonen_hero("kaito", "Kaito"),
                Vec2::new(640.0, 576.0),
                1.0,
                576.0,
            );
            ch.depth = depth;
            ch.depth_target = depth;
            for _ in 0..20 {
                ch.step_physics(1.0 / 60.0);
            }
            let mut pixmap = Pixmap::new(1280, 720).unwrap();
            draw_character_depth(&mut pixmap, &ch, Vec2::ZERO, 1.0, false);
            pixmap.data().chunks(4).filter(|px| px[3] > 40).count()
        };
        let (back, mid, front) = (area(0.05), area(0.5), area(0.95));
        assert!(
            back < mid && mid < front,
            "área por plano: fundo {back} meio {mid} frente {front}"
        );
        assert!(
            front > back * 2,
            "frente bem maior que fundo: {front} x {back}"
        );
    }
}
