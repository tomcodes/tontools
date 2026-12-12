//! The multi-samples made with Tontools: their MIDI file and plan, kept in Tontools' own folder
//! (`<app data dir>/multi-samples/<id>/`), so the user never handles them. In progress, the MIDI is
//! dragged from Tontools into Live and the plan is found again at slicing time; once sliced, the job
//! stays as history, to reuse its settings or render it again. Each folder holds `job.json`
//! (`{ name, created, sliced }`), `<Name>.mid` and `plan.json`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::generate::{read_plan_json, write_plan_json};
use crate::midi::write_midi;
use crate::plan::{build_plan, Plan, PlanParams};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    /// Folder name under the in-progress folder.
    pub id: String,
    /// The multi-sample's name, as typed.
    pub name: String,
    /// Seconds since the Unix epoch.
    pub created: u64,
    pub midi_path: PathBuf,
    pub plan: Plan,
    /// Set once the render was sliced: the job is history.
    pub sliced: Option<Sliced>,
    /// The sliced `.elmulti` is still where it was written.
    pub elmulti_exists: bool,
}

/// The outcome of a job's slicing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sliced {
    /// Seconds since the Unix epoch.
    pub at: u64,
    pub elmulti_path: PathBuf,
    pub ok: usize,
    pub silence: usize,
    pub clipped: usize,
    pub errors: usize,
}

#[derive(Serialize, Deserialize)]
struct JobFile {
    name: String,
    created: u64,
    #[serde(default)]
    sliced: Option<Sliced>,
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

const PLAN_FILE: &str = "plan.json";
const JOB_FILE: &str = "job.json";

/// The MIDI file's name: the multi-sample's name made safe for a file name, so the clip in Live
/// carries it.
fn midi_name(name: &str) -> String {
    format!("{}.mid", crate::slice::sanitize_name(name))
}

/// Writes a new job: the MIDI file and the plan of `params`.
pub fn create(root: &Path, params: &PlanParams, name: &str) -> Result<Job, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("give the multi-sample a name".into());
    }
    let plan = build_plan(params).map_err(|e| e.to_string())?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut id = now.to_string();
    let mut n = 1;
    while root.join(&id).exists() {
        id = format!("{now}-{n}");
        n += 1;
    }
    let dir = root.join(&id);
    let tmp = root.join(format!("{id}.tontools-part"));
    let _ = fs::remove_dir_all(&tmp);
    let written = (|| -> Result<PathBuf, String> {
        fs::create_dir_all(&tmp).map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
        write_midi(&plan, &tmp.join(midi_name(name))).map_err(|e| format!("MIDI write: {e}"))?;
        write_plan_json(&plan, &tmp.join(PLAN_FILE)).map_err(|e| format!("plan write: {e}"))?;
        let job = serde_json::to_string_pretty(&JobFile { name: name.to_string(), created: (now / 1000) as u64, sliced: None }).map_err(|e| e.to_string())?;
        fs::write(tmp.join(JOB_FILE), job).map_err(|e| format!("cannot write {JOB_FILE}: {e}"))?;
        fs::rename(&tmp, &dir).map_err(|e| format!("cannot finalize {}: {e}", dir.display()))?;
        Ok(dir.join(midi_name(name)))
    })();
    match written {
        Ok(midi_path) => Ok(Job { id, name: name.to_string(), created: (now / 1000) as u64, midi_path, plan, sliced: None, elmulti_exists: false }),
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp);
            Err(e)
        }
    }
}

fn read(dir: &Path) -> Option<Job> {
    let file: JobFile = serde_json::from_str(&fs::read_to_string(dir.join(JOB_FILE)).ok()?).ok()?;
    let plan = read_plan_json(&dir.join(PLAN_FILE)).ok()?;
    let midi_path = dir.join(midi_name(&file.name));
    let id = dir.file_name()?.to_string_lossy().into_owned();
    let elmulti_exists = file.sliced.as_ref().is_some_and(|s| s.elmulti_path.is_file());
    midi_path.is_file().then(|| Job { id, name: file.name, created: file.created, midi_path, plan, sliced: file.sliced, elmulti_exists })
}

