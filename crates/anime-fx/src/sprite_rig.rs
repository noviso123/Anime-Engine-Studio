use anime_core::Vec2;
use anime_rig::CharacterState;
use std::path::Path;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// Layered PNG cut-out rig (Spine / Live2D / Toon Boom style)
/// driven directly by the Rust physics, IK, and Verlet skeleton.
#[derive(Clone, Default)]
pub struct SpriteRig {
    /// Avisos de carregamento (arquivo presente mas PNG inválido).
    /// Arquivo ausente é opcional e não gera aviso.
    pub diagnostics: Vec<String>,
    pub full_body: Option<Pixmap>,
    pub pose_walk: Option<Pixmap>,
    pub pose_run: Option<Pixmap>,
    pub pose_jump: Option<Pixmap>,
    pub pose_punch: Option<Pixmap>,
    pub pose_kick: Option<Pixmap>,
    pub pose_dodge: Option<Pixmap>,
    pub pose_powerup: Option<Pixmap>,
    pub head: Option<Pixmap>,
    pub torso: Option<Pixmap>,
    pub arm_upper: Option<Pixmap>,
    pub arm_lower: Option<Pixmap>,
    pub leg_upper: Option<Pixmap>,
    pub leg_lower: Option<Pixmap>,
    pub boot: Option<Pixmap>,
}

impl SpriteRig {
    /// Load any available PNG layers from a character directory.
    /// Supports both intact `full_body.png` + optional `poses/pose_*.png` flipbook
    /// (automatic pose-switching per action) AND layered skeletal PNGs.
    /// Arquivo ausente é opcional (silencioso); arquivo presente mas PNG
    /// inválido entra em `diagnostics` com o caminho e o motivo.
    pub fn load_dir(dir: &Path) -> Self {
        let mut diagnostics: Vec<String> = Vec::new();
        let mut load = |rel: &str| {
            let p = dir.join(rel);
            if !p.exists() {
                return None;
            }
            match Pixmap::load_png(&p) {
                Ok(pixmap) => Some(pixmap),
                Err(e) => {
                    diagnostics.push(format!(
                        "Sprite inválido ignorado: '{}' não é um PNG válido ({e})",
                        p.display()
                    ));
                    None
                }
            }
        };
        let rig = Self {
            full_body: load("full_body.png"),
            pose_walk: load("poses/pose_walk.png"),
            pose_run: load("poses/pose_run.png"),
            pose_jump: load("poses/pose_jump.png"),
            pose_punch: load("poses/pose_punch.png"),
            pose_kick: load("poses/pose_kick.png"),
            pose_dodge: load("poses/pose_dodge.png"),
            pose_powerup: load("poses/pose_powerup.png"),
            head: load("head.png"),
            torso: load("torso.png"),
            arm_upper: load("arm_upper.png"),
            arm_lower: load("arm_lower.png"),
            leg_upper: load("leg_upper.png"),
            leg_lower: load("leg_lower.png"),
            boot: load("boot.png"),
            diagnostics: Vec::new(),
        };
        Self { diagnostics, ..rig }
    }

    pub fn active_pose(&self, action: anime_rig::Action) -> Option<&Pixmap> {
        let chosen = match action {
            anime_rig::Action::Walk => self.pose_walk.as_ref(),
            anime_rig::Action::Run => self.pose_run.as_ref(),
            anime_rig::Action::Jump => self.pose_jump.as_ref(),
            anime_rig::Action::Punch => self.pose_punch.as_ref(),
            anime_rig::Action::Kick => self.pose_kick.as_ref(),
            anime_rig::Action::Dodge => self.pose_dodge.as_ref(),
            anime_rig::Action::PowerUp => self.pose_powerup.as_ref(),
            _ => None,
        };
        chosen.or(self.full_body.as_ref())
    }

    /// Verdadeiro quando há algo desenhável como personagem: corpo
    /// inteiro, qualquer pose ou qualquer parte em camadas. `boot.png`
    /// SOZINHO não conta (senão o personagem some: o caminho sprite era
    /// escolhido e nada era desenhado); a bota só entra como complemento
    /// do modo em camadas.
    pub fn has_any(&self) -> bool {
        self.full_body.is_some()
            || self.pose_walk.is_some()
            || self.pose_run.is_some()
            || self.pose_jump.is_some()
            || self.pose_punch.is_some()
            || self.pose_kick.is_some()
            || self.pose_dodge.is_some()
            || self.pose_powerup.is_some()
            || self.head.is_some()
            || self.torso.is_some()
            || self.arm_upper.is_some()
            || self.arm_lower.is_some()
            || self.leg_upper.is_some()
            || self.leg_lower.is_some()
    }
}

