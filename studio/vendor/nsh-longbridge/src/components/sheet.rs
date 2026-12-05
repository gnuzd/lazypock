//! `Sheet`: a panel that slides in from an edge of the window over a
//! dimmed page. It is `Dialog`'s modal root (the open state, the trigger,
//! `nsh/base`'s `Dialog` modal with its focus trap, Escape and back, the
//! title and description wiring, the toasts) with the sheet's own panel and
//! slide; the overlay and the "×" are `Dialog`'s. API:
//! `docs/components/sheet.md`.

use std::rc::Rc;

use nsh_base::OpenChangeReason;
use nsh_core::{element::Style, prelude::*};

use super::{
    button::ButtonEvent,
    dialog::{
        CloseLook, CloseShown, DialogCloseProps, DialogContext, Motion, RootEvent, RootProps,
        close_button, close_with, dialog_context, overlay_part, register_description,
        register_title, root_moving, takes_presses, wide,
    },
};
use crate::{
    foundation::{
        icon::provide_text_color,
        shadow,
        typography::{line_height, reset_inherited, semibold},
    },
    theme::{
        Theme,
        seeds::{DURATION, SPACING},
        semantic::{
            BACKGROUND, BORDER, BORDER_WIDTH, FOREGROUND, ICON_SIZE_MD, MUTED_FOREGROUND, OVERLAY,
            TEXT_BASE, TEXT_SM,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The panel's fill (`bg-background`).
    SHEET: Color = "sheet" => |t| t.color(BACKGROUND),
    /// The panel's text.
    SHEET_FOREGROUND: Color = "sheet-foreground" => |t| t.color(FOREGROUND),
    /// The panel's edge, on its side toward the page.
    SHEET_BORDER: Color = "sheet-border" => |t| t.color(BORDER),
    /// The overlay that dims the page behind it.
    SHEET_OVERLAY: Color = "sheet-overlay" => |t| t.color(OVERLAY),
    /// The panel's shadow level (4: `lg`).
    SHEET_SHADOW: Number = "sheet-shadow" => |t| t.value(4.0),
    /// A side panel's widest (`left`, `right`) from 640 wide
    /// (`sm:max-w-sm`); narrower, it is three quarters of the window.
    SHEET_MAX_WIDTH: Length = "sheet-max-width" => |t| t.length(SPACING) * 96.0,
    /// The gap between the panel's parts (`gap-4`).
    SHEET_GAP: Length = "sheet-gap" => |t| t.length(SPACING) * 4.0,
    /// The padding of a `SheetHeader` and a `SheetFooter` (`p-4`).
    SHEET_PADDING: Length = "sheet-padding" => |t| t.length(SPACING) * 4.0,
    /// The gap between a `SheetHeader`'s title and description (`gap-1.5`).
    SHEET_HEADER_GAP: Length = "sheet-header-gap" => |t| t.length(SPACING) * 1.5,
    /// The gap between a `SheetFooter`'s buttons (`gap-2`).
    SHEET_FOOTER_GAP: Length = "sheet-footer-gap" => |t| t.length(SPACING) * 2.0,
    /// The title's size: Tailwind's `text-base`.
    SHEET_TITLE_FONT_SIZE: Length = "sheet-title-font-size" => |t| t.length(TEXT_BASE),
    /// The description's size: Tailwind's `text-sm`.
    SHEET_DESCRIPTION_FONT_SIZE: Length = "sheet-description-font-size" => |t| t.length(TEXT_SM),
    /// The description's text.
    SHEET_DESCRIPTION_FOREGROUND: Color = "sheet-description-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// How far the close button sits inside the panel's right edge (on the
    /// header's trailing edge, `sheet-padding`, by default) and from its
    /// top to the title's first line, on whose middle it is centered.
    SHEET_CLOSE_OFFSET: Length = "sheet-close-offset" => |t| t.length(SHEET_PADDING),
    /// The close button's opacity at rest (1 under the pointer or focused).
    SHEET_CLOSE_OPACITY: Number = "sheet-close-opacity" => |t| t.value(0.7),
    /// How long the overlay and the panel take to come and go, in
    /// milliseconds.
    SHEET_DURATION: Number = "sheet-duration" => |t| t.number(DURATION) * 2.0,
    /// Whether sheets slide in and out (1) or show and go in one frame (0).
    SHEET_ANIMATE: Number = "sheet-animate" => |t| t.value(1.0),
}

/// The share of the window's width a side panel takes (`w-3/4`).
const SIDE_SHARE: f32 = 0.75;

/// The props of [`Sheet`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SheetProps {
    /// Open (controlled): the app owns the value and changes it in
    /// `onOpenChange`. Left out, the sheet keeps its own state.
    pub open: Prop<Option<bool>>,
    /// Open at first, while `open` is not set.
    #[prop(default)]
    pub default_open: Prop<bool>,
    /// What opens it (a `Button`, usually): pressing it asks to open the
    /// sheet. It is `expanded` while the sheet is open.
    pub trigger: Prop<Option<Slot>>,
    /// Escape and the Android back button close it (default true); either
    /// way `onCancel` hears them.
    #[prop(default = true)]
    pub close_on_escape: Prop<bool>,
    /// A press on the overlay closes it (default true); either way
    /// `onCancel` hears it.
    #[prop(default = true)]
    pub close_on_backdrop_press: Prop<bool>,
    /// Opening it gives the keyboard focus to its first control, on the
    /// desktops and the web (default true). False opens it with no control
    /// focused, until Tab moves the focus in. Closing still gives the focus
    /// back.
    #[prop(default = true)]
    pub auto_focus: Prop<bool>,
    /// Its name for screen readers, when it has no `SheetTitle` or the
    /// title should not be its name; else the title's text.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Toasts show above it while it is the topmost open modal (default
    /// true). False keeps them where they would be without it, under its
    /// overlay.
    #[prop(default = true)]
    pub toasts: Prop<bool>,
    /// Its content: usually one `SheetContent`, made on each opening.
    #[prop(lazy)]
    pub children: Prop<Children>,
}

/// The events of a [`Sheet`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum SheetEvent {
    /// The user asks to open or close it, with why: the trigger
    /// (`"triggerPress"`), Escape, back or the "×" (`"cancel"`), the
    /// overlay (`"backdropPress"`), a `SheetClose` (`"select"`). Set `open`
    /// to follow it. Not when the app changes `open`.
    #[args(open, reason)]
    OpenChange(bool, OpenChangeReason),
    /// It is all there: refs inside it name their views, so focusing one
    /// here moves the keyboard focus into it.
    Open,
    /// It is all gone, after its exit (whoever closed it).
    Close,
    /// The user tried to close it without choosing (Escape, back, the
    /// overlay, the "×"), whether or not it closed.
    Cancel,
}

