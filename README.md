# Anime Engine Studio

Motor de geração de animes **100% local e gratuito em Rust** (zero IA generativa, zero APIs obrigatórias para renderização).

## Pré-requisitos
- **Rust stable** (via rustup) — obrigatório para compilar.
- **FFmpeg** no PATH, com `libx264` e AAC — obrigatório para renderizar MP4.
- **Kokoro** (opcional, recomendado) para TTS local pt-BR fora do Windows; no Windows o SAPI é o fallback. Nenhum modelo de voz vem neste repositório.

## Documentação
- [Esquema do roteiro JSON/TOML](docs/roteiro.md)
- [Catálogos de presets e manifest](docs/catalogos.md)
- [Como contribuir](CONTRIBUTING.md) · [Changelog](CHANGELOG.md)

## Arquitetura (7 Crates)
- `crates/anime-core` — matemática (`Vec2`, `Color`, easing), molas (`Spring1D`), física Verlet (cabelo/capa), IK de 2 ossos e `Viseme`.
- `crates/anime-rig` — esqueleto articulado v2, **12 ações anatômicas**, gravidade/pouso, `squash & stretch`, piscada, campos de dano/integridade dos membros e recuperação automática de `HitReact`.
- `crates/anime-fx` — renderizador vetorial cel-shaded (`tiny-skia`) com cenário urbano (arranha-céus, janelas iluminadas, postes, carros e destruição progressiva), chuva/brasas, aura, sombras em camada, partículas, câmeras `Wide`/`CloseUp`/`ImpactZoom` e legenda com texto (fonte bitmap própria, com acentos pt-BR).
- `crates/anime-audio` — SFX procedurais, BGM procedural (chuva ligável/desligável), carregador WAV (`hound`), DSP por personagem (`pitch_ratio`, `drive`, `echo`, `gain`), lip-sync por visemas a partir do áudio da fala e TTS por personagem (SAPI do Windows com seleção de voz por gênero/rate do preset, ou comando externo plugável).
- `crates/anime-render` — pipeline de roteiro JSON/TOML (com presets do catálogo: `character_preset`, `voice_preset`, `animation_preset`, `scenario_preset`; campo explícito vence o preset), `EpisodeSimulation` reutilizável (preview da GUI e render usam a mesma simulação, com seek determinístico), voz única por personagem validada, physics sub-stepping (120 Hz), colisão sólida entre lutadores, velocidade real automática em `Run`/`Walk`, knockback/rebote na arena e exportação MP4 H.264/AAC via FFmpeg (com progresso e cancelamento).
- `crates/anime-catalog` — acesso preguiçoso aos catálogos: scanner de bytes localiza o preset pelo `id` e parseia só esse objeto (nunca os ~414 MB), normalizadores dos esquemas legado e oficial e geração do manifest com contagens reais.
- `crates/anime-studio` — CLI (`init-demo`, `render`, `gui`, `catalog index|get|list`) + estúdio desktop (`eframe`/`egui`) que abre/salva roteiros reais, edita atores/eventos/cores/DSP, busca e aplica presets, preview da timeline de verdade com seek e render assíncrono com progresso/cancelar.

## Catálogos (`catalogs/`)
Contagens reais medidas por `anime-studio catalog index` (manifest em `catalogs/manifest.json`):
**47 categorias × 125.000 presets = 5.875.000 presets oficiais** nos arquivos `*_100k.json`
(apesar do nome, cada um tem 125.000 registros), mais a 48ª categoria `physics_situations`
(60.000 presets, sem arquivo `_100k`) e a trava 1:1 personagem→voz em
`character_voice_lock.json`: **5.935.001 presets oficiais** no total. Somando os 21 arquivos
de tiers legados (300–10.000 e 1.200, esquema antigo), são 70 arquivos, 6.039.201 registros
e ~414 MB. Categorias: Personagens, Cenários, Animações, Vozes, Física, Ações, Superfícies,
Reações, Golpes, VFX, SFX, BGM, Câmeras, Diálogos, Roupas, Expressões, Armas, Poderes,
Iluminação, Partículas, Props, Clima, Transições, Shaders, Storyboards, Cabelos, Poses,
Legendas, HUD, Criaturas, Veículos, Construções, Itens, Temperaturas, Desastres, Horários,
Estações, Céus, Carros, Caminhões, Motos, Ônibus, Aviões, Esportes/Skate, Locais Urbanos,
Sons de Veículos, Física de Destruição e Situações de Física.

