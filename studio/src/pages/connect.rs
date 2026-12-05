//! Connecting to a project: a health check, then this device's key either earns
//! a session or is enrolled with the setup token.

use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_longbridge::{
    AlertVariant, ButtonVariant, Size, alert, alert_description, alert_title, button, card,
    card_content, card_description, card_header, card_title, field, field_error, field_label,
    input, spinner,
};

use crate::{
    api::{Conn, types::SessionRequest, types::signed_message},
    device::DeviceKey,
    state::{Route, Session, Step, forget_device, now_secs, save_device, session},
};

#[component]
pub fn Connect() -> impl IntoElement {
    let session = session();
    // Bumped by "Try again"; the check below runs once per value.
    let attempt = signal(0_u32);
    let setup_token = signal(String::new());
    let device_name = signal(String::new());
    // A problem with what the user typed, shown in the form they typed it in.
    let problem = signal(Option::<String>::None);

    let busy = move || session.with(|state| state.busy);

    // Makes the key, enrols it with the one-time token, then signs in with it.
    let connect = move || {
        if busy() {
            return;
        }
        let entered = setup_token.get();
        let wanted = device_name.get();
        if entered.trim().is_empty() {
            problem.set(Some(
                "Paste the setup token the server printed at its first start.".to_owned(),
            ));
            return;
        }
        if wanted.trim().is_empty() {
            problem.set(Some(
                "Give this device a name, so the server can tell its devices apart.".to_owned(),
            ));
            return;
        }
        let Some(project) = session.with_untracked(|state| state.project.clone()) else {
            return;
        };
        let url = project.url.trim().to_owned();
        let wanted = wanted.trim().to_owned();
        problem.set(None);
        session.update(|state| {
            state.busy = true;
            state.error = None;
        });

        // A refusal here is about what the user typed, so it belongs in the form.
        let refused = move |message: String| {
            session.update(|state| state.busy = false);
            problem.set(Some(message));
        };

        spawn(async move {
            let key = DeviceKey::generate(&wanted);
            let conn = Conn::new(&url);
            let device = match conn.enroll(entered.trim(), &key.public_key, &wanted).await {
                Ok(device) => device,
                Err(error) => {
                    refused(error.to_string());
                    return;
                }
            };
            // The server's id is what a nonce is later asked for by name.
            let key = key.enrolled(device.device_id);
            if let Err(why) = save_device(&key) {
                refused(why);
                return;
            }
            session.update(|state| state.device = Some(key.clone()));
            session.update(|state| state.step = Step::Signing);
            sign_in(session, conn, url, key).await;
        });
    };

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
        let url = project.url.trim().to_owned();
        let key = session.with_untracked(|state| state.device.clone());
        spawn(async move {
            let conn = Conn::new(&url);
            let health = match conn.health().await {
                Ok(health) => health,
                Err(error) => {
                    stop(session, error.to_string());
                    return;
                }
            };
            session.update(|state| state.health = Some(health));
            match key {
                // A key this server has seen before signs in with no help.
                Some(key) if key.is_enrolled() => {
                    session.update(|state| state.step = Step::Signing);
                    sign_in(session, conn, url, key).await;
                }
                // A new device needs the one-time token.
                _ => {
                    session.update(|state| {
                        state.step = Step::Enroll;
                        state.busy = false;
                    });
                }
            }
        });
    });

    let name = session.with(|state| {
        state
            .project
            .as_ref()
            .map(|project| project.name.clone())
            .unwrap_or_default()
    });
    let url = session.with(|state| {
        state
            .project
            .as_ref()
            .map(|project| project.url.clone())
            .unwrap_or_default()
    });

    view()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            card()
                .w_full()
                .max_w(px(440.0))
                .child(
                    card_header()
                        .child(card_title().child(format!("Connecting to {name}")))
                        .child(card_description().child(url)),
                )
                .child(card_content().child(
                    view().w_full().child(
                        when(
                            move || session.with(|state| state.error.is_some()),
                            move || {
                                let message =
                                    session.with(|state| state.error.clone().unwrap_or_default());
                                // The one failure the user can do something about.
                                let clock = message.contains("server clock");
                                view()
                                    .flex_col()
                                    .gap_3()
                                    .child(
                                        alert()
                                            .variant(AlertVariant::Destructive)
                                            .child(alert_title().child("Could not connect"))
                                            .child(
                                                alert_description().child(message.clone()),
                                            ),
                                    )
                                    .child(when(move || clock, || {
                                        text("This computer's clock and the server's disagree. Set the clock, then try again.")
                                            .text_xs()
                                            .text_color(move || theme().muted_foreground)
                                    }))
                                    .child(
                                        view()
                                            .flex_row()
                                            .gap_2()
                                            .child(
                                                button()
                                                    .child("Try again")
                                                    .on_press(move |_: &_| {
                                                        attempt.update(|count| *count += 1)
                                                    }),
                                            )
                                            .child(
                                                button()
                                                    .variant(ButtonVariant::Outline)
                                                    .child("Choose another project")
                                                    .on_press(move |_: &_| {
                                                        session.update(|state| {
                                                            state.route = Route::Welcome
                                                        })
                                                    }),
                                            ),
                                    )
                            },
                        )
                        .otherwise(move || {
                            when(
                                move || session.with(|state| state.step) == Step::Signing,
                                || progress("Signing in…", "The device key is being presented"),
                            )
                            .otherwise(move || {
                                when(
                                    move || session.with(|state| state.step) == Step::Enroll,
                                    move || {
                                        view()
                                            .flex_col()
                                            .gap_4()
                                            .child(
                                                text("This device is new here")
                                                    .text_sm()
                                                    .font_weight(FontWeight::SEMIBOLD),
                                            )
                                            .child(
                                                text("The server printed a setup token when it first started. It works once, and the key this device generates replaces it.")
                                                    .text_xs()
                                                    .text_color(move || theme().muted_foreground),
                                            )
                                            .child(
                                                field()
                                                    .child(field_label().child("Setup token"))
                                                    .child(
                                                        input()
                                                            .placeholder("Paste the token")
                                                            .value(move || {
                                                                Some(SharedString::from(
                                                                    setup_token.get(),
                                                                ))
                                                            })
                                                            .accessibility_label("Setup token")
                                                            .on_change(move |text: &String| {
                                                                setup_token.set(text.to_owned())
                                                            }),
                                                    ),
                                            )
                                            .child(
                                                field()
                                                    .child(field_label().child("Device name"))
                                                    .child(
                                                        input()
                                                            .placeholder("This computer")
                                                            .value(move || {
                                                                Some(SharedString::from(
                                                                    device_name.get(),
                                                                ))
                                                            })
                                                            .accessibility_label("Device name")
                                                            .on_change(move |text: &String| {
                                                                device_name.set(text.to_owned())
                                                            })
                                                            .on_submit(move |_: &String| connect()),
                                                    )
                                                    .child(when(
                                                        move || problem.with(Option::is_some),
                                                        move || {
                                                            field_error().child(problem.with(
                                                                |problem| {
                                                                    problem.clone().unwrap_or_default()
                                                                },
                                                            ))
                                                        },
                                                    )),
                                            )
                                            .child(
                                                view()
                                                    .flex_row()
                                                    .gap_2()
                                                    .child(
                                                        button()
                                                            .variant(ButtonVariant::Outline)
                                                            .child("Back")
                                                            .on_press(move |_: &_| {
                                                                session.update(|state| {
                                                                    state.route = Route::Welcome
                                                                })
                                                            }),
                                                    )
                                                    .child(
                                                        button()
                                                            .loading(busy)
                                                            .disabled(move || {
                                                                setup_token.get().trim().is_empty()
                                                                    || device_name
                                                                        .get()
                                                                        .trim()
                                                                        .is_empty()
                                                            })
                                                            .child("Connect")
                                                            .on_press(move |_: &_| connect()),
                                                    ),
                                            )
                                    },
                                )
                                .otherwise(|| {
                                    progress("Checking the server…", "Health check and backend version")
                                })
                            })
                        }),
                    ),
                )),
        )
}

