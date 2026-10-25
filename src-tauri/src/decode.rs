//! Audio decoding for auditioning any sample the Tonverk can load (WAV, AIFF, FLAC), through
//! `symphonia`. `hound` (see [`crate::wav`]) stays the reader and writer of the files Tontools
//! makes; this module only reads, and tolerates the odd chunk layouts hound refuses.

use std::fs::File;
use std::path::Path;

use serde::{Deserialize, Serialize};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// What a file's header says, without decoding it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioMeta {
    pub sample_rate: u32,
    pub channels: u16,
    /// `None` when the format does not tell (rare).
    pub bits_per_sample: Option<u32>,
    pub frames: Option<u64>,
}

/// A file decoded to interleaved `f32`.
pub struct Decoded {
    pub channels: u16,
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

fn open(path: &Path) -> Result<Box<dyn FormatReader>, String> {
    let file = File::open(path).map_err(|e| format!("cannot open: {e}"))?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    symphonia::default::get_probe()
        .probe(&hint, MediaSourceStream::new(Box::new(file), Default::default()), FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("not a readable audio file: {e}"))
}

pub fn meta(path: &Path) -> Result<AudioMeta, String> {
    let format = open(path)?;
    let track = format.default_track(TrackType::Audio).ok_or("no audio track")?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("no audio parameters")?;
    Ok(AudioMeta {
        sample_rate: params.sample_rate.ok_or("unknown sample rate")?,
        channels: params.channels.as_ref().map(|c| c.count() as u16).ok_or("unknown channel count")?,
        bits_per_sample: params.bits_per_sample,
        frames: track.num_frames,
    })
}

/// Decodes the whole file. A corrupt packet is skipped, as players do, rather than failing.
pub fn decode(path: &Path) -> Result<Decoded, String> {
    let mut samples: Vec<f32> = Vec::new();
    let (channels, sample_rate) = stream(path, |chunk| {
        samples.extend_from_slice(chunk);
        true
    })?;
    Ok(Decoded { channels, sample_rate, samples })
}

/// Decodes the file packet by packet, handing each block of interleaved samples to `on_chunk`,
/// which returns false to stop early. Returns the channel count and the sample rate.
pub fn stream(path: &Path, mut on_chunk: impl FnMut(&[f32]) -> bool) -> Result<(u16, u32), String> {
    let mut format = open(path)?;
    let track = format.default_track(TrackType::Audio).ok_or("no audio track")?;
    let track_id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("no audio parameters")?.clone();
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| format!("unsupported codec: {e}"))?;
    let mut sample_rate = params.sample_rate.unwrap_or(0);
    let mut channels = params.channels.as_ref().map(|c| c.count() as u16).unwrap_or(0);
    let mut chunk: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::ResetRequired) => break,
            Err(e) => return Err(format!("cannot read: {e}")),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                sample_rate = buf.spec().rate();
                channels = buf.spec().channels().count() as u16;
                buf.copy_to_vec_interleaved(&mut chunk);
                if !on_chunk(&chunk) {
                    break;
                }
            }
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("cannot decode: {e}")),
        }
    }
    if sample_rate == 0 || channels == 0 {
        return Err("no audio decoded".into());
    }
    Ok((channels, sample_rate))
}

/// Peak envelope built while decoding: `points` columns of (min, max) over all channels, for a
/// sound of `frames` frames (from its header). Columns not reached yet stay flat.
pub struct Peaks {
    channels: usize,
    frames: u64,
    seen: u64,
    /// (min, max) per column, over all channels.
    pub columns: Vec<[f32; 2]>,
    /// Peak level of the lows, mids and highs per column (mono mix), for the 3-band waveform.
    pub bands: Vec<[f32; 3]>,
    split: BandSplit,
}

impl Peaks {
    pub fn new(channels: u16, sample_rate: u32, frames: u64, points: usize) -> Self {
        let n = if frames == 0 { 0 } else { points };
        Self {
            channels: channels.max(1) as usize,
            frames: frames.max(1),
            seen: 0,
            columns: vec![[0.0, 0.0]; n],
            bands: vec![[0.0; 3]; n],
            split: BandSplit::new(sample_rate),
        }
    }

    /// Adds interleaved samples following the ones already added.
    pub fn add(&mut self, chunk: &[f32]) {
        let points = self.columns.len() as u64;
        if points == 0 {
            return;
        }
        for frame in chunk.chunks(self.channels) {
            let col = ((self.seen * points / self.frames).min(points - 1)) as usize;
            let c = &mut self.columns[col];
            for &v in frame {
                c[0] = c[0].min(v);
                c[1] = c[1].max(v);
            }
            let mono = frame.iter().sum::<f32>() / frame.len() as f32;
            let b = &mut self.bands[col];
            for (level, v) in b.iter_mut().zip(self.split.process(mono)) {
                *level = level.max(v.abs());
            }
            self.seen += 1;
        }
    }
}

