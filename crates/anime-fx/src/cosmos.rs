//! Escala cósmica (E1/E2/E4 do mapa do Jhonatan): transição de
//! altitude rua → nuvens → estratosfera → espaço sem corte, com o
//! céu escurecendo, o ar rareando e a gravidade diminuindo; Lua
//! DESTRUTÍVEL com integridade, crateras, rachaduras e fragmentos
//! com órbita/rotação próprias; asteroides de chuva de meteoros com
//! trajetória física. Determinístico: seek para trás reconstrói.
//! E3: Sol DESTRUTÍVEL com coroa/labaredas, integridade própria
//! (mais duro que a Lua), fragmentos de plasma com vida/temperatura
//! e SUPERNOVA: flash, onda de choque que empurra escombros/
//! asteroides ao passar e escurecimento permanente do mundo
//! (a luz da cena cai e não volta — voltar à Terra é noite).
//! Rodada 11: REACENDER o Sol — o plasma é puxado de volta, a
//! integridade sobe com o tempo e a luz retorna como amanhecer
//! (o conserto do céu prometido no episódio da rodada 10).
//! E5 (rodada 12): a Lua pode se APROXIMAR até virar superfície
//! de pouso (`moon_approach` 0..=1: centro desce para baixo do
//! quadro e o raio cresce, a superfície vira um arco onde o
//! foguete pousa e os atores pisam), e recuar ao decolar.

use anime_core::Vec2;

/// Pedaço da Lua arrancado: corpo rígido simples com massa,
/// velocidade, rotação e atração fraca pelo centro lunar (órbita
/// de escombros em vez de sumir em linha reta).
#[derive(Debug, Clone)]
pub struct MoonFragment {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub angular_vel: f32,
    pub radius: f32,
    pub mass: f32,
    pub seed: u32,
}

/// Asteroide da chuva de meteoros: entra com velocidade própria,
/// gira, e a gravidade local (quase zero no espaço) curva pouco.
#[derive(Debug, Clone)]
pub struct Asteroid {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub angular_vel: f32,
    pub radius: f32,
    pub seed: u32,
}

/// Pedaço de plasma arrancado do Sol: voa para fora, gira, esfria
/// e dissipa (life). Massa própria para a onda de choque empurrar.
#[derive(Debug, Clone)]
pub struct SolarFragment {
    pub pos: Vec2,
    pub vel: Vec2,
    pub angle: f32,
    pub angular_vel: f32,
    pub radius: f32,
    pub mass: f32,
    pub seed: u32,
    pub life: f32,
    pub max_life: f32,
}

impl SolarFragment {
    /// 1 = plasma branco-quente recém-arrancado, 0 = frio/dissipado.
    pub fn heat(&self) -> f32 {
        (self.life / self.max_life.max(0.001)).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct CosmosReport {
    /// Dano de integridade aplicado à Lua neste golpe (0..=1).
    pub moon_damage: f32,
    pub fragments_spawned: usize,
    /// A Lua rachou de vez (integridade cruzou zero neste golpe).
    pub moon_broken: bool,
    pub asteroids_spawned: usize,
    /// Dano de integridade aplicado ao Sol neste golpe (0..=1).
    pub sun_damage: f32,
    pub sun_fragments_spawned: usize,
    /// O Sol explodiu em supernova neste golpe.
    pub supernova: bool,
    /// A reacensão do Sol começou neste evento.
    pub sun_reignition_started: bool,
}

impl CosmosReport {
    pub fn any(&self) -> bool {
        self.moon_damage > 0.0
            || self.asteroids_spawned > 0
            || self.sun_damage > 0.0
            || self.sun_reignition_started
    }
}

/// O mundo cósmico: altitude normalizada e Lua física.
/// `altitude` 0 = rua, ~0.35 = acima das nuvens, ~0.7 =
/// estratosfera, 1 = espaço. Coordenadas do roteiro.
#[derive(Debug, Clone)]
pub struct CosmosWorld {
    pub altitude: f32,
    pub target_altitude: f32,
    /// Velocidade da transição (altitude/s); lançamento rápido,
    /// retorno mais lento para o pouso não ser um teleporte.
    pub climb_rate: f32,
    pub moon_integrity: f32,
    pub sun_integrity: f32,
    pub sun_fragments: Vec<SolarFragment>,
    /// Idade da supernova (s desde a explosão); None = Sol vivo.
    pub supernova_age: Option<f32>,
    /// Raio atual da frente da onda de choque da supernova.
    pub shockwave_radius: f32,
    /// Taxa de reacensão do Sol (integridade/s); 0 = desligada.
    /// Ligada por `reignite_sun`, desliga ao completar ou ao
    /// tomar outro golpe.
    pub reignition_rate: f32,
    /// Aproximação da Lua para pouso: 0 = Lua no céu, 1 =
    /// superfície lunar ocupando a parte de baixo do quadro.
    pub moon_approach: f32,
    pub moon_approach_target: f32,
    pub fragments: Vec<MoonFragment>,
    pub asteroids: Vec<Asteroid>,
    pub width: f32,
    pub height: f32,
    pub time: f32,
    spawn_counter: u32,
}

impl CosmosWorld {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            altitude: 0.0,
            target_altitude: 0.0,
            climb_rate: 0.16,
            moon_integrity: 1.0,
            sun_integrity: 1.0,
            sun_fragments: Vec::new(),
            supernova_age: None,
            shockwave_radius: 0.0,
            reignition_rate: 0.0,
            moon_approach: 0.0,
            moon_approach_target: 0.0,
            fragments: Vec::new(),
            asteroids: Vec::new(),
            width: width.max(320.0),
            height: height.max(240.0),
            time: 0.0,
            spawn_counter: 0,
        }
    }

