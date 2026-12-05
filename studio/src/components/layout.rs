//! The frames the pages share.

use nsh_core::prelude::*;

use crate::theme::{ThemeRounded, theme};

/// Fills the window and centers one card.
pub fn centered(content: impl IntoElement) -> impl IntoElement {
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .p_6()
        .child(content)
}

/// A muted label above its control.
pub fn labeled(
    label: impl IntoReactive<SharedString>,
    control: impl IntoElement,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .child(
            text(label)
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(control)
}

/// A section's title and one line about it.
pub fn page_header(
    title: impl IntoReactive<SharedString>,
    subtitle: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .child(text(title).text_xl().font_weight(FontWeight::SEMIBOLD))
        .child(
            text(subtitle)
                .text_sm()
                .text_color(move || theme().muted_foreground),
        )
}

/// Body copy in the muted colour.
pub fn muted(content: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(content)
        .text_sm()
        .text_color(move || theme().muted_foreground)
}

/// A card surface: the panel every group of controls sits on.
pub fn card(children: impl IntoElement) -> impl IntoElement {
    view()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_box()
        .bg(move || theme().base_100)
        .border_1()
        .border_color(move || theme().border)
        .child(children)
}
