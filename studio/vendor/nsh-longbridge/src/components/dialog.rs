//! `Dialog`: a dialog on `nsh/base`'s `Dialog` (the core's modal:
//! its layer above the window, the focus trap and its return, Escape and
//! back, screen readers). The library adds the open state, the trigger,
//! the overlay and the panel, their motion and the closing, as `nsh/base`'s
//! `Sheet` does on the same modal. `AlertDialog` is drawn by the same
//! parts. API: `docs/components/dialog.md`.

use std::{rc::Rc, time::Duration};

use nsh_base::{OpenChangeReason, dialog as base_modal};
use nsh_core::{
    TouchEvent, TouchPhase,
    element::{Style, TextPartStyle},
    keymap::When,
    prelude::*,
    time::Instant,
};

use super::button::{ButtonEvent, ButtonProps, ButtonVariant, draw as draw_button};
use crate::{
    foundation::{
        field,
        focus::focus_ring,
        icon::{IconName, icon_view, provide_text_color},
        labels::{self, Label},
        motion,
        press::press_by,
        shadow,
        size::{Size, hit_slop},
        trigger,
        typography::{line_height, reset_inherited, semibold},
    },
    theme::{
        Theme, Token, kind,
        seeds::{DURATION, SPACING},
        semantic::{
            BACKGROUND, BORDER, BORDER_WIDTH, FOREGROUND, ICON_SIZE_MD, MUTED_FOREGROUND, OVERLAY,
            RADIUS_LG, RADIUS_XS, RING, RING_OPACITY, SCALE_ACTIVE_SM, TEXT_LG, TEXT_SM,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The panel's fill (`bg-background`).
    DIALOG: Color = "dialog" => |t| t.color(BACKGROUND),
    /// The panel's text.
    DIALOG_FOREGROUND: Color = "dialog-foreground" => |t| t.color(FOREGROUND),
    /// The panel's edge.
    DIALOG_BORDER: Color = "dialog-border" => |t| t.color(BORDER),
    /// The overlay that dims the page behind it.
    DIALOG_OVERLAY: Color = "dialog-overlay" => |t| t.color(OVERLAY),
    /// The panel's corner radius.
    DIALOG_RADIUS: Length = "dialog-radius" => |t| t.length(RADIUS_LG),
    /// The panel's shadow level (4: `lg`).
    DIALOG_SHADOW: Number = "dialog-shadow" => |t| t.value(4.0),
    /// The panel's padding (`p-6`).
    DIALOG_PADDING: Length = "dialog-padding" => |t| t.length(SPACING) * 6.0,
    /// The gap between the panel's parts (`gap-4`).
    DIALOG_GAP: Length = "dialog-gap" => |t| t.length(SPACING) * 4.0,
    /// The room the panel keeps from the window's sides.
    DIALOG_MARGIN: Length = "dialog-margin" => |t| t.length(SPACING) * 4.0,
    /// The panel's widest (`sm:max-w-lg`).
    DIALOG_MAX_WIDTH: Length = "dialog-max-width" => |t| t.length(SPACING) * 128.0,
    /// The gap between the window's top (its safe area) and a panel placed
    /// at the top (`DialogContent`'s `placement="top"`).
    DIALOG_TOP_OFFSET: Length = "dialog-top-offset" => |t| t.length(SPACING) * 24.0,
    /// The gap between a `DialogHeader`'s title and description.
    DIALOG_HEADER_GAP: Length = "dialog-header-gap" => |t| t.length(SPACING) * 2.0,
    /// The gap between a `DialogFooter`'s buttons.
    DIALOG_FOOTER_GAP: Length = "dialog-footer-gap" => |t| t.length(SPACING) * 2.0,
    /// The title's size: Tailwind's `text-lg`.
    DIALOG_TITLE_FONT_SIZE: Length = "dialog-title-font-size" => |t| t.length(TEXT_LG),
    /// The description's size: Tailwind's `text-sm`.
    DIALOG_DESCRIPTION_FONT_SIZE: Length = "dialog-description-font-size" => |t| t.length(TEXT_SM),
    /// The description's text.
    DIALOG_DESCRIPTION_FOREGROUND: Color = "dialog-description-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// How far the close button sits inside the panel's right edge (on the
    /// content's trailing edge, `dialog-padding`, by default) and from its
    /// top to the title's first line, on whose middle it is centered.
    DIALOG_CLOSE_OFFSET: Length = "dialog-close-offset" => |t| t.length(DIALOG_PADDING),
    /// The close button's opacity at rest (1 under the pointer or focused).
    DIALOG_CLOSE_OPACITY: Number = "dialog-close-opacity" => |t| t.value(0.7),
    /// How long the overlay and the panel take to come and go, in
    /// milliseconds.
    DIALOG_DURATION: Number = "dialog-duration" => |t| t.number(DURATION) * 4.0 / 3.0,
    /// Whether dialogs fade and zoom in and out (1) or show and go in one
    /// frame (0).
    DIALOG_ANIMATE: Number = "dialog-animate" => |t| t.value(1.0),
    /// Whether a dialog that a pointer press on its trigger opens grows out
    /// of the point pressed and goes back into it (1), or zooms from its
    /// center as any other (0).
    DIALOG_FROM_PRESS: Number = "dialog-from-press" => |t| t.value(1.0),
    /// The panel's scale at the point pressed, as it starts to grow from
    /// there (`dialog-from-press`).
    DIALOG_FROM_PRESS_SCALE: Number = "dialog-from-press-scale" => |t| t.value(0.2),
}

/// The window width from which a dialog's header is start-aligned and its
/// footer a row (Tailwind's `sm`).
const WIDE: f32 = 640.0;

/// Whether the window is at least Tailwind's `sm` wide (tracked).
pub(crate) fn wide() -> bool {
    window().width >= px(WIDE)
}

/// The easing of a dialog's motion (Tailwind's, as `foundation::motion`).
const EASE: Easing = Easing::Bezier(0.4, 0.0, 0.2, 1.0);

/// The panel's scale as it starts to come from its center (`zoom-in-95`).
const ZOOM_FROM: f32 = 0.95;

/// How long after a pointer went down on the trigger a press on it, while
/// that pointer is still down, is that pointer's (a press from the
/// keyboard later is not).
const POINTER_PRESS: Duration = Duration::from_millis(1000);

/// How long after the pointer came up a press is that pointer's: a
/// pointer's press comes as it comes up, so a press later than this is
/// another one (the keyboard's), even within [`POINTER_PRESS`].
const RELEASED: Duration = Duration::from_millis(250);

/// A pointer that went down on a trigger: where, in the window, when, and
/// when it came up.
#[derive(Clone, Copy)]
struct Down {
    at: Point<Points>,
    down: Instant,
    up: Option<Instant>,
}

/// Where the pointer last went down on a trigger, and when it went down
/// and came up.
#[derive(Clone, Copy)]
struct PointerDown(Stored<Option<Down>>);

impl PointerDown {
    fn new() -> Self {
        Self(stored(None))
    }

    /// Hears a pointer (the mouse, a finger, a pen) go down, come up, or
    /// be taken over by the system (no press then: it is forgotten).
    fn hear(self, e: &TouchEvent) {
        let now = nsh_core::time::now();
        match e.phase {
            TouchPhase::Start => {
                if let Some(point) = e.points.iter().find(|p| p.changed) {
                    self.0.replace(Some(Down {
                        at: point.page,
                        down: now,
                        up: None,
                    }));
                }
            }
            TouchPhase::End => {
                if let Some(down) = self.0.get() {
                    self.0.replace(Some(Down {
                        up: Some(now),
                        ..down
                    }));
                }
            }
            TouchPhase::Cancel => {
                self.0.replace(None);
            }
            TouchPhase::Move => {}
        }
    }

    /// Where the pointer that makes the press now went down: none when the
    /// press is from the keyboard or an assistive technology, which is
    /// also the case of a press that comes well after the pointer came up
    /// (one that went down on the trigger and came up off it pressed
    /// nothing, and the next press is another's).
    fn take(self) -> Option<Point<Points>> {
        let down = self.0.replace(None)?;
        let now = nsh_core::time::now();
        let fresh = match down.up {
            Some(up) => now.saturating_duration_since(up) < RELEASED,
            None => now.saturating_duration_since(down.down) < POINTER_PRESS,
        };
        fresh.then_some(down.at)
    }
}

// The open state, controlled or not, as `nsh/base`'s popups keep it.

/// Whether a layer is open: the app's `open` when it sets one, else its own
/// state (from `defaultOpen`).
#[derive(Clone, Copy)]
pub(crate) struct OpenState {
    controlled: Prop<Option<bool>>,
    own: Signal<bool>,
    /// What was last reported to an app that controls it, until its answer
    /// came: a second request before then is not reported again.
    asked: Stored<Option<bool>>,
    owner: Owner,
}

impl OpenState {
    pub(crate) fn new(open: Prop<Option<bool>>, default_open: Prop<bool>) -> Self {
        Self {
            controlled: open,
            own: signal(default_open.get_untracked()),
            asked: stored(None),
            owner: Owner::current(),
        }
    }

    /// Whether it is open (tracked).
    pub(crate) fn get(self) -> bool {
        self.controlled.get().unwrap_or_else(|| self.own.get())
    }

    pub(crate) fn get_untracked(self) -> bool {
        self.controlled
            .get_untracked()
            .unwrap_or_else(|| self.own.get_untracked())
    }

    /// The user asks for it to be `open`: when that is a change, `report`
    /// runs (the component emits `OpenChange`), then its own state follows
    /// when the app does not control it.
    pub(crate) fn request(self, open: bool, report: impl FnOnce()) {
        if self.asked.get().unwrap_or_else(|| self.get_untracked()) == open {
            return;
        }
        report();
        if self.controlled.get_untracked().is_none() {
            self.own.set(open);
        } else {
            self.asked.replace(Some(open));
            let asked = self.asked;
            self.owner.run(|| {
                after_answer(move || {
                    asked.replace(None);
                })
            });
        }
    }
}

/// A layer's presence and motion (a modal's, a selection bar's): mounted
/// while open and while it goes; `fade` runs 0 → 1 as it comes and 1 → 0
/// as it goes, over its duration (a modal's `dialog-duration`; at once
/// with reduced motion or when it does not animate: `dialog-animate` 0).
#[derive(Clone, Copy)]
pub(crate) struct Presence {
    pub(crate) mounted: Signal<bool>,
    /// On its way out: it takes no presses.
    pub(crate) closing: Signal<bool>,
    pub(crate) fade: AnimatedValue,
    generation: Stored<u64>,
}

/// The tokens a modal's presence moves by: whether it animates (1 / 0)
/// and over how many milliseconds.
#[derive(Clone, Copy)]
pub(crate) struct Motion {
    pub(crate) animate: Token<kind::Number>,
    pub(crate) duration: Token<kind::Number>,
}

impl Motion {
    /// A dialog's: `dialog-animate`, `dialog-duration`.
    pub(crate) const DIALOG: Self = Self {
        animate: DIALOG_ANIMATE,
        duration: DIALOG_DURATION,
    };
}

impl Presence {
    pub(crate) fn new(open: impl Fn() -> bool + 'static, t: Theme, motion: Motion) -> Self {
        Self::with_timing(
            open,
            move || t.number(motion.animate) != 0.0,
            move || t.number(motion.duration),
        )
    }

    /// A presence that moves while `animate` says so, over `ms`
    /// milliseconds (both read as it opens or closes).
    pub(crate) fn with_timing(
        open: impl Fn() -> bool + 'static,
        animate: impl Fn() -> bool + 'static,
        ms: impl Fn() -> f32 + 'static,
    ) -> Self {
        let presence = Self {
            mounted: signal(false),
            closing: signal(false),
            fade: animated_value(0.0),
            generation: stored(0),
        };
        let open = computed(open);
        effect(move || {
            let open = open.get();
            untracked(|| presence.follow(open, animate() && !reduce_motion(), ms().max(0.0)));
        });
        presence
    }

    fn follow(self, open: bool, animate: bool, ms: f32) {
        if open {
            let mounted = self.mounted.get_untracked();
            let closing = self.closing.get_untracked();
            if mounted && !closing {
                return;
            }
            self.next_change();
            if closing {
                // Opened again on its way out: back in from where it is.
                self.closing.set(false);
            } else {
                self.fade.set(if animate { 0.0 } else { 1.0 });
                self.mounted.set(true);
            }
            if animate {
                let _ = self.fade.timing(1.0, ms, EASE);
            } else {
                self.fade.set(1.0);
            }
        } else if self.mounted.get_untracked() && !self.closing.get_untracked() {
            let generation = self.next_change();
            if !animate {
                self.mounted.set(false);
                return;
            }
            self.closing.set(true);
            let finish = move || {
                if self.generation.get() == generation && self.closing.get_untracked() {
                    self.closing.set(false);
                    self.mounted.set(false);
                }
            };
            let end = self.fade.timing(0.0, ms, EASE);
            // Gone when the motion ends (the platform reports it), or after
            // its time, whichever is first.
            spawn(async move {
                if end.await {
                    finish();
                }
            });
            set_timeout(std::time::Duration::from_millis(ms as u64), finish);
        }
    }

    fn next_change(self) -> u64 {
        let next = self.generation.get().wrapping_add(1);
        self.generation.replace(next);
        next
    }
}

/// `open` once the layer is all there (the commit after the one that made
/// its content, so refs inside it name their views), `close` once it is
/// all gone, as `nsh/base`'s popups' lifecycle. A layer gone before it was
/// all there neither opens nor closes.
pub(crate) fn lifecycle(
    shown: impl Fn() -> bool + 'static,
    open: impl Fn() + 'static,
    close: impl Fn() + 'static,
) {
    let open = Rc::new(open);
    let generation = stored(0u64);
    let opened = stored(false);
    let was = stored(false);
    effect(move || {
        let now = shown();
        match (was.replace(now), now) {
            (false, true) => {
                let current = generation.get().wrapping_add(1);
                generation.replace(current);
                let open = open.clone();
                untracked(|| {
                    after_answer(move || {
                        if generation.get() == current {
                            opened.replace(true);
                            untracked(|| open());
                        }
                    })
                });
            }
            (true, false) => {
                generation.replace(generation.get().wrapping_add(1));
                if opened.replace(false) {
                    untracked(&close);
                }
            }
            _ => {}
        }
    });
}

/// What a `Dialog` (or `AlertDialog`) gives the parts inside it.
#[derive(Clone)]
pub(crate) struct DialogContext {
    /// Closes it with `reason` (`DialogClose`, the alert's buttons).
    pub(crate) close: Rc<dyn Fn(OpenChangeReason)>,
    /// An attempt to close it without choosing: the "×", which closes it.
    pub(crate) cancel: Rc<dyn Fn()>,
    /// Escape or back: reported, and closing it as `closeOnEscape` says.
    escape: Rc<dyn Fn()>,
    /// A press on the overlay.
    pub(crate) backdrop: Rc<dyn Fn()>,
    pub(crate) presence: Presence,
    pub(crate) open: OpenState,
    /// The `DialogTitle`'s text, its accessible name.
    pub(crate) title: Signal<Option<ElementRef>>,
    /// The `DialogDescription`'s text, its accessible description.
    pub(crate) description: Signal<Option<ElementRef>>,
    /// The buttons an `AlertDialog` focuses as it opens: its cancel, else
    /// its first action.
    pub(crate) answers: Signal<Vec<Answer>>,
    /// Its trigger asked to open it (`Some`), with where a pointer
    /// pressed it (none from the keyboard), until the panel takes it as it
    /// is made (it grows from there); `None` when the app opened it.
    pub(crate) pressed: Stored<Option<Option<Point<Points>>>>,
    /// The app's point for an opening that is not its trigger's
    /// (`pressPosition`).
    press_position: Prop<Option<Point<Points>>>,
    /// The contents (`DialogContent`, `SheetContent`, …) there now.
    contents: Signal<u32>,
    /// The modal around a content's overlay and panel.
    modal: Rc<dyn Fn(AnyElement) -> AnyElement>,
}

/// One of an `AlertDialog`'s buttons, as it picks the one to focus.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Answer {
    pub(crate) node: ElementRef,
    /// Its `AlertDialogCancel`.
    pub(crate) cancel: bool,
    pub(crate) disabled: Prop<bool>,
    pub(crate) loading: Prop<bool>,
}

impl Answer {
    /// Whether it can take the focus now: neither disabled nor loading.
    fn ready(&self) -> bool {
        !self.disabled.get_untracked() && !self.loading.get_untracked()
    }
}

/// The button an alert focuses as it opens: its Cancel, the choice that
/// loses nothing; without one, its first action that can take the focus.
/// None while its Cancel cannot take it (disabled or loading): the focus
/// never goes to an action past a Cancel.
fn alert_focus(answers: &[Answer]) -> Option<ElementRef> {
    match answers.iter().find(|a| a.cancel) {
        Some(cancel) => cancel.ready().then_some(cancel.node),
        None => answers.iter().find(|a| a.ready()).map(|a| a.node),
    }
}

impl DialogContext {
    /// Where, in the window, the panel being made grows out of: the point
    /// a pointer pressed its trigger at when the trigger opened it (none
    /// from the keyboard), else the app's `pressPosition`. Taken once.
    pub(crate) fn take_pressed(&self) -> Option<Point<Points>> {
        match self.pressed.replace(None) {
            Some(by_trigger) => by_trigger,
            None => self.press_position.get_untracked(),
        }
    }

    /// Closed, or on its way out: its buttons take no more presses, from
    /// the pointer or the keys, so a Return pressed again during the exit
    /// answers nothing twice.
    pub(crate) fn leaving(&self) -> bool {
        !self.open.get_untracked() || self.presence.closing.get_untracked()
    }

    /// A content's overlay and panel (`layers`) in the dialog's modal,
    /// counted as its content while it is there.
    ///
    /// The content makes the modal, not the root: children passed from
    /// TSX are made a commit after the place that holds them, and NSH
    /// gives a dialog's first control the focus in the commit its modal
    /// is made. Made with its content, the modal finds that control
    /// whichever side made it; the dialog opens (`onOpen`, an alert's
    /// focus, its name read from its title) once a content is there.
    pub(crate) fn in_modal(&self, layers: AnyElement) -> AnyElement {
        let contents = self.contents;
        contents.update(|n| *n += 1);
        cleanup(move || {
            if let Some(n) = untracked(|| contents.try_get()) {
                contents.try_set(n.saturating_sub(1));
            }
        });
        (self.modal)(layers)
    }
}

/// The dialog the current component is in.
pub(crate) fn dialog_context() -> Option<DialogContext> {
    use_context::<DialogContext>()
}

/// Escape in a text field of the dialog the current component is in
/// closes the dialog, as Escape elsewhere in it does, rather than only
/// leaving the field: called by the library's text fields (`Input`,
/// `Textarea`, `Combobox`'s), `focused` saying whether the field has the
/// keyboard focus and is not composing with an input method.
///
/// On the desktops and the web a focused text field takes Escape and gives
/// up the focus, and the modal hears only the next one. A key binding of
/// the focused field comes before that (the platforms match the app's
/// keymap first), as `nsh/base`'s `Command` binds its own Escape. A popup
/// open above the dialog (a `Combobox`'s list, a `Popover`, a `Select`)
/// still takes Escape first: the core's binding for it comes after every
/// view's. The phones' fields do nothing with Escape, and their keymaps
/// fire nothing: the modal hears it there already.
pub(crate) fn escape_from_field(focused: impl Fn() -> bool + 'static) {
    let Some(d) = dialog_context() else {
        return;
    };
    let (open, escape) = (d.open, d.escape);
    effect(move || {
        if !open.get() || !focused() {
            return;
        }
        let escape = escape.clone();
        on_key_with(
            "escape",
            KeyOptions {
                when: When::Always,
                ..KeyOptions::default()
            },
            move |_| escape(),
        );
    });
}

/// What a modal root reports: a `Dialog`'s or an `AlertDialog`'s events.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum RootEvent {
    OpenChange(bool, OpenChangeReason),
    Open,
    Close,
    Cancel,
}

