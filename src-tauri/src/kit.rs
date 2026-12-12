//! Kit Generator: drum kits drawn at random from the one-shots of the card, played before they are
//! saved as an `.eldrum` drum set.
//!
//! The pool ([`pool`]) is every audio file of `User/` and the factory library short enough to be a
//! one-shot, minus loops (by name: `loop_hint`), the samples of multi-samples and wavetables. Each
//! file gets a [`Role`] from its name, else from its folders (nearest first): "SD Thwack" in
//! `2-Snares/` is a snare. The front draws the kits from the pool; this side decodes the pads
//! ([`KitCache`]), builds the instrument the live output plays, and writes the kit to the card
//! ([`save`]).
//!
//! An `.eldrum` is an `.elmulti` with another header: 8 key zones on the white keys C4…C5, one
//! velocity layer, one sample slot each, samples next to it (bare file names), `sample = ''` for an
//! empty pad (as the device writes it).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::elmulti::{self, ElMulti, KeyZone, SampleSlot, VelocityLayer};
use crate::library;
use crate::sampler::LoadedSlot;

pub const DRUM_HEADER: &str = "# ELEKTRON DRUM SET MAPPING FORMAT";
/// Pads of a drum set and their pitches: the white keys C4…C5, as the device lays them out.
pub const PAD_PITCHES: [u8; 8] = [60, 62, 64, 65, 67, 69, 71, 72];
/// Files bigger than this are not one-shots (about 10 s of 48 kHz stereo 24-bit).
pub const MAX_ONE_SHOT_BYTES: u64 = 3_000_000;
/// Folder of the card the kits are saved in.
pub const DRUM_SETS_DIR: &str = "User/Drum Sets";
/// Decoded audio kept for the kits on screen; beyond it, only the pads asked for last are kept.
const CACHE_BYTES: u64 = 600_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Kick,
    Snare,
    Clap,
    Rim,
    ClosedHat,
    OpenHat,
    Tom,
    Cymbal,
    Perc,
}

const KICK: &[&str] = &["kick", "kicks", "kik", "kck", "bd", "bassdrum", "bassdrums"];
const SNARE: &[&str] = &["snare", "snares", "snr", "sd", "sn"];
const CLAP: &[&str] = &["clap", "claps", "clp", "handclap", "handclaps"];
const RIM: &[&str] = &["rim", "rims", "rimshot", "rimshots", "rs", "sidestick", "stick", "sticks"];
const TOM: &[&str] = &["tom", "toms", "lowtom", "lotom", "midtom", "hitom", "hightom", "floortom"];
const CYMBAL: &[&str] = &["cymbal", "cymbals", "cym", "crash", "crashes", "ride", "rides", "china", "splash"];
const PERC: &[&str] = &[
    "perc", "percs", "percussion", "conga", "congas", "bongo", "bongos", "cowbell", "cowbells", "cb", "shaker", "shakers", "tamb",
    "tambourine", "clave", "claves", "woodblock", "block", "cabasa", "guiro", "timbale", "timbales", "triangle", "agogo", "snap", "snaps",
];
const HAT: &[&str] = &["hat", "hats", "hihat", "hihats", "hh", "hhat", "chh", "ohh", "ch", "oh", "closedhat", "openhat", "closedhats", "openhats"];
/// With a hat word, these make it an open hat.
const OPEN: &[&str] = &["oh", "ohh", "open", "opened", "openhat", "openhats"];

/// Words of a name: split on anything that is not a letter (digits dropped) and inside glued
/// words ("SnareHigh" → snare, high), lower case.
fn words(name: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(name.len() + 8);
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_uppercase() && prev_lower {
            spaced.push(' ');
        }
        prev_lower = c.is_lowercase();
        spaced.push(c);
    }
    spaced.to_lowercase().split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Long drum words also recognised at the start of a word ("kickdrum", "snaredrum", "hihats").
const PREFIXES: &[(&str, Role)] = &[
    ("kick", Role::Kick),
    ("snare", Role::Snare),
    ("clap", Role::Clap),
    ("rimshot", Role::Rim),
    ("hihat", Role::ClosedHat),
    ("cymbal", Role::Cymbal),
    ("crash", Role::Cymbal),
    ("conga", Role::Perc),
    ("bongo", Role::Perc),
    ("cowbell", Role::Perc),
    ("shaker", Role::Perc),
    ("tambourine", Role::Perc),
];

