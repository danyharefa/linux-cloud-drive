//! Confirmation dialog for destructive actions (e.g. removing a cloud account).

use crate::ui::app::{ConfirmModal, Message};
use crate::ui::theme;
use iced::widget::{button, checkbox, column, container, row, text, Space};
use iced::{Alignment, Element, Length};

pub fn view(modal: &ConfirmModal, dark_mode: bool) -> Element<'_, Message> {
    let c = theme::palette(dark_mode);
    let card = container(
        column![
            text(&modal.title).size(17).color(c.text_primary),
            text(&modal.summary).size(13).color(c.text_secondary),
            checkbox(&modal.awareness_text, modal.acknowledged)
                .on_toggle(Message::ConfirmModalToggleAck)
                .size(16)
                .text_size(12),
            row![
                Space::new(Length::Fill, 1),
                button(text("Cancel").size(12))
                    .on_press(Message::ConfirmModalCancel)
                    .style(theme::button_secondary)
                    .padding([8, 16]),
                button(text(&modal.proceed_label).size(12))
                    .on_press_maybe(modal.acknowledged.then_some(Message::ConfirmModalProceed))
                    .style(theme::button_danger)
                    .padding([8, 16]),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(14),
    )
    .padding(22)
    .width(Length::Fixed(520.0))
    .style(theme::card_white_style);

    container(card)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::canvas_surface)
        .into()
}
