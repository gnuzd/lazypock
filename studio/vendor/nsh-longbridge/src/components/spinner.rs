//! `Spinner`: a spinner, a turning loader: something is going on
//! and how long it takes is unknown. API: `docs/components/spinner.md`.

use std::f32::consts::FRAC_PI_2;

use nsh_core::{SvgPaint, canvas::LineCap, prelude::*};

use crate::{
    foundation::{
        icon::{icon_size_here, icon_size_token, text_color_here},
        labels::{self, Label},
        motion,
        size::Size,
    },
    theme::{Theme, semantic::FOREGROUND, theme},
    tokens,
};

tokens! {
    /// Whether spinners turn (1) or stay still (0): `Spinner`, a loading
    /// button's and a loading toast's.
    SPINNER_ANIMATE: Number = "spinner-animate" => |t| t.value(1.0),
}

/// The props of [`Spinner`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SpinnerProps {
    /// Its size: 12 / 14 / 16 / 16 points for `xs` / `sm` / `md` / `lg`
    /// (`icon-size-*`). Left out, the size of the control it is in (`md`
    /// elsewhere). Larger: `class="size-8"`.
    pub size: Prop<Option<Size>>,
    /// What screen readers say ("Loading" when left out, translated with
    /// `setTranslator`).
    pub accessibility_label: Prop<Option<SharedString>>,
}

/// A loading spinner: an arc as lucide's `loader-circle` draws it, turning
/// while it stretches and shrinks (an indeterminate circular progress), in
/// the color of the text around it inside this library's parts (a button,
/// a card, a menu), and `foreground` outside them, where NSH passes no
/// color (a `class` color on it wins either way). It keeps turning with
/// reduced motion (its turning is what it says), and stops
/// while nobody can see it (the app out of sight, or its loops paused with
/// `motion::set_loops_paused`) or `spinner-animate` is 0. Screen
/// readers hear a busy progress indicator named "Loading".
#[component]
pub fn Spinner(props: SpinnerProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let here = icon_size_here();
    let side = move || {
        t.length(icon_size_token(
            props.size.get().unwrap_or_else(|| here.get()),
        ))
    };
    let root = arc_view(t, side)
        .accessible(true)
        .role(AccessibilityRole::Progressbar)
        .label(move || {
            props
                .accessibility_label
                .get()
                .unwrap_or_else(|| labels::text(Label::Loading))
        })
        .accessibility_state(AccessibilityState {
            busy: true,
            ..Default::default()
        })
        .pointer_events(PointerEvents::None);
    // Inside a part that colors its text, it takes that color; elsewhere
    // the text color NSH passes is black whatever the appearance.
    if text_color_here() {
        root
    } else {
        root.text_color(move || t.color(FOREGROUND))
    }
}

/// One stretch and shrink of the arc, in milliseconds.
const ARC_CYCLE_MS: f32 = 1333.0;
/// One turn of the whole spinner, in milliseconds.
const TURN_MS: f32 = 1568.0;
/// The shortest arc, in degrees.
const ARC_MIN: f32 = 20.0;
/// The longest arc, in degrees.
const ARC_MAX: f32 = 280.0;
/// The curve of each half of a cycle (Material's standard easing).
const ARC_EASING: Easing = Easing::Bezier(0.4, 0.0, 0.2, 1.0);

/// The arc, `side` points square, turning while it stretches and shrinks.
/// Each cycle its head runs ahead (the arc grows from [`ARC_MIN`] to
/// [`ARC_MAX`]) while its tail waits, then the tail catches up while the
/// head eases on; both end a full turn on, where they began, so the cycles
/// join without a jump. The whole turns at a constant speed beneath,
/// so the arc never stands still. Turn and ends stop together where they
/// are while a spinner does not turn ([`motion::turning`]), and start
/// again from the top after.
pub(crate) fn arc_view(t: Theme, side: impl Fn() -> Points + Copy + 'static) -> CanvasView {
    let rad = |deg: f32| deg.to_radians() - FRAC_PI_2;
    let head = animated_value(rad(ARC_MIN));
    let tail = animated_value(rad(0.0));
    let timing = KeyframeTiming::new(ARC_CYCLE_MS).easing(ARC_EASING);
    // One cycle of both ends, repeated as one: they stay in step.
    let ends = Animation::parallel([
        Animation::keyframes(
            &head,
            [
                Keyframe::at(0.0, rad(ARC_MIN)),
                Keyframe::at(0.5, rad(ARC_MAX)),
                Keyframe::at(1.0, rad(360.0 + ARC_MIN)),
            ],
            timing,
        ),
        Animation::keyframes(
            &tail,
            [
                Keyframe::at(0.0, rad(0.0)),
                Keyframe::at(0.5, rad(0.0)),
                Keyframe::at(1.0, rad(360.0)),
            ],
            timing,
        ),
    ])
    .looped(None);
    let turning = motion::turning(t);
    effect(move || {
        if turning.get() {
            let _ = ends.start();
        } else {
            ends.stop();
        }
    });
    // The box it is laid out in: a class (`size-8`) may make it larger
    // than `side`, and the arc is drawn in the middle of the box it turns
    // in, or it would wobble around that box's center.
    let laid_out = signal(None::<nsh_core::geometry::Size<Points>>);
    let view = canvas(move || {
        let (w, h) = laid_out
            .get()
            .map_or((side().0, side().0), |b| (b.width.0, b.height.0));
        let s = w.min(h);
        // lucide's `loader-circle`: radius 9 and stroke 2 in a 24 box.
        let (radius, width) = (s * 9.0 / 24.0, s * 2.0 / 24.0);
        Painter::new()
            .begin_path()
            .arc(w / 2.0, h / 2.0, radius, &tail, &head)
            .stroke_style_from_view(SvgPaint::CurrentColor)
            .line_width(width)
            .line_cap(LineCap::Round)
            .stroke()
    })
    .w(side)
    .h(side)
    .flex_shrink_0()
    .on_layout(move |frame: &Bounds<Points>| laid_out.set(Some(frame.size)));
    motion::spin_in(view, turning, TURN_MS)
}
