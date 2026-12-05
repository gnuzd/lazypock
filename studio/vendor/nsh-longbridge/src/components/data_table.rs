//! `DataTable`: a data table on `nsh/base`'s `DataTable` (virtualized rows
//! and columns, sorting, selection, resizing, moving, fixed columns,
//! loading more, the keyboard, the grid role for screen readers), drawn
//! with `Table`'s look. The library adds the parts' look (classes generated
//! from the tokens), `size`, the bordered box, and a checkbox column. API:
//! `docs/components/data-table.md`.

use nsh_base::{
    DataTable as BaseDataTable, DataTableApi as BaseApi, DataTableEvent as BaseEvent,
    data_table as base_data_table,
};
use nsh_core::{
    element::{Renderer, component_ref},
    prelude::*,
};

pub use nsh_base::{
    DataTableAlign, DataTableCell, DataTableCellClass, DataTableCellPosition, DataTableCellRange,
    DataTableClasses, DataTableColumn, DataTableColumnGroup, DataTableColumnMove,
    DataTableColumnPress, DataTableContextMenu, DataTableDump, DataTableHeaderCell, DataTablePress,
    DataTableRange, DataTableRows, DataTableSelection, DataTableSort, DataTableSortDirection,
    DataTableStyles, DataTableTarget, data_table::ColumnFixed,
};

use crate::{
    components::{
        checkbox::{self, checkbox},
        table::{
            TABLE_BORDER, TABLE_CAPTION_FOREGROUND, TABLE_CELL_PADDING_X, TABLE_HEAD_FOREGROUND,
            TABLE_ROW_HOVER, TABLE_ROW_SELECTED, head_height_token, row_height_token,
        },
    },
    foundation::{
        class::Classes,
        icon::provide_text_color,
        labels::{self, Label},
        size::{Size, pointer},
        typography::font_size_token,
    },
    theme::{
        Theme,
        seeds::SPACING,
        semantic::{
            BORDER, BORDER_WIDTH, FOREGROUND, MUTED, MUTED_FOREGROUND, RADIUS_MD, RADIUS_SM, RING,
            RING_OPACITY, RING_WIDTH, TEXT_SM, TEXT_XS,
        },
        theme,
    },
    tokens,
};

tokens! {
    /// The edge of the table's box.
    DATA_TABLE_BORDER: Color = "data-table-border" => |t| t.color(TABLE_BORDER),
    /// The corner radius of the table's box.
    DATA_TABLE_RADIUS: Length = "data-table-radius" => |t| t.length(RADIUS_MD),
    /// The fill of odd rows with `stripe`.
    DATA_TABLE_ROW_ODD: Color = "data-table-row-odd" => |t| t.color(MUTED).opacity(0.5),
    /// A sort button's chevrons (the direction in use takes
    /// `table-head-foreground`).
    DATA_TABLE_SORT_FOREGROUND: Color = "data-table-sort-foreground" => |t| t.color(MUTED_FOREGROUND),
    /// A column's resize line under the pointer.
    DATA_TABLE_RESIZE_HANDLE_HOVER: Color = "data-table-resize-handle-hover" => |t| t.color(BORDER),
    /// The line where a moved column will land.
    DATA_TABLE_MOVE_INDICATOR: Color = "data-table-move-indicator" => |t| t.color(RING),
    /// The line at the fixed columns' edge.
    DATA_TABLE_FIXED_EDGE: Color = "data-table-fixed-edge" => |t| t.color(TABLE_BORDER),
    /// The edge of a selected cell.
    DATA_TABLE_SELECTION_OUTLINE: Color = "data-table-selection-outline" => |t| t.color(RING),
    /// The checkbox column's width at `md`: a box and a cell's padding on
    /// each side.
    DATA_TABLE_CHECKBOX_WIDTH: Length = "data-table-checkbox-width" => |t| t.length(checkbox::CHECKBOX_SIZE_MD) + t.length(TABLE_CELL_PADDING_X) * 2.0,
}

/// The opacity of a range of cells' fill over `data-table-selection-outline`.
const SELECTION_FILL_OPACITY: f32 = 0.1;

/// The key of the checkbox column.
pub const CHECKBOX_COLUMN: &str = "nlb-select";

