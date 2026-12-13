//! Concurrent multi-account realtime `engine mount` manager with loopback RC telemetry and auto-recovery.

use crate::accounts::{AppSettings, CloudAccount};
use crate::engine::rc_client::{self, VfsTelemetry};
use crate::platform;
use crate::security;
use chrono::{DateTime, Utc};
use iced::futures::SinkExt;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;
use uuid::Uuid;

pub const MAX_AUTO_RECONNECT_ATTEMPTS: u8 = 4;
pub const HEALTHY_RESET_SECS: i64 = 30;
pub const RC_FAILURE_RESTART_THRESHOLD: u8 = 4;

/// Runtime handle stored per active mounted account.
#[derive(Debug, Clone)]
pub struct ActiveMountHandle {
    pub account_id: Uuid,
    pub remote_name: String,
    pub mount_target: String,
    pub pid: u32,
    pub rc_port: u16,
    pub rc_user: String,
    pub rc_pass: String,
    pub ready: bool,
    pub started_at: DateTime<Utc>,
    pub consecutive_rc_failures: u8,
    pub telemetry: VfsTelemetry,
    pub cancel_tx: watch::Sender<bool>,
}

/// Lifecycle events emitted by a running `engine mount` process.
#[derive(Debug, Clone)]
pub enum MountEventKind {
    Started {
        pid: u32,
        rc_port: u16,
        rc_user: String,
        rc_pass: String,
    },
    Log(String),
    Stopped {
        exit_code: Option<i32>,
        cancelled: bool,
    },
    FailedToStart(String),
}

#[derive(Debug, Clone)]
pub struct MountEvent {
    pub account_id: Uuid,
    pub kind: MountEventKind,
}

/// Bounded exponential backoff schedule (in seconds) for automatic mount recovery.
pub fn reconnect_backoff_secs(attempt: u8) -> Option<u64> {
    match attempt {
        1 => Some(3),
        2 => Some(8),
        3 => Some(20),
        4 => Some(45),
        _ => None,
    }
}

/// Returns true when a mount failure came from local mount-folder safety validation (must not auto-retry).
pub fn is_non_empty_local_folder_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("is not empty")
        || lower.contains("not a folder")
        || lower.contains("symbolic link")
}

/// Decides whether a stopped/failed mount should trigger automatic reconnect with backoff.
pub fn should_auto_reconnect(
    cancelled: bool,
    auth_required: bool,
    non_empty_local: bool,
    pending_exit: bool,
    next_attempt: u8,
) -> bool {
    !cancelled
        && !auth_required
        && !non_empty_local
        && !pending_exit
        && (1..=MAX_AUTO_RECONNECT_ATTEMPTS).contains(&next_attempt)
}

/// Builds realtime `engine mount` arguments using full VFS cache, network retry resilience, and loopback RC.
pub fn build_realtime_mount_args(
    remote_name: &str,
    mount_target: &str,
    volname: &str,
    rc_port: u16,
    settings: &AppSettings,
    vfs_cache_max_gb: u32,
) -> Vec<String> {
    let write_back = settings.vfs_write_back_secs.clamp(1, 60);
    let poll = settings.poll_interval_secs.clamp(5, 300);
    let cache_gb = vfs_cache_max_gb.clamp(1, 500);
    let mut args = vec![
        "mount".to_string(),
        "--vfs-cache-mode".to_string(),
        "full".to_string(),
        "--vfs-write-back".to_string(),
        format!("{write_back}s"),
        "--vfs-cache-max-size".to_string(),
        format!("{cache_gb}G"),
        "--vfs-cache-max-age".to_string(),
        "24h".to_string(),
        "--dir-cache-time".to_string(),
        "60s".to_string(),
        "--poll-interval".to_string(),
        format!("{poll}s"),
        "--vfs-fast-fingerprint".to_string(),
        "--contimeout".to_string(),
        "15s".to_string(),
        "--timeout".to_string(),
        "30s".to_string(),
        "--low-level-retries".to_string(),
        "5".to_string(),
        "--rc".to_string(),
        "--rc-addr".to_string(),
        format!("127.0.0.1:{rc_port}"),
        "-v".to_string(),
    ];

    #[cfg(target_os = "windows")]
    {
        let clean_vol: String = volname
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '\\' | '/'))
            .take(32)
            .collect();
        if !clean_vol.is_empty() {
            args.push("--volname".to_string());
            args.push(clean_vol);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = volname;

    args.push("--".to_string());
    args.push(format!("{}:", remote_name.trim()));
    args.push(mount_target.trim().to_string());
    args
}

