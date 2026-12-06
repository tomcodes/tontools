//! 48 kHz conversion of the WAV files nothing on the card uses.
//!
//! The Tonverk prefers 48 kHz samples. Only files the health check lists as unused (referenced by
//! no project, no `.elmulti` and no preset) are converted, so no project, preset or multi-sample
//! ever needs to change: their loop and trim points, counted in samples, would otherwise shift.
//! Files under a `Wavetables` folder are left alone too: a wavetable is a run of fixed-length cycles
//! that resampling would break.
//!
//! The run never edits a file in place. Every file is first converted into a work folder on the
//! card (`<card>/.tontools-48k/new/…`), the copies are then read back and checked, and only then
//! swapped in: original moved to `.tontools-48k/originals/…`, copy renamed to the original name
//! (two renames on the same volume). The work folder is deleted once every swap succeeded. Before
//! anything is written, the free space on the card is compared with the size of the copies.
//!
//! Resampling is `rubato`'s synchronous FFT resampler (fixed ratio, built-in anti-aliasing filter),
//! streamed block by block so a long recording is never held in memory. Channel count, bit depth
//! and sample format are kept; 8- and 16-bit output gets TPDF dither. The source's metadata chunks
//! are carried over, after the audio ([`carry_metadata`]): positions counted in samples (`smpl` loops,
//! `cue ` markers, `adtl` region lengths, `bext` time reference) are rescaled to 48 kHz, the others
//! (`acid`, `inst`, `LIST`/`INFO`, `iXML`…) copied as they are.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rubato::{FftFixedInOut, Resampler};
use serde::{Deserialize, Serialize};

use crate::{backup, health, wav};

