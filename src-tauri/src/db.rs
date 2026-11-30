use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::transcode::needs_transcode;

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS folders(
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  enabled INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS videos(
  id INTEGER PRIMARY KEY,
  folder_id INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  path TEXT NOT NULL UNIQUE,
  file_name TEXT NOT NULL,
  size INTEGER NOT NULL,
  mtime INTEGER NOT NULL,
  container TEXT,
  duration_sec REAL,
  width INTEGER,
  height INTEGER,
  video_codec TEXT,
  audio_codec TEXT,
  audio_channels INTEGER,
  bitrate INTEGER,
  probe_json TEXT,
  probed INTEGER NOT NULL DEFAULT 0,
  thumb_path TEXT,
  favorite INTEGER NOT NULL DEFAULT 0,
  missing INTEGER NOT NULL DEFAULT 0,
  added_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_videos_folder ON videos(folder_id);
CREATE INDEX IF NOT EXISTS idx_videos_name_size ON videos(file_name, size);
CREATE TABLE IF NOT EXISTS tags(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
CREATE TABLE IF NOT EXISTS video_tags(
  video_id INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
  tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
  PRIMARY KEY(video_id, tag_id)
);
CREATE TABLE IF NOT EXISTS playback(
  video_id INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
  position_sec REAL NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS transcodes(
  video_id INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
  path TEXT NOT NULL,
  size INTEGER NOT NULL,
  last_access INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS settings(
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
"#;

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn open(path: &Path) -> anyhow::Result<Connection> {
    let conn = Connection::open(path)?;
    init(&conn)?;
    Ok(conn)
}

/// Apply pragmas and migrations. A fresh DB starts with no folders;
/// the user adds them in Settings.
pub fn init(conn: &Connection) -> anyhow::Result<()> {
    conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
    conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL;")?;
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(SCHEMA_V1)?;
        conn.execute_batch("PRAGMA user_version=1")?;
    }
    Ok(())
}

pub fn get_setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Rewrite absolute paths stored under `old` (thumbnails, cached conversions,
/// the cache folder setting) to live under `new` after the data folder moved.
pub fn rebase_paths(conn: &Connection, old: &str, new: &str) -> rusqlite::Result<()> {
    let old_prefix = format!("{}\\", old.trim_end_matches('\\'));
    let new_prefix = format!("{}\\", new.trim_end_matches('\\'));
    let n = old_prefix.chars().count() as i64;
    let p = params![old_prefix, new_prefix, n];
    conn.execute(
        "UPDATE transcodes SET path = ?2 || substr(path, ?3 + 1) WHERE substr(path, 1, ?3) = ?1",
        p,
    )?;
    conn.execute(
        "UPDATE videos SET thumb_path = ?2 || substr(thumb_path, ?3 + 1) WHERE substr(thumb_path, 1, ?3) = ?1",
        p,
    )?;
    conn.execute(
        "UPDATE settings SET value = ?2 || substr(value, ?3 + 1)
         WHERE key = 'cache_dir' AND substr(value, 1, ?3) = ?1",
        p,
    )?;
    Ok(())
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VideoRow {
    pub id: i64,
    pub folder_id: i64,
    pub path: String,
    pub file_name: String,
    pub size: i64,
    pub mtime: i64,
    pub container: Option<String>,
    pub duration_sec: Option<f64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_channels: Option<i64>,
    pub bitrate: Option<i64>,
    pub probed: bool,
    pub has_thumb: bool,
    pub favorite: bool,
    pub missing: bool,
    pub added_at: i64,
    pub position_sec: Option<f64>,
    pub tag_ids: Vec<i64>,
    pub cached: bool,
    pub needs_transcode: bool,
}

pub fn list_videos(conn: &Connection, hevc_ok: bool) -> rusqlite::Result<Vec<VideoRow>> {
    let mut stmt = conn.prepare(
        "SELECT v.id, v.folder_id, v.path, v.file_name, v.size, v.mtime, v.container,
                v.duration_sec, v.width, v.height, v.video_codec, v.audio_codec,
                v.audio_channels, v.bitrate, v.probed, v.thumb_path, v.favorite, v.missing,
                v.added_at, p.position_sec,
                (SELECT group_concat(t.tag_id) FROM video_tags t WHERE t.video_id = v.id),
                tc.video_id IS NOT NULL
         FROM videos v
         JOIN folders f ON f.id = v.folder_id AND f.enabled = 1
         LEFT JOIN playback p ON p.video_id = v.id
         LEFT JOIN transcodes tc ON tc.video_id = v.id",
    )?;
    let rows = stmt.query_map([], |r| {
        let container: Option<String> = r.get(6)?;
        let video_codec: Option<String> = r.get(10)?;
        let audio_codec: Option<String> = r.get(11)?;
        let probed: bool = r.get(14)?;
        let thumb: Option<String> = r.get(15)?;
        let tags: Option<String> = r.get(20)?;
        Ok(VideoRow {
            id: r.get(0)?,
            folder_id: r.get(1)?,
            path: r.get(2)?,
            file_name: r.get(3)?,
            size: r.get(4)?,
            mtime: r.get(5)?,
            needs_transcode: needs_transcode(
                probed,
                container.as_deref(),
                video_codec.as_deref(),
                audio_codec.as_deref(),
                hevc_ok,
            ),
            container,
            duration_sec: r.get(7)?,
            width: r.get(8)?,
            height: r.get(9)?,
            video_codec,
            audio_codec,
            audio_channels: r.get(12)?,
            bitrate: r.get(13)?,
            probed,
            has_thumb: thumb.map(|t| !t.is_empty()).unwrap_or(false),
            favorite: r.get(16)?,
            missing: r.get(17)?,
            added_at: r.get(18)?,
            position_sec: r.get(19)?,
            tag_ids: tags
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_default(),
            cached: r.get(21)?,
        })
    })?;
    rows.collect()
}

/// The minimal information needed to decide how a video is played.
pub struct MediaInfo {
    pub path: String,
    pub container: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub probed: bool,
    pub missing: bool,
    pub duration_sec: Option<f64>,
}

pub fn media_info(conn: &Connection, id: i64) -> rusqlite::Result<Option<MediaInfo>> {
    conn.query_row(
        "SELECT path, container, video_codec, audio_codec, probed, missing, duration_sec
         FROM videos WHERE id=?1",
        [id],
        |r| {
            Ok(MediaInfo {
                path: r.get(0)?,
                container: r.get(1)?,
                video_codec: r.get(2)?,
                audio_codec: r.get(3)?,
                probed: r.get(4)?,
                missing: r.get(5)?,
                duration_sec: r.get(6)?,
            })
        },
    )
    .optional()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRow {
    pub id: i64,
    pub path: String,
    pub enabled: bool,
    pub exists: bool,
    pub video_count: i64,
}

pub fn list_folders(conn: &Connection) -> rusqlite::Result<Vec<FolderRow>> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.path, f.enabled,
                (SELECT count(*) FROM videos v WHERE v.folder_id = f.id AND v.missing = 0)
         FROM folders f ORDER BY f.path",
    )?;
    let rows = stmt.query_map([], |r| {
        let path: String = r.get(1)?;
        Ok(FolderRow {
            id: r.get(0)?,
            exists: Path::new(&path).is_dir(),
            path,
            enabled: r.get(2)?,
            video_count: r.get(3)?,
        })
    })?;
    rows.collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagRow {
    pub id: i64,
    pub name: String,
    pub count: i64,
}

pub fn list_tags(conn: &Connection) -> rusqlite::Result<Vec<TagRow>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.name, (SELECT count(*) FROM video_tags vt WHERE vt.tag_id = t.id)
         FROM tags t ORDER BY t.name COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(TagRow {
            id: r.get(0)?,
            name: r.get(1)?,
            count: r.get(2)?,
        })
    })?;
    rows.collect()
}

pub fn add_tag(conn: &Connection, video_id: i64, name: &str) -> rusqlite::Result<i64> {
    conn.execute("INSERT OR IGNORE INTO tags(name) VALUES (?1)", [name])?;
    let tag_id: i64 = conn.query_row("SELECT id FROM tags WHERE name=?1", [name], |r| r.get(0))?;
    conn.execute(
        "INSERT OR IGNORE INTO video_tags(video_id, tag_id) VALUES (?1, ?2)",
        params![video_id, tag_id],
    )?;
    Ok(tag_id)
}

pub fn remove_tag(conn: &Connection, video_id: i64, tag_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM video_tags WHERE video_id=?1 AND tag_id=?2",
        params![video_id, tag_id],
    )?;
    conn.execute(
        "DELETE FROM tags WHERE id=?1 AND NOT EXISTS (SELECT 1 FROM video_tags WHERE tag_id=?1)",
        [tag_id],
    )?;
    Ok(())
}

/// Store the resume position. Near the start or the end, the position is cleared.
pub fn save_position(conn: &Connection, video_id: i64, pos: f64, duration: f64) -> rusqlite::Result<()> {
    let finished = duration > 0.0 && pos >= duration * 0.95;
    if pos < 5.0 || finished {
        conn.execute("DELETE FROM playback WHERE video_id=?1", [video_id])?;
    } else {
        conn.execute(
            "INSERT INTO playback(video_id, position_sec, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(video_id) DO UPDATE SET position_sec=excluded.position_sec,
                                                 updated_at=excluded.updated_at",
            params![video_id, pos, now()],
        )?;
    }
    Ok(())
}

#[cfg(test)]
pub fn test_conn() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    init(&conn).unwrap();
    conn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_is_idempotent() {
        let conn = test_conn();
        init(&conn).unwrap();
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 1);
        assert!(list_folders(&conn).unwrap().is_empty(), "fresh DB starts with no folders");
    }

    #[test]
    fn rebases_paths_after_folder_move() {
        let conn = test_conn();
        conn.execute("INSERT INTO folders(path) VALUES ('x')", []).unwrap();
        conn.execute(
            r"INSERT INTO videos(folder_id, path, file_name, size, mtime, added_at, thumb_path)
              VALUES (1, 'E:\v\a.mkv', 'a.mkv', 1, 1, 1, 'C:\AppData\video-library\thumbs\1.jpg')",
            [],
        )
        .unwrap();
        conn.execute(r"INSERT INTO transcodes VALUES (1, 'C:\AppData\video-library\transcodes\1.mp4', 5, 0)", [])
            .unwrap();
        set_setting(&conn, "cache_dir", r"C:\AppData\video-library\transcodes").unwrap();
        set_setting(&conn, "ffmpeg_dir", r"C:\AppData\video-library\ff").unwrap();

        rebase_paths(&conn, r"C:\AppData\video-library", r"C:\AppData\mikura-video-library").unwrap();

        let thumb: String = conn.query_row("SELECT thumb_path FROM videos", [], |r| r.get(0)).unwrap();
        assert_eq!(thumb, r"C:\AppData\mikura-video-library\thumbs\1.jpg");
        let tc: String = conn.query_row("SELECT path FROM transcodes", [], |r| r.get(0)).unwrap();
        assert_eq!(tc, r"C:\AppData\mikura-video-library\transcodes\1.mp4");
        assert_eq!(get_setting(&conn, "cache_dir").unwrap(), r"C:\AppData\mikura-video-library\transcodes");
        // Other settings and video paths are left alone.
        assert_eq!(get_setting(&conn, "ffmpeg_dir").unwrap(), r"C:\AppData\video-library\ff");
        let vp: String = conn.query_row("SELECT path FROM videos", [], |r| r.get(0)).unwrap();
        assert_eq!(vp, r"E:\v\a.mkv");
    }

    #[test]
    fn tags_and_positions() {
        let conn = test_conn();
        conn.execute("INSERT INTO folders(path) VALUES ('x')", []).unwrap();
        conn.execute(
            "INSERT INTO videos(folder_id, path, file_name, size, mtime, added_at)
             VALUES (1, 'x/a.mp4', 'a.mp4', 1, 1, 1)",
            [],
        )
        .unwrap();
        let t = add_tag(&conn, 1, "好き").unwrap();
        assert_eq!(add_tag(&conn, 1, "好き").unwrap(), t);
        assert_eq!(list_videos(&conn, false).unwrap()[0].tag_ids, vec![t]);
        remove_tag(&conn, 1, t).unwrap();
        assert!(list_tags(&conn).unwrap().is_empty(), "orphan tag removed");

        save_position(&conn, 1, 100.0, 1000.0).unwrap();
        assert_eq!(list_videos(&conn, false).unwrap()[0].position_sec, Some(100.0));
        save_position(&conn, 1, 990.0, 1000.0).unwrap();
        assert_eq!(list_videos(&conn, false).unwrap()[0].position_sec, None);
    }
}
