//! `NumberInput`: a number typed or stepped with buttons and keys, on
//! `nsh/base`'s `NumberInput` (what the field takes as the user types, the
//! step and its decimals, `min` / `max`, the spin button keys, the
//! `spinbutton` role and its value). The library draws its row with
//! foundation's field look, the steppers' squares and icons and the
//! affixes' muted text, and adds `size`, `invalid` and joining a `Field`.
//! API: `docs/components/number-input.md`.

use nsh_base::{
    NumberInput as BaseNumberInput, NumberInputApi as BaseNumberInputApi, number_input as base,
};
use nsh_core::{
    element::{InputPartStyle, Style, StyleRefinement, component_ref},
    prelude::*,
};

use super::{
    button::BUTTON_GHOST_HOVER,
    dialog,
    input::{font_size_token, height_token, padding_token},
    input_group::{self, INPUT_GROUP_ADDON_FOREGROUND},
};
use crate::{
    foundation::{
        class::Classes,
        field::{
            self, INPUT_FOREGROUND, INPUT_PLACEHOLDER_FOREGROUND, Joined, Kind, field_button_frame,
            field_button_inner_inset, field_button_radius, field_button_side, field_focus,
            field_rest,
        },
        field_ref::FieldRef,
        icon::{
            IconName, icon_size_here, icon_size_token, icon_view, provide_icon_size,
            provide_text_color,
        },
        motion,
        size::Size,
        typography::line_height,
    },
    theme::{
        Theme,
        semantic::{MUTED_FOREGROUND, OPACITY_DISABLED, SCALE_ACTIVE_SM},
        theme,
    },
    tokens,
};

tokens! {
    /// The steppers' icons: the minus and the plus, the chevrons with
    /// `controlsRight`.
    NUMBER_INPUT_ICON_FOREGROUND: Color = "number-input-icon-foreground" => |t| t.color(MUTED_FOREGROUND),
}

/// The props of [`NumberInput`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct NumberInputProps {
    /// The value (controlled): a number, or `null` for an empty field. The
    /// app sets the one `onChange` reports; whenever it sets one the input
    /// did not report, the field shows it. The input is controlled from the
    /// first number given; until then it keeps its own, from
    /// `defaultValue`.
    pub value: Prop<Option<f64>>,
    /// The value at first while `value` is not set (default none: an empty
    /// field).
    pub default_value: Prop<Option<f64>>,
    /// The smallest value (default none). Steps stop at it; a typed value
    /// below it is held to it when the field is left or Return pressed.
    pub min: Prop<Option<f64>>,
    /// The largest value (default none); one below `min` is `min`. As
    /// `min`, from above.
    pub max: Prop<Option<f64>>,
    /// How far a step goes (default `1`): a button, Up / Down, a screen
    /// reader's increment and decrement. Page Up / Page Down go ten steps.
    /// One that is not a positive number is `1`.
    #[prop(default = 1.0)]
    pub step: Prop<f64>,
    /// Its size (`xs`, `sm`, `md`, `lg`): the field's height, text and
    /// padding, its buttons and icons, together (Input's sizes).
    #[prop(default)]
    pub size: Prop<Size>,
    /// No typing, steps or focus, at half opacity. Or'ed with an enclosing
    /// `Field`'s or `FieldSet`'s.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// The number can be focused, selected and copied but not changed, by
    /// typing or by steps; the buttons are disabled. It looks as at rest.
    #[prop(default)]
    pub readonly: Prop<bool>,
    /// The app's checks reject the value: a destructive edge (and ring
    /// while focused). Or'ed with an enclosing `Field`'s.
    #[prop(default)]
    pub invalid: Prop<bool>,
    /// Shown while the field is empty (the app's words).
    pub placeholder: Prop<Option<SharedString>>,
    /// Both buttons in a column after the field, a chevron up over a
    /// chevron down, the number at the start; else a minus before the
    /// field and a plus after it, the number centered. Read when the input
    /// is made.
    #[prop(default)]
    pub controls_right: Prop<bool>,
    /// Content before the number, inside the buttons: a currency sign, an
    /// icon. Muted, at the field's text and icon size.
    pub prefix: Prop<Option<Slot>>,
    /// Content after the number, inside the buttons: a unit (`kg`, `%`).
    /// As `prefix`.
    pub suffix: Prop<Option<Slot>>,
    /// What screen readers call the field. Set it even beside a visible
    /// label: a label does not name its field for screen readers.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Tailwind classes of the text field, after the library's (its text
    /// alignment: `text-right`).
    pub input_class: Prop<Option<SharedString>>,
    /// The inline style of the text field, merged after the library's:
    /// its text styles too (`color`, `fontSize`, `placeholderColor`).
    #[prop(default)]
    pub input_style: Prop<InputPartStyle>,
    /// Tailwind classes of the decrement button, after the library's:
    /// `hover:`, `active:` while pressed, `disabled:` at `min`.
    pub decrement_button_class: Prop<Option<SharedString>>,
    /// The inline style of the decrement button, merged after the
    /// library's.
    #[prop(default)]
    pub decrement_button_style: Prop<Style>,
    /// Tailwind classes of the increment button, after the library's;
    /// `disabled:` at `max`.
    pub increment_button_class: Prop<Option<SharedString>>,
    /// The inline style of the increment button, merged after the
    /// library's.
    #[prop(default)]
    pub increment_button_style: Prop<Style>,
    /// Tailwind classes of the column holding both buttons with
    /// `controlsRight`.
    pub controls_class: Prop<Option<SharedString>>,
    /// The inline style of the controls column, merged after the
    /// library's.
    #[prop(default)]
    pub controls_style: Prop<Style>,
}