impl From<RootEvent> for SheetEvent {
    fn from(e: RootEvent) -> Self {
        match e {
            RootEvent::OpenChange(open, reason) => SheetEvent::OpenChange(open, reason),
            RootEvent::Open => SheetEvent::Open,
            RootEvent::Close => SheetEvent::Close,
            RootEvent::Cancel => SheetEvent::Cancel,
        }
    }
}

/// A panel that slides in from an edge of the window over a dimmed page:
/// navigation, filters, the details of a row. It keeps the keyboard focus
/// and screen readers inside it until it closes, then gives the focus
/// back. Escape, back, the overlay, the "×" and a `SheetClose` close it.
/// Its trigger is a slot; it draws nothing else in place.
#[component]
pub fn Sheet(props: SheetProps, cx: Scope<SheetEvent>) -> impl IntoElement {
    root_moving(
        RootProps {
            open: props.open,
            default_open: props.default_open,
            trigger: props.trigger,
            close_on_escape: props.close_on_escape,
            close_on_backdrop_press: Some(props.close_on_backdrop_press),
            auto_focus: props.auto_focus,
            accessibility_label: props.accessibility_label,
            press_position: Prop::new(None),
            toasts: props.toasts,
            children: props.children,
        },
        false,
        Motion {
            animate: SHEET_ANIMATE,
            duration: SHEET_DURATION,
        },
        move |e| cx.emit(SheetEvent::from(e)),
    )
}

