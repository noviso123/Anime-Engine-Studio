//! Projéteis e escudo de energia (P6 do mapa de física do
//! Jhonatan, 22h02): esfera de energia com trajetória sob
//! gravidade, rastro, ricochete no chão/paredes perdendo energia,
//! impacto em personagem (dano/empurrão no render), em objeto
//! físico (impulso) e escudo que REFLETE o projétil de volta
//! para quem atirou, gastando integridade até quebrar.
//!
//! Determinístico: passo fixo de 240 Hz com acumulador, igual
//! em qualquer fps. Seek para trás reconstrói o mundo vazio.

use anime_core::{Color, Vec2};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

pub const PROJECTILE_DT: f32 = 1.0 / 240.0;
const MAX_PROJECTILES: usize = 64;
/// Gravidade que curva a trajetória (energia voa mais reto que
/// um corpo comum: ~1/3 da gravidade da rua).
const TRAJECTORY_GRAVITY: f32 = 620.0;

#[derive(Debug, Clone)]
pub struct Projectile {
    pub pos: Vec2,
    pub vel: Vec2,
    pub radius: f32,
    /// Força do roteiro (0–12): manda em dano, impulso e no
    /// quanto o escudo gasta ao refletir.
    pub force: f32,
    /// Ator (índice) dono atual: quem atirou, ou quem refletiu.
    pub owner: u32,
    pub color: Color,
    pub life: f32,
    pub bounces: u32,
    pub max_bounces: u32,
    /// Imunidade curta de quem atirou/refletiu, para a esfera
    /// não acertar o próprio dono ao sair das mãos/escudo.
    pub owner_immune: f32,
    /// Último ator que esquivou desta esfera (não conta duas
    /// vezes enquanto ela atravessa o corpo dele).
    pub dodged_by: Option<u32>,
    pub trail: Vec<Vec2>,
}

impl Projectile {
    pub fn speed(&self) -> f32 {
        self.vel.length()
    }
    /// Dano em HP se acertar um personagem: força 2 ≈ soco (12),
    /// força 4 ≈ chute forte, teto para não apagar ninguém de
    /// um tiro comum.
    pub fn damage(&self) -> f32 {
        (self.force * 6.5).clamp(2.0, 42.0)
    }
}

#[derive(Debug, Clone)]
pub struct Shield {
    pub owner: u32,
    pub active: bool,
    /// 1 = inteiro; cada reflexão gasta ∝ força; 0 = quebra.
    pub integrity: f32,
    pub radius: f32,
    /// Clarão no instante da reflexão/quebra (0..1, decai).
    pub flash: f32,
    pub center: Vec2,
    pub color: Color,
}

impl Shield {
    fn new(owner: u32, radius: f32, color: Color) -> Self {
        Self {
            owner,
            active: false,
            integrity: 1.0,
            radius,
            flash: 0.0,
            center: Vec2::ZERO,
            color,
        }
    }
}

/// O que aconteceu com os projéteis neste passo; o render
/// transforma em dano, impulso, FX e tremor.
#[derive(Debug, Clone, PartialEq)]
pub enum ProjectileHit {
    Actor {
        idx: usize,
        pos: Vec2,
        vel: Vec2,
        force: f32,
        damage: f32,
    },
    Dodged {
        idx: usize,
        pos: Vec2,
    },
    Body {
        idx: usize,
        pos: Vec2,
        vel: Vec2,
        force: f32,
    },
    Ricochet {
        pos: Vec2,
        bounces: u32,
    },
    Reflected {
        owner: usize,
        pos: Vec2,
        force: f32,
    },
    ShieldBroken {
        owner: usize,
        pos: Vec2,
    },
    Exploded {
        pos: Vec2,
        force: f32,
    },
}

/// Alvo personagem para colisão: centro do corpo, raio, se está
/// esquivando (Dodge atravessa) ou caído (KO não apanha).
#[derive(Debug, Clone, Copy)]
pub struct ActorTarget {
    pub center: Vec2,
    pub radius: f32,
    pub dodging: bool,
    pub ko: bool,
}

