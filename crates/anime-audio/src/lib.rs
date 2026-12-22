use anime_core::{Rng, Viseme};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

pub const SAMPLE_RATE: u32 = 44100;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceDsp {
    pub pitch_ratio: f32, // 0.7 = deeper, 1.3 = higher
    pub drive: f32,       // 0.0 = clean, >0 = gritty/robotic
    pub echo_delay_ms: f32,
    pub echo_mix: f32,
    pub gain: f32,
}

impl Default for VoiceDsp {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SfxKind {
    Footstep,
    Whoosh,
    PunchImpact,
    PowerAura,
    Explosion,
}

/// Trilha estéreo do episódio (item 11): canais esquerdo/direito
/// separados, pan de potência igual por posição do ator na tela.
pub struct AudioTrack {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub sample_rate: u32,
}

/// Ganhos (L, R) de potência igual para pan em -1 (esquerda) ..= 1
/// (direita): L² + R² constante, centro em ~0,707 por canal.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let p = pan.clamp(-1.0, 1.0);
    let angle = (p + 1.0) * std::f32::consts::FRAC_PI_4;
    (angle.cos(), angle.sin())
}

/// Pan a partir da posição x do ator no quadro (0..=width), limitado
/// a ±limit para a voz nunca sumir de um ouvido.
pub fn pan_from_x(x: f32, width: f32, limit: f32) -> f32 {
    if width <= 0.0 {
        return 0.0;
    }
    ((x / width) * 2.0 - 1.0).clamp(-limit.abs(), limit.abs())
}

impl AudioTrack {
    pub fn new(duration_secs: f32, sample_rate: u32) -> Self {
        let len = (duration_secs.max(0.0) * sample_rate as f32).ceil() as usize;
        Self {
            left: vec![0.0; len],
            right: vec![0.0; len],
            sample_rate,
        }
    }

    pub fn len(&self) -> usize {
        self.left.len()
    }

    pub fn is_empty(&self) -> bool {
        self.left.is_empty()
    }

    /// Energia total dos dois canais (medição/teste).
    pub fn energy(&self) -> f32 {
        self.left
            .iter()
            .chain(self.right.iter())
            .map(|s| s * s)
            .sum()
    }

    /// Pico absoluto dos dois canais.
    pub fn peak(&self) -> f32 {
        self.left
            .iter()
            .chain(self.right.iter())
            .fold(0.0_f32, |m, s| m.max(s.abs()))
    }

    pub fn mix_at(&mut self, start_sec: f32, clip: &[f32], gain: f32) {
        self.mix_at_pan(start_sec, clip, gain, 0.0);
    }

    /// Mistura um clipe mono com pan (-1 esquerda ..= 1 direita).
    pub fn mix_at_pan(&mut self, start_sec: f32, clip: &[f32], gain: f32, pan: f32) {
        let (gl, gr) = pan_gains(pan);
        // Compensa o centro (0,707) para o volume percebido não cair.
        let norm = std::f32::consts::SQRT_2;
        self.mix_at_gains(start_sec, clip, gain * gl * norm, gain * gr * norm, None);
    }

    /// Mistura com envelope de ganho por amostra (ducking do BGM):
    /// `envelope` é indexado pela posição absoluta na trilha.
    pub fn mix_at_envelope(&mut self, start_sec: f32, clip: &[f32], gain: f32, envelope: &[f32]) {
        self.mix_at_gains(start_sec, clip, gain, gain, Some(envelope));
    }

    fn mix_at_gains(
        &mut self,
        start_sec: f32,
        clip: &[f32],
        gain_l: f32,
        gain_r: f32,
        envelope: Option<&[f32]>,
    ) {
        let start = (start_sec * self.sample_rate as f32).max(0.0) as usize;
        for (i, &s) in clip.iter().enumerate() {
            let idx = start + i;
            if idx >= self.left.len() {
                break;
            }
            let env = envelope.and_then(|e| e.get(idx)).copied().unwrap_or(1.0);
            self.left[idx] = (self.left[idx] + s * gain_l * env).clamp(-0.98, 0.98);
            self.right[idx] = (self.right[idx] + s * gain_r * env).clamp(-0.98, 0.98);
        }
    }

    /// Masterização final: normaliza o pico para 0,89 (só atenua,
    /// nunca amplifica ruído) e aplica fade de 10 ms nas pontas
    /// para não estalar. Devolve o ganho aplicado.
    pub fn master(&mut self) -> f32 {
        let peak = self.peak();
        let gain = if peak > 0.89 { 0.89 / peak } else { 1.0 };
        let fade = ((self.sample_rate as f32 * 0.010) as usize).min(self.len() / 2);
        for i in 0..self.len() {
            let f = if fade == 0 {
                1.0
            } else if i < fade {
                i as f32 / fade as f32
            } else if i >= self.len() - fade {
                (self.len() - 1 - i) as f32 / fade as f32
            } else {
                1.0
            };
            self.left[i] *= gain * f;
            self.right[i] *= gain * f;
        }
        gain
    }

    pub fn save_wav(&self, path: &Path) -> Result<()> {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: self.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec)
            .with_context(|| format!("Failed to create WAV {}", path.display()))?;
        for i in 0..self.len() {
            for s in [self.left[i], self.right[i]] {
                let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                writer.write_sample(v)?;
            }
        }
        writer.finalize()?;
        Ok(())
    }
}

