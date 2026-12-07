//! Tonverk project inspection: which samples and multi-samples a project references.
//!
//! A project lives in `User/Projects/<Name>/` as a RocksDB database (read by [`crate::sst`]).
//! Keys are paths in a typed object tree, values raw little-endian scalars or strings. The parts
//! used here, as seen on firmware writing `ProjectV15`:
//!
//! ```text
//! /project/tag                                               'ProjectV15'
//! /project/data/samples/<id>/data/data                       path relative to the card root
//! /project/data/sample_mappings/<m>/data/name                multi-sample name
//! /project/data/sample_mappings/<m>/data/loaded_from/some    absolute path of the source file on the
//!                                                            device (`/mnt/sdcard/User/.../X.elmulti`)
//! /project/data/sample_mappings/<m>/data/key_zones/<z>/data/nominal_pitch        u8
//! /project/data/sample_mappings/<m>/data/key_zones/<z>/data/pitch_keycenter      f32
//! .../key_zones/<z>/data/velocity_layers/<l>/data/nominal_velocity               u8
//! .../velocity_layers/<l>/data/strategy/data/tag                                 'Forward' …
//! .../velocity_layers/<l>/data/sample_slots/<s>/data/sample_slot                 u32, id in samples
//! .../sample_slots/<s>/data/loop_mode/some/data/tag | /none                      'Off' | 'Forward'
//! .../sample_slots/<s>/data/{loop_start,loop_end,loop_crossfade,trim_start,trim_end}/some | /none   u32
//! .../sample_slots/<s>/data/keep_looping_on_release/some | /none                 u8
//! ```
//!
//! Kits hold the sound of each track, one kit per pattern (kit n = pattern n, A01 = 0 … H16 = 127).
//! A kit stores only the parameters that were set, each by number, as an `f32`:
//!
//! ```text
//! /project/data/kits/<k>/data/presets/<node>/data/parameters/<p>/data/data   f32 (ProjectV15)
//! /project/data/kits/<k>/data/presets/<node>/data/parameters/<p>             f32 (ProjectV19)
//! ```
//!
//! `<node>` is `TTNN`: track `TT` (01-16), element `NN`; `04` is the track's SRC machine. Its
//! parameter 0 is the machine, numbered as the presets' `gen_machine` ([`crate::tvpst::machine_name`];
//! absent = 0), and the sound it plays is a number in a table:
//!
//! ```text
//! 0 Single Player   parameter 7      samples
//! 1 Multi Player    parameter 86     sample_mappings
//! 2 Subtracks       parameter 168    sample_mappings
//! 3 MIDI            none
//! 4 Grainer         parameter 715    samples
//! 5 Wavefinder      parameters 940 / 941   wavetables (oscillators 1 / 2)
//! 6 Waveswarmer     parameter 1045   wavetables
//! 7 Stretcher       parameter 1136   samples
//! ```
//!
//! A parameter of another machine stays in the kit when the machine changes, so only the one of
//! the current machine is read. Only the audio tracks 1-8 play samples. None of this is documented
//! by Elektron: it was read off real projects, and 3, 4, 6 and 7 with their parameters come from a
//! community study of firmware 1.5.0 projects (one machine per track); see [`track_sounds`]. Sample
//! locks on sequencer steps are not read yet; where they are is known (below).
//!
//! Presets, patterns and sequencer data are present too but not decoded.
//!
//! **Parameter locks** (found on real projects, both `ProjectV15` and `ProjectV19`, not read yet). A
//! pattern's track points at its sequence: `/project/data/patterns/<p>/data/tracks/<t>/data/sequence_id`
//! (u16 LE, `<t>` 0-based). A sequence holds its trigs in `/project/data/sequences/<s>/data/events/…` and its
//! locks in three tables, `event_modifiers/<id>` (one trig), `group_modifiers/<id>` (a group of trigs) and
//! `tick_modifiers/<id>`, each with
//! `…/data/plocks_by_destination/<TTNN>/data/node_plocks/<param>/data/value/data/data` = an `f32`
//! (value tag `Constant`), `<TTNN>` and `<param>` being the kits' node and parameter numbers (node `TT04` =
//! the machine of track TT). A **sample lock** is then a lock on the parameter that holds the sound of the
//! track's machine (7, 86, 168, 715, 940 / 941, 1045, 1136, table above), its value the number of the
//! sound in that table. Checked once: CUMBERSOME WOOMERA (`ProjectV15`), pattern A01 track 3 plays sequence 2
//! on Subtracks with multi-sample 2 (kit parameter 168 = 2), and sequence 2 holds a `group_modifiers` lock
//! on node `00304` parameter 168 = 2, the same drum set. Still to check on a controlled project: a lock
//! pointing at another sound than the track's (a Single Player trig locked to another pool sample, parameter
//! 7), whose value should be that sample's id. Until then, read them only to count a sound as used, never to
//! show where it plays.
//!
//! Firmware 1.5.0 writes `ProjectV19`, where most objects are packed into one binary value per key
//! instead of a key tree:
//!
//! ```text
//! /project/tag                              'ProjectV19'
//! /project/data/samples/<id>                0x02, varint length, path relative to the card root
//! /project/data/wavetables/<id>             path relative to the card root, as is
//! /project/data/sample_mappings/<m>         packed multi-sample: key zones, layers, slots, then
//!                                           `loaded_from` (`/mnt/sdcard/...`) and the name, each
//!                                           a length byte then the text, at the very end
//! ```
//!
//! The values follow the `postcard` encoding (Rust serde): `u8` and `bool` as one byte, other
//! integers as varints, `f32` as 4 bytes, an `Option` as 0 or 1 then the value, a list or a
//! string as a varint length then the items, an enum as its variant number, fields in the order
//! of the `ProjectV15` keys. A packed multi-sample ([`packed_mapping`]):
//!
//! ```text
//! 0x02, key zones: count, then per zone
//!   nominal_pitch u8, pitch_keycenter f32, velocity layers: count, then per layer
//!     nominal_velocity u8, sample slots: count, then per slot
//!       keep_looping_on_release Option<bool>, loop_crossfade / loop_end Option<varint>,
//!       loop_mode Option<variant> (0 = Forward), loop_start Option<varint>, sample_slot varint
//!       (0 = empty), trim_end / trim_start Option<varint>
//!     strategy variant (0 = Forward)
//! an Option<varint> of unknown meaning, loaded_from Option<string>, name string
//! ```
//!
//! When a value does not parse that way, only its name and source are read from its tail
//! ([`ProjectInfo::mappings_decoded`] is then false).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{sst, tvpst};

/// Project formats whose layout is known. Any other tag is reported as unsupported: its samples
/// cannot be listed, so nothing can be said about what it uses.
pub const SUPPORTED_FORMATS: [&str; 2] = ["ProjectV15", "ProjectV19"];

/// The firmware that writes a project format, as far as it is known: the database does not store
/// the firmware version itself, only the format tag. `ProjectV19` appeared with 1.5.0.
pub fn firmware_of(tag: &str) -> Option<&'static str> {
    match tag {
        "ProjectV15" => Some("before 1.5.0"),
        "ProjectV19" => Some("1.5.0 or later"),
        _ => None,
    }
}

/// A sample the project references, by its index in the project's sample table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSample {
    pub id: u32,
    /// As stored: relative to the card root (`User/...` or `Elektron/...`).
    pub path: String,
    /// Whether the file exists on the card. `None` when the project is not on a card layout.
    pub exists: Option<bool>,
    /// Number of sample slots across all multi-samples pointing at this sample.
    pub slot_uses: u32,
    /// Its slot in the project's pool as the device shows it ([`pool_slot`]): `038` for a sample,
    /// `W021` for a wavetable. `None` for a sample loaded with an instrument (ids from 8191 down).
    #[serde(default)]
    pub pool_slot: Option<String>,
    /// The patterns and tracks that play it, directly or through a multi-sample or drum set.
    #[serde(default)]
    pub uses: Vec<SoundUse>,
}

/// One track of one pattern that plays a sound (see the module notes on kits).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SoundUse {
    /// Pattern as the device names it: `A01` … `H16`.
    pub pattern: String,
    /// Audio track, 1-8.
    pub track: u8,
    /// SRC machine, as the manual names it ([`tvpst::machine_name`]).
    pub machine: String,
    /// Subtrack (1-8, the key zones of the drum set in order) holding the sample.
    pub subtrack: Option<u8>,
    /// Wavefinder oscillator, 1 or 2.
    pub oscillator: Option<u8>,
}

