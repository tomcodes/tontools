//! Sample playback (crate `rodio`). The output stream lives on a dedicated thread because it
//! is not `Send`; commands arrive through a channel.
//!
//! The output stream is opened for the first sound and closed `STREAM_LINGER` after nothing plays
//! any more: holding an idle ALSA stream open for the whole session makes cpal spam
//! `alsa::poll() returned POLLERR` whenever the device is suspended or taken over (PipeWire, sleep,
//! headphones unplugged), and closing it at once makes the next sound lose its first milliseconds
//! while the device starts again. While something plays the stream stays open, so replacing a
//! sound is a crossfade on the same stream rather than a close/reopen gap.
//!
//! Short fades (auditioning one sample after another, Stop) run inside the source, sample by
//! sample (`Control::release`, `BufferSource::with_fade_in`): a volume ramp on the sink moves in
//! `FADE_STEP` stairs, and on a 25 ms fade each stair is heard as a click.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rodio::{OutputStream, OutputStreamHandle, Sink, Source};

use crate::wav::WavFile;

/// Interleaved samples a source plays: all in memory, or still being decoded while it plays.
#[derive(Clone)]
pub enum Samples {
    Ready(Arc<Vec<f32>>),
    Stream(Arc<StreamBuffer>),
}

impl From<Vec<f32>> for Samples {
    fn from(v: Vec<f32>) -> Self {
        Samples::Ready(Arc::new(v))
    }
}

impl Samples {
    /// Samples the sound holds, or will hold once decoded.
    pub fn len(&self) -> usize {
        match self {
            Samples::Ready(v) => v.len(),
            Samples::Stream(b) => b.len,
        }
    }

    fn get(&self, i: usize) -> Option<f32> {
        match self {
            Samples::Ready(v) => v.get(i).copied(),
            Samples::Stream(b) => b.get(i),
        }
    }

    /// Whether the first `end` samples can be played: false while the decoder has not got there.
    fn available(&self, end: usize) -> bool {
        match self {
            Samples::Ready(_) => true,
            Samples::Stream(b) => b.done.load(Ordering::Acquire) || b.filled.load(Ordering::Acquire) >= end,
        }
    }

    /// Samples there are, as far as is known: the decoded count once a stream is done (it may hold
    /// fewer than its header announced).
    fn known_len(&self) -> usize {
        match self {
            Samples::Ready(v) => v.len(),
            Samples::Stream(b) if b.done.load(Ordering::Acquire) => b.filled.load(Ordering::Acquire),
            Samples::Stream(b) => b.len,
        }
    }
}

/// A sound filled by a decoder thread while a source plays it: one writer, readers without a lock
/// (an `f32` per atomic, published by `filled`). Sized from the file's header; the memory comes in
/// blocks allocated by the writer as it gets there, so starting a long sound costs nothing.
pub struct StreamBuffer {
    len: usize,
    blocks: Vec<OnceLock<Box<[AtomicU32]>>>,
    filled: AtomicUsize,
    done: AtomicBool,
}

/// Samples per block of a `StreamBuffer`.
const STREAM_BLOCK: usize = 1 << 16;

impl StreamBuffer {
    pub fn new(samples: usize) -> Self {
        let blocks = (0..samples.div_ceil(STREAM_BLOCK)).map(|_| OnceLock::new()).collect();
        Self { len: samples, blocks, filled: AtomicUsize::new(0), done: AtomicBool::new(false) }
    }

    fn get(&self, i: usize) -> Option<f32> {
        if i >= self.filled.load(Ordering::Acquire) {
            return None;
        }
        self.blocks[i / STREAM_BLOCK].get().map(|b| f32::from_bits(b[i % STREAM_BLOCK].load(Ordering::Relaxed)))
    }

