//! `Tree`: items that hold items, on `nsh/base`'s `Tree` (the items as
//! data, the expanded and selected items, the keys, typeahead, the
//! virtualized rows, the tree and treeitem roles and their states for
//! screen readers). The library draws each row: its height, padding,
//! corners, text and states, the indentation with its guides, and the
//! chevron. API: `docs/components/tree.md`.

use nsh_base::{
    SelectValue, Tree as BaseTree, TreeApi as BaseTreeApi, terminal::is_terminal, tree as base_tree,
};
use nsh_core::{
    element::{Renderer, Style, TextPartStyle, component_ref, layout_rtl},
    prelude::*,
};

pub use nsh_base::{TreeEntry, TreeItem};

use crate::{
    foundation::{
        class::Classes,
        icon::{IconName, icon_size_token, icon_view, provide_icon_size, provide_text_color},
        menu::{MENU_ITEM_FOCUS, MENU_ITEM_FOCUS_FOREGROUND, MENU_ITEM_ICON_FOREGROUND},
        motion,
        size::{Size, pointer},
        typography::{font_size_token, line_height},
    },
    theme::{
        Theme, Token, kind,
        seeds::SPACING,
        semantic::{
            BORDER, BORDER_WIDTH, CONTROL_HEIGHT_LG, CONTROL_HEIGHT_MD, CONTROL_HEIGHT_SM,
            CONTROL_HEIGHT_TOUCH_LG, CONTROL_HEIGHT_XS, FOREGROUND, OPACITY_DISABLED, RADIUS_MD,
            RING, RING_OPACITY, RING_WIDTH, TOUCH_TARGET,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// An extra small row's height: a control's, `touch-target` on touch
    /// screens (rows touch each other, so there is no room for a hit slop).
    TREE_ITEM_HEIGHT_XS: Length = "tree-item-height-xs" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_XS), t.length(TOUCH_TARGET)),
    /// A small row's height: `touch-target` on touch screens.
    TREE_ITEM_HEIGHT_SM: Length = "tree-item-height-sm" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_SM), t.length(TOUCH_TARGET)),
    /// A medium row's height: `touch-target` on touch screens.
    TREE_ITEM_HEIGHT_MD: Length = "tree-item-height-md" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_MD), t.length(TOUCH_TARGET)),
    /// A large row's height: `control-height-touch-lg` on touch screens.
    TREE_ITEM_HEIGHT_LG: Length = "tree-item-height-lg" => |t| t.pointer_touch(t.length(CONTROL_HEIGHT_LG), t.length(CONTROL_HEIGHT_TOUCH_LG)),
    /// A row's horizontal padding (`px-2`).
    TREE_ITEM_PADDING_X: Length = "tree-item-padding-x" => |t| t.length(SPACING) * 2.0,
    /// The space between a row's chevron, its icon and its label; with the
    /// chevron's width, the indentation of a level.
    TREE_ITEM_GAP: Length = "tree-item-gap" => |t| t.length(SPACING),
    /// A row's corner radius, drawn between 0 and half the row's height.
    TREE_ITEM_RADIUS: Length = "tree-item-radius" => |t| t.length(RADIUS_MD),
    /// A row's fill under the pointer (or a finger): half of the selected
    /// fill.
    TREE_ITEM_HOVER: Color = "tree-item-hover" => |t| t.color(TREE_ITEM_SELECTED).opacity(0.5),
    /// The selected row's fill: the menu rows' highlight, the row the keys
    /// are on.
    TREE_ITEM_SELECTED: Color = "tree-item-selected" => |t| t.color(MENU_ITEM_FOCUS),
    /// The selected row's text, chevron and icons.
    TREE_ITEM_SELECTED_FOREGROUND: Color = "tree-item-selected-foreground" => |t| t.color(MENU_ITEM_FOCUS_FOREGROUND),
    /// A folder's chevron (the app's icons in a row take the row's text
    /// color).
    TREE_ITEM_CHEVRON_FOREGROUND: Color = "tree-item-chevron-foreground" => |t| t.color(MENU_ITEM_ICON_FOREGROUND),
    /// The ring inside the row the keys are on, while the tree's keyboard
    /// focus shows.
    TREE_ITEM_RING: Color = "tree-item-ring" => |t| t.color(RING).opacity(t.number(RING_OPACITY)),
    /// The indentation guides: a line down each level.
    TREE_GUIDE: Color = "tree-guide" => |t| t.color(BORDER),
}

