//! `Tabs`, `TabsList`, `TabsTrigger` and `TabsContent`: tabs on
//! `nsh/base`'s `Tabs` and `Tab` (one stop of the keyboard focus, the
//! arrows, Home and End, the tablist and tab roles and their states for
//! screen readers). `nsh/base` holds no value and no content: `Tabs` holds
//! the value, `TabsContent` the panels, and the list an indicator that
//! travels to the selected trigger. A `TabsClose` in a trigger makes it
//! closable (`onClose`). API: `docs/components/tabs.md`.

use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use nsh_base::{
    radio as base_radio, radio_group as base_radio_group, tab as base_tab, tabs as base_tabs,
    terminal::is_terminal,
};
use nsh_core::{
    element::{LayoutTransition, Spring, Style, TextPartStyle, after_render},
    geometry::Axis,
    keymap::When,
    prelude::*,
};

use crate::{
    components::button::{BUTTON_GHOST_HOVER, content_gap},
    foundation::{
        class::Classes,
        focus::focus_ring,
        icon::{IconName, icon_size_token, icon_view, provide_icon_size, provide_text_color},
        labels::{self, Label},
        motion,
        press::{PressEvent, Reports, press_by},
        shadow,
        size::{Size, pointer},
        typography::{font_size_token, label_or_as_is, line_height, medium},
    },
    theme::{
        TRANSPARENT, Token, kind,
        seeds::SPACING,
        semantic::{
            ACCENT, BACKGROUND, BORDER, BORDER_WIDTH, CONTROL_HEIGHT_LG, CONTROL_HEIGHT_MD,
            CONTROL_HEIGHT_SM, CONTROL_HEIGHT_TOUCH_LG, CONTROL_HEIGHT_TOUCH_MD,
            CONTROL_HEIGHT_TOUCH_SM, CONTROL_HEIGHT_TOUCH_XS, CONTROL_HEIGHT_XS, FOREGROUND, INPUT,
            MUTED, MUTED_FOREGROUND, OPACITY_DISABLED, RADIUS_LG, RADIUS_SM, RING, RING_OPACITY,
            RING_WIDTH, SCALE_ACTIVE_SM,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The space between the list and the panels.
    TABS_GAP: Length = "tabs-gap" => |t| t.length(SPACING) * 2.0,
    /// The list's fill (the `default` variant).
    TABS_LIST: Color = "tabs-list" => |t| t.color(MUTED),
    /// The list's corner radius (the `default` variant).
    TABS_LIST_RADIUS: Length = "tabs-list-radius" => |t| t.length(RADIUS_LG),
    /// The space between the list's edge and its triggers, even on every
    /// side (`spacing` × 0.5: the selected trigger sits in the track as a
    /// `sm` control in a `md` one, its corners `radius-md` in `radius-lg`).
    TABS_LIST_PADDING: Length = "tabs-list-padding" => |t| t.length(SPACING) * 0.5,
    /// An extra small list's height.
    TABS_LIST_HEIGHT_XS: Length = "tabs-list-height-xs" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_XS), t.length(CONTROL_HEIGHT_TOUCH_XS)),
    /// A small list's height.
    TABS_LIST_HEIGHT_SM: Length = "tabs-list-height-sm" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_SM), t.length(CONTROL_HEIGHT_TOUCH_SM)),
    /// A medium list's height.
    TABS_LIST_HEIGHT_MD: Length = "tabs-list-height-md" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_MD), t.length(CONTROL_HEIGHT_TOUCH_MD)),
    /// A large list's height (`h-9`).
    TABS_LIST_HEIGHT_LG: Length = "tabs-list-height-lg" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_LG), t.length(CONTROL_HEIGHT_TOUCH_LG)),
    /// A trigger's corner radius: concentric with the list's. Drawn between
    /// 0 and half the trigger's height.
    TABS_TRIGGER_RADIUS: Length = "tabs-trigger-radius" => |t| t.length(TABS_LIST_RADIUS) - t.length(TABS_LIST_PADDING),
    /// A trigger's horizontal padding (`px-2`).
    TABS_TRIGGER_PADDING_X: Length = "tabs-trigger-padding-x" => |t| t.length(SPACING) * 2.0,
    /// A trigger's text and icon at rest: `foreground` at 60 %,
    /// `muted-foreground` in the dark.
    TABS_TRIGGER_FOREGROUND: Color = "tabs-trigger-foreground" => |t| t.light_dark(t.color(FOREGROUND).opacity(0.6), t.color(MUTED_FOREGROUND)),
    /// A trigger's text and icon under the pointer.
    TABS_TRIGGER_HOVER_FOREGROUND: Color = "tabs-trigger-hover-foreground" => |t| t.color(FOREGROUND),
    /// The selected trigger's fill (the `default` variant): `background`,
    /// `input` at 30 % in the dark.
    TABS_TRIGGER_SELECTED: Color = "tabs-trigger-selected" => |t| t.light_dark(t.color(BACKGROUND), t.color(INPUT).opacity(0.3)),
    /// The selected trigger's text and icon.
    TABS_TRIGGER_SELECTED_FOREGROUND: Color = "tabs-trigger-selected-foreground" => |t| t.color(FOREGROUND),
    /// The selected trigger's edge (the `default` variant): none, `input`
    /// in the dark.
    TABS_TRIGGER_SELECTED_BORDER: Color = "tabs-trigger-selected-border" => |t| t.light_dark(TRANSPARENT, t.color(INPUT)),
    /// The selected trigger's shadow level (2: `sm`; the `default` variant).
    TABS_TRIGGER_SELECTED_SHADOW: Number = "tabs-trigger-selected-shadow" => |t| t.value(2.0),
    /// A trigger's edge while it has the keyboard focus.
    TABS_TRIGGER_BORDER_FOCUS: Color = "tabs-trigger-border-focus" => |t| t.color(RING),
    /// The focus ring around a trigger.
    TABS_TRIGGER_RING: Color = "tabs-trigger-ring" => |t| t.color(RING).opacity(t.number(RING_OPACITY)),
    /// The `line` variant's underline under the selected trigger.
    TABS_LINE_INDICATOR: Color = "tabs-line-indicator" => |t| t.color(FOREGROUND),
    /// The `line` variant's underline thickness.
    TABS_LINE_INDICATOR_WIDTH: Length = "tabs-line-indicator-width" => |t| t.px(2.0),
    /// The selected trigger's fill in a vertical `line` list, which marks
    /// it by its own surface (as a sidebar's row) rather than an edge bar.
    TABS_LINE_SELECTED: Color = "tabs-line-selected" => |t| t.color(ACCENT),
    /// The selected trigger's text and icon in a vertical `line` list: a
    /// selected tab's, so a hovered tab (`foreground`) is never darker than
    /// the selected one.
    TABS_LINE_SELECTED_FOREGROUND: Color = "tabs-line-selected-foreground" => |t| t.color(TABS_TRIGGER_SELECTED_FOREGROUND),
    /// The selected tab's fill in an `enclosed` list, which joins it to the
    /// panel under it: the panel's own fill.
    TABS_ENCLOSED_SELECTED: Color = "tabs-enclosed-selected" => |t| t.color(BACKGROUND),
    /// An `enclosed` list's line along its panel side, and the selected
    /// tab's edge on its other sides.
    TABS_ENCLOSED_BORDER: Color = "tabs-enclosed-border" => |t| t.color(BORDER),
    /// A `TabsClose`'s corner radius.
    TABS_CLOSE_RADIUS: Length = "tabs-close-radius" => |t| t.length(RADIUS_SM),
    /// A `TabsClose`'s fill under the pointer.
    TABS_CLOSE_HOVER: Color = "tabs-close-hover" => |t| t.color(BUTTON_GHOST_HOVER),
}

