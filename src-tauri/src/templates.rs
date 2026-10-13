//! Note sequences used to audition a multi-sample. A template is built for the key range of the
//! multi-sample being previewed, so a bass and a piano get the same musical material in their
//! own register.

use serde::{Deserialize, Serialize};

/// One note of a sequence, in beats (quarter notes).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NoteEvent {
    pub beat: f64,
    pub note: u8,
    pub velocity: u8,
    /// Length in beats.
    pub beats: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateInfo {
    pub id: String,
    pub title: String,
    pub description: String,
}

pub const TEMPLATE_IDS: [&str; 5] = ["keys", "bass", "pads", "chromatic", "velocity_ramp"];

pub fn list() -> Vec<TemplateInfo> {
    TEMPLATE_IDS
        .iter()
        .map(|id| {
            let (title, description) = match *id {
                "keys" => ("Keys", "Rising scale with growing velocity, one note from pp to ff, then chords with mixed velocities. Shows the velocity layers."),
                "bass" => ("Bass", "Low riff, short then held notes across octaves. Shows downward transposition and loops."),
                "pads" => ("Pads", "Six chords held 8 seconds each, overlapping, about 50 seconds in all. Shows loops and crossfades."),
                "chromatic" => ("Chromatic", "Every semitone of the range at fixed velocity. Spots a wrong key zone or a missing sample."),
                _ => ("Velocity ramp", "One note, 16 velocities from 8 to 127. Checks the velocity layer thresholds."),
            };
            TemplateInfo { id: id.to_string(), title: title.into(), description: description.into() }
        })
        .collect()
}

fn ev(beat: f64, note: i32, velocity: u8, beats: f64) -> NoteEvent {
    NoteEvent { beat, note: note.clamp(0, 127) as u8, velocity, beats }
}

/// Builds the sequence `id` for a multi-sample spanning `low..=high` (MIDI). Notes outside the
/// range are folded back by octaves (clamped when the range is narrower than an octave) so every
/// template stays inside what the multi-sample covers.
pub fn build(id: &str, low: u8, high: u8) -> Result<Vec<NoteEvent>, String> {
    let (low, high) = (low.min(high) as i32, high.max(low) as i32);
    let mut events = match id {
        "keys" => keys(low, high),
        "bass" => bass(low, high),
        "pads" => pads(low, high),
        "chromatic" => chromatic(low, high),
        "velocity_ramp" => velocity_ramp(low, high),
        other => return Err(format!("unknown template {other}")),
    };
    for e in &mut events {
        let mut n = e.note as i32;
        while n < low && n + 12 <= high {
            n += 12;
        }
        while n > high && n - 12 >= low {
            n -= 12;
        }
        // A range narrower than an octave cannot fold: clamp, the preview still plays something.
        e.note = n.clamp(low, high) as u8;
    }
    events.sort_by(|a, b| a.beat.partial_cmp(&b.beat).unwrap().then(a.note.cmp(&b.note)));
    Ok(events)
}

/// A root inside the range, near `preferred` (MIDI), snapped so a two-octave phrase fits.
fn root_near(low: i32, high: i32, preferred: i32) -> i32 {
    let mut r = preferred;
    while r < low {
        r += 12;
    }
    while r > high {
        r -= 12;
    }
    r.clamp(low, high)
}

fn keys(low: i32, high: i32) -> Vec<NoteEvent> {
    let root = root_near(low, high, 60);
    let mut out = Vec::new();
    // 1. Major scale over two octaves, velocity climbing 40 → 127.
    let scale = [0, 2, 4, 5, 7, 9, 11, 12, 14, 16, 17, 19, 21, 23, 24];
    for (i, step) in scale.iter().enumerate() {
        let v = 40 + ((127 - 40) * i / (scale.len() - 1)) as u8;
        out.push(ev(i as f64 * 0.5, root + step, v, 0.45));
    }
    let mut t = scale.len() as f64 * 0.5 + 1.0;
    // 2. One note repeated pp → ff.
    for (i, v) in [16u8, 32, 48, 64, 80, 96, 112, 127].iter().enumerate() {
        out.push(ev(t + i as f64 * 0.5, root + 7, *v, 0.45));
    }
    t += 5.0;
    // 3. Chords, 4 voices, mixed velocities: I – vi – IV – V, then I held.
    let chords: [[i32; 4]; 5] = [[0, 4, 7, 12], [-3, 0, 4, 9], [-7, -3, 0, 5], [-5, -1, 2, 7], [0, 4, 7, 12]];
    let vels: [[u8; 4]; 5] = [[70, 90, 80, 100], [60, 75, 85, 95], [96, 70, 80, 110], [80, 100, 90, 120], [90, 105, 115, 127]];
    for (c, (chord, vel)) in chords.iter().zip(vels.iter()).enumerate() {
        let len = if c == 4 { 4.0 } else { 1.9 };
        for (n, v) in chord.iter().zip(vel.iter()) {
            out.push(ev(t + c as f64 * 2.0, root + n, *v, len));
        }
    }
    out
}

