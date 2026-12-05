//! Find Loop: a sustain loop for a sample slot (Edit), so a held note can last longer than the
//! sample and renders can use shorter notes.
//!
//! The search works on the part of the sample where the note is held:
//! - the level is measured every 10 ms (RMS over the channels) and smoothed over 300 ms (a sound that swells
//!   and ebbs is judged on its overall level); the held part starts once the level first comes within
//!   [`MAX_DROP_DB`] of the sound's typical level (the median where it sounds, not its peak: a swell in
//!   the middle must not move the start to it), plus 100 ms for the attack to settle, and ends at the last
//!   moment it still is (after that, the release); a held part whose last fifth is [`FADE_DB`] softer than
//!   its first is a note fading (a piano, a pluck): no loop;
//! - the loop end is one of the rising zero crossings (of the channels' mean) in the last 30 % of the
//!   held part ([`END_CANDIDATES`] of them, evenly spread), the loop start one of the rising zero
//!   crossings at least the shortest loop asked for (Edit's "Shortest loop", never under [`MIN_LOOP_SECS`]),
//!   or a quarter of the held part, before it; when the held part is too short for that, the longest loop
//!   it allows;
//! - a pair is scored by how much the waveform around the start differs from the waveform around the
//!   end ([`WINDOW`] frames, every channel: 0 = identical, 1 = unrelated), plus how much their levels
//!   differ (50 ms RMS, log ratio): the jump at the loop point is what clicks or thumps. The lowest
//!   score wins, the longer loop on a tie;
//! - with `timbre` (optional, Edit's "Match the timbre"), the brightness heard before the end and after
//!   the start is compared too (over 0.1, 0.35 and 1 s each side, [`TIMBRE_SECS`], log ratio, [`Timbre`]): a pad that goes from
//!   dark to bright would otherwise get a loop whose two ends sound different, clean at the loop point
//!   but jumping in colour every time round;
//! - a crossfade is added when the match is not near perfect, longer as the match gets worse (10 to
//!   100 ms, at most a quarter of the loop and the frames available before its start, which the
//!   crossfade reads, as `sampler::SlotPlayer` plays it). When the timbres still differ (a sound that
//!   keeps evolving, where no two points sound alike), it is a long one instead (0.5 to 3 s, longer as the timbres differ more, at most a
//!   third of the loop), so the colour blends from one end into the other.
//!
//! No loop is offered for a sound without a held part of at least [`MIN_HELD_SECS`]: a one-shot, a
//! drum, silence, or a sound that fades while held (a piano, a pluck), whose loop would repeat its attack.

use serde::{Deserialize, Serialize};

/// Shortest loop, in seconds (shorter loops buzz), whatever the shortest loop asked for.
pub const MIN_LOOP_SECS: f64 = 0.1;
/// A held part whose last fifth is this much softer than its first (dB) is a note fading, not held.
const FADE_DB: f32 = 6.0;
/// The level the held part is judged on is smoothed over this (seconds).
const SMOOTH_SECS: f64 = 0.3;
/// The held part lasts while the level stays within this of its start.
pub const MAX_DROP_DB: f64 = 3.0;
/// Shortest held part a loop is looked for in.
pub const MIN_HELD_SECS: f64 = 0.4;
/// Loop ends tried.
const END_CANDIDATES: usize = 24;
/// Loop starts tried per end, at most.
const START_CANDIDATES: usize = 2000;
/// Frames compared around the start and the end (about 5 ms).
const WINDOW: usize = 256;
/// Stretches (seconds) whose brightness is compared on each side of the loop point: the moment itself, and
/// the passages it joins, as the ear hears colour.
pub const TIMBRE_SECS: [f64; 3] = [0.1, 0.35, 1.0];
/// A brightness difference (log ratio) from which the timbre is heard to change at the loop point.
const TIMBRE_HEARD: f64 = 0.05;

