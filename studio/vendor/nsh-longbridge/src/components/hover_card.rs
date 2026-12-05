//! `HoverCard`: a hover card on `nsh/base`'s `HoverCard` (the pointer and
//! the delays, the press on touch screens, placement, presence). The card
//! it draws is `foundation::popup`'s surface, which every popup shares.
//! API: `docs/components/hover-card.md`.

use nsh_base::{HoverCardEvent as BaseEvent, OpenChangeReason, hover_card as base_hover_card};
use nsh_core::{element::Style, prelude::*};

use super::{dialog::OpenState, popover::POPOVER_PADDING};
use crate::{
    foundation::{
        field,
        icon::provide_text_color,
        popup::{self, POPOVER_MARGIN, POPOVER_OFFSET},
        trigger,
    },
    theme::{seeds::SPACING, theme},
    tokens,
};

tokens! {
    /// The card's width (`w-64`); its padding is a popover's
    /// (`popover-padding`).
    HOVER_CARD_WIDTH: Length = "hover-card-width" => |t| t.length(SPACING) * 64.0,
}

/// The props of [`HoverCard`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct HoverCardProps {
    /// What it previews: resting the pointer on it opens the card (on
    /// touch screens, pressing it), and the card is placed against it. It
    /// keeps its own role, presses and look.
    pub trigger: Prop<Option<Slot>>,
    /// Open (controlled): the app owns the value and changes it in
    /// `onOpenChange`. Left out, the card keeps its own state.
    pub open: Prop<Option<bool>>,
    /// Open at first, while `open` is not set.
    #[prop(default)]
    pub default_open: Prop<bool>,
    /// Milliseconds the pointer rests on the trigger before the card opens
    /// (default 600). `Infinity`: never by itself, only when the app opens
    /// it (or, on touch screens, a press on the trigger).
    #[prop(default = 600.0)]
    pub open_delay: Prop<f64>,
    /// Milliseconds the pointer is away from both the trigger and the card
    /// before the card closes (default 300): time to move from one to the
    /// other. `Infinity`: only Escape, a press outside or the app close it.
    #[prop(default = 300.0)]
    pub close_delay: Prop<f64>,
    /// The side of the trigger it goes on (`"bottom"` by default); the
    /// other side when only that one has room.
    #[prop(default = Placement::Bottom)]
    pub placement: Prop<Placement>,
    /// How it lines up with the trigger along that side (`"center"` by
    /// default; `start` and `end` follow the layout direction).
    #[prop(default)]
    pub align: Prop<Align>,
    /// Tailwind classes of the card (the popup's box), after its own look:
    /// `w-80`, `p-0`, `gap-2`.
    pub class: Prop<Option<SharedString>>,
    /// The inline style of the card, after its own look and classes
    /// (`{ width: 320 }`).
    #[prop(default)]
    pub style: Prop<Style>,
    /// The content, made on each opening.
    #[prop(lazy)]
    pub children: Prop<Children>,
}

/// The events of a [`HoverCard`]: `nsh/base`'s, passed on.
#[derive(Debug, Clone, PartialEq, Event)]
pub enum HoverCardEvent {
    /// It asks to open or close, with why (`"hover"`, `"triggerPress"` on
    /// touch screens, `"pressOutside"`, `"cancel"`; `"focus"` in a
    /// terminal, where the focus on the trigger shows it): set `open` to
    /// follow it.
    #[args(open, reason)]
    OpenChange(bool, OpenChangeReason),
    /// It is shown.
    Open,
    /// It is gone, after its exit (also when the app closed it).
    Close,
    /// It was placed: the side of the trigger it went on (the other side
    /// of `placement` when only that one had room), its frame in the root
    /// view and the room on that side.
    #[args(placement, bounds, available)]
    Position(Placement, Bounds<Points>, Size<Points>),
}

