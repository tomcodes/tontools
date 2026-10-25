//! Samples: every audio file on the card (`User/` and the factory library in `Elektron/`), for
//! browsing and auditioning. Listing only walks the folders; headers are read per folder shown
//! ([`metas`]) and the "used" flags come from one pass over projects, `.elmulti` files and presets
//! ([`used`]), so opening the tool stays fast on a card of tens of thousands of files.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::decode::{self, AudioMeta};
use crate::loop_hint::{self, LoopHint};
use crate::{backup, elmulti, project, tvpst};

/// Folders listed, in this order: the user's files, then the factory library.
pub const ROOTS: [&str; 2] = ["User", "Elektron"];
const AUDIO_EXT: &[&str] = &["wav", "aif", "aiff", "flac"];
/// Longest audition, in samples (all channels): about 9 minutes of 48 kHz stereo, ~200 MB decoded.
const MAX_AUDITION_SAMPLES: u64 = 50_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleFile {
    /// Relative to the card root, `/`-separated.
    pub rel: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleMeta {
    pub rel: String,
    pub meta: Option<AudioMeta>,
    /// Why the header could not be read.
    pub error: Option<String>,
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

/// A sample of the card checked and ready to decode: its path, header and loop hint.
pub struct Prepared {
    pub path: PathBuf,
    pub meta: AudioMeta,
    pub loop_hint: Option<LoopHint>,
}

/// Resolves a card sample and reads its header, refusing what is too long to audition.
pub fn prepare(card: &Path, rel: &str) -> Result<Prepared, String> {
    let root = backup::card_root(card)?;
    let path = resolve(&root, rel)?;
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

/// Files under the card's listed folders, junk skipped (folders and files such as `.DS_Store`, `._x`).
fn walk(root: &Path) -> impl Iterator<Item = walkdir::DirEntry> + '_ {
    ROOTS.iter().flat_map(move |r| {
        WalkDir::new(root.join(r))
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| !backup::is_junk(&e.file_name().to_string_lossy()))
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
    })
}

/// Every audio file of the card, sorted by path (case-insensitive, as the card is exFAT).
pub fn list(card: &Path) -> Result<Vec<SampleFile>, String> {
    let root = backup::card_root(card)?;
    let mut out: Vec<SampleFile> = walk(&root)
        .filter(|e| AUDIO_EXT.contains(&ext_of(e.path()).as_str()))
        .map(|e| SampleFile { rel: rel_string(e.path(), &root), size: e.metadata().map(|m| m.len()).unwrap_or(0) })
        .collect();
    out.sort_by_cached_key(|f| f.rel.to_lowercase());
    Ok(out)
}

/// `rel` resolved under the card root; refuses anything that would leave it.
fn resolve(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!("{rel}: not a path on the card"));
    }
    Ok(root.join(p))
}

/// Headers of the given files (relative to the card root), in the same order.
pub fn metas(card: &Path, rels: &[String]) -> Result<Vec<SampleMeta>, String> {
    let root = backup::card_root(card)?;
    Ok(rels
        .iter()
        .map(|rel| match resolve(&root, rel).and_then(|p| decode::meta(&p)) {
            Ok(meta) => SampleMeta { rel: rel.clone(), meta: Some(meta), error: None },
            Err(e) => SampleMeta { rel: rel.clone(), meta: None, error: Some(e) },
        })
        .collect())
}

/// Audio files referenced by a project's sample table, a `.elmulti` slot or a preset, and those
/// played looped. `.elmulti` files and presets are read in both listed folders, so factory samples
/// used by the factory library count as used.
pub fn usage(card: &Path) -> Result<Usage, String> {
    let root = backup::card_root(card)?;
    let mut set: HashSet<String> = HashSet::new();
    let mut looped: HashSet<String> = HashSet::new();
    for dir in project::list_projects(&root)? {
        if let Ok(info) = project::inspect(&dir) {
            set.extend(info.samples.iter().map(|s| s.path.to_lowercase()));
            for slot in info.mappings.iter().flat_map(|m| &m.key_zones).flat_map(|z| &z.velocity_layers).flat_map(|l| &l.sample_slots) {
                if slot.loop_mode.as_deref() == Some("Forward") {
                    if let Some(s) = info.samples.iter().find(|s| Some(s.id) == slot.sample_id) {
                        looped.insert(s.path.to_lowercase());
                    }
                }
            }
        }
    }
    for e in walk(&root) {
        let folder = e.path().parent().unwrap_or(&root);
        let folder_rel = folder.strip_prefix(&root).unwrap_or(folder);
        match ext_of(e.path()).as_str() {
            "elmulti" => {
                if let Ok(multi) = elmulti::read(e.path()) {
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
                if let Ok(refs) = tvpst::references(e.path(), folder_rel) {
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

/// Decodes one file of the card for playback, with its peak envelope over `points` columns.
/// Decodes one file of the card whole, with its peak envelope over `points` columns. The Samples
/// tool streams instead (see `commands::audition_sample`); this serves files whose header gives no
/// length.
pub fn load(card: &Path, rel: &str, points: usize) -> Result<(decode::Decoded, Waveform), String> {
    let p = prepare(card, rel)?;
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
        assert_eq!(rels, ["Elektron/Lib/factory.WAV", "User/Multi-sampled Instruments/K/K_C4.wav", "User/Single Samples/loose.wav"]);
        assert!(list(&root.join("User/Single Samples")).is_err(), "only a card");
    }

    #[test]
    fn reads_headers_and_refuses_paths_off_the_card() {
        let root = card("metas");
        let m = metas(&root, &["User/Single Samples/loose.wav".into(), "User/missing.wav".into(), "../etc/passwd".into()]).unwrap();
        let loose = m[0].meta.as_ref().unwrap();
        assert_eq!((loose.sample_rate, loose.channels, loose.frames), (44_100, 2, Some(100)));
        assert!(m[1].error.is_some());
        assert!(m[2].error.as_deref().unwrap().contains("not a path on the card"));
        assert!(load(&root, "../x.wav", 10).is_err());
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