    /// Gravidade efetiva na altitude atual: 1 na rua, ~0.16 na Lua
    /// (altitude ~0.85) e quase zero no espaço aberto. Curva suave
    /// (sem degrau que o olho perceba como corte).
    pub fn gravity_factor(&self) -> f32 {
        let a = self.altitude.clamp(0.0, 1.0);
        (1.0 - a).powf(1.6) * 0.96 + 0.04
    }

    /// Densidade do ar: vento/chuva/capa perdem força com a altura.
    pub fn air_density(&self) -> f32 {
        let a = self.altitude.clamp(0.0, 1.0);
        (1.0 - a * 1.15).clamp(0.0, 1.0).powf(1.4)
    }

    /// Quanto o céu já escureceu (0 = dia da cena, 1 = espaço).
    /// Sem Sol, escurece em qualquer altitude: voltar à Terra
    /// depois da supernova é voltar para a noite permanente.
    pub fn darkness(&self) -> f32 {
        let alt = ((self.altitude - 0.18) / 0.62).clamp(0.0, 1.0);
        let sunless = (1.0 - self.light_factor().min(1.0)) * 0.72;
        alt.max(sunless).clamp(0.0, 1.0)
    }

    /// Luz da cena vinda do Sol: 1 inteiro, cai com o dano, flash
    /// >1 no instante da supernova e ~0,10 depois (só estrelas).
    pub fn light_factor(&self) -> f32 {
        let base = 0.10 + 0.90 * self.sun_integrity.clamp(0.0, 1.0).powf(0.8);
        match self.supernova_age {
            Some(age) => base + 1.7 * (-age.max(0.0) * 2.0).exp(),
            None => base,
        }
    }

    /// Centro do Sol na tela: lado oposto ao da Lua, cresce com a
    /// aproximação (altitude) sem corte de câmera.
    pub fn sun_pos(&self) -> Vec2 {
        // Nasce onde o sol do céu da rua está (0,72w/0,28h) e
        // migra para o lado oposto ao subir: a troca céu→cosmos
        // não tem salto nem dois sóis no quadro.
        let a = self.altitude.clamp(0.0, 1.0);
        let t = (a / 0.55).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        Vec2::new(
            self.width * (0.72 - 0.47 * t),
            self.height * (0.28 + 0.03 * t),
        )
    }

    pub fn sun_radius(&self) -> f32 {
        58.0 + 106.0 * self.altitude.clamp(0.0, 1.0).powf(1.15)
    }

    /// Intensidade das labaredas da coroa (0..~1,6): pulsa com o
    /// tempo e fica violenta conforme o Sol racha.
    pub fn flare_intensity(&self) -> f32 {
        if self.sun_integrity <= 0.0 {
            return 0.0;
        }
        let pulse = 0.55 + 0.45 * (self.time * 2.3).sin().abs();
        pulse * (0.7 + (1.0 - self.sun_integrity) * 1.1)
    }

    pub fn in_space(&self) -> bool {
        self.altitude > 0.72
    }

    /// Centro da Lua na tela: cresce e desce para o quadro conforme
    /// a altitude sobe (aproximação sem corte de câmera).
    pub fn moon_pos(&self) -> Vec2 {
        // Idem: nasce na lua crescente do céu (0,16w/0,18h).
        let a = self.altitude.clamp(0.0, 1.0);
        let t = (a / 0.55).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let sky = Vec2::new(
            self.width * (0.16 + 0.60 * t),
            self.height * (0.18 + 0.10 * t),
        );
        // Aproximação para pouso: o centro desce para baixo do
        // quadro e a superfície vira o chão lunar (sem corte).
        let ap = self.moon_approach.clamp(0.0, 1.0);
        if ap <= 0.0 {
            return sky;
        }
        let ap = ap * ap * (3.0 - 2.0 * ap);
        let surface_center = Vec2::new(self.width * 0.5, self.height * 0.78 + self.width * 0.27);
        sky.lerp(surface_center, ap)
    }

