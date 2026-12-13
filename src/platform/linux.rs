//! Linux XFCE / FUSE3 / GTK3 bookmark platform integration.

use crate::platform::{DriverStatus, LocalDiskSpace};
use crate::security;
use directories::BaseDirs;
use iced::futures::SinkExt;
use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener as StdUnixListener, UnixStream as StdUnixStream};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

static INSTANCE_LISTENER: OnceLock<Mutex<Option<StdUnixListener>>> = OnceLock::new();

/// Keeps an advisory `flock` lock and wakeup socket alive for single-instance enforcement on Linux.
pub struct SingleInstanceGuard {
    _lock_file: File,
    socket_path: PathBuf,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

fn single_instance_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return p;
        }
    }
    if let Some(base) = BaseDirs::new() {
        let dir = base.cache_dir().join("linux-cloud-drive");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    std::env::temp_dir()
}

fn acquire_single_instance_in_dir(
    dir: &Path,
) -> Result<Option<(SingleInstanceGuard, StdUnixListener)>, String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to prepare single-instance runtime directory: {e}"))?;
    let lock_path = dir.join("linux-cloud-drive.lock");
    let socket_path = dir.join("linux-cloud-drive.sock");

    let lock_file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| {
            format!(
                "Failed to open single-instance lock '{}': {e}",
                lock_path.display()
            )
        })?;
    let _ = std::fs::set_permissions(&lock_path, std::fs::Permissions::from_mode(0o600));

    let rc = unsafe { libc::flock(lock_file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EWOULDBLOCK) || err.raw_os_error() == Some(libc::EAGAIN)
        {
            if let Ok(mut stream) = StdUnixStream::connect(&socket_path) {
                let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                let _ = stream.write_all(b"SHOW\n");
                let _ = stream.flush();
            }
            return Ok(None);
        }
        return Err(format!("Failed to lock single-instance file: {err}"));
    }

    let _ = std::fs::remove_file(&socket_path);
    let listener = StdUnixListener::bind(&socket_path).map_err(|e| {
        format!(
            "Failed to bind single-instance wakeup socket '{}': {e}",
            socket_path.display()
        )
    })?;
    let _ = std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600));
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed to set wakeup socket nonblocking: {e}"))?;

    Ok(Some((
        SingleInstanceGuard {
            _lock_file: lock_file,
            socket_path,
        },
        listener,
    )))
}

pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    let dir = single_instance_dir();
    match acquire_single_instance_in_dir(&dir)? {
        Some((guard, listener)) => {
            let slot = INSTANCE_LISTENER.get_or_init(|| Mutex::new(None));
            if let Ok(mut lock) = slot.lock() {
                *lock = Some(listener);
            }
            Ok(Some(guard))
        }
        None => Ok(None),
    }
}

pub fn single_instance_wakeup_subscription() -> impl iced::futures::Stream<Item = ()> {
    iced::stream::channel(8, |mut sender| async move {
        let std_listener = INSTANCE_LISTENER
            .get()
            .and_then(|slot| slot.lock().ok())
            .and_then(|mut guard| guard.take());
        let Some(std_listener) = std_listener else {
            std::future::pending::<()>().await;
            return;
        };
        let Ok(listener) = tokio::net::UnixListener::from_std(std_listener) else {
            std::future::pending::<()>().await;
            return;
        };
        loop {
            match listener.accept().await {
                Ok((mut stream, _)) => {
                    let mut buf = [0u8; 32];
                    let n = tokio::time::timeout(Duration::from_millis(500), stream.read(&mut buf))
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .unwrap_or(0);
                    let cmd = String::from_utf8_lossy(&buf[..n]);
                    if (cmd.trim().is_empty() || cmd.contains("SHOW"))
                        && sender.send(()).await.is_err()
                    {
                        break;
                    }
                }
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
            }
        }
    })
}

