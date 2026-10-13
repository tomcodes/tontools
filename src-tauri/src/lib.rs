pub mod audio;
pub mod commands;
pub mod elmulti;
pub mod generate;
pub mod loop_finder;
pub mod midi;
pub mod notes;
pub mod plan;
pub mod presets;
pub mod slice;
pub mod wav;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(audio::Player::spawn())
        .invoke_handler(tauri::generate_handler![
            commands::default_params,
            commands::compute_plan,
            commands::generate_files,
            commands::load_plan,
            commands::inspect_wav,
            commands::start_slice,
            commands::play_sample,
            commands::stop_playback,
            commands::load_elmulti,
            commands::save_elmulti,
            commands::sample_info,
            commands::list_presets,
            commands::save_preset,
            commands::delete_preset,
            commands::save_last_params,
            commands::load_last_params,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
