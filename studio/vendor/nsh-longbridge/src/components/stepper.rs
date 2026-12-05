//! `Stepper` and `StepperItem`: the steps of a flow and where the user is
//! in it. Each step a numbered (or icon) circle with a label and an
//! optional description, done / current / upcoming from the stepper's
//! `step`, an error look from the item's `invalid`, and a line to the next
//! step; in a row or a column. With `selectable`, a done step takes a press
//! that reports it. `nsh/base` has no counterpart. API:
//! `docs/components/stepper.md`.

use std::{cell::Cell, rc::Rc};

use nsh_core::{
    AccessibilityCurrent,
    element::{Style, TextPartStyle, layout_rtl},
    geometry::Axis,
    prelude::*,
};

use crate::{
    foundation::{
        class::Classes,
        focus::focus_ring,
        icon::{IconName, icon_view, provide_text_color},
        labels::{self, Label},
        motion,
        press::press_by,
        size::hit_slop,
        typography::{label_or_as_is, line_height, medium},
    },
    theme::{
        Theme,
        seeds::SPACING,
        semantic::{
            BORDER, BORDER_WIDTH, DESTRUCTIVE, DESTRUCTIVE_FOREGROUND, FONT_SIZE_MD, FONT_SIZE_SM,
            FONT_SIZE_XS, FOREGROUND, ICON_SIZE_SM, MUTED, MUTED_FOREGROUND, PRIMARY,
            PRIMARY_FOREGROUND, RING, RING_OPACITY, SCALE_ACTIVE,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The indicator's width and height: a circle.
    STEPPER_INDICATOR_SIZE: Length = "stepper-indicator-size" => |t| t.length(SPACING) * 6.0,
    /// An upcoming step's indicator fill.
    STEPPER_INDICATOR: Color = "stepper-indicator" => |t| t.color(MUTED),
    /// An upcoming step's number or icon.
    STEPPER_INDICATOR_FOREGROUND: Color = "stepper-indicator-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// The current step's indicator fill.
    STEPPER_CURRENT_INDICATOR: Color = "stepper-current-indicator" => |t| t.color(PRIMARY),
    /// The current step's number or icon.
    STEPPER_CURRENT_INDICATOR_FOREGROUND: Color = "stepper-current-indicator-foreground" => |t| t.color(PRIMARY_FOREGROUND),
    /// A done step's indicator fill.
    STEPPER_DONE_INDICATOR: Color = "stepper-done-indicator" => |t| t.color(STEPPER_CURRENT_INDICATOR),
    /// A done step's check.
    STEPPER_DONE_INDICATOR_FOREGROUND: Color = "stepper-done-indicator-foreground" => |t| t.color(STEPPER_CURRENT_INDICATOR_FOREGROUND),
    /// A done step's indicator fill under the pointer, while it can be
    /// pressed (`selectable`). An `invalid` done step's is
    /// `stepper-indicator-invalid` at the same 90%.
    STEPPER_DONE_INDICATOR_HOVER: Color = "stepper-done-indicator-hover" => |t| t.color(STEPPER_DONE_INDICATOR).opacity(0.9),
    /// An `invalid` step's indicator fill.
    STEPPER_INDICATOR_INVALID: Color = "stepper-indicator-invalid" => |t| t.color(DESTRUCTIVE),
    /// An `invalid` step's cross.
    STEPPER_INDICATOR_INVALID_FOREGROUND: Color = "stepper-indicator-invalid-foreground" => |t| t.color(DESTRUCTIVE_FOREGROUND),
    /// The line from a step not yet done to the next one.
    STEPPER_CONNECTOR: Color = "stepper-connector" => |t| t.color(BORDER),
    /// The line from a done step to the next one.
    STEPPER_DONE_CONNECTOR: Color = "stepper-done-connector" => |t| t.color(STEPPER_DONE_INDICATOR),
    /// The line's thickness.
    STEPPER_CONNECTOR_WIDTH: Length = "stepper-connector-width" => |t| t.length(BORDER_WIDTH) * 2.0,
    /// The space between the indicator and the text, and between a
    /// horizontal line and what it joins (half of it at a vertical line's
    /// ends).
    STEPPER_GAP: Length = "stepper-gap" => |t| t.length(SPACING) * 2.0,
    /// The space between the steps of a vertical stepper.
    STEPPER_ITEM_GAP: Length = "stepper-item-gap" => |t| t.length(SPACING) * 6.0,
    /// A step's label.
    STEPPER_LABEL_FOREGROUND: Color = "stepper-label-foreground" => |t| t.color(FOREGROUND),
    /// A step's description.
    STEPPER_DESCRIPTION_FOREGROUND: Color = "stepper-description-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// The focus ring around a step that can be pressed.
    STEPPER_RING: Color = "stepper-ring" => |t| t.color(RING).opacity(t.number(RING_OPACITY)),
}

/// The group a step's trigger names, so its indicator shows the trigger's
/// hover.
const TRIGGER_GROUP: &str = "nlb-stepper-trigger";

/// Where a step is in the flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Done,
    Current,
    Upcoming,
}

/// What a `Stepper` gives its items.
#[derive(Clone, Copy)]
struct StepperContext {
    step: Prop<u32>,
    orientation: Prop<Axis>,
    selectable: Prop<bool>,
    /// The `step` of each item there now, in no order.
    steps: Signal<Vec<u32>>,
    cx: Scope<StepperEvent>,
}

/// The props of [`Stepper`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct StepperProps {
    /// The current step, from 1 (controlled: the app sets it, in its own
    /// Next and Back buttons and in `onChange`). The steps below it are
    /// done; one past the last step shows every step done.
    pub step: Prop<u32>,
    /// The steps in a row (`"horizontal"`) or in a column
    /// (`"vertical"`): a narrow window's stepper can turn to a column.
    #[prop(default = Axis::Horizontal)]
    pub orientation: Prop<Axis>,
    /// The done steps can be pressed (and focused) to go back to them,
    /// reported by `onChange`; the current step is focusable too, the
    /// upcoming ones never.
    #[prop(default)]
    pub selectable: Prop<bool>,
    /// The `StepperItem`s, in their order.
    pub children: Prop<Children>,
}

