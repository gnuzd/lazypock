//! `DropdownMenu` and its parts: a dropdown menu on `nsh/base`'s
//! `Menu`, `MenuItem`, `MenuSeparator` and `Submenu` (the popup at the
//! trigger or a sheet on touch screens, the keys, typeahead, submenus,
//! dismissal, the menu roles and their states for screen readers). The
//! library adds the look (`foundation::popup`'s surface, `foundation::menu`'s
//! rows), the item kinds (checkbox, radio, label, shortcut, destructive,
//! inset) and the radio group's value. API:
//! `docs/components/dropdown-menu.md`.

use nsh_base::{
    MenuEvent as BaseMenuEvent, OpenChangeReason, SubmenuEvent as BaseSubmenuEvent,
    menu as base_menu, menu_item as base_item, menu_separator as base_separator,
    submenu as base_submenu, terminal::is_terminal,
};
use nsh_core::{
    element::{ElementRef, Slot, Style, StyleRefinement, TextPartStyle, safe_area},
    prelude::*,
};

use super::{button_group, dialog::OpenState};
use crate::{
    foundation::{
        field,
        icon::{IconName, icon_size_token, icon_view, provide_icon_size, provide_text_color},
        labels::{self, Label},
        menu::{
            MENU_ITEM_DESCRIPTION_FOCUS_FOREGROUND, MENU_ITEM_DESCRIPTION_FONT_SIZE,
            MENU_ITEM_DESCRIPTION_FOREGROUND, MENU_ITEM_DESTRUCTIVE_FOREGROUND, MENU_ITEM_FOCUS,
            MENU_ITEM_FOCUS_FOREGROUND, MENU_ITEM_ICON_FOREGROUND, MENU_MIN_WIDTH, MENU_PADDING,
            MENU_SHEET_PADDING, MENU_SHEET_RADIUS, MENU_SUB_OFFSET, ROW_GROUP, end_lane, highlight,
            item_grows, item_row, menu_as_sheet, menu_size, provide_menu_look, row_icon_color,
            separator, shortcut,
        },
        popup::{
            self, CloseFocus, POPOVER_BORDER, POPOVER_MARGIN, POPOVER_OFFSET, set_popup_style,
        },
        size::Size,
        trigger,
        typography::{line_height, medium},
    },
    theme::{
        Theme,
        semantic::{BORDER_WIDTH, OPACITY_DISABLED, OVERLAY, POPOVER_FOREGROUND},
        theme,
    },
};

/// The props of [`DropdownMenu`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuProps {
    /// What opens it: usually a `Button`. The menu sets its expanded and
    /// has-popup states, its press and keys, and places the popup against
    /// it.
    pub trigger: Prop<Option<Slot>>,
    /// Open (controlled): the app owns the value and changes it in
    /// `onOpenChange`. Left out, the menu keeps its own state.
    pub open: Prop<Option<bool>>,
    /// Open at first, while `open` is left out.
    #[prop(default)]
    pub default_open: Prop<bool>,
    /// The side of the trigger it goes on (`"bottom"` by default); the
    /// other side when only that one has room.
    #[prop(default)]
    pub placement: Prop<Placement>,
    /// How it lines up with the trigger along that side (`"start"` by
    /// default).
    #[prop(default = Align::Start)]
    pub align: Prop<Align>,
    /// The items' size (`xs`, `sm`, `md`, `lg`): their height, text, icon
    /// and padding.
    #[prop(default)]
    pub size: Prop<Size>,
    /// Tailwind classes of the popup (or sheet): they add to the library's
    /// look (`w-56`) but cannot override what it sets inline (fill, edge,
    /// corners, padding, shadow).
    pub content_class: Prop<Option<SharedString>>,
    /// The inline style of the popup (or sheet), over the library's look
    /// (`{ width: 224 }`).
    #[prop(default)]
    pub content_style: Prop<Style>,
    /// The items (any of this library's menu parts, and the app's own
    /// views), made on each opening.
    #[prop(lazy)]
    pub children: Prop<Children>,
}

/// The events of a [`DropdownMenu`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum DropdownMenuEvent {
    /// The user asks to open or close it (the trigger, a press outside,
    /// Escape or back, an item chosen), with why: set `open` to follow it.
    #[args(open, reason)]
    OpenChange(bool, OpenChangeReason),
    /// It is shown (a sheet once it came in).
    Open,
    /// It is gone, after its exit (whoever closed it).
    Close,
    /// The keyboard focus in it goes back as it closes (Escape or back, an
    /// item chosen, the app closing it; not a press outside, which put the
    /// focus where it pressed), to the trigger unless the app moves it
    /// elsewhere now with a ref's `focus()`, as Radix's `onCloseAutoFocus`
    /// with `preventDefault()`: a trigger the choice disabled, a field to
    /// go on in. An item that moved the focus itself (opened a dialog)
    /// keeps it. Not heard once a choice removed the menu (that item gives
    /// the focus itself), nor from a sheet, which gives no focus back.
    CloseAutoFocus,
}

