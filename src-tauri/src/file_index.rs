//! One walk of a folder (the SD card, or any folder a tool browses) shared by every tool that lists
//! files: Samples, Storage Report, Kit Generator, Clean Up, Relink's same-name files, Backup.
//! Each entry keeps its path, size and modification time, so a tool that opens later reads the
//! index instead of walking the card again (one `stat` per file, the slow part on a card).
//!
//! The index is kept in [`IndexState`] and kept up to date: a write of Tontools reads the path it
//! wrote again at once ([`IndexState::touched`]), a watcher applies the changes other programs make
//! (the file manager, a DAW exporting to the card), a card taken out and put back is walked again
//! whole (the Tonverk may have changed it), and a tool's Refresh (`fresh`) walks it again too.
//! Writes to the card still check the files themselves when they act.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use walkdir::WalkDir;

use crate::backup;

/// One file or folder of the index.
#[derive(Debug, Clone, PartialEq)]
pub struct IndexEntry {
    /// Relative to the folder indexed, `/`-separated.
    pub rel: String,
    /// 0 for a folder.
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub is_dir: bool,
    /// Its name or a parent folder's is OS junk (`.DS_Store`, `._x`, `.Trashes`…): left out of
    /// every listing but Clean Up's.
    pub junk: bool,
}

impl IndexEntry {
    /// The last component of `rel`.
    pub fn name(&self) -> &str {
        self.rel.rsplit('/').next().unwrap_or(&self.rel)
    }

    /// Lower-case extension, empty when none.
    pub fn ext(&self) -> String {
        let name = self.name();
        match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
            _ => String::new(),
        }
    }

    /// Whether the entry sits under `top` (a `/`-separated folder relative to the root).
    pub fn is_under(&self, top: &str) -> bool {
        self.rel.len() > top.len() && self.rel.starts_with(top) && self.rel.as_bytes()[top.len()] == b'/'
    }

    /// `rel` as a native path.
    pub fn rel_path(&self) -> PathBuf {
        self.rel.split('/').collect()
    }
}

/// Every entry under a folder, parents before their children (walk order).
#[derive(Debug, Clone)]
pub struct FileIndex {
    pub root: PathBuf,
    pub entries: Vec<IndexEntry>,
    /// Lower-case path → position of the file in `entries`, made on first use.
    by_path: std::sync::OnceLock<HashMap<String, usize>>,
}

impl FileIndex {
    pub fn new(root: PathBuf, entries: Vec<IndexEntry>) -> Self {
        FileIndex { root, entries, by_path: std::sync::OnceLock::new() }
    }

    /// The file at `rel` (relative to the root, `/` or `\\`-separated), case ignored as on the card
    /// (exFAT): what the card holds, without reading it. Junk files count too.
    pub fn file(&self, rel: &str) -> Option<&IndexEntry> {
        let map = self.by_path.get_or_init(|| self.entries.iter().enumerate().filter(|(_, e)| !e.is_dir).map(|(i, e)| (e.rel.to_lowercase(), i)).collect());
        let key = rel.replace('\\', "/").trim_start_matches('/').to_lowercase();
        map.get(&key).map(|&i| &self.entries[i])
    }

    /// The files that are not junk.
    pub fn files(&self) -> impl Iterator<Item = &IndexEntry> {
        self.entries.iter().filter(|e| !e.is_dir && !e.junk)
    }

    /// Lower-case file name → paths of the files (not junk) under one of `tops` whose extension is
    /// in `exts`, to find a missing file that was moved.
    pub fn by_name(&self, tops: &[&str], exts: &[&str]) -> HashMap<String, Vec<String>> {
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        for e in self.files().filter(|e| tops.iter().any(|t| e.is_under(t)) && exts.contains(&e.ext().as_str())) {
            out.entry(e.name().to_lowercase()).or_default().push(e.rel.clone());
        }
        out
    }
}

/// Time between two progress reports of a walk.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// Walks `root` once: every file and folder below it with its size and modification time.
/// `on_progress` gets the number of entries found, about every [`PROGRESS_EVERY`], first with 0.
pub fn build(root: &Path, mut on_progress: impl FnMut(u64)) -> Result<FileIndex, String> {
    if !root.is_dir() {
        return Err(format!("{}: no such folder", root.display()));
    }
    on_progress(0);
    let mut entries: Vec<IndexEntry> = Vec::new();
    walk_into(root, root, false, &mut entries, &mut on_progress);
    on_progress(entries.len() as u64);
    Ok(FileIndex::new(root.to_path_buf(), entries))
}

