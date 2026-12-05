//! Settings: the project's address, its health, and this device's key.

use nsh_base::theme;
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;
use nsh_longbridge::{
    ButtonVariant, ToastKind, button, card, card_content, field, field_error, field_label, input,
    toast,
};

use crate::{
    api::Conn,
    device::{self, DeviceKey},
    state::{Route, SettingsPane, Step, save_device, session},
    storage::{self, Project},
};

#[component]
pub fn Settings() -> impl IntoElement {
    let session = session();
    let name = signal(session.with(|state| {
        state
            .project
            .as_ref()
            .map(|project| project.name.clone())
            .unwrap_or_default()
    }));
    let url = signal(session.with(|state| {
        state
            .project
            .as_ref()
            .map(|project| project.url.clone())
            .unwrap_or_default()
    }));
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
        let Some(slot) = projects
            .iter_mut()
            .find(|project| project.name == previous.name)
        else {
            return;
        };
        *slot = Project {
            name: name.clone(),
            url: url.clone(),
        };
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
                toast("Saved").kind(ToastKind::Success).show();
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
                    toast(format!("Version {version}"))
                        .kind(ToastKind::Success)
                        .show();
                }
                Err(error) => failure("The health check failed", error.to_string()),
            }
        });
    };

    // The key can be copied out and back in, so a device can move between
    // machines without the setup token being handled by hand.
    let export_key = move || {
        let Some(key) = session.with(|state| state.device.clone()) else {
            failure(
                "No key on this device",
                "Connect to a server first and it will make one.",
            );
            return;
        };
        spawn(async move {
            let dialog = SaveDialog::new()
                .file_name("lazypock-device.json")
                .title("Export this device's key")
                .button_label("Export")
                .filter(FileFilter::new(
                    "lazypock device key",
                    [device::FILE_EXTENSION],
                ));
            match pick_save_path(dialog).await {
                Ok(Some(path)) => match blocking(move || key.write(&path)).await {
                    Ok(Ok(())) => {
                        toast("Key exported").kind(ToastKind::Success).show();
                    }
                    Ok(Err(why)) => failure("The key could not be written", why),
                    Err(why) => failure("The key could not be written", why.to_string()),
                },
                Ok(None) => {}
                Err(why) => failure("This platform has no file chooser", why),
            }
        });
    };

    let import_key = move || {
        spawn(async move {
            let dialog = OpenDialog::files()
                .title("Import a device key")
                .filter(FileFilter::new(
                    "lazypock device key",
                    [device::FILE_EXTENSION],
                ));
            match pick_paths(dialog).await {
                Ok(Some(paths)) => {
                    let Some(path) = paths.into_iter().next() else {
                        return;
                    };
                    match blocking(move || std::fs::read_to_string(&path)).await {
                        Ok(Ok(text)) => match DeviceKey::from_json(&text) {
                            Ok(key) => {
                                let name = key.device_name.clone();
                                if let Err(why) = save_device(&key) {
                                    failure("The key could not be saved", why);
                                    return;
                                }
                                // Connect signs in with it, so a key that does not
                                // belong to this server fails where it can be seen.
                                session.update(|state| {
                                    state.device = Some(key);
                                    state.token = None;
                                    state.health = None;
                                    state.error = None;
                                    state.busy = true;
                                    state.step = Step::Checking;
                                    state.route = Route::Connect;
                                });
                                toast(format!("Imported the key for {name}"))
                                    .kind(ToastKind::Success)
                                    .show();
                            }
                            Err(why) => failure("That file is not a device key", why),
                        },
                        Ok(Err(why)) => failure("The file could not be read", why.to_string()),
                        Err(why) => failure("The file could not be read", why.to_string()),
                    }
                }
                Ok(None) => {}
                Err(why) => failure("This platform has no file chooser", why),
            }
        });
    };

    let pane = move || session.with(|state| state.settings_pane);

    view()
        .flex_col()
        .gap_5()
        .child(when(
            move || pane() == SettingsPane::Project,
            move || project_pane(name, url, problem, save),
        ))
        .child(when(
            move || pane() == SettingsPane::Server,
            move || server_pane(check),
        ))
        .child(when(
            move || pane() == SettingsPane::Device,
            move || device_pane(export_key, import_key),
        ))
}

