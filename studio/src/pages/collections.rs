//! Collections: the schemas the connected server serves.

use nsh_base::{PopoverEvent, SheetEvent, button, collapsible, input, popover, sheet};
use nsh_core::element::{LayoutAnimation, LayoutTransition, Spring};
use nsh_core::overlay::Placement;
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

/// One collapsed field row: the drag steps are counted in these.
const ROW_HEIGHT: f32 = 56.0;

/// The collection types the server can create.
/// Drawer width, and the field column's width inside its px-4 body.
const DRAWER_WIDTH: f32 = 540.0;
const BODY_GUTTER: f32 = 16.0;

const COLLECTION_TYPES: &[(&str, &str)] =
    &[("base", "Base collection"), ("auth", "Auth collection")];

/// The field types the server can create.
const FIELD_TYPES: &[(&str, &str)] = &[
    ("text", "Plain text"),
    ("editor", "Rich editor"),
    ("number", "Number"),
    ("bool", "Bool"),
    ("email", "Email"),
    ("url", "URL"),
    ("date", "Datetime"),
    ("select", "Select"),
    ("json", "JSON"),
];

/// A field being written in the create drawer, before it is sent. Plain data:
/// a signal made while handling an event would die with that event's owner.
#[derive(Clone, PartialEq)]
struct DraftField {
    id: usize,
    name: String,
    ty: String,
    required: bool,
    is_unique: bool,
    hidden: bool,
    options: serde_json::Map<String, serde_json::Value>,
    expanded: bool,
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
    let adding = signal(false);
    // The field being dragged.
    let lifted = signal(None::<usize>);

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
        adding.set(false);
        lifted.set(None);
        open.set(true);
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
        if drafts.iter().any(|field| field.name.trim().is_empty()) {
            problem.set(Some("Every field needs a name.".to_owned()));
            return;
        }
        let request = NewCollection {
            name: collection_name,
            ty: ty.get(),
            fields: drafts
                .iter()
                .map(|field| NewField {
                    name: field.name.trim().to_owned(),
                    ty: field.ty.clone(),
                    required: field.required,
                    is_unique: field.is_unique,
                    hidden: field.hidden,
                    options: field.options.clone(),
                })
                .collect::<Vec<_>>(),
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
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    view().flex_1().child(page_header(
                        "Collections",
                        "Your schemas, and the fields in them.",
                    )),
                )
                .child(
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
                .open(move || open.get())
                .side(Placement::Right)
                .accessibility_label("New collection")
                .backdrop_style(|s| s.bg(move || theme().base_content.opacity(0.25)))
                .popup_style(|s| {
                    s.w(px(DRAWER_WIDTH))
                        .h_full()
                        .bg(move || theme().base_100)
                        .border_l_1()
                        .border_color(move || theme().border)
                })
                .on_open_change(move |event: &SheetEvent| {
                    if let SheetEvent::OpenChange(next, _) = event {
                        open.set(*next);
                    }
                })
                .child(
                    view()
                        .flex_col()
                        .h_full()
                        .min_h(px(0.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .p_4()
                                .border_b_1()
                                .border_color(move || theme().border)
                                .child(text("New collection").text_lg())
                                .child(view().flex_1())
                                .child(
                                    button()
                                        .btn_ghost()
                                        .accessibility_label("Close")
                                        .on_press(move || open.set(false))
                                        .child(icon(Lucide::X).size(px(16.0))),
                                ),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_end()
                                .gap_3()
                                .p_4()
                                .child(
                                    view().flex_1().child(labeled(
                                        "Name",
                                        input()
                                            .input()
                                            .input_md()
                                            .placeholder("e.g. posts")
                                            .value(move || name.get())
                                            .on_change(move |text: &str| name.set(text.to_owned())),
                                    )),
                                )
                                .child(view().w(px(190.0)).child(select_field(
                                    "Collection type",
                                    "Type: ",
                                    ty,
                                    COLLECTION_TYPES,
                                ))),
                        )
                        .child(when(
                            move || ty.get() == "auth",
                            || {
                                view().px_4().child(muted(
                                    "Auth collections get email, password, verified and \
                                     emailVisibility automatically.",
                                ))
                            },
                        ))
                        .child(
                            view()
                                .flex_row()
                                .px_4()
                                .border_b_1()
                                .border_color(move || theme().border)
                                .child(tab_button("Fields", "fields", tab))
                                .child(tab_button("API rules", "rules", tab)),
                        )
                        .child(
                            scroll()
                                .flex_1()
                                .min_h(px(0.0))
                                .child(
                                    view()
                                        .flex_col()
                                        .gap_3()
                                        .p_4()
                                        .child(when(
                                            move || tab.get() == "fields",
                                            move || {
                                                view()
                                                    .flex_col()
                                                    .gap_1()
                                                    .child(when(
                                                        move || fields.with(Vec::is_empty),
                                                        || {
                                                            view()
                                                                .py_6()
                                                                .flex_col()
                                                                .items_center()
                                                                .child(
                                                                    text(
                                                                        "No fields configured. \
                                                                         Click \"New field\" to start.",
                                                                    )
                                                                    .text_sm()
                                                                    .text_color(move || {
                                                                        theme().muted_foreground
                                                                    }),
                                                                )
                                                        },
                                                    ))
                                                    .child(each(
                                                        fields,
                                                        |field| field.id,
                                                        move |field, _| {
                                                            field_editor(field, fields, lifted)
                                                        },
                                                    ))
                                                    .child(
                                                        popover()
                                                            .open(move || adding.get())
                                                            .placement(Placement::Bottom)
                                                            .offset(px(6.0))
                                                            .popup_style(|s| {
                                                                s.w(px(
                                                                    DRAWER_WIDTH
                                                                        - BODY_GUTTER
                                                                        * 2.0,
                                                                ))
                                                                    .p_1()
                                                                    .rounded_field()
                                                                    .border_1()
                                                                    .border_color(move || {
                                                                        theme().border
                                                                    })
                                                                    .bg(move || theme().base_100)
                                                                    .shadow_md()
                                                            })
                                                            .on_open_change(
                                                                move |event: &PopoverEvent| {
                                                                    if let PopoverEvent::OpenChange(
                                                                        open,
                                                                        _,
                                                                    ) = event
                                                                    {
                                                                        adding.set(*open);
                                                                    }
                                                                },
                                                            )
                                                            .trigger({
                                                                button()
                                                                    .flex_row()
                                                                    .items_center()
                                                                    .justify_center()
                                                                    .gap_2()
                                                                    .w_full()
                                                                    .py_2()
                                                                    .rounded_field()
                                                                    .border_2()
                                                                    .border_color(move || {
                                                                        theme().base_content
                                                                    })
                                                                    .bg(move || theme().base_100)
                                                                    .text_color(move || {
                                                                        theme().base_content
                                                                    })
                                                                    .child(
                                                                        icon(Lucide::Plus)
                                                                            .size(px(16.0)),
                                                                    )
                                                                    .text("New field")
                                                            })
                                                            .child(type_grid(
                                                                |_| false,
                                                                move |ty| {
                                                                    push_field(fields, next_id, ty);
                                                                    adding.set(false);
                                                                },
                                                            )),
                                                    )
                                            },
                                        ))
                                        .child(when(
                                            move || tab.get() == "rules",
                                            move || {
                                                view()
                                                    .flex_col()
                                                    .gap_2()
                                                    .child(
                                                        text(
                                                            "PocketBase filter syntax and \
                                                             operators.",
                                                        )
                                                        .text_xs()
                                                        .text_color(move || {
                                                            theme().muted_foreground
                                                        }),
                                                    )
                                                    .child(
                                                        view()
                                                            .flex_row()
                                                            .flex_wrap()
                                                            .gap_1()
                                                            .child(chip("id"))
                                                            .child(chip("created"))
                                                            .child(chip("updated"))
                                                            .child(chip("@request.auth.id"))
                                                            .child(chip("@request.body.*"))
                                                            .child(chip("@collection.NAME.*")),
                                                    )
                                                    .child(rule_field(
                                                        "List / search",
                                                        list_rule,
                                                    ))
                                                    .child(rule_field("View", view_rule))
                                                    .child(rule_field("Create", create_rule))
                                                    .child(rule_field("Update", update_rule))
                                                    .child(rule_field("Delete", delete_rule))
                                            },
                                        )),
                                ),
                        )
                        .child(when(
                            move || problem.with(Option::is_some),
                            move || {
                                view()
                                    .px_4()
                                    .py_2()
                                    .border_t_1()
                                    .border_color(move || theme().border)
                                    .bg(move || theme().error.opacity(0.1))
                                    .child(
                                        text(
                                            problem
                                                .with(|problem| problem.clone())
                                                .unwrap_or_default(),
                                        )
                                        .text_xs()
                                        .text_color(move || theme().error),
                                    )
                            },
                        ))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .px_4()
                                .py_3()
                                .border_t_1()
                                .border_color(move || theme().border)
                                .child(
                                    button()
                                        .btn_ghost()
                                        .text("Close")
                                        .on_press(move || open.set(false)),
                                )
                                .child(view().flex_1())
                                .child(
                                    button()
                                        .btn()
                                        .btn_primary()
                                        .text(move || {
                                            if busy.get() { "Creating…" } else { "Create" }
                                        })
                                        .disabled(move || {
                                            busy.get() || name.get().trim().is_empty()
                                        })
                                        .on_press(create),
                                ),
                        ),
                ),
        )
}

