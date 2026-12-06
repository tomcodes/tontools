//! What Tontools reads from the card's files, kept between tools: the projects (their RocksDB
//! database is most of the time a card check takes), the device's working copy (to name the active
//! project), `.elmulti` files, presets and WAV headers. Health Check, Samples' used flags, Convert
//! to 48 kHz, Relink and the Project Inspector read through it, so a project is read once.
//!
//! Every entry carries the stamp of what it was read from and is read again when the stamp
//! changed: a project or a database by its folder's files (name, size, modification time, listed
//! each time, a few dozen `stat`s), a single file by the size and modification time the shared
//! index gives ([`crate::file_index`]). What depends on the rest of the card (does a sample still
//! exist) is checked again on every use ([`project::check_files`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

use crate::elmulti::{self, ElMulti};
use crate::file_index::{FileIndex, IndexEntry};
use crate::project::{self, ProjectInfo};
use crate::{tvpst, wav};

/// A folder's files: name, size, modification time, sorted by name.
type FolderStamp = Vec<(String, u64, Option<SystemTime>)>;

/// A file's size and modification time.
type FileStamp = (u64, Option<SystemTime>);

fn folder_stamp(dir: &Path) -> FolderStamp {
    let mut out: FolderStamp = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| {
                    let meta = e.metadata().ok();
                    (e.file_name().to_string_lossy().into_owned(), meta.as_ref().map(|m| m.len()).unwrap_or(0), meta.and_then(|m| m.modified().ok()))
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn file_stamp(e: &IndexEntry) -> FileStamp {
    (e.size, e.modified)
}

/// One kind of entry: path → (stamp, value), and whether one was read since the last save.
struct Kept<S, T>(Mutex<HashMap<PathBuf, (S, T)>>, AtomicBool);

impl<S, T> Default for Kept<S, T> {
    fn default() -> Self {
        Kept(Mutex::new(HashMap::new()), AtomicBool::new(false))
    }
}

impl<S: Clone, T: Clone> Kept<S, T> {
    fn all(&self) -> Vec<(PathBuf, S, T)> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(p, (s, v))| (p.clone(), s.clone(), v.clone())).collect()
    }

    fn extend(&self, saved: Vec<(PathBuf, S, T)>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).extend(saved.into_iter().map(|(p, s, v)| (p, (s, v))));
    }

    /// Drops what `keep` refuses; true when something was dropped.
    fn retain(&self, keep: &dyn Fn(&Path) -> bool) -> bool {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let before = map.len();
        map.retain(|p, _| keep(p));
        map.len() != before
    }
}

impl<S: PartialEq, T: Clone> Kept<S, T> {
    /// The value kept for `path` when its stamp is still `stamp`, else `read()` kept in its place.
    /// Read without the lock: two tools can read different files at once.
    fn get(&self, path: &Path, stamp: S, read: impl FnOnce() -> T) -> T {
        if let Some((s, v)) = self.0.lock().unwrap_or_else(|e| e.into_inner()).get(path) {
            if *s == stamp {
                return v.clone();
            }
        }
        let v = read();
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), (stamp, v.clone()));
        self.1.store(true, Ordering::SeqCst);
        v
    }
}

/// The reads of the session (managed state).
#[derive(Default)]
pub struct ReadCache {
    projects: Kept<FolderStamp, Result<ProjectInfo, String>>,
    active: Kept<FolderStamp, Option<String>>,
    elmultis: Kept<FileStamp, Result<ElMulti, String>>,
    presets: Kept<FileStamp, Result<Vec<String>, String>>,
    wavs: Kept<FileStamp, Result<wav::WavFormat, String>>,
    /// Where the projects and the working copy are saved for the next launch
    /// (`<app cache dir>/projects.json`); none in tests.
    file: Mutex<Option<PathBuf>>,
}

/// What is saved for the next launch: everything read (the projects are most of a first check).
/// Read back only by the same version of Tontools.
#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    version: String,
    projects: Vec<(PathBuf, FolderStamp, Result<ProjectInfo, String>)>,
    active: Vec<(PathBuf, FolderStamp, Option<String>)>,
    elmultis: Vec<(PathBuf, FileStamp, Result<ElMulti, String>)>,
    presets: Vec<(PathBuf, FileStamp, Result<Vec<String>, String>)>,
    wavs: Vec<(PathBuf, FileStamp, Result<wav::WavFormat, String>)>,
}

const VERSION: &str = env!("CARGO_PKG_VERSION");

