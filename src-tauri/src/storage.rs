//! Storage report: the size tree of a folder (by default the root of the Tonverk SD card),
//! for a WinDirStat-style treemap, plus totals per file category and the largest files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

/// Number of entries in [`StorageReport::largest`].
pub const LARGEST_COUNT: usize = 50;

/// What a file is, from its extension and location. Drives the treemap colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileCategory {
    /// Audio: `.wav`, `.aif`, `.aiff`, `.flac`.
    Sample,
    /// `.elmulti` mapping files.
    MultiSample,
    /// Anything under a top-level `Projects` folder, or `User/Projects` when the card root is
    /// scanned (RocksDB files: `.sst`, `LOG`, `MANIFEST-*`, …).
    Project,
    /// `.mid`.
    Midi,
    Other,
}

impl FileCategory {
    pub const ALL: [FileCategory; 5] = [
        FileCategory::Sample,
        FileCategory::MultiSample,
        FileCategory::Project,
        FileCategory::Midi,
        FileCategory::Other,
    ];

    pub fn of(rel: &Path) -> FileCategory {
        let mut top = rel.components().map(|c| c.as_os_str());
        let first = top.next();
        if first == Some("Projects".as_ref()) || (first == Some("User".as_ref()) && top.next() == Some("Projects".as_ref())) {
            return FileCategory::Project;
        }
        let ext = rel.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("wav") | Some("aif") | Some("aiff") | Some("flac") => FileCategory::Sample,
            Some("elmulti") => FileCategory::MultiSample,
            Some("mid") => FileCategory::Midi,
            _ => FileCategory::Other,
        }
    }
}

/// One node of the size tree. Directories carry the sum of their children; children are sorted
/// by descending size so the treemap can lay them out directly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageNode {
    pub name: String,
    /// Path relative to the scanned root (empty for the root itself).
    pub rel: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    /// Files only.
    pub category: Option<FileCategory>,
    pub children: Vec<StorageNode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategoryTotal {
    pub category: FileCategory,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LargestFile {
    pub rel: PathBuf,
    pub size: u64,
    pub category: FileCategory,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageReport {
    pub root: PathBuf,
    pub tree: StorageNode,
    pub total_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    /// In [`FileCategory::ALL`] order, categories with no file included (zeroes).
    pub by_category: Vec<CategoryTotal>,
    /// The [`LARGEST_COUNT`] biggest files, descending.
    pub largest: Vec<LargestFile>,
}

fn is_junk(name: &str) -> bool {
    crate::backup::is_junk(name)
}

/// Progress of a scan: `phase` is "Counting entries" (`total` 0, unknown yet), then
/// "Measuring files" (`done` / `total` entries), then "Preparing the display" (`total` 0) while the
/// tree is sorted and handed to the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StorageProgress {
    pub phase: String,
    pub done: u64,
    pub total: u64,
}

/// How many entries between two progress reports.
const PROGRESS_EVERY: u64 = 200;

fn walk(root: &Path) -> walkdir::FilterEntry<walkdir::IntoIter, impl FnMut(&walkdir::DirEntry) -> bool> {
    WalkDir::new(root)
        .follow_links(false)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !e.file_name().to_str().map(is_junk).unwrap_or(false))
}

/// Builds the size tree of `root`. OS junk files are skipped like in the backup.
pub fn scan(root: &Path) -> Result<StorageReport, String> {
    scan_with_progress(root, |_| {})
}

