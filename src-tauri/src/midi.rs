//! Standard MIDI file generation for a [`Plan`] (crate `midly`).
//!
//! Single track, PPQ 480, tempo from the plan's BPM. One marker meta event per
//! note (placed at the first slot of that note). The Live set must run at the
//! same BPM as the plan for the plan.json timings to match the render.
//!
//! Live ignores the end-of-track and ends an imported clip at the last note-off (rounded up to the
//! bar), which would cut the last release. So the file ends with an **end note** ([`end_note`]): a
//! short note at the top of the keyboard and the lowest velocity, ending at the plan's `total_secs`,
//! after every slicing window: exporting the whole clip keeps the last tail, and Slice never sees it.

use std::path::Path;

use midly::num::{u15, u24, u28, u4, u7};
use midly::{Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind};

use crate::plan::Plan;

pub const PPQ: u16 = 480;
/// The end note: G9, the top of the MIDI range (keyswitches sit at the bottom), velocity 1 (0 would
/// be a note-off), a sixteenth long.
pub const END_NOTE: u8 = 127;
pub const END_VELOCITY: u8 = 1;
const END_NOTE_TICKS: u32 = PPQ as u32 / 4;

/// Ticks of the end note's on and off: its off at `total_secs`, its on after the last slot's slicing
/// window (pushed later, with its off, when a very short note, release and guard leave no room).
pub fn end_note(plan: &Plan) -> (u32, u32) {
    let bpm = plan.params.bpm;
    let window_end = plan.slots.last().map_or(0.0, |s| s.start + s.note_len + s.release + crate::slice::WINDOW_POST);
    let on = secs_to_ticks(plan.total_secs, bpm).saturating_sub(END_NOTE_TICKS).max(secs_to_ticks(window_end, bpm) + 1);
    (on, on + END_NOTE_TICKS)
}

fn secs_to_ticks(secs: f64, bpm: f64) -> u32 {
    (secs * bpm / 60.0 * PPQ as f64).round() as u32
}

/// Absolute-time event, before conversion to delta times.
struct AbsEvent<'a> {
    tick: u32,
    /// Sort key within the same tick: markers, then note-offs, then note-ons.
    order: u8,
    kind: TrackEventKind<'a>,
}

/// Builds the MIDI file bytes for the plan.
pub fn plan_to_midi_bytes(plan: &Plan) -> Vec<u8> {
    let bpm = plan.params.bpm;
    let marker_names: Vec<String> = plan
        .pitches
        .iter()
        .map(|&p| crate::notes::note_name(p))
        .collect();

    let mut events: Vec<AbsEvent> = Vec::with_capacity(plan.slots.len() * 2 + 8);
    let micros_per_beat = (60_000_000.0 / bpm).round() as u32;
    events.push(AbsEvent {
        tick: 0,
        order: 0,
        kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(micros_per_beat))),
    });
    events.push(AbsEvent {
        tick: 0,
        order: 0,
        kind: TrackEventKind::Meta(MetaMessage::TrackName(b"Tontools")),
    });

    let mut last_pitch: Option<u8> = None;
    for slot in &plan.slots {
        let on_tick = secs_to_ticks(slot.start, bpm);
        let off_tick = secs_to_ticks(slot.start + slot.note_len, bpm);
        if last_pitch != Some(slot.pitch) {
            last_pitch = Some(slot.pitch);
            let idx = plan.pitches.iter().position(|&p| p == slot.pitch).unwrap();
            events.push(AbsEvent {
                tick: on_tick,
                order: 0,
                kind: TrackEventKind::Meta(MetaMessage::Marker(marker_names[idx].as_bytes())),
            });
        }
        events.push(AbsEvent {
            tick: on_tick,
            order: 2,
            kind: TrackEventKind::Midi {
                channel: u4::new(0),
                message: MidiMessage::NoteOn {
                    key: u7::new(slot.pitch),
                    vel: u7::new(slot.velocity),
                },
            },
        });
        events.push(AbsEvent {
            tick: off_tick,
            order: 1,
            kind: TrackEventKind::Midi {
                channel: u4::new(0),
                message: MidiMessage::NoteOff {
                    key: u7::new(slot.pitch),
                    vel: u7::new(0),
                },
            },
        });
    }
    let (end_on, end_off) = end_note(plan);
    events.push(AbsEvent {
        tick: end_on,
        order: 2,
        kind: TrackEventKind::Midi {
            channel: u4::new(0),
            message: MidiMessage::NoteOn { key: u7::new(END_NOTE), vel: u7::new(END_VELOCITY) },
        },
    });
    events.push(AbsEvent {
        tick: end_off,
        order: 1,
        kind: TrackEventKind::Midi {
            channel: u4::new(0),
            message: MidiMessage::NoteOff { key: u7::new(END_NOTE), vel: u7::new(0) },
        },
    });
    events.push(AbsEvent {
        tick: end_off.max(secs_to_ticks(plan.total_secs, bpm)),
        order: 3,
        kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
    });
    events.sort_by_key(|e| (e.tick, e.order));

    let mut track = Vec::with_capacity(events.len());
    let mut cursor = 0u32;
    for e in events {
        track.push(TrackEvent {
            delta: u28::new(e.tick - cursor),
            kind: e.kind,
        });
        cursor = e.tick;
    }

    let smf = Smf {
        header: Header::new(Format::SingleTrack, Timing::Metrical(u15::new(PPQ))),
        tracks: vec![track],
    };
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes).expect("writing to a Vec cannot fail");
    bytes
}

