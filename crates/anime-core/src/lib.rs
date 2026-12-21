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
        if self.nodes.is_empty() {
            return;
        }
        self.nodes[0].pos = anchor;
        self.nodes[0].prev = anchor;

        let dt_sq = dt * dt;
        let acc = Vec2::new(wind.x, wind.y + GRAVITY * 0.45 * self.gravity_scale);

        for node in self.nodes.iter_mut().skip(1) {
            let vel = (node.pos - node.prev) * self.damping;
            node.prev = node.pos;
            node.pos += vel + acc * dt_sq;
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
        }
    }
}

/// 2-bone analytical Inverse Kinematics solver (for arms and legs).
/// Returns the computed mid-joint (elbow/knee) position.
pub fn solve_ik_2bone(root: Vec2, target: Vec2, len1: f32, len2: f32, bend_dir: f32) -> (Vec2, Vec2) {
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

    let cos_angle = ((len1 * len1 + dist * dist - len2 * len2) / (2.0 * len1 * dist)).clamp(-1.0, 1.0);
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
        assert!(chain.nodes[4].pos.y > 10.0, "node4={:?}", chain.nodes[4].pos);
    }

    #[test]
    fn test_spring_converges() {
        let mut s = Spring1D::new(0.0, 180.0, 18.0);
        for _ in 0..240 {
            s.step(1.0, 1.0 / 120.0);
        }
        assert!((s.value - 1.0).abs() < 0.02);
    }
}
