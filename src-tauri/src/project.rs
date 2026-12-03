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
//! Kits, presets, tracks and sequencer data are present too but not decoded (numeric ids only).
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
//! Only the sample and wavetable tables and the multi-samples' name and source are read from it:
//! key zones, layers and slots of a `ProjectV19` multi-sample are not decoded
//! ([`ProjectInfo::mappings_decoded`] is false).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::sst;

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
    /// Key zones, layers and slots of the multi-samples were read (false for `ProjectV19`, whose
    /// packed multi-samples only give their name and source; sample `slot_uses` are then 0).
    pub mappings_decoded: bool,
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

/// Copies a project folder next to itself under `new_name`. A project is self-contained (its
/// samples are referenced by paths relative to the card root), so a plain copy is a valid project.
/// Files go to `<new_name>.tontools-part` first, renamed at the end, so an interrupted copy never
/// leaves a half project under the final name. Source modification times are kept.
pub fn duplicate(dir: &Path, new_name: &str) -> Result<PathBuf, String> {
    let target = target_for(dir, new_name)?;
    crate::backup::require_writable(dir)?;
    let name = new_name.trim();
    let parent = dir.parent().ok_or("project folder has no parent")?;
    let tmp = parent.join(format!("{name}.tontools-part"));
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

/// [`inspect`], reporting `(bytes read, total bytes)` of the project database.
pub fn inspect_with_progress(dir: &Path, on_progress: &mut dyn FnMut(u64, u64)) -> Result<ProjectInfo, String> {
    let db = sst::open_with_progress(dir, on_progress)?;
    let tree = Tree { entries: &db.entries };
    let version_tag = tree.string("/project/tag").ok_or("not a Tonverk project (no /project/tag)")?;
    let mut warnings = Vec::new();
    if db.unflushed_log {
        warnings.push("The project has unsaved changes in its write-ahead log; they are not read.".to_string());
    }
    let format_supported = SUPPORTED_FORMATS.contains(&version_tag.as_str());
    if !format_supported {
        warnings.push(format!(
            "Project format {version_tag} is not supported by this tool: the samples it uses could not be listed or checked."
        ));
    }
    let packed = version_tag == "ProjectV19";
    if packed {
        warnings.push(
            "This project was saved by firmware 1.5.0 or later: its samples and wavetables are checked, but the details of its multi-samples (key zones, layers, loops) are not read yet."
                .to_string(),
        );
    }
    let firmware = firmware_of(&version_tag).map(str::to_owned);
    let card_root = card_root_of(dir);

    let mut uses: BTreeMap<u32, u32> = BTreeMap::new();
    let mut mappings = Vec::new();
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
        let (packed_name, packed_source) = packed_blob.map(packed_mapping_tail).unwrap_or_default();
        let loaded_from = tree
            .string(&format!("{mp}/loaded_from/some"))
            .or(packed_source)
            .filter(|p| !p.is_empty())
            .map(|p| p.strip_prefix("/mnt/sdcard/").map(str::to_owned).unwrap_or(p));
        let source_exists = match (&card_root, &loaded_from) {
            (Some(root), Some(rel)) => Some(root.join(rel).is_file()),
            _ => None,
        };
        mappings.push(ProjectMapping {
            id: mid,
            name: tree.string(&format!("{mp}/name")).or(packed_name).unwrap_or_default(),
            loaded_from,
            source_exists,
            key_zones,
            slot_count,
            sample_ids: sample_ids.into_iter().collect(),
        });
    }

    let mut samples = Vec::new();
    let mut missing_samples = 0;
    let (mut user_sample_bytes, mut user_sample_count, mut factory_sample_bytes, mut factory_sample_count) = (0, 0, 0, 0);
    let check = |path: &str| {
        let meta = card_root.as_ref().and_then(|root| std::fs::metadata(root.join(path)).ok()).filter(|m| m.is_file());
        (card_root.as_ref().map(|_| meta.is_some()), meta.map(|m| m.len()).unwrap_or(0))
    };
    for (id, s) in tree.children("/project/data/samples") {
        let path = tree
            .string(&format!("/project/data/samples/{s}/data/data"))
            .or_else(|| tree.get(&format!("/project/data/samples/{s}")).and_then(packed_path));
        let Some(path) = path else { continue };
        let (exists, size) = check(&path);
        if exists == Some(false) {
            missing_samples += 1;
        }
        if path.starts_with("User/") {
            user_sample_count += 1;
            user_sample_bytes += size;
        } else {
            factory_sample_count += 1;
            factory_sample_bytes += size;
        }
        samples.push(ProjectSample { id, path, exists, slot_uses: uses.get(&id).copied().unwrap_or(0) });
    }
    let mut wavetables = Vec::new();
    for (id, w) in tree.children("/project/data/wavetables") {
        let Some(path) = tree.get(&format!("/project/data/wavetables/{w}")).and_then(packed_path) else { continue };
        let (exists, _) = check(&path);
        if exists == Some(false) {
            missing_samples += 1;
        }
        wavetables.push(ProjectSample { id, path, exists, slot_uses: 0 });
    }
    let (created, last_saved, project_bytes) = folder_facts(dir);
    let count = |list: &str| tree.children(&format!("/project/data/{list}")).len() as u32;

    Ok(ProjectInfo {
        created,
        last_saved,
        project_bytes,
        user_sample_bytes,
        user_sample_count,
        factory_sample_bytes,
        factory_sample_count,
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
        missing_samples,
        format_supported,
        firmware,
        mappings_decoded: !packed,
        warnings,
    })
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
    fn synthetic_card(name: &str) -> PathBuf {
        let root = tmp(name);
        fs::create_dir_all(root.join("Elektron")).unwrap();
        let user = root.join("User");
        let proj = user.join("Projects/DEMO");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("CURRENT"), "MANIFEST-000005\n").unwrap();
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
        ];
        let refs: Vec<(&str, Option<&[u8]>, u64)> = entries.iter().map(|(k, v, s)| (k.as_str(), v.as_deref(), *s)).collect();
        write_sst(&proj.join("000009.sst"), &refs, 4);
        root
    }

    fn set_active_project(root: &Path, name: &str) {
        let d = root.join(".system/active_project");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("CURRENT"), "MANIFEST-000001\n").unwrap();
        let entries: Vec<(&str, Option<&[u8]>, u64)> = vec![
            ("/project/tag", Some(b"ActiveDbV2"), 1),
            ("/project/data/info/data/saved_project_name/some", Some(name.as_bytes()), 1),
        ];
        write_sst(&d.join("000002.sst"), &entries, 4);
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
    }

    /// A `ProjectV19` value: tag byte, varint length, text (lengths < 128 here).
    fn packed(text: &str) -> Vec<u8> {
        let mut v = vec![0x02, text.len() as u8];
        v.extend_from_slice(text.as_bytes());
        v
    }

    /// A `ProjectV19` packed multi-sample: opaque zone bytes, then `loaded_from` and the name,
    /// each a length byte and the text.
    fn packed_mapping(source: Option<&str>, name: &str) -> Vec<u8> {
        let mut v = vec![0x02, 0x08, 0x3c, 0x00, 0x00, 0x70, 0x42, 0x01, 0xff, 0x01, 0x00, 0x00];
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
                Some(packed_mapping(Some("/mnt/sdcard/User/Multi-sampled Instruments/Demo/Demo.elmulti"), "Demo")),
                1,
            ),
            ("/project/data/sample_mappings/0000000001".into(), Some(packed_mapping(None, "New")), 1),
            ("/project/data/samples".into(), Some(vec![]), 1),
            ("/project/data/samples/0000000001".into(), Some(packed("User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav")), 1),
            ("/project/data/samples/0000000002".into(), Some(packed("User/Single Samples/gone.wav")), 1),
            ("/project/data/samples/0000000003".into(), Some(packed("Elektron/Lib/kick.wav")), 1),
            ("/project/data/wavetables".into(), Some(vec![]), 1),
            ("/project/data/wavetables/0000000001".into(), Some(b"User/Wavetables/Set/born.wav".to_vec()), 1),
            ("/project/data/wavetables/0000000002".into(), Some(b"User/Wavetables/Set/gone.wav".to_vec()), 1),
        ];
        let refs: Vec<(&str, Option<&[u8]>, u64)> = entries.iter().map(|(k, v, s)| (k.as_str(), v.as_deref(), *s)).collect();
        write_sst(&proj.join("000020.sst"), &refs, 4);
        root
    }

    #[test]
    fn inspects_a_firmware_1_5_project() {
        let root = firmware_1_5_card("v19", "ProjectV19");
        let info = inspect(&root.join("User/Projects/DEMO")).unwrap();
        assert!(info.format_supported);
        assert!(!info.mappings_decoded);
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
        assert!(info.mappings.iter().all(|m| m.key_zones.is_empty()));
        assert_eq!(info.warnings.len(), 1, "multi-sample details not read");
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
        let copy = duplicate(&src, " DEMO COPY ").unwrap();
        assert_eq!(copy, root.join("User/Projects/DEMO COPY"), "name trimmed");
        let names = |d: &Path| {
            let mut v: Vec<String> = fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        };
        assert_eq!(names(&copy), names(&src));
        assert!(!root.join("User/Projects/DEMO COPY.tontools-part").exists());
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

