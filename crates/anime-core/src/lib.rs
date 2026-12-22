use serde::{Deserialize, Serialize};
use std::ops::{Add, AddAssign, Mul, Sub, SubAssign};

pub const DEFAULT_FPS: u32 = 24;
pub const PHYSICS_HZ: u32 = 120;
pub const PHYSICS_SUBSTEPS: u32 = PHYSICS_HZ / DEFAULT_FPS;
pub const GRAVITY: f32 = 1850.0;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

/// Ponto do mundo 3D (etapa 1 da migração aprovada em
/// 22/12/2026: cenário 3D com personagem anime 2D dentro).
/// `x`/`y` são o plano histórico do motor (y para cima no
/// mundo, chão em y=0 local) e `z` é a profundidade:
/// negativo = fundo, 0 = plano dos personagens, positivo =
/// frente. Física/roteiro/áudio atuais seguem em 2D; o render
/// 3D das próximas rodadas projeta a partir daqui sem quebrar
/// nada do que já existe.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// Plano 2D histórico + profundidade.
    pub fn from_2d(pos: Vec2, z: f32) -> Self {
        Self {
            x: pos.x,
            y: pos.y,
            z,
        }
    }

    pub fn xy(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    /// Escala de perspectiva: fundo menor, frente maior.
    /// z=0 devolve 1 (plano histórico, pixel igual).
    pub fn depth_scale(self) -> f32 {
        (1.0 + self.z.clamp(-600.0, 600.0) / 900.0).clamp(0.35, 1.8)
    }

    /// Parallax horizontal da órbita de câmera por profundidade:
    /// fundo anda pouco, frente anda muito, plano 0 fica.
    pub fn orbit_parallax(self, orbit: f32) -> f32 {
        -orbit.clamp(-1.0, 1.0) * self.z.clamp(-600.0, 600.0) * 0.35
    }

    /// Ordem de desenho: menor z desenha antes (fundo).
    pub fn draw_order(self) -> f32 {
        self.z
    }
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn length_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 1e-6 {
            Self {
                x: self.x / len,
                y: self.y / len,
            }
        } else {
            Self::ZERO
        }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        Self {
            x: self.x + (other.x - self.x) * t,
            y: self.y + (other.y - self.y) * t,
        }
    }

    pub fn distance(self, other: Self) -> f32 {
        (other - self).length()
    }

    pub fn rotate(self, angle: f32) -> Self {
        let (s, c) = angle.sin_cos();
        Self {
            x: self.x * c - self.y * s,
            y: self.x * s + self.y * c,
        }
    }
}

impl Add for Vec2 {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

impl Sub for Vec2 {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl SubAssign for Vec2 {
    fn sub_assign(&mut self, rhs: Self) {
        self.x -= rhs.x;
        self.y -= rhs.y;
    }
}

impl Mul<f32> for Vec2 {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub fn darken(self, factor: f32) -> Self {
        let f = factor.clamp(0.0, 1.0);
        Self {
            r: (self.r as f32 * f) as u8,
            g: (self.g as f32 * f) as u8,
            b: (self.b as f32 * f) as u8,
            a: self.a,
        }
    }

    pub fn lighten(self, factor: f32) -> Self {
        let f = factor.clamp(0.0, 1.0);
        Self {
            r: (self.r as f32 + (255.0 - self.r as f32) * f) as u8,
            g: (self.g as f32 + (255.0 - self.g as f32) * f) as u8,
            b: (self.b as f32 + (255.0 - self.b as f32) * f) as u8,
            a: self.a,
        }
    }
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

pub fn cubic_bezier(t: f32, p1: f32, p2: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let u = 1.0 - t;
    3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
}

/// 1D Spring-Damper for organic overshoot and secondary motion.
#[derive(Debug, Clone, Copy)]
pub struct Spring1D {
    pub value: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring1D {
    pub fn new(value: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            stiffness,
            damping,
        }
    }

