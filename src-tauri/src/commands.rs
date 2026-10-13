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

use std::sync::atomic::Ordering;

use crate::backup::{self, BackupControl, BackupProgress, BackupScan, BackupSettings, BackupSummary, SdCard};

/// Emitted while copying (payload: `BackupProgress`).
pub const EVT_BACKUP_PROGRESS: &str = "backup-progress";
/// Emitted once at the end (payload: `BackupDone`).
pub const EVT_BACKUP_DONE: &str = "backup-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackupDone {
    Finished(BackupSummary),
    Failed { message: String },
}

#[tauri::command]
pub fn detect_sd_cards() -> Vec<SdCard> {
    backup::detect_sd_cards()
}

/// Checks that `path` is the `User` folder of a Tonverk SD card.
#[tauri::command]
pub fn validate_user_dir(path: PathBuf) -> Result<(), String> {
    backup::require_user_dir(&path)
}

#[tauri::command]
pub fn scan_backup(source: PathBuf, dest: PathBuf) -> Result<BackupScan, String> {
    backup::scan(&source, &dest)
}

#[tauri::command]
pub fn start_backup(
    app: AppHandle,
    control: State<'_, BackupControl>,
    source: PathBuf,
    dest: PathBuf,
    delete_extras: bool,
) -> Result<(), String> {
    if control.running.swap(true, Ordering::SeqCst) {
        return Err("a backup is already running".into());
    }
    control.cancel.store(false, Ordering::SeqCst);
    let control = control.inner().clone();
    let worker = control.clone();
    std::thread::Builder::new()
        .name("backup".into())
        .spawn(move || {
            let result = backup::scan(&source, &dest).and_then(|scan| {
                backup::run(&source, &dest, &scan, delete_extras, &worker.cancel, |p: &BackupProgress| {
                    let _ = app.emit(EVT_BACKUP_PROGRESS, p);
                })
            });
            worker.running.store(false, Ordering::SeqCst);
            let payload = match result {
                Ok(s) => BackupDone::Finished(s),
                Err(message) => BackupDone::Failed { message },
            };
            let _ = app.emit(EVT_BACKUP_DONE, payload);
        })
        .map_err(|e| {
            control.running.store(false, Ordering::SeqCst);
            format!("cannot spawn backup thread: {e}")
        })?;
    Ok(())
}

#[tauri::command]
pub fn load_backup_settings(app: AppHandle) -> Result<BackupSettings, String> {
    Ok(backup::load_settings(&config_dir(&app)?))
}

#[tauri::command]
pub fn save_backup_settings(app: AppHandle, settings: BackupSettings) -> Result<(), String> {
    backup::save_settings(&config_dir(&app)?, &settings)
}

#[tauri::command]
pub fn cancel_backup(control: State<'_, BackupControl>) {
    control.cancel.store(true, Ordering::SeqCst);
}

use crate::storage::{self, StorageReport};

/// Size tree of a folder for the Storage Report treemap. Synchronous: a full User folder
/// (~10k files) takes a few seconds at most.
#[tauri::command]
pub fn scan_storage(root: PathBuf) -> Result<StorageReport, String> {
    storage::scan(&root)
}

use crate::project::{self, ProjectInfo};

/// Project folders under `<user_dir>/Projects`.
#[tauri::command]
pub fn list_projects(user_dir: PathBuf) -> Result<Vec<PathBuf>, String> {
    project::list_projects(&user_dir)
}

/// Samples and multi-samples referenced by a Tonverk project (read-only).
#[tauri::command]
pub fn inspect_project(dir: PathBuf) -> Result<ProjectInfo, String> {
    project::inspect(&dir)
}

/// Copies a project folder next to itself under a new name. Returns the new folder.
#[tauri::command]
pub fn duplicate_project(dir: PathBuf, new_name: String) -> Result<PathBuf, String> {
    project::duplicate(&dir, &new_name)
}

/// Renames a project folder; refused for the project loaded on the device. Returns the new folder.
#[tauri::command]
pub fn rename_project(dir: PathBuf, new_name: String) -> Result<PathBuf, String> {
    project::rename(&dir, &new_name)
}

/// Name of the project loaded on the device, from the card's `.system/active_project` database.
#[tauri::command]
pub fn active_project(user_dir: PathBuf) -> Option<String> {
    let root = user_dir.parent()?;
    project::active_project_name(root)
}

use crate::health::{self, HealthProgress, HealthReport};

/// Emitted while a card check runs (payload: `HealthProgress`).
pub const EVT_HEALTH_PROGRESS: &str = "health-progress";
/// Emitted once at the end (payload: `HealthDone`).
pub const EVT_HEALTH_DONE: &str = "health-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HealthDone {
    Finished(HealthReport),
    Failed { message: String },
}

/// One read-only pass over a card's User folder, in a thread: cross-checks projects, .elmulti and
/// audio files, reporting `health-progress` then `health-done`.
#[tauri::command]
pub fn start_card_check(app: AppHandle, user_dir: PathBuf) -> Result<(), String> {
    crate::backup::require_user_dir(&user_dir)?;
    std::thread::Builder::new()
        .name("health".into())
        .spawn(move || {
            let result = health::check_with_progress(&user_dir, |p: &HealthProgress| {
                let _ = app.emit(EVT_HEALTH_PROGRESS, p);
            });
            let done = match result {
                Ok(report) => HealthDone::Finished(report),
                Err(message) => HealthDone::Failed { message },
            };
            let _ = app.emit(EVT_HEALTH_DONE, done);
        })
        .map(|_| ())
        .map_err(|e| format!("cannot spawn health thread: {e}"))
}

/// Removes junk / .asd files (relative to the card root) under the User folder. Returns (removed, failures).
#[tauri::command]
pub fn delete_junk(user_dir: PathBuf, paths: Vec<String>) -> Result<(u32, Vec<String>), String> {
    health::delete_junk(&user_dir, &paths)
}
