//! `ContextMenu`: a menu about a part of the screen, on `nsh/base`'s
//! `ContextMenu` (the secondary button opens it where the pointer is, a
//! held finger on touch screens, where it is a sheet; the keys, typeahead,
//! submenus, dismissal and the menu roles). The library adds the look:
//! `DropdownMenu`'s surface and, as its items, `DropdownMenu`'s parts. API:
//! `docs/components/context-menu.md`.

use nsh_base::{
    ContextMenuEvents as BaseEvents, OpenChangeReason, context_menu as base_context_menu,
    terminal::is_terminal,
};
use nsh_core::{
    element::{Slot, Style, StyleRefinement},
    geometry::Size as Extent,
    prelude::*,
};

use super::dropdown_menu::{menu_content, popup_surface, sheet_look};
use crate::{
    foundation::{
        menu::{menu_as_sheet, provide_menu_look},
        popup::{self, CloseFocus, POPOVER_MARGIN, set_popup_style},
        size::Size,
        trigger,
    },
    theme::{semantic::OVERLAY, theme},
};

/// The props of [`ContextMenu`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ContextMenuProps {
    /// What the menu is about: any element (a row, a card, an area). The
    /// secondary button on it or a finger held on it opens the menu; its
    /// own presses go on.
    pub trigger: Prop<Option<Slot>>,
    /// Open (controlled): the app owns the value and changes it in
    /// `onOpenChange`. Left out, the menu keeps its own state. Set true by
    /// the app with no request from the trigger, the menu opens below the
    /// trigger with its first enabled item focused.
    pub open: Prop<Option<bool>>,
    /// No menu: the secondary button and a held finger do nothing here.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// The items' size (`xs`, `sm`, `md`, `lg`): their height, text, icon
    /// and padding.
    #[prop(default)]
    pub size: Prop<Size>,
    /// Tailwind classes of the popup (or sheet): they add to the library's
    /// look (`w-56`). The surface's fill, edge, corners, padding and shadow
    /// are the menu family's inline look, which a class cannot override:
    /// change them with the `popover-*` and `menu-*` tokens, a
    /// `ThemeScope` or `contentStyle`.
    pub content_class: Prop<Option<SharedString>>,
    /// The inline style of the popup (or sheet), over the library's look
    /// (`{ width: 224 }`).
    #[prop(default)]
    pub content_style: Prop<Style>,
    /// The items (`DropdownMenu`'s parts: `DropdownMenuItem`, checkbox and
    /// radio items, labels, separators, submenus; and the app's own
    /// views), made on each opening.
    #[prop(lazy)]
    pub children: Prop<Children>,
}

/// The events of a [`ContextMenu`]. (`ContextMenuEvent` is NSH's own
/// `onContextMenu` payload.)
#[derive(Debug, Clone, PartialEq, Event)]
pub enum ContextMenuEvents {
    /// The user asks to open or close it (the secondary button or a held
    /// finger on the trigger, a press outside, Escape or back, an item
    /// chosen), with why: set `open` to follow it.
    #[args(open, reason)]
    OpenChange(bool, OpenChangeReason),
    /// It is shown (a sheet once it came in).
    Open,
    /// It is gone, after its exit (whoever closed it).
    Close,
    /// The user tried to close it without choosing (Escape or back, a
    /// press outside or on the backdrop), whether or not it closed.
    Cancel,
    /// As a popup: it was placed: the side of the pointer it went on, its
    /// frame in the root view and the room on that side. Not sent for a
    /// sheet.
    #[args(placement, bounds, available)]
    Position(Placement, Bounds<Points>, Extent<Points>),
    /// The keyboard focus in it goes back as it closes (Escape or back, an
    /// item chosen, the app closing it; not a press outside, which put the
    /// focus where it pressed), to the trigger unless the app moves it
    /// elsewhere now with a ref's `focus()`, as Radix's `onCloseAutoFocus`
    /// with `preventDefault()`: a list whose rows take no focus (one Tab
    /// stop with a cursor of its own). An item that moved the focus itself
    /// (opened a dialog) keeps it. Not heard once a choice removed the menu
    /// (its trigger's row deleted): that item gives the focus itself. Nor
    /// from a sheet, which gives no focus back.
    CloseAutoFocus,
}

