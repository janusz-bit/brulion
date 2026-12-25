//! Brulion's canvases — the Rust side of `src/core/canvas`: whiteboards in the JSON Canvas format
//! (<https://jsoncanvas.org>, spec 1.0; what Obsidian Canvas writes, docs/SYNTAX.md §2
//! "Canvases"). No I/O, no clock (R7); text is UTF-8 and positions are byte offsets (R5).
//!
//! | Module (C++ header) | API |
//! |---|---|
//! | [`canvas`] (`canvas.h`, `canvasfile.cpp`) | the model ([`Canvas`], [`Node`], [`Edge`], their [`Origin`] and the file's [`Layout`]), [`read_canvas`] → [`ReadResult`] / [`ReadError`], [`read_node`], [`read_edge`], [`write_canvas`], [`empty_canvas_text`], [`fragment_text`], [`parse_fragment`], [`node_style`] → [`NodeStyle`], [`is_canvas_path`], [`canvas_title`], the limits |
//! | [`json`] (`json_p.h`) | the span-keeping JSON reader [`json::parse_json`], [`json::json_string`], [`json::json_number`] (JSON.stringify's) |
//! | [`geometry`] (`geometry.h`) | [`node_rect`], [`bounds`], [`Side`], [`anchor`], [`outward`], [`nearest_side`], [`EdgeShape`], [`edge_shape`], [`loose_shape`], [`bezier_point`], [`polyline`], [`distance_to`], [`svg_path`], [`node_at`], [`edge_at`], [`nodes_in`], [`group_contents`], [`with_group_contents`], [`color_hex`], [`preset_index`], [`normalize_color`] |
//! | [`edit`] (`edit.h`) | pure edits: [`new_id`], [`make_node`] …, [`default_size`], [`add_node`], [`connect_nodes`], [`remove_items`], [`move_nodes`], [`set_node_rect`], [`set_node_text`], [`set_node_file`], [`set_node_url`], [`set_group_label`], [`set_group_background`], [`set_color`], [`set_edge_label`], [`set_edge_ends`], [`set_edge_sides`], [`reverse_edges`], [`duplicate`], [`paste`], [`group`], [`ungroup`], [`align`], [`distribute`], [`reorder`] |
//! | [`merge`](mod@merge) (`merge.h`) | [`merge()`], [`merge_into_file`], [`node_with_changes`], [`merge_counts`] → [`MergeCounts`], [`merge_canvas_files`] |
//! | [`indextext`] (`indextext.h`) | [`IndexText`], [`IndexSegment`], [`index_text`], [`index_text_of_file`], [`file_link`], [`index_note`], [`node_at_line`], [`rewrite_canvas`] |
//! | [`svg`] (`svg.h`) | [`to_svg`], [`svg_size`], [`SvgOptions`], [`outline_path`], [`plain_lines`] |
//!
//! # Where it matches Qt on purpose
//!
//! * Limits counted as the C++ counts them: [`MAX_CANVAS_CHARS`] in UTF-16 units, the reader's
//!   depth and number of values; a text's lines wrapped and an edge's label cut in UTF-16 units in
//!   the SVG (a cut through a surrogate pair drops both halves, as Qt 6.12's `toUtf8()` drops a
//!   lone surrogate; [`plain_lines`] gives "" for a line of the C++ that holds only such a half).
//! * Numbers read as `QLocale::c().toDouble()` reads them (`brulion-qt`'s `to_double`): an overflow
//!   *or an underflow* (`1e-999`) is no number to it, and the C++ then takes infinity with the
//!   text's sign — kept ("Found while porting" in docs/RUST.md).
//! * Numbers written as JSON.stringify does through `QString::number` ('f' 0, and the shortest 'f'
//!   and 'e' forms: `brulion-qt`'s `number_f_shortest` / `number_e_shortest`); the SVG's numbers
//!   through `QString::number(v, 'f', 2)` with its ties away from zero.
//! * `QString::trimmed`/`simplified` (Unicode white space), `endsWith(…, Qt::CaseInsensitive)` with
//!   Qt's case folding (".canvaſ" is a canvas), `QUrl`'s strict parsing (`brulion-qurl`) for a link
//!   card's autolink, `QUrl::toPercentEncoding(path, "/")`, `QJsonDocument` for the plugin's
//!   `styleAttributes` (`brulion-qtjson`), `QRectF`'s `contains`, `intersects` and `united`
//!   (`brulion-qt`), `std::min`/`max`/`clamp`'s choice of the first of equals.
//! * Made ids: FNV-1a 64 of the same UTF-8 seed (`brulion-text`), so the same file gives the same
//!   ids in both.
//!
//! # Differences
//!
//! * Positions in the reader and the layout are byte offsets (R5).
//! * A lone surrogate written as a `\u` escape (`"\ud800"`) reads as U+FFFD; the C++ keeps it in its
//!   UTF-16 and, when the node changes, writes it back as `"\ud800"` (Rust writes `"�"`). A node
//!   that does not change is written as read in both.
//! * Out-parameters are return values: `connect_nodes` and `group` return the new id, `duplicate`
//!   and `paste` the copies' ids, `rewrite_canvas` the number of paths, `plain_lines` the heading
//!   level with each line; `node_at` / `edge_at` / `index_of_*` give `None` for −1, `node_at_line`
//!   `None` for no card; sets are `HashSet<String>`.
//! * An id source is `&mut dyn FnMut() -> String` (the C++ allows an empty `std::function`, then
//!   random ids).
//! * The C++ tests' 63 functions and 75 rows are `tests/{canvas,edit,merge,index}.rs`; the C++
//!   oracle's 7986 generated inputs (`tests/qt_oracle.rs`, `tests/oracle/`) agree byte for byte.
//! * The SVG's regular expressions are `regex`'s: `\s` is Unicode's White_Space, where PCRE2's
//!   (with UCP) leaves out U+0085.

