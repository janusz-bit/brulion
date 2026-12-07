//! The UI-free controller of a terminal pane (`src/app/terminal/terminalview.{h,cpp}`):
//! grid layout and resizing, palette & contrast resolution, keyboard/shortcut/IME/focus/mouse/wheel
//! translation, selection (drag, word, line, wrapped lines, clipboard), Ctrl-hover link detection
//! and activation, scrollback & find bar, synchronized output (`?2026`), cursor blink & accessible
//! text timers, chat block formatting, and [`TerminalPicture`] frame snapshots.
//!
//! Pure QtQuick / QPainter / Atrament painting stays in the host; this controller emits
//! [`ViewEvent`]s (including dirty-row repaint hints) and produces [`TerminalPicture`] snapshots.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use brulion_qt::geom::fuzzy_compare;
use brulion_qurl::Url;
use brulion_term::keys::{key, modifier};
use brulion_term::{
    Cell, CellPos, Line, LinkKind, MouseEvent, MouseEventKind, MouseTracking, TextRange, attr,
    clean_path, encode_focus, encode_key, encode_mouse, encode_text, find_links, find_text,
    link_at, logical_line, mouse_wanted, resolve_path,
};
use brulion_tr::tr;
use brulion_util::unicode::{is_letter_or_number, is_space};

use crate::colors::{
    RgbColor, TerminalCellMetrics, TerminalPicture, current_match_color, default_ansi_colors,
    default_background, default_cursor, default_foreground, default_selection, match_color,
    mix_color, readable_on, resolve_color,
};
use crate::host::{TerminalHost, TerminalPlatform};
use crate::session::{SessionHandle, SessionRevisions, WeakSessionHandle};
use crate::shortcuts::{KeyCombo, SHORTCUT_MODIFIERS, parse_key_combo, qt_key};

/// Cursor blink interval in milliseconds.
pub const BLINK_INTERVAL_MS: u64 = 530;
/// Maximum wait for the end of a synchronized update (`?2026`) before flushing.
pub const SYNC_TIMEOUT_MS: u64 = 150;
/// Throttle interval for updating `accessible_text` when assistive technology is active.
pub const ACCESSIBLE_DELAY_MS: u64 = 300;
/// Debounce interval for re-running find after new terminal output.
pub const FIND_DELAY_MS: u64 = 250;
/// Maximum mouse wheel reports sent to a program per event.
pub const MAX_WHEEL_REPORTS: usize = 10;
/// Maximum matches collected by [`TerminalView::find`].
pub const MAX_MATCHES: usize = 10_000;

/// Mouse buttons recognized by [`TerminalView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Other,
}

impl MouseButton {
    const fn xterm_code(self) -> i32 {
        match self {
            Self::Left => 0,
            Self::Middle => 1,
            Self::Right => 2,
            Self::Other => -1,
        }
    }
}

/// Pointer cursor shape requested by [`TerminalView`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PointerCursor {
    #[default]
    IBeam,
    PointingHand,
}

/// Selection granularity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum SelectionUnit {
    #[default]
    Character,
    Word,
    Line,
}

/// A position in the terminal's text (`line` as `Screen::line_at()` counts: negative = scrollback).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextPos {
    pub line: isize,
    pub column: usize,
}

impl TextPos {
    pub const fn new(line: isize, column: usize) -> Self {
        Self { line, column }
    }
}

/// The link currently hovered while Ctrl/Meta is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverLink {
    pub file: bool,
    pub range: TextRange,
    pub target: String,
    pub line: u32,
    pub column: u32,
}

/// Signals and UI hints emitted by [`TerminalView`], drained via [`TerminalView::take_events`].
#[derive(Debug, Clone, PartialEq)]
pub enum ViewEvent {
    SessionChanged,
    ColorsChanged,
    LayoutChanged,
    ScrollChanged,
    SelectionChanged,
    AccessibleTextChanged,
    ModesChanged,
    LinkActivated(String),
    FileActivated {
        path: String,
        line: u32,
        column: u32,
    },
    ContextMenuRequested {
        x: f64,
        y: f64,
    },
    FindRequested,
    AppShortcutsChanged,
    HoveredLinkChanged,
    FindChanged,
    CursorBlinkChanged,
    PointerCursorChanged(PointerCursor),
    RepaintAll,
    RepaintRows {
        first: usize,
        last: usize,
    },
    RepaintCursor,
}

/// Whether `c` is part of a word for double-click selection (letters, digits, and path/URL chars).
pub fn is_word_char(c: char) -> bool {
    is_letter_or_number(c) || "_-.~/:@%+#&=?$".contains(c)
}

/// Formats `text` as a Markdown fenced `console` block for "Add to chat"
/// (`TerminalView::chatBlock`).
///
/// Trims trailing whitespace on every line, drops leading and trailing blank lines, chooses a
/// backtick fence longer than any run of backticks in the body, abbreviates `home` to `~`, and
/// returns `""` if nothing remains.
pub fn chat_block(title: &str, folder: &str, text: &str, home: &str) -> String {
    let mut lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.trim_end_matches(is_space))
        .collect();
    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        return String::new();
    }
    let body = lines.join("\n");

    let mut longest = 0usize;
    let mut run = 0usize;
    for ch in body.chars() {
        if ch == '`' {
            run += 1;
            if run > longest {
                longest = run;
            }
        } else {
            run = 0;
        }
    }
    let fence = "`".repeat((longest + 1).max(3));

    let where_str = if !home.is_empty()
        && (folder == home
            || folder
                .strip_prefix(home)
                .is_some_and(|rest| rest.starts_with('/')))
    {
        format!("~{}", &folder[home.len()..])
    } else {
        folder.to_owned()
    };

    let heading = if where_str.is_empty() {
        tr!(
            "brulion::terminal::TerminalView",
            "Terminal output (%1):",
            title
        )
    } else {
        tr!(
            "brulion::terminal::TerminalView",
            "Terminal output (%1, in %2):",
            title,
            where_str
        )
    };
    format!("{heading}\n{fence}console\n{body}\n{fence}\n")
}

fn cell_char_at(line: &Line, mut column: usize) -> char {
    if column > 0 && column < line.cells.len() && line.cells[column].is_wide_tail() {
        column -= 1;
    }
    let text = line.cell_text(column);
    text.chars().next().unwrap_or(' ')
}

/// UI-free controller for a single terminal view.
#[derive(Debug)]
pub struct TerminalView {
    host: Rc<dyn TerminalHost>,
    session: Option<WeakSessionHandle>,
    had_session: bool,
    synced_revs: SessionRevisions,
    last_running: bool,

    dark: bool,
    foreground: Option<RgbColor>,
    background: Option<RgbColor>,
    cursor_color: Option<RgbColor>,
    selection_color: Option<RgbColor>,
    ansi_custom: Vec<RgbColor>,
    palette: [RgbColor; 16],
    readable_cache: RefCell<HashMap<u64, RgbColor>>,

    padding: f64,
    metrics: TerminalCellMetrics,
    viewport_width: f64,
    viewport_height: f64,
    columns: usize,
    rows: usize,
    scroll_offset: usize,
    last_history_size: usize,

    // Selection in Screen::line_at() coordinates.
    has_selection: bool,
    selecting: bool,
    sel_anchor: TextPos,
    sel_end: TextPos,
    sel_start: TextPos,
    sel_stop: TextPos,
    sel_unit: SelectionUnit,
    click_count: u8,
    last_click_time: u64,
    last_click_cell: Option<(usize, usize)>,
    reported_button: Option<i32>,
    wheel_pixels: f64,
    wheel_angle: i32,

    // Focus, visibility, cursor blink, IME preedit.
    visible: bool,
    in_window: bool,
    shown: bool,
    focused: bool,
    cursor_blink: bool,
    blink_on: bool,
    blink_due_ms: Option<u64>,
    preedit: String,

    // Synchronized output (?2026) and accessibility.
    sync_due_ms: Option<u64>,
    flushing_sync: bool,
    accessible_due_ms: Option<u64>,
    accessible_text: String,

