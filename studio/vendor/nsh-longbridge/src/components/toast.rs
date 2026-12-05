//! `Toaster` and `toast()`: toasts, styled with the library's tokens,
//! on `nsh/base`'s toast pieces: its `ToastManager`
//! keeps the queue and the lifecycle, its `ToastStack` lays the toasts out
//! and moves them, its `Toast` is each toast's semantic root and swipe.
//! The library adds the queue behind `toast()` (a surface global), the
//! `Toaster` that draws it, the look, the motion classes and the answer.
//! While one of the library's dialogs is open, the topmost draws the stack
//! in its modal ([`modal_outlet`]); a modal of the app's own does the same
//! with a [`ToasterOutlet`]. API: `docs/components/toast.md`.

use std::{
    cell::RefCell,
    collections::HashMap,
    future::Future,
    pin::Pin,
    rc::Rc,
    task::{Context, Poll, Waker},
    time::Duration,
};

use nsh_base::{
    Anchor, SwipeDirection, ToastManager, ToastMotion, ToastOptions as ManagerOptions,
    ToastStackState, ToastTransitionStatus, terminal::is_terminal, toast as base_toast,
    toast_stack,
};
use nsh_core::{
    element::{
        Style, TextPartStyle, desktop::window_state, global, layout_rtl, module, try_global,
    },
    platform::Lifecycle,
    prelude::*,
    time::{Instant, now},
};

use super::{
    button::{ButtonVariant, button},
    spinner,
};
use crate::{
    foundation::{
        class::Classes,
        focus::focus_ring,
        icon::{IconName, icon_view, provide_text_color},
        labels::{self, Label},
        motion, shadow,
        size::{Size, hit_slop, pointer},
        typography::{line_height, medium, reset_inherited},
    },
    theme::{
        CapturedScope, Theme, capture_scope,
        seeds::SPACING,
        semantic::{
            ACCENT, BORDER, BORDER_WIDTH, MUTED_FOREGROUND, POPOVER, POPOVER_FOREGROUND, PRIMARY,
            RADIUS_LG, RADIUS_SM, RING, RING_OPACITY,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// A toast's fill (`popover`).
    TOAST: Color = "toast" => |t| t.color(POPOVER),
    /// A toast's text.
    TOAST_FOREGROUND: Color = "toast-foreground" => |t| t.color(POPOVER_FOREGROUND),
    /// A toast's edge, and its "×"'s.
    TOAST_BORDER: Color = "toast-border" => |t| t.color(BORDER),
    /// A toast's description.
    TOAST_DESCRIPTION_FOREGROUND: Color = "toast-description-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// A toast's corner radius (`radius-lg`).
    TOAST_RADIUS: Length = "toast-radius" => |t| t.length(RADIUS_LG),
    /// A toast's shadow level (3: `md`).
    TOAST_SHADOW: Number = "toast-shadow" => |t| t.value(3.0),
    /// The stack's width with a pointer on a wide window (356).
    TOAST_WIDTH: Length = "toast-width" => |t| t.px(356.0),
    /// A toast's padding.
    TOAST_PADDING: Length = "toast-padding" => |t| t.length(SPACING) * 4.0,
    /// The gap between a toast's icon, text and buttons: three groups, a
    /// content group's gap (gpui-kit's notifications).
    TOAST_GAP: Length = "toast-gap" => |t| t.length(SPACING) * 3.0,
    /// A toast's text size (13).
    TOAST_FONT_SIZE: Length = "toast-font-size" => |t| t.px(13.0),
    /// The side of a toast's kind icon.
    TOAST_ICON_SIZE: Length = "toast-icon-size" => |t| t.px(16.0),
    /// The side of a toast's "×".
    TOAST_CLOSE_SIZE: Length = "toast-close-size" => |t| t.px(20.0),
    /// How far apart the toasts of the expanded stack are: one content
    /// group's gap.
    TOAST_STACK_GAP: Length = "toast-stack-gap" => |t| t.length(SPACING) * 3.0,
    /// How much of each toast behind the newest shows in the collapsed
    /// stack.
    TOAST_STACK_PEEK: Length = "toast-stack-peek" => |t| t.length(SPACING) * 3.0,
    /// How far the stack is from the window's edges (inside the safe area).
    TOAST_OFFSET: Length = "toast-offset" => |t| t.pointer_touch(t.length(SPACING) * 6.0, t.length(SPACING) * 4.0),
    /// How long a toast stays by default, in milliseconds.
    TOAST_DURATION: Number = "toast-duration" => |t| t.value(4000.0),
    /// Whether toasts slide in and out (1) or show and go in one frame (0).
    TOAST_ANIMATE: Number = "toast-animate" => |t| t.value(1.0),
    /// The remaining-time bar's fill (`primary`, the action's).
    TOAST_TIMER: Color = "toast-timer" => |t| t.color(PRIMARY),
    /// The remaining-time bar's height.
    TOAST_TIMER_HEIGHT: Length = "toast-timer-height" => |t| t.px(2.0),
}

/// Narrower than this, the stack spans the window (the phone layout).
const NARROW: f32 = 600.0;
/// How often the lifecycle advances while toasts are mounted.
const TICK: Duration = Duration::from_millis(50);

// What `toast()` shows.

/// The icon before a toast's text (`toast.success(…)` and the others).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PropEnum)]
pub enum ToastKind {
    /// No icon.
    #[default]
    Default,
    /// A check in a circle.
    Success,
    /// An "i" in a circle.
    Info,
    /// A warning triangle.
    Warning,
    /// An "x" in an octagon.
    Error,
    /// A spinner; it never times out.
    Loading,
}

impl ToastKind {
    fn icon(self) -> Option<IconName> {
        match self {
            ToastKind::Default => None,
            ToastKind::Success => Some(IconName::CircleCheck),
            ToastKind::Info => Some(IconName::Info),
            ToastKind::Warning => Some(IconName::TriangleAlert),
            ToastKind::Error => Some(IconName::OctagonX),
            ToastKind::Loading => Some(IconName::LoaderCircle),
        }
    }
}

/// The icon `Toaster`'s `renderIcon` draws: the kind of toast it is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, JsObject)]
#[non_exhaustive]
pub struct ToastIcon {
    /// The toast's kind: `"success"`, `"info"`, `"warning"` or `"error"`.
    #[prop(default)]
    pub kind: ToastKind,
}

/// A toast's button: what it says and what `toast()` answers when it is
/// pressed.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ToastButton {
    /// What `toast()` resolves with (`{ action: id }`): the app's name for
    /// it, never the label.
    pub id: SharedString,
    /// What it says.
    pub label: SharedString,
}

/// The options of `toast(title, options)`.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ToastOptions {
    /// Names the toast: showing one with the `id` of a toast still shown
    /// changes that toast in place and starts its time over.
    pub id: Option<SharedString>,
    /// A second line under the title.
    pub description: Option<SharedString>,
    /// The icon before the text (default `"default"`: none).
    #[prop(default)]
    pub kind: ToastKind,
    /// How long it stays, in milliseconds (`Infinity`: until dismissed);
    /// left out, the `Toaster`'s `duration`. Paused while the stack is
    /// expanded, while the keyboard focus is in it and while the app is out
    /// of sight.
    pub duration: Option<f64>,
    /// A button after the text; a press closes the toast and answers its
    /// `id`.
    pub action: Option<ToastButton>,
    /// A secondary button before the action; a press closes the toast and
    /// answers its `id`.
    pub cancel: Option<ToastButton>,
    /// The "×" at its corner; left out, the `Toaster`'s `closeButton`.
    pub close_button: Option<bool>,
    /// The remaining-time bar along its edge; left out, the `Toaster`'s
    /// `timer`, and left out there too, shown when it has an `action` or a
    /// `cancel`. Never on a toast that does not time out.
    pub timer: Option<bool>,
    /// What screen readers read as it shows, and its name; left out, its
    /// title, then its description. To add words that are not shown (a
    /// shortcut, a hint), give the whole sentence.
    pub accessibility_label: Option<SharedString>,
    /// The id UI tests find the toast by.
    #[prop(rename = "testID")]
    pub test_id: Option<SharedString>,
    /// The id UI tests find its action button by.
    #[prop(rename = "actionTestID")]
    pub action_test_id: Option<SharedString>,
    /// The id UI tests find its cancel button by.
    #[prop(rename = "cancelTestID")]
    pub cancel_test_id: Option<SharedString>,
    /// The id UI tests find its "×" by.
    #[prop(rename = "closeTestID")]
    pub close_test_id: Option<SharedString>,
}

