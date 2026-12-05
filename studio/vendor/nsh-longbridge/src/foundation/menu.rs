//! The menu look: what every menu-like list shares (`DropdownMenu`,
//! `ContextMenu`, `Select`'s and `Combobox`'s lists, `Command`):
//! its rows (height, padding, corners, text, the highlight), their icons
//! and checks, separators, shortcuts, group headings, and the
//! sheet a touch screen shows the list in, from the `menu-*` tokens. A
//! list of values (`Select`'s, `Combobox`'s) is drawn by one piece of code
//! ([`list_look!`]). The popup
//! around the rows is the popup surface (`popup`, the `popover-*`
//! tokens). One set of tokens, so a theme that changes `menu-item-focus`
//! changes them all. `DropdownMenu`'s spec owns them.

use std::rc::Rc;

use nsh_base::{SelectEntry, SelectItem, terminal::is_terminal};
use nsh_core::{
    element::{
        Renderer, Style, StyleRefinement, TextPartStyle, horizontal_size_class, idiom, is_catalyst,
        is_desktop, measure_text, os,
    },
    platform::{Idiom, Os, SizeClass},
    prelude::*,
};

use super::{
    class::Classes,
    icon::{IconName, icon_size_token, icon_view},
    labels::{self, Label},
    size::Size,
    text_match::{self, Occurrences},
    typography::{font_weight, line_height},
};
use crate::{
    foundation::popup::POPOVER_RADIUS,
    theme::{
        Theme, Token, kind,
        seeds::SPACING,
        semantic::{
            ACCENT, ACCENT_FOREGROUND, BORDER, BORDER_WIDTH, CONTROL_HEIGHT_LG, CONTROL_HEIGHT_MD,
            CONTROL_HEIGHT_SM, CONTROL_HEIGHT_TOUCH_LG, CONTROL_HEIGHT_XS, DESTRUCTIVE,
            FONT_SIZE_LG, FONT_SIZE_MD, FONT_SIZE_SM, FONT_SIZE_XS, FONT_WEIGHT_SEMIBOLD,
            MUTED_FOREGROUND, OPACITY_DISABLED, RADIUS_LG, TEXT_SM, TOUCH_TARGET,
        },
    },
    tokens,
};

