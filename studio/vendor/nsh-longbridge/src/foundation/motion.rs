//! Motion: the easing every state change uses and its duration, none with
//! reduced motion; and when the endless loops (a skeleton's pulse, a
//! spinner's turn, an indeterminate bar's segment, a shimmer's sweep) run.

use std::rc::Rc;

use nsh_core::{platform::Lifecycle, prelude::*};

use crate::{
    components::spinner::SPINNER_ANIMATE,
    theme::{Theme, seeds::DURATION},
};

/// What the app says about the surface's endless loops (`None`: nothing).
#[derive(Clone, Default)]
struct AppPause(Option<Rc<dyn Fn() -> bool>>);

/// Pauses the library's endless loops on this surface (skeletons' pulses,
/// spinners' turns, indeterminate bars, shimmers) while `paused` holds: for
/// what only the app knows (one hidden window of several, a pane behind
/// another, a power-saving mode). `paused` is read as a binding, so the
/// loops follow the signals it reads: `set_loops_paused(move ||
/// hidden.get())`. A hidden app needs none of it ([`loops_paused`]). Call
/// it inside the app's runtime (a component, a listener, a task), as the
/// surface's globals require: outside it, it panics.
pub fn set_loops_paused(paused: impl Fn() -> bool + 'static) {
    global::<AppPause>().set(AppPause(Some(Rc::new(paused))));
}

/// Whether the endless loops are paused on this surface: the app is out of
/// sight (`lifecycle()` is `Background`: its windows minimized, covered or
/// hidden, a hidden browser tab) or the app says so
/// ([`set_loops_paused`]). An endless animation keeps the display's clock
/// running, and a timer fires in a hidden window too, so nothing loops
/// while this holds. Read it in a binding; outside a runtime it is
/// `false`.
pub fn loops_paused() -> bool {
    let Some(app) = try_global::<AppPause>() else {
        return false;
    };
    lifecycle() == Lifecycle::Background || app.get().0.is_some_and(|paused| paused())
}

/// The duration of a state change in milliseconds: `duration` (150), 0
/// with reduced motion. Read it in a binding.
pub fn duration(t: Theme) -> f32 {
    if reduce_motion() {
        0.0
    } else {
        t.number(DURATION)
    }
}

/// Transitions every property `el` changes between states over
/// [`duration`], with Tailwind's default easing (`cubic-bezier(0.4, 0,
/// 0.2, 1)`, `transition-all`).
pub fn transition_all<E: Styled>(el: E, t: Theme) -> E {
    timing(el.transition_all(), t)
}

/// The duration ([`duration`]) and easing of the transitions `el` already
/// names (`el.transition_shadow()`, `el.transition_transform()`): for a
/// control that animates only some of what changes.
pub fn timing<E: Styled>(el: E, t: Theme) -> E {
    el.duration(move || duration(t))
        .ease_bezier(0.4, 0.0, 0.2, 1.0)
}

/// Turns `el` around once a second, at a constant speed, forever
/// (Tailwind's `animate-spin`), **even with reduced motion**: a spinner's
/// turning says that something is still going on, and a still one looks
/// stuck (as the platforms' own spinners keep turning). `animate-spin`
/// itself stops with reduced motion, so a turning loader uses this
/// instead. It stops where it is while nobody can see it
/// ([`loops_paused`]) and while `spinner-animate` is 0, and turns again
/// from the top after.
pub fn spin<E: Element>(el: E) -> E {
    let t = crate::theme::theme();
    spin_in(el, turning(t), 1000.0)
}

/// Whether a spinner turns now: `spinner-animate` is not 0 and the loops
/// are not paused ([`loops_paused`]). A memo, so what follows it starts
/// again only when this changes, not each time the app goes between
/// active and inactive. Made with the theme handle the component already
/// holds: a part made later than its component's body (in a binding)
/// reads the scope the component is in, not the one current then.
pub(crate) fn turning(t: Theme) -> Memo<bool> {
    computed(move || t.number(SPINNER_ANIMATE) != 0.0 && !loops_paused())
}

/// [`spin`], once every `period_ms`, while `turning` holds (see
/// [`turning`]).
pub(crate) fn spin_in<E: Element>(el: E, turning: Memo<bool>, period_ms: f32) -> E {
    let turn = motion();
    effect(move || {
        if turning.get() {
            let _ = turn.play_ignoring_reduce_motion(
                MotionSpec::new(
                    KeyframeTiming::new(period_ms)
                        .easing(Easing::Linear)
                        .infinite(),
                )
                .values(MotionChannel::Rotate, [0.0, 360.0]),
            );
        } else {
            turn.stop();
        }
    });
    el.bind_motion(&turn)
}
