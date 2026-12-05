//! Welcome: the console window that lists the projects and adds new ones.

use nsh_base::{button, input};
use nsh_core::prelude::*;
use nsh_icon::icon;
use nsh_icon_lucide::Lucide;

use crate::{
    components::{button::ButtonExt, input::InputExt, layout::labeled, toast},
    state::{Session, session},
    storage::{self, Project},
    theme::{ThemeRounded, theme},
};

#[component]
pub fn Welcome() -> impl IntoElement {
    let session = session();
    let draft_name = signal(String::new());
    let draft_url = signal(String::new());
    let problem = signal(None::<String>);

    view()
        .flex_col()
        .flex_1()
        .w_full()
        .h_full()
        .child(
            view()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .p_6()
                .child(console(session, draft_name, draft_url, problem)),
        )
        .child(statusbar(session))
}

fn console(
    session: Signal<Session>,
    draft_name: Signal<String>,
    draft_url: Signal<String>,
    problem: Signal<Option<String>>,
) -> impl IntoElement {
    view()
        .flex()
        .w_full()
        .max_w(px(840.0))
        .h(px(470.0))
        .bg(move || theme().base_100)
        .rounded_box()
        .overflow_hidden()
        .border_1()
        .border_color(move || theme().border)
        .shadow_lg()
        .child(left_pane(session, draft_name, draft_url, problem))
        .child(right_pane(session, draft_name, draft_url))
}

fn left_pane(
    session: Signal<Session>,
    draft_name: Signal<String>,
    draft_url: Signal<String>,
    problem: Signal<Option<String>>,
) -> impl IntoElement {
    view()
        .flex_col()
        .flex_1()
        .gap_5()
        .p_6()
        .bg(move || theme().base_200)
        .border_r_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_col()
                .gap_1()
                .child(text("lazypock").text_2xl().font_weight(FontWeight::BOLD))
                .child(
                    text("The superuser console for your lazypock servers.")
                        .text_sm()
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(add_form(session, draft_name, draft_url, problem))
}

fn add_form(
    session: Signal<Session>,
    draft_name: Signal<String>,
    draft_url: Signal<String>,
    problem: Signal<Option<String>>,
) -> impl IntoElement {
    let add = move || add_project(session, draft_name, draft_url, problem);

    view()
        .flex_col()
        .gap_3()
        .child(
            text("Add a project")
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .uppercase()
                .text_color(move || theme().muted_foreground),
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
                .on_change(move |text: &str| draft_url.set(text.to_owned()))
                .on_submit(move |_: &str| add()),
        ))
        .child(when(
            move || problem.with(Option::is_some),
            move || {
                text(problem.with(|problem| problem.clone().unwrap_or_default()))
                    .text_xs()
                    .text_color(move || theme().error)
            },
        ))
        .child(
            button()
                .btn()
                .btn_primary()
                .w_full()
                .text("Add project")
                .on_press(add),
        )
}

fn right_pane(
    session: Signal<Session>,
    draft_name: Signal<String>,
    draft_url: Signal<String>,
) -> impl IntoElement {
    let search = signal(String::new());

    view()
        .flex_col()
        .flex_1()
        .p_6()
        .bg(move || theme().base_100)
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    text(move || format!("Recent servers ({})", matching(session, search).len()))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .uppercase()
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    view().w(px(185.0)).child(
                        input()
                            .input_sm()
                            .placeholder("Filter projects…")
                            .value(move || search.get())
                            .on_change(move |text: &str| search.set(text.to_owned())),
                    ),
                ),
        )
        .child(when(
            move || session.with(|state| state.projects.is_empty()),
            empty_state,
        ))
        .child(when(
            move || !session.with(|state| state.projects.is_empty()),
            move || {
                view()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .gap_1()
                    .pt_2()
                    .child(when(
                        move || matching(session, search).is_empty(),
                        move || {
                            text(move || format!("No projects match “{}”.", search.get()))
                                .text_sm()
                                .text_color(move || theme().muted_foreground)
                        },
                    ))
                    .child(scroll().flex_1().min_h(px(0.0)).child(each(
                        move || matching(session, search),
                        |project| project.url.clone(),
                        move |project, _| project_row(project, session),
                    )))
            },
        ))
}

fn empty_state() -> impl IntoElement {
    view()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .p_6()
        .rounded_box()
        .border_1()
        .border_dashed()
        .border_color(move || theme().border)
        .child(
            view()
                .flex()
                .items_center()
                .justify_center()
                .w(px(52.0))
                .h(px(52.0))
                .mb_2()
                .rounded_selector()
                .bg(move || theme().base_100)
                .border_1()
                .border_color(move || theme().border)
                .child(
                    icon(Lucide::Server)
                        .size(px(24.0))
                        .text_color(move || theme().primary),
                ),
        )
        .child(
            text("No projects yet")
                .text_base()
                .font_weight(FontWeight::BOLD),
        )
        .child(
            text("Add your first lazypock server on the left, or start from a preset.")
                .text_sm()
                .text_color(move || theme().muted_foreground),
        )
}