/// A context menu: the commands of what its `trigger` shows (a row, a
/// file, an area), opened by the secondary button where the pointer is on
/// desktops and by a held finger on touch screens (a sheet at the bottom on
/// phones). Its items are `DropdownMenu`'s parts ([`DropdownMenuItem`],
/// checkbox and radio items, labels, separators and submenus), with the
/// same keys and look.
///
/// [`DropdownMenuItem`]: super::dropdown_menu::DropdownMenuItem
#[component]
pub fn ContextMenu(props: ContextMenuProps, cx: Scope<ContextMenuEvents>) -> impl IntoElement {
    // Not an item of a button group: its trigger and content do not join
    // one it is in (`button_group::clear`).
    crate::components::button_group::clear();
    let t = theme();
    provide_menu_look(move || props.size.get());
    // The side of the pointer the popup went on, for its zoom's origin.
    let side = signal(Placement::Bottom);
    // Its open state as `nsh/base` keeps it, followed here: a `TableRow`
    // holding the menu stays lit while it is open.
    let own_open = signal(false);
    let is_open = move || props.open.get().unwrap_or_else(|| own_open.get());
    // A sheet gives no focus back (`nsh/base`'s menu does, as a popup).
    let close_focus = CloseFocus::new(is_open, move || {
        if !menu_as_sheet() {
            cx.emit(ContextMenuEvents::CloseAutoFocus);
        }
    });
    trigger::report_open(is_open);
    let mut root = base_context_menu()
        .open(props.open)
        .disabled(props.disabled)
        .margin(move || t.length(POPOVER_MARGIN))
        .trigger(props.trigger.place(|slot| slot))
        .on_open_change(move |e: &BaseEvents| {
            if let BaseEvents::OpenChange(open, reason) = e {
                // Reported before the state changes, as `nsh/base` does.
                cx.emit(ContextMenuEvents::OpenChange(*open, *reason));
                close_focus.request(*open, *reason);
                if props.open.get_untracked().is_none() {
                    own_open.set(*open);
                }
            }
        })
        .on_open(move || cx.emit(ContextMenuEvents::Open))
        .on_close(move || {
            own_open.set(false);
            cx.emit(ContextMenuEvents::Close);
        })
        .on_cancel(move || cx.emit(ContextMenuEvents::Cancel))
        .on_position(move |e: &BaseEvents| {
            if let BaseEvents::Position(placement, bounds, available) = e {
                side.set(*placement);
                cx.emit(ContextMenuEvents::Position(*placement, *bounds, *available));
            }
        });
    if !is_terminal() {
        root = root
            .popup_class(props.content_class)
            // No slide: there is no trigger side to come from.
            .popup_starting_class(move || popup::ending_class(popup::animate(t)))
            .popup_ending_class(move || popup::ending_class(popup::animate(t)))
            .backdrop_style(move |s| s.bg(move || t.color(OVERLAY)));
        let content_style = props.content_style;
        set_popup_style(&mut root, move || {
            let look = if menu_as_sheet() {
                sheet_look(t)
            } else {
                at_pointer(popup_surface(t), side.get())
            };
            Style::from(look).then(&content_style.get())
        });
    }
    // Made on each opening: counted among the open popups while it is
    // there, so a tooltip of the trigger stays hidden over the menu.
    root.child(dynamic(move || {
        untracked(|| {
            popup::hold_open();
            menu_content(close_focus.content(), props.children)
        })
    }))
}

/// The scale origin of a popup placed at the pointer, on `side` of it: its
/// corner there (the top start corner below the pointer, the bottom one
/// above it), so it zooms out of the pointer.
fn at_pointer(s: StyleRefinement, side: Placement) -> StyleRefinement {
    match side {
        Placement::Top => s.origin_bottom_left(),
        _ => s.origin_top_left(),
    }
}