/// The group a row's parts (its chevron) take the row's states from.
const ROW_GROUP: &str = "nlb-tree-item";

/// The props of [`Tree`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct TreeProps {
    /// The items at the top, each with the items under it (`nsh/base`'s
    /// `TreeItem`: `id`, `label`, `children`, `expandable`, `disabled`).
    #[prop(default)]
    pub items: Prop<Vec<TreeItem>>,
    /// The `id`s of the expanded items (controlled): the app sets them in
    /// `onExpandedChange`. Left out, the tree keeps its own, from
    /// `defaultExpanded`.
    pub expanded: Prop<Option<Vec<SharedString>>>,
    /// The expanded items at first, while `expanded` is left out.
    #[prop(default)]
    pub default_expanded: Prop<Vec<SharedString>>,
    /// The selected item's `id` (controlled), `null` for none: the app sets
    /// it in `onSelectedChange`. Left out, the tree keeps its own, from
    /// `defaultSelected`.
    #[prop(default)]
    pub selected: Prop<SelectValue>,
    /// The selected item at first, while `selected` is left out.
    pub default_selected: Prop<Option<SharedString>>,
    /// No item takes presses or keys, the tree is no stop of the keyboard
    /// focus, and every row is dimmed.
    #[prop(default)]
    pub disabled: Prop<bool>,
    /// Its size (`xs`, `sm`, `md`, `lg`): the rows' height, text, chevron
    /// and icons, and the indentation.
    #[prop(default)]
    pub size: Prop<Size>,
    /// The indentation guides: a line down each level, from a folder to its
    /// last shown descendant.
    #[prop(default = true)]
    pub guides: Prop<bool>,
    /// A row's content in place of its label (an icon and a label, a
    /// badge): the library still draws the row, its indentation, guides and
    /// chevron. It gets what the item is (`id`, `label`, `depth`, `folder`,
    /// `disabled`), never its state.
    pub render_item: Prop<Option<Renderer<TreeEntry>>>,
    /// What shows instead of the rows while none does (no items, a filter
    /// that left none).
    pub empty: Prop<Option<Slot>>,
    /// What screen readers call the tree.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Tailwind classes of the scroll view of the rows inside the tree: its
    /// padding. The tree's own `class` sizes it.
    pub list_class: Prop<Option<SharedString>>,
    /// The inline style of the scroll view of the rows.
    #[prop(default)]
    pub list_style: Prop<Style>,
    /// Tailwind classes of each row, after the library's state classes
    /// (`hover:`, `aria-selected:`, `focus-visible:`, `disabled:`).
    pub item_class: Prop<Option<SharedString>>,
    /// The inline style of each row, over the library's look: its text
    /// styles too (`color`, `fontSize`).
    #[prop(default)]
    pub item_style: Prop<TextPartStyle>,
}

/// The events of a [`Tree`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum TreeEvent {
    /// The user expanded or collapsed an item (a press, Return or Space,
    /// Right or Left, `revealItem`): the expanded items' ids as they would
    /// be. Set `expanded` to follow it.
    #[args(expanded)]
    ExpandedChange(Vec<SharedString>),
    /// The user selected another item (a press, the arrows, Home or End,
    /// typeahead): its id. Set `selected` to follow it.
    #[args(selected)]
    SelectedChange(SharedString),
    /// The user expanded the item of `id`, after `onExpandedChange`.
    #[args(id)]
    Expand(SharedString),
    /// The user collapsed the item of `id`, after `onExpandedChange`.
    #[args(id)]
    Collapse(SharedString),
    /// The user acted on the item of `id`: Return on a selected leaf, or a
    /// double press on any item. Open a file here, not in
    /// `onSelectedChange`, which the arrows report row by row.
    #[args(id)]
    Action(SharedString),
}

/// The methods of a [`Tree`]'s ref.
pub struct TreeApi {
    inner: ComponentRef<BaseTree>,
}

#[methods]
impl TreeApi {
    /// Takes the keyboard focus, as Tab reaching the tree does.
    pub fn focus(&self) {
        if let Some(api) = self.inner.api::<BaseTreeApi>() {
            api.focus();
        }
    }

    /// Brings the item of `id` into view: the items above it are expanded
    /// (reported by `onExpandedChange` and `onExpand`), and its row is
    /// scrolled to. An unknown id does nothing (and is logged).
    pub fn reveal_item(&self, id: String) {
        if let Some(api) = self.inner.api::<BaseTreeApi>() {
            api.reveal_item(id);
        }
    }
}