/// [`scan`] reporting its progress: a first pass counts the entries (cheap, directory listings
/// only), the second one reads every file size and builds the tree.
pub fn scan_with_progress(root: &Path, mut on_progress: impl FnMut(&StorageProgress)) -> Result<StorageReport, String> {
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    let mut total = 0u64;
    for _ in walk(root).filter_map(Result::ok) {
        total += 1;
        if total % PROGRESS_EVERY == 0 {
            on_progress(&StorageProgress { phase: "Counting entries".into(), done: total, total: 0 });
        }
    }
    let measuring = |done: u64| StorageProgress { phase: "Measuring files".into(), done, total };
    on_progress(&measuring(0));
    let mut tree = StorageNode {
        name: root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        rel: PathBuf::new(),
        size: 0,
        is_dir: true,
        category: None,
        children: Vec::new(),
    };
    let mut totals: HashMap<FileCategory, CategoryTotal> = HashMap::new();
    let mut files: Vec<LargestFile> = Vec::new();
    let mut dir_count = 0u64;
    let mut done = 0u64;

    for entry in walk(root).filter_map(Result::ok) {
        done += 1;
        if done % PROGRESS_EVERY == 0 {
            on_progress(&measuring(done));
        }
        let rel = entry.path().strip_prefix(root).unwrap().to_path_buf();
        if entry.file_type().is_dir() {
            dir_count += 1;
            insert(&mut tree, &rel, None);
        } else if entry.file_type().is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let category = FileCategory::of(&rel);
            let t = totals.entry(category).or_insert(CategoryTotal { category, bytes: 0, files: 0 });
            t.bytes += size;
            t.files += 1;
            files.push(LargestFile { rel: rel.clone(), size, category });
            insert(&mut tree, &rel, Some((size, category)));
        }
    }
    on_progress(&measuring(done));
    on_progress(&StorageProgress { phase: "Preparing the display".into(), done: 0, total: 0 });
    sort_desc(&mut tree);
    files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.rel.cmp(&b.rel)));
    files.truncate(LARGEST_COUNT);

    Ok(StorageReport {
        root: root.to_path_buf(),
        total_bytes: tree.size,
        file_count: totals.values().map(|t| t.files).sum(),
        dir_count,
        by_category: FileCategory::ALL
            .iter()
            .map(|c| totals.get(c).cloned().unwrap_or(CategoryTotal { category: *c, bytes: 0, files: 0 }))
            .collect(),
        largest: files,
        tree,
    })
}

/// Adds `rel` under `node`, creating intermediate directories, and adds a file's size to every
/// ancestor. `walkdir` yields parents before children so intermediates normally already exist.
fn insert(node: &mut StorageNode, rel: &Path, file: Option<(u64, FileCategory)>) {
    let mut cur = node;
    let comps: Vec<String> = rel.iter().map(|c| c.to_string_lossy().into_owned()).collect();
    let (last, dirs) = comps.split_last().expect("non-empty relative path");
    if let Some((size, _)) = file {
        cur.size += size;
    }
    let mut prefix = PathBuf::new();
    for d in dirs {
        prefix.push(d);
        let idx = match cur.children.iter().position(|c| c.is_dir && &c.name == d) {
            Some(i) => i,
            None => {
                cur.children.push(StorageNode {
                    name: d.clone(),
                    rel: prefix.clone(),
                    size: 0,
                    is_dir: true,
                    category: None,
                    children: Vec::new(),
                });
                cur.children.len() - 1
            }
        };
        cur = &mut cur.children[idx];
        if let Some((size, _)) = file {
            cur.size += size;
        }
    }
    match file {
        Some((size, category)) => cur.children.push(StorageNode {
            name: last.clone(),
            rel: rel.to_path_buf(),
            size,
            is_dir: false,
            category: Some(category),
            children: Vec::new(),
        }),
        None => {
            if !cur.children.iter().any(|c| c.is_dir && &c.name == last) {
                cur.children.push(StorageNode {
                    name: last.clone(),
                    rel: rel.to_path_buf(),
                    size: 0,
                    is_dir: true,
                    category: None,
                    children: Vec::new(),
                });
            }
        }
    }
}

