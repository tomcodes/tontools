//! Plan presets: named sets of `PlanParams`.
//!
//! Built-in presets are compiled in and read-only. User presets live in
//! `<app config dir>/presets.json` as `{ "presets": [ { "name", "params" } ] }`.
//! The last parameters used on the Generate screen are kept in `last_params.json`
//! in the same folder so the app reopens where it was left.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::plan::PlanParams;

pub const PRESETS_FILE: &str = "presets.json";
pub const LAST_PARAMS_FILE: &str = "last_params.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub params: PlanParams,
    /// Compiled-in preset: cannot be overwritten or deleted.
    #[serde(default, skip_deserializing)]
    pub builtin: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PresetFile {
    presets: Vec<Preset>,
}

/// Detail ladder, from a quick sanity check to a full chromatic multi-sample.
/// "Medium" is `PlanParams::default()`. Only key step, layer count and note length vary;
/// range, curve and velocity bounds stay at their defaults so the levels compare directly.
pub fn builtin_presets() -> Vec<Preset> {
    let d = PlanParams::default();
    let mk = |name: &str, step: u8, layers: u8, note_len: f64, release: f64| Preset {
        name: name.to_string(),
        params: PlanParams { step, layers, note_len, release, ..d.clone() },
        builtin: true,
    };
    vec![
        mk("XLite (step 12, 2 layers, 4 s)", 12, 2, 4.0, 1.0),
        mk("Lite (step 6, 4 layers, 6 s)", 6, 4, 6.0, 1.5),
        mk("Regular (step 3, 8 layers, 8 s)", 3, 8, 8.0, 1.5),
        mk("Medium (step 3, 16 layers, 10 s)", 3, 16, 10.0, 1.5),
        mk("High (step 2, 16 layers, 10 s)", 2, 16, 10.0, 1.5),
        mk("XHigh (step 1, 16 layers, 12 s)", 1, 16, 12.0, 2.0),
    ]
}

fn normalize_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("preset name is empty".into());
    }
    Ok(name.to_string())
}

fn is_builtin(name: &str) -> bool {
    builtin_presets().iter().any(|p| p.name == name)
}

fn read_user(dir: &Path) -> Result<Vec<Preset>, String> {
    let path = dir.join(PRESETS_FILE);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let file: PresetFile = serde_json::from_str(&text).map_err(|e| format!("invalid {}: {e}", path.display()))?;
    Ok(file.presets)
}

fn write_user(dir: &Path, presets: &[Preset]) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = dir.join(PRESETS_FILE);
    let text = serde_json::to_string_pretty(&PresetFile { presets: presets.to_vec() }).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Built-in presets first, then user presets in file order.
pub fn list(dir: &Path) -> Result<Vec<Preset>, String> {
    let mut all = builtin_presets();
    all.extend(read_user(dir)?);
    Ok(all)
}

/// Creates or overwrites the user preset `name`.
pub fn save(dir: &Path, name: &str, params: PlanParams) -> Result<Vec<Preset>, String> {
    let name = normalize_name(name)?;
    if is_builtin(&name) {
        return Err(format!("\"{name}\" is a built-in preset, choose another name"));
    }
    let mut user = read_user(dir)?;
    let preset = Preset { name: name.clone(), params, builtin: false };
    match user.iter_mut().find(|p| p.name == name) {
        Some(existing) => *existing = preset,
        None => user.push(preset),
    }
    write_user(dir, &user)?;
    list(dir)
}

pub fn delete(dir: &Path, name: &str) -> Result<Vec<Preset>, String> {
    let name = normalize_name(name)?;
    if is_builtin(&name) {
        return Err(format!("\"{name}\" is a built-in preset and cannot be deleted"));
    }
    let mut user = read_user(dir)?;
    let before = user.len();
    user.retain(|p| p.name != name);
    if user.len() == before {
        return Err(format!("no preset named \"{name}\""));
    }
    write_user(dir, &user)?;
    list(dir)
}

pub fn save_last_params(dir: &Path, params: &PlanParams) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = dir.join(LAST_PARAMS_FILE);
    let text = serde_json::to_string_pretty(params).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Last parameters used, or `None` when there is no (readable) file.
pub fn load_last_params(dir: &Path) -> Option<PlanParams> {
    let path: PathBuf = dir.join(LAST_PARAMS_FILE);
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tontools-presets-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn lists_builtins_when_no_file() {
        let d = tmp("empty");
        let all = list(&d).unwrap();
        assert_eq!(all.len(), builtin_presets().len());
        assert!(all.iter().all(|p| p.builtin));
    }

    #[test]
    fn builtins_build_valid_plans_in_increasing_detail() {
        let plans: Vec<_> = builtin_presets()
            .iter()
            .map(|p| crate::plan::build_plan(&p.params).unwrap_or_else(|e| panic!("{}: {e}", p.name)))
            .collect();
        assert!(plans.windows(2).all(|w| w[0].sample_count < w[1].sample_count));
        assert_eq!(builtin_presets()[3].params, PlanParams::default(), "Medium is the default plan");
        for (p, plan) in builtin_presets().iter().zip(&plans) {
            eprintln!("{:40} {:5} slots {:6.1} min {:5.2} GB", p.name, plan.sample_count, plan.total_secs / 60.0, plan.size_gb);
        }
    }

    #[test]
    fn save_overwrite_delete_round_trip() {
        let d = tmp("rt");
        let mut p = PlanParams::default();
        p.layers = 4;
        let all = save(&d, "  My Pad ", p.clone()).unwrap();
        let mine = all.iter().find(|x| x.name == "My Pad").unwrap();
        assert_eq!(mine.params, p);
        assert!(!mine.builtin);

        p.layers = 6;
        let all = save(&d, "My Pad", p.clone()).unwrap();
        assert_eq!(all.iter().filter(|x| x.name == "My Pad").count(), 1);
        assert_eq!(all.iter().find(|x| x.name == "My Pad").unwrap().params.layers, 6);

        // Reload from disk: builtin flag is not trusted from the file.
        let reloaded = list(&d).unwrap();
        assert_eq!(reloaded, all);

        let all = delete(&d, "My Pad").unwrap();
        assert!(all.iter().all(|x| x.builtin));
        assert!(delete(&d, "My Pad").is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn refuses_builtin_names_and_empty_names() {
        let d = tmp("builtin");
        let name = builtin_presets()[0].name.clone();
        assert!(save(&d, &name, PlanParams::default()).is_err());
        assert!(delete(&d, &name).is_err());
        assert!(save(&d, "   ", PlanParams::default()).is_err());
    }

    #[test]
    fn last_params_round_trip() {
        let d = tmp("last");
        assert!(load_last_params(&d).is_none());
        let mut p = PlanParams::default();
        p.bpm = 90.0;
        save_last_params(&d, &p).unwrap();
        assert_eq!(load_last_params(&d), Some(p));
        let _ = fs::remove_dir_all(&d);
    }
}
