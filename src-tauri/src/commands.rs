//! Tauri commands. Every payload is a typed Serialize/Deserialize struct shared with Vue as JSON.

use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Runs disk-bound work (card walks, project databases) on a worker thread. A plain `fn` command runs
/// on the main thread, which also paints the window: the screen would freeze until it returns.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| format!("worker thread failed: {e}"))
}

use crate::file_index::{FileIndex, IndexProgress, IndexState};
use crate::read_cache::ReadCache;

/// Emitted while a folder is walked for the shared index, whichever tool asked (payload: `IndexProgress`).
pub const EVT_INDEX_PROGRESS: &str = "index-progress";
/// Emitted when a folder's index changed by itself (watcher, a write of Tontools, a card taken out or
/// put back), for the tools on screen to list it again (payload: the folder).
pub const EVT_INDEX_CHANGED: &str = "index-changed";

/// Tontools wrote at `path`: the shared index of the folder holding it is walked again next time.
fn touched(app: &AppHandle, path: &Path) {
    app.state::<IndexState>().touched(path);
}

/// The index kept for a folder holding `path` (the card, for a project), if any: nothing is walked.
fn card_index_kept(app: &AppHandle, path: &Path) -> Option<std::sync::Arc<FileIndex>> {
    app.state::<IndexState>().kept_holding(path)
}

/// The shared index of `root` (see [`crate::file_index`]), walked when there is none or `fresh`.
/// A walk is reported to the whole app (`index-progress`, whoever asked) and to `on_progress`
/// (entries found, estimated total) for the tool's own events.
fn index_of(app: &AppHandle, root: &Path, fresh: bool, mut on_progress: impl FnMut(u64, u64)) -> Result<std::sync::Arc<FileIndex>, String> {
    // The whole app hears of the walk through `IndexState::on_walk` (set up in `lib.rs`).
    app.state::<IndexState>().get(root, fresh, |p: &IndexProgress| {
        if !p.finished {
            on_progress(p.done, p.total);
        }
    })
}

use crate::plan::{build_plan, Plan, PlanParams};

#[tauri::command]
pub fn default_params() -> PlanParams {
    PlanParams::default()
}

#[tauri::command]
pub fn compute_plan(params: PlanParams) -> Result<Plan, String> {
    build_plan(&params).map_err(|e| e.to_string())
}

use tauri::{AppHandle, Emitter, State};

use crate::audio::{Player, Samples, StreamBuffer};
use crate::slice::{self, SliceSummary, SlotResult};
use crate::wav::{self, WavInfo};

