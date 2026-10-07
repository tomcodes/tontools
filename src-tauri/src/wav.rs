//! WAV reading helpers (crate `hound`). Samples are returned as interleaved
//! f32 in -1..1 whatever the source bit depth.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use hound::{SampleFormat, WavReader, WavSpec};
use serde::{Deserialize, Serialize};

pub const REQUIRED_SAMPLE_RATE: u32 = 48_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WavInfo {
    pub path: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    /// Length in frames (samples per channel).
    pub frames: u64,
    pub duration_secs: f64,
}

pub struct WavFile {
    reader: WavReader<BufReader<File>>,
    pub spec: WavSpec,
    pub frames: u64,
}

impl WavFile {
    pub fn open(path: &Path) -> Result<Self, String> {
        let reader = WavReader::open(path).map_err(|e| format!("cannot open WAV {}: {e}", path.display()))?;
        let spec = reader.spec();
        let frames = reader.duration() as u64;
        Ok(Self { reader, spec, frames })
    }

    pub fn info(&self, path: &Path) -> WavInfo {
        WavInfo {
            path: path.display().to_string(),
            sample_rate: self.spec.sample_rate,
            channels: self.spec.channels,
            bits_per_sample: self.spec.bits_per_sample,
            frames: self.frames,
            duration_secs: self.frames as f64 / self.spec.sample_rate as f64,
        }
    }

    /// Rejects anything that is not 48 kHz with a user-facing message.
    pub fn require_48k(&self) -> Result<(), String> {
        if self.spec.sample_rate != REQUIRED_SAMPLE_RATE {
            return Err(format!(
                "This file is {} Hz. The render must be exported at 48 000 Hz (the plan and the Tonverk assume 48 kHz).",
                self.spec.sample_rate
            ));
        }
        Ok(())
    }

    /// Reads `len` frames starting at frame `start` as interleaved f32, clamped to the file.
    pub fn read_frames(&mut self, start: u64, len: u64) -> Result<Vec<f32>, String> {
        let start = start.min(self.frames);
        let len = len.min(self.frames - start);
        self.reader
            .seek(start as u32)
            .map_err(|e| format!("WAV seek: {e}"))?;
        let n = (len * self.spec.channels as u64) as usize;
        let mut out = Vec::with_capacity(n);
        match (self.spec.sample_format, self.spec.bits_per_sample) {
            (SampleFormat::Float, _) => {
                for s in self.reader.samples::<f32>().take(n) {
                    out.push(s.map_err(|e| format!("WAV read: {e}"))?);
                }
            }
            (SampleFormat::Int, bits) => {
                let scale = 1.0 / (1u64 << (bits - 1)) as f32;
                for s in self.reader.samples::<i32>().take(n) {
                    out.push(s.map_err(|e| format!("WAV read: {e}"))? as f32 * scale);
                }
            }
        }
        Ok(out)
    }

    /// Reads the whole file as interleaved f32 (for playback of short samples).
    pub fn read_all(&mut self) -> Result<Vec<f32>, String> {
        self.read_frames(0, self.frames)
    }
}

pub fn inspect(path: &Path) -> Result<WavInfo, String> {
    let f = WavFile::open(path)?;
    Ok(f.info(path))
}

/// Writes interleaved f32 frames as a 24-bit PCM WAV.
pub fn write_24bit(path: &Path, sample_rate: u32, channels: u16, samples: &[f32]) -> Result<(), String> {
    let spec = WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 24,
        sample_format: SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    const MAX: f32 = 8_388_607.0;
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * MAX).round() as i32;
        w.write_sample(v).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    w.finalize().map_err(|e| format!("cannot finalize {}: {e}", path.display()))
}
