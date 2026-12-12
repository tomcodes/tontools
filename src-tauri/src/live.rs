//! Live playing: a multi-sample played note by note from the computer keyboard (Samples tool, on a
//! preset), like Ableton Live's computer MIDI keyboard.
//!
//! The armed instrument gets its own audio output ([`Output`]), apart from the `Player`: a cpal
//! stream opened on a dedicated thread with a small fixed buffer ([`BUFFER_FRAMES`]), rendering
//! [`LiveSource`] at the device's own rate. rodio 0.20 opens its streams with the device's default
//! buffer, measured at ~3700 frames per callback on PipeWire, which added ~75 ms between a key and
//! its sound. Note-on / note-off events arrive through a channel and are read every
//! [`EVENT_EVERY`] frames. Voices use the offline sampler's [`SlotPlayer`] (same zone / layer choice,
//! transposition, trims and loops), with a short attack against clicks and a linear release. Every
//! slot is decoded when the instrument is armed: nothing is read from disk on the audio thread.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::cpal::{self, BufferSize, SampleFormat};

use crate::elmulti::ElMulti;
use crate::sampler::{self, LoadedSlot, SlotPlayer};

/// How often (in output frames) the source reads the events sent to it: ~0.7 ms at 48 kHz.
const EVENT_EVERY: u32 = 32;
/// Output buffer asked of the device, in frames (~5 ms at 48 kHz); the default buffer is used when
/// the device refuses it.
const BUFFER_FRAMES: u32 = 256;
/// Voices playing at once at most; a new note beyond it takes the place of the oldest.
const MAX_VOICES: usize = 32;
/// Attack of every note, against the click of a sample not starting at zero.
const ATTACK_SECS: f64 = 0.002;
/// Fade of a note after its key is released.
pub const RELEASE_SECS: f64 = 0.4;
/// Fade of a voice taken over by a newer one (voice limit).
const STEAL_SECS: f64 = 0.01;
/// Share of the distance to the master volume covered per frame (as in `audio::BufferSource`).
const MASTER_SMOOTHING: f32 = 0.001;
/// Peak level the limiter holds the mix to: chords add up, the level comes down instead of the
/// waveform being clipped.
const LIMIT: f32 = 0.9;
/// How fast the limiter pulls the level down (the attack of a chord) and lets it back up.
const LIMIT_ATTACK_SECS: f64 = 0.001;
const LIMIT_RELEASE_SECS: f64 = 0.2;
/// Safety after the limiter, for what its 1 ms attack lets through: bent smoothly above this level.
const SOFT_KNEE: f32 = 0.95;

/// How a MIDI keyboard's velocity sets a note's level, as the Tonverk's VELOCITY TO VOL (manual 11.4.1),
/// on top of the velocity layer it picks. The device's exact curves are undocumented: these are
/// powers of velocity / 127 on the amplitude.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VelocityCurve {
    /// Every note at full level.
    Off,
    /// Bigger steps between soft notes (square root).
    Log,
    /// Level in proportion to velocity.
    #[default]
    Lin,
    /// Bigger steps between hard notes (square).
    Exp,
}

