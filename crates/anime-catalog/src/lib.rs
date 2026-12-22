//! Acesso preguiçoso aos catálogos de presets (`catalogs/*.json`).
//!
//! Os arquivos oficiais são JSON compacto em uma única linha (até ~20 MB por
//! categoria, ~396 MB no total). Esta crate nunca parseia um arquivo inteiro
//! para `serde_json::Value`: um scanner de bytes que respeita strings e
//! escapes localiza o objeto pelo campo `"id"` e só esse objeto é parseado.
//!
//! Escolha de cache: guardamos apenas os presets já pedidos
//! (`HashMap<(categoria, id), Value>`). Os bytes da categoria são lidos,
//! escaneados e liberados a cada busca nova, então a memória fica limitada
//! aos presets em uso mais um arquivo de categoria transitório — nunca os
//! ~396 MB de catálogos.
//!
//! Esquemas reais encontrados (21/12/2026):
//! - `_100k` (oficial): campos abreviados. Ex.: personagem
//!   `{id:"c000001", n, g, r, el, hs, hc:"#hex", oc:"#hex", voice_id}`;
//!   animação `{id:"a000001", act, v, d, sp, kb}`; cenário
//!   `{id:"s000001", b, t, w, fog, gy}`; voz
//!   `{id:"v000001", c, ev, e, rt, pt}` (sem DSP: derivado de `pt`).
//!   Apesar do nome, cada `_100k` tem 125.000 registros (ids até `*125000`).
//! - Tiers legados (300..10000, 1200): campos longos, cores em array RGB ou
//!   hex, DSP aninhado (`dsp{...}`) ou plano (`dsp_pitch_shift` etc.).
//! - `physics_situations` só tem `_30000`/`_60000` (contagem nominal).
//! - `character_voice_lock.json` é um objeto `{personagem: voz}` 1:1.

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Categorias oficiais conhecidas (fallback quando não há manifest).
pub const KNOWN_CATEGORIES: &[&str] = &[
    "actions",
    "airplanes",
    "animations",
    "bgm",
    "buildings",
    "buses",
    "cameras",
    "cars",
    "characters",
    "creatures",
    "destruction_physics",
    "dialogues",
    "disasters",
    "expressions",
    "hairstyles",
    "hud",
    "items",
    "lighting",
    "motorcycles",
    "moves",
    "outfits",
    "particles",
    "physics",
    "physics_situations",
    "places_urban",
    "poses",
    "powers",
    "props",
    "reactions",
    "scenarios",
    "seasons",
    "sfx",
    "shaders",
    "skate_sports",
    "skies",
    "storyboards",
    "subtitles",
    "surfaces",
    "temperatures",
    "time_of_day",
    "transitions",
    "trucks",
    "vehicle_sounds",
    "vehicles",
    "vfx",
    "voices",
    "weapons",
    "weather",
];

fn tier_value(tier: &str) -> Option<u64> {
    if let Some(n) = tier.strip_suffix('k') {
        n.parse::<u64>().ok().map(|v| v * 1000)
    } else {
        tier.parse::<u64>().ok()
    }
}

/// Divide `characters_100k.json` em (`characters`, `100k`).
/// Arquivos sem tier numérico (ex.: `character_voice_lock.json`) retornam
/// (nome inteiro, None).
fn split_catalog_filename(file_name: &str) -> Option<(String, Option<String>)> {
    let stem = file_name.strip_suffix(".json")?;
    if let Some(pos) = stem.rfind('_') {
        let (cat, tier) = stem.split_at(pos);
        let tier = &tier[1..];
        if tier_value(tier).is_some() && !cat.is_empty() {
            return Some((cat.to_string(), Some(tier.to_string())));
        }
    }
    Some((stem.to_string(), None))
}

#[derive(Debug, Clone)]
pub struct CatalogFile {
    pub category: String,
    pub file_name: String,
    pub tier: Option<String>,
    pub path: PathBuf,
}

