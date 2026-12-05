//! `Command`: a command palette on `nsh/base`'s `Command` (the filter over
//! the items' labels and keywords, the sections, the highlight and its
//! keys, Escape, the virtualized list, the listbox and option roles), and
//! `CommandDialog`, one in this library's `Dialog` (a ⌘K palette). The
//! library draws the surface, the search bar with its icon (and a spinner
//! while `loading`), the rows with the menu look (`foundation::menu`: the
//! highlight, the matched part of each label, the shortcut at the row's
//! end, a check on checked items), the group headings, the separators and
//! the empty state. API: `docs/components/command.md`.

use std::rc::Rc;

use nsh_base::{
    Command as BaseCommand, CommandApi as BaseCommandApi, OpenChangeReason,
    command as base_command, terminal::is_terminal,
};
use nsh_core::{
    element::{InputPartStyle, Renderer, Style, StyleRefinement, TextPartStyle, component_ref, os},
    platform::Os,
    prelude::*,
};

pub use nsh_base::{CommandEntry, CommandItem};

use super::{
    dialog::{DialogEvent, DialogPlacement, dialog, dialog_content, dialog_context},
    spinner::spinner,
};
use crate::{
    foundation::{
        field::INPUT_PLACEHOLDER_FOREGROUND,
        icon::{IconName, icon_size_token, icon_view, provide_icon_size, provide_text_color},
        labels::{self, Label},
        menu::{
            self, MENU_ITEM_GAP, MENU_ITEM_PADDING_X, MENU_PADDING, MENU_SEPARATOR,
            item_font_size_token, item_height_token, matched_text,
        },
        popup::{POPOVER_BORDER, POPOVER_RADIUS},
        shadow,
        size::Size,
        typography::{line_height, reset_inherited},
    },
    theme::{
        Theme,
        seeds::SPACING,
        semantic::{
            BORDER_WIDTH, MUTED_FOREGROUND, OPACITY_DISABLED, POPOVER, POPOVER_FOREGROUND, TEXT_SM,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The search bar's magnifier: `muted-foreground` at 50 %
    /// (`opacity-50`).
    COMMAND_ICON_FOREGROUND: Color = "command-icon-foreground" => |t| t.color(MUTED_FOREGROUND).opacity(0.5),
    /// The words of a list no command shows in.
    COMMAND_EMPTY_FOREGROUND: Color = "command-empty-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// The list's greatest height (`max-h-[300px]`): its rows scroll past
    /// it.
    COMMAND_LIST_MAX_HEIGHT: Length = "command-list-max-height" => |t| t.length(SPACING) * 75.0,
    /// The space above and below the search field in its bar: the bar is a
    /// row's height and twice this (36 at `md`).
    COMMAND_SEARCH_PADDING_Y: Length = "command-search-padding-y" => |t| t.length(SPACING),
    /// The same in a `CommandDialog`, whose bar is the panel's head (48 at
    /// `md` with a pointer, as `h-12`; a touch screen's rows are tall
    /// already).
    COMMAND_DIALOG_SEARCH_PADDING_Y: Length = "command-dialog-search-padding-y" => |t| t.pointer_touch(t.length(SPACING) * 2.5, t.length(SPACING)),
    /// The shadow level of a command on the page (3: `md`); none inside a
    /// `CommandDialog` or a popup, whose surface has its own.
    COMMAND_SHADOW: Number = "command-shadow" => |t| t.value(3.0),
}

/// The props of [`Command`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct CommandProps {
    /// The commands, in order: an id and a label each, optionally keywords
    /// the query also matches, a group (adjacent items of one `group` show
    /// under a heading with its name), a shortcut to show, disabled or
    /// checked.
    #[prop(default)]
    pub items: Prop<Vec<CommandItem>>,
    /// The query (controlled): the app sets the one `onQueryChange`
    /// reports. Left out, the command keeps its own, from `defaultQuery`.
    pub query: Prop<Option<SharedString>>,
    /// The query at first, while `query` is left out.
    pub default_query: Prop<Option<SharedString>>,
    /// A search bar above the rows (default true). Without it every item
    /// shows, and the command is one stop of the keyboard focus whose
    /// letters and digits highlight by typeahead.
    #[prop(default = true)]
    pub searchable: Prop<bool>,
    /// The query filters the items (default true). False shows every item
    /// whatever the query: for a search the app answers itself (`items`
    /// from a server, `loading` meanwhile), which `onQueryChange` tells it
    /// of.
    #[prop(default = true)]
    pub filterable: Prop<bool>,
    /// What the search field shows while it is empty, and what screen
    /// readers call it; left out, "Search" (`labels`, translatable).
    pub placeholder: Prop<Option<SharedString>>,
    /// The search field takes the keyboard focus once shown: a palette
    /// opened to be typed in. A `CommandDialog` focuses it on opening
    /// without it.
    #[prop(default)]
    pub auto_focus: Prop<bool>,
    /// A search is under way: a spinner at the search bar's end, the empty
    /// state hidden while no item shows, and the list busy for screen
    /// readers.
    #[prop(default)]
    pub loading: Prop<bool>,
    /// A separator between two groups shown (default true): never first,
    /// last or doubled.
    #[prop(default = true)]
    pub separator: Prop<bool>,
    /// The rows' size (`xs`, `sm`, `md`, `lg`): their height, text and
    /// icons, and the search bar's, as a `DropdownMenu`'s rows.
    #[prop(default)]
    pub size: Prop<Size>,
    /// What shows while no item does (a query that matches nothing, no
    /// items), not while `loading`; left out, "No items found." (`labels`,
    /// translatable).
    pub empty: Prop<Option<Slot>>,
    /// What shows above the search bar: a title, a breadcrumb.
    pub header: Prop<Option<Slot>>,
    /// What shows below the rows: the keys' hints, a count.
    pub footer: Prop<Option<Slot>>,
    /// A row's content in place of its label (an icon and the label, a
    /// description): the library still draws the row, its shortcut and
    /// its check. It gets what the item is, never its state.
    pub render_item: Prop<Option<Renderer<CommandEntry>>>,
    /// What screen readers call the list of commands.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Tailwind classes of the search bar: the row of the magnifier, the
    /// search field and the spinner, with the line under it.
    pub search_bar_class: Prop<Option<SharedString>>,
    /// The inline style of the search bar, over the library's look.
    #[prop(default)]
    pub search_bar_style: Prop<Style>,
    /// Tailwind classes of the search field.
    pub search_class: Prop<Option<SharedString>>,
    /// The inline style of the search field, over the library's look: its
    /// text styles too (`color`, `fontSize`, `placeholderColor`).
    #[prop(default)]
    pub search_style: Prop<InputPartStyle>,
    /// Tailwind classes of the search bar's magnifier.
    pub icon_class: Prop<Option<SharedString>>,
    /// The inline style of the search bar's magnifier.
    #[prop(default)]
    pub icon_style: Prop<Style>,
    /// Tailwind classes of the list, the scroll view of the rows.
    pub list_class: Prop<Option<SharedString>>,
    /// The inline style of the list, over the library's look (its height:
    /// `maxHeight`).
    #[prop(default)]
    pub list_style: Prop<Style>,
    /// Tailwind classes of each row: they add to the library's look (its
    /// highlight is a class too, which the app's follow).
    pub item_class: Prop<Option<SharedString>>,
    /// The inline style of each row, over the library's look.
    #[prop(default)]
    pub item_style: Prop<TextPartStyle>,
    /// Tailwind classes of each group heading.
    pub label_class: Prop<Option<SharedString>>,
    /// The inline style of each group heading, over the library's look.
    #[prop(default)]
    pub label_style: Prop<TextPartStyle>,
    /// Tailwind classes of each separator between groups.
    pub separator_class: Prop<Option<SharedString>>,
    /// The inline style of each separator, over the library's look.
    #[prop(default)]
    pub separator_style: Prop<Style>,
    /// Tailwind classes of each row's shortcut.
    pub shortcut_class: Prop<Option<SharedString>>,
    /// The inline style of each row's shortcut, over the library's look.
    #[prop(default)]
    pub shortcut_style: Prop<TextPartStyle>,
}

/// The events of a [`Command`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum CommandEvent {
    /// The user chose an item (Return, a press): its id.
    #[args(id)]
    Select(SharedString),
    /// The highlight moved (the keys, the pointer, a new query or new
    /// items, the ref's `highlight`): the highlighted item's id, `null`
    /// while none is.
    #[args(highlighted)]
    HighlightChange(Option<SharedString>),
    /// The user typed in the search field, or Escape cleared it: the
    /// query. Set `query` to follow it.
    #[args(query)]
    QueryChange(SharedString),
    /// Escape with an empty query: close what holds the command (a
    /// `CommandDialog` closes itself).
    Cancel,
}