/// The props a modal root takes (`Dialog`'s, `AlertDialog`'s).
pub(crate) struct RootProps {
    pub(crate) open: Prop<Option<bool>>,
    pub(crate) default_open: Prop<bool>,
    pub(crate) trigger: Prop<Option<Slot>>,
    pub(crate) close_on_escape: Prop<bool>,
    /// `None`: an alert's overlay never closes it.
    pub(crate) close_on_backdrop_press: Option<Prop<bool>>,
    /// Opening it gives the keyboard focus to its first control (NSH's,
    /// on the desktops and the web); an alert's to its Cancel. False: no
    /// control has it until Tab.
    pub(crate) auto_focus: Prop<bool>,
    pub(crate) accessibility_label: Prop<Option<SharedString>>,
    /// Where, in the window, a pointer pressed what opened it, when that
    /// was not its trigger (`Dialog`'s `pressPosition`); always `None`
    /// for a `Sheet`, which slides in from its edge.
    pub(crate) press_position: Prop<Option<Point<Points>>>,
    /// Toasts show above it while it is the topmost (`Dialog`'s `toasts`).
    pub(crate) toasts: Prop<bool>,
    pub(crate) children: Prop<Children>,
}

/// A modal root: the open state, the trigger and the modal while open (or
/// going), with the context its parts read; it comes and goes as a
/// dialog does (`dialog-animate`, `dialog-duration`).
pub(crate) fn root(
    p: RootProps,
    alert: bool,
    emit: impl Fn(RootEvent) + 'static,
) -> impl IntoElement {
    root_moving(p, alert, Motion::DIALOG, emit)
}