    // App shortcuts left to the host.
    app_shortcuts: Vec<String>,
    app_keys: Vec<KeyCombo>,

    // Hovered link under Ctrl/Meta.
    hovering: bool,
    hover_point: (f64, f64),
    link: Option<HoverLink>,
    no_link: RefCell<Option<TextRange>>,
    pointer_cursor: PointerCursor,

    // Find bar state.
    find_text: String,
    find_case: bool,
    matches: Vec<TextRange>,
    find_current: Option<usize>,
    find_due_ms: Option<u64>,

    events: Vec<ViewEvent>,
}

impl TerminalView {
    pub fn new(host: Rc<dyn TerminalHost>) -> Self {
        Self {
            host,
            session: None,
            had_session: false,
            synced_revs: SessionRevisions::default(),
            last_running: false,

            dark: true,
            foreground: None,
            background: None,
            cursor_color: None,
            selection_color: None,
            ansi_custom: Vec::new(),
            palette: default_ansi_colors(true),
            readable_cache: RefCell::new(HashMap::new()),

            padding: 4.0,
            metrics: TerminalCellMetrics::default(),
            viewport_width: 0.0,
            viewport_height: 0.0,
            columns: 0,
            rows: 0,
            scroll_offset: 0,
            last_history_size: 0,

            has_selection: false,
            selecting: false,
            sel_anchor: TextPos::default(),
            sel_end: TextPos::default(),
            sel_start: TextPos::default(),
            sel_stop: TextPos::default(),
            sel_unit: SelectionUnit::Character,
            click_count: 0,
            last_click_time: 0,
            last_click_cell: None,
            reported_button: None,
            wheel_pixels: 0.0,
            wheel_angle: 0,

            visible: true,
            in_window: false,
            shown: false,
            focused: false,
            cursor_blink: false,
            blink_on: true,
            blink_due_ms: None,
            preedit: String::new(),

            sync_due_ms: None,
            flushing_sync: false,
            accessible_due_ms: None,
            accessible_text: String::new(),

            app_shortcuts: Vec::new(),
            app_keys: Vec::new(),

            hovering: false,
            hover_point: (0.0, 0.0),
            link: None,
            no_link: RefCell::new(None),
            pointer_cursor: PointerCursor::IBeam,

            find_text: String::new(),
            find_case: false,
            matches: Vec::new(),
            find_current: None,
            find_due_ms: None,

            events: Vec::new(),
        }
    }

    // ---- Session & syncing ----------------------------------------------------------------------

    pub fn session(&self) -> Option<SessionHandle> {
        self.session.as_ref().and_then(WeakSessionHandle::upgrade)
    }