fn page_header(title: &'static str, subtitle: &'static str) -> impl IntoElement {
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

fn project_pane(
    name: Signal<String>,
    url: Signal<String>,
    problem: Signal<Option<String>>,
    save: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_4()
        .child(page_header(
            "Project",
            "This project's name and where its server is.",
        ))
        .child(
            card().child(
                card_content().child(
                    view()
                        .flex_col()
                        .gap_4()
                        .child(
                            field().child(field_label().child("Name")).child(
                                input()
                                    .value(move || Some(SharedString::from(name.get())))
                                    .accessibility_label("Project name")
                                    .on_change(move |text: &String| name.set(text.to_owned())),
                            ),
                        )
                        .child(
                            field()
                                .child(field_label().child("Admin URL"))
                                .child(
                                    input()
                                        .value(move || Some(SharedString::from(url.get())))
                                        .accessibility_label("Admin URL")
                                        .on_change(move |text: &String| url.set(text.to_owned())),
                                )
                                .child(when(
                                    move || problem.with(Option::is_some),
                                    move || {
                                        field_error().child(
                                            problem.with(|problem| {
                                                problem.clone().unwrap_or_default()
                                            }),
                                        )
                                    },
                                )),
                        )
                        .child(button().child("Save").on_press(move |_: &_| save())),
                ),
            ),
        )
}

fn server_pane(check: impl Fn() + Copy + 'static) -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_4()
        .child(page_header("Server", "The server this project talks to."))
        .child(
            card().child(
                card_content()
                    .child(
                        view()
                            .flex_col()
                            .gap_1()
                            .child(
                                text(session.with(|state| {
                                    state
                                        .health
                                        .as_ref()
                                        .map(|health| format!("Version {}", health.version))
                                        .unwrap_or_else(|| "Not checked yet.".to_owned())
                                }))
                                .text_sm(),
                            )
                            .child(
                                text(session.with(|state| {
                                    state
                                        .health
                                        .as_ref()
                                        .map(|health| {
                                            if health.configured {
                                                "This server has a device enrolled.".to_owned()
                                            } else {
                                                "This server has no device yet: it prints a setup token when it starts."
                                                    .to_owned()
                                            }
                                        })
                                        .unwrap_or_default()
                                }))
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(
                        button()
                            .variant(ButtonVariant::Outline)
                            .child("Check again")
                            .on_press(move |_: &_| check()),
                    ),
            ),
        )
}

fn device_pane(
    export_key: impl Fn() + Copy + 'static,
    import_key: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_4()
        .child(page_header(
            "This device",
            "The key this device signs in with.",
        ))
        .child(
            card().child(
                card_content()
                    .child(device_line())
                    .child(
                        text("The server knows this device by its key, so there is no password. Keep a copy of the key to use this device on another machine.")
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(
                        view()
                            .flex_row()
                            .gap_2()
                            .child(
                                button()
                                    .variant(ButtonVariant::Outline)
                                    .child("Export key…")
                                    .on_press(move |_: &_| export_key()),
                            )
                            .child(
                                button()
                                    .variant(ButtonVariant::Outline)
                                    .child("Import key…")
                                    .on_press(move |_: &_| import_key()),
                            ),
                    ),
            ),
        )
}

fn device_line() -> impl IntoElement {
    let session = session();
    let line = session.with(|state| match &state.device {
        Some(key) if key.is_enrolled() => {
            format!(
                "{} · enrolled as {}",
                key.device_name,
                short_id(&key.device_id)
            )
        }
        Some(key) => format!("{} · not enrolled yet", key.device_name),
        None => "No key on this device yet. Connecting to a server makes one.".to_owned(),
    });
    text(line)
        .text_xs()
        .text_color(move || theme().muted_foreground)
}

fn failure(title: &'static str, description: impl Into<SharedString>) {
    toast(title)
        .description(description)
        .kind(ToastKind::Error)
        .show();
}

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}
