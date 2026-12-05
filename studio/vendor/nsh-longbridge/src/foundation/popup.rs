//! The popup surface: the look every popup of the library shares
//! (`Popover`, and the menus' popups: `DropdownMenu`, `Select`'s list):
//! its fill, edge, corners, shadow, text and motion, from the `popover-*`
//! tokens. One set of tokens, so a theme that changes `popover-radius`
//! changes popovers and menus together. `Popover` owns them (its spec
//! lists them); each popup adds its own padding and width.

use nsh_base::OpenChangeReason;
use nsh_core::{
    element::{ElementRef, Style, StyleRefinement, global, layout_rtl},
    prelude::*,
};

use super::{motion, shadow, typography::line_height};
use crate::{
    theme::{
        Theme,
        seeds::SPACING,
        semantic::{BORDER, BORDER_WIDTH, POPOVER, POPOVER_FOREGROUND, RADIUS_MD, TEXT_SM},
    },
    tokens,
};

tokens! {
    /// A popup's edge.
    POPOVER_BORDER: Color = "popover-border" => |t| t.color(BORDER),
    /// A popup's corner radius.
    POPOVER_RADIUS: Length = "popover-radius" => |t| t.length(RADIUS_MD),
    /// A popup's shadow level (3: `md`).
    POPOVER_SHADOW: Number = "popover-shadow" => |t| t.value(3.0),
    /// The gap between a popup and its trigger (the side offset).
    POPOVER_OFFSET: Length = "popover-offset" => |t| t.length(SPACING),
    /// The distance a popup keeps from the edges of the safe area.
    POPOVER_MARGIN: Length = "popover-margin" => |t| t.length(SPACING),
    /// Whether popups fade, zoom and slide in and out (1) or show and hide
    /// in one frame (0).
    POPOVER_ANIMATE: Number = "popover-animate" => |t| t.value(1.0),
}

/// The popup surface on `el` (a popup's panel, or a popup part's style as
/// `nsh/base`'s `popupStyle` takes it): the `popover` fill and its text color,
/// `border-width` × `popover-border`, `popover-radius`, shadow tier
/// `popover-shadow`, the transitions of its entrance and exit, and its
/// text: 14 / 20, regular, wrapping, no underline, case change or letter
/// spacing, whatever the trigger's text is (an overlay keeps its parent's
/// inherited text styles). Each popup adds its padding and width.
pub fn surface<E: Styled>(el: E, t: Theme) -> E {
    motion::transition_all(still_surface(el, t), t)
}

/// [`surface`] without its transitions: the look of a panel that
/// `nsh/base` moves itself (a sheet, whose translation follows its own
/// motion every frame). A transition there would restart on each frame
/// and drag the panel behind its motion: it would crawl, then jump into
/// place as the motion ends, and go before it slid out.
pub(crate) fn still_surface<E: Styled>(el: E, t: Theme) -> E {
    el.bg(move || t.color(POPOVER))
        .text_color(move || t.color(POPOVER_FOREGROUND))
        .border(move || t.length(BORDER_WIDTH))
        .border_color(move || t.color(POPOVER_BORDER))
        .rounded(move || t.length(POPOVER_RADIUS))
        .style_with(move |s| {
            s.shadow(shadow::box_shadows(
                t,
                shadow::level(t.number(POPOVER_SHADOW)),
            ))
        })
        .text_size(move || t.length(TEXT_SM))
        .line_height(move || line_height(t.length(TEXT_SM)))
        .whitespace_normal()
        .font_weight(FontWeight::NORMAL)
        .no_underline()
        .normal_case()
        .letter_spacing(px(0.0))
}

/// Whether popups move as they open and close (`popover-animate`). Read it
/// in a binding.
pub fn animate(t: Theme) -> bool {
    t.number(POPOVER_ANIMATE) != 0.0
}

/// The look a popup placed on `side` of its trigger starts from as it
/// shows: faded, at 95 %, 8 points toward its trigger (`None` when
/// `animate` is false). Give it as the popup's starting class.
pub fn starting_class(side: Placement, animate: bool) -> Option<SharedString> {
    animate.then(|| {
        let slide = match side {
            Placement::Bottom => "-translate-y-2",
            Placement::Top => "translate-y-2",
            Placement::Right => "-translate-x-2",
            Placement::Left => "translate-x-2",
        };
        SharedString::from(format!("opacity-0 scale-95 {slide}"))
    })
}