fn unescape_proc_mount_field(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let oct = &bytes[i + 1..i + 4];
            if oct.iter().all(|b| (b'0'..=b'7').contains(b)) {
                let val = ((oct[0] - b'0') << 6) | ((oct[1] - b'0') << 3) | (oct[2] - b'0');
                out.push(val);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn normalize_mount_path(path: &str) -> &str {
    let trimmed = path.trim();
    if trimmed == "/" {
        "/"
    } else {
        trimmed.trim_end_matches('/')
    }
}

/// Parses `/proc/mounts` lines and returns the filesystem type of the topmost mount at `target_path`.
pub fn find_mount_fstype_in_proc_mounts(content: &str, target_path: &str) -> Option<String> {
    let needle = normalize_mount_path(target_path);
    if needle.is_empty() {
        return None;
    }
    let mut found = None;
    for line in content.lines() {
        let mut fields = line.split_whitespace();
        let _source = fields.next()?;
        let mount_point_raw = fields.next()?;
        let fstype = fields.next()?;
        let mount_point = unescape_proc_mount_field(mount_point_raw);
        if normalize_mount_path(&mount_point) == needle {
            found = Some(fstype.to_string());
        }
    }
    found
}

/// Returns true only for FUSE mounts created by this app's cloud storage engine.
pub fn is_cloud_fuse_fstype(fstype: &str) -> bool {
    let expected = format!("fuse.{}", crate::engine::binary::ENGINE_BIN);
    fstype == expected
}

/// Returns true when `path` is a broken/disconnected FUSE endpoint (`ENOTCONN`).
pub fn is_stale_fuse_mount(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .err()
        .and_then(|e| e.raw_os_error())
        == Some(libc::ENOTCONN)
}

fn current_mount_fstype(mount_point: &str) -> Option<String> {
    let content = std::fs::read_to_string("/proc/mounts").ok()?;
    find_mount_fstype_in_proc_mounts(&content, mount_point)
}

/// Returns true when `mount_point` is actively mounted as our cloud FUSE filesystem and readable.
pub fn is_mount_healthy(mount_point: &str) -> bool {
    let trimmed = mount_point.trim();
    if trimmed.is_empty() {
        return false;
    }
    let Some(fstype) = current_mount_fstype(trimmed) else {
        return false;
    };
    is_cloud_fuse_fstype(&fstype) && !is_stale_fuse_mount(Path::new(trimmed))
}

/// Detects and clears an orphan or broken cloud FUSE mount before mounting, without hiding local files.
pub async fn recover_stale_or_orphan_mount(mount_point: &str) -> Result<bool, String> {
    let trimmed = mount_point.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Ok(false);
    }
    let path = Path::new(trimmed);
    let stale = is_stale_fuse_mount(path);
    let cloud_mounted = current_mount_fstype(trimmed)
        .as_deref()
        .is_some_and(is_cloud_fuse_fstype);
    if !stale && !cloud_mounted {
        return Ok(false);
    }

    unmount_path(trimmed, false).await;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let still_stale = is_stale_fuse_mount(path);
        let still_mounted = current_mount_fstype(trimmed)
            .as_deref()
            .is_some_and(is_cloud_fuse_fstype);
        if !still_stale && !still_mounted {
            return Ok(true);
        }
    }

    unmount_path(trimmed, true).await;
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let still_stale = is_stale_fuse_mount(path);
        let still_mounted = current_mount_fstype(trimmed)
            .as_deref()
            .is_some_and(is_cloud_fuse_fstype);
        if !still_stale && !still_mounted {
            return Ok(true);
        }
    }

    Err(format!(
        "Mount folder '{trimmed}' is still held by a busy FUSE mount. Close open files or terminals inside it and click Mount again."
    ))
}

pub fn configure_child_process(cmd: &mut Command) {
    let parent_pid = unsafe { libc::getpid() };
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() != parent_pid {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "Parent UI process exited before exec",
                ));
            }
            Ok(())
        });
    }
}