/// The methods of a [`Command`]'s ref: `nsh/base`'s.
pub struct CommandApi {
    inner: ComponentRef<BaseCommand>,
}

impl CommandApi {
    fn base(&self) -> Option<Rc<BaseCommandApi>> {
        self.inner.api::<BaseCommandApi>()
    }
}

#[methods]
impl CommandApi {
    /// Moves the keyboard focus to the search field (without one, to the
    /// command).
    pub fn focus(&self) {
        if let Some(api) = self.base() {
            api.focus();
        }
    }

    /// Highlights the item of `id` and scrolls it into view. An item that
    /// is not shown, a disabled one or an unknown id does nothing (and is
    /// logged).
    pub fn highlight(&self, id: String) {
        if let Some(api) = self.base() {
            api.highlight(id);
        }
    }

    /// How many items the query shows, disabled ones included.
    pub fn matched_count(&self) -> u32 {
        self.base().map_or(0, |api| api.matched_count())
    }
}

/// What a `CommandDialog` tells the `Command` inside it.
#[derive(Clone)]
struct InDialog {
    close_on_select: Prop<bool>,
    close_on_escape: Prop<bool>,
    /// Reports `onCancel` without closing (`closeOnEscape` false).
    cancelled: Rc<dyn Fn()>,
}

