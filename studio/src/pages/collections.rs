//! Collections: the schemas the connected server serves.

use nsh_base::button;
use nsh_core::prelude::*;

use crate::{
    api::{
        ApiError,
        types::{Collection, CollectionList, Field},
    },
    components::{
        button::ButtonExt,
        layout::{muted, page_header},
    },
    state::{reauthenticate, session},
    theme::{ThemeRounded, theme},
};

/// The list the whole Collections section reads: the rail's submenu and the
/// page beside it.
pub type CollectionListResource = Resource<CollectionList, ApiError>;

/// Fetches the collection list once, for the submenu and the page to share.
pub fn collection_list() -> CollectionListResource {
    let session = session();
    resource(
        move || session.with(|state| state.conn()),
        move |conn, _info| async move {
            let result = conn.collections().await;
            if let Err(error) = &result {
                // A session the server has forgotten signs in again and comes back.
                reauthenticate(session, error);
            }
            result
        },
    )
}

/// The collection the submenu has chosen, or the first one when none is.
pub fn chosen(list: CollectionListResource) -> Option<Collection> {
    let all = list.get()?;
    let name = session().with(|state| state.collection.clone());
    pick(&all.items, name.as_deref())
}

/// The submenu's rule: the named collection while the server still serves it,
/// otherwise the first one.
fn pick(all: &[Collection], name: Option<&str>) -> Option<Collection> {
    match name {
        Some(name) => all
            .iter()
            .find(|collection| collection.name == name)
            .cloned(),
        None => all.first().cloned(),
    }
}

/// The Collections section: the schema of the collection the submenu names.
pub fn collections(list: CollectionListResource) -> impl IntoElement {
    let current = move || chosen(list);

    view()
        .flex_col()
        .gap_4()
        .child(when(
            move || list.loading() && list.get().is_none(),
            || muted("Loading…"),
        ))
        .child(when(
            move || list.error().is_some(),
            move || {
                view()
                    .flex_col()
                    .gap_2()
                    .child(
                        text(
                            list.error()
                                .map(|error| error.to_string())
                                .unwrap_or_default(),
                        )
                        .text_sm()
                        .text_color(move || theme().error),
                    )
                    .child(
                        button()
                            .btn()
                            .btn_secondary()
                            .text("Try again")
                            .on_press(move || list.refetch()),
                    )
            },
        ))
        .child(when(
            move || list.get().is_some_and(|all| all.items.is_empty()),
            || muted("No collections yet."),
        ))
        .child(when(
            move || current().is_some(),
            move || {
                view()
                    .flex_col()
                    .gap_4()
                    .child(page_header(
                        move || {
                            current()
                                .map(|collection| collection.name)
                                .unwrap_or_default()
                        },
                        move || {
                            current()
                                .map(|collection| format!("{} fields", collection.fields.len()))
                                .unwrap_or_default()
                        },
                    ))
                    .child(when(
                        move || current().is_some_and(|collection| collection.fields.is_empty()),
                        || muted("This collection has no fields yet."),
                    ))
                    .child(each(
                        move || {
                            current()
                                .map(|collection| collection.fields)
                                .unwrap_or_default()
                        },
                        |field| field.name.clone(),
                        |field, _| field_row(field),
                    ))
            },
        ))
}

fn field_row(field: ReadSignal<Field>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_selector()
        .bg(move || theme().base_100)
        .border_1()
        .border_color(move || theme().border)
        .child(
            text(field.with(|field| field.name.clone()))
                .text_sm()
                .flex_1()
                .truncate(),
        )
        .child(
            text(field.with(|field| field.ty.clone()))
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text(field.with(|field| {
                if field.system {
                    "built in".to_owned()
                } else if field.required {
                    "required".to_owned()
                } else {
                    "optional".to_owned()
                }
            }))
            .text_xs()
            .text_color(move || theme().muted_foreground),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_collection_stands_in_for_no_choice() {
        let all = vec![collection("users"), collection("orders")];
        assert_eq!(
            pick(&all, None).map(|collection| collection.name),
            Some("users".to_owned())
        );
        assert_eq!(
            pick(&all, Some("orders")).map(|collection| collection.name),
            Some("orders".to_owned())
        );
        assert!(
            pick(&all, Some("gone")).is_none(),
            "a name the server dropped selects nothing, not the first"
        );
    }

    fn collection(name: &str) -> Collection {
        Collection {
            name: name.to_owned(),
            fields: vec![Field {
                name: "id".to_owned(),
                ty: "text".to_owned(),
                required: true,
                system: true,
            }],
        }
    }
}
