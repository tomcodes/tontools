//! Tuning and level: the pitch a sample slot really plays at, so a key zone's key center can be set to it (the
//! `.elmulti` key center is a decimal: `51.12` = D#3 12 cents sharp). No FFT: a YIN-style difference function
//! over a few windows of the slot's body, searched only within half an octave of the key center (so an octave
//! error cannot happen), the median of the windows that found a clear period.

use serde::Serialize;

/// Windows analysed across the body of the slot.
const WINDOWS: usize = 9;
/// A window's period is kept when its normalised difference is under this (0 = perfectly periodic; a chorused
/// synth or a plucked note fading sits around 0.3-0.6, noise near 1).
const CLEAR: f64 = 0.6;
/// Windows agree when their pitch is within this of the median (cents).
const AGREE_CENTS: f64 = 15.0;
/// Searched around the key center, in semitones each way.
const SEARCH_SEMITONES: f64 = 6.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tuning {
    /// The pitch measured, as a MIDI note with decimals (the key center that would match it).
    pub pitch: f64,
    /// How far it is from the key center given, in cents (+ = sharp: the sample is higher than its key center).
    pub cents: f64,
    /// Share of the windows that found a clear period (0..1): low for a chord, noise or a sound that glides.
    pub clarity: f64,
}

/// The pitch of `samples` (interleaved, `channels`, `rate`) between `from` and `to` (frames, the trims), for a key
/// zone whose key center is `key_center`. `None` when no clear pitch is found (a chord, noise, a drum).
pub fn measure(samples: &[f32], channels: usize, rate: u32, from: u64, to: u64, key_center: f64) -> Option<Tuning> {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    let (from, to) = ((from as usize).min(frames), (to as usize).min(frames));
    let rate_f = rate.max(1) as f64;
    let hz = |midi: f64| 440.0 * 2f64.powf((midi - 69.0) / 12.0);
    let min_lag = (rate_f / hz(key_center + SEARCH_SEMITONES)).floor().max(2.0) as usize;
    let max_lag = (rate_f / hz(key_center - SEARCH_SEMITONES)).ceil() as usize;
    let win = (max_lag * 3).max(2048);
    // The body: after the attack (the first 10 %), before the end (the last 30 %, where a plucked note has
    // faded into its noise).
    let span = to.saturating_sub(from);
    let (a, b) = (from + span / 10, to - span * 3 / 10);
    if b < a + win + max_lag + 2 {
        return None;
    }
    let mono: Vec<f64> = (a..b).map(|i| samples[i * ch..(i + 1) * ch].iter().map(|x| *x as f64).sum::<f64>() / ch as f64).collect();
    let mut lags = Vec::new();
    for w in 0..WINDOWS {
        let start = (mono.len() - win - max_lag - 1) * w / (WINDOWS - 1).max(1);
        if let Some(lag) = period(&mono[start..start + win + max_lag + 1], win, min_lag, max_lag) {
            lags.push(lag);
        }
    }
    if lags.is_empty() {
        return None;
    }
    lags.sort_by(|x, y| x.total_cmp(y));
    let lag = lags[lags.len() / 2];
    // Clarity: the share of all the windows that found this same pitch.
    let agree = lags.iter().filter(|&&l| (1200.0 * (l / lag).log2()).abs() <= AGREE_CENTS).count();
    let clarity = agree as f64 / WINDOWS as f64;
    if clarity < 0.5 {
        return None;
    }
    let pitch = 69.0 + 12.0 * (rate_f / lag / 440.0).log2();
    Some(Tuning { pitch, cents: (pitch - key_center) * 100.0, clarity })
}

/// The period of `x` in frames (with decimals), its first `win` frames compared with themselves shifted by
/// `min_lag..=max_lag`: YIN's cumulative mean normalised difference, its deepest dip in that range if under
/// [`CLEAR`] (the search range is under an octave wide, so the deepest dip is the period), refined by a parabola. `None` when nothing is clearly periodic, or silence.
fn period(x: &[f64], win: usize, min_lag: usize, max_lag: usize) -> Option<f64> {
    let energy: f64 = x[..win].iter().map(|v| v * v).sum();
    if energy / (win as f64) < 1e-8 {
        return None;
    }
    let mut d = vec![0f64; max_lag + 2];
    for (lag, dl) in d.iter_mut().enumerate().skip(1) {
        let mut s = 0.0;
        for i in 0..win {
            let e = x[i] - x[i + lag.min(x.len() - 1 - i)];
            s += e * e;
        }
        *dl = s;
    }
    // Cumulative mean normalisation.
    let mut cmnd = vec![1f64; max_lag + 2];
    let mut running = 0.0;
    for lag in 1..=max_lag + 1 {
        running += d[lag];
        cmnd[lag] = if running > 0.0 { d[lag] * lag as f64 / running } else { 1.0 };
    }
    let lag = (min_lag.max(2)..=max_lag).min_by(|&p, &q| cmnd[p].total_cmp(&cmnd[q]))?;
    if cmnd[lag] >= CLEAR || lag == min_lag.max(2) || lag == max_lag {
        return None;
    }
    let (y0, y1, y2) = (cmnd[lag - 1], cmnd[lag], cmnd[lag + 1]);
    let den = y0 - 2.0 * y1 + y2;
    let shift = if den.abs() > 1e-12 { 0.5 * (y0 - y2) / den } else { 0.0 };
    Some(lag as f64 + shift.clamp(-0.5, 0.5))
}