/// [`root`], coming and going by `motion`'s tokens (a `Sheet`'s).
pub(crate) fn root_moving(
    p: RootProps,
    alert: bool,
    motion: Motion,
    emit: impl Fn(RootEvent) + 'static,
) -> impl IntoElement {
    // Not an item of a button group: its trigger and content do not join
    // one it is in (`button_group::clear`).
    crate::components::button_group::clear();
    let t = theme();
    let emit: Rc<dyn Fn(RootEvent)> = Rc::new(emit);
    let open = OpenState::new(p.open, p.default_open);
    let change: Rc<dyn Fn(bool, OpenChangeReason)> = {
        let emit = emit.clone();
        Rc::new(move |next: bool, reason: OpenChangeReason| {
            let emit = emit.clone();
            open.request(next, move || emit(RootEvent::OpenChange(next, reason)));
        })
    };
    let presence = Presence::new(move || open.get(), t, motion);
    let title = signal(None::<ElementRef>);
    let description = signal(None::<ElementRef>);
    let answers = signal(Vec::<Answer>::new());
    let pressed = stored(None::<Option<Point<Points>>>);
    let contents = signal(0u32);
    // The title's text, read once the content is there.
    let title_text = signal(None::<SharedString>);
    {
        let emit_open = emit.clone();
        let emit_close = emit.clone();
        let label = p.accessibility_label;
        let auto_focus = p.auto_focus;
        lifecycle(
            // Open once a content is there too: from TSX it comes a commit
            // after the dialog.
            move || presence.mounted.get() && contents.get() > 0,
            move || {
                if let Some(title) = title.get_untracked() {
                    spawn(async move {
                        let text = title.text_content().await;
                        title_text.set((!text.is_empty()).then(|| text.into()));
                    });
                } else if label.get_untracked().is_none() && cfg!(debug_assertions) {
                    log::warn!(
                        "nsh-longbridge: a dialog without a title and without `accessibilityLabel` has no name for screen readers"
                    );
                }
                if alert {
                    // An alert dialog focuses its Cancel, else its first
                    // action, once (the modal focuses nothing itself). Not
                    // with `autoFocus` false: then no control has the focus.
                    let answers = answers.get_untracked();
                    if answers.is_empty() {
                        if cfg!(debug_assertions) {
                            log::warn!(
                                "nsh-longbridge: an AlertDialog without AlertDialogCancel or AlertDialogAction closes by Escape and the app only"
                            );
                        }
                    } else if auto_focus.get_untracked()
                        && let Some(target) = alert_focus(&answers)
                    {
                        target.focus();
                    }
                }
                emit_open(RootEvent::Open);
            },
            move || emit_close(RootEvent::Close),
        );
    }
    let cancel: Rc<dyn Fn()> = {
        let (emit, change) = (emit.clone(), change.clone());
        Rc::new(move || {
            if !open.get_untracked() {
                return;
            }
            emit(RootEvent::Cancel);
            change(false, OpenChangeReason::Cancel);
        })
    };
    let backdrop: Rc<dyn Fn()> = {
        let (emit, change) = (emit.clone(), change.clone());
        let closes = p.close_on_backdrop_press;
        Rc::new(move || {
            if !open.get_untracked() {
                return;
            }
            emit(RootEvent::Cancel);
            if closes.is_some_and(|c| c.get_untracked()) {
                change(false, OpenChangeReason::BackdropPress);
            }
        })
    };
    let close: Rc<dyn Fn(OpenChangeReason)> = {
        let change = change.clone();
        Rc::new(move |reason| change(false, reason))
    };
    let escape: Rc<dyn Fn()> = {
        let (emit, change) = (emit.clone(), change.clone());
        let close_on_escape = p.close_on_escape;
        Rc::new(move || {
            // None on its way out: the modal hears Escape until it is
            // gone.
            if !open.get_untracked() {
                return;
            }
            emit(RootEvent::Cancel);
            if close_on_escape.get_untracked() {
                change(false, OpenChangeReason::Cancel);
            }
        })
    };
    let modal: Rc<dyn Fn(AnyElement) -> AnyElement> = {
        let escape = escape.clone();
        let label = p.accessibility_label;
        let toasts = p.toasts;
        Rc::new(move |layers: AnyElement| {
            let escape = escape.clone();
            let modal = base_modal()
                .optional_label(move || label.get().or_else(|| title_text.get()))
                .accessibility_described_by(move || description.get())
                .status_bar_translucent(true)
                .animation(ModalAnimation::None)
                .close_on_escape(false)
                .close_on_swipe(false)
                // nsh 0.8.1 has no Dialog::auto_focus (dev-line only): an
                // alert takes the focus on its first control instead.
                .on_cancel(move || escape())
                .child(layers)
                // Toasts show above the topmost dialog, unless it keeps them
                // below it.
                .child(when(
                    move || toasts.get(),
                    crate::components::toast::modal_outlet,
                ));
            if alert {
                modal.role(AccessibilityRole::AlertDialog).into_element()
            } else {
                modal.into_element()
            }
        })
    };
    provide_context(DialogContext {
        close,
        cancel,
        escape,
        backdrop,
        presence,
        open,
        title,
        description,
        answers,
        pressed,
        press_position: p.press_position,
        contents,
        modal,
    });
    // A library `Button` as the trigger takes the press itself.
    let one = trigger::OnePress::new();
    let toggle = change.clone();
    // A press that asks to open it leaves where the pointer went down on
    // the trigger, for the panel to grow from, and that the trigger asked:
    // the app's `pressPosition` is for its other openings. An app that
    // declines the request (keeping `open` false) drops it once it has
    // answered, so its own later opening is not taken for the trigger's.
    let down = PointerDown::new();
    let owner = Owner::current();
    let press = move || {
        let at = down.take();
        if !open.get_untracked() {
            pressed.replace(Some(at));
            owner.run(|| {
                after_answer(move || {
                    if !open.get_untracked() {
                        pressed.replace(None);
                    }
                })
            });
        }
    };
    trigger::provide(
        move || {
            if one.first() {
                press();
                toggle(!open.get_untracked(), OpenChangeReason::TriggerPress)
            }
        },
        move || open.get(),
    );
    let children = p.children;
    view()
        // Pointers going down on the trigger or inside it (a `Button` there
        // takes the press itself), heard here, around the trigger slot: in
        // the nsh releases apps build with (0.7.0), a slot filled from TSX
        // hears no touches until it is placed again, so the first press
        // would find none.
        .on_touch(move |e: &TouchEvent| down.hear(e))
        .child(p.trigger.place(move |trigger| {
            let change = change.clone();
            trigger
                .accessibility_state(move || AccessibilityState {
                    expanded: Some(open.get()),
                    has_popup: true,
                    ..AccessibilityState::default()
                })
                .on_press(move || {
                    if one.first() {
                        press();
                        change(!open.get_untracked(), OpenChangeReason::TriggerPress)
                    }
                })
        }))
        // The content while open (or going): it makes the modal it shows
        // in (`DialogContext::in_modal`).
        .child(when(presence.mounted, move || {
            trigger::clear();
            field::clear();
            vec![children.into_element()]
        }))
}

