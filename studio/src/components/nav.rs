//! The app's navigation: the icon rail and the submenu panel beside it.

use nsh_base::button;
use nsh_core::prelude::*;
use nsh_icon::{Icon, icon};

use crate::{
    components::button::ButtonExt,
    state::{Section, SettingsPane, session},
    theme::theme,
};

/// One destination in the rail: an icon, named for screen readers.
pub fn rail_item(glyph: Icon, label: &'static str, section: Section) -> impl IntoElement {
    let session = session();
    let current = move || session.with(|state| state.section) == section;

    button()
        .accessibility_label(label)
        .btn_ghost()
        .justify_center()
        .w_10()
        .h_10()
        .btn_active(current)
        .on_press(move || {
            session.update(|state| {
                state.section = section;
                state.error = None;
            })
        })
        // The icon draws in the row's ink.
        .child(icon(glyph).size(px(20.0)))
}

/// One row of a submenu: the destination the section is showing is filled.
pub fn menu_item(
    label: impl IntoReactive<SharedString>,
    current: impl Fn() -> bool + Copy + 'static,
    on_press: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    button()
        .role(AccessibilityRole::Menuitem)
        .btn_ghost()
        .btn_active(current)
        .on_press(on_press)
        .text(label)
}

/// A submenu's heading.
pub fn menu_title(label: &'static str) -> impl IntoElement {
    text(label)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .px_2()
        .py_2()
        .text_color(move || theme().muted_foreground)
}

/// The settings submenu, one row per pane.
pub fn settings_menu() -> impl IntoElement {
    let session = session();

    view()
        .flex_col()
        .gap_1()
        .child(menu_title("Settings"))
        .child(each(
            || SettingsPane::ALL.to_vec(),
            |pane| *pane,
            move |pane, _| {
                let current = move || session.with(|state| state.settings_pane) == pane.get();
                let press = move || session.update(|state| state.settings_pane = pane.get());
                menu_item(pane.with(|pane| pane.label()), current, press)
            },
        ))
}