/// How loud a sample slot plays: the level of its sounding part, so notes of one multi-sample can be compared.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Level {
    /// RMS of the 50 ms windows within 20 dB of the loudest, in dBFS: the level the note is heard at, its
    /// silences and fading tail left out.
    pub rms_db: f64,
    /// Highest sample, in dBFS.
    pub peak_db: f64,
}

/// The level of `samples` between `from` and `to` (frames). `None` for silence.
pub fn level(samples: &[f32], channels: usize, rate: u32, from: u64, to: u64) -> Option<Level> {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    let (from, to) = ((from as usize).min(frames), (to as usize).min(frames));
    if to <= from {
        return None;
    }
    let win = ((rate as f64 * 0.05) as usize).max(1);
    let mut peak = 0f32;
    let energies: Vec<f64> = (from..to)
        .step_by(win)
        .map(|s| {
            let e = (s + win).min(to);
            let mut sum = 0f64;
            for x in &samples[s * ch..e * ch] {
                peak = peak.max(x.abs());
                sum += (*x as f64) * (*x as f64);
            }
            sum / ((e - s) * ch) as f64
        })
        .collect();
    let loudest = energies.iter().cloned().fold(0f64, f64::max);
    if loudest < 1e-12 {
        return None;
    }
    let kept: Vec<f64> = energies.into_iter().filter(|&e| e >= loudest * 0.01).collect();
    let mean = kept.iter().sum::<f64>() / kept.len() as f64;
    Some(Level { rms_db: 10.0 * mean.log10(), peak_db: 20.0 * (peak as f64).log10() })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// `secs` of a stereo tone at `midi` (with decimals), three harmonics, a short attack.
    fn tone(midi: f64, secs: f64) -> Vec<f32> {
        let f = 440.0 * 2f64.powf((midi - 69.0) / 12.0);
        (0..(secs * RATE as f64) as usize)
            .flat_map(|i| {
                let t = i as f64 / RATE as f64;
                let w = (t * f * std::f64::consts::TAU).sin() * 0.5 + (t * 2.0 * f * std::f64::consts::TAU).sin() * 0.3 + (t * 3.0 * f * std::f64::consts::TAU).sin() * 0.15;
                let x = ((t / 0.02).min(1.0) * w * 0.7) as f32;
                [x, x * 0.8]
            })
            .collect()
    }

    #[test]
    fn measures_a_detuned_note_to_the_cent() {
        for (midi, kc) in [(51.12, 51.0), (35.9, 36.0), (72.0, 72.0), (24.07, 24.0)] {
            let s = tone(midi, 2.0);
            let frames = s.len() as u64 / 2;
            let t = measure(&s, 2, RATE, 0, frames, kc).expect("a pitch");
            assert!((t.pitch - midi).abs() < 0.02, "{midi}: {t:?}");
            assert!((t.cents - (midi - kc) * 100.0).abs() < 2.0, "{midi}: {t:?}");
            assert!(t.clarity > 0.9);
        }
    }

    #[test]
    fn stays_within_the_trims_and_refuses_noise_or_silence() {
        // C4 in the first half, G4 in the second: trimmed to the second half, G4 is found.
        let mut s = tone(60.0, 1.0);
        s.extend(tone(67.0, 1.0));
        let t = measure(&s, 2, RATE, RATE as u64, 2 * RATE as u64, 67.0).unwrap();
        assert!((t.pitch - 67.0).abs() < 0.02, "{t:?}");
        let mut seed = 3u32;
        let noise: Vec<f32> = (0..2 * RATE as usize)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
            })
            .collect();
        assert_eq!(measure(&noise, 1, RATE, 0, 2 * RATE as u64, 60.0), None, "noise");
        assert_eq!(measure(&vec![0.0; 2 * RATE as usize], 1, RATE, 0, 2 * RATE as u64, 60.0), None, "silence");
        assert_eq!(measure(&s, 2, RATE, 0, 1000, 60.0), None, "too short");
    }

    #[test]
    fn the_level_is_the_sounding_part_without_silences() {
        // 0.5 s of silence, 1 s of a full-scale sine (RMS -3 dB), 1 s at a tenth (-23 dB, under the 20 dB cut).
        let mut s = vec![0f32; RATE as usize / 2];
        s.extend((0..RATE as usize).map(|i| (i as f32 * 0.05).sin()));
        s.extend((0..RATE as usize).map(|i| (i as f32 * 0.05).sin() * 0.1));
        let l = level(&s, 1, RATE, 0, s.len() as u64).unwrap();
        assert!((l.rms_db + 3.0).abs() < 0.3, "{l:?}");
        assert!(l.peak_db.abs() < 0.1, "{l:?}");
        let quiet: Vec<f32> = s.iter().map(|x| x * 0.5).collect();
        let q = level(&quiet, 1, RATE, 0, quiet.len() as u64).unwrap();
        assert!((l.rms_db - q.rms_db - 6.02).abs() < 0.1, "6 dB softer: {q:?}");
        assert_eq!(level(&vec![0.0; 1000], 1, RATE, 0, 1000), None);
    }
}