impl SoundUse {
    /// "A02 track 5 subtrack 3 (Subtracks)".
    pub fn label(&self) -> String {
        let mut s = format!("{} track {}", self.pattern, self.track);
        if let Some(n) = self.subtrack {
            s.push_str(&format!(" subtrack {n}"));
        }
        if let Some(n) = self.oscillator {
            s.push_str(&format!(" oscillator {n}"));
        }
        format!("{s} ({})", self.machine)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSampleSlot {
    pub sample_id: Option<u32>,
    pub loop_mode: Option<String>,
    pub loop_start: Option<u32>,
    pub loop_end: Option<u32>,
    pub loop_crossfade: Option<u32>,
    pub keep_looping_on_release: Option<bool>,
    pub trim_start: Option<u32>,
    pub trim_end: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectVelocityLayer {
    pub nominal_velocity: u8,
    pub strategy: Option<String>,
    pub sample_slots: Vec<ProjectSampleSlot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectKeyZone {
    pub pitch: u8,
    pub key_center: f32,
    pub velocity_layers: Vec<ProjectVelocityLayer>,
}

/// A multi-sample as embedded in the project (a copy of the `.elmulti` it was loaded from).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectMapping {
    pub id: u32,
    pub name: String,
    /// The `.elmulti` (or `.eldrum`) it was loaded from, relative to the card root (the device's
    /// `/mnt/sdcard/` prefix stripped). `None` when the project does not record it.
    pub loaded_from: Option<String>,
    /// Whether that file still exists on the card; `None` when unknown.
    pub source_exists: Option<bool>,
    pub key_zones: Vec<ProjectKeyZone>,
    pub slot_count: u32,
    /// Distinct sample ids used by its slots.
    pub sample_ids: Vec<u32>,
    /// The patterns and tracks that play it.
    #[serde(default)]
    pub uses: Vec<SoundUse>,
}

/// A sound the tracks play by a number the project's table no longer holds (see [`track_sounds`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnknownSound {
    /// `sample`, `wavetable` or `multi-sample`.
    pub table: String,
    pub id: u32,
    /// "sample 057", "wavetable W003", "multi-sample #2": pool slots as the device shows them.
    pub label: String,
    /// The tracks that play it.
    pub uses: Vec<SoundUse>,
}

fn unknown_label(table: &str, id: u32) -> String {
    match pool_slot(id, table == "wavetable") {
        Some(slot) if table != "multi-sample" => format!("{table} {slot}"),
        _ => format!("{table} #{id}"),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectInfo {
    pub dir: PathBuf,
    pub name: String,
    /// `/project/tag`, e.g. `ProjectV15`.
    pub version_tag: String,
    /// Card root the sample paths are relative to, when the project sits in `<root>/User/Projects/`.
    pub card_root: Option<PathBuf>,
    pub samples: Vec<ProjectSample>,
    /// Wavetables the project uses (`ProjectV19`), relative to the card root; `slot_uses` is 0.
    pub wavetables: Vec<ProjectSample>,
    pub mappings: Vec<ProjectMapping>,
    /// Samples and wavetables not found on the card.
    pub missing_samples: u32,
    /// The project's format is one of [`SUPPORTED_FORMATS`].
    pub format_supported: bool,
    /// Firmware that saved it, from the format tag ([`firmware_of`]): "1.5.0 or later"…
    pub firmware: Option<String>,
    /// Key zones, layers and slots of the multi-samples were read (false when a packed
    /// `ProjectV19` multi-sample did not parse: only its name and source are then known, and
    /// sample `slot_uses` are 0).
    pub mappings_decoded: bool,
    /// Sounds the tracks' current machines play by a number missing from its table, likeliest
    /// silent on the device. Only for `ProjectV19`, whose machine parameters were checked on
    /// controlled projects; 0 (nothing loaded) is never listed.
    #[serde(default)]
    pub unknown_sounds: Vec<UnknownSound>,
    pub warnings: Vec<String>,
    /// Unix seconds. Creation = mtime of `IDENTITY` (written once when the database is created).
    pub created: Option<u64>,
    /// Unix seconds. Last save = newest of `CURRENT` and the `.sst` files (rewritten on every save).
    pub last_saved: Option<u64>,
    /// Size of the project folder itself.
    pub project_bytes: u64,
    /// Footprint of the referenced samples that exist on the card, split by location.
    pub user_sample_bytes: u64,
    pub user_sample_count: u32,
    pub factory_sample_bytes: u64,
    pub factory_sample_count: u32,
    pub patterns: u32,
    pub sequences: u32,
    pub songs: u32,
}

fn mtime_secs(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

/// Dates and size read from the project folder's files.
fn folder_facts(dir: &Path) -> (Option<u64>, Option<u64>, u64) {
    let created = mtime_secs(&dir.join("IDENTITY"));
    let mut last_saved = mtime_secs(&dir.join("CURRENT"));
    let mut bytes = 0;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.filter_map(Result::ok) {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            bytes += meta.len();
            let apple_double = e.file_name().to_string_lossy().starts_with("._");
            if !apple_double && e.path().extension().and_then(|x| x.to_str()) == Some("sst") {
                if let Some(t) = mtime_secs(&e.path()) {
                    last_saved = Some(last_saved.map_or(t, |c| c.max(t)));
                }
            }
        }
    }
    (created, last_saved, bytes)
}

/// Lists the project folders of a card (every directory under `User/Projects/`).
pub fn list_projects(card: &Path) -> Result<Vec<PathBuf>, String> {
    let projects = crate::backup::card_root(card)?.join("User/Projects");
    if !projects.is_dir() {
        return Ok(Vec::new());
    }
    let mut out: Vec<PathBuf> = std::fs::read_dir(&projects)
        .map_err(|e| format!("cannot list {}: {e}", projects.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.join("CURRENT").is_file())
        .collect();
    out.sort();
    Ok(out)
}

/// Name of the project currently loaded on the device, read from the card's
/// `.system/active_project` database (`ActiveDbV2`, key `/project/data/info/data/saved_project_name/some`).
/// `None` when the card has no such database or it names no saved project.
pub fn active_project_name(card_root: &Path) -> Option<String> {
    active_project_name_with_progress(card_root, &mut |_, _| {})
}

/// [`active_project_name`], reporting `(bytes read, total bytes)`: the device's working copy of the
/// loaded project is big (tens of MB, ~1 M keys).
pub fn active_project_name_with_progress(card_root: &Path, on_progress: &mut dyn FnMut(u64, u64)) -> Option<String> {
    let db = sst::open_with_progress(&card_root.join(".system/active_project"), on_progress).ok()?;
    db.entries
        .get(b"/project/data/info/data/saved_project_name/some".as_slice())
        .map(|v| String::from_utf8_lossy(v).into_owned())
        .filter(|n| !n.is_empty())
}

/// Checks a new project name and returns the target folder next to `dir`. The card is exFAT
/// (case-insensitive), so a name that only differs by case from a sibling is refused on any OS.
fn target_for(dir: &Path, new_name: &str) -> Result<PathBuf, String> {
    let name = new_name.trim();
    if name.is_empty() {
        return Err("the new project name is empty".into());
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err("the project name cannot contain / or \\".into());
    }
    if !dir.join("CURRENT").is_file() {
        return Err(format!("{} is not a project folder", dir.display()));
    }
    let parent = dir.parent().ok_or("project folder has no parent")?;
    let target = parent.join(name);
    let taken = std::fs::read_dir(parent)
        .map(|rd| rd.filter_map(Result::ok).any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)))
        .unwrap_or(false);
    if target.exists() || taken {
        return Err(format!("a project named {name} already exists"));
    }
    Ok(target)
}

/// True when `dir` is the project the device currently has loaded. The device keeps that
/// project's name in its working database and would lose track of a renamed folder.
pub fn is_active(dir: &Path) -> bool {
    let Some(root) = card_root_of(dir) else { return false };
    let Some(active) = active_project_name(&root) else { return false };
    dir.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(&active)).unwrap_or(false)
}

/// Renames a project folder. Refused for the active project (see [`is_active`]).
pub fn rename(dir: &Path, new_name: &str) -> Result<PathBuf, String> {
    let target = target_for(dir, new_name)?;
    crate::backup::require_writable(dir)?;
    if is_active(dir) {
        return Err("this project is currently loaded on the Tonverk; load another project on the device before renaming it".into());
    }
    std::fs::rename(dir, &target).map_err(|e| format!("cannot rename {}: {e}", dir.display()))?;
    Ok(target)
}

/// One path to rewrite in a project's tables: which table, the entry's number (as in
/// [`ProjectSample::id`]), and the new path relative to the card root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relink {
    pub wavetable: bool,
    pub id: u32,
    pub path: String,
}

/// Points samples or wavetables of a project at other files of the card, by writing the new paths
/// into the project's database as a write-ahead log ([`crate::wal::append`]): nothing else in the
/// project changes, and the device writes the change into its tables the next time it opens it.
/// Each path must be a file on the card (`User/…` or `Elektron/…`). Refused on a read-only card,
/// for the project loaded on the device (its working copy would overwrite the change), and for a
/// format or an entry whose layout is not the one Tontools knows. Returns the log written.
pub fn relink(dir: &Path, changes: &[Relink]) -> Result<PathBuf, String> {
    if changes.is_empty() {
        return Err("nothing to relink".into());
    }
    let root = card_root_of(dir).ok_or("the project is not in User/Projects/ of a card")?;
    crate::backup::require_writable(dir)?;
    if is_active(dir) {
        return Err("this project is currently loaded on the Tonverk; load another project on the device before repairing it".into());
    }
    let db = sst::open(dir)?;
    let tree = Tree { entries: &db.entries };
    let tag = tree.string("/project/tag").ok_or("not a Tonverk project (no /project/tag)")?;
    let v19 = match tag.as_str() {
        "ProjectV15" => false,
        "ProjectV19" => true,
        other => return Err(format!("project format {other} is not supported")),
    };
    let mut ops = Vec::new();
    for c in changes {
        let path = c.path.trim();
        let parts: Vec<&str> = path.split('/').collect();
        if !matches!(parts[0], "User" | "Elektron") || parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") || path.contains('\\') {
            return Err(format!("{path}: not a path on the card"));
        }
        if !root.join(path).is_file() {
            return Err(format!("{path}: no such file on the card"));
        }
        if c.wavetable && !v19 {
            return Err(format!("a {tag} project has no wavetables"));
        }
        let table = if c.wavetable { "wavetables" } else { "samples" };
        let what = if c.wavetable { "wavetable" } else { "sample" };
        let name = tree
            .children(&format!("/project/data/{table}"))
            .into_iter()
            .find(|(id, _)| *id == c.id)
            .map(|(_, name)| name)
            .ok_or(format!("the project holds no {what} {}", c.id))?;
        let (key, value) = match (v19, c.wavetable) {
            (false, false) => {
                let key = format!("/project/data/samples/{name}/data/data");
                if tree.string(&key).is_none() {
                    return Err(format!("{what} {}: unknown layout", c.id));
                }
                (key, path.as_bytes().to_vec())
            }
            (true, false) => {
                let key = format!("/project/data/samples/{name}");
                // 0x02, varint length, path: checked on the current value before writing the same.
                let old = tree.get(&key).ok_or(format!("{what} {}: unknown layout", c.id))?;
                let mut pos = 1;
                let len = sst::varint(old, &mut pos).ok();
                if old.first() != Some(&0x02) || len.map(|l| pos + l as usize) != Some(old.len()) {
                    return Err(format!("{what} {}: unknown layout", c.id));
                }
                let mut v = vec![0x02];
                crate::wal::put_varint(&mut v, path.len() as u64);
                v.extend_from_slice(path.as_bytes());
                (key, v)
            }
            (true, true) => {
                let key = format!("/project/data/wavetables/{name}");
                let old = tree.get(&key).ok_or(format!("{what} {}: unknown layout", c.id))?;
                if utf8_path(old).is_none() {
                    return Err(format!("{what} {}: unknown layout", c.id));
                }
                (key, path.as_bytes().to_vec())
            }
            (false, true) => unreachable!("refused above"),
        };
        ops.push(crate::wal::Op::Put(key.into_bytes(), value));
    }
    Ok(crate::wal::append(dir, &ops)?.log)
}

/// Work folder of [`duplicate`] at the card root: the device lists every folder of
/// `User/Projects/` as a project and fails to open one that is not, so an unfinished copy must
/// never sit there.
pub const DUPLICATE_WORK_DIR: &str = ".tontools-duplicate";

