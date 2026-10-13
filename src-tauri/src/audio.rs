//! Sample playback (crate `rodio`). The output stream lives on a dedicated thread because it
//! is not `Send`; commands arrive through a channel.
//!
//! The output stream is opened for the first sound and closed once nothing plays any more: holding
//! an idle ALSA stream open for the whole session makes cpal spam `alsa::poll() returned POLLERR`
//! whenever the device is suspended or taken over (PipeWire, sleep, headphones unplugged). While
//! something plays the stream stays open, so replacing a sound is a crossfade on the same stream
//! rather than a close/reopen gap.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rodio::buffer::SamplesBuffer;
use rodio::{OutputStream, OutputStreamHandle, Sink, Source};

use crate::wav::WavFile;

enum Cmd {
    Play(PathBuf),
    /// Interleaved samples rendered in memory: channels, sample rate, samples, repeat forever,
    /// start offset in seconds.
    PlayBuffer(u16, u32, Vec<f32>, bool, f64),
    Stop,
    /// Replies with the playback position of the current buffer, `None` when nothing plays.
    Position(Sender<Option<f64>>),
}

pub struct Player {
    tx: Mutex<Sender<Cmd>>,
}

/// How often the thread checks whether the current sample has finished, to close the stream.
const IDLE_POLL: Duration = Duration::from_millis(200);
/// Fade-in of a buffer started mid-way, against clicks.
const FADE: Duration = Duration::from_millis(40);
/// Switching sounds: the new one rises over `SWITCH_IN` while the old one lingers underneath and
/// fades over `SWITCH_OUT`, so the new instrument is heard on top of the old before it is gone.
const SWITCH_IN: Duration = Duration::from_millis(150);
const SWITCH_OUT: Duration = Duration::from_millis(900);
/// Fade-out applied by Stop: long enough to be heard as a fade, not a cut.
const STOP_FADE: Duration = Duration::from_millis(300);
/// Volume update period during fades.
const FADE_STEP: Duration = Duration::from_millis(10);

/// One sound playing on the shared output stream.
struct Playing {
    sink: Sink,
    started: Instant,
    /// Length of the buffer, to fold the position of a looped playback.
    duration_secs: f64,
    /// Where playback started inside the buffer.
    offset_secs: f64,
}

impl Playing {
    /// Position inside the buffer. Wall clock based: rodio's own position restarts with every
    /// queued source, which breaks on the loop boundary.
    fn position_secs(&self) -> f64 {
        let played = self.started.elapsed().as_secs_f64() + self.offset_secs;
        if self.duration_secs > 0.0 { played % self.duration_secs } else { 0.0 }
    }
}

/// Builds a sink on `handle` playing `samples` from `offset_secs`, forever when `looped`.
fn start(handle: &OutputStreamHandle, channels: u16, rate: u32, samples: Vec<f32>, looped: bool, offset_secs: f64, volume: f32) -> Result<Playing, String> {
    let sink = Sink::try_new(handle).map_err(|e| format!("cannot open audio sink: {e}"))?;
    sink.set_volume(volume);
    let frames = samples.len() / channels as usize;
    let duration_secs = frames as f64 / rate as f64;
    let offset_secs = if duration_secs > 0.0 { offset_secs.max(0.0) % duration_secs } else { 0.0 };
    let skip = ((offset_secs * rate as f64) as usize).min(frames) * channels as usize;
    // The rest of the buffer from the offset, then (when looping) the whole buffer forever.
    let mut tail = samples[skip..].to_vec();
    if skip > 0 {
        fade_in(&mut tail, channels, rate);
    }
    sink.append(SamplesBuffer::new(channels, rate, tail));
    if looped {
        sink.append(SamplesBuffer::new(channels, rate, samples).repeat_infinite());
    }
    Ok(Playing { sink, started: Instant::now(), duration_secs, offset_secs })
}

/// Linear fade-in over [`FADE`] on the first frames of an interleaved buffer.
fn fade_in(samples: &mut [f32], channels: u16, rate: u32) {
    let frames = ((FADE.as_secs_f64() * rate as f64) as usize).min(samples.len() / channels as usize);
    for f in 0..frames {
        let g = f as f32 / frames as f32;
        for c in 0..channels as usize {
            samples[f * channels as usize + c] *= g;
        }
    }
}

/// Ramps `new` up over `fade_in` and `old` down over `fade_out`, both playing meanwhile, then
/// stops `old`. Blocks the audio thread for the longer of the two.
fn crossfade(old: Option<Playing>, new: Option<&Playing>, fade_in: Duration, fade_out: Duration) {
    let total = fade_in.max(fade_out);
    let started = Instant::now();
    loop {
        let t = started.elapsed();
        if let Some(n) = new {
            n.sink.set_volume((t.as_secs_f32() / fade_in.as_secs_f32()).min(1.0));
        }
        if let Some(o) = &old {
            o.sink.set_volume((1.0 - t.as_secs_f32() / fade_out.as_secs_f32()).max(0.0));
        }
        if t >= total {
            break;
        }
        std::thread::sleep(FADE_STEP.min(total - t));
    }
    if let Some(o) = old {
        o.sink.stop();
    }
}