/// A tab list's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum TabsVariant {
    /// A segmented list: a muted track, the selected tab raised on it.
    #[default]
    Default,
    /// Tabs on no fill, the selected one underlined.
    Line,
    /// Folder tabs: tabs on a line along the panels, the selected one
    /// drawn in the panels' fill with an edge on its other sides, so it
    /// joins the panel it shows.
    Enclosed,
}

nsh_core::static_reactive!(TabsVariant: TabsVariant);

/// What a `Tabs` gives the lists, triggers and panels inside it.
#[derive(Clone, Copy)]
struct TabsContext {
    /// The selected value: the app's, else the root's own.
    value: Memo<Option<SharedString>>,
    /// The root's own value, while uncontrolled.
    own: Signal<Option<SharedString>>,
    /// The app sets `value`: a selection waits for it.
    controlled: Memo<bool>,
    orientation: Axis,
    /// A list is a radio group (`role="radiogroup"`): the panels are no
    /// tab panels.
    radio: Signal<bool>,
    /// A list is `enclosed`: it sits on the panels, with no gap.
    enclosed: Signal<bool>,
    cx: Scope<TabsEvent>,
}

impl TabsContext {
    /// Selects `value`, reporting it when it is another.
    fn select(self, value: SharedString) {
        if self.value.get_untracked().as_ref() == Some(&value) {
            return;
        }
        // While controlled, the app's `value` decides: a value it does not
        // take is not kept, so its `defaultValue` still holds if it lets go
        // of `value` later.
        if !self.controlled.get_untracked() {
            self.own.set(Some(value.clone()));
        }
        self.cx.emit(TabsEvent::Change(value));
    }
}

/// What a `TabsList` gives its triggers.
#[derive(Clone, Copy)]
struct ListContext {
    variant: Prop<TabsVariant>,
    size: Prop<Size>,
    /// The list is a radio group: its triggers are radios.
    radio: bool,
    /// The selected trigger, which the list's indicator follows.
    active: Signal<Option<ActiveTab>>,
}

/// The selected trigger of a list, as its indicator needs it.
#[derive(Clone, Copy)]
struct ActiveTab {
    /// The trigger's own number: a trigger clears only its own entry.
    id: u64,
    /// The trigger's element, which the indicator follows.
    target: ElementRef,
    /// Whether the trigger is disabled: the indicator dims with it.
    disabled: Prop<bool>,
}

