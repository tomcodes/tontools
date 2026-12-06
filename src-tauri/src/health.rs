//! Card health check: one read-only pass over a card (its `User` folder, plus the factory presets) that cross-checks projects,
//! `.elmulti` files and audio files, and lists the audio files nothing references.
//!
//! References are gathered from three sources: every project's sample table (paths relative to the
//! card root, see [`crate::project`]), every `.elmulti` under `User/` (sample names relative to
//! the file's folder) and every preset (`.tvpst`, absolute device paths, see [`crate::tvpst`]). Paths are compared case-insensitively, the card being exFAT. The only write
//! this module offers is [`delete_junk`], which removes OS junk and Ableton `.asd` files on request.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file_index::{FileIndex, IndexEntry};
use crate::read_cache::ReadCache;
use crate::{backup, project};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    /// A project plays a sample or wavetable that is not on the card.
    MissingProjectSample,
    /// A sample or wavetable missing from the card, still in a project's pool but played by no
    /// track (as far as the kits tell: sample locks on sequencer steps are not read).
    UnplayedMissingProjectSample,
    /// A project's track plays a sample, wavetable or multi-sample by a number the project no
    /// longer holds ([`project::UnknownSound`]).
    UnknownProjectSound,
    /// A project's multi-sample was loaded from a file that is no longer on the card.
    MissingMappingSource,
    /// An `.elmulti` points at a sample slot file that does not exist next to it.
    MissingElmultiSample,
    UnreadableElmulti,
    /// A preset (`.tvpst`) references a file that is not on the card.
    MissingPresetSample,
    UnreadablePreset,
    UnreadableProject,
    /// A project whose database lost files (`CURRENT` names a missing `MANIFEST`, or a live SST is
    /// gone): the device was switched off while saving. Nothing in it can be read.
    IncompleteProject,
    /// A project saved in a format Tontools does not know (a newer firmware): what it uses could
    /// not be listed, so its missing files and the "unused" list cannot be trusted.
    UnsupportedProject,
    /// A project's write-ahead log (changes the device did not write out) could not be read.
    UnflushedProjectLog,
    /// A project saved before firmware 1.5.0: 1.5.0 converts it for good the first time it opens it.
    OldFormatProject,
    /// A folder in `User/Projects/` that is not a project: the device lists it as one and fails to
    /// open it.
    NotAProjectFolder,
    UnreadableWav,
    /// Sample rate other than 48 kHz: information only (Tontools' Slice needs 48 kHz; whole sample
    /// libraries are 44.1 kHz and play fine on the device).
    Not48k,
    /// `.DS_Store`, `._*`, `Thumbs.db`… left by the computer.
    JunkFile,
    /// Ableton Live analysis file next to a sample.
    AsdFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl IssueKind {
    pub fn severity(self) -> Severity {
        match self {
            IssueKind::MissingProjectSample | IssueKind::MissingElmultiSample | IssueKind::UnreadableElmulti | IssueKind::MissingPresetSample | IssueKind::UnreadablePreset | IssueKind::UnreadableProject | IssueKind::IncompleteProject | IssueKind::UnsupportedProject | IssueKind::UnreadableWav => Severity::Error,
            IssueKind::UnplayedMissingProjectSample
            | IssueKind::UnknownProjectSound
            | IssueKind::MissingMappingSource
            | IssueKind::UnflushedProjectLog
            | IssueKind::NotAProjectFolder => {
                Severity::Warning
            }
            IssueKind::OldFormatProject | IssueKind::Not48k | IssueKind::JunkFile | IssueKind::AsdFile => Severity::Info,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub kind: IssueKind,
    pub severity: Severity,
    /// Relative to the card root.
    pub path: String,
    pub detail: String,
    pub size: u64,
    /// Where the file is played, for a project sample: "A02 track 5 (Single Player)"…
    #[serde(default)]
    pub places: Vec<String>,
    /// For a missing file: files of the same name elsewhere under `User/`, likeliest first
    /// ([`same_name_candidates`]), at most [`MAX_FOUND_AT`].
    #[serde(default)]
    pub found_at: Vec<String>,
    /// For a finding about a project: its folder name, so the view can group by project.
    #[serde(default)]
    pub project: Option<String>,
}

impl IssueKind {
    /// A file that should be on the card and is not.
    fn is_missing_file(self) -> bool {
        matches!(
            self,
            IssueKind::MissingProjectSample
                | IssueKind::UnplayedMissingProjectSample
                | IssueKind::MissingMappingSource
                | IssueKind::MissingElmultiSample
                | IssueKind::MissingPresetSample
        )
    }
}

pub const MAX_FOUND_AT: usize = 5;

/// Files named like the missing `rel` (case-insensitive, exFAT) among `index` (lower-case file name
/// → card-relative paths), likeliest first: same parent folder name, then the most leading folders
/// in common, then path order. At most [`MAX_FOUND_AT`].
pub(crate) fn same_name_candidates(rel: &str, index: &HashMap<String, Vec<String>>) -> Vec<String> {
    let parts: Vec<String> = rel.to_lowercase().split('/').map(str::to_owned).collect();
    let Some(name) = parts.last() else { return Vec::new() };
    let Some(found) = index.get(name) else { return Vec::new() };
    let parent = parts.len().checked_sub(2).map(|i| parts[i].as_str());
    let score = |cand: &str| {
        let c: Vec<String> = cand.to_lowercase().split('/').map(str::to_owned).collect();
        let same_parent = c.len() >= 2 && parent == Some(c[c.len() - 2].as_str());
        let shared = parts.iter().zip(&c).take_while(|(a, b)| a == b).count();
        (same_parent, shared)
    };
    let mut out: Vec<&String> = found.iter().filter(|c| !c.eq_ignore_ascii_case(rel)).collect();
    out.sort_by(|a, b| score(b).cmp(&score(a)).then_with(|| a.cmp(b)));
    out.into_iter().take(MAX_FOUND_AT).cloned().collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnusedFile {
    pub rel: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KindCount {
    pub kind: IssueKind,
    pub severity: Severity,
    pub count: u32,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthReport {
    pub card_root: PathBuf,
    pub projects: u32,
    pub elmultis: u32,
    /// `.tvpst` files under `User/` and the factory ones under `Elektron/`.
    pub presets: u32,
    pub audio_files: u32,
    pub issues: Vec<Issue>,
    pub by_kind: Vec<KindCount>,
    /// Audio files under `User/` that no project, `.elmulti` or preset references, largest first.
    pub unused: Vec<UnusedFile>,
    pub unused_bytes: u64,
    pub errors: u32,
    pub warnings: u32,
}

pub(crate) const AUDIO_EXT: &[&str] = &["wav", "aif", "aiff", "flac"];

/// Progress of a running check: which phase, and how far into it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HealthProgress {
    pub phase: String,
    pub done: u64,
    pub total: u64,
}

/// How many files between two progress reports while reading headers.
const PROGRESS_EVERY: u64 = 50;

fn rel_key(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn rel_string(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

fn ext_of(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default()
}

pub fn check(card: &Path) -> Result<HealthReport, String> {
    check_with_progress(card, |_| {})
}

/// [`check_in`] on a fresh walk of the card, reading everything.
pub fn check_with_progress(card: &Path, on_progress: impl FnMut(&HealthProgress)) -> Result<HealthReport, String> {
    let root = backup::card_root(card)?;
    check_in(&crate::file_index::build(&root, |_| {})?, &ReadCache::default(), on_progress)
}

/// The check of the card whose shared index is `index` (its root must be the card root), reading
/// projects, `.elmulti` files, presets and WAV headers through `cache`.
pub fn check_in(index: &FileIndex, cache: &ReadCache, mut on_progress: impl FnMut(&HealthProgress)) -> Result<HealthReport, String> {
    let root = backup::card_root(&index.root)?;
    let mut issues: Vec<Issue> = Vec::new();
    let mut referenced: HashSet<String> = HashSet::new();

    // 1. Projects: referenced samples, missing files, sources, unflushed logs.
    let projects = project::list_projects(&root)?;
    // Folders the device would list as projects but cannot open.
    if let Ok(rd) = fs::read_dir(root.join("User/Projects")) {
        let mut stray: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir() && !projects.contains(p)).collect();
        stray.sort();
        for dir in stray {
            issues.push(Issue {
                kind: IssueKind::NotAProjectFolder,
                severity: Severity::Warning,
                path: rel_string(dir.strip_prefix(&root).unwrap_or(&dir)),
                detail: "no project database inside".into(),
                size: 0,
                places: Vec::new(),
                found_at: Vec::new(),
                project: None,
            });
        }
    }
    let mut active: Option<Option<String>> = None;
    for (n, dir) in projects.iter().enumerate() {
        on_progress(&HealthProgress { phase: "Reading projects".into(), done: n as u64, total: projects.len() as u64 });
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = name.clone();
        let rel_dir = rel_string(dir.strip_prefix(&root).unwrap_or(dir));
        match cache.project(dir, Some(index), &mut |_, _| {}) {
            Ok(info) => {
                // Named with the firmware that saved it: "project X (firmware 1.5.0 or later)".
                let name = match &info.firmware {
                    Some(fw) => format!("{name} (firmware {fw})"),
                    None => name.clone(),
                };
                // Whether a missing file is played can only be told when every multi-sample was
                // decoded (a sample's tracks come through them); otherwise it counts as played.
                let missing_kind = |uses: &[project::SoundUse]| {
                    if uses.is_empty() && info.mappings_decoded {
                        IssueKind::UnplayedMissingProjectSample
                    } else {
                        IssueKind::MissingProjectSample
                    }
                };
                for s in &info.samples {
                    referenced.insert(s.path.to_lowercase());
                    if s.exists == Some(false) {
                        let kind = missing_kind(&s.uses);
                        issues.push(Issue {
                            kind,
                            severity: kind.severity(),
                            path: s.path.clone(),
                            detail: match &s.pool_slot {
                                Some(slot) => format!("referenced by project {name}, sample pool slot {slot}"),
                                None => format!("referenced by project {name}"),
                            },
                            size: 0,
                            places: s.uses.iter().map(project::SoundUse::label).collect(),
                            found_at: Vec::new(),
                            project: Some(folder.clone()),
                        });
                    }
                }
                for w in &info.wavetables {
                    referenced.insert(w.path.to_lowercase());
                    if w.exists == Some(false) {
                        let kind = missing_kind(&w.uses);
                        issues.push(Issue {
                            kind,
                            severity: kind.severity(),
                            path: w.path.clone(),
                            detail: match &w.pool_slot {
                                Some(slot) => format!("wavetable {slot} of project {name}"),
                                None => format!("wavetable of project {name}"),
                            },
                            size: 0,
                            places: w.uses.iter().map(project::SoundUse::label).collect(),
                            found_at: Vec::new(),
                            project: Some(folder.clone()),
                        });
                    }
                }
                if !info.format_supported {
                    issues.push(Issue {
                        kind: IssueKind::UnsupportedProject,
                        severity: Severity::Error,
                        path: rel_dir.clone(),
                        detail: format!("project format {} is not known to Tontools: the files it uses could not be checked", info.version_tag),
                        size: 0,
                        places: Vec::new(),
                        found_at: Vec::new(),
                        project: Some(folder.clone()),
                    });
                }
                for m in &info.mappings {
                    if let (Some(src), Some(false)) = (&m.loaded_from, m.source_exists) {
                        issues.push(Issue {
                            kind: IssueKind::MissingMappingSource,
                            severity: Severity::Warning,
                            path: src.clone(),
                            detail: format!("multi-sample {} in project {name} was loaded from it", m.name),
                            size: 0,
                            places: m.uses.iter().map(project::SoundUse::label).collect(),
                            found_at: Vec::new(),
                            project: Some(folder.clone()),
                        });
                    }
                }
                for u in &info.unknown_sounds {
                    issues.push(Issue {
                        kind: IssueKind::UnknownProjectSound,
                        severity: Severity::Warning,
                        path: rel_dir.clone(),
                        detail: format!("plays {}, which the project no longer holds", u.label),
                        size: 0,
                        places: u.uses.iter().map(project::SoundUse::label).collect(),
                        found_at: Vec::new(),
                        project: Some(folder.clone()),
                    });
                }
                if info.version_tag == "ProjectV15" {
                    issues.push(Issue {
                        kind: IssueKind::OldFormatProject,
                        severity: Severity::Info,
                        path: rel_dir.clone(),
                        detail: "saved before firmware 1.5.0".into(),
                        size: 0,
                        places: Vec::new(),
                        found_at: Vec::new(),
                        project: Some(folder.clone()),
                    });
                }
                if info.warnings.iter().any(|w| w.contains("write-ahead log")) {
                    issues.push(Issue {
                        kind: IssueKind::UnflushedProjectLog,
                        severity: Severity::Warning,
                        path: rel_dir.clone(),
                        detail: "its last changes, kept in a log the device did not write out, could not be read".into(),
                        size: 0,
                        places: Vec::new(),
                        found_at: Vec::new(),
                        project: Some(folder.clone()),
                    });
                }
            }
            Err(e) => {
                let (kind, detail) = match e.strip_prefix(project::INCOMPLETE_PREFIX) {
                    Some(rest) => {
                        let reason = rest.trim_start_matches(": ").split(". ").next().unwrap_or(rest).trim_end_matches('.').to_string();
                        // Read only when needed: the device's working copy can take seconds.
                        let active = active.get_or_insert_with(|| cache.active_project(&root, &mut |_, _| {}));
                        let what = if active.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&folder)) {
                            "it is the project loaded on the Tonverk, whose working copy still holds it: load no other project, and save this one under a new name"
                        } else {
                            "restore this folder from a backup"
                        };
                        (IssueKind::IncompleteProject, format!("{reason}; {what}"))
                    }
                    None => (IssueKind::UnreadableProject, e),
                };
                issues.push(Issue { kind, severity: kind.severity(), path: rel_dir, detail, size: 0, places: Vec::new(), found_at: Vec::new(), project: Some(folder.clone()) })
            }
        }
    }

    // 2. Walk User/: audio files, .elmulti and .tvpst files, junk, .asd.
    let mut audio: BTreeMap<String, (String, u64)> = BTreeMap::new(); // key → (rel, size)
    let mut elmultis: Vec<(PathBuf, &IndexEntry)> = Vec::new();
    let mut presets: Vec<(PathBuf, &IndexEntry)> = Vec::new();
    // Lower-case file name → card-relative paths of the audio, .elmulti and .eldrum files, to find a
    // missing file that was moved.
    let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
    on_progress(&HealthProgress { phase: "Listing files".into(), done: 0, total: 0 });
    // Files inside a junk folder (`.Trashes`…) are left out, those named as junk are reported.
    let files: Vec<&IndexEntry> = index.entries.iter().filter(|e| !e.is_dir && e.is_under("User") && (!e.junk || backup::is_junk(e.name()))).collect();
    let total = files.len() as u64;
    for (n, entry) in files.iter().enumerate() {
        if n as u64 % PROGRESS_EVERY == 0 {
            on_progress(&HealthProgress { phase: "Reading file headers".into(), done: n as u64, total });
        }
        let rel_buf = entry.rel_path();
        let rel = rel_buf.as_path();
        let path_buf = root.join(rel);
        let path = path_buf.as_path();
        let size = entry.size;
        let file_name = entry.name();
        if backup::is_junk(file_name) {
            issues.push(Issue { kind: IssueKind::JunkFile, severity: Severity::Info, path: rel_string(rel), detail: "left by the computer, ignored by the Tonverk".into(), size, places: Vec::new(), found_at: Vec::new(), project: None });
            continue;
        }
        let ext = ext_of(path);
        if ext == "asd" {
            issues.push(Issue { kind: IssueKind::AsdFile, severity: Severity::Info, path: rel_string(rel), detail: "Ableton Live analysis file".into(), size, places: Vec::new(), found_at: Vec::new(), project: None });
        } else if ext == "elmulti" {
            elmultis.push((path.to_path_buf(), *entry));
            by_name.entry(file_name.to_lowercase()).or_default().push(rel_string(rel));
        } else if ext == "eldrum" {
            by_name.entry(file_name.to_lowercase()).or_default().push(rel_string(rel));
        } else if ext == "tvpst" {
            presets.push((path.to_path_buf(), *entry));
        } else if AUDIO_EXT.contains(&ext.as_str()) {
            audio.insert(rel_key(rel), (rel_string(rel), size));
            by_name.entry(file_name.to_lowercase()).or_default().push(rel_string(rel));
            if ext == "wav" {
                match cache.wav_format(path, entry) {
                    Ok(info) if info.sample_rate != 48_000 => issues.push(Issue {
                        kind: IssueKind::Not48k,
                        severity: Severity::Info,
                        path: rel_string(rel),
                        detail: format!("{} Hz, {}-bit, {} ch", info.sample_rate, info.bits_per_sample, info.channels),
                        size,
                        places: Vec::new(),
                        found_at: Vec::new(),
                        project: None,
                    }),
                    Ok(_) => {}
                    Err(e) => issues.push(Issue { kind: IssueKind::UnreadableWav, severity: Severity::Error, path: rel_string(rel), detail: e, size, places: Vec::new(), found_at: Vec::new(), project: None }),
                }
            }
        }
    }

    // Whether a card-relative file is there: looked up in the index, the card read only for a path
    // that climbs out of its folder (`..`), which the index does not resolve.
    let on_card = |rel: &Path| {
        let text = rel_string(rel);
        if text.split('/').any(|c| c == "..") {
            root.join(rel).is_file()
        } else {
            index.file(&text).is_some()
        }
    };

    // 3. .elmulti files: their sample slots reference files next to them.
    for (n, (path, entry)) in elmultis.iter().enumerate() {
        on_progress(&HealthProgress { phase: "Reading multi-samples".into(), done: n as u64, total: elmultis.len() as u64 });
        let rel = rel_string(path.strip_prefix(&root).unwrap_or(path));
        let folder = path.parent().unwrap_or(path);
        match cache.elmulti(path, entry) {
            Ok(multi) => {
                let mut seen = HashSet::new();
                for zone in &multi.key_zones {
                    for layer in &zone.velocity_layers {
                        for slot in &layer.sample_slots {
                            let sample_rel = folder.strip_prefix(&root).unwrap_or(folder).join(&slot.sample);
                            let key = rel_key(&sample_rel);
                            referenced.insert(key.clone());
                            if seen.insert(key.clone()) && !audio.contains_key(&key) && !on_card(&sample_rel) {
                                issues.push(Issue {
                                    kind: IssueKind::MissingElmultiSample,
                                    severity: Severity::Error,
                                    path: rel_string(&sample_rel),
                                    detail: format!("sample slot of {rel}"),
                                    size: 0,
                                    places: Vec::new(),
                                    found_at: Vec::new(),
                                    project: None,
                                });
                            }
                        }
                    }
                }
            }
            Err(e) => issues.push(Issue { kind: IssueKind::UnreadableElmulti, severity: Severity::Error, path: rel, detail: e, size: 0, places: Vec::new(), found_at: Vec::new(), project: None }),
        }
    }

    // 4. Presets: absolute device paths. The factory presets sit in Elektron/, outside the walk.
    presets.extend(index.files().filter(|e| e.is_under("Elektron") && e.ext() == "tvpst").map(|e| (root.join(e.rel_path()), e)));
    for (n, (path, entry)) in presets.iter().enumerate() {
        on_progress(&HealthProgress { phase: "Reading presets".into(), done: n as u64, total: presets.len() as u64 });
        let rel = rel_string(path.strip_prefix(&root).unwrap_or(path));
        let folder = path.parent().unwrap_or(path);
        match cache.preset_references(path, folder.strip_prefix(&root).unwrap_or(folder), entry) {
            Ok(refs) => {
                for r in refs {
                    let key = r.to_lowercase();
                    referenced.insert(key.clone());
                    if !audio.contains_key(&key) && !on_card(Path::new(&r)) {
                        issues.push(Issue { kind: IssueKind::MissingPresetSample, severity: Severity::Error, path: r, detail: format!("referenced by preset {rel}"), size: 0, places: Vec::new(), found_at: Vec::new(), project: None });
                    }
                }
            }
            Err(e) => issues.push(Issue { kind: IssueKind::UnreadablePreset, severity: Severity::Error, path: rel, detail: e, size: 0, places: Vec::new(), found_at: Vec::new(), project: None }),
        }
    }

    // 5. Unused audio: under User/, referenced by nothing.
    let mut unused: Vec<UnusedFile> = audio
        .iter()
        .filter(|(key, _)| !referenced.contains(*key))
        .map(|(_, (rel, size))| UnusedFile { rel: rel.clone(), size: *size })
        .collect();
    unused.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.rel.cmp(&b.rel)));
    let unused_bytes = unused.iter().map(|u| u.size).sum();

    for i in issues.iter_mut().filter(|i| i.kind.is_missing_file()) {
        i.found_at = same_name_candidates(&i.path, &by_name);
    }
    issues.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.path.cmp(&b.path)));
    let mut by_kind: BTreeMap<IssueKind, KindCount> = BTreeMap::new();
    for i in &issues {
        let e = by_kind.entry(i.kind).or_insert(KindCount { kind: i.kind, severity: i.severity, count: 0, bytes: 0 });
        e.count += 1;
        e.bytes += i.size;
    }
    Ok(HealthReport {
        card_root: root.clone(),
        projects: projects.len() as u32,
        elmultis: elmultis.len() as u32,
        presets: presets.len() as u32,
        audio_files: audio.len() as u32,
        errors: issues.iter().filter(|i| i.severity == Severity::Error).count() as u32,
        warnings: issues.iter().filter(|i| i.severity == Severity::Warning).count() as u32,
        issues,
        by_kind: by_kind.into_values().collect(),
        unused,
        unused_bytes,
    })
}