impl VelocityCurve {
    /// Amplitude of a note played at `velocity` (1..127).
    pub fn gain(self, velocity: u8) -> f32 {
        let v = velocity.min(127) as f32 / 127.0;
        match self {
            Self::Off => 1.0,
            Self::Log => v.sqrt(),
            Self::Lin => v,
            Self::Exp => v * v,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiveEvent {
    /// `gain`: the note's level from its velocity (a MIDI keyboard, see [`VelocityCurve`]); `None` =
    /// [`sampler::velocity_gain`] (the computer keyboard).
    NoteOn { note: u8, velocity: u8, gain: Option<f32> },
    NoteOff { note: u8 },
    /// Every note released (the window lost the focus, the instrument changed); a sustain pedal
    /// still down goes on holding the notes played next.
    AllOff,
    /// Sustain pedal (CC 64) down or up: while down, a released key's note goes on as if held (and
    /// keeps looping) until the pedal comes up.
    Sustain { on: bool },
}

impl Instrument {
    /// The same instrument with another envelope.
    pub fn clone_with_envelope(&self, envelope: sampler::Envelope) -> Self {
        Self { multi: self.multi.clone(), slots: self.slots.clone(), exact: self.exact, envelope: Some(envelope) }
    }
}

/// A multi-sample ready to play live: the first sample slot of every velocity layer of every key
/// zone, decoded (`None` when the file could not be read).
pub struct Instrument {
    pub multi: ElMulti,
    pub slots: Vec<Vec<Option<Arc<LoadedSlot>>>>,
    /// Only a note on a key zone's own pitch plays (a drum kit: one note per pad, nothing between).
    pub exact: bool,
    /// Amplitude envelope of every note (Edit); `None` = a 2 ms attack and a 0.4 s release.
    pub envelope: Option<sampler::Envelope>,
}

/// Where a voice is in its sample, published for the screen (Edit draws a cursor per voice).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Playhead {
    /// Counts the notes played since the output opened: tells a new note from one already seen.
    pub id: u64,
    pub note: u8,
    pub velocity: u8,
    /// Key zone, velocity layer and sample slot of the instrument the voice plays.
    pub zone: usize,
    pub layer: usize,
    pub slot: usize,
    /// Frame of the sample being played (inside the loop once it wrapped).
    pub frame: u64,
    pub held: bool,
    /// Envelope level, 1 while held, falling to 0 over the release.
    pub level: f32,
}

/// The playheads of the voices sounding, refreshed every [`EVENT_EVERY`] frames.
pub type Playheads = Arc<Mutex<Vec<Playhead>>>;

struct Voice {
    id: u64,
    velocity: u8,
    sel: sampler::Selection,
    env: Option<sampler::Envelope>,
    note: u8,
    slot: Arc<LoadedSlot>,
    play: SlotPlayer,
    gain: f32,
    held: bool,
    /// Key released while the sustain pedal was down: still held, released when the pedal comes up.
    sustained: bool,
    /// Frames played, for the attack.
    age: u64,
    /// Envelope level and how much it drops per frame once released (0 while held).
    level: f32,
    fall: f32,
}

/// The voices of an armed instrument, rendered frame by frame at `rate`.
pub struct LiveSource {
    instrument: Arc<Instrument>,
    events: Receiver<LiveEvent>,
    /// A new instrument to play from the next event read on (a kit whose pad was replaced): the
    /// voices playing go on with their own samples, the stream stays open.
    swaps: Option<Receiver<Arc<Instrument>>>,
    voices: Vec<Voice>,
    rate: u32,
    master: Arc<AtomicU32>,
    gain: f32,
    until_events: u32,
    attack_frames: f64,
    /// Limiter: the mix's peak envelope (rises at once, decays over the release), the gain applied
    /// (1 = untouched), how fast that gain comes down, and the envelope's decay per frame.
    limit_env: f32,
    limit_gain: f32,
    limit_down: f32,
    limit_decay: f32,
    playheads: Playheads,
    next_id: u64,
    /// Sustain pedal down.
    sustain: bool,
}

/// A live source on `instrument` rendering at `rate`, and the sender its events go through.
pub fn source(instrument: Arc<Instrument>, master: Arc<AtomicU32>, rate: u32) -> (LiveSource, Sender<LiveEvent>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let gain = f32::from_bits(master.load(Ordering::Relaxed));
    let rate = rate.max(1);
    let coeff = |secs: f64| (1.0 - (-1.0 / (secs * rate as f64)).exp()) as f32;
    let src = LiveSource {
        instrument,
        events: rx,
        swaps: None,
        voices: Vec::new(),
        rate,
        master,
        gain,
        until_events: 0,
        attack_frames: ATTACK_SECS * rate as f64,
        limit_env: 0.0,
        limit_gain: 1.0,
        limit_down: coeff(LIMIT_ATTACK_SECS),
        limit_decay: 1.0 - coeff(LIMIT_RELEASE_SECS),
        playheads: Arc::new(Mutex::new(Vec::with_capacity(MAX_VOICES * 2))),
        next_id: 0,
        sustain: false,
    };
    (src, tx)
}

/// Smooth limit: unchanged below [`SOFT_KNEE`], then bent towards 1.0, never past it.
fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= SOFT_KNEE {
        x
    } else {
        let room = 1.0 - SOFT_KNEE;
        (SOFT_KNEE + room * ((a - SOFT_KNEE) / room).tanh()).copysign(x)
    }
}

impl LiveSource {
    /// Level lost per frame by a fade lasting `secs`.
    fn fall_per_frame(&self, secs: f64) -> f32 {
        (1.0 / (secs * self.rate as f64).max(1.0)) as f32
    }

