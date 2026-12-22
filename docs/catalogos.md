# Catálogos de presets

A pasta `catalogs/` guarda os presets do motor em JSON. São muitos
registros, mas o motor nunca carrega tudo: ele lê só a categoria
pedida e parseia só o preset pedido.

## Contagens reais

Medidas por `anime-studio catalog index` e gravadas em
`catalogs/manifest.json`:

- **49 categorias oficiais** e **5.935.001 presets oficiais**.
- 47 categorias têm arquivo `*_100k.json` com **125.000 registros
  cada** (apesar do nome, são 125 mil, não 100 mil):
  47 × 125.000 = 5.875.000.
- A 48ª categoria é `physics_situations`, com 60.000 presets no
  arquivo `physics_situations_60000.json` (não há arquivo `_100k`).
- `character_voice_lock.json` é a trava 1:1 personagem→voz, contada
  como 1 arquivo-objeto no total oficial.
- Somando os 21 arquivos de tiers legados, são **70 arquivos,
  6.039.201 registros e ~414 MB**.

Categorias oficiais: `actions`, `airplanes`, `animations`, `bgm`,
`buildings`, `buses`, `cameras`, `cars`, `characters`, `creatures`,
`destruction_physics`, `dialogues`, `disasters`, `expressions`,
`hairstyles`, `hud`, `items`, `lighting`, `motorcycles`, `moves`,
`outfits`, `particles`, `physics`, `physics_situations`,
`places_urban`, `poses`, `powers`, `props`, `reactions`, `scenarios`,
`seasons`, `sfx`, `shaders`, `skate_sports`, `skies`, `storyboards`,
`subtitles`, `surfaces`, `temperatures`, `time_of_day`, `transitions`,
`trucks`, `vehicle_sounds`, `vehicles`, `vfx`, `voices`, `weapons`,
`weather` e a trava `character_voice_lock`.

## Oficial x legado

- **Oficial** é o maior tier de cada categoria (o `*_100k.json`, ou o
  `_60000` em `physics_situations`). É dele que o motor busca presets.
  O esquema oficial é abreviado (campos curtos como `n`, `act`, `hs`).
- **Legado** são os tiers menores (`_300` a `_10000`, `_1200`), de
  gerações anteriores, com campos longos e esquema divergente (cor em
  array RGB ou hex, DSP aninhado ou plano). Eles ficam no repo como
  histórico; a normalização na crate `anime-catalog` aceita os dois
  esquemas e devolve sempre a mesma estrutura tipada. Campo ausente
  vira padrão sensato, nunca erro de parse silencioso.

Não apague nem reescreva os JSON gigantes: eles são os dados do
projeto. O `.gitattributes` marca `catalogs/*.json` como
`-diff linguist-generated` para o Git não tentar mostrar diff textual
de arquivo em linha única.

## Manifest

`catalogs/manifest.json` é o índice leve gerado por:

```bash
./target/release/anime-studio catalog index
```

Ele lista, por arquivo: categoria, arquivo, tier, se é oficial,
contagem real de registros (contada por scanner de bytes, sem
parsear tudo), bytes e os campos do primeiro registro. No topo vão
os totais de categorias, arquivos, presets oficiais, registros e
bytes. Regenere o manifest sempre que um arquivo de catálogo mudar.

## Comandos

```bash
# Gerar/atualizar o manifest
./target/release/anime-studio catalog index

# Listar categorias oficiais com contagens
./target/release/anime-studio catalog list

# Buscar um preset pelo ID (só esse objeto é parseado)
./target/release/anime-studio catalog get characters c000001
./target/release/anime-studio catalog get scenarios s125000
./target/release/anime-studio catalog get physics_situations phys_60000
```

Todos aceitam `--dir <pasta>` se os catálogos estiverem fora de
`catalogs/`. Categoria ou ID inexistente falha com mensagem nomeada.

## Como o loader funciona

A crate `anime-catalog` expõe `CatalogStore::get(categoria, id)`:

1. Resolve o arquivo oficial da categoria.
2. Um scanner de bytes que respeita strings e escapes localiza o
   objeto pelo `"id"` dentro do array compacto.
3. Só esse objeto é parseado para JSON. Os bytes da categoria são
   transitórios; o cache guarda só os presets já pedidos.

Resultado prático medido: renderizar um episódio usando presets de
4 categorias teve pico de memória igual ao de um episódio sem preset
(~265 MB do pipeline), sem carregar os ~414 MB de catálogos.

## Usar preset no roteiro e na GUI

No roteiro, referencie pelo ID (detalhes em
[roteiro.md](roteiro.md)):

```json
{
  "catalog_dir": "catalogs",
  "scenario_preset": "s000480",
  "actors": [
    { "id": "hina", "x": 300, "facing": 1, "character_preset": "c000001", "voice_preset": "v000050" }
  ],
  "events": [
    { "time": 0.5, "actor": "hina", "animation_preset": "a000004", "say": "Vamos!" }
  ]
}
```

Campo explícito no roteiro vence o preset; o preset preenche o que
faltar. Só as categorias usadas são lidas, e ID inexistente falha
antes de renderizar com mensagem nomeada.

Na GUI, a seção de catálogos busca por categoria e ID sem abrir o
JSON gigante e o botão **Aplicar** joga o preset no ator selecionado
(`characters`/`voices`), no evento selecionado (`animations`) ou no
cenário do episódio (`scenarios`).
