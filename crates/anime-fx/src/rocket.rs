//! Foguete/nave espacial física e DESTRUTÍVEL (E5 do mapa cósmico
//! do Jhonatan): ignição com propulsão que vence a gravidade,
//! subida sincronizada com a altitude do `CosmosWorld` (o render
//! liga os dois), manobra com impulso e rotação/inércia no espaço,
//! pouso guiado suave na Lua ou de volta na Terra (controlador PD
//! de verdade: inclina para acelerar/frear na horizontal e modula
//! o acelerador na vertical), piloto e passageiro visíveis nas
//! janelas da cápsula, escotilha que abre, lataria que amassa,
//! vidro que racha, fumaça de motor danificado e destruição em
//! pedaços físicos com massa/rotação/quique por explosão ou golpe.
//! Determinístico; seek para trás reconstrói (o render recria).

use anime_core::{Color, Vec2};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Ambiente físico do passo: gravidade/ar vêm da altitude do
/// cosmos (rua = 1/1, espaço ≈ 0,04/0, Lua ≈ 0,16/0) e `floor_y`
/// é o piso sólido atual (rua ou superfície da Lua), se houver.
#[derive(Debug, Clone, Copy)]
pub struct RocketEnv {
    pub gravity_factor: f32,
    pub air_density: f32,
    pub floor_y: Option<f32>,
}

