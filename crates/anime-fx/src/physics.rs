//! Núcleo de corpos rígidos 2D (P1 do mapa de física do Jhonatan,
//! 22h02): massa, momento linear/angular, inércia, impulso com
//! restituição, atrito estático/dinâmico, torque pelo ponto de
//! contato, dormência (sleep) e passo fixo determinístico com
//! acumulador (o resultado não depende do fps do render).
//!
//! Os corpos são os objetos físicos da rua (P5): caixas de madeira
//! empilháveis que quebram em tábuas, barris (explosivos quando a
//! integridade zera), bolas que quicam e rolam e tábuas. Tudo que
//! aparece tem massa própria, pode ser empurrado pelo soco/chute,
//! lançado por explosão e destruído — princípio das 22h08.
//! Determinístico; seek para trás reconstrói o mundo vazio.

use anime_core::{Color, Vec2};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Passo fixo da simulação (240 Hz): estável para pilhas e igual
/// em qualquer fps, porque o acumulador fatia o dt do frame.
pub const PHYSICS_DT: f32 = 1.0 / 240.0;
/// Gravidade da rua em px/s² (mesma ordem do rig dos atores).
pub const GRAVITY: f32 = 1850.0;
const MAX_BODIES: usize = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    Crate,
    Barrel,
    Ball,
    Plank,
}

impl BodyKind {
    /// (meia-largura, meia-altura, massa, restituição, atrito) na
    /// escala 1 (roteiro 1280×720). Bola é círculo de raio = meia-altura.
    fn specs(self) -> (f32, f32, f32, f32, f32) {
        match self {
            BodyKind::Crate => (34.0, 34.0, 14.0, 0.18, 0.75),
            BodyKind::Barrel => (27.0, 40.0, 22.0, 0.25, 0.65),
            BodyKind::Ball => (26.0, 26.0, 5.0, 0.72, 0.28),
            BodyKind::Plank => (52.0, 9.0, 7.0, 0.22, 0.70),
        }
    }
    pub fn is_circle(self) -> bool {
        matches!(self, BodyKind::Ball)
    }
}

#[derive(Debug, Clone)]
pub struct RigidBody {
    pub kind: BodyKind,
    /// Centro de massa.
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub ang_vel: f32,
    pub half: Vec2,
    pub mass: f32,
    pub inv_mass: f32,
    pub inertia: f32,
    pub inv_inertia: f32,
    pub restitution: f32,
    /// Atrito estático / dinâmico (Coulomb).
    pub friction_static: f32,
    pub friction_dynamic: f32,
    /// 1 = inteiro; rachaduras aparecem conforme cai; 0 = quebra.
    pub integrity: f32,
    pub sleeping: bool,
    sleep_timer: f32,
    supported: bool,
    /// Variante visual determinística (tom da madeira, cor da bola).
    pub variant: u32,
    /// Ator (índice) que está segurando/carregando este corpo
    /// (P2): enquanto segurado, ele acompanha as mãos, não cai,
    /// não colide e não recebe golpe/explosão — só sai no
    /// arremesso/soltura.
    pub held_by: Option<u32>,
}

impl RigidBody {
    fn new(kind: BodyKind, pos: Vec2, scale: f32, variant: u32) -> Self {
        let (hw, hh, mass, restitution, friction) = kind.specs();
        let half = Vec2::new(hw * scale, hh * scale);
        // Inércia de caixa sólida / disco sólido.
        let inertia = if kind.is_circle() {
            0.5 * mass * half.y * half.y
        } else {
            mass * (4.0 * half.x * half.x + 4.0 * half.y * half.y) / 12.0
        };
        Self {
            kind,
            pos,
            vel: Vec2::ZERO,
            angle: 0.0,
            ang_vel: 0.0,
            half,
            mass,
            inv_mass: 1.0 / mass,
            inertia,
            inv_inertia: 1.0 / inertia,
            restitution,
            friction_static: friction,
            friction_dynamic: friction * if kind.is_circle() { 0.45 } else { 0.82 },
            integrity: 1.0,
            sleeping: false,
            sleep_timer: 0.0,
            supported: false,
            variant,
            held_by: None,
        }
    }

    pub fn momentum(&self) -> Vec2 {
        self.vel * self.mass
    }
    pub fn kinetic_energy(&self) -> f32 {
        0.5 * self.mass * self.vel.length_sq() + 0.5 * self.inertia * self.ang_vel * self.ang_vel
    }
    pub fn speed(&self) -> f32 {
        self.vel.length()
    }
    /// Eixos locais (u = direita do corpo, v = baixo do corpo).
    fn axes(&self) -> (Vec2, Vec2) {
        let (s, c) = self.angle.sin_cos();
        (Vec2::new(c, s), Vec2::new(-s, c))
    }
    fn corners(&self) -> [Vec2; 4] {
        let (u, v) = self.axes();
        [
            self.pos - u * self.half.x - v * self.half.y,
            self.pos + u * self.half.x - v * self.half.y,
            self.pos + u * self.half.x + v * self.half.y,
            self.pos - u * self.half.x + v * self.half.y,
        ]
    }
    fn support(&self, dir: Vec2) -> Vec2 {
        if self.kind.is_circle() {
            return self.pos + dir.normalized() * self.half.y;
        }
        let mut best = self.pos;
        let mut best_d = f32::MIN;
        for c in self.corners() {
            let d = dot(c - self.pos, dir);
            if d > best_d {
                best_d = d;
                best = c;
            }
        }
        best
    }
    fn point_vel(&self, p: Vec2) -> Vec2 {
        let r = p - self.pos;
        self.vel + Vec2::new(-r.y, r.x) * self.ang_vel
    }
    /// Impulso aplicado num ponto: muda velocidade E rotação
    /// (empurrar no topo gira, empurrar no centro só translada).
    pub fn apply_impulse(&mut self, impulse: Vec2, at: Vec2) {
        self.wake();
        self.vel += impulse * self.inv_mass;
        let r = at - self.pos;
        self.ang_vel += cross(r, impulse) * self.inv_inertia;
    }
    pub fn is_held(&self) -> bool {
        self.held_by.is_some()
    }
    pub fn wake(&mut self) {
        self.sleeping = false;
        self.sleep_timer = 0.0;
    }
}

fn dot(a: Vec2, b: Vec2) -> f32 {
    a.x * b.x + a.y * b.y
}
fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

#[derive(Debug, Clone, Default)]
pub struct PhysicsReport {
    /// Corpos que receberam impulso relevante.
    pub moved: usize,
    /// Caixas que quebraram em tábuas neste golpe.
    pub broken: usize,
    /// Barris que explodiram (posição p/ FX e onda secundária).
    pub exploded: Vec<Vec2>,
    pub damage: f32,
}

impl PhysicsReport {
    pub fn any(&self) -> bool {
        self.moved > 0 || self.broken > 0 || !self.exploded.is_empty()
    }
}

struct Contact {
    a: usize,
    /// None = chão/parede (massa infinita).
    b: Option<usize>,
    normal: Vec2,
    point: Vec2,
    penetration: f32,
}

#[derive(Debug, Clone)]
pub struct PhysicsWorld {
    pub bodies: Vec<RigidBody>,
    pub width: f32,
    pub ground_y: f32,
    pub scale: f32,
    /// 1 = rua; 0,16 = Lua; ~0 = espaço (vem do cosmos).
    pub gravity_factor: f32,
    /// Terreno (P7/P8): (esquerda, direita, tração) do chão —
    /// gelo desliza o corpo, lama segura. Quem simula injeta
    /// das zonas do ambiente a cada frame.
    pub terrain_zones: Vec<(f32, f32, f32)>,
    /// Água (P7): (esquerda, direita, superfície_y, profundidade)
    /// para empuxo e arrasto nos corpos submersos.
    pub water_zones: Vec<(f32, f32, f32, f32)>,
    /// Rio (06h12): (esquerda, direita, superfície_y, fluxo px/s)
    /// — corpo submerso/boiando é levado pela correnteza.
    pub current_zones: Vec<(f32, f32, f32, f32)>,
    accumulator: f32,
    next_variant: u32,
}