    /// Appends decoded samples (what does not fit is dropped). Single writer.
    pub fn push(&self, chunk: &[f32]) {
        let start = self.filled.load(Ordering::Relaxed);
        let n = chunk.len().min(self.len.saturating_sub(start));
        let (mut i, mut rest) = (start, &chunk[..n]);
        // Block by block: a chunk may straddle block edges.
        while !rest.is_empty() {
            let (b, off) = (i / STREAM_BLOCK, i % STREAM_BLOCK);
            let take = rest.len().min(STREAM_BLOCK - off);
            let block = self.blocks[b].get_or_init(|| (0..STREAM_BLOCK).map(|_| AtomicU32::new(0)).collect());
            for (slot, v) in block[off..off + take].iter().zip(&rest[..take]) {
                slot.store(v.to_bits(), Ordering::Relaxed);
            }
            i += take;
            rest = &rest[take..];
        }
        self.filled.store(start + n, Ordering::Release);
    }

    /// The decoder is over: the sound ends where it got to.
    pub fn finish(&self) {
        self.done.store(true, Ordering::Release);
    }
}

enum Cmd {
    Play(PathBuf),
    /// Interleaved samples rendered in memory: channels, sample rate, samples, repeat forever,
    /// start offset in seconds.
    PlayBuffer(u16, u32, Samples, bool, f64),
    /// Move the playhead of the sound being played to the offset (seconds). The samples are the
    /// fallback, started from there, when nothing plays any more.
    Seek(u16, u32, Samples, bool, f64),
    /// One sample to audition (browsing samples): channels, sample rate, samples, repeat forever.
    /// Switches quickly.
    Audition(u16, u32, Samples, bool),
    Stop,
    /// The instrument played from the keyboard (see `live.rs`): kept on its own sink next to the
    /// sound playing, until replaced or removed (`None`).
    Live(Option<crate::live::LiveSource>),
}

pub struct Player {
    tx: Mutex<Sender<Cmd>>,
    /// Master volume of the whole app (linear gain 0..1, `f32` bits), read by every source as it plays.
    master: Arc<AtomicU32>,
    /// Control of the sound currently playing, for `position()` without a round trip to the thread.
    current: Arc<Mutex<Option<Arc<Control>>>>,
}

/// How long the output stream stays open once nothing plays (see `Player::spawn`).
const STREAM_LINGER: Duration = Duration::from_secs(8);
/// How often the thread checks whether the current sample has finished, to close the stream.
const IDLE_POLL: Duration = Duration::from_millis(200);
/// Fade-in of a buffer started mid-way, against clicks.
const FADE: Duration = Duration::from_millis(40);
/// Switching sounds: the new one rises over `SWITCH_IN` while the old one lingers underneath and
/// fades over `SWITCH_OUT`, so the new instrument is heard on top of the old before it is gone.
const SWITCH_IN: Duration = Duration::from_millis(150);
const SWITCH_OUT: Duration = Duration::from_millis(900);
/// Auditioning one sample after another (Samples, the Slice grid): the new one starts at full
/// volume so its attack is heard as it is, the old one is cut short behind a fade just long
/// enough not to click.
const AUDITION_OUT: Duration = Duration::from_millis(25);
/// Fade-in of an auditioned sample: too short to soften an attack, enough to avoid a click when a
/// file does not start at zero.
const AUDITION_IN: Duration = Duration::from_millis(1);
/// Fade-out applied by Stop: long enough to be heard as a fade, not a cut.
const STOP_FADE: Duration = Duration::from_millis(300);
/// Moving the playhead inside the sound being played: a sample-accurate crossfade between the old
/// and the new position inside the same source, long enough to hide the splice, short enough not
/// to be heard as a fade.
const SEEK_FADE: Duration = Duration::from_millis(12);
/// Share of the distance to the master volume covered per sample.
const MASTER_SMOOTHING: f32 = 0.001;
/// Volume update period during fades.
const FADE_STEP: Duration = Duration::from_millis(10);

/// Shared handle on a `BufferSource`: the position it reports and the seeks it is asked for.
struct Control {
    rate: u32,
    frames: u64,
    /// Read at every wrap, so looping can be switched on or off while the sound plays.
    looped: AtomicBool,
    /// Frame being played (the new position during a seek crossfade).
    pos: AtomicU64,
    /// Frame to jump to, taken by the source on its next frame.
    seek_to: Mutex<Option<u64>>,
    /// Fade-out asked for, in frames (0 = none): the source ramps itself down to silence and ends.
    release: AtomicU64,
    finished: AtomicBool,
}