    pub fn step(&mut self, target: f32, dt: f32) -> f32 {
        let force = (target - self.value) * self.stiffness - self.velocity * self.damping;
        self.velocity += force * dt;
        self.value += self.velocity * dt;
        self.value
    }
}

/// Verlet chain for hair, capes, scarves, and cloth simulation.
#[derive(Debug, Clone)]
pub struct VerletNode {
    pub pos: Vec2,
    pub prev: Vec2,
}

#[derive(Debug, Clone)]
pub struct VerletChain {
    pub nodes: Vec<VerletNode>,
    pub segment_len: f32,
    pub damping: f32,
    pub gravity_scale: f32,
}

impl VerletChain {
    pub fn new(origin: Vec2, count: usize, segment_len: f32, gravity_scale: f32) -> Self {
        let mut nodes = Vec::with_capacity(count);
        for i in 0..count {
            let p = Vec2::new(origin.x, origin.y + i as f32 * segment_len);
            nodes.push(VerletNode { pos: p, prev: p });
        }
        Self {
            nodes,
            segment_len,
            damping: 0.96,
            gravity_scale,
        }
    }

    pub fn update(&mut self, anchor: Vec2, wind: Vec2, dt: f32) {
        self.update_with_colliders(anchor, wind, dt, None, &[]);
    }

    /// Verlet com colisão simples: chão (`ground_y`, com atrito) e
    /// círculos do corpo (centro, raio) que os nós não atravessam.
    /// O `dt` é subdividido (passo máximo 1/240 s) e o amortecimento é
    /// exponencial no tempo, então 30 Hz e 240 Hz chegam ao mesmo lugar
    /// em vez de a corrente explodir ou congelar conforme o fps.
    pub fn update_with_colliders(
        &mut self,
        anchor: Vec2,
        wind: Vec2,
        dt: f32,
        ground_y: Option<f32>,
        colliders: &[(Vec2, f32)],
    ) {
        if self.nodes.is_empty() || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let steps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 64);
        let h = dt / steps as f32;
        // damping histórico 0,96 por passo a 120 Hz, como taxa no tempo.
        let damp = (-(-self.damping.clamp(0.01, 0.999).ln()) * 120.0 * h).exp();
        let acc = Vec2::new(wind.x, wind.y + GRAVITY * 0.45 * self.gravity_scale);
        for _ in 0..steps {
            self.nodes[0].pos = anchor;
            self.nodes[0].prev = anchor;
            for node in self.nodes.iter_mut().skip(1) {
                let vel = (node.pos - node.prev) * damp;
                node.prev = node.pos;
                node.pos += vel + acc * (h * h);
            }
            for _ in 0..4 {
                self.nodes[0].pos = anchor;
                for i in 0..self.nodes.len() - 1 {
                    let a = self.nodes[i].pos;
                    let b = self.nodes[i + 1].pos;
                    let delta = b - a;
                    let dist = delta.length().max(1e-5);
                    let diff = (dist - self.segment_len) / dist;
                    if i == 0 {
                        self.nodes[i + 1].pos -= delta * diff;
                    } else {
                        self.nodes[i].pos += delta * (diff * 0.5);
                        self.nodes[i + 1].pos -= delta * (diff * 0.5);
                    }
                }
                // Colisões projetadas a cada iteração de restrição: o
                // comprimento do segmento e o fora-do-corpo/chão valem
                // ao mesmo tempo no fim do passo.
                for node in self.nodes.iter_mut().skip(1) {
                    for &(center, radius) in colliders {
                        let delta = node.pos - center;
                        let dist = delta.length();
                        if dist < radius {
                            let dir = if dist > 1e-5 {
                                delta * (1.0 / dist)
                            } else {
                                Vec2::new(0.0, -1.0)
                            };
                            node.pos = center + dir * radius;
                        }
                    }
                    if let Some(gy) = ground_y {
                        if node.pos.y > gy {
                            node.pos.y = gy;
                            // Atrito do chão: mata metade da velocidade
                            // horizontal implícita (pos - prev).
                            node.prev.x += (node.pos.x - node.prev.x) * 0.5;
                            node.prev.y = gy;
                        }
                    }
                }
            }
        }
    }
}

/// Malha de pano 2D (rodada 34): grade Verlet cols x rows com
/// restrições estruturais (horizontal/vertical) e de cisalhamento
/// (diagonais). A fileira de cima é presa entre duas âncoras (os
/// ombros); o resto cai, ondula com o vento, colide com chão e
/// círculos do corpo. É tecido de verdade, não cadeia única: a
/// dobra nasce da grade, cada quadrícula pode ser sombreada pela
/// orientação dela.
#[derive(Debug, Clone)]
pub struct ClothMesh {
    pub nodes: Vec<VerletNode>,
    pub cols: usize,
    pub rows: usize,
    pub rest_x: f32,
    pub rest_y: f32,
    pub damping: f32,
    pub gravity_scale: f32,
}

impl ClothMesh {
    pub fn new(origin: Vec2, cols: usize, rows: usize, rest_x: f32, rest_y: f32) -> Self {
        let cols = cols.max(2);
        let rows = rows.max(2);
        let mut nodes = Vec::with_capacity(cols * rows);
        for r in 0..rows {
            for c in 0..cols {
                let p = Vec2::new(
                    origin.x + (c as f32 - (cols - 1) as f32 * 0.5) * rest_x,
                    origin.y + r as f32 * rest_y,
                );
                nodes.push(VerletNode { pos: p, prev: p });
            }
        }
        Self {
            nodes,
            cols,
            rows,
            rest_x,
            rest_y,
            damping: 0.97,
            gravity_scale: 1.0,
        }
    }