/// The indicator's travel to another tab: `nsh/base`'s (a 280 ms
/// response, a damping ratio of 0.85), a little springy.
fn indicator_motion() -> LayoutTransition {
    LayoutTransition::spring(Spring::new(280.0).damping_ratio(0.85))
}

/// The props of [`Tabs`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TabsProps {
    /// The selected tab's value (controlled): the app sets it in
    /// `onChange`. Left out, the tabs keep their own, from `defaultValue`.
    pub value: Prop<Option<SharedString>>,
    /// The first value while `value` is left out.
    pub default_value: Prop<Option<SharedString>>,
    /// The list's direction and arrow keys, and the layout: the list above
    /// the panels (`"horizontal"`) or beside them (`"vertical"`). Read when
    /// made.
    #[prop(default = Axis::Horizontal)]
    pub orientation: Prop<Axis>,
    /// The `TabsList` and the `TabsContent` panels, and anything around
    /// them.
    pub children: Prop<Children>,
}

/// The events of a [`Tabs`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum TabsEvent {
    /// The user selected another tab (a press, or an arrow, Home or End
    /// moving the focus to it): its value, which the app makes `value`.
    #[args(value)]
    Change(SharedString),
}

/// Tabs: views of one page, one shown at a time, switched by
/// a row (or column) of tabs. It holds the selected value (the app's
/// `value`, or its own from `defaultValue`), a [`TabsList`] of
/// [`TabsTrigger`]s and the [`TabsContent`] panels, the selected one made.
#[component]
pub fn Tabs(props: TabsProps, cx: Scope<TabsEvent>) -> impl IntoElement {
    let t = theme();
    let orientation = props.orientation.get_untracked();
    let own = signal(props.default_value.get_untracked());
    let value = computed(move || props.value.get().or_else(|| own.get()));
    let enclosed = signal(false);
    provide_context(TabsContext {
        value,
        own,
        controlled: computed(move || props.value.with(Option::is_some)),
        orientation,
        radio: signal(false),
        enclosed,
        cx,
    });
    view()
        .when(orientation == Axis::Horizontal, |v| v.flex_col())
        .when(orientation == Axis::Vertical, |v| v.flex_row())
        .gap(move || {
            if enclosed.get() {
                px(0.0)
            } else {
                t.length(TABS_GAP)
            }
        })
        .child(props.children)
}

/// The props of [`TabsList`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TabsListProps {
    /// Its look: `default` (a segmented list), `line` (underlined
    /// tabs on no fill) or `enclosed` (folder tabs joined to the panel).
    #[prop(default)]
    pub variant: Prop<TabsVariant>,
    /// Its size (`xs`, `sm`, `md`, `lg`): the list's height and the
    /// triggers' text, icon and padding.
    #[prop(default)]
    pub size: Prop<Size>,
    /// What screen readers call the list ("Sections").
    pub accessibility_label: Prop<Option<SharedString>>,
    /// The list's role for screen readers, left out a tab list.
    /// `"radiogroup"` makes it a radio group and its triggers radios (the
    /// selected one checked; the arrows select), for a list that filters
    /// or sets what is on the page rather than switching panels; the
    /// `TabsContent` panels are then no tab panels. Other roles are not
    /// taken. Read when made.
    pub role: Prop<Option<AccessibilityRole>>,
    /// The `TabsTrigger`s, or views around them.
    pub children: Prop<Children>,
}