/// A command palette: a search field over the app's commands (`items`),
/// filtered as the user types (the label or a keyword holds the query,
/// ignoring case; groups with no match go), with Up and Down moving the
/// highlight, Return or a press choosing (`onSelect({ id })`) and Escape
/// clearing the query, then reporting `onCancel`. The rows show the part
/// of each label the query matches, the item's shortcut at the end and a
/// check while it is checked; a list of thousands makes only the rows in
/// view. On the page it draws its own surface; put it in a
/// `CommandDialog` for a ⌘K palette.
#[component(methods = CommandApi)]
pub fn Command(props: CommandProps, cx: Scope<CommandEvent>) -> impl IntoElement {
    provide_text_color();
    provide_icon_size(move || props.size.get());
    let t = theme();
    let size = props.size;
    let in_dialog = use_context::<InDialog>();
    let modal = in_dialog.as_ref().and_then(|_| dialog_context());
    // Inside a dialog's panel or a popup, their surface is its surface.
    let framed = in_dialog.is_none() && !crate::foundation::popup::in_popup();
    let select_dialog = in_dialog.clone();
    let cancel_dialog = in_dialog.clone();

    // The query: the app's, else its own; always passed to `nsh/base`
    // controlled, so the rows' emphasis reads the query they are filtered
    // by.
    let own_query = signal(props.default_query.get_untracked().unwrap_or_default());
    let query = computed(move || props.query.get().unwrap_or_else(|| own_query.get()));
    let inner = component_ref::<BaseCommand>();
    cx.methods(CommandApi { inner });

    let placeholder = move || {
        props
            .placeholder
            .get()
            .unwrap_or_else(|| labels::text(Label::Search))
    };
    let select_modal = modal.clone();
    let cancel_modal = modal;
    // In a `CommandDialog` the field focuses itself as it is made, where
    // NSH gives an opening dialog's first control the focus (the desktops
    // and the web): from TSX the command is made a commit after the
    // dialog's panel, which then has no control to give it to.
    let focused_in_dialog = in_dialog.is_some() && {
        let os = os();
        os.is_desktop() || os == Os::Web
    };
    let mut root = base_command()
        .component_ref(&inner)
        .items(props.items)
        .query(move || Some(query.get()))
        .searchable(props.searchable)
        .filterable(props.filterable)
        .placeholder(move || Some(placeholder()))
        .search_accessibility_label(move || Some(placeholder()))
        .accessibility_label(props.accessibility_label)
        .auto_focus(move || props.auto_focus.get() || focused_in_dialog)
        .loading(props.loading)
        .separator(props.separator)
        .on_select(move |id: &SharedString| {
            cx.emit(CommandEvent::Select(id.clone()));
            if let (Some(d), Some(inside)) = (&select_modal, &select_dialog)
                && inside.close_on_select.get_untracked()
            {
                (d.close)(OpenChangeReason::Select);
            }
        })
        .on_highlight_change(move |id: &Option<SharedString>| {
            cx.emit(CommandEvent::HighlightChange(id.clone()))
        })
        .on_query_change(move |typed: &SharedString| {
            if props.query.get_untracked().is_none() {
                own_query.set(typed.clone());
            }
            cx.emit(CommandEvent::QueryChange(typed.clone()))
        })
        .on_cancel(move || {
            cx.emit(CommandEvent::Cancel);
            // Escape on an empty query is the dialog's Escape: it closes
            // it as the "×" would, or only reports it.
            if let (Some(d), Some(inside)) = (&cancel_modal, &cancel_dialog) {
                if inside.close_on_escape.get_untracked() {
                    (d.cancel)();
                } else {
                    (inside.cancelled)();
                }
            }
        });
    // The app's header and footer, placed here: a slot handed on to
    // `nsh/base`'s would not render.
    if props.header.get_untracked().is_some() {
        root = root.header(props.header.place(|e| e).into_element());
    }
    if props.footer.get_untracked().is_some() {
        root = root.footer(props.footer.place(|e| e).into_element());
    }
    if is_terminal() {
        // `nsh/base`'s terminal rows.
        return root;
    }

    // The surface: on the page, the popup's look without its motion; in a
    // dialog or a popup, none (theirs is around it).
    root = reset_inherited(root)
        .flex_col()
        .w_full()
        .overflow_hidden()
        .text_color(move || t.color(POPOVER_FOREGROUND))
        .text_size(move || t.length(TEXT_SM))
        .line_height(move || line_height(t.length(TEXT_SM)));
    if framed {
        root = root
            .bg(move || t.color(POPOVER))
            .border(move || t.length(BORDER_WIDTH))
            .border_color(move || t.color(POPOVER_BORDER))
            .rounded(move || t.length(POPOVER_RADIUS))
            .style_with(move |s| {
                s.shadow(shadow::box_shadows(
                    t,
                    shadow::level(t.number(COMMAND_SHADOW)),
                ))
            });
    }

    // The search bar: the magnifier, the field, a spinner while loading;
    // a row's height and the bar's padding, the line under it.
    let pad_y = if in_dialog.is_some() {
        COMMAND_DIALOG_SEARCH_PADDING_Y
    } else {
        COMMAND_SEARCH_PADDING_Y
    };
    let search_bar = move || {
        let size = size.get();
        let look = StyleRefinement::default()
            .flex_row()
            .items_center()
            .flex_shrink_0()
            .gap(t.length(SPACING) * 2.0)
            .h(t.length(item_height_token(size)) + t.length(pad_y) * 2.0)
            .px(t.length(MENU_PADDING) + t.length(MENU_ITEM_PADDING_X))
            .border_b(t.length(BORDER_WIDTH))
            .border_color(t.color(MENU_SEPARATOR));
        Style::from(look).then(&props.search_bar_style.get())
    };
    let search = move || {
        let font_size = t.length(item_font_size_token(size.get()));
        let look = StyleRefinement::default()
            .flex_1()
            .self_stretch()
            .min_w(px(0.0))
            .p(px(0.0))
            .text_size(font_size)
            .line_height(line_height(font_size))
            .text_color(t.color(POPOVER_FOREGROUND))
            .placeholder_color(t.color(INPUT_PLACEHOLDER_FOREGROUND));
        InputPartStyle::from(Style::from(look).then(&Style::from(props.search_style.get())))
    };
    let side = move || t.length(icon_size_token(size.get()));
    root = root
        .search_prefix(
            icon_view(t, || IconName::Search, side)
                .flex_shrink_0()
                .text_color(move || t.color(COMMAND_ICON_FOREGROUND))
                .app_class(props.icon_class)
                .inline_style(move || props.icon_style.get()),
        )
        .search_suffix(
            // Made only while loading, as Button's: a hidden spinner would
            // still turn, and still be a progress bar to screen readers.
            view()
                .flex_shrink_0()
                .style_when(move || !props.loading.get(), |s| s.hidden())
                .text_color(move || t.color(MUTED_FOREGROUND))
                .child(dynamic(move || props.loading.get().then(spinner))),
        );

    // The empty state: the app's, else the library's words, centered.
    root = root.empty(
        view()
            .py(move || t.length(SPACING) * 6.0)
            .items_center()
            .text_size(move || t.length(TEXT_SM))
            .line_height(move || line_height(t.length(TEXT_SM)))
            .text_color(move || t.color(COMMAND_EMPTY_FOREGROUND))
            .child(match props.empty.get_untracked() {
                Some(_) => props.empty.place(|e| e).into_element(),
                None => text(move || labels::text(Label::NoItems)).into_element(),
            }),
    );

    // The rows: the menu look, its highlight a class from the tokens.
    let list = move || {
        let look = StyleRefinement::default()
            .p(t.length(MENU_PADDING))
            .max_h(t.length(COMMAND_LIST_MAX_HEIGHT));
        Style::from(look).then(&props.list_style.get())
    };
    // The group headings: the menu's (Select's and Combobox's), as the
    // `TextPartStyle` `nsh/base` takes for them.
    let heading = move || {
        TextPartStyle::from(
            menu::heading_look(t, size.get()).then(&Style::from(props.label_style.get())),
        )
    };
    let separator = move || {
        Style::from(menu::separator(StyleRefinement::default(), t))
            .then(&props.separator_style.get())
    };
    {
        let parts = root.__element().__props_mut();
        parts.search_bar_class = props.search_bar_class;
        parts.search_bar_style = Prop::from(IntoReactive::<Style>::into_reactive(search_bar));
        parts.search_class = props.search_class;
        parts.search_style = Prop::from(IntoReactive::<InputPartStyle>::into_reactive(search));
        parts.list_class = props.list_class;
        parts.list_style = Prop::from(IntoReactive::<Style>::into_reactive(list));
        parts.item_class = Prop::from(IntoReactive::<Option<SharedString>>::into_reactive(
            move || Some(menu::list_item_class(t, props.item_class.get())),
        ));
        parts.item_style = menu::list_item_style(t, size, props.item_style);
        parts.group_class = props.label_class;
        parts.group_style = Prop::from(IntoReactive::<TextPartStyle>::into_reactive(heading));
        parts.separator_class = props.separator_class;
        parts.separator_style = Prop::from(IntoReactive::<Style>::into_reactive(separator));
    }
    // The part of each label to emphasize: the query `nsh/base` filters
    // by, trimmed as it trims it; none while the field is not shown.
    let emphasis = computed(move || {
        if props.searchable.get() {
            query.with(|q| SharedString::from(q.trim().to_string()))
        } else {
            SharedString::default()
        }
    });
    root.render_item(row(t, props.clone(), emphasis))
}