/// A dropdown menu: a list of commands and settings its
/// `trigger` opens, at the trigger on desktops (a sheet at the bottom on
/// phones). Its items are [`DropdownMenuItem`]s, checkbox and radio items,
/// labels, separators and submenus. The keys move between the items and
/// type ahead; choosing one, a press outside or Escape closes it.
#[component]
pub fn DropdownMenu(props: DropdownMenuProps, cx: Scope<DropdownMenuEvent>) -> impl IntoElement {
    let t = theme();
    provide_menu_look(move || props.size.get());
    // The side the popup went on, for its entrance's slide.
    let side = signal(props.placement.get_untracked());
    let terminal = is_terminal();
    // The open state, the app's or its own: kept here (`nsh/base`'s menu
    // is controlled) so a library `Button` as the trigger, which takes the
    // press itself, can open it too.
    // Each request is reported once, before the state changes (a second
    // one before a controlling app answers is not).
    let state = OpenState::new(props.open, props.default_open);
    let is_open = move || state.get();
    // A sheet gives no focus back (`nsh/base`'s menu does, as a popup).
    let close_focus = CloseFocus::new(is_open, move || {
        if !menu_as_sheet() {
            cx.emit(DropdownMenuEvent::CloseAutoFocus);
        }
    });
    let one = trigger::OnePress::new();
    let change = move |open: bool, reason: OpenChangeReason| {
        if reason == OpenChangeReason::TriggerPress && !one.first() {
            return;
        }
        state.request(open, || {
            cx.emit(DropdownMenuEvent::OpenChange(open, reason));
            close_focus.request(open, reason);
        });
    };
    trigger::provide(
        move || change(!state.get_untracked(), OpenChangeReason::TriggerPress),
        is_open,
    );
    // An item of a `ButtonGroup` (a split button's menu): `nsh/base`'s view
    // around the trigger does not hand it the menu's place in the group,
    // so the menu measures it and gives it to a `Button` there, which
    // joins its neighbors by it.
    let place = button_group::current().map(|g| g.measure());
    if let Some(place) = place {
        button_group::provide_place(place);
    }
    let mut root = base_menu()
        .open(move || Some(is_open()))
        .placement(props.placement)
        .align(props.align)
        .offset(move || t.length(POPOVER_OFFSET))
        .margin(move || t.length(POPOVER_MARGIN))
        .trigger(props.trigger.place(|slot| slot))
        .on_open_change(move |e: &BaseMenuEvent| {
            if let BaseMenuEvent::OpenChange(open, reason) = e {
                change(*open, *reason);
            }
        })
        .on_open(move || cx.emit(DropdownMenuEvent::Open))
        .on_close(move || cx.emit(DropdownMenuEvent::Close))
        .on_position(move |e: &BaseMenuEvent| {
            if let BaseMenuEvent::Position(placement, ..) = e {
                side.set(*placement);
            }
        });
    if let Some(place) = place {
        root = root.on_layout(move |frame: &Bounds<Points>| place.record(frame));
    }
    if !terminal {
        root = root
            .popup_class(props.content_class)
            .popup_starting_class(move || popup::starting_class(side.get(), popup::animate(t)))
            .popup_ending_class(move || popup::ending_class(popup::animate(t)))
            .backdrop_style(move |s| s.bg(move || t.color(OVERLAY)));
        let content_style = props.content_style;
        set_popup_style(&mut root, move || {
            let look = if menu_as_sheet() {
                sheet_look(t)
            } else {
                popup_look(t, side.get(), props.align.get())
            };
            Style::from(look).then(&content_style.get())
        });
    }
    // Made on each opening: counted among the open popups while it is
    // there, so the trigger's tooltip stays hidden over the menu.
    root.child(dynamic(move || {
        untracked(|| {
            popup::hold_open();
            menu_content(close_focus.content(), props.children)
        })
    }))
}

/// A menu's items in the view `content` names, whose focus is the menu's
/// ([`CloseFocus`]).
pub(crate) fn menu_content(content: ElementRef, children: Prop<Children>) -> impl IntoElement {
    view()
        .element_ref(&content)
        .child(dropdown_menu_items().child(children))
}

/// The props of [`DropdownMenuItems`].
#[derive(Debug, Clone, PartialEq, Props)]
pub(crate) struct DropdownMenuItemsProps {
    /// The menu's items.
    pub(crate) children: Prop<Children>,
}

/// A menu's items: a component of their own so that they are not the
/// menu's trigger (`trigger::clear`), as they would be under `nsh/base`'s
/// menu alone (the trigger is under it too). `ContextMenu` makes its items
/// under it as well.
#[component]
pub(crate) fn DropdownMenuItems(
    props: DropdownMenuItemsProps,
    _cx: Scope<NoEvent>,
) -> impl IntoElement {
    provide_text_color();
    popup::inside();
    trigger::clear();
    field::clear();
    props.children
}

/// The menu's popup: the popup surface, `menu-padding` inside, at least
/// `menu-min-width` wide, zooming from the trigger's side where it lines
/// up with the trigger (`align`).
fn popup_look(t: Theme, side: Placement, align: Align) -> StyleRefinement {
    popup::aligned_origin(popup_surface(t), side, align)
}

/// A menu's popup without its scale origin: the popup surface,
/// `menu-padding` inside, at least `menu-min-width` wide.
pub(crate) fn popup_surface(t: Theme) -> StyleRefinement {
    popup::surface(StyleRefinement::default(), t)
        .p(move || t.length(MENU_PADDING))
        .min_w(move || t.length(MENU_MIN_WIDTH))
}

/// The menu's sheet: the popup surface's fill and text, its top corners
/// `menu-sheet-radius`, a top edge, `menu-sheet-padding` inside and the
/// bottom safe area below, no shadow (a drawer's look). No transitions:
/// the sheet comes and goes with `nsh/base`'s motion alone (a slide, the
/// backdrop fading with it), which they would drag
/// ([`popup::still_surface`]).
pub(crate) fn sheet_look(t: Theme) -> StyleRefinement {
    popup::still_surface(StyleRefinement::default(), t)
        .rounded(px(0.0))
        .rounded_t(move || t.length(MENU_SHEET_RADIUS))
        .border(px(0.0))
        .border_t(move || t.length(BORDER_WIDTH))
        .border_color(move || t.color(POPOVER_BORDER))
        .style_with(|s| s.shadow(Vec::<BoxShadow>::new()))
        .p(move || t.length(MENU_SHEET_PADDING))
        .pb(move || t.length(MENU_SHEET_PADDING) + safe_area().bottom)
}

