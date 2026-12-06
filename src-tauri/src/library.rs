//! Samples: every audio file on the card (`User/` and the factory library in `Elektron/`), or under
//! any folder chosen instead, for browsing and auditioning. Listing reads the folder's shared index
//! ([`crate::file_index`]); headers are read per folder shown
//! ([`metas`]) and the "used" flags come from one pass over projects, `.elmulti` files and presets
//! ([`used`]), so opening the tool stays fast on a card of tens of thousands of files.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::decode::{self, AudioMeta};
use crate::loop_hint::{self, LoopHint};
use crate::file_index::{self, FileIndex};
use crate::{backup, elmulti, project, tvpst};

/// Folders listed on a card, in this order: the user's files, then the factory library.
pub const ROOTS: [&str; 2] = ["User", "Elektron"];
const AUDIO_EXT: &[&str] = &["wav", "aif", "aiff", "flac"];
/// Tonverk presets, listed with the samples: auditioning one plays a sequence through its samples.
pub const PRESET_EXT: &str = "tvpst";
/// Longest audition, in samples (all channels): about 9 minutes of 48 kHz stereo, ~200 MB decoded.
const MAX_AUDITION_SAMPLES: u64 = 50_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleFile {
    /// Relative to the folder browsed (the card root, or the folder chosen), `/`-separated.
    pub rel: String,
    pub size: u64,
}

/// Where a listing stands: "Finding files" (`done` = entries found so far, `total` 0 as it is
/// unknown), sent while the folder is walked ([`crate::file_index`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListProgress {
    pub phase: String,
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleMeta {
    pub rel: String,
    pub meta: Option<AudioMeta>,
    /// For a preset (`.tvpst`): its machine and the size of its multi-sample (0 key zones for a
    /// preset that cannot be played here, which then also has an `error`).
    #[serde(default)]
    pub preset: Option<PresetMeta>,
    /// Why the header could not be read.
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PresetMeta {
    /// The machine name ([`tvpst::machine_name`]).
    pub machine: String,
    pub key_zones: u32,
    /// Distinct sample files the preset plays.
    pub samples: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Waveform {
    pub channels: u16,
    pub sample_rate: u32,
    pub frames: u64,
    /// (min, max) per column, over all channels.
    pub peaks: Vec<[f32; 2]>,
    /// Peak level of the lows, mids and highs per column (see [`decode::Peaks`]).
    pub bands: Vec<[f32; 3]>,
    /// Loop or one-shot, from the file's metadata or its name (see [`crate::loop_hint`]).
    pub loop_hint: Option<LoopHint>,
    /// Identifies the audition, for the `audition-wave` events that fill `peaks` while it decodes.
    pub token: u64,
    /// `peaks` is final (false while the sample still decodes).
    pub complete: bool,
}

/// A sample checked and ready to decode: its path, header and loop hint.
pub struct Prepared {
    pub path: PathBuf,
    pub meta: AudioMeta,
    pub loop_hint: Option<LoopHint>,
}

/// Resolves a sample of the folder browsed and reads its header, refusing what is too long to audition.
pub fn prepare(root: &Path, rel: &str) -> Result<Prepared, String> {
    let path = resolve(&browsed(root)?, rel)?;
    let meta = decode::meta(&path)?;
    if meta.frames.unwrap_or(0) * meta.channels as u64 > MAX_AUDITION_SAMPLES {
        return Err(format!("too long to audition ({} min)", meta.frames.unwrap_or(0) / meta.sample_rate.max(1) as u64 / 60));
    }
    let loop_hint = loop_hint::detect(&path, rel);
    Ok(Prepared { path, meta, loop_hint })
}

/// What the card's projects, `.elmulti` files and presets do with its samples, as lower-case
/// card-relative paths (the card is exFAT).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub used: Vec<String>,
    /// Played with `loop-mode = Forward` by a `.elmulti` or a project's multi-sample.
    pub looped: Vec<String>,
}

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default()
}

