use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Mutex, MutexGuard};

use anyhow::Context;
use rusqlite::Connection;

use crate::db;

pub struct AppState {
    db: Mutex<Connection>,
    pub data_dir: PathBuf,
    pub resource_dir: Option<PathBuf>,
    pub token: String,
    port: AtomicU16,
    pub scanning: AtomicBool,
    pub thumbs_running: AtomicBool,
    /// Whether the WebView can decode HEVC (reported by the frontend).
    hevc: AtomicBool,
    /// video id -> conversion progress (0.0..=1.0)
    pub jobs: Mutex<HashMap<i64, f64>>,
}

impl AppState {
    pub fn new(data_dir: PathBuf, resource_dir: Option<PathBuf>) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&data_dir).context("create_dir_all")?;
        let conn = db::open(&data_dir.join("library.db")).context("open database")?;
        Ok(Self {
            db: Mutex::new(conn),
            data_dir,
            resource_dir,
            token: uuid::Uuid::new_v4().simple().to_string(),
            port: AtomicU16::new(0),
            scanning: AtomicBool::new(false),
            thumbs_running: AtomicBool::new(false),
            hevc: AtomicBool::new(false),
            jobs: Mutex::new(HashMap::new()),
        })
    }

    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn jobs(&self) -> MutexGuard<'_, HashMap<i64, f64>> {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn hevc_ok(&self) -> bool {
        self.hevc.load(Ordering::SeqCst)
    }

    pub fn set_hevc_ok(&self, ok: bool) {
        self.hevc.store(ok, Ordering::SeqCst);
    }

    pub fn set_port(&self, port: u16) {
        self.port.store(port, Ordering::SeqCst);
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port.load(Ordering::SeqCst))
    }

    pub fn setting(&self, key: &str) -> Option<String> {
        db::get_setting(&self.conn(), key)
    }

    pub fn skip_seconds(&self) -> i64 {
        self.setting("skip_seconds")
            .and_then(|v| v.parse().ok())
            .unwrap_or(5)
            .clamp(1, 15)
    }

    pub fn cache_dir(&self) -> PathBuf {
        match self.setting("cache_dir").filter(|s| !s.trim().is_empty()) {
            Some(d) => PathBuf::from(d),
            None => self.data_dir.join("transcodes"),
        }
    }

    pub fn cache_max_gb(&self) -> f64 {
        self.setting("cache_max_gb")
            .and_then(|v| v.parse().ok())
            .filter(|v: &f64| *v >= 1.0)
            .unwrap_or(40.0)
    }

    pub fn thumbs_dir(&self) -> PathBuf {
        self.data_dir.join("thumbs")
    }
}