/// One field row: drag to reorder, type icon, name, badges, settings behind
/// the gear.
fn field_editor(
    field: ReadSignal<DraftField>,
    fields: Signal<Vec<DraftField>>,
    lifted: Signal<Option<usize>>,
) -> impl IntoElement {
    let id = field.with(|field| field.id);
    let lift = animated_value(0.0);
    let dragging = signal(false);
    // How many rows the card is off its slot, rounded: where a drop lands.
    let steps = signal(0isize);

    view()
        .flex_col()
        .relative()
        .z_index(move || if dragging.get() { 10 } else { 0 })
        .rounded_field()
        .border_1()
        .border_dashed()
        .border_color(move || {
            if dragging.get() {
                theme().primary.opacity(0.6)
            } else {
                theme().primary.opacity(0.0)
            }
        })
        .child(when(
            move || dragging.get() && steps.get() != 0,
            move || {
                view()
                    .absolute()
                    .left(px(0.0))
                    .right(px(0.0))
                    .top(move || {
                        px(if steps.get() < 0 {
                            -1.0
                        } else {
                            ROW_HEIGHT - 1.0
                        })
                    })
                    .h(px(2.0))
                    .rounded_full()
                    .bg(move || theme().primary)
            },
        ))
        .child(
            view()
                .flex_col()
                .bind_translate_y(&lift)
                .rounded_field()
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().base_100)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .p_1()
                        .child(
                            view()
                                .w(px(24.0))
                                .pan_enabled(true)
                                .pan_values(None, Some(&lift))
                                .on_pan_start(move |_: &PanEvent| {
                                    dragging.set(true);
                                    lifted.set(Some(id));
                                    steps.set(0);
                                    // Native drag values cannot be read in a
                                    // handler; poll them per frame instead.
                                    spawn(async move {
                                        while dragging.get() {
                                            let offset = lift.value().await;
                                            steps.set((offset / ROW_HEIGHT).round() as isize);
                                        }
                                    });
                                })
                                .on_pan_end(move |event: &PanEvent| {
                                    dragging.set(false);
                                    lifted.set(None);
                                    let offset = event.value_y.unwrap_or(event.translation.y.0);
                                    let steps = (offset / ROW_HEIGHT).round() as isize;
                                    let back = lift.spring(0.0, Spring::default());
                                    spawn(async move {
                                        back.await;
                                        if steps != 0 {
                                            move_field(fields, id, steps);
                                        }
                                    });
                                })
                                .child(
                                    icon(Lucide::GripVertical)
                                        .size(px(16.0))
                                        .text_color(move || theme().muted_foreground),
                                ),
                        )
                        .child(
                            view()
                                .w(px(22.0))
                                .h(px(22.0))
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .rounded_selector()
                                .bg(move || theme().base_200)
                                .child(each(
                                    move || vec![field.with(|field| field.ty.clone())],
                                    |ty| ty.clone(),
                                    |ty, _| icon(type_icon(&ty.get())).size(px(13.0)),
                                )),
                        )
                        .child(
                            input()
                                .input_bare()
                                .input_sm()
                                .flex_1()
                                .placeholder("Field name*")
                                .focus(|s| s.border_color(|| color(transparent_black())))
                                .value(move || field.with(|field| field.name.clone()))
                                .on_change(move |text: &str| {
                                    edit_field(fields, id, |field| field.name = text.to_owned())
                                }),
                        )
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_1()
                                .child(when(
                                    move || field.with(|field| field.required),
                                    || badge("Required", theme().success),
                                ))
                                .child(when(
                                    move || field.with(|field| field.is_unique),
                                    || badge("Unique", theme().warning),
                                ))
                                .child(when(
                                    move || field.with(|field| field.hidden),
                                    || badge("Hidden", theme().error),
                                )),
                        )
                        .child(
                            button()
                                .btn_ghost()
                                .btn_active(move || field.with(|field| field.expanded))
                                .accessibility_label("Field options")
                                .on_press(move || {
                                    edit_field(fields, id, |field| field.expanded = !field.expanded)
                                })
                                .child(icon(Lucide::Settings).size(px(16.0))),
                        ),
                )
                .child(
                    collapsible()
                        .open(move || field.with(|field| field.expanded))
                        .reveal(true)
                        .content({
                            let required = signal(field.with(|field| field.required));
                            let is_unique = signal(field.with(|field| field.is_unique));
                            let hidden = signal(field.with(|field| field.hidden));
                            let only_int =
                                signal(field.with(|field| option_bool(&field.options, "onlyInt")));
                            let multiline = signal(
                                field.with(|field| option_bool(&field.options, "multiline")),
                            );
                            let text_like = move || {
                                field.with(|field| {
                                    matches!(field.ty.as_str(), "text" | "editor" | "email" | "url")
                                })
                            };
                            view()
                                .flex_col()
                                .gap_2()
                                .p_3()
                                .border_t_1()
                                .border_color(move || theme().border)
                                .child(when(
                                    move || {
                                        field.with(|field| {
                                            matches!(field.ty.as_str(), "text" | "editor")
                                        })
                                    },
                                    move || {
                                        toggle_cell(check_option(
                                            "Multiline (textarea)",
                                            multiline,
                                            fields,
                                            id,
                                            "multiline",
                                        ))
                                    },
                                ))
                                .child(when(text_like, move || {
                                    view()
                                        .grid()
                                        .grid_cols(2)
                                        .gap_2()
                                        .child(option_cell(
                                            field,
                                            fields,
                                            "Min length",
                                            "min",
                                            "No min limit",
                                            true,
                                        ))
                                        .child(option_cell(
                                            field,
                                            fields,
                                            "Max length",
                                            "max",
                                            "Default 5000",
                                            true,
                                        ))
                                        .child(option_cell(
                                            field,
                                            fields,
                                            "Validation pattern",
                                            "pattern",
                                            "e.g. ^[a-z0-9]+$",
                                            false,
                                        ))
                                        .child(option_cell(
                                            field,
                                            fields,
                                            "Autogenerate pattern",
                                            "autogeneratePattern",
                                            "e.g. [a-z0-9]{30}",
                                            false,
                                        ))
                                }))
                                .child(when(
                                    move || field.with(|field| field.ty == "number"),
                                    move || {
                                        view()
                                            .grid()
                                            .grid_cols(2)
                                            .gap_2()
                                            .child(option_cell(
                                                field, fields, "Min", "min", "No min", true,
                                            ))
                                            .child(option_cell(
                                                field, fields, "Max", "max", "No max", true,
                                            ))
                                            .child(toggle_cell(check_option(
                                                "Integer only",
                                                only_int,
                                                fields,
                                                id,
                                                "onlyInt",
                                            )))
                                    },
                                ))
                                .child(when(
                                    move || field.with(|field| field.ty == "select"),
                                    move || values_cell(field, fields),
                                ))
                                .child(option_cell(
                                    field,
                                    fields,
                                    "Help text",
                                    "help",
                                    "Optional help text",
                                    false,
                                ))
                                .child(
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_3()
                                        .pt_2()
                                        .border_t_1()
                                        .border_color(move || theme().border)
                                        .child(when(
                                            move || {
                                                field.with(|field| {
                                                    matches!(
                                                        field.ty.as_str(),
                                                        "text"
                                                            | "editor"
                                                            | "email"
                                                            | "url"
                                                            | "select"
                                                    )
                                                })
                                            },
                                            move || {
                                                check_edit(
                                                    "Required",
                                                    required,
                                                    fields,
                                                    id,
                                                    |field| &mut field.required,
                                                )
                                            },
                                        ))
                                        .child(check_edit(
                                            "Unique",
                                            is_unique,
                                            fields,
                                            id,
                                            |field| &mut field.is_unique,
                                        ))
                                        .child(check_edit("Hidden", hidden, fields, id, |field| {
                                            &mut field.hidden
                                        }))
                                        .child(view().flex_1())
                                        .child(
                                            button()
                                                .btn_ghost()
                                                .accessibility_label("Remove field")
                                                .text_color(move || theme().error)
                                                .on_press(move || {
                                                    fields.update(|all| {
                                                        all.retain(|field| field.id != id)
                                                    });
                                                })
                                                .child(icon(Lucide::Trash).size(px(14.0))),
                                        ),
                                )
                        }),
                ),
        )
}