/// Envelope de ducking: 1,0 fora das falas, caindo para `depth`
/// durante cada região de voz (com margem, ataque e release suaves
/// em segundos). Regiões em (início, fim) segundos.
pub fn ducking_envelope(
    len: usize,
    sample_rate: u32,
    regions: &[(f32, f32)],
    depth: f32,
) -> Vec<f32> {
    let sr = sample_rate as f32;
    let attack = (0.08 * sr).max(1.0);
    let release = (0.35 * sr).max(1.0);
    let pad = 0.15;
    // Alvo binário suavizado por dois passes (ataque rápido, release lento).
    let mut env = vec![1.0_f32; len];
    let depth = depth.clamp(0.0, 1.0);
    for &(start, end) in regions {
        let a = (((start - pad).max(0.0)) * sr) as usize;
        let b = (((end + pad).max(0.0)) * sr) as usize;
        for slot in env.iter_mut().take(b.min(len)).skip(a) {
            *slot = depth;
        }
    }
    // Suaviza descidas com constante de ataque e subidas com release.
    let mut cur = 1.0_f32;
    for slot in env.iter_mut() {
        let tau = if *slot < cur { attack } else { release };
        cur += (*slot - cur) * (1.0 - (-1.0 / tau).exp());
        *slot = cur;
    }
    env
}

pub fn load_wav_mono(path: &Path) -> Result<(Vec<f32>, u32)> {
    let mut reader = hound::WavReader::open(path)
        .with_context(|| format!("Failed to open WAV {}", path.display()))?;
    let spec = reader.spec();
    let channels = spec.channels as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let max = (1_i64 << (spec.bits_per_sample.saturating_sub(1))) as f32;
            reader
                .samples::<i32>()
                .filter_map(Result::ok)
                .map(|s| s as f32 / max.max(1.0))
                .collect()
        }
    };
    let mut mono = Vec::with_capacity(raw.len() / channels.max(1));
    for chunk in raw.chunks(channels.max(1)) {
        let sum: f32 = chunk.iter().sum();
        mono.push(sum / chunk.len() as f32);
    }
    Ok((mono, spec.sample_rate))
}

/// Reamostragem linear entre taxas (ex.: WAV de voz 22050 Hz -> 44100 Hz),
/// preservando a duração. Taxa igual ou inválida devolve cópia das amostras.
pub fn resample_linear(samples: &[f32], from_rate: u32, to_rate: u32) -> Vec<f32> {
    if samples.is_empty() || from_rate == 0 || to_rate == 0 || from_rate == to_rate {
        return samples.to_vec();
    }
    let out_len =
        ((samples.len() as f64 * to_rate as f64 / from_rate as f64).round() as usize).max(1);
    let step = from_rate as f64 / to_rate as f64;
    (0..out_len)
        .map(|i| {
            let src_pos = i as f64 * step;
            let idx = src_pos.floor() as usize;
            let frac = (src_pos - idx as f64) as f32;
            let a = *samples.get(idx).unwrap_or(&0.0);
            let b = *samples.get(idx + 1).unwrap_or(&a);
            a + (b - a) * frac
        })
        .collect()
}

/// Time-stretch por overlap-add (janela de Hann): muda a duração por
/// `factor` (>1 alonga) sem mudar o pitch. Determinístico.
pub fn time_stretch_ola(samples: &[f32], factor: f32) -> Vec<f32> {
    if samples.is_empty() || factor <= 0.0 || (factor - 1.0).abs() < 0.001 {
        return samples.to_vec();
    }
    let win = 1024_usize.min(samples.len().max(1));
    let synth_hop = (win / 4).max(1);
    let analysis_hop = (synth_hop as f32 / factor).max(1.0);
    let out_len = (samples.len() as f32 * factor).round() as usize + win;
    let mut out = vec![0.0_f32; out_len];
    let mut norm = vec![0.0_f32; out_len];
    let window: Vec<f32> = (0..win)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / win as f32).cos())
        .collect();
    // WSOLA: cada janela procura, perto da posição nominal, o
    // deslocamento que melhor casa (correlação) com a cauda já
    // sintetizada — sem isso o OLA puro gera artefato e pitch sujo.
    let overlap = win - synth_hop;
    let search = (win / 2) as i64;
    let mut in_pos = 0.0_f32;
    let mut out_pos = 0_usize;
    while (in_pos as usize) < samples.len() && out_pos + win <= out_len {
        let nominal = in_pos as i64;
        let start = if out_pos == 0 {
            nominal.max(0) as usize
        } else {
            let mut best = nominal;
            let mut best_score = f32::MIN;
            let mut cand = nominal - search;
            while cand <= nominal + search {
                if cand >= 0 {
                    let c = cand as usize;
                    let mut score = 0.0_f32;
                    let mut energy = 0.0_f32;
                    for i in 0..overlap {
                        let s = samples.get(c + i).copied().unwrap_or(0.0);
                        score += s * out[out_pos + i];
                        energy += s * s;
                    }
                    let norm_score = score / (energy.sqrt() + 1e-6);
                    if norm_score > best_score {
                        best_score = norm_score;
                        best = cand;
                    }
                }
                cand += 4;
            }
            best.max(0) as usize
        };
        for i in 0..win {
            let s = samples.get(start + i).copied().unwrap_or(0.0);
            out[out_pos + i] += s * window[i];
            norm[out_pos + i] += window[i];
        }
        in_pos += analysis_hop;
        out_pos += synth_hop;
    }
    let target = (samples.len() as f32 * factor).round() as usize;
    out.truncate(target.max(1));
    norm.truncate(out.len());
    for (o, n) in out.iter_mut().zip(norm.iter()) {
        if *n > 0.05 {
            *o /= n;
        }
    }
    out
}