fn rel_string(path: &Path, root: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// The folder browsed: a card or any folder on disk.
fn browsed(root: &Path) -> Result<PathBuf, String> {
    if root.is_dir() {
        Ok(root.to_path_buf())
    } else {
        Err(format!("{}: no such folder", root.display()))
    }
}

/// Every audio file of the card, or of any other folder, sorted by path (case-insensitive, as the
/// card is exFAT). Walks the folder: the app reads its shared index instead ([`list_in`]).
pub fn list(root: &Path) -> Result<Vec<SampleFile>, String> {
    Ok(list_in(&file_index::build(&browsed(root)?, |_| {})?))
}

/// The audio files and presets of an index: on a card, those under [`ROOTS`]; elsewhere the whole
/// folder. Junk left out.
pub fn list_in(index: &FileIndex) -> Vec<SampleFile> {
    let card = backup::looks_like_sd_card(&index.root);
    let mut out: Vec<SampleFile> = index
        .files()
        .filter(|e| !card || ROOTS.iter().any(|r| e.is_under(r)))
        .filter(|e| {
            let ext = e.ext();
            AUDIO_EXT.contains(&ext.as_str()) || ext == PRESET_EXT
        })
        .map(|e| SampleFile { rel: e.rel.clone(), size: e.size })
        .collect();
    out.sort_by_cached_key(|f| f.rel.to_lowercase());
    out
}

/// `rel` resolved under the folder browsed; refuses anything that would leave it.
fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("{rel}: not a path inside the folder browsed"));
    }
    Ok(root.join(p))
}

/// Whether `rel` is a Tonverk preset rather than an audio file.
pub fn is_preset(rel: &str) -> bool {
    ext_of(Path::new(rel)) == PRESET_EXT
}

fn preset_meta(s: &tvpst::PresetSound) -> PresetMeta {
    let mut samples: Vec<&str> = s.multi.key_zones.iter().flat_map(|z| &z.velocity_layers).flat_map(|l| &l.sample_slots).map(|x| x.sample.as_str()).collect();
    samples.sort_unstable();
    samples.dedup();
    PresetMeta { machine: s.machine.into(), key_zones: s.multi.key_zones.len() as u32, samples: samples.len() as u32 }
}

/// A preset of the folder browsed, read as the multi-sample it plays.
pub fn preset(root: &Path, rel: &str) -> Result<(PathBuf, tvpst::PresetSound), String> {
    let path = resolve(&browsed(root)?, rel)?;
    let sound = tvpst::sound(&path)?;
    Ok((path, sound))
}

/// The setup of a preset of the folder browsed (see [`crate::preset_setup`]).
pub fn preset_setup(root: &Path, rel: &str) -> Result<crate::preset_setup::PresetSetup, String> {
    crate::preset_setup::read(&resolve(&browsed(root)?, rel)?)
}

/// Headers of the given files (relative to the folder browsed), in the same order.
pub fn metas(root: &Path, rels: &[String]) -> Result<Vec<SampleMeta>, String> {
    let root = browsed(root)?;
    Ok(rels
        .iter()
        .map(|rel| {
            if is_preset(rel) {
                let path = resolve(&root, rel);
                return match path.as_ref().map_err(Clone::clone).and_then(|p| tvpst::sound(p)) {
                    Ok(s) => SampleMeta { rel: rel.clone(), meta: None, preset: Some(preset_meta(&s)), error: None },
                    // Not playable here (Grainer, Wavefinder…) but readable: keep its machine for the list.
                    Err(e) => {
                        let machine = path.ok().and_then(|p| tvpst::machine(&p));
                        let preset = machine.map(|m| PresetMeta { machine: m.into(), key_zones: 0, samples: 0 });
                        SampleMeta { rel: rel.clone(), meta: None, preset, error: Some(e) }
                    }
                };
            }
            match resolve(&root, rel).and_then(|p| decode::meta(&p)) {
                Ok(meta) => SampleMeta { rel: rel.clone(), meta: Some(meta), preset: None, error: None },
                Err(e) => SampleMeta { rel: rel.clone(), meta: None, preset: None, error: Some(e) },
            }
        })
        .collect())
}

/// Audio files referenced by a project's sample table, a `.elmulti` slot or a preset, and those
/// played looped. `.elmulti` files and presets are read in both listed folders, so factory samples
/// used by the factory library count as used.
pub fn usage(card: &Path) -> Result<Usage, String> {
    let root = backup::card_root(card)?;
    usage_in(&file_index::build(&root, |_| {})?, &crate::read_cache::ReadCache::default())
}

