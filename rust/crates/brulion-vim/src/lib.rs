//! Vim keys for a text editor (docs/UI.md "Vim mode"), ported from `src/core/vim`: a GUI-free
//! state machine that reads keys and moves the caret and edits text through an abstract
//! [`Buffer`], so that one engine drives both the block editor (a page as a sequence of blocks)
//! and the Markdown source mode (one text). [`TextBuffer`] is a plain in-memory buffer (the
//! tests).
//!
//! ```
//! use brulion_vim::{Engine, Key, Shared, TextBuffer};
//! let mut shared = Shared::default(); // registers, the last search, the last change: app-wide
//! let mut buffer = TextBuffer::new("Zażółć gęślą jaźń");
//! let mut engine = Engine::new();
//! for key in brulion_vim::keys_from_notation("dw") {
//!     engine.feed(&mut buffer, &mut shared, &key);
//! }
//! assert_eq!(buffer.text(), "gęślą jaźń");
//! ```
//!
//! The engine owns neither the buffer nor the shared state: every call that reads or changes the
//! text is given both (`&mut dyn Buffer`, `&mut Shared`), so one [`Shared`] serves every engine of
//! the app and a buffer can be swapped (the block editor ↔ source mode) between two calls.
//!
//! **Positions are UTF-8 byte offsets** (docs/RUST.md R5): a [`Position`]'s column is a byte
//! offset into its line, always at a character boundary. The C++ editor counts UTF-16 units; its
//! facade converts a position once, at the bridge, with `brulion-text-offsets` (a line at a time:
//! `OffsetMap::new(line)`). Internally the wanted column of `j` / `k` (and a repeated visual
//! selection's width) is kept in UTF-16 units, as the C++ engine keeps it, so that a caret moving
//! between lines of other letters lands on the same characters as before the port.
//!
//! The engine knows lines and columns only (the caret steps over whole characters: a character
//! with its combining marks, variation selectors and ZWJ sequences). What a line is and how an
//! edit is made is the buffer's: the block editor's lines are the lines of its blocks' texts, a
//! linewise delete removes whole blocks, a put of lines inserts blocks, one change of Vim is one
//! step of the editor's undo history ([`Buffer::begin_change`] / [`Buffer::end_change`]).
//!
//! Supported (docs/UI.md "Vim mode" has the table): modes (normal, insert, replace, visual, visual
//! line, visual block, the command line of : / ?), counts, motions, operators with motions and
//! text objects, sentences, H M L, Ctrl+A / Ctrl+X on numbers, macros, registers, marks, the jump
//! list, the dot repeat, `:s` `:g` `:v` `:normal` and the other Ex commands, Vim's search patterns
//! ([`Pattern`]). Commands are read from the character a key types, not its place on the keyboard
//! (Vim's way): with a Polish layout the letters are Latin, and ą ę ó … are only arguments (fą,
//! rź, /żółw).
//!
//! ## Against the C++ engine
//!
//! The port's tests carry every row of `tst_vim` and `tst_vim_pattern`; `scripts/vim-oracle.py`
//! runs its row table (`tests/rows/keys.rs`) through Vim itself and `scripts/vim-differential.py`
//! compares it with the C++ engine on generated rows. Where it differs (`tests/vim.rs`,
//! `known_differences`):
//!
//! * text cannot hold a lone surrogate (the bridge makes one U+FFFD);
//! * C++'s `gi` after an edit before the insert's end can put its caret inside a surrogate pair and
//!   type into it; here the caret stands before that character.
//!
//! Kept as the C++ has it (it is the source of truth until the facade replaces it): `%` and the
//! bracket text objects count a bracket in column 0 of a following line twice.

#![forbid(unsafe_code)]

mod block;
pub mod chars;
mod engine;
mod excommand;
mod keys;
mod macros;
mod motions;
mod numbers;
pub mod pattern;
mod sentences;
mod shared;
mod textbuffer;

pub use chars::{
    char_class, characters_before, column_at_characters, indentation_of, is_word_character,
    next_boundary, previous_boundary,
};
pub use engine::Engine;
pub use keys::{Key, key, keys_from_notation, keys_to_notation, modifier};
pub use pattern::{Match, Pattern};
pub use shared::{Change, Shared};
pub use textbuffer::TextBuffer;