fn rel_of(path: &Path, root: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

fn entry_of(rel: String, meta: Option<&std::fs::Metadata>, is_dir: bool, junk: bool) -> IndexEntry {
    IndexEntry { rel, size: if is_dir { 0 } else { meta.map(|m| m.len()).unwrap_or(0) }, modified: meta.and_then(|m| m.modified().ok()), is_dir, junk }
}

/// Appends every file and folder below `start` (a folder under `root`, or `root` itself), `junk`
/// when `start` is junk or inside a junk folder.
fn walk_into(root: &Path, start: &Path, junk_above: bool, entries: &mut Vec<IndexEntry>, on_progress: &mut dyn FnMut(u64)) {
    // Dev builds only: `TONTOOLS_SLOW_INDEX=<µs per entry>` slows the walk down, to see its progress
    // on a fast disk as it would be on a card.
    #[cfg(debug_assertions)]
    let slow = std::env::var("TONTOOLS_SLOW_INDEX").ok().and_then(|v| v.parse::<u64>().ok()).map(Duration::from_micros);
    let mut last = Instant::now();
    // Depth of the shallowest junk folder we are inside, if any.
    let mut junk_depth: Option<usize> = None;
    for e in WalkDir::new(start).follow_links(false).min_depth(1).into_iter().filter_map(Result::ok) {
        if junk_depth.is_some_and(|d| e.depth() <= d) {
            junk_depth = None;
        }
        let own_junk = backup::is_junk(&e.file_name().to_string_lossy());
        let junk = junk_above || own_junk || junk_depth.is_some();
        let is_dir = e.file_type().is_dir();
        if is_dir && own_junk && junk_depth.is_none() {
            junk_depth = Some(e.depth());
        }
        if !is_dir && !e.file_type().is_file() {
            continue;
        }
        let Some(rel) = rel_of(e.path(), root) else { continue };
        entries.push(entry_of(rel, e.metadata().ok().as_ref(), is_dir, junk));
        #[cfg(debug_assertions)]
        if let Some(d) = slow {
            std::thread::sleep(d);
        }
        if last.elapsed() >= PROGRESS_EVERY {
            last = Instant::now();
            on_progress(entries.len() as u64);
        }
    }
}

/// `index` with the paths `rels` (files or folders, relative to its root) read again from the
/// disk: each one and everything under it replaced by what is there now (nothing when it is gone),
/// its missing parent folders added. `None` when the root itself changed (walk it whole).
fn patch(index: &FileIndex, rels: &[String]) -> Option<FileIndex> {
    let mut tops: Vec<&String> = rels.iter().collect();
    if tops.iter().any(|r| r.is_empty()) {
        return None;
    }
    tops.sort();
    tops.dedup();
    let under = |e: &str, r: &str| e == r || (e.len() > r.len() && e.starts_with(r) && e.as_bytes()[r.len()] == b'/');
    // Only the top-most of nested paths: a folder read again brings what is under it.
    let tops: Vec<&String> = tops.iter().copied().filter(|r| !tops.iter().any(|t| t != r && under(r, t))).collect();
    let mut entries: Vec<IndexEntry> = index.entries.iter().filter(|e| !tops.iter().any(|r| under(&e.rel, r))).cloned().collect();
    let mut known: std::collections::HashSet<String> = entries.iter().filter(|e| e.is_dir).map(|e| e.rel.clone()).collect();
    for r in tops {
        let parts: Vec<&str> = r.split('/').collect();
        let path = index.root.join(r.split('/').collect::<PathBuf>());
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if !meta.is_dir() && !meta.is_file() {
            continue;
        }
        // Parent folders that appeared with it.
        for depth in 1..parts.len() {
            let parent = parts[..depth].join("/");
            if known.insert(parent.clone()) {
                let junk = parts[..depth].iter().any(|p| backup::is_junk(p));
                entries.push(entry_of(parent.clone(), std::fs::metadata(index.root.join(&parent)).ok().as_ref(), true, junk));
            }
        }
        let junk = parts.iter().any(|p| backup::is_junk(p));
        entries.push(entry_of(r.clone(), Some(&meta), meta.is_dir(), junk));
        if meta.is_dir() {
            known.insert(r.clone());
            walk_into(&index.root, &path, junk, &mut entries, &mut |_| {});
        }
    }
    // Parents before their children, as a walk gives them.
    entries.sort_by(|a, b| a.rel.split('/').cmp(b.rel.split('/')));
    Some(FileIndex::new(index.root.clone(), entries))
}

/// Indexes kept at most: the card, plus a few folders browsed by hand.
const KEPT: usize = 4;
/// Changes seen by the watcher are applied once the folder has been quiet this long…
const QUIET: Duration = Duration::from_millis(300);
/// …or after this long at most, during a long copy.
const SETTLE_AT_MOST: Duration = Duration::from_secs(2);
/// How often the folders indexed are looked at, to tell a card taken out and put back.
const MOUNT_POLL: Duration = Duration::from_secs(2);

/// Where a walk stands, sent as the `index-progress` event whichever tool asked for it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IndexProgress {
    /// The folder walked.
    pub root: PathBuf,
    /// Entries found so far.
    pub done: u64,
    /// Entries the last walk of this folder found, at least `done`: an estimate; 0 the first time.
    pub total: u64,
    /// The walk is over (finished or failed).
    pub finished: bool,
}

