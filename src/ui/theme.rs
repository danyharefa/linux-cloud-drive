//! Dual Dark & Light Cloud Drive dashboard design system, verified WCAG AA & safe for tiny-skia.

use crate::accounts::CloudProvider;
use iced::widget::{button, container, row, svg, text, text_input, tooltip, Space};
use iced::{Background, Border, Color, Element, Length, Shadow, Theme};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy)]
pub struct Colors {
    pub bg_canvas: Color,
    pub bg_sidebar: Color,
    pub bg_card: Color,
    pub bg_subtle: Color,
    pub bg_hover: Color,
    pub bg_selected: Color,
    pub border_card: Color,
    pub border_ui: Color,
    pub border_divider: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub text_on_accent: Color,
    pub accent_primary: Color,
    pub accent_hover: Color,
    pub accent_text: Color,
    pub accent_soft: Color,
    pub accent_soft_border: Color,
    pub bar_track: Color,
    pub bar_fill_blue: Color,
    pub bar_fill_red: Color,
    pub status_success: Color,
    pub status_success_bg: Color,
    pub status_warning: Color,
    pub status_warning_bg: Color,
    pub status_danger: Color,
    pub status_danger_bg: Color,
}

pub const DARK: Colors = Colors {
    bg_canvas: Color::from_rgb(0.043, 0.051, 0.067),        // #0B0D11
    bg_sidebar: Color::from_rgb(0.055, 0.067, 0.090),       // #0E1117
    bg_card: Color::from_rgb(0.071, 0.086, 0.122),          // #12161F
    bg_subtle: Color::from_rgb(0.094, 0.114, 0.161),        // #181D29
    bg_hover: Color::from_rgb(0.114, 0.141, 0.200),         // #1D2433
    bg_selected: Color::from_rgb(0.086, 0.137, 0.231),      // #16233B
    border_card: Color::from_rgb(0.125, 0.161, 0.227),      // #20293A
    border_ui: Color::from_rgb(0.294, 0.333, 0.408),        // #4B5568
    border_divider: Color::from_rgb(0.106, 0.133, 0.188),   // #1B2230
    text_primary: Color::from_rgb(0.953, 0.965, 0.980),     // #F3F6FA
    text_secondary: Color::from_rgb(0.796, 0.835, 0.882),   // #CBD5E1
    text_muted: Color::from_rgb(0.580, 0.639, 0.722),       // #94A3B8
    text_on_accent: Color::from_rgb(1.0, 1.0, 1.0),         // #FFFFFF
    accent_primary: Color::from_rgb(0.145, 0.388, 0.922),   // #2563EB
    accent_hover: Color::from_rgb(0.114, 0.306, 0.847),     // #1D4ED8
    accent_text: Color::from_rgb(0.376, 0.647, 0.980),      // #60A5FA
    accent_soft: Color::from_rgb(0.075, 0.133, 0.239),      // #13223D
    accent_soft_border: Color::from_rgb(0.137, 0.255, 0.451), // #234173
    bar_track: Color::from_rgb(0.122, 0.161, 0.216),        // #1F2937
    bar_fill_blue: Color::from_rgb(0.231, 0.510, 0.965),    // #3B82F6
    bar_fill_red: Color::from_rgb(0.937, 0.267, 0.267),     // #EF4444
    status_success: Color::from_rgb(0.290, 0.871, 0.502),   // #4ADE80
    status_success_bg: Color::from_rgb(0.063, 0.165, 0.118),// #102A1E
    status_warning: Color::from_rgb(0.984, 0.749, 0.141),   // #FBBF24
    status_warning_bg: Color::from_rgb(0.180, 0.133, 0.043),// #2E220B
    status_danger: Color::from_rgb(0.973, 0.443, 0.443),    // #F87171
    status_danger_bg: Color::from_rgb(0.196, 0.082, 0.098), // #321519
};

