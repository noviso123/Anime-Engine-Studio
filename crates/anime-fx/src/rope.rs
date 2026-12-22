//! Cordas, correntes e plataformas móveis/quebráveis (P9/P8 do
//! mapa de física): corda e corrente Verlet com colisão no chão
//! e nas plataformas, peso na ponta que balança como pêndulo de
//! verdade (período sai do comprimento), vento empurrando,
//! integridade própria — golpe/explosão/corte rompe e o peso
//! despenca. Plataforma móvel horizontal/vertical carrega quem
//! está em cima (o render injeta `support_y`/`support_vel` no
//! rig), racha sob carga/golpe e quebra caindo em pedaços.
//! Determinístico: subpassos fixos de 240 Hz, qualquer fps dá a
//! mesma trajetória; seek para trás reconstrói.

use anime_core::{Color, Vec2};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RopeKind {
    /// Fibra: leve, balança fácil, corta com golpe forte.
    Rope,
    /// Elos de metal: pesada, quase não estica, aguenta muito.
    Chain,
}

impl RopeKind {
    /// Dano para romper (integridade 1): corrente aguenta ~3×.
    fn toughness(self) -> f32 {
        match self {
            RopeKind::Rope => 0.55,
            RopeKind::Chain => 1.7,
        }
    }
    /// Quanto o vento carrega (corda leve voa, corrente não).
    fn wind_factor(self) -> f32 {
        match self {
            RopeKind::Rope => 0.5,
            RopeKind::Chain => 0.18,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Rope {
    pub kind: RopeKind,
    /// Ponto de ancoragem (viga/poste no alto).
    pub anchor: Vec2,
    pub points: Vec<Vec2>,
    prev: Vec<Vec2>,
    pub seg_len: f32,
    /// 1 inteira; cai com dano, 0 rompe e cai no chão.
    pub integrity: f32,
    pub broken: bool,
    /// Massa do peso na ponta (bola de ferro/caixa pendurada).
    pub weight_mass: f32,
    /// Velocidade do peso (px/s), para impacto em quem estiver
    /// no caminho do balanço.
    pub weight_vel: Vec2,
    pub hit_cooldown: f32,
    pub seed: u32,
}

impl Rope {
    pub fn end(&self) -> Vec2 {
        *self.points.last().unwrap_or(&self.anchor)
    }
    pub fn length(&self) -> f32 {
        self.seg_len * (self.points.len().saturating_sub(1)) as f32
    }
}

#[derive(Debug, Clone)]
pub struct Platform {
    /// Centro atual (topo em `pos.y - half_h`).
    pub pos: Vec2,
    pub home: Vec2,
    pub half_w: f32,
    pub half_h: f32,
    /// Amplitude do vai-e-vem em px (0 = parada).
    pub range: f32,
    /// Velocidade máxima do vai-e-vem em px/s.
    pub speed: f32,
    pub vertical: bool,
    pub phase: f32,
    /// Velocidade atual (quem está em cima é carregado por ela).
    pub vel: Vec2,
    /// 1 inteira; carga/golpe/explosão racham, 0 quebra e cai.
    pub integrity: f32,
    pub broken: bool,
    fall_vel: f32,
    pub angle: f32,
    ang_vel: f32,
    pub load_time: f32,
    pub seed: u32,
}

impl Platform {
    pub fn top_y(&self) -> f32 {
        self.pos.y - self.half_h
    }
    pub fn contains_x(&self, x: f32) -> bool {
        (x - self.pos.x).abs() <= self.half_w
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RopeReport {
    pub damage: f32,
    pub rope_cut: bool,
    pub platform_broken: bool,
    pub pos: Option<Vec2>,
}

impl RopeReport {
    pub fn any(&self) -> bool {
        self.damage > 0.01 || self.rope_cut || self.platform_broken
    }
}

#[derive(Debug, Clone)]
pub struct RopeWorld {
    pub width: f32,
    pub ground_y: f32,
    pub scale: f32,
    pub ropes: Vec<Rope>,
    pub platforms: Vec<Platform>,
    /// Gravidade do lugar (1 rua, 0,16 Lua, ~0 espaço).
    pub gravity_scale: f32,
    pub wind_x: f32,
    pub time: f32,
    next_seed: u32,
}

const MAX_ROPES: usize = 6;
const MAX_PLATFORMS: usize = 4;

impl RopeWorld {
    pub fn new(width: f32, ground_y: f32, scale: f32) -> Self {
        Self {
            width,
            ground_y,
            scale,
            ropes: Vec::new(),
            platforms: Vec::new(),
            gravity_scale: 1.0,
            wind_x: 0.0,
            time: 0.0,
            next_seed: 0,
        }
    }

    /// Pendura corda/corrente em `anchor` com `length` px e um
    /// peso na ponta. Nasce pendurada reta, pronta para balançar.
    pub fn spawn_rope(&mut self, kind: RopeKind, anchor: Vec2, length: f32, weight_mass: f32) {
        if self.ropes.len() >= MAX_ROPES {
            self.ropes.remove(0);
        }
        let s = self.scale;
        let length = length.clamp(80.0 * s, 560.0 * s);
        let segs = ((length / (26.0 * s)).round() as usize).clamp(4, 22);
        let seg_len = length / segs as f32;
        let points: Vec<Vec2> = (0..=segs)
            .map(|i| anchor + Vec2::new(0.0, seg_len * i as f32))
            .collect();
        let seed = self.next_seed;
        self.next_seed += 1;
        self.ropes.push(Rope {
            kind,
            anchor,
            prev: points.clone(),
            points,
            seg_len,
            integrity: 1.0,
            broken: false,
            weight_mass: weight_mass.clamp(1.0, 80.0),
            weight_vel: Vec2::ZERO,
            hit_cooldown: 0.0,
            seed,
        });
    }

    /// Plataforma de madeira/metal em `center`, vai-e-vem de
    /// `range` px (horizontal ou vertical) a até `speed` px/s.
    pub fn spawn_platform(
        &mut self,
        center: Vec2,
        width: f32,
        range: f32,
        speed: f32,
        vertical: bool,
    ) {
        if self.platforms.len() >= MAX_PLATFORMS {
            self.platforms.remove(0);
        }
        let s = self.scale;
        let seed = self.next_seed;
        self.next_seed += 1;
        self.platforms.push(Platform {
            pos: center,
            home: center,
            half_w: (width.clamp(120.0 * s, 520.0 * s)) * 0.5,
            half_h: 13.0 * s,
            range: range.clamp(0.0, 420.0 * s),
            speed: speed.clamp(0.0, 420.0 * s),
            vertical,
            phase: 0.0,
            vel: Vec2::ZERO,
            integrity: 1.0,
            broken: false,
            fall_vel: 0.0,
            angle: 0.0,
            ang_vel: 0.0,
            load_time: 0.0,
            seed,
        });
    }

    pub fn clear(&mut self) {
        self.ropes.clear();
        self.platforms.clear();
    }

    /// Empurra a ponta da corda mais perto de `near` (balanço):
    /// impulso horizontal `force` (sinal = direção).
    pub fn swing_nearest(&mut self, near: Vec2, force: f32) -> bool {
        let Some(rope) = self.ropes.iter_mut().filter(|r| !r.broken).min_by(|a, b| {
            a.end()
                .distance(near)
                .partial_cmp(&b.end().distance(near))
                .unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            return false;
        };
        // Peso maior balança menos com a mesma força.
        let kick = (force * 260.0 * self.scale / (1.0 + rope.weight_mass / 26.0))
            .clamp(-620.0 * self.scale, 620.0 * self.scale);
        let n = rope.points.len();
        for (i, p) in rope.prev.iter_mut().enumerate() {
            // Mais impulso perto da ponta, nada na âncora.
            let f = (i as f32 / (n - 1).max(1) as f32).powf(1.6);
            p.x -= kick * f / 240.0;
        }
        true
    }

    /// Corta a corda mais perto de `near`: ela despenca com o
    /// peso e fica no chão. Corrente também corta (é o evento
    /// explícito), mas golpe comum quase não fere corrente.
    pub fn cut_nearest(&mut self, near: Vec2) -> RopeReport {
        let mut report = RopeReport::default();
        if let Some(rope) = self.ropes.iter_mut().filter(|r| !r.broken).min_by(|a, b| {
            a.end()
                .distance(near)
                .partial_cmp(&b.end().distance(near))
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
            rope.broken = true;
            rope.integrity = 0.0;
            report.rope_cut = true;
            report.damage = 1.0;
            report.pos = Some(rope.end());
        }
        report
    }

    /// Quebra a plataforma mais perto de `near` (cai girando).
    pub fn break_platform_nearest(&mut self, near: Vec2) -> RopeReport {
        let mut report = RopeReport::default();
        if let Some(p) = self
            .platforms
            .iter_mut()
            .filter(|p| !p.broken)
            .min_by(|a, b| {
                a.pos
                    .distance(near)
                    .partial_cmp(&b.pos.distance(near))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        {
            p.broken = true;
            p.integrity = 0.0;
            p.ang_vel = if near.x < p.pos.x { -1.1 } else { 1.1 };
            report.platform_broken = true;
            report.damage = 1.0;
            report.pos = Some(p.pos);
        }
        report
    }

    /// Golpe (soco/chute) num ponto: corda perto do membro
    /// balança e fere; plataforma perto racha.
    pub fn apply_impact(&mut self, pos: Vec2, force: f32, dir: f32) -> RopeReport {
        let mut report = RopeReport::default();
        let s = self.scale;
        for rope in &mut self.ropes {
            if rope.broken {
                continue;
            }
            // Distância do golpe ao segmento mais próximo.
            let mut best = f32::MAX;
            for w in rope.points.windows(2) {
                let mid = (w[0] + w[1]) * 0.5;
                best = best.min(mid.distance(pos));
            }
            if best < 95.0 * s {
                let dmg = force * 0.42 / rope.kind.toughness();
                rope.integrity -= dmg;
                report.damage += dmg;
                report.pos = Some(pos);
                // O golpe também empurra o balanço.
                let kick = dir * force * 190.0 * s / (1.0 + rope.weight_mass / 26.0);
                let n = rope.points.len();
                for (i, p) in rope.prev.iter_mut().enumerate() {
                    let f = (i as f32 / (n - 1).max(1) as f32).powf(1.6);
                    p.x -= kick * f / 240.0;
                }
                if rope.integrity <= 0.0 {
                    rope.broken = true;
                    rope.integrity = 0.0;
                    report.rope_cut = true;
                }
            }
        }
        for p in &mut self.platforms {
            if p.broken {
                continue;
            }
            let dx = (pos.x - p.pos.x).abs() - p.half_w;
            let dy = (pos.y - p.pos.y).abs() - p.half_h;
            if dx < 70.0 * s && dy < 90.0 * s {
                let dmg = force * 0.30;
                p.integrity -= dmg;
                report.damage += dmg;
                report.pos = Some(p.pos);
                if p.integrity <= 0.0 {
                    p.broken = true;
                    p.integrity = 0.0;
                    p.ang_vel = dir * 1.2;
                    report.platform_broken = true;
                }
            }
        }
        report
    }

    /// Onda de explosão: balança cordas (e rompe as fracas perto
    /// do centro), racha/quebra plataformas no raio.
    pub fn apply_blast(&mut self, center: Vec2, radius: f32, force: f32) -> RopeReport {
        let mut report = RopeReport::default();
        for rope in &mut self.ropes {
            if rope.broken {
                continue;
            }
            let end = rope.end();
            let dist = end.distance(center);
            if dist < radius {
                let falloff = 1.0 - dist / radius;
                let dmg = force * 0.34 * falloff / rope.kind.toughness();
                rope.integrity -= dmg;
                report.damage += dmg;
                let dir = (end - center).normalized();
                let kick =
                    dir * (force * 340.0 * falloff * self.scale / (1.0 + rope.weight_mass / 26.0));
                let n = rope.points.len();
                for (i, p) in rope.prev.iter_mut().enumerate() {
                    let f = (i as f32 / (n - 1).max(1) as f32).powf(1.4);
                    *p -= kick * (f / 240.0);
                }
                if rope.integrity <= 0.0 {
                    rope.broken = true;
                    rope.integrity = 0.0;
                    report.rope_cut = true;
                    report.pos = Some(end);
                }
            }
        }
        for p in &mut self.platforms {
            if p.broken {
                continue;
            }
            let dist = p.pos.distance(center);
            if dist < radius {
                let falloff = 1.0 - dist / radius;
                let dmg = force * 0.42 * falloff;
                p.integrity -= dmg;
                report.damage += dmg;
                if p.integrity <= 0.0 {
                    p.broken = true;
                    p.integrity = 0.0;
                    p.ang_vel = if center.x < p.pos.x { 1.4 } else { -1.4 };
                    report.platform_broken = true;
                    report.pos = Some(p.pos);
                }
            }
        }
        report
    }

    /// Plataforma que sustenta pés em `x`/`feet_y` (pousando ou
    /// em cima): devolve (topo, velocidade) para o rig.
    pub fn support_at(&self, x: f32, feet_y: f32, vel_y: f32) -> Option<(f32, Vec2)> {
        self.platforms
            .iter()
            .filter(|p| !p.broken && p.contains_x(x))
            .filter(|p| {
                let top = p.top_y();
                // Em cima ou caindo sobre ela; subindo de baixo
                // atravessa (pula através da plataforma).
                feet_y <= top + 16.0 * self.scale
                    && feet_y >= top - 90.0 * self.scale
                    && vel_y >= -60.0 * self.scale
            })
            .min_by(|a, b| {
                (a.top_y() - feet_y)
                    .abs()
                    .partial_cmp(&(b.top_y() - feet_y).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|p| (p.top_y(), p.vel))
    }

    /// Carga de quem está em cima: plataforma fraca racha com o
    /// tempo sob peso e acaba quebrando (quem estava cai).
    pub fn load_platform_at(&mut self, x: f32, feet_y: f32, dt: f32) -> bool {
        let mut broke = false;
        for p in &mut self.platforms {
            if p.broken || !p.contains_x(x) || (feet_y - p.top_y()).abs() > 6.0 * self.scale {
                continue;
            }
            p.load_time += dt;
            // Só racha depois de um tempo de carga contínua, e
            // devagar: dá para atravessar, não para morar em cima
            // de plataforma já ferida.
            if p.load_time > 3.0 {
                p.integrity -= dt * 0.012;
                if p.integrity <= 0.0 {
                    p.integrity = 0.0;
                    p.broken = true;
                    p.ang_vel = 0.9;
                    broke = true;
                }
            }
        }
        broke
    }

    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        self.time += dt;
        // Plataformas: vai-e-vem senoidal (velocidade máxima no
        // meio, freia nas pontas) ou queda girando se quebrada.
        for p in &mut self.platforms {
            if p.broken {
                p.fall_vel = (p.fall_vel + 1500.0 * self.gravity_scale * dt).min(1300.0);
                p.pos.y += p.fall_vel * dt;
                p.angle += p.ang_vel * dt;
                p.vel = Vec2::new(0.0, p.fall_vel);
                if p.pos.y > self.ground_y - p.half_h {
                    p.pos.y = self.ground_y - p.half_h;
                    p.fall_vel = 0.0;
                    p.ang_vel *= 0.4;
                    p.angle *= (-6.0 * dt).exp();
                    p.vel = Vec2::ZERO;
                }
                continue;
            }
            if p.range > 1.0 && p.speed > 1.0 {
                let omega = p.speed / p.range; // v_max = range*omega
                p.phase += omega * dt;
                let offset = p.range * p.phase.sin();
                let vel_mag = p.speed * p.phase.cos();
                if p.vertical {
                    p.pos = Vec2::new(p.home.x, p.home.y + offset);
                    p.vel = Vec2::new(0.0, vel_mag);
                } else {
                    p.pos = Vec2::new(p.home.x + offset, p.home.y);
                    p.vel = Vec2::new(vel_mag, 0.0);
                }
            } else {
                p.pos = p.home;
                p.vel = Vec2::ZERO;
            }
            // Sem carga recente, a rachadura de carga alivia.
            p.load_time = (p.load_time - dt * 0.5).max(0.0);
        }

        // Cordas: Verlet em subpassos fixos (determinístico em
        // qualquer fps), restrições de distância iteradas.
        let sub = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 40);
        let h = dt / sub as f32;
        let gravity = 1500.0 * self.scale * self.gravity_scale.clamp(0.0, 2.0);
        for _ in 0..sub {
            for rope in &mut self.ropes {
                rope.hit_cooldown = (rope.hit_cooldown - h).max(0.0);
                let wind = self.wind_x
                    * rope.kind.wind_factor()
                    * (1.0 + 0.35 * (self.time * 1.7 + rope.seed as f32).sin());
                let damping = match rope.kind {
                    RopeKind::Rope => 0.999,
                    RopeKind::Chain => 0.998,
                };
                let n = rope.points.len();
                for i in 0..n {
                    if i == 0 && !rope.broken {
                        rope.points[0] = rope.anchor;
                        rope.prev[0] = rope.anchor;
                        continue;
                    }
                    let pos = rope.points[i];
                    let mut vel = (pos - rope.prev[i]) * damping;
                    // Ponta com peso: inércia maior, vento mexe menos.
                    let mass_f = if i == n - 1 {
                        1.0 / (1.0 + rope.weight_mass / 30.0)
                    } else {
                        1.0
                    };
                    vel.x += wind * mass_f * h * h;
                    vel.y += gravity * h * h;
                    rope.prev[i] = pos;
                    rope.points[i] = pos + vel;
                }
                // Restrições: vários passes para a corda não
                // esticar como elástico sob o peso.
                for _ in 0..14 {
                    if !rope.broken {
                        rope.points[0] = rope.anchor;
                    }
                    for i in 0..n - 1 {
                        let a = rope.points[i];
                        let b = rope.points[i + 1];
                        let delta = b - a;
                        let dist = delta.length().max(1e-5);
                        let diff = (dist - rope.seg_len) / dist;
                        let a_pinned = i == 0 && !rope.broken;
                        // Ponta pesada move menos que o elo anterior.
                        let wb = if i + 1 == n - 1 {
                            1.0 / (1.0 + rope.weight_mass / 18.0)
                        } else {
                            0.5
                        };
                        let wa = if a_pinned { 0.0 } else { 1.0 - wb };
                        let total = wa + wb;
                        if total <= 0.0 {
                            continue;
                        }
                        rope.points[i] += delta * (diff * wa / total);
                        rope.points[i + 1] -= delta * (diff * wb / total);
                    }
                    // Colisão com chão e plataformas (a corda
                    // pousa e se enrola, não atravessa).
                    for i in 0..n {
                        if i == 0 && !rope.broken {
                            continue;
                        }
                        let floor = if i == n - 1 {
                            self.ground_y - 26.0 * self.scale
                        } else {
                            self.ground_y - 4.0 * self.scale
                        };
                        if rope.points[i].y > floor {
                            rope.points[i].y = floor;
                            // Atrito do chão: escorrega pouco.
                            rope.prev[i].x += (rope.points[i].x - rope.prev[i].x) * 0.55;
                        }
                        for p in &self.platforms {
                            if p.broken {
                                continue;
                            }
                            // Só pousa quem vem de cima numa
                            // faixa fina: ponto fundo dentro da
                            // plataforma não é teleportado para
                            // o topo (isso injetava energia e a
                            // corda voava em volta da âncora).
                            let top = p.top_y() - 4.0 * self.scale;
                            if p.contains_x(rope.points[i].x)
                                && rope.prev[i].y <= top + 2.0 * self.scale
                                && rope.points[i].y > top
                                && rope.points[i].y < top + 20.0 * self.scale
                            {
                                rope.points[i].y = top;
                            }
                        }
                    }
                }
                let end = rope.end();
                rope.weight_vel = (end - rope.prev[n - 1]) * (1.0 / h.max(1e-5));
            }
        }
    }
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a));
    p.anti_alias = true;
    p
}

fn poly(pixmap: &mut Pixmap, pts: &[Vec2], fill: Color, outline: Option<(f32, Color)>) {
    if pts.len() < 2 {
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
        if let Some((w, oc)) = outline {
            let stroke = Stroke {
                width: w,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &paint(oc), &stroke, Transform::identity(), None);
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
            line_cap: tiny_skia::LineCap::Round,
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
    if let Some(path) = PathBuilder::from_circle(center.x, center.y, radius.max(0.5)) {
        pixmap.fill_path(
            &path,
            &paint(fill),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if let Some((w, oc)) = outline {
            let stroke = Stroke {
                width: w,
                ..Stroke::default()
            };
            pixmap.stroke_path(&path, &paint(oc), &stroke, Transform::identity(), None);
        }
    }
}

/// Plataformas atrás dos personagens (quem está em cima fica
/// visível inteiro), com trilho do vai-e-vem, tábuas, ferragens
/// e rachaduras conforme a integridade.
pub fn draw_platforms(pixmap: &mut Pixmap, world: &RopeWorld, offset: Vec2, time: f32) {
    let s = world.scale;
    let ink = Color::rgb(26, 20, 16);
    for p in &world.platforms {
        // Trilho fantasma do caminho (só plataforma viva móvel).
        if !p.broken && p.range > 1.0 {
            let (a, b) = if p.vertical {
                (
                    Vec2::new(p.home.x, p.home.y - p.range) + offset,
                    Vec2::new(p.home.x, p.home.y + p.range) + offset,
                )
            } else {
                (
                    Vec2::new(p.home.x - p.range, p.home.y) + offset,
                    Vec2::new(p.home.x + p.range, p.home.y) + offset,
                )
            };
            line(pixmap, a, b, 3.0 * s, Color::rgba(180, 200, 225, 70));
            circle(pixmap, a, 5.0 * s, Color::rgba(180, 200, 225, 90), None);
            circle(pixmap, b, 5.0 * s, Color::rgba(180, 200, 225, 90), None);
        }
        // Sombra no chão.
        let h_above = (world.ground_y - p.pos.y).max(0.0);
        let shrink = (1.0 - h_above / (1000.0 * s)).clamp(0.4, 1.0);
        let shadow_c = Vec2::new(p.pos.x + offset.x, world.ground_y + offset.y - 3.0 * s);
        let rx = p.half_w * shrink;
        let pts: Vec<Vec2> = (0..16)
            .map(|i| {
                let t = i as f32 / 16.0 * std::f32::consts::TAU;
                shadow_c + Vec2::new(t.cos() * rx, t.sin() * rx * 0.10)
            })
            .collect();
        poly(
            pixmap,
            &pts,
            Color::rgba(8, 10, 18, (85.0 * shrink) as u8),
            None,
        );

        let center = p.pos + offset;
        let (sin_a, cos_a) = p.angle.sin_cos();
        let local =
            |x: f32, y: f32| center + Vec2::new(x * cos_a - y * sin_a, x * sin_a + y * cos_a) * s;
        let hw = p.half_w / s;
        let hh = p.half_h / s;
        // Vigas de sustentação laterais (cabos até o alto).
        if !p.broken {
            for sx in [-0.82, 0.82] {
                let base = local(sx * hw, -hh);
                line(
                    pixmap,
                    base,
                    base + Vec2::new(0.0, -150.0 * s),
                    3.0 * s,
                    Color::rgba(70, 76, 92, 200),
                );
                circle(
                    pixmap,
                    base,
                    4.5 * s,
                    Color::rgb(120, 128, 148),
                    Some((1.5 * s, ink)),
                );
            }
        }
        // Tábuas do tampo com tons alternados e junta escura.
        let planks = 6;
        for i in 0..planks {
            let x0 = -hw + (2.0 * hw) * i as f32 / planks as f32;
            let x1 = -hw + (2.0 * hw) * (i + 1) as f32 / planks as f32;
            let tone = if i % 2 == 0 {
                (178, 128, 70)
            } else {
                (164, 114, 58)
            };
            let wood = Color::rgb(tone.0, tone.1, tone.2);
            poly(
                pixmap,
                &[
                    local(x0, -hh),
                    local(x1, -hh),
                    local(x1, hh * 0.35),
                    local(x0, hh * 0.35),
                ],
                wood,
                Some((1.6 * s, ink)),
            );
            // Veio da madeira.
            line(
                pixmap,
                local(x0 + 6.0, -hh * 0.35),
                local(x1 - 6.0, -hh * 0.15),
                1.4 * s,
                wood.darken(0.74),
            );
        }
        // Estrutura de metal embaixo + parafusos.
        poly(
            pixmap,
            &[
                local(-hw, hh * 0.35),
                local(hw, hh * 0.35),
                local(hw * 0.94, hh),
                local(-hw * 0.94, hh),
            ],
            Color::rgb(88, 96, 116),
            Some((2.2 * s, ink)),
        );
        for fx in [-0.8, -0.4, 0.0, 0.4, 0.8] {
            circle(
                pixmap,
                local(fx * hw, hh * 0.68),
                3.2 * s,
                Color::rgb(168, 178, 198),
                Some((1.2 * s, ink)),
            );
        }
        // Faixa de aviso nas pontas.
        for sx in [-1.0, 1.0] {
            poly(
                pixmap,
                &[
                    local(sx * hw, -hh),
                    local(sx * (hw - 16.0), -hh),
                    local(sx * (hw - 16.0), hh * 0.35),
                    local(sx * hw, hh * 0.35),
                ],
                Color::rgb(240, 190, 40),
                Some((1.6 * s, ink)),
            );
        }
        // Rachaduras conforme o dano (e tremida se quase quebrando).
        if p.integrity < 0.85 {
            let crack = Color::rgba(30, 20, 12, 220);
            let n = ((1.0 - p.integrity) * 7.0) as usize + 1;
            for i in 0..n {
                let fx = -0.75
                    + 1.5 * (i as f32 / n.max(1) as f32)
                    + 0.12 * ((p.seed * 7 + i as u32 * 13) % 5) as f32 / 5.0;
                let top = local(fx * hw, -hh);
                let mid = local(fx * hw + 9.0, 0.0);
                let bot = local(fx * hw - 5.0, hh);
                line(pixmap, top, mid, 2.0 * s, crack);
                line(pixmap, mid, bot, 1.6 * s, crack);
            }
            if p.integrity < 0.35 && !p.broken {
                // Poeirinha caindo da plataforma condenada.
                let drop_x =
                    center.x + ((time * 37.0 + p.seed as f32 * 91.0) % (2.0 * p.half_w)) - p.half_w;
                circle(
                    pixmap,
                    Vec2::new(drop_x, center.y + p.half_h + 14.0 * s),
                    2.4 * s,
                    Color::rgba(190, 165, 130, 160),
                    None,
                );
            }
        }
    }
}

/// Cordas/correntes na frente dos personagens: âncora com
/// polia, fibra torcida ou elos alternados, peso de ferro na
/// ponta com brilho e sombra no chão.
pub fn draw_ropes(pixmap: &mut Pixmap, world: &RopeWorld, offset: Vec2, _time: f32) {
    let s = world.scale;
    let ink = Color::rgb(24, 18, 14);
    for rope in &world.ropes {
        // Sombra do peso no chão.
        let end = rope.end();
        let h_above = (world.ground_y - end.y).max(0.0);
        let shrink = (1.0 - h_above / (900.0 * s)).clamp(0.35, 1.0);
        let shadow_c = Vec2::new(end.x + offset.x, world.ground_y + offset.y - 3.0 * s);
        let rx = 34.0 * s * shrink;
        let pts: Vec<Vec2> = (0..14)
            .map(|i| {
                let t = i as f32 / 14.0 * std::f32::consts::TAU;
                shadow_c + Vec2::new(t.cos() * rx, t.sin() * rx * 0.16)
            })
            .collect();
        poly(
            pixmap,
            &pts,
            Color::rgba(8, 10, 18, (90.0 * shrink) as u8),
            None,
        );

        // Viga/âncora no alto (só enquanto pendurada).
        if !rope.broken {
            let a = rope.anchor + offset;
            poly(
                pixmap,
                &[
                    a + Vec2::new(-64.0, -20.0) * s,
                    a + Vec2::new(64.0, -20.0) * s,
                    a + Vec2::new(64.0, -4.0) * s,
                    a + Vec2::new(-64.0, -4.0) * s,
                ],
                Color::rgb(96, 68, 44),
                Some((2.4 * s, ink)),
            );
            line(
                pixmap,
                a + Vec2::new(-64.0, -12.0) * s,
                a + Vec2::new(64.0, -12.0) * s,
                1.6 * s,
                Color::rgb(72, 50, 32),
            );
            // Polia.
            circle(
                pixmap,
                a,
                11.0 * s,
                Color::rgb(120, 128, 148),
                Some((2.4 * s, ink)),
            );
            circle(pixmap, a, 4.0 * s, Color::rgb(60, 66, 82), None);
        }

        // Corpo da corda/corrente.
        match rope.kind {
            RopeKind::Rope => {
                // Fibra: traço grosso escuro + torção clara
                // alternando por segmento, fiapos se ferida.
                for (i, w) in rope.points.windows(2).enumerate() {
                    let a = w[0] + offset;
                    let b = w[1] + offset;
                    line(pixmap, a, b, 7.0 * s, Color::rgb(112, 82, 48));
                    let tone = if i % 2 == 0 {
                        Color::rgb(196, 158, 96)
                    } else {
                        Color::rgb(168, 128, 72)
                    };
                    line(pixmap, a, b, 4.2 * s, tone);
                }
                if rope.integrity < 0.6 && !rope.broken {
                    // Fiapos soltando no meio.
                    let mid = rope.points[rope.points.len() / 2] + offset;
                    for k in 0..5 {
                        let ang = (k as f32 - 2.0) * 0.5;
                        line(
                            pixmap,
                            mid,
                            mid + Vec2::new(ang.sin() * 16.0, 12.0) * s,
                            1.6 * s,
                            Color::rgb(210, 178, 116),
                        );
                    }
                }
            }
            RopeKind::Chain => {
                // Elos alternando orientação (de frente/de lado).
                for (i, w) in rope.points.windows(2).enumerate() {
                    let a = w[0] + offset;
                    let b = w[1] + offset;
                    let mid = (a + b) * 0.5;
                    let dir = (b - a).normalized();
                    let perp = Vec2::new(-dir.y, dir.x);
                    let half_len = rope.seg_len * 0.52;
                    if i % 2 == 0 {
                        // Elo de frente: anel largo.
                        let pts: Vec<Vec2> = (0..12)
                            .map(|k| {
                                let t = k as f32 / 12.0 * std::f32::consts::TAU;
                                mid + dir * (t.cos() * half_len) + perp * (t.sin() * 7.5 * s)
                            })
                            .collect();
                        poly(
                            pixmap,
                            &pts,
                            Color::rgba(0, 0, 0, 0),
                            Some((3.4 * s, Color::rgb(150, 160, 182))),
                        );
                    } else {
                        line(pixmap, a, b, 5.0 * s, Color::rgb(104, 114, 136));
                        line(pixmap, a, b, 2.0 * s, Color::rgb(196, 206, 226));
                    }
                }
            }
        }

        // Peso na ponta: bola de ferro com argola, número de
        // massa implícito no tamanho e brilho cel.
        let c = end + offset;
        let r = (20.0 + rope.weight_mass * 0.45).clamp(22.0, 44.0) * s;
        // Argola ligando corda e peso.
        circle(
            pixmap,
            c + Vec2::new(0.0, -r - 4.0 * s),
            7.0 * s,
            Color::rgba(0, 0, 0, 0),
            Some((3.0 * s, Color::rgb(120, 128, 148))),
        );
        circle(pixmap, c, r, Color::rgb(52, 58, 74), Some((3.0 * s, ink)));
        // Sombra cel inferior + brilho superior.
        circle(
            pixmap,
            c + Vec2::new(r * 0.22, r * 0.30),
            r * 0.78,
            Color::rgba(20, 24, 36, 120),
            None,
        );
        circle(
            pixmap,
            c + Vec2::new(-r * 0.34, -r * 0.40),
            r * 0.30,
            Color::rgba(235, 242, 255, 200),
            None,
        );
        circle(
            pixmap,
            c + Vec2::new(-r * 0.12, -r * 0.58),
            r * 0.13,
            Color::rgba(255, 255, 255, 230),
            None,
        );
        // Faixa pintada (amarela na corda, vermelha na corrente).
        let band = match rope.kind {
            RopeKind::Rope => Color::rgb(240, 190, 40),
            RopeKind::Chain => Color::rgb(220, 60, 50),
        };
        line(
            pixmap,
            c + Vec2::new(-r * 0.92, r * 0.18),
            c + Vec2::new(r * 0.92, r * 0.18),
            5.0 * s,
            band,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> RopeWorld {
        RopeWorld::new(1280.0, 590.0, 1.0)
    }

    #[test]
    fn pendulo_balanca_e_periodo_cresce_com_comprimento() {
        // Pêndulo curto oscila mais rápido que o longo: conta
        // cruzamentos do centro em 6 s.
        let crossings = |length: f32| {
            let mut w = world();
            w.spawn_rope(RopeKind::Rope, Vec2::new(640.0, 90.0), length, 10.0);
            w.swing_nearest(Vec2::new(640.0, 400.0), 2.2);
            let mut count = 0;
            let mut last_sign = 0.0_f32;
            for _ in 0..(6 * 60) {
                w.step(1.0 / 60.0);
                let dx = w.ropes[0].end().x - 640.0;
                if dx.abs() > 12.0 {
                    if last_sign != 0.0 && dx.signum() != last_sign {
                        count += 1;
                    }
                    last_sign = dx.signum();
                }
            }
            count
        };
        let short = crossings(180.0);
        let long = crossings(460.0);
        assert!(short >= 4, "curto oscila: {short}");
        assert!(
            long >= 2 && long < short,
            "longo mais lento: {long} < {short}"
        );
    }

    #[test]
    fn corda_nao_estica_sob_peso_e_peso_maior_balanca_menos() {
        let mut w = world();
        w.spawn_rope(RopeKind::Chain, Vec2::new(400.0, 80.0), 340.0, 60.0);
        for _ in 0..240 {
            w.step(1.0 / 60.0);
        }
        let rope = &w.ropes[0];
        let stretched: f32 = rope.points.windows(2).map(|p| p[0].distance(p[1])).sum();
        assert!(
            (stretched - rope.length()).abs() < rope.length() * 0.04,
            "esticou demais: {stretched} vs {}",
            rope.length()
        );
        // Mesma força: peso leve voa mais longe que o pesado.
        let reach = |mass: f32| {
            let mut w = world();
            w.spawn_rope(RopeKind::Rope, Vec2::new(640.0, 90.0), 320.0, mass);
            w.swing_nearest(Vec2::new(640.0, 410.0), 3.0);
            let mut max_dx = 0.0_f32;
            for _ in 0..180 {
                w.step(1.0 / 60.0);
                max_dx = max_dx.max((w.ropes[0].end().x - 640.0).abs());
            }
            max_dx
        };
        assert!(reach(4.0) > reach(70.0) * 1.25);
    }

    #[test]
    fn corte_derruba_peso_no_chao_e_corrente_aguenta_golpe() {
        let mut w = world();
        w.spawn_rope(RopeKind::Rope, Vec2::new(400.0, 90.0), 300.0, 20.0);
        w.spawn_rope(RopeKind::Chain, Vec2::new(880.0, 90.0), 300.0, 20.0);
        // Chute na corrente: fere pouco, não rompe.
        let report = w.apply_impact(Vec2::new(880.0, 260.0), 0.9, 1.0);
        assert!(!report.rope_cut && !w.ropes[1].broken);
        assert!(
            w.ropes[1].integrity > 0.7,
            "corrente dura: {}",
            w.ropes[1].integrity
        );
        // Corte explícito na corda: peso despenca até o chão.
        let report = w.cut_nearest(Vec2::new(400.0, 390.0));
        assert!(report.rope_cut && w.ropes[0].broken);
        for _ in 0..240 {
            w.step(1.0 / 60.0);
        }
        assert!(
            w.ropes[0].end().y > 540.0,
            "peso no chão: {}",
            w.ropes[0].end().y
        );
        // Explosão forte perto rompe a corrente também.
        let report = w.apply_blast(Vec2::new(880.0, 390.0), 320.0, 4.5);
        assert!(report.rope_cut && w.ropes[1].broken);
    }

    #[test]
    fn plataforma_vai_e_vem_carrega_e_quebra_sob_carga_ferida() {
        let mut w = world();
        w.spawn_platform(Vec2::new(640.0, 400.0), 300.0, 180.0, 150.0, false);
        let x0 = w.platforms[0].pos.x;
        for _ in 0..90 {
            w.step(1.0 / 60.0);
        }
        assert!(
            (w.platforms[0].pos.x - x0).abs() > 60.0,
            "plataforma andou: {} -> {}",
            x0,
            w.platforms[0].pos.x
        );
        assert!(w.platforms[0].vel.x.abs() > 1.0 || w.platforms[0].pos.x > 780.0);
        // Suporte: em cima sustenta, subindo de baixo atravessa,
        // fora da largura não sustenta.
        let p = &w.platforms[0];
        let (top, vel) = w
            .support_at(p.pos.x, p.top_y(), 0.0)
            .expect("em cima sustenta");
        assert!((top - p.top_y()).abs() < 0.01 && vel.length() >= 0.0);
        assert!(
            w.support_at(p.pos.x, p.top_y(), -500.0).is_none(),
            "pulo de baixo atravessa"
        );
        assert!(w.support_at(p.pos.x + 400.0, p.top_y(), 0.0).is_none());
        // Plataforma ferida sob carga contínua acaba quebrando
        // e cai até o chão.
        w.platforms[0].integrity = 0.12;
        let mut broke = false;
        for _ in 0..(16 * 60) {
            let (px, top) = (w.platforms[0].pos.x, w.platforms[0].top_y());
            if w.load_platform_at(px, top, 1.0 / 60.0) {
                broke = true;
                break;
            }
            w.step(1.0 / 60.0);
        }
        assert!(broke && w.platforms[0].broken);
        for _ in 0..240 {
            w.step(1.0 / 60.0);
        }
        assert!(
            w.platforms[0].pos.y > 540.0,
            "caiu no chão: {}",
            w.platforms[0].pos.y
        );
        assert!(w.support_at(w.platforms[0].pos.x, 400.0, 0.0).is_none());
    }

    #[test]
    fn plataforma_vertical_sobe_e_vento_empurra_corda_mais_que_corrente() {
        let mut w = world();
        w.spawn_platform(Vec2::new(300.0, 430.0), 260.0, 130.0, 120.0, true);
        let y0 = w.platforms[0].pos.y;
        for _ in 0..60 {
            w.step(1.0 / 60.0);
        }
        assert!((w.platforms[0].pos.y - y0).abs() > 40.0, "elevador mexeu");
        assert!((w.platforms[0].pos.x - 300.0).abs() < 0.01);

        let drift = |kind: RopeKind| {
            let mut w = world();
            w.wind_x = -520.0;
            w.spawn_rope(kind, Vec2::new(640.0, 90.0), 320.0, 8.0);
            for _ in 0..300 {
                w.step(1.0 / 60.0);
            }
            (w.ropes[0].end().x - 640.0).abs()
        };
        assert!(drift(RopeKind::Rope) > drift(RopeKind::Chain) * 1.4);
    }

    #[test]
    fn deterministico_entre_fps() {
        let run = |fps: f32| {
            let mut w = world();
            w.spawn_rope(RopeKind::Rope, Vec2::new(640.0, 90.0), 340.0, 18.0);
            w.spawn_platform(Vec2::new(640.0, 460.0), 300.0, 160.0, 140.0, false);
            w.swing_nearest(Vec2::new(640.0, 430.0), 2.6);
            let steps = (3.0 * fps) as usize;
            for _ in 0..steps {
                w.step(1.0 / fps);
            }
            (w.ropes[0].end(), w.platforms[0].pos)
        };
        let (e24, p24) = run(24.0);
        let (e60, p60) = run(60.0);
        assert!(e24.distance(e60) < 14.0, "corda igual: {e24:?} vs {e60:?}");
        assert!(
            p24.distance(p60) < 2.0,
            "plataforma igual: {p24:?} vs {p60:?}"
        );
    }
}