/// A row's content: the label with the part the query matches (or the
/// app's `renderItem`), the shortcut at the end, a check while the item is
/// checked; dimmed while disabled.
fn row(
    t: Theme,
    props: CommandProps,
    query: Memo<SharedString>,
) -> impl Fn(&CommandEntry) -> View + 'static {
    let size = props.size;
    move |entry: &CommandEntry| {
        let label = match props.render_item.get() {
            Some(render) => render
                .render(format!("item:{}", entry.id), entry.clone())
                .flex_1()
                .min_w(px(0.0))
                .into_element(),
            None => matched_text(t, query, entry.label.clone()),
        };
        let side = move || t.length(icon_size_token(size.get()));
        let shortcut = entry.shortcut_label.clone().map(|keys| {
            menu::end_lane(menu::shortcut(text(keys), t), t)
                .app_class(props.shortcut_class)
                .inline_style(move || props.shortcut_style.get())
        });
        let check = entry
            .checked
            .then(|| menu::end_lane(icon_view(t, || IconName::Check, side).flex_shrink_0(), t));
        view()
            .flex_row()
            .items_center()
            .gap(move || t.length(MENU_ITEM_GAP))
            .when(entry.disabled, |v| {
                v.opacity(move || t.number(OPACITY_DISABLED))
            })
            .child(label)
            .child(shortcut)
            .child(check)
    }
}

