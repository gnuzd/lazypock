//! Collections: the schema list, and the drawer that writes a new one.

use nsh_base::{SelectItem, select, theme};
use nsh_core::prelude::*;
use nsh_icon::icon;
use nsh_icon_lucide::Lucide;
use nsh_longbridge::{
    BadgeVariant, ButtonVariant, PopoverEvent, SheetEvent, Size, TabsVariant, ToastKind, badge,
    button, input, popover, sheet, sheet_content, sheet_footer, sheet_header, sheet_title, spinner,
    tabs, tabs_list, tabs_trigger, toast,
};

use crate::api::{
    ApiError, Conn,
    types::{Collection, CollectionList, Field, NewCollection, NewField, NewRules},
};
use crate::pages::fields::{self, DraftField};
use crate::state::{reauthenticate, session};

/// Room for the drawer's content, and the field picker's width.
const DRAWER_WIDTH: f32 = 520.0;
/// The drawer's inner gutter, so the picker lines up with its trigger.
const GUTTER: f32 = 16.0;
/// A row's height, which is what one drag step moves.
const ROW_HEIGHT: f32 = 56.0;

const COLLECTION_TYPES: &[(&str, &str)] =
    &[("base", "Base collection"), ("auth", "Auth collection")];

pub type CollectionListResource = Resource<CollectionList, ApiError>;

/// The collections of the connected project.
pub fn collection_list() -> CollectionListResource {
    let resource = resource(
        move || session().with(|state| state.conn()),
        |conn: Conn, _info| async move {
            let result = conn.collections().await;
            if let Err(error) = &result {
                reauthenticate(session(), error);
            }
            result
        },
    );
    resource
}

/// The collection the sidebar wants, if the list has it.
pub fn chosen(list: CollectionListResource) -> Option<Collection> {
    list.get().as_ref().and_then(|list| {
        let wanted = session().with(|state| state.collection.clone());
        pick(&list.items, wanted.as_deref())
    })
}

fn pick(all: &[Collection], name: Option<&str>) -> Option<Collection> {
    name.and_then(|name| {
        all.iter()
            .find(|collection| collection.name == name)
            .cloned()
    })
    .or_else(|| all.first().cloned())
}

