//! Modal wizard for adding a cloud account (Google Drive, OneDrive, Dropbox, TeraBox WebDAV, S3, WebDAV).

use crate::accounts::{CloudProvider, GoogleOAuthConfig};
use crate::platform;
use crate::ui::app::{AddAccountModal, AddAccountStage, Message, OAuthAuthMode};
use crate::ui::theme;
use iced::widget::{button, checkbox, column, container, horizontal_space, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};

pub fn view<'a>(modal: &'a AddAccountModal, mount_root: &'a str, google_oauth: &'a GoogleOAuthConfig, next_slot: char, dark_mode: bool) -> Element<'a, Message> {
    let c = theme::palette(dark_mode);
    let mut provider_buttons: Vec<Element<'a, Message>> = Vec::new();
    for prov in CloudProvider::catalog() {
        let selected = &modal.provider == prov;
        provider_buttons.push(
            button(
                column![
                    text(prov.short_code()).size(10),
                    text(prov.display_label()).size(12),
                ]
                .spacing(2),
            )
            .on_press_maybe(
                (!matches!(modal.stage, AddAccountStage::Working { .. }))
                    .then(|| Message::AddModalSelectProvider(prov.clone())),
            )
            .style(move |t, s| {
                if selected {
                    theme::button_primary(t, s)
                } else {
                    theme::button_secondary(t, s)
                }
            })
            .padding([8, 12])
            .into(),
        );
    }
    let provider_row = iced::widget::Row::with_children(provider_buttons)
        .spacing(8)
        .wrap();

    let name_field = column![
        text(format!("Account Name  (Explorer label: {} {} ({}))", if modal.display_name.trim().is_empty() { next_slot.to_string() } else { modal.display_name.trim().to_string() }, modal.provider.explorer_label(), next_slot)).size(12).color(c.text_muted),
        text_input("e.g. Personal, Work, or Account B", &modal.display_name)
            .on_input(Message::AddModalDisplayNameChanged)
            .style(theme::clean_text_input)
            .padding([8, 10])
            .size(13),
    ]
    .spacing(4);

    let remote_field = column![
        text("Account ID (letters, digits, _, -)").size(12).color(c.text_muted),
        text_input("e.g. gdrive_kerja", &modal.remote_name)
            .on_input(Message::AddModalRemoteNameChanged)
            .style(theme::clean_text_input)
            .padding([8, 10])
            .size(13),
    ]
    .spacing(4);

    let free_letters = platform::available_drive_letters();
    let mut mount_picker_row = row![
        text_input(
            &format!("{mount_root}/..."),
            &modal.mount_target,
        )
        .on_input(Message::AddModalMountTargetChanged)
        .style(theme::clean_text_input)
        .padding([8, 10])
        .size(13)
        .width(Length::Fill),
        button(text("Browse").size(12))
            .on_press(Message::AddModalPickMountFolder)
            .style(theme::button_secondary)
            .padding([8, 12]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if !free_letters.is_empty() {
        if let Some(first_free) = free_letters.first() {
            mount_picker_row = mount_picker_row.push(
                button(text(format!("Use {first_free}")).size(12))
                    .on_press(Message::AddModalMountTargetChanged(first_free.clone()))
                    .style(theme::button_secondary)
                    .padding([8, 10]),
            );
        }
    }

    let mount_field = column![
        text("Local Mount Folder (or Drive Letter on Windows)")
            .size(12)
            .color(c.text_muted),
        mount_picker_row,
    ]
    .spacing(4);

    let provider_section: Element<'a, Message> = match &modal.provider {
        CloudProvider::TeraBoxWebDav => {
            let notice = container(
                column![
                    text("TeraBox Cloud Connection").size(13).color(c.text_primary),
                    text("Connect TeraBox via your local bridge endpoint (default http://127.0.0.1:5244/dav/terabox) with username and password.")
                        .size(11)
                        .color(c.text_muted),
                ]
                .spacing(4),
            )
            .padding(10)
            .width(Length::Fill)
            .style(theme::info_box_style);

            column![
                notice,
                webdav_fields(modal, "http://127.0.0.1:5244/dav/terabox", c),
            ]
            .spacing(10)
            .into()
        }
        CloudProvider::WebDav => webdav_fields(modal, "https://nas.local:5006 or https://your-nas/dav", c),
        CloudProvider::S3 => column![
            row![
                column![
                    text("S3 Provider").size(12).color(c.text_muted),
                    text_input("Other, AWS, Cloudflare", &modal.s3_provider)
                        .on_input(Message::AddModalS3ProviderChanged)
                        .style(theme::clean_text_input)
                        .padding([8, 10])
                        .size(13),
                ]
                .spacing(4)
                .width(Length::Fill),
                column![
                    text("Region (optional)").size(12).color(c.text_muted),
                    text_input("auto or us-east-1", &modal.s3_region)
                        .on_input(Message::AddModalS3RegionChanged)
                        .style(theme::clean_text_input)
                        .padding([8, 10])
                        .size(13),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(10),
            column![
                text("Endpoint URL").size(12).color(c.text_muted),
                text_input("https://<account>.r2.cloudflarestorage.com", &modal.endpoint_url)
                    .on_input(Message::AddModalEndpointChanged)
                    .style(theme::clean_text_input)
                    .padding([8, 10])
                    .size(13),
            ]
            .spacing(4),
            row![
                column![
                    text("Access Key ID").size(12).color(c.text_muted),
                    text_input("Access Key ID", &modal.username)
                        .on_input(Message::AddModalUsernameChanged)
                        .style(theme::clean_text_input)
                        .padding([8, 10])
                        .size(13),
                ]
                .spacing(4)
                .width(Length::Fill),
                column![
                    text("Secret Access Key").size(12).color(c.text_muted),
                    text_input("Secret Key", &modal.secret)
                        .secure(true)
                        .on_input(Message::AddModalSecretChanged)
                        .style(theme::clean_text_input)
                        .padding([8, 10])
                        .size(13),
                ]
                .spacing(4)
                .width(Length::Fill),
            ]
            .spacing(10),
        ]
        .spacing(10)
        .into(),
        _ => oauth_section(modal, google_oauth, c),
    };

    let auto_mount_check = checkbox("Auto-mount this drive when Linux Cloud Drive opens", modal.auto_mount)
        .on_toggle(Message::AddModalToggleAutoMount)
        .size(16)
        .text_size(12);

    let stage_box: Option<Element<'a, Message>> = match &modal.stage {
        AddAccountStage::Editing => None,
        AddAccountStage::Working { status, auth_url } => {
            let mut col = column![text(status).size(12).color(c.accent_text)].spacing(8);
            if let Some(url) = auth_url {
                col = col.push(
                    row![
                        text(url).size(11).color(c.text_primary).width(Length::Fill),
                        button(text("Open Browser").size(11))
                            .on_press(Message::OpenExternalUrl(url.clone()))
                            .style(theme::button_primary)
                            .padding([5, 12]),
                        button(text("Copy URL").size(11))
                            .on_press(Message::CopyTextToClipboard(url.clone()))
                            .style(theme::button_secondary)
                            .padding([5, 10]),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }
            if !modal.recent_oauth_logs.is_empty() {
                let mut logs_col = column![].spacing(2);
                for line in &modal.recent_oauth_logs {
                    logs_col = logs_col.push(text(line).size(10).color(c.text_muted));
                }
                col = col.push(
                    container(logs_col)
                        .padding([6, 8])
                        .width(Length::Fill)
                        .style(theme::subtle_box_style),
                );
            }
            Some(
                container(col)
                    .padding(12)
                    .width(Length::Fill)
                    .style(theme::stat_card_style)
                    .into(),
            )
        }
        AddAccountStage::Error(err) => Some(
            container(text(err).size(12).color(c.status_danger))
                .padding(12)
                .width(Length::Fill)
                .style(theme::error_box_style)
                .into(),
        ),
    };

    let is_working = matches!(modal.stage, AddAccountStage::Working { .. });
    let header_title = if modal.is_reconnect {
        "Sign In to Cloud Account"
    } else {
        "Add Cloud Account"
    };
    let action_label = if modal.provider.is_oauth() {
        if modal.oauth_mode == OAuthAuthMode::PasteToken {
            "Save Token & Connect"
        } else {
            "Connect & Authorize"
        }
    } else {
        "Save & Connect Drive"
    };

    let mut form = column![
        row![
            text(header_title).size(20).color(c.text_primary),
            horizontal_space(),
            button(text("Close (Esc)").size(12))
                .on_press(Message::CancelAddAccountModal)
                .style(theme::button_secondary)
                .padding([6, 12]),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(12);

    if modal.is_reconnect {
        form = form.push(
            container(
                column![
                    text(format!(
                        "{} ({}) - Remote: {}:",
                        modal.display_name,
                        modal.provider.display_label(),
                        modal.remote_name
                    ))
                    .size(13)
                    .color(c.text_primary),
                    text("Sign in directly with Chromium browser OR paste an OAuth JSON token.")
                        .size(11)
                        .color(c.text_muted),
                ]
                .spacing(4),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::info_box_style),
        );
        if modal.provider == CloudProvider::GoogleDrive {
            form = form.push(google_oauth_status_banner(google_oauth, c));
        }
        form = form.push(oauth_mode_switcher(modal));
        if modal.oauth_mode == OAuthAuthMode::PasteToken {
            form = form.push(paste_token_box(modal, c));
        }
    } else {
        form = form
            .push(text("1. Choose Cloud Provider").size(12).color(c.text_muted))
            .push(provider_row)
            .push(row![name_field.width(Length::Fill), remote_field.width(Length::Fill)].spacing(12))
            .push(mount_field)
            .push(provider_section)
            .push(auto_mount_check);
    }

    if let Some(sb) = stage_box {
        form = form.push(sb);
    }

    let mut footer = row![
        horizontal_space(),
        button(text("Cancel").size(13))
            .on_press(Message::CancelAddAccountModal)
            .style(theme::button_secondary)
            .padding([9, 16]),
    ]
    .spacing(10);
    if modal.is_reconnect && modal.oauth_mode == OAuthAuthMode::PasteToken {
        footer = footer.push(
            button(text(if is_working { "Saving..." } else { "Save Token & Sign In" }).size(13))
                .on_press_maybe((!is_working).then_some(Message::SubmitReconnectToken))
                .style(theme::button_primary)
                .padding([9, 20]),
        );
    } else if !modal.is_reconnect {
        footer = footer.push(
            button(text(if is_working { "Connecting..." } else { action_label }).size(13))
                .on_press_maybe((!is_working).then_some(Message::SubmitAddAccount))
                .style(theme::button_primary)
                .padding([9, 20]),
        );
    }
    form = form.push(footer);

    let card = container(form)
        .padding(24)
        .max_width(720)
        .style(theme::card_white_style);

    container(
        scrollable(
            container(card)
                .width(Length::Fill)
                .padding([28, 24])
                .center_x(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::canvas_surface)
    .into()
}

fn oauth_mode_switcher<'a>(modal: &'a AddAccountModal) -> Element<'a, Message> {
    let browser_sel = modal.oauth_mode == OAuthAuthMode::Browser;
    let paste_sel = modal.oauth_mode == OAuthAuthMode::PasteToken;
    row![
        button(text("Browser Sign-In (15 min)").size(12))
            .on_press(Message::AddModalAuthModeChanged(OAuthAuthMode::Browser))
            .style(if browser_sel {
                theme::button_primary
            } else {
                theme::button_secondary
            })
            .padding([7, 14]),
        button(text("Paste Token (Windows / Headless)").size(12))
            .on_press(Message::AddModalAuthModeChanged(OAuthAuthMode::PasteToken))
            .style(if paste_sel {
                theme::button_primary
            } else {
                theme::button_secondary
            })
            .padding([7, 14]),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn paste_token_box<'a>(modal: &'a AddAccountModal, c: theme::Colors) -> Element<'a, Message> {
    container(
        column![
            text("If browser sign-in is blocked or requires external verification, paste your OAuth JSON token below:")
                .size(11)
                .color(c.text_muted),
            text("OAuth Token JSON")
                .size(12)
                .color(c.text_muted),
            text_input(
                "Paste {\"access_token\":\"...\",\"refresh_token\":\"...\"} here",
                &modal.pasted_token,
            )
            .on_input(Message::AddModalPastedTokenChanged)
            .style(theme::clean_text_input)
            .padding([8, 10])
            .size(12),
        ]
        .spacing(8),
    )
    .padding(12)
    .width(Length::Fill)
    .style(theme::stat_card_style)
    .into()
}

fn google_oauth_status_banner<'a>(google_oauth: &'a GoogleOAuthConfig, c: theme::Colors) -> Element<'a, Message> {
    let configured = google_oauth.is_configured();
    let dot = if configured {
        c.status_success
    } else {
        c.status_warning
    };
    let msg = if configured {
        format!(
            "Custom Google Cloud OAuth Console active ({})",
            google_oauth.masked_client_id()
        )
    } else {
        "Default OAuth active. Configure your Google Cloud Console client in Settings first.".to_string()
    };
    let btn_label = if configured {
        "Configure"
    } else {
        "Setup OAuth Console"
    };

    container(
        row![
            theme::status_dot(dot),
            text(msg)
                .size(11)
                .color(c.text_primary)
                .width(Length::Fill),
            button(text(btn_label).size(11))
                .on_press(Message::JumpToOAuthSettings)
                .style(theme::button_secondary)
                .padding([5, 10]),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(theme::stat_card_style)
    .into()
}

fn oauth_section<'a>(
    modal: &'a AddAccountModal,
    google_oauth: &'a GoogleOAuthConfig,
    c: theme::Colors,
) -> Element<'a, Message> {
    let mode_row = oauth_mode_switcher(modal);
    let mut col = column![].spacing(10);
    if modal.provider == CloudProvider::GoogleDrive {
        col = col.push(google_oauth_status_banner(google_oauth, c));
    }
    col = col.push(mode_row);
    if modal.oauth_mode == OAuthAuthMode::PasteToken {
        col = col.push(paste_token_box(modal, c));
    } else {
        col = col.push(
            container(
                column![
                    text(format!("Browser OAuth Sign-In ({})", modal.provider.display_label()))
                        .size(13)
                        .color(c.text_primary),
                    text("Clicking 'Connect & Authorize' launches Chromium for sign-in (15 min limit). Tokens are saved locally and securely by Linux Cloud Drive.")
                        .size(11)
                        .color(c.text_muted),
                ]
                .spacing(4),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::info_box_style),
        );
    }
    col.into()
}

fn webdav_fields<'a>(modal: &'a AddAccountModal, url_placeholder: &'a str, c: theme::Colors) -> Element<'a, Message> {
    column![
        column![
            text("WebDAV URL").size(12).color(c.text_muted),
            text_input(url_placeholder, &modal.endpoint_url)
                .on_input(Message::AddModalEndpointChanged)
                .style(theme::clean_text_input)
                .padding([8, 10])
                .size(13),
        ]
        .spacing(4),
        row![
            column![
                text("Username").size(12).color(c.text_muted),
                text_input("Username", &modal.username)
                    .on_input(Message::AddModalUsernameChanged)
                    .style(theme::clean_text_input)
                    .padding([8, 10])
                    .size(13),
            ]
            .spacing(4)
            .width(Length::Fill),
            column![
                text("Password / App Token").size(12).color(c.text_muted),
                text_input("Password", &modal.secret)
                    .secure(true)
                    .on_input(Message::AddModalSecretChanged)
                    .style(theme::clean_text_input)
                    .padding([8, 10])
                    .size(13),
            ]
            .spacing(4)
            .width(Length::Fill),
        ]
        .spacing(10),
    ]
    .spacing(10)
    .into()
}