/// Where the high frequencies start for [`Timbre`] (Hz), as the high band of Samples' waveforms.
const TIMBRE_HIGH_HZ: f64 = 2500.0;

/// The brightness of a sample through time, without an FFT: the energy above [`TIMBRE_HIGH_HZ`] (two
/// one-pole high-pass filters in a row, 12 dB per octave) over the whole energy. Kept as running sums of
/// the channels' mean, so any stretch is measured at once.
pub struct Timbre {
    energy: Vec<f64>,
    high: Vec<f64>,
}

impl Timbre {
    pub fn new(samples: &[f32], ch: usize, rate: u32) -> Self {
        let ch = ch.max(1);
        let frames = samples.len() / ch;
        let (mut energy, mut high) = (Vec::with_capacity(frames + 1), Vec::with_capacity(frames + 1));
        energy.push(0.0);
        high.push(0.0);
        let a = (-std::f64::consts::TAU * TIMBRE_HIGH_HZ / rate.max(1) as f64).exp();
        let (mut x1, mut y1, mut x2, mut y2) = (0f64, 0f64, 0f64, 0f64);
        for i in 0..frames {
            let m = samples[i * ch..(i + 1) * ch].iter().map(|x| *x as f64).sum::<f64>() / ch as f64;
            let h1 = a * (y1 + m - x1);
            (x1, y1) = (m, h1);
            let h2 = a * (y2 + h1 - x2);
            (x2, y2) = (h1, h2);
            energy.push(energy[i] + m * m);
            high.push(high[i] + h2 * h2);
        }
        Timbre { energy, high }
    }

    /// Brightness of the frames `a..b` (the high frequencies' share of the level, as an amplitude ratio),
    /// or `None` when they are too quiet to tell.
    fn of(&self, a: usize, b: usize) -> Option<f64> {
        let e = self.energy[b] - self.energy[a];
        let h = self.high[b] - self.high[a];
        (b > a && e / (b - a) as f64 > 1e-8).then(|| (h / e).sqrt())
    }