/// What `toast()` resolves with once the toast is gone.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
pub struct ToastResult {
    /// The `id` of the button that closed it, `null` when it went any other
    /// way (its time, a swipe, the "×", `dismissToast`).
    pub action: Option<SharedString>,
}

/// `Toaster`'s `onDismiss` payload: a toast whose exit started because a
/// button, the "×", a swipe or `dismissToast` closed it.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
#[non_exhaustive]
pub struct ToastDismiss {
    /// The toast's `id` (the generated one, `toast-<n>`, when it was shown
    /// without one).
    pub id: SharedString,
    /// The `id` of the pressed button (`action` or `cancel`); `null` for
    /// the "×", a swipe and `dismissToast`.
    pub action: Option<SharedString>,
}

/// `Toaster`'s `onAutoClose` payload: a toast whose exit started because
/// its time ran out.
#[derive(Debug, Clone, Default, PartialEq, JsObject)]
#[non_exhaustive]
pub struct ToastAutoClose {
    /// The toast's `id` (the generated one, `toast-<n>`, when it was shown
    /// without one).
    pub id: SharedString,
}

/// A toast as the queue keeps it.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    title: SharedString,
    options: ToastOptions,
}

/// Where a toast's answer goes, shared by every call that showed the same
/// `id`.
#[derive(Default)]
struct AnswerSlot {
    result: Option<ToastResult>,
    waker: Option<Waker>,
}

/// The answer of [`ToastBuilder::show`]: awaited, the button that closed
/// the toast, once it is gone. Dropping it does not dismiss the toast (a
/// toast shown for its message alone drops it).
pub struct ToastAnswer(Rc<RefCell<AnswerSlot>>);

/// [`ToastAnswer`] awaited.
pub struct ToastAnswerFuture(Rc<RefCell<AnswerSlot>>);

impl std::future::IntoFuture for ToastAnswer {
    type Output = ToastResult;
    type IntoFuture = ToastAnswerFuture;

    fn into_future(self) -> ToastAnswerFuture {
        ToastAnswerFuture(self.0)
    }
}

impl std::fmt::Debug for ToastAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("ToastAnswer")
            .field(&self.0.borrow().result)
            .finish()
    }
}

impl Future for ToastAnswerFuture {
    type Output = ToastResult;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<ToastResult> {
        let mut slot = self.0.borrow_mut();
        match slot.result.clone() {
            Some(result) => Poll::Ready(result),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// A toast's time as `nsh/base`'s manager counts it down, which it keeps
/// private (NSH gaps 7): the library keeps the same count beside it for
/// the remaining-time bar.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Clock {
    /// The whole time.
    total: Duration,
    /// What was left when it last started or stopped.
    left: Duration,
    /// Counting down since then (the toast fully in, the stack collapsed).
    since: Option<Instant>,
}

impl Clock {
    fn new(total: Duration) -> Self {
        Self {
            total,
            left: total,
            since: None,
        }
    }

    /// What is left at `now`.
    fn left(&self, now: Instant) -> Duration {
        self.since.map_or(self.left, |since| {
            self.left
                .saturating_sub(now.saturating_duration_since(since))
        })
    }

    /// Counts down from `now` on, or stands still.
    fn run(&mut self, running: bool, now: Instant) {
        match (running, self.since) {
            (true, None) => self.since = Some(now),
            (false, Some(_)) => {
                self.left = self.left(now);
                self.since = None;
            }
            _ => {}
        }
    }
}

// The queue: a surface global.

/// The surface's toasts, and what reads them.
struct Inner {
    manager: ToastManager<SharedString, Shown>,
    /// The time of the toasts that time out, by toast.
    clocks: HashMap<SharedString, Clock>,
    /// The pending answers, by toast.
    answers: HashMap<SharedString, Vec<Rc<RefCell<AnswerSlot>>>>,
    /// The button that closed a toast on its way out.
    chosen: HashMap<SharedString, SharedString>,
    /// The next toast id made up for a toast shown without one.
    next: u64,
    /// The `Toaster`'s default time, in milliseconds (`None`: until
    /// dismissed).
    duration: Option<f64>,
}

/// The surface's toast queue: the manager behind a version that tells
/// readers when what is mounted changed (the lifecycle's ticks that change
/// nothing notify no one).
#[derive(Clone)]
struct Queue {
    inner: Rc<RefCell<Inner>>,
    version: u64,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                manager: ToastManager::new(ToastMotion::default()),
                clocks: HashMap::new(),
                answers: HashMap::new(),
                chosen: HashMap::new(),
                next: 0,
                duration: Some(4000.0),
            })),
            version: 0,
        }
    }
}

/// Changes the queue with `f`; readers hear of it when `f` says it
/// changed what is mounted.
fn change<R>(f: impl FnOnce(&mut Inner) -> (R, bool)) -> R {
    let queue = global::<Queue>();
    let inner = queue.with_untracked(|q| q.inner.clone());
    let (result, changed) = f(&mut inner.borrow_mut());
    if changed {
        queue.update(|q| q.version += 1);
    }
    result
}

/// Delivers the answers of toasts that are gone.
fn answer(gone: Vec<(SharedString, Option<SharedString>)>, inner: &mut Inner) {
    for (id, action) in gone {
        for slot in inner.answers.remove(&id).unwrap_or_default() {
            let mut slot = slot.borrow_mut();
            slot.result = Some(ToastResult {
                action: action.clone(),
            });
            if let Some(waker) = slot.waker.take() {
                waker.wake();
            }
        }
    }
}