/// A folder indexed: its watcher, and whether it is there (mounted) at the last look.
struct Watch {
    /// Dropped (stops watching) while the folder is gone.
    watcher: Option<notify::RecommendedWatcher>,
    present: bool,
    /// It was a card: it counts as there only while it still looks like one (a mount point left
    /// empty once the card is out does not).
    card: bool,
}

/// The indexes of the session (managed state): a handle, cloned into the watcher threads.
#[derive(Default, Clone)]
pub struct IndexState {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    kept: Mutex<Vec<Arc<FileIndex>>>,
    /// Entries found by the last walk of each folder, kept after its index is dropped and across
    /// launches (`counts_file`): the estimated total of the next walk.
    counts: Mutex<HashMap<PathBuf, u64>>,
    /// Where `counts` is saved (`<app config dir>/index_counts.json`); none in tests.
    counts_file: Mutex<Option<PathBuf>>,
    /// One walk at a time: a tool opening while another walks the same folder waits for it
    /// instead of walking it twice.
    walking: Mutex<()>,
    /// Every walk is reported there too (the app sends it as `index-progress`).
    on_walk: Mutex<Option<Arc<dyn Fn(&IndexProgress) + Send + Sync>>>,
    /// Told the folder whose index changed by itself (watcher, a write of Tontools, a card taken
    /// out or put back), so the tools on screen list it again (the app sends `index-changed`).
    on_change: Mutex<Option<Arc<dyn Fn(&Path) + Send + Sync>>>,
    watches: Mutex<HashMap<PathBuf, Watch>>,
    /// The thread that looks for cards taken out and put back is running.
    polling: std::sync::atomic::AtomicBool,
}

