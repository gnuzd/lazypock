//! A select whose closed control is one of the app's buttons.

use nsh_base::{SelectEntry, SelectItem, button, select};
use nsh_core::prelude::*;

use crate::{
    components::button::ButtonExt,
    theme::{ThemeRounded, theme},
};

/// A select over `choices` (value, title); the trigger shows the chosen title,
/// after `prefix` when one is given (`"Type: "`).
pub fn select_field(
    label: &'static str,
    prefix: &'static str,
    value: Signal<String>,
    choices: &'static [(&'static str, &'static str)],
) -> impl IntoElement {
    select()
        .items(
            choices
                .iter()
                .map(|(value, title)| SelectItem::new(*value, *title))
                .collect::<Vec<SelectItem>>(),
        )
        .value(move || Some(SharedString::from(value.get())))
        .on_change(move |next: &Option<SharedString>| {
            if let Some(next) = next {
                value.set(next.to_string());
            }
        })
        .accessibility_label(label)
        .offset(px(2.0))
        .popup_style(|style| {
            style
                .p_1()
                .rounded_selector()
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .shadow_md()
        })
        .item_class("rounded-md focus:bg-accent selected:font-medium")
        .render_item(|item: &SelectEntry| {
            view()
                .px_2()
                .py_1()
                .child(text(item.title.clone()).text_sm())
        })
        .trigger(
            button()
                .btn()
                .btn_secondary()
                .w_full()
                .text(move || titled(prefix, &value.get(), choices)),
        )
}

fn titled(
    prefix: &'static str,
    value: &str,
    choices: &'static [(&'static str, &'static str)],
) -> SharedString {
    SharedString::from(format!("{prefix}{}", title(value, choices)))
}

fn title(value: &str, choices: &'static [(&'static str, &'static str)]) -> SharedString {
    choices
        .iter()
        .find(|(choice, _)| *choice == value)
        .map(|(_, title)| SharedString::from(*title))
        .unwrap_or_else(|| SharedString::from(value.to_owned()))
}