/// A menu item's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PropEnum)]
pub enum MenuItemVariant {
    /// A command.
    #[default]
    Default,
    /// Deletes or leaves something: red text and highlight.
    Destructive,
}

nsh_core::static_reactive!(MenuItemVariant: MenuItemVariant);

/// The row look on `$el` (a builder of `nsh/base`'s `MenuItem`, or a
/// view): its geometry, its text color at rest (`destructive` or the
/// surface's), the highlight while focused or pressed (and `expanded`, a
/// submenu trigger's), the disabled opacity, the group its icons follow.
/// A macro: a component's state looks and a view's are methods of two
/// traits.
macro_rules! row_look {
    ($el:expr, $t:expr, $size:expr, $destructive:expr) => {{
        let (t, size, destructive) = ($t, $size, $destructive);
        if is_terminal() {
            $el
        } else {
            item_row($el, t, move || size.get())
                .text_color(move || {
                    if destructive() {
                        t.color(MENU_ITEM_DESTRUCTIVE_FOREGROUND)
                    } else {
                        t.color(POPOVER_FOREGROUND)
                    }
                })
                .group_named(ROW_GROUP)
                .focus(move |s| highlight(s, t, destructive))
                .active(move |s| highlight(s, t, destructive))
                .expanded(move |s| highlight(s, t, destructive))
                .disabled_style(move |s| s.opacity(move || t.number(OPACITY_DISABLED)))
        }
    }};
}

/// [`row_look!`] on an item kind's root (`nsh/base`'s `MenuItem`).
fn row<B: ComponentBuilder + Styled>(
    el: B,
    t: Theme,
    size: Memo<Size>,
    destructive: impl Fn() -> bool + Copy + 'static,
) -> B {
    row_look!(el, t, size, destructive)
}

/// A row's leading part: its icon (`menu-item-icon-foreground`, the
/// highlight's text color while a `sub_trigger` row is lit), else a blank
/// of the icon's side for an `inset` row (its label lines up with an icon
/// row's), else nothing.
#[allow(clippy::too_many_arguments)]
fn leading(
    t: Theme,
    size: Memo<Size>,
    icon: Prop<Option<IconName>>,
    inset: Prop<bool>,
    class: Prop<Option<SharedString>>,
    style: Prop<Style>,
    destructive: impl Fn() -> bool + Copy + 'static,
    sub_trigger: bool,
) -> AnyElement {
    let side = move || t.length(icon_size_token(size.get()));
    dynamic(move || match icon.get() {
        Some(name) => Some(
            row_icon_color(icon_view(t, move || name, side), t, destructive)
                .when(sub_trigger, |el| lit_by_sub(el, t))
                .app_class(class)
                .inline_style(move || style.get())
                .into_element(),
        ),
        None => inset.get().then(|| blank(t, size).into_element()),
    })
}

/// A blank the side of a row's icon: an `inset` row's leading part, so
/// its label starts where an icon row's does.
fn blank(t: Theme, size: Memo<Size>) -> View {
    let side = move || t.length(icon_size_token(size.get()));
    view().w(side).h(side).flex_shrink_0()
}

/// What a row shows besides its leading icon and its mark: the app's
/// children and the description under its label, with their parts.
#[derive(Clone, Copy)]
struct RowContent {
    children: Prop<Children>,
    label_class: Prop<Option<SharedString>>,
    label_style: Prop<TextPartStyle>,
    description: Prop<Option<SharedString>>,
    description_class: Prop<Option<SharedString>>,
    description_style: Prop<TextPartStyle>,
}

/// Tells the string children of a row apart, so that each child, placed on
/// its own, knows where the row's label is.
static NEXT_TEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A string child of a row and where it is now: one is the same as another
/// when it is the same child.
#[derive(Clone, Copy)]
struct TextAt(u64, Position);