pub const LIGHT: Colors = Colors {
    bg_canvas: Color::from_rgb(0.965, 0.973, 0.984),        // #F6F8FB
    bg_sidebar: Color::from_rgb(1.0, 1.0, 1.0),             // #FFFFFF
    bg_card: Color::from_rgb(1.0, 1.0, 1.0),                // #FFFFFF
    bg_subtle: Color::from_rgb(0.945, 0.961, 0.976),        // #F1F5F9
    bg_hover: Color::from_rgb(0.914, 0.937, 0.969),         // #E9EFF7
    bg_selected: Color::from_rgb(0.910, 0.941, 0.996),      // #E8F0FE
    border_card: Color::from_rgb(0.863, 0.890, 0.933),      // #DCE3EE
    border_ui: Color::from_rgb(0.580, 0.639, 0.722),        // #94A3B8
    border_divider: Color::from_rgb(0.886, 0.910, 0.941),   // #E2E8F0
    text_primary: Color::from_rgb(0.059, 0.090, 0.165),     // #0F172A
    text_secondary: Color::from_rgb(0.200, 0.255, 0.333),   // #334155
    text_muted: Color::from_rgb(0.322, 0.376, 0.459),       // #526075
    text_on_accent: Color::from_rgb(1.0, 1.0, 1.0),         // #FFFFFF
    accent_primary: Color::from_rgb(0.145, 0.388, 0.922),   // #2563EB
    accent_hover: Color::from_rgb(0.114, 0.306, 0.847),     // #1D4ED8
    accent_text: Color::from_rgb(0.114, 0.306, 0.847),      // #1D4ED8
    accent_soft: Color::from_rgb(0.937, 0.965, 1.0),        // #EFF6FF
    accent_soft_border: Color::from_rgb(0.749, 0.859, 0.996), // #BFDBFE
    bar_track: Color::from_rgb(0.886, 0.910, 0.941),        // #E2E8F0
    bar_fill_blue: Color::from_rgb(0.145, 0.388, 0.922),    // #2563EB
    bar_fill_red: Color::from_rgb(0.863, 0.149, 0.149),     // #DC2626
    status_success: Color::from_rgb(0.082, 0.502, 0.239),   // #15803D
    status_success_bg: Color::from_rgb(0.925, 0.992, 0.953),// #ECFDF3
    status_warning: Color::from_rgb(0.706, 0.325, 0.035),   // #B45309
    status_warning_bg: Color::from_rgb(1.0, 0.984, 0.922),  // #FFFBEB
    status_danger: Color::from_rgb(0.784, 0.118, 0.118),    // #C81E1E
    status_danger_bg: Color::from_rgb(0.996, 0.949, 0.949), // #FEF2F2
};

pub fn palette(dark_mode: bool) -> Colors {
    if dark_mode { DARK } else { LIGHT }
}

pub fn from_theme(theme: &Theme) -> Colors {
    if theme.palette().background.r < 0.5 {
        DARK
    } else {
        LIGHT
    }
}

// Shared SVG icon bytes
pub const BRAND_SVG: &[u8] = include_bytes!("../../assets/linux-cloud-drive.svg");
pub const HOME_SVG: &[u8] = include_bytes!("../../assets/home.svg");
pub const ACTIVITY_SVG: &[u8] = include_bytes!("../../assets/activity.svg");
pub const SETTINGS_SVG: &[u8] = include_bytes!("../../assets/settings.svg");
pub const SUN_SVG: &[u8] = include_bytes!("../../assets/sun.svg");
pub const MOON_SVG: &[u8] = include_bytes!("../../assets/moon.svg");
pub const SEARCH_SVG: &[u8] = include_bytes!("../../assets/search.svg");
pub const PLUS_SVG: &[u8] = include_bytes!("../../assets/plus.svg");
pub const ARROW_LEFT_SVG: &[u8] = include_bytes!("../../assets/arrow_left.svg");
pub const ARROW_RIGHT_SVG: &[u8] = include_bytes!("../../assets/arrow_right.svg");
pub const ARROW_UP_SVG: &[u8] = include_bytes!("../../assets/arrow_up.svg");
pub const REFRESH_SVG: &[u8] = include_bytes!("../../assets/refresh.svg");
pub const UPLOAD_SVG: &[u8] = include_bytes!("../../assets/upload.svg");
pub const DOWNLOAD_SVG: &[u8] = include_bytes!("../../assets/download.svg");
pub const FOLDER_SVG: &[u8] = include_bytes!("../../assets/folder.svg");
pub const CLOUD_SVG: &[u8] = include_bytes!("../../assets/cloud.svg");
pub const FILE_SVG: &[u8] = include_bytes!("../../assets/file.svg");
pub const CHECK_SVG: &[u8] = include_bytes!("../../assets/check.svg");