/// The props of [`SheetContent`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SheetContentProps {
    /// The edge of the window the panel is at and slides in from: `right`
    /// (the default), `left`, `top` or `bottom` (`nsh/base`'s `Sheet`'s
    /// name and type).
    #[prop(default = Placement::Right)]
    pub side: Prop<Placement>,
    /// The "×" button at the panel's top right (default true).
    #[prop(default = true)]
    pub show_close_button: Prop<bool>,
    /// Tailwind classes of the panel, after its own look
    /// (`sm:max-w-[540px]`).
    pub class: Prop<Option<SharedString>>,
    /// The inline style of the panel, after its own look and classes.
    #[prop(default)]
    pub style: Prop<Style>,
    /// Tailwind classes of the overlay behind the panel.
    pub overlay_class: Prop<Option<SharedString>>,
    /// The inline style of the overlay.
    #[prop(default)]
    pub overlay_style: Prop<Style>,
    /// Tailwind classes of the "×" button.
    pub close_class: Prop<Option<SharedString>>,
    /// The inline style of the "×" button.
    #[prop(default)]
    pub close_style: Prop<Style>,
    /// The panel's content: `SheetHeader`, the body, `SheetFooter`.
    pub children: Prop<Children>,
}

/// A sheet's overlay and panel: put it in a `Sheet`, its parts in it.
/// Outside a `Sheet` it draws its panel in place (a preview of the look).
#[component]
pub fn SheetContent(props: SheetContentProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    provide_text_color();
    let t = theme();
    // A `SheetHeader` inside leaves the "×" its room.
    let shown = props.show_close_button;
    provide_context(CloseShown(computed(move || shown.get())));
    let side = props.side;
    let close_parts = props_close(&props);
    let Some(d) = dialog_context() else {
        return panel(t, &props, false)
            .child(when(
                move || shown.get(),
                move || close(t, close_parts, side, false, None),
            ))
            .into_element();
    };
    // A sheet comes from its edge, not from the point pressed.
    d.pressed.replace(None);
    let dim = overlay_part(&d, props.overlay_class, props.overlay_style, move || {
        t.color(SHEET_OVERLAY)
    });
    let (x, y, laid_out) = slide(&d, side);
    let cancel = d.cancel.clone();
    let layer = overlay()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(
            panel(t, &props, true)
                .bind_translate_x(&x)
                .bind_translate_y(&y)
                .pointer_events(takes_presses(d.presence))
                .on_layout(move |frame: &Bounds<Points>| laid_out(frame.size))
                .child(when(
                    move || shown.get(),
                    move || close(t, close_parts, side, true, Some(cancel.clone())),
                )),
        );
    d.in_modal(view().child(dim).child(layer).into_element())
}

/// The panel's translation as the presence's `fade` runs 0 → 1: from
/// beyond its edge (its own width or height away; the window's until it
/// is laid out) to its place, and back as it goes. Returns the x and y
/// translations and what takes the panel's laid-out size.
fn slide(
    d: &DialogContext,
    side: Prop<Placement>,
) -> (AnimatedNode, AnimatedNode, impl Fn(Size<Points>) + 'static) {
    let size = signal(untracked(window));
    let away_x = animated_value(0.0);
    let away_y = animated_value(0.0);
    let set = stored((f32::NAN, f32::NAN));
    let place = move |side: Placement, size: Size<Points>| {
        let (x, y) = away(side, size);
        let before = set.replace((x, y));
        if before.0 != x {
            away_x.set(x);
        }
        if before.1 != y {
            away_y.set(y);
        }
    };
    untracked(|| place(side.get(), size.get()));
    effect(move || {
        let (p, s) = (side.get(), size.get());
        untracked(|| place(p, s));
    });
    let remaining = d.presence.fade.interpolate(&[0.0, 1.0], &[1.0, 0.0]);
    (
        away_x.mul(&remaining),
        away_y.mul(&remaining),
        move |laid: Size<Points>| {
            if size.get_untracked() != laid {
                size.set(laid);
            }
        },
    )
}

/// The translation that puts a panel of `size` out of sight past
/// `side`'s edge.
fn away(side: Placement, size: Size<Points>) -> (f32, f32) {
    match side {
        Placement::Right => (size.width.0, 0.0),
        Placement::Left => (-size.width.0, 0.0),
        Placement::Top => (0.0, -size.height.0),
        Placement::Bottom => (0.0, size.height.0),
    }
}

/// Whether a panel at `side` touches the window's top edge.
fn touches_top(side: Placement) -> bool {
    side != Placement::Bottom
}

/// Whether a panel at `side` touches the window's right edge.
fn touches_right(side: Placement) -> bool {
    side != Placement::Left
}

