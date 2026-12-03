//! Sign in to the project, or create its first superuser.

use nsh_core::prelude::*;
use nsh_base::{button, input};

use crate::{
    api::Conn,
    components::{
        button::ButtonExt,
        input::InputExt,
        layout::{card, centered, labeled},
    },
    state::{Route, Session, session},
    theme::theme,
};

#[component]
pub fn Auth() -> impl IntoElement {
    let session = session();
    let email = signal(String::new());
    let password = signal(String::new());
    let problem = signal(Option::<String>::None);

    // The health check said whether the server still needs its first user.
    let setup = session.with(|state| state.health.as_ref().map(|health| !health.has_superuser).unwrap_or(false));
    let project = session.with(|state| state.project.as_ref().map(|project| project.name.clone()).unwrap_or_default());
    let version = session.with(|state| state.health.as_ref().map(|health| health.version.clone()).unwrap_or_default());
    let message = session.with(|state| state.health.as_ref().map(|health| health.message.clone()).unwrap_or_default());

    let submit = move || enter(session, email, password, problem, setup);

    centered(
        view()
            .flex_col()
            .gap_4()
            .w_full()
            .max_w(px(400.0))
            .child(
                view()
                    .flex_col()
                    .gap_1()
                    .child(
                        text(if setup { "Create the superuser" } else { "Sign in" })
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        text(format!("{project} · server {version} · {message}"))
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(card(
                view()
                    .flex_col()
                    .gap_3()
                    .child(labeled(
                        "Email",
                        input()
                            .input_md()
                            .placeholder("you@example.com")
                            .value(move || email.get())
                            .on_change(move |text: &str| email.set(text.to_owned())),
                    ))
                    .child(labeled(
                        "Password",
                        input()
                            .input_md()
                            .masked(true)
                            .placeholder("At least 12 characters")
                            .value(move || password.get())
                            .on_change(move |text: &str| password.set(text.to_owned()))
                            .on_submit(move |_: &str| submit()),
                    ))
                    .child(when(move || problem.with(Option::is_some), move || {
                        text(problem.with(|problem| problem.clone().unwrap_or_default()))
                            .text_xs()
                            .text_color(move || theme().error)
                    }))
                    .child(
                        view()
                            .flex_row()
                            .gap_2()
                            .child(
                                button()
                                    .btn()
                                    .btn_primary()
                                    .text(move || {
                                        if session.with(|state| state.busy) {
                                            "Working…"
                                        } else if setup {
                                            "Create superuser"
                                        } else {
                                            "Sign in"
                                        }
                                    })
                                    .on_press(submit),
                            )
                            .child(
                                button()
                                    .btn()
                                    .btn_secondary()
                                    .text("Back")
                                    .on_press(move || session.update(|state| state.route = Route::Welcome)),
                            ),
                    ),
            )),
    )
}

fn enter(
    session: Signal<Session>,
    email: Signal<String>,
    password: Signal<String>,
    problem: Signal<Option<String>>,
    setup: bool,
) {
    if session.with(|state| state.busy) {
        return;
    }
    let email = email.with(|draft| draft.trim().to_owned());
    let password = password.with(String::clone);
    if email.is_empty() || password.is_empty() {
        problem.set(Some("Enter an email and a password.".into()));
        return;
    }
    let Some(project) = session.with(|state| state.project.clone()) else {
        return;
    };

    session.update(|state| {
        state.busy = true;
        state.error = None;
    });
    problem.set(None);

    spawn(async move {
        let conn = Conn::new(&project.url);
        let result = if setup {
            conn.setup_superuser(&email, &password).await
        } else {
            conn.sign_in(&email, &password).await
        };
        match result {
            Ok(token) => session.update(|state| {
                state.busy = false;
                state.token = Some(token.token);
                state.route = Route::Main;
            }),
            Err(error) => {
                session.update(|state| state.busy = false);
                problem.set(Some(error.to_string()));
            }
        }
    });
}