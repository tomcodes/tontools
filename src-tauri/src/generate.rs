//! Screen 1: writes `<dir>/<name>.mid` and `<dir>/<name>_plan.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::midi::write_midi;
use crate::plan::{build_plan, Plan, PlanParams};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedFiles {
    pub midi_path: PathBuf,
    pub plan_path: PathBuf,
    pub plan: Plan,
}

pub fn write_plan_json(plan: &Plan, path: &Path) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(plan)?;
    std::fs::write(path, json)
}

pub fn read_plan_json(path: &Path) -> Result<Plan, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("invalid plan.json: {e}"))
}

pub fn generate(params: &PlanParams, dir: &Path, base_name: &str) -> Result<GeneratedFiles, String> {
    let plan = build_plan(params).map_err(|e| e.to_string())?;
    let base = if base_name.trim().is_empty() { "tonverk" } else { base_name.trim() };
    let midi_path = dir.join(format!("{base}.mid"));
    let plan_path = dir.join(format!("{base}_plan.json"));
    write_midi(&plan, &midi_path).map_err(|e| format!("MIDI write: {e}"))?;
    write_plan_json(&plan, &plan_path).map_err(|e| format!("plan.json write: {e}"))?;
    Ok(GeneratedFiles { midi_path, plan_path, plan })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_json_round_trips() {
        let dir = std::env::temp_dir().join(format!("tonverk-kit-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = generate(&PlanParams::default(), &dir, "test").unwrap();
        let back = read_plan_json(&files.plan_path).unwrap();
        assert_eq!(back, files.plan);
        assert!(files.midi_path.exists());
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&files.plan_path).unwrap()).unwrap();
        let slot = &json["slots"][0];
        for key in ["index", "pitch", "note_name", "velocity", "start", "note_len", "release"] {
            assert!(slot.get(key).is_some(), "missing {key}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
