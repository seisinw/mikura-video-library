use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use walkdir::WalkDir;

use crate::db::now;
use crate::probe;
use crate::state::AppState;
use crate::{thumbs, tools};

/// Extensions listed in the library. Anything other than MP4 + H.264/HEVC + AAC
/// is converted to MP4 on first play (see transcode.rs).
pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "ts", "m2ts", "mts", "flv", "mpg", "mpeg", "vob",
    "3gp", "ogv",
];

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub phase: &'static str, // walk | probe | done | error
    pub done: usize,
    pub total: usize,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Found {
    pub folder_id: i64,
    pub path: String,
    pub file_name: String,
    pub size: i64,
    pub mtime: i64,
}

#[derive(Debug, Default)]
pub struct ScanResult {
    pub to_probe: Vec<(i64, String)>,
    /// Cached conversions that are now stale and should be deleted from disk.
    pub stale_files: Vec<String>,
    pub added: usize,
    pub missing: usize,
}

fn emit(app: &AppHandle, phase: &'static str, done: usize, total: usize, message: Option<String>) {
    let _ = app.emit("scan-progress", ScanProgress { phase, done, total, message });
}

pub fn spawn_scan(app: AppHandle, st: Arc<AppState>) {
    if st.scanning.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let result = run_scan(&app, &st);
        st.scanning.store(false, Ordering::SeqCst);
        match result {
            Ok(_) => emit(&app, "done", 0, 0, None),
            Err(e) => emit(&app, "error", 0, 0, Some(e.to_string())),
        }
        let _ = app.emit("library-changed", ());
        thumbs::spawn(app, st);
    });
}

pub fn walk(folders: &[(i64, String)]) -> (Vec<Found>, Vec<i64>) {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut scanned = Vec::new();
    for (fid, root) in folders {
        if !Path::new(root).is_dir() {
            continue; // offline drive: leave its rows untouched
        }
        scanned.push(*fid);
        for entry in WalkDir::new(root).follow_links(true).into_iter().filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let ext = entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            if !VIDEO_EXTS.contains(&ext.as_str()) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let path = entry.path().to_string_lossy().to_string();
            if !seen.insert(path.clone()) {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            found.push(Found {
                folder_id: *fid,
                file_name: entry.file_name().to_string_lossy().to_string(),
                path,
                size: meta.len() as i64,
                mtime,
            });
        }
    }
    (found, scanned)
}

fn ext_of(path: &str) -> Option<String> {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
}

