//! The workspace: an icon rail, the selected section's submenu, the page.

use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_icon::icon;
use nsh_icon_lucide::Lucide;
use nsh_longbridge::{ButtonVariant, button};

use crate::{
    pages::{
        collections::{CollectionListResource, chosen, collection_list, collections},
        logs::logs,
        settings::settings,
    },
    state::{Route, Section, SettingsPane, session},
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
        .gap_1()
        .w(px(56.0))
        .h_full()
        .py_3()
        .bg(move || theme().muted)
        .border_r_1()
        .border_color(move || theme().border)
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

fn rail_item(glyph: nsh_icon::Icon, label: &'static str, section: Section) -> impl IntoElement {
    let session = session();
    button()
        .variant(ButtonVariant::Ghost)
        .icon_only(true)
        .selected(move || session.with(|state| state.section) == section)
        .accessibility_label(label)
        .child(icon(glyph).size(px(18.0)))
        .on_press(move |_: &_| {
            session.update(|state| {
                state.section = section;
                state.error = None;
            })
        })
}

fn disconnect() -> impl IntoElement {
    let session = session();
    button()
        .variant(ButtonVariant::Ghost)
        .icon_only(true)
        .accessibility_label("Disconnect")
        .child(icon(Lucide::Power).size(px(18.0)))
        .on_press(move |_: &_| {
            // The device key stays: connecting again needs no setup token.
            session.update(|state| {
                state.token = None;
                state.health = None;
                state.error = None;
                state.route = Route::Welcome;
            })
        })
}

/// The panel beside the rail: what is in the section the rail has chosen.
fn submenu(list: CollectionListResource) -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_4()
        .w(px(232.0))
        .h_full()
        .p_3()
        .border_r_1()
        .border_color(move || theme().border)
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

fn menu_title(label: &'static str) -> impl IntoElement {
    text(label)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .uppercase()
        .px_2()
        .py_1()
        .text_color(move || theme().muted_foreground)
}

fn collections_menu(list: CollectionListResource) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .child(menu_title("Collections"))
        .child(when(
            move || list.get().is_some_and(|all| all.items.is_empty()),
            || {
                text("No collections yet.")
                    .text_sm()
                    .px_2()
                    .text_color(move || theme().muted_foreground)
            },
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
                menu_button(move || name.get(), current).on_press(move |_: &_| {
                    let name = name.get();
                    session.update(|state| {
                        state.collection = Some(name);
                        state.error = None;
                    });
                })
            },
        ))
}

fn menu_button(
    label: impl IntoReactive<SharedString>,
    current: impl Fn() -> bool + Copy + 'static,
) -> nsh_longbridge::ButtonElement {
    button()
        .variant(ButtonVariant::Ghost)
        .selected(current)
        .app_class(Some("w-full justify-start font-normal".into()))
        .child(text(label))
}

fn settings_menu() -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .child(menu_title("Settings"))
        .child(each(
            move || SettingsPane::ALL.to_vec(),
            |pane| *pane,
            |pane, _| {
                let session = session();
                let current =
                    move || session.with(|state| state.settings_pane) == pane.with(|pane| *pane);
                menu_button(move || pane.with(|pane| pane.label()).to_owned(), current).on_press(
                    move |_: &_| {
                        session.update(|state| state.settings_pane = pane.with(|pane| *pane))
                    },
                )
            },
        ))
}

fn project_block() -> impl IntoElement {
    let session = session();
    view()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded_md()
        .bg(move || theme().accent)
        .child(
            text(session.with(|state| {
                state
                    .project
                    .as_ref()
                    .map(|project| project.name.clone())
                    .unwrap_or_default()
            }))
            .text_sm()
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