pub fn check_mount_driver() -> DriverStatus {
    let fuse_dev = Path::new("/dev/fuse").exists();
    let fusermount = which::which("fusermount3").or_else(|_| which::which("fusermount"));
    match (fuse_dev, fusermount) {
        (true, Ok(bin)) => DriverStatus {
            available: true,
            name: "FUSE3".to_string(),
            detail: format!("Ready ({})", bin.display()),
        },
        (false, _) => DriverStatus {
            available: false,
            name: "FUSE3".to_string(),
            detail: "/dev/fuse is missing. Install fuse3 to mount cloud drives.".to_string(),
        },
        (true, Err(_)) => DriverStatus {
            available: false,
            name: "FUSE3".to_string(),
            detail: "fusermount3 was not found in PATH.".to_string(),
        },
    }
}

pub fn send_graceful_terminate(pid: u32) {
    if pid > 0 {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
    }
}

pub async fn unmount_path(mount_point: &str, lazy: bool) {
    if mount_point.trim().is_empty() || mount_point.contains('\0') {
        return;
    }
    if let Ok(bin) = which::which("fusermount3").or_else(|_| which::which("fusermount")) {
        let flag = if lazy { "-uz" } else { "-u" };
        let _ = Command::new(bin)
            .args([flag, "--", mount_point])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
}

pub fn open_in_file_manager(path: &str) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.starts_with('-') {
        return Err("Invalid folder path.".to_string());
    }
    let opener = which::which("thunar")
        .or_else(|_| which::which("dolphin"))
        .or_else(|_| which::which("xdg-open"))
        .map_err(|_| "No file manager (thunar, dolphin, xdg-open) found in PATH.".to_string())?;

    let mut cmd = std::process::Command::new(&opener);
    let exe_name = opener
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if exe_name == "xdg-open" {
        let canonical = std::fs::canonicalize(trimmed)
            .map_err(|e| format!("Cannot resolve folder '{trimmed}': {e}"))?;
        cmd.arg(canonical);
    } else {
        cmd.args(["--", trimmed]);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to open file manager: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Finds an installed desktop web browser binary directly (preferring `/snap/bin/chromium` on Ubuntu).
pub fn resolve_browser_binary() -> Option<PathBuf> {
    let snap_chromium = Path::new("/snap/bin/chromium");
    if snap_chromium.is_file() {
        return Some(snap_chromium.to_path_buf());
    }
    for candidate in [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "firefox",
        "brave-browser",
        "microsoft-edge",
    ] {
        if let Ok(path) = which::which(candidate) {
            return Some(path);
        }
    }
    None
}

pub fn open_browser_url(url: &str) -> Result<(), String> {
    security::validate_http_url(url)?;
    let opener = resolve_browser_binary()
        .or_else(|| which::which("xdg-open").ok())
        .ok_or_else(|| "No web browser (chromium, firefox, or xdg-open) found in PATH.".to_string())?;
    let mut child = std::process::Command::new(opener)
        .arg(url.trim())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to open browser: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn gtk_bookmarks_path() -> Option<PathBuf> {
    BaseDirs::new().map(|b| b.config_dir().join("gtk-3.0").join("bookmarks"))
}

/// Percent-encodes a local UNIX path into a `file://` URI suitable for GTK-3.0/Thunar bookmarks.
pub fn path_to_file_uri(path: &str) -> String {
    let mut uri = String::from("file://");
    for byte in path.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                uri.push(*byte as char);
            }
            other => {
                uri.push_str(&format!("%{other:02X}"));
            }
        }
    }
    uri
}

/// Pure function updating GTK-3.0 bookmarks lines without duplicating entries.
pub fn update_gtk_bookmarks_content(existing: &str, uri: &str, label: &str, add: bool) -> String {
    let clean_label: String = label
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string();
    let mut lines: Vec<String> = existing
        .lines()
        .map(str::trim_end)
        .filter(|line| {
            let first_token = line.split_whitespace().next().unwrap_or("");
            first_token != uri
        })
        .map(ToString::to_string)
        .collect();

    if add {
        if clean_label.is_empty() {
            lines.push(uri.to_string());
        } else {
            lines.push(format!("{uri} {clean_label}"));
        }
    }

    if lines.is_empty() {
        String::new()
    } else {
        let mut joined = lines.join("\n");
        joined.push('\n');
        joined
    }
}