/// The row (or column) of a [`Tabs`]' triggers: one stop of the keyboard
/// focus, whose arrows move between the tabs and select them. As wide as
/// its content; `class="w-full"` stretches it.
#[component]
pub fn TabsList(props: TabsListProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let tabs = use_context::<TabsContext>();
    let orientation = tabs.map_or(Axis::Horizontal, |c| c.orientation);
    let horizontal = orientation == Axis::Horizontal;
    let active = signal_with(None, SignalEquals::Never);
    let role = props.role.get_untracked();
    let radio = role == Some(AccessibilityRole::Radiogroup);
    if radio && let Some(c) = tabs {
        c.radio.set(true);
    }
    provide_context(ListContext {
        variant: props.variant,
        size: props.size,
        radio,
        active,
    });
    let line = move || props.variant.get() == TabsVariant::Line;
    let enclosed = move || props.variant.get() == TabsVariant::Enclosed;
    if let Some(c) = tabs {
        effect(move || {
            let on = enclosed();
            if c.enclosed.get_untracked() != on {
                c.enclosed.set(on);
            }
        });
    }
    // The look, on whichever `nsh/base` list it is.
    macro_rules! look {
        ($root:expr) => {{
            let root = $root;
            if is_terminal() {
                // `nsh/base`'s terminal look.
                return root.child(props.children).into_element();
            }
            root.flex_shrink_0()
                // `w-fit` (and `h-fit` beside vertical panels): as long as
                // its triggers where the root stretches its children, while a row's
                // `items-center` still centers it (an `align-self` would override
                // the row's alignment). The app's class goes over it.
                .app_class(Some(SharedString::from(if horizontal {
                    "w-fit"
                } else {
                    "w-fit h-fit"
                })))
                .when(horizontal, |v| {
                    v.flex_row()
                        .items_center()
                        .justify_center()
                        .h(move || t.length(list_height_token(props.size.get())))
                })
                .when(!horizontal, |v| v.flex_col().items_stretch())
                // Folder tabs start at the start of their line.
                .style_when(enclosed, |s| s.justify_start())
                .gap(move || if line() { t.length(SPACING) } else { px(0.0) })
                .p(move || list_padding(t, props.variant.get()))
                .rounded(move || {
                    if line() || enclosed() {
                        px(0.0)
                    } else {
                        t.length(TABS_LIST_RADIUS)
                    }
                })
                .bg(move || {
                    if line() || enclosed() {
                        AdaptiveColor::TRANSPARENT
                    } else {
                        t.color(TABS_LIST)
                    }
                })
                // Behind the triggers: drawn before them, the line under
                // the indicator, which covers it at the selected tab.
                .child(dynamic(move || enclosed().then(|| baseline(t, horizontal))))
                .child(indicator(t, active, props.variant, props.size, horizontal))
                .child(props.children)
                .into_element()
        }};
    }
    if radio {
        look!(base_radio_group().accessibility_label(props.accessibility_label))
    } else {
        if role.is_some_and(|r| r != AccessibilityRole::Tablist) {
            #[cfg(debug_assertions)]
            log::warn!("a `TabsList` is a tab list or a radio group: its `role` is ignored");
        }
        look!(
            base_tabs()
                .orientation(Some(orientation))
                .accessibility_label(props.accessibility_label)
        )
    }
}

/// The space between a list's edge and its triggers: none in an
/// `enclosed` list, whose tabs stand on its line.
fn list_padding(t: crate::theme::Theme, variant: TabsVariant) -> Points {
    if variant == TabsVariant::Enclosed {
        px(0.0)
    } else {
        t.length(TABS_LIST_PADDING)
    }
}

/// An `enclosed` list's line along its panel side (under a row, at the
/// end of a column), hidden from screen readers.
fn baseline(t: crate::theme::Theme, horizontal: bool) -> View {
    let line = view()
        .absolute()
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
        .bg(move || t.color(TABS_ENCLOSED_BORDER));
    if horizontal {
        line.left(px(0.0))
            .right(px(0.0))
            .bottom(px(0.0))
            .h(move || t.length(BORDER_WIDTH))
    } else {
        line.top(px(0.0))
            .bottom(px(0.0))
            .right(px(0.0))
            .w(move || t.length(BORDER_WIDTH))
    }
}

/// The view that marks the selected trigger, behind the triggers: the
/// raised segment (`default`), the underline on the list's edge (a `line`
/// row), the fill (a `line` column) or the folder tab (`enclosed`). Along the list it spans the selected
/// trigger, natively placed after each layout, and travels to the next one
/// with a spring (at once with reduced motion); across it, its style
/// places it. Hidden while no trigger is selected, dimmed while the
/// selected one is disabled, and hidden from screen readers.
fn indicator(
    t: crate::theme::Theme,
    active: Signal<Option<ActiveTab>>,
    variant: Prop<TabsVariant>,
    size: Prop<Size>,
    horizontal: bool,
) -> View {
    let line = move || variant.get() == TabsVariant::Line;
    let enclosed = move || variant.get() == TabsVariant::Enclosed;
    // A row's `line` list underlines; every other list has a segment
    // (raised, a `line` column's fill, or a folder tab) where the trigger
    // is.
    let underline = move || line() && horizontal;
    let raised = move || variant.get() == TabsVariant::Default;
    let padding = move || list_padding(t, variant.get());
    // The trigger's height (as `TabsTrigger`'s): the segment's corners are
    // the trigger's.
    let height = move || t.length(list_height_token(size.get())) - padding() * 2.0;
    let corner = move || t.length(TABS_TRIGGER_RADIUS).clamp(px(0.0), height() / 2.0);
    let indicator = view()
        .absolute()
        .pointer_events(PointerEvents::None)
        .accessibility_elements_hidden(true)
        .follow(move || active.with(|a| a.as_ref().map(|a| a.target)))
        .follow_transition(move || (!reduce_motion()).then_some(indicator_motion()))
        .style_when(move || active.with(Option::is_none), |s| s.hidden());
    // Across the list: inside its padding (a segment), or on its bottom
    // edge (an underline).
    let indicator = if horizontal {
        indicator
            .top(move || {
                if underline() {
                    Length::Auto
                } else {
                    padding().into()
                }
            })
            .bottom(move || if underline() { px(0.0) } else { padding() })
            .h(move || {
                if underline() {
                    t.length(TABS_LINE_INDICATOR_WIDTH).into()
                } else {
                    Length::Auto
                }
            })
    } else {
        indicator.left(padding).right(padding)
    };
    let indicator = indicator
        .rounded(move || if underline() { px(0.0) } else { corner() })
        .border(move || {
            if raised() || enclosed() {
                t.length(BORDER_WIDTH)
            } else {
                px(0.0)
            }
        })
        // A folder tab has no corners and no edge on its panel side, where
        // it covers the list's line.
        .style_when(enclosed, move |s| {
            if horizontal {
                s.rounded_b(px(0.0)).border_b(px(0.0))
            } else {
                s.rounded_r(px(0.0)).border_r(px(0.0))
            }
        })
        .border_color(move || {
            if raised() {
                t.color(TABS_TRIGGER_SELECTED_BORDER)
            } else if enclosed() {
                t.color(TABS_ENCLOSED_BORDER)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if underline() {
                t.color(TABS_LINE_INDICATOR)
            } else if line() {
                t.color(TABS_LINE_SELECTED)
            } else if enclosed() {
                t.color(TABS_ENCLOSED_SELECTED)
            } else {
                t.color(TABS_TRIGGER_SELECTED)
            }
        })
        .inline_style(move || {
            let level = if raised() {
                shadow::level(t.number(TABS_TRIGGER_SELECTED_SHADOW))
            } else {
                0
            };
            shadow::shadow(t, level)
        })
        .opacity(move || {
            if active.with(|a| a.as_ref().is_some_and(|a| a.disabled.get())) {
                t.number(OPACITY_DISABLED)
            } else {
                1.0
            }
        });
    motion::transition_all(indicator, t)
}

/// The props of [`TabsTrigger`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TabsTriggerProps {
    /// Its value, unique in its `Tabs`: it is selected while it is the
    /// `Tabs`' value.
    #[prop(default)]
    pub value: Prop<SharedString>,
    /// An icon before the label.
    pub icon: Prop<Option<IconName>>,
    /// No presses, passed over by the arrows, at half opacity.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// What screen readers say, when the children have no text (an
    /// icon-only tab).
    pub accessibility_label: Prop<Option<SharedString>>,
    /// More about the tab, read after its name. A closable tab (with a
    /// `TabsClose`) says "Press Delete to close" when it is left out.
    pub accessibility_description: Prop<Option<SharedString>>,
    /// How far outside its bounds presses still count (none by default:
    /// the triggers of a list touch).
    #[prop(default)]
    pub hit_slop: Prop<EdgeInsets>,
    /// Tailwind classes of the label: the part each string child sits in
    /// (its text takes the label's text classes).
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label part.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Tailwind classes of the icon.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the icon.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// Its label: a string, or anything else.
    pub children: Prop<Children>,
}

