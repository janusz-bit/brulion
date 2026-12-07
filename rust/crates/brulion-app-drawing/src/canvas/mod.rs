//! `DrawingCanvas` controller state (`src/app/drawing/drawingcanvas.{h,cpp}`): properties,
//! document loading and external merging, undo/redo history, viewport transforms, input state
//! machine (stylus/tablet, mouse, touch, wheel, pinch, palm rejection), stroke & erase gestures,
//! and snapshot preparation. Selection, handles, shapes, polygons, text and clipboard actions
//! live in [`tools`].

mod tools;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_drawing::backdrop::{
    backdrop_index, backdrop_source, data_url, remove_backdrop, set_backdrop, valid_backdrop_image,
};
use brulion_drawing::drawingfile::{
    DrawingFile, FileFormat, format_name, read_drawing_file, reads_back, write_drawing_file,
};
use brulion_drawing::edit::{
    EditStamp, ElementDiff, Handle, TextMetrics, apply_diff, delete_elements, diff_elements,
    is_locked, new_element_id, polygon_kind_from_name,
};
use brulion_drawing::excalidrawmd::{
    EMBEDDED_FILE_KEY, ExcalidrawMarkdown, embedded_file_entry, embedded_files,
    read_excalidraw_markdown,
};
use brulion_drawing::geom::{Point, Rect, Size, fuzzy_compare, qmax, qmin};
use brulion_drawing::geometry::{
    DRAWING_HATCH_LINES, MAX_HATCH_LINES, Path, touches_segment,
};
use brulion_drawing::merge::{MergeBase, merge, merge_base, merge_key};
use brulion_drawing::model::{
    Arrowhead, Background, COORDINATE_LIMIT, Drawing, Element, ElementType, FillStyle, PaperTheme,
    ReadError, StrokePoint, StrokeStyle, TextAlign, Tool, VerticalAlign, background_from_name,
    background_name, editable, normalize_stroke, paper_theme_from_name, paper_theme_name, qclamp,
};
use brulion_drawing::palette::{
    Rgba, color_name, contrast, dark_color, dark_rgba, display_ink, display_paper, is_dark_shade,
    parse_color, renders_dark,
};
use brulion_drawing::stroke::{outline_options, stroke_outline};
use brulion_drawing::svgwrite::{SvgOptions, to_svg};
use brulion_qtjson::{Object, object_eq};
use brulion_util::pixels::Pixels;
use brulion_util::unicode::eq_ignore_case;

use crate::backdrops::{PreparedBackdrop, encode_backdrop};
use crate::host::{DrawingHost, FakeDrawingHost};
use crate::render::{
    Affine2D, Color, DrawCommand, PaperPlan, Prepared, dark_image, dark_picture_key,
    decode_picture_data_url, element_draw_commands, file_id_of_picture_key, outline_path,
    paper_plan, path_bounds, prepare,
};

pub const MIN_ZOOM: f64 = 0.1;
pub const MAX_ZOOM: f64 = 10.0;
/// Eraser radius on screen (px).
pub const ERASER_RADIUS: f64 = 12.0;
/// Highlighter opacity (0–100).
pub const HIGHLIGHTER_OPACITY: i32 = 40;
/// Tap tolerance on an element (px on screen: mouse vs. touch/stylus).
pub const TAP_TOLERANCE: f64 = 8.0;
pub const TOUCH_TAP_TOLERANCE: f64 = 14.0;
/// Lassos shorter than this (px) act as taps; shapes smaller than `MIN_SHAPE` are dropped.
pub const TAP_LENGTH: f64 = 8.0;
pub const MIN_SHAPE: f64 = 3.0;
/// Offset of duplicated elements (scene units).
pub const DUPLICATE_OFFSET: f64 = 10.0;
/// Selection frame padding and rotation handle offset (px on screen).
pub const FRAME_PADDING: f64 = 6.0;
pub const ROTATE_HANDLE_DISTANCE: f64 = 28.0;
/// Handle hit-test reach (px on screen: mouse vs. touch/stylus).
pub const HANDLE_REACH: f64 = 9.0;
pub const TOUCH_HANDLE_REACH: f64 = 18.0;
/// Sides shorter than this omit midpoint edge handles (px).
pub const MIN_SIDE_FOR_EDGE_HANDLE: f64 = 40.0;
/// Frames shorter than this move when pressed inside instead of grabbing handles (px).
pub const MIN_SIDE_FOR_INNER_HANDLES: f64 = 24.0;
/// Minimum resized side left by a handle drag (px on screen).
pub const MIN_RESIZED_SIDE: f64 = 4.0;
/// Maximum plain-text paste length in UTF-16 code units (`QString::size`).
pub const MAX_PASTED_TEXT: usize = 20_000;
/// Maximum undo history depth.
pub const MAX_UNDO_STEPS: usize = 500;
/// Margin (px) around content when placing or fitting the view.
pub const VIEW_MARGIN: f64 = 24.0;
/// Delay (ms) before a wheel/pinch view gesture settles and re-renders the cache.
pub const SETTLE_INTERVAL_MS: u64 = 160;
/// Maximum time (ms) and distance (px) between two taps to trigger a double-tap text edit.
pub const DOUBLE_TAP_INTERVAL_MS: u64 = 450;
pub const DOUBLE_TAP_DISTANCE: f64 = 12.0;
/// Finger stroke cancel threshold when a second finger or stylus lands.
pub const PALM_STROKE_CANCEL_MS: u64 = 300;
pub const PALM_STROKE_MIN_POINTS: usize = 8;

const ALL_TOOLS: [&str; 21] = [
    "pen",
    "highlighter",
    "eraser",
    "select",
    "rectangle",
    "ellipse",
    "diamond",
    "line",
    "arrow",
    "text",
    "triangle",
    "rightTriangle",
    "parallelogram",
    "trapezoid",
    "pentagon",
    "hexagon",
    "star",
    "blockArrow",
    "callout",
    "heart",
    "cloud",
];

/// Pointer cursor shapes the canvas requests from the host window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorShape {
    #[default]
    Cross,
    Arrow,
    IBeam,
    OpenHand,
    PointingHand,
    SizeHor,
    SizeVer,
    SizeFDiag,
    SizeBDiag,
    SizeAll,
}

/// Keyboard modifiers carried on pointer/wheel events.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

/// Mouse button on press/release.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MouseButton {
    #[default]
    None,
    Left,
    Right,
    Middle,
    Extra3,
    Other,
}

/// Currently depressed pointer buttons bitmask.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MouseButtons {
    pub left: bool,
    pub right: bool,
    pub middle: bool,
    pub extra3: bool,
}

impl MouseButtons {
    pub const fn none() -> Self {
        MouseButtons {
            left: false,
            right: false,
            middle: false,
            extra3: false,
        }
    }

    pub const fn left() -> Self {
        MouseButtons {
            left: true,
            ..Self::none()
        }
    }

    pub const fn right() -> Self {
        MouseButtons {
            right: true,
            ..Self::none()
        }
    }

    pub const fn middle() -> Self {
        MouseButtons {
            middle: true,
            ..Self::none()
        }
    }

    pub const fn extra3() -> Self {
        MouseButtons {
            extra3: true,
            ..Self::none()
        }
    }

    pub const fn is_empty(self) -> bool {
        !self.left && !self.right && !self.middle && !self.extra3
    }

    pub const fn has_eraser_button(self) -> bool {
        self.right || self.extra3
    }
}

/// Source device kind of a mouse event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PointerDevice {
    #[default]
    Mouse,
    Stylus,
    Airbrush,
    TouchScreen,
}

/// Pointer tip reported on a tablet/stylus event (including Qt for Android's Qt 5 values).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TabletPointerType {
    #[default]
    Pen,
    Eraser,
    /// Qt for Android reports Qt 5's `QTabletEvent::Pen` (`1`).
    AndroidPen,
    /// Qt for Android reports Qt 5's `QTabletEvent::Eraser` (`3`).
    AndroidEraser,
    Unknown,
}

impl TabletPointerType {
    pub const fn is_eraser(self) -> bool {
        matches!(self, TabletPointerType::Eraser | TabletPointerType::AndroidEraser)
    }

    /// Maps a raw Qt `QPointingDevice::PointerType` integer value (`3` = Android Qt 5 eraser).
    pub const fn from_qt_pointer_type(raw: i32, is_qt6_eraser: bool) -> Self {
        if is_qt6_eraser {
            TabletPointerType::Eraser
        } else if raw == 3 {
            TabletPointerType::AndroidEraser
        } else if raw == 1 {
            TabletPointerType::AndroidPen
        } else {
            TabletPointerType::Pen
        }
    }
}

/// Phase of a [`TabletEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabletEventKind {
    Press,
    Move,
    Release,
}

/// Stylus/tablet input delivered from the window event filter (`handleTablet`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabletEvent {
    pub kind: TabletEventKind,
    pub item_pos: Point,
    pub global_pos: Point,
    pub timestamp_ms: u64,
    pub pointer_type: TabletPointerType,
    pub buttons: MouseButtons,
    pub pressure: f64,
    pub modifiers: Modifiers,
    /// True when the canvas is the topmost input item under the pen (no popup/toast over it).
    pub on_top: bool,
    /// True when `item_pos` lies within the canvas item's bounds (for hover ring tracking).
    pub inside_item: bool,
}

/// Mouse press/move/release event (`mousePressEvent`, `mouseMoveEvent`, `mouseReleaseEvent`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MouseEvent {
    pub item_pos: Point,
    pub global_pos: Point,
    pub timestamp_ms: u64,
    pub button: MouseButton,
    pub buttons: MouseButtons,
    pub device: PointerDevice,
    pub pointer_type: TabletPointerType,
    pub modifiers: Modifiers,
}

/// State of one contact in a [`TouchEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPointState {
    Pressed,
    Updated,
    Stationary,
    Released,
}

/// One touch contact point in item coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchPoint {
    pub id: i32,
    pub state: TouchPointState,
    pub item_pos: Point,
}

/// Multi-touch event (`touchEvent`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TouchEvent {
    pub cancelled: bool,
    pub points: Vec<TouchPoint>,
    pub modifiers: Modifiers,
}

/// Scroll/zoom wheel event (`wheelEvent`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WheelEvent {
    pub item_pos: Point,
    pub pixel_delta: Point,
    pub angle_delta: Point,
    pub modifiers: Modifiers,
}

/// Precision-touchpad pinch zoom event (`QEvent::NativeGesture`, `Qt::ZoomNativeGesture`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NativeZoomEvent {
    pub item_pos: Point,
    pub value: f64,
}

/// Status returned by [`DrawingCanvas::load`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadStatus {
    Ok,
    ReadOnly,
    NotDrawing,
    Corrupt,
}

impl LoadStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            LoadStatus::Ok => "",
            LoadStatus::ReadOnly => "readonly",
            LoadStatus::NotDrawing => "notDrawing",
            LoadStatus::Corrupt => "corrupt",
        }
    }
}