tokens! {
    /// The space between the surface's edge and its rows (`p-1`).
    MENU_PADDING: Length = "menu-padding" => |t| t.length(SPACING),
    /// The narrowest a menu's surface gets (`min-w-[8rem]`).
    MENU_MIN_WIDTH: Length = "menu-min-width" => |t| t.px(128.0),
    /// The gap between a menu and its submenu's popup: negative, so the
    /// submenu's first row is level with its trigger row, across the
    /// surface's padding and edge.
    MENU_SUB_OFFSET: Length = "menu-sub-offset" => |t| -(t.length(MENU_PADDING) + t.length(BORDER_WIDTH)),
    /// An extra small row's height.
    MENU_ITEM_HEIGHT_XS: Length = "menu-item-height-xs" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_XS) - 4.0, t.length(TOUCH_TARGET)),
    /// A small row's height.
    MENU_ITEM_HEIGHT_SM: Length = "menu-item-height-sm" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_SM) - 4.0, t.length(TOUCH_TARGET)),
    /// A medium row's height.
    MENU_ITEM_HEIGHT_MD: Length = "menu-item-height-md" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_MD) - 4.0, t.length(TOUCH_TARGET)),
    /// A large row's height (32).
    MENU_ITEM_HEIGHT_LG: Length = "menu-item-height-lg" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_LG) - 4.0, t.length(CONTROL_HEIGHT_TOUCH_LG)),
    /// An extra small row's text size: 14 on touch screens.
    MENU_ITEM_FONT_SIZE_XS: Length = "menu-item-font-size-xs" => |t| t.pointer_touch(t.length(FONT_SIZE_XS), t.px(14.0)),
    /// A small row's text size: 14 on touch screens.
    MENU_ITEM_FONT_SIZE_SM: Length = "menu-item-font-size-sm" => |t| t.pointer_touch(t.length(FONT_SIZE_SM), t.px(14.0)),
    /// A medium row's text size: 16 on touch screens, as the platforms'
    /// menus.
    MENU_ITEM_FONT_SIZE_MD: Length = "menu-item-font-size-md" => |t| t.pointer_touch(t.length(FONT_SIZE_MD), t.px(16.0)),
    /// A large row's text size: 16 on touch screens.
    MENU_ITEM_FONT_SIZE_LG: Length = "menu-item-font-size-lg" => |t| t.pointer_touch(t.length(FONT_SIZE_LG), t.px(16.0)),
    /// A row's horizontal padding (`px-2`).
    MENU_ITEM_PADDING_X: Length = "menu-item-padding-x" => |t| t.length(SPACING) * 2.0,
    /// The space between a row's icon and its label: parts of one control
    /// (the Design Guides' 4).
    MENU_ITEM_GAP: Length = "menu-item-gap" => |t| t.length(SPACING),
    /// The least space between a row's label and what sits at its end (a
    /// shortcut, a submenu's chevron, a checkable item's or a list's
    /// check): another lane.
    MENU_ITEM_END_GAP: Length = "menu-item-end-gap" => |t| t.length(SPACING) * 2.0,
    /// A row's corner radius: concentric with the surface's, whose edge
    /// and padding lie between the two (8 − 1 − 4 = 3 by default, between
    /// the scale's tiers because it is derived). Drawn between 0 and half
    /// the row's height.
    MENU_ITEM_RADIUS: Length = "menu-item-radius" => |t| t.length(POPOVER_RADIUS) - t.length(MENU_PADDING) - t.length(BORDER_WIDTH),
    /// The highlighted row's fill (the keys or the pointer on it).
    MENU_ITEM_FOCUS: Color = "menu-item-focus" => |t| t.color(ACCENT),
    /// The highlighted row's text and icons.
    MENU_ITEM_FOCUS_FOREGROUND: Color = "menu-item-focus-foreground" => |t| t.color(ACCENT_FOREGROUND),
    /// A row's leading icon and a submenu trigger's chevron.
    MENU_ITEM_ICON_FOREGROUND: Color = "menu-item-icon-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// A destructive row's text and icons.
    MENU_ITEM_DESTRUCTIVE_FOREGROUND: Color = "menu-item-destructive-foreground" => |t| t.color(DESTRUCTIVE),
    /// A destructive row's fill while highlighted: `destructive` at 10 %,
    /// 20 % in the dark.
    MENU_ITEM_DESTRUCTIVE_FOCUS: Color = "menu-item-destructive-focus" => |t| t.light_dark(t.color(DESTRUCTIVE).opacity(0.1), t.color(DESTRUCTIVE).opacity(0.2)),
    /// A row's description: the line under its label.
    MENU_ITEM_DESCRIPTION_FOREGROUND: Color = "menu-item-description-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// A highlighted row's description: the highlight's text color, which
    /// reads on its fill (`muted-foreground` on `accent` falls short of
    /// 4.5 : 1 in the default light theme).
    MENU_ITEM_DESCRIPTION_FOCUS_FOREGROUND: Color = "menu-item-description-focus-foreground" => |t| t.color(MENU_ITEM_FOCUS_FOREGROUND),
    /// A row's description text size: Tailwind's `text-xs`, explanatory
    /// text; 14 on touch screens, whose rows take larger text.
    MENU_ITEM_DESCRIPTION_FONT_SIZE: Length = "menu-item-description-font-size" => |t| t.pointer_touch(t.px(12.0), t.px(14.0)),
    /// The line between groups of rows.
    MENU_SEPARATOR: Color = "menu-separator" => |t| t.color(BORDER),
    /// A shortcut's text at a row's end.
    MENU_SHORTCUT_FOREGROUND: Color = "menu-shortcut-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// A shortcut's text size: Tailwind's `text-xs`, explanatory text.
    MENU_SHORTCUT_FONT_SIZE: Length = "menu-shortcut-font-size" => |t| t.px(12.0),
    /// The top corners of the sheet a touch screen shows a menu in.
    MENU_SHEET_RADIUS: Length = "menu-sheet-radius" => |t| t.length(RADIUS_LG),
    /// The space between the sheet's edge and its rows.
    MENU_SHEET_PADDING: Length = "menu-sheet-padding" => |t| t.length(SPACING) * 2.0,
    /// A list's group heading text (`Select`'s, `Combobox`'s, `Command`'s).
    MENU_LABEL_FOREGROUND: Color = "menu-label-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// A list's group heading text size: Tailwind's `text-xs`.
    MENU_LABEL_FONT_SIZE: Length = "menu-label-font-size" => |t| t.px(12.0),
    /// The weight of the part of a list row's title a query matches
    /// (`Combobox`'s): 400 draws no emphasis.
    MENU_ITEM_MATCH_FONT_WEIGHT: Number = "menu-item-match-font-weight" => |t| t.number(FONT_WEIGHT_SEMIBOLD),
}

