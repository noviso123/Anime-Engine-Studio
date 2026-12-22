use anime_audio::{SfxKind, VoiceDsp};
use anime_catalog::{build_manifest, load_manifest, CatalogStore, KNOWN_CATEGORIES};
use anime_fx::CameraMode;
use anime_render::{
    render_episode_mp4, render_episode_mp4_with_progress, EpisodeScript, EpisodeSimulation,
    ScriptActor, ScriptEvent,
};
use anime_rig::{Action, VisualStyle};
use anyhow::Result;
use clap::{Parser, Subcommand};
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use tiny_skia::Pixmap;

#[derive(Parser)]
#[command(
    name = "anime-studio",
    about = "Anime Engine Studio - 100% Local Rust (No AI, No APIs)"
)]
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
        /// Use offline Windows SAPI TTS for `say` lines (default: on)
        #[arg(long, default_value_t = true, overrides_with = "no_tts")]
        tts: bool,
        /// Disable TTS (render without synthesized speech)
        #[arg(long = "no-tts", action = clap::ArgAction::SetTrue, overrides_with = "tts")]
        no_tts: bool,
    },
    /// Open the Desktop Studio GUI
    Gui,
    /// Catálogos de presets (manifest, busca por categoria/id)
    Catalog {
        #[command(subcommand)]
        command: CatalogCommands,
    },
}

#[derive(Subcommand)]
enum CatalogCommands {
    /// Gera catalogs/manifest.json com contagens reais de registros
    Index {
        #[arg(long, default_value = "catalogs")]
        dir: PathBuf,
    },
    /// Imprime um preset pelo id (só o objeto pedido é parseado)
    Get {
        categoria: String,
        id: String,
        #[arg(long, default_value = "catalogs")]
        dir: PathBuf,
    },
    /// Lista as categorias oficiais com contagens do manifest
    List {
        #[arg(long, default_value = "catalogs")]
        dir: PathBuf,
    },
}

fn run_catalog(command: CatalogCommands) -> Result<()> {
    match command {
        CatalogCommands::Index { dir } => {
            let manifest = build_manifest(&dir)?;
            let out = dir.join("manifest.json");
            std::fs::write(&out, serde_json::to_string_pretty(&manifest)?)?;
            println!(
                "Manifest gerado em {}: {} categorias, {} arquivos, {} presets oficiais, {} registros no total, {:.1} MB.",
                out.display(),
                manifest.categories,
                manifest.files,
                manifest.official_presets,
                manifest.total_records_all_files,
                manifest.total_bytes as f64 / 1_000_000.0
            );
            Ok(())
        }
        CatalogCommands::Get { categoria, id, dir } => {
            let mut store = CatalogStore::new(&dir);
            let preset = store.get(&categoria, &id)?;
            println!("{}", serde_json::to_string_pretty(&preset)?);
            Ok(())
        }
        CatalogCommands::List { dir } => {
            let manifest = load_manifest(&dir).ok_or_else(|| {
                anyhow::anyhow!(
                    "Manifest não encontrado em '{}'. Rode primeiro: anime-studio catalog index --dir {}",
                    dir.display(),
                    dir.display()
                )
            })?;
            let mut official: Vec<(&str, u64, &str)> = Vec::new();
            if let Some(entries) = manifest["entries"].as_array() {
                for e in entries {
                    if e["official"].as_bool() == Some(true) {
                        official.push((
                            e["category"].as_str().unwrap_or("?"),
                            e["records"].as_u64().unwrap_or(0),
                            e["file"].as_str().unwrap_or("?"),
                        ));
                    }
                }
            }
            official.sort();
            for (category, records, file) in &official {
                println!("{category:<24} {records:>8} presets  ({file})");
            }
            println!(
                "Total: {} categorias, {} presets oficiais.",
                manifest["categories"].as_u64().unwrap_or(0),
                manifest["official_presets"].as_u64().unwrap_or(0)
            );
            Ok(())
        }
    }
}