impl Default for RocketEnv {
    fn default() -> Self {
        Self {
            gravity_factor: 1.0,
            air_density: 1.0,
            floor_y: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RocketMode {
    #[default]
    Parked,
    Flying,
    /// Pouso guiado até `landing_target` (base do foguete).
    Landing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LandedOn {
    #[default]
    None,
    Earth,
    Moon,
}

/// Pedaço do foguete destruído: corpo físico com massa, rotação,
/// quique e atrito no piso (empilha e dorme como os escombros).
#[derive(Debug, Clone)]
pub struct RocketDebris {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub ang_vel: f32,
    pub size: f32,
    pub mass: f32,
    /// 0 = casco branco, 1 = vermelho (nariz/aleta), 2 = motor
    /// cinza, 3 = painel azul, 4 = tanque laranja.
    pub kind: u8,
    pub seed: u32,
    pub asleep: bool,
}

#[derive(Debug, Clone, Default)]
pub struct RocketDamageReport {
    pub damage: f32,
    pub glass_broke: bool,
    pub destroyed_now: bool,
}

impl RocketDamageReport {
    pub fn any(&self) -> bool {
        self.damage > 0.001
    }
}

/// Foguete da cena. `pos` é o centro da base (pés das aletas);
/// `angle` 0 = nariz para cima, positivo inclina para a direita.
#[derive(Debug, Clone)]
pub struct Rocket {
    pub active: bool,
    pub destroyed: bool,
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub ang_vel: f32,
    pub angle_target: f32,
    /// 0..=1 (propulsão do motor principal).
    pub throttle: f32,
    pub mode: RocketMode,
    pub landed_on: LandedOn,
    pub landing_target: Vec2,
    /// Onde está pousando (vale ao tocar o piso).
    pub landing_on: LandedOn,
    /// Plataforma de origem na rua (alvo do retorno à Terra).
    pub home_x: f32,
    pub integrity: f32,
    pub glass: f32,
    pub dent: f32,
    pub pilot: Option<String>,
    pub passenger: Option<String>,
    pub door_open: f32,
    pub door_target: f32,
    pub debris: Vec<RocketDebris>,
    pub scale: f32,
    pub world_w: f32,
    pub world_h: f32,
    pub emit_acc: f32,
    just_landed: bool,
    spawn_counter: u32,
}

const GRAVITY: f32 = 1850.0;
/// Aceleração máxima do motor (px/s²): ~1,8× a gravidade da rua,
/// então ignição total sobe acelerando e pouso guiado tem margem.
const MAX_THRUST: f32 = 3300.0;

impl Rocket {
    pub fn new(world_w: f32, world_h: f32, scale: f32) -> Self {
        Self {
            active: false,
            destroyed: false,
            pos: Vec2::new(world_w * 0.5, world_h * 0.8),
            vel: Vec2::ZERO,
            angle: 0.0,
            ang_vel: 0.0,
            angle_target: 0.0,
            throttle: 0.0,
            mode: RocketMode::Parked,
            landed_on: LandedOn::None,
            landing_target: Vec2::ZERO,
            landing_on: LandedOn::None,
            home_x: world_w * 0.5,
            integrity: 1.0,
            glass: 1.0,
            dent: 0.0,
            pilot: None,
            passenger: None,
            door_open: 0.0,
            door_target: 0.0,
            debris: Vec::new(),
            scale: if scale > 0.0 { scale } else { 1.0 },
            world_w,
            world_h,
            emit_acc: 0.0,
            just_landed: false,
            spawn_counter: 0,
        }
    }

    /// Estaciona o foguete na rua/plataforma, inteiro e desligado.
    pub fn spawn(&mut self, x: f32, ground_y: f32) {
        let s = self.scale;
        self.active = true;
        self.destroyed = false;
        self.pos = Vec2::new(
            x.clamp(120.0 * s, (self.world_w - 120.0 * s).max(120.0 * s)),
            ground_y,
        );
        self.home_x = self.pos.x;
        self.vel = Vec2::ZERO;
        self.angle = 0.0;
        self.ang_vel = 0.0;
        self.angle_target = 0.0;
        self.throttle = 0.0;
        self.mode = RocketMode::Parked;
        self.landed_on = LandedOn::Earth;
        self.integrity = 1.0;
        self.glass = 1.0;
        self.dent = 0.0;
        self.debris.clear();
        self.door_open = 0.0;
        self.door_target = 0.0;
    }

    pub fn height(&self) -> f32 {
        365.0 * self.scale
    }

    /// Direção do nariz (para onde o motor empurra).
    pub fn nose_dir(&self) -> Vec2 {
        Vec2::new(self.angle.sin(), -self.angle.cos())
    }

    pub fn center(&self) -> Vec2 {
        self.local_to_world(Vec2::new(0.0, -180.0))
    }

    pub fn nozzle_pos(&self) -> Vec2 {
        self.local_to_world(Vec2::new(0.0, 4.0))
    }

    /// Converte ponto local (origem na base, y para cima negativo)
    /// para o mundo, com a inclinação atual.
    pub fn local_to_world(&self, local: Vec2) -> Vec2 {
        let s = self.scale;
        let (sin_a, cos_a) = self.angle.sin_cos();
        let x = local.x * s;
        let y = local.y * s;
        Vec2::new(
            self.pos.x + x * cos_a - y * sin_a,
            self.pos.y + x * sin_a + y * cos_a,
        )
    }

    /// Pés do ocupante sentado na cápsula (o rig senta a partir
    /// daí; cabeça/tronco ficam nas janelas redondas).
    pub fn seat_pos(&self, pilot: bool) -> Vec2 {
        self.local_to_world(Vec2::new(if pilot { -42.0 } else { 42.0 }, -78.0))
    }

    pub fn airborne(&self) -> bool {
        self.active && !self.destroyed && self.mode != RocketMode::Parked
    }

    /// Ignição/decolagem: motor no acelerador dado e modo voo.
    /// Da Lua ou da rua, o mesmo comando levanta o foguete.
    pub fn ignite(&mut self, throttle: f32) {
        if !self.active || self.destroyed {
            return;
        }
        self.throttle = throttle.clamp(0.0, 1.0);
        self.mode = RocketMode::Flying;
        self.landed_on = LandedOn::None;
        self.door_target = 0.0;
    }

    /// Acelerador + inclinação alvo em voo (direção do empuxo).
    pub fn thrust(&mut self, throttle: f32, tilt: f32) {
        if !self.active || self.destroyed {
            return;
        }
        self.throttle = throttle.clamp(0.0, 1.0);
        self.angle_target = tilt.clamp(-1.1, 1.1);
        if self.mode == RocketMode::Parked && self.throttle > 0.05 {
            self.mode = RocketMode::Flying;
            self.landed_on = LandedOn::None;
        }
    }

    /// Manobra de impulso no espaço: jato lateral + giro, com
    /// inércia de verdade (sem ar nem gravidade, a velocidade
    /// nova se conserva até o próximo impulso).
    pub fn maneuver(&mut self, force: f32, tilt: f32) {
        if !self.active || self.destroyed || !force.is_finite() || force <= 0.0 {
            return;
        }
        let dir = Vec2::new(tilt.signum().clamp(-1.0, 1.0), -0.30).normalized();
        let dir = if tilt.abs() < 0.01 {
            Vec2::new(0.0, -1.0)
        } else {
            dir
        };
        self.vel += dir * (force * 95.0 * self.scale);
        self.ang_vel += tilt.clamp(-1.1, 1.1) * force * 0.45;
        self.angle_target = tilt.clamp(-1.1, 1.1);
        if self.mode == RocketMode::Parked {
            self.mode = RocketMode::Flying;
            self.landed_on = LandedOn::None;
        }
    }

    /// Começa o pouso guiado até `target` (posição da base).
    pub fn begin_landing(&mut self, target: Vec2, on: LandedOn) {
        if !self.active || self.destroyed {
            return;
        }
        self.mode = RocketMode::Landing;
        self.landing_target = target;
        self.landing_on = on;
        self.door_target = 0.0;
    }

    pub fn take_just_landed(&mut self) -> bool {
        let v = self.just_landed;
        self.just_landed = false;
        v
    }

    /// Fumaça de motor danificado (taxa para o render emitir).
    pub fn smoke_rate(&self) -> f32 {
        if !self.active || self.destroyed || self.integrity > 0.6 {
            0.0
        } else {
            (0.6 - self.integrity) * 52.0
        }
    }

    /// Avança a física. Subpassos ≤1/240 s: propulsão, gravidade
    /// da altitude, arrasto do ar, controlador de pouso, toque no
    /// piso (suave pousa, forte amassa/quebra) e pedaços físicos.
    pub fn step(&mut self, dt: f32, env: RocketEnv) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // Escotilha abre/fecha suave mesmo estacionado/destruído.
        self.door_open += (self.door_target - self.door_open) * (1.0 - (-dt * 6.0).exp());
        self.step_debris(dt, env);
        if !self.active || self.destroyed {
            return;
        }
        if self.mode == RocketMode::Parked {
            // Pousado, o foguete se endireita na plataforma (a
            // inclinação do toque não fica congelada no casco).
            let ang_acc = (0.0 - self.angle) * 10.0 - self.ang_vel * 4.2;
            self.ang_vel += ang_acc * dt;
            self.angle += self.ang_vel * dt;
            return;
        }
        let sub = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 64);
        let h = dt / sub as f32;
        for _ in 0..sub {
            self.step_sub(h, env);
            if self.mode == RocketMode::Parked || self.destroyed {
                break;
            }
        }
    }

    fn step_sub(&mut self, dt: f32, env: RocketEnv) {
        let s = self.scale;
        let gravity = GRAVITY * s * env.gravity_factor.max(0.0);
        // Controlador de pouso (PD): velocidade desejada rumo ao
        // alvo, aceleração comandada compensando a gravidade; o
        // foguete inclina para empurrar na horizontal e modula o
        // acelerador na vertical — pouso suave de verdade.
        if self.mode == RocketMode::Landing {
            let to_target = self.landing_target - self.pos;
            let dist = to_target.length();
            let max_speed = (dist * 0.55).clamp(55.0 * s, 430.0 * s);
            let desired = if dist > 1.0 {
                to_target.normalized() * max_speed.min(dist * 0.9)
            } else {
                Vec2::ZERO
            };
            let cmd = (desired - self.vel) * 1.7 + Vec2::new(0.0, -gravity);
            // cmd é a aceleração que o MOTOR precisa entregar
            // (já descontada a gravidade): inclina o nariz para ela.
            self.angle_target = cmd.x.atan2(-cmd.y).clamp(-0.65, 0.65);
            let along = cmd.x * self.angle.sin() - cmd.y * self.angle.cos();
            self.throttle = (along / (MAX_THRUST * s)).clamp(0.0, 1.0);
        }
        // Atitude: mola amortecida (RCS) perseguindo a inclinação.
        let ang_acc = (self.angle_target - self.angle) * 7.5 - self.ang_vel * 3.4;
        self.ang_vel += ang_acc * dt;
        self.angle += self.ang_vel * dt;
        // Propulsão ao longo do nariz; motor danificado perde força.
        let engine_health = 0.35 + 0.65 * self.integrity;
        let thrust_acc = self.nose_dir() * (self.throttle * MAX_THRUST * s * engine_health);
        self.vel += thrust_acc * dt;
        self.vel.y += gravity * dt;
        // Arrasto do ar (some com a altitude: no espaço é inércia).
        let drag = (-0.30 * env.air_density.clamp(0.0, 1.0) * dt).exp();
        self.vel = self.vel * drag;
        self.pos += self.vel * dt;
        // Câmera acompanha a subida na atmosfera: perto do topo do
        // quadro a velocidade de subida vira altitude do cosmos
        // (o render sobe o mundo), sem o foguete sair da tela.
        if env.floor_y.is_some() && self.mode == RocketMode::Flying {
            let ceiling = self.world_h * 0.66;
            if self.pos.y < ceiling && self.vel.y < -55.0 * s {
                self.vel.y += (-55.0 * s - self.vel.y) * (1.0 - (-dt * 2.6).exp());
                self.pos.y = self.pos.y.max(ceiling - 34.0 * s);
            }
        }
        // Limites suaves do quadro em voo livre (quique amortecido).
        let pad = 115.0 * s;
        if self.pos.x < pad {
            self.pos.x = pad;
            if self.vel.x < 0.0 {
                self.vel.x = -self.vel.x * 0.55;
            }
        } else if self.pos.x > self.world_w - pad {
            self.pos.x = self.world_w - pad;
            if self.vel.x > 0.0 {
                self.vel.x = -self.vel.x * 0.55;
            }
        }
        if env.floor_y.is_none() {
            // Base mínima: o nariz (365px acima) nunca sai do quadro.
            let top = self.world_h * 0.62;
            let bottom = self.world_h * 0.93;
            if self.pos.y < top {
                self.pos.y = top;
                if self.vel.y < 0.0 {
                    self.vel.y = -self.vel.y * 0.55;
                }
            } else if self.pos.y > bottom {
                self.pos.y = bottom;
                if self.vel.y > 0.0 {
                    self.vel.y = -self.vel.y * 0.55;
                }
            }
        }
        // Toque no piso (rua ou Lua): suave pousa e desliga, forte
        // amassa/racha e quica, brutal destrói em pedaços.
        if let Some(floor) = env.floor_y {
            if self.pos.y >= floor && self.vel.y > -10.0 * s {
                let impact = self.vel.y.max(0.0);
                let skid = self.vel.x.abs();
                self.pos.y = floor;
                if impact > 640.0 * s {
                    let d = ((impact / s - 640.0) / 850.0).clamp(0.05, 0.9);
                    self.integrity = (self.integrity - d).max(0.0);
                    self.dent = (self.dent + d * 1.3).min(1.0);
                    if impact > 900.0 * s {
                        self.glass = (self.glass - 0.6).max(0.0);
                    }
                    if self.integrity <= 0.0 {
                        self.explode(1.6);
                        return;
                    }
                    self.vel.y = -impact * 0.22;
                    self.vel.x *= 0.55;
                    self.ang_vel += self.vel.x.signum() * 0.35;
                    self.mode = RocketMode::Flying;
                } else {
                    if skid > 280.0 * s {
                        let d = ((skid / s - 280.0) / 1600.0).clamp(0.0, 0.3);
                        self.integrity = (self.integrity - d).max(0.0);
                        self.dent = (self.dent + d).min(1.0);
                    }
                    self.vel = Vec2::ZERO;
                    self.throttle = 0.0;
                    self.angle_target = 0.0;
                    self.mode = RocketMode::Parked;
                    self.landed_on = self.landing_on;
                    self.just_landed = true;
                }
            }
        }
    }

    fn step_debris(&mut self, dt: f32, env: RocketEnv) {
        if self.debris.is_empty() {
            return;
        }
        let s = self.scale;
        let gravity = GRAVITY * s * env.gravity_factor.max(0.0);
        let sub = ((dt / (1.0 / 240.0)).ceil() as usize).clamp(1, 32);
        let h = dt / sub as f32;
        for _ in 0..sub {
            for d in &mut self.debris {
                if d.asleep {
                    continue;
                }
                d.vel.y += gravity * h;
                let drag = (-0.12 * env.air_density.clamp(0.0, 1.0) * h).exp();
                d.vel = d.vel * drag;
                d.pos += d.vel * h;
                d.angle += d.ang_vel * h;
                if let Some(floor) = env.floor_y {
                    let rest = floor - d.size * 0.45;
                    if d.pos.y > rest {
                        d.pos.y = rest;
                        if d.vel.y > 90.0 * s {
                            d.vel.y = -d.vel.y * 0.38;
                            d.ang_vel *= 0.6;
                        } else {
                            d.vel.y = 0.0;
                            // Atrito: desliza e para, depois dorme.
                            d.vel.x *= (-3.2 * h).exp();
                            d.ang_vel *= (-3.2 * h).exp();
                            if d.vel.x.abs() < 7.0 * s && d.ang_vel.abs() < 0.08 {
                                d.vel = Vec2::ZERO;
                                d.ang_vel = 0.0;
                                d.asleep = true;
                            }
                        }
                    }
                }
                // Paredes do quadro.
                if d.pos.x < 30.0 * s {
                    d.pos.x = 30.0 * s;
                    d.vel.x = d.vel.x.abs() * 0.5;
                } else if d.pos.x > self.world_w - 30.0 * s {
                    d.pos.x = self.world_w - 30.0 * s;
                    d.vel.x = -d.vel.x.abs() * 0.5;
                }
            }
        }
    }

    /// Explosão/onda de choque: dano e impulso por distância;
    /// integridade zerada = foguete em pedaços físicos.
    pub fn apply_blast(&mut self, center: Vec2, radius: f32, force: f32) -> RocketDamageReport {
        let mut report = RocketDamageReport::default();
        if !self.active || !force.is_finite() || force <= 0.0 {
            return report;
        }
        if self.destroyed {
            // A onda também empurra os pedaços já soltos.
            for d in &mut self.debris {
                let delta = d.pos - center;
                let dist = delta.length();
                if dist < radius && dist > 1.0 {
                    d.vel += delta.normalized() * (force * 240.0 * (1.0 - dist / radius));
                    d.asleep = false;
                }
            }
            return report;
        }
        let c = self.center();
        let dist = c.distance(center);
        let reach = radius + 150.0 * self.scale;
        if dist > reach {
            return report;
        }
        let fall = (1.0 - dist / reach).clamp(0.0, 1.0);
        let power = force * (0.25 + 0.75 * fall);
        // Tanques de combustível: explosão fere o foguete bem mais
        // que o carro (0,34/força contra 0,16) — força ~3 em cima
        // destrói um foguete inteiro em pedaços.
        report.damage = (power * 0.34).min(self.integrity);
        self.integrity = (self.integrity - report.damage).max(0.0);
        self.dent = (self.dent + power * 0.24).min(1.0);
        if power > 0.55 && self.glass > 0.0 {
            self.glass = (self.glass - power * 0.5).max(0.0);
            report.glass_broke = self.glass <= 0.05;
        }
        let dir = (c - center).normalized();
        let dir = if dir.length_sq() < 0.01 {
            Vec2::new(1.0, -0.4).normalized()
        } else {
            dir
        };
        if self.mode != RocketMode::Parked || power > 0.8 {
            self.vel += dir * (power * 260.0 * self.scale);
            self.ang_vel += dir.x * power * 0.8;
            if self.mode == RocketMode::Parked {
                self.mode = RocketMode::Flying;
                self.landed_on = LandedOn::None;
                self.vel.y = self.vel.y.min(-power * 180.0 * self.scale);
            }
        }
        if self.integrity <= 0.0 {
            self.explode(force);
            report.destroyed_now = true;
        }
        report
    }

    /// Soco/chute no foguete: amassa, racha o vidro se for forte,
    /// empurra conforme a massa (grande: anda pouco no chão, gira
    /// no espaço) e pode quebrar de vez se já estiver ferido.
    pub fn apply_impact(&mut self, pos: Vec2, power: f32, dir: f32) -> RocketDamageReport {
        let mut report = RocketDamageReport::default();
        if !self.active || self.destroyed {
            return report;
        }
        let c = self.center();
        if (pos.x - c.x).abs() > 150.0 * self.scale || (pos.y - c.y).abs() > 220.0 * self.scale {
            return report;
        }
        report.damage = (power * 0.11).min(self.integrity);
        self.integrity = (self.integrity - report.damage).max(0.0);
        self.dent = (self.dent + power * 0.18).min(1.0);
        if power > 0.7 {
            self.glass = (self.glass - 0.35).max(0.0);
            report.glass_broke = self.glass <= 0.05;
        }
        self.vel.x += dir * power * 70.0 * self.scale;
        self.ang_vel += dir * power * 0.30;
        if self.integrity <= 0.0 {
            self.explode(1.2);
            report.destroyed_now = true;
        }
        report
    }

    /// Quebra o foguete inteiro em pedaços físicos nomeados
    /// (nariz, cápsula, tanque, aletas, motor...) com impulso
    /// radial + a velocidade que o foguete já tinha.
    fn explode(&mut self, force: f32) {
        if self.destroyed {
            return;
        }
        self.destroyed = true;
        self.throttle = 0.0;
        self.mode = RocketMode::Parked;
        // (x local, y local, tamanho, tipo) de cada pedaço.
        let parts: [(f32, f32, f32, u8); 15] = [
            (0.0, -338.0, 34.0, 1),   // nariz
            (-42.0, -240.0, 38.0, 3), // cápsula piloto
            (42.0, -240.0, 38.0, 3),  // cápsula passageiro
            (0.0, -292.0, 44.0, 0),   // topo do casco
            (-38.0, -170.0, 52.0, 0),
            (38.0, -170.0, 52.0, 0),
            (0.0, -120.0, 58.0, 4), // tanque
            (-40.0, -70.0, 46.0, 0),
            (40.0, -70.0, 46.0, 0),
            (-88.0, -52.0, 52.0, 1), // aleta esquerda
            (88.0, -52.0, 52.0, 1),  // aleta direita
            (0.0, -30.0, 48.0, 2),   // motor
            (-24.0, -205.0, 30.0, 0),
            (24.0, -205.0, 30.0, 4),
            (0.0, -88.0, 36.0, 1),
        ];
        let base_vel = self.vel;
        for (lx, ly, size, kind) in parts {
            self.spawn_counter += 1;
            let sd = self.spawn_counter;
            let h1 = ((sd.wrapping_mul(2654435761)) >> 8) as f32 / 16_777_216.0;
            let h2 = ((sd.wrapping_mul(2246822519)) >> 8) as f32 / 16_777_216.0;
            let pos = self.local_to_world(Vec2::new(lx, ly));
            let radial = Vec2::new(lx, ly + 180.0).normalized();
            let speed = (120.0 + force * 150.0) * (0.45 + h2) * self.scale;
            self.debris.push(RocketDebris {
                pos,
                vel: base_vel
                    + radial * speed
                    + Vec2::new((h1 - 0.5) * 160.0 * self.scale, -60.0 * h2 * self.scale),
                angle: self.angle + (h1 - 0.5) * 1.2,
                ang_vel: (h2 - 0.5) * 5.0,
                size: size * self.scale,
                mass: size * size * 0.03,
                kind,
                seed: sd,
                asleep: false,
            });
        }
    }
}

// ---------- desenho ----------

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

fn poly(pixmap: &mut Pixmap, pts: &[(f32, f32)], c: Color) {
    if pts.len() < 3 || c.a == 0 {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(pts[0].0, pts[0].1);
    for &(x, y) in &pts[1..] {
        pb.line_to(x, y);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        pixmap.fill_path(
            &path,
            &paint(c),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn line(pixmap: &mut Pixmap, a: Vec2, b: Vec2, w: f32, c: Color) {
    if c.a == 0 {
        return;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(a.x, a.y);
    pb.line_to(b.x, b.y);
    if let Some(path) = pb.finish() {
        let stroke = Stroke {
            width: w,
            line_cap: tiny_skia::LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
    }
}

fn circle(pixmap: &mut Pixmap, center: Vec2, r: f32, c: Color) {
    if r <= 0.0 || c.a == 0 {
        return;
    }
    if let Some(path) = PathBuilder::from_circle(center.x, center.y, r) {
        pixmap.fill_path(
            &path,
            &paint(c),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn ring(pixmap: &mut Pixmap, center: Vec2, r: f32, w: f32, c: Color) {
    if r <= 0.0 || c.a == 0 {
        return;
    }
    if let Some(path) = PathBuilder::from_circle(center.x, center.y, r) {
        let stroke = Stroke {
            width: w,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint(c), &stroke, Transform::identity(), None);
    }
}

/// Transformação local -> tela do foguete (com offset de câmera).
struct RocketView<'a> {
    rocket: &'a Rocket,
    offset: Vec2,
}

impl RocketView<'_> {
    fn pt(&self, lx: f32, ly: f32) -> (f32, f32) {
        let p = self.rocket.local_to_world(Vec2::new(lx, ly)) + self.offset;
        (p.x, p.y)
    }
    fn vpt(&self, lx: f32, ly: f32) -> Vec2 {
        self.rocket.local_to_world(Vec2::new(lx, ly)) + self.offset
    }
}

/// Parte de trás do foguete (antes dos ocupantes): chama do
/// motor, aletas, casco com cel-shading, nariz, faixa, interior
/// escuro da cápsula e fundo das janelas. Os ocupantes sentados
/// aparecem por cima do interior; a frente fecha o casco.
pub fn draw_rocket_back(pixmap: &mut Pixmap, rocket: &Rocket, offset: Vec2, time: f32) {
    if !rocket.active {
        return;
    }
    let s = rocket.scale;
    let v = RocketView { rocket, offset };
    if rocket.destroyed {
        draw_debris(pixmap, rocket, offset);
        return;
    }
    // Sombra no piso quando perto dele (some com a altura).
    // Chama do motor: cone tremulante proporcional ao acelerador,
    // núcleo branco -> amarelo -> laranja transparente.
    if rocket.throttle > 0.03 {
        let t = rocket.throttle;
        let flicker = 0.86 + 0.28 * (time * 37.0).sin().abs();
        let len = (120.0 + 190.0 * t) * flicker;
        let wdt = 30.0 + 34.0 * t;
        poly(
            pixmap,
            &[v.pt(-wdt, -6.0), v.pt(wdt, -6.0), v.pt(0.0, len)],
            Color::rgba(255, 122, 32, 150),
        );
        poly(
            pixmap,
            &[
                v.pt(-wdt * 0.68, -6.0),
                v.pt(wdt * 0.68, -6.0),
                v.pt(0.0, len * 0.72),
            ],
            Color::rgba(255, 186, 62, 205),
        );
        poly(
            pixmap,
            &[
                v.pt(-wdt * 0.38, -6.0),
                v.pt(wdt * 0.38, -6.0),
                v.pt(0.0, len * 0.44),
            ],
            Color::rgba(255, 244, 205, 235),
        );
        // Brilho da chama tingindo a base.
        circle(
            pixmap,
            v.vpt(0.0, 26.0),
            (52.0 + 60.0 * t) * s,
            Color::rgba(255, 160, 60, 52),
        );
    }
    let hull = Color::rgb(238, 242, 248);
    let hull_light = Color::rgb(255, 255, 255);
    let hull_shadow = Color::rgb(168, 182, 204);
    let red = Color::rgb(214, 48, 58);
    let red_dark = Color::rgb(150, 28, 40);
    let outline = Color::rgb(38, 44, 66);
    // Aletas grandes com volume (trás do casco).
    for side in [-1.0_f32, 1.0] {
        poly(
            pixmap,
            &[
                v.pt(side * 52.0, -168.0),
                v.pt(side * 108.0, -38.0),
                v.pt(side * 112.0, 0.0),
                v.pt(side * 56.0, -6.0),
            ],
            red,
        );
        poly(
            pixmap,
            &[
                v.pt(side * 52.0, -168.0),
                v.pt(side * 84.0, -60.0),
                v.pt(side * 56.0, -6.0),
            ],
            red_dark,
        );
        line(
            pixmap,
            v.vpt(side * 108.0, -38.0),
            v.vpt(side * 112.0, 0.0),
            3.5 * s,
            outline,
        );
    }
    // Casco principal: silhueta afunilada com ombro para o nariz.
    poly(
        pixmap,
        &[
            v.pt(-58.0, -26.0),
            v.pt(-66.0, -120.0),
            v.pt(-68.0, -220.0),
            v.pt(-58.0, -300.0),
            v.pt(-30.0, -338.0),
            v.pt(0.0, -366.0),
            v.pt(30.0, -338.0),
            v.pt(58.0, -300.0),
            v.pt(68.0, -220.0),
            v.pt(66.0, -120.0),
            v.pt(58.0, -26.0),
        ],
        hull,
    );
    // Cel-shading: luz à esquerda, sombra à direita, contorno.
    poly(
        pixmap,
        &[
            v.pt(-58.0, -26.0),
            v.pt(-66.0, -120.0),
            v.pt(-68.0, -220.0),
            v.pt(-58.0, -300.0),
            v.pt(-34.0, -300.0),
            v.pt(-38.0, -26.0),
        ],
        hull_light,
    );
    poly(
        pixmap,
        &[
            v.pt(34.0, -300.0),
            v.pt(58.0, -300.0),
            v.pt(68.0, -220.0),
            v.pt(66.0, -120.0),
            v.pt(58.0, -26.0),
            v.pt(38.0, -26.0),
        ],
        hull_shadow,
    );
    // Nariz vermelho com brilho.
    poly(
        pixmap,
        &[
            v.pt(-58.0, -300.0),
            v.pt(-30.0, -338.0),
            v.pt(0.0, -366.0),
            v.pt(30.0, -338.0),
            v.pt(58.0, -300.0),
            v.pt(34.0, -288.0),
            v.pt(-34.0, -288.0),
        ],
        red,
    );
    poly(
        pixmap,
        &[
            v.pt(-30.0, -338.0),
            v.pt(-8.0, -356.0),
            v.pt(-16.0, -300.0),
            v.pt(-40.0, -298.0),
        ],
        Color::rgba(255, 190, 180, 120),
    );
    line(
        pixmap,
        v.vpt(-58.0, -300.0),
        v.vpt(58.0, -300.0),
        4.0 * s,
        outline,
    );
    // Faixas do casco e rebites.
    poly(
        pixmap,
        &[
            v.pt(-67.0, -150.0),
            v.pt(67.0, -150.0),
            v.pt(66.0, -128.0),
            v.pt(-66.0, -128.0),
        ],
        red,
    );
    poly(
        pixmap,
        &[
            v.pt(-64.0, -58.0),
            v.pt(64.0, -58.0),
            v.pt(61.0, -40.0),
            v.pt(-61.0, -40.0),
        ],
        Color::rgb(52, 96, 168),
    );
    for i in 0..7 {
        let x = -48.0 + i as f32 * 16.0;
        circle(
            pixmap,
            v.vpt(x, -139.0),
            2.6 * s,
            Color::rgba(255, 225, 215, 220),
        );
        circle(
            pixmap,
            v.vpt(x, -49.0),
            2.6 * s,
            Color::rgba(210, 232, 255, 220),
        );
    }
    // Interior escuro da cápsula (atrás dos ocupantes) + fundo
    // das duas janelas redondas.
    poly(
        pixmap,
        &[
            v.pt(-62.0, -288.0),
            v.pt(62.0, -288.0),
            v.pt(66.0, -158.0),
            v.pt(-66.0, -158.0),
        ],
        Color::rgba(22, 28, 46, 255),
    );
    for wx in [-42.0, 42.0] {
        circle(pixmap, v.vpt(wx, -225.0), 41.0 * s, Color::rgb(16, 22, 38));
    }
    // Bocal do motor.
    poly(
        pixmap,
        &[
            v.pt(-30.0, -28.0),
            v.pt(30.0, -28.0),
            v.pt(42.0, 2.0),
            v.pt(-42.0, 2.0),
        ],
        Color::rgb(70, 76, 92),
    );
    poly(
        pixmap,
        &[
            v.pt(-30.0, -28.0),
            v.pt(-8.0, -28.0),
            v.pt(-14.0, 2.0),
            v.pt(-42.0, 2.0),
        ],
        Color::rgb(104, 112, 130),
    );
    // Amassado/fuligem conforme o dano.
    if rocket.dent > 0.04 {
        let d = rocket.dent;
        poly(
            pixmap,
            &[
                v.pt(20.0, -120.0),
                v.pt(66.0, -104.0),
                v.pt(62.0, -44.0),
                v.pt(26.0, -52.0),
                v.pt(12.0, -84.0),
            ],
            Color::rgba(52, 48, 56, (165.0 * d) as u8),
        );
        for i in 0..3 {
            let yy = -104.0 + i as f32 * 20.0;
            line(
                pixmap,
                v.vpt(22.0, yy),
                v.vpt(22.0 + 38.0 * d, yy + 7.0),
                2.6 * s,
                Color::rgba(28, 26, 34, (180.0 * d) as u8),
            );
        }
    }
    // Contornos laterais.
    line(
        pixmap,
        v.vpt(-58.0, -300.0),
        v.vpt(-68.0, -220.0),
        3.5 * s,
        outline,
    );
    line(
        pixmap,
        v.vpt(-68.0, -220.0),
        v.vpt(-58.0, -26.0),
        3.5 * s,
        outline,
    );
    line(
        pixmap,
        v.vpt(58.0, -300.0),
        v.vpt(68.0, -220.0),
        3.5 * s,
        outline,
    );
    line(
        pixmap,
        v.vpt(68.0, -220.0),
        v.vpt(58.0, -26.0),
        3.5 * s,
        outline,
    );
}

/// Frente do foguete (depois dos ocupantes): painel inferior
/// cobrindo as pernas, molduras e vidro translúcido das janelas
/// sobre as cabeças, escotilha e rachaduras do vidro.
pub fn draw_rocket_front(pixmap: &mut Pixmap, rocket: &Rocket, offset: Vec2, _time: f32) {
    if !rocket.active || rocket.destroyed {
        return;
    }
    let s = rocket.scale;
    let v = RocketView { rocket, offset };
    let hull = Color::rgb(238, 242, 248);
    let hull_shadow = Color::rgb(168, 182, 204);
    let outline = Color::rgb(38, 44, 66);
    // Painel da cápsula abaixo das janelas (cobre pernas/tronco
    // baixo de quem está sentado, como a porta do carro).
    poly(
        pixmap,
        &[
            v.pt(-66.0, -172.0),
            v.pt(66.0, -172.0),
            v.pt(64.0, -64.0),
            v.pt(-64.0, -64.0),
        ],
        hull,
    );
    poly(
        pixmap,
        &[
            v.pt(34.0, -172.0),
            v.pt(66.0, -172.0),
            v.pt(64.0, -64.0),
            v.pt(38.0, -64.0),
        ],
        hull_shadow,
    );
    line(
        pixmap,
        v.vpt(-66.0, -172.0),
        v.vpt(66.0, -172.0),
        4.0 * s,
        outline,
    );
    // Faixas do casco por cima do painel (vermelha e azul).
    poly(
        pixmap,
        &[
            v.pt(-66.0, -150.0),
            v.pt(66.0, -150.0),
            v.pt(66.0, -128.0),
            v.pt(-66.0, -128.0),
        ],
        Color::rgb(214, 48, 58),
    );
    poly(
        pixmap,
        &[
            v.pt(-65.0, -84.0),
            v.pt(65.0, -84.0),
            v.pt(64.0, -66.0),
            v.pt(-64.0, -66.0),
        ],
        Color::rgb(52, 96, 168),
    );
    for i in 0..7 {
        let x = -48.0 + i as f32 * 16.0;
        circle(
            pixmap,
            v.vpt(x, -139.0),
            2.6 * s,
            Color::rgba(255, 225, 215, 220),
        );
        circle(
            pixmap,
            v.vpt(x, -75.0),
            2.6 * s,
            Color::rgba(210, 232, 255, 220),
        );
    }
    // Escotilha lateral que abre para fora ao entrar/sair.
    let swing = rocket.door_open * 30.0;
    poly(
        pixmap,
        &[
            v.pt(14.0, -168.0),
            v.pt(58.0 + swing, -168.0 - swing * 0.4),
            v.pt(58.0 + swing, -92.0 - swing * 0.4),
            v.pt(14.0, -92.0),
        ],
        Color::rgba(226, 234, 246, 255),
    );
    line(
        pixmap,
        v.vpt(14.0, -168.0),
        v.vpt(14.0, -92.0),
        3.0 * s,
        outline,
    );
    line(
        pixmap,
        v.vpt(58.0 + swing, -168.0 - swing * 0.4),
        v.vpt(58.0 + swing, -92.0 - swing * 0.4),
        3.0 * s,
        outline,
    );
    circle(
        pixmap,
        v.vpt(48.0 + swing, -130.0 - swing * 0.4),
        5.0 * s,
        Color::rgb(52, 96, 168),
    );
    // Janelas: aro metálico, vidro translúcido com reflexo e
    // rachaduras proporcionais ao dano (ocupantes visíveis).
    let glass_a = if rocket.glass <= 0.05 { 24 } else { 82 };
    for wx in [-42.0, 42.0] {
        let c = v.vpt(wx, -225.0);
        ring(pixmap, c, 41.0 * s, 7.0 * s, Color::rgb(96, 108, 130));
        ring(pixmap, c, 45.0 * s, 2.6 * s, outline);
        circle(pixmap, c, 38.0 * s, Color::rgba(150, 205, 240, glass_a));
        if rocket.glass > 0.05 {
            poly(
                pixmap,
                &[
                    v.pt(wx - 24.0, -252.0),
                    v.pt(wx - 8.0, -258.0),
                    v.pt(wx + 16.0, -202.0),
                    v.pt(wx + 2.0, -196.0),
                ],
                Color::rgba(238, 252, 255, 84),
            );
        }
        // Rebites do aro.
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::TAU / 8.0 + 0.39;
            let p = Vec2::new(c.x + a.cos() * 41.0 * s, c.y + a.sin() * 41.0 * s);
            circle(pixmap, p, 2.4 * s, Color::rgb(210, 220, 236));
        }
        if rocket.glass < 0.85 {
            let crack = Color::rgba(242, 250, 255, 200);
            for (dx, dy) in [
                (24.0, -16.0),
                (30.0, 10.0),
                (6.0, 28.0),
                (-22.0, 18.0),
                (-28.0, -12.0),
                (0.0, -30.0),
            ] {
                let reach = (0.85 - rocket.glass) * 1.5;
                line(
                    pixmap,
                    c,
                    v.vpt(wx + dx * reach, -225.0 + dy * reach),
                    1.7 * s,
                    crack,
                );
            }
            circle(pixmap, c, 3.2 * s, crack);
        }
    }
    // Coluna central entre as janelas.
    line(
        pixmap,
        v.vpt(0.0, -288.0),
        v.vpt(0.0, -172.0),
        9.0 * s,
        hull,
    );
    line(
        pixmap,
        v.vpt(0.0, -288.0),
        v.vpt(0.0, -172.0),
        2.6 * s,
        outline,
    );
}

/// Pedaços do foguete destruído: polígonos irregulares girando,
/// coloridos pela parte que eram, com fuligem.
fn draw_debris(pixmap: &mut Pixmap, rocket: &Rocket, offset: Vec2) {
    for d in &rocket.debris {
        let base = match d.kind {
            1 => Color::rgb(214, 48, 58),
            2 => Color::rgb(80, 86, 102),
            3 => Color::rgb(52, 96, 168),
            4 => Color::rgb(238, 138, 44),
            _ => Color::rgb(232, 238, 246),
        };
        let mut pts = Vec::with_capacity(6);
        for k in 0..6 {
            let a = d.angle + k as f32 / 6.0 * std::f32::consts::TAU;
            let rr = d.size * 0.5 * (0.66 + ((d.seed as usize + k * 7) % 5) as f32 * 0.13);
            let p = d.pos + offset + Vec2::new(a.cos() * rr, a.sin() * rr);
            pts.push((p.x, p.y));
        }
        poly(pixmap, &pts, base);
        let c = d.pos + offset;
        circle(pixmap, c, d.size * 0.16, base.darken(0.55));
        line(
            pixmap,
            Vec2::new(pts[0].0, pts[0].1),
            Vec2::new(pts[2].0, pts[2].1),
            1.6 * rocket.scale,
            Color::rgba(40, 38, 46, 200),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rocket() -> Rocket {
        let mut r = Rocket::new(1280.0, 720.0, 1.0);
        r.spawn(640.0, 576.0);
        r
    }

    fn env(gravity: f32, air: f32, floor: Option<f32>) -> RocketEnv {
        RocketEnv {
            gravity_factor: gravity,
            air_density: air,
            floor_y: floor,
        }
    }

    fn run(r: &mut Rocket, seconds: f32, e: RocketEnv) {
        let steps = (seconds * 60.0) as usize;
        for _ in 0..steps {
            r.step(1.0 / 60.0, e);
        }
    }

    #[test]
    fn ignicao_vence_gravidade_e_sobe_acelerando() {
        let mut r = rocket();
        assert_eq!(r.mode, RocketMode::Parked);
        r.ignite(1.0);
        // 0,3s: já saiu do chão subindo.
        run(&mut r, 0.3, env(1.0, 1.0, Some(576.0)));
        assert!(r.pos.y < 560.0, "não decolou: y={}", r.pos.y);
        assert!(r.vel.y < -200.0, "subindo devagar: vy={}", r.vel.y);
        let vy1 = r.vel.y;
        run(&mut r, 0.7, env(1.0, 1.0, Some(576.0)));
        // Acelerando para cima (propulsão > gravidade + arrasto)
        // ou já na velocidade de cruzeiro da câmera que acompanha.
        assert!(r.vel.y <= vy1 + 1.0, "não acelerou: {vy1} -> {}", r.vel.y);
        assert!(
            r.pos.y <= 446.0,
            "teto da câmera (nariz no quadro): y={}",
            r.pos.y
        );
        // Sem motor, a gravidade da rua derruba de volta.
        r.throttle = 0.0;
        run(&mut r, 2.5, env(1.0, 1.0, Some(576.0)));
        assert!(
            r.pos.y >= 500.0 || r.mode == RocketMode::Parked,
            "não caiu: y={}",
            r.pos.y
        );
    }

    #[test]
    fn inercia_no_espaco_conserva_velocidade_e_giro() {
        let mut r = rocket();
        r.pos = Vec2::new(640.0, 580.0);
        r.mode = RocketMode::Flying;
        r.landed_on = LandedOn::None;
        r.maneuver(2.0, -0.8);
        let v0 = r.vel;
        assert!(v0.x < -120.0 && v0.y < 0.0, "impulso fraco: {v0:?}");
        assert!(r.ang_vel < -0.4, "não girou: {}", r.ang_vel);
        // Espaço: sem ar e gravidade ~0, velocidade se conserva.
        run(&mut r, 1.5, env(0.0, 0.0, None));
        assert!(
            (r.vel.x - v0.x).abs() < 0.01,
            "inércia x quebrada: {} -> {}",
            v0.x,
            r.vel.x
        );
        assert!(
            (r.vel.y - v0.y).abs() < 0.01,
            "inércia y quebrada: {} -> {}",
            v0.y,
            r.vel.y
        );
        assert!(r.pos.x < 640.0 - 180.0, "não derivou: x={}", r.pos.x);
        // Inclinação perseguiu o alvo da manobra.
        assert!(r.angle < -0.45, "não inclinou: {}", r.angle);
    }

    #[test]
    fn pouso_guiado_suave_na_terra_e_na_lua() {
        // Terra: desce de alto e deslocado, pousa inteiro.
        let mut r = rocket();
        r.pos = Vec2::new(420.0, 430.0);
        r.vel = Vec2::new(60.0, 40.0);
        r.mode = RocketMode::Flying;
        r.begin_landing(Vec2::new(700.0, 576.0), LandedOn::Earth);
        let mut landed_at = None;
        for i in 0..60 * 14 {
            r.step(1.0 / 60.0, env(1.0, 1.0, Some(576.0)));
            if r.mode == RocketMode::Parked {
                landed_at = Some(i as f32 / 60.0);
                break;
            }
        }
        assert!(
            landed_at.is_some(),
            "não pousou na Terra: pos={:?} vel={:?}",
            r.pos,
            r.vel
        );
        assert!(
            (r.pos.x - 700.0).abs() < 26.0,
            "pousou longe do alvo: x={}",
            r.pos.x
        );
        assert_eq!(r.pos.y, 576.0);
        assert_eq!(r.throttle, 0.0);
        assert!(
            r.integrity > 0.97,
            "pouso suave não pode ferir: {}",
            r.integrity
        );
        assert!(r.take_just_landed());
        assert_eq!(r.landed_on, LandedOn::Earth);
        // Pousado se endireita (inclinação do toque não congela).
        r.angle = 0.18;
        run(&mut r, 1.2, env(1.0, 1.0, Some(576.0)));
        assert!(r.angle.abs() < 0.02, "foguete pousado torto: {}", r.angle);
        // Lua: gravidade 0,16, sem ar, superfície mais alta.
        let mut r = rocket();
        r.pos = Vec2::new(900.0, 470.0);
        r.vel = Vec2::new(-40.0, 0.0);
        r.mode = RocketMode::Flying;
        r.begin_landing(Vec2::new(640.0, 562.0), LandedOn::Moon);
        for _ in 0..60 * 16 {
            r.step(1.0 / 60.0, env(0.16, 0.0, Some(562.0)));
            if r.mode == RocketMode::Parked {
                break;
            }
        }
        assert_eq!(
            r.mode,
            RocketMode::Parked,
            "não pousou na Lua: pos={:?}",
            r.pos
        );
        assert!(
            (r.pos.x - 640.0).abs() < 26.0,
            "fora do alvo lunar: x={}",
            r.pos.x
        );
        assert!(r.integrity > 0.97);
    }

    #[test]
    fn explosao_destroi_em_pedacos_fisicos_que_caem_e_dormem() {
        let mut r = rocket();
        // Explosão fraca/longe: amassa mas não destrói.
        let weak = r.apply_blast(Vec2::new(640.0, 300.0), 300.0, 0.7);
        assert!(weak.any() && !weak.destroyed_now && !r.destroyed);
        assert!(r.integrity < 1.0 && r.dent > 0.0);
        // Explosão forte em cima: vira pedaços com massa.
        let strong = r.apply_blast(r.center(), 420.0, 3.2);
        assert!(strong.destroyed_now && r.destroyed);
        assert!(r.debris.len() >= 12, "pedaços: {}", r.debris.len());
        assert!(r.debris.iter().all(|d| d.mass > 0.0 && d.size > 0.0));
        // Pedaços voam, caem no piso, quicam e dormem sem NaN.
        run(&mut r, 6.0, env(1.0, 1.0, Some(576.0)));
        assert!(r
            .debris
            .iter()
            .all(|d| d.pos.x.is_finite() && d.pos.y.is_finite()));
        assert!(
            r.debris.iter().all(|d| d.pos.y <= 576.0 + 1.0),
            "pedaço atravessou o chão"
        );
        assert!(
            r.debris.iter().filter(|d| d.asleep).count() >= 8,
            "pedaços não dormiram"
        );
        // Destruído não aceita mais dano no casco.
        assert!(!r.apply_impact(r.center(), 0.9, 1.0).any());
    }

    #[test]
    fn soco_amassa_e_queda_brutal_quebra() {
        let mut r = rocket();
        let hit = r.apply_impact(Vec2::new(640.0, 420.0), 0.9, 1.0);
        assert!(hit.any() && r.dent > 0.05 && r.glass < 1.0);
        // Longe demais não acerta.
        assert!(!r.apply_impact(Vec2::new(60.0, 80.0), 0.9, 1.0).any());
        // Queda brutal sem motor: bate, fere muito ou destrói.
        let mut r = rocket();
        r.pos = Vec2::new(640.0, 300.0);
        r.vel = Vec2::new(0.0, 1500.0);
        r.mode = RocketMode::Flying;
        run(&mut r, 1.0, env(1.0, 1.0, Some(576.0)));
        assert!(
            r.destroyed || r.integrity < 0.45,
            "queda brutal sem estrago: {}",
            r.integrity
        );
        // Determinismo: mesma sequência, mesmo estado.
        let run_seq = || {
            let mut r = rocket();
            r.ignite(0.9);
            run(&mut r, 1.2, env(0.5, 0.4, Some(576.0)));
            r.maneuver(1.5, 0.6);
            run(&mut r, 1.2, env(0.04, 0.0, None));
            (r.pos, r.vel, r.angle)
        };
        assert_eq!(run_seq(), run_seq());
    }
}
