//! [`CanvasEditor`] — the canvas view's board (`canvaseditor.h`, `canvaseditor.cpp`,
//! `canvaseditor_input.cpp`): one JSON Canvas document (`brulion-canvas`), its undo and redo stack,
//! the viewport transform (pan, zoom, animated camera moves), selection, pointer gestures (mouse,
//! hover, wheel, touchpad pinch, touch), clipboard copy/cut/paste, external file merge, and SVG
//! export.
//!
//! No Qt, no drawing, no direct filesystem I/O or system clock (R7). The notebook's files, links,
//! attachments and clock come through [`EditorHost`]; the C++'s signals are [`CanvasEvent`]s
//! drained with [`CanvasEditor::take_events`]; timers (long press) and animations (animated camera
//! moves) are state the host drives.

mod input;

use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_app_editor::clipboard::{self, ClipboardMode};
use brulion_app_editor::controller::attachments::{MAX_ATTACHMENT_BYTES, mime_urls};
use brulion_app_editor::host::{EditorHost, HostEvent};
use brulion_canvas::{
    Align, COORDINATE_LIMIT, Canvas, FILE_TYPE, GROUP_LABEL_HEIGHT, GROUP_TYPE, LINK_TYPE, Order,
    ReadError, SvgOptions, TEXT_TYPE, add_node, align, bounds, bounds_of_ids, connect_nodes,
    default_size, distribute, duplicate, edge_at, edge_shape, fragment_text, group, index_text,
    is_canvas_path, make_file_node, make_link_node, make_node, make_text_node, merge, move_nodes,
    new_id, node_at, node_at_line, node_rect, normalize_color, parse_fragment, paste, read_canvas,
    remove_items, reorder, reverse_edges, set_color, set_edge_ends, set_edge_label,
    set_group_background, set_group_label, set_node_file, set_node_rect, set_node_text,
    set_node_url, svg_size, to_svg, ungroup, with_group_contents, write_canvas,
};
use brulion_qt::geom::{Point, Rect, Size, fuzzy_compare};
use brulion_qurl::Url;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::pictureheader::{MAX_PICTURE_HEADER_BYTES, read_picture_header};
use brulion_util::strings::utf16_len;
use regex::Regex;

use crate::events::{CanvasEvent, CursorShape, Modifiers, MouseButton};
use crate::models::{CanvasEdgeModel, CanvasNodeModel, FileKind};

pub use input::{NativeGesture, TouchEvent, TouchPoint, TouchPointState, WheelEvent};

/// Outcome of [`CanvasEditor::load`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoadStatus {
    /// Loaded and ready to edit (`""` in C++).
    #[default]
    Ok,
    /// Not valid JSON Canvas (`"corrupt"` in C++).
    Corrupt,
    /// Exceeded canvas size/item limits (`"tooLarge"` in C++).
    TooLarge,
}

impl LoadStatus {
    /// The string value `CanvasEditor::load()` returns in QML (`""`, `"corrupt"`, `"tooLarge"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            LoadStatus::Ok => "",
            LoadStatus::Corrupt => "corrupt",
            LoadStatus::TooLarge => "tooLarge",
        }
    }
}

/// What kind of clipboard content [`CanvasEditor::paste`] / [`CanvasEditor::paste_text`] inserted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PasteKind {
    #[default]
    None,
    Cards,
    Files,
    Picture,
    Link,
    Text,
}

impl PasteKind {
    /// The string value of the `kind` key in C++ (`""`, `"cards"`, `"files"`, `"picture"`,
    /// `"link"`, `"text"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            PasteKind::None => "",
            PasteKind::Cards => "cards",
            PasteKind::Files => "files",
            PasteKind::Picture => "picture",
            PasteKind::Link => "link",
            PasteKind::Text => "text",
        }
    }
}

/// Result of [`CanvasEditor::paste`] and [`CanvasEditor::paste_text`] (`{pasted, kind}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PasteResult {
    pub pasted: usize,
    pub kind: PasteKind,
}

/// Snapshot of a node's fields (`CanvasEditor::nodeData()`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NodeData {
    pub id: String,
    pub r#type: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub color: String,
    pub text: String,
    pub file: String,
    pub subpath: String,
    pub url: String,
    pub label: String,
    pub background: String,
    pub background_style: String,
}

/// Snapshot of an edge's fields (`CanvasEditor::edgeData()`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EdgeData {
    pub id: String,
    pub from_node: String,
    pub to_node: String,
    pub label: String,
    pub color: String,
    pub arrow_start: bool,
    pub arrow_end: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Gesture {
    #[default]
    None,
    Press,
    Move,
    Resize,
    Band,
    Connect,
    Pan,
    Pinch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Part {
    #[default]
    None,
    Body,
    Handle,
    Resize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct ResizeEdges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl ResizeEdges {
    pub const fn is_empty(self) -> bool {
        !self.left && !self.right && !self.top && !self.bottom
    }

    pub const fn is_top_only(self) -> bool {
        self.top && !self.left && !self.right && !self.bottom
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Hit {
    pub part: Part,
    pub node: String,
    pub edge: String,
    pub side: String,
    pub edges: ResizeEdges,
}

/// A web address alone on its line (pasted as a link card).
pub(crate) fn is_web_address(text: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(https?|ftp|mailto|obsidian|zotero):\S+$").expect("valid pattern")
    });
    RE.is_match(text)
}

/// A new text card's size for `text`: wider and taller with more text, within reason.
pub fn text_card_size(text: &str) -> Size {
    if text.is_empty() {
        return default_size(TEXT_TYPE, "");
    }
    let mut longest: usize = 0;
    for l in text.split('\n') {
        longest = longest.max(utf16_len(l));
    }
    let width = (longest as f64 * 8.5 + 40.0).clamp(250.0, 480.0);
    let per_line = (width / 8.5 - 4.0).max(1.0);
    let mut rows = 0.0;
    for l in text.split('\n') {
        rows += (utf16_len(l) as f64 / per_line).ceil().max(1.0);
    }
    Size::new(width, (rows * 24.0 + 36.0).clamp(60.0, 600.0))
}

pub(super) fn rect_centered_at(center: Point, size: Size) -> Rect {
    Rect::new(
        center.x - size.width / 2.0,
        center.y - size.height / 2.0,
        size.width,
        size.height,
    )
}

pub(super) fn make_id_source(
    source: &mut Option<Box<dyn FnMut() -> String>>,
) -> impl FnMut() -> String + '_ {
    move || match source.as_mut() {
        Some(f) => f(),
        None => new_id(),
    }
}

/// The canvas view's board controller (`CanvasEditor`).
pub struct CanvasEditor {
    host: Option<Rc<dyn EditorHost>>,
    path: String,
    canvas: Canvas,
    /// The version last loaded or saved (what an external version is merged against).
    saved: Canvas,
    saved_bytes: Vec<u8>,
    pending_external: Option<Vec<u8>>,
    undo: VecDeque<Canvas>,
    redo: Vec<Canvas>,
    modified: bool,
    revision: i32,

    // Viewport geometry & camera.
    width: f64,
    height: f64,
    visible: bool,
    pub(super) zoom: f64,
    pub(super) pan: Point,
    fit_pending: bool,
    animate: bool,
    pub(super) view_animation_active: bool,
    anim_from_zoom: f64,
    anim_to_zoom: f64,
    anim_from_pan: Point,
    anim_to_pan: Point,

    // Visible lists.
    nodes: CanvasNodeModel,
    edges: CanvasEdgeModel,

    // Selection & UI state.
    pub(super) sel_nodes: HashSet<String>,
    pub(super) sel_edges: HashSet<String>,
    pub(super) scrollable: HashSet<String>,
    pub(super) hover_node: String,
    pub(super) editing_node: String,
    pub(super) pan_mode: bool,
    pub(super) select_mode: bool,
    pub(super) handle_radius: f64,
    cursor: CursorShape,

    // Active pointer gesture state.
    pub(super) gesture: Gesture,
    pub(super) press_hit: Hit,
    pub(super) press_pos: Point,
    pub(super) press_canvas: Point,
    pub(super) last_pos: Point,
    pub(super) press_modifiers: Modifiers,
    pub(super) press_button: MouseButton,
    pub(super) press_touch: bool,
    pub(super) press_selected: bool,
    pub(super) gesture_start: Canvas,
    pub(super) moving: HashSet<String>,
    pub(super) resize_start: Rect,
    pub(super) band_base: HashSet<String>,
    pub(super) connect_from: String,
    pub(super) connect_side: String,
    pub(super) connect_path: String,
    pub(super) connect_arrow: String,
    pub(super) connect_target: String,
    pub(super) long_press_active: bool,
    pub(super) long_pressed: bool,

    // Touch pinch & double-tap tracking.
    pub(super) pinch_distance: f64,
    pub(super) pinch_zoom: f64,
    pub(super) pinch_canvas: Point,
    pub(super) touch_points: usize,
    pub(super) last_tap_ms: Option<u64>,
    pub(super) last_tap_pos: Point,
    pub(super) pointer: Option<Point>,

    // Optional deterministic id source for tests; None uses `brulion_canvas::new_id`.
    pub(super) id_source: Option<Box<dyn FnMut() -> String>>,

    events: Vec<CanvasEvent>,
}

impl fmt::Debug for CanvasEditor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CanvasEditor")
            .field("path", &self.path)
            .field("node_count", &self.canvas.nodes.len())
            .field("edge_count", &self.canvas.edges.len())
            .field("modified", &self.modified)
            .field("revision", &self.revision)
            .field("zoom", &self.zoom)
            .field("pan", &self.pan)
            .field("size", &(self.width, self.height))
            .field("gesture", &self.gesture)
            .field("selected_nodes", &self.sel_nodes.len())
            .field("selected_edges", &self.sel_edges.len())
            .finish()
    }
}