impl PartialEq for TextAt {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

/// A row's children on `el`, in their order, as Radix places an item's: a
/// string in a `label` text, any other element as it is, in a view of its
/// own (not in a text, whose line height would be the element's line).
///
/// - The label (the first string child) takes the room left, cut with an
///   ellipsis; without a string child the first child takes it. The
///   row's `description`, if any, goes under it, the two in one column.
/// - An element before the label is the row's leading part (an icon, a
///   logo): as large as it is, `menu-item-gap` from the label, in the
///   leading icon's color ([`row_icon_color`]: an `Icon` or an app's icon
///   drawn in `currentColor` takes it), as the `icon` prop's.
/// - What comes after the label sits at the row's end, in its lane
///   ([`end_lane`]): a `DropdownMenuShortcut`, a `Badge`, an icon.
fn labels_of<B: ParentElement>(
    el: B,
    content: RowContent,
    destructive: impl Fn() -> bool + Copy + 'static,
    sub_trigger: bool,
) -> B {
    let t = theme();
    // Where the string children are now (the children may change).
    let texts = signal(Vec::<TextAt>::new());
    let label_at = computed(move || texts.get().iter().map(|TextAt(_, at)| at.index()).min());
    el.children_each(content.children, move |child, at| {
        let is_text = child.is_text();
        if is_text {
            let id = NEXT_TEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            texts.update(|v| v.push(TextAt(id, at)));
            // The row's owner may outlive the list's (an item that removes
            // its own menu): the list is gone then, nothing to take out.
            cleanup(move || {
                if let Some(mut v) = texts.try_get() {
                    v.retain(|TextAt(i, _)| *i != id);
                    texts.try_set(v);
                }
            });
        }
        let main = move || match label_at.get() {
            Some(label) => at.index() == label,
            None => at.index() == 0,
        };
        let leading = move || !is_text && label_at.get().is_some_and(|label| at.index() < label);
        let inner = if is_text {
            text("")
                .truncate()
                .app_class(content.label_class)
                .inline_style(move || Style::from(content.label_style.get()))
                .child(child)
                .into_element()
        } else {
            child.into_element()
        };
        let description = move || {
            if is_terminal() || !main() {
                return None;
            }
            content.description.get().map(|words| {
                description_text(t, words, sub_trigger)
                    .app_class(content.description_class)
                    .inline_style(move || Style::from(content.description_style.get()))
            })
        };
        let lane = view()
            .flex_col()
            .style_when(main, |s| s.flex_1().min_w(px(0.0)))
            .style_when(move || !main() && !leading(), move |s| end_lane(s, t))
            .child(inner)
            .child(dynamic(description));
        if is_text {
            return lane.into_element();
        }
        // An element's color: the leading icon's before the label (lit
        // with the row), the row's text after it, as it is around them.
        let lane = leading_color(lane, t, leading, destructive);
        let lane = if sub_trigger {
            lit_by_sub(lane, t)
        } else {
            lane
        };
        lane.into_element()
    })
}

/// The leading part's color on `el` while `leading` holds: the leading
/// icon's (`menu-item-icon-foreground`, a destructive row's text color),
/// the highlight's text color while the row is focused or pressed, as
/// [`row_icon_color`] gives the `icon` prop's. Otherwise `el` takes the
/// row's text color (the highlight's is the row's too).
fn leading_color<E: Styled>(
    el: E,
    t: Theme,
    leading: impl Fn() -> bool + Copy + 'static,
    destructive: impl Fn() -> bool + Copy + 'static,
) -> E {
    let rest = move || {
        if destructive() {
            t.color(MENU_ITEM_DESTRUCTIVE_FOREGROUND)
        } else {
            t.color(MENU_ITEM_ICON_FOREGROUND)
        }
    };
    let lit = move || {
        if destructive() {
            t.color(MENU_ITEM_DESTRUCTIVE_FOREGROUND)
        } else {
            t.color(MENU_ITEM_FOCUS_FOREGROUND)
        }
    };
    el.style_when(leading, move |s| s.text_color(rest))
        .group_focus_within_named(ROW_GROUP, move |s| s.text_color(lit))
        .group_active_named(ROW_GROUP, move |s| s.text_color(lit))
}

/// A row's description on its own line under its label: the
/// `menu-item-description-*` tokens, one line cut with an ellipsis. Part of
/// the row's text, as a shortcut is: screen readers read it with the label.
/// Lit with the row, as its leading icon (`menu-item-description-focus-
/// foreground` while the row is focused or pressed; a submenu's trigger
/// while it is lit, [`lit_by_sub`]): the muted color at rest may not read
/// on the highlight's fill.
fn description_text(t: Theme, words: SharedString, sub_trigger: bool) -> Text {
    let font_size = move || t.length(MENU_ITEM_DESCRIPTION_FONT_SIZE);
    let lit = move || t.color(MENU_ITEM_DESCRIPTION_FOCUS_FOREGROUND);
    let el = text(words)
        .truncate()
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .text_color(move || t.color(MENU_ITEM_DESCRIPTION_FOREGROUND))
        .group_focus_within_named(ROW_GROUP, move |s| s.text_color(lit))
        .group_active_named(ROW_GROUP, move |s| s.text_color(lit));
    if !sub_trigger {
        return el;
    }
    let sub = use_context::<SubTriggerState>();
    let off = move || sub.is_some_and(|s| s.disabled.get());
    el.group_hover_named(ROW_GROUP, move |s| {
        s.text_color(move || {
            if off() {
                t.color(MENU_ITEM_DESCRIPTION_FOREGROUND)
            } else {
                lit()
            }
        })
    })
}

/// The props of [`DropdownMenuItem`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuItemProps {
    /// Its look: `default`, or `destructive` (red text and highlight) for
    /// deleting or leaving.
    #[prop(default)]
    pub variant: Prop<MenuItemVariant>,
    /// An icon before the label.
    pub icon: Prop<Option<IconName>>,
    /// The label starts where an icon's label would, lining up with the
    /// rows that have one.
    #[prop(default)]
    pub inset: Prop<bool>,
    /// Not chosen, skipped by the keys, at half opacity.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Choosing it closes the menu (the default).
    #[prop(default = true)]
    pub close_on_select: Prop<bool>,
    /// What screen readers say and typeahead matches, when the text is not
    /// enough.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// More about it, read after its name.
    pub accessibility_description: Prop<Option<SharedString>>,
    /// What it is for screen readers, when not a menu item (`"link"` for
    /// one that opens a page).
    pub role: Prop<Option<AccessibilityRole>>,
    /// A line under the label that says more about it (what a choice
    /// does), muted and smaller; screen readers read it with the label.
    pub description: Prop<Option<SharedString>>,
    /// Tailwind classes of the description.
    pub description_class: Prop<Option<SharedString>>,
    /// The inline style of the description.
    #[prop(default)]
    pub description_style: Prop<TextPartStyle>,
    /// Tailwind classes of the label: the part each string child sits in.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label part.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Tailwind classes of the icon.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the icon.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// Its content, in order: an element before the label (an icon, a
    /// logo) at the row's start, the label, then what sits at its end (a
    /// `DropdownMenuShortcut`, a `Badge`).
    pub children: Prop<Children>,
}

/// The events of a [`DropdownMenuItem`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum DropdownMenuItemEvent {
    /// It was chosen (a press, Return or Space).
    Select,
}