/// Alvo objeto físico: centro e meia-extensão (caixa aproximada;
/// bola usa o mesmo, o erro é menor que o raio da esfera).
#[derive(Debug, Clone, Copy)]
pub struct BodyTarget {
    pub center: Vec2,
    pub half: Vec2,
    pub held: bool,
}

#[derive(Debug, Clone)]
pub struct ProjectileWorld {
    pub projectiles: Vec<Projectile>,
    pub shields: Vec<Shield>,
    pub width: f32,
    pub ground_y: f32,
    pub scale: f32,
    /// 1 = rua; 0,16 = Lua; ~0 = espaço (trajetória reta).
    pub gravity_factor: f32,
    accumulator: f32,
    pub time: f32,
}

impl ProjectileWorld {
    pub fn new(width: f32, ground_y: f32, scale: f32) -> Self {
        Self {
            projectiles: Vec::new(),
            shields: Vec::new(),
            width,
            ground_y,
            scale,
            gravity_factor: 1.0,
            accumulator: 0.0,
            time: 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.projectiles.clear();
        self.shields.clear();
    }

    /// Dispara uma esfera das mãos do ator. Devolve false se o
    /// teto de projéteis vivos foi atingido.
    pub fn fire(&mut self, owner: u32, pos: Vec2, vel: Vec2, force: f32, color: Color) -> bool {
        if self.projectiles.len() >= MAX_PROJECTILES {
            return false;
        }
        let force = force.clamp(0.1, 12.0);
        self.projectiles.push(Projectile {
            pos,
            vel,
            radius: (13.0 + force * 3.2) * self.scale,
            force,
            owner,
            color,
            life: 6.0,
            bounces: 0,
            max_bounces: 3,
            owner_immune: 0.30,
            dodged_by: None,
            trail: vec![pos],
        });
        true
    }

    /// Rajada em leque: `count` esferas abertas em volta da
    /// direção base (ângulo total ~0,5 rad), força dividida.
    pub fn volley(
        &mut self,
        owner: u32,
        pos: Vec2,
        vel: Vec2,
        force: f32,
        count: usize,
        color: Color,
    ) -> usize {
        let count = count.clamp(1, 12);
        let mut fired = 0;
        for i in 0..count {
            let t = if count == 1 {
                0.0
            } else {
                i as f32 / (count - 1) as f32 - 0.5
            };
            let v = vel.rotate(t * 0.55);
            if self.fire(owner, pos, v, force / (count as f32).sqrt(), color) {
                fired += 1;
            }
        }
        fired
    }

    fn shield_mut(&mut self, owner: u32, color: Color) -> &mut Shield {
        if let Some(i) = self.shields.iter().position(|s| s.owner == owner) {
            return &mut self.shields[i];
        }
        self.shields
            .push(Shield::new(owner, 92.0 * self.scale, color));
        let i = self.shields.len() - 1;
        &mut self.shields[i]
    }

    pub fn shield_on(&mut self, owner: u32, color: Color) {
        let s = self.shield_mut(owner, color);
        s.color = color;
        // Escudo quebrado só volta depois de regenerar um pouco.
        if s.integrity > 0.05 {
            s.active = true;
        }
    }

    pub fn shield_off(&mut self, owner: u32) {
        if let Some(s) = self.shields.iter_mut().find(|s| s.owner == owner) {
            s.active = false;
        }
    }

    pub fn shield_of(&self, owner: u32) -> Option<&Shield> {
        self.shields.iter().find(|s| s.owner == owner)
    }

    /// Avança o mundo em passo fixo. `actors`/`bodies` são os
    /// alvos vivos deste frame (índice = posição na lista).
    pub fn step(
        &mut self,
        dt: f32,
        actors: &[ActorTarget],
        bodies: &[BodyTarget],
    ) -> Vec<ProjectileHit> {
        let mut hits = Vec::new();
        if !dt.is_finite() || dt <= 0.0 {
            return hits;
        }
        // Escudos acompanham o dono e regeneram devagar (mais
        // rápido desligados: guardar o escudo é estratégia).
        for s in &mut self.shields {
            if let Some(a) = actors.get(s.owner as usize) {
                s.center = a.center;
            }
            s.flash = (s.flash - dt * 3.2).max(0.0);
            let regen = if s.active { 0.018 } else { 0.09 };
            s.integrity = (s.integrity + regen * dt).min(1.0);
        }
        self.accumulator += dt.min(0.25);
        while self.accumulator >= PROJECTILE_DT {
            self.accumulator -= PROJECTILE_DT;
            self.time += PROJECTILE_DT;
            self.substep(PROJECTILE_DT, actors, bodies, &mut hits);
        }
        hits
    }

    fn substep(
        &mut self,
        dt: f32,
        actors: &[ActorTarget],
        bodies: &[BodyTarget],
        hits: &mut Vec<ProjectileHit>,
    ) {
        let mut i = 0;
        while i < self.projectiles.len() {
            let mut remove = false;
            {
                let p = &mut self.projectiles[i];
                p.life -= dt;
                p.owner_immune = (p.owner_immune - dt).max(0.0);
                p.vel.y += TRAJECTORY_GRAVITY * self.gravity_factor * dt;
                // Arrasto leve do ar: esfera rápida perde um
                // pouco, sem depender do fps.
                let drag = (-0.10 * dt).exp();
                p.vel = p.vel * drag;
                p.pos += p.vel * dt;
                if p.trail
                    .last()
                    .map(|l| l.distance(p.pos) > 14.0 * self.scale)
                    .unwrap_or(true)
                {
                    p.trail.push(p.pos);
                    if p.trail.len() > 16 {
                        p.trail.remove(0);
                    }
                }
                if p.life <= 0.0 {
                    hits.push(ProjectileHit::Exploded {
                        pos: p.pos,
                        force: p.force * 0.6,
                    });
                    remove = true;
                }
            }
            if remove {
                self.projectiles.remove(i);
                continue;
            }

            // Escudo reflete ANTES do corpo: a bolha é maior que
            // o personagem e devolve a esfera para quem atirou.
            let mut reflected = false;
            for si in 0..self.shields.len() {
                let (active, owner, center, radius, integrity) = {
                    let s = &self.shields[si];
                    (s.active, s.owner, s.center, s.radius, s.integrity)
                };
                if !active {
                    continue;
                }
                let p = &self.projectiles[i];
                if p.owner == owner && p.owner_immune > 0.0 {
                    continue;
                }
                let delta = p.pos - center;
                let dist = delta.length();
                if dist > radius + p.radius || dist < 1.0 {
                    continue;
                }
                // Só reflete quem vem de fora para dentro (não
                // quem já está saindo depois da reflexão).
                let normal = delta * (1.0 / dist);
                let vn = p.vel.x * normal.x + p.vel.y * normal.y;
                if vn >= 0.0 {
                    continue;
                }
                let cost = 0.10 + p.force * 0.055;
                let broken = integrity - cost <= 0.0;
                {
                    let s = &mut self.shields[si];
                    s.integrity = (s.integrity - cost).max(0.0);
                    s.flash = 1.0;
                    if broken {
                        s.active = false;
                    }
                }
                let pos = p.pos;
                let force = p.force;
                {
                    let p = &mut self.projectiles[i];
                    // Reflexão especular com leve ganho de
                    // velocidade (o escudo devolve com juros),
                    // força um pouco menor a cada troca.
                    p.vel = (p.vel - normal * (2.0 * vn)) * 1.07;
                    p.pos = center + normal * (radius + p.radius + 2.0);
                    p.owner = owner;
                    p.owner_immune = 0.30;
                    p.dodged_by = None;
                    p.force = (p.force * 0.92).max(0.2);
                    p.trail.clear();
                    p.trail.push(p.pos);
                }
                hits.push(ProjectileHit::Reflected {
                    owner: owner as usize,
                    pos,
                    force,
                });
                if broken {
                    hits.push(ProjectileHit::ShieldBroken {
                        owner: owner as usize,
                        pos: center,
                    });
                }
                reflected = true;
                break;
            }
            if reflected {
                i += 1;
                continue;
            }

            // Personagem: dono imune no instante do tiro; quem
            // esquiva (Dodge) deixa a esfera atravessar; KO não
            // apanha de novo.
            let mut consumed = false;
            for (ai, a) in actors.iter().enumerate() {
                let p = &self.projectiles[i];
                if ai as u32 == p.owner && p.owner_immune > 0.0 {
                    continue;
                }
                if a.ko {
                    continue;
                }
                if p.pos.distance(a.center) > a.radius + p.radius {
                    continue;
                }
                if a.dodging {
                    if p.dodged_by != Some(ai as u32) {
                        let pos = p.pos;
                        self.projectiles[i].dodged_by = Some(ai as u32);
                        hits.push(ProjectileHit::Dodged { idx: ai, pos });
                    }
                    continue;
                }
                hits.push(ProjectileHit::Actor {
                    idx: ai,
                    pos: p.pos,
                    vel: p.vel,
                    force: p.force,
                    damage: p.damage(),
                });
                consumed = true;
                break;
            }
            if consumed {
                self.projectiles.remove(i);
                continue;
            }

            // Objeto físico: impulso na caixa/barril/bola (o
            // render aplica no corpo rígido de verdade).
            for (bi, b) in bodies.iter().enumerate() {
                if b.held {
                    continue;
                }
                let p = &self.projectiles[i];
                let cx = p.pos.x.clamp(b.center.x - b.half.x, b.center.x + b.half.x);
                let cy = p.pos.y.clamp(b.center.y - b.half.y, b.center.y + b.half.y);
                if Vec2::new(cx, cy).distance(p.pos) <= p.radius {
                    hits.push(ProjectileHit::Body {
                        idx: bi,
                        pos: p.pos,
                        vel: p.vel,
                        force: p.force,
                    });
                    consumed = true;
                    break;
                }
            }
            if consumed {
                self.projectiles.remove(i);
                continue;
            }

            // Ricochete: chão e paredes devolvem a esfera
            // perdendo energia; sem ricochetes (ou devagar
            // demais), ela explode no impacto.
            let p = &mut self.projectiles[i];
            let mut bounced = false;
            if p.pos.y + p.radius >= self.ground_y && p.vel.y > 0.0 {
                p.pos.y = self.ground_y - p.radius;
                if p.bounces >= p.max_bounces || p.vel.y < 180.0 * self.scale {
                    hits.push(ProjectileHit::Exploded {
                        pos: p.pos,
                        force: p.force,
                    });
                    remove = true;
                } else {
                    p.vel.y = -p.vel.y * 0.72;
                    p.vel.x *= 0.88;
                    p.bounces += 1;
                    bounced = true;
                }
            }
            if !remove {
                let margin = 10.0 * self.scale;
                if p.pos.x - p.radius <= margin && p.vel.x < 0.0 {
                    p.pos.x = margin + p.radius;
                    p.vel.x = -p.vel.x * 0.78;
                    p.bounces += 1;
                    bounced = true;
                } else if p.pos.x + p.radius >= self.width - margin && p.vel.x > 0.0 {
                    p.pos.x = self.width - margin - p.radius;
                    p.vel.x = -p.vel.x * 0.78;
                    p.bounces += 1;
                    bounced = true;
                }
                if bounced {
                    let (pos, bounces) = (p.pos, p.bounces);
                    hits.push(ProjectileHit::Ricochet { pos, bounces });
                }
            }
            if remove {
                self.projectiles.remove(i);
                continue;
            }
            i += 1;
        }
    }
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(tiny_skia::Color::from_rgba8(c.r, c.g, c.b, c.a));
    p.anti_alias = true;
    p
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

/// Desenha escudos (bolha com integridade visível) e projéteis
/// (brilho em camadas + rastro + núcleo branco).
pub fn draw_projectiles(pixmap: &mut Pixmap, world: &ProjectileWorld, offset: Vec2, time: f32) {
    let s = world.scale;
    for sh in &world.shields {
        if !sh.active {
            continue;
        }
        let c = sh.center + offset;
        let pulse = 1.0 + (time * 6.0).sin() * 0.02 + sh.flash * 0.10;
        let r = sh.radius * pulse;
        // Véu da bolha + anel principal + anel interno girando.
        circle(
            pixmap,
            c,
            r,
            sh.color.with_alpha((34.0 + sh.flash * 90.0) as u8),
            None,
        );
        circle(
            pixmap,
            c,
            r,
            Color::rgba(0, 0, 0, 0),
            Some(((3.0 + sh.flash * 5.0) * s, sh.color.with_alpha(215))),
        );
        circle(
            pixmap,
            c,
            r * 0.86,
            Color::rgba(0, 0, 0, 0),
            Some((1.6 * s, sh.color.with_alpha(110))),
        );
        // Segmentos do anel: quantos restam = integridade.
        let segments = 12;
        let lit = (sh.integrity * segments as f32).ceil() as usize;
        for k in 0..segments {
            let a0 = time * 0.7 + k as f32 / segments as f32 * std::f32::consts::TAU;
            let a1 = a0 + std::f32::consts::TAU / segments as f32 * 0.62;
            let col = if k < lit {
                sh.color.lighten(0.35).with_alpha(235)
            } else {
                Color::rgba(120, 130, 150, 70)
            };
            let p0 = c + Vec2::new(a0.cos(), a0.sin()) * r;
            let p1 = c + Vec2::new(a1.cos(), a1.sin()) * r;
            line(pixmap, p0, p1, 5.0 * s, col);
        }
        // Brilho especular no topo da bolha.
        circle(
            pixmap,
            c + Vec2::new(-r * 0.38, -r * 0.52),
            r * 0.16,
            Color::rgba(255, 255, 255, 70),
            None,
        );
    }
    for p in &world.projectiles {
        // Rastro: riscos cada vez mais finos e transparentes.
        let n = p.trail.len();
        for (k, tp) in p.trail.iter().enumerate() {
            if k + 1 >= n {
                break;
            }
            let t = k as f32 / n.max(1) as f32;
            let a = *tp + offset;
            let b = p.trail[k + 1] + offset;
            line(
                pixmap,
                a,
                b,
                (2.0 + t * p.radius * 0.85).max(1.0),
                p.color.with_alpha((30.0 + t * 120.0) as u8),
            );
        }
        let c = p.pos + offset;
        let flicker = 1.0 + (time * 34.0 + p.pos.x * 0.05).sin() * 0.10;
        let r = p.radius * flicker;
        // Halo, corpo, núcleo quente e faíscas orbitando.
        circle(pixmap, c, r * 2.15, p.color.with_alpha(46), None);
        circle(pixmap, c, r * 1.45, p.color.with_alpha(110), None);
        circle(pixmap, c, r, p.color.with_alpha(235), None);
        circle(
            pixmap,
            c,
            r * 0.58,
            p.color.lighten(0.55).with_alpha(255),
            None,
        );
        circle(pixmap, c, r * 0.30, Color::rgba(255, 255, 255, 255), None);
        for k in 0..3 {
            let a = time * 11.0 + k as f32 * std::f32::consts::TAU / 3.0;
            let sp = c + Vec2::new(a.cos(), a.sin()) * r * 1.55;
            circle(
                pixmap,
                sp,
                (2.6 * s).max(1.0),
                p.color.lighten(0.4).with_alpha(220),
                None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> ProjectileWorld {
        ProjectileWorld::new(1280.0, 576.0, 1.0)
    }
    fn no_targets() -> (Vec<ActorTarget>, Vec<BodyTarget>) {
        (Vec::new(), Vec::new())
    }
    fn actor(x: f32, dodging: bool) -> ActorTarget {
        ActorTarget {
            center: Vec2::new(x, 480.0),
            radius: 52.0,
            dodging,
            ko: false,
        }
    }
    const BLUE: Color = Color::rgba(80, 195, 255, 255);
    const PURPLE: Color = Color::rgba(195, 70, 255, 255);

    #[test]
    fn trajetoria_curva_com_gravidade_e_reta_no_espaco() {
        let (a, b) = no_targets();
        let mut w = world();
        w.fire(0, Vec2::new(200.0, 300.0), Vec2::new(700.0, 0.0), 2.0, BLUE);
        for _ in 0..24 {
            w.step(1.0 / 24.0, &a, &b);
        }
        let p = &w.projectiles[0];
        assert!(p.pos.x > 800.0, "voou para a frente: {}", p.pos.x);
        assert!(p.pos.y > 430.0, "gravidade curvou para baixo: {}", p.pos.y);
        assert!(p.trail.len() > 4, "rastro registrado");

        let mut w = world();
        w.gravity_factor = 0.0;
        w.fire(0, Vec2::new(200.0, 300.0), Vec2::new(700.0, 0.0), 2.0, BLUE);
        for _ in 0..12 {
            w.step(1.0 / 24.0, &a, &b);
        }
        assert!(
            (w.projectiles[0].pos.y - 300.0).abs() < 1.0,
            "no espaço vai reto"
        );
    }

    #[test]
    fn ricochete_no_chao_e_na_parede_perde_energia() {
        let (a, b) = no_targets();
        let mut w = world();
        w.fire(
            0,
            Vec2::new(300.0, 480.0),
            Vec2::new(520.0, 260.0),
            2.0,
            BLUE,
        );
        let mut ricochets = 0;
        let mut exploded = false;
        for _ in 0..24 * 4 {
            for h in w.step(1.0 / 24.0, &a, &b) {
                match h {
                    ProjectileHit::Ricochet { .. } => ricochets += 1,
                    ProjectileHit::Exploded { .. } => exploded = true,
                    _ => {}
                }
            }
            if w.projectiles.is_empty() {
                break;
            }
        }
        assert!(ricochets >= 2, "ricocheteou no chão/parede: {ricochets}");
        assert!(exploded, "sem ricochetes sobrando, explode no impacto");
        assert!(w.projectiles.is_empty());
    }

    #[test]
    fn escudo_reflete_de_volta_e_gasta_integridade() {
        let mut w = world();
        w.shield_on(1, PURPLE);
        w.fire(0, Vec2::new(300.0, 480.0), Vec2::new(760.0, 0.0), 2.2, BLUE);
        let actors = vec![actor(300.0, false), actor(900.0, false)];
        let mut reflected = false;
        for _ in 0..24 {
            for h in w.step(1.0 / 24.0, &actors, &[]) {
                if matches!(h, ProjectileHit::Reflected { owner: 1, .. }) {
                    reflected = true;
                }
            }
            if reflected {
                break;
            }
        }
        assert!(reflected, "escudo refletiu");
        let p = &w.projectiles[0];
        assert!(p.vel.x < -500.0, "voltou para quem atirou: {}", p.vel.x);
        assert_eq!(p.owner, 1, "dono passa a ser quem refletiu");
        let sh = w.shield_of(1).unwrap();
        assert!(
            sh.integrity < 0.92,
            "reflexão gastou o escudo: {}",
            sh.integrity
        );
        assert!(sh.active, "escudo segue de pé");
    }

    #[test]
    fn escudo_quebra_apos_reflexoes_fortes() {
        let mut w = world();
        w.shield_on(1, PURPLE);
        let actors = vec![actor(200.0, false), actor(900.0, false)];
        let mut broken = false;
        for _ in 0..8 {
            w.projectiles.clear();
            w.fire(0, Vec2::new(700.0, 480.0), Vec2::new(900.0, 0.0), 6.0, BLUE);
            for _ in 0..12 {
                for h in w.step(1.0 / 24.0, &actors, &[]) {
                    if matches!(h, ProjectileHit::ShieldBroken { owner: 1, .. }) {
                        broken = true;
                    }
                }
            }
            if broken {
                break;
            }
        }
        assert!(broken, "escudo quebrou de tanto refletir tiro forte");
        assert!(!w.shield_of(1).unwrap().active);
    }

    #[test]
    fn acerta_personagem_mas_nao_o_dono_nem_quem_esquiva() {
        // Acerto normal com dano ∝ força.
        let mut w = world();
        w.fire(0, Vec2::new(300.0, 480.0), Vec2::new(800.0, 0.0), 3.0, BLUE);
        let actors = vec![actor(300.0, false), actor(800.0, false)];
        let mut hit = None;
        for _ in 0..24 {
            for h in w.step(1.0 / 24.0, &actors, &[]) {
                if let ProjectileHit::Actor { idx, damage, .. } = h {
                    hit = Some((idx, damage));
                }
            }
        }
        let (idx, damage) = hit.expect("acertou o alvo");
        assert_eq!(idx, 1);
        assert!((damage - 19.5).abs() < 0.1, "dano da força 3: {damage}");

        // Esquiva: atravessa sem dano, evento Dodged uma vez.
        let mut w = world();
        w.fire(0, Vec2::new(300.0, 480.0), Vec2::new(800.0, 0.0), 3.0, BLUE);
        let actors = vec![actor(300.0, false), actor(800.0, true)];
        let mut dodges = 0;
        let mut hits = 0;
        for _ in 0..24 {
            for h in w.step(1.0 / 24.0, &actors, &[]) {
                match h {
                    ProjectileHit::Dodged { .. } => dodges += 1,
                    ProjectileHit::Actor { .. } => hits += 1,
                    _ => {}
                }
            }
        }
        assert_eq!(dodges, 1);
        assert_eq!(hits, 0);
    }

    #[test]
    fn acerta_objeto_fisico_e_rajada_abre_em_leque() {
        let mut w = world();
        w.fire(0, Vec2::new(300.0, 480.0), Vec2::new(800.0, 0.0), 2.0, BLUE);
        let bodies = vec![BodyTarget {
            center: Vec2::new(800.0, 542.0),
            half: Vec2::new(34.0, 34.0),
            held: false,
        }];
        // Mira um pouco para baixo para pegar a caixa no chão.
        w.projectiles[0].vel = Vec2::new(800.0, 120.0);
        let mut body_hit = false;
        for _ in 0..24 {
            for h in w.step(1.0 / 24.0, &[], &bodies) {
                if matches!(h, ProjectileHit::Body { idx: 0, .. }) {
                    body_hit = true;
                }
            }
        }
        assert!(body_hit, "esfera bateu na caixa");

        let mut w = world();
        let fired = w.volley(
            0,
            Vec2::new(300.0, 400.0),
            Vec2::new(760.0, 0.0),
            3.0,
            5,
            BLUE,
        );
        assert_eq!(fired, 5);
        let vys: Vec<f32> = w.projectiles.iter().map(|p| p.vel.y).collect();
        assert!(vys[0] < -150.0 && vys[4] > 150.0, "leque aberto: {vys:?}");
        assert!(w.projectiles[2].force < 3.0, "força dividida na rajada");
    }

    #[test]
    fn passo_fixo_deterministico_em_qualquer_fps() {
        let (a, b) = no_targets();
        let run = |steps: usize, dt: f32| {
            let mut w = world();
            w.fire(
                0,
                Vec2::new(200.0, 300.0),
                Vec2::new(650.0, -180.0),
                2.0,
                BLUE,
            );
            for _ in 0..steps {
                w.step(dt, &a, &b);
            }
            w.projectiles[0].pos
        };
        let p24 = run(24, 1.0 / 24.0);
        let p60 = run(60, 1.0 / 60.0);
        let p7 = run(7, 1.0 / 7.0);
        assert!(p24.distance(p60) < 2.0, "24 vs 60 fps: {p24:?} {p60:?}");
        assert!(p24.distance(p7) < 6.0, "24 vs 7 fps: {p24:?} {p7:?}");
    }
}
