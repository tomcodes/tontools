//! SD card backup: mirror the whole Tonverk SD card (`User/`, `Elektron/`, `.system/`…) into one
//! folder on disk. No history: the same destination is reused, only new or modified files are
//! copied, nothing is deleted from the mirror unless the user asks for it.

//!
//! A file is "unchanged" when its size matches and its modification time is within
//! `MTIME_TOLERANCE` (exFAT stores modification times with a 2 s granularity).

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

pub const MTIME_TOLERANCE: Duration = Duration::from_secs(2);

/// Names skipped on both sides (OS metadata junk).
const JUNK: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini", ".Spotlight-V100", ".Trashes", ".fseventsd"];

pub fn is_junk(name: &str) -> bool {
    JUNK.contains(&name) || name.starts_with("._")
}

/// Folders the OS keeps at the root of a volume, never part of the card's contents.
const SKIPPED_AT_ROOT: &[&str] = &["System Volume Information", "$RECYCLE.BIN", "LOST.DIR"];

/// A mounted volume that looks like a Tonverk SD card (has `Elektron/` and `User/` at its root).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SdCard {
    pub root: PathBuf,
    pub label: String,
}

pub fn looks_like_sd_card(root: &Path) -> bool {
    root.join("Elektron").is_dir() && root.join("User").is_dir()
}

/// The root of the Tonverk SD card at `path`, the folder every card tool works from: the device
/// stores its paths relative to it (`User/…`, `Elektron/…`, `/mnt/sdcard/…`). The card's `User`
/// folder is accepted too and resolved to the root, so a path saved by an older version still works.
pub fn card_root(path: &Path) -> Result<PathBuf, String> {
    if !path.is_dir() {
        return Err(format!("folder not found: {}", path.display()));
    }
    if looks_like_sd_card(path) {
        return Ok(path.to_path_buf());
    }
    match path.parent() {
        Some(parent) if path.file_name().map(|n| n == "User").unwrap_or(false) && looks_like_sd_card(parent) => Ok(parent.to_path_buf()),
        _ => Err(format!("{} is not a Tonverk SD card (expected a folder holding Elektron and User)", path.display())),
    }
}

/// Whether `path` sits on a volume mounted read-only: an SD card with its lock switch on, or a disk the
/// OS mounted read-only (e.g. NTFS on Linux after an unclean Windows shutdown). Read from the mount
/// table (`ST_RDONLY` on Linux and macOS, `FILE_READ_ONLY_VOLUME` on Windows); false when no mounted
/// volume holds `path`.
pub fn is_read_only(path: &Path) -> bool {
    on_volume_of(path, |d| d.is_read_only()).unwrap_or(false)
}

/// Free space on the volume holding `path`, `None` when no mounted volume holds it.
pub fn available_space(path: &Path) -> Option<u64> {
    on_volume_of(path, |d| d.available_space())
}

/// Reads one property of the mounted volume holding `path` (the deepest mount point containing it).
fn on_volume_of<T>(path: &Path, read: impl Fn(&sysinfo::Disk) -> T) -> Option<T> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks.iter().filter(|d| path.starts_with(d.mount_point())).max_by_key(|d| d.mount_point().as_os_str().len()).map(read)
}

/// Refuses up front a write to a read-only volume, with a message that says how to fix it.
pub fn require_writable(path: &Path) -> Result<(), String> {
    if is_read_only(path) {
        Err(format!(
            "{} is on a read-only volume, nothing can be written there. Unlock the SD card (the switch on its side) or remount the disk read-write, then try again.",
            path.display()
        ))
    } else {
        Ok(())
    }
}

/// Scans the mounted volumes for Tonverk SD cards.
pub fn detect_sd_cards() -> Vec<SdCard> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut cards: Vec<SdCard> = disks
        .iter()
        .map(|d| (d.mount_point().to_path_buf(), d.name().to_string_lossy().to_string()))
        .filter(|(root, _)| looks_like_sd_card(root))
        .map(|(root, name)| SdCard {
            label: if name.is_empty() { root.display().to_string() } else { name },
            root,
        })
        .collect();
    cards.sort_by(|a, b| a.root.cmp(&b.root));
    cards.dedup_by(|a, b| a.root == b.root);
    cards
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Path relative to the source root.
    pub rel: PathBuf,
    pub size: u64,
    /// A file to copy that replaces an older copy in the backup (false: new in the backup).
    #[serde(default)]
    pub modified: bool,
}