impl Control {
    fn position(&self) -> Option<f64> {
        if self.finished.load(Ordering::Relaxed) || self.frames == 0 {
            None
        } else {
            Some(self.pos.load(Ordering::Relaxed) as f64 / self.rate as f64)
        }
    }

    /// Fades the sound out over `secs` inside its source, sample by sample, then ends it.
    fn release(&self, secs: f64) {
        self.release.store(((secs * self.rate as f64) as u64).max(1), Ordering::Relaxed);
    }

    fn seek(&self, secs: f64) {
        if self.frames == 0 {
            return;
        }
        let frame = ((secs.max(0.0) * self.rate as f64) as u64).min(self.frames - 1);
        *self.seek_to.lock().unwrap() = Some(frame);
    }
}

/// A rodio source over an in-memory buffer that can jump to another position on request, hiding
/// the splice behind a short crossfade computed per sample: the old position keeps playing and
/// fades out while the new one fades in, inside one stream of samples. No sink is restarted, so
/// scrubbing the playhead stays clean.
struct BufferSource {
    samples: Samples,
    channels: u16,
    control: Arc<Control>,
    /// Frame being played at the new position.
    pos: u64,
    /// Channel index inside the current frame.
    ch: u16,
    /// Crossfade in progress: old position, frames left, total frames.
    fade: Option<(u64, u64, u64)>,
    fade_frames: u64,
    /// Master volume to follow (see [`Player::set_volume`]); `None` plays at full scale.
    master: Option<Arc<AtomicU32>>,
    /// Gain applied, moving smoothly towards the master volume so a slider move does not crackle.
    gain: f32,
    /// Fade-in from the first frame (frames left, total), see [`BufferSource::with_fade_in`].
    rise: Option<(u64, u64)>,
    /// Fade-out in progress after [`Control::release`] (frames left, total).
    fall: Option<(u64, u64)>,
    /// The decoder has not reached the current frame yet: silence, the playhead waits.
    stalled: bool,
}

impl BufferSource {
    fn new(samples: impl Into<Samples>, channels: u16, rate: u32, looped: bool, offset_secs: f64) -> (Self, Arc<Control>) {
        let samples = samples.into();
        let frames = (samples.len() / channels.max(1) as usize) as u64;
        let offset = if frames > 0 { ((offset_secs.max(0.0) * rate as f64) as u64) % frames } else { 0 };
        let control = Arc::new(Control { rate, frames, looped: AtomicBool::new(looped), pos: AtomicU64::new(offset), seek_to: Mutex::new(None), release: AtomicU64::new(0), finished: AtomicBool::new(frames == 0) });
        let fade_frames = (SEEK_FADE.as_secs_f64() * rate as f64) as u64;
        let fade_in = (FADE.as_secs_f64() * rate as f64) as u64;
        // Started mid-way: fade in from silence (the "old position" is silence here).
        let fade = if offset > 0 { Some((u64::MAX, fade_in, fade_in)) } else { None };
        (Self { samples, channels, control: control.clone(), pos: offset, ch: 0, fade, fade_frames, master: None, gain: 1.0, rise: None, fall: None, stalled: false }, control)
    }

    /// Starts from silence over `secs`: against the click of a file whose first sample is not zero.
    fn with_fade_in(mut self, secs: f64) -> Self {
        let n = ((secs * self.control.rate as f64) as u64).max(1);
        self.rise = Some((n, n));
        self
    }

    /// Follows the app's master volume, starting at its current value.
    fn with_master(mut self, master: Arc<AtomicU32>) -> Self {
        self.gain = f32::from_bits(master.load(Ordering::Relaxed));
        self.master = Some(master);
        self
    }

    fn sample_at(&self, frame: u64, ch: u16) -> f32 {
        if frame == u64::MAX {
            return 0.0;
        }
        self.samples.get((frame * self.channels as u64 + ch as u64) as usize).unwrap_or(0.0)
    }