/// The events of a [`Stepper`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum StepperEvent {
    /// The user pressed a done step of a `selectable` stepper: the step to
    /// go back to, which the app makes `step` (or not, to refuse it).
    #[args(step)]
    Change(u32),
}

/// A stepper: the steps of a flow ([`StepperItem`]s) in a row or a
/// column, those before `step` done, the one at it current, joined by
/// lines. A `group` for screen readers, named by `accessibilityLabel`.
#[component]
pub fn Stepper(props: StepperProps, cx: Scope<StepperEvent>) -> impl IntoElement {
    provide_context(StepperContext {
        step: props.step,
        orientation: props.orientation,
        selectable: props.selectable,
        steps: signal(Vec::new()),
        cx,
    });
    // `w-full`: as wide as its parent, also in a row. A class, so the
    // app's class goes over it.
    view()
        .role(AccessibilityRole::Group)
        .style_with(move |s| {
            if props.orientation.get() == Axis::Vertical {
                s.flex_col()
            } else {
                s.flex_row().items_start()
            }
        })
        .app_class(Some(SharedString::from("w-full")))
        .child(props.children)
}

/// The props of [`StepperItem`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct StepperItemProps {
    /// Its number: the steps of a stepper are 1 to n, each once, in
    /// order. Shown in its indicator and compared with the stepper's
    /// `step`; the highest is the count screen readers hear and the last
    /// step.
    pub step: Prop<u32>,
    /// An icon in place of its number while it is current or upcoming; a
    /// done step shows a check and an `invalid` one a cross either way.
    pub icon: Prop<Option<IconName>>,
    /// A line under its label.
    pub description: Prop<Option<SharedString>>,
    /// The step has an error (the app's checks of its fields failed): a
    /// cross in the destructive color, announced as invalid.
    #[prop(default)]
    pub invalid: Prop<bool>,
    /// Tailwind classes of the indicator: the circle with the number or
    /// the icon.
    pub indicator_class: Prop<Option<SharedString>>,
    /// The inline style of the indicator.
    #[prop(default)]
    pub indicator_style: Prop<Style>,
    /// Tailwind classes of the label: the text a string child is in.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Tailwind classes of the description.
    pub description_class: Prop<Option<SharedString>>,
    /// The inline style of the description.
    #[prop(default)]
    pub description_style: Prop<TextPartStyle>,
    /// Its label: a string, or anything else.
    pub children: Prop<Children>,
}

