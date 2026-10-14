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
                "keys" => ("Keys", "An impressionist piano piece, after Debussy: whole-tone washes, added-sixth and ninth chords in parallel motion, a pentatonic cantabile with rubato, rippling arpeggios, one bright climax, a distant close. Every voice has its own level, from ppp to fff."),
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

/// Deterministic jitter (xorshift) so humanized timing and velocities are the same on every run.
struct Humanize(u32);

impl Humanize {
    fn next(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f64 / u32::MAX as f64) * 2.0 - 1.0
    }
    /// A note with timing jitter of ±`jitter` beats and velocity jitter of ±2 (fine-grained
    /// dynamics are written by the piece itself, the jitter only takes the mechanical edge off).
    fn note(&mut self, beat: f64, note: i32, velocity: f64, beats: f64, jitter: f64) -> NoteEvent {
        let b = (beat + self.next() * jitter).max(0.0);
        let v = (velocity + self.next() * 2.0).round().clamp(1.0, 127.0) as u8;
        ev(b, note, v, beats)
    }
}

/// Phrase arch: 0 at both ends, 1 in the middle, `x` in 0..1.
fn arch(x: f64) -> f64 {
    (std::f64::consts::PI * x.clamp(0.0, 1.0)).sin()
}

/// Rubato: a slight periodic stretch so each phrase of `period` beats leans into its end.
fn rubato(t: f64, period: f64, depth: f64) -> f64 {
    let x = (t / period).fract();
    t + depth * (1.0 - (2.0 * std::f64::consts::PI * x).cos()) / 2.0
}

/// A chord rolled from the bass up, each voice `roll` beats after the previous one, with its own
/// velocity (`vels` aligned with `notes`).
fn roll(h: &mut Humanize, out: &mut Vec<NoteEvent>, beat: f64, root: i32, notes: &[i32], vels: &[f64], beats: f64, roll: f64) {
    for (i, (n, v)) in notes.iter().zip(vels).enumerate() {
        let offset = i as f64 * roll;
        out.push(h.note(beat + offset, root + n, *v, (beats - offset).max(0.1), 0.01));
    }
}