    /// Frames there are, as far as is known (fewer than announced once a short stream is decoded).
    fn frames(&self) -> u64 {
        self.control.frames.min((self.samples.known_len() / self.channels.max(1) as usize) as u64)
    }

    /// Advances a frame index: wraps when looping, else returns `None` past the end.
    fn advance(&self, frame: u64) -> Option<u64> {
        if frame == u64::MAX {
            return Some(frame);
        }
        let next = frame + 1;
        if next < self.frames() {
            Some(next)
        } else if self.control.looped.load(Ordering::Relaxed) {
            Some(0)
        } else {
            None
        }
    }
}

impl Iterator for BufferSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.control.finished.load(Ordering::Relaxed) {
            return None;
        }
        if self.ch == 0 {
            let end = ((self.pos + 1) * self.channels as u64) as usize;
            self.stalled = !self.samples.available(end);
            if self.fall.is_none() {
                let n = self.control.release.load(Ordering::Relaxed);
                if n > 0 {
                    self.fall = Some((n, n));
                }
            }
            if let Some(target) = self.control.seek_to.lock().unwrap().take() {
                if target != self.pos {
                    // A seek during a seek: fade from the position being faded in, it is the loudest.
                    self.fade = Some((self.pos, self.fade_frames, self.fade_frames));
                    self.pos = target;
                    self.control.pos.store(target, Ordering::Relaxed);
                }
            }
        }
        if self.stalled {
            // Ahead of the decoder: silence for this frame, the playhead stays.
            self.ch = (self.ch + 1) % self.channels.max(1);
            return Some(0.0);
        }
        let new = self.sample_at(self.pos, self.ch);
        let out = match self.fade {
            Some((old, left, total)) if total > 0 => {
                let g = left as f32 / total as f32;
                self.sample_at(old, self.ch) * g + new * (1.0 - g)
            }
            _ => new,
        };
        let edges = self.rise.map_or(1.0, |(left, total)| 1.0 - left as f32 / total as f32) * self.fall.map_or(1.0, |(left, total)| left as f32 / total as f32);
        let out = out * edges;
        self.ch += 1;
        if self.ch >= self.channels {
            self.ch = 0;
            self.rise = self.rise.and_then(|(left, total)| (left > 1).then(|| (left - 1, total)));
            if let Some((left, total)) = self.fall {
                if left <= 1 {
                    self.control.finished.store(true, Ordering::Relaxed);
                }
                self.fall = Some((left.saturating_sub(1), total));
            }
            if let Some((old, left, total)) = self.fade {
                self.fade = if left <= 1 { None } else { Some((self.advance(old).unwrap_or(u64::MAX), left - 1, total)) };
            }
            match self.advance(self.pos) {
                Some(p) => {
                    self.pos = p;
                    self.control.pos.store(p, Ordering::Relaxed);
                }
                None => self.control.finished.store(true, Ordering::Relaxed),
            }
        }
        if let Some(master) = &self.master {
            // One-pole smoothing, about 20 ms at 48 kHz.
            self.gain += (f32::from_bits(master.load(Ordering::Relaxed)) - self.gain) * MASTER_SMOOTHING;
        }
        Some(out * self.gain)
    }
}

