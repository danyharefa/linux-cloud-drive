//! Cross-platform system tray integration using `tray-icon` (`ksni` on Linux, Win32 on Windows).

use iced::futures::SinkExt;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    MountAll,
    Quit,
}

pub struct TrayHandle {
    _tray: TrayIcon,
}

pub fn init_tray() -> Result<(TrayHandle, String, String, String), String> {
    let show_item = MenuItem::new("Open Linux Cloud Drive", true, None);
    let mount_all_item = MenuItem::new("Mount All Drives", true, None);
    let quit_item = MenuItem::new("Quit & Unmount All", true, None);
    let show_id = show_item.id().0.clone();
    let mount_all_id = mount_all_item.id().0.clone();
    let quit_id = quit_item.id().0.clone();

    let menu = Menu::new();
    menu.append(&show_item)
        .map_err(|e| format!("Failed to add tray menu item: {e}"))?;
    menu.append(&mount_all_item)
        .map_err(|e| format!("Failed to add tray menu item: {e}"))?;
    menu.append(&quit_item)
        .map_err(|e| format!("Failed to add tray menu item: {e}"))?;

    let icon = build_tray_icon()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Linux Cloud Drive")
        .with_icon(icon)
        .build()
        .map_err(|e| format!("Failed to create system tray: {e}"))?;

    Ok((TrayHandle { _tray: tray }, show_id, mount_all_id, quit_id))
}

pub fn tray_subscription(
    show_id: String,
    mount_all_id: String,
    quit_id: String,
) -> impl iced::futures::Stream<Item = TrayAction> {
    iced::stream::channel(32, move |mut sender| async move {
        let menu_rx = MenuEvent::receiver();
        let tray_rx = TrayIconEvent::receiver();

        loop {
            while let Ok(event) = menu_rx.try_recv() {
                if event.id.0 == show_id {
                    let _ = sender.send(TrayAction::ShowWindow).await;
                } else if event.id.0 == mount_all_id {
                    let _ = sender.send(TrayAction::MountAll).await;
                } else if event.id.0 == quit_id {
                    let _ = sender.send(TrayAction::Quit).await;
                }
            }
            while let Ok(event) = tray_rx.try_recv() {
                if matches!(
                    event,
                    TrayIconEvent::Click { .. } | TrayIconEvent::DoubleClick { .. }
                ) {
                    let _ = sender.send(TrayAction::ShowWindow).await;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        }
    })
}

fn build_tray_icon() -> Result<Icon, String> {
    let rgba = include_bytes!("../assets/icon-64.rgba").to_vec();
    Icon::from_rgba(rgba, 64, 64).map_err(|e| format!("Failed to build tray icon: {e}"))
}
