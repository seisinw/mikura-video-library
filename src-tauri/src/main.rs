#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod db;
mod probe;
mod recycle;
mod scanner;
mod server;
mod state;
mod thumbs;
mod tools;
mod transcode;
mod update;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::anyhow;
use tauri::Manager;

use state::AppState;

fn writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-test");
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

const DATA_DIR_NAME: &str = "mikura-video-library";
/// Folder name used before the app was renamed (v0.1.0 as "Video Library").
const LEGACY_DATA_DIR_NAME: &str = "video-library";

struct DataDir {
    path: PathBuf,
    /// Keep the WebView2 profile inside the data folder too.
    own_webview: bool,
    /// The legacy folder this one was moved from, if a move happened now.
    migrated_from: Option<PathBuf>,
}

/// Where to keep the DB, thumbnails and cache.
/// 1. `MIKURA_DATA_DIR` if set
/// 2. `%APPDATA%\mikura-video-library` if it can be written
///    (on first run, `%APPDATA%\video-library` from the old name is moved here)
/// 3. otherwise `data\` next to the exe (portable use, or environments where
///    the exe is not allowed to write to AppData)
fn pick_data_dir(app_data: Option<PathBuf>) -> DataDir {
    if let Some(d) = std::env::var_os("MIKURA_DATA_DIR") {
        return DataDir { path: PathBuf::from(d), own_webview: true, migrated_from: None };
    }
    if let Some(base) = app_data {
        let dir = base.join(DATA_DIR_NAME);
        let legacy = base.join(LEGACY_DATA_DIR_NAME);
        let mut migrated_from = None;
        if !dir.exists() && legacy.join("library.db").is_file() && std::fs::rename(&legacy, &dir).is_ok() {
            migrated_from = Some(legacy);
        }
        if writable(&dir) {
            return DataDir { path: dir, own_webview: false, migrated_from };
        }
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    DataDir { path: exe_dir.join("data"), own_webview: true, migrated_from: None }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let DataDir { path: data_dir, own_webview: own_webview_dir, migrated_from } =
                pick_data_dir(app.path().data_dir().ok());

            // The main window is created here (config has "create": false) so the
            // WebView2 profile can follow the data folder when it is not the default.
            let win_cfg = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "main")
                .cloned()
                .ok_or_else(|| anyhow!("main window config missing"))?;
            let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &win_cfg)?;
            if own_webview_dir {
                builder = builder.data_directory(data_dir.join("webview"));
            }
            builder.build()?;

            let resource_dir = app.path().resource_dir().ok();
            let st = Arc::new(
                AppState::new(data_dir.clone(), resource_dir)
                    .map_err(|e| anyhow!("データフォルダを開けません: {}: {e:#}", data_dir.display()))?,
            );
            if let Some(old) = migrated_from {
                // Paths stored in the DB still point into the old folder.
                db::rebase_paths(&st.conn(), &old.to_string_lossy(), &data_dir.to_string_lossy())
                    .map_err(|e| anyhow!("旧データの引き継ぎに失敗しました: {e:#}"))?;
            }
            let port = server::start(st.clone()).map_err(|e| anyhow!("動画配信サーバーを起動できません: {e:#}"))?;
            st.set_port(port);
            #[cfg(debug_assertions)]
            println!("media server: {}/media/<id>?t={}", st.base_url(), st.token);
            app.manage(st.clone());
            scanner::spawn_scan(app.handle().clone(), st);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::save_settings,
            commands::list_videos,
            commands::set_capabilities,
            commands::video_probe_json,
            commands::list_folders,
            commands::add_folder,
            commands::remove_folder,
            commands::set_folder_enabled,
            commands::start_scan,
            commands::set_favorite,
            commands::list_tags,
            commands::add_tag,
            commands::remove_tag,
            commands::prepare_playback,
            commands::save_position,
            commands::cache_info,
            commands::clear_cache,
            commands::reveal_in_explorer,
            commands::delete_video,
            commands::check_update,
            commands::open_release_page,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
