//! `Combobox`: a text field that filters a list and chooses one value or
//! several, on `nsh/base`'s `Combobox` (the value and the query, the input
//! and its keys, the popup at the field or the sheet on touch screens, the
//! virtualized list, the combobox, listbox and option roles). The library
//! draws the field around the input (the field look), its chevron and
//! clear buttons, the chips of several values, and the list (as Select's,
//! `foundation::menu`) with the matched part of each title emphasized and,
//! with `creatable`, a row that makes the query a new value. API:
//! `docs/components/combobox.md`.

use std::rc::Rc;

use nsh_base::{
    ComboboxEvent as BaseComboboxEvent, OpenChangeReason, combobox as base_combobox,
    terminal::is_terminal,
};
use nsh_core::{
    element::{InputPartStyle, Renderer, Style, StyleRefinement, TextPartStyle, layout_rtl},
    keymap::When,
    prelude::*,
};

use crate::{
    SelectEntry, SelectItem,
    components::{
        button::BUTTON_GHOST_HOVER,
        dialog,
        input::{self, vertical_hit_slop},
    },
    foundation::{
        class::Classes,
        field::{
            self, INPUT_FOREGROUND, INPUT_PLACEHOLDER_FOREGROUND, INPUT_RING, Kind,
            field_button_frame, field_button_hover, field_button_press, field_button_radius,
            field_button_side, field_rest, popup_field_focus,
        },
        icon::{IconName, icon_size_token, icon_view, provide_text_color},
        labels::{self, Label},
        menu::{
            ListLook, MENU_ITEM_GAP, MENU_ITEM_MATCH_FONT_WEIGHT, empty_state, list_look,
            list_row_with, matched_title, title_text,
        },
        popup::{self, POPOVER_MARGIN, POPOVER_OFFSET},
        press::press_by,
        size::{Size, pointer},
        text_match,
        typography::{font_weight, line_height, medium},
    },
    theme::{
        Theme,
        seeds::SPACING,
        semantic::{
            BORDER_WIDTH, FOREGROUND, MUTED, MUTED_FOREGROUND, OPACITY_DISABLED, RING, RING_WIDTH,
            SCALE_ACTIVE_SM, TEXT_XS,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The chevron and the cross.
    COMBOBOX_ICON_FOREGROUND: Color = "combobox-icon-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// The list's greatest height.
    COMBOBOX_LIST_MAX_HEIGHT: Length = "combobox-list-max-height" => |t| t.length(SPACING) * 87.0,
    /// The words of an empty list.
    COMBOBOX_EMPTY_FOREGROUND: Color = "combobox-empty-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// A chip's fill.
    COMBOBOX_CHIP: Color = "combobox-chip" => |t| t.color(MUTED),
    /// A chip's text.
    COMBOBOX_CHIP_FOREGROUND: Color = "combobox-chip-foreground" => |t| t.color(FOREGROUND),
}

/// A chip's height in a field of `size`: a button's in the field
/// ([`field_button_side`]), so the chips sit 4 from the field's outer edge
/// on every side, concentric with its corners, and keep a one-row field at
/// its size; at least the chip's line of text.
fn chip_side(t: Theme, size: Size) -> Points {
    field_button_side(t, size).max(line_height(t.length(TEXT_XS)))
}

/// The props of [`Combobox`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ComboboxProps {
    /// The options, in order: a value and a title each, optionally
    /// disabled or in a group (adjacent items of one `group` show under a
    /// header with its title).
    #[prop(default)]
    pub items: Prop<Vec<SelectItem>>,
    /// Several values, shown as chips: a choice adds or removes its item
    /// and the list stays open. Read when it is made.
    #[prop(default)]
    pub multiple: Prop<bool>,
    /// The chosen values (controlled), one at most without `multiple`: the
    /// app sets them in `onChange`. Left out, the combobox keeps its own,
    /// from `defaultValue`.
    pub value: Prop<Option<Vec<SharedString>>>,
    /// The first value while `value` is left out.
    #[prop(default)]
    pub default_value: Prop<Vec<SharedString>>,
    /// What is typed (controlled), for an app that filters `items` itself:
    /// it sets it in `onQueryChange` (and resets it as it likes, in
    /// `onOpenChange`). Left out, the combobox keeps its own, which each
    /// opening starts at `defaultQuery`.
    pub query: Prop<Option<SharedString>>,
    /// The query each opening starts with.
    pub default_query: Prop<Option<SharedString>>,
    /// What the input shows while it is empty.
    pub placeholder: Prop<Option<SharedString>>,
    /// Its size (`xs`, `sm`, `md`, `lg`): the field's height, text, padding
    /// and icons, as an `Input` of that size, and the rows'.
    #[prop(default)]
    pub size: Prop<Size>,
    /// It does not open, takes no focus, and is dimmed. Or'ed with an
    /// enclosing `Field`'s or `FieldSet`'s.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// The app's checks reject the value: a red edge (and ring while
    /// focused). Or'ed with an enclosing `Field`'s.
    #[prop(default)]
    pub invalid: Prop<bool>,
    /// A button that clears the value, while one is set.
    #[prop(default)]
    pub cleanable: Prop<bool>,
    /// A last row, "Create “<query>”", while the query has text and no
    /// item's title is that text (ignoring case and the spaces at its
    /// ends): choosing it reports `onCreate` with the query, and the app
    /// adds the item (and its value, to choose it).
    #[prop(default)]
    pub creatable: Prop<bool>,
    /// The chevron button at the end, which opens and closes the list
    /// (hidden while the clear button shows). Read when it is made.
    #[prop(default = true)]
    pub show_trigger: Prop<bool>,
    /// Open (controlled): the app sets it in `onOpenChange`. Left out, the
    /// combobox keeps its own state.
    pub open: Prop<Option<bool>>,
    /// Open at first, while `open` is left out.
    #[prop(default)]
    pub default_open: Prop<bool>,
    /// Desktops: the side of the field the list opens on (`"bottom"` by
    /// default); the other one when only it has room.
    #[prop(default)]
    pub placement: Prop<Placement>,
    /// Desktops: how the list lines up with the field (`"start"` by
    /// default).
    #[prop(default = Align::Start)]
    pub align: Prop<Align>,
    /// A row's content in place of its title (then without the emphasis of
    /// the part the query matches): the library still draws the row and
    /// the check, and the create row. It gets what the item is, never its
    /// state.
    pub render_item: Prop<Option<Renderer<SelectEntry>>>,
    /// What the list shows while no item does; left out, "No items found."
    /// (`labels`, translatable).
    pub empty: Prop<Option<Slot>>,
    /// What screen readers call it (what the choice is about).
    pub accessibility_label: Prop<Option<SharedString>>,
    /// The id UI tests find the text input by, as `nsh/base`'s (the host's
    /// `testID` stays on the root). Read when the combobox is made.
    #[prop(rename = "inputTestID")]
    pub input_test_id: Prop<Option<SharedString>>,
    /// Tailwind classes of the text input.
    pub input_class: Prop<Option<SharedString>>,
    /// The inline style of the text input, over the library's look.
    #[prop(default)]
    pub input_style: Prop<InputPartStyle>,
    /// Tailwind classes of the chevron and the cross.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the chevron and the cross.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// Tailwind classes of each chip (`multiple`).
    pub chip_class: Prop<Option<SharedString>>,
    /// The inline style of each chip, over the library's look.
    #[prop(default)]
    pub chip_style: Prop<Style>,
    /// Tailwind classes of the popup (or sheet): they add to the library's
    /// look but cannot override what it sets inline (fill, edge, corners,
    /// shadow).
    pub content_class: Prop<Option<SharedString>>,
    /// The inline style of the popup (or sheet), over the library's look.
    #[prop(default)]
    pub content_style: Prop<Style>,
    /// Tailwind classes of each row: they add to the library's look (its
    /// highlight is a class too, which the app's follow).
    pub item_class: Prop<Option<SharedString>>,
    /// The inline style of each row, over the library's look.
    #[prop(default)]
    pub item_style: Prop<TextPartStyle>,
    /// Tailwind classes of each group header.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of each group header, over the library's look.
    #[prop(default)]
    pub label_style: Prop<Style>,
}

/// The events of a [`Combobox`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum ComboboxEvent {
    /// The value changed (a choice, a toggle, the clear button, a chip's
    /// remove button): the chosen values, which the app makes `value`.
    #[args(value)]
    Change(Vec<SharedString>),
    /// The list closed: the value then, once per opening.
    #[args(value)]
    Confirm(Vec<SharedString>),
    /// The query changed: the user typed, the combobox's own query went
    /// back to `defaultQuery` (opening, the list gone), or a choice or a
    /// created value emptied it (`multiple`). The app makes it `query` when
    /// it sets one.
    #[args(query)]
    QueryChange(SharedString),
    /// The create row was chosen (`creatable`): the query, without the
    /// spaces at its ends. The app adds the item, and its value to choose
    /// it; the combobox changes no value itself.
    #[args(query)]
    Create(SharedString),
    /// The user asks to open or close the list, with why: set `open` to
    /// follow it.
    #[args(open, reason)]
    OpenChange(bool, OpenChangeReason),
    /// The list is shown (a sheet once it came in).
    Open,
    /// The list is gone, after its exit (whoever closed it).
    Close,
    /// The user closed the list without a choice that closes it (Escape,
    /// back, a press outside).
    Cancel,
}