/// The role one name gives: the first drum word in it, a hat open when an "open" word is there too.
fn role_of_name(name: &str) -> Option<Role> {
    let w = words(name);
    let has = |list: &[&str]| w.iter().any(|x| list.contains(&x.as_str()));
    let is_hat = has(HAT);
    for x in &w {
        let x = x.as_str();
        let role = if KICK.contains(&x) {
            Role::Kick
        } else if SNARE.contains(&x) {
            Role::Snare
        } else if CLAP.contains(&x) {
            Role::Clap
        } else if RIM.contains(&x) {
            Role::Rim
        } else if HAT.contains(&x) {
            if has(OPEN) { Role::OpenHat } else { Role::ClosedHat }
        } else if TOM.contains(&x) {
            Role::Tom
        } else if CYMBAL.contains(&x) {
            Role::Cymbal
        } else if PERC.contains(&x) {
            Role::Perc
        } else if is_hat && OPEN.contains(&x) {
            Role::OpenHat
        } else if let Some(&(_, role)) = PREFIXES.iter().find(|(p, _)| x.starts_with(p)) {
            if role == Role::ClosedHat && has(OPEN) { Role::OpenHat } else { role }
        } else {
            continue;
        };
        return Some(role);
    }
    None
}

/// The role of a file: its name first, then its folders from the nearest one.
pub fn classify(rel: &str) -> Option<Role> {
    let mut parts: Vec<&str> = rel.split('/').collect();
    let file = parts.pop()?;
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    role_of_name(stem).or_else(|| parts.iter().rev().find_map(|f| role_of_name(f)))
}

/// A sample of a rendered multi-sample: `<Name>_<Note><octave>_v<vel>` ("Pad_C#4_v127").
fn is_multi_sample_slot(stem: &str) -> bool {
    let Some((head, vel)) = stem.rsplit_once("_v") else { return false };
    if vel.len() != 3 || !vel.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let note = head.rsplit_once('_').map_or(head, |(_, n)| n);
    let mut c = note.chars();
    matches!(c.next(), Some('A'..='G')) && {
        let rest: String = c.collect();
        let rest = rest.strip_prefix('#').unwrap_or(&rest);
        let rest = rest.strip_prefix('-').unwrap_or(rest);
        !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
    }
}

/// A one-shot the kits can draw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PoolFile {
    /// Relative to the card root.
    pub rel: String,
    pub size: u64,
    pub role: Option<Role>,
}

/// Whether a file of the card listing can be drawn into a kit.
fn drawable(rel: &str, size: u64) -> bool {
    if size == 0 || size > MAX_ONE_SHOT_BYTES || library::is_preset(rel) {
        return false;
    }
    let lower = rel.to_lowercase();
    if lower.split('/').any(|f| f.contains("multi-sampled") || f == "wavetables" || f.contains("wavetable")) {
        return false;
    }
    let file = rel.rsplit('/').next().unwrap_or(rel);
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    if is_multi_sample_slot(stem) {
        return false;
    }
    !matches!(crate::loop_hint::from_name(rel), Some(h) if h.looped)
}

/// Every one-shot of the card (`User/` and / or the factory library under `Elektron/`), with its role.
pub fn pool(card: &Path, user: bool, factory: bool) -> Result<Vec<PoolFile>, String> {
    Ok(pool_in(&crate::file_index::build(card, |_| {})?, user, factory))
}

/// [`pool`] from the card's index.
pub fn pool_in(index: &crate::file_index::FileIndex, user: bool, factory: bool) -> Vec<PoolFile> {
    library::list_in(index)
        .into_iter()
        .filter(|f| (user && f.rel.starts_with("User/")) || (factory && f.rel.starts_with("Elektron/")))
        .filter(|f| drawable(&f.rel, f.size))
        .map(|f| PoolFile { role: classify(&f.rel), rel: f.rel, size: f.size })
        .collect()
}

/// Decoded pads, shared by every kit on screen: switching kits or swapping a pad back is instant.
#[derive(Default)]
pub struct KitCache {
    slots: std::sync::Mutex<HashMap<PathBuf, Result<Arc<LoadedSlot>, String>>>,
}

fn decode_slot(path: &Path) -> Result<Arc<LoadedSlot>, String> {
    let d = crate::decode::decode(path)?;
    let channels = (d.channels as usize).max(1);
    let frames = (d.samples.len() / channels) as u64;
    Ok(Arc::new(LoadedSlot { channels, sample_rate: d.sample_rate, samples: d.samples, frames }))
}