impl PhysicsWorld {
    pub fn new(width: f32, ground_y: f32, scale: f32) -> Self {
        Self {
            bodies: Vec::new(),
            width,
            ground_y,
            scale,
            gravity_factor: 1.0,
            terrain_zones: Vec::new(),
            water_zones: Vec::new(),
            current_zones: Vec::new(),
            accumulator: 0.0,
            next_variant: 0,
        }
    }

    pub fn total_momentum(&self) -> Vec2 {
        self.bodies
            .iter()
            .fold(Vec2::ZERO, |acc, b| acc + b.momentum())
    }
    pub fn total_kinetic_energy(&self) -> f32 {
        self.bodies.iter().map(|b| b.kinetic_energy()).sum()
    }
    pub fn sleeping_count(&self) -> usize {
        self.bodies.iter().filter(|b| b.sleeping).count()
    }

    /// Nasce um objeto com o centro em `pos` (coordenadas do mundo
    /// já escaladas). Devolve o índice, ou None se lotou.
    pub fn spawn(&mut self, kind: BodyKind, pos: Vec2, vel: Vec2) -> Option<usize> {
        if self.bodies.len() >= MAX_BODIES {
            return None;
        }
        let variant = self.next_variant;
        self.next_variant += 1;
        let mut body = RigidBody::new(kind, pos, self.scale, variant);
        body.vel = vel;
        self.bodies.push(body);
        Some(self.bodies.len() - 1)
    }

    /// Pirâmide/pilha de caixas centrada em `x` sobre o chão:
    /// base com `rows` caixas, uma a menos por andar.
    pub fn spawn_stack(&mut self, x: f32, rows: usize) -> usize {
        let rows = rows.clamp(1, 6);
        let (hw, hh, ..) = BodyKind::Crate.specs();
        let step = (hw * 2.0 + 1.5) * self.scale;
        let mut made = 0;
        for row in 0..rows {
            let count = rows - row;
            let y = self.ground_y - hh * self.scale - (row as f32) * (hh * 2.0 + 1.5) * self.scale;
            for i in 0..count {
                let cx = x + (i as f32 - (count as f32 - 1.0) * 0.5) * step;
                if self
                    .spawn(BodyKind::Crate, Vec2::new(cx, y), Vec2::ZERO)
                    .is_some()
                {
                    made += 1;
                }
            }
        }
        made
    }

    pub fn clear(&mut self) {
        self.bodies.clear();
    }

    /// Índice do corpo que `holder` está carregando, se houver.
    pub fn held_index(&self, holder: u32) -> Option<usize> {
        self.bodies.iter().position(|b| b.held_by == Some(holder))
    }