    fn note_on(&mut self, note: u8, velocity: u8, gain: Option<f32>) {
        let inst = &self.instrument;
        if inst.exact && !inst.multi.key_zones.iter().any(|z| z.pitch == note) {
            return;
        }
        let Some(sel) = sampler::select(&inst.multi, note, velocity) else { return };
        let Some(slot) = inst.slots.get(sel.zone).and_then(|z| z.get(sel.layer)).cloned().flatten() else { return };
        let zone = &inst.multi.key_zones[sel.zone];
        let def = &zone.velocity_layers[sel.layer].sample_slots[sel.slot];
        let play = SlotPlayer::at_rate(def, &slot, note, zone.key_center, self.rate);
        if self.voices.len() >= MAX_VOICES {
            // The oldest voice not already being taken over makes room, quickly faded.
            let steal = self.fall_per_frame(STEAL_SECS);
            let rate = self.rate as f64;
            if let Some(v) = self.voices.iter_mut().find(|v| v.fall < steal) {
                if let (true, Some(e)) = (v.held, v.env) {
                    v.level = e.held_level(v.age as f64 / rate);
                }
                v.held = false;
                v.fall = steal;
            }
            if self.voices.len() >= MAX_VOICES * 2 {
                self.voices.remove(0);
            }
        }
        self.next_id += 1;
        let env = inst.envelope;
        self.voices.push(Voice { id: self.next_id, velocity, sel, env, note, slot, play, gain: gain.unwrap_or_else(|| sampler::velocity_gain(velocity)), held: true, sustained: false, age: 0, level: 1.0, fall: 0.0 });
    }

    /// A key released: its note fades out, or goes on while the sustain pedal is down.
    fn key_up(&mut self, note: u8) {
        if self.sustain {
            for v in self.voices.iter_mut().filter(|v| v.held && v.note == note) {
                v.sustained = true;
            }
        } else {
            self.release(|v| v.note == note);
        }
    }

    fn pedal(&mut self, on: bool) {
        self.sustain = on;
        if !on {
            self.release(|v| v.sustained);
        }
    }

    /// Fades out the held voices `which` picks.
    fn release(&mut self, which: impl Fn(&Voice) -> bool) {
        let fall = self.fall_per_frame(RELEASE_SECS);
        let rate = self.rate as f64;
        for v in self.voices.iter_mut().filter(|v| v.held && which(v)) {
            v.held = false;
            v.sustained = false;
            match v.env {
                // From the level the envelope had reached, down to 0 over its release.
                Some(e) => {
                    v.level = e.held_level(v.age as f64 / rate);
                    v.fall = (v.level as f64 / (e.release * rate).max(1.0)) as f32;
                }
                None => v.fall = fall,
            }
        }
    }

    /// The playheads this source publishes.
    pub fn playheads(&self) -> Playheads {
        self.playheads.clone()
    }

    /// Publishes where every voice is; skipped when the screen is reading them (never waits).
    fn publish(&self) {
        if let Ok(mut out) = self.playheads.try_lock() {
            out.clear();
            out.extend(self.voices.iter().map(|v| Playhead {
                id: v.id,
                note: v.note,
                velocity: v.velocity,
                zone: v.sel.zone,
                layer: v.sel.layer,
                slot: v.sel.slot,
                frame: v.play.position().max(0.0) as u64,
                held: v.held,
                level: v.level.max(0.0),
            }));
        }
    }

    /// The sender of the instruments that replace this one (see `swaps`).
    pub fn swapper(&mut self) -> Sender<Arc<Instrument>> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.swaps = Some(rx);
        tx
    }

    fn read_events(&mut self) {
        if let Some(swaps) = &self.swaps {
            while let Ok(next) = swaps.try_recv() {
                // A voice still on the same sample takes its new loop and trims at once (Edit moving a
                // loop under a held note); a voice whose sample was replaced (a kit's pad) rings on as it was.
                for v in &mut self.voices {
                    let same = next.slots.get(v.sel.zone).and_then(|z| z.get(v.sel.layer)).and_then(|s| s.as_ref()).is_some_and(|s| Arc::ptr_eq(s, &v.slot));
                    let def = next.multi.key_zones.get(v.sel.zone).and_then(|z| z.velocity_layers.get(v.sel.layer)).and_then(|l| l.sample_slots.get(v.sel.slot));
                    if let (true, Some(def)) = (same, def) {
                        v.play.retarget(def, &v.slot);
                        if v.held {
                            v.env = next.envelope;
                        }
                    }
                }
                self.instrument = next;
            }
        }
        while let Ok(e) = self.events.try_recv() {
            match e {
                LiveEvent::NoteOn { note, velocity, gain } => self.note_on(note, velocity, gain),
                LiveEvent::NoteOff { note } => self.key_up(note),
                LiveEvent::AllOff => self.release(|_| true),
                LiveEvent::Sustain { on } => self.pedal(on),
            }
        }
    }

