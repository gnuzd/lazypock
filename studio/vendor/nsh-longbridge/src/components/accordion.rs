//! `Accordion`, `AccordionItem`, `AccordionTrigger` and `AccordionPanel`:
//! stacked sections that expand and collapse, on `nsh/base`'s accordion
//! (the open items' values, one or several open, the heading, button and
//! region roles, the panel's reveal). This library adds the look: the
//! dividers, the title row with its turning chevron, the content's padding
//! and text, and the reveal's timing as tokens. API:
//! `docs/components/accordion.md`.

use std::time::Duration;

use nsh_base::{
    accordion as base_accordion, accordion_header as base_header, accordion_item as base_item,
    accordion_panel as base_panel, accordion_trigger as base_trigger,
};
use nsh_core::{
    element::{Spring, Style, TextPartStyle},
    prelude::*,
};

use crate::{
    foundation::{
        class::Classes,
        focus::focus_ring,
        icon::{IconName, icon_size_token, icon_view, provide_text_color},
        size::Size,
        typography::{label_or_as_is, line_height, medium},
    },
    theme::{
        Theme,
        seeds::{DURATION, SPACING},
        semantic::{
            BORDER, BORDER_WIDTH, FOREGROUND, MUTED_FOREGROUND, OPACITY_DISABLED, RADIUS_MD, RING,
            RING_OPACITY, TEXT_SM,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The divider between items.
    ACCORDION_BORDER: Color = "accordion-border" => |t| t.color(BORDER),
    /// The space above and below a trigger's title.
    ACCORDION_TRIGGER_PADDING_Y: Length = "accordion-trigger-padding-y" => |t| t.length(SPACING) * 4.0,
    /// A trigger's corner radius (its focus ring's).
    ACCORDION_TRIGGER_RADIUS: Length = "accordion-trigger-radius" => |t| t.length(RADIUS_MD),
    /// A trigger's text size: Tailwind's `text-sm`.
    ACCORDION_TRIGGER_FONT_SIZE: Length = "accordion-trigger-font-size" => |t| t.length(TEXT_SM),
    /// A trigger's focus ring.
    ACCORDION_TRIGGER_RING: Color = "accordion-trigger-ring" => |t| t.color(RING).opacity(t.number(RING_OPACITY)),
    /// A trigger's chevron.
    ACCORDION_TRIGGER_ICON_FOREGROUND: Color = "accordion-trigger-icon-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// The content's text size: Tailwind's `text-sm`.
    ACCORDION_PANEL_FONT_SIZE: Length = "accordion-panel-font-size" => |t| t.length(TEXT_SM),
    /// The space below the content, above the divider.
    ACCORDION_PANEL_PADDING_BOTTOM: Length = "accordion-panel-padding-bottom" => |t| t.length(SPACING) * 4.0,
    /// The chevron's turn and the reveal spring's response, in
    /// milliseconds.
    ACCORDION_DURATION: Number = "accordion-duration" => |t| t.number(DURATION) * 4.0 / 3.0,
    /// 1 animates the chevron and the content's height; 0 shows them at
    /// once.
    ACCORDION_ANIMATE: Number = "accordion-animate" => |t| t.value(1.0),
}

/// What an item finds of its accordion.
#[derive(Clone, Copy)]
struct AccordionContext {
    value: Prop<Vec<SharedString>>,
    disabled: Prop<bool>,
}

/// What a trigger and a panel find of their item.
#[derive(Clone, Copy)]
struct ItemContext {
    open: Memo<bool>,
    /// The item or its accordion is disabled.
    disabled: Memo<bool>,
}

/// The group a trigger names, for its label's underline under the pointer.
const TRIGGER_GROUP: &str = "group/nlb-accordion-trigger";

/// Whether the accordion animates here: `accordion-animate` is not 0, its
/// duration is above 0, and motion is not reduced.
fn animated(t: Theme) -> bool {
    t.number(ACCORDION_ANIMATE) != 0.0 && t.number(ACCORDION_DURATION) > 0.0 && !reduce_motion()
}

/// The props of [`Accordion`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct AccordionProps {
    /// The open items' values. The app owns them (`nsh/base`'s accordion
    /// is controlled only): a trigger's press reports the next ones with
    /// `onChange`, and the accordion shows the ones the app passes back.
    #[prop(default)]
    pub value: Prop<Vec<SharedString>>,
    /// Several items open at once: opening one leaves the others open.
    /// Without it, opening an item closes the one that was.
    #[prop(default)]
    pub multiple: Prop<bool>,
    /// Every item disabled: no trigger takes presses.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// The [`AccordionItem`]s, direct children (the last one has no
    /// divider).
    pub children: Prop<Children>,
}

/// The events of an [`Accordion`]: `nsh/base`'s, passed on.
#[derive(Debug, Clone, PartialEq, Event)]
pub enum AccordionEvent {
    /// A trigger was pressed (a click, a tap, Space or Return, a screen
    /// reader's activation): the open items' values as they would be. An
    /// open item's value leaves the list; a closed one's joins it, or,
    /// without `multiple`, replaces it. It runs before anything changes:
    /// set `value` to follow it.
    #[args(value)]
    Change(Vec<SharedString>),
}

/// An accordion: stacked sections that each expand and collapse under a
/// title (an FAQ, the groups of a settings page), one open at a time or,
/// with `multiple`, several, divided by lines. The app holds the open
/// items' values (`value`, `onChange`). Screen readers hear a group of
/// headings, each with a button that says whether its section is
/// expanded.
#[component]
pub fn Accordion(props: AccordionProps, cx: Scope<AccordionEvent>) -> impl IntoElement {
    let t = theme();
    provide_text_color();
    provide_context(AccordionContext {
        value: props.value,
        disabled: props.disabled,
    });
    base_accordion()
        .value(props.value)
        .multiple(props.multiple)
        .disabled(props.disabled)
        .on_change(move |value: &Vec<SharedString>| cx.emit(AccordionEvent::Change(value.clone())))
        .flex_col()
        .text_color(move || t.color(FOREGROUND))
        .child(props.children)
}

/// The props of [`AccordionItem`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct AccordionItemProps {
    /// What identifies the item in the accordion's `value`: the app's,
    /// never its title.
    pub value: Prop<SharedString>,
    /// Its trigger takes no presses, and screen readers say it is dimmed;
    /// it stays open or closed as the accordion's `value` says.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Its [`AccordionTrigger`] and [`AccordionPanel`].
    pub children: Prop<Children>,
}