/// The props of [`Dialog`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DialogProps {
    /// Open (controlled): the app owns the value and changes it in
    /// `onOpenChange`. Left out, the dialog keeps its own state.
    pub open: Prop<Option<bool>>,
    /// Open at first, while `open` is not set.
    #[prop(default)]
    pub default_open: Prop<bool>,
    /// What opens it (a `Button`, usually): pressing it asks to open the
    /// dialog. It is `expanded` while the dialog is open.
    pub trigger: Prop<Option<Slot>>,
    /// Escape and the Android back button close it (default true); either
    /// way `onCancel` hears them.
    #[prop(default = true)]
    pub close_on_escape: Prop<bool>,
    /// A press on the overlay closes it (default true); either way
    /// `onCancel` hears it.
    #[prop(default = true)]
    pub close_on_backdrop_press: Prop<bool>,
    /// Opening it gives the keyboard focus to its first control, on the
    /// desktops and the web (default true). False opens it with no control
    /// focused, until Tab moves the focus in: for a confirmation that
    /// content the user does not control can open (a web page asking to
    /// open a link), so a Return or Space the user was pressing confirms
    /// nothing. Closing still gives the focus back.
    #[prop(default = true)]
    pub auto_focus: Prop<bool>,
    /// Its name for screen readers, when it has no `DialogTitle` or the
    /// title should not be its name; else the title's text.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Where, in the window, a pointer pressed what opens it, when that is
    /// not its trigger: a menu item, a button elsewhere, a command palette's
    /// row (the press's `pagePosition`). A centered panel the app opens
    /// with `open` while this is set grows out of the point and goes back
    /// into it, as one its trigger's press opens (`dialog-from-press`).
    /// Null (the default) when the keyboard, an assistive technology or
    /// the app itself opens it: it zooms from its center. Read as the
    /// panel is made; its trigger's own openings do not use it.
    pub press_position: Prop<Option<Point<Points>>>,
    /// Toasts show above it while it is the topmost open dialog (default
    /// true). False for a dialog toasts must not cover, such as a command
    /// palette at the window's top whose field and results sit where the
    /// stack is: the toasts stay where they would be without it, under its
    /// overlay.
    #[prop(default = true)]
    pub toasts: Prop<bool>,
    /// Its content: usually one `DialogContent`, made on each opening.
    #[prop(lazy)]
    pub children: Prop<Children>,
}

