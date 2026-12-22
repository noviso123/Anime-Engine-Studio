# Contribuindo

## Pré-requisitos

- **Rust stable** (via [rustup](https://rustup.rs)) — obrigatório.
- **FFmpeg** no PATH, com `libx264` e AAC — obrigatório para
  renderizar MP4.
- **Piper** (opcional) para TTS local fora do Windows; no Windows o
  motor usa o SAPI. Nenhum modelo de voz vem no repositório.

## Build e testes

```bash
cargo test --workspace
cargo build --release -p anime-studio
./target/release/anime-studio render --script demo_episode.json --out demo.mp4
./target/release/anime-studio gui
```

O CI (`.github/workflows/ci.yml`) roda testes e build release em
push e pull request para a `main`. Clippy e rustfmt ainda não são
gate: o código atual tem warnings/diffs conhecidos. Não faça reforma
gigante de formatação num PR só; corrija no arquivo que você tocar.

## Onde fica cada coisa

| Pasta | Responsabilidade |
|---|---|
| `crates/anime-core` | Matemática, easing, molas, Verlet, IK, visemas. |
| `crates/anime-rig` | Esqueleto procedural e as 12 ações. |
| `crates/anime-fx` | Render vetorial, cenário, partículas, legenda, sprites. |
| `crates/anime-audio` | SFX/BGM procedurais, DSP, lip-sync, TTS. |
| `crates/anime-catalog` | Loader preguiçoso de presets e manifest. |
| `crates/anime-render` | Roteiro JSON/TOML, simulação, pipeline para MP4. |
| `crates/anime-studio` | CLI e GUI desktop (egui). |
| `catalogs/` | Presets em JSON (ver `docs/catalogos.md`). |
| `voices/` | WAVs de voz de exemplo dos roteiros da raiz. |
| `docs/` | Esquema do roteiro e dos catálogos. |

## Regras da casa

- **Não commite modelos de voz** (`.onnx`), `target/`, renders
  temporários nem `_anime_tmp/` — o `.gitignore` já cobre isso.
  Modelos de terceiros têm licença própria; confira antes de usar.
- **Não apague nem reescreva os JSON gigantes** de `catalogs/`. Se
  mudar um catálogo, regenere o manifest com
  `anime-studio catalog index` e commite o manifest junto.
- Roteiro novo ou campo novo: atualize `docs/roteiro.md` e adicione
  teste. Campo explícito no roteiro sempre vence preset.
- Mensagens de erro para o usuário em português e nomeadas (quem,
  qual arquivo, qual ID). Nada de engolir erro em silêncio.
- Voz é única por personagem: não introduza reuso silencioso de voz
  entre atores do mesmo episódio.
