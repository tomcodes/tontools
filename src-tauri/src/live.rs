//! Live playing: a multi-sample played note by note from the computer keyboard (Samples tool, on a
//! preset), like Ableton Live's computer MIDI keyboard.
//!
//! [`LiveSource`] is a rodio source the audio `Player` keeps on its output stream while an
//! instrument is armed. Note-on / note-off events arrive through a channel and are read every
//! [`EVENT_EVERY`] frames, so a key press is heard after a few milliseconds plus the output buffer.
//! Voices use the offline sampler's [`SlotPlayer`] (same zone / layer choice, transposition, trims
//! and loops), with a short attack against clicks and a linear release. Every slot is decoded when
//! the instrument is armed: nothing is read from disk on the audio thread.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use rodio::Source;

use crate::elmulti::ElMulti;
use crate::sampler::{self, LoadedSlot, SlotPlayer, OUT_RATE};

/// How often (in output frames) the source reads the events sent to it: ~0.7 ms at 48 kHz.
const EVENT_EVERY: u32 = 32;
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
/// Above this level the mix is bent smoothly instead of clipping: chords add up.
const SOFT_KNEE: f32 = 0.8;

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

pub struct LiveSource {
    instrument: Arc<Instrument>,
    events: Receiver<LiveEvent>,
    voices: Vec<Voice>,
    master: Arc<AtomicU32>,
    gain: f32,
    /// Right channel of the current frame, returned after the left one.
    right: Option<f32>,
    until_events: u32,
    attack_frames: f64,
}

/// A live source on `instrument`, and the sender its events go through.
pub fn source(instrument: Arc<Instrument>, master: Arc<AtomicU32>) -> (LiveSource, Sender<LiveEvent>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let gain = f32::from_bits(master.load(Ordering::Relaxed));
    let src = LiveSource { instrument, events: rx, voices: Vec::new(), master, gain, right: None, until_events: 0, attack_frames: ATTACK_SECS * OUT_RATE as f64 };
    (src, tx)
}

fn per_frame_fall(secs: f64) -> f32 {
    (1.0 / (secs * OUT_RATE as f64).max(1.0)) as f32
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
    fn note_on(&mut self, note: u8, velocity: u8) {
        let inst = &self.instrument;
        let Some(sel) = sampler::select(&inst.multi, note, velocity) else { return };
        let Some(slot) = inst.slots.get(sel.zone).and_then(|z| z.get(sel.layer)).cloned().flatten() else { return };
        let zone = &inst.multi.key_zones[sel.zone];
        let def = &zone.velocity_layers[sel.layer].sample_slots[sel.slot];
        let play = SlotPlayer::new(def, &slot, note, zone.key_center);
        if self.voices.len() >= MAX_VOICES {
            // The oldest voice still sounding fully makes room, quickly faded.
            if let Some(v) = self.voices.iter_mut().find(|v| v.fall < per_frame_fall(STEAL_SECS)) {
                v.held = false;
                v.fall = per_frame_fall(STEAL_SECS);
            }
            if self.voices.len() >= MAX_VOICES * 2 {
                self.voices.remove(0);
            }
        }
        self.voices.push(Voice { note, slot, play, gain: sampler::velocity_gain(velocity), held: true, age: 0, level: 1.0, fall: 0.0 });
    }

    fn release(v: &mut Voice) {
        if v.held {
            v.held = false;
            v.fall = per_frame_fall(RELEASE_SECS);
        }
    }

    fn read_events(&mut self) {
        while let Ok(e) = self.events.try_recv() {
            match e {
                LiveEvent::NoteOn { note, velocity } => self.note_on(note, velocity),
                LiveEvent::NoteOff { note } => self.voices.iter_mut().filter(|v| v.note == note).for_each(Self::release),
                LiveEvent::AllOff => self.voices.iter_mut().for_each(Self::release),
            }
        }
    }

    /// One stereo frame of every voice, dropping the voices that ended.
    fn frame(&mut self) -> (f32, f32) {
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
        let target = f32::from_bits(self.master.load(Ordering::Relaxed));
        self.gain += (target - self.gain) * MASTER_SMOOTHING;
        (soft_clip(l * self.gain), soft_clip(r * self.gain))
    }
}

impl Iterator for LiveSource {
    type Item = f32;

    /// Never ends: the player drops the source when the instrument is disarmed.
    fn next(&mut self) -> Option<f32> {
        if let Some(r) = self.right.take() {
            return Some(r);
        }
        if self.until_events == 0 {
            self.read_events();
            self.until_events = EVENT_EVERY;
        }
        self.until_events -= 1;
        let (l, r) = self.frame();
        self.right = Some(r);
        Some(l)
    }
}

impl Source for LiveSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        2
    }
    fn sample_rate(&self) -> u32 {
        OUT_RATE
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elmulti::{KeyZone, SampleSlot, VelocityLayer};

    /// One zone at C4 holding a constant 0.5 mono sample of `frames` frames.
    fn instrument(frames: usize) -> Arc<Instrument> {
        let mut multi = ElMulti::new("T");
        multi.key_zones.push(KeyZone { pitch: 60, key_center: 60.0, velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![SampleSlot::new("t.wav")] }] });
        let slot = Arc::new(LoadedSlot { channels: 1, sample_rate: OUT_RATE, samples: vec![0.5; frames], frames: frames as u64 });
        Arc::new(Instrument { multi, slots: vec![vec![Some(slot)]] })
    }

    fn frames(src: &mut LiveSource, n: usize) -> Vec<f32> {
        (0..n).map(|_| { let l = src.next().unwrap(); src.next().unwrap(); l }).collect()
    }

    #[test]
    fn plays_while_held_then_releases_and_stays_silent() {
        let master = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let (mut src, tx) = source(instrument(48_000), master);
        assert!(frames(&mut src, 64).iter().all(|&s| s == 0.0), "silent before any note");
        tx.send(LiveEvent::NoteOn { note: 60, velocity: 127 }).unwrap();
        let on = frames(&mut src, 2_000);
        assert!(on[1_000] > 0.45 && on[1_000] < 0.55, "full level once the attack is over: {}", on[1_000]);
        tx.send(LiveEvent::NoteOff { note: 60 }).unwrap();
        let off = frames(&mut src, (RELEASE_SECS * OUT_RATE as f64) as usize + 200);
        assert!(off[100] > 0.4, "the release fades, it does not cut");
        assert_eq!(*off.last().unwrap(), 0.0, "silent after the release");
        assert!(src.voices.is_empty());
    }

    #[test]
    fn a_note_outside_any_layer_and_all_off() {
        let master = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let (mut src, tx) = source(instrument(48_000), master);
        for n in [48, 60, 64] {
            tx.send(LiveEvent::NoteOn { note: n, velocity: 100 }).unwrap();
        }
        frames(&mut src, 64);
        assert_eq!(src.voices.len(), 3, "every note finds the nearest zone");
        tx.send(LiveEvent::AllOff).unwrap();
        frames(&mut src, (RELEASE_SECS * OUT_RATE as f64) as usize + 100);
        assert!(src.voices.is_empty());
    }

    #[test]
    fn voices_are_capped_and_the_mix_stays_in_full_scale() {
        let master = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let (mut src, tx) = source(instrument(480_000), master);
        for _ in 0..(MAX_VOICES * 3) {
            tx.send(LiveEvent::NoteOn { note: 60, velocity: 127 }).unwrap();
        }
        let out = frames(&mut src, 4_000);
        assert!(src.voices.len() < MAX_VOICES * 2);
        assert!(out.iter().all(|s| s.abs() <= 1.0), "never past full scale");
    }
}