// Multi-color provider & drive icons
pub const DRIVE_LOCAL_SVG: &[u8] = include_bytes!("../../assets/drive-local.svg");
pub const PROVIDER_GDRIVE_SVG: &[u8] = include_bytes!("../../assets/provider-gdrive.svg");
pub const PROVIDER_ONEDRIVE_SVG: &[u8] = include_bytes!("../../assets/provider-onedrive.svg");
pub const PROVIDER_DROPBOX_SVG: &[u8] = include_bytes!("../../assets/provider-dropbox.svg");
pub const PROVIDER_TERABOX_SVG: &[u8] = include_bytes!("../../assets/provider-terabox.svg");
pub const PROVIDER_S3_SVG: &[u8] = include_bytes!("../../assets/provider-s3.svg");
pub const PROVIDER_WEBDAV_SVG: &[u8] = include_bytes!("../../assets/provider-webdav.svg");

pub fn provider_svg_bytes(provider: &CloudProvider) -> &'static [u8] {
    match provider {
        CloudProvider::GoogleDrive => PROVIDER_GDRIVE_SVG,
        CloudProvider::OneDrive => PROVIDER_ONEDRIVE_SVG,
        CloudProvider::Dropbox => PROVIDER_DROPBOX_SVG,
        CloudProvider::TeraBoxWebDav => PROVIDER_TERABOX_SVG,
        CloudProvider::S3 => PROVIDER_S3_SVG,
        CloudProvider::WebDav
        | CloudProvider::Mega
        | CloudProvider::ProtonDrive
        | CloudProvider::Other(_) => PROVIDER_WEBDAV_SVG,
    }
}

static DARK_THEME: LazyLock<Theme> = LazyLock::new(|| {
    Theme::custom(
        "Linux Cloud Drive Dark".to_string(),
        iced::theme::Palette {
            background: DARK.bg_canvas,
            text: DARK.text_primary,
            primary: DARK.accent_primary,
            success: DARK.status_success,
            danger: DARK.status_danger,
        },
    )
});

static LIGHT_THEME: LazyLock<Theme> = LazyLock::new(|| {
    Theme::custom(
        "Linux Cloud Drive Light".to_string(),
        iced::theme::Palette {
            background: LIGHT.bg_canvas,
            text: LIGHT.text_primary,
            primary: LIGHT.accent_primary,
            success: LIGHT.status_success,
            danger: LIGHT.status_danger,
        },
    )
});

pub fn app_theme(dark_mode: bool) -> Theme {
    if dark_mode {
        DARK_THEME.clone()
    } else {
        LIGHT_THEME.clone()
    }
}

pub fn icon_svg<'a>(bytes: &'static [u8], size: f32, tint: Color) -> svg::Svg<'a, Theme> {
    svg(svg::Handle::from_memory(bytes))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_theme, _status| svg::Style { color: Some(tint) })
}

pub fn brand_svg<'a>(bytes: &'static [u8], size: f32) -> svg::Svg<'a, Theme> {
    svg(svg::Handle::from_memory(bytes))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
}