/// The content of `index_counts.json`.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct SavedCounts {
    counts: HashMap<PathBuf, u64>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl IndexState {
    /// Reads the counts saved by earlier launches from `path` and saves them there from now on.
    /// A missing or unreadable file starts empty.
    pub fn use_counts_file(&self, path: PathBuf) {
        let saved: SavedCounts = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        lock(&self.inner.counts).extend(saved.counts);
        *lock(&self.inner.counts_file) = Some(path);
    }

    /// Every walk, whoever asked for it (a tool, a card put back), is reported to `f`.
    pub fn on_walk(&self, f: impl Fn(&IndexProgress) + Send + Sync + 'static) {
        *lock(&self.inner.on_walk) = Some(Arc::new(f));
    }

    /// Every index that changed by itself is reported to `f` (not a walk a tool asked for).
    pub fn on_change(&self, f: impl Fn(&Path) + Send + Sync + 'static) {
        *lock(&self.inner.on_change) = Some(Arc::new(f));
    }

    fn changed_root(&self, root: &Path) {
        let f = lock(&self.inner.on_change).clone();
        if let Some(f) = f {
            f(root);
        }
    }

    /// Records the entries a walk of `root` found, and saves the counts when there is a file.
    fn record_count(&self, root: &Path, found: u64) {
        let mut counts = lock(&self.inner.counts);
        counts.insert(root.to_path_buf(), found);
        if let Some(path) = lock(&self.inner.counts_file).as_ref() {
            let saved = SavedCounts { counts: counts.clone() };
            if let Ok(text) = serde_json::to_string_pretty(&saved) {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(path, text);
            }
        }
    }

    /// The index of `root`, walked now when there is none or `fresh` asks for a new one, then
    /// kept up to date by a watcher. `on_progress` (and the `on_walk` listener) is only called
    /// when this call walks, last with `finished`.
    pub fn get(&self, root: &Path, fresh: bool, mut on_progress: impl FnMut(&IndexProgress)) -> Result<Arc<FileIndex>, String> {
        let _walking = lock(&self.inner.walking);
        if !fresh {
            if let Some(found) = lock(&self.inner.kept).iter().find(|i| i.root == root) {
                return Ok(found.clone());
            }
        }
        let on_walk = lock(&self.inner.on_walk).clone();
        let mut report = |p: &IndexProgress| {
            if let Some(f) = &on_walk {
                f(p);
            }
            on_progress(p);
        };
        let estimate = lock(&self.inner.counts).get(root).copied().unwrap_or(0);
        let progress = |done: u64, finished: bool| IndexProgress { root: root.to_path_buf(), done, total: if estimate > 0 { estimate.max(done) } else { 0 }, finished };
        // Watching starts before the walk: a change made while it walks is applied after it.
        self.watch(root);
        let built = build(root, |done| report(&progress(done, false)));
        let found = built.as_ref().map(|i| i.entries.len() as u64).unwrap_or(0);
        report(&IndexProgress { total: found, ..progress(found, true) });
        let index = Arc::new(built?);
        self.record_count(root, found);
        let dropped: Vec<PathBuf> = {
            let mut kept = lock(&self.inner.kept);
            kept.retain(|i| i.root != root);
            kept.insert(0, index.clone());
            if kept.len() > KEPT { kept.drain(KEPT..).map(|i| i.root.clone()).collect() } else { Vec::new() }
        };
        // Never both locks at once (the mount thread takes them the other way round).
        let mut watches = lock(&self.inner.watches);
        for d in dropped {
            watches.remove(&d);
        }
        Ok(index)
    }

    /// The index kept for a folder holding `path`, without walking anything.
    pub fn kept_holding(&self, path: &Path) -> Option<Arc<FileIndex>> {
        lock(&self.inner.kept).iter().find(|i| path.starts_with(&i.root)).cloned()
    }

    /// Tontools wrote at `path`: the indexes holding it read that path again now (a write under
    /// the folder), those inside it are dropped, to be walked again when a tool next asks.
    pub fn touched(&self, path: &Path) {
        let mut changed: Vec<PathBuf> = Vec::new();
        {
            let mut kept = lock(&self.inner.kept);
            let mut next: Vec<Arc<FileIndex>> = Vec::new();
            for index in kept.drain(..) {
                if !path.starts_with(&index.root) {
                    if index.root.starts_with(path) {
                        changed.push(index.root.clone());
                    } else {
                        next.push(index);
                    }
                    continue;
                }
                changed.push(index.root.clone());
                let rel = rel_of(path, &index.root).unwrap_or_default();
                if let Some(patched) = patch(&index, &[rel]) {
                    next.push(Arc::new(patched));
                }
            }
            *kept = next;
        }
        for root in changed {
            self.changed_root(&root);
        }
    }

    /// Applies the changes the watcher saw under `root`; with `rescan` (the system lost track),
    /// walks it again whole.
    fn changed(&self, root: &Path, paths: Vec<PathBuf>, rescan: bool) {
        let rels: Vec<String> = paths.iter().filter_map(|p| rel_of(p, root)).collect();
        let mut kept = lock(&self.inner.kept);
        let Some(pos) = kept.iter().position(|i| i.root == root) else { return };
        match (!rescan).then(|| patch(&kept[pos], &rels)).flatten() {
            Some(patched) => {
                kept[pos] = Arc::new(patched);
                drop(kept);
                self.changed_root(root);
            }
            None => {
                kept.remove(pos);
                drop(kept);
                let state = self.clone();
                let root = root.to_path_buf();
                let _ = std::thread::Builder::new().name("index-rescan".into()).spawn(move || {
                    if state.get(&root, true, |_| {}).is_ok() {
                        state.changed_root(&root);
                    }
                });
            }
        }
    }

    /// Starts watching `root` (once), and the thread that tells a card taken out and put back.
    fn watch(&self, root: &Path) {
        let mut watches = lock(&self.inner.watches);
        let entry = watches.entry(root.to_path_buf()).or_insert_with(|| Watch { watcher: None, present: true, card: backup::looks_like_sd_card(root) });
        entry.present = true;
        if entry.watcher.is_none() {
            entry.watcher = start_watcher(Arc::downgrade(&self.inner), root);
        }
        drop(watches);
        if !self.inner.polling.swap(true, std::sync::atomic::Ordering::SeqCst) {
            let weak = Arc::downgrade(&self.inner);
            let _ = std::thread::Builder::new().name("index-mounts".into()).spawn(move || poll_mounts(weak));
        }
    }
}

