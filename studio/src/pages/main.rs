//! The workspace: an icon rail, the selected section's submenu, the page.

use nsh_base::button;
use nsh_core::prelude::*;
use nsh_icon::icon;
use nsh_icon_lucide::Lucide;

use crate::{
    components::{
        button::ButtonExt,
        layout::muted,
        nav::{menu_item, menu_title, rail_item, settings_menu},
    },
    pages::{
        collections::{CollectionListResource, chosen, collection_list, collections},
        logs::logs,
        settings::settings,
    },
    state::{Route, Section, session},
    theme::{ThemeRounded, theme},
};

#[component]
pub fn Main() -> impl IntoElement {
    let session = session();
    let list = collection_list();
    view()
        .flex_row()
        .flex_1()
        .child(rail())
        .child(when(
            move || session.with(|state| state.section) != Section::Logs,
            move || submenu(list),
        ))
        .child(content(list))
}

/// The icon-only rail: every section, and Disconnect.
fn rail() -> impl IntoElement {
    view()
        .flex_col()
        .items_center()
        .gap_2()
        .w(px(56.0))
        .h_full()
        .py_3()
        .bg(move || theme().base_200)
        .child(rail_item(
            Lucide::LayoutGrid,
            "Collections",
            Section::Collections,
        ))
        .child(rail_item(Lucide::ScrollText, "Logs", Section::Logs))
        .child(rail_item(Lucide::Settings, "Settings", Section::Settings))
        .child(view().flex_1())
        .child(disconnect())
}

fn disconnect() -> impl IntoElement {
    let session = session();
    button()
        .accessibility_label("Disconnect")
        .btn_ghost()
        .justify_center()
        .w_10()
        .h_10()
        .on_press(move || {
            // The device key stays: connecting again needs no setup token.
            session.update(|state| {
                state.token = None;
                state.health = None;
                state.error = None;
                state.route = Route::Welcome;
            })
        })
        .child(icon(Lucide::Power).size(px(20.0)))
}

/// The panel beside the rail: what is in the section the rail has chosen.
fn submenu(list: CollectionListResource) -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_3()
        .w(px(220.0))
        .h_full()
        .p_3()
        .bg(move || theme().base_100)
        .child(project_block())
        .child(when(
            move || session.with(|state| state.section) == Section::Collections,
            move || collections_menu(list),
        ))
        .child(when(
            move || session.with(|state| state.section) == Section::Settings,
            settings_menu,
        ))
}

fn collections_menu(list: CollectionListResource) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .child(menu_title("Collections"))
        .child(when(
            move || list.get().is_some_and(|all| all.items.is_empty()),
            || muted("No collections yet."),
        ))
        .child(each(
            move || {
                list.get()
                    .map(|all| {
                        all.items
                            .into_iter()
                            .map(|collection| collection.name)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            },
            |name| name.clone(),
            move |name, _| {
                let session = session();
                let current =
                    move || chosen(list).is_some_and(|collection| collection.name == name.get());
                let press = move || {
                    let name = name.get();
                    session.update(|state| {
                        state.collection = Some(name);
                        state.error = None;
                    });
                };
                menu_item(move || name.get(), current, press)
            },
        ))
}

fn project_block() -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded_selector()
        .bg(move || theme().base_200)
        .child(
            text(session.with(|state| {
                state
                    .project
                    .as_ref()
                    .map(|project| project.name.clone())
                    .unwrap_or_default()
            }))
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .truncate(),
        )
        .child(
            text(session.with(|state| {
                state
                    .project
                    .as_ref()
                    .map(|project| project.url.clone())
                    .unwrap_or_default()
            }))
            .text_xs()
            .truncate()
            .text_color(move || theme().muted_foreground),
        )
}

fn content(list: CollectionListResource) -> impl IntoElement {
    let session = session();
    scroll().flex_1().child(
        view()
            .flex_col()
            .gap_1()
            .p_6()
            .w_full()
            .child(when(
                move || session.with(|state| state.section) == Section::Collections,
                move || collections(list),
            ))
            .child(when(
                move || session.with(|state| state.section) == Section::Logs,
                logs,
            ))
            .child(when(
                move || session.with(|state| state.section) == Section::Settings,
                settings,
            )),
    )
}