impl KitCache {
    /// The decoded files of `paths` (decoded now when not cached). Over [`CACHE_BYTES`], everything
    /// else is dropped.
    pub fn get(&self, paths: &[PathBuf]) -> Vec<Result<Arc<LoadedSlot>, String>> {
        let missing: Vec<PathBuf> = {
            let slots = self.slots.lock().unwrap();
            paths.iter().filter(|p| !slots.contains_key(*p)).cloned().collect()
        };
        // Decoded without the lock: another kit can be armed meanwhile.
        let fresh: Vec<(PathBuf, Result<Arc<LoadedSlot>, String>)> = missing.into_iter().map(|p| {
            let r = decode_slot(&p);
            (p, r)
        }).collect();
        let mut slots = self.slots.lock().unwrap();
        slots.extend(fresh);
        let out = paths.iter().map(|p| slots.get(p).cloned().unwrap_or_else(|| Err("not loaded".into()))).collect();
        let bytes: u64 = slots.values().filter_map(|r| r.as_ref().ok()).map(|s| s.samples.len() as u64 * 4).sum();
        if bytes > CACHE_BYTES {
            let keep: HashSet<&PathBuf> = paths.iter().collect();
            slots.retain(|p, _| keep.contains(p));
        }
        out
    }
}

/// What the live output got for each pad.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PadState {
    /// Length in seconds, when the file was read.
    pub secs: Option<f64>,
    pub error: Option<String>,
}

/// The drum set of `pads` (card-relative paths, `None` = empty pad), with `sample` = the given name
/// of each pad's file (`''` for an empty one).
fn drum_set(name: &str, samples: &[String]) -> ElMulti {
    let mut multi = ElMulti::new(name);
    for (i, &pitch) in PAD_PITCHES.iter().enumerate() {
        let sample = samples.get(i).cloned().unwrap_or_default();
        let slot = SampleSlot { loop_mode: None, ..SampleSlot::new(sample) };
        multi.key_zones.push(KeyZone {
            pitch,
            key_center: pitch as f64,
            velocity_layers: vec![VelocityLayer { velocity: 0.0, strategy: "Forward".into(), sample_slots: vec![slot] }],
        });
    }
    multi
}

/// The kit of `pads` decoded and ready for the live output (only the pads' own notes play).
pub fn instrument(card: &Path, pads: &[Option<String>], cache: &KitCache) -> Result<(crate::live::Instrument, Vec<PadState>), String> {
    let card = crate::backup::card_root(card)?;
    let mut paths = Vec::new();
    for rel in pads.iter().take(PAD_PITCHES.len()).flatten() {
        paths.push(resolve(&card, rel)?);
    }
    let mut loaded = cache.get(&paths).into_iter();
    let mut slots = Vec::new();
    let mut states = Vec::new();
    let mut names = Vec::new();
    for i in 0..PAD_PITCHES.len() {
        let rel = pads.get(i).cloned().flatten();
        names.push(rel.clone().unwrap_or_default());
        match rel.map(|_| loaded.next().expect("one result per path")) {
            None => {
                slots.push(vec![None]);
                states.push(PadState { secs: None, error: None });
            }
            Some(Ok(s)) => {
                states.push(PadState { secs: Some(s.frames as f64 / s.sample_rate.max(1) as f64), error: None });
                slots.push(vec![Some(s)]);
            }
            Some(Err(e)) => {
                slots.push(vec![None]);
                states.push(PadState { secs: None, error: Some(e) });
            }
        }
    }
    Ok((crate::live::Instrument { multi: drum_set("Kit", &names), slots, exact: true, envelope: None }, states))
}

/// Card-relative `rel` under the card, refusing anything that would leave it.
fn resolve(card: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute() || p.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
        return Err(format!("{rel}: not a path on the card"));
    }
    Ok(card.join(p))
}

/// Decodes the pads of the kits on screen ahead of time, so that switching kits is instant.
pub fn preload(card: &Path, rels: &[String], cache: &KitCache) -> Result<(), String> {
    let card = crate::backup::card_root(card)?;
    let paths: Vec<PathBuf> = rels.iter().map(|r| resolve(&card, r)).collect::<Result<_, _>>()?;
    cache.get(&paths);
    Ok(())
}

/// A kit written to the card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedKit {
    /// The `.eldrum` file, and its path relative to the card root.
    pub path: String,
    pub rel: String,
    pub samples: u32,
}

