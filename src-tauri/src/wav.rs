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

/// A RIFF chunk read whole: id and content (without the pad byte).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub id: [u8; 4],
    pub data: Vec<u8>,
}

/// Chunks a rewrite of the audio makes stale or rebuilds itself.
const NOT_METADATA: &[&[u8; 4]] = &[b"fmt ", b"data", b"fact", b"JUNK", b"junk", b"PAD ", b"FLLR", b"ds64"];

/// The metadata chunks of a WAV file (`smpl`, `cue `, `acid`, `LIST`, `bext`, `inst`…), in file
/// order: every chunk but the format, the audio and padding. The audio is skipped, not read.
pub fn metadata_chunks(path: &Path) -> Result<Vec<Chunk>, String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).map_err(|e| format!("cannot open: {e}"))?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut head = [0u8; 12];
    f.read_exact(&mut head).map_err(|e| format!("cannot read: {e}"))?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut out = Vec::new();
    let mut pos = 12u64;
    while pos + 8 <= len {
        f.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 8];
        f.read_exact(&mut h).map_err(|e| format!("cannot read: {e}"))?;
        let id: [u8; 4] = h[0..4].try_into().unwrap();
        let size = u32::from_le_bytes(h[4..8].try_into().unwrap()) as u64;
        if pos + 8 + size > len {
            break; // truncated last chunk: keep what came before
        }
        if !NOT_METADATA.contains(&&id) {
            let mut data = vec![0u8; size as usize];
            f.read_exact(&mut data).map_err(|e| format!("cannot read: {e}"))?;
            out.push(Chunk { id, data });
        }
        pos += 8 + size + (size & 1);
    }
    Ok(out)
}

/// Appends chunks at the end of a WAV file (pad bytes included) and fixes the RIFF size.
pub fn append_chunks(path: &Path, chunks: &[Chunk]) -> Result<(), String> {
    use std::io::{Seek, SeekFrom, Write};
    if chunks.is_empty() {
        return Ok(());
    }
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(|e| format!("cannot open: {e}"))?;
    let mut len = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    if len & 1 == 1 {
        bytes.push(0); // the pad byte the last chunk is owed
    }
    for c in chunks {
        bytes.extend_from_slice(&c.id);
        bytes.extend_from_slice(&(c.data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&c.data);
        if c.data.len() & 1 == 1 {
            bytes.push(0);
        }
    }
    f.write_all(&bytes).map_err(|e| format!("cannot write: {e}"))?;
    len += bytes.len() as u64;
    let riff = u32::try_from(len - 8).map_err(|_| "file too big for RIFF".to_string())?;
    f.seek(SeekFrom::Start(4)).map_err(|e| e.to_string())?;
    f.write_all(&riff.to_le_bytes()).map_err(|e| format!("cannot write: {e}"))
}

/// Format read from the RIFF header alone, without hound. Hound (3.x) fails on files whose
/// chunks have an odd size without the pad byte being accounted for (seen on `inst` chunks of
/// commercial libraries), so the health check uses this lighter, more tolerant walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WavFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
}

pub fn peek_format(path: &Path) -> Result<WavFormat, String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(|e| format!("cannot open: {e}"))?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) => return Err(format!("cannot read: {e}")),
        }
    }
    let b = &buf[..n];
    if b.len() < 12 || &b[0..4] != b"RIFF" && &b[0..4] != b"RF64" || &b[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut pos = 12;
    while pos + 8 <= b.len() {
        let id = &b[pos..pos + 4];
        let size = u32::from_le_bytes(b[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if id == b"fmt " {
            if pos + 8 + 16 > b.len() {
                return Err("truncated fmt chunk".into());
            }
            let c = &b[pos + 8..];
            return Ok(WavFormat {
                channels: u16::from_le_bytes([c[2], c[3]]),
                sample_rate: u32::from_le_bytes([c[4], c[5], c[6], c[7]]),
                bits_per_sample: u16::from_le_bytes([c[14], c[15]]),
            });
        }
        pos += 8 + size + (size & 1);
    }
    Err("no fmt chunk in the first 64 kB".into())
}