/// Categorias para a GUI: do manifest se existir, senão a lista conhecida.
fn catalog_categories(dir: &Path) -> Vec<(String, u64)> {
    if let Some(manifest) = load_manifest(dir) {
        let mut cats: Vec<(String, u64)> = Vec::new();
        if let Some(entries) = manifest["entries"].as_array() {
            for e in entries {
                if e["official"].as_bool() == Some(true) {
                    if let Some(cat) = e["category"].as_str() {
                        cats.push((cat.to_string(), e["records"].as_u64().unwrap_or(0)));
                    }
                }
            }
        }
        if !cats.is_empty() {
            cats.sort();
            return cats;
        }
    }
    KNOWN_CATEGORIES
        .iter()
        .map(|c| (c.to_string(), 0))
        .collect()
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Some(Commands::InitDemo { out }) => {
            EpisodeScript::demo().save_json(&out)?;
            println!("Demo script saved to {}", out.display());
            Ok(())
        }
        Some(Commands::Render {
            script,
            out,
            tts,
            no_tts,
        }) => {
            let tts = tts && !no_tts;
            let ep = EpisodeScript::load(&script)?;
            println!(
                "Rendering '{}' ({}x{} @ {}fps)...",
                ep.title, ep.width, ep.height, ep.fps
            );
            render_episode_mp4(&ep, &out, tts)?;
            println!("Done! Saved MP4 to {}", out.display());
            Ok(())
        }
        Some(Commands::Catalog { command }) => run_catalog(command),
        Some(Commands::Gui) | None => {
            let options = eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_inner_size([1180.0, 940.0])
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

// ---------------------------------------------------------------------------
// Helpers testáveis de arquivo/preset
// ---------------------------------------------------------------------------

fn open_script(path: &Path) -> Result<EpisodeScript> {
    EpisodeScript::load(path)
}

fn save_script(script: &EpisodeScript, path: &Path) -> Result<()> {
    script.validate()?;
    script.save_json(path)
}

/// Aplica um preset buscado ao roteiro: characters/voices vão para o ator
/// selecionado, animations para o evento selecionado, scenarios para o
/// episódio. Devolve a descrição do que foi aplicado.
fn apply_catalog_preset(
    script: &mut EpisodeScript,
    category: &str,
    id: &str,
    selected_actor: usize,
    selected_event: usize,
) -> Result<String> {
    match category {
        "characters" => {
            let actor = script
                .actors
                .get_mut(selected_actor)
                .ok_or_else(|| anyhow::anyhow!("Nenhum ator selecionado para aplicar o personagem"))?;
            actor.character_preset = Some(id.to_string());
            Ok(format!("Personagem {id} aplicado ao ator '{}'", actor.id))
        }
        "voices" => {
            let actor = script
                .actors
                .get_mut(selected_actor)
                .ok_or_else(|| anyhow::anyhow!("Nenhum ator selecionado para aplicar a voz"))?;
            actor.voice_preset = Some(id.to_string());
            Ok(format!("Voz {id} aplicada ao ator '{}'", actor.id))
        }
        "animations" => {
            let ev = script
                .events
                .get_mut(selected_event)
                .ok_or_else(|| anyhow::anyhow!("Nenhum evento selecionado para aplicar a animação"))?;
            ev.animation_preset = Some(id.to_string());
            Ok(format!("Animação {id} aplicada ao evento #{}", selected_event))
        }
        "scenarios" => {
            script.scenario_preset = Some(id.to_string());
            Ok(format!("Cenário {id} aplicado ao episódio"))
        }
        other => anyhow::bail!(
            "Categoria '{other}' não tem aplicação direta ao roteiro (use characters, voices, animations ou scenarios)"
        ),
    }
}

fn new_actor(index: usize) -> ScriptActor {
    ScriptActor {
        id: format!("ator{}", index + 1),
        name: Some(format!("Ator {}", index + 1)),
        style: Some(VisualStyle::AnimeShonen),
        x: 320.0 + index as f32 * 220.0,
        facing: 1.0,
        has_cape: Some(false),
        dsp: Some(VoiceDsp::default()),
        primary_color: Some([230, 75, 45]),
        secondary_color: Some([35, 55, 110]),
        hair_color: Some([28, 32, 54]),
        skin_color: Some([245, 206, 178]),
        aura_color: Some([80, 195, 255]),
        height_scale: Some(1.0),
        character_preset: None,
        voice_preset: None,
        tts_voice: None,
        sprite_dir: None,
        depth: None,
    }
}

fn new_event(actor: &str, time: f32) -> ScriptEvent {
    ScriptEvent {
        time,
        actor: actor.to_string(),
        action: Some(Action::Idle),
        animation_preset: None,
        move_vx: Some(0.0),
        move_vy: None,
        say: None,
        wav_path: None,
        sfx: None,
        speed_lines: None,
        impact_flash: None,
        camera: None,
        destruction: None,
        sky: None,
        cosmos: None,
        construction: None,
        vehicle: None,
        rocket: None,
        health: None,
        physics: None,
        projectile: None,
        environment: None,
        rope: None,
        prop: None,
        depth: None,
        camera_orbit: None,
    }
}

const ACTIONS: [Action; 21] = [
    Action::Idle,
    Action::Walk,
    Action::Run,
    Action::Jump,
    Action::Punch,
    Action::Kick,
    Action::Dodge,
    Action::HitReact,
    Action::PowerUp,
    Action::Sit,
    Action::Wave,
    Action::Crouch,
    Action::Build,
    Action::Drive,
    Action::KnockedOut,
    Action::Grab,
    Action::Carry,
    Action::Throw,
    Action::Climb,
    Action::Blast,
    Action::Shield,
];

const SFX_KINDS: [SfxKind; 5] = [
    SfxKind::Footstep,
    SfxKind::Whoosh,
    SfxKind::PunchImpact,
    SfxKind::PowerAura,
    SfxKind::Explosion,
];

/// Histórico de edição da GUI (rodada 34, item 15): desfazer/refazer
/// por snapshot JSON do roteiro, com debounce — digitar/arrastar por
/// vários quadros vira UM passo de desfazer, não um por tecla.
/// Teto de 100 passos; edição nova limpa o refazer.
struct EditHistory {
    undo: Vec<String>,
    redo: Vec<String>,
    stable: String,
    last_seen: String,
    pending_since: Option<f64>,
}

impl EditHistory {
    fn new(initial: String) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            stable: initial.clone(),
            last_seen: initial,
            pending_since: None,
        }
    }

    fn reset(&mut self, current: String) {
        self.undo.clear();
        self.redo.clear();
        self.stable = current.clone();
        self.last_seen = current;
        self.pending_since = None;
    }

    /// Observa o roteiro a cada quadro; quando ele para de mudar
    /// por 0,7s, o estado anterior vira um passo de desfazer.
    fn observe(&mut self, current: &str, now: f64) {
        if current != self.last_seen {
            self.last_seen = current.to_string();
            self.pending_since = Some(now);
        } else if let Some(since) = self.pending_since {
            if now - since >= 0.7 {
                self.commit(current);
            }
        }
    }

    fn commit(&mut self, current: &str) {
        if current != self.stable {
            self.undo.push(self.stable.clone());
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
            self.redo.clear();
            self.stable = current.to_string();
        }
        self.last_seen = current.to_string();
        self.pending_since = None;
    }

    fn can_undo(&self, current: &str) -> bool {
        !self.undo.is_empty() || current != self.stable
    }

    fn can_redo(&self, current: &str) -> bool {
        !self.redo.is_empty() && current == self.stable
    }

    fn undo(&mut self, current: &str) -> Option<String> {
        // Edição ainda não consolidada: desfazer volta ao estável.
        if current != self.stable {
            self.redo.push(current.to_string());
            self.last_seen = self.stable.clone();
            self.pending_since = None;
            return Some(self.stable.clone());
        }
        let previous = self.undo.pop()?;
        self.redo.push(current.to_string());
        self.stable = previous.clone();
        self.last_seen = previous.clone();
        self.pending_since = None;
        Some(previous)
    }

    fn redo(&mut self, current: &str) -> Option<String> {
        if current != self.stable {
            return None;
        }
        let next = self.redo.pop()?;
        self.undo.push(current.to_string());
        self.stable = next.clone();
        self.last_seen = next.clone();
        self.pending_since = None;
        Some(next)
    }
}

/// Duplica um ator (rodada 34): id único (`kaito_copia`,
/// `kaito_copia2`...), nome com "(cópia)", deslocado no palco e
/// SEM voz própria — a trava de voz única por personagem continua
/// valendo, então a cópia nasce sem tts_voice/voice_preset para o
/// usuário escolher outra. Eventos não são copiados.
fn duplicate_actor(script: &mut EpisodeScript, index: usize) -> Option<usize> {
    let original = script.actors.get(index)?.clone();
    let mut candidate = format!("{}_copia", original.id);
    let mut n = 2;
    while script.actors.iter().any(|a| a.id == candidate) {
        candidate = format!("{}_copia{n}", original.id);
        n += 1;
    }
    let mut copy = original.clone();
    copy.id = candidate;
    copy.name = Some(format!(
        "{} (cópia)",
        original.name.as_deref().unwrap_or(&original.id)
    ));
    let max_x = (script.width as f32 - 80.0).max(80.0);
    copy.x = if original.x + 90.0 <= max_x {
        original.x + 90.0
    } else {
        (original.x - 90.0).max(80.0)
    };
    copy.tts_voice = None;
    copy.voice_preset = None;
    script.actors.insert(index + 1, copy);
    Some(index + 1)
}

/// Geometria da grade de eventos da timeline (rodada 34): tempo
/// <-> pixel e escolha do evento mais perto do clique.
fn timeline_x_at_time(time: f32, duration: f32, left: f32, width: f32) -> f32 {
    left + (time / duration.max(0.1)).clamp(0.0, 1.0) * width.max(1.0)
}

fn timeline_time_at_x(x: f32, duration: f32, left: f32, width: f32) -> f32 {
    ((x - left) / width.max(1.0)).clamp(0.0, 1.0) * duration.max(0.1)
}