    /// Agarra (P2) o corpo livre mais perto de `reach_center`,
    /// desde que esteja a no máximo `max_dist` dele e não seja
    /// pesado demais para levantar (massa ≤ 30: caixa, bola,
    /// tábua e até o barril). Quem já carrega algo não agarra
    /// outro. Devolve (massa, meia-extensão) do corpo agarrado.
    pub fn grab_nearest(
        &mut self,
        holder: u32,
        reach_center: Vec2,
        max_dist: f32,
    ) -> Option<(f32, Vec2)> {
        if self.held_index(holder).is_some() {
            return None;
        }
        let mut best: Option<(usize, f32)> = None;
        for (i, body) in self.bodies.iter().enumerate() {
            if body.is_held() || body.mass > 30.0 {
                continue;
            }
            let d = body.pos.distance(reach_center);
            if d <= max_dist && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((i, d));
            }
        }
        let (i, _) = best?;
        let body = &mut self.bodies[i];
        body.held_by = Some(holder);
        body.vel = Vec2::ZERO;
        body.ang_vel = 0.0;
        body.sleeping = false;
        body.sleep_timer = 0.0;
        Some((body.mass, body.half))
    }

    /// Corpo carregado acompanha as mãos: centro na âncora,
    /// velocidade do ator (para o arremesso herdar o embalo) e
    /// rotação endireitando devagar (caixa torta se ajeita).
    pub fn update_held(&mut self, holder: u32, anchor: Vec2, actor_vel: Vec2, dt: f32) {
        if let Some(i) = self.held_index(holder) {
            let body = &mut self.bodies[i];
            // Sobe às mãos com inércia (pesado demora mais a
            // levantar; andando, atrasa um tico atrás das mãos).
            let rate = 14.0 / (1.0 + body.mass / 20.0);
            let k = 1.0 - (-rate * dt.max(0.0)).exp();
            body.pos += (anchor - body.pos) * k;
            body.vel = actor_vel;
            body.ang_vel = 0.0;
            // Ângulo volta ao múltiplo de 90° mais próximo.
            let target =
                (body.angle / std::f32::consts::FRAC_PI_2).round() * std::f32::consts::FRAC_PI_2;
            let k = 1.0 - (-7.0 * dt.max(0.0)).exp();
            body.angle += (target - body.angle) * k;
            body.sleeping = false;
        }
    }

    /// Solta/arremessa o corpo carregado com a velocidade e o
    /// giro dados; a gravidade volta a mandar nele. Devolve a
    /// massa do que saiu das mãos.
    pub fn release_held(&mut self, holder: u32, vel: Vec2, ang_vel: f32) -> Option<f32> {
        let i = self.held_index(holder)?;
        let body = &mut self.bodies[i];
        body.held_by = None;
        body.vel = vel;
        body.ang_vel = ang_vel;
        body.wake();
        Some(body.mass)
    }

    /// Impulso radial de explosão: falloff linear pelo raio, força
    /// vira impulso ∝ massa (objeto pesado sai mais devagar que o
    /// leve com a mesma onda) e dano à integridade. Barril com
    /// integridade zerada EXPLODE (posição no relatório p/ cadeia).
    pub fn apply_blast(&mut self, center: Vec2, radius: f32, force: f32) -> PhysicsReport {
        let mut report = PhysicsReport::default();
        for body in &mut self.bodies {
            if body.is_held() {
                continue; // nas mãos do ator: a onda não arranca
            }
            let delta = body.pos - center;
            let dist = delta.length().max(1.0);
            if dist > radius {
                continue;
            }
            let falloff = 1.0 - dist / radius;
            let dir = Vec2::new(delta.x / dist, delta.y / dist - 0.55).normalized();
            let impulse = dir * (force * 540.0 * falloff * body.mass.sqrt() * self.scale);
            let at = body.pos + Vec2::new(0.0, -body.half.y * 0.4);
            body.apply_impulse(impulse, at);
            // Barril é tanque de combustível: a mesma onda que só
            // racha a caixa detona o barril (cadeia de explosões).
            let dmg = force
                * 0.16
                * falloff
                * if body.kind == BodyKind::Barrel {
                    2.4
                } else {
                    1.0
                };
            body.integrity -= dmg;
            report.damage += dmg;
            report.moved += 1;
        }
        self.collect_broken(&mut report);
        report
    }

    /// Golpe de soco/chute num ponto: acerta os corpos ao alcance,
    /// impulso na direção do golpe com torque (caixa gira ao voar).
    pub fn apply_impact(&mut self, point: Vec2, force: f32, dir: f32) -> PhysicsReport {
        let mut report = PhysicsReport::default();
        for body in &mut self.bodies {
            if body.is_held() {
                continue;
            }
            let reach = body.half.x.max(body.half.y) + 46.0 * self.scale;
            if body.pos.distance(point) > reach {
                continue;
            }
            if (body.pos.x - point.x) * dir < -30.0 * self.scale {
                continue;
            }
            let impulse =
                Vec2::new(dir * force * 620.0, -force * 330.0) * (body.mass.sqrt() * self.scale);
            body.apply_impulse(impulse, point);
            let dmg = force * 0.30;
            body.integrity -= dmg;
            report.damage += dmg;
            report.moved += 1;
        }
        self.collect_broken(&mut report);
        report
    }

    /// Ator correndo empurra o objeto que está no caminho (massa
    /// manda: bola sai voando, barril mal se mexe).
    pub fn push_from_actor(&mut self, actor_pos: Vec2, actor_vel: Vec2) {
        if actor_vel.x.abs() < 90.0 * self.scale {
            return;
        }
        for body in &mut self.bodies {
            if body.is_held() {
                continue;
            }
            let dx = body.pos.x - actor_pos.x;
            let dy = (actor_pos.y - body.half.y) - body.pos.y;
            if dx.abs() < 58.0 * self.scale
                && dy.abs() < 90.0 * self.scale
                && dx * actor_vel.x > 0.0
            {
                let target = actor_vel.x * (14.0 / (14.0 + body.mass)).sqrt();
                if (body.vel.x - target) * actor_vel.x.signum() < 0.0 {
                    body.wake();
                    body.vel.x += (target - body.vel.x) * 0.35;
                    body.ang_vel += actor_vel.x.signum() * 0.6;
                }
            }
        }
    }

    /// Quebra quem zerou a integridade: caixa vira 3 tábuas físicas,
    /// barril explode (sem corpo), bola/tábua só somem do relatório.
    fn collect_broken(&mut self, report: &mut PhysicsReport) {
        let mut i = 0;
        while i < self.bodies.len() {
            if self.bodies[i].is_held() {
                i += 1; // carregado não quebra na mão
                continue;
            }
            if self.bodies[i].integrity > 0.0 || self.bodies[i].kind == BodyKind::Ball {
                if self.bodies[i].integrity <= 0.0 {
                    self.bodies[i].integrity = 0.05; // bola não quebra
                }
                i += 1;
                continue;
            }
            let dead = self.bodies.remove(i);
            match dead.kind {
                BodyKind::Barrel => report.exploded.push(dead.pos),
                BodyKind::Crate => {
                    report.broken += 1;
                    for k in 0..3 {
                        let off = Vec2::new(
                            (k as f32 - 1.0) * 20.0 * self.scale,
                            -k as f32 * 8.0 * self.scale,
                        );
                        if let Some(idx) = self.spawn(BodyKind::Plank, dead.pos + off, dead.vel) {
                            let plank = &mut self.bodies[idx];
                            plank.angle = dead.angle + (k as f32 - 1.0) * 0.5;
                            plank.ang_vel = dead.ang_vel + (k as f32 - 1.0) * 2.2;
                            plank.integrity = 0.6;
                        }
                    }
                }
                _ => report.broken += 1,
            }
        }
    }

    /// Avança `dt` em passos fixos de 240 Hz (acumulador): 30, 60 ou
    /// 24 fps de render produzem a MESMA trajetória.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.accumulator = (self.accumulator + dt).min(0.25);
        while self.accumulator >= PHYSICS_DT {
            self.accumulator -= PHYSICS_DT;
            self.substep(PHYSICS_DT);
        }
    }

    fn substep(&mut self, dt: f32) {
        let gravity = GRAVITY * self.scale * self.gravity_factor;
        // Água acorda quem dormia no fundo: empuxo levanta.
        let water_zones = self.water_zones.clone();
        if !water_zones.is_empty() {
            for body in &mut self.bodies {
                if body.sleeping
                    && !body.is_held()
                    && Self::submersion_in(&water_zones, body) > 0.35
                {
                    body.wake();
                }
            }
        }
        for body in &mut self.bodies {
            body.supported = false;
            if body.sleeping || body.is_held() {
                continue; // segurado: posição é das mãos, sem gravidade
            }
            body.vel.y += gravity * dt;
            // Empuxo e arrasto da água (P7): fração submersa do
            // corpo empurra para cima ∝ volume e densidade do
            // material — bola e tábua boiam alto, barril cheio
            // mal boia, caixa boia com a tampa fora.
            let sub = Self::submersion_in(&water_zones, body);
            if sub > 0.0 {
                let buoyancy = match body.kind {
                    BodyKind::Ball => 1.45,
                    BodyKind::Plank => 1.35,
                    BodyKind::Crate => 1.22,
                    BodyKind::Barrel => 1.02,
                };
                body.vel.y -= gravity * buoyancy * sub * dt;
                let drag = (-2.4 * sub * dt).exp();
                body.vel = body.vel * drag;
                // Correnteza do rio leva quem boia/submerge:
                // velocidade horizontal converge para o fluxo.
                for &(l, r, surface, flow) in &self.current_zones.clone() {
                    if body.pos.x >= l && body.pos.x <= r && body.pos.y + body.half.y > surface {
                        let k = 1.0 - (-2.8 * sub * dt).exp();
                        body.vel.x += (flow - body.vel.x) * k;
                        body.ang_vel += flow.signum() * 0.35 * sub * dt;
                    }
                }
                body.ang_vel *= (-3.0 * sub * dt).exp();
            }
            // Arrasto leve do ar (exponencial, estável).
            let drag = (-0.06 * dt).exp();
            body.vel = body.vel * drag;
            body.ang_vel *= (-0.25 * dt).exp();
            body.pos += body.vel * dt;
            body.angle += body.ang_vel * dt;
        }
        let contacts = self.collect_contacts();
        // Acorda quem dormia e foi atingido por corpo rápido.
        for c in &contacts {
            if let Some(b) = c.b {
                let (va, vb) = (self.bodies[c.a].speed(), self.bodies[b].speed());
                if self.bodies[c.a].sleeping && vb > 70.0 * self.scale {
                    self.bodies[c.a].wake();
                }
                if self.bodies[b].sleeping && va > 70.0 * self.scale {
                    self.bodies[b].wake();
                }
            }
        }
        for _ in 0..10 {
            for c in &contacts {
                self.solve_contact(c);
            }
        }
        for c in &contacts {
            self.correct_position(c);
            // Normal a->b para baixo = b (ou chão) apoia a.
            if c.normal.y > 0.6 {
                self.bodies[c.a].supported = true;
            }
            if let Some(b) = c.b {
                if c.normal.y < -0.6 {
                    self.bodies[b].supported = true;
                }
            }
        }
        // Apoiado: rotação amortece forte (caixa deslizando não
        // vira cambalhota infinita; pilha assenta).
        for body in &mut self.bodies {
            if body.supported && !body.kind.is_circle() {
                body.ang_vel *= (-4.0 * dt).exp();
            }
        }
        // Dano por impacto forte no chão/parede (caixa caindo racha).
        let mut report = PhysicsReport::default();
        for body in &mut self.bodies {
            if body.supported && body.vel.y.abs() < 1.0 {
                // pouso já resolvido; dano vem do solver via velocidade prévia
            }
            // Dormência: apoiado e quase parado por 0,6 s => dorme
            // (pilha para de tremer e economiza solver).
            if body.supported && body.speed() < 14.0 * self.scale && body.ang_vel.abs() < 0.12 {
                body.sleep_timer += dt;
                if body.sleep_timer > 0.6 && !body.sleeping {
                    body.sleeping = true;
                    body.vel = Vec2::ZERO;
                    body.ang_vel = 0.0;
                }
            } else if !body.sleeping {
                body.sleep_timer = 0.0;
            }
        }
        self.collect_broken(&mut report);
    }

    /// Fração submersa 0..=1 do corpo nas zonas de água.
    fn submersion_in(zones: &[(f32, f32, f32, f32)], body: &RigidBody) -> f32 {
        let mut best = 0.0_f32;
        for &(left, right, surface_y, _depth) in zones {
            if body.pos.x < left || body.pos.x > right {
                continue;
            }
            let bottom = body.pos.y + body.half.y;
            let frac = ((bottom - surface_y) / (2.0 * body.half.y)).clamp(0.0, 1.0);
            best = best.max(frac);
        }
        best
    }

    /// Tração do chão no ponto (1 = rua seca).
    fn traction_at(&self, x: f32) -> f32 {
        for &(left, right, traction) in &self.terrain_zones {
            if x >= left && x <= right {
                return traction;
            }
        }
        1.0
    }

    fn collect_contacts(&self) -> Vec<Contact> {
        let mut contacts = Vec::new();
        let margin = 10.0 * self.scale;
        for (i, body) in self.bodies.iter().enumerate() {
            if body.is_held() {
                continue;
            }
            // Chão e paredes pelos cantos (bola: ponto inferior).
            let points: Vec<Vec2> = if body.kind.is_circle() {
                vec![
                    body.pos + Vec2::new(0.0, body.half.y),
                    body.pos + Vec2::new(-body.half.x, 0.0),
                    body.pos + Vec2::new(body.half.x, 0.0),
                ]
            } else {
                body.corners().to_vec()
            };
            for p in points {
                if p.y > self.ground_y {
                    contacts.push(Contact {
                        a: i,
                        b: None,
                        normal: Vec2::new(0.0, 1.0), // a->chão (para baixo)
                        point: Vec2::new(p.x, self.ground_y),
                        penetration: p.y - self.ground_y,
                    });
                }
                if p.x < margin {
                    contacts.push(Contact {
                        a: i,
                        b: None,
                        normal: Vec2::new(-1.0, 0.0),
                        point: p,
                        penetration: margin - p.x,
                    });
                } else if p.x > self.width - margin {
                    contacts.push(Contact {
                        a: i,
                        b: None,
                        normal: Vec2::new(1.0, 0.0),
                        point: p,
                        penetration: p.x - (self.width - margin),
                    });
                }
            }
        }
        for i in 0..self.bodies.len() {
            for j in (i + 1)..self.bodies.len() {
                if self.bodies[i].is_held() || self.bodies[j].is_held() {
                    continue;
                }
                if self.bodies[i].sleeping && self.bodies[j].sleeping {
                    continue;
                }
                if let Some(c) = pair_contact(&self.bodies[i], &self.bodies[j], i, j) {
                    contacts.push(c);
                }
            }
        }
        contacts
    }

    fn solve_contact(&mut self, c: &Contact) {
        // Velocidade relativa no ponto (b - a), com rotação.
        let (va, inv_ma, inv_ia, ra) = {
            let a = &self.bodies[c.a];
            let inv_m = if a.sleeping { 0.0 } else { a.inv_mass };
            let inv_i = if a.sleeping { 0.0 } else { a.inv_inertia };
            (a.point_vel(c.point), inv_m, inv_i, c.point - a.pos)
        };
        let (vb, inv_mb, inv_ib, rb) = match c.b {
            Some(bi) => {
                let b = &self.bodies[bi];
                let inv_m = if b.sleeping { 0.0 } else { b.inv_mass };
                let inv_i = if b.sleeping { 0.0 } else { b.inv_inertia };
                (b.point_vel(c.point), inv_m, inv_i, c.point - b.pos)
            }
            None => (Vec2::ZERO, 0.0, 0.0, Vec2::ZERO),
        };
        let inv_mass_sum = inv_ma + inv_mb;
        if inv_mass_sum <= 0.0 {
            return;
        }
        let rel = vb - va;
        let vn = dot(rel, c.normal);
        if vn < 0.0 {
            let restitution = {
                let ea = self.bodies[c.a].restitution;
                let eb = c.b.map(|bi| self.bodies[bi].restitution).unwrap_or(0.35);
                // Impacto fraco não quica (senão a pilha vibra).
                if vn < -90.0 * self.scale {
                    ea.max(eb)
                } else {
                    0.0
                }
            };
            let ra_n = cross(ra, c.normal);
            let rb_n = cross(rb, c.normal);
            let denom = inv_mass_sum + ra_n * ra_n * inv_ia + rb_n * rb_n * inv_ib;
            let jn = -(1.0 + restitution) * vn / denom;
            let impulse = c.normal * jn;
            self.apply_pair_impulse(c, impulse, inv_ma, inv_ia, inv_mb, inv_ib);
            // Dano: mudança brusca de velocidade racha caixa/barril.
            if vn < -520.0 * self.scale {
                let dmg = (-vn / self.scale - 520.0) / 2600.0;
                self.bodies[c.a].integrity -= dmg;
                if let Some(bi) = c.b {
                    self.bodies[bi].integrity -= dmg * 0.6;
                }
            }
            // Atrito de Coulomb: estático segura, dinâmico desliza.
            let rel2 = self.rel_point_vel(c);
            let tangent = (rel2 - c.normal * dot(rel2, c.normal)).normalized();
            if tangent.length_sq() > 0.5 {
                let vt = dot(rel2, tangent);
                let ra_t = cross(ra, tangent);
                let rb_t = cross(rb, tangent);
                let denom_t = inv_mass_sum + ra_t * ra_t * inv_ia + rb_t * rb_t * inv_ib;
                let mut jt = -vt / denom_t;
                let (mu_s, mu_d) = {
                    let a = &self.bodies[c.a];
                    match c.b {
                        Some(bi) => {
                            let b = &self.bodies[bi];
                            (
                                (a.friction_static * b.friction_static).sqrt(),
                                (a.friction_dynamic * b.friction_dynamic).sqrt(),
                            )
                        }
                        None => {
                            // Terreno manda no atrito com o chão:
                            // gelo desliza, lama segura (P7/P8).
                            let t = self.traction_at(c.point.x);
                            (a.friction_static * t, a.friction_dynamic * t)
                        }
                    }
                };
                let max_static = mu_s * jn;
                if jt.abs() > max_static {
                    jt = jt.signum() * mu_d * jn;
                }
                let friction_impulse = tangent * jt;
                self.apply_pair_impulse(c, friction_impulse, inv_ma, inv_ia, inv_mb, inv_ib);
            }
        }
    }

    fn rel_point_vel(&self, c: &Contact) -> Vec2 {
        let va = self.bodies[c.a].point_vel(c.point);
        let vb =
            c.b.map(|bi| self.bodies[bi].point_vel(c.point))
                .unwrap_or(Vec2::ZERO);
        vb - va
    }

    fn apply_pair_impulse(
        &mut self,
        c: &Contact,
        impulse: Vec2,
        inv_ma: f32,
        inv_ia: f32,
        inv_mb: f32,
        inv_ib: f32,
    ) {
        {
            let a = &mut self.bodies[c.a];
            a.vel -= impulse * inv_ma;
            let ra = c.point - a.pos;
            a.ang_vel -= cross(ra, impulse) * inv_ia;
        }
        if let Some(bi) = c.b {
            let b = &mut self.bodies[bi];
            b.vel += impulse * inv_mb;
            let rb = c.point - b.pos;
            b.ang_vel += cross(rb, impulse) * inv_ib;
        }
    }

    fn correct_position(&mut self, c: &Contact) {
        let slop = 0.15 * self.scale;
        let corr = (c.penetration - slop).max(0.0) * 0.95;
        if corr <= 0.0 {
            return;
        }
        let inv_ma = if self.bodies[c.a].sleeping {
            0.0
        } else {
            self.bodies[c.a].inv_mass
        };
        let inv_mb =
            c.b.map(|bi| {
                if self.bodies[bi].sleeping {
                    0.0
                } else {
                    self.bodies[bi].inv_mass
                }
            })
            .unwrap_or(0.0);
        let sum = inv_ma + inv_mb;
        if sum <= 0.0 {
            return;
        }
        self.bodies[c.a].pos -= c.normal * (corr * inv_ma / sum);
        if let Some(bi) = c.b {
            self.bodies[bi].pos += c.normal * (corr * inv_mb / sum);
        }
    }
}

