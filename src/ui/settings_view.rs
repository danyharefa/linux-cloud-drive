//! Tab `Settings`: Appearance (Dark/Light), Google Cloud OAuth Console, mount driver, VFS timing, and engine path.

use crate::ui::app::{App, Message};
use crate::ui::theme;
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input, toggler, Space};
use iced::{Alignment, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let dark = app.settings.dark_mode;
    let c = theme::palette(dark);

    let driver_badge_color = if app.driver_status.available {
        c.status_success
    } else {
        c.status_danger
    };

    // 1. Appearance (Dark / Light Theme)
    let appearance_card = container(
        row![
            theme::icon_svg(
                if dark { theme::MOON_SVG } else { theme::SUN_SVG },
                18.0,
                c.accent_text
            ),
            column![
                text("Appearance & Theme").size(14).color(c.text_primary),
                text(if dark {
                    "Dark Mode active. Switch anytime to crisp Light Mode."
                } else {
                    "Light Mode active. Switch anytime to obsidian Dark Mode."
                })
                .size(12)
                .color(c.text_muted),
            ]
            .spacing(2)
            .width(Length::Fill),
            text(if dark { "Dark" } else { "Light" })
                .size(12)
                .color(c.text_secondary),
            toggler(dark)
                .on_toggle(|_| Message::ToggleThemeMode)
                .size(20.0),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_white_style);

    // 2. Google Cloud OAuth Console
    let oauth_configured = app.google_oauth.is_configured();
    let oauth_dot_color = if oauth_configured {
        c.status_success
    } else {
        c.status_warning
    };
    let oauth_status_text = if oauth_configured {
        let project_part = app
            .google_oauth
            .project_id
            .as_deref()
            .map(|p| format!(", project: {p}"))
            .unwrap_or_default();
        format!(
            "Custom Google Cloud OAuth active ({}{})",
            app.google_oauth.masked_client_id(),
            project_part
        )
    } else {
        "Default OAuth active. Configure your own Google Cloud OAuth Console app below.".to_string()
    };

    let oauth_actions = row![
        button(text("Open Google Cloud Console").size(12))
            .on_press(Message::OpenGoogleCloudConsole)
            .style(theme::button_secondary)
            .padding([7, 12]),
        button(text("Import client_secret_*.json").size(12))
            .on_press(Message::ImportGoogleOAuthJson)
            .style(theme::button_primary)
            .padding([7, 14]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut oauth_save_row = row![
        button(text("Save OAuth Credentials").size(12))
            .on_press(Message::SaveGoogleOAuthSettings)
            .style(theme::button_primary)
            .padding([8, 16]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if oauth_configured {
        oauth_save_row = oauth_save_row.push(
            button(text("Reset to Default").size(12))
                .on_press(Message::ClearGoogleOAuthSettings)
                .style(theme::button_danger_subtle)
                .padding([8, 14]),
        );
    }

    let mut oauth_col = column![
        row![
            text("Google Cloud OAuth Console")
                .size(15)
                .color(c.text_primary),
            Space::new(Length::Fill, 1),
            theme::status_dot(oauth_dot_color),
        ]
        .align_y(Alignment::Center),
        text(oauth_status_text)
            .size(12)
            .color(if oauth_configured {
                c.status_success
            } else {
                c.status_warning
            }),
        container(
            column![
                text("Setup Steps (4 steps):").size(11).color(c.text_primary),
                text("1. Click Open Google Cloud Console and select or create a project.")
                    .size(11)
                    .color(c.text_muted),
                text("2. Enable Google Drive API, then in Google Auth Platform > Audience add your Google email as a Test user.")
                    .size(11)
                    .color(c.text_muted),
                text("3. In Clients > Create client, choose Desktop app, name it Linux Cloud Drive, then click Download JSON.")
                    .size(11)
                    .color(c.text_muted),
                text("4. Click Import client_secret_*.json above. Credentials are saved locally (0600) outside Git.")
                    .size(11)
                    .color(c.text_muted),
            ]
            .spacing(3),
        )
        .padding([10, 12])
        .width(Length::Fill)
        .style(theme::info_box_style),
        oauth_actions,
        row![
            column![
                text("Google OAuth Client ID").size(12).color(c.text_muted),
                text_input(
                    "1234567890-xxxx.apps.googleusercontent.com",
                    &app.settings_oauth_client_id_draft,
                )
                .on_input(Message::SettingsOAuthClientIdChanged)
                .style(theme::clean_text_input)
                .padding([8, 10])
                .size(12),
            ]
            .spacing(4)
            .width(Length::Fill),
            column![
                text("Google OAuth Client Secret").size(12).color(c.text_muted),
                text_input(
                    "GOCSPX-...",
                    &app.settings_oauth_client_secret_draft,
                )
                .on_input(Message::SettingsOAuthClientSecretChanged)
                .secure(true)
                .style(theme::clean_text_input)
                .padding([8, 10])
                .size(12),
            ]
            .spacing(4)
            .width(Length::Fill),
        ]
        .spacing(12),
        oauth_save_row,
    ]
    .spacing(10);

    if let Some(fb) = &app.settings_oauth_feedback {
        oauth_col = oauth_col.push(
            container(text(fb).size(12).color(c.accent_text))
                .padding([8, 12])
                .width(Length::Fill)
                .style(theme::info_box_style),
        );
    }

    let oauth_card = container(oauth_col)
        .padding(16)
        .width(Length::Fill)
        .style(theme::card_white_style);

    // 3. Mount Engine & Driver
    let engine_card = container(
        column![
            text("Mount Engine & Driver").size(15).color(c.text_primary),
            row![
                theme::status_dot(driver_badge_color),
                text(format!(
                    "{}: {}",
                    app.driver_status.name, app.driver_status.detail
                ))
                .size(13)
                .color(c.text_primary),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(
                app.engine_version
                    .as_deref()
                    .map(|v| format!(
                        "Linux Cloud Drive Sync Engine ({})",
                        v.trim_start_matches(crate::engine::binary::ENGINE_BIN).trim()
                    ))
                    .unwrap_or_else(|| "Linux Cloud Drive sync engine not detected.".to_string())
            )
            .size(12)
            .color(c.text_muted),
            row![
                button(text("Scan Existing Cloud Drives").size(12))
                    .on_press(Message::DiscoverExistingRemotes)
                    .style(theme::button_secondary)
                    .padding([7, 14]),
                button(text("Re-check Engine").size(12))
                    .on_press(Message::RefreshRemotes)
                    .style(theme::button_secondary)
                    .padding([7, 14]),
            ]
            .spacing(10),
        ]
        .spacing(10),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_white_style);

    // 4. Virtual Drive Root & Real-time VFS Tuning
    let mount_card = container(
        column![
            text("Virtual Drive Root & Real-time Sync Tuning")
                .size(15)
                .color(c.text_primary),
            column![
                text("Default Mount Root Directory (grouped by cloud provider)")
                    .size(12)
                    .color(c.text_muted),
                row![
                    text_input("~/CloudDrives", &app.settings_mount_root_draft)
                        .on_input(Message::SettingsMountRootChanged)
                        .style(theme::clean_text_input)
                        .padding([8, 10])
                        .size(12)
                        .width(Length::Fill),
                    button(text("Browse").size(12))
                        .on_press(Message::SettingsPickMountRoot)
                        .style(theme::button_secondary)
                        .padding([8, 12]),
                ]
                .spacing(8),
            ]
            .spacing(4),
            row![
                column![
                    text("Real-time Write-Back Delay (seconds, 1-60)")
                        .size(12)
                        .color(c.text_muted),
                    text_input("5", &app.settings_write_back_draft)
                        .on_input(Message::SettingsWriteBackChanged)
                        .style(theme::clean_text_input)
                        .padding([8, 10])
                        .size(12),
                ]
                .spacing(4)
                .width(Length::Fill),
                column![
                    text("Cloud Change Poll Interval (seconds, 5-300)")
                        .size(12)
                        .color(c.text_muted),
                    text_input("15", &app.settings_poll_interval_draft)
                        .on_input(Message::SettingsPollIntervalChanged)
                        .style(theme::clean_text_input)
                        .padding([8, 10])
                        .size(12),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(12),
            checkbox(
                "Sync mounted cloud folders to File Manager sidebar bookmarks (Thunar / GTK Places)",
                app.settings.sync_file_manager_bookmarks,
            )
            .on_toggle(Message::SettingsToggleBookmarks)
            .size(16)
            .text_size(12),
        ]
        .spacing(12),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_white_style);

    // 5. Advanced: Custom Sync Engine Path
    let custom_engine_card = container(
        column![
            text("Advanced: Custom Sync Engine Path (Optional)")
                .size(15)
                .color(c.text_primary),
            text("Leave empty to use the built-in Linux Cloud Drive sync engine. Only point this to a custom binary if you personally trust it.")
                .size(12)
                .color(c.text_muted),
            row![
                text_input(
                    "Leave empty for default sync engine",
                    &app.settings_custom_engine_draft
                )
                .on_input(Message::SettingsCustomEngineChanged)
                .style(theme::clean_text_input)
                .padding([8, 10])
                .size(12)
                .width(Length::Fill),
                button(text("Save Settings").size(12))
                    .on_press(Message::SaveSettings)
                    .style(theme::button_primary)
                    .padding([8, 16]),
            ]
            .spacing(10),
        ]
        .spacing(10),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_white_style);

    let mut page = column![
        text("Settings").size(17).color(c.text_primary),
        appearance_card,
        oauth_card,
        engine_card,
        mount_card,
        custom_engine_card,
    ]
    .spacing(14)
    .padding([16, 20]);

    if let Some(fb) = &app.settings_feedback {
        page = page.push(
            container(text(fb).size(12).color(c.accent_text))
                .padding([8, 12])
                .width(Length::Fill)
                .style(theme::info_box_style),
        );
    }

    container(scrollable(page).height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::canvas_surface)
        .into()
}