/// The events of a [`NumberInput`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum NumberInputEvent {
    /// The number changed (typing, a step, a screen reader's increment or
    /// decrement, the field left with a value out of range): the number
    /// the field reads as, `null` while it reads as none (empty, `-`).
    /// While the user types it may be outside `min` / `max`; leaving the
    /// field or Return holds it to them and reports that.
    #[args(value)]
    Change(Option<f64>),
    /// Return in the field: its value, held to `min` and `max`.
    #[args(value)]
    Submit(Option<f64>),
    /// The field took the keyboard focus.
    Focus,
    /// The field lost the keyboard focus (its value is held to `min` and
    /// `max` first).
    Blur,
}

/// The methods of a [`NumberInput`]'s ref.
pub struct NumberInputApi {
    inner: ComponentRef<BaseNumberInput>,
    disabled: Prop<bool>,
    joined: Joined,
}

#[methods]
impl NumberInputApi {
    /// Takes the keyboard focus into the field (showing the software
    /// keyboard): a form moving the focus to a field it found invalid.
    /// Nothing while disabled.
    pub fn focus(&self) {
        if !self.disabled.get_untracked() && !untracked(|| self.joined.disabled()) {
            focus_field(self.inner);
        }
    }
}

/// Moves the keyboard focus into the field of `nsh/base`'s input, which
/// leaves a disabled one unfocused.
fn focus_field(inner: ComponentRef<BaseNumberInput>) {
    if let Some(api) = inner.api::<BaseNumberInputApi>() {
        api.focus();
    }
}