    pub fn moon_radius(&self) -> f32 {
        let sky = 34.0 + 118.0 * self.altitude.clamp(0.0, 1.0).powf(1.2);
        let ap = self.moon_approach.clamp(0.0, 1.0);
        if ap <= 0.0 {
            return sky;
        }
        let ap = ap * ap * (3.0 - 2.0 * ap);
        sky + (self.width * 0.27 - sky) * ap
    }

    /// Altura da superfície lunar em `x` (topo do arco da Lua
    /// aproximada): onde o foguete pousa e os atores pisam.
    pub fn moon_surface_y(&self, x: f32) -> f32 {
        let mp = self.moon_pos();
        let mr = self.moon_radius();
        let dx = (x - mp.x).clamp(-mr, mr);
        mp.y - (mr * mr - dx * dx).max(0.0).sqrt()
    }

    /// Lança para o espaço: alvo 1, subida em ~6s na força padrão.
    pub fn launch(&mut self, force: f32) {
        self.target_altitude = 1.0;
        self.climb_rate = (0.10 + force.max(0.1) * 0.035).clamp(0.06, 0.45);
    }

    pub fn return_to_earth(&mut self, force: f32) {
        self.target_altitude = 0.0;
        self.climb_rate = (0.07 + force.max(0.1) * 0.02).clamp(0.05, 0.30);
    }

    /// Golpe na Lua: integridade cai com a força; cada faixa de dano
    /// arranca fragmentos com impulso tangencial (órbita), e zerar
    /// a integridade racha a Lua de vez numa nuvem de escombros.
    /// `force` ~1 racha, ~2.5 quebra uma Lua inteira.
    pub fn strike_moon(&mut self, force: f32) -> CosmosReport {
        let mut report = CosmosReport::default();
        if !force.is_finite() || force <= 0.0 || self.moon_integrity <= 0.0 {
            return report;
        }
        let dmg = (force * 0.42).min(self.moon_integrity);
        self.moon_integrity = (self.moon_integrity - dmg).max(0.0);
        report.moon_damage = dmg;
        report.moon_broken = self.moon_integrity <= 0.0;
        let count = ((dmg * 26.0).round() as usize).clamp(3, 30);
        let center = self.moon_pos();
        let radius = self.moon_radius();
        for _ in 0..count {
            self.spawn_counter += 1;
            let s = self.spawn_counter;
            // Pseudo-aleatório determinístico pelo contador.
            let h1 = ((s.wrapping_mul(2654435761)) >> 8) as f32 / 16_777_216.0;
            let h2 = ((s.wrapping_mul(2246822519)) >> 8) as f32 / 16_777_216.0;
            let ang = h1 * std::f32::consts::TAU;
            let dist = radius * (0.55 + 0.45 * h2);
            let pos = center + Vec2::new(ang.cos() * dist, ang.sin() * dist);
            // Impulso radial + tangencial: o pedaço sai girando em
            // volta em vez de fugir em linha reta.
            let radial = Vec2::new(ang.cos(), ang.sin());
            let tangent = Vec2::new(-ang.sin(), ang.cos());
            let speed = 26.0 + force * 30.0 * (0.4 + h2);
            let vel = radial * (speed * 0.55) + tangent * speed;
            let frag_radius = 5.0 + h1 * 16.0 * (0.4 + dmg);
            self.fragments.push(MoonFragment {
                pos,
                vel,
                angle: ang,
                angular_vel: (h2 - 0.5) * 2.4,
                radius: frag_radius,
                mass: frag_radius * frag_radius * 0.02,
                seed: s,
            });
            report.fragments_spawned += 1;
        }
        // Teto de escombros: os mais velhos somem primeiro.
        if self.fragments.len() > 160 {
            let excess = self.fragments.len() - 160;
            self.fragments.drain(..excess);
        }
        report
    }