/// Shows (or changes in place) a toast; its answer.
fn show(title: SharedString, options: ToastOptions) -> ToastAnswer {
    let slot = Rc::new(RefCell::new(AnswerSlot::default()));
    let answer_slot = slot.clone();
    change(move |inner| {
        let id = options.id.clone().unwrap_or_else(|| {
            inner.next += 1;
            format!("toast-{}", inner.next).into()
        });
        let timeout = if options.kind == ToastKind::Loading {
            None
        } else {
            options
                .duration
                .or(inner.duration)
                .filter(|ms| ms.is_finite())
                .map(|ms| Duration::from_secs_f64(ms.max(0.0) / 1000.0))
        };
        // Shown again with its id: a button pressed on its way out no
        // longer closes it, and its time starts over.
        inner.chosen.remove(&id);
        match timeout {
            Some(total) => inner.clocks.insert(id.clone(), Clock::new(total)),
            None => inner.clocks.remove(&id),
        };
        inner.manager.push(
            id.clone(),
            Shown { title, options },
            ManagerOptions::timeout(timeout),
            now(),
        );
        inner.answers.entry(id).or_default().push(answer_slot);
        ((), true)
    });
    ToastAnswer(slot)
}

/// Emits `events` on the drawing `Toaster`. Called after `change`
/// returns, so a listener may show or dismiss toasts.
fn emit(events: Vec<ToasterEvent>) {
    if events.is_empty() {
        return;
    }
    let Some(emit) = try_global::<ToasterSlot>().and_then(|s| s.with_untracked(|s| s.emit.clone()))
    else {
        return;
    };
    for event in events {
        emit(event);
    }
}

/// Starts toast `id`'s exit, answered with `action`.
fn dismiss_with(id: &SharedString, action: Option<SharedString>) {
    let started = change(|inner| {
        let changed = inner.manager.dismiss(id, now());
        if changed && let Some(action) = &action {
            inner.chosen.insert(id.clone(), action.clone());
        }
        (changed, changed)
    });
    if started {
        emit(vec![ToasterEvent::Dismiss(ToastDismiss {
            id: id.clone(),
            action,
        })]);
    }
}

/// Closes toast `id`, or every toast with `None`: their exits run, then
/// they answer `{ action: None }`.
pub fn dismiss_toast(id: Option<&str>) {
    match id {
        Some(id) => dismiss_with(&SharedString::from(id.to_owned()), None),
        None => {
            let ids = change(|inner| {
                let ids = inner.manager.dismiss_all(now());
                let changed = !ids.is_empty();
                (ids, changed)
            });
            emit(
                ids.into_iter()
                    .map(|id| ToasterEvent::Dismiss(ToastDismiss { id, action: None }))
                    .collect(),
            );
        }
    }
}

/// Advances the lifecycle, the time since the last advance counted as
/// `paused` was; from now on the time stands still while `pausing`.
/// Whether toasts are left.
fn tick(paused: bool, pausing: bool) -> bool {
    let (left, timed_out) = change(|inner| {
        let at = now();
        let advance = inner.manager.advance(at, paused);
        let gone = advance
            .removed
            .into_iter()
            .map(|(id, _)| {
                inner.clocks.remove(&id);
                let action = inner.chosen.remove(&id);
                (id, action)
            })
            .collect();
        answer(gone, inner);
        // The manager counts a toast's time down while it is fully in and
        // the stack is collapsed.
        for (id, _, status) in inner.manager.iter() {
            if let Some(clock) = inner.clocks.get_mut(id) {
                clock.run(status == ToastTransitionStatus::Present && !pausing, at);
            }
        }
        ((!inner.manager.is_empty(), advance.ending), advance.changed)
    });
    emit(
        timed_out
            .into_iter()
            .map(|id| ToasterEvent::AutoClose(ToastAutoClose { id }))
            .collect(),
    );
    left
}

/// Toast `id`'s clock (`None`: it does not time out).
fn clock(id: &SharedString) -> Option<Clock> {
    global::<Queue>().with_untracked(|q| q.inner.borrow().clocks.get(id).copied())
}

/// A toast to show, set up by its methods and shown by
/// [`show`](Self::show) (TSX: `toast(title, options)`).
#[derive(Debug, Clone)]
#[must_use = "a toast shows only with `show()`"]
pub struct ToastBuilder {
    title: SharedString,
    options: ToastOptions,
}

/// A toast saying `title`: set it up, then [`show`](ToastBuilder::show)
/// it.
pub fn toast(title: impl Into<SharedString>) -> ToastBuilder {
    ToastBuilder {
        title: title.into(),
        options: ToastOptions::default(),
    }
}

impl ToastBuilder {
    /// Names it: a toast still shown with this `id` is changed in place.
    pub fn id(mut self, id: impl Into<SharedString>) -> Self {
        self.options.id = Some(id.into());
        self
    }

    /// A second line under the title.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.options.description = Some(description.into());
        self
    }

    /// Its icon.
    pub fn kind(mut self, kind: ToastKind) -> Self {
        self.options.kind = kind;
        self
    }

    /// How long it stays (`None`: until dismissed); left out, the
    /// `Toaster`'s.
    pub fn duration(mut self, duration: Option<Duration>) -> Self {
        self.options.duration = Some(duration.map_or(f64::INFINITY, |d| d.as_secs_f64() * 1000.0));
        self
    }

    /// A button after the text, answering `id`.
    pub fn action(mut self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.options.action = Some(ToastButton {
            id: id.into(),
            label: label.into(),
        });
        self
    }

    /// A secondary button before the action, answering `id`.
    pub fn cancel(mut self, id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        self.options.cancel = Some(ToastButton {
            id: id.into(),
            label: label.into(),
        });
        self
    }

    /// The "×" at its corner; left out, the `Toaster`'s `closeButton`.
    pub fn close_button(mut self, close_button: bool) -> Self {
        self.options.close_button = Some(close_button);
        self
    }

    /// The remaining-time bar; left out, the `Toaster`'s `timer`, then
    /// shown when it has an action or a cancel.
    pub fn timer(mut self, timer: bool) -> Self {
        self.options.timer = Some(timer);
        self
    }

    /// What screen readers read as it shows, and its name; left out, its
    /// title, then its description.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.options.accessibility_label = Some(label.into());
        self
    }

    /// The id UI tests find the toast by.
    pub fn test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.options.test_id = Some(id.into());
        self
    }

    /// The id UI tests find its action button by.
    pub fn action_test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.options.action_test_id = Some(id.into());
        self
    }

    /// The id UI tests find its cancel button by.
    pub fn cancel_test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.options.cancel_test_id = Some(id.into());
        self
    }

    /// The id UI tests find its "×" by.
    pub fn close_test_id(mut self, id: impl Into<SharedString>) -> Self {
        self.options.close_test_id = Some(id.into());
        self
    }

    /// Shows it now; its answer, to await in a task, is the `id` of the
    /// button that closed it once it is gone (`None` any other way).
    pub fn show(self) -> ToastAnswer {
        show(self.title, self.options)
    }
}