/// The props of [`DataTable`]: `nsh/base`'s, passed through, and the
/// library's (`size`, the checkbox column).
#[derive(Clone, PartialEq, Props)]
pub struct DataTableProps {
    /// The columns, left to right. Fixed ones lead.
    #[prop(default)]
    pub columns: Prop<Vec<DataTableColumn>>,
    /// The rows: objects whose fields the columns' `key`s name, or arrays
    /// the columns index.
    #[prop(default)]
    pub data: Prop<DataTableRows>,
    /// How many rows there are, when the app holds only some in `data`.
    pub row_count: Prop<Option<u32>>,
    /// The row of the data's first row (default 0).
    #[prop(default)]
    pub data_start: Prop<u32>,
    /// Classes of the rows given, by their place in `data`, after the
    /// library's.
    #[prop(default)]
    pub row_classes: Prop<Vec<SharedString>>,
    /// Classes of single cells (a data row and a column).
    #[prop(default)]
    pub cell_classes: Prop<Vec<DataTableCellClass>>,
    /// The table's size (`xs`, `sm`, `md`, `lg`): row and title heights and
    /// type, as `Table`'s.
    #[prop(default)]
    pub size: Prop<Size>,
    /// A body row's height, over the size's.
    pub row_height: Prop<Option<Points>>,
    /// A title row's height, over the size's.
    pub header_height: Prop<Option<Points>>,
    /// Labels above the columns, the lowest level first.
    #[prop(default)]
    pub groups: Prop<Vec<Vec<DataTableColumnGroup>>>,
    /// What the data is sorted by, shown on the title; the app sorts.
    pub sort: Prop<Option<DataTableSort>>,
    /// Whether rows select (default true).
    #[prop(default = true)]
    pub row_selectable: Prop<bool>,
    /// Whether columns select (default true).
    #[prop(default = true)]
    pub column_selectable: Prop<bool>,
    /// Whether cells select (default false).
    #[prop(default)]
    pub cell_selectable: Prop<bool>,
    /// With `cellSelectable`, whether a drag or a Shift press selects a
    /// rectangle of cells (default false).
    #[prop(default)]
    pub cell_range_selectable: Prop<bool>,
    /// Whether a press with Shift or the secondary modifier selects
    /// (default true).
    #[prop(default = true)]
    pub select_on_modifier_press: Prop<bool>,
    /// What is selected, when the app sets it.
    pub selection: Prop<Option<DataTableSelection>>,
    /// The arrow keys go around the ends.
    #[prop(default = true)]
    pub loop_selection: Prop<bool>,
    /// A column of row numbers at the left.
    pub row_header: Prop<Option<bool>>,
    /// What screen readers call the table.
    pub accessibility_label: Prop<Option<SharedString>>,
    /// Odd rows get a faint fill.
    #[prop(default)]
    pub stripe: Prop<bool>,
    /// Whether a drag of a column's edge resizes it (default true).
    #[prop(default = true)]
    pub resizable_columns: Prop<bool>,
    /// Whether a drag of a title moves its column (default true).
    #[prop(default = true)]
    pub movable_columns: Prop<bool>,
    /// The table is loading: the `loadingView` shows.
    #[prop(default)]
    pub loading: Prop<bool>,
    /// There are more rows to load.
    #[prop(default)]
    pub has_more: Prop<bool>,
    /// How many rows from the last make `onLoadMore` fire (default 20).
    #[prop(default = 20)]
    pub load_more_threshold: Prop<u32>,
    /// The font family of cells.
    pub font_family: Prop<Option<SharedString>>,
    /// The font size of cells, over the size's.
    pub font_size: Prop<Option<Points>>,
    /// The scroll bars (default true).
    #[prop(default = true)]
    pub scrollbar: Prop<bool>,
    /// The vertical scroll bar, else as `scrollbar`.
    pub vertical_scrollbar: Prop<Option<bool>>,
    /// The horizontal scroll bar, else as `scrollbar`.
    pub horizontal_scrollbar: Prop<Option<bool>>,
    /// Whether scrolling bounces at the ends (default true).
    #[prop(default = true)]
    pub bounces: Prop<bool>,
    /// The cells of the app's own (only those in view): with it, every
    /// cell is the app's.
    pub render_cell: Prop<Option<Renderer<DataTableCell>>>,
    /// A title drawn by the app, across its cell.
    pub render_header_cell: Prop<Option<Renderer<DataTableHeaderCell>>>,
    /// What shows when there are no rows.
    pub empty: Prop<Option<Slot>>,
    /// What shows over the rows while `loading`.
    pub loading_view: Prop<Option<Slot>>,
    /// Classes of the table's parts, after the library's.
    #[prop(default)]
    pub classes: Prop<DataTableClasses>,
    /// Inline styles of the table's parts, over the classes.
    #[prop(default)]
    pub styles: Prop<DataTableStyles>,
    /// A first column, fixed at the start, with a `Checkbox` per row and a
    /// "select all" one in its title.
    #[prop(default)]
    pub checkbox_column: Prop<bool>,
    /// The checked rows, by their place in `data` (row `dataStart + i` is
    /// `checkedRows[i]`); missing entries are unchecked.
    #[prop(default)]
    pub checked_rows: Prop<Vec<bool>>,
}

impl std::fmt::Debug for DataTableProps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataTableProps").finish_non_exhaustive()
    }
}

