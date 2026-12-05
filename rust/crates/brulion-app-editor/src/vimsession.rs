//! [`VimSession`] — Vim keys for one block editor (`vimsession.h`, docs/UI.md "Vim mode"): the
//! engine of `brulion-vim` over the editor's page ([`VimPageBuffer`]) or, in source mode, the
//! source's text field ([`VimSourceBuffer`]: [`VimSession::attach_source`]). The editor gives it
//! the keys of its inline editors, its block selection and its source field before handling them
//! itself; what it shows (the mode, the command being typed, the command line, a message) are
//! getters, their changes [`VimEvent::StateChanged`].
//!
//! Registers, the last search and the last change are the app's (one [`Shared`] per thread:
//! [`with_shared`]): yank in one page, put in another. "+ and "* are the system clipboard
//! ([`crate::clipboard::clipboard`]).
//!
//! # Differences
//!
//! * The session keeps no controller: each call that reaches the page is given it (`page`). A
//!   call with another controller than the last is the C++ `setController()` (an insert in
//!   progress on the old page ends without joining its undo steps there: that page is not given);
//!   a call after the page's path changed is the C++'s `pathChanged` (normal mode, no marks of the
//!   last page); a call after source mode went on or off switches the buffer (`sourceModeChanged`).
//!   [`VimSession::follow_controller`] does it at once (on those events of the controller).
//! * `QmlVimSession`'s `sourceEdit` is [`VimSession::attach_source`] (shown while attached).
//! * Signals are [`VimEvent`]s ([`VimSession::take_events`]); `viewRequested` + `setView()` is the
//!   function given to [`VimSession::set_view_provider`].
//! * Messages and mode labels are the C++'s English source texts through a translator
//!   ([`VimSession::set_translate`], [`crate::blockmargin::english`] by default).

use std::cell::RefCell;
use std::rc::Rc;

use brulion_vim::{
    Buffer, Engine, Key, Message, Mode, Position, Shared, TextBuffer, key, modifier,
};

use crate::controller::PageController;
use crate::vimpagebuffer::{PageBufferEvent, VimPageBuffer};
use crate::vimsourcebuffer::{SourceBufferEvent, SourceEdit, VimSourceBuffer};

thread_local! {
    static SHARED: RefCell<Shared> = RefCell::new(new_shared());
}

fn new_shared() -> Shared {
    let mut shared = Shared::new();
    shared.read_clipboard = Some(Box::new(|| {
        crate::clipboard::clipboard().map_or_else(String::new, |c| {
            c.text(crate::clipboard::ClipboardMode::Clipboard)
        })
    }));
    shared.write_clipboard = Some(Box::new(|text: &str| {
        if let Some(c) = crate::clipboard::clipboard() {
            c.set_text(text, crate::clipboard::ClipboardMode::Clipboard);
        }
    }));
    shared
}

/// The app's registers and searches (one for all editors of the thread; `VimSession::shared()`).
pub fn with_shared<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    SHARED.with(|s| f(&mut s.borrow_mut()))
}

