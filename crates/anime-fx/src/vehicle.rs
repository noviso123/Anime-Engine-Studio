//! Carro dirigível com física completa (pedidos do Jhonatan, 22h31
//! "dirigir" + P3 do mapa de física): motor com curva de torque,
//! freio, arrasto, atrito de rolamento, rodas que giram pela
//! distância, suspensão com molas (carroceria balança e arfa ao
//! acelerar/frear), derrapagem com marcas de pneu no asfalto,
//! farol com cone de luz, luz de freio, buzina, porta que abre,
//! motorista e passageiro sentados dentro (visíveis pelo vidro),
//! lataria que amassa, vidro que racha, fumaça do motor danificado
//! e capotamento/lançamento por explosão. Como tudo no motor, o
//! carro é físico e DESTRUTÍVEL: soco/chute amassam, explosão
//! lança e quebra. Determinístico; seek para trás reconstrói.

use anime_core::{Color, Vec2};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Resultado de danificar o carro (explosão/golpe).
#[derive(Debug, Clone, Default)]
pub struct VehicleDamageReport {
    pub damage: f32,
    pub glass_broke: bool,
    pub launched: bool,
}

impl VehicleDamageReport {
    pub fn any(&self) -> bool {
        self.damage > 0.001
    }
}

/// Carro da cena. Inativo até `spawn`; depois física própria no
/// `step`. Coordenadas: `x` é o centro, `y_off` o quanto a
/// carroceria está acima do chão (0 = rodas no asfalto).
#[derive(Debug, Clone)]
pub struct Vehicle {
    pub active: bool,
    pub x: f32,
    pub ground_y: f32,
    pub scale: f32,
    /// Largura do quadro (parede invisível nas bordas).
    pub world_w: f32,
    pub vx: f32,
    pub vy: f32,
    pub y_off: f32,
    /// -1..=1 (ré .. aceleração total).
    pub throttle: f32,
    pub braking: bool,
    /// Direção que a frente aponta: 1 direita, -1 esquerda.
    pub facing: f32,
    pub wheel_angle: f32,
    /// Suspensão: deslocamento vertical da carroceria e velocidade.
    pub susp_y: f32,
    pub susp_vy: f32,
    /// Arfagem (pitch) da carroceria: acelera = nariz sobe.
    pub pitch: f32,
    pub pitch_v: f32,
    /// Rotação livre quando lançado/capotando.
    pub angle: f32,
    pub ang_vel: f32,
    pub integrity: f32,
    /// 1 = vidro inteiro, 0 = estilhaçado.
    pub glass: f32,
    /// Amassado da lataria 0..=1.
    pub dent: f32,
    pub headlights: bool,
    /// Tempo restante da buzina (anéis desenhados).
    pub honk_t: f32,
    pub door_open: f32,
    pub door_target: f32,
    pub driver: Option<String>,
    pub passenger: Option<String>,
    /// Marcas de pneu (x, força 0..=1) que somem devagar.
    pub skid_marks: Vec<(f32, f32)>,
    skid_acc: f32,
    /// Acumulador para emissão de fumaça/poeira pelo render.
    pub emit_acc: f32,
}

impl Vehicle {
    pub fn new(world_w: f32, ground_y: f32, scale: f32) -> Self {
        Self {
            active: false,
            x: world_w * 0.5,
            ground_y,
            scale: if scale > 0.0 { scale } else { 1.0 },
            world_w,
            vx: 0.0,
            vy: 0.0,
            y_off: 0.0,
            throttle: 0.0,
            braking: false,
            facing: 1.0,
            wheel_angle: 0.0,
            susp_y: 0.0,
            susp_vy: 0.0,
            pitch: 0.0,
            pitch_v: 0.0,
            angle: 0.0,
            ang_vel: 0.0,
            integrity: 1.0,
            glass: 1.0,
            dent: 0.0,
            headlights: true,
            honk_t: 0.0,
            door_open: 0.0,
            door_target: 0.0,
            driver: None,
            passenger: None,
            skid_marks: Vec::new(),
            skid_acc: 0.0,
            emit_acc: 0.0,
        }
    }

    pub fn spawn(&mut self, x: f32) {
        self.active = true;
        self.x = x.clamp(
            190.0 * self.scale,
            (self.world_w - 190.0 * self.scale).max(190.0 * self.scale),
        );
        self.vx = 0.0;
        self.vy = 0.0;
        self.y_off = 0.0;
        self.throttle = 0.0;
        self.braking = false;
        self.integrity = 1.0;
        self.glass = 1.0;
        self.dent = 0.0;
        self.angle = 0.0;
        self.ang_vel = 0.0;
        self.door_target = 0.0;
        self.door_open = 0.0;
    }

