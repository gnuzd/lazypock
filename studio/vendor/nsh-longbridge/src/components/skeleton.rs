//! `Skeleton`: a skeleton, a pulsing block holding the place of
//! content that has not arrived. No behavior, out of the accessibility
//! tree. API: `docs/components/skeleton.md`.

use nsh_core::prelude::*;

use crate::{
    components::table,
    foundation::motion,
    theme::{
        semantic::{ACCENT, RADIUS_MD},
        theme,
    },
    tokens,
};

tokens! {
    /// The block's fill.
    SKELETON: Color = "skeleton" => |t| t.color(ACCENT),
    /// The block's corner radius (`class="rounded-full"` for a round one).
    SKELETON_RADIUS: Length = "skeleton-radius" => |t| t.length(RADIUS_MD),
    /// Whether the block pulses (1) or stays still (0).
    SKELETON_ANIMATE: Number = "skeleton-animate" => |t| t.value(1.0),
}

/// The props of [`Skeleton`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct SkeletonProps {}

/// A loading placeholder: a block in the shape of the content
/// to come, pulsing slowly (not with reduced motion, not while the app is
/// out of sight or pauses the loops with `motion::set_loops_paused`, not
/// with `skeleton-animate` 0). It has no size of its
/// own: give it one (`class="h-4 w-[250px]"`, `class="size-12
/// rounded-full"`). Screen readers skip it: say "loading" on its container
/// (`accessibilityState={{ busy: true }}`).
#[component]
pub fn Skeleton(_props: SkeletonProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    table::register_cell_block();
    // An endless animation keeps the display's clock running: it is on
    // only while it is wanted and can be seen.
    let pulses = computed(move || {
        t.number(SKELETON_ANIMATE) != 0.0 && !reduce_motion() && !motion::loops_paused()
    });
    view()
        .rounded(move || t.length(SKELETON_RADIUS))
        .bg(move || t.color(SKELETON))
        .style_when(move || pulses.get(), |s| s.animate_pulse())
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .accessibility_elements_hidden(true)
}