/// The events of a [`DataTable`].
#[derive(Debug, Clone, PartialEq, Event)]
pub enum DataTableEvent {
    /// The user changed the selection.
    #[args(selection)]
    SelectionChange(Option<DataTableSelection>),
    /// A row or a cell was pressed.
    #[args(event)]
    RowPress(DataTablePress),
    /// A title was pressed.
    #[args(event)]
    ColumnPress(DataTableColumnPress),
    /// A row, cell or title was pressed twice.
    #[args(target)]
    DoublePress(DataTableTarget),
    /// The focused row was activated (Return).
    #[args(row)]
    RowActivate(u32),
    /// A context menu was asked for.
    #[args(event)]
    ContextMenu(DataTableContextMenu),
    /// The user pressed a sortable title: what to sort by next.
    #[args(sort)]
    SortChange(Option<DataTableSort>),
    /// The user resized a column.
    #[args(key, width)]
    ColumnResize(SharedString, Points),
    /// The user moved a column.
    #[args(event)]
    ColumnMove(DataTableColumnMove),
    /// The rows in view changed.
    #[args(range)]
    VisibleRowsChange(DataTableRange),
    /// The scrolling columns in view changed.
    #[args(range)]
    VisibleColumnsChange(DataTableRange),
    /// The rows in view came near the last while `hasMore`.
    LoadMore,
    /// A row's box was pressed: the data row and the value it asks for.
    #[args(row, checked)]
    CheckedChange(u32, bool),
    /// The title's box was pressed: `true` to check every row of `data`,
    /// `false` to uncheck them.
    #[args(checked)]
    CheckedAllChange(bool),
}

/// The methods of a [`DataTable`]'s ref: `nsh/base`'s, the checkbox
/// column left out of the column indexes.
pub struct DataTableApi {
    inner: ComponentRef<BaseDataTable>,
    shift: Memo<bool>,
}

impl DataTableApi {
    fn base(&self) -> Option<std::rc::Rc<BaseApi>> {
        self.inner.api::<BaseApi>()
    }
}

#[methods]
impl DataTableApi {
    /// Scrolls row `row` into view.
    pub fn scroll_to_row(&self, row: u32, animated: Option<bool>) {
        if let Some(api) = self.base() {
            api.scroll_to_row(row, animated);
        }
    }

    /// Scrolls the column `key` into view.
    pub fn scroll_to_column(&self, key: String, animated: Option<bool>) {
        if let Some(api) = self.base() {
            api.scroll_to_column(key, animated);
        }
    }

    /// What is selected, `null` for nothing.
    pub fn selection(&self) -> Option<DataTableSelection> {
        let shift = self.shift.get_untracked();
        self.base()
            .and_then(|api| api.selection())
            .map(|s| from_base_selection(s, shift))
    }

    /// Selects (`null`: nothing) and brings it into view.
    pub fn select(&self, selection: Option<DataTableSelection>) {
        let shift = self.shift.get_untracked();
        if let Some(api) = self.base() {
            api.select(selection.map(|s| to_base_selection(s, shift)));
        }
    }

    /// The rows in view.
    pub fn visible_rows(&self) -> DataTableRange {
        self.base()
            .map(|api| api.visible_rows())
            .unwrap_or_default()
    }

    /// The scrolling columns in view.
    pub fn visible_columns(&self) -> DataTableRange {
        let shift = self.shift.get_untracked();
        self.base()
            .map(|api| from_base_range(api.visible_columns(), shift))
            .unwrap_or_default()
    }

    /// The widths now, by the columns' order in `columns`.
    pub fn column_widths(&self) -> Vec<Points> {
        let skip = usize::from(self.shift.get_untracked());
        self.base()
            .map(|api| api.column_widths().into_iter().skip(skip).collect())
            .unwrap_or_default()
    }

    /// Sets the width of the column `key` (within its limits).
    pub fn set_column_width(&self, key: String, width: Points) {
        if let Some(api) = self.base() {
            api.set_column_width(key, width);
        }
    }

    /// Fits the column `key` to its widest text and title; the width.
    pub fn fit_column(&self, key: String) -> Result<Points, JsError> {
        match self.base() {
            Some(api) => api.fit_column(key),
            None => Ok(px(0.0)),
        }
    }

    /// The texts of rows `start` to `end` and of the titles, as shown,
    /// without the checkbox column.
    pub fn dump(&self, start: Option<u32>, end: Option<u32>) -> DataTableDump {
        let skip = usize::from(self.shift.get_untracked());
        let Some(api) = self.base() else {
            return DataTableDump::default();
        };
        let mut dump = api.dump(start, end);
        if skip > 0 {
            dump.headers = dump.headers.into_iter().skip(skip).collect();
            for row in &mut dump.rows {
                *row = std::mem::take(row).into_iter().skip(skip).collect();
            }
        }
        dump
    }

    /// Puts the selection's text on the clipboard.
    pub fn copy(&self) {
        if let Some(api) = self.base() {
            api.copy();
        }
    }

    /// Gives the table the keyboard.
    pub fn focus(&self) {
        if let Some(api) = self.base() {
            api.focus();
        }
    }

    /// What the last context menu was asked for at.
    pub fn menu_target(&self) -> Option<DataTableTarget> {
        let shift = self.shift.get_untracked();
        self.base()
            .and_then(|api| api.menu_target())
            .map(|t| from_base_target(t, shift))
    }

    /// Drops the context menu's mark.
    pub fn clear_menu_target(&self) {
        if let Some(api) = self.base() {
            api.clear_menu_target();
        }
    }

    /// Takes the keyboard from the table.
    pub fn blur(&self) {
        if let Some(api) = self.base() {
            api.blur();
        }
    }
}