/// Reconcile the walked files with the database.
pub fn apply(conn: &mut Connection, scanned_folders: &[i64], found: &[Found]) -> rusqlite::Result<ScanResult> {
    let mut res = ScanResult::default();
    let tx = conn.transaction()?;
    let ts = now();

    // path -> (id, folder_id, size, mtime, probed)
    let mut existing: HashMap<String, (i64, i64, i64, i64, bool)> = HashMap::new();
    {
        let mut stmt = tx.prepare("SELECT id, path, folder_id, size, mtime, probed FROM videos")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(1)?, (r.get(0)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
        })?;
        for row in rows {
            let (p, v) = row?;
            existing.insert(p, v);
        }
    }

    let found_paths: HashSet<&str> = found.iter().map(|f| f.path.as_str()).collect();
    let scanned: HashSet<i64> = scanned_folders.iter().copied().collect();

    // 1. Mark rows in scanned folders that were not found as missing.
    for (path, (id, folder_id, ..)) in &existing {
        if scanned.contains(folder_id) && !found_paths.contains(path.as_str()) {
            let changed = tx.execute("UPDATE videos SET missing=1 WHERE id=?1 AND missing=0", [id])?;
            res.missing += changed;
        }
    }

    // 2. Insert / update found files.
    for f in found {
        match existing.get(&f.path) {
            Some(&(id, _, size, mtime, probed)) => {
                if size != f.size || mtime != f.mtime {
                    if let Some(p) = tx
                        .query_row("SELECT path FROM transcodes WHERE video_id=?1", [id], |r| r.get::<_, String>(0))
                        .optional()?
                    {
                        res.stale_files.push(p);
                    }
                    tx.execute("DELETE FROM transcodes WHERE video_id=?1", [id])?;
                    tx.execute(
                        "UPDATE videos SET folder_id=?2, size=?3, mtime=?4, probed=0, thumb_path=NULL,
                                missing=0 WHERE id=?1",
                        params![id, f.folder_id, f.size, f.mtime],
                    )?;
                    res.to_probe.push((id, f.path.clone()));
                } else {
                    tx.execute(
                        "UPDATE videos SET folder_id=?2, missing=0 WHERE id=?1",
                        params![id, f.folder_id],
                    )?;
                    if !probed {
                        res.to_probe.push((id, f.path.clone()));
                    }
                }
            }
            None => {
                // A renamed / moved file keeps its row (tags, favorite, position).
                let moved: Option<(i64, bool)> = tx
                    .query_row(
                        "SELECT id, probed FROM videos WHERE missing=1 AND file_name=?1 AND size=?2 LIMIT 1",
                        params![f.file_name, f.size],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                if let Some((id, probed)) = moved {
                    tx.execute(
                        "UPDATE videos SET folder_id=?2, path=?3, mtime=?4, missing=0 WHERE id=?1",
                        params![id, f.folder_id, f.path, f.mtime],
                    )?;
                    if !probed {
                        res.to_probe.push((id, f.path.clone()));
                    }
                } else {
                    tx.execute(
                        "INSERT INTO videos(folder_id, path, file_name, size, mtime, container, added_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                        params![f.folder_id, f.path, f.file_name, f.size, f.mtime, ext_of(&f.path), ts],
                    )?;
                    res.added += 1;
                    res.to_probe.push((tx.last_insert_rowid(), f.path.clone()));
                }
            }
        }
    }
    tx.commit()?;
    Ok(res)
}

fn store_probe(conn: &Connection, id: i64, info: &probe::ProbeInfo) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE videos SET duration_sec=?2, width=?3, height=?4, video_codec=?5, audio_codec=?6,
                audio_channels=?7, bitrate=?8, probe_json=?9, probed=1 WHERE id=?1",
        params![
            id,
            info.duration_sec,
            info.width,
            info.height,
            info.video_codec,
            info.audio_codec,
            info.audio_channels,
            info.bitrate,
            info.json
        ],
    )?;
    Ok(())
}