    pub fn node(&self, col: usize, row: usize) -> Vec2 {
        self.nodes[row * self.cols + col].pos
    }

    pub fn translate(&mut self, delta: Vec2) {
        for n in &mut self.nodes {
            n.pos += delta;
            n.prev += delta;
        }
    }

    /// Área total das quadrículas (px²): pano não estica nem some.
    pub fn area(&self) -> f32 {
        let mut a = 0.0;
        for r in 0..self.rows - 1 {
            for c in 0..self.cols - 1 {
                let p00 = self.node(c, r);
                let p10 = self.node(c + 1, r);
                let p01 = self.node(c, r + 1);
                let p11 = self.node(c + 1, r + 1);
                a += ((p10 - p00).x * (p01 - p00).y - (p10 - p00).y * (p01 - p00).x).abs() * 0.5;
                a += ((p10 - p11).x * (p01 - p11).y - (p10 - p11).y * (p01 - p11).x).abs() * 0.5;
            }
        }
        a
    }

    fn satisfy(&mut self, i: usize, j: usize, rest: f32, stiff: f32) {
        let a = self.nodes[i].pos;
        let b = self.nodes[j].pos;
        let delta = b - a;
        let dist = delta.length().max(1e-5);
        let diff = (dist - rest) / dist * stiff;
        let pinned_i = i < self.cols;
        let pinned_j = j < self.cols;
        match (pinned_i, pinned_j) {
            (true, true) => {}
            (true, false) => self.nodes[j].pos -= delta * diff,
            (false, true) => self.nodes[i].pos += delta * diff,
            (false, false) => {
                self.nodes[i].pos += delta * (diff * 0.5);
                self.nodes[j].pos -= delta * (diff * 0.5);
            }
        }
    }