/// How far a panel standing on the window's bottom edge sits above it while
/// the software keyboard is up: as far as the keyboard reaches past the
/// bottom safe area, which its height includes.
fn keyboard_lift() -> Points {
    (keyboard_height() - safe_area().bottom).max(Points::ZERO)
}

/// The panel: its look at its edge, then the app's classes and style.
/// `in_modal`: placed at the window's edge, padded by the safe area there
/// and ending above a software keyboard (at most the window's height less
/// the keyboard at the top or the bottom); else drawn in place.
fn panel(t: Theme, p: &SheetContentProps, in_modal: bool) -> View {
    let side = p.side;
    let (class, style) = (p.class, p.style);
    reset_inherited(view())
        .flex_col()
        .gap(move || t.length(SHEET_GAP))
        .border_color(move || t.color(SHEET_BORDER))
        .bg(move || t.color(SHEET))
        .text_color(move || t.color(SHEET_FOREGROUND))
        .text_size(move || t.length(TEXT_SM))
        .line_height(move || line_height(t.length(TEXT_SM)))
        .style_with(move |s| {
            s.shadow(shadow::box_shadows(
                t,
                shadow::level(t.number(SHEET_SHADOW)),
            ))
        })
        .style_with(move |s| {
            let edge = t.length(BORDER_WIDTH);
            let s = if in_modal { s.absolute() } else { s.relative() };
            let vertical = matches!(side.get(), Placement::Left | Placement::Right);
            let s = if vertical {
                let max = t.length(SHEET_MAX_WIDTH);
                if in_modal {
                    let share = window().width * SIDE_SHARE;
                    let s = s.w(share);
                    if wide() { s.max_w(max) } else { s }
                } else {
                    s.w(max)
                }
            } else {
                s.w_full()
            };
            let s = match side.get() {
                Placement::Right => s.border_l(edge),
                Placement::Left => s.border_r(edge),
                Placement::Top => s.border_b(edge),
                Placement::Bottom => s.border_t(edge),
            };
            if !in_modal {
                return s;
            }
            // At the window's edges: inside its safe area there, ending
            // above a software keyboard. The keyboard's height takes in the
            // bottom safe area, which the panel pads by with or without it:
            // it stands only as far as the keyboard reaches past that area.
            // A top or bottom panel is no taller than the room it has, so
            // its header and "×" stay on the screen and its body scrolls.
            let safe = safe_area();
            let lift = keyboard_lift();
            let above = Length::from(lift);
            let screen = window().height;
            match side.get() {
                Placement::Right => s
                    .top_0()
                    .bottom(above)
                    .right_0()
                    .pt(safe.top)
                    .pb(safe.bottom)
                    .pr(safe.right),
                Placement::Left => s
                    .top_0()
                    .bottom(above)
                    .left_0()
                    .pt(safe.top)
                    .pb(safe.bottom)
                    .pl(safe.left),
                Placement::Top => s
                    .top_0()
                    .left_0()
                    .right_0()
                    .max_h((screen - keyboard_height()).max(Points::ZERO))
                    .pt(safe.top)
                    .pl(safe.left)
                    .pr(safe.right),
                Placement::Bottom => s
                    .bottom(above)
                    .left_0()
                    .right_0()
                    .max_h((screen - safe.top - lift).max(Points::ZERO))
                    .pb(safe.bottom)
                    .pl(safe.left)
                    .pr(safe.right),
            }
        })
        // Standing on the keyboard already (but at the top), what the app
        // pads by `env(keyboard-inset-height)` in it reads 0: it is never
        // lifted twice.
        .when(in_modal, |v| {
            v.clears_keyboard(move || side.get() != Placement::Top)
        })
        .app_class(class)
        .inline_style(move || style.get())
        .child(p.children)
}

/// The "×"'s parts of a content's props.
#[derive(Clone, Copy)]
struct CloseParts {
    class: Prop<Option<SharedString>>,
    style: Prop<Style>,
}

fn props_close(p: &SheetContentProps) -> CloseParts {
    CloseParts {
        class: p.close_class,
        style: p.close_style,
    }
}