/// A column index of `nsh/base`'s table as the app counts it (the checkbox
/// column left out); `None` for the checkbox column.
fn from_base(column: u32, shift: bool) -> Option<u32> {
    if shift {
        column.checked_sub(1)
    } else {
        Some(column)
    }
}

/// The app's column index as `nsh/base`'s table counts it.
fn to_base(column: u32, shift: bool) -> u32 {
    column + u32::from(shift)
}

fn from_base_selection(mut s: DataTableSelection, shift: bool) -> DataTableSelection {
    s.column = s.column.and_then(|c| from_base(c, shift));
    // A range's cells never lie in the checkbox column, which does not
    // select.
    s.range = s
        .range
        .map(|r| map_range(r, |c| c.saturating_sub(u32::from(shift))));
    s
}

fn to_base_selection(mut s: DataTableSelection, shift: bool) -> DataTableSelection {
    s.column = s.column.map(|c| to_base(c, shift));
    s.range = s.range.map(|r| map_range(r, |c| to_base(c, shift)));
    s
}

/// `range` with `column` applied to the column of each of its cells.
fn map_range(mut range: DataTableCellRange, column: impl Fn(u32) -> u32) -> DataTableCellRange {
    let cell = |mut p: DataTableCellPosition| {
        p.column = column(p.column);
        p
    };
    range.start = cell(range.start);
    range.end = cell(range.end);
    range.active = range.active.map(cell);
    range
}

fn from_base_target(mut t: DataTableTarget, shift: bool) -> DataTableTarget {
    t.column = t.column.and_then(|c| from_base(c, shift));
    t
}

fn from_base_range(mut r: DataTableRange, shift: bool) -> DataTableRange {
    if shift {
        r.start = r.start.saturating_sub(1);
        r.end = r.end.saturating_sub(1);
    }
    r
}

