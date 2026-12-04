use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::db::{self, FolderRow, TagRow, VideoRow};
use crate::state::AppState;
use crate::transcode::{self, CacheInfo, PlaybackInfo};
use crate::update::{self, UpdateInfo};
use crate::{scanner, thumbs, tools};

type St<'a> = State<'a, Arc<AppState>>;
type CmdResult<T> = Result<T, String>;

fn e<E: std::fmt::Display>(err: E) -> String {
    err.to_string()
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub skip_seconds: i64,
    pub cache_dir: String,
    pub cache_max_gb: f64,
    pub ffmpeg_dir: String,
    /// Check GitHub for a newer release at startup (default on).
    #[serde(default = "default_true")]
    pub auto_update_check: bool,
}

fn default_true() -> bool {
    true
}

fn read_settings(st: &AppState) -> Settings {
    Settings {
        skip_seconds: st.skip_seconds(),
        cache_dir: st.cache_dir().to_string_lossy().to_string(),
        cache_max_gb: st.cache_max_gb(),
        ffmpeg_dir: st.setting("ffmpeg_dir").unwrap_or_default(),
        auto_update_check: st.setting("auto_update_check").as_deref() != Some("0"),
    }
}

/// The app version from tauri.conf.json. Debug builds can pretend to be
/// another version with MIKURA_VERSION_OVERRIDE (to test the update notice).
fn app_version(app: &AppHandle) -> String {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("MIKURA_VERSION_OVERRIDE") {
        return v;
    }
    app.package_info().version.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    base_url: String,
    token: String,
    settings: Settings,
    ffmpeg: Option<String>,
    ffprobe: Option<String>,
    data_dir: String,
    scanning: bool,
    app_version: String,
}

#[tauri::command]
pub fn bootstrap(app: AppHandle, st: St) -> Bootstrap {
    Bootstrap {
        app_version: app_version(&app),
        base_url: st.base_url(),
        token: st.token.clone(),
        settings: read_settings(&st),
        ffmpeg: tools::find(&st, "ffmpeg").map(|p| p.to_string_lossy().to_string()),
        ffprobe: tools::find(&st, "ffprobe").map(|p| p.to_string_lossy().to_string()),
        data_dir: st.data_dir.to_string_lossy().to_string(),
        scanning: st.scanning.load(Ordering::SeqCst),
    }
}

#[tauri::command]
pub fn save_settings(st: St, settings: Settings) -> CmdResult<Settings> {
    let skip = settings.skip_seconds.clamp(1, 15);
    let max = settings.cache_max_gb.clamp(1.0, 100_000.0);
    let cache_dir = settings.cache_dir.trim().to_string();
    if !cache_dir.is_empty() {
        std::fs::create_dir_all(&cache_dir).map_err(|err| format!("キャッシュフォルダを作れません: {err}"))?;
    }
    {
        let conn = st.conn();
        db::set_setting(&conn, "skip_seconds", &skip.to_string()).map_err(e)?;
        db::set_setting(&conn, "cache_max_gb", &max.to_string()).map_err(e)?;
        db::set_setting(&conn, "cache_dir", &cache_dir).map_err(e)?;
        db::set_setting(&conn, "ffmpeg_dir", settings.ffmpeg_dir.trim()).map_err(e)?;
        db::set_setting(&conn, "auto_update_check", if settings.auto_update_check { "1" } else { "0" })
            .map_err(e)?;
    }
    Ok(read_settings(&st))
}

/// Ask GitHub for the latest release and compare it with this app's version.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> UpdateInfo {
    let current = app_version(&app);
    let fallback = current.clone();
    tauri::async_runtime::spawn_blocking(move || update::check(&current))
        .await
        .unwrap_or_else(|err| UpdateInfo {
            current: fallback,
            latest: None,
            newer: false,
            url: update::RELEASES_PAGE.to_string(),
            published_at: None,
            error: Some(err.to_string()),
        })
}