/// The group a menu row's parts (its icon, its chevron) take the row's
/// highlight from.
pub const ROW_GROUP: &str = "nlb-menu-item";

/// What a menu gives its rows: their size.
#[derive(Debug, Clone, Copy)]
pub struct MenuLook {
    /// The rows' size.
    pub size: Memo<Size>,
}

/// Gives the rows made inside the current component `size` (call it in the
/// menu's body, before its items).
pub fn provide_menu_look(size: impl Fn() -> Size + 'static) {
    provide_context(MenuLook {
        size: computed(size),
    });
}

/// The rows' size here: the menu's, else `md`.
pub fn menu_size() -> Memo<Size> {
    match use_context::<MenuLook>() {
        Some(look) => look.size,
        None => computed(|| Size::Md),
    }
}

/// Whether `nsh/base`'s menus show as a sheet here: on a touch screen,
/// except an iPad (not a Mac app made from one) in a regular width, whose
/// menus are popups. The same condition as `nsh/base`'s own, which it
/// does not export. Read it in a binding: an iPad window resized across
/// its size class changes it.
pub fn menu_as_sheet() -> bool {
    if is_desktop() {
        return false;
    }
    let ipad = os() == Os::Ios && idiom() == Idiom::Pad && !is_catalyst();
    !(ipad && horizontal_size_class() == SizeClass::Regular)
}

/// Whether a list (`Select`'s) shows as a sheet here: on every touch
/// screen.
pub fn list_as_sheet() -> bool {
    !is_desktop()
}

/// The row height token of `size`.
pub fn item_height_token(size: Size) -> Token<kind::Length> {
    size.pick(
        MENU_ITEM_HEIGHT_XS,
        MENU_ITEM_HEIGHT_SM,
        MENU_ITEM_HEIGHT_MD,
        MENU_ITEM_HEIGHT_LG,
    )
}

/// The row text size token of `size`.
pub fn item_font_size_token(size: Size) -> Token<kind::Length> {
    size.pick(
        MENU_ITEM_FONT_SIZE_XS,
        MENU_ITEM_FONT_SIZE_SM,
        MENU_ITEM_FONT_SIZE_MD,
        MENU_ITEM_FONT_SIZE_LG,
    )
}

/// A row's geometry and text on `el`: a row, its content centered
/// vertically and `menu-item-gap` apart (what sits at its end adds
/// [`end_lane`]), `menu-item-height-<size>` tall,
/// `menu-item-padding-x` at the sides, `menu-item-radius` corners,
/// `menu-item-font-size-<size>` text in one line, regular weight, the arrow
/// cursor. The caller adds its colors and states.
pub fn item_row<E: Styled>(el: E, t: Theme, size: impl Fn() -> Size + Copy + 'static) -> E {
    let height = move || t.length(item_height_token(size()));
    let font_size = move || t.length(item_font_size_token(size()));
    el.flex_row()
        .items_center()
        .flex_shrink_0()
        .gap(move || t.length(MENU_ITEM_GAP))
        .h(height)
        .px(move || t.length(MENU_ITEM_PADDING_X))
        .rounded(move || item_radius(t, height()))
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .font_weight(FontWeight::NORMAL)
        .whitespace_nowrap()
        .cursor(Cursor::Default)
}