impl Default for CanvasEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl CanvasEditor {
    pub const MIN_ZOOM: f64 = 0.05;
    pub const MAX_ZOOM: f64 = 4.0;
    /// Below this zoom cards show only their colour and title.
    pub const DETAIL_ZOOM: f64 = 0.3;
    /// Undo steps kept.
    pub const MAX_UNDO: usize = 200;
    /// Plain text pasted as a card: at most this many UTF-16 code units.
    pub const MAX_PASTED_TEXT: usize = 200_000;
    /// Long-press timeout on touch (ms).
    pub const LONG_PRESS_MS: u64 = 500;
    /// Maximum interval between two touch taps to count as a double tap (ms).
    pub const DOUBLE_TAP_MS: u64 = 350;
    /// Duration of animated camera moves (ms).
    pub const VIEW_ANIMATION_MS: u64 = 220;
    /// Default hit radius of side handles and edges (screen pixels).
    pub const DEFAULT_HANDLE_RADIUS: f64 = 9.0;

    pub fn new() -> Self {
        Self {
            host: None,
            path: String::new(),
            canvas: Canvas::default(),
            saved: Canvas::default(),
            saved_bytes: Vec::new(),
            pending_external: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
            modified: false,
            revision: 0,
            width: 0.0,
            height: 0.0,
            visible: true,
            zoom: 1.0,
            pan: Point::default(),
            fit_pending: true,
            animate: true,
            view_animation_active: false,
            anim_from_zoom: 1.0,
            anim_to_zoom: 1.0,
            anim_from_pan: Point::default(),
            anim_to_pan: Point::default(),
            nodes: CanvasNodeModel::new(),
            edges: CanvasEdgeModel::new(),
            sel_nodes: HashSet::new(),
            sel_edges: HashSet::new(),
            scrollable: HashSet::new(),
            hover_node: String::new(),
            editing_node: String::new(),
            pan_mode: false,
            select_mode: false,
            handle_radius: Self::DEFAULT_HANDLE_RADIUS,
            cursor: CursorShape::Unset,
            gesture: Gesture::None,
            press_hit: Hit::default(),
            press_pos: Point::default(),
            press_canvas: Point::default(),
            last_pos: Point::default(),
            press_modifiers: Modifiers::NONE,
            press_button: MouseButton::None,
            press_touch: false,
            press_selected: false,
            gesture_start: Canvas::default(),
            moving: HashSet::new(),
            resize_start: Rect::default(),
            band_base: HashSet::new(),
            connect_from: String::new(),
            connect_side: String::new(),
            connect_path: String::new(),
            connect_arrow: String::new(),
            connect_target: String::new(),
            long_press_active: false,
            long_pressed: false,
            pinch_distance: 1.0,
            pinch_zoom: 1.0,
            pinch_canvas: Point::default(),
            touch_points: 0,
            last_tap_ms: None,
            last_tap_pos: Point::default(),
            pointer: None,
            id_source: None,
            events: Vec::new(),
        }
    }

    /// Supply a custom id generator (for deterministic tests); `None` restores random ids.
    pub fn set_id_source(&mut self, source: Option<Box<dyn FnMut() -> String>>) {
        self.id_source = source;
    }

    /// Drain collected editor events in emission order.
    pub fn take_events(&mut self) -> Vec<CanvasEvent> {
        std::mem::take(&mut self.events)
    }

    pub(super) fn emit(&mut self, event: CanvasEvent) {
        self.events.push(event);
    }

    pub(super) fn set_cursor(&mut self, cursor: CursorShape) {
        if self.cursor != cursor {
            self.cursor = cursor;
            self.emit(CanvasEvent::CursorChanged(cursor));
        }
    }

    // ---- Properties -----------------------------------------------------------------------------

    pub fn host(&self) -> Option<&Rc<dyn EditorHost>> {
        self.host.as_ref()
    }

    pub fn set_host(&mut self, host: Option<Rc<dyn EditorHost>>) {
        let same = match (&self.host, &host) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.host = host;
        self.nodes.forget_kinds();
        self.refresh_models();
        self.emit(CanvasEvent::HostChanged);
    }

