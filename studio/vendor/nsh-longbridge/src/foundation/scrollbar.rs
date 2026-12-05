//! The scroll bar look: what the library's scroll bars share (`ScrollArea`'s
//! today; later a list's or a table's), drawn on `nsh/base`'s `Scrollbar`
//! from the `scrollbar-*` tokens: the track's thickness, padding and fill,
//! the thumb's fill, hover fill and corners, and the bars' fades. One set
//! of tokens, so a theme that changes `scrollbar-thumb` changes every bar.
//! `ScrollArea`'s spec owns them.

use nsh_base::ScrollbarMotion;
use nsh_core::{geometry::Axis, prelude::*};

use super::{class::Classes, motion};
use crate::{
    theme::{
        TRANSPARENT, Theme,
        seeds::SPACING,
        semantic::{DURATION_SLOW, MUTED_FOREGROUND},
    },
    tokens,
};

tokens! {
    /// The bar's track fill (none: the thumb alone shows).
    SCROLLBAR: Color = "scrollbar" => |_| TRANSPARENT,
    /// The bar's thickness across its axis, its padding included.
    SCROLLBAR_WIDTH: Length = "scrollbar-width" => |t| t.length(SPACING) * 2.5,
    /// The room between the bar's edges and its thumb.
    SCROLLBAR_PADDING: Length = "scrollbar-padding" => |t| t.length(SPACING) * 0.5,
    /// The thumb's fill.
    SCROLLBAR_THUMB: Color = "scrollbar-thumb" => |t| t.color(MUTED_FOREGROUND).opacity(0.4),
    /// The thumb's fill under the pointer and while it is dragged.
    SCROLLBAR_THUMB_HOVER: Color = "scrollbar-thumb-hover" => |t| t.color(MUTED_FOREGROUND).opacity(0.6),
    /// The thumb's corner radius: half its thickness, a round thumb.
    SCROLLBAR_THUMB_RADIUS: Length = "scrollbar-thumb-radius" => |t| (t.length(SCROLLBAR_WIDTH) - t.length(SCROLLBAR_PADDING) * 2.0) * 0.5,
}

/// The track of a bar of `axis` over its view's edge (the end side for a
/// vertical one, the bottom for a horizontal one), positioned absolutely:
/// its thickness, the padding around its thumb and its fill. `corner`: the
/// other axis's bar can show, so this one stops a bar's width before the
/// corner they share.
pub(crate) fn track_class(t: Theme, axis: Axis, corner: bool) -> Classes {
    let width = t.length(SCROLLBAR_WIDTH);
    let short = if corner { width } else { px(0.0) };
    let c = Classes::new().push("absolute");
    let c = match axis {
        Axis::Vertical => c
            .push("top-0 end-0")
            .length("", "w", width)
            .length("", "bottom", short),
        Axis::Horizontal => c
            .push("start-0 bottom-0")
            .length("", "h", width)
            .length("", "end", short),
    };
    c.length("", "p", t.length(SCROLLBAR_PADDING))
        .color("", "bg", t.color(SCROLLBAR))
}

/// The thumb of a bar of `axis`: across the track's content box, round,
/// its fill darker under the pointer and while dragged, the color
/// transitioning over `duration` (none with reduced motion).
pub(crate) fn thumb_class(t: Theme, axis: Axis) -> Classes {
    let hover = t.color(SCROLLBAR_THUMB_HOVER);
    Classes::new()
        .push(match axis {
            Axis::Vertical => "w-full",
            Axis::Horizontal => "h-full",
        })
        .length("", "rounded", t.length(SCROLLBAR_THUMB_RADIUS))
        .color("", "bg", t.color(SCROLLBAR_THUMB))
        .color("hover", "bg", hover)
        .color("active", "bg", hover)
        .push("transition-colors")
        .push(&format!("duration-[{}ms]", motion::duration(t).round()))
}

/// The bars' fades: in over `duration`, out over `duration-slow`
/// (`nsh/base` drops them with reduced motion and in the `always` mode).
pub(crate) fn fades(t: Theme) -> ScrollbarMotion {
    let mut m = ScrollbarMotion::default();
    m.enter = f64::from(motion::duration(t));
    m.exit = f64::from(if reduce_motion() {
        0.0
    } else {
        t.number(DURATION_SLOW)
    });
    m
}