/// A card that previews what its trigger points at (a profile, a link),
/// shown next to the trigger once the pointer rested on it for
/// `openDelay`, and kept while the pointer is on the trigger or the card;
/// it closes `closeDelay` after the pointer left both, and at once on
/// Escape or a press outside. The keyboard focus opens nothing: what it
/// shows must be reachable another way. On touch screens a press on the
/// trigger opens and closes it. It fades, zooms and slides in from its
/// trigger's side.
#[component]
pub fn HoverCard(props: HoverCardProps, cx: Scope<HoverCardEvent>) -> impl IntoElement {
    let t = theme();
    // The side it went on, which its entrance slides from: the requested
    // one until the core places it.
    let side = signal(props.placement.get_untracked());
    let animate = move || popup::animate(t);
    // The open state, the app's or its own: kept here (`nsh/base`'s card
    // is given it controlled) so a library `Button` as the trigger, which
    // takes the press itself on touch screens, can open it too. Each
    // request is reported once, before the state changes.
    let state = OpenState::new(props.open, props.default_open);
    let is_open = move || state.get();
    provide_context(CardLook {
        class: props.class,
        style: props.style,
    });
    let desktop = is_desktop();
    // Made on each opening. Counted among the open popups (which hide the
    // library's tooltips outside them) only on touch screens, where a
    // press opens it as a popover's: on the desktops the pointer opens it,
    // and while it closes (`closeDelay`, then its exit) a tooltip the
    // pointer moved on to would be asked to show while hidden, which
    // `nsh/base`'s tooltip drops for good.
    let panel = move || {
        untracked(|| {
            if !desktop {
                popup::hold_open();
            }
            hover_card_panel().child(props.children)
        })
    };
    let one = trigger::OnePress::new();
    let change = move |open: bool, reason: OpenChangeReason| {
        if reason == OpenChangeReason::TriggerPress && !one.first() {
            return;
        }
        state.request(open, || cx.emit(HoverCardEvent::OpenChange(open, reason)));
    };
    // A press opens it on touch screens only: on the desktops a press on
    // the trigger is the trigger's own, and the pointer resting on it
    // reaches the slot's element through a `Button` in it.
    if !desktop {
        trigger::provide(
            move || change(!state.get_untracked(), OpenChangeReason::TriggerPress),
            is_open,
        );
    }
    base_hover_card()
        .trigger(props.trigger.place(|trigger| trigger))
        .open(move || Some(is_open()))
        .open_delay(props.open_delay)
        .close_delay(props.close_delay)
        .placement(props.placement)
        .align(props.align)
        .offset(move || t.length(POPOVER_OFFSET))
        .margin(move || t.length(POPOVER_MARGIN))
        .popup_style(move |s| {
            let s = popup::transitions(s, t);
            s.style_with(move |s| popup::aligned_origin(s, side.get(), props.align.get()))
        })
        .popup_starting_class(move || popup::starting_class(side.get(), animate()))
        .popup_ending_class(move || popup::ending_class(animate()))
        .on_open_change(move |e: &BaseEvent| {
            if let BaseEvent::OpenChange(open, reason) = e {
                change(*open, *reason);
            }
        })
        .on_open(move || cx.emit(HoverCardEvent::Open))
        .on_close(move || {
            side.set(props.placement.get_untracked());
            cx.emit(HoverCardEvent::Close)
        })
        .on_position(move |e: &BaseEvent| {
            if let BaseEvent::Position(placement, bounds, available) = e {
                side.set(*placement);
                cx.emit(HoverCardEvent::Position(*placement, *bounds, *available));
            }
        })
        .child(dynamic(panel))
}

/// The hover card's `class` and `style`, for its panel.
#[derive(Clone, Copy)]
struct CardLook {
    class: Prop<Option<SharedString>>,
    style: Prop<Style>,
}

/// The props of [`HoverCardPanel`].
#[derive(Debug, Clone, PartialEq, Props)]
struct HoverCardPanelProps {
    /// The card's content.
    children: Prop<Children>,
}

/// A hover card's panel: a component of its own so that the app's content,
/// under it, is not the card's trigger (`trigger::clear`) and is inside a
/// popup (`popup::inside`), as `nsh/base` places it under its popup.
#[component]
fn HoverCardPanel(props: HoverCardPanelProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    provide_text_color();
    let t = theme();
    let look = use_context::<CardLook>().expect("a hover card's panel is in a hover card");
    popup::inside();
    trigger::clear();
    field::clear();
    popup::surface(view(), t)
        .flex_col()
        .w(move || t.length(HOVER_CARD_WIDTH))
        .p(move || t.length(POPOVER_PADDING))
        .app_class(look.class)
        .inline_style(move || look.style.get())
        .child(props.children)
}
