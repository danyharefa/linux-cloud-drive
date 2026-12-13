//! Tab `All Files`: unified local + cloud folder browser (Dark & Light theme aware).

use crate::engine::account_ops;
use crate::engine::browser::{self, LsEntry};
use crate::ui::app::{format_bytes, App, BrowserLoadState, Message};
use crate::ui::theme;
use iced::widget::{button, column, container, mouse_area, row, scrollable, text, text_input, Space};
use iced::{Alignment, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let dark = app.settings.dark_mode;
    let c = theme::palette(dark);
    let is_loading = matches!(app.browser_state, BrowserLoadState::Loading);

    let mut nav_items = column![row![
        text("Locations").size(12).color(c.text_muted),
        Space::new(Length::Fill, 1),
        button(text("Refresh").size(11))
            .on_press(Message::RefreshRemotes)
            .style(theme::button_secondary)
            .padding([3, 8]),
    ]
    .align_y(Alignment::Center)]
    .spacing(4);

    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| "/".to_string());

    let local_shortcuts = [
        ("Home", home.clone()),
        ("CloudDrives", app.settings.mount_root.clone()),
        ("Documents", format!("{home}/Documents")),
        ("Downloads", format!("{home}/Downloads")),
        ("Desktop", format!("{home}/Desktop")),
        ("System Root (/)", "/".to_string()),
    ];

    for (label, path) in local_shortcuts {
        let is_selected = app.browser_target_path == path;
        nav_items = nav_items.push(
            button(
                row![theme::local_pill(dark), text(label).size(12).color(c.text_primary)]
                    .spacing(6)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::NavigateTo(path))
            .width(Length::Fill)
            .style(theme::file_row_button(is_selected))
            .padding([6, 8]),
        );
    }

    nav_items = nav_items.push(Space::new(0, 8));
    nav_items = nav_items.push(text("Cloud Drives").size(12).color(c.text_muted));

    if app.remotes_loading && app.accounts.is_empty() {
        nav_items = nav_items.push(text("Scanning drives...").size(11).color(c.text_muted));
    } else if app.accounts.is_empty() && app.remotes.is_empty() {
        nav_items = nav_items.push(
            text("No cloud drives yet. Click Add Cloud Account.")
                .size(11)
                .color(c.text_muted),
        );
    } else {
        let mut shown_remotes = std::collections::HashSet::new();
        for (idx, acc) in app.accounts.iter().enumerate() {
            shown_remotes.insert(acc.remote_name.clone());
            let target = if app.is_mount_ready(acc.id) {
                acc.mount_target.clone()
            } else {
                format!("{}:", acc.remote_name)
            };
            let is_selected = app.browser_target_path == target
                || app.browser_target_path.starts_with(&format!("{}/", target.trim_end_matches('/')));
            nav_items = nav_items.push(
                button(
                    row![
                        theme::brand_svg(theme::provider_svg_bytes(&acc.provider), 16.0),
                        text(acc.explorer_title(idx)).size(12).color(c.text_primary),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::NavigateTo(target))
                .width(Length::Fill)
                .style(theme::file_row_button(is_selected))
                .padding([6, 8]),
            );
        }
        for (name, rtype) in &app.remotes {
            if shown_remotes.contains(name) {
                continue;
            }
            let root = format!("{name}:");
            let is_selected = app.browser_target_path == root
                || app.browser_target_path.starts_with(&format!("{root}/"));
            nav_items = nav_items.push(
                button(
                    row![
                        theme::cloud_pill(rtype.as_str(), dark),
                        text(name).size(12).color(c.text_primary),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::NavigateTo(root))
                .width(Length::Fill)
                .style(theme::file_row_button(is_selected))
                .padding([6, 8]),
            );
        }
    }

    let left_panel = container(scrollable(nav_items).height(Length::Fill))
        .padding(12)
        .width(Length::Fixed(224.0))
        .height(Length::Fill)
        .style(theme::card_white_style);

    let open_target = if app.browser_path.trim().is_empty() {
        app.browser_target_path.clone()
    } else {
        app.browser_path.clone()
    };

    let toolbar = row![
        button(text("Up").size(12))
            .on_press(Message::NavigateUp)
            .style(theme::button_secondary)
            .padding([7, 12]),
        text_input("Local path or cloud path...", &app.browser_path)
            .on_input(Message::BrowserPathChanged)
            .on_submit(Message::NavigateTo(app.browser_path.clone()))
            .style(theme::clean_text_input)
            .padding([7, 10])
            .size(12)
            .width(Length::Fill),
        button(text("Open").size(12))
            .on_press(Message::NavigateTo(open_target))
            .style(theme::button_secondary)
            .padding([7, 12]),
        button(text("Refresh").size(12))
            .on_press(Message::RefreshBrowser)
            .style(theme::button_secondary)
            .padding([7, 12]),
        button(text(if app.show_hidden_files { "Hide Hidden" } else { "Show Hidden" }).size(12))
            .on_press(Message::ToggleShowHiddenFiles)
            .style(theme::button_secondary)
            .padding([7, 12]),
        button(text("Upload Here").size(12))
            .on_press_maybe(
                (!is_loading).then(|| Message::BrowserUploadHere(app.browser_loaded_path.clone())),
            )
            .style(theme::button_primary)
            .padding([7, 14]),
    ]
    .push_maybe(app.file_clipboard.as_ref().map(|clip| {
        let verb = if clip.op == crate::ui::app::FileClipboardOp::Cut {
            "Move"
        } else {
            "Paste"
        };
        button(text(format!("{verb} '{}'", clip.name)).size(12))
            .on_press(Message::FilePaste {
                dest_dir: app.browser_loaded_path.clone(),
                in_browser: true,
            })
            .style(theme::button_secondary)
            .padding([7, 12])
    }))
    .spacing(8)
    .align_y(Alignment::Center);

    let crumbs = browser::breadcrumb_segments(&app.browser_target_path);
    let mut crumb_row = row![].spacing(4).align_y(Alignment::Center);
    for (idx, (label, seg_path)) in crumbs.into_iter().enumerate() {
        if idx > 0 {
            crumb_row = crumb_row.push(text(">").size(11).color(c.text_muted));
        }
        crumb_row = crumb_row.push(
            button(text(label).size(11).color(c.text_secondary))
                .on_press(Message::NavigateTo(seg_path))
                .style(theme::file_row_button(false))
                .padding([3, 7]),
        );
    }

    let table_header = container(
        row![
            Space::new(28, 1),
            text("Name").size(11).color(c.text_muted).width(Length::FillPortion(5)),
            text("Type").size(11).color(c.text_muted).width(Length::FillPortion(2)),
            text("Size").size(11).color(c.text_muted).width(Length::FillPortion(2)),
            text("Modified").size(11).color(c.text_muted).width(Length::FillPortion(3)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::subtle_box_style);

    let list_body: Element<'_, Message> = match &app.browser_state {
        BrowserLoadState::Idle => container(
            text("Select a local folder or cloud drive on the left.")
                .size(12)
                .color(c.text_muted),
        )
        .padding(16)
        .into(),
        BrowserLoadState::Loading => container(
            text(format!("Loading {}...", app.browser_target_path))
                .size(12)
                .color(c.text_muted),
        )
        .padding(16)
        .into(),
        BrowserLoadState::Error(err) => container(
            column![
                text("Could not open this folder").size(13).color(c.status_danger),
                text(account_ops::concise_engine_error(err))
                    .size(12)
                    .color(c.text_primary),
                button(text("Retry").size(12))
                    .on_press(Message::RefreshBrowser)
                    .style(theme::button_secondary)
                    .padding([6, 12]),
            ]
            .spacing(8),
        )
        .padding(14)
        .width(Length::Fill)
        .style(theme::error_box_style)
        .into(),
        BrowserLoadState::Loaded(entries) => {
            let mut rows_col = column![].spacing(2);
            let mut row_idx = 0usize;
            for entry in entries {
                if !app.show_hidden_files && entry.name.starts_with('.') {
                    continue;
                }
                render_tree_entry(
                    app,
                    &app.browser_loaded_path,
                    entry,
                    0,
                    &mut row_idx,
                    &mut rows_col,
                    dark,
                );
            }
            if row_idx == 0 {
                container(text("Folder is empty.").size(12).color(c.text_muted))
                    .padding(16)
                    .into()
            } else {
                scrollable(rows_col).height(Length::Fill).into()
            }
        }
    };

    let right_panel = container(
        column![
            toolbar,
            scrollable(crumb_row)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(4).scroller_width(4),
                ))
                .width(Length::Fill),
            table_header,
            mouse_area(
                container(list_body)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .on_right_press(Message::OpenFolderContextMenu {
                dest_dir: app.browser_loaded_path.clone(),
                in_browser: true,
            }),
        ]
        .push_maybe(app.rename_item_draft.as_ref().filter(|r| r.in_browser).map(|ren| {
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
            .style(theme::subtle_box_style)
        }))
        .spacing(10)
        .height(Length::Fill),
    )
    .padding(14)
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::card_white_style);

    container(
        column![
            text("All Files & Cloud Explorer").size(17).color(c.text_primary),
            row![left_panel, right_panel]
                .spacing(14)
                .height(Length::Fill),
        ]
        .spacing(12)
        .padding([16, 20]),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::canvas_surface)
    .into()
}

