//! The workspace: navigation on the left, the selected section beside it.

use nsh_core::prelude::*;
use nsh_base::button;

use crate::{
    components::button::ButtonExt,
    screens::{collections::collections, logs::logs, settings::settings},
    state::{Route, Section, session},
    theme::{theme, ThemeRounded},
};

#[component]
pub fn Main() -> impl IntoElement {
    view().flex_row().flex_1().child(sidebar()).child(content())
}

fn sidebar() -> impl IntoElement {
    let session = session();
    let version = session.with(|state| state.health.as_ref().map(|health| health.version.clone()).unwrap_or_default());

    view()
        .flex_col()
        .gap_1()
        .w(px(250.0))
        .h_full()
        .p_3()
        .bg(move || theme().base_200)
        .child(
            text("lazypock")
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .px_2()
                .py_2(),
        )
        .child(project_block())
        .child(view().h_2())
        .child(nav("Collections", Section::Collections))
        .child(nav("Logs", Section::Logs))
        .child(nav("Settings", Section::Settings))
        .child(view().flex_1())
        .child(
            text(format!("server {version}"))
                .text_xs()
                .px_2()
                .text_color(move || theme().muted_foreground),
        )
        .child(
            button()
                .btn()
                .btn_secondary()
                .text("Disconnect")
                .on_press(move || {
                    // The device key stays: connecting again needs no setup token.
                    session.update(|state| {
                        state.token = None;
                        state.health = None;
                        state.error = None;
                        state.route = Route::Welcome;
                    })
                }),
        )
}

fn project_block() -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded_selector()
        .bg(move || theme().base_100)
        .child(
            text(session.with(|state| state.project.as_ref().map(|project| project.name.clone()).unwrap_or_default()))
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .truncate(),
        )
        .child(
            text(session.with(|state| state.project.as_ref().map(|project| project.url.clone()).unwrap_or_default()))
                .text_xs()
                .truncate()
                .text_color(move || theme().muted_foreground),
        )
}

fn nav(label: &'static str, section: Section) -> impl IntoElement {
    let session = session();
    let current = move || session.with(|state| state.section) == section;

    view()
        .h_8()
        .items_center()
        .px_2()
        .rounded_selector()
        .cursor(Cursor::Pointer)
        .bg(move || if current() { theme().base_300 } else { theme().base_200 })
        .hover(|style| style.bg(move || theme().base_300))
        .on_press(move || {
            session.update(|state| {
                state.section = section;
                state.error = None;
            })
        })
        .child(
            text(label)
                .text_sm()
                .text_color(move || if current() { theme().base_content } else { theme().muted_foreground }),
        )
}

fn content() -> impl IntoElement {
    let session = session();
    scroll().flex_1().child(
        view().flex_col().gap_1().p_6().w_full().child(
            when(move || session.with(|state| state.section) == Section::Collections, collections).otherwise(
                move || {
                    when(move || session.with(|state| state.section) == Section::Logs, logs).otherwise(settings)
                },
            ),
        ),
    )
}