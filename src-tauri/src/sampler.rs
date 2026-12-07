//! Offline sampler: renders a note sequence through a multi-sample the way the Tonverk maps it,
//! so the result can be auditioned or exported. No filters or effects: the raw samples.
//!
//! Mapping assumptions (the device's exact rules are not documented):
//! - a note goes to the key zone whose `pitch` is closest (ties go to the lower zone), which
//!   minimises transposition;
//! - the velocity layer is the one with the highest `velocity` threshold at or below the note's
//!   velocity / 127; the first sample slot of that layer is used;
//! - the sample is transposed by resampling, ratio `2^((note - key_center) / 12)`, with 4-point
//!   cubic interpolation;
//! - `trim-start` / `trim-end` bound playback; a `Forward` loop with `loop-start` / `loop-end`
//!   repeats (linear crossfade over `loop-crossfade` frames) while the note is held, and after
//!   note-off only when `keep-looping-on-release` is true;
//! - note-off starts a linear release of `release_secs`.
//!
//! Output is stereo at [`OUT_RATE`]; mono sources are duplicated. Slots are loaded on demand and
//! cached by path for the next render of the same multi-sample.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::elmulti::{ElMulti, LoopMode, SampleSlot};
use crate::templates::NoteEvent;

pub const OUT_RATE: u32 = 48_000;
/// Peak the mix is scaled down to when it would clip.
const PEAK_TARGET: f32 = 0.89;

/// A decoded sample slot: interleaved frames plus the playback bounds from the `.elmulti`.
pub struct LoadedSlot {
    pub channels: usize,
    pub sample_rate: u32,
    pub samples: Vec<f32>,
    pub frames: u64,
}

/// Decoded slots by path. Shared (`Arc`) so the live player can hold them on the audio thread.
#[derive(Default)]
pub struct SlotCache {
    slots: HashMap<PathBuf, Result<Arc<LoadedSlot>, String>>,
}

impl SlotCache {
    /// Loads `path` if not cached yet (a failure is cached too, so it is reported, not retried).
    pub fn load(&mut self, path: &Path) {
        self.slots.entry(path.to_path_buf()).or_insert_with(|| {
            // symphonia rather than hound: it reads the odd layouts the factory library has (a data
            // chunk one byte longer than its frames), and AIFF / FLAC slots too.
            let d = crate::decode::decode(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let channels = (d.channels as usize).max(1);
            let frames = (d.samples.len() / channels) as u64;
            Ok(Arc::new(LoadedSlot { channels, sample_rate: d.sample_rate, samples: d.samples, frames }))
        });
    }

    pub fn get(&self, path: &Path) -> Option<&Result<Arc<LoadedSlot>, String>> {
        self.slots.get(path)
    }

    /// Forgets a slot (its memory is freed once nothing plays it any more).
    pub fn remove(&mut self, path: &Path) {
        self.slots.remove(path);
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

/// Which zone / layer / slot a note resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub zone: usize,
    pub layer: usize,
    pub slot: usize,
}

pub fn select(multi: &ElMulti, note: u8, velocity: u8) -> Option<Selection> {
    if multi.key_zones.is_empty() {
        return None;
    }
    let zone = multi
        .key_zones
        .iter()
        .enumerate()
        .min_by_key(|(_, z)| ((z.pitch as i32 - note as i32).abs(), z.pitch))
        .map(|(i, _)| i)?;
    let v = velocity as f64 / 127.0;
    let layers = &multi.key_zones[zone].velocity_layers;
    if layers.is_empty() {
        return None;
    }
    let layer = layers
        .iter()
        .enumerate()
        .filter(|(_, l)| l.velocity <= v + 1e-9)
        .max_by(|a, b| a.1.velocity.partial_cmp(&b.1.velocity).unwrap())
        .map(|(i, _)| i)
        // Under the lowest threshold (a file whose softest layer does not start at 0): the softest layer,
        // wherever the file lists it (some list their layers loudest first).
        .unwrap_or_else(|| layers.iter().enumerate().min_by(|a, b| a.1.velocity.total_cmp(&b.1.velocity)).map(|(i, _)| i).unwrap_or(0));
    if layers[layer].sample_slots.is_empty() {
        return None;
    }
    Some(Selection { zone, layer, slot: 0 })
}

/// What one render used, per sample slot file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotUse {
    pub sample: String,
    pub zone_pitch: u8,
    pub layer_velocity: f64,
    pub notes: u32,
    /// Set when the file could not be loaded; those notes are silent.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderInfo {
    pub duration_secs: f64,
    pub sample_rate: u32,
    pub channels: u16,
    pub slots: Vec<SlotUse>,
    /// Notes that no key zone / layer / slot covered.
    pub unmapped_notes: u32,
    /// True when the mix was scaled down to avoid clipping.
    pub limited: bool,
}

pub struct Rendered {
    pub info: RenderInfo,
    /// Interleaved stereo at [`OUT_RATE`].
    pub samples: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderProgress {
    pub phase: String,
    pub done: u64,
    pub total: u64,
}

/// 4-point cubic (Catmull-Rom) interpolation of channel `ch` at fractional frame `pos`.
fn sample_at(slot: &LoadedSlot, ch: usize, pos: f64, end: u64) -> f32 {
    let i = pos.floor() as i64;
    let t = (pos - i as f64) as f32;
    let get = |k: i64| -> f32 {
        if k < 0 || k as u64 >= end {
            0.0
        } else {
            slot.samples[k as usize * slot.channels + ch.min(slot.channels - 1)]
        }
    };
    let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
    let a = -0.5 * p0 + 1.5 * p1 - 1.5 * p2 + 0.5 * p3;
    let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c = -0.5 * p0 + 0.5 * p2;
    ((a * t + b) * t + c) * t + p1
}

/// One sample slot played at one pitch: where the playhead is, how fast it moves, where it ends and
/// how it loops. Shared by the offline render and the live player (`live.rs`).
pub struct SlotPlayer {
    /// Source frames advanced per output frame.
    step: f64,
    pos: f64,
    end: u64,
    loop_: Option<(f64, f64, f64, bool)>, // start, end, crossfade, keep on release
}

impl SlotPlayer {
    /// `note` played on `slot_def` (its trims and loop) of a key zone centred on `key_center`, at [`OUT_RATE`].
    pub fn new(slot_def: &SampleSlot, loaded: &LoadedSlot, note: u8, key_center: f64) -> Self {
        Self::at_rate(slot_def, loaded, note, key_center, OUT_RATE)
    }

