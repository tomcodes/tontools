//! Record Test: Tontools plays a note on a MIDI output and records an audio input at the same time,
//! the first brick of a multi-sample recorded live (a hardware instrument, or Live listening to MIDI).
//!
//! One note, played at three velocities ([`VELOCITIES`]), each held `note_secs` then followed by
//! `gap_secs` of silence, after [`PRE_ROLL_SECS`] of silence used to measure the input's noise floor.
//! The input is recorded at 48 kHz when the device offers it (its own rate otherwise, reported), every
//! channel, to a 32-bit float WAV. The moment each note is sent is noted as a frame of the recording
//! (frames received at the last input callback + the time since it), so the report can say how long
//! the sound took to arrive and how loud it was.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use midir::{MidiOutput, MidiOutputConnection};
use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rodio::cpal::{self, FromSample, SampleFormat, SampleRate, SizedSample, StreamConfig};
use serde::{Deserialize, Serialize};

use crate::midi_in::same_device;

/// Name this app gives itself to the MIDI system.
const CLIENT: &str = "Tontools";
/// The velocities the note is played at, softest first.
pub const VELOCITIES: [u8; 3] = [40, 80, 127];
/// Silence recorded before the first note: the noise floor is measured there.
pub const PRE_ROLL_SECS: f64 = 1.0;
/// Start of the input left out of the noise measurement (a stream may open with a click).
const NOISE_SKIP_SECS: f64 = 0.1;
/// Rate asked of the audio input, the Tonverk's.
const RATE: u32 = 48_000;
/// How long the input may stay silent (no callback at all) once started.
const FIRST_AUDIO_TIMEOUT: Duration = Duration::from_secs(3);
/// Lowest level counted as the sound of a note, as Slice's attack threshold (−60 dBFS)…
const ONSET_FLOOR: f32 = 0.001;
/// …or this much above the noise floor's peak (+6 dB) when the input is noisier.
const ONSET_OVER_NOISE: f32 = 2.0;