pub const TARGET_RATE: u32 = 48_000;
/// Work folder at the card root, outside `User/` so the device and the other tools never see it.
pub const WORK_DIR: &str = ".tontools-48k";
/// Room kept on top of the copies: per-file cluster slack (exFAT clusters reach 128 KiB) and a margin.
const SLACK_PER_FILE: u64 = 128 * 1024;
const MARGIN: u64 = 64 * 1024 * 1024;
/// Input block of the resampler, in frames.
const CHUNK: usize = 4096;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertCandidate {
    /// Relative to the card root.
    pub rel: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub size: u64,
    /// Expected size of the 48 kHz copy.
    pub new_size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertSkip {
    pub rel: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertPlan {
    pub card_root: PathBuf,
    pub candidates: Vec<ConvertCandidate>,
    /// WAV files not at 48 kHz that are left as they are, with the reason.
    pub skipped: Vec<ConvertSkip>,
    pub total_bytes: u64,
    /// Space the copies need on the card before the swap frees the originals.
    pub needed_bytes: u64,
    pub available_bytes: Option<u64>,
    pub enough_space: bool,
    pub read_only: bool,
    /// Projects, `.elmulti` files or presets that could not be fully read: what they reference is
    /// unknown, so "unused" cannot be trusted and the run is refused until they are fixed.
    pub blockers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertProgress {
    pub phase: String,
    pub done: u64,
    pub total: u64,
    /// File being handled, relative to the card root.
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertSummary {
    pub converted: u32,
    pub bytes_before: u64,
    pub bytes_after: u64,
    /// Files left untouched because their conversion or its check failed.
    pub failed: Vec<ConvertSkip>,
    pub cancelled: bool,
    /// Set when some swap failed: the originals moved so far are kept there.
    pub originals_kept_in: Option<PathBuf>,
}

/// Shared cancel flag, managed by Tauri.
#[derive(Clone, Default)]
pub struct ConvertControl {
    pub cancel: Arc<AtomicBool>,
    pub running: Arc<AtomicBool>,
}

/// Frames a file of `frames` at `rate` has once at 48 kHz.
pub fn frames_at_target(frames: u64, rate: u32) -> u64 {
    (frames * TARGET_RATE as u64 + rate as u64 / 2) / rate as u64
}

fn is_wavetable(rel: &str) -> bool {
    rel.split('/').any(|c| c.eq_ignore_ascii_case("wavetables"))
}

/// What a run would do: candidates, skipped files, space needed and available.
pub fn plan(card: &Path) -> Result<ConvertPlan, String> {
    let root = backup::card_root(card)?;
    plan_in(&crate::file_index::build(&root, |_| {})?, &crate::read_cache::ReadCache::default())
}

/// [`plan`] from the card's shared index and reads (the run itself checks the card again: [`run`]).
pub fn plan_in(index: &crate::file_index::FileIndex, cache: &crate::read_cache::ReadCache) -> Result<ConvertPlan, String> {
    let root = backup::card_root(&index.root)?;
    let report = health::check_in(index, cache, |_| {})?;
    let unused: HashSet<String> = report.unused.iter().map(|u| u.rel.to_lowercase()).collect();
    use health::IssueKind as K;
    let blockers: Vec<String> = report
        .issues
        .iter()
        .filter(|i| matches!(i.kind, K::UnreadableProject | K::IncompleteProject | K::UnsupportedProject | K::UnflushedProjectLog | K::UnreadableElmulti | K::UnreadablePreset))
        .map(|i| i.path.clone())
        .collect();
    let mut candidates = Vec::new();
    let mut skipped = Vec::new();
    for issue in report.issues.iter().filter(|i| i.kind == health::IssueKind::Not48k) {
        let rel = issue.path.clone();
        let reason = if is_wavetable(&rel) {
            Some("wavetable: resampling would break its cycles".to_string())
        } else if !unused.contains(&rel.to_lowercase()) {
            Some("used by a project, a .elmulti or a preset: left as is".to_string())
        } else {
            None
        };
        if let Some(reason) = reason {
            skipped.push(ConvertSkip { rel, reason });
            continue;
        }
        match hound::WavReader::open(root.join(&rel)) {
            Ok(reader) => {
                let spec = reader.spec();
                let frames = frames_at_target(reader.duration() as u64, spec.sample_rate);
                let new_size = 80 + frames * spec.channels as u64 * (spec.bits_per_sample as u64).div_ceil(8);
                candidates.push(ConvertCandidate { rel, sample_rate: spec.sample_rate, channels: spec.channels, bits_per_sample: spec.bits_per_sample, size: issue.size, new_size });
            }
            Err(e) => skipped.push(ConvertSkip { rel, reason: format!("cannot be read for conversion: {e}") }),
        }
    }
    let total_bytes = candidates.iter().map(|c| c.size).sum();
    let needed_bytes = if candidates.is_empty() { 0 } else { candidates.iter().map(|c| c.new_size + SLACK_PER_FILE).sum::<u64>() + MARGIN };
    let available_bytes = backup::available_space(&root);
    Ok(ConvertPlan {
        enough_space: available_bytes.map_or(true, |a| a >= needed_bytes),
        read_only: backup::is_read_only(&root),
        blockers,
        card_root: root,
        candidates,
        skipped,
        total_bytes,
        needed_bytes,
        available_bytes,
    })
}

/// What the conversion read and wrote, checked again when the copy is read back.
struct Converted {
    /// Frames of the original, from its header.
    in_frames: u64,
    peak_in: f64,
    peak_out: f64,
}

fn full_scale(bits: u16) -> f64 {
    (1u64 << (bits - 1)) as f64
}

/// Converts `src` to 48 kHz into `dst` (same channels, bit depth and sample format).
fn convert_file(src: &Path, dst: &Path) -> Result<Converted, String> {
    let mut reader = hound::WavReader::open(src).map_err(|e| format!("cannot read: {e}"))?;
    let spec = reader.spec();
    if spec.sample_format == hound::SampleFormat::Float && spec.bits_per_sample != 32 {
        return Err(format!("{}-bit float is not supported", spec.bits_per_sample));
    }
    let channels = spec.channels as usize;
    let in_frames = reader.duration() as u64;
    let out_frames = frames_at_target(in_frames, spec.sample_rate);
    let mut resampler = FftFixedInOut::<f64>::new(spec.sample_rate as usize, TARGET_RATE as usize, CHUNK, channels).map_err(|e| e.to_string())?;
    let delay = resampler.output_delay();
    let chunk = resampler.input_frames_next();

    let float = spec.sample_format == hound::SampleFormat::Float;
    let scale = if float { 1.0 } else { full_scale(spec.bits_per_sample) };
    let mut input: Box<dyn Iterator<Item = Result<f64, hound::Error>>> = if float {
        Box::new(reader.samples::<f32>().map(|s| s.map(f64::from)))
    } else {
        Box::new(reader.samples::<i32>().map(move |s| s.map(|v| v as f64 / scale)))
    };

    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let mut writer = hound::WavWriter::create(dst, hound::WavSpec { sample_rate: TARGET_RATE, ..spec }).map_err(|e| format!("cannot write: {e}"))?;
    let dither = !float && spec.bits_per_sample <= 16;
    let mut noise: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut uniform = move || {
        noise ^= noise << 13;
        noise ^= noise >> 7;
        noise ^= noise << 17;
        (noise >> 11) as f64 / (1u64 << 53) as f64
    };
    let (lo, hi) = (-scale, scale - 1.0);

    let mut block = vec![vec![0.0f64; chunk]; channels];
    let (mut read, mut skipped, mut written) = (0u64, 0usize, 0u64);
    let (mut peak_in, mut peak_out) = (0.0f64, 0.0f64);
    while written < out_frames {
        for i in 0..chunk {
            for ch in block.iter_mut() {
                ch[i] = if read < in_frames {
                    let v = input.next().ok_or("the file ends early")?.map_err(|e| format!("cannot read: {e}"))?;
                    peak_in = peak_in.max(v.abs());
                    v
                } else {
                    0.0
                };
            }
            read = (read + 1).min(in_frames);
        }
        let out = resampler.process(&block, None).map_err(|e| e.to_string())?;
        for i in 0..out[0].len() {
            if skipped < delay {
                skipped += 1;
                continue;
            }
            if written == out_frames {
                break;
            }
            for ch in &out {
                if float {
                    let v = ch[i] as f32;
                    peak_out = peak_out.max(v.abs() as f64);
                    writer.write_sample(v).map_err(|e| format!("cannot write: {e}"))?;
                } else {
                    let d = if dither { uniform() - uniform() } else { 0.0 };
                    let v = (ch[i] * scale + d).round().clamp(lo, hi);
                    peak_out = peak_out.max(v.abs() / scale);
                    writer.write_sample(v as i32).map_err(|e| format!("cannot write: {e}"))?;
                }
            }
            written += 1;
        }
    }
    writer.finalize().map_err(|e| format!("cannot write: {e}"))?;
    carry_metadata(src, dst, spec.sample_rate)?;
    Ok(Converted { in_frames, peak_in, peak_out })
}

/// A sample position at the source rate, at 48 kHz.
fn rescale(v: u32, rate: u32) -> u32 {
    ((v as f64 * TARGET_RATE as f64 / rate as f64).round() as u64).min(u32::MAX as u64) as u32
}

fn rescale_at(data: &mut [u8], offset: usize, rate: u32) {
    if let Some(b) = data.get_mut(offset..offset + 4) {
        let v = u32::from_le_bytes(b.try_into().unwrap());
        b.copy_from_slice(&rescale(v, rate).to_le_bytes());
    }
}

/// Fixes the positions a metadata chunk counts in samples of the source rate.
fn rescale_chunk(c: &mut wav::Chunk, rate: u32) {
    let d = &mut c.data;
    match &c.id {
        // smpl: sample period (ns) at 8, loop count at 28, then 24-byte loops with start / end at +8 / +12.
        b"smpl" if d.len() >= 36 => {
            d[8..12].copy_from_slice(&((1e9 / TARGET_RATE as f64).round() as u32).to_le_bytes());
            let loops = u32::from_le_bytes(d[28..32].try_into().unwrap()) as usize;
            for i in 0..loops {
                let base = 36 + 24 * i;
                rescale_at(d, base + 8, rate);
                rescale_at(d, base + 12, rate);
            }
        }
        // cue : count, then 24-byte points with the position at +4 and the sample offset at +20.
        b"cue " if d.len() >= 4 => {
            let points = u32::from_le_bytes(d[0..4].try_into().unwrap()) as usize;
            for i in 0..points {
                let base = 4 + 24 * i;
                rescale_at(d, base + 4, rate);
                rescale_at(d, base + 20, rate);
            }
        }
        // LIST/adtl: sub-chunks; `ltxt` holds a region length (u32) after its cue id.
        b"LIST" if d.len() >= 4 && &d[0..4] == b"adtl" => {
            let mut pos = 4;
            while pos + 8 <= d.len() {
                let size = u32::from_le_bytes(d[pos + 4..pos + 8].try_into().unwrap()) as usize;
                if &d[pos..pos + 4] == b"ltxt" && size >= 8 {
                    rescale_at(d, pos + 12, rate);
                }
                pos += 8 + size + (size & 1);
            }
        }
        // bext: TimeReference, a u64 sample count since midnight, at 338.
        b"bext" if d.len() >= 346 => {
            let t = u64::from_le_bytes(d[338..346].try_into().unwrap());
            let scaled = (t as f64 * TARGET_RATE as f64 / rate as f64).round() as u64;
            d[338..346].copy_from_slice(&scaled.to_le_bytes());
        }
        _ => {}
    }
}

/// Copies the metadata chunks of `src` to the end of the 48 kHz copy `dst`, rescaled.
fn carry_metadata(src: &Path, dst: &Path, rate: u32) -> Result<(), String> {
    // A source hound could convert but whose chunks this walk cannot read keeps its audio anyway.
    let mut chunks = wav::metadata_chunks(src).unwrap_or_default();
    for c in &mut chunks {
        rescale_chunk(c, rate);
    }
    wav::append_chunks(dst, &chunks)
}

/// Reads the copy back: 48 kHz, same layout as `original`, expected length, every sample
/// decodable, and the level of the conversion.
fn verify(original: &ConvertCandidate, copy: &Path, converted: &Converted) -> Result<(), String> {
    let mut reader = hound::WavReader::open(copy).map_err(|e| format!("copy unreadable: {e}"))?;
    let spec = reader.spec();
    if spec.sample_rate != TARGET_RATE || spec.channels != original.channels || spec.bits_per_sample != original.bits_per_sample {
        return Err(format!("copy has the wrong format ({} Hz, {} ch, {}-bit)", spec.sample_rate, spec.channels, spec.bits_per_sample));
    }
    let expected = frames_at_target(converted.in_frames, original.sample_rate);
    if reader.duration() as u64 != expected {
        return Err(format!("copy has {} frames, {} expected", reader.duration(), expected));
    }
    let peak = if spec.sample_format == hound::SampleFormat::Float {
        reader.samples::<f32>().try_fold(0.0f64, |p, s| s.map(|v| p.max(v.abs() as f64)))
    } else {
        let scale = full_scale(spec.bits_per_sample);
        reader.samples::<i32>().try_fold(0.0f64, |p, s| s.map(|v| p.max((v as f64).abs() / scale)))
    }
    .map_err(|e| format!("copy cannot be decoded: {e}"))?;
    if (peak - converted.peak_out).abs() > 1e-6 {
        return Err("copy does not hold what was written".into());
    }
    // Band-limiting barely moves the peak; a big change means something went wrong.
    if converted.peak_in > 1e-3 && !(0.5..=2.0).contains(&(converted.peak_out / converted.peak_in)) {
        return Err(format!("level changed too much (peak {:.3} → {:.3})", converted.peak_in, converted.peak_out));
    }
    Ok(())
}

/// Converts the plan's candidates: copies into the work folder, checks them, then swaps them in.
pub fn run(card: &Path, cancel: &AtomicBool, mut on_progress: impl FnMut(&ConvertProgress)) -> Result<ConvertSummary, String> {
    let plan = plan(card)?;
    let root = plan.card_root.clone();
    backup::require_writable(&root)?;
    if !plan.blockers.is_empty() {
        return Err(format!(
            "{} project(s), .elmulti or preset file(s) cannot be fully read (first: {}), so it is not certain which samples are unused. Fix them first",
            plan.blockers.len(),
            plan.blockers[0]
        ));
    }
    if !plan.enough_space {
        return Err(format!(
            "not enough free space on the card: the copies need {} bytes, {} are free",
            plan.needed_bytes,
            plan.available_bytes.unwrap_or(0)
        ));
    }
    let work = root.join(WORK_DIR);
    let originals = work.join("originals");
    if originals.exists() && fs::read_dir(&originals).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Err(format!(
            "a previous conversion was interrupted: originals are still in {}. Put them back (or delete them if the converted files are fine) before converting again",
            originals.display()
        ));
    }
    if work.exists() {
        fs::remove_dir_all(&work).map_err(|e| format!("cannot clear {}: {e}", work.display()))?;
    }
    let new = work.join("new");
    let total = plan.candidates.len() as u64;
    let mut summary = ConvertSummary { converted: 0, bytes_before: 0, bytes_after: 0, failed: Vec::new(), cancelled: false, originals_kept_in: None };

    // 1. Convert into the work folder. Nothing on the card is touched yet.
    let mut done: Vec<(&ConvertCandidate, Converted)> = Vec::new();
    for (n, c) in plan.candidates.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            let _ = fs::remove_dir_all(&work);
            return Ok(summary);
        }
        on_progress(&ConvertProgress { phase: "Converting".into(), done: n as u64, total, file: c.rel.clone() });
        match convert_file(&root.join(&c.rel), &new.join(&c.rel)) {
            Ok(conv) => done.push((c, conv)),
            Err(reason) => {
                let _ = fs::remove_file(new.join(&c.rel));
                summary.failed.push(ConvertSkip { rel: c.rel.clone(), reason });
            }
        }
    }

    // 2. Read every copy back.
    let mut checked: Vec<&ConvertCandidate> = Vec::new();
    for (n, (c, conv)) in done.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            let _ = fs::remove_dir_all(&work);
            return Ok(summary);
        }
        on_progress(&ConvertProgress { phase: "Checking the copies".into(), done: n as u64, total: done.len() as u64, file: c.rel.clone() });
        match verify(c, &new.join(&c.rel), conv) {
            Ok(()) => checked.push(c),
            Err(reason) => {
                let _ = fs::remove_file(new.join(&c.rel));
                summary.failed.push(ConvertSkip { rel: c.rel.clone(), reason });
            }
        }
    }

    // 3. Swap: original aside, copy in its place. Not cancellable (renames only).
    let mut swap_failed = false;
    for (n, c) in checked.iter().enumerate() {
        on_progress(&ConvertProgress { phase: "Replacing the originals".into(), done: n as u64, total: checked.len() as u64, file: c.rel.clone() });
        let (target, copy, aside) = (root.join(&c.rel), new.join(&c.rel), originals.join(&c.rel));
        let result = (|| {
            fs::create_dir_all(aside.parent().unwrap()).map_err(|e| e.to_string())?;
            fs::rename(&target, &aside).map_err(|e| format!("cannot move the original aside: {e}"))?;
            if let Err(e) = fs::rename(&copy, &target) {
                let _ = fs::rename(&aside, &target);
                return Err(format!("cannot put the copy in place: {e}"));
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                summary.converted += 1;
                summary.bytes_before += c.size;
                summary.bytes_after += fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
            }
            Err(reason) => {
                swap_failed = true;
                summary.failed.push(ConvertSkip { rel: c.rel.clone(), reason });
            }
        }
    }

    // 4. Clean up: the originals go once every swap succeeded.
    on_progress(&ConvertProgress { phase: "Cleaning up".into(), done: 0, total: 0, file: String::new() });
    if swap_failed {
        summary.originals_kept_in = Some(originals);
    } else {
        fs::remove_dir_all(&work).map_err(|e| format!("converted, but cannot delete {}: {e}", work.display()))?;
    }
    summary.failed.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-convert-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// A sine at `freq` Hz, `secs` long, written with the given layout.
    fn sine(path: &Path, rate: u32, channels: u16, bits: u16, float: bool, freq: f64, secs: f64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let spec = hound::WavSpec { channels, sample_rate: rate, bits_per_sample: bits, sample_format: if float { hound::SampleFormat::Float } else { hound::SampleFormat::Int } };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..(rate as f64 * secs) as u64 {
            let v = 0.5 * (2.0 * std::f64::consts::PI * freq * i as f64 / rate as f64).sin();
            for _ in 0..channels {
                if float {
                    w.write_sample(v as f32).unwrap();
                } else {
                    w.write_sample((v * full_scale(bits)).round() as i32).unwrap();
                }
            }
        }
        w.finalize().unwrap();
    }

    /// Zero crossings per second of the first channel, read back as f64.
    fn crossings_per_sec(path: &Path) -> f64 {
        let mut r = hound::WavReader::open(path).unwrap();
        let spec = r.spec();
        let ch = spec.channels as usize;
        let v: Vec<f64> = if spec.sample_format == hound::SampleFormat::Float {
            r.samples::<f32>().map(|s| s.unwrap() as f64).collect()
        } else {
            r.samples::<i32>().map(|s| s.unwrap() as f64).collect()
        };
        let first: Vec<f64> = v.iter().step_by(ch).copied().collect();
        let n = first.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        n as f64 / (first.len() as f64 / spec.sample_rate as f64)
    }

    #[test]
    fn converts_to_48k_keeping_pitch_length_and_layout() {
        let d = tmp("file");
        for (rate, channels, bits, float) in [(44_100, 2, 16, false), (96_000, 1, 24, false), (44_100, 2, 32, true)] {
            let src = d.join(format!("in_{rate}_{bits}.wav"));
            let dst = d.join(format!("out_{rate}_{bits}.wav"));
            sine(&src, rate, channels, bits, float, 1000.0, 1.0);
            let conv = convert_file(&src, &dst).unwrap();
            let r = hound::WavReader::open(&dst).unwrap();
            let s = r.spec();
            assert_eq!((s.sample_rate, s.channels, s.bits_per_sample), (48_000, channels, bits));
            assert_eq!(r.duration() as u64, frames_at_target(rate as u64, rate), "1 s stays 1 s");
            let hz = crossings_per_sec(&dst) / 2.0;
            assert!((hz - 1000.0).abs() < 2.0, "pitch kept: {hz} Hz");
            assert!((conv.peak_out - 0.5).abs() < 0.02, "level kept: {}", conv.peak_out);
            let c = ConvertCandidate { rel: String::new(), sample_rate: rate, channels, bits_per_sample: bits, size: 0, new_size: 0 };
            assert_eq!(verify(&c, &dst, &conv), Ok(()));
            let wrong = ConvertCandidate { channels: channels + 1, ..c };
            assert!(verify(&wrong, &dst, &conv).is_err(), "a layout mismatch is caught");
        }
    }

    fn chunk(id: &[u8; 4], data: Vec<u8>) -> wav::Chunk {
        wav::Chunk { id: *id, data }
    }

    fn u32_at(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(d[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn carries_the_metadata_over_rescaled() {
        let d = tmp("meta");
        let (src, dst) = (d.join("in.wav"), d.join("out.wav"));
        sine(&src, 44_100, 1, 16, false, 440.0, 1.0);
        let mut smpl = vec![0u8; 36 + 24];
        smpl[8..12].copy_from_slice(&22_676u32.to_le_bytes());
        smpl[28..32].copy_from_slice(&1u32.to_le_bytes());
        smpl[36 + 8..36 + 12].copy_from_slice(&4_410u32.to_le_bytes());
        smpl[36 + 12..36 + 16].copy_from_slice(&44_099u32.to_le_bytes());
        let mut cue = vec![0u8; 4 + 24];
        cue[0..4].copy_from_slice(&1u32.to_le_bytes());
        cue[4 + 4..4 + 8].copy_from_slice(&22_050u32.to_le_bytes());
        cue[4 + 20..4 + 24].copy_from_slice(&22_050u32.to_le_bytes());
        let mut adtl = b"adtl".to_vec();
        adtl.extend_from_slice(b"ltxt");
        adtl.extend_from_slice(&20u32.to_le_bytes());
        let mut ltxt = vec![0u8; 20];
        ltxt[4..8].copy_from_slice(&11_025u32.to_le_bytes());
        adtl.extend_from_slice(&ltxt);
        let acid = {
            let mut a = 0u32.to_le_bytes().to_vec(); // looped
            a.resize(24, 7);
            a
        };
        let info = b"INFOINAM\x05\0\0\0Kick\0\0".to_vec(); // odd sub-chunk, padded
        wav::append_chunks(&src, &[chunk(b"smpl", smpl), chunk(b"cue ", cue), chunk(b"LIST", adtl), chunk(b"acid", acid.clone()), chunk(b"LIST", info.clone()), chunk(b"iXML", vec![1, 2, 3])]).unwrap();
        assert_eq!(wav::metadata_chunks(&src).unwrap().len(), 6, "the test file holds its chunks");

        convert_file(&src, &dst).unwrap();
        assert_eq!(hound::WavReader::open(&dst).unwrap().spec().sample_rate, 48_000, "hound still reads the copy");
        let out = wav::metadata_chunks(&dst).unwrap();
        let ids: Vec<&[u8]> = out.iter().map(|c| &c.id[..]).collect();
        assert_eq!(ids, [&b"smpl"[..], b"cue ", b"LIST", b"acid", b"LIST", b"iXML"], "every chunk, in order");
        assert_eq!(u32_at(&out[0].data, 8), 20_833, "sample period of 48 kHz");
        assert_eq!((u32_at(&out[0].data, 36 + 8), u32_at(&out[0].data, 36 + 12)), (4_800, 47_999), "loop points rescaled");
        assert_eq!((u32_at(&out[1].data, 4 + 4), u32_at(&out[1].data, 4 + 20)), (24_000, 24_000), "cue point rescaled");
        assert_eq!(u32_at(&out[2].data, 4 + 8 + 4), 12_000, "region length rescaled");
        assert_eq!(out[3].data, acid, "acid copied as is");
        assert_eq!(out[4].data, info, "INFO copied as is");
        assert!(crate::loop_hint::from_metadata(&dst).unwrap().looped, "the loop detection still sees it");
    }

    #[test]
    fn a_truncated_copy_fails_the_check() {
        let d = tmp("truncated");
        let (src, dst) = (d.join("in.wav"), d.join("out.wav"));
        sine(&src, 44_100, 1, 16, false, 440.0, 0.5);
        let conv = convert_file(&src, &dst).unwrap();
        let bytes = fs::read(&dst).unwrap();
        fs::write(&dst, &bytes[..bytes.len() / 2]).unwrap();
        let c = ConvertCandidate { rel: String::new(), sample_rate: 44_100, channels: 1, bits_per_sample: 16, size: 0, new_size: 0 };
        assert!(verify(&c, &dst, &conv).is_err());
    }

    /// Card with an unused 44.1 kHz WAV, one used by a .elmulti, a wavetable, an unused 48 kHz WAV.
    fn card(name: &str) -> PathBuf {
        let root = tmp(name);
        fs::create_dir_all(root.join("Elektron")).unwrap();
        let user = root.join("User");
        sine(&user.join("Single Samples/loose.wav"), 44_100, 2, 16, false, 440.0, 0.5);
        sine(&user.join("Recordings/hi.wav"), 96_000, 1, 24, false, 440.0, 0.5);
        sine(&user.join("Multi-sampled Instruments/K/K_C4.wav"), 44_100, 1, 16, false, 440.0, 0.5);
        fs::write(
            user.join("Multi-sampled Instruments/K/K.elmulti"),
            "version = 0\nname = 'K'\n\n[[key-zones]]\npitch = 60\nkey-center = 60.0\n\n[[key-zones.velocity-layers]]\nvelocity = 0.0\nstrategy = 'Forward'\n\n[[key-zones.velocity-layers.sample-slots]]\nsample = 'K_C4.wav'\nloop-start = 100\n",
        )
        .unwrap();
        sine(&user.join("Wavetables/W.wav"), 44_100, 1, 16, false, 440.0, 0.1);
        wav::write_24bit(&user.join("Single Samples/fine.wav"), 48_000, 1, &[0.0; 100]).unwrap();
        root
    }

    #[test]
    fn plans_only_unused_files_and_counts_the_space() {
        let root = card("plan");
        let p = plan(&root).unwrap();
        let rels: Vec<&str> = p.candidates.iter().map(|c| c.rel.as_str()).collect();
        assert_eq!(rels, ["User/Recordings/hi.wav", "User/Single Samples/loose.wav"]);
        let skipped: Vec<&str> = p.skipped.iter().map(|s| s.rel.as_str()).collect();
        assert_eq!(skipped, ["User/Multi-sampled Instruments/K/K_C4.wav", "User/Wavetables/W.wav"]);
        assert!(p.skipped[0].reason.contains("used by"));
        assert!(p.skipped[1].reason.contains("wavetable"));
        assert_eq!(p.total_bytes, p.candidates.iter().map(|c| c.size).sum::<u64>());
        assert!(p.needed_bytes > p.candidates.iter().map(|c| c.new_size).sum::<u64>(), "slack and margin on top of the copies");
        let hi = &p.candidates[0];
        assert!(hi.new_size < hi.size, "96 kHz → 48 kHz halves the data");
    }

    #[test]
    fn converts_in_place_through_the_work_folder() {
        let root = card("run");
        let used_before = fs::read(root.join("User/Multi-sampled Instruments/K/K_C4.wav")).unwrap();
        let table_before = fs::read(root.join("User/Wavetables/W.wav")).unwrap();
        let mut phases: Vec<String> = Vec::new();
        let s = run(&root, &AtomicBool::new(false), |p| {
            if phases.last() != Some(&p.phase) {
                phases.push(p.phase.clone());
            }
        })
        .unwrap();
        assert_eq!(phases, ["Converting", "Checking the copies", "Replacing the originals", "Cleaning up"]);
        assert_eq!((s.converted, s.failed.len(), s.cancelled), (2, 0, false));
        for rel in ["User/Single Samples/loose.wav", "User/Recordings/hi.wav"] {
            assert_eq!(hound::WavReader::open(root.join(rel)).unwrap().spec().sample_rate, 48_000, "{rel}");
        }
        assert_eq!(fs::read(root.join("User/Multi-sampled Instruments/K/K_C4.wav")).unwrap(), used_before, "used file untouched");
        assert_eq!(fs::read(root.join("User/Wavetables/W.wav")).unwrap(), table_before, "wavetable untouched");
        assert!(!root.join(WORK_DIR).exists(), "work folder removed");
        assert!(plan(&root).unwrap().candidates.is_empty(), "nothing left to convert");
    }

    #[test]
    fn cancel_leaves_the_card_untouched() {
        let root = card("cancel");
        let before = fs::read(root.join("User/Single Samples/loose.wav")).unwrap();
        let cancel = AtomicBool::new(true);
        let s = run(&root, &cancel, |_| {}).unwrap();
        assert!(s.cancelled);
        assert_eq!(s.converted, 0);
        assert_eq!(fs::read(root.join("User/Single Samples/loose.wav")).unwrap(), before);
        assert!(!root.join(WORK_DIR).exists());
    }

    #[test]
    fn an_unreadable_reference_blocks_the_run() {
        let root = card("blocked");
        fs::write(root.join("User/Multi-sampled Instruments/K/Broken.elmulti"), "not toml = [").unwrap();
        let before = fs::read(root.join("User/Single Samples/loose.wav")).unwrap();
        let p = plan(&root).unwrap();
        assert_eq!(p.blockers, ["User/Multi-sampled Instruments/K/Broken.elmulti"]);
        let err = run(&root, &AtomicBool::new(false), |_| {}).unwrap_err();
        assert!(err.contains("cannot be fully read"), "{err}");
        assert_eq!(fs::read(root.join("User/Single Samples/loose.wav")).unwrap(), before);
    }

    #[test]
    fn refuses_to_run_over_an_interrupted_conversion() {
        let root = card("interrupted");
        let aside = root.join(WORK_DIR).join("originals/User/Single Samples/old.wav");
        fs::create_dir_all(aside.parent().unwrap()).unwrap();
        fs::write(&aside, b"original").unwrap();
        let err = run(&root, &AtomicBool::new(false), |_| {}).unwrap_err();
        assert!(err.contains("interrupted"), "{err}");
        assert!(aside.exists(), "kept for the user to restore");
    }
}