/// A row on `el` (one [`item_row`] made) at least
/// `menu-item-height-<size>` tall, growing with what is taller than its
/// label's line (a `description` under the label, an app's element: an
/// avatar, a card, a `renderItem` of two lines): the space a one-line row
/// keeps above and below its label stays as its padding, as shadcn/ui
/// sizes an item by its padding (`py-1.5`). A one-line row is
/// `menu-item-height-<size>` as before. A terminal's rows are left as they
/// are.
pub(crate) fn item_grows<E: Styled>(
    el: E,
    t: Theme,
    size: impl Fn() -> Size + Copy + 'static,
) -> E {
    if is_terminal() {
        return el;
    }
    let height = move || t.length(item_height_token(size()));
    let pad = move || {
        let line = line_height(t.length(item_font_size_token(size())));
        ((height() - line) / 2.0).max(px(0.0))
    };
    el.style_with(move |s| s.h(auto()).min_h(height).py(pad))
}

/// `menu-item-radius`, between 0 and half a row `height` tall.
pub fn item_radius(t: Theme, height: Points) -> Points {
    t.length(MENU_ITEM_RADIUS)
        .clamp(px(0.0), (height / 2.0).max(px(0.0)))
}

/// The highlight of a row (`focus:`, `active:` on touch screens, a
/// submenu trigger's `expanded:`): the `menu-item-focus` fill and
/// `menu-item-focus-foreground` text, or a destructive row's
/// `menu-item-destructive-focus` fill with its text unchanged.
pub fn highlight(
    s: StyleRefinement,
    t: Theme,
    destructive: impl Fn() -> bool + Copy + 'static,
) -> StyleRefinement {
    s.bg(move || {
        if destructive() {
            t.color(MENU_ITEM_DESTRUCTIVE_FOCUS)
        } else {
            t.color(MENU_ITEM_FOCUS)
        }
    })
    .text_color(move || {
        if destructive() {
            t.color(MENU_ITEM_DESTRUCTIVE_FOREGROUND)
        } else {
            t.color(MENU_ITEM_FOCUS_FOREGROUND)
        }
    })
}

/// The color of a row's leading icon or chevron on `el`
/// (`menu-item-icon-foreground`, a destructive row's text color), turning
/// the highlight's text color while the row ([`ROW_GROUP`]) is focused or
/// pressed.
pub fn row_icon_color<E: Styled>(
    el: E,
    t: Theme,
    destructive: impl Fn() -> bool + Copy + 'static,
) -> E {
    let lit = move || {
        if destructive() {
            t.color(MENU_ITEM_DESTRUCTIVE_FOREGROUND)
        } else {
            t.color(MENU_ITEM_FOCUS_FOREGROUND)
        }
    };
    el.text_color(move || {
        if destructive() {
            t.color(MENU_ITEM_DESTRUCTIVE_FOREGROUND)
        } else {
            t.color(MENU_ITEM_ICON_FOREGROUND)
        }
    })
    .group_focus_within_named(ROW_GROUP, move |s| s.text_color(lit))
    .group_active_named(ROW_GROUP, move |s| s.text_color(lit))
}

/// The line between groups of rows on `el`: `border-width` tall in
/// `menu-separator`, across the surface's padding (`-mx` `menu-padding`),
/// `menu-padding` above and below.
pub fn separator<E: Styled>(el: E, t: Theme) -> E {
    el.h(move || t.length(BORDER_WIDTH))
        .flex_shrink_0()
        .mx(move || -t.length(MENU_PADDING))
        .my(move || t.length(MENU_PADDING))
        .bg(move || t.color(MENU_SEPARATOR))
}

