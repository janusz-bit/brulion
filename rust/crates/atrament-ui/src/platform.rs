//! The platform interface (`ui/platform.h`, docs/ATRAMENT.md "Architecture"): what Atrament needs
//! from the system — windows that take a frame, a main-thread queue, timers, the clipboard,
//! cursors, the window's appearance and safe area, the share sheet.
//!
//! Where the C++ platform calls back into the app through closures (`PlatformWindow::Callbacks`,
//! tasks as `std::function`), a Rust host drives the `App` instead: it owns it and calls
//! `App::draw_window`, `App::dispatch_input`, `App::run_task` … from its event loop. The platform
//! keeps only ids of what the app asked for: a task posted is a `TaskId` the host hands back to
//! `App::run_task` when it is due. Implemented by the test platform (testplatform.rs) and the
//! winit host (examples, the next wave's crates).

use std::time::Duration;

use atrament_base::{Edges, Point, Rect, Size, TextRange};
use atrament_scene::{Atlas, Scene};

use crate::accessibility::{AccessibilityEvent, AccessibilityTree};
use crate::app::App;
use crate::window::Window;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CursorStyle {
    #[default]
    Arrow,
    IBeam,
    PointingHand,
    Crosshair,
    OpenHand,
    ClosedHand,
    ResizeLeftRight,
    ResizeUpDown,
    ResizeColumn,
    ResizeRow,
    NotAllowed,
    Wait,
    None,
}

/// A text input's selection (anchor may be after focus), in UTF-8 byte offsets of its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub focus: usize,
}

impl Selection {
    pub fn caret(at: usize) -> Selection {
        Selection {
            anchor: at,
            focus: at,
        }
    }
    pub fn range(&self) -> TextRange {
        TextRange::new(self.anchor.min(self.focus), self.anchor.max(self.focus))
    }
}

/// Hints for a virtual keyboard. Search: a field whose every letter counts as it is typed — no
/// word predictions; its action key says "search".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputPurpose {
    Text,
    Url,
    Email,
    Number,
    Password,
    #[default]
    Multiline,
    Search,
}

/// The text editing interface of a focused element, for the platform's input method (D10): how
/// the candidate window, composition (preedit) and commits reach an editor. Offsets are UTF-8
/// bytes of the element's text (docs/RUST.md R5). Modelled on NSTextInputClient and Android's
/// InputConnection (GPUI's `InputHandler`); winit's `Ime` events map onto it.
pub trait InputHandler {
    fn text_for_range(&mut self, range: TextRange, cx: &mut App) -> String;
    fn text_length(&mut self, cx: &mut App) -> usize;
    /// None when the element has no selection.
    fn selection(&mut self, cx: &mut App) -> Option<Selection>;
    /// The text being composed (shown underlined), if any.
    fn marked_range(&mut self, cx: &mut App) -> Option<TextRange>;
    /// Replaces `range` (none: the marked text, else the selection) with committed text.
    fn replace_text(
        &mut self,
        range: Option<TextRange>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    );
    /// Replaces `range` (as above) with composing text, marked; `selected_within_marked` places
    /// the caret / selection inside it (none: at its end).
    fn replace_and_mark_text(
        &mut self,
        range: Option<TextRange>,
        text: &str,
        selected_within_marked: Option<TextRange>,
        window: &mut Window,
        cx: &mut App,
    );
    fn unmark_text(&mut self, window: &mut Window, cx: &mut App);
    fn set_selection(&mut self, selection: Selection, window: &mut Window, cx: &mut App);
    /// Where a range is on screen (window logical px), for the candidate window.
    fn bounds_for_range(&mut self, range: TextRange, cx: &mut App) -> Option<Rect>;
    /// The offset under a point (window logical px), none outside the text.
    fn offset_for_point(&mut self, point: Point, cx: &mut App) -> Option<usize>;
    /// The element's own rectangle (window logical px).
    fn input_bounds(&mut self, _cx: &mut App) -> Option<Rect> {
        None
    }
    fn purpose(&mut self, _cx: &mut App) -> InputPurpose {
        InputPurpose::Multiline
    }
}

/// How the user set the system to look and move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    pub dark: bool,
    pub reduced_motion: bool,
    pub high_contrast: bool,
    pub text_scale: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            dark: false,
            reduced_motion: false,
            high_contrast: false,
            text_scale: 1.0,
        }
    }
}

/// What may happen to dragged data where it is dropped; a set of them as bits (`DropActions`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DropAction {
    #[default]
    None = 0,
    Copy = 1,
    Move = 2,
    Link = 4,
}

pub type DropActions = u8;

pub fn drop_actions(actions: &[DropAction]) -> DropActions {
    actions.iter().fold(0, |bits, &a| bits | a as u8)
}

/// What a drag offers while it moves over a window: its MIME types and the actions its source
/// allows. The data comes only with the drop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragOffer {
    pub mime_types: Vec<String>,
    pub allowed: DropActions,
}

/// A drag's data at the drop, or what the app drags: texts by MIME type and files as UTF-8 paths.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragData {
    pub texts: Vec<(String, String)>,
    pub files: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TitleButton {
    Minimize,
    Maximize,
    Close,
}

