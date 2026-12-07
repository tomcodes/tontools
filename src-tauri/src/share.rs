//! Share Projects: a zip holding a few projects and the files of the card they use, laid out as on the card
//! (`User/Projects/<Name>/`, then each sample, wavetable and multi-sample at its own path), so whoever gets
//! it copies its content to the root of their card and opens the projects. A poor man's "collect all and
//! save": projects name their files by their path on the card, so nothing is moved or renamed. The factory
//! library (`Elektron/`) is left out unless asked for, and listed in the zip's README. Reads the card only.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::{backup, project};

/// Shared cancel flag, managed by Tauri.
#[derive(Clone, Default)]
pub struct ShareControl {
    pub cancel: std::sync::Arc<AtomicBool>,
    pub running: std::sync::Arc<AtomicBool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareKind {
    Sample,
    Wavetable,
    /// The `.elmulti` / `.eldrum` a multi-sample was loaded from: the project holds its own copy of the
    /// mapping, this lets the receiver load the instrument again.
    MultiSample,
}

/// A file of the card a project uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareFile {
    /// As the project holds it: relative to the card root.
    pub path: String,
    pub kind: ShareKind,
    pub bytes: u64,
    /// Under `Elektron/`: the factory library, assumed on the receiver's card.
    pub factory: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareProject {
    pub dir: PathBuf,
    pub name: String,
    pub firmware: Option<String>,
    /// Loaded on the device: its last changes may be only in the device's working copy.
    pub active: bool,
    /// Why it cannot be shared (unreadable, incomplete…); `None` when it can.
    pub error: Option<String>,
    /// The project folder itself.
    pub project_bytes: u64,
    /// Files it uses that are on the card.
    pub files: Vec<ShareFile>,
    /// Files it uses that are not on the card (card-relative).
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SharePlan {
    pub projects: Vec<ShareProject>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareOptions {
    /// Project folder names (under `User/Projects/`).
    pub projects: Vec<String>,
    pub include_factory: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShareProgress {
    pub done: u64,
    pub total: u64,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareSummary {
    pub zip: PathBuf,
    pub projects: Vec<String>,
    /// Files put in the zip besides the project folders.
    pub files: u32,
    /// Size of what went in (before compression).
    pub bytes: u64,
    /// Zip file size.
    pub zip_bytes: u64,
    /// Factory files the projects use, left out.
    pub factory_left_out: u32,
    pub missing: u32,
}

/// Audio is stored as it is (it barely compresses), the rest compressed.
const STORED_EXT: &[&str] = &["wav", "aif", "aiff", "flac"];

pub fn is_factory(path: &str) -> bool {
    path.split('/').next().is_some_and(|top| top.eq_ignore_ascii_case("Elektron"))
}

fn folder_bytes(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir).into_iter().filter_map(Result::ok).filter(|e| e.file_type().is_file()).filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
}

/// What a project uses, from its decoded content ([`project::check_files`] already ran: `exists` is set).
/// Each path once (case ignored, as on exFAT); `size` gives a file's size, `None` when it is not on the card.
fn files_of(info: &project::ProjectInfo, size: &dyn Fn(&str) -> Option<u64>) -> (Vec<ShareFile>, Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut files = Vec::new();
    let mut missing = Vec::new();
    let wanted = info
        .samples
        .iter()
        .map(|s| (s.path.as_str(), ShareKind::Sample))
        .chain(info.wavetables.iter().map(|w| (w.path.as_str(), ShareKind::Wavetable)))
        .chain(info.mappings.iter().filter_map(|m| m.loaded_from.as_deref()).map(|p| (p, ShareKind::MultiSample)));
    for (path, kind) in wanted {
        if path.is_empty() || !seen.insert(path.to_lowercase()) {
            continue;
        }
        match size(path) {
            Some(bytes) => files.push(ShareFile { path: path.to_string(), kind, bytes, factory: is_factory(path) }),
            // A multi-sample's source gone is not a loss: the project holds its mapping.
            None if kind != ShareKind::MultiSample => missing.push(path.to_string()),
            None => {}
        }
    }
    (files, missing)
}

fn share_project(dir: PathBuf, name: String, active: bool, info: Result<project::ProjectInfo, String>, size: &dyn Fn(&str) -> Option<u64>) -> ShareProject {
    let project_bytes = folder_bytes(&dir);
    match info {
        Ok(info) => {
            let (files, missing) = files_of(&info, size);
            ShareProject { dir, name, firmware: info.firmware.clone(), active, error: None, project_bytes, files, missing }
        }
        Err(e) => ShareProject { dir, name, firmware: None, active, error: Some(e), project_bytes, files: Vec::new(), missing: Vec::new() },
    }
}

/// Every project of the card with the files it uses, read through `cache` and the card's index. Read only.
pub fn plan_in(files: &crate::file_index::FileIndex, cache: &crate::read_cache::ReadCache) -> Result<SharePlan, String> {
    let root = backup::card_root(&files.root)?;
    let active = cache.active_project(&root, &mut |_, _| {});
    let size = |rel: &str| files.file(rel).map(|e| e.size);
    let projects = project::list_projects(&root)?
        .into_iter()
        .map(|dir| {
            let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let is_active = active.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&name));
            let info = cache.project(&dir, Some(files), &mut |_, _| {});
            share_project(dir, name, is_active, info, &size)
        })
        .collect();
    Ok(SharePlan { projects })
}

/// A file's mtime as a zip date (UTC; the format has no time zone), `None` out of its 1980-2107 range.
fn zip_time(t: Option<SystemTime>) -> Option<DateTime> {
    let secs = t?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = (yoe + era * 400 + if month <= 2 { 1 } else { 0 }) as u16;
    DateTime::from_date_and_time(year, month, day, (rem / 3600) as u8, (rem % 3600 / 60) as u8, (rem % 60) as u8).ok()
}

fn options_for(name: &str, size: u64, modified: Option<SystemTime>) -> SimpleFileOptions {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let method = if STORED_EXT.contains(&ext.as_str()) { CompressionMethod::Stored } else { CompressionMethod::Deflated };
    let o = SimpleFileOptions::default().compression_method(method).large_file(size >= 0xFFFF_FFFF);
    match zip_time(modified) {
        Some(t) => o.last_modified_time(t),
        None => o,
    }
}

fn readme(projects: &[String], factory: &[String], factory_included: bool, missing: &[String]) -> String {
    let mut s = String::new();
    s.push_str("Projects shared with Tontools\n\n");
    s.push_str(&format!("Projects: {}\n\n", projects.join(", ")));
    s.push_str(
        "To use them: copy everything in this zip to the root of the Tonverk's SD card (the folder that holds\n\
         Elektron and User), keeping the folders as they are, then open the projects on the Tonverk.\n\
         Projects find their samples by their path on the card: do not move or rename them.\n\
         A project or a file with the same name already on the card is replaced.\n",
    );
    if !factory.is_empty() && !factory_included {
        s.push_str("\nFiles of the factory library these projects use (not in this zip, they come with the Tonverk;\nan older firmware may not have all of them):\n");
        for f in factory {
            s.push_str(&format!("  {f}\n"));
        }
    }
    if !missing.is_empty() {
        s.push_str("\nFiles these projects use that were missing on the sender's card (not in this zip, silent):\n");
        for f in missing {
            s.push_str(&format!("  {f}\n"));
        }
    }
    s
}

/// Writes the zip of `options.projects` to `dest` (through a `.tontools-part` name, replaced at the end).
/// The projects are read again from the card, not from a cache. `cancel` is looked at between files.
pub fn run(card: &Path, options: &ShareOptions, dest: &Path, cancel: &AtomicBool, mut progress: impl FnMut(&ShareProgress)) -> Result<ShareSummary, String> {
    let root = backup::card_root(card)?;
    if options.projects.is_empty() {
        return Err("No project picked.".into());
    }
    let projects_dir = root.join("User/Projects");
    if dest.starts_with(&root) {
        return Err("Save the zip outside the card.".into());
    }
    // Every file once: card-relative path (as the first project holds it) → size, mtime.
    let mut extra: BTreeMap<String, (String, u64, Option<SystemTime>)> = BTreeMap::new();
    let mut factory_used: BTreeMap<String, String> = BTreeMap::new();
    let mut missing: BTreeMap<String, String> = BTreeMap::new();
    // Project folders: (folder name, files relative to it with size and mtime).
    let mut folders: Vec<(String, Vec<(String, u64, Option<SystemTime>)>)> = Vec::new();
    for name in &options.projects {
        let dir = projects_dir.join(name);
        if name.contains(['/', '\\']) || name == ".." || !dir.is_dir() {
            return Err(format!("{name}: no such project on the card."));
        }
        let info = project::inspect(&dir).map_err(|e| format!("{name}: {e}"))?;
        let size = |rel: &str| std::fs::metadata(root.join(rel)).ok().filter(|m| m.is_file()).map(|m| m.len());
        let (files, gone) = files_of(&info, &size);
        for f in files {
            if f.factory {
                factory_used.entry(f.path.to_lowercase()).or_insert_with(|| f.path.clone());
                if !options.include_factory {
                    continue;
                }
            }
            let modified = std::fs::metadata(root.join(&f.path)).ok().and_then(|m| m.modified().ok());
            extra.entry(f.path.to_lowercase()).or_insert((f.path.clone(), f.bytes, modified));
        }
        for g in gone {
            missing.entry(g.to_lowercase()).or_insert(g);
        }
        let mut own = Vec::new();
        for e in walkdir::WalkDir::new(&dir).sort_by_file_name().into_iter().filter_map(Result::ok) {
            if !e.file_type().is_file() || backup::is_junk(&e.file_name().to_string_lossy()) {
                continue;
            }
            let rel = e.path().strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/");
            let meta = e.metadata().map_err(|err| format!("{}: {err}", e.path().display()))?;
            own.push((rel, meta.len(), meta.modified().ok()));
        }
        folders.push((name.clone(), own));
    }

    let total: u64 = folders.iter().flat_map(|(_, f)| f.iter().map(|x| x.1)).sum::<u64>() + extra.values().map(|x| x.1).sum::<u64>();
    let part = dest.with_file_name(format!("{}.tontools-part", dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let result = (|| -> Result<(u64, u32), String> {
        let file = std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        let mut zip = ZipWriter::new(std::io::BufWriter::new(file));
        let mut done = 0u64;
        let mut add = |zip: &mut ZipWriter<_>, entry: &str, disk: &Path, size: u64, modified: Option<SystemTime>, done: &mut u64| -> Result<(), String> {
            if cancel.load(Ordering::SeqCst) {
                return Err("Cancelled.".into());
            }
            progress(&ShareProgress { done: *done, total, file: entry.to_string() });
            zip.start_file(entry, options_for(entry, size, modified)).map_err(|e| format!("{entry}: {e}"))?;
            let mut src = std::fs::File::open(disk).map_err(|e| format!("{}: {e}", disk.display()))?;
            std::io::copy(&mut src, zip).map_err(|e| format!("{entry}: {e}"))?;
            *done += size;
            Ok(())
        };
        for (name, own) in &folders {
            for (rel, size, modified) in own {
                add(&mut zip, &format!("User/Projects/{name}/{rel}"), &projects_dir.join(name).join(rel), *size, *modified, &mut done)?;
            }
        }
        for (path, size, modified) in extra.values() {
            add(&mut zip, path, &root.join(path), *size, *modified, &mut done)?;
        }
        let names: Vec<String> = folders.iter().map(|(n, _)| n.clone()).collect();
        let text = readme(&names, &factory_used.values().cloned().collect::<Vec<_>>(), options.include_factory, &missing.values().cloned().collect::<Vec<_>>());
        zip.start_file("README.txt", SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)).map_err(|e| e.to_string())?;
        zip.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        let mut out = zip.finish().map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
        out.get_ref().sync_all().map_err(|e| e.to_string())?;
        progress(&ShareProgress { done, total, file: String::new() });
        Ok((done, extra.len() as u32))
    })();
    let (bytes, files) = match result {
        Ok(r) => r,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    // Replacing an existing zip: the user agreed to it in the save dialog (Windows refuses a rename onto a file).
    if dest.exists() {
        std::fs::remove_file(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    std::fs::rename(&part, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(ShareSummary {
        zip: dest.to_path_buf(),
        projects: options.projects.clone(),
        files,
        bytes,
        zip_bytes: std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0),
        factory_left_out: if options.include_factory { 0 } else { factory_used.len() as u32 },
        missing: missing.len() as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn entries(zip: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut a = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
        (0..a.len())
            .map(|i| {
                let mut f = a.by_index(i).unwrap();
                let mut v = Vec::new();
                f.read_to_end(&mut v).unwrap();
                (f.name().unwrap().to_string(), v)
            })
            .collect()
    }

    #[test]
    fn plans_each_project_with_its_files() {
        let root = project::tests::synthetic_card("share-plan");
        project::tests::set_active_project(&root, "DEMO");
        let index = crate::file_index::build(&root, |_| {}).unwrap();
        let plan = plan_in(&index, &crate::read_cache::ReadCache::default()).unwrap();
        assert_eq!(plan.projects.len(), 1);
        let p = &plan.projects[0];
        assert_eq!(p.name, "DEMO");
        assert!(p.active && p.error.is_none());
        assert!(p.project_bytes > 0);
        let paths: Vec<(&str, ShareKind, bool)> = p.files.iter().map(|f| (f.path.as_str(), f.kind, f.factory)).collect();
        assert_eq!(
            paths,
            vec![
                ("User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav", ShareKind::Sample, false),
                ("User/Multi-sampled Instruments/Demo/Demo_D4_v127.wav", ShareKind::Sample, false),
                ("Elektron/Lib/kick.wav", ShareKind::Sample, true),
                ("User/Multi-sampled Instruments/Demo/Demo.elmulti", ShareKind::MultiSample, false),
            ]
        );
        assert_eq!(p.files[0].bytes, 4);
        assert_eq!(p.missing, vec!["User/Single Samples/gone.wav"]);
    }

    #[test]
    fn zips_the_project_and_its_files_as_on_the_card() {
        let root = project::tests::synthetic_card("share-run");
        let out = std::env::temp_dir().join(format!("tontools-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(root.join("User/Projects/DEMO/.DS_Store"), "junk").unwrap();
        let dest = out.join("demo.zip");
        let opts = ShareOptions { projects: vec!["DEMO".into()], include_factory: false };
        let mut last = None;
        let s = run(&root, &opts, &dest, &AtomicBool::new(false), |p| last = Some(p.clone())).unwrap();
        let z = entries(&dest);
        let names: Vec<&str> = z.keys().map(|k| k.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "README.txt",
                "User/Multi-sampled Instruments/Demo/Demo.elmulti",
                "User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav",
                "User/Multi-sampled Instruments/Demo/Demo_D4_v127.wav",
                "User/Projects/DEMO/000008.log",
                "User/Projects/DEMO/000009.sst",
                "User/Projects/DEMO/CURRENT",
                "User/Projects/DEMO/IDENTITY",
                "User/Projects/DEMO/MANIFEST-000005",
            ],
            "factory and junk left out"
        );
        assert_eq!(z["User/Multi-sampled Instruments/Demo/Demo_C4_v127.wav"], b"xxxx");
        assert_eq!(z["User/Projects/DEMO/000009.sst"], std::fs::read(root.join("User/Projects/DEMO/000009.sst")).unwrap());
        let readme = String::from_utf8(z["README.txt"].clone()).unwrap();
        assert!(readme.contains("Elektron/Lib/kick.wav") && readme.contains("User/Single Samples/gone.wav"), "{readme}");
        assert_eq!((s.files, s.factory_left_out, s.missing), (3, 1, 1));
        let last = last.unwrap();
        assert_eq!(last.done, last.total);
        assert!(!out.join("demo.zip.tontools-part").exists());

        // With the factory files, and over the zip made before.
        let opts = ShareOptions { projects: vec!["DEMO".into()], include_factory: true };
        let s = run(&root, &opts, &dest, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(entries(&dest).contains_key("Elektron/Lib/kick.wav"));
        assert_eq!((s.files, s.factory_left_out), (4, 0));
    }

    #[test]
    fn refuses_bad_requests_and_leaves_nothing_on_cancel() {
        let root = project::tests::synthetic_card("share-refuse");
        let out = std::env::temp_dir().join(format!("tontools-share-refuse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let dest = out.join("x.zip");
        let none = AtomicBool::new(false);
        let opts = |p: &str| ShareOptions { projects: vec![p.into()], include_factory: false };
        assert!(run(&root, &ShareOptions { projects: vec![], include_factory: false }, &dest, &none, |_| {}).is_err());
        assert!(run(&root, &opts("NOPE"), &dest, &none, |_| {}).is_err());
        assert!(run(&root, &opts("../Projects"), &dest, &none, |_| {}).is_err());
        assert!(run(&root, &opts("DEMO"), &root.join("User/x.zip"), &none, |_| {}).is_err(), "not onto the card");
        let e = run(&root, &opts("DEMO"), &dest, &AtomicBool::new(true), |_| {}).unwrap_err();
        assert_eq!(e, "Cancelled.");
        assert!(std::fs::read_dir(&out).unwrap().next().is_none(), "nothing left behind");
    }

    #[test]
    fn zip_dates_are_civil_dates() {
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_765_103_400); // 2025-12-07 10:30:00 UTC
        let d = zip_time(Some(t)).unwrap();
        assert_eq!((d.year(), d.month(), d.day(), d.hour(), d.minute()), (2025, 12, 7, 10, 30));
        assert!(zip_time(Some(SystemTime::UNIX_EPOCH)).is_none(), "before 1980");
    }
}