pub async fn sync_file_manager_bookmark(mount_point: &str, label: &str, add: bool) {
    let Some(path) = gtk_bookmarks_path() else {
        return;
    };
    let uri = path_to_file_uri(mount_point.trim());
    let existing = tokio::fs::read_to_string(&path).await.unwrap_or_default();
    let updated = update_gtk_bookmarks_content(&existing, &uri, label, add);
    if existing == updated {
        return;
    }
    if let Some(parent) = path.parent() {
        if tokio::fs::create_dir_all(parent).await.is_err() {
            return;
        }
    }
    let tmp = path.with_extension("bookmarks.tmp");
    if tokio::fs::write(&tmp, updated).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, &path).await;
    }
}

/// Queries total and available bytes on a local filesystem mount via POSIX `statvfs`.
pub fn local_disk_space(path: &str) -> Option<LocalDiskSpace> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    let c_path = CString::new(trimmed).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut st) };
    if rc != 0 {
        return None;
    }
    let frag = if st.f_frsize > 0 {
        st.f_frsize as u64
    } else {
        st.f_bsize as u64
    };
    let total_bytes = (st.f_blocks as u64).saturating_mul(frag);
    let free_bytes = (st.f_bavail as u64).saturating_mul(frag);
    (total_bytes > 0).then_some(LocalDiskSpace {
        total_bytes,
        free_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_spaces_and_updates_gtk_bookmarks_idempotently() {
        let uri = path_to_file_uri("/home/user/CloudDrives/Google Drive/My Account");
        assert_eq!(
            uri,
            "file:///home/user/CloudDrives/Google%20Drive/My%20Account"
        );

        let initial = "file:///home/user/Documents Docs\n";
        let added = update_gtk_bookmarks_content(initial, &uri, "GDrive (Kerja)", true);
        assert!(added.contains("file:///home/user/Documents Docs\n"));
        assert!(added.contains("GDrive (Kerja)\n"));

        let added_again = update_gtk_bookmarks_content(&added, &uri, "GDrive (Kerja)", true);
        assert_eq!(added, added_again);

        let removed = update_gtk_bookmarks_content(&added_again, &uri, "GDrive (Kerja)", false);
        assert_eq!(removed, initial);
    }

    #[test]
    fn parses_proc_mounts_with_spaces_and_detects_cloud_fuse() {
        let engine_fs = format!("fuse.{}", crate::engine::binary::ENGINE_BIN);
        let sample = format!(
            "/dev/sda1 / ext4 rw,relatime 0 0\n\
             portal /run/user/1001/doc fuse.portal rw 0 0\n\
             my_google_drive: /home/user/CloudDrives/Google\\040Drive/My\\040Google\\040Drive {engine_fs} rw,nosuid 0 0\n"
        );
        let found = find_mount_fstype_in_proc_mounts(
            &sample,
            "/home/user/CloudDrives/Google Drive/My Google Drive/",
        );
        assert_eq!(found.as_deref(), Some(engine_fs.as_str()));
        assert!(is_cloud_fuse_fstype(found.as_deref().unwrap()));
        assert!(!is_cloud_fuse_fstype("ext4"));
        assert!(!is_cloud_fuse_fstype("fuse.portal"));
        assert_eq!(
            find_mount_fstype_in_proc_mounts(&sample, "/home/user/CloudDrives/Google Drive"),
            None
        );
    }

    #[test]
    fn single_instance_lock_blocks_second_process_until_dropped() {
        let tmp = std::env::temp_dir().join(format!("lcd-lock-test-{}", uuid::Uuid::new_v4()));
        let first = acquire_single_instance_in_dir(&tmp)
            .expect("first lock should succeed")
            .expect("first guard should be Some");
        let second =
            acquire_single_instance_in_dir(&tmp).expect("second lock check should succeed");
        assert!(second.is_none(), "second instance must detect active lock");
        drop(first);
        let third = acquire_single_instance_in_dir(&tmp)
            .expect("re-acquire after drop should succeed")
            .expect("third guard should be Some");
        drop(third);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn reads_real_local_root_disk_space() {
        let space = local_disk_space("/").expect("root disk space");
        assert!(space.total_bytes > 0);
        assert!(space.free_bytes <= space.total_bytes);
    }
}