/// The events of a [`Dialog`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum DialogEvent {
    /// The user asks to open or close it, with why: the trigger
    /// (`"triggerPress"`), Escape, back or the "×" (`"cancel"`), the
    /// overlay (`"backdropPress"`), a `DialogClose` (`"select"`). Set
    /// `open` to follow it. Not when the app changes `open`.
    #[args(open, reason)]
    OpenChange(bool, OpenChangeReason),
    /// It is all there: refs inside it name their views, so focusing one
    /// here moves the keyboard focus into it.
    Open,
    /// It is all gone, after its exit (whoever closed it).
    Close,
    /// The user tried to close it without choosing (Escape, back, the
    /// overlay, the "×"), whether or not it closed.
    Cancel,
}

impl From<RootEvent> for DialogEvent {
    fn from(e: RootEvent) -> Self {
        match e {
            RootEvent::OpenChange(open, reason) => DialogEvent::OpenChange(open, reason),
            RootEvent::Open => DialogEvent::Open,
            RootEvent::Close => DialogEvent::Close,
            RootEvent::Cancel => DialogEvent::Cancel,
        }
    }
}

/// A modal window over the app: a panel in the middle of the
/// window over a dimmed overlay. It keeps the keyboard focus and screen
/// readers inside it until it closes, then gives the focus back. Escape,
/// back, the overlay, the "×" and a `DialogClose` close it. Its trigger is
/// a slot; it draws nothing else in place.
#[component]
pub fn Dialog(props: DialogProps, cx: Scope<DialogEvent>) -> impl IntoElement {
    root(
        RootProps {
            open: props.open,
            default_open: props.default_open,
            trigger: props.trigger,
            close_on_escape: props.close_on_escape,
            close_on_backdrop_press: Some(props.close_on_backdrop_press),
            auto_focus: props.auto_focus,
            accessibility_label: props.accessibility_label,
            press_position: props.press_position,
            toasts: props.toasts,
            children: props.children,
        },
        false,
        move |e| cx.emit(DialogEvent::from(e)),
    )
}

/// Where a dialog's panel is in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum DialogPlacement {
    /// In the middle of the window (above a software keyboard).
    #[default]
    Center,
    /// `dialog-top-offset` below the window's top, whatever its height:
    /// a panel whose content changes as the user types (a command
    /// palette, a search) keeps its top where it is.
    Top,
    /// The whole window: no margin, corners, edge or shadow, its padding
    /// inside the safe area. For an editor or a flow that needs the whole
    /// window.
    FullScreen,
}

nsh_core::static_reactive!(DialogPlacement: DialogPlacement);

/// The props of [`DialogContent`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DialogContentProps {
    /// Where the panel is in the window: `center` (the default), `top`, a
    /// fixed distance (`dialog-top-offset`) below the window's top, or
    /// `fullScreen`, the whole window (no margin, corners, edge or shadow).
    #[prop(default)]
    pub placement: Prop<DialogPlacement>,
    /// The "×" button at the panel's top right (default true).
    #[prop(default = true)]
    pub show_close_button: Prop<bool>,
    /// Tailwind classes of the panel, after its own look
    /// (`max-w-[425px]`).
    pub class: Prop<Option<SharedString>>,
    /// The inline style of the panel, after its own look and classes.
    #[prop(default)]
    pub style: Prop<Style>,
    /// Tailwind classes of the overlay behind the panel.
    pub overlay_class: Prop<Option<SharedString>>,
    /// The inline style of the overlay.
    #[prop(default)]
    pub overlay_style: Prop<Style>,
    /// Tailwind classes of the "×" button.
    pub close_class: Prop<Option<SharedString>>,
    /// The inline style of the "×" button.
    #[prop(default)]
    pub close_style: Prop<Style>,
    /// The panel's content: `DialogHeader`, the body, `DialogFooter`.
    pub children: Prop<Children>,
}

/// A dialog's overlay and panel: put it in a `Dialog`, its parts in it.
/// Outside a `Dialog` it draws its panel in place (a preview of the look).
#[component]
pub fn DialogContent(props: DialogContentProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    provide_text_color();
    let t = theme();
    let parts = Parts {
        class: props.class,
        style: props.style,
        overlay_class: props.overlay_class,
        overlay_style: props.overlay_style,
        close_class: props.close_class,
        close_style: props.close_style,
        children: props.children,
    };
    // A `DialogHeader` inside leaves the "×" its room.
    let shown = props.show_close_button;
    provide_context(CloseShown(computed(move || shown.get())));
    let placed = Placed {
        placement: props.placement,
    };
    content_placed(
        t,
        parts,
        props.show_close_button,
        move || t.length(DIALOG_MAX_WIDTH),
        placed,
    )
}