/// The events of a [`TabsTrigger`]. Selecting is the root's `onChange`.
#[derive(Debug, Clone, PartialEq, Event)]
pub enum TabsTriggerEvent {
    /// It was pressed (never while `disabled`), selected already or not:
    /// after the root's `onChange`, if the press selected it; not when the
    /// arrows reach it. Where, with which modifier keys, how many clicks
    /// and by which pointer (`null` from the keyboard).
    #[args(event)]
    Press(PressEvent),
    /// It took the keyboard focus (Tab, or an arrow in its list).
    Focus,
    /// It lost the keyboard focus.
    Blur,
    /// The user asked to close it: its `TabsClose` was pressed, the middle
    /// mouse button was released over it, or Delete or Backspace while it
    /// has the keyboard focus (with a `TabsClose` in it, and not while
    /// `disabled`). The app removes the tab, and
    /// selects another if it was the selected one.
    Close,
}

/// What a `TabsTrigger` gives what is inside it: a `TabsClose` registers
/// itself, which makes the tab closable, and reports its press.
#[derive(Clone, Copy)]
struct TriggerContext {
    /// The `TabsClose`s in it.
    closers: Signal<u32>,
    disabled: Prop<bool>,
    size: Memo<Size>,
    cx: Scope<TabsTriggerEvent>,
}