/// Draw a PNG limb/part stretched & rotated between skeleton joint `a` and joint `b`.
pub fn draw_sprite_bone(
    pixmap: &mut Pixmap,
    sprite: &Pixmap,
    a: Vec2,
    b: Vec2,
    thickness_scale: f32,
) {
    let delta = b - a;
    let bone_len = delta.length().max(1.0);
    let angle_deg = delta.y.atan2(delta.x).to_degrees() - 90.0;

    let sw = sprite.width() as f32;
    let sh = sprite.height() as f32;
    if sw < 1.0 || sh < 1.0 {
        return;
    }

    let sy = bone_len / sh;
    let sx = sy * thickness_scale;

    let tf = Transform::from_translate(-sw * 0.5, 0.0)
        .post_scale(sx, sy)
        .post_rotate(angle_deg)
        .post_translate(a.x, a.y);

    let paint = PixmapPaint {
        quality: FilterQuality::Bilinear,
        opacity: 1.0,
        ..PixmapPaint::default()
    };
    pixmap.draw_pixmap(0, 0, sprite.as_ref(), &paint, tf, None);
}

/// Render a full character using its layered PNG `SpriteRig`
/// with joint overlap to avoid gaps at neck, waist, shoulders, and knees.
pub fn draw_sprite_character(
    pixmap: &mut Pixmap,
    ch: &CharacterState,
    rig: &SpriteRig,
    offset: Vec2,
) {
    let p = &ch.pose;
    let anchor = ch.pos + offset;

    // Intact full-body / flipbook pose-switching mode: switches automatically between
    // real drawn action poses (`poses/pose_*.png`) with zero broken joints!
    if let Some(body) = rig.active_pose(ch.action) {
        let bw = body.width() as f32;
        let bh = body.height() as f32;
        let target_h = 330.0 * ch.config.height_scale;
        let base_scale = target_h / bh.max(1.0);
        let sx = base_scale * p.scale_x * if ch.facing < 0.0 { -1.0 } else { 1.0 };
        let sy = base_scale * p.scale_y;

        // Ground contact shadow that shrinks & softens when jumping
        let ground_y = ch.ground_y + offset.y + 4.0;
        let height_above = (ch.ground_y - ch.pos.y).max(0.0);
        let shadow_factor = (1.0 - height_above / 360.0).clamp(0.32, 1.0);
        if let Some(shadow_path) =
            tiny_skia::PathBuilder::from_circle(anchor.x, ground_y, 46.0 * shadow_factor)
        {
            let mut sp = tiny_skia::Paint::default();
            sp.set_color_rgba8(10, 12, 22, (115.0 * shadow_factor) as u8);
            sp.anti_alias = true;
            pixmap.fill_path(
                &shadow_path,
                &sp,
                tiny_skia::FillRule::Winding,
                Transform::identity(),
                None,
            );
        }

        // Rhythmic stride bob & breathing
        let bob = match ch.action {
            anime_rig::Action::Walk => (ch.action_time * 7.5).sin().abs() * -8.0,
            anime_rig::Action::Run => (ch.action_time * 14.0).sin().abs() * -16.0,
            anime_rig::Action::PowerUp => (ch.action_time * 18.0).sin() * 3.5,
            _ => (ch.action_time * 2.4).sin() * 3.5,
        };
        let lean_deg = match ch.action {
            anime_rig::Action::Run => 11.0 * ch.facing,
            anime_rig::Action::Punch => {
                if ch.action_time < 0.14 {
                    -8.0 * ch.facing
                } else {
                    13.0 * ch.facing
                }
            }
            anime_rig::Action::Kick => {
                if ch.action_time < 0.15 {
                    -6.0 * ch.facing
                } else {
                    -12.0 * ch.facing
                }
            }
            anime_rig::Action::HitReact => -14.0 * ch.facing,
            anime_rig::Action::KnockedOut => -30.0 * ch.facing,
            anime_rig::Action::Dodge => -16.0 * ch.facing,
            _ => (p.torso_angle * 16.0).clamp(-10.0, 10.0),
        };

        // Subtle anime afterimage / motion smear ghost during fast actions
        if matches!(
            ch.action,
            anime_rig::Action::Run
                | anime_rig::Action::Punch
                | anime_rig::Action::Kick
                | anime_rig::Action::Dodge
        ) {
            let ghost_tf = Transform::from_translate(-bw * 0.5, -bh)
                .post_scale(sx, sy)
                .post_rotate(lean_deg)
                .post_translate(anchor.x - ch.facing * 20.0, anchor.y + bob);
            let ghost_paint = PixmapPaint {
                quality: FilterQuality::Bilinear,
                opacity: 0.28,
                ..PixmapPaint::default()
            };
            pixmap.draw_pixmap(0, 0, body.as_ref(), &ghost_paint, ghost_tf, None);
        }

        // 2D Mesh Strip Skinning (60 ultra-fine overlapping strips for cinema-smooth curves):
        // feet stay locked to ground while spine, chest, and head flow naturally with follow-through.
        let strips = 60_usize;
        let strip_h = (bh / strips as f32).max(1.0);
        let t = ch.action_time;
        let breath_chest = (t * 2.6).sin() * 0.022;
        let sway_amp = match ch.action {
            anime_rig::Action::Walk => 6.0 * ch.facing,
            anime_rig::Action::Run => 13.0 * ch.facing,
            anime_rig::Action::Punch | anime_rig::Action::Kick => 14.0 * ch.facing,
            anime_rig::Action::PowerUp => 4.0 * ch.facing,
            _ => 2.5 * ch.facing,
        };
        let paint = PixmapPaint {
            quality: FilterQuality::Bilinear,
            opacity: 1.0,
            ..PixmapPaint::default()
        };

        for i in 0..strips {
            let y0 = (i as f32 * strip_h).floor() as u32;
            let y1 = (((i + 1) as f32 * strip_h).ceil() as u32 + 1).min(body.height());
            let sh = y1.saturating_sub(y0);
            if sh == 0 {
                continue;
            }
            // Normalized height from feet (0.0) to top of head (1.0)
            let v = 1.0 - (y0 as f32 / bh);
            // Smooth S-curve bend with natural head follow-through lag
            let bend_x = (v * v) * sway_amp * (t * 4.2 - v * 1.4).sin();
            let chest_w = if v > 0.45 && v < 0.80 {
                1.0 + breath_chest * ((v - 0.45) / 0.35 * std::f32::consts::PI).sin()
            } else {
                1.0
            };

            let dst_y = anchor.y + bob - (bh - y0 as f32) * sy;
            let src_rect = tiny_skia::IntRect::from_xywh(0, y0 as i32, body.width(), sh);
            if let (Some(rect), Some(sub)) = (src_rect, body.clone_rect(src_rect.unwrap())) {
                let _ = rect;
                let tf = Transform::from_translate(-bw * 0.5, 0.0)
                    .post_scale(sx * chest_w, sy)
                    .post_rotate(lean_deg * v)
                    .post_translate(anchor.x + bend_x, dst_y);
                pixmap.draw_pixmap(0, 0, sub.as_ref(), &paint, tf, None);
            }
        }
        return;
    }

    let s = 1.42_f32; // Bigger, clearer presence on screen
    let anchor = ch.pos + offset;
    let sc = |pt: Vec2| anchor + (pt - ch.pos) * s;

    let hip = sc(p.hip);
    let shoulder = sc(p.shoulder);
    let head = sc(p.head);

    if let Some(ref leg) = rig.leg_upper {
        draw_sprite_bone(
            pixmap,
            leg,
            hip + Vec2::new(0.0, -8.0),
            sc(p.left_knee) + Vec2::new(0.0, 10.0),
            1.18,
        );
    }
    if let Some(ref shin) = rig.leg_lower {
        draw_sprite_bone(
            pixmap,
            shin,
            sc(p.left_knee) + Vec2::new(0.0, -8.0),
            sc(p.left_foot) + Vec2::new(0.0, 6.0),
            1.15,
        );
    }
    if let Some(ref arm) = rig.arm_upper {
        draw_sprite_bone(
            pixmap,
            arm,
            shoulder + Vec2::new(0.0, -6.0),
            sc(p.left_elbow) + Vec2::new(0.0, 8.0),
            1.15,
        );
    }
    if let Some(ref fa) = rig.arm_lower {
        draw_sprite_bone(
            pixmap,
            fa,
            sc(p.left_elbow) + Vec2::new(0.0, -6.0),
            sc(p.left_hand) + Vec2::new(0.0, 6.0),
            1.12,
        );
    }
    if let Some(ref torso) = rig.torso {
        // Generous overlap top & bottom closes neck and waist gaps completely
        draw_sprite_bone(
            pixmap,
            torso,
            shoulder + Vec2::new(0.0, -14.0),
            hip + Vec2::new(0.0, 18.0),
            1.32,
        );
    }
    if let Some(ref leg) = rig.leg_upper {
        draw_sprite_bone(
            pixmap,
            leg,
            hip + Vec2::new(0.0, -8.0),
            sc(p.right_knee) + Vec2::new(0.0, 10.0),
            1.18,
        );
    }
    if let Some(ref shin) = rig.leg_lower {
        draw_sprite_bone(
            pixmap,
            shin,
            sc(p.right_knee) + Vec2::new(0.0, -8.0),
            sc(p.right_foot) + Vec2::new(0.0, 6.0),
            1.15,
        );
    }
    if let Some(ref arm) = rig.arm_upper {
        draw_sprite_bone(
            pixmap,
            arm,
            shoulder + Vec2::new(0.0, -6.0),
            sc(p.right_elbow) + Vec2::new(0.0, 8.0),
            1.15,
        );
    }
    if let Some(ref fa) = rig.arm_lower {
        draw_sprite_bone(
            pixmap,
            fa,
            sc(p.right_elbow) + Vec2::new(0.0, -6.0),
            sc(p.right_hand) + Vec2::new(0.0, 6.0),
            1.12,
        );
    }
    if let Some(ref head_png) = rig.head {
        // Bottom extends down into collar/shoulders to seal neck seam
        let top = head + Vec2::new(0.0, -52.0);
        let bottom = shoulder + Vec2::new(0.0, 12.0);
        draw_sprite_bone(pixmap, head_png, top, bottom, 1.15);
    }
    if let Some(ref boot) = rig.boot {
        // Bota nos dois pés (complemento do modo em camadas).
        for foot in [sc(p.left_foot), sc(p.right_foot)] {
            draw_sprite_bone(
                pixmap,
                boot,
                foot + Vec2::new(0.0, -16.0),
                foot + Vec2::new(10.0 * ch.facing, 4.0),
                1.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "anime-fx-sprite-test-{}-{}",
            std::process::id(),
            name
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("poses")).unwrap();
        dir
    }

    fn save_png(path: &Path) {
        let mut pixmap = Pixmap::new(8, 8).unwrap();
        pixmap.fill(tiny_skia::Color::from_rgba8(200, 40, 40, 255));
        pixmap.save_png(path).unwrap();
    }

    #[test]
    fn test_has_any_includes_all_poses_and_boot_alone_does_not_hide() {
        // Só pose de soco: antes o has_any ignorava e caía no vetor.
        let dir = temp_dir("punch");
        save_png(&dir.join("poses/pose_punch.png"));
        let rig = SpriteRig::load_dir(&dir);
        assert!(rig.pose_punch.is_some());
        assert!(
            rig.has_any(),
            "pose de soco deveria contar como rig utilizável"
        );
        assert!(rig.diagnostics.is_empty());

        // Só boot.png: NÃO é rig utilizável (personagem vetorial aparece).
        let dir = temp_dir("boot");
        save_png(&dir.join("boot.png"));
        let rig = SpriteRig::load_dir(&dir);
        assert!(rig.boot.is_some());
        assert!(
            !rig.has_any(),
            "boot sozinho não pode esconder o personagem"
        );

        // Diretório vazio: sem rig e sem diagnóstico (ausente é opcional).
        let dir = temp_dir("empty");
        let rig = SpriteRig::load_dir(&dir);
        assert!(!rig.has_any());
        assert!(rig.diagnostics.is_empty());
    }

    #[test]
    fn test_invalid_png_reports_diagnostic() {
        let dir = temp_dir("invalid");
        std::fs::write(dir.join("full_body.png"), b"isto nao e um png").unwrap();
        save_png(&dir.join("head.png"));
        let rig = SpriteRig::load_dir(&dir);
        assert!(rig.full_body.is_none());
        assert!(rig.head.is_some());
        assert_eq!(rig.diagnostics.len(), 1);
        assert!(
            rig.diagnostics[0].contains("full_body.png"),
            "diagnóstico deveria nomear o arquivo: {}",
            rig.diagnostics[0]
        );
    }
}