/// Ensures the mount point is safe, empty (unless Windows drive letter), and ready.
pub fn prepare_mount_point(remote_name: &str, mount_target: &str) -> Result<(), String> {
    security::validate_remote_name(remote_name)?;
    security::validate_mount_path(mount_target)?;

    if !security::is_windows_drive_letter(mount_target) {
        let p = Path::new(mount_target.trim());
        if !p.exists() {
            std::fs::create_dir_all(p)
                .map_err(|e| format!("Failed to create mount folder '{mount_target}': {e}"))?;
        }
    }
    Ok(())
}

fn allocate_loopback_port() -> Result<u16, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("Failed to allocate local RC port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to inspect local RC port: {e}"))?
        .port();
    Ok(port)
}

async fn send_ev(
    sender: &mut iced::futures::channel::mpsc::Sender<MountEvent>,
    account_id: Uuid,
    kind: MountEventKind,
) -> Result<(), iced::futures::channel::mpsc::SendError> {
    sender.send(MountEvent { account_id, kind }).await
}

/// Runs a tracked `engine mount` process for a single account until cancelled or exited.
pub async fn run_mount(
    engine_bin: PathBuf,
    account: CloudAccount,
    explorer_title: String,
    settings: AppSettings,
    mut cancel_rx: watch::Receiver<bool>,
    mut sender: iced::futures::channel::mpsc::Sender<MountEvent>,
) {
    let account_id = account.id;

    match platform::recover_stale_or_orphan_mount(&account.mount_target).await {
        Ok(true) => {
            let _ = send_ev(
                &mut sender,
                account_id,
                MountEventKind::Log(format!(
                    "Cleared stale or orphan FUSE mount at '{}' before mounting.",
                    account.mount_target
                )),
            )
            .await;
        }
        Ok(false) => {}
        Err(err) => {
            let _ = send_ev(&mut sender, account_id, MountEventKind::FailedToStart(err)).await;
            return;
        }
    }

    if let Err(err) = prepare_mount_point(&account.remote_name, &account.mount_target) {
        let _ = send_ev(&mut sender, account_id, MountEventKind::FailedToStart(err)).await;
        return;
    }

    let rc_port = match allocate_loopback_port() {
        Ok(p) => p,
        Err(err) => {
            let _ = send_ev(&mut sender, account_id, MountEventKind::FailedToStart(err)).await;
            return;
        }
    };
    let rc_user = format!("hd_{}", &Uuid::new_v4().simple().to_string()[..10]);
    let rc_pass = Uuid::new_v4().simple().to_string();

    let volname = explorer_title.clone();
    let args = build_realtime_mount_args(
        &account.remote_name,
        &account.mount_target,
        &volname,
        rc_port,
        &settings,
        account.vfs_cache_max_gb,
    );

    let mut cmd = Command::new(&engine_bin);
    cmd.args(&args)
        .env(crate::engine::binary::ENV_RC_USER, &rc_user)
        .env(crate::engine::binary::ENV_RC_PASS, &rc_pass)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    if *cancel_rx.borrow() {
        let _ = send_ev(
            &mut sender,
            account_id,
            MountEventKind::Stopped {
                exit_code: None,
                cancelled: true,
            },
        )
        .await;
        return;
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let _ = send_ev(
                &mut sender,
                account_id,
                MountEventKind::FailedToStart(format!("Failed to start engine mount: {err}")),
            )
            .await;
            return;
        }
    };
    let _guard = platform::attach_child_guard(&child);
    let pid = child.id().unwrap_or(0);

    let (line_tx, mut line_rx) = tokio::sync::mpsc::channel::<String>(256);
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(drain_lines(stderr, line_tx.clone()));
    }
    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(drain_lines(stdout, line_tx.clone()));
    }
    drop(line_tx);

    let last_error_line: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let err_slot = Arc::clone(&last_error_line);
    let mut sender_lines = sender.clone();
    let forwarder = tokio::spawn(async move {
        while let Some(line) = line_rx.recv().await {
            let redacted = security::redact_secrets(&line);
            let lower = redacted.to_ascii_lowercase();
            if lower.contains("fatal error")
                || lower.contains("critical:")
                || lower.contains("error :")
                || lower.contains("invalid_grant")
                || lower.contains("token expired")
            {
                if let Ok(mut guard) = err_slot.lock() {
                    *guard = Some(redacted.clone());
                }
            }
            if sender_lines
                .send(MountEvent {
                    account_id,
                    kind: MountEventKind::Log(redacted),
                })
                .await
                .is_err()
            {
                break;
            }
        }
    });

    // Wait for real mount readiness (FUSE healthy + loopback RC reachable) before reporting Started.
    let mut startup_exited: Option<Option<i32>> = None;
    let mut startup_cancelled = false;
    for _ in 0..32 {
        if let Ok(Some(exit_status)) = child.try_wait() {
            startup_exited = Some(exit_status.code());
            break;
        }
        if *cancel_rx.borrow() {
            startup_cancelled = true;
            break;
        }
        let fuse_ok = platform::is_mount_healthy(&account.mount_target);
        if fuse_ok
            && rc_client::fetch_vfs_stats(rc_port, &rc_user, &rc_pass)
                .await
                .is_ok()
        {
            break;
        }
        tokio::select! {
            wait_res = child.wait() => {
                startup_exited = Some(wait_res.ok().and_then(|s| s.code()));
                break;
            }
            _ = wait_for_cancel(&mut cancel_rx) => {
                startup_cancelled = true;
                break;
            }
            _ = tokio::time::sleep(Duration::from_millis(250)) => {}
        }
    }

    if startup_cancelled {
        let _ = rc_client::graceful_quit(rc_port, &rc_user, &rc_pass).await;
        platform::unmount_path(&account.mount_target, false).await;
        let status = match tokio::time::timeout(Duration::from_secs(3), child.wait()).await {
            Ok(res) => res.ok(),
            Err(_) => {
                let _ = child.kill().await;
                platform::unmount_path(&account.mount_target, true).await;
                child.wait().await.ok()
            }
        };
        let _ = forwarder.await;
        let _ = send_ev(
            &mut sender,
            account_id,
            MountEventKind::Stopped {
                exit_code: status.and_then(|s| s.code()),
                cancelled: true,
            },
        )
        .await;
        return;
    }

    if let Some(code) = startup_exited {
        let _ = forwarder.await;
        let _ = platform::recover_stale_or_orphan_mount(&account.mount_target).await;
        let detail = last_error_line
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or_else(|| format!("Mount exited during startup (code {code:?})."));
        let _ = send_ev(
            &mut sender,
            account_id,
            MountEventKind::FailedToStart(detail),
        )
        .await;
        return;
    }

    if settings.sync_file_manager_bookmarks {
        platform::sync_file_manager_bookmark(&account.mount_target, &explorer_title, true).await;
    }

    let _ = send_ev(
        &mut sender,
        account_id,
        MountEventKind::Started {
            pid,
            rc_port,
            rc_user: rc_user.clone(),
            rc_pass: rc_pass.clone(),
        },
    )
    .await;

    let mut cancelled = false;
    let status = tokio::select! {
        wait_res = child.wait() => wait_res.ok(),
        _ = wait_for_cancel(&mut cancel_rx) => {
            cancelled = true;
            let _ = rc_client::graceful_quit(rc_port, &rc_user, &rc_pass).await;
            platform::unmount_path(&account.mount_target, false).await;
            match tokio::time::timeout(Duration::from_secs(4), child.wait()).await {
                Ok(res) => res.ok(),
                Err(_) => {
                    platform::send_graceful_terminate(pid);
                    match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
                        Ok(res) => res.ok(),
                        Err(_) => {
                            let _ = child.kill().await;
                            platform::unmount_path(&account.mount_target, true).await;
                            child.wait().await.ok()
                        }
                    }
                }
            }
        }
    };

    if !cancelled {
        let _ = platform::recover_stale_or_orphan_mount(&account.mount_target).await;
    }

    let label = format!(
        "{} ({})",
        account.display_name,
        account.provider.folder_group_name()
    );
    platform::sync_file_manager_bookmark(&account.mount_target, &label, false).await;
    // Remove the empty mountpoint folder only if unmounted & empty (`remove_dir` never deletes non-empty dirs).
    if !security::is_windows_drive_letter(&account.mount_target)
        && !platform::is_mount_healthy(&account.mount_target)
    {
        let _ = tokio::fs::remove_dir(account.mount_target.trim()).await;
    }

    let _ = forwarder.await;
    let exit_code = status.and_then(|s| s.code());
    let _ = send_ev(
        &mut sender,
        account_id,
        MountEventKind::Stopped {
            exit_code,
            cancelled,
        },
    )
    .await;
}