/// A command of a [`DropdownMenu`]: choosing it reports `onSelect` and
/// closes the menu.
#[component]
pub fn DropdownMenuItem(
    props: DropdownMenuItemProps,
    cx: Scope<DropdownMenuItemEvent>,
) -> impl IntoElement {
    let t = theme();
    let size = menu_size();
    provide_icon_size(move || size.get());
    let destructive = move || props.variant.get() == MenuItemVariant::Destructive;
    let el = base_item()
        .disabled(props.disabled)
        .close_on_select(props.close_on_select)
        .accessibility_label(props.accessibility_label)
        .accessibility_description(props.accessibility_description)
        .role(props.role)
        .on_select(move || cx.emit(DropdownMenuItemEvent::Select));
    let el = item_grows(row(el, t, size, destructive), t, move || size.get()).child(leading(
        t,
        size,
        props.icon,
        props.inset,
        props.icon_class,
        props.icon_style,
        destructive,
        false,
    ));
    labels_of(
        el,
        RowContent {
            children: props.children,
            label_class: props.label_class,
            label_style: props.label_style,
            description: props.description,
            description_class: props.description_class,
            description_style: props.description_style,
        },
        destructive,
        false,
    )
}

/// The box holding a checkable row's check at the row's end
/// (`icon-size-<size>` square, kept while unchecked so the labels and what
/// sits at the end line up), with the app's `indicatorClass` /
/// `indicatorStyle`. Checkbox and radio items draw the same check.
fn check_box(
    t: Theme,
    size: Memo<Size>,
    class: Prop<Option<SharedString>>,
    style: Prop<Style>,
    checked: impl Fn() -> bool + 'static,
) -> View {
    let side = move || t.length(icon_size_token(size.get()));
    let mark = move || checked().then(|| icon_view(t, || IconName::Check, side).into_element());
    view()
        .w(side)
        .h(side)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .accessibility_elements_hidden(true)
        .app_class(class)
        .inline_style(move || style.get())
        .child(dynamic(mark))
}

/// The props of [`DropdownMenuCheckboxItem`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuCheckboxItemProps {
    /// Checked (controlled): the check shows the app's value; choosing the
    /// item asks for the other one with `onChange`.
    #[prop(default)]
    pub checked: Prop<bool>,
    /// Not chosen, skipped by the keys, at half opacity.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Choosing it closes the menu (the default).
    #[prop(default = true)]
    pub close_on_select: Prop<bool>,
    /// What screen readers say and typeahead matches, when the text is not
    /// enough.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// More about it, read after its name.
    pub accessibility_description: Prop<Option<SharedString>>,
    /// An icon before the label, at the row's start.
    pub icon: Prop<Option<IconName>>,
    /// Tailwind classes of the icon.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the icon.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// Tailwind classes of the indicator: the box at its end holding the
    /// check.
    pub indicator_class: Prop<Option<SharedString>>,
    /// The inline style of the indicator.
    #[prop(default)]
    pub indicator_style: Prop<Style>,
    /// A line under the label that says more about it (what a choice
    /// does), muted and smaller; screen readers read it with the label.
    pub description: Prop<Option<SharedString>>,
    /// Tailwind classes of the description.
    pub description_class: Prop<Option<SharedString>>,
    /// The inline style of the description.
    #[prop(default)]
    pub description_style: Prop<TextPartStyle>,
    /// Tailwind classes of the label.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label part.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Its content, in order: an element before the label (an icon, a
    /// logo) at the row's start, the label, then what sits at its end (a
    /// `DropdownMenuShortcut`, a `Badge`).
    pub children: Prop<Children>,
}

/// The events of a [`DropdownMenuCheckboxItem`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum DropdownMenuCheckboxItemEvent {
    /// It was chosen: the value it asks for (the opposite of `checked`).
    #[args(checked)]
    Change(bool),
}

/// A setting on or off in a [`DropdownMenu`], a check at its end while
/// on.
#[component]
pub fn DropdownMenuCheckboxItem(
    props: DropdownMenuCheckboxItemProps,
    cx: Scope<DropdownMenuCheckboxItemEvent>,
) -> impl IntoElement {
    let t = theme();
    let size = menu_size();
    provide_icon_size(move || size.get());
    let checked = props.checked;
    let el = base_item()
        .checked(move || Some(checked.get()))
        .disabled(props.disabled)
        .close_on_select(props.close_on_select)
        .accessibility_label(props.accessibility_label)
        .accessibility_description(props.accessibility_description)
        .on_select(move || {
            cx.emit(DropdownMenuCheckboxItemEvent::Change(
                !checked.get_untracked(),
            ))
        });
    let mark = move || {
        check_box(
            t,
            size,
            props.indicator_class,
            props.indicator_style,
            move || checked.get(),
        )
    };
    checkable(
        el,
        t,
        size,
        mark,
        (props.icon, props.icon_class, props.icon_style),
        RowContent {
            children: props.children,
            label_class: props.label_class,
            label_style: props.label_style,
            description: props.description,
            description_class: props.description_class,
            description_style: props.description_style,
        },
    )
}