fn job_dir(root: &Path, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.contains(['/', '\\']) || id == "." || id == ".." {
        return Err("bad job id".into());
    }
    let dir = root.join(id);
    if !dir.join(JOB_FILE).is_file() {
        return Err("no such multi-sample".into());
    }
    Ok(dir)
}

/// Records that a job was sliced: it moves to the history. Returns it as listed.
pub fn mark_sliced(root: &Path, id: &str, elmulti_path: &Path, ok: usize, silence: usize, clipped: usize, errors: usize) -> Result<Job, String> {
    let dir = job_dir(root, id)?;
    let path = dir.join(JOB_FILE);
    let mut file: JobFile = serde_json::from_str(&fs::read_to_string(&path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    file.sliced = Some(Sliced { at: now_secs(), elmulti_path: elmulti_path.to_path_buf(), ok, silence, clipped, errors });
    let tmp = dir.join("job.json.tontools-part");
    fs::write(&tmp, serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?).map_err(|e| format!("cannot write {JOB_FILE}: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("cannot write {JOB_FILE}: {e}"))?;
    read(&dir).ok_or_else(|| "the multi-sample could not be read back".into())
}

/// Every job, in progress and sliced, newest first. A folder that does not read as a job is left out.
pub fn list(root: &Path) -> Vec<Job> {
    let Ok(rd) = fs::read_dir(root) else { return Vec::new() };
    let mut jobs: Vec<Job> = rd
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().ends_with(".tontools-part"))
        .filter_map(|e| read(&e.path()))
        .collect();
    jobs.sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)));
    jobs
}

/// Removes a job's folder. The id must name a folder directly under `root`.
pub fn delete(root: &Path, id: &str) -> Result<(), String> {
    let dir = job_dir(root, id)?;
    fs::remove_dir_all(&dir).map_err(|e| format!("cannot delete {}: {e}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_lists_and_deletes_jobs() {
        let root = std::env::temp_dir().join(format!("tontools-jobs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut params = PlanParams::default();
        params.low_note = 60;
        params.high_note = 72;
        params.step = 12;
        params.layers = 2;
        assert!(create(&root, &params, "  ").is_err());
        let a = create(&root, &params, "Strings Pad").unwrap();
        assert_eq!(a.midi_path.file_name().unwrap(), "Strings Pad.mid");
        assert!(a.midi_path.is_file());
        assert_eq!(a.plan.sample_count, 4);
        let b = create(&root, &params, "Bass").unwrap();
        fs::create_dir_all(root.join("junk")).unwrap();

        let listed = list(&root);
        let names: Vec<&str> = listed.iter().map(|j| j.name.as_str()).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"Strings Pad") && names.contains(&"Bass"));
        assert_eq!(listed.iter().find(|j| j.id == a.id).unwrap(), &a);

        assert!(delete(&root, "../x").is_err());
        assert!(delete(&root, "junk").is_err());
        delete(&root, &b.id).unwrap();
        assert_eq!(list(&root).len(), 1);

        // Sliced: it stays, as history, with where it went.
        let elmulti = root.join("Strings Pad.elmulti");
        fs::write(&elmulti, "x").unwrap();
        let done = mark_sliced(&root, &a.id, &elmulti, 4, 0, 0, 0).unwrap();
        assert_eq!((done.sliced.as_ref().unwrap().ok, done.elmulti_exists), (4, true));
        assert_eq!(list(&root), [done.clone()]);
        fs::remove_file(&elmulti).unwrap();
        assert!(!list(&root)[0].elmulti_exists);
        assert!(mark_sliced(&root, "../x", &elmulti, 0, 0, 0, 0).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