/// Contato par a par: círculo×círculo, círculo×caixa (ponto mais
/// próximo) e caixa×caixa (SAT nos 4 eixos, menor penetração).
fn pair_contact(a: &RigidBody, b: &RigidBody, ia: usize, ib: usize) -> Option<Contact> {
    let delta = b.pos - a.pos;
    let reach = a.half.length() + b.half.length();
    if delta.length_sq() > reach * reach {
        return None;
    }
    match (a.kind.is_circle(), b.kind.is_circle()) {
        (true, true) => {
            let dist = delta.length().max(0.001);
            let pen = a.half.y + b.half.y - dist;
            if pen <= 0.0 {
                return None;
            }
            let normal = delta * (1.0 / dist);
            Some(Contact {
                a: ia,
                b: Some(ib),
                normal,
                point: a.pos + normal * a.half.y,
                penetration: pen,
            })
        }
        (true, false) => circle_box(a, b, ia, ib, true),
        (false, true) => circle_box(b, a, ib, ia, false).map(|mut c| {
            // Normaliza p/ convenção a->b do contato original.
            c.a = ia;
            c.b = Some(ib);
            c.normal = c.normal * -1.0;
            c
        }),
        (false, false) => {
            let (au, av) = a.axes();
            let (bu, bv) = b.axes();
            let mut best_pen = f32::MAX;
            let mut best_normal = Vec2::new(1.0, 0.0);
            for axis in [au, av, bu, bv] {
                let ra = a.half.x * dot(au, axis).abs() + a.half.y * dot(av, axis).abs();
                let rb = b.half.x * dot(bu, axis).abs() + b.half.y * dot(bv, axis).abs();
                let dist = dot(delta, axis).abs();
                let pen = ra + rb - dist;
                if pen <= 0.0 {
                    return None;
                }
                if pen < best_pen {
                    best_pen = pen;
                    best_normal = if dot(delta, axis) >= 0.0 {
                        axis
                    } else {
                        axis * -1.0
                    };
                }
            }
            let point = (a.support(best_normal) + b.support(best_normal * -1.0)) * 0.5;
            Some(Contact {
                a: ia,
                b: Some(ib),
                normal: best_normal,
                point,
                penetration: best_pen,
            })
        }
    }
}