    /// The next stereo frame of every voice, reading the pending events every [`EVENT_EVERY`]
    /// frames and dropping the voices that ended.
    pub fn next_frame(&mut self) -> (f32, f32) {
        if self.until_events == 0 {
            self.publish();
            self.read_events();
            self.until_events = EVENT_EVERY;
        }
        self.until_events -= 1;
        let (mut l, mut r) = (0.0, 0.0);
        let attack = self.attack_frames;
        let self_rate = self.rate as f64;
        self.voices.retain_mut(|v| {
            if !v.held {
                v.level -= v.fall;
                if v.level <= 0.0 {
                    return false;
                }
            }
            let Some((a, b)) = v.play.next(&v.slot, v.held) else { return false };
            let rise = match v.env {
                Some(e) if v.held => e.held_level(v.age as f64 / self_rate),
                Some(_) => 1.0,
                None if (v.age as f64) < attack => (v.age as f64 / attack) as f32,
                None => 1.0,
            };
            v.age += 1;
            let g = v.gain * v.level * rise;
            l += a * g;
            r += b * g;
            true
        });
        // Limiter on a peak envelope: it does not rise again between two crests of a wave, so the
        // level comes down over ~1 ms when a chord starts and back up over the release.
        let peak = l.abs().max(r.abs());
        self.limit_env = peak.max(self.limit_env * self.limit_decay);
        let wanted = if self.limit_env > LIMIT { LIMIT / self.limit_env } else { 1.0 };
        if wanted < self.limit_gain {
            self.limit_gain += (wanted - self.limit_gain) * self.limit_down;
        } else {
            self.limit_gain = wanted;
        }
        let target = f32::from_bits(self.master.load(Ordering::Relaxed));
        self.gain += (target - self.gain) * MASTER_SMOOTHING;
        let g = self.gain * self.limit_gain;
        (soft_clip(l * g), soft_clip(r * g))
    }

    /// Fills an interleaved buffer of `channels` channels: left and right on the first two, their
    /// mix on a mono device, silence on the others.
    fn fill<T>(&mut self, data: &mut [T], channels: usize, convert: impl Fn(f32) -> T) {
        for frame in data.chunks_mut(channels.max(1)) {
            let (l, r) = self.next_frame();
            for (c, out) in frame.iter_mut().enumerate() {
                *out = convert(match (channels, c) {
                    (1, _) => 0.5 * (l + r),
                    (_, 0) => l,
                    (_, 1) => r,
                    _ => 0.0,
                });
            }
        }
    }
}

/// The audio output of the armed instrument: a stream kept open on its own thread until this is
/// dropped.
pub struct Output {
    /// Dropping it ends the stream's thread, which closes the stream.
    _stop: Sender<()>,
    swap: Sender<Arc<Instrument>>,
    playheads: Playheads,
}

impl Output {
    /// Where the voices sounding are in their samples.
    pub fn playheads(&self) -> Vec<Playhead> {
        self.playheads.lock().map(|p| p.clone()).unwrap_or_default()
    }

    /// Plays `instrument` from now on, on the same stream: no gap, no new device to open.
    pub fn swap(&self, instrument: Arc<Instrument>) {
        let _ = self.swap.send(instrument);
    }
}