/// Copies a project folder next to itself under `new_name`. A project is self-contained (its
/// samples are referenced by paths relative to the card root), so a plain copy is a valid project.
/// Files go to `<card>/.tontools-duplicate/<new_name>` first (next to the project when it is not on
/// a card), moved in place at the end, so an interrupted copy never shows up as a project. Folders
/// `<name>.tontools-part` left in `Projects/` by older versions are removed on the way.
pub fn duplicate(dir: &Path, new_name: &str) -> Result<PathBuf, String> {
    let target = target_for(dir, new_name)?;
    crate::backup::require_writable(dir)?;
    let name = new_name.trim();
    let parent = dir.parent().ok_or("project folder has no parent")?;
    if let Ok(rd) = std::fs::read_dir(parent) {
        for e in rd.filter_map(Result::ok) {
            if e.file_name().to_string_lossy().ends_with(".tontools-part") && e.path().is_dir() {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let work = card_root_of(dir).map(|root| root.join(DUPLICATE_WORK_DIR));
    let tmp = match &work {
        Some(w) => w.join(name),
        None => parent.join(format!("{name}.tontools-part")),
    };
    let _ = std::fs::remove_dir_all(&tmp);
    let result = (|| -> Result<(), String> {
        std::fs::create_dir_all(&tmp).map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
        for entry in std::fs::read_dir(dir).map_err(|e| format!("cannot list {}: {e}", dir.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let src = entry.path();
            let meta = entry.metadata().map_err(|e| e.to_string())?;
            if !meta.is_file() {
                continue;
            }
            let dst = tmp.join(entry.file_name());
            std::fs::copy(&src, &dst).map_err(|e| format!("cannot copy {}: {e}", src.display()))?;
            if let Ok(t) = meta.modified() {
                if let Ok(f) = std::fs::File::options().write(true).open(&dst) {
                    let _ = f.set_modified(t);
                }
            }
        }
        std::fs::rename(&tmp, &target).map_err(|e| format!("cannot finalize {}: {e}", target.display()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    if let Some(w) = &work {
        let _ = std::fs::remove_dir(w); // only when empty
    }
    result.map(|_| target)
}

/// A read-only view over the key tree, with typed accessors.
struct Tree<'a> {
    entries: &'a BTreeMap<Vec<u8>, Vec<u8>>,
}

impl<'a> Tree<'a> {
    fn get(&self, key: &str) -> Option<&'a [u8]> {
        self.entries.get(key.as_bytes()).map(Vec::as_slice)
    }
    fn string(&self, key: &str) -> Option<String> {
        self.get(key).map(|v| String::from_utf8_lossy(v).into_owned())
    }
    fn u8(&self, key: &str) -> Option<u8> {
        self.get(key).and_then(|v| v.first().copied())
    }
    fn u32(&self, key: &str) -> Option<u32> {
        self.get(key).and_then(|v| v.get(..4)).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn f32(&self, key: &str) -> Option<f32> {
        self.get(key).and_then(|v| v.get(..4)).map(|b| f32::from_le_bytes(b.try_into().unwrap()))
    }
    /// Optional field: `<key>/some` holds the value, `<key>/none` exists when absent.
    fn opt_u32(&self, key: &str) -> Option<u32> {
        self.u32(&format!("{key}/some"))
    }
    /// Sorted child ids of a list node: the distinct `<n>` in `<prefix>/<n>/...`.
    fn children(&self, prefix: &str) -> Vec<(u32, String)> {
        let start = format!("{prefix}/");
        let mut ids = BTreeSet::new();
        for key in self.entries.range(start.clone().into_bytes()..) {
            let k = key.0.as_slice();
            if !k.starts_with(start.as_bytes()) {
                break;
            }
            let rest = &k[start.len()..];
            let id_end = rest.iter().position(|&b| b == b'/').unwrap_or(rest.len());
            if let Ok(id) = std::str::from_utf8(&rest[..id_end]).unwrap_or("x").parse::<u32>() {
                ids.insert((id, String::from_utf8_lossy(&rest[..id_end]).into_owned()));
            }
        }
        ids.into_iter().collect()
    }
}

fn utf8_path(bytes: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(bytes).ok()?;
    (!s.is_empty() && !s.chars().any(char::is_control)).then(|| s.to_owned())
}

/// A path stored as one value (`ProjectV19`): either a tag byte, a varint length and the path
/// (`samples`), or the path alone (`wavetables`).
fn packed_path(v: &[u8]) -> Option<String> {
    if v.len() > 2 {
        let mut pos = 1;
        if let Ok(len) = sst::varint(v, &mut pos) {
            if pos + len as usize == v.len() {
                if let Some(p) = utf8_path(&v[pos..]) {
                    return Some(p);
                }
            }
        }
    }
    utf8_path(v)
}

/// Name and source file of a packed (`ProjectV19`) multi-sample: the value ends with the name,
/// a length byte then the text, preceded by `loaded_from` when the multi-sample was loaded from a
/// file (`/mnt/sdcard/...`). The key zones before them are not decoded.
fn packed_mapping_tail(v: &[u8]) -> (Option<String>, Option<String>) {
    let n = v.len();
    let Some(len_at) = (n.saturating_sub(128)..n).rev().find(|&i| v[i] as usize == n - i - 1 && n - i - 1 > 0) else {
        return (None, None);
    };
    let Some(name) = utf8_path(&v[len_at + 1..]) else { return (None, None) };
    const DEVICE: &[u8] = b"/mnt/sdcard/";
    let head = &v[..len_at];
    let source = head
        .windows(DEVICE.len())
        .rposition(|w| w == DEVICE)
        .and_then(|at| utf8_path(&head[at..]));
    (Some(name), source)
}

/// Reader for the `postcard` encoding of `ProjectV19` values (see the module notes).
struct Packed<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl Packed<'_> {
    fn u8(&mut self) -> Option<u8> {
        let b = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }
    fn varint(&mut self) -> Option<u32> {
        sst::varint(self.buf, &mut self.pos).ok().and_then(|v| u32::try_from(v).ok())
    }
    fn f32(&mut self) -> Option<f32> {
        let b = self.buf.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(f32::from_le_bytes(b.try_into().ok()?))
    }
    /// `Some(None)` when absent, `None` when the bytes do not fit.
    fn opt<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<Option<T>> {
        match self.u8()? {
            0 => Some(None),
            1 => read(self).map(Some),
            _ => None,
        }
    }
    fn string(&mut self) -> Option<String> {
        let len = self.varint()? as usize;
        let b = self.buf.get(self.pos..self.pos + len)?;
        self.pos += len;
        String::from_utf8(b.to_vec()).ok()
    }
    /// A list count, bounded by the bytes left so a wrong guess cannot allocate much.
    fn count(&mut self) -> Option<usize> {
        let n = self.varint()? as usize;
        (n <= self.buf.len() - self.pos).then_some(n)
    }
}

/// Variant names of the enums in a packed multi-sample, as the `ProjectV15` tags spell them. Only
/// variant 0 has been seen; another number is kept as `#n`.
fn packed_variant(n: u32) -> String {
    if n == 0 { "Forward".into() } else { format!("#{n}") }
}

/// A packed (`ProjectV19`) multi-sample decoded whole: key zones, `loaded_from`, name. `None`
/// when the value does not follow the layout in the module notes or leaves bytes over.
fn packed_mapping(v: &[u8]) -> Option<(Vec<ProjectKeyZone>, Option<String>, String)> {
    let mut r = Packed { buf: v, pos: 0 };
    r.u8()?;
    let mut zones = Vec::new();
    for _ in 0..r.count()? {
        let pitch = r.u8()?;
        let key_center = r.f32()?;
        let mut velocity_layers = Vec::new();
        for _ in 0..r.count()? {
            let nominal_velocity = r.u8()?;
            let mut sample_slots = Vec::new();
            for _ in 0..r.count()? {
                let keep_looping_on_release = r.opt(|r| r.u8().map(|b| b != 0))?;
                let loop_crossfade = r.opt(Packed::varint)?;
                let loop_end = r.opt(Packed::varint)?;
                let loop_mode = r.opt(|r| r.varint().map(packed_variant))?;
                let loop_start = r.opt(Packed::varint)?;
                let sample = r.varint()?;
                let trim_end = r.opt(Packed::varint)?;
                let trim_start = r.opt(Packed::varint)?;
                sample_slots.push(ProjectSampleSlot {
                    sample_id: (sample != 0).then_some(sample),
                    loop_mode,
                    loop_start,
                    loop_end,
                    loop_crossfade,
                    keep_looping_on_release,
                    trim_start,
                    trim_end,
                });
            }
            let strategy = Some(packed_variant(r.varint()?));
            velocity_layers.push(ProjectVelocityLayer { nominal_velocity, strategy, sample_slots });
        }
        zones.push(ProjectKeyZone { pitch, key_center, velocity_layers });
    }
    r.opt(Packed::varint)?;
    let loaded_from = r.opt(Packed::string)?;
    let name = r.string()?;
    (r.pos == v.len()).then_some((zones, loaded_from, name))
}

/// Sample pool size (manual 5.2.6: 1023 samples, 127 wavetables).
const SAMPLE_POOL: u32 = 1023;
const WAVETABLE_POOL: u32 = 127;

/// The pool slot of a table entry, as the device shows it: the id is the slot number (seen on the
/// device for samples, `038` = id 38, and wavetables, `W021` = id 21). Samples a multi-sample or
/// drum set brings are numbered from 8191 down, outside the pool: `None`.
fn pool_slot(id: u32, wavetable: bool) -> Option<String> {
    match wavetable {
        false => (1..=SAMPLE_POOL).contains(&id).then(|| format!("{id:03}")),
        true => (1..=WAVETABLE_POOL).contains(&id).then(|| format!("W{id:03}")),
    }
}

/// What a track's machine plays, by its number in the project's tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sound {
    /// An entry of `samples` (Single Player, Grainer, Stretcher).
    Sample { machine: &'static str, id: u32 },
    /// An entry of `sample_mappings` (Multi Player, or Subtracks when `drum`).
    Mapping { drum: bool, id: u32 },
    /// An entry of `wavetables`; `oscillator` for the two of the Wavefinder.
    Wavetable { machine: &'static str, oscillator: Option<u8>, id: u32 },
}

/// Machine parameters (see the module notes).
const P_MACHINE: u32 = 0;
const P_SINGLE_PLAYER_SAMPLE: u32 = 7;
const P_MULTI_PLAYER_MAPPING: u32 = 86;
const P_SUBTRACKS_MAPPING: u32 = 168;
const P_GRAINER_SAMPLE: u32 = 715;
const P_WAVEFINDER_WAVETABLE: [u32; 2] = [940, 941];
const P_WAVESWARMER_WAVETABLE: u32 = 1045;
const P_STRETCHER_SAMPLE: u32 = 1136;
/// Audio tracks: the ones whose machine plays samples.
const AUDIO_TRACKS: std::ops::RangeInclusive<u32> = 1..=8;

/// Pattern name of kit `k`: 16 patterns per bank, banks A to H.
fn pattern_name(kit: u32) -> String {
    let bank = (b'A' + (kit / 16).min(25) as u8) as char;
    format!("{bank}{:02}", kit % 16 + 1)
}

/// The sound of every audio track of every kit: `(kit, track, sound)`, in kit then track order.
/// Numbers that are not whole are skipped; whether they name an entry of their table is left to
/// the caller.
fn track_sounds(tree: &Tree) -> Vec<(u32, u8, Sound)> {
    let mut out = Vec::new();
    for (kit, k) in tree.children("/project/data/kits") {
        let presets = format!("/project/data/kits/{k}/data/presets");
        for (node, n) in tree.children(&presets) {
            let track = node / 100;
            if node % 100 != 4 || !AUDIO_TRACKS.contains(&track) {
                continue;
            }
            let params = format!("{presets}/{n}/data/parameters");
            // Parameter ids are written with 5 digits; a value is either under `/data/data`
            // (ProjectV15, next to a `Value` tag) or the key's own value (ProjectV19).
            let param = |p: u32| -> Option<u32> {
                let key = format!("{params}/{p:05}");
                let v = tree.f32(&format!("{key}/data/data")).or_else(|| tree.get(&key).filter(|b| b.len() == 4).and_then(|_| tree.f32(&key)))?;
                (v >= 0.0 && v.fract() == 0.0 && v < u32::MAX as f32).then_some(v as u32)
            };
            let track = track as u8;
            let mut push = |s: Sound| out.push((kit, track, s));
            let machine = param(P_MACHINE).unwrap_or(0);
            let name = tvpst::machine_name(&machine.to_string());
            let sample = |p: u32| param(p).map(|id| Sound::Sample { machine: name, id });
            let wavetable = |p: u32, oscillator: Option<u8>| param(p).map(|id| Sound::Wavetable { machine: name, oscillator, id });
            match machine {
                0 => sample(P_SINGLE_PLAYER_SAMPLE).map(&mut push).unwrap_or(()),
                1 => param(P_MULTI_PLAYER_MAPPING).map(|id| push(Sound::Mapping { drum: false, id })).unwrap_or(()),
                2 => param(P_SUBTRACKS_MAPPING).map(|id| push(Sound::Mapping { drum: true, id })).unwrap_or(()),
                4 => sample(P_GRAINER_SAMPLE).map(&mut push).unwrap_or(()),
                5 => {
                    for (i, p) in P_WAVEFINDER_WAVETABLE.into_iter().enumerate() {
                        wavetable(p, Some(i as u8 + 1)).map(&mut push).unwrap_or(());
                    }
                }
                6 => wavetable(P_WAVESWARMER_WAVETABLE, None).map(&mut push).unwrap_or(()),
                7 => sample(P_STRETCHER_SAMPLE).map(&mut push).unwrap_or(()),
                _ => {}
            }
        }
    }
    out
}

/// Records on each sample, wavetable and multi-sample the tracks that play it. A sample of a
/// multi-sample is played by every track playing the multi-sample; in a drum set, the subtrack is
/// the key zone holding it. Only the current machine's parameter is in `sounds` (a kit keeps the
/// parameters of a machine it no longer uses); a number naming no entry of its table is returned,
/// grouped by table and number, 0 (nothing loaded in a sample or wavetable slot) left out.
fn attach_track_uses(
    sounds: &[(u32, u8, Sound)],
    samples: &mut [ProjectSample],
    wavetables: &mut [ProjectSample],
    mappings: &mut [ProjectMapping],
) -> Vec<UnknownSound> {
    let mut unknown: BTreeMap<(&'static str, u32), Vec<SoundUse>> = BTreeMap::new();
    fn add(list: &mut Vec<SoundUse>, u: SoundUse) {
        if !list.contains(&u) {
            list.push(u);
        }
    }
    let use_of = |kit: u32, track: u8, machine: &str| SoundUse {
        pattern: pattern_name(kit),
        track,
        machine: machine.to_owned(),
        subtrack: None,
        oscillator: None,
    };
    for &(kit, track, sound) in sounds {
        match sound {
            Sound::Sample { machine, id } => match samples.iter_mut().find(|s| s.id == id) {
                Some(s) => add(&mut s.uses, use_of(kit, track, machine)),
                None if id != 0 => add(unknown.entry(("sample", id)).or_default(), use_of(kit, track, machine)),
                None => {}
            },
            Sound::Wavetable { machine, oscillator, id } => {
                let u = SoundUse { oscillator, ..use_of(kit, track, machine) };
                match wavetables.iter_mut().find(|w| w.id == id) {
                    Some(w) => add(&mut w.uses, u),
                    None if id != 0 => add(unknown.entry(("wavetable", id)).or_default(), u),
                    None => {}
                }
            }
            Sound::Mapping { drum, id } => {
                let machine = if drum { tvpst::SUBTRACKS } else { tvpst::MULTI_PLAYER };
                let Some(m) = mappings.iter_mut().find(|m| m.id == id) else {
                    add(unknown.entry(("multi-sample", id)).or_default(), use_of(kit, track, machine));
                    continue;
                };
                add(&mut m.uses, use_of(kit, track, machine));
                for (z, zone) in m.key_zones.iter().enumerate() {
                    for slot in zone.velocity_layers.iter().flat_map(|l| &l.sample_slots) {
                        let Some(s) = slot.sample_id.and_then(|sid| samples.iter_mut().find(|s| s.id == sid)) else { continue };
                        let subtrack = drum.then(|| (z + 1).min(255) as u8);
                        add(&mut s.uses, SoundUse { subtrack, ..use_of(kit, track, machine) });
                    }
                }
            }
        }
    }
    let mut unknown: Vec<UnknownSound> = unknown.into_iter().map(|((table, id), uses)| UnknownSound { table: table.into(), id, label: unknown_label(table, id), uses }).collect();
    for list in samples
        .iter_mut()
        .chain(wavetables.iter_mut())
        .map(|s| &mut s.uses)
        .chain(mappings.iter_mut().map(|m| &mut m.uses))
        .chain(unknown.iter_mut().map(|u| &mut u.uses))
    {
        list.sort_by(|a, b| (&a.pattern, a.track, a.subtrack, a.oscillator).cmp(&(&b.pattern, b.track, b.subtrack, b.oscillator)));
    }
    unknown
}

/// Card root when `dir` is `<root>/User/Projects/<Name>` and `<root>` looks like a card.
fn card_root_of(dir: &Path) -> Option<PathBuf> {
    let root = dir.parent()?.parent()?.parent()?;
    let user = dir.parent()?.parent()?;
    (user.file_name()? == "User" && dir.parent()?.file_name()? == "Projects" && crate::backup::looks_like_sd_card(root))
        .then(|| root.to_path_buf())
}

pub fn inspect(dir: &Path) -> Result<ProjectInfo, String> {
    inspect_with_progress(dir, &mut |_, _| {})
}

/// Start of the error [`inspect`] returns for a project whose database lost files.
pub const INCOMPLETE_PREFIX: &str = "The project database is incomplete";

/// [`inspect`], reporting `(bytes read, total bytes)` of the project database.
pub fn inspect_with_progress(dir: &Path, on_progress: &mut dyn FnMut(u64, u64)) -> Result<ProjectInfo, String> {
    if let Some(reason) = sst::incomplete(dir) {
        return Err(format!("{INCOMPLETE_PREFIX}: {reason}. The Tonverk was probably switched off while it was saving."));
    }
    let db = sst::open_with_progress(dir, on_progress)?;
    let tree = Tree { entries: &db.entries };
    let version_tag = tree.string("/project/tag").ok_or("not a Tonverk project (no /project/tag)")?;
    let mut warnings = Vec::new();
    if db.unreadable_log {
        warnings.push("The project's write-ahead log (its last changes, not written out by the device) could not be read: they are missing here.".to_string());
    }
    let format_supported = SUPPORTED_FORMATS.contains(&version_tag.as_str());
    if !format_supported {
        warnings.push(format!(
            "Project format {version_tag} is not supported by this tool: the samples it uses could not be listed or checked."
        ));
    }
    let firmware = firmware_of(&version_tag).map(str::to_owned);
    let card_root = card_root_of(dir);

    let mut uses: BTreeMap<u32, u32> = BTreeMap::new();
    let mut mappings = Vec::new();
    let mut mappings_decoded = true;
    for (mid, m) in tree.children("/project/data/sample_mappings") {
        let mp = format!("/project/data/sample_mappings/{m}/data");
        let mut key_zones = Vec::new();
        let mut slot_count = 0;
        let mut sample_ids = BTreeSet::new();
        for (_, z) in tree.children(&format!("{mp}/key_zones")) {
            let zp = format!("{mp}/key_zones/{z}/data");
            let mut velocity_layers = Vec::new();
            for (_, l) in tree.children(&format!("{zp}/velocity_layers")) {
                let lp = format!("{zp}/velocity_layers/{l}/data");
                let mut sample_slots = Vec::new();
                for (_, s) in tree.children(&format!("{lp}/sample_slots")) {
                    let sp = format!("{lp}/sample_slots/{s}/data");
                    let sample_id = tree.u32(&format!("{sp}/sample_slot"));
                    if let Some(id) = sample_id {
                        sample_ids.insert(id);
                        *uses.entry(id).or_default() += 1;
                    }
                    slot_count += 1;
                    sample_slots.push(ProjectSampleSlot {
                        sample_id,
                        loop_mode: tree.string(&format!("{sp}/loop_mode/some/data/tag")),
                        loop_start: tree.opt_u32(&format!("{sp}/loop_start")),
                        loop_end: tree.opt_u32(&format!("{sp}/loop_end")),
                        loop_crossfade: tree.opt_u32(&format!("{sp}/loop_crossfade")),
                        keep_looping_on_release: tree.u8(&format!("{sp}/keep_looping_on_release/some")).map(|b| b != 0),
                        trim_start: tree.opt_u32(&format!("{sp}/trim_start")),
                        trim_end: tree.opt_u32(&format!("{sp}/trim_end")),
                    });
                }
                velocity_layers.push(ProjectVelocityLayer {
                    nominal_velocity: tree.u8(&format!("{lp}/nominal_velocity")).unwrap_or(0),
                    strategy: tree.string(&format!("{lp}/strategy/data/tag")),
                    sample_slots,
                });
            }
            key_zones.push(ProjectKeyZone {
                pitch: tree.u8(&format!("{zp}/nominal_pitch")).unwrap_or(0),
                key_center: tree.f32(&format!("{zp}/pitch_keycenter")).unwrap_or(0.0),
                velocity_layers,
            });
        }
        let packed_blob = tree.get(&format!("/project/data/sample_mappings/{m}")).filter(|b| !b.is_empty());
        let (packed_name, packed_source) = match packed_blob {
            None => (None, None),
            Some(blob) => match packed_mapping(blob) {
                Some((zones, source, name)) => {
                    for slot in zones.iter().flat_map(|z| &z.velocity_layers).flat_map(|l| &l.sample_slots) {
                        if let Some(id) = slot.sample_id {
                            sample_ids.insert(id);
                            *uses.entry(id).or_default() += 1;
                        }
                        slot_count += 1;
                    }
                    key_zones = zones;
                    (Some(name), source)
                }
                None => {
                    mappings_decoded = false;
                    packed_mapping_tail(blob)
                }
            },
        };
        let loaded_from = tree
            .string(&format!("{mp}/loaded_from/some"))
            .or(packed_source)
            .filter(|p| !p.is_empty())
            .map(|p| p.strip_prefix("/mnt/sdcard/").map(str::to_owned).unwrap_or(p));
        mappings.push(ProjectMapping {
            id: mid,
            name: tree.string(&format!("{mp}/name")).or(packed_name).unwrap_or_default(),
            loaded_from,
            source_exists: None,
            key_zones,
            slot_count,
            sample_ids: sample_ids.into_iter().collect(),
            uses: Vec::new(),
        });
    }
    if !mappings_decoded {
        warnings.push(
            "Some multi-samples of this project are stored in a way Tontools cannot read: only their name and source file are shown, and the samples they use are not counted."
                .to_string(),
        );
    }

    let mut samples = Vec::new();
    for (id, s) in tree.children("/project/data/samples") {
        let path = tree
            .string(&format!("/project/data/samples/{s}/data/data"))
            .or_else(|| tree.get(&format!("/project/data/samples/{s}")).and_then(packed_path));
        let Some(path) = path else { continue };
        samples.push(ProjectSample { id, path, exists: None, slot_uses: uses.get(&id).copied().unwrap_or(0), pool_slot: pool_slot(id, false), uses: Vec::new() });
    }
    let mut wavetables = Vec::new();
    for (id, w) in tree.children("/project/data/wavetables") {
        let Some(path) = tree.get(&format!("/project/data/wavetables/{w}")).and_then(packed_path) else { continue };
        wavetables.push(ProjectSample { id, path, exists: None, slot_uses: 0, pool_slot: pool_slot(id, true), uses: Vec::new() });
    }
    let mut unknown_sounds = attach_track_uses(&track_sounds(&tree), &mut samples, &mut wavetables, &mut mappings);
    if version_tag != "ProjectV19" {
        unknown_sounds.clear();
    }
    let (created, last_saved, project_bytes) = folder_facts(dir);
    let count = |list: &str| tree.children(&format!("/project/data/{list}")).len() as u32;

    let mut info = ProjectInfo {
        created,
        last_saved,
        project_bytes,
        user_sample_bytes: 0,
        user_sample_count: 0,
        factory_sample_bytes: 0,
        factory_sample_count: 0,
        patterns: count("patterns"),
        sequences: count("sequences"),
        songs: count("songs"),
        dir: dir.to_path_buf(),
        name: dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        version_tag,
        card_root,
        samples,
        wavetables,
        mappings,
        missing_samples: 0,
        format_supported,
        firmware,
        mappings_decoded,
        unknown_sounds,
        warnings,
    };
    check_files(&mut info);
    Ok(info)
}

/// Fills in what depends on the rest of the card, not on the project: whether each sample,
/// wavetable and multi-sample source is on the card, and the samples' sizes. Run by [`inspect`],
/// and again on a project kept by [`ProjectCache`], whose files may have moved since.
pub fn check_files(info: &mut ProjectInfo) {
    let root = info.card_root.clone();
    check_files_with(info, &|path: &str| {
        let meta = root.as_ref().and_then(|root| std::fs::metadata(root.join(path)).ok()).filter(|m| m.is_file());
        meta.map(|m| m.len())
    });
}

/// [`check_files`] with `size_of`, the size of a card-relative file, `None` when it is not there:
/// the card itself, or its shared index (no read of the card at all).
pub fn check_files_with(info: &mut ProjectInfo, size_of: &dyn Fn(&str) -> Option<u64>) {
    let root = info.card_root.clone();
    let check = |path: &str| {
        let size = root.as_ref().and_then(|_| size_of(path));
        (root.as_ref().map(|_| size.is_some()), size.unwrap_or(0))
    };
    info.missing_samples = 0;
    (info.user_sample_bytes, info.user_sample_count, info.factory_sample_bytes, info.factory_sample_count) = (0, 0, 0, 0);
    for s in &mut info.samples {
        let (exists, size) = check(&s.path);
        s.exists = exists;
        if exists == Some(false) {
            info.missing_samples += 1;
        }
        if s.path.starts_with("User/") {
            info.user_sample_count += 1;
            info.user_sample_bytes += size;
        } else {
            info.factory_sample_count += 1;
            info.factory_sample_bytes += size;
        }
    }
    for w in &mut info.wavetables {
        w.exists = check(&w.path).0;
        if w.exists == Some(false) {
            info.missing_samples += 1;
        }
    }
    for m in &mut info.mappings {
        m.source_exists = match (&root, &m.loaded_from) {
            (Some(_), Some(rel)) => Some(size_of(rel).is_some()),
            _ => None,
        };
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;

    /// Minimal block-based SST writer for tests: uncompressed blocks, one data block per
    /// `block_size` entries, format_version 5 footer, delta-encoded index values.
    pub fn write_sst(path: &Path, entries: &[(&str, Option<&[u8]>, u64)], block_size: usize) {
        fn put_varint(out: &mut Vec<u8>, mut v: u64) {
            while v >= 0x80 {
                out.push((v & 0x7f) as u8 | 0x80);
                v >>= 7;
            }
            out.push(v as u8);
        }
        fn finish_block(mut body: Vec<u8>, restarts: &[u32]) -> Vec<u8> {
            for r in restarts {
                body.extend_from_slice(&r.to_le_bytes());
            }
            body.extend_from_slice(&(restarts.len() as u32).to_le_bytes());
            body
        }
        let mut sorted: Vec<_> = entries.to_vec();
        sorted.sort_by(|a, b| a.0.cmp(b.0).then(b.2.cmp(&a.2)));
        let mut file = Vec::new();
        let mut handles: Vec<(u64, u64, Vec<u8>)> = Vec::new(); // (offset, size, last key)
        for chunk in sorted.chunks(block_size.max(1)) {
            let mut body = Vec::new();
            let mut last_key = Vec::new();
            for (key, value, seq) in chunk {
                let mut ikey = key.as_bytes().to_vec();
                let kind: u64 = if value.is_some() { 1 } else { 0 };
                ikey.extend_from_slice(&((seq << 8) | kind).to_le_bytes());
                let v = value.unwrap_or(&[]);
                put_varint(&mut body, 0);
                put_varint(&mut body, ikey.len() as u64);
                put_varint(&mut body, v.len() as u64);
                body.extend_from_slice(&ikey);
                body.extend_from_slice(v);
                last_key = ikey;
            }
            let restarts: Vec<u32> = vec![0];
            let blk = finish_block(body, &restarts);
            let off = file.len() as u64;
            file.extend_from_slice(&blk);
            file.push(0); // no compression
            file.extend_from_slice(&[0; 4]); // checksum, ignored
            handles.push((off, blk.len() as u64, last_key));
        }
        // Index: every entry at a restart point, full (offset, size) handles.
        let mut body = Vec::new();
        let mut restarts = Vec::new();
        for (off, size, key) in &handles {
            restarts.push(body.len() as u32);
            put_varint(&mut body, 0);
            put_varint(&mut body, key.len() as u64);
            body.extend_from_slice(key);
            put_varint(&mut body, *off);
            put_varint(&mut body, *size);
        }
        let idx = finish_block(body, &restarts);
        let idx_off = file.len() as u64;
        file.extend_from_slice(&idx);
        file.extend_from_slice(&[0; 5]);
        let meta = finish_block(Vec::new(), &[0]);
        let meta_off = file.len() as u64;
        file.extend_from_slice(&meta);
        file.extend_from_slice(&[0; 5]);
        let mut footer = vec![4u8]; // checksum type
        let mut h = Vec::new();
        put_varint(&mut h, meta_off);
        put_varint(&mut h, meta.len() as u64);
        put_varint(&mut h, idx_off);
        put_varint(&mut h, idx.len() as u64);
        h.resize(40, 0);
        footer.extend_from_slice(&h);
        footer.extend_from_slice(&5u32.to_le_bytes());
        footer.extend_from_slice(&sst::MAGIC_BYTES);
        file.extend_from_slice(&footer);
        fs::write(path, file).unwrap();
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-project-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// A card with one project holding one 2-zone multi-sample and three samples, one missing.
    pub fn synthetic_card(name: &str) -> PathBuf {
        let root = tmp(name);
        fs::create_dir_all(root.join("Elektron")).unwrap();
        let user = root.join("User");
        let proj = user.join("Projects/DEMO");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("CURRENT"), "MANIFEST-000005\n").unwrap();
        fs::write(proj.join("MANIFEST-000005"), "").unwrap();
        fs::write(proj.join("000008.log"), "").unwrap();
        fs::create_dir_all(user.join("Multi-sampled Instruments/Demo")).unwrap();
        fs::write(user.join("Multi-sampled Instruments/Demo/Demo_C4_v127.wav"), "xxxx").unwrap();
        fs::write(user.join("Multi-sampled Instruments/Demo/Demo_D4_v127.wav"), "xx").unwrap();
        fs::write(user.join("Multi-sampled Instruments/Demo/Demo.elmulti"), "# ELEKTRON").unwrap();
        fs::create_dir_all(root.join("Elektron/Lib")).unwrap();
        fs::write(root.join("Elektron/Lib/kick.wav"), "xxxxxxxx").unwrap();
        fs::write(proj.join("IDENTITY"), "25b1a817").unwrap();

        let m = "/project/data/sample_mappings/0000000000/data";
        let z0 = format!("{m}/key_zones/0000000000/data");
        let z1 = format!("{m}/key_zones/0000000001/data");
        let s0 = format!("{z0}/velocity_layers/0000000000/data/sample_slots/0000000000/data");
        let s1 = format!("{z1}/velocity_layers/0000000000/data/sample_slots/0000000000/data");
        let kc: [u8; 4] = 60.0f32.to_le_bytes();
        let entries: Vec<(String, Option<Vec<u8>>, u64)> = vec![
            ("/project/tag".into(), Some(b"ProjectV15".to_vec()), 1),
            ("/project/data/samples/0000000010/data/data".into(), Some(b"User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav".to_vec()), 1),
            ("/project/data/samples/0000000011/data/data".into(), Some(b"User/Multi-sampled Instruments/Demo/Demo_D4_v127.wav".to_vec()), 1),
            ("/project/data/samples/0000000012/data/data".into(), Some(b"User/Single Samples/gone.wav".to_vec()), 1),
            ("/project/data/samples/0000000014/data/data".into(), Some(b"Elektron/Lib/kick.wav".to_vec()), 1),
            ("/project/data/patterns/00000/tag".into(), Some(b"PatternV1".to_vec()), 1),
            ("/project/data/patterns/00001/tag".into(), Some(b"PatternV1".to_vec()), 1),
            ("/project/data/sequences/00000/tag".into(), Some(b"SequenceV1".to_vec()), 1),
            // A sample deleted later (higher seq wins): must not show up.
            ("/project/data/samples/0000000013/data/data".into(), Some(b"User/Single Samples/old.wav".to_vec()), 1),
            ("/project/data/samples/0000000013/data/data".into(), None, 2),
            (format!("{m}/name"), Some(b"Demo".to_vec()), 1),
            (format!("{m}/loaded_from/some"), Some(b"/mnt/sdcard/User/Multi-sampled Instruments/Demo/Demo.elmulti".to_vec()), 1),
            (format!("{z0}/nominal_pitch"), Some(vec![60]), 1),
            (format!("{z0}/pitch_keycenter"), Some(kc.to_vec()), 1),
            (format!("{z0}/velocity_layers/0000000000/data/nominal_velocity"), Some(vec![254]), 1),
            (format!("{z0}/velocity_layers/0000000000/data/strategy/data/tag"), Some(b"Forward".to_vec()), 1),
            (format!("{s0}/sample_slot"), Some(10u32.to_le_bytes().to_vec()), 1),
            (format!("{s0}/loop_mode/some/data/tag"), Some(b"Forward".to_vec()), 1),
            (format!("{s0}/loop_start/some"), Some(1000u32.to_le_bytes().to_vec()), 1),
            (format!("{s0}/loop_end/some"), Some(2000u32.to_le_bytes().to_vec()), 1),
            (format!("{s0}/keep_looping_on_release/some"), Some(vec![1]), 1),
            (format!("{s0}/trim_start/none"), Some(vec![]), 1),
            (format!("{z1}/nominal_pitch"), Some(vec![62]), 1),
            (format!("{z1}/pitch_keycenter"), Some(62.0f32.to_le_bytes().to_vec()), 1),
            (format!("{z1}/velocity_layers/0000000000/data/nominal_velocity"), Some(vec![254]), 1),
            (format!("{s1}/sample_slot"), Some(10u32.to_le_bytes().to_vec()), 1),
            (format!("{s1}/loop_mode/none"), Some(vec![]), 1),
            // A01 track 1: Multi Player Demo, with a Single Player sample left from an earlier machine.
            kit_param(0, 104, 0, 1.0, false),
            kit_param(0, 104, 86, 0.0, false),
            kit_param(0, 104, 7, 12.0, false),
            // A01 track 3: Demo as a drum set: sample 10 on both its zones.
            kit_param(0, 304, 0, 2.0, false),
            kit_param(0, 304, 168, 0.0, false),
            // B02 track 2: no machine set = Single Player, gone.wav.
            kit_param(17, 204, 7, 12.0, false),
            // Ignored: track 9 is not an audio track, node 05 is not the machine, sample 99 does not exist.
            kit_param(0, 904, 7, 14.0, false),
            kit_param(0, 105, 7, 14.0, false),
            kit_param(1, 104, 7, 99.0, false),
            // A Default tag without value: the parameter keeps its default.
            ("/project/data/kits/00001/data/presets/00204/data/parameters/00007/data/tag".into(), Some(b"Default".to_vec()), 1),
        ];
        let refs: Vec<(&str, Option<&[u8]>, u64)> = entries.iter().map(|(k, v, s)| (k.as_str(), v.as_deref(), *s)).collect();
        write_sst(&proj.join("000009.sst"), &refs, 4);
        root
    }

    pub fn set_active_project(root: &Path, name: &str) {
        let d = root.join(".system/active_project");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("CURRENT"), "MANIFEST-000001\n").unwrap();
        fs::write(d.join("MANIFEST-000001"), "").unwrap();
        let entries: Vec<(&str, Option<&[u8]>, u64)> = vec![
            ("/project/tag", Some(b"ActiveDbV2"), 1),
            ("/project/data/info/data/saved_project_name/some", Some(name.as_bytes()), 1),
        ];
        write_sst(&d.join("000002.sst"), &entries, 4);
    }

    #[test]
    fn pool_slots_as_the_device_shows_them() {
        assert_eq!(pool_slot(38, false).as_deref(), Some("038"));
        assert_eq!(pool_slot(1023, false).as_deref(), Some("1023"));
        assert_eq!(pool_slot(21, true).as_deref(), Some("W021"));
        for (id, wt) in [(0, false), (1024, false), (8191, false), (0, true), (128, true)] {
            assert_eq!(pool_slot(id, wt), None, "{id}");
        }
    }

    #[test]
    fn reads_the_active_project_name_from_the_system_database() {
        let root = synthetic_card("active");
        assert_eq!(active_project_name(&root), None, "no .system database");
        set_active_project(&root, "DEMO");
        assert_eq!(active_project_name(&root).as_deref(), Some("DEMO"));
        assert!(is_active(&root.join("User/Projects/DEMO")));
        assert!(is_active(&root.join("User/Projects/demo")), "case-insensitive like exFAT");
    }

    #[test]
    fn renames_a_project_but_never_the_active_one() {
        let root = synthetic_card("rename");
        let src = root.join("User/Projects/DEMO");
        set_active_project(&root, "OTHER");
        assert!(rename(&src, "demo").is_err(), "same name, other case, refused");
        assert!(rename(&src, "").is_err());
        let moved = rename(&src, " NEW NAME ").unwrap();
        assert_eq!(moved, root.join("User/Projects/NEW NAME"));
        assert!(!src.exists());
        assert_eq!(inspect(&moved).unwrap().name, "NEW NAME");

        set_active_project(&root, "new name");
        let err = rename(&moved, "AGAIN").unwrap_err();
        assert!(err.contains("currently loaded"), "{err}");
        assert!(moved.exists());
        assert!(duplicate(&moved, "COPY").is_ok(), "duplicating the active project is fine");
    }

    #[test]
    fn lists_projects_of_a_card() {
        let root = synthetic_card("list");
        let user = root.join("User");
        fs::create_dir_all(user.join("Projects/NOT A DB")).unwrap();
        let list = list_projects(&root).unwrap();
        assert_eq!(list, vec![user.join("Projects/DEMO")]);
        assert_eq!(list_projects(&user).unwrap(), list, "the User folder resolves to the card root");
        assert!(list_projects(&root.join("Elektron")).is_err(), "not a card");
    }

    #[test]
    fn inspects_samples_and_mappings_of_a_synthetic_project() {
        let root = synthetic_card("inspect");
        let info = inspect(&root.join("User/Projects/DEMO")).unwrap();
        assert_eq!(info.name, "DEMO");
        assert_eq!(info.version_tag, "ProjectV15");
        assert_eq!(info.card_root, Some(root.clone()));
        assert!(info.warnings.is_empty());

        let paths: Vec<&str> = info.samples.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav",
                "User/Multi-sampled Instruments/Demo/Demo_D4_v127.wav",
                "User/Single Samples/gone.wav",
                "Elektron/Lib/kick.wav",
            ],
            "deleted entry dropped, ids ascending"
        );
        assert_eq!(info.samples.iter().map(|s| s.exists).collect::<Vec<_>>(), [Some(true), Some(true), Some(false), Some(true)]);
        assert_eq!(info.samples.iter().map(|s| s.slot_uses).collect::<Vec<_>>(), [2, 0, 0, 0]);
        assert_eq!(info.missing_samples, 1);
        assert_eq!((info.user_sample_count, info.user_sample_bytes), (3, 6), "missing file counts, weighs 0");
        assert_eq!((info.factory_sample_count, info.factory_sample_bytes), (1, 8));
        assert_eq!((info.patterns, info.sequences, info.songs), (2, 1, 0));
        assert!(info.created.is_some() && info.last_saved.is_some());
        assert!(info.last_saved >= info.created);
        assert!(info.project_bytes > 0);

        assert_eq!(info.mappings.len(), 1);
        let m = &info.mappings[0];
        assert_eq!(m.name, "Demo");
        assert_eq!(m.loaded_from.as_deref(), Some("User/Multi-sampled Instruments/Demo/Demo.elmulti"), "device prefix stripped");
        assert_eq!(m.source_exists, Some(true));
        assert_eq!(m.slot_count, 2);
        assert_eq!(m.sample_ids, [10]);
        assert_eq!(m.key_zones.len(), 2);
        assert_eq!((m.key_zones[0].pitch, m.key_zones[0].key_center), (60, 60.0));
        let slot = &m.key_zones[0].velocity_layers[0].sample_slots[0];
        assert_eq!(slot.loop_mode.as_deref(), Some("Forward"));
        assert_eq!((slot.loop_start, slot.loop_end, slot.loop_crossfade), (Some(1000), Some(2000), None));
        assert_eq!(slot.keep_looping_on_release, Some(true));
        assert_eq!(slot.trim_start, None);
        assert_eq!(m.key_zones[0].velocity_layers[0].strategy.as_deref(), Some("Forward"));
        assert_eq!(m.key_zones[1].velocity_layers[0].sample_slots[0].loop_mode, None);

        let labels = |path: &str| {
            let s = info.samples.iter().find(|s| s.path.ends_with(path)).unwrap();
            s.uses.iter().map(SoundUse::label).collect::<Vec<_>>()
        };
        assert_eq!(labels("Demo_C4_v127.wav"), ["A01 track 1 (Multi Player)", "A01 track 3 subtrack 1 (Subtracks)", "A01 track 3 subtrack 2 (Subtracks)"]);
        assert_eq!(labels("gone.wav"), ["B02 track 2 (Single Player)"], "the Single Player parameter of a Multi Player track is not read");
        assert!(labels("kick.wav").is_empty());
        assert!(info.unknown_sounds.is_empty(), "not reported for ProjectV15 (sample 99 of kit 1)");
        assert_eq!(m.uses.iter().map(SoundUse::label).collect::<Vec<_>>(), ["A01 track 1 (Multi Player)", "A01 track 3 (Subtracks)"]);
    }

    /// A `ProjectV19` value: tag byte, varint length, text (lengths < 128 here).
    fn packed(text: &str) -> Vec<u8> {
        let mut v = vec![0x02, text.len() as u8];
        v.extend_from_slice(text.as_bytes());
        v
    }

    /// A `ProjectV19` packed multi-sample in the layout of the module notes: one zone per
    /// `(pitch, sample id)`, one layer, one slot; the first slot loops (`Forward`, start 238942,
    /// crossfade 2150, the varints of a real project).
    fn encode_mapping(zones: &[(u8, u32)], source: Option<&str>, name: &str) -> Vec<u8> {
        fn varint(out: &mut Vec<u8>, mut v: u32) {
            while v >= 0x80 {
                out.push((v & 0x7f) as u8 | 0x80);
                v >>= 7;
            }
            out.push(v as u8);
        }
        let mut v = vec![0x02, zones.len() as u8];
        for (i, &(pitch, sample)) in zones.iter().enumerate() {
            v.push(pitch);
            v.extend_from_slice(&(pitch as f32).to_le_bytes());
            v.extend_from_slice(&[0x01, 0x7e, 0x01]); // one layer, velocity 126, one slot
            if i == 0 {
                // keep looping: none, crossfade 2150, end: none, mode Forward, start 238942
                v.extend_from_slice(&[0x00, 0x01, 0xe6, 0x10, 0x00, 0x01, 0x00, 0x01, 0xde, 0xca, 0x0e]);
            } else {
                v.extend_from_slice(&[0x00; 5]);
            }
            varint(&mut v, sample);
            v.extend_from_slice(&[0x00, 0x00, 0x00]); // trims: none, strategy Forward
        }
        v.push(0x00); // the unknown option
        match source {
            Some(src) => {
                v.extend_from_slice(&[0x01, src.len() as u8]);
                v.extend_from_slice(src.as_bytes());
            }
            None => v.push(0x00),
        }
        v.push(name.len() as u8);
        v.extend_from_slice(name.as_bytes());
        v
    }

    /// A kit parameter: `ProjectV15` (`/data/data` under a `Value` tag) or `ProjectV19` (the key's value).
    fn kit_param(kit: u32, node: u32, param: u32, value: f32, packed: bool) -> (String, Option<Vec<u8>>, u64) {
        let key = format!("/project/data/kits/{kit:05}/data/presets/{node:05}/data/parameters/{param:05}");
        let key = if packed { key } else { format!("{key}/data/data") };
        (key, Some(value.to_le_bytes().to_vec()), 1)
    }

    /// A firmware 1.5.0 project (`ProjectV19`) on the synthetic card, in place of DEMO's database.
    fn firmware_1_5_card(name: &str, tag: &str) -> PathBuf {
        let root = synthetic_card(name);
        let proj = root.join("User/Projects/DEMO");
        fs::remove_file(proj.join("000009.sst")).unwrap();
        fs::create_dir_all(root.join("User/Wavetables/Set")).unwrap();
        fs::write(root.join("User/Wavetables/Set/born.wav"), "xxx").unwrap();
        let entries: Vec<(String, Option<Vec<u8>>, u64)> = vec![
            ("/project/tag".into(), Some(tag.as_bytes().to_vec()), 1),
            ("/project/data/sample_mappings".into(), Some(vec![]), 1),
            (
                "/project/data/sample_mappings/0000000000".into(),
                Some(encode_mapping(&[(60, 1), (62, 1)], Some("/mnt/sdcard/User/Multi-sampled Instruments/Demo/Demo.elmulti"), "Demo")),
                1,
            ),
            // A drum set with an empty first pad (sample 0), the missing sample on pad 2.
            ("/project/data/sample_mappings/0000000001".into(), Some(encode_mapping(&[(60, 0), (62, 2), (64, 3)], None, "New")), 1),
            ("/project/data/samples".into(), Some(vec![]), 1),
            ("/project/data/samples/0000000001".into(), Some(packed("User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav")), 1),
            ("/project/data/samples/0000000002".into(), Some(packed("User/Single Samples/gone.wav")), 1),
            ("/project/data/samples/0000000003".into(), Some(packed("Elektron/Lib/kick.wav")), 1),
            ("/project/data/wavetables".into(), Some(vec![]), 1),
            ("/project/data/wavetables/0000000001".into(), Some(b"User/Wavetables/Set/born.wav".to_vec()), 1),
            ("/project/data/wavetables/0000000002".into(), Some(b"User/Wavetables/Set/gone.wav".to_vec()), 1),
            // A01: track 1 Multi Player Demo, track 2 Subtracks New. A03 track 6: Wavefinder, both oscillators.
            kit_param(0, 104, 0, 1.0, true),
            kit_param(0, 104, 86, 0.0, true),
            kit_param(0, 204, 0, 2.0, true),
            kit_param(0, 204, 168, 1.0, true),
            kit_param(2, 604, 0, 5.0, true),
            kit_param(2, 604, 940, 2.0, true),
            kit_param(2, 604, 941, 1.0, true),
            // A04: track 1 Grainer, track 2 Stretcher, both on kick.wav (with a stale Single Player
            // sample on track 1), track 3 Waveswarmer on born.wav, track 4 MIDI (nothing).
            kit_param(3, 104, 0, 4.0, true),
            kit_param(3, 104, 715, 3.0, true),
            kit_param(3, 104, 7, 2.0, true),
            kit_param(3, 204, 0, 7.0, true),
            kit_param(3, 204, 1136, 3.0, true),
            kit_param(3, 304, 0, 6.0, true),
            kit_param(3, 304, 1045, 1.0, true),
            kit_param(3, 404, 0, 3.0, true),
            kit_param(3, 404, 7, 2.0, true),
            // A05: sounds the tables do not hold. Track 1 Single Player sample 57, also on B01 track 3;
            // track 2 Multi Player mapping 4; track 3 Waveswarmer with nothing loaded (0); track 4
            // Single Player with a stale Multi Player mapping 9 (another machine: not read).
            kit_param(4, 104, 7, 57.0, true),
            kit_param(16, 304, 7, 57.0, true),
            kit_param(4, 204, 0, 1.0, true),
            kit_param(4, 204, 86, 4.0, true),
            kit_param(4, 304, 0, 6.0, true),
            kit_param(4, 304, 1045, 0.0, true),
            kit_param(4, 404, 86, 9.0, true),
        ];
        let refs: Vec<(&str, Option<&[u8]>, u64)> = entries.iter().map(|(k, v, s)| (k.as_str(), v.as_deref(), *s)).collect();
        write_sst(&proj.join("000020.sst"), &refs, 4);
        root
    }

    #[test]
    fn relinks_a_sample_through_a_new_write_ahead_log() {
        let root = synthetic_card("relink");
        let proj = root.join("User/Projects/DEMO");
        fs::create_dir_all(root.join("User/Moved")).unwrap();
        fs::write(root.join("User/Moved/gone.wav"), "x").unwrap();
        let before = sst::open(&proj).unwrap();
        let sst_bytes = fs::read(proj.join("000009.sst")).unwrap();

        let change = |id, path: &str| Relink { wavetable: false, id, path: path.into() };
        let log = relink(&proj, &[change(12, "User/Moved/gone.wav")]).unwrap();
        assert_eq!(log, proj.join("000010.log"), "next file number after 000009.sst");
        assert_eq!(fs::read(proj.join("000009.sst")).unwrap(), sst_bytes, "the tables are untouched");
        let after = sst::open(&proj).unwrap();
        assert_eq!((after.log_batches, after.last_sequence), (1, before.last_sequence + 1));
        assert_eq!(after.entries.len(), before.entries.len(), "one value replaced, nothing else");
        let info = inspect(&proj).unwrap();
        let s12 = info.samples.iter().find(|s| s.id == 12).unwrap();
        assert_eq!((s12.path.as_str(), s12.exists), ("User/Moved/gone.wav", Some(true)));
        assert_eq!(info.missing_samples, 0);

        // A second repair takes the next number and sequence, and both are read.
        let log2 = relink(&proj, &[change(11, "User/Moved/gone.wav")]).unwrap();
        assert_eq!(log2, proj.join("000011.log"));
        let again = sst::open(&proj).unwrap();
        assert_eq!((again.log_batches, again.last_sequence), (2, before.last_sequence + 2));
        assert_eq!(inspect(&proj).unwrap().samples.iter().filter(|s| s.path == "User/Moved/gone.wav").count(), 2);

        // Refused, with nothing written.
        let logs = || fs::read_dir(&proj).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "log")).count();
        let n = logs();
        for (c, why) in [
            (change(12, "User/Nowhere.wav"), "no such file"),
            (change(12, "User/../User/Moved/gone.wav"), "not a path on the card"),
            (change(12, "/mnt/sdcard/User/Moved/gone.wav"), "not a path on the card"),
            (change(77, "User/Moved/gone.wav"), "holds no sample 77"),
            (Relink { wavetable: true, id: 1, path: "User/Moved/gone.wav".into() }, "has no wavetables"),
        ] {
            let err = relink(&proj, &[c]).unwrap_err();
            assert!(err.contains(why), "{err}");
        }
        set_active_project(&root, "demo");
        assert!(relink(&proj, &[change(12, "User/Moved/gone.wav")]).unwrap_err().contains("currently loaded"));
        fs::remove_dir_all(root.join(".system")).unwrap();
        fs::write(proj.join("CURRENT"), "MANIFEST-000058\n").unwrap();
        assert!(relink(&proj, &[change(12, "User/Moved/gone.wav")]).unwrap_err().contains("incomplete"));
        assert_eq!(logs(), n);
        assert!(!fs::read_dir(&proj).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tontools-part")));
    }

    #[test]
    fn relinks_samples_and_wavetables_of_a_firmware_1_5_project() {
        let root = firmware_1_5_card("relink-v19", "ProjectV19");
        let proj = root.join("User/Projects/DEMO");
        fs::create_dir_all(root.join("User/Found")).unwrap();
        fs::write(root.join("User/Found/gone.wav"), "x").unwrap();
        relink(
            &proj,
            &[Relink { wavetable: false, id: 2, path: "User/Found/gone.wav".into() }, Relink { wavetable: true, id: 2, path: "User/Found/gone.wav".into() }],
        )
        .unwrap();
        let db = sst::open(&proj).unwrap();
        let mut packed = vec![0x02, 19];
        packed.extend_from_slice(b"User/Found/gone.wav");
        assert_eq!(db.entries[b"/project/data/samples/0000000002".as_slice()], packed);
        assert_eq!(db.entries[b"/project/data/wavetables/0000000002".as_slice()], b"User/Found/gone.wav");
        let info = inspect(&proj).unwrap();
        assert_eq!(info.missing_samples, 0);
        assert!(info.mappings_decoded && info.warnings.is_empty(), "{:?}", info.warnings);
    }

    #[test]
    fn inspects_a_firmware_1_5_project() {
        let root = firmware_1_5_card("v19", "ProjectV19");
        let info = inspect(&root.join("User/Projects/DEMO")).unwrap();
        assert!(info.format_supported);
        assert!(info.mappings_decoded);
        assert_eq!(info.firmware.as_deref(), Some("1.5.0 or later"));
        let paths: Vec<(&str, Option<bool>)> = info.samples.iter().map(|s| (s.path.as_str(), s.exists)).collect();
        assert_eq!(
            paths,
            [
                ("User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav", Some(true)),
                ("User/Single Samples/gone.wav", Some(false)),
                ("Elektron/Lib/kick.wav", Some(true)),
            ]
        );
        let tables: Vec<(&str, Option<bool>)> = info.wavetables.iter().map(|w| (w.path.as_str(), w.exists)).collect();
        assert_eq!(tables, [("User/Wavetables/Set/born.wav", Some(true)), ("User/Wavetables/Set/gone.wav", Some(false))]);
        assert_eq!(info.missing_samples, 2, "one sample and one wavetable");
        let maps: Vec<(&str, Option<&str>, Option<bool>)> =
            info.mappings.iter().map(|m| (m.name.as_str(), m.loaded_from.as_deref(), m.source_exists)).collect();
        assert_eq!(
            maps,
            [
                ("Demo", Some("User/Multi-sampled Instruments/Demo/Demo.elmulti"), Some(true)),
                ("New", None, None),
            ]
        );
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);

        let demo = &info.mappings[0];
        assert_eq!((demo.key_zones.len(), demo.slot_count, demo.sample_ids.as_slice()), (2, 2, [1].as_slice()));
        assert_eq!((demo.key_zones[1].pitch, demo.key_zones[1].key_center), (62, 62.0));
        let layer = &demo.key_zones[0].velocity_layers[0];
        assert_eq!((layer.nominal_velocity, layer.strategy.as_deref()), (126, Some("Forward")));
        let slot = &layer.sample_slots[0];
        assert_eq!((slot.loop_mode.as_deref(), slot.loop_start, slot.loop_crossfade, slot.loop_end), (Some("Forward"), Some(238942), Some(2150), None));
        assert_eq!(demo.key_zones[1].velocity_layers[0].sample_slots[0].loop_mode, None);
        assert_eq!(info.mappings[1].sample_ids, [2, 3], "the empty pad holds no sample");
        assert_eq!(info.samples.iter().map(|s| s.slot_uses).collect::<Vec<_>>(), [2, 1, 1]);
        assert_eq!(info.samples[0].pool_slot.as_deref(), Some("001"));
        assert_eq!(info.wavetables[1].pool_slot.as_deref(), Some("W002"));

        let labels = |s: &ProjectSample| s.uses.iter().map(SoundUse::label).collect::<Vec<_>>();
        assert_eq!(labels(&info.samples[0]), ["A01 track 1 (Multi Player)"], "two zones of the same track, listed once");
        assert_eq!(labels(&info.samples[1]), ["A01 track 2 subtrack 2 (Subtracks)"], "stale Single Player samples are not read");
        assert_eq!(labels(&info.samples[2]), ["A01 track 2 subtrack 3 (Subtracks)", "A04 track 1 (Grainer)", "A04 track 2 (Stretcher)"]);
        assert_eq!(labels(&info.wavetables[1]), ["A03 track 6 oscillator 1 (Wavefinder)"]);
        assert_eq!(labels(&info.wavetables[0]), ["A03 track 6 oscillator 2 (Wavefinder)", "A04 track 3 (Waveswarmer)"]);
        assert_eq!(info.mappings[1].uses.iter().map(SoundUse::label).collect::<Vec<_>>(), ["A01 track 2 (Subtracks)"]);
        let unknown: Vec<(String, Vec<String>)> =
            info.unknown_sounds.iter().map(|u| (u.label.clone(), u.uses.iter().map(SoundUse::label).collect())).collect();
        assert_eq!(
            unknown,
            [
                ("multi-sample #4".to_string(), vec!["A05 track 2 (Multi Player)".to_string()]),
                ("sample 057".to_string(), vec!["A05 track 1 (Single Player)".to_string(), "B01 track 3 (Single Player)".to_string()]),
            ]
        );
    }

    #[test]
    fn decodes_a_real_packed_multi_sample_and_falls_back_on_a_broken_one() {
        // First zone of "Robochoir" as firmware 1.5.0 wrote it, with its tail.
        let mut v = vec![
            0x02, 0x01, 0x18, 0x00, 0x00, 0xc0, 0x41, 0x01, 0x7e, 0x01, 0x00, 0x01, 0xe6, 0x10, 0x01, 0x9e, 0x90, 0x21, 0x01,
            0x00, 0x01, 0xde, 0xca, 0x0e, 0xd4, 0x3f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09,
        ];
        v.extend_from_slice(b"Robochoir");
        let (zones, source, name) = packed_mapping(&v).unwrap();
        assert_eq!((name.as_str(), source), ("Robochoir", None));
        assert_eq!((zones[0].pitch, zones[0].key_center), (24, 24.0));
        let slot = &zones[0].velocity_layers[0].sample_slots[0];
        assert_eq!(slot.sample_id, Some(8148));
        assert_eq!((slot.loop_start, slot.loop_end, slot.loop_crossfade), (Some(238942), Some(542750), Some(2150)));

        let mut broken = v.clone();
        broken.insert(30, 0x00);
        assert!(packed_mapping(&broken).is_none(), "a byte over");
        assert_eq!(packed_mapping_tail(&broken).0.as_deref(), Some("Robochoir"), "the name is still read from the tail");
    }

    #[test]
    fn names_patterns_like_the_device() {
        assert_eq!(pattern_name(0), "A01");
        assert_eq!(pattern_name(15), "A16");
        assert_eq!(pattern_name(16), "B01");
        assert_eq!(pattern_name(127), "H16");
    }

    #[test]
    fn reports_an_unknown_project_format() {
        let root = firmware_1_5_card("v99", "ProjectV99");
        let info = inspect(&root.join("User/Projects/DEMO")).unwrap();
        assert!(!info.format_supported);
        assert_eq!(info.firmware, None);
        assert!(info.warnings.iter().any(|w| w.contains("ProjectV99") && w.contains("not supported")));
    }

    #[test]
    fn reads_the_firmware_from_the_format_tag() {
        assert_eq!(firmware_of("ProjectV15"), Some("before 1.5.0"));
        assert_eq!(firmware_of("ProjectV19"), Some("1.5.0 or later"));
        assert_eq!(firmware_of("ProjectV20"), None);
    }

    #[test]
    fn reads_unflushed_changes_from_the_log_and_only_live_tables() {
        use crate::wal::tests_support::{encode_batch, encode_edit, encode_records};
        use crate::wal::Op;
        let root = synthetic_card("wal");
        let proj = root.join("User/Projects/DEMO");
        // 000009.sst is live; 000003.sst is obsolete (compacted away, not deleted yet).
        fs::write(proj.join("MANIFEST-000005"), encode_records(&[encode_edit(10, 11, 4, &[3, 9], &[]), encode_edit(10, 11, 4, &[], &[3])])).unwrap();
        write_sst(&proj.join("000003.sst"), &[("/project/data/samples/0000000099/data/data", Some(b"User/old.wav"), 1)], 4);
        // The device's last changes, not flushed: sample 12 points elsewhere, sample 14 is gone.
        fs::write(root.join("User/Recovered.wav"), "x").unwrap();
        let batch = encode_batch(
            5,
            &[Op::Put(b"/project/data/samples/0000000012/data/data".to_vec(), b"User/Recovered.wav".to_vec()), Op::Delete(b"/project/data/samples/0000000014/data/data".to_vec())],
        );
        fs::write(proj.join("000010.log"), encode_records(&[batch])).unwrap();

        let db = sst::open(&proj).unwrap();
        assert_eq!((db.sst_files, db.log_batches, db.last_sequence, db.unreadable_log), (1, 1, 6, false));
        let info = inspect(&proj).unwrap();
        let paths: Vec<(u32, &str)> = info.samples.iter().map(|s| (s.id, s.path.as_str())).collect();
        assert_eq!(
            paths,
            [
                (10, "User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav"),
                (11, "User/Multi-sampled Instruments/Demo/Demo_D4_v127.wav"),
                (12, "User/Recovered.wav"),
            ]
        );
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);

        // A MANIFEST naming a file that is not there is not trusted: every table is read, and the
        // project is reported as incomplete.
        fs::write(proj.join("MANIFEST-000005"), encode_records(&[encode_edit(10, 11, 4, &[9, 77], &[])])).unwrap();
        assert!(sst::open(&proj).unwrap().entries.contains_key(b"/project/data/samples/0000000099/data/data".as_slice()));
        assert_eq!(sst::incomplete(&proj).as_deref(), Some("000077.sst is missing"));
        let err = inspect(&proj).unwrap_err();
        assert!(err.starts_with(INCOMPLETE_PREFIX), "{err}");

        // The device switched off while saving: the MANIFEST that CURRENT names never reached the card.
        fs::write(proj.join("CURRENT"), "MANIFEST-000058\n").unwrap();
        assert_eq!(sst::incomplete(&proj).as_deref(), Some("MANIFEST-000058 is missing"));
    }

    #[test]
    fn warns_on_unflushed_log_and_unknown_version() {
        let root = synthetic_card("warn");
        let proj = root.join("User/Projects/DEMO");
        fs::write(proj.join("000008.log"), "pending").unwrap();
        let info = inspect(&proj).unwrap();
        assert_eq!(info.warnings.len(), 1);
        assert!(info.warnings[0].contains("write-ahead log"));
    }

    #[test]
    fn ignores_macos_apple_double_files() {
        let root = synthetic_card("appledouble");
        let proj = root.join("User/Projects/DEMO");
        fs::write(proj.join("._000009.sst"), [0u8; 4096]).unwrap();
        fs::write(proj.join("._000008.log"), [0u8; 4096]).unwrap();
        let info = inspect(&proj).unwrap();
        assert!(!info.samples.is_empty());
        assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    }

    #[test]
    fn duplicates_a_project_next_to_itself() {
        let root = synthetic_card("dup");
        let src = root.join("User/Projects/DEMO");
        fs::write(src.join("LOCK"), "").unwrap();
        // Left by an interrupted copy of an older version: shows up on the device as a broken project.
        fs::create_dir_all(root.join("User/Projects/OLD.tontools-part")).unwrap();
        let copy = duplicate(&src, " DEMO COPY ").unwrap();
        assert!(!root.join("User/Projects/OLD.tontools-part").exists(), "leftover work folder removed");
        assert_eq!(copy, root.join("User/Projects/DEMO COPY"), "name trimmed");
        let names = |d: &Path| {
            let mut v: Vec<String> = fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        };
        assert_eq!(names(&copy), names(&src));
        assert!(!root.join(DUPLICATE_WORK_DIR).exists(), "work folder removed");
        let info = inspect(&copy).unwrap();
        assert_eq!(info.name, "DEMO COPY");
        assert_eq!(info.samples.len(), 4, "the copy reads like the original");
        assert_eq!(list_projects(&root.join("User")).unwrap().len(), 2);

        assert!(duplicate(&src, "DEMO COPY").is_err(), "existing name refused");
        assert!(duplicate(&src, "demo").is_err(), "same name as the source, other case, refused");
        assert!(duplicate(&src, "").is_err());
        assert!(duplicate(&src, "a/b").is_err());
        assert!(duplicate(&root.join("User"), "X").is_err(), "not a project");
    }

    #[test]
    fn refuses_a_folder_that_is_not_a_project() {
        let d = tmp("notproject");
        assert!(inspect(&d).is_err());
        fs::write(d.join("CURRENT"), "x").unwrap();
        assert!(inspect(&d).is_err(), "RocksDB folder without /project/tag");
    }
}