    /// Comprimento total da carroceria.
    pub fn length(&self) -> f32 {
        340.0 * self.scale
    }

    pub fn speed(&self) -> f32 {
        self.vx.abs()
    }

    /// Derrapando: freio forte em velocidade ou arrancada patinando.
    pub fn skidding(&self) -> bool {
        if !self.active || self.y_off > 2.0 * self.scale {
            return false;
        }
        (self.braking && self.speed() > 170.0 * self.scale)
            || (self.throttle.abs() > 0.85
                && self.speed() < 60.0 * self.scale
                && self.integrity > 0.2)
    }

    /// Posição dos "pés" do ocupante sentado (o rig senta a partir
    /// daí; a cabeça fica dentro da janela).
    pub fn seat_pos(&self, driver: bool) -> Vec2 {
        let s = self.scale;
        let local_x = if driver { 52.0 } else { -58.0 } * self.facing * s;
        Vec2::new(
            self.x + local_x,
            self.ground_y - self.y_off + 39.0 * s + self.susp_y,
        )
    }

    pub fn center(&self) -> Vec2 {
        Vec2::new(self.x, self.ground_y - self.y_off - 62.0 * self.scale)
    }

    /// Avança a física do carro. Retorna a aceleração aplicada
    /// (para poeira/câmera no render).
    pub fn step(&mut self, dt: f32) -> f32 {
        if !self.active || dt <= 0.0 {
            return 0.0;
        }
        let s = self.scale;
        let sub = (dt / (1.0 / 240.0)).ceil().max(1.0) as usize;
        let h = dt / sub as f32;
        let mut last_accel = 0.0;
        for _ in 0..sub {
            last_accel = self.step_sub(h);
        }
        // Porta abre/fecha suave; buzina expira; marcas somem.
        self.door_open += (self.door_target - self.door_open) * (1.0 - (-dt * 7.0).exp());
        self.honk_t = (self.honk_t - dt).max(0.0);
        for m in &mut self.skid_marks {
            m.1 -= dt * 0.03;
        }
        self.skid_marks.retain(|m| m.1 > 0.02);
        // Marcas de pneu enquanto derrapa.
        if self.skidding() {
            self.skid_acc += dt * 30.0;
            while self.skid_acc >= 1.0 {
                self.skid_acc -= 1.0;
                for wx in [-105.0, 105.0] {
                    self.skid_marks.push((self.x + wx * s, 0.85));
                }
                if self.skid_marks.len() > 420 {
                    self.skid_marks.drain(0..40);
                }
            }
        }
        last_accel
    }