/// Pitch shift SEM mudar a duração (item 11): reamostra por `ratio`
/// (muda pitch e duração) e depois time-stretcha de volta pelo mesmo
/// fator. Ratio 1,25 = voz mais aguda, mesma duração da fala — a
/// legenda e o lip-sync não dessincronizam.
pub fn pitch_shift_preserve_duration(samples: &[f32], ratio: f32) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let ratio = ratio.clamp(0.5, 2.0);
    if (ratio - 1.0).abs() < 0.001 {
        return samples.to_vec();
    }
    let resampled_len = ((samples.len() as f32 / ratio).round() as usize).max(1);
    let resampled: Vec<f32> = (0..resampled_len)
        .map(|i| {
            let src_pos = i as f32 * ratio;
            let idx = src_pos.floor() as usize;
            let frac = src_pos - idx as f32;
            let a = samples.get(idx).copied().unwrap_or(0.0);
            let b = samples.get(idx + 1).copied().unwrap_or(a);
            a + (b - a) * frac
        })
        .collect();
    let mut stretched = time_stretch_ola(&resampled, ratio);
    // Duração cravada na original (OLA pode variar ±janela).
    stretched.resize(samples.len(), 0.0);
    stretched
}

/// Apply per-character DSP chain (pitch sem mudar duração, overdrive, echo, gain).
/// Normaliza o nível de uma fala para pico 0,82 antes do DSP:
/// cada TTS entrega um volume (Kokoro sai ~7 dB abaixo do Piper) e
/// a voz do episódio tem que ficar no mesmo patamar sempre.
/// Silêncio/quase-silêncio fica como está (não amplifica ruído).
pub fn normalize_voice_level(samples: &[f32]) -> Vec<f32> {
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if !peak.is_finite() || peak < 0.05 {
        return samples.to_vec();
    }
    let gain = (0.82 / peak).clamp(0.25, 6.0);
    samples
        .iter()
        .map(|s| (s * gain).clamp(-1.0, 1.0))
        .collect()
}

pub fn apply_dsp(samples: &[f32], sample_rate: u32, dsp: &VoiceDsp) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<f32> = pitch_shift_preserve_duration(samples, dsp.pitch_ratio)
        .into_iter()
        .map(|mut s| {
            if dsp.drive > 0.01 {
                s = (s * (1.0 + dsp.drive * 4.0)).tanh();
            }
            s * dsp.gain
        })
        .collect();

    if dsp.echo_delay_ms > 5.0 && dsp.echo_mix > 0.01 {
        let delay = ((dsp.echo_delay_ms / 1000.0) * sample_rate as f32) as usize;
        for i in delay..out.len() {
            let e = out[i - delay] * dsp.echo_mix;
            out[i] = (out[i] + e).clamp(-0.98, 0.98);
        }
    }
    out
}

/// Procedural SFX synthesis (100% offline, zero external files).
pub fn synth_sfx(kind: SfxKind, sample_rate: u32, seed: u64) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    match kind {
        SfxKind::Footstep => {
            let len = (0.09 * sample_rate as f32) as usize;
            (0..len)
                .map(|i| {
                    let t = i as f32 / sample_rate as f32;
                    let env = (-t * 48.0).exp();
                    let thump = (t * 110.0 * std::f32::consts::TAU).sin() * 0.65;
                    let grit = (rng.next_f32() * 2.0 - 1.0) * 0.35;
                    (thump + grit) * env * 0.6
                })
                .collect()
        }
        SfxKind::Whoosh => {
            let len = (0.28 * sample_rate as f32) as usize;
            let mut prev = 0.0;
            (0..len)
                .map(|i| {
                    let u = i as f32 / len as f32;
                    let env = (u * std::f32::consts::PI).sin();
                    let noise = rng.next_f32() * 2.0 - 1.0;
                    prev = prev * 0.72 + noise * 0.28;
                    prev * env * 0.85
                })
                .collect()
        }
        SfxKind::PunchImpact => {
            let len = (0.24 * sample_rate as f32) as usize;
            (0..len)
                .map(|i| {
                    let t = i as f32 / sample_rate as f32;
                    let env = (-t * 22.0).exp();
                    let freq = 180.0 * (-t * 14.0).exp() + 45.0;
                    let body = (t * freq * std::f32::consts::TAU).sin();
                    let crack = (rng.next_f32() * 2.0 - 1.0) * (-t * 55.0).exp();
                    (body * 0.8 + crack * 0.7).clamp(-1.0, 1.0) * env * 0.9
                })
                .collect()
        }
        SfxKind::PowerAura => {
            let len = (1.2 * sample_rate as f32) as usize;
            (0..len)
                .map(|i| {
                    let t = i as f32 / sample_rate as f32;
                    let hum = (t * 92.0 * std::f32::consts::TAU).sin() * 0.35
                        + (t * 184.0 * std::f32::consts::TAU).sin() * 0.18;
                    let shimmer = (rng.next_f32() * 2.0 - 1.0) * 0.22;
                    let fade = (t / 0.2).min(1.0) * ((1.2 - t) / 0.3).clamp(0.0, 1.0);
                    (hum + shimmer) * fade * 0.65
                })
                .collect()
        }
        SfxKind::Explosion => {
            let len = (0.85 * sample_rate as f32) as usize;
            (0..len)
                .map(|i| {
                    let t = i as f32 / sample_rate as f32;
                    let env = (-t * 4.5).exp();
                    let boom = (t * 52.0 * std::f32::consts::TAU).sin() * 0.7;
                    let roar = (rng.next_f32() * 2.0 - 1.0) * 0.6;
                    (boom + roar).tanh() * env * 0.85
                })
                .collect()
        }
    }
}

