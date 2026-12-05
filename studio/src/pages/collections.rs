//! Collections: the schemas the connected server serves.

use nsh_base::{SheetEvent, button, input, sheet};
use nsh_core::prelude::*;
use nsh_icon::icon;
use nsh_icon_lucide::Lucide;

use crate::{
    api::{
        ApiError,
        types::{Collection, CollectionList, Field, NewCollection, NewField, NewRules},
    },
    components::{
        button::ButtonExt,
        input::{InputExt, check},
        layout::{labeled, muted, page_header},
        select::select_field,
        toast,
    },
    state::{reauthenticate, session},
    theme::{ThemeRounded, theme},
};

/// The collection types the server can create.
const COLLECTION_TYPES: &[(&str, &str)] = &[("base", "Base"), ("auth", "Auth")];

/// The field types the server can create.
const FIELD_TYPES: &[(&str, &str)] = &[
    ("text", "Text"),
    ("editor", "Editor"),
    ("email", "Email"),
    ("url", "URL"),
    ("number", "Number"),
    ("bool", "Bool"),
    ("date", "Date"),
    ("select", "Select"),
    ("json", "JSON"),
];

/// A field being written in the create drawer, before it is sent.
#[derive(Clone, PartialEq)]
struct DraftField {
    id: usize,
    name: Signal<String>,
    ty: Signal<String>,
    required: Signal<bool>,
    is_unique: Signal<bool>,
    expanded: Signal<bool>,
}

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

