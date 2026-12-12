//! Normalize: raises (or lowers) the samples of a multi-sample so its loudest peak reaches a
//! target, without changing how loud the notes are next to each other.
//!
//! Two modes:
//! - `per_layer`: one gain per velocity layer (layer n = the n-th layer of every key zone): the
//!   loudest peak of the layer, over all its notes, reaches the target. The notes of a layer keep
//!   their levels relative to each other; the soft layers come up to the loud ones.
//! - `whole`: one gain for the whole multi-sample, so every level difference is kept.
//!
//! A peak is measured on the whole file, not between the trims, so nothing outside them clips.
//! A file played by several layers takes the smallest of their gains (it never clips). A gain
//! under 0.1 dB is not applied: the file is copied (new multi-sample) or left alone (in place).
//!
//! Samples are rewritten with the same channels, rate, bit depth and sample format (TPDF dither
//! at 16 bits and under), their metadata chunks carried over as they are (lengths do not change,
//! so loops and trims stay valid). WAV only (hound).
//!
//! Output: a new multi-sample `<parent>/<Name>/<Name>.elmulti` with its samples (renamed to the
//! new prefix as Thin Out does), or the files replaced in place, each through `.tontools-part`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::elmulti::{self, ElMulti};
use crate::notes::note_name;
use crate::slice::sanitize_name;
use crate::wav;

/// Gains smaller than this (dB) are not applied.
pub const MIN_GAIN_DB: f64 = 0.1;
/// The target by default: a little under full scale, so peaks between samples do not clip.
pub const DEFAULT_TARGET_DB: f64 = -0.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalizeMode {
    PerLayer,
    Whole,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormalizeOptions {
    pub mode: NormalizeMode,
    /// Level the loudest peak reaches, dBFS (≤ 0).
    pub target_db: f64,
}

impl Default for NormalizeOptions {
    fn default() -> Self {
        Self { mode: NormalizeMode::PerLayer, target_db: DEFAULT_TARGET_DB }
    }
}

/// Where the result goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NormalizeOutput {
    /// A new multi-sample `<parent>/<name>/`, the source untouched.
    NewFolder { parent: PathBuf, name: String },
    /// The sample files replaced where they are (the `.elmulti` does not change).
    InPlace,
}

/// One file of the multi-sample and its peak.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SamplePeak {
    pub sample: String,
    /// Peak of the whole file, dBFS; `None` when it could not be read or is silent.
    pub peak_db: Option<f64>,
    /// Why it could not be read.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizeCell {
    /// Distinct files of the layer's sample slots.
    pub samples: Vec<String>,
    /// Loudest of their peaks, dBFS.
    pub peak_db: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizeZone {
    pub pitch: u8,
    pub note_name: String,
    pub layers: Vec<NormalizeCell>,
}

/// The multi-sample measured: every file's peak, laid out by key zone and layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NormalizeSource {
    pub path: PathBuf,
    pub dir: PathBuf,
    pub name: String,
    pub zones: Vec<NormalizeZone>,
    /// Most velocity layers in a key zone.
    pub layers: u32,
    pub samples: Vec<SamplePeak>,
    pub bytes: u64,
}