/// A checkable row on `el` (`nsh/base`'s `MenuItem`): its icon, its
/// children in their labels, then its `mark` box last, in the end lane
/// ([`end_lane`]) after what sits at the end (a shortcut), as shadcn/ui's
/// indicator at `right-2` with the row's `pr-8`. The row's start is a
/// plain row's: its icon or leading element, else its label. The box is a
/// child of the row, not the content of `nsh/base`'s `indicator` slot,
/// whose place in the row is `nsh/base`'s. In a terminal no mark is made:
/// `nsh/base` draws its own.
fn checkable(
    el: nsh_base::MenuItemElement,
    t: Theme,
    size: Memo<Size>,
    mark: impl FnOnce() -> View,
    (icon, icon_class, icon_style): (
        Prop<Option<IconName>>,
        Prop<Option<SharedString>>,
        Prop<Style>,
    ),
    content: RowContent,
) -> nsh_base::MenuItemElement {
    let el = item_grows(row(el, t, size, || false), t, move || size.get()).child(leading(
        t,
        size,
        icon,
        Prop::from(false),
        icon_class,
        icon_style,
        || false,
        false,
    ));
    let el = labels_of(el, content, || false, false);
    if is_terminal() {
        el
    } else {
        el.child(end_lane(mark(), t))
    }
}

/// What a radio group gives its items.
#[derive(Clone, Copy)]
struct RadioContext {
    value: Prop<Option<SharedString>>,
    cx: Scope<DropdownMenuRadioGroupEvent>,
}

/// The props of [`DropdownMenuRadioGroup`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuRadioGroupProps {
    /// The value of the checked item (controlled): the app sets it in
    /// `onChange`.
    pub value: Prop<Option<SharedString>>,
    /// Its radio items, and labels or separators between them.
    pub children: Prop<Children>,
}

/// The events of a [`DropdownMenuRadioGroup`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum DropdownMenuRadioGroupEvent {
    /// An item was chosen, the checked one too (choosing it again is the
    /// user's answer as well): its value.
    #[args(value)]
    Change(SharedString),
}

/// The value of the [`DropdownMenuRadioItem`]s inside it: one of a set
/// (a sort order, a position).
#[component]
pub fn DropdownMenuRadioGroup(
    props: DropdownMenuRadioGroupProps,
    cx: Scope<DropdownMenuRadioGroupEvent>,
) -> impl IntoElement {
    provide_context(RadioContext {
        value: props.value,
        cx,
    });
    view().flex_col().child(props.children)
}

/// The props of [`DropdownMenuRadioItem`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuRadioItemProps {
    /// What choosing it sets its group's value to.
    #[prop(default)]
    pub value: Prop<SharedString>,
    /// Not chosen, skipped by the keys, at half opacity.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Choosing it closes the menu (the default).
    #[prop(default = true)]
    pub close_on_select: Prop<bool>,
    /// What screen readers say and typeahead matches, when the text is not
    /// enough.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// More about it, read after its name.
    pub accessibility_description: Prop<Option<SharedString>>,
    /// An icon before the label, at the row's start.
    pub icon: Prop<Option<IconName>>,
    /// Tailwind classes of the icon.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the icon.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// Tailwind classes of the indicator: the box at its end holding the
    /// check.
    pub indicator_class: Prop<Option<SharedString>>,
    /// The inline style of the indicator.
    #[prop(default)]
    pub indicator_style: Prop<Style>,
    /// A line under the label that says more about it (what a choice
    /// does), muted and smaller; screen readers read it with the label.
    pub description: Prop<Option<SharedString>>,
    /// Tailwind classes of the description.
    pub description_class: Prop<Option<SharedString>>,
    /// The inline style of the description.
    #[prop(default)]
    pub description_style: Prop<TextPartStyle>,
    /// Tailwind classes of the label.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label part.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Its label.
    pub children: Prop<Children>,
}

/// One choice of a [`DropdownMenuRadioGroup`], a check at its end while
/// it is the group's value (as a checkbox item's: the role tells the
/// two apart). Outside a group it is never checked.
#[component]
pub fn DropdownMenuRadioItem(
    props: DropdownMenuRadioItemProps,
    _cx: Scope<NoEvent>,
) -> impl IntoElement {
    let t = theme();
    let size = menu_size();
    provide_icon_size(move || size.get());
    let group = use_context::<RadioContext>();
    if group.is_none() {
        #[cfg(debug_assertions)]
        log::warn!(
            "a `DropdownMenuRadioItem` is outside a `DropdownMenuRadioGroup`: it is never checked"
        );
    }
    let checked =
        move || group.is_some_and(|g| g.value.with(|v| v.as_ref() == Some(&props.value.get())));
    let el = base_item()
        .role(Some(AccessibilityRole::MenuItemRadio))
        .checked(move || Some(checked()))
        .disabled(props.disabled)
        .close_on_select(props.close_on_select)
        .accessibility_label(props.accessibility_label)
        .accessibility_description(props.accessibility_description)
        .on_select(move || {
            if let Some(g) = group {
                g.cx.emit(DropdownMenuRadioGroupEvent::Change(
                    props.value.get_untracked(),
                ));
            }
        });
    let mark = move || {
        check_box(
            t,
            size,
            props.indicator_class,
            props.indicator_style,
            checked,
        )
    };
    checkable(
        el,
        t,
        size,
        mark,
        (props.icon, props.icon_class, props.icon_style),
        RowContent {
            children: props.children,
            label_class: props.label_class,
            label_style: props.label_style,
            description: props.description,
            description_class: props.description_class,
            description_style: props.description_style,
        },
    )
}

/// The props of [`DropdownMenuLabel`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuLabelProps {
    /// It starts where an icon's label would, lining up with the rows
    /// that have one.
    #[prop(default)]
    pub inset: Prop<bool>,
    /// Its text.
    pub children: Prop<Children>,
}

