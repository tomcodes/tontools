//! MIDI input: notes from a MIDI keyboard play the instrument armed in the Samples tool (a preset),
//! next to the computer keyboard. One input device at a time, picked in the top bar (crate `midir`).
//!
//! Every channel is listened to. Note on (velocity 1..127) and note off (or note on at velocity 0)
//! are sent straight to the live instrument from the MIDI thread, without a round trip through the
//! window; CC 120 (all sound off) and CC 123 (all notes off) release every note. Each note is also
//! emitted as `midi-note` so the on-screen keyboard lights up.

use std::sync::Mutex;

use midir::{MidiInput, MidiInputConnection};

use crate::live::LiveEvent;

/// Name this app gives itself to the MIDI system.
const CLIENT: &str = "Tontools";

/// What a MIDI message does to the live instrument, if anything.
pub fn parse(msg: &[u8]) -> Option<LiveEvent> {
    let (&status, data) = msg.split_first()?;
    let note = |i: usize| data.get(i).map(|n| n & 0x7f);
    match status & 0xf0 {
        0x90 => {
            let (n, v) = (note(0)?, note(1)?);
            Some(if v == 0 { LiveEvent::NoteOff { note: n } } else { LiveEvent::NoteOn { note: n, velocity: v } })
        }
        0x80 => Some(LiveEvent::NoteOff { note: note(0)? }),
        0xb0 if matches!(note(0)?, 120 | 123) => Some(LiveEvent::AllOff),
        _ => None,
    }
}

/// An input port name without the client:port numbers ALSA appends (`… 20:0`), which change when a
/// device is plugged in another order: the device is recognised by the rest.
fn device_part(name: &str) -> &str {
    match name.rsplit_once(' ') {
        Some((head, tail)) if tail.split(':').count() == 2 && tail.split(':').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())) => head,
        _ => name,
    }
}

/// Whether two port names are the same device (exact, or equal once ALSA's numbers are left out).
pub fn same_device(a: &str, b: &str) -> bool {
    a == b || device_part(a) == device_part(b)
}

/// The MIDI input devices present, by name (ALSA's "Midi Through" left out).
pub fn list() -> Result<Vec<String>, String> {
    let input = MidiInput::new(CLIENT).map_err(|e| format!("MIDI is not available: {e}"))?;
    // ALSA's "Midi Through" loops back what is sent to it: no device behind it.
    Ok(input.ports().iter().filter_map(|p| input.port_name(p).ok()).filter(|n| !n.starts_with("Midi Through")).collect())
}

/// The open input, kept alive while it is here (dropping it closes it).
#[derive(Default)]
pub struct MidiState {
    conn: Mutex<Option<(String, MidiInputConnection<()>)>>,
}

impl MidiState {
    /// Closes the device in use, if any.
    pub fn close(&self) {
        if let Some((_, conn)) = self.conn.lock().unwrap().take() {
            conn.close();
        }
    }

    /// Name of the device in use.
    pub fn current(&self) -> Option<String> {
        self.conn.lock().unwrap().as_ref().map(|(n, _)| n.clone())
    }

    /// Opens the device called `name` (see [`same_device`]) in place of the one in use; every message
    /// goes to `on_event`. Returns the device's current full name.
    pub fn open(&self, name: &str, on_event: impl Fn(LiveEvent) + Send + 'static) -> Result<String, String> {
        self.close();
        let input = MidiInput::new(CLIENT).map_err(|e| format!("MIDI is not available: {e}"))?;
        let ports = input.ports();
        let found = ports.iter().find_map(|p| input.port_name(p).ok().filter(|n| same_device(n, name)).map(|n| (p.clone(), n)));
        let (port, full) = found.ok_or_else(|| format!("{name}: MIDI device not found (unplugged?)"))?;
        let conn = input
            .connect(
                &port,
                "notes",
                move |_, msg, _| {
                    if let Some(e) = parse(msg) {
                        on_event(e);
                    }
                },
                (),
            )
            .map_err(|e| format!("cannot open {full}: {e}"))?;
        *self.conn.lock().unwrap() = Some((full.clone(), conn));
        Ok(full)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_notes_on_every_channel_and_all_notes_off() {
        assert_eq!(parse(&[0x90, 60, 100]), Some(LiveEvent::NoteOn { note: 60, velocity: 100 }));
        assert_eq!(parse(&[0x9f, 61, 1]), Some(LiveEvent::NoteOn { note: 61, velocity: 1 }), "channel 16");
        assert_eq!(parse(&[0x90, 60, 0]), Some(LiveEvent::NoteOff { note: 60 }), "note on at velocity 0 = off");
        assert_eq!(parse(&[0x83, 60, 64]), Some(LiveEvent::NoteOff { note: 60 }));
        assert_eq!(parse(&[0xb0, 123, 0]), Some(LiveEvent::AllOff));
        assert_eq!(parse(&[0xb5, 120, 0]), Some(LiveEvent::AllOff));
        assert_eq!(parse(&[0xb0, 64, 127]), None, "sustain pedal: not handled");
        assert_eq!(parse(&[0xe0, 0, 64]), None, "pitch bend: not handled");
        assert_eq!(parse(&[0xf8]), None, "clock");
        assert_eq!(parse(&[0x90, 60]), None, "truncated");
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn recognises_a_device_whose_alsa_numbers_changed() {
        assert!(same_device("nanoKEY2:nanoKEY2 _ KEYBOARD 20:0", "nanoKEY2:nanoKEY2 _ KEYBOARD 24:0"));
        assert!(same_device("Arturia KeyStep 37", "Arturia KeyStep 37"));
        assert!(!same_device("Arturia KeyStep 37", "Arturia KeyStep 32"), "a model number is not a port number");
        assert!(!same_device("nanoKEY2 20:0", "nanoPAD2 20:0"));
    }
}