    fn step_sub(&mut self, dt: f32) -> f32 {
        let s = self.scale;
        let airborne = self.y_off > 0.5 * s || self.vy < 0.0;
        let mut accel = 0.0;
        if airborne {
            // Lançado: gravidade + rotação livre até pousar.
            self.vy += 1750.0 * s * dt;
            self.y_off -= self.vy * dt;
            self.angle += self.ang_vel * dt;
            self.vx *= (-0.25 * dt).exp();
            if self.y_off <= 0.0 {
                // Pouso: suspensão absorve, dano se caiu forte.
                let impact = self.vy.max(0.0);
                self.y_off = 0.0;
                self.vy = 0.0;
                self.susp_vy += impact * 0.55;
                self.pitch_v += self.ang_vel * 0.4;
                self.ang_vel = 0.0;
                // Endireita para o múltiplo de volta mais perto
                // (capotou = fica de cabeça para baixo se passou).
                let turns = (self.angle / std::f32::consts::TAU).round();
                self.angle = turns * std::f32::consts::TAU
                    + if (self.angle - turns * std::f32::consts::TAU).abs() > 1.9 {
                        std::f32::consts::PI * (self.angle - turns * std::f32::consts::TAU).signum()
                    } else {
                        0.0
                    };
                if impact > 520.0 * s {
                    let d = ((impact / s - 520.0) / 1600.0).clamp(0.0, 0.45);
                    self.integrity = (self.integrity - d).max(0.0);
                    self.dent = (self.dent + d * 1.4).min(1.0);
                    if impact > 760.0 * s {
                        self.glass = (self.glass - 0.5).max(0.0);
                    }
                }
                self.vx *= 0.72;
            }
        } else {
            self.y_off = 0.0;
            self.vy = 0.0;
            // Motor: curva de torque cai perto da velocidade máxima;
            // motor danificado perde força.
            let engine_health = 0.25 + 0.75 * self.integrity;
            if self.throttle.abs() > 0.01 && !self.braking {
                let top = 640.0 * s;
                let curve =
                    (1.0 - (self.vx * self.throttle.signum() / top).clamp(-0.4, 1.0)).max(0.0);
                accel = self.throttle * 560.0 * s * curve * engine_health;
            }
            // Freio forte contra o movimento.
            if self.braking && self.vx.abs() > 1.0 {
                let brake = 980.0 * s;
                accel -= self.vx.signum() * brake;
                if (self.vx + accel * dt).signum() != self.vx.signum() {
                    // Para sem andar para trás.
                    accel = -self.vx / dt;
                }
            }
            self.vx += accel * dt;
            // Arrasto aerodinâmico + atrito de rolamento.
            self.vx *= (-0.28 * dt).exp();
            if self.throttle.abs() < 0.01 && !self.braking {
                let roll = 55.0 * s * dt;
                self.vx = if self.vx.abs() <= roll {
                    0.0
                } else {
                    self.vx - self.vx.signum() * roll
                };
            }
            if self.vx.abs() < 2.0 * s && self.throttle.abs() < 0.01 {
                self.vx = 0.0;
            }
            // Frente vira para o sentido da marcha sustentada.
            if self.vx > 40.0 * s {
                self.facing = 1.0;
            } else if self.vx < -40.0 * s {
                self.facing = -1.0;
            }
        }
        self.x += self.vx * dt;
        // Rodas giram pela distância percorrida.
        let wheel_r = 27.0 * s;
        self.wheel_angle += self.vx * dt / wheel_r;
        // Bordas do quadro: bate e amassa se vier rápido.
        let half = self.length() * 0.5;
        if self.x < half {
            if self.vx < -260.0 * s {
                self.dent = (self.dent + 0.25).min(1.0);
                self.integrity = (self.integrity - 0.12).max(0.0);
                self.susp_vy += 160.0 * s;
            }
            self.x = half;
            self.vx = if self.vx < 0.0 {
                -self.vx * 0.22
            } else {
                self.vx
            };
        } else if self.x > self.world_w - half {
            if self.vx > 260.0 * s {
                self.dent = (self.dent + 0.25).min(1.0);
                self.integrity = (self.integrity - 0.12).max(0.0);
                self.susp_vy += 160.0 * s;
            }
            self.x = self.world_w - half;
            self.vx = if self.vx > 0.0 {
                -self.vx * 0.22
            } else {
                self.vx
            };
        }
        // Suspensão: mola amortecida perseguindo o relevo da rua
        // (ondulação determinística) + transferência de peso.
        let road = if self.y_off <= 0.5 * s {
            (self.x * 0.021).sin() * 2.2 * s * (self.speed() / (420.0 * s)).min(1.0)
        } else {
            0.0
        };
        let k = 190.0;
        let c = 15.0;
        self.susp_vy += (-k * (self.susp_y - road) - c * self.susp_vy) * dt;
        self.susp_y += self.susp_vy * dt;
        // Arfagem: acelera levanta o nariz, freia mergulha.
        let pitch_target = (-accel * 0.00011).clamp(-0.055, 0.055)
            + if self.braking && self.speed() > 60.0 * s {
                0.035 * self.vx.signum()
            } else {
                0.0
            };
        self.pitch_v += (-120.0 * (self.pitch - pitch_target) - 13.0 * self.pitch_v) * dt;
        self.pitch += self.pitch_v * dt;
        accel
    }