/// [`usage`] over the card's index (its root must be the card root), reading through `cache`.
pub fn usage_in(index: &FileIndex, cache: &crate::read_cache::ReadCache) -> Result<Usage, String> {
    let root = backup::card_root(&index.root)?;
    let mut set: HashSet<String> = HashSet::new();
    let mut looped: HashSet<String> = HashSet::new();
    for dir in project::list_projects(&root)? {
        if let Ok(info) = cache.project(&dir, Some(index), &mut |_, _| {}) {
            set.extend(info.samples.iter().map(|s| s.path.to_lowercase()));
            set.extend(info.wavetables.iter().map(|w| w.path.to_lowercase()));
            for slot in info.mappings.iter().flat_map(|m| &m.key_zones).flat_map(|z| &z.velocity_layers).flat_map(|l| &l.sample_slots) {
                if slot.loop_mode.as_deref() == Some("Forward") {
                    if let Some(s) = info.samples.iter().find(|s| Some(s.id) == slot.sample_id) {
                        looped.insert(s.path.to_lowercase());
                    }
                }
            }
        }
    }
    for e in index.files().filter(|e| ROOTS.iter().any(|r| e.is_under(r))) {
        let rel = e.rel_path();
        let path = root.join(&rel);
        let folder_rel = rel.parent().unwrap_or(Path::new(""));
        match e.ext().as_str() {
            "elmulti" => {
                if let Ok(multi) = cache.elmulti(&path, e) {
                    for slot in multi.key_zones.iter().flat_map(|z| &z.velocity_layers).flat_map(|l| &l.sample_slots) {
                        let key = rel_string(&folder_rel.join(&slot.sample), Path::new("")).to_lowercase();
                        if slot.loop_mode == Some(elmulti::LoopMode::Forward) {
                            looped.insert(key.clone());
                        }
                        set.insert(key);
                    }
                }
            }
            "tvpst" => {
                if let Ok(refs) = cache.preset_references(&path, folder_rel, e) {
                    set.extend(refs.into_iter().map(|r| r.to_lowercase()));
                }
            }
            _ => {}
        }
    }
    let sorted = |s: HashSet<String>| {
        let mut v: Vec<String> = s.into_iter().collect();
        v.sort();
        v
    };
    Ok(Usage { used: sorted(set), looped: sorted(looped) })
}