/// What sits at a row's end (a shortcut, a submenu's chevron, a checkable
/// item's check) on `el`: `menu-item-end-gap` from the label, the row's
/// `menu-item-gap` and a start margin of the rest. The row's label before
/// it takes the room left, which puts it at the end.
pub fn end_lane<E: Styled>(el: E, t: Theme) -> E {
    el.ml(move || (t.length(MENU_ITEM_END_GAP) - t.length(MENU_ITEM_GAP)).max(px(0.0)))
}

/// A shortcut's text on `el`: at the row's end (`margin-left: auto`),
/// `menu-shortcut-font-size` with its line height, letters 0.1 em apart
/// (`tracking-widest`), in `menu-shortcut-foreground`.
pub fn shortcut<E: Styled>(el: E, t: Theme) -> E {
    let font_size = move || t.length(MENU_SHORTCUT_FONT_SIZE);
    el.ml(auto())
        .flex_shrink_0()
        .text_size(font_size)
        .line_height(move || line_height(font_size()))
        .letter_spacing(move || font_size() * 0.1)
        .text_color(move || t.color(MENU_SHORTCUT_FOREGROUND))
}

/// What a list of values draws besides `nsh/base`'s behavior: the app's
/// parts and the check on chosen rows. [`list_look!`] takes it.
#[derive(Clone)]
pub(crate) struct ListLook {
    /// The rows' size.
    pub size: Prop<Size>,
    /// Whether the item of this value is chosen (read in a binding).
    pub chosen: Rc<dyn Fn(&SharedString) -> bool>,
    /// The app's content of a row, in place of its title.
    pub render_item: Prop<Option<Renderer<SelectEntry>>>,
    /// The items, whose titles and group headings the list is made wide
    /// enough for ([`fit_width`]).
    pub items: Memo<Vec<SelectItem>>,
    /// The weight a row's title may be drawn in at most (`Combobox`'s
    /// matched part), which the widths are measured in.
    pub title_weight: Option<Token<kind::Number>>,
    /// The longest the list of rows gets, if capped.
    pub max_height: Option<Token<kind::Length>>,
    /// Every row keeps the check's room, chosen or not: a list that stays
    /// open while values are chosen (`Combobox`'s `multiple`), whose
    /// titles must not move as the checks come and go. Otherwise only the
    /// chosen row makes room for its check.
    pub keep_check_room: bool,
    /// The app's classes and style of the popup (or sheet).
    pub content_class: Prop<Option<SharedString>>,
    /// See `content_class`.
    pub content_style: Prop<Style>,
    /// The app's classes and style of each row.
    pub item_class: Prop<Option<SharedString>>,
    /// See `item_class`.
    pub item_style: Prop<TextPartStyle>,
    /// The app's classes and style of each group heading.
    pub label_class: Prop<Option<SharedString>>,
    /// See `label_class`.
    pub label_style: Prop<Style>,
}

/// Draws a list of values on the `nsh/base` list component `$root` builds
/// (a `Select`'s or a `Combobox`'s: the same parts): the popup surface
/// (the menu's sheet on touch screens), its zoom, the overlay behind a
/// sheet, `menu-padding` around the rows, the rows' look and highlight,
/// each row's content with the check while it is chosen, and the group
/// headings, with the app's classes and styles over them. A fourth
/// argument draws the rows' content in place of [`list_row`] (one made
/// with [`list_row_with`]: `Combobox`'s matched titles and create row).
macro_rules! list_look {
    ($root:ident, $t:expr, $look:expr) => {{
        let t: $crate::theme::Theme = $t;
        let look: $crate::foundation::menu::ListLook = $look;
        let row = $crate::foundation::menu::list_row(t, look.clone());
        list_look!($root, t, look, row)
    }};
    ($root:ident, $t:expr, $look:expr, $row:expr) => {{
        use $crate::foundation::{menu, popup};
        let t: $crate::theme::Theme = $t;
        let look: menu::ListLook = $look;
        $root = $root
            .popup_class(look.content_class)
            // No `onPosition` on a list: no slide, zooming from the middle.
            .popup_starting_class(move || popup::ending_class(popup::animate(t)))
            .popup_ending_class(move || popup::ending_class(popup::animate(t)))
            .backdrop_style(move |s| s.bg(move || t.color($crate::theme::semantic::OVERLAY)))
            .item_class(move || Some(menu::list_item_class(t, look.item_class.get())))
            .group_class(look.label_class)
            .render_item($row);
        let content_style = look.content_style;
        let fit = menu::fit_width(t, look.clone());
        popup::set_popup_style(&mut $root, move || {
            menu::list_surface(t, content_style.get(), fit())
        });
        let parts = $root.__element().__props_mut();
        parts.list_style = menu::list_style(t, look.max_height);
        parts.item_style = menu::list_item_style(t, look.size, look.item_style);
        parts.group_style = menu::list_heading_style(t, look.size, look.label_style);
    }};
}