    /// Explosão/onda de choque: empurra, lança, amassa e racha o
    /// vidro conforme distância e força.
    pub fn apply_blast(&mut self, center: Vec2, radius: f32, force: f32) -> VehicleDamageReport {
        let mut report = VehicleDamageReport::default();
        if !self.active {
            return report;
        }
        let c = self.center();
        let dx = c.x - center.x;
        let dy = c.y - center.y;
        let dist = (dx * dx + dy * dy).sqrt();
        let reach = radius + self.length() * 0.5;
        if dist > reach {
            return report;
        }
        let fall = (1.0 - dist / reach).clamp(0.0, 1.0);
        let power = force * (0.25 + 0.75 * fall);
        report.damage = (power * 0.16).min(self.integrity);
        self.integrity = (self.integrity - report.damage).max(0.0);
        self.dent = (self.dent + power * 0.22).min(1.0);
        if power > 0.55 && self.glass > 0.0 {
            self.glass = (self.glass - power * 0.45).max(0.0);
            report.glass_broke = self.glass <= 0.05;
        }
        let dir = if dx >= 0.0 { 1.0 } else { -1.0 };
        self.vx += dir * power * 330.0 * self.scale;
        if power > 0.9 {
            self.vy = -power * 300.0 * self.scale;
            self.y_off = self.y_off.max(2.0 * self.scale);
            self.ang_vel += dir * power * 1.1;
            report.launched = true;
        }
        self.susp_vy += power * 220.0 * self.scale;
        report
    }

    /// Soco/chute no carro: amassa o ponto, balança a suspensão e
    /// empurra um pouco (massa grande, anda pouco).
    pub fn apply_impact(&mut self, pos: Vec2, power: f32, dir: f32) -> VehicleDamageReport {
        let mut report = VehicleDamageReport::default();
        if !self.active {
            return report;
        }
        let c = self.center();
        if (pos.x - c.x).abs() > self.length() * 0.62 || (pos.y - c.y).abs() > 110.0 * self.scale {
            return report;
        }
        report.damage = (power * 0.10).min(self.integrity);
        self.integrity = (self.integrity - report.damage).max(0.0);
        self.dent = (self.dent + power * 0.16).min(1.0);
        if power > 0.7 {
            self.glass = (self.glass - 0.3).max(0.0);
            report.glass_broke = self.glass <= 0.05;
        }
        self.vx += dir * power * 55.0 * self.scale;
        self.susp_vy += power * 190.0 * self.scale;
        self.pitch_v += dir * power * 0.35;
        report
    }