/// The props of [`CommandDialog`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct CommandDialogProps {
    /// Open (controlled): the app sets it in `onOpenChange`. Left out, the
    /// dialog keeps its own state.
    pub open: Prop<Option<bool>>,
    /// Open at first, while `open` is left out.
    #[prop(default)]
    pub default_open: Prop<bool>,
    /// Escape with an empty query closes it (default true); either way
    /// `onCancel` hears it. Escape with a query clears the query first.
    #[prop(default = true)]
    pub close_on_escape: Prop<bool>,
    /// A press on the overlay closes it (default true); either way
    /// `onCancel` hears it.
    #[prop(default = true)]
    pub close_on_backdrop_press: Prop<bool>,
    /// Choosing a command closes it (default true), reported as
    /// `onOpenChange({ open: false, reason: "select" })` after the
    /// command's `onSelect`.
    #[prop(default = true)]
    pub close_on_select: Prop<bool>,
    /// Its name for screen readers; left out, "Command palette" (`labels`,
    /// translatable).
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Tailwind classes of the panel, after its own look (its width:
    /// `max-w-[640px]`).
    pub class: Prop<Option<SharedString>>,
    /// The inline style of the panel, after its own look and classes.
    #[prop(default)]
    pub style: Prop<Style>,
    /// Its content: a `Command`, made on each opening.
    #[prop(lazy)]
    pub children: Prop<Children>,
}