impl Source for BufferSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn sample_rate(&self) -> u32 {
        self.control.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// One sound playing on the shared output stream.
struct Playing {
    sink: Sink,
    control: Arc<Control>,
}

impl Playing {
    fn done(&self) -> bool {
        self.sink.empty() || self.control.finished.load(Ordering::Relaxed)
    }
}

/// Builds a sink on `handle` playing `samples` from `offset_secs`, forever when `looped`.
#[allow(clippy::too_many_arguments)]
fn start(handle: &OutputStreamHandle, master: &Arc<AtomicU32>, channels: u16, rate: u32, samples: Samples, looped: bool, offset_secs: f64, volume: f32, quick: bool) -> Result<Playing, String> {
    let sink = Sink::try_new(handle).map_err(|e| format!("cannot open audio sink: {e}"))?;
    sink.set_volume(volume);
    let (source, control) = BufferSource::new(samples, channels, rate, looped, offset_secs);
    let source = if quick && offset_secs <= 0.0 { source.with_fade_in(AUDITION_IN.as_secs_f64()) } else { source };
    sink.append(source.with_master(master.clone()));
    Ok(Playing { sink, control })
}

/// Fades `old` out inside its own source, sample by sample (a volume ramp on the sink moves in
/// `FADE_STEP` stairs, each heard as a click on a short fade), and lets its sink finish alone:
/// the audio thread does not wait.
fn release(old: Option<Playing>, length: Duration) {
    if let Some(p) = old {
        p.control.release(length.as_secs_f64());
        p.sink.detach();
    }
}

/// 0 → 1 over `length` (1 at once for a zero length).
fn ramp(t: Duration, length: Duration) -> f32 {
    if length.is_zero() {
        1.0
    } else {
        (t.as_secs_f32() / length.as_secs_f32()).min(1.0)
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
            n.sink.set_volume(ramp(t, fade_in));
        }
        if let Some(o) = &old {
            o.sink.set_volume(1.0 - ramp(t, fade_out));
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
        let current_control: Arc<Mutex<Option<Arc<Control>>>> = Arc::new(Mutex::new(None));
        let shared = current_control.clone();
        let master = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let master_for_thread = master.clone();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                // The stream is opened for the first sound and closed once nothing plays: an idle
                // ALSA stream held open for the session makes cpal spam POLLERR errors.
                // It lingers a few seconds after the last sound, though: reopening the device loses
                // the first milliseconds of the next sound (heard as a missing attack when browsing).
                let mut stream: Option<(OutputStream, OutputStreamHandle)> = None;
                let mut current: Option<Playing> = None;
                // The armed live instrument: it keeps the stream open while it is there.
                let mut live: Option<Sink> = None;
                // Since when nothing plays, while the stream is still open.
                let mut idle_since: Option<Instant> = None;
                loop {
                    let cmd = if stream.is_none() {
                        match rx.recv() {
                            Ok(c) => Some(c),
                            Err(_) => return,
                        }
                    } else {
                        match rx.recv_timeout(IDLE_POLL) {
                            Ok(c) => Some(c),
                            Err(RecvTimeoutError::Timeout) => {
                                if current.as_ref().is_some_and(|p| p.done()) {
                                    current = None;
                                    *shared.lock().unwrap() = None;
                                }
                                if current.is_none() && live.is_none() {
                                    let since = *idle_since.get_or_insert_with(Instant::now);
                                    if since.elapsed() >= STREAM_LINGER {
                                        stream = None;
                                        idle_since = None;
                                    }
                                }
                                None
                            }
                            Err(RecvTimeoutError::Disconnected) => return,
                        }
                    };
                    let Some(mut cmd) = cmd else { continue };
                    // A burst of commands (scrubbing the playhead) collapses to the last one; the
                    // live instrument is applied in order, never skipped.
                    let set_live = |c: Option<crate::live::LiveSource>, stream: &mut Option<(OutputStream, OutputStreamHandle)>, live: &mut Option<Sink>| {
                        if let Some(old) = live.take() {
                            old.stop();
                        }
                        let Some(src) = c else { return };
                        if stream.is_none() {
                            match OutputStream::try_default() {
                                Ok(s) => *stream = Some(s),
                                Err(e) => return eprintln!("tontools: no audio output device: {e}"),
                            }
                        }
                        match Sink::try_new(&stream.as_ref().unwrap().1) {
                            Ok(sink) => {
                                sink.append(src);
                                *live = Some(sink);
                            }
                            Err(e) => eprintln!("tontools: cannot open audio sink: {e}"),
                        }
                    };
                    if let Cmd::Live(src) = cmd {
                        set_live(src, &mut stream, &mut live);
                        idle_since = None;
                        continue;
                    }
                    while let Ok(next) = rx.try_recv() {
                        match next {
                            Cmd::Live(src) => set_live(src, &mut stream, &mut live),
                            other => cmd = other,
                        }
                    }
                    // `quick`: auditioning samples one after another (see AUDITION_OUT).
                    let (channels, rate, samples, looped, offset, quick) = match cmd {
                        Cmd::Live(_) => unreachable!("handled above"),
                        Cmd::Stop => {
                            *shared.lock().unwrap() = None;
                            release(current.take().filter(|p| !p.done()), STOP_FADE);
                            continue;
                        }
                        Cmd::Play(path) => match load(&path) {
                            Ok((ch, rate, samples)) => (ch, rate, Samples::from(samples), false, 0.0, true),
                            Err(e) => {
                                eprintln!("tontools: {e}");
                                continue;
                            }
                        },
                        Cmd::PlayBuffer(ch, rate, samples, looped, offset) => (ch, rate, samples, looped, offset, false),
                        Cmd::Audition(ch, rate, samples, looped) => (ch, rate, samples, looped, 0.0, true),
                        Cmd::Seek(ch, rate, samples, looped, offset) => match &current {
                            // Same sound still playing: jump inside it, no new sink.
                            Some(p) if !p.done() && p.control.rate == rate => {
                                p.control.looped.store(looped, Ordering::Relaxed);
                                p.control.seek(offset);
                                continue;
                            }
                            _ => (ch, rate, samples, looped, offset, false),
                        },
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
                    let old = current.take().filter(|p| !p.done());
                    let volume = if old.is_some() && !quick { 0.0 } else { 1.0 };
                    match start(handle, &master_for_thread, channels, rate, samples, looped, offset, volume, quick) {
                        Ok(p) => {
                            *shared.lock().unwrap() = Some(p.control.clone());
                            if old.is_some() {
                                if quick {
                                    release(old, AUDITION_OUT);
                                } else {
                                    crossfade(old, Some(&p), SWITCH_IN, SWITCH_OUT);
                                }
                            }
                            current = Some(p);
                            idle_since = None;
                        }
                        Err(e) => eprintln!("tontools: {e}"),
                    }
                }
            })
            .expect("spawn audio thread");
        Self { tx: Mutex::new(tx), master, current: current_control }
    }