#![forbid(unsafe_code)]

pub mod canvas;
pub mod edit;
pub mod geometry;
pub mod indextext;
pub mod json;
pub mod merge;
pub mod portal;
pub mod svg;

pub use canvas::{
    ArraySpan, COORDINATE_LIMIT, Canvas, Edge, FILE_TYPE, GROUP_TYPE, LINK_TYPE, Layout,
    MAX_CANVAS_CHARS, MAX_EDGES, MAX_NODES, Member, Node, NodeStyle, Origin, ReadError, ReadResult,
    TEXT_TYPE, canvas_title, empty_canvas_text, fragment_text, is_canvas_path, node_style,
    parse_fragment, read_canvas, read_edge, read_node, write_canvas,
};
pub use edit::{
    Align, IdSource, Order, add_node, align, connect_nodes, default_size, distribute, duplicate,
    group, make_file_node, make_link_node, make_node, make_text_node, move_nodes, new_id, paste,
    remove_items, reorder, reverse_edges, set_color, set_edge_ends, set_edge_label, set_edge_sides,
    set_group_background, set_group_label, set_node_file, set_node_rect, set_node_text,
    set_node_url, ungroup,
};
pub use geometry::{
    ARROW_LENGTH, ARROW_WIDTH, EdgeShape, GROUP_LABEL_HEIGHT, GROUP_PADDING, MIN_NODE_SIZE, Side,
    anchor, bezier_point, bounds, bounds_of_ids, color_hex, distance_to, edge_at, edge_shape,
    edge_shape_between, group_contents, loose_shape, nearest_side, node_at, node_rect, nodes_in,
    normalize_color, outward, polyline, preset_index, side_from, side_name, svg_path,
    with_group_contents,
};
pub use indextext::{
    IndexSegment, IndexText, file_link, index_note, index_text, index_text_of_file, node_at_line,
    open_text, rewrite_canvas,
};
pub use merge::{
    MergeCounts, merge, merge_canvas_files, merge_counts, merge_into_file, node_with_changes,
};
pub use portal::{
    InterdimensionalEdge, NodePortal, canvas_interdimensional_edges, node_portal,
    parse_portal_node_ref,
};
pub use svg::{NoteText, PictureDataUrl, SvgOptions, outline_path, plain_lines, svg_size, to_svg};