/// Tempo de um evento arrastado na timeline (rodada 35):
/// segue o ponteiro com encaixe de 0,1s dentro da duração.
fn dragged_event_time(x: f32, duration: f32, left: f32, width: f32) -> f32 {
    let raw = timeline_time_at_x(x, duration, left, width);
    (raw * 10.0).round() / 10.0
}

fn pick_event_at(points: &[(f32, f32)], pos: (f32, f32), max_dist: f32) -> Option<usize> {
    points
        .iter()
        .enumerate()
        .map(|(i, p)| (i, (p.0 - pos.0).hypot(p.1 - pos.1)))
        .filter(|(_, d)| *d <= max_dist)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

enum RenderMsg {
    Progress(usize, usize),
    Done(std::result::Result<String, String>),
}

struct StudioApp {
    script: EpisodeScript,
    script_path: String,
    save_as_path: String,
    saved_snapshot: String,
    output_path: String,
    use_tts: bool,
    status: String,
    playing: bool,
    preview_time: f32,
    preview_pixmap: Pixmap,
    preview_tex: Option<egui::TextureHandle>,
    sim: Option<EpisodeSimulation>,
    sim_json: String,
    sim_error: Option<String>,
    selected_actor: usize,
    selected_event: usize,
    dragging_event: Option<usize>,
    catalog_store: CatalogStore,
    catalog_categories: Vec<(String, u64)>,
    catalog_category: String,
    catalog_id: String,
    catalog_result: String,
    catalog_found: bool,
    render_rx: Option<mpsc::Receiver<RenderMsg>>,
    render_progress: (usize, usize),
    render_cancel: Arc<AtomicBool>,
    frame_count: u64,
    history: EditHistory,
}

impl Default for StudioApp {
    fn default() -> Self {
        let script = EpisodeScript::demo();
        let saved_snapshot = serde_json::to_string(&script).unwrap_or_default();
        let history = EditHistory::new(saved_snapshot.clone());
        Self {
            script,
            script_path: "demo_episode.json".to_string(),
            save_as_path: "meu_episodio.json".to_string(),
            saved_snapshot,
            output_path: "demo_output.mp4".to_string(),
            use_tts: true,
            status: "Pronto. Edite o episódio, use o preview da timeline ou renderize.".to_string(),
            playing: true,
            preview_time: 0.0,
            preview_pixmap: Pixmap::new(640, 360).expect("pixmap"),
            preview_tex: None,
            sim: None,
            sim_json: String::new(),
            sim_error: None,
            selected_actor: 0,
            selected_event: 0,
            dragging_event: None,
            catalog_store: CatalogStore::new("catalogs"),
            catalog_categories: catalog_categories(Path::new("catalogs")),
            catalog_category: "characters".to_string(),
            catalog_id: "c000001".to_string(),
            catalog_result: "Escolha a categoria, informe o ID e clique em Buscar.".to_string(),
            catalog_found: false,
            render_rx: None,
            render_progress: (0, 0),
            render_cancel: Arc::new(AtomicBool::new(false)),
            frame_count: 0,
            history,
        }
    }
}

impl StudioApp {
    fn script_json(&self) -> String {
        serde_json::to_string(&self.script).unwrap_or_default()
    }

    fn is_dirty(&self) -> bool {
        self.script_json() != self.saved_snapshot
    }

    fn mark_saved(&mut self) {
        self.saved_snapshot = self.script_json();
    }

    fn do_save(&mut self) {
        match save_script(&self.script, Path::new(&self.script_path)) {
            Ok(()) => {
                self.mark_saved();
                self.status = format!("Roteiro salvo em {}", self.script_path);
            }
            Err(e) => self.status = format!("Erro ao salvar: {e:#}"),
        }
    }

    /// Reconstrói a simulação do preview quando o roteiro muda, nas
    /// coordenadas do preview (escala a partir da resolução do roteiro).
    fn refresh_simulation(&mut self) {
        let json = self.script_json();
        if json == self.sim_json && self.sim.is_some() {
            return;
        }
        self.sim_json = json;
        let scale =
            (640.0 / self.script.width.max(1) as f32).min(360.0 / self.script.height.max(1) as f32);
        match EpisodeSimulation::new_scaled(&self.script, scale) {
            Ok(sim) => {
                let w = sim.width().round().max(2.0) as u32;
                let h = sim.height().round().max(2.0) as u32;
                if self.preview_pixmap.width() != w || self.preview_pixmap.height() != h {
                    if let Some(pixmap) = Pixmap::new(w, h) {
                        self.preview_pixmap = pixmap;
                        self.preview_tex = None;
                    }
                }
                self.sim = Some(sim);
                self.sim_error = None;
            }
            Err(e) => {
                self.sim_error = Some(format!("Preview indisponível: {e:#}"));
            }
        }
    }

    fn apply_history(&mut self, json: String, status: &str) {
        if let Ok(script) = serde_json::from_str::<EpisodeScript>(&json) {
            self.script = script;
            self.selected_actor = self
                .selected_actor
                .min(self.script.actors.len().saturating_sub(1));
            self.selected_event = self
                .selected_event
                .min(self.script.events.len().saturating_sub(1));
            self.preview_time = self.preview_time.min(self.script.duration.max(0.0));
            self.status = status.to_string();
        }
    }

    fn undo_edit(&mut self) {
        let current = self.script_json();
        if let Some(json) = self.history.undo(&current) {
            self.apply_history(json, "Desfeito (Ctrl+Shift+Z refaz).");
        }
    }

    fn redo_edit(&mut self) {
        let current = self.script_json();
        if let Some(json) = self.history.redo(&current) {
            self.apply_history(json, "Refeito.");
        }
    }

    fn duplicate_selected_actor(&mut self) {
        if let Some(index) = duplicate_actor(&mut self.script, self.selected_actor) {
            self.selected_actor = index;
            self.status = format!(
                "Ator duplicado: {} (sem voz própria — escolha outra voz para ele).",
                self.script.actors[index].id
            );
        }
    }

    fn add_event_at_preview(&mut self) {
        let actor_id = self
            .script
            .actors
            .get(self.selected_actor)
            .map(|a| a.id.clone())
            .unwrap_or_else(|| "ator1".to_string());
        let time = self.preview_time.min(self.script.duration - 0.1).max(0.0);
        self.script.events.push(new_event(&actor_id, time));
        self.selected_event = self.script.events.len() - 1;
        self.status = format!("Evento criado em {time:.1}s para {actor_id}.");
    }

    fn poll_render(&mut self) {
        let mut done: Option<std::result::Result<String, String>> = None;
        if let Some(rx) = &self.render_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    RenderMsg::Progress(current, total) => {
                        self.render_progress = (current, total);
                    }
                    RenderMsg::Done(result) => done = Some(result),
                }
            }
        }
        if let Some(result) = done {
            self.render_rx = None;
            self.status = match result {
                Ok(path) => format!("Sucesso! Vídeo gerado em {path}"),
                Err(e) => format!("Erro no render: {e}"),
            };
        }
    }

    fn start_render(&mut self) {
        if self.render_rx.is_some() {
            return;
        }
        let script = self.script.clone();
        let out = PathBuf::from(&self.output_path);
        let use_tts = self.use_tts;
        let cancel = Arc::new(AtomicBool::new(false));
        self.render_cancel = cancel.clone();
        self.render_progress = (0, 0);
        let (tx, rx) = mpsc::channel::<RenderMsg>();
        self.render_rx = Some(rx);
        self.status = format!("Renderizando para {}…", out.display());
        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let mut on_progress = move |current: usize, total: usize| {
                let _ = progress_tx.send(RenderMsg::Progress(current, total));
            };
            let result =
                render_episode_mp4_with_progress(&script, &out, use_tts, &mut on_progress, &cancel)
                    .map(|()| out.display().to_string())
                    .map_err(|e| format!("{e:#}"));
            let _ = tx.send(RenderMsg::Done(result));
        });
    }
}

