pub mod sprite_rig;
pub use sprite_rig::{draw_sprite_bone, draw_sprite_character, SpriteRig};

use anime_core::{Color, Rng, Vec2, Viseme};
use anime_rig::{CharacterState, VisualStyle};
use serde::{Deserialize, Serialize};
use tiny_skia::{
    FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

#[derive(Debug, Clone)]
pub struct Particle {
    pub pos: Vec2,
    pub vel: Vec2,
    pub life: f32,
    pub max_life: f32,
    pub size: f32,
    pub color: Color,
    pub is_ring: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraMode {
    #[default]
    Wide,
    CloseUp,
    ImpactZoom,
}

#[derive(Debug, Clone)]
pub struct Camera {
    pub pos: Vec2,
    pub zoom: f32,
    pub target_zoom: f32,
    pub focus: Vec2,
    pub mode: CameraMode,
    pub shake: f32,
    pub speed_lines: f32,
    pub impact_flash: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            pos: Vec2::new(0.0, 0.0),
            zoom: 1.0,
            target_zoom: 1.0,
            focus: Vec2::new(640.0, 360.0),
            mode: CameraMode::Wide,
            shake: 0.0,
            speed_lines: 0.0,
            impact_flash: 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FxSystem {
    pub particles: Vec<Particle>,
    pub rng: Rng,
}

impl FxSystem {
    pub fn new(seed: u64) -> Self {
        Self {
            particles: Vec::new(),
            rng: Rng::new(seed),
        }
    }

    pub fn spawn_impact(&mut self, pos: Vec2, color: Color) {
        self.particles.push(Particle {
            pos,
            vel: Vec2::ZERO,
            life: 0.25,
            max_life: 0.25,
            size: 16.0,
            color,
            is_ring: true,
        });
        for _ in 0..18 {
            let angle = self.rng.range(0.0, std::f32::consts::TAU);
            let speed = self.rng.range(240.0, 760.0);
            self.particles.push(Particle {
                pos,
                vel: Vec2::new(angle.cos() * speed, angle.sin() * speed),
                life: self.rng.range(0.2, 0.45),
                max_life: 0.45,
                size: self.rng.range(4.0, 10.0),
                color,
                is_ring: false,
            });
        }
    }

    pub fn spawn_dust(&mut self, pos: Vec2, count: usize) {
        for _ in 0..count {
            self.particles.push(Particle {
                pos: pos + Vec2::new(self.rng.range(-18.0, 18.0), self.rng.range(-6.0, 2.0)),
                vel: Vec2::new(self.rng.range(-90.0, 90.0), self.rng.range(-90.0, -25.0)),
                life: self.rng.range(0.3, 0.65),
                max_life: 0.65,
                size: self.rng.range(10.0, 24.0),
                color: Color::rgba(220, 210, 195, 165),
                is_ring: false,
            });
        }
    }

    pub fn step(&mut self, dt: f32) {
        for p in &mut self.particles {
            p.life -= dt;
            if p.is_ring {
                p.size += 560.0 * dt;
            } else {
                p.pos += p.vel * dt;
                p.vel = p.vel * (1.0 - 2.8 * dt);
            }
        }
        self.particles.retain(|p| p.life > 0.0);
    }
}

fn to_paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.r, c.g, c.b, c.a);
    p.anti_alias = true;
    p
}

fn stroke_w(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn draw_line(pixmap: &mut Pixmap, a: Vec2, b: Vec2, width: f32, color: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(a.x, a.y);
    pb.line_to(b.x, b.y);
    if let Some(path) = pb.finish() {
        pixmap.stroke_path(&path, &to_paint(color), &stroke_w(width), Transform::identity(), None);
    }
}

fn draw_circle(pixmap: &mut Pixmap, center: Vec2, radius: f32, fill: Color, outline: Option<(f32, Color)>) {
    if let Some(path) = PathBuilder::from_circle(center.x, center.y, radius) {
        pixmap.fill_path(&path, &to_paint(fill), FillRule::Winding, Transform::identity(), None);
        if let Some((w, oc)) = outline {
            pixmap.stroke_path(&path, &to_paint(oc), &stroke_w(w), Transform::identity(), None);
        }
    }
}

pub fn render_frame(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    fx: &FxSystem,
    subtitle: Option<&str>,
) {
    render_frame_with_rigs(pixmap, width, height, ground_y, time, cam, characters, &[], fx, subtitle);
}

pub fn render_frame_with_rigs(
    pixmap: &mut Pixmap,
    width: f32,
    height: f32,
    ground_y: f32,
    time: f32,
    cam: &Camera,
    characters: &[CharacterState],
    rigs: &[Option<SpriteRig>],
    fx: &FxSystem,
    subtitle: Option<&str>,
) {
    // 1. Background / Impact Frame override
    if cam.impact_flash > 0.15 {
        pixmap.fill(tiny_skia::Color::from_rgba8(245, 245, 255, 255));
    } else {
        draw_parallax_background(pixmap, width, height, ground_y, cam, time);
    }

    // 2. Speed lines behind characters
    if cam.speed_lines > 0.05 {
        draw_speed_lines(pixmap, width, height, time, cam.speed_lines);
    }

    // 3. Characters
    let shake_x = (time * 95.0).sin() * cam.shake * 18.0;
    let shake_y = (time * 123.0).cos() * cam.shake * 14.0;
    let offset = Vec2::new(-cam.pos.x + shake_x, -cam.pos.y + shake_y);

    for (i, ch) in characters.iter().enumerate() {
        if let Some(Some(rig)) = rigs.get(i) {
            if rig.has_any() {
                draw_sprite_character(pixmap, ch, rig, offset);
                continue;
            }
        }
        draw_character(pixmap, ch, offset, time, cam.impact_flash > 0.15);
    }

    // 4. Particles & Shockwaves
    for p in &fx.particles {
        let alpha_f = (p.life / p.max_life).clamp(0.0, 1.0);
        let c = p.color.with_alpha((p.color.a as f32 * alpha_f) as u8);
        let pos = p.pos + offset;
        if p.is_ring {
            if let Some(path) = PathBuilder::from_circle(pos.x, pos.y, p.size) {
                pixmap.stroke_path(
                    &path,
                    &to_paint(c),
                    &stroke_w(6.0 * alpha_f + 2.0),
                    Transform::identity(),
                    None,
                );
            }
        } else {
            draw_circle(pixmap, pos, p.size * (0.4 + 0.6 * alpha_f), c, None);
        }
    }

    // 4b. Atmospheric diagonal anime rain streaks + floating embers
    if cam.impact_flash <= 0.15 {
        for r in 0..42_usize {
            let rx = ((r as f32 * 97.3 + time * 420.0) % (width + 160.0)) - 80.0;
            let ry = ((r as f32 * 131.7 + time * 980.0) % (height + 120.0)) - 60.0;
            draw_line(
                pixmap,
                Vec2::new(rx, ry),
                Vec2::new(rx - 14.0, ry + 34.0),
                1.4,
                Color::rgba(190, 220, 255, 72),
            );
        }
        for e in 0..14_usize {
            let ex = ((e as f32 * 173.0 + time * 35.0) % width).abs();
            let ey = height - ((e as f32 * 89.0 + time * 48.0) % (height * 0.72));
            let pulse = 0.5 + 0.5 * (time * 6.0 + e as f32).sin();
            draw_circle(
                pixmap,
                Vec2::new(ex, ey),
                2.2 + pulse * 1.4,
                Color::rgba(140, 210, 255, (110.0 * pulse) as u8),
                None,
            );
        }
    }

    // 5. Subtitle bar (stylized TV anime dialogue box when speaking)
    if let Some(text) = subtitle {
        if !text.is_empty() {
            let mut pb = PathBuilder::new();
            let bar_w = (width * 0.72).min(980.0);
            let bar_x = (width - bar_w) * 0.5;
            let bar_y = height - 92.0;
            pb.push_rect(
                tiny_skia::Rect::from_xywh(bar_x, bar_y, bar_w, 56.0).unwrap(),
            );
            if let Some(path) = pb.finish() {
                pixmap.fill_path(
                    &path,
                    &to_paint(Color::rgba(10, 14, 28, 215)),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                pixmap.stroke_path(
                    &path,
                    &to_paint(Color::rgba(120, 190, 255, 220)),
                    &stroke_w(2.5),
                    Transform::identity(),
                    None,
                );
            }
        }
    }

    // 6. Apply cinematic camera zoom & focus cut (clamped so no dark edge strips ever appear)
    if cam.zoom > 1.02 {
        let z = cam.zoom.clamp(1.0, 2.2);
        let half_w = (width * 0.5) / z;
        let half_h = (height * 0.5) / z;
        let fx = cam.focus.x.clamp(half_w, width - half_w);
        let fy = cam.focus.y.clamp(half_h, height - half_h);
        let src_copy = pixmap.clone();
        let tf = Transform::from_translate(-fx, -fy)
            .post_scale(z, z)
            .post_translate(width * 0.5, height * 0.5);
        pixmap.fill(tiny_skia::Color::from_rgba8(14, 18, 34, 255));
        let paint = tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            opacity: 1.0,
            ..tiny_skia::PixmapPaint::default()
        };
        pixmap.draw_pixmap(0, 0, src_copy.as_ref(), &paint, tf, None);
    }
}

fn draw_parallax_background(
    pixmap: &mut Pixmap,
    w: f32,
    h: f32,
    ground_y: f32,
    cam: &Camera,
    time: f32,
) {
    // Sky layers (cel-shaded sunset/sky bands)
    let bands = [
        (0.0, 0.30, Color::rgb(26, 42, 88)),
        (0.30, 0.55, Color::rgb(52, 84, 146)),
        (0.55, 0.78, Color::rgb(138, 128, 180)),
        (0.78, 1.0, Color::rgb(238, 174, 132)),
    ];
    for (y0, y1, color) in bands {
        let mut pb = PathBuilder::new();
        pb.push_rect(tiny_skia::Rect::from_xywh(0.0, h * y0, w, h * (y1 - y0) + 2.0).unwrap());
        if let Some(path) = pb.finish() {
            pixmap.fill_path(&path, &to_paint(color), FillRule::Winding, Transform::identity(), None);
        }
    }

    // Twinkling stars in upper sky bands
    for st in 0..26_usize {
        let sx = ((st as f32 * 113.7 + 47.0) % w).abs();
        let sy = ((st as f32 * 67.3 + 22.0) % (h * 0.42)).abs();
        let tw = 0.4 + 0.6 * (time * 3.2 + st as f32 * 1.7).sin().abs();
        draw_circle(
            pixmap,
            Vec2::new(sx, sy),
            1.4 + tw * 1.1,
            Color::rgba(245, 248, 255, (210.0 * tw) as u8),
            None,
        );
    }

    // Sun disc
    let sun_x = w * 0.72 - cam.pos.x * 0.05;
    let sun_y = h * 0.28;
    draw_circle(pixmap, Vec2::new(sun_x, sun_y), 78.0, Color::rgba(255, 240, 195, 210), None);
    draw_circle(pixmap, Vec2::new(sun_x, sun_y), 58.0, Color::rgba(255, 250, 225, 255), None);

    // Stylized anime clouds (parallax 0.08 + gentle drift)
    let cloud_drift = time * 12.0 - cam.pos.x * 0.08;
    let clouds = [
        (w * 0.18, h * 0.22, 1.0_f32),
        (w * 0.52, h * 0.16, 0.85_f32),
        (w * 0.88, h * 0.34, 0.92_f32),
    ];
    for (cx, cy, sc) in clouds {
        let x = (cx + cloud_drift).rem_euclid(w + 260.0) - 130.0;
        let cc = Color::rgb(252, 240, 228);
        let cs = Color::rgb(198, 178, 206);
        draw_circle(pixmap, Vec2::new(x, cy + 8.0), 34.0 * sc, cs, None);
        draw_circle(pixmap, Vec2::new(x + 34.0 * sc, cy + 10.0), 28.0 * sc, cs, None);
        draw_circle(pixmap, Vec2::new(x - 32.0 * sc, cy + 10.0), 26.0 * sc, cs, None);
        draw_circle(pixmap, Vec2::new(x, cy), 34.0 * sc, cc, None);
        draw_circle(pixmap, Vec2::new(x + 34.0 * sc, cy + 4.0), 28.0 * sc, cc, None);
        draw_circle(pixmap, Vec2::new(x - 32.0 * sc, cy + 4.0), 26.0 * sc, cc, None);
    }

    // Distant mountains (parallax 0.2)
    let mut pb = PathBuilder::new();
    let shift = -(cam.pos.x * 0.2) % 360.0;
    pb.move_to(-360.0, ground_y);
    let mut x = shift - 360.0;
    let mut peak = true;
    while x < w + 420.0 {
        let py = if peak { ground_y - 210.0 } else { ground_y - 95.0 };
        pb.line_to(x, py);
        x += 180.0;
        peak = !peak;
    }
    pb.line_to(w + 420.0, ground_y);
    pb.close();
    if let Some(path) = pb.finish() {
        pixmap.fill_path(&path, &to_paint(Color::rgb(46, 56, 94)), FillRule::Winding, Transform::identity(), None);
    }

    // Urban city skyline with tall skyscrapers, lit window grids, and battle damage
    let sky_shift = -(cam.pos.x * 0.45) % 240.0;
    let mut sx = sky_shift - 240.0;
    let mut idx = 0;
    let dmg_phase = ((time - 12.0) / 45.0).clamp(0.0, 1.0);
    while sx < w + 260.0 {
        let bh = 165.0 + ((idx * 53) % 165) as f32;
        let bw = 88.0 + ((idx * 23) % 44) as f32;
        let crack_drop = if idx % 3 == 0 { dmg_phase * 48.0 } else { dmg_phase * 14.0 };
        let top_y = ground_y - (bh - crack_drop).max(80.0);
        let bcol = if idx % 2 == 0 { Color::rgb(30, 38, 66) } else { Color::rgb(42, 48, 78) };
        let mut bpb = PathBuilder::new();
        bpb.push_rect(tiny_skia::Rect::from_xywh(sx, top_y, bw, ground_y - top_y).unwrap());
        if let Some(path) = bpb.finish() {
            pixmap.fill_path(&path, &to_paint(bcol), FillRule::Winding, Transform::identity(), None);
        }
        // Roof antenna
        if idx % 2 == 1 {
            draw_line(pixmap, Vec2::new(sx + bw * 0.5, top_y), Vec2::new(sx + bw * 0.5, top_y - 26.0), 2.5, Color::rgb(90, 100, 130));
            draw_circle(pixmap, Vec2::new(sx + bw * 0.5, top_y - 28.0), 3.0, Color::rgba(255, 65, 65, 220), None);
        }
        // Window grid
        let mut wy = top_y + 16.0;
        while wy < ground_y - 28.0 {
            let mut wx = sx + 12.0;
            while wx < sx + bw - 14.0 {
                let lit = ((idx * 7 + (wx as usize) + (wy as usize)) % 5) < 3;
                if lit {
                    let mut wpb = PathBuilder::new();
                    wpb.push_rect(tiny_skia::Rect::from_xywh(wx, wy, 9.0, 12.0).unwrap());
                    if let Some(wp) = wpb.finish() {
                        pixmap.fill_path(&wp, &to_paint(Color::rgba(255, 224, 140, 190)), FillRule::Winding, Transform::identity(), None);
                    }
                }
                wx += 18.0;
            }
            wy += 22.0;
        }
        // Battle damage cracks & rising smoke on damaged buildings
        if dmg_phase > 0.15 && idx % 3 == 0 {
            draw_line(pixmap, Vec2::new(sx + bw * 0.25, top_y + 12.0), Vec2::new(sx + bw * 0.55, top_y + 52.0), 3.0, Color::rgb(12, 14, 22));
            draw_line(pixmap, Vec2::new(sx + bw * 0.55, top_y + 52.0), Vec2::new(sx + bw * 0.35, top_y + 88.0), 2.5, Color::rgb(12, 14, 22));
            let puff_y = top_y - 10.0 - ((time * 28.0 + idx as f32 * 19.0) % 42.0);
            draw_circle(pixmap, Vec2::new(sx + bw * 0.5, puff_y), 16.0 + dmg_phase * 10.0, Color::rgba(55, 58, 68, (140.0 * dmg_phase) as u8), None);
        }
        sx += 155.0;
        idx += 1;
    }

    // Streetlamps & parked cars (crumple/tilt with battle damage)
    let street_shift = -(cam.pos.x * 0.85) % 420.0;
    let mut lx = street_shift - 420.0;
    let mut cidx = 0;
    while lx < w + 420.0 {
        // Streetlamp
        draw_line(pixmap, Vec2::new(lx, ground_y), Vec2::new(lx, ground_y - 120.0), 4.0, Color::rgb(35, 38, 52));
        draw_circle(pixmap, Vec2::new(lx + 6.0, ground_y - 122.0), 7.0, Color::rgba(255, 240, 180, 235), None);
        draw_circle(pixmap, Vec2::new(lx + 6.0, ground_y - 122.0), 22.0, Color::rgba(255, 230, 140, 45), None);

        // Parked car
        let cx = lx + 120.0;
        let car_col = match cidx % 3 {
            0 => Color::rgb(185, 42, 42),
            1 => Color::rgb(42, 105, 185),
            _ => Color::rgb(210, 175, 45),
        };
        let dent = if cidx % 2 == 0 { dmg_phase * 9.0 } else { 0.0 };
        let cy = ground_y - 30.0 + dent;
        let mut cpb = PathBuilder::new();
        cpb.push_rect(tiny_skia::Rect::from_xywh(cx, cy, 96.0, 24.0 - dent * 0.4).unwrap());
        if let Some(cp) = cpb.finish() {
            pixmap.fill_path(&cp, &to_paint(car_col), FillRule::Winding, Transform::identity(), None);
        }
        let mut rpb = PathBuilder::new();
        rpb.push_rect(tiny_skia::Rect::from_xywh(cx + 18.0, cy - 16.0 + dent * 0.5, 52.0, 17.0 - dent * 0.3).unwrap());
        if let Some(rp) = rpb.finish() {
            pixmap.fill_path(&rp, &to_paint(Color::rgba(180, 220, 255, 210)), FillRule::Winding, Transform::identity(), None);
        }
        draw_circle(pixmap, Vec2::new(cx + 22.0, ground_y - 6.0), 10.0, Color::rgb(22, 24, 30), None);
        draw_circle(pixmap, Vec2::new(cx + 74.0, ground_y - 6.0), 10.0, Color::rgb(22, 24, 30), None);
        draw_circle(pixmap, Vec2::new(cx + 94.0, cy + 12.0), 4.0, Color::rgba(255, 245, 175, 235), None);
        if dent > 3.0 {
            let sy = cy - 18.0 - ((time * 24.0 + cidx as f32 * 13.0) % 28.0);
            draw_circle(pixmap, Vec2::new(cx + 76.0, sy), 11.0, Color::rgba(70, 72, 82, 130), None);
        }
        lx += 360.0;
        cidx += 1;
    }

    // Ground plane
    let mut gpb = PathBuilder::new();
    gpb.push_rect(tiny_skia::Rect::from_xywh(0.0, ground_y, w, h - ground_y).unwrap());
    if let Some(path) = gpb.finish() {
        pixmap.fill_path(&path, &to_paint(Color::rgb(68, 72, 92)), FillRule::Winding, Transform::identity(), None);
    }
    draw_line(pixmap, Vec2::new(0.0, ground_y), Vec2::new(w, ground_y), 4.0, Color::rgb(28, 30, 42));

    // Ground perspective speed markers (parallax 1.0)
    let marker_shift = -(cam.pos.x) % 140.0;
    let mut mx = marker_shift - 140.0;
    while mx < w + 140.0 {
        draw_line(
            pixmap,
            Vec2::new(mx, ground_y + 18.0),
            Vec2::new(mx - 48.0, h),
            3.0,
            Color::rgba(255, 255, 255, 28),
        );
        mx += 140.0;
    }
}

fn draw_speed_lines(pixmap: &mut Pixmap, w: f32, h: f32, time: f32, intensity: f32) {
    let center = Vec2::new(w * 0.5, h * 0.5);
    let count = (26.0 * intensity) as usize;
    for i in 0..count {
        let angle = (i as f32 / count.max(1) as f32) * std::f32::consts::TAU + (time * 8.0).floor() * 0.37;
        let dir = Vec2::new(angle.cos(), angle.sin());
        let inner = center + dir * (w * 0.24 + ((i * 37) % 90) as f32);
        let outer = center + dir * (w * 0.72);
        draw_line(
            pixmap,
            inner,
            outer,
            2.5 + (i % 3) as f32,
            Color::rgba(255, 255, 255, (140.0 * intensity) as u8),
        );
    }
}

fn draw_character(pixmap: &mut Pixmap, ch: &CharacterState, offset: Vec2, time: f32, impact_bw: bool) {
    let p = &ch.pose;
    let f = ch.facing;
    let outline_c = Color::rgb(16, 18, 26);
    let outline_w = match ch.config.style {
        VisualStyle::AnimeShonen => 4.2,
        VisualStyle::Cartoon2D => 5.6,
    };

    let skin = if impact_bw { Color::rgb(20, 20, 24) } else { ch.config.skin };
    let primary = if impact_bw { Color::rgb(15, 15, 18) } else { ch.config.outfit_primary };
    let secondary = if impact_bw { Color::rgb(30, 30, 34) } else { ch.config.outfit_secondary };
    let hair = if impact_bw { Color::rgb(10, 10, 14) } else { ch.config.hair };

    // Soft layered contact shadow on ground (penumbra + dark core)
    let shadow_x = ch.pos.x + offset.x;
    let shadow_y = ch.ground_y + offset.y + 4.0;
    let height_factor = (1.0 - (ch.ground_y - ch.pos.y) / 360.0).clamp(0.32, 1.0);
    draw_circle(
        pixmap,
        Vec2::new(shadow_x, shadow_y),
        48.0 * height_factor,
        Color::rgba(8, 10, 20, (52.0 * height_factor) as u8),
        None,
    );
    draw_circle(
        pixmap,
        Vec2::new(shadow_x, shadow_y),
        28.0 * height_factor,
        Color::rgba(6, 8, 18, (105.0 * height_factor) as u8),
        None,
    );

    // Aura effect (Shonen PowerUp: layered flame spikes + energy arcs)
    if p.aura_intensity > 0.05 && !impact_bw {
        let base = ch.pos + offset + Vec2::new(0.0, -90.0);
        let a_col = ch.config.aura_color.with_alpha((ch.config.aura_color.a as f32 * p.aura_intensity * 0.55) as u8);
        let inner_col = a_col.lighten(0.45).with_alpha((180.0 * p.aura_intensity) as u8);

        let mut pb = PathBuilder::new();
        let spikes = 16;
        for i in 0..=spikes {
            let u = i as f32 / spikes as f32;
            let angle = std::f32::consts::PI * (0.05 + 0.90 * u) + std::f32::consts::PI;
            let wave = (time * 22.0 + i as f32 * 1.9).sin() * 24.0;
            let r = if i % 2 == 0 { 132.0 + wave } else { 78.0 + wave * 0.5 };
            let pt = base + Vec2::new(angle.cos() * r * 0.72, angle.sin() * r * 1.18);
            if i == 0 {
                pb.move_to(pt.x, pt.y);
            } else {
                pb.line_to(pt.x, pt.y);
            }
        }
        pb.line_to(base.x + 56.0, ch.pos.y + offset.y);
        pb.line_to(base.x - 56.0, ch.pos.y + offset.y);
        pb.close();
        if let Some(path) = pb.finish() {
            pixmap.fill_path(&path, &to_paint(a_col), FillRule::Winding, Transform::identity(), None);
            pixmap.stroke_path(&path, &to_paint(inner_col), &stroke_w(3.0), Transform::identity(), None);
        }

        // Crackling energy arcs
        for k in 0..3 {
            let a0 = (time * 14.0 + k as f32 * 2.1).sin() * 48.0;
            let p1 = base + Vec2::new(a0 - 38.0, 42.0 - k as f32 * 26.0);
            let p2 = base + Vec2::new(a0 * 0.4 + 28.0, -8.0 - k as f32 * 30.0);
            let p3 = base + Vec2::new(a0 * 0.8 - 18.0, -56.0 - k as f32 * 22.0);
            draw_line(pixmap, p1, p2, 3.0, inner_col);
            draw_line(pixmap, p2, p3, 2.2, inner_col);
        }
    }

    // Flowing Cape (wider Verlet chain)
    if ch.config.has_cape && ch.cape_chain.nodes.len() >= 2 {
        let mut pb = PathBuilder::new();
        let n0 = ch.cape_chain.nodes[0].pos + offset;
        pb.move_to(n0.x - f * 6.0, n0.y);
        for (idx, node) in ch.cape_chain.nodes.iter().enumerate().skip(1) {
            let np = node.pos + offset;
            let spread = 18.0 + idx as f32 * 10.0;
            pb.line_to(np.x - f * spread, np.y);
        }
        for (idx, node) in ch.cape_chain.nodes.iter().enumerate().rev() {
            let np = node.pos + offset;
            let spread = 4.0 + idx as f32 * 3.0;
            pb.line_to(np.x + f * spread, np.y + 6.0);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            pixmap.fill_path(&path, &to_paint(secondary.darken(0.85)), FillRule::Winding, Transform::identity(), None);
            pixmap.stroke_path(&path, &to_paint(outline_c), &stroke_w(outline_w * 0.8), Transform::identity(), None);
        }
    }

    let hip = p.hip + offset;
    let shoulder = p.shoulder + offset;
    let head = p.head + offset;

    // Back limbs (tapered thigh/calf & upper/lower arm)
    draw_line(pixmap, hip, p.left_knee + offset, 25.0, outline_c);
    draw_line(pixmap, hip, p.left_knee + offset, 19.0, secondary.darken(0.82));
    draw_line(pixmap, p.left_knee + offset, p.left_foot + offset, 21.0, outline_c);
    draw_line(pixmap, p.left_knee + offset, p.left_foot + offset, 15.0, secondary.darken(0.82));

    draw_line(pixmap, shoulder, p.left_elbow + offset, 20.0, outline_c);
    draw_line(pixmap, shoulder, p.left_elbow + offset, 14.0, primary.darken(0.82));
    draw_line(pixmap, p.left_elbow + offset, p.left_hand + offset, 17.0, outline_c);
    draw_line(pixmap, p.left_elbow + offset, p.left_hand + offset, 11.0, skin.darken(0.85));

    // Neck connecting torso to head
    let neck_top = head + Vec2::new(-f * 2.0, 18.0);
    draw_line(pixmap, shoulder, neck_top, 18.0, outline_c);
    draw_line(pixmap, shoulder, neck_top, 12.0, skin.darken(0.9));

    // Humanized tapered torso polygon (broad shoulders -> sculpted waist -> hips)
    let mut tpb = PathBuilder::new();
    tpb.move_to(shoulder.x - 26.0, shoulder.y - 6.0);
    tpb.line_to(shoulder.x + 26.0, shoulder.y - 6.0);
    tpb.line_to(hip.x + 17.0, hip.y + 8.0);
    tpb.line_to(hip.x - 17.0, hip.y + 8.0);
    tpb.close();
    if let Some(path) = tpb.finish() {
        pixmap.fill_path(&path, &to_paint(primary), FillRule::Winding, Transform::identity(), None);
        // Cel-shaded shadow side
        let mut spb = PathBuilder::new();
        spb.move_to(shoulder.x - f * 26.0, shoulder.y - 6.0);
        spb.line_to(shoulder.x - f * 6.0, shoulder.y - 6.0);
        spb.line_to(hip.x - f * 4.0, hip.y + 8.0);
        spb.line_to(hip.x - f * 17.0, hip.y + 8.0);
        spb.close();
        if let Some(sp) = spb.finish() {
            pixmap.fill_path(&sp, &to_paint(primary.darken(0.76)), FillRule::Winding, Transform::identity(), None);
        }
        pixmap.stroke_path(&path, &to_paint(outline_c), &stroke_w(outline_w), Transform::identity(), None);
    }
    // Jacket collar V-cut
    if !impact_bw {
        let mut cpb = PathBuilder::new();
        cpb.move_to(shoulder.x - 10.0, shoulder.y - 6.0);
        cpb.line_to(shoulder.x + f * 3.0, shoulder.y + 12.0);
        cpb.line_to(shoulder.x + 10.0, shoulder.y - 6.0);
        cpb.close();
        if let Some(cp) = cpb.finish() {
            pixmap.fill_path(&cp, &to_paint(skin), FillRule::Winding, Transform::identity(), None);
            pixmap.stroke_path(&cp, &to_paint(outline_c), &stroke_w(2.2), Transform::identity(), None);
        }
    }

    // Front leg (tapered thigh/calf)
    draw_line(pixmap, hip, p.right_knee + offset, 26.0, outline_c);
    draw_line(pixmap, hip, p.right_knee + offset, 20.0, secondary);
    draw_line(pixmap, p.right_knee + offset, p.right_foot + offset, 22.0, outline_c);
    draw_line(pixmap, p.right_knee + offset, p.right_foot + offset, 16.0, secondary);

    // Smear trail during fast punches/kicks
    if p.smear_active {
        draw_line(
            pixmap,
            p.smear_from + offset,
            p.smear_to + offset,
            24.0,
            Color::rgba(255, 255, 255, 160),
        );
    }

    // Front arm (tapered + white wrist wraps + shaped fist)
    draw_line(pixmap, shoulder, p.right_elbow + offset, 21.0, outline_c);
    draw_line(pixmap, shoulder, p.right_elbow + offset, 15.0, primary);
    draw_line(pixmap, p.right_elbow + offset, p.right_hand + offset, 18.0, outline_c);
    draw_line(pixmap, p.right_elbow + offset, p.right_hand + offset, 12.0, skin);
    if !impact_bw {
        let wrap_a = p.right_elbow.lerp(p.right_hand, 0.45) + offset;
        let wrap_b = p.right_elbow.lerp(p.right_hand, 0.85) + offset;
        draw_line(pixmap, wrap_a, wrap_b, 14.0, outline_c);
        draw_line(pixmap, wrap_a, wrap_b, 10.0, Color::rgb(236, 240, 248));
    }
    draw_circle(pixmap, p.right_hand + offset, 10.5, skin, Some((outline_w * 0.75, outline_c)));

    // Combat Boots / Shoes on both feet with light sole & cuff
    let boot_c = if impact_bw { Color::rgb(12, 12, 14) } else { Color::rgb(112, 66, 42) };
    let sole_c = Color::rgb(225, 228, 235);
    draw_line(pixmap, p.left_foot + offset, p.left_foot + offset + Vec2::new(f * 18.0, 2.0), 16.0, outline_c);
    draw_line(pixmap, p.left_foot + offset, p.left_foot + offset + Vec2::new(f * 16.0, 2.0), 10.0, boot_c);
    draw_line(pixmap, p.left_foot + offset + Vec2::new(-2.0, 6.0), p.left_foot + offset + Vec2::new(f * 17.0, 6.0), 3.0, sole_c);
    draw_line(pixmap, p.right_foot + offset, p.right_foot + offset + Vec2::new(f * 19.0, 2.0), 17.0, outline_c);
    draw_line(pixmap, p.right_foot + offset, p.right_foot + offset + Vec2::new(f * 17.0, 2.0), 11.0, boot_c);
    draw_line(pixmap, p.right_foot + offset + Vec2::new(-2.0, 6.5), p.right_foot + offset + Vec2::new(f * 18.0, 6.5), 3.0, sole_c);

    // Belt accent on waist
    if !impact_bw {
        draw_line(pixmap, hip + Vec2::new(-18.0, -4.0), hip + Vec2::new(18.0, -4.0), 9.0, outline_c);
        draw_line(pixmap, hip + Vec2::new(-14.0, -4.0), hip + Vec2::new(14.0, -4.0), 4.5, Color::rgb(235, 195, 70));
        draw_circle(pixmap, hip + Vec2::new(f * 6.0, -4.0), 4.0, Color::rgb(255, 230, 120), Some((1.5, outline_c)));
    }

    // Humanized Head with sculpted jawline/chin
    let head_r = match ch.config.style {
        VisualStyle::AnimeShonen => 28.0 * ch.config.height_scale,
        VisualStyle::Cartoon2D => 31.0 * ch.config.height_scale,
    };
    let mut face_pb = PathBuilder::new();
    face_pb.move_to(head.x - head_r * 0.92, head.y - head_r * 0.25);
    face_pb.cubic_to(
        head.x - head_r * 0.92, head.y - head_r * 1.05,
        head.x + head_r * 0.92, head.y - head_r * 1.05,
        head.x + head_r * 0.92, head.y - head_r * 0.20,
    );
    face_pb.cubic_to(
        head.x + head_r * 0.90, head.y + head_r * 0.45,
        head.x + f * head_r * 0.35, head.y + head_r * 0.95,
        head.x + f * 3.0, head.y + head_r * 1.02,
    );
    face_pb.cubic_to(
        head.x - f * head_r * 0.45, head.y + head_r * 0.92,
        head.x - head_r * 0.90, head.y + head_r * 0.40,
        head.x - head_r * 0.92, head.y - head_r * 0.25,
    );
    face_pb.close();
    if let Some(fp) = face_pb.finish() {
        pixmap.fill_path(&fp, &to_paint(skin), FillRule::Winding, Transform::identity(), None);
        pixmap.stroke_path(&fp, &to_paint(outline_c), &stroke_w(outline_w), Transform::identity(), None);
    }
    // Ear with inner shadow
    let ear_pos = head + Vec2::new(-f * (head_r * 0.84), 2.0);
    draw_circle(pixmap, ear_pos, 7.0, skin, Some((outline_w * 0.65, outline_c)));
    draw_circle(pixmap, ear_pos + Vec2::new(f * 1.0, 0.5), 3.0, skin.darken(0.8), None);
    // Nose bridge hint
    if !impact_bw {
        draw_line(
            pixmap,
            head + Vec2::new(f * 15.0, 1.0),
            head + Vec2::new(f * 17.5, 6.0),
            2.2,
            skin.darken(0.68),
        );
    }

    // Hair (multi-spike layered anime hair or rounded layered cartoon hair)
    if ch.config.style == VisualStyle::AnimeShonen {
        let mut hpb = PathBuilder::new();
        hpb.move_to(head.x - f * head_r * 0.95, head.y - 2.0);
        hpb.line_to(head.x - f * (head_r + 22.0), head.y - 16.0);
        hpb.line_to(head.x - f * (head_r + 8.0), head.y - 30.0);
        hpb.line_to(head.x - f * 22.0, head.y - head_r - 14.0);
        hpb.line_to(head.x - f * 6.0, head.y - head_r - 4.0);
        hpb.line_to(head.x + f * 6.0, head.y - head_r - 22.0);
        hpb.line_to(head.x + f * 16.0, head.y - head_r - 2.0);
        hpb.line_to(head.x + f * (head_r + 12.0), head.y - head_r + 10.0);
        hpb.line_to(head.x + f * (head_r - 2.0), head.y - 6.0);
        hpb.line_to(head.x + f * 12.0, head.y - 14.0);
        hpb.line_to(head.x + f * 2.0, head.y - 2.0);
        hpb.line_to(head.x - f * 10.0, head.y - 12.0);
        hpb.close();
        if let Some(path) = hpb.finish() {
            pixmap.fill_path(&path, &to_paint(hair), FillRule::Winding, Transform::identity(), None);
            pixmap.stroke_path(&path, &to_paint(outline_c), &stroke_w(outline_w * 0.78), Transform::identity(), None);
        }
        // Hair specular highlight streak
        if !impact_bw {
            draw_line(
                pixmap,
                head + Vec2::new(-f * 12.0, -head_r + 4.0),
                head + Vec2::new(f * 12.0, -head_r + 8.0),
                3.0,
                hair.lighten(0.32),
            );
        }
    } else {
        let mut hpb = PathBuilder::new();
        hpb.move_to(head.x - head_r * 0.9, head.y - 4.0);
        hpb.cubic_to(
            head.x - head_r * 1.1, head.y - head_r * 1.2,
            head.x + head_r * 0.9, head.y - head_r * 1.35,
            head.x + head_r * 0.9, head.y - head_r * 0.3,
        );
        hpb.line_to(head.x + f * 10.0, head.y - head_r * 0.48);
        hpb.line_to(head.x - f * 10.0, head.y - head_r * 0.25);
        hpb.close();
        if let Some(path) = hpb.finish() {
            pixmap.fill_path(&path, &to_paint(hair), FillRule::Winding, Transform::identity(), None);
            pixmap.stroke_path(&path, &to_paint(outline_c), &stroke_w(outline_w * 0.75), Transform::identity(), None);
        }
    }

    // Eyes with blink
    if !impact_bw {
        let eye_pos = head + Vec2::new(f * 11.0, -2.0);
        if p.blink > 0.6 {
            draw_line(
                pixmap,
                eye_pos + Vec2::new(-6.0, 0.0),
                eye_pos + Vec2::new(6.0, 0.0),
                3.0,
                outline_c,
            );
        } else {
            draw_circle(pixmap, eye_pos, 6.2, Color::rgb(250, 250, 255), Some((2.0, outline_c)));
            draw_circle(pixmap, eye_pos + Vec2::new(f * 1.5, 0.0), 3.2, ch.config.eye_color, None);
            draw_circle(pixmap, eye_pos + Vec2::new(f * 2.2, -1.6), 1.3, Color::rgb(255, 255, 255), None);
        }

        // Mouth (viseme lip-sync)
        let mouth_pos = head + Vec2::new(f * 10.0, 12.0);
        match p.viseme {
            Viseme::Closed | Viseme::MBP => {
                draw_line(pixmap, mouth_pos + Vec2::new(-5.0, 0.0), mouth_pos + Vec2::new(5.0, 0.0), 2.5, outline_c);
            }
            Viseme::A => draw_circle(pixmap, mouth_pos, 6.5, Color::rgb(130, 35, 45), Some((2.0, outline_c))),
            Viseme::O | Viseme::U => draw_circle(pixmap, mouth_pos, 4.8, Color::rgb(130, 35, 45), Some((2.0, outline_c))),
            Viseme::E | Viseme::I | Viseme::FV => {
                draw_line(pixmap, mouth_pos + Vec2::new(-6.5, -1.0), mouth_pos + Vec2::new(6.5, -1.0), 3.5, Color::rgb(130, 35, 45));
                draw_line(pixmap, mouth_pos + Vec2::new(-6.5, 1.5), mouth_pos + Vec2::new(6.5, 1.5), 2.0, outline_c);
            }
        }
    }
}