/// Where a content's panel is (`DialogContent`'s `placement`).
#[derive(Clone, Copy)]
struct Placed {
    placement: Prop<DialogPlacement>,
}

impl Placed {
    /// A centered panel (an `AlertDialog`'s).
    fn centered() -> Self {
        Self {
            placement: Prop::from(DialogPlacement::Center),
        }
    }

    /// Filling the window.
    fn full(self) -> bool {
        self.placement.get() == DialogPlacement::FullScreen
    }

    /// At the top.
    fn top(self) -> bool {
        self.placement.get() == DialogPlacement::Top
    }

    /// In the middle, where a panel pressed open grows out of the press.
    fn center(self) -> bool {
        self.placement.get() == DialogPlacement::Center
    }
}

/// Whether the content a part is in shows the "×" (`DialogContent`'s
/// `showCloseButton`, `SheetContent`'s `closeButton`).
#[derive(Clone, Copy)]
pub(crate) struct CloseShown(pub(crate) Memo<bool>);

/// The styled parts of a dialog's content.
#[derive(Clone, Copy)]
pub(crate) struct Parts {
    pub(crate) class: Prop<Option<SharedString>>,
    pub(crate) style: Prop<Style>,
    pub(crate) overlay_class: Prop<Option<SharedString>>,
    pub(crate) overlay_style: Prop<Style>,
    pub(crate) close_class: Prop<Option<SharedString>>,
    pub(crate) close_style: Prop<Style>,
    pub(crate) children: Prop<Children>,
}

/// The overlay and the panel (`AlertDialogContent`'s), centered: the
/// panel at most `max_width` wide, with a "×" while `close_button`.
pub(crate) fn content(
    t: Theme,
    parts: Parts,
    close_button: impl IntoReactive<bool> + 'static,
    max_width: impl Fn() -> Points + Copy + 'static,
) -> AnyElement {
    content_placed(t, parts, close_button, max_width, Placed::centered())
}

/// The overlay and the panel (`DialogContent`'s), where `placed` puts it:
/// the panel at most `max_width` wide unless it fills the window, with a
/// "×" while `close_button`.
fn content_placed(
    t: Theme,
    parts: Parts,
    close_button: impl IntoReactive<bool> + 'static,
    max_width: impl Fn() -> Points + Copy + 'static,
    placed: Placed,
) -> AnyElement {
    let close_button = close_button.into_reactive();
    // Outside a dialog (a preview, a page that shows the look): the panel
    // in place, its buttons closing nothing.
    let Some(d) = dialog_context() else {
        return panel(t, parts, max_width)
            .child(when(
                move || close_button.get(),
                move || close(t, parts, None),
            ))
            .into_element();
    };
    let fade = d.presence.fade;
    let takes = takes_presses(d.presence);
    let overlay_part = overlay_part(&d, parts.overlay_class, parts.overlay_style, move || {
        t.color(DIALOG_OVERLAY)
    });
    // A panel grows out of the press toward the window's middle: one
    // placed elsewhere (as it is made) zooms in place, and one that fills
    // the window only fades (a zoom would show the page around it).
    let pressed = d.take_pressed();
    let (scale, shift) = if untracked(|| placed.full()) {
        let still = fade.interpolate(&[0.0, 1.0], &[1.0, 1.0]);
        (
            still,
            Box::new(|panel| panel) as Box<dyn FnOnce(View) -> View>,
        )
    } else {
        growth(t, fade, pressed.filter(|_| untracked(|| placed.center())))
    };
    let cancel = d.cancel.clone();
    let layer = overlay()
        .inset_0()
        .items_center()
        .justify_center()
        .px(move || t.length(DIALOG_MARGIN))
        // Centered in the room above a software keyboard.
        .pb(keyboard_height)
        // At the top: a fixed distance below the window's top (its safe
        // area), so the panel's top stays put as its height changes.
        .style_when(
            move || placed.top(),
            move |s| {
                s.justify_start()
                    .pt(move || t.length(DIALOG_TOP_OFFSET) + safe_area().top)
            },
        )
        // Filling the window: no margin around the panel, which takes the
        // layer's whole box.
        .style_when(
            move || placed.full(),
            |s| s.items_stretch().justify_start().px(px(0.0)),
        )
        .pointer_events(PointerEvents::BoxNone)
        .child(
            shift(full_screen(
                t,
                fitted(t, panel(t, parts, max_width), placed),
                placed,
            ))
            .bind_opacity(&fade)
            .bind_scale(&scale)
            .pointer_events(takes)
            .child(when(
                move || close_button.get(),
                move || close(t, parts, Some(cancel.clone())),
            )),
        );
    d.in_modal(view().child(overlay_part).child(layer).into_element())
}

/// Whether a modal's parts take presses: not on its way out.
pub(crate) fn takes_presses(presence: Presence) -> impl Fn() -> PointerEvents + Copy + 'static {
    let closing = presence.closing;
    move || {
        if closing.get() {
            PointerEvents::None
        } else {
            PointerEvents::Auto
        }
    }
}

/// The overlay that dims the page behind a modal's panel, in `color`: it
/// fades with the modal's presence and a press on it is a close attempt
/// (`"backdropPress"`). The app's `class` and `style` come last.
pub(crate) fn overlay_part(
    d: &DialogContext,
    class: Prop<Option<SharedString>>,
    style: Prop<Style>,
    color: impl Fn() -> AdaptiveColor + 'static,
) -> impl IntoElement {
    let backdrop = d.backdrop.clone();
    overlay()
        .inset_0()
        .focusable(false)
        .accessible(false)
        .bg(color)
        .bind_opacity(&d.presence.fade)
        .pointer_events(takes_presses(d.presence))
        .app_class(class)
        .inline_style(move || style.get())
        .on_press(move || backdrop())
}

/// How the panel grows as `fade` runs 0 → 1: its scale, and what moves
/// it. Pressed open at `pressed` (`dialog-from-press`), its center starts
/// there at `dialog-from-press-scale` and moves to its place as it grows,
/// so it comes out of what was pressed and goes back into it; else it
/// zooms from 95% in place. Its place is the middle of the window above a
/// software keyboard, where the layer centers it.
fn growth(
    t: Theme,
    fade: AnimatedValue,
    pressed: Option<Point<Points>>,
) -> (AnimatedNode, Box<dyn FnOnce(View) -> View>) {
    let from = pressed.filter(|_| t.number(DIALOG_FROM_PRESS) != 0.0);
    let Some(from) = from else {
        let scale = fade.interpolate(&[0.0, 1.0], &[ZOOM_FROM, 1.0]);
        return (scale, Box::new(|panel| panel));
    };
    let (size, keyboard) = untracked(|| (window(), keyboard_height()));
    let dx = from.x.0 - size.width.0 / 2.0;
    let dy = from.y.0 - (size.height.0 - keyboard.0) / 2.0;
    let start = t.number(DIALOG_FROM_PRESS_SCALE).clamp(0.0, 1.0);
    let scale = fade.interpolate(&[0.0, 1.0], &[start, 1.0]);
    let x = fade.interpolate(&[0.0, 1.0], &[dx, 0.0]);
    let y = fade.interpolate(&[0.0, 1.0], &[dy, 0.0]);
    // Moved before it is scaled, so the move is in the window's points.
    (
        scale,
        Box::new(move |panel| panel.bind_translate_x(&x).bind_translate_y(&y)),
    )
}