/// A combobox: a text field that filters a list as the user types and
/// chooses one value, or several shown as chips (`multiple`). The list
/// opens as a popup under the field on desktops and as a sheet at the
/// bottom on touch screens; its options are data (`items`), so a list of
/// thousands makes only the rows in view.
#[component]
pub fn Combobox(props: ComboboxProps, cx: Scope<ComboboxEvent>) -> impl IntoElement {
    // Not an item of a button group: its trigger and content do not join
    // one it is in (`button_group::clear`).
    crate::components::button_group::clear();
    provide_text_color();
    let t = theme();
    let size = move || props.size.get();
    // `nsh/base` gives no handle on its input: a label's press reaches
    // nothing (the docs' NSH gaps).
    let joined = field::join(cx.__host(), Kind::Inert, move || props.disabled.get());
    let disabled = computed(move || props.disabled.get() || joined.disabled());
    let invalid = move || props.invalid.get() || joined.invalid();
    // One line of text in the middle of a one-row field; chips wrap below
    // it.
    joined.report_first_line(move || t.length(input::height_token(size())) / 2.0);
    let multiple = props.multiple.get_untracked();
    // The value the chips and the checks show: the app's, else its own.
    let own = signal(props.default_value.get_untracked());
    let current = computed(move || props.value.get().unwrap_or_else(|| own.get()));
    let report = move |next: Vec<SharedString>| {
        if props.value.get_untracked().is_none() {
            own.set(next.clone());
        }
        cx.emit(ComboboxEvent::Change(next));
    };
    // Open, from the request to the end of the exit, the list counts among
    // the open popups (as Select's).
    let own_open = signal(props.default_open.get_untracked());
    let is_open = move || props.open.get().unwrap_or_else(|| own_open.get());
    let held = signal(false);
    effect(move || {
        if is_open() {
            held.set(true);
        }
    });
    effect(move || {
        if held.get() {
            untracked(popup::hold_open);
        }
    });

    // The query: the app's, else its own, which each opening starts at
    // `defaultQuery` and which goes back to it once the list is gone, as
    // `nsh/base`'s would. It is always passed to `nsh/base` controlled, so
    // the rows' emphasis and the create row read the query the rows are
    // filtered by (the docs' NSH gaps 10).
    let own_query = signal(SharedString::default());
    let query = computed(move || props.query.get().unwrap_or_else(|| own_query.get()));
    let default_query = move || props.default_query.get_untracked().unwrap_or_default();
    // Its own query set by the combobox (not typed): reported, so an app
    // watching it stays right.
    let reset_query = move |next: SharedString| {
        if props.query.get_untracked().is_some() || own_query.get_untracked() == next {
            return;
        }
        own_query.set(next.clone());
        cx.emit(ComboboxEvent::QueryChange(next));
    };
    // An opening the user asked for reset the query already (before what
    // they typed to open it); any other starts at the default too.
    let user_opened = stored(false);
    let was_open = stored(false);
    effect(move || {
        let now = is_open();
        if was_open.replace(now) || !now {
            return;
        }
        if !user_opened.replace(false) {
            untracked(|| reset_query(default_query()));
        }
    });
    // The create row: an item of the library's after the app's, while the
    // query has text no item's title is. Its value is one no app's can be
    // (NUL first), and changes after each use, so a second creation is a
    // change to `nsh/base` too.
    let creations = signal(0_u32);
    let create_value = move || SharedString::from(format!("{CREATE}{}", creations.get()));
    let items = computed(move || {
        if !props.creatable.get() {
            return props.items.get();
        }
        let query = query.get();
        let title = props.items.with(|items| create_title(items, &query));
        let mut items = props.items.get();
        if let Some(title) = title {
            items.push(SelectItem::new(create_value(), title));
        }
        items
    });

    let mut root = base_combobox()
        .items(Prop::from(items))
        .multiple(multiple)
        .value(move || Some(current.get()))
        .query(move || Some(query.get()))
        .default_query(props.default_query)
        .open(props.open)
        .default_open(props.default_open)
        .placeholder(props.placeholder)
        .cleanable(props.cleanable)
        .disabled(disabled)
        .accessibility_label(props.accessibility_label)
        // A `Field`'s error while it shows, else its description: read
        // after the input's name.
        .accessibility_described_by(move || joined.described_by())
        .input_test_id(props.input_test_id)
        .placement(props.placement)
        .align(props.align)
        .offset(move || t.length(POPOVER_OFFSET))
        .margin(move || t.length(POPOVER_MARGIN))
        .clear_button_accessibility_label(move || Some(labels::text(Label::Clear)))
        .on_change(move |value: &Vec<SharedString>| {
            let made = untracked(create_value);
            if value.contains(&made) {
                // The create row, chosen: no value of its own.
                let typed = SharedString::from(query.get_untracked().trim().to_owned());
                creations.update(|n| *n += 1);
                cx.emit(ComboboxEvent::Create(typed));
                if multiple {
                    match props.query.get_untracked() {
                        Some(_) => cx.emit(ComboboxEvent::QueryChange(SharedString::default())),
                        None => reset_query(SharedString::default()),
                    }
                }
                return;
            }
            report(without_create(value));
            // Several values: a choice empties the query, so the next one
            // is typed from the start (as after a creation).
            if multiple && !query.with_untracked(|q| q.is_empty()) {
                match props.query.get_untracked() {
                    Some(_) => cx.emit(ComboboxEvent::QueryChange(SharedString::default())),
                    None => reset_query(SharedString::default()),
                }
            }
        })
        .on_confirm(move |value: &Vec<SharedString>| {
            // After a creation `nsh/base`'s value may hold the create row's
            // until the app's comes: the value is the app's then.
            let value = match (value.iter().any(is_create), multiple) {
                (false, _) => value.clone(),
                (true, true) => without_create(value),
                (true, false) => current.get_untracked(),
            };
            cx.emit(ComboboxEvent::Confirm(value))
        })
        .on_query_change(move |typed: &SharedString| {
            if props.query.get_untracked().is_none() {
                own_query.set(typed.clone());
            }
            cx.emit(ComboboxEvent::QueryChange(typed.clone()))
        })
        .on_open_change(move |e: &BaseComboboxEvent| {
            if let BaseComboboxEvent::OpenChange(open, reason) = e {
                if *open {
                    // Before what was typed to open it, which follows.
                    user_opened.replace(true);
                    reset_query(default_query());
                }
                if props.open.get_untracked().is_none() {
                    own_open.set(*open);
                }
                cx.emit(ComboboxEvent::OpenChange(*open, *reason));
            }
        })
        .on_open(move || cx.emit(ComboboxEvent::Open))
        .on_close(move || {
            if !untracked(is_open) {
                held.set(false);
                reset_query(default_query());
            }
            cx.emit(ComboboxEvent::Close)
        })
        .on_cancel(move || cx.emit(ComboboxEvent::Cancel))
        // As wide as its parent, as Input; beside a label in a horizontal
        // field, an equal share of the row.
        .app_class(move || {
            Some(SharedString::from(if joined.in_row() {
                "w-full min-w-0 flex-1"
            } else {
                "w-full min-w-0"
            }))
        });
    if is_terminal() {
        // `nsh/base`'s terminal field and rows.
        root.__element().__props_mut().render_item = props.render_item;
        return root;
    }

    let chips = computed(move || multiple && current.with(|v| !v.is_empty()));
    let clear_shown = move || props.cleanable.get() && current.with(|v| !v.is_empty());
    let trigger_shown = move || props.show_trigger.get() && !clear_shown();
    let height = move || t.length(input::height_token(size()));
    let font_size = move || t.length(input::font_size_token(size()));
    let gap = move || t.length(SPACING) * 1.5;
    let chip_height = move || chip_side(t, size());
    root = root
        .items_center()
        .min_h(height)
        // Room at the end for a button (its inset from the outer edge, less
        // the field's edge), and around the chips.
        .pe(move || {
            if clear_shown() || trigger_shown() {
                field::field_button_inner_inset(t)
            } else {
                px(0.0)
            }
        })
        // Beside chips, the buttons' inset of 4 from the outer edge at the
        // start too, and the field grows as they wrap: its padding keeps
        // that inset above and below.
        .ps(move || {
            if chips.get() {
                field::field_button_inner_inset(t)
            } else {
                px(0.0)
            }
        })
        .py(move || {
            if chips.get() {
                field::field_button_inner_inset(t)
            } else {
                px(0.0)
            }
        })
        .cursor(Cursor::Default)
        .opacity(move || {
            if disabled.get() {
                t.number(OPACITY_DISABLED)
            } else {
                1.0
            }
        });
    // The field look, its focus while the input inside has it: the edge,
    // and the ring only while the list is closed (`popup_field_focus`).
    root = field_rest(root, t, invalid)
        .focus_within(move |s| popup_field_focus(s, t, invalid, is_open));
    root = crate::foundation::motion::transition_all(root, t);
    // `nsh/base` gives no handle on its input: the field's focus is
    // watched on the combobox's node, which holds the input.
    let field = element_ref();
    root = root.element_ref(&field);
    let focused = signal(false);
    field.on_focus_in(move || focused.set(true));
    field.on_focus_out(move || focused.set(false));
    // Escape in the field closes a dialog around it at once; its list,
    // open, takes Escape first.
    dialog::escape_from_field(move || focused.get());
    if props.show_trigger.get_untracked() {
        root = root.trigger_button(
            button(
                t,
                size,
                IconName::ChevronDown,
                props.icon_class,
                props.icon_style,
            )
            .style_when(move || !trigger_shown(), |s| s.hidden()),
        );
    }
    root = root.clear_button(
        icon_view(t, || IconName::X, move || t.length(icon_size_token(size())))
            .text_color(move || t.color(COMBOBOX_ICON_FOREGROUND))
            .app_class(props.icon_class)
            .inline_style(move || props.icon_style.get()),
    );
    if multiple {
        let active = chip_keys(focused, current, query, disabled, report);
        root = root.prefix(chip_row(
            props.clone(),
            t,
            current,
            chips,
            report,
            disabled,
            active,
        ));
    }
    // The app's `empty` inherits the words' color and size, as Select's.
    root = root.empty(empty_state(t, COMBOBOX_EMPTY_FOREGROUND, props.empty));
    let input_style = move || {
        let s = StyleRefinement::default().flex_1();
        // Beside chips, a chip's height (the chips set the field's); else
        // the field's.
        let s = if chips.get() {
            s.h(chip_height())
        } else {
            s.self_stretch()
        };
        let s = s
            .min_w(if multiple {
                t.length(SPACING) * 16.0
            } else {
                px(0.0)
            })
            .ms(if chips.get() { gap() } else { px(0.0) })
            .ps(if chips.get() {
                px(0.0)
            } else {
                t.length(input::padding_token(size()))
            })
            .pe(if clear_shown() || trigger_shown() {
                px(0.0)
            } else {
                t.length(input::padding_token(size()))
            })
            .text_size(font_size())
            .line_height(line_height(font_size()))
            .text_color(t.color(INPUT_FOREGROUND))
            .placeholder_color(t.color(INPUT_PLACEHOLDER_FOREGROUND));
        InputPartStyle::from(Style::from(s).then(&Style::from(props.input_style.get())))
    };
    let clear_style =
        move || Style::from(field_button_frame(StyleRefinement::default(), t, size()));
    {
        let parts = root.__element().__props_mut();
        parts.input_class = props.input_class;
        parts.input_style = Prop::from(IntoReactive::<InputPartStyle>::into_reactive(input_style));
        parts.clear_button_style = Prop::from(IntoReactive::<Style>::into_reactive(clear_style));
        parts.clear_button_class = Prop::from(IntoReactive::<Option<SharedString>>::into_reactive(
            move || Some(field_button_hover(Classes::new(), t).build()),
        ));
    }
    let look = ListLook {
        size: props.size,
        chosen: Rc::new(move |value: &SharedString| current.with(|c| c.contains(value))),
        render_item: props.render_item,
        items,
        title_weight: Some(MENU_ITEM_MATCH_FONT_WEIGHT),
        max_height: Some(COMBOBOX_LIST_MAX_HEIGHT),
        keep_check_room: multiple,
        content_class: props.content_class,
        content_style: props.content_style,
        item_class: props.item_class,
        item_style: props.item_style,
        label_class: props.label_class,
        label_style: props.label_style,
    };
    // The rows: the titles with their matched part, and the create row
    // (the library's, even beside the app's `renderItem`).
    let row = list_row_with(t, look.clone(), matched_title(t, query));
    let row = move |entry: &SelectEntry| {
        if is_create(&entry.value) {
            create_row(t, props.size, query.get_untracked())
        } else {
            row(entry)
        }
    };
    list_look!(root, t, look, row);
    root
}