/// Status returned by [`DrawingCanvas::set_backdrop`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetBackdropStatus {
    Ok,
    ReadOnly,
    Busy,
    Invalid,
    TooLarge,
}

impl SetBackdropStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            SetBackdropStatus::Ok => "",
            SetBackdropStatus::ReadOnly => "readonly",
            SetBackdropStatus::Busy => "busy",
            SetBackdropStatus::Invalid => "invalid",
            SetBackdropStatus::TooLarge => "tooLarge",
        }
    }
}

/// An Obsidian Excalidraw plugin embedded picture link (`embeddedFiles` property).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedFileLink {
    pub file_id: String,
    pub link: String,
}

/// Text editor opening request (`textEditRequested` signal / `textRequest` property).
#[derive(Debug, Clone, PartialEq)]
pub struct TextEditRequest {
    pub id: String,
    pub container_id: String,
    pub scene_x: f64,
    pub scene_y: f64,
    pub width: f64,
    pub text: String,
    pub font_size: f64,
    pub font_family: String,
    pub color: Color,
    pub stored_color: String,
    pub align: TextAlign,
    pub valign: VerticalAlign,
}

impl TextEditRequest {
    pub const fn align_name(&self) -> &'static str {
        match self.align {
            TextAlign::Left => "left",
            TextAlign::Center => "center",
            TextAlign::Right => "right",
        }
    }

    pub const fn valign_name(&self) -> &'static str {
        match self.valign {
            VerticalAlign::Middle => "middle",
            VerticalAlign::Bottom => "bottom",
            VerticalAlign::Top => "top",
        }
    }
}

/// What the current selection looks like and which style actions apply (`selectionStyle`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SelectionStyleInfo {
    pub fillable: bool,
    pub fill: Option<String>,
    pub fill_style: Option<FillStyle>,
    pub thick: bool,
    pub thickness: Option<i32>,
    pub dashable: bool,
    pub stroke_style: Option<StrokeStyle>,
    pub opacity: Option<i32>,
    pub roundable: bool,
    pub rounded: Option<bool>,
    pub text: bool,
    pub font_size: Option<f64>,
    pub heads: bool,
    pub start_head: Option<Arrowhead>,
    pub end_head: Option<Arrowhead>,
    pub can_group: bool,
    pub can_ungroup: bool,
    pub can_align: bool,
    pub can_distribute: bool,
}

/// Raw style patch passed to [`DrawingCanvas::style_selection`] (matches QML's `QVariantMap`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StylePatch {
    pub fill: Option<String>,
    pub fill_style: Option<String>,
    pub thickness: Option<i32>,
    pub stroke_style: Option<String>,
    pub opacity: Option<i32>,
    pub rounded: Option<bool>,
    pub font_size: Option<f64>,
    pub start_head: Option<String>,
    pub end_head: Option<String>,
}

/// Result of [`DrawingCanvas::paste`] / [`DrawingCanvas::paste_text`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PasteResult {
    pub pasted: usize,
    pub skipped: usize,
    pub text: bool,
}

/// A handle of the selection frame (8 resize handles plus the rotation handle).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameHandle {
    Resize(Handle),
    Rotate,
}

/// Selection transform frame in scene coordinates (`box` rotated by `angle` about its centre).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SelectionFrame {
    pub valid: bool,
    pub r#box: Rect,
    pub angle: f64,
    pub proportional: bool,
    pub fixed_shape: bool,
    pub edges: bool,
    pub rotates: bool,
}

/// Read-only view of the committed layer when rendered elsewhere (`layerElsewhere`).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerState {
    pub scene_to_item: Affine2D,
    pub dark: bool,
    pub hidden: HashSet<String>,
    pub backdrop: Option<usize>,
}

/// One element rendered into the cached layer during [`DrawingCanvas::render_cache_plan`].
#[derive(Debug, Clone, PartialEq)]
pub struct CachedElementCommands {
    pub index: usize,
    pub key: String,
    pub commands: Vec<DrawCommand>,
}

/// Backend-agnostic plan of the cached paper + committed elements layer (`renderCache`).
#[derive(Debug, Clone, PartialEq)]
pub struct CacheRenderPlan {
    pub size: Size,
    pub dpr: f64,
    pub paper: PaperPlan,
    pub scene_to_item: Affine2D,
    pub visible: Rect,
    pub elements: Vec<CachedElementCommands>,
}

/// One overlay element drawn on top of the cached view (a moved selection or a shape drag).
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayElement {
    pub element: Element,
    pub prepared: Prepared,
    pub commands: Vec<DrawCommand>,
}

/// Consistent snapshot taken before painting a frame (`DrawingCanvas::Snapshot` /
/// `prepareSnapshot`).
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasSnapshot {
    pub layer_elsewhere: bool,
    pub cache_current: bool,
    pub cache_to_item: Affine2D,
    pub cache_plan: Option<CacheRenderPlan>,
    pub paper: Color,
    pub dark: bool,
    pub paper_is_dark: bool,
    /// Live freehand stroke outline path in item coordinates.
    pub live: Path,
    pub live_color: Color,
    pub eraser: Option<Point>,
    pub eraser_radius: f64,
    pub overlay: Affine2D,
    pub overlay_elements: Vec<OverlayElement>,
    pub lasso: Vec<Point>,
    pub frame: Vec<Point>,
    pub handles: Vec<Point>,
    pub rotate_handle: Option<Point>,
    pub rotate_anchor: Option<Point>,
    pub selected: Vec<Rect>,
    pub selection_color: Color,
}

