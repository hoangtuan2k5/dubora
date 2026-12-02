mod commands;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Config `maximized: true` can fail on some Windows builds; force it on launch.
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.maximize();
            }
            commands::initialize_turbo_warm(app.handle());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                let _ = commands::cancel_dub();
                dubora_core::tts_vieneu_turbo::shutdown_keep_loaded();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::get_turbo_warm_status,
            commands::save_config,
            commands::remove_deleted_from_playlists,
            commands::scan_videos,
            commands::rename_video,
            commands::delete_video,
            commands::get_video_playback,
            commands::get_live_playback,
            commands::set_live_save,
            commands::decide_live_save,
            commands::close_live_playback,
            commands::finish_live_playback,
            commands::import_youtube,
            commands::list_voices,
            commands::default_azure_voice,
            commands::preview_vieneu,
            commands::start_dub,
            commands::cancel_dub,
            commands::get_ffmpeg_status,
            commands::open_path,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Dubora");
}
