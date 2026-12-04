//! Relink Missing Files: the samples and wavetables projects point at that are not on the card,
//! each with the files of the same name found elsewhere on the card, and the repair itself
//! ([`project::relink`], a write-ahead log written into the project's database).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::{backup, health, project};

/// A sample or wavetable a project points at that is not on the card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MissingFile {
    pub wavetable: bool,
    pub id: u32,
    /// As the device shows it: sample `038`, wavetable `W021`.
    pub pool_slot: Option<String>,
    /// Card-relative path the project holds.
    pub path: String,
    /// Where it plays ("A02 track 5 (Single Player)"); empty when no track plays it.
    pub played_on: Vec<String>,
    /// Files of the same name on the card, likeliest first.
    pub candidates: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRepair {
    pub dir: PathBuf,
    pub name: String,
    pub firmware: Option<String>,
    /// Why this project cannot be repaired (loaded on the device, unreadable…); `None` when it can.
    pub blocked: Option<String>,
    pub missing: Vec<MissingFile>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RelinkPlan {
    /// Projects with missing files, or that could not be read.
    pub projects: Vec<ProjectRepair>,
    /// The project loaded on the device, by folder name.
    pub active: Option<String>,
    pub read_only: bool,
}

/// Lower-case file name → card-relative paths of the audio files under `User/` and `Elektron/`.
fn audio_by_name(root: &Path) -> HashMap<String, Vec<String>> {
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for top in ["User", "Elektron"] {
        for e in WalkDir::new(root.join(top)).follow_links(false).into_iter().filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy();
            if !e.file_type().is_file() || backup::is_junk(&name) {
                continue;
            }
            let ext = e.path().extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if !health::AUDIO_EXT.contains(&ext.as_str()) {
                continue;
            }
            let Ok(rel) = e.path().strip_prefix(root) else { continue };
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            out.entry(name.to_lowercase()).or_default().push(rel);
        }
    }
    out
}

/// Every project of the card with its missing samples and wavetables. Read only.
pub fn plan(card: &Path) -> Result<RelinkPlan, String> {
    let root = backup::card_root(card)?;
    let index = audio_by_name(&root);
    let active = project::active_project_name(&root);
    let mut projects = Vec::new();
    for dir in project::list_projects(&root)? {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let is_active = active.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&name));
        let info = match project::inspect(&dir) {
            Ok(info) => info,
            Err(e) => {
                projects.push(ProjectRepair { dir, name, firmware: None, blocked: Some(e), missing: Vec::new() });
                continue;
            }
        };
        let missing: Vec<MissingFile> = info
            .samples
            .iter()
            .map(|s| (false, s))
            .chain(info.wavetables.iter().map(|w| (true, w)))
            .filter(|(_, s)| s.exists == Some(false))
            .map(|(wavetable, s)| MissingFile {
                wavetable,
                id: s.id,
                pool_slot: s.pool_slot.clone(),
                path: s.path.clone(),
                played_on: s.uses.iter().map(|u| u.label()).collect(),
                candidates: health::same_name_candidates(&s.path, &index),
            })
            .collect();
        if missing.is_empty() {
            continue;
        }
        let blocked = if is_active {
            Some("This project is loaded on the Tonverk: the device keeps its own working copy and would undo the repair. Load another project on the Tonverk first.".into())
        } else if !info.format_supported {
            Some(format!("Project format {} is not supported.", info.version_tag))
        } else if info.warnings.iter().any(|w| w.contains("write-ahead log")) {
            Some("The project's last changes could not be read.".into())
        } else {
            None
        };
        projects.push(ProjectRepair { dir, name, firmware: info.firmware, blocked, missing });
    }
    Ok(RelinkPlan { projects, active, read_only: backup::is_read_only(&root) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn plans_then_relinks_a_moved_sample() {
        let root = project::tests::synthetic_card("relink-plan");
        fs::create_dir_all(root.join("User/Moved")).unwrap();
        fs::write(root.join("User/Moved/gone.wav"), "x").unwrap();

        let p = plan(&root).unwrap();
        assert_eq!(p.projects.len(), 1);
        let demo = &p.projects[0];
        assert_eq!((demo.name.as_str(), demo.blocked.as_deref()), ("DEMO", None));
        let gone = demo.missing.iter().find(|m| m.path == "User/Single Samples/gone.wav").unwrap();
        assert_eq!(gone.candidates, ["User/Moved/gone.wav"]);

        project::relink(&demo.dir, &[project::Relink { wavetable: false, id: gone.id, path: gone.candidates[0].clone() }]).unwrap();
        let after = plan(&root).unwrap();
        assert!(after.projects.iter().all(|p| p.missing.iter().all(|m| m.path != "User/Single Samples/gone.wav")));
    }
}