/// One tab of a [`TabsList`]: a press (or the arrows reaching it) selects
/// it. The selected one is raised on the list (`default`) or underlined
/// (`line`). Outside a `Tabs` it is never selected.
#[component]
pub fn TabsTrigger(props: TabsTriggerProps, cx: Scope<TabsTriggerEvent>) -> impl IntoElement {
    provide_text_color();
    let t = theme();
    let tabs = use_context::<TabsContext>();
    let list = use_context::<ListContext>();
    if tabs.is_none() {
        #[cfg(debug_assertions)]
        log::warn!("a `TabsTrigger` is outside a `Tabs`: it is never selected");
    }
    let horizontal = tabs.is_none_or(|c| c.orientation == Axis::Horizontal);
    let size = move || list.map(|l| l.size.get()).unwrap_or_default();
    let variant = move || list.map(|l| l.variant.get()).unwrap_or_default();
    let line = move || variant() == TabsVariant::Line;
    let enclosed = move || variant() == TabsVariant::Enclosed;
    let selected =
        move || tabs.is_some_and(|c| c.value.with(|v| v.as_ref() == Some(&props.value.get())));
    let disabled = move || props.disabled.get();
    // The list's height inside its padding: the band around the selected
    // trigger is as wide above and below as at the ends, so its corners are
    // concentric with the list's.
    let height = move || t.length(list_height_token(size())) - list_padding(t, variant()) * 2.0;
    let font_size = move || t.length(font_size_token(size()));
    let icon_side = move || t.length(icon_size_token(size()));
    // A vertical `line` list marks the selected trigger with a fill (the
    // list's indicator), whose text is a selected tab's.
    let filled = move || selected() && line() && !horizontal;
    let foreground = move || {
        if filled() {
            t.color(TABS_LINE_SELECTED_FOREGROUND)
        } else if selected() {
            t.color(TABS_TRIGGER_SELECTED_FOREGROUND)
        } else {
            t.color(TABS_TRIGGER_FOREGROUND)
        }
    };
    // Under the pointer or held: an unselected enabled tab's text darkens.
    let lit = move || {
        if disabled() || selected() {
            foreground()
        } else {
            t.color(TABS_TRIGGER_HOVER_FOREGROUND)
        }
    };
    provide_icon_size(size);
    // A `TabsClose` inside makes it closable.
    let closers = signal(0u32);
    provide_context(TriggerContext {
        closers,
        disabled: props.disabled,
        size: computed(size),
        cx,
    });
    let closable = move || closers.get() > 0;

    // The list's indicator follows the selected trigger: this one while it
    // is selected.
    let target = element_ref();
    // Delete and Backspace on the focused closable tab close it, as
    // WAI-ARIA's tabs pattern says: the keyboard's way to its `TabsClose`,
    // which is no stop of Tab.
    let focused = signal(false);
    // Also kept outside the reactive graph, for the cleanup, which runs
    // after the trigger's signals are gone.
    let has_focus = Rc::new(Cell::new(false));
    target.on_focus_in({
        let has_focus = has_focus.clone();
        move || {
            has_focus.set(true);
            focused.set(true);
            // An arrow moving the focus to a tab out of a scroll view's
            // sight (a long list in a horizontal scroll view) scrolls it
            // into view, as Tab does: not every platform does it for the
            // focus `nsh/base`'s roving moves. Nearest: a tab that shows
            // already stays where it is.
            target.reveal(
                RevealOptions::default()
                    .vertical(ScrollAlignment::Nearest)
                    .horizontal(ScrollAlignment::Nearest),
            );
        }
    });
    target.on_focus_out({
        let has_focus = has_focus.clone();
        move || {
            has_focus.set(false);
            focused.set(false);
        }
    });
    effect(move || {
        if !focused.get() || !closable() || props.disabled.get() {
            return;
        }
        for key in ["backspace", "delete"] {
            on_key_with(
                key,
                KeyOptions {
                    when: When::NotEditing,
                    repeat: false,
                    for_focus: true,
                    ..Default::default()
                },
                move |_| cx.emit(TabsTriggerEvent::Close),
            );
        }
    });
    let description = move || {
        props
            .accessibility_description
            .get()
            .or_else(|| closable().then(|| labels::text(Label::CloseTabHint)))
    };
    if let Some(l) = list {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let mine = move || {
            l.active
                .with_untracked(|a| a.as_ref().is_some_and(|a| a.id == id))
        };
        effect(move || {
            if selected() {
                l.active.set(Some(ActiveTab {
                    id,
                    target,
                    disabled: props.disabled,
                }));
            } else if mine() {
                l.active.set(None);
            }
        });
        // The list may go first: a strip taken down whole (its triggers
        // made by an `each` in it) disposes its state before their cleanups.
        cleanup(move || {
            if untracked(|| l.active.try_get())
                .flatten()
                .is_some_and(|a| a.id == id)
            {
                l.active.try_set(None);
            }
            // Taken away with the keyboard focus (closed by Delete, or the
            // app removing it): the focus goes on to the tab selected once
            // the update has rendered, the one the app chose in `onClose`
            // (the list's one stop), so the keyboard stays in the list and
            // Delete again closes that one.
            if has_focus.get() {
                after_render(move || {
                    if let Some(next) = l.active.try_get().flatten()
                        && next.id != id
                    {
                        next.target.focus();
                    }
                });
            }
        });
    }

    let select = move || {
        if let Some(c) = tabs
            && !props.disabled.get_untracked()
        {
            c.select(props.value.get_untracked());
        }
    };
    // A press (not the arrows) reaches `onPress`, with its data, after the
    // selection (`foundation::press`).
    let reports = Reports::new(
        move |e| cx.emit(TabsTriggerEvent::Press(e)),
        move |focused| {
            cx.emit(if focused {
                TabsTriggerEvent::Focus
            } else {
                TabsTriggerEvent::Blur
            })
        },
    );
    // The look, on whichever `nsh/base` control the trigger is.
    macro_rules! look {
        ($root:expr) => {{
            let root = reports.listen($root, move || props.disabled.get_untracked());
            if is_terminal() {
                return root
                    .children_each(props.children, |child, _| text("").child(child))
                    .into_element();
            }
            let root = root
                .element_ref(&target)
                .flex_row()
                .items_center()
                // Grows from its content (`flex: 1 1 auto`): a plain `flex-1` relies
                // on a flex item's content minimum (`min-width: auto`), which NSH
                // does not apply, so from 0 a long label would get less than its
                // width in a list as wide as its triggers.
                .when(horizontal, |v| v.flex_auto().justify_center())
                .when(!horizontal, |v| v.justify_start())
                // Folder tabs keep their own width, from the start of the
                // line.
                .style_when(move || enclosed() && horizontal, |s| s.flex_none())
                .gap(move || content_gap(t, size()))
                .h(height)
                .px(move || t.length(TABS_TRIGGER_PADDING_X))
                .rounded(move || t.length(TABS_TRIGGER_RADIUS).clamp(px(0.0), height() / 2.0))
                // A folder tab's corners (and focus ring) are square on
                // its panel side.
                .style_when(enclosed, move |s| {
                    if horizontal {
                        s.rounded_b(px(0.0))
                    } else {
                        s.rounded_r(px(0.0))
                    }
                })
                // An edge of no color, for the focus ring's: the selected look is
                // the list's indicator, behind the trigger.
                .border(move || t.length(BORDER_WIDTH))
                .border_color(AdaptiveColor::TRANSPARENT)
                .text_color(foreground)
                .text_size(font_size)
                .line_height(move || line_height(font_size()))
                .font_weight(medium(t))
                .whitespace_nowrap()
                .hover(move |s| s.text_color(lit))
                // Held: the hover's text (a touch screen's only feedback
                // between the press and its release, which selects). No
                // sink: the indicator behind the selected tab would not
                // sink with it.
                .active(move |s| s.text_color(lit))
                .focus_visible(move |s| {
                    focus_ring(
                        s,
                        t,
                        move || t.color(TABS_TRIGGER_RING),
                        Some(TABS_TRIGGER_BORDER_FOCUS),
                    )
                })
                .disabled_style(move |s| s.opacity(move || t.number(OPACITY_DISABLED)));
            let root = motion::transition_all(root, t)
                .cursor(Cursor::Default)
                // The middle button closes a closable tab, as a browser's
                // and an editor's tabs do (desktops; not while disabled).
                .on_mouse_up(move |e: &MouseEvent| {
                    if e.button == Some(MouseButton::Middle)
                        && closable()
                        && !props.disabled.get_untracked()
                    {
                        cx.emit(TabsTriggerEvent::Close);
                    }
                });

            root.child(dynamic(move || {
                props.icon.get().map(|name| {
                    icon_view(t, move || name, icon_side)
                        .app_class(props.icon_class)
                        .inline_style(move || props.icon_style.get())
                })
            }))
            .children_each(props.children, move |child, _| {
                label_or_as_is(child, || {
                    text("")
                        .app_class(props.label_class)
                        .inline_style(move || Style::from(props.label_style.get()))
                })
            })
            .into_element()
        }};
    }
    if list.is_some_and(|l| l.radio) {
        // One of a set for screen readers: `nsh/base`'s radio, which asks
        // to be checked on a press and when an arrow reaches it.
        look!(
            base_radio()
                .checked(selected)
                .disabled(props.disabled)
                .accessibility_label(props.accessibility_label)
                .hit_slop(props.hit_slop)
                .on_change(move |_: &bool| select())
        )
    } else {
        look!(
            base_tab()
                .selected(selected)
                .disabled(props.disabled)
                .accessibility_label(props.accessibility_label)
                .accessibility_description(description)
                .hit_slop(props.hit_slop)
                .on_press(select)
        )
    }
}