/// A data table: any number of rows and columns, only those in view made;
/// sorting, selection, resizing, moving and fixed columns; in a bordered,
/// rounded box with `Table`'s rows, titles and cells. `checkboxColumn` adds
/// a box per row and a "select all" box, the checked rows lit.
#[component(methods = DataTableApi)]
pub fn DataTable(props: DataTableProps, cx: Scope<DataTableEvent>) -> impl IntoElement {
    provide_text_color();
    let t = theme();
    let size = computed(move || props.size.get());
    let shift = computed(move || props.checkbox_column.get());
    let inner = component_ref::<BaseDataTable>();
    cx.methods(DataTableApi { inner, shift });

    // The checkbox column first, the app's columns after. A fit makes room
    // for the cells' padding, the library's, besides the app's own
    // `fit_padding` (`nsh/base` measures the text alone).
    let columns = computed(move || {
        let padding = t.length(TABLE_CELL_PADDING_X) * 2.0;
        let mut columns = props.columns.get();
        for column in &mut columns {
            column.fit_padding = Some(column.fit_padding.unwrap_or_default() + padding);
        }
        if shift.get() {
            let mut select = DataTableColumn::default();
            select.key = CHECKBOX_COLUMN.into();
            select.title = Some(SharedString::default());
            select.width = Some(checkbox_width(t, size.get()));
            select.min_width = select.width;
            select.max_width = select.width;
            select.align = DataTableAlign::Center;
            select.fixed = ColumnFixed::Left;
            select.resizable = Some(false);
            select.movable = Some(false);
            select.selectable = Some(false);
            columns.insert(0, select);
        }
        columns
    });
    // The rows' own looks: checked rows lit, the last row without its edge,
    // then the app's.
    let row_classes = computed(move || {
        let app = props.row_classes.get();
        let checked = props.checked_rows.get();
        let len = props.data.with(DataTableRows::len);
        let start = props.data_start.get() as usize;
        let total = props
            .row_count
            .get()
            .map_or(start + len, |count| count as usize);
        let lit = Classes::new()
            .color("", "bg", t.color(TABLE_ROW_SELECTED))
            .color("hover", "bg", t.color(TABLE_ROW_SELECTED))
            .build();
        (0..len.max(app.len()))
            .map(|i| {
                let mut c = Classes::new();
                if shift.get() && checked.get(i).copied().unwrap_or(false) {
                    c = c.push(&lit);
                }
                if start + i + 1 == total {
                    c = c.push("border-b-0");
                }
                c.then(app.get(i).cloned())
            })
            .collect::<Vec<_>>()
    });
    let cell_classes = computed(move || {
        let shift = shift.get();
        props
            .cell_classes
            .get()
            .into_iter()
            .map(|mut c| {
                c.column = to_base(c.column, shift);
                c
            })
            .collect::<Vec<_>>()
    });
    let classes = computed(move || part_classes(t, props.classes.get(), shift.get()));
    let selection = move || {
        let shift = shift.get();
        props.selection.get().map(|s| to_base_selection(s, shift))
    };
    let custom_cells = computed(move || shift.get() || props.render_cell.with(Option::is_some));
    let custom_heads =
        computed(move || shift.get() || props.render_header_cell.with(Option::is_some));

    let mut root = base_data_table()
        .component_ref(&inner)
        .columns(move || columns.get())
        .data(props.data)
        .row_count(props.row_count)
        .data_start(props.data_start)
        .row_classes(move || row_classes.get())
        .cell_classes(move || cell_classes.get())
        .row_height(move || {
            props
                .row_height
                .get()
                .unwrap_or_else(|| t.length(row_height_token(size.get())))
        })
        .header_height(move || {
            Some(
                props
                    .header_height
                    .get()
                    .unwrap_or_else(|| t.length(head_height_token(size.get()))),
            )
        })
        .groups(props.groups)
        .sort(props.sort)
        .row_selectable(props.row_selectable)
        .column_selectable(props.column_selectable)
        .cell_selectable(props.cell_selectable)
        .cell_range_selectable(props.cell_range_selectable)
        .select_on_modifier_press(props.select_on_modifier_press)
        .selection(selection)
        .loop_selection(props.loop_selection)
        .row_header(props.row_header)
        .accessibility_label(props.accessibility_label)
        .stripe(props.stripe)
        .resizable_columns(props.resizable_columns)
        .movable_columns(props.movable_columns)
        .loading(props.loading)
        .has_more(props.has_more)
        .load_more_threshold(props.load_more_threshold)
        .font_family(props.font_family)
        .font_size(move || {
            props
                .font_size
                .get()
                .unwrap_or_else(|| t.length(font_size_token(size.get())))
        })
        .scrollbar(props.scrollbar)
        .vertical_scrollbar(props.vertical_scrollbar)
        .horizontal_scrollbar(props.horizontal_scrollbar)
        .bounces(props.bounces)
        .empty(props.empty.place(|content| content))
        .loading_view(props.loading_view.place(|content| content))
        .classes(move || classes.get())
        .styles(props.styles)
        .app_class(move || {
            // nsh 0.8.1 has no input_modality() getter (dev-line only): the
            // focus-visible ring stays on, as before that API.
            Some(root_class(t, true))
        })
        .on_selection_change(move |s: &Option<DataTableSelection>| {
            let shift = shift.get_untracked();
            cx.emit(DataTableEvent::SelectionChange(
                s.map(|s| from_base_selection(s, shift)),
            ));
        })
        .on_row_press(move |e: &DataTablePress| {
            let mut e = *e;
            e.column = e.column.and_then(|c| from_base(c, shift.get_untracked()));
            cx.emit(DataTableEvent::RowPress(e));
        })
        .on_column_press(move |e: &DataTableColumnPress| {
            let mut e = *e;
            if let Some(column) = from_base(e.column, shift.get_untracked()) {
                e.column = column;
                cx.emit(DataTableEvent::ColumnPress(e));
            }
        })
        .on_double_press(move |target: &DataTableTarget| {
            cx.emit(DataTableEvent::DoublePress(from_base_target(
                *target,
                shift.get_untracked(),
            )));
        })
        .on_row_activate(move |row: &u32| cx.emit(DataTableEvent::RowActivate(*row)))
        .on_context_menu(move |e: &DataTableContextMenu| {
            let mut e = *e;
            e.column = e.column.and_then(|c| from_base(c, shift.get_untracked()));
            cx.emit(DataTableEvent::ContextMenu(e));
        })
        .on_sort_change(move |sort: &Option<DataTableSort>| {
            cx.emit(DataTableEvent::SortChange(sort.clone()))
        })
        .on_column_resize(move |e: &BaseEvent| {
            if let BaseEvent::ColumnResize(key, width) = e {
                cx.emit(DataTableEvent::ColumnResize(key.clone(), *width));
            }
        })
        .on_column_move(move |e: &DataTableColumnMove| {
            let mut e = e.clone();
            if shift.get_untracked() {
                e.from = e.from.saturating_sub(1);
                e.to = e.to.saturating_sub(1);
                e.order.retain(|key| key != CHECKBOX_COLUMN);
            }
            cx.emit(DataTableEvent::ColumnMove(e));
        })
        .on_visible_rows_change(move |range: &DataTableRange| {
            cx.emit(DataTableEvent::VisibleRowsChange(*range))
        })
        .on_visible_columns_change(move |range: &DataTableRange| {
            cx.emit(DataTableEvent::VisibleColumnsChange(from_base_range(
                *range,
                shift.get_untracked(),
            )))
        })
        .on_load_more(move || cx.emit(DataTableEvent::LoadMore));

    let parts = root.__element().__props_mut();
    let render_cell = cell_renderer(props.clone(), t, size, shift, signal(Boxes::default()), cx);
    let render_head = head_renderer(props.clone(), size, shift, cx);
    parts.render_cell = Prop::from(
        IntoReactive::<Option<Renderer<DataTableCell>>>::into_reactive(move || {
            custom_cells.get().then(|| render_cell.clone())
        }),
    );
    parts.render_header_cell = Prop::from(
        IntoReactive::<Option<Renderer<DataTableHeaderCell>>>::into_reactive(move || {
            custom_heads.get().then(|| render_head.clone())
        }),
    );
    root
}

/// The checkbox column's width at `size`: the box and a cell's padding on
/// each side.
fn checkbox_width(t: Theme, size: Size) -> Points {
    t.length(DATA_TABLE_CHECKBOX_WIDTH) - t.length(checkbox::CHECKBOX_SIZE_MD)
        + t.length(checkbox::size_token(size))
}

