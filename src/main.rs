//! Entry point for Linux Cloud Drive (`iced::daemon`) with automatic headless/xrdp software renderer fallback.

mod accounts;
mod history;
mod platform;
mod engine;
mod security;
mod tray;
mod ui;

use std::path::Path;
use ui::app::App;

fn main() -> iced::Result {
    // On Linux without GPU DRI render nodes (e.g. Oracle VM xrdp XFCE sessions), default to
    // tiny-skia CPU rendering so Iced renders crisply without Vulkan/wgpu surface panics.
    #[cfg(target_os = "linux")]
    if std::env::var_os("ICED_BACKEND").is_none() {
        let has_dri = Path::new("/dev/dri/renderD128").exists();
        let is_xrdp = std::env::var_os("XRDP_SESSION").is_some()
            || std::env::var("DISPLAY").is_ok_and(|d| d.starts_with(":1"));
        if !has_dri || is_xrdp {
            std::env::set_var("ICED_BACKEND", "tiny-skia");
        }
    }

    let _instance_guard = match platform::acquire_single_instance() {
        Ok(Some(guard)) => Some(guard),
        Ok(None) => return Ok(()),
        Err(err) => {
            eprintln!("[Linux Cloud Drive] Single-instance lock warning: {err}");
            None
        }
    };

    iced::daemon(App::title, App::update, App::view)
        .subscription(App::subscription)
        .theme(App::theme)
        .run_with(App::new)
}