fn bass(low: i32, high: i32) -> Vec<NoteEvent> {
    let root = root_near(low, high, 36);
    let mut out = Vec::new();
    // Staccato riff.
    let riff = [(0.0, 0), (0.5, 0), (1.0, 7), (1.5, 0), (2.0, 10), (2.5, 7), (3.0, 5), (3.5, 3)];
    for pass in 0..2 {
        for (b, n) in riff {
            out.push(ev(pass as f64 * 4.0 + b, root + n, if pass == 0 { 100 } else { 120 }, 0.3));
        }
    }
    let mut t = 8.5;
    // Held notes across octaves, with a slide of velocity.
    for (i, n) in [0, 12, -12, 7, 19, 0].iter().enumerate() {
        out.push(ev(t, root + n, 90 + (i as u8 * 6), 1.8));
        t += 2.0;
    }
    // Legato line.
    for (i, n) in [0, 2, 3, 5, 7, 5, 3, 2, 0].iter().enumerate() {
        out.push(ev(t + i as f64 * 0.75, root + n, 110, 0.8));
    }
    out
}

fn pads(low: i32, high: i32) -> Vec<NoteEvent> {
    let root = root_near(low, high, 55);
    // Six chords, each held 16 beats (8 s at 120 BPM), every chord starting 12 beats after the
    // previous so they overlap by a bar; the last one is held 24 beats to let loops settle.
    let chords: [[i32; 4]; 6] = [[0, 4, 7, 11], [-2, 2, 5, 9], [-4, 0, 3, 7], [-5, -1, 2, 7], [-7, -3, 0, 4], [0, 4, 7, 11]];
    let mut out = Vec::new();
    for (c, chord) in chords.iter().enumerate() {
        let t = c as f64 * 12.0;
        let hold = if c == chords.len() - 1 { 24.0 } else { 16.0 };
        for (i, n) in chord.iter().enumerate() {
            // Staggered attacks and velocities, so layers and crossfades are heard one voice at a time.
            out.push(ev(t + i as f64 * 0.5, root + n, 60 + (i as u8 * 12), hold - i as f64 * 0.5));
        }
    }
    out
}

fn chromatic(low: i32, high: i32) -> Vec<NoteEvent> {
    (low..=high).enumerate().map(|(i, n)| ev(i as f64 * 0.25, n, 100, 0.22)).collect()
}

fn velocity_ramp(low: i32, high: i32) -> Vec<NoteEvent> {
    let note = root_near(low, high, 60);
    (0..16u32)
        .map(|i| ev(i as f64 * 0.5, note, (8.0 + i as f64 * (119.0 / 15.0)).round() as u8, 0.45))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_stays_inside_the_range_and_is_sorted() {
        for id in TEMPLATE_IDS {
            for (low, high) in [(21u8, 108u8), (24, 48), (60, 72), (36, 36)] {
                let ev = build(id, low, high).unwrap();
                assert!(!ev.is_empty(), "{id} {low}-{high}");
                assert!(ev.iter().all(|e| e.note >= low && e.note <= high), "{id} {low}-{high}: {:?}", ev.iter().map(|e| e.note).collect::<Vec<_>>());
                assert!(ev.windows(2).all(|w| w[0].beat <= w[1].beat));
                assert!(ev.iter().all(|e| e.beats > 0.0 && e.velocity >= 1));
            }
        }
        assert!(build("nope", 0, 127).is_err());
    }

    #[test]
    fn velocity_ramp_goes_from_8_to_127_on_one_note() {
        let ev = build("velocity_ramp", 21, 108).unwrap();
        assert_eq!(ev.len(), 16);
        assert_eq!(ev[0].velocity, 8);
        assert_eq!(ev[15].velocity, 127);
        assert!(ev.iter().all(|e| e.note == 60));
    }

    #[test]
    fn pads_last_about_fifty_seconds_at_120_bpm() {
        let ev = build("pads", 21, 108).unwrap();
        let end_beats = ev.iter().map(|e| e.beat + e.beats).fold(0.0, f64::max);
        assert!((80.0..=90.0).contains(&end_beats), "{end_beats} beats");
        assert!(ev.iter().all(|e| e.beats >= 14.0), "every pad note is held long");
    }

    #[test]
    fn chromatic_covers_every_semitone_once() {
        let ev = build("chromatic", 40, 52).unwrap();
        assert_eq!(ev.iter().map(|e| e.note).collect::<Vec<_>>(), (40..=52).collect::<Vec<u8>>());
    }

    #[test]
    fn list_matches_ids() {
        assert_eq!(list().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), TEMPLATE_IDS);
    }
}