impl Player {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                // The stream is opened for the first sound and closed once nothing plays: an idle
                // ALSA stream held open for the session makes cpal spam POLLERR errors.
                let mut stream: Option<(OutputStream, OutputStreamHandle)> = None;
                let mut current: Option<Playing> = None;
                loop {
                    let cmd = match &current {
                        None => match rx.recv() {
                            Ok(c) => Some(c),
                            Err(_) => return,
                        },
                        Some(p) => match rx.recv_timeout(IDLE_POLL) {
                            Ok(c) => Some(c),
                            Err(RecvTimeoutError::Timeout) => {
                                if p.sink.empty() {
                                    current = None;
                                    stream = None;
                                }
                                None
                            }
                            Err(RecvTimeoutError::Disconnected) => return,
                        },
                    };
                    let Some(cmd) = cmd else { continue };
                    let (channels, rate, samples, looped, offset) = match cmd {
                        Cmd::Position(reply) => {
                            let pos = current.as_ref().filter(|p| !p.sink.empty()).map(|p| p.position_secs());
                            let _ = reply.send(pos);
                            continue;
                        }
                        Cmd::Stop => {
                            crossfade(current.take().filter(|p| !p.sink.empty()), None, Duration::ZERO, STOP_FADE);
                            continue;
                        }
                        Cmd::Play(path) => match load(&path) {
                            Ok((ch, rate, samples)) => (ch, rate, samples, false, 0.0),
                            Err(e) => {
                                eprintln!("tontools: {e}");
                                continue;
                            }
                        },
                        Cmd::PlayBuffer(ch, rate, samples, looped, offset) => (ch, rate, samples, looped, offset),
                    };
                    if stream.is_none() {
                        match OutputStream::try_default() {
                            Ok(s) => stream = Some(s),
                            Err(e) => {
                                eprintln!("tontools: no audio output device: {e}");
                                continue;
                            }
                        }
                    }
                    let handle = &stream.as_ref().unwrap().1;
                    let old = current.take().filter(|p| !p.sink.empty());
                    let volume = if old.is_some() { 0.0 } else { 1.0 };
                    match start(handle, channels, rate, samples, looped, offset, volume) {
                        Ok(p) => {
                            if old.is_some() {
                                crossfade(old, Some(&p), SWITCH_IN, SWITCH_OUT);
                            }
                            current = Some(p);
                        }
                        Err(e) => eprintln!("tontools: {e}"),
                    }
                }
            })
            .expect("spawn audio thread");
        Self { tx: Mutex::new(tx) }
    }

    pub fn play(&self, path: &Path) {
        let _ = self.tx.lock().unwrap().send(Cmd::Play(path.to_path_buf()));
    }

    /// Plays an in-memory buffer from `offset_secs`, forever when `looped` (until the next command).
    pub fn play_buffer(&self, channels: u16, sample_rate: u32, samples: Vec<f32>, looped: bool, offset_secs: f64) {
        let _ = self.tx.lock().unwrap().send(Cmd::PlayBuffer(channels, sample_rate, samples, looped, offset_secs));
    }

    /// Position in seconds inside the buffer being played, `None` when nothing plays.
    pub fn position(&self) -> Option<f64> {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx.lock().unwrap().send(Cmd::Position(reply_tx)).ok()?;
        reply_rx.recv_timeout(Duration::from_millis(500)).ok().flatten()
    }

    pub fn stop(&self) {
        let _ = self.tx.lock().unwrap().send(Cmd::Stop);
    }
}

fn load(path: &Path) -> Result<(u16, u32, Vec<f32>), String> {
    let mut wav = WavFile::open(path)?;
    let samples = wav.read_all()?;
    Ok((wav.spec.channels, wav.spec.sample_rate, samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_in_ramps_the_first_40_ms_only() {
        let mut buf = vec![1.0f32; 48_000 * 2]; // 1 s stereo
        fade_in(&mut buf, 2, 48_000);
        let frames = 1920; // 40 ms at 48 kHz
        assert_eq!(buf[0], 0.0);
        assert!(buf[(frames / 2) * 2] > 0.45 && buf[(frames / 2) * 2] < 0.55);
        assert_eq!(buf[frames * 2], 1.0);
        assert_eq!(buf[1], buf[0], "both channels ramp together");
        let mut short = vec![1.0f32; 10];
        fade_in(&mut short, 1, 48_000);
        assert_eq!(short[9], 0.9, "buffers shorter than the fade ramp over their length");
    }
}