/// Open this repository's release page in the default browser.
#[tauri::command]
pub fn open_release_page(app: AppHandle, url: String) -> CmdResult<()> {
    if !update::is_release_url(&url) {
        return Err("このアドレスは開けません".into());
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_url(url, None::<&str>).map_err(e)
}

#[tauri::command]
pub fn list_videos(st: St) -> CmdResult<Vec<VideoRow>> {
    db::list_videos(&st.conn(), st.hevc_ok()).map_err(e)
}

/// The frontend reports what the WebView can decode (checked with canPlayType).
#[tauri::command]
pub fn set_capabilities(st: St, hevc: bool) {
    #[cfg(debug_assertions)]
    println!("webview hevc support: {hevc}");
    st.set_hevc_ok(hevc);
}

#[tauri::command]
pub fn video_probe_json(st: St, id: i64) -> CmdResult<Option<String>> {
    st.conn()
        .query_row("SELECT probe_json FROM videos WHERE id=?1", [id], |r| r.get(0))
        .map_err(e)
}

#[tauri::command]
pub fn list_folders(st: St) -> CmdResult<Vec<FolderRow>> {
    db::list_folders(&st.conn()).map_err(e)
}

#[tauri::command]
pub fn add_folder(app: AppHandle, st: St, path: String) -> CmdResult<()> {
    let path = path.trim().trim_end_matches(['\\', '/']).to_string();
    if !Path::new(&path).is_dir() {
        return Err("フォルダが見つかりません".into());
    }
    st.conn()
        .execute("INSERT OR IGNORE INTO folders(path) VALUES (?1)", [&path])
        .map_err(e)?;
    scanner::spawn_scan(app, st.inner().clone());
    Ok(())
}

#[tauri::command]
pub fn remove_folder(st: St, id: i64) -> CmdResult<()> {
    let conn = st.conn();
    let files: Vec<(i64, Option<String>)> = {
        let mut stmt = conn
            .prepare(
                "SELECT v.id, t.path FROM videos v LEFT JOIN transcodes t ON t.video_id=v.id
                 WHERE v.folder_id=?1",
            )
            .map_err(e)?;
        let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?;
        rows.filter_map(Result::ok).collect()
    };
    for (vid, cached) in files {
        if let Some(p) = cached {
            let _ = std::fs::remove_file(p);
        }
        let _ = std::fs::remove_file(thumbs::thumb_file(&st, vid));
    }
    conn.execute("DELETE FROM folders WHERE id=?1", [id]).map_err(e)?;
    conn.execute("DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM video_tags)", [])
        .map_err(e)?;
    Ok(())
}

#[tauri::command]
pub fn set_folder_enabled(app: AppHandle, st: St, id: i64, enabled: bool) -> CmdResult<()> {
    st.conn()
        .execute("UPDATE folders SET enabled=?2 WHERE id=?1", params![id, enabled])
        .map_err(e)?;
    if enabled {
        scanner::spawn_scan(app, st.inner().clone());
    }
    Ok(())
}

#[tauri::command]
pub fn start_scan(app: AppHandle, st: St) {
    scanner::spawn_scan(app, st.inner().clone());
}

#[tauri::command]
pub fn set_favorite(st: St, id: i64, favorite: bool) -> CmdResult<()> {
    st.conn()
        .execute("UPDATE videos SET favorite=?2 WHERE id=?1", params![id, favorite])
        .map_err(e)?;
    Ok(())
}

#[tauri::command]
pub fn list_tags(st: St) -> CmdResult<Vec<TagRow>> {
    db::list_tags(&st.conn()).map_err(e)
}

#[tauri::command]
pub fn add_tag(st: St, video_id: i64, name: String) -> CmdResult<i64> {
    let name = name.trim();
    if name.is_empty() {
        return Err("タグ名が空です".into());
    }
    db::add_tag(&st.conn(), video_id, name).map_err(e)
}

#[tauri::command]
pub fn remove_tag(st: St, video_id: i64, tag_id: i64) -> CmdResult<()> {
    db::remove_tag(&st.conn(), video_id, tag_id).map_err(e)
}

#[tauri::command]
pub fn prepare_playback(app: AppHandle, st: St, id: i64) -> PlaybackInfo {
    transcode::prepare(&app, st.inner(), id)
}

#[tauri::command]
pub fn save_position(st: St, id: i64, position: f64, duration: f64) -> CmdResult<()> {
    db::save_position(&st.conn(), id, position, duration).map_err(e)
}

#[tauri::command]
pub fn cache_info(st: St) -> CacheInfo {
    transcode::cache_info(&st)
}

#[tauri::command]
pub fn clear_cache(st: St) -> CmdResult<()> {
    transcode::clear_cache(&st).map_err(e)
}

#[tauri::command]
pub fn reveal_in_explorer(st: St, id: i64) -> CmdResult<()> {
    let path: String = st
        .conn()
        .query_row("SELECT path FROM videos WHERE id=?1", [id], |r| r.get(0))
        .map_err(e)?;
    reveal_command(&path).spawn().map_err(e)?;
    Ok(())
}

/// `explorer.exe /select,"<path>"`. Passed as a raw argument: `Command::arg`
/// would quote the whole `/select,...` token when the path has spaces, and
/// Explorer then ignores it and opens its default folder.
fn reveal_command(path: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let path = path.replace('/', "\\");
    let mut cmd = std::process::Command::new("explorer.exe");
    cmd.raw_arg(format!("/select,\"{path}\""));
    cmd
}

/// Move a video file to the Recycle Bin and drop it from the library.
/// A file that is already gone (listed as missing) is only removed from the library.
#[tauri::command]
pub async fn delete_video(st: St<'_>, id: i64) -> CmdResult<()> {
    let st: Arc<AppState> = st.inner().clone();
    tauri::async_runtime::spawn_blocking(move || delete_video_blocking(&st, id))
        .await
        .map_err(e)?
}

fn delete_video_blocking(st: &AppState, id: i64) -> CmdResult<()> {
    let (path, cached): (String, Option<String>) = st
        .conn()
        .query_row(
            "SELECT v.path, t.path FROM videos v LEFT JOIN transcodes t ON t.video_id=v.id
             WHERE v.id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(e)?;
    let file = Path::new(&path);
    if file.exists() {
        crate::recycle::recycle(file)?;
        if file.exists() {
            return Err("ごみ箱に移動できませんでした（ファイルが残っています）".into());
        }
    }
    if let Some(p) = cached {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_file(thumbs::thumb_file(st, id));
    let conn = st.conn();
    conn.execute("DELETE FROM videos WHERE id=?1", [id]).map_err(e)?;
    conn.execute("DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM video_tags)", [])
        .map_err(e)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::reveal_command;

    #[test]
    fn reveal_passes_quoted_path_unescaped() {
        let cmd = reveal_command("E:/EXT_DATA/My Videos/a, b.mp4");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, [r#"/select,"E:\EXT_DATA\My Videos\a, b.mp4""#]);
    }

    /// Opens a real Explorer window, so it only runs on request:
    /// `MIKURA_REVEAL_TEST_PATH=<file> cargo test --release -- --ignored reveal_opens_explorer`.
    #[test]
    #[ignore]
    fn reveal_opens_explorer() {
        let path = std::env::var("MIKURA_REVEAL_TEST_PATH").expect("MIKURA_REVEAL_TEST_PATH");
        reveal_command(&path).spawn().unwrap();
    }
}