/// What a backup run would do, computed before copying anything.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BackupScan {
    pub to_copy: Vec<FileEntry>,
    pub unchanged_files: u64,
    pub unchanged_bytes: u64,
    pub to_copy_bytes: u64,
    /// Files present in the mirror but not on the card. Only deleted when the user asks for it
    /// (`delete_extras` in [`run`]).
    pub extra: Vec<FileEntry>,
    pub extra_bytes: u64,
    /// Databases on the card (projects, the device's working copy) that lost files, the device having
    /// been switched off while it saved. When the backup holds the folder, it is left as it is: none
    /// of its files is replaced or deleted, so a whole copy is never lost to a broken one.
    #[serde(default)]
    pub damaged: Vec<DamagedDatabase>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DamagedDatabase {
    /// The database folder, relative to the card root.
    pub rel: PathBuf,
    /// What is missing ("MANIFEST-000058 is missing").
    pub reason: String,
    /// The backup holds this folder, left untouched.
    pub kept: bool,
    /// The folder kept in the backup is a whole database.
    pub backup_whole: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackupProgress {
    pub done_files: u64,
    pub total_files: u64,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub current: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackupSummary {
    pub source: PathBuf,
    pub dest: PathBuf,
    pub copied_files: u64,
    pub copied_bytes: u64,
    pub unchanged_files: u64,
    /// Files only in the mirror that were left in place.
    pub extra_files: u64,
    /// Files only in the mirror that were deleted on request.
    pub deleted_files: u64,
    pub cancelled: bool,
    pub errors: Vec<String>,
}

fn mtime(meta: &fs::Metadata) -> Option<SystemTime> {
    meta.modified().ok()
}

fn same_mtime(a: Option<SystemTime>, b: Option<SystemTime>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let diff = a.duration_since(b).or_else(|e| Ok::<_, ()>(e.duration())).unwrap();
            diff <= MTIME_TOLERANCE
        }
        _ => false,
    }
}

fn walk_files(root: &Path) -> impl Iterator<Item = walkdir::DirEntry> {
    WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let name = e.file_name().to_str().unwrap_or("");
            !(is_junk(name) || (e.depth() == 1 && SKIPPED_AT_ROOT.contains(&name)))
        })
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
}

/// Where a scan stands: "Finding files on the card" (`done` = files found, `total` 0 as it is
/// unknown yet), "Comparing with the backup" (`done` of `total`), then "Looking for files gone from
/// the card" (`done` = files of the backup checked, `total` 0).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanProgress {
    pub phase: String,
    pub done: u64,
    pub total: u64,
}

/// Time between two progress reports of a scan.
const SCAN_PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// Compares the whole `card` with its mirror in `dest`. Paths are relative to the card root.
pub fn scan(card: &Path, dest: &Path) -> Result<BackupScan, String> {
    scan_with_progress(card, dest, |_| {})
}

/// [`scan`], reporting about every [`SCAN_PROGRESS_EVERY`]: the walk of the card (folder reads
/// only), then the comparison (one `stat` per file on each side, the slow part), then the walk of
/// the backup for files gone from the card.
pub fn scan_with_progress(card: &Path, dest: &Path, mut on_progress: impl FnMut(&ScanProgress)) -> Result<BackupScan, String> {
    let source = card_root(card)?;
    let index = crate::file_index::build(&source, |n| on_progress(&ScanProgress { phase: FINDING.into(), done: n, total: 0 }))?;
    scan_in(&index, dest, on_progress)
}

const FINDING: &str = "Finding files on the card";

