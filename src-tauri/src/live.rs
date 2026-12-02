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
use std::sync::Arc;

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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiveEvent {
    NoteOn { note: u8, velocity: u8 },
    NoteOff { note: u8 },
    /// Every note released (the window lost the focus, the instrument changed).
    AllOff,
}

/// A multi-sample ready to play live: the first sample slot of every velocity layer of every key
/// zone, decoded (`None` when the file could not be read).
pub struct Instrument {
    pub multi: ElMulti,
    pub slots: Vec<Vec<Option<Arc<LoadedSlot>>>>,
    /// Only a note on a key zone's own pitch plays (a drum kit: one note per pad, nothing between).
    pub exact: bool,
}

struct Voice {
    note: u8,
    slot: Arc<LoadedSlot>,
    play: SlotPlayer,
    gain: f32,
    held: bool,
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

    fn note_on(&mut self, note: u8, velocity: u8) {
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
            if let Some(v) = self.voices.iter_mut().find(|v| v.fall < steal) {
                v.held = false;
                v.fall = steal;
            }
            if self.voices.len() >= MAX_VOICES * 2 {
                self.voices.remove(0);
            }
        }
        self.voices.push(Voice { note, slot, play, gain: sampler::velocity_gain(velocity), held: true, age: 0, level: 1.0, fall: 0.0 });
    }

    fn release(&mut self, note: Option<u8>) {
        let fall = self.fall_per_frame(RELEASE_SECS);
        for v in self.voices.iter_mut().filter(|v| v.held && note.is_none_or(|n| v.note == n)) {
            v.held = false;
            v.fall = fall;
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
                self.instrument = next;
            }
        }
        while let Ok(e) = self.events.try_recv() {
            match e {
                LiveEvent::NoteOn { note, velocity } => self.note_on(note, velocity),
                LiveEvent::NoteOff { note } => self.release(Some(note)),
                LiveEvent::AllOff => self.release(None),
            }
        }
    }

    /// The next stereo frame of every voice, reading the pending events every [`EVENT_EVERY`]
    /// frames and dropping the voices that ended.
    pub fn next_frame(&mut self) -> (f32, f32) {
        if self.until_events == 0 {
            self.read_events();
            self.until_events = EVENT_EVERY;
        }
        self.until_events -= 1;
        let (mut l, mut r) = (0.0, 0.0);
        let attack = self.attack_frames;
        self.voices.retain_mut(|v| {
            if !v.held {
                v.level -= v.fall;
                if v.level <= 0.0 {
                    return false;
                }
            }
            let Some((a, b)) = v.play.next(&v.slot, v.held) else { return false };
            let rise = if (v.age as f64) < attack { (v.age as f64 / attack) as f32 } else { 1.0 };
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
}

impl Output {
    /// Plays `instrument` from now on, on the same stream: no gap, no new device to open.
    pub fn swap(&self, instrument: Arc<Instrument>) {
        let _ = self.swap.send(instrument);
    }
}

/// Opens the default output device with a small buffer and starts rendering `instrument` on it.
/// Returns the output (close it by dropping it) and the sender of note events.
pub fn open(instrument: Arc<Instrument>, master: Arc<AtomicU32>) -> Result<(Output, Sender<LiveEvent>), String> {
    let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
    type Ready = Result<(Sender<LiveEvent>, Sender<Arc<Instrument>>), String>;
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Ready>();
    std::thread::Builder::new()
        .name("live-audio".into())
        .spawn(move || {
            // The cpal stream is not `Send` on every platform: it lives and dies on this thread.
            let stream = match build_stream(instrument, master) {
                Ok((stream, events, swap)) => {
                    let _ = ready_tx.send(Ok((events, swap)));
                    stream
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            // Blocks until the `Output` is dropped (its sender goes away).
            let _ = stop_rx.recv();
            drop(stream);
        })
        .map_err(|e| format!("cannot start the live audio thread: {e}"))?;
    let (events, swap) = ready_rx.recv().map_err(|_| "the live audio thread stopped".to_string())??;
    Ok((Output { _stop: stop_tx, swap }, events))
}

type Built = (cpal::Stream, Sender<LiveEvent>, Sender<Arc<Instrument>>);

fn build_stream(instrument: Arc<Instrument>, master: Arc<AtomicU32>) -> Result<Built, String> {
    let device = cpal::default_host().default_output_device().ok_or("no audio output device")?;
    let supported = device.default_output_config().map_err(|e| format!("cannot read the audio output's settings: {e}"))?;
    let format = supported.sample_format();
    let base = supported.config();
    let channels = base.channels as usize;
    let rate = base.sample_rate.0;
    // A small fixed buffer first; the device's default when it refuses one.
    let mut last_err = String::new();
    for buffer in [BufferSize::Fixed(BUFFER_FRAMES), BufferSize::Default] {
        let mut config = base.clone();
        config.buffer_size = buffer;
        let (mut src, events) = source(instrument.clone(), master.clone(), rate);
        let swap = src.swapper();
        let on_error = |e| eprintln!("tontools: live audio: {e}");
        let built = match format {
            SampleFormat::F32 => device.build_output_stream(&config, move |d: &mut [f32], _: &_| src.fill(d, channels, |x| x), on_error, None),
            SampleFormat::I16 => device.build_output_stream(&config, move |d: &mut [i16], _: &_| src.fill(d, channels, |x| (x * i16::MAX as f32) as i16), on_error, None),
            SampleFormat::U16 => device.build_output_stream(&config, move |d: &mut [u16], _: &_| src.fill(d, channels, |x| ((x * 0.5 + 0.5) * u16::MAX as f32) as u16), on_error, None),
            SampleFormat::I32 => device.build_output_stream(&config, move |d: &mut [i32], _: &_| src.fill(d, channels, |x| (x as f64 * i32::MAX as f64) as i32), on_error, None),
            other => return Err(format!("audio output format {other} is not supported for live playing")),
        };
        match built {
            Ok(stream) => {
                stream.play().map_err(|e| format!("cannot start the audio output: {e}"))?;
                return Ok((stream, events, swap));
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("cannot open the audio output: {last_err}"))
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
        Arc::new(Instrument { multi, slots: vec![vec![Some(slot)]], exact: false })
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
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127 }).unwrap();
        let on = frames(&mut src, 2_000);
        assert!(on[1_000] > 0.45 && on[1_000] < 0.55, "full level once the attack is over: {}", on[1_000]);
        tx.send(LiveEvent::NoteOff { note: 60 }).unwrap();
        let off = frames(&mut src, (RELEASE_SECS * RATE as f64) as usize + 200);
        assert!(off[100] > 0.4, "the release fades, it does not cut");
        assert_eq!(*off.last().unwrap(), 0.0, "silent after the release");
        assert!(src.voices.is_empty());
    }

    #[test]
    fn a_note_outside_any_layer_and_all_off() {
        let (mut src, tx) = source(instrument(48_000), master(), RATE);
        for n in [48, 60, 64] {
            tx.send(LiveEvent::NoteOn { note: n, velocity: 100 }).unwrap();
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
        let kit = Arc::new(Instrument { multi: inst.multi.clone(), slots: inst.slots.clone(), exact: true });
        let (mut src, tx) = source(kit, master(), RATE);
        tx.send(LiveEvent::NoteOn { note: 61, velocity: 100 }).unwrap();
        frames(&mut src, 64);
        assert!(src.voices.is_empty(), "between two pads: nothing");
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 100 }).unwrap();
        frames(&mut src, 64);
        assert_eq!(src.voices.len(), 1, "on the pad");
    }

    #[test]
    fn a_swapped_instrument_plays_the_next_notes_and_lets_the_old_ones_ring() {
        let (mut src, tx) = source(instrument(48_000), master(), RATE);
        let swap = src.swapper();
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127 }).unwrap();
        frames(&mut src, 64);
        let mut multi = ElMulti::new("K");
        multi.key_zones.push(KeyZone { pitch: 62, key_center: 62.0, velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![SampleSlot::new("k.wav")] }] });
        let slot = Arc::new(LoadedSlot { channels: 1, sample_rate: RATE, samples: vec![0.25; 48_000], frames: 48_000 });
        swap.send(Arc::new(Instrument { multi, slots: vec![vec![Some(slot)]], exact: true })).unwrap();
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127 }).unwrap();
        frames(&mut src, 64);
        assert_eq!(src.voices.len(), 1, "the old note rings on, the new kit has no pad on C4");
        tx.send(LiveEvent::NoteOn { note: 62, velocity: 127 }).unwrap();
        frames(&mut src, 64);
        assert_eq!(src.voices.len(), 2, "the new kit plays its pad");
    }

    #[test]
    fn voices_are_capped_and_the_mix_stays_in_full_scale() {
        let (mut src, tx) = source(instrument(480_000), master(), RATE);
        for _ in 0..(MAX_VOICES * 3) {
            tx.send(LiveEvent::NoteOn { note: 60, velocity: 127 }).unwrap();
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
        let (mut src, tx) = source(Arc::new(Instrument { multi, slots: vec![vec![Some(slot)]], exact: false }), master(), RATE);
        for _ in 0..6 {
            tx.send(LiveEvent::NoteOn { note: 60, velocity: 127 }).unwrap();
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
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127 }).unwrap();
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