/// One step of a [`Stepper`]: its indicator (its number or icon, a check
/// once done, a cross while `invalid`), its label and description, and the
/// line to the next step (none after the last). Screen readers hear it as
/// one element, "Step 2 of 3" after its name, the current one as the
/// current step.
#[component]
pub fn StepperItem(props: StepperItemProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    provide_text_color();
    let t = theme();
    let stepper = use_context::<StepperContext>();
    if stepper.is_none() && cfg!(debug_assertions) {
        log::warn!("a `StepperItem` is outside a `Stepper`: it shows as upcoming");
    }
    if let Some(s) = stepper {
        register(s.steps, props.step);
    }
    let vertical = move || stepper.is_some_and(|s| s.orientation.get() == Axis::Vertical);
    let place = computed(move || match stepper {
        Some(s) => {
            let (me, current) = (props.step.get(), s.step.get());
            if me < current {
                Place::Done
            } else if me == current {
                Place::Current
            } else {
                Place::Upcoming
            }
        }
        None => Place::Upcoming,
    });
    // The highest step: the count, and the last step's number (the
    // steps are 1 to n; with a gap, a step's number still never exceeds
    // the count).
    let count = computed(move || match stepper {
        Some(s) => s
            .steps
            .with(|v| v.iter().copied().max())
            .unwrap_or(0)
            .max(props.step.get()),
        None => props.step.get(),
    });
    let last = computed(move || props.step.get() >= count.get());
    // Focusable (a done step and the current one, so the focus stays on a
    // step the user went back to).
    let pressable = computed(move || {
        stepper.is_some_and(|s| s.selectable.get()) && place.get() != Place::Upcoming
    });
    // Reports its press, and shows the hover and the press for it: a done
    // step, `invalid` or not.
    let goes_back = computed(move || pressable.get() && place.get() == Place::Done);
    let invalid = move || props.invalid.get();

    let side = move || t.length(STEPPER_INDICATOR_SIZE);
    let number_size = move || t.length(FONT_SIZE_XS);
    let icon_side = move || t.length(ICON_SIZE_SM);
    let indicator = motion::transition_all(
        view()
            .flex_row()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .font_weight(medium(t))
            .tabular_nums()
            .accessibility_elements_hidden(true)
            .app_class(move || {
                Some(
                    indicator_class(
                        t,
                        place.get(),
                        props.invalid.get(),
                        goes_back.get(),
                        number_size(),
                    )
                    .then(props.indicator_class.get()),
                )
            })
            .inline_style(move || props.indicator_style.get()),
        t,
    )
    .child(dynamic(move || {
        let mark = if props.invalid.get() {
            Some(IconName::X)
        } else if place.get() == Place::Done {
            Some(IconName::Check)
        } else {
            props.icon.get()
        };
        match mark {
            Some(name) => icon_view(t, move || name, icon_side).into_element(),
            None => text(move || props.step.get().to_string()).into_element(),
        }
    }));

    let label_size = move || t.length(FONT_SIZE_MD);
    let description_size = move || t.length(FONT_SIZE_SM);
    // The label's first line centered on the indicator.
    let text_top = move || ((side() - line_height(label_size())) / 2.0).max(px(0.0));
    let words = view()
        .flex_col()
        .min_w(px(0.0))
        .pt(text_top)
        .children_each(props.children, move |child, _| {
            label_or_as_is(child, || {
                text("")
                    .font_weight(medium(t))
                    .app_class(move || {
                        Some(
                            Classes::new()
                                .push("whitespace-nowrap")
                                .color("", "text", t.color(STEPPER_LABEL_FOREGROUND))
                                .length("", "text", label_size())
                                .length("", "leading", line_height(label_size()))
                                .then(props.label_class.get()),
                        )
                    })
                    .inline_style(move || Style::from(props.label_style.get()))
            })
        })
        .child(dynamic(move || {
            props.description.get().map(|words| {
                text(words)
                    .app_class(move || {
                        Some(
                            Classes::new()
                                .color("", "text", t.color(STEPPER_DESCRIPTION_FOREGROUND))
                                .length("", "text", description_size())
                                .length("", "leading", line_height(description_size()))
                                .then(props.description_class.get()),
                        )
                    })
                    .inline_style(move || Style::from(props.description_style.get()))
            })
        }));

    // What screen readers say after the step's name.
    let position = move || {
        let key = if place.get() == Place::Done {
            Label::StepOfCompleted
        } else {
            Label::StepOf
        };
        SharedString::from(
            labels::text(key)
                .replace("{step}", &props.step.get().to_string())
                .replace("{count}", &count.get().to_string()),
        )
    };
    let trigger = view()
        .flex_row()
        .items_start()
        .gap(move || t.length(STEPPER_GAP))
        .rounded(move || side() / 2.0)
        .group_named(TRIGGER_GROUP)
        .accessible(true)
        .role(move || {
            if pressable.get() {
                AccessibilityRole::Button
            } else {
                AccessibilityRole::None
            }
        })
        .accessibility_description(position)
        .accessibility_state(move || AccessibilityState {
            current: (place.get() == Place::Current).then_some(AccessibilityCurrent::Step),
            invalid: invalid(),
            ..AccessibilityState::default()
        })
        .focusable(move || pressable.get())
        // A touch screen's 44 points, short of the next step's slop:
        // half the room between two steps (two `stepper-gap`s around a
        // line in a row, `stepper-item-gap` in a column).
        .hit_slop(move || {
            if !pressable.get() {
                return EdgeInsets::default();
            }
            let slop = hit_slop(t, side());
            if vertical() {
                let room = t.length(STEPPER_ITEM_GAP) / 2.0;
                EdgeInsets {
                    top: slop.top.min(room),
                    bottom: slop.bottom.min(room),
                    ..slop
                }
            } else {
                let room = t.length(STEPPER_GAP);
                EdgeInsets {
                    left: slop.left.min(room),
                    right: slop.right.min(room),
                    ..slop
                }
            }
        })
        .on_press(move || {
            if let Some(s) = stepper
                && goes_back.get_untracked()
            {
                s.cx.emit(StepperEvent::Change(props.step.get_untracked()));
            }
        })
        .active(move |s| press_by(s, t, SCALE_ACTIVE, move || !goes_back.get()))
        .focus_visible(move |s| focus_ring(s, t, move || t.color(STEPPER_RING), None))
        .cursor(Cursor::Default)
        .child(indicator)
        .child(words);
    let trigger = motion::transition_all(trigger, t);

    let line = move || t.length(STEPPER_CONNECTOR_WIDTH);
    let connector_color = move || {
        if place.get() == Place::Done {
            t.color(STEPPER_DONE_CONNECTOR)
        } else {
            t.color(STEPPER_CONNECTOR)
        }
    };
    let gap = move || t.length(STEPPER_GAP);
    // Horizontal: between the text and the next indicator, at the
    // indicator's middle, growing so the lines share the room the steps
    // leave. Vertical: under the indicator's center, from just below it to
    // just above the next step's, beside the description and through the
    // gap; from the start edge, the right one in a right-to-left layout
    // (`left` and `right` are physical).
    let connector = view()
        .rounded_full()
        .bg(connector_color)
        .accessibility_elements_hidden(true)
        .style_with(move |s| {
            let (side, line, gap) = (side(), line(), gap());
            let s = if vertical() {
                let inset = (side - line) / 2.0;
                let s = s.absolute();
                let s = if layout_rtl() {
                    s.right(inset)
                } else {
                    s.left(inset)
                };
                s.top(side + gap / 2.0).bottom(gap / 2.0).w(line)
            } else {
                s.flex_1()
                    .min_w(px(0.0))
                    .h(line)
                    .mt((side - line) / 2.0)
                    .mx(gap)
            };
            if last.get() { s.hidden() } else { s }
        });
    view()
        .min_w(px(0.0))
        .style_with(move |s| {
            if vertical() {
                let s = s.flex_col().relative();
                if last.get() {
                    s
                } else {
                    s.pb(t.length(STEPPER_ITEM_GAP))
                }
            } else {
                let s = s.flex_row().items_start();
                if last.get() {
                    s.flex_none()
                } else {
                    s.flex_auto()
                }
            }
        })
        .child(trigger)
        .child(connector)
}

