//! `ResizablePanelGroup` and `ResizablePanel`: panels side by side (or
//! stacked) that the user resizes by dragging the line between them, on
//! `nsh/base`'s resizable panels (the layout, the handles on every
//! boundary, the drag followed in the core, what screen readers adjust).
//! The library adds the look: the line, its color while held, and the grip
//! (`handleThumb`). API: `docs/components/resizable.md`.

use nsh_base::{resizable_panel as base_panel, resizable_panel_group as base_group};
use nsh_core::{StyleKey, StyleValue, element::Style, geometry::Axis, prelude::*};

use crate::{
    foundation::class::Classes,
    theme::{
        Theme,
        seeds::SPACING,
        semantic::{BORDER, BORDER_WIDTH, FOREGROUND, MUTED, OPACITY_DISABLED, RADIUS_XS, RING},
        theme,
    },
    tokens,
};

tokens! {
    /// The line on each boundary between two panels.
    RESIZABLE_HANDLE: Color = "resizable-handle" => |t| t.color(BORDER),
    /// The line while it is pressed or dragged.
    RESIZABLE_HANDLE_ACTIVE: Color = "resizable-handle-active" => |t| t.color(RING),
    /// The line's thickness, across the boundary.
    RESIZABLE_HANDLE_THICKNESS: Length = "resizable-handle-thickness" => |t| t.length(BORDER_WIDTH),
    /// The grip's fill (`handleThumb`): opaque in the dark too, where
    /// `border` is see-through and would show the line through the grip.
    RESIZABLE_HANDLE_THUMB: Color = "resizable-handle-thumb" => |t| t.light_dark(t.color(BORDER), t.color(MUTED)),
    /// The grip's dots.
    RESIZABLE_HANDLE_THUMB_FOREGROUND: Color = "resizable-handle-thumb-foreground" => |t| t.color(FOREGROUND),
    /// The grip's width, across the line (drawn upright, turned on a
    /// stacked group).
    RESIZABLE_HANDLE_THUMB_WIDTH: Length = "resizable-handle-thumb-width" => |t| t.length(SPACING) * 3.0,
    /// The grip's height, along the line.
    RESIZABLE_HANDLE_THUMB_HEIGHT: Length = "resizable-handle-thumb-height" => |t| t.length(SPACING) * 4.0,
    /// The grip's corner radius.
    RESIZABLE_HANDLE_THUMB_RADIUS: Length = "resizable-handle-thumb-radius" => |t| t.length(RADIUS_XS),
    /// The diameter of the grip's dots, two columns of three, a dot apart.
    RESIZABLE_HANDLE_THUMB_DOT_SIZE: Length = "resizable-handle-thumb-dot-size" => |t| t.length(BORDER_WIDTH) * 1.5,
}

/// The props of [`ResizablePanelGroup`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ResizablePanelGroupProps {
    /// The axis the panels are laid out and resized along: `"horizontal"`
    /// (the default) side by side, dragged left and right; `"vertical"`
    /// stacked, dragged up and down.
    #[prop(default = Axis::Horizontal)]
    pub axis: Prop<Axis>,
    /// No drags: the handles stay where they are (a locked layout); the
    /// default cursor, the grip dimmed.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// The grip on each handle's line, showing that it can be dragged:
    /// the library's thumb (default false, the line alone).
    #[prop(default)]
    pub handle_thumb: Prop<bool>,
    /// What screen readers say for each handle: what it resizes ("Sidebar
    /// width").
    pub handle_accessibility_label: Prop<Option<SharedString>>,
    /// Tailwind classes of each handle's line (its thickness: `w-[3px]`,
    /// its color), after its look. `group-hover:` and `group-active:`
    /// restyle it while the pointer is over the handle and while it is
    /// pressed or dragged.
    pub handle_class: Prop<Option<SharedString>>,
    /// The inline style of each handle's line, merged last.
    #[prop(default)]
    pub handle_style: Prop<Style>,
    /// Tailwind classes of each handle's thumb, `nsh/base`'s: a grip
    /// centered on the line, drawn upright and turned a quarter on a
    /// vertical group, so one class fits both; `group-hover:` and
    /// `group-active:` restyle and transition it. Given, a thumb shows
    /// even without `handleThumb`; with it, after the library's look.
    pub handle_thumb_class: Prop<Option<SharedString>>,
    /// The inline style of each handle's thumb, merged last; given, a thumb
    /// shows, as with `handleThumbClass`.
    #[prop(default)]
    pub handle_thumb_style: Prop<Style>,
    /// The panels: `ResizablePanel`s, its direct children.
    #[prop(lazy)]
    pub children: Prop<Children>,
}

