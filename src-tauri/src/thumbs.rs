use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use rusqlite::params;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::state::AppState;
use crate::tools;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ThumbEvent {
    id: i64,
    remaining: usize,
}

pub fn thumb_file(st: &AppState, id: i64) -> std::path::PathBuf {
    st.thumbs_dir().join(format!("{id}.jpg"))
}

/// Generate missing thumbnails in the background (one pass).
pub fn spawn(app: AppHandle, st: Arc<AppState>) {
    if st.thumbs_running.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        run(&app, &st);
        st.thumbs_running.store(false, Ordering::SeqCst);
    });
}

fn run(app: &AppHandle, st: &Arc<AppState>) {
    let Some(ffmpeg) = tools::find(st, "ffmpeg") else { return };
    let dir = st.thumbs_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let todo: Vec<(i64, String, Option<f64>)> = {
        let conn = st.conn();
        let Ok(mut stmt) = conn.prepare(
            "SELECT v.id, v.path, v.duration_sec FROM videos v JOIN folders f ON f.id=v.folder_id
             WHERE f.enabled=1 AND v.thumb_path IS NULL AND v.missing=0 AND v.probed=1 ORDER BY v.id",
        ) else {
            return;
        };
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
        match rows {
            Ok(r) => r.filter_map(Result::ok).collect(),
            Err(_) => return,
        }
    };
    let queue = Mutex::new(todo);
    std::thread::scope(|s| {
        for _ in 0..2 {
            s.spawn(|| loop {
                let (item, remaining) = {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    let it = q.pop();
                    (it, q.len())
                };
                let Some((id, path, duration)) = item else { break };
                let out = thumb_file(st, id);
                let at = duration.map(|d| d * 0.1).unwrap_or(5.0).max(0.0);
                let ok = make(&ffmpeg, &path, at, &out) || (at > 0.0 && make(&ffmpeg, &path, 0.0, &out));
                let stored = if ok { out.to_string_lossy().to_string() } else { String::new() };
                let _ = st.conn().execute("UPDATE videos SET thumb_path=?2 WHERE id=?1", params![id, stored]);
                if ok {
                    let _ = app.emit("thumb-ready", ThumbEvent { id, remaining });
                }
            });
        }
    });
}

fn make(ffmpeg: &std::path::Path, input: &str, at: f64, out: &std::path::Path) -> bool {
    let status = tools::command(ffmpeg)
        .args(["-hide_banner", "-nostdin", "-y", "-v", "error", "-ss"])
        .arg(format!("{at:.2}"))
        .args(["-i", input, "-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "4"])
        .arg(out)
        .status();
    matches!(status, Ok(s) if s.success()) && out.is_file()
}
