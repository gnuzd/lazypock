//! `Breadcrumb` and its parts: where the current page sits in the app's
//! hierarchy, a navigation landmark around a wrapping row of links to its
//! ancestors, separators, an ellipsis for levels left out, and the current
//! page. The links and the page are `nsh/base`'s `Link` (presses, keys,
//! focus, the link role, the current page for screen readers); the library
//! adds the look. API: `docs/components/breadcrumb.md`.

use std::{cell::Cell, rc::Rc};

use nsh_base::link as base_link;
use nsh_core::{element::layout_rtl, prelude::*};

use crate::{
    foundation::{
        class::Classes,
        icon::{IconName, icon_view, provide_icon_size, provide_text_color},
        labels::{self, Label},
        motion,
        press::{PressEvent, Reports},
        size::{Size, hit_slop, pointer},
        typography::line_height,
    },
    theme::{
        Theme,
        seeds::SPACING,
        semantic::{
            BORDER_WIDTH, FOREGROUND, ICON_SIZE_MD, ICON_SIZE_SM, MUTED_FOREGROUND, RADIUS_SM,
            RING, RING_OPACITY, RING_WIDTH, TEXT_SM, TOUCH_TARGET,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The trail's text: the links at rest, the separators, the ellipsis.
    BREADCRUMB_FOREGROUND: Color = "breadcrumb-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// A link's text under the pointer.
    BREADCRUMB_LINK_HOVER_FOREGROUND: Color = "breadcrumb-link-hover-foreground" => |t| t.color(FOREGROUND),
    /// The focus ring around a link.
    BREADCRUMB_LINK_RING: Color = "breadcrumb-link-ring" => |t| t.color(RING).opacity(t.number(RING_OPACITY)),
    /// The edge a focused link takes inside it on a touch screen, where
    /// focus draws no ring.
    BREADCRUMB_LINK_BORDER_FOCUS: Color = "breadcrumb-link-border-focus" => |t| t.color(RING),
    /// The current page's text.
    BREADCRUMB_PAGE_FOREGROUND: Color = "breadcrumb-page-foreground" => |t| t.color(FOREGROUND),
    /// The trail's text size: Tailwind's `text-sm`.
    BREADCRUMB_FONT_SIZE: Length = "breadcrumb-font-size" => |t| t.length(TEXT_SM),
    /// The space between the items and the separators: less on a touch
    /// screen, where more of a trail fits a phone's width.
    BREADCRUMB_GAP: Length = "breadcrumb-gap" => |t| t.pointer_touch(t.length(SPACING) * 2.5, t.length(SPACING) * 1.5),
    /// The space inside an item (a link and its menu) and inside a link
    /// (an icon and its words).
    BREADCRUMB_ITEM_GAP: Length = "breadcrumb-item-gap" => |t| t.length(SPACING) * 1.5,
}

/// The height of one line of the trail.
fn line(t: Theme) -> Points {
    line_height(t.length(BREADCRUMB_FONT_SIZE))
}

/// The props of [`Breadcrumb`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BreadcrumbProps {
    /// What screen readers call the navigation landmark ("Breadcrumb" by
    /// default).
    pub accessibility_label: Prop<Option<SharedString>>,
    /// A `BreadcrumbList`.
    pub children: Prop<Children>,
}

/// A breadcrumb: where the current page sits in the app's hierarchy, a
/// navigation landmark around a `BreadcrumbList` of links to its ancestors
/// ending with the page itself.
#[component]
pub fn Breadcrumb(props: BreadcrumbProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    provide_icon_size(|| Size::Sm);
    view()
        .role(AccessibilityRole::Navigation)
        .label(move || {
            props
                .accessibility_label
                .get()
                .unwrap_or_else(|| labels::text(Label::Breadcrumb))
        })
        .child(props.children)
}

/// The props of [`BreadcrumbList`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BreadcrumbListProps {
    /// `BreadcrumbItem`s and `BreadcrumbSeparator`s, in order.
    pub children: Prop<Children>,
}

/// A breadcrumb's row of items and separators, in the trail's muted text;
/// it wraps when too long for its width. On a touch screen wrapped rows sit
/// a touch target apart, so the links' hit slops meet without overlapping.
#[component]
pub fn BreadcrumbList(props: BreadcrumbListProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    provide_text_color();
    let t = theme();
    view()
        .app_class(move || {
            let font_size = t.length(BREADCRUMB_FONT_SIZE);
            Some(
                Classes::new()
                    .push("flex-row flex-wrap items-center")
                    .length("", "gap-x", t.length(BREADCRUMB_GAP))
                    .length("", "gap-y", row_gap(t))
                    .color("", "text", t.color(BREADCRUMB_FOREGROUND))
                    .length("", "text", font_size)
                    .length("", "leading", line_height(font_size))
                    .build(),
            )
        })
        .child(props.children)
}