/// `toast()` and `dismissToast()` for TSX.
#[module]
pub(crate) struct Toasts;

#[module(flat)]
impl Toasts {
    /// Shows a toast saying `title` (a `Toaster` draws it) and resolves
    /// once it is gone with `{ action }`: the `id` of the button that
    /// closed it, or `null`. Showing one with the `id` of a toast still
    /// shown changes that toast.
    pub(crate) async fn toast(
        title: SharedString,
        options: Option<ToastOptions>,
    ) -> Result<ToastResult, JsError> {
        Ok(show(title, options.unwrap_or_default()).await)
    }

    /// Closes the toast `id`, or every toast without one; their exits run.
    pub(crate) fn dismiss_toast(id: Option<SharedString>, _cx: &mut ModuleCx) {
        // An op (it takes the context), not a call run in the JS turn: the
        // toasts are signals, which only the core reaches (a plain `fn`
        // runs on the engine thread and panics there). The op runs at the
        // commit, but a `toast()` called before it shows its toast in a
        // task, at the next poll: closing in a task too puts the close
        // after it (tasks run in the order they were spawned).
        Owner::detached().run(|| {
            drop(spawn(async move { dismiss_toast(id.as_deref()) }));
        });
    }
}

// Where the stack is drawn.

/// Emits an event on the drawing `Toaster`.
type Emit = Rc<dyn Fn(ToasterEvent)>;

/// The `Toaster`'s drawing of the stack, which the topmost open dialog
/// borrows.
#[derive(Clone, Default)]
struct ToasterSlot {
    draw: Option<Rc<dyn Fn() -> AnyElement>>,
    /// The drawing `Toaster`'s event emitter.
    emit: Option<Emit>,
    /// The `Toaster`s mounted (one draws).
    count: u32,
}

/// The library's open modals, newest last: the last draws the stack.
#[derive(Clone, Default)]
struct OpenModals {
    open: Vec<u64>,
    next: u64,
}

/// The modal drawing the stack (`None`: the `Toaster`), settled from
/// [`OpenModals`] in a task. Several outlets come and go in one update (a
/// dialog of the library's holding a `ToasterOutlet`): following each of
/// them at once would make a stack in one place and take it down in the
/// same update, before it is laid out.
#[derive(Clone, Copy, Default, PartialEq)]
struct Drawer(Option<u64>);

/// Settles [`Drawer`] once the update that changed [`OpenModals`] is made.
fn settle_drawer() {
    Owner::detached().run(|| {
        drop(spawn(async {
            if let (Some(modals), Some(drawer)) =
                (try_global::<OpenModals>(), try_global::<Drawer>())
            {
                drawer.set(Drawer(modals.with_untracked(|m| m.open.last().copied())));
            }
        }));
    });
}

/// Where a modal draws the stack while it is the topmost: put it last in
/// the modal's children. The library's dialogs place one; a modal of the
/// app's own places a [`ToasterOutlet`].
pub(crate) fn modal_outlet() -> impl IntoElement {
    let modals = global::<OpenModals>();
    let id = modals.with_untracked(|m| m.next);
    modals.update(|m| {
        m.next += 1;
        m.open.push(id);
    });
    settle_drawer();
    cleanup(move || {
        if let Some(modals) = try_global::<OpenModals>() {
            modals.update(|m| m.open.retain(|o| *o != id));
            settle_drawer();
        }
    });
    let slot = global::<ToasterSlot>();
    let drawer = global::<Drawer>();
    let topmost = move || drawer.get() == Drawer(Some(id));
    let draw = move || slot.with(|s| s.draw.clone());
    when(
        move || topmost() && draw().is_some(),
        move || draw().map(|draw| vec![draw()]).unwrap_or_default(),
    )
}

/// The props of [`ToasterOutlet`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ToasterOutletProps {}

/// Where a modal of the app's own (not one of the library's dialogs, which
/// place their own) draws the toasts while it is open, so they show above
/// it: place it once in the modal's content. While outlets are mounted,
/// the newest draws the stack, in the `Toaster`'s place and theme scope,
/// and the `Toaster` draws nothing; it takes no room in the modal's
/// layout.
#[component]
pub fn ToasterOutlet(_props: ToasterOutletProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    view()
        .absolute()
        .pointer_events(PointerEvents::BoxNone)
        .child(modal_outlet())
}

// The `Toaster`.

/// Where the stack is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, PropEnum)]
pub enum ToastPlacement {
    /// The top left corner.
    TopLeft,
    /// The middle of the top edge.
    TopCenter,
    /// The top right corner.
    TopRight,
    /// The bottom left corner.
    BottomLeft,
    /// The middle of the bottom edge.
    BottomCenter,
    /// The bottom right corner.
    #[default]
    BottomRight,
}

impl ToastPlacement {
    fn anchor(self) -> Anchor {
        match self {
            ToastPlacement::TopLeft => Anchor::TopLeft,
            ToastPlacement::TopCenter => Anchor::TopCenter,
            ToastPlacement::TopRight => Anchor::TopRight,
            ToastPlacement::BottomLeft => Anchor::BottomLeft,
            ToastPlacement::BottomCenter => Anchor::BottomCenter,
            ToastPlacement::BottomRight => Anchor::BottomRight,
        }
    }

    fn top(self) -> bool {
        matches!(
            self,
            ToastPlacement::TopLeft | ToastPlacement::TopCenter | ToastPlacement::TopRight
        )
    }

    /// The direction a toast is swiped away in: the placement's side, down
    /// or up in the middle and on touch screens.
    fn swipe(self, touch: bool) -> SwipeDirection {
        match (self, touch) {
            (p, true) | (p @ (ToastPlacement::TopCenter | ToastPlacement::BottomCenter), _) => {
                if p.top() {
                    SwipeDirection::Up
                } else {
                    SwipeDirection::Down
                }
            }
            (ToastPlacement::TopLeft | ToastPlacement::BottomLeft, _) => SwipeDirection::Left,
            _ => SwipeDirection::Right,
        }
    }
}

/// `Toaster`'s `offset`: the stack's distance from each edge of the
/// window, in points, inside the safe area. A side left out keeps
/// `toast-offset`.
#[derive(Debug, Clone, Copy, Default, PartialEq, JsObject)]
pub struct ToastOffset {
    /// From the top edge.
    pub top: Option<f64>,
    /// From the right edge.
    pub right: Option<f64>,
    /// From the bottom edge.
    pub bottom: Option<f64>,
    /// From the left edge.
    pub left: Option<f64>,
}