/// The Collections section: the schema of the collection the submenu names,
/// and the drawer that creates one.
pub fn collections(list: CollectionListResource) -> impl IntoElement {
    let session = session();
    let current = move || chosen(list);
    let open = signal(false);
    let name = signal(String::new());
    let ty = signal("base".to_owned());
    let tab = signal("fields".to_owned());
    let list_rule = signal(String::new());
    let view_rule = signal(String::new());
    let create_rule = signal(String::new());
    let update_rule = signal(String::new());
    let delete_rule = signal(String::new());
    let fields = signal(Vec::<DraftField>::new());
    let next_id = signal(0usize);
    let problem = signal(None::<String>);
    let busy = signal(false);

    let start = move || {
        name.set(String::new());
        ty.set("base".to_owned());
        tab.set("fields".to_owned());
        list_rule.set(String::new());
        view_rule.set(String::new());
        create_rule.set(String::new());
        update_rule.set(String::new());
        delete_rule.set(String::new());
        fields.set(Vec::new());
        problem.set(None);
        busy.set(false);
        open.set(true);
    };
    let add_field = move || {
        let id = next_id.get();
        next_id.set(id + 1);
        fields.update(|all| {
            all.push(DraftField {
                id,
                name: signal(String::new()),
                ty: signal("text".to_owned()),
                required: signal(false),
                is_unique: signal(false),
                expanded: signal(false),
            })
        });
    };
    let create = move || {
        if busy.get() {
            return;
        }
        let collection_name = name.get().trim().to_owned();
        if collection_name.is_empty() {
            problem.set(Some("The collection needs a name.".to_owned()));
            return;
        }
        let drafts = fields.get();
        if drafts
            .iter()
            .any(|field| field.name.get().trim().is_empty())
        {
            problem.set(Some("Every field needs a name.".to_owned()));
            return;
        }
        let request = NewCollection {
            name: collection_name,
            ty: ty.get(),
            fields: drafts
                .iter()
                .map(|field| NewField {
                    name: field.name.get().trim().to_owned(),
                    ty: field.ty.get(),
                    required: field.required.get(),
                    is_unique: field.is_unique.get(),
                })
                .collect(),
            rules: NewRules {
                list_rule: rule(list_rule),
                view_rule: rule(view_rule),
                create_rule: rule(create_rule),
                update_rule: rule(update_rule),
                delete_rule: rule(delete_rule),
            },
        };
        let Some(conn) = session.with(|state| state.conn()) else {
            return;
        };
        problem.set(None);
        busy.set(true);
        spawn(async move {
            match conn.create_collection(&request).await {
                Ok(collection) => {
                    open.set(false);
                    toast::success(format!("{} created", collection.name));
                    list.refetch();
                }
                Err(error) => {
                    reauthenticate(session, &error);
                    problem.set(Some(error.to_string()));
                }
            }
            busy.set(false);
        });
    };

    view()
        .flex_col()
        .gap_4()
        .child(
            view().flex_row().justify_end().child(
                button()
                    .btn()
                    .btn_secondary()
                    .child(icon(Lucide::Plus).size(px(16.0)))
                    .text("New collection")
                    .on_press(start),
            ),
        )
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
        .child(
            sheet()
                .open(move || Some(open.get()))
                .on_open_change(move |event: &SheetEvent| {
                    if let SheetEvent::OpenChange(next, _) = event {
                        open.set(*next);
                    }
                })
                .side(Placement::Right)
                .accessibility_label("New collection")
                .backdrop_style(|style| style.bg(move || theme().base_content.opacity(0.25)))
                .popup_style(|style| {
                    style
                        .w(px(420.0))
                        .bg(move || theme().base_100)
                        .border_l_1()
                        .border_color(move || theme().border)
                })
                .child(
                    view()
                        .flex_col()
                        .h_full()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .p_5()
                                .child(
                                    text("New collection")
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(
                                    button()
                                        .btn_ghost()
                                        .accessibility_label("Close")
                                        .on_press(move || open.set(false))
                                        .child(icon(Lucide::X).size(px(18.0))),
                                ),
                        )
                        .child(
                            view()
                                .px_5()
                                .child(
                                    view()
                                        .flex_row()
                                        .gap_2()
                                            .child(
                                                input()
                                                    .input()
                                                    .input_md()
                                                    .flex_1()
                                                    .placeholder("Collection name")
                                                    .value(move || name.get())
                                                    .on_change(move |text: &str| {
                                                        name.set(text.to_owned())
                                                    })
                                                    .on_submit(move |_: &str| create()),
                                            )
                                            .child(
                                                view()
                                                    .w(px(110.0))
                                                    .flex_shrink_0()
                                                    .child(select_field(
                                                        "Collection type",
                                                        ty,
                                                        COLLECTION_TYPES,
                                                    )),
                                            ),
                                ),
                        )
                        .child(
                            view()
                                .flex_row()
                                .gap_1()
                                .px_5()
                                .border_b_1()
                                .border_color(move || theme().border)
                                .child(tab_button("Fields", "fields", tab))
                                .child(tab_button("API rules", "rules", tab)),
                        )
                        .child(
                            scroll().flex_1().min_h(px(0.0)).child(
                                view()
                                    .flex_col()
                                    .gap_4()
                                    .px_5()
                                    .pt_4()
                                    .pb_5()
                                    .child(when(
                                        move || tab.get() == "fields",
                                        move || {
                                            view()
                                                .flex_col()
                                                .gap_3()
                                                .child(when(
                                                    move || fields.get().is_empty(),
                                                    || {
                                                        muted(
                                                            "Id, created and updated fields are added automatically.",
                                                        )
                                                    },
                                                ))
                                                .child(each(
                                                    move || fields.get(),
                                                    |field| field.id,
                                                    move |field, _| field_editor(field, fields),
                                                ))
                                                .child(
                                                    button()
                                                        .btn_ghost()
                                                        .w_full()
                                                        .justify_start()
                                                        .child(icon(Lucide::Plus).size(px(16.0)))
                                                        .text("New field")
                                                        .on_press(add_field),
                                                )
                                        },
                                    ))
                                    .child(when(
                                        move || tab.get() == "rules",
                                        move || {
                                            view()
                                                .flex_col()
                                                .gap_3()
                                                .child(muted(
                                                    "Leave a rule empty to let only superusers through.",
                                                ))
                                                .child(labeled(
                                                    "List / search",
                                                    rule_input(list_rule),
                                                ))
                                                .child(labeled("View", rule_input(view_rule)))
                                                .child(labeled("Create", rule_input(create_rule)))
                                                .child(labeled("Update", rule_input(update_rule)))
                                                .child(labeled("Delete", rule_input(delete_rule)))
                                        },
                                    ))
                                    .child(when(
                                        move || problem.with(Option::is_some),
                                        move || {
                                            text(
                                                problem
                                                    .with(|problem| problem.clone())
                                                    .unwrap_or_default(),
                                            )
                                            .text_sm()
                                            .text_color(move || theme().error)
                                        },
                                    )),
                            ),
                        )
                        .child(
                            view()
                                .flex_row()
                                .justify_end()
                                .gap_2()
                                .p_5()
                                .border_t_1()
                                .border_color(move || theme().border)
                                .child(
                                    button()
                                        .btn()
                                        .btn_secondary()
                                        .text("Cancel")
                                        .on_press(move || open.set(false)),
                                )
                                .child(
                                    button()
                                        .btn()
                                        .btn_primary()
                                        .text(move || {
                                            if busy.get() {
                                                "Creating…"
                                            } else {
                                                "Create"
                                            }
                                        })
                                        .disabled(busy)
                                        .on_press(create),
                                ),
                        ),
                ),
        )
}

