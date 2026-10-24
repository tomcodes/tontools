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
    pub columns: Vec<[f32; 2]>,
}

impl Peaks {
    pub fn new(channels: u16, frames: u64, points: usize) -> Self {
        Self { channels: channels.max(1) as usize, frames: frames.max(1), seen: 0, columns: vec![[0.0, 0.0]; if frames == 0 { 0 } else { points }] }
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
            self.seen += 1;
        }
    }
}

/// Peak envelope of a decoded sound: `points` columns of (min, max) over all channels.
pub fn peaks(d: &Decoded, points: usize) -> Vec<[f32; 2]> {
    let frames = (d.samples.len() / d.channels.max(1) as usize) as u64;
    let mut p = Peaks::new(d.channels, frames, points);
    p.add(&d.samples);
    p.columns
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
        let pk = peaks(&dec, 10);
        assert_eq!(pk.len(), 10);
        assert!(pk[0][0] <= -0.45 && pk[0][1] >= 0.45, "both channels counted: {:?}", pk[0]);
        assert!(decode(&d.join("missing.wav")).is_err());
        std::fs::write(d.join("junk.wav"), b"not audio").unwrap();
        assert!(meta(&d.join("junk.wav")).is_err());
    }
}