/// The props of [`Toaster`].
#[derive(Debug, Clone, Copy, PartialEq, Props)]
pub struct ToasterProps {
    /// Where the stack is (default `"bottomRight"`); on touch screens and
    /// windows narrower than 600 it spans the window at that edge.
    #[prop(default)]
    pub placement: Prop<ToastPlacement>,
    /// The stack's distance from each edge of the window, in points,
    /// inside the safe area; a side left out keeps `toast-offset` (default:
    /// every side). Reactive: a change moves the stack.
    #[prop(default)]
    pub offset: Prop<ToastOffset>,
    /// How many toasts are mounted at once (default 3); older ones wait.
    #[prop(default = 3)]
    pub visible_toasts: Prop<u32>,
    /// The time a toast stays by default, in milliseconds; left out,
    /// `toast-duration` (4000).
    pub duration: Prop<Option<f64>>,
    /// Every toast shows the "×" (default false).
    #[prop(default)]
    pub close_button: Prop<bool>,
    /// `true`: every toast that times out shows the remaining-time bar;
    /// `false`: none does; left out, toasts with an action or a cancel do.
    /// A toast's own `timer` wins.
    pub timer: Prop<Option<bool>>,
    /// Tailwind classes of the stack.
    pub class: Prop<Option<SharedString>>,
    /// The inline style of the stack.
    #[prop(default)]
    pub style: Prop<Style>,
    /// Tailwind classes of each toast's box.
    pub toast_class: Prop<Option<SharedString>>,
    /// The inline style of each toast's box.
    #[prop(default)]
    pub toast_style: Prop<Style>,
    /// Tailwind classes of the kind's icon.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the kind's icon.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// A kind's icon in place of the library's, for the kinds that have
    /// one (`success`, `info`, `warning`, `error`), sized and placed as
    /// the library's; a loading toast keeps its spinner.
    pub render_icon: Prop<Option<Renderer<ToastIcon>>>,
    /// Tailwind classes of the title.
    pub title_class: Prop<Option<SharedString>>,
    /// The inline style of the title.
    #[prop(default)]
    pub title_style: Prop<TextPartStyle>,
    /// Tailwind classes of the description.
    pub description_class: Prop<Option<SharedString>>,
    /// The inline style of the description.
    #[prop(default)]
    pub description_style: Prop<TextPartStyle>,
    /// Tailwind classes of the action button.
    pub action_class: Prop<Option<SharedString>>,
    /// The inline style of the action button.
    #[prop(default)]
    pub action_style: Prop<Style>,
    /// Tailwind classes of the cancel button.
    pub cancel_class: Prop<Option<SharedString>>,
    /// The inline style of the cancel button.
    #[prop(default)]
    pub cancel_style: Prop<Style>,
    /// Tailwind classes of the "×".
    pub close_class: Prop<Option<SharedString>>,
    /// The inline style of the "×".
    #[prop(default)]
    pub close_style: Prop<Style>,
    /// Tailwind classes of the remaining-time bar (its fill, its height).
    pub timer_class: Prop<Option<SharedString>>,
    /// The inline style of the remaining-time bar.
    #[prop(default)]
    pub timer_style: Prop<Style>,
}

/// The events of a [`Toaster`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum ToasterEvent {
    /// A button (`action` is its `id`), the "×", a swipe or `dismissToast`
    /// started a toast's exit. Emitted when the exit starts, once per
    /// toast, before `toast()` resolves (after the exit, ~200 ms).
    #[args(event)]
    Dismiss(ToastDismiss),
    /// A toast's time ran out and its exit started. Emitted when the exit
    /// starts, once per toast, before `toast()` resolves.
    #[args(event)]
    AutoClose(ToastAutoClose),
}

/// Draws the toasts `toast()` shows: place one at the app's root. Brief
/// messages at a corner of the window that stack and go by themselves;
/// while one of the library's dialogs is open, they show above it (a
/// modal of the app's own places a `ToasterOutlet` for that).
#[component]
pub fn Toaster(props: ToasterProps, cx: Scope<ToasterEvent>) -> impl IntoElement {
    provide_text_color();
    let slot = global::<ToasterSlot>();
    let first = slot.with_untracked(|s| s.count == 0);
    slot.update(|s| s.count += 1);
    cleanup(move || {
        if let Some(slot) = try_global::<ToasterSlot>() {
            slot.update(|s| {
                s.count -= 1;
                if first {
                    s.draw = None;
                    s.emit = None;
                }
            });
        }
    });
    if !first {
        if cfg!(debug_assertions) {
            log::warn!(
                "nsh-longbridge: a second `Toaster` draws nothing: place one at the app's root"
            );
        }
        return view().into_element();
    }
    let t = theme();
    // The default time, for toasts shown from now on.
    effect(move || {
        let ms = props
            .duration
            .get()
            .unwrap_or_else(|| f64::from(t.number(TOAST_DURATION)));
        untracked(|| change(|inner| ((inner.duration = Some(ms)), false)));
    });
    // The lifecycle advances while toasts are there, paused while the
    // stack is expanded (the pointer on it, a finger down on it), while the
    // keyboard focus is in it (a toast's button reached with Tab: the toast
    // must not go from under the focus), while the app is out of sight and
    // while the `Toaster`'s window does not have the focus (Radix's and Base
    // UI's window blur). `window_state()` is `None` off the desktops.
    let state = ToastStackState::new();
    let focused = signal(false);
    let paused = computed(move || {
        state.is_expanded()
            || focused.get()
            || lifecycle() == Lifecycle::Background
            || window_state().is_some_and(|w| !w.focused)
    });
    let queue = global::<Queue>();
    let any = computed(move || queue.with(|q| !q.inner.borrow().manager.is_empty()));
    let owner = Owner::current();
    let ticking = stored(None::<Spawned<()>>);
    effect(move || {
        let on = any.get();
        untracked(|| match (on, ticking.replace(None)) {
            (true, None) => {
                let ticker = owner.run(|| {
                    set_interval(TICK, move || {
                        let paused = paused.get_untracked();
                        tick(paused, paused);
                    })
                });
                ticking.replace(Some(ticker));
            }
            (true, Some(ticker)) => {
                ticking.replace(Some(ticker));
            }
            (false, Some(ticker)) => ticker.cancel(),
            (false, None) => {}
        });
    });
    // The pause starts and ends the moment the stack expands and
    // collapses (or the focus or the app's sight changes), not at the next
    // tick.
    let was_paused = stored(false);
    effect(move || {
        let now_paused = paused.get();
        let was = was_paused.replace(now_paused);
        if was != now_paused {
            untracked(|| tick(was, now_paused));
        }
    });
    let scope = capture_scope();
    let draw: Rc<dyn Fn() -> AnyElement> =
        Rc::new(move || stack(props, scope, state, focused, paused).into_element());
    let emit: Emit = Rc::new(move |event| cx.emit(event));
    slot.update(|s| {
        s.draw = Some(draw.clone());
        s.emit = Some(emit);
    });
    let drawer = global::<Drawer>();
    view()
        .child(when(
            move || drawer.get() == Drawer(None),
            move || vec![draw()],
        ))
        .into_element()
}

