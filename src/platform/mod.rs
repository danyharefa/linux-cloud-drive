//! Cross-platform OS integration layer (Linux FUSE3/Thunar & Windows WinFsp/Explorer).

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

use std::collections::HashSet;
use tokio::process::{Child, Command};

/// Status of the OS virtual filesystem mount driver (`FUSE3` on Linux, `WinFsp` on Windows).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverStatus {
    pub available: bool,
    pub name: String,
    pub detail: String,
}

/// Real local filesystem capacity (`statvfs` on Linux) for the `Local Disk` tile in `This PC`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalDiskSpace {
    pub total_bytes: u64,
    pub free_bytes: u64,
}

/// Returns total and available disk bytes for a local path (`/` on Linux).
pub fn local_disk_space(path: &str) -> Option<LocalDiskSpace> {
    #[cfg(target_os = "linux")]
    return linux::local_disk_space(path);
    #[cfg(target_os = "windows")]
    return windows::local_disk_space(path);
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = path;
        None
    }
}

/// Configures child subprocesses so they terminate when the GUI process exits unexpectedly.
pub fn configure_child_process(cmd: &mut Command) {
    #[cfg(target_os = "linux")]
    linux::configure_child_process(cmd);
    #[cfg(target_os = "windows")]
    windows::configure_child_process(cmd);
}

/// Optional post-spawn orphan protection (Windows Win32 Job Objects; no-op on Linux).
pub struct ChildGuard {
    #[cfg(target_os = "windows")]
    _inner: windows::WinJobGuard,
}

pub fn attach_child_guard(child: &Child) -> ChildGuard {
    #[cfg(target_os = "windows")]
    {
        ChildGuard {
            _inner: windows::attach_job_object(child),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = child;
        ChildGuard {}
    }
}

/// Checks whether the host OS virtual filesystem driver is ready.
pub fn check_mount_driver() -> DriverStatus {
    #[cfg(target_os = "linux")]
    return linux::check_mount_driver();
    #[cfg(target_os = "windows")]
    return windows::check_mount_driver();
}

/// Terminates a spawned process gracefully if possible, or returns false to escalate.
pub fn send_graceful_terminate(pid: u32) {
    #[cfg(target_os = "linux")]
    linux::send_graceful_terminate(pid);
    #[cfg(not(target_os = "linux"))]
    let _ = pid;
}

/// Unmounts a virtual drive path on OSes that use FUSE mount helpers.
pub async fn unmount_path(mount_point: &str, lazy: bool) {
    #[cfg(target_os = "linux")]
    linux::unmount_path(mount_point, lazy).await;
    #[cfg(not(target_os = "linux"))]
    let (_, _) = (mount_point, lazy);
}

/// Opens a local folder or mounted drive inside the native OS file manager.
pub fn open_in_file_manager(path: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return linux::open_in_file_manager(path);
    #[cfg(target_os = "windows")]
    return windows::open_in_file_manager(path);
}

/// Adds or removes a file manager sidebar bookmark (`~/.config/gtk-3.0/bookmarks` for Thunar on Linux).
pub async fn sync_file_manager_bookmark(mount_point: &str, label: &str, add: bool) {
    #[cfg(target_os = "linux")]
    linux::sync_file_manager_bookmark(mount_point, label, add).await;
    #[cfg(not(target_os = "linux"))]
    let (_, _, _) = (mount_point, label, add);
}

/// Resolves an installed desktop browser binary path when explicit `$BROWSER` is helpful.
pub fn resolve_browser_binary() -> Option<std::path::PathBuf> {
    #[cfg(target_os = "linux")]
    return linux::resolve_browser_binary();
    #[cfg(target_os = "windows")]
    return windows::resolve_browser_binary();
}

/// Opens an HTTP/HTTPS URL in the user's desktop browser.
pub fn open_browser_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return linux::open_browser_url(url);
    #[cfg(target_os = "windows")]
    return windows::open_browser_url(url);
}

/// Returns uppercase drive letters currently occupied on Windows (empty set on Linux).
pub fn used_drive_letters() -> HashSet<String> {
    #[cfg(target_os = "windows")]
    return windows::used_drive_letters();
    #[cfg(not(target_os = "windows"))]
    HashSet::new()
}

/// Returns free Windows drive letters (`G:`..`Z:`) available for new mounts.
pub fn available_drive_letters() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        let used = used_drive_letters();
        ('G'..='Z')
            .map(|c| format!("{c}:"))
            .filter(|l| !used.contains(l))
            .collect()
    }
    #[cfg(not(target_os = "windows"))]
    Vec::new()
}

/// Holds the OS single-instance lock for the lifetime of the desktop process.
pub struct SingleInstanceGuard {
    #[cfg(target_os = "linux")]
    _inner: linux::SingleInstanceGuard,
    #[cfg(target_os = "windows")]
    _inner: windows::SingleInstanceGuard,
}

/// Acquires the single-instance lock. Returns `Ok(None)` if an existing instance was signaled to show its window.
pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    #[cfg(target_os = "linux")]
    return linux::acquire_single_instance()
        .map(|opt| opt.map(|inner| SingleInstanceGuard { _inner: inner }));
    #[cfg(target_os = "windows")]
    return windows::acquire_single_instance()
        .map(|opt| opt.map(|inner| SingleInstanceGuard { _inner: inner }));
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    Ok(Some(SingleInstanceGuard {}))
}

/// Emits an event whenever a second launch asks the running instance to show its window.
pub fn single_instance_wakeup_subscription() -> impl iced::futures::Stream<Item = ()> {
    #[cfg(target_os = "linux")]
    {
        linux::single_instance_wakeup_subscription()
    }
    #[cfg(not(target_os = "linux"))]
    {
        iced::stream::channel(1, |_sender| async move {
            std::future::pending::<()>().await;
        })
    }
}

/// Clears a stale or orphan cloud FUSE mount before mounting on Linux; no-op on Windows.
pub async fn recover_stale_or_orphan_mount(mount_point: &str) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    return linux::recover_stale_or_orphan_mount(mount_point).await;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = mount_point;
        Ok(false)
    }
}

/// Returns true when the OS virtual mount at `mount_point` is active and responsive.
pub fn is_mount_healthy(mount_point: &str) -> bool {
    #[cfg(target_os = "linux")]
    return linux::is_mount_healthy(mount_point);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = mount_point;
        true
    }
}