/// Name of the event emitted for each sliced slot (payload: `SlotResult`).
pub const EVT_SLICE_PROGRESS: &str = "slice-progress";
/// Emitted once at the end (payload: `Result<SliceSummary, String>` as JSON).
pub const EVT_SLICE_DONE: &str = "slice-done";
/// Emitted while the Normalize option of a slice measures and rewrites (payload: `NormalizeProgress`).
pub const EVT_SLICE_NORMALIZE_PROGRESS: &str = "slice-normalize-progress";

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
pub fn start_slice(
    app: AppHandle,
    plan: Plan,
    wav_path: PathBuf,
    parent_dir: PathBuf,
    name: String,
    normalize: Option<NormalizeOptions>,
) -> Result<(), String> {
    // Validate up front so the UI gets a synchronous error for bad input.
    wav::WavFile::open(&wav_path)?.require_48k()?;
    // Never into an existing multi-sample: its files would be mixed with the new ones.
    let out_dir = parent_dir.join(slice::sanitize_name(&name));
    if out_dir.exists() {
        return Err(format!("{} already exists: pick another name", out_dir.display()));
    }
    std::thread::Builder::new()
        .name("slice".into())
        .spawn(move || {
            let mut result = slice::run(&plan, &wav_path, &parent_dir, &name, |r: &SlotResult| {
                let _ = app.emit(EVT_SLICE_PROGRESS, r);
            });
            // The Normalize option: the new samples rewritten in place (nothing uses them yet).
            if let (Ok(summary), Some(options)) = (&mut result, normalize) {
                let normalized = normalize::run(&summary.elmulti_path, options, &NormalizeOutput::InPlace, |p: &NormalizeProgress| {
                    let _ = app.emit(EVT_SLICE_NORMALIZE_PROGRESS, p);
                });
                match normalized {
                    Ok(n) => summary.normalize_gain_db = n.min_gain_db.zip(n.max_gain_db).or(Some((0.0, 0.0))),
                    Err(e) => summary.normalize_error = Some(e),
                }
            }
            touched(&app, &parent_dir);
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

/// Master volume of the whole app (linear gain 0..1).
#[tauri::command]
pub fn set_master_volume(player: State<'_, Player>, gain: f32) {
    player.set_volume(gain);
}

/// Position in seconds inside the buffer being played, `None` when nothing plays.
#[tauri::command]
pub fn playback_position(player: State<'_, Player>) -> Option<f64> {
    player.position()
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
pub async fn save_elmulti(app: AppHandle, path: PathBuf, multi: ElMulti) -> Result<(), String> {
    blocking(move || {
        crate::backup::require_writable(&path)?;
        let r = elmulti::write_safely(&multi, &path);
        touched(&app, &path);
        r
    })
    .await?
}

/// Saves the multi-sample as a new `.elmulti` called `name` next to the one at `path` (samples shared).
#[tauri::command]
pub async fn save_elmulti_as(app: AppHandle, path: PathBuf, name: String, multi: ElMulti) -> Result<PathBuf, String> {
    blocking(move || {
        crate::backup::require_writable(&path)?;
        let r = elmulti::save_as(&multi, &path, &name);
        touched(&app, &path);
        r
    })
    .await?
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

fn jobs_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_data_dir().map_err(|e| format!("no app data dir: {e}"))?.join("multi-samples"))
}

/// The multi-samples made with Tontools, in progress and sliced (MIDI and plan kept by Tontools), newest first.
#[tauri::command]
pub async fn list_jobs(app: AppHandle) -> Result<Vec<crate::jobs::Job>, String> {
    let root = jobs_dir(&app)?;
    blocking(move || crate::jobs::list(&root)).await
}

/// Starts a multi-sample: writes its MIDI file and plan into Tontools' own folder.
#[tauri::command]
pub async fn create_job(app: AppHandle, params: PlanParams, name: String) -> Result<crate::jobs::Job, String> {
    let root = jobs_dir(&app)?;
    blocking(move || crate::jobs::create(&root, &params, &name)).await?
}

/// Records a job's slicing: it moves to the history.
#[tauri::command]
pub async fn mark_job_sliced(app: AppHandle, id: String, summary: SliceSummary) -> Result<crate::jobs::Job, String> {
    let root = jobs_dir(&app)?;
    blocking(move || crate::jobs::mark_sliced(&root, &id, &summary.elmulti_path, summary.ok, summary.silence, summary.clipped, summary.errors)).await?
}

#[tauri::command]
pub async fn delete_job(app: AppHandle, id: String) -> Result<(), String> {
    let root = jobs_dir(&app)?;
    blocking(move || crate::jobs::delete(&root, &id)).await?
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

use crate::backup::{self, BackupControl, BackupProgress, BackupScan, BackupSettings, BackupSummary, ScanProgress, SdCard};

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
pub async fn detect_sd_cards() -> Result<Vec<SdCard>, String> {
    blocking(backup::detect_sd_cards).await
}

/// The root of the Tonverk SD card at `path` (the card root itself or its `User` folder).
#[tauri::command]
pub async fn validate_card(path: PathBuf) -> Result<PathBuf, String> {
    blocking(move || backup::card_root(&path)).await?
}

/// Whether `path` is on a read-only volume (locked SD card, disk mounted read-only).
#[tauri::command]
pub async fn is_read_only(path: PathBuf) -> Result<bool, String> {
    blocking(move || backup::is_read_only(&path)).await
}

/// The keyboard layout the desktop is set to (`fr`, `de(nodeadkeys)`…), when it can be read
/// (KDE / GNOME settings on Linux; see [`crate::keyboard`]).
#[tauri::command]
pub async fn keyboard_layout() -> Result<Option<String>, String> {
    blocking(crate::keyboard::system_layout).await
}

/// The backup scan, from a fresh walk of the card that becomes its shared index.
fn backup_scan(app: &AppHandle, source: &Path, dest: &Path) -> Result<BackupScan, String> {
    let root = backup::card_root(source)?;
    let emit = |p: &ScanProgress| {
        let _ = app.emit(EVT_BACKUP_SCAN_PROGRESS, p);
    };
    let index = index_of(app, &root, true, |done, total| emit(&ScanProgress { phase: "Finding files on the card".into(), done, total }))?;
    backup::scan_in(&index, dest, emit)
}

#[tauri::command]
pub async fn scan_backup(app: AppHandle, source: PathBuf, dest: PathBuf) -> Result<BackupScan, String> {
    blocking(move || {
        backup_scan(&app, &source, &dest)
    })
    .await?
}

/// Emitted while a backup scan compares the card with the backup folder (payload: `ScanProgress`),
/// by `scan_backup` and at the start of `start_backup`.
pub const EVT_BACKUP_SCAN_PROGRESS: &str = "backup-scan-progress";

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
            let result = backup_scan(&app, &source, &dest).and_then(|scan| {
                backup::run(&source, &dest, &scan, delete_extras, &worker.cancel, |p: &BackupProgress| {
                    let _ = app.emit(EVT_BACKUP_PROGRESS, p);
                })
            });
            touched(&app, &dest);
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

/// The card saved last time, if it is still there.
#[tauri::command]
pub fn load_card(app: AppHandle) -> Result<Option<PathBuf>, String> {
    Ok(backup::load_card(&config_dir(&app)?))
}

#[tauri::command]
pub fn save_card(app: AppHandle, root: Option<PathBuf>) -> Result<(), String> {
    backup::save_card(&config_dir(&app)?, root.as_deref())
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

use crate::storage::{self, StorageProgress, StorageReport};

pub const EVT_STORAGE_PROGRESS: &str = "storage-progress";
pub const EVT_STORAGE_DONE: &str = "storage-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StorageDone {
    Finished(StorageReport),
    Failed { message: String },
}

/// Size tree of a folder for the Storage Report treemap, in a thread: emits `storage-progress`
/// (counting, then measuring) and `storage-done`.
#[tauri::command]
pub fn start_storage_scan(app: AppHandle, root: PathBuf, fresh: Option<bool>) -> Result<(), String> {
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    std::thread::Builder::new()
        .name("storage".into())
        .spawn(move || {
            let result = index_of(&app, &root, fresh.unwrap_or(false), |done, total| {
                let _ = app.emit(EVT_STORAGE_PROGRESS, StorageProgress { phase: "Finding files".into(), done, total });
            })
            .map(|index| {
                let _ = app.emit(EVT_STORAGE_PROGRESS, StorageProgress { phase: "Preparing the display".into(), done: 0, total: 0 });
                storage::report(&index)
            });
            let done = match result {
                Ok(report) => StorageDone::Finished(report),
                Err(message) => StorageDone::Failed { message },
            };
            let _ = app.emit(EVT_STORAGE_DONE, done);
        })
        .map(|_| ())
        .map_err(|e| format!("cannot spawn storage thread: {e}"))
}

use crate::project::{self, ProjectInfo};

/// Project folders under `<card>/User/Projects`.
#[tauri::command]
pub async fn list_projects(card: PathBuf) -> Result<Vec<PathBuf>, String> {
    blocking(move || project::list_projects(&card)).await?
}

/// Samples and multi-samples referenced by a Tonverk project (read-only).
#[tauri::command]
pub async fn inspect_project(app: AppHandle, dir: PathBuf) -> Result<ProjectInfo, String> {
    let phase = format!("Reading {}", dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    blocking(move || {
        let index = card_index_kept(&app, &dir);
        let cache = app.state::<ReadCache>();
        let info = cache.project(&dir, index.as_deref(), &mut project_progress(&app, phase));
        cache.save();
        info
    }).await?
}

/// Copies a project folder next to itself under a new name. Returns the new folder.
#[tauri::command]
pub async fn duplicate_project(app: AppHandle, dir: PathBuf, new_name: String) -> Result<PathBuf, String> {
    blocking(move || {
        let r = project::duplicate(&dir, &new_name);
        touched(&app, &dir);
        r
    })
    .await?
}

/// Renames a project folder; refused for the project loaded on the device. Returns the new folder.
#[tauri::command]
pub async fn rename_project(app: AppHandle, dir: PathBuf, new_name: String) -> Result<PathBuf, String> {
    blocking(move || {
        let r = project::rename(&dir, &new_name);
        touched(&app, &dir);
        r
    })
    .await?
}

/// Name of the project loaded on the device, from the card's `.system/active_project` database.
#[tauri::command]
pub async fn active_project(app: AppHandle, card: PathBuf) -> Result<Option<String>, String> {
    blocking(move || {
        let root = backup::card_root(&card).ok()?;
        app.state::<ReadCache>().active_project(&root, &mut project_progress(&app, "Reading the project loaded on the Tonverk".into()))
    })
    .await
}

/// Emitted while a project database is read (payload: `ProjectProgress`, bytes of SST files).
pub const EVT_PROJECT_PROGRESS: &str = "project-progress";
/// Edit decoding the samples of the multi-sample it opened, to play it from the keyboard.
pub const EVT_EDIT_ARM_PROGRESS: &str = "edit-arm-progress";

#[derive(Debug, Clone, serde::Serialize)]
pub struct EditArmProgress {
    pub done: usize,
    pub total: usize,
    /// The `sample` names of the slots not decoded yet.
    pub pending: Vec<String>,
}

#[derive(Clone, serde::Serialize)]
pub struct ProjectProgress {
    pub phase: String,
    pub done: u64,
    pub total: u64,
}

/// Progress callback for a database read: one `project-progress` event per percent.
fn project_progress(app: &AppHandle, phase: String) -> impl FnMut(u64, u64) + '_ {
    let mut last = u64::MAX;
    move |done, total| {
        let percent = if total == 0 { 100 } else { done * 100 / total };
        if percent != last {
            last = percent;
            let _ = app.emit(EVT_PROJECT_PROGRESS, ProjectProgress { phase: phase.clone(), done, total });
        }
    }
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

/// The card check of the session: run by itself once the card is walked, and again every time the
/// card changes (`index-changed`), so Health Check and Home always show the card as it is.
#[derive(Default)]
pub struct HealthState {
    /// The card checked: the app's card, set by `index_card`.
    card: std::sync::Mutex<Option<PathBuf>>,
    /// The last outcome, for a Health Check opened after it was sent.
    last: std::sync::Mutex<Option<HealthDone>>,
    running: std::sync::atomic::AtomicBool,
    /// The card changed while a check ran: run once more when it ends.
    again: std::sync::atomic::AtomicBool,
}

/// Checks the app's card in a thread (`health-progress` then `health-done`), unless a check runs,
/// which then runs once more when it ends. Reads go through the shared index and read cache: only
/// what changed is read again.
pub fn run_card_check(app: &AppHandle) {
    let state = app.state::<HealthState>();
    if state.card.lock().unwrap().is_none() {
        return;
    }
    if state.running.swap(true, Ordering::SeqCst) {
        state.again.store(true, Ordering::SeqCst);
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("health".into()).spawn(move || {
        let state = app.state::<HealthState>();
        loop {
            state.again.store(false, Ordering::SeqCst);
            let Some(root) = state.card.lock().unwrap().clone() else { break };
            let emit = |p: &HealthProgress| {
                let _ = app.emit(EVT_HEALTH_PROGRESS, p);
            };
            let cache = app.state::<ReadCache>();
            let result = index_of(&app, &root, false, |done, total| emit(&HealthProgress { phase: "Finding files".into(), done, total })).and_then(|index| {
                let report = health::check_in(&index, &cache, emit);
                // What the card no longer holds is forgotten; the projects read are kept for the next launch.
                let present: std::collections::HashSet<String> = index.entries.iter().map(|e| e.rel.to_lowercase()).collect();
                cache.prune(&|p: &Path| {
                    p.strip_prefix(&root).is_ok_and(|rel| {
                        let rel = rel.to_string_lossy().replace('\\', "/").to_lowercase();
                        rel.starts_with(".system/") || present.contains(&rel)
                    })
                });
                cache.save();
                report
            });
            // The card was changed for another meanwhile: this outcome is about the old one.
            if state.card.lock().unwrap().as_deref() != Some(root.as_path()) {
                continue;
            }
            let done = match result {
                Ok(report) => HealthDone::Finished(report),
                Err(message) => HealthDone::Failed { message },
            };
            *state.last.lock().unwrap() = Some(done.clone());
            let _ = app.emit(EVT_HEALTH_DONE, done);
            if !state.again.load(Ordering::SeqCst) {
                break;
            }
        }
        state.running.store(false, Ordering::SeqCst);
        // A change that came after the last look at `again`.
        if state.again.swap(false, Ordering::SeqCst) {
            run_card_check(&app);
        }
    });
    if spawned.is_err() {
        state.running.store(false, Ordering::SeqCst);
    }
}

/// The card's folder changed by itself: its check runs again.
pub fn card_index_changed(app: &AppHandle, root: &Path) {
    let is_card = app.state::<HealthState>().card.lock().unwrap().as_deref() == Some(root);
    if is_card {
        run_card_check(app);
    }
}

/// The last card check, for a Health Check or a Home opened after it was sent.
#[tauri::command]
pub fn last_card_check(app: AppHandle, card: PathBuf) -> Option<HealthDone> {
    let state = app.state::<HealthState>();
    let root = backup::card_root(&card).ok()?;
    let last = state.last.lock().unwrap().clone()?;
    match &last {
        HealthDone::Finished(r) if r.card_root != root => None,
        _ => Some(last),
    }
}

/// The card's projects with their missing samples and wavetables, and same-name files (Relink Missing Files).
#[tauri::command]
pub async fn relink_plan(app: AppHandle, card: PathBuf, fresh: Option<bool>) -> Result<crate::relink::RelinkPlan, String> {
    blocking(move || {
        let root = backup::card_root(&card)?;
        crate::relink::plan_in(&*index_of(&app, &root, fresh.unwrap_or(false), |_, _| {})?, &app.state::<ReadCache>())
    })
    .await?
}

/// Points samples / wavetables of one project at other files of the card. Returns the log written.
#[tauri::command]
pub async fn relink_project(app: AppHandle, dir: PathBuf, changes: Vec<crate::project::Relink>) -> Result<PathBuf, String> {
    blocking(move || {
        let r = crate::project::relink(&dir, &changes);
        touched(&app, &dir);
        r
    })
    .await?
}

use crate::share::{self, ShareControl, ShareOptions, SharePlan, ShareProgress, ShareSummary};

/// Emitted while the zip is written (payload: `ShareProgress`, bytes), about every 100 ms.
pub const EVT_SHARE_PROGRESS: &str = "share-progress";
/// Emitted once at the end (payload: `ShareDone`).
pub const EVT_SHARE_DONE: &str = "share-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShareDone {
    Finished(ShareSummary),
    Failed { message: String },
}

/// The card's projects with the files each one uses (Share Projects). Read only.
#[tauri::command]
pub async fn share_plan(app: AppHandle, card: PathBuf, fresh: Option<bool>) -> Result<SharePlan, String> {
    blocking(move || {
        let root = backup::card_root(&card)?;
        share::plan_in(&*index_of(&app, &root, fresh.unwrap_or(false), |_, _| {})?, &app.state::<ReadCache>())
    })
    .await?
}

/// Writes a zip of the projects picked and the files they use, in a thread. Reads the card only.
#[tauri::command]
pub fn start_share(app: AppHandle, control: State<'_, ShareControl>, card: PathBuf, options: ShareOptions, dest: PathBuf) -> Result<(), String> {
    if control.running.swap(true, Ordering::SeqCst) {
        return Err("a zip is already being written".into());
    }
    control.cancel.store(false, Ordering::SeqCst);
    let control = control.inner().clone();
    let worker = control.clone();
    std::thread::Builder::new()
        .name("share".into())
        .spawn(move || {
            let mut last = std::time::Instant::now();
            let result = share::run(&card, &options, &dest, &worker.cancel, |p: &ShareProgress| {
                if p.done == 0 || p.done == p.total || last.elapsed().as_millis() >= 100 {
                    last = std::time::Instant::now();
                    let _ = app.emit(EVT_SHARE_PROGRESS, p);
                }
            });
            if let Some(dir) = dest.parent() {
                touched(&app, dir);
            }
            worker.running.store(false, Ordering::SeqCst);
            let done = match result {
                Ok(s) => ShareDone::Finished(s),
                Err(message) => ShareDone::Failed { message },
            };
            let _ = app.emit(EVT_SHARE_DONE, done);
        })
        .map(|_| ())
        .map_err(|e| {
            control.running.store(false, Ordering::SeqCst);
            format!("cannot spawn the zip thread: {e}")
        })
}

/// Stops writing the zip between two files (the unfinished zip is removed).
#[tauri::command]
pub fn cancel_share(control: State<'_, ShareControl>) {
    control.cancel.store(true, Ordering::SeqCst);
}

/// Walks the card for the shared index as soon as it is picked or restored, so the tools find it
/// ready (nothing happens when its index is already there), then checks it ([`run_card_check`]).
#[tauri::command]
pub async fn index_card(app: AppHandle, card: PathBuf) -> Result<(), String> {
    blocking(move || {
        let root = backup::card_root(&card)?;
        {
            let state = app.state::<HealthState>();
            let mut current = state.card.lock().unwrap();
            if current.as_deref() != Some(root.as_path()) {
                *current = Some(root.clone());
                *state.last.lock().unwrap() = None;
            }
        }
        index_of(&app, &root, false, |_, _| {})?;
        // Then the card is checked, in the background.
        run_card_check(&app);
        Ok(())
    })
    .await?
}

/// The junk and .asd files under the card's User folder, for Clean Up.
#[tauri::command]
pub async fn scan_junk(app: AppHandle, card: PathBuf, fresh: Option<bool>) -> Result<Vec<health::JunkFile>, String> {
    blocking(move || {
        let root = backup::card_root(&card)?;
        Ok(health::find_junk_in(&*index_of(&app, &root, fresh.unwrap_or(false), |_, _| {})?))
    })
    .await?
}

/// Removes junk / .asd files (relative to the card root) under the User folder. Returns (removed, failures).
#[tauri::command]
pub async fn delete_junk(app: AppHandle, card: PathBuf, paths: Vec<String>) -> Result<(u32, Vec<String>), String> {
    blocking(move || {
        let r = health::delete_junk(&card, &paths);
        touched(&app, &card);
        r
    })
    .await?
}

use crate::convert::{self, ConvertControl, ConvertPlan, ConvertProgress, ConvertSummary};

/// Emitted while unused WAV files are converted to 48 kHz (payload: `ConvertProgress`).
pub const EVT_CONVERT_PROGRESS: &str = "convert-progress";
/// Emitted once at the end (payload: `ConvertDone`).
pub const EVT_CONVERT_DONE: &str = "convert-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConvertDone {
    Finished(ConvertSummary),
    Failed { message: String },
}

/// What a 48 kHz conversion of the card's unused WAV files would do, and whether there is room.
#[tauri::command]
pub async fn plan_convert_48k(app: AppHandle, card: PathBuf) -> Result<ConvertPlan, String> {
    blocking(move || {
        let root = backup::card_root(&card)?;
        convert::plan_in(&*index_of(&app, &root, false, |_, _| {})?, &app.state::<ReadCache>())
    })
    .await?
}

/// Converts the unused WAV files to 48 kHz, in a thread: copies, checks, then swaps them in.
#[tauri::command]
pub fn start_convert_48k(app: AppHandle, control: State<'_, ConvertControl>, card: PathBuf) -> Result<(), String> {
    if control.running.swap(true, Ordering::SeqCst) {
        return Err("a conversion is already running".into());
    }
    control.cancel.store(false, Ordering::SeqCst);
    let control = control.inner().clone();
    let worker = control.clone();
    std::thread::Builder::new()
        .name("convert".into())
        .spawn(move || {
            let result = convert::run(&card, &worker.cancel, |p: &ConvertProgress| {
                let _ = app.emit(EVT_CONVERT_PROGRESS, p);
            });
            touched(&app, &card);
            worker.running.store(false, Ordering::SeqCst);
            let done = match result {
                Ok(s) => ConvertDone::Finished(s),
                Err(message) => ConvertDone::Failed { message },
            };
            let _ = app.emit(EVT_CONVERT_DONE, done);
        })
        .map(|_| ())
        .map_err(|e| {
            control.running.store(false, Ordering::SeqCst);
            format!("cannot spawn conversion thread: {e}")
        })
}

/// Stops the conversion before the originals are replaced (nothing on the card changes then).
#[tauri::command]
pub fn cancel_convert_48k(control: State<'_, ConvertControl>) {
    control.cancel.store(true, Ordering::SeqCst);
}

use crate::decode;
use crate::library::{self, SampleFile, SampleMeta, Waveform};

/// Every audio file of the card (User and the factory library) or of any other folder, for the
/// Samples tool.
#[tauri::command]
pub async fn list_samples(app: AppHandle, root: PathBuf, fresh: Option<bool>) -> Result<Vec<SampleFile>, String> {
    blocking(move || {
        let index = index_of(&app, &root, fresh.unwrap_or(false), |done, total| {
            let _ = app.emit(EVT_SAMPLES_PROGRESS, library::ListProgress { phase: "Finding files".into(), done, total });
        })?;
        Ok(library::list_in(&index))
    })
    .await?
}

/// Emitted while `list_samples` walks the folder (payload: `library::ListProgress`).
pub const EVT_SAMPLES_PROGRESS: &str = "samples-progress";

/// Headers (rate, channels, bit depth, length) of the files shown, read on demand.
#[tauri::command]
pub async fn sample_metas(root: PathBuf, rels: Vec<String>) -> Result<Vec<SampleMeta>, String> {
    blocking(move || library::metas(&root, &rels)).await?
}

/// Which samples a project, a .elmulti or a preset uses, and which ones they loop.
#[tauri::command]
pub async fn used_samples(app: AppHandle, card: PathBuf) -> Result<library::Usage, String> {
    blocking(move || {
        let root = backup::card_root(&card)?;
        library::usage_in(&*index_of(&app, &root, false, |_, _| {})?, &app.state::<ReadCache>())
    })
    .await?
}

/// The sample auditioned last in the Samples tool, kept so a click in its waveform can move the
/// playhead: (path relative to the card, channels, sample rate, samples, possibly still decoding).
#[derive(Default)]
pub struct AuditionState {
    last: std::sync::Mutex<Option<(String, u16, u32, Samples)>>,
    /// Bumped by every audition and by `stop_audition`: an audition whose header is read after a
    /// newer request (the user moved on in the browser) is not played.
    generation: std::sync::atomic::AtomicU64,
    /// The audition allowed to keep decoding: a newer one stops the decoder of the previous sample.
    /// Stop does not, so a click in the waveform afterwards still finds the whole sound.
    decoding: Arc<std::sync::atomic::AtomicU64>,
}

/// Emitted while an audition decodes (payload: `AuditionWave`), about every 100 ms, then once done.
pub const EVT_AUDITION_WAVE: &str = "audition-wave";
const WAVE_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

#[derive(Clone, serde::Serialize)]
pub struct AuditionWave {
    pub token: u64,
    pub peaks: Vec<[f32; 2]>,
    pub bands: Vec<[f32; 3]>,
    pub done: bool,
}

/// Plays a sample of the folder browsed (WAV, AIFF, FLAC) at once and returns its header: the decoding goes on
/// in a thread while it plays, and the waveform follows through `audition-wave` events.
/// `looped`: forced on or off by the user, or `None` to follow the file's loop hint.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn audition_sample(
    app: AppHandle,
    player: State<'_, Player>,
    state: State<'_, AuditionState>,
    root: PathBuf,
    rel: String,
    points: usize,
    looped: Option<bool>,
) -> Result<Waveform, String> {
    let key = rel.clone();
    let mine = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    state.decoding.store(mine, Ordering::SeqCst);
    let prepared = blocking(move || library::prepare(&root, &rel)).await??;
    let looped = looped.unwrap_or_else(|| prepared.loop_hint.as_ref().is_some_and(|h| h.looped));
    let (channels, rate) = (prepared.meta.channels, prepared.meta.sample_rate);
    let Some(frames) = prepared.meta.frames.filter(|&f| f > 0) else {
        // No length in the header: decoded whole first, as there is nothing to size a stream with.
        let path = prepared.path.clone();
        let d = blocking(move || decode::decode(&path)).await??;
        if state.generation.load(Ordering::SeqCst) != mine {
            return Err("superseded".into());
        }
        let frames = (d.samples.len() / d.channels.max(1) as usize) as u64;
        let pk = decode::peaks(&d, points);
        let wave = Waveform { channels: d.channels, sample_rate: d.sample_rate, frames, peaks: pk.columns, bands: pk.bands, loop_hint: prepared.loop_hint, token: mine, complete: true };
        let samples = Samples::from(d.samples);
        *state.last.lock().unwrap() = Some((key, d.channels, d.sample_rate, samples.clone()));
        player.audition(d.channels, d.sample_rate, samples, looped);
        return Ok(wave);
    };
    let buffer = Arc::new(blocking(move || StreamBuffer::new(frames as usize * channels as usize)).await?);
    if state.generation.load(Ordering::SeqCst) != mine {
        return Err("superseded".into());
    }
    let decoding = state.decoding.clone();
    let (feed, path) = (buffer.clone(), prepared.path.clone());
    std::thread::Builder::new()
        .name("audition-decode".into())
        .spawn(move || {
            let mut peaks = decode::Peaks::new(channels, rate, frames, points);
            let mut sent = std::time::Instant::now();
            let _ = decode::stream(&path, |chunk| {
                if decoding.load(Ordering::SeqCst) != mine {
                    return false; // another sample is auditioned now
                }
                feed.push(chunk);
                peaks.add(chunk);
                if sent.elapsed() >= WAVE_EVERY {
                    sent = std::time::Instant::now();
                    let _ = app.emit(EVT_AUDITION_WAVE, AuditionWave { token: mine, peaks: peaks.columns.clone(), bands: peaks.bands.clone(), done: false });
                }
                true
            });
            feed.finish();
            let _ = app.emit(EVT_AUDITION_WAVE, AuditionWave { token: mine, peaks: peaks.columns, bands: peaks.bands, done: true });
        })
        .map_err(|e| format!("cannot spawn the decoder: {e}"))?;
    let samples = Samples::Stream(buffer);
    *state.last.lock().unwrap() = Some((key, channels, rate, samples.clone()));
    player.audition(channels, rate, samples, looped);
    Ok(Waveform { channels, sample_rate: rate, frames, peaks: Vec::new(), bands: Vec::new(), loop_hint: prepared.loop_hint, token: mine, complete: false })
}

/// Plays the sample auditioned last from `secs` (clamped to its length): jumps inside it while it
/// plays, restarts it from there once it has ended.
#[tauri::command]
pub fn seek_audition(player: State<'_, Player>, state: State<'_, AuditionState>, rel: String, secs: f64, looped: bool) -> Result<(), String> {
    let last = state.last.lock().unwrap();
    let (_, channels, rate, samples) = last.as_ref().filter(|(k, ..)| *k == rel).ok_or("this sample is not loaded any more: play it again")?;
    let frames = samples.len() / (*channels).max(1) as usize;
    let secs = secs.max(0.0).min(frames.saturating_sub(1) as f64 / *rate as f64);
    player.seek_buffer(*channels, *rate, samples.clone(), looped, secs);
    Ok(())
}

/// Stops the audition, and any audition still decoding (moving in the browser stops the preview).
#[tauri::command]
pub fn stop_audition(player: State<'_, Player>, state: State<'_, AuditionState>) {
    state.generation.fetch_add(1, Ordering::SeqCst);
    player.stop();
}

/// Switches looping of the sample being auditioned on or off, without restarting it.
#[tauri::command]
pub fn set_audition_loop(player: State<'_, Player>, looped: bool) {
    player.set_looped(looped);
}

use crate::sampler::{self, RenderInfo, RenderProgress, Rendered, SlotCache};
use crate::templates::{self, NoteEvent, TemplateInfo};

/// Managed state of the Multi-sample Preview: decoded slots per multi-sample and every render
/// made in the session, so switching between multi-samples on the same sequence is instant.
#[derive(Default)]
pub struct PreviewState {
    inner: std::sync::Mutex<PreviewInner>,
}

/// What identifies a render: the multi-sample, the sequence and the settings that shape it.
#[derive(Clone, PartialEq, Eq, Hash)]
struct RenderKey {
    path: PathBuf,
    template: String,
    /// BPM and release in thousandths, so f64 settings can key a map.
    bpm_milli: u64,
    release_milli: u64,
}

#[derive(Default)]
struct PreviewInner {
    slots: std::collections::HashMap<PathBuf, SlotCache>,
    renders: std::collections::HashMap<RenderKey, std::sync::Arc<Rendered>>,
    last: Option<std::sync::Arc<Rendered>>,
}

#[derive(Clone, serde::Serialize)]
pub struct ElmultiEntry {
    pub name: String,
    pub path: PathBuf,
    pub key_zones: u32,
}

/// Every `.elmulti` under a folder (typically the card's `User/Multi-sampled Instruments`).
#[tauri::command]
pub async fn list_elmultis(app: AppHandle, dir: PathBuf) -> Result<Vec<ElmultiEntry>, String> {
    blocking(move || {
        // On the card (or a folder indexed): its index and the files already read, no walk.
        let Some(index) = card_index_kept(&app, &dir) else { return list_elmultis_in(&dir) };
        let Ok(rel_dir) = dir.strip_prefix(&index.root) else { return list_elmultis_in(&dir) };
        let rel_dir = rel_dir.to_string_lossy().replace('\\', "/");
        let cache = app.state::<ReadCache>();
        let mut out: Vec<ElmultiEntry> = index
            .files()
            .filter(|e| (rel_dir.is_empty() || e.is_under(&rel_dir)) && e.ext() == "elmulti")
            .map(|e| {
                let path = index.root.join(e.rel_path());
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let key_zones = cache.elmulti(&path, e).map(|m| m.key_zones.len() as u32).unwrap_or(0);
                ElmultiEntry { name, path, key_zones }
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    })
    .await
}

fn list_elmultis_in(dir: &Path) -> Vec<ElmultiEntry> {
    let mut out = Vec::new();
    for entry in walkdir::WalkDir::new(&dir).follow_links(false).into_iter().filter_map(Result::ok) {
        if entry.file_type().is_file() && entry.path().extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("elmulti")).unwrap_or(false) {
            let name = entry.path().file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let key_zones = elmulti::read(entry.path()).map(|m| m.key_zones.len() as u32).unwrap_or(0);
            out.push(ElmultiEntry { name, path: entry.path().to_path_buf(), key_zones });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

#[tauri::command]
pub fn list_preview_templates() -> Vec<TemplateInfo> {
    templates::list()
}

#[derive(Clone, serde::Serialize)]
pub struct PreviewResult {
    pub info: RenderInfo,
    pub events: Vec<NoteEvent>,
    pub low: u8,
    pub high: u8,
    /// True when the render came from the session cache (no rendering happened).
    pub cached: bool,
}

#[derive(Clone, serde::Serialize)]
pub struct PreviewSequence {
    pub events: Vec<NoteEvent>,
    pub low: u8,
    pub high: u8,
}

/// Pitch range of a multi-sample (`low`, `high` MIDI) from its key zones.
fn pitch_range(multi: &ElMulti) -> Result<(u8, u8), String> {
    let low = multi.key_zones.iter().map(|z| z.pitch).min().ok_or("this multi-sample has no key zone")?;
    let high = multi.key_zones.iter().map(|z| z.pitch).max().unwrap_or(low);
    Ok((low, high))
}

/// The sequence `template` would play, for the multi-sample at `path` or, without one, a
/// generic 36–84 range. Lets the view show the notes before rendering.
#[tauri::command]
pub fn preview_sequence(template: String, path: Option<PathBuf>) -> Result<PreviewSequence, String> {
    let (low, high) = match path {
        Some(p) => pitch_range(&elmulti::read(&p)?)?,
        None => (36, 84),
    };
    let events = templates::build(&template, low, high)?;
    Ok(PreviewSequence { events, low, high })
}

/// Emitted while a preview renders (payload: `RenderProgress`).
pub const EVT_PREVIEW_PROGRESS: &str = "preview-progress";
/// Emitted once at the end (payload: `PreviewDone`).
pub const EVT_PREVIEW_DONE: &str = "preview-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewDone {
    Finished(PreviewResult),
    Failed { message: String },
}

/// Renders `template` through the multi-sample at `path` in a thread, reporting
/// `preview-progress` then `preview-done`, and starts playing the result.
/// `continue_playback`: when something is playing, the new render starts at the same position,
/// so switching multi-samples mid-sequence compares them on the same notes.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn start_preview(app: AppHandle, path: PathBuf, template: String, bpm: f64, release_secs: f64, looped: bool, continue_playback: bool) -> Result<(), String> {
    let multi = elmulti::read(&path)?;
    let dir = path.parent().ok_or("the .elmulti has no parent folder")?.to_path_buf();
    let (low, high) = pitch_range(&multi)?;
    let events = templates::build(&template, low, high)?;
    let key = RenderKey { path: path.clone(), template: template.clone(), bpm_milli: (bpm * 1000.0).round() as u64, release_milli: (release_secs * 1000.0).round() as u64 };
    std::thread::Builder::new()
        .name("preview".into())
        .spawn(move || {
            let state = app.state::<PreviewState>();
            let player = app.state::<Player>();
            let resume_at = if continue_playback { player.position() } else { None };
            let mut inner = state.inner.lock().unwrap();
            let rendered = match inner.renders.get(&key) {
                Some(r) => Ok(r.clone()),
                None => {
                    let cache = inner.slots.entry(path.clone()).or_default();
                    sampler::render_with_progress(&multi, &dir, &events, bpm, release_secs, cache, |p: &RenderProgress| {
                        let _ = app.emit(EVT_PREVIEW_PROGRESS, p);
                    })
                    .map(std::sync::Arc::new)
                }
            };
            let done = match rendered {
                Ok(rendered) => {
                    player.play_buffer(rendered.info.channels, rendered.info.sample_rate, rendered.samples.clone(), looped, resume_at.unwrap_or(0.0));
                    let result = PreviewResult { info: rendered.info.clone(), events, low, high, cached: inner.renders.contains_key(&key) };
                    inner.renders.insert(key, rendered.clone());
                    inner.last = Some(rendered);
                    PreviewDone::Finished(result)
                }
                Err(message) => PreviewDone::Failed { message },
            };
            let _ = app.emit(EVT_PREVIEW_DONE, done);
        })
        .map(|_| ())
        .map_err(|e| format!("cannot spawn preview thread: {e}"))
}

/// Plays the last render again.
#[tauri::command]
pub fn replay_preview(state: State<'_, PreviewState>, player: State<'_, Player>, looped: bool) -> Result<(), String> {
    let inner = state.inner.lock().unwrap();
    let r = inner.last.as_ref().ok_or("nothing rendered yet")?;
    player.play_buffer(r.info.channels, r.info.sample_rate, r.samples.clone(), looped, 0.0);
    Ok(())
}

/// Restarts the last render from `secs` (clamped to its length): the playhead is moved.
#[tauri::command]
pub fn seek_preview(state: State<'_, PreviewState>, player: State<'_, Player>, looped: bool, secs: f64) -> Result<(), String> {
    let inner = state.inner.lock().unwrap();
    let r = inner.last.as_ref().ok_or("nothing rendered yet")?;
    let secs = secs.max(0.0).min(r.info.duration_secs);
    player.seek_buffer(r.info.channels, r.info.sample_rate, r.samples.clone(), looped, secs);
    Ok(())
}

/// Writes the last render as a 24-bit WAV.
#[tauri::command]
pub fn export_preview(app: AppHandle, state: State<'_, PreviewState>, path: PathBuf) -> Result<(), String> {
    let inner = state.inner.lock().unwrap();
    let r = inner.last.as_ref().ok_or("nothing rendered yet")?;
    let written = wav::write_24bit(&path, r.info.sample_rate, r.info.channels, &r.samples);
    touched(&app, &path);
    written
}

use crate::thin::{self, ThinLevel, ThinOptions, ThinPlan, ThinProgress, ThinSource, ThinSummary};

/// Emitted for each sample copied by Thin Out (payload: `ThinProgress`).
pub const EVT_THIN_PROGRESS: &str = "thin-progress";
/// Emitted once at the end (payload: `ThinDone`).
pub const EVT_THIN_DONE: &str = "thin-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ThinDone {
    Finished(ThinSummary),
    Failed { message: String },
}

#[tauri::command]
pub fn thin_levels() -> Vec<ThinLevel> {
    thin::levels()
}

#[tauri::command]
pub async fn inspect_thin(path: PathBuf) -> Result<ThinSource, String> {
    blocking(move || thin::inspect(&path).map(|(_, s)| s)).await?
}

#[tauri::command]
pub async fn plan_thin(path: PathBuf, options: ThinOptions) -> Result<ThinPlan, String> {
    blocking(move || {
        let (multi, source) = thin::inspect(&path)?;
        Ok(thin::plan(&multi, &source.dir, options))
    })
    .await?
}

/// Writes the reduced multi-sample in a thread: `thin-progress` per copied sample, then `thin-done`.
#[tauri::command]
pub fn start_thin(app: AppHandle, path: PathBuf, options: ThinOptions, parent: PathBuf, name: String) -> Result<(), String> {
    thin::inspect(&path)?;
    std::thread::Builder::new()
        .name("thin".into())
        .spawn(move || {
            let result = thin::run(&path, options, &parent, &name, |p: &ThinProgress| {
                let _ = app.emit(EVT_THIN_PROGRESS, p);
            });
            touched(&app, &parent);
            let done = match result {
                Ok(summary) => ThinDone::Finished(summary),
                Err(message) => ThinDone::Failed { message },
            };
            let _ = app.emit(EVT_THIN_DONE, done);
        })
        .map(|_| ())
        .map_err(|e| format!("cannot spawn thin thread: {e}"))
}

use crate::live::{self, Instrument, LiveEvent};

/// The instrument played from the computer keyboard (Samples tool, on a preset).
#[derive(Default)]
pub struct LiveState {
    /// Where note events go while an instrument is armed, and its audio output (closed when dropped).
    tx: std::sync::Mutex<Option<(std::sync::mpsc::Sender<LiveEvent>, live::Output)>>,
    /// Bumped by every arm and disarm: an instrument still loading when the user moved on is dropped.
    generation: std::sync::atomic::AtomicU64,
    /// Sustain pedal down, kept apart from any output so a newly opened one starts with it.
    sustain: std::sync::atomic::AtomicBool,
    /// How the MIDI keyboard's velocity sets the level of its notes.
    velocity_curve: std::sync::Mutex<live::VelocityCurve>,
}

impl LiveState {
    /// Sends a note event to the armed instrument; nothing happens when none is armed.
    pub fn send(&self, e: LiveEvent) {
        if let LiveEvent::Sustain { on } = e {
            self.sustain.store(on, Ordering::SeqCst);
        }
        if let Some((tx, _)) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(e);
        }
    }
}


/// A preset armed for live playing.
#[derive(Clone, serde::Serialize)]
pub struct ArmedPreset {
    pub machine: String,
    pub key_zones: u32,
    /// Lowest and highest key zone (MIDI).
    pub low: u8,
    pub high: u8,
    /// Pitch of every key zone (MIDI), ascending.
    pub pitches: Vec<u8>,
    /// Sample files that could not be read: the notes going to them are silent.
    pub missing: Vec<String>,
}

/// Reads a preset of the folder browsed as a multi-sample, decodes every sample slot, and arms it on
/// the audio output: from then on `live_note` plays it. Replaces the instrument armed before.
#[tauri::command]
pub async fn arm_preset(player: State<'_, Player>, state: State<'_, LiveState>, root: PathBuf, rel: String) -> Result<ArmedPreset, String> {
    let mine = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (instrument, armed) = blocking(move || -> Result<(Instrument, ArmedPreset), String> {
        let (_, sound) = library::preset(&root, &rel)?;
        let (low, high) = pitch_range(&sound.multi)?;
        let (mut instrument, a) = crate::slot_audio::instrument(&sound.multi, &sound.card_root, &mut SlotCache::default(), crate::slot_audio::live_max_bytes(), &mut |_, _, _| {})?;
        instrument.exact = sound.machine == crate::tvpst::SUBTRACKS;
        let armed = ArmedPreset { machine: sound.machine.into(), key_zones: sound.multi.key_zones.len() as u32, low, high, pitches: a.pitches, missing: a.missing };
        Ok((instrument, armed))
    })
    .await??;
    if state.generation.load(Ordering::SeqCst) != mine {
        return Err("superseded".into());
    }
    install(&player, &state, instrument, mine).await?;
    Ok(armed)
}

/// Puts `instrument` on the live output: swapped in when one is open (no gap, the notes ringing
/// finish), else on a newly opened one. `mine` = the arm's generation: a newer arm wins.
async fn install(player: &Player, state: &LiveState, instrument: Instrument, mine: u64) -> Result<(), String> {
    let instrument = Arc::new(instrument);
    if let Some((_, output)) = state.tx.lock().unwrap().as_ref() {
        if state.generation.load(Ordering::SeqCst) != mine {
            return Err("superseded".into());
        }
        output.swap(instrument);
        return Ok(());
    }
    let master = player.master();
    let (output, tx) = blocking(move || live::open(instrument, master)).await??;
    if state.generation.load(Ordering::SeqCst) != mine {
        return Err("superseded".into()); // dropping `output` closes it
    }
    if state.sustain.load(Ordering::SeqCst) {
        let _ = tx.send(LiveEvent::Sustain { on: true });
    }
    *state.tx.lock().unwrap() = Some((tx, output));
    Ok(())
}

use crate::kit::{self, KitCache, PadState, PoolFile, SavedKit};

/// The one-shots of the card the Kit Generator draws from, with their role.
#[tauri::command]
pub async fn kit_pool(app: AppHandle, card: PathBuf, user: bool, factory: bool) -> Result<Vec<PoolFile>, String> {
    blocking(move || {
        let card = crate::backup::card_root(&card)?;
        Ok(kit::pool_in(&*index_of(&app, &card, false, |_, _| {})?, user, factory))
    })
    .await?
}

/// Arms a kit of 8 pads (card-relative paths, null = empty pad) on the live output, in place of the
/// instrument playing: a replaced pad sounds at once.
#[tauri::command]
pub async fn arm_kit(app: AppHandle, player: State<'_, Player>, state: State<'_, LiveState>, card: PathBuf, pads: Vec<Option<String>>) -> Result<Vec<PadState>, String> {
    let mine = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (instrument, states) = blocking(move || kit::instrument(&card, &pads, &app.state::<KitCache>())).await??;
    install(&player, &state, instrument, mine).await?;
    Ok(states)
}

/// Decodes the samples of the kits on screen ahead of time.
#[tauri::command]
pub async fn preload_kits(app: AppHandle, card: PathBuf, rels: Vec<String>) -> Result<(), String> {
    blocking(move || kit::preload(&card, &rels, &app.state::<KitCache>())).await?
}

/// Writes the kit to `User/Drum Sets/<name>/` on the card.
#[tauri::command]
pub async fn save_kit(app: AppHandle, card: PathBuf, name: String, pads: Vec<Option<String>>) -> Result<SavedKit, String> {
    blocking(move || {
        let r = kit::save(&card, &name, &pads);
        touched(&app, &card);
        r
    })
    .await?
}

/// Removes the live instrument and closes its audio output (leaving a preset, leaving the tool).
#[tauri::command]
pub fn disarm_live(state: State<'_, LiveState>) {
    state.generation.fetch_add(1, Ordering::SeqCst);
    state.tx.lock().unwrap().take();
}

/// Where the voices of the live instrument are in their samples (none when nothing is armed).
#[tauri::command]
pub async fn live_playheads(state: State<'_, LiveState>) -> Result<Vec<live::Playhead>, String> {
    Ok(state.tx.lock().unwrap().as_ref().map(|(_, out)| out.playheads()).unwrap_or_default())
}

/// A key of the computer keyboard: note on with `velocity` 1..127, note off with 0. `async` like the other live
/// commands: a plain command runs on the main thread, and would wait while the window paints.
#[tauri::command]
pub async fn live_note(state: State<'_, LiveState>, note: u8, velocity: u8) -> Result<(), String> {
    let note = note.min(127);
    state.send(if velocity == 0 { LiveEvent::NoteOff { note } } else { LiveEvent::NoteOn { note, velocity: velocity.min(127), gain: None } });
    Ok(())
}

/// Releases every note (the window lost the focus: key-ups would be missed).
#[tauri::command]
pub async fn live_all_off(state: State<'_, LiveState>) -> Result<(), String> {
    state.send(LiveEvent::AllOff);
    Ok(())
}

use crate::midi_in::MidiState;

/// Emitted for every note received from the MIDI input (payload: `MidiNote`), to light the keyboard.
pub const EVT_MIDI_NOTE: &str = "midi-note";

/// A note from the MIDI input: velocity 0 = released; `note` null = every note released.
#[derive(Clone, serde::Serialize)]
pub struct MidiNote {
    pub note: Option<u8>,
    pub velocity: u8,
}

/// The MIDI input devices present.
#[tauri::command]
pub async fn list_midi_inputs() -> Result<Vec<String>, String> {
    blocking(crate::midi_in::list).await?
}

/// Opens the MIDI input called `name` (closing the one in use), or closes it with `None`. Its notes
/// play the armed instrument. Returns the device's full name.
#[tauri::command]
pub async fn open_midi_input(app: AppHandle, name: Option<String>) -> Result<Option<String>, String> {
    blocking(move || {
        let midi = app.state::<MidiState>();
        let Some(name) = name else {
            midi.close();
            return Ok(None);
        };
        let handle = app.clone();
        midi.open(&name, move |e| {
            let live = handle.state::<LiveState>();
            let e = match e {
                LiveEvent::NoteOn { note, velocity, .. } => LiveEvent::NoteOn { note, velocity, gain: Some(live.velocity_curve.lock().unwrap().gain(velocity)) },
                other => other,
            };
            live.send(e);
            let note = match e {
                LiveEvent::NoteOn { note, velocity, .. } => MidiNote { note: Some(note), velocity },
                LiveEvent::NoteOff { note } => MidiNote { note: Some(note), velocity: 0 },
                LiveEvent::AllOff => MidiNote { note: None, velocity: 0 },
                LiveEvent::Sustain { .. } => return,
            };
            let _ = handle.emit(EVT_MIDI_NOTE, note);
        })
        .map(Some)
    })
    .await?
}

/// How the MIDI keyboard's velocity sets the level of the notes it plays (Edit, Samples, Kit Generator).
#[tauri::command]
pub async fn set_velocity_curve(state: State<'_, LiveState>, curve: live::VelocityCurve) -> Result<(), String> {
    *state.velocity_curve.lock().unwrap() = curve;
    Ok(())
}

/// The MIDI input in use, if any.
#[tauri::command]
pub fn current_midi_input(midi: State<'_, MidiState>) -> Option<String> {
    midi.current()
}

/// The setup of a preset of the folder browsed (machine, FX, envelopes, LFOs…), for the Samples tool.
#[tauri::command]
pub async fn preset_setup(root: PathBuf, rel: String) -> Result<crate::preset_setup::PresetSetup, String> {
    blocking(move || library::preset_setup(&root, &rel)).await?
}

// ---- Record Test (record.rs) ----

use crate::record::{AudioInput, TestParams, TestProgress, TestResult};

/// Emitted while a record test runs (payload: `TestProgress`), about every 100 ms.
pub const EVT_RECORD_TEST_PROGRESS: &str = "record-test-progress";
/// Emitted once at the end (payload: `RecordTestDone`).
pub const EVT_RECORD_TEST_DONE: &str = "record-test-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordTestDone {
    Finished(TestResult),
    Failed { message: String },
}

#[tauri::command]
pub async fn list_midi_outputs() -> Result<Vec<String>, String> {
    blocking(crate::record::list_outputs).await?
}

#[tauri::command]
pub async fn list_audio_inputs() -> Result<Vec<AudioInput>, String> {
    blocking(crate::record::list_inputs).await?
}

/// Plays the test note on the MIDI output while recording the audio input, in a thread; the WAV goes
/// into `<app data dir>/record-tests/`.
#[tauri::command]
pub fn start_record_test(app: AppHandle, params: TestParams) -> Result<(), String> {
    crate::record::validate(&params)?;
    let dir = app.path().app_data_dir().map_err(|e| format!("no app data dir: {e}"))?.join("record-tests");
    std::thread::Builder::new()
        .name("record-test".into())
        .spawn(move || {
            let result = crate::record::run(&params, &dir, |p: &TestProgress| {
                let _ = app.emit(EVT_RECORD_TEST_PROGRESS, p);
            });
            let done = match result {
                Ok(r) => RecordTestDone::Finished(r),
                Err(message) => RecordTestDone::Failed { message },
            };
            let _ = app.emit(EVT_RECORD_TEST_DONE, done);
        })
        .map_err(|e| format!("cannot start the test: {e}"))?;
    Ok(())
}

// ---- Export folder watched for a render (render_watch.rs) ----

/// The render of a job in the DAW's export folder: the newest finished WAV written after `since`
/// (seconds since the epoch) and lasting at least `min_secs`; `None` while there is none.
#[tauri::command]
pub async fn find_render(dir: PathBuf, since: u64, min_secs: f64) -> Result<Option<crate::render_watch::FoundRender>, String> {
    blocking(move || crate::render_watch::find(&dir, since, min_secs, std::time::SystemTime::now())).await?
}

// ---- Edit: loops, waveform, live keyboard (loop_finder.rs, slot_audio.rs) ----

use crate::slot_audio::{self, EditCache, SlotPeaks};

/// A sustain loop for the sample at `path`, inside its trims; `None` when the sound has no held part.
#[tauri::command]
pub async fn find_loop(app: AppHandle, path: PathBuf, trim_start: Option<u64>, trim_end: Option<u64>, timbre: bool, min_loop_secs: f64) -> Result<Option<crate::loop_finder::LoopSuggestion>, String> {
    blocking(move || {
        let s = app.state::<EditCache>().slot(&path)?;
        Ok(crate::loop_finder::suggest_loop(&s.samples, s.channels, s.sample_rate, trim_start, trim_end, timbre, min_loop_secs))
    })
    .await?
}

/// The loop `start..end` of another layer carried over to the sample at `path` (zero crossings, trims, score).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn fit_loop(app: AppHandle, path: PathBuf, trim_start: Option<u64>, trim_end: Option<u64>, start: u64, end: u64, crossfade: u64, timbre: bool) -> Result<Option<crate::loop_finder::LoopSuggestion>, String> {
    blocking(move || {
        let s = app.state::<EditCache>().slot(&path)?;
        Ok(crate::loop_finder::fit_loop(&s.samples, s.channels, s.sample_rate, trim_start, trim_end, start, end, crossfade, timbre))
    })
    .await?
}

/// Plays the sample at `path` as `slot` (its loop and trims, saved or not) on a note held `held_secs`.
#[tauri::command]
pub async fn play_held(app: AppHandle, path: PathBuf, slot: crate::elmulti::SampleSlot, held_secs: f64, envelope: Option<sampler::Envelope>) -> Result<(), String> {
    let app2 = app.clone();
    let buf = blocking(move || {
        let loaded = app2.state::<EditCache>().slot(&path)?;
        Ok::<_, String>(sampler::render_held(&slot, &loaded, held_secs.clamp(0.5, 30.0), 0.3, envelope))
    })
    .await??;
    app.state::<Player>().play_buffer(2, sampler::OUT_RATE, buf, false, 0.0);
    Ok(())
}

/// The pitch the sample at `path` really plays at between its trims, against the key center `key_center`;
/// `None` when it has no clear pitch.
#[tauri::command]
pub async fn measure_tuning(app: AppHandle, path: PathBuf, trim_start: Option<u64>, trim_end: Option<u64>, key_center: f64) -> Result<Option<crate::tuning::Tuning>, String> {
    blocking(move || {
        let s = app.state::<EditCache>().slot(&path)?;
        Ok(crate::tuning::measure(&s.samples, s.channels, s.sample_rate, trim_start.unwrap_or(0), trim_end.unwrap_or(s.frames), key_center))
    })
    .await?
}

/// How loud the sample at `path` plays between its trims; `None` for silence.
#[tauri::command]
pub async fn measure_level(app: AppHandle, path: PathBuf, trim_start: Option<u64>, trim_end: Option<u64>) -> Result<Option<crate::tuning::Level>, String> {
    blocking(move || {
        let s = app.state::<EditCache>().slot(&path)?;
        Ok(crate::tuning::level(&s.samples, s.channels, s.sample_rate, trim_start.unwrap_or(0), trim_end.unwrap_or(s.frames)))
    })
    .await?
}

/// Where a loop point playback starts and how long its parts last (the front maps its position to frames).
#[derive(Debug, Clone, serde::Serialize)]
pub struct LoopPointPlay {
    pub start_frame: u64,
    pub pre_secs: f64,
    pub post_secs: f64,
    pub gap_secs: f64,
}

/// Plays the loop point of `slot` (sample at `path`) over and over until stopped: 2 s before the loop end,
/// the wrap, 2 s after the loop start, a short silence. `None` when the slot does not loop.
#[tauri::command]
pub async fn play_loop_point(app: AppHandle, path: PathBuf, slot: crate::elmulti::SampleSlot) -> Result<Option<LoopPointPlay>, String> {
    let app2 = app.clone();
    let point = blocking(move || {
        let loaded = app2.state::<EditCache>().slot(&path)?;
        Ok::<_, String>(sampler::render_loop_point(&slot, &loaded, 2.0, 2.0, 0.4))
    })
    .await??;
    let Some(p) = point else { return Ok(None) };
    let play = LoopPointPlay { start_frame: p.start_frame, pre_secs: p.pre_secs, post_secs: p.post_secs, gap_secs: p.gap_secs };
    app.state::<Player>().play_buffer(2, sampler::OUT_RATE, p.samples, true, 0.0);
    Ok(Some(play))
}

/// The waveform of frames `from..to` of the sample at `path`, in `points` columns.
#[tauri::command]
pub async fn slot_peaks(app: AppHandle, path: PathBuf, from: u64, to: u64, points: usize) -> Result<SlotPeaks, String> {
    blocking(move || { let s = app.state::<EditCache>().slot(&path)?; Ok(slot_audio::peaks(&s, from, to, points)) }).await?
}

/// `frame` moved onto the nearest rising zero crossing within `radius` frames of the sample at `path`.
#[tauri::command]
pub async fn snap_loop_point(app: AppHandle, path: PathBuf, frame: u64, radius: u64) -> Result<u64, String> {
    blocking(move || { let s = app.state::<EditCache>().slot(&path)?; Ok(slot_audio::snap_to_zero(&s, frame, radius)) }).await?
}

/// Arms the multi-sample open in Edit as it is on screen (unsaved loops and thresholds included), its
/// samples read from `dir`, every note shaped by `envelope` (listening only); called again after each
/// change, the instrument is swapped without a gap.
#[tauri::command]
pub async fn arm_elmulti(
    app: AppHandle,
    player: State<'_, Player>,
    state: State<'_, LiveState>,
    dir: PathBuf,
    multi: ElMulti,
    envelope: Option<sampler::Envelope>,
) -> Result<slot_audio::Armed, String> {
    let mine = state.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let (mut instrument, armed) = blocking(move || {
        let cache = app.state::<EditCache>();
        let mut last = std::time::Instant::now();
        let mut progress = |done: usize, total: usize, pending: &[String]| {
            // The first, the last, and about every 100 ms between.
            if done == 0 || done == total || last.elapsed().as_millis() >= 100 {
                last = std::time::Instant::now();
                let _ = app.emit(EVT_EDIT_ARM_PROGRESS, EditArmProgress { done, total, pending: pending.to_vec() });
            }
        };
        cache.with(&dir, |c| slot_audio::instrument(&multi, &dir, c, crate::slot_audio::live_max_bytes(), &mut progress))
    })
    .await??;
    instrument.envelope = envelope;
    install(&player, &state, instrument, mine).await?;
    Ok(armed)
}

use crate::normalize::{self, NormalizeOptions, NormalizeOutput, NormalizePlan, NormalizeProgress, NormalizeSource, NormalizeSummary};

/// Emitted while Normalize measures then writes (payload: `NormalizeProgress`).
pub const EVT_NORMALIZE_PROGRESS: &str = "normalize-progress";
/// Emitted once at the end of a run (payload: `NormalizeDone`).
pub const EVT_NORMALIZE_DONE: &str = "normalize-done";

#[derive(Clone, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NormalizeDone {
    Finished(NormalizeSummary),
    Failed { message: String },
}