/// [`scan_with_progress`] from a fresh index of the card (the app walks it through its shared
/// index, so the other tools see the card as the backup found it). Every file is still read
/// (`stat`) here, on both sides: a backup never trusts a listing made earlier.
pub fn scan_in(index: &crate::file_index::FileIndex, dest: &Path, mut on_progress: impl FnMut(&ScanProgress)) -> Result<BackupScan, String> {
    let source = &card_root(&index.root)?;
    let mut last = std::time::Instant::now();
    let mut report = |phase: &str, done: u64, total: u64, force: bool| {
        if force || last.elapsed() >= SCAN_PROGRESS_EVERY {
            last = std::time::Instant::now();
            on_progress(&ScanProgress { phase: phase.into(), done, total });
        }
    };
    const COMPARING: &str = "Comparing with the backup";
    const GONE: &str = "Looking for files gone from the card";
    let found: Vec<PathBuf> = index
        .files()
        .filter(|e| !SKIPPED_AT_ROOT.contains(&e.rel.split('/').next().unwrap_or("")))
        .map(|e| source.join(e.rel_path()))
        .collect();
    let total = found.len() as u64;
    let mut out = BackupScan::default();
    for path in &found {
        let dir = match path.parent() {
            Some(dir) if path.file_name().is_some_and(|n| n == "CURRENT") => dir,
            _ => continue,
        };
        if let Some(reason) = crate::sst::incomplete(dir) {
            let rel = dir.strip_prefix(source).unwrap().to_path_buf();
            let copy = dest.join(&rel);
            let kept = copy.is_dir();
            let backup_whole = copy.join("CURRENT").is_file() && crate::sst::incomplete(&copy).is_none();
            out.damaged.push(DamagedDatabase { rel, reason, kept, backup_whole });
        }
    }
    out.damaged.sort_by(|a, b| a.rel.cmp(&b.rel));
    let protected = |rel: &Path| out.damaged.iter().any(|d| d.kept && rel.starts_with(&d.rel));
    let protected_any = |rel: &Path, damaged: &[DamagedDatabase]| damaged.iter().any(|d| rel.starts_with(&d.rel));
    let mut to_copy = Vec::new();
    for (i, path) in found.iter().enumerate() {
        report(COMPARING, i as u64, total, i == 0);
        let rel = path.strip_prefix(source).unwrap().to_path_buf();
        if protected(&rel) {
            continue;
        }
        let src_meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let size = src_meta.len();
        let (exists, unchanged) = match fs::metadata(dest.join(&rel)) {
            Ok(dst_meta) => (true, dst_meta.len() == size && same_mtime(mtime(&src_meta), mtime(&dst_meta))),
            Err(_) => (false, false),
        };
        if unchanged {
            out.unchanged_files += 1;
            out.unchanged_bytes += size;
        } else {
            out.to_copy_bytes += size;
            to_copy.push(FileEntry { rel, size, modified: exists });
        }
    }
    out.to_copy = to_copy;
    report(COMPARING, total, total, true);
    if dest.is_dir() {
        report(GONE, 0, 0, true);
        for (i, e) in walk_files(dest).enumerate() {
            report(GONE, i as u64 + 1, 0, false);
            let rel = e.path().strip_prefix(dest).unwrap().to_path_buf();
            if !source.join(&rel).exists() && !protected_any(&rel, &out.damaged) {
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                out.extra_bytes += size;
                out.extra.push(FileEntry { rel, size, modified: false });
            }
        }
        out.extra.sort_by(|a, b| a.rel.cmp(&b.rel));
    }
    Ok(out)
}

/// Bytes copied between two progress reports inside one file.
const PROGRESS_CHUNK: u64 = 4 * 1024 * 1024;