/// One section of an [`Accordion`]: an [`AccordionTrigger`] that opens and
/// closes it and the [`AccordionPanel`] shown while it is open, with a
/// divider below it (none on the last item). Open while the accordion's
/// `value` holds its `value`; outside an accordion it stays closed.
#[component]
pub fn AccordionItem(props: AccordionItemProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let accordion = use_context::<AccordionContext>();
    if accordion.is_none() {
        #[cfg(debug_assertions)]
        log::warn!("an `AccordionItem` is outside an `Accordion`: it stays closed");
    }
    let value = props.value;
    let open = computed(move || {
        accordion.is_some_and(|a| {
            let value = value.get();
            a.value.with(|open| open.contains(&value))
        })
    });
    let disabled =
        computed(move || props.disabled.get() || accordion.is_some_and(|a| a.disabled.get()));
    provide_context(ItemContext { open, disabled });
    // The divider is a class, so the last item drops it (`last:`) as items
    // come and go, and the app's `border-b-0` removes it.
    let divider = move || {
        Some(
            Classes::new()
                .push("border-solid")
                .length("", "border-b", t.length(BORDER_WIDTH))
                .color("", "border", t.color(ACCORDION_BORDER))
                .push("last:border-b-0")
                .build(),
        )
    };
    base_item()
        .value(props.value)
        .disabled(props.disabled)
        .flex_col()
        .app_class(divider)
        .child(props.children)
}

