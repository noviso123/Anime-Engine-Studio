# Anime Engine Studio

Motor de geração de animes **100% local e gratuito em Rust** (zero IA generativa, zero APIs obrigatórias para renderização).

## Arquitetura (6 Crates)
- `crates/anime-core` — matemática (`Vec2`, `Color`, easing), molas (`Spring1D`), física Verlet (cabelo/capa), IK de 2 ossos e `Viseme`.
- `crates/anime-rig` — esqueleto articulado v2, **12 ações anatômicas**, gravidade/pouso, `squash & stretch`, piscada, dano/ferimentos/integridade dos membros e recuperação automática de `HitReact`.
- `crates/anime-fx` — renderizador vetorial cel-shaded (`tiny-skia`) com cenário urbano (arranha-céus, janelas iluminadas, postes, carros e destruição progressiva), chuva/brasas, aura, sombras em camada, partículas e câmeras `Wide`/`CloseUp`/`ImpactZoom`.
- `crates/anime-audio` — SFX procedurais, BGM procedural, carregador WAV (`hound`), DSP por personagem (`pitch_ratio`, `drive`, `echo`, `gain`) e lip-sync em 8 visemes.
- `crates/anime-render` — pipeline de roteiro JSON/TOML, physics sub-stepping (120 Hz), colisão sólida entre lutadores, velocidade real automática em `Run`/`Walk`, knockback/rebote na arena e exportação MP4 H.264/AAC via FFmpeg.
- `crates/anime-studio` — CLI (`init-demo`, `render`, `gui`) + estúdio desktop (`eframe`/`egui`).

## Catálogos (`catalogs/`)
Mais de **47 categorias × 125.000 presets** em JSON compacto (~5,87 milhões de presets), incluindo:
- Personagens (com trava 1:1 de voz única em `character_voice_lock.json`), Cenários, Animações, Vozes, Física, Ações, Superfícies, Reações, Golpes, VFX, SFX, BGM, Câmeras, Diálogos, Roupas, Expressões, Armas, Poderes, Iluminação, Partículas, Props, Clima, Transições, Shaders, Storyboards, Cabelos, Poses, Legendas, HUD, Criaturas, Veículos, Construções, Itens, Temperaturas, Desastres, Horários, Estações, Céus, Carros, Caminhões, Motos, Ônibus, Aviões, Esportes/Skate, Locais Urbanos, Sons de Veículos e Física de Destruição.

## Como usar
```bash
# Testes
cargo test --workspace

# Compilar em modo release (rápido)
cargo build --release -p anime-studio

# Renderizar um episódio
./target/release/anime-studio render --script colapso_urbano.json --out colapso_urbano.mp4

# Abrir interface gráfica
./target/release/anime-studio gui
```