/// The panel: its look, then the app's classes and style.
fn panel(t: Theme, parts: Parts, max_width: impl Fn() -> Points + 'static) -> View {
    reset_inherited(view())
        .relative()
        .flex_col()
        .w_full()
        .max_w(max_width)
        .gap(move || t.length(DIALOG_GAP))
        .p(move || t.length(DIALOG_PADDING))
        .rounded(move || t.length(DIALOG_RADIUS))
        .border(move || t.length(BORDER_WIDTH))
        .border_color(move || t.color(DIALOG_BORDER))
        .bg(move || t.color(DIALOG))
        .text_color(move || t.color(DIALOG_FOREGROUND))
        .text_size(move || t.length(TEXT_SM))
        .line_height(move || line_height(t.length(TEXT_SM)))
        .style_with(move |s| {
            s.shadow(shadow::box_shadows(
                t,
                shadow::level(t.number(DIALOG_SHADOW)),
            ))
        })
        .app_class(parts.class)
        .inline_style(move || parts.style.get())
        .child(parts.children)
}

/// `panel` held to the room the window leaves it (`placed` centered or at
/// the top): no taller than the window above a software keyboard, less
/// `dialog-margin` and the safe area at each end (at the top, less
/// `dialog-top-offset` above it), so its header and footer stay on the
/// screen. What it holds past that is cut at its edge: a long body is a
/// `Scroll` with `flex-auto`, which shrinks to the room left between the
/// header and the footer and scrolls (NSH brings a control the keyboard
/// reaches in it into view). The app's `max-h-*` class still wins.
fn fitted(t: Theme, panel: View, placed: Placed) -> View {
    panel
        .max_h(move || room_height(t, placed.top()))
        .overflow_hidden()
}

/// The tallest a panel may be in the window: centered above a software
/// keyboard (`top` false) as the layer centers it, it keeps `dialog-margin`
/// beyond the safe area at its top and beyond the keyboard (else the
/// bottom safe area) at its bottom; at the top, it starts
/// `dialog-top-offset` below the safe area and keeps that margin at its
/// bottom. Never below 0.
fn room_height(t: Theme, top: bool) -> Points {
    let (height, keyboard, safe) = (window().height, keyboard_height(), safe_area());
    let margin = t.length(DIALOG_MARGIN);
    // The keyboard's height takes in the bottom safe area.
    let bottom = height - keyboard.max(safe.bottom) - margin;
    let room = if top {
        bottom - (t.length(DIALOG_TOP_OFFSET) + safe.top)
    } else {
        // Centered in the room above the keyboard: as far up as down.
        let center = (height - keyboard) / 2.0;
        ((center - (safe.top + margin)).min(bottom - center)) * 2.0
    };
    room.max(px(0.0))
}

/// `panel` filling the window while `placed` says so: as tall and wide as
/// the layer, no corners, edge or shadow (it has no surroundings to stand
/// out from), its padding inside the safe area. The app's `class` and
/// `style`, on the panel already, still win over its classes, not over
/// these.
fn full_screen(t: Theme, panel: View, placed: Placed) -> View {
    panel.style_when(
        move || placed.full(),
        move |s| {
            let inside = move |edge: Points| t.length(DIALOG_PADDING) + edge;
            s.flex_1()
                .max_w(Length::Auto)
                .max_h(Length::Auto)
                .rounded(px(0.0))
                .border(px(0.0))
                .style_with(|s| s.shadow(Vec::<BoxShadow>::new()))
                .pt(move || inside(safe_area().top))
                .pb(move || inside(safe_area().bottom))
                .pl(move || inside(safe_area().left))
                .pr(move || inside(safe_area().right))
        },
    )
}

/// The "×" button: an icon at the panel's top right, named "Close": its
/// end on the content's trailing edge (`dialog-close-offset`), centered on
/// the title's first line (`dialog-title-font-size`, the title's line
/// height), so it sits in the header's row rather than above it.
fn close(t: Theme, parts: Parts, cancel: Option<Rc<dyn Fn()>>) -> impl IntoElement {
    let offset = move || t.length(DIALOG_CLOSE_OFFSET);
    let top = move || offset() + (t.length(DIALOG_TITLE_FONT_SIZE) - t.length(ICON_SIZE_MD)) / 2.0;
    close_button(
        t,
        CloseLook {
            class: parts.close_class,
            style: parts.close_style,
            top: Rc::new(top),
            right: Rc::new(offset),
            color: Rc::new(move || t.color(DIALOG_FOREGROUND)),
            opacity: Rc::new(move || t.number(DIALOG_CLOSE_OPACITY)),
        },
        cancel,
    )
}

/// Where a modal's "×" is and how it looks.
pub(crate) struct CloseLook {
    pub(crate) class: Prop<Option<SharedString>>,
    pub(crate) style: Prop<Style>,
    /// From the panel's top edge.
    pub(crate) top: Rc<dyn Fn() -> Points>,
    /// From the panel's right edge.
    pub(crate) right: Rc<dyn Fn() -> Points>,
    pub(crate) color: Rc<dyn Fn() -> AdaptiveColor>,
    /// Its opacity at rest (1 under the pointer or focused).
    pub(crate) opacity: Rc<dyn Fn() -> f32>,
}

/// A modal's "×" button (a `Dialog`'s, a `Sheet`'s): an icon at
/// `icon-size-md` placed by `look`, named "Close"; a press runs `cancel`.
pub(crate) fn close_button(
    t: Theme,
    look: CloseLook,
    cancel: Option<Rc<dyn Fn()>>,
) -> impl IntoElement {
    let side = move || t.length(ICON_SIZE_MD);
    let CloseLook {
        class,
        style,
        top,
        right,
        color,
        opacity,
    } = look;
    let el = nsh_base::button()
        .accessibility_label(move || Some(labels::text(Label::Close)))
        .absolute()
        .top(move || top())
        .right(move || right())
        .w(side)
        .h(side)
        .items_center()
        .justify_center()
        .rounded(move || t.length(RADIUS_XS))
        .text_color(move || color())
        .opacity(move || opacity())
        .hit_slop(move || hit_slop(t, side()))
        .cursor(Cursor::Default)
        .hover(|s| s.opacity(1.0))
        // Held: opaque, and sunk as a small control is (none with reduced
        // motion), so a press shows on a touch screen too, which has no
        // hover to light it first.
        .active(move |s| press_by(s.opacity(1.0), t, SCALE_ACTIVE_SM, || false))
        .focus_visible(move |s| {
            focus_ring(
                s.opacity(1.0),
                t,
                move || t.color(RING).opacity(t.number(RING_OPACITY)),
                None,
            )
        })
        .app_class(class)
        .inline_style(move || style.get())
        .on_press(move || {
            if let Some(cancel) = &cancel {
                cancel();
            }
        })
        .child(icon_view(t, || IconName::X, side));
    motion::transition_all(el, t)
}

