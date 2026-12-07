//! What Edit needs of the sample slots of the multi-sample it opened: the decoded slots kept in memory
//! (`EditCache`), a waveform of any stretch of a slot, loop points pulled onto a zero crossing, and the
//! multi-sample as it is on screen (saved or not) built into a live instrument for the keyboard.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::elmulti::ElMulti;
use crate::live::Instrument;
use crate::sampler::{LoadedSlot, SlotCache};

/// The slots of the multi-sample open in Edit, decoded once (the folder changes: the cache is emptied).
#[derive(Default)]
pub struct EditCache(Mutex<(Option<PathBuf>, SlotCache)>);

impl EditCache {
    /// The decoded slot at `path`, from the cache or decoded now.
    pub fn slot(&self, path: &Path) -> Result<Arc<LoadedSlot>, String> {
        self.with(path.parent().unwrap_or(Path::new("")), |cache| {
            cache.load(path);
            cache.get(path).expect("loaded above").clone()
        })
    }

    /// Drops every decoded slot (their files were rewritten).
    pub fn forget(&self) {
        *self.0.lock().unwrap() = (None, SlotCache::default());
    }

    /// Runs `f` on the cache of the folder `dir`, emptied first when it held another folder.
    pub fn with<T>(&self, dir: &Path, f: impl FnOnce(&mut SlotCache) -> T) -> T {
        let mut guard = self.0.lock().unwrap();
        if guard.0.as_deref() != Some(dir) {
            *guard = (Some(dir.to_path_buf()), SlotCache::default());
        }
        f(&mut guard.1)
    }
}

/// A stretch of a slot drawn as `min` / `max` per column, over every channel. With at least one column
/// per frame, each column is one frame (the samples themselves, `min == max` on a mono slot).
#[derive(Debug, Clone, Serialize)]
pub struct SlotPeaks {
    pub frames: u64,
    pub sample_rate: u32,
    pub channels: usize,
    pub from: u64,
    pub to: u64,
    pub min: Vec<f32>,
    pub max: Vec<f32>,
}

/// `points` columns over the frames `from..to` of `slot` (clamped to the sample).
pub fn peaks(slot: &LoadedSlot, from: u64, to: u64, points: usize) -> SlotPeaks {
    let to = to.min(slot.frames);
    let from = from.min(to);
    let len = (to - from) as usize;
    let points = points.clamp(1, 20_000).min(len.max(1));
    let ch = slot.channels.max(1);
    let (mut min, mut max) = (vec![0f32; points], vec![0f32; points]);
    if len > 0 {
        for (c, (lo, hi)) in min.iter_mut().zip(max.iter_mut()).enumerate() {
            let a = from as usize + c * len / points;
            let b = (from as usize + (c + 1) * len / points).max(a + 1);
            let (mut l, mut h) = (f32::MAX, f32::MIN);
            for x in &slot.samples[a * ch..b * ch] {
                l = l.min(*x);
                h = h.max(*x);
            }
            (*lo, *hi) = (l, h);
        }
    }
    SlotPeaks { frames: slot.frames, sample_rate: slot.sample_rate, channels: ch, from, to, min, max }
}

/// The rising zero crossing (of the channels' mean) nearest to `frame` within `radius` frames, else `frame`.
pub fn snap_to_zero(slot: &LoadedSlot, frame: u64, radius: u64) -> u64 {
    let ch = slot.channels.max(1);
    let mean = |i: u64| slot.samples[i as usize * ch..(i as usize + 1) * ch].iter().sum::<f32>();
    let lo = frame.saturating_sub(radius).max(1);
    let hi = (frame + radius).min(slot.frames.saturating_sub(1));
    (lo..=hi)
        .filter(|&i| mean(i - 1) < 0.0 && mean(i) >= 0.0)
        .min_by_key(|&i| i.abs_diff(frame))
        .unwrap_or(frame)
}

/// The key zones and missing files of a live instrument.
#[derive(Debug, Clone, Serialize)]
pub struct Armed {
    pub pitches: Vec<u8>,
    pub missing: Vec<String>,
}