/// A field for a number with buttons that step it: a quantity, a price, a
/// size. A minus and a plus at its ends (with `controlsRight`, a column of
/// chevrons after the number), the field look around it all, four sizes,
/// an invalid state, read-only and disabled.
#[component(methods = NumberInputApi)]
pub fn NumberInput(props: NumberInputProps, cx: Scope<NumberInputEvent>) -> impl IntoElement {
    let t = theme();
    let size = move || props.size.get();
    provide_icon_size(size);
    provide_text_color();
    let inner = component_ref::<BaseNumberInput>();
    // A label's press focuses the field through `nsh/base`'s ref (it gives
    // no handle on the field itself: the docs' NSH gaps 3).
    let joined = field::join(
        cx.__host(),
        Kind::activate(move || focus_field(inner), || false),
        move || props.disabled.get(),
    );
    let disabled = computed(move || props.disabled.get() || joined.disabled());
    let invalid = move || props.invalid.get() || joined.invalid();
    let height = move || t.length(height_token(size()));
    // One line of text in the middle.
    joined.report_first_line(move || height() / 2.0);
    cx.methods(NumberInputApi {
        inner,
        disabled: props.disabled,
        joined,
    });
    let focused = signal(false);
    // Escape in the field closes a dialog around it at once.
    dialog::escape_from_field(move || focused.get());
    let right = props.controls_right.get_untracked();

    let font_size = move || t.length(font_size_token(size()));
    let pad = move || t.length(padding_token(size()));
    let gap = move || input_group::gap(t, size());
    let inset = move || field_button_inner_inset(t);
    let side = move || field_button_side(t, size());
    let has_prefix = move || props.prefix.with(Option::is_some);
    let has_suffix = move || props.suffix.with(Option::is_some);

    let root = base()
        .component_ref(&inner)
        .value(props.value)
        .default_value(props.default_value)
        .min(props.min)
        .max(props.max)
        .step(props.step)
        .disabled(move || disabled.get())
        .readonly(props.readonly)
        .placeholder(props.placeholder)
        .accessibility_label(props.accessibility_label)
        // A `Field`'s error while it shows, else its description: read
        // after the field's name.
        .accessibility_described_by(move || joined.described_by())
        .controls_right(right)
        .on_change(move |value: &Option<f64>| cx.emit(NumberInputEvent::Change(*value)))
        .on_submit(move |value: &Option<f64>| cx.emit(NumberInputEvent::Submit(*value)))
        .on_focus(move || {
            focused.set(true);
            cx.emit(NumberInputEvent::Focus)
        })
        .on_blur(move || {
            focused.set(false);
            cx.emit(NumberInputEvent::Blur)
        })
        .prefix(affix(props.prefix, inner, disabled, move || {
            match (has_prefix(), right) {
                (false, _) => (px(0.0), px(0.0)),
                // At the field's padding, before the number.
                (true, true) => (pad(), px(0.0)),
                // Its gap from the minus.
                (true, false) => (gap(), px(0.0)),
            }
        }))
        .suffix(affix(props.suffix, inner, disabled, move || {
            if has_suffix() {
                (px(0.0), gap())
            } else {
                (px(0.0), px(0.0))
            }
        }))
        .decrement_button(stepper(
            if right {
                IconName::ChevronDown
            } else {
                IconName::Minus
            },
            right,
        ))
        .increment_button(stepper(
            if right {
                IconName::ChevronUp
            } else {
                IconName::Plus
            },
            right,
        ))
        // As wide as its parent, as Input; beside a label in a horizontal
        // field, an equal share of the row. Classes, so the app's `class`
        // sets another width.
        .app_class(move || {
            Some(SharedString::from(if joined.in_row() {
                "w-full min-w-0 flex-1"
            } else {
                "w-full min-w-0"
            }))
        })
        .flex_row()
        .items_center()
        .h(height)
        // The buttons' inset from the outer edge, less the field's edge: at
        // both ends, or at the end beside the column.
        .ps(move || if right { px(0.0) } else { inset() })
        .pe(inset)
        .cursor(Cursor::Default)
        .opacity(move || {
            if disabled.get() {
                t.number(OPACITY_DISABLED)
            } else {
                1.0
            }
        });
    // The field look, its focus while the field inside has it.
    let mut root = motion::transition_all(
        field_rest(root, t, invalid).focus_within(move |s| field_focus(s, t, invalid)),
        t,
    );

    // The parts: `nsh/base` takes their styles built once from Rust, so
    // the library's look is a binding on its part props, the app's style
    // merged after it; what a class of the app's may change is a class
    // made from the resolved tokens, before the app's.
    let input_style = move || {
        let start = match (right, has_prefix()) {
            (true, false) => pad(),
            _ => gap(),
        };
        let s = StyleRefinement::default()
            .flex_1()
            .self_stretch()
            .min_w(px(0.0))
            .ps(start)
            .pe(gap())
            .bg(AdaptiveColor::TRANSPARENT)
            .text_size(font_size())
            .text_color(t.color(INPUT_FOREGROUND))
            .placeholder_color(t.color(INPUT_PLACEHOLDER_FOREGROUND));
        InputPartStyle::from(Style::from(s).then(&Style::from(props.input_style.get())))
    };
    let input_class = move || {
        // Between a minus and a plus the number reads as a stepper's,
        // centered; beside the column it starts as an `Input`'s text.
        Some(
            Classes::new()
                .push_if(!right, "text-center")
                .then(props.input_class.get()),
        )
    };
    let button_style = move |app: Prop<Style>| {
        move || {
            let s = StyleRefinement::default();
            let s = if right {
                // Half the column, the field buttons' corners.
                s.w_full()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .rounded(field_button_radius(t))
            } else {
                field_button_frame(s, t, size())
            };
            Style::from(s).then(&app.get())
        }
    };
    let button_class = move |app: Prop<Option<SharedString>>| {
        move || Some(button_classes(t, disabled.get()).then(app.get()))
    };
    let controls_style = move || {
        let s = StyleRefinement::default()
            .flex_col()
            .flex_shrink_0()
            .h(side())
            .w(side() * 0.75);
        Style::from(s).then(&props.controls_style.get())
    };
    {
        let parts = root.__element().__props_mut();
        parts.input_style = Prop::from(IntoReactive::<InputPartStyle>::into_reactive(input_style));
        parts.input_class = Prop::from(IntoReactive::<Option<SharedString>>::into_reactive(
            input_class,
        ));
        parts.decrement_button_style = Prop::from(IntoReactive::<Style>::into_reactive(
            button_style(props.decrement_button_style),
        ));
        parts.increment_button_style = Prop::from(IntoReactive::<Style>::into_reactive(
            button_style(props.increment_button_style),
        ));
        parts.decrement_button_class =
            Prop::from(IntoReactive::<Option<SharedString>>::into_reactive(
                button_class(props.decrement_button_class),
            ));
        parts.increment_button_class =
            Prop::from(IntoReactive::<Option<SharedString>>::into_reactive(
                button_class(props.increment_button_class),
            ));
        parts.controls_style = Prop::from(IntoReactive::<Style>::into_reactive(controls_style));
        parts.controls_class = props.controls_class;
    }
    root
}

