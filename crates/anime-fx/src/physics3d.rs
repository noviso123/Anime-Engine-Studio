//! Física 3D do mundo (rodada 30, pedido do Jhonatan 07h31):
//! corpos com posição/velocidade Vec3 de verdade — gravidade,
//! quique no terreno, atrito, rolamento, impulso e colisão com
//! caixas do cenário (prédio/casa) e entre corpos. Passo fixo
//! 240 Hz determinístico, mesma disciplina do núcleo 2D.

use anime_core::{Color, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Body3DKind {
    Ball,
    Crate,
    Barrel,
}

#[derive(Debug, Clone)]
pub struct Body3D {
    pub kind: Body3DKind,
    pub pos: Vec3,
    pub vel: Vec3,
    pub radius: f32,
    pub mass: f32,
    pub restitution: f32,
    /// Giro acumulado para o desenho (rolamento).
    pub spin: f32,
    pub color: Color,
    pub resting: bool,
}

/// Caixa sólida do cenário (prédio, casa, carro): min/max.
#[derive(Debug, Clone, Copy)]
pub struct Collider3D {
    pub min: Vec3,
    pub max: Vec3,
}

/// Buraco no chão até o subsolo (rodada 33): a cratera da
/// explosão escava de verdade — o terreno afunda em tigela e
/// corpo 3D cai/rola para dentro em vez de flutuar na rua.
#[derive(Debug, Clone, Copy)]
pub struct Pit3D {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    pub depth: f32,
}

/// Profundidade visual/física do buraco a partir da cratera
/// registrada pela destruição (mesma conta no desenho e na
/// física: o que se vê é onde o corpo assenta).
pub fn pit_depth(crater_depth: f32) -> f32 {
    (crater_depth * 3.4).clamp(34.0, 120.0)
}

#[derive(Debug, Clone, Default)]
pub struct Physics3DWorld {
    pub bodies: Vec<Body3D>,
    pub colliders: Vec<Collider3D>,
    pub pits: Vec<Pit3D>,
    pub gravity: f32,
    accumulator: f32,
}

impl Physics3DWorld {
    pub fn new() -> Self {
        Self {
            bodies: Vec::new(),
            colliders: Vec::new(),
            pits: Vec::new(),
            gravity: 1850.0,
            accumulator: 0.0,
        }
    }

    pub fn spawn(&mut self, kind: Body3DKind, pos: Vec3, vel: Vec3, radius: f32, color: Color) {
        let (mass, restitution) = match kind {
            Body3DKind::Ball => (5.0, 0.72),
            Body3DKind::Crate => (14.0, 0.22),
            Body3DKind::Barrel => (22.0, 0.3),
        };
        self.bodies.push(Body3D {
            kind,
            pos,
            vel,
            radius,
            mass,
            restitution,
            spin: 0.0,
            color,
            resting: false,
        });
    }

    /// Cena de prova do mundo 3D: bola cai do alto rolando para
    /// a câmera, caixa tomba e barril rola pela rua em z.
    pub fn spawn_demo(&mut self, width: f32) {
        self.bodies.clear();
        self.spawn(
            Body3DKind::Ball,
            Vec3::new(width * 0.30, 430.0, -190.0),
            Vec3::new(150.0, 0.0, 210.0),
            30.0,
            Color::rgb(228, 84, 60),
        );
        self.spawn(
            Body3DKind::Crate,
            Vec3::new(width * 0.62, 360.0, -60.0),
            Vec3::new(-90.0, 0.0, 130.0),
            34.0,
            Color::rgb(168, 124, 74),
        );
        self.spawn(
            Body3DKind::Barrel,
            Vec3::new(width * 0.82, 300.0, -240.0),
            Vec3::new(-170.0, 0.0, 170.0),
            30.0,
            Color::rgb(66, 96, 140),
        );
    }

    /// Impulso 3D (explosão/golpe): muda a velocidade pela massa.
    pub fn apply_impulse(&mut self, idx: usize, impulse: Vec3) {
        if let Some(b) = self.bodies.get_mut(idx) {
            b.vel.x += impulse.x / b.mass;
            b.vel.y += impulse.y / b.mass;
            b.vel.z += impulse.z / b.mass;
            b.resting = false;
        }
    }

    /// Altura do terreno em (x,z): 0 na rua, negativa dentro
    /// do buraco (tigela suave até o subsolo).
    pub fn ground_y_at(&self, x: f32, z: f32) -> f32 {
        let mut y = 0.0f32;
        for p in &self.pits {
            let dx = (x - p.x) / p.radius.max(1.0);
            let dz = (z - p.z) / (p.radius * 0.62).max(1.0);
            let d2 = dx * dx + dz * dz;
            if d2 < 1.0 {
                let t = 1.0 - d2;
                y = y.min(-p.depth * t * t * (3.0 - 2.0 * t));
            }
        }
        y
    }

    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        self.accumulator += dt.min(0.1);
        let h = 1.0 / 240.0;
        while self.accumulator >= h {
            self.accumulator -= h;
            self.substep(h);
        }
    }

    fn substep(&mut self, h: f32) {
        let pits = self.pits.clone();
        let gravity = self.gravity;
        let ground_at = |x: f32, z: f32| {
            let mut y = 0.0f32;
            for p in &pits {
                let dx = (x - p.x) / p.radius.max(1.0);
                let dz = (z - p.z) / (p.radius * 0.62).max(1.0);
                let d2 = dx * dx + dz * dz;
                if d2 < 1.0 {
                    let t = 1.0 - d2;
                    y = y.min(-p.depth * t * t * (3.0 - 2.0 * t));
                }
            }
            y
        };
        for b in &mut self.bodies {
            if b.resting {
                // O chão abriu embaixo (explosão escavou):
                // acorda e cai para dentro do buraco.
                if b.pos.y > ground_at(b.pos.x, b.pos.z) + b.radius + 2.0 {
                    b.resting = false;
                } else {
                    continue;
                }
            }
            b.vel.y -= gravity * h;
            b.pos.x += b.vel.x * h;
            b.pos.y += b.vel.y * h;
            b.pos.z += b.vel.z * h;
            // Rolamento: giro proporcional à velocidade no chão.
            let ground_speed = (b.vel.x * b.vel.x + b.vel.z * b.vel.z).sqrt();
            b.spin += ground_speed / b.radius.max(1.0) * h;
            // Rampa do buraco: perto do chão na encosta, a
            // gravidade puxa para o fundo da tigela.
            for p in &pits {
                let dx = p.x - b.pos.x;
                let dz = p.z - b.pos.z;
                let d = (dx * dx + dz * dz).sqrt();
                if d > 4.0 && d < p.radius && b.pos.y < b.radius + 26.0 {
                    let pull = gravity * 0.55 * (p.depth / p.radius.max(1.0)) * h;
                    b.vel.x += dx / d * pull;
                    b.vel.z += dz / d * pull;
                }
            }
            // Terreno (rua y=0, buraco afunda): quique com
            // restituição + atrito no fundo da tigela.
            let ground = ground_at(b.pos.x, b.pos.z);
            if b.pos.y < ground + b.radius {
                b.pos.y = ground + b.radius;
                if b.vel.y < -60.0 {
                    b.vel.y = -b.vel.y * b.restitution;
                    b.vel.x *= 0.86;
                    b.vel.z *= 0.86;
                } else {
                    b.vel.y = 0.0;
                    // Atrito de rolamento/deslize no chão.
                    let f = (1.0 - 1.15 * h).max(0.0);
                    b.vel.x *= f;
                    b.vel.z *= f;
                    if ground_speed < 7.0 {
                        b.vel.x = 0.0;
                        b.vel.z = 0.0;
                        b.resting = true;
                    }
                }
            }
            // Colisão com caixas do cenário (prédio/casa/carro):
            // empurra para fora pelo eixo de menor penetração e
            // reflete a velocidade nesse eixo com restituição.
            for c in &self.colliders {
                let closest = Vec3::new(
                    b.pos.x.clamp(c.min.x, c.max.x),
                    b.pos.y.clamp(c.min.y, c.max.y),
                    b.pos.z.clamp(c.min.z, c.max.z),
                );
                let d = Vec3::new(
                    b.pos.x - closest.x,
                    b.pos.y - closest.y,
                    b.pos.z - closest.z,
                );
                let dist_sq = d.x * d.x + d.y * d.y + d.z * d.z;
                if dist_sq >= b.radius * b.radius {
                    continue;
                }
                if dist_sq > 0.01 {
                    let dist = dist_sq.sqrt();
                    let n = Vec3::new(d.x / dist, d.y / dist, d.z / dist);
                    let push = b.radius - dist;
                    b.pos.x += n.x * push;
                    b.pos.y += n.y * push;
                    b.pos.z += n.z * push;
                    let vn = b.vel.x * n.x + b.vel.y * n.y + b.vel.z * n.z;
                    if vn < 0.0 {
                        let j = -(1.0 + b.restitution) * vn;
                        b.vel.x += j * n.x;
                        b.vel.y += j * n.y;
                        b.vel.z += j * n.z;
                    }
                } else {
                    // Centro dentro da caixa: sai pelo topo.
                    b.pos.y = c.max.y + b.radius;
                    if b.vel.y < 0.0 {
                        b.vel.y = -b.vel.y * b.restitution;
                    }
                }
                b.resting = false;
            }
        }
        // Corpo × corpo: impulso elástico ponderado pela massa.
        for i in 0..self.bodies.len() {
            for j in (i + 1)..self.bodies.len() {
                let (a, b) = {
                    let (l, r) = self.bodies.split_at_mut(j);
                    (&mut l[i], &mut r[0])
                };
                let d = Vec3::new(b.pos.x - a.pos.x, b.pos.y - a.pos.y, b.pos.z - a.pos.z);
                let dist = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
                let min_dist = a.radius + b.radius;
                if dist < 0.01 || dist >= min_dist {
                    continue;
                }
                let n = Vec3::new(d.x / dist, d.y / dist, d.z / dist);
                let overlap = (min_dist - dist) / 2.0;
                a.pos.x -= n.x * overlap;
                a.pos.y -= n.y * overlap;
                a.pos.z -= n.z * overlap;
                b.pos.x += n.x * overlap;
                b.pos.y += n.y * overlap;
                b.pos.z += n.z * overlap;
                let rv = Vec3::new(b.vel.x - a.vel.x, b.vel.y - a.vel.y, b.vel.z - a.vel.z);
                let vn = rv.x * n.x + rv.y * n.y + rv.z * n.z;
                if vn < 0.0 {
                    let e = (a.restitution + b.restitution) / 2.0;
                    let impulse = -(1.0 + e) * vn / (1.0 / a.mass + 1.0 / b.mass);
                    a.vel.x -= impulse / a.mass * n.x;
                    a.vel.y -= impulse / a.mass * n.y;
                    a.vel.z -= impulse / a.mass * n.z;
                    b.vel.x += impulse / b.mass * n.x;
                    b.vel.y += impulse / b.mass * n.y;
                    b.vel.z += impulse / b.mass * n.z;
                    a.resting = false;
                    b.resting = false;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corpo_cai_quica_rola_em_3d_e_assenta() {
        let mut w = Physics3DWorld::new();
        w.spawn(
            Body3DKind::Ball,
            Vec3::new(100.0, 400.0, -200.0),
            Vec3::new(120.0, 0.0, 180.0),
            30.0,
            Color::rgb(255, 0, 0),
        );
        let z0 = w.bodies[0].pos.z;
        let mut max_bounce = 0.0f32;
        let mut touched = false;
        for _ in 0..(24 * 6) {
            w.step(1.0 / 24.0);
            let b = &w.bodies[0];
            assert!(
                b.pos.y >= b.radius - 0.01,
                "não atravessa o chão: {}",
                b.pos.y
            );
            if b.pos.y <= b.radius + 1.0 {
                touched = true;
            }
            if touched {
                max_bounce = max_bounce.max(b.pos.y);
            }
        }
        let b = &w.bodies[0];
        assert!(touched && max_bounce > 80.0, "quicou: pico {max_bounce}");
        assert!(
            b.pos.z > z0 + 150.0,
            "rolou em profundidade: {} -> {}",
            z0,
            b.pos.z
        );
        assert!(b.spin > 3.0, "giro de rolamento: {}", b.spin);
        assert!(b.resting, "assentou pelo atrito");
    }

    #[test]
    fn colide_com_predio_e_com_outro_corpo() {
        let mut w = Physics3DWorld::new();
        // Prédio: caixa alta no fundo.
        w.colliders.push(Collider3D {
            min: Vec3::new(500.0, 0.0, -365.0),
            max: Vec3::new(700.0, 420.0, -235.0),
        });
        w.spawn(
            Body3DKind::Ball,
            Vec3::new(600.0, 200.0, -60.0),
            Vec3::new(0.0, 0.0, -420.0),
            30.0,
            Color::rgb(0, 0, 255),
        );
        let mut bounced_back = false;
        for _ in 0..48 {
            w.step(1.0 / 24.0);
            if w.bodies[0].vel.z > 40.0 {
                bounced_back = true;
            }
            assert!(
                w.bodies[0].pos.z > -240.0,
                "não entra no prédio: {}",
                w.bodies[0].pos.z
            );
        }
        assert!(bounced_back, "refletiu na parede do prédio");
        // Corpo × corpo transfere momento.
        let mut w2 = Physics3DWorld::new();
        w2.spawn(
            Body3DKind::Ball,
            Vec3::new(0.0, 30.0, 0.0),
            Vec3::new(300.0, 0.0, 0.0),
            30.0,
            Color::rgb(255, 0, 0),
        );
        w2.spawn(
            Body3DKind::Crate,
            Vec3::new(90.0, 34.0, 0.0),
            Vec3::ZERO,
            34.0,
            Color::rgb(0, 255, 0),
        );
        for _ in 0..24 {
            w2.step(1.0 / 24.0);
        }
        assert!(
            w2.bodies[1].vel.x > 30.0,
            "caixa ganhou momento: {}",
            w2.bodies[1].vel.x
        );
        assert!(w2.bodies[0].vel.x < 300.0, "bola perdeu momento");
    }

    #[test]
    fn corpo_cai_e_assenta_no_fundo_do_buraco() {
        // Rodada 33: cratera até o subsolo — bola na borda
        // rola para dentro e assenta abaixo da rua; corpo
        // assentado acorda quando o chão abre embaixo dele.
        let mut w = Physics3DWorld::new();
        w.pits.push(Pit3D {
            x: 600.0,
            z: 10.0,
            radius: 180.0,
            depth: pit_depth(30.0),
        });
        assert!(w.ground_y_at(600.0, 10.0) < -50.0, "fundo fundo");
        assert!(w.ground_y_at(100.0, 10.0) == 0.0, "rua intacta longe");
        w.spawn(
            Body3DKind::Ball,
            Vec3::new(730.0, 30.0, 10.0),
            Vec3::ZERO,
            30.0,
            Color::rgb(255, 0, 0),
        );
        for _ in 0..(24 * 8) {
            w.step(1.0 / 24.0);
        }
        let b = &w.bodies[0];
        assert!(
            b.pos.y < -10.0,
            "assentou no buraco, abaixo da rua: y={:.0}",
            b.pos.y
        );
        assert!(
            (b.pos.x - 600.0).abs() < 90.0,
            "rolou para o fundo: x={:.0}",
            b.pos.x
        );
        // Chão abrindo sob corpo assentado: ele cai.
        let mut w2 = Physics3DWorld::new();
        w2.spawn(
            Body3DKind::Crate,
            Vec3::new(500.0, 34.0, 0.0),
            Vec3::ZERO,
            34.0,
            Color::rgb(0, 255, 0),
        );
        for _ in 0..48 {
            w2.step(1.0 / 24.0);
        }
        assert!(w2.bodies[0].resting);
        w2.pits.push(Pit3D {
            x: 500.0,
            z: 0.0,
            radius: 160.0,
            depth: 66.0,
        });
        for _ in 0..(24 * 4) {
            w2.step(1.0 / 24.0);
        }
        assert!(
            w2.bodies[0].pos.y < -5.0,
            "caiu quando o chão abriu: y={:.0}",
            w2.bodies[0].pos.y
        );
    }
}