/// A place in a buffer: line and column (a byte offset into the line's text, at a character
/// boundary).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

impl Position {
    pub const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    #[default]
    Normal,
    /// The editor takes typing (the engine only watches for Esc).
    Insert,
    /// R: typed characters replace the text (the engine types them).
    Replace,
    /// v: characters from the anchor to the caret (both included).
    Visual,
    /// V: whole lines.
    VisualLine,
    /// Ctrl+V (Ctrl+Q): the rectangle of the anchor's and the caret's columns.
    VisualBlock,
}

impl Mode {
    /// Whether this is one of the visual modes.
    pub const fn is_visual(self) -> bool {
        matches!(self, Mode::Visual | Mode::VisualLine | Mode::VisualBlock)
    }
}

/// z commands on folds (the block editor's folded blocks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldAction {
    Toggle,
    Open,
    Close,
    OpenAll,
    CloseAll,
}

/// zt / zz / zb: where the caret's line goes in the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollTo {
    Top,
    Center,
    Bottom,
}

/// The shape of a selection shown by the buffer. Block: the rectangle between the two corners, in
/// characters from the lines' start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SelectionShape {
    #[default]
    None,
    Characters,
    Lines,
    Block,
}

/// A register's content (Vim's `:registers`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Register {
    /// Lines joined by "\n"; linewise: without a final "\n".
    pub text: String,
    /// Whole lines (yy, dd, V…y): a put inserts lines.
    pub linewise: bool,
    /// Linewise text taken from whole blocks of a block editor: their Markdown (list markers and
    /// the indentation relative to the first one) — what a put into a block editor inserts as
    /// blocks; empty otherwise.
    pub blocks: String,
    /// A visual block's pieces (one a line): a put puts them in a column.
    pub blockwise: bool,
}

impl Register {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && !self.linewise
    }
}

/// What the engine reports to the user (the app words it).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Message {
    #[default]
    None,
    /// arg: the pattern
    PatternNotFound,
    /// The search went on from the top.
    SearchHitBottom,
    /// … from the bottom.
    SearchHitTop,
    /// count substitutions on count2 lines
    Substituted,
    /// arg: the command
    NotAnEditorCommand,
    /// "Already at oldest change"
    NothingToUndo,
    /// "Already at newest change"
    NothingToRedo,
    /// arg: the register's name
    RegisterEmpty,
    /// arg: the mark's name
    MarkNotSet,
    InvalidRange,
    /// :w found nothing to save to (or the save failed).
    NotSaved,
    Saved,
    /// arg: what (a command the engine does not have)
    Unsupported,
    /// The buffer refused an edit.
    ReadOnly,
    /// A macro ran for too long (a recursive one that never fails).
    MacroStopped,
    /// arg: why the pattern was refused
    InvalidPattern,
}

/// A place that follows the text's edits as well as the buffer can (marks, the jump list, `:g`'s
/// lines): opaque to the engine, the buffer's own words (an id and offsets; a facade can keep a
/// handle of its own behind an id).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Anchor(pub [u64; 3]);

/// A buffer the engine edits — the block editor's page, the source mode's text, [`TextBuffer`].
/// Positions given to it are valid (`line < line_count()`, `column <= line(l).len()`, at a
/// character boundary).
pub trait Buffer {
    // --- Text ------------------------------------------------------------------------------------
    /// At least 1 (an empty buffer has one empty line).
    fn line_count(&self) -> usize;
    /// Line `i` ("" past the end).
    fn line(&self, i: usize) -> String;

    // --- Caret -----------------------------------------------------------------------------------
    fn cursor(&self) -> Position;
    /// Put the caret at `p` (ends a selection shown).
    fn set_cursor(&mut self, p: Position);
    /// Show the visual selection: from `anchor` to `cursor`, both ends included (`Lines`: their
    /// whole lines), the caret at `cursor`.
    fn show_selection(&mut self, anchor: Position, cursor: Position, shape: SelectionShape) {
        let _ = (anchor, shape);
        self.set_cursor(cursor);
    }