/// What the create row's value starts with: a NUL, which no app's value
/// holds.
const CREATE: &str = "\u{0}create:";

/// Whether `value` is the create row's.
fn is_create(value: &SharedString) -> bool {
    value.starts_with(CREATE)
}

/// `value` without the create row's.
fn without_create(value: &[SharedString]) -> Vec<SharedString> {
    value.iter().filter(|v| !is_create(v)).cloned().collect()
}

/// The create row's title for `query`, while it has text no item's title
/// is (ignoring case and the spaces at the ends): "Create “<query>”"
/// (`labels`). It holds the query as typed, so `nsh/base`'s filter keeps
/// it; screen readers read it.
fn create_title(items: &[SelectItem], query: &str) -> Option<SharedString> {
    let wanted = query.trim().to_lowercase();
    if wanted.is_empty()
        || items
            .iter()
            .any(|i| i.title.trim().to_lowercase() == wanted)
    {
        return None;
    }
    let (before, after) = create_words();
    let title = format!("{before}{query}{after}");
    // A translation that loses the query still keeps the row.
    Some(if text_match::matches(&title, query) {
        title.into()
    } else {
        format!("{title} {query}").into()
    })
}

/// The create row's words before and after the query: `labels`' `create`
/// split at `{query}`, else the words and the query in quotes.
fn create_words() -> (String, String) {
    let words = labels::text(Label::Create);
    match words.split_once("{query}") {
        Some((before, after)) => (before.to_owned(), after.to_owned()),
        None => (format!("{words} “"), "”".to_owned()),
    }
}