/// Copies one file and gives the copy the source's modification time, so the next scan sees it
/// as unchanged. Copies to a temporary name first so an interrupted copy never leaves a
/// truncated file under the final name. `on_bytes` is called with the number of bytes written
/// so far, about every [`PROGRESS_CHUNK`] bytes, so large files show progress too.
fn copy_one(src: &Path, dst: &Path, on_bytes: &mut dyn FnMut(u64)) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let tmp = dst.with_extension(match dst.extension() {
        Some(ext) => format!("{}.tontools-part", ext.to_string_lossy()),
        None => "tontools-part".to_string(),
    });
    let result = (|| -> Result<(), String> {
        let copy_err = |e: std::io::Error| format!("cannot copy {}: {e}", src.display());
        let mut reader = fs::File::open(src).map_err(copy_err)?;
        let mut writer = fs::File::create(&tmp).map_err(copy_err)?;
        let mut buf = vec![0u8; 1024 * 1024];
        let mut written = 0u64;
        let mut last_report = 0u64;
        loop {
            let n = reader.read(&mut buf).map_err(copy_err)?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n]).map_err(copy_err)?;
            written += n as u64;
            if written - last_report >= PROGRESS_CHUNK {
                last_report = written;
                on_bytes(written);
            }
        }
        if let Some(t) = fs::metadata(src).ok().and_then(|m| mtime(&m)) {
            let _ = writer.set_modified(t);
        }
        drop(writer);
        fs::rename(&tmp, dst).map_err(|e| format!("cannot finalize {}: {e}", dst.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Removes directories under `dest` left empty after deletions (deepest first), never `dest` itself.
fn prune_empty_dirs(dest: &Path) {
    let mut dirs: Vec<PathBuf> = WalkDir::new(dest)
        .min_depth(1)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_dir())
        .map(|e| e.into_path())
        .collect();
    dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in dirs {
        let _ = fs::remove_dir(&d); // fails harmlessly when not empty
    }
}

/// Runs the backup. `cancel` is polled between files. Per-file errors are collected, not fatal.
/// With `delete_extras`, files listed in `scan_result.extra` are removed from the mirror after the
/// copy (skipped if the run was cancelled).
pub fn run(
    card: &Path,
    dest: &Path,
    scan_result: &BackupScan,
    delete_extras: bool,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(&BackupProgress),
) -> Result<BackupSummary, String> {
    let source = &card_root(card)?;
    require_writable(dest)?;
    if dest.starts_with(source) || source.starts_with(dest) {
        return Err("the backup folder must not be on the card, nor hold the card".into());
    }
    fs::create_dir_all(dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;

    let total_files = scan_result.to_copy.len() as u64;
    let total_bytes = scan_result.to_copy_bytes;
    let mut summary = BackupSummary {
        source: source.to_path_buf(),
        dest: dest.to_path_buf(),
        copied_files: 0,
        copied_bytes: 0,
        unchanged_files: scan_result.unchanged_files,
        extra_files: scan_result.extra.len() as u64,
        deleted_files: 0,
        cancelled: false,
        errors: Vec::new(),
    };
    let mut done_bytes = 0u64;
    for (i, entry) in scan_result.to_copy.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }
        on_progress(&BackupProgress {
            done_files: i as u64,
            total_files,
            done_bytes,
            total_bytes,
            current: entry.rel.clone(),
        });
        let mut on_bytes = |in_file: u64| {
            on_progress(&BackupProgress {
                done_files: i as u64,
                total_files,
                done_bytes: done_bytes + in_file.min(entry.size),
                total_bytes,
                current: entry.rel.clone(),
            })
        };
        match copy_one(&source.join(&entry.rel), &dest.join(&entry.rel), &mut on_bytes) {
            Ok(()) => {
                summary.copied_files += 1;
                summary.copied_bytes += entry.size;
            }
            Err(e) => summary.errors.push(e),
        }
        done_bytes += entry.size;
    }
    if delete_extras && !summary.cancelled {
        for entry in &scan_result.extra {
            let path = dest.join(&entry.rel);
            match fs::remove_file(&path) {
                Ok(()) => {
                    summary.deleted_files += 1;
                    summary.extra_files -= 1;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => summary.extra_files -= 1,
                Err(e) => summary.errors.push(format!("cannot delete {}: {e}", path.display())),
            }
        }
        prune_empty_dirs(dest);
    }
    on_progress(&BackupProgress {
        done_files: summary.copied_files + summary.errors.len() as u64,
        total_files,
        done_bytes,
        total_bytes,
        current: PathBuf::new(),
    });
    Ok(summary)
}

/// Last backup folder, kept in `<app config dir>/backup.json`. The source is the app's card
/// (see [`load_card`]); a `source` left by older versions is ignored here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BackupSettings {
    pub dest: Option<PathBuf>,
}

pub const SETTINGS_FILE: &str = "backup.json";