/// A file Clean Up offers to delete.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JunkFile {
    /// Relative to the card root.
    pub rel: String,
    pub size: u64,
    /// `JunkFile` (left by a computer) or `AsdFile` (Ableton analysis).
    pub kind: IssueKind,
}

/// The junk and `.asd` files under the card's `User` folder, the same ones the health check
/// reports, without reading anything else. Sorted by path.
pub fn find_junk(card: &Path) -> Result<Vec<JunkFile>, String> {
    let root = backup::card_root(card)?;
    Ok(find_junk_in(&crate::file_index::build(&root, |_| {})?))
}

/// [`find_junk`] from the card's index.
pub fn find_junk_in(index: &crate::file_index::FileIndex) -> Vec<JunkFile> {
    let mut out: Vec<JunkFile> = index
        .entries
        .iter()
        .filter(|e| !e.is_dir && e.is_under("User"))
        .filter_map(|e| {
            let kind = if backup::is_junk(e.name()) {
                IssueKind::JunkFile
            } else if e.ext() == "asd" {
                IssueKind::AsdFile
            } else {
                return None;
            };
            Some(JunkFile { rel: e.rel.clone(), size: e.size, kind })
        })
        .collect();
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

/// Deletes the junk and `.asd` files listed in `paths` (relative to the card root), and only
/// files that still qualify as such, so a stale report can never delete a sample. Returns the
/// number of files removed; failures are collected as messages.
pub fn delete_junk(card: &Path, paths: &[String]) -> Result<(u32, Vec<String>), String> {
    let root = &backup::card_root(card)?;
    backup::require_writable(root)?;
    let user_key = "user";
    let mut removed = 0;
    let mut failures = Vec::new();
    for p in paths {
        let rel = Path::new(p);
        let qualifies = rel.file_name().map(|n| backup::is_junk(&n.to_string_lossy())).unwrap_or(false) || ext_of(rel) == "asd";
        let inside_user = rel_key(rel).starts_with(&format!("{user_key}/"));
        if !qualifies || !inside_user || rel.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            failures.push(format!("{p}: not a junk file under the User folder, skipped"));
            continue;
        }
        match fs::remove_file(root.join(rel)) {
            Ok(()) => removed += 1,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => failures.push(format!("{p}: {e}")),
        }
    }
    Ok((removed, failures))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::write_sst;
    use crate::wav;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-health-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, bytes: &[u8]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn wav(path: &Path, rate: u32) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        wav::write_24bit(path, rate, 1, &[0.0; 100]).unwrap();
    }

    /// A card with: a project referencing one present and one missing sample and a vanished
    /// source .elmulti; an .elmulti with one present and one missing slot; presets referencing one
    /// present and two missing samples, and a broken one; a factory preset whose sample is there; a 44.1 kHz WAV; an unreferenced
    /// recording; junk and .asd files; a broken .elmulti; a corrupt WAV.
    fn card(name: &str) -> PathBuf {
        const ELEVEN: [u8; 4] = 11.0f32.to_le_bytes();
        let root = tmp(name);
        fs::create_dir_all(root.join("Elektron")).unwrap();
        let user = root.join("User");
        wav(&user.join("Multi-sampled Instruments/Demo/Demo_C4_v127.wav"), 48_000);
        wav(&user.join("Multi-sampled Instruments/Demo/Demo_D4_v127.wav"), 48_000);
        write(
            &user.join("Multi-sampled Instruments/Demo/Demo.elmulti"),
            b"# ELEKTRON MULTI-SAMPLE MAPPING FORMAT\nversion = 0\nname = 'Demo'\n\n[[key-zones]]\npitch = 60\nkey-center = 60.0\n\n[[key-zones.velocity-layers]]\nvelocity = 0.0\nstrategy = 'Forward'\n\n[[key-zones.velocity-layers.sample-slots]]\nsample = 'Demo_C4_v127.wav'\n\n[[key-zones]]\npitch = 62\nkey-center = 62.0\n\n[[key-zones.velocity-layers]]\nvelocity = 0.0\nstrategy = 'Forward'\n\n[[key-zones.velocity-layers.sample-slots]]\nsample = 'Demo_E4_v127.wav'\n",
        );
        write(&user.join("Multi-sampled Instruments/Broken/Broken.elmulti"), b"this is not toml = [");
        wav(&user.join("Single Samples/kick.wav"), 48_000);
        wav(&user.join("Single Samples/old_rate.wav"), 44_100);
        write(&user.join("Single Samples/corrupt.wav"), b"RIFFxxxxWAVEgarbage");
        wav(&user.join("Recordings/REC0000.wav"), 48_000);
        write(&user.join("Single Samples/.DS_Store"), b"junk");
        write(&user.join("Single Samples/._kick.wav"), b"junk");
        write(&user.join("Single Samples/kick.wav.asd"), b"asd");
        write(
            &user.join("Presets/Kick.tvpst"),
            b"version = 2\n\n[parameters]\ngen_machine = '0'\ngen_oneshot_sample_slot = '/mnt/sdcard/User/Recordings/REC0001.wav'\n",
        );
        write(
            &user.join("Presets/Pad.tvpst"),
            b"version = 2\n\n[parameters]\ngen_machine = '1'\n\n[parameters.gen_multi_mapping_slot]\nversion = 0\nname = 'Demo'\n\n[[parameters.gen_multi_mapping_slot.key-zones]]\npitch = 62\nkey-center = 62.0\n\n[[parameters.gen_multi_mapping_slot.key-zones.velocity-layers]]\nvelocity = 0.0\n\n[[parameters.gen_multi_mapping_slot.key-zones.velocity-layers.sample-slots]]\nsample = '/mnt/sdcard/User/Multi-sampled Instruments/Demo/Demo_D4_v127.wav'\n\n[[parameters.gen_multi_mapping_slot.key-zones.velocity-layers.sample-slots]]\nsample = '/mnt/sdcard/User/Multi-sampled Instruments/Demo/Demo_F4_v127.wav'\n",
        );
        write(&user.join("Presets/Broken.tvpst"), b"version = [");
        wav(&root.join("Elektron/Lib/Samples/snare.wav"), 48_000);
        write(
            &root.join("Elektron/Lib/4-Presets/001 KIT.tvpst"),
            b"version = 2\n\n[parameters]\ngen_machine = '0'\ngen_oneshot_sample_slot = '/mnt/sdcard/Elektron/Lib/Samples/snare.wav'\n",
        );

        let proj = user.join("Projects/DEMO");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("CURRENT"), "MANIFEST-000005\n").unwrap();
        fs::write(proj.join("MANIFEST-000005"), "").unwrap();
        // Not projects: a folder of originals put there by hand, and a loose file (ignored).
        fs::create_dir_all(user.join("Projects/_originals/DEMO_original")).unwrap();
        fs::write(user.join("Projects/notes.txt"), "").unwrap();
        let m = "/project/data/sample_mappings/0000000000/data";
        let entries: Vec<(&str, Option<&[u8]>, u64)> = vec![
            ("/project/tag", Some(b"ProjectV15"), 1),
            ("/project/data/samples/0000000010/data/data", Some(b"User/Single Samples/kick.wav"), 1),
            ("/project/data/samples/0000000011/data/data", Some(b"User/Single Samples/gone.wav"), 1),
            ("/project/data/samples/0000000012/data/data", Some(b"Elektron/Lib/factory.wav"), 1),
            // A01 track 1 plays gone.wav (Single Player, sample 11); factory.wav is played by no track.
            ("/project/data/kits/00000/data/presets/00104/data/parameters/00007/data/data", Some(&ELEVEN), 1),
        ];
        let mut entries = entries;
        let name_key = format!("{m}/name");
        let src_key = format!("{m}/loaded_from/some");
        entries.push((name_key.as_str(), Some(b"Vanished"), 1));
        entries.push((src_key.as_str(), Some(b"/mnt/sdcard/User/Multi-sampled Instruments/Vanished/Vanished.elmulti"), 1));
        write_sst(&proj.join("000009.sst"), &entries, 4);
        root
    }

    fn kinds(r: &HealthReport, kind: IssueKind) -> Vec<String> {
        r.issues.iter().filter(|i| i.kind == kind).map(|i| i.path.clone()).collect()
    }

    #[test]
    fn finds_every_kind_of_problem_and_the_unused_audio() {
        let root = card("check");
        let r = check(&root).unwrap();
        assert_eq!(r, check(&root.join("User")).unwrap(), "the User folder resolves to the card root");
        assert_eq!((r.projects, r.elmultis, r.presets, r.audio_files), (1, 2, 4, 6));
        assert_eq!(kinds(&r, IssueKind::MissingProjectSample), ["User/Single Samples/gone.wav"]);
        assert_eq!(kinds(&r, IssueKind::UnplayedMissingProjectSample), ["Elektron/Lib/factory.wav"], "in the pool, played by no track");
        assert_eq!(r.issues.iter().find(|i| i.kind == IssueKind::MissingProjectSample).unwrap().places, ["A01 track 1 (Single Player)"]);
        assert!(r.issues.iter().all(|i| i.found_at.is_empty()), "no file of the same name anywhere");
        assert_eq!(kinds(&r, IssueKind::MissingMappingSource), ["User/Multi-sampled Instruments/Vanished/Vanished.elmulti"]);
        assert_eq!(kinds(&r, IssueKind::MissingElmultiSample), ["User/Multi-sampled Instruments/Demo/Demo_E4_v127.wav"]);
        assert_eq!(kinds(&r, IssueKind::UnreadableElmulti), ["User/Multi-sampled Instruments/Broken/Broken.elmulti"]);
        assert_eq!(kinds(&r, IssueKind::MissingPresetSample), ["User/Multi-sampled Instruments/Demo/Demo_F4_v127.wav", "User/Recordings/REC0001.wav"]);
        assert_eq!(kinds(&r, IssueKind::UnreadablePreset), ["User/Presets/Broken.tvpst"]);
        assert_eq!(kinds(&r, IssueKind::Not48k), ["User/Single Samples/old_rate.wav"]);
        assert_eq!(kinds(&r, IssueKind::UnreadableWav), ["User/Single Samples/corrupt.wav"]);
        assert_eq!(kinds(&r, IssueKind::JunkFile), ["User/Single Samples/.DS_Store", "User/Single Samples/._kick.wav"]);
        assert_eq!(kinds(&r, IssueKind::AsdFile), ["User/Single Samples/kick.wav.asd"]);
        assert!(kinds(&r, IssueKind::UnflushedProjectLog).is_empty());
        assert_eq!(kinds(&r, IssueKind::OldFormatProject), ["User/Projects/DEMO"]);
        assert_eq!(kinds(&r, IssueKind::NotAProjectFolder), ["User/Projects/_originals"]);
        let project_of = |kind: IssueKind| r.issues.iter().filter(|i| i.kind == kind).map(|i| i.project.as_deref()).collect::<Vec<_>>();
        assert_eq!(project_of(IssueKind::MissingProjectSample), [Some("DEMO")]);
        assert_eq!(project_of(IssueKind::MissingMappingSource), [Some("DEMO")]);
        assert_eq!(project_of(IssueKind::MissingPresetSample), [None, None]);

        let unused: Vec<&str> = r.unused.iter().map(|u| u.rel.as_str()).collect();
        assert_eq!(
            unused,
            ["User/Recordings/REC0000.wav", "User/Single Samples/old_rate.wav", "User/Single Samples/corrupt.wav"],
            "kick.wav is used by the project, Demo_C4 by the .elmulti, Demo_D4 by a preset; largest first, then by name"
        );
        assert_eq!(r.unused_bytes, r.unused.iter().map(|u| u.size).sum::<u64>());
        assert_eq!(r.errors, 7, "1 missing project sample, 1 missing .elmulti sample, 1 unreadable .elmulti, 2 missing preset samples, 1 unreadable preset, 1 unreadable WAV");
        assert_eq!(r.warnings, 3, "a multi-sample source gone, a missing sample no track plays, a folder that is not a project");
        assert_eq!(r.by_kind.iter().map(|k| k.count).sum::<u32>(), r.issues.len() as u32);
    }

    #[test]
    fn finds_a_missing_file_moved_elsewhere_on_the_card() {
        let root = card("moved");
        wav(&root.join("User/Old/Single Samples/GONE.wav"), 48_000);
        wav(&root.join("User/Archive/gone.wav"), 48_000);
        wav(&root.join("User/Multi-sampled Instruments/Vanished/Moved/Vanished.elmulti"), 48_000);
        let r = check(&root).unwrap();
        let found = |kind: IssueKind| r.issues.iter().find(|i| i.kind == kind).unwrap().found_at.clone();
        assert_eq!(
            found(IssueKind::MissingProjectSample),
            ["User/Old/Single Samples/GONE.wav", "User/Archive/gone.wav"],
            "case ignored, same parent folder first"
        );
        assert_eq!(found(IssueKind::MissingMappingSource), ["User/Multi-sampled Instruments/Vanished/Moved/Vanished.elmulti"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ranks_same_name_files() {
        let mut index: HashMap<String, Vec<String>> = HashMap::new();
        index.insert(
            "kick.wav".into(),
            vec!["User/A/B/kick.wav".into(), "User/Drums/kick.wav".into(), "User/Drums/Old/kick.wav".into(), "User/Z/kick.wav".into()],
        );
        assert_eq!(
            same_name_candidates("User/Drums/Sub/kick.wav", &index),
            ["User/Drums/Old/kick.wav", "User/Drums/kick.wav", "User/A/B/kick.wav", "User/Z/kick.wav"],
            "most leading folders in common, then path order"
        );
        assert_eq!(same_name_candidates("User/X/Drums/kick.wav", &index)[0], "User/Drums/kick.wav", "same parent folder wins");
        assert!(same_name_candidates("User/X/snare.wav", &index).is_empty());
        index.insert("many.wav".into(), (0..9).map(|i| format!("User/{i}/many.wav")).collect());
        assert_eq!(same_name_candidates("User/many.wav", &index).len(), MAX_FOUND_AT);
    }

    /// A card holding one firmware 1.5.0 project (`tag` = `ProjectV19`) or a project in another
    /// format: a sample and a wavetable it uses, plus a missing wavetable.
    fn firmware_card(name: &str, tag: &[u8]) -> PathBuf {
        let root = tmp(name);
        fs::create_dir_all(root.join("Elektron")).unwrap();
        let user = root.join("User");
        wav(&user.join("Single Samples/kick.wav"), 44_100);
        wav(&user.join("Wavetables/Set/born.wav"), 44_100);
        let proj = user.join("Projects/NEW");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("CURRENT"), "MANIFEST-000005\n").unwrap();
        fs::write(proj.join("MANIFEST-000005"), "").unwrap();
        let mut sample = vec![0x02, 28];
        sample.extend_from_slice(b"User/Single Samples/kick.wav");
        const FIVE: [u8; 4] = 5.0f32.to_le_bytes();
        const TWO: [u8; 4] = 2.0f32.to_le_bytes();
        const FIFTY_SEVEN: [u8; 4] = 57.0f32.to_le_bytes();
        let entries: Vec<(&str, Option<&[u8]>, u64)> = vec![
            ("/project/tag", Some(tag), 1),
            ("/project/data/samples/0000000001", Some(&sample), 1),
            ("/project/data/wavetables/0000000001", Some(b"User/Wavetables/Set/born.wav"), 1),
            ("/project/data/wavetables/0000000002", Some(b"User/Wavetables/Set/gone.wav"), 1),
            // A03 track 6: a Wavefinder machine (5) with the missing wavetable on oscillator 1.
            ("/project/data/kits/00002/data/presets/00604/data/parameters/00000", Some(&FIVE), 1),
            ("/project/data/kits/00002/data/presets/00604/data/parameters/00940", Some(&TWO), 1),
            // A04 track 1: Single Player on sample 57, which the project does not hold.
            ("/project/data/kits/00003/data/presets/00104/data/parameters/00007", Some(&FIFTY_SEVEN), 1),
        ];
        write_sst(&proj.join("000009.sst"), &entries, 4);
        root
    }

    #[test]
    fn checks_a_firmware_1_5_project() {
        let root = firmware_card("v19", b"ProjectV19");
        let r = check(&root).unwrap();
        let missing: Vec<(&str, &str)> =
            r.issues.iter().filter(|i| i.kind == IssueKind::MissingProjectSample).map(|i| (i.path.as_str(), i.detail.as_str())).collect();
        assert_eq!(missing, [("User/Wavetables/Set/gone.wav", "wavetable W002 of project NEW (firmware 1.5.0 or later)")]);
        let places = &r.issues.iter().find(|i| i.kind == IssueKind::MissingProjectSample).unwrap().places;
        assert_eq!(places, &["A03 track 6 oscillator 1 (Wavefinder)"]);
        assert!(kinds(&r, IssueKind::UnsupportedProject).is_empty());
        let unknown: Vec<(&str, &str, &[String])> = r
            .issues
            .iter()
            .filter(|i| i.kind == IssueKind::UnknownProjectSound)
            .map(|i| (i.path.as_str(), i.detail.as_str(), i.places.as_slice()))
            .collect();
        assert_eq!(unknown, [("User/Projects/NEW", "plays sample 057, which the project no longer holds", &["A04 track 1 (Single Player)".to_string()][..])]);
        assert!(kinds(&r, IssueKind::OldFormatProject).is_empty());
        assert!(r.unused.is_empty(), "the sample and the wavetable are used by the project");
    }

    #[test]
    fn reports_an_incomplete_project_and_whether_the_device_still_holds_it() {
        let root = tmp("incomplete");
        fs::create_dir_all(root.join("Elektron")).unwrap();
        for name in ["SAVED", "LOST"] {
            let proj = root.join("User/Projects").join(name);
            write(&proj.join("CURRENT"), b"MANIFEST-000058\n");
            write(&proj.join("IDENTITY"), b"id");
        }
        let active = root.join(".system/active_project");
        write(&active.join("CURRENT"), b"MANIFEST-000001\n");
        write(&active.join("MANIFEST-000001"), b"");
        let entries: Vec<(&str, Option<&[u8]>, u64)> = vec![("/project/tag", Some(b"ActiveDbV2".as_slice()), 1), ("/project/data/info/data/saved_project_name/some", Some(b"LOST".as_slice()), 1)];
        write_sst(&active.join("000002.sst"), &entries, 4);
        let r = check(&root).unwrap();
        let found: Vec<(&str, &str)> = r.issues.iter().filter(|i| i.kind == IssueKind::IncompleteProject).map(|i| (i.path.as_str(), i.detail.as_str())).collect();
        assert_eq!(
            found,
            [
                ("User/Projects/LOST", "MANIFEST-000058 is missing; it is the project loaded on the Tonverk, whose working copy still holds it: load no other project, and save this one under a new name"),
                ("User/Projects/SAVED", "MANIFEST-000058 is missing; restore this folder from a backup"),
            ]
        );
        assert!(r.issues.iter().all(|i| i.kind != IssueKind::UnreadableProject));
    }

    #[test]
    fn reports_a_project_in_an_unknown_format() {
        let root = firmware_card("v99", b"ProjectV99");
        let r = check(&root).unwrap();
        assert_eq!(kinds(&r, IssueKind::UnsupportedProject), ["User/Projects/NEW"]);
        assert_eq!(IssueKind::UnsupportedProject.severity(), Severity::Error);
        let plan = crate::convert::plan(&root).unwrap();
        assert_eq!(plan.blockers, ["User/Projects/NEW"], "Convert to 48 kHz cannot trust the unused list");
    }

    #[test]
    fn finds_the_same_junk_as_the_check() {
        let root = card("findjunk");
        let found = find_junk(&root).unwrap();
        let rels: Vec<&str> = found.iter().map(|j| j.rel.as_str()).collect();
        assert_eq!(rels, ["User/Single Samples/.DS_Store", "User/Single Samples/._kick.wav", "User/Single Samples/kick.wav.asd"]);
        assert_eq!(found[2].kind, IssueKind::AsdFile);
        let r = check(&root).unwrap();
        let mut from_check: Vec<String> = r.issues.iter().filter(|i| matches!(i.kind, IssueKind::JunkFile | IssueKind::AsdFile)).map(|i| i.path.clone()).collect();
        from_check.sort();
        assert_eq!(from_check, rels);
        assert!(find_junk(&root.join("User/Single Samples")).is_err(), "only a card");
    }

    #[test]
    fn deletes_only_junk_inside_user() {
        let root = card("delete");
        let user = root.join("User");
        let (removed, failures) = delete_junk(
            &user,
            &[
                "User/Single Samples/.DS_Store".into(),
                "User/Single Samples/kick.wav.asd".into(),
                "User/Single Samples/kick.wav".into(),
                "Elektron/.DS_Store".into(),
                "User/../User/Single Samples/._kick.wav".into(),
                "User/Single Samples/missing.asd".into(),
            ],
        )
        .unwrap();
        assert_eq!(removed, 2);
        assert_eq!(failures.len(), 3, "a sample, a file outside User and a .. path are refused: {failures:?}");
        assert!(user.join("Single Samples/kick.wav").exists());
        assert!(user.join("Single Samples/._kick.wav").exists());
        assert!(!user.join("Single Samples/.DS_Store").exists());
        assert!(delete_junk(&user.join("Single Samples"), &[]).is_err(), "only a card");
    }

    #[test]
    fn reads_the_format_of_a_wav_with_an_odd_sized_chunk() {
        let d = tmp("oddchunk");
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(b"WAVE");
        b.extend_from_slice(b"inst");
        b.extend_from_slice(&7u32.to_le_bytes());
        b.extend_from_slice(&[0; 8]); // 7 bytes + pad
        b.extend_from_slice(b"fmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&44_100u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&6u16.to_le_bytes());
        b.extend_from_slice(&24u16.to_le_bytes());
        let p = d.join("odd.wav");
        fs::write(&p, &b).unwrap();
        let f = wav::peek_format(&p).unwrap();
        assert_eq!((f.sample_rate, f.channels, f.bits_per_sample), (44_100, 2, 24));
        assert!(wav::peek_format(&d.join("missing.wav")).is_err());
    }

    #[test]
    fn reports_progress_through_every_phase() {
        let root = card("progress");
        let mut phases: Vec<String> = Vec::new();
        let r = check_with_progress(&root.join("User"), |p| {
            if phases.last() != Some(&p.phase) {
                phases.push(p.phase.clone());
            }
            assert!(p.done <= p.total.max(1));
        })
        .unwrap();
        assert_eq!(phases, ["Reading projects", "Listing files", "Reading file headers", "Reading multi-samples", "Reading presets"]);
        assert_eq!(r.audio_files, 6);
    }

    #[test]
    fn refuses_a_folder_that_is_not_a_card_user_folder() {
        let d = tmp("notcard");
        assert!(check(&d).is_err());
    }
}