/// Procedural anime BGM + ambient rain/wind bed (100% pure Rust, zero external files).
pub fn synth_anime_bgm(duration_secs: f32, sample_rate: u32, seed: u64) -> Vec<f32> {
    synth_anime_bgm_with_rain(duration_secs, sample_rate, seed, true)
}

/// BGM procedural com chuva ambiente ligável/desligável.
pub fn synth_anime_bgm_with_rain(
    duration_secs: f32,
    sample_rate: u32,
    seed: u64,
    rain_enabled: bool,
) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    let len = (duration_secs * sample_rate as f32).ceil() as usize;
    let chord_roots = [110.0_f32, 87.31, 98.0, 82.41]; // Am - F - G - E (classic shonen tension)
    let mut rain_prev = 0.0_f32;
    (0..len)
        .map(|i| {
            let t = i as f32 / sample_rate as f32;
            let bar = ((t / 2.0).floor() as usize) % chord_roots.len();
            let root = chord_roots[bar];
            let fifth = root * 1.498;
            let pad = ((t * root * std::f32::consts::TAU).sin() * 0.14
                + (t * fifth * std::f32::consts::TAU).sin() * 0.09)
                * 0.55;
            // Subtle rhythmic battle pulse (120 BPM)
            let beat = (t * 2.0).fract();
            let kick_env = (-beat * 14.0).exp();
            let pulse = (t * (root * 0.5) * std::f32::consts::TAU).sin() * kick_env * 0.14;
            // Soft filtered rain ambience
            let noise = rng.next_f32() * 2.0 - 1.0;
            rain_prev = rain_prev * 0.88 + noise * 0.12;
            let rain = if rain_enabled { rain_prev * 0.055 } else { 0.0 };
            // Gentle fade-in / fade-out
            let fade = (t / 0.5).min(1.0) * ((duration_secs - t) / 0.8).clamp(0.0, 1.0);
            (pad + pulse + rain) * fade
        })
        .collect()
}

/// Gênero de voz para seleção no TTS (derivado do preset de voz).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceGender {
    Masculina,
    Feminina,
}

impl VoiceGender {
    /// Deriva da categoria do preset ("M"/"masculina", "F"/"feminina")
    /// ou do nome da voz Edge (Antonio = masculina; Francisca/Thalita =
    /// feminina). Categoria "diversa"/"NB" não força gênero: cai para a
    /// voz Edge, e sem pista devolve None.
    pub fn from_hints(category: Option<&str>, edge_voice: Option<&str>) -> Option<Self> {
        if let Some(c) = category {
            let c = c.trim().to_lowercase();
            if c == "m" || c.starts_with("masc") {
                return Some(Self::Masculina);
            }
            if c == "f" || c.starts_with("fem") {
                return Some(Self::Feminina);
            }
        }
        let ev = edge_voice.unwrap_or("").to_lowercase();
        if ev.contains("antonio") {
            Some(Self::Masculina)
        } else if ev.contains("francisca") || ev.contains("thalita") {
            Some(Self::Feminina)
        } else {
            None
        }
    }
}

/// Perfil de TTS de um personagem: gênero, voz de referência e rate.
#[derive(Debug, Clone, Default)]
pub struct TtsVoiceProfile {
    pub gender: Option<VoiceGender>,
    /// Nome/ID da voz de referência (ex.: "pt-BR-AntonioNeural" ou "v000001").
    pub voice_name: Option<String>,
    /// Rate em % do preset (ex.: -21); convertido para a escala SAPI -6..=6.
    pub rate_pct: Option<f32>,
    pub pitch_hz: Option<f32>,
}

impl TtsVoiceProfile {
    /// Rate SAPI (-6..=6) derivado do rate_pct do preset; sem preset, 0.
    pub fn sapi_rate(&self) -> i32 {
        match self.rate_pct {
            Some(pct) => (pct / 10.0).round().clamp(-6.0, 6.0) as i32,
            None => 0,
        }
    }
}