/// Signals emitted by [`DrawingCanvas`], collected in order and drained via
/// [`DrawingCanvas::take_events`].
#[derive(Debug, Clone, PartialEq)]
pub enum CanvasEvent {
    ToolChanged,
    ColorChanged,
    PenWidthChanged,
    FontSizeChanged,
    SelectionChanged,
    SelectModeChanged,
    SelectionColorChanged,
    TextEditingChanged,
    TextEditRequested(TextEditRequest),
    TextCommitRequested,
    EmbeddedFilesChanged,
    BackgroundChanged,
    ThemeChanged,
    PaperChanged,
    AppDarkChanged,
    RenderChanged,
    FingerDrawsChanged,
    StylusSeenChanged,
    PanModeChanged,
    InteractiveChanged,
    ViewChanged,
    LayerElsewhereChanged,
    LayerChanged,
    HistoryChanged,
    ModifiedChanged,
    LoadedChanged,
    BusyChanged,
    ContentChanged,
    UserMovedView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Gesture {
    #[default]
    None,
    Draw,
    Erase,
    Pan,
    Pinch,
    Lasso,
    Move,
    Shape,
    Tap,
    Resize,
    Rotate,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Pointer {
    pub stylus: bool,
    pub eraser: bool,
    pub touch: bool,
    pub pressure: f64,
    pub modifiers: Modifiers,
}

impl Pointer {
    pub(super) fn touch_with(modifiers: Modifiers) -> Self {
        Pointer {
            stylus: false,
            eraser: false,
            touch: true,
            pressure: 0.5,
            modifiers,
        }
    }
}

#[derive(Debug, Clone)]
enum Op {
    Elements(ElementDiff),
    Background {
        before: Background,
        after: Background,
    },
    Theme {
        before: PaperTheme,
        after: PaperTheme,
    },
    Paper {
        before: String,
        after: String,
    },
}

fn cursor_for(pan_mode: bool, tool: &str) -> CursorShape {
    if pan_mode {
        CursorShape::OpenHand
    } else if tool == "select" {
        CursorShape::Arrow
    } else if tool == "text" {
        CursorShape::IBeam
    } else {
        CursorShape::Cross
    }
}

/// UI-free controller for `DrawingCanvas` (`src/app/drawing/drawingcanvas.{h,cpp}`).
pub struct DrawingCanvas {
    pub(super) host: Rc<dyn DrawingHost>,

    // The drawing.
    pub(super) doc: Drawing,
    pub(super) prepared: Vec<Prepared>,
    pictures: RefCell<HashMap<String, Pixels>>,
    dark_backdrops: RefCell<HashMap<String, String>>,
    paper_light: Color,
    paper_dark: Color,
    app_dark: bool,
    interactive: bool,
    layer_elsewhere: bool,
    pub(super) editable: bool,
    format: FileFormat,
    format_known: bool,
    markdown: Option<Arc<ExcalidrawMarkdown>>,
    embedded_links: Vec<EmbeddedFileLink>,
    embedded_files: Object,
    pub(super) text_request: Option<TextEditRequest>,
    writable: bool,
    modified: bool,
    base: MergeBase,
    known: Vec<u8>,
    undo: VecDeque<Op>,
    redo: Vec<Op>,

    // Tools.
    pub(super) tool: String,
    pub(super) color: Color,
    pub(super) pen_width: f64,
    pub(super) font_size: f64,
    selection_color: Color,
    finger_draws: bool,
    stylus_seen: bool,
    pub(super) pan_mode: bool,

    // The view.
    pub(super) size: Size,
    pub(super) zoom: f64,
    pub(super) center: Point,
    view_set: bool,
    interacting_view: bool,
    settle_timer_active: bool,

    // Input.
    pub(super) gesture: Gesture,
    live: Element,
    live_stylus: bool,
    live_min_pressure: f64,
    live_max_pressure: f64,
    live_clock_start_ms: u64,
    live_path: Path,
    live_dirty: Rect,
    pub(super) erasing: HashSet<String>,
    pub(super) selected: HashSet<String>,
    pub(super) gesture_start: Point,
    pub(super) lasso: Vec<Point>,
    pub(super) lasso_length: f64,
    pub(super) move_delta: Point,
    pub(super) select_mode: String,
    pub(super) transform_frame: SelectionFrame,
    pub(super) transform_handle: Option<FrameHandle>,
    pub(super) resize_to: Rect,
    pub(super) rotate_by: f64,
    pub(super) gesture_transform: Affine2D,
    pub(super) live_shape: Element,
    pub(super) live_shape_shown: bool,
    pub(super) last_tap_ms: Option<u64>,
    pub(super) last_tap_pos: Point,
    pub(super) text_editing: bool,
    pub(super) text_edit_key: String,
    pub(super) last_item_pos: Point,
    pan_start: Point,
    pan_center: Point,
    pinch_distance: f64,
    pinch_zoom: f64,
    pinch_scene: Point,
    touch_draw_id: Option<i32>,
    hover: Option<Point>,
    pub(super) pointer: Option<Point>,
    tablet_gesture: bool,
    touch_gesture: bool,
    ignore_touch: bool,
    ignore_mouse: bool,
    last_tablet_time: u64,
    last_tablet_global: Point,
    pub(super) cursor: Option<CursorShape>,

    // Cache state.
    cache_zoom: f64,
    cache_center: Point,
    cache_size: Size,
    cache_valid: bool,
    needs_repaint: bool,
    dirty_rect: Option<Rect>,
    appended_cache_indices: Vec<usize>,

    pub(super) events: Vec<CanvasEvent>,
}

impl fmt::Debug for DrawingCanvas {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DrawingCanvas")
            .field("tool", &self.tool)
            .field("stroke_count", &self.doc.strokes.len())
            .field("selection_count", &self.selected.len())
            .field("zoom", &self.zoom)
            .field("center", &self.center)
            .field("modified", &self.modified)
            .field("editable", &self.editable)
            .field("gesture", &self.gesture)
            .finish()
    }
}

impl Default for DrawingCanvas {
    fn default() -> Self {
        Self::new(Rc::new(FakeDrawingHost::new()))
    }
}

impl DrawingCanvas {
    pub fn new(host: Rc<dyn DrawingHost>) -> Self {
        let paper_light = Color::rgb(0xff, 0xff, 0xff);
        let paper_dark = Color::rgb(0x12, 0x12, 0x12);
        let mut doc = Drawing::default();
        doc.paper = paper_light.hex_rgb();
        let base = merge_base(&doc);
        DrawingCanvas {
            host,
            doc,
            prepared: Vec::new(),
            pictures: RefCell::new(HashMap::new()),
            dark_backdrops: RefCell::new(HashMap::new()),
            paper_light,
            paper_dark,
            app_dark: false,
            interactive: true,
            layer_elsewhere: false,
            editable: true,
            format: FileFormat::Svg,
            format_known: false,
            markdown: None,
            embedded_links: Vec::new(),
            embedded_files: Object::new(),
            text_request: None,
            writable: true,
            modified: false,
            base,
            known: Vec::new(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            tool: "pen".to_owned(),
            color: Color::rgb(0x1f, 0x24, 0x30),
            pen_width: 1.0,
            font_size: 20.0,
            selection_color: Color::rgb(0x2c, 0x6a, 0xa3),
            finger_draws: true,
            stylus_seen: false,
            pan_mode: false,
            size: Size::default(),
            zoom: 1.0,
            center: Point::default(),
            view_set: false,
            interacting_view: false,
            settle_timer_active: false,
            gesture: Gesture::None,
            live: Element::default(),
            live_stylus: false,
            live_min_pressure: 1.0,
            live_max_pressure: 0.0,
            live_clock_start_ms: 0,
            live_path: Path::new(),
            live_dirty: Rect::default(),
            erasing: HashSet::new(),
            selected: HashSet::new(),
            gesture_start: Point::default(),
            lasso: Vec::new(),
            lasso_length: 0.0,
            move_delta: Point::default(),
            select_mode: "lasso".to_owned(),
            transform_frame: SelectionFrame::default(),
            transform_handle: None,
            resize_to: Rect::default(),
            rotate_by: 0.0,
            gesture_transform: Affine2D::identity(),
            live_shape: Element::default(),
            live_shape_shown: false,
            last_tap_ms: None,
            last_tap_pos: Point::new(-1e9, -1e9),
            text_editing: false,
            text_edit_key: String::new(),
            last_item_pos: Point::default(),
            pan_start: Point::default(),
            pan_center: Point::default(),
            pinch_distance: 0.0,
            pinch_zoom: 1.0,
            pinch_scene: Point::default(),
            touch_draw_id: None,
            hover: None,
            pointer: None,
            tablet_gesture: false,
            touch_gesture: false,
            ignore_touch: false,
            ignore_mouse: false,
            last_tablet_time: 0,
            last_tablet_global: Point::new(-1e9, -1e9),
            cursor: Some(CursorShape::Cross),
            cache_zoom: 0.0,
            cache_center: Point::default(),
            cache_size: Size::default(),
            cache_valid: false,
            needs_repaint: false,
            dirty_rect: None,
            appended_cache_indices: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn take_events(&mut self) -> Vec<CanvasEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn needs_repaint(&self) -> bool {
        self.needs_repaint
    }

    pub fn take_repaint_state(&mut self) -> (bool, Option<Rect>) {
        let needed = std::mem::take(&mut self.needs_repaint);
        let rect = self.dirty_rect.take();
        (needed, rect)
    }

    pub fn take_appended_cache_indices(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.appended_cache_indices)
    }

    pub fn settle_timer_active(&self) -> bool {
        self.settle_timer_active
    }

    pub fn fire_settle_timer(&mut self) {
        self.settle_timer_active = false;
        self.end_view_gesture();
    }

    pub fn cursor(&self) -> Option<CursorShape> {
        self.cursor
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Updates the canvas viewport size (`geometryChange`).
    pub fn set_size(&mut self, new_size: Size) {
        if new_size == self.size {
            return;
        }
        let old = self.size;
        self.size = new_size;
        if !self.interactive {
            self.fit_all();
        } else if !self.view_set {
            self.place_view();
        } else if old.width > 0.0 && old.height > 0.0 {
            self.center += Point::new(new_size.width - old.width, new_size.height - old.height)
                / (2.0 * self.zoom);
        }
        self.invalidate_cache();
        if !self.selected.is_empty() {
            self.events.push(CanvasEvent::SelectionChanged);
        }
    }

    /// Notifies the canvas that the window's device pixel ratio changed (`itemChange`).
    pub fn device_pixel_ratio_changed(&mut self) {
        self.invalidate_cache();
    }

    // --- Properties ---------------------------------------------------------------------------

    pub fn tool(&self) -> &str {
        &self.tool
    }

    pub fn set_tool(&mut self, tool: &str) {
        let t = if ALL_TOOLS.contains(&tool) {
            tool
        } else {
            "pen"
        };
        if t == self.tool {
            return;
        }
        if self.busy() {
            self.cancel_tool_gesture();
        }
        self.tool = t.to_owned();
        self.hover = None;
        if t != "select" {
            self.clear_selection();
        }
        if self.interactive {
            self.cursor = Some(cursor_for(self.pan_mode, &self.tool));
        }
        self.request_full_repaint();
        self.events.push(CanvasEvent::ToolChanged);
    }

    pub(super) fn is_shape_tool(&self) -> bool {
        matches!(
            self.tool.as_str(),
            "rectangle" | "ellipse" | "diamond" | "line" | "arrow"
        ) || polygon_kind_from_name(&self.tool).is_some()
    }

    pub fn color(&self) -> Color {
        self.color
    }

    pub fn set_color(&mut self, color: Color) {
        if color == self.color {
            return;
        }
        self.color = color;
        self.events.push(CanvasEvent::ColorChanged);
    }

    pub fn pen_width(&self) -> f64 {
        self.pen_width
    }

    pub fn set_pen_width(&mut self, width: f64) {
        let width = qclamp(width, 0.1, 40.0);
        if !width.is_finite() || fuzzy_compare(width, self.pen_width) {
            return;
        }
        self.pen_width = width;
        self.events.push(CanvasEvent::PenWidthChanged);
    }

    pub fn font_size(&self) -> f64 {
        self.font_size
    }

    pub fn set_font_size(&mut self, size: f64) {
        let size = qclamp(size, 1.0, 1000.0);
        if !size.is_finite() || fuzzy_compare(size, self.font_size) {
            return;
        }
        self.font_size = size;
        self.events.push(CanvasEvent::FontSizeChanged);
    }

    pub fn selection_color(&self) -> Color {
        self.selection_color
    }

    pub fn set_selection_color(&mut self, color: Color) {
        if color == self.selection_color {
            return;
        }
        self.selection_color = color;
        self.request_full_repaint();
        self.events.push(CanvasEvent::SelectionColorChanged);
    }

    pub fn select_mode(&self) -> &str {
        &self.select_mode
    }

    pub fn text_editing(&self) -> bool {
        self.text_editing
    }

    pub fn text_request(&self) -> Option<&TextEditRequest> {
        self.text_request.as_ref()
    }

    pub fn background(&self) -> &'static str {
        background_name(self.doc.background)
    }

    pub fn set_background(&mut self, name: &str) {
        let b = background_from_name(name);
        if b == self.doc.background || !self.editable {
            return;
        }
        let op = Op::Background {
            before: self.doc.background,
            after: b,
        };
        self.apply(&op, true);
        self.push(op);
    }

    pub fn theme(&self) -> &'static str {
        paper_theme_name(self.doc.theme)
    }

    pub fn set_theme(&mut self, name: &str) {
        let t = paper_theme_from_name(name);
        if t == self.doc.theme || !self.editable {
            return;
        }
        let op = Op::Theme {
            before: self.doc.theme,
            after: t,
        };
        self.apply(&op, true);
        self.push(op);
    }

    pub fn paper(&self) -> &str {
        &self.doc.paper
    }

    pub fn set_paper(&mut self, color: &str) {
        let Some(c) = parse_color(color) else {
            return;
        };
        if c.a != 255 || !self.editable {
            return;
        }
        let name = color_name(c);
        if eq_ignore_case(&name, &self.doc.paper) {
            return;
        }
        let op = Op::Paper {
            before: self.doc.paper.clone(),
            after: name,
        };
        self.apply(&op, true);
        self.push(op);
    }

    fn sync_paper(&mut self) {
        self.paper_light = Color::from_css_hex(&display_paper(&self.doc.paper, false))
            .unwrap_or(Color::rgb(255, 255, 255));
        self.paper_dark = Color::from_css_hex(&display_paper(&self.doc.paper, true))
            .unwrap_or(Color::rgb(0x12, 0x12, 0x12));
    }

    pub fn paper_color(&self) -> Color {
        if self.dark() {
            self.paper_dark
        } else {
            self.paper_light
        }
    }

    pub fn paper_is_dark(&self) -> bool {
        let shown = self.paper_color();
        is_dark_shade(Rgba::new(
            i32::from(shown.r),
            i32::from(shown.g),
            i32::from(shown.b),
            255,
        ))
    }

    pub fn ink_contrast(&self, paper: &str) -> f64 {
        let shown_paper = parse_color(&display_paper(paper, self.dark()))
            .unwrap_or(Rgba::new(255, 255, 255, 255));
        let ink = Element::default().color;
        let shown_ink = if self.dark() {
            dark_color(&ink, &ink)
        } else {
            ink
        };
        let ink_rgba = parse_color(&shown_ink).unwrap_or(Rgba::new(0x1f, 0x24, 0x30, 255));
        contrast(ink_rgba, shown_paper)
    }

    pub fn dark(&self) -> bool {
        renders_dark(self.doc.theme, self.app_dark)
    }

    pub fn app_dark(&self) -> bool {
        self.app_dark
    }

    pub fn set_app_dark(&mut self, on: bool) {
        if on == self.app_dark {
            return;
        }
        let was_dark = self.dark();
        self.app_dark = on;
        self.events.push(CanvasEvent::AppDarkChanged);
        self.render_maybe_changed(was_dark);
    }

    fn render_maybe_changed(&mut self, was_dark: bool) {
        if self.dark() == was_dark {
            return;
        }
        self.invalidate_cache();
        if self.gesture == Gesture::Draw {
            self.update_live();
        }
        self.events.push(CanvasEvent::RenderChanged);
    }

    /// Stored colour as the paper shows it now (`displayColor`).
    pub fn display_color(&self, stored: Color, highlighter: bool) -> Color {
        if !self.dark() || highlighter {
            return stored;
        }
        Color::from_palette_rgba(dark_rgba(stored.to_palette_rgba()))
    }

    /// `display_color` formatted for QML (`#rrggbb` or `#aarrggbb`, `""` when invalid).
    pub fn display_color_name(&self, stored: &str, highlighter: bool) -> String {
        let Some(c) = Color::from_qt_string(stored) else {
            return String::new();
        };
        self.display_color(c, highlighter).name()
    }

    /// The 48 paper colours offered by the background dialog: 12 greys + 12 hues × 3 shades.
    pub fn paper_colors(&self) -> Vec<String> {
        let mut out: Vec<String> = [
            "#ffffff", "#fbf7ee", "#f5f0e1", "#f1f3f5", "#dee2e6", "#adb5bd", "#868e96",
            "#495057", "#343a40", "#1f2430", "#121212", "#000000",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let shades: [(f32, f32); 3] = [(0.9, 0.93), (0.75, 0.82), (0.5, 0.25)];
        for (sat, light) in shades {
            for h in 0..12 {
                let hue = (f64::from(h) / 12.0) as f32;
                out.push(Color::from_hsl_f(hue, sat, light, 1.0).hex_rgb());
            }
        }
        out
    }

    pub fn finger_draws(&self) -> bool {
        self.finger_draws
    }

    pub fn set_finger_draws(&mut self, on: bool) {
        if on == self.finger_draws {
            return;
        }
        self.finger_draws = on;
        self.events.push(CanvasEvent::FingerDrawsChanged);
    }

    pub fn stylus_seen(&self) -> bool {
        self.stylus_seen
    }

    pub fn pan_mode(&self) -> bool {
        self.pan_mode
    }

    pub fn set_pan_mode(&mut self, on: bool) {
        if on == self.pan_mode {
            return;
        }
        self.pan_mode = on;
        if self.interactive {
            self.cursor = Some(cursor_for(on, &self.tool));
        }
        self.events.push(CanvasEvent::PanModeChanged);
    }

    pub fn interactive(&self) -> bool {
        self.interactive
    }

    pub fn set_interactive(&mut self, on: bool) {
        if on == self.interactive {
            return;
        }
        self.interactive = on;
        if !on {
            self.cancel_stroke();
            if self.busy() {
                self.cancel_tool_gesture();
            }
            self.end_text_edit();
            self.tablet_gesture = false;
            self.touch_gesture = false;
            self.ignore_touch = false;
            self.ignore_mouse = false;
            self.hover = None;
            self.cursor = None;
            self.fit_all();
        } else {
            self.cursor = Some(cursor_for(self.pan_mode, &self.tool));
        }
        self.request_full_repaint();
        self.events.push(CanvasEvent::InteractiveChanged);
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn set_zoom(&mut self, zoom: f64) {
        let zoom = qclamp(zoom, MIN_ZOOM, MAX_ZOOM);
        if !zoom.is_finite() || fuzzy_compare(zoom, self.zoom) {
            return;
        }
        self.zoom = zoom;
        self.view_moved(false);
    }

    pub fn center(&self) -> Point {
        self.center
    }

    pub fn center_x(&self) -> f64 {
        self.center.x
    }

    pub fn set_center_x(&mut self, x: f64) {
        if !x.is_finite() || fuzzy_compare(x, self.center.x) {
            return;
        }
        self.center.x = x;
        self.view_moved(false);
    }

    pub fn center_y(&self) -> f64 {
        self.center.y
    }

    pub fn set_center_y(&mut self, y: f64) {
        if !y.is_finite() || fuzzy_compare(y, self.center.y) {
            return;
        }
        self.center.y = y;
        self.view_moved(false);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn modified(&self) -> bool {
        self.modified
    }

    pub fn editable(&self) -> bool {
        self.editable
    }

    pub fn format(&self) -> &'static str {
        if self.format_known {
            format_name(self.format)
        } else {
            ""
        }
    }

    pub fn legacy(&self) -> bool {
        self.format_known && !self.writable
    }

    pub fn stroke_count(&self) -> usize {
        self.doc.strokes.len()
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.gesture,
            Gesture::Draw
                | Gesture::Erase
                | Gesture::Lasso
                | Gesture::Move
                | Gesture::Shape
                | Gesture::Resize
                | Gesture::Rotate
        )
    }

    pub fn has_backdrop(&self) -> bool {
        backdrop_index(&self.doc).is_some()
    }

    pub fn backdrop_path(&self) -> String {
        backdrop_source(&self.doc).map_or_default(|s| s.path)
    }

    pub fn backdrop_page(&self) -> i32 {
        backdrop_source(&self.doc).map_or(0, |s| s.page)
    }

    pub fn embedded_files(&self) -> &[EmbeddedFileLink] {
        &self.embedded_links
    }

    pub fn current_drawing(&self) -> &Drawing {
        &self.doc
    }

    pub fn prepared(&self) -> &[Prepared] {
        &self.prepared
    }

    pub fn layer_elsewhere(&self) -> bool {
        self.layer_elsewhere
    }

    pub fn set_layer_elsewhere(&mut self, elsewhere: bool) {
        if elsewhere == self.layer_elsewhere {
            return;
        }
        self.layer_elsewhere = elsewhere;
        self.events.push(CanvasEvent::LayerElsewhereChanged);
        self.invalidate_cache();
    }

    pub fn layer(&self) -> LayerState {
        LayerState {
            scene_to_item: self.scene_to_item(),
            dark: self.dark(),
            hidden: self.hidden_keys(),
            backdrop: backdrop_index(&self.doc),
        }
    }

    pub fn has_bytes(&self, bytes: &[u8]) -> bool {
        !bytes.is_empty()
    }

    pub fn load_empty(&mut self) -> LoadStatus {
        self.load(&[])
    }

    pub fn is_known_file(&self, bytes: &[u8]) -> bool {
        !bytes.is_empty() && bytes == self.known.as_slice()
    }

    // --- The drawing --------------------------------------------------------------------------

    pub(super) fn sync_prepared(&mut self) {
        let stamp_of = |key: &str, version: i32, nonce: i32, updated: i64| {
            (key.to_owned(), version, nonce, updated)
        };
        let mut old: HashMap<(String, i32, i32, i64), VecDeque<usize>> =
            HashMap::with_capacity(self.prepared.len());
        for (i, p) in self.prepared.iter().enumerate() {
            old.entry(stamp_of(&p.key, p.version, p.nonce, p.updated))
                .or_default()
                .push_back(i);
        }
        let mut previous: Vec<Option<Prepared>> =
            self.prepared.drain(..).map(Some).collect();
        self.prepared.reserve(self.doc.strokes.len());
        let mut fresh = Vec::new();
        let mut reused_hatch = 0usize;
        for s in &self.doc.strokes {
            let key = if s.id.is_empty() {
                merge_key(s)
            } else {
                s.id.clone()
            };
            let lookup = stamp_of(&key, s.version, s.version_nonce, s.updated);
            if let Some(indices) = old.get_mut(&lookup)
                && let Some(idx) = indices.pop_front()
                && let Some(reused) = previous[idx].take()
            {
                reused_hatch += reused.hatch.len();
                self.prepared.push(reused);
            } else {
                fresh.push(self.prepared.len());
                self.prepared.push(Prepared::default());
            }
        }
        let mut budget = DRAWING_HATCH_LINES.saturating_sub(reused_hatch);
        for i in fresh {
            let p = prepare(&self.doc.strokes[i], MAX_HATCH_LINES.min(budget));
            budget = budget.saturating_sub(p.hatch.len());
            self.prepared[i] = p;
        }
        self.prune_pictures();
    }

    fn set_document(&mut self, mut doc: Drawing) {
        for (k, v) in self.embedded_files.iter() {
            if !doc.files.contains_key(k.as_str()) {
                doc.files.insert(k.clone(), v.clone());
            }
        }
        let same_files = object_eq(&doc.files, &self.doc.files);
        self.doc = doc;
        if !same_files {
            self.pictures.borrow_mut().clear();
        }
        self.sync_prepared();
        self.sync_paper();
        self.erasing.clear();
        self.invalidate_cache();
    }

    fn read_embedded_links(&mut self, bytes: &[u8], always: bool) {
        let mut links = Vec::new();
        if self.format_known && self.format == FileFormat::ExcalidrawMarkdown {
            for f in embedded_files(bytes) {
                links.push(EmbeddedFileLink {
                    file_id: f.file_id,
                    link: f.link,
                });
            }
        }
        if always || links != self.embedded_links {
            self.embedded_links = links;
            self.events.push(CanvasEvent::EmbeddedFilesChanged);
        }
    }

    pub fn provide_embedded_file(&mut self, file_id: &str, bytes: &[u8]) -> bool {
        let listed = self
            .embedded_links
            .iter()
            .any(|link| link.file_id == file_id);
        if !listed {
            return false;
        }
        let Some(entry) = embedded_file_entry(file_id, bytes) else {
            return false;
        };
        let own = self.doc.files.value(file_id).to_object();
        if !own.is_empty() && !own.value(EMBEDDED_FILE_KEY).to_bool() {
            return false;
        }
        if object_eq(&self.embedded_files.value(file_id).to_object(), &entry) {
            return true;
        }
        self.embedded_files.insert(file_id, entry.clone());
        self.doc.files.insert(file_id, entry);
        self.pictures.borrow_mut().remove(file_id);
        self.invalidate_cache();
        self.request_full_repaint();
        true
    }

    pub fn load(&mut self, bytes: &[u8]) -> LoadStatus {
        self.cancel_stroke();
        if self.busy() {
            self.cancel_tool_gesture();
        }
        self.end_text_edit();
        self.embedded_files = Object::new();
        let mut status = LoadStatus::Ok;
        let mut doc = Drawing::default();
        self.format = FileFormat::Svg;
        self.format_known = bytes.is_empty();
        self.markdown = None;
        self.writable = true;
        if !bytes.is_empty() {
            match read_drawing_file(bytes) {
                Err(ReadError::Corrupt) => status = LoadStatus::Corrupt,
                Err(_) => status = LoadStatus::NotDrawing,
                Ok(read) => {
                    self.format = read.format;
                    self.format_known = true;
                    self.markdown = read.markdown;
                    self.writable = read.writable;
                    if !read.writable || !editable(&read.drawing) {
                        status = LoadStatus::ReadOnly;
                    } else {
                        doc = read.drawing;
                    }
                }
            }
        }
        self.editable = status == LoadStatus::Ok;
        self.prepared.clear();
        self.read_embedded_links(if self.editable { bytes } else { &[] }, true);
        self.set_document(if self.editable {
            doc
        } else {
            Drawing::default()
        });
        self.base = merge_base(&self.doc);
        self.known = bytes.to_vec();
        self.set_selection(HashSet::new());
        let had_history = self.can_undo() || self.can_redo();
        self.undo.clear();
        self.redo.clear();
        if had_history {
            self.events.push(CanvasEvent::HistoryChanged);
        }
        self.set_modified(false);
        self.view_set = false;
        self.place_view();
        if !self.interactive {
            self.fit_all();
        }
        self.events.push(CanvasEvent::LoadedChanged);
        self.events.push(CanvasEvent::BackgroundChanged);
        self.events.push(CanvasEvent::ThemeChanged);
        self.events.push(CanvasEvent::PaperChanged);
        self.events.push(CanvasEvent::RenderChanged);
        self.events.push(CanvasEvent::ContentChanged);
        status
    }

    pub fn take_external(&mut self, bytes: &[u8]) -> bool {
        let Ok(file) = read_drawing_file(bytes) else {
            return false;
        };
        if !file.writable || !editable(&file.drawing) || !self.editable {
            return false;
        }
        let format_changed = !self.format_known || self.format != file.format;
        self.format = file.format;
        self.format_known = true;
        self.markdown = file.markdown;
        self.writable = true;
        let mut theirs = file.drawing;
        let taken = merge_base(&theirs);
        if self.modified {
            theirs = merge(&self.base, &self.doc, theirs);
        }
        let erasing = self.erasing.clone();
        self.read_embedded_links(bytes, false);
        self.set_document(theirs);
        self.erasing = erasing;
        self.base = taken;
        self.known = bytes.to_vec();
        self.prune_selection();
        if self.can_undo() || self.can_redo() {
            self.undo.clear();
            self.redo.clear();
            self.events.push(CanvasEvent::HistoryChanged);
        }
        if self.gesture == Gesture::Draw {
            self.update_live();
        }
        if format_changed {
            self.events.push(CanvasEvent::LoadedChanged);
        }
        self.events.push(CanvasEvent::BackgroundChanged);
        self.events.push(CanvasEvent::ThemeChanged);
        self.events.push(CanvasEvent::PaperChanged);
        self.events.push(CanvasEvent::RenderChanged);
        self.events.push(CanvasEvent::ContentChanged);
        true
    }

    pub fn file_bytes(&self) -> Vec<u8> {
        if !self.editable || !self.writable {
            return Vec::new();
        }
        let file = DrawingFile {
            format: self.format,
            drawing: Drawing::default(),
            markdown: self.markdown.clone(),
            writable: true,
        };
        write_drawing_file(&file, &self.doc, self.host.now_ms(), &self.svg_options())
    }

    pub fn svg(&self) -> Vec<u8> {
        if !self.editable {
            return Vec::new();
        }
        to_svg(&self.doc, &self.svg_options())
    }

    pub fn svg_options(&self) -> SvgOptions {
        let mut options = SvgOptions::default();
        let Some(backdrop) = backdrop_index(&self.doc) else {
            return options;
        };
        if self.doc.theme != PaperTheme::Dark {
            return options;
        }
        let file_id = self.doc.strokes[backdrop].file_id.clone();
        if !self.dark_backdrops.borrow().contains_key(&file_id) {
            let dark_key = dark_picture_key(&file_id);
            let cached_dark = self.pictures.borrow().get(&dark_key).cloned();
            let dark = match cached_dark {
                Some(px) if !px.is_null() => px,
                _ => {
                    let light = self
                        .pictures
                        .borrow()
                        .get(&file_id)
                        .cloned()
                        .unwrap_or_else(|| self.decode_file_picture(&file_id));
                    dark_image(&light)
                }
            };
            let encoded = encode_backdrop(&dark, |px, q| self.host.encode_jpeg(px, q));
            let url = if encoded.bytes.is_empty() {
                String::new()
            } else {
                data_url(&encoded)
            };
            self.dark_backdrops
                .borrow_mut()
                .insert(file_id.clone(), url);
        }
        if let Some(url) = self.dark_backdrops.borrow().get(&file_id)
            && !url.is_empty()
        {
            options.picture_images.insert(file_id, url.clone());
        }
        options
    }

    pub fn set_backdrop(&mut self, prepared: &PreparedBackdrop) -> SetBackdropStatus {
        if !self.editable || !self.writable {
            return SetBackdropStatus::ReadOnly;
        }
        if self.busy() || self.text_editing {
            return SetBackdropStatus::Busy;
        }
        if prepared.error.is_some() || !valid_backdrop_image(&prepared.image) {
            return SetBackdropStatus::Invalid;
        }
        let s = self.stamp();
        let mut next = self.doc.clone();
        if !set_backdrop(&mut next, &prepared.image, &prepared.source, &s) {
            return SetBackdropStatus::Invalid;
        }
        let file = DrawingFile {
            format: self.format,
            drawing: Drawing::default(),
            markdown: self.markdown.clone(),
            writable: true,
        };
        if !reads_back(&file, &next, s.now) {
            return SetBackdropStatus::TooLarge;
        }
        if self.edit_elements(|doc| *doc = next) {
            SetBackdropStatus::Ok
        } else {
            SetBackdropStatus::Invalid
        }
    }

    pub fn remove_backdrop(&mut self) {
        if !self.editable || !self.writable || self.busy() || self.text_editing {
            return;
        }
        self.edit_elements(|doc| {
            remove_backdrop(doc);
        });
    }

    pub fn mark_saved(&mut self, written: &[u8]) {
        if !written.is_empty() {
            self.known = written.to_vec();
            if self.format_known
                && self.format == FileFormat::ExcalidrawMarkdown
                && let Ok(read) = read_excalidraw_markdown(written)
            {
                self.markdown = Some(Arc::new(read.layout));
            }
        }
        self.base = merge_base(&self.doc);
        self.set_modified(false);
    }

    fn set_modified(&mut self, on: bool) {
        if on == self.modified {
            return;
        }
        self.modified = on;
        self.events.push(CanvasEvent::ModifiedChanged);
    }

    fn changed(&mut self) {
        self.set_modified(true);
        self.events.push(CanvasEvent::ContentChanged);
        if !self.selected.is_empty() {
            self.events.push(CanvasEvent::SelectionChanged);
        }
    }

    pub fn content_bounds(&self) -> Rect {
        let mut out = Rect::default();
        for p in &self.prepared {
            if !p.bounds.is_null() {
                out.unite(&p.bounds);
            }
        }
        out
    }

    fn decode_file_picture(&self, file_id: &str) -> Pixels {
        let Some(data) = decode_picture_data_url(&self.doc.files, file_id) else {
            return Pixels::default();
        };
        self.host
            .decode_picture(&data.bytes, &data.mime_type, None)
            .unwrap_or_default()
    }

    /// Decodes and caches a picture from `doc.files` (and its dark twin when `dark_backdrop` is
    /// true).
    pub fn picture(&self, file_id: &str, dark_backdrop: bool) -> Pixels {
        let light = {
            let mut cache = self.pictures.borrow_mut();
            if let Some(existing) = cache.get(file_id) {
                existing.clone()
            } else {
                drop(cache);
                let decoded = self.decode_file_picture(file_id);
                self.pictures
                    .borrow_mut()
                    .insert(file_id.to_owned(), decoded.clone());
                decoded
            }
        };
        if !dark_backdrop || light.is_null() {
            return light;
        }
        let key = dark_picture_key(file_id);
        let mut cache = self.pictures.borrow_mut();
        if let Some(existing) = cache.get(&key) {
            return existing.clone();
        }
        let dark = dark_image(&light);
        cache.insert(key, dark.clone());
        dark
    }

    /// Number of cached decoded pictures and encoded dark backdrops currently retained.
    pub fn kept_pictures(&self) -> usize {
        self.pictures.borrow().len() + self.dark_backdrops.borrow().len()
    }

    fn prune_pictures(&self) {
        if self.pictures.borrow().is_empty() && self.dark_backdrops.borrow().is_empty() {
            return;
        }
        let mut shown: HashSet<&str> = HashSet::new();
        for e in &self.doc.strokes {
            if e.r#type == ElementType::Image && !e.file_id.is_empty() {
                shown.insert(e.file_id.as_str());
            }
        }
        self.pictures
            .borrow_mut()
            .retain(|k, _| shown.contains(file_id_of_picture_key(k)));
        self.dark_backdrops
            .borrow_mut()
            .retain(|k, _| shown.contains(k.as_str()));
    }

    // --- Undo / Redo --------------------------------------------------------------------------

    fn push(&mut self, op: Op) {
        self.undo.push_back(op);
        if self.undo.len() > MAX_UNDO_STEPS {
            self.undo.pop_front();
        }
        self.redo.clear();
        self.events.push(CanvasEvent::HistoryChanged);
        self.changed();
    }

    fn apply(&mut self, op: &Op, forward: bool) {
        match op {
            Op::Background { before, after } => {
                self.doc.background = if forward { *after } else { *before };
                self.events.push(CanvasEvent::BackgroundChanged);
            }
            Op::Theme { before, after } => {
                let was_dark = self.dark();
                self.doc.theme = if forward { *after } else { *before };
                self.events.push(CanvasEvent::ThemeChanged);
                self.render_maybe_changed(was_dark);
            }
            Op::Paper { before, after } => {
                self.doc.paper = if forward {
                    after.clone()
                } else {
                    before.clone()
                };
                self.sync_paper();
                self.events.push(CanvasEvent::PaperChanged);
                self.events.push(CanvasEvent::RenderChanged);
            }
            Op::Elements(diff) => {
                let s = self.stamp();
                apply_diff(&mut self.doc.strokes, diff, forward, Some(&s));
                self.sync_prepared();
                self.prune_selection();
            }
        }
        self.invalidate_cache();
    }

    pub fn undo(&mut self) {
        if self.undo.is_empty() || self.busy() {
            return;
        }
        if let Some(op) = self.undo.pop_back() {
            self.apply(&op, false);
            self.redo.push(op);
            self.events.push(CanvasEvent::HistoryChanged);
            self.changed();
        }
    }

    pub fn redo(&mut self) {
        if self.redo.is_empty() || self.busy() {
            return;
        }
        if let Some(op) = self.redo.pop() {
            self.apply(&op, true);
            self.undo.push_back(op);
            self.events.push(CanvasEvent::HistoryChanged);
            self.changed();
        }
    }

    // --- The view -----------------------------------------------------------------------------

    pub fn scene_to_item(&self) -> Affine2D {
        let mut t = Affine2D::identity();
        t.translate(self.size.width / 2.0, self.size.height / 2.0);
        t.scale(self.zoom, self.zoom);
        t.translate(-self.center.x, -self.center.y);
        t
    }

    pub fn to_scene(&self, item: Point) -> Point {
        (item - Point::new(self.size.width / 2.0, self.size.height / 2.0)) / self.zoom
            + self.center
    }

    pub fn to_item(&self, scene: Point) -> Point {
        (scene - self.center) * self.zoom
            + Point::new(self.size.width / 2.0, self.size.height / 2.0)
    }

    fn emit_view_changed(&mut self) {
        self.events.push(CanvasEvent::ViewChanged);
        if !self.selected.is_empty() {
            self.events.push(CanvasEvent::SelectionChanged);
        }
    }

    fn place_view(&mut self) {
        if self.view_set || self.size.width <= 0.0 || self.size.height <= 0.0 {
            return;
        }
        let b = self.content_bounds();
        if b.is_null() {
            self.zoom = 1.0;
            self.center = Point::new(self.size.width / 2.0, self.size.height / 2.0);
        } else {
            self.zoom = qclamp(
                qmin(
                    1.0,
                    (self.size.width - 2.0 * VIEW_MARGIN) / qmax(1.0, b.w),
                ),
                MIN_ZOOM,
                MAX_ZOOM,
            );
            self.center = b.top_left()
                + (Point::new(self.size.width / 2.0, self.size.height / 2.0)
                    - Point::new(VIEW_MARGIN, VIEW_MARGIN))
                    / self.zoom;
        }
        self.view_set = true;
        self.invalidate_cache();
        self.emit_view_changed();
    }

    pub fn fit_all(&mut self) {
        let b = self.content_bounds();
        if b.is_null() || self.size.width <= 0.0 || self.size.height <= 0.0 {
            self.zoom = 1.0;
            self.center = Point::new(self.size.width / 2.0, self.size.height / 2.0);
        } else {
            let z = qmin(
                qmin(
                    (self.size.width - 2.0 * VIEW_MARGIN) / qmax(1.0, b.w),
                    (self.size.height - 2.0 * VIEW_MARGIN) / qmax(1.0, b.h),
                ),
                1.0,
            );
            self.zoom = qclamp(z, MIN_ZOOM, MAX_ZOOM);
            self.center = if self.interactive {
                Point::new(
                    b.center().x,
                    b.top() - VIEW_MARGIN / self.zoom + self.size.height / (2.0 * self.zoom),
                )
            } else {
                b.center()
            };
        }
        self.view_moved(false);
    }

    pub fn zoom_by(&mut self, factor: f64, anchor: Option<Point>) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let anchor = anchor
            .filter(|p| p.x >= 0.0 && p.y >= 0.0)
            .unwrap_or_else(|| Point::new(self.size.width / 2.0, self.size.height / 2.0));
        let scene = self.to_scene(anchor);
        self.zoom = qclamp(self.zoom * factor, MIN_ZOOM, MAX_ZOOM);
        self.center = scene
            - (anchor - Point::new(self.size.width / 2.0, self.size.height / 2.0)) / self.zoom;
        self.view_moved(true);
    }

