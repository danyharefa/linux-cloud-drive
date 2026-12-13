//! Home dashboard (`Devices and Connected Drives`, `Real-time Sync & Storage Monitor`, `Recent Cloud Activity & Logs`) and inside-drive Explorer.

use crate::ui::app::{
    format_bytes, format_bytes_explorer, App, BrowserLoadState, Message, QuotaState, Tab,
};
use crate::ui::browser_view::format_mod_time;
use crate::ui::{sync_chart, theme};
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_input, toggler, Space};
use iced::{Alignment, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let dark = app.settings.dark_mode;
    let c = theme::palette(dark);

    let notice_banner: Option<Element<'_, Message>> = app.status_notice.as_ref().map(|n| {
        container(
            row![
                text(&n.text).size(12).width(Length::Fill),
                button(text("x").size(11))
                    .padding([2, 8])
                    .style(theme::icon_button)
                    .on_press(Message::DismissNotice),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .style(if n.is_error {
            theme::error_box_style
        } else {
            theme::info_box_style
        })
        .into()
    });

    let body: Element<'_, Message> = if app.dash_inside_drive {
        drive_files_view(app)
    } else {
        home_dashboard_view(app, c)
    };

    let mut content = column![].spacing(12).padding([16, 20]).width(Length::Fill);
    if let Some(banner) = notice_banner {
        content = content.push(banner);
    }
    content = content.push(body);

    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::canvas_surface)
        .into()
}

