//! A field being written in the create-collection drawer, and its settings.

use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_core::{LayoutAnimation, LayoutTransition};
use nsh_icon::icon;
use nsh_icon_lucide::Lucide;
use nsh_longbridge::{ButtonVariant, InputVariant, Size, button, checkbox, input};

/// The field types the server can create.
pub const FIELD_TYPES: &[(&str, &str)] = &[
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
pub struct DraftField {
    pub id: usize,
    pub name: String,
    pub ty: String,
    pub required: bool,
    pub is_unique: bool,
    pub hidden: bool,
    pub options: serde_json::Map<String, serde_json::Value>,
    pub expanded: bool,
}

/// Changes one field of the list, leaving the others alone.
pub fn edit_field(fields: Signal<Vec<DraftField>>, id: usize, edit: impl Fn(&mut DraftField)) {
    fields.update(|all| {
        if let Some(field) = all.iter_mut().find(|field| field.id == id) {
            edit(field);
        }
    });
}

/// Adds a field of `ty`, numbered after the highest id so far.
pub fn push_field(fields: Signal<Vec<DraftField>>, next_id: Signal<usize>, ty: &'static str) {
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

/// Moves a field by `steps` places, keeping the rest in order.
pub fn move_field(fields: Signal<Vec<DraftField>>, id: usize, steps: isize) {
    if steps == 0 {
        return;
    }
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

/// The icon the reference UI puts beside each field type.
pub fn type_icon(ty: &str) -> nsh_icon::Icon {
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

/// The four-per-row picker the reference shows for field types.
pub fn type_grid(
    current: impl Fn(&'static str) -> bool + Copy + 'static,
    pick: impl Fn(&'static str) + Copy + 'static,
) -> impl IntoElement {
    view().grid().grid_cols(4).gap_1().children(
        FIELD_TYPES
            .iter()
            .map(|(value, label)| {
                button()
                    .variant(if current(*value) {
                        ButtonVariant::Outline
                    } else {
                        ButtonVariant::Ghost
                    })
                    .size(Size::Sm)
                    .app_class(Some("justify-start".into()))
                    .child(icon(type_icon(value)).size(px(14.0)))
                    .child(*label)
                    .on_press(move |_: &_| pick(*value))
            })
            .collect::<Vec<_>>(),
    )
}

/// The gear panel: the type's options, then the field's flags.
pub fn settings(
    read: impl Fn() -> DraftField + Copy + 'static,
    fields: Signal<Vec<DraftField>>,
    id: usize,
) -> impl IntoElement {
    let required = signal(read().required);
    let is_unique = signal(read().is_unique);
    let hidden = signal(read().hidden);
    let only_int = signal(option_bool(&read().options, "onlyInt"));
    let multiline = signal(option_bool(&read().options, "multiline"));
    let text_like = move || matches!(read().ty.as_str(), "text" | "editor" | "email" | "url");

    view()
        .flex_col()
        .gap_3()
        .p_3()
        .border_t_1()
        .border_color(move || theme().border)
        .child(when(
            move || matches!(read().ty.as_str(), "text" | "editor"),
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
                    read,
                    fields,
                    "Min length",
                    "min",
                    "No min limit",
                    true,
                ))
                .child(option_cell(
                    read,
                    fields,
                    "Max length",
                    "max",
                    "Default 5000",
                    true,
                ))
                .child(option_cell(
                    read,
                    fields,
                    "Validation pattern",
                    "pattern",
                    "e.g. ^[a-z0-9]+$",
                    false,
                ))
                .child(option_cell(
                    read,
                    fields,
                    "Autogenerate pattern",
                    "autogeneratePattern",
                    "e.g. [a-z0-9]{30}",
                    false,
                ))
        }))
        .child(when(
            move || read().ty == "number",
            move || {
                view()
                    .grid()
                    .grid_cols(2)
                    .gap_2()
                    .child(option_cell(read, fields, "Min", "min", "No min", true))
                    .child(option_cell(read, fields, "Max", "max", "No max", true))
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
            move || read().ty == "select",
            move || values_cell(read, fields),
        ))
        .child(option_cell(
            read,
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
                .gap_4()
                .pt_3()
                .border_t_1()
                .border_color(move || theme().border)
                .child(when(
                    move || {
                        matches!(
                            read().ty.as_str(),
                            "text" | "editor" | "email" | "url" | "select"
                        )
                    },
                    move || {
                        check_edit("Required", required, fields, id, |field| {
                            &mut field.required
                        })
                    },
                ))
                .child(check_edit("Unique", is_unique, fields, id, |field| {
                    &mut field.is_unique
                }))
                .child(check_edit("Hidden", hidden, fields, id, |field| {
                    &mut field.hidden
                }))
                .child(view().flex_1())
                .child(
                    button()
                        .variant(ButtonVariant::Ghost)
                        .size(Size::Sm)
                        .accessibility_label("Remove field")
                        .child(
                            icon(Lucide::Trash)
                                .size(px(14.0))
                                .text_color(move || theme().destructive),
                        )
                        .on_press(move |_: &_| {
                            fields.update(|all| all.retain(|field| field.id != id));
                        }),
                ),
        )
}

/// A tinted cell of the settings panel: a label over one control.
fn cell(label: &'static str, control: impl IntoElement) -> impl IntoElement {
    view()
        .flex_col()
        .gap_1()
        .rounded_md()
        .bg(move || theme().muted)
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
        .rounded_md()
        .bg(move || theme().muted)
        .p(px(6.0))
        .child(control)
}

fn checkbox_row(label: &'static str, checked: Signal<bool>) -> impl IntoElement {
    checkbox()
        .size(Size::Sm)
        .checked(move || checked.get())
        .on_change(move |next: &bool| checked.set(*next))
        .child(label)
}

/// A text option cell: the label, then an input that stores the option.
fn option_cell(
    read: impl Fn() -> DraftField + Copy + 'static,
    fields: Signal<Vec<DraftField>>,
    label: &'static str,
    key: &'static str,
    placeholder: &'static str,
    numeric: bool,
) -> impl IntoElement {
    let id = read().id;
    cell(
        label,
        input()
            .size(Size::Sm)
            .placeholder(placeholder)
            .value(move || Some(SharedString::from(option_text(&read().options, key))))
            .on_change(move |text: &String| {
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
    checkbox_row(label, checked)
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
    checkbox_row(label, checked)
}

/// The select field's allowed values, with add and remove rows.
fn values_cell(
    read: impl Fn() -> DraftField + Copy + 'static,
    fields: Signal<Vec<DraftField>>,
) -> impl IntoElement {
    let id = read().id;
    view()
        .flex_col()
        .gap_2()
        .rounded_md()
        .bg(move || theme().muted)
        .p(px(6.0))
        .child(
            text("Allowed values")
                .text_xs()
                .text_color(move || theme().muted_foreground),
        )
        .child(each(
            move || (0..values_of(&read().options).len()).collect::<Vec<_>>(),
            |index| *index,
            move |index, _| {
                let at = index.get();
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        input()
                            .variant(InputVariant::Unstyled)
                            .size(Size::Sm)
                            .flex_1()
                            .placeholder("value")
                            .value(move || {
                                Some(SharedString::from(
                                    values_of(&read().options)
                                        .get(at)
                                        .cloned()
                                        .unwrap_or_default(),
                                ))
                            })
                            .on_change(move |text: &String| {
                                let mut values = values_of(&read().options);
                                if let Some(value) = values.get_mut(at) {
                                    *value = text.to_owned();
                                    set_values(fields, id, values);
                                }
                            }),
                    )
                    .child(
                        button()
                            .variant(ButtonVariant::Ghost)
                            .size(Size::Sm)
                            .icon_only(true)
                            .accessibility_label("Remove value")
                            .child(icon(Lucide::X).size(px(14.0)))
                            .on_press(move |_: &_| {
                                let mut values = values_of(&read().options);
                                if at < values.len() {
                                    values.remove(at);
                                    set_values(fields, id, values);
                                }
                            }),
                    )
            },
        ))
        .child(
            button()
                .variant(ButtonVariant::Ghost)
                .size(Size::Sm)
                .app_class(Some("justify-start".into()))
                .child("Add value")
                .on_press(move |_: &_| {
                    let mut values = values_of(&read().options);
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
