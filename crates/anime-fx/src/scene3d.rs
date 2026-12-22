//! Cenário 3D de verdade (rodada 29, decisão do Jhonatan em
//! 22/12/2026: mundo 3D com personagem anime 2D dentro).
//!
//! Escolha declarada: esta VM de render offline NÃO tem GPU
//! (sem /dev/dri), então o render 3D é um rasterizador por
//! software com projeção em perspectiva real — câmera com
//! posição/orientação (yaw da órbita + pitch), malhas de
//! caixas/prismas com faces sombreadas por luz direcional,
//! ordenação por profundidade (painter) e sombras projetadas
//! no chão. Quando houver GPU, a mesma malha/câmera alimenta
//! um backend wgpu sem mudar roteiro nem física.
//!
//! O mundo usa coordenadas reais: x horizontal do roteiro,
//! y para cima a partir do chão, z profundidade (negativo =
//! fundo, positivo = frente). O terreno é malha com zonas de
//! material: onde há rio/lago o leito é escavado e NÃO existe
//! asfalto embaixo (correção das 07h09). Personagem continua
//! anime 2D (billboard) projetado na escala do plano dele.

use anime_core::{Color, Vec2, Vec3};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::construction::HouseSite;
use crate::destruction::DestructionWorld;
use crate::environment::{EnvironmentWorld, TerrainKind};
use crate::physics::{BodyKind, PhysicsWorld};
use crate::physics3d::{Body3DKind, Physics3DWorld};
use crate::props::{PropWorld, StreetObjectKind, TrafficState};
use crate::vehicle::Vehicle;

/// Câmera 3D livre suave: olho em órbita ao redor do alvo,
/// pitch fixo olhando levemente para baixo.
#[derive(Debug, Clone, Copy)]
pub struct Camera3D {
    pub eye: Vec3,
    pub target: Vec3,
    pub focal: f32,
    pub center: Vec2,
    right: Vec3,
    up: Vec3,
    fwd: Vec3,
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z)
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}
fn norm(a: Vec3) -> Vec3 {
    let l = dot(a, a).sqrt().max(1e-6);
    Vec3::new(a.x / l, a.y / l, a.z / l)
}

impl Camera3D {
    /// `orbit` -1..=1 vira yaw de ±24°; `pan_x` desloca o alvo
    /// com o pan histórico da câmera 2D.
    pub fn new(width: f32, height: f32, ground_y: f32, orbit: f32, pan_x: f32) -> Self {
        let yaw = orbit.clamp(-1.0, 1.0) * 0.42;
        let target = Vec3::new(width * 0.5 + pan_x, 105.0, -60.0);
        let dist = 1080.0;
        let eye = Vec3::new(
            target.x + yaw.sin() * dist,
            330.0,
            target.z + yaw.cos() * dist,
        );
        let fwd = norm(sub(target, eye));
        let right = norm(cross(fwd, Vec3::new(0.0, 1.0, 0.0)));
        let up = cross(right, fwd);
        Self {
            eye,
            target,
            focal: height * 1.28,
            center: Vec2::new(width * 0.5, ground_y - 128.0),
            right,
            up,
            fwd,
        }
    }

    /// Câmera que ACOMPANHA a entrada na casa (rodada 31):
    /// conforme o reveal abre, o olho sai da órbita da rua,
    /// aproxima da porta e entra olhando o interior — sem
    /// corte. `blend` 0 = rua, 1 = dentro da casa.
    pub fn toward_interior(mut self, house_x: f32, blend: f32) -> Self {
        let t = blend.clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        if t <= 0.001 {
            return self;
        }
        // Rodada 33: olho mais recuado e focal mais aberta —
        // os DOIS personagens e a casa inteira cabem no quadro
        // do interior, ninguém cortado na borda (bug do ep. 31/32:
        // quem ainda estava fora saía do frame).
        let eye_in = Vec3::new(house_x + 16.0, 212.0, 500.0);
        let target_in = Vec3::new(house_x, 84.0, -200.0);
        self.eye = Vec3::new(
            self.eye.x + (eye_in.x - self.eye.x) * t,
            self.eye.y + (eye_in.y - self.eye.y) * t,
            self.eye.z + (eye_in.z - self.eye.z) * t,
        );
        self.target = Vec3::new(
            self.target.x + (target_in.x - self.target.x) * t,
            self.target.y + (target_in.y - self.target.y) * t,
            self.target.z + (target_in.z - self.target.z) * t,
        );
        self.focal *= 1.0 - 0.05 * t;
        self.fwd = norm(sub(self.target, self.eye));
        self.right = norm(cross(self.fwd, Vec3::new(0.0, 1.0, 0.0)));
        self.up = cross(self.right, self.fwd);
        self
    }

    /// Projeta ponto do mundo: (tela, escala px por unidade,
    /// distância à câmera). Atrás da câmera devolve None.
    pub fn project(&self, p: Vec3) -> Option<(Vec2, f32, f32)> {
        let d = sub(p, self.eye);
        let zc = dot(d, self.fwd);
        if zc < 40.0 {
            return None;
        }
        let xc = dot(d, self.right);
        let yc = dot(d, self.up);
        let s = self.focal / zc;
        Some((
            Vec2::new(self.center.x + xc * s, self.center.y - yc * s),
            s,
            zc,
        ))
    }
}

#[derive(Debug, Clone)]
struct Face {
    pts: [Vec3; 4],
    color: Color,
    /// Sem contorno (chão/água/sombra).
    flat: bool,
}

fn shade(color: Color, pts: &[Vec3; 4], daylight: f32) -> Color {
    let n = norm(cross(sub(pts[1], pts[0]), sub(pts[3], pts[0])));
    // Luz direcional do Sol (alto, da esquerda e da frente).
    let sun = norm(Vec3::new(-0.45, 0.85, 0.55));
    let diff = dot(n, sun).abs().clamp(0.0, 1.0);
    let amb = 0.38 + 0.30 * daylight.clamp(0.0, 1.0);
    let f = (amb + diff * (0.35 + 0.45 * daylight.clamp(0.0, 1.0))).clamp(0.22, 1.12);
    if f <= 1.0 {
        color.darken(f)
    } else {
        color.lighten((f - 1.0) * 0.7)
    }
}

struct Mesh {
    faces: Vec<Face>,
}