/// Lista os arquivos de catálogo de um diretório (sem ler o conteúdo).
pub fn list_catalog_files(root: &Path) -> Result<Vec<CatalogFile>> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(root).with_context(|| {
        format!(
            "Não foi possível ler o diretório de catálogos '{}'",
            root.display()
        )
    })?;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "manifest.json" || !name.ends_with(".json") {
            continue;
        }
        if let Some((category, tier)) = split_catalog_filename(&name) {
            out.push(CatalogFile {
                category,
                file_name: name,
                tier,
                path: entry.path(),
            });
        }
    }
    out.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(out)
}

/// Arquivo oficial de uma categoria: o maior tier disponível
/// (`_100k` preferido; `physics_situations` cai para `_60000`).
pub fn official_file(root: &Path, category: &str) -> Result<CatalogFile> {
    let files = list_catalog_files(root)?;
    files
        .into_iter()
        .filter(|f| f.category == category)
        .max_by_key(|f| f.tier.as_deref().and_then(tier_value).unwrap_or(0))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "Categoria de catálogo '{}' não encontrada em '{}'",
                category,
                root.display()
            )
        })
}

// ---------------------------------------------------------------------------
// Scanner de bytes: objetos de topo de um array JSON, respeitando strings.
// ---------------------------------------------------------------------------

/// Itera os intervalos `[inicio, fim)` dos objetos de topo de um array JSON.
/// Se o documento for um objeto (não array), devolve um único intervalo.
fn top_level_object_ranges(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= bytes.len() {
        return ranges;
    }
    if bytes[i] == b'{' {
        // Documento-objeto (ex.: character_voice_lock): um "registro".
        if let Some(end) = scan_balanced(bytes, i) {
            ranges.push((i, end));
        }
        return ranges;
    }
    if bytes[i] != b'[' {
        return ranges;
    }
    i += 1;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => match scan_balanced(bytes, i) {
                Some(end) => {
                    ranges.push((i, end));
                    i = end;
                }
                None => break,
            },
            b']' => break,
            _ => i += 1,
        }
    }
    ranges
}

/// A partir de um `{`/`[`, devolve o índice logo após o fechamento que casa,
/// ignorando chaves dentro de strings (com escapes).
fn scan_balanced(bytes: &[u8], start: usize) -> Option<usize> {
    let mut depth = 0i64;
    let mut in_string = false;
    let mut escaped = false;
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else {
            match b {
                b'"' => in_string = true,
                b'{' | b'[' => depth += 1,
                b'}' | b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Lê uma string JSON a partir da aspa inicial; devolve (conteúdo, fim).
fn scan_json_string(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut i = start + 1;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            let raw = std::str::from_utf8(&bytes[start..=i]).ok()?;
            let value: String = serde_json::from_str(raw).ok()?;
            return Some((value, i + 1));
        }
        i += 1;
    }
    None
}

/// Valor do campo `"id"` de um objeto (sem parsear o objeto inteiro).
fn object_id(bytes: &[u8]) -> Option<String> {
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let (key, after) = scan_json_string(bytes, i)?;
            // Procura ':' e o valor.
            let mut j = after;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if bytes.get(j) == Some(&b':') {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if key == "id" {
                    if bytes.get(j) == Some(&b'"') {
                        return scan_json_string(bytes, j).map(|(v, _)| v);
                    }
                    // id numérico (não ocorre nos catálogos atuais).
                    let start = j;
                    while j < bytes.len()
                        && (bytes[j].is_ascii_digit() || bytes[j] == b'-' || bytes[j] == b'.')
                    {
                        j += 1;
                    }
                    return std::str::from_utf8(&bytes[start..j])
                        .ok()
                        .map(|s| s.to_string());
                }
                // Pula o valor para não confundir string de valor com chave.
                i = skip_value(bytes, j);
                continue;
            }
            i = after;
        } else {
            i += 1;
        }
    }
    None
}

/// Pula um valor JSON a partir de `start`; devolve o índice após o valor.
fn skip_value(bytes: &[u8], start: usize) -> usize {
    match bytes.get(start) {
        Some(b'"') => scan_json_string(bytes, start)
            .map(|(_, e)| e)
            .unwrap_or(bytes.len()),
        Some(b'{') | Some(b'[') => scan_balanced(bytes, start).unwrap_or(bytes.len()),
        _ => {
            let mut i = start;
            while i < bytes.len() && !matches!(bytes[i], b',' | b'}' | b']') {
                i += 1;
            }
            i
        }
    }
}

