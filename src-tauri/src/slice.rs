//! Screen 2: cuts the rendered WAV into one sample per plan slot and builds the `.elmulti`.
//!
//! Per slot, in the window [start - 0.05 s, start + note_len + release + 0.3 s]:
//!   * attack  = first sample above -60 dBFS, keeping 5 ms before it
//!   * end     = last sample above -84 dBFS, plus 50 ms
//!   * 30 ms linear fade-out
//! Output: `<Name>/<Name>_<NoteName>_v<vel:03>.wav` (24-bit, source channels and rate)
//! and `<Name>/<Name>.elmulti`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::elmulti::{self, ElMulti, KeyZone, SampleSlot, VelocityLayer};
use crate::plan::{Plan, Slot};
use crate::wav::{self, WavFile};

pub const WINDOW_PRE: f64 = 0.05;
pub const WINDOW_POST: f64 = 0.3;
pub const ATTACK_DB: f32 = -60.0;
pub const ATTACK_KEEP: f64 = 0.005;
pub const TAIL_DB: f32 = -84.0;
pub const TAIL_KEEP: f64 = 0.05;
pub const FADE_OUT: f64 = 0.03;
pub const CLIP_LEVEL: f32 = 0.999;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlotStatus {
    Pending,
    Ok,
    Silence,
    Clipped,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotResult {
    pub index: usize,
    pub pitch: u8,
    pub velocity: u8,
    pub status: SlotStatus,
    pub file: Option<String>,
    pub frames: u64,
    pub peak_db: f32,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SliceSummary {
    pub out_dir: PathBuf,
    pub elmulti_path: PathBuf,
    pub ok: usize,
    pub silence: usize,
    pub clipped: usize,
    pub errors: usize,
    /// Smallest and largest gain the Normalize option applied (dB), when it was on.
    #[serde(default)]
    pub normalize_gain_db: Option<(f64, f64)>,
    /// Why the Normalize option failed (the samples are then as sliced).
    #[serde(default)]
    pub normalize_error: Option<String>,
}

/// A name made safe for a file or folder on the card, spaces kept as Elektron's own library does
/// ("Minister of Wave"): characters exFAT and Windows refuse (`/ \ : * ? " < > |`, control characters) are
/// dropped, runs of whitespace become one space, and leading / trailing spaces and trailing dots are removed.
pub fn sanitize_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let joined = kept.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let cleaned = joined.trim_end_matches(['.', ' ']);
    if cleaned.is_empty() {
        "Instrument".to_string()
    } else {
        cleaned.to_string()
    }
}

pub fn sample_file_name(name: &str, slot: &Slot) -> String {
    format!("{}_{}_v{:03}.wav", name, slot.note_name, slot.velocity)
}

fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

fn lin_to_db(lin: f32) -> f32 {
    if lin <= 0.0 { -200.0 } else { 20.0 * lin.log10() }
}

/// Pure slicing of one window of interleaved audio. Returns the trimmed, faded
/// sample or `None` when nothing rises above the attack threshold.
pub struct Trimmed {
    pub samples: Vec<f32>,
    pub peak: f32,
}

pub fn trim_window(window: &[f32], channels: usize, sample_rate: u32) -> Option<Trimmed> {
    let frames = window.len() / channels;
    let frame_peak = |f: usize| -> f32 {
        window[f * channels..(f + 1) * channels]
            .iter()
            .fold(0.0f32, |m, &s| m.max(s.abs()))
    };
    let attack_lin = db_to_lin(ATTACK_DB);
    let tail_lin = db_to_lin(TAIL_DB);
    let sr = sample_rate as f64;

    let first = (0..frames).find(|&f| frame_peak(f) > attack_lin)?;
    let last = (0..frames).rev().find(|&f| frame_peak(f) > tail_lin).unwrap_or(first);

    let start = first.saturating_sub((ATTACK_KEEP * sr).round() as usize);
    let end = (last + 1 + (TAIL_KEEP * sr).round() as usize).min(frames);

    let mut samples = window[start * channels..end * channels].to_vec();
    let out_frames = end - start;
    let fade = ((FADE_OUT * sr).round() as usize).min(out_frames);
    for i in 0..fade {
        let gain = i as f32 / fade as f32; // 0 at the very end
        let f = out_frames - 1 - i;
        for c in 0..channels {
            samples[f * channels + c] *= gain;
        }
    }
    let peak = samples.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    Some(Trimmed { samples, peak })
}

/// Slices one slot from the open WAV and writes it. Does not touch the `.elmulti`.
/// `next_start` (seconds) bounds the window so a short guard never leaks the next note in.
pub fn slice_slot(
    wav: &mut WavFile,
    slot: &Slot,
    next_start: Option<f64>,
    name: &str,
    out_dir: &Path,
) -> SlotResult {
    let sr = wav.spec.sample_rate as f64;
    let channels = wav.spec.channels as usize;
    let win_start = ((slot.start - WINDOW_PRE).max(0.0) * sr).round() as u64;
    let mut end_secs = slot.start + slot.note_len + slot.release + WINDOW_POST;
    if let Some(next) = next_start {
        end_secs = end_secs.min(next - WINDOW_PRE);
    }
    let win_end = (end_secs * sr).round() as u64;
    let base = SlotResult {
        index: slot.index,
        pitch: slot.pitch,
        velocity: slot.velocity,
        status: SlotStatus::Pending,
        file: None,
        frames: 0,
        peak_db: -200.0,
        message: None,
    };
    let window = match wav.read_frames(win_start, win_end.saturating_sub(win_start)) {
        Ok(w) => w,
        Err(e) => return SlotResult { status: SlotStatus::Error, message: Some(e), ..base },
    };
    let Some(trimmed) = trim_window(&window, channels, wav.spec.sample_rate) else {
        return SlotResult {
            status: SlotStatus::Silence,
            message: Some("no signal above -60 dBFS".into()),
            ..base
        };
    };
    let file_name = sample_file_name(name, slot);
    let path = out_dir.join(&file_name);
    if let Err(e) = wav::write_24bit(&path, wav.spec.sample_rate, wav.spec.channels, &trimmed.samples) {
        return SlotResult { status: SlotStatus::Error, message: Some(e), ..base };
    }
    let clipped = trimmed.peak >= CLIP_LEVEL;
    SlotResult {
        status: if clipped { SlotStatus::Clipped } else { SlotStatus::Ok },
        file: Some(file_name),
        frames: (trimmed.samples.len() / channels) as u64,
        peak_db: lin_to_db(trimmed.peak),
        message: clipped.then(|| "peak at 0 dBFS, likely clipped".to_string()),
        ..base
    }
}

/// Builds the mapping from the plan and the per-slot results. Slots without a
/// written file (silence, error) are left out of their layer; a key zone with
/// no sample at all is dropped.
pub fn build_elmulti(plan: &Plan, name: &str, results: &[SlotResult]) -> ElMulti {
    let thresholds = elmulti::velocity_thresholds(&plan.velocities);
    let mut multi = ElMulti::new(name);
    for &pitch in &plan.pitches {
        let mut zone = KeyZone { pitch, key_center: pitch as f64, velocity_layers: Vec::new() };
        for (li, &vel) in plan.velocities.iter().enumerate() {
            let file = results
                .iter()
                .find(|r| r.pitch == pitch && r.velocity == vel)
                .and_then(|r| r.file.clone());
            let Some(file) = file else { continue };
            zone.velocity_layers.push(VelocityLayer {
                velocity: thresholds[li],
                strategy: "Forward".into(),
                sample_slots: vec![SampleSlot::new(file)],
            });
        }
        if !zone.velocity_layers.is_empty() {
            // The lowest surviving layer must start at 0.0 so every velocity maps somewhere.
            zone.velocity_layers[0].velocity = 0.0;
            multi.key_zones.push(zone);
        }
    }
    multi
}

/// Runs the whole job synchronously, reporting each slot through `on_slot`.
pub fn run<F: FnMut(&SlotResult)>(
    plan: &Plan,
    wav_path: &Path,
    parent_dir: &Path,
    instrument_name: &str,
    mut on_slot: F,
) -> Result<SliceSummary, String> {
    let name = sanitize_name(instrument_name);
    let mut wav = WavFile::open(wav_path)?;
    wav.require_48k()?;
    let out_dir = parent_dir.join(&name);
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;

    let mut results = Vec::with_capacity(plan.slots.len());
    for (i, slot) in plan.slots.iter().enumerate() {
        let next_start = plan.slots.get(i + 1).map(|s| s.start);
        let r = slice_slot(&mut wav, slot, next_start, &name, &out_dir);
        on_slot(&r);
        results.push(r);
    }

    let multi = build_elmulti(plan, &name, &results);
    let elmulti_path = out_dir.join(format!("{name}.elmulti"));
    elmulti::write(&multi, &elmulti_path)?;

    let count = |s: SlotStatus| results.iter().filter(|r| r.status == s).count();
    Ok(SliceSummary {
        out_dir,
        elmulti_path,
        ok: count(SlotStatus::Ok),
        silence: count(SlotStatus::Silence),
        clipped: count(SlotStatus::Clipped),
        errors: count(SlotStatus::Error),
        normalize_gain_db: None,
        normalize_error: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{build_plan, PlanParams};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_are_sanitized_and_files_follow_the_convention() {
        assert_eq!(sanitize_name("Keys IntGrand Close"), "Keys IntGrand Close");
        assert_eq!(sanitize_name("  a \t b "), "a b");
        assert_eq!(sanitize_name("Pad (warm) & co's"), "Pad (warm) & co's");
        assert_eq!(sanitize_name("a/b: c?*"), "ab c");
        assert_eq!(sanitize_name("Strings..."), "Strings");
        assert_eq!(sanitize_name("Keys_Old"), "Keys_Old", "names saved by older versions keep their prefix");
        assert_eq!(sanitize_name("***"), "Instrument");
        let slot = Slot {
            index: 0,
            pitch: 60,
            note_name: "C4".into(),
            velocity: 87,
            start: 1.0,
            note_len: 10.0,
            release: 1.5,
        };
        assert_eq!(sample_file_name("Keys IntGrand Close", &slot), "Keys IntGrand Close_C4_v087.wav");
    }

    #[test]
    fn trim_window_finds_attack_and_tail() {
        let sr = 48_000u32;
        let frames = sr as usize; // 1 s mono
        let mut w = vec![0.0f32; frames];
        // Tone from 0.2 s to 0.5 s at -6 dBFS, then a -70 dBFS tail until 0.6 s.
        for f in (sr as usize / 5)..(sr as usize / 2) {
            w[f] = 0.5 * ((f as f32) * 0.05).sin();
        }
        for f in (sr as usize / 2)..(sr as usize * 6 / 10) {
            w[f] = 0.0003;
        }
        let t = trim_window(&w, 1, sr).unwrap();
        let expected_start = sr as usize / 5 - 240; // 5 ms before the attack
        let expected_end = sr as usize * 6 / 10 + 2400; // tail + 50 ms
        assert_eq!(t.samples.len(), expected_end - expected_start);
        assert!((t.peak - 0.5).abs() < 0.01);
        assert_eq!(*t.samples.last().unwrap(), 0.0, "fade-out reaches zero");
        assert!(trim_window(&vec![0.0005f32; 4800], 1, sr).is_none(), "below -60 dBFS is silence");
    }

    #[test]
    fn end_to_end_slice_writes_wavs_and_elmulti() {
        let params = PlanParams {
            low_note: 60,
            high_note: 62,
            step: 2,
            layers: 2,
            note_len: 0.2,
            release: 0.05,
            guard: 0.05,
            pre_roll: 0.1,
            ..Default::default()
        };
        let plan = build_plan(&params).unwrap();
        assert_eq!(plan.sample_count, 4);
        let dir = tmp("slice");
        let sr = 48_000u32;
        let total = (plan.total_secs * sr as f64) as usize;
        let mut audio = vec![0.0f32; total * 2];
        for (i, slot) in plan.slots.iter().enumerate() {
            if i == 2 {
                continue; // leave the third slot silent
            }
            let amp = if i == 3 { 1.0 } else { 0.4 };
            let s0 = (slot.start * sr as f64) as usize;
            let s1 = ((slot.start + slot.note_len) * sr as f64) as usize;
            for f in s0..s1 {
                let v = amp * ((f as f32) * 0.1).sin();
                audio[f * 2] = v;
                audio[f * 2 + 1] = v;
            }
        }
        let wav_path = dir.join("render.wav");
        wav::write_24bit(&wav_path, sr, 2, &audio).unwrap();

        let mut seen = Vec::new();
        let summary = run(&plan, &wav_path, &dir, "Test Piano", |r| seen.push(r.status)).unwrap();
        assert_eq!(seen.len(), 4);
        assert_eq!(summary.ok, 2);
        assert_eq!(summary.silence, 1);
        assert_eq!(summary.clipped, 1);
        assert_eq!(summary.errors, 0);
        assert!(dir.join("Test Piano/Test Piano_C4_v008.wav").exists());
        assert!(dir.join("Test Piano/Test Piano_D4_v127.wav").exists());
        assert!(!dir.join("Test Piano/Test Piano_D4_v008.wav").exists());

        let multi = elmulti::read(&summary.elmulti_path).unwrap();
        assert_eq!(multi.name, "Test Piano");
        assert_eq!(multi.key_zones.len(), 2);
        assert_eq!(multi.key_zones[0].velocity_layers.len(), 2);
        assert_eq!(multi.key_zones[0].velocity_layers[0].velocity, 0.0);
        assert_eq!(multi.key_zones[0].velocity_layers[1].velocity, 0.5314961);
        assert_eq!(multi.key_zones[1].velocity_layers.len(), 1);
        assert_eq!(multi.key_zones[1].velocity_layers[0].velocity, 0.0);
        assert_eq!(
            multi.key_zones[1].velocity_layers[0].sample_slots[0].sample,
            "Test Piano_D4_v127.wav"
        );
        let text = std::fs::read_to_string(&summary.elmulti_path).unwrap();
        assert!(text.starts_with(elmulti::HEADER_COMMENT));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_non_48k_files() {
        let dir = tmp("44k");
        let p = dir.join("a.wav");
        wav::write_24bit(&p, 44_100, 1, &[0.0; 100]).unwrap();
        let plan = build_plan(&PlanParams::default()).unwrap();
        let err = run(&plan, &p, &dir, "x", |_| {}).unwrap_err();
        assert!(err.contains("44100 Hz"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