impl Mesh {
    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: Color) {
        self.faces.push(Face {
            pts: [a, b, c, d],
            color,
            flat: false,
        });
    }
    fn flat(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: Color) {
        self.faces.push(Face {
            pts: [a, b, c, d],
            color,
            flat: true,
        });
    }
    /// Caixa alinhada: centro (x,z), base y0, tamanho (w,h,d).
    // Helper interno de desenho: parâmetros são as coordenadas/cores
    // da primitiva; agrupar em struct não melhora a leitura aqui.
    #[allow(clippy::too_many_arguments)]
    fn box3(&mut self, cx: f32, y0: f32, cz: f32, w: f32, h: f32, d: f32, color: Color) {
        let (x0, x1) = (cx - w / 2.0, cx + w / 2.0);
        let (z0, z1) = (cz - d / 2.0, cz + d / 2.0);
        let y1 = y0 + h;
        // frente, trás, esquerda, direita, topo
        self.quad(
            Vec3::new(x0, y0, z1),
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y1, z1),
            Vec3::new(x0, y1, z1),
            color,
        );
        self.quad(
            Vec3::new(x1, y0, z0),
            Vec3::new(x0, y0, z0),
            Vec3::new(x0, y1, z0),
            Vec3::new(x1, y1, z0),
            color,
        );
        self.quad(
            Vec3::new(x0, y0, z0),
            Vec3::new(x0, y0, z1),
            Vec3::new(x0, y1, z1),
            Vec3::new(x0, y1, z0),
            color,
        );
        self.quad(
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y0, z0),
            Vec3::new(x1, y1, z0),
            Vec3::new(x1, y1, z1),
            color,
        );
        self.quad(
            Vec3::new(x0, y1, z1),
            Vec3::new(x1, y1, z1),
            Vec3::new(x1, y1, z0),
            Vec3::new(x0, y1, z0),
            color,
        );
    }
    /// Telhado de duas águas (prisma) sobre caixa.
    // Helper interno de desenho: parâmetros são as coordenadas/cores
    // da primitiva; agrupar em struct não melhora a leitura aqui.
    #[allow(clippy::too_many_arguments)]
    fn roof(&mut self, cx: f32, y0: f32, cz: f32, w: f32, h: f32, d: f32, color: Color) {
        let (x0, x1) = (cx - w / 2.0, cx + w / 2.0);
        let (z0, z1) = (cz - d / 2.0, cz + d / 2.0);
        let yt = y0 + h;
        self.quad(
            Vec3::new(x0, y0, z1),
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, yt, cz),
            Vec3::new(x0, yt, cz),
            color,
        );
        self.quad(
            Vec3::new(x1, y0, z0),
            Vec3::new(x0, y0, z0),
            Vec3::new(x0, yt, cz),
            Vec3::new(x1, yt, cz),
            color,
        );
        // Fileiras de telha (rodada 35): faixas alternadas
        // descendo as duas águas + cumeeira, material legível.
        for i in 1..6 {
            let t = i as f32 / 6.0;
            let y = y0 + h * t;
            let zf = z1 + (cz - z1) * t;
            let zb = z0 + (cz - z0) * t;
            let row = if i % 2 == 0 {
                color.darken(0.88)
            } else {
                color.lighten(0.05)
            };
            self.quad(
                Vec3::new(x0, y, zf + 1.5),
                Vec3::new(x1, y, zf + 1.5),
                Vec3::new(x1, y + 3.0, zf + 1.5),
                Vec3::new(x0, y + 3.0, zf + 1.5),
                row,
            );
            self.quad(
                Vec3::new(x1, y, zb - 1.5),
                Vec3::new(x0, y, zb - 1.5),
                Vec3::new(x0, y + 3.0, zb - 1.5),
                Vec3::new(x1, y + 3.0, zb - 1.5),
                row.darken(0.92),
            );
        }
        self.box3(cx, yt - 2.0, cz, w, 7.0, 16.0, color.darken(0.80));
        self.quad(
            Vec3::new(x0, y0, z0),
            Vec3::new(x0, y0, z1),
            Vec3::new(x0, yt, cz),
            Vec3::new(x0, yt, cz),
            color.darken(0.85),
        );
        self.quad(
            Vec3::new(x1, y0, z1),
            Vec3::new(x1, y0, z0),
            Vec3::new(x1, yt, cz),
            Vec3::new(x1, yt, cz),
            color.darken(0.85),
        );
    }

    /// Caixa girada no plano da ação (rotação em z do mundo):
    /// tábua/caixa voando giram de verdade, com profundidade.
    // Helper interno de desenho: parâmetros são as coordenadas/cores
    // da primitiva; agrupar em struct não melhora a leitura aqui.
    #[allow(clippy::too_many_arguments)]
    fn box_rot(
        &mut self,
        cx: f32,
        cy: f32,
        cz: f32,
        w: f32,
        h: f32,
        d: f32,
        angle: f32,
        color: Color,
    ) {
        let (sn, cs) = angle.sin_cos();
        let pt = |lx: f32, ly: f32, lz: f32| {
            Vec3::new(cx + lx * cs - ly * sn, cy + lx * sn + ly * cs, cz + lz)
        };
        let (x, y, z) = (w / 2.0, h / 2.0, d / 2.0);
        self.quad(
            pt(-x, -y, z),
            pt(x, -y, z),
            pt(x, y, z),
            pt(-x, y, z),
            color,
        );
        self.quad(
            pt(x, -y, -z),
            pt(-x, -y, -z),
            pt(-x, y, -z),
            pt(x, y, -z),
            color,
        );
        self.quad(
            pt(-x, -y, -z),
            pt(-x, -y, z),
            pt(-x, y, z),
            pt(-x, y, -z),
            color,
        );
        self.quad(
            pt(x, -y, z),
            pt(x, -y, -z),
            pt(x, y, -z),
            pt(x, y, z),
            color,
        );
        self.quad(
            pt(-x, y, z),
            pt(x, y, z),
            pt(x, y, -z),
            pt(-x, y, -z),
            color,
        );
        self.quad(
            pt(-x, -y, -z),
            pt(x, -y, -z),
            pt(x, -y, z),
            pt(-x, -y, z),
            color.darken(0.8),
        );
    }
    /// Cilindro vertical (barril, poste, tronco, lixeira).
    fn cylinder_y(&mut self, cx: f32, y0: f32, cz: f32, r: f32, h: f32, color: Color) {
        let seg = 12;
        for i in 0..seg {
            let a0 = i as f32 / seg as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            self.quad(
                Vec3::new(cx + a0.cos() * r, y0, cz + a0.sin() * r),
                Vec3::new(cx + a1.cos() * r, y0, cz + a1.sin() * r),
                Vec3::new(cx + a1.cos() * r, y0 + h, cz + a1.sin() * r),
                Vec3::new(cx + a0.cos() * r, y0 + h, cz + a0.sin() * r),
                color,
            );
            // tampa em leque
            self.flat(
                Vec3::new(cx, y0 + h, cz),
                Vec3::new(cx + a0.cos() * r, y0 + h, cz + a0.sin() * r),
                Vec3::new(cx + a1.cos() * r, y0 + h, cz + a1.sin() * r),
                Vec3::new(cx, y0 + h, cz),
                color.lighten(0.12),
            );
        }
    }
    /// Cano horizontal (eixo em x): subsolo da cratera.
    fn cylinder_x(&mut self, cx: f32, cy: f32, cz: f32, len: f32, r: f32, color: Color) {
        let seg = 10;
        for i in 0..seg {
            let a0 = i as f32 / seg as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            self.quad(
                Vec3::new(cx - len / 2.0, cy + a0.sin() * r, cz + a0.cos() * r),
                Vec3::new(cx - len / 2.0, cy + a1.sin() * r, cz + a1.cos() * r),
                Vec3::new(cx + len / 2.0, cy + a1.sin() * r, cz + a1.cos() * r),
                Vec3::new(cx + len / 2.0, cy + a0.sin() * r, cz + a0.cos() * r),
                color,
            );
        }
        // Boca aberta da ponta quebrada.
        self.flat(
            Vec3::new(cx + len / 2.0, cy - r, cz - r),
            Vec3::new(cx + len / 2.0, cy - r, cz + r),
            Vec3::new(cx + len / 2.0, cy + r, cz + r),
            Vec3::new(cx + len / 2.0, cy + r, cz - r),
            Color::rgb(30, 34, 42),
        );
    }
    /// Roda: cilindro com eixo em z (largura do pneu) + calota.
    fn wheel(&mut self, cx: f32, cy: f32, cz: f32, r: f32, w: f32, spin: f32) {
        let seg = 14;
        for i in 0..seg {
            let a0 = i as f32 / seg as f32 * std::f32::consts::TAU;
            let a1 = (i + 1) as f32 / seg as f32 * std::f32::consts::TAU;
            self.quad(
                Vec3::new(cx + a0.cos() * r, cy + a0.sin() * r, cz - w / 2.0),
                Vec3::new(cx + a1.cos() * r, cy + a1.sin() * r, cz - w / 2.0),
                Vec3::new(cx + a1.cos() * r, cy + a1.sin() * r, cz + w / 2.0),
                Vec3::new(cx + a0.cos() * r, cy + a0.sin() * r, cz + w / 2.0),
                Color::rgb(24, 24, 28),
            );
            self.flat(
                Vec3::new(cx, cy, cz + w / 2.0 + 0.6),
                Vec3::new(
                    cx + a0.cos() * r * 0.92,
                    cy + a0.sin() * r * 0.92,
                    cz + w / 2.0 + 0.6,
                ),
                Vec3::new(
                    cx + a1.cos() * r * 0.92,
                    cy + a1.sin() * r * 0.92,
                    cz + w / 2.0 + 0.6,
                ),
                Vec3::new(cx, cy, cz + w / 2.0 + 0.6),
                Color::rgb(38, 38, 44),
            );
        }
        // raios girando com a distância (spin vem da física)
        for k in 0..3 {
            let a = spin + k as f32 * std::f32::consts::TAU / 3.0;
            self.box_rot(
                cx + a.cos() * r * 0.45,
                cy + a.sin() * r * 0.45,
                cz + w / 2.0 + 1.2,
                r * 0.95,
                7.0,
                2.0,
                a,
                Color::rgb(178, 184, 194),
            );
        }
    }
    /// Esfera facetada (bola): latitude/longitude de verdade.
    fn sphere(&mut self, cx: f32, cy: f32, cz: f32, r: f32, color: Color, spin: f32) {
        let (lat, lon) = (6, 10);
        for i in 0..lat {
            let p0 = -std::f32::consts::FRAC_PI_2 + i as f32 / lat as f32 * std::f32::consts::PI;
            let p1 =
                -std::f32::consts::FRAC_PI_2 + (i + 1) as f32 / lat as f32 * std::f32::consts::PI;
            for j in 0..lon {
                let t0 = j as f32 / lon as f32 * std::f32::consts::TAU + spin;
                let t1 = (j + 1) as f32 / lon as f32 * std::f32::consts::TAU + spin;
                let pt = |phi: f32, th: f32| {
                    Vec3::new(
                        cx + r * phi.cos() * th.cos(),
                        cy + r * phi.sin(),
                        cz + r * phi.cos() * th.sin(),
                    )
                };
                let c = if (i + j) % 2 == 0 {
                    color
                } else {
                    color.lighten(0.35)
                };
                self.quad(pt(p0, t0), pt(p0, t1), pt(p1, t1), pt(p1, t0), c);
            }
        }
    }
    /// Sombra projetada SUAVE (rodada 31): três camadas —
    /// penumbra larga e fraca, meio e núcleo escuro — em vez
    /// de um retângulo chapado de borda dura.
    fn shadow(&mut self, cx: f32, cz: f32, w: f32, d: f32, alpha: u8) {
        for (grow, a) in [(1.34_f32, alpha / 4), (1.16, alpha / 2), (1.0, alpha)] {
            let (ww, dd) = (w * grow, d * grow);
            let (sx, sz) = (ww * 0.22, -dd * 0.18);
            self.flat(
                Vec3::new(cx - ww / 2.0 + sx, 1.5, cz + dd / 2.0 + sz),
                Vec3::new(cx + ww / 2.0 + sx, 1.5, cz + dd / 2.0 + sz),
                Vec3::new(cx + ww / 2.0 + sx, 1.5, cz - dd / 2.0 + sz),
                Vec3::new(cx - ww / 2.0 + sx, 1.5, cz - dd / 2.0 + sz),
                Color::rgba(10, 14, 26, a),
            );
        }
    }
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

