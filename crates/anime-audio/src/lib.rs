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

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum SfxKind {
    Footstep,
    Whoosh,
    PunchImpact,
    PowerAura,
    Explosion,
}

pub struct AudioTrack {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl AudioTrack {
    pub fn new(duration_secs: f32, sample_rate: u32) -> Self {
        let len = (duration_secs * sample_rate as f32).ceil() as usize;
        Self {
            samples: vec![0.0; len],
            sample_rate,
        }
    }

    pub fn mix_at(&mut self, start_sec: f32, clip: &[f32], gain: f32) {
        let start = (start_sec * self.sample_rate as f32).max(0.0) as usize;
        for (i, &s) in clip.iter().enumerate() {
            let idx = start + i;
            if idx < self.samples.len() {
                self.samples[idx] = (self.samples[idx] + s * gain).clamp(-0.98, 0.98);
            }
        }
    }

    pub fn save_wav(&self, path: &Path) -> Result<()> {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: self.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec)
            .with_context(|| format!("Failed to create WAV {}", path.display()))?;
        for &s in &self.samples {
            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
            writer.write_sample(v)?;
        }
        writer.finalize()?;
        Ok(())
    }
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

/// Apply per-character DSP chain (pitch shift via resampling, overdrive, echo, gain).
pub fn apply_dsp(samples: &[f32], sample_rate: u32, dsp: &VoiceDsp) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let ratio = dsp.pitch_ratio.clamp(0.5, 2.0);
    let out_len = (samples.len() as f32 / ratio).max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);

    for i in 0..out_len {
        let src_pos = i as f32 * ratio;
        let idx = src_pos.floor() as usize;
        let frac = src_pos - idx as f32;
        let a = *samples.get(idx).unwrap_or(&0.0);
        let b = *samples.get(idx + 1).unwrap_or(&a);
        let mut s = a + (b - a) * frac;

        if dsp.drive > 0.01 {
            s = (s * (1.0 + dsp.drive * 4.0)).tanh();
        }
        out.push(s * dsp.gain);
    }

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
                    let fade = (t / 0.2).min(1.0) * ((1.2 - t) / 0.3).min(1.0).max(0.0);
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
            let rain = rain_prev * 0.055;
            // Gentle fade-in / fade-out
            let fade = (t / 0.5).min(1.0) * ((duration_secs - t) / 0.8).clamp(0.0, 1.0);
            (pad + pulse + rain) * fade
        })
        .collect()
}

/// Offline Windows SAPI TTS (zero internet, zero AI) to WAV.
pub fn synthesize_windows_tts(text: &str, out_wav: &Path, rate: i32) -> Result<()> {
    let escaped_text = text.replace('\'', "''");
    let escaped_path = out_wav.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Speech; \
         $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $voices = $s.GetInstalledVoices() | Where-Object {{ $_.Enabled }}; \
         $pt = $voices | Where-Object {{ $_.VoiceInfo.Culture.Name -like 'pt-*' }} | Select-Object -First 1; \
         if ($pt) {{ $s.SelectVoice($pt.VoiceInfo.Name) }}; \
         $s.Volume = 100; \
         $s.Rate = {}; \
         $s.SetOutputToWaveFile('{}'); \
         $s.Speak('{}'); \
         $s.Dispose()",
        rate.clamp(-6, 6),
        escaped_path,
        escaped_text
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .status()
        .context("Failed to execute Windows SAPI TTS")?;
    if !status.success() {
        anyhow::bail!("Windows SAPI TTS exited with status {}", status);
    }
    Ok(())
}

/// Automatic lip-sync: converts an audio buffer into Visemes at the given FPS.
pub fn analyze_lipsync(samples: &[f32], sample_rate: u32, fps: u32) -> Vec<Viseme> {
    if samples.is_empty() || fps == 0 {
        return Vec::new();
    }
    let window = (sample_rate / fps).max(1) as usize;
    let mut visemes = Vec::new();
    for chunk in samples.chunks(window) {
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
        let zcr = chunk
            .windows(2)
            .filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0))
            .count() as f32
            / chunk.len().max(1) as f32;

        let v = if rms < 0.025 {
            Viseme::Closed
        } else if rms > 0.16 && zcr < 0.12 {
            Viseme::A
        } else if zcr > 0.24 {
            Viseme::FV
        } else if zcr > 0.14 {
            Viseme::E
        } else if rms > 0.09 {
            Viseme::O
        } else {
            Viseme::U
        };
        visemes.push(v);
    }
    visemes
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(!out.is_empty());
        assert!(out.len() < tone.len());
    }
}