/// The events of a [`ResizablePanelGroup`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum ResizablePanelGroupEvent {
    /// A drag of a handle (or a screen reader's step) ended and moved it:
    /// every panel's size along the axis, in the order they are laid out
    /// (left to right, top to bottom).
    #[args(sizes)]
    Resize(Vec<Points>),
}

/// Panels in a row (or a column) that the user resizes by dragging the
/// line between two of them: a handle on every boundary, a thin line in
/// the `border` color that marks the boundary held while it is dragged, a
/// grip on it with `handleThumb`. Fills its parent; its panels are
/// `ResizablePanel`s. Groups nest: a vertical group in a panel of a
/// horizontal one.
#[component]
pub fn ResizablePanelGroup(
    props: ResizablePanelGroupProps,
    cx: Scope<ResizablePanelGroupEvent>,
) -> impl IntoElement {
    let t = theme();
    let axis = props.axis;
    let disabled = props.disabled;
    let shown = props.handle_thumb;
    let thumb_class = props.handle_thumb_class;
    let mut root = base_group()
        .axis(axis)
        .disabled(disabled)
        .handle_accessibility_label(props.handle_accessibility_label)
        .handle_class(move || Some(line_class(t, axis.get()).then(props.handle_class.get())))
        // `nsh/base`'s thumb, one view per handle that stays as the
        // handle's state changes: the library's grip while `handleThumb`,
        // the app's classes over it (or alone, as `nsh/base` takes them).
        .handle_thumb_class(move || match shown.get() {
            true => Some(thumb_class_of(t, disabled.get()).then(thumb_class.get())),
            false => thumb_class.get(),
        })
        .on_resize(move |sizes: &Vec<Points>| {
            cx.emit(ResizablePanelGroupEvent::Resize(sizes.clone()))
        })
        .child(props.children);
    let parts = root.__element().__props_mut();
    parts.handle_style = props.handle_style;
    // The grip's dots, under the app's style (NSH gaps 2: a class draws
    // one gradient).
    let thumb_style = props.handle_thumb_style;
    parts.handle_thumb_style =
        Prop::from(IntoReactive::<Style>::into_reactive(move || {
            match shown.get() {
                true => dots(t).then(&thumb_style.get()),
                false => thumb_style.get(),
            }
        }));
    root
}

/// The line's classes: its thickness across the boundary on `axis` (it
/// spans the boundary along it), its fill, and its fill while the handle
/// is pressed or dragged (`nsh/base`'s band is the group).
fn line_class(t: Theme, axis: Axis) -> Classes {
    let across = match axis {
        Axis::Horizontal => "w",
        Axis::Vertical => "h",
    };
    Classes::new()
        .length("", across, t.length(RESIZABLE_HANDLE_THICKNESS))
        .color("", "bg", t.color(RESIZABLE_HANDLE))
        .color("group-active", "bg", t.color(RESIZABLE_HANDLE_ACTIVE))
}

/// The grip's classes on `nsh/base`'s thumb (which centers it on the line
/// and turns it on a vertical group): its size, corners and fill, dimmed
/// while the group is disabled. Its dots are its style ([`dots`]).
fn thumb_class_of(t: Theme, disabled: bool) -> Classes {
    let c = Classes::new()
        .length("", "w", t.length(RESIZABLE_HANDLE_THUMB_WIDTH))
        .length("", "h", t.length(RESIZABLE_HANDLE_THUMB_HEIGHT))
        .length("", "rounded", t.length(RESIZABLE_HANDLE_THUMB_RADIUS))
        .color("", "bg", t.color(RESIZABLE_HANDLE_THUMB));
    if disabled {
        c.number("", "opacity", t.number(OPACITY_DISABLED))
    } else {
        c
    }
}