fn circle_box(
    circle: &RigidBody,
    bx: &RigidBody,
    ic: usize,
    ib: usize,
    circle_is_a: bool,
) -> Option<Contact> {
    let (u, v) = bx.axes();
    let rel = circle.pos - bx.pos;
    let local = Vec2::new(dot(rel, u), dot(rel, v));
    let clamped = Vec2::new(
        local.x.clamp(-bx.half.x, bx.half.x),
        local.y.clamp(-bx.half.y, bx.half.y),
    );
    let closest = bx.pos + u * clamped.x + v * clamped.y;
    let delta = circle.pos - closest;
    let dist = delta.length();
    if dist > circle.half.y {
        return None;
    }
    let (normal, pen, point) = if dist > 0.001 {
        // Normal da caixa para o círculo; contato quer a->b.
        let n = delta * (1.0 / dist);
        (
            if circle_is_a { n * -1.0 } else { n },
            circle.half.y - dist,
            closest,
        )
    } else {
        // Centro dentro da caixa: sai pelo eixo mais raso.
        let px = bx.half.x - local.x.abs();
        let py = bx.half.y - local.y.abs();
        let (axis, pen) = if px < py {
            (u * local.x.signum(), px + circle.half.y)
        } else {
            (v * local.y.signum(), py + circle.half.y)
        };
        (
            if circle_is_a { axis * -1.0 } else { axis },
            pen,
            circle.pos,
        )
    };
    Some(Contact {
        a: ic,
        b: Some(ib),
        normal,
        point,
        penetration: pen,
    })
}

/// Velocidade de arremesso (P2): o mesmo impulso muscular
/// `force` acelera conforme a massa — bola (5) sai voando,
/// caixa (14) vai longe, barril (22) mal sai da mão. `dir` é a
/// direção (normalizada aqui); devolve a velocidade em px/s na
/// escala 1 (quem chama multiplica pela escala do episódio).
pub fn throw_velocity(mass: f32, force: f32, dir: Vec2) -> Vec2 {
    let speed = force.max(0.0) * 2600.0 / mass.max(0.5);
    dir.normalized() * speed
}

/// Quanto o peso freia quem carrega: fator de velocidade máxima
/// do ator (bola 0,85; caixa 0,67; barril 0,56).
pub fn carry_speed_factor(mass: f32) -> f32 {
    1.0 / (1.0 + mass.max(0.0) / 28.0)
}

// ---------- desenho ----------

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

/// Desenha todos os corpos com sombra no chão, cel-shading e
/// rachaduras conforme a integridade. `offset` já inclui câmera e
/// o afundamento da altitude.
pub fn draw_physics(pixmap: &mut Pixmap, world: &PhysicsWorld, offset: Vec2) {
    draw_physics_layer(pixmap, world, offset, None, 0.0);
}

/// Um corpo fica na FRENTE do personagem só se está sendo
/// carregado ou se a base dele está claramente abaixo dos pés
/// (mais perto da câmera). Caixa empilhada/assentada atrás não
/// esconde mais o personagem (bug 3 da auditoria de camadas).
pub fn body_is_front(body: &RigidBody, feet_y: f32, scale: f32) -> bool {
    body.is_held() || body.pos.y + body.half.y > feet_y + 14.0 * scale
}

