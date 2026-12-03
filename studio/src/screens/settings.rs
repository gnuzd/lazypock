//! Settings: the project's address, its health, and the app's look.

use nsh_core::prelude::*;
use nsh_base::{button, input};

use crate::{
    api::Conn,
    components::{
        button::ButtonExt,
        input::InputExt,
        layout::{card, labeled, page_header},
        toast::{failure, success},
    },
    state::{Route, session},
    storage::{self, Project},
    theme::{Mode, names, theme, apply},
};

#[component]
pub fn Settings() -> impl IntoElement {
    let session = session();
    let name = signal(session.with(|state| state.project.as_ref().map(|project| project.name.clone()).unwrap_or_default()));
    let url = signal(session.with(|state| state.project.as_ref().map(|project| project.url.clone()).unwrap_or_default()));
    let problem = signal(Option::<String>::None);

    let save = move || {
        let name = name.with(|draft| draft.trim().to_owned());
        let url = url.with(|draft| draft.trim().to_owned());
        if name.is_empty() || url.is_empty() {
            problem.set(Some("A project needs a name and an admin URL.".into()));
            return;
        }
        let Some(previous) = session.with(|state| state.project.clone()) else {
            return;
        };
        let mut projects = session.with(|state| state.projects.clone());
        let Some(slot) = projects.iter_mut().find(|project| project.name == previous.name) else {
            return;
        };
        *slot = Project { name: name.clone(), url: url.clone() };
        // A new endpoint is a different server: check it and sign in again.
        let moved = url != previous.url;

        match storage::save(&projects) {
            Ok(()) => {
                session.update(|state| {
                    state.projects = projects;
                    state.project = Some(Project { name, url });
                    state.error = None;
                    if moved {
                        state.token = None;
                        state.health = None;
                        state.route = Route::Connect;
                    }
                });
                problem.set(None);
                success("Saved");
            }
            Err(error) => problem.set(Some(error)),
        }
    };

    let check = move || {
        let Some(project) = session.with(|state| state.project.clone()) else {
            return;
        };
        spawn(async move {
            match Conn::new(&project.url).health().await {
                Ok(health) => {
                    let version = health.version.clone();
                    session.update(|state| state.health = Some(health));
                    success(format!("Version {version}"));
                }
                Err(error) => failure("The health check failed", error.to_string()),
            }
        });
    };

    let next_theme = move || {
        let current = session.with(|state| state.theme_name().to_owned());
        let themes: Vec<&'static str> = names().collect();
        let at = themes.iter().position(|theme| *theme == current).unwrap_or(0);
        let next = themes[(at + 1) % themes.len()];
        if apply(next, Mode::System).is_ok() {
            session.update(|state| state.theme = next.to_owned());
        }
    };

    view()
        .flex_col()
        .gap_4()
        .child(page_header("Settings", "This project, the server it talks to, and how the app looks."))
        .child(card(
            view()
                .flex_col()
                .gap_3()
                .child(text("Project").text_sm().font_weight(FontWeight::SEMIBOLD))
                .child(labeled(
                    "Name",
                    input()
                        .input_md()
                        .value(move || name.get())
                        .on_change(move |text: &str| name.set(text.to_owned())),
                ))
                .child(labeled(
                    "Admin URL",
                    input()
                        .input_md()
                        .value(move || url.get())
                        .on_change(move |text: &str| url.set(text.to_owned())),
                ))
                .child(when(move || problem.with(Option::is_some), move || {
                    text(problem.with(|problem| problem.clone().unwrap_or_default()))
                        .text_xs()
                        .text_color(move || theme().error)
                }))
                .child(button().btn().btn_primary().text("Save").on_press(save)),
        ))
        .child(card(
            view()
                .flex_col()
                .gap_3()
                .child(text("Server").text_sm().font_weight(FontWeight::SEMIBOLD))
                .child(when(move || session.with(|state| state.health.is_some()), move || {
                    view()
                        .flex_col()
                        .gap_1()
                        .child(
                            text(session.with(|state| {
                                state.health.as_ref().map(|health| format!("Version {}", health.version)).unwrap_or_default()
                            }))
                            .text_sm(),
                        )
                        .child(
                            text(session.with(|state| {
                                state.health.as_ref().map(|health| health.message.clone()).unwrap_or_default()
                            }))
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                        )
                }))
                .child(
                    button()
                        .btn()
                        .btn_secondary()
                        .text("Check again")
                        .on_press(check),
                ),
        ))
        .child(card(
            view()
                .flex_col()
                .gap_3()
                .child(text("Appearance").text_sm().font_weight(FontWeight::SEMIBOLD))
                .child(labeled(
                    "Theme",
                    button()
                        .btn()
                        .btn_secondary()
                        .text(move || format!("Theme: {}", session.with(|state| state.theme_name().to_owned())))
                        .on_press(next_theme),
                )),
        ))
}