/// The stack where it is drawn: an overlay at the placement's edge, the
/// `Toaster`'s scope provided.
/// `focused` follows the keyboard focus in and out of it; `paused` is
/// what stops the toasts' time.
fn stack(
    props: ToasterProps,
    scope: CapturedScope,
    state: ToastStackState,
    focused: Signal<bool>,
    paused: Memo<bool>,
) -> impl IntoElement {
    scope.provide();
    // The keyboard focus in the stack, wherever it is drawn. Moved (into a
    // dialog, back to the page) or gone with the focus inside, the stack
    // no longer holds it. A stack drawn in a dialog's modal is taken down
    // after the `Toaster` that owns `focused` when the app takes the
    // `Toaster` down: nothing is left to tell then.
    let within = element_ref();
    within.on_focus_in(move || focused.set(true));
    within.on_focus_out(move || focused.set(false));
    cleanup(move || {
        focused.try_set(false);
    });
    let t = theme();
    let queue = global::<Queue>();
    let shown = computed(move || {
        let limit = props.visible_toasts.get().max(1) as usize;
        queue.with(|q| {
            q.inner
                .borrow()
                .manager
                .visible(limit)
                .map(|(id, toast, status)| (id.clone(), toast.clone(), status))
                .collect::<Vec<_>>()
        })
    });
    // The newest toast not going: the front layer of a collapsed stack.
    let front = computed(move || {
        shown.with(|v| {
            v.iter()
                .rev()
                .find(|(_, _, status)| *status != ToastTransitionStatus::Ending)
                .map(|(id, _, _)| id.clone())
        })
    });
    let placement = move || props.placement.get();
    let spans = move || !pointer() || window().width < px(NARROW);
    // Each side: the app's `offset` for it, else `toast-offset`; inside the
    // safe area.
    let token = move || t.length(TOAST_OFFSET);
    let side = move |pick: fn(&ToastOffset) -> Option<f64>| {
        pick(&props.offset.get()).map_or_else(token, |v| px(v as f32))
    };
    let inset = move || safe_area();
    overlay()
        .element_ref(&within)
        .inset_0()
        .focusable(false)
        .pointer_events(PointerEvents::BoxNone)
        .flex_col()
        .pt(move || side(|o| o.top) + inset().top)
        .pb(move || side(|o| o.bottom) + inset().bottom)
        .pl(move || side(|o| o.left) + inset().left)
        .pr(move || side(|o| o.right) + inset().right)
        .style_with(move |s| {
            let p = placement();
            let s = if p.top() {
                s.justify_start()
            } else {
                s.justify_end()
            };
            if spans() {
                s.items_stretch()
            } else {
                match p {
                    ToastPlacement::TopLeft | ToastPlacement::BottomLeft => s.items_start(),
                    ToastPlacement::TopCenter | ToastPlacement::BottomCenter => s.items_center(),
                    _ => s.items_end(),
                }
            }
        })
        .child(
            toast_stack()
                .motion(move || ToastMotion {
                    collapsed_peek: t.length(TOAST_STACK_PEEK),
                    expanded_gap: t.length(TOAST_STACK_GAP),
                    ..ToastMotion::default()
                })
                .placement(move || placement().anchor())
                .state(state)
                .close_on_escape(false)
                .style_with(move |s| {
                    if spans() {
                        s.w_full()
                    } else {
                        s.w(t.length(TOAST_WIDTH))
                    }
                })
                .app_class(props.class)
                .inline_style(move || props.style.get())
                .child(each(
                    move || shown.get(),
                    // A toast shown again by `id` with other test ids is
                    // drawn anew: an element's test id is set as it is made.
                    |(id, toast, _)| (id.clone(), TestIds::of(&toast.options)),
                    move |item, _| one(t, props, state, paused, front, move || item.get()),
                )),
        )
}

/// What screen readers read as a toast shows: the app's words, or its
/// title and description.
fn announcement(toast: &Shown) -> SharedString {
    if let Some(label) = &toast.options.accessibility_label {
        return label.clone();
    }
    match &toast.options.description {
        Some(description) => format!("{}. {description}", toast.title).into(),
        None => toast.title.clone(),
    }
}

type Item = (SharedString, Shown, ToastTransitionStatus);

/// The test ids of a toast and its buttons.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TestIds {
    toast: Option<SharedString>,
    action: Option<SharedString>,
    cancel: Option<SharedString>,
    close: Option<SharedString>,
}

impl TestIds {
    fn of(options: &ToastOptions) -> Self {
        Self {
            toast: options.test_id.clone(),
            action: options.action_test_id.clone(),
            cancel: options.cancel_test_id.clone(),
            close: options.close_test_id.clone(),
        }
    }
}

/// `el` with the test id `id`, when there is one.
fn with_test_id<E: ComponentBuilder>(el: E, id: &Option<SharedString>) -> E {
    match id {
        Some(id) => el.test_id(id),
        None => el,
    }
}

/// One toast: `nsh/base`'s `Toast` carrying the motion and the swipe, the
/// library's box inside it.
fn one(
    t: Theme,
    props: ToasterProps,
    state: ToastStackState,
    paused: Memo<bool>,
    front: Memo<Option<SharedString>>,
    item: impl Fn() -> Item + Copy + 'static,
) -> impl IntoElement {
    let id = untracked(|| item().0);
    // Behind the front layer of a collapsed stack: its content hidden, so
    // the layers read as cards behind the newest.
    let behind_id = id.clone();
    let behind =
        computed(move || !state.is_expanded() && front.with(|f| f.as_ref() != Some(&behind_id)));
    let toast = move || item().1;
    let animate = move || t.number(TOAST_ANIMATE) != 0.0 && !reduce_motion();
    let top = move || props.placement.get().top();
    let away = move || {
        if top() {
            "opacity-0 -translate-y-full"
        } else {
            "opacity-0 translate-y-full"
        }
    };
    // Changed in place by `id` (a loading toast becoming its result), its
    // new words are read: it stays mounted, and `nsh/base`'s `Toast` reads
    // its label only as it mounts. The same words shown again are not read.
    let said = stored(untracked(|| announcement(&toast())));
    effect(move || {
        let now_said = announcement(&toast());
        if said.replace(now_said.clone()) != now_said {
            announce_for_accessibility(now_said.to_string());
        }
    });
    let dismiss_id = id.clone();
    let test_ids = untracked(|| TestIds::of(&item().1.options));
    let el = base_toast()
        .transition_status(move || item().2)
        .accessibility_label(move || Some(announcement(&toast())))
        .swipe_direction(move || Some(props.placement.get().swipe(!pointer())))
        .on_dismiss_request(move || dismiss_with(&dismiss_id, None))
        .starting_class(move || animate().then(|| SharedString::from(away())))
        .ending_class(move || {
            animate().then(|| SharedString::from(format!("{} duration-200", away())))
        })
        .swiping_class(move || Some(SharedString::from("transition-none")))
        .transition_all()
        .duration(400.0)
        .child(boxed(t, props, paused, id, behind, &test_ids, item));
    with_test_id(el, &test_ids.toast)
}