O roteiro referencia presets pelo ID e só as categorias usadas são lidas:

```json
{
  "catalog_dir": "catalogs",
  "scenario_preset": "s000001",
  "actors": [{ "id": "hina", "x": 300, "facing": 1, "character_preset": "c000001" }],
  "events": [{ "time": 0.5, "actor": "hina", "animation_preset": "a000004", "say": "Vamos!" }]
}
```

## Como usar
```bash
# Testes
cargo test --workspace

# Compilar em modo release (rápido)
cargo build --release -p anime-studio

# Renderizar um episódio (TTS ligado por padrão; use --no-tts para desligar)
./target/release/anime-studio render --script colapso_urbano.json --out colapso_urbano.mp4

# Catálogos: gerar manifest, listar categorias e buscar um preset
./target/release/anime-studio catalog index
./target/release/anime-studio catalog list
./target/release/anime-studio catalog get characters c000001

# Abrir interface gráfica
./target/release/anime-studio gui
```

## Vozes e TTS
Cada personagem tem voz própria: a identidade é resolvida por
`voice_preset` explícito, senão a voz travada do `character_preset`
(`character_voice_lock.json`), senão o `wav_path` dos eventos, senão
DSP+nome. Dois atores com a mesma voz no episódio é erro de validação,
salvo `"allow_voice_reuse": true` no roteiro.

Ordem da fala no render: `wav_path` → comando TTS plugável → SAPI do
Windows (voz pt-* do gênero do preset, rate do preset) → aviso nomeado
sem voz (nunca silêncio). Nenhum TTS externo vem embutido: para usar um
local instalado por você, defina `tts_command` no roteiro ou a variável
`ANIME_TTS_COMMAND`, com os placeholders `{text} {out} {voice} {rate}
{pitch}` (executado sem shell):

Backend padrão: **Kokoro** (offline, gratuito, Apache 2.0, uso
comercial ilimitado). Com o wrapper em
`~/workspace/tools/kokoro-fala.sh`, o motor o encontra sozinho —
nem precisa de `tts_command`. Vozes pt-BR: `alex`, `dora` (feminina)
e `santa`, uma por personagem via campo `tts_voice` (placeholder
`{voice}`). Roteiro antigo com voz do Piper (`faber`/`cadu`) é
convertido automaticamente para `alex`/`santa` quando o comando é
Kokoro. Piper só entra se o roteiro pedir explicitamente.

```json
{
  "actors": [
    { "id": "kaito", "x": 320, "facing": 1, "tts_voice": "alex" },
    { "id": "ren", "x": 940, "facing": -1, "tts_voice": "santa" }
  ]
}
```
```bash
ANIME_TTS_COMMAND="espeak-ng -v pt-br -w {out} '{text}'" ./target/release/anime-studio render --script episodio.json
```

## Campos de áudio/cena do episódio
Opcionais e retrocompatíveis: `bgm_enabled` (padrão ligado),
`bgm_volume` (0.75), `rain_enabled` (ligado; chuva do BGM e chuva visual
quando não há `scenario_preset`), `sfx_volume` (0.85) e `voice_volume`
(1.0).

## Sprites por personagem (`sprite_dir`)
Pasta opcional por ator com PNGs locais. Arquivo ausente é ignorado;
arquivo presente mas inválido gera aviso nomeado. Esperados:
`full_body.png`, `poses/pose_walk.png`, `poses/pose_run.png`,
`poses/pose_jump.png`, `poses/pose_punch.png`, `poses/pose_kick.png`,
`poses/pose_dodge.png`, `poses/pose_powerup.png` (flipbook por ação) ou
as partes em camadas `head.png`, `torso.png`, `arm_upper.png`,
`arm_lower.png`, `leg_upper.png`, `leg_lower.png` e `boot.png`
(complemento nos pés; `boot.png` sozinho não substitui o personagem).

## Licença
O código é MIT (ver [LICENSE](LICENSE)), Copyright (c) 2026 Jhonatan
Satiro. Modelos de voz de terceiros (Kokoro e outros) **não** vêm neste
repositório e têm licença própria: confira a licença de cada voz antes
de uso comercial.