fn run_scan(app: &AppHandle, st: &Arc<AppState>) -> anyhow::Result<()> {
    emit(app, "walk", 0, 0, None);
    let folders: Vec<(i64, String)> = {
        let conn = st.conn();
        let mut stmt = conn.prepare("SELECT id, path FROM folders WHERE enabled=1")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let (found, scanned) = walk(&folders);
    let res = apply(&mut st.conn(), &scanned, &found)?;
    for f in &res.stale_files {
        let _ = std::fs::remove_file(f);
    }
    if res.added > 0 || res.missing > 0 {
        let _ = app.emit("library-changed", ());
    }

    if res.to_probe.is_empty() {
        return Ok(());
    }
    let Some(ffprobe) = tools::find(st, "ffprobe") else {
        anyhow::bail!("ffprobe が見つからないため、動画情報を読めませんでした（設定で ffmpeg のフォルダを指定してください）");
    };

    let total = res.to_probe.len();
    let queue = Mutex::new(res.to_probe);
    let done = AtomicUsize::new(0);
    emit(app, "probe", 0, total, None);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                let item = queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
                let Some((id, path)) = item else { break };
                let info = probe::probe(&ffprobe, &path).unwrap_or_else(|e| probe::ProbeInfo {
                    json: serde_json::json!({ "error": e.to_string() }).to_string(),
                    ..Default::default()
                });
                let _ = store_probe(&st.conn(), id, &info);
                let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                emit(app, "probe", n, total, None);
                if n % 25 == 0 {
                    let _ = app.emit("library-changed", ());
                }
            });
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::test_conn;

    fn f(path: &str, size: i64, mtime: i64) -> Found {
        Found {
            folder_id: 1,
            path: path.into(),
            file_name: Path::new(path).file_name().unwrap().to_string_lossy().into(),
            size,
            mtime,
        }
    }

    fn mark_probed(conn: &Connection) {
        conn.execute("UPDATE videos SET probed=1", []).unwrap();
    }

    #[test]
    fn walk_picks_up_video_extensions_case_insensitively() {
        // Under target/ (some environments do not let test executables write to %TEMP%).
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("test-walk-exts");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        for name in ["a.avi", "b.MOV", "c.flv", "d.mpg", "sub/e.mts", "f.3gp", "notes.txt", "g.jpg"] {
            std::fs::write(root.join(name), b"x").unwrap();
        }
        let (found, scanned) = walk(&[(1, root.to_string_lossy().to_string())]);
        let mut names: Vec<_> = found.iter().map(|f| f.file_name.clone()).collect();
        names.sort();
        assert_eq!(scanned, vec![1]);
        assert_eq!(names, vec!["a.avi", "b.MOV", "c.flv", "d.mpg", "e.mts", "f.3gp"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_unchanged_changed_missing_and_moved() {
        let mut conn = test_conn();
        conn.execute("INSERT INTO folders(path) VALUES ('root')", []).unwrap();

        let r = apply(&mut conn, &[1], &[f("root/a.mp4", 10, 1), f("root/b.mkv", 20, 1)]).unwrap();
        assert_eq!(r.added, 2);
        assert_eq!(r.to_probe.len(), 2);
        mark_probed(&conn);

        // unchanged -> nothing to probe
        let r = apply(&mut conn, &[1], &[f("root/a.mp4", 10, 1), f("root/b.mkv", 20, 1)]).unwrap();
        assert!(r.to_probe.is_empty());

        // a changed, b moved into a sub folder
        conn.execute("INSERT INTO tags(name) VALUES ('t')", []).unwrap();
        conn.execute("INSERT INTO video_tags VALUES (2, 1)", []).unwrap();
        let r = apply(&mut conn, &[1], &[f("root/a.mp4", 11, 2), f("root/sub/b.mkv", 20, 5)]).unwrap();
        assert_eq!(r.to_probe.len(), 1, "only the changed file is probed");
        assert_eq!(r.added, 0, "moved file reuses its row");
        let (path, missing): (String, bool) = conn
            .query_row("SELECT path, missing FROM videos WHERE id=2", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(path, "root/sub/b.mkv");
        assert!(!missing);
        let tags: i64 = conn.query_row("SELECT count(*) FROM video_tags WHERE video_id=2", [], |r| r.get(0)).unwrap();
        assert_eq!(tags, 1);

        // a deleted -> missing
        let r = apply(&mut conn, &[1], &[f("root/sub/b.mkv", 20, 5)]).unwrap();
        assert_eq!(r.missing, 1);

        // offline folder (not in scanned list) keeps rows as they are
        let r = apply(&mut conn, &[], &[]).unwrap();
        assert_eq!(r.missing, 0);
    }

    #[test]
    fn changed_file_drops_cached_conversion() {
        let mut conn = test_conn();
        conn.execute("INSERT INTO folders(path) VALUES ('root')", []).unwrap();
        apply(&mut conn, &[1], &[f("root/a.mkv", 10, 1)]).unwrap();
        conn.execute("INSERT INTO transcodes VALUES (1, 'cache/1.mp4', 5, 0)", []).unwrap();
        let r = apply(&mut conn, &[1], &[f("root/a.mkv", 12, 1)]).unwrap();
        assert_eq!(r.stale_files, vec!["cache/1.mp4".to_string()]);
    }
}