/// Desenha só a camada de trás (`front = Some(false)`) ou só a
/// da frente (`Some(true)`); `None` desenha tudo.
pub fn draw_physics_layer(
    pixmap: &mut Pixmap,
    world: &PhysicsWorld,
    offset: Vec2,
    front: Option<bool>,
    feet_y: f32,
) {
    let s = world.scale;
    for body in &world.bodies {
        if let Some(want_front) = front {
            if body_is_front(body, feet_y, s) != want_front {
                continue;
            }
        }
        // Sombra projetada: menor e mais clara quanto mais alto.
        let height_above = (world.ground_y - body.pos.y).max(0.0);
        let shrink = (1.0 - height_above / (900.0 * s)).clamp(0.35, 1.0);
        let alpha = (90.0 * shrink) as u8;
        let shadow_c = Vec2::new(body.pos.x + offset.x, world.ground_y + offset.y - 3.0 * s);
        let rx = body.half.x * 1.05 * shrink;
        let pts: Vec<Vec2> = (0..14)
            .map(|i| {
                let t = i as f32 / 14.0 * std::f32::consts::TAU;
                shadow_c + Vec2::new(t.cos() * rx, t.sin() * rx * 0.16)
            })
            .collect();
        poly(pixmap, &pts, Color::rgba(8, 10, 18, alpha), None);

        let center = body.pos + offset;
        let (u, v) = body.axes();
        let local = |x: f32, y: f32| center + u * (x * s) + v * (y * s);
        let hw = body.half.x / s;
        let hh = body.half.y / s;
        let ink = Color::rgb(24, 18, 14);
        match body.kind {
            BodyKind::Crate => {
                let tones = [
                    (176, 124, 66),
                    (188, 138, 76),
                    (164, 112, 58),
                    (196, 148, 84),
                ];
                let (r, g, b) = tones[(body.variant % 4) as usize];
                let wood = Color::rgb(r, g, b);
                let corners = [
                    local(-hw, -hh),
                    local(hw, -hh),
                    local(hw, hh),
                    local(-hw, hh),
                ];
                poly(pixmap, &corners, wood, Some((3.0 * s, ink)));
                // Tábuas horizontais + moldura + cruz diagonal.
                for fy in [-0.34, 0.0, 0.34] {
                    line(
                        pixmap,
                        local(-hw, fy * hh * 2.0 * 0.5),
                        local(hw, fy * hh * 2.0 * 0.5),
                        1.6 * s,
                        wood.darken(0.72),
                    );
                }
                let inset = 7.0;
                let frame = [
                    local(-hw + inset, -hh + inset),
                    local(hw - inset, -hh + inset),
                    local(hw - inset, hh - inset),
                    local(-hw + inset, hh - inset),
                ];
                for i in 0..4 {
                    line(
                        pixmap,
                        frame[i],
                        frame[(i + 1) % 4],
                        5.0 * s,
                        wood.darken(0.78),
                    );
                }
                line(pixmap, frame[0], frame[2], 5.0 * s, wood.darken(0.82));
                line(pixmap, frame[1], frame[3], 5.0 * s, wood.darken(0.88));
                // Luz cel no topo + pregos.
                poly(
                    pixmap,
                    &[
                        local(-hw, -hh),
                        local(hw, -hh),
                        local(hw, -hh + 9.0),
                        local(-hw, -hh + 9.0),
                    ],
                    wood.lighten(0.22),
                    None,
                );
                for (nx, ny) in [
                    (-hw + 7.0, -hh + 7.0),
                    (hw - 7.0, -hh + 7.0),
                    (-hw + 7.0, hh - 7.0),
                    (hw - 7.0, hh - 7.0),
                ] {
                    circle(pixmap, local(nx, ny), 2.2 * s, ink, None);
                }
            }
            BodyKind::Barrel => {
                let base = if body.variant % 2 == 0 {
                    Color::rgb(196, 52, 44) // vermelho = explosivo
                } else {
                    Color::rgb(44, 96, 168)
                };
                // Corpo com barriga (curva dos lados).
                let mut pts = Vec::new();
                for i in 0..=8 {
                    let t = i as f32 / 8.0;
                    let bulge = (t * std::f32::consts::PI).sin() * 4.0;
                    pts.push(local(-hw - bulge, -hh + t * hh * 2.0));
                }
                for i in (0..=8).rev() {
                    let t = i as f32 / 8.0;
                    let bulge = (t * std::f32::consts::PI).sin() * 4.0;
                    pts.push(local(hw + bulge, -hh + t * hh * 2.0));
                }
                poly(pixmap, &pts, base, Some((3.0 * s, ink)));
                // Aros metálicos + tampa + brilho lateral.
                for fy in [-0.72, -0.24, 0.24, 0.72] {
                    let y = fy * hh;
                    let bulge = ((y / hh * 0.5 + 0.5) * std::f32::consts::PI).sin() * 4.0;
                    line(
                        pixmap,
                        local(-hw - bulge, y),
                        local(hw + bulge, y),
                        5.0 * s,
                        base.darken(0.62),
                    );
                    line(
                        pixmap,
                        local(-hw - bulge, y - 3.0),
                        local(hw + bulge, y - 3.0),
                        1.6 * s,
                        base.lighten(0.3),
                    );
                }
                poly(
                    pixmap,
                    &[
                        local(-hw, -hh),
                        local(hw, -hh),
                        local(hw, -hh + 8.0),
                        local(-hw, -hh + 8.0),
                    ],
                    base.lighten(0.25),
                    None,
                );
                line(
                    pixmap,
                    local(-hw * 0.55, -hh + 6.0),
                    local(-hw * 0.62, hh - 6.0),
                    6.0 * s,
                    Color::rgba(255, 255, 255, 52),
                );
                if body.variant % 2 == 0 {
                    // Símbolo de perigo: losango amarelo.
                    let d = [
                        local(0.0, -15.0),
                        local(13.0, 0.0),
                        local(0.0, 15.0),
                        local(-13.0, 0.0),
                    ];
                    poly(pixmap, &d, Color::rgb(250, 205, 60), Some((2.0 * s, ink)));
                    circle(pixmap, center, 3.4 * s, ink, None);
                }
            }
            BodyKind::Ball => {
                let colors = [
                    (235, 84, 60),
                    (60, 150, 235),
                    (250, 190, 60),
                    (90, 200, 120),
                ];
                let (r, g, b) = colors[(body.variant % 4) as usize];
                let base = Color::rgb(r, g, b);
                circle(pixmap, center, hh * s, base, Some((3.0 * s, ink)));
                // Faixas que giram com a bola (rolamento visível).
                for k in 0..3 {
                    let a = body.angle + k as f32 * std::f32::consts::TAU / 3.0;
                    let p1 = center + Vec2::new(a.cos(), a.sin()) * hh * s * 0.92;
                    let p2 = center - Vec2::new(a.cos(), a.sin()) * hh * s * 0.92;
                    line(pixmap, p1, p2, 4.5 * s, Color::rgba(255, 255, 255, 190));
                }
                circle(
                    pixmap,
                    center,
                    6.0 * s,
                    Color::rgb(250, 250, 252),
                    Some((2.0 * s, ink)),
                );
                circle(
                    pixmap,
                    center + Vec2::new(-hh * 0.38, -hh * 0.42) * s,
                    6.5 * s,
                    Color::rgba(255, 255, 255, 110),
                    None,
                );
            }
            BodyKind::Plank => {
                let wood = Color::rgb(172, 122, 68);
                let corners = [
                    local(-hw, -hh),
                    local(hw, -hh),
                    local(hw, hh),
                    local(-hw, hh),
                ];
                poly(pixmap, &corners, wood, Some((2.5 * s, ink)));
                line(
                    pixmap,
                    local(-hw + 4.0, 0.0),
                    local(hw - 4.0, 0.0),
                    1.8 * s,
                    wood.darken(0.7),
                );
                for nx in [-hw + 8.0, hw - 8.0] {
                    circle(pixmap, local(nx, 0.0), 2.0 * s, ink, None);
                }
            }
        }
        // Rachaduras conforme o dano (integridade < 0,75).
        if body.integrity < 0.75 && body.kind != BodyKind::Ball {
            let crack = Color::rgba(20, 14, 10, 200);
            let depth = 1.0 - body.integrity;
            let mut p = local(-hw * 0.4, -hh);
            let steps = 3 + (depth * 4.0) as usize;
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let q = local(
                    -hw * 0.4 + (i as f32 * 37.0).sin() * hw * 0.35,
                    -hh + t * hh * 2.0 * depth.min(1.0),
                );
                line(pixmap, p, q, 2.0 * s, crack);
                p = q;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> PhysicsWorld {
        PhysicsWorld::new(1280.0, 600.0, 1.0)
    }
    fn run(w: &mut PhysicsWorld, seconds: f32) {
        let frames = (seconds * 60.0) as usize;
        for _ in 0..frames {
            w.step(1.0 / 60.0);
        }
    }

    #[test]
    fn momento_conservado_na_colisao_elastica() {
        // Duas bolas iguais de frente, sem gravidade: momento total
        // igual antes/depois e elas trocam de velocidade.
        let mut w = world();
        w.gravity_factor = 0.0;
        w.spawn(
            BodyKind::Ball,
            Vec2::new(400.0, 300.0),
            Vec2::new(320.0, 0.0),
        );
        w.spawn(
            BodyKind::Ball,
            Vec2::new(700.0, 300.0),
            Vec2::new(-320.0, 0.0),
        );
        let before = w.total_momentum();
        run(&mut w, 1.2);
        let after = w.total_momentum();
        assert!(
            (before.x - after.x).abs() < 30.0,
            "momento x {before:?} -> {after:?}"
        );
        assert!(
            w.bodies[0].vel.x < -150.0 && w.bodies[1].vel.x > 150.0,
            "trocaram de sentido: {:?} {:?}",
            w.bodies[0].vel,
            w.bodies[1].vel
        );
    }

    #[test]
    fn pilha_de_caixas_empilha_e_dorme() {
        let mut w = world();
        let made = w.spawn_stack(640.0, 3);
        assert_eq!(made, 6);
        run(&mut w, 3.0);
        // Nenhuma caiu da pilha: topo continua alto e tudo dormindo.
        let top = w.bodies.iter().map(|b| b.pos.y).fold(f32::MAX, f32::min);
        assert!(top < 600.0 - 68.0 * 2.45, "topo da pilha em {top}");
        assert!(w.sleeping_count() >= 5, "dormindo: {}", w.sleeping_count());
        for b in &w.bodies {
            assert!(b.pos.y <= 600.0 - 30.0, "caixa afundou: {:?}", b.pos);
        }
    }

    #[test]
    fn atrito_para_caixa_deslizando_e_bola_roda_mais() {
        let mut w = world();
        let c = w
            .spawn(
                BodyKind::Crate,
                Vec2::new(200.0, 566.0),
                Vec2::new(420.0, 0.0),
            )
            .unwrap();
        let b = w
            .spawn(
                BodyKind::Ball,
                Vec2::new(700.0, 574.0),
                Vec2::new(420.0, 0.0),
            )
            .unwrap();
        run(&mut w, 3.0);
        let crate_travel = w.bodies[c].pos.x - 200.0;
        let ball_travel = w.bodies[b].pos.x - 700.0;
        assert!(
            w.bodies[c].speed() < 20.0,
            "caixa parou pelo atrito: {}",
            w.bodies[c].speed()
        );
        assert!(
            ball_travel > crate_travel + 60.0,
            "bola rolou mais: bola {ball_travel} caixa {crate_travel}"
        );
    }

    #[test]
    fn bola_quica_perdendo_altura() {
        let mut w = world();
        let b = w
            .spawn(BodyKind::Ball, Vec2::new(640.0, 200.0), Vec2::ZERO)
            .unwrap();
        let mut apex_after_bounce = f32::MAX;
        let mut bounced = false;
        for _ in 0..240 {
            w.step(1.0 / 60.0);
            let body = &w.bodies[b];
            if body.vel.y < -80.0 {
                bounced = true;
            }
            if bounced {
                apex_after_bounce = apex_after_bounce.min(body.pos.y);
            }
        }
        assert!(bounced, "bola quicou");
        assert!(
            apex_after_bounce > 200.0,
            "quique mais baixo que a queda: {apex_after_bounce}"
        );
        assert!(
            apex_after_bounce < 520.0,
            "quique de verdade: {apex_after_bounce}"
        );
    }

    #[test]
    fn mesmo_impulso_move_leve_mais_que_pesado_e_gira_no_topo() {
        let mut w = world();
        w.gravity_factor = 0.0;
        let ball = w
            .spawn(BodyKind::Ball, Vec2::new(300.0, 300.0), Vec2::ZERO)
            .unwrap();
        let barrel = w
            .spawn(BodyKind::Barrel, Vec2::new(700.0, 300.0), Vec2::ZERO)
            .unwrap();
        let impulse = Vec2::new(1400.0, 0.0);
        let (bp, rp) = (w.bodies[ball].pos, w.bodies[barrel].pos);
        w.bodies[ball].apply_impulse(impulse, bp);
        // No barril, impulso no topo: translada menos e GIRA.
        w.bodies[barrel].apply_impulse(impulse, rp + Vec2::new(0.0, -40.0));
        assert!(
            w.bodies[ball].vel.x > w.bodies[barrel].vel.x * 2.5,
            "leve {} pesado {}",
            w.bodies[ball].vel.x,
            w.bodies[barrel].vel.x
        );
        assert!(
            w.bodies[barrel].ang_vel.abs() > 0.3,
            "torque girou: {}",
            w.bodies[barrel].ang_vel
        );
        assert!(w.bodies[ball].ang_vel.abs() < 0.01, "centro não gira");
    }

    #[test]
    fn explosao_derruba_pilha_quebra_caixa_e_barril_explode() {
        let mut w = world();
        w.spawn_stack(500.0, 3);
        w.spawn(BodyKind::Barrel, Vec2::new(820.0, 560.0), Vec2::ZERO);
        run(&mut w, 1.5);
        let report = w.apply_blast(Vec2::new(500.0, 520.0), 420.0, 3.2);
        assert!(report.moved >= 4, "onda moveu a pilha: {}", report.moved);
        run(&mut w, 2.0);
        let top = w
            .bodies
            .iter()
            .filter(|b| b.kind == BodyKind::Crate)
            .map(|b| b.pos.y)
            .fold(f32::MAX, f32::min);
        assert!(
            top > 600.0 - 68.0 * 2.5 || w.bodies.iter().any(|b| b.kind == BodyKind::Plank),
            "pilha caiu/quebrou, topo {top}"
        );
        // Barril perto de explosão forte explode e some.
        let report2 = w.apply_blast(Vec2::new(820.0, 560.0), 300.0, 6.0);
        assert_eq!(report2.exploded.len(), 1, "barril explodiu");
        assert!(!w.bodies.iter().any(|b| b.kind == BodyKind::Barrel));
    }

    #[test]
    fn passo_fixo_independe_do_fps_e_e_deterministico() {
        let build = || {
            let mut w = world();
            w.spawn_stack(640.0, 3);
            w.spawn(
                BodyKind::Ball,
                Vec2::new(300.0, 200.0),
                Vec2::new(260.0, 0.0),
            );
            w
        };
        let mut a = build();
        for _ in 0..120 {
            a.step(1.0 / 60.0);
        }
        let mut b = build();
        for _ in 0..60 {
            b.step(1.0 / 30.0);
        }
        let mut c = build();
        for _ in 0..120 {
            c.step(1.0 / 60.0);
        }
        for i in 0..a.bodies.len() {
            assert!(
                (a.bodies[i].pos.x - b.bodies[i].pos.x).abs() < 0.6,
                "60fps x 30fps corpo {i}: {:?} {:?}",
                a.bodies[i].pos,
                b.bodies[i].pos
            );
            assert!((a.bodies[i].pos.y - b.bodies[i].pos.y).abs() < 0.6);
            assert_eq!(a.bodies[i].pos.x, c.bodies[i].pos.x, "determinístico");
            assert_eq!(a.bodies[i].angle, c.bodies[i].angle);
        }
    }

    #[test]
    fn soco_lanca_caixa_e_dorme_acorda_com_impulso() {
        let mut w = world();
        let c = w
            .spawn(BodyKind::Crate, Vec2::new(500.0, 566.0), Vec2::ZERO)
            .unwrap();
        run(&mut w, 1.5);
        assert!(w.bodies[c].sleeping, "caixa dormiu no chão");
        let report = w.apply_impact(Vec2::new(462.0, 545.0), 0.9, 1.0);
        assert_eq!(report.moved, 1);
        assert!(!w.bodies[c].sleeping, "soco acordou");
        assert!(
            w.bodies[c].vel.x > 120.0,
            "voou p/ direita: {:?}",
            w.bodies[c].vel
        );
        assert!(w.bodies[c].integrity < 1.0, "rachou");
    }

    #[test]
    fn agarrar_so_perto_carregar_acompanha_e_nao_cai() {
        let mut w = world();
        let c = w
            .spawn(BodyKind::Crate, Vec2::new(500.0, 566.0), Vec2::ZERO)
            .unwrap();
        run(&mut w, 1.0);
        // Longe das mãos: não agarra.
        assert!(w.grab_nearest(0, Vec2::new(150.0, 500.0), 165.0).is_none());
        assert!(!w.bodies[c].is_held());
        // Perto: agarra e devolve massa/tamanho p/ a pose.
        let (mass, half) = w.grab_nearest(0, Vec2::new(545.0, 520.0), 165.0).unwrap();
        assert_eq!(mass, 14.0);
        assert_eq!(half.x, 34.0);
        // Quem já carrega não agarra outro; outro ator também não
        // rouba o que está na mão.
        w.spawn(BodyKind::Ball, Vec2::new(560.0, 574.0), Vec2::ZERO);
        assert!(w.grab_nearest(0, Vec2::new(545.0, 520.0), 165.0).is_none());
        assert!(w.grab_nearest(1, Vec2::new(500.0, 520.0), 60.0).is_none());
        // Carregando: acompanha a âncora andando e NÃO cai
        // (gravidade desligada na mão), mesmo com step do mundo.
        for i in 0..120 {
            let anchor = Vec2::new(500.0 + i as f32 * 1.6, 470.0);
            w.update_held(0, anchor, Vec2::new(96.0, 0.0), 1.0 / 60.0);
            w.step(1.0 / 60.0);
        }
        let body = &w.bodies[c];
        assert!(
            (body.pos.x - 690.0).abs() < 26.0,
            "acompanhou: {:?}",
            body.pos
        );
        assert!(
            (body.pos.y - 470.0).abs() < 6.0,
            "não caiu na mão: {:?}",
            body.pos
        );
        // Golpe/explosão não arrancam da mão.
        let report = w.apply_blast(body.pos, 300.0, 4.0);
        assert!(w.bodies[c].is_held());
        assert_eq!(report.moved, 1, "só a bola livre voou");
    }

    #[test]
    fn arremesso_leve_voa_mais_que_pesado_com_a_mesma_forca() {
        // Velocidade ∝ força/massa.
        let dir = Vec2::new(0.82, -0.57);
        let ball_v = throw_velocity(5.0, 1.6, dir);
        let barrel_v = throw_velocity(22.0, 1.6, dir);
        assert!(
            ball_v.length() > barrel_v.length() * 4.0,
            "bola {} barril {}",
            ball_v.length(),
            barrel_v.length()
        );
        // E na simulação a bola pousa muito mais longe.
        let range = |kind: BodyKind| {
            let mut w = world();
            let i = w.spawn(kind, Vec2::new(200.0, 470.0), Vec2::ZERO).unwrap();
            let mass = w.bodies[i].mass;
            w.grab_nearest(0, Vec2::new(200.0, 470.0), 165.0).unwrap();
            w.release_held(0, throw_velocity(mass, 1.6, dir), 2.0)
                .unwrap();
            run(&mut w, 2.5);
            w.bodies[i].pos.x - 200.0
        };
        let (ball_range, barrel_range) = (range(BodyKind::Ball), range(BodyKind::Barrel));
        assert!(
            ball_range > barrel_range + 180.0,
            "alcance bola {ball_range} barril {barrel_range}"
        );
        // Peso freia quem carrega, na mesma ordem.
        assert!(carry_speed_factor(5.0) > carry_speed_factor(14.0));
        assert!(carry_speed_factor(14.0) > carry_speed_factor(22.0));
        assert!(carry_speed_factor(22.0) < 0.6);
    }

    #[test]
    fn soltar_cai_com_gravidade_e_bola_quica() {
        let mut w = world();
        let b = w
            .spawn(BodyKind::Ball, Vec2::new(640.0, 574.0), Vec2::ZERO)
            .unwrap();
        run(&mut w, 0.8);
        w.grab_nearest(0, Vec2::new(640.0, 520.0), 165.0).unwrap();
        // Levanta até a âncora alta e solta do repouso.
        for _ in 0..90 {
            w.update_held(0, Vec2::new(640.0, 330.0), Vec2::ZERO, 1.0 / 60.0);
            w.step(1.0 / 60.0);
        }
        assert!((w.bodies[b].pos.y - 330.0).abs() < 8.0);
        w.release_held(0, Vec2::ZERO, 0.0).unwrap();
        let mut fell = false;
        let mut bounced = false;
        for _ in 0..240 {
            w.step(1.0 / 60.0);
            if w.bodies[b].vel.y > 300.0 {
                fell = true;
            }
            if fell && w.bodies[b].vel.y < -120.0 {
                bounced = true;
            }
        }
        assert!(fell, "soltou e a gravidade puxou");
        assert!(bounced, "bola quicou ao pousar");
        // Soltar sem segurar nada: nada acontece.
        assert!(w.release_held(0, Vec2::ZERO, 0.0).is_none());
    }

    #[test]
    fn empuxo_boia_caixa_e_bola_na_agua() {
        // Lagoa: superfície em 515, chão em 600. Caixa nasce no
        // fundo e o empuxo levanta até boiar com a tampa fora.
        let mut w = world();
        w.water_zones = vec![(400.0, 880.0, 515.0, 85.0)];
        let c = w
            .spawn(BodyKind::Crate, Vec2::new(560.0, 566.0), Vec2::ZERO)
            .unwrap();
        let b = w
            .spawn(BodyKind::Ball, Vec2::new(720.0, 574.0), Vec2::ZERO)
            .unwrap();
        run(&mut w, 3.0);
        assert!(
            w.bodies[c].pos.y < 556.0 && w.bodies[c].pos.y > 495.0,
            "caixa boiando: y {}",
            w.bodies[c].pos.y
        );
        assert!(
            w.bodies[b].pos.y < 552.0,
            "bola boiando alto: y {}",
            w.bodies[b].pos.y
        );
        // Fora da água, caixa fica no chão.
        let mut dry = world();
        let d = dry
            .spawn(BodyKind::Crate, Vec2::new(560.0, 566.0), Vec2::ZERO)
            .unwrap();
        run(&mut dry, 1.5);
        assert!(dry.bodies[d].pos.y > 560.0);
    }

    #[test]
    fn correnteza_do_rio_leva_objeto_boiando() {
        let mut w = world();
        w.water_zones = vec![(300.0, 980.0, 515.0, 85.0)];
        w.current_zones = vec![(300.0, 980.0, 515.0, 175.0)];
        let b = w
            .spawn(BodyKind::Ball, Vec2::new(430.0, 540.0), Vec2::ZERO)
            .unwrap();
        run(&mut w, 2.5);
        assert!(
            w.bodies[b].pos.x > 430.0 + 190.0,
            "rio não levou a bola: x {}",
            w.bodies[b].pos.x
        );
        assert!(
            w.bodies[b].vel.x > 90.0,
            "sem velocidade de fluxo: {}",
            w.bodies[b].vel.x
        );
    }

    #[test]
    fn gelo_desliza_corpo_e_lama_segura() {
        let travel = |traction: f32| {
            let mut w = world();
            w.terrain_zones = vec![(0.0, 1280.0, traction)];
            let c = w
                .spawn(
                    BodyKind::Crate,
                    Vec2::new(200.0, 566.0),
                    Vec2::new(430.0, 0.0),
                )
                .unwrap();
            run(&mut w, 2.0);
            w.bodies[c].pos.x - 200.0
        };
        let gelo = travel(0.10);
        let lama = travel(2.6);
        assert!(
            gelo > lama + 160.0,
            "gelo {gelo} deveria deslizar bem mais que lama {lama}"
        );
    }

    #[test]
    fn z_order_caixa_assentada_atras_e_carregada_na_frente() {
        // Bug 3: caixa no chão/pilha não esconde o personagem;
        // caixa carregada ou bem abaixo dos pés fica na frente.
        let mut w = world();
        let ground = w
            .spawn(BodyKind::Crate, Vec2::new(400.0, 566.0), Vec2::ZERO)
            .unwrap();
        let stacked = w
            .spawn(BodyKind::Crate, Vec2::new(400.0, 498.0), Vec2::ZERO)
            .unwrap();
        let feet = 600.0;
        assert!(!body_is_front(&w.bodies[ground], feet, 1.0));
        assert!(!body_is_front(&w.bodies[stacked], feet, 1.0));
        w.bodies[ground].held_by = Some(0);
        assert!(body_is_front(&w.bodies[ground], feet, 1.0));
        let near = w
            .spawn(BodyKind::Ball, Vec2::new(700.0, 640.0), Vec2::ZERO)
            .unwrap();
        assert!(body_is_front(&w.bodies[near], feet, 1.0));
    }
}