/// The most decoded audio (bytes of f32) a live instrument may add to memory: half the memory free on this
/// computer, at least 1.5 GB.
pub fn live_max_bytes() -> u64 {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    (sys.available_memory() / 2).max(1_500_000_000)
}

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// `multi` as a live instrument: the first slot of every layer, read from `dir` through `cache`.
/// Refused when the files not in the cache yet would take more than `max_bytes` once decoded: measured from
/// their headers before decoding anything, then checked again while decoding (a header may lie or say
/// nothing); on a refusal the files this call decoded are dropped from the cache. `progress(done, total)` follows the files decoded now (those
/// not in the cache yet), called before the first and after each one; not called when all are cached.
pub fn instrument(
    multi: &ElMulti,
    dir: &Path,
    cache: &mut SlotCache,
    max_bytes: u64,
    progress: &mut dyn FnMut(usize, usize, &[String]),
) -> Result<(Instrument, Armed), String> {
    let mut to_decode: Vec<PathBuf> = Vec::new();
    // The `sample` names not decoded yet, reported with each step so the grid shows which slots still load.
    let mut pending: Vec<String> = Vec::new();
    // Every file the multi-sample plays: the progress counts them all, those already decoded (the slot
    // shown, drawn as the file opened) as done from the start.
    let mut files: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    for def in multi.key_zones.iter().flat_map(|z| &z.velocity_layers).filter_map(|l| l.sample_slots.first()) {
        if def.sample.is_empty() {
            continue;
        }
        let path = dir.join(&def.sample);
        files.insert(path.clone());
        if cache.get(&path).is_none() && !to_decode.contains(&path) {
            to_decode.push(path);
            pending.push(def.sample.clone());
        }
    }
    let too_big = |bytes: u64| {
        format!(
            "Too big to play from the keyboard: its samples take {} or more once decoded, and at most {} can be used (half the memory free on this computer).",
            gb(bytes),
            gb(max_bytes)
        )
    };
    let announced: u64 = to_decode
        .iter()
        .filter_map(|p| crate::decode::meta(p).ok())
        .filter_map(|m| m.frames.map(|f| f * m.channels as u64 * 4))
        .sum();
    if announced > max_bytes {
        return Err(too_big(announced));
    }
    let total = files.len();
    let mut done = total - to_decode.len();
    if !to_decode.is_empty() {
        progress(done, total, &pending);
    }
    let mut bytes = 0u64;
    let mut missing = Vec::new();
    let mut slots = Vec::with_capacity(multi.key_zones.len());
    for zone in &multi.key_zones {
        let mut layers = Vec::with_capacity(zone.velocity_layers.len());
        for layer in &zone.velocity_layers {
            let Some(def) = layer.sample_slots.first().filter(|d| !d.sample.is_empty()) else {
                layers.push(None);
                continue;
            };
            let path = dir.join(&def.sample);
            if cache.get(&path).is_none() {
                cache.load(&path);
                done += 1;
                pending.retain(|s| s != &def.sample);
                progress(done, total, &pending);
                if let Some(Ok(slot)) = cache.get(&path) {
                    bytes += slot.samples.len() as u64 * 4;
                    if bytes > max_bytes {
                        for p in &to_decode {
                            cache.remove(p);
                        }
                        return Err(too_big(bytes));
                    }
                }
            }
            match cache.get(&path).expect("loaded above") {
                Ok(slot) => {
                    layers.push(Some(slot.clone()));
                }
                Err(e) => {
                    if !missing.contains(&def.sample) {
                        eprintln!("tontools: {}: {e}", def.sample);
                        missing.push(def.sample.clone());
                    }
                    layers.push(None);
                }
            }
        }
        slots.push(layers);
    }
    let pitches = multi.key_zones.iter().map(|z| z.pitch).collect();
    Ok((Instrument { multi: multi.clone(), slots, exact: false, envelope: None }, Armed { pitches, missing }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp_slot() -> LoadedSlot {
        // Stereo, 1000 frames of a 100-frame period sine.
        let samples = (0..1000).flat_map(|i| { let v = (i as f32 * std::f32::consts::TAU / 100.0).sin(); [v, v * 0.5] }).collect();
        LoadedSlot { channels: 2, sample_rate: 48_000, samples, frames: 1000 }
    }

    #[test]
    fn peaks_cover_the_stretch_and_give_frames_when_zoomed_in() {
        let s = ramp_slot();
        let p = peaks(&s, 0, 1000, 10);
        assert_eq!(p.min.len(), 10);
        assert!(p.max[0] > 0.99 && p.min[0] < -0.99, "a whole period per column");
        let z = peaks(&s, 100, 110, 500);
        assert_eq!(z.max.len(), 10, "one column per frame");
        assert!((z.max[0] - 0.0).abs() < 1e-6 && z.max[5] > 0.29, "{:?}", z.max);
        assert_eq!(peaks(&s, 900, 5000, 50).to, 1000, "clamped to the sample");
    }

    #[test]
    fn snaps_onto_the_nearest_rising_zero_crossing() {
        let s = ramp_slot();
        assert_eq!(snap_to_zero(&s, 210, 40), 200);
        assert_eq!(snap_to_zero(&s, 290, 40), 300);
        assert_eq!(snap_to_zero(&s, 250, 10), 250, "none within reach: unchanged");
    }

    #[test]
    fn the_multi_sample_on_screen_becomes_an_instrument() {
        let dir = std::env::temp_dir().join(format!("tontools-slot-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        crate::wav::write_24bit(&dir.join("a.wav"), 48_000, 1, &vec![0.1; 4800]).unwrap();
        let mut m = ElMulti::new("T");
        let zone = |pitch: u8, sample: &str| crate::elmulti::KeyZone {
            pitch,
            key_center: pitch as f64,
            velocity_layers: vec![crate::elmulti::VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![crate::elmulti::SampleSlot::new(sample)] }],
        };
        m.key_zones = vec![zone(48, "a.wav"), zone(60, "gone.wav"), zone(72, "a.wav")];
        let mut cache = SlotCache::default();
        let mut seen = Vec::new();
        let mut first_pending = None;
        let (inst, armed) = instrument(&m, &dir, &mut cache, u64::MAX, &mut |d, t, p| {
            first_pending.get_or_insert(p.to_vec());
            seen.push((d, t))
        })
        .unwrap();
        assert_eq!(seen, vec![(0, 2), (1, 2), (2, 2)], "two files decoded, reported one by one");
        assert_eq!(first_pending.unwrap(), vec!["a.wav".to_string(), "gone.wav".to_string()]);
        assert_eq!(armed.pitches, vec![48, 60, 72]);
        assert_eq!(armed.missing, vec!["gone.wav".to_string()]);
        assert!(inst.slots[0][0].is_some() && inst.slots[1][0].is_none());
        assert!(Arc::ptr_eq(inst.slots[0][0].as_ref().unwrap(), inst.slots[2][0].as_ref().unwrap()), "decoded once");
        let mut calls = 0;
        assert!(instrument(&m, &dir, &mut cache, 100, &mut |_, _, _| calls += 1).is_ok(), "already decoded: the cap counts only new files");
        assert_eq!(calls, 0, "all cached: nothing reported");
        // One file already decoded (the slot shown): counted as done out of the whole multi-sample.
        let mut part = SlotCache::default();
        part.load(&dir.join("a.wav"));
        let mut seen = Vec::new();
        instrument(&m, &dir, &mut part, u64::MAX, &mut |d, t, _| seen.push((d, t))).unwrap();
        assert_eq!(seen, vec![(1, 2), (2, 2)]);
        let mut fresh = SlotCache::default();
        let err = instrument(&m, &dir, &mut fresh, 100, &mut |_, _, _| calls += 1).err().expect("too big");
        assert!(err.contains("0.0 GB"), "{err}");
        assert_eq!((calls, fresh.len()), (0, 0), "refused from the headers, nothing decoded");
    }
}
