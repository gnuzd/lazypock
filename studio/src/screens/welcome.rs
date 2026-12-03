//! Welcome: the projects this studio manages, and adding one.

use nsh_core::prelude::*;
use nsh_base::{button, input};

use crate::{
    components::{
        button::ButtonExt,
        input::InputExt,
        layout::{card, centered, labeled},
    },
    state::session,
    storage::{self, Project},
    theme::{theme, ThemeRounded},
};

#[component]
pub fn Welcome() -> impl IntoElement {
    let session = session();
    let draft_name = signal(String::new());
    let draft_url = signal(String::new());
    let problem = signal(Option::<String>::None);

    let add = move || {
        let name = draft_name.with(|draft| draft.trim().to_owned());
        let url = draft_url.with(|draft| draft.trim().to_owned());
        if name.is_empty() || url.is_empty() {
            problem.set(Some("A project needs a name and an admin URL.".into()));
            return;
        }
        let mut projects = session.with(|state| state.projects.clone());
        if projects.iter().any(|project| project.name == name) {
            problem.set(Some(format!("There is already a project named {name}.")));
            return;
        }
        projects.push(Project { name, url });
        match storage::save(&projects) {
            Ok(()) => {
                session.update(|state| state.projects = projects);
                draft_name.set(String::new());
                draft_url.set(String::new());
                problem.set(None);
            }
            Err(error) => problem.set(Some(error)),
        }
    };

    centered(
        view()
            .flex_col()
            .gap_5()
            .w_full()
            .max_w(px(460.0))
            .child(
                view()
                    .flex_col()
                    .gap_1()
                    .child(text("lazypock").text_lg().font_weight(FontWeight::SEMIBOLD))
                    .child(
                        text("The superuser console for your lazypock servers.")
                            .text_sm()
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                view()
                    .flex_col()
                    .p_2()
                    .rounded_box()
                    .bg(move || theme().base_100)
                    .border_1()
                    .border_color(move || theme().border)
                    .child(when(
                        move || session.with(|state| state.projects.is_empty()),
                        no_projects,
                    ))
                    .child(each(
                        move || session.with(|state| state.projects.clone()),
                        |project| project.name.clone(),
                        |project, _| project_row(project),
                    )),
            )
            .child(card(
                view()
                    .flex_col()
                    .gap_3()
                    .child(text("Add a project").text_sm().font_weight(FontWeight::SEMIBOLD))
                    .child(labeled(
                        "Name",
                        input()
                            .input_md()
                            .placeholder("Production")
                            .value(move || draft_name.get())
                            .on_change(move |text: &str| draft_name.set(text.to_owned())),
                    ))
                    .child(labeled(
                        "Admin URL",
                        input()
                            .input_md()
                            .placeholder("https://lazypock.example.com:7700")
                            .value(move || draft_url.get())
                            .on_change(move |text: &str| draft_url.set(text.to_owned())),
                    ))
                    .child(
                        text("Or type demo: to walk through the flow with a sample server.")
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(when(
                        move || problem.with(Option::is_some),
                        move || {
                            text(problem.with(|problem| problem.clone().unwrap_or_default()))
                                .text_xs()
                                .text_color(move || theme().error)
                        },
                    ))
                    .child(button().btn().btn_primary().text("Add project").on_press(add)),
            )),
    )
}

fn no_projects() -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .p_3()
        .child(text("No projects yet").text_sm())
        .child(
            text("Add a server's admin URL to manage it.")
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
}

fn project_row(project: ReadSignal<Project>) -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded_selector()
        .cursor(Cursor::Pointer)
        .hover(|style| style.bg(move || theme().base_200))
        .on_press(move || session.update(|state| state.connect_to(project.get())))
        .child(
            text(project.with(|project| project.name.clone()))
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(project.with(|project| project.url.clone()))
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
}