fn home_dashboard_view(app: &App, c: theme::Colors) -> Element<'_, Message> {
    let dark = app.settings.dark_mode;
    let query = app.search_query.trim().to_lowercase();
    let total_drives = 1 + app.accounts.len();

    // 1. Header Row: Devices and Connected Drives (N) + Compact View toggle
    let header_row = row![
        text(format!("Devices and Connected Drives ({total_drives})"))
            .size(16)
            .color(c.text_primary),
        Space::new(Length::Fill, 1),
        row![
            text("Compact View").size(12).color(c.text_muted),
            toggler(app.compact_drive_cards)
                .on_toggle(|_| Message::ToggleCompactView)
                .size(18.0),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    // 2. Real-time status banner
    let mounted_count = app.active_mounts.len();
    let pending_total: u64 = app
        .active_mounts
        .values()
        .map(|h| h.telemetry.uploads_in_progress)
        .sum();
    let banner_text = if !app.driver_status.available {
        format!(
            "{} driver is missing: {}",
            app.driver_status.name, app.driver_status.detail
        )
    } else if app.accounts.is_empty() {
        "No cloud drives connected yet. Click + Add Account to connect Google Drive, TeraBox, OneDrive, or Server NAS.".to_string()
    } else if pending_total > 0 {
        format!(
            "Real-time backup active: syncing {pending_total} file(s) to cloud. {} filesystem active.",
            app.driver_status.name
        )
    } else if mounted_count == app.accounts.len() {
        format!(
            "All drives connected and synchronized in real-time. {} filesystem active.",
            app.driver_status.name
        )
    } else {
        format!(
            "{mounted_count} of {} cloud drive(s) mounted. Click Mount or Mount All for real-time sync.",
            app.accounts.len()
        )
    };

    let status_banner = container(
        row![
            theme::icon_svg(
                theme::CHECK_SVG,
                15.0,
                if app.driver_status.available {
                    c.accent_text
                } else {
                    c.status_danger
                }
            ),
            text(banner_text).size(12).color(c.text_secondary),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(if app.driver_status.available {
        theme::info_box_style
    } else {
        theme::error_box_style
    });

    // 3. Drive Cards (2-column grid)
    let mut cards: Vec<Element<'_, Message>> = Vec::new();

    // Card 1: Local Disk (System)
    if query.is_empty() || "local disk (system)".contains(&query) {
        let (ratio, usage_line) = match app.local_disk_space {
            Some(sp) if sp.total_bytes > 0 => {
                let used = sp.total_bytes.saturating_sub(sp.free_bytes);
                let r = (used as f64 / sp.total_bytes as f64) as f32;
                (
                    r,
                    format!(
                        "{} used of {} ({} free)",
                        format_bytes_explorer(used),
                        format_bytes_explorer(sp.total_bytes),
                        format_bytes_explorer(sp.free_bytes)
                    ),
                )
            }
            _ => (0.0, "Local filesystem".to_string()),
        };

        let mut card_col = column![
            row![
                theme::brand_svg(theme::DRIVE_LOCAL_SVG, 30.0),
                column![
                    text("Local Disk (System)").size(14).color(c.text_primary),
                    text("Linux Local Storage (VM)").size(11).color(c.text_muted),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            theme::capacity_bar_widget(ratio, 8.0, dark),
            text(usage_line).size(12).color(c.text_secondary),
        ]
        .spacing(10);

        if !app.compact_drive_cards {
            card_col = card_col.push(
                container(Space::new(Length::Fill, 1))
                    .width(Length::Fill)
                    .height(Length::Fixed(1.0))
                    .style(theme::divider_line),
            );
            card_col = card_col.push(
                row![
                    button(
                        row![
                            theme::icon_svg(theme::FOLDER_SVG, 13.0, c.text_secondary),
                            text("Open Folder").size(12),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([7, 12])
                    .style(theme::button_secondary)
                    .on_press(Message::OpenQuickAccessPath("/".to_string())),
                    button(
                        row![
                            theme::icon_svg(theme::REFRESH_SVG, 13.0, c.text_secondary),
                            text("Scan Drive").size(12),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([7, 12])
                    .style(theme::button_secondary)
                    .on_press(Message::RefreshDashFiles),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }

        cards.push(
            container(card_col)
                .padding(16)
                .width(Length::FillPortion(1))
                .style(theme::drive_card_style(false))
                .into(),
        );
    }

    // Cloud Drive Cards (<Nama Akun> <Jenis Cloud> (<Urutan>))
    for (idx, acc) in app.accounts.iter().enumerate() {
        let title = acc.explorer_title(idx);
        if !query.is_empty()
            && !title.to_lowercase().contains(&query)
            && !acc.display_name.to_lowercase().contains(&query)
            && !acc.provider.explorer_label().to_lowercase().contains(&query)
        {
            continue;
        }

        let is_selected = app.selected_account_id == Some(acc.id);
        let mount_handle = app.active_mounts.get(&acc.id);
        let is_mounted = mount_handle.is_some();

        let (ratio, total_sub, usage_line, needs_auth) = match app.quotas.get(&acc.remote_name) {
            Some(QuotaState::Loaded(q)) => match (q.total_bytes, q.free_bytes) {
                (Some(total), Some(free)) if total > 0 => {
                    let used = total.saturating_sub(free);
                    let r = (used as f64 / total as f64) as f32;
                    (
                        r,
                        format!("{} total", format_bytes_explorer(total)),
                        format!(
                            "{} used of {} ({} free)",
                            format_bytes_explorer(used),
                            format_bytes_explorer(total),
                            format_bytes_explorer(free)
                        ),
                        false,
                    )
                }
                (Some(total), None) if total > 0 => {
                    let used = q.used_bytes.unwrap_or(0);
                    let free = total.saturating_sub(used);
                    let r = (used as f64 / total as f64) as f32;
                    (
                        r,
                        format!("{} total", format_bytes_explorer(total)),
                        format!(
                            "{} used of {} ({} free)",
                            format_bytes_explorer(used),
                            format_bytes_explorer(total),
                            format_bytes_explorer(free)
                        ),
                        false,
                    )
                }
                _ => (
                    0.0,
                    acc.provider.explorer_label().to_string(),
                    q.used_bytes
                        .map(|u| format!("{} used", format_bytes_explorer(u)))
                        .unwrap_or_else(|| "Quota reported by cloud".to_string()),
                    false,
                ),
            },
            Some(QuotaState::AuthRequired) => (
                0.0,
                "Sign-in required".to_string(),
                "Authentication expired. Click Reconnect.".to_string(),
                true,
            ),
            Some(QuotaState::Loading) | None => (
                0.0,
                "Checking quota...".to_string(),
                "Checking cloud storage capacity...".to_string(),
                false,
            ),
            Some(QuotaState::Unavailable) => (
                0.0,
                acc.provider.explorer_label().to_string(),
                "Quota unavailable".to_string(),
                false,
            ),
        };

        let reconnecting_attempt = app
            .reconnect_due
            .contains_key(&acc.id)
            .then(|| app.reconnect_attempts.get(&acc.id).copied().unwrap_or(1));
        let (pill_label, pill_bg, pill_border, pill_fg, pill_dot) = if needs_auth {
            (
                "Sign-in Required".to_string(),
                c.status_warning_bg,
                c.status_warning,
                c.status_warning,
                c.status_warning,
            )
        } else if let Some(h) = mount_handle {
            if !h.ready {
                (
                    "Mounting...".to_string(),
                    c.status_warning_bg,
                    c.status_warning,
                    c.status_warning,
                    c.status_warning,
                )
            } else if h.telemetry.uploads_in_progress > 0 {
                (
                    "Syncing Now".to_string(),
                    c.status_warning_bg,
                    c.status_warning,
                    c.status_warning,
                    c.status_warning,
                )
            } else {
                (
                    "Mounted & Connected".to_string(),
                    c.accent_soft,
                    c.accent_soft_border,
                    c.accent_text,
                    c.accent_primary,
                )
            }
        } else if let Some(attempt) = reconnecting_attempt {
            (
                format!(
                    "Reconnecting ({attempt}/{})...",
                    crate::engine::mount_manager::MAX_AUTO_RECONNECT_ATTEMPTS
                ),
                c.status_warning_bg,
                c.status_warning,
                c.status_warning,
                c.status_warning,
            )
        } else {
            (
                "Disconnected".to_string(),
                c.bg_subtle,
                c.border_card,
                c.text_muted,
                c.border_ui,
            )
        };

        let status_pill = container(
            row![
                theme::status_dot(pill_dot),
                text(pill_label).size(11).color(pill_fg),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([4, 10])
        .style(theme::colored_badge_style(pill_bg, pill_border, pill_fg));

        let mut card_col = column![
            row![
                theme::brand_svg(theme::provider_svg_bytes(&acc.provider), 32.0),
                column![
                    text(title).size(14).color(c.text_primary),
                    text(total_sub).size(11).color(c.text_muted),
                ]
                .spacing(2)
                .width(Length::Fill),
                status_pill,
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            theme::capacity_bar_widget(ratio, 8.0, dark),
            text(usage_line).size(12).color(c.text_secondary),
        ]
        .spacing(10);

        if !app.compact_drive_cards {
            card_col = card_col.push(
                container(Space::new(Length::Fill, 1))
                    .width(Length::Fill)
                    .height(Length::Fixed(1.0))
                    .style(theme::divider_line),
            );

            let mut actions = row![
                button(text("Open Drive").size(11))
                    .padding([6, 11])
                    .style(theme::button_primary)
                    .on_press(Message::DashOpenDrive(acc.id)),
                button(text(if is_mounted { "Unmount" } else { "Mount" }).size(11))
                    .padding([6, 10])
                    .style(theme::button_secondary)
                    .on_press(if is_mounted {
                        Message::UnmountAccount(acc.id)
                    } else {
                        Message::MountAccount(acc.id)
                    }),
                button(text("Rename").size(11))
                    .padding([6, 10])
                    .style(theme::button_secondary)
                    .on_press(Message::StartRenameAccount(acc.id)),
                button(text("File Manager").size(11))
                    .padding([6, 10])
                    .style(theme::button_secondary)
                    .on_press(Message::OpenAccountFolder(acc.id)),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            if needs_auth {
                actions = actions.push(
                    button(text("Reconnect").size(11))
                        .padding([6, 10])
                        .style(theme::button_danger)
                        .on_press(Message::ReconnectAccount(acc.id)),
                );
            }

            actions = actions.push(Space::new(Length::Fill, 1));
            actions = actions.push(
                button(text("Remove").size(11))
                    .padding([6, 10])
                    .style(theme::button_danger_subtle)
                    .on_press(Message::RequestDeleteAccount(acc.id)),
            );

            card_col = card_col.push(actions);
        } else {
            card_col = card_col.push(
                row![
                    button(text("Open Drive").size(11))
                        .padding([5, 10])
                        .style(theme::button_primary)
                        .on_press(Message::DashOpenDrive(acc.id)),
                    button(text(if is_mounted { "Unmount" } else { "Mount" }).size(11))
                        .padding([5, 10])
                        .style(theme::button_secondary)
                        .on_press(if is_mounted {
                            Message::UnmountAccount(acc.id)
                        } else {
                            Message::MountAccount(acc.id)
                        }),
                ]
                .spacing(6),
            );
        }

        cards.push(
            container(card_col)
                .padding(16)
                .width(Length::FillPortion(1))
                .style(theme::drive_card_style(is_selected))
                .into(),
        );
    }

    let mut cards_grid = column![].spacing(12).width(Length::Fill);
    let mut pair: Vec<Element<'_, Message>> = Vec::with_capacity(2);
    for card in cards {
        pair.push(card);
        if pair.len() == 2 {
            let mut r = row![].spacing(14).width(Length::Fill);
            for item in pair.drain(..) {
                r = r.push(item);
            }
            cards_grid = cards_grid.push(r);
        }
    }
    if !pair.is_empty() {
        let mut r = row![].spacing(14).width(Length::Fill);
        for item in pair {
            r = r.push(item);
        }
        r = r.push(Space::new(Length::FillPortion(1), 1));
        cards_grid = cards_grid.push(r);
    }

    // Inline Rename Bar (when active)
    let rename_bar_opt: Option<Element<'_, Message>> =
        app.rename_account_draft.as_ref().and_then(|(rename_id, draft)| {
            app.accounts
                .iter()
                .enumerate()
                .find(|(_, a)| a.id == *rename_id)
                .map(|(idx, acc)| {
                    let preview_name = if draft.trim().is_empty() {
                        acc.drive_letter(idx).to_string()
                    } else {
                        draft.trim().to_string()
                    };
                    let preview = format!(
                        "{} {} ({})",
                        preview_name,
                        acc.provider.explorer_label(),
                        acc.drive_letter(idx)
                    );
                    container(
                        row![
                            theme::brand_svg(theme::provider_svg_bytes(&acc.provider), 22.0),
                            text("Account Name:").size(12).color(c.text_primary),
                            text_input("Account name", draft)
                                .on_input(Message::RenameAccountChanged)
                                .on_submit(Message::SubmitRenameAccount)
                                .padding([6, 10])
                                .size(12)
                                .width(Length::Fixed(210.0))
                                .style(theme::clean_text_input),
                            text(format!("-> {preview}")).size(12).color(c.accent_text),
                            Space::new(Length::Fill, 1),
                            button(text("Save Name").size(12))
                                .padding([6, 14])
                                .style(theme::button_primary)
                                .on_press(Message::SubmitRenameAccount),
                            button(text("Cancel").size(12))
                                .padding([6, 12])
                                .style(theme::button_secondary)
                                .on_press(Message::CancelRenameAccount),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .padding([10, 14])
                    .width(Length::Fill)
                    .style(theme::card_white_style)
                    .into()
                })
        });

    // 4. Bottom 2-Column Section: Real-time Sync & Storage Monitor | Recent Cloud Activity & Logs
    let total_speed: u64 = app
        .active_mounts
        .values()
        .map(|h| h.telemetry.speed_bytes_per_sec.max(0.0) as u64)
        .sum();
    let total_cache: u64 = app
        .active_mounts
        .values()
        .map(|h| h.telemetry.bytes_in_cache)
        .sum();
    let last_sync_label = app
        .last_backup_at
        .values()
        .max()
        .cloned()
        .unwrap_or_else(|| {
            if mounted_count > 0 {
                "Up to date".to_string()
            } else {
                "Not mounted".to_string()
            }
        });
    let sync_status_label = if pending_total > 0 {
        format!("Syncing {pending_total} file(s)...")
    } else if mounted_count > 0 {
        "Syncing: Up to date".to_string()
    } else {
        "Idle (No drive mounted)".to_string()
    };

    let samples: Vec<u64> = app.sync_speed_history.iter().copied().collect();
    let monitor_card = container(
        column![
            text("Cloud <-> Local Real-time Sync")
                .size(13)
                .color(c.text_primary),
            row![
                theme::status_dot(if pending_total > 0 {
                    c.status_warning
                } else if mounted_count > 0 {
                    c.accent_primary
                } else {
                    c.border_ui
                }),
                text(sync_status_label).size(11).color(c.text_muted),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            sync_chart::sparkline_widget(&samples, dark),
            row![
                column![
                    text(format!("Last synced: {last_sync_label}"))
                        .size(11)
                        .color(c.text_muted),
                    text(format!("Transfer rate: {}/s", format_bytes(total_speed)))
                        .size(11)
                        .color(c.text_secondary),
                ]
                .spacing(3)
                .width(Length::Fill),
                column![
                    text(format!("VFS Cache: {}", format_bytes(total_cache)))
                        .size(11)
                        .color(c.text_muted),
                    text(format!("Active mounts: {mounted_count}"))
                        .size(11)
                        .color(c.text_secondary),
                ]
                .spacing(3),
            ]
            .align_y(Alignment::End),
        ]
        .spacing(8),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_white_style);

    let monitor_col = column![
        text("Real-time Sync & Storage Monitor")
            .size(15)
            .color(c.text_primary),
        monitor_card,
    ]
    .spacing(10)
    .width(Length::FillPortion(5));

    // Recent Cloud Activity & Logs table (real entries from app.logs)
    let table_hdr = container(
        row![
            text("Activity").size(11).color(c.text_muted).width(Length::FillPortion(6)),
            text("Time").size(11).color(c.text_muted).width(Length::FillPortion(2)),
            text("Status").size(11).color(c.text_muted).width(Length::FillPortion(2)),
        ]
        .spacing(8)
        .padding([8, 12]),
    )
    .width(Length::Fill)
    .style(theme::subtle_box_style);

    let recent_entries: Vec<_> = app.logs.iter().rev().take(5).collect();
    let mut activity_rows = column![table_hdr].spacing(4).width(Length::Fill);
    if recent_entries.is_empty() {
        activity_rows = activity_rows.push(
            container(
                text("No cloud activity recorded yet.")
                    .size(12)
                    .color(c.text_muted),
            )
            .padding(16),
        );
    } else {
        for entry in recent_entries {
            let (st_label, st_bg, st_border, st_fg) = match entry.level.as_str() {
                "error" => ("Error", c.status_danger_bg, c.status_danger, c.status_danger),
                "warn" => ("Notice", c.status_warning_bg, c.status_warning, c.status_warning),
                _ => (
                    "Synced",
                    c.status_success_bg,
                    c.status_success,
                    c.status_success,
                ),
            };
            let short_msg: String = if entry.message.chars().count() > 54 {
                format!("{}...", entry.message.chars().take(51).collect::<String>())
            } else {
                entry.message.clone()
            };
            activity_rows = activity_rows.push(
                container(
                    row![
                        row![
                            theme::icon_svg(theme::FILE_SVG, 13.0, c.text_muted),
                            text(short_msg).size(12).color(c.text_primary),
                        ]
                        .spacing(7)
                        .align_y(Alignment::Center)
                        .width(Length::FillPortion(6)),
                        text(&entry.timestamp)
                            .size(11)
                            .color(c.text_muted)
                            .width(Length::FillPortion(2)),
                        container(
                            container(text(st_label).size(10).color(st_fg))
                                .padding([2, 10])
                                .style(theme::colored_badge_style(st_bg, st_border, st_fg)),
                        )
                        .width(Length::FillPortion(2)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center)
                    .padding([7, 12]),
                )
                .width(Length::Fill),
            );
        }
    }

    let activity_card = container(activity_rows)
        .padding(8)
        .width(Length::Fill)
        .style(theme::card_white_style);

    let activity_col = column![
        row![
            text("Recent Cloud Activity & Logs")
                .size(15)
                .color(c.text_primary),
            Space::new(Length::Fill, 1),
            button(text("View All").size(11))
                .padding([4, 10])
                .style(theme::button_secondary)
                .on_press(Message::SelectTab(Tab::Monitor)),
        ]
        .align_y(Alignment::Center),
        activity_card,
    ]
    .spacing(10)
    .width(Length::FillPortion(7));

    let bottom_row = row![monitor_col, activity_col]
        .spacing(16)
        .width(Length::Fill);

    let mut page = column![header_row, status_banner, cards_grid]
        .spacing(14)
        .width(Length::Fill);

    if let Some(rb) = rename_bar_opt {
        page = page.push(rb);
    }
    page = page.push(bottom_row);

    scrollable(page).height(Length::Fill).into()
}

fn drive_files_view(app: &App) -> Element<'_, Message> {
    let c = theme::palette(app.settings.dark_mode);
    let can_back = app.dash_history_pos > 0;
    let can_fwd = app.dash_history_pos + 1 < app.dash_history.len();

    let mut nav_row = row![
        button(theme::icon_svg(
            theme::ARROW_LEFT_SVG,
            14.0,
            if can_back { c.text_primary } else { c.text_muted }
        ))
        .padding([6, 8])
        .style(theme::button_secondary)
        .on_press_maybe(can_back.then_some(Message::DashHistoryBack)),
        button(theme::icon_svg(
            theme::ARROW_RIGHT_SVG,
            14.0,
            if can_fwd { c.text_primary } else { c.text_muted }
        ))
        .padding([6, 8])
        .style(theme::button_secondary)
        .on_press_maybe(can_fwd.then_some(Message::DashHistoryForward)),
        button(theme::icon_svg(theme::ARROW_UP_SVG, 14.0, c.text_primary))
            .padding([6, 8])
            .style(theme::button_secondary)
            .on_press(Message::DashNavigateUp),
        button(theme::icon_svg(theme::REFRESH_SVG, 14.0, c.text_primary))
            .padding([6, 8])
            .style(theme::button_secondary)
            .on_press(Message::RefreshDashFiles),
        button(text("Home").size(12))
            .padding([6, 10])
            .style(theme::button_secondary)
            .on_press(Message::DashGoThisPc),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if let Some((idx, acc)) = app
        .selected_account_id
        .and_then(|id| app.accounts.iter().enumerate().find(|(_, a)| a.id == id))
    {
        nav_row = nav_row
            .push(text(">").size(12).color(c.text_muted))
            .push(text(acc.explorer_title(idx)).size(13).color(c.text_primary))
            .push(Space::new(Length::Fill, 1))
            .push(
                button(
                    row![
                        theme::icon_svg(theme::FOLDER_SVG, 13.0, c.status_warning),
                        text("New Folder").size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([6, 12])
                .style(theme::button_secondary)
                .on_press(Message::StartNewFolder),
            )
            .push(
                button(
                    row![
                        theme::icon_svg(theme::UPLOAD_SVG, 13.0, c.text_on_accent),
                        text("Upload").size(12).color(c.text_on_accent),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([6, 12])
                .style(theme::button_primary)
                .on_press(Message::DashUploadFile(acc.id)),
            );

        if let Some(clip) = &app.file_clipboard {
            let verb = if clip.op == crate::ui::app::FileClipboardOp::Cut {
                "Move"
            } else {
                "Paste"
            };
            nav_row = nav_row.push(
                button(text(format!("{verb} '{}'", clip.name)).size(12))
                    .padding([6, 10])
                    .style(theme::button_secondary)
                    .on_press(Message::FilePaste {
                        dest_dir: app.dash_current_path.clone(),
                        in_browser: false,
                    }),
            );
        }

        if let Some(sel) = &app.dash_selected_file {
            nav_row = nav_row.push(
                button(
                    row![
                        theme::icon_svg(theme::DOWNLOAD_SVG, 13.0, c.status_success),
                        text("Download").size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([6, 12])
                .style(theme::button_secondary)
                .on_press(Message::DashDownloadFile {
                    entry_path: sel.clone(),
                }),
            );
        }
    }

    let mut col = column![
        container(nav_row)
            .padding([10, 12])
            .width(Length::Fill)
            .style(theme::card_white_style),
    ]
    .spacing(10)
    .width(Length::Fill);

    if let Some(draft) = &app.new_folder_draft {
        col = col.push(
            container(
                row![
                    theme::icon_svg(theme::FOLDER_SVG, 16.0, c.status_warning),
                    text("New folder name:").size(12).color(c.text_primary),
                    text_input("e.g. Project Docs", draft)
                        .on_input(Message::NewFolderNameChanged)
                        .on_submit(Message::SubmitNewFolder)
                        .padding([6, 10])
                        .size(12)
                        .width(Length::Fixed(240.0))
                        .style(theme::clean_text_input),
                    button(text("Create").size(12))
                        .padding([6, 12])
                        .style(theme::button_primary)
                        .on_press(Message::SubmitNewFolder),
                    button(text("Cancel").size(12))
                        .padding([6, 10])
                        .style(theme::button_secondary)
                        .on_press(Message::CancelNewFolder),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 12])
            .width(Length::Fill)
            .style(theme::card_white_style),
        );
    }

    if let Some(ren) = app.rename_item_draft.as_ref().filter(|r| !r.in_browser) {
        col = col.push(
            container(
                row![
                    text(format!("Rename '{}':", ren.original_name))
                        .size(12)
                        .color(c.text_primary),
                    text_input("New name", &ren.draft)
                        .on_input(Message::RenameItemDraftChanged)
                        .on_submit(Message::SubmitRenameItem)
                        .padding([6, 10])
                        .size(12)
                        .width(Length::Fixed(240.0))
                        .style(theme::clean_text_input),
                    button(text("Save").size(12))
                        .padding([6, 12])
                        .style(theme::button_primary)
                        .on_press(Message::SubmitRenameItem),
                    button(text("Cancel").size(12))
                        .padding([6, 10])
                        .style(theme::button_secondary)
                        .on_press(Message::CancelRenameItem),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 12])
            .width(Length::Fill)
            .style(theme::card_white_style),
        );
    }

    let table_header = container(
        row![
            text("Name").size(11).color(c.text_muted).width(Length::FillPortion(5)),
            text("Date modified")
                .size(11)
                .color(c.text_muted)
                .width(Length::FillPortion(3)),
            text("Type").size(11).color(c.text_muted).width(Length::FillPortion(2)),
            text("Size").size(11).color(c.text_muted).width(Length::FillPortion(2)),
        ]
        .spacing(8)
        .padding([8, 12]),
    )
    .width(Length::Fill)
    .style(theme::subtle_box_style);

    let query = app.search_query.trim().to_lowercase();
    let files_body: Element<'_, Message> = match &app.dash_files_state {
        BrowserLoadState::Idle => container(
            text("Select a cloud drive from Home to browse its files.")
                .size(12)
                .color(c.text_muted),
        )
        .padding(20)
        .into(),
        BrowserLoadState::Loading => container(
            text("Loading files from cloud drive...")
                .size(12)
                .color(c.text_muted),
        )
        .padding(20)
        .into(),
        BrowserLoadState::Error(err) => {
            let mut err_col = column![
                text("Could not load folder contents")
                    .size(13)
                    .color(c.status_danger),
                text(err).size(12).color(c.text_primary),
            ]
            .spacing(6);
            if let Some(acc) = app.selected_account() {
                err_col = err_col.push(
                    row![
                        button(text("Retry").size(12))
                            .padding([6, 12])
                            .style(theme::button_secondary)
                            .on_press(Message::RefreshDashFiles),
                        button(text("Reconnect").size(12))
                            .padding([6, 12])
                            .style(theme::button_primary)
                            .on_press(Message::ReconnectAccount(acc.id)),
                    ]
                    .spacing(8),
                );
            }
            container(err_col)
                .padding(16)
                .width(Length::Fill)
                .style(theme::error_box_style)
                .into()
        }
        BrowserLoadState::Loaded(entries) => {
            let visible: Vec<_> = entries
                .iter()
                .filter(|e| query.is_empty() || e.name.to_lowercase().contains(&query))
                .collect();
            if visible.is_empty() {
                container(
                    column![
                        text(if query.is_empty() {
                            "This folder is empty."
                        } else {
                            "No items match your search."
                        })
                        .size(13)
                        .color(c.text_secondary),
                        text("Drag and drop files or folders into this window, or use Upload / New Folder above for real-time cloud sync.")
                            .size(11)
                            .color(c.text_muted),
                    ]
                    .spacing(6),
                )
                .padding(24)
                .into()
            } else {
                let mut rows_col = column![].spacing(2).width(Length::Fill);
                for entry in visible {
                    let is_sel = app.dash_selected_file.as_deref() == Some(entry.path.as_str());
                    let icon = if entry.is_dir {
                        theme::icon_svg(theme::FOLDER_SVG, 16.0, c.status_warning)
                    } else {
                        theme::icon_svg(theme::FILE_SVG, 15.0, c.accent_text)
                    };
                    let type_label = if entry.is_dir {
                        "File folder".to_string()
                    } else {
                        entry
                            .name
                            .rsplit('.')
                            .next()
                            .filter(|ext| *ext != entry.name && ext.len() <= 8)
                            .map(|ext| format!("{} File", ext.to_uppercase()))
                            .unwrap_or_else(|| "File".to_string())
                    };
                    let size_label = if entry.is_dir {
                        String::new()
                    } else {
                        format_bytes(entry.size.max(0) as u64)
                    };
                    let mod_label = format_mod_time(&entry.mod_time);
                    let msg = if entry.is_dir {
                        Message::DashNavigateTo(entry.path.clone())
                    } else {
                        Message::DashSelectFile(entry.path.clone())
                    };

                    let row_btn = button(
                        row![
                            row![icon, text(&entry.name).size(12).color(c.text_primary)]
                                .spacing(8)
                                .align_y(Alignment::Center)
                                .width(Length::FillPortion(5)),
                            text(mod_label)
                                .size(11)
                                .color(c.text_muted)
                                .width(Length::FillPortion(3)),
                            text(type_label)
                                .size(11)
                                .color(c.text_muted)
                                .width(Length::FillPortion(2)),
                            text(size_label)
                                .size(11)
                                .color(c.text_muted)
                                .width(Length::FillPortion(2)),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([8, 12])
                    .style(theme::file_row_button(is_sel))
                    .on_press(msg);

                    rows_col = rows_col.push(
                        mouse_area(row_btn).on_right_press(Message::OpenFileContextMenu {
                            path: entry.path.clone(),
                            name: entry.name.clone(),
                            is_dir: entry.is_dir,
                            dest_dir: app.dash_current_path.clone(),
                            in_browser: false,
                        }),
                    );
                }
                scrollable(rows_col).height(Length::Fill).into()
            }
        }
    };

    col = col.push(
        mouse_area(
            container(column![table_header, files_body].spacing(6).height(Length::Fill))
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::card_white_style),
        )
        .on_right_press(Message::OpenFolderContextMenu {
            dest_dir: app.dash_current_path.clone(),
            in_browser: false,
        }),
    );
    col.height(Length::Fill).into()
}