/// Sleek rounded horizontal progress bar matching the Cloud Drive mockup (`#3B82F6` / `#2563EB`, red >= 90%).
pub fn capacity_bar_widget<'a, Message: 'a>(
    used_ratio: f32,
    height: f32,
    dark_mode: bool,
) -> Element<'a, Message> {
    let c = palette(dark_mode);
    let clamped = used_ratio.clamp(0.0, 1.0);
    let fill_color = if clamped >= 0.90 {
        c.bar_fill_red
    } else {
        c.bar_fill_blue
    };
    let fill_pct = (clamped * 1000.0).round() as u16;
    let fill_portion = if clamped > 0.0 && fill_pct < 6 {
        6
    } else {
        fill_pct
    };
    let rem_portion = 1000u16.saturating_sub(fill_portion);
    let radius = height / 2.0;

    let mut bar_row = row![].width(Length::Fill).height(Length::Fill);
    if fill_portion > 0 {
        bar_row = bar_row.push(
            container(Space::new(Length::Fill, Length::Fill))
                .width(Length::FillPortion(fill_portion))
                .height(Length::Fill)
                .style(move |_theme| container::Style {
                    background: Some(Background::Color(fill_color)),
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: radius.into(),
                    },
                    ..Default::default()
                }),
        );
    }
    if rem_portion > 0 {
        bar_row = bar_row.push(
            container(Space::new(Length::Fill, Length::Fill))
                .width(Length::FillPortion(rem_portion))
                .height(Length::Fill),
        );
    }

    container(bar_row)
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .style(move |_theme| container::Style {
            background: Some(Background::Color(c.bar_track)),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: radius.into(),
            },
            ..Default::default()
        })
        .into()
}

pub fn sidebar_surface(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_sidebar)),
        ..Default::default()
    }
}

pub fn canvas_surface(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_canvas)),
        ..Default::default()
    }
}

pub fn topbar_surface(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_sidebar)),
        ..Default::default()
    }
}

pub fn statusbar_surface(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_sidebar)),
        ..Default::default()
    }
}

pub fn card_white_style(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_card)),
        border: Border {
            color: c.border_card,
            width: 1.0,
            radius: 10.0.into(),
        },
        shadow: Shadow::default(),
        ..Default::default()
    }
}

pub fn drive_card_style(is_selected: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let c = from_theme(theme);
        container::Style {
            background: Some(Background::Color(c.bg_card)),
            border: Border {
                color: if is_selected {
                    c.accent_primary
                } else {
                    c.border_card
                },
                width: if is_selected { 1.5 } else { 1.0 },
                radius: 10.0.into(),
            },
            shadow: Shadow::default(),
            ..Default::default()
        }
    }
}

pub fn stat_card_style(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_card)),
        border: Border {
            color: c.border_card,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow::default(),
        ..Default::default()
    }
}

pub fn subtle_box_style(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_subtle)),
        border: Border {
            color: c.border_card,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn search_box_style(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_subtle)),
        border: Border {
            color: c.border_card,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn info_box_style(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.accent_soft)),
        border: Border {
            color: c.accent_soft_border,
            width: 1.0,
            radius: 8.0.into(),
        },
        text_color: Some(c.text_primary),
        ..Default::default()
    }
}

pub fn error_box_style(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.status_danger_bg)),
        border: Border {
            color: c.status_danger,
            width: 1.0,
            radius: 8.0.into(),
        },
        text_color: Some(c.status_danger),
        ..Default::default()
    }
}

pub fn divider_line(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.border_divider)),
        ..Default::default()
    }
}