/// A heading over a group of items: a `header` for screen readers, named by
/// its text, so they can move from group to group; not an item (the keys
/// and typeahead pass it over).
#[component]
pub fn DropdownMenuLabel(props: DropdownMenuLabelProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    let t = theme();
    let size = menu_size();
    let el = if is_terminal() {
        view().flex_row()
    } else {
        item_row(view(), t, move || size.get())
            .text_color(move || t.color(POPOVER_FOREGROUND))
            .font_weight(medium(t))
    };
    el.role(AccessibilityRole::Header)
        .child(dynamic(move || props.inset.get().then(|| blank(t, size))))
        .children_each(props.children, |child, _| {
            text("").flex_1().min_w(px(0.0)).truncate().child(child)
        })
}

/// The props of [`DropdownMenuSeparator`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuSeparatorProps {}

/// A line between groups of items.
#[component]
pub fn DropdownMenuSeparator(
    _props: DropdownMenuSeparatorProps,
    _cx: Scope<NoEvent>,
) -> impl IntoElement {
    let t = theme();
    let el = base_separator();
    if is_terminal() { el } else { separator(el, t) }
}

/// The props of [`DropdownMenuShortcut`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuShortcutProps {
    /// The shortcut: its text (`keymap.label("mod+s")`), or `Kbd`s.
    pub children: Prop<Children>,
}

/// The shortcut at the end of an item, muted and spaced out; screen
/// readers read it with the item.
#[component]
pub fn DropdownMenuShortcut(
    props: DropdownMenuShortcutProps,
    _cx: Scope<NoEvent>,
) -> impl IntoElement {
    let t = theme();
    // A text, so the row's label reads on into it (a view inside a text
    // would be an attachment there).
    shortcut(text(""), t).child(props.children)
}

/// The props of [`DropdownMenuGroup`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuGroupProps {
    /// Its items.
    pub children: Prop<Children>,
}

/// A plain column around items, for structure: no look, no role.
#[component]
pub fn DropdownMenuGroup(props: DropdownMenuGroupProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    view().flex_col().child(props.children)
}

/// The props of [`DropdownMenuSub`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuSubProps {
    /// The item that opens it: a `DropdownMenuSubTrigger`.
    pub trigger: Prop<Option<Slot>>,
    /// Open (controlled), as the app has it; left out, it keeps its own
    /// state.
    pub open: Prop<Option<bool>>,
    /// It does not open; its trigger is dimmed.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// In a sheet: the text of the row that goes back up ("Back" by
    /// default, translated with the library's words).
    pub back_label: Prop<Option<SharedString>>,
    /// Tailwind classes of the box around its items inside its popup: its
    /// width (`w-56`), which the popup takes. Not used in a sheet.
    pub content_class: Prop<Option<SharedString>>,
    /// The inline style of that box (`{ width: 224 }`). Not used in a
    /// sheet.
    #[prop(default)]
    pub content_style: Prop<Style>,
    /// Its items, made as it opens.
    #[prop(lazy)]
    pub children: Prop<Children>,
}

/// The events of a [`DropdownMenuSub`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum DropdownMenuSubEvent {
    /// The user asks to open or close it, with why.
    #[args(open, reason)]
    OpenChange(bool, OpenChangeReason),
}

/// A menu inside a [`DropdownMenu`]: beside its trigger item in a popup,
/// in place of the items in a sheet (a back row first).
#[component]
pub fn DropdownMenuSub(
    props: DropdownMenuSubProps,
    cx: Scope<DropdownMenuSubEvent>,
) -> impl IntoElement {
    let t = theme();
    let size = menu_size();
    let back_label = props.back_label;
    let side = move || t.length(icon_size_token(size.get()));
    let back = item_row(view(), t, move || size.get())
        .text_color(move || t.color(POPOVER_FOREGROUND))
        .active(move |s| highlight(s, t, || false))
        .child(row_icon_color(
            icon_view(t, || IconName::ChevronLeft, side),
            t,
            || false,
        ))
        .child(
            text(move || {
                back_label
                    .get()
                    .unwrap_or_else(|| labels::text(Label::Back))
            })
            .flex_1()
            .truncate(),
        );
    // `nsh/base` makes the app's element in a submenu's `trigger` slot the
    // item (its role, the focus, the keys, `expanded`), so the trigger goes
    // in as it is: the app's `DropdownMenuSubTrigger` is then the item, and
    // a ref the app holds on it focuses it, as an item's ref does. A slot
    // with a look of its own would be an element around the app's, which
    // `nsh/base` would make the item instead.
    // Its trigger is lit while the focus is on it or inside the submenu,
    // and while the submenu is open, never while disabled; it reads that
    // (and whether it is disabled) from here.
    let own_open = signal(false);
    let within = signal(false);
    let root = element_ref();
    root.on_focus_in(move || within.set(true));
    root.on_focus_out(move || within.set(false));
    let (open, disabled) = (props.open, props.disabled);
    let lit = computed(move || {
        !disabled.get() && (within.get() || open.get().unwrap_or_else(|| own_open.get()))
    });
    provide_context(SubTriggerState { disabled, lit });
    // The slot's content is the app's and follows it (a TSX trigger that
    // changes shows the new one); whether there is one decides whether
    // `nsh/base`'s submenu gets a trigger slot, so a trigger given or taken
    // away while the menu is open makes the submenu again (`nsh/base`
    // keeps its menu's items in tree order).
    let has_trigger = computed(move || props.trigger.get().is_some());
    dynamic(move || {
        let trigger = has_trigger
            .get()
            .then(|| untracked(|| props.trigger.get()))
            .flatten()
            .map(|slot| slot.element());
        untracked(|| {
            base_submenu()
                .element_ref(&root)
                .open(props.open)
                .disabled(props.disabled)
                .offset(move || t.length(MENU_SUB_OFFSET))
                .when_some(trigger, |s, trigger| s.trigger(trigger))
                .back(back.clone())
                .on_open_change(move |e: &BaseSubmenuEvent| {
                    let BaseSubmenuEvent::OpenChange(open, reason) = e;
                    // Reported before the state changes.
                    cx.emit(DropdownMenuSubEvent::OpenChange(*open, *reason));
                    if props.open.get_untracked().is_none() {
                        own_open.set(*open);
                    }
                })
                .child(sub_content(
                    props.content_class,
                    props.content_style,
                    props.children,
                ))
        })
    })
}

