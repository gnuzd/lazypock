//! Welcome: the console window that lists the projects and adds new ones.

use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_icon::icon;
use nsh_icon_lucide::Lucide;
use nsh_longbridge::{
    BadgeVariant, ButtonVariant, EmptyMediaVariant, Size, ToastKind, avatar, badge, button, empty,
    empty_description, empty_header, empty_media, empty_title, field, field_error, field_label,
    input, toast,
};

use crate::{
    state::{Session, session},
    storage::{self, Project},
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
        .max_w(px(860.0))
        .h(px(480.0))
        .bg(move || theme().background)
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(move || theme().border)
        .shadow_lg()
        .child(left_pane(session, draft_name, draft_url, problem))
        .child(right_pane(session))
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
        .gap_6()
        .p_6()
        .bg(move || theme().muted)
        .child(
            view()
                .flex_col()
                .gap_2()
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
        .gap_4()
        .child(
            text("Add a project")
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            field().child(field_label().child("Name")).child(
                input()
                    .placeholder("Production")
                    .value(move || Some(SharedString::from(draft_name.get())))
                    .accessibility_label("Project name")
                    .on_change(move |text: &String| draft_name.set(text.to_owned())),
            ),
        )
        .child(
            field()
                .child(field_label().child("Admin URL"))
                .child(
                    input()
                        .placeholder("https://lazypock.example.com:7700")
                        .value(move || Some(SharedString::from(draft_url.get())))
                        .accessibility_label("Admin URL")
                        .on_change(move |text: &String| draft_url.set(text.to_owned()))
                        .on_submit(move |_: &String| add()),
                )
                .child(when(
                    move || problem.with(Option::is_some),
                    move || {
                        field_error()
                            .child(problem.with(|problem| problem.clone().unwrap_or_default()))
                    },
                )),
        )
        .child(
            button()
                .w_full()
                .child("Add project")
                .on_press(move |_: &_| add()),
        )
}

fn right_pane(session: Signal<Session>) -> impl IntoElement {
    let search = signal(String::new());

    view()
        .flex_col()
        .flex_1()
        .p_6()
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    text("Recent servers")
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    view().flex_row().items_center().gap_2().child(
                        badge()
                            .variant(BadgeVariant::Secondary)
                            .child(text(move || matching(session, search).len().to_string())),
                    ),
                ),
        )
        .child(
            field().child(
                input()
                    .size(Size::Sm)
                    .placeholder("Filter projects…")
                    .value(move || Some(SharedString::from(search.get())))
                    .accessibility_label("Filter projects")
                    .on_change(move |text: &String| search.set(text.to_owned())),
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
        .flex_1()
        .rounded_lg()
        .border_1()
        .border_dashed()
        .border_color(move || theme().border)
        .child(
            empty()
                .child(
                    empty_header()
                        .child(
                            empty_media().variant(EmptyMediaVariant::Icon).child(
                                icon(Lucide::Server)
                                    .size(px(22.0))
                                    .text_color(move || theme().muted_foreground),
                            ),
                        )
                        .child(empty_title().child("No projects yet"))
                        .child(
                            empty_description().child(
                                "Add your first lazypock server on the left to get started.",
                            ),
                        ),
                )
                .child(
                    text("Tip: type demo: as the URL to walk through the flow.")
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
                ),
        )
}

fn project_row(project: ReadSignal<Project>, session: Signal<Session>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_md()
        .hover(|style| style.bg(move || theme().accent))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    avatar()
                        .name(project.with(|project| project.name.clone()))
                        .size(Size::Sm),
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
                        .variant(ButtonVariant::Outline)
                        .size(Size::Sm)
                        .child("Open")
                        .on_press(move |_: &_| open_project(session, project.get())),
                )
                .child(
                    button()
                        .variant(ButtonVariant::Ghost)
                        .size(Size::Sm)
                        .icon_only(true)
                        .accessibility_label("Remove project")
                        .child(
                            icon(Lucide::X)
                                .size(px(14.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .on_press(move |_: &_| remove_project(session, project.get())),
                ),
        )
}

fn statusbar(session: Signal<Session>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .h(px(28.0))
        .px_4()
        .bg(move || theme().muted)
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
                        theme().primary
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
        toast(format!("{name} added"))
            .kind(ToastKind::Success)
            .show();
    }
}

fn open_project(session: Signal<Session>, project: Project) {
    session.update(|state| state.connect_to(project));
}

fn remove_project(session: Signal<Session>, project: Project) {
    let mut projects = session.with(|state| state.projects.clone());
    projects.retain(|saved| saved != &project);
    if commit(session, projects) {
        toast(format!("{} removed", project.name))
            .kind(ToastKind::Success)
            .show();
    }
}

fn commit(session: Signal<Session>, projects: Vec<Project>) -> bool {
    match storage::save(&projects) {
        Ok(()) => {
            session.update(|state| state.projects = projects);
            true
        }
        Err(why) => {
            toast("The project list was not saved.")
                .description(why)
                .kind(ToastKind::Error)
                .show();
            false
        }
    }
}