/// The space between wrapped rows: `breadcrumb-gap`, and on a touch screen
/// at least what puts two lines a touch target apart (24 for a 20 line).
fn row_gap(t: Theme) -> Points {
    let gap = t.length(BREADCRUMB_GAP);
    if pointer() {
        gap
    } else {
        gap.max(t.length(TOUCH_TARGET) - line(t))
    }
}

/// The props of [`BreadcrumbItem`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BreadcrumbItemProps {
    /// A `BreadcrumbLink`, a `BreadcrumbPage` or a `BreadcrumbEllipsis`,
    /// with a menu or an icon beside it.
    pub children: Prop<Children>,
}

/// One level of a breadcrumb: a row holding its link, the current page or
/// an ellipsis, and what goes with it.
#[component]
pub fn BreadcrumbItem(props: BreadcrumbItemProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    view()
        .app_class(move || {
            Some(
                Classes::new()
                    .push("flex-row items-center")
                    .length("", "gap", t.length(BREADCRUMB_ITEM_GAP))
                    .build(),
            )
        })
        .child(props.children)
}

/// The props of [`BreadcrumbLink`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BreadcrumbLinkProps {
    /// Where it goes: a path of the app's (reported in `onOpen`, the app
    /// routing there) or a URL with a scheme (opened outside the app).
    /// Shown in a hint while the pointer rests on the link.
    pub href: Prop<Option<SharedString>>,
    /// How far outside its bounds presses still count. Left out: on touch
    /// screens presses count up to 44 points around its line; nothing
    /// otherwise. Given: used as is.
    pub hit_slop: Prop<Option<EdgeInsets>>,
    /// Its words, or an icon.
    pub children: Prop<Children>,
}

/// The events of a [`BreadcrumbLink`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum BreadcrumbLinkEvent {
    /// It opens its `href` (a press, a click, Return or Space): the app
    /// routes to a path of its own here. Not without `href`.
    #[args(href)]
    Open(SharedString),
    /// It was pressed, after `onOpen` (also without `href`): where, with
    /// which modifier keys, how many clicks and by which pointer (`null`
    /// from the keyboard).
    #[args(event)]
    Press(PressEvent),
}

/// A link to an ancestor level of a breadcrumb: in the trail's color,
/// turning `foreground` under the pointer, with a focus ring. On touch
/// screens presses count up to 44 points around it.
#[component]
pub fn BreadcrumbLink(
    props: BreadcrumbLinkProps,
    cx: Scope<BreadcrumbLinkEvent>,
) -> impl IntoElement {
    let t = theme();
    // A press is heard twice: its data on the root (`Reports`), and
    // `nsh/base`'s `Press`, after its `Open`. Whichever comes second
    // reports it, so `onPress` follows `onOpen` with this press's data in
    // either order.
    let pair = Rc::new(PressPair::default());
    let heard = pair.clone();
    let root = base_link()
        .href(props.href)
        .on_open(move |href: &SharedString| cx.emit(BreadcrumbLinkEvent::Open(href.clone())))
        .on_press(move || {
            if let Some(e) = pair.pressed() {
                cx.emit(BreadcrumbLinkEvent::Press(e))
            }
        })
        .hit_slop(move || props.hit_slop.get().unwrap_or_else(|| hit_slop(t, line(t))))
        .app_class(move || Some(link_class(t)))
        .child(props.children);
    Reports::press(move |e| {
        if let Some(e) = heard.heard(e) {
            cx.emit(BreadcrumbLinkEvent::Press(e))
        }
    })
    .listen(root, || false)
}

/// One press as its two halves arrive: its data (`heard`) and `nsh/base`'s
/// `Press` (`pressed`), in either order. The second half returns the press
/// to report, and leaves nothing behind for the next press.
#[derive(Default)]
struct PressPair {
    /// The data heard before the `Press`.
    data: Cell<Option<PressEvent>>,
    /// A `Press` came before its data.
    waiting: Cell<bool>,
}

impl PressPair {
    /// The press's data: the press to report when its `Press` came first.
    fn heard(&self, e: PressEvent) -> Option<PressEvent> {
        if self.waiting.take() {
            Some(e)
        } else {
            self.data.set(Some(e));
            None
        }
    }

    /// `nsh/base`'s `Press`: the press to report when its data came first.
    fn pressed(&self) -> Option<PressEvent> {
        match self.data.take() {
            Some(e) => Some(e),
            None => {
                self.waiting.set(true);
                None
            }
        }
    }
}