/// An impressionist piano piece (about a minute at 120 BPM), after Debussy: whole-tone washes,
/// added-sixth and ninth chords moving in parallel, a pentatonic cantabile, rippling arpeggios,
/// one bright climax and a distant close. Dynamics are written continuously: every voice gets its
/// own level, melodies sit well above their accompaniment, phrases swell and fall in arcs, and
/// the piece spans ppp to fff. Timing has rubato and a light humanization.
fn keys(low: i32, high: i32) -> Vec<NoteEvent> {
    let root = root_near(low, high, 60);
    let mut h = Humanize(0x9E37_79B9);
    let mut out = Vec::new();

    // 1. Brumes (0-24): a ppp pedal, then whole-tone washes rising through two octaves, three
    //    passes, each one a little faster and a little brighter, every pass a swell.
    out.push(h.note(0.0, root - 24, 18.0, 24.0, 0.0));
    out.push(h.note(0.4, root - 17, 14.0, 23.0, 0.0));
    let whole_tone = [0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24];
    for pass in 0..3 {
        let t0 = 1.0 + pass as f64 * 7.5;
        let gap = 0.5 - pass as f64 * 0.08;
        for (i, n) in whole_tone.iter().enumerate() {
            let x = i as f64 / (whole_tone.len() - 1) as f64;
            let v = 16.0 + 22.0 * arch(x) + pass as f64 * 7.0 + x * 6.0;
            out.push(h.note(t0 + i as f64 * gap, root + n, v, 1.4, 0.03));
        }
    }

    // 2. Chant (24-56): a pentatonic cantabile in long values over added-sixth chords that glide in
    //    parallel motion (whole-tone planing). Two phrases of 16 beats, the second one warmer.
    //    Left hand: bass + [root, 3rd, 5th, 6th] shapes transposed as a block, inner voices far
    //    below the melody, the top of each chord slightly ahead of the others.
    let planing: [(f64, i32); 8] = [(0.0, 0), (4.0, 2), (8.0, -3), (12.0, -1), (16.0, 0), (20.0, 2), (24.0, 5), (28.0, 0)];
    for (i, (b, tr)) in planing.iter().enumerate() {
        let t = rubato(24.0 + b, 8.0, 0.35);
        let warmth = if i >= 4 { 8.0 } else { 0.0 };
        let shape = [-24 + tr, -12 + tr, -8 + tr, -5 + tr, -3 + tr];
        roll(&mut h, &mut out, t, root, &shape, &[30.0 + warmth, 22.0 + warmth, 20.0 + warmth, 21.0 + warmth, 26.0 + warmth], 3.9, 0.04);
    }
    // Melody: (beat, interval, length), phrase arcs drive the velocity, with an expressive peak on
    // the long notes and lighter passing notes.
    let chant: [(f64, i32, f64); 22] = [
        (0.0, 16, 2.0), (2.0, 14, 1.0), (3.0, 12, 1.0), (4.0, 9, 3.0), (7.0, 12, 1.0), (8.0, 14, 2.0), (10.0, 16, 0.5), (10.5, 19, 0.5), (11.0, 16, 1.0), (12.0, 14, 4.0),
        (16.0, 21, 2.0), (18.0, 19, 1.0), (19.0, 16, 1.0), (20.0, 14, 2.5), (22.5, 12, 0.5), (23.0, 14, 1.0), (24.0, 16, 2.0), (26.0, 12, 0.67), (26.67, 9, 0.67), (27.33, 7, 0.67), (28.0, 9, 4.0), (30.0, 12, 2.0),
    ];
    for (b, n, len) in chant {
        let phrase = if b < 16.0 { b / 16.0 } else { (b - 16.0) / 16.0 };
        let base = if b < 16.0 { 46.0 } else { 54.0 };
        let long = if len >= 2.0 { 8.0 } else if len < 1.0 { -6.0 } else { 0.0 };
        let v = base + 30.0 * arch(phrase) + long;
        out.push(h.note(rubato(24.0 + b, 8.0, 0.35), root + n, v, len * 0.95, 0.03));
    }

    // 3. Reflets (56-80): rippling pentatonic sextuplets alternating between the hands, pp, the
    //    dynamics breathing in slow waves while a few melody notes surface above the water. Two
    //    pentatonic colours (major then its flat-six shade), building to the climax.
    let ripple_a = [0, 2, 4, 7, 9, 12, 14, 16, 19, 21, 24, 21, 19, 16, 14, 12, 9, 7, 4, 2];
    let ripple_b = [0, 3, 5, 7, 10, 12, 15, 17, 19, 22, 24, 22, 19, 17, 15, 12, 10, 7, 5, 3];
    let mut i = 0usize;
    let mut t: f64 = 56.0;
    while t < 80.0 {
        let shape = if ((t - 56.0) / 8.0) as i32 % 2 == 0 { &ripple_a } else { &ripple_b };
        let n = shape[i % shape.len()];
        let x = (t - 56.0) / 24.0;
        let wave = 0.5 + 0.5 * (t * 0.9).sin();
        let v = 20.0 + 14.0 * wave + 40.0 * x * x;
        out.push(h.note(t, root - 12 + n, v, 0.3, 0.012));
        if i % 12 == 0 {
            // A melody note surfaces every two beats, held over the ripple, clearly above it.
            out.push(h.note(t, root + 12 + [12, 14, 16, 19, 21, 24][(i / 12) % 6], v + 34.0, 2.2, 0.02));
        }
        if i % 24 == 0 {
            out.push(h.note(t, root - 24 + [0, -3, -5, 2][(i / 24) % 4], v + 12.0, 3.9, 0.0));
        }
        t += 1.0 / 6.0;
        i += 1;
    }

    // 4. Éclat (80-92): the climax. Parallel ninth chords sweep down the whole-tone scale, ff to
    //    fff, rolled wide, with the bass doubled in octaves; each chord a shade softer than the
    //    last after the peak, like light fading on the water.
    let ninth = [0, 4, 7, 11, 14];
    for (k, tr) in [12, 10, 8, 6, 4, 2].iter().enumerate() {
        let t = 80.0 + k as f64 * 2.0;
        let peak = if k <= 1 { 127.0 } else { 127.0 - (k as f64 - 1.0) * 7.0 };
        out.push(h.note(t, root - 24 + tr, peak - 10.0, 1.9, 0.0));
        out.push(h.note(t, root - 12 + tr, peak - 14.0, 1.9, 0.0));
        let notes: Vec<i32> = ninth.iter().map(|n| n + tr).collect();
        roll(&mut h, &mut out, t, root, &notes, &[peak - 12.0, peak - 16.0, peak - 14.0, peak - 6.0, peak], 1.9, 0.03);
        // Echo of the chord on the off-beat, much softer.
        roll(&mut h, &mut out, t + 1.0, root + 12, &notes, &[peak - 50.0, peak - 54.0, peak - 52.0, peak - 46.0, peak - 42.0], 0.8, 0.02);
    }

    // 5. Lointain (92-124): the cantabile returns an octave higher, pp, over one unmoving chord,
    //    each phrase quieter than the last, and the piece closes on a maj7(#11) held into silence
    //    with a ppp note floating on top.
    let t0 = 92.0;
    roll(&mut h, &mut out, t0, root, &[-24, -12, -5, -1, 4], &[24.0, 18.0, 16.0, 17.0, 20.0], 16.0, 0.08);
    for (b, n, len) in &chant[..10] {
        let x = b / 16.0;
        let v = 24.0 + 16.0 * arch(x) - x * 8.0;
        out.push(h.note(rubato(t0 + b, 8.0, 0.5), root + 12 + n, v, len * 0.95, 0.04));
    }
    let t1 = t0 + 17.0;
    roll(&mut h, &mut out, t1, root, &[-24, -12, -5, 0, 4, 11, 18], &[20.0, 14.0, 12.0, 13.0, 15.0, 17.0, 22.0], 14.0, 0.14);
    out.push(h.note(t1 + 3.0, root + 28, 10.0, 11.0, 0.0));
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
    fn keys_is_a_piece_with_fine_dynamics_chords_and_rhythmic_variety() {
        let ev = build("keys", 21, 108).unwrap();
        let end_beats = ev.iter().map(|e| e.beat + e.beats).fold(0.0, f64::max);
        assert!((110.0..=140.0).contains(&end_beats), "{end_beats} beats");
        let vmin = ev.iter().map(|e| e.velocity).min().unwrap();
        let vmax = ev.iter().map(|e| e.velocity).max().unwrap();
        assert!(vmin <= 12 && vmax >= 125, "ppp to fff: {vmin}..{vmax}");
        // Fine dynamics: most of the 1..127 range is actually used, not a handful of fixed levels.
        let distinct: std::collections::BTreeSet<u8> = ev.iter().map(|e| e.velocity).collect();
        assert!(distinct.len() >= 90, "{} distinct velocities", distinct.len());
        // Chords: at least five voices starting within a short roll somewhere.
        let five_voices = ev.windows(5).any(|w| w[4].beat - w[0].beat < 0.2);
        assert!(five_voices, "spread chords are present");
        // Rhythm: sextuplets, long held notes, and rubato (notes off the quarter grid) all occur.
        assert!(ev.iter().any(|e| e.beats <= 0.35));
        assert!(ev.iter().any(|e| e.beats >= 10.0));
        let off_grid = ev.iter().filter(|e| (e.beat * 4.0).fract().min(1.0 - (e.beat * 4.0).fract()) > 0.1).count();
        assert!(off_grid > 60, "{off_grid} notes off the sixteenth grid");
        // Deterministic: the same piece every time.
        assert_eq!(ev, build("keys", 21, 108).unwrap());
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
