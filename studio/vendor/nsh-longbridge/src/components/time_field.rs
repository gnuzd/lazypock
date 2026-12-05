//! `TimeField`: the library's time field on `nsh/base`'s `TimeField` (the
//! segments, their keys and presses, the native field under them that
//! owns the keyboard and what screen readers know, the value, `min` and
//! `max`). The library draws the field look on its root and the segments'
//! look. `DatePicker`'s time row is drawn by the same functions here
//! ([`field_style`], [`field_class`], [`segment_style`], [`segment_class`],
//! [`separator_style`], [`hour_cycle_or_users`]). API:
//! `docs/components/time-field.md`.

use nsh_base::time_field as base_time_field;
use nsh_core::{
    element::{ElementTarget, Style, TextPartStyle, locale_settings},
    prelude::*,
};

pub use nsh_base::{HourCycle, TimeOfDay, TimePrecision};

use crate::{
    components::input,
    foundation::{
        class::Classes,
        field::{
            self, INPUT_BACKGROUND, INPUT_BORDER, INPUT_BORDER_FOCUS, INPUT_BORDER_INVALID,
            INPUT_BORDER_WIDTH, INPUT_FOREGROUND, INPUT_PLACEHOLDER_FOREGROUND, INPUT_RADIUS,
            INPUT_RING, INPUT_RING_INVALID, INPUT_RING_WIDTH, INPUT_SHADOW, Kind,
        },
        labels::{self, Label},
        menu::{MENU_ITEM_FOCUS, MENU_ITEM_FOCUS_FOREGROUND},
        motion, shadow,
        size::{Size, pointer},
        typography::line_height,
    },
    theme::{
        Theme, Token, kind,
        semantic::{OPACITY_DISABLED, RADIUS_XS},
        theme,
    },
    tokens,
};

tokens! {
    /// The fill of the segment the keys edit: the menu's row highlight.
    TIME_FIELD_SEGMENT_FOCUS: Color = "time-field-segment-focus" => |t| t.color(MENU_ITEM_FOCUS),
    /// The text of the segment the keys edit.
    TIME_FIELD_SEGMENT_FOCUS_FOREGROUND: Color = "time-field-segment-focus-foreground" => |t| t.color(MENU_ITEM_FOCUS_FOREGROUND),
}

/// The props of [`TimeField`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TimeFieldProps {
    /// The time (controlled), `"HH:MM"` or `"HH:MM:SS"`, 24-hour: the app
    /// owns it and sets it in `onChange`. Without it the field keeps its
    /// own.
    pub value: Prop<Option<TimeOfDay>>,
    /// The time at first, while `value` is not set (default `00:00`).
    #[prop(default)]
    pub default_value: Prop<TimeOfDay>,
    /// The earliest time (default none): a step that would go before it
    /// lands on it, and a typed time before it is held to it. Ignored with
    /// a `max` earlier than it.
    pub min: Prop<Option<TimeOfDay>>,
    /// The latest time (default none). As `min`, from above.
    pub max: Prop<Option<TimeOfDay>>,
    /// The smallest unit it edits (default `"minute"`): `09:30`, or
    /// `09:30:15` with `"second"`.
    #[prop(default)]
    pub precision: Prop<TimePrecision>,
    /// How it counts the hours: `"h23"` (00 to 23) or `"h12"` (12 to 11,
    /// with AM / PM); left out, the user's (12-hour where the user's
    /// settings are).
    pub hour_cycle: Prop<Option<HourCycle>>,
    /// Its size (`xs`, `sm`, `md`, `lg`): height, text and padding change
    /// together, as an `Input`'s.
    #[prop(default)]
    pub size: Prop<Size>,
    /// No focus and no editing, at half opacity. Or'ed with an enclosing
    /// `Field`'s or `FieldSet`'s.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// The app's checks reject the time: a destructive edge (and ring
    /// while focused). Or'ed with an enclosing `Field`'s.
    #[prop(default)]
    pub invalid: Prop<bool>,
    /// What screen readers call the field: "Time" (the library's `time`
    /// label) when left out.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// The element whose text describes the field for screen readers (its
    /// error or help line), on the native field inside, not the root: over
    /// an enclosing `Field`'s description or error.
    pub accessibility_described_by: Prop<Option<ElementTarget>>,
    /// Tailwind classes of each segment (hours, minutes, seconds, AM /
    /// PM): `focus:` on the edited one while the field has the focus,
    /// `disabled:` with the field.
    pub segment_class: Prop<Option<SharedString>>,
    /// The inline style of each segment, over the library's look.
    #[prop(default)]
    pub segment_style: Prop<TextPartStyle>,
    /// Tailwind classes of each `:` between the numbers.
    pub separator_class: Prop<Option<SharedString>>,
    /// The inline style of each `:`, over the library's look.
    #[prop(default)]
    pub separator_style: Prop<TextPartStyle>,
}

/// The events of a [`TimeField`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum TimeFieldEvent {
    /// The user changed the time: `"HH:MM"`, or `"HH:MM:SS"` with seconds,
    /// 24-hour. A `value` the app sets is never reported.
    #[args(value)]
    Change(TimeOfDay),
}

