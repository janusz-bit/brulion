//! Database views — `src/core/views` ported (docs/SYNTAX.md §10 "Views", "Obsidian Bases"): a
//! query's results — or a base's — shown as a table, a board, a gallery, a calendar or a list,
//! with columns of built-in fields, properties and formulas, groups and column summaries; pure
//! edits of cells, board moves, new rows and the query's own text ([`edits`]); Obsidian's `.base`
//! files and ```` ```base ```` blocks read and written back byte for byte ([`bases`], R8).
//!
//! ```text
//! let query = parse_query("type:pages tag:projekt view:board group:status")?;
//! let result = run_query(&query, &index, today, Weekday::Monday, &QueryOptions::default());
//! let view = build_query_view(&query, &result, &index, &options)?;
//! ```
//!
//! Cells are Markdown (the app renders them like any text); `value` is what a cell editor starts
//! from ([`brulion_markdown::Value`], the C++'s `QVariant`), typed by `Column::type_name`. Rows are
//! the ones shown and formulas are evaluated for them only, with Dataview's limits: a formula too
//! costly or a value too large shows its message in the cell.
//!
//! The C++ is the specification until the facade (docs/RUST.md): the differential oracle
//! (`tests/oracle/`, `tests/qt_oracle.txt.gz`) runs generated notebooks, query views, bases and
//! edits through both and compares the dumps byte for byte.
//!
//! ## Differences
//!
//! * Indices are `Option<usize>` where the C++ uses -1 (`Row::block`, `Row::group`,
//!   `ViewResult::group_column`, `date_column`), dates `Option<Date>` where it uses an invalid
//!   `QDate`; positions in a query's text are UTF-8 byte offsets (R5).
//! * Texts for the user are translated through the host's [`brulion_dataview::Translate`]
//!   (`ViewOptions::translate`, and a parameter of [`edits::apply_row_edit`] and
//!   [`bases::parse_base`]); local wall-clock times are read in `ViewOptions::time_zone` (R7).
//! * Maps of a YAML base (formulas, properties, summaries) and of a note's properties are
//!   iterated in UTF-8 order (the C++'s `QMap` in UTF-16 order): they differ only between keys
//!   with characters U+E000…U+FFFF and keys with characters above U+FFFF.
//! * Where the C++'s `Value::map` / `Value::list` throws past Dataview's value limits out of the
//!   view (a base whose formulas together are too large; an uncaught exception), the value is
//!   null here.
//!
//! ## Kept from the C++ (docs/RUST.md "Found while porting `views`")
//!
//! * Where a base expects a list (`order`, `sort`, `groupOrder`, `views`), a YAML string reads as
//!   its characters, as Qt 6's `QVariant::toList()` iterates a `QString`: `order: abc` is the
//!   columns "a", "b", "c".
//! * A base's `type: calendar` view has no month: its rows have no days.
#![forbid(unsafe_code)]

pub mod bases;
pub mod cells;
pub mod edits;
pub mod map;
pub mod messages;
pub mod queryview;
pub mod summary;
pub mod view;

pub use bases::{
    Base, BaseFilter, BaseFilterKind, BaseSort, BaseView, MAX_BASE_BYTES, MAX_BASE_FILTER_DEPTH,
    base_property, base_view_named, parse_base, run_base, set_base_view_order, set_base_view_sort,
};
pub use edits::{
    EditField, EditOutcome, RowEdit, apply_row_edit, column_names, date_edit, move_edit,
    new_page_content, new_task_lines, query_list, set_query_option,
};
pub use map::{
    BaseMapConfig, Coordinates, DEFAULT_COORDINATE_KEYS, DEFAULT_LAT_KEYS, DEFAULT_LON_KEYS,
    extract_default_coordinates, parse_coordinate_scalar, parse_coordinates_dv_value,
    parse_coordinates_str, parse_coordinates_yaml_value, parse_default_zoom,
    parse_single_coord_dv_value, sanitize_marker_color, sanitize_marker_icon,
};
pub use queryview::build_query_view;
pub use summary::{summarize, summary_label};
pub use view::{
    Cell, Column, ColumnKind, Group, NewRow, Row, ViewKind, ViewOptions, ViewResult,
    calendar_range, view_kind_name,
};
