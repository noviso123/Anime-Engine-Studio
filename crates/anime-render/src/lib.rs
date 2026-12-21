use anime_audio::{
    analyze_lipsync, apply_dsp, load_wav_mono, synth_anime_bgm, synth_sfx, synthesize_windows_tts,
    AudioTrack, SfxKind, VoiceDsp, SAMPLE_RATE,
};
use anime_core::{Color, Vec2, Viseme, DEFAULT_FPS, PHYSICS_SUBSTEPS};
use anime_fx::{render_frame_with_rigs, Camera, CameraMode, FxSystem, SpriteRig};
use anime_rig::{Action, CharacterConfig, CharacterState, VisualStyle};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use tiny_skia::Pixmap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptActor {
    pub id: String,
    pub name: String,
    pub style: VisualStyle,
    pub x: f32,
    pub facing: f32,
    pub has_cape: bool,
    pub dsp: VoiceDsp,
    pub primary_color: [u8; 3],
    pub secondary_color: [u8; 3],
    pub hair_color: [u8; 3],
    pub skin_color: [u8; 3],
    pub aura_color: [u8; 3],
    #[serde(default)]
    pub sprite_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptEvent {
    pub time: f32,
    pub actor: String,
    pub action: Action,
    #[serde(default)]
    pub move_vx: f32,
    #[serde(default)]
    pub say: Option<String>,
    #[serde(default)]
    pub wav_path: Option<String>,
    #[serde(default)]
    pub sfx: Option<SfxKind>,
    #[serde(default)]
    pub speed_lines: Option<f32>,
    #[serde(default)]
    pub impact_flash: Option<f32>,
    #[serde(default)]
    pub camera: Option<CameraMode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeScript {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration: f32,
    pub actors: Vec<ScriptActor>,
    pub events: Vec<ScriptEvent>,
}

impl EpisodeScript {
    pub fn demo() -> Self {
        Self {
            title: "Duelo de Anime - Demo".to_string(),
            width: 1280,
            height: 720,
            fps: DEFAULT_FPS,
            duration: 6.0,
            actors: vec![
                ScriptActor {
                    id: "kaito".to_string(),
                    name: "Kaito".to_string(),
                    style: VisualStyle::AnimeShonen,
                    x: 280.0,
                    facing: 1.0,
                    has_cape: true,
                    dsp: VoiceDsp {
                        pitch_ratio: 1.06,
                        drive: 0.05,
                        echo_delay_ms: 45.0,
                        echo_mix: 0.12,
                        gain: 1.0,
                    },
                    primary_color: [230, 75, 45],
                    secondary_color: [35, 55, 110],
                    hair_color: [28, 32, 54],
                    skin_color: [245, 206, 178],
                    aura_color: [80, 195, 255],
                    sprite_dir: None,
                },
                ScriptActor {
                    id: "ren".to_string(),
                    name: "Ren".to_string(),
                    style: VisualStyle::Cartoon2D,
                    x: 980.0,
                    facing: -1.0,
                    has_cape: false,
                    dsp: VoiceDsp {
                        pitch_ratio: 0.86,
                        drive: 0.12,
                        echo_delay_ms: 60.0,
                        echo_mix: 0.16,
                        gain: 1.0,
                    },
                    primary_color: [70, 165, 235],
                    secondary_color: [45, 65, 110],
                    hair_color: [65, 42, 24],
                    skin_color: [255, 217, 65],
                    aura_color: [255, 215, 70],
                    sprite_dir: None,
                },
            ],
            events: vec![
                ScriptEvent {
                    time: 0.1,
                    actor: "kaito".to_string(),
                    action: Action::PowerUp,
                    move_vx: 0.0,
                    say: Some("Agora vamos ver o poder real!".to_string()),
                    wav_path: None,
                    sfx: Some(SfxKind::PowerAura),
                    speed_lines: Some(0.55),
                    impact_flash: None,
                    camera: None,
                },
                ScriptEvent {
                    time: 1.6,
                    actor: "kaito".to_string(),
                    action: Action::Run,
                    move_vx: 360.0,
                    say: None,
                    wav_path: None,
                    sfx: Some(SfxKind::Whoosh),
                    speed_lines: Some(0.85),
                    impact_flash: None,
                    camera: None,
                },
                ScriptEvent {
                    time: 2.3,
                    actor: "ren".to_string(),
                    action: Action::Walk,
                    move_vx: -140.0,
                    say: Some("Nada mal!".to_string()),
                    wav_path: None,
                    sfx: Some(SfxKind::Footstep),
                    speed_lines: None,
                    impact_flash: None,
                    camera: None,
                },
                ScriptEvent {
                    time: 3.1,
                    actor: "kaito".to_string(),
                    action: Action::Punch,
                    move_vx: 40.0,
                    say: None,
                    wav_path: None,
                    sfx: Some(SfxKind::PunchImpact),
                    speed_lines: Some(1.0),
                    impact_flash: Some(0.95),
                    camera: None,
                },
                ScriptEvent {
                    time: 3.3,
                    actor: "ren".to_string(),
                    action: Action::HitReact,
                    move_vx: 260.0,
                    say: None,
                    wav_path: None,
                    sfx: Some(SfxKind::Explosion),
                    speed_lines: Some(0.4),
                    impact_flash: None,
                    camera: None,
                },
                ScriptEvent {
                    time: 4.1,
                    actor: "kaito".to_string(),
                    action: Action::Jump,
                    move_vx: -110.0,
                    say: None,
                    wav_path: None,
                    sfx: Some(SfxKind::Whoosh),
                    speed_lines: None,
                    impact_flash: None,
                    camera: None,
                },
                ScriptEvent {
                    time: 4.9,
                    actor: "ren".to_string(),
                    action: Action::Idle,
                    move_vx: 0.0,
                    say: None,
                    wav_path: None,
                    sfx: None,
                    speed_lines: None,
                    impact_flash: None,
                    camera: None,
                },
            ],
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read script {}", path.display()))?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if ext == "toml" {
            Ok(toml::from_str(&content)?)
        } else {
            Ok(serde_json::from_str(&content)?)
        }
    }

    pub fn save_json(&self, path: &Path) -> Result<()> {
        let s = serde_json::to_string_pretty(self)?;
        std::fs::write(path, s)?;
        Ok(())
    }
}

pub fn render_episode_mp4(script: &EpisodeScript, output_mp4: &Path, use_tts: bool) -> Result<()> {
    let w = script.width;
    let h = script.height;
    let fps = script.fps.max(12);
    let ground_y = h as f32 * 0.80;
    let total_frames = (script.duration * fps as f32).ceil() as usize;

    let temp_dir = output_mp4
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("_anime_tmp");
    std::fs::create_dir_all(&temp_dir)?;
    let audio_path = temp_dir.join("mix.wav");

    // 1. Build characters
    let mut actors: Vec<CharacterState> = script
        .actors
        .iter()
        .map(|a| {
            let cfg = CharacterConfig {
                id: a.id.clone(),
                name: a.name.clone(),
                style: a.style,
                skin: Color::rgb(a.skin_color[0], a.skin_color[1], a.skin_color[2]),
                hair: Color::rgb(a.hair_color[0], a.hair_color[1], a.hair_color[2]),
                outfit_primary: Color::rgb(a.primary_color[0], a.primary_color[1], a.primary_color[2]),
                outfit_secondary: Color::rgb(
                    a.secondary_color[0],
                    a.secondary_color[1],
                    a.secondary_color[2],
                ),
                eye_color: Color::rgb(35, 130, 230),
                aura_color: Color::rgba(a.aura_color[0], a.aura_color[1], a.aura_color[2], 185),
                height_scale: 1.0,
                has_cape: a.has_cape,
            };
            CharacterState::new(cfg, Vec2::new(a.x, ground_y), a.facing, ground_y)
        })
        .collect();

    let rigs: Vec<Option<SpriteRig>> = script
        .actors
        .iter()
        .map(|a| a.sprite_dir.as_deref().map(|d| SpriteRig::load_dir(Path::new(d))))
        .collect();

    // 2. Build audio track (BGM + rain ambience + SFX + voices) + lip-sync map
    let mut audio = AudioTrack::new(script.duration, SAMPLE_RATE);
    let bgm = synth_anime_bgm(script.duration, SAMPLE_RATE, 777);
    audio.mix_at(0.0, &bgm, 0.75);
    let mut lipsync_map: HashMap<String, Vec<(usize, Viseme)>> = HashMap::new();
    let actor_dsp: HashMap<String, VoiceDsp> = script
        .actors
        .iter()
        .map(|a| (a.id.clone(), a.dsp.clone()))
        .collect();

    for (idx, ev) in script.events.iter().enumerate() {
        if let Some(sfx_kind) = ev.sfx {
            let clip = synth_sfx(sfx_kind, SAMPLE_RATE, 100 + idx as u64 * 17);
            audio.mix_at(ev.time, &clip, 0.85);
        }

        let voice_samples = if let Some(ref wp) = ev.wav_path {
            load_wav_mono(Path::new(wp)).ok().map(|(s, _)| s)
        } else if use_tts {
            if let Some(ref text) = ev.say {
                let tts_wav = temp_dir.join(format!("tts_{idx}.wav"));
                let rate = if ev.actor == "kaito" { 1 } else { -1 };
                if synthesize_windows_tts(text, &tts_wav, rate).is_ok() {
                    load_wav_mono(&tts_wav).ok().map(|(s, _)| s)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        if let Some(raw_voice) = voice_samples {
            let dsp = actor_dsp.get(&ev.actor).cloned().unwrap_or_default();
            let processed = apply_dsp(&raw_voice, SAMPLE_RATE, &dsp);
            audio.mix_at(ev.time, &processed, 1.0);
            let visemes = analyze_lipsync(&processed, SAMPLE_RATE, fps);
            let start_frame = (ev.time * fps as f32) as usize;
            let entry = lipsync_map.entry(ev.actor.clone()).or_default();
            for (fi, v) in visemes.into_iter().enumerate() {
                entry.push((start_frame + fi, v));
            }
        }
    }
    audio.save_wav(&audio_path)?;

    // 3. Pipe raw RGBA frames into FFmpeg for fast MP4 encoding
    let mut ffmpeg = Command::new("ffmpeg")
        .args([
            "-y",
            "-f",
            "rawvideo",
            "-vcodec",
            "rawvideo",
            "-s",
            &format!("{w}x{h}"),
            "-pix_fmt",
            "rgba",
            "-r",
            &fps.to_string(),
            "-i",
            "-",
            "-i",
            audio_path.to_str().unwrap_or("mix.wav"),
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
            output_mp4.to_str().unwrap_or("out.mp4"),
        ])
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Failed to spawn FFmpeg. Ensure ffmpeg is on PATH.")?;

    let mut stdin = ffmpeg.stdin.take().context("Failed to open FFmpeg stdin")?;
    let mut pixmap = Pixmap::new(w, h).context("Failed to allocate pixmap")?;
    let mut fx = FxSystem::new(2026);
    let mut cam = Camera::default();
    let frame_dt = 1.0 / fps as f32;
    let sub_dt = frame_dt / PHYSICS_SUBSTEPS as f32;
    let mut next_event = 0usize;
    let mut events = script.events.clone();
    events.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    let mut hitstop_frames = 0u32;

    for frame in 0..total_frames {
        let time = frame as f32 * frame_dt;

        while next_event < events.len() && events[next_event].time <= time {
            let ev = &events[next_event];
            if let Some(a) = actors.iter_mut().find(|a| a.config.id == ev.actor) {
                a.set_action(ev.action);
                if ev.move_vx != 0.0 {
                    a.vel.x = ev.move_vx;
                } else if ev.action == Action::Run {
                    a.vel.x = 240.0 * a.facing;
                } else if ev.action == Action::Walk {
                    a.vel.x = 105.0 * a.facing;
                }
                if ev.action == Action::Run || ev.action == Action::Jump {
                    fx.spawn_dust(a.pos, 8);
                }
            }
            if let Some(mode) = ev.camera {
                cam.mode = mode;
                if let Some(a) = actors.iter().find(|a| a.config.id == ev.actor) {
                    cam.focus = Vec2::new(a.pos.x, a.pos.y - 140.0);
                }
                cam.target_zoom = match mode {
                    CameraMode::Wide => 1.0,
                    CameraMode::CloseUp => 1.65,
                    CameraMode::ImpactZoom => 1.95,
                };
            }
            if let Some(sl) = ev.speed_lines {
                cam.speed_lines = cam.speed_lines.max(sl);
            }
            if let Some(fl) = ev.impact_flash {
                cam.impact_flash = cam.impact_flash.max(fl);
                cam.shake = 1.0;
                hitstop_frames = 2;
            }
            next_event += 1;
        }

        // Update lip-sync visemes
        for a in &mut actors {
            a.viseme = Viseme::Closed;
            if let Some(list) = lipsync_map.get(&a.config.id) {
                if let Some((_, v)) = list.iter().find(|(f, _)| *f == frame) {
                    a.viseme = *v;
                }
            }
        }

        // Physics sub-stepping (paused briefly during hitstop)
        if hitstop_frames > 0 {
            hitstop_frames -= 1;
        } else {
            for _ in 0..PHYSICS_SUBSTEPS {
                for a in &mut actors {
                    a.step_physics(sub_dt);
                    if a.pose.impact_triggered {
                        // Impact FX are now spawned only on confirmed contact below
                    }
                }
                for i in 0..actors.len() {
                    if actors[i].pose.impact_triggered {
                        let strike_x = actors[i].pose.right_hand.x;
                        let strike_dir = actors[i].facing;
                        let is_heavy = actors[i].action == Action::Kick;
                        let hit_pos = if is_heavy {
                            actors[i].pose.right_foot
                        } else {
                            actors[i].pose.right_hand
                        };
                        let mut hit_any = false;
                        // Real physical knockback & airborne launch based on strike power
                        for j in 0..actors.len() {
                            if i == j {
                                continue;
                            }
                            let dx = actors[j].pos.x - strike_x;
                            if dx.abs() < 155.0 && (dx * strike_dir >= -35.0) {
                                hit_any = true;
                                actors[j].set_action(Action::HitReact);
                                actors[j].vel.x = strike_dir * if is_heavy { 560.0 } else { 340.0 };
                                actors[j].vel.y = if is_heavy { -440.0 } else { -210.0 };
                                actors[j].grounded = false;
                                actors[j].squash_spring.value = if is_heavy { 0.72 } else { 0.80 };
                                fx.spawn_dust(actors[j].pos, if is_heavy { 12 } else { 6 });
                            }
                        }
                        if hit_any {
                            fx.spawn_impact(hit_pos, actors[i].config.aura_color);
                            cam.shake = if is_heavy { 1.0 } else { 0.85 };
                            if is_heavy {
                                cam.impact_flash = 0.88;
                                hitstop_frames = hitstop_frames.max(3);
                            }
                        }
                    }
                }
                // Arena wall bounce so knocked-back fighters stay inside the screen
                let pad = 42.0_f32;
                let max_x = w as f32 - pad;
                for a in &mut actors {
                    if a.pos.x < pad {
                        a.pos.x = pad;
                        if a.vel.x < -120.0 {
                            a.vel.x = -a.vel.x * 0.45;
                            fx.spawn_dust(a.pos, 6);
                        } else {
                            a.vel.x = 0.0;
                        }
                    } else if a.pos.x > max_x {
                        a.pos.x = max_x;
                        if a.vel.x > 120.0 {
                            a.vel.x = -a.vel.x * 0.45;
                            fx.spawn_dust(a.pos, 6);
                        } else {
                            a.vel.x = 0.0;
                        }
                    }
                }
                // Solid actor-to-actor collision: prevent overlap AND stop walking-in-place
                let min_dist = 96.0;
                for i in 0..actors.len() {
                    for j in (i + 1)..actors.len() {
                        let dx = actors[j].pos.x - actors[i].pos.x;
                        if dx.abs() < min_dist {
                            let push = (min_dist - dx.abs()) * 0.5;
                            let dir = if dx >= 0.0 { 1.0 } else { -1.0 };
                            actors[i].pos.x -= dir * push;
                            actors[j].pos.x += dir * push;

                            if actors[i].vel.x * dir > 0.0 {
                                actors[i].vel.x = 0.0;
                                if matches!(actors[i].action, Action::Walk | Action::Run) {
                                    actors[i].set_action(Action::Idle);
                                }
                            }
                            if actors[j].vel.x * dir < 0.0 {
                                actors[j].vel.x = 0.0;
                                if matches!(actors[j].action, Action::Walk | Action::Run) {
                                    actors[j].set_action(Action::Idle);
                                }
                            }
                        }
                    }
                }
                fx.step(sub_dt);
            }
        }

        cam.zoom += (cam.target_zoom - cam.zoom) * 0.22;
        cam.shake *= 0.84;
        cam.speed_lines *= 0.94;
        cam.impact_flash *= 0.55;

        render_frame_with_rigs(&mut pixmap, w as f32, h as f32, ground_y, time, &cam, &actors, &rigs, &fx, None);
        stdin.write_all(pixmap.data())?;
    }

    drop(stdin);
    let status = ffmpeg.wait()?;
    if !status.success() {
        anyhow::bail!("FFmpeg failed with status {}", status);
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_demo_script_serialization() {
        let demo = EpisodeScript::demo();
        let json = serde_json::to_string_pretty(&demo).unwrap();
        let parsed: EpisodeScript = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.actors.len(), 2);
        assert!(parsed.events.len() >= 5);
    }
}