    /// Um passo do pano: fileira de cima interpolada entre as duas
    /// âncoras, vento + gravidade, restrições e colisões.
    pub fn update(
        &mut self,
        anchor_a: Vec2,
        anchor_b: Vec2,
        wind: Vec2,
        dt: f32,
        ground_y: Option<f32>,
        colliders: &[(Vec2, f32)],
    ) {
        if !dt.is_finite() || dt <= 0.0 || self.nodes.is_empty() {
            return;
        }
        let steps = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 64);
        let h = dt / steps as f32;
        let damp = (-(-self.damping.clamp(0.01, 0.999).ln()) * 120.0 * h).exp();
        // Tecido pega rajada, mas o arrasto satura: pano pesado
        // ondula e levanta sem travar na horizontal como asa.
        let drag_x = 6000.0 * (wind.x * 1.4 / 6000.0).tanh();
        let acc = Vec2::new(drag_x, wind.y + GRAVITY * 0.45 * self.gravity_scale);
        let diag = (self.rest_x * self.rest_x + self.rest_y * self.rest_y).sqrt();
        for _ in 0..steps {
            for c in 0..self.cols {
                let t = c as f32 / (self.cols - 1) as f32;
                let p = anchor_a + (anchor_b - anchor_a) * t;
                self.nodes[c].pos = p;
                self.nodes[c].prev = p;
            }
            for node in self.nodes.iter_mut().skip(self.cols) {
                let vel = (node.pos - node.prev) * damp;
                node.prev = node.pos;
                node.pos += vel + acc * (h * h);
            }
            for _ in 0..5 {
                for c in 0..self.cols {
                    let t = c as f32 / (self.cols - 1) as f32;
                    self.nodes[c].pos = anchor_a + (anchor_b - anchor_a) * t;
                }
                for r in 0..self.rows {
                    for c in 0..self.cols {
                        let i = r * self.cols + c;
                        if c + 1 < self.cols {
                            self.satisfy(i, i + 1, self.rest_x, 1.0);
                        }
                        if r + 1 < self.rows {
                            self.satisfy(i, i + self.cols, self.rest_y, 1.0);
                        }
                        if c + 1 < self.cols && r + 1 < self.rows {
                            self.satisfy(i, i + self.cols + 1, diag, 0.30);
                            self.satisfy(i + 1, i + self.cols, diag, 0.30);
                        }
                    }
                }
                for node in self.nodes.iter_mut().skip(self.cols) {
                    for &(center, radius) in colliders {
                        let delta = node.pos - center;
                        let dist = delta.length();
                        if dist < radius {
                            let dir = if dist > 1e-5 {
                                delta * (1.0 / dist)
                            } else {
                                Vec2::new(0.0, -1.0)
                            };
                            node.pos = center + dir * radius;
                        }
                    }
                    if let Some(gy) = ground_y {
                        if node.pos.y > gy {
                            node.pos.y = gy;
                            node.prev.x += (node.pos.x - node.prev.x) * 0.5;
                            node.prev.y = gy;
                        }
                    }
                }
            }
        }
    }
}

/// 2-bone analytical Inverse Kinematics solver (for arms and legs).
/// Returns the computed mid-joint (elbow/knee) position.
pub fn solve_ik_2bone(
    root: Vec2,
    target: Vec2,
    len1: f32,
    len2: f32,
    bend_dir: f32,
) -> (Vec2, Vec2) {
    let to_target = target - root;
    let dist_raw = to_target.length();
    let max_reach = (len1 + len2 - 0.01).max(0.01);
    let min_reach = (len1 - len2).abs() + 0.01;
    let dist = dist_raw.clamp(min_reach, max_reach);

    let dir = if dist_raw > 1e-5 {
        to_target * (1.0 / dist_raw)
    } else {
        Vec2::new(1.0, 0.0)
    };

    let cos_angle =
        ((len1 * len1 + dist * dist - len2 * len2) / (2.0 * len1 * dist)).clamp(-1.0, 1.0);
    let angle = cos_angle.acos() * bend_dir.signum();
    let joint = root + dir.rotate(angle) * len1;
    let end = root + dir * dist;
    (joint, end)
}

/// Deterministic XorShift64 PRNG for reproducible physics, blinks, and particles.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed.max(0x9E37_79B9_7F4A_7C15),
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() as u32) as f32 / (u32::MAX as f32)
    }

    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.next_f32()
    }
}

