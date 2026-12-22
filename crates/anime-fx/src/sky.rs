//! Camadas do céu (C1/C2 do mapa do Jhonatan): sol/lua animados e
//! nuvens em subcamadas com parallax próprio, empurradas pelo vento,
//! DESTRUTÍVEIS (golpe/energia rasga e dissipa em vapor, buraco abre
//! no céu, nuvem de tempestade solta raio ao ser atingida e a chuva
//! dela para) e se reformando devagar com o tempo. Determinístico:
//! mesma sequência de passos = mesmo céu; seek para trás reconstrói.

use anime_core::Vec2;

/// Uma nuvem física: posição, subcamada (parallax/velocidade),
/// integridade 0..=1 (1 = inteira, 0 = dissipada) e se é de
/// tempestade (cinza, fonte de chuva e de raio ao ser atingida).
#[derive(Debug, Clone)]
pub struct Cloud {
    pub pos: Vec2,
    /// Escala visual (raio base ~46px × scale).
    pub scale: f32,
    /// 0 = longe/lenta, 1 = perto/rápida. Parallax = 0.04 + 0.14×layer.
    pub layer: f32,
    pub integrity: f32,
    pub storm: bool,
    pub seed: u32,
    /// Velocidade própria somada ao vento (px/s).
    pub drift: f32,
}

impl Cloud {
    pub fn radius(&self) -> f32 {
        78.0 * self.scale
    }
    pub fn parallax(&self) -> f32 {
        0.04 + 0.14 * self.layer
    }
    /// Quanto esta nuvem ainda chove (só tempestade íntegra chove).
    pub fn rain_output(&self) -> f32 {
        if self.storm {
            self.integrity
        } else {
            0.0
        }
    }
}

/// Resultado de dissipar nuvens num ponto: o que a simulação usa
/// para vapor, raio, tremor e para saber se abriu buraco no céu.
#[derive(Debug, Clone, Default)]
pub struct SkyReport {
    pub clouds_hit: usize,
    /// Soma do dano de integridade aplicado (0..~nuvens).
    pub damage: f32,
    /// Nuvem de tempestade atingida forte: raio sai dela.
    pub lightning: bool,
    /// Posição da nuvem mais atingida (origem do vapor/raio).
    pub hit_pos: Option<Vec2>,
    /// Alguma nuvem foi totalmente dissipada neste golpe.
    pub dissipated: bool,
}

impl SkyReport {
    pub fn any(&self) -> bool {
        self.clouds_hit > 0
    }
}

/// O céu vivo: nuvens em 3 subcamadas + sol/lua com posição própria.
/// Coordenadas do roteiro (largura/altura da tela), como o resto.
#[derive(Debug, Clone)]
pub struct SkyWorld {
    pub clouds: Vec<Cloud>,
    pub width: f32,
    pub height: f32,
    /// Posição do sol (fração da tela × tamanho, com deriva lenta).
    pub sun: Vec2,
    pub moon: Vec2,
    pub time: f32,
    /// Integridade inicial total das nuvens de tempestade (chuva 1.0).
    storm_total: f32,
}

impl SkyWorld {
    pub fn new(width: f32, height: f32) -> Self {
        let w = width.max(320.0);
        let h = height.max(240.0);
        // 7 nuvens determinísticas: longe pequenas e lentas, perto
        // grandes e rápidas; duas de tempestade (a chuva da cena).
        let spec: [(f32, f32, f32, f32, bool); 7] = [
            (0.14, 0.16, 0.75, 0.0, false),
            (0.46, 0.11, 0.65, 0.0, false),
            (0.82, 0.20, 0.85, 0.15, true),
            (0.28, 0.30, 1.0, 0.5, true),
            (0.66, 0.34, 0.95, 0.55, false),
            (0.16, 0.40, 1.10, 1.0, false),
            (0.84, 0.44, 1.15, 1.0, false),
        ];
        let clouds: Vec<Cloud> = spec
            .iter()
            .enumerate()
            .map(|(i, &(fx, fy, scale, layer, storm))| Cloud {
                pos: Vec2::new(fx * w, fy * h),
                scale,
                layer,
                integrity: 1.0,
                storm,
                seed: (i as u32) * 37 + 11,
                drift: 6.0 + layer * 14.0,
            })
            .collect();
        let storm_total = clouds
            .iter()
            .map(|c| c.rain_output())
            .sum::<f32>()
            .max(0.001);
        Self {
            clouds,
            width: w,
            height: h,
            sun: Vec2::new(w * 0.72, h * 0.28),
            moon: Vec2::new(w * 0.16, h * 0.18),
            time: 0.0,
            storm_total,
        }
    }