fn progress(title: &'static str, subtitle: &'static str) -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(spinner().size(Size::Sm))
                .child(text(title).text_sm()),
        )
        .child(
            text(subtitle)
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
}

/// Signs in with a device key: a nonce, a signature over it together with the
/// url and the time, then the session the server answers with.
async fn sign_in(session: Signal<Session>, conn: Conn, url: String, key: DeviceKey) {
    let nonce = match conn.nonce(&key.device_id).await {
        Ok(nonce) => nonce,
        // A server that was reset knows nothing of this key, and asking again
        // never will. Drop it and let the user enrol afresh.
        Err(error) if error.to_string().contains("unknown device") => {
            forget_device();
            session.update(|state| {
                state.device = None;
                state.step = Step::Enroll;
                state.busy = false;
                state.error = Some(
                    "This server does not know this device any more. Press Try again and paste a fresh setup token."
                        .to_owned(),
                );
            });
            return;
        }
        Err(error) => {
            stop(session, error.to_string());
            return;
        }
    };

    let timestamp = now_secs();
    let signature = match key.sign(&signed_message(&nonce.nonce, &url, timestamp)) {
        Ok(signature) => signature,
        Err(why) => {
            stop(session, why);
            return;
        }
    };
    let request = SessionRequest {
        device_id: key.device_id.clone(),
        nonce: nonce.nonce,
        url,
        timestamp,
        signature,
    };
    match conn.session(&request).await {
        Ok(token) => session.update(|state| {
            state.token = Some(token.token);
            state.busy = false;
            state.route = Route::Main;
        }),
        Err(error) => stop(session, error.to_string()),
    }
}

/// Ends an attempt, with `message` where the user is standing.
fn stop(session: Signal<Session>, message: String) {
    session.update(|state| {
        state.busy = false;
        state.error = Some(message);
    });
}
