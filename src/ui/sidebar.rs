//! Left navigation sidebar matching the Cloud Drive Dark/Light dashboard design.

use crate::ui::app::{format_bytes_explorer, App, Message, QuotaState, Tab};
use crate::ui::theme;
use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let dark = app.settings.dark_mode;
    let c = theme::palette(dark);

    // 1. Brand Header
    let brand_header = container(
        row![
            theme::brand_svg(theme::BRAND_SVG, 34.0),
            column![
                text("Cloud Drive").size(15).color(c.text_primary),
                text("Linux Cloud Drive").size(11).color(c.text_muted),
            ]
            .spacing(1),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([14, 14]);

    // 2. OVERVIEW navigation
    let nav_item = |label: &'static str, icon: &'static [u8], tab: Tab, is_active: bool| {
        button(
            row![
                theme::icon_svg(
                    icon,
                    15.0,
                    if is_active {
                        c.accent_text
                    } else {
                        c.text_muted
                    }
                ),
                text(label).size(13).color(if is_active {
                    c.accent_text
                } else {
                    c.text_secondary
                }),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([8, 12])
        .style(theme::sidebar_nav_button(is_active))
        .on_press(if tab == Tab::Home {
            Message::DashGoThisPc
        } else {
            Message::SelectTab(tab)
        })
    };

    let overview_section = column![
        container(text("OVERVIEW").size(10).color(c.text_muted)).padding([2, 10]),
        nav_item(
            "Home",
            theme::HOME_SVG,
            Tab::Home,
            app.active_tab == Tab::Home && !app.dash_inside_drive,
        ),
        nav_item(
            "All Files",
            theme::FOLDER_SVG,
            Tab::Browser,
            app.active_tab == Tab::Browser,
        ),
        nav_item(
            "Activity & Logs",
            theme::ACTIVITY_SVG,
            Tab::Monitor,
            app.active_tab == Tab::Monitor,
        ),
        nav_item(
            "Settings",
            theme::SETTINGS_SVG,
            Tab::Settings,
            app.active_tab == Tab::Settings,
        ),
    ]
    .spacing(3);

    // 3. DEVICES & DRIVES
    let local_sub = match app.local_disk_space {
        Some(sp) if sp.total_bytes > 0 => format!(
            "{} free of {}",
            format_bytes_explorer(sp.free_bytes),
            format_bytes_explorer(sp.total_bytes)
        ),
        _ => "Linux local storage".to_string(),
    };
    let local_active = app.active_tab == Tab::Browser && app.browser_target_path == "/";

    let mut devices_col = column![
        container(text("DEVICES & DRIVES").size(10).color(c.text_muted)).padding([2, 10]),
        button(
            row![
                theme::brand_svg(theme::DRIVE_LOCAL_SVG, 20.0),
                column![
                    text("Local Disk (System)").size(12).color(c.text_primary),
                    text(local_sub).size(10).color(c.text_muted),
                ]
                .spacing(1)
                .width(Length::Fill),
            ]
            .spacing(9)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([7, 10])
        .style(theme::sidebar_nav_button(local_active))
        .on_press(Message::OpenQuickAccessPath("/".to_string())),
    ]
    .spacing(3);

    for (idx, acc) in app.accounts.iter().enumerate() {
        let is_active = app.active_tab == Tab::Home
            && app.dash_inside_drive
            && app.selected_account_id == Some(acc.id);
        let mount_handle = app.active_mounts.get(&acc.id);
        let is_reconnecting = app.reconnect_due.contains_key(&acc.id);
        let (dot_color, status_label, status_text_color) = match mount_handle {
            Some(h) if h.ready => (c.status_success, "Mounted", c.status_success),
            Some(_) => (c.status_warning, "Mounting...", c.status_warning),
            None if is_reconnecting => (c.status_warning, "Reconnecting...", c.status_warning),
            None => (c.border_ui, "Disconnected", c.text_muted),
        };

        devices_col = devices_col.push(
            button(
                row![
                    theme::brand_svg(theme::provider_svg_bytes(&acc.provider), 20.0),
                    column![
                        text(acc.explorer_title(idx))
                            .size(12)
                            .color(c.text_primary),
                        row![
                            theme::status_dot(dot_color),
                            text(status_label).size(10).color(status_text_color),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                ]
                .spacing(9)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([7, 10])
            .style(theme::sidebar_nav_button(is_active))
            .on_press(Message::DashOpenDrive(acc.id)),
        );
    }

    // 4. Primary Add Cloud Account button
    let add_btn = button(
        row![
            theme::icon_svg(theme::PLUS_SVG, 13.0, c.text_on_accent),
            text("Add Cloud Account").size(12).color(c.text_on_accent),
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([9, 12])
    .style(theme::button_primary)
    .on_press(Message::OpenAddAccountModal);

    // 5. Bottom Summary Cards: Total Cloud Storage + FUSE3 Driver Status
    let mut total_cloud: u64 = 0;
    let mut used_cloud: u64 = 0;
    for acc in &app.accounts {
        if let Some(QuotaState::Loaded(q)) = app.quotas.get(&acc.remote_name) {
            if let Some(t) = q.total_bytes {
                total_cloud = total_cloud.saturating_add(t);
                let used = q
                    .free_bytes
                    .map(|f| t.saturating_sub(f))
                    .or(q.used_bytes)
                    .unwrap_or(0);
                used_cloud = used_cloud.saturating_add(used);
            }
        }
    }
    let cloud_ratio = if total_cloud > 0 {
        (used_cloud as f64 / total_cloud as f64) as f32
    } else {
        0.0
    };
    let total_label = if total_cloud > 0 {
        format_bytes_explorer(total_cloud)
    } else {
        "--".to_string()
    };
    let used_label = if total_cloud > 0 {
        format!("{} Used", format_bytes_explorer(used_cloud))
    } else {
        "No quota yet".to_string()
    };

    let storage_summary_card = container(
        column![
            row![
                theme::icon_svg(theme::CLOUD_SVG, 16.0, c.accent_text),
                column![
                    text("Total Cloud Storage").size(10).color(c.text_muted),
                    row![
                        text(total_label).size(13).color(c.text_primary),
                        Space::new(Length::Fill, 1),
                        text(used_label).size(10).color(c.text_muted),
                    ]
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            theme::capacity_bar_widget(cloud_ratio, 6.0, dark),
        ]
        .spacing(7),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style(theme::stat_card_style);

    let pending_total: u64 = app
        .active_mounts
        .values()
        .map(|h| h.telemetry.uploads_in_progress)
        .sum();
    let driver_title = if !app.driver_status.available {
        format!("{} Missing", app.driver_status.name)
    } else if !app.active_mounts.is_empty() {
        format!("{} Mounted", app.driver_status.name)
    } else {
        format!("{} Ready", app.driver_status.name)
    };
    let driver_sub = if pending_total > 0 {
        format!("Realtime: Syncing {pending_total}")
    } else if !app.active_mounts.is_empty() {
        "Realtime: Synced".to_string()
    } else {
        "Realtime: Idle".to_string()
    };
    let driver_tint = if app.driver_status.available {
        c.status_success
    } else {
        c.status_danger
    };

    let driver_card = button(
        row![
            theme::icon_svg(theme::REFRESH_SVG, 15.0, driver_tint),
            column![
                text(driver_title).size(12).color(c.text_primary),
                text(driver_sub).size(10).color(c.text_muted),
            ]
            .spacing(1)
            .width(Length::Fill),
            text(">").size(12).color(c.text_muted),
        ]
        .spacing(9)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding([9, 12])
    .style(theme::button_secondary)
    .on_press(Message::SelectTab(Tab::Settings));

    let nav_scroll = scrollable(
        column![
            overview_section,
            container(Space::new(Length::Fill, 1))
                .width(Length::Fill)
                .height(Length::Fixed(1.0))
                .style(theme::divider_line),
            devices_col,
        ]
        .spacing(10)
        .padding([6, 10]),
    )
    .height(Length::Fill);

    let footer = container(
        column![add_btn, storage_summary_card, driver_card].spacing(8),
    )
    .padding([8, 12]);

    container(
        column![
            brand_header,
            container(Space::new(Length::Fill, 1))
                .width(Length::Fill)
                .height(Length::Fixed(1.0))
                .style(theme::divider_line),
            nav_scroll,
            footer,
        ]
        .height(Length::Fill)
        .width(Length::Fill),
    )
    .width(Length::Fixed(238.0))
    .height(Length::Fill)
    .style(theme::sidebar_surface)
    .into()
}