#[derive(Debug, Clone, Deserialize)]
pub struct TestParams {
    /// MIDI output port, as listed by [`list_outputs`].
    pub midi_out: String,
    /// MIDI channel, 1..16.
    pub channel: u8,
    /// Audio input device, the system's default when `None`.
    pub audio_in: Option<String>,
    pub note: u8,
    pub note_secs: f64,
    pub gap_secs: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioInput {
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestProgress {
    pub phase: String,
    pub elapsed: f64,
    pub total: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NoteResult {
    pub velocity: u8,
    /// When the note was sent, in seconds from the start of the recording.
    pub sent_secs: f64,
    /// How long after it was sent its sound arrived (`None`: no sound above the threshold).
    pub onset_ms: Option<f64>,
    /// Peak level between this note and the next, dBFS (`None`: digital silence).
    pub peak_db: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestResult {
    pub path: PathBuf,
    pub midi_out: String,
    pub audio_in: String,
    pub rate: u32,
    pub channels: u16,
    pub sample_format: String,
    pub secs: f64,
    /// Noise floor before the first note: RMS and peak, dBFS (`None`: digital silence).
    pub noise_rms_db: Option<f64>,
    pub noise_peak_db: Option<f64>,
    /// Level a note had to pass to count as sounding, dBFS.
    pub onset_threshold_db: f64,
    pub peak_db: Option<f64>,
    pub clipped: bool,
    /// Errors the input reported while recording (overruns: lost audio).
    pub input_errors: u32,
    pub notes: Vec<NoteResult>,
}

/// Level in dBFS, `None` for digital silence.
fn db(x: f32) -> Option<f64> {
    (x > 0.0).then(|| 20.0 * (x as f64).log10())
}

pub fn note_on(channel: u8, note: u8, velocity: u8) -> [u8; 3] {
    [0x90 | (channel.clamp(1, 16) - 1), note & 0x7f, velocity & 0x7f]
}

pub fn note_off(channel: u8, note: u8) -> [u8; 3] {
    [0x80 | (channel.clamp(1, 16) - 1), note & 0x7f, 0]
}

/// CC 123, all notes off.
pub fn all_notes_off(channel: u8) -> [u8; 3] {
    [0xb0 | (channel.clamp(1, 16) - 1), 123, 0]
}

/// The MIDI output ports present, by name (ALSA's "Midi Through" left out).
pub fn list_outputs() -> Result<Vec<String>, String> {
    let out = MidiOutput::new(CLIENT).map_err(|e| format!("MIDI is not available: {e}"))?;
    Ok(out.ports().iter().filter_map(|p| out.port_name(p).ok()).filter(|n| !n.starts_with("Midi Through")).collect())
}

/// The audio input devices, the default one first.
pub fn list_inputs() -> Result<Vec<AudioInput>, String> {
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| d.name().ok());
    let devices = host.input_devices().map_err(|e| format!("cannot list the audio inputs: {e}"))?;
    let mut list: Vec<AudioInput> = devices
        .filter_map(|d| d.name().ok())
        .map(|name| AudioInput { is_default: Some(&name) == default.as_ref(), name })
        .collect();
    list.sort_by_key(|i| !i.is_default);
    Ok(list)
}

/// A MIDI output that releases every note of its channel when dropped, even on an error halfway.
struct Out {
    conn: Option<MidiOutputConnection>,
    channel: u8,
}

impl Out {
    fn open(name: &str, channel: u8) -> Result<(Self, String), String> {
        let out = MidiOutput::new(CLIENT).map_err(|e| format!("MIDI is not available: {e}"))?;
        let ports = out.ports();
        let found = ports.iter().find_map(|p| out.port_name(p).ok().filter(|n| same_device(n, name)).map(|n| (p.clone(), n)));
        let (port, full) = found.ok_or_else(|| format!("{name}: MIDI output not found (unplugged?)"))?;
        let conn = out.connect(&port, "record-test").map_err(|e| format!("cannot open {full}: {e}"))?;
        Ok((Out { conn: Some(conn), channel }, full))
    }

    fn send(&mut self, msg: &[u8]) -> Result<(), String> {
        self.conn.as_mut().expect("open").send(msg).map_err(|e| format!("cannot send MIDI: {e}"))
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        if let Some(mut conn) = self.conn.take() {
            let _ = conn.send(&all_notes_off(self.channel));
            conn.close();
        }
    }
}

/// What the input callback fills: interleaved samples, and when the last block arrived.
struct Capture {
    samples: Vec<f32>,
    channels: usize,
    last: Option<(u64, Instant)>,
}

impl Capture {
    /// The frame of the recording being captured now: frames received + time since the last block.
    fn now_frame(&self, rate: u32) -> u64 {
        match self.last {
            Some((frames, at)) => frames + (at.elapsed().as_secs_f64() * rate as f64) as u64,
            None => 0,
        }
    }
}

fn format_rank(f: SampleFormat) -> Option<u8> {
    match f {
        SampleFormat::F32 => Some(0),
        SampleFormat::I32 => Some(1),
        SampleFormat::I16 => Some(2),
        SampleFormat::U16 => Some(3),
        _ => None,
    }
}

/// 48 kHz when the device offers it (stereo first, then mono, then more channels; float first),
/// else its default configuration.
fn pick_config(device: &cpal::Device) -> Result<(StreamConfig, SampleFormat), String> {
    let ranges: Vec<_> = device.supported_input_configs().map(|r| r.collect()).unwrap_or_default();
    let at48 = ranges
        .into_iter()
        .filter(|r| r.min_sample_rate().0 <= RATE && r.max_sample_rate().0 >= RATE)
        .filter_map(|r| format_rank(r.sample_format()).map(|rank| (r, rank)))
        .min_by_key(|(r, rank)| (match r.channels() { 2 => 0, 1 => 1, _ => 2 }, *rank));
    if let Some((r, _)) = at48 {
        let c = r.with_sample_rate(SampleRate(RATE));
        return Ok((c.config(), c.sample_format()));
    }
    let c = device.default_input_config().map_err(|e| format!("the audio input gives no format: {e}"))?;
    Ok((c.config(), c.sample_format()))
}

fn build<T>(device: &cpal::Device, config: &StreamConfig, cap: Arc<Mutex<Capture>>, errors: Arc<AtomicU32>) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut c = cap.lock().unwrap();
                c.samples.extend(data.iter().map(|&s| f32::from_sample_(s)));
                let frames = (c.samples.len() / c.channels) as u64;
                c.last = Some((frames, Instant::now()));
            },
            move |e| {
                errors.fetch_add(1, Ordering::Relaxed);
                eprintln!("tontools: record test input: {e}");
            },
            None,
        )
        .map_err(|e| format!("cannot open the audio input: {e}"))
}