/// Decodes one file of the folder browsed whole, with its peak envelope over `points` columns. The Samples
/// tool streams instead (see `commands::audition_sample`); this serves files whose header gives no
/// length.
pub fn load(root: &Path, rel: &str, points: usize) -> Result<(decode::Decoded, Waveform), String> {
    let p = prepare(root, rel)?;
    let d = decode::decode(&p.path)?;
    let pk = decode::peaks(&d, points);
    let wave = Waveform {
        channels: d.channels,
        sample_rate: d.sample_rate,
        frames: (d.samples.len() / d.channels.max(1) as usize) as u64,
        peaks: pk.columns,
        bands: pk.bands,
        loop_hint: p.loop_hint,
        token: 0,
        complete: true,
    };
    Ok((d, wave))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wav;
    use std::fs;

    fn card(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("tontools-library-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let user = root.join("User");
        wav::write_24bit(&user.join("Multi-sampled Instruments/K/K_C4.wav").tap_dir(), 48_000, 1, &[0.1; 480]).unwrap();
        wav::write_24bit(&user.join("Single Samples/loose.wav").tap_dir(), 44_100, 2, &[0.0; 200]).unwrap();
        fs::write(user.join("Single Samples/._loose.wav"), b"junk").unwrap();
        fs::write(user.join("Single Samples/notes.txt"), b"x").unwrap();
        fs::write(
            user.join("Multi-sampled Instruments/K/K.elmulti"),
            "version = 0\nname = 'K'\n\n[[key-zones]]\npitch = 60\nkey-center = 60.0\n\n[[key-zones.velocity-layers]]\nvelocity = 0.0\nstrategy = 'Forward'\n\n[[key-zones.velocity-layers.sample-slots]]\nsample = 'K_C4.wav'\nloop-mode = 'Forward'\n",
        )
        .unwrap();
        wav::write_24bit(&root.join("Elektron/Lib/factory.WAV").tap_dir(), 48_000, 1, &[0.0; 100]).unwrap();
        fs::write(
            root.join("Elektron/Lib/KIT.tvpst"),
            "version = 2\n\n[parameters]\ngen_machine = '0'\ngen_oneshot_sample_slot = '/mnt/sdcard/Elektron/Lib/factory.WAV'\n",
        )
        .unwrap();
        root
    }

    trait TapDir {
        fn tap_dir(self) -> Self;
    }
    impl TapDir for PathBuf {
        fn tap_dir(self) -> Self {
            fs::create_dir_all(self.parent().unwrap()).unwrap();
            self
        }
    }

    #[test]
    fn lists_user_and_factory_audio_without_junk() {
        let root = card("list");
        let rels: Vec<String> = list(&root).unwrap().into_iter().map(|f| f.rel).collect();
        assert_eq!(rels, ["Elektron/Lib/factory.WAV", "Elektron/Lib/KIT.tvpst", "User/Multi-sampled Instruments/K/K_C4.wav", "User/Single Samples/loose.wav"], "presets listed too");
        let other: Vec<String> = list(&root.join("User")).unwrap().into_iter().map(|f| f.rel).collect();
        assert_eq!(other, ["Multi-sampled Instruments/K/K_C4.wav", "Single Samples/loose.wav"], "any folder, whole, relative to it");
        assert!(list(&root.join("missing")).is_err());
    }

    #[test]
    fn reads_headers_and_refuses_paths_off_the_card() {
        let root = card("metas");
        let m = metas(&root, &["User/Single Samples/loose.wav".into(), "User/missing.wav".into(), "../etc/passwd".into()]).unwrap();
        let loose = m[0].meta.as_ref().unwrap();
        assert_eq!((loose.sample_rate, loose.channels, loose.frames), (44_100, 2, Some(100)));
        assert!(m[1].error.is_some());
        assert!(m[2].error.as_deref().unwrap().contains("not a path inside"));
        assert!(load(&root, "../x.wav", 10).is_err());
    }

    #[test]
    fn reads_a_preset_as_its_multi_sample() {
        let root = card("preset");
        let m = metas(&root, &["Elektron/Lib/KIT.tvpst".into()]).unwrap();
        assert_eq!(m[0].preset, Some(PresetMeta { machine: tvpst::SINGLE_PLAYER.into(), key_zones: 1, samples: 1 }));
        assert!(m[0].meta.is_none() && m[0].error.is_none());
        let (_, sound) = preset(&root, "Elektron/Lib/KIT.tvpst").unwrap();
        assert_eq!(sound.card_root, root);
        assert_eq!(sound.multi.key_zones[0].velocity_layers[0].sample_slots[0].sample, "Elektron/Lib/factory.WAV");
        assert!(preset(&root, "../KIT.tvpst").is_err());
    }

    #[test]
    fn keeps_the_machine_of_a_preset_it_cannot_play() {
        let root = card("unplayable");
        fs::create_dir_all(root.join("User/Presets")).unwrap();
        fs::write(
            root.join("User/Presets/WT.tvpst"),
            "[parameters]\ngen_machine = '5'\ngen_wavetable_slot_osc1 = '/mnt/sdcard/User/Wavetables/born.wav'\n",
        )
        .unwrap();
        fs::write(root.join("User/Presets/Broken.tvpst"), "version = [").unwrap();
        let m = metas(&root, &["User/Presets/WT.tvpst".into(), "User/Presets/Broken.tvpst".into()]).unwrap();
        assert_eq!(m[0].preset, Some(PresetMeta { machine: tvpst::WAVEFINDER.into(), key_zones: 0, samples: 0 }));
        assert!(m[0].error.as_deref().unwrap().contains("Wavefinder presets cannot be played"));
        assert_eq!(m[1].preset, None, "an unreadable file has no machine");
        assert!(m[1].error.is_some());
    }

    #[test]
    fn flags_samples_used_by_multi_samples_and_presets() {
        let root = card("used");
        let usage = usage(&root).unwrap();
        let u = &usage.used;
        assert!(u.contains(&"user/multi-sampled instruments/k/k_c4.wav".to_string()));
        assert!(u.contains(&"elektron/lib/factory.wav".to_string()), "factory preset counts");
        assert!(!u.iter().any(|r| r.contains("loose")));
        assert_eq!(usage.looped, ["user/multi-sampled instruments/k/k_c4.wav"], "played with loop-mode Forward");
    }

    #[test]
    fn loads_a_sample_with_its_envelope() {
        let root = card("load");
        let (d, w) = load(&root, "User/Multi-sampled Instruments/K/K_C4.wav", 48).unwrap();
        assert_eq!((w.channels, w.sample_rate, w.frames, w.peaks.len()), (1, 48_000, 480, 48));
        assert_eq!(d.samples.len(), 480);
        assert!((w.peaks[0][1] - 0.1).abs() < 1e-4);
    }
}