/// The look a popup ends at as it goes: faded, at 95 % (no slide); `None`
/// when `animate` is false. Give it as the popup's ending class.
pub fn ending_class(animate: bool) -> Option<SharedString> {
    animate.then(|| SharedString::from("opacity-0 scale-95"))
}

/// The scale origin of a popup centered on `side` of its trigger: the
/// middle of its edge facing the trigger, so it zooms out of the trigger
/// (`origin-top` below it). [`aligned_origin`] with `Align::Center`.
pub fn origin(s: StyleRefinement, side: Placement) -> StyleRefinement {
    aligned_origin(s, side, Align::Center)
}

/// The scale origin of a popup on `side` of its trigger, lined up with it
/// as `align` says: on its edge facing the trigger, where the trigger's
/// aligned edge is, so it zooms out of the trigger. Below the trigger and
/// aligned to its start, the popup zooms from its top start corner
/// (`origin-top-left`; top right in a right-to-left layout); centered,
/// from the middle of its top edge; aligned to its end, from its top end
/// corner. On the left and right, `start` is the top and `end` the bottom
/// whatever the direction, as the core places them.
pub fn aligned_origin(s: StyleRefinement, side: Placement, align: Align) -> StyleRefinement {
    // `None`: the middle of that edge; `Some(false)`: its left end (its
    // top on the left and right); `Some(true)`: its right end (bottom).
    let mirrored = !side.is_horizontal() && layout_rtl();
    let toward = match align {
        Align::Center => None,
        Align::Start => Some(mirrored),
        Align::End => Some(!mirrored),
    };
    match (side, toward) {
        (Placement::Bottom, None) => s.origin_top(),
        (Placement::Bottom, Some(false)) => s.origin_top_left(),
        (Placement::Bottom, Some(true)) => s.origin_top_right(),
        (Placement::Top, None) => s.origin_bottom(),
        (Placement::Top, Some(false)) => s.origin_bottom_left(),
        (Placement::Top, Some(true)) => s.origin_bottom_right(),
        (Placement::Right, None) => s.origin_left(),
        (Placement::Right, Some(false)) => s.origin_top_left(),
        (Placement::Right, Some(true)) => s.origin_bottom_left(),
        (Placement::Left, None) => s.origin_right(),
        (Placement::Left, Some(false)) => s.origin_top_right(),
        (Placement::Left, Some(true)) => s.origin_bottom_right(),
    }
}

/// The transitions a popup's entrance and exit run with (its starting and
/// ending looks to its look): every property over `duration`, Tailwind's
/// easing; none with reduced motion. Give it to the popup part (the view
/// the core places), whose looks change.
pub fn transitions(s: StyleRefinement, t: Theme) -> StyleRefinement {
    motion::transition_all(s, t)
}

/// How many of the library's popups are open on this surface.
#[derive(Debug, Clone, Copy, Default)]
struct OpenPopups(u32);

/// What the content of an open popup of the library is inside: a
/// `Tooltip` there still shows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct InPopup;

/// Counts the current popup's content among the surface's open popups
/// while it is mounted (call it where the content is made, on each
/// opening). While one is open, a library `Tooltip` outside every open
/// popup stays hidden: the trigger's own would otherwise show over the
/// popup it opened (NSH shows a focused element's hint whatever popup it
/// opened).
pub(crate) fn hold_open() {
    global::<OpenPopups>().update(|n| n.0 += 1);
    cleanup(|| {
        if let Some(open) = try_global::<OpenPopups>() {
            open.update(|n| n.0 = n.0.saturating_sub(1));
        }
    });
}

/// Tells what is inside the current component that it is the content of
/// a library popup: a `Tooltip` there still shows, a `Calendar` drops its
/// fill. Call it in the body of the component `nsh/base` places in the
/// popup (its panel, its items): content placed in a popup takes the
/// context of where it is placed, under `nsh/base`'s popup, not of the
/// code that made it, so a context provided where [`hold_open`] runs
/// reaches nothing inside.
pub(crate) fn inside() {
    provide_context(InPopup);
}

/// Whether the current component is inside the content of a library
/// popup (a `Calendar` there drops its fill).
pub(crate) fn in_popup() -> bool {
    use_context::<InPopup>().is_some()
}

/// Whether a library popup is open on this surface while the current
/// component is not inside one: a `Tooltip` here stays hidden. Call it
/// where the component is made, whose context says whether it is inside a
/// popup; the closure it returns tracks the open popups wherever it runs
/// (a binding runs outside the component's context, where none would be
/// found and a tooltip inside a popup would stay hidden too).
pub(crate) fn covered() -> impl Fn() -> bool + Copy + 'static {
    let inside = use_context::<InPopup>().is_some();
    move || !inside && try_global::<OpenPopups>().is_some_and(|open| open.get().0 > 0)
}