pub fn load_settings(dir: &Path) -> BackupSettings {
    fs::read_to_string(dir.join(SETTINGS_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_settings(dir: &Path, settings: &BackupSettings) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = dir.join(SETTINGS_FILE);
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The card every card tool works on, kept in `<app config dir>/card.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CardSettings {
    pub root: Option<PathBuf>,
}

pub const CARD_FILE: &str = "card.json";

/// The saved card, when it is still a card (mounted, or a copy still on disk). Until `card.json`
/// exists, the card is taken from the `source` older versions saved in `backup.json`.
pub fn load_card(dir: &Path) -> Option<PathBuf> {
    let saved = match fs::read_to_string(dir.join(CARD_FILE)) {
        Ok(text) => serde_json::from_str::<CardSettings>(&text).ok()?.root,
        Err(_) => fs::read_to_string(dir.join(SETTINGS_FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("source")?.as_str().map(PathBuf::from)),
    };
    card_root(&saved?).ok()
}

pub fn save_card(dir: &Path, root: Option<&Path>) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = dir.join(CARD_FILE);
    let text = serde_json::to_string_pretty(&CardSettings { root: root.map(Path::to_path_buf) }).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Shared cancel flag, managed by Tauri.
#[derive(Clone, Default)]
pub struct BackupControl {
    pub cancel: Arc<AtomicBool>,
    pub running: Arc<AtomicBool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-backup-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// A fake SD card root with the Tonverk layout; returns its `User` folder.
    fn card(name: &str) -> (PathBuf, PathBuf) {
        let d = tmp(name);
        fs::create_dir_all(d.join("Elektron")).unwrap();
        fs::create_dir_all(d.join("User")).unwrap();
        let user = d.join("User");
        (d, user)
    }

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn a_temp_folder_is_writable() {
        let d = tmp("writable");
        assert!(!is_read_only(&d));
        assert!(require_writable(&d).is_ok());
    }

    #[test]
    fn detects_card_layout() {
        let d = tmp("layout");
        assert!(!looks_like_sd_card(&d));
        fs::create_dir_all(d.join("Elektron")).unwrap();
        fs::create_dir_all(d.join("User")).unwrap();
        assert!(looks_like_sd_card(&d));
    }

    #[test]
    fn only_accepts_a_card_root_or_its_user_folder() {
        let (root, user) = card("userdir");
        assert_eq!(card_root(&root).unwrap(), root);
        assert_eq!(card_root(&user).unwrap(), root, "the User folder resolves to the root");
        fs::create_dir_all(user.join("Projects")).unwrap();
        assert!(card_root(&user.join("Projects")).is_err(), "subfolder is refused");
        let lone = tmp("lone").join("User");
        fs::create_dir_all(&lone).unwrap();
        assert!(card_root(&lone).is_err(), "a User folder outside a card layout is refused");
        assert!(scan(&lone, &tmp("x")).is_err());
        assert!(card_root(&root.join("missing")).is_err());
    }

    #[test]
    fn backs_up_the_whole_card() {
        let (root, user) = card("fromroot");
        let dst = tmp("fromroot-dest");
        write(&user.join("Projects/A/CURRENT"), "MANIFEST-000001");
        write(&user.join("Projects/A/MANIFEST-000001"), "");
        write(&root.join("Elektron/factory.wav"), "factory");
        write(&root.join(".system/active_project/CURRENT"), "MANIFEST-000001");
        write(&root.join(".system/active_project/MANIFEST-000001"), "");
        write(&root.join("System Volume Information/IndexerVolumeGuid"), "os");
        let s = scan(&root, &dst).unwrap();
        run(&root, &dst, &s, false, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(dst.join("User/Projects/A/CURRENT").is_file());
        assert!(dst.join("Elektron/factory.wav").is_file());
        assert!(dst.join(".system/active_project/CURRENT").is_file());
        assert!(!dst.join("System Volume Information").exists(), "OS folders at the root are left out");
        let again = scan(&user, &dst).unwrap();
        assert_eq!((again.to_copy.len(), again.unchanged_files), (0, 5), "the User folder resolves to the same card");
    }

    #[test]
    fn never_replaces_a_whole_backup_of_a_project_that_lost_files_on_the_card() {
        let (root, user) = card("damaged");
        let dst = tmp("damaged-dest");
        let proj = user.join("Projects/P");
        write(&proj.join("CURRENT"), "MANIFEST-000049\n");
        write(&proj.join("MANIFEST-000049"), "");
        write(&proj.join("000054.sst"), "table");
        write(&proj.join("LOG"), "log v1");
        run(&root, &dst, &scan(&root, &dst).unwrap(), true, &AtomicBool::new(false), |_| {}).unwrap();

        // Switched off while saving: old files deleted, the new MANIFEST never written.
        fs::remove_file(proj.join("MANIFEST-000049")).unwrap();
        fs::remove_file(proj.join("000054.sst")).unwrap();
        write(&proj.join("CURRENT"), "MANIFEST-000058\n");
        write(&proj.join("LOG"), "log v2, longer");
        let s = scan(&root, &dst).unwrap();
        assert_eq!(s.damaged.len(), 1, "{:?}", s.damaged);
        let p = &s.damaged[0];
        assert_eq!((p.rel.as_path(), p.reason.as_str(), p.kept, p.backup_whole), (Path::new("User/Projects/P"), "MANIFEST-000058 is missing", true, true));
        assert!(s.to_copy.is_empty(), "nothing of it replaced: {:?}", s.to_copy);
        assert!(s.extra.is_empty(), "nothing of it deleted: {:?}", s.extra);
        run(&root, &dst, &s, true, &AtomicBool::new(false), |_| {}).unwrap();
        let copy = dst.join("User/Projects/P");
        assert_eq!(fs::read_to_string(copy.join("CURRENT")).unwrap(), "MANIFEST-000049\n");
        assert!(copy.join("000054.sst").is_file() && copy.join("MANIFEST-000049").is_file());
        assert_eq!(fs::read_to_string(copy.join("LOG")).unwrap(), "log v1");

        // Without a copy in the backup, the damaged folder is mirrored as it is (nothing to protect).
        let fresh = tmp("damaged-fresh");
        let s2 = scan(&root, &fresh).unwrap();
        assert_eq!((s2.damaged[0].kept, s2.damaged[0].backup_whole), (false, false));
        assert_eq!(s2.to_copy.len(), 2);
    }

    #[test]
    fn mirrors_then_skips_unchanged_and_never_deletes() {
        let (d, src) = card("mirror");
        let dst = tmp("mirror-dest");
        write(&src.join("Projects/one.sst"), "project");
        write(&src.join("Multi-sampled Instruments/Pad/Pad.elmulti"), "mapping");
        write(&src.join("Multi-sampled Instruments/Pad/Pad_C4_v127.wav"), "wav-data");
        write(&src.join(".DS_Store"), "junk");
        write(&src.join("Projects/._one.sst"), "junk");

        let mut phases: Vec<(String, u64, u64)> = Vec::new();
        let s = scan_with_progress(&src, &dst, |p| phases.push((p.phase.clone(), p.done, p.total))).unwrap();
        assert_eq!(phases.first().unwrap(), &("Finding files on the card".to_string(), 0, 0));
        assert!(phases.contains(&("Comparing with the backup".to_string(), 3, 3)));
        assert_eq!(phases.last().unwrap(), &("Looking for files gone from the card".to_string(), 0, 0), "empty backup folder");
        assert_eq!(s.to_copy.len(), 3, "junk files are skipped");
        assert_eq!(s.unchanged_files, 0);

        let cancel = AtomicBool::new(false);
        let mut events = 0;
        let sum = run(&src, &dst, &s, false, &cancel, |_| events += 1).unwrap();
        assert_eq!(sum.copied_files, 3);
        assert!(sum.errors.is_empty());
        assert_eq!(events, 4);
        assert_eq!(fs::read_to_string(dst.join("User/Projects/one.sst")).unwrap(), "project");
        assert!(!dst.join("User/.DS_Store").exists());

        // Second pass: nothing to do.
        let s2 = scan(&src, &dst).unwrap();
        assert!(s2.to_copy.is_empty(), "{:?}", s2.to_copy);
        assert_eq!(s2.unchanged_files, 3);

        // Modify one file, delete another on the card: one copy, one extra reported, nothing deleted
        // unless asked.
        write(&src.join("Projects/one.sst"), "project-v2");
        fs::remove_file(src.join("Multi-sampled Instruments/Pad/Pad.elmulti")).unwrap();
        let s3 = scan(&src, &dst).unwrap();
        assert_eq!(s3.to_copy.len(), 1);
        assert!(s3.to_copy[0].modified, "replaces the older copy");
        assert!(s.to_copy.iter().all(|f| !f.modified), "first run: everything is new");
        assert_eq!(s3.extra.len(), 1);
        assert_eq!(s3.extra[0].rel, PathBuf::from("User/Multi-sampled Instruments/Pad/Pad.elmulti"));
        let sum3 = run(&src, &dst, &s3, false, &cancel, |_| {}).unwrap();
        assert_eq!(fs::read_to_string(dst.join("User/Projects/one.sst")).unwrap(), "project-v2");
        assert!(dst.join("User/Multi-sampled Instruments/Pad/Pad.elmulti").exists());
        assert_eq!((sum3.extra_files, sum3.deleted_files), (1, 0));

        // Same again with deletion requested: the extra goes, the folder stays because the WAV is still there.
        let s4 = scan(&src, &dst).unwrap();
        let sum4 = run(&src, &dst, &s4, true, &cancel, |_| {}).unwrap();
        assert_eq!((sum4.extra_files, sum4.deleted_files), (0, 1));
        assert!(!dst.join("User/Multi-sampled Instruments/Pad/Pad.elmulti").exists());
        assert!(dst.join("User/Multi-sampled Instruments/Pad/Pad_C4_v127.wav").exists());

        // Remove the whole instrument on the card: its folder disappears from the mirror too.
        fs::remove_dir_all(src.join("Multi-sampled Instruments")).unwrap();
        let s5 = scan(&src, &dst).unwrap();
        run(&src, &dst, &s5, true, &cancel, |_| {}).unwrap();
        assert!(!dst.join("User/Multi-sampled Instruments").exists());
        assert!(dst.join("User/Projects/one.sst").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn cancel_stops_between_files() {
        let (d, src) = card("cancel");
        let dst = tmp("cancel-dest");
        for i in 0..5 {
            write(&src.join(format!("f{i}.wav")), "x");
        }
        let s = scan(&src, &dst).unwrap();
        let cancel = AtomicBool::new(false);
        let sum = run(&src, &dst, &s, false, &cancel, |p| {
            if p.done_files == 2 {
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .unwrap();
        assert!(sum.cancelled);
        assert_eq!(sum.copied_files, 3);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn settings_round_trip_and_default_when_missing() {
        let d = tmp("settings");
        assert_eq!(load_settings(&d), BackupSettings::default());
        let s = BackupSettings { dest: Some(PathBuf::from("/home/me/Tonverk")) };
        save_settings(&d, &s).unwrap();
        assert_eq!(load_settings(&d), s);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn card_is_saved_and_taken_from_older_backup_settings() {
        let d = tmp("card-settings");
        let (root, user) = card("card-settings-card");
        assert_eq!(load_card(&d), None);
        let old = serde_json::json!({ "source": user, "dest": "/home/me/Tonverk" });
        fs::write(d.join(SETTINGS_FILE), old.to_string()).unwrap();
        assert_eq!(load_card(&d), Some(root.clone()), "the User folder an older version saved, resolved to the root");
        assert_eq!(load_settings(&d).dest, Some(PathBuf::from("/home/me/Tonverk")));
        save_card(&d, None).unwrap();
        assert_eq!(load_card(&d), None, "card.json wins once written, even empty");
        save_card(&d, Some(&root)).unwrap();
        assert_eq!(load_card(&d), Some(root.clone()));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(load_card(&d), None, "a card that is gone is not returned");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_nested_folders() {
        let (d, src) = card("nested");
        let s = BackupScan::default();
        assert!(run(&src, &src.join("backup"), &s, false, &AtomicBool::new(false), |_| {}).is_err());
        assert!(run(&src, &d, &s, false, &AtomicBool::new(false), |_| {}).is_err());
    }
}
