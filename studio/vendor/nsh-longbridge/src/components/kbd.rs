//! `Kbd` and `KbdGroup`: key caps, a key or a key combination
//! drawn as small caps. No behavior. API: `docs/components/kbd.md`.

use nsh_core::prelude::*;

use crate::{
    components::{
        button::button_foreground,
        tooltip::{
            TOOLTIP_BORDER_WIDTH, TOOLTIP_FOREGROUND, TOOLTIP_PADDING_Y, TOOLTIP_RADIUS, in_tooltip,
        },
    },
    foundation::{
        icon::{provide_icon_size, provide_text_color},
        size::Size,
        typography::{line_height, medium},
    },
    theme::{
        seeds::SPACING,
        semantic::{FONT_SIZE_XS, MUTED, MUTED_FOREGROUND, RADIUS_SM, RADIUS_XS},
        theme,
    },
    tokens,
};

tokens! {
    /// The cap's fill.
    KBD: Color = "kbd" => |t| t.color(MUTED),
    /// The cap's text and icons.
    KBD_FOREGROUND: Color = "kbd-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// The cap's fill inside a tooltip: its text color at 20 %, 10 % in the
    /// dark (`bg-background/20`, `dark:bg-background/10`).
    KBD_TOOLTIP: Color = "kbd-tooltip" => |t| t.light_dark(t.color(TOOLTIP_FOREGROUND).opacity(0.2), t.color(TOOLTIP_FOREGROUND).opacity(0.1)),
    /// The cap's text inside a tooltip.
    KBD_TOOLTIP_FOREGROUND: Color = "kbd-tooltip-foreground" => |t| t.color(TOOLTIP_FOREGROUND),
    /// The cap's fill inside a `Button`: the button's text color at this
    /// opacity (its text is the button's text color).
    KBD_BUTTON_OPACITY: Number = "kbd-button-opacity" => |t| t.value(0.15),
    /// The cap's corner radius.
    KBD_RADIUS: Length = "kbd-radius" => |t| t.length(RADIUS_SM),
    /// The cap's corner radius inside a tooltip: concentric with the
    /// bubble, which it fills from top to bottom but for its edge and
    /// padding (`tooltip-radius` − `tooltip-border-width` −
    /// `tooltip-padding-y`), and no less than `radius-xs`, so a cap never
    /// turns square.
    KBD_TOOLTIP_RADIUS: Length = "kbd-tooltip-radius" => |t| t.max(t.length(TOOLTIP_RADIUS) - t.length(TOOLTIP_BORDER_WIDTH) - t.length(TOOLTIP_PADDING_Y), t.length(RADIUS_XS)),
    /// The cap's height, and its least width (a single character is
    /// square).
    KBD_HEIGHT: Length = "kbd-height" => |t| t.length(SPACING) * 5.0,
    /// The cap's horizontal padding.
    KBD_PADDING_X: Length = "kbd-padding-x" => |t| t.length(SPACING),
    /// The cap's text size.
    KBD_FONT_SIZE: Length = "kbd-font-size" => |t| t.length(FONT_SIZE_XS),
    /// The gap between the caps of a `KbdGroup`.
    KBD_GROUP_GAP: Length = "kbd-group-gap" => |t| t.length(SPACING),
}

/// The props of [`Kbd`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct KbdProps {
    /// The key's name (`⌘`, `K`, `Ctrl`), or one of the library's icons.
    pub children: Prop<Children>,
}

/// A key cap: a key's name as a small muted cap, for
/// shortcuts in buttons, menus and tooltips. It does not parse key names:
/// give it the platform's form (`keymap.label("mod+k")`). Inside a
/// `Tooltip` it takes the tooltip's colors; inside a `Button`, the
/// button's text color, and that color faint as its fill.
#[component]
pub fn Kbd(props: KbdProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    provide_text_color();
    let t = theme();
    let tooltip = in_tooltip();
    // In a button (not in a tooltip inside one): its text color.
    let button = if tooltip { None } else { button_foreground() };
    let font_size = move || t.length(KBD_FONT_SIZE);
    provide_icon_size(|| Size::Xs);
    view()
        .flex_row()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .gap(move || t.length(SPACING))
        .h(move || t.length(KBD_HEIGHT))
        .min_w(move || t.length(KBD_HEIGHT))
        .px(move || t.length(KBD_PADDING_X))
        .rounded(move || {
            if tooltip {
                t.length(KBD_TOOLTIP_RADIUS)
            } else {
                t.length(KBD_RADIUS)
            }
        })
        .bg(move || match button {
            Some(color) => color.get().opacity(t.number(KBD_BUTTON_OPACITY)),
            None if tooltip => t.color(KBD_TOOLTIP),
            None => t.color(KBD),
        })
        // In a button its text is the button's, set nowhere here: it
        // follows the button's hover and pressed colors too.
        .when(button.is_none(), |v| {
            v.text_color(move || {
                if tooltip {
                    t.color(KBD_TOOLTIP_FOREGROUND)
                } else {
                    t.color(KBD_FOREGROUND)
                }
            })
        })
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .font_weight(medium(t))
        .whitespace_nowrap()
        .select_none()
        .pointer_events(PointerEvents::None)
        .children_each(props.children, |child, _| text("").child(child))
}

/// The props of [`KbdGroup`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct KbdGroupProps {
    /// The caps, and the app's own words between them (`+`, `then`).
    pub children: Prop<Children>,
}

/// Key caps in a row, `kbd-group-gap` apart: a key combination
/// (`Ctrl` `+` `B`).
#[component]
pub fn KbdGroup(props: KbdGroupProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    view()
        .flex_row()
        .items_center()
        .gap(move || t.length(KBD_GROUP_GAP))
        .child(props.children)
}