/// `el` hidden while its toast is `behind` the front layer.
fn veiled<E: Styled>(el: E, behind: Memo<bool>) -> E {
    el.opacity(move || if behind.get() { 0.0_f32 } else { 1.0 })
        .transition_opacity()
        .duration(400.0)
}

/// A button of a toast, hidden and out of the Tab order while its toast is
/// `behind` the front layer: a stop Tab would land on unseen, where Return
/// would press what the user cannot see. The stack expands for the
/// pointer only (`nsh/base`'s), so those buttons wait for the pointer or
/// for the toasts in front to go.
fn veiled_button<E: Styled + ComponentBuilder>(el: E, behind: Memo<bool>) -> E {
    veiled(el, behind).focusable(move || !behind.get())
}

/// A toast's icon: the spinner's arc when `spins` (a loading toast), its
/// kind's icon otherwise (the app's `renderIcon` for it when given). `id`
/// names the toast.
fn toast_icon(
    t: Theme,
    props: ToasterProps,
    behind: Memo<bool>,
    id: SharedString,
    kind: impl Fn() -> ToastKind + Copy + 'static,
    spins: bool,
) -> AnyElement {
    let side = move || t.length(TOAST_ICON_SIZE);
    if spins {
        return veiled(spinner::arc_view(t, side), behind)
            .app_class(props.icon_class)
            .inline_style(move || props.icon_style.get())
            .into_element();
    }
    if props.render_icon.get_untracked().is_some() {
        // The app's icon in a box of the library's icon's size, made again
        // when the kind changes in place (a toast shown again by `id`). The
        // key names the toast: several toasts of a kind show at once.
        let icon = dynamic(move || match props.render_icon.get() {
            Some(render) => {
                let kind = kind();
                render
                    .render(format!("{id}:{kind:?}"), ToastIcon { kind })
                    .into_element()
            }
            None => {
                icon_view(t, move || kind().icon().unwrap_or(IconName::Info), side).into_element()
            }
        });
        return veiled(view(), behind)
            .flex_shrink_0()
            .size(side)
            .items_center()
            .justify_center()
            .child(icon)
            .app_class(props.icon_class)
            .inline_style(move || props.icon_style.get())
            .into_element();
    }
    let icon = icon_view(t, move || kind().icon().unwrap_or(IconName::Info), side);
    veiled(icon, behind)
        .flex_shrink_0()
        .app_class(props.icon_class)
        .inline_style(move || props.icon_style.get())
        .into_element()
}

/// A toast's box: its look, the "×", the icon, the text and the buttons.
fn boxed(
    t: Theme,
    props: ToasterProps,
    paused: Memo<bool>,
    id: SharedString,
    behind: Memo<bool>,
    test_ids: &TestIds,
    item: impl Fn() -> Item + Copy + 'static,
) -> impl IntoElement {
    let toast = move || item().1;
    let font_size = move || t.length(TOAST_FONT_SIZE);
    let close_shown = move || {
        toast()
            .options
            .close_button
            .unwrap_or_else(|| props.close_button.get())
    };
    let kind = move || toast().options.kind;
    let countdown = countdown(props, paused, id.clone(), item);
    let icon_id = id.clone();
    let (close_id, cancel_id, action_id) = (id.clone(), id.clone(), id);
    let TestIds {
        action: action_test_id,
        cancel: cancel_test_id,
        close: close_test_id,
        ..
    } = test_ids.clone();
    let el = reset_inherited(view())
        .relative()
        .flex_row()
        .items_center()
        .gap(move || t.length(TOAST_GAP))
        .p(move || t.length(TOAST_PADDING))
        .w_full()
        .rounded(move || t.length(TOAST_RADIUS))
        .border(move || t.length(BORDER_WIDTH))
        .border_color(move || t.color(TOAST_BORDER))
        .bg(move || t.color(TOAST))
        .text_color(move || t.color(TOAST_FOREGROUND))
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .style_with(move |s| {
            s.shadow(shadow::box_shadows(
                t,
                shadow::level(t.number(TOAST_SHADOW)),
            ))
        })
        .app_class(props.toast_class)
        .inline_style(move || props.toast_style.get())
        // A layer behind the front one shows no content: screen readers
        // skip its text and buttons as the eye does (the toast keeps its
        // announcement, `nsh/base`'s label).
        .accessibility_elements_hidden(move || behind.get());
    el.child(when(
        move || countdown.with(Option::is_some),
        move || vec![timer(t, props, behind, countdown).into_element()],
    ))
    // The kind's icon: the spinner's arc while loading, a still icon for
    // the other kinds, each made when its branch comes, so a loading toast
    // changed in place shows its new icon upright, not at the angle the
    // spinner stopped at.
    .child(when(move || kind() == ToastKind::Loading, {
        let id = icon_id.clone();
        move || vec![toast_icon(t, props, behind, id.clone(), kind, true)]
    }))
    .child(when(
        move || kind() != ToastKind::Loading && kind().icon().is_some(),
        {
            let id = icon_id.clone();
            move || vec![toast_icon(t, props, behind, id.clone(), kind, false)]
        },
    ))
    .child(
        veiled(view(), behind)
            .flex_col()
            .flex_1()
            .min_w_0()
            // Title and description: parts of one message.
            .gap(move || t.length(SPACING))
            .child(
                text(move || toast().title)
                    .font_weight(medium(t))
                    .app_class(props.title_class)
                    .inline_style(move || Style::from(props.title_style.get())),
            )
            .child(when(
                move || toast().options.description.is_some(),
                move || {
                    vec![
                        text(move || toast().options.description.unwrap_or_default())
                            .text_color(move || t.color(TOAST_DESCRIPTION_FOREGROUND))
                            .app_class(props.description_class)
                            .inline_style(move || Style::from(props.description_style.get()))
                            .into_element(),
                    ]
                },
            )),
    )
    // The buttons: closely related controls, `spacing × 2` apart, one
    // group `toast-gap` from the text.
    .child(when(
        move || {
            let options = toast().options;
            options.cancel.is_some() || options.action.is_some()
        },
        move || {
            let (cancel_id, action_id) = (cancel_id.clone(), action_id.clone());
            let (cancel_test_id, action_test_id) = (cancel_test_id.clone(), action_test_id.clone());
            let cancel = when(
                move || toast().options.cancel.is_some(),
                move || {
                    let id = cancel_id.clone();
                    vec![
                        with_test_id(veiled_button(button(), behind), &cancel_test_id)
                            .size(Size::Xs)
                            .variant(ButtonVariant::Secondary)
                            .on_press(move |_: &_| {
                                let answer = untracked(toast).options.cancel.map(|c| c.id);
                                dismiss_with(&id, answer);
                            })
                            .app_class(props.cancel_class)
                            .inline_style(move || props.cancel_style.get())
                            .child(text(move || {
                                toast().options.cancel.map(|c| c.label).unwrap_or_default()
                            }))
                            .into_element(),
                    ]
                },
            );
            let action = when(
                move || toast().options.action.is_some(),
                move || {
                    let id = action_id.clone();
                    vec![
                        with_test_id(veiled_button(button(), behind), &action_test_id)
                            .size(Size::Xs)
                            .on_press(move |_: &_| {
                                let answer = untracked(toast).options.action.map(|a| a.id);
                                dismiss_with(&id, answer);
                            })
                            .app_class(props.action_class)
                            .inline_style(move || props.action_style.get())
                            .child(text(move || {
                                toast().options.action.map(|a| a.label).unwrap_or_default()
                            }))
                            .into_element(),
                    ]
                },
            );
            vec![
                view()
                    .flex_row()
                    .items_center()
                    .flex_shrink_0()
                    .gap(move || t.length(SPACING) * 2.0)
                    .child(cancel)
                    .child(action)
                    .into_element(),
            ]
        },
    ))
    // Last in the row: the "×" at the top-end corner.
    .child(when(close_shown, move || {
        vec![
            close(
                t,
                props,
                close_id.clone(),
                behind,
                &close_test_id,
                font_size,
            )
            .into_element(),
        ]
    }))
}