/// The page: one collection's fields, and the button that opens the drawer.
pub fn collections(list: CollectionListResource) -> impl IntoElement {
    let session = session();
    let open = signal(false);
    let name = signal(String::new());
    let ty = signal("base".to_owned());
    let tab = signal("fields".to_owned());
    let fields = signal(Vec::<DraftField>::new());
    let next_id = signal(0usize);
    let adding = signal(false);
    let list_rule = signal(String::new());
    let view_rule = signal(String::new());
    let create_rule = signal(String::new());
    let update_rule = signal(String::new());
    let delete_rule = signal(String::new());
    let problem = signal(None::<String>);
    let busy = signal(false);

    let start = move || {
        name.set(String::new());
        ty.set("base".to_owned());
        tab.set("fields".to_owned());
        fields.set(Vec::new());
        next_id.set(0);
        adding.set(false);
        problem.set(None);
        open.set(true);
    };

    let create = move || {
        let name = name.get().trim().to_owned();
        let drafted = fields.get();
        if name.is_empty() {
            problem.set(Some("The collection needs a name.".to_owned()));
            return;
        }
        if drafted.iter().any(|field| field.name.trim().is_empty()) {
            problem.set(Some("Every field needs a name.".to_owned()));
            return;
        }
        let mut seen = std::collections::HashSet::new();
        if let Some(field) = drafted
            .iter()
            .find(|field| !seen.insert(field.name.trim().to_ascii_lowercase()))
        {
            problem.set(Some(format!(
                "Two fields are called {}.",
                field.name.trim()
            )));
            return;
        }
        let request = NewCollection {
            name: name.clone(),
            ty: ty.get(),
            fields: drafted
                .iter()
                .map(|field| NewField {
                    name: field.name.trim().to_owned(),
                    ty: field.ty.clone(),
                    required: field.required,
                    is_unique: field.is_unique,
                    hidden: field.hidden,
                    options: field.options.clone(),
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
                    toast(format!("{} created", collection.name))
                        .kind(ToastKind::Success)
                        .show();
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

    let current = chosen(list);

    view()
        .flex_col()
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(header(
                    "Collections",
                    "Your schemas, and the fields in them.",
                ))
                .child(
                    button()
                        .variant(ButtonVariant::Outline)
                        .size(Size::Sm)
                        .child(icon(Lucide::Plus).size(px(14.0)))
                        .child("New collection")
                        .on_press(move |_: &_| start()),
                ),
        )
        .child(when(list.loading() && list.get().is_none(), || {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(spinner().size(Size::Sm))
                .child(quiet("Loading collections…"))
        }))
        .child(when(list.error().is_some(), move || {
            let error = list
                .error()
                .map(|error| error.to_string())
                .unwrap_or_default();
            view()
                .flex_col()
                .gap_2()
                .rounded_md()
                .border_1()
                .border_color(move || theme().destructive)
                .p_3()
                .child(
                    text(error)
                        .text_sm()
                        .text_color(move || theme().destructive),
                )
                .child(
                    button()
                        .variant(ButtonVariant::Outline)
                        .size(Size::Sm)
                        .app_class(Some("self-start".into()))
                        .child("Try again")
                        .on_press(move |_: &_| list.refetch()),
                )
        }))
        .child(when(
            list.get().is_some_and(|all| all.items.is_empty()),
            || quiet("No collections yet."),
        ))
        .child(when(current.is_some(), move || {
            let current = current.clone();
            let fields_now: Vec<Field> = current
                .as_ref()
                .map(|collection| collection.fields.clone())
                .unwrap_or_default();
            view()
                .flex_col()
                .gap_4()
                .child({
                    let named = current.clone();
                    let counted = current.clone();
                    header(
                        move || named.as_ref().map(|c| c.name.clone()).unwrap_or_default(),
                        move || {
                            counted
                                .as_ref()
                                .map(|c| format!("{} fields", c.fields.len()))
                                .unwrap_or_default()
                        },
                    )
                })
                .child(when(fields_now.is_empty(), || {
                    quiet("This collection has no fields yet.")
                }))
                .children(
                    fields_now
                        .iter()
                        .map(|field| {
                            view()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .px_3()
                                .py_2()
                                .rounded_md()
                                .bg(move || theme().card)
                                .border_1()
                                .border_color(move || theme().border)
                                .child(text(field.name.clone()).text_sm().flex_1().truncate())
                                .child(quiet(field.ty.clone()))
                                .child(quiet(if field.system {
                                    "built in"
                                } else if field.required {
                                    "required"
                                } else {
                                    "optional"
                                }))
                        })
                        .collect::<Vec<_>>(),
                )
        }))
        .child(drawer(
            open,
            name,
            ty,
            tab,
            fields,
            next_id,
            adding,
            problem,
            busy,
            list,
            session,
            list_rule,
            view_rule,
            create_rule,
            update_rule,
            delete_rule,
            create,
        ))
}

#[allow(clippy::too_many_arguments)]
fn drawer(
    open: Signal<bool>,
    name: Signal<String>,
    ty: Signal<String>,
    tab: Signal<String>,
    fields: Signal<Vec<DraftField>>,
    next_id: Signal<usize>,
    adding: Signal<bool>,
    problem: Signal<Option<String>>,
    busy: Signal<bool>,
    list: CollectionListResource,
    session: Signal<crate::state::Session>,
    list_rule: Signal<String>,
    view_rule: Signal<String>,
    create_rule: Signal<String>,
    update_rule: Signal<String>,
    delete_rule: Signal<String>,
    create: impl FnOnce() + Copy + 'static,
) -> impl IntoElement {
    let _ = list;
    let _ = session;
    sheet()
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SheetEvent| {
            if let SheetEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .child(
            sheet_content()
                .side(Placement::Right)
                .show_close_button(false)
                .app_class(Some(SharedString::from(format!(
                    "w-[{}px] max-w-none p-0",
                    DRAWER_WIDTH
                ))))
                .child(
                    view()
                        .flex_col()
                        .h_full()
                        .bg(move || theme().background)
                        .child(
                            sheet_header()
                                .app_class(Some("px-4 py-3".into()))
                                .child(sheet_title().child("New collection")),
                        )
                        .child(name_row(name, ty))
                        .child(tabs_bar(tab))
                        .child(
                            scroll().flex_1().child(
                                view()
                                    .p_4()
                                    .child(when(
                                        move || tab.get() == "fields",
                                        move || fields_tab(fields, next_id, adding),
                                    ))
                                    .child(when(
                                        move || tab.get() == "rules",
                                        move || {
                                            rules_tab(
                                                list_rule,
                                                view_rule,
                                                create_rule,
                                                update_rule,
                                                delete_rule,
                                            )
                                        },
                                    )),
                            ),
                        )
                        .child(when(
                            move || problem.get().is_some(),
                            move || {
                                view()
                                    .border_t_1()
                                    .border_color(move || theme().border)
                                    .bg(move || theme().destructive.opacity(0.1))
                                    .px_4()
                                    .py_2()
                                    .child(
                                        text(move || problem.get().unwrap_or_default())
                                            .text_xs()
                                            .text_color(move || theme().destructive),
                                    )
                            },
                        ))
                        .child(
                            sheet_footer()
                                .app_class(Some("justify-between px-4 py-3".into()))
                                .child(
                                    button()
                                        .variant(ButtonVariant::Ghost)
                                        .child("Close")
                                        .on_press(move |_: &_| open.set(false)),
                                )
                                .child(
                                    button()
                                        .variant(ButtonVariant::Default)
                                        .loading(busy)
                                        .disabled(move || {
                                            busy.get() || name.get().trim().is_empty()
                                        })
                                        .child(text(move || {
                                            if busy.get() { "Creating…" } else { "Create" }
                                        }))
                                        .on_press(move |_: &_| create()),
                                ),
                        ),
                ),
        )
}

fn name_row(name: Signal<String>, ty: Signal<String>) -> impl IntoElement {
    let _ = name;
    view()
        .flex_col()
        .gap_3()
        .p_4()
        .pb_3()
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(quiet("Name"))
                .child(
                    input()
                        .placeholder("e.g. posts")
                        .app_class(Some("flex-1".into())),
                )
                .child(
                    select()
                        .items(
                            COLLECTION_TYPES
                                .iter()
                                .map(|(value, label)| SelectItem::new(*value, *label))
                                .collect::<Vec<_>>(),
                        )
                        .value(move || Some(SharedString::from(ty.get())))
                        .on_change(move |value: &Option<SharedString>| {
                            if let Some(value) = value {
                                ty.set(value.to_string());
                            }
                        })
                        .accessibility_label("Collection type")
                        .app_class(Some("w-[180px]".into())),
                ),
        )
        .child(when(
            move || ty.get() == "auth",
            || {
                quiet(
                    "Auth collections get email, password, verified and emailVisibility \
                 automatically.",
                )
            },
        ))
}

fn tabs_bar(tab: Signal<String>) -> impl IntoElement {
    tabs()
        .value(move || Some(SharedString::from(tab.get())))
        .on_change(move |value: &SharedString| tab.set(value.to_string()))
        .child(
            tabs_list()
                .variant(TabsVariant::Line)
                .app_class(Some("px-4".into()))
                .child(tabs_trigger().value("fields").child("Fields"))
                .child(tabs_trigger().value("rules").child("API rules")),
        )
}

fn fields_tab(
    fields: Signal<Vec<DraftField>>,
    next_id: Signal<usize>,
    adding: Signal<bool>,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .child(when(
            move || fields.get().is_empty(),
            || quiet("No fields configured. Click \"New field\" to start."),
        ))
        .child(
            view().flex_col().gap_1().children(
                (0..fields.get().len())
                    .map(|index| {
                        let id = fields.with(|all| all[index].id);
                        field_editor(id, fields)
                    })
                    .collect::<Vec<_>>(),
            ),
        )
        .child(
            popover()
                .open(move || adding.get())
                .placement(Placement::Bottom)
                .on_open_change(move |event: &PopoverEvent| {
                    if let PopoverEvent::OpenChange(next, _) = event {
                        adding.set(*next);
                    }
                })
                .trigger(
                    button()
                        .variant(ButtonVariant::Outline)
                        .app_class(Some("w-full border-2".into()))
                        .child(icon(Lucide::Plus).size(px(14.0)))
                        .child("New field")
                        .on_press(move |_: &_| adding.set(true)),
                )
                .child(
                    view()
                        .w(px(DRAWER_WIDTH - GUTTER * 2.0))
                        .p_2()
                        .rounded_lg()
                        .border_1()
                        .border_color(move || theme().border)
                        .bg(move || theme().popover)
                        .shadow_md()
                        .child(fields::type_grid(
                            |_| false,
                            move |ty| {
                                fields::push_field(fields, next_id, ty);
                                adding.set(false);
                            },
                        )),
                ),
        )
}

fn field_editor(id: usize, fields: Signal<Vec<DraftField>>) -> impl IntoElement {
    let read = move || {
        fields.with(|all| {
            all.iter()
                .find(|field| field.id == id)
                .cloned()
                .unwrap_or(DraftField {
                    id,
                    name: String::new(),
                    ty: "text".to_owned(),
                    required: false,
                    is_unique: false,
                    hidden: false,
                    options: serde_json::Map::new(),
                    expanded: false,
                })
        })
    };
    let dragging = signal(false);
    let lift = animated_value(0.0);

    view()
        .flex_col()
        .rounded_md()
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .p(px(6.0))
                .child(
                    view()
                        .pan_enabled(true)
                        .pan_values(None, Some(&lift))
                        .bind_translate_y(&lift)
                        .on_pan_start(move |_: &_| dragging.set(true))
                        .on_pan_end(move |event: &PanEvent| {
                            dragging.set(false);
                            let steps = (event.translation.y.0 / ROW_HEIGHT).round() as isize;
                            lift.spring(0.0, Spring::default());
                            fields::move_field(fields, id, steps);
                        })
                        .child(
                            icon(Lucide::GripVertical)
                                .size(px(16.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    view()
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .h(px(22.0))
                        .w(px(22.0))
                        .rounded(px(4.0))
                        .bg(move || theme().muted)
                        .child(
                            icon(fields::type_icon(&read().ty))
                                .size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(
                    input()
                        .size(Size::Sm)
                        .placeholder("Field name*")
                        .value(move || Some(SharedString::from(read().name)))
                        .on_change(move |text: &String| {
                            fields::edit_field(fields, id, |field| field.name = text.clone())
                        })
                        .app_class(Some("flex-1 border-transparent bg-transparent".into())),
                )
                .child(when(
                    move || read().required,
                    || field_badge("Required", BadgeVariant::Default),
                ))
                .child(when(
                    move || read().is_unique,
                    || field_badge("Unique", BadgeVariant::Secondary),
                ))
                .child(when(
                    move || read().hidden,
                    || field_badge("Hidden", BadgeVariant::Destructive),
                ))
                .child(
                    button()
                        .variant(ButtonVariant::Ghost)
                        .size(Size::Sm)
                        .icon_only(true)
                        .selected(move || read().expanded)
                        .accessibility_label("Field options")
                        .child(icon(Lucide::Settings).size(px(14.0)))
                        .on_press(move |_: &_| {
                            fields::edit_field(fields, id, |field| field.expanded = !field.expanded)
                        }),
                ),
        )
        .child(when(
            move || read().expanded,
            move || {
                view()
                    .border_t_1()
                    .border_color(move || theme().border)
                    .child(fields_for(id, fields))
            },
        ))
}

fn fields_for(id: usize, fields: Signal<Vec<DraftField>>) -> impl IntoElement {
    let field = move || {
        fields.with(|all| {
            all.iter()
                .find(|field| field.id == id)
                .cloned()
                .unwrap_or(DraftField {
                    id,
                    name: String::new(),
                    ty: "text".to_owned(),
                    required: false,
                    is_unique: false,
                    hidden: false,
                    options: serde_json::Map::new(),
                    expanded: false,
                })
        })
    };
    fields::settings(field, fields, id)
}

fn field_badge(label: &'static str, variant: BadgeVariant) -> impl IntoElement {
    badge().variant(variant).child(label)
}

#[allow(clippy::too_many_arguments)]
fn rules_tab(
    list_rule: Signal<String>,
    view_rule: Signal<String>,
    create_rule: Signal<String>,
    update_rule: Signal<String>,
    delete_rule: Signal<String>,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_2()
        .child(quiet("Leave a rule empty to let only superusers through."))
        .child(quiet(
            "@request.auth.id, @request.query.*, @request.body.* and @collection.NAME.* \
             are available.",
        ))
        .child(rule_field("List/search", list_rule))
        .child(rule_field("View", view_rule))
        .child(rule_field("Create", create_rule))
        .child(rule_field("Update", update_rule))
        .child(rule_field("Delete", delete_rule))
}

fn rule_field(label: &'static str, rule: Signal<String>) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .rounded_md()
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().border)
        .p(px(6.0))
        .child(quiet(label))
        .child(
            input()
                .size(Size::Sm)
                .placeholder("Superusers only")
                .value(move || Some(SharedString::from(rule.get())))
                .on_change(move |text: &String| rule.set(text.to_owned())),
        )
}

fn rule(value: Signal<String>) -> Option<String> {
    let value = value.get().trim().to_owned();
    (!value.is_empty()).then_some(value)
}

fn header(
    title: impl IntoReactive<SharedString>,
    subtitle: impl IntoReactive<SharedString>,
) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .child(text(title).text_xl())
        .child(
            text(subtitle)
                .text_sm()
                .text_color(move || theme().muted_foreground),
        )
}

fn quiet(words: impl IntoReactive<SharedString>) -> impl IntoElement {
    text(words)
        .text_sm()
        .text_color(move || theme().muted_foreground)
}