/// The box around the table: its edge and corners, clipping the rows; the
/// table's text color; while `keyboard` is the input, the focus look on the
/// keyboard's focus inside it.
///
/// The focus is on a view inside `nsh/base`'s table, not on its root, so
/// the root shows it with `focus-within:`, and only while the keyboard is
/// the input (`focus-visible:` follows the same): a press that focuses the
/// table draws no ring.
fn root_class(t: Theme, keyboard: bool) -> SharedString {
    let class = Classes::new()
        .push("overflow-hidden tabular-nums")
        .length("", "border", t.length(BORDER_WIDTH))
        .color("", "border", t.color(DATA_TABLE_BORDER))
        .length("", "rounded", t.length(DATA_TABLE_RADIUS))
        .color("", "text", t.color(FOREGROUND));
    if !keyboard {
        return class.build();
    }
    let class = class.color("focus-within", "border", t.color(RING));
    if pointer() {
        class
            .length("focus-within", "ring", t.length(RING_WIDTH))
            .color(
                "focus-within",
                "ring",
                t.color(RING).opacity(t.number(RING_OPACITY)),
            )
            .build()
    } else {
        class.build()
    }
}

/// Every part's look from the tokens, the app's classes after each.
/// `checkboxes`: the checkbox column is on, its checked rows filled.
fn part_classes(t: Theme, app: DataTableClasses, checkboxes: bool) -> DataTableClasses {
    let x = t.length(TABLE_CELL_PADDING_X);
    let edge = t.length(BORDER_WIDTH);
    let border = t.color(TABLE_BORDER);
    let hover = t.color(TABLE_ROW_HOVER);
    let selected = t.color(TABLE_ROW_SELECTED);
    let head = || {
        Classes::new()
            .length("", "px", x)
            .color("", "text", t.color(TABLE_HEAD_FOREGROUND))
            .push("font-medium")
    };
    let mut c = DataTableClasses::default();
    let merge = |look: Classes, app: &Option<SharedString>| Some(look.then(app.clone()));
    c.root = app.root.clone();
    c.header = merge(
        Classes::new()
            .length("", "border-b", edge)
            .color("", "border", border),
        &app.header,
    );
    c.group_cell = merge(
        head()
            .push("justify-center")
            .length("", "border-b", edge)
            .color("", "border", border),
        &app.group_cell,
    );
    c.header_cell = merge(head(), &app.header_cell);
    c.header_content = merge(
        Classes::new().length("", "gap", t.length(SPACING)),
        &app.header_content,
    );
    c.header_cell_dragging = merge(
        Classes::new().color("", "bg", hover).push("opacity-80"),
        &app.header_cell_dragging,
    );
    c.header_cell_sorted = app.header_cell_sorted.clone();
    c.header_cell_selected = merge(
        Classes::new().color("", "bg", selected),
        &app.header_cell_selected,
    );
    let sort = Classes::new()
        .color("", "text", t.color(DATA_TABLE_SORT_FOREGROUND))
        .length("", "rounded", t.length(RADIUS_SM));
    let sort = if pointer() {
        sort.color("hover", "bg", hover)
    } else {
        sort
    };
    c.sort_indicator = merge(sort, &app.sort_indicator);
    let direction = || Classes::new().color("selected", "text", t.color(TABLE_HEAD_FOREGROUND));
    c.sort_ascending = merge(direction(), &app.sort_ascending);
    c.sort_descending = merge(direction(), &app.sort_descending);
    c.resize_handle = merge(
        // The band around the line is a `group`: its hover and press.
        Classes::new()
            .color("group-hover", "bg", t.color(DATA_TABLE_RESIZE_HANDLE_HOVER))
            .color(
                "group-active",
                "bg",
                t.color(DATA_TABLE_RESIZE_HANDLE_HOVER),
            ),
        &app.resize_handle,
    );
    c.move_indicator = merge(
        Classes::new().color("", "bg", t.color(DATA_TABLE_MOVE_INDICATOR)),
        &app.move_indicator,
    );
    c.row = merge(
        Classes::new()
            .length("", "border-b", edge)
            .color("", "border", border),
        &app.row,
    );
    c.row_odd = merge(
        Classes::new().color("", "bg", t.color(DATA_TABLE_ROW_ODD)),
        &app.row_odd,
    );
    c.row_hover = merge(
        if pointer() {
            Classes::new().color("", "bg", hover)
        } else {
            Classes::new()
        },
        &app.row_hover,
    );
    let outline = t.color(DATA_TABLE_SELECTION_OUTLINE);
    // With the checkbox column the fill means checked: the table's
    // selection (the keyboard's cursor) is an inset edge instead, so a
    // checked row and the selected one are told apart.
    c.row_selected = merge(
        if checkboxes {
            Classes::new()
                .length("", "inset-ring", edge)
                .color("", "inset-ring", outline)
        } else {
            Classes::new().color("", "bg", selected)
        },
        &app.row_selected,
    );
    c.row_active = merge(Classes::new().color("", "bg", hover), &app.row_active);
    c.cell = merge(Classes::new().length("", "px", x), &app.cell);
    c.cell_selected = merge(
        Classes::new()
            .color("", "bg", selected)
            .length("", "border", edge)
            .color("", "border", outline),
        &app.cell_selected,
    );
    c.cell_active = merge(Classes::new().color("", "bg", hover), &app.cell_active);
    // As its title (`headerCellSelected`).
    c.cell_column_selected = merge(
        Classes::new().color("", "bg", selected),
        &app.cell_column_selected,
    );
    let xs = t.length(TEXT_XS);
    c.row_header = merge(
        Classes::new()
            .push("justify-center")
            .color("", "text", t.color(MUTED_FOREGROUND))
            .length("", "text", xs)
            .length("", "border-r", edge)
            .color("", "border", border),
        &app.row_header,
    );
    c.row_header_highlighted = merge(
        Classes::new()
            .color("", "bg", selected)
            .color("", "text", t.color(TABLE_HEAD_FOREGROUND)),
        &app.row_header_highlighted,
    );
    c.row_header_corner = merge(
        Classes::new()
            .length("", "border-r", edge)
            .length("", "border-b", edge)
            .color("", "border", border),
        &app.row_header_corner,
    );
    c.fixed_edge = merge(
        Classes::new().color("", "bg", t.color(DATA_TABLE_FIXED_EDGE)),
        &app.fixed_edge,
    );
    // A range of cells (`cellRangeSelectable`): the fill lies over the
    // cells' text, so it is a light tint of the outline's color.
    c.selection_fill = merge(
        Classes::new().color("", "bg", outline.opacity(SELECTION_FILL_OPACITY)),
        &app.selection_fill,
    );
    c.selection_outline = merge(
        Classes::new()
            .length("", "border", edge)
            .color("", "border", outline),
        &app.selection_outline,
    );
    c.empty = merge(
        Classes::new()
            .push("items-center justify-center")
            .length("", "min-h", t.length(SPACING) * 24.0)
            .color("", "text", t.color(TABLE_CAPTION_FOREGROUND))
            .length("", "text", t.length(TEXT_SM)),
        &app.empty,
    );
    c
}