    /// Deliver a [`HostEvent`] from the [`EditorHost`].
    pub fn handle_host_event(&mut self, event: &HostEvent) {
        if matches!(event, HostEvent::IndexChanged) {
            self.nodes.forget_kinds();
            self.refresh_models();
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn set_path(&mut self, path: &str) {
        if self.path == path {
            return;
        }
        self.path = path.to_owned();
        self.emit(CanvasEvent::PathChanged);
    }

    pub fn modified(&self) -> bool {
        self.modified
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn node_count(&self) -> usize {
        self.canvas.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.canvas.edges.len()
    }

    pub fn revision(&self) -> i32 {
        self.revision
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn pan_x(&self) -> f64 {
        self.pan.x
    }

    pub fn pan_y(&self) -> f64 {
        self.pan.y
    }

    pub fn pan(&self) -> Point {
        self.pan
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    /// The part of the canvas currently in view (canvas units).
    pub fn view_rect(&self) -> Rect {
        Rect::from_points(
            self.to_canvas(0.0, 0.0),
            self.to_canvas(self.width, self.height),
        )
        .normalized()
    }

    /// Cards are shown in full (zoomed in enough); else as their colour and title only.
    pub fn detailed(&self) -> bool {
        self.zoom >= Self::DETAIL_ZOOM
    }

    pub fn animate(&self) -> bool {
        self.animate
    }

    pub fn set_animate(&mut self, on: bool) {
        if self.animate == on {
            return;
        }
        self.animate = on;
        self.emit(CanvasEvent::AnimateChanged);
    }

    pub fn view_animation_active(&self) -> bool {
        self.view_animation_active
    }

    pub fn long_press_timer_active(&self) -> bool {
        self.long_press_active
    }

    pub fn cursor(&self) -> CursorShape {
        self.cursor
    }

    pub fn nodes(&self) -> &CanvasNodeModel {
        &self.nodes
    }

    pub fn nodes_mut(&mut self) -> &mut CanvasNodeModel {
        &mut self.nodes
    }

    pub fn edges(&self) -> &CanvasEdgeModel {
        &self.edges
    }

    pub fn edges_mut(&mut self) -> &mut CanvasEdgeModel {
        &mut self.edges
    }

    /// Selected node ids in z-order.
    pub fn selected_nodes(&self) -> Vec<String> {
        self.canvas
            .nodes
            .iter()
            .filter(|n| self.sel_nodes.contains(&n.id))
            .map(|n| n.id.clone())
            .collect()
    }

    /// Selected edge ids in canvas order.
    pub fn selected_edges(&self) -> Vec<String> {
        self.canvas
            .edges
            .iter()
            .filter(|e| self.sel_edges.contains(&e.id))
            .map(|e| e.id.clone())
            .collect()
    }

    pub fn selected_node_set(&self) -> &HashSet<String> {
        &self.sel_nodes
    }

    pub fn selected_edge_set(&self) -> &HashSet<String> {
        &self.sel_edges
    }

    pub fn selection_count(&self) -> usize {
        self.sel_nodes.len() + self.sel_edges.len()
    }

    /// The selected items' bounds on screen (empty `Rect` when nothing is selected).
    pub fn selection_screen_rect(&self) -> Rect {
        let mut b = bounds_of_ids(&self.canvas, &self.sel_nodes);
        for e in &self.canvas.edges {
            if !self.sel_edges.contains(&e.id) {
                continue;
            }
            let s = edge_shape(&self.canvas, e);
            if !s.valid {
                continue;
            }
            let r = Rect::from_size(s.label_point - Point::new(1.0, 1.0), Size::new(2.0, 2.0));
            b = if b.is_null() { r } else { b.united(&r) };
        }
        if b.is_null() {
            return Rect::default();
        }
        Rect::from_points(
            self.to_screen(b.left(), b.top()),
            self.to_screen(b.right(), b.bottom()),
        )
    }

    /// What is selected: `""`, `"text"`, `"file"`, `"link"`, `"group"`, `"edge"`, or `"mixed"`.
    pub fn selection_kind(&self) -> &'static str {
        let mut kinds: HashSet<&'static str> = HashSet::new();
        for n in &self.canvas.nodes {
            if self.sel_nodes.contains(&n.id) {
                let kind = if n.is_text() {
                    TEXT_TYPE
                } else if n.is_file() {
                    FILE_TYPE
                } else if n.is_link() {
                    LINK_TYPE
                } else if n.is_group() {
                    GROUP_TYPE
                } else {
                    TEXT_TYPE
                };
                kinds.insert(kind);
            }
        }
        if !self.sel_edges.is_empty() {
            kinds.insert("edge");
        }
        match kinds.len() {
            0 => "",
            1 => *kinds.iter().next().expect("one kind"),
            _ => "mixed",
        }
    }

    /// The selection's colour when every selected item shares one (`""` for none or mixed).
    pub fn selection_color(&self) -> String {
        let mut colors: HashSet<String> = HashSet::new();
        for n in &self.canvas.nodes {
            if self.sel_nodes.contains(&n.id) {
                colors.insert(normalize_color(&n.color));
            }
        }
        for e in &self.canvas.edges {
            if self.sel_edges.contains(&e.id) {
                colors.insert(normalize_color(&e.color));
            }
        }
        if colors.len() == 1 {
            colors.into_iter().next().unwrap_or_default()
        } else {
            String::new()
        }
    }

    /// Whether every selected edge has an arrowhead at its start (`false` if none selected).
    pub fn selection_arrow_start(&self) -> bool {
        let mut any = false;
        for e in &self.canvas.edges {
            if !self.sel_edges.contains(&e.id) {
                continue;
            }
            if !e.arrow_at_start() {
                return false;
            }
            any = true;
        }
        any
    }

    /// Whether every selected edge has an arrowhead at its end (`false` if none selected).
    pub fn selection_arrow_end(&self) -> bool {
        let mut any = false;
        for e in &self.canvas.edges {
            if !self.sel_edges.contains(&e.id) {
                continue;
            }
            if !e.arrow_at_end() {
                return false;
            }
            any = true;
        }
        any
    }

    pub fn hover_node(&self) -> &str {
        &self.hover_node
    }

    pub fn hover_rect(&self) -> Rect {
        if self.hover_node == self.editing_node {
            return Rect::default();
        }
        self.canvas
            .node(&self.hover_node)
            .map(node_rect)
            .unwrap_or_default()
    }

    /// The single selected card's rectangle (canvas units; empty unless exactly one card and no
    /// edge is selected, and it is not being edited).
    pub fn single_rect(&self) -> Rect {
        if self.sel_nodes.len() != 1 || !self.sel_edges.is_empty() {
            return Rect::default();
        }
        let id = self.sel_nodes.iter().next().expect("one selected node");
        if *id == self.editing_node {
            return Rect::default();
        }
        self.canvas.node(id).map(node_rect).unwrap_or_default()
    }

    /// The rubber band on screen (empty `Rect` when not dragging a band).
    pub fn rubber_band(&self) -> Rect {
        if self.gesture != Gesture::Band {
            return Rect::default();
        }
        Rect::from_points(self.press_pos, self.last_pos).normalized()
    }

    pub fn connecting(&self) -> bool {
        self.gesture == Gesture::Connect
    }

    pub fn connect_path(&self) -> &str {
        &self.connect_path
    }

    pub fn connect_arrow(&self) -> &str {
        &self.connect_arrow
    }

    pub fn connect_target(&self) -> &str {
        &self.connect_target
    }

    pub fn busy(&self) -> bool {
        self.gesture != Gesture::None
    }

    pub fn pan_mode(&self) -> bool {
        self.pan_mode
    }

    pub fn set_pan_mode(&mut self, on: bool) {
        if self.pan_mode == on {
            return;
        }
        self.pan_mode = on;
        self.set_cursor(if on {
            CursorShape::OpenHand
        } else {
            CursorShape::Arrow
        });
        self.emit(CanvasEvent::PanModeChanged);
    }

    pub fn select_mode(&self) -> bool {
        self.select_mode
    }

    pub fn set_select_mode(&mut self, on: bool) {
        if self.select_mode == on {
            return;
        }
        self.select_mode = on;
        self.emit(CanvasEvent::SelectModeChanged);
    }

    pub fn editing_node(&self) -> &str {
        &self.editing_node
    }

    pub fn set_editing_node(&mut self, id: &str) {
        if self.editing_node == id {
            return;
        }
        self.editing_node = id.to_owned();
        self.emit(CanvasEvent::EditingNodeChanged);
        self.emit(CanvasEvent::HoverChanged);
        self.emit(CanvasEvent::SelectionGeometryChanged);
    }

    pub fn handle_radius(&self) -> f64 {
        self.handle_radius
    }

    pub fn set_handle_radius(&mut self, r: f64) {
        if fuzzy_compare(self.handle_radius, r) || r <= 0.0 || r.is_nan() {
            return;
        }
        self.handle_radius = r;
        self.emit(CanvasEvent::HandleRadiusChanged);
    }

    pub fn document(&self) -> &Canvas {
        &self.canvas
    }

    // ---- The file -------------------------------------------------------------------------------

    /// Load a canvas file's UTF-8 bytes. Clears history and selection, and fits the canvas into
    /// view once the viewport has non-zero size.
    pub fn load(&mut self, bytes: &[u8]) -> LoadStatus {
        let r = read_canvas(&brulion_qt::from_utf8(bytes));
        self.undo.clear();
        self.redo.clear();
        self.sel_nodes.clear();
        self.sel_edges.clear();
        self.scrollable.clear();
        self.saved_bytes = bytes.to_vec();
        self.pending_external = None;
        let status = match r {
            Ok(doc) => {
                self.saved = doc;
                LoadStatus::Ok
            }
            Err(ReadError::TooLarge) => {
                self.saved = Canvas::default();
                LoadStatus::TooLarge
            }
            Err(_) => {
                self.saved = Canvas::default();
                LoadStatus::Corrupt
            }
        };
        let saved = self.saved.clone();
        self.set_document(saved);
        self.set_modified(false);
        self.emit(CanvasEvent::HistoryChanged);
        self.emit(CanvasEvent::SelectionChanged);
        self.fit_pending = true;
        if self.width > 0.0 && self.height > 0.0 {
            self.fit_pending = false;
            let animate = self.animate;
            self.animate = false;
            self.zoom_to_fit();
            self.animate = animate;
        }
        status
    }

    /// Serialize the canvas back to UTF-8 bytes (preserving untouched nodes and layout).
    pub fn file_bytes(&self) -> Vec<u8> {
        write_canvas(&self.canvas).into_bytes()
    }

    /// True if `bytes` equal what was last loaded or saved.
    pub fn is_known_file(&self, bytes: &[u8]) -> bool {
        bytes == self.saved_bytes.as_slice()
    }

    /// Record that `bytes` were written to disk: becomes the merge base for later external edits.
    pub fn mark_saved(&mut self, bytes: &[u8]) {
        self.saved_bytes = bytes.to_vec();
        if let Ok(doc) = read_canvas(&brulion_qt::from_utf8(bytes))
            && doc.same_content(&self.canvas)
        {
            self.canvas = doc;
        }
        self.saved = self.canvas.clone();
        self.set_modified(false);
    }

    /// Incorporate another program's version of the file: taken verbatim when clean, or merged
    /// node-by-node against the last saved base when modified. Deferred until the active gesture
    /// ends if an editing gesture is in progress. Returns `false` if `bytes` are not valid JSON
    /// Canvas.
    pub fn take_external(&mut self, bytes: &[u8]) -> bool {
        if !matches!(self.gesture, Gesture::None | Gesture::Pan | Gesture::Pinch) {
            self.pending_external = Some(bytes.to_vec());
            return true;
        }
        let Ok(theirs) = read_canvas(&brulion_qt::from_utf8(bytes)) else {
            return false;
        };
        let next = if self.modified {
            merge(Some(&self.saved), &self.canvas, &theirs)
        } else {
            theirs.clone()
        };
        self.saved = theirs;
        self.saved_bytes = bytes.to_vec();
        self.undo.clear();
        self.redo.clear();
        self.set_document(next);
        self.emit(CanvasEvent::HistoryChanged);
        true
    }

    pub(super) fn take_pending_external(&mut self) {
        if let Some(bytes) = self.pending_external.take() {
            self.take_external(&bytes);
        }
    }

    /// Whether `bytes` is non-empty (an in-progress write may transiently leave a file empty).
    pub fn has_bytes(bytes: &[u8]) -> bool {
        !bytes.is_empty()
    }

    fn svg_options(&self, dark: bool) -> SvgOptions {
        let host_pic = self.host.clone();
        let host_note = self.host.clone();
        SvgOptions {
            dark,
            picture_data_url: Some(Box::new(move |path: &str| {
                let Some(host) = &host_pic else {
                    return String::new();
                };
                if !paths::is_picture_path(path) {
                    return String::new();
                }
                let url = host.asset_url(&paths::normalize(path));
                let parsed = Url::new(&url);
                if !parsed.is_local_file() {
                    return String::new();
                }
                const MAX_PICTURE: u64 = 16 * 1024 * 1024;
                let Some(bytes) = host.read_local_file(&parsed.to_local_file(), MAX_PICTURE) else {
                    return String::new();
                };
                let ext = paths::extension(path);
                let mime = match ext.as_str() {
                    ".jpg" | ".jpeg" => "image/jpeg",
                    ".svg" => "image/svg+xml",
                    ".gif" => "image/gif",
                    ".webp" => "image/webp",
                    _ => "image/png",
                };
                format!("data:{mime};base64,{}", brulion_qt::base64::encode(&bytes))
            })),
            note_text: Some(Box::new(move |path: &str, _subpath: &str| {
                let Some(host) = &host_note else {
                    return String::new();
                };
                if !paths::is_markdown(path) {
                    return String::new();
                }
                match host.read(&paths::normalize(path)) {
                    Some(text) => brulion_qt::left(&text, 4000).to_owned(),
                    None => String::new(),
                }
            })),
            ..SvgOptions::default()
        }
    }

    /// Render the canvas as an SVG document (UTF-8 bytes; empty if the canvas has no nodes).
    /// Picture cards are embedded as data URLs when the host provides their local files; note
    /// cards include up to the first 4,000 UTF-16 code units of their text.
    ///
    /// Host-side PNG export rasterizes these SVG bytes to [`Self::export_png_size`] pixels.
    pub fn export_svg(&self, dark: bool) -> Vec<u8> {
        if self.canvas.nodes.is_empty() {
            return Vec::new();
        }
        let options = self.svg_options(dark);
        to_svg(&self.canvas, &options).into_bytes()
    }

    /// The pixel dimensions for PNG export (2× the SVG's natural size, clamped to at most 8192 px
    /// on the longer side), or `None` when the canvas has no nodes.
    pub fn export_png_size(&self, dark: bool) -> Option<(u32, u32)> {
        if self.canvas.nodes.is_empty() {
            return None;
        }
        let options = SvgOptions {
            dark,
            ..SvgOptions::default()
        };
        let own = svg_size(&self.canvas, &options);
        let scale = 2.0_f64.min(8192.0 / own.width.max(own.height));
        let w = ((own.width * scale) as i32).max(1) as u32;
        let h = ((own.height * scale) as i32).max(1) as u32;
        Some((w, h))
    }

    // ---- Changes --------------------------------------------------------------------------------

    pub(super) fn apply(&mut self, next: Canvas, undoable: bool) {
        if next.same_content(&self.canvas) {
            return;
        }
        if undoable {
            let before = self.canvas.clone();
            self.push_undo(before);
        }
        // Modified first: views save on ContentChanged when modified is true.
        self.set_modified(true);
        self.set_document(next);
    }

    pub(super) fn push_undo(&mut self, before: Canvas) {
        self.undo.push_back(before);
        while self.undo.len() > Self::MAX_UNDO {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.emit(CanvasEvent::HistoryChanged);
    }

    pub(super) fn set_document(&mut self, doc: Canvas) {
        self.canvas = doc;
        self.document_changed();
    }

    fn document_changed(&mut self) {
        self.revision += 1;
        let selected = self.sel_nodes.len() + self.sel_edges.len();
        self.prune_selection();
        self.refresh_models();
        self.emit(CanvasEvent::ContentChanged);
        if self.sel_nodes.len() + self.sel_edges.len() != selected {
            self.emit(CanvasEvent::SelectionChanged);
        }
        self.emit(CanvasEvent::SelectionGeometryChanged);
        if !self.hover_node.is_empty() {
            self.emit(CanvasEvent::HoverChanged);
        }
    }

    pub(super) fn set_modified(&mut self, on: bool) {
        if self.modified == on {
            return;
        }
        self.modified = on;
        self.emit(CanvasEvent::ModifiedChanged);
    }

    fn prune_selection(&mut self) {
        self.sel_nodes.retain(|id| self.canvas.node(id).is_some());
        self.sel_edges.retain(|id| self.canvas.edge(id).is_some());
        self.scrollable.retain(|id| self.canvas.node(id).is_some());
        if !self.hover_node.is_empty() && self.canvas.node(&self.hover_node).is_none() {
            self.hover_node.clear();
            self.emit(CanvasEvent::HoverChanged);
        }
    }

    fn refresh_models(&mut self) {
        if self.width <= 0.0 || self.height <= 0.0 {
            return;
        }
        // In view and half a screen around it so cards arrive before panning reaches them.
        let v = self.view_rect();
        let area = v.adjusted(
            -v.width() / 2.0,
            -v.height() / 2.0,
            v.width() / 2.0,
            v.height() / 2.0,
        );
        let host = self.host.clone();
        let from = self.path.clone();
        let kind_of = move |file: &str| -> FileKind {
            let Some(host) = &host else {
                return FileKind {
                    kind: "file".into(),
                    path: file.to_owned(),
                };
            };
            let path = paths::normalize(file);
            let resolved = host.resolve_link(&path, &from);
            if resolved.is_empty() {
                return FileKind {
                    kind: "missing".into(),
                    path,
                };
            }
            let kind = if is_canvas_path(&resolved) {
                "canvas"
            } else if host.is_drawing(&resolved) {
                "drawing"
            } else if paths::is_markdown(&resolved) {
                "note"
            } else if paths::is_pdf_path(&resolved) {
                "pdf"
            } else if paths::is_picture_path(&resolved) {
                "picture"
            } else {
                "file"
            };
            FileKind {
                kind: kind.into(),
                path: resolved,
            }
        };
        self.nodes
            .sync(&self.canvas, &area, &self.sel_nodes, Some(&kind_of));
        self.edges.sync(&self.canvas, &area, &self.sel_edges);
    }

    pub(super) fn set_selection(&mut self, nodes: HashSet<String>, edges: HashSet<String>) {
        if nodes == self.sel_nodes && edges == self.sel_edges {
            return;
        }
        self.sel_nodes = nodes;
        self.sel_edges = edges;
        self.prune_selection();
        self.refresh_models();
        self.emit(CanvasEvent::SelectionChanged);
        self.emit(CanvasEvent::SelectionGeometryChanged);
    }

    // ---- The view -------------------------------------------------------------------------------

    pub(super) fn clamp_zoom(&self, z: f64) -> f64 {
        if z.is_finite() {
            z.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM)
        } else {
            1.0
        }
    }

    pub(super) fn set_view(&mut self, zoom: f64, pan: Point) {
        let zoom = self.clamp_zoom(zoom);
        if !pan.x.is_finite() || !pan.y.is_finite() {
            return;
        }
        if zoom == self.zoom && pan == self.pan {
            return;
        }
        let was_detailed = self.detailed();
        self.zoom = zoom;
        self.pan = pan;
        self.refresh_models();
        self.emit(CanvasEvent::ViewChanged);
        self.emit(CanvasEvent::SelectionGeometryChanged);
        if self.detailed() != was_detailed {
            self.emit(CanvasEvent::DetailedChanged);
        }
    }

    fn animate_to(&mut self, zoom: f64, pan: Point) {
        self.view_animation_active = false;
        let zoom = self.clamp_zoom(zoom);
        if !self.animate || !self.visible || self.width <= 0.0 {
            self.set_view(zoom, pan);
            return;
        }
        self.anim_from_zoom = self.zoom;
        self.anim_from_pan = self.pan;
        self.anim_to_zoom = zoom;
        self.anim_to_pan = pan;
        self.view_animation_active = true;
    }

    /// Apply one step of an active camera animation at eased progress `t` in `0.0..=1.0`.
    pub fn step_view_animation(&mut self, t: f64) {
        if !self.view_animation_active {
            return;
        }
        let z = self.anim_from_zoom * (self.anim_to_zoom / self.anim_from_zoom).powf(t);
        let mid = Point::new(self.width / 2.0, self.height / 2.0);
        let from_center = (mid - self.anim_from_pan) / self.anim_from_zoom;
        let to_center = (mid - self.anim_to_pan) / self.anim_to_zoom;
        let center = from_center + (to_center - from_center) * t;
        self.set_view(z, mid - center * z);
        if t >= 1.0 {
            self.view_animation_active = false;
        }
    }

    /// Advance an active camera animation to `elapsed_ms` milliseconds since start using Qt's
    /// `OutCubic` easing over [`Self::VIEW_ANIMATION_MS`].
    pub fn advance_view_animation(&mut self, elapsed_ms: f64) {
        if !self.view_animation_active {
            return;
        }
        let u = (elapsed_ms / Self::VIEW_ANIMATION_MS as f64).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - u).powi(3);
        self.step_view_animation(eased);
        if elapsed_ms >= Self::VIEW_ANIMATION_MS as f64 {
            self.view_animation_active = false;
        }
    }

    fn show_rect(&mut self, rect: &Rect, max_zoom: f64) {
        if self.width <= 0.0 || self.height <= 0.0 {
            return;
        }
        let margin = 80.0_f64.min(self.width.min(self.height) / 6.0);
        let w = 1.0_f64.max(self.width - 2.0 * margin);
        let h = 1.0_f64.max(self.height - 2.0 * margin);
        let z = self.clamp_zoom(
            (w / 1.0_f64.max(rect.width()))
                .min(h / 1.0_f64.max(rect.height()))
                .min(max_zoom),
        );
        let mid = Point::new(self.width / 2.0, self.height / 2.0);
        self.animate_to(z, mid - rect.center() * z);
    }

    /// Fit the entire canvas in view (an empty canvas centres at 100%).
    pub fn zoom_to_fit(&mut self) {
        let mut b = bounds(&self.canvas);
        if b.is_null() {
            self.animate_to(1.0, Point::new(self.width / 2.0, self.height / 2.0));
            return;
        }
        b.adjust(0.0, -GROUP_LABEL_HEIGHT, 0.0, 0.0);
        self.show_rect(&b, 1.0);
    }

    /// Fit the current selection in view (falls back to [`Self::zoom_to_fit`] when nothing is
    /// selected).
    pub fn zoom_to_selection(&mut self) {
        let mut b = bounds_of_ids(&self.canvas, &self.sel_nodes);
        for e in &self.canvas.edges {
            if !self.sel_edges.contains(&e.id) {
                continue;
            }
            let s = edge_shape(&self.canvas, e);
            if s.valid {
                let r = Rect::from_points(s.start, s.end).normalized();
                b = if b.is_null() { r } else { b.united(&r) };
            }
        }
        if b.is_null() {
            self.zoom_to_fit();
            return;
        }
        self.show_rect(&b, 1.5);
    }

    /// Centre the view on node `id` at a readable zoom (at most 100%).
    pub fn focus_node(&mut self, id: &str) {
        if let Some(r) = self.canvas.node(id).map(node_rect) {
            self.show_rect(&r, 1.0);
        }
    }

    /// Select and centre on the card (or edge) corresponding to 0-based index-text `line`.
    pub fn focus_line(&mut self, line: usize) -> bool {
        let text = index_text(&self.canvas);
        let Some((node, edge)) = node_at_line(&text, line) else {
            return false;
        };
        if !node.is_empty() {
            self.set_selection(HashSet::from([node.clone()]), HashSet::new());
            self.focus_node(&node);
            return true;
        }
        if !edge.is_empty() {
            self.set_selection(HashSet::new(), HashSet::from([edge]));
            self.zoom_to_selection();
            return true;
        }
        false
    }

    /// Zoom by `factor` anchored at `(x, y)` in screen coordinates (`< 0`: the viewport centre).
    pub fn zoom_by(&mut self, factor: f64, x: f64, y: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        self.view_animation_active = false;
        let at = if x < 0.0 || y < 0.0 {
            Point::new(self.width / 2.0, self.height / 2.0)
        } else {
            Point::new(x, y)
        };
        let z = self.clamp_zoom(self.zoom * factor);
        let c = (at - self.pan) / self.zoom;
        self.set_view(z, at - c * z);
    }

    /// Set zoom anchored at the viewport centre.
    pub fn set_zoom(&mut self, zoom: f64) {
        self.zoom_by(zoom / self.zoom, -1.0, -1.0);
    }

    /// Pan the view by `(dx, dy)` screen pixels.
    pub fn pan_by(&mut self, dx: f64, dy: f64) {
        self.view_animation_active = false;
        self.set_view(self.zoom, self.pan - Point::new(dx, dy));
    }

    /// Canvas coordinates → screen coordinates (this item's coordinates).
    pub fn to_screen(&self, x: f64, y: f64) -> Point {
        Point::new(x, y) * self.zoom + self.pan
    }

    /// Screen coordinates → canvas coordinates.
    pub fn to_canvas(&self, x: f64, y: f64) -> Point {
        (Point::new(x, y) - self.pan) / self.zoom
    }

    /// A card's rectangle on screen (empty `Rect` if not found).
    pub fn node_screen_rect(&self, id: &str) -> Rect {
        let Some(n) = self.canvas.node(id) else {
            return Rect::default();
        };
        let r = node_rect(n);
        Rect::from_points(
            self.to_screen(r.left(), r.top()),
            self.to_screen(r.right(), r.bottom()),
        )
    }

    /// The centre of the viewport in canvas units.
    pub fn view_center(&self) -> Point {
        self.to_canvas(self.width / 2.0, self.height / 2.0)
    }

    /// Whether a local item point lies inside the visible board (`containsScene` after mapping from
    /// scene to item coordinates).
    pub fn contains_local(&self, x: f64, y: f64) -> bool {
        self.visible && Rect::new(0.0, 0.0, self.width, self.height).contains(Point::new(x, y))
    }

    /// Resize the viewport (`geometryChange`): runs the initial fit when pending, or keeps the
    /// canvas centre stationary across resizes.
    pub fn set_size(&mut self, width: f64, height: f64) {
        let old_size = Size::new(self.width, self.height);
        let new_size = Size::new(width, height);
        if new_size == old_size {
            return;
        }
        self.width = width;
        self.height = height;
        if self.fit_pending && width > 0.0 && height > 0.0 {
            self.fit_pending = false;
            let animate = self.animate;
            self.animate = false;
            self.zoom_to_fit();
            self.animate = animate;
            return;
        }
        if old_size.width > 0.0 && old_size.height > 0.0 {
            let shift =
                (Point::new(width, height) - Point::new(old_size.width, old_size.height)) / 2.0;
            self.pan += shift;
        }
        self.refresh_models();
        self.emit(CanvasEvent::ViewChanged);
        self.emit(CanvasEvent::SelectionGeometryChanged);
    }

    // ---- Selection ------------------------------------------------------------------------------

    pub fn select(&mut self, node_ids: &[&str], edge_ids: &[&str]) {
        let nodes: HashSet<String> = node_ids.iter().map(|s| (*s).to_owned()).collect();
        let edges: HashSet<String> = edge_ids.iter().map(|s| (*s).to_owned()).collect();
        self.set_selection(nodes, edges);
    }

    pub fn select_all(&mut self) {
        let nodes: HashSet<String> = self.canvas.nodes.iter().map(|n| n.id.clone()).collect();
        let edges: HashSet<String> = self.canvas.edges.iter().map(|e| e.id.clone()).collect();
        self.set_selection(nodes, edges);
    }

    pub fn clear_selection(&mut self) {
        self.set_selection(HashSet::new(), HashSet::new());
    }

    // ---- What a card holds ----------------------------------------------------------------------

    pub fn node_data(&self, id: &str) -> Option<NodeData> {
        let n = self.canvas.node(id)?;
        let r = node_rect(n);
        Some(NodeData {
            id: n.id.clone(),
            r#type: n.r#type.clone(),
            x: r.x,
            y: r.y,
            width: r.w,
            height: r.h,
            color: n.color.clone(),
            text: n.text.clone(),
            file: n.file.clone(),
            subpath: n.subpath.clone(),
            url: n.url.clone(),
            label: n.label.clone(),
            background: n.background.clone(),
            background_style: n.background_style.clone(),
        })
    }

    pub fn edge_data(&self, id: &str) -> Option<EdgeData> {
        let e = self.canvas.edge(id)?;
        Some(EdgeData {
            id: e.id.clone(),
            from_node: e.from_node.clone(),
            to_node: e.to_node.clone(),
            label: e.label.clone(),
            color: e.color.clone(),
            arrow_start: e.arrow_at_start(),
            arrow_end: e.arrow_at_end(),
        })
    }

    /// Topmost node id at screen coordinates `(x, y)` (`""` for none).
    pub fn node_at_screen(&self, x: f64, y: f64) -> String {
        node_at(&self.canvas, self.to_canvas(x, y), true, 14.0 / self.zoom)
            .map(|i| self.canvas.nodes[i].id.clone())
            .unwrap_or_default()
    }

    /// Topmost edge id at screen coordinates `(x, y)` (`""` for none).
    pub fn edge_at_screen(&self, x: f64, y: f64) -> String {
        edge_at(
            &self.canvas,
            self.to_canvas(x, y),
            self.handle_radius / self.zoom,
        )
        .map(|i| self.canvas.edges[i].id.clone())
        .unwrap_or_default()
    }

    /// Mark whether card `id`'s content overflows vertically (wheel scrolls it while selected).
    pub fn set_scrollable(&mut self, id: &str, scrollable: bool) {
        if scrollable {
            self.scrollable.insert(id.to_owned());
        } else {
            self.scrollable.remove(id);
        }
    }

    // ---- Edits (each one undo step) -------------------------------------------------------------

    fn clamped_canvas(&self, p: Point) -> Point {
        let limit = COORDINATE_LIMIT / 2.0;
        let cx = if p.x.is_finite() { p.x } else { 0.0 };
        let cy = if p.y.is_finite() { p.y } else { 0.0 };
        Point::new(cx.clamp(-limit, limit), cy.clamp(-limit, limit))
    }

    /// Add a new text card centred at `(x, y)` in canvas units, on top, selected; returns its id.
    pub fn add_text(&mut self, x: f64, y: f64, text: &str) -> String {
        let size = text_card_size(text);
        let r = rect_centered_at(self.clamped_canvas(Point::new(x, y)), size);
        let n = make_text_node(text, &r, &mut make_id_source(&mut self.id_source));
        let next = add_node(self.canvas.clone(), n);
        let id = next.nodes.last().expect("added node").id.clone();
        self.apply(next, true);
        self.set_selection(HashSet::from([id.clone()]), HashSet::new());
        id
    }

    /// Add a file card for vault `path` and optional `subpath` centred at `(x, y)`; returns its id
    /// (`""` when `path` is blank).
    pub fn add_file(&mut self, path: &str, subpath: &str, x: f64, y: f64) -> String {
        if path.trim().is_empty() {
            return String::new();
        }
        let file = paths::normalize(path);
        let mut size = default_size(FILE_TYPE, &file);
        // A picture keeps its aspect ratio (400 wide, clamped to 80–800 high).
        if paths::is_picture_path(&file)
            && let Some(host) = &self.host
        {
            let mut pixels = host.asset_pixel_size(&file);
            if pixels.is_none() {
                let url = host.asset_url(&file);
                let parsed = Url::new(&url);
                if parsed.is_local_file()
                    && let Some(bytes) = host
                        .read_local_file(&parsed.to_local_file(), MAX_PICTURE_HEADER_BYTES as u64)
                {
                    let header = read_picture_header(&bytes);
                    if header.is_valid() {
                        pixels = Some((header.shown_width(), header.shown_height()));
                    }
                }
            }
            if let Some((w, h)) = pixels
                && w > 0
                && h > 0
            {
                size = Size::new(
                    400.0,
                    (400.0 * f64::from(h) / f64::from(w)).clamp(80.0, 800.0),
                );
            }
        }
        let r = rect_centered_at(self.clamped_canvas(Point::new(x, y)), size);
        let n = make_file_node(&file, subpath, &r, &mut make_id_source(&mut self.id_source));
        let next = add_node(self.canvas.clone(), n);
        let id = next.nodes.last().expect("added node").id.clone();
        self.apply(next, true);
        self.set_selection(HashSet::from([id.clone()]), HashSet::new());
        id
    }

    /// Add several file cards side by side from `(x, y)` as a single undo step; returns their ids.
    pub fn add_files(&mut self, paths_list: &[&str], x: f64, y: f64) -> Vec<String> {
        let mut ids = Vec::new();
        if paths_list.is_empty() {
            return ids;
        }
        let before = self.canvas.clone();
        let undo = self.undo.clone();
        let mut at = x;
        for &p in paths_list {
            let size = default_size(FILE_TYPE, p);
            let id = self.add_file(p, "", at + size.width / 2.0, y + size.height / 2.0);
            if !id.is_empty() {
                ids.push(id);
                at += size.width + 40.0;
            }
        }
        if !ids.is_empty() {
            self.undo = undo;
            self.push_undo(before);
        }
        self.set_selection(ids.iter().cloned().collect(), HashSet::new());
        ids
    }

    /// Import external `file://` / `content://` URLs through the host and add them side by side.
    pub fn add_dropped_files(&mut self, urls: &[&str], x: f64, y: f64) -> Vec<String> {
        let Some(host) = self.host.clone() else {
            return Vec::new();
        };
        let mut stored = Vec::new();
        for &url in urls {
            let parsed = Url::new(url);
            if !parsed.is_local_file() && parsed.scheme() != "content" {
                continue;
            }
            let path = host.import_attachment_file(url, MAX_ATTACHMENT_BYTES);
            if !path.is_empty() {
                stored.push(path);
            }
        }
        let refs: Vec<&str> = stored.iter().map(String::as_str).collect();
        self.add_files(&refs, x, y)
    }

    /// Add a link card centred at `(x, y)`; returns its id (`""` when `url` is blank).
    pub fn add_link(&mut self, url: &str, x: f64, y: f64) -> String {
        let u = url.trim();
        if u.is_empty() {
            return String::new();
        }
        let r = rect_centered_at(
            self.clamped_canvas(Point::new(x, y)),
            default_size(LINK_TYPE, ""),
        );
        let n = make_link_node(u, &r, &mut make_id_source(&mut self.id_source));
        let next = add_node(self.canvas.clone(), n);
        let id = next.nodes.last().expect("added node").id.clone();
        self.apply(next, true);
        self.set_selection(HashSet::from([id.clone()]), HashSet::new());
        id
    }

    /// Add a group around the selected nodes, or an empty group at the viewport centre.
    pub fn add_group(&mut self, label: &str) -> String {
        let id = if !self.sel_nodes.is_empty() {
            let (next, id) = group(
                self.canvas.clone(),
                &self.sel_nodes,
                label,
                &mut make_id_source(&mut self.id_source),
            );
            self.apply(next, true);
            id.unwrap_or_default()
        } else {
            let r = rect_centered_at(self.view_center(), default_size(GROUP_TYPE, ""));
            let mut g = make_node(GROUP_TYPE, &r, &mut make_id_source(&mut self.id_source));
            g.label = label.to_owned();
            let id = g.id.clone();
            let mut next = self.canvas.clone();
            next.nodes.insert(0, g);
            self.apply(next, true);
            id
        };
        if !id.is_empty() {
            self.set_selection(HashSet::from([id.clone()]), HashSet::new());
        }
        id
    }

    pub fn delete_selection(&mut self) {
        if self.selection_count() == 0 {
            return;
        }
        let next = remove_items(self.canvas.clone(), &self.sel_nodes, &self.sel_edges);
        self.apply(next, true);
        self.clear_selection();
    }

    pub fn duplicate_selection(&mut self) {
        if self.sel_nodes.is_empty() {
            return;
        }
        let expanded = with_group_contents(&self.canvas, &self.sel_nodes);
        let (next, copies) = duplicate(
            self.canvas.clone(),
            &expanded,
            Point::new(30.0, 30.0),
            &mut make_id_source(&mut self.id_source),
        );
        self.apply(next, true);
        self.set_selection(copies.into_iter().collect(), HashSet::new());
    }

    pub fn ungroup_selection(&mut self) {
        let next = ungroup(self.canvas.clone(), &self.sel_nodes);
        self.apply(next, true);
    }

    pub fn color_selection(&mut self, color: &str) {
        let next = set_color(self.canvas.clone(), &self.sel_nodes, &self.sel_edges, color);
        self.apply(next, true);
    }

    /// Align selected nodes: `"left"`, `"center"`, `"right"`, `"top"`, `"middle"`, `"bottom"`.
    pub fn align_selection(&mut self, how: &str) {
        let a = match how {
            "left" => Align::Left,
            "center" => Align::HCenter,
            "right" => Align::Right,
            "top" => Align::Top,
            "middle" => Align::VCenter,
            "bottom" => Align::Bottom,
            _ => return,
        };
        let next = align(self.canvas.clone(), &self.sel_nodes, a);
        self.apply(next, true);
    }

    /// Distribute 3+ selected nodes evenly along `"horizontal"` (or anything except `"vertical"`)
    /// or `"vertical"`.
    pub fn distribute_selection(&mut self, axis: &str) {
        let next = distribute(self.canvas.clone(), &self.sel_nodes, axis != "vertical");
        self.apply(next, true);
    }

    /// Change z-order of selected nodes: `"front"`, `"back"`, `"forward"`, `"backward"`.
    pub fn reorder_selection(&mut self, order: &str) {
        let o = match order {
            "front" => Order::Front,
            "back" => Order::Back,
            "forward" => Order::Forward,
            "backward" => Order::Backward,
            _ => return,
        };
        let next = reorder(self.canvas.clone(), &self.sel_nodes, o);
        self.apply(next, true);
    }

    pub fn nudge_selection(&mut self, dx: f64, dy: f64) {
        if self.sel_nodes.is_empty() || !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let expanded = with_group_contents(&self.canvas, &self.sel_nodes);
        let next = move_nodes(self.canvas.clone(), &expanded, Point::new(dx, dy));
        self.apply(next, true);
    }

    pub fn set_node_text(&mut self, id: &str, text: &str) {
        let next = set_node_text(self.canvas.clone(), id, text);
        self.apply(next, true);
    }

    /// Update a text card's text and grow its height to `min_height` if currently shorter (one
    /// undo step).
    pub fn set_node_text_fitted(&mut self, id: &str, text: &str, min_height: f64) {
        let Some(r) = self.canvas.node(id).map(node_rect) else {
            return;
        };
        let mut next = set_node_text(self.canvas.clone(), id, text);
        if min_height.is_finite() && min_height > r.height() + 0.5 {
            next = set_node_rect(
                next,
                id,
                &Rect::from_size(r.top_left(), Size::new(r.width(), min_height.ceil())),
            );
        }
        self.apply(next, true);
    }

    pub fn set_node_file(&mut self, id: &str, file: &str, subpath: &str) {
        let next = set_node_file(self.canvas.clone(), id, &paths::normalize(file), subpath);
        self.apply(next, true);
    }

    pub fn set_node_url(&mut self, id: &str, url: &str) {
        let next = set_node_url(self.canvas.clone(), id, url.trim());
        self.apply(next, true);
    }

    pub fn set_group_label(&mut self, id: &str, label: &str) {
        let next = set_group_label(self.canvas.clone(), id, label);
        self.apply(next, true);
    }

    pub fn set_group_background(&mut self, id: &str, path: &str, style: &str) {
        let normalized = if path.is_empty() {
            String::new()
        } else {
            paths::normalize(path)
        };
        let next = set_group_background(self.canvas.clone(), id, &normalized, style);
        self.apply(next, true);
    }

    pub fn set_edge_label(&mut self, id: &str, label: &str) {
        let next = set_edge_label(self.canvas.clone(), id, label);
        self.apply(next, true);
    }

    pub fn set_arrows(&mut self, at_start: bool, at_end: bool) {
        let next = set_edge_ends(self.canvas.clone(), &self.sel_edges, at_start, at_end);
        self.apply(next, true);
        self.emit(CanvasEvent::SelectionChanged);
    }

    pub fn reverse_selected_edges(&mut self) {
        let next = reverse_edges(self.canvas.clone(), &self.sel_edges);
        self.apply(next, true);
    }

    pub fn resize_node(&mut self, id: &str, width: f64, height: f64) {
        if !width.is_finite() || !height.is_finite() {
            return;
        }
        let Some(r) = self.canvas.node(id).map(node_rect) else {
            return;
        };
        let next = set_node_rect(
            self.canvas.clone(),
            id,
            &Rect::from_size(r.top_left(), Size::new(width, height)),
        );
        self.apply(next, true);
    }

    /// Connect two cards (empty side strings choose automatically when drawn); returns the new
    /// edge's id (`""` when nothing was connected).
    pub fn connect_cards(
        &mut self,
        from: &str,
        to: &str,
        from_side: &str,
        to_side: &str,
    ) -> String {
        let (next, id) = connect_nodes(
            self.canvas.clone(),
            from,
            from_side,
            to,
            to_side,
            &mut make_id_source(&mut self.id_source),
        );
        self.apply(next, true);
        id.unwrap_or_default()
    }

    pub fn undo(&mut self) {
        if self.undo.is_empty() || self.gesture != Gesture::None {
            return;
        }
        let prev = self.undo.pop_back().expect("undo non-empty");
        self.redo.push(self.canvas.clone());
        self.set_modified(true);
        self.set_document(prev);
        self.emit(CanvasEvent::HistoryChanged);
    }

    pub fn redo(&mut self) {
        if self.redo.is_empty() || self.gesture != Gesture::None {
            return;
        }
        let next = self.redo.pop().expect("redo non-empty");
        self.undo.push_back(self.canvas.clone());
        self.set_modified(true);
        self.set_document(next);
        self.emit(CanvasEvent::HistoryChanged);
    }

    // ---- Clipboard ------------------------------------------------------------------------------

    /// Copy the selected nodes (expanding selected groups) and edges onto the thread clipboard as
    /// a JSON Canvas fragment. Returns `false` if nothing is selected or no clipboard is present.
    pub fn copy_selection(&self) -> bool {
        if self.sel_nodes.is_empty() && self.sel_edges.is_empty() {
            return false;
        }
        let Some(cb) = clipboard::clipboard() else {
            return false;
        };
        let expanded = with_group_contents(&self.canvas, &self.sel_nodes);
        let text = fragment_text(&self.canvas, &expanded, &self.sel_edges);
        cb.set_text(&text, ClipboardMode::Clipboard);
        true
    }

    /// Copy and remove the selection (expanding selected groups).
    pub fn cut_selection(&mut self) -> bool {
        if !self.copy_selection() {
            return false;
        }
        let expanded = with_group_contents(&self.canvas, &self.sel_nodes);
        let next = remove_items(self.canvas.clone(), &expanded, &self.sel_edges);
        self.apply(next, true);
        self.clear_selection();
        true
    }

    fn paste_target(&self, x: f64, y: f64) -> Point {
        if x < 0.0 || y < 0.0 {
            match self.pointer {
                Some(p) => self.to_canvas(p.x, p.y),
                None => self.view_center(),
            }
        } else {
            self.to_canvas(x, y)
        }
    }

    /// Paste from the thread clipboard at screen position `(x, y)` (`< 0`: pointer or viewport
    /// centre).
    pub fn paste(&mut self, x: f64, y: f64) -> PasteResult {
        let Some(data) = clipboard::clipboard().and_then(|c| c.mime_data(ClipboardMode::Clipboard))
        else {
            return PasteResult::default();
        };
        let at = self.paste_target(x, y);
        let text = data.text.as_deref().unwrap_or("");
        if parse_fragment(text).is_some() {
            return self.paste_text(text, x, y);
        }
        // Files copied in a file manager (`text/uri-list`).
        let urls = mime_urls(&data);
        if !urls.is_empty()
            && let Some(host) = self.host.clone()
        {
            let mut stored = Vec::new();
            for url in &urls {
                let parsed = Url::new(url);
                if !parsed.is_local_file() && parsed.scheme() != "content" {
                    continue;
                }
                let path = host.import_attachment_file(url, MAX_ATTACHMENT_BYTES);
                if !path.is_empty() {
                    stored.push(path);
                }
            }
            if !stored.is_empty() {
                let refs: Vec<&str> = stored.iter().map(String::as_str).collect();
                let ids = self.add_files(&refs, at.x, at.y);
                return PasteResult {
                    pasted: ids.len(),
                    kind: PasteKind::Files,
                };
            }
        }
        // A picture (e.g. screenshot) as PNG stored in the attachments folder.
        let only_address = text.trim().is_empty() || is_web_address(text.trim());
        if data.has_image()
            && only_address
            && let Some(host) = self.host.clone()
            && let Some(png) = data.image_png.as_deref()
            && !png.is_empty()
        {
            let stamp = host.now().strftime("%Y%m%d%H%M%S").to_string();
            let name = format!(
                "{}.png",
                tr!(
                    "brulion::canvasview::CanvasEditor",
                    "Pasted image %1",
                    stamp
                )
            );
            let path = host.save_attachment(&name, png);
            if !path.is_empty() {
                self.add_file(&path, "", at.x, at.y);
                return PasteResult {
                    pasted: 1,
                    kind: PasteKind::Picture,
                };
            }
        }
        self.paste_text(text, x, y)
    }

    /// Paste `text` at screen position `(x, y)` (`< 0`: pointer or viewport centre): a JSON Canvas
    /// fragment as cards & edges, a web address as a link card, otherwise as a text card.
    pub fn paste_text(&mut self, text: &str, x: f64, y: f64) -> PasteResult {
        let at = self.paste_target(x, y);
        if let Some(fragment) = parse_fragment(text) {
            let b = bounds(&fragment);
            let origin = self.clamped_canvas(at - Point::new(b.width() / 2.0, b.height() / 2.0));
            let (next, ids) = paste(
                self.canvas.clone(),
                &fragment,
                origin,
                &mut make_id_source(&mut self.id_source),
            );
            self.apply(next, true);
            let count = ids.len();
            self.set_selection(ids.into_iter().collect(), HashSet::new());
            return PasteResult {
                pasted: count,
                kind: PasteKind::Cards,
            };
        }
        let trimmed = text.trim();
        if trimmed.is_empty() || utf16_len(trimmed) > Self::MAX_PASTED_TEXT {
            return PasteResult::default();
        }
        if is_web_address(trimmed) {
            self.add_link(trimmed, at.x, at.y);
            return PasteResult {
                pasted: 1,
                kind: PasteKind::Link,
            };
        }
        self.add_text(at.x, at.y, trimmed);
        PasteResult {
            pasted: 1,
            kind: PasteKind::Text,
        }
    }
}