    /// [`SlotPlayer::new`] for an output running at `out_rate` (the live player follows the device).
    pub fn at_rate(slot_def: &SampleSlot, loaded: &LoadedSlot, note: u8, key_center: f64, out_rate: u32) -> Self {
        let ratio = 2f64.powf((note as f64 - key_center) / 12.0);
        let step = ratio * loaded.sample_rate as f64 / out_rate.max(1) as f64;
        let trim_start = slot_def.trim_start.unwrap_or(0).min(loaded.frames);
        let (end, loop_) = Self::bounds(slot_def, loaded);
        Self { step, pos: trim_start as f64, end, loop_ }
    }

    /// Where `slot_def` ends the sample and how it loops it.
    fn bounds(slot_def: &SampleSlot, loaded: &LoadedSlot) -> (u64, Option<(f64, f64, f64, bool)>) {
        let trim_start = slot_def.trim_start.unwrap_or(0).min(loaded.frames);
        let end = slot_def.trim_end.map(|t| t.min(loaded.frames)).unwrap_or(loaded.frames).max(trim_start);
        let loop_ = match (slot_def.loop_mode, slot_def.loop_start, slot_def.loop_end) {
            (Some(LoopMode::Forward), Some(ls), Some(le)) if le > ls && le <= end => {
                Some((ls as f64, le as f64, slot_def.loop_crossfade.unwrap_or(0).min(le - ls) as f64, slot_def.keep_looping_on_release.unwrap_or(false)))
            }
            _ => None,
        };
        (end, loop_)
    }

    /// Takes the end and loop of `slot_def` (the same sample, edited while the note plays) without moving
    /// the playhead; a playhead already past the new loop end is brought back into the loop.
    pub fn retarget(&mut self, slot_def: &SampleSlot, loaded: &LoadedSlot) {
        let (end, loop_) = Self::bounds(slot_def, loaded);
        self.end = end;
        self.loop_ = loop_;
        if let Some((ls, le, _, _)) = loop_ {
            if self.pos >= le {
                self.pos = ls + (self.pos - ls) % (le - ls);
            }
        }
    }

    /// Where the playhead is, in frames of the sample (inside the loop once it wrapped).
    pub fn position(&self) -> f64 {
        self.pos
    }