/// The row height token of `size`.
pub fn item_height_token(size: Size) -> Token<kind::Length> {
    size.pick(
        TREE_ITEM_HEIGHT_XS,
        TREE_ITEM_HEIGHT_SM,
        TREE_ITEM_HEIGHT_MD,
        TREE_ITEM_HEIGHT_LG,
    )
}

/// A tree: items that hold items (a project's files, a settings sidebar,
/// an outline), each folder expanded and collapsed with a chevron, one item
/// selected, indentation guides between the levels. The items are data
/// (`items`), and only the rows in view are made: give the tree a height
/// (`class`). A press selects a row and expands or collapses a folder, a
/// double press (or Return on a leaf) acts on it (`onAction`); the arrows,
/// Home, End, Return, Space and typeahead work as in a desktop's tree.
#[component(methods = TreeApi)]
pub fn Tree(props: TreeProps, cx: Scope<TreeEvent>) -> impl IntoElement {
    let inner = component_ref::<BaseTree>();
    cx.methods(TreeApi { inner });
    let root = base_tree()
        .component_ref(&inner)
        .items(props.items)
        .expanded(props.expanded)
        .default_expanded(props.default_expanded)
        .selected(props.selected)
        .default_selected(props.default_selected)
        .disabled(props.disabled)
        .accessibility_label(props.accessibility_label)
        .list_class(props.list_class)
        .on_expanded_change(move |ids: &Vec<SharedString>| {
            cx.emit(TreeEvent::ExpandedChange(ids.clone()))
        })
        .on_selected_change(move |id: &SharedString| cx.emit(TreeEvent::SelectedChange(id.clone())))
        .on_expand(move |id: &SharedString| cx.emit(TreeEvent::Expand(id.clone())))
        .on_collapse(move |id: &SharedString| cx.emit(TreeEvent::Collapse(id.clone())))
        .on_action(move |id: &SharedString| cx.emit(TreeEvent::Action(id.clone())));
    // The app's `empty` placed in this component, so a slot the app sets
    // later shows too (while none is set, an empty view shows nothing).
    let mut root = root.empty(view().child(props.empty.place(|e| e)));
    root.__element().__props_mut().list_style = props.list_style;
    if is_terminal() {
        // `nsh/base`'s terminal rows: indented labels after `▸` / `▾`.
        let parts = root.__element().__props_mut();
        parts.render_item = props.render_item;
        parts.item_style = props.item_style;
        return root.item_class(props.item_class);
    }

    let t = theme();
    let size = props.size;
    // Icons in the app's rows take the row's size and text color.
    provide_text_color();
    provide_icon_size(move || size.get());
    let item_class = props.item_class;
    root.__element().__props_mut().item_style = props.item_style;
    root.item_class(move || Some(row_class(t, size.get(), item_class.get())))
        .render_item(row_content(t, size, props.guides, props.render_item))
        .text_color(move || t.color(FOREGROUND))
}

/// A row's look as classes made from the tokens (a typed style would beat
/// the app's classes, `docs/conventions.md`, "Drawing"):
///
/// - its geometry and text: a column stretching its content across it
///   (`nsh/base` holds the row's content in a box of its own, which a row
///   would leave as narrow as its content), `tree-item-height-<size>` tall,
///   `tree-item-padding-x` at the sides, `tree-item-radius` corners, the
///   control's text in one line, the arrow cursor;
/// - its states: the hover fill (with a pointer; a finger's press
///   otherwise), on enabled rows only; the selected fill and text under
///   `aria-selected:` (after `hover:`, so a selected row under the pointer
///   stays selected); the ring inside it under `focus-visible:` (with a
///   pointer); dimmed under `disabled:`; the group its chevron follows.
///
/// The app's classes come last.
fn row_class(t: Theme, size: Size, app: Option<SharedString>) -> SharedString {
    let height = t.length(item_height_token(size));
    let font_size = t.length(font_size_token(size));
    let radius = t
        .length(TREE_ITEM_RADIUS)
        .clamp(px(0.0), (height / 2.0).max(px(0.0)));
    let hover = t.color(TREE_ITEM_HOVER);
    let c = Classes::new()
        .push(&format!(
            "group/{ROW_GROUP} flex-col items-stretch justify-center shrink-0 font-normal whitespace-nowrap cursor-default"
        ))
        .length("", "h", height)
        .length("", "px", t.length(TREE_ITEM_PADDING_X))
        .length("", "rounded", radius)
        .length("", "text", font_size)
        .length("", "leading", line_height(font_size))
        .color("", "text", t.color(FOREGROUND));
    let c = if pointer() {
        c.color("enabled:hover", "bg", hover)
            .length("focus-visible", "inset-ring", t.length(RING_WIDTH))
            .color("focus-visible", "inset-ring", t.color(TREE_ITEM_RING))
    } else {
        c.color("enabled:active", "bg", hover)
    };
    c.color("aria-selected", "bg", t.color(TREE_ITEM_SELECTED))
        .color(
            "aria-selected",
            "text",
            t.color(TREE_ITEM_SELECTED_FOREGROUND),
        )
        .number("disabled", "opacity", t.number(OPACITY_DISABLED))
        .then(app)
}