    pub fn pan_by(&mut self, dx: f64, dy: f64) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        self.center = self.center - Point::new(dx, dy) / self.zoom;
        self.view_moved(true);
    }

    pub(super) fn view_moved(&mut self, by_user: bool) {
        self.center = Point::new(
            qclamp(self.center.x, -COORDINATE_LIMIT, COORDINATE_LIMIT),
            qclamp(self.center.y, -COORDINATE_LIMIT, COORDINATE_LIMIT),
        );
        self.view_set = true;
        if self.gesture == Gesture::Draw {
            self.update_live();
        }
        self.request_full_repaint();
        self.emit_view_changed();
        if by_user {
            self.events.push(CanvasEvent::UserMovedView);
        }
    }

    pub(super) fn end_view_gesture(&mut self) {
        if self.gesture == Gesture::Pan || self.gesture == Gesture::Pinch {
            return;
        }
        self.interacting_view = false;
        self.request_full_repaint();
    }

    // --- Rendering / Snapshot preparation -----------------------------------------------------

    pub(super) fn request_full_repaint(&mut self) {
        self.needs_repaint = true;
        self.dirty_rect = None;
    }

    fn request_dirty_repaint(&mut self, rect: Rect) {
        self.needs_repaint = true;
        if let Some(existing) = &mut self.dirty_rect {
            existing.unite(&rect);
        } else {
            self.dirty_rect = Some(rect);
        }
    }

