//! Logs: the requests this server handled, newest first.

use nsh_base::button;
use nsh_core::prelude::*;

use crate::{
    api::{
        ApiError,
        types::{Log, LogList},
    },
    components::{
        button::ButtonExt,
        layout::{muted, page_header},
    },
    state::{reauthenticate, session},
    theme::{ThemeRounded, theme},
};

const LEVELS: [(&str, Option<&str>); 4] = [
    ("All", None),
    ("Info", Some("info")),
    ("Warn", Some("warn")),
    ("Error", Some("error")),
];

#[component]
pub fn Logs() -> impl IntoElement {
    let session = session();
    let level = signal(Option::<&'static str>::None);
    let logs = resource(
        move || session.with(|state| state.conn()),
        move |conn, _info| async move {
            let result = conn.logs().await;
            if let Err(error) = &result {
                // A session the server has forgotten signs in again and comes back.
                reauthenticate(session, error);
            }
            result
        },
    );

    view()
        .flex_col()
        .gap_4()
        .child(page_header(
            "Logs",
            "Requests this server handled. Times are UTC.",
        ))
        .child(
            view()
                .flex_row()
                .gap_2()
                .child(chip(LEVELS[0].0, level, LEVELS[0].1))
                .child(chip(LEVELS[1].0, level, LEVELS[1].1))
                .child(chip(LEVELS[2].0, level, LEVELS[2].1))
                .child(chip(LEVELS[3].0, level, LEVELS[3].1)),
        )
        .child(when(
            move || logs.loading() && logs.get().is_none(),
            || muted("Loading…"),
        ))
        .child(when(
            move || logs.error().is_some(),
            move || {
                view()
                    .flex_col()
                    .gap_2()
                    .child(
                        text(
                            logs.error()
                                .map(|error| error.to_string())
                                .unwrap_or_default(),
                        )
                        .text_sm()
                        .text_color(move || theme().error),
                    )
                    .child(
                        button()
                            .btn()
                            .btn_secondary()
                            .text("Try again")
                            .on_press(move || logs.refetch()),
                    )
            },
        ))
        .child(each(
            move || visible(logs, level),
            |log| (log.at_ms, log.path.clone()),
            |log, _| log_row(log),
        ))
}

fn visible(logs: Resource<LogList, ApiError>, level: Signal<Option<&'static str>>) -> Vec<Log> {
    let filter = level.with(|level| *level);
    let mut logs = logs.get().map(|list| list.logs).unwrap_or_default();
    logs.retain(|log| filter.map_or(true, |level| log.level == level));
    logs
}

fn chip(
    label: &'static str,
    level: Signal<Option<&'static str>>,
    value: Option<&'static str>,
) -> impl IntoElement {
    let chosen = move || level.with(|level| *level) == value;
    view()
        .h_8()
        .items_center()
        .px_3()
        .rounded_field()
        .cursor(Cursor::Pointer)
        .bg(move || {
            if chosen() {
                theme().base_content
            } else {
                theme().base_100
            }
        })
        .border_1()
        .border_color(move || {
            if chosen() {
                theme().base_content
            } else {
                theme().border
            }
        })
        .on_press(move || level.set(value))
        .child(text(label).text_xs().text_color(move || {
            if chosen() {
                theme().base_100
            } else {
                theme().muted_foreground
            }
        }))
}

fn log_row(log: ReadSignal<Log>) -> impl IntoElement {
    let level = log.with(|log| log.level.clone());
    let status = log.with(|log| log.status);

    view()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_selector()
        .bg(move || theme().base_100)
        .border_1()
        .border_color(move || theme().border)
        .child(
            text(log.with(|log| clock(log.at_ms)))
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(level.clone())
                .text_xs()
                .uppercase()
                .text_color(level_color(&level)),
        )
        .child(
            text(log.with(|log| format!("{} {}", log.method, log.path)))
                .text_sm()
                .flex_1()
                .truncate(),
        )
        .child(
            text(status.to_string())
                .text_xs()
                .text_color(status_color(status)),
        )
        .child(
            text(log.with(|log| format!("{} ms", log.duration_ms)))
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
}

fn level_color(level: &str) -> AdaptiveColor {
    match level {
        "error" => theme().error,
        "warn" => theme().warning,
        "info" => theme().info,
        _ => theme().muted_foreground,
    }
}

fn status_color(status: u32) -> AdaptiveColor {
    match status {
        500.. => theme().error,
        400..500 => theme().warning,
        _ => theme().muted_foreground,
    }
}

/// `HH:MM:SS` in UTC, from Unix milliseconds.
fn clock(at_ms: u64) -> String {
    let seconds = at_ms / 1000;
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}