    pub fn play(&self, path: &Path) {
        let _ = self.tx.lock().unwrap().send(Cmd::Play(path.to_path_buf()));
    }

    /// Plays an in-memory buffer from `offset_secs`, forever when `looped` (until the next command).
    pub fn play_buffer(&self, channels: u16, sample_rate: u32, samples: Vec<f32>, looped: bool, offset_secs: f64) {
        let _ = self.tx.lock().unwrap().send(Cmd::PlayBuffer(channels, sample_rate, samples.into(), looped, offset_secs));
    }

    /// Plays one sample to audition from its start: replaces the sound playing almost at once.
    /// The samples may still be decoding ([`Samples::Stream`]): playback starts at once.
    pub fn audition(&self, channels: u16, sample_rate: u32, samples: impl Into<Samples>, looped: bool) {
        let _ = self.tx.lock().unwrap().send(Cmd::Audition(channels, sample_rate, samples.into(), looped));
    }

    /// Switches looping of the sound playing on or off, without restarting it. A sound that has
    /// already ended stays ended.
    pub fn set_looped(&self, looped: bool) {
        if let Some(c) = self.current.lock().unwrap().as_ref() {
            c.looped.store(looped, Ordering::Relaxed);
        }
    }

    /// Moves the playhead of the sound being played to `offset_secs` with a sample-accurate
    /// crossfade; when nothing plays, starts `samples` from there instead.
    pub fn seek_buffer(&self, channels: u16, sample_rate: u32, samples: impl Into<Samples>, looped: bool, offset_secs: f64) {
        let _ = self.tx.lock().unwrap().send(Cmd::Seek(channels, sample_rate, samples.into(), looped, offset_secs));
    }

    /// Position in seconds inside the buffer being played, `None` when nothing plays. Read from
    /// the source itself, so it answers at once even while the audio thread crossfades.
    pub fn position(&self) -> Option<f64> {
        self.current.lock().unwrap().as_ref().and_then(|c| c.position())
    }

    pub fn stop(&self) {
        let _ = self.tx.lock().unwrap().send(Cmd::Stop);
    }