    /// Golpe no Sol: mais duro que a Lua (0,30 de dano por força
    /// contra 0,42) — força ~3,4 explode um Sol inteiro. Cada golpe
    /// arranca plasma; zerar a integridade é SUPERNOVA: flash,
    /// onda de choque expandindo e luz da cena desabando.
    pub fn strike_sun(&mut self, force: f32) -> CosmosReport {
        let mut report = CosmosReport::default();
        if !force.is_finite() || force <= 0.0 || self.sun_integrity <= 0.0 {
            return report;
        }
        // Golpe novo interrompe qualquer reacensão em curso.
        self.reignition_rate = 0.0;
        let dmg = (force * 0.30).min(self.sun_integrity);
        self.sun_integrity = (self.sun_integrity - dmg).max(0.0);
        report.sun_damage = dmg;
        report.supernova = self.sun_integrity <= 0.0;
        let base_count = ((dmg * 34.0).round() as usize).clamp(4, 36);
        let count = if report.supernova {
            base_count + 22
        } else {
            base_count
        };
        let center = self.sun_pos();
        let radius = self.sun_radius();
        for _ in 0..count {
            self.spawn_counter += 1;
            let s = self.spawn_counter;
            let h1 = ((s.wrapping_mul(2246822519)) >> 8) as f32 / 16_777_216.0;
            let h2 = ((s.wrapping_mul(2654435761)) >> 8) as f32 / 16_777_216.0;
            let ang = h1 * std::f32::consts::TAU;
            let dist = radius * (0.35 + 0.6 * h2);
            let pos = center + Vec2::new(ang.cos() * dist, ang.sin() * dist);
            let radial = Vec2::new(ang.cos(), ang.sin());
            let tangent = Vec2::new(-ang.sin(), ang.cos());
            // Plasma sai para fora (supernova: muito mais rápido).
            let speed =
                (55.0 + force * 52.0) * (0.45 + h2) * if report.supernova { 2.1 } else { 1.0 };
            let vel = radial * speed + tangent * (speed * 0.22);
            let frag_radius = 6.0 + h1 * 20.0 * (0.4 + dmg);
            let life = 2.4 + h2 * 2.8;
            self.sun_fragments.push(SolarFragment {
                pos,
                vel,
                angle: ang,
                angular_vel: (h2 - 0.5) * 3.2,
                radius: frag_radius,
                mass: frag_radius * frag_radius * 0.015,
                seed: s,
                life,
                max_life: life,
            });
            report.sun_fragments_spawned += 1;
        }
        if self.sun_fragments.len() > 180 {
            let excess = self.sun_fragments.len() - 180;
            self.sun_fragments.drain(..excess);
        }
        if report.supernova {
            self.supernova_age = Some(0.0);
            self.shockwave_radius = radius * 0.55;
        }
        report
    }

    /// Reacende o Sol (conserto do céu): a integridade sobe com
    /// o tempo na taxa dada pela força (força 2 ≈ 0,16/s, ~6s do
    /// zero ao inteiro), o plasma solto é puxado de volta para o
    /// núcleo e a luz da cena retorna como amanhecer. Sol já
    /// inteiro ou força inválida = nada acontece (sem evento
    /// fantasma). Funciona também em Sol só ferido (cura).
    pub fn reignite_sun(&mut self, force: f32) -> CosmosReport {
        let mut report = CosmosReport::default();
        if !force.is_finite() || force <= 0.0 || self.sun_integrity >= 1.0 {
            return report;
        }
        self.reignition_rate = (0.04 + force * 0.06).clamp(0.03, 0.45);
        report.sun_reignition_started = true;
        report
    }

    /// Chuva de meteoros: asteroides cruzando o quadro com
    /// velocidade e rotação próprias (determinístico).
    pub fn meteor_shower(&mut self, force: f32) -> CosmosReport {
        let mut report = CosmosReport::default();
        if !force.is_finite() || force <= 0.0 {
            return report;
        }
        let count = ((force * 5.0).round() as usize).clamp(2, 24);
        for _ in 0..count {
            self.spawn_counter += 1;
            let s = self.spawn_counter;
            let h1 = ((s.wrapping_mul(3266489917)) >> 8) as f32 / 16_777_216.0;
            let h2 = ((s.wrapping_mul(668265263)) >> 8) as f32 / 16_777_216.0;
            self.asteroids.push(Asteroid {
                pos: Vec2::new(
                    self.width * (0.55 + 0.75 * h1),
                    -40.0 - h2 * self.height * 0.45,
                ),
                vel: Vec2::new(-(240.0 + 260.0 * h2), 300.0 + 280.0 * h1),
                angle: h1 * std::f32::consts::TAU,
                angular_vel: (h2 - 0.5) * 3.0,
                radius: 6.0 + h2 * 15.0,
                seed: s,
            });
            report.asteroids_spawned += 1;
        }
        report
    }