/// A translator: the English source text and, for a plural, its number → the text in the UI's
/// language, its `%n` and `%1` still in it (as [`crate::blockmargin::Translate`]).
pub type Translator = Rc<dyn Fn(&'static str, Option<i64>) -> String>;

/// The view's first and last row (positions of the text in source mode); `None` (or a first
/// below 0) when not known — the answer to the C++'s `viewRequested()`.
pub type ViewProvider = Box<dyn Fn() -> Option<(isize, isize)>>;

/// The session's signals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VimEvent {
    EnabledChanged,
    ControllerChanged,
    PageLinesChanged,
    StateChanged,
    /// Select `[anchor → cursor)` of `row`'s edit text in its inline editor (row -1: deselect).
    TextSelectionRequested {
        row: isize,
        anchor: isize,
        cursor: isize,
    },
    /// zt zz zb: `row` (blocks) or text `position` (source mode, row -1) to the view's top (-1),
    /// middle (0) or bottom (1).
    ScrollRequested {
        row: isize,
        position: isize,
        to: i32,
    },
    /// :q / ZZ — close the page (`force`: :q!).
    QuitRequested(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Active {
    Page,
    Source,
}

/// Vim keys for one block editor (see the module's docs).
pub struct VimSession {
    enabled: bool,
    /// The controller seen last (0: none) and its path then.
    controller: u64,
    path: String,
    page_lines: usize,
    page: VimPageBuffer,
    source: VimSourceBuffer,
    source_shown: bool,
    active: Active,
    engine: Engine,
    message: String,
    message_error: bool,
    view: Option<ViewProvider>,
    translate: Option<Translator>,
    /// What publish() last told.
    last_state: String,
    events: Vec<VimEvent>,
}

impl std::fmt::Debug for VimSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VimSession")
            .field("enabled", &self.enabled)
            .field("mode", &self.engine.mode())
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}

impl Default for VimSession {
    fn default() -> Self {
        Self::new()
    }
}

fn scroll_where(to: brulion_vim::ScrollTo) -> i32 {
    match to {
        brulion_vim::ScrollTo::Top => -1,
        brulion_vim::ScrollTo::Center => 0,
        brulion_vim::ScrollTo::Bottom => 1,
    }
}

impl VimSession {
    pub fn new() -> Self {
        VimSession {
            enabled: false,
            controller: 0,
            path: String::new(),
            page_lines: 20,
            page: VimPageBuffer::new(),
            source: VimSourceBuffer::new(),
            source_shown: false,
            active: Active::Page,
            engine: Engine::new(),
            message: String::new(),
            message_error: false,
            view: None,
            translate: None,
            last_state: String::new(),
            events: Vec::new(),
        }
    }

    /// The events since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<VimEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn set_translate(&mut self, translate: Option<Translator>) {
        self.translate = translate;
    }

    /// Where the view is (H M L): rows, or text positions in source mode.
    pub fn set_view_provider(&mut self, view: Option<ViewProvider>) {
        self.view = view;
    }

    fn tr(&self, source: &'static str, n: Option<i64>) -> String {
        let text = match &self.translate {
            Some(t) => t(source, n),
            None => source.to_owned(),
        };
        match n {
            Some(n) => text.replace("%n", &n.to_string()),
            None => text,
        }
    }

    // --- The buffers ---------------------------------------------------------------------------------

    /// `f` with the engine and the buffer edited now.
    fn with_buffer<R>(
        &mut self,
        page: &mut PageController,
        f: impl FnOnce(&mut Engine, &mut dyn Buffer) -> R,
    ) -> R {
        let active = self.active;
        Self::with_buffer_of(
            &mut self.engine,
            &mut self.page,
            &mut self.source,
            self.view.as_deref(),
            page,
            active,
            f,
        )
    }

    fn with_buffer_of<R>(
        engine: &mut Engine,
        page_buffer: &mut VimPageBuffer,
        source: &mut VimSourceBuffer,
        view: Option<&dyn Fn() -> Option<(isize, isize)>>,
        page: &mut PageController,
        active: Active,
        f: impl FnOnce(&mut Engine, &mut dyn Buffer) -> R,
    ) -> R {
        // (requestView(): a first below 0 is not known; the last at least the first)
        let rows = move || -> Option<(isize, isize)> {
            let (first, last) = view?()?;
            if first < 0 {
                None
            } else {
                Some((first, last.max(first)))
            }
        };
        let positions = || rows().map(|(a, b)| (a as usize, b as usize));
        match active {
            Active::Page => {
                let mut b = page_buffer.over_with_view(page, Some(&rows));
                f(engine, &mut b)
            }
            Active::Source => {
                let mut b = source.over(Some(page), Some(&positions));
                f(engine, &mut b)
            }
        }
    }

    /// The buffers' events as the session's.
    fn drain_buffer_events(&mut self) {
        for e in self.page.take_events() {
            match e {
                PageBufferEvent::TextSelection {
                    row,
                    anchor,
                    cursor,
                } => self.events.push(VimEvent::TextSelectionRequested {
                    row,
                    anchor,
                    cursor,
                }),
                PageBufferEvent::Scroll { row, to } => {
                    self.events.push(VimEvent::ScrollRequested {
                        row,
                        position: -1,
                        to: scroll_where(to),
                    })
                }
                PageBufferEvent::Quit(force) => self.events.push(VimEvent::QuitRequested(force)),
                PageBufferEvent::Mode(_) => {}
            }
        }
        for e in self.source.take_events() {
            match e {
                SourceBufferEvent::Scroll { position, to } => {
                    self.events.push(VimEvent::ScrollRequested {
                        row: -1,
                        position: position as isize,
                        to: scroll_where(to),
                    })
                }
                SourceBufferEvent::Quit(force) => self.events.push(VimEvent::QuitRequested(force)),
                SourceBufferEvent::Mode(_) => {}
            }
        }
    }

    fn wanted_buffer(&self, page: &PageController) -> Active {
        if page.source_mode() && self.source.edit().is_some() && self.source_shown {
            Active::Source
        } else {
            Active::Page
        }
    }

    /// `updateBuffer()`: another buffer is edited from now on (the engine's `setBuffer()`).
    fn update_buffer(&mut self, page: &mut PageController) {
        let wanted = self.wanted_buffer(page);
        if wanted != self.active {
            self.with_buffer(page, |e, b| e.buffer_changed(b));
            self.active = wanted;
            self.drain_buffer_events();
        }
    }

    /// What the C++ learnt from the controller's signals (see the module's docs): another
    /// controller, another page, source mode on or off.
    pub fn follow_controller(&mut self, page: &mut PageController) {
        if page.vim_controller_id() != self.controller {
            // setController(): (the old page's buffer is not here: the engine ends a change on
            // nothing)
            self.engine.reset(&mut TextBuffer::default());
            self.controller = page.vim_controller_id();
            self.path = page.path().to_owned();
            self.page.controller_changed();
            self.update_buffer(page);
            self.events.push(VimEvent::ControllerChanged);
            self.publish();
            return;
        }
        if page.path() != self.path {
            // Another page: normal mode, no marks of the last one.
            self.path = page.path().to_owned();
            self.with_buffer(page, |e, b| e.buffer_changed(b));
            self.drain_buffer_events();
            self.publish();
        }
        if self.wanted_buffer(page) != self.active {
            self.update_buffer(page);
            self.publish();
        }
    }

    // --- Properties ----------------------------------------------------------------------------------

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Vim keys on (the device setting); off: nothing is taken, nothing changes.
    pub fn set_enabled(&mut self, page: &mut PageController, on: bool) {
        if self.enabled == on {
            return;
        }
        self.follow_controller(page);
        self.enabled = on;
        self.with_buffer(page, |e, b| e.reset(b));
        with_shared(|s| self.engine.stop_recording(s));
        self.drain_buffer_events();
        self.events.push(VimEvent::EnabledChanged);
        self.publish();
    }

    /// Source mode's text field (`QmlVimSession::sourceEdit`): shown while attached, so source
    /// mode's keys are its.
    pub fn attach_source(
        &mut self,
        page: &mut PageController,
        edit: Option<Rc<RefCell<dyn SourceEdit>>>,
    ) {
        let same = match (&edit, self.source.edit()) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.follow_controller(page);
        let shown = edit.is_some();
        self.source.set_edit(edit);
        self.source.set_page_lines(self.page_lines);
        self.set_source_shown(page, shown);
        self.publish();
    }

    /// The source field exists now (shown): source mode's keys are its.
    pub fn set_source_shown(&mut self, page: &mut PageController, shown: bool) {
        if self.source_shown == shown {
            return;
        }
        self.source_shown = shown;
        self.update_buffer(page);
        self.publish();
    }

    pub fn page_lines(&self) -> usize {
        self.page_lines
    }

    /// Lines one screen shows (Ctrl+D / Ctrl+U: half of it).
    pub fn set_page_lines(&mut self, lines: usize) {
        let lines = lines.max(1);
        if self.page_lines == lines {
            return;
        }
        self.page_lines = lines;
        self.page.set_page_lines(lines);
        self.source.set_page_lines(lines);
        self.events.push(VimEvent::PageLinesChanged);
    }

    /// "normal", "insert", "replace", "visual", "visualLine", "visualBlock" ("" while off).
    pub fn mode(&self) -> &'static str {
        if !self.enabled {
            return "";
        }
        match self.engine.mode() {
            Mode::Normal => "normal",
            Mode::Insert => "insert",
            Mode::Replace => "replace",
            Mode::Visual => "visual",
            Mode::VisualLine => "visualLine",
            Mode::VisualBlock => "visualBlock",
        }
    }

    /// The mode in the UI's language ("NORMAL", "INSERT"…; "" while off).
    pub fn mode_label(&self) -> String {
        if !self.enabled {
            return String::new();
        }
        let source = match self.engine.mode() {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Replace => "REPLACE",
            Mode::Visual => "VISUAL",
            Mode::VisualLine => "VISUAL LINE",
            Mode::VisualBlock => "VISUAL BLOCK",
        };
        self.tr(source, None)
    }

    /// Keys are commands (normal, visual, replace): the editor does not take typing.
    pub fn commands(&self) -> bool {
        self.enabled && self.engine.mode() != Mode::Insert
    }

    /// Insert mode: the editor takes typing (only Esc is Vim's).
    pub fn typing(&self) -> bool {
        self.enabled && self.engine.mode() == Mode::Insert
    }

    /// The keys of a command being typed ("2d", "\"a"), Vim's showcmd.
    pub fn pending(&self) -> String {
        if self.enabled {
            self.engine.pending()
        } else {
            String::new()
        }
    }

    /// The command line being typed (":s/a/b", "/żółw"), "" when none.
    pub fn command_line(&self) -> String {
        if self.enabled {
            self.engine.command_line()
        } else {
            String::new()
        }
    }

    /// What the last command reported ("Not found: …"), "" when nothing.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The message is a failure.
    pub fn message_error(&self) -> bool {
        self.message_error
    }

    /// "recording @a" while a macro is being recorded (q), "" else.
    pub fn recording(&self) -> String {
        match self.engine.recording_register() {
            Some(r) if self.enabled => self.tr("recording @%1", None).replace("%1", &r.to_string()),
            _ => String::new(),
        }
    }

    /// All of it in one line for a status bar: the command line, else the mode with the pending
    /// keys or the message ("" while off).
    pub fn status(&self) -> String {
        if !self.enabled {
            return String::new();
        }
        if self.engine.command_line_active() {
            return self.engine.command_line();
        }
        let mut out = if self.engine.mode() == Mode::Normal {
            self.mode_label()
        } else {
            format!("-- {} --", self.mode_label())
        };
        let pending = self.pending();
        let recording = self.recording();
        if !pending.is_empty() {
            out.push_str("  ");
            out.push_str(&pending);
        } else if !self.message.is_empty() {
            out.push_str("  ");
            out.push_str(&self.message);
        } else if !recording.is_empty() {
            out.push_str("  ");
            out.push_str(&recording);
        }
        out
    }

    /// Source mode's visual block: `[from, to)` text positions of its lines, one after another.
    pub fn block_selection(&self) -> Vec<usize> {
        if self.enabled && self.source.edit().is_some() && self.active == Active::Source {
            self.source.block_selection().to_vec()
        } else {
            Vec::new()
        }
    }

    // Tests.
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn page_buffer(&self) -> &VimPageBuffer {
        &self.page
    }

    pub fn source_buffer(&self) -> &VimSourceBuffer {
        &self.source
    }

    /// The message for `m` with its argument and counts (`messageText()`), through `translate`.
    pub fn message_text(&self, m: Message, arg: &str, count: usize, count2: usize) -> String {
        let a = |source: &'static str| self.tr(source, None).replace("%1", arg);
        match m {
            Message::None => String::new(),
            Message::PatternNotFound => {
                if arg.is_empty() {
                    self.tr("Not found", None)
                } else {
                    a("Not found: %1")
                }
            }
            Message::SearchHitBottom => {
                self.tr("Search hit the bottom, continuing at the top", None)
            }
            Message::SearchHitTop => self.tr("Search hit the top, continuing at the bottom", None),
            Message::Substituted => format!(
                "{} {}",
                self.tr("%n substitution(s)", Some(count as i64)),
                self.tr("on %n line(s)", Some(count2 as i64))
            ),
            Message::NotAnEditorCommand => a("Not an editor command: %1"),
            Message::NothingToUndo => self.tr("Already at the oldest change", None),
            Message::NothingToRedo => self.tr("Already at the newest change", None),
            Message::RegisterEmpty => a("Nothing in register %1"),
            Message::MarkNotSet => a("Mark not set: %1"),
            Message::InvalidRange => self.tr("Invalid range", None),
            Message::NotSaved => self.tr("Could not save", None),
            Message::Saved => self.tr("Saved", None),
            Message::Unsupported => a("Not supported: %1"),
            Message::ReadOnly => self.tr("This text cannot be changed here", None),
            Message::MacroStopped => self.tr("Macro stopped: it ran for too long", None),
            Message::InvalidPattern => a("Invalid pattern: %1"),
        }
    }

    fn publish(&mut self) {
        let m = self.engine.message();
        if m != Message::None {
            self.message = self.message_text(
                m,
                self.engine.message_arg(),
                self.engine.message_count(),
                self.engine.message_count2(),
            );
            self.message_error = !matches!(
                m,
                Message::Substituted
                    | Message::Saved
                    | Message::SearchHitBottom
                    | Message::SearchHitTop
            );
            self.engine.clear_message();
        }
        let state = format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
            self.mode(),
            self.pending(),
            self.command_line(),
            self.message,
            self.recording()
        );
        if state == self.last_state {
            return;
        }
        self.last_state = state;
        self.events.push(VimEvent::StateChanged);
    }

    // --- Keys ----------------------------------------------------------------------------------------

    /// A key of the editor (Qt's key code, its modifiers, its text: [`brulion_vim::key`],
    /// [`brulion_vim::modifier`]): true when Vim took it.
    pub fn key(&mut self, page: &mut PageController, key: i32, modifiers: u32, text: &str) -> bool {
        if !self.enabled {
            return false;
        }
        self.follow_controller(page);
        self.update_buffer(page);
        // A message stays until the next key.
        self.message.clear();
        self.message_error = false;
        let k = Key {
            key,
            modifiers,
            text: text.to_owned(),
        };
        let taken = with_shared(|s| self.with_buffer(page, |e, b| e.feed(b, s, &k)));
        self.drain_buffer_events();
        self.publish();
        taken
    }

    /// Keys in Vim's notation ("dw", "ciwnowe<Esc>", ":s/a/b/<CR>"), the self-tests' way in; what
    /// insert mode leaves to the editor is typed into the edited block (or the source text).
    pub fn keys(&mut self, page: &mut PageController, notation: &str) {
        if !self.enabled {
            return;
        }
        for k in brulion_vim::keys_from_notation(notation) {
            if self.key(page, k.key, k.modifiers, &k.text) || self.engine.mode() != Mode::Insert {
                continue;
            }
            // Insert mode: the editor's typing.
            let on_page = self.active == Active::Page;
            if k.key == key::RETURN {
                if on_page && page.editing_row() >= 0 {
                    let (row, at) = (page.editing_row(), page.cursor_position());
                    page.split(row, at);
                } else {
                    self.with_buffer(page, |_, b| {
                        let c = b.cursor();
                        b.replace(c, c, "\n");
                        b.set_cursor(Position::new(c.line + 1, 0));
                    });
                }
            } else if k.key == key::BACKSPACE {
                self.with_buffer(page, |_, b| {
                    let c = b.cursor();
                    if c.column > 0 {
                        let from = Position::new(
                            c.line,
                            brulion_vim::previous_boundary(&b.line(c.line), c.column),
                        );
                        b.replace(from, c, "");
                        b.set_cursor(from);
                    }
                });
            } else if k.text.chars().next().is_some_and(|c| c >= ' ') {
                if on_page && page.editing_row() >= 0 {
                    let row = page.editing_row();
                    let at = page.cursor_position();
                    page.replace_range(row, at, at, &k.text);
                    page.vim_place_caret(row, at + k.text.len() as isize);
                } else {
                    self.with_buffer(page, |_, b| {
                        let c = b.cursor();
                        b.replace(c, c, &k.text);
                        b.set_cursor(Position::new(c.line, c.column + k.text.len()));
                    });
                }
            }
            self.drain_buffer_events();
        }
    }

    /// Back to normal mode (a page changed, the setting went off, the editor gave up the keys).
    pub fn reset(&mut self, page: &mut PageController) {
        self.follow_controller(page);
        self.with_buffer(page, |e, b| e.reset(b));
        self.drain_buffer_events();
        self.publish();
    }

    /// Insert mode where the caret is (a click into the text while the mode was normal does not
    /// need it: the caret just moves).
    pub fn start_insert(&mut self, page: &mut PageController) {
        if !self.enabled {
            return;
        }
        self.follow_controller(page);
        self.update_buffer(page);
        with_shared(|s| self.with_buffer(page, |e, b| e.start_insert(b, s)));
        self.drain_buffer_events();
        self.publish();
    }

    /// Whether a shortcut of the window or the editor (Ctrl + a letter or [) is Vim's now and must
    /// yield to it ([`Engine::owns_control`]).
    pub fn owns_shortcut(&self, key: i32, modifiers: u32) -> bool {
        if !self.enabled
            || modifiers & modifier::CONTROL == 0
            || modifiers & (modifier::ALT | modifier::META | modifier::SHIFT) != 0
        {
            return false;
        }
        if key == key::BRACKET_LEFT {
            return self.engine.owns_control('[');
        }
        if !(key::A..=key::Z).contains(&key) {
            return false;
        }
        self.engine
            .owns_control(char::from(b'A' + (key - key::A) as u8))
    }

    /// The blocks shown as selected are Vim's own: a visual selection's band, or the caret on a
    /// table (which selects it) — not a selection to take over as visual line mode.
    pub fn owns_block_selection(&self, page: &PageController) -> bool {
        if !self.enabled || self.active != Active::Page {
            return false;
        }
        // The caret on a table selects it; a visual selection over blocks is a band of Vim's own.
        self.page.owns_block_selection(page)
            || (self.page.shows_blocks() && self.engine.mode().is_visual())
    }

    /// Keys came while blocks are selected (the mouse, Shift+↑↓): visual line mode over them,
    /// unless it is Vim's own selection.
    pub fn adopt_block_selection(&mut self, page: &mut PageController) {
        if !self.enabled {
            return;
        }
        self.follow_controller(page);
        if self.owns_block_selection(page) || self.engine.mode() == Mode::Insert {
            return;
        }
        self.update_buffer(page);
        let anchor_row = if page.selection_anchor_row() >= 0 {
            page.selection_anchor_row()
        } else {
            page.selected_row()
        };
        let focus_row = page.selected_row();
        if focus_row < 0 {
            return;
        }
        let a = self.page.line_of(page, anchor_row, 0);
        let f = self.page.line_of(page, focus_row, 0);
        if a < 0 || f < 0 {
            return;
        }
        let (a, f) = (a as usize, f as usize);
        // The whole blocks: from the first line of the upper one to the last line of the lower one.
        let mut last = a.max(f);
        let lower_row = self.page.place(page, a.max(f)).row;
        while last + 1 < self.page.line_count(page)
            && self.page.place(page, last + 1).row == lower_row
        {
            last += 1;
        }
        let first = a.min(f);
        let (anchor, cursor) = if f >= a {
            (Position::new(first, 0), Position::new(last, 0))
        } else {
            (Position::new(last, 0), Position::new(first, 0))
        };
        with_shared(|s| {
            self.with_buffer(page, |e, b| e.adopt_selection(b, s, anchor, cursor, true))
        });
        self.drain_buffer_events();
        self.publish();
    }

    /// A text selection made with the mouse in `row` `[from, to)` (edit text, bytes): visual mode
    /// over it.
    pub fn adopt_text_selection(
        &mut self,
        page: &mut PageController,
        row: isize,
        from: usize,
        to: usize,
    ) {
        if !self.enabled || from == to {
            return;
        }
        self.follow_controller(page);
        self.update_buffer(page);
        let la = self.page.line_of(page, row, from);
        let end = if to > from {
            brulion_vim::chars::prev_char_start(&page.vim_edit_text_of(row), to).max(from)
        } else {
            from
        };
        let lc = self.page.line_of(page, row, end);
        if la < 0 || lc < 0 {
            return;
        }
        let anchor = Position::new(
            la as usize,
            from - self.page.place(page, la as usize).offset,
        );
        let cursor = Position::new(lc as usize, end - self.page.place(page, lc as usize).offset);
        with_shared(|s| {
            self.with_buffer(page, |e, b| e.adopt_selection(b, s, anchor, cursor, false))
        });
        self.drain_buffer_events();
        self.publish();
    }

    /// The same in source mode (positions in the text).
    pub fn adopt_source_selection(&mut self, page: &mut PageController, from: usize, to: usize) {
        if !self.enabled || self.source.edit().is_none() || !self.source_shown || from == to {
            return;
        }
        self.follow_controller(page);
        self.update_buffer(page);
        let text = self
            .source
            .edit()
            .map(|e| e.borrow().text())
            .unwrap_or_default();
        let end = if to > from {
            brulion_vim::chars::prev_char_start(&text, to).max(from)
        } else {
            from
        };
        // (A text position is the source buffer's anchor.)
        let anchor = self.source.position_at(from);
        let cursor = self.source.position_at(end);
        with_shared(|s| {
            self.with_buffer(page, |e, b| e.adopt_selection(b, s, anchor, cursor, false))
        });
        self.drain_buffer_events();
        self.publish();
    }
}