    /// How differently what is heard before `e` and after `s` sounds (log ratio of their brightness,
    /// 0 = alike): the mean over [`TIMBRE_SECS`], each side, so both the instant around the loop point and the
    /// colour of the passages it joins count (a dark ending looping back onto a start that brightens a few
    /// hundred ms later still jumps).
    pub fn gap(&self, s: usize, e: usize, rate: u32) -> f64 {
        let one = |win: usize| {
            let before = self.of(e.saturating_sub(win).max(s), e);
            let after = self.of(s, (s + win).min(e));
            match (before, after) {
                (Some(x), Some(y)) if x > 1e-12 && y > 1e-12 => (x / y).ln().abs(),
                _ => 0.0,
            }
        };
        TIMBRE_SECS.iter().map(|secs| one(((rate as f64 * secs) as usize).max(1))).sum::<f64>() / TIMBRE_SECS.len() as f64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopQuality {
    Good,
    Fair,
    Poor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoopSuggestion {
    pub loop_start: u64,
    pub loop_end: u64,
    pub loop_crossfade: u64,
    /// How much the two sides of the loop point differ: 0 = identical.
    pub mismatch: f64,
    pub quality: LoopQuality,
}

/// A loop for `samples` (interleaved, `channels`, `rate`) between `trim_start` and `trim_end` (frames;
/// `None` = the whole sample), or `None` when the sound has no held part. `timbre`: the two ends must
/// also sound alike (brightness), with a long crossfade when they cannot. `min_loop_secs`: the shortest loop
/// wanted (a short loop is heard repeating); when the held part is too short for it, the longest it allows.
#[allow(clippy::too_many_arguments)]
pub fn suggest_loop(
    samples: &[f32],
    channels: usize,
    rate: u32,
    trim_start: Option<u64>,
    trim_end: Option<u64>,
    timbre: bool,
    min_loop_secs: f64,
) -> Option<LoopSuggestion> {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    let lo = (trim_start.unwrap_or(0) as usize).min(frames);
    let hi = trim_end.map(|t| t as usize).unwrap_or(frames).min(frames);
    let rate_f = rate.max(1) as f64;
    let secs = |s: f64| (s * rate_f) as usize;
    if hi <= lo + secs(MIN_LOOP_SECS) * 2 {
        return None;
    }

    // Level every 10 ms.
    let hop = secs(0.01).max(1);
    let env: Vec<f32> = (lo..hi)
        .step_by(hop)
        .map(|s| {
            let e = (s + hop).min(hi);
            let sum: f64 = samples[s * ch..e * ch].iter().map(|x| (*x as f64) * (*x as f64)).sum();
            (sum / ((e - s) * ch).max(1) as f64).sqrt() as f32
        })
        .collect();
    // Smoothed over [`SMOOTH_SECS`], so a sound that swells and ebbs (strings, a pad with movement) is
    // judged on its overall level, not cut short by one of its dips or measured from one of its peaks.
    let smooth = ((SMOOTH_SECS / 0.01) as usize).max(1);
    let env: Vec<f32> = (0..env.len())
        .map(|i| {
            let (from, to) = (i.saturating_sub(smooth / 2), (i + smooth / 2 + 1).min(env.len()));
            env[from..to].iter().sum::<f32>() / (to - from) as f32
        })
        .collect();
    let max = env.iter().cloned().fold(0f32, f32::max);
    if max < 1e-4 {
        return None;
    }
    // The held part is judged against the sound's typical level (the median of where it sounds, down to
    // 20 dB under its peak), not its peak: a swell in the middle must not push the start of the held part
    // to it. It starts once the level first comes within MAX_DROP_DB of that (plus 100 ms for the attack
    // to settle) and ends at the last moment it still is (after that, the release).
    let mut sounding: Vec<f32> = env.iter().copied().filter(|&e| e >= max * 0.1).collect();
    sounding.sort_by(|x, y| x.total_cmp(y));
    let body = sounding[sounding.len() / 2];
    let floor = body * 10f32.powf(-(MAX_DROP_DB as f32) / 20.0);
    let first = env.iter().position(|&e| e >= floor)?;
    let last = env.iter().rposition(|&e| e >= floor)?;
    let a = lo + first * hop + secs(0.1);
    let b = (lo + (last + 1) * hop).min(hi);
    if b < a + secs(MIN_HELD_SECS) {
        return None;
    }
    // A note that fades while held (a piano, a pluck): its level falls steadily across the held part, and a
    // loop would freeze one moment of the fade.
    let (fa, fb) = ((a - lo) / hop, ((b - lo) / hop).min(env.len()));
    let fifth = ((fb - fa) / 5).max(1);
    let avg = |r: &[f32]| r.iter().sum::<f32>() / r.len().max(1) as f32;
    let (early, late) = (avg(&env[fa..(fa + fifth).min(fb)]), avg(&env[fb.saturating_sub(fifth).max(fa)..fb]));
    if late < early * 10f32.powf(-FADE_DB / 20.0) {
        return None;
    }
    // The loop end is taken in the last 30 % of the held part, so a loop is at most that far from its start:
    // a shortest loop longer than the held part allows becomes the longest it allows.
    let end_from = b - (b - a) * 3 / 10;
    let min_len = secs(MIN_LOOP_SECS.max(min_loop_secs)).max((b - a) / 4).min(end_from - a);

    // Rising zero crossings of the channels' mean, away from the edges the windows read.
    let mean = |i: usize| samples[i * ch..(i + 1) * ch].iter().sum::<f32>() / ch as f32;
    let half = WINDOW / 2;
    let crossings: Vec<usize> = (a.max(lo + half + 1)..b.min(hi.saturating_sub(half)))
        .filter(|&i| mean(i - 1) < 0.0 && mean(i) >= 0.0)
        .collect();
    let ends: Vec<usize> = spread(crossings.iter().copied().filter(|&i| i >= end_from).collect(), END_CANDIDATES);

    let level_win = secs(0.05).max(1);
    let colour = timbre.then(|| Timbre::new(samples, ch, rate));
    let mut best: Option<(f64, usize, usize)> = None;
    for &e in &ends {
        let starts = spread(crossings.iter().copied().filter(|&s| s + min_len <= e).collect(), START_CANDIDATES);
        let re = rms_before(samples, ch, lo, e, level_win);
        for s in starts {
            let rs = rms_before(samples, ch, lo, s, level_win);
            let level = if rs > 1e-9 && re > 1e-9 { (rs / re).ln().abs() } else { 1.0 };
            let gap = colour.as_ref().map_or(0.0, |t| t.gap(s, e, rate));
            let score = waveform_diff(samples, ch, s, e) + 0.5 * level + gap;
            let better = match best {
                None => true,
                Some((bs, bstart, bend)) => score < bs - 1e-9 || ((score - bs).abs() <= 1e-9 && e - s > bend - bstart),
            };
            if better {
                best = Some((score, s, e));
            }
        }
    }
    let (score, s, e) = best?;
    let gap = colour.as_ref().map_or(0.0, |t| t.gap(s, e, rate));
    let crossfade = if gap >= TIMBRE_HEARD {
        // The colour changes across the loop point: blend it over a long stretch.
        let want = (rate_f * (0.5 + 20.0 * gap).min(3.0)) as usize;
        want.min((e - s) / 3).min(s - lo)
    } else if score < 0.02 {
        0
    } else {
        let want = (rate_f * (0.01 + 0.25 * score).min(0.1)) as usize;
        want.min((e - s) / 4).min(s - lo)
    };
    Some(LoopSuggestion { loop_start: s as u64, loop_end: e as u64, loop_crossfade: crossfade as u64, mismatch: score, quality: quality_of(score) })
}

fn quality_of(score: f64) -> LoopQuality {
    if score < 0.05 {
        LoopQuality::Good
    } else if score < 0.25 {
        LoopQuality::Fair
    } else {
        LoopQuality::Poor
    }
}

/// How much the [`WINDOW`] frames around `s` differ from those around `e` (0 = identical, 1 = unrelated).
fn waveform_diff(samples: &[f32], ch: usize, s: usize, e: usize) -> f64 {
    let half = WINDOW / 2;
    let (mut num, mut den) = (0f64, 0f64);
    for k in 0..WINDOW {
        let (x, y) = ((s - half + k) * ch, (e - half + k) * ch);
        for c in 0..ch {
            let (p, q) = (samples[x + c] as f64, samples[y + c] as f64);
            num += (p - q) * (p - q);
            den += p * p + q * q;
        }
    }
    num / (den + 1e-12)
}

/// RMS level of the `win` frames before `i` (not before `lo`).
fn rms_before(samples: &[f32], ch: usize, lo: usize, i: usize, win: usize) -> f64 {
    let s = i.saturating_sub(win).max(lo);
    let sum: f64 = samples[s * ch..i * ch].iter().map(|x| (*x as f64) * (*x as f64)).sum();
    (sum / ((i - s) * ch).max(1) as f64).sqrt()
}

/// The loop `start..end` (with `crossfade`) of another sample of the same note carried over to this one
/// (Edit's "Apply this loop to every layer"): both points moved onto the nearest rising zero crossing within
/// 3 ms, kept inside the trims, the crossfade shortened to fit, and the match scored as [`suggest_loop`]
/// does (`timbre`: brightness included). `None` when the loop does not fit in this sample.
#[allow(clippy::too_many_arguments)]
pub fn fit_loop(samples: &[f32], channels: usize, rate: u32, trim_start: Option<u64>, trim_end: Option<u64>, start: u64, end: u64, crossfade: u64, timbre: bool) -> Option<LoopSuggestion> {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    let lo = (trim_start.unwrap_or(0) as usize).min(frames);
    let hi = trim_end.map(|t| t as usize).unwrap_or(frames).min(frames);
    let half = WINDOW / 2;
    let (first, last) = (lo + half + 1, hi.saturating_sub(half));
    if last <= first {
        return None;
    }
    let mean = |i: usize| samples[i * ch..(i + 1) * ch].iter().sum::<f32>();
    let radius = (rate as f64 * 0.003) as usize;
    let snap = |f: usize| {
        let f = f.clamp(first, last);
        (f.saturating_sub(radius).max(first)..=(f + radius).min(last))
            .filter(|&i| mean(i - 1) < 0.0 && mean(i) >= 0.0)
            .min_by_key(|&i| i.abs_diff(f))
            .unwrap_or(f)
    };
    let (s, e) = (snap(start as usize), snap(end as usize));
    if e < s + 64 {
        return None;
    }
    let level_win = ((rate as f64 * 0.05) as usize).max(1);
    let (rs, re) = (rms_before(samples, ch, lo, s, level_win), rms_before(samples, ch, lo, e, level_win));
    let level = if rs > 1e-9 && re > 1e-9 { (rs / re).ln().abs() } else { 1.0 };
    let gap = if timbre { Timbre::new(samples, ch, rate).gap(s, e, rate) } else { 0.0 };
    let score = waveform_diff(samples, ch, s, e) + 0.5 * level + gap;
    let xf = (crossfade as usize).min(e - s).min(s - lo);
    Some(LoopSuggestion { loop_start: s as u64, loop_end: e as u64, loop_crossfade: xf as u64, mismatch: score, quality: quality_of(score) })
}

/// At most `n` of `items`, evenly spread (all of them when there are fewer).
fn spread(items: Vec<usize>, n: usize) -> Vec<usize> {
    if items.len() <= n {
        return items;
    }
    (0..n).map(|k| items[k * (items.len() - 1) / (n - 1).max(1)]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elmulti::{LoopMode, SampleSlot};
    use crate::sampler::{LoadedSlot, SlotPlayer};

    const RATE: u32 = 48_000;

    /// Stereo: a 220 Hz tone with a harmonic, 50 ms attack, held until `held` s, then a 0.5 s release.
    fn held_tone(held: f64) -> Vec<f32> {
        let total = ((held + 0.5) * RATE as f64) as usize;
        let mut out = Vec::with_capacity(total * 2);
        for i in 0..total {
            let t = i as f64 / RATE as f64;
            let env = if t < 0.05 { t / 0.05 } else if t < held { 1.0 } else { (1.0 - (t - held) / 0.5).max(0.0) };
            let w = (t * 220.0 * std::f64::consts::TAU).sin() * 0.6 + (t * 440.0 * std::f64::consts::TAU).sin() * 0.2;
            let x = (env * w * 0.8) as f32;
            out.push(x);
            out.push(x * 0.7);
        }
        out
    }

    #[test]
    fn a_held_tone_gets_a_clean_loop_inside_its_held_part() {
        let samples = held_tone(2.0);
        let s = suggest_loop(&samples, 2, RATE, None, None, false, 0.0).expect("a loop");
        assert_eq!(s.quality, LoopQuality::Good, "{s:?}");
        assert!(s.loop_start >= (0.1 * RATE as f64) as u64, "after the attack: {s:?}");
        assert!(s.loop_end <= 2 * RATE as u64, "before the release: {s:?}");
        assert!(s.loop_end - s.loop_start >= (MIN_LOOP_SECS * RATE as f64) as u64);

        // Played through the loop for 5 s: no jump bigger than the tone itself makes.
        let frames = samples.len() as u64 / 2;
        let loaded = LoadedSlot { channels: 2, sample_rate: RATE, samples, frames };
        let mut slot = SampleSlot::new("t.wav");
        slot.loop_mode = Some(LoopMode::Forward);
        slot.loop_start = Some(s.loop_start);
        slot.loop_end = Some(s.loop_end);
        slot.loop_crossfade = Some(s.loop_crossfade);
        let mut p = SlotPlayer::new(&slot, &loaded, 60, 60.0);
        let mut prev = 0f32;
        let mut worst = 0f32;
        for _ in 0..5 * RATE {
            let (l, _) = p.next(&loaded, true).expect("still playing while held");
            worst = worst.max((l - prev).abs());
            prev = l;
        }
        // Steepest slope of the tone: 0.8 × (0.6 × 2π·220 + 0.2 × 2π·440) / 48000 ≈ 0.031 per frame.
        assert!(worst < 0.045, "a click at the loop point: {worst}");
    }

    #[test]
    fn a_loop_carried_over_to_another_layer_lands_on_its_zero_crossings() {
        let loud = held_tone(2.0);
        let soft: Vec<f32> = loud.iter().map(|x| x * 0.3).collect();
        let s = suggest_loop(&loud, 2, RATE, None, None, false, 0.0).unwrap();
        let fit = fit_loop(&soft, 2, RATE, None, None, s.loop_start + 40, s.loop_end - 30, 480, false).expect("fits");
        assert!(fit.loop_start.abs_diff(s.loop_start) <= 1 && fit.loop_end.abs_diff(s.loop_end) <= 1, "back on the crossings: {fit:?} vs {s:?}");
        assert_eq!(fit.quality, LoopQuality::Good);
        assert_eq!(fit.loop_crossfade, 480);
        assert_eq!(fit_loop(&soft[..2_000], 2, RATE, None, None, s.loop_start, s.loop_end, 0, false), None, "a sample too short for the loop");
    }

    #[test]
    fn stays_inside_the_trims() {
        let samples = held_tone(3.0);
        let (ts, te) = (RATE as u64, 2 * RATE as u64);
        let s = suggest_loop(&samples, 2, RATE, Some(ts), Some(te), false, 0.0).expect("a loop");
        assert!(s.loop_start >= ts && s.loop_end <= te, "{s:?}");
        assert!(s.loop_start - s.loop_crossfade >= ts, "the crossfade reads inside the trims");
    }

    #[test]
    fn noise_is_a_poor_loop_and_a_hit_or_silence_none() {
        let mut seed = 7u32;
        let noise: Vec<f32> = (0..2 * RATE as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * 0.5
            })
            .collect();
        let s = suggest_loop(&noise, 1, RATE, None, None, false, 0.0).expect("noise is held");
        assert_ne!(s.quality, LoopQuality::Good, "{s:?}");
        assert!(s.loop_crossfade > 0, "a poor match gets a crossfade");

        let hit: Vec<f32> = (0..RATE as usize).map(|i| (-(i as f32) / 600.0).exp() * ((i as f32) * 0.3).sin()).collect();
        assert_eq!(suggest_loop(&hit, 1, RATE, None, None, false, 0.0), None, "a drum hit has no held part");
        // A piano-like note: 3 s fading by 9 dB per second.
        let piano: Vec<f32> = (0..3 * RATE as usize)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                10f32.powf(-9.0 * t / 20.0) * (t * 220.0 * std::f32::consts::TAU).sin() * 0.8
            })
            .collect();
        assert_eq!(suggest_loop(&piano, 1, RATE, None, None, false, 0.0), None, "a note that fades while held");
        assert_eq!(suggest_loop(&vec![0.0; RATE as usize], 1, RATE, None, None, false, 0.0), None, "silence");
        assert_eq!(suggest_loop(&noise[..1000], 1, RATE, None, None, false, 0.0), None, "too short");
    }

    /// Stereo, constant level, a 220 Hz tone whose 1760 Hz harmonic weighs `bright(t)` (0..1) of its power:
    /// dark at 0, bright at 1. 0.05 s attack, held until `held` s.
    fn evolving(held: f64, bright: impl Fn(f64) -> f64) -> Vec<f32> {
        let total = (held * RATE as f64) as usize;
        let mut out = Vec::with_capacity(total * 2);
        for i in 0..total {
            let t = i as f64 / RATE as f64;
            let env = (t / 0.05).min(1.0);
            let k = bright(t).clamp(0.0, 1.0) * 0.5;
            let (a, b) = ((0.36 * (1.0 - k)).sqrt(), (0.36 * k).sqrt());
            let w = (t * 220.0 * std::f64::consts::TAU).sin() * a + (t * 1760.0 * std::f64::consts::TAU).sin() * b;
            let x = (env * w) as f32;
            out.push(x);
            out.push(x);
        }
        out
    }

    #[test]
    fn with_timbre_the_two_ends_sound_alike() {
        // Dark → bright → dark every 2 s.
        let samples = evolving(8.0, |t| 0.5 - 0.5 * (t * std::f64::consts::PI).cos());
        let s = suggest_loop(&samples, 2, RATE, None, None, true, 0.0).expect("a loop");
        let t = Timbre::new(&samples, 2, RATE);
        let gap = t.gap(s.loop_start as usize, s.loop_end as usize, RATE);
        assert!(gap < TIMBRE_HEARD, "the ends differ in colour: {gap} {s:?}");
        let o = suggest_loop(&samples, 2, RATE, None, None, false, 0.0).expect("a loop");
        let old = t.gap(o.loop_start as usize, o.loop_end as usize, RATE);
        assert!(old >= TIMBRE_HEARD, "without timbre the ends differ (the case this is for): {old} {o:?}");
    }

    #[test]
    fn a_sound_that_keeps_brightening_gets_a_long_crossfade_with_timbre_only() {
        let samples = evolving(8.0, |t| t / 8.0);
        let with = suggest_loop(&samples, 2, RATE, None, None, true, 0.0).expect("a loop");
        assert!(with.loop_crossfade >= RATE as u64 / 2, "a long blend: {with:?}");
        assert!(with.loop_crossfade <= (with.loop_end - with.loop_start) / 3, "{with:?}");
        assert!(with.loop_start - with.loop_crossfade > 0);
        let without = suggest_loop(&samples, 2, RATE, None, None, false, 0.0).expect("a loop");
        assert!(without.loop_crossfade <= RATE as u64 / 10, "{without:?}");
        assert!(fit_loop(&samples, 2, RATE, None, None, with.loop_start, with.loop_end, 0, true).unwrap().mismatch
            > fit_loop(&samples, 2, RATE, None, None, with.loop_start, with.loop_end, 0, false).unwrap().mismatch, "fit_loop scores the timbre too");
    }

    /// 10 s of a 220 Hz tone: 0.5 s attack, a swell 6 dB louder from 6 to 7 s, held to the end.
    fn swelling() -> Vec<f32> {
        (0..10 * RATE as usize)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                let swell = if (6.0..7.0).contains(&t) { 1.0 + (std::f64::consts::PI * (t - 6.0)).sin() } else { 1.0 };
                ((t / 0.5).min(1.0) * 0.25 * swell * (t * 220.0 * std::f64::consts::TAU).sin()) as f32
            })
            .collect()
    }

    #[test]
    fn a_swell_does_not_shorten_the_held_part_and_the_shortest_loop_is_kept() {
        let samples = swelling();
        let r = RATE as u64;
        let s = suggest_loop(&samples, 1, RATE, None, None, false, 2.0).expect("a loop");
        assert!(s.loop_start < 6 * r, "the held part starts after the attack, not at the swell: {s:?}");
        assert!(s.loop_end - s.loop_start >= 2 * r, "at least the shortest loop: {s:?}");
        let long = suggest_loop(&samples, 1, RATE, None, None, false, 30.0).expect("still a loop");
        assert!(long.loop_end - long.loop_start >= 5 * r, "the longest the held part allows: {long:?}");
    }
}