/// The moment a library popup gives the keyboard focus back as it closes,
/// told to the app (`onCloseAutoFocus`): `nsh/base` gives it to the
/// trigger when the focus is in the popup as it closes (Escape, a choice,
/// the app closing it), not after a press outside, which put the focus
/// where it pressed. A `focus()` the app asks for while it hears this
/// outranks the trigger's (`ElementRef::focus_back` yields to a focus
/// moved out of the popup). A popup whose component the choice removed
/// (with its trigger) tells nothing: its events stop with it.
#[derive(Clone, Copy)]
pub(crate) struct CloseFocus {
    /// The view the popup's content is in.
    content: ElementRef,
    /// Why the user last asked to close it, until it closes or the app
    /// refuses.
    closed_by: Stored<Option<OpenChangeReason>>,
    /// Open, as last seen.
    was: Stored<bool>,
    owner: Owner,
}

impl CloseFocus {
    /// Watches `open` (tracked) and the focus in the view [`Self::content`]
    /// names, calling `tell` as it closes with the focus inside.
    pub(crate) fn new(open: impl Fn() -> bool + 'static, tell: impl Fn() + 'static) -> Self {
        let content = element_ref();
        let closed_by = stored(None::<OpenChangeReason>);
        let inside = stored(false);
        content.on_focus_in(move || {
            inside.replace(true);
        });
        content.on_focus_out(move || {
            inside.replace(false);
        });
        let was = stored(false);
        effect(move || {
            let now = open();
            if !was.replace(now) || now {
                return;
            }
            // `inside` is not cleared here: the focus watch says when the
            // focus leaves, the content's removal on close included.
            let by = closed_by.replace(None);
            if inside.get() && by != Some(OpenChangeReason::PressOutside) {
                untracked(&tell);
            }
        });
        Self {
            content,
            closed_by,
            was,
            owner: Owner::current(),
        }
    }

    /// The ref the view holding the popup's content carries.
    pub(crate) fn content(self) -> ElementRef {
        self.content
    }

    /// The user asks to open or close it, with why. A close the app
    /// refuses (it keeps the popup open: a press outside asks to confirm
    /// first) drops its reason once the app answered, as `nsh/base`'s
    /// `OpenState` does, or the app's own close later would read it.
    pub(crate) fn request(self, open: bool, reason: OpenChangeReason) {
        self.closed_by.replace((!open).then_some(reason));
        if open {
            return;
        }
        let (closed_by, was) = (self.closed_by, self.was);
        self.owner.run(|| {
            after_answer(move || {
                if was.get() {
                    closed_by.replace(None);
                }
            })
        });
    }
}

/// Gives `el`'s popup (an `nsh/base` popup component's `popupStyle`) the
/// style `style` makes, bound: `nsh/base`'s Rust setter takes a style
/// built once, which could neither follow the tokens nor merge the app's
/// `contentStyle`, a prop. The prop is set as the setter sets it.
pub(crate) fn set_popup_style<B>(el: &mut B, style: impl Fn() -> Style + 'static)
where
    B: ComponentBuilder,
    <B::Component as Component>::Props: PopupStyleProp,
{
    el.__element()
        .__props_mut()
        .set_popup_style(Prop::from(IntoReactive::<Style>::into_reactive(style)));
}

/// The props of an `nsh/base` popup component with a `popupStyle`.
pub(crate) trait PopupStyleProp {
    /// Sets `popupStyle`.
    fn set_popup_style(&mut self, style: Prop<Style>);
}

impl PopupStyleProp for nsh_base::MenuProps {
    fn set_popup_style(&mut self, style: Prop<Style>) {
        self.popup_style = style;
    }
}

impl PopupStyleProp for nsh_base::ContextMenuProps {
    fn set_popup_style(&mut self, style: Prop<Style>) {
        self.popup_style = style;
    }
}

impl PopupStyleProp for nsh_base::DatePickerProps {
    fn set_popup_style(&mut self, style: Prop<Style>) {
        self.popup_style = style;
    }
}

impl PopupStyleProp for nsh_base::SelectProps {
    fn set_popup_style(&mut self, style: Prop<Style>) {
        self.popup_style = style;
    }
}

impl PopupStyleProp for nsh_base::ComboboxProps {
    fn set_popup_style(&mut self, style: Prop<Style>) {
        self.popup_style = style;
    }
}
