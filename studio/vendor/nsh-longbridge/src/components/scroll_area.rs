//! `ScrollArea`: a region that scrolls its content vertically,
//! horizontally or both, over a core scroll view, with `nsh/base`'s
//! `Scrollbar` over each edge that scrolls (the thumb following the
//! content, the drag, the press on the track, when it shows and how it
//! fades). The library adds the look (thin, rounded bars from tokens),
//! their placement, and where they replace the platform's indicator: on
//! the desktops; touch screens and terminals keep their own. API:
//! `docs/components/scroll-area.md`.

pub use nsh_base::ScrollbarMode;
use nsh_base::{ScrollbarTarget, scrollbar as base_scrollbar, terminal::is_terminal};
use nsh_core::{
    element::{ElementRef, Style},
    geometry::Axis,
    prelude::*,
};

use crate::{
    foundation::scrollbar,
    theme::{Theme, theme},
};

/// Which ways a [`ScrollArea`] scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum ScrollAreaOrientation {
    /// Up and down, with a bar over the end edge.
    #[default]
    Vertical,
    /// Sideways, with a bar over the bottom edge.
    Horizontal,
    /// Both ways, with both bars, each stopping before the corner.
    Both,
}

impl ScrollAreaOrientation {
    fn vertical(self) -> bool {
        self != Self::Horizontal
    }

    fn horizontal(self) -> bool {
        self != Self::Vertical
    }
}

/// The props of [`ScrollArea`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ScrollAreaProps {
    /// Which ways the content scrolls (default `"vertical"`), each with its
    /// bar. Read when the area is made.
    #[prop(default)]
    pub orientation: Prop<ScrollAreaOrientation>,
    /// When the bars show (default `"scrolling"`): while the content
    /// scrolls (`"scrolling"`), also while the pointer is on a bar
    /// (`"hover"`: a hidden bar then takes the pointer over its strip), or
    /// always (`"always"`); never while the content fits. The desktops
    /// only: touch screens keep the platform's indicator.
    #[prop(default)]
    pub mode: Prop<ScrollbarMode>,
    /// Tailwind classes of each bar, its track (its width: `w-4`; its
    /// fill), after its look.
    pub scrollbar_class: Prop<Option<SharedString>>,
    /// The inline style of each bar, its track.
    #[prop(default)]
    pub scrollbar_style: Prop<Style>,
    /// Tailwind classes of each bar's thumb (its fill: `bg-primary/40`),
    /// after its look.
    pub thumb_class: Prop<Option<SharedString>>,
    /// The inline style of each bar's thumb.
    #[prop(default)]
    pub thumb_style: Prop<Style>,
    /// The content that scrolls.
    pub children: Prop<Children>,
}

/// A region that scrolls its content: sized by its `class` (`h-72 w-48
/// rounded-md border`), clipping the content to its corners. On the
/// desktops, thin rounded bars in the theme's look over the edges that
/// scroll, shown while it scrolls, replace the platform's indicator;
/// touch screens and terminals keep their own (decided when it is made).
#[component]
pub fn ScrollArea(props: ScrollAreaProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let orientation = props.orientation.get_untracked();
    // The library's bars only where a bar is a target and NSH draws the
    // indicator itself (the desktops, the web on one); touch screens keep
    // the system's indicator, a terminal its own bars.
    let drawn = is_desktop() && !is_terminal();
    let vertical = element_ref();
    let horizontal = element_ref();
    // Whether each axis overflows: with both bars, one stops before the
    // corner only while the other can show (a bar never shows while its
    // content fits).
    let overflows = |target: ElementRef| {
        let over = signal(false);
        if drawn && orientation == ScrollAreaOrientation::Both {
            watch_scroll(
                move || target.node(),
                move |e: &ScrollEvent| {
                    let range = if target == vertical {
                        e.content_size.height.0 - e.size.height.0
                    } else {
                        e.content_size.width.0 - e.size.width.0
                    };
                    // As `nsh/base`'s bar decides that it scrolls.
                    if over.get_untracked() != (range > 1.0) {
                        over.set(range > 1.0);
                    }
                },
            );
        }
        over
    };
    let (v_over, h_over) = (overflows(vertical), overflows(horizontal));
    let content = match orientation {
        ScrollAreaOrientation::Vertical => grow(scroll())
            .element_ref(&vertical)
            .scrollbar(!drawn)
            .child(props.children)
            .into_element(),
        ScrollAreaOrientation::Horizontal => grow(scroll().horizontal())
            .element_ref(&horizontal)
            .scrollbar(!drawn)
            .child(props.children)
            .into_element(),
        // A horizontal scroll view as wide as the vertical one's viewport,
        // as `nsh/base`'s `DataTable` nests them: the bars are placed by the
        // area, so the horizontal one stays at its bottom edge.
        ScrollAreaOrientation::Both => grow(scroll())
            .element_ref(&vertical)
            .scrollbar(!drawn)
            .child(
                scroll()
                    .horizontal()
                    .element_ref(&horizontal)
                    .scrollbar(!drawn)
                    .child(props.children),
            )
            .into_element(),
    };
    view()
        .relative()
        .flex_col()
        .overflow_hidden()
        .child(content)
        .when(drawn && orientation.vertical(), |v| {
            v.child(bar(t, &props, Axis::Vertical, vertical, h_over))
        })
        .when(drawn && orientation.horizontal(), |v| {
            v.child(bar(t, &props, Axis::Horizontal, horizontal, v_over))
        })
}

/// A scroll view that grows and shrinks with the area: the root's class
/// sizes it (`h-72`, `max-h-72`), and a root without a height is as tall
/// as the content.
fn grow(s: Scroll) -> Scroll {
    s.flex_auto().min_h(px(0.0)).min_w(px(0.0))
}

/// The bar of `axis` over the area's edge, following `target`; it stops
/// before the corner while `corner` (the other bar can show).
fn bar(
    t: Theme,
    props: &ScrollAreaProps,
    axis: Axis,
    target: ElementRef,
    corner: Signal<bool>,
) -> impl IntoElement {
    let app_bar = props.scrollbar_class;
    let app_thumb = props.thumb_class;
    let mut bar = base_scrollbar()
        .scroll(ScrollbarTarget::Ref(target))
        .axis(axis)
        .mode(props.mode)
        .motion(move || scrollbar::fades(t))
        .thumb_class(move || Some(scrollbar::thumb_class(t, axis).then(app_thumb.get())))
        .app_class(move || Some(scrollbar::track_class(t, axis, corner.get()).then(app_bar.get())))
        .inline_style(props.scrollbar_style);
    bar.__element().__props_mut().thumb_style = props.thumb_style;
    // Over the whole area, the pointer going through to the content but
    // where the bar takes it (as `nsh/base`'s built-in bars are placed).
    // The scroll view is what assistive technologies scroll: the bar
    // repeats it for the pointer, out of their sight.
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .accessible(false)
        .accessibility_elements_hidden(true)
        .child(bar)
}