/// The row boxes' presses: the anchor of a Shift press's range and the
/// press under way.
#[derive(Clone, Copy, Default, PartialEq)]
struct Boxes {
    /// The row whose box was last pressed.
    anchor: Option<u32>,
    /// A box's change heard before its press: the row and the value it
    /// asked for (NSH does not promise which comes first).
    change: Option<(u32, bool)>,
    /// A box's press heard before its change: the row and whether Shift
    /// was held.
    press: Option<(u32, bool)>,
}

/// The rows of `data` from `anchor` to `row`, but `row`, whose box is not
/// already `next` (`checked(row)`): a Shift press's range, by data row.
fn range_to(anchor: u32, row: u32, next: bool, checked: impl Fn(u32) -> Option<bool>) -> Vec<u32> {
    let (from, to) = (anchor.min(row), anchor.max(row));
    (from..=to)
        .filter(|&r| r != row && checked(r).is_some_and(|c| c != next))
        .collect()
}

/// The cells, while the checkbox column is on or the app draws its own: a
/// box in the checkbox column, the app's cell (its column counted as the
/// app counts it), else the cell's text as the table would show it.
fn cell_renderer(
    props: DataTableProps,
    t: Theme,
    size: Memo<Size>,
    shift: Memo<bool>,
    boxes: Signal<Boxes>,
    cx: Scope<DataTableEvent>,
) -> Renderer<DataTableCell> {
    // A row's box, by data row: `None` outside `data`.
    let checked_at = move |row: u32| {
        let start = props.data_start.get_untracked();
        let len = props.data.with_untracked(DataTableRows::len) as u32;
        (row >= start && row < start + len).then(|| {
            props
                .checked_rows
                .with_untracked(|c| c.get((row - start) as usize).copied())
                .unwrap_or(false)
        })
    };
    // The box of `row` asked for `next`, Shift held or not: with Shift,
    // the rows from the anchor to it take the same value; it is the anchor
    // after.
    let pressed = move |row: u32, next: bool, held: bool| {
        if held && let Some(anchor) = boxes.get_untracked().anchor {
            for r in range_to(anchor, row, next, checked_at) {
                cx.emit(DataTableEvent::CheckedChange(r, next));
            }
        }
        boxes.update(|b| b.anchor = Some(row));
    };
    Renderer::new(move |cell: &DataTableCell| -> AnyElement {
        let row = cell.row;
        if shift.get_untracked() && cell.key == CHECKBOX_COLUMN {
            let checked = move || {
                let start = props.data_start.get();
                row.checked_sub(start)
                    .and_then(|i| props.checked_rows.with(|c| c.get(i as usize).copied()))
                    .unwrap_or(false)
            };
            return view()
                .flex_1()
                .flex_row()
                .items_center()
                .justify_center()
                .child(
                    checkbox()
                        .size(move || size.get())
                        .checked(checked)
                        .accessibility_label(move || {
                            Some(format!("{} {}", labels::text(Label::SelectRow), row + 1).into())
                        })
                        // A Shift press needs the box's change and its
                        // press's modifiers: whichever comes second acts.
                        .on_change(move |next: &bool| {
                            cx.emit(DataTableEvent::CheckedChange(row, *next));
                            match boxes.get_untracked().press {
                                Some((r, held)) if r == row => {
                                    boxes.update(|b| b.press = None);
                                    pressed(row, *next, held);
                                }
                                _ => boxes.update(|b| b.change = Some((row, *next))),
                            }
                        })
                        .__listen(
                            EventKind::Press,
                            Listener::from(move |payload: &EventPayload| {
                                let held =
                                    matches!(payload, EventPayload::Press(p) if p.modifiers.shift);
                                match boxes.get_untracked().change {
                                    Some((r, next)) if r == row => {
                                        boxes.update(|b| b.change = None);
                                        pressed(row, next, held);
                                    }
                                    _ => boxes.update(|b| b.press = Some((row, held))),
                                }
                            }),
                        ),
                )
                .into_element();
        }
        let mut cell = cell.clone();
        if let Some(column) = from_base(cell.column, shift.get_untracked()) {
            cell.column = column;
        }
        // The cell is a column centering its content across the row
        // (`nsh/base`'s): the content takes the cell's width and its own
        // height, so it sits on the row's middle, not stretched to its top.
        if let Some(render) = props.render_cell.get() {
            return render
                .render(format!("cell:{row}:{}", cell.column), cell)
                .w_full()
                .min_w(px(0.0))
                .into_element();
        }
        let align = props.columns.with(|columns| {
            columns
                .iter()
                .find(|c| c.key == cell.key)
                .map(|c| c.align)
                .unwrap_or_default()
        });
        // As `nsh/base`'s own text: the cell's whole box, its one line as
        // tall as the row, so it is centered on whole points.
        let row_height = props
            .row_height
            .get()
            .unwrap_or_else(|| t.length(row_height_token(size.get())));
        let label = text(cell.text.clone())
            .number_of_lines(1)
            .w_full()
            .h_full()
            .min_w(px(0.0))
            .line_height(nsh_core::LineHeight::from(row_height));
        match align {
            DataTableAlign::Start => label.text_left(),
            DataTableAlign::Center => label.text_center(),
            DataTableAlign::End => label.text_right(),
        }
        .into_element()
    })
}

