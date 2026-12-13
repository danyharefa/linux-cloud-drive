//! Tab `Activity & Logs`: redacted live event & sync logs (Dark & Light theme aware).

use crate::history::LogEntry;
use crate::ui::app::{App, LogFilter, Message};
use crate::ui::theme;
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input, Space};
use iced::{Alignment, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let dark = app.settings.dark_mode;
    let c = theme::palette(dark);

    let filter_btn = |label: &'static str, filter: LogFilter| {
        let active = app.log_filter == filter;
        button(text(label).size(12))
            .on_press(Message::SetLogFilter(filter))
            .style(if active {
                theme::button_primary
            } else {
                theme::button_secondary
            })
            .padding([6, 12])
    };

    let visible = filtered_visible_logs(app);
    let visible_total = visible.len();
    let selected_count = visible
        .iter()
        .filter(|e| app.selected_log_ids.contains(&e.id))
        .count();
    let has_selection = selected_count > 0;
    let top_n_valid = app
        .log_top_count
        .trim()
        .parse::<usize>()
        .map(|n| n > 0)
        .unwrap_or(false);

    let filter_row = row![
        filter_btn("Activity", LogFilter::Activity),
        filter_btn("Errors Only", LogFilter::ErrorsOnly),
        filter_btn("All", LogFilter::All),
        Space::new(Length::Fill, 1),
        text(format!("{visible_total} entries ({selected_count} selected)"))
            .size(12)
            .color(c.text_muted),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let selection_row = row![
        text("Top:").size(12).color(c.text_muted),
        text_input("25", &app.log_top_count)
            .on_input(Message::LogTopCountChanged)
            .on_submit(Message::SelectTopLogs)
            .style(theme::clean_text_input)
            .padding([5, 8])
            .size(12)
            .width(Length::Fixed(64.0)),
        button(text("Select Top N").size(12))
            .on_press_maybe(top_n_valid.then_some(Message::SelectTopLogs))
            .style(theme::button_secondary)
            .padding([6, 12]),
        button(text(if has_selection { "Copy Selected" } else { "Copy All Visible" }).size(12))
            .on_press_maybe((visible_total > 0).then_some(Message::CopyLogsToClipboard))
            .style(theme::button_primary)
            .padding([6, 12]),
        button(text("Clear Selection").size(12))
            .on_press_maybe(has_selection.then_some(Message::ClearLogSelection))
            .style(theme::button_secondary)
            .padding([6, 12]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut log_rows = column![].spacing(4);
    if visible.is_empty() {
        log_rows = log_rows.push(
            container(text("No log entries match this filter.").size(12).color(c.text_muted))
                .padding(16),
        );
    } else {
        for entry in visible {
            let is_sel = app.selected_log_ids.contains(&entry.id);
            log_rows = log_rows.push(render_log_row(entry, is_sel, c));
        }
    }

    let list_card = container(scrollable(log_rows).height(Length::Fill))
        .padding(10)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::card_white_style);

    let mut page = column![
        text("Activity & Logs").size(17).color(c.text_primary),
        filter_row,
        selection_row,
    ]
    .spacing(10)
    .padding([16, 20]);

    if let Some(fb) = &app.logs_copy_feedback {
        page = page.push(
            container(text(fb).size(12).color(c.accent_text))
                .padding([6, 10])
                .width(Length::Fill)
                .style(theme::info_box_style),
        );
    }

    page = page.push(list_card);

    container(page)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::canvas_surface)
        .into()
}

fn render_log_row<'a>(entry: &'a LogEntry, is_selected: bool, c: theme::Colors) -> Element<'a, Message> {
    let entry_id = entry.id;
    let (badge_bg, badge_fg): (Color, Color) = match entry.level.as_str() {
        "error" => (c.status_danger_bg, c.status_danger),
        "warn" => (c.status_warning_bg, c.status_warning),
        _ => (c.accent_soft, c.accent_text),
    };

    container(
        row![
            checkbox("", is_selected)
                .on_toggle(move |_| Message::ToggleLogSelection(entry_id))
                .size(14),
            text(&entry.timestamp).size(11).color(c.text_muted),
            container(text(entry.level.to_ascii_uppercase()).size(10).color(badge_fg))
                .padding([2, 7])
                .style(theme::colored_badge_style(badge_bg, badge_fg, badge_fg)),
            text(&entry.message)
                .size(12)
                .color(c.text_primary)
                .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([7, 10])
    .width(Length::Fill)
    .style(move |t| {
        let col = theme::from_theme(t);
        iced::widget::container::Style {
            background: Some(iced::Background::Color(if is_selected {
                col.accent_soft
            } else {
                col.bg_card
            })),
            border: iced::Border {
                color: if is_selected {
                    col.accent_soft_border
                } else {
                    col.border_divider
                },
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    })
    .into()
}

pub fn filtered_visible_logs(app: &App) -> Vec<&LogEntry> {
    let query = app.search_query.trim().to_lowercase();
    app.logs
        .iter()
        .rev()
        .filter(|e| match app.log_filter {
            LogFilter::All => true,
            LogFilter::Activity => !e.dry_run,
            LogFilter::ErrorsOnly => e.level == "error",
        })
        .filter(|e| query.is_empty() || e.message.to_lowercase().contains(&query))
        .collect()
}
