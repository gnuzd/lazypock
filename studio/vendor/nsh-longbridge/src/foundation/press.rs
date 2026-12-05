//! Press feedback: a control sinks while held. And what a control tells
//! the app about a press ([`PressEvent`]) and the focus coming and going,
//! heard on the root of the `nsh/base` component it is drawn on.

use std::rc::Rc;

use nsh_core::{element::StyleRefinement, keymap::Modifiers, prelude::*};

use super::size::pointer;
use crate::theme::{Theme, Token, kind};

/// How far a button sinks while pressed: `scale-active`'s default. The
/// library's controls read the token ([`press_by`]).
pub const BUTTON_SCALE: f32 = 0.97;
/// How far a small control (a checkbox, a radio) sinks while pressed:
/// `scale-active-sm`'s default. The library's controls read the token
/// ([`press_by`]).
pub const SMALL_SCALE: f32 = 0.9;

/// The pressed style: sinks to `scale` while held, unless `idle` (disabled,
/// loading) or the user asked for reduced motion. Use it in the control's
/// `.active(..)`.
pub fn press(
    s: StyleRefinement,
    scale: f32,
    idle: impl Fn() -> bool + Copy + 'static,
) -> StyleRefinement {
    s.scale(move || {
        if idle() || reduce_motion() {
            1.0_f32
        } else {
            scale
        }
    })
}

/// The pressed style with the sink a theme sets: sinks to the number token
/// `scale` (`scale-active`, `scale-active-sm`) while held, unless `idle` or
/// the user asked for reduced motion. A theme that sets it to 1 draws no
/// sink.
pub fn press_by(
    s: StyleRefinement,
    t: Theme,
    scale: Token<kind::Number>,
    idle: impl Fn() -> bool + Copy + 'static,
) -> StyleRefinement {
    s.scale(move || {
        if idle() || reduce_motion() {
            1.0_f32
        } else {
            t.number(scale)
        }
    })
}

/// The kind of pointer that made a press (TS `PointerType`): NSH's
/// `PointerType` (the DOM's `pointerType`), declared here until NSH's
/// `PressEvent` carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
#[non_exhaustive]
pub enum PointerType {
    /// A mouse or a touchpad.
    #[default]
    Mouse,
    /// A pen or a stylus.
    Pen,
    /// A finger on a touch screen.
    Touch,
}

nsh_core::static_reactive!(PointerType: PointerType);

/// A press (`onPress`'s payload): where it was, the modifier keys held,
/// the click count and the pointer that made it, the fields of NSH's
/// `PressEvent` and its `pointerType`. A menu the app opens from a press
/// puts the keyboard focus on its first item when no pointer made it
/// (`pointerType` is `null`); `clickCount` tells a double click from a
/// click.
#[derive(Debug, Clone, Copy, PartialEq, Default, JsObject)]
#[non_exhaustive]
pub struct PressEvent {
    /// Where it was, in the pressed control (its transforms undone); 0, 0
    /// when no pointer made it.
    pub position: Point<Points>,
    /// Where it was, in the root view the control is in (the surface or
    /// its modal); 0, 0 when no pointer made it.
    pub page_position: Point<Points>,
    /// The modifier keys held when the press began.
    pub modifiers: Modifiers,
    /// Consecutive clicks at the same place: 1 for a click, 2 for a double
    /// click; 0 when no pointer made it (Enter or Space while focused, an
    /// assistive technology's activation), as the DOM's `detail`.
    pub click_count: u32,
    /// The pointer that made it (`mouse`, `pen`, `touch`), or `null` when
    /// none did (`clickCount` is 0). NSH's press does not say yet: a
    /// pointer press reads `touch` on a touch screen (where the library
    /// takes its touch sizes) and `mouse` elsewhere.
    pub pointer_type: Option<PointerType>,
}

impl PressEvent {
    /// The press NSH reported in `payload` (none with no data: a press
    /// without a pointer), on this device.
    pub(crate) fn from_payload(payload: &EventPayload) -> Self {
        let press = match payload {
            EventPayload::Press(press) => *press,
            _ => nsh_core::PressEvent::default(),
        };
        let pointer_type = (press.clicks > 0).then(|| {
            if pointer() {
                PointerType::Mouse
            } else {
                PointerType::Touch
            }
        });
        Self {
            position: press.position,
            page_position: press.page_position,
            modifiers: press.modifiers,
            click_count: press.clicks,
            pointer_type,
        }
    }
}

/// What a control tells the app: each press with its data, and the
/// keyboard focus coming and going.
#[derive(Clone, Default)]
pub(crate) struct Reports {
    /// Hears each press (`onPress`).
    pub(crate) on_press: Option<Rc<dyn Fn(PressEvent)>>,
    /// Hears the keyboard focus coming (`true`) and going (`onFocus`,
    /// `onBlur`).
    pub(crate) on_focus_change: Option<Rc<dyn Fn(bool)>>,
}

impl Reports {
    /// Reports to `on_press` and `on_focus_change`.
    pub(crate) fn new(
        on_press: impl Fn(PressEvent) + 'static,
        on_focus_change: impl Fn(bool) + 'static,
    ) -> Self {
        Self {
            on_press: Some(Rc::new(on_press)),
            on_focus_change: Some(Rc::new(on_focus_change)),
        }
    }

    /// Reports each press to `on_press` and nothing else.
    pub(crate) fn press(on_press: impl Fn(PressEvent) + 'static) -> Self {
        Self {
            on_press: Some(Rc::new(on_press)),
            on_focus_change: None,
        }
    }

    /// Hears them on `control`'s root: each press with its data, after the
    /// control's own press handling and never while `idle` (a disabled
    /// root takes no presses anyway), and the keyboard focus coming onto it
    /// and leaving it, as a view's `on_focus` and `on_blur`.
    ///
    /// `nsh/base`'s components report a press without its data and no
    /// focus, so this listens on the root itself, through the listener
    /// hook NSH's own component listeners (`on_mouse_enter`, ..) are made
    /// of.
    pub(crate) fn listen<B: ComponentBuilder>(
        self,
        control: B,
        idle: impl Fn() -> bool + 'static,
    ) -> B {
        let control = match self.on_press {
            Some(report) => control.__listen(
                EventKind::Press,
                Listener::from(move |payload: &EventPayload| {
                    if !idle() {
                        report(PressEvent::from_payload(payload));
                    }
                }),
            ),
            None => control,
        };
        match self.on_focus_change {
            Some(report) => {
                let blur = report.clone();
                control
                    .__listen(
                        EventKind::Focus,
                        Listener::from(move |_: &EventPayload| report(true)),
                    )
                    .__listen(
                        EventKind::Blur,
                        Listener::from(move |_: &EventPayload| blur(false)),
                    )
            }
            None => control,
        }
    }
}
