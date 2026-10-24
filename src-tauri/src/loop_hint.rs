//! Whether a sample is a loop or a one-shot, to switch the Samples preview's loop on by itself.
//!
//! Two levels, the first that answers wins:
//! 1. The file's own metadata: the WAV `acid` chunk (its one-shot flag), WAV `smpl` loops, the AIFF
//!    `INST` sustain loop. Written by the people who made the sample, so taken as certain.
//! 2. The name: the file name first, then its folders from the nearest one. Loop words ("loop",
//!    "groove", "break", a tempo such as "120bpm") beat one-shot words ("one shot", "hit") which beat
//!    instrument names ("kick", "snare"…): "Kick Loop 120bpm" is a loop, "Kick 03" a one-shot.
//!
//! A sample used with `loop-mode = Forward` by a `.elmulti` or a project is a third clue, applied by
//! the front from [`crate::library::usage`].

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HintSource {
    /// Level 1: the file's metadata, certain.
    Metadata,
    /// Level 2: its name or folders, a guess.
    Name,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoopHint {
    pub looped: bool,
    /// Shown to the user: where the answer comes from.
    pub reason: String,
    pub source: HintSource,
}

fn hint(looped: bool, reason: impl Into<String>) -> Option<LoopHint> {
    Some(LoopHint { looped, reason: reason.into(), source: HintSource::Metadata })
}

fn guess(looped: bool, reason: impl Into<String>) -> Option<LoopHint> {
    Some(LoopHint { looped, reason: reason.into(), source: HintSource::Name })
}

/// Level 1, then level 2.
pub fn detect(path: &Path, rel: &str) -> Option<LoopHint> {
    from_metadata(path).or_else(|| from_name(rel))
}

/// Chunks of a RIFF (WAV, little-endian) or FORM (AIFF, big-endian) file: (id, offset of the data, size).
fn chunks(file: &mut File) -> Option<(bool, Vec<([u8; 4], u64, u32)>)> {
    let mut head = [0u8; 12];
    file.read_exact(&mut head).ok()?;
    let big_endian = match (&head[0..4], &head[8..12]) {
        (b"RIFF", b"WAVE") => false,
        (b"FORM", b"AIFF") | (b"FORM", b"AIFC") => true,
        _ => return None,
    };
    let len = file.metadata().ok()?.len();
    let mut out = Vec::new();
    let mut pos = 12u64;
    while pos + 8 <= len && out.len() < 64 {
        file.seek(SeekFrom::Start(pos)).ok()?;
        let mut h = [0u8; 8];
        file.read_exact(&mut h).ok()?;
        let size_bytes: [u8; 4] = h[4..8].try_into().ok()?;
        let size = if big_endian { u32::from_be_bytes(size_bytes) } else { u32::from_le_bytes(size_bytes) };
        out.push((h[0..4].try_into().ok()?, pos + 8, size));
        pos += 8 + size as u64 + (size as u64 & 1);
    }
    Some((big_endian, out))
}

fn read_at(file: &mut File, offset: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// Level 1: what the file says about itself.
pub fn from_metadata(path: &Path) -> Option<LoopHint> {
    let mut file = File::open(path).ok()?;
    let (big_endian, list) = chunks(&mut file)?;
    let mut found = None;
    for (id, offset, size) in list {
        match (&id, big_endian) {
            // ACID: flags (u32) first, bit 0 = one-shot. The most explicit answer there is.
            (b"acid", false) if size >= 4 => {
                let b = read_at(&mut file, offset, 4)?;
                let one_shot = u32::from_le_bytes(b[..4].try_into().ok()?) & 1 != 0;
                return hint(!one_shot, if one_shot { "ACID one-shot" } else { "ACID loop" });
            }
            // smpl: the number of loops sits after seven u32 fields.
            (b"smpl", false) if size >= 32 => {
                let b = read_at(&mut file, offset + 28, 4)?;
                if u32::from_le_bytes(b[..4].try_into().ok()?) > 0 {
                    found = hint(true, "loop points in the file");
                }
            }
            // INST: the sustain loop's play mode (i16) at byte 8: 0 = no loop.
            (b"INST", true) if size >= 10 => {
                let b = read_at(&mut file, offset + 8, 2)?;
                if i16::from_be_bytes(b[..2].try_into().ok()?) != 0 {
                    found = hint(true, "loop points in the file");
                }
            }
            _ => {}
        }
    }
    found
}

const LOOP_WORDS: &[&str] = &["loop", "loops", "looped", "groove", "grooves", "break", "breaks", "breakbeat", "breakbeats", "fill", "fills", "phrase", "phrases"];
const ONE_SHOT_WORDS: &[&str] = &["oneshot", "oneshots", "hit", "hits", "shot", "shots"];
const INSTRUMENT_WORDS: &[&str] = &[
    "kick", "kicks", "bd", "snare", "snares", "sd", "clap", "claps", "hat", "hats", "hihat", "hihats", "hh", "oh", "ch", "cymbal", "cymbals",
    "crash", "ride", "tom", "toms", "rim", "rimshot", "shaker", "stab", "stabs", "zap", "impact", "riser", "fx",
];

/// Words of a name: lower case, split on anything that is not a letter, digits dropped
/// ("Kick_03" → kick; "Top Loop 120 BPM" → top, loop, bpm), "one shot" joined into "oneshot".
fn words(name: &str) -> Vec<String> {
    let lower = name.to_lowercase().replace("one shot", "oneshot").replace("one-shot", "oneshot").replace("one_shot", "oneshot");
    lower.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// A tempo written in the name: "120bpm", "120 bpm", "bpm120", "120_BPM".
fn has_tempo(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.match_indices("bpm").any(|(i, _)| {
        let before = lower[..i].trim_end_matches([' ', '_', '-', '.']);
        let after = lower[i + 3..].trim_start_matches([' ', '_', '-', '.']);
        let digits_before = before.chars().rev().take_while(char::is_ascii_digit).count();
        let digits_after = after.chars().take_while(char::is_ascii_digit).count();
        (2..=3).contains(&digits_before) || (2..=3).contains(&digits_after)
    })
}

/// One name (a file without its extension, or a folder): loop words beat one-shot words, which
/// beat instrument names.
fn judge(name: &str, what: &str) -> Option<LoopHint> {
    let w = words(name);
    let any = |list: &[&str]| w.iter().find(|x| list.contains(&x.as_str())).cloned();
    if let Some(word) = any(LOOP_WORDS).or_else(|| w.iter().find(|x| x.contains("loop")).cloned()) {
        return guess(true, format!("{what} says \"{word}\""));
    }
    if has_tempo(name) {
        return guess(true, format!("{what} gives a tempo"));
    }
    if let Some(word) = any(ONE_SHOT_WORDS) {
        return guess(false, format!("{what} says \"{word}\""));
    }
    any(INSTRUMENT_WORDS).and_then(|word| guess(false, format!("{what} says \"{word}\"")))
}

/// Level 2: the file name, then its folders from the nearest one. `rel` is card-relative.
pub fn from_name(rel: &str) -> Option<LoopHint> {
    let mut parts: Vec<&str> = rel.split('/').collect();
    let file = parts.pop()?;
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    judge(stem, "the name").or_else(|| parts.iter().rev().find_map(|folder| judge(folder, &format!("the folder \"{folder}\""))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn looped(rel: &str) -> Option<bool> {
        from_name(rel).map(|h| h.looped)
    }

    #[test]
    fn reads_the_name_then_the_folders() {
        assert_eq!(looped("User/Single Samples/Kick 03.wav"), Some(false));
        assert_eq!(looped("User/Single Samples/Kick Loop 120bpm.wav"), Some(true), "loop words beat instrument names");
        assert_eq!(looped("User/x/Top_128_BPM.wav"), Some(true), "a tempo is a loop");
        assert_eq!(looped("User/x/bpm95 groove.wav"), Some(true));
        assert_eq!(looped("User/x/KickLoop.wav"), Some(true), "glued words");
        assert_eq!(looped("User/Single Samples/Perc Loops/Tamb 01.wav"), Some(true), "the folder decides when the name does not");
        assert_eq!(looped("User/Drums/One Shots/Thing.wav"), Some(false));
        assert_eq!(looped("User/Drums/Loops/Snare Roll One Shot.wav"), Some(false), "the name beats its folder");
        assert_eq!(looped("User/Multi-sampled Instruments/Pad/Pad_C4_v127.wav"), None, "no clue: velocity and notes are not tempos");
        assert_eq!(looped("User/x/Custom Whatever.wav"), None, "no word inside another word (tom, hat)");
        assert!(from_name("User/x/Kick 03.wav").unwrap().reason.contains("kick"));
    }

    fn riff(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut body = b"WAVE".to_vec();
        for (id, data) in chunks {
            body.extend_from_slice(*id);
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            if data.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn reads_acid_smpl_and_inst() {
        let d = std::env::temp_dir().join(format!("tontools-loophint-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let fmt = vec![0u8; 16];
        let data = vec![0u8; 7]; // odd size: padded
        let acid = |flags: u32| {
            let mut a = flags.to_le_bytes().to_vec();
            a.resize(24, 0);
            a
        };
        let mut smpl = vec![0u8; 36];
        smpl[28..32].copy_from_slice(&1u32.to_le_bytes());

        let p = d.join("a.wav");
        fs::write(&p, riff(&[(b"fmt ", fmt.clone()), (b"data", data.clone()), (b"acid", acid(1))])).unwrap();
        assert_eq!(from_metadata(&p).unwrap(), LoopHint { looped: false, reason: "ACID one-shot".into(), source: HintSource::Metadata }, "acid after an odd-sized data chunk");
        fs::write(&p, riff(&[(b"fmt ", fmt.clone()), (b"acid", acid(0)), (b"data", data.clone())])).unwrap();
        assert!(from_metadata(&p).unwrap().looped);
        fs::write(&p, riff(&[(b"fmt ", fmt.clone()), (b"data", data.clone()), (b"smpl", smpl)])).unwrap();
        assert!(from_metadata(&p).unwrap().looped);
        fs::write(&p, riff(&[(b"fmt ", fmt), (b"data", data)])).unwrap();
        assert_eq!(from_metadata(&p), None);
        let by_name = detect(&p, "User/Loops/a.wav").unwrap();
        assert_eq!((by_name.reason.as_str(), by_name.source), ("the folder \"Loops\" says \"loops\"", HintSource::Name), "falls back to the name");

        let mut inst = vec![0u8; 20];
        inst[8..10].copy_from_slice(&1i16.to_be_bytes());
        let mut body = b"AIFF".to_vec();
        body.extend_from_slice(b"INST");
        body.extend_from_slice(&(inst.len() as u32).to_be_bytes());
        body.extend_from_slice(&inst);
        let mut aiff = b"FORM".to_vec();
        aiff.extend_from_slice(&(body.len() as u32).to_be_bytes());
        aiff.extend_from_slice(&body);
        let a = d.join("a.aif");
        fs::write(&a, aiff).unwrap();
        assert!(from_metadata(&a).unwrap().looped);
    }
}