/// Offline Windows SAPI TTS (zero internet, zero AI) to WAV.
pub fn synthesize_windows_tts(text: &str, out_wav: &Path, rate: i32) -> Result<()> {
    let profile = TtsVoiceProfile {
        rate_pct: Some(rate as f32 * 10.0),
        ..Default::default()
    };
    synthesize_windows_tts_with_voice(text, out_wav, &profile)
}

/// TTS SAPI com seleção de voz por personagem: prefere voz pt-* do gênero
/// do preset, depois qualquer pt-*, depois a voz padrão do sistema.
/// Rate vem do preset. Só funciona no Windows (PowerShell + System.Speech).
pub fn synthesize_windows_tts_with_voice(
    text: &str,
    out_wav: &Path,
    profile: &TtsVoiceProfile,
) -> Result<()> {
    let escaped_text = text.replace('\'', "''");
    let escaped_path = out_wav.to_string_lossy().replace('\'', "''");
    let gender_filter = match profile.gender {
        Some(VoiceGender::Masculina) => {
            "$ptGender = $pt | Where-Object { $_.VoiceInfo.Gender -eq 'Male' } | Select-Object -First 1; \
             if ($ptGender) { $s.SelectVoice($ptGender.VoiceInfo.Name) } elseif ($pt) { $s.SelectVoice($pt.VoiceInfo.Name) };"
        }
        Some(VoiceGender::Feminina) => {
            "$ptGender = $pt | Where-Object { $_.VoiceInfo.Gender -eq 'Female' } | Select-Object -First 1; \
             if ($ptGender) { $s.SelectVoice($ptGender.VoiceInfo.Name) } elseif ($pt) { $s.SelectVoice($pt.VoiceInfo.Name) };"
        }
        None => {
            "$ptFirst = $pt | Select-Object -First 1; \
             if ($ptFirst) { $s.SelectVoice($ptFirst.VoiceInfo.Name) };"
        }
    };
    let script = format!(
        "Add-Type -AssemblyName System.Speech; \
         $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $voices = $s.GetInstalledVoices() | Where-Object {{ $_.Enabled }}; \
         $pt = $voices | Where-Object {{ $_.VoiceInfo.Culture.Name -like 'pt-*' }}; \
         {gender_filter} \
         $s.Volume = 100; \
         $s.Rate = {}; \
         $s.SetOutputToWaveFile('{}'); \
         $s.Speak('{}'); \
         $s.Dispose()",
        profile.sapi_rate(),
        escaped_path,
        escaped_text
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status()
        .context(
            "Falha ao executar o TTS do Windows (SAPI via PowerShell). \
             Fora do Windows, configure tts_command no roteiro ou ANIME_TTS_COMMAND.",
        )?;
    if !status.success() {
        anyhow::bail!("Windows SAPI TTS exited with status {}", status);
    }
    Ok(())
}

/// Divide um template de comando em argumentos respeitando aspas simples,
/// duplas e escape com barra invertida (parse simples, sem shell).
pub fn parse_command_template(template: &str) -> Result<Vec<String>> {
    let mut args: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut has_token = false;
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if !in_single => {
                if let Some(next) = chars.next() {
                    current.push(next);
                    has_token = true;
                }
            }
            '\'' if !in_double => {
                in_single = !in_single;
                has_token = true;
            }
            '"' if !in_single => {
                in_double = !in_double;
                has_token = true;
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if in_single || in_double {
        anyhow::bail!("Template de comando TTS com aspas não fechadas: {template}");
    }
    if has_token {
        args.push(current);
    }
    if args.is_empty() {
        anyhow::bail!("Template de comando TTS vazio");
    }
    Ok(args)
}

/// Expande os placeholders {text} {out} {voice} {rate} {pitch} de um
/// template de comando TTS e devolve o argv pronto (sem shell).
pub fn expand_tts_command(
    template: &str,
    text: &str,
    out_wav: &Path,
    profile: &TtsVoiceProfile,
) -> Result<Vec<String>> {
    let voice = profile.voice_name.clone().unwrap_or_default();
    let rate = profile
        .rate_pct
        .map(|r| format!("{r:.0}"))
        .unwrap_or_else(|| "0".to_string());
    let pitch = profile
        .pitch_hz
        .map(|p| format!("{p:.0}"))
        .unwrap_or_else(|| "0".to_string());
    let out = out_wav.to_string_lossy().to_string();
    Ok(parse_command_template(template)?
        .into_iter()
        .map(|arg| {
            arg.replace("{text}", text)
                .replace("{out}", &out)
                .replace("{voice}", &voice)
                .replace("{rate}", &rate)
                .replace("{pitch}", &pitch)
        })
        .collect())
}

/// Executa um comando TTS externo do usuário (piper, espeak-ng, edge-tts…)
/// a partir do template, sem shell. O comando deve gerar o WAV em {out}.
pub fn run_tts_command(
    template: &str,
    text: &str,
    out_wav: &Path,
    profile: &TtsVoiceProfile,
) -> Result<()> {
    let argv = expand_tts_command(template, text, out_wav, profile)?;
    let (program, args) = argv.split_first().expect("argv não vazio");
    let status = Command::new(program).args(args).status().with_context(|| {
        format!(
            "Falha ao executar o comando TTS '{program}'. \
                 Verifique se ele está instalado e no PATH."
        )
    })?;
    if !status.success() {
        anyhow::bail!("Comando TTS '{program}' saiu com status {status}");
    }
    if !out_wav.exists() {
        anyhow::bail!(
            "Comando TTS '{program}' terminou sem gerar o arquivo '{}'. \
             Confira se o template usa {{out}} como destino do WAV.",
            out_wav.display()
        );
    }
    Ok(())
}

/// Lip-sync automático com os 8 visemas de verdade (item 11).
/// Por janela (1/fps): RMS, taxa de cruzamento de zero e frequência
/// dominante estimada pela razão energia-da-derivada/energia
/// (proxy de centroide espectral). Classificação:
/// silêncio→Closed, fricativa ruidosa→FV, vogal aguda→I, média→E,
/// aberta e forte→A, redonda→O, fechada e grave→U. Pós-processo:
/// mediana de 3 contra cintilação e mergulho curto de energia entre
/// vogais→MBP (fechamento bilabial do "m/b/p").
pub fn analyze_lipsync(samples: &[f32], sample_rate: u32, fps: u32) -> Vec<Viseme> {
    if samples.is_empty() || fps == 0 {
        return Vec::new();
    }
    let window = (sample_rate / fps).max(1) as usize;
    let mut raw: Vec<Viseme> = Vec::new();
    let mut rms_track: Vec<f32> = Vec::new();
    for chunk in samples.chunks(window) {
        let n = chunk.len().max(1) as f32;
        let energy: f32 = chunk.iter().map(|s| s * s).sum::<f32>() / n;
        let rms = energy.sqrt();
        rms_track.push(rms);
        let zcr = chunk
            .windows(2)
            .filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0))
            .count() as f32
            / n;
        // Frequência dominante: sqrt(E[dx²]/E[x²]) / 2π * sr.
        let diff_energy: f32 = chunk
            .windows(2)
            .map(|w| (w[1] - w[0]) * (w[1] - w[0]))
            .sum::<f32>()
            / n;
        let dominant = if energy > 1e-9 {
            (diff_energy / energy).sqrt() / std::f32::consts::TAU * sample_rate as f32
        } else {
            0.0
        };
        let v = if rms < 0.022 {
            Viseme::Closed
        } else if zcr > 0.20 {
            Viseme::FV
        } else if dominant > 1500.0 {
            Viseme::I
        } else if dominant > 850.0 {
            Viseme::E
        } else if rms > 0.15 && dominant < 480.0 {
            Viseme::A
        } else if dominant > 430.0 || rms > 0.10 {
            Viseme::O
        } else {
            Viseme::U
        };
        raw.push(v);
    }
    // Mediana de 3 (maioria) contra cintilação quadro a quadro.
    let mut smoothed = raw.clone();
    for i in 1..raw.len().saturating_sub(1) {
        let (a, b, c) = (raw[i - 1], raw[i], raw[i + 1]);
        // Não apaga o vale fechado entre vogais: ele vira MBP abaixo.
        if a == c && a != b && b != Viseme::Closed {
            smoothed[i] = a;
        }
    }
    // MBP: vale curto (1–2 quadros fechados/graves) cercado de vogal
    // aberta dos dois lados é fechamento bilabial, não pausa.
    let is_vowel = |v: Viseme| matches!(v, Viseme::A | Viseme::E | Viseme::I | Viseme::O);
    let mut out = smoothed.clone();
    let mut i = 0;
    while i < smoothed.len() {
        if smoothed[i] == Viseme::Closed {
            let start = i;
            while i < smoothed.len() && smoothed[i] == Viseme::Closed {
                i += 1;
            }
            let len = i - start;
            let before = start.checked_sub(1).map(|j| smoothed[j]);
            let after = smoothed.get(i).copied();
            if len <= 2
                && before.map(is_vowel).unwrap_or(false)
                && after.map(is_vowel).unwrap_or(false)
            {
                for slot in out.iter_mut().take(i).skip(start) {
                    *slot = Viseme::MBP;
                }
            }
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalizacao_de_voz_iguala_o_nivel() {
        // Fala baixa (Kokoro) sobe para o pico alvo.
        let baixa = vec![0.1f32, -0.2, 0.15];
        let out = normalize_voice_level(&baixa);
        assert!((out[1].abs() - 0.82).abs() < 1e-6, "{out:?}");
        // Fala estourada desce; silêncio não vira ruído amplificado.
        assert!(normalize_voice_level(&[2.0])[0] <= 0.83);
        assert_eq!(normalize_voice_level(&[0.001, -0.002]), vec![0.001, -0.002]);
    }

    #[test]
    fn test_sfx_and_lipsync() {
        let sfx = synth_sfx(SfxKind::PunchImpact, SAMPLE_RATE, 42);
        assert!(!sfx.is_empty());
        let visemes = analyze_lipsync(&sfx, SAMPLE_RATE, 24);
        assert!(!visemes.is_empty());
    }

    #[test]
    fn test_dsp_pitch_shift() {
        let tone: Vec<f32> = (0..4410)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin() * 0.5)
            .collect();
        let dsp = VoiceDsp {
            pitch_ratio: 1.25,
            drive: 0.2,
            echo_delay_ms: 40.0,
            echo_mix: 0.2,
            gain: 1.0,
        };
        let out = apply_dsp(&tone, SAMPLE_RATE, &dsp);
        // Item 11: pitch sobe SEM mudar a duração (antes encurtava).
        assert_eq!(out.len(), tone.len());
    }

    fn tone(freq: f32, amp: f32, secs: f32) -> Vec<f32> {
        (0..(secs * SAMPLE_RATE as f32) as usize)
            .map(|i| (i as f32 * freq * std::f32::consts::TAU / SAMPLE_RATE as f32).sin() * amp)
            .collect()
    }

    fn zero_crossing_freq(samples: &[f32]) -> f32 {
        let crossings = samples
            .windows(2)
            .filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0))
            .count();
        crossings as f32 / 2.0 / (samples.len() as f32 / SAMPLE_RATE as f32)
    }

    #[test]
    fn test_pitch_preserves_duration_and_shifts_freq() {
        let base = tone(220.0, 0.5, 0.5);
        for (ratio, expect) in [(1.5_f32, 330.0_f32), (0.75, 165.0)] {
            let out = pitch_shift_preserve_duration(&base, ratio);
            assert_eq!(out.len(), base.len(), "duração preservada ratio {ratio}");
            let f = zero_crossing_freq(&out);
            assert!(
                (f - expect).abs() < expect * 0.12,
                "ratio {ratio}: freq {f:.0} Hz, esperado ~{expect:.0}"
            );
        }
        // Ratio 1 é identidade; time-stretch muda duração sem pitch.
        assert_eq!(pitch_shift_preserve_duration(&base, 1.0), base);
        let stretched = time_stretch_ola(&base, 2.0);
        assert!((stretched.len() as i64 - 2 * base.len() as i64).abs() < 2048);
        let f = zero_crossing_freq(&stretched);
        assert!((f - 220.0).abs() < 30.0, "stretch manteve pitch: {f:.0}");
    }

    #[test]
    fn test_stereo_pan_and_master() {
        // Potência igual: L²+R² constante em qualquer pan.
        for pan in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            let (l, r) = pan_gains(pan);
            assert!((l * l + r * r - 1.0).abs() < 0.001, "pan {pan}");
        }
        assert_eq!(pan_from_x(0.0, 1280.0, 0.65), -0.65);
        assert_eq!(pan_from_x(1280.0, 1280.0, 0.65), 0.65);
        assert_eq!(pan_from_x(640.0, 1280.0, 0.65), 0.0);
        // Voz à esquerda soa mais no canal esquerdo, e vice-versa.
        let clip = tone(440.0, 0.4, 0.2);
        let mut track = AudioTrack::new(0.3, SAMPLE_RATE);
        track.mix_at_pan(0.0, &clip, 1.0, -0.8);
        let el: f32 = track.left.iter().map(|s| s * s).sum();
        let er: f32 = track.right.iter().map(|s| s * s).sum();
        assert!(el > er * 4.0, "pan esquerda: L {el:.2} R {er:.2}");
        // Master atenua pico acima de 0,89 e não amplifica o resto.
        let mut loud = AudioTrack::new(0.2, SAMPLE_RATE);
        loud.mix_at(0.0, &tone(440.0, 0.97, 0.2), 1.0);
        let gain = loud.master();
        assert!(gain < 1.0 && loud.peak() <= 0.891, "peak {}", loud.peak());
        let mut quiet = AudioTrack::new(0.2, SAMPLE_RATE);
        quiet.mix_at(0.0, &tone(440.0, 0.2, 0.2), 1.0);
        assert_eq!(quiet.master(), 1.0);
    }

    #[test]
    fn test_ducking_envelope_dips_during_speech() {
        let len = SAMPLE_RATE as usize * 4;
        let env = ducking_envelope(len, SAMPLE_RATE, &[(1.0, 2.0)], 0.35);
        let at = |t: f32| env[(t * SAMPLE_RATE as f32) as usize];
        assert!(at(0.2) > 0.95, "antes da fala: {}", at(0.2));
        assert!(at(1.5) < 0.40, "durante a fala: {}", at(1.5));
        assert!(at(2.05) < 0.6, "release ainda baixo: {}", at(2.05));
        assert!(at(3.5) > 0.9, "depois recupera: {}", at(3.5));
        // Sem falas, envelope neutro.
        let flat = ducking_envelope(len, SAMPLE_RATE, &[], 0.35);
        assert!(flat.iter().all(|v| (*v - 1.0).abs() < 0.001));
    }

    #[test]
    fn test_lipsync_all_eight_visemes() {
        let mut rng = Rng::new(7);
        let noise: Vec<f32> = (0..SAMPLE_RATE as usize / 4)
            .map(|_| (rng.next_f32() * 2.0 - 1.0) * 0.3)
            .collect();
        let cases: Vec<(Vec<f32>, Viseme, &str)> = vec![
            (
                vec![0.0; SAMPLE_RATE as usize / 4],
                Viseme::Closed,
                "silêncio",
            ),
            (tone(300.0, 0.55, 0.25), Viseme::A, "a aberto forte"),
            (tone(1000.0, 0.30, 0.25), Viseme::E, "e médio-agudo"),
            (tone(2000.0, 0.30, 0.25), Viseme::I, "i agudo"),
            (tone(550.0, 0.30, 0.25), Viseme::O, "o redondo"),
            (tone(260.0, 0.14, 0.25), Viseme::U, "u grave fechado"),
            (noise, Viseme::FV, "fricativa"),
        ];
        for (samples, expect, name) in cases {
            let vis = analyze_lipsync(&samples, SAMPLE_RATE, 24);
            let hits = vis.iter().filter(|v| **v == expect).count();
            assert!(
                hits * 2 > vis.len(),
                "{name}: esperado maioria {expect:?}, veio {vis:?}"
            );
        }
        // MBP: vogal, vale curto de silêncio (1 quadro), vogal.
        let mut seq = tone(300.0, 0.55, 0.25);
        seq.extend(vec![0.0; SAMPLE_RATE as usize / 24]);
        seq.extend(tone(300.0, 0.55, 0.25));
        let vis = analyze_lipsync(&seq, SAMPLE_RATE, 24);
        assert!(vis.contains(&Viseme::MBP), "vale vira MBP: {vis:?}");
        // Pausa longa continua Closed, não MBP.
        let mut seq = tone(300.0, 0.55, 0.25);
        seq.extend(vec![0.0; SAMPLE_RATE as usize / 2]);
        seq.extend(tone(300.0, 0.55, 0.25));
        let vis = analyze_lipsync(&seq, SAMPLE_RATE, 24);
        assert!(!vis.contains(&Viseme::MBP), "pausa longa sem MBP: {vis:?}");
        assert!(vis.contains(&Viseme::Closed));
    }
    #[test]
    fn test_tts_command_template_expansion() {
        let profile = TtsVoiceProfile {
            gender: Some(VoiceGender::Feminina),
            voice_name: Some("pt-BR-FranciscaNeural".to_string()),
            rate_pct: Some(-15.0),
            pitch_hz: Some(20.0),
        };
        let argv = expand_tts_command(
            "piper --model {voice}.onnx --output_file {out} --rate {rate} '{text}'",
            "Vamos lutar agora!",
            Path::new("/tmp/fala.wav"),
            &profile,
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "piper",
                "--model",
                "pt-BR-FranciscaNeural.onnx",
                "--output_file",
                "/tmp/fala.wav",
                "--rate",
                "-15",
                "Vamos lutar agora!",
            ]
        );
        // Aspas duplas agrupam, escape funciona, aspas abertas erram.
        let argv = expand_tts_command(
            r#"espeak-ng -v {voice} -w {out} "{text}""#,
            "Oi, tudo bem?",
            Path::new("a b.wav"),
            &profile,
        )
        .unwrap();
        assert_eq!(argv[4], "a b.wav");
        assert_eq!(argv[5], "Oi, tudo bem?");
        assert!(expand_tts_command("piper '{text}", "x", Path::new("o.wav"), &profile).is_err());
        assert!(expand_tts_command("   ", "x", Path::new("o.wav"), &profile).is_err());
        // Gênero derivado de categoria/voz Edge e rate SAPI do preset.
        assert_eq!(
            VoiceGender::from_hints(Some("M"), None),
            Some(VoiceGender::Masculina)
        );
        assert_eq!(
            VoiceGender::from_hints(Some("feminina"), None),
            Some(VoiceGender::Feminina)
        );
        assert_eq!(
            VoiceGender::from_hints(Some("diversa"), Some("pt-BR-ThalitaMultilingualNeural")),
            Some(VoiceGender::Feminina)
        );
        assert_eq!(VoiceGender::from_hints(None, None), None);
        assert_eq!(profile.sapi_rate(), -2);
    }

    #[test]
    fn test_bgm_rain_toggle_changes_energy() {
        let energy = |samples: &[f32]| samples.iter().map(|s| s * s).sum::<f32>();
        let with_rain = synth_anime_bgm_with_rain(2.0, SAMPLE_RATE, 777, true);
        let without = synth_anime_bgm_with_rain(2.0, SAMPLE_RATE, 777, false);
        assert_eq!(with_rain.len(), without.len());
        assert!(energy(&with_rain) > energy(&without));
        assert!(with_rain != without);
    }

    #[test]
    fn test_resample_linear_preserves_duration() {
        // 0,5s a 22050 Hz -> 0,5s a 44100 Hz (dobra as amostras).
        let tone: Vec<f32> = (0..11025)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 22050.0).sin() * 0.5)
            .collect();
        let out = resample_linear(&tone, 22050, SAMPLE_RATE);
        assert_eq!(out.len(), 22050);
        let dur_in = tone.len() as f32 / 22050.0;
        let dur_out = out.len() as f32 / SAMPLE_RATE as f32;
        assert!((dur_in - dur_out).abs() < 0.001);
        // Mesma taxa: cópia idêntica. Downsample 48000 -> 44100 encurta a contagem.
        assert_eq!(resample_linear(&tone, 22050, 22050), tone);
        let down = resample_linear(&vec![0.25_f32; 48000], 48000, SAMPLE_RATE);
        assert_eq!(down.len(), 44100);
        assert!(down.iter().all(|v| (*v - 0.25).abs() < 0.001));
    }
}