pub(crate) use list_look;

/// The surface of a list: the popup surface, at least `menu-min-width`
/// and `fit` wide (`nsh/base` makes it as wide as the trigger: a list
/// with longer titles grows past it, its start edge still on the
/// trigger's), or the menu's sheet on touch screens; the app's `style`
/// last.
pub(crate) fn list_surface(t: Theme, app: Style, fit: Points) -> Style {
    let look = if list_as_sheet() {
        crate::components::dropdown_menu::sheet_look(t)
            .p(px(0.0))
            .pb(nsh_core::element::safe_area().bottom)
    } else {
        let least = t.length(MENU_MIN_WIDTH).max(fit);
        super::popup::surface(StyleRefinement::default(), t).min_w(least)
    };
    Style::from(look).then(&app)
}

/// How wide a list's surface must be for its widest title and group
/// heading to show whole (read in a binding): the edges, `menu-padding`
/// and `menu-item-padding-x` on both sides, and beside a title the check's
/// room (`menu-item-end-gap` and the icon) where its row makes it
/// ([`ListLook::keep_check_room`]: the chosen row only, unless every row
/// keeps it). The titles are measured by the
/// platform in the system font at the rows' size (in `title_weight` when
/// set), rounded up; nothing while the app draws the rows (`renderItem`,
/// whose width the library cannot know) or on touch screens, whose sheet
/// spans the window.
pub(crate) fn fit_width(t: Theme, look: ListLook) -> impl Fn() -> Points + 'static {
    move || {
        if list_as_sheet() || look.render_item.with(Option::is_some) {
            return Points::ZERO;
        }
        let size = look.size.get();
        let weight = look
            .title_weight
            .map_or(400.0, |w| t.number(w).clamp(100.0, 900.0));
        let title_font = format!(
            "{} {}px system-ui",
            weight as u16,
            t.length(item_font_size_token(size)).0
        );
        let heading_font = format!("400 {}px system-ui", t.length(MENU_LABEL_FONT_SIZE).0);
        let check = t.length(MENU_ITEM_END_GAP) + t.length(icon_size_token(size));
        let (title, heading) = look.items.with(|items| {
            let mut groups = Vec::<&SharedString>::new();
            let title = items
                .iter()
                .map(|i| {
                    let title = measure_text(&title_font, &i.title);
                    if look.keep_check_room || (look.chosen)(&i.value) {
                        title + check
                    } else {
                        title
                    }
                })
                .fold(Points::ZERO, Points::max);
            for group in items.iter().filter_map(|i| i.group.as_ref()) {
                if !groups.contains(&group) {
                    groups.push(group);
                }
            }
            let heading = groups
                .into_iter()
                .map(|g| measure_text(&heading_font, g))
                .fold(Points::ZERO, Points::max);
            (title, heading)
        });
        let sides =
            (t.length(BORDER_WIDTH) + t.length(MENU_PADDING) + t.length(MENU_ITEM_PADDING_X)) * 2.0;
        px(title.max(heading).0.ceil()) + sides
    }
}