/// The create row's content: a plus where the titles start, then the
/// words with the query (without the spaces at its ends) in the match
/// weight, cut with an ellipsis.
fn create_row(t: Theme, size: Prop<Size>, query: SharedString) -> View {
    let (before, after) = create_words();
    let side = move || t.length(icon_size_token(size.get()));
    let words = text("")
        .child(text(SharedString::from(before)))
        .child(
            text(SharedString::from(query.trim().to_owned()))
                .font_weight(font_weight(t, MENU_ITEM_MATCH_FONT_WEIGHT)),
        )
        .child(text(SharedString::from(after)));
    view()
        .flex_row()
        .items_center()
        .gap(move || t.length(MENU_ITEM_GAP))
        .child(icon_view(t, || IconName::Plus, side))
        .child(title_text(words))
}

/// The chips' keys (`multiple`), bound while the input has the focus,
/// nothing is typed and there are chips: Backspace removes the last chip
/// (or the active one), Left makes the chip before the active one (the
/// last at first) active, Right the one after it (past the last, the
/// input again), Delete removes the active one. The keyboard focus stays
/// in the input; the active chip is drawn as focused. Typing, the focus
/// leaving and the chips going end it. `focused`: the field has the
/// focus. Returns the active chip's index.
fn chip_keys(
    focused: Signal<bool>,
    current: Memo<Vec<SharedString>>,
    query: Memo<SharedString>,
    disabled: Memo<bool>,
    report: impl Fn(Vec<SharedString>) + Copy + 'static,
) -> Signal<Option<usize>> {
    let active = signal(None::<usize>);
    effect(move || {
        if !focused.get() {
            untracked(|| active.set(None));
        }
    });
    effect(move || {
        if !query.with(|q| q.is_empty()) {
            untracked(|| active.set(None));
        }
    });
    effect(move || {
        let count = current.with(Vec::len);
        untracked(|| {
            if active.get().is_some_and(|at| at >= count) {
                active.set(count.checked_sub(1));
            }
        });
    });
    let remove = move |at: usize| {
        let mut next = current.get_untracked();
        if at < next.len() {
            next.remove(at);
            report(next);
        }
    };
    effect(move || {
        if !focused.get()
            || disabled.get()
            || !query.with(|q| q.is_empty())
            || current.with(Vec::is_empty)
        {
            return;
        }
        // Over the input's own keys, which do nothing with no text.
        let bind = |key: &str, act: Rc<dyn Fn(usize, Option<usize>)>| {
            on_key_with(
                key,
                KeyOptions {
                    when: When::Always,
                    repeat: true,
                    ..Default::default()
                },
                move |_| {
                    let count = current.with_untracked(Vec::len);
                    if count > 0 {
                        act(count, active.get_untracked());
                    }
                },
            );
        };
        bind(
            "backspace",
            Rc::new(move |count, at| match at {
                None => remove(count - 1),
                Some(at) => {
                    remove(at);
                    // The chip before it, else the next one (now first).
                    active.set(if at > 0 {
                        Some(at - 1)
                    } else if count > 1 {
                        Some(0)
                    } else {
                        None
                    });
                }
            }),
        );
        bind(
            "delete",
            Rc::new(move |count, at| {
                if let Some(at) = at {
                    remove(at);
                    // The chip after it (now at its place), else the input.
                    active.set((at + 1 < count).then_some(at));
                }
            }),
        );
        // Right to left, the chip before is to the right.
        let (back, forth) = if layout_rtl() {
            ("right", "left")
        } else {
            ("left", "right")
        };
        bind(
            back,
            Rc::new(move |count, at| {
                active.set(Some(at.map_or(count - 1, |at| at.saturating_sub(1))))
            }),
        );
        bind(
            forth,
            Rc::new(move |count, at| {
                active.set(at.and_then(|at| (at + 1 < count).then_some(at + 1)))
            }),
        );
    });
    active
}