/// A client-side title bar's buttons on each side, as the system lays them out.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleBarButtons {
    pub leading: Vec<TitleButton>,
    pub trailing: Vec<TitleButton>,
}

impl Default for TitleBarButtons {
    fn default() -> Self {
        TitleBarButtons {
            leading: Vec::new(),
            trailing: vec![
                TitleButton::Minimize,
                TitleButton::Maximize,
                TitleButton::Close,
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Decorations {
    #[default]
    Server,
    Client,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// A window of the platform's: the app's `Window` owns it and tells it what to show.
pub trait PlatformWindow {
    /// Logical px.
    fn content_size(&self) -> Size;
    /// Device px per logical px.
    fn scale_factor(&self) -> f32;
    fn is_active(&self) -> bool {
        true
    }
    /// Asks for one frame: the host calls `App::draw_window` at its next vertical blank.
    fn request_frame(&mut self);
    /// A frame of an animation in progress (a fling): at the display's next refresh.
    fn request_animation_frame(&mut self) {
        self.request_frame();
    }
    /// Shows a frame. A GPU renderer mirrors the atlas's pages as textures and marks them clean.
    fn present(&mut self, scene: &Scene, atlas: &mut Atlas);
    /// Whether present() draws only `scene.damage()`: the window works it out only then.
    fn uses_damage(&self) -> bool {
        false
    }
    fn set_cursor(&mut self, _cursor: CursorStyle) {}
    fn set_title(&mut self, _title: &str) {}
    fn appearance(&self) -> Appearance {
        Appearance::default()
    }
    /// What of the window the system's bars and cut-outs cover (logical px from each edge).
    fn safe_area(&self) -> Edges {
        Edges::default()
    }
    fn decorations(&self) -> Decorations {
        Decorations::Server
    }
    fn start_move(&mut self) {}
    fn start_resize(&mut self, _edge: ResizeEdge) {}
    fn minimize(&mut self) {}
    fn set_maximized(&mut self, _on: bool) {}
    fn is_maximized(&self) -> bool {
        false
    }
    fn title_bar_buttons(&self) -> TitleBarButtons {
        TitleBarButtons::default()
    }
    /// Starts a drag of `data` during the press being handled; false: none started.
    fn start_drag(&mut self, _data: &DragData, _allowed: DropActions) -> bool {
        false
    }
    /// The focused element's text input state changed: the input method should ask again.
    fn input_state_changed(&mut self) {}
    /// The frame just presented changed the window's accessibility tree (only while
    /// accessibility is enabled).
    fn accessibility_changed(&mut self, _events: &[AccessibilityEvent], _tree: &AccessibilityTree) {
    }
}

/// How fast a fling may be (logical px/s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlingLimits {
    pub min_velocity: f32,
    pub max_velocity: f32,
}

impl Default for FlingLimits {
    fn default() -> Self {
        FlingLimits {
            min_velocity: 50.0,
            max_velocity: 8000.0,
        }
    }
}

/// What the system's share sheet sends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShareRequest {
    pub title: String,
    pub text: String,
    pub files: Vec<String>,
    pub mime_type: String,
}

/// A task the app asked the platform to run: the host calls `App::run_task(id)` when it is due.
pub type TaskId = u64;

/// The system around the app. Methods take `&self`: the app shares the platform with its host
/// (`Rc<dyn Platform>`), an implementation keeps its state in cells.
pub trait Platform {
    /// Runs task `id` soon on the main thread (never inside the call): the host calls
    /// `App::run_task(id)`.
    fn post(&self, id: TaskId);
    /// The same after `delay`.
    fn post_delayed(&self, delay: Duration, id: TaskId);
    fn cancel(&self, id: TaskId);
    /// A monotonic clock (from any origin).
    fn now(&self) -> Duration;
    fn write_clipboard(&self, text: &str);
    fn read_clipboard(&self) -> Option<String>;
    /// The primary selection (X11's PRIMARY, Wayland's primary-selection protocol).
    fn write_primary_selection(&self, _text: &str) {}
    fn read_primary_selection(&self) -> Option<String> {
        None
    }
    fn double_click_interval(&self) -> Duration {
        Duration::from_millis(400)
    }
    /// How far (logical px) a finger moves before its drag scrolls instead of tapping.
    fn touch_slop(&self) -> f32 {
        8.0
    }
    /// A finger held still this long is a long press.
    fn long_press_interval(&self) -> Duration {
        Duration::from_millis(400)
    }
    /// The smallest box a press is taken in (logical px); 0: the drawn box only.
    fn minimum_hit_size(&self) -> f32 {
        0.0
    }
    fn fling_limits(&self) -> FlingLimits {
        FlingLimits::default()
    }
    /// Shows the system's share sheet; false: the platform has none (the caller copies instead).
    fn share(&self, _request: &ShareRequest) -> bool {
        false
    }
    /// Hands `url` to the system's app for it; false: not handed over.
    fn open_url(&self, _url: &str) -> bool {
        false
    }
}