/// A row's content, for `nsh/base`'s `renderItem`: a lane per level above
/// the item (with its guide), the chevron's box (empty on a leaf), then the
/// label or the app's `renderItem`.
fn row_content(
    t: Theme,
    size: Prop<Size>,
    guides: Prop<bool>,
    render_item: Prop<Option<Renderer<TreeEntry>>>,
) -> impl Fn(&TreeEntry) -> View + 'static {
    move |entry: &TreeEntry| {
        let icon = move || t.length(icon_size_token(size.get()));
        let gap = move || t.length(TREE_ITEM_GAP);
        let lanes = (0..entry.depth).fold(view().flex_row().flex_shrink_0(), |row, _| {
            row.child(lane(t, icon, gap, guides))
        });
        let chevron_box = view()
            .w(icon)
            .flex_shrink_0()
            .items_center()
            .justify_center();
        let chevron_box = if entry.folder {
            chevron_box.child(chevron(t, icon))
        } else {
            chevron_box
        };
        let content = match render_item.get_untracked() {
            Some(render) => render
                .render(format!("item:{}", entry.id), entry.clone())
                .flex_1()
                .min_w(px(0.0))
                .flex_row()
                .items_center()
                .gap(gap)
                .into_element(),
            None => text(entry.label.clone())
                .flex_1()
                .min_w(px(0.0))
                .truncate()
                .into_element(),
        };
        // As tall as the row (an app's class may change its height), at
        // least `tree-item-height-<size>` where the box `nsh/base` holds it
        // in is only as tall as its content.
        view()
            .flex_1()
            .min_h(move || t.length(item_height_token(size.get())))
            .min_w(px(0.0))
            .flex_row()
            .items_stretch()
            .child(lanes)
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_row()
                    .items_center()
                    .gap(gap)
                    .child(chevron_box)
                    .child(content),
            )
    }
}

/// One level's lane: as wide as a chevron and the gap after it, its guide
/// (while `guides` holds) down the middle of the chevron's width, the
/// row's whole height. Hidden from screen readers.
fn lane(
    t: Theme,
    icon: impl Fn() -> Points + Copy + 'static,
    gap: impl Fn() -> Points + Copy + 'static,
    guides: Prop<bool>,
) -> View {
    view()
        .w(move || icon() + gap())
        .flex_shrink_0()
        .flex_row()
        .items_stretch()
        .accessible(false)
        .accessibility_elements_hidden(true)
        .child(view().w(icon).flex_row().justify_center().child(
            view().w(move || t.length(BORDER_WIDTH)).bg(move || {
                if guides.get() {
                    t.color(TREE_GUIDE)
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            }),
        ))
}

/// A folder's chevron: toward the label (`chevron-left` in a right-to-left
/// layout), turned a quarter toward the children while the row is
/// expanded, over `duration`; `tree-item-chevron-foreground`, the selected
/// text color on the selected row.
fn chevron(t: Theme, icon: impl Fn() -> Points + Copy + 'static) -> Svg {
    let rtl = layout_rtl();
    let name = if rtl {
        IconName::ChevronLeft
    } else {
        IconName::ChevronRight
    };
    let turn = if rtl { "-rotate-90" } else { "rotate-90" };
    let el = icon_view(t, move || name, icon)
        .app_class(move || {
            Some(
                Classes::new()
                    .color("", "text", t.color(TREE_ITEM_CHEVRON_FOREGROUND))
                    .color(
                        &format!("group-aria-selected/{ROW_GROUP}"),
                        "text",
                        t.color(TREE_ITEM_SELECTED_FOREGROUND),
                    )
                    .push(&format!("group-aria-expanded/{ROW_GROUP}:{turn}"))
                    .build(),
            )
        })
        .transition_transform();
    motion::timing(el, t)
}