    pub fn set_session(&mut self, session: Option<&SessionHandle>) {
        let same = match (&self.session, session) {
            (None, None) => true,
            (Some(old), Some(new)) => old.upgrade().is_some_and(|o| Rc::ptr_eq(&o, new)),
            _ => false,
        };
        if same {
            return;
        }
        if let Some(old) = self.session()
            && self.shown
        {
            old.borrow_mut().set_shown(false);
        }
        self.shown = false;
        self.session = session.map(Rc::downgrade);
        self.had_session = session.is_some();
        self.scroll_offset = 0;
        self.has_selection = false;
        self.selecting = false;
        self.reported_button = None;
        self.preedit.clear();
        self.link = None;
        *self.no_link.borrow_mut() = None;
        self.set_pointer_cursor(PointerCursor::IBeam);
        self.matches.clear();
        self.find_current = None;
        self.sync_due_ms = None;
        self.find_due_ms = None;
        self.flushing_sync = false;

        if let Some(s) = session {
            if self.columns > 0 && self.rows > 0 {
                s.borrow_mut().resize(self.columns, self.rows);
            }
            self.apply_colors_to_session();
            let mut sb = s.borrow_mut();
            sb.terminal_mut().screen_mut().clear_dirty();
            sb.terminal_mut().screen_mut().mark_all_dirty();
            self.last_history_size = sb.terminal().screen().history_size();
            self.synced_revs = sb.revisions();
            self.last_running = sb.is_running();
        } else {
            self.last_history_size = 0;
            self.synced_revs = SessionRevisions::default();
            self.last_running = false;
        }

        self.on_modes_changed();
        self.update_blinking();
        self.update_shown();
        if !self.find_text.is_empty() {
            self.run_find(false);
        }
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::SessionChanged);
        self.events.push(ViewEvent::ScrollChanged);
        self.events.push(ViewEvent::SelectionChanged);
        self.events.push(ViewEvent::HoveredLinkChanged);
        self.events.push(ViewEvent::FindChanged);
        self.schedule_accessible_text();
    }

    /// Synchronizes view state with any changes that happened on the attached [`TerminalSession`]
    /// (content, modes, clear, resize, running state, or session drop).
    pub fn sync(&mut self) {
        let Some(session) = self.session() else {
            if self.had_session {
                self.had_session = false;
                self.session = None;
                self.shown = false;
                self.link = None;
                self.set_pointer_cursor(PointerCursor::IBeam);
                self.matches.clear();
                self.find_current = None;
                self.events.push(ViewEvent::RepaintAll);
                self.events.push(ViewEvent::SessionChanged);
                self.events.push(ViewEvent::ScrollChanged);
                self.events.push(ViewEvent::FindChanged);
            }
            return;
        };

        let (revs, running) = {
            let s = session.borrow();
            (s.revisions(), s.is_running())
        };
        let prev = self.synced_revs;
        self.synced_revs = revs;

        if revs.cleared != prev.cleared {
            self.on_cleared();
        }
        if revs.size != prev.size {
            self.on_resized();
        }
        if revs.modes != prev.modes {
            self.on_modes_changed();
        }
        if revs.content != prev.content {
            self.on_content_changed();
        }
        if running != self.last_running {
            self.last_running = running;
            self.update_blinking();
            self.events.push(ViewEvent::RepaintCursor);
        }
    }

    // ---- Appearance & palette -------------------------------------------------------------------

    pub fn dark(&self) -> bool {
        self.dark
    }

    pub fn set_dark(&mut self, dark: bool) {
        if self.dark == dark {
            return;
        }
        self.dark = dark;
        if self.ansi_custom.len() < 16 {
            self.palette = default_ansi_colors(self.dark);
        }
        self.apply_colors_to_session();
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::ColorsChanged);
    }

    pub fn foreground(&self) -> RgbColor {
        self.foreground
            .unwrap_or_else(|| default_foreground(self.dark))
    }

    pub fn set_foreground(&mut self, color: Option<RgbColor>) {
        if self.foreground == color {
            return;
        }
        self.foreground = color;
        self.apply_colors_to_session();
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::ColorsChanged);
    }

    pub fn reset_foreground(&mut self) {
        self.set_foreground(None);
    }

    pub fn background(&self) -> RgbColor {
        self.background
            .unwrap_or_else(|| default_background(self.dark))
    }

    pub fn set_background(&mut self, color: Option<RgbColor>) {
        if self.background == color {
            return;
        }
        self.background = color;
        self.apply_colors_to_session();
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::ColorsChanged);
    }

    pub fn reset_background(&mut self) {
        self.set_background(None);
    }

    pub fn cursor_color(&self) -> RgbColor {
        self.cursor_color
            .unwrap_or_else(|| default_cursor(self.dark))
    }

    pub fn set_cursor_color(&mut self, color: Option<RgbColor>) {
        if self.cursor_color == color {
            return;
        }
        self.cursor_color = color;
        self.apply_colors_to_session();
        self.events.push(ViewEvent::RepaintCursor);
        self.events.push(ViewEvent::ColorsChanged);
    }

    pub fn reset_cursor_color(&mut self) {
        self.set_cursor_color(None);
    }

    pub fn selection_color(&self) -> RgbColor {
        self.selection_color
            .unwrap_or_else(|| default_selection(self.dark))
    }

    pub fn set_selection_color(&mut self, color: Option<RgbColor>) {
        if self.selection_color == color {
            return;
        }
        self.selection_color = color;
        if self.has_selection {
            self.events.push(ViewEvent::RepaintAll);
        }
        self.events.push(ViewEvent::ColorsChanged);
    }

    pub fn reset_selection_color(&mut self) {
        self.set_selection_color(None);
    }

    pub fn ansi_colors(&self) -> [RgbColor; 16] {
        self.palette
    }

    pub fn set_ansi_colors(&mut self, colors: &[RgbColor]) {
        if self.ansi_custom.as_slice() == colors {
            return;
        }
        self.ansi_custom = colors.to_vec();
        if self.ansi_custom.len() >= 16 {
            let mut palette = [RgbColor::BLACK; 16];
            palette.copy_from_slice(&self.ansi_custom[..16]);
            self.palette = palette;
        } else {
            self.palette = default_ansi_colors(self.dark);
        }
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::ColorsChanged);
    }

    pub fn reset_ansi_colors(&mut self) {
        self.set_ansi_colors(&[]);
    }

    /// Resolves a cell's foreground and background colours with cached WCAG contrast lifting
    /// (4.5:1 normal, 3.0:1 dim), matching `TerminalView::paintRow`.
    pub fn cell_colors(&self, cell: &Cell) -> (RgbColor, RgbColor) {
        let reverse = self
            .session()
            .is_some_and(|s| s.borrow().terminal().screen().reverse_video());
        let mut fg = resolve_color(
            cell.fg,
            true,
            reverse,
            self.foreground(),
            self.background(),
            &self.palette,
        );
        let mut bg = resolve_color(
            cell.bg,
            false,
            reverse,
            self.foreground(),
            self.background(),
            &self.palette,
        );
        if cell.attrs & attr::INVERSE != 0 {
            std::mem::swap(&mut fg, &mut bg);
        }
        let dim = cell.attrs & attr::DIM != 0;
        if dim {
            fg = mix_color(fg, bg, 0.45);
        }
        if cell.attrs & attr::INVISIBLE != 0 {
            return (bg, bg);
        }
        let key =
            (u64::from(fg.to_rgb24()) << 25) | (u64::from(bg.to_rgb24()) << 1) | u64::from(dim);
        let mut cache = self.readable_cache.borrow_mut();
        if let Some(&cached) = cache.get(&key) {
            return (cached, bg);
        }
        if cache.len() > 4096 {
            cache.clear();
        }
        let lifted = readable_on(fg, bg, if dim { 3.0 } else { 4.5 });
        cache.insert(key, lifted);
        (lifted, bg)
    }

    // ---- Metrics, geometry, visibility, focus ---------------------------------------------------

    pub fn padding(&self) -> f64 {
        self.padding
    }

    pub fn set_padding(&mut self, padding: f64) {
        let padding = padding.max(0.0);
        if fuzzy_compare(padding, self.padding) {
            return;
        }
        self.padding = padding;
        self.update_layout();
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::LayoutChanged);
    }

    pub fn cell_metrics(&self) -> TerminalCellMetrics {
        self.metrics
    }

    pub fn cell_width(&self) -> f64 {
        self.metrics.cell_width
    }

    pub fn cell_height(&self) -> f64 {
        self.metrics.cell_height
    }

    pub fn set_cell_metrics(&mut self, metrics: TerminalCellMetrics) {
        self.metrics = TerminalCellMetrics {
            cell_width: metrics.cell_width.max(1.0),
            cell_height: metrics.cell_height.max(1.0),
            ..metrics
        };
        self.update_layout();
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::LayoutChanged);
    }

    pub fn viewport_size(&self) -> (f64, f64) {
        (self.viewport_width, self.viewport_height)
    }

    pub fn set_viewport_size(&mut self, width: f64, height: f64) {
        if fuzzy_compare(width, self.viewport_width) && fuzzy_compare(height, self.viewport_height)
        {
            return;
        }
        self.viewport_width = width;
        self.viewport_height = height;
        self.update_layout();
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
        self.update_shown();
    }

    pub fn set_in_window(&mut self, in_window: bool) {
        self.in_window = in_window;
        self.update_shown();
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    pub fn set_focused(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if let Some(session) = self.session() {
            let mut s = session.borrow_mut();
            let bytes = encode_focus(focused, s.terminal().modes());
            s.write_bytes(&bytes);
        }
        self.update_blinking();
        if focused {
            self.reset_blink();
        } else {
            self.events.push(ViewEvent::RepaintCursor);
        }
    }

    pub fn cursor_blink(&self) -> bool {
        self.cursor_blink
    }

    pub fn set_cursor_blink(&mut self, on: bool) {
        if self.cursor_blink == on {
            return;
        }
        self.cursor_blink = on;
        self.update_blinking();
        self.events.push(ViewEvent::CursorBlinkChanged);
    }

    pub fn blink_on(&self) -> bool {
        self.blink_on
    }

    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    pub fn pointer_cursor(&self) -> PointerCursor {
        self.pointer_cursor
    }

    // ---- Scrollback & text ----------------------------------------------------------------------

    pub fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    pub fn set_scroll_offset(&mut self, lines: isize) {
        let clamped = lines.clamp(0, self.history_size() as isize) as usize;
        if clamped == self.scroll_offset {
            return;
        }
        self.scroll_offset = clamped;
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::ScrollChanged);
    }

    pub fn scroll_to_bottom(&mut self) {
        self.set_scroll_offset(0);
    }

    pub fn scroll_to_top(&mut self) {
        self.set_scroll_offset(self.history_size() as isize);
    }

    pub fn scroll_lines(&mut self, delta: isize) {
        self.set_scroll_offset(self.scroll_offset as isize + delta);
    }

    pub fn history_size(&self) -> usize {
        self.session()
            .map_or(0, |s| s.borrow().terminal().screen().history_size())
    }

    pub fn visible_text(&self) -> String {
        let Some(session) = self.session() else {
            return String::new();
        };
        let sb = session.borrow();
        let screen = sb.terminal().screen();
        let rows = screen.rows();
        let history = screen.history_size() as isize;
        let mut out = String::new();
        for row in 0..rows {
            if row > 0 {
                out.push('\n');
            }
            let index = row as isize - self.scroll_offset as isize;
            if index >= -history {
                out.push_str(&screen.line_text(index));
            }
        }
        out
    }

    pub fn accessible_text(&self) -> &str {
        &self.accessible_text
    }

    pub fn mouse_reporting(&self) -> bool {
        self.session()
            .is_some_and(|s| s.borrow().terminal().modes().mouse_tracking != MouseTracking::Off)
    }

    pub fn clear(&mut self) {
        if let Some(session) = self.session() {
            session.borrow_mut().clear();
            self.sync();
        }
    }

    /// Formats either the current selection or the visible text for "Add to chat".
    pub fn chat_text(&self) -> String {
        let Some(session) = self.session() else {
            return String::new();
        };
        let text = if self.has_selection {
            self.selected_text()
        } else {
            self.visible_text()
        };
        let (title, dir) = {
            let s = session.borrow();
            (s.title(), s.current_directory())
        };
        chat_block(&title, &dir, &text, &self.host.home_dir())
    }

    // ---- Shortcuts & keyboard -------------------------------------------------------------------

    pub fn app_shortcuts(&self) -> &[String] {
        &self.app_shortcuts
    }

    pub fn set_app_shortcuts(&mut self, sequences: &[&str]) {
        let next: Vec<String> = sequences.iter().map(|s| (*s).to_owned()).collect();
        if next == self.app_shortcuts {
            return;
        }
        self.app_shortcuts = next;
        self.app_keys = self
            .app_shortcuts
            .iter()
            .filter_map(|text| parse_key_combo(text))
            .collect();
        self.events.push(ViewEvent::AppShortcutsChanged);
    }

    pub fn is_app_shortcut(&self, key_code: i32, modifiers: u32) -> bool {
        if self.app_keys.is_empty() {
            return false;
        }
        let combo = KeyCombo::new(modifiers, key_code);
        self.app_keys.contains(&combo)
    }

    /// Equivalent to `TerminalView::event(QEvent::ShortcutOverride)`: returns `true` when the
    /// terminal view claims the key chord rather than letting an application shortcut fire.
    pub fn shortcut_override(&self, key_code: i32, modifiers: u32) -> bool {
        let Some(session) = self.session() else {
            return false;
        };
        if self.matches_terminal_shortcut(key_code, modifiers) {
            return true;
        }
        if self.is_app_shortcut(key_code, modifiers) {
            return false;
        }
        if !session.borrow().is_running() {
            return false;
        }
        if (modifiers & modifier::CONTROL) != 0 && (modifiers & modifier::SHIFT) != 0 {
            return false;
        }
        if (modifiers & modifier::CONTROL) != 0
            && (key_code == key::TAB || key_code == key::BACKTAB)
        {
            return false;
        }
        if self.host.platform() == TerminalPlatform::MacOs && (modifiers & modifier::CONTROL) != 0 {
            return false;
        }
        true
    }

    /// Handles a key press (`key_code` and `modifiers` use Qt's values from
    /// [`brulion_term::keys`]). Returns `true` if accepted.
    pub fn key_press(&mut self, key_code: i32, modifiers: u32, text: &str) -> bool {
        let Some(session) = self.session() else {
            return false;
        };
        if key_code == key::CONTROL || key_code == key::META {
            if self.hovering {
                let (x, y) = self.hover_point;
                self.update_link(x, y);
            }
            return false;
        }
        if self.handle_shortcut(key_code, modifiers) {
            return true;
        }
        if !session.borrow().is_running() {
            return false;
        }
        let mut mods = modifiers;
        if self.host.platform() == TerminalPlatform::MacOs {
            let command = (mods & modifier::CONTROL) != 0;
            let control = (mods & modifier::META) != 0;
            mods &= !(modifier::CONTROL | modifier::META);
            if control {
                mods |= modifier::CONTROL;
            }
            if command {
                mods |= modifier::META;
            }
            if (mods & modifier::ALT) != 0
                && text.chars().next().is_some_and(|c| (c as u32) >= 0x20)
            {
                mods &= !modifier::ALT;
            }
        }
        let bytes = {
            let s = session.borrow();
            encode_key(key_code, mods, text, s.terminal().modes())
        };
        if bytes.is_empty() {
            return false;
        }
        session.borrow_mut().write_bytes(&bytes);
        self.scroll_to_bottom();
        self.reset_blink();
        true
    }

    /// Handles a key release (clears hovered link when Ctrl/Meta is released).
    pub fn key_release(&mut self, key_code: i32) {
        if key_code == key::CONTROL || key_code == key::META {
            self.clear_link();
        }
    }

    /// Handles an input-method commit and/or preedit update. Returns `true` if accepted.
    pub fn input_method(&mut self, commit: &str, preedit: &str) -> bool {
        let Some(session) = self.session() else {
            return false;
        };
        if !commit.is_empty() {
            session.borrow_mut().write_bytes(&encode_text(commit));
            self.scroll_to_bottom();
        }
        if preedit != self.preedit {
            self.preedit = preedit.to_owned();
            self.events.push(ViewEvent::RepaintCursor);
        }
        true
    }

    // ---- Mouse, hover, wheel --------------------------------------------------------------------

    /// Grid cell `(column, row)` in viewport coordinates.
    pub fn cell_at(&self, x: f64, y: f64) -> (usize, usize) {
        let (cols, rows) = self.grid_dimensions();
        let col = ((x - self.padding) / self.metrics.cell_width)
            .floor()
            .clamp(0.0, (cols - 1) as f64) as usize;
        let row = ((y - self.padding) / self.metrics.cell_height)
            .floor()
            .clamp(0.0, (rows - 1) as f64) as usize;
        (col, row)
    }

    /// Text boundary position nearest to `(x, y)`.
    pub fn pos_at(&self, x: f64, y: f64, clamp_to_grid: bool) -> TextPos {
        let (cols, rows) = self.grid_dimensions();
        let mut row = ((y - self.padding) / self.metrics.cell_height).floor() as isize;
        if clamp_to_grid {
            row = row.clamp(0, rows as isize - 1);
        }
        let col = ((x - self.padding) / self.metrics.cell_width)
            .round()
            .clamp(0.0, cols as f64) as usize;
        let history = self.history_size() as isize;
        let line = (row - self.scroll_offset as isize).clamp(-history, rows as isize - 1);
        TextPos::new(line, col)
    }

    /// Handles a mouse press event. Returns `true` if accepted.
    pub fn mouse_press(
        &mut self,
        button: MouseButton,
        x: f64,
        y: f64,
        modifiers: u32,
        timestamp_ms: u64,
    ) -> bool {
        let Some(session) = self.session() else {
            return false;
        };
        self.set_focused(true);
        let code = button.xterm_code();
        if self.mouse_reporting()
            && (modifiers & modifier::SHIFT) == 0
            && code >= 0
            && self.send_mouse(MouseEventKind::Press, code, x, y, modifiers)
        {
            self.reported_button = Some(code);
            return true;
        }
        if button == MouseButton::Middle {
            let text = if self.host.supports_selection_clipboard() {
                self.host.selection_clipboard_text()
            } else {
                self.host.clipboard_text()
            };
            if !text.is_empty() {
                session.borrow_mut().paste(&text);
                self.scroll_to_bottom();
            }
            return true;
        }
        if button == MouseButton::Right {
            self.events.push(ViewEvent::ContextMenuRequested { x, y });
            return true;
        }
        if button != MouseButton::Left {
            return false;
        }
        if (modifiers & (modifier::CONTROL | modifier::META)) != 0 {
            let (col, row) = self.cell_at(x, y);
            let osc_url = {
                let sb = session.borrow();
                let screen = sb.terminal().screen();
                let line_idx = (row as isize - self.scroll_offset as isize).clamp(
                    -(screen.history_size() as isize),
                    screen.rows() as isize - 1,
                );
                let line = screen.line_at(line_idx);
                line.cells
                    .get(col)
                    .map(|c| screen.hyperlink(c.link).to_owned())
                    .filter(|u| !u.is_empty())
            };
            if let Some(url) = osc_url {
                self.events.push(ViewEvent::LinkActivated(url));
                return true;
            }
            if let Some(link) = self.link_at(x, y) {
                self.activate_link(&link);
                return true;
            }
        }
        self.press_at(x, y, modifiers, timestamp_ms);
        true
    }

    /// Handles a separate double-click event on platforms that do not precede it with a press.
    pub fn mouse_double_click(
        &mut self,
        button: MouseButton,
        x: f64,
        y: f64,
        modifiers: u32,
        timestamp_ms: u64,
    ) -> bool {
        if button == MouseButton::Left
            && timestamp_ms != self.last_click_time
            && self.reported_button.is_none()
            && self.session().is_some()
        {
            self.press_at(x, y, modifiers, timestamp_ms);
        }
        true
    }

    /// Handles pointer motion while a button is pressed. Returns `true` if accepted.
    pub fn mouse_move(&mut self, x: f64, y: f64, modifiers: u32) -> bool {
        if let Some(btn) = self.reported_button {
            self.send_mouse(MouseEventKind::Move, btn, x, y, modifiers);
            return true;
        }
        if !self.selecting {
            return false;
        }
        if y < 0.0 {
            self.scroll_lines(1);
        } else if y > self.viewport_height {
            self.scroll_lines(-1);
        }
        let to = self.pos_at(x, y, true);
        self.extend_selection(to);
        true
    }

    /// Handles mouse release. Returns `true` if accepted.
    pub fn mouse_release(&mut self, x: f64, y: f64, modifiers: u32) -> bool {
        if let Some(btn) = self.reported_button.take() {
            self.send_mouse(MouseEventKind::Release, btn, x, y, modifiers);
            return true;
        }
        if self.selecting {
            self.selecting = false;
            if self.has_selection {
                self.copy_to_selection_clipboard();
            }
        }
        true
    }

    /// Handles hover motion (no button pressed): reports motion if requested and updates Ctrl links.
    pub fn hover_move(&mut self, x: f64, y: f64, modifiers: u32) {
        if self.mouse_reporting() {
            self.send_mouse(MouseEventKind::Move, -1, x, y, modifiers);
        }
        self.hovering = true;
        self.hover_point = (x, y);
        if (modifiers & (modifier::CONTROL | modifier::META)) != 0 {
            self.update_link(x, y);
        } else if self.link.is_some() {
            self.clear_link();
        }
    }

    /// Handles pointer leaving the viewport.
    pub fn hover_leave(&mut self) {
        self.hovering = false;
        self.clear_link();
    }

    /// Handles a mouse wheel event. Returns `true` if accepted.
    pub fn wheel(
        &mut self,
        x: f64,
        y: f64,
        pixel_delta_y: f64,
        angle_delta_y: i32,
        modifiers: u32,
    ) -> bool {
        let Some(session) = self.session() else {
            return false;
        };
        let (steps, lines) = if pixel_delta_y != 0.0 {
            self.wheel_pixels += pixel_delta_y;
            let lines = (self.wheel_pixels / self.metrics.cell_height) as i32;
            self.wheel_pixels -= f64::from(lines) * self.metrics.cell_height;
            (lines, lines)
        } else {
            self.wheel_angle += angle_delta_y;
            let steps = self.wheel_angle / 120;
            self.wheel_angle -= steps * 120;
            (steps, steps * 3)
        };
        if steps == 0 {
            return true;
        }
        let reporting = self.mouse_reporting() && (modifiers & modifier::SHIFT) == 0;
        let alternate = session.borrow().terminal().screen().alternate_screen();
        if reporting {
            let kind = if steps > 0 {
                MouseEventKind::WheelUp
            } else {
                MouseEventKind::WheelDown
            };
            let count = (steps.unsigned_abs() as usize).min(MAX_WHEEL_REPORTS);
            for _ in 0..count {
                self.send_mouse(kind, -1, x, y, modifiers);
            }
        } else if alternate {
            let key_code = if lines > 0 { key::UP } else { key::DOWN };
            let bytes = {
                let s = session.borrow();
                encode_key(key_code, modifier::NONE, "", s.terminal().modes())
            };
            let count = (lines.unsigned_abs() as usize).min(3 * MAX_WHEEL_REPORTS);
            let mut sb = session.borrow_mut();
            for _ in 0..count {
                sb.write_bytes(&bytes);
            }
        } else {
            self.scroll_lines(lines as isize);
        }
        true
    }

    // ---- Selection & clipboard ------------------------------------------------------------------

    pub fn has_selection(&self) -> bool {
        self.has_selection
    }

    pub fn selection_range(&self) -> Option<(TextPos, TextPos)> {
        self.has_selection
            .then_some((self.sel_start, self.sel_stop))
    }

    pub fn selected_text(&self) -> String {
        let Some(session) = self.session() else {
            return String::new();
        };
        if !self.has_selection {
            return String::new();
        }
        let sb = session.borrow();
        let screen = sb.terminal().screen();
        let cols = screen.columns();
        let mut out = String::new();
        for index in self.sel_start.line..=self.sel_stop.line {
            let line = screen.line_at(index);
            let from = if index == self.sel_start.line {
                self.sel_start.column
            } else {
                0
            };
            let to = if index == self.sel_stop.line {
                self.sel_stop.column
            } else {
                cols
            };
            let mut text = line.text(from, to);
            let last = index == self.sel_stop.line;
            let joined = line.wrapped && !last;
            if !joined {
                let trimmed_len = text.trim_end_matches(' ').len();
                text.truncate(trimmed_len);
            }
            out.push_str(&text);
            if !last && !joined {
                out.push('\n');
            }
        }
        out
    }

    pub fn select_all(&mut self) {
        let Some(session) = self.session() else {
            return;
        };
        let (history, rows, cols) = {
            let sb = session.borrow();
            let s = sb.terminal().screen();
            (s.history_size() as isize, s.rows() as isize, s.columns())
        };
        self.set_selection(
            TextPos::new(-history, 0),
            TextPos::new(rows - 1, cols),
            SelectionUnit::Line,
        );
    }

    pub fn clear_selection(&mut self) {
        if !self.has_selection {
            return;
        }
        self.has_selection = false;
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::SelectionChanged);
    }

    pub fn copy(&self) {
        if !self.has_selection {
            return;
        }
        self.host.set_clipboard_text(&self.selected_text());
    }

    pub fn paste(&mut self) {
        let Some(session) = self.session() else {
            return;
        };
        let text = self.host.clipboard_text();
        if text.is_empty() {
            return;
        }
        session.borrow_mut().paste(&text);
        self.scroll_to_bottom();
    }

    // ---- Hovered link ---------------------------------------------------------------------------

    pub fn hovered_link(&self) -> &str {
        self.link.as_ref().map_or("", |l| l.target.as_str())
    }

    pub fn hovered_link_info(&self) -> Option<&HoverLink> {
        self.link.as_ref()
    }

    /// Resolves a URL or existing file path under viewport point `(x, y)` (without OSC 8).
    pub fn link_at(&self, x: f64, y: f64) -> Option<HoverLink> {
        let session = self.session()?;
        let (col, row) = self.cell_at(x, y);
        let at = CellPos::new(row as isize - self.scroll_offset as isize, col);

        if let Some(nl) = *self.no_link.borrow()
            && (nl.start..nl.end).contains(&at)
        {
            return None;
        }

        let (link, range, current_dir) = {
            let sb = session.borrow();
            let screen = sb.terminal().screen();
            if !(-(screen.history_size() as isize)..screen.rows() as isize).contains(&at.line) {
                return None;
            }
            let line = logical_line(screen, at.line, true);
            let index = line.index_at(at)?;
            let links = find_links(&line.text);
            let found = link_at(&links, index)?;
            let link = links[found].clone();
            let range = line.range_of(link.start, link.start + link.length);
            (link, range, sb.current_directory())
        };

        if link.kind == LinkKind::Url {
            let url = Url::new(&link.target);
            if url.is_local_file() {
                let path = url.to_local_file();
                if !self.host.is_file(&path) {
                    *self.no_link.borrow_mut() = Some(range);
                    return None;
                }
                Some(HoverLink {
                    file: true,
                    range,
                    target: clean_path(&path),
                    line: link.line,
                    column: link.column,
                })
            } else {
                Some(HoverLink {
                    file: false,
                    range,
                    target: link.target,
                    line: link.line,
                    column: link.column,
                })
            }
        } else {
            let home = self.host.home_dir();
            let path = resolve_path(&link.target, &current_dir, &home, &|p| self.host.is_file(p));
            if path.is_empty() {
                *self.no_link.borrow_mut() = Some(range);
                return None;
            }
            Some(HoverLink {
                file: true,
                range,
                target: path,
                line: link.line,
                column: link.column,
            })
        }
    }

    // ---- Find bar -------------------------------------------------------------------------------

    pub fn find_text(&self) -> &str {
        &self.find_text
    }

    pub fn find_count(&self) -> usize {
        self.matches.len()
    }

    pub fn find_index(&self) -> Option<usize> {
        self.find_current
    }

    pub fn matches(&self) -> &[TextRange] {
        &self.matches
    }

    /// Searches scrollback and screen for `text` (case-insensitive unless `case_sensitive`),
    /// highlights matches, scrolls to the newest match, and returns the total match count.
    /// Empty `text` ends the search.
    pub fn find(&mut self, text: &str, case_sensitive: bool) -> usize {
        self.find_due_ms = None;
        let same = text == self.find_text && case_sensitive == self.find_case;
        self.find_text = text.to_owned();
        self.find_case = case_sensitive;
        if !same || self.matches.is_empty() {
            self.run_find(false);
        }
        self.matches.len()
    }

    pub fn find_older(&mut self) {
        if self.matches.is_empty() {
            return;
        }
        let n = self.matches.len();
        let next = match self.find_current {
            Some(cur) => (cur + n - 1) % n,
            None => n - 1,
        };
        self.find_current = Some(next);
        self.reveal_match(next);
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::FindChanged);
    }

    pub fn find_newer(&mut self) {
        if self.matches.is_empty() {
            return;
        }
        let n = self.matches.len();
        let next = match self.find_current {
            Some(cur) => (cur + 1) % n,
            None => 0,
        };
        self.find_current = Some(next);
        self.reveal_match(next);
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::FindChanged);
    }

    pub fn clear_find(&mut self) {
        self.find("", false);
    }

    // ---- Frame snapshot & timers ----------------------------------------------------------------

    /// Builds a UI-free [`TerminalPicture`] describing everything one frame should draw.
    pub fn picture(&self) -> TerminalPicture {
        TerminalPicture {
            scroll_offset: self.scroll_offset,
            padding: self.padding,
            metrics: self.metrics,
            foreground: self.foreground(),
            background: self.background(),
            cursor: self.cursor_color(),
            selection: self.selection_color(),
            match_color: match_color(self.dark),
            current_match_color: current_match_color(self.dark),
            palette: self.palette,
            selection_range: self.has_selection.then_some((
                CellPos::new(self.sel_start.line, self.sel_start.column),
                CellPos::new(self.sel_stop.line, self.sel_stop.column),
            )),
            matches: self.matches.clone(),
            current_match: self.find_current,
            hovered_link: self.link.as_ref().map(|l| l.range),
            preedit: self.preedit.clone(),
            focused: self.focused,
            blink_on: self.blink_on,
            running: self.session().is_some_and(|s| s.borrow().is_running()),
        }
    }

    /// Earliest monotonic timestamp (ms) at which a view timer is due.
    pub fn next_timer_ms(&self) -> Option<u64> {
        [
            self.blink_due_ms,
            self.sync_due_ms,
            self.find_due_ms,
            self.accessible_due_ms,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Fires any view timers due at or before `host.monotonic_ms()`.
    pub fn run_timers(&mut self) {
        let now = self.host.monotonic_ms();
        if self.blink_due_ms.is_some_and(|due| due <= now) {
            self.blink_on = !self.blink_on;
            self.blink_due_ms = Some(now.saturating_add(BLINK_INTERVAL_MS));
            self.events.push(ViewEvent::RepaintCursor);
        }
        if self.sync_due_ms.is_some_and(|due| due <= now) {
            self.sync_due_ms = None;
            self.flushing_sync = true;
            self.on_content_changed();
            self.flushing_sync = false;
        }
        if self.find_due_ms.is_some_and(|due| due <= now) {
            self.find_due_ms = None;
            self.run_find(true);
        }
        if self.accessible_due_ms.is_some_and(|due| due <= now) {
            self.accessible_due_ms = None;
            let text = self.visible_text();
            if text != self.accessible_text {
                self.accessible_text = text;
                self.events.push(ViewEvent::AccessibleTextChanged);
            }
        }
    }

    pub fn take_events(&mut self) -> Vec<ViewEvent> {
        std::mem::take(&mut self.events)
    }

    // ---- Internal helpers -----------------------------------------------------------------------

    fn grid_dimensions(&self) -> (usize, usize) {
        if let Some(session) = self.session() {
            let sb = session.borrow();
            let s = sb.terminal().screen();
            (s.columns().max(1), s.rows().max(1))
        } else {
            (self.columns.max(1), self.rows.max(1))
        }
    }

    fn apply_colors_to_session(&self) {
        if let Some(session) = self.session() {
            session.borrow_mut().terminal_mut().set_reported_colors(
                self.foreground().to_rgb24(),
                self.background().to_rgb24(),
                self.cursor_color().to_rgb24(),
            );
        }
    }

    fn update_shown(&mut self) {
        let session = self.session();
        let shown = session.is_some() && self.visible && self.in_window;
        if shown == self.shown {
            return;
        }
        self.shown = shown;
        if let Some(s) = session {
            s.borrow_mut().set_shown(shown);
        }
    }

    fn update_layout(&mut self) {
        let cols_f = ((self.viewport_width - 2.0 * self.padding) / self.metrics.cell_width).floor();
        let rows_f =
            ((self.viewport_height - 2.0 * self.padding) / self.metrics.cell_height).floor();
        if cols_f < 1.0 || rows_f < 1.0 {
            return;
        }
        let cols = cols_f as usize;
        let rows = rows_f as usize;
        if cols == self.columns && rows == self.rows {
            return;
        }
        self.columns = cols;
        self.rows = rows;
        if let Some(session) = self.session() {
            session.borrow_mut().resize(cols, rows);
            self.sync();
        }
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::LayoutChanged);
    }

    fn update_blinking(&mut self) {
        let blinking = self.cursor_blink
            && self.focused
            && self.session().is_some_and(|s| {
                let sb = s.borrow();
                let sc = sb.terminal().screen();
                sc.cursor_blinking() && sc.cursor_visible() && sb.is_running()
            });
        if blinking && self.blink_due_ms.is_none() {
            self.blink_on = true;
            self.blink_due_ms = Some(self.host.monotonic_ms().saturating_add(BLINK_INTERVAL_MS));
        } else if !blinking && self.blink_due_ms.is_some() {
            self.blink_due_ms = None;
            self.blink_on = true;
            self.events.push(ViewEvent::RepaintCursor);
        }
    }

    fn reset_blink(&mut self) {
        self.blink_on = true;
        if self.blink_due_ms.is_some() {
            self.blink_due_ms = Some(self.host.monotonic_ms().saturating_add(BLINK_INTERVAL_MS));
        }
        self.events.push(ViewEvent::RepaintCursor);
    }

    fn schedule_accessible_text(&mut self) {
        if self.host.accessibility_active() && self.accessible_due_ms.is_none() {
            self.accessible_due_ms =
                Some(self.host.monotonic_ms().saturating_add(ACCESSIBLE_DELAY_MS));
        }
    }

    fn on_content_changed(&mut self) {
        let Some(session) = self.session() else {
            return;
        };

        let mut need_clear_selection = false;
        let mut need_clear_link = false;
        let mut dirty_runs: Vec<(usize, usize)> = Vec::new();
        let (scrolled, history, sync_hold) = {
            let mut sb = session.borrow_mut();
            if sb.terminal().modes().synchronized_output && !self.flushing_sync {
                (0, 0, true)
            } else {
                let screen = sb.terminal_mut().screen_mut();
                let scrolled = screen.scrolled_into_history();
                let history = screen.history_size();
                let rows = screen.rows();

                if self.has_selection {
                    if scrolled > 0 {
                        let shift = scrolled as isize;
                        self.sel_anchor.line -= shift;
                        self.sel_end.line -= shift;
                        self.sel_start.line -= shift;
                        self.sel_stop.line -= shift;
                        if self.sel_start.line < -(history as isize) {
                            need_clear_selection = true;
                        }
                    } else if rows > 0 {
                        let from = self.sel_start.line.max(0) as usize;
                        let to = self.sel_stop.line.min(rows as isize - 1);
                        if to >= from as isize {
                            for row in from..=(to as usize) {
                                if screen.is_row_dirty(row) {
                                    need_clear_selection = true;
                                    break;
                                }
                            }
                        }
                    }
                }

                if let Some(link) = &self.link {
                    let mut changed = scrolled > 0;
                    if !changed && rows > 0 {
                        let from = link.range.start.line.max(0) as usize;
                        let to = link.range.end.line.min(rows as isize - 1);
                        if to >= from as isize {
                            for row in from..=(to as usize) {
                                if screen.is_row_dirty(row) {
                                    changed = true;
                                    break;
                                }
                            }
                        }
                    }
                    need_clear_link = changed;
                }

                let clear_no_link = self.no_link.borrow().is_some_and(|nl| {
                    scrolled > 0
                        || (rows > 0
                            && screen
                                .is_row_dirty(nl.start.line.clamp(0, rows as isize - 1) as usize))
                });
                if clear_no_link {
                    *self.no_link.borrow_mut() = None;
                }

                let mut first: Option<usize> = None;
                for row in 0..rows {
                    if screen.is_row_dirty(row) {
                        if first.is_none() {
                            first = Some(row);
                        }
                    } else if let Some(f) = first.take() {
                        dirty_runs.push((f, row - 1));
                    }
                }
                if let Some(f) = first {
                    dirty_runs.push((f, rows - 1));
                }

                screen.clear_dirty();
                (scrolled, history, false)
            }
        };

        if sync_hold {
            if self.sync_due_ms.is_none() {
                self.sync_due_ms = Some(self.host.monotonic_ms().saturating_add(SYNC_TIMEOUT_MS));
            }
            return;
        }

        if need_clear_selection {
            self.clear_selection();
        }
        if need_clear_link {
            self.clear_link();
        }

        if !self.find_text.is_empty() {
            if scrolled > 0 {
                let shift = scrolled as isize;
                for m in &mut self.matches {
                    m.start.line -= shift;
                    m.end.line -= shift;
                }
                let gone = self
                    .matches
                    .iter()
                    .take_while(|m| m.start.line < -(history as isize))
                    .count();
                if gone > 0 {
                    self.matches.drain(..gone);
                    self.find_current = if self.matches.is_empty() {
                        None
                    } else {
                        Some(self.find_current.unwrap_or(0).saturating_sub(gone))
                    };
                    self.events.push(ViewEvent::FindChanged);
                }
            }
            if self.find_due_ms.is_none() {
                self.find_due_ms = Some(self.host.monotonic_ms().saturating_add(FIND_DELAY_MS));
            }
        }

        let mut all = false;
        if self.scroll_offset > 0 {
            self.scroll_offset = (self.scroll_offset + scrolled).min(history);
            all = true;
        }
        if history != self.last_history_size || all {
            self.last_history_size = history;
            self.events.push(ViewEvent::ScrollChanged);
        }
        if all {
            self.events.push(ViewEvent::RepaintAll);
        } else {
            for (first, last) in dirty_runs {
                self.events.push(ViewEvent::RepaintRows { first, last });
            }
        }
        self.events.push(ViewEvent::RepaintCursor);
        self.update_blinking();
        self.schedule_accessible_text();
    }

    fn on_modes_changed(&mut self) {
        let sync_off = self
            .session()
            .is_some_and(|s| !s.borrow().terminal().modes().synchronized_output);
        if sync_off && self.sync_due_ms.is_some() {
            self.sync_due_ms = None;
            self.on_content_changed();
        }
        self.events.push(ViewEvent::ModesChanged);
    }

    fn on_resized(&mut self) {
        if let Some(session) = self.session() {
            let mut sb = session.borrow_mut();
            let screen = sb.terminal_mut().screen_mut();
            screen.clear_dirty();
            screen.mark_all_dirty();
        }
        self.clear_selection();
        self.clear_link();
        *self.no_link.borrow_mut() = None;
        let history = self.history_size();
        self.scroll_offset = self.scroll_offset.min(history);
        self.last_history_size = history;
        if !self.find_text.is_empty() {
            self.run_find(true);
        }
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::ScrollChanged);
    }

    fn on_cleared(&mut self) {
        self.clear_selection();
        self.clear_link();
        self.scroll_offset = 0;
        self.last_history_size = 0;
        if !self.find_text.is_empty() {
            self.run_find(false);
        }
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::ScrollChanged);
    }

    fn matches_terminal_shortcut(&self, key_code: i32, modifiers: u32) -> bool {
        let mods = modifiers & SHORTCUT_MODIFIERS;
        if self.host.platform() == TerminalPlatform::MacOs
            && mods == modifier::CONTROL
            && matches!(key_code, qt_key::C | qt_key::V | key::A | qt_key::F)
        {
            return true;
        }
        if mods == (modifier::CONTROL | modifier::SHIFT)
            && matches!(
                key_code,
                key::A | qt_key::F | key::HOME | key::END | qt_key::C | qt_key::V
            )
        {
            return true;
        }
        if mods == modifier::SHIFT && key_code == key::INSERT {
            return true;
        }
        if mods == modifier::SHIFT
            && self.history_size() > 0
            && matches!(
                key_code,
                key::PAGE_UP | key::PAGE_DOWN | key::HOME | key::END
            )
        {
            return true;
        }
        false
    }

    fn handle_shortcut(&mut self, key_code: i32, modifiers: u32) -> bool {
        let mods = modifiers & SHORTCUT_MODIFIERS;
        if self.host.platform() == TerminalPlatform::MacOs && mods == modifier::CONTROL {
            match key_code {
                qt_key::C => {
                    self.copy();
                    return true;
                }
                qt_key::V => {
                    self.paste();
                    return true;
                }
                key::A => {
                    self.select_all();
                    return true;
                }
                qt_key::F => {
                    self.events.push(ViewEvent::FindRequested);
                    return true;
                }
                _ => {}
            }
        }
        if mods == (modifier::CONTROL | modifier::SHIFT) {
            match key_code {
                key::A => {
                    self.select_all();
                    return true;
                }
                qt_key::F => {
                    self.events.push(ViewEvent::FindRequested);
                    return true;
                }
                key::HOME => {
                    self.scroll_to_top();
                    return true;
                }
                key::END => {
                    self.scroll_to_bottom();
                    return true;
                }
                qt_key::C => {
                    self.copy();
                    return true;
                }
                qt_key::V => {
                    self.paste();
                    return true;
                }
                _ => {}
            }
        }
        if mods == modifier::SHIFT && key_code == key::INSERT {
            self.paste();
            return true;
        }
        if mods == modifier::SHIFT && self.history_size() > 0 {
            let rows = self
                .session()
                .map_or(1, |s| s.borrow().terminal().screen().rows());
            let page = rows.saturating_sub(1).max(1) as isize;
            match key_code {
                key::PAGE_UP => {
                    self.scroll_lines(page);
                    return true;
                }
                key::PAGE_DOWN => {
                    self.scroll_lines(-page);
                    return true;
                }
                key::HOME => {
                    self.scroll_to_top();
                    return true;
                }
                key::END => {
                    self.scroll_to_bottom();
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn send_mouse(
        &self,
        kind: MouseEventKind,
        button: i32,
        x: f64,
        y: f64,
        modifiers: u32,
    ) -> bool {
        let Some(session) = self.session() else {
            return false;
        };
        let (col, row) = self.cell_at(x, y);
        let event = MouseEvent {
            kind,
            button,
            column: col as i32,
            row: row as i32 - self.scroll_offset as i32,
            modifiers,
        };
        let bytes = {
            let s = session.borrow();
            let modes = s.terminal().modes();
            if !mouse_wanted(&event, modes) {
                return false;
            }
            encode_mouse(&event, modes)
        };
        session.borrow_mut().write_bytes(&bytes);
        true
    }

    fn press_at(&mut self, x: f64, y: f64, modifiers: u32, timestamp_ms: u64) {
        let cell = self.cell_at(x, y);
        let interval = self.host.double_click_interval_ms();
        if self.click_count > 0
            && timestamp_ms.saturating_sub(self.last_click_time) <= interval
            && self.last_click_cell == Some(cell)
        {
            self.click_count = self.click_count % 3 + 1;
        } else {
            self.click_count = 1;
        }
        self.last_click_time = timestamp_ms;
        self.last_click_cell = Some(cell);

        let at = self.pos_at(x, y, true);
        let on_cell = TextPos::new(at.line, cell.0);
        match self.click_count {
            1 => {
                if (modifiers & modifier::SHIFT) != 0 && self.has_selection {
                    self.extend_selection(at);
                } else {
                    self.clear_selection();
                    self.sel_anchor = at;
                    self.sel_end = at;
                    self.sel_unit = SelectionUnit::Character;
                }
            }
            2 => {
                let start = self.word_start(on_cell);
                let end = self.word_end(on_cell);
                self.set_selection(start, end, SelectionUnit::Word);
            }
            _ => {
                let start = self.line_start(on_cell);
                let end = self.line_end(on_cell);
                self.set_selection(start, end, SelectionUnit::Line);
            }
        }
        self.selecting = true;
    }

    fn set_selection(&mut self, anchor: TextPos, end: TextPos, unit: SelectionUnit) {
        self.sel_anchor = anchor;
        self.sel_end = end;
        self.sel_unit = unit;
        self.sel_start = anchor.min(end);
        self.sel_stop = anchor.max(end);
        self.has_selection = self.sel_start != self.sel_stop;
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::SelectionChanged);
    }

    fn extend_selection(&mut self, to: TextPos) {
        let a = self.sel_anchor;
        let b = self.sel_end;
        let cols = self
            .session()
            .map_or(1, |s| s.borrow().terminal().screen().columns().max(1));
        let on_cell = TextPos::new(to.line, to.column.min(cols - 1));
        let (start, stop) = match self.sel_unit {
            SelectionUnit::Character => (a.min(to), a.max(to)),
            SelectionUnit::Word => {
                if to < a {
                    (self.word_start(on_cell), b)
                } else {
                    (a, b.max(self.word_end(on_cell)))
                }
            }
            SelectionUnit::Line => {
                if to < a {
                    (self.line_start(on_cell), b)
                } else {
                    (a, b.max(self.line_end(on_cell)))
                }
            }
        };
        let has = start != stop;
        if has == self.has_selection && start == self.sel_start && stop == self.sel_stop {
            return;
        }
        self.sel_start = start;
        self.sel_stop = stop;
        self.has_selection = has;
        self.events.push(ViewEvent::RepaintAll);
        self.events.push(ViewEvent::SelectionChanged);
    }

    fn word_start(&self, at: TextPos) -> TextPos {
        let Some(session) = self.session() else {
            return at;
        };
        let sb = session.borrow();
        let line = sb.terminal().screen().line_at(at.line);
        if line.cells.is_empty() {
            return TextPos::new(at.line, 0);
        }
        let mut column = at.column.min(line.cells.len() - 1);
        if !is_word_char(cell_char_at(line, column)) {
            return TextPos::new(at.line, column);
        }
        while column > 0 && is_word_char(cell_char_at(line, column - 1)) {
            column -= 1;
        }
        TextPos::new(at.line, column)
    }

    fn word_end(&self, at: TextPos) -> TextPos {
        let Some(session) = self.session() else {
            return at;
        };
        let sb = session.borrow();
        let screen = sb.terminal().screen();
        let line = screen.line_at(at.line);
        let size = line.cells.len();
        if size == 0 {
            return TextPos::new(at.line, 0);
        }
        let mut column = at.column.min(size - 1);
        if !is_word_char(cell_char_at(line, column)) {
            return TextPos::new(at.line, (column + 1).min(screen.columns()));
        }
        while column + 1 < size && is_word_char(cell_char_at(line, column + 1)) {
            column += 1;
        }
        TextPos::new(at.line, (column + 1).min(screen.columns()))
    }

    fn line_start(&self, at: TextPos) -> TextPos {
        let Some(session) = self.session() else {
            return at;
        };
        let sb = session.borrow();
        let screen = sb.terminal().screen();
        let top = -(screen.history_size() as isize);
        let mut line = at.line;
        while line > top && screen.line_at(line - 1).wrapped {
            line -= 1;
        }
        TextPos::new(line, 0)
    }

    fn line_end(&self, at: TextPos) -> TextPos {
        let Some(session) = self.session() else {
            return at;
        };
        let sb = session.borrow();
        let screen = sb.terminal().screen();
        let bottom = screen.rows() as isize - 1;
        let mut line = at.line;
        while line < bottom && screen.line_at(line).wrapped {
            line += 1;
        }
        TextPos::new(line, screen.columns())
    }

    fn copy_to_selection_clipboard(&self) {
        if self.host.supports_selection_clipboard() {
            self.host
                .set_selection_clipboard_text(&self.selected_text());
        }
    }

    fn update_lines(&mut self, first: isize, last: isize) {
        let Some(session) = self.session() else {
            return;
        };
        let rows = session.borrow().terminal().screen().rows();
        if rows == 0 {
            return;
        }
        let from = (first + self.scroll_offset as isize).max(0) as usize;
        let to = (last + self.scroll_offset as isize).min(rows as isize - 1);
        if to >= from as isize {
            self.events.push(ViewEvent::RepaintRows {
                first: from,
                last: to as usize,
            });
        }
    }

    fn update_link(&mut self, x: f64, y: f64) {
        if let Some(current) = &self.link {
            let (col, row) = self.cell_at(x, y);
            let at = CellPos::new(row as isize - self.scroll_offset as isize, col);
            if (current.range.start..current.range.end).contains(&at) {
                return;
            }
        }
        let Some(next) = self.link_at(x, y) else {
            self.clear_link();
            return;
        };
        if let Some(prev) = &self.link {
            let (s, e) = (prev.range.start.line, prev.range.end.line);
            self.update_lines(s, e);
        }
        let (s, e) = (next.range.start.line, next.range.end.line);
        self.link = Some(next);
        self.update_lines(s, e);
        self.set_pointer_cursor(PointerCursor::PointingHand);
        self.events.push(ViewEvent::HoveredLinkChanged);
    }

    fn clear_link(&mut self) {
        let Some(prev) = self.link.take() else {
            return;
        };
        self.update_lines(prev.range.start.line, prev.range.end.line);
        self.set_pointer_cursor(PointerCursor::IBeam);
        self.events.push(ViewEvent::HoveredLinkChanged);
    }

    fn set_pointer_cursor(&mut self, cursor: PointerCursor) {
        if self.pointer_cursor == cursor {
            return;
        }
        self.pointer_cursor = cursor;
        self.events.push(ViewEvent::PointerCursorChanged(cursor));
    }

    fn activate_link(&mut self, link: &HoverLink) {
        if link.file {
            self.events.push(ViewEvent::FileActivated {
                path: link.target.clone(),
                line: link.line,
                column: link.column,
            });
        } else {
            self.events
                .push(ViewEvent::LinkActivated(link.target.clone()));
        }
    }

    fn run_find(&mut self, keep_place: bool) {
        let had = !self.matches.is_empty();
        let Some(session) = self.session() else {
            self.matches.clear();
            self.find_current = None;
            if had {
                self.events.push(ViewEvent::RepaintAll);
            }
            self.events.push(ViewEvent::FindChanged);
            return;
        };
        let rows = session.borrow().terminal().screen().rows() as isize;
        let place = self
            .find_current
            .and_then(|idx| self.matches.get(idx))
            .map_or_else(|| CellPos::new(rows, 0), |m| m.start);

        if self.find_text.is_empty() {
            self.matches.clear();
            self.find_current = None;
        } else {
            self.matches = {
                let sb = session.borrow();
                find_text(
                    sb.terminal().screen(),
                    &self.find_text,
                    self.find_case,
                    MAX_MATCHES,
                )
            };
            if self.matches.is_empty() {
                self.find_current = None;
            } else if keep_place {
                let idx = self.matches.partition_point(|m| m.start < place);
                self.find_current = Some(idx.min(self.matches.len() - 1));
            } else {
                let newest = self.matches.len() - 1;
                self.find_current = Some(newest);
                self.reveal_match(newest);
            }
        }
        if had || !self.matches.is_empty() {
            self.events.push(ViewEvent::RepaintAll);
        }
        self.events.push(ViewEvent::FindChanged);
    }

    fn reveal_match(&mut self, index: usize) {
        let Some(session) = self.session() else {
            return;
        };
        let Some(m) = self.matches.get(index) else {
            return;
        };
        let rows = session.borrow().terminal().screen().rows() as isize;
        let line = m.start.line;
        let row = line + self.scroll_offset as isize;
        if (0..rows).contains(&row) {
            return;
        }
        self.set_scroll_offset(rows / 2 - line);
    }
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        if self.shown
            && let Some(session) = self.session()
        {
            session.borrow_mut().set_shown(false);
        }
    }
}