/// Céu em gradiente + Sol/Lua coerentes com a hora do dia.
fn draw_sky3d(pixmap: &mut Pixmap, w: f32, h: f32, daylight: f32, time: f32) {
    let d = daylight.clamp(0.0, 1.0);
    let top = Color::rgb(
        (24.0 + 70.0 * d) as u8,
        (34.0 + 110.0 * d) as u8,
        (78.0 + 130.0 * d) as u8,
    );
    let bot = Color::rgb(
        (70.0 + 150.0 * d) as u8,
        (80.0 + 130.0 * d) as u8,
        (120.0 + 100.0 * d) as u8,
    );
    let bands = 96;
    for i in 0..bands {
        let t = i as f32 / (bands - 1) as f32;
        let c = Color::rgb(
            (top.r as f32 + (bot.r as f32 - top.r as f32) * t) as u8,
            (top.g as f32 + (bot.g as f32 - top.g as f32) * t) as u8,
            (top.b as f32 + (bot.b as f32 - top.b as f32) * t) as u8,
        );
        if let Some(r) = tiny_skia::Rect::from_xywh(0.0, t * h, w, h / bands as f32 + 1.0) {
            pixmap.fill_rect(r, &paint(c), Transform::identity(), None);
        }
    }
    // Sol de dia, Lua à noite (nunca os dois fortes).
    let (sun_v, moon_v, _) = crate::celestial_visibility(d);
    let disc = |pixmap: &mut Pixmap, cx: f32, cy: f32, r: f32, c: Color| {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            pixmap.fill_path(
                &p,
                &paint(c),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    };
    if sun_v > 0.03 {
        // Sol com halo atmosférico em camadas e núcleo quente:
        // brilho espalha e enfraquece, sem disco chapado.
        let (sx, sy) = (w * 0.82, h * (0.30 - 0.16 * d));
        for (r, alpha) in [
            (150.0, 14.0),
            (112.0, 24.0),
            (82.0, 40.0),
            (60.0, 70.0),
            (45.0, 150.0),
        ] {
            disc(
                pixmap,
                sx,
                sy,
                r,
                Color::rgba(255, 216, 130, (alpha * sun_v) as u8),
            );
        }
        disc(
            pixmap,
            sx,
            sy,
            34.0,
            Color::rgba(255, 244, 200, (255.0 * sun_v) as u8),
        );
        disc(
            pixmap,
            sx,
            sy,
            26.0,
            Color::rgba(255, 252, 235, (255.0 * sun_v) as u8),
        );
    }
    if moon_v > 0.03 {
        let a = (moon_v * 255.0) as u8;
        disc(
            pixmap,
            w * 0.84,
            h * 0.16,
            34.0,
            Color::rgba(232, 238, 250, a),
        );
        disc(
            pixmap,
            w * 0.84 + 15.0,
            h * 0.16 - 7.0,
            29.0,
            Color::rgba(top.r, top.g, top.b, a),
        );
    }
    // Nuvens com volume (rodada 35): aglomerado de tufos com
    // base sombreada azul-acinzentada, meio e topo iluminado —
    // sem círculo translúcido de bolha. Derivam inteiras.
    for i in 0..5 {
        let seed = i as f32 * 173.0;
        let cx = ((seed + time * (6.0 + i as f32 * 2.0)) % (w + 420.0)) - 210.0;
        let cy = 58.0 + (i % 3) as f32 * 42.0;
        let s = 0.8 + (i % 3) as f32 * 0.22;
        // Tufos determinísticos por nuvem (dx, dy, r).
        let puffs: [(f32, f32, f32); 9] = [
            (-64.0, 10.0, 26.0),
            (-38.0, -2.0, 34.0),
            (-10.0, -14.0, 40.0),
            (20.0, -10.0, 36.0),
            (48.0, 2.0, 30.0),
            (70.0, 12.0, 22.0),
            (-24.0, 12.0, 30.0),
            (14.0, 14.0, 32.0),
            (42.0, 14.0, 24.0),
        ];
        let base_a = (150.0 + 80.0 * d) as u8;
        // Base sombreada primeiro (um pouco abaixo).
        for (dx, dy, r) in puffs {
            disc(
                pixmap,
                cx + dx * s,
                cy + (dy + 9.0) * s,
                r * s,
                Color::rgba(168, 182, 205, base_a),
            );
        }
        // Corpo e topo iluminado pelo sol.
        for (dx, dy, r) in puffs {
            disc(
                pixmap,
                cx + dx * s,
                cy + dy * s,
                r * s,
                Color::rgba(238, 243, 250, base_a),
            );
        }
        for (dx, dy, r) in puffs.iter().take(5) {
            disc(
                pixmap,
                cx + (dx - 4.0) * s,
                cy + (dy - 8.0) * s,
                r * 0.72 * s,
                Color::rgba(255, 252, 246, base_a),
            );
        }
    }
    // Névoa do horizonte: o fundo desbota para a cor do céu.
    for i in 0..10 {
        let t = i as f32 / 9.0;
        let y = h * (0.52 + 0.20 * t);
        if let Some(r) = tiny_skia::Rect::from_xywh(0.0, y, w, h * 0.022 + 1.0) {
            pixmap.fill_rect(
                r,
                &paint(Color::rgba(bot.r, bot.g, bot.b, (10.0 + 34.0 * t) as u8)),
                Transform::identity(),
                None,
            );
        }
    }
}

/// Monta a malha do cenário a partir do estado vivo do motor:
/// prédios destrutíveis, casa, zonas de terreno (rio/lago só
/// em terreno escavado), rua/calçada/grama.
#[allow(clippy::too_many_arguments)]
fn build_mesh(
    width: f32,
    ground_y: f32,
    time: f32,
    daylight: f32,
    world: Option<&DestructionWorld>,
    house: Option<&HouseSite>,
    environment: Option<&EnvironmentWorld>,
    physics: Option<&PhysicsWorld>,
    vehicle: Option<&Vehicle>,
    props: Option<&PropWorld>,
    physics3d: Option<&Physics3DWorld>,
) -> Mesh {
    let mut m = Mesh { faces: Vec::new() };
    let x0 = -420.0;
    let x1 = width + 420.0;
    // Zonas de água que escavam o terreno (sem asfalto embaixo).
    let mut wet: Vec<(f32, f32, TerrainKind, f32)> = Vec::new();
    if let Some(env) = environment {
        for z in &env.zones {
            if matches!(
                z.kind,
                TerrainKind::River | TerrainKind::Water | TerrainKind::Waterfall
            ) {
                wet.push((z.left(), z.right(), z.kind, z.flow));
            }
        }
    }
    let in_wet = |x: f32| wet.iter().any(|(a, b, _, _)| x >= *a && x <= *b);
    // Cratera escava a rua (rodada 33): segmento de asfalto/
    // grama da frente some onde o buraco abriu — nada de
    // asfalto chapado cobrindo a boca do subsolo.
    let crater_spans: Vec<(f32, f32)> = world
        .map(|w| {
            w.craters
                .iter()
                .map(|c| (c.x - c.radius * 0.92, c.x + c.radius * 0.92))
                .collect()
        })
        .unwrap_or_default();
    let in_crater = |x: f32| crater_spans.iter().any(|(a, b)| x >= *a && x <= *b);

    // Faixas de terreno em z: fundo grama, calçada, rua, frente.
    // Segmentos em x pulam onde há água escavada.
    let seg = 60.0;
    let mut x = x0;
    while x < x1 {
        let cx = x + seg / 2.0;
        if !in_wet(cx) {
            // grama do fundo até a calçada
            m.flat(
                Vec3::new(x, 0.0, -150.0),
                Vec3::new(x + seg, 0.0, -150.0),
                Vec3::new(x + seg, 0.0, -520.0),
                Vec3::new(x, 0.0, -520.0),
                Color::rgb(74, 138, 72),
            );
            // calçada
            m.flat(
                Vec3::new(x, 2.0, -58.0),
                Vec3::new(x + seg, 2.0, -58.0),
                Vec3::new(x + seg, 2.0, -150.0),
                Vec3::new(x, 2.0, -150.0),
                Color::rgb(168, 170, 176),
            );
            // asfalto da rua (só fora da água e da cratera)
            if !in_crater(cx) {
                m.flat(
                    Vec3::new(x, 0.0, 150.0),
                    Vec3::new(x + seg, 0.0, 150.0),
                    Vec3::new(x + seg, 0.0, -58.0),
                    Vec3::new(x, 0.0, -58.0),
                    Color::rgb(52, 54, 62),
                );
            }
            // faixa central tracejada
            if !in_crater(cx) && ((x / seg) as i32).rem_euclid(2) == 0 {
                m.flat(
                    Vec3::new(x + 8.0, 1.2, 52.0),
                    Vec3::new(x + seg - 8.0, 1.2, 52.0),
                    Vec3::new(x + seg - 8.0, 1.2, 40.0),
                    Vec3::new(x + 8.0, 1.2, 40.0),
                    Color::rgb(238, 220, 120),
                );
            }
            // grama da frente (some na boca do buraco)
            if !in_crater(cx) {
                m.flat(
                    Vec3::new(x, 0.0, 330.0),
                    Vec3::new(x + seg, 0.0, 330.0),
                    Vec3::new(x + seg, 0.0, 150.0),
                    Vec3::new(x, 0.0, 150.0),
                    Color::rgb(64, 126, 64),
                );
            }
            // Textura de material (rodada 30): grão do asfalto,
            // junta da calçada e manchas de grama determinísticos.
            let seed = ((x + 420.0) / seg) as u32;
            for k in 0..5 {
                let h1 = seed.wrapping_mul(2654435761).wrapping_add(k * 40503);
                let gx = x + 6.0 + (h1 % 44) as f32;
                let gz = -40.0 + ((h1 >> 8) % 170) as f32;
                let tone = 62 + ((h1 >> 16) % 26) as u8;
                m.flat(
                    Vec3::new(gx, 0.7, gz + 7.0),
                    Vec3::new(gx + 9.0, 0.7, gz + 7.0),
                    Vec3::new(gx + 9.0, 0.7, gz),
                    Vec3::new(gx, 0.7, gz),
                    Color::rgb(tone, tone, tone + 6),
                );
            }
            m.flat(
                Vec3::new(x, 2.7, -104.0),
                Vec3::new(x + seg, 2.7, -104.0),
                Vec3::new(x + seg, 2.7, -108.0),
                Vec3::new(x, 2.7, -108.0),
                Color::rgb(132, 134, 140),
            );
            if seed.is_multiple_of(2) {
                m.flat(
                    Vec3::new(x + 10.0, 0.6, 300.0),
                    Vec3::new(x + seg - 6.0, 0.6, 300.0),
                    Vec3::new(x + seg - 6.0, 0.6, 210.0),
                    Vec3::new(x + 10.0, 0.6, 210.0),
                    Color::rgb(56, 112, 56),
                );
            }
        }
        x += seg;
    }

    // Rio/lago escavado: leito abaixo do nível da rua, margens
    // de terra/pedra, superfície da água com fluxo animado.
    for (a, b, kind, flow) in &wet {
        let (a, b) = (*a, *b);
        let bed = -46.0;
        // margens inclinadas (terra) dos dois lados
        m.quad(
            Vec3::new(a - 46.0, 0.0, 330.0),
            Vec3::new(a, bed, 330.0),
            Vec3::new(a, bed, -520.0),
            Vec3::new(a - 46.0, 0.0, -520.0),
            Color::rgb(112, 86, 58),
        );
        m.quad(
            Vec3::new(b, bed, 330.0),
            Vec3::new(b + 46.0, 0.0, 330.0),
            Vec3::new(b + 46.0, 0.0, -520.0),
            Vec3::new(b, bed, -520.0),
            Color::rgb(112, 86, 58),
        );
        // leito de pedra/terra
        m.flat(
            Vec3::new(a, bed, 330.0),
            Vec3::new(b, bed, 330.0),
            Vec3::new(b, bed, -520.0),
            Vec3::new(a, bed, -520.0),
            Color::rgb(88, 78, 66),
        );
        // superfície da água (translúcida, riscos de correnteza)
        let wy = -16.0 + (time * 1.7).sin() * 1.6;
        m.flat(
            Vec3::new(a + 4.0, wy, 330.0),
            Vec3::new(b - 4.0, wy, 330.0),
            Vec3::new(b - 4.0, wy, -520.0),
            Vec3::new(a + 4.0, wy, -520.0),
            Color::rgba(46, 130, 196, 205),
        );
        let dir = if *flow < 0.0 { -1.0 } else { 1.0 };
        for i in 0..14 {
            let seed = i as f32 * 97.0;
            let span = (b - a - 30.0).max(10.0);
            let fx = a + 15.0 + ((seed + time * flow.abs().max(60.0) * dir).rem_euclid(span));
            let fz = -420.0 + (i as f32 * 61.0) % 680.0;
            m.flat(
                Vec3::new(fx, wy + 1.0, fz + 26.0),
                Vec3::new(fx + 34.0 * dir, wy + 1.0, fz + 26.0),
                Vec3::new(fx + 34.0 * dir, wy + 1.0, fz),
                Vec3::new(fx, wy + 1.0, fz),
                Color::rgba(210, 240, 255, 150),
            );
        }
        // Reflexo na água (rodada 31): brilho do Sol cintilando
        // em riscos curtos que dançam + faixas escuras dos
        // prédios refletidos tremendo na correnteza.
        for i in 0..22 {
            let seed = i as f32 * 61.7;
            let span = (b - a - 40.0).max(10.0);
            let gx = a + 20.0 + ((seed + time * (flow.abs() * 0.7 + 30.0)).rem_euclid(span));
            let gz = -400.0 + (i as f32 * 47.0) % 640.0;
            let tw = 0.5 + 0.5 * (time * 5.0 + seed).sin();
            let gl = 16.0 + 30.0 * tw;
            m.flat(
                Vec3::new(gx, wy + 1.6, gz + 5.0),
                Vec3::new(gx + gl, wy + 1.6, gz + 5.0),
                Vec3::new(gx + gl, wy + 1.6, gz),
                Vec3::new(gx, wy + 1.6, gz),
                Color::rgba(255, 246, 205, (60.0 + 130.0 * tw * daylight) as u8),
            );
        }
        for i in 0..5 {
            let rx = a + 26.0 + i as f32 * ((b - a - 52.0) / 4.0).max(8.0);
            let wob = (time * 2.2 + i as f32 * 1.7).sin() * 5.0;
            m.flat(
                Vec3::new(rx + wob, wy + 1.2, -60.0),
                Vec3::new(rx + 20.0 + wob, wy + 1.2, -60.0),
                Vec3::new(rx + 26.0 - wob, wy + 1.2, -430.0),
                Vec3::new(rx - 6.0 - wob, wy + 1.2, -430.0),
                Color::rgba(24, 44, 78, 86),
            );
        }
        // pedras na margem
        for i in 0..7 {
            let px = if i % 2 == 0 { a - 18.0 } else { b + 18.0 };
            let pz = -380.0 + i as f32 * 105.0;
            m.box3(px, -8.0, pz, 30.0, 22.0, 30.0, Color::rgb(128, 126, 122));
        }
        if *kind == TerrainKind::Waterfall {
            // penhasco no fundo com cortina de água
            let cx = (a + b) / 2.0;
            m.box3(
                cx,
                0.0,
                -470.0,
                b - a + 90.0,
                300.0,
                90.0,
                Color::rgb(104, 98, 92),
            );
            m.flat(
                Vec3::new(cx - (b - a) * 0.32, 292.0, -420.0),
                Vec3::new(cx + (b - a) * 0.32, 292.0, -420.0),
                Vec3::new(cx + (b - a) * 0.32, -14.0, -420.0),
                Vec3::new(cx - (b - a) * 0.32, -14.0, -420.0),
                Color::rgba(170, 220, 250, 185),
            );
        }
    }

    // Prédios destrutíveis ANDAR POR ANDAR (rodada 31): andar
    // destruído some deixando laje exposta, andar ferido
    // encolhe/rachado, inclinação do dano desloca o topo.
    if let Some(world) = world {
        for b in &world.buildings {
            let cx = b.center_x();
            let cz = -392.0;
            m.shadow(cx, cz, b.width * 1.15, 150.0, 64);
            if b.integrity() <= 0.02 {
                // Ruína baixa: resto de parede quebrada no lote.
                m.box3(
                    cx,
                    0.0,
                    cz,
                    b.width * 0.92,
                    26.0,
                    120.0,
                    b.color.darken(0.62),
                );
                m.box_rot(
                    cx - b.width * 0.2,
                    30.0,
                    cz + 30.0,
                    b.width * 0.5,
                    16.0,
                    60.0,
                    0.18,
                    b.color.darken(0.7),
                );
                continue;
            }
            for (fi, floor) in b.floors.iter().enumerate() {
                let y0 = fi as f32 * b.floor_height;
                if floor.integrity <= 0.0 {
                    // Laje exposta só se ainda há andar de pé
                    // acima dela (senão é ruína, não laje voadora).
                    if b.floors[fi + 1..].iter().any(|f| f.integrity > 0.0) {
                        m.box3(
                            cx + b.lean * y0,
                            y0,
                            cz,
                            b.width * 0.96,
                            7.0,
                            126.0,
                            Color::rgb(120, 116, 110),
                        );
                    }
                    continue;
                }
                let hurt = 1.0 - floor.integrity;
                let w = b.width * (1.0 - hurt * 0.16);
                let fx = cx + b.lean * (y0 + b.floor_height * 0.5);
                let col = if hurt > 0.45 {
                    b.color.darken(0.78)
                } else {
                    b.color
                };
                m.box3(fx, y0, cz, w, b.floor_height - 2.0, 130.0, col);
                // Janelas do andar (quebradas quando ferido).
                let cols = ((b.width / 34.0) as i32).clamp(2, 5);
                for c in 0..cols {
                    let wx = fx - w / 2.0 + 16.0 + c as f32 * (w - 32.0) / (cols - 1).max(1) as f32;
                    let wy = y0 + b.floor_height * 0.32;
                    let broken = hurt > 0.4
                        && (b.seed + (fi * 13 + c as usize * 7) as u32).is_multiple_of(2);
                    let lit = ((b.seed.wrapping_add((fi * 31 + c as usize * 17) as u32)) % 3) != 0;
                    let wc = if broken {
                        Color::rgb(26, 28, 36)
                    } else if lit && daylight < 0.62 {
                        Color::rgb(255, 214, 120)
                    } else {
                        Color::rgb(150, 190, 220)
                    };
                    m.flat(
                        Vec3::new(wx - 8.0, wy, cz + 66.0),
                        Vec3::new(wx + 8.0, wy, cz + 66.0),
                        Vec3::new(wx + 8.0, wy + 20.0, cz + 66.0),
                        Vec3::new(wx - 8.0, wy + 20.0, cz + 66.0),
                        wc,
                    );
                    if !broken {
                        // Reflexo diagonal no vidro da janela.
                        m.flat(
                            Vec3::new(wx - 6.0, wy + 18.0, cz + 66.8),
                            Vec3::new(wx + 1.0, wy + 18.0, cz + 66.8),
                            Vec3::new(wx - 3.0, wy + 3.0, cz + 66.8),
                            Vec3::new(wx - 7.0, wy + 3.0, cz + 66.8),
                            Color::rgba(240, 250, 255, 110),
                        );
                    }
                }
                // Rachadura em zigue-zague no andar ferido.
                if hurt > 0.3 {
                    let mut px = fx - w * 0.3;
                    let mut py = y0 + b.floor_height - 4.0;
                    for k in 0..4 {
                        let nx = px + ((k % 2) as f32 - 0.5) * 26.0 + 10.0;
                        let ny = py - b.floor_height / 4.5;
                        m.flat(
                            Vec3::new(px - 2.0, py, cz + 66.5),
                            Vec3::new(px + 2.0, py, cz + 66.5),
                            Vec3::new(nx + 2.0, ny, cz + 66.5),
                            Vec3::new(nx - 2.0, ny, cz + 66.5),
                            Color::rgba(20, 18, 24, 200),
                        );
                        px = nx;
                        py = ny;
                    }
                }
            }
            // Vergalhões tortos no topo danificado.
            if b.integrity() < 0.75 && b.floors.last().map(|f| f.integrity > 0.0).unwrap_or(false) {
                let top = b.height();
                for k in 0..5 {
                    let rx = cx - b.width * 0.36 + k as f32 * b.width * 0.18;
                    m.box_rot(
                        rx,
                        top + 14.0,
                        cz + 30.0,
                        4.0,
                        34.0,
                        4.0,
                        ((k * 37 % 10) as f32 - 5.0) * 0.09,
                        Color::rgb(96, 74, 60),
                    );
                }
            }
        }
        // Escombros 3D (rodada 31): caixas girando no z físico
        // deles, sombra suave, vidro translúcido brilhando.
        for d in &world.debris {
            let cy = ground_y - d.pos.y;
            if cy < -40.0 {
                continue;
            }
            if d.resting {
                m.shadow(d.pos.x, d.z, d.size.x * 1.2, d.size.x, 44);
            }
            let col = if d.glass {
                Color::rgba(175, 222, 252, 190)
            } else {
                d.color
            };
            m.box_rot(
                d.pos.x,
                cy,
                d.z,
                d.size.x,
                d.size.y,
                d.size.x * 0.8,
                -d.angle,
                col,
            );
        }
        // Cratera até o subsolo (rodada 33): buraco de verdade
        // no chão — parede de terra/pedra em estratos descendo,
        // fundo escuro, placas de asfalto quebradas inclinadas
        // na borda e cano rompido atravessando a parede. A
        // profundidade é a mesma da física (pit_depth).
        for c in &world.craters {
            let depth = crate::physics3d::pit_depth(c.depth);
            let r = c.radius;
            let (zc, rz) = (10.0_f32, r * 0.62);
            // Estratos: anéis descendo e estreitando.
            let strata = [
                (1.0_f32, 0.0_f32, Color::rgb(104, 80, 56)),
                (0.86, 0.38, Color::rgb(88, 66, 46)),
                (0.70, 0.68, Color::rgb(70, 54, 40)),
                (0.52, 0.92, Color::rgb(52, 42, 34)),
            ];
            for (wi, w) in strata.windows(2).enumerate() {
                let (g0, d0, col) = w[0];
                let (g1, d1, _) = w[1];
                let (y0, y1) = (-depth * d0 + 1.5, -depth * d1);
                // parede do fundo, da frente e laterais
                m.quad(
                    Vec3::new(c.x - r * g0, y0, zc - rz * g0),
                    Vec3::new(c.x + r * g0, y0, zc - rz * g0),
                    Vec3::new(c.x + r * g1, y1, zc - rz * g1),
                    Vec3::new(c.x - r * g1, y1, zc - rz * g1),
                    col,
                );
                // Parede da frente só no estrato de cima
                // (corte transversal, igual à casa): sem isto
                // ela esconde o fundo do buraco da câmera.
                if wi == 0 {
                    m.quad(
                        Vec3::new(c.x + r * g0, y0, zc + rz * g0),
                        Vec3::new(c.x - r * g0, y0, zc + rz * g0),
                        Vec3::new(c.x - r * g1, y1, zc + rz * g1),
                        Vec3::new(c.x + r * g1, y1, zc + rz * g1),
                        col.darken(0.82),
                    );
                }
                m.quad(
                    Vec3::new(c.x - r * g0, y0, zc + rz * g0),
                    Vec3::new(c.x - r * g0, y0, zc - rz * g0),
                    Vec3::new(c.x - r * g1, y1, zc - rz * g1),
                    Vec3::new(c.x - r * g1, y1, zc + rz * g1),
                    col.darken(0.9),
                );
                m.quad(
                    Vec3::new(c.x + r * g0, y0, zc - rz * g0),
                    Vec3::new(c.x + r * g0, y0, zc + rz * g0),
                    Vec3::new(c.x + r * g1, y1, zc + rz * g1),
                    Vec3::new(c.x + r * g1, y1, zc - rz * g1),
                    col.darken(0.9),
                );
            }
            // Fundo do buraco.
            m.flat(
                Vec3::new(c.x - r * 0.52, -depth, zc + rz * 0.52),
                Vec3::new(c.x + r * 0.52, -depth, zc + rz * 0.52),
                Vec3::new(c.x + r * 0.52, -depth, zc - rz * 0.52),
                Vec3::new(c.x - r * 0.52, -depth, zc - rz * 0.52),
                Color::rgb(40, 32, 26),
            );
            // Placas de asfalto quebradas na borda, inclinadas.
            for (sx, sz, tilt) in [
                (-0.95_f32, 0.55_f32, 0.5_f32),
                (0.9, 0.7, -0.42),
                (-0.55, -0.95, 0.3),
                (0.65, -0.9, -0.55),
            ] {
                m.box_rot(
                    c.x + sx * r,
                    4.0,
                    zc + sz * rz,
                    r * 0.42,
                    7.0,
                    r * 0.30,
                    tilt,
                    Color::rgb(52, 54, 62),
                );
            }
            // Cano rompido atravessando a parede do fundo,
            // ponta quebrada pingando para o buraco.
            let pipe_y = -depth * 0.55;
            m.cylinder_x(
                c.x - r * 0.72,
                pipe_y,
                zc - rz * 0.66,
                r * 0.55,
                11.0,
                Color::rgb(112, 118, 128),
            );
            m.cylinder_x(
                c.x + r * 0.30,
                pipe_y - 7.0,
                zc - rz * 0.66,
                r * 0.34,
                11.0,
                Color::rgb(96, 102, 112),
            );
        }
    }

    // Casa do canteiro como caixa + telhado, altura pelo progresso.
    if let Some(house) = house {
        if house.active {
            let cx = house.center_x;
            let cz = -190.0;
            let wall_h = 60.0 + 130.0 * house.progress.clamp(0.0, 1.0);
            m.shadow(cx, cz, 300.0, 190.0, 80);
            if house.reveal > 0.45 {
                // Corte transversal 3D: sem parede da frente, só
                // fundo e laterais — o interior aparece de verdade.
                m.box3(
                    cx,
                    0.0,
                    cz - 82.0,
                    270.0,
                    wall_h,
                    10.0,
                    Color::rgb(238, 222, 198),
                );
                m.box3(
                    cx - 132.0,
                    0.0,
                    cz,
                    10.0,
                    wall_h,
                    170.0,
                    Color::rgb(226, 206, 178),
                );
                m.box3(
                    cx + 132.0,
                    0.0,
                    cz,
                    10.0,
                    wall_h,
                    170.0,
                    Color::rgb(226, 206, 178),
                );
                // Moldura da porta + porta ABERTA girando para
                // dentro conforme o reveal: entra-se pela porta.
                m.box3(
                    cx - 34.0,
                    0.0,
                    cz + 84.0,
                    8.0,
                    104.0,
                    8.0,
                    Color::rgb(120, 84, 52),
                );
                m.box3(
                    cx + 34.0,
                    0.0,
                    cz + 84.0,
                    8.0,
                    104.0,
                    8.0,
                    Color::rgb(120, 84, 52),
                );
                m.box3(
                    cx,
                    100.0,
                    cz + 84.0,
                    76.0,
                    10.0,
                    8.0,
                    Color::rgb(120, 84, 52),
                );
                let swing = house.reveal.clamp(0.0, 1.0) * 1.9;
                let (dx, dz) = (swing.cos() * 30.0, -swing.sin() * 30.0);
                m.box_rot(
                    cx - 30.0 + dx,
                    50.0,
                    cz + 84.0 + dz,
                    60.0,
                    100.0,
                    5.0,
                    0.0,
                    Color::rgb(96, 62, 40),
                );
                m.box3(
                    cx - 30.0 + dx * 1.8,
                    52.0,
                    cz + 84.0 + dz * 1.8,
                    7.0,
                    7.0,
                    7.0,
                    Color::rgb(232, 196, 96),
                );
                // Janela com cortina na parede do fundo.
                m.flat(
                    Vec3::new(cx - 108.0, 84.0, cz - 76.0),
                    Vec3::new(cx - 52.0, 84.0, cz - 76.0),
                    Vec3::new(cx - 52.0, 140.0, cz - 76.0),
                    Vec3::new(cx - 108.0, 140.0, cz - 76.0),
                    Color::rgb(168, 212, 240),
                );
                m.flat(
                    Vec3::new(cx - 108.0, 84.0, cz - 75.0),
                    Vec3::new(cx - 92.0, 84.0, cz - 75.0),
                    Vec3::new(cx - 92.0, 140.0, cz - 75.0),
                    Vec3::new(cx - 108.0, 140.0, cz - 75.0),
                    Color::rgba(220, 120, 110, 220),
                );
            } else {
                m.box3(cx, 0.0, cz, 270.0, wall_h, 170.0, Color::rgb(232, 214, 188));
            }
            if house.progress > 0.55 {
                m.roof(cx, wall_h, cz, 300.0, 86.0, 200.0, Color::rgb(168, 74, 52));
            }
            // porta e janelas na frente (some no corte)
            if house.reveal <= 0.45 {
                m.flat(
                    Vec3::new(cx - 24.0, 0.0, cz + 86.0),
                    Vec3::new(cx + 24.0, 0.0, cz + 86.0),
                    Vec3::new(cx + 24.0, 92.0, cz + 86.0),
                    Vec3::new(cx - 24.0, 92.0, cz + 86.0),
                    Color::rgb(96, 62, 40),
                );
                for dx in [-88.0, 88.0] {
                    m.flat(
                        Vec3::new(cx + dx - 26.0, 74.0, cz + 86.0),
                        Vec3::new(cx + dx + 26.0, 74.0, cz + 86.0),
                        Vec3::new(cx + dx + 26.0, 128.0, cz + 86.0),
                        Vec3::new(cx + dx - 26.0, 128.0, cz + 86.0),
                        Color::rgb(160, 205, 235),
                    );
                }
            }
        }
    }

    // Interior 3D da casa (reveal): paredes laterais/fundo,
    // piso de madeira, sofá, TV, mesa e luminária com volume.
    if let Some(house) = house {
        if house.active && house.reveal > 0.45 {
            let cx = house.center_x;
            let cz = -190.0;
            let wall_h = 60.0 + 130.0 * house.progress.clamp(0.0, 1.0);
            m.flat(
                Vec3::new(cx - 135.0, 3.0, cz + 85.0),
                Vec3::new(cx + 135.0, 3.0, cz + 85.0),
                Vec3::new(cx + 135.0, 3.0, cz - 85.0),
                Vec3::new(cx - 135.0, 3.0, cz - 85.0),
                Color::rgb(150, 108, 70),
            );
            for k in 0..6 {
                let fx = cx - 135.0 + k as f32 * 45.0;
                m.flat(
                    Vec3::new(fx, 3.6, cz + 85.0),
                    Vec3::new(fx + 3.0, 3.6, cz + 85.0),
                    Vec3::new(fx + 3.0, 3.6, cz - 85.0),
                    Vec3::new(fx, 3.6, cz - 85.0),
                    Color::rgb(126, 88, 56),
                );
            }
            // sofá com encosto e braços
            m.box3(
                cx - 62.0,
                4.0,
                cz + 18.0,
                118.0,
                34.0,
                52.0,
                Color::rgb(62, 96, 150),
            );
            m.box3(
                cx - 62.0,
                34.0,
                cz - 4.0,
                118.0,
                52.0,
                16.0,
                Color::rgb(54, 84, 134),
            );
            m.box3(
                cx - 126.0,
                4.0,
                cz + 18.0,
                16.0,
                58.0,
                52.0,
                Color::rgb(54, 84, 134),
            );
            m.box3(
                cx + 2.0,
                4.0,
                cz + 18.0,
                16.0,
                58.0,
                52.0,
                Color::rgb(54, 84, 134),
            );
            // TV na parede do fundo + rack
            m.box3(
                cx + 74.0,
                4.0,
                cz - 58.0,
                92.0,
                30.0,
                26.0,
                Color::rgb(96, 68, 46),
            );
            m.box3(
                cx + 74.0,
                52.0,
                cz - 66.0,
                104.0,
                62.0,
                8.0,
                Color::rgb(22, 26, 36),
            );
            m.flat(
                Vec3::new(cx + 28.0, 58.0, cz - 61.0),
                Vec3::new(cx + 120.0, 58.0, cz - 61.0),
                Vec3::new(cx + 120.0, 108.0, cz - 61.0),
                Vec3::new(cx + 28.0, 108.0, cz - 61.0),
                Color::rgb(90, 170, 230),
            );
            // mesa de centro + luminária acesa
            m.box3(
                cx - 58.0,
                4.0,
                cz + 58.0,
                76.0,
                26.0,
                34.0,
                Color::rgb(120, 84, 54),
            );
            m.cylinder_y(
                cx + 118.0,
                4.0,
                cz + 34.0,
                5.0,
                92.0,
                Color::rgb(70, 70, 78),
            );
            m.cylinder_y(
                cx + 118.0,
                92.0,
                cz + 34.0,
                24.0,
                30.0,
                Color::rgb(255, 214, 130),
            );
            // Tapete, quadro, vigas do teto e cozinha completa.
            m.flat(
                Vec3::new(cx - 110.0, 4.4, cz + 78.0),
                Vec3::new(cx + 30.0, 4.4, cz + 78.0),
                Vec3::new(cx + 30.0, 4.4, cz + 6.0),
                Vec3::new(cx - 110.0, 4.4, cz + 6.0),
                Color::rgb(156, 62, 66),
            );
            m.flat(
                Vec3::new(cx - 96.0, 5.0, cz + 68.0),
                Vec3::new(cx + 16.0, 5.0, cz + 68.0),
                Vec3::new(cx + 16.0, 5.0, cz + 16.0),
                Vec3::new(cx - 96.0, 5.0, cz + 16.0),
                Color::rgb(190, 92, 84),
            );
            m.box3(
                cx - 20.0,
                96.0,
                cz - 74.0,
                64.0,
                48.0,
                5.0,
                Color::rgb(80, 56, 34),
            );
            m.flat(
                Vec3::new(cx - 46.0, 102.0, cz - 71.0),
                Vec3::new(cx + 6.0, 102.0, cz - 71.0),
                Vec3::new(cx + 6.0, 138.0, cz - 71.0),
                Vec3::new(cx - 46.0, 138.0, cz - 71.0),
                Color::rgb(120, 190, 150),
            );
            for k in 0..4 {
                m.box3(
                    cx,
                    wall_h - 8.0,
                    cz - 60.0 + k as f32 * 42.0,
                    262.0,
                    10.0,
                    12.0,
                    Color::rgb(122, 88, 56),
                );
            }
            // Cozinha: bancada, geladeira, fogão com panela.
            m.box3(
                cx + 104.0,
                4.0,
                cz - 30.0,
                52.0,
                62.0,
                92.0,
                Color::rgb(214, 218, 224),
            );
            m.box3(
                cx + 104.0,
                66.0,
                cz - 30.0,
                56.0,
                6.0,
                96.0,
                Color::rgb(70, 72, 80),
            );
            m.box3(
                cx + 112.0,
                4.0,
                cz + 52.0,
                40.0,
                128.0,
                44.0,
                Color::rgb(228, 232, 238),
            );
            m.cylinder_y(
                cx + 100.0,
                72.0,
                cz - 52.0,
                13.0,
                14.0,
                Color::rgb(150, 154, 164),
            );
            // TV acesa de verdade: tela animada maior e brilhante.
            let tv = 0.5 + 0.5 * (time * 2.4).sin();
            m.flat(
                Vec3::new(cx + 30.0, 60.0, cz - 60.4),
                Vec3::new(cx + 118.0, 60.0, cz - 60.4),
                Vec3::new(cx + 118.0, 106.0, cz - 60.4),
                Vec3::new(cx + 30.0, 106.0, cz - 60.4),
                Color::rgb((70.0 + 60.0 * tv) as u8, (170.0 + 50.0 * tv) as u8, 245),
            );
            m.flat(
                Vec3::new(cx + 38.0, 92.0, cz - 60.0),
                Vec3::new(cx + 74.0, 92.0, cz - 60.0),
                Vec3::new(cx + 60.0, 66.0, cz - 60.0),
                Vec3::new(cx + 34.0, 66.0, cz - 60.0),
                Color::rgba(255, 255, 255, 120),
            );
            // Brilho quente da luminária no piso/parede.
            m.flat(
                Vec3::new(cx + 66.0, 4.8, cz + 74.0),
                Vec3::new(cx + 132.0, 4.8, cz + 74.0),
                Vec3::new(cx + 132.0, 4.8, cz - 2.0),
                Vec3::new(cx + 66.0, 4.8, cz - 2.0),
                Color::rgba(255, 222, 150, 52),
            );
        }
    }

    // Objetos físicos em 3D (rodada 30): caixa/barril/bola/
    // tábua com volume, girando pela física, sombra no chão.
    if let Some(physics) = physics {
        for b in &physics.bodies {
            let cx = b.pos.x;
            let cy = ground_y - b.pos.y;
            let cz = 18.0;
            let (w, h) = (b.half.x * 2.0, b.half.y * 2.0);
            m.shadow(cx, cz, w * 1.1, 54.0, 66);
            match b.kind {
                BodyKind::Crate => {
                    let wood = Color::rgb(168, 124, 74);
                    m.box_rot(cx, cy, cz, w, h, 56.0, -b.angle, wood);
                    // ripas da caixa na frente
                    for k in -1..=1 {
                        m.box_rot(
                            cx,
                            cy + k as f32 * h * 0.3,
                            cz + 29.0,
                            w * 0.96,
                            7.0,
                            2.0,
                            -b.angle,
                            wood.darken(0.72),
                        );
                    }
                    m.box_rot(
                        cx,
                        cy,
                        cz + 29.0,
                        w * 1.25,
                        8.0,
                        2.0,
                        -b.angle + 0.72,
                        wood.darken(0.8),
                    );
                }
                BodyKind::Barrel => {
                    let body = if b.variant % 3 == 0 {
                        Color::rgb(188, 52, 44)
                    } else {
                        Color::rgb(66, 96, 140)
                    };
                    m.cylinder_y(cx, cy - h / 2.0, cz, w / 2.0, h, body);
                    for k in 0..3 {
                        m.cylinder_y(
                            cx,
                            cy - h / 2.0 + 8.0 + k as f32 * (h - 18.0) / 2.0,
                            cz,
                            w / 2.0 + 2.0,
                            6.0,
                            body.darken(0.7),
                        );
                    }
                }
                BodyKind::Ball => {
                    let c = [
                        Color::rgb(228, 84, 60),
                        Color::rgb(64, 140, 230),
                        Color::rgb(240, 190, 60),
                    ][(b.variant % 3) as usize];
                    m.sphere(cx, cy, cz, w / 2.0, c, b.angle);
                }
                BodyKind::Plank => {
                    m.box_rot(cx, cy, cz, w, h, 30.0, -b.angle, Color::rgb(176, 138, 88));
                }
            }
            if b.integrity < 0.55 {
                m.box_rot(
                    cx,
                    cy,
                    cz + 30.0,
                    w * 0.7,
                    4.0,
                    2.0,
                    -b.angle + 0.5,
                    Color::rgb(40, 30, 22),
                );
            }
        }
    }

    // Carro dirigível em 3D: carroceria, cabine de vidro,
    // rodas com raios girando, farol/freio, porta, amassado.
    if let Some(v) = vehicle {
        if v.active {
            let s = v.scale;
            let cz = 58.0;
            let base = v.y_off + v.susp_y.abs() * 0.4;
            let paint_c = Color::rgb(196, 44, 52).darken(1.0 - v.dent * 0.25);
            m.shadow(v.x, cz, 360.0 * s, 120.0, 86);
            // carroceria inferior + capô inclinado para a frente
            m.box3(
                v.x,
                base + 30.0 * s,
                cz,
                338.0 * s,
                52.0 * s,
                118.0 * s,
                paint_c,
            );
            m.box_rot(
                v.x + v.facing * 128.0 * s,
                base + 86.0 * s,
                cz,
                96.0 * s,
                22.0 * s,
                112.0 * s,
                -v.facing * 0.16,
                paint_c.lighten(0.08),
            );
            // cabine de vidro + teto
            let glass = Color::rgba(150, 205, 240, if v.glass > 0.4 { 96 } else { 70 });
            m.box3(
                v.x - v.facing * 14.0 * s,
                base + 82.0 * s,
                cz,
                176.0 * s,
                54.0 * s,
                108.0 * s,
                glass,
            );
            m.box3(
                v.x - v.facing * 14.0 * s,
                base + 134.0 * s,
                cz,
                188.0 * s,
                12.0 * s,
                114.0 * s,
                paint_c,
            );
            // coluna central e maçaneta
            m.box3(
                v.x - v.facing * 14.0 * s,
                base + 82.0 * s,
                cz + 55.0 * s,
                12.0 * s,
                54.0 * s,
                4.0,
                paint_c.darken(0.8),
            );
            // rodas dianteira/traseira nos dois lados
            for dx in [-112.0, 112.0] {
                for dz in [-52.0, 52.0] {
                    m.wheel(
                        v.x + dx * s,
                        base + 34.0 * s,
                        cz + dz * s,
                        34.0 * s,
                        24.0 * s,
                        -v.wheel_angle,
                    );
                }
            }
            // farol aceso e luz de freio
            let front_x = v.x + v.facing * 170.0 * s;
            let back_x = v.x - v.facing * 170.0 * s;
            if v.headlights {
                m.box3(
                    front_x,
                    base + 58.0 * s,
                    cz + 34.0 * s,
                    8.0,
                    18.0 * s,
                    34.0 * s,
                    Color::rgb(255, 236, 160),
                );
                m.flat(
                    Vec3::new(front_x, 2.0, cz + 66.0),
                    Vec3::new(front_x + v.facing * 190.0 * s, 2.0, cz + 96.0),
                    Vec3::new(front_x + v.facing * 190.0 * s, 2.0, cz - 10.0),
                    Vec3::new(front_x, 2.0, cz + 4.0),
                    Color::rgba(255, 240, 180, 52),
                );
            }
            let brake = if v.braking {
                Color::rgb(255, 40, 40)
            } else {
                Color::rgb(150, 36, 36)
            };
            m.box3(
                back_x,
                base + 58.0 * s,
                cz + 34.0 * s,
                8.0,
                16.0 * s,
                32.0 * s,
                brake,
            );
            // porta aberta girando para fora
            if v.door_open > 0.05 {
                let hx = v.x + v.facing * 58.0 * s;
                m.box_rot(
                    hx - v.facing * 40.0 * s * (1.0 - v.door_open * 0.4),
                    base + 66.0 * s,
                    cz + 60.0 * s + v.door_open * 34.0,
                    84.0 * s,
                    66.0 * s,
                    5.0,
                    v.facing * v.door_open * 0.12,
                    paint_c.darken(0.9),
                );
            }
            // marcas de pneu no asfalto
            for (mx, strength) in &v.skid_marks {
                m.flat(
                    Vec3::new(mx - 14.0, 1.4, cz + 66.0),
                    Vec3::new(mx + 14.0, 1.4, cz + 66.0),
                    Vec3::new(mx + 14.0, 1.4, cz + 44.0),
                    Vec3::new(mx - 14.0, 1.4, cz + 44.0),
                    Color::rgba(16, 16, 20, (strength * 150.0) as u8),
                );
            }
        }
    }

    // Props de rua em 3D: poste, semáforo, placa, hidrante,
    // lixeira e árvore com volume, inclinação do dano.
    if let Some(props) = props {
        for pr in &props.props {
            let cz = -104.0;
            let lean = pr.angle.sin() * pr.kind.height() * 0.55;
            let top_x = pr.x + lean;
            m.shadow(pr.x, cz, 70.0, 54.0, 56);
            match pr.kind {
                StreetObjectKind::StreetLamp => {
                    m.cylinder_y(pr.x, 0.0, cz, 7.0, 286.0, Color::rgb(74, 78, 88));
                    m.box_rot(
                        top_x + pr.dir * 44.0,
                        292.0,
                        cz,
                        96.0,
                        9.0,
                        9.0,
                        pr.angle * 0.4,
                        Color::rgb(74, 78, 88),
                    );
                    let lit = pr.lamp_lit(time);
                    m.box3(
                        top_x + pr.dir * 92.0,
                        276.0,
                        cz,
                        34.0,
                        16.0,
                        24.0,
                        if lit {
                            Color::rgb(255, 226, 150)
                        } else {
                            Color::rgb(120, 124, 132)
                        },
                    );
                    if lit {
                        m.flat(
                            Vec3::new(top_x + pr.dir * 92.0 - 70.0, 2.6, cz + 90.0),
                            Vec3::new(top_x + pr.dir * 92.0 + 70.0, 2.6, cz + 90.0),
                            Vec3::new(top_x + pr.dir * 92.0 + 70.0, 2.6, cz - 30.0),
                            Vec3::new(top_x + pr.dir * 92.0 - 70.0, 2.6, cz - 30.0),
                            Color::rgba(255, 236, 170, 44),
                        );
                    }
                }
                StreetObjectKind::TrafficLight => {
                    m.cylinder_y(pr.x, 0.0, cz, 7.0, 238.0, Color::rgb(56, 58, 64));
                    m.box3(top_x, 150.0, cz, 42.0, 108.0, 34.0, Color::rgb(34, 36, 42));
                    let st = pr.traffic_state();
                    for (i, (on, c)) in [
                        (st == TrafficState::Red, Color::rgb(255, 52, 44)),
                        (st == TrafficState::Yellow, Color::rgb(255, 196, 44)),
                        (st == TrafficState::Green, Color::rgb(52, 220, 96)),
                    ]
                    .iter()
                    .enumerate()
                    {
                        let cy = 232.0 - i as f32 * 34.0;
                        m.cylinder_y(
                            top_x,
                            cy - 11.0,
                            cz + 18.0,
                            11.0,
                            22.0,
                            if *on { *c } else { c.darken(0.28) },
                        );
                    }
                }
                StreetObjectKind::Sign => {
                    m.cylinder_y(pr.x, 0.0, cz, 6.0, 150.0, Color::rgb(120, 124, 132));
                    m.box_rot(
                        top_x,
                        168.0,
                        cz,
                        62.0,
                        62.0,
                        6.0,
                        0.785 + pr.spin * 0.2,
                        Color::rgb(204, 40, 40),
                    );
                    m.box3(
                        top_x,
                        158.0,
                        cz + 4.0,
                        40.0,
                        12.0,
                        3.0,
                        Color::rgb(245, 245, 245),
                    );
                }
                StreetObjectKind::Hydrant => {
                    let red = Color::rgb(206, 48, 42);
                    m.cylinder_y(pr.x, 0.0, cz, 24.0, 58.0, red);
                    m.sphere(pr.x, 62.0, cz, 20.0, red.lighten(0.1), 0.0);
                    m.cylinder_y(pr.x + pr.dir * 26.0, 30.0, cz, 10.0, 20.0, red.darken(0.8));
                }
                StreetObjectKind::TrashCan => {
                    m.cylinder_y(pr.x, 0.0, cz, 30.0, 84.0, Color::rgb(88, 110, 96));
                    m.cylinder_y(pr.x, 84.0, cz, 33.0, 9.0, Color::rgb(66, 86, 74));
                    if pr.spill > 0.05 {
                        for k in 0..4 {
                            m.sphere(
                                pr.x + (k as f32 - 1.5) * 26.0,
                                9.0,
                                cz + 42.0,
                                10.0,
                                Color::rgb(210, 204, 188),
                                k as f32,
                            );
                        }
                    }
                }
                StreetObjectKind::Tree => {
                    m.cylinder_y(pr.x, 0.0, cz, 15.0, 150.0, Color::rgb(102, 72, 44));
                    m.sphere(
                        top_x,
                        216.0,
                        cz,
                        86.0,
                        Color::rgb(54, 128, 62),
                        pr.seed as f32,
                    );
                    m.sphere(
                        top_x - 52.0,
                        176.0,
                        cz + 18.0,
                        54.0,
                        Color::rgb(66, 144, 70),
                        1.0,
                    );
                    m.sphere(
                        top_x + 54.0,
                        182.0,
                        cz - 14.0,
                        58.0,
                        Color::rgb(48, 116, 56),
                        2.0,
                    );
                }
            }
        }
    }

    // Corpos da física 3D (rodada 30): posição/velocidade Vec3,
    // caindo/quicando/rolando em profundidade de verdade.
    if let Some(p3) = physics3d {
        for b in &p3.bodies {
            m.shadow(b.pos.x, b.pos.z, b.radius * 2.1, b.radius * 1.7, 72);
            match b.kind {
                Body3DKind::Ball => m.sphere(b.pos.x, b.pos.y, b.pos.z, b.radius, b.color, b.spin),
                Body3DKind::Crate => {
                    m.box_rot(
                        b.pos.x,
                        b.pos.y,
                        b.pos.z,
                        b.radius * 2.0,
                        b.radius * 2.0,
                        b.radius * 1.7,
                        b.spin * 0.6,
                        b.color,
                    );
                    m.box_rot(
                        b.pos.x,
                        b.pos.y,
                        b.pos.z + b.radius * 0.87,
                        b.radius * 2.4,
                        8.0,
                        2.0,
                        b.spin * 0.6 + 0.72,
                        b.color.darken(0.75),
                    );
                }
                Body3DKind::Barrel => {
                    m.cylinder_y(
                        b.pos.x,
                        b.pos.y - b.radius,
                        b.pos.z,
                        b.radius * 0.82,
                        b.radius * 2.0,
                        b.color,
                    );
                    m.cylinder_y(
                        b.pos.x,
                        b.pos.y - 4.0,
                        b.pos.z,
                        b.radius * 0.86,
                        7.0,
                        b.color.darken(0.7),
                    );
                }
            }
        }
    }

    // Árvores com volume (tronco + copa em caixas empilhadas).
    for i in 0..6 {
        let tx = -240.0 + i as f32 * 310.0 + ((i * 53) % 70) as f32;
        if in_wet(tx) {
            continue;
        }
        if let Some(h) = house {
            if h.active && (tx - h.center_x).abs() < 230.0 {
                continue;
            }
        }
        let tz = -170.0 - (i % 2) as f32 * 60.0;
        m.shadow(tx, tz, 90.0, 70.0, 60);
        // Tronco afunilando + galhos; copa em aglomerado de
        // volumes verdes variados (rodada 35), não cubo único.
        m.box3(tx, 0.0, tz, 22.0, 52.0, 22.0, Color::rgb(96, 66, 40));
        m.box3(tx, 48.0, tz, 15.0, 52.0, 15.0, Color::rgb(106, 74, 46));
        m.box_rot(
            tx - 26.0,
            104.0,
            tz,
            52.0,
            10.0,
            10.0,
            0.7,
            Color::rgb(100, 70, 44),
        );
        m.box_rot(
            tx + 26.0,
            108.0,
            tz,
            52.0,
            10.0,
            10.0,
            -0.7,
            Color::rgb(100, 70, 44),
        );
        type FoliageBlob = (f32, f32, f32, f32, (u8, u8, u8));
        let blobs: [FoliageBlob; 8] = [
            (0.0, 118.0, 0.0, 62.0, (48, 116, 54)),
            (-40.0, 104.0, 8.0, 44.0, (58, 130, 60)),
            (40.0, 106.0, -6.0, 46.0, (54, 124, 56)),
            (-18.0, 146.0, -10.0, 48.0, (66, 142, 66)),
            (22.0, 150.0, 10.0, 44.0, (72, 150, 70)),
            (0.0, 172.0, 0.0, 40.0, (80, 158, 76)),
            (-34.0, 130.0, 22.0, 36.0, (62, 136, 62)),
            (36.0, 132.0, 20.0, 36.0, (68, 146, 68)),
        ];
        for (bx, by, bz, bs, (r, g, b)) in blobs {
            m.box3(tx + bx, by, tz + bz, bs, bs * 0.82, bs, Color::rgb(r, g, b));
        }
    }
    m
}

/// Desenha o cenário 3D e devolve a câmera para projetar os
/// personagens anime 2D (billboards) na escala certa.
#[allow(clippy::too_many_arguments)]
pub fn draw_scene3d(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    orbit: f32,
    pan_x: f32,
    daylight: f32,
    world: Option<&DestructionWorld>,
    house: Option<&HouseSite>,
    environment: Option<&EnvironmentWorld>,
    physics: Option<&PhysicsWorld>,
    vehicle: Option<&Vehicle>,
    props: Option<&PropWorld>,
    physics3d: Option<&Physics3DWorld>,
) -> Camera3D {
    draw_sky3d(pixmap, width, height, daylight, time);
    let mut cam = Camera3D::new(width, height, ground_y, orbit, pan_x);
    if let Some(h) = house {
        if h.active && h.reveal > 0.03 {
            cam = cam.toward_interior(h.center_x, h.reveal);
        }
    }
    let mesh = build_mesh(
        width,
        ground_y,
        time,
        daylight,
        world,
        house,
        environment,
        physics,
        vehicle,
        props,
        physics3d,
    );
    // Painter: longe primeiro.
    let mut faces: Vec<(f32, &Face)> = mesh
        .faces
        .iter()
        .map(|f| {
            let c = Vec3::new(
                (f.pts[0].x + f.pts[2].x) / 2.0,
                (f.pts[0].y + f.pts[2].y) / 2.0,
                (f.pts[0].z + f.pts[2].z) / 2.0,
            );
            (dot(sub(c, cam.eye), cam.fwd), f)
        })
        .collect();
    faces.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, f) in faces {
        let mut pts = [Vec2::ZERO; 4];
        let mut ok = true;
        for (i, p) in f.pts.iter().enumerate() {
            match cam.project(*p) {
                Some((s, _, _)) => pts[i] = s,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].x, pts[0].y);
        for p in &pts[1..] {
            pb.line_to(p.x, p.y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let c = if f.flat && f.color.a < 255 {
                f.color
            } else {
                shade(f.color, &f.pts, daylight)
            };
            pixmap.fill_path(
                &path,
                &paint(c),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            if !f.flat {
                let edge = Color::rgba(18, 20, 30, 90);
                pixmap.stroke_path(
                    &path,
                    &paint(edge),
                    &Stroke {
                        width: 1.1,
                        ..Stroke::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    cam
}

/// Limites da cabine do carro no mundo (x0, x1, y0, y1, z da
/// face do vidro voltada à câmera). O assento do motorista
/// fica DENTRO dela (rodada 31, teste prova).
pub fn cabin_bounds(v: &Vehicle) -> (f32, f32, f32, f32, f32) {
    let s = v.scale;
    let cx = v.x - v.facing * 14.0 * s;
    let base = v.y_off + v.susp_y.abs() * 0.4;
    (
        cx - 88.0 * s,
        cx + 88.0 * s,
        base + 82.0 * s,
        base + 136.0 * s,
        58.0 + 54.0 * s,
    )
}

/// Âncora de tela dos pés do motorista: projeção do centro
/// da cabine, para o billboard cair DENTRO do vidro em
/// qualquer órbita (parallax não descola mais).
pub fn driver_anchor(cam: &Camera3D, v: &Vehicle) -> Vec2 {
    let cx = v.x - v.facing * 45.0 * v.scale;
    cam.project(Vec3::new(cx, -6.0, 88.0))
        .map(|(p, _, _)| p)
        .unwrap_or(Vec2::ZERO)
}

/// Vidro da cabine POR CIMA do motorista (rodada 31): ele é
/// desenhado dentro do carro e esta camada fecha o vidro
/// translúcido com reflexo diagonal, colunas, volante e a
/// porta cobrindo as pernas — motorista atrás do vidro.
pub fn draw_vehicle_glass_front(pixmap: &mut Pixmap, cam: &Camera3D, v: &Vehicle, time: f32) {
    if !v.active || (v.driver.is_none() && v.passenger.is_none()) {
        return;
    }
    let s = v.scale;
    let base = v.y_off + v.susp_y.abs() * 0.4;
    let (x0, x1, y0, y1, zf) = cabin_bounds(v);
    let mut m = Mesh { faces: Vec::new() };
    // Face lateral do vidro (voltada à câmera) translúcida.
    m.flat(
        Vec3::new(x0, y0, zf),
        Vec3::new(x1, y0, zf),
        Vec3::new(x1, y1, zf),
        Vec3::new(x0, y1, zf),
        Color::rgba(158, 212, 245, if v.glass > 0.4 { 74 } else { 52 }),
    );
    // Reflexo diagonal do céu no vidro, deslizando devagar.
    let slide = ((time * 14.0) % 90.0) - 45.0;
    for k in 0..2 {
        let rx = x0 + 30.0 * s + k as f32 * 78.0 * s + slide * s;
        m.flat(
            Vec3::new(rx, y1 - 4.0 * s, zf + 1.2),
            Vec3::new(rx + 20.0 * s, y1 - 4.0 * s, zf + 1.2),
            Vec3::new(rx - 12.0 * s, y0 + 6.0 * s, zf + 1.2),
            Vec3::new(rx - 32.0 * s, y0 + 6.0 * s, zf + 1.2),
            Color::rgba(245, 252, 255, 96),
        );
    }
    // Colunas e teto fechando a cabine sobre o motorista.
    let paint_c = Color::rgb(196, 44, 52).darken(1.0 - v.dent * 0.25);
    m.box3(
        x0 + 5.0 * s,
        y0,
        zf - 4.0,
        11.0 * s,
        (y1 - y0) + 8.0 * s,
        9.0,
        paint_c.darken(0.85),
    );
    m.box3(
        x1 - 5.0 * s,
        y0,
        zf - 4.0,
        11.0 * s,
        (y1 - y0) + 8.0 * s,
        9.0,
        paint_c.darken(0.85),
    );
    m.box3(
        (x0 + x1) / 2.0,
        y1,
        zf - 4.0,
        (x1 - x0) + 10.0 * s,
        11.0 * s,
        10.0,
        paint_c,
    );
    // Porta lateral cobrindo pernas/quadril de quem senta.
    m.box3(
        v.x - v.facing * 6.0 * s,
        base + 26.0 * s,
        zf - 2.0,
        196.0 * s,
        58.0 * s,
        7.0,
        paint_c,
    );
    m.box3(
        v.x + v.facing * 44.0 * s,
        base + 72.0 * s,
        zf + 2.0,
        30.0 * s,
        6.0 * s,
        4.0,
        paint_c.darken(0.7),
    );
    // Volante na frente do motorista, girando com a direção.
    let wx = v.x + v.facing * 84.0 * s;
    let wy = base + 96.0 * s;
    m.cylinder_y(
        wx,
        wy - 20.0 * s,
        zf - 16.0,
        20.0 * s,
        5.0,
        Color::rgb(30, 30, 38),
    );
    m.box_rot(
        wx,
        wy - 17.0 * s,
        zf - 13.0,
        38.0 * s,
        6.0 * s,
        4.0,
        (time * 0.9).sin() * 0.35,
        Color::rgb(52, 52, 62),
    );
    // Pinta a malha do overlay projetada (painter simples).
    for f in &m.faces {
        let mut pts = [Vec2::ZERO; 4];
        let mut ok = true;
        for (i, p) in f.pts.iter().enumerate() {
            match cam.project(*p) {
                Some((sp, _, _)) => pts[i] = sp,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].x, pts[0].y);
        for p in &pts[1..] {
            pb.line_to(p.x, p.y);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let c = if f.color.a < 255 {
                f.color
            } else {
                shade(f.color, &f.pts, 0.85)
            };
            pixmap.fill_path(
                &path,
                &paint(c),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
}

/// Plano z do personagem entrando na casa (rodada 33): em vez
/// do corte binário antigo (dentro/fora pulando de plano e
/// saindo do quadro), o z desliza suave do plano de rua para
/// o plano do interior conforme ele se aproxima da casa e o
/// reveal abre. Longe da casa ou reveal fechado: plano normal.
pub fn actor_z_in_house(house: Option<&HouseSite>, actor_x: f32, street_z: f32) -> f32 {
    let Some(h) = house else {
        return street_z;
    };
    if !h.active || h.reveal <= 0.03 {
        return street_z;
    }
    let dist = (actor_x - h.center_x).abs();
    // 1 colado na casa, 0 a partir de 300px dela.
    let near = ((300.0 - dist) / 190.0).clamp(0.0, 1.0);
    let near = near * near * (3.0 - 2.0 * near);
    let reveal = h.reveal.clamp(0.0, 1.0);
    let reveal = reveal * reveal * (3.0 - 2.0 * reveal);
    let t = near * reveal;
    street_z + (-165.0 - street_z) * t
}

/// Escala do billboard do personagem no plano z dele, relativa
/// ao plano histórico z=0 (1,0 = tamanho de sempre).
pub fn billboard_scale(cam: &Camera3D, x: f32, z: f32) -> (Vec2, f32) {
    let feet = cam
        .project(Vec3::new(x, 0.0, z))
        .map(|(s, _, _)| s)
        .unwrap_or(Vec2::ZERO);
    let s_here = cam
        .project(Vec3::new(x, 0.0, z))
        .map(|(_, s, _)| s)
        .unwrap_or(1.0);
    let s_ref = cam
        .project(Vec3::new(x, 0.0, 0.0))
        .map(|(_, s, _)| s)
        .unwrap_or(1.0);
    (feet, (s_here / s_ref.max(1e-6)).clamp(0.35, 1.9))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projecao_perspectiva_real_fundo_menor_frente_maior() {
        let cam = Camera3D::new(1280.0, 720.0, 576.0, 0.0, 0.0);
        let (_, s_back, _) = cam.project(Vec3::new(640.0, 0.0, -400.0)).unwrap();
        let (_, s_mid, _) = cam.project(Vec3::new(640.0, 0.0, 0.0)).unwrap();
        let (_, s_front, _) = cam.project(Vec3::new(640.0, 0.0, 240.0)).unwrap();
        assert!(
            s_back < s_mid && s_mid < s_front,
            "perspectiva: {s_back} {s_mid} {s_front}"
        );
        // Altura sobe na tela.
        let (ground, _, _) = cam.project(Vec3::new(640.0, 0.0, 0.0)).unwrap();
        let (top, _, _) = cam.project(Vec3::new(640.0, 300.0, 0.0)).unwrap();
        assert!(top.y < ground.y - 80.0);
    }

    #[test]
    fn orbita_muda_o_angulo_da_cena() {
        let a = Camera3D::new(1280.0, 720.0, 576.0, -0.9, 0.0);
        let b = Camera3D::new(1280.0, 720.0, 576.0, 0.9, 0.0);
        let pa = a.project(Vec3::new(300.0, 0.0, -300.0)).unwrap().0;
        let pb = b.project(Vec3::new(300.0, 0.0, -300.0)).unwrap().0;
        assert!(
            (pa.x - pb.x).abs() > 30.0,
            "órbita gira a cena: {} vs {}",
            pa.x,
            pb.x
        );
    }

    #[test]
    fn malha_tem_volume_e_rio_sem_asfalto_embaixo() {
        let mut env = EnvironmentWorld::new(1280.0, 576.0, 1.0);
        env.spawn_river(900.0, 320.0, 60.0, 200.0);
        let mesh = build_mesh(
            1280.0,
            576.0,
            1.0,
            0.8,
            None,
            None,
            Some(&env),
            None,
            None,
            None,
            None,
        );
        assert!(mesh.faces.len() > 120, "malha rica: {}", mesh.faces.len());
        // Nenhuma face de asfalto (cor da rua) cobre o miolo do rio.
        let asphalt = Color::rgb(52, 54, 62);
        for f in &mesh.faces {
            if f.color.r == asphalt.r && f.color.g == asphalt.g && f.color.b == asphalt.b {
                let cx = (f.pts[0].x + f.pts[2].x) / 2.0;
                assert!(!(cx > 760.0 && cx < 1040.0), "asfalto sob o rio em x={cx}");
            }
        }
        // Leito escavado abaixo do nível da rua existe.
        assert!(
            mesh.faces.iter().any(|f| f.pts.iter().all(|p| p.y < -30.0)),
            "leito escavado"
        );
    }

    #[test]
    fn motorista_senta_dentro_da_cabine_atras_do_vidro() {
        // Rodada 31: assento dentro dos limites da cabine e o
        // vidro da frente entre o motorista e a câmera.
        let mut car = Vehicle::new(1280.0, 576.0, 1.0);
        car.spawn(640.0);
        car.driver = Some("kaito".to_string());
        let (x0, x1, y0, y1, zf) = cabin_bounds(&car);
        let seat = car.seat_pos(true);
        assert!(
            seat.x > x0 && seat.x < x1,
            "assento x {} em {x0}..{x1}",
            seat.x
        );
        // Cabeça sentada (~150 acima dos pés do assento) dentro
        // da faixa do vidro.
        let head_world_y = 576.0 - (seat.y - 150.0);
        assert!(
            head_world_y > y0 && head_world_y < y1 + 26.0,
            "cabeça y {head_world_y} no vidro {y0}..{y1}"
        );
        assert!(zf > 58.0, "vidro na frente do plano do carro");
        // Overlay desenha sem panic e muda pixel.
        let cam = Camera3D::new(1280.0, 720.0, 576.0, 0.4, 0.0);
        let mut pix = Pixmap::new(1280, 720).unwrap();
        draw_vehicle_glass_front(&mut pix, &cam, &car, 1.0);
        assert!(pix.data().iter().any(|&b| b != 0), "vidro pintou");
    }

    #[test]
    fn camera_acompanha_e_entra_na_casa_sem_corte() {
        let street = Camera3D::new(1280.0, 720.0, 576.0, 0.0, 0.0);
        let door = street.toward_interior(300.0, 0.5);
        let inside = street.toward_interior(300.0, 1.0);
        let d = |c: &Camera3D| ((c.eye.x - 300.0).powi(2) + (c.eye.z + 190.0).powi(2)).sqrt();
        assert!(
            d(&door) < d(&street) && d(&inside) < d(&door),
            "aproxima da casa: {} {} {}",
            d(&street),
            d(&door),
            d(&inside)
        );
        // Interior projeta maior que da rua (entrou de verdade).
        let (_, s_street, _) = street.project(Vec3::new(300.0, 90.0, -190.0)).unwrap();
        let (_, s_inside, _) = inside.project(Vec3::new(300.0, 90.0, -190.0)).unwrap();
        assert!(
            s_inside > s_street * 1.5,
            "interior maior: {s_street} -> {s_inside}"
        );
    }

    #[test]
    fn destruicao_3d_escombro_e_andar_quebrado_na_malha() {
        use crate::destruction::DestructionParams;
        let mut world = DestructionWorld::new(1280.0, 576.0, 1.0, DestructionParams::default());
        let cx = world.buildings[3].center_x();
        world.apply_blast(anime_core::Vec2::new(cx, 420.0), 340.0, 3.2);
        for _ in 0..48 {
            world.step(1.0 / 24.0);
        }
        assert!(!world.debris.is_empty());
        let mesh = build_mesh(
            1280.0,
            576.0,
            1.0,
            0.8,
            Some(&world),
            None,
            None,
            None,
            None,
            None,
            None,
        );
        // Escombro vira caixa 3D no z dele (faces fora do plano
        // dos prédios, vindas para a rua).
        assert!(
            mesh.faces.iter().any(|f| f
                .pts
                .iter()
                .all(|p| p.z > -80.0 && p.y > 4.0 && p.y < 420.0)),
            "escombro 3D em profundidade"
        );
    }

    #[test]
    fn objetos_carro_e_props_tem_volume_3d() {
        let mut physics = PhysicsWorld::new(1280.0, 576.0, 1.0);
        physics.spawn(BodyKind::Crate, Vec2::new(300.0, 540.0), Vec2::ZERO);
        physics.spawn(BodyKind::Barrel, Vec2::new(420.0, 536.0), Vec2::ZERO);
        physics.spawn(BodyKind::Ball, Vec2::new(520.0, 550.0), Vec2::ZERO);
        physics.spawn(BodyKind::Plank, Vec2::new(640.0, 566.0), Vec2::ZERO);
        let mut car = Vehicle::new(1280.0, 576.0, 1.0);
        car.spawn(760.0);
        let mut props = PropWorld::new(1280.0, 576.0, 1.0);
        props.spawn(StreetObjectKind::StreetLamp, 180.0, 1.0);
        props.spawn(StreetObjectKind::TrafficLight, 1080.0, -1.0);
        props.spawn(StreetObjectKind::Hydrant, 240.0, 1.0);
        let base = build_mesh(
            1280.0, 576.0, 1.0, 0.8, None, None, None, None, None, None, None,
        );
        let full = build_mesh(
            1280.0,
            576.0,
            1.0,
            0.8,
            None,
            None,
            None,
            Some(&physics),
            Some(&car),
            Some(&props),
            None,
        );
        assert!(
            full.faces.len() > base.faces.len() + 260,
            "objetos 3D somam volume: {} -> {}",
            base.faces.len(),
            full.faces.len()
        );
        // Carro tem faces acima da cabine e rodas abaixo dela.
        assert!(
            full.faces.iter().any(|f| f
                .pts
                .iter()
                .all(|p| p.y > 120.0 && p.x > 600.0 && p.x < 920.0)),
            "teto do carro em 3D"
        );
    }

    #[test]
    fn dois_juntos_no_interior_ninguem_cortado_na_borda() {
        // Rodada 33: câmera do interior enquadra a casa e os
        // DOIS personagens (dentro e chegando pela porta).
        let cam = Camera3D::new(1280.0, 720.0, 576.0, 0.0, 0.0).toward_interior(420.0, 1.0);
        for (nome, p) in [
            ("kaito dentro", Vec3::new(350.0, 0.0, -165.0)),
            ("ren dentro", Vec3::new(500.0, 0.0, -165.0)),
            ("chegando", Vec3::new(680.0, 0.0, -60.0)),
            ("canto casa esq", Vec3::new(285.0, 190.0, -190.0)),
            ("canto casa dir", Vec3::new(555.0, 190.0, -190.0)),
        ] {
            let (s, _, _) = cam.project(p).expect(nome);
            assert!(
                s.x > 50.0 && s.x < 1230.0 && s.y > 30.0 && s.y < 700.0,
                "{nome} cortado: ({:.0},{:.0})",
                s.x,
                s.y
            );
        }
        // Transição de plano suave: z desliza sem pulo.
        let mut house = HouseSite::new(1280.0, 576.0, 1.0);
        house.active = true;
        house.center_x = 420.0;
        house.reveal = 1.0;
        let longe = actor_z_in_house(Some(&house), 900.0, 0.0);
        let meio = actor_z_in_house(Some(&house), 600.0, 0.0);
        let dentro = actor_z_in_house(Some(&house), 430.0, 0.0);
        assert!(longe.abs() < 1.0, "longe fica na rua: {longe}");
        assert!(meio < -20.0 && meio > -150.0, "meio do caminho: {meio}");
        assert!(dentro < -155.0, "dentro no plano do interior: {dentro}");
        // Reveal fechado: ninguém muda de plano.
        house.reveal = 0.0;
        assert!(actor_z_in_house(Some(&house), 430.0, 12.0) == 12.0);
    }

    #[test]
    fn crater_escava_subsolo_com_estratos_e_cano() {
        let mut world = DestructionWorld::new(
            1280.0,
            576.0,
            1.0,
            crate::destruction::DestructionParams::default(),
        );
        world.add_crater(760.0, 170.0, 30.0);
        let mesh = build_mesh(
            1280.0,
            576.0,
            1.0,
            0.8,
            Some(&world),
            None,
            None,
            None,
            None,
            None,
            None,
        );
        let depth = crate::physics3d::pit_depth(30.0);
        assert!(
            mesh.faces
                .iter()
                .any(|f| f.pts.iter().all(|p| p.y < -depth * 0.8)),
            "buraco desce até o subsolo ({depth:.0})"
        );
        // Cano rompido: faces cilíndricas abaixo da rua.
        assert!(
            mesh.faces
                .iter()
                .any(|f| f.color.r == 112 && f.pts.iter().all(|p| p.y < -10.0)),
            "cano no subsolo"
        );
    }
}