/// Conta os registros de um arquivo de catálogo sem parsear tudo.
/// Array de objetos: número de objetos de topo. Arquivo-objeto: 1.
pub fn count_records(path: &Path) -> Result<u64> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("Não foi possível ler o catálogo '{}'", path.display()))?;
    Ok(top_level_object_ranges(&bytes).len() as u64)
}

/// Campos (chaves) do primeiro registro, parseando só esse objeto.
pub fn first_record_fields(path: &Path) -> Result<Vec<String>> {
    let bytes = std::fs::read(path)
        .with_context(|| format!("Não foi possível ler o catálogo '{}'", path.display()))?;
    let ranges = top_level_object_ranges(&bytes);
    let Some(&(start, end)) = ranges.first() else {
        return Ok(Vec::new());
    };
    let value: Value = serde_json::from_slice(&bytes[start..end])
        .with_context(|| format!("Primeiro registro inválido em '{}'", path.display()))?;
    Ok(match value {
        Value::Object(map) => map.keys().take(24).cloned().collect(),
        _ => Vec::new(),
    })
}

// ---------------------------------------------------------------------------
// CatalogStore
// ---------------------------------------------------------------------------

pub struct CatalogStore {
    root: PathBuf,
    cache: HashMap<(String, String), Value>,
}

impl CatalogStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            cache: HashMap::new(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Busca um preset pelo id no arquivo oficial da categoria, parseando
    /// somente o objeto pedido. Resultado fica em cache.
    pub fn get(&mut self, category: &str, id: &str) -> Result<Value> {
        let key = (category.to_string(), id.to_string());
        if let Some(v) = self.cache.get(&key) {
            return Ok(v.clone());
        }
        let file = official_file(&self.root, category)?;
        let bytes = std::fs::read(&file.path).with_context(|| {
            format!("Não foi possível ler o catálogo '{}'", file.path.display())
        })?;
        let value = extract_by_id(&bytes, id).ok_or_else(|| {
            anyhow::anyhow!(
                "Preset '{}' não encontrado na categoria '{}' (arquivo {})",
                id,
                category,
                file.file_name
            )
        })?;
        self.cache.insert(key, value.clone());
        Ok(value)
    }
}

fn extract_by_id(bytes: &[u8], id: &str) -> Option<Value> {
    let mut i = 0usize;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) == Some(&b'{') {
        // Documento-objeto (trava personagem->voz): acha a chave pelo scanner
        // e parseia só o valor dela, sem parsear o objeto inteiro.
        let mut j = i + 1;
        while j < bytes.len() {
            if bytes[j] == b'"' {
                let (key, after) = scan_json_string(bytes, j)?;
                let mut k = after;
                while k < bytes.len() && (bytes[k].is_ascii_whitespace() || bytes[k] == b':') {
                    k += 1;
                }
                if key == id {
                    let end = skip_value(bytes, k);
                    return serde_json::from_slice(&bytes[k..end]).ok();
                }
                j = skip_value(bytes, k);
            } else {
                j += 1;
            }
        }
        return None;
    }
    for (start, end) in top_level_object_ranges(bytes) {
        if object_id(&bytes[start..end]).as_deref() == Some(id) {
            return serde_json::from_slice(&bytes[start..end]).ok();
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Normalizadores tipados (esquema legado longo E oficial abreviado)
// ---------------------------------------------------------------------------

fn get_str<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v.get(k).and_then(|x| x.as_str()))
}

fn get_f32(v: &Value, keys: &[&str]) -> Option<f32> {
    keys.iter().find_map(|k| {
        v.get(k).and_then(|x| {
            x.as_f64().map(|n| n as f32).or_else(|| {
                x.as_str().and_then(|s| {
                    s.trim()
                        .trim_end_matches('%')
                        .trim_end_matches("Hz")
                        .trim()
                        .parse::<f32>()
                        .ok()
                })
            })
        })
    })
}