/// The "×" button: `Dialog`'s, its end on the header's trailing edge
/// (`sheet-close-offset`) and centered on the title's first line, inside
/// the safe area where the panel touches the window's edges (`in_modal`).
fn close(
    t: Theme,
    parts: CloseParts,
    side: Prop<Placement>,
    in_modal: bool,
    cancel: Option<Rc<dyn Fn()>>,
) -> impl IntoElement {
    let offset = move || t.length(SHEET_CLOSE_OFFSET);
    let title_line = move || line_height(t.length(SHEET_TITLE_FONT_SIZE));
    let top = move || {
        let inset = if in_modal && touches_top(side.get()) {
            safe_area().top
        } else {
            Points::ZERO
        };
        offset() + (title_line() - t.length(ICON_SIZE_MD)) / 2.0 + inset
    };
    let right = move || {
        let inset = if in_modal && touches_right(side.get()) {
            safe_area().right
        } else {
            Points::ZERO
        };
        offset() + inset
    };
    close_button(
        t,
        CloseLook {
            class: parts.class,
            style: parts.style,
            top: Rc::new(top),
            right: Rc::new(right),
            color: Rc::new(move || t.color(SHEET_FOREGROUND)),
            opacity: Rc::new(move || t.number(SHEET_CLOSE_OPACITY)),
        },
        cancel,
    )
}

/// The props of [`SheetHeader`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SheetHeaderProps {
    /// Its parts: a `SheetTitle` and a `SheetDescription`.
    pub children: Prop<Children>,
}

/// A padded column holding a sheet's title and description, start-aligned.
/// Beside the "×" its end leaves the button's room from the panel's edge
/// (`sheet-close-offset` and the button) and a gap (`spacing × 2`), so a
/// long title wraps before it rather than under it.
#[component]
pub fn SheetHeader(props: SheetHeaderProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let close = use_context::<CloseShown>().map(|c| c.0);
    // At its end: its padding, or as far in as the "×" reaches from the
    // panel's edge (`sheet-close-offset` and the button) and a gap.
    let end = move || {
        let padding = t.length(SHEET_PADDING);
        if close.is_some_and(|c| c.get()) {
            let reach =
                t.length(SHEET_CLOSE_OFFSET) + t.length(ICON_SIZE_MD) + t.length(SPACING) * 2.0;
            padding.max(reach)
        } else {
            padding
        }
    };
    view()
        .flex_col()
        .gap(move || t.length(SHEET_HEADER_GAP))
        .p(move || t.length(SHEET_PADDING))
        .pr(end)
        .text_left()
        .child(props.children)
}

/// The props of [`SheetTitle`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SheetTitleProps {
    /// The title: text.
    pub children: Prop<Children>,
}

/// A sheet's title: its name for screen readers, and a heading.
#[component]
pub fn SheetTitle(props: SheetTitleProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let node = register_title();
    let font_size = move || t.length(SHEET_TITLE_FONT_SIZE);
    text("")
        .element_ref(&node)
        .role(AccessibilityRole::Header)
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .font_weight(semibold(t))
        .text_color(move || t.color(SHEET_FOREGROUND))
        .child(props.children)
}

/// The props of [`SheetDescription`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SheetDescriptionProps {
    /// The description: text.
    pub children: Prop<Children>,
}

/// What a sheet is about, under its title: muted text, and the sheet's
/// description for screen readers.
#[component]
pub fn SheetDescription(props: SheetDescriptionProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let node = register_description();
    let font_size = move || t.length(SHEET_DESCRIPTION_FONT_SIZE);
    text("")
        .element_ref(&node)
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .text_color(move || t.color(SHEET_DESCRIPTION_FOREGROUND))
        .child(props.children)
}

/// The props of [`SheetFooter`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SheetFooterProps {
    /// Its buttons.
    pub children: Prop<Children>,
}

/// A padded column of a sheet's buttons at the panel's bottom
/// (`margin-top: auto`), each as wide as the panel less its padding, the
/// first on top.
#[component]
pub fn SheetFooter(props: SheetFooterProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    view()
        .flex_col()
        .mt(auto())
        .gap(move || t.length(SHEET_FOOTER_GAP))
        .p(move || t.length(SHEET_PADDING))
        .child(props.children)
}

/// A `Button` (`outline` by default) that closes its sheet: a press asks
/// to close it (`reason` `"select"`), then reaches `onPress`. It takes
/// `DialogClose`'s props.
#[component]
pub fn SheetClose(props: DialogCloseProps, cx: Scope<ButtonEvent>) -> impl IntoElement {
    close_with(props, cx)
}
