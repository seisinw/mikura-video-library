use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::db::{self, now};
use crate::state::AppState;
use crate::tools;

/// Can the WebView decode this video codec? HEVC depends on the machine,
/// so the frontend reports it at startup (`hevc_ok`).
fn video_playable(video: Option<&str>, hevc_ok: bool) -> bool {
    video == Some("h264") || (hevc_ok && video == Some("hevc"))
}

/// Can the WebView play this file as-is? (MP4 + H.264[/HEVC] + AAC/MP3/no audio)
pub fn needs_transcode(
    probed: bool,
    container: Option<&str>,
    video: Option<&str>,
    audio: Option<&str>,
    hevc_ok: bool,
) -> bool {
    let mp4 = matches!(container, Some("mp4") | Some("m4v"));
    if !probed {
        return !mp4; // best guess until ffprobe has run
    }
    let audio_ok = matches!(audio, None | Some("aac") | Some("mp3"));
    !(mp4 && video_playable(video, hevc_ok) && audio_ok)
}

/// Copy the video stream when the WebView can decode it; otherwise re-encode to H.264.
pub fn video_args(video: Option<&str>, hevc_ok: bool) -> &'static [&'static str] {
    if video_playable(video, hevc_ok) {
        &["-c:v", "copy"]
    } else {
        &["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"]
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackInfo {
    pub status: &'static str, // ready | converting | error
    pub url: Option<String>,
    pub progress: f64,
    pub message: Option<String>,
}

impl PlaybackInfo {
    fn error(msg: impl Into<String>) -> Self {
        Self { status: "error", url: None, progress: 0.0, message: Some(msg.into()) }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ProgressEvent {
    id: i64,
    progress: f64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DoneEvent {
    id: i64,
    ok: bool,
    message: Option<String>,
}

fn cached_path(conn: &Connection, id: i64) -> Option<PathBuf> {
    conn.query_row("SELECT path FROM transcodes WHERE video_id=?1", [id], |r| r.get::<_, String>(0))
        .optional()
        .ok()
        .flatten()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

/// The file the media server should stream for this video, if it is playable now.
pub fn media_path(st: &AppState, id: i64) -> Option<PathBuf> {
    let conn = st.conn();
    let info = db::media_info(&conn, id).ok()??;
    if needs_transcode_info(st, &info) {
        cached_path(&conn, id)
    } else {
        Some(PathBuf::from(info.path))
    }
}

fn needs_transcode_info(st: &AppState, info: &db::MediaInfo) -> bool {
    needs_transcode(
        info.probed,
        info.container.as_deref(),
        info.video_codec.as_deref(),
        info.audio_codec.as_deref(),
        st.hevc_ok(),
    )
}

pub fn media_url(st: &AppState, id: i64) -> String {
    format!("{}/media/{}?t={}", st.base_url(), id, st.token)
}

pub fn prepare(app: &AppHandle, st: &Arc<AppState>, id: i64) -> PlaybackInfo {
    let info = match db::media_info(&st.conn(), id) {
        Ok(Some(i)) => i,
        _ => return PlaybackInfo::error("動画が見つかりません"),
    };
    if info.missing || !Path::new(&info.path).is_file() {
        return PlaybackInfo::error("ファイルが見つかりません（移動または削除された可能性があります）");
    }
    let ready = PlaybackInfo { status: "ready", url: Some(media_url(st, id)), progress: 1.0, message: None };
    if !needs_transcode_info(st, &info) {
        return ready;
    }
    {
        let conn = st.conn();
        if cached_path(&conn, id).is_some() {
            let _ = conn.execute("UPDATE transcodes SET last_access=?2 WHERE video_id=?1", params![id, now()]);
            return ready;
        }
    }
    {
        let mut jobs = st.jobs();
        if let Some(p) = jobs.get(&id) {
            return PlaybackInfo { status: "converting", url: None, progress: *p, message: None };
        }
        let Some(ffmpeg) = tools::find(st, "ffmpeg") else {
            return PlaybackInfo::error("ffmpeg が見つかりません（設定で ffmpeg のフォルダを指定してください）");
        };
        jobs.insert(id, 0.0);
        let (app, st) = (app.clone(), st.clone());
        std::thread::spawn(move || {
            let result = run_job(&app, &st, id, &ffmpeg, &info);
            st.jobs().remove(&id);
            let ev = match result {
                Ok(()) => DoneEvent { id, ok: true, message: None },
                Err(e) => DoneEvent { id, ok: false, message: Some(e.to_string()) },
            };
            let _ = app.emit("transcode-done", ev);
        });
    }
    PlaybackInfo { status: "converting", url: None, progress: 0.0, message: None }
}

fn run_job(app: &AppHandle, st: &Arc<AppState>, id: i64, ffmpeg: &Path, info: &db::MediaInfo) -> anyhow::Result<()> {
    let dir = st.cache_dir();
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!("{id}.part.mp4"));
    let out = dir.join(format!("{id}.mp4"));

    let mut cmd = tools::command(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-y", "-v", "error", "-i", &info.path]);
    cmd.args(["-map", "0:v:0", "-map", "0:a:0?"]);
    cmd.args(video_args(info.video_codec.as_deref(), st.hevc_ok()));
    cmd.args(["-c:a", "aac", "-b:a", "192k", "-ac", "2", "-sn", "-dn"]);
    cmd.args(["-movflags", "+faststart", "-progress", "pipe:1", "-nostats"]);
    cmd.arg(&tmp);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn()?;

    let mut stderr = child.stderr.take().expect("stderr");
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let duration = info.duration_sec.unwrap_or(0.0);
    let mut last = -1.0;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
                if duration > 0.0 {
                    let p = (us / 1_000_000.0 / duration).clamp(0.0, 0.99);
                    if p - last >= 0.01 {
                        last = p;
                        st.jobs().insert(id, p);
                        let _ = app.emit("transcode-progress", ProgressEvent { id, progress: p });
                    }
                }
            }
        }
    }
    let status = child.wait()?;
    let err_text = err_reader.join().unwrap_or_default();
    if !status.success() {
        let _ = std::fs::remove_file(&tmp);
        let tail: String = err_text.lines().rev().take(3).collect::<Vec<_>>().join(" / ");
        anyhow::bail!("変換に失敗しました: {tail}");
    }
    let _ = std::fs::remove_file(&out);
    std::fs::rename(&tmp, &out)?;
    let size = std::fs::metadata(&out)?.len() as i64;
    // Read settings before locking the DB: the Mutex is not re-entrant.
    let max = (st.cache_max_gb() * 1024.0 * 1024.0 * 1024.0) as i64;
    {
        let conn = st.conn();
        conn.execute(
            "INSERT INTO transcodes(video_id, path, size, last_access) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(video_id) DO UPDATE SET path=excluded.path, size=excluded.size,
                                                 last_access=excluded.last_access",
            params![id, out.to_string_lossy(), size, now()],
        )?;
        for p in evict(&conn, max, id)? {
            let _ = std::fs::remove_file(p);
        }
    }
    let _ = app.emit("library-changed", ());
    Ok(())
}

/// Drop least recently used conversions until the cache fits in `max_bytes`.
/// Returns the files to delete. `keep` is never evicted.
pub fn evict(conn: &Connection, max_bytes: i64, keep: i64) -> rusqlite::Result<Vec<String>> {
    let rows: Vec<(i64, String, i64)> = {
        let mut stmt = conn.prepare("SELECT video_id, path, size FROM transcodes ORDER BY last_access ASC")?;
        let r = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        r.collect::<rusqlite::Result<_>>()?
    };
    let mut total: i64 = rows.iter().map(|r| r.2).sum();
    let mut removed = Vec::new();
    for (vid, path, size) in rows {
        if total <= max_bytes {
            break;
        }
        if vid == keep {
            continue;
        }
        conn.execute("DELETE FROM transcodes WHERE video_id=?1", [vid])?;
        total -= size;
        removed.push(path);
    }
    Ok(removed)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheInfo {
    pub dir: String,
    pub used_bytes: i64,
    pub files: i64,
    pub max_gb: f64,
}

pub fn cache_info(st: &AppState) -> CacheInfo {
    let (used, files) = st
        .conn()
        .query_row("SELECT coalesce(sum(size),0), count(*) FROM transcodes", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap_or((0, 0));
    CacheInfo { dir: st.cache_dir().to_string_lossy().to_string(), used_bytes: used, files, max_gb: st.cache_max_gb() }
}

pub fn clear_cache(st: &AppState) -> anyhow::Result<()> {
    let running: Vec<i64> = st.jobs().keys().copied().collect();
    let conn = st.conn();
    let rows: Vec<(i64, String)> = {
        let mut stmt = conn.prepare("SELECT video_id, path FROM transcodes")?;
        let r = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        r.collect::<rusqlite::Result<_>>()?
    };
    for (id, path) in rows {
        if running.contains(&id) {
            continue;
        }
        let _ = std::fs::remove_file(&path);
        conn.execute("DELETE FROM transcodes WHERE video_id=?1", [id])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_conn;

    #[test]
    fn decides_what_to_convert() {
        assert!(!needs_transcode(true, Some("mp4"), Some("h264"), Some("aac"), false));
        assert!(!needs_transcode(true, Some("mp4"), Some("h264"), None, false));
        assert!(needs_transcode(true, Some("mkv"), Some("h264"), Some("ac3"), false));
        assert!(needs_transcode(true, Some("mp4"), Some("h264"), Some("ac3"), false));
        assert!(needs_transcode(true, Some("mp4"), Some("hevc"), Some("aac"), false));
        assert!(!needs_transcode(true, Some("mp4"), Some("hevc"), Some("aac"), true));
        assert!(!needs_transcode(false, Some("mp4"), None, None, false));
        assert!(needs_transcode(false, Some("mkv"), None, None, false));
        assert_eq!(video_args(Some("h264"), false), &["-c:v", "copy"]);
        assert_eq!(video_args(Some("hevc"), false)[1], "libx264");
        assert_eq!(video_args(Some("hevc"), true), &["-c:v", "copy"]);
    }

    #[test]
    fn evicts_oldest_first_but_keeps_current() {
        let conn = test_conn();
        conn.execute("INSERT INTO folders(path) VALUES ('r')", []).unwrap();
        for i in 1..=3 {
            conn.execute(
                "INSERT INTO videos(folder_id, path, file_name, size, mtime, added_at) VALUES (1, ?1, ?1, 1, 1, 1)",
                [format!("v{i}")],
            )
            .unwrap();
        }
        conn.execute("INSERT INTO transcodes VALUES (1, 'a', 100, 1)", []).unwrap();
        conn.execute("INSERT INTO transcodes VALUES (2, 'b', 100, 3)", []).unwrap();
        conn.execute("INSERT INTO transcodes VALUES (3, 'c', 100, 2)", []).unwrap();
        // keep=1 (oldest) must survive; next oldest is 3 ('c')
        let removed = evict(&conn, 200, 1).unwrap();
        assert_eq!(removed, vec!["c".to_string()]);
    }
}