/// Viseme shapes for automatic lip-sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Viseme {
    #[default]
    Closed,
    A,
    E,
    I,
    O,
    U,
    MBP,
    FV,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec3_base_z_profundidade_e_orbita() {
        let fundo = Vec3::new(640.0, 0.0, -300.0);
        let plano = Vec3::from_2d(Vec2::new(640.0, 0.0), 0.0);
        let frente = Vec3::new(640.0, 0.0, 300.0);
        assert_eq!(plano.depth_scale(), 1.0);
        assert!(fundo.depth_scale() < 1.0 && frente.depth_scale() > 1.0);
        assert_eq!(plano.orbit_parallax(1.0), 0.0);
        assert!(
            fundo.orbit_parallax(1.0) > 0.0 && frente.orbit_parallax(1.0) < 0.0,
            "planos se movem em sentidos contrários na órbita"
        );
        assert!(
            fundo.draw_order() < plano.draw_order() && plano.draw_order() < frente.draw_order()
        );
        assert_eq!(frente.xy(), Vec2::new(640.0, 0.0));
    }

    #[test]
    fn test_ik_preserves_bone_lengths() {
        let root = Vec2::new(0.0, 0.0);
        let target = Vec2::new(60.0, 20.0);
        let (joint, end) = solve_ik_2bone(root, target, 45.0, 45.0, 1.0);
        let l1 = root.distance(joint);
        let l2 = joint.distance(end);
        assert!((l1 - 45.0).abs() < 0.1, "l1={l1}");
        assert!((l2 - 45.0).abs() < 0.1, "l2={l2}");
    }

    #[test]
    fn test_verlet_chain_follows_anchor() {
        let mut chain = VerletChain::new(Vec2::new(50.0, 10.0), 5, 12.0, 1.0);
        for _ in 0..60 {
            chain.update(Vec2::new(50.0, 10.0), Vec2::new(100.0, 0.0), 1.0 / 120.0);
        }
        assert!((chain.nodes[0].pos.x - 50.0).abs() < 0.01);
        assert!(
            chain.nodes[4].pos.y > 10.0,
            "node4={:?}",
            chain.nodes[4].pos
        );
    }

    #[test]
    fn test_verlet_ground_and_body_collision() {
        // Âncora perto do chão: nenhum nó afunda abaixo dele.
        let mut chain = VerletChain::new(Vec2::new(0.0, 90.0), 6, 18.0, 1.0);
        for _ in 0..240 {
            chain.update_with_colliders(
                Vec2::new(0.0, 90.0),
                Vec2::ZERO,
                1.0 / 120.0,
                Some(120.0),
                &[],
            );
        }
        assert!(
            chain.nodes.iter().all(|n| n.pos.y <= 120.01),
            "{:?}",
            chain.nodes.iter().map(|n| n.pos).collect::<Vec<_>>()
        );
        // Círculo do corpo: nós ficam fora do raio.
        let mut chain = VerletChain::new(Vec2::new(0.0, 0.0), 6, 18.0, 1.0);
        let body = [(Vec2::new(0.0, 55.0), 34.0)];
        for _ in 0..240 {
            chain.update_with_colliders(Vec2::ZERO, Vec2::ZERO, 1.0 / 120.0, None, &body);
        }
        for n in chain.nodes.iter().skip(1) {
            assert!(
                n.pos.distance(body[0].0) >= 33.9,
                "nó dentro do corpo: {:?}",
                n.pos
            );
        }
    }

    #[test]
    fn test_verlet_dt_independent_and_wind_deflects() {
        let run = |hz: f32, wind_x: f32| {
            let mut chain = VerletChain::new(Vec2::ZERO, 6, 18.0, 1.0);
            let steps = (2.0 * hz) as usize;
            for i in 0..steps {
                let anchor = Vec2::new((i as f32 / hz) * 60.0, 0.0);
                chain.update(anchor, Vec2::new(wind_x, 0.0), 1.0 / hz);
            }
            chain.nodes.last().unwrap().pos
        };
        let slow = run(30.0, -300.0);
        let fast = run(240.0, -300.0);
        assert!(slow.distance(fast) < 6.0, "30Hz={slow:?} 240Hz={fast:?}");
        // Vento forte desvia a ponta bem mais que vento fraco.
        let calm = run(120.0, 0.0);
        let storm = run(120.0, -1600.0);
        assert!(storm.x < calm.x - 25.0, "calm={calm:?} storm={storm:?}");
        // Segmentos preservados mesmo sob vento.
        let mut chain = VerletChain::new(Vec2::ZERO, 6, 18.0, 1.0);
        for _ in 0..240 {
            chain.update(Vec2::ZERO, Vec2::new(-1600.0, 0.0), 1.0 / 60.0);
        }
        for w in chain.nodes.windows(2) {
            assert!((w[0].pos.distance(w[1].pos) - 18.0).abs() < 1.5);
        }
    }

    #[test]
    fn test_spring_converges() {
        let mut s = Spring1D::new(0.0, 180.0, 18.0);
        for _ in 0..240 {
            s.step(1.0, 1.0 / 120.0);
        }
        assert!((s.value - 1.0).abs() < 0.02);
    }
    #[test]
    fn pano_malha_presa_vento_e_area() {
        // Fileira de cima presa entre âncoras; vento forte levanta a
        // barra; área do tecido preservada (não estica nem some).
        let a = Vec2::new(-13.0, 0.0);
        let b = Vec2::new(13.0, 0.0);
        let mut calm = ClothMesh::new(Vec2::ZERO, 7, 8, 4.3, 14.0);
        let area0 = calm.area();
        for _ in 0..240 {
            calm.update(a, b, Vec2::ZERO, 1.0 / 60.0, None, &[]);
        }
        assert!(calm.node(0, 0).distance(a) < 0.01);
        assert!(calm.node(6, 0).distance(b) < 0.01);
        let hem_calm = calm.node(3, 7);
        assert!(hem_calm.y > 80.0, "barra pendurada: {hem_calm:?}");
        assert!(
            (calm.area() / area0 - 1.0).abs() < 0.12,
            "área {} vs {area0}",
            calm.area()
        );
        let mut storm = ClothMesh::new(Vec2::ZERO, 7, 8, 4.3, 14.0);
        for _ in 0..240 {
            storm.update(a, b, Vec2::new(-3600.0, -300.0), 1.0 / 60.0, None, &[]);
        }
        let hem_storm = storm.node(3, 7);
        assert!(
            hem_storm.x < hem_calm.x - 30.0,
            "vento leva a barra: {hem_storm:?}"
        );
        assert!(
            hem_storm.y < hem_calm.y - 15.0,
            "vento levanta: {hem_storm:?}"
        );
        // Capa pesada (rodada 35): mesmo com vento forte de
        // corrida, a barra fica abaixo dos ombros — pano caindo
        // atrás, não asa horizontal.
        let mut cape = ClothMesh::new(Vec2::ZERO, 7, 8, 4.3, 15.0);
        cape.gravity_scale = 2.6;
        for _ in 0..240 {
            cape.update(a, b, Vec2::new(-2200.0, 0.0), 1.0 / 60.0, None, &[]);
        }
        let hem_cape = cape.node(3, 7);
        assert!(
            hem_cape.y > 45.0,
            "barra abaixo dos ombros no vento: {hem_cape:?}"
        );
        assert!(hem_cape.x < -12.0, "mas voando para trás: {hem_cape:?}");
        // Chão segura o pano sem atravessar.
        let mut floor = ClothMesh::new(Vec2::ZERO, 7, 8, 4.3, 14.0);
        for _ in 0..240 {
            floor.update(a, b, Vec2::ZERO, 1.0 / 60.0, Some(60.0), &[]);
        }
        assert!(floor.nodes.iter().all(|n| n.pos.y <= 60.01));
    }
}