    /// Avança altitude (suave, sem passar do alvo), fragmentos em
    /// órbita fraca ao redor da Lua e asteroides em trajetória.
    /// Subpassos limitados: dt grande não explode a órbita.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.time += dt;
        // Lua aproxima/recua suave para o pouso do foguete.
        let ap_diff = self.moon_approach_target - self.moon_approach;
        if ap_diff.abs() > 1e-5 {
            let step = (ap_diff * dt * 0.85).clamp(-0.30 * dt, 0.30 * dt);
            let step = if step.abs() < 0.002 * dt {
                ap_diff.signum() * (0.002 * dt).min(ap_diff.abs())
            } else {
                step
            };
            self.moon_approach = (self.moon_approach + step).clamp(0.0, 1.0);
            if (self.moon_approach_target - self.moon_approach).abs() < 0.004 {
                self.moon_approach = self.moon_approach_target;
            }
        }
        let diff = self.target_altitude - self.altitude;
        if diff.abs() > 1e-5 {
            // Aproximação exponencial limitada pela taxa: sobe
            // rápido no começo e assenta sem tranco no espaço.
            let step = (diff * dt * 0.55).clamp(-self.climb_rate * dt, self.climb_rate * dt);
            // Garante progresso mesmo com diff pequeno.
            let step = if step.abs() < 0.002 * dt {
                diff.signum() * (0.002 * dt).min(diff.abs())
            } else {
                step
            };
            self.altitude = (self.altitude + step).clamp(0.0, 1.0);
            if (self.target_altitude - self.altitude).abs() < 0.0015 {
                self.altitude = self.target_altitude;
            }
        }
        // Reacensão: integridade sobe, supernova se desfaz assim
        // que o núcleo volta a existir e o plasma é atraído de
        // volta (gravidade do núcleo reacendendo).
        if self.reignition_rate > 0.0 && self.sun_integrity < 1.0 {
            self.sun_integrity = (self.sun_integrity + self.reignition_rate * dt).min(1.0);
            if self.sun_integrity > 0.0 {
                self.supernova_age = None;
                self.shockwave_radius = 0.0;
            }
            if self.sun_integrity >= 1.0 {
                self.reignition_rate = 0.0;
            }
            let center = self.sun_pos();
            for f in &mut self.sun_fragments {
                let to_center = center - f.pos;
                let d = to_center.length().max(40.0);
                // Freio + atração forte: o plasma para de fugir
                // e volta para o núcleo em poucos segundos.
                f.vel = f.vel * (-0.85 * dt).exp();
                f.vel += to_center.normalized() * (34000.0 / d).clamp(60.0, 620.0) * dt;
                // Plasma que volta reacende: vida estendida.
                f.life = (f.life + dt * 0.6).min(f.max_life);
            }
        }
        // Supernova: idade avança e a frente da onda de choque
        // expande; ao cruzar um corpo, empurra para fora do Sol
        // com força caindo com a distância (onda de calor real).
        if let Some(age) = self.supernova_age {
            self.supernova_age = Some(age + dt);
            let prev = self.shockwave_radius;
            let speed = 520.0 * (-age * 0.35).exp() + 120.0;
            self.shockwave_radius += speed * dt;
            let center = self.sun_pos();
            let reach = (self.width * 1.7).max(1.0);
            let push = |pos: Vec2, vel: &mut Vec2| {
                let d = pos.distance(center);
                if d > prev && d <= self.shockwave_radius && d > 1.0 {
                    let falloff = (1.0 - d / reach).clamp(0.12, 1.0);
                    *vel += (pos - center).normalized() * (340.0 * falloff);
                }
            };
            for f in &mut self.fragments {
                push(f.pos, &mut f.vel);
            }
            for a in &mut self.asteroids {
                push(a.pos, &mut a.vel);
            }
            for f in &mut self.sun_fragments {
                push(f.pos, &mut f.vel);
            }
        }
        // Plasma: voa, esfria e dissipa; arrasto quase nulo.
        for f in &mut self.sun_fragments {
            f.life -= dt;
            let drag = (-0.10 * dt).exp();
            f.vel = f.vel * drag;
            f.pos += f.vel * dt;
            f.angle += f.angular_vel * dt;
        }
        self.sun_fragments.retain(|f| f.life > 0.0);
        let sub = (dt / (1.0 / 240.0)).ceil().clamp(1.0, 32.0) as usize;
        let h = dt / sub as f32;
        let center = self.moon_pos();
        let air = self.air_density();
        for _ in 0..sub {
            for f in &mut self.fragments {
                let to_center = center - f.pos;
                let d = to_center.length().max(30.0);
                // Gravidade lunar fraca: segura a maré de escombros
                // em órbita lenta sem colapsar tudo no centro.
                let acc = to_center.normalized() * (26000.0 / (d * d) * 60.0).min(26.0);
                f.vel += acc * h;
                // Arrasto quase nulo no espaço; na atmosfera, freia.
                let drag = (-0.02 * air * h).exp();
                f.vel = f.vel * drag;
                f.pos += f.vel * h;
                f.angle += f.angular_vel * h;
            }
            let g = 320.0 * self.gravity_factor();
            for a in &mut self.asteroids {
                a.vel.y += g * h;
                a.pos += a.vel * h;
                a.angle += a.angular_vel * h;
            }
        }
        // Asteroide que saiu do quadro (com folga) some.
        let (w, hgt) = (self.width, self.height);
        self.asteroids
            .retain(|a| a.pos.x > -160.0 && a.pos.y < hgt + 160.0 && a.pos.x < w + 320.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_altitude_sobe_escurece_e_gravidade_cai() {
        let mut c = CosmosWorld::new(1280.0, 720.0);
        assert!((c.gravity_factor() - 1.0).abs() < 0.01);
        assert!((c.air_density() - 1.0).abs() < 1e-6);
        assert_eq!(c.darkness(), 0.0);
        c.launch(2.0);
        let mut last = 0.0;
        for _ in 0..24 * 20 {
            c.step(1.0 / 24.0);
            assert!(c.altitude >= last - 1e-6, "altitude voltou");
            last = c.altitude;
        }
        assert!(c.altitude > 0.97, "não chegou ao espaço: {}", c.altitude);
        assert!(c.in_space());
        assert!(
            c.gravity_factor() < 0.08,
            "gravidade no espaço: {}",
            c.gravity_factor()
        );
        assert!(c.air_density() < 0.02);
        assert!(c.darkness() > 0.95);
        // Lua cresce no quadro com a aproximação.
        assert!(c.moon_radius() > 130.0);
        // Retorno: volta à rua e a gravidade volta junto.
        c.return_to_earth(2.0);
        for _ in 0..24 * 30 {
            c.step(1.0 / 24.0);
        }
        assert!(c.altitude < 0.03, "não voltou: {}", c.altitude);
        assert!(c.gravity_factor() > 0.9);
    }

    #[test]
    fn test_lua_racha_quebra_e_fragmentos_orbitam() {
        let mut c = CosmosWorld::new(1280.0, 720.0);
        c.altitude = 1.0;
        c.target_altitude = 1.0;
        let r1 = c.strike_moon(1.0);
        assert!(r1.any() && !r1.moon_broken);
        assert!(c.moon_integrity < 0.65 && c.moon_integrity > 0.4);
        assert!(r1.fragments_spawned >= 8);
        assert!(c.fragments.iter().all(|f| f.mass > 0.0 && f.radius > 0.0));
        let r2 = c.strike_moon(2.2);
        assert!(r2.moon_broken, "segundo golpe forte devia quebrar");
        assert_eq!(c.moon_integrity, 0.0);
        // Lua quebrada não aceita mais dano (sem dano fantasma).
        assert!(!c.strike_moon(3.0).any());
        // Fragmentos continuam existindo e se movendo (órbita),
        // sem explodir para coordenadas absurdas.
        let before: Vec<Vec2> = c.fragments.iter().map(|f| f.pos).collect();
        for _ in 0..24 * 6 {
            c.step(1.0 / 24.0);
        }
        assert!(!c.fragments.is_empty());
        for (f, b) in c.fragments.iter().zip(&before) {
            assert!(f.pos.x.is_finite() && f.pos.y.is_finite());
            assert!(f.pos.distance(*b) > 4.0, "fragmento parado");
            assert!(
                f.pos.distance(c.moon_pos()) < 1400.0,
                "fragmento fugiu: {:?}",
                f.pos
            );
        }
    }

    #[test]
    fn test_chuva_de_meteoros_atravessa_e_some() {
        let mut c = CosmosWorld::new(1280.0, 720.0);
        c.altitude = 1.0;
        c.target_altitude = 1.0;
        let r = c.meteor_shower(2.0);
        assert_eq!(r.asteroids_spawned, 10);
        let start: Vec<Vec2> = c.asteroids.iter().map(|a| a.pos).collect();
        for _ in 0..24 {
            c.step(1.0 / 24.0);
        }
        // Em 1s cada um andou centenas de px na diagonal.
        for (a, s) in c.asteroids.iter().zip(&start) {
            assert!(a.pos.distance(*s) > 250.0);
            assert!(a.vel.x < 0.0 && a.vel.y > 0.0);
        }
        for _ in 0..24 * 8 {
            c.step(1.0 / 24.0);
        }
        assert!(
            c.asteroids.is_empty(),
            "asteroides deviam ter saído do quadro"
        );
        assert!(!c.meteor_shower(0.0).any());
        assert!(!c.strike_moon(f32::NAN).any());
    }

    #[test]
    fn test_sol_mais_duro_que_lua_e_supernova_apaga_a_luz() {
        let mut c = CosmosWorld::new(1280.0, 720.0);
        c.altitude = 1.0;
        c.target_altitude = 1.0;
        assert!((c.light_factor() - 1.0).abs() < 1e-6);
        assert!(c.flare_intensity() > 0.2);
        // Mesmo golpe que racha a Lua (1,0) só fere o Sol.
        let r1 = c.strike_sun(1.0);
        assert!(r1.any() && !r1.supernova);
        assert!(
            c.sun_integrity > 0.65,
            "Sol devia aguentar mais: {}",
            c.sun_integrity
        );
        assert!(r1.sun_fragments_spawned >= 8);
        assert!(c
            .sun_fragments
            .iter()
            .all(|f| f.mass > 0.0 && f.heat() > 0.9));
        // Luz já caiu e labareda ficou mais violenta.
        assert!(c.light_factor() < 0.85);
        let flare_hurt = c.flare_intensity();
        let r2 = c.strike_sun(2.6);
        assert!(r2.supernova, "golpe final devia explodir o Sol");
        assert_eq!(c.sun_integrity, 0.0);
        assert_eq!(c.flare_intensity(), 0.0);
        let _ = flare_hurt;
        // Flash da supernova: luz >1 no instante, desaba depois.
        assert!(c.light_factor() > 1.2, "sem flash: {}", c.light_factor());
        // Sol morto não aceita mais dano.
        assert!(!c.strike_sun(3.0).any());
        for _ in 0..24 * 5 {
            c.step(1.0 / 24.0);
        }
        assert!(
            c.light_factor() < 0.2,
            "luz não desabou: {}",
            c.light_factor()
        );
        // Voltar à Terra sem Sol = noite permanente (darkness alto
        // mesmo em altitude 0).
        c.altitude = 0.0;
        c.target_altitude = 0.0;
        assert!(
            c.darkness() > 0.55,
            "Terra sem Sol clara demais: {}",
            c.darkness()
        );
        assert!(!c.strike_sun(f32::NAN).any());
    }

    #[test]
    fn test_onda_de_choque_empurra_escombro_e_plasma_dissipa() {
        let mut c = CosmosWorld::new(1280.0, 720.0);
        c.altitude = 1.0;
        c.target_altitude = 1.0;
        // Escombros da Lua e asteroides no caminho da onda.
        c.strike_moon(1.2);
        c.meteor_shower(1.6);
        let frag_vel_before: Vec<f32> = c.fragments.iter().map(|f| f.vel.length()).collect();
        let ast_vel_before: Vec<f32> = c.asteroids.iter().map(|a| a.vel.length()).collect();
        let r = c.strike_sun(3.6);
        assert!(r.supernova && r.sun_fragments_spawned >= 30);
        let plasma = c.sun_fragments.len();
        for _ in 0..24 * 3 {
            c.step(1.0 / 24.0);
        }
        assert!(
            c.shockwave_radius > 650.0,
            "onda não expandiu: {}",
            c.shockwave_radius
        );
        // A onda acelerou corpos que cruzou (velocidade média sobe).
        let avg = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
        let frag_after: Vec<f32> = c.fragments.iter().map(|f| f.vel.length()).collect();
        let ast_after: Vec<f32> = c.asteroids.iter().map(|a| a.vel.length()).collect();
        assert!(
            avg(&frag_after) > avg(&frag_vel_before) + 20.0
                || avg(&ast_after) > avg(&ast_vel_before) + 20.0,
            "onda não empurrou nada: frag {}->{}, ast {}->{}",
            avg(&frag_vel_before),
            avg(&frag_after),
            avg(&ast_vel_before),
            avg(&ast_after)
        );
        // Plasma esfria/dissipa com o tempo, sem NaN.
        for _ in 0..24 * 6 {
            c.step(1.0 / 24.0);
        }
        assert!(c.sun_fragments.len() < plasma, "plasma não dissipou");
        assert!(c
            .sun_fragments
            .iter()
            .all(|f| f.pos.x.is_finite() && f.heat() <= 1.0));
    }

    #[test]
    fn test_reacender_sol_devolve_a_luz_e_puxa_o_plasma() {
        let mut c = CosmosWorld::new(1280.0, 720.0);
        c.altitude = 1.0;
        c.target_altitude = 1.0;
        // Sol inteiro não reacende (sem evento fantasma).
        assert!(!c.reignite_sun(2.0).any());
        assert!(!c.reignite_sun(f32::NAN).any());
        // Supernova apaga; reacender traz a luz de volta.
        assert!(c.strike_sun(3.6).supernova);
        for _ in 0..24 * 3 {
            c.step(1.0 / 24.0);
        }
        assert!(c.light_factor() < 0.2);
        let plasma_dist = |c: &CosmosWorld| -> f32 {
            if c.sun_fragments.is_empty() {
                return 0.0;
            }
            c.sun_fragments
                .iter()
                .map(|f| f.pos.distance(c.sun_pos()))
                .sum::<f32>()
                / c.sun_fragments.len() as f32
        };
        let dist_before = plasma_dist(&c);
        let r = c.reignite_sun(2.4);
        assert!(r.any() && r.sun_reignition_started);
        let mut last_light = c.light_factor();
        for _ in 0..24 * 4 {
            c.step(1.0 / 24.0);
            assert!(
                c.light_factor() >= last_light - 1e-6,
                "luz caiu reacendendo"
            );
            last_light = c.light_factor();
        }
        assert!(c.supernova_age.is_none(), "supernova devia se desfazer");
        assert!(
            c.sun_integrity > 0.5,
            "reacensão lenta: {}",
            c.sun_integrity
        );
        assert!(c.flare_intensity() > 0.0, "coroa devia voltar");
        if dist_before > 0.0 && !c.sun_fragments.is_empty() {
            assert!(
                plasma_dist(&c) < dist_before + 260.0,
                "plasma fugiu reacendendo"
            );
        }
        // Completa: integridade 1, taxa desliga, Terra clara de novo.
        for _ in 0..24 * 8 {
            c.step(1.0 / 24.0);
        }
        assert_eq!(c.sun_integrity, 1.0);
        assert_eq!(c.reignition_rate, 0.0);
        assert!((c.light_factor() - 1.0).abs() < 1e-6);
        c.altitude = 0.0;
        c.target_altitude = 0.0;
        assert_eq!(c.darkness(), 0.0, "amanheceu: noite permanente acabou");
        // Golpe no meio da cura interrompe a reacensão.
        c.strike_sun(1.5);
        assert!(c.reignite_sun(2.0).sun_reignition_started);
        c.step(0.5);
        c.strike_sun(0.8);
        assert_eq!(c.reignition_rate, 0.0, "golpe devia cancelar a cura");
    }

    #[test]
    fn test_lua_aproxima_vira_superficie_de_pouso_e_recua() {
        let mut c = CosmosWorld::new(1280.0, 720.0);
        c.altitude = 1.0;
        c.target_altitude = 1.0;
        let sky_pos = c.moon_pos();
        let sky_r = c.moon_radius();
        c.moon_approach_target = 1.0;
        let mut last = 0.0;
        for _ in 0..24 * 10 {
            c.step(1.0 / 24.0);
            assert!(c.moon_approach >= last - 1e-6, "aproximação voltou");
            last = c.moon_approach;
        }
        assert_eq!(c.moon_approach, 1.0);
        // Superfície no centro fica na faixa de chão do quadro e
        // o raio cresceu muito (Lua virou chão, não bolinha).
        let top = c.moon_surface_y(640.0);
        assert!((top - 720.0 * 0.78).abs() < 2.0, "topo lunar: {top}");
        assert!(c.moon_radius() > sky_r * 2.0);
        assert!(c.moon_pos().y > sky_pos.y + 300.0);
        // Superfície é um arco: nas bordas é mais baixa (y maior).
        assert!(c.moon_surface_y(420.0) > top + 20.0);
        assert!(c.moon_surface_y(860.0) > top + 20.0);
        // Recua ao decolar: volta a ser a Lua do céu.
        c.moon_approach_target = 0.0;
        for _ in 0..24 * 10 {
            c.step(1.0 / 24.0);
        }
        assert_eq!(c.moon_approach, 0.0);
        assert!((c.moon_pos().x - sky_pos.x).abs() < 0.01);
        assert!((c.moon_radius() - sky_r).abs() < 0.01);
    }

    #[test]
    fn test_cosmos_deterministico_e_dt_grande_estavel() {
        let run = || {
            let mut c = CosmosWorld::new(1280.0, 720.0);
            c.launch(2.4);
            for _ in 0..240 {
                c.step(1.0 / 24.0);
            }
            c.strike_moon(1.4);
            c.meteor_shower(1.6);
            for _ in 0..240 {
                c.step(1.0 / 24.0);
            }
            c
        };
        let (a, b) = (run(), run());
        assert_eq!(a.altitude, b.altitude);
        assert_eq!(a.fragments.len(), b.fragments.len());
        assert_eq!(a.fragments[0].pos, b.fragments[0].pos);
        // dt gigante de uma vez não gera NaN nem altitude fora de 0..=1.
        let mut c = CosmosWorld::new(1280.0, 720.0);
        c.launch(3.0);
        c.strike_moon(1.0);
        c.step(5.0);
        assert!(c.altitude.is_finite() && (0.0..=1.0).contains(&c.altitude));
        assert!(c
            .fragments
            .iter()
            .all(|f| f.pos.x.is_finite() && f.pos.y.is_finite()));
    }
}
