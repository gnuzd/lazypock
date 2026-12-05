//! `ButtonGroup`, `ButtonGroupSeparator` and `ButtonGroupText`: buttons,
//! a split button, a field and a select joined into one row (or column),
//! with shared outer corners and one line between items. `nsh/base` has no
//! counterpart. The group is a view with the `group` role; it provides a
//! context the library's `Button`, `Input`, `Select` and `DropdownMenu`
//! read ([`join`]): inside it they drop their inner corners, and one with
//! an edge steps back over the item before it, so a boundary is one line,
//! by their place in the row. The library's components that are not items
//! end the group for what they hold ([`clear`]).
//! API:
//! `docs/components/button-group.md`.
//!
//! An item that is the group's child itself (a `Button`, an `Input`) takes
//! its place from NSH's `first:` / `last:` variants. One whose drawn part
//! sits inside `nsh/base`'s own views (a `Select`'s trigger, a
//! `DropdownMenu`'s) cannot: those views do not hand their place on to
//! what is inside them. Its root, the group's child, measures where it is
//! in the group instead ([`Place`]), and the part draws by that.

use nsh_core::{
    element::{TextPartStyle, layout_rtl},
    geometry::{Axis, Bounds, Size as Extent},
    prelude::*,
};

use super::button::{
    BUTTON_OUTLINE_BORDER, BUTTON_OUTLINE_SHADOW, BUTTON_RADIUS, content_gap, height_token,
    padding_token,
};
use crate::{
    foundation::{
        class::Classes,
        icon::{provide_icon_size, provide_text_color},
        shadow,
        size::Size,
        typography::{font_size_token, label_or_as_is, line_height, medium},
    },
    theme::{
        semantic::{BORDER_WIDTH, FOREGROUND, INPUT, MUTED},
        theme,
    },
    tokens,
};

tokens! {
    /// A text item's fill.
    BUTTON_GROUP_TEXT: Color = "button-group-text" => |t| t.color(MUTED),
    /// A text item's words and icons.
    BUTTON_GROUP_TEXT_FOREGROUND: Color = "button-group-text-foreground" => |t| t.color(FOREGROUND),
    /// The line a separator draws between two items.
    BUTTON_GROUP_SEPARATOR: Color = "button-group-separator" => |t| t.color(INPUT),
}

/// Within this many points of the group's edge, an item is at it.
const AT_EDGE: f32 = 0.5;

/// What an item finds of the group it is in.
#[derive(Clone, Copy)]
pub(crate) struct InGroup {
    orientation: Prop<Axis>,
    /// The group's size, once laid out.
    size: Signal<Option<Extent<Points>>>,
}

impl InGroup {
    /// The items run top to bottom.
    pub(crate) fn vertical(&self) -> bool {
        self.orientation.get() == Axis::Vertical
    }

    /// A place to measure, for an item whose drawn part sits inside views
    /// that do not hand their place on: its root records its frame
    /// ([`Place::record`], from its `onLayout`).
    pub(crate) fn measure(&self) -> Place {
        Place {
            group: *self,
            frame: signal(None),
        }
    }
}

/// Where an item is in its group, measured from its root's frame: for an
/// item whose drawn part `first:` and `last:` cannot reach. Unknown until
/// the first layout, it is drawn as alone until then.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    group: InGroup,
    frame: Signal<Option<Bounds<Points>>>,
}

impl Place {
    /// The item's root was laid out at `frame` (relative to the group).
    pub(crate) fn record(&self, frame: &Bounds<Points>) {
        if self.frame.get_untracked() != Some(*frame) {
            self.frame.set(Some(*frame));
        }
    }

    /// Whether it is at the group's leading edge (`lead`: start or top) or
    /// at its trailing one. Both until it is measured: it is drawn as
    /// alone until then (whole corners, no step back), so a frame drawn
    /// before the first layout shows a whole control, not a cut one.
    fn at(&self, lead: bool) -> bool {
        let (Some(frame), Some(size)) = (self.frame.get(), self.group.size.get()) else {
            return true;
        };
        let (from, length, whole) = if self.group.vertical() {
            (frame.origin.y.0, frame.size.height.0, size.height.0)
        } else {
            (frame.origin.x.0, frame.size.width.0, size.width.0)
        };
        let at_origin = from <= AT_EDGE;
        let at_far = from + length >= whole - AT_EDGE;
        // A right-to-left row starts at the right.
        let flipped = !self.group.vertical() && layout_rtl();
        if lead == flipped { at_far } else { at_origin }
    }

    fn first(&self) -> bool {
        self.at(true)
    }

    fn last(&self) -> bool {
        self.at(false)
    }
}

/// How an item joins the group it is in.
#[derive(Clone, Copy, Default)]
pub(crate) enum Join {
    /// Not in a group: whole corners and edge.
    #[default]
    Alone,
    /// The group's own child: by `first:` / `last:`.
    Child(InGroup),
    /// Inside a group's child that measured its place.
    Placed(Place),
}