/// The props of [`AccordionTrigger`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct AccordionTriggerProps {
    /// Tailwind classes of the trigger (the pressable row inside the
    /// heading), after its own look: `py-2`, `text-base`.
    pub class: Prop<Option<SharedString>>,
    /// The inline style of the trigger, after its own look and classes.
    #[prop(default)]
    pub style: Prop<Style>,
    /// The id UI tests find the trigger by: on the pressable row, not the
    /// heading around it. Read when it is made.
    #[prop(rename = "testID")]
    pub test_id: Prop<Option<SharedString>>,
    /// What screen readers call the trigger, when its title has no text
    /// that says it: on the pressable row, not the heading around it.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Tailwind classes of the label: the part each string child sits in.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label part.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Tailwind classes of the chevron at the end (`hidden` hides it).
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the chevron.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// The title: a string, or elements (an icon, a badge) placed as they
    /// are.
    pub children: Prop<Children>,
}

/// The title row of an [`AccordionItem`]: a press (a click, a tap, Space
/// or Return) opens or closes the item, reported by the accordion's
/// `onChange`. The title at its start, a chevron at its end that turns up
/// while the item is open; underlined under the pointer. A button in a
/// heading (level 3) for screen readers, saying whether the item is
/// expanded; disabled while its item or the accordion is.
#[component]
pub fn AccordionTrigger(props: AccordionTriggerProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let item = use_context::<ItemContext>();
    if item.is_none() {
        #[cfg(debug_assertions)]
        log::warn!("an `AccordionTrigger` is outside an `AccordionItem`: it opens nothing");
    }
    let open = move || item.is_some_and(|i| i.open.get());
    let disabled = move || item.is_some_and(|i| i.disabled.get());
    // The title's words underline under the pointer, not what the app puts
    // beside them (a badge): the label part, as the trigger's group.
    let label_look = move || {
        Some(
            Classes::new()
                .push_if(!disabled(), "group-hover/nlb-accordion-trigger:underline")
                .then(props.label_class.get()),
        )
    };
    let font_size = move || t.length(ACCORDION_TRIGGER_FONT_SIZE);
    let icon_side = move || t.length(icon_size_token(Size::Md));
    // The look the app's class changes (`py-2`, `text-base`) is classes,
    // the app's after them.
    let look = move || {
        let size = font_size();
        Some(
            Classes::new()
                .push(TRIGGER_GROUP)
                .push("flex-1 flex-row items-start justify-between text-left")
                .length("", "gap", t.length(SPACING) * 4.0)
                .length("", "py", t.length(ACCORDION_TRIGGER_PADDING_Y))
                .length("", "rounded", t.length(ACCORDION_TRIGGER_RADIUS))
                .length("", "text", size)
                .length("", "leading", line_height(size))
                .then(props.class.get()),
        )
    };
    // The chevron sits on the title's first line.
    let icon_top = move || ((line_height(font_size()) - icon_side()) / 2.0).max(px(0.0));
    let chevron = icon_view(t, || IconName::ChevronDown, icon_side)
        .mt(icon_top)
        .text_color(move || t.color(ACCORDION_TRIGGER_ICON_FOREGROUND))
        .rotate(move || if open() { deg(180.0) } else { deg(0.0) })
        .transition_transform()
        .duration(move || {
            if animated(t) {
                t.number(ACCORDION_DURATION)
            } else {
                0.0
            }
        })
        .ease_bezier(0.4, 0.0, 0.2, 1.0)
        .pointer_events(PointerEvents::None)
        .app_class(props.icon_class)
        .inline_style(move || props.icon_style.get());
    let trigger = base_trigger()
        .accessibility_label(props.accessibility_label)
        .when_some(props.test_id.get_untracked(), |v, id| v.test_id(&id))
        .font_weight(medium(t))
        .cursor(Cursor::Default)
        .focus_visible(move |s| focus_ring(s, t, move || t.color(ACCORDION_TRIGGER_RING), None))
        .disabled_style(move |s| s.opacity(move || t.number(OPACITY_DISABLED)))
        .app_class(look)
        .inline_style(move || props.style.get())
        // The title and what the app puts beside it (an icon, a badge), in
        // a row that takes the width the chevron leaves; a long title
        // wraps.
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(move || t.length(SPACING) * 2.0)
                .children_each(props.children, move |child, _| {
                    label_or_as_is(child, || {
                        text("")
                            .flex_shrink(1.0)
                            .min_w(px(0.0))
                            .app_class(label_look)
                            .inline_style(move || Style::from(props.label_style.get()))
                    })
                }),
        )
        .child(chevron);
    base_header().flex_row().child(trigger)
}

