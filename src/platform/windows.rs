//! Windows WinFsp, Job Object anti-orphan, Explorer, and drive letter helpers.

use crate::platform::{DriverStatus, LocalDiskSpace};
use crate::security;
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Stdio;
use tokio::process::{Child, Command};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct WinJobGuard {
    handle: HANDLE,
}

unsafe impl Send for WinJobGuard {}
unsafe impl Sync for WinJobGuard {}

impl Drop for WinJobGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

pub fn configure_child_process(cmd: &mut Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub fn attach_job_object(child: &Child) -> WinJobGuard {
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return WinJobGuard {
                handle: std::ptr::null_mut(),
            };
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let _ = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if let Some(raw_handle) = child.raw_handle() {
            let _ = AssignProcessToJobObject(job, raw_handle as HANDLE);
        }
        WinJobGuard { handle: job }
    }
}

pub fn check_mount_driver() -> DriverStatus {
    let candidates = [
        r"C:\Program Files (x86)\WinFsp\bin\winfsp-x64.dll",
        r"C:\Program Files\WinFsp\bin\winfsp-x64.dll",
        r"C:\Program Files (x86)\WinFsp",
        r"C:\Program Files\WinFsp",
    ];
    for c in candidates {
        if Path::new(c).exists() {
            return DriverStatus {
                available: true,
                name: "WinFsp".to_string(),
                detail: format!("Ready ({c})"),
            };
        }
    }
    DriverStatus {
        available: false,
        name: "WinFsp".to_string(),
        detail: "WinFsp not found. Install WinFsp (winfsp.dev) to mount drives on Windows."
            .to_string(),
    }
}

pub fn open_in_file_manager(path: &str) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("Invalid mount path.".to_string());
    }
    let target = if security::is_windows_drive_letter(trimmed) && trimmed.len() == 2 {
        format!("{trimmed}\\")
    } else {
        trimmed.to_string()
    };
    std::process::Command::new("explorer.exe")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open Windows Explorer: {e}"))
}

pub fn resolve_browser_binary() -> Option<std::path::PathBuf> {
    None
}

pub fn open_browser_url(url: &str) -> Result<(), String> {
    security::validate_http_url(url)?;
    std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url.trim()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Failed to open browser: {e}"))
}

pub fn used_drive_letters() -> HashSet<String> {
    let mask = unsafe { GetLogicalDrives() };
    let mut set = HashSet::new();
    for i in 0..26u32 {
        if (mask & (1u32 << i)) != 0 {
            let letter = (b'A' + i as u8) as char;
            set.insert(format!("{letter}:"));
        }
    }
    set
}

/// shortcut: returns None on Windows until Win32 GetDiskFreeSpaceExW is compiled on a Windows host.
pub fn local_disk_space(_path: &str) -> Option<LocalDiskSpace> {
    None
}

/// Placeholder single-instance guard on Windows.
// shortcut: Windows single-instance mutex not implemented yet, add CreateMutexW when cutting Windows release.
pub struct SingleInstanceGuard;

pub fn acquire_single_instance() -> Result<Option<SingleInstanceGuard>, String> {
    Ok(Some(SingleInstanceGuard))
}