/// Keeps `step` in `steps` while the item is there, following its
/// changes.
fn register(steps: Signal<Vec<u32>>, step: Prop<u32>) {
    let held: Rc<Cell<Option<u32>>> = Rc::new(Cell::new(None));
    effect({
        let held = held.clone();
        move || {
            let now = step.get();
            let before = held.replace(Some(now));
            untracked(|| {
                steps.update(|v| {
                    if let Some(old) = before
                        && let Some(at) = v.iter().position(|&n| n == old)
                    {
                        v.swap_remove(at);
                    }
                    v.push(now);
                })
            });
        }
    });
    cleanup(move || {
        // The stepper may go first (a page taken down whole): its list is
        // gone then, nothing to take back.
        if let Some(old) = held.get()
            && let Some(mut v) = untracked(|| steps.try_get())
            && let Some(at) = v.iter().position(|&n| n == old)
        {
            v.swap_remove(at);
            steps.try_set(v);
        }
    });
}

/// The indicator's look as classes, before the app's `indicatorClass`:
/// its size and circle, its fill and content color by its place (the
/// error's over any), its number's type, and a done step's fill under the
/// pointer while it can be pressed (`goes_back`).
fn indicator_class(
    t: Theme,
    place: Place,
    invalid: bool,
    goes_back: bool,
    number_size: Points,
) -> Classes {
    let (fill, foreground) = if invalid {
        (
            STEPPER_INDICATOR_INVALID,
            STEPPER_INDICATOR_INVALID_FOREGROUND,
        )
    } else {
        match place {
            Place::Done => (STEPPER_DONE_INDICATOR, STEPPER_DONE_INDICATOR_FOREGROUND),
            Place::Current => (
                STEPPER_CURRENT_INDICATOR,
                STEPPER_CURRENT_INDICATOR_FOREGROUND,
            ),
            Place::Upcoming => (STEPPER_INDICATOR, STEPPER_INDICATOR_FOREGROUND),
        }
    };
    let c = Classes::new()
        .push("rounded-full")
        .length("", "size", t.length(STEPPER_INDICATOR_SIZE))
        .color("", "bg", t.color(fill))
        .color("", "text", t.color(foreground))
        .length("", "text", number_size)
        .length("", "leading", line_height(number_size));
    if !goes_back {
        return c;
    }
    let hover = if invalid {
        t.color(STEPPER_INDICATOR_INVALID).opacity(0.9)
    } else {
        t.color(STEPPER_DONE_INDICATOR_HOVER)
    };
    c.color(&format!("group-hover/{TRIGGER_GROUP}"), "bg", hover)
}
