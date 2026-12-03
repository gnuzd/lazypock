//! Toasts: brief feedback bottom right, for results that are not on screen.
//!
//! Anywhere calls [`success`] or [`failure`]; the stack itself is mounted
//! once, by [`toaster`] in the root component.

use std::time::Duration;

use nsh_base::{
    Anchor, ToastManager, ToastMotion, ToastOptions, ToastStackState, ToastTransitionStatus,
    toast as toast_root,
    toast_stack,
};
use nsh_core::{prelude::*, time::now};

use crate::theme::theme;

/// How long a success stays up; failures leave more time to be read.
const SUCCESS: Duration = Duration::from_secs(4);
const FAILURE: Duration = Duration::from_secs(8);
/// How often the stack's lifecycle is advanced.
const TICK: Duration = Duration::from_millis(50);
/// Entry, exit and the stack's reflow share one rhythm.
const MOTION_MS: f32 = 200.0;

/// Whether it worked; the accent comes from the theme.
#[derive(Clone, Copy, PartialEq)]
enum Level {
    Success,
    Failure,
}

impl Level {
    fn color(self) -> AdaptiveColor {
        match self {
            Self::Success => theme().success,
            Self::Failure => theme().error,
        }
    }
}

#[derive(Clone, PartialEq)]
struct Notice {
    title: SharedString,
    description: Option<SharedString>,
    level: Level,
}

type Shown = Vec<(u64, Notice, ToastTransitionStatus)>;

/// The surface's toasts: the lifecycle, and what is on screen.
#[derive(Clone)]
struct Toasts {
    manager: ToastManager<u64, Notice>,
    shown: Signal<Shown>,
    next: u64,
}

impl Default for Toasts {
    fn default() -> Self {
        Self {
            manager: ToastManager::new(ToastMotion {
                duration: Duration::from_millis(MOTION_MS as u64),
                ..ToastMotion::sonner()
            }),
            shown: signal(Vec::new()),
            next: 1,
        }
    }
}

impl Toasts {
    fn sync(&mut self) {
        self.shown.set(
            self.manager
                .visible(3)
                .map(|(id, notice, status)| (*id, notice.clone(), status))
                .collect(),
        );
    }
}

fn toasts() -> Signal<Toasts> {
    global::<Toasts>()
}

/// Says something worked.
pub fn success(title: impl Into<SharedString>) {
    push(title.into(), None, Level::Success, SUCCESS);
}

/// Says something failed: what happened, and what to do about it.
pub fn failure(title: impl Into<SharedString>, description: impl Into<SharedString>) {
    push(
        title.into(),
        Some(description.into()),
        Level::Failure,
        FAILURE,
    );
}

fn push(title: SharedString, description: Option<SharedString>, level: Level, timeout: Duration) {
    toasts().update(|t| {
        let id = t.next;
        t.next += 1;
        t.manager.push(
            id,
            Notice {
                title,
                description,
                level,
            },
            ToastOptions::timeout(Some(timeout)),
            now(),
        );
        t.sync();
    });
}

fn dismiss(id: u64) {
    toasts().update(|t| {
        t.manager.dismiss(&id, now());
        t.sync();
    });
}

/// The stack, bottom right, above the app. Put it in the root component.
#[component]
pub fn Toaster() -> impl IntoElement {
    let state = ToastStackState::new();
    let toasts = toasts();
    // One ticker for the component's life, not one per render: a toast stays
    // mounted from entry to exit, so its clock has to keep running while one
    // is on screen (paused while the stack is expanded).
    effect(move || {
        let task = set_interval(TICK, move || {
            toasts.update(|t| {
                if t.manager.advance(now(), state.is_expanded()).changed {
                    t.sync();
                }
            });
        });
        cleanup(move || task.cancel());
    });
    // Untracked: the tick writes the toaster every 50 ms, and reading it
    // tracked would re-render the stack (restarting its springs) each tick.
    let shown = toasts.with_untracked(|t| t.shown);
    overlay()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .justify_end()
        .items_end()
        .p_5()
        .child(
            toast_stack()
                .placement(Anchor::BottomRight)
                .state(state)
                .w(px(360.0))
                .child(each(
                    shown,
                    |(id, _, _): &(u64, Notice, ToastTransitionStatus)| *id,
                    move |item: ReadSignal<(u64, Notice, ToastTransitionStatus)>, _| {
                        let (id, notice, _) = item.get_untracked();
                        let level = notice.level;
                        let mut card = toast_root()
                            .transition_status(move || item.get().2)
                            .accessibility_label({
                                let notice = notice.clone();
                                move || {
                                    Some(match &notice.description {
                                        Some(detail) => {
                                            format!("{}. {}", notice.title, detail).into()
                                        }
                                        None => notice.title.clone(),
                                    })
                                }
                            })
                            .on_dismiss_request(move || dismiss(id))
                            .flex_col()
                            .gap_1()
                            .rounded_xl()
                            .border_1()
                            .border_color(move || theme().border)
                            .px_4()
                            .py_3()
                            .bg(move || theme().card)
                            .shadow_lg()
                            .transition_all()
                            .duration(MOTION_MS)
                            .ease_out()
                            .starting_class("opacity-0 translate-y-4")
                            .ending_class("opacity-0 scale-95")
                            .child(
                                text(notice.title.clone())
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || level.color()),
                            );
                        if let Some(detail) = notice.description.clone() {
                            card = card.child(
                                text(detail)
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground),
                            );
                        }
                        card
                    },
                )),
        )
}