pub fn write_midi(plan: &Plan, path: &Path) -> std::io::Result<()> {
    std::fs::write(path, plan_to_midi_bytes(plan))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{build_plan, PlanParams};

    #[test]
    fn midi_round_trips_notes_markers_and_length() {
        let plan = build_plan(&PlanParams::default()).unwrap();
        let bytes = plan_to_midi_bytes(&plan);
        let smf = Smf::parse(&bytes).unwrap();
        assert_eq!(smf.tracks.len(), 1);

        let mut tick = 0u32;
        let mut note_ons = 0;
        let mut markers = Vec::new();
        let mut end = 0;
        let mut last_off = (0u8, 0u32);
        for ev in &smf.tracks[0] {
            tick += ev.delta.as_int();
            match ev.kind {
                TrackEventKind::Midi {
                    message: MidiMessage::NoteOn { key, vel },
                    ..
                } => {
                    note_ons += 1;
                    if note_ons == 1 {
                        assert_eq!(key.as_int(), 21);
                        assert_eq!(vel.as_int(), 8);
                        assert_eq!(tick, PPQ as u32 * 2); // 1 s at 120 BPM
                    }
                }
                TrackEventKind::Midi {
                    message: MidiMessage::NoteOff { key, .. },
                    ..
                } => last_off = (key.as_int(), tick),
                TrackEventKind::Meta(MetaMessage::Marker(m)) => {
                    markers.push(String::from_utf8(m.to_vec()).unwrap())
                }
                TrackEventKind::Meta(MetaMessage::EndOfTrack) => end = tick,
                _ => {}
            }
        }
        assert_eq!(note_ons, 481, "480 slots + the end note");
        assert_eq!(last_off, (END_NOTE, secs_to_ticks(plan.total_secs, 120.0)), "the end note is the last note-off, at total_secs");
        assert_eq!(markers.len(), 30);
        assert_eq!(markers[0], "A0");
        assert_eq!(markers[29], "C8");
        assert_eq!(end, secs_to_ticks(plan.total_secs, 120.0));
    }

    #[test]
    fn the_end_note_comes_after_every_slicing_window() {
        let ticks = |secs: f64, bpm: f64| secs_to_ticks(secs, bpm);
        for params in [
            PlanParams::default(),
            // No room at all after the last window: the end note is pushed past it.
            PlanParams { note_len: 0.1, release: 0.0, guard: 0.0, ..PlanParams::default() },
            PlanParams { bpm: 87.0, ..PlanParams::default() },
        ] {
            let plan = build_plan(&params).unwrap();
            let (on, off) = end_note(&plan);
            let last = plan.slots.last().unwrap();
            let window_end = last.start + last.note_len + last.release + crate::slice::WINDOW_POST;
            assert!(on > ticks(window_end, params.bpm), "after the last window");
            assert!(off >= ticks(plan.total_secs, params.bpm), "the clip reaches total_secs");
            assert_eq!(off - on, END_NOTE_TICKS);
        }
    }
}
