//! The export folder watched for a multi-sample's render: the user picks once the folder their DAW
//! exports to, and New Multi-sample looks there (every 2 s, from the front) for the render of the job
//! open, instead of waiting for the WAV to be dropped.
//!
//! A WAV of that folder (not its sub-folders) is the render when it was written after `since` (the
//! job's MIDI was made, or last sliced), is no longer being written (unchanged for
//! [`SETTLED_SECS`]), has a readable header and lasts at least `min_secs` (the last note-off): a
//! shorter export is something else, or a render cut short. The newest one wins. Its rate is not
//! checked here: a render at the wrong rate is still found, so the Slice step can say why it is refused.
//! [`candidates`] lists the folder's WAVs with the reason each one is, or is not, the render, so Slice can
//! show which file was picked among the others and let the user pick another.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// A file modified less than this long ago may still be being exported.
pub const SETTLED_SECS: u64 = 3;

/// Why a WAV of the export folder is, or is not, the render (`RenderCandidate::verdict`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The render: the newest one that fits.
    Render,
    /// Fits too, but a newer one does.
    OlderRender,
    /// Written before the job was made (or last sliced): another job's render, or something else.
    BeforeJob,
    /// Changed less than [`SETTLED_SECS`] ago: may still be being exported.
    Writing,
    /// Ends before the last note-off.
    TooShort,
    /// Its header cannot be read.
    Unreadable,
}

/// A WAV of the export folder, with what Tontools made of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RenderCandidate {
    pub path: PathBuf,
    /// Seconds since the Unix epoch.
    pub modified: u64,
    /// `None` when the header was not read (written before the job, or still being written) or cannot be.
    pub duration_secs: Option<f64>,
    pub sample_rate: Option<u32>,
    pub verdict: Verdict,
}

/// At most this many WAVs are listed, newest first.
pub const MAX_CANDIDATES: usize = 30;

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Every WAV of `dir` (not its sub-folders), newest first, [`MAX_CANDIDATES`] at most, each with its
/// [`Verdict`]: at most one is the `Render`. `now` is passed for the tests.
pub fn candidates(dir: &Path, since: u64, min_secs: f64, now: SystemTime) -> Result<Vec<RenderCandidate>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("cannot read the export folder {}: {e}", dir.display()))?;
    let settled_before = secs(now.checked_sub(Duration::from_secs(SETTLED_SECS)).unwrap_or(UNIX_EPOCH));
    let mut files: Vec<(PathBuf, u64)> = Vec::new();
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
        files.push((path, meta.modified().map(secs).unwrap_or(0)));
    }
    files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    files.truncate(MAX_CANDIDATES);
    let mut found = false;
    Ok(files
        .into_iter()
        .map(|(path, modified)| {
            let mut c = RenderCandidate { path, modified, duration_secs: None, sample_rate: None, verdict: Verdict::BeforeJob };
            if modified < since {
                return c;
            }
            if modified > settled_before {
                c.verdict = Verdict::Writing;
                return c;
            }
            let Ok(info) = crate::wav::inspect(&c.path) else {
                c.verdict = Verdict::Unreadable;
                return c;
            };
            c.duration_secs = Some(info.duration_secs);
            c.sample_rate = Some(info.sample_rate);
            c.verdict = if info.duration_secs + 1e-6 < min_secs {
                Verdict::TooShort
            } else if found {
                Verdict::OlderRender
            } else {
                found = true;
                Verdict::Render
            };
            c
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The render as `find` gives it.
    #[derive(Debug, Clone, PartialEq)]
    struct FoundRender {
        path: PathBuf,
        modified: u64,
        duration_secs: f64,
        sample_rate: u32,
    }

    /// The render in `dir` (see the module doc), `None` while there is none. `now` is passed for the tests.
    fn find(dir: &Path, since: u64, min_secs: f64, now: SystemTime) -> Result<Option<FoundRender>, String> {
        Ok(candidates(dir, since, min_secs, now)?.into_iter().find(|c| c.verdict == Verdict::Render).map(|c| FoundRender {
            path: c.path,
            modified: c.modified,
            duration_secs: c.duration_secs.unwrap_or(0.0),
            sample_rate: c.sample_rate.unwrap_or(0),
        }))
    }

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

        // Every WAV listed, newest first, with why it is or is not the render.
        let still = dir.join("writing.wav");
        wav(&still, 3.0, 48_000);
        set_mtime(&still, ago(1));
        let broken = dir.join("broken.wav");
        std::fs::write(&broken, b"not a wav").unwrap();
        set_mtime(&broken, ago(15));
        let list = candidates(&dir, since, 2.0, now).unwrap();
        let verdicts: Vec<(&str, Verdict)> = list.iter().map(|c| (c.path.file_name().unwrap().to_str().unwrap(), c.verdict)).collect();
        assert_eq!(
            verdicts,
            vec![
                ("writing.wav", Verdict::Writing),
                ("Piano 2.wav", Verdict::Render),
                ("broken.wav", Verdict::Unreadable),
                ("Piano.WAV", Verdict::OlderRender),
                ("bounce.wav", Verdict::TooShort),
                ("old.wav", Verdict::BeforeJob),
            ]
        );
        assert_eq!(list[1].duration_secs, Some(2.0));
        assert_eq!(list[5].duration_secs, None, "a file older than the job is not read");

        std::fs::remove_dir_all(&dir).unwrap();
        assert!(find(&dir, since, 2.0, now).is_err(), "a folder gone is an error");
    }
}
