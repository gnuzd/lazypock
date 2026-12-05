//! `Shimmer`: shimmering text, for a wait the words already name
//! ("Thinking…", "Generating…"): a highlight sweeps across muted text,
//! again and again. API: `docs/components/shimmer.md`.

use nsh_core::{element::layout_rtl, geometry::Bounds, platform::Os, prelude::*};

use crate::{
    foundation::{class::Classes, motion},
    theme::{
        Theme,
        seeds::SPACING,
        semantic::{DURATION_SLOW, FOREGROUND, MUTED_FOREGROUND},
        theme,
    },
    tokens,
};

tokens! {
    /// The text's color, where the highlight is not.
    SHIMMER_FOREGROUND: Color = "shimmer-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// The text's color in the highlight.
    SHIMMER_HIGHLIGHT_FOREGROUND: Color = "shimmer-highlight-foreground" => |t| t.color(FOREGROUND),
    /// The width of the highlight, fading out to both sides.
    SHIMMER_HIGHLIGHT_WIDTH: Length = "shimmer-highlight-width" => |t| t.length(SPACING) * 16.0,
    /// How long one sweep of the highlight takes, in milliseconds (one
    /// pulse where it pulses instead).
    SHIMMER_DURATION: Number = "shimmer-duration" => |t| t.number(DURATION_SLOW) * 8.0,
    /// Whether the highlight moves (1) or the text stays still (0).
    SHIMMER_ANIMATE: Number = "shimmer-animate" => |t| t.value(1.0),
}

/// The props of [`Shimmer`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ShimmerProps {
    /// The words that shimmer: one string (`<Shimmer>Thinking…</Shimmer>`,
    /// `.children("Thinking…")`), which may change.
    pub children: Prop<SharedString>,
}

/// Shimmering text: the words in `shimmer-foreground`, a highlight in
/// `shimmer-highlight-foreground` sweeping across them in the reading
/// direction, again and again, while the app waits for what they name
/// ("Thinking…"). Where NSH draws no masks (Windows) the highlight pulses
/// over the whole text instead. Still in `shimmer-foreground` with reduced
/// motion, while the app is out of sight or pauses the loops with
/// `motion::set_loops_paused`, and with `shimmer-animate` 0. Its text
/// styles come from around it and from `class`; screen readers read the
/// words once.
#[component]
pub fn Shimmer(props: ShimmerProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let words = props.children;
    // Where the words are laid out in the root: the highlight is placed
    // over them, as wide as they are.
    let frame = signal(None::<Bounds<Points>>);
    // An endless animation keeps the display's clock running: it runs
    // only while it is wanted and can be seen.
    let moves = computed(move || {
        t.number(SHIMMER_ANIMATE) != 0.0 && !reduce_motion() && !motion::loops_paused()
    });
    let sweeps = sweeps();
    // Nothing to sweep across (no words, or a band of no width): no loop,
    // which would keep the clock running for nothing on screen.
    let runs = computed(move || {
        moves.get()
            && frame.get().is_some_and(|f| f.size.width.0 > 0.0)
            && (!sweeps || t.length(SHIMMER_HIGHLIGHT_WIDTH).0 > 0.0)
    });
    // The highlight's offset from the words' start (sweeping) or its
    // opacity (pulsing).
    let at = animated_value(0.0);
    effect(move || {
        let Some(frame) = frame.get().filter(|_| runs.get()) else {
            at.stop();
            return;
        };
        let ms = t.number(SHIMMER_DURATION).max(1.0);
        if sweeps {
            let (from, to) = sweep(frame.size.width.0, t.length(SHIMMER_HIGHLIGHT_WIDTH).0);
            let _ = at.keyframes(
                [Keyframe::at(0.0, from), Keyframe::at(1.0, to)],
                KeyframeTiming::new(ms).easing(Easing::Linear).infinite(),
            );
        } else {
            let _ = at.keyframes(
                [
                    Keyframe::at(0.0, 0.0),
                    Keyframe::at(0.5, 1.0),
                    Keyframe::at(1.0, 0.0),
                ],
                KeyframeTiming::new(ms)
                    .easing(Easing::Bezier(0.4, 0.0, 0.6, 1.0))
                    .infinite(),
            );
        }
    });
    view()
        // As wide as the words where a column stretches its children; the
        // resting color as a class, so the app's `text-…` goes over it.
        .app_class(move || {
            Some(
                Classes::new()
                    .push("w-fit")
                    .color("", "text", t.color(SHIMMER_FOREGROUND))
                    .build(),
            )
        })
        .child(text(move || words.get()).on_layout(move |b: &Bounds<Points>| frame.set(Some(*b))))
        .child(
            highlight(t, words, frame, at, sweeps).style_when(move || !runs.get(), |s| s.hidden()),
        )
}

/// Whether the highlight sweeps (NSH draws the mask that fades its edges)
/// or pulses over the whole text (it does not: Windows).
fn sweeps() -> bool {
    os() != Os::Windows
}

/// Where a sweep of a highlight `band` wide starts and ends, from the
/// words' start (`width` wide): from fully before them to fully past them,
/// in the reading direction.
fn sweep(width: f32, band: f32) -> (f32, f32) {
    if layout_rtl() {
        (width, -band)
    } else {
        (-band, width)
    }
}

/// How much wider than the words their copy is laid out, at their end: a
/// frame is rounded to device pixels, which can make the words' frame a
/// little narrower than the words, and the copy, laid out in that width,
/// would wrap a word the words keep on their line.
const SLACK: f32 = 1.0;

/// The highlight over the words: a copy of them in
/// `shimmer-highlight-foreground`, seen through a band that moves by `at`
/// while the copy moves back by as much, so the copy stays over the words
/// and only the band moves; the band's edges fade out (a mask). Where
/// masks are not drawn, the band is the whole text and `at` its opacity.
fn highlight(
    t: Theme,
    words: Prop<SharedString>,
    frame: Signal<Option<Bounds<Points>>>,
    at: AnimatedValue,
    sweeps: bool,
) -> View {
    let width = move || frame.get().map_or(0.0, |f| f.size.width.0);
    // The slack goes at the words' end, so text aligned to their start
    // (the natural alignment) lies exactly over them.
    let copy = text(move || words.get())
        .absolute()
        .top(px(0.0))
        .left(move || px(if layout_rtl() { -SLACK } else { 0.0 }))
        .w(move || px(width() + SLACK))
        .text_color(move || t.color(SHIMMER_HIGHLIGHT_FOREGROUND))
        // The words are read once, from the text under it.
        .accessible(false)
        .accessibility_elements_hidden(true);
    let band = view()
        .absolute()
        .top(move || px(frame.get().map_or(0.0, |f| f.origin.y.0)))
        .left(move || px(frame.get().map_or(0.0, |f| f.origin.x.0)))
        .h(move || px(frame.get().map_or(0.0, |f| f.size.height.0)))
        .overflow_hidden()
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .accessibility_elements_hidden(true);
    if sweeps {
        band.w(move || t.length(SHIMMER_HIGHLIGHT_WIDTH))
            .mask_linear(
                deg(90.0),
                [transparent_black(), black(), transparent_black()],
            )
            .bind_translate_x(&at)
            .child(copy.bind_translate_x(&at.mul(-1.0)))
    } else {
        band.w(move || px(width())).bind_opacity(&at).child(copy)
    }
}