/// The chevron button: a square of the field with the ghost button's
/// hover, holding the icon.
fn button(
    t: Theme,
    size: impl Fn() -> Size + Copy + 'static,
    name: IconName,
    icon_class: Prop<Option<SharedString>>,
    icon_style: Prop<Style>,
) -> View {
    view()
        .style_with(move |s| field_button_frame(s, t, size()))
        .hit_slop(move || vertical_hit_slop(t, field_button_side(t, size())))
        .hover(move |s| s.bg(move || t.color(BUTTON_GHOST_HOVER)))
        .active(move |s| field_button_press(s, t))
        .child(
            icon_view(t, move || name, move || t.length(icon_size_token(size())))
                .text_color(move || t.color(COMBOBOX_ICON_FOREGROUND))
                .app_class(icon_class)
                .inline_style(move || icon_style.get()),
        )
}

/// The chips of several values, before the input: a row that wraps within
/// the room the input leaves, one chip per value with a remove button.
fn chip_row(
    props: ComboboxProps,
    t: Theme,
    current: Memo<Vec<SharedString>>,
    shown: Memo<bool>,
    report: impl Fn(Vec<SharedString>) + Copy + 'static,
    disabled: Memo<bool>,
    active: Signal<Option<usize>>,
) -> impl IntoElement {
    let title_of = move |value: &SharedString| {
        props.items.with(|items| {
            items
                .iter()
                .find(|i| i.value == *value)
                .map(|i| i.title.clone())
                .unwrap_or_else(|| value.clone())
        })
    };
    let chip_height = move || chip_side(t, props.size.get());
    let gap = move || t.length(SPACING) * 1.5;
    view()
        .flex_row()
        .flex_wrap()
        .flex_shrink(1.0)
        .min_w(px(0.0))
        .gap(gap)
        .style_when(move || !shown.get(), |s| s.hidden())
        .child(each(
            move || current.get(),
            |value: &SharedString| value.clone(),
            move |value: ReadSignal<SharedString>, _| {
                let title = computed(move || title_of(&value.get()));
                // The chip the keys reached (`chip_keys`).
                let lit = computed(move || {
                    active
                        .get()
                        .is_some_and(|at| value.with(|v| current.with(|c| c.get(at) == Some(v))))
                });
                let remove = {
                    move || {
                        let value = value.get_untracked();
                        if disabled.get_untracked() {
                            return;
                        }
                        let next: Vec<SharedString> = current
                            .get_untracked()
                            .into_iter()
                            .filter(|v| *v != value)
                            .collect();
                        report(next);
                    }
                };
                view()
                    .flex_row()
                    .items_center()
                    .min_w(px(0.0))
                    .h(chip_height)
                    .ps(gap)
                    // Concentric with the field's corners, as its buttons are.
                    .rounded(move || field_button_radius(t))
                    .bg(move || t.color(COMBOBOX_CHIP))
                    // Drawn as focused: the field's ring; on touch screens
                    // an edge in `ring`, as a field's focus colors its edge.
                    .style_with(move |s| {
                        if !lit.get() {
                            s
                        } else if pointer() {
                            s.ring(t.length(RING_WIDTH)).ring_color(t.color(INPUT_RING))
                        } else {
                            s.ring(t.length(BORDER_WIDTH)).ring_color(t.color(RING))
                        }
                    })
                    .app_class(props.chip_class)
                    .inline_style(move || props.chip_style.get())
                    .child(
                        text(move || title.get())
                            .truncate()
                            .text_size(move || t.length(TEXT_XS))
                            .line_height(move || line_height(t.length(TEXT_XS)))
                            .font_weight(medium(t))
                            .text_color(move || t.color(COMBOBOX_CHIP_FOREGROUND)),
                    )
                    .child(
                        view()
                            .role(AccessibilityRole::Button)
                            .label(move || {
                                SharedString::from(format!(
                                    "{} {}",
                                    labels::text(Label::Remove),
                                    title.get()
                                ))
                            })
                            .focusable(false)
                            .disabled(disabled)
                            .size(chip_height)
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .hit_slop(move || vertical_hit_slop(t, chip_height()))
                            .opacity(0.5)
                            .hover(|s| s.opacity(1.0))
                            // Held: as under the pointer (a touch screen's
                            // only feedback), with a small control's sink.
                            .active(move |s| press_by(s.opacity(1.0), t, SCALE_ACTIVE_SM, || false))
                            .on_press(remove)
                            .child(
                                icon_view(t, || IconName::X, move || t.length(TEXT_XS))
                                    .text_color(move || t.color(COMBOBOX_CHIP_FOREGROUND)),
                            ),
                    )
            },
        ))
}