/// A stepper's look as a class, before the app's: its text color, which
/// its icon takes (so the app's `text-*` recolors it), and the hover and
/// press of the field's other buttons (a select's
/// clear button, a combobox's chevron): the ghost button's fill under the
/// pointer and while pressed, a small control's sink (none with reduced
/// motion); none of it while disabled. Where a step does nothing (at a
/// bound, read-only) it dims, unless the whole input is `disabled` and
/// dimmed already.
fn button_classes(t: Theme, disabled: bool) -> Classes {
    let fill = t.color(BUTTON_GHOST_HOVER);
    let c = Classes::new()
        .color("", "text", t.color(NUMBER_INPUT_ICON_FOREGROUND))
        .color("enabled:hover", "bg", fill)
        .color("enabled:active", "bg", fill)
        .number(
            "motion-safe:enabled:active",
            "scale",
            t.number(SCALE_ACTIVE_SM),
        );
    if disabled {
        c
    } else {
        c.number("disabled", "opacity", t.number(OPACITY_DISABLED))
    }
}

/// A stepper's icon: a minus or a plus at the input's icon size; a
/// chevron at the `xs` icon size in a column's half-height button. Drawn
/// in `currentColor`: its button's text color.
fn stepper(name: IconName, right: bool) -> impl IntoElement {
    let t = theme();
    let size = icon_size_here();
    icon_view(
        t,
        move || name,
        move || t.length(icon_size_token(if right { Size::Xs } else { size.get() })),
    )
}

/// The box around a prefix or a suffix: the app's content in the affixes'
/// muted color at the field's text size, `pad` (start, end) around it
/// while it is there. A press on it focuses the field, as on an input
/// group's addon.
fn affix(
    slot: Prop<Option<Slot>>,
    inner: ComponentRef<BaseNumberInput>,
    disabled: Memo<bool>,
    pad: impl Fn() -> (Points, Points) + Copy + 'static,
) -> impl IntoElement {
    let t = theme();
    let size = icon_size_here();
    let font_size = move || t.length(font_size_token(size.get()));
    view()
        // Its words are read one by one; it is none itself.
        .accessible(false)
        .focusable(false)
        .on_press(move || {
            if !disabled.get_untracked() {
                focus_field(inner);
            }
        })
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .self_stretch()
        .ps(move || pad().0)
        .pe(move || pad().1)
        .text_color(move || t.color(INPUT_GROUP_ADDON_FOREGROUND))
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .whitespace_nowrap()
        .select_none()
        // A press here edits the field: the I-beam, as over the field; the
        // arrow while it is disabled.
        .cursor(Cursor::Text)
        .style_when(move || disabled.get(), |s| s.cursor(Cursor::Default))
        .child(slot.place(|s| s.flex_row().items_center()))
}

/// Rust: `label().html_for(quantity)` with `quantity` this input's ref.
impl From<ComponentRef<NumberInput>> for FieldRef {
    fn from(r: ComponentRef<NumberInput>) -> Self {
        FieldRef::lazy(move || r.node())
    }
}

nsh_core::static_reactive!(FieldRef: ComponentRef<NumberInput>);
