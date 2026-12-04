//! Collections: the schemas the connected server serves.

use nsh_core::prelude::*;
use nsh_base::button;

use crate::{
    api::types::Collection,
    components::{
        button::ButtonExt,
        layout::{muted, page_header},
    },
    state::{reauthenticate, session},
    theme::{theme, ThemeRounded},
};

#[component]
pub fn Collections() -> impl IntoElement {
    let session = session();
    let collections = resource(
        move || session.with(|state| state.conn()),
        move |conn, _info| async move {
            let result = conn.collections().await;
            if let Err(error) = &result {
                // A session the server has forgotten signs in again and comes back.
                reauthenticate(session, error);
            }
            result
        },
    );

    view()
        .flex_col()
        .gap_4()
        .child(page_header("Collections", "The schemas this server serves."))
        .child(when(
            move || collections.loading() && collections.get().is_none(),
            || muted("Loading…"),
        ))
        .child(when(move || collections.error().is_some(), move || {
            view()
                .flex_col()
                .gap_2()
                .child(
                    text(collections.error().map(|error| error.to_string()).unwrap_or_default())
                        .text_sm()
                        .text_color(move || theme().error),
                )
                .child(
                    button()
                        .btn()
                        .btn_secondary()
                        .text("Try again")
                        .on_press(move || collections.refetch()),
                )
        }))
        .child(when(
            move || collections.get().is_some_and(|list| list.collections.is_empty()),
            || muted("No collections yet."),
        ))
        .child(each(
            move || collections.get().map(|list| list.collections).unwrap_or_default(),
            |collection| collection.name.clone(),
            |collection, _| collection_row(collection),
        ))
}

fn collection_row(collection: ReadSignal<Collection>) -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .p_4()
        .rounded_box()
        .bg(move || theme().base_100)
        .border_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    text(collection.with(|collection| collection.name.clone()))
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text(collection.with(|collection| format!("{} fields", collection.fields.len())))
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            text(collection.with(fields_line))
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
}

fn fields_line(collection: &Collection) -> String {
    if collection.fields.is_empty() {
        return "No fields yet.".to_owned();
    }
    collection
        .fields
        .iter()
        .map(|field| format!("{}: {}", field.name, field.kind))
        .collect::<Vec<_>>()
        .join(" · ")
}