    pub(super) fn invalidate_cache(&mut self) {
        self.cache_valid = false;
        self.appended_cache_indices.clear();
        if self.layer_elsewhere {
            self.events.push(CanvasEvent::LayerChanged);
        }
        self.request_full_repaint();
    }

    pub fn hidden_keys(&self) -> HashSet<String> {
        let mut hidden = self.erasing.clone();
        if matches!(
            self.gesture,
            Gesture::Move | Gesture::Resize | Gesture::Rotate
        ) {
            hidden.extend(self.selected.iter().cloned());
        }
        if !self.text_edit_key.is_empty() {
            hidden.insert(self.text_edit_key.clone());
        }
        hidden
    }

    fn update_live(&mut self) {
        let before = self.live_dirty;
        if self.live.points.is_empty() {
            self.live_path.clear();
            self.live_dirty = Rect::default();
        } else {
            let opts = outline_options(self.live.width, self.live.simulate_pressure, false);
            let t = self.scene_to_item();
            let outline: Vec<Point> = stroke_outline(&self.live.points, &opts)
                .into_iter()
                .map(|(x, y)| t.map_point(Point::new(x, y)))
                .collect();
            self.live_path = outline_path(&outline);
            self.live_dirty = path_bounds(&self.live_path);
        }
        let dirty = if before.is_null() {
            self.live_dirty
        } else if self.live_dirty.is_null() {
            before
        } else {
            before.united(&self.live_dirty)
        };
        if !dirty.is_null() {
            self.request_dirty_repaint(dirty.adjusted(-3.0, -3.0, 3.0, 3.0));
        }
    }

