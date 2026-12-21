use anime_core::{solve_ik_2bone, Color, Spring1D, Vec2, VerletChain, Viseme, GRAVITY};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VisualStyle {
    #[default]
    AnimeShonen,
    Cartoon2D,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Action {
    #[default]
    Idle,
    Walk,
    Run,
    Jump,
    Punch,
    Kick,
    Dodge,
    HitReact,
    PowerUp,
    Sit,
    Wave,
    Crouch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterConfig {
    pub id: String,
    pub name: String,
    pub style: VisualStyle,
    pub skin: Color,
    pub hair: Color,
    pub outfit_primary: Color,
    pub outfit_secondary: Color,
    pub eye_color: Color,
    pub aura_color: Color,
    pub height_scale: f32,
    pub has_cape: bool,
}

impl CharacterConfig {
    pub fn shonen_hero(id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            style: VisualStyle::AnimeShonen,
            skin: Color::rgb(245, 206, 178),
            hair: Color::rgb(30, 35, 58),
            outfit_primary: Color::rgb(230, 75, 45),
            outfit_secondary: Color::rgb(35, 55, 110),
            eye_color: Color::rgb(40, 140, 235),
            aura_color: Color::rgba(80, 195, 255, 170),
            height_scale: 1.0,
            has_cape: true,
        }
    }

    pub fn shonen_rival(id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            style: VisualStyle::AnimeShonen,
            skin: Color::rgb(240, 205, 185),
            hair: Color::rgb(225, 225, 240),
            outfit_primary: Color::rgb(65, 38, 125),
            outfit_secondary: Color::rgb(25, 25, 40),
            eye_color: Color::rgb(225, 55, 65),
            aura_color: Color::rgba(195, 70, 255, 175),
            height_scale: 1.03,
            has_cape: true,
        }
    }

    pub fn cartoon_classic(id: &str, name: &str) -> Self {
        Self {
            id: id.to_string(),
            name: name.to_string(),
            style: VisualStyle::Cartoon2D,
            skin: Color::rgb(255, 217, 65),
            hair: Color::rgb(65, 42, 24),
            outfit_primary: Color::rgb(60, 165, 235),
            outfit_secondary: Color::rgb(45, 70, 110),
            eye_color: Color::rgb(20, 20, 20),
            aura_color: Color::rgba(255, 230, 80, 150),
            height_scale: 0.96,
            has_cape: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Pose {
    pub hip: Vec2,
    pub shoulder: Vec2,
    pub head: Vec2,
    pub torso_angle: f32,
    pub head_angle: f32,
    pub left_elbow: Vec2,
    pub left_hand: Vec2,
    pub right_elbow: Vec2,
    pub right_hand: Vec2,
    pub left_knee: Vec2,
    pub left_foot: Vec2,
    pub right_knee: Vec2,
    pub right_foot: Vec2,
    pub scale_x: f32,
    pub scale_y: f32,
    pub blink: f32,
    pub viseme: Viseme,
    pub smear_active: bool,
    pub smear_from: Vec2,
    pub smear_to: Vec2,
    pub impact_triggered: bool,
    pub aura_intensity: f32,
}

#[derive(Debug, Clone)]
pub struct CharacterState {
    pub config: CharacterConfig,
    pub pos: Vec2,
    pub vel: Vec2,
    pub facing: f32, // 1.0 = right, -1.0 = left
    pub action: Action,
    pub action_time: f32,
    pub grounded: bool,
    pub ground_y: f32,
    pub viseme: Viseme,
    pub aura_level: f32,
    pub blink_timer: f32,
    pub blink_amount: f32,
    pub squash_spring: Spring1D,
    pub hair_chain: VerletChain,
    pub cape_chain: VerletChain,
    pub damage: f32,
    pub bruises: u32,
    pub scratches: u32,
    pub left_arm_intact: bool,
    pub right_arm_intact: bool,
    pub left_leg_intact: bool,
    pub right_leg_intact: bool,
    pub pose: Pose,
}

impl CharacterState {
    pub fn new(config: CharacterConfig, pos: Vec2, facing: f32, ground_y: f32) -> Self {
        let hair_chain = VerletChain::new(pos + Vec2::new(0.0, -180.0), 5, 14.0, 0.75);
        let cape_chain = VerletChain::new(pos + Vec2::new(0.0, -135.0), 6, 18.0, 1.05);
        let mut s = Self {
            config,
            pos,
            vel: Vec2::ZERO,
            facing: if facing >= 0.0 { 1.0 } else { -1.0 },
            action: Action::Idle,
            action_time: 0.0,
            grounded: true,
            ground_y,
            viseme: Viseme::Closed,
            aura_level: 0.0,
            blink_timer: 2.2,
            blink_amount: 0.0,
            damage: 0.0,
            bruises: 0,
            scratches: 0,
            left_arm_intact: true,
            right_arm_intact: true,
            left_leg_intact: true,
            right_leg_intact: true,
            squash_spring: Spring1D::new(1.0, 220.0, 14.0),
            hair_chain,
            cape_chain,
            pose: Pose {
                hip: pos,
                shoulder: pos,
                head: pos,
                torso_angle: 0.0,
                head_angle: 0.0,
                left_elbow: pos,
                left_hand: pos,
                right_elbow: pos,
                right_hand: pos,
                left_knee: pos,
                left_foot: pos,
                right_knee: pos,
                right_foot: pos,
                scale_x: 1.0,
                scale_y: 1.0,
                blink: 0.0,
                viseme: Viseme::Closed,
                smear_active: false,
                smear_from: pos,
                smear_to: pos,
                impact_triggered: false,
                aura_intensity: 0.0,
            },
        };
        s.update_pose(0.0);
        s
    }

    pub fn set_action(&mut self, action: Action) {
        if self.action != action {
            self.action = action;
            self.action_time = 0.0;
            if action == Action::Jump && self.grounded {
                self.vel.y = -760.0;
                self.grounded = false;
                self.squash_spring.value = 1.24;
            }
        }
    }

    pub fn step_physics(&mut self, dt: f32) {
        self.action_time += dt;

        // Blink cycle
        self.blink_timer -= dt;
        if self.blink_timer <= 0.0 {
            self.blink_timer = 2.4 + ((self.pos.x.abs() * 0.013).sin().abs() * 2.1);
        }
        self.blink_amount = if self.blink_timer < 0.14 {
            1.0 - (self.blink_timer - 0.07).abs() / 0.07
        } else {
            0.0
        };

        // Gravity & ground collision
        if !self.grounded {
            self.vel.y += GRAVITY * dt;
        }
        self.pos += self.vel * dt;

        if self.pos.y >= self.ground_y {
            if !self.grounded && self.vel.y > 220.0 {
                // Landing squash
                self.squash_spring.value = 0.78;
            }
            self.pos.y = self.ground_y;
            self.vel.y = 0.0;
            self.grounded = true;
        }

        // Auto-recover from HitReact once grounded after recoil completes
        if self.action == Action::HitReact && self.grounded && self.action_time > 0.75 {
            self.set_action(Action::Idle);
        }

        // Ground friction when idling/punching
        if self.grounded
            && matches!(
                self.action,
                Action::Idle | Action::Punch | Action::Kick | Action::PowerUp | Action::HitReact
            )
        {
            self.vel.x *= (1.0 - 8.0 * dt).max(0.0);
        }

        let _ = self.squash_spring.step(1.0, dt);
        self.update_pose(dt);

        // Secondary motion: hair & cape Verlet simulation
        let wind = Vec2::new(-self.vel.x * 1.4 - self.facing * 45.0, -25.0 * self.aura_level);
        self.hair_chain.update(
            self.pose.head + Vec2::new(-self.facing * 14.0, -14.0),
            wind,
            dt,
        );
        if self.config.has_cape {
            self.cape_chain.update(
                self.pose.shoulder + Vec2::new(-self.facing * 12.0, 2.0),
                wind * 1.35,
                dt,
            );
        }
    }

    fn update_pose(&mut self, _dt: f32) {
        let s = self.config.height_scale;
        let f = self.facing;
        let t = self.action_time;

        let scale_y = self.squash_spring.value.clamp(0.7, 1.32);
        let scale_x = 1.0 / scale_y.sqrt();

        let leg_len1 = 44.0 * s;
        let leg_len2 = 44.0 * s;
        let arm_len1 = 36.0 * s;
        let arm_len2 = 34.0 * s;

        let mut hip_offset = Vec2::new(0.0, -86.0 * s * scale_y);
        let torso_angle;
        let mut head_angle = 0.0_f32;

        let mut lf_target = self.pos + Vec2::new(-16.0 * f * s, 0.0);
        let mut rf_target = self.pos + Vec2::new(16.0 * f * s, 0.0);
        let lh_target;
        let rh_target;

        let mut smear_active = false;
        let mut smear_from = Vec2::ZERO;
        let mut smear_to = Vec2::ZERO;
        let mut impact_triggered = false;

        match self.action {
            Action::Idle => {
                let breath = (t * 2.4).sin();
                hip_offset.y += breath * 3.0 * s;
                torso_angle = breath * 0.03 * f;
                // Natural relaxed arms hanging nearly straight with gentle breathing sway
                lh_target = Vec2::new(-14.0 * f * s, 66.0 * s - breath * 2.0);
                rh_target = Vec2::new(18.0 * f * s, 64.0 * s - breath * 2.0);
            }
            Action::Walk => {
                // Anatomical walk cycle: hip double-bounce, forward knee lift, opposite arm swing
                let phase = t * 7.2;
                let stride = 38.0 * s;
                let lift_l = (phase.cos().max(0.0)).powf(0.85) * 26.0 * s;
                let lift_r = ((-phase.cos()).max(0.0)).powf(0.85) * 26.0 * s;
                hip_offset.y += (phase * 2.0).sin().abs() * -7.5 * s;
                torso_angle = (0.07 + (phase * 2.0).cos() * 0.02) * f;
                head_angle = -0.04 * f;
                lf_target = self.pos + Vec2::new(phase.sin() * stride * f, -lift_l);
                rf_target = self.pos + Vec2::new(-phase.sin() * stride * f, -lift_r);
                // Relaxed elbow bend swinging opposite to legs
                lh_target = Vec2::new(-phase.sin() * 32.0 * f * s + 6.0 * f, 44.0 * s - phase.sin().abs() * 6.0);
                rh_target = Vec2::new(phase.sin() * 32.0 * f * s + 6.0 * f, 44.0 * s - phase.sin().abs() * 6.0);
            }
            Action::Run => {
                // Anatomical sprint: deeper forward lean, high heel recovery, sharp 90-deg arm pump
                let phase = t * 14.2;
                let stride = 58.0 * s;
                let lift_l = (phase.cos().max(0.0)).powf(0.75) * 48.0 * s;
                let lift_r = ((-phase.cos()).max(0.0)).powf(0.75) * 48.0 * s;
                hip_offset.y += (phase * 2.0).sin().abs() * -18.0 * s;
                torso_angle = 0.36 * f;
                head_angle = -0.22 * f;
                lf_target = self.pos + Vec2::new(phase.sin() * stride * f, -lift_l);
                rf_target = self.pos + Vec2::new(-phase.sin() * stride * f, -lift_r);
                lh_target = Vec2::new(-phase.sin() * 48.0 * f * s + 16.0 * f, 20.0 * s);
                rh_target = Vec2::new(phase.sin() * 48.0 * f * s + 16.0 * f, 20.0 * s);
            }
            Action::Jump => {
                torso_angle = 0.14 * f;
                lf_target = self.pos + Vec2::new(-24.0 * f * s, -22.0 * s);
                rf_target = self.pos + Vec2::new(26.0 * f * s, -12.0 * s);
                lh_target = Vec2::new(-32.0 * f * s, -22.0 * s);
                rh_target = Vec2::new(36.0 * f * s, -28.0 * s);
            }
            Action::Punch => {
                // Anticipation (0..0.14s) -> Strike (0.14..0.28s) -> Recovery
                if t < 0.14 {
                    let p = t / 0.14;
                    torso_angle = -0.22 * f * p;
                    rh_target = Vec2::new(-28.0 * f * s, 14.0 * s);
                    lh_target = Vec2::new(26.0 * f * s, 18.0 * s);
                } else if t < 0.28 {
                    let p = ((t - 0.14) / 0.08).min(1.0);
                    torso_angle = 0.32 * f * p;
                    rh_target = Vec2::new(92.0 * f * s, 4.0 * s);
                    lh_target = Vec2::new(-34.0 * f * s, 22.0 * s);
                    smear_active = true;
                    smear_from = Vec2::new(10.0 * f * s, 10.0 * s);
                    smear_to = rh_target;
                    if t >= 0.17 && t <= 0.21 {
                        impact_triggered = true;
                    }
                } else {
                    torso_angle = 0.12 * f;
                    rh_target = Vec2::new(40.0 * f * s, 22.0 * s);
                    lh_target = Vec2::new(-20.0 * f * s, 30.0 * s);
                }
                lf_target = self.pos + Vec2::new(-34.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(32.0 * f * s, 0.0);
            }
            Action::Kick => {
                // Anatomical high kick: chamber (0..0.14) -> snap extension (0.14..0.30) -> recoil/plant
                if t < 0.14 {
                    torso_angle = -0.14 * f;
                    hip_offset.y += -4.0 * s;
                    rf_target = self.pos + Vec2::new(14.0 * f * s, -36.0 * s);
                    lh_target = Vec2::new(-28.0 * f * s, 18.0 * s);
                    rh_target = Vec2::new(26.0 * f * s, 20.0 * s);
                } else if t < 0.30 {
                    torso_angle = -0.38 * f;
                    head_angle = 0.22 * f;
                    rf_target = self.pos + Vec2::new(92.0 * f * s, -94.0 * s);
                    smear_active = true;
                    smear_from = self.pos + Vec2::new(24.0 * f * s, -34.0 * s);
                    smear_to = rf_target;
                    if t >= 0.18 && t <= 0.23 {
                        impact_triggered = true;
                    }
                    lh_target = Vec2::new(-38.0 * f * s, 12.0 * s);
                    rh_target = Vec2::new(26.0 * f * s, 32.0 * s);
                } else {
                    torso_angle = -0.08 * f;
                    rf_target = self.pos + Vec2::new(24.0 * f * s, 0.0);
                    lh_target = Vec2::new(-22.0 * f * s, 30.0 * s);
                    rh_target = Vec2::new(22.0 * f * s, 32.0 * s);
                }
                lf_target = self.pos + Vec2::new(-16.0 * f * s, 0.0);
            }
            Action::Dodge => {
                torso_angle = -0.52 * f;
                hip_offset.y += 18.0 * s;
                lf_target = self.pos + Vec2::new(-40.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(28.0 * f * s, 0.0);
                lh_target = Vec2::new(-30.0 * f * s, 22.0 * s);
                rh_target = Vec2::new(24.0 * f * s, 30.0 * s);
            }
            Action::HitReact => {
                // Sharp recoil that smoothly recovers back to upright guard posture
                let rec = (1.0 - (t / 0.75).clamp(0.0, 1.0)).powf(1.4);
                let wobble = (t * 28.0).sin() * 4.0 * rec;
                torso_angle = -0.28 * f * rec;
                head_angle = -0.18 * f * rec;
                hip_offset.y += 12.0 * s * rec;
                hip_offset.x += -10.0 * f * rec + wobble;
                lf_target = self.pos + Vec2::new(-28.0 * f * s * rec - 16.0 * f * s * (1.0 - rec), 0.0);
                rf_target = self.pos + Vec2::new(18.0 * f * s, 0.0);
                lh_target = Vec2::new(-26.0 * f * s, 18.0 * s + 22.0 * s * (1.0 - rec));
                rh_target = Vec2::new(22.0 * f * s, 18.0 * s + 18.0 * s * (1.0 - rec));
            }
            Action::PowerUp => {
                let pulse = (t * 16.0).sin();
                torso_angle = -0.06 * f;
                hip_offset.y += 6.0 * s + pulse * 2.5;
                lf_target = self.pos + Vec2::new(-30.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(30.0 * f * s, 0.0);
                lh_target = Vec2::new(-44.0 * f * s, 32.0 * s);
                rh_target = Vec2::new(44.0 * f * s, 32.0 * s);
                self.aura_level = (self.aura_level + 0.05).min(1.0);
            }
            Action::Sit => {
                let breath = (t * 2.0).sin();
                hip_offset.y += 38.0 * s + breath * 1.5;
                torso_angle = -0.05 * f;
                lf_target = self.pos + Vec2::new(34.0 * f * s, -4.0 * s);
                rf_target = self.pos + Vec2::new(46.0 * f * s, -2.0 * s);
                lh_target = Vec2::new(14.0 * f * s, 42.0 * s);
                rh_target = Vec2::new(26.0 * f * s, 40.0 * s);
            }
            Action::Wave => {
                let wave = (t * 10.0).sin();
                torso_angle = 0.02 * f;
                lh_target = Vec2::new(-22.0 * f * s, 44.0 * s);
                rh_target = Vec2::new((34.0 + wave * 12.0) * f * s, -26.0 * s);
            }
            Action::Crouch => {
                let breath = (t * 3.0).sin();
                hip_offset.y += 32.0 * s + breath * 2.0;
                torso_angle = 0.28 * f;
                head_angle = -0.18 * f;
                lf_target = self.pos + Vec2::new(-28.0 * f * s, 0.0);
                rf_target = self.pos + Vec2::new(24.0 * f * s, 0.0);
                lh_target = Vec2::new(-18.0 * f * s, 32.0 * s);
                rh_target = Vec2::new(26.0 * f * s, 30.0 * s);
            }
        }

        let hip = self.pos + hip_offset;
        let torso_vec = Vec2::new(0.0, -66.0 * s * scale_y).rotate(torso_angle);
        let shoulder = hip + torso_vec;
        let head = shoulder + Vec2::new(0.0, -34.0 * s).rotate(torso_angle + head_angle);

        // Anatomical IK bend directions (Y-down screen coords):
        // knees bend FORWARD (-f), elbows bend BACKWARD (+f)
        let (left_knee, left_foot) = solve_ik_2bone(hip, lf_target, leg_len1, leg_len2, -f);
        let (right_knee, right_foot) = solve_ik_2bone(hip, rf_target, leg_len1, leg_len2, -f);

        let (left_elbow, left_hand) =
            solve_ik_2bone(shoulder, shoulder + lh_target, arm_len1, arm_len2, f);
        let (right_elbow, right_hand) =
            solve_ik_2bone(shoulder, shoulder + rh_target, arm_len1, arm_len2, f);

        self.pose = Pose {
            hip,
            shoulder,
            head,
            torso_angle,
            head_angle,
            left_elbow,
            left_hand,
            right_elbow,
            right_hand,
            left_knee,
            left_foot,
            right_knee,
            right_foot,
            scale_x,
            scale_y,
            blink: self.blink_amount,
            viseme: self.viseme,
            smear_active,
            smear_from: shoulder + smear_from,
            smear_to: shoulder + smear_to,
            impact_triggered,
            aura_intensity: self.aura_level,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_jump_and_land_physics() {
        let mut c = CharacterState::new(
            CharacterConfig::shonen_hero("hero", "Kaito"),
            Vec2::new(200.0, 500.0),
            1.0,
            500.0,
        );
        c.set_action(Action::Jump);
        for _ in 0..120 {
            c.step_physics(1.0 / 120.0);
        }
        assert!(c.grounded, "Character should land back on ground");
        assert!((c.pos.y - 500.0).abs() < 0.01);
    }

    #[test]
    fn test_punch_triggers_impact() {
        let mut c = CharacterState::new(
            CharacterConfig::shonen_rival("rival", "Ren"),
            Vec2::new(400.0, 500.0),
            -1.0,
            500.0,
        );
        c.set_action(Action::Punch);
        let mut saw_impact = false;
        for _ in 0..40 {
            c.step_physics(1.0 / 120.0);
            if c.pose.impact_triggered {
                saw_impact = true;
            }
        }
        assert!(saw_impact);
    }
}