async fn drain_lines<R>(reader: R, tx: tokio::sync::mpsc::Sender<String>)
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut buf_reader = BufReader::new(reader);
    let mut raw = Vec::new();
    while let Ok(n) = buf_reader.read_until(b'\n', &mut raw).await {
        if n == 0 {
            break;
        }
        while matches!(raw.last(), Some(b'\n' | b'\r')) {
            raw.pop();
        }
        let line = String::from_utf8_lossy(&raw).into_owned();
        if !line.trim().is_empty() && tx.send(line).await.is_err() {
            break;
        }
        raw.clear();
    }
}

async fn wait_for_cancel(cancel_rx: &mut watch::Receiver<bool>) {
    while !*cancel_rx.borrow() {
        if cancel_rx.changed().await.is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_realtime_full_vfs_args_with_loopback_rc() {
        let settings = AppSettings::default();
        let args = build_realtime_mount_args(
            "gdrive_work",
            "/home/user/CloudDrives/Google Drive/Work",
            "GDRIVE - Work",
            15577,
            &settings,
            10,
        );
        assert!(args.windows(2).any(|w| w == ["--vfs-cache-mode", "full"]));
        assert!(args.windows(2).any(|w| w == ["--vfs-write-back", "5s"]));
        assert!(args.windows(2).any(|w| w == ["--poll-interval", "15s"]));
        assert!(args.windows(2).any(|w| w == ["--contimeout", "15s"]));
        assert!(args.windows(2).any(|w| w == ["--timeout", "30s"]));
        assert!(args.windows(2).any(|w| w == ["--low-level-retries", "5"]));
        assert!(args.windows(2).any(|w| w == ["--rc-addr", "127.0.0.1:15577"]));
        let sep = args.iter().position(|a| a == "--").expect("-- separator");
        assert_eq!(args[sep + 1], "gdrive_work:");
        assert_eq!(args[sep + 2], "/home/user/CloudDrives/Google Drive/Work");
    }

    #[test]
    fn reconnect_backoff_is_bounded_and_blocks_non_retryable_causes() {
        assert_eq!(reconnect_backoff_secs(0), None);
        assert_eq!(reconnect_backoff_secs(1), Some(3));
        assert_eq!(reconnect_backoff_secs(2), Some(8));
        assert_eq!(reconnect_backoff_secs(3), Some(20));
        assert_eq!(reconnect_backoff_secs(4), Some(45));
        assert_eq!(reconnect_backoff_secs(5), None);

        assert!(should_auto_reconnect(false, false, false, false, 1));
        assert!(should_auto_reconnect(false, false, false, false, 4));
        assert!(!should_auto_reconnect(false, false, false, false, 5));
        assert!(!should_auto_reconnect(true, false, false, false, 1));
        assert!(!should_auto_reconnect(false, true, false, false, 1));
        assert!(!should_auto_reconnect(false, false, true, false, 1));
        assert!(!should_auto_reconnect(false, false, false, true, 1));
        assert!(is_non_empty_local_folder_error(
            "Mount folder '/mnt/x' is not empty. Choose an empty folder."
        ));
        assert!(!is_non_empty_local_folder_error(
            "Fatal error: directory already mounted"
        ));
    }
}