/// The props of [`AccordionPanel`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct AccordionPanelProps {
    /// Tailwind classes of the content's box (inside the region that clips
    /// it while it opens and closes), after its own look: `gap-4`, `pb-6`.
    pub class: Prop<Option<SharedString>>,
    /// The inline style of the content's box, after its own look and
    /// classes.
    #[prop(default)]
    pub style: Prop<Style>,
    /// The content: made as the item opens, released once it has closed. A
    /// string child is set in a text, in the content's text style.
    pub children: Prop<Children>,
}

/// The content of an [`AccordionItem`], shown while the item is open: its
/// height grows from nothing to the content's as it opens and shrinks back
/// as it closes (none with reduced motion), the items below moving with
/// it. A region for screen readers, hidden from them while closed.
#[component]
pub fn AccordionPanel(props: AccordionPanelProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let item = use_context::<ItemContext>();
    if item.is_none() {
        #[cfg(debug_assertions)]
        log::warn!("an `AccordionPanel` is outside an `AccordionItem`: it is never shown");
    }
    let open = move || item.is_some_and(|i| i.open.get());
    let settled = settled_open(t, open);
    let font_size = move || t.length(ACCORDION_PANEL_FONT_SIZE);
    let look = move || {
        let size = font_size();
        Some(
            Classes::new()
                .length("", "pb", t.length(ACCORDION_PANEL_PADDING_BOTTOM))
                .length("", "text", size)
                .length("", "leading", line_height(size))
                .then(props.class.get()),
        )
    };
    // `nsh/base`'s region clips the content and springs its height; it is
    // zero high while closed, so the padding is on the content's box. Once
    // it has opened it stops clipping, so a line a platform draws a little
    // wider than it measured is not cut at the panel's side; it clips again
    // the moment it starts to close.
    let unclipped =
        move || (open() && settled.get()).then(|| SharedString::from("overflow-visible"));
    base_panel()
        .reveal(move || animated(t))
        .reveal_spring(move || Some(Spring::new(t.number(ACCORDION_DURATION))))
        .app_class(unclipped)
        .child(
            view()
                .flex_col()
                .app_class(look)
                .inline_style(move || props.style.get())
                // A string child in a text, which takes the box's text
                // style; an element as it is.
                .children_each(props.children, |child, _| {
                    label_or_as_is(child, || text(""))
                }),
        )
}

/// Whether an open panel's reveal has run its course: on at once while
/// open without a reveal (reduced motion, `accordion-animate: 0`), once the
/// spring has settled after it opens with one, and off as it closes.
fn settled_open(t: Theme, open: impl Fn() -> bool + 'static) -> Signal<bool> {
    let initial = untracked(&open);
    let settled = signal(initial);
    let shown = stored(initial);
    // Each change of `open` ends what an opening reveal waits for.
    let generation = stored(0u64);
    effect(move || {
        let open = open();
        untracked(|| {
            if shown.replace(open) == open {
                return;
            }
            let current = generation.get().wrapping_add(1);
            generation.replace(current);
            if !open || !animated(t) {
                settled.set(open);
                return;
            }
            settled.set(false);
            let run = Spring::new(t.number(ACCORDION_DURATION)).settle_ms();
            set_timeout(Duration::from_millis(run.ceil() as u64), move || {
                if generation.get() == current {
                    settled.set(true);
                }
            });
        });
    });
    settled
}