/// One field row: drag to reorder, name, type, and settings behind the gear.
fn field_editor(
    field: ReadSignal<DraftField>,
    fields: Signal<Vec<DraftField>>,
) -> impl IntoElement {
    let draft = field.with(Clone::clone);
    let id = draft.id;

    view()
        .flex_col()
        .gap_2()
        .py_2()
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .pan_enabled(true)
                        .on_pan_end(move |event: &PanEvent| {
                            // Rows are one fixed height while collapsed.
                            let steps = (event.translation.y.0 / 56.0).round() as isize;
                            if steps != 0 {
                                move_field(fields, id, steps);
                            }
                        })
                        .child(
                            icon(Lucide::GripVertical)
                                .size(px(16.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    input()
                        .input()
                        .input_sm()
                        .flex_1()
                        .placeholder("field_name")
                        .value(move || draft.name.get())
                        .on_change(move |text: &str| draft.name.set(text.to_owned())),
                )
                .child(view().w(px(120.0)).flex_shrink_0().child(select_field(
                    "Field type",
                    draft.ty,
                    FIELD_TYPES,
                )))
                .child(
                    button()
                        .btn_ghost()
                        .btn_active(draft.expanded)
                        .accessibility_label("Field settings")
                        .on_press(move || draft.expanded.update(|open| *open = !*open))
                        .child(icon(Lucide::Settings).size(px(16.0))),
                )
                .child(
                    button()
                        .btn_ghost()
                        .accessibility_label("Remove field")
                        .on_press(move || {
                            fields.update(|all| all.retain(|field| field.id != id));
                        })
                        .child(icon(Lucide::X).size(px(16.0))),
                ),
        )
        .child(when(
            move || draft.expanded.get(),
            move || {
                view()
                    .flex_col()
                    .gap_2()
                    .pl(px(24.0))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_4()
                            .child(check("Required", draft.required))
                            .child(check("Unique", draft.is_unique)),
                    )
                    .child(when(
                        move || draft.ty.get() == "select",
                        || muted("Multiple select values are not supported yet."),
                    ))
            },
        ))
}

/// Moves a field `steps` rows up (negative) or down.
fn move_field(fields: Signal<Vec<DraftField>>, id: usize, steps: isize) {
    fields.update(|all| {
        let Some(from) = all.iter().position(|field| field.id == id) else {
            return;
        };
        let to = (from as isize + steps).clamp(0, all.len() as isize - 1) as usize;
        let field = all.remove(from);
        all.insert(to, field);
    });
}

/// One field of a collection, as the page lists it under the header.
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

/// One tab of the drawer: the active one is underlined.
fn tab_button(label: &'static str, id: &'static str, tab: Signal<String>) -> impl IntoElement {
    button()
        .px_3()
        .py_2()
        .text_sm()
        .border_b(px(2.0))
        .border_color(move || {
            if tab.get() == id {
                theme().primary
            } else {
                theme().base_100
            }
        })
        .text_color(move || {
            if tab.get() == id {
                theme().base_content
            } else {
                theme().muted_foreground
            }
        })
        .on_press(move || tab.set(id.to_owned()))
        .text(label)
}

/// One access rule of the collection being created.
fn rule_input(rule: Signal<String>) -> impl IntoElement {
    input()
        .input()
        .input_sm()
        .placeholder("@request.auth.id != \"\"")
        .value(move || rule.get())
        .on_change(move |text: &str| rule.set(text.to_owned()))
}

/// A rule field sent only when it was written.
fn rule(value: Signal<String>) -> Option<String> {
    let rule = value.get().trim().to_owned();
    (!rule.is_empty()).then_some(rule)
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