/// Levels measured on a recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub noise_rms: f32,
    pub noise_peak: f32,
    pub threshold: f32,
    pub peak: f32,
    /// Per note: first frame above the threshold (from the frame it was sent at) and peak level.
    pub notes: Vec<(Option<u64>, f32)>,
}

/// Measures `samples` (interleaved, `channels`) where notes were sent at the frames `sends` (ascending):
/// the noise before the first one, then each note's onset and peak up to the next one.
pub fn analyse(samples: &[f32], channels: usize, rate: u32, sends: &[u64]) -> Analysis {
    let channels = channels.max(1);
    let frames = (samples.len() / channels) as u64;
    let level = |i: u64| samples[i as usize * channels..(i as usize + 1) * channels].iter().fold(0f32, |m, s| m.max(s.abs()));
    let noise_from = ((NOISE_SKIP_SECS * rate as f64) as u64).min(frames);
    let noise_to = sends.first().copied().unwrap_or(frames).min(frames).max(noise_from);
    let (mut sum, mut noise_peak) = (0f64, 0f32);
    for i in noise_from..noise_to {
        noise_peak = noise_peak.max(level(i));
    }
    let noise_samples = &samples[noise_from as usize * channels..noise_to as usize * channels];
    for s in noise_samples {
        sum += (*s as f64) * (*s as f64);
    }
    let noise_rms = if noise_samples.is_empty() { 0.0 } else { (sum / noise_samples.len() as f64).sqrt() as f32 };
    let threshold = ONSET_FLOOR.max(noise_peak * ONSET_OVER_NOISE);
    let mut peak = 0f32;
    let notes = sends
        .iter()
        .enumerate()
        .map(|(k, &from)| {
            let to = sends.get(k + 1).copied().unwrap_or(frames).min(frames);
            let from = from.min(to);
            let onset = (from..to).find(|&i| level(i) > threshold);
            let p = (from..to).fold(0f32, |m, i| m.max(level(i)));
            peak = peak.max(p);
            (onset.map(|o| o - from), p)
        })
        .collect();
    Analysis { noise_rms, noise_peak, threshold, peak, notes }
}

/// Total length of a test, in seconds.
pub fn total_secs(p: &TestParams) -> f64 {
    PRE_ROLL_SECS + VELOCITIES.len() as f64 * (p.note_secs + p.gap_secs)
}

pub fn validate(p: &TestParams) -> Result<(), String> {
    if !(1..=16).contains(&p.channel) {
        return Err("the MIDI channel must be 1 to 16".into());
    }
    if p.note > 127 {
        return Err("the note must be 0 to 127".into());
    }
    if !(0.1..=30.0).contains(&p.note_secs) || !(0.2..=30.0).contains(&p.gap_secs) {
        return Err("note length 0.1 to 30 s, silence after 0.2 to 30 s".into());
    }
    if p.midi_out.trim().is_empty() {
        return Err("choose a MIDI output".into());
    }
    Ok(())
}

