//! Settings: the project's address, its health, and the app's look.

use nsh_base::{button, input};
use nsh_core::file_dialog::{FileFilter, OpenDialog, SaveDialog};
use nsh_core::prelude::*;

use crate::{
    api::Conn,
    components::{
        button::ButtonExt,
        input::InputExt,
        layout::{card, labeled, page_header},
        toast::{failure, success},
    },
    device::{self, DeviceKey},
    state::{Route, SettingsPane, Step, save_device, session},
    storage::{self, Project},
    theme::{Mode, apply, names, theme},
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
                    Ok(Ok(())) => success("Key exported"),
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
                                success(format!("Imported the key for {name}"));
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

    let next_theme = move || {
        let current = session.with(|state| state.theme_name().to_owned());
        let themes: Vec<&'static str> = names().collect();
        let at = themes
            .iter()
            .position(|theme| *theme == current)
            .unwrap_or(0);
        let next = themes[(at + 1) % themes.len()];
        if apply(next, Mode::System).is_ok() {
            session.update(|state| state.theme = next.to_owned());
        }
    };

    let pane = move || session.with(|state| state.settings_pane);

    view()
        .flex_col()
        .gap_4()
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
        .child(when(
            move || pane() == SettingsPane::Appearance,
            move || appearance_pane(next_theme),
        ))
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
        .child(card(
            view()
                .flex_col()
                .gap_3()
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
                .child(when(
                    move || problem.with(Option::is_some),
                    move || {
                        text(problem.with(|problem| problem.clone().unwrap_or_default()))
                            .text_xs()
                            .text_color(move || theme().error)
                    },
                ))
                .child(button().btn().btn_primary().text("Save").on_press(save)),
        ))
}

fn server_pane(check: impl Fn() + Copy + 'static) -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_4()
        .child(page_header("Server", "The server this project talks to."))
        .child(card(
            view()
                .flex_col()
                .gap_3()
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
                                state.health.as_ref().map(|health| if health.configured {
                                    "This server has a device enrolled.".to_owned()
                                } else {
                                    "This server has no device yet: it prints a setup token when it starts."
                                        .to_owned()
                                }).unwrap_or_default()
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
}

fn device_pane(
    export_key: impl Fn() + Copy + 'static,
    import_key: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_4()
        .child(page_header("This device", "The key this device signs in with."))
        .child(card(
            view()
                .flex_col()
                .gap_3()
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
                        .child(button().btn().btn_secondary().text("Export key…").on_press(export_key))
                        .child(button().btn().btn_secondary().text("Import key…").on_press(import_key)),
                ),
        ))
}

fn appearance_pane(next_theme: impl Fn() + Copy + 'static) -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_4()
        .child(page_header("Appearance", "How the app looks."))
        .child(card(
            view().flex_col().gap_3().child(labeled(
                "Theme",
                button()
                    .btn()
                    .btn_secondary()
                    .text(move || {
                        format!(
                            "Theme: {}",
                            session.with(|state| state.theme_name().to_owned())
                        )
                    })
                    .on_press(next_theme),
            )),
        ))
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

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}