/// The text of an `.eldrum`: the `.elmulti` layout under the drum set header.
pub fn to_string(multi: &ElMulti) -> Result<String, String> {
    let text = elmulti::to_string(multi)?;
    Ok(text.replacen(elmulti::HEADER_COMMENT, DRUM_HEADER, 1))
}

/// Writes the kit to `<card>/User/Drum Sets/<Name>/<Name>.eldrum` with a copy of every pad's sample,
/// named `<pad>_<file>`. Built in a `.tontools-part` folder, renamed at the end; refused when a
/// folder of that name (case-insensitive, exFAT) exists.
pub fn save(card: &Path, name: &str, pads: &[Option<String>]) -> Result<SavedKit, String> {
    let card = crate::backup::card_root(card)?;
    if pads.iter().all(Option::is_none) {
        return Err("the kit has no sample".into());
    }
    let name = crate::slice::sanitize_name(name);
    let parent = card.join(DRUM_SETS_DIR);
    std::fs::create_dir_all(&parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    crate::backup::require_writable(&parent)?;
    let taken = std::fs::read_dir(&parent)
        .map_err(|e| format!("cannot read {}: {e}", parent.display()))?
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(&name));
    if taken {
        return Err(format!("{DRUM_SETS_DIR}/{name} already exists: choose another name"));
    }
    let part = parent.join(format!("{name}.tontools-part"));
    if part.exists() {
        std::fs::remove_dir_all(&part).map_err(|e| format!("cannot clear {}: {e}", part.display()))?;
    }
    let result = (|| -> Result<u32, String> {
        std::fs::create_dir(&part).map_err(|e| format!("cannot create {}: {e}", part.display()))?;
        let mut names = Vec::new();
        let mut copied = 0;
        for (i, rel) in pads.iter().take(PAD_PITCHES.len()).enumerate() {
            let Some(rel) = rel else {
                names.push(String::new());
                continue;
            };
            let src = resolve(&card, rel)?;
            let file = src.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let (stem, ext) = file.rsplit_once('.').unwrap_or((&file, "wav"));
            let target = format!("{}_{}.{}", i + 1, crate::slice::sanitize_name(stem), ext.to_lowercase());
            std::fs::copy(&src, part.join(&target)).map_err(|e| format!("cannot copy {rel}: {e}"))?;
            names.push(target);
            copied += 1;
        }
        let text = to_string(&drum_set(&name, &names))?;
        let file = part.join(format!("{name}.eldrum"));
        std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        Ok(copied)
    })();
    let copied = match result {
        Ok(n) => n,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&part);
            return Err(e);
        }
    };
    let dir = parent.join(&name);
    std::fs::rename(&part, &dir).map_err(|e| format!("cannot rename {}: {e}", part.display()))?;
    let path = dir.join(format!("{name}.eldrum"));
    Ok(SavedKit { path: path.to_string_lossy().into_owned(), rel: format!("{DRUM_SETS_DIR}/{name}/{name}.eldrum"), samples: copied })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-kit-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn sine_wav(path: &Path, frames: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let spec = hound::WavSpec { channels: 1, sample_rate: 48_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for i in 0..frames {
            w.write_sample(((i as f32 * 0.05).sin() * 8000.0) as i16).unwrap();
        }
        w.finalize().unwrap();
    }

    #[test]
    fn roles_from_the_name_then_the_folders() {
        assert_eq!(classify("User/x/Kick 03.wav"), Some(Role::Kick));
        assert_eq!(classify("Elektron/Lib/1-Drum hits/2-Snares/3-Synthetic/SD Thwack.wav"), Some(Role::Snare));
        assert_eq!(classify("Elektron/Lib/2-Snares/Thwack.wav"), Some(Role::Snare), "the folder when the name says nothing");
        assert_eq!(classify("User/Hats/HH Open 2.wav"), Some(Role::OpenHat));
        assert_eq!(classify("User/x/Closed Hat.wav"), Some(Role::ClosedHat));
        assert_eq!(classify("User/x/OH_01.wav"), Some(Role::OpenHat));
        assert_eq!(classify("User/x/909 Ride.wav"), Some(Role::Cymbal));
        assert_eq!(classify("User/x/LowTom.wav"), Some(Role::Tom));
        assert_eq!(classify("User/x/4_SnareHigh_12BitVinyl.wav"), Some(Role::Snare), "glued words");
        assert_eq!(classify("User/x/kickdrum02.wav"), Some(Role::Kick));
        assert_eq!(classify("User/x/Conga Hi.wav"), Some(Role::Perc));
        assert_eq!(classify("User/x/Custom Bottom.wav"), None, "no word inside another word");
        assert_eq!(classify("User/Kicks/Snare Layer.wav"), Some(Role::Snare), "the name beats its folder");
    }

    #[test]
    fn loops_multi_samples_and_long_files_are_not_drawn() {
        assert!(drawable("User/x/Kick 03.wav", 100_000));
        assert!(!drawable("User/x/Kick Loop 120bpm.wav", 100_000));
        assert!(!drawable("User/x/Kick 03.wav", MAX_ONE_SHOT_BYTES + 1));
        assert!(!drawable("User/Multi-sampled Instruments/Pad/Pad_C4_v127.wav", 100_000));
        assert!(!drawable("User/x/Pad_C#4_v064.wav", 100_000));
        assert!(!drawable("User/Wavetables/Saw.wav", 100_000));
        assert!(!drawable("User/x/Drum.tvpst", 100));
    }

    #[test]
    fn pool_lists_the_chosen_folders() {
        let d = tmp("pool");
        let card = d.as_path();
        sine_wav(&card.join("User/Drums/Kick 1.wav"), 100);
        sine_wav(&card.join("User/Drums/Loops/Groove 120bpm.wav"), 100);
        sine_wav(&card.join("Elektron/Lib/Snares/S1.wav"), 100);
        let all = pool(card, true, true).unwrap();
        let rels: Vec<&str> = all.iter().map(|f| f.rel.as_str()).collect();
        assert_eq!(rels, ["Elektron/Lib/Snares/S1.wav", "User/Drums/Kick 1.wav"]);
        assert_eq!(all[0].role, Some(Role::Snare));
        assert_eq!(pool(card, true, false).unwrap().len(), 1);
    }

    #[test]
    fn a_kit_is_decoded_and_played_on_its_pads() {
        let d = tmp("decode");
        let card = d.as_path();
        fs::create_dir_all(card.join("Elektron")).unwrap();
        sine_wav(&card.join("User/Kick.wav"), 4_800);
        let cache = KitCache::default();
        let pads = vec![Some("User/Kick.wav".to_string()), None, Some("User/Gone.wav".to_string())];
        let (inst, states) = instrument(card, &pads, &cache).unwrap();
        assert_eq!(inst.multi.key_zones.len(), 8);
        assert!(inst.exact);
        assert_eq!(states[0].secs, Some(0.1));
        assert!(states[1].secs.is_none() && states[1].error.is_none(), "an empty pad");
        assert!(states[2].error.is_some(), "a missing file is reported");
        assert!(inst.slots[0][0].is_some() && inst.slots[2][0].is_none());
        assert!(instrument(card, &[Some("../x.wav".into())], &cache).is_err());
    }

    #[test]
    fn saves_an_eldrum_with_its_samples() {
        let d = tmp("save");
        let card = d.as_path();
        fs::create_dir_all(card.join("Elektron")).unwrap();
        sine_wav(&card.join("User/a/Kick 1.wav"), 100);
        sine_wav(&card.join("Elektron/Lib/SD.wav"), 100);
        let pads = vec![Some("User/a/Kick 1.wav".to_string()), None, Some("Elektron/Lib/SD.wav".to_string())];
        let saved = save(card, "My Kit", &pads).unwrap();
        assert_eq!(saved.rel, "User/Drum Sets/My Kit/My Kit.eldrum");
        assert_eq!(saved.samples, 2);
        let dir = card.join("User/Drum Sets/My Kit");
        assert!(dir.join("1_Kick 1.wav").is_file() && dir.join("3_SD.wav").is_file());
        let text = fs::read_to_string(dir.join("My Kit.eldrum")).unwrap();
        assert!(text.starts_with("# ELEKTRON DRUM SET MAPPING FORMAT\nversion = 0\nname = 'My Kit'\n"), "{text}");
        assert!(text.contains("sample = '1_Kick 1.wav'") && text.contains("sample = ''"));
        assert!(!text.contains("loop-mode"));
        let back = elmulti::parse(&text).unwrap();
        assert_eq!(back.key_zones.iter().map(|z| z.pitch).collect::<Vec<_>>(), PAD_PITCHES);
        let again = save(card, "my kit", &pads).unwrap_err();
        assert!(again.contains("already exists"), "{again}");
        assert!(save(card, "Empty", &[None, None]).is_err());
        assert!(!card.join("User/Drum Sets/My Kit.tontools-part").exists());
    }
}