fn get_bool(v: &Value, keys: &[&str]) -> Option<bool> {
    keys.iter().find_map(|k| v.get(k).and_then(|x| x.as_bool()))
}

/// Cor em array RGB `[r,g,b]` ou hex `"#rrggbb"`/`"#rgb"`.
pub fn parse_color(v: &Value) -> Option<[u8; 3]> {
    if let Some(arr) = v.as_array() {
        if arr.len() >= 3 {
            let c = |i: usize| arr[i].as_u64().map(|n| n.min(255) as u8);
            return Some([c(0)?, c(1)?, c(2)?]);
        }
        return None;
    }
    let hex = v.as_str()?.trim().trim_start_matches('#');
    if hex.len() == 6 {
        let p = |s: &str| u8::from_str_radix(s, 16).ok();
        return Some([p(&hex[0..2])?, p(&hex[2..4])?, p(&hex[4..6])?]);
    }
    if hex.len() == 3 {
        let p = |s: &str| u8::from_str_radix(&s.repeat(2), 16).ok();
        return Some([p(&hex[0..1])?, p(&hex[1..2])?, p(&hex[2..3])?]);
    }
    None
}

fn get_color(v: &Value, keys: &[&str]) -> Option<[u8; 3]> {
    keys.iter().find_map(|k| v.get(k).and_then(parse_color))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CharacterPreset {
    pub id: Option<String>,
    pub name: Option<String>,
    pub style: Option<String>,
    pub primary_color: Option<[u8; 3]>,
    pub secondary_color: Option<[u8; 3]>,
    pub hair_color: Option<[u8; 3]>,
    pub skin_color: Option<[u8; 3]>,
    pub aura_color: Option<[u8; 3]>,
    pub has_cape: Option<bool>,
    pub height_scale: Option<f32>,
    pub voice_id: Option<String>,
}

impl CharacterPreset {
    pub fn from_value(v: &Value) -> Self {
        Self {
            id: get_str(v, &["id"]).map(|s| s.to_string()),
            name: get_str(v, &["name", "n"]).map(|s| s.to_string()),
            style: get_str(v, &["style"]).map(|s| s.to_string()),
            // Oficial abreviado: oc = cor da roupa, hc = cor do cabelo.
            primary_color: get_color(v, &["primary_color", "outfit_primary", "oc"]),
            secondary_color: get_color(v, &["secondary_color", "outfit_secondary"]),
            hair_color: get_color(v, &["hair_color", "hc"]),
            skin_color: get_color(v, &["skin_color"]),
            aura_color: get_color(v, &["aura_color"]),
            has_cape: get_bool(v, &["has_cape"]),
            height_scale: get_f32(v, &["height_scale", "hs"]),
            voice_id: get_str(v, &["voice_id", "v"]).map(|s| s.to_string()),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimationPreset {
    pub id: Option<String>,
    pub action: Option<String>,
    pub move_vx: Option<f32>,
    pub camera: Option<String>,
    pub speed_lines: Option<f32>,
    pub impact_flash: Option<f32>,
    pub duration: Option<f32>,
    pub speed_mult: Option<f32>,
    pub knockback: Option<f32>,
}

impl AnimationPreset {
    pub fn from_value(v: &Value) -> Self {
        let action = get_str(v, &["action", "base_action", "act", "engine_action", "ea"])
            .map(|s| s.to_string());
        let knockback = get_f32(v, &["knockback_x", "kb"]);
        let intensity = get_f32(v, &["intensity"]);
        // Linhas de velocidade: explícito no legado; no esquema 2000 deriva
        // da intensidade só para ações rápidas (Idle não ganha linhas).
        let fast = matches!(
            action.as_deref(),
            Some("Run" | "Punch" | "Kick" | "Dodge" | "PowerUp" | "Jump")
        );
        let speed_lines = get_f32(v, &["speed_lines"]).or_else(|| {
            if fast {
                intensity.map(|i| i.clamp(0.0, 1.0))
            } else {
                None
            }
        });
        let impact_flash = get_f32(v, &["impact_flash"]).or(match (action.as_deref(), knockback) {
            (Some("Punch" | "Kick"), Some(kb)) if kb > 0.0 => Some(0.8),
            _ => None,
        });
        Self {
            id: get_str(v, &["id"]).map(|s| s.to_string()),
            action,
            move_vx: get_f32(v, &["move_vx"]),
            camera: get_str(v, &["camera", "camera_hint"]).map(|s| s.to_string()),
            speed_lines,
            impact_flash,
            duration: get_f32(v, &["duration_sec", "d", "duration"]),
            speed_mult: get_f32(v, &["speed_mult", "sp"]),
            knockback,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceDspPreset {
    pub pitch_ratio: f32,
    pub drive: f32,
    pub echo_delay_ms: f32,
    pub echo_mix: f32,
    pub gain: f32,
}

impl Default for VoiceDspPreset {
    fn default() -> Self {
        Self {
            pitch_ratio: 1.0,
            drive: 0.0,
            echo_delay_ms: 0.0,
            echo_mix: 0.0,
            gain: 1.0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VoicePreset {
    pub id: Option<String>,
    /// Categoria/gênero: "M"/"F" no oficial, "masculina"/"feminina"/
    /// "diversa" nos legados.
    pub category: Option<String>,
    pub edge_voice: Option<String>,
    pub rate_pct: Option<f32>,
    pub pitch_hz: Option<f32>,
    pub dsp: VoiceDspPreset,
}

impl VoicePreset {
    pub fn from_value(v: &Value) -> Self {
        let rate_pct = get_f32(v, &["rate_pct", "rate", "rt"]);
        let pitch_hz = get_f32(v, &["pitch_hz", "pitch", "pt"]);
        // DSP aninhado (legado 500), plano (2000/10000) ou derivado do
        // pitch em Hz (oficial _100k não traz DSP).
        let nested = v.get("dsp");
        let pick = |nested_keys: &[&str], flat_keys: &[&str]| -> Option<f32> {
            nested
                .and_then(|d| get_f32(d, nested_keys))
                .or_else(|| get_f32(v, flat_keys))
        };
        let dsp = VoiceDspPreset {
            pitch_ratio: pick(&["pitch_ratio"], &["dsp_pitch_shift"])
                .or_else(|| pitch_hz.map(|hz| (1.0 + hz / 100.0).clamp(0.5, 2.0)))
                .unwrap_or(1.0),
            drive: pick(&["drive"], &["dsp_drive"]).unwrap_or(0.0),
            echo_delay_ms: pick(&["echo_delay_ms"], &["dsp_echo_delay_ms"]).unwrap_or(0.0),
            echo_mix: pick(&["echo_mix"], &["dsp_echo"]).unwrap_or(0.0),
            gain: pick(&["gain"], &["dsp_gain"]).unwrap_or(1.0),
        };
        Self {
            id: get_str(v, &["id"]).map(|s| s.to_string()),
            category: get_str(v, &["category", "c"]).map(|s| s.to_string()),
            edge_voice: get_str(v, &["edge_voice", "ev"]).map(|s| s.to_string()),
            rate_pct,
            pitch_hz,
            dsp,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScenarioPreset {
    pub id: Option<String>,
    pub biome: Option<String>,
    pub time_of_day: Option<String>,
    pub weather: Option<String>,
    pub sky_top: Option<[u8; 3]>,
    pub sky_bottom: Option<[u8; 3]>,
    pub ground_color: Option<[u8; 3]>,
    /// 0..=1 (derivado do clima quando o esquema não traz intensidade).
    pub rain_intensity: Option<f32>,
    pub ember_intensity: Option<f32>,
    pub star_intensity: Option<f32>,
    pub fog_density: Option<f32>,
    pub ground_y_ratio: Option<f32>,
    /// Vento horizontal do clima (px/s² sobre cabelo/capa/chuva).
    pub wind_x: Option<f32>,
    /// Luz do dia 0..=1 derivada do horário (Noite/Eclipse ~0,
    /// Alvorada/Crepúsculo no meio, Meio-dia 1). Decide Sol × Lua ×
    /// estrelas no desenho: nunca os três cheios ao mesmo tempo.
    pub daylight: Option<f32>,
}

impl ScenarioPreset {
    pub fn from_value(v: &Value) -> Self {
        let weather = get_str(v, &["weather", "w"]).map(|s| s.to_string());
        let time_of_day = get_str(v, &["time_of_day", "t"]).map(|s| s.to_string());
        // Intensidades: explícitas (2000), booleanas (300) ou derivadas do
        // clima/horário (oficial _100k só traz b/t/w/fog/gy).
        let rain = get_f32(v, &["rain_intensity"])
            .or_else(|| get_bool(v, &["rain"]).map(|b| if b { 1.0 } else { 0.0 }))
            .or(match weather.as_deref() {
                Some("Chuva") => Some(1.0),
                Some("Tempestade") => Some(1.6),
                Some("Neve") => Some(0.5),
                Some(_) => Some(0.0),
                None => None,
            });
        let embers = get_f32(v, &["ember_intensity"])
            .or_else(|| get_bool(v, &["embers"]).map(|b| if b { 1.0 } else { 0.0 }))
            .or(match weather.as_deref() {
                Some("Brasas" | "Aurora") => Some(1.4),
                Some(_) => Some(0.35),
                None => None,
            });
        let stars = get_bool(v, &["stars"])
            .map(|b| if b { 1.0 } else { 0.0 })
            .or(match time_of_day.as_deref() {
                Some("Noite" | "Eclipse") => Some(1.6),
                Some("Crepusculo" | "Alvorada" | "PorDoSol") => Some(0.8),
                Some(_) => Some(0.15),
                None => None,
            });
        let daylight = get_f32(v, &["daylight"]).or(match time_of_day.as_deref() {
            Some("Noite") => Some(0.04),
            Some("Eclipse") => Some(0.10),
            Some("Crepusculo") => Some(0.30),
            Some("PorDoSol") => Some(0.36),
            Some("Alvorada") => Some(0.46),
            Some("Manha") => Some(0.78),
            Some("Tarde") => Some(0.88),
            Some("Meio-dia") => Some(1.0),
            Some(_) => Some(0.55),
            None => None,
        });
        let wind_x = get_f32(v, &["wind_x", "wind"]).or_else(|| match weather.as_deref() {
            Some("Tempestade") => Some(-650.0),
            Some("Chuva") => Some(-320.0),
            Some("Neve") => Some(-160.0),
            Some("Brasas" | "Aurora") => Some(120.0),
            Some(_) => Some(-60.0),
            None => None,
        });
        Self {
            id: get_str(v, &["id"]).map(|s| s.to_string()),
            biome: get_str(v, &["biome", "theme", "b"]).map(|s| s.to_string()),
            time_of_day,
            weather,
            sky_top: get_color(v, &["sky_top"]),
            sky_bottom: get_color(v, &["sky_bottom"]),
            ground_color: get_color(v, &["ground_color"]),
            rain_intensity: rain,
            ember_intensity: embers,
            star_intensity: stars,
            fog_density: get_f32(v, &["fog_density", "fog"]),
            ground_y_ratio: get_f32(v, &["ground_y_ratio", "gy"]),
            wind_x,
            daylight,
        }
    }
}

// ---------------------------------------------------------------------------
// Manifest
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ManifestEntry {
    pub category: String,
    pub file: String,
    pub tier: Option<String>,
    pub official: bool,
    pub records: u64,
    pub bytes: u64,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogManifest {
    pub generated_by: String,
    pub categories: usize,
    pub files: usize,
    /// Soma dos registros dos arquivos oficiais (um por categoria).
    pub official_presets: u64,
    /// Soma de todos os arquivos, incluindo tiers legados.
    pub total_records_all_files: u64,
    pub total_bytes: u64,
    pub entries: Vec<ManifestEntry>,
}

/// Gera o manifest contando registros reais arquivo a arquivo (scanner,
/// um arquivo por vez; nada de parsear os ~396 MB para Value).
pub fn build_manifest(root: &Path) -> Result<CatalogManifest> {
    let files = list_catalog_files(root)?;
    // Oficial = maior tier de cada categoria.
    let mut best: HashMap<String, u64> = HashMap::new();
    for f in &files {
        let v = f.tier.as_deref().and_then(tier_value).unwrap_or(0);
        let e = best.entry(f.category.clone()).or_insert(0);
        *e = (*e).max(v);
    }
    let mut entries = Vec::new();
    let mut official_presets = 0u64;
    let mut total_records = 0u64;
    let mut total_bytes = 0u64;
    for f in &files {
        let records = count_records(&f.path)?;
        let bytes = std::fs::metadata(&f.path).map(|m| m.len()).unwrap_or(0);
        let fields = first_record_fields(&f.path).unwrap_or_default();
        let official = f.tier.as_deref().and_then(tier_value).unwrap_or(0)
            == best.get(&f.category).copied().unwrap_or(0);
        if official {
            official_presets += records;
        }
        total_records += records;
        total_bytes += bytes;
        entries.push(ManifestEntry {
            category: f.category.clone(),
            file: f.file_name.clone(),
            tier: f.tier.clone(),
            official,
            records,
            bytes,
            fields,
        });
    }
    Ok(CatalogManifest {
        generated_by: "anime-studio catalog index".to_string(),
        categories: best.len(),
        files: entries.len(),
        official_presets,
        total_records_all_files: total_records,
        total_bytes,
        entries,
    })
}

/// Lê `manifest.json` se existir (para listagens e GUI).
pub fn load_manifest(root: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(root.join("manifest.json")).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("anime-catalog-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_horario_do_preset_vira_luz_do_dia() {
        let noite = ScenarioPreset::from_value(&serde_json::json!({"t":"Noite","w":"Tempestade"}));
        assert!(noite.daylight.unwrap() < 0.1);
        assert_eq!(noite.rain_intensity, Some(1.6));
        let alvorada =
            ScenarioPreset::from_value(&serde_json::json!({"t":"Alvorada","w":"Tempestade"}));
        let d = alvorada.daylight.unwrap();
        assert!((0.35..0.6).contains(&d), "alvorada {d}");
        let meio_dia = ScenarioPreset::from_value(&serde_json::json!({"t":"Meio-dia","w":"Limpo"}));
        assert_eq!(meio_dia.daylight, Some(1.0));
    }

    #[test]
    fn test_get_finds_id_in_middle_and_missing_id_errors() {
        let dir = fixture_dir("get");
        // String com chaves/aspas escapadas no meio para provar o scanner.
        std::fs::write(
            dir.join("characters_100k.json"),
            r#"[{"id":"c000001","n":"A } ] \"x\""},{"id":"c000002","n":"Meio"},{"id":"c000003","n":"Fim"}]"#,
        )
        .unwrap();
        std::fs::write(dir.join("characters_500.json"), r#"[{"id":"char_001"}]"#).unwrap();
        let mut store = CatalogStore::new(&dir);
        let v = store.get("characters", "c000002").unwrap();
        assert_eq!(v["n"], "Meio");
        // Cache: segunda busca devolve o mesmo preset.
        assert_eq!(store.get("characters", "c000002").unwrap()["n"], "Meio");
        let err = store.get("characters", "c999999").unwrap_err().to_string();
        assert!(err.contains("não encontrado"), "erro inesperado: {err}");
        let err = store
            .get("categoria_que_nao_existe", "x")
            .unwrap_err()
            .to_string();
        assert!(err.contains("não encontrada"), "erro inesperado: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_count_records_and_manifest() {
        let dir = fixture_dir("count");
        std::fs::write(
            dir.join("voices_100k.json"),
            r#"[{"id":"v1"},{"id":"v2"},{"id":"v3"},{"id":"v4"}]"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("voices_500.json"),
            "[\n {\"id\": \"voice_001\"},\n {\"id\": \"voice_002\"}\n]",
        )
        .unwrap();
        std::fs::write(
            dir.join("character_voice_lock.json"),
            r#"{"c1":"v1","c2":"v2"}"#,
        )
        .unwrap();
        assert_eq!(count_records(&dir.join("voices_100k.json")).unwrap(), 4);
        assert_eq!(
            count_records(&dir.join("character_voice_lock.json")).unwrap(),
            1
        );
        let manifest = build_manifest(&dir).unwrap();
        assert_eq!(manifest.categories, 2);
        assert_eq!(manifest.files, 3);
        // Oficial: voices_100k (4) + trava (1). Legado voices_500 fora.
        assert_eq!(manifest.official_presets, 5);
        assert_eq!(manifest.total_records_all_files, 7);
        let official = manifest
            .entries
            .iter()
            .find(|e| e.file == "voices_100k.json")
            .unwrap();
        assert!(official.official);
        assert_eq!(official.fields, vec!["id".to_string()]);
        // Trava 1:1 acessível pelo store.
        let mut store = CatalogStore::new(&dir);
        assert_eq!(
            store.get("character_voice_lock", "c2").unwrap(),
            json!("v2")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_normalizers_accept_old_and_new_schemas() {
        // Personagem legado RGB x oficial abreviado hex.
        let old = CharacterPreset::from_value(&json!({
            "id": "char_001", "name": "Fighter_001", "style": "AnimeShonen",
            "has_cape": true, "height_scale": 0.95, "voice_id": "voice_001",
            "primary_color": [67, 98, 131], "hair_color": [23, 17, 31]
        }));
        assert_eq!(old.primary_color, Some([67, 98, 131]));
        assert_eq!(old.has_cape, Some(true));
        let new = CharacterPreset::from_value(&json!({
            "id": "c000001", "n": "Hina Sato", "hs": 0.85,
            "hc": "#8b0000", "oc": "#e6b800", "voice_id": "v000001"
        }));
        assert_eq!(new.name.as_deref(), Some("Hina Sato"));
        assert_eq!(new.hair_color, Some([0x8b, 0x00, 0x00]));
        assert_eq!(new.primary_color, Some([0xe6, 0xb8, 0x00]));
        assert_eq!(new.height_scale, Some(0.85));

        // Voz: DSP aninhado, plano e derivado do pitch (oficial sem DSP).
        let nested = VoicePreset::from_value(&json!({
            "id": "voice_001", "rate": "-17%", "pitch": "-17Hz",
            "dsp": {"pitch_ratio": 0.78, "drive": 0.04, "echo_delay_ms": 37, "echo_mix": 0.07, "gain": 1}
        }));
        assert_eq!(nested.rate_pct, Some(-17.0));
        assert_eq!(nested.dsp.pitch_ratio, 0.78);
        assert_eq!(nested.dsp.echo_delay_ms, 37.0);
        let flat = VoicePreset::from_value(&json!({
            "id": "voice_0001", "rate_pct": -16, "pitch_hz": 9,
            "dsp_pitch_shift": 0.919, "dsp_drive": 0.21, "dsp_echo": 0.09, "dsp_gain": 1.12
        }));
        assert_eq!(flat.dsp.pitch_ratio, 0.919);
        assert_eq!(flat.dsp.echo_mix, 0.09);
        let official = VoicePreset::from_value(&json!({
            "id": "v000001", "c": "M", "ev": "pt-BR-AntonioNeural", "rt": -21, "pt": -29
        }));
        assert_eq!(official.edge_voice.as_deref(), Some("pt-BR-AntonioNeural"));
        assert!((official.dsp.pitch_ratio - 0.71).abs() < 0.001);

        // Animação oficial abreviada e cenário oficial por clima.
        let anim = AnimationPreset::from_value(&json!({
            "id": "a000004", "act": "Punch", "v": "Rapido", "d": 0.7, "sp": 1.0, "kb": 4
        }));
        assert_eq!(anim.action.as_deref(), Some("Punch"));
        assert_eq!(anim.duration, Some(0.7));
        assert_eq!(anim.impact_flash, Some(0.8));
        let scene = ScenarioPreset::from_value(&json!({
            "id": "s000001", "b": "Dojo", "t": "Noite", "w": "Tempestade", "fog": 0.4, "gy": 0.82
        }));
        assert_eq!(scene.rain_intensity, Some(1.6));
        assert_eq!(scene.star_intensity, Some(1.6));
        assert_eq!(scene.ground_y_ratio, Some(0.82));
        // Campo ausente nunca panica.
        assert_eq!(
            CharacterPreset::from_value(&json!({})),
            CharacterPreset::default()
        );
    }
}