/// Opens the default output device with a small buffer and starts rendering `instrument` on it.
/// Returns the output (close it by dropping it) and the sender of note events.
///
/// A stream that fails is opened again on the same source (voices, instrument and events kept): on ALSA,
/// cpal leaves a stream that ran dry under load (`poll()` returned POLLERR) reporting that error for good
/// and never calling it again, so the keyboard would stay silent until the instrument was armed anew.
pub fn open(instrument: Arc<Instrument>, master: Arc<AtomicU32>) -> Result<(Output, Sender<LiveEvent>), String> {
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    type Ready = Result<(Sender<LiveEvent>, Sender<Arc<Instrument>>, Playheads), String>;
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Ready>();
    std::thread::Builder::new()
        .name("live-audio".into())
        .spawn(move || {
            // The cpal stream is not `Send` on every platform: it lives and dies on this thread.
            let (failed_tx, failed_rx) = std::sync::mpsc::channel::<()>();
            let (mut stream, src) = match first_stream(instrument, master, failed_tx.clone()) {
                Ok((stream, src, events, swap, playheads)) => {
                    let _ = ready_tx.send(Ok((events, swap, playheads)));
                    (Some(stream), src)
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let mut reopened = std::time::Instant::now();
            loop {
                // Until the `Output` is dropped (its sender goes away); a failure ends the stream.
                match stop_rx.recv_timeout(std::time::Duration::from_millis(10)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    _ => return,
                }
                let failed = failed_rx.try_iter().count() > 0;
                if stream.is_some() && !failed {
                    continue;
                }
                // Closing joins the stream's thread: nothing it reports after this is the new one's.
                drop(stream.take());
                failed_rx.try_iter().for_each(drop);
                // A device failing over and over is not reopened in a loop.
                if reopened.elapsed() < std::time::Duration::from_millis(500) {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                reopened = std::time::Instant::now();
                match reopen(&src, failed_tx.clone()) {
                    Ok(s) => stream = Some(s),
                    // No device for now (unplugged…): tried again on the next pass.
                    Err(e) => {
                        eprintln!("tontools: live audio: {e}");
                        std::thread::sleep(std::time::Duration::from_millis(900));
                    }
                }
            }
        })
        .map_err(|e| format!("cannot start the live audio thread: {e}"))?;
    let (events, swap, playheads) = ready_rx.recv().map_err(|_| "the live audio thread stopped".to_string())??;
    Ok((Output { _stop: stop_tx, swap, playheads }, events))
}

type Shared = Arc<Mutex<LiveSource>>;
type First = (cpal::Stream, Shared, Sender<LiveEvent>, Sender<Arc<Instrument>>, Playheads);

/// The device's stream and the source it renders, created at the device's rate.
fn first_stream(instrument: Arc<Instrument>, master: Arc<AtomicU32>, failed: Sender<()>) -> Result<First, String> {
    let (device, supported) = default_output()?;
    let (mut src, events) = source(instrument, master, supported.config().sample_rate.0);
    let swap = src.swapper();
    let playheads = src.playheads();
    let src = Arc::new(Mutex::new(src));
    let stream = build_stream(&device, &supported, &src, failed)?;
    Ok((stream, src, events, swap, playheads))
}

/// A new stream on the default device for `src`, after the last one failed.
fn reopen(src: &Shared, failed: Sender<()>) -> Result<cpal::Stream, String> {
    let (device, supported) = default_output()?;
    let rate = supported.config().sample_rate.0;
    if src.lock().map(|s| s.rate != rate).unwrap_or(true) {
        return Err(format!("the audio output now runs at {rate} Hz: arm the instrument again"));
    }
    build_stream(&device, &supported, src, failed)
}

fn default_output() -> Result<(cpal::Device, cpal::SupportedStreamConfig), String> {
    let device = cpal::default_host().default_output_device().ok_or("no audio output device")?;
    let supported = device.default_output_config().map_err(|e| format!("cannot read the audio output's settings: {e}"))?;
    Ok((device, supported))
}

fn build_stream(device: &cpal::Device, supported: &cpal::SupportedStreamConfig, src: &Shared, failed: Sender<()>) -> Result<cpal::Stream, String> {
    let format = supported.sample_format();
    let base = supported.config();
    let channels = base.channels as usize;
    // A small fixed buffer first; the device's default when it refuses one.
    let mut last_err = String::new();
    for buffer in [BufferSize::Fixed(BUFFER_FRAMES), BufferSize::Default] {
        let mut config = base.clone();
        config.buffer_size = buffer;
        let failed = failed.clone();
        // A dead ALSA stream reports its error in a loop until it is closed: told once.
        let mut told = false;
        let on_error = move |e| {
            if !std::mem::replace(&mut told, true) {
                eprintln!("tontools: live audio: {e} (the output is opened again)");
            }
            let _ = failed.send(());
        };
        let built = match format {
            SampleFormat::F32 => device.build_output_stream(&config, render(src, channels, |x| x), on_error, None),
            SampleFormat::I16 => device.build_output_stream(&config, render(src, channels, |x| (x * i16::MAX as f32) as i16), on_error, None),
            SampleFormat::U16 => device.build_output_stream(&config, render(src, channels, |x| ((x * 0.5 + 0.5) * u16::MAX as f32) as u16), on_error, None),
            SampleFormat::I32 => device.build_output_stream(&config, render(src, channels, |x| (x as f64 * i32::MAX as f64) as i32), on_error, None),
            other => return Err(format!("audio output format {other} is not supported for live playing")),
        };
        match built {
            Ok(stream) => {
                stream.play().map_err(|e| format!("cannot start the audio output: {e}"))?;
                return Ok(stream);
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("cannot open the audio output: {last_err}"))
}

/// The data callback of a stream: `src` rendered into the device's buffer. Only one stream plays the
/// source at a time (the old one is closed before a new one opens), so the lock is never waited on;
/// silence if it ever were.
fn render<T: cpal::SizedSample + Default + Send + 'static>(src: &Shared, channels: usize, convert: impl Fn(f32) -> T + Send + 'static) -> impl FnMut(&mut [T], &cpal::OutputCallbackInfo) + Send + 'static {
    let src = src.clone();
    move |data: &mut [T], _| match src.try_lock() {
        Ok(mut s) => s.fill(data, channels, &convert),
        Err(_) => data.fill(T::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elmulti::{KeyZone, SampleSlot, VelocityLayer};

    const RATE: u32 = 48_000;

    /// One zone at C4 holding a constant 0.5 mono sample of `frames` frames.
    fn instrument(frames: usize) -> Arc<Instrument> {
        let mut multi = ElMulti::new("T");
        multi.key_zones.push(KeyZone { pitch: 60, key_center: 60.0, velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![SampleSlot::new("t.wav")] }] });
        let slot = Arc::new(LoadedSlot { channels: 1, sample_rate: RATE, samples: vec![0.5; frames], frames: frames as u64 });
        Arc::new(Instrument { multi, slots: vec![vec![Some(slot)]], exact: false, envelope: None })
    }

    fn master() -> Arc<AtomicU32> {
        Arc::new(AtomicU32::new(1.0f32.to_bits()))
    }

    fn frames(src: &mut LiveSource, n: usize) -> Vec<f32> {
        (0..n).map(|_| src.next_frame().0).collect()
    }

    #[test]
    fn plays_while_held_then_releases_and_stays_silent() {
        let (mut src, tx) = source(instrument(48_000), master(), RATE);
        assert!(frames(&mut src, 64).iter().all(|&s| s == 0.0), "silent before any note");
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        let on = frames(&mut src, 2_000);
        assert!(on[1_000] > 0.45 && on[1_000] < 0.55, "full level once the attack is over: {}", on[1_000]);
        tx.send(LiveEvent::NoteOff { note: 60 }).unwrap();
        let off = frames(&mut src, (RELEASE_SECS * RATE as f64) as usize + 200);
        assert!(off[100] > 0.4, "the release fades, it does not cut");
        assert_eq!(*off.last().unwrap(), 0.0, "silent after the release");
        assert!(src.voices.is_empty());
    }

    #[test]
    fn a_midi_velocity_curve_sets_the_level() {
        assert_eq!(VelocityCurve::Off.gain(1), 1.0);
        assert_eq!(VelocityCurve::Lin.gain(127), 1.0);
        let (log, lin, exp) = (VelocityCurve::Log.gain(32), VelocityCurve::Lin.gain(32), VelocityCurve::Exp.gain(32));
        assert!(log > lin && lin > exp && exp > 0.0, "{log} {lin} {exp}");
        let (mut src, tx) = source(instrument(48_000), master(), RATE);
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 64, gain: Some(0.25) }).unwrap();
        let out = frames(&mut src, 2_000);
        assert!((out[1_000] - 0.125).abs() < 0.01, "a quarter of the 0.5 sample: {}", out[1_000]);
    }

    #[test]
    fn the_sustain_pedal_holds_released_notes_until_it_comes_up() {
        let (mut src, tx) = source(instrument(96_000), master(), RATE);
        let release = (RELEASE_SECS * RATE as f64) as usize + 200;
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        tx.send(LiveEvent::Sustain { on: true }).unwrap();
        frames(&mut src, 1_000);
        tx.send(LiveEvent::NoteOff { note: 60 }).unwrap();
        let held = frames(&mut src, release);
        assert!(held.last().unwrap() > &0.45, "key up, pedal down: the note goes on");
        assert!(src.voices[0].held, "held, so it keeps looping");
        // Played again under the pedal: the new note rings too; its key held, the pedal up releases only the first.
        tx.send(LiveEvent::NoteOn { note: 62, velocity: 127, gain: None }).unwrap();
        frames(&mut src, 100);
        tx.send(LiveEvent::Sustain { on: false }).unwrap();
        frames(&mut src, release);
        assert_eq!(src.voices.len(), 1, "the sustained note faded out over its release");
        assert_eq!((src.voices[0].note, src.voices[0].held), (62, true), "the key still down goes on");
        // Pedal up: a key released stops as usual.
        tx.send(LiveEvent::NoteOff { note: 62 }).unwrap();
        frames(&mut src, release);
        assert!(src.voices.is_empty());
        // All off releases sustained notes too, the pedal still down.
        tx.send(LiveEvent::Sustain { on: true }).unwrap();
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        tx.send(LiveEvent::NoteOff { note: 60 }).unwrap();
        frames(&mut src, 100);
        tx.send(LiveEvent::AllOff).unwrap();
        frames(&mut src, release);
        assert!(src.voices.is_empty());
    }

    #[test]
    fn voices_publish_where_they_are_in_their_sample() {
        let (mut src, tx) = source(instrument(48_000), master(), RATE);
        let heads = src.playheads();
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 90, gain: None }).unwrap();
        frames(&mut src, 1_000);
        tx.send(LiveEvent::NoteOn { note: 72, velocity: 40, gain: None }).unwrap();
        frames(&mut src, 1_000);
        let h = heads.lock().unwrap().clone();
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].note, h[0].velocity, h[0].zone, h[0].layer, h[0].held), (60, 90, 0, 0, true));
        assert!(h[0].frame > 1_900 && h[0].frame <= 2_000, "at its own pitch: one frame per frame, {}", h[0].frame);
        assert!(h[1].id > h[0].id, "a later note has a higher id");
        assert!(h[1].frame > 1_800 && h[1].frame <= 2_000, "an octave up: two frames per frame, {}", h[1].frame);
        tx.send(LiveEvent::AllOff).unwrap();
        frames(&mut src, 2_000);
        assert!(heads.lock().unwrap().iter().all(|p| !p.held && p.level < 1.0), "released");
    }

    #[test]
    fn a_held_note_takes_the_loop_moved_under_it() {
        let slot = Arc::new(LoadedSlot { channels: 1, sample_rate: RATE, samples: vec![0.5; 48_000], frames: 48_000 });
        let with_loop = |le: u64| {
            let mut multi = ElMulti::new("T");
            let mut def = SampleSlot::new("t.wav");
            def.loop_mode = Some(crate::elmulti::LoopMode::Forward);
            def.loop_start = Some(1_000);
            def.loop_end = Some(le);
            multi.key_zones.push(KeyZone { pitch: 60, key_center: 60.0, velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![def] }] });
            Arc::new(Instrument { multi, slots: vec![vec![Some(slot.clone())]], exact: false, envelope: None })
        };
        let (mut src, tx) = source(with_loop(20_000), master(), RATE);
        let swap = src.swapper();
        let heads = src.playheads();
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 100, gain: None }).unwrap();
        frames(&mut src, 15_000);
        swap.send(with_loop(5_000)).unwrap(); // the loop end moved before the playhead
        frames(&mut src, 64);
        let f = heads.lock().unwrap()[0].frame;
        assert!((1_000..5_000).contains(&f), "brought back into the new loop: {f}");
        frames(&mut src, 20_000);
        assert!(heads.lock().unwrap()[0].frame < 5_000, "loops on the new loop");

        // Another sample on that key (a kit's pad replaced): the ringing note keeps its own loop.
        let other = Arc::new(LoadedSlot { channels: 1, sample_rate: RATE, samples: vec![0.5; 48_000], frames: 48_000 });
        let mut replaced = Instrument { multi: with_loop(30_000).multi.clone(), slots: vec![vec![Some(other)]], exact: false, envelope: None };
        replaced.multi.key_zones[0].velocity_layers[0].sample_slots[0].loop_end = Some(40_000);
        swap.send(Arc::new(replaced)).unwrap();
        frames(&mut src, 20_000);
        assert!(heads.lock().unwrap()[0].frame < 5_000, "a replaced sample does not change the voice");
    }

    #[test]
    fn an_envelope_shapes_the_notes_and_follows_its_changes() {
        let env = |sustain: f64| sampler::Envelope { delay: 0.0, attack: 0.01, hold: 0.0, decay: 0.01, sustain, release: 0.1 };
        let with = |e: sampler::Envelope| {
            let mut i = Instrument { multi: instrument(96_000).multi.clone(), slots: instrument(96_000).slots.clone(), envelope: Some(e), exact: false };
            i.slots = vec![vec![Some(Arc::new(LoadedSlot { channels: 1, sample_rate: RATE, samples: vec![0.5; 96_000], frames: 96_000 }))]];
            Arc::new(i)
        };
        let first = with(env(0.5));
        let (mut src, tx) = source(first.clone(), master(), RATE);
        let swap = src.swapper();
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        let on = frames(&mut src, 4_800);
        assert!((on[240] - 0.25).abs() < 0.01, "half way up the attack of a 0.5 sample: {}", on[240]);
        assert!((on[4_000] - 0.25).abs() < 0.01, "at the sustain level: {}", on[4_000]);
        // The sustain raised while the note is held, on the same sample: heard at once.
        let mut raised = (*first).clone_with_envelope(env(1.0));
        raised.slots = first.slots.clone();
        swap.send(Arc::new(raised)).unwrap();
        let after = frames(&mut src, 200);
        assert!((after[100] - 0.5).abs() < 0.01, "the new sustain: {}", after[100]);
        tx.send(LiveEvent::NoteOff { note: 60 }).unwrap();
        let off = frames(&mut src, 6_000);
        assert!((off[2_400] - 0.25).abs() < 0.02, "half way down the 0.1 s release: {}", off[2_400]);
        assert_eq!(*off.last().unwrap(), 0.0);
    }

    #[test]
    fn a_note_outside_any_layer_and_all_off() {
        let (mut src, tx) = source(instrument(48_000), master(), RATE);
        for n in [48, 60, 64] {
            tx.send(LiveEvent::NoteOn { note: n, velocity: 100, gain: None }).unwrap();
        }
        frames(&mut src, 64);
        assert_eq!(src.voices.len(), 3, "every note finds the nearest zone");
        tx.send(LiveEvent::AllOff).unwrap();
        frames(&mut src, (RELEASE_SECS * RATE as f64) as usize + 100);
        assert!(src.voices.is_empty());
    }

    #[test]
    fn a_drum_kit_plays_only_on_its_pads() {
        let inst = instrument(48_000);
        let kit = Arc::new(Instrument { multi: inst.multi.clone(), slots: inst.slots.clone(), exact: true, envelope: None });
        let (mut src, tx) = source(kit, master(), RATE);
        tx.send(LiveEvent::NoteOn { note: 61, velocity: 100, gain: None }).unwrap();
        frames(&mut src, 64);
        assert!(src.voices.is_empty(), "between two pads: nothing");
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 100, gain: None }).unwrap();
        frames(&mut src, 64);
        assert_eq!(src.voices.len(), 1, "on the pad");
    }

    #[test]
    fn a_swapped_instrument_plays_the_next_notes_and_lets_the_old_ones_ring() {
        let (mut src, tx) = source(instrument(48_000), master(), RATE);
        let swap = src.swapper();
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        frames(&mut src, 64);
        let mut multi = ElMulti::new("K");
        multi.key_zones.push(KeyZone { pitch: 62, key_center: 62.0, velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![SampleSlot::new("k.wav")] }] });
        let slot = Arc::new(LoadedSlot { channels: 1, sample_rate: RATE, samples: vec![0.25; 48_000], frames: 48_000 });
        swap.send(Arc::new(Instrument { multi, slots: vec![vec![Some(slot)]], exact: true, envelope: None })).unwrap();
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        frames(&mut src, 64);
        assert_eq!(src.voices.len(), 1, "the old note rings on, the new kit has no pad on C4");
        tx.send(LiveEvent::NoteOn { note: 62, velocity: 127, gain: None }).unwrap();
        frames(&mut src, 64);
        assert_eq!(src.voices.len(), 2, "the new kit plays its pad");
    }

    #[test]
    fn voices_are_capped_and_the_mix_stays_in_full_scale() {
        let (mut src, tx) = source(instrument(480_000), master(), RATE);
        for _ in 0..(MAX_VOICES * 3) {
            tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        }
        let out = frames(&mut src, 4_000);
        assert!(src.voices.len() < MAX_VOICES * 2);
        assert!(out.iter().all(|s| s.abs() <= 1.0), "never past full scale");
    }

    #[test]
    fn a_chord_is_turned_down_not_clipped() {
        // Six notes of a sine at 0.5 each: about 2.6 at the peak once summed.
        let len = 48_000;
        let sine: Vec<f32> = (0..len).map(|i| 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin()).collect();
        let mut multi = ElMulti::new("S");
        multi.key_zones.push(KeyZone { pitch: 60, key_center: 60.0, velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![SampleSlot::new("s.wav")] }] });
        let slot = Arc::new(LoadedSlot { channels: 1, sample_rate: RATE, samples: sine, frames: len as u64 });
        let (mut src, tx) = source(Arc::new(Instrument { multi, slots: vec![vec![Some(slot)]], exact: false, envelope: None }), master(), RATE);
        for _ in 0..6 {
            tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        }
        let out = frames(&mut src, 9_600);
        let settled = &out[4_800..];
        let peak = settled.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak <= LIMIT + 0.01 && peak > LIMIT - 0.05, "held at the limit: {peak}");
        // Still a sine, not a square: most of the cycle sits well below the peak.
        let near_peak = settled.iter().filter(|s| s.abs() > 0.97 * peak).count() as f32 / settled.len() as f32;
        assert!(near_peak < 0.2, "the waveform is not flattened: {near_peak}");
    }

    #[test]
    fn follows_the_device_rate_and_fills_its_channels() {
        // At 44.1 kHz a 48 kHz sample lasts longer in output frames, and the release too.
        let (mut src, tx) = source(instrument(4_800), master(), 44_100);
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127, gain: None }).unwrap();
        let out = frames(&mut src, 4_500);
        assert!(out[4_350] > 0.4, "4800 frames at 48 kHz = 4410 at 44.1 kHz: still sounding");
        let mut buf = vec![9.0f32; 3 * 4];
        src.fill(&mut buf, 3, |x| x);
        assert!(buf.chunks(3).all(|f| f[2] == 0.0), "a third channel stays silent");
        let mut mono = vec![9.0f32; 4];
        src.fill(&mut mono, 1, |x| x);
        assert!(mono.iter().all(|&x| x != 9.0));
    }
}