/// The grip's dots, drawn over its fill (the thumb holds no views: it
/// stays one view as the handle's state changes): two columns of three
/// dots of `resizable-handle-thumb-dot-size`, a dot apart, around the
/// middle of the grip, each a radial gradient centered there (as a share of
/// the grip, so a grip the app resizes keeps them in its middle) with a
/// half-point edge, in `resizable-handle-thumb-foreground`. A style, as a
/// class takes one gradient (NSH gaps 2); the app's `handleThumbStyle` goes
/// over it.
fn dots(t: Theme) -> Style {
    let (w, h) = (
        t.length(RESIZABLE_HANDLE_THUMB_WIDTH).0,
        t.length(RESIZABLE_HANDLE_THUMB_HEIGHT).0,
    );
    let color = t.color(RESIZABLE_HANDLE_THUMB_FOREGROUND);
    let shown = if dark() { color.dark } else { color.light };
    let (solid, clear) = (shown.to_hex(), shown.alpha(0.0).to_hex());
    let d = t.length(RESIZABLE_HANDLE_THUMB_DOT_SIZE).0;
    let r = d / 2.0;
    let share = |at: f32, of: f32| {
        if of > 0.0 {
            ((at / of) * 10000.0).round() / 100.0
        } else {
            50.0
        }
    };
    let mut layers = Vec::new();
    for dx in [-d, d] {
        for dy in [-2.0 * d, 0.0, 2.0 * d] {
            layers.push(format!(
                "radial-gradient(circle at {}% {}%, {solid} {}px, {clear} {}px)",
                share(w / 2.0 + dx, w),
                share(h / 2.0 + dy, h),
                round(r - 0.25),
                round(r + 0.25),
            ));
        }
    }
    let layers = layers.join(", ");
    match StyleKey::BackgroundImage.parse_value(StyleValue::Str(&layers)) {
        Ok(value) => Style::default().with(StyleKey::BackgroundImage, value),
        Err(_) => Style::default(),
    }
}

fn round(n: f32) -> f32 {
    (n.max(0.0) * 1000.0).round() / 1000.0
}

/// The props of [`ResizablePanel`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ResizablePanelProps {
    /// The size it wants along the group's axis, in points, within its
    /// range: it shrinks while the group is too small and comes back to it
    /// when there is room. Left out, it shares what the panels with a size
    /// leave. A drag gives it the size the user chose until the app passes
    /// a new value; pass back what `onResize` reports to keep it when the
    /// group is made again.
    pub preferred_size: Prop<Option<Points>>,
    /// The smallest it gets (default 100). In a group too short for its
    /// panels' minimums together, they share it in proportion to them.
    #[prop(default = nsh_base::PANEL_MIN_SIZE)]
    pub min_size: Prop<Points>,
    /// The largest it gets (default: no limit).
    pub max_size: Prop<Option<Points>>,
    /// It keeps its size when the group grows or shrinks (a sidebar, an
    /// inspector); the other panels share the difference, and its own
    /// handle still resizes it. It takes a `preferredSize`, and one panel
    /// of the group should not be fixed.
    #[prop(default)]
    pub fixed: Prop<bool>,
    /// The content; a nested `ResizablePanelGroup` fills it.
    pub children: Prop<Children>,
}

/// The events of a [`ResizablePanel`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum ResizablePanelEvent {
    /// A drag of one of the group's handles ended and changed its size:
    /// the new one, to pass back as `preferredSize`.
    #[args(size)]
    Resize(Points),
}

/// A panel of a [`ResizablePanelGroup`], one of its direct children: the
/// group sizes it along its axis from its `preferredSize`, within
/// `minSize` and `maxSize`, and stretches it across. Its look and content
/// are the app's (`class`, `style`, children).
#[component]
pub fn ResizablePanel(
    props: ResizablePanelProps,
    cx: Scope<ResizablePanelEvent>,
) -> impl IntoElement {
    base_panel()
        .size(props.preferred_size)
        .min_size(props.min_size)
        .max_size(props.max_size)
        .fixed(props.fixed)
        .on_resize(move |size: &Points| cx.emit(ResizablePanelEvent::Resize(*size)))
        .child(props.children)
}