    /// Fração da chuva que ainda cai: dissipar as nuvens de
    /// tempestade faz a chuva parar proporcionalmente.
    pub fn rain_factor(&self) -> f32 {
        (self.clouds.iter().map(|c| c.rain_output()).sum::<f32>() / self.storm_total)
            .clamp(0.0, 1.0)
    }

    /// Integridade média das nuvens (1 = céu inteiro).
    pub fn integrity(&self) -> f32 {
        if self.clouds.is_empty() {
            return 1.0;
        }
        self.clouds.iter().map(|c| c.integrity).sum::<f32>() / self.clouds.len() as f32
    }

    /// Avança o céu: vento empurra cada subcamada na sua velocidade,
    /// nuvem que sai de um lado volta pelo outro, integridade se
    /// reforma devagar (vapor condensa de novo) e sol/lua derivam.
    pub fn step(&mut self, dt: f32, wind_x: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.time += dt;
        for c in &mut self.clouds {
            // Vento (aceleração do cenário) vira deriva proporcional
            // à camada: nuvem perto sente mais o vento que a longe.
            let vx = c.drift + wind_x * 0.045 * (0.35 + c.layer);
            c.pos.x += vx * dt;
            // Bob suave próprio, preso à faixa do céu: nuvem nunca
            // sobe para fora do topo virando mancha cortada (bug 2).
            c.pos.y += (self.time * 0.35 + c.seed as f32).sin() * 1.6 * dt;
            let y_min = c.radius() * 0.62;
            let y_max = self.height * 0.52;
            c.pos.y = c.pos.y.clamp(y_min.min(y_max), y_max.max(y_min));
            let margin = c.radius() * 1.6;
            if c.pos.x > self.width + margin {
                c.pos.x = -margin;
            } else if c.pos.x < -margin {
                c.pos.x = self.width + margin;
            }
            // Reforma lenta: ~50s do zero ao céu inteiro.
            if c.integrity < 1.0 {
                c.integrity = (c.integrity + dt * 0.02).min(1.0);
            }
        }
        // Sol sobe/desce devagar no arco; lua em oposição.
        self.sun.x = self.width * 0.72 + (self.time * 0.01).sin() * self.width * 0.03;
        self.sun.y = self.height * 0.28 - (self.time * 0.008).sin() * self.height * 0.03;
        self.moon.x = self.width * 0.16 - (self.time * 0.01).sin() * self.width * 0.02;
        self.moon.y = self.height * 0.18 + (self.time * 0.008).cos() * self.height * 0.02;
    }

    /// Rasga/dissipa as nuvens dentro do raio: dano cai com a
    /// distância, nuvem de tempestade atingida forte solta raio.
    /// `force` ~1 rasga, ~2.5 dissipa a nuvem do centro.
    pub fn dissipate(&mut self, center: Vec2, radius: f32, force: f32) -> SkyReport {
        let mut report = SkyReport::default();
        if !radius.is_finite() || radius <= 0.0 || !force.is_finite() || force <= 0.0 {
            return report;
        }
        let mut best = 0.0f32;
        for c in &mut self.clouds {
            let reach = radius + c.radius() * 0.7;
            let dist = c.pos.distance(center);
            if dist >= reach || c.integrity <= 0.0 {
                continue;
            }
            let falloff = 1.0 - dist / reach;
            let dmg = (force * 0.55 * falloff * falloff + force * 0.18 * falloff).min(c.integrity);
            if dmg <= 0.001 {
                continue;
            }
            c.integrity = (c.integrity - dmg).max(0.0);
            report.clouds_hit += 1;
            report.damage += dmg;
            if c.integrity <= 0.0 {
                report.dissipated = true;
            }
            if c.storm && dmg > 0.22 {
                report.lightning = true;
            }
            if dmg > best {
                best = dmg;
                report.hit_pos = Some(c.pos);
            }
            // O golpe empurra os restos da nuvem para longe do centro.
            let dir = if c.pos.x >= center.x { 1.0 } else { -1.0 };
            c.pos.x += dir * force * falloff * 26.0;
        }
        report
    }