/// What a list (a `Select`'s, a `Combobox`'s) shows while no row does:
/// the app's `empty`, else "No items found." (`labels`), centered, 14, in
/// `color`, which the app's words inherit. The words sit `spacing × 3`
/// (12) from what is above them (the surface's edge, a search field's
/// line) and from the surface's bottom edge: the empty list above them
/// keeps its padding (twice `menu-padding`, `menu-sheet-padding` in a
/// sheet), which the space above counts. The rows' padding at the sides.
pub(crate) fn empty_state(t: Theme, color: Token<kind::Color>, empty: Prop<Option<Slot>>) -> View {
    let space = move || t.length(SPACING) * 3.0;
    view()
        .pt(move || {
            let list = if list_as_sheet() {
                t.length(MENU_SHEET_PADDING)
            } else {
                t.length(MENU_PADDING)
            };
            (space() - list * 2.0).max(px(0.0))
        })
        .pb(space)
        .px(move || t.length(MENU_ITEM_PADDING_X))
        .items_center()
        .text_size(move || t.length(TEXT_SM))
        .line_height(move || line_height(t.length(TEXT_SM)))
        .text_color(move || t.color(color))
        .child(match empty.get_untracked() {
            Some(_) => empty.place(|e| e).into_element(),
            None => text(move || labels::text(Label::NoItems)).into_element(),
        })
}

/// The scroll view of a list's rows: `menu-padding` around them
/// (`menu-sheet-padding` in a sheet), at most `max_height` tall.
pub(crate) fn list_style(t: Theme, max_height: Option<Token<kind::Length>>) -> Prop<Style> {
    Prop::from(IntoReactive::<Style>::into_reactive(move || {
        let padding = if list_as_sheet() {
            t.length(MENU_SHEET_PADDING)
        } else {
            t.length(MENU_PADDING)
        };
        let look = StyleRefinement::default().p(padding);
        let look = match max_height {
            Some(token) if !list_as_sheet() => look.max_h(t.length(token)),
            _ => look,
        };
        Style::from(look)
    }))
}

/// A list row's look: the menu row of `size`, growing with content taller
/// than its line as a menu's rows do ([`item_grows`]), its one child (the
/// row's content) stretched across it; the app's `style` last.
pub(crate) fn list_item_style(
    t: Theme,
    size: Prop<Size>,
    app: Prop<TextPartStyle>,
) -> Prop<TextPartStyle> {
    Prop::from(IntoReactive::<TextPartStyle>::into_reactive(move || {
        let size = size.get();
        let look = item_row(StyleRefinement::default(), t, move || size);
        let look = item_grows(look, t, move || size)
            .flex_col()
            .items_stretch()
            .justify_center();
        TextPartStyle::from(Style::from(look).then(&Style::from(app.get())))
    }))
}

/// A list's group heading: a row's height and padding, `menu-label-*`
/// text; the app's `style` last.
pub(crate) fn list_heading_style(t: Theme, size: Prop<Size>, app: Prop<Style>) -> Prop<Style> {
    Prop::from(IntoReactive::<Style>::into_reactive(move || {
        heading_look(t, size.get()).then(&app.get())
    }))
}

/// A group heading's look of `size`, before the app's style: Select's,
/// Combobox's and Command's headings (the last a `TextPartStyle`).
pub(crate) fn heading_look(t: Theme, size: Size) -> Style {
    let font_size = t.length(MENU_LABEL_FONT_SIZE);
    Style::from(
        StyleRefinement::default()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .h(t.length(item_height_token(size)))
            .px(t.length(MENU_ITEM_PADDING_X))
            .text_size(font_size)
            .line_height(line_height(font_size))
            .font_weight(FontWeight::NORMAL)
            .whitespace_nowrap()
            .text_color(t.color(MENU_LABEL_FOREGROUND))
            .cursor(Cursor::Default),
    )
}

/// A list row's classes: the highlight (`focus:`, and `active:` for a
/// finger) from the tokens, which an inline style cannot take, then the
/// app's.
pub(crate) fn list_item_class(t: Theme, app: Option<SharedString>) -> SharedString {
    let fill = t.color(MENU_ITEM_FOCUS);
    let text = t.color(MENU_ITEM_FOCUS_FOREGROUND);
    ["focus", "active"]
        .into_iter()
        .fold(Classes::new(), |c, state| {
            c.color(state, "bg", fill).color(state, "text", text)
        })
        .then(app)
}