    /// Fumaça do motor danificado (taxa para o render emitir).
    pub fn smoke_rate(&self) -> f32 {
        if !self.active || self.integrity > 0.55 {
            0.0
        } else {
            (0.55 - self.integrity) * 46.0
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

/// Desenha o carro por cima dos ocupantes (porta cobre as pernas,
/// vidro translúcido mostra cabeça/tronco) e das marcas de pneu.
/// `offset` é o deslocamento do mundo (câmera/tremer).
pub fn draw_vehicle(pixmap: &mut Pixmap, car: &Vehicle, offset: Vec2, time: f32) {
    if !car.active {
        return;
    }
    let s = car.scale;
    let f = car.facing;
    // Marcas de pneu no asfalto (atrás do carro).
    for &(mx, strength) in &car.skid_marks {
        let a = (strength * 200.0) as u8;
        poly(
            pixmap,
            &[
                (mx - 7.0 * s + offset.x, car.ground_y - 3.0 * s + offset.y),
                (mx + 7.0 * s + offset.x, car.ground_y - 3.0 * s + offset.y),
                (mx + 7.0 * s + offset.x, car.ground_y + 3.0 * s + offset.y),
                (mx - 7.0 * s + offset.x, car.ground_y + 3.0 * s + offset.y),
            ],
            Color::rgba(18, 18, 24, a),
        );
    }
    // Sombra no chão (encolhe quando lançado).
    let shadow_a = (120.0 * (1.0 - (car.y_off / (260.0 * s)).clamp(0.0, 0.75))) as u8;
    let cx = car.x + offset.x;
    let gy = car.ground_y + offset.y;
    for i in 0..3 {
        let t = i as f32 / 3.0;
        poly(
            pixmap,
            &[
                (cx - (168.0 - t * 26.0) * s, gy - 2.0 * s),
                (cx + (168.0 - t * 26.0) * s, gy - 2.0 * s),
                (cx + (150.0 - t * 26.0) * s, gy + 9.0 * s),
                (cx - (150.0 - t * 26.0) * s, gy + 9.0 * s),
            ],
            Color::rgba(8, 10, 18, shadow_a / 3),
        );
    }
    // Transformação local -> tela (frente para +f, origem no centro
    // do carro ao nível do chão, com suspensão/arfagem/rotação).
    let base_y = car.ground_y - car.y_off + car.susp_y;
    let total_angle = car.angle + car.pitch * f;
    let (sin_a, cos_a) = total_angle.sin_cos();
    let pt = |lx: f32, ly: f32| -> (f32, f32) {
        let x = lx * f * s;
        // Carroceria um pouco mais alta que o desenho-base para a
        // cabeça de quem senta ficar dentro da janela.
        let y = ly * 1.15 * s;
        (
            car.x + x * cos_a - y * sin_a + offset.x,
            base_y + x * sin_a + y * cos_a + offset.y,
        )
    };
    let vpt = |lx: f32, ly: f32| -> Vec2 {
        let (x, y) = pt(lx, ly);
        Vec2::new(x, y)
    };
    // Cone do farol (atrás da carroceria, tinge a rua).
    if car.headlights && car.integrity > 0.05 {
        let flicker = if car.integrity < 0.35 && (time * 13.0).sin() > 0.55 {
            0.25
        } else {
            1.0
        };
        poly(
            pixmap,
            &[
                pt(158.0, -58.0),
                pt(330.0, -34.0),
                pt(330.0, 2.0),
                pt(158.0, -44.0),
            ],
            Color::rgba(255, 232, 150, (52.0 * flicker) as u8),
        );
        poly(
            pixmap,
            &[
                pt(158.0, -56.0),
                pt(255.0, -40.0),
                pt(255.0, -6.0),
                pt(158.0, -46.0),
            ],
            Color::rgba(255, 240, 180, (46.0 * flicker) as u8),
        );
    }
    // Fundo escuro sob a carroceria: esconde as pernas de quem
    // está sentado dentro (desenhado por cima dos ocupantes).
    poly(
        pixmap,
        &[
            pt(-152.0, -30.0),
            pt(152.0, -30.0),
            pt(140.0, 36.0),
            pt(-140.0, 36.0),
        ],
        Color::rgba(16, 14, 22, 235),
    );
    // Carroceria: cel-shading em faixas (topo claro, meio, saia escura).
    let body = Color::rgb(196, 42, 52);
    let body_light = Color::rgb(232, 84, 88);
    let body_dark = Color::rgb(128, 24, 36);
    let outline = Color::rgb(52, 14, 22);
    // Silhueta inferior (capô, porta, porta-malas).
    poly(
        pixmap,
        &[
            pt(-168.0, -34.0),
            pt(-170.0, -62.0),
            pt(-158.0, -76.0),
            pt(-96.0, -82.0),
            pt(96.0, -82.0),
            pt(150.0, -74.0),
            pt(168.0, -60.0),
            pt(170.0, -36.0),
            pt(150.0, -26.0),
            pt(-150.0, -26.0),
        ],
        body,
    );
    // Faixa de luz no ombro e saia escura.
    poly(
        pixmap,
        &[
            pt(-158.0, -76.0),
            pt(-96.0, -82.0),
            pt(96.0, -82.0),
            pt(150.0, -74.0),
            pt(150.0, -66.0),
            pt(-158.0, -68.0),
        ],
        body_light,
    );
    poly(
        pixmap,
        &[
            pt(-168.0, -40.0),
            pt(168.0, -40.0),
            pt(150.0, -26.0),
            pt(-150.0, -26.0),
        ],
        body_dark,
    );
    // Reflexo especular correndo pela lateral.
    poly(
        pixmap,
        &[
            pt(-120.0, -64.0),
            pt(60.0, -64.0),
            pt(30.0, -56.0),
            pt(-140.0, -56.0),
        ],
        Color::rgba(255, 210, 205, 70),
    );
    // Cabine: interior translúcido (ocupantes aparecem dentro),
    // teto e colunas como moldura — nunca um bloco opaco por cima
    // de quem está sentado.
    poly(
        pixmap,
        &[
            pt(-104.0, -80.0),
            pt(-78.0, -128.0),
            pt(-58.0, -140.0),
            pt(52.0, -140.0),
            pt(82.0, -126.0),
            pt(112.0, -80.0),
        ],
        Color::rgba(24, 30, 48, 88),
    );
    line(
        pixmap,
        vpt(82.0, -126.0),
        vpt(112.0, -80.0),
        10.0 * s,
        body_dark,
    );
    line(
        pixmap,
        vpt(-78.0, -128.0),
        vpt(-104.0, -80.0),
        12.0 * s,
        body_dark,
    );
    line(
        pixmap,
        vpt(-58.0, -140.0),
        vpt(52.0, -140.0),
        9.0 * s,
        body_dark,
    );
    poly(
        pixmap,
        &[
            pt(-78.0, -128.0),
            pt(-58.0, -140.0),
            pt(52.0, -140.0),
            pt(66.0, -130.0),
            pt(-64.0, -130.0),
        ],
        body_light,
    );
    // Vidros translúcidos (ocupantes aparecem) com reflexo diagonal.
    let glass_a = if car.glass <= 0.05 { 26 } else { 96 };
    let glass = Color::rgba(150, 205, 240, glass_a);
    // Para-brisa + janela do motorista.
    poly(
        pixmap,
        &[
            pt(8.0, -84.0),
            pt(10.0, -130.0),
            pt(50.0, -130.0),
            pt(78.0, -84.0),
        ],
        glass,
    );
    // Janela do passageiro.
    poly(
        pixmap,
        &[
            pt(-88.0, -84.0),
            pt(-66.0, -128.0),
            pt(-6.0, -128.0),
            pt(-4.0, -84.0),
        ],
        glass,
    );
    if car.glass > 0.05 {
        poly(
            pixmap,
            &[
                pt(20.0, -128.0),
                pt(38.0, -128.0),
                pt(58.0, -86.0),
                pt(44.0, -86.0),
            ],
            Color::rgba(235, 250, 255, 90),
        );
        poly(
            pixmap,
            &[
                pt(-52.0, -126.0),
                pt(-38.0, -126.0),
                pt(-22.0, -86.0),
                pt(-34.0, -86.0),
            ],
            Color::rgba(235, 250, 255, 70),
        );
    }
    // Rachaduras do vidro conforme o dano.
    if car.glass < 0.85 {
        let crack = Color::rgba(240, 248, 255, 190);
        let c0 = vpt(42.0, -108.0);
        for (dx, dy) in [
            (26.0, -14.0),
            (30.0, 8.0),
            (8.0, 22.0),
            (-20.0, 16.0),
            (-24.0, -10.0),
            (2.0, -22.0),
        ] {
            let reach = (0.85 - car.glass) * 1.6;
            line(
                pixmap,
                c0,
                vpt(42.0 + dx * reach, -108.0 + dy * reach),
                1.6 * s,
                crack,
            );
        }
        circle(pixmap, c0, 3.0 * s, crack);
    }
    // Coluna B e molduras.
    line(
        pixmap,
        vpt(2.0, -132.0),
        vpt(2.0, -82.0),
        7.0 * s,
        body_dark,
    );
    line(
        pixmap,
        vpt(-104.0, -80.0),
        vpt(112.0, -80.0),
        4.0 * s,
        outline,
    );
    // Porta (abre girando para fora quando alguém entra/sai).
    let door_swing = car.door_open * 34.0;
    poly(
        pixmap,
        &[
            pt(6.0, -80.0),
            pt(92.0 + door_swing, -80.0 - door_swing * 0.35),
            pt(92.0 + door_swing, -34.0 - door_swing * 0.35),
            pt(6.0, -34.0),
        ],
        Color::rgba(210, 54, 64, 255),
    );
    line(pixmap, vpt(6.0, -80.0), vpt(6.0, -34.0), 3.0 * s, outline);
    line(
        pixmap,
        vpt(92.0 + door_swing, -80.0 - door_swing * 0.35),
        vpt(92.0 + door_swing, -34.0 - door_swing * 0.35),
        3.0 * s,
        outline,
    );
    // Maçaneta e retrovisor.
    line(
        pixmap,
        vpt(74.0 + door_swing, -72.0 - door_swing * 0.35),
        vpt(88.0 + door_swing, -72.0 - door_swing * 0.35),
        4.5 * s,
        Color::rgb(40, 40, 52),
    );
    poly(
        pixmap,
        &[
            pt(96.0, -96.0),
            pt(112.0, -100.0),
            pt(112.0, -86.0),
            pt(96.0, -84.0),
        ],
        body_dark,
    );
    // Volante visível pelo vidro quando há motorista.
    if car.driver.is_some() {
        let wheel_c = vpt(72.0, -92.0);
        ring(pixmap, wheel_c, 15.0 * s, 4.5 * s, Color::rgb(30, 30, 40));
        line(
            pixmap,
            wheel_c,
            vpt(84.0, -82.0),
            4.0 * s,
            Color::rgb(30, 30, 40),
        );
    }
    // Amassado: sombra funda + vincos conforme `dent`.
    if car.dent > 0.04 {
        let d = car.dent;
        poly(
            pixmap,
            &[
                pt(120.0, -74.0),
                pt(168.0, -62.0),
                pt(166.0, -38.0),
                pt(128.0, -34.0),
                pt(112.0, -54.0),
            ],
            Color::rgba(70, 16, 24, (150.0 * d) as u8),
        );
        for i in 0..3 {
            let yy = -66.0 + i as f32 * 11.0;
            line(
                pixmap,
                vpt(118.0, yy),
                vpt(118.0 + 44.0 * d, yy + 5.0),
                2.4 * s,
                Color::rgba(40, 10, 16, (170.0 * d) as u8),
            );
        }
        // Capô levantado se o estrago for grande.
        if d > 0.55 {
            poly(
                pixmap,
                &[
                    pt(96.0, -82.0),
                    pt(150.0, -96.0),
                    pt(158.0, -80.0),
                    pt(104.0, -72.0),
                ],
                body_dark,
            );
        }
    }
    // Farol, lanterna (freio acende forte), para-choques, placa.
    let head_c = if car.headlights && car.integrity > 0.05 {
        Color::rgb(255, 240, 170)
    } else {
        Color::rgb(150, 155, 160)
    };
    poly(
        pixmap,
        &[
            pt(152.0, -62.0),
            pt(168.0, -58.0),
            pt(168.0, -46.0),
            pt(152.0, -48.0),
        ],
        head_c,
    );
    let tail_c = if car.braking {
        Color::rgb(255, 60, 60)
    } else {
        Color::rgb(170, 30, 40)
    };
    poly(
        pixmap,
        &[
            pt(-170.0, -62.0),
            pt(-154.0, -64.0),
            pt(-154.0, -50.0),
            pt(-170.0, -50.0),
        ],
        tail_c,
    );
    if car.braking {
        circle(
            pixmap,
            vpt(-166.0, -56.0),
            16.0 * s,
            Color::rgba(255, 70, 70, 70),
        );
    }
    poly(
        pixmap,
        &[
            pt(158.0, -38.0),
            pt(174.0, -36.0),
            pt(174.0, -26.0),
            pt(156.0, -26.0),
        ],
        Color::rgb(42, 44, 56),
    );
    poly(
        pixmap,
        &[
            pt(-174.0, -38.0),
            pt(-158.0, -38.0),
            pt(-156.0, -26.0),
            pt(-174.0, -26.0),
        ],
        Color::rgb(42, 44, 56),
    );
    poly(
        pixmap,
        &[
            pt(160.0, -34.0),
            pt(172.0, -34.0),
            pt(172.0, -28.0),
            pt(160.0, -28.0),
        ],
        Color::rgb(235, 238, 245),
    );
    // Rodas com arco, pneu, aro e raios girando pela distância.
    for wx in [-105.0, 105.0] {
        let wc = vpt(wx, -27.0);
        // Arco da caixa de roda.
        circle(pixmap, wc, 34.0 * s, Color::rgb(24, 18, 26));
        circle(pixmap, wc, 27.0 * s, Color::rgb(28, 28, 34));
        circle(pixmap, wc, 19.0 * s, Color::rgb(52, 54, 64));
        circle(pixmap, wc, 15.5 * s, Color::rgb(196, 202, 214));
        for i in 0..5 {
            let a = car.wheel_angle + i as f32 * std::f32::consts::TAU / 5.0;
            let tip = Vec2::new(wc.x + a.cos() * 14.0 * s, wc.y + a.sin() * 14.0 * s);
            line(pixmap, wc, tip, 4.2 * s, Color::rgb(90, 96, 110));
        }
        circle(pixmap, wc, 4.5 * s, Color::rgb(60, 64, 76));
        // Brilho do pneu em movimento.
        if car.speed() > 240.0 * s {
            ring(
                pixmap,
                wc,
                23.0 * s,
                3.0 * s,
                Color::rgba(200, 205, 220, 60),
            );
        }
    }
    // Contorno inferior e linha do capô.
    line(
        pixmap,
        vpt(-150.0, -26.0),
        vpt(150.0, -26.0),
        3.5 * s,
        outline,
    );
    line(
        pixmap,
        vpt(96.0, -82.0),
        vpt(150.0, -74.0),
        2.6 * s,
        outline,
    );
    // Buzina: anéis sonoros saindo da frente.
    if car.honk_t > 0.0 {
        let t = 0.6 - car.honk_t;
        for i in 0..3 {
            let r = (18.0 + t * 130.0 + i as f32 * 22.0) * s;
            let a = (170.0 * (1.0 - t / 0.6) * (1.0 - i as f32 * 0.25)) as u8;
            ring(
                pixmap,
                vpt(178.0, -58.0),
                r,
                3.5 * s,
                Color::rgba(255, 214, 110, a),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car() -> Vehicle {
        let mut c = Vehicle::new(1280.0, 620.0, 1.0);
        c.spawn(400.0);
        c
    }

    fn run(c: &mut Vehicle, seconds: f32) {
        let steps = (seconds * 60.0) as usize;
        for _ in 0..steps {
            c.step(1.0 / 60.0);
        }
    }

    #[test]
    fn acelera_freia_e_para_sem_andar_para_tras() {
        let mut c = car();
        c.throttle = 1.0;
        run(&mut c, 2.0);
        assert!(c.vx > 380.0, "deveria estar rápido: {}", c.vx);
        assert!(c.x > 700.0, "deveria ter andado: {}", c.x);
        c.throttle = 0.0;
        c.braking = true;
        run(&mut c, 2.0);
        assert_eq!(c.vx, 0.0, "freio para sem inverter");
        let x_stop = c.x;
        run(&mut c, 1.0);
        assert!((c.x - x_stop).abs() < 0.01, "parado fica parado");
    }

    #[test]
    fn re_vira_a_frente_e_roda_gira_pela_distancia() {
        let mut c = car();
        c.x = 800.0;
        c.throttle = -0.7;
        run(&mut c, 1.5);
        assert!(c.vx < -120.0);
        assert_eq!(c.facing, -1.0);
        assert!(
            c.wheel_angle < -3.0,
            "roda girou para trás: {}",
            c.wheel_angle
        );
    }

    #[test]
    fn suspensao_e_arfagem_reagem_a_aceleracao_e_freio() {
        let mut c = car();
        c.throttle = 1.0;
        run(&mut c, 0.5);
        assert!(c.pitch < -0.005, "acelerando o nariz sobe: {}", c.pitch);
        c.throttle = 0.0;
        c.braking = true;
        run(&mut c, 0.4);
        assert!(c.pitch > 0.005, "freando mergulha: {}", c.pitch);
        // Suspensão oscila e assenta (não explode).
        c.braking = false;
        c.susp_vy = 320.0;
        run(&mut c, 2.0);
        assert!(c.susp_y.abs() < 3.0, "suspensão assentou: {}", c.susp_y);
    }

    #[test]
    fn derrapagem_deixa_marcas_de_pneu() {
        let mut c = car();
        c.throttle = 1.0;
        run(&mut c, 1.6);
        assert!(c.skid_marks.len() > 4 || c.speed() > 300.0);
        c.throttle = 0.0;
        c.braking = true;
        run(&mut c, 0.5);
        assert!(c.skidding() || c.speed() < 170.0);
        assert!(
            c.skid_marks.len() > 10,
            "marcas no asfalto: {}",
            c.skid_marks.len()
        );
    }

    #[test]
    fn explosao_lanca_amassa_racha_vidro_e_pousa() {
        let mut c = car();
        let report = c.apply_blast(Vec2::new(c.x - 60.0, 560.0), 320.0, 2.4);
        assert!(report.any() && report.launched);
        assert!(c.integrity < 0.85 && c.dent > 0.2 && c.glass < 0.8);
        run(&mut c, 3.0);
        assert_eq!(c.y_off, 0.0, "pousou de volta no chão");
        assert!(c.smoke_rate() >= 0.0);
    }

    #[test]
    fn soco_amassa_mas_carro_pesado_anda_pouco() {
        let mut c = car();
        let x0 = c.x;
        let report = c.apply_impact(Vec2::new(c.x + 150.0, 560.0), 0.9, 1.0);
        assert!(report.any());
        run(&mut c, 0.6);
        assert!(
            (c.x - x0).abs() < 45.0,
            "massa grande anda pouco: {}",
            c.x - x0
        );
        assert!(c.dent > 0.05);
        // Longe demais não acerta.
        let far = c.apply_impact(Vec2::new(30.0, 200.0), 0.9, 1.0);
        assert!(!far.any());
    }

    #[test]
    fn deterministico_e_borda_amassa() {
        let mut a = car();
        let mut b = car();
        for c in [&mut a, &mut b] {
            c.throttle = 1.0;
            run(c, 3.0);
        }
        assert_eq!(a.x, b.x);
        assert_eq!(a.wheel_angle, b.wheel_angle);
        assert!(a.x <= 1280.0 - a.length() * 0.5 + 0.01, "não sai do quadro");
        assert!(a.dent > 0.0, "bateu na borda e amassou: {}", a.dent);
    }
}
