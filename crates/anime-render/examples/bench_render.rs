//! Benchmark de desenho (item 14): simula e desenha N quadros de um
//! roteiro sem FFmpeg/TTS e imprime ms/quadro (simulação e desenho
//! separados). Uso:
//!   cargo run --release --example bench_render -- roteiro.json [quadros] [repetições]
//! Com ANIME_PROFILE=1, o desenho ainda abre por seção.
use anime_render::{EpisodeScript, EpisodeSimulation};
use std::path::Path;
use std::time::Instant;
use tiny_skia::Pixmap;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let script_path = args
        .get(1)
        .map(String::as_str)
        .unwrap_or("demo_episode.json");
    let frames: usize = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(240);
    let reps: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(3);
    let script = EpisodeScript::load(Path::new(script_path))?;
    let mut best = f64::MAX;
    for rep in 0..reps {
        let mut sim = EpisodeSimulation::new(&script)?;
        let mut pixmap = Pixmap::new(script.width, script.height).unwrap();
        let (mut t_tick, mut t_draw) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        let start = Instant::now();
        for _ in 0..frames {
            let t0 = Instant::now();
            sim.tick_frame();
            let t1 = Instant::now();
            sim.render_to(&mut pixmap);
            t_tick += t1 - t0;
            t_draw += t1.elapsed();
        }
        let total = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
        best = best.min(total);
        // Soma de pixels: impede o compilador de descartar o desenho
        // e serve de impressão digital visual entre otimizações.
        let checksum: u64 = pixmap.data().iter().map(|&b| b as u64).sum();
        println!(
            "rep {}: {:.2} ms/quadro (simulação {:.2} + desenho {:.2}) checksum {}",
            rep + 1,
            total,
            t_tick.as_secs_f64() * 1000.0 / frames as f64,
            t_draw.as_secs_f64() * 1000.0 / frames as f64,
            checksum
        );
    }
    println!("melhor: {best:.2} ms/quadro em {frames} quadros de {script_path}");
    Ok(())
}