/// `CommandDialog`'s panel: the command's bar and list reach its edges.
const PANEL_CLASS: &str = "p-0 gap-0 overflow-hidden";

/// A command palette in a dialog: a `Dialog` whose panel, near the
/// window's top, holds a `Command` (its child) with no frame of its own.
/// Opening it focuses the search field; Escape clears the query, then
/// closes it; choosing a command closes it (`closeOnSelect`). The app
/// opens it (`open`): from its shortcut (⌘K) or a button of its own.
#[component]
pub fn CommandDialog(props: CommandDialogProps, cx: Scope<DialogEvent>) -> impl IntoElement {
    provide_context(InDialog {
        close_on_select: props.close_on_select,
        close_on_escape: props.close_on_escape,
        cancelled: Rc::new(move || cx.emit(DialogEvent::Cancel)),
    });
    let label = props.accessibility_label;
    let children = props.children;
    let close_on_escape = props.close_on_escape;
    // The panel's own look as classes before the app's, so the app's
    // `class` can still pad it.
    let class = props.class;
    let mut content = dialog_content()
        .placement(DialogPlacement::Top)
        .show_close_button(false)
        .class(move || {
            Some(SharedString::from(match class.get() {
                Some(app) => format!("{PANEL_CLASS} {app}"),
                None => PANEL_CLASS.to_string(),
            }))
        })
        .child(children);
    content.__element().__props_mut().style = props.style;
    dialog()
        .open(props.open)
        .default_open(props.default_open)
        .close_on_escape(close_on_escape)
        .close_on_backdrop_press(props.close_on_backdrop_press)
        .accessibility_label(move || {
            Some(
                label
                    .get()
                    .unwrap_or_else(|| labels::text(Label::CommandPalette)),
            )
        })
        // Its field and results sit where toasts stack: they stay under
        // its overlay (Dialog's `toasts`).
        .toasts(false)
        .on_open_change(move |e: &DialogEvent| cx.emit(e.clone()))
        .on_open(move || cx.emit(DialogEvent::Open))
        .on_close(move || cx.emit(DialogEvent::Close))
        .on_cancel(move || cx.emit(DialogEvent::Cancel))
        .child(content)
}