/// A link's look as classes, so the app's `class` goes over it: the hover
/// color, the focus ring (an edge inside it on a touch screen), the color
/// transition.
fn link_class(t: Theme) -> SharedString {
    let hover = t.color(BREADCRUMB_LINK_HOVER_FOREGROUND);
    let c = Classes::new()
        .push("flex-row items-center")
        .length("", "gap", t.length(BREADCRUMB_ITEM_GAP))
        .length("", "rounded", t.length(RADIUS_SM))
        .color("hover", "text", hover)
        .color("active", "text", hover);
    let c = if pointer() {
        c.length("focus-visible", "ring", t.length(RING_WIDTH))
            .color("focus-visible", "ring", t.color(BREADCRUMB_LINK_RING))
    } else {
        c.length("focus-visible", "inset-ring", t.length(BORDER_WIDTH))
            .color(
                "focus-visible",
                "inset-ring",
                t.color(BREADCRUMB_LINK_BORDER_FOCUS),
            )
    };
    c.push("transition-all ease-in-out")
        .push(&format!("duration-[{}ms]", motion::duration(t).round()))
        .build()
}

/// The props of [`BreadcrumbPage`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BreadcrumbPageProps {
    /// The page's name.
    pub children: Prop<Children>,
}

/// The current page, the last level of a breadcrumb: in `foreground`, not
/// pressed or focused, announced as the current page.
#[component]
pub fn BreadcrumbPage(props: BreadcrumbPageProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    base_link()
        .current(true)
        .disabled(true)
        .app_class(move || {
            Some(
                Classes::new()
                    .push("flex-row items-center")
                    .color("", "text", t.color(BREADCRUMB_PAGE_FOREGROUND))
                    .build(),
            )
        })
        .child(props.children)
}

/// The props of [`BreadcrumbSeparator`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BreadcrumbSeparatorProps {
    /// What separates two items (`"/"`, another icon); a chevron when left
    /// out.
    pub children: Prop<Children>,
}

/// What separates two items of a breadcrumb: a chevron pointing along the
/// trail (`chevron-right`, `chevron-left` right to left), or its children.
/// Hidden from screen readers.
#[component]
pub fn BreadcrumbSeparator(
    props: BreadcrumbSeparatorProps,
    _cx: Scope<NoEvent>,
) -> impl IntoElement {
    let t = theme();
    let own = move || !props.children.with(|c| c.is_empty());
    let name = move || {
        if layout_rtl() {
            IconName::ChevronLeft
        } else {
            IconName::ChevronRight
        }
    };
    // The chevron is always there, hidden while the app gives children, so
    // children that come and go switch between them.
    view()
        .accessible(false)
        .accessibility_elements_hidden(true)
        .app_class(Some("flex-row items-center".into()))
        .child(icon_view(t, name, move || t.length(ICON_SIZE_SM)).style_when(own, |s| s.hidden()))
        .child(props.children)
}

/// The props of [`BreadcrumbEllipsis`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct BreadcrumbEllipsisProps {}

/// Levels of a breadcrumb left out: an ellipsis, a square as tall as a
/// line of the trail. Hidden from screen readers; inside a `Button` in a
/// `DropdownMenu`'s trigger, it opens a menu of them, the button naming
/// it.
#[component]
pub fn BreadcrumbEllipsis(
    _props: BreadcrumbEllipsisProps,
    _cx: Scope<NoEvent>,
) -> impl IntoElement {
    let t = theme();
    view()
        .accessible(false)
        .accessibility_elements_hidden(true)
        .app_class(move || {
            Some(
                Classes::new()
                    .push("flex-row items-center justify-center flex-shrink-0")
                    .length("", "size", line(t))
                    .build(),
            )
        })
        .child(icon_view(
            t,
            || IconName::Ellipsis,
            move || t.length(ICON_SIZE_MD),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(clicks: u32) -> PressEvent {
        PressEvent {
            click_count: clicks,
            ..PressEvent::default()
        }
    }

    /// Each press is reported once, with its own data, whichever half
    /// comes first, and nothing is left for the next press.
    #[test]
    fn a_press_is_reported_once_with_its_data_in_either_order() {
        let pair = PressPair::default();
        // Data first.
        assert_eq!(pair.heard(press(1)), None);
        assert_eq!(pair.pressed(), Some(press(1)));
        // `Press` first.
        assert_eq!(pair.pressed(), None);
        assert_eq!(pair.heard(press(0)), Some(press(0)));
        // Data first again: the previous press left nothing.
        assert_eq!(pair.heard(press(2)), None);
        assert_eq!(pair.pressed(), Some(press(2)));
        assert_eq!(pair.data.take(), None);
        assert!(!pair.waiting.get());
    }
}