impl Join {
    fn group(self) -> Option<InGroup> {
        match self {
            Join::Alone => None,
            Join::Child(g) => Some(g),
            Join::Placed(p) => Some(p.group),
        }
    }

    /// It is in a group.
    pub(crate) fn joined(self) -> bool {
        self.group().is_some()
    }

    /// Its group runs top to bottom.
    fn vertical(self) -> bool {
        self.group().is_some_and(|g| g.vertical())
    }

    /// It is in a group that runs across: a field there takes the room the
    /// other items leave.
    pub(crate) fn along_row(self) -> bool {
        self.joined() && !self.vertical()
    }

    /// A child's place classes, for corners `radius` and an edge `border`
    /// wide (0 without one): the first item's start corners (top in a
    /// column), the last item's end corners (bottom), and for an item with
    /// an edge but the first, a step back of `border` over the item before
    /// it.
    fn place_class(g: InGroup, radius: Points, border: Points) -> SharedString {
        let (lead, trail, back) = if g.vertical() {
            ("rounded-t", "rounded-b", "mt")
        } else {
            ("rounded-s", "rounded-e", "ms")
        };
        Classes::new()
            .length("first", lead, radius)
            .length("last", trail, radius)
            .push_if(
                border.0 > 0.0,
                &format!("-{back}-[{}px] first:{back}-0", border.0),
            )
            .build()
    }

    /// `el`'s corners (`radius`) and edge (`border` wide, on all four
    /// sides): whole alone; in a group, by its place: no inner corners, and
    /// an item with an edge but the first steps back over the item before
    /// it by its edge's width. So the edges at a boundary between two edged
    /// items are one line, and an edged item after a filled one (`default`,
    /// `secondary`) still closes its start side. In a group the focus ring
    /// is drawn inside the edge (`ring-inset`): outside, the next item
    /// would cover part of it. A child's place goes in its class
    /// (`app_class`), so the caller sets no class of its own on `el`.
    pub(crate) fn edged<E: Styled + Element>(
        self,
        el: E,
        radius: impl Fn() -> Points + Copy + 'static,
        border: impl Fn() -> Points + Copy + 'static,
    ) -> E {
        let el = el.border(border);
        match self {
            Join::Alone => el.rounded(radius),
            Join::Child(g) => el
                .ring_inset()
                .rounded(px(0.0))
                .app_class(move || Some(Self::place_class(g, radius(), border()))),
            Join::Placed(p) => {
                // A column's first item rounds its top corners, its last
                // its bottom ones; a row's its start and end corners, the
                // start on the right in a right-to-left layout.
                let corner = move |top: bool, left: bool| {
                    let lead = if p.group.vertical() {
                        top
                    } else {
                        left != layout_rtl()
                    };
                    let round = if lead { p.first() } else { p.last() };
                    if round { radius() } else { px(0.0) }
                };
                let back = move || border().0 > 0.0 && !p.first();
                let step = move || px(-border().0);
                el.ring_inset()
                    .rounded_tl(move || corner(true, true))
                    .rounded_tr(move || corner(true, false))
                    .rounded_bl(move || corner(false, true))
                    .rounded_br(move || corner(false, false))
                    .style_when(move || back() && !p.group.vertical(), move |s| s.ms(step))
                    .style_when(move || back() && p.group.vertical(), move |s| s.mt(step))
            }
        }
    }

    /// The hit slop `slop` it would take alone, without its reach along the
    /// group (it would take its neighbors' presses), as a joined toggle's.
    pub(crate) fn slop(self, slop: EdgeInsets) -> EdgeInsets {
        if !self.joined() {
            slop
        } else if self.vertical() {
            EdgeInsets {
                top: px(0.0),
                bottom: px(0.0),
                ..slop
            }
        } else {
            EdgeInsets {
                left: px(0.0),
                right: px(0.0),
                ..slop
            }
        }
    }
}

/// How the item the caller makes joins the group it is in, read once when
/// it is made: the place its root measured (a `DropdownMenu`'s trigger),
/// else the group's own child, else alone. Ends the group for what the
/// item makes inside it (its children are not items).
pub(crate) fn join() -> Join {
    let join = match use_context::<Option<Place>>().flatten() {
        Some(place) => Join::Placed(place),
        None => current().map_or(Join::Alone, Join::Child),
    };
    clear();
    join
}

/// The group the caller's component is the child of, if any, without
/// ending it: for an item that measures its place and hands it to what it
/// makes ([`provide_place`]).
pub(crate) fn current() -> Option<InGroup> {
    use_context::<Option<InGroup>>().flatten()
}

/// Gives what the caller makes `place` (a `DropdownMenu`'s trigger, whose
/// `Button` then joins by it).
pub(crate) fn provide_place(place: Place) {
    provide_context(Some(place));
}