/// Lows below 200 Hz, mids up to 2.5 kHz, highs above, as on a DJ player's 3-band waveform.
const LOW_MID_HZ: f32 = 200.0;
const MID_HIGH_HZ: f32 = 2_500.0;

/// Three-way crossover: 4th-order Linkwitz-Riley filters (two Butterworth biquads each).
struct BandSplit {
    low: [Biquad; 2],
    mid: [Biquad; 4],
    high: [Biquad; 2],
}

impl BandSplit {
    fn new(rate: u32) -> Self {
        let rate = rate.max(1) as f32;
        // Above Nyquist a band is empty: the cutoffs stay just under it so the filters remain stable.
        let (lo, hi) = (LOW_MID_HZ.min(rate * 0.45), MID_HIGH_HZ.min(rate * 0.45));
        let lp = |f| Biquad::new(rate, f, false);
        let hp = |f| Biquad::new(rate, f, true);
        Self { low: [lp(lo), lp(lo)], mid: [hp(lo), hp(lo), lp(hi), lp(hi)], high: [hp(hi), hp(hi)] }
    }

    fn process(&mut self, x: f32) -> [f32; 3] {
        let run = |filters: &mut [Biquad], x: f32| filters.iter_mut().fold(x, |v, f| f.process(v));
        [run(&mut self.low, x), run(&mut self.mid, x), run(&mut self.high, x)]
    }
}

/// Butterworth (Q = 1/√2) low- or high-pass biquad, from the RBJ cookbook, transposed direct form II.
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(rate: f32, freq: f32, high_pass: bool) -> Self {
        let w = std::f32::consts::TAU * freq / rate;
        let alpha = w.sin() / std::f32::consts::SQRT_2;
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        let b = if high_pass { [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0] } else { [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0] };
        Self { b: b.map(|v| v / a0), a: [-2.0 * cos / a0, (1.0 - alpha) / a0], z: [0.0; 2] }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Peak envelope and band levels of a decoded sound over `points` columns.
pub fn peaks(d: &Decoded, points: usize) -> Peaks {
    let frames = (d.samples.len() / d.channels.max(1) as usize) as u64;
    let mut p = Peaks::new(d.channels, d.sample_rate, frames, points);
    p.add(&d.samples);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav;

    #[test]
    fn decodes_a_wav_and_reads_its_header() {
        let d = std::env::temp_dir().join(format!("tontools-decode-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("s.wav");
        let samples: Vec<f32> = (0..4800).flat_map(|i| { let v = (i as f32 / 4800.0) - 0.5; [v, -v] }).collect();
        wav::write_24bit(&p, 48_000, 2, &samples).unwrap();
        let m = meta(&p).unwrap();
        assert_eq!((m.sample_rate, m.channels, m.bits_per_sample, m.frames), (48_000, 2, Some(24), Some(4800)));
        let dec = decode(&p).unwrap();
        assert_eq!((dec.channels, dec.sample_rate, dec.samples.len()), (2, 48_000, 9600));
        assert!((dec.samples[9598] - samples[9598]).abs() < 1e-5);
        let pk = peaks(&dec, 10).columns;
        assert_eq!(pk.len(), 10);
        assert!(pk[0][0] <= -0.45 && pk[0][1] >= 0.45, "both channels counted: {:?}", pk[0]);
        assert!(decode(&d.join("missing.wav")).is_err());
        std::fs::write(d.join("junk.wav"), b"not audio").unwrap();
        assert!(meta(&d.join("junk.wav")).is_err());
    }

    #[test]
    fn bands_split_lows_mids_and_highs() {
        let levels = |freq: f32| {
            let rate = 48_000u32;
            let samples: Vec<f32> = (0..rate).map(|i| 0.5 * (std::f32::consts::TAU * freq * i as f32 / rate as f32).sin()).collect();
            let d = Decoded { channels: 1, sample_rate: rate, samples };
            // The second half of the second: the filters have settled.
            peaks(&d, 10).bands[5..].iter().fold([0f32; 3], |acc, b| [acc[0].max(b[0]), acc[1].max(b[1]), acc[2].max(b[2])])
        };
        let [l, m, h] = levels(60.0);
        assert!(l > 0.45 && m < 0.15 && h < 0.01, "60 Hz: {l} {m} {h}");
        let [l, m, h] = levels(800.0);
        assert!(m > 0.4 && l < 0.1 && h < 0.1, "800 Hz: {l} {m} {h}");
        let [l, m, h] = levels(10_000.0);
        assert!(h > 0.45 && m < 0.15 && l < 0.01, "10 kHz: {l} {m} {h}");
    }
}