/// A submenu's items in a column that takes the app's `contentClass` /
/// `contentStyle` while the submenu is a popup: `nsh/base` gives a
/// submenu's popup its menu's class and style, so what a submenu alone
/// has (its width) goes on the box inside, which the popup is as wide as.
/// In a sheet the items span it as the menu's do.
fn sub_content(
    class: Prop<Option<SharedString>>,
    style: Prop<Style>,
    children: Prop<Children>,
) -> View {
    view()
        .flex_col()
        .app_class(move || if menu_as_sheet() { None } else { class.get() })
        .inline_style(move || {
            if menu_as_sheet() {
                Style::default()
            } else {
                style.get()
            }
        })
        .child(children)
}

/// A part of a submenu's trigger item on `el` in the highlight's text
/// color while the item is hovered: the submenu shows it hovered while it
/// is lit (the focus on it or in the submenu, or the submenu open). Never
/// while the submenu is disabled: the pointer passes its trigger by, but
/// over a part of it still hovers the row's group.
fn lit_by_sub<E: Styled>(el: E, t: Theme) -> E {
    let sub = use_context::<SubTriggerState>();
    let off = move || sub.is_some_and(|s| s.disabled.get());
    el.group_hover_named(ROW_GROUP, move |s| {
        s.text_color(move || {
            if off() {
                t.color(MENU_ITEM_ICON_FOREGROUND)
            } else {
                t.color(MENU_ITEM_FOCUS_FOREGROUND)
            }
        })
    })
}

/// What a [`DropdownMenuSub`] tells its trigger: whether it is disabled,
/// and whether it is lit (the focus on it or in the submenu, or the
/// submenu open).
#[derive(Clone, Copy)]
struct SubTriggerState {
    disabled: Prop<bool>,
    lit: Memo<bool>,
}

/// The props of [`DropdownMenuSubTrigger`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DropdownMenuSubTriggerProps {
    /// An icon before the label.
    pub icon: Prop<Option<IconName>>,
    /// The label starts where an icon's label would, lining up with the
    /// rows that have one.
    #[prop(default)]
    pub inset: Prop<bool>,
    /// What screen readers say and typeahead matches, when the text is not
    /// enough.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// A line under the label that says more about it (what a choice
    /// does), muted and smaller; screen readers read it with the label.
    pub description: Prop<Option<SharedString>>,
    /// Tailwind classes of the description.
    pub description_class: Prop<Option<SharedString>>,
    /// The inline style of the description.
    #[prop(default)]
    pub description_style: Prop<TextPartStyle>,
    /// Tailwind classes of the label.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of the label part.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Tailwind classes of the icon.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the icon.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// Its label.
    pub children: Prop<Children>,
}

/// The item that opens a [`DropdownMenuSub`] (its `trigger`), a chevron at
/// its end; highlighted while its submenu is open.
#[component]
pub fn DropdownMenuSubTrigger(
    props: DropdownMenuSubTriggerProps,
    _cx: Scope<NoEvent>,
) -> impl IntoElement {
    let t = theme();
    let size = menu_size();
    provide_icon_size(move || size.get());
    let side = move || t.length(icon_size_token(size.get()));
    // A plain row: `nsh/base` makes the app's element in a submenu's
    // `trigger` slot the item (its role, focus, keys and expanded state),
    // and its `DropdownMenuSub` puts this row there as it is. An item of
    // its own inside would be a second item for screen readers and one of
    // the submenu's own, the first its keys focus on opening.
    // Lit while hovered: it shows itself hovered while its submenu says it
    // is lit, which the pointer over it makes it too (it takes the focus
    // there). Disabled, it is dimmed and never lights, but it keeps the
    // pointer, as a disabled item does: its tooltip (why it is off) shows
    // under it, and `nsh/base`'s submenu, disabled, neither opens nor
    // takes the focus for it.
    let sub = use_context::<SubTriggerState>();
    let disabled = move || sub.is_some_and(|s| s.disabled.get());
    let el = view()
        .optional_label(props.accessibility_label)
        .disabled(disabled)
        .project_hovered(move || sub.is_some_and(|s| s.lit.get()));
    let el = row_look!(el, t, size, || false).hover(move |s| {
        s.bg(move || {
            if disabled() {
                AdaptiveColor::TRANSPARENT
            } else {
                t.color(MENU_ITEM_FOCUS)
            }
        })
        .text_color(move || {
            if disabled() {
                t.color(POPOVER_FOREGROUND)
            } else {
                t.color(MENU_ITEM_FOCUS_FOREGROUND)
            }
        })
    });
    let el = item_grows(el, t, move || size.get()).child(leading(
        t,
        size,
        props.icon,
        props.inset,
        props.icon_class,
        props.icon_style,
        || false,
        true,
    ));
    let el = labels_of(
        el,
        RowContent {
            children: props.children,
            label_class: props.label_class,
            label_style: props.label_style,
            description: props.description,
            description_class: props.description_class,
            description_style: props.description_style,
        },
        || false,
        true,
    );
    if is_terminal() {
        return el;
    }
    // At the end: the label before it takes the room left.
    el.child(end_lane(
        lit_by_sub(
            row_icon_color(icon_view(t, || IconName::ChevronRight, side), t, || false),
            t,
        ),
        t,
    ))
}