fn opt_text(ui: &mut egui::Ui, label: &str, value: &mut Option<String>) {
    ui.horizontal(|ui| {
        ui.label(label);
        let mut text = value.clone().unwrap_or_default();
        if ui.text_edit_singleline(&mut text).changed() {
            *value = if text.trim().is_empty() {
                None
            } else {
                Some(text)
            };
        }
    });
}

fn color_editor(ui: &mut egui::Ui, label: &str, value: &mut Option<[u8; 3]>, default: [u8; 3]) {
    ui.horizontal(|ui| {
        ui.label(label);
        let rgb = value.get_or_insert(default);
        ui.color_edit_button_srgb(rgb);
    });
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame_count += 1;
        self.poll_render();
        if self.render_rx.is_some() {
            ctx.request_repaint();
        }

        // Screenshot automático para conferência (xvfb): ANIME_STUDIO_SCREENSHOT=/tmp/gui.png
        if let Ok(path) = std::env::var("ANIME_STUDIO_SCREENSHOT") {
            if self.frame_count == 45 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            let screenshot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = screenshot {
                let [w, h] = image.size;
                if let Some(mut pixmap) = Pixmap::new(w as u32, h as u32) {
                    for (dst, src) in pixmap
                        .data_mut()
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(image.pixels.iter())
                    {
                        dst.copy_from_slice(&src.to_array());
                    }
                    let _ = pixmap.save_png(&path);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        // Histórico de edição (rodada 34): observa o roteiro e
        // consolida passos de desfazer com debounce.
        let now = ctx.input(|i| i.time);
        let current_json = self.script_json();
        self.history.observe(&current_json, now);

        // Atalhos de teclado (rodada 34). Com campo de texto focado,
        // só Ctrl+S vale — o resto é do campo (digitar espaço etc.).
        let text_focused = ctx.memory(|m| m.focused().is_some());
        let ctrl = egui::Modifiers::CTRL;
        if ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::S)) {
            match save_script(&self.script, Path::new(&self.script_path)) {
                Ok(()) => {
                    self.mark_saved();
                    self.status = format!("Roteiro salvo em {}", self.script_path);
                }
                Err(e) => self.status = format!("Erro ao salvar: {e:#}"),
            }
        }
        if !text_focused {
            let shift_ctrl = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
            if ctx.input_mut(|i| i.consume_key(shift_ctrl, egui::Key::Z))
                || ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::Y))
            {
                self.redo_edit();
            } else if ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::Z)) {
                self.undo_edit();
            }
            if ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::D)) {
                self.duplicate_selected_actor();
            }
            if ctx.input_mut(|i| i.consume_key(ctrl, egui::Key::E)) {
                self.add_event_at_preview();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
                self.playing = !self.playing;
            }
            let step = if ctx.input(|i| i.modifiers.shift) {
                5.0
            } else {
                1.0
            };
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
                self.preview_time = (self.preview_time - step).max(0.0);
                self.playing = false;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
                self.preview_time = (self.preview_time + step).min(self.script.duration.max(0.0));
                self.playing = false;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Home)) {
                self.preview_time = 0.0;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
                && !self.script.events.is_empty()
            {
                self.script.events.remove(self.selected_event);
                self.selected_event = self
                    .selected_event
                    .min(self.script.events.len().saturating_sub(1));
                self.status = "Evento removido (Ctrl+Z desfaz).".to_string();
            }
        }

        self.refresh_simulation();
        if self.playing {
            let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
            self.preview_time += dt;
            if self.preview_time > self.script.duration {
                self.preview_time = 0.0;
            }
            ctx.request_repaint();
        }
        if let Some(sim) = &mut self.sim {
            sim.seek(self.preview_time);
            sim.render_to(&mut self.preview_pixmap);
        }
        let (pw, ph) = (self.preview_pixmap.width(), self.preview_pixmap.height());
        let color_image = egui::ColorImage::from_rgba_unmultiplied(
            [pw as usize, ph as usize],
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
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Anime Engine Studio - Motor 100% Local em Rust");
                ui.separator();

                // Arquivo do roteiro
                ui.horizontal(|ui| {
                    ui.label("Roteiro:");
                    ui.text_edit_singleline(&mut self.script_path);
                    if ui.button("Abrir").clicked() {
                        match open_script(Path::new(&self.script_path)) {
                            Ok(script) => {
                                self.script = script;
                                self.preview_time = 0.0;
                                self.selected_actor = 0;
                                self.selected_event = 0;
                                self.mark_saved();
                                let json = self.script_json();
                                self.history.reset(json);
                                self.status = format!("Roteiro aberto: {}", self.script_path);
                            }
                            Err(e) => self.status = format!("Erro ao abrir: {e:#}"),
                        }
                    }
                    if ui.button("Salvar (Ctrl+S)").clicked() {
                        self.do_save();
                    }
                    if ui.button("Novo (demo)").clicked() {
                        self.script = EpisodeScript::demo();
                        self.preview_time = 0.0;
                        self.selected_actor = 0;
                        self.selected_event = 0;
                        self.mark_saved();
                        let json = self.script_json();
                        self.history.reset(json);
                        self.status = "Novo episódio a partir do demo.".to_string();
                    }
                    if self.is_dirty() {
                        ui.colored_label(egui::Color32::YELLOW, "● alterações não salvas");
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Salvar como:");
                    ui.text_edit_singleline(&mut self.save_as_path);
                    if ui.button("Salvar como").clicked() {
                        match save_script(&self.script, Path::new(&self.save_as_path)) {
                            Ok(()) => {
                                self.script_path = self.save_as_path.clone();
                                self.mark_saved();
                                self.status = format!("Roteiro salvo em {}", self.script_path);
                            }
                            Err(e) => self.status = format!("Erro ao salvar: {e:#}"),
                        }
                    }
                });

                // Barra de edição (rodada 34): desfazer/refazer,
                // duplicar ator e atalhos visíveis.
                ui.horizontal(|ui| {
                    let current = self.script_json();
                    if ui
                        .add_enabled(
                            self.history.can_undo(&current),
                            egui::Button::new("↩ Desfazer"),
                        )
                        .clicked()
                    {
                        self.undo_edit();
                    }
                    if ui
                        .add_enabled(
                            self.history.can_redo(&current),
                            egui::Button::new("↪ Refazer"),
                        )
                        .clicked()
                    {
                        self.redo_edit();
                    }
                    if ui.button("Duplicar ator").clicked() {
                        self.duplicate_selected_actor();
                    }
                    if ui.button("+ Evento aqui").clicked() {
                        self.add_event_at_preview();
                    }
                    ui.label(
                        "Atalhos: Ctrl+Z/Y desfazer/refazer · Ctrl+S salvar · \
                         Ctrl+D duplicar ator · Ctrl+E evento · Espaço tocar/pausar · \
                         ←/→ ±1s (Shift ±5s) · Home início · Delete remove evento",
                    );
                });

                ui.separator();
                if let Some(tex) = &self.preview_tex {
                    ui.image((tex.id(), egui::vec2(pw as f32, ph as f32)));
                }
                if let Some(error) = &self.sim_error {
                    ui.colored_label(egui::Color32::LIGHT_RED, error);
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(if self.playing {
                            "Pausar Preview"
                        } else {
                            "Tocar Preview"
                        })
                        .clicked()
                    {
                        self.playing = !self.playing;
                    }
                    let duration = self.script.duration.max(0.1);
                    ui.add(
                        egui::Slider::new(&mut self.preview_time, 0.0..=duration).text("tempo (s)"),
                    );
                    ui.label(format!(
                        "{:.2}s / {:.2}s",
                        self.preview_time, self.script.duration
                    ));
                });

                // Grade de eventos clicável (rodada 34): uma faixa
                // por ator, ponto por evento; clique seleciona o
                // evento e leva o preview ao tempo dele, arrastar
                // navega no tempo.
                ui.label("Timeline (clique seleciona; arraste um evento para mudar o tempo dele):");
                {
                    let duration = self.script.duration.max(0.1);
                    let lanes = self.script.actors.len().max(1);
                    let width = ui.available_width().clamp(320.0, 980.0);
                    let height = 22.0 + lanes as f32 * 20.0;
                    let (response, painter) = ui
                        .allocate_painter(egui::vec2(width, height), egui::Sense::click_and_drag());
                    let area = response.rect;
                    painter.rect_filled(area, 4.0, egui::Color32::from_rgb(24, 26, 34));
                    let left = area.left() + 64.0;
                    let track_w = (area.width() - 72.0).max(50.0);
                    let lane_y = |lane: usize| area.top() + 16.0 + lane as f32 * 20.0 + 8.0;
                    // Régua de segundos.
                    let tick = if duration > 40.0 { 10.0 } else { 5.0 };
                    let mut t = 0.0;
                    while t <= duration {
                        let x = timeline_x_at_time(t, duration, left, track_w);
                        painter.line_segment(
                            [
                                egui::pos2(x, area.top() + 12.0),
                                egui::pos2(x, area.bottom() - 2.0),
                            ],
                            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(52, 56, 70)),
                        );
                        painter.text(
                            egui::pos2(x, area.top() + 6.0),
                            egui::Align2::CENTER_CENTER,
                            format!("{t:.0}s"),
                            egui::FontId::proportional(10.0),
                            egui::Color32::from_rgb(170, 176, 190),
                        );
                        t += tick;
                    }
                    const LANE_COLORS: [egui::Color32; 4] = [
                        egui::Color32::from_rgb(80, 195, 255),
                        egui::Color32::from_rgb(195, 120, 255),
                        egui::Color32::from_rgb(255, 180, 80),
                        egui::Color32::from_rgb(120, 255, 170),
                    ];
                    let mut points: Vec<(f32, f32)> = Vec::new();
                    for (lane, actor) in self.script.actors.iter().enumerate() {
                        painter.text(
                            egui::pos2(area.left() + 4.0, lane_y(lane)),
                            egui::Align2::LEFT_CENTER,
                            &actor.id,
                            egui::FontId::proportional(11.0),
                            LANE_COLORS[lane % LANE_COLORS.len()],
                        );
                        painter.line_segment(
                            [
                                egui::pos2(left, lane_y(lane)),
                                egui::pos2(left + track_w, lane_y(lane)),
                            ],
                            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(60, 64, 80)),
                        );
                    }
                    for (i, ev) in self.script.events.iter().enumerate() {
                        let lane = self
                            .script
                            .actors
                            .iter()
                            .position(|a| a.id == ev.actor)
                            .unwrap_or(0);
                        let x = timeline_x_at_time(ev.time, duration, left, track_w);
                        let y = lane_y(lane);
                        points.push((x, y));
                        let selected = i == self.selected_event;
                        let color = if selected {
                            egui::Color32::YELLOW
                        } else {
                            LANE_COLORS[lane % LANE_COLORS.len()]
                        };
                        painter.circle_filled(
                            egui::pos2(x, y),
                            if selected { 6.0 } else { 4.5 },
                            color,
                        );
                        if ev.say.is_some() {
                            painter.circle_stroke(
                                egui::pos2(x, y),
                                if selected { 9.0 } else { 7.5 },
                                egui::Stroke::new(1.0_f32, egui::Color32::WHITE),
                            );
                        }
                    }
                    // Playhead do preview.
                    let px = timeline_x_at_time(self.preview_time, duration, left, track_w);
                    painter.line_segment(
                        [
                            egui::pos2(px, area.top() + 12.0),
                            egui::pos2(px, area.bottom() - 2.0),
                        ],
                        egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(255, 90, 90)),
                    );
                    // Arrastar evento (rodada 35): pegar no ponto
                    // move o tempo dele; soltar reordena a lista.
                    if response.drag_started() {
                        if let Some(pos) = response.interact_pointer_pos() {
                            self.dragging_event = pick_event_at(&points, (pos.x, pos.y), 14.0);
                            if let Some(i) = self.dragging_event {
                                self.selected_event = i;
                            }
                        }
                    }
                    if response.dragged() {
                        if let (Some(i), Some(pos)) =
                            (self.dragging_event, response.interact_pointer_pos())
                        {
                            if let Some(ev) = self.script.events.get_mut(i) {
                                ev.time = dragged_event_time(pos.x, duration, left, track_w);
                                self.preview_time = ev.time;
                                self.playing = false;
                                self.status = format!(
                                    "Evento #{i} arrastado para {:.1}s ({}).",
                                    ev.time, ev.actor
                                );
                            }
                        }
                    }
                    if response.drag_stopped() && self.dragging_event.take().is_some() {
                        let moved = self.selected_event;
                        let mut order: Vec<usize> = (0..self.script.events.len()).collect();
                        order.sort_by(|&a, &b| {
                            self.script.events[a]
                                .time
                                .total_cmp(&self.script.events[b].time)
                        });
                        self.script.events = order
                            .iter()
                            .map(|&i| self.script.events[i].clone())
                            .collect();
                        self.selected_event = order.iter().position(|&i| i == moved).unwrap_or(0);
                    }
                    if response.clicked() || (response.dragged() && self.dragging_event.is_none()) {
                        if let Some(pos) = response.interact_pointer_pos() {
                            let picked = if response.clicked() {
                                pick_event_at(&points, (pos.x, pos.y), 14.0)
                            } else {
                                None
                            };
                            if let Some(i) = picked {
                                self.selected_event = i;
                                self.preview_time = self.script.events[i].time;
                                self.playing = false;
                                self.status = format!(
                                    "Evento #{i} selecionado ({:.1}s, {}).",
                                    self.script.events[i].time, self.script.events[i].actor
                                );
                            } else {
                                self.preview_time =
                                    timeline_time_at_x(pos.x, duration, left, track_w);
                                self.playing = false;
                            }
                        }
                    }
                }

                ui.separator();
                ui.collapsing("Episódio", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Título:");
                        ui.text_edit_singleline(&mut self.script.title);
                    });
                    ui.horizontal(|ui| {
                        ui.label("Duração (s):");
                        ui.add(
                            egui::DragValue::new(&mut self.script.duration)
                                .range(1.0..=300.0)
                                .speed(0.5),
                        );
                        ui.label("FPS:");
                        ui.add(egui::DragValue::new(&mut self.script.fps).range(12..=60));
                        ui.label("Largura:");
                        ui.add(
                            egui::DragValue::new(&mut self.script.width)
                                .range(320..=3840)
                                .speed(16.0),
                        );
                        ui.label("Altura:");
                        ui.add(
                            egui::DragValue::new(&mut self.script.height)
                                .range(240..=2160)
                                .speed(16.0),
                        );
                    });
                    opt_text(ui, "scenario_preset:", &mut self.script.scenario_preset);
                    opt_text(ui, "catalog_dir:", &mut self.script.catalog_dir);
                    opt_text(
                        ui,
                        "tts_command (vazio = Kokoro padrão):",
                        &mut self.script.tts_command,
                    );
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.script.bgm_enabled, "BGM");
                        ui.add(
                            egui::Slider::new(&mut self.script.bgm_volume, 0.0..=1.5)
                                .text("vol. BGM"),
                        );
                        ui.checkbox(&mut self.script.rain_enabled, "Chuva");
                    });
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Slider::new(&mut self.script.sfx_volume, 0.0..=1.5)
                                .text("vol. SFX"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.script.voice_volume, 0.0..=1.5)
                                .text("vol. voz"),
                        );
                        ui.checkbox(&mut self.script.allow_voice_reuse, "Permitir reuso de voz");
                    });
                });

                ui.collapsing(format!("Atores ({})", self.script.actors.len()), |ui| {
                    let actor_ids: Vec<String> =
                        self.script.actors.iter().map(|a| a.id.clone()).collect();
                    ui.horizontal(|ui| {
                        for (i, id) in actor_ids.iter().enumerate() {
                            if ui.selectable_label(self.selected_actor == i, id).clicked() {
                                self.selected_actor = i;
                            }
                        }
                        if ui.button("+ Ator").clicked() {
                            let actor = new_actor(self.script.actors.len());
                            self.script.actors.push(actor);
                            self.selected_actor = self.script.actors.len() - 1;
                        }
                        if ui.button("Duplicar ator").clicked() {
                            self.duplicate_selected_actor();
                        }
                        if ui.button("Remover ator").clicked() && !self.script.actors.is_empty() {
                            let removed = self.script.actors.remove(self.selected_actor);
                            self.script.events.retain(|ev| ev.actor != removed.id);
                            self.selected_actor = self
                                .selected_actor
                                .min(self.script.actors.len().saturating_sub(1));
                        }
                    });
                    if self.selected_actor >= self.script.actors.len() {
                        self.selected_actor = self.script.actors.len().saturating_sub(1);
                    }
                    if let Some(actor) = self.script.actors.get_mut(self.selected_actor) {
                        let old_id = actor.id.clone();
                        ui.horizontal(|ui| {
                            ui.label("id:");
                            ui.text_edit_singleline(&mut actor.id);
                            ui.label("nome:");
                            let name = actor.name.get_or_insert_with(|| actor.id.clone());
                            ui.text_edit_singleline(name);
                        });
                        if actor.id != old_id {
                            for ev in &mut self.script.events {
                                if ev.actor == old_id {
                                    ev.actor = actor.id.clone();
                                }
                            }
                        }
                        // Reempresta o ator após mexer nos eventos.
                        let actor = &mut self.script.actors[self.selected_actor];
                        ui.horizontal(|ui| {
                            ui.label("x:");
                            ui.add(egui::DragValue::new(&mut actor.x).speed(4.0));
                            ui.label("facing:");
                            ui.add(egui::Slider::new(&mut actor.facing, -1.0..=1.0));
                            ui.checkbox(actor.has_cape.get_or_insert(false), "Capa");
                            ui.label("estilo:");
                            let style = actor.style.get_or_insert(VisualStyle::AnimeShonen);
                            egui::ComboBox::from_id_salt("actor_style")
                                .selected_text(format!("{style:?}"))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        style,
                                        VisualStyle::AnimeShonen,
                                        "AnimeShonen",
                                    );
                                    ui.selectable_value(style, VisualStyle::Cartoon2D, "Cartoon2D");
                                });
                        });
                        ui.horizontal(|ui| {
                            color_editor(ui, "roupa:", &mut actor.primary_color, [230, 75, 45]);
                            color_editor(ui, "roupa 2:", &mut actor.secondary_color, [35, 55, 110]);
                            color_editor(ui, "cabelo:", &mut actor.hair_color, [28, 32, 54]);
                        });
                        ui.horizontal(|ui| {
                            color_editor(ui, "pele:", &mut actor.skin_color, [245, 206, 178]);
                            color_editor(ui, "aura:", &mut actor.aura_color, [80, 195, 255]);
                            ui.label("altura:");
                            ui.add(
                                egui::Slider::new(actor.height_scale.get_or_insert(1.0), 0.5..=1.6)
                                    .text("escala"),
                            );
                        });
                        opt_text(ui, "character_preset:", &mut actor.character_preset);
                        opt_text(ui, "voice_preset:", &mut actor.voice_preset);
                        opt_text(
                            ui,
                            "tts_voice Kokoro (alex/dora/santa):",
                            &mut actor.tts_voice,
                        );
                        opt_text(ui, "sprite_dir:", &mut actor.sprite_dir);
                        let dsp = actor.dsp.get_or_insert_with(VoiceDsp::default);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Slider::new(&mut dsp.pitch_ratio, 0.5..=2.0).text("pitch"),
                            );
                            ui.add(egui::Slider::new(&mut dsp.drive, 0.0..=1.0).text("drive"));
                        });
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Slider::new(&mut dsp.echo_delay_ms, 0.0..=400.0)
                                    .text("eco ms"),
                            );
                            ui.add(egui::Slider::new(&mut dsp.echo_mix, 0.0..=0.9).text("eco mix"));
                            ui.add(egui::Slider::new(&mut dsp.gain, 0.0..=2.0).text("gain"));
                        });
                    }
                });

                ui.collapsing(format!("Eventos ({})", self.script.events.len()), |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("+ Evento").clicked() {
                            self.add_event_at_preview();
                        }
                        if ui.button("Duplicar").clicked() {
                            if let Some(ev) = self.script.events.get(self.selected_event).cloned() {
                                self.script.events.push(ev);
                                self.selected_event = self.script.events.len() - 1;
                            }
                        }
                        if ui.button("Remover evento").clicked() && !self.script.events.is_empty() {
                            self.script.events.remove(self.selected_event);
                            self.selected_event = self
                                .selected_event
                                .min(self.script.events.len().saturating_sub(1));
                        }
                    });
                    let summaries: Vec<String> = self
                        .script
                        .events
                        .iter()
                        .enumerate()
                        .map(|(i, ev)| {
                            format!(
                                "#{i} {:.1}s {} {:?}",
                                ev.time,
                                ev.actor,
                                ev.action.unwrap_or(Action::Idle)
                            )
                        })
                        .collect();
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for (i, label) in summaries.iter().enumerate() {
                                if ui
                                    .selectable_label(self.selected_event == i, label)
                                    .clicked()
                                {
                                    self.selected_event = i;
                                }
                            }
                        });
                    if self.selected_event >= self.script.events.len() {
                        self.selected_event = self.script.events.len().saturating_sub(1);
                    }
                    let actor_ids: Vec<String> =
                        self.script.actors.iter().map(|a| a.id.clone()).collect();
                    if let Some(ev) = self.script.events.get_mut(self.selected_event) {
                        ui.horizontal(|ui| {
                            ui.label("tempo (s):");
                            ui.add(
                                egui::DragValue::new(&mut ev.time)
                                    .range(0.0..=300.0)
                                    .speed(0.1),
                            );
                            ui.label("ator:");
                            egui::ComboBox::from_id_salt("event_actor")
                                .selected_text(ev.actor.clone())
                                .show_ui(ui, |ui| {
                                    for id in &actor_ids {
                                        ui.selectable_value(&mut ev.actor, id.clone(), id);
                                    }
                                });
                            ui.label("ação:");
                            let action = ev.action.get_or_insert(Action::Idle);
                            egui::ComboBox::from_id_salt("event_action")
                                .selected_text(format!("{action:?}"))
                                .show_ui(ui, |ui| {
                                    for a in ACTIONS {
                                        ui.selectable_value(action, a, format!("{a:?}"));
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            let mut has_say = ev.say.is_some();
                            if ui.checkbox(&mut has_say, "Fala:").changed() {
                                ev.say = if has_say { Some(String::new()) } else { None };
                            }
                            if let Some(text) = &mut ev.say {
                                ui.text_edit_singleline(text);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("move_vx:");
                            ui.add(egui::DragValue::new(ev.move_vx.get_or_insert(0.0)).speed(5.0));
                            ui.label("câmera:");
                            egui::ComboBox::from_id_salt("event_camera")
                                .selected_text(format!("{:?}", ev.camera))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut ev.camera, None, "—");
                                    ui.selectable_value(
                                        &mut ev.camera,
                                        Some(CameraMode::Wide),
                                        "Wide",
                                    );
                                    ui.selectable_value(
                                        &mut ev.camera,
                                        Some(CameraMode::CloseUp),
                                        "CloseUp",
                                    );
                                    ui.selectable_value(
                                        &mut ev.camera,
                                        Some(CameraMode::ImpactZoom),
                                        "ImpactZoom",
                                    );
                                });
                            ui.label("sfx:");
                            egui::ComboBox::from_id_salt("event_sfx")
                                .selected_text(format!("{:?}", ev.sfx))
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut ev.sfx, None, "—");
                                    for kind in SFX_KINDS {
                                        ui.selectable_value(
                                            &mut ev.sfx,
                                            Some(kind),
                                            format!("{kind:?}"),
                                        );
                                    }
                                });
                        });
                        opt_text(ui, "animation_preset:", &mut ev.animation_preset);
                        opt_text(ui, "wav_path:", &mut ev.wav_path);
                    }
                });

                ui.separator();
                ui.label("Catálogos de presets (busca sem abrir o JSON gigante):");
                ui.horizontal(|ui| {
                    let categories = self.catalog_categories.clone();
                    egui::ComboBox::from_id_salt("catalog_category")
                        .selected_text(self.catalog_category.clone())
                        .show_ui(ui, |ui| {
                            for (cat, records) in &categories {
                                let label = if *records > 0 {
                                    format!("{cat} ({records})")
                                } else {
                                    cat.clone()
                                };
                                ui.selectable_value(&mut self.catalog_category, cat.clone(), label);
                            }
                        });
                    ui.label("ID:");
                    ui.text_edit_singleline(&mut self.catalog_id);
                    if ui.button("Buscar").clicked() {
                        let category = self.catalog_category.clone();
                        let id = self.catalog_id.trim().to_string();
                        match self.catalog_store.get(&category, &id) {
                            Ok(preset) => {
                                self.catalog_found = true;
                                self.catalog_result = serde_json::to_string_pretty(&preset)
                                    .unwrap_or_else(|e| format!("Erro ao formatar preset: {e}"));
                            }
                            Err(e) => {
                                self.catalog_found = false;
                                self.catalog_result = format!("Erro: {e:#}");
                            }
                        }
                    }
                    let applicable = matches!(
                        self.catalog_category.as_str(),
                        "characters" | "voices" | "animations" | "scenarios"
                    );
                    if ui
                        .add_enabled(
                            self.catalog_found && applicable,
                            egui::Button::new("Aplicar"),
                        )
                        .clicked()
                    {
                        let category = self.catalog_category.clone();
                        let id = self.catalog_id.trim().to_string();
                        match apply_catalog_preset(
                            &mut self.script,
                            &category,
                            &id,
                            self.selected_actor,
                            self.selected_event,
                        ) {
                            Ok(msg) => self.status = msg,
                            Err(e) => self.status = format!("Erro ao aplicar: {e:#}"),
                        }
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(120.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&self.catalog_result)
                                    .monospace()
                                    .size(12.0),
                            )
                            .wrap(),
                        );
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Saída MP4:");
                    ui.text_edit_singleline(&mut self.output_path);
                    ui.checkbox(
                        &mut self.use_tts,
                        "TTS (comando do roteiro/env ou SAPI Windows)",
                    );
                });
                ui.horizontal(|ui| {
                    let rendering = self.render_rx.is_some();
                    if ui
                        .add_enabled(!rendering, egui::Button::new("Renderizar MP4"))
                        .clicked()
                    {
                        self.start_render();
                    }
                    if rendering {
                        let (current, total) = self.render_progress;
                        let frac = if total > 0 {
                            current as f32 / total as f32
                        } else {
                            0.0
                        };
                        ui.add(
                            egui::ProgressBar::new(frac).text(format!("frame {current}/{total}")),
                        );
                        if ui.button("Cancelar render").clicked() {
                            self.render_cancel.store(true, Ordering::Relaxed);
                            self.status = "Cancelando render…".to_string();
                        }
                    }
                });
                ui.label(&self.status);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_historico_desfazer_refazer_com_debounce() {
        let mut h = EditHistory::new("a".to_string());
        // Digitar "ab", "abc" rápido = um passo só.
        h.observe("ab", 0.0);
        h.observe("abc", 0.2);
        h.observe("abc", 0.5);
        assert!(h.can_undo("abc"), "edição pendente já desfaz");
        h.observe("abc", 1.0); // parou 0,8s: consolida
        assert_eq!(h.undo("abc").as_deref(), Some("a"));
        assert_eq!(h.redo("a").as_deref(), Some("abc"));
        // Edição nova depois de desfazer limpa o refazer.
        assert_eq!(h.undo("abc").as_deref(), Some("a"));
        h.observe("ax", 2.0);
        h.observe("ax", 3.0);
        assert!(!h.can_redo("ax"));
        assert_eq!(h.undo("ax").as_deref(), Some("a"));
        // Desfazer edição ainda não consolidada volta ao estável.
        h.observe("ay", 4.0);
        assert_eq!(h.undo("ay").as_deref(), Some("a"));
        assert_eq!(h.redo("a").as_deref(), Some("ay"));
        // Teto de 100 passos.
        let mut h2 = EditHistory::new("0".to_string());
        for i in 1..=150 {
            let cur = i.to_string();
            h2.observe(&cur, i as f64 * 2.0);
            h2.observe(&cur, i as f64 * 2.0 + 1.0);
        }
        assert_eq!(h2.undo.len(), 100);
    }

    #[test]
    fn test_duplicar_ator_id_unico_sem_voz() {
        let mut script = EpisodeScript::demo();
        script.actors[0].tts_voice = Some("alex".to_string());
        script.actors[0].voice_preset = Some("v000001".to_string());
        let idx = duplicate_actor(&mut script, 0).expect("duplicou");
        assert_eq!(idx, 1);
        let copy = &script.actors[1];
        assert_eq!(copy.id, format!("{}_copia", script.actors[0].id));
        assert!(copy.name.as_deref().unwrap_or("").contains("(cópia)"));
        assert!(copy.tts_voice.is_none() && copy.voice_preset.is_none());
        assert!(copy.x != script.actors[0].x, "deslocado no palco");
        // Duplicar de novo gera _copia2, sem colidir.
        let idx2 = duplicate_actor(&mut script, 0).expect("duplicou 2");
        assert!(script.actors[idx2].id.ends_with("_copia2"));
        let ids: std::collections::HashSet<&str> =
            script.actors.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids.len(), script.actors.len(), "ids únicos");
        assert!(duplicate_actor(&mut script, 999).is_none());
    }

    #[test]
    fn test_arrastar_evento_na_timeline_encaixa_no_tempo() {
        // Arrastar para o meio de 60s numa faixa 100..900: 30,0s.
        assert!((dragged_event_time(500.0, 60.0, 100.0, 800.0) - 30.0).abs() < 0.01);
        // Encaixe de 0,1s e limites da duração.
        assert!((dragged_event_time(501.0, 60.0, 100.0, 800.0) - 30.1).abs() < 0.01);
        assert_eq!(dragged_event_time(-50.0, 60.0, 100.0, 800.0), 0.0);
        assert_eq!(dragged_event_time(5000.0, 60.0, 100.0, 800.0), 60.0);
    }

    #[test]
    fn test_grade_timeline_tempo_e_clique() {
        // Tempo <-> pixel ida e volta, com clamp nas bordas.
        let x = timeline_x_at_time(15.0, 60.0, 100.0, 800.0);
        assert!((x - 300.0).abs() < 0.01);
        assert!((timeline_time_at_x(x, 60.0, 100.0, 800.0) - 15.0).abs() < 0.01);
        assert_eq!(timeline_time_at_x(-50.0, 60.0, 100.0, 800.0), 0.0);
        assert_eq!(timeline_time_at_x(5000.0, 60.0, 100.0, 800.0), 60.0);
        // Clique pega o evento mais perto dentro do raio, senão nada.
        let points = [(100.0, 20.0), (300.0, 40.0), (305.0, 40.0)];
        assert_eq!(pick_event_at(&points, (302.0, 41.0), 14.0), Some(1));
        assert_eq!(pick_event_at(&points, (304.0, 40.0), 14.0), Some(2));
        assert_eq!(pick_event_at(&points, (600.0, 20.0), 14.0), None);
    }

    #[test]
    fn test_save_open_roundtrip() {
        let dir =
            std::env::temp_dir().join(format!("anime-studio-gui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("episodio.json");
        let mut script = EpisodeScript::demo();
        script.title = "Episódio da GUI".to_string();
        script.bgm_enabled = false;
        script.rain_enabled = false;
        save_script(&script, &path).unwrap();
        let opened = open_script(&path).unwrap();
        assert_eq!(opened.title, "Episódio da GUI");
        assert_eq!(opened.actors.len(), script.actors.len());
        assert_eq!(opened.events.len(), script.events.len());
        assert!(!opened.bgm_enabled);
        assert!(!opened.rain_enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_apply_catalog_preset_targets() {
        let mut script = EpisodeScript::demo();
        let msg = apply_catalog_preset(&mut script, "characters", "c000001", 1, 0).unwrap();
        assert!(msg.contains("ren"));
        assert_eq!(
            script.actors[1].character_preset.as_deref(),
            Some("c000001")
        );
        apply_catalog_preset(&mut script, "voices", "v000050", 0, 0).unwrap();
        assert_eq!(script.actors[0].voice_preset.as_deref(), Some("v000050"));
        apply_catalog_preset(&mut script, "animations", "a000002", 0, 2).unwrap();
        assert_eq!(
            script.events[2].animation_preset.as_deref(),
            Some("a000002")
        );
        apply_catalog_preset(&mut script, "scenarios", "s000480", 0, 0).unwrap();
        assert_eq!(script.scenario_preset.as_deref(), Some("s000480"));
        assert!(apply_catalog_preset(&mut script, "weapons", "w000001", 0, 0).is_err());
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn test_cli_render_tts_ligado_por_padrao_e_no_tts_desliga() {
        let cli = Cli::try_parse_from(["anime-studio", "render", "--script", "ep.json"]).unwrap();
        match cli.command {
            Some(Commands::Render { tts, no_tts, .. }) => {
                assert!(tts && !no_tts, "render padrão deve ligar o TTS");
            }
            _ => panic!("esperava subcomando render"),
        }

        let cli =
            Cli::try_parse_from(["anime-studio", "render", "--script", "ep.json", "--no-tts"])
                .unwrap();
        match cli.command {
            Some(Commands::Render { tts, no_tts, .. }) => {
                assert!(!(tts && !no_tts), "--no-tts deve desligar o TTS");
            }
            _ => panic!("esperava subcomando render"),
        }
    }

    #[test]
    fn test_cli_render_sem_script_falha() {
        assert!(Cli::try_parse_from(["anime-studio", "render"]).is_err());
    }

    #[test]
    fn test_cli_catalog_get_e_list_parseiam() {
        let cli = Cli::try_parse_from(["anime-studio", "catalog", "get", "characters", "c000001"])
            .unwrap();
        match cli.command {
            Some(Commands::Catalog {
                command: CatalogCommands::Get { categoria, id, .. },
            }) => {
                assert_eq!(categoria, "characters");
                assert_eq!(id, "c000001");
            }
            _ => panic!("esperava catalog get"),
        }

        let cli = Cli::try_parse_from(["anime-studio", "catalog", "list"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Commands::Catalog {
                command: CatalogCommands::List { .. }
            })
        ));
    }
}