/// Ends the group for what is made below: an item's own content, an
/// overlay's content (`field::clear`), an input group's parts, and what a
/// component that is not an item holds (a popover's or a dialog's
/// trigger, a combobox's parts).
pub(crate) fn clear() {
    provide_context(None::<InGroup>);
    provide_context(None::<Place>);
}

/// The props of [`ButtonGroup`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ButtonGroupProps {
    /// Which way the items run: `"horizontal"` (the default), a row, or
    /// `"vertical"`, a column as wide as its widest item.
    #[prop(default = Axis::Horizontal)]
    pub orientation: Prop<Axis>,
    /// The items: `Button`s, a `DropdownMenu` whose trigger is a `Button`
    /// (a split button), an `Input`, a `Select`, `ButtonGroupText` and
    /// `ButtonGroupSeparator`, as direct children.
    pub children: Prop<Children>,
}

/// A button group: buttons, a split button (a button and a menu's
/// trigger), a field or a select joined into one row or column, the outer
/// corners shared and one line between items. Screen readers meet a
/// `group`, named by its `accessibilityLabel`. It adds no keys: each item
/// keeps its own Tab stop.
#[component]
pub fn ButtonGroup(props: ButtonGroupProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let size = signal(None::<Extent<Points>>);
    provide_context(Some(InGroup {
        orientation: props.orientation,
        size,
    }));
    provide_context(None::<Place>);
    let vertical = move || props.orientation.get() == Axis::Vertical;
    view()
        .role(AccessibilityRole::Group)
        .flex_row()
        .style_when(vertical, |s| s.flex_col())
        .items_stretch()
        // As wide as its items where a column stretches its children; the
        // app's class (`w-full`, `max-w-80`) goes over it, and a field in
        // it then fills what the buttons leave.
        .app_class(Some(SharedString::from("w-fit")))
        .on_layout(move |frame: &Bounds<Points>| {
            if size.get_untracked() != Some(frame.size) {
                size.set(Some(frame.size));
            }
        })
        .child(props.children)
}

/// The props of [`ButtonGroupSeparator`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ButtonGroupSeparatorProps {}

/// A line between two items of a [`ButtonGroup`] whose fills would
/// otherwise run together (a split button of `default` or `secondary`
/// buttons): across the group's direction, as tall (or wide) as the group.
/// Decorative: screen readers skip it.
#[component]
pub fn ButtonGroupSeparator(
    _props: ButtonGroupSeparatorProps,
    _cx: Scope<NoEvent>,
) -> impl IntoElement {
    let t = theme();
    let group = current();
    let vertical = move || group.is_some_and(|g| g.vertical());
    let thickness = move || t.length(BORDER_WIDTH);
    view()
        .flex_shrink_0()
        .self_stretch()
        .style_when(move || !vertical(), move |s| s.w(thickness))
        .style_when(vertical, move |s| s.h(thickness))
        .bg(move || t.color(BUTTON_GROUP_SEPARATOR))
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .accessibility_elements_hidden(true)
}

/// The props of [`ButtonGroupText`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ButtonGroupTextProps {
    /// Its height, text, icon and padding, as a `Button`'s of the same size
    /// (`xs`, `sm`, `md`, `lg`).
    #[prop(default)]
    pub size: Prop<Size>,
    /// Tailwind classes of the label: the part each string child sits in
    /// (its text takes the label's text classes).
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label part.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// What it says: a few words, an icon before or after them.
    pub children: Prop<Children>,
}

/// Words in a [`ButtonGroup`], in a box joined to the items beside it: a
/// label before a field ("https://", "Sort by"), a unit after it, a count
/// between two buttons. Not interactive: no focus, no presses; screen
/// readers read it as text.
#[component]
pub fn ButtonGroupText(props: ButtonGroupTextProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let join = join();
    let size = move || props.size.get();
    let font_size = move || t.length(font_size_token(size()));
    provide_icon_size(size);
    provide_text_color();
    let border = move || t.length(BORDER_WIDTH);
    let root = view()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .gap(move || content_gap(t, size()))
        .h(move || t.length(height_token(size())))
        .px(move || t.length(padding_token(size())) - border())
        .border_color(move || t.color(BUTTON_OUTLINE_BORDER))
        .bg(move || t.color(BUTTON_GROUP_TEXT))
        .text_color(move || t.color(BUTTON_GROUP_TEXT_FOREGROUND))
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .font_weight(medium(t))
        .whitespace_nowrap()
        .inline_style(move || shadow::shadow(t, shadow::level(t.number(BUTTON_OUTLINE_SHADOW))));
    join.edged(root, move || t.length(BUTTON_RADIUS), border)
        .children_each(props.children, move |child, _| {
            label_or_as_is(child, || {
                text("")
                    .app_class(props.label_class)
                    .inline_style(move || nsh_core::element::Style::from(props.label_style.get()))
            })
        })
}