/// What a toast's remaining-time bar shows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Countdown {
    /// The share of the time left, from 1 to 0.
    left: f32,
    /// While the time runs: the milliseconds left, over which the bar
    /// shrinks to nothing.
    running: Option<f32>,
}

/// The remaining-time bar of toast `id`: `None` when it shows none (it
/// does not time out, `timer` says no, reduced motion, the terminal).
/// Computed again only as the toast changes phase or content and as its
/// time stops or runs again (`paused`); in between the bar's transition
/// moves it.
fn countdown(
    props: ToasterProps,
    paused: Memo<bool>,
    id: SharedString,
    item: impl Fn() -> Item + 'static,
) -> Memo<Option<Countdown>> {
    computed(move || {
        let (_, shown, status) = item();
        let wanted = shown
            .options
            .timer
            .or_else(|| props.timer.get())
            .unwrap_or(shown.options.action.is_some() || shown.options.cancel.is_some());
        if !wanted || reduce_motion() || is_terminal() {
            return None;
        }
        let paused = paused.get();
        let clock = clock(&id)?;
        let left = clock.left(now());
        let share = if clock.total.is_zero() {
            0.0
        } else {
            (left.as_secs_f64() / clock.total.as_secs_f64()) as f32
        };
        let runs = status == ToastTransitionStatus::Present && !paused && !left.is_zero();
        Some(Countdown {
            left: share,
            running: runs.then_some((left.as_secs_f64() * 1000.0) as f32),
        })
    })
}

/// The remaining-time bar: at the placement's edge, inside the border,
/// clipped by the toast's inner corners; it shrinks toward the inline
/// start with one linear transition per run. Decorative.
fn timer(
    t: Theme,
    props: ToasterProps,
    behind: Memo<bool>,
    countdown: Memo<Option<Countdown>>,
) -> impl IntoElement {
    let top = move || props.placement.get().top();
    let inner_radius = move || px((t.length(TOAST_RADIUS).0 - t.length(BORDER_WIDTH).0).max(0.0));
    // A view's first style does not transition: mounted while the time
    // runs (the stack moved into a dialog), the bar first stands at what
    // is left, then runs from there.
    let ready = signal(false);
    set_timeout(Duration::ZERO, move || ready.set(true));
    // The fill and the height are classes, so `timerClass` changes them.
    let bar = view()
        .app_class(move || {
            Some(
                Classes::new()
                    .push("w-full shrink-0")
                    .length("", "h", t.length(TOAST_TIMER_HEIGHT))
                    .color("", "bg", t.color(TOAST_TIMER))
                    .then(props.timer_class.get()),
            )
        })
        .style_with(move |s| {
            let s = if layout_rtl() {
                s.origin_right()
            } else {
                s.origin_left()
            };
            let s = s.transition_transform();
            match countdown.get() {
                Some(Countdown {
                    running: Some(ms), ..
                }) if ready.get() => s.scale_x(0.0).duration(ms).ease_linear(),
                // Full again (shown again by `id`): it fills over
                // `duration`; otherwise it stands at what is left.
                Some(Countdown {
                    left,
                    running: None,
                }) if left >= 1.0 => s.scale_x(1.0).duration(motion::duration(t)).ease_out(),
                Some(Countdown { left, .. }) => s.scale_x(left).duration(0.0),
                None => s,
            }
        })
        .inline_style(move || props.timer_style.get());
    veiled(view(), behind)
        .absolute()
        .inset_0()
        .rounded(inner_radius)
        .overflow_hidden()
        .flex_col()
        .style_with(move |s| {
            if top() {
                s.justify_start()
            } else {
                s.justify_end()
            }
        })
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .accessibility_elements_hidden(true)
        .child(bar)
}

/// A toast's "×": a borderless icon button, last in the row at its
/// top-end corner, centered on the first line of the text; pulled `spacing`
/// into the padding so the glyph, not its hover fill, lines up with the
/// text's edge.
fn close(
    t: Theme,
    props: ToasterProps,
    id: SharedString,
    behind: Memo<bool>,
    test_id: &Option<SharedString>,
    font_size: impl Fn() -> Points + Copy + 'static,
) -> impl IntoElement {
    let side = move || t.length(TOAST_CLOSE_SIZE);
    let el = with_test_id(nsh_base::button(), test_id)
        .accessibility_label(move || Some(labels::text(Label::Close)))
        .flex_shrink_0()
        .self_start()
        .mt(move || (line_height(font_size()) - side()) / 2.0)
        .me(move || -t.length(SPACING))
        .w(side)
        .h(side)
        .items_center()
        .justify_center()
        .rounded(move || t.length(RADIUS_SM))
        .text_color(move || t.color(TOAST_DESCRIPTION_FOREGROUND))
        .hit_slop(move || hit_slop(t, side()))
        .cursor(Cursor::Default)
        .hover(move |s| {
            s.bg(move || t.color(ACCENT))
                .text_color(move || t.color(TOAST_FOREGROUND))
        })
        // The ring outside it, as the dialog's "×".
        .focus_visible(move |s| {
            focus_ring(
                s.text_color(move || t.color(TOAST_FOREGROUND)),
                t,
                move || t.color(RING).opacity(t.number(RING_OPACITY)),
                None,
            )
        })
        .app_class(props.close_class)
        .inline_style(move || props.close_style.get())
        .on_press(move || dismiss_with(&id, None))
        .opacity(move || if behind.get() { 0.0_f32 } else { 1.0 })
        .focusable(move || !behind.get())
        .child(icon_view(t, || IconName::X, || px(14.0)));
    motion::transition_all(el, t)
}