/// A watcher on `root` whose changes are gathered until the folder is quiet, then applied.
fn start_watcher(inner: std::sync::Weak<Inner>, root: &Path) -> Option<notify::RecommendedWatcher> {
    use notify::{EventKind, RecursiveMode, Watcher};
    let (tx, rx) = std::sync::mpsc::channel::<notify::Result<notify::Event>>();
    let mut watcher = notify::recommended_watcher(tx).ok()?;
    watcher.watch(root, RecursiveMode::Recursive).ok()?;
    let root = root.to_path_buf();
    let _ = std::thread::Builder::new().name("index-watch".into()).spawn(move || {
        // Ends when the watcher is dropped (its sender with it).
        while let Ok(first) = rx.recv() {
            let started = Instant::now();
            let mut paths: Vec<PathBuf> = Vec::new();
            let mut rescan = false;
            let mut take = |r: notify::Result<notify::Event>| match r {
                Ok(e) => {
                    rescan |= e.need_rescan();
                    // Reading a file (ours included) changes nothing in the index.
                    if !matches!(e.kind, EventKind::Access(_)) {
                        paths.extend(e.paths);
                    }
                }
                Err(_) => rescan = true,
            };
            take(first);
            while started.elapsed() < SETTLE_AT_MOST {
                match rx.recv_timeout(QUIET) {
                    Ok(r) => take(r),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            if paths.is_empty() && !rescan {
                continue;
            }
            let Some(inner) = inner.upgrade() else { return };
            IndexState { inner }.changed(&root, paths, rescan);
        }
    });
    Some(watcher)
}

/// Looks at every folder indexed every [`MOUNT_POLL`]: one gone (card taken out) loses its index
/// and its watcher; back again (card put back, maybe changed by the Tonverk meanwhile), it is
/// walked again whole.
fn poll_mounts(inner: std::sync::Weak<Inner>) {
    loop {
        std::thread::sleep(MOUNT_POLL);
        let Some(strong) = inner.upgrade() else { return };
        let state = IndexState { inner: strong };
        let mut back: Vec<PathBuf> = Vec::new();
        let mut gone: Vec<PathBuf> = Vec::new();
        {
            let mut watches = lock(&state.inner.watches);
            for (root, w) in watches.iter_mut() {
                let present = root.is_dir() && (!w.card || backup::looks_like_sd_card(root));
                if w.present && !present {
                    w.present = false;
                    w.watcher = None;
                    gone.push(root.clone());
                } else if !w.present && present {
                    back.push(root.clone());
                }
            }
        }
        // Never both locks at once (`get` takes them the other way round).
        lock(&state.inner.kept).retain(|i| !gone.contains(&i.root));
        for root in &gone {
            state.changed_root(root);
        }
        for root in back {
            let _ = state.get(&root, true, |_| {});
            state.changed_root(&root);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A small card in the temp folder; the caller removes it.
    struct Card(PathBuf);
    impl Card {
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Card {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn card(name: &str) -> Card {
        let r = std::env::temp_dir().join(format!("tontools-index-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&r);
        let dir = Card(r.clone());
        let r = r.as_path();
        for d in ["Elektron/Samples", "User/Drums", "User/.Trashes/x"] {
            fs::create_dir_all(r.join(d)).unwrap();
        }
        fs::write(r.join("User/Drums/kick.wav"), b"12345").unwrap();
        fs::write(r.join("User/Drums/.DS_Store"), b"x").unwrap();
        fs::write(r.join("User/.Trashes/x/old.wav"), b"x").unwrap();
        fs::write(r.join("Elektron/Samples/Kick.WAV"), b"123").unwrap();
        dir
    }

    #[test]
    fn walks_every_entry_with_sizes_and_junk_flags() {
        let dir = card("walk");
        let mut seen = Vec::new();
        let index = build(dir.path(), |n| seen.push(n)).unwrap();
        assert_eq!(seen.first(), Some(&0));
        assert_eq!(seen.last(), Some(&(index.entries.len() as u64)));
        let get = |rel: &str| index.entries.iter().find(|e| e.rel == rel).unwrap();
        assert_eq!(get("User/Drums/kick.wav").size, 5);
        assert!(get("User/Drums").is_dir);
        assert!(get("User/Drums/.DS_Store").junk);
        assert!(get("User/.Trashes/x/old.wav").junk, "inside a junk folder");
        assert!(!get("Elektron/Samples/Kick.WAV").junk);
        let files: Vec<&str> = index.files().map(|e| e.rel.as_str()).collect();
        assert_eq!(files.len(), 2);
        let pos = |rel: &str| index.entries.iter().position(|e| e.rel == rel).unwrap();
        assert!(pos("User/Drums") < pos("User/Drums/kick.wav"), "parents first");
    }

    #[test]
    fn tells_a_file_is_there_case_ignored() {
        let dir = card("file");
        let index = build(dir.path(), |_| {}).unwrap();
        assert_eq!(index.file("user/drums/KICK.wav").map(|e| e.size), Some(5));
        assert_eq!(index.file("User\\Drums\\kick.wav").map(|e| e.size), Some(5), "either separator");
        assert!(index.file("User/Drums").is_none(), "a folder is not a file");
        assert!(index.file("User/Drums/none.wav").is_none());
    }

    #[test]
    fn finds_files_by_name_case_insensitively() {
        let dir = card("names");
        let index = build(dir.path(), |_| {}).unwrap();
        let by_name = index.by_name(&["User", "Elektron"], &["wav"]);
        let mut kick = by_name["kick.wav"].clone();
        kick.sort();
        assert_eq!(kick, ["Elektron/Samples/Kick.WAV", "User/Drums/kick.wav"]);
        assert!(!by_name.contains_key("old.wav"), "junk left out");
        assert_eq!(index.by_name(&["User"], &["wav"])["kick.wav"].len(), 1);
    }

    #[test]
    fn saves_the_count_for_the_next_launch() {
        let dir = card("counts");
        let file = dir.path().join("config/index_counts.json");
        let first = IndexState::default();
        first.use_counts_file(file.clone());
        let n = first.get(dir.path(), false, |_| {}).unwrap().entries.len() as u64;
        let next = IndexState::default();
        next.use_counts_file(file);
        let mut seen: Vec<IndexProgress> = Vec::new();
        next.get(dir.path(), false, |p| seen.push(p.clone())).unwrap();
        assert_eq!(seen.first().map(|p| (p.done, p.total)), Some((0, n)), "the count of the last launch as the estimate");
    }

    #[test]
    fn reads_changed_paths_again_in_place() {
        let dir = card("patch");
        let r = dir.path();
        let index = build(r, |_| {}).unwrap();
        fs::remove_file(r.join("User/Drums/kick.wav")).unwrap();
        fs::create_dir_all(r.join("User/New/Sub")).unwrap();
        fs::write(r.join("User/New/Sub/snare.wav"), b"1234567").unwrap();
        fs::write(r.join("User/New/._snare.wav"), b"x").unwrap();
        let p = patch(&index, &["User/Drums/kick.wav".into(), "User/New".into(), "User/New/Sub/snare.wav".into()]).unwrap();
        let rels: Vec<&str> = p.entries.iter().map(|e| e.rel.as_str()).collect();
        assert!(!rels.contains(&"User/Drums/kick.wav"), "gone");
        assert!(rels.contains(&"User/Drums"), "its folder kept");
        assert_eq!(p.entries.iter().find(|e| e.rel == "User/New/Sub/snare.wav").unwrap().size, 7);
        assert!(p.entries.iter().find(|e| e.rel == "User/New/._snare.wav").unwrap().junk);
        assert_eq!(rels.iter().filter(|r| **r == "User/New/Sub/snare.wav").count(), 1, "nested paths read once");
        let pos = |rel: &str| rels.iter().position(|r| *r == rel).unwrap();
        assert!(pos("User/New") < pos("User/New/Sub") && pos("User/New/Sub") < pos("User/New/Sub/snare.wav"), "parents first");
        let whole = build(r, |_| {}).unwrap();
        let mut a: Vec<&str> = whole.entries.iter().map(|e| e.rel.as_str()).collect();
        let mut b = rels.clone();
        a.sort();
        b.sort();
        assert_eq!(a, b, "the same as a new walk");
        assert!(patch(&index, &["".into()]).is_none(), "the root itself: walk again");
    }

    /// Waits up to 5 s for `cond`.
    fn eventually(mut cond: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn follows_changes_made_by_other_programs() {
        let dir = card("watch");
        let state = IndexState::default();
        let told = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
        let t = told.clone();
        state.on_change(move |r| lock(&t).push(r.to_path_buf()));
        state.get(dir.path(), false, |_| {}).unwrap();
        fs::create_dir_all(dir.path().join("User/Copied")).unwrap();
        fs::write(dir.path().join("User/Copied/new.wav"), b"123").unwrap();
        fs::remove_file(dir.path().join("User/Drums/kick.wav")).unwrap();
        let has = |rel: &str| state.get(dir.path(), false, |_| {}).unwrap().entries.iter().any(|e| e.rel == rel);
        assert!(eventually(|| has("User/Copied/new.wav") && !has("User/Drums/kick.wav")), "the watcher applied the changes");
        assert!(eventually(|| lock(&told).iter().any(|r| r == dir.path())), "the change reported");
    }

    #[test]
    fn walks_a_card_put_back_again() {
        let dir = card("remount");
        let state = IndexState::default();
        let walks = Arc::new(Mutex::new(0u32));
        let w = walks.clone();
        state.on_walk(move |p| *lock(&w) += p.finished as u32);
        state.get(dir.path(), false, |_| {}).unwrap();
        assert_eq!(*lock(&walks), 1);
        // Taken out: the folder no longer looks like a card.
        let away = dir.path().with_extension("away");
        fs::rename(dir.path().join("User"), &away).unwrap();
        assert!(eventually(|| lock(&state.inner.kept).is_empty()), "index dropped while the card is out");
        fs::rename(&away, dir.path().join("User")).unwrap();
        assert!(eventually(|| *lock(&walks) == 2), "walked again once back");
        assert!(lock(&state.inner.kept).iter().any(|i| i.root == dir.path()));
    }

    #[test]
    fn keeps_an_index_until_refreshed_or_touched() {
        let dir = card("state");
        let state = IndexState::default();
        let mut seen: Vec<IndexProgress> = Vec::new();
        let a = state.get(dir.path(), false, |p| seen.push(p.clone())).unwrap();
        let n = a.entries.len() as u64;
        assert_eq!(seen.first().map(|p| (p.done, p.total)), Some((0, 0)), "first walk: no estimate");
        assert_eq!(seen.last().map(|p| (p.done, p.total, p.finished)), Some((n, n, true)));
        seen.clear();
        let b = state.get(dir.path(), false, |p| seen.push(p.clone())).unwrap();
        assert!(Arc::ptr_eq(&a, &b), "kept");
        assert!(seen.is_empty(), "no walk, no progress");
        fs::write(dir.path().join("User/new.wav"), b"x").unwrap();
        let c = state.get(dir.path(), true, |p| seen.push(p.clone())).unwrap();
        assert_eq!(seen.first().map(|p| (p.done, p.total)), Some((0, n)), "the last walk's count as the estimate");
        assert_eq!(seen.last().map(|p| (p.done, p.total, p.finished)), Some((n + 1, n + 1, true)));
        assert!(c.entries.iter().any(|e| e.rel == "User/new.wav"), "fresh walks again");
        fs::write(dir.path().join("User/Drums/kick.wav"), b"123456789").unwrap();
        state.touched(&dir.path().join("User/Drums/kick.wav"));
        let d = state.get(dir.path(), false, |_| {}).unwrap();
        assert_eq!(d.entries.iter().find(|e| e.rel == "User/Drums/kick.wav").unwrap().size, 9, "a write under the folder read again at once");
        state.touched(Path::new("/elsewhere/file.wav"));
        assert!(Arc::ptr_eq(&d, &state.get(dir.path(), false, |_| {}).unwrap()), "a write elsewhere keeps it");
    }
}