    /// Output frames the sample lasts at most when played through once from its start.
    fn frames_once(&self) -> u64 {
        ((self.end as f64 - self.pos).max(0.0) / self.step).ceil() as u64
    }

    /// Loops after note-off (`keep-looping-on-release`).
    fn keeps_looping(&self) -> bool {
        self.loop_.map(|l| l.3).unwrap_or(false)
    }

    /// The next output frame (left, right), then advances; `None` once the sample has ended.
    /// `held`: the key is still down. Released, the loop only goes on with keep-looping-on-release.
    pub fn next(&mut self, slot: &LoadedSlot, held: bool) -> Option<(f32, f32)> {
        if self.pos >= self.end as f64 {
            return None;
        }
        let looping = self.loop_.is_some() && (held || self.keeps_looping());
        let frame = match self.loop_ {
            Some((ls, le, xf, _)) if looping && xf > 0.0 && self.pos > le - xf => {
                // Crossfade the tail of the loop with the frames before loop start.
                let t = ((self.pos - (le - xf)) / xf) as f32;
                let alt = self.pos - (le - ls);
                (
                    sample_at(slot, 0, self.pos, self.end) * (1.0 - t) + sample_at(slot, 0, alt, self.end) * t,
                    sample_at(slot, 1, self.pos, self.end) * (1.0 - t) + sample_at(slot, 1, alt, self.end) * t,
                )
            }
            _ => (sample_at(slot, 0, self.pos, self.end), sample_at(slot, 1, self.pos, self.end)),
        };
        self.pos += self.step;
        if let Some((ls, le, _, _)) = self.loop_ {
            if looping && self.pos >= le {
                self.pos -= le - ls;
            }
        }
        Some(frame)
    }
}

/// An amplitude envelope, as on the Tonverk's AMP page, in seconds (sustain = level 0..1). Only for
/// listening in Tontools (Edit): a multi-sample holds no envelope, the device's track or preset does.
/// Linear segments: the device's own curves are not documented.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub delay: f64,
    pub attack: f64,
    pub hold: f64,
    pub decay: f64,
    pub sustain: f64,
    pub release: f64,
}

impl Envelope {
    /// The level `t` seconds after the note-on while the key is held.
    pub fn held_level(&self, t: f64) -> f32 {
        let s = self.sustain.clamp(0.0, 1.0);
        let mut t = t - self.delay.max(0.0);
        if t < 0.0 {
            return 0.0;
        }
        if t < self.attack {
            return (t / self.attack) as f32;
        }
        t -= self.attack.max(0.0);
        if t < self.hold {
            return 1.0;
        }
        t -= self.hold.max(0.0);
        if t < self.decay {
            return (1.0 - (1.0 - s) * t / self.decay) as f32;
        }
        s as f32
    }
}

/// One sample slot played at its own pitch, key held `held_secs` then released, stereo at [`OUT_RATE`]:
/// how its loop sounds on a held note (Edit's "Hear the loop"). Without an envelope: full level, then a
/// linear release of `release_secs`; with one, its shape and its release.
pub fn render_held(slot_def: &SampleSlot, loaded: &LoadedSlot, held_secs: f64, release_secs: f64, env: Option<Envelope>) -> Vec<f32> {
    let mut play = SlotPlayer::new(slot_def, loaded, 60, 60.0);
    let held = (held_secs.max(0.0) * OUT_RATE as f64) as u64;
    let release_secs = env.map(|e| e.release).unwrap_or(release_secs);
    let release = (release_secs.max(0.001) * OUT_RATE as f64) as u64;
    let level_at = |i: u64| env.map(|e| e.held_level(i as f64 / OUT_RATE as f64)).unwrap_or(1.0);
    let at_release = level_at(held);
    let mut out = Vec::with_capacity(((held + release) * 2) as usize);
    for i in 0..held + release {
        let gain = if i < held { level_at(i) } else { at_release * (1.0 - (i - held) as f32 / release as f32) };
        let Some((l, r)) = play.next(loaded, i < held) else { break };
        out.push(l * gain);
        out.push(r * gain);
    }
    out
}

/// The loop point of `slot_def` alone, to be heard over and over (Edit's "Loop point"): from `pre_secs`
/// before the loop end (the loop start at the earliest), through the wrap and its crossfade as
/// [`SlotPlayer`] plays it, to `post_secs` after the loop start, at the sample's own pitch, stereo at
/// [`OUT_RATE`]; 10 ms fades at both ends, then `gap_secs` of silence, so that a looped playback of the
/// buffer is never mistaken for the loop point. `None` without a loop.
pub struct LoopPoint {
    pub samples: Vec<f32>,
    /// Source frame the buffer starts on.
    pub start_frame: u64,
    /// Seconds of sound before the wrap, after it, then of silence.
    pub pre_secs: f64,
    pub post_secs: f64,
    pub gap_secs: f64,
}

pub fn render_loop_point(slot_def: &SampleSlot, loaded: &LoadedSlot, pre_secs: f64, post_secs: f64, gap_secs: f64) -> Option<LoopPoint> {
    let mut play = SlotPlayer::new(slot_def, loaded, 60, 60.0);
    let (ls, le, _, _) = play.loop_?;
    let rate = loaded.sample_rate.max(1) as f64;
    let start = (le - pre_secs.max(0.0) * rate).max(ls).floor();
    play.pos = start;
    let pre = ((le - start) / play.step).round() as usize;
    let post = (post_secs.max(0.0) * rate / play.step).round() as usize;
    let gap = (gap_secs.max(0.0) * OUT_RATE as f64) as usize;
    let mut samples = Vec::with_capacity((pre + post + gap) * 2);
    for _ in 0..pre + post {
        let Some((l, r)) = play.next(loaded, true) else { break };
        samples.push(l);
        samples.push(r);
    }
    let n = samples.len() / 2;
    let fade = ((OUT_RATE as f64 * 0.01) as usize).min(n / 2);
    for i in 0..fade {
        let g = i as f32 / fade as f32;
        for c in 0..2 {
            samples[i * 2 + c] *= g;
            samples[(n - 1 - i) * 2 + c] *= g;
        }
    }
    samples.resize((n + gap) * 2, 0.0);
    Some(LoopPoint {
        samples,
        start_frame: start as u64,
        pre_secs: pre as f64 / OUT_RATE as f64,
        post_secs: (n - pre.min(n)) as f64 / OUT_RATE as f64,
        gap_secs: gap as f64 / OUT_RATE as f64,
    })
}

/// Level of a note from its velocity: velocity shapes the level a little, on top of the layer it picks.
pub fn velocity_gain(velocity: u8) -> f32 {
    (velocity as f32 / 127.0).powf(1.5) * 0.5 + 0.5
}

struct Voice<'a> {
    slot: &'a LoadedSlot,
    play: SlotPlayer,
    start_frame: u64,
    off_frame: u64,
    release_frames: f64,
    gain: f32,
}