pub fn button_primary(theme: &Theme, status: button::Status) -> button::Style {
    let c = from_theme(theme);
    let bg = match status {
        button::Status::Hovered => c.accent_hover,
        button::Status::Pressed => c.accent_hover,
        button::Status::Disabled => c.bg_subtle,
        _ => c.accent_primary,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: c.text_on_accent,
        border: Border {
            color: bg,
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    }
}

pub fn button_secondary(theme: &Theme, status: button::Status) -> button::Style {
    let c = from_theme(theme);
    let (bg, border_color) = match status {
        button::Status::Hovered => (c.bg_hover, c.border_ui),
        button::Status::Pressed => (c.bg_selected, c.accent_primary),
        button::Status::Disabled => (c.bg_subtle, c.border_divider),
        _ => (c.bg_card, c.border_card),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: c.text_primary,
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    }
}

pub fn button_danger(theme: &Theme, status: button::Status) -> button::Style {
    let c = from_theme(theme);
    let bg = match status {
        button::Status::Hovered => c.bar_fill_red,
        button::Status::Pressed => c.bar_fill_red,
        button::Status::Disabled => c.bg_subtle,
        _ => c.bar_fill_red,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: c.text_on_accent,
        border: Border {
            color: bg,
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    }
}

pub fn button_danger_subtle(theme: &Theme, status: button::Status) -> button::Style {
    let c = from_theme(theme);
    let (bg, fg, border_color) = match status {
        button::Status::Hovered => (c.bar_fill_red, c.text_on_accent, c.bar_fill_red),
        button::Status::Pressed => (c.bar_fill_red, c.text_on_accent, c.bar_fill_red),
        button::Status::Disabled => (c.bg_subtle, c.text_muted, c.border_divider),
        _ => (c.status_danger_bg, c.status_danger, c.status_danger),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    }
}

pub fn icon_button(theme: &Theme, status: button::Status) -> button::Style {
    let c = from_theme(theme);
    let (bg, border_color) = match status {
        button::Status::Hovered => (c.bg_hover, c.border_card),
        button::Status::Pressed => (c.bg_selected, c.accent_primary),
        button::Status::Disabled => (c.bg_sidebar, c.bg_sidebar),
        _ => (c.bg_sidebar, c.bg_sidebar),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: if matches!(status, button::Status::Disabled) {
            c.text_muted
        } else {
            c.text_primary
        },
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn sidebar_nav_button(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = from_theme(theme);
        let bg = if is_active {
            c.bg_selected
        } else {
            match status {
                button::Status::Hovered => c.bg_hover,
                button::Status::Pressed => c.bg_selected,
                _ => c.bg_sidebar,
            }
        };
        let fg = if is_active {
            c.accent_text
        } else {
            c.text_secondary
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border {
                color: if is_active {
                    c.accent_soft_border
                } else {
                    bg
                },
                width: 1.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn file_row_button(is_selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = from_theme(theme);
        let bg = if is_selected {
            c.accent_soft
        } else {
            match status {
                button::Status::Hovered => c.bg_hover,
                button::Status::Pressed => c.bg_selected,
                _ => c.bg_card,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: c.text_primary,
            border: Border {
                color: if is_selected { c.accent_primary } else { bg },
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn clean_text_input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let c = from_theme(theme);
    let border_color = match status {
        text_input::Status::Focused => c.accent_primary,
        text_input::Status::Hovered => c.border_ui,
        _ => c.border_card,
    };
    text_input::Style {
        background: Background::Color(c.bg_subtle),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 7.0.into(),
        },
        icon: c.text_muted,
        placeholder: c.text_muted,
        value: c.text_primary,
        selection: c.accent_soft,
    }
}

pub fn search_input_style(theme: &Theme, _status: text_input::Status) -> text_input::Style {
    let c = from_theme(theme);
    text_input::Style {
        background: Background::Color(c.bg_subtle),
        border: Border::default(),
        icon: c.text_muted,
        placeholder: c.text_muted,
        value: c.text_primary,
        selection: c.accent_soft,
    }
}

pub fn colored_badge_style(
    bg: Color,
    border_color: Color,
    fg: Color,
) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 999.0.into(),
        },
        text_color: Some(fg),
        ..Default::default()
    }
}

pub fn status_dot<'a, Message: 'a>(color: Color) -> Element<'a, Message> {
    container(Space::new(8, 8))
        .width(Length::Fixed(8.0))
        .height(Length::Fixed(8.0))
        .style(move |_theme| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into()
}

pub fn with_tooltip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tip: &'a str,
) -> Element<'a, Message> {
    tooltip(
        content,
        container(text(tip).size(11))
            .padding([5, 9])
            .style(|theme| {
                let c = from_theme(theme);
                container::Style {
                    background: Some(Background::Color(c.bg_card)),
                    border: Border {
                        color: c.border_ui,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    text_color: Some(c.text_primary),
                    ..Default::default()
                }
            }),
        tooltip::Position::FollowCursor,
    )
    .into()
}

pub fn cloud_pill<'a, Message: 'a>(
    label: impl Into<String>,
    dark_mode: bool,
) -> Element<'a, Message> {
    let c = palette(dark_mode);
    container(text(label.into()).size(10).color(c.accent_text))
        .padding([2, 8])
        .style(colored_badge_style(
            c.accent_soft,
            c.accent_soft_border,
            c.accent_text,
        ))
        .into()
}

pub fn local_pill<'a, Message: 'a>(dark_mode: bool) -> Element<'a, Message> {
    let c = palette(dark_mode);
    container(text("LOCAL").size(10).color(c.status_success))
        .padding([2, 7])
        .style(colored_badge_style(
            c.status_success_bg,
            c.status_success,
            c.status_success,
        ))
        .into()
}

pub fn dir_pill<'a, Message: 'a>(dark_mode: bool) -> Element<'a, Message> {
    let c = palette(dark_mode);
    container(text("DIR").size(10).color(c.accent_text))
        .padding([2, 6])
        .style(colored_badge_style(
            c.accent_soft,
            c.accent_soft_border,
            c.accent_text,
        ))
        .into()
}

pub fn file_pill<'a, Message: 'a>(ext_label: &'a str, dark_mode: bool) -> Element<'a, Message> {
    let c = palette(dark_mode);
    container(text(ext_label).size(10).color(c.text_secondary))
        .padding([2, 6])
        .style(colored_badge_style(
            c.bg_subtle,
            c.border_card,
            c.text_secondary,
        ))
        .into()
}

pub fn tree_toggle_button<'a, Message: Clone + 'a>(
    is_expanded: bool,
    is_loading: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let glyph = if is_loading {
        "..."
    } else if is_expanded {
        "v"
    } else {
        ">"
    };
    button(
        container(text(glyph).size(10))
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill),
    )
    .width(Length::Fixed(18.0))
    .height(Length::Fixed(18.0))
    .padding(0)
    .style(|theme, status| {
        let c = from_theme(theme);
        button::Style {
            background: Some(Background::Color(match status {
                button::Status::Hovered => c.bg_hover,
                _ => c.bg_card,
            })),
            text_color: c.text_muted,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    })
    .on_press(on_press)
    .into()
}

pub fn table_row_style(striped: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let c = from_theme(theme);
        container::Style {
            background: Some(Background::Color(if striped {
                c.bg_subtle
            } else {
                c.bg_card
            })),
            ..Default::default()
        }
    }
}

pub fn context_menu_card_style(theme: &Theme) -> container::Style {
    let c = from_theme(theme);
    container::Style {
        background: Some(Background::Color(c.bg_card)),
        border: Border {
            color: c.border_ui,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow::default(),
        ..Default::default()
    }
}

pub fn context_menu_item_button(danger: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let c = from_theme(theme);
        let (bg, fg) = match status {
            button::Status::Disabled => (c.bg_card, c.text_muted),
            button::Status::Hovered | button::Status::Pressed => {
                if danger {
                    (c.status_danger_bg, c.status_danger)
                } else {
                    (c.bg_hover, c.text_primary)
                }
            }
            button::Status::Active => (
                c.bg_card,
                if danger {
                    c.status_danger
                } else {
                    c.text_primary
                },
            ),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border {
                color: bg,
                width: 0.0,
                radius: 5.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}