impl ReadCache {
    /// Takes back what an earlier launch saved at `path` (nothing when it is missing, unreadable or
    /// from another version: each entry is still checked against its stamp before use) and saves
    /// there from now on ([`save`](Self::save)).
    pub fn use_file(&self, path: PathBuf) {
        if let Some(saved) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Saved>(&b).ok()).filter(|s| s.version == VERSION) {
            self.projects.extend(saved.projects);
            self.active.extend(saved.active);
            self.elmultis.extend(saved.elmultis);
            self.presets.extend(saved.presets);
            self.wavs.extend(saved.wavs);
        }
        *self.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    }

    /// Saves everything kept when something was read since the last save.
    pub fn save(&self) {
        let Some(path) = self.file.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        let changed = [&self.projects.1, &self.active.1, &self.elmultis.1, &self.presets.1, &self.wavs.1].iter().fold(false, |c, d| d.swap(false, Ordering::SeqCst) | c);
        if !changed {
            return;
        }
        let saved = Saved {
            version: VERSION.into(),
            projects: self.projects.all(),
            active: self.active.all(),
            elmultis: self.elmultis.all(),
            presets: self.presets.all(),
            wavs: self.wavs.all(),
        };
        if let Ok(bytes) = serde_json::to_vec(&saved) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Through a temporary name: an interrupted save never leaves half a file.
            let tmp = path.with_extension("json.tontools-part");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }

    /// Forgets what `keep` refuses (a file deleted, a card no longer used): what stays is what can
    /// still be asked for. Saved again when something went.
    pub fn prune(&self, keep: &dyn Fn(&Path) -> bool) {
        let gone = self.projects.retain(keep) | self.active.retain(keep) | self.elmultis.retain(keep) | self.presets.retain(keep) | self.wavs.retain(keep);
        if gone {
            self.projects.1.store(true, Ordering::SeqCst);
            self.save();
        }
    }

    /// [`project::inspect`] of `dir`, read again only when one of its files changed; the files it
    /// uses are checked on the card every time.
    /// With the card's shared index, the files are looked up in it instead of on the card.
    pub fn project(&self, dir: &Path, index: Option<&FileIndex>, on_progress: &mut dyn FnMut(u64, u64)) -> Result<ProjectInfo, String> {
        let mut info = self.projects.get(dir, folder_stamp(dir), || project::inspect_with_progress(dir, on_progress))?;
        match index.filter(|i| info.card_root.as_deref() == Some(i.root.as_path())) {
            Some(index) => project::check_files_with(&mut info, &|rel: &str| index.file(rel).map(|e| e.size)),
            None => project::check_files(&mut info),
        }
        Ok(info)
    }

    /// [`project::active_project_name`], read again only when the device's working copy changed.
    /// For display and planning only: a write checks the working copy itself.
    pub fn active_project(&self, card_root: &Path, on_progress: &mut dyn FnMut(u64, u64)) -> Option<String> {
        let db = card_root.join(".system/active_project");
        self.active.get(&db, folder_stamp(&db), || project::active_project_name_with_progress(card_root, on_progress))
    }

    /// [`elmulti::read`] of a file of the index.
    pub fn elmulti(&self, path: &Path, entry: &IndexEntry) -> Result<ElMulti, String> {
        self.elmultis.get(path, file_stamp(entry), || elmulti::read(path))
    }

    /// [`tvpst::references`] of a preset of the index.
    pub fn preset_references(&self, path: &Path, preset_dir: &Path, entry: &IndexEntry) -> Result<Vec<String>, String> {
        self.presets.get(path, file_stamp(entry), || tvpst::references(path, preset_dir))
    }

    /// [`wav::peek_format`] of a WAV file of the index.
    pub fn wav_format(&self, path: &Path, entry: &IndexEntry) -> Result<wav::WavFormat, String> {
        self.wavs.get(path, file_stamp(entry), || wav::peek_format(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_project_read_once_is_kept_for_the_next_launch_and_looked_up_in_the_index() {
        let root = project::tests::synthetic_card("read-cache-saved");
        let dir = project::list_projects(&root).unwrap().remove(0);
        let file = root.join("cache/projects.json");
        let first = ReadCache::default();
        first.use_file(file.clone());
        let a = first.project(&dir, None, &mut |_, _| {}).unwrap();
        first.save();
        assert!(file.is_file());
        let next = ReadCache::default();
        next.use_file(file.clone());
        let mut reads = 0;
        let index = crate::file_index::build(&root, |_| {}).unwrap();
        let b = next.project(&dir, Some(&index), &mut |_, _| reads += 1).unwrap();
        assert_eq!(reads, 0, "taken from the last launch");
        assert_eq!(a, b, "the index gives the same answers as the card");
        next.prune(&|p| !p.starts_with(&dir));
        let after = ReadCache::default();
        after.use_file(file);
        after.project(&dir, None, &mut |_, _| reads += 1).unwrap();
        assert!(reads > 0, "a project pruned is read again");
    }

    #[test]
    fn reads_a_file_again_only_when_its_stamp_changes() {
        let kept: Kept<FileStamp, u32> = Kept::default();
        let mut reads = 0;
        let p = Path::new("/x/a.wav");
        assert_eq!(kept.get(p, (1, None), || { reads += 1; 10 }), 10);
        assert_eq!(kept.get(p, (1, None), || { reads += 1; 20 }), 10, "same stamp: kept");
        assert_eq!(kept.get(p, (2, None), || { reads += 1; 30 }), 30, "size changed: read again");
        assert_eq!(reads, 2);
    }

    #[test]
    fn a_project_is_read_again_when_its_folder_changes_and_its_files_checked_every_time() {
        let root = project::tests::synthetic_card("read-cache");
        let dir = project::list_projects(&root).unwrap().remove(0);
        let cache = ReadCache::default();
        let mut reads = 0u32;
        let first = cache.project(&dir, None, &mut |_, _| reads += 1).unwrap();
        let missing = first.missing_samples;
        assert!(reads > 0);
        let gone = first.samples.iter().find(|s| s.exists == Some(false)).expect("the synthetic card misses a sample").path.clone();
        fs::create_dir_all(root.join(&gone).parent().unwrap()).unwrap();
        fs::write(root.join(&gone), "x").unwrap();
        reads = 0;
        let again = cache.project(&dir, None, &mut |_, _| reads += 1).unwrap();
        assert_eq!(reads, 0, "the database is not read again");
        assert_eq!(again.missing_samples, missing - 1, "the sample put back is found");
        fs::write(dir.join("000999.log"), "").unwrap();
        cache.project(&dir, None, &mut |_, _| reads += 1).unwrap();
        assert!(reads > 0, "a new file in the project folder: read again");
    }
}