fn sort_desc(node: &mut StorageNode) {
    node.children.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    for c in &mut node.children {
        sort_desc(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-storage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(path: &Path, len: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; len]).unwrap();
    }

    #[test]
    fn categorises_by_extension_and_projects_folder() {
        assert_eq!(FileCategory::of(Path::new("Single Samples/a.WAV")), FileCategory::Sample);
        assert_eq!(FileCategory::of(Path::new("Multi-sampled Instruments/K/K.elmulti")), FileCategory::MultiSample);
        assert_eq!(FileCategory::of(Path::new("Projects/X/000196.sst")), FileCategory::Project);
        assert_eq!(FileCategory::of(Path::new("Projects/X/LOG")), FileCategory::Project);
        assert_eq!(FileCategory::of(Path::new("User/Projects/X/LOG")), FileCategory::Project, "scanned from the card root");
        assert_eq!(FileCategory::of(Path::new("Elektron/Projects/x.wav")), FileCategory::Sample);
        assert_eq!(FileCategory::of(Path::new("Recordings/r.mid")), FileCategory::Midi);
        assert_eq!(FileCategory::of(Path::new("notes.txt")), FileCategory::Other);
    }

    #[test]
    fn builds_the_size_tree_totals_and_largest_files() {
        let root = tmp("tree").join("User");
        write(&root.join("Single Samples/big.wav"), 3000);
        write(&root.join("Single Samples/small.wav"), 100);
        write(&root.join("Multi-sampled Instruments/K/K.elmulti"), 50);
        write(&root.join("Multi-sampled Instruments/K/K_C4_v127.wav"), 700);
        write(&root.join("Projects/P/000001.sst"), 20);
        write(&root.join("Single Samples/.DS_Store"), 999);
        fs::create_dir_all(root.join("Presets")).unwrap();

        let r = scan(&root).unwrap();
        assert_eq!(r.total_bytes, 3870);
        assert_eq!(r.file_count, 5);
        assert_eq!(r.dir_count, 6, "Single Samples, Multi-sampled Instruments, K, Projects, P, Presets");
        assert_eq!(r.tree.name, "User");
        assert_eq!(r.tree.size, 3870);
        // Children sorted by descending size, empty folder present.
        let names: Vec<&str> = r.tree.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Single Samples", "Multi-sampled Instruments", "Projects", "Presets"]);
        assert_eq!(r.tree.children[0].size, 3100);
        assert_eq!(r.tree.children[0].children[0].name, "big.wav");
        assert_eq!(r.tree.children[0].children[0].rel, PathBuf::from("Single Samples/big.wav"));
        assert_eq!(r.tree.children[1].children[0].children.len(), 2);

        let sample = r.by_category.iter().find(|t| t.category == FileCategory::Sample).unwrap();
        assert_eq!((sample.bytes, sample.files), (3800, 3));
        assert_eq!(r.by_category.len(), FileCategory::ALL.len(), "zero categories are listed too");

        assert_eq!(r.largest[0].rel, PathBuf::from("Single Samples/big.wav"));
        assert_eq!(r.largest[1].size, 700);
        assert_eq!(r.largest.len(), 5);
    }

    #[test]
    fn reports_progress_in_two_phases() {
        let root = tmp("progress").join("User");
        write(&root.join("a/x.wav"), 10);
        write(&root.join("b/y.wav"), 10);
        let mut seen = Vec::new();
        let r = scan_with_progress(&root, |p| seen.push(p.clone())).unwrap();
        assert_eq!(r.file_count, 2);
        let measuring: Vec<&StorageProgress> = seen.iter().filter(|p| p.phase == "Measuring files").collect();
        assert_eq!(seen.last().unwrap().phase, "Preparing the display");
        assert_eq!(measuring.first().map(|p| p.done), Some(0));
        let last = measuring.last().unwrap();
        assert_eq!((last.done, last.total), (4, 4), "a, x.wav, b, y.wav");
    }

    #[test]
    fn refuses_a_file_or_missing_path() {
        assert!(scan(&tmp("missing").join("nope")).is_err());
    }
}