/// A list row's content: the title (or the app's `renderItem`), then the
/// check while the item is chosen. A row not chosen gives the check's room
/// to its title (unless every row keeps it:
/// [`ListLook::keep_check_room`]), so a list is no wider than its trigger
/// for a long title beside an empty check column ([`fit_width`]).
pub(crate) fn list_row(t: Theme, look: ListLook) -> impl Fn(&SelectEntry) -> View + 'static {
    list_row_with(t, look, |entry: &SelectEntry| {
        title_text(text(entry.title.clone()))
    })
}

/// [`list_row`] with the title drawn by `title` (without the app's
/// `renderItem`; [`matched_title`]), which takes the room the check leaves
/// ([`title_text`]).
pub(crate) fn list_row_with(
    t: Theme,
    look: ListLook,
    title: impl Fn(&SelectEntry) -> AnyElement + 'static,
) -> impl Fn(&SelectEntry) -> View + 'static {
    let size = look.size;
    let keep = look.keep_check_room;
    move |entry: &SelectEntry| {
        let value = entry.value.clone();
        let chosen = look.chosen.clone();
        let chosen = computed(move || chosen(&value));
        let room = move || keep || chosen.get();
        let side = move || {
            if room() {
                t.length(icon_size_token(size.get()))
            } else {
                Points::ZERO
            }
        };
        let label = match look.render_item.get() {
            Some(render) => render
                .render(format!("item:{}", entry.index), entry.clone())
                .flex_1()
                .min_w(px(0.0))
                .into_element(),
            None => title(entry),
        };
        let check = icon_view(t, || IconName::Check, side)
            .opacity(move || if chosen.get() { 1.0_f32 } else { 0.0 });
        view()
            .flex_row()
            .items_center()
            .gap(move || {
                if room() {
                    t.length(MENU_ITEM_END_GAP)
                } else {
                    Points::ZERO
                }
            })
            .when(entry.disabled, |v| {
                v.opacity(move || t.number(OPACITY_DISABLED))
            })
            .child(label)
            .child(check)
    }
}

/// A list row's title with the part `query` first matches (as the filter
/// matches: [`text_match`]) in `menu-item-match-font-weight`, the rest as
/// the row's text; one line, cut with an ellipsis. Drawn again as the
/// query changes.
pub(crate) fn matched_title(
    t: Theme,
    query: Memo<SharedString>,
) -> impl Fn(&SelectEntry) -> AnyElement + Clone + 'static {
    move |entry: &SelectEntry| matched_text(t, query, entry.title.clone())
}

/// `title` with the part `query` first matches in
/// `menu-item-match-font-weight` ([`matched_title`] of any row: a
/// command's label too), one line, cut with an ellipsis.
pub(crate) fn matched_text(t: Theme, query: Memo<SharedString>, title: SharedString) -> AnyElement {
    let folded = title.clone();
    // The runs as `(start, end, matched)`, compared as the query
    // changes: a row whose match did not move is not drawn again.
    let runs = computed(move || query.with(|q| text_match::runs(&folded, q, Occurrences::First)));
    dynamic(move || {
        let runs = runs.get();
        if !runs.iter().any(|(_, matched)| *matched) {
            return title_text(text(title.clone()));
        }
        let weight = font_weight(t, MENU_ITEM_MATCH_FONT_WEIGHT);
        let line = runs.into_iter().fold(text(""), |line, (range, matched)| {
            let run = text(SharedString::from(title[range].to_owned()));
            line.child(if matched {
                run.font_weight(weight)
            } else {
                run
            })
        });
        title_text(line)
    })
    .into_element()
}

/// A row's title on `el`: the room the check leaves, one line, an
/// ellipsis.
pub(crate) fn title_text(el: Text) -> AnyElement {
    el.flex_1().min_w(px(0.0)).truncate().into_element()
}
