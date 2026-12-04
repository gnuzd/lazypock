//! Welcome: the projects this studio manages — a list with one row per server,
//! and the form that adds one.

use nsh_core::prelude::*;
use nsh_base::{alert_dialog, button, input, menu, menu_item};

use crate::{
    components::{
        button::ButtonExt,
        input::InputExt,
        layout::{card, labeled},
        toast,
    },
    state::{Session, session},
    storage::{self, Project},
    theme::{theme, ThemeRounded},
};

/// The Name column: the header and every row share it, so they line up.
const NAME_COLUMN: f32 = 170.0;
/// The lane a row's menu sits in; the header keeps it clear.
const ACTION_LANE: f32 = 32.0;
/// How tall the list grows before it scrolls.
const LIST_HEIGHT: f32 = 240.0;
/// How wide the page is allowed to get.
const PAGE_WIDTH: f32 = 560.0;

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

    scroll().flex_1().child(
        view().flex_col().items_center().p_6().w_full().child(
            view()
                .flex_col()
                .gap_4()
                .w_full()
                .max_w(px(PAGE_WIDTH))
                .child(title())
                .child(projects_panel())
                .child(add_form(draft_name, draft_url, problem, add)),
        ),
    )
}

fn title() -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .child(text("lazypock").text_lg().font_weight(FontWeight::SEMIBOLD))
        .child(
            text("The superuser console for your lazypock servers.")
                .text_sm()
                .text_color(move || theme().muted_foreground),
        )
}

/// The projects as a table: one row each, the way a database client lists the
/// servers it can open.
fn projects_panel() -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .rounded_box()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().base_100)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .h_8()
                .px_4()
                .child(view().w(px(NAME_COLUMN)).child(column("Name")))
                .child(view().flex_1().min_w(px(0.0)).child(column("Admin URL")))
                .child(view().w(px(ACTION_LANE))),
        )
        .child(view().h(px(1.0)).w_full().bg(move || theme().border))
        .child(
            scroll().max_h(px(LIST_HEIGHT)).child(
                view()
                    .flex_col()
                    .p_1()
                    .child(when(
                        move || session.with(|state| state.projects.is_empty()),
                        no_projects,
                    ))
                    .child(each(
                        move || session.with(|state| state.projects.clone()),
                        |project| project.name.clone(),
                        |project, _| project_row(project),
                    )),
            ),
        )
}

fn column(label: &'static str) -> impl IntoElement {
    text(label)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().muted_foreground)
}

/// A project: the row itself opens it, its menu removes it. Both are `Button`s
/// (never a pressable `view`), so both are reachable by keyboard.
fn project_row(project: ReadSignal<Project>) -> impl IntoElement {
    let session = session();
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .child(open_button(project, session))
        .child(row_menu(project))
}

fn open_button(project: ReadSignal<Project>, session: Signal<Session>) -> impl IntoElement {
    button()
        .flex_1()
        .flex_row()
        .items_center()
        .gap_3()
        .py_2()
        .px_3()
        .rounded_field()
        .hover(|style| style.bg(move || theme().base_200))
        .active(|style| style.bg(move || theme().base_300).scale(0.97))
        .on_press(move || session.update(|state| state.connect_to(project.get())))
        .child(
            view().w(px(NAME_COLUMN)).child(
                text(project.with(|project| project.name.clone()))
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate(),
            ),
        )
        .child(view().flex_1().min_w(px(0.0)).child(
            text(project.with(|project| project.url.clone()))
                .text_xs()
                .truncate()
                .text_color(move || theme().muted_foreground),
        ))
}

fn row_menu(project: ReadSignal<Project>) -> impl IntoElement {
    menu()
        .offset(px(4.0))
        .popup_style(|style| {
            style
                .min_w(px(160.0))
                .p_1()
                .rounded_field()
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .shadow_lg()
        })
        .trigger(
            button()
                .btn()
                .btn_sm()
                .w(px(ACTION_LANE))
                .accessibility_label(move || {
                    Some(SharedString::from(format!(
                        "Actions for {}",
                        project.with(|project| project.name.clone())
                    )))
                })
                .text("⋯"),
        )
        .child(
            menu_item()
                .on_select(move || remove_project(project.get()))
                .px_3()
                .py_2()
                .rounded_field()
                .hover(|style| style.bg(move || theme().accent))
                .child(text("Remove…").text_sm()),
        )
}

/// Removing a project is the one irreversible step here, so it asks first.
fn remove_project(project: Project) {
    let session = session();
    let name = project.name.clone();
    let answer = alert_dialog()
        .title(format!("Remove {name}?"))
        .description("It is removed from this studio only; the server keeps running.")
        .cancel("cancel", "Cancel")
        .destructive("remove", "Remove")
        .show();
    spawn(async move {
        if !answer.await.is_ok_and(|answer| answer.action.as_deref() == Some("remove")) {
            return;
        }
        let mut projects = session.with(|state| state.projects.clone());
        projects.retain(|held| held.name != name);
        match storage::save(&projects) {
            Ok(()) => session.update(|state| {
                if state.project.as_ref().is_some_and(|held| held.name == name) {
                    state.project = None;
                }
                state.projects = projects;
            }),
            Err(error) => toast::failure("The project was not removed", error),
        }
    });
}

fn no_projects() -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .px_3()
        .py_3()
        .child(text("No projects yet").text_sm())
        .child(
            text("Add a server's admin URL below to manage it.")
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
}

fn add_form(
    draft_name: Signal<String>,
    draft_url: Signal<String>,
    problem: Signal<Option<String>>,
    add: impl Fn() + 'static,
) -> impl IntoElement {
    card(
        view()
            .flex_col()
            .gap_3()
            .child(
                text("Add a project")
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD),
            )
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
    )
}
