//! Tauri commands. Every payload is a typed Serialize/Deserialize struct shared with Vue as JSON.

use std::path::{Path, PathBuf};

use crate::generate::{self, GeneratedFiles};
use crate::plan::{build_plan, Plan, PlanParams};

#[tauri::command]
pub fn default_params() -> PlanParams {
    PlanParams::default()
}

#[tauri::command]
pub fn compute_plan(params: PlanParams) -> Result<Plan, String> {
    build_plan(&params).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn generate_files(params: PlanParams, dir: PathBuf, base_name: String) -> Result<GeneratedFiles, String> {
    generate::generate(&params, &dir, &base_name)
}

#[tauri::command]
pub fn load_plan(path: PathBuf) -> Result<Plan, String> {
    generate::read_plan_json(&path)
}

use tauri::{AppHandle, Emitter, State};

use crate::audio::Player;
use crate::slice::{self, SliceSummary, SlotResult};
use crate::wav::{self, WavInfo};

/// Name of the event emitted for each sliced slot (payload: `SlotResult`).
pub const EVT_SLICE_PROGRESS: &str = "slice-progress";
/// Emitted once at the end (payload: `Result<SliceSummary, String>` as JSON).
pub const EVT_SLICE_DONE: &str = "slice-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SliceDone {
    Finished(SliceSummary),
    Failed { message: String },
}

#[tauri::command]
pub fn inspect_wav(path: PathBuf) -> Result<WavInfo, String> {
    let f = wav::WavFile::open(&path)?;
    f.require_48k()?;
    Ok(f.info(&path))
}

#[tauri::command]
pub fn start_slice(app: AppHandle, plan: Plan, wav_path: PathBuf, parent_dir: PathBuf, name: String) -> Result<(), String> {
    // Validate up front so the UI gets a synchronous error for bad input.
    wav::WavFile::open(&wav_path)?.require_48k()?;
    std::thread::Builder::new()
        .name("slice".into())
        .spawn(move || {
            let result = slice::run(&plan, &wav_path, &parent_dir, &name, |r: &SlotResult| {
                let _ = app.emit(EVT_SLICE_PROGRESS, r);
            });
            let payload = match result {
                Ok(s) => SliceDone::Finished(s),
                Err(message) => SliceDone::Failed { message },
            };
            let _ = app.emit(EVT_SLICE_DONE, payload);
        })
        .map_err(|e| format!("cannot spawn slice thread: {e}"))?;
    Ok(())
}

#[tauri::command]
pub fn play_sample(player: State<'_, Player>, path: PathBuf) {
    player.play(&path);
}

#[tauri::command]
pub fn stop_playback(player: State<'_, Player>) {
    player.stop();
}

use crate::elmulti::{self, ElMulti};

#[derive(Clone, serde::Serialize)]
pub struct LoadedElMulti {
    pub path: PathBuf,
    pub dir: PathBuf,
    pub multi: ElMulti,
}

#[tauri::command]
pub fn load_elmulti(path: PathBuf) -> Result<LoadedElMulti, String> {
    let multi = elmulti::read(&path)?;
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    Ok(LoadedElMulti { path, dir, multi })
}

#[tauri::command]
pub fn save_elmulti(path: PathBuf, multi: ElMulti) -> Result<(), String> {
    elmulti::write(&multi, &path)
}

/// Sample metadata for the editor (no sample-rate requirement here).
#[tauri::command]
pub fn sample_info(path: PathBuf) -> Result<WavInfo, String> {
    wav::inspect(&path)
}

use tauri::Manager;

use crate::presets::{self, Preset};

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| format!("no app config dir: {e}"))
}

#[tauri::command]
pub fn list_presets(app: AppHandle) -> Result<Vec<Preset>, String> {
    presets::list(&config_dir(&app)?)
}

#[tauri::command]
pub fn save_preset(app: AppHandle, name: String, params: PlanParams) -> Result<Vec<Preset>, String> {
    presets::save(&config_dir(&app)?, &name, params)
}

#[tauri::command]
pub fn delete_preset(app: AppHandle, name: String) -> Result<Vec<Preset>, String> {
    presets::delete(&config_dir(&app)?, &name)
}

#[tauri::command]
pub fn save_last_params(app: AppHandle, params: PlanParams) -> Result<(), String> {
    presets::save_last_params(&config_dir(&app)?, &params)
}

#[tauri::command]
pub fn load_last_params(app: AppHandle) -> Result<Option<PlanParams>, String> {
    Ok(presets::load_last_params(&config_dir(&app)?))
}