/// The titles, while the checkbox column is on or the app draws its own:
/// the "select all" box in the checkbox column, the app's title, else the
/// title's text (the sort button stays `nsh/base`'s).
fn head_renderer(
    props: DataTableProps,
    size: Memo<Size>,
    shift: Memo<bool>,
    cx: Scope<DataTableEvent>,
) -> Renderer<DataTableHeaderCell> {
    Renderer::new(move |head: &DataTableHeaderCell| -> AnyElement {
        if shift.get_untracked() && head.key == CHECKBOX_COLUMN {
            // The rows of `data` checked, their number, and whether the
            // table has rows outside `data` (served page by page), which
            // the box cannot say are checked.
            let count = move || {
                let len = props.data.with(DataTableRows::len);
                let checked = props
                    .checked_rows
                    .with(|c| c.iter().take(len).filter(|&&c| c).count());
                let start = props.data_start.get() as usize;
                let outside = start > 0
                    || props
                        .row_count
                        .get()
                        .is_some_and(|count| count as usize > start + len);
                (checked, len, outside)
            };
            return view()
                .flex_1()
                .flex_row()
                .items_center()
                .justify_center()
                .child(
                    checkbox()
                        .size(move || size.get())
                        .checked(move || {
                            let (checked, len, outside) = count();
                            len > 0 && checked == len && !outside
                        })
                        .indeterminate(move || {
                            let (checked, len, outside) = count();
                            checked > 0 && (checked < len || outside)
                        })
                        .accessibility_label(move || Some(labels::text(Label::SelectAll)))
                        // Every row of `data` checked, rows outside it: the
                        // box is indeterminate, and a press unchecks (a
                        // check would change nothing).
                        .on_change(move |next: &bool| {
                            let (checked, len, _) = count();
                            let next = *next && !(len > 0 && checked == len);
                            cx.emit(DataTableEvent::CheckedAllChange(next))
                        }),
                )
                .into_element();
        }
        let mut head = head.clone();
        if let Some(column) = from_base(head.column, shift.get_untracked()) {
            head.column = column;
        }
        if let Some(render) = props.render_header_cell.get() {
            return render
                .render(format!("head:{}", head.column), head)
                .flex_1()
                .min_w(px(0.0))
                .into_element();
        }
        let align = props.columns.with(|columns| {
            columns
                .iter()
                .find(|c| c.key == head.key)
                .map(|c| c.align)
                .unwrap_or_default()
        });
        let label = text(head.title.clone())
            .number_of_lines(1)
            .flex_1()
            .min_w(px(0.0));
        match align {
            DataTableAlign::Start => label.text_left(),
            DataTableAlign::Center => label.text_center(),
            DataTableAlign::End => label.text_right(),
        }
        .into_element()
    })
}