/// A tinted cell of the settings panel: a label over one control.
fn cell(label: &'static str, control: impl IntoElement) -> impl IntoElement {
    view()
        .rounded_selector()
        .bg(move || theme().base_200.opacity(0.4))
        .p(px(6.0))
        .child(
            text(label)
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(control)
}

/// A cell whose control already reads on its own.
fn toggle_cell(control: impl IntoElement) -> impl IntoElement {
    view()
        .rounded_selector()
        .bg(move || theme().base_200.opacity(0.4))
        .p(px(6.0))
        .child(control)
}

/// A text option cell: the label, then an input that stores the option.
fn option_cell(
    field: ReadSignal<DraftField>,
    fields: Signal<Vec<DraftField>>,
    label: &'static str,
    key: &'static str,
    placeholder: &'static str,
    numeric: bool,
) -> impl IntoElement {
    let id = field.with(|field| field.id);
    cell(
        label,
        input()
            .input()
            .input_sm()
            .placeholder(placeholder)
            .value(move || field.with(|field| option_text(&field.options, key)))
            .on_change(move |text: &str| {
                let text = text.trim();
                let value = if text.is_empty() {
                    None
                } else if numeric {
                    text.parse::<f64>()
                        .ok()
                        .map(|number| serde_json::json!(number))
                } else {
                    Some(serde_json::Value::String(text.to_owned()))
                };
                set_option(fields, id, key, value);
            }),
    )
}

/// A checkbox that stores a boolean option.
fn check_option(
    label: &'static str,
    checked: Signal<bool>,
    fields: Signal<Vec<DraftField>>,
    id: usize,
    key: &'static str,
) -> impl IntoElement {
    effect(move || {
        let on = checked.get();
        set_option(fields, id, key, on.then_some(serde_json::Value::Bool(true)));
    });
    check(label, checked)
}

/// The string an option holds, or nothing.
fn option_text(options: &serde_json::Map<String, serde_json::Value>, key: &str) -> String {
    match options.get(key) {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn option_bool(options: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    options.get(key).and_then(serde_json::Value::as_bool) == Some(true)
}

fn set_option(
    fields: Signal<Vec<DraftField>>,
    id: usize,
    key: &'static str,
    value: Option<serde_json::Value>,
) {
    edit_field(fields, id, |field| match &value {
        Some(value) => {
            field.options.insert(key.to_owned(), value.clone());
        }
        None => {
            field.options.remove(key);
        }
    });
}

/// A checkbox that also writes its value back into the draft field.
fn check_edit(
    label: &'static str,
    checked: Signal<bool>,
    fields: Signal<Vec<DraftField>>,
    id: usize,
    slot: fn(&mut DraftField) -> &mut bool,
) -> impl IntoElement {
    effect(move || {
        let value = checked.get();
        edit_field(fields, id, |field| *slot(field) = value);
    });
    check(label, checked)
}

/// The select field's allowed values, with add and remove rows.
fn values_cell(field: ReadSignal<DraftField>, fields: Signal<Vec<DraftField>>) -> impl IntoElement {
    let id = field.with(|field| field.id);
    view()
        .flex_col()
        .gap_2()
        .rounded_selector()
        .bg(move || theme().base_200.opacity(0.4))
        .p(px(6.0))
        .child(
            text("Allowed values")
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(each(
            move || (0..field.with(|field| values_of(&field.options).len())).collect::<Vec<_>>(),
            |index| *index,
            move |index, _| {
                let at = index.get();
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        input()
                            .input()
                            .input_sm()
                            .flex_1()
                            .placeholder("value")
                            .value(move || {
                                field
                                    .with(|field| values_of(&field.options).get(at).cloned())
                                    .unwrap_or_default()
                            })
                            .on_change(move |text: &str| {
                                let mut values = field.with(|field| values_of(&field.options));
                                if let Some(value) = values.get_mut(at) {
                                    *value = text.to_owned();
                                    set_values(fields, id, values);
                                }
                            }),
                    )
                    .child(
                        button()
                            .btn_ghost()
                            .accessibility_label("Remove value")
                            .on_press(move || {
                                let mut values = field.with(|field| values_of(&field.options));
                                if at < values.len() {
                                    values.remove(at);
                                    set_values(fields, id, values);
                                }
                            })
                            .child(icon(Lucide::X).size(px(14.0))),
                    )
            },
        ))
        .child(
            button()
                .btn_ghost()
                .justify_start()
                .text("Add value")
                .on_press(move || {
                    let mut values = field.with(|field| values_of(&field.options));
                    values.push(String::new());
                    set_values(fields, id, values);
                }),
        )
}

fn values_of(options: &serde_json::Map<String, serde_json::Value>) -> Vec<String> {
    options
        .get("values")
        .and_then(serde_json::Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn set_values(fields: Signal<Vec<DraftField>>, id: usize, values: Vec<String>) {
    let value = (!values.is_empty()).then(|| serde_json::json!(values));
    edit_field(fields, id, |field| match &value {
        Some(value) => {
            field.options.insert("values".to_owned(), value.clone());
        }
        None => {
            field.options.remove("values");
        }
    });
}

/// The four-per-row picker the reference shows for field types.
fn type_grid(
    current: impl Fn(&'static str) -> bool + Copy + 'static,
    pick: impl Fn(&'static str) + Copy + 'static,
) -> impl IntoElement {
    view().grid().grid_cols(4).gap_1().children(
        FIELD_TYPES
            .iter()
            .map(|(value, label)| {
                button()
                    .btn_ghost()
                    .justify_start()
                    .gap_2()
                    .btn_active(move || current(*value))
                    .on_press(move || pick(*value))
                    .child(icon(type_icon(value)).size(px(14.0)))
                    .text(*label)
            })
            .collect::<Vec<_>>(),
    )
}

/// Changes one field of the list, leaving the others alone.
fn edit_field(fields: Signal<Vec<DraftField>>, id: usize, edit: impl Fn(&mut DraftField)) {
    fields.update(|all| {
        if let Some(field) = all.iter_mut().find(|field| field.id == id) {
            edit(field);
        }
    });
}

/// Adds a field of `ty`, numbered after the highest id so far.
fn push_field(fields: Signal<Vec<DraftField>>, next_id: Signal<usize>, ty: &'static str) {
    let id = next_id.get();
    next_id.set(id + 1);
    fields.update(|all| {
        all.push(DraftField {
            id,
            name: String::new(),
            ty: ty.to_owned(),
            required: false,
            is_unique: false,
            hidden: false,
            options: serde_json::Map::new(),
            expanded: false,
        })
    });
}

/// The icon the reference UI puts beside each field type.
fn type_icon(ty: &str) -> nsh_icon::Icon {
    match ty {
        "editor" => Lucide::FileCode,
        "number" => Lucide::Hash,
        "bool" => Lucide::ToggleLeft,
        "email" => Lucide::Mail,
        "url" => Lucide::Link,
        "date" => Lucide::Calendar,
        "select" => Lucide::ListChecks,
        "json" => Lucide::Braces,
        _ => Lucide::FileText,
    }
}

/// A small tag after a field name.
fn badge(label: &'static str, tone: AdaptiveColor) -> impl IntoElement {
    text(label)
        .text_xs()
        .px_1()
        .rounded_selector()
        .text_color(tone)
        .bg(move || tone.opacity(0.2))
}

/// One inline code chip, as the rules hint lists field names.
fn chip(label: &'static str) -> impl IntoElement {
    text(label)
        .text_xs()
        .px(px(4.0))
        .py(px(1.0))
        .rounded_selector()
        .bg(move || theme().base_200)
        .text_color(move || theme().muted_foreground)
}

/// Moves a field `steps` rows up (negative) or down.
fn move_field(fields: Signal<Vec<DraftField>>, id: usize, steps: isize) {
    animate_layout(LayoutAnimation {
        update: Some(LayoutTransition::spring(Spring::new(200.0))),
        ..LayoutAnimation::default()
    });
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
fn rule_field(label: &'static str, rule: Signal<String>) -> impl IntoElement {
    view()
        .flex_col()
        .rounded_field()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().base_100)
        .child(
            text(label)
                .text_xs()
                .px_3()
                .pt_2()
                .text_color(move || theme().muted_foreground),
        )
        .child(
            input()
                .input_bare()
                .input_sm()
                .placeholder("@request.auth.id != \"\"")
                .value(move || rule.get())
                .on_change(move |text: &str| rule.set(text.to_owned())),
        )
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