    /// Nuvem mais perto do ponto (para evento sem x/y mirar nela).
    pub fn nearest_cloud(&self, x: f32) -> Option<Vec2> {
        self.clouds
            .iter()
            .filter(|c| c.integrity > 0.05)
            .min_by(|a, b| {
                (a.pos.x - x)
                    .abs()
                    .partial_cmp(&(b.pos.x - x).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|c| c.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ceu_nasce_inteiro_com_camadas_e_chuva() {
        let sky = SkyWorld::new(1280.0, 720.0);
        assert_eq!(sky.clouds.len(), 7);
        assert!((sky.integrity() - 1.0).abs() < 1e-6);
        assert!((sky.rain_factor() - 1.0).abs() < 1e-6);
        // Subcamadas: nuvem perto tem parallax maior que a longe.
        let longe = sky
            .clouds
            .iter()
            .map(|c| c.parallax())
            .fold(1.0f32, f32::min);
        let perto = sky
            .clouds
            .iter()
            .map(|c| c.parallax())
            .fold(0.0f32, f32::max);
        assert!(perto > longe * 2.0, "parallax {longe} vs {perto}");
        assert!(sky.clouds.iter().any(|c| c.storm));
    }

    #[test]
    fn test_vento_empurra_e_nuvem_reforma_devagar() {
        let mut sky = SkyWorld::new(1280.0, 720.0);
        let x0: Vec<f32> = sky.clouds.iter().map(|c| c.pos.x).collect();
        // Tempestade (vento -650): nuvens andam para a esquerda,
        // as de perto mais que as de longe.
        for _ in 0..240 {
            sky.step(1.0 / 24.0, -650.0);
        }
        let moved: Vec<f32> = sky
            .clouds
            .iter()
            .zip(&x0)
            .map(|(c, x)| c.pos.x - x)
            .collect();
        assert!(
            moved.iter().all(|m| *m < 0.0),
            "vento não empurrou: {moved:?}"
        );
        assert!(
            moved[6].abs() > moved[0].abs(),
            "camada perto deveria andar mais"
        );
        // Reforma: dissipada volta devagar, não de repente.
        let mut sky = SkyWorld::new(1280.0, 720.0);
        let pos = sky.clouds[3].pos;
        sky.dissipate(pos, 200.0, 3.0);
        let hurt = sky.clouds[3].integrity;
        assert!(hurt < 0.3, "golpe forte devia dissipar: {hurt}");
        for _ in 0..24 {
            sky.step(1.0 / 24.0, 0.0);
        }
        let after_1s = sky.clouds[3].integrity;
        assert!(
            after_1s > hurt && after_1s < hurt + 0.05,
            "reforma rápida demais: {after_1s}"
        );
    }

    #[test]
    fn test_nuvem_nunca_sai_pelo_topo_nem_nasce_cortada() {
        let mut sky = SkyWorld::new(1280.0, 720.0);
        // Nasce inteira dentro do quadro (bug 2: mancha no canto).
        for c in &sky.clouds {
            assert!(
                c.pos.x - c.radius() * 0.6 > 0.0,
                "nuvem cortada à esquerda: {}",
                c.pos.x
            );
            assert!(
                c.pos.x + c.radius() * 0.6 < 1280.0,
                "nuvem cortada à direita: {}",
                c.pos.x
            );
            assert!(
                c.pos.y > c.radius() * 0.5,
                "nuvem cortada no topo: {}",
                c.pos.y
            );
        }
        // Mesmo empurrada para cima, o passo prende na faixa do céu.
        sky.clouds[0].pos.y = -500.0;
        sky.step(1.0 / 24.0, 0.0);
        assert!(sky.clouds[0].pos.y >= sky.clouds[0].radius() * 0.6);
    }

    #[test]
    fn test_dissipar_tempestade_solta_raio_e_para_a_chuva() {
        let mut sky = SkyWorld::new(1280.0, 720.0);
        // Nuvem de tempestade (índice 3) atingida no centro.
        let pos = sky.clouds[3].pos;
        let report = sky.dissipate(pos, 260.0, 2.6);
        assert!(report.any() && report.damage > 0.5);
        assert!(report.lightning, "tempestade atingida devia soltar raio");
        assert!(
            sky.rain_factor() < 0.75,
            "chuva devia cair: {}",
            sky.rain_factor()
        );
        // Dissipar a outra tempestade também: chuva quase para.
        let pos2 = sky.clouds[2].pos;
        sky.dissipate(pos2, 300.0, 3.2);
        assert!(
            sky.rain_factor() < 0.35,
            "chuva ainda forte: {}",
            sky.rain_factor()
        );
        // Longe de tudo: nada acontece.
        let nada = sky.dissipate(Vec2::new(640.0, 690.0), 60.0, 2.0);
        assert!(!nada.any());
    }
}