pub fn render(multi: &ElMulti, dir: &Path, events: &[NoteEvent], bpm: f64, release_secs: f64, cache: &mut SlotCache) -> Result<Rendered, String> {
    render_with_progress(multi, dir, events, bpm, release_secs, cache, |_| {})
}

pub fn render_with_progress(
    multi: &ElMulti,
    dir: &Path,
    events: &[NoteEvent],
    bpm: f64,
    release_secs: f64,
    cache: &mut SlotCache,
    mut on_progress: impl FnMut(&RenderProgress),
) -> Result<Rendered, String> {
    if !(20.0..=400.0).contains(&bpm) {
        return Err("BPM must be between 20 and 400".into());
    }
    let spb = 60.0 / bpm; // seconds per beat
    let mut uses: BTreeMap<String, SlotUse> = BTreeMap::new();
    let mut unmapped = 0u32;
    let mut voices: Vec<Voice> = Vec::new();
    let mut total_frames = 0u64;

    // Resolve every event first so slots are loaded once and the length is known.
    let mut plan: Vec<(NoteEvent, Selection, PathBuf)> = Vec::new();
    for e in events {
        match select(multi, e.note, e.velocity) {
            Some(sel) => {
                let zone = &multi.key_zones[sel.zone];
                let layer = &zone.velocity_layers[sel.layer];
                let slot = &layer.sample_slots[sel.slot];
                // Keyed by zone and layer, not file: factory multi-samples share one WAV across slots.
                let key = format!("{:03}:{:03}:{}", sel.zone, sel.layer, slot.sample);
                let u = uses.entry(key).or_insert(SlotUse { sample: slot.sample.clone(), zone_pitch: zone.pitch, layer_velocity: layer.velocity, notes: 0, error: None });
                u.notes += 1;
                plan.push((*e, sel, dir.join(&slot.sample)));
            }
            None => unmapped += 1,
        }
    }
    let distinct: Vec<&PathBuf> = {
        let mut v: Vec<&PathBuf> = plan.iter().map(|(_, _, p)| p).collect();
        v.sort();
        v.dedup();
        v
    };
    for (n, path) in distinct.iter().enumerate() {
        on_progress(&RenderProgress { phase: "Loading samples".into(), done: n as u64, total: distinct.len() as u64 });
        cache.load(path);
    }
    for (e, sel, path) in &plan {
        let zone = &multi.key_zones[sel.zone];
        let slot_def = &zone.velocity_layers[sel.layer].sample_slots[sel.slot];
        let loaded = match cache.get(path).expect("loaded above") {
            Ok(l) => l,
            Err(err) => {
                let key = format!("{:03}:{:03}:{}", sel.zone, sel.layer, slot_def.sample);
                uses.get_mut(&key).unwrap().error = Some(err.clone());
                continue;
            }
        };
        let play = SlotPlayer::new(slot_def, loaded, e.note, zone.key_center);
        let start_frame = (e.beat * spb * OUT_RATE as f64).round() as u64;
        let off_frame = start_frame + (e.beats * spb * OUT_RATE as f64).round() as u64;
        let release_frames = (release_secs.max(0.001) * OUT_RATE as f64).round();
        // Worst case length: the whole remaining sample after note-off, or the release when looping.
        let after_off = if play.keeps_looping() { release_frames as u64 } else { play.frames_once() + release_frames as u64 };
        total_frames = total_frames.max(off_frame + after_off + 1);
        voices.push(Voice { slot: loaded, play, start_frame, off_frame, release_frames, gain: velocity_gain(e.velocity) });
    }

    let total_frames = total_frames.max(1);
    let mut mix = vec![0f32; total_frames as usize * 2];
    let voice_count = voices.len() as u64;
    for (n, v) in voices.iter_mut().enumerate() {
        if n % 4 == 0 {
            on_progress(&RenderProgress { phase: "Rendering notes".into(), done: n as u64, total: voice_count });
        }
        for f in v.start_frame..total_frames {
            let released = f >= v.off_frame;
            let env = if released {
                let r = (f - v.off_frame) as f64 / v.release_frames;
                if r >= 1.0 {
                    break;
                }
                (1.0 - r) as f32
            } else {
                1.0
            };
            let Some((l, r)) = v.play.next(v.slot, !released) else { break };
            let g = env * v.gain;
            let i = f as usize * 2;
            mix[i] += l * g;
            mix[i + 1] += r * g;
        }
    }

    // Trim trailing silence, keep a short tail, and limit.
    let last = mix.iter().rposition(|s| s.abs() > 1e-4).unwrap_or(0);
    mix.truncate(((last / 2) + OUT_RATE as usize / 10).min(total_frames as usize) * 2);
    let peak = mix.iter().fold(0f32, |m, s| m.max(s.abs()));
    let limited = peak > PEAK_TARGET;
    if limited {
        let k = PEAK_TARGET / peak;
        for s in &mut mix {
            *s *= k;
        }
    }
    let frames = mix.len() / 2;
    Ok(Rendered {
        info: RenderInfo {
            duration_secs: frames as f64 / OUT_RATE as f64,
            sample_rate: OUT_RATE,
            channels: 2,
            slots: uses.into_values().collect(),
            unmapped_notes: unmapped,
            limited,
        },
        samples: mix,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elmulti::{KeyZone, SampleSlot, VelocityLayer};
    use std::fs;

    #[test]
    fn loads_a_slot_whose_data_chunk_has_a_stray_byte() {
        // As in the factory library: 24-bit mono, data chunk one byte longer than its frames.
        let dir = tmp("odd");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("odd.wav");
        crate::wav::write_24bit(&path, OUT_RATE, 1, &[0.25; 10]).unwrap();
        let mut b = fs::read(&path).unwrap();
        let at = b.windows(4).position(|w| w == b"data").unwrap();
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap());
        b[at + 4..at + 8].copy_from_slice(&(len + 1).to_le_bytes());
        let end = at + 8 + len as usize;
        b.splice(end..end, [0u8, 0u8]); // the stray byte and its pad byte
        let riff = u32::from_le_bytes(b[4..8].try_into().unwrap()) + 2;
        b[4..8].copy_from_slice(&riff.to_le_bytes());
        fs::write(&path, &b).unwrap();
        assert!(crate::wav::WavFile::open(&path).is_err(), "hound refuses it");
        let mut cache = SlotCache::default();
        cache.load(&path);
        let slot = cache.get(&path).unwrap().as_ref().expect("read anyway");
        assert_eq!((slot.frames, slot.channels), (10, 1));
        assert!((slot.samples[5] - 0.25).abs() < 1e-3);
        fs::remove_dir_all(&dir).unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-sampler-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// A 0.5 s mono sine at `hz`, 48 kHz.
    fn sine(path: &Path, hz: f64) {
        let n = 24_000;
        let s: Vec<f32> = (0..n).map(|i| (0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / 48_000.0).sin()) as f32).collect();
        crate::wav::write_24bit(path, 48_000, 1, &s).unwrap();
    }

    fn multi() -> ElMulti {
        let mut m = ElMulti::new("T");
        for (pitch, name) in [(48u8, "c3"), (60, "c4"), (72, "c5")] {
            let mut z = KeyZone { pitch, key_center: pitch as f64, velocity_layers: Vec::new() };
            for (vel, suffix) in [(0.0, "soft"), (0.5, "loud")] {
                z.velocity_layers.push(VelocityLayer { velocity: vel, strategy: "Forward".into(), sample_slots: vec![SampleSlot::new(format!("{name}_{suffix}.wav"))] });
            }
            m.key_zones.push(z);
        }
        m
    }

    #[test]
    fn selects_nearest_zone_and_highest_layer_under_velocity() {
        let m = multi();
        assert_eq!(select(&m, 60, 100), Some(Selection { zone: 1, layer: 1, slot: 0 }));
        assert_eq!(select(&m, 60, 63), Some(Selection { zone: 1, layer: 0, slot: 0 }), "63/127 < 0.5");
        assert_eq!(select(&m, 64, 64).unwrap().zone, 1, "64 is nearer 60 than 72");
        assert_eq!(select(&m, 66, 64).unwrap().zone, 1, "tie goes to the lower zone");
        assert_eq!(select(&m, 67, 64).unwrap().zone, 2);
        assert_eq!(select(&m, 0, 64).unwrap().zone, 0);
        assert_eq!(select(&m, 127, 64).unwrap().zone, 2);
        assert_eq!(select(&ElMulti::new("empty"), 60, 64), None);

        // Layers listed loudest first, the softest starting at 27 (seen on the card): picked by threshold,
        // and under the lowest threshold the softest layer, not the first one listed.
        let mut desc = multi();
        for z in &mut desc.key_zones {
            z.velocity_layers.reverse();
            z.velocity_layers[1].velocity = 27.0 / 127.0;
        }
        assert_eq!(select(&desc, 60, 100), Some(Selection { zone: 1, layer: 0, slot: 0 }));
        assert_eq!(select(&desc, 60, 40), Some(Selection { zone: 1, layer: 1, slot: 0 }));
        assert_eq!(select(&desc, 60, 10), Some(Selection { zone: 1, layer: 1, slot: 0 }), "under 27: the softest");
    }

    #[test]
    fn renders_transposed_notes_and_reports_slot_use() {
        let d = tmp("render");
        let m = multi();
        for z in ["c3", "c4", "c5"] {
            sine(&d.join(format!("{z}_soft.wav")), 220.0);
            sine(&d.join(format!("{z}_loud.wav")), 440.0);
        }
        let events = vec![
            NoteEvent { beat: 0.0, note: 60, velocity: 100, beats: 1.0 },
            NoteEvent { beat: 1.0, note: 62, velocity: 30, beats: 1.0 },
            NoteEvent { beat: 2.0, note: 60, velocity: 100, beats: 0.5 },
        ];
        let mut cache = SlotCache::default();
        let r = render(&m, &d, &events, 120.0, 0.1, &mut cache).unwrap();
        assert_eq!(r.info.channels, 2);
        assert!(r.info.duration_secs > 1.3 && r.info.duration_secs < 2.0, "{}", r.info.duration_secs);
        assert_eq!(r.info.unmapped_notes, 0);
        assert!(!r.info.limited);
        let slots: Vec<(&str, u32)> = r.info.slots.iter().map(|s| (s.sample.as_str(), s.notes)).collect();
        assert_eq!(slots, [("c4_soft.wav", 1), ("c4_loud.wav", 2)], "ordered by zone then layer");
        assert!(r.info.slots.iter().all(|s| s.error.is_none()));
        // Second note is D4 played from the C4 sample: transposed up by a whole tone → the 220 Hz
        // sine lands near 247 Hz. Count zero crossings in its first 0.4 s (frames 24000..43200).
        let seg: Vec<f32> = r.samples[24_000 * 2..43_200 * 2].iter().step_by(2).copied().collect();
        let crossings = seg.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        let hz = crossings as f64 / 2.0 / 0.4;
        assert!((hz - 246.9).abs() < 6.0, "{hz} Hz");
        assert_eq!(cache.len(), 2, "only the used slots were loaded");
    }

    #[test]
    fn reports_loading_then_rendering_progress() {
        let d = tmp("progress");
        let m = multi();
        for z in ["c3", "c4", "c5"] {
            sine(&d.join(format!("{z}_loud.wav")), 440.0);
        }
        let events: Vec<NoteEvent> = [48u8, 60, 72, 60].iter().enumerate().map(|(i, n)| NoteEvent { beat: i as f64, note: *n, velocity: 100, beats: 0.5 }).collect();
        let mut phases = Vec::new();
        render_with_progress(&m, &d, &events, 120.0, 0.1, &mut SlotCache::default(), |p| {
            if phases.last() != Some(&p.phase) {
                phases.push(p.phase.clone());
            }
            assert!(p.done < p.total.max(1));
        })
        .unwrap();
        assert_eq!(phases, ["Loading samples", "Rendering notes"]);
    }

    #[test]
    fn missing_slot_file_is_reported_not_fatal() {
        let d = tmp("missing");
        let m = multi();
        sine(&d.join("c4_loud.wav"), 440.0);
        let events = vec![NoteEvent { beat: 0.0, note: 60, velocity: 100, beats: 0.5 }, NoteEvent { beat: 0.5, note: 48, velocity: 100, beats: 0.5 }];
        let r = render(&m, &d, &events, 120.0, 0.1, &mut SlotCache::default()).unwrap();
        let bad = r.info.slots.iter().find(|s| s.sample == "c3_loud.wav").unwrap();
        assert!(bad.error.is_some());
        assert!(r.samples.iter().any(|s| s.abs() > 0.1), "the good note still plays");
    }

    #[test]
    fn forward_loop_sustains_a_held_note_past_the_sample_end() {
        let d = tmp("loop");
        let mut m = ElMulti::new("L");
        let mut slot = SampleSlot::new("s.wav");
        slot.loop_mode = Some(LoopMode::Forward);
        slot.loop_start = Some(4_800);
        slot.loop_end = Some(19_200);
        slot.loop_crossfade = Some(480);
        slot.keep_looping_on_release = Some(false);
        m.key_zones.push(KeyZone { pitch: 60, key_center: 60.0, velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![slot] }] });
        sine(&d.join("s.wav"), 440.0); // 0.5 s long
        let events = vec![NoteEvent { beat: 0.0, note: 60, velocity: 100, beats: 4.0 }]; // 2 s at 120
        let r = render(&m, &d, &events, 120.0, 0.05, &mut SlotCache::default()).unwrap();
        // Still sounding at 1.5 s, well past the 0.5 s sample.
        let at = 72_000 * 2;
        let level = r.samples[at..at + 4_800].iter().fold(0f32, |a, s| a.max(s.abs()));
        assert!(level > 0.1, "loop keeps the note alive: {level}");
        assert!(r.info.duration_secs > 2.0 && r.info.duration_secs < 2.7, "{}", r.info.duration_secs);

        // Without the loop the note dies after the 0.5 s sample.
        m.key_zones[0].velocity_layers[0].sample_slots[0].loop_mode = Some(LoopMode::Off);
        let r2 = render(&m, &d, &events, 120.0, 0.05, &mut SlotCache::default()).unwrap();
        assert!(r2.info.duration_secs < 0.7, "{}", r2.info.duration_secs);
    }

    #[test]
    fn a_held_note_on_one_slot_lasts_as_long_as_its_loop_allows() {
        let loaded = LoadedSlot { channels: 1, sample_rate: OUT_RATE, samples: vec![0.5; 24_000], frames: 24_000 };
        let mut slot = SampleSlot::new("s.wav");
        let out = render_held(&slot, &loaded, 2.0, 0.25, None);
        assert_eq!(out.len(), 24_000 * 2, "without a loop: the 0.5 s sample, stereo");
        slot.loop_mode = Some(LoopMode::Forward);
        slot.loop_start = Some(4_800);
        slot.loop_end = Some(19_200);
        let out = render_held(&slot, &loaded, 2.0, 0.25, None);
        assert_eq!(out.len(), (2 * 48_000 + 12_000) * 2, "held 2 s, then a 0.25 s release");
        assert!((out[2 * 90_000] - 0.5).abs() < 1e-3, "full level while held");
        assert!(out[out.len() - 2].abs() < 0.01, "faded out at the end");

        // With an envelope: silent through its delay, at its sustain level once decayed, its own release.
        slot.keep_looping_on_release = Some(true);
        let env = Envelope { delay: 0.1, attack: 0.1, hold: 0.0, decay: 0.2, sustain: 0.5, release: 1.0 };
        let out = render_held(&slot, &loaded, 2.0, 0.25, Some(env));
        assert_eq!(out.len(), 3 * 48_000 * 2, "held 2 s, then the envelope's 1 s release");
        assert_eq!(out[2 * 2_400], 0.0, "inside the delay");
        assert!((out[2 * 7_200] - 0.25).abs() < 1e-3, "half way up the attack: {}", out[2 * 7_200]);
        assert!((out[2 * 48_000] - 0.25).abs() < 1e-3, "sustain 0.5 of a 0.5 sample: {}", out[2 * 48_000]);
        assert!((out[2 * (96_000 + 24_000)] - 0.125).abs() < 1e-3, "half way down the release");
    }

    #[test]
    fn chords_are_limited_instead_of_clipping() {
        let d = tmp("limit");
        let m = multi();
        for z in ["c3", "c4", "c5"] {
            sine(&d.join(format!("{z}_loud.wav")), 440.0);
            sine(&d.join(format!("{z}_soft.wav")), 440.0);
        }
        let events: Vec<NoteEvent> = (0..6).map(|i| NoteEvent { beat: 0.0, note: 60, velocity: 127, beats: 1.0 + i as f64 * 0.01 }).collect();
        let r = render(&m, &d, &events, 120.0, 0.1, &mut SlotCache::default()).unwrap();
        assert!(r.info.limited);
        assert!(r.samples.iter().all(|s| s.abs() <= PEAK_TARGET + 1e-4));
    }

    #[test]
    fn the_loop_point_is_rendered_around_the_wrap() {
        // 1 s of a ramp: frame i = i / 48000, so where the buffer reads is plain to see.
        let frames = 48_000u64;
        let loaded = LoadedSlot { channels: 1, sample_rate: 48_000, samples: (0..frames).map(|i| i as f32 / frames as f32).collect(), frames };
        let mut slot = SampleSlot::new("ramp.wav");
        assert!(render_loop_point(&slot, &loaded, 0.2, 0.2, 0.3).is_none(), "no loop, no loop point");
        slot.loop_mode = Some(LoopMode::Forward);
        slot.loop_start = Some(24_000);
        slot.loop_end = Some(36_000);
        let p = render_loop_point(&slot, &loaded, 0.1, 0.1, 0.3).unwrap();
        assert_eq!(p.start_frame, 31_200, "0.1 s before the loop end");
        assert!((p.pre_secs - 0.1).abs() < 1e-3 && (p.post_secs - 0.1).abs() < 1e-3 && (p.gap_secs - 0.3).abs() < 1e-3, "{} {} {}", p.pre_secs, p.post_secs, p.gap_secs);
        assert_eq!(p.samples.len(), (4_800 + 4_800 + 14_400) * 2);
        // Just before the wrap: near the loop end; just after: near the loop start.
        let at = |i: usize| p.samples[i * 2];
        assert!((at(4_790) - 35_990.0 / 48_000.0).abs() < 1e-3, "{}", at(4_790));
        assert!((at(4_810) - 24_010.0 / 48_000.0).abs() < 1e-3, "{}", at(4_810));
        assert_eq!(at(0), 0.0, "faded in");
        assert!(p.samples[9_600 * 2..].iter().all(|x| *x == 0.0), "then silence");
        // A loop shorter than the time asked before its end: from its start.
        let short = render_loop_point(&slot, &loaded, 5.0, 0.1, 0.0).unwrap();
        assert_eq!(short.start_frame, 24_000);
    }
}