fn project_row(project: ReadSignal<Project>, session: Signal<Session>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2()
        .px_3()
        .py_2()
        .rounded_selector()
        .hover(|style| style.bg(move || theme().base_200))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    view()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(32.0))
                        .h(px(32.0))
                        .flex_shrink_0()
                        .rounded_field()
                        .bg(move || theme().primary.opacity(0.12))
                        .border_1()
                        .border_color(move || theme().primary.opacity(0.25))
                        .child(
                            text(project.with(|project| {
                                project
                                    .name
                                    .chars()
                                    .next()
                                    .unwrap_or('?')
                                    .to_uppercase()
                                    .to_string()
                            }))
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(move || theme().primary),
                        ),
                )
                .child(
                    view()
                        .flex_col()
                        .gap_1()
                        .min_w(px(0.0))
                        .child(
                            text(project.with(|project| project.name.clone()))
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        )
                        .child(
                            text(project.with(|project| project.url.clone()))
                                .text_xs()
                                .text_color(move || theme().muted_foreground)
                                .truncate(),
                        ),
                ),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .flex_shrink_0()
                .child(
                    button()
                        .btn()
                        .btn_secondary()
                        .btn_sm()
                        .text("Open")
                        .on_press(move || open_project(session, project.get())),
                )
                .child(
                    button()
                        .btn()
                        .btn_ghost()
                        .h(px(26.0))
                        .px_2()
                        .accessibility_label("Remove project")
                        .child(
                            icon(Lucide::X)
                                .size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .on_press(move || remove_project(session, project.get())),
                ),
        )
}

fn statusbar(session: Signal<Session>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .h(px(26.0))
        .px_4()
        .bg(move || theme().base_200)
        .border_t_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(view().w(px(7.0)).h(px(7.0)).rounded_full().bg(move || {
                    if session.with(|state| state.projects.is_empty()) {
                        theme().muted_foreground
                    } else {
                        theme().success
                    }
                }))
                .child(
                    text(move || {
                        if session.with(|state| state.projects.is_empty()) {
                            "No projects yet — ready for initial setup".to_owned()
                        } else {
                            "Ready — workspace active".to_owned()
                        }
                    })
                    .text_xs()
                    .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            text(move || {
                let count = session.with(|state| state.projects.len());
                if count == 1 {
                    "1 project".to_owned()
                } else {
                    format!("{count} projects")
                }
            })
            .text_xs()
            .text_color(move || theme().muted_foreground),
        )
}

fn matching(session: Signal<Session>, search: Signal<String>) -> Vec<Project> {
    let query = search.get().trim().to_lowercase();
    session.with(|state| {
        state
            .projects
            .iter()
            .filter(|project| {
                query.is_empty()
                    || project.name.to_lowercase().contains(&query)
                    || project.url.to_lowercase().contains(&query)
            })
            .cloned()
            .collect()
    })
}

fn add_project(
    session: Signal<Session>,
    draft_name: Signal<String>,
    draft_url: Signal<String>,
    problem: Signal<Option<String>>,
) {
    problem.set(None);
    let name = draft_name.get().trim().to_owned();
    let mut url = draft_url.get().trim().to_owned();

    if name.is_empty() {
        problem.set(Some("Give the project a name.".to_owned()));
        return;
    }

    if url.is_empty() {
        problem.set(Some("Give the server an admin URL.".to_owned()));
        return;
    }

    if url != "demo:" && !url.starts_with("http://") && !url.starts_with("https://") {
        url = format!("https://{url}");
    }

    let mut projects = session.with(|state| state.projects.clone());
    if projects
        .iter()
        .any(|project| project.name.eq_ignore_ascii_case(&name))
    {
        problem.set(Some(format!("A project named {name} is already here.")));
        return;
    }

    projects.push(Project {
        name: name.clone(),
        url,
    });

    if commit(session, projects) {
        draft_name.set(String::new());
        draft_url.set(String::new());
        toast::success(format!("{name} added"));
    }
}

fn open_project(session: Signal<Session>, project: Project) {
    session.update(|state| state.connect_to(project));
}

fn remove_project(session: Signal<Session>, project: Project) {
    let mut projects = session.with(|state| state.projects.clone());
    projects.retain(|saved| saved != &project);
    if commit(session, projects) {
        toast::success(format!("{} removed", project.name));
    }
}

fn commit(session: Signal<Session>, projects: Vec<Project>) -> bool {
    match storage::save(&projects) {
        Ok(()) => {
            session.update(|state| state.projects = projects);
            true
        }
        Err(why) => {
            toast::failure("The project list was not saved.", why);
            false
        }
    }
}