/// Plays the test and records it into `dir/test-<time>.wav`.
pub fn run(p: &TestParams, dir: &Path, progress: impl Fn(&TestProgress)) -> Result<TestResult, String> {
    validate(p)?;
    let total = total_secs(p);
    let (mut out, midi_name) = Out::open(&p.midi_out, p.channel)?;

    let host = cpal::default_host();
    let device = match &p.audio_in {
        Some(name) => host
            .input_devices()
            .map_err(|e| format!("cannot list the audio inputs: {e}"))?
            .find(|d| d.name().ok().as_deref() == Some(name.as_str()))
            .ok_or_else(|| format!("{name}: audio input not found"))?,
        None => host.default_input_device().ok_or("no audio input")?,
    };
    let audio_name = device.name().unwrap_or_else(|_| "audio input".into());
    let (config, format) = pick_config(&device)?;
    let rate = config.sample_rate.0;
    let channels = config.channels as usize;
    let cap = Arc::new(Mutex::new(Capture {
        samples: Vec::with_capacity(((total + 1.0) * rate as f64) as usize * channels),
        channels,
        last: None,
    }));
    let errors = Arc::new(AtomicU32::new(0));
    let stream = match format {
        SampleFormat::F32 => build::<f32>(&device, &config, cap.clone(), errors.clone()),
        SampleFormat::I32 => build::<i32>(&device, &config, cap.clone(), errors.clone()),
        SampleFormat::I16 => build::<i16>(&device, &config, cap.clone(), errors.clone()),
        SampleFormat::U16 => build::<u16>(&device, &config, cap.clone(), errors.clone()),
        other => Err(format!("audio input format {other} is not supported")),
    }?;
    stream.play().map_err(|e| format!("cannot start the audio input: {e}"))?;

    let report = |phase: &str, start: Instant| progress(&TestProgress { phase: phase.into(), elapsed: start.elapsed().as_secs_f64(), total });
    let waiting = Instant::now();
    report("Waiting for the audio input", waiting);
    while cap.lock().unwrap().last.is_none() {
        if waiting.elapsed() > FIRST_AUDIO_TIMEOUT {
            return Err(format!("nothing comes from {audio_name}: is another program using it?"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    // Waits `secs`, reporting the phase about every 100 ms.
    let start = Instant::now();
    let wait = |secs: f64, phase: &str| {
        let until = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < until {
            report(phase, start);
            std::thread::sleep((until - Instant::now()).min(Duration::from_millis(100)));
        }
    };
    let first_frame = cap.lock().unwrap().now_frame(rate);
    wait(PRE_ROLL_SECS, "Measuring the noise floor");
    let mut sends = Vec::with_capacity(VELOCITIES.len());
    for v in VELOCITIES {
        let frame = cap.lock().unwrap().now_frame(rate);
        out.send(&note_on(p.channel, p.note, v))?;
        sends.push(frame);
        wait(p.note_secs, &format!("Playing velocity {v}"));
        out.send(&note_off(p.channel, p.note))?;
        wait(p.gap_secs, &format!("Recording the release of velocity {v}"));
    }
    drop(out);
    drop(stream);
    report("Saving the recording", start);

    let samples = std::mem::take(&mut cap.lock().unwrap().samples);
    // The recording starts at the first frame of the test (blocks received while waiting are dropped).
    let skip = (first_frame as usize * channels).min(samples.len());
    let samples = &samples[skip..];
    let sends: Vec<u64> = sends.iter().map(|f| f - first_frame).collect();
    let a = analyse(samples, channels, rate, &sends);

    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let path = dir.join(format!("test-{stamp}.wav"));
    let spec = hound::WavSpec { channels: channels as u16, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&path, spec).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    for &s in samples {
        w.write_sample(s).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    w.finalize().map_err(|e| format!("cannot write {}: {e}", path.display()))?;

    let notes = VELOCITIES
        .iter()
        .zip(&sends)
        .zip(&a.notes)
        .map(|((&velocity, &sent), &(onset, peak))| NoteResult {
            velocity,
            sent_secs: sent as f64 / rate as f64,
            onset_ms: onset.map(|o| o as f64 * 1000.0 / rate as f64),
            peak_db: db(peak),
        })
        .collect();
    Ok(TestResult {
        path,
        midi_out: midi_name,
        audio_in: audio_name,
        rate,
        channels: channels as u16,
        sample_format: format.to_string(),
        secs: (samples.len() / channels) as f64 / rate as f64,
        noise_rms_db: db(a.noise_rms),
        noise_peak_db: db(a.noise_peak),
        onset_threshold_db: db(a.threshold).unwrap_or(-60.0),
        peak_db: db(a.peak),
        clipped: a.peak >= 0.999,
        input_errors: errors.load(Ordering::Relaxed),
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midi_messages_on_the_chosen_channel() {
        assert_eq!(note_on(1, 60, 100), [0x90, 60, 100]);
        assert_eq!(note_on(16, 60, 127), [0x9f, 60, 127]);
        assert_eq!(note_off(10, 48), [0x89, 48, 0]);
        assert_eq!(all_notes_off(2), [0xb1, 123, 0]);
    }

    /// Stereo at 48 kHz: noise at ±`noise`, then a 440 Hz tone of each `amp` arriving `delay` frames
    /// after each send and lasting 0.5 s.
    fn recording(noise: f32, amps: &[f32], sends: &[u64], delay: u64, frames: u64) -> Vec<f32> {
        let mut seed = 1u32;
        let mut out = Vec::with_capacity(frames as usize * 2);
        for i in 0..frames {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let mut x = noise * ((seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0);
            for (k, &s) in sends.iter().enumerate() {
                if i >= s + delay && i < s + delay + 24_000 {
                    x += amps[k] * ((i - s - delay) as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin();
                }
            }
            out.push(x);
            out.push(x * 0.5);
        }
        out
    }

    #[test]
    fn measures_noise_onset_and_peak_of_each_note() {
        let sends = [48_000, 96_000, 144_000];
        let rec = recording(0.0005, &[0.1, 0.3, 0.8], &sends, 480, 192_000);
        let a = analyse(&rec, 2, 48_000, &sends);
        assert!(a.noise_peak > 0.0004 && a.noise_peak <= 0.0005, "noise peak {}", a.noise_peak);
        assert!(a.noise_rms < a.noise_peak);
        assert_eq!(a.threshold, ONSET_FLOOR, "quiet input: the −60 dBFS floor");
        for (k, &(onset, peak)) in a.notes.iter().enumerate() {
            let onset = onset.expect("sound found");
            assert!((480..500).contains(&onset), "note {k}: sound 10 ms after the send, found at {onset}");
            assert!((peak - [0.1, 0.3, 0.8][k]).abs() < 0.01, "note {k}: peak {peak}");
        }
        assert!((a.peak - 0.8).abs() < 0.01);
    }

    #[test]
    fn a_noisy_input_raises_the_threshold_and_silence_finds_no_note() {
        let sends = [48_000, 96_000];
        let rec = recording(0.01, &[0.0, 0.5], &sends, 960, 144_000);
        let a = analyse(&rec, 2, 48_000, &sends);
        assert!(a.threshold > 0.019 && a.threshold <= 0.02, "6 dB above the noise peak: {}", a.threshold);
        assert_eq!(a.notes[0].0, None, "no sound for the first note");
        let onset = a.notes[1].0.expect("second note heard");
        assert!((960..1_000).contains(&onset), "found at {onset}");
    }

    #[test]
    fn a_test_has_a_known_length_and_checked_settings() {
        let p = TestParams { midi_out: "K4R".into(), channel: 1, audio_in: None, note: 60, note_secs: 1.5, gap_secs: 2.0 };
        assert_eq!(total_secs(&p), 1.0 + 3.0 * 3.5);
        assert!(validate(&p).is_ok());
        assert!(validate(&TestParams { channel: 0, ..p.clone() }).is_err());
        assert!(validate(&TestParams { channel: 17, ..p.clone() }).is_err());
        assert!(validate(&TestParams { note_secs: 0.0, ..p.clone() }).is_err());
        assert!(validate(&TestParams { midi_out: " ".into(), ..p }).is_err());
    }
}
