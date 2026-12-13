//! Persistent run summary, redacted log history, and desktop notifications.

use crate::security;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::OnceLock;

pub const MAX_PERSISTED_LOGS: usize = 1_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    #[serde(skip)]
    pub id: u64,
    pub timestamp: String,
    pub level: String,
    pub message: String,
    pub dry_run: bool,
}

impl LogEntry {
    pub fn new(
        timestamp: impl Into<String>,
        level: impl Into<String>,
        message: impl Into<String>,
        dry_run: bool,
    ) -> Self {
        Self {
            id: 0,
            timestamp: timestamp.into(),
            level: level.into(),
            message: security::redact_secrets(&message.into()),
            dry_run,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedHistory {
    #[serde(default)]
    logs: Vec<LogEntry>,
}

fn history_file_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "linux-cloud-drive")
        .map(|dirs| dirs.data_local_dir().join("history.json"))
}

fn legacy_history_file_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "hermes-drive").map(|dirs| dirs.data_local_dir().join("history.json"))
}

fn save_lock() -> &'static tokio::sync::Mutex<u64> {
    static HISTORY_SAVE_LOCK: OnceLock<tokio::sync::Mutex<u64>> = OnceLock::new();
    HISTORY_SAVE_LOCK.get_or_init(|| tokio::sync::Mutex::new(0))
}

pub fn load_history_sync() -> VecDeque<LogEntry> {
    let Some(path) = history_file_path() else {
        return VecDeque::new();
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let Some(legacy) = legacy_history_file_path() else {
                return VecDeque::new();
            };
            let Ok(b) = std::fs::read(&legacy) else {
                return VecDeque::new();
            };
            b
        }
        Err(_) => return VecDeque::new(),
    };
    let parsed: PersistedHistory = serde_json::from_slice(&bytes).unwrap_or_default();
    parsed
        .logs
        .into_iter()
        .rev()
        .take(MAX_PERSISTED_LOGS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

pub async fn save_history(seq: u64, logs: Vec<LogEntry>) -> Result<(), String> {
    let mut last_seq = save_lock().lock().await;
    if seq <= *last_seq {
        return Ok(());
    }

    let path = history_file_path()
        .ok_or_else(|| "Unable to determine local data directory.".to_string())?;
    let trimmed_logs = if logs.len() > MAX_PERSISTED_LOGS {
        logs[logs.len() - MAX_PERSISTED_LOGS..].to_vec()
    } else {
        logs
    };

    let payload = PersistedHistory { logs: trimmed_logs };
    let data = serde_json::to_vec_pretty(&payload)
        .map_err(|e| format!("Failed to serialize history: {e}"))?;
    crate::accounts::write_bytes_private_atomic(path, data).await?;
    *last_seq = seq;
    Ok(())
}