/// The gains a run would apply.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NormalizePlan {
    pub options: NormalizeOptions,
    /// Per layer index: its loudest peak and its gain (the same gain for every layer in `whole`).
    pub layer_peak_db: Vec<Option<f64>>,
    pub layer_gain_db: Vec<Option<f64>>,
    /// Per file: the gain applied (`None`: left as it is).
    pub file_gain_db: BTreeMap<String, Option<f64>>,
    /// Files rewritten (gain ≥ 0.1 dB).
    pub changed: u32,
    /// Files played by layers with different gains (they take the smallest).
    pub shared: Vec<String>,
    /// Files that cannot be read: a run is refused while there are any.
    pub unreadable: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NormalizeProgress {
    /// "Measuring" or "Writing".
    pub phase: String,
    pub done: u64,
    pub total: u64,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NormalizeSummary {
    pub elmulti_path: PathBuf,
    pub dir: PathBuf,
    pub changed: u32,
    pub sample_count: u32,
    /// Smallest and largest gain applied, dB.
    pub min_gain_db: Option<f64>,
    pub max_gain_db: Option<f64>,
}

fn db(linear: f64) -> Option<f64> {
    (linear > 0.0).then(|| 20.0 * linear.log10())
}

fn full_scale(bits: u16) -> f64 {
    (1u64 << (bits - 1)) as f64
}

/// Peak of a WAV file (0..1, 1 = full scale), over every channel and the whole file.
pub fn peak(path: &Path) -> Result<f64, String> {
    let mut reader = hound::WavReader::open(path).map_err(|e| format!("cannot read: {e}"))?;
    let spec = reader.spec();
    let mut peak = 0.0f64;
    match spec.sample_format {
        hound::SampleFormat::Float => {
            if spec.bits_per_sample != 32 {
                return Err(format!("{}-bit float is not supported", spec.bits_per_sample));
            }
            for s in reader.samples::<f32>() {
                peak = peak.max((s.map_err(|e| format!("cannot read: {e}"))? as f64).abs());
            }
        }
        hound::SampleFormat::Int => {
            let scale = full_scale(spec.bits_per_sample);
            for s in reader.samples::<i32>() {
                peak = peak.max((s.map_err(|e| format!("cannot read: {e}"))? as f64 / scale).abs());
            }
        }
    }
    Ok(peak)
}

/// Writes `src` multiplied by `gain` into `dst` (same format, metadata chunks carried over).
fn apply_gain(src: &Path, dst: &Path, gain: f64) -> Result<(), String> {
    let mut reader = hound::WavReader::open(src).map_err(|e| format!("cannot read {}: {e}", src.display()))?;
    let spec = reader.spec();
    let float = spec.sample_format == hound::SampleFormat::Float;
    if float && spec.bits_per_sample != 32 {
        return Err(format!("{}: {}-bit float is not supported", src.display(), spec.bits_per_sample));
    }
    let mut writer = hound::WavWriter::create(dst, spec).map_err(|e| format!("cannot write {}: {e}", dst.display()))?;
    let werr = |e: hound::Error| format!("cannot write {}: {e}", dst.display());
    let rerr = |e: hound::Error| format!("cannot read {}: {e}", src.display());
    if float {
        for s in reader.samples::<f32>() {
            writer.write_sample((s.map_err(rerr)? as f64 * gain) as f32).map_err(werr)?;
        }
    } else {
        let scale = full_scale(spec.bits_per_sample);
        let (lo, hi) = (-scale, scale - 1.0);
        let dither = spec.bits_per_sample <= 16;
        let mut noise: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut uniform = move || {
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            (noise >> 11) as f64 / (1u64 << 53) as f64
        };
        for s in reader.samples::<i32>() {
            let d = if dither { uniform() - uniform() } else { 0.0 };
            let v = (s.map_err(rerr)? as f64 * gain + d).round().clamp(lo, hi);
            writer.write_sample(v as i32).map_err(werr)?;
        }
    }
    writer.finalize().map_err(werr)?;
    wav::append_chunks(dst, &wav::metadata_chunks(src)?)
}

/// Reads the `.elmulti` and measures the peak of every file it plays.
pub fn inspect(path: &Path, mut on_progress: impl FnMut(&NormalizeProgress)) -> Result<(ElMulti, NormalizeSource), String> {
    let multi = elmulti::read(path)?;
    let dir = path.parent().ok_or("the .elmulti has no parent folder")?.to_path_buf();
    if multi.key_zones.is_empty() {
        return Err("the multi-sample has no key zone".into());
    }
    let files: BTreeSet<&str> = multi
        .key_zones
        .iter()
        .flat_map(|z| &z.velocity_layers)
        .flat_map(|l| &l.sample_slots)
        .map(|s| s.sample.as_str())
        .filter(|s| !s.is_empty())
        .collect();
    let total = files.len() as u64;
    let mut peaks: BTreeMap<String, SamplePeak> = BTreeMap::new();
    let mut bytes = 0;
    for (i, f) in files.iter().enumerate() {
        on_progress(&NormalizeProgress { phase: "Measuring".into(), done: i as u64, total, file: f.to_string() });
        let p = dir.join(f);
        bytes += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        let (peak_db, error) = if !p.is_file() {
            (None, Some("missing".to_string()))
        } else {
            match peak(&p) {
                Ok(v) => (db(v), None),
                Err(e) => (None, Some(e)),
            }
        };
        peaks.insert(f.to_string(), SamplePeak { sample: f.to_string(), peak_db, error });
    }
    on_progress(&NormalizeProgress { phase: "Measuring".into(), done: total, total, file: String::new() });
    let zones = multi
        .key_zones
        .iter()
        .map(|z| NormalizeZone {
            pitch: z.pitch,
            note_name: note_name(z.pitch),
            // Velocity order, softest first (a file may list them loudest first): layer n = the n-th softest.
            layers: z
                .layers_by_velocity()
                .into_iter()
                .map(|l| {
                    let samples: Vec<String> = l
                        .sample_slots
                        .iter()
                        .map(|s| s.sample.clone())
                        .filter(|s| !s.is_empty())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect();
                    let peak_db = samples.iter().filter_map(|s| peaks.get(s).and_then(|p| p.peak_db)).reduce(f64::max);
                    NormalizeCell { samples, peak_db }
                })
                .collect(),
        })
        .collect();
    let source = NormalizeSource {
        path: path.to_path_buf(),
        dir,
        name: multi.name.clone(),
        zones,
        layers: multi.key_zones.iter().map(|z| z.velocity_layers.len()).max().unwrap_or(0) as u32,
        samples: peaks.into_values().collect(),
        bytes,
    };
    Ok((multi, source))
}

/// The gains for `options`, from the peaks measured.
pub fn plan(source: &NormalizeSource, options: NormalizeOptions) -> NormalizePlan {
    let target = options.target_db.min(0.0);
    let n = source.layers as usize;
    let mut layer_peak_db: Vec<Option<f64>> = vec![None; n];
    for z in &source.zones {
        for (i, c) in z.layers.iter().enumerate() {
            if let Some(p) = c.peak_db {
                layer_peak_db[i] = Some(layer_peak_db[i].map_or(p, |q: f64| q.max(p)));
            }
        }
    }
    let layer_gain_db: Vec<Option<f64>> = match options.mode {
        NormalizeMode::PerLayer => layer_peak_db.iter().map(|p| p.map(|p| target - p)).collect(),
        NormalizeMode::Whole => {
            let loudest = layer_peak_db.iter().flatten().copied().reduce(f64::max);
            vec![loudest.map(|p| target - p); n]
        }
    };
    // Each file takes the smallest gain of the layers that play it.
    let mut by_file: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for z in &source.zones {
        for (i, c) in z.layers.iter().enumerate() {
            for s in &c.samples {
                let e = by_file.entry(s.clone()).or_default();
                if let Some(g) = layer_gain_db[i] {
                    e.push(g);
                }
            }
        }
    }
    let mut shared = Vec::new();
    let mut file_gain_db = BTreeMap::new();
    for (f, gains) in by_file {
        let g = gains.iter().copied().reduce(f64::min);
        if let (Some(lo), Some(hi)) = (g, gains.iter().copied().reduce(f64::max)) {
            if hi - lo >= MIN_GAIN_DB {
                shared.push(f.clone());
            }
        }
        file_gain_db.insert(f, g.filter(|g| g.abs() >= MIN_GAIN_DB));
    }
    let unreadable = source.samples.iter().filter(|s| s.error.is_some()).map(|s| s.sample.clone()).collect();
    let changed = file_gain_db.values().filter(|g| g.is_some()).count() as u32;
    NormalizePlan { options, layer_peak_db, layer_gain_db, file_gain_db, changed, shared, unreadable }
}

fn renamed(sample: &str, old_prefix: &str, new_prefix: &str) -> String {
    if old_prefix != new_prefix && !old_prefix.is_empty() {
        if let Some(rest) = sample.strip_prefix(&format!("{old_prefix}_")) {
            return format!("{new_prefix}_{rest}");
        }
    }
    sample.to_string()
}

/// Measures, plans and writes. Refused while a file cannot be read, or for a new folder that
/// exists or sits inside the source folder.
pub fn run(
    path: &Path,
    options: NormalizeOptions,
    output: &NormalizeOutput,
    mut on_progress: impl FnMut(&NormalizeProgress),
) -> Result<NormalizeSummary, String> {
    if let NormalizeOutput::NewFolder { parent, name } = output {
        let dest = parent.join(sanitize_name(name));
        if dest.exists() {
            return Err(format!("{} already exists", dest.display()));
        }
    }
    let (multi, source) = inspect(path, &mut on_progress)?;
    let plan = plan(&source, options);
    if let Some(f) = plan.unreadable.first() {
        let why = source.samples.iter().find(|s| &s.sample == f).and_then(|s| s.error.clone()).unwrap_or_default();
        return Err(format!("{f} cannot be read ({why}): nothing was written"));
    }
    let gains: Vec<f64> = plan.file_gain_db.values().flatten().copied().collect();
    let min_gain_db = gains.iter().copied().reduce(f64::min);
    let max_gain_db = gains.iter().copied().reduce(f64::max);
    let total = plan.file_gain_db.len() as u64;
    let progress = |done: usize, file: &str| NormalizeProgress { phase: "Writing".into(), done: done as u64, total, file: file.to_string() };

    match output {
        NormalizeOutput::InPlace => {
            let todo: Vec<(&String, f64)> = plan.file_gain_db.iter().filter_map(|(f, g)| g.map(|g| (f, g))).collect();
            for (i, (f, g)) in todo.iter().enumerate() {
                on_progress(&progress(i, f));
                let src = source.dir.join(f);
                let part = source.dir.join(format!("{f}.tontools-part"));
                if let Err(e) = apply_gain(&src, &part, 10f64.powf(g / 20.0)) {
                    let _ = std::fs::remove_file(&part);
                    return Err(e);
                }
                std::fs::rename(&part, &src).map_err(|e| format!("cannot replace {}: {e}", src.display()))?;
            }
            on_progress(&progress(total as usize, ""));
            Ok(NormalizeSummary {
                elmulti_path: path.to_path_buf(),
                dir: source.dir,
                changed: plan.changed,
                sample_count: total as u32,
                min_gain_db,
                max_gain_db,
            })
        }
        NormalizeOutput::NewFolder { parent, name } => {
            let name = sanitize_name(name);
            let dest = parent.join(&name);
            if dest.starts_with(&source.dir) {
                return Err("the destination cannot be inside the source multi-sample folder".into());
            }
            let old_prefix = sanitize_name(&multi.name);
            let mut out = multi.clone();
            out.name = name.clone();
            for z in &mut out.key_zones {
                for l in &mut z.velocity_layers {
                    for s in &mut l.sample_slots {
                        if !s.sample.is_empty() {
                            s.sample = renamed(&s.sample, &old_prefix, &name);
                        }
                    }
                }
            }
            std::fs::create_dir_all(&dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
            for (i, (f, g)) in plan.file_gain_db.iter().enumerate() {
                on_progress(&progress(i, f));
                let src = source.dir.join(f);
                let to = renamed(f, &old_prefix, &name);
                let part = dest.join(format!("{to}.tontools-part"));
                let written = match g {
                    Some(g) => apply_gain(&src, &part, 10f64.powf(g / 20.0)),
                    None => std::fs::copy(&src, &part).map(|_| ()).map_err(|e| format!("cannot copy {}: {e}", src.display())),
                };
                if let Err(e) = written {
                    let _ = std::fs::remove_file(&part);
                    return Err(e);
                }
                std::fs::rename(&part, dest.join(&to)).map_err(|e| format!("cannot rename {}: {e}", part.display()))?;
            }
            on_progress(&progress(total as usize, ""));
            let elmulti_path = dest.join(format!("{name}.elmulti"));
            elmulti::write(&out, &elmulti_path)?;
            Ok(NormalizeSummary { elmulti_path, dir: dest, changed: plan.changed, sample_count: total as u32, min_gain_db, max_gain_db })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elmulti::{KeyZone, SampleSlot, VelocityLayer};

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-norm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A stereo sine at `amp` (0..1), 24-bit or 16-bit int, or 32-bit float.
    fn sine(path: &Path, amp: f64, bits: u16, float: bool) {
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: bits,
            sample_format: if float { hound::SampleFormat::Float } else { hound::SampleFormat::Int },
        };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..4800 {
            let v = amp * (i as f64 * 2.0 * std::f64::consts::PI * 440.0 / 48_000.0).sin();
            for _ in 0..2 {
                if float {
                    w.write_sample(v as f32).unwrap();
                } else {
                    w.write_sample((v * (full_scale(bits) - 1.0)).round() as i32).unwrap();
                }
            }
        }
        w.finalize().unwrap();
    }

    /// Two key zones × two layers; `amps[zone][layer]`.
    fn multi(dir: &Path, amps: [[f64; 2]; 2]) -> PathBuf {
        let mut m = ElMulti::new("Src");
        for (zi, pitch) in [60u8, 72].into_iter().enumerate() {
            let mut layers = Vec::new();
            for (li, vel) in [0.0, 0.5].into_iter().enumerate() {
                let file = format!("Src_{}_v{li}.wav", note_name(pitch));
                sine(&dir.join(&file), amps[zi][li], 24, false);
                layers.push(VelocityLayer { velocity: vel, strategy: "Forward".into(), sample_slots: vec![SampleSlot::new(file)] });
            }
            m.key_zones.push(KeyZone { pitch, key_center: pitch as f64, velocity_layers: layers });
        }
        let path = dir.join("Src.elmulti");
        elmulti::write(&m, &path).unwrap();
        path
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.05
    }

    #[test]
    fn per_layer_keeps_the_notes_of_a_layer_apart_and_whole_keeps_everything() {
        let dir = tmp("plan");
        // Layer 0: C4 at -20 dB, C5 at -26 dB; layer 1: C4 at -6 dB, C5 at -12 dB.
        let a = |d: f64| 10f64.powf(d / 20.0);
        let path = multi(&dir, [[a(-20.0), a(-6.0)], [a(-26.0), a(-12.0)]]);
        let (_, source) = inspect(&path, |_| {}).unwrap();
        assert_eq!(source.layers, 2);
        assert!(close(source.zones[1].layers[0].peak_db.unwrap(), -26.0));

        let p = plan(&source, NormalizeOptions { mode: NormalizeMode::PerLayer, target_db: -0.3 });
        assert!(close(p.layer_gain_db[0].unwrap(), 19.7));
        assert!(close(p.layer_gain_db[1].unwrap(), 5.7));
        assert!(close(p.file_gain_db["Src_C5_v0.wav"].unwrap(), 19.7));
        assert_eq!(p.changed, 4);
        assert!(p.shared.is_empty() && p.unreadable.is_empty());

        // Layers listed loudest first in the file: grouped by velocity all the same.
        let mut m = elmulti::read(&path).unwrap();
        for z in &mut m.key_zones {
            z.velocity_layers.reverse();
        }
        elmulti::write(&m, &path).unwrap();
        let (_, source) = inspect(&path, |_| {}).unwrap();
        let q = plan(&source, NormalizeOptions { mode: NormalizeMode::PerLayer, target_db: -0.3 });
        assert_eq!(q.file_gain_db, p.file_gain_db);

        let p = plan(&source, NormalizeOptions { mode: NormalizeMode::Whole, target_db: -0.3 });
        assert!(p.layer_gain_db.iter().all(|g| close(g.unwrap(), 5.7)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_shared_by_two_layers_takes_the_smaller_gain_and_tiny_gains_are_skipped() {
        let dir = tmp("shared");
        let path = multi(&dir, [[0.25, 0.966], [0.1, 0.5]]);
        let mut m = elmulti::read(&path).unwrap();
        m.key_zones[1].velocity_layers[0].sample_slots[0].sample = "Src_C5_v1.wav".into();
        elmulti::write(&m, &path).unwrap();
        let (_, source) = inspect(&path, |_| {}).unwrap();
        let p = plan(&source, NormalizeOptions { mode: NormalizeMode::PerLayer, target_db: -0.3 });
        // Layer 1's loudest is 0.966 ≈ -0.3 dB: no gain; the shared file keeps that (smaller) one.
        assert_eq!(p.file_gain_db["Src_C4_v1.wav"], None);
        assert_eq!(p.file_gain_db["Src_C5_v1.wav"], None);
        assert_eq!(p.shared, vec!["Src_C5_v1.wav".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_a_new_multi_sample_or_in_place_keeping_the_format() {
        let dir = tmp("run");
        let src_dir = dir.join("Src");
        std::fs::create_dir_all(&src_dir).unwrap();
        let path = multi(&src_dir, [[0.1, 0.5], [0.05, 0.25]]);
        let options = NormalizeOptions { mode: NormalizeMode::PerLayer, target_db: -0.3 };
        let before = std::fs::read(src_dir.join("Src_C4_v0.wav")).unwrap();

        let output = NormalizeOutput::NewFolder { parent: dir.clone(), name: "Src NORM".into() };
        let s = run(&path, options, &output, |_| {}).unwrap();
        assert_eq!(s.dir, dir.join("Src NORM"));
        assert_eq!((s.changed, s.sample_count), (4, 4));
        let out = elmulti::read(&s.elmulti_path).unwrap();
        assert_eq!(out.name, "Src NORM");
        assert_eq!(out.key_zones[0].velocity_layers[0].sample_slots[0].sample, "Src NORM_C4_v0.wav");
        let target = 10f64.powf(-0.3 / 20.0);
        // The loudest of each layer reaches the target, the other note keeps its distance (-6 dB).
        assert!((peak(&s.dir.join("Src NORM_C4_v0.wav")).unwrap() - target).abs() < 1e-3);
        assert!((peak(&s.dir.join("Src NORM_C5_v1.wav")).unwrap() - target / 2.0).abs() < 1e-3);
        let spec = hound::WavReader::open(s.dir.join("Src NORM_C4_v0.wav")).unwrap().spec();
        assert_eq!((spec.channels, spec.bits_per_sample, spec.sample_rate), (2, 24, 48_000));
        assert_eq!(hound::WavReader::open(s.dir.join("Src NORM_C4_v0.wav")).unwrap().duration(), 4800);
        assert_eq!(std::fs::read(src_dir.join("Src_C4_v0.wav")).unwrap(), before, "the source is untouched");
        assert!(run(&path, options, &output, |_| {}).unwrap_err().contains("already exists"));
        let inside = NormalizeOutput::NewFolder { parent: src_dir.clone(), name: "In".into() };
        assert!(run(&path, options, &inside, |_| {}).unwrap_err().contains("inside"));

        let s = run(&path, options, &NormalizeOutput::InPlace, |_| {}).unwrap();
        assert_eq!(s.elmulti_path, path);
        assert!((peak(&src_dir.join("Src_C4_v0.wav")).unwrap() - target).abs() < 1e-3);
        assert!(!std::fs::read_dir(&src_dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tontools-part")));
        // Run again: nothing left to change.
        let (_, source) = inspect(&path, |_| {}).unwrap();
        assert_eq!(plan(&source, options).changed, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sixteen_bit_and_float_files_keep_their_format_and_metadata() {
        let dir = tmp("formats");
        for (name, bits, float) in [("a16.wav", 16, false), ("f32.wav", 32, true)] {
            let src = dir.join(name);
            sine(&src, 0.25, bits, float);
            wav::append_chunks(&src, &[wav::Chunk { id: *b"acid", data: vec![1, 2, 3, 4] }]).unwrap();
            let dst = dir.join(format!("out-{name}"));
            apply_gain(&src, &dst, 2.0).unwrap();
            let spec = hound::WavReader::open(&dst).unwrap().spec();
            assert_eq!(spec, hound::WavReader::open(&src).unwrap().spec());
            assert!((peak(&dst).unwrap() - 0.5).abs() < 1e-3);
            assert_eq!(wav::metadata_chunks(&dst).unwrap(), vec![wav::Chunk { id: *b"acid", data: vec![1, 2, 3, 4] }]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_blocks_the_run() {
        let dir = tmp("missing");
        let path = multi(&dir, [[0.1, 0.5], [0.05, 0.25]]);
        std::fs::remove_file(dir.join("Src_C5_v0.wav")).unwrap();
        let (_, source) = inspect(&path, |_| {}).unwrap();
        assert_eq!(plan(&source, NormalizeOptions::default()).unreadable, vec!["Src_C5_v0.wav".to_string()]);
        assert!(run(&path, NormalizeOptions::default(), &NormalizeOutput::InPlace, |_| {}).unwrap_err().contains("nothing was written"));
        assert!((peak(&dir.join("Src_C4_v0.wav")).unwrap() - 0.1).abs() < 1e-3);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