/// The props of [`TabsClose`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TabsCloseProps {
    /// What screen readers call it ("Close", translatable), when the tab's
    /// name should be in it ("Close Report.pdf").
    pub accessibility_label: Prop<Option<SharedString>>,
    /// How far outside its bounds presses still count, closing the tab
    /// (none by default: around it, a press selects the tab). The look
    /// keeps its size.
    #[prop(default)]
    pub hit_slop: Prop<EdgeInsets>,
    /// Tailwind classes of the icon.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the icon.
    #[prop(default)]
    pub icon_style: Prop<Style>,
}

/// The "×" of a closable tab, in its `TabsTrigger`: being there makes the
/// tab closable (Delete and Backspace close it too), and a press on it
/// reports the trigger's `onClose` without selecting the tab. No stop of
/// Tab (the keys close the focused tab); a button for screen readers.
#[component]
pub fn TabsClose(props: TabsCloseProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let trigger = use_context::<TriggerContext>();
    if trigger.is_none() {
        #[cfg(debug_assertions)]
        log::warn!("a `TabsClose` is outside a `TabsTrigger`: it closes nothing");
    }
    if let Some(tr) = trigger {
        tr.closers.update(|n| *n += 1);
        cleanup(move || {
            if let Some(n) = untracked(|| tr.closers.try_get()) {
                tr.closers.try_set(n.saturating_sub(1));
            }
        });
    }
    let size = move || trigger.map_or(Size::Md, |tr| tr.size.get());
    let disabled = move || trigger.is_some_and(|tr| tr.disabled.get());
    let fill = move || {
        if disabled() {
            AdaptiveColor::TRANSPARENT
        } else {
            t.color(TABS_CLOSE_HOVER)
        }
    };
    // As tall as the trigger's icon, its "×" a size smaller.
    let side = move || t.length(icon_size_token(size()));
    let glyph = move || {
        t.length(icon_size_token(size().pick(
            Size::Xs,
            Size::Xs,
            Size::Sm,
            Size::Sm,
        )))
    };
    let el = view()
        .role(AccessibilityRole::Button)
        .optional_label(move || {
            Some(
                props
                    .accessibility_label
                    .get()
                    .unwrap_or_else(|| labels::text(Label::Close)),
            )
        })
        .accessibility_state(move || AccessibilityState {
            disabled: disabled(),
            ..AccessibilityState::default()
        })
        .focusable(false)
        .hit_slop(props.hit_slop)
        .on_press(move || {
            if let Some(tr) = trigger
                && !tr.disabled.get_untracked()
            {
                tr.cx.emit(TabsTriggerEvent::Close);
            }
        })
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(side)
        .rounded(move || t.length(TABS_CLOSE_RADIUS))
        .hover(move |s| s.bg(fill))
        // Held: the hover's fill (a touch screen's only feedback) and a
        // small control's sink.
        .active(move |s| press_by(s.bg(fill), t, SCALE_ACTIVE_SM, disabled))
        .cursor(Cursor::Default)
        .child(
            icon_view(t, || IconName::X, glyph)
                .app_class(props.icon_class)
                .inline_style(move || props.icon_style.get()),
        );
    motion::transition_all(el, t)
}

