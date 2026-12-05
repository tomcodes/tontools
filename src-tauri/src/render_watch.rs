//! The export folder watched for a multi-sample's render: the user picks once the folder their DAW
//! exports to, and New Multi-sample looks there (every 2 s, from the front) for the render of the job
//! open, instead of waiting for the WAV to be dropped.
//!
//! A WAV of that folder (not its sub-folders) is the render when it was written after `since` (the
//! job's MIDI was made, or last sliced), is no longer being written (unchanged for
//! [`SETTLED_SECS`]), has a readable header and lasts at least `min_secs` (the last note-off): a
//! shorter export is something else, or a render cut short. The newest one wins. Its rate is not
//! checked here: a render at the wrong rate is still found, so the Slice step can say why it is refused.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// A file modified less than this long ago may still be being exported.
pub const SETTLED_SECS: u64 = 3;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundRender {
    pub path: PathBuf,
    /// Seconds since the Unix epoch.
    pub modified: u64,
    pub duration_secs: f64,
    pub sample_rate: u32,
}

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The render in `dir` (see the module doc), `None` while there is none. `now` is passed for the tests.
pub fn find(dir: &Path, since: u64, min_secs: f64, now: SystemTime) -> Result<Option<FoundRender>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("cannot read the export folder {}: {e}", dir.display()))?;
    let settled_before = secs(now.checked_sub(Duration::from_secs(SETTLED_SECS)).unwrap_or(UNIX_EPOCH));
    let mut best: Option<FoundRender> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_wav = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("wav"));
        let name = entry.file_name().to_string_lossy().to_string();
        if !is_wav || name.starts_with('.') {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().map(secs).unwrap_or(0);
        if modified < since || modified > settled_before {
            continue;
        }
        if best.as_ref().is_some_and(|b| b.modified >= modified) {
            continue;
        }
        let Ok(info) = crate::wav::inspect(&path) else { continue };
        if info.duration_secs + 1e-6 < min_secs {
            continue;
        }
        best = Some(FoundRender { path, modified, duration_secs: info.duration_secs, sample_rate: info.sample_rate });
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(path: &Path, secs: f64, rate: u32) {
        let spec = hound::WavSpec { channels: 1, sample_rate: rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        for _ in 0..(secs * rate as f64) as usize {
            w.write_sample(0i16).unwrap();
        }
        w.finalize().unwrap();
    }

    fn set_mtime(path: &Path, t: SystemTime) {
        std::fs::File::options().write(true).open(path).unwrap().set_modified(t).unwrap();
    }

    #[test]
    fn finds_the_newest_finished_render_long_enough() {
        let dir = std::env::temp_dir().join(format!("tontools-render-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        let ago = |s: u64| now - Duration::from_secs(s);
        let since = secs(ago(600));

        // Nothing yet.
        assert_eq!(find(&dir, since, 2.0, now).unwrap(), None);

        let old = dir.join("old.wav");
        wav(&old, 3.0, 48_000);
        set_mtime(&old, ago(3600));
        let short = dir.join("bounce.wav");
        wav(&short, 1.0, 48_000);
        set_mtime(&short, ago(30));
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        assert_eq!(find(&dir, since, 2.0, now).unwrap(), None, "older than the job, or too short");

        let render = dir.join("Piano.WAV");
        wav(&render, 2.5, 44_100);
        set_mtime(&render, ago(1));
        assert_eq!(find(&dir, since, 2.0, now).unwrap(), None, "still being written");

        set_mtime(&render, ago(20));
        let found = find(&dir, since, 2.0, now).unwrap().expect("found");
        assert_eq!(found.path, render);
        assert_eq!(found.sample_rate, 44_100, "the wrong rate is found too: Slice says why it refuses it");

        let again = dir.join("Piano 2.wav");
        wav(&again, 2.0, 48_000);
        set_mtime(&again, ago(10));
        assert_eq!(find(&dir, since, 2.0, now).unwrap().unwrap().path, again, "the newest wins");

        std::fs::remove_dir_all(&dir).unwrap();
        assert!(find(&dir, since, 2.0, now).is_err(), "a folder gone is an error");
    }
}
