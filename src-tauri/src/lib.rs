pub mod audio;
pub mod backup;
pub mod commands;
pub mod convert;
pub mod decode;
pub mod elmulti;
pub mod file_index;
pub mod generate;
pub mod health;
pub mod jobs;
pub mod keyboard;
pub mod kit;
pub mod library;
pub mod live;
pub mod loop_finder;
pub mod slot_audio;
pub mod tuning;
pub mod loop_hint;
pub mod midi;
pub mod midi_in;
pub mod notes;
pub mod plan;
pub mod preset_setup;
pub mod presets;
pub mod relink;
pub mod share;
pub mod render_watch;
pub mod project;
pub mod read_cache;
pub mod record;
pub mod sampler;
pub mod slice;
pub mod sst;
pub mod storage;
pub mod templates;
pub mod normalize;
pub mod thin;
pub mod tvpst;
pub mod wal;
pub mod wav;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_drag::init())
        .manage(audio::Player::spawn())
        .manage(backup::BackupControl::default())
        .manage(convert::ConvertControl::default())
        .manage(share::ShareControl::default())
        .manage(commands::PreviewState::default())
        .manage(commands::AuditionState::default())
        .manage(commands::LiveState::default())
        .manage(kit::KitCache::default())
        .manage(file_index::IndexState::default())
        .manage(read_cache::ReadCache::default())
        .manage(commands::HealthState::default())
        .manage(slot_audio::EditCache::default())
        .manage(midi_in::MidiState::default())
        .setup(|app| {
            use tauri::Manager;
            if let Ok(dir) = app.path().app_config_dir() {
                app.state::<file_index::IndexState>().use_counts_file(dir.join("index_counts.json"));
            }
            if let Ok(dir) = app.path().app_cache_dir() {
                app.state::<read_cache::ReadCache>().use_file(dir.join("projects.json"));
            }
            let handle = app.handle().clone();
            app.state::<file_index::IndexState>().on_walk(move |p| {
                use tauri::Emitter;
                let _ = handle.emit(commands::EVT_INDEX_PROGRESS, p);
            });
            let handle = app.handle().clone();
            app.state::<file_index::IndexState>().on_change(move |root| {
                use tauri::Emitter;
                let _ = handle.emit(commands::EVT_INDEX_CHANGED, root);
                commands::card_index_changed(&handle, root);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::default_params,
            commands::compute_plan,
            commands::list_jobs,
            commands::create_job,
            commands::delete_job,
            commands::mark_job_sliced,
            commands::inspect_wav,
            commands::start_slice,
            commands::list_renders,
            commands::play_sample,
            commands::stop_playback,
            commands::set_master_volume,
            commands::playback_position,
            commands::load_elmulti,
            commands::save_elmulti,
            commands::save_elmulti_as,
            commands::sample_info,
            commands::find_loop,
            commands::fit_loop,
            commands::play_held,
            commands::play_loop_point,
            commands::measure_tuning,
            commands::measure_level,
            commands::slot_peaks,
            commands::snap_loop_point,
            commands::arm_elmulti,
            commands::live_playheads,
            commands::list_presets,
            commands::save_preset,
            commands::delete_preset,
            commands::save_last_params,
            commands::load_last_params,
            commands::detect_sd_cards,
            commands::validate_card,
            commands::is_read_only,
            commands::keyboard_layout,
            commands::scan_backup,
            commands::start_backup,
            commands::cancel_backup,
            commands::load_card,
            commands::save_card,
            commands::load_backup_settings,
            commands::save_backup_settings,
            commands::start_storage_scan,
            commands::list_projects,
            commands::inspect_project,
            commands::duplicate_project,
            commands::rename_project,
            commands::active_project,
            commands::last_card_check,
            commands::list_samples,
            commands::sample_metas,
            commands::used_samples,
            commands::audition_sample,
            commands::seek_audition,
            commands::stop_audition,
            commands::arm_preset,
            commands::preset_setup,
            commands::disarm_live,
            commands::kit_pool,
            commands::arm_kit,
            commands::preload_kits,
            commands::save_kit,
            commands::live_note,
            commands::live_all_off,
            commands::list_midi_inputs,
            commands::open_midi_input,
            commands::current_midi_input,
            commands::set_velocity_curve,
            commands::set_audition_loop,
            commands::index_card,
            commands::scan_junk,
            commands::relink_plan,
            commands::relink_project,
            commands::share_plan,
            commands::start_share,
            commands::cancel_share,
            commands::delete_junk,
            commands::plan_convert_48k,
            commands::start_convert_48k,
            commands::cancel_convert_48k,
            commands::list_elmultis,
            commands::list_preview_templates,
            commands::preview_sequence,
            commands::start_preview,
            commands::replay_preview,
            commands::seek_preview,
            commands::export_preview,
            commands::inspect_normalize,
            commands::plan_normalize,
            commands::start_normalize,
            commands::thin_levels,
            commands::inspect_thin,
            commands::plan_thin,
            commands::start_thin,
            commands::list_midi_outputs,
            commands::list_audio_inputs,
            commands::start_record_test,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