/// Reads a `.elmulti` and measures the peak of every file it plays (`normalize-progress`, phase "Measuring").
#[tauri::command]
pub async fn inspect_normalize(app: AppHandle, path: PathBuf) -> Result<NormalizeSource, String> {
    blocking(move || {
        normalize::inspect(&path, |p: &NormalizeProgress| {
            let _ = app.emit(EVT_NORMALIZE_PROGRESS, p);
        })
        .map(|(_, s)| s)
    })
    .await?
}

/// The gains a run would apply to a measured multi-sample.
#[tauri::command]
pub fn plan_normalize(source: NormalizeSource, options: NormalizeOptions) -> NormalizePlan {
    normalize::plan(&source, options)
}

/// Measures again and writes in a thread: `normalize-progress`, then `normalize-done`.
#[tauri::command]
pub fn start_normalize(app: AppHandle, path: PathBuf, options: NormalizeOptions, output: NormalizeOutput) -> Result<(), String> {
    let written = match &output {
        NormalizeOutput::NewFolder { parent, .. } => parent.clone(),
        NormalizeOutput::InPlace => path.parent().ok_or("the .elmulti has no parent folder")?.to_path_buf(),
    };
    crate::backup::require_writable(&written)?;
    std::thread::Builder::new()
        .name("normalize".into())
        .spawn(move || {
            let result = normalize::run(&path, options, &output, |p: &NormalizeProgress| {
                let _ = app.emit(EVT_NORMALIZE_PROGRESS, p);
            });
            touched(&app, &written);
            if matches!(output, NormalizeOutput::InPlace) {
                // The files were rewritten: what Edit and Preview decoded from them is stale.
                app.state::<EditCache>().forget();
                let state = app.state::<PreviewState>();
                let mut preview = state.inner.lock().unwrap();
                preview.slots.remove(&path);
                preview.renders.retain(|k, _| k.path != path);
            }
            let done = match result {
                Ok(summary) => NormalizeDone::Finished(summary),
                Err(message) => NormalizeDone::Failed { message },
            };
            let _ = app.emit(EVT_NORMALIZE_DONE, done);
        })
        .map(|_| ())
        .map_err(|e| format!("cannot spawn normalize thread: {e}"))
}