/// The props of [`DialogHeader`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DialogHeaderProps {
    /// Its parts: a `DialogTitle` and a `DialogDescription`.
    pub children: Prop<Children>,
}

/// A column holding a dialog's title and description: centered while the
/// window is narrower than 640, start-aligned from 640. Beside the "×" it
/// leaves the button's room and a gap (`spacing × 2`) at its end (at both
/// ends while centered, so it stays centered), so a long title wraps
/// before it rather than under it.
#[component]
pub fn DialogHeader(props: DialogHeaderProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let close = use_context::<CloseShown>().map(|c| c.0);
    let room = move || {
        if close.is_some_and(|c| c.get()) {
            t.length(ICON_SIZE_MD) + t.length(SPACING) * 2.0
        } else {
            px(0.0)
        }
    };
    view()
        .flex_col()
        .gap(move || t.length(DIALOG_HEADER_GAP))
        .style_with(move |s| {
            if wide() {
                s.text_left().pr(room())
            } else {
                s.text_center().px(room())
            }
        })
        .child(props.children)
}

/// The props of [`DialogTitle`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DialogTitleProps {
    /// The title: text.
    pub children: Prop<Children>,
}

/// A dialog's title: its name for screen readers, and a heading.
#[component]
pub fn DialogTitle(props: DialogTitleProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let node = register_title();
    let font_size = move || t.length(DIALOG_TITLE_FONT_SIZE);
    text("")
        .element_ref(&node)
        .role(AccessibilityRole::Header)
        .text_size(font_size)
        // `leading-none`: the line exactly as tall as the text.
        .line_height(font_size)
        .font_weight(semibold(t))
        .child(props.children)
}

/// The ref of the current dialog's title, registered with its dialog
/// while it is there.
pub(crate) fn register_title() -> ElementRef {
    let node = element_ref();
    if let Some(d) = dialog_context() {
        d.title.set(Some(node));
        cleanup(move || {
            // The dialog may go first (taken down whole).
            if untracked(|| d.title.try_get()) == Some(Some(node)) {
                d.title.try_set(None);
            }
        });
    }
    node
}

/// The ref of the current dialog's description, registered with its
/// dialog while it is there.
pub(crate) fn register_description() -> ElementRef {
    let node = element_ref();
    if let Some(d) = dialog_context() {
        d.description.set(Some(node));
        cleanup(move || {
            // The dialog may go first (taken down whole).
            if untracked(|| d.description.try_get()) == Some(Some(node)) {
                d.description.try_set(None);
            }
        });
    }
    node
}

/// The props of [`DialogDescription`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DialogDescriptionProps {
    /// The description: text.
    pub children: Prop<Children>,
}

/// What a dialog is about, under its title: muted text, and the dialog's
/// description for screen readers.
#[component]
pub fn DialogDescription(props: DialogDescriptionProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let node = register_description();
    description(t, node).child(props.children)
}

/// A dialog's description text (`DialogDescription`'s,
/// `AlertDialogDescription`'s).
pub(crate) fn description(t: Theme, node: ElementRef) -> Text {
    let font_size = move || t.length(DIALOG_DESCRIPTION_FONT_SIZE);
    text("")
        .element_ref(&node)
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .text_color(move || t.color(DIALOG_DESCRIPTION_FOREGROUND))
}

/// The props of [`DialogFooter`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DialogFooterProps {
    /// Its buttons.
    pub children: Prop<Children>,
}

/// The row of a dialog's buttons: at the end from 640 wide; narrower, a
/// column with the first button at the bottom, each as wide as the panel.
#[component]
pub fn DialogFooter(props: DialogFooterProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    view()
        .gap(move || t.length(DIALOG_FOOTER_GAP))
        .style_with(|s| {
            if wide() {
                s.flex_row().justify_end()
            } else {
                s.flex_col_reverse()
            }
        })
        .child(props.children)
}

/// The props of [`DialogClose`]: `Button`'s, `outline` by default.
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DialogCloseProps {
    /// Its look (`"outline"` by default).
    #[prop(default = ButtonVariant::Outline)]
    pub variant: Prop<ButtonVariant>,
    /// Its size (`xs`, `sm`, `md`, `lg`).
    #[prop(default)]
    pub size: Prop<Size>,
    /// A square button showing its icon alone; give it an
    /// `accessibilityLabel`.
    #[prop(default)]
    pub icon_only: Prop<bool>,
    /// An icon before the content.
    pub icon: Prop<Option<IconName>>,
    /// An icon after the content.
    pub icon_end: Prop<Option<IconName>>,
    /// Its action is running: a spinner, no presses.
    #[prop(default)]
    pub loading: Prop<bool>,
    /// No presses, at half opacity.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// The app's checks reject it: the destructive edge and ring.
    #[prop(default)]
    pub invalid: Prop<bool>,
    /// What screen readers say, when the content is not enough.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// What pressing it does, for screen readers.
    pub accessibility_hint: Prop<Option<SharedString>>,
    /// Tailwind classes of the label part.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label part.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Tailwind classes of the icons.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the icons.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// The content: its label (a string), or anything else.
    pub children: Prop<Children>,
}

impl DialogCloseProps {
    /// As `Button`'s props.
    pub(crate) fn button(&self) -> ButtonProps {
        ButtonProps {
            variant: self.variant,
            size: self.size,
            icon_only: self.icon_only,
            icon: self.icon,
            icon_end: self.icon_end,
            loading: self.loading,
            disabled: self.disabled,
            invalid: self.invalid,
            accessibility_label: self.accessibility_label,
            accessibility_hint: self.accessibility_hint,
            selected: Default::default(),
            expanded: Default::default(),
            has_popup: Default::default(),
            expandable: Default::default(),
            role: Default::default(),
            hit_slop: Default::default(),
            label_class: self.label_class,
            label_style: self.label_style,
            icon_class: self.icon_class,
            icon_style: self.icon_style,
            children: self.children,
        }
    }
}

/// A `Button` (`outline` by default) that closes its dialog: a press asks
/// to close it (`reason` `"select"`), then reaches `onPress`. On the
/// dialog's way out it takes no presses.
#[component]
pub fn DialogClose(props: DialogCloseProps, cx: Scope<ButtonEvent>) -> impl IntoElement {
    close_with(props, cx)
}

/// A `Button` that closes the modal it is in (`DialogClose`'s,
/// `SheetClose`'s): a press asks to close it (`"select"`), then reaches
/// `onPress`.
pub(crate) fn close_with(props: DialogCloseProps, cx: Scope<ButtonEvent>) -> impl IntoElement {
    let d = dialog_context();
    draw_button(props.button(), None, cx, move |e| {
        if let Some(d) = &d {
            if d.leaving() {
                return;
            }
            (d.close)(OpenChangeReason::Select);
        }
        cx.emit(ButtonEvent::Press(e));
    })
}