    // --- Edits (between begin_change() and end_change()) -----------------------------------------
    /// Replace `[from, to)` — across lines the line breaks between them belong to it — with `text`
    /// ("\n" starts a new line). False when the buffer refuses (read-only, a block that is no
    /// text).
    fn replace(&mut self, from: Position, to: Position, text: &str) -> bool;
    /// Remove lines `[first, last]` whole (a buffer keeps at least one, empty, line).
    fn remove_lines(&mut self, first: usize, last: usize) -> bool;
    /// Insert `reg`'s lines (linewise) below (`below`) or above line `line`; returns the first line
    /// they are on now (`None`: refused).
    fn put_lines(&mut self, line: usize, below: bool, reg: &Register) -> Option<usize>;
    /// A new empty line below / above `line` to type into (o / O); returns where the caret goes
    /// (after the indentation the new line gets); `None`: refused.
    fn open_line(&mut self, line: usize, below: bool) -> Option<Position>;
    /// Indent (`levels` > 0) or outdent (< 0) lines `[first, last]` (> <).
    fn shift_lines(&mut self, first: usize, last: usize, levels: i32) -> bool;
    /// What a yank or a delete of lines `[first, last]` puts into a register (the default: their
    /// text; a block editor adds the blocks' Markdown when the lines are whole blocks).
    fn lines_register(&self, first: usize, last: usize) -> Register {
        let lines: Vec<String> = (first..=last).map(|i| self.line(i)).collect();
        Register {
            text: lines.join("\n"),
            linewise: true,
            ..Register::default()
        }
    }

    // --- Undo ------------------------------------------------------------------------------------
    /// One change of Vim (an operator, x, p, an insert from i to Esc…) is one undo step: the edits
    /// between these two calls (nested calls count once).
    fn begin_change(&mut self);
    fn end_change(&mut self);
    /// One step of the buffer's history; false when there is none. The buffer puts the caret
    /// where the change was.
    fn undo(&mut self) -> bool;
    fn redo(&mut self) -> bool;

    // --- The editor around it --------------------------------------------------------------------
    /// The engine's mode changed (insert / replace: the editor takes typing or shows the caret).
    fn mode_changed(&mut self, mode: Mode) {
        let _ = mode;
    }
    /// :w — false when nothing could be saved.
    fn save(&mut self) -> bool {
        false
    }
    /// :q — close what is edited (`force`: :q!, unsaved changes are the editor's: it saves them
    /// anyway, notes never lose text).
    fn quit(&mut self, force: bool) {
        let _ = force;
    }
    /// Lines one screen shows (Ctrl+D / Ctrl+U move half of it).
    fn page_lines(&self) -> usize {
        20
    }
    /// za zo zc zR zM on line `line`; false when the buffer has no folds there.
    fn fold(&mut self, line: usize, action: FoldAction) -> bool {
        let _ = (line, action);
        false
    }
    /// The lines the view shows, first and last (H M L); `None` when the buffer does not know.
    fn view_lines(&self) -> Option<(usize, usize)> {
        None
    }
    /// zt zz zb: scroll the view so that line `line` is at its top, middle or bottom.
    fn scroll(&mut self, line: usize, to: ScrollTo) {
        let _ = (line, to);
    }
    /// A place that follows the text's edits as well as the buffer can (marks): `anchor()` of a
    /// position, `anchor_position()` back (`None`: gone). The default keeps the position as it is.
    fn anchor(&self, p: Position) -> Anchor {
        Anchor([p.line as u64, p.column as u64, 0])
    }
    fn anchor_position(&self, anchor: &Anchor) -> Option<Position> {
        let [line, column, _] = anchor.0;
        Some(Position::new(
            (line as usize).min(self.line_count().saturating_sub(1)),
            column as usize,
        ))
    }
    /// The same for a whole line (:g marks lines, then runs a command on each): `line_of_anchor()`
    /// is the line it is on now, `None` when it was removed. The default goes by `anchor()`.
    fn line_anchor(&self, line: usize) -> Anchor {
        self.anchor(Position::new(line, 0))
    }
    fn line_of_anchor(&self, anchor: &Anchor) -> Option<usize> {
        self.anchor_position(anchor).map(|p| p.line)
    }
}