fn render_tree_entry<'a>(
    app: &'a App,
    parent_path: &str,
    entry: &'a LsEntry,
    depth: usize,
    row_idx: &mut usize,
    out: &mut iced::widget::Column<'a, Message>,
    dark: bool,
) {
    let c = theme::palette(dark);
    let full_path = browser::join_path(parent_path, &entry.name);
    let is_selected = app.browser_selected_path.as_deref() == Some(full_path.as_str());
    let indent = Space::new((depth as f32) * 18.0, 1);

    let ext_label = if entry.is_dir {
        "DIR"
    } else {
        entry
            .name
            .rsplit('.')
            .next()
            .filter(|e| *e != entry.name && e.len() <= 5)
            .unwrap_or("FILE")
    };
    let size_text = if entry.is_dir {
        "-".to_string()
    } else {
        format_bytes(entry.size.max(0) as u64)
    };
    let mod_text = format_mod_time(&entry.mod_time);
    let type_text = if entry.is_dir { "Folder" } else { "File" };

    let pill = if entry.is_dir {
        theme::dir_pill(dark)
    } else {
        theme::file_pill(ext_label, dark)
    };

    let row_element: Element<'a, Message> = if entry.is_dir {
        let is_expanded = app.browser_expanded_paths.contains(&full_path);
        let is_branch_loading = app.browser_loading_branches.contains(&full_path);
        let toggle_btn = theme::tree_toggle_button(
            is_expanded,
            is_branch_loading,
            Message::BrowserToggleBranch(full_path.clone()),
        );
        let select_btn = button(
            row![
                pill,
                text(&entry.name)
                    .size(12)
                    .color(c.text_primary)
                    .width(Length::FillPortion(5)),
                text(type_text)
                    .size(11)
                    .color(c.text_muted)
                    .width(Length::FillPortion(2)),
                text(size_text)
                    .size(11)
                    .color(c.text_muted)
                    .width(Length::FillPortion(2)),
                text(mod_text)
                    .size(11)
                    .color(c.text_muted)
                    .width(Length::FillPortion(3)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .on_press(Message::BrowserSelectPath(full_path.clone()))
        .width(Length::Fill)
        .style(theme::file_row_button(is_selected))
        .padding([6, 8]);

        container(
            row![indent, toggle_btn, select_btn]
                .spacing(4)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .style(theme::table_row_style(*row_idx % 2 == 1))
        .into()
    } else {
        container(
            row![
                indent,
                Space::new(22, 1),
                button(
                    row![
                        pill,
                        text(&entry.name)
                            .size(12)
                            .color(c.text_primary)
                            .width(Length::FillPortion(5)),
                        text(type_text)
                            .size(11)
                            .color(c.text_muted)
                            .width(Length::FillPortion(2)),
                        text(size_text)
                            .size(11)
                            .color(c.text_muted)
                            .width(Length::FillPortion(2)),
                        text(mod_text)
                            .size(11)
                            .color(c.text_muted)
                            .width(Length::FillPortion(3)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::BrowserSelectPath(full_path.clone()))
                .width(Length::Fill)
                .style(theme::file_row_button(is_selected))
                .padding([6, 8]),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .style(theme::table_row_style(*row_idx % 2 == 1))
        .into()
    };

    let wrapped_row = mouse_area(row_element).on_right_press(Message::OpenFileContextMenu {
        path: full_path.clone(),
        name: entry.name.clone(),
        is_dir: entry.is_dir,
        dest_dir: parent_path.to_string(),
        in_browser: true,
    });
    *row_idx += 1;
    let out_tmp = std::mem::replace(out, column![]);
    *out = out_tmp.push(wrapped_row);

    if entry.is_dir && app.browser_expanded_paths.contains(&full_path) {
        if let Some(children) = app.browser_cache.get(&full_path) {
            for child in children {
                if !app.show_hidden_files && child.name.starts_with('.') {
                    continue;
                }
                render_tree_entry(app, &full_path, child, depth + 1, row_idx, out, dark);
            }
        }
    }
}

pub fn format_mod_time(raw: &str) -> String {
    if raw.len() >= 16 {
        raw[..16].replace('T', " ")
    } else if raw.is_empty() {
        "-".to_string()
    } else {
        raw.to_string()
    }
}