    /// Arms an instrument played live from the keyboard (replacing the previous one), or removes it.
    pub fn set_live(&self, source: Option<crate::live::LiveSource>) {
        let _ = self.tx.lock().unwrap().send(Cmd::Live(source));
    }

    /// The master volume, for a live source to follow.
    pub fn master(&self) -> Arc<AtomicU32> {
        self.master.clone()
    }

    /// Master volume of the whole app, a linear gain clamped to 0..1. Applies at once to what plays.
    pub fn set_volume(&self, gain: f32) {
        let g = if gain.is_finite() { gain.clamp(0.0, 1.0) } else { 1.0 };
        self.master.store(g.to_bits(), Ordering::Relaxed);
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

    fn ramp(frames: usize) -> Vec<f32> {
        // Stereo, left = frame index, right = negative frame index, easy to read back.
        (0..frames).flat_map(|f| [f as f32, -(f as f32)]).collect()
    }

    #[test]
    fn follows_the_master_volume_smoothly() {
        let master = Arc::new(AtomicU32::new(0.5f32.to_bits()));
        let (src, _) = BufferSource::new(vec![1.0; 48_000], 1, 48_000, false, 0.0);
        let mut src = src.with_master(master.clone());
        assert!((src.next().unwrap() - 0.5).abs() < 1e-3, "starts at the current volume");
        master.store(0.0f32.to_bits(), Ordering::Relaxed);
        let next = src.next().unwrap();
        assert!(next > 0.49, "no jump: {next}");
        let later: Vec<f32> = src.by_ref().take(10_000).collect();
        assert!(*later.last().unwrap() < 0.001, "reaches silence within ~20 ms × 10: {}", later.last().unwrap());
    }

    #[test]
    fn a_stream_plays_while_it_is_decoded_and_ends_where_the_decoder_stopped() {
        let buf = Arc::new(StreamBuffer::new(10)); // the header announced 10 frames
        let (mut src, control) = BufferSource::new(Samples::Stream(buf.clone()), 1, 10, false, 0.0);
        assert_eq!(src.next(), Some(0.0), "nothing decoded yet: silence");
        assert_eq!(control.pos.load(Ordering::Relaxed), 0, "the playhead waits");
        buf.push(&[1.0, 2.0, 3.0]);
        let got: Vec<f32> = src.by_ref().take(4).collect();
        assert_eq!(got, [1.0, 2.0, 3.0, 0.0], "plays what is there, then waits again");
        buf.push(&[4.0]);
        buf.finish(); // only 4 frames in the end
        let rest: Vec<f32> = src.collect();
        assert_eq!(rest, [4.0], "ends after the last decoded frame, not at the announced 10");
    }

    #[test]
    fn a_stream_buffer_spans_its_blocks() {
        let n = STREAM_BLOCK * 2 + 10;
        let buf = StreamBuffer::new(n);
        let data: Vec<f32> = (0..n + 5).map(|i| i as f32).collect();
        buf.push(&data[..STREAM_BLOCK - 3]);
        buf.push(&data[STREAM_BLOCK - 3..]); // straddles two block edges, and overflows by 5
        assert_eq!(buf.get(STREAM_BLOCK - 1), Some((STREAM_BLOCK - 1) as f32));
        assert_eq!(buf.get(STREAM_BLOCK), Some(STREAM_BLOCK as f32));
        assert_eq!(buf.get(n - 1), Some((n - 1) as f32));
        assert_eq!(buf.get(n), None, "what does not fit is dropped");
    }

    #[test]
    fn looping_can_be_switched_while_playing() {
        let (mut src, control) = BufferSource::new(vec![1.0, 2.0, 3.0], 1, 10, false, 0.0);
        assert_eq!(src.next(), Some(1.0));
        control.looped.store(true, Ordering::Relaxed);
        let wrapped: Vec<f32> = src.by_ref().take(4).collect();
        assert_eq!(wrapped, [2.0, 3.0, 1.0, 2.0], "wraps once looping is on");
        control.looped.store(false, Ordering::Relaxed);
        let rest: Vec<f32> = src.collect();
        assert_eq!(rest, [3.0], "plays to the end and stops once it is off");
    }

    #[test]
    fn releases_and_fades_in_sample_by_sample() {
        let (src, control) = BufferSource::new(vec![1.0; 2_000], 1, 1_000, false, 0.0);
        let mut src = src.with_fade_in(0.004); // 4 frames
        let head: Vec<f32> = src.by_ref().take(5).collect();
        assert_eq!(head, [0.0, 0.25, 0.5, 0.75, 1.0], "a ramp from silence, one step per frame");
        control.release(0.010); // 10 frames
        let tail: Vec<f32> = src.by_ref().collect();
        assert_eq!(tail.len(), 10, "ends once the fade-out is over");
        assert!(tail.windows(2).all(|w| w[1] < w[0] && w[0] - w[1] < 0.11), "no step bigger than a frame's share: {tail:?}");
        assert!(control.finished.load(Ordering::Relaxed));
    }

    #[test]
    fn ramps_over_their_length_and_a_zero_length_is_immediate() {
        assert_eq!(super::ramp(Duration::ZERO, Duration::ZERO), 1.0, "audition: the new sample at full volume at once");
        assert_eq!(super::ramp(Duration::from_millis(10), Duration::from_millis(40)), 0.25);
        assert_eq!(super::ramp(Duration::from_millis(80), Duration::from_millis(40)), 1.0);
        assert!(AUDITION_OUT < SWITCH_OUT / 10, "auditioning switches far faster than the preview");
    }

    #[test]
    fn plays_from_the_offset_with_a_fade_in_and_stops_at_the_end() {
        let (mut src, control) = BufferSource::new(ramp(1000), 2, 48_000, false, 100.0 / 48_000.0);
        assert_eq!(src.next(), Some(0.0), "starts silent at the offset");
        let fade = (FADE.as_secs_f64() * 48_000.0) as usize; // 1920 frames > the 900 left
        let _ = src.next();
        let (l, r) = (src.next().unwrap(), src.next().unwrap());
        assert!((l - 101.0 / fade as f32).abs() < 1e-3, "frame 101 at gain 1/{fade}: {l}");
        assert_eq!(r, -l);
        let rest: Vec<f32> = src.by_ref().collect();
        assert_eq!(rest.len(), (1000 - 102) * 2);
        assert!(control.finished.load(Ordering::Relaxed));
        assert_eq!(control.position(), None);
    }

    #[test]
    fn loops_and_reports_its_position() {
        let (mut src, control) = BufferSource::new(ramp(10), 2, 10, true, 0.0);
        let first: Vec<f32> = src.by_ref().take(24).collect();
        assert_eq!(first[20], 0.0, "wrapped to frame 0 after 10 frames");
        assert_eq!(first[22], 1.0);
        assert_eq!(control.position(), Some(0.2));
    }

    #[test]
    fn seek_crossfades_between_the_two_positions() {
        let (mut src, control) = BufferSource::new(ramp(10_000), 2, 48_000, false, 0.0);
        let _: Vec<f32> = src.by_ref().take(200).collect(); // at frame 100
        control.seek(5000.0 / 48_000.0);
        let fade = src.fade_frames as f32; // 576 frames at 12 ms
        let l0 = src.next().unwrap();
        assert!((l0 - 100.0).abs() < 1e-3, "first frame of the fade is still the old position: {l0}");
        let _ = src.next();
        let l1 = src.next().unwrap();
        let g = (fade - 1.0) / fade;
        assert!((l1 - (101.0 * g + 5001.0 * (1.0 - g))).abs() < 1e-2, "{l1}");
        assert_eq!(control.position(), Some(5001.0 / 48_000.0));
        // Finish the frame, then 576 more frames: 578 frames after the seek the fade is over.
        let _: Vec<f32> = src.by_ref().take((fade as usize) * 2 + 1).collect();
        let l = src.next().unwrap();
        assert!((l - (5000.0 + fade + 2.0)).abs() < 1e-3, "after the fade only the new position plays: {l}");
        assert!(src.fade.is_none());
    }
}
