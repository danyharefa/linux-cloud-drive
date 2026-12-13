//! Asynchronous remote and local filesystem browser for engine.

use crate::platform;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use thiserror::Error;
use tokio::process::Command;

const BROWSER_TIMEOUT: Duration = Duration::from_secs(20);

/// One entry returned by `engine lsjson` or local `read_dir`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "PascalCase")]
pub struct LsEntry {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub size: i64,
    #[serde(default)]
    pub mod_time: String,
    #[serde(default)]
    pub is_dir: bool,
}

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("Request to engine timed out (> 20s). Check your connection or remote authentication.")]
    Timeout,
    #[error("Failed to run engine: {0}")]
    Io(#[from] std::io::Error),
    #[error("engine error: {0}")]
    EngineFailed(String),
    #[error("Failed to parse engine lsjson output: {0}")]
    Parse(#[from] serde_json::Error),
}

/// Returns true if `path` looks like an engine remote path (e.g. `goog:` or `goog:folder`),
/// excluding Windows drive letters (`C:\`, `G:`).
pub fn is_remote_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.starts_with('/')
        || trimmed.starts_with("./")
        || trimmed.starts_with("../")
        || trimmed.starts_with('\\')
    {
        return false;
    }
    if let Some((prefix, rest)) = trimmed.split_once(':') {
        if prefix.len() == 1
            && prefix.chars().all(|c| c.is_ascii_alphabetic())
            && (rest.is_empty() || rest.starts_with('\\') || rest.starts_with('/'))
        {
            return false;
        }
        !prefix.is_empty() && !prefix.contains('/') && !prefix.contains('\\')
    } else {
        false
    }
}

/// Joins a parent path and a child directory name cleanly for both remote and local paths.
pub fn join_path(base: &str, child: &str) -> String {
    let clean_child = child.trim_matches('/');
    if is_remote_path(base) {
        if base.ends_with(':') || base.ends_with('/') {
            format!("{base}{clean_child}")
        } else {
            format!("{base}/{clean_child}")
        }
    } else {
        Path::new(base)
            .join(clean_child)
            .to_string_lossy()
            .into_owned()
    }
}

/// Computes the parent path when navigating up one level.
pub fn parent_path(path: &str) -> Option<String> {
    if is_remote_path(path) {
        let (remote, rest) = path.split_once(':')?;
        let clean_rest = rest.trim_end_matches('/');
        if clean_rest.is_empty() {
            return None;
        }
        if let Some((parent, _)) = clean_rest.rsplit_once('/') {
            if parent.is_empty() {
                Some(format!("{remote}:/"))
            } else {
                Some(format!("{remote}:{parent}"))
            }
        } else {
            Some(format!("{remote}:"))
        }
    } else {
        Path::new(path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
    }
}

/// Lists entries in a remote (`engine lsjson --no-mimetype`) or local directory.
pub async fn list_path(bin: PathBuf, path: String) -> Result<Vec<LsEntry>, BrowserError> {
    if is_remote_path(&path) {
        list_remote_path(bin, &path).await
    } else {
        list_local_path(PathBuf::from(&path)).await
    }
}

async fn list_remote_path(bin: PathBuf, path: &str) -> Result<Vec<LsEntry>, BrowserError> {
    let mut cmd = Command::new(bin);
    cmd.args(["lsjson", "--no-mimetype", "--", path])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(BROWSER_TIMEOUT, cmd.output())
        .await
        .map_err(|_| BrowserError::Timeout)??;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(BrowserError::EngineFailed(err));
    }

    let mut entries: Vec<LsEntry> = serde_json::from_slice(&output.stdout)?;
    normalize_remote_entry_paths(path, &mut entries);
    sort_entries(&mut entries);
    Ok(entries)
}

/// Ensures every remote `LsEntry::path` is a full navigable remote path (`remote:dir/item`).
pub fn normalize_remote_entry_paths(parent_remote: &str, entries: &mut [LsEntry]) {
    for entry in entries {
        if !entry.name.trim().is_empty() && !is_remote_path(&entry.path) {
            entry.path = join_path(parent_remote, &entry.name);
        }
    }
}

async fn list_local_path(path: PathBuf) -> Result<Vec<LsEntry>, BrowserError> {
    let mut dir = tokio::fs::read_dir(&path).await?;
    let mut entries = Vec::new();
    while let Some(entry) = dir.next_entry().await? {
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().await.ok();
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let size = meta
            .as_ref()
            .and_then(|m| i64::try_from(m.len()).ok())
            .unwrap_or(0);
        let mod_time = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .map(|st| chrono::DateTime::<chrono::Utc>::from(st).to_rfc3339())
            .unwrap_or_default();
        entries.push(LsEntry {
            path: entry.path().to_string_lossy().into_owned(),
            name,
            size,
            mod_time,
            is_dir,
        });
    }
    sort_entries(&mut entries);
    Ok(entries)
}

/// Splits a remote (`goog:Docs/Notes`, `sftp:/etc`) or local (`/home/user/Docs`) path into
/// `(label, full_path)` breadcrumb segments.
pub fn breadcrumb_segments(path: &str) -> Vec<(String, String)> {
    if path.trim().is_empty() {
        return Vec::new();
    }
    if is_remote_path(path) {
        if let Some((remote, rest)) = path.split_once(':') {
            let root = if rest.starts_with('/') {
                format!("{remote}:/")
            } else {
                format!("{remote}:")
            };
            let mut out = vec![(root.clone(), root.clone())];
            let mut acc = root;
            for part in rest.split('/').filter(|p| !p.is_empty()) {
                acc = join_path(&acc, part);
                out.push((part.to_string(), acc.clone()));
            }
            return out;
        }
    }
    if path.starts_with('/') {
        let mut out = vec![("/".to_string(), "/".to_string())];
        let mut acc = String::new();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            acc = format!("{acc}/{part}");
            out.push((part.to_string(), acc.clone()));
        }
        return out;
    }
    vec![(path.to_string(), path.to_string())]
}

fn sort_entries(entries: &mut [LsEntry]) {
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_remote_and_windows_drive_paths() {
        assert!(is_remote_path("goog:"));
        assert!(is_remote_path("goog:Docs"));
        assert!(!is_remote_path("/home/user/CloudDrives"));
        assert!(!is_remote_path("G:\\"));
        assert!(!is_remote_path("C:/Users/Test"));
    }

    #[test]
    fn joins_and_navigates_paths_cleanly() {
        assert_eq!(join_path("goog:", "Backup"), "goog:Backup");
        assert_eq!(join_path("goog:Backup", "2026"), "goog:Backup/2026");
        assert_eq!(parent_path("goog:Backup/2026").as_deref(), Some("goog:Backup"));
        assert_eq!(parent_path("goog:Backup").as_deref(), Some("goog:"));
    }

    #[test]
    fn normalizes_remote_entry_paths_to_full_remote_paths() {
        let mut entries = vec![
            LsEntry {
                path: "Docs".to_string(),
                name: "Docs".to_string(),
                size: -1,
                mod_time: String::new(),
                is_dir: true,
            },
            LsEntry {
                path: "report.pdf".to_string(),
                name: "report.pdf".to_string(),
                size: 42,
                mod_time: String::new(),
                is_dir: false,
            },
        ];
        normalize_remote_entry_paths("my_drive:Work", &mut entries);
        assert_eq!(entries[0].path, "my_drive:Work/Docs");
        assert_eq!(entries[1].path, "my_drive:Work/report.pdf");
    }
}
