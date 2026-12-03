//! The health check between picking a project and signing in.

use nsh_core::prelude::*;
use nsh_base::button;

use crate::{
    api::Conn,
    components::{button::ButtonExt, layout::centered},
    state::{Route, session},
    theme::theme,
};

#[component]
pub fn Connect() -> impl IntoElement {
    let session = session();
    // Bumped by "Try again"; the check below runs once per value.
    let attempt = signal(0_u32);

    effect(move || {
        attempt.get();
        // Untracked: this effect writes the session, so it must not depend on it.
        let Some(project) = session.with_untracked(|state| state.project.clone()) else {
            session.update(|state| state.route = Route::Welcome);
            return;
        };
        session.update(|state| {
            state.busy = true;
            state.error = None;
        });
        spawn(async move {
            match Conn::new(&project.url).health().await {
                Ok(health) => session.update(|state| {
                    state.busy = false;
                    state.health = Some(health);
                    state.route = Route::Auth;
                }),
                Err(error) => session.update(|state| {
                    state.busy = false;
                    state.error = Some(error.to_string());
                }),
            }
        });
    });

    let name = session.with(|state| state.project.as_ref().map(|project| project.name.clone()).unwrap_or_default());
    let url = session.with(|state| state.project.as_ref().map(|project| project.url.clone()).unwrap_or_default());

    centered(
        view()
            .flex_col()
            .gap_4()
            .w_full()
            .max_w(px(420.0))
            .child(
                text(format!("Connecting to {name}"))
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(
                text(url)
                    .text_xs()
                    .text_color(move || theme().muted_foreground),
            )
            .child(when(
                move || session.with(|state| state.error.is_none()),
                || {
                    view()
                        .flex_col()
                        .gap_1()
                        .child(text("Checking the server…").text_sm())
                        .child(
                            text("Health check and backend version")
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                        )
                },
            ))
            .child(when(
                move || session.with(|state| state.error.is_some()),
                move || {
                    view()
                        .flex_col()
                        .gap_3()
                        .child(
                            text(session.with(|state| state.error.clone().unwrap_or_default()))
                                .text_sm()
                                .text_color(move || theme().error),
                        )
                        .child(
                            view()
                                .flex_row()
                                .gap_2()
                                .child(
                                    button()
                                        .btn()
                                        .btn_primary()
                                        .text("Try again")
                                        .on_press(move || attempt.update(|count| *count += 1)),
                                )
                                .child(
                                    button()
                                        .btn()
                                        .btn_secondary()
                                        .text("Choose another project")
                                        .on_press(move || {
                                            session.update(|state| state.route = Route::Welcome)
                                        }),
                                ),
                        )
                },
            )),
    )
}