/// The props of [`TabsContent`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TabsContentProps {
    /// The value of the tab it belongs to.
    #[prop(default)]
    pub value: Prop<SharedString>,
    /// What screen readers call the panel, when its first heading does not
    /// name it.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Its content: made while its tab is selected, released otherwise.
    pub children: Prop<Children>,
}

/// The panel of one tab of a [`Tabs`]: shown, and its content made, while
/// that tab is selected. A stop of Tab after its list, its focus ring
/// inside its edge.
#[component]
pub fn TabsContent(props: TabsContentProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let tabs = use_context::<TabsContext>();
    if tabs.is_none() {
        #[cfg(debug_assertions)]
        log::warn!("a `TabsContent` is outside a `Tabs`: it is never shown");
    }
    let selected = computed(move || {
        tabs.is_some_and(|c| c.value.with(|v| v.as_ref() == Some(&props.value.get())))
    });
    // Beside a radio group it is no tab's panel.
    let radio = move || tabs.is_some_and(|c| c.radio.get());
    let t = theme();
    view()
        // A stop of Tab after the list, as WAI-ARIA's tabs pattern has it: a
        // panel with nothing focusable in it (text, a chart) is still
        // reached, and read, from the keyboard. Its ring is the `ring` view
        // below.
        .focusable(move || !radio())
        .app_class(Some(SharedString::from(PANEL_GROUP)))
        .role(move || {
            if radio() {
                AccessibilityRole::None
            } else {
                AccessibilityRole::TabPanel
            }
        })
        .optional_label(props.accessibility_label)
        .flex_1()
        .flex_col()
        .style_when(move || !selected.get(), |s| s.hidden())
        .child(dynamic(move || selected.get().then_some(props.children)))
        .child(panel_ring(t))
}

/// The group a panel names for its ring.
const PANEL_GROUP: &str = "group/nlb-tabs-content";

/// A panel's focus ring: a view over the panel's content, inside its edge,
/// drawn while the panel has the keyboard's focus. Over the content, not a
/// ring of the panel's own: a ring outside a panel that fills what holds it
/// is clipped there (a card, a scroll view) and crosses an `enclosed` tab
/// above it, and an inset one is covered by the content (a card filling the
/// panel). With a pointer a `ring-width` band of the ring's color, on a
/// touch screen a `border-width` line of `ring` (the edge a control there
/// turns `ring`). Last of the panel's children, taking no layout, no
/// presses and nothing for screen readers.
fn panel_ring(t: crate::theme::Theme) -> View {
    let variant = "group-focus-visible/nlb-tabs-content";
    view()
        .absolute()
        .inset(px(0.0))
        .pointer_events(PointerEvents::None)
        .accessible(false)
        .accessibility_elements_hidden(true)
        .app_class(move || {
            let c = Classes::new().push("border-solid");
            Some(if pointer() {
                c.length(variant, "border", t.length(RING_WIDTH))
                    .color(
                        variant,
                        "border",
                        t.color(RING).opacity(t.number(RING_OPACITY)),
                    )
                    .build()
            } else {
                c.length(variant, "border", t.length(BORDER_WIDTH))
                    .color(variant, "border", t.color(RING))
                    .build()
            })
        })
}

/// The list height token of `size`.
pub fn list_height_token(size: Size) -> Token<kind::Length> {
    size.pick(
        TABS_LIST_HEIGHT_XS,
        TABS_LIST_HEIGHT_SM,
        TABS_LIST_HEIGHT_MD,
        TABS_LIST_HEIGHT_LG,
    )
}
