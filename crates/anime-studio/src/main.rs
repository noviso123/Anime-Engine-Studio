use anime_core::{Color, Vec2};
use anime_fx::{render_frame, Camera, FxSystem};
use anime_render::{render_episode_mp4, EpisodeScript};
use anime_rig::{Action, CharacterConfig, CharacterState};
use anyhow::Result;
use clap::{Parser, Subcommand};
use eframe::egui;
use std::path::PathBuf;
use tiny_skia::Pixmap;

#[derive(Parser)]
#[command(name = "anime-studio", about = "Anime Engine Studio - 100% Local Rust (No AI, No APIs)")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Generate a demo episode script JSON
    InitDemo {
        #[arg(short, long, default_value = "demo_episode.json")]
        out: PathBuf,
    },
    /// Render a script (.json or .toml) directly to MP4
    Render {
        #[arg(short, long)]
        script: PathBuf,
        #[arg(short, long, default_value = "output_episode.mp4")]
        out: PathBuf,
        #[arg(long, default_value_t = true)]
        tts: bool,
    },
    /// Open the Desktop Studio GUI
    Gui,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Commands::InitDemo { out }) => {
            EpisodeScript::demo().save_json(&out)?;
            println!("Demo script saved to {}", out.display());
            Ok(())
        }
        Some(Commands::Render { script, out, tts }) => {
            let ep = EpisodeScript::load(&script)?;
            println!("Rendering '{}' ({}x{} @ {}fps)...", ep.title, ep.width, ep.height, ep.fps);
            render_episode_mp4(&ep, &out, tts)?;
            println!("Done! Saved MP4 to {}", out.display());
            Ok(())
        }
        Some(Commands::Gui) | None => {
            let options = eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_inner_size([1020.0, 740.0])
                    .with_title("Anime Engine Studio"),
                ..Default::default()
            };
            eframe::run_native(
                "Anime Engine Studio",
                options,
                Box::new(|_cc| Ok(Box::new(StudioApp::default()))),
            )
            .map_err(|e| anyhow::anyhow!("GUI error: {e}"))?;
            Ok(())
        }
    }
}

struct StudioApp {
    script: EpisodeScript,
    output_path: String,
    use_tts: bool,
    status: String,
    playing: bool,
    preview_time: f32,
    preview_pixmap: Pixmap,
    preview_tex: Option<egui::TextureHandle>,
    preview_actors: Vec<CharacterState>,
    preview_fx: FxSystem,
    preview_cam: Camera,
}

impl Default for StudioApp {
    fn default() -> Self {
        let script = EpisodeScript::demo();
        let preview_actors = build_preview_actors(&script, 720.0 * 0.80);
        Self {
            script,
            output_path: "demo_output.mp4".to_string(),
            use_tts: true,
            status: "Pronto. Use o preview em tempo real ou clique em Renderizar MP4.".to_string(),
            playing: true,
            preview_time: 0.0,
            preview_pixmap: Pixmap::new(640, 360).expect("pixmap"),
            preview_tex: None,
            preview_actors,
            preview_fx: FxSystem::new(42),
            preview_cam: Camera::default(),
        }
    }
}

fn build_preview_actors(script: &EpisodeScript, ground_y: f32) -> Vec<CharacterState> {
    let scale = 640.0 / script.width.max(1) as f32;
    script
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
                height_scale: 0.65,
                has_cape: a.has_cape,
            };
            let mut ch = CharacterState::new(cfg, Vec2::new(a.x * scale, ground_y), a.facing, ground_y);
            ch.set_action(Action::PowerUp);
            ch
        })
        .collect()
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dt = 1.0 / 24.0_f32;
        if self.playing {
            self.preview_time += dt * 0.5;
            if self.preview_time > self.script.duration {
                self.preview_time = 0.0;
            }
            for ch in &mut self.preview_actors {
                ch.step_physics(dt * 0.5);
            }
            self.preview_fx.step(dt * 0.5);
            ctx.request_repaint();
        }

        // Render live preview frame
        let ground_y = 360.0 * 0.80;
        render_frame(
            &mut self.preview_pixmap,
            640.0,
            360.0,
            ground_y,
            self.preview_time,
            &self.preview_cam,
            &self.preview_actors,
            &self.preview_fx,
            None,
        );
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [640, 360],
            self.preview_pixmap.data(),
        );
        match &mut self.preview_tex {
            Some(tex) => tex.set(color_image, egui::TextureOptions::LINEAR),
            None => {
                self.preview_tex = Some(ctx.load_texture(
                    "live_preview",
                    color_image,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Anime Engine Studio - Motor 100% Local em Rust");
            ui.separator();

            if let Some(tex) = &self.preview_tex {
                ui.image((tex.id(), egui::vec2(640.0, 360.0)));
            }
            ui.horizontal(|ui| {
                if ui.button(if self.playing { "Pausar Preview" } else { "Tocar Preview" }).clicked() {
                    self.playing = !self.playing;
                }
                ui.label(format!("Tempo: {:.2}s / {:.2}s", self.preview_time, self.script.duration));
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Titulo:");
                ui.text_edit_singleline(&mut self.script.title);
            });
            ui.horizontal(|ui| {
                ui.label("Duracao (s):");
                ui.add(egui::DragValue::new(&mut self.script.duration).range(1.0..=120.0).speed(0.5));
                ui.label("FPS:");
                ui.add(egui::DragValue::new(&mut self.script.fps).range(12..=60));
            });
            ui.horizontal(|ui| {
                ui.label("Saida MP4:");
                ui.text_edit_singleline(&mut self.output_path);
            });
            ui.checkbox(&mut self.use_tts, "Usar TTS offline do Windows (SAPI) + DSP");

            ui.separator();
            ui.label(format!("Timeline de Eventos ({}):", self.script.events.len()));
            egui::ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                for (i, ev) in self.script.events.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("#{i}"));
                        ui.add(egui::DragValue::new(&mut ev.time).range(0.0..=120.0).speed(0.1).suffix("s"));
                        ui.label(&ev.actor);
                        ui.label(format!("{:?}", ev.action));
                        if let Some(ref mut text) = ev.say {
                            ui.text_edit_singleline(text);
                        }
                    });
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Renderizar MP4 Agora").clicked() {
                    let out = PathBuf::from(&self.output_path);
                    match render_episode_mp4(&self.script, &out, self.use_tts) {
                        Ok(()) => self.status = format!("Sucesso! Video gerado em {}", out.display()),
                        Err(e) => self.status = format!("Erro: {e}"),
                    }
                }
                if ui.button("Salvar Roteiro JSON").clicked() {
                    let p = PathBuf::from("demo_episode.json");
                    match self.script.save_json(&p) {
                        Ok(()) => self.status = format!("Roteiro salvo em {}", p.display()),
                        Err(e) => self.status = format!("Erro: {e}"),
                    }
                }
            });
            ui.label(&self.status);
        });
    }
}