/// A time of day typed or stepped a segment at a time: the hour, the
/// minute, with `precision="second"` the second, on a 12-hour clock AM /
/// PM, in a field that looks like an `Input`. Digits, Up / Down, `a` / `p`
/// and Backspace edit the selected segment; Left / Right and Tab move
/// between them; a press selects one.
#[component]
pub fn TimeField(props: TimeFieldProps, cx: Scope<TimeFieldEvent>) -> impl IntoElement {
    let t = theme();
    // `nsh/base`'s field keeps its native field to itself: a label's press
    // cannot focus it (the spec's NSH gaps 1).
    let joined = field::join(cx.__host(), Kind::Inert, move || props.disabled.get());
    let disabled = move || props.disabled.get() || joined.disabled();
    let invalid = move || props.invalid.get() || joined.invalid();
    // One line of text in the middle.
    joined.report_first_line(move || t.length(input::height_token(props.size.get())) / 2.0);
    let mut el = base_time_field()
        .value(props.value)
        .default_value(props.default_value)
        .min(props.min)
        .max(props.max)
        .precision(props.precision)
        .hour_cycle(move || hour_cycle_or_users(props.hour_cycle.get()))
        .disabled(disabled)
        .accessibility_label(move || {
            Some(
                props
                    .accessibility_label
                    .get()
                    .unwrap_or_else(|| labels::text(Label::Time)),
            )
        })
        .accessibility_described_by(move || {
            props
                .accessibility_described_by
                .get()
                .or_else(|| joined.described_by())
        })
        .segment_class(move || {
            Some(segment_class(
                t,
                TIME_FIELD_SEGMENT_FOCUS,
                TIME_FIELD_SEGMENT_FOCUS_FOREGROUND,
                props.segment_class.get(),
            ))
        })
        .separator_class(move || Some(separator_class(t, props.separator_class.get())))
        .on_change(move |value: &TimeOfDay| cx.emit(TimeFieldEvent::Change(*value)))
        // The field look as classes, so the app's `class` (merged after
        // them) overrides any of it; the edge and ring change over
        // `duration`, as the other fields'. As wide as its segments where a
        // column stretches its children (`w-fit`); beside a label in a
        // horizontal field it shrinks with the row.
        .app_class(move || {
            let fit = if joined.in_row() {
                "w-fit min-w-0 shrink"
            } else {
                "w-fit"
            };
            Some(
                field_classes(t, props.size.get(), invalid())
                    .push("transition-all ease-in-out")
                    .push(&format!("duration-[{}ms]", motion::duration(t).round()))
                    .push(fit)
                    .build(),
            )
        })
        // The shadow, an inline style as every component's (the app's
        // `style` goes over it).
        .inline_style(move || field_shadow(t, Style::default()));
    let parts = el.__element().__props_mut();
    parts.segment_style = props.segment_style;
    parts.separator_style = props.separator_style;
    el
}

/// `hour_cycle`, else the user's: 12-hour where `localeSettings()` says
/// so, else 24-hour (`nsh/base`'s default is 24-hour).
pub(crate) fn hour_cycle_or_users(hour_cycle: Option<HourCycle>) -> HourCycle {
    hour_cycle.unwrap_or_else(|| {
        if locale_settings().hour_cycle.twelve_hour() {
            HourCycle::H12
        } else {
            HourCycle::H23
        }
    })
}

/// A time field's shadow (the field look's, an inline style as every
/// component's shadow), then the app's style.
pub(crate) fn field_shadow(t: Theme, app: Style) -> Style {
    shadow::shadow(t, shadow::level(t.number(INPUT_SHADOW))).then(&app)
}

/// A time field's look at `size` as classes, which the app's classes
/// placed after them override: the field look's height, padding, corners,
/// edge (`invalid`'s while the app rejects the time), fill, text and its
/// size, the focus edge and (with a pointer) ring while the native field
/// inside has the focus (`focus-within:`), the disabled opacity. Its
/// shadow is [`field_shadow`].
pub(crate) fn field_classes(t: Theme, size: Size, invalid: bool) -> Classes {
    let (border, focus, ring) = if invalid {
        (
            INPUT_BORDER_INVALID,
            INPUT_BORDER_INVALID,
            INPUT_RING_INVALID,
        )
    } else {
        (INPUT_BORDER, INPUT_BORDER_FOCUS, INPUT_RING)
    };
    let font_size = t.length(input::font_size_token(size));
    let mut class = Classes::new()
        .push("relative items-center whitespace-nowrap cursor-default")
        .length("", "h", t.length(input::height_token(size)))
        .length("", "px", t.length(input::padding_token(size)))
        .length("", "rounded", t.length(INPUT_RADIUS))
        .length("", "border", t.length(INPUT_BORDER_WIDTH))
        .color("", "bg", t.color(INPUT_BACKGROUND))
        .color("", "text", t.color(INPUT_FOREGROUND))
        .length("", "text", font_size)
        .length("", "leading", line_height(font_size))
        .color("", "border", t.color(border))
        .color("focus-within", "border", t.color(focus));
    if pointer() {
        class = class
            .length("focus-within", "ring", t.length(INPUT_RING_WIDTH))
            .color("focus-within", "ring", t.color(ring));
    }
    class.number("disabled", "opacity", t.number(OPACITY_DISABLED))
}

/// The segments' classes: their look (padding 2 at the sides, corners
/// `radius-xs`, tabular figures) and the edited one's highlight in
/// `focus` and `foreground` (`focus:`, which `nsh/base` projects on it);
/// then the app's, which override them.
pub(crate) fn segment_class(
    t: Theme,
    focus: Token<kind::Color>,
    foreground: Token<kind::Color>,
    app: Option<SharedString>,
) -> SharedString {
    Classes::new()
        .push("tabular-nums")
        .length("", "px", px(2.0))
        .length("", "rounded", t.length(RADIUS_XS))
        .color("focus", "bg", t.color(focus))
        .color("focus", "text", t.color(foreground))
        .then(app)
}

/// The `:` between the segments' classes: the placeholder's color; then
/// the app's, which override it.
pub(crate) fn separator_class(t: Theme, app: Option<SharedString>) -> SharedString {
    Classes::new()
        .color("", "text", t.color(INPUT_PLACEHOLDER_FOREGROUND))
        .then(app)
}