    /// Computes the cached layer render plan (paper + visible unhidden elements) and marks the
    /// cache valid for the current view (`renderCache`).
    pub fn render_cache_plan(&mut self, dpr: f64) -> CacheRenderPlan {
        self.cache_zoom = self.zoom;
        self.cache_center = self.center;
        self.cache_size = self.size;
        self.cache_valid = true;
        self.appended_cache_indices.clear();

        let shown_dark = self.dark();
        let scene_to_item = self.scene_to_item();
        let paper = paper_plan(&self.doc, shown_dark, &scene_to_item, self.size, dpr);
        let visible = Rect::from_points(
            self.to_scene(Point::new(0.0, 0.0)),
            self.to_scene(Point::new(self.size.width, self.size.height)),
        );
        let hidden = self.hidden_keys();
        let backdrop = backdrop_index(&self.doc);
        let metrics = self.text_metrics();
        let mut elements = Vec::new();
        for (i, prepared) in self.prepared.iter().enumerate() {
            if !prepared.bounds.intersects(&visible)
                || (!hidden.is_empty() && hidden.contains(&prepared.key))
            {
                continue;
            }
            let stroke = &self.doc.strokes[i];
            let is_backdrop = Some(i) == backdrop;
            let has_picture = if stroke.r#type == ElementType::Image {
                !self
                    .picture(&stroke.file_id, is_backdrop && shown_dark)
                    .is_null()
            } else {
                false
            };
            let commands = element_draw_commands(
                stroke,
                prepared,
                shown_dark,
                has_picture,
                is_backdrop,
                &metrics,
            );
            elements.push(CachedElementCommands {
                index: i,
                key: prepared.key.clone(),
                commands,
            });
        }
        CacheRenderPlan {
            size: self.size,
            dpr,
            paper,
            scene_to_item,
            visible,
            elements,
        }
    }

    /// Takes a consistent frame snapshot (`prepareSnapshot`). When the cached view is stale and
    /// not interacting or delegated (`layer_elsewhere`), `cache_plan` is populated.
    pub fn prepare_snapshot(&mut self, dpr: f64) -> CanvasSnapshot {
        let current = self.cache_valid
            && fuzzy_compare(self.cache_zoom, self.zoom)
            && self.cache_center == self.center
            && self.cache_size == self.size;
        let cache_plan = if !current && !self.interacting_view && !self.layer_elsewhere {
            Some(self.render_cache_plan(dpr))
        } else {
            None
        };
        let cache_current = self.cache_valid
            && fuzzy_compare(self.cache_zoom, self.zoom)
            && self.cache_center == self.center;
        let mut cache_to_item = Affine2D::identity();
        if !cache_current && self.cache_zoom > 0.0 {
            cache_to_item.translate(self.size.width / 2.0, self.size.height / 2.0);
            cache_to_item.scale(self.zoom, self.zoom);
            cache_to_item.translate(
                self.cache_center.x - self.center.x,
                self.cache_center.y - self.center.y,
            );
            cache_to_item.scale(1.0 / self.cache_zoom, 1.0 / self.cache_zoom);
            cache_to_item.translate(-self.cache_size.width / 2.0, -self.cache_size.height / 2.0);
        }
        let dark = self.dark();
        let live_color = Color::from_ink(&display_ink(
            &self.live.color,
            self.live.opacity,
            self.live.tool,
            dark,
        ));
        let eraser = if self.gesture == Gesture::Erase {
            Some(self.last_item_pos)
        } else if self.tool == "eraser" && self.gesture == Gesture::None {
            self.hover
        } else {
            None
        };
        let mut overlay = self.scene_to_item();
        let mut overlay_elements = Vec::new();
        let metrics = self.text_metrics();
        if matches!(
            self.gesture,
            Gesture::Move | Gesture::Resize | Gesture::Rotate
        ) {
            if self.gesture == Gesture::Move {
                let mut moved = Affine2D::identity();
                moved.translate(self.move_delta.x, self.move_delta.y);
                overlay = overlay * moved;
            } else {
                overlay = self.gesture_transform * overlay;
            }
            for (i, stroke) in self.doc.strokes.iter().enumerate() {
                if self.selected.contains(&self.prepared[i].key) {
                    let has_picture = stroke.r#type == ElementType::Image
                        && !self.picture(&stroke.file_id, false).is_null();
                    let commands = element_draw_commands(
                        stroke,
                        &self.prepared[i],
                        dark,
                        has_picture,
                        false,
                        &metrics,
                    );
                    overlay_elements.push(OverlayElement {
                        element: stroke.clone(),
                        prepared: self.prepared[i].clone(),
                        commands,
                    });
                }
            }
        } else if self.gesture == Gesture::Shape && self.live_shape_shown {
            let prep = prepare(&self.live_shape, MAX_HATCH_LINES);
            let commands = element_draw_commands(
                &self.live_shape,
                &prep,
                dark,
                false,
                false,
                &metrics,
            );
            overlay_elements.push(OverlayElement {
                element: self.live_shape.clone(),
                prepared: prep,
                commands,
            });
        }

        let lasso = if self.gesture == Gesture::Lasso {
            self.lasso.clone()
        } else {
            Vec::new()
        };
        let mut selected_rects = Vec::new();
        let mut frame_poly = Vec::new();
        let mut handles = Vec::new();
        let mut rotate_handle = None;
        let mut rotate_anchor = None;
        if !self.selected.is_empty() && self.gesture != Gesture::Lasso {
            if !matches!(self.gesture, Gesture::Resize | Gesture::Rotate) {
                for p in &self.prepared {
                    if self.selected.contains(&p.key) && p.key != self.text_edit_key {
                        selected_rects.push(overlay.map_rect(&p.bounds));
                    }
                }
            }
            let frame = if matches!(self.gesture, Gesture::Resize | Gesture::Rotate) {
                self.transform_frame
            } else {
                self.selection_frame()
            };
            if frame.valid {
                frame_poly = overlay.map_polygon(&self.frame_corners(&frame));
                if self.gesture == Gesture::None && !self.text_editing && self.editable {
                    for (_, at) in self.frame_handles(&frame) {
                        handles.push(at);
                    }
                    if let Some(at) = self.rotate_handle_pos(&frame) {
                        rotate_handle = Some(at);
                        let top = (frame_poly[0] + frame_poly[1]) / 2.0;
                        let bottom = (frame_poly[2] + frame_poly[3]) / 2.0;
                        let d_top = (top.x - at.x).hypot(top.y - at.y);
                        let d_bottom = (bottom.x - at.x).hypot(bottom.y - at.y);
                        rotate_anchor = Some(if d_top <= d_bottom { top } else { bottom });
                    }
                }
            }
        }

        CanvasSnapshot {
            layer_elsewhere: self.layer_elsewhere,
            cache_current,
            cache_to_item,
            cache_plan,
            paper: self.paper_color(),
            dark,
            paper_is_dark: self.paper_is_dark(),
            live: self.live_path.clone(),
            live_color,
            eraser,
            eraser_radius: if eraser.is_some() { ERASER_RADIUS } else { 0.0 },
            overlay,
            overlay_elements,
            lasso,
            frame: frame_poly,
            handles,
            rotate_handle,
            rotate_anchor,
            selected: selected_rects,
            selection_color: self.selection_color,
        }
    }

    // --- Input --------------------------------------------------------------------------------

    fn note_stylus(&mut self) {
        if self.stylus_seen {
            return;
        }
        self.stylus_seen = true;
        self.events.push(CanvasEvent::StylusSeenChanged);
    }

    pub(super) fn set_gesture(&mut self, g: Gesture) {
        let was_busy = self.busy();
        self.gesture = g;
        if g == Gesture::Pan || g == Gesture::Pinch {
            self.interacting_view = true;
        }
        if self.busy() != was_busy {
            self.events.push(CanvasEvent::BusyChanged);
        }
    }

    /// Handles a stylus/tablet event (`handleTablet`). Returns `true` when the canvas consumed it.
    pub fn handle_tablet(&mut self, event: &TabletEvent) -> bool {
        if !self.interactive {
            return false;
        }
        let pos = event.item_pos;
        let eraser = event.pointer_type.is_eraser() || event.buttons.has_eraser_button();
        let p = Pointer {
            stylus: true,
            eraser,
            touch: false,
            pressure: qclamp(event.pressure, 0.0, 1.0),
            modifiers: event.modifiers,
        };
        match event.kind {
            TabletEventKind::Press => {
                if self.tablet_gesture {
                    self.last_tablet_time = event.timestamp_ms;
                    self.last_tablet_global = event.global_pos;
                    return true;
                }
                if !event.on_top {
                    return false;
                }
                if self.gesture != Gesture::None {
                    if !self.touch_gesture {
                        return false;
                    }
                    self.yield_touch_to_pen();
                }
                self.last_tablet_time = event.timestamp_ms;
                self.last_tablet_global = event.global_pos;
                self.note_stylus();
                if self.text_editing {
                    self.events.push(CanvasEvent::TextCommitRequested);
                    return true;
                }
                self.tablet_gesture = true;
                self.hover = None;
                if self.pan_mode || !self.editable {
                    self.begin_pan(pos);
                } else {
                    self.begin_tool_gesture(pos, p);
                }
                true
            }
            TabletEventKind::Move => {
                if !self.tablet_gesture {
                    if self.tool == "eraser" || eraser {
                        self.hover = event.inside_item.then_some(pos);
                        self.request_full_repaint();
                    }
                    return false;
                }
                self.last_tablet_time = event.timestamp_ms;
                self.last_tablet_global = event.global_pos;
                self.move_tool_gesture(pos, p);
                true
            }
            TabletEventKind::Release => {
                if !self.tablet_gesture {
                    return false;
                }
                self.last_tablet_time = event.timestamp_ms;
                self.last_tablet_global = event.global_pos;
                if !event.buttons.is_empty() {
                    return true;
                }
                self.tablet_gesture = false;
                if self.gesture == Gesture::Draw
                    && let Some(last) = self.live.points.last()
                {
                    let mut up = p;
                    up.pressure = last.pressure;
                    self.end_tool_gesture(pos, up);
                    return true;
                }
                self.end_tool_gesture(pos, p);
                true
            }
        }
    }

    fn from_tablet(&self, event: &MouseEvent) -> bool {
        if self.tablet_gesture {
            return true;
        }
        let dt = event.timestamp_ms.abs_diff(self.last_tablet_time);
        let delta = event.global_pos - self.last_tablet_global;
        dt <= 500 && delta.x.abs() + delta.y.abs() < 12.0
    }

    fn pointer_of_mouse(event: &MouseEvent) -> Pointer {
        let stylus = matches!(event.device, PointerDevice::Stylus | PointerDevice::Airbrush);
        Pointer {
            stylus,
            eraser: event.pointer_type.is_eraser(),
            touch: event.device == PointerDevice::TouchScreen,
            pressure: 0.5,
            modifiers: event.modifiers,
        }
    }

    /// Handles a mouse press (`mousePressEvent`). Returns `true` when accepted.
    pub fn mouse_press(&mut self, event: &MouseEvent) -> bool {
        if !self.interactive {
            return false;
        }
        if self.gesture != Gesture::None || self.ignore_mouse {
            return true;
        }
        if self.from_tablet(event) {
            self.ignore_mouse = true;
            return true;
        }
        let p = Self::pointer_of_mouse(event);
        if p.stylus {
            self.note_stylus();
        }
        let pos = event.item_pos;
        if self.text_editing && event.button == MouseButton::Left {
            self.events.push(CanvasEvent::TextCommitRequested);
            return true;
        }
        if event.button == MouseButton::Middle
            || (event.button == MouseButton::Right && !p.stylus)
            || (event.button == MouseButton::Left && (self.pan_mode || !self.editable))
        {
            self.begin_pan(pos);
        } else if event.button == MouseButton::Right {
            self.begin_erase(pos);
        } else if event.button == MouseButton::Left {
            self.begin_tool_gesture(pos, p);
        } else {
            return false;
        }
        true
    }

    /// Handles a mouse move (`mouseMoveEvent`). Returns `true` when accepted.
    pub fn mouse_move(&mut self, event: &MouseEvent) -> bool {
        if !self.interactive {
            return false;
        }
        if self.ignore_mouse || self.tablet_gesture {
            return true;
        }
        self.move_tool_gesture(event.item_pos, Self::pointer_of_mouse(event));
        true
    }

    /// Handles a mouse release (`mouseReleaseEvent`). Returns `true` when accepted.
    pub fn mouse_release(&mut self, event: &MouseEvent) -> bool {
        if !self.interactive {
            return false;
        }
        if self.ignore_mouse || self.tablet_gesture {
            if event.buttons.is_empty() {
                self.ignore_mouse = false;
            }
            return true;
        }
        if !event.buttons.is_empty() && self.gesture != Gesture::None {
            return true;
        }
        self.end_tool_gesture(event.item_pos, Self::pointer_of_mouse(event));
        true
    }

    pub fn mouse_ungrab(&mut self) {
        self.ignore_mouse = false;
        if self.tablet_gesture {
            return;
        }
        match self.gesture {
            Gesture::Draw => self.finish_stroke(),
            Gesture::Erase => self.finish_erase(),
            Gesture::Pan | Gesture::Pinch => {
                self.set_gesture(Gesture::None);
                self.end_view_gesture();
            }
            Gesture::Lasso
            | Gesture::Move
            | Gesture::Resize
            | Gesture::Rotate
            | Gesture::Shape
            | Gesture::Tap => self.cancel_tool_gesture(),
            Gesture::None => {}
        }
    }

    pub fn hover_move(&mut self, item_pos: Point) {
        if !self.interactive {
            return;
        }
        self.pointer = Some(item_pos);
        if self.tool == "eraser" {
            self.hover = Some(item_pos);
            self.request_full_repaint();
        } else if self.tool == "select" {
            self.update_select_cursor(item_pos);
        }
    }

    pub fn hover_leave(&mut self) {
        self.pointer = None;
        if self.hover.is_some() {
            self.hover = None;
            self.request_full_repaint();
        }
    }

    /// Handles a wheel scroll or Ctrl+wheel zoom (`wheelEvent`). Returns `true` when accepted.
    pub fn wheel(&mut self, event: &WheelEvent) -> bool {
        if !self.interactive {
            return false;
        }
        self.interacting_view = true;
        self.settle_timer_active = true;
        if event.modifiers.ctrl {
            let steps = if event.angle_delta.y != 0.0 {
                event.angle_delta.y
            } else {
                event.pixel_delta.y * 4.0
            };
            self.zoom_by(1.0015_f64.powf(steps), Some(event.item_pos));
        } else {
            let mut delta = if event.pixel_delta.x != 0.0 || event.pixel_delta.y != 0.0 {
                event.pixel_delta
            } else {
                event.angle_delta / 120.0 * 48.0
            };
            if event.modifiers.shift && fuzzy_compare(delta.x, 0.0) {
                delta = Point::new(delta.y, 0.0);
            }
            self.pan_by(delta.x, delta.y);
        }
        true
    }

    /// Handles a touchpad pinch zoom gesture (`QEvent::NativeGesture`).
    pub fn native_zoom(&mut self, event: &NativeZoomEvent) -> bool {
        if !self.interactive {
            return false;
        }
        self.interacting_view = true;
        self.settle_timer_active = true;
        self.zoom_by(1.0 + event.value, Some(event.item_pos));
        true
    }

    fn live_elapsed_ms(&self) -> u64 {
        self.host
            .monotonic_ms()
            .saturating_sub(self.live_clock_start_ms)
    }

    fn yield_touch_to_pen(&mut self) {
        match self.gesture {
            Gesture::Draw => {
                if self.live_elapsed_ms() < PALM_STROKE_CANCEL_MS
                    || self.live.points.len() < PALM_STROKE_MIN_POINTS
                {
                    self.cancel_stroke();
                } else {
                    self.finish_stroke();
                }
            }
            Gesture::Erase => self.finish_erase(),
            Gesture::Pan | Gesture::Pinch => {
                self.set_gesture(Gesture::None);
                self.end_view_gesture();
            }
            Gesture::Lasso
            | Gesture::Move
            | Gesture::Resize
            | Gesture::Rotate
            | Gesture::Shape
            | Gesture::Tap => self.cancel_tool_gesture(),
            Gesture::None => {}
        }
        self.touch_gesture = false;
        self.touch_draw_id = None;
        self.ignore_touch = true;
    }

    /// Handles a touch event (`touchEvent`). Returns `true` when accepted.
    pub fn touch(&mut self, event: &TouchEvent) -> bool {
        if !self.interactive {
            return false;
        }
        if event.cancelled {
            self.touch_ungrab();
            return true;
        }
        let down: Vec<&TouchPoint> = event
            .points
            .iter()
            .filter(|p| p.state != TouchPointState::Released)
            .collect();
        if self.tablet_gesture || self.ignore_touch {
            self.ignore_touch = !down.is_empty();
            return true;
        }
        if self.gesture != Gesture::None && !self.touch_gesture {
            return true;
        }
        self.touch_gesture = !down.is_empty();
        if down.len() >= 2 {
            if self.gesture == Gesture::Draw {
                if self.live_elapsed_ms() < PALM_STROKE_CANCEL_MS
                    || self.live.points.len() < PALM_STROKE_MIN_POINTS
                {
                    self.cancel_stroke();
                } else {
                    self.finish_stroke();
                }
            } else if self.gesture == Gesture::Erase {
                self.finish_erase();
            } else if !matches!(self.gesture, Gesture::Pinch | Gesture::Pan | Gesture::None) {
                self.cancel_tool_gesture();
            }
            let a = down[0].item_pos;
            let b = down[1].item_pos;
            let mid = (a + b) / 2.0;
            let distance = qmax(1.0, (a.x - b.x).hypot(a.y - b.y));
            if self.gesture != Gesture::Pinch {
                self.set_gesture(Gesture::Pinch);
                self.pinch_distance = distance;
                self.pinch_zoom = self.zoom;
                self.pinch_scene = self.to_scene(mid);
            } else {
                self.zoom = qclamp(
                    self.pinch_zoom * distance / self.pinch_distance,
                    MIN_ZOOM,
                    MAX_ZOOM,
                );
                self.center = self.pinch_scene
                    - (mid - Point::new(self.size.width / 2.0, self.size.height / 2.0))
                        / self.zoom;
                self.view_moved(true);
            }
        } else if down.len() == 1 {
            let pt = down[0];
            let tp = Pointer::touch_with(event.modifiers);
            match self.gesture {
                Gesture::Pinch => self.begin_pan(pt.item_pos),
                Gesture::None => {
                    if self.text_editing {
                        self.events.push(CanvasEvent::TextCommitRequested);
                        self.ignore_touch = true;
                    } else if self.finger_draws && !self.pan_mode && self.editable {
                        self.touch_draw_id = Some(pt.id);
                        self.begin_tool_gesture(pt.item_pos, tp);
                    } else {
                        self.begin_pan(pt.item_pos);
                    }
                }
                Gesture::Pan => self.pan_to(pt.item_pos),
                _ => {
                    if self.touch_draw_id == Some(pt.id) || self.gesture == Gesture::Erase {
                        self.move_tool_gesture(pt.item_pos, tp);
                    }
                }
            }
        } else {
            let pos = event
                .points
                .first()
                .map_or(self.last_item_pos, |p| p.item_pos);
            self.end_tool_gesture(pos, Pointer::touch_with(event.modifiers));
            self.touch_draw_id = None;
        }
        true
    }

    pub fn touch_ungrab(&mut self) {
        if self.touch_gesture {
            self.mouse_ungrab();
        }
        self.touch_gesture = false;
        self.ignore_touch = false;
        self.touch_draw_id = None;
    }

    // --- Freehand, erase and pan gestures -----------------------------------------------------

    pub(super) fn begin_stroke(&mut self, item_pos: Point, p: Pointer) {
        if !self.editable {
            return;
        }
        let highlighter = self.tool == "highlighter";
        self.live = Element {
            tool: if highlighter {
                Tool::Highlighter
            } else {
                Tool::Pen
            },
            color: self.color.hex_rgb(),
            width: self.pen_width,
            opacity: if highlighter { HIGHLIGHTER_OPACITY } else { 100 },
            simulate_pressure: !highlighter && !p.stylus,
            ..Element::default()
        };
        self.live_stylus = p.stylus;
        self.live_min_pressure = 1.0;
        self.live_max_pressure = 0.0;
        self.live_clock_start_ms = self.host.monotonic_ms();
        self.set_gesture(Gesture::Draw);
        self.last_item_pos = item_pos;
        self.extend_stroke(item_pos, p);
    }

    pub(super) fn extend_stroke(&mut self, item_pos: Point, p: Pointer) {
        if self.gesture != Gesture::Draw {
            return;
        }
        let at = self.to_scene(item_pos);
        let scene = Point::new(
            qclamp(at.x, -COORDINATE_LIMIT, COORDINATE_LIMIT),
            qclamp(at.y, -COORDINATE_LIMIT, COORDINATE_LIMIT),
        );
        let pressure = if self.live.tool == Tool::Highlighter || !self.live_stylus {
            0.5
        } else {
            p.pressure
        };
        if let Some(last) = self.live.points.last()
            && (scene.x - last.x).hypot(scene.y - last.y) * self.zoom < 0.75
        {
            return;
        }
        if self.live_stylus {
            self.live_min_pressure = qmin(self.live_min_pressure, pressure);
            self.live_max_pressure = qmax(self.live_max_pressure, pressure);
        }
        self.live.points.push(StrokePoint {
            x: scene.x,
            y: scene.y,
            pressure,
        });
        self.last_item_pos = item_pos;
        self.update_live();
    }

    pub(super) fn finish_stroke(&mut self) {
        if self.gesture != Gesture::Draw {
            return;
        }
        let mut s = std::mem::take(&mut self.live);
        self.set_gesture(Gesture::None);
        self.update_live();
        if s.points.is_empty() {
            return;
        }
        if s.tool == Tool::Pen
            && self.live_stylus
            && self.live_max_pressure - self.live_min_pressure < 0.02
        {
            s.simulate_pressure = true;
        }
        if s.simulate_pressure {
            for pt in &mut s.points {
                pt.pressure = 0.5;
            }
        }
        normalize_stroke(&mut s);
        let stamp = self.stamp();
        s.id = stamp
            .new_id
            .as_ref()
            .map_or_else(new_element_id, |f| f());
        let nonce = || {
            let r = stamp.random.as_ref().map_or(1, |f| f());
            (r % 2_147_483_647).max(1) as i32
        };
        s.seed = nonce();
        s.version_nonce = nonce();
        s.version = 1;
        s.updated = stamp.now;

        let index = self.doc.strokes.len();
        let mut diff = ElementDiff::default();
        diff.added.push((index, s.clone()));
        self.prepared.push(prepare(&s, MAX_HATCH_LINES));
        self.doc.strokes.push(s);
        if self.layer_elsewhere
            || !self.cache_valid
            || !fuzzy_compare(self.cache_zoom, self.zoom)
            || self.cache_center != self.center
        {
            self.invalidate_cache();
        } else {
            self.appended_cache_indices.push(index);
            self.request_full_repaint();
        }
        self.push(Op::Elements(diff));
    }

    pub(super) fn cancel_stroke(&mut self) {
        if self.gesture != Gesture::Draw {
            return;
        }
        self.live = Element::default();
        self.set_gesture(Gesture::None);
        self.update_live();
    }

    pub(super) fn begin_erase(&mut self, item_pos: Point) {
        if !self.editable {
            return;
        }
        self.erasing.clear();
        self.set_gesture(Gesture::Erase);
        self.last_item_pos = item_pos;
        self.erase_to(item_pos);
    }

    pub(super) fn erase_to(&mut self, item_pos: Point) {
        if self.gesture != Gesture::Erase {
            return;
        }
        let a = self.to_scene(self.last_item_pos);
        let b = self.to_scene(item_pos);
        let r = ERASER_RADIUS / self.zoom;
        let sweep = Rect::from_points(a, b)
            .normalized()
            .adjusted(-r, -r, r, r);
        let mut erased = false;
        let n = self.prepared.len();
        for i in 0..n {
            let key = self.prepared[i].key.clone();
            if self.erasing.contains(&key) || !self.prepared[i].bounds.intersects(&sweep) {
                continue;
            }
            let e = &self.doc.strokes[i];
            if !touches_segment(e, a, b, r) || is_locked(&self.doc, e) {
                continue;
            }
            self.erasing.insert(key);
            if !e.id.is_empty() {
                let target_id = e.id.clone();
                for (k, label) in self.doc.strokes.iter().enumerate() {
                    if label.r#type == ElementType::Text && label.container_id == target_id {
                        self.erasing.insert(self.prepared[k].key.clone());
                    }
                }
            }
            erased = true;
        }
        self.last_item_pos = item_pos;
        if erased {
            self.invalidate_cache();
        } else {
            self.request_full_repaint();
        }
    }

    pub(super) fn finish_erase(&mut self) {
        if self.gesture != Gesture::Erase {
            return;
        }
        self.set_gesture(Gesture::None);
        if self.erasing.is_empty() {
            self.request_full_repaint();
            return;
        }
        let keys = std::mem::take(&mut self.erasing);
        let stamp = self.stamp();
        self.edit_elements(|doc| {
            let mut ids = HashSet::new();
            let mut kept = Vec::with_capacity(doc.strokes.len());
            for e in std::mem::take(&mut doc.strokes) {
                let key = if e.id.is_empty() {
                    merge_key(&e)
                } else {
                    e.id.clone()
                };
                let gone = keys.contains(&key);
                if gone && !e.id.is_empty() {
                    ids.insert(e.id.clone());
                }
                if !gone || !e.id.is_empty() {
                    kept.push(e);
                }
            }
            doc.strokes = kept;
            delete_elements(doc, &ids, &stamp);
        });
        self.invalidate_cache();
    }

    pub(super) fn begin_pan(&mut self, item_pos: Point) {
        self.set_gesture(Gesture::Pan);
        self.pan_start = item_pos;
        self.pan_center = self.center;
        self.last_item_pos = item_pos;
    }

    pub(super) fn pan_to(&mut self, item_pos: Point) {
        if self.gesture != Gesture::Pan {
            return;
        }
        self.center = self.pan_center - (item_pos - self.pan_start) / self.zoom;
        self.last_item_pos = item_pos;
        self.view_moved(true);
    }

    pub(super) fn stamp(&self) -> EditStamp {
        self.host.edit_stamp()
    }

    pub(super) fn text_metrics(&self) -> TextMetrics {
        self.host.text_metrics()
    }

    pub(super) fn edit_elements(&mut self, edit: impl FnOnce(&mut Drawing)) -> bool {
        self.edit_elements_with_prepared(|doc, _| edit(doc))
    }

    pub(super) fn edit_elements_with_prepared(
        &mut self,
        edit: impl FnOnce(&mut Drawing, &mut Vec<Prepared>),
    ) -> bool {
        if !self.editable {
            return false;
        }
        let before = self.doc.strokes.clone();
        edit(&mut self.doc, &mut self.prepared);
        let diff = diff_elements(&before, &self.doc.strokes);
        if diff.is_empty() {
            self.doc.strokes = before;
            return false;
        }
        self.sync_prepared();
        self.prune_selection();
        self.invalidate_cache();
        self.push(Op::Elements(diff));
        true
    }
}
