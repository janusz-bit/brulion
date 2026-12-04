//! The terminal's screen model: the grid of the main and the alternate screen, the main screen's
//! scrollback, the cursor and the modes that change how characters land — the operations the
//! escape sequences name ([`crate::Terminal`] translates them), each on the active screen. No
//! parsing here.
//!
//! Rows and columns are 0-based here (the sequences' parameters are 1-based: Terminal converts).
//! `line_at(i)` spans the scrollback and the screen: -history_size() … -1 the scrollback (oldest
//! first), 0 … rows() - 1 the screen. Only the main screen has a scrollback; lines scroll into it
//! when they leave the top of a scroll region that starts at the top of the screen.

use std::collections::HashMap;

use crate::cell::{Cell, Line, Pen, attr};
use crate::charwidth::char_width;

/// Sizes beyond any real window (8 MB of cells a screen at most).
const MAX_COLUMNS: i32 = 1000;
const MAX_ROWS: i32 = 500;
/// Combining marks one cell keeps (UTF-16 units, as the C++ screen counts them): a stream of them
/// cannot grow a cell without end.
const MAX_CLUSTER_LENGTH: usize = 32;
const MAX_LINKS: usize = 4096;
/// The longest hyperlink URI (UTF-16 units).
const MAX_LINK_LENGTH: usize = 2048;

/// What the cursor looks like (DECSCUSR).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CursorShape {
    #[default]
    Block,
    Underline,
    Bar,
}

/// The 94-character sets the screen can map printable ASCII through (G0 / G1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Charset {
    #[default]
    Ascii,
    DecSpecialGraphics,
    Uk,
}

fn units(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// A half of a wide character that lost its other half: a space with the same colours.
fn orphan(line: &mut Line, column: usize) {
    let cell = &mut line.cells[column];
    if cell.attrs & attr::CLUSTER != 0 {
        line.clusters.remove(&column);
    }
    cell.ch = ' ';
    cell.attrs &= !(attr::WIDE | attr::CLUSTER);
}

/// The cells of `line` cut or padded to `columns`.
fn resize_line(line: &mut Line, columns: usize) {
    if columns < line.cells.len() {
        if line.cells[columns - 1].is_wide() {
            orphan(line, columns - 1);
        }
        line.clusters.retain(|&k, _| k < columns);
    }
    line.cells.resize(columns, Cell::default());
}

/// The DEC Special Graphics character for `cp` (0x5f-0x7e), else `cp`.
fn dec_special_graphics(cp: char) -> char {
    const TABLE: [char; 32] = [
        '\u{00A0}', // _  blank
        '\u{25C6}', // `  diamond
        '\u{2592}', // a  checkerboard
        '\u{2409}', // b  HT
        '\u{240C}', // c  FF
        '\u{240D}', // d  CR
        '\u{240A}', // e  LF
        '\u{00B0}', // f  degree
        '\u{00B1}', // g  plus-minus
        '\u{2424}', // h  NL
        '\u{240B}', // i  VT
        '\u{2518}', // j  lower right corner
        '\u{2510}', // k  upper right corner
        '\u{250C}', // l  upper left corner
        '\u{2514}', // m  lower left corner
        '\u{253C}', // n  crossing lines
        '\u{23BA}', // o  scan line 1
        '\u{23BB}', // p  scan line 3
        '\u{2500}', // q  horizontal line (scan line 5)
        '\u{23BC}', // r  scan line 7
        '\u{23BD}', // s  scan line 9
        '\u{251C}', // t  left tee
        '\u{2524}', // u  right tee
        '\u{2534}', // v  bottom tee
        '\u{252C}', // w  top tee
        '\u{2502}', // x  vertical line
        '\u{2264}', // y  less or equal
        '\u{2265}', // z  greater or equal
        '\u{03C0}', // {  pi
        '\u{2260}', // |  not equal
        '\u{00A3}', // }  pound
        '\u{00B7}', // ~  centred dot
    ];
    match cp as u32 {
        c @ 0x5f..=0x7e => TABLE[(c - 0x5f) as usize],
        _ => cp,
    }
}

/// An emoji as clusters join them (Extended_Pictographic, as far as a terminal meets it).
fn is_pictographic(cp: char) -> bool {
    matches!(cp as u32, 0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2300..=0x23FF | 0x2B00..=0x2BFF)
}

fn is_regional_indicator(cp: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&cp)
}

fn is_skin_tone(cp: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&cp)
}

#[derive(Debug, Clone, Copy, Default)]
struct CursorState {
    row: usize,
    column: usize,
    pending_wrap: bool,
    origin_mode: bool,
    /// SO: G1 in GL.
    shifted: bool,
    g0: Charset,
    g1: Charset,
    pen: Pen,
}

/// The screen model (see the module's documentation).
#[derive(Debug, Clone)]
pub struct Screen {
    columns: usize,
    rows: usize,
    main_lines: Vec<Line>,
    alt_lines: Vec<Line>,
    alternate: bool,

    // The scrollback: a ring of history_limit lines, history_start the oldest.
    history: Vec<Line>,
    history_start: usize,
    history_count: usize,
    history_limit: usize,
    /// (What history_line() gives out of range.)
    empty: Line,

    cursor: CursorState,
    saved_main: CursorState,
    saved_alt: CursorState,
    has_saved_main: bool,
    has_saved_alt: bool,
    cursor_visible: bool,
    cursor_shape: CursorShape,
    cursor_blinking: bool,
    auto_wrap: bool,
    grapheme_clusters: bool,
    /// The last code point print() had, joined or not, and whether the cell before the cursor is a
    /// regional indicator waiting for its pair (grapheme_clusters).
    previous: char,
    flag_open: bool,
    insert_mode: bool,
    new_line_mode: bool,
    reverse_video: bool,
    reflow: bool,
    top: usize,
    bottom: usize,
    tab_stops: Vec<bool>,

    /// The last printed character (REP).
    last_char: Option<char>,

    links: Vec<String>,

    dirty: Vec<bool>,
    all_dirty: bool,
    any_dirty: bool,
    scrolled_into_history: usize,
}

impl Default for Screen {
    fn default() -> Self {
        Screen::new(80, 24, 5000)
    }
}

impl Screen {
    pub fn new(columns: i32, rows: i32, scrollback_limit: i32) -> Self {
        let columns = columns.clamp(1, MAX_COLUMNS) as usize;
        let rows = rows.clamp(1, MAX_ROWS) as usize;
        let mut s = Screen {
            columns,
            rows,
            main_lines: Vec::new(),
            alt_lines: Vec::new(),
            alternate: false,
            history: Vec::new(),
            history_start: 0,
            history_count: 0,
            history_limit: scrollback_limit.max(0) as usize,
            empty: Line::default(),
            cursor: CursorState::default(),
            saved_main: CursorState::default(),
            saved_alt: CursorState::default(),
            has_saved_main: false,
            has_saved_alt: false,
            cursor_visible: true,
            cursor_shape: CursorShape::Block,
            cursor_blinking: true,
            auto_wrap: true,
            grapheme_clusters: false,
            previous: '\0',
            flag_open: false,
            insert_mode: false,
            new_line_mode: false,
            reverse_video: false,
            reflow: true,
            top: 0,
            bottom: rows - 1,
            tab_stops: Vec::new(),
            last_char: None,
            links: Vec::new(),
            dirty: vec![false; rows],
            all_dirty: true,
            any_dirty: true,
            scrolled_into_history: 0,
        };
        let blank = s.blank_line();
        s.main_lines = vec![blank.clone(); rows];
        s.alt_lines = vec![blank; rows];
        s.reset_tab_stops(0);
        s
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    // ---- Content ----------------------------------------------------------------------------

    fn active_lines(&self) -> &Vec<Line> {
        if self.alternate {
            &self.alt_lines
        } else {
            &self.main_lines
        }
    }

    fn active_lines_mut(&mut self) -> &mut Vec<Line> {
        if self.alternate {
            &mut self.alt_lines
        } else {
            &mut self.main_lines
        }
    }

    fn cursor_line(&mut self) -> &mut Line {
        let row = self.cursor.row;
        &mut self.active_lines_mut()[row]
    }

    /// Row `row` (0 … rows() - 1) of the active screen.
    pub fn line(&self, row: usize) -> &Line {
        &self.active_lines()[row]
    }

    /// Lines in the scrollback (0 while the alternate screen is shown: it has none).
    pub fn history_size(&self) -> usize {
        if self.alternate {
            0
        } else {
            self.history_count
        }
    }

    /// The scrollback's line `index`, 0 the oldest.
    pub fn history_line(&self, index: usize) -> &Line {
        if self.alternate || index >= self.history_count {
            return &self.empty;
        }
        &self.history[(self.history_start + index) % self.history.len()]
    }

    /// -history_size() … -1: the scrollback; 0 … rows() - 1: the screen.
    pub fn line_at(&self, index: isize) -> &Line {
        if index < 0 {
            let i = self.history_size() as isize + index;
            if i < 0 {
                return &self.empty;
            }
            self.history_line(i as usize)
        } else {
            self.line(index as usize)
        }
    }

    pub fn scrollback_limit(&self) -> usize {
        self.history_limit
    }

    /// Fewer lines drop the oldest.
    pub fn set_scrollback_limit(&mut self, lines: i32) {
        let lines = lines.max(0) as usize;
        if lines == self.history_limit {
            return;
        }
        let keep = lines.min(self.history_count);
        let mut kept = Vec::with_capacity(keep);
        for i in self.history_count - keep..self.history_count {
            let at = (self.history_start + i) % self.history.len();
            kept.push(std::mem::take(&mut self.history[at]));
        }
        self.history = kept;
        self.history_start = 0;
        self.history_count = keep;
        self.history_limit = lines;
        self.mark_all_dirty();
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
        self.history_start = 0;
        self.history_count = 0;
        self.mark_all_dirty();
    }

    /// The user's "Clear" (the panel's menu): the scrollback goes and, on the main screen, the
    /// rows above the cursor's — the cursor's row (the prompt being typed) becomes the first, the
    /// rows below it are blanked. The alternate screen (a full-screen program draws it) stays.
    pub fn clear_keeping_cursor_line(&mut self) {
        self.clear_history();
        if self.alternate {
            return;
        }
        let row = self.cursor.row;
        if row > 0 {
            // The cursor's row and the rows under it move up; what scrolled out above is gone.
            for i in 0..self.rows - row {
                self.main_lines[i] = std::mem::take(&mut self.main_lines[i + row]);
            }
            self.cursor.row = 0;
            if self.has_saved_main {
                self.saved_main.row = self.saved_main.row.saturating_sub(row);
            }
        }
        for i in 1..self.rows {
            let line = &mut self.main_lines[i];
            line.cells.clear();
            line.cells.resize(self.columns, Cell::default());
            line.clusters.clear();
            line.wrapped = false;
        }
        self.main_lines[0].wrapped = false;
        self.mark_all_dirty();
    }

    /// The text of line_at(index) without trailing spaces.
    pub fn line_text(&self, index: isize) -> String {
        self.line_at(index).trimmed_text()
    }

    /// The screen's text, rows joined with "\n", trailing spaces of each row dropped.
    pub fn text(&self) -> String {
        (0..self.rows)
            .map(|r| self.line(r).trimmed_text())
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ---- Cursor and pen ---------------------------------------------------------------------

    pub fn cursor_row(&self) -> usize {
        self.cursor.row
    }

    pub fn cursor_column(&self) -> usize {
        self.cursor.column
    }

    /// A character was printed in the last column and the next one wraps first (DECAWM).
    pub fn pending_wrap(&self) -> bool {
        self.cursor.pending_wrap
    }

    pub fn cursor_visible(&self) -> bool {
        self.cursor_visible
    }

    pub fn set_cursor_visible(&mut self, visible: bool) {
        self.cursor_visible = visible;
    }

    pub fn cursor_shape(&self) -> CursorShape {
        self.cursor_shape
    }

    pub fn cursor_blinking(&self) -> bool {
        self.cursor_blinking
    }

    pub fn set_cursor_style(&mut self, shape: CursorShape, blinking: bool) {
        self.cursor_shape = shape;
        self.cursor_blinking = blinking;
    }

    pub fn pen(&self) -> &Pen {
        &self.cursor.pen
    }

    pub fn pen_mut(&mut self) -> &mut Pen {
        &mut self.cursor.pen
    }

    // ---- Modes ------------------------------------------------------------------------------

    pub fn auto_wrap(&self) -> bool {
        self.auto_wrap
    }

    pub fn set_auto_wrap(&mut self, on: bool) {
        self.auto_wrap = on;
        if !on {
            self.cursor.pending_wrap = false;
        }
    }

    /// Mode 2027, grapheme clusters (kitty's, WezTerm's, foot's): emoji joined by ZERO WIDTH
    /// JOINER, a flag's two regional indicators and a skin tone after an emoji join the cell before
    /// them — one character's columns. Off (the default) every code point counts as wcwidth()
    /// says.
    pub fn grapheme_clusters(&self) -> bool {
        self.grapheme_clusters
    }

    pub fn set_grapheme_clusters(&mut self, on: bool) {
        self.grapheme_clusters = on;
    }

    pub fn origin_mode(&self) -> bool {
        self.cursor.origin_mode
    }

    /// DECOM: the cursor's row counts from the scroll region's top and stays inside it; homes it.
    pub fn set_origin_mode(&mut self, on: bool) {
        self.cursor.origin_mode = on;
        self.move_to(0, 0);
    }

    pub fn insert_mode(&self) -> bool {
        self.insert_mode
    }

    pub fn set_insert_mode(&mut self, on: bool) {
        self.insert_mode = on;
    }

    /// LNM: a line feed also returns the carriage.
    pub fn new_line_mode(&self) -> bool {
        self.new_line_mode
    }

    pub fn set_new_line_mode(&mut self, on: bool) {
        self.new_line_mode = on;
    }

    /// DECSCNM: the default colours swapped on the whole screen.
    pub fn reverse_video(&self) -> bool {
        self.reverse_video
    }

    pub fn set_reverse_video(&mut self, on: bool) {
        if self.reverse_video == on {
            return;
        }
        self.reverse_video = on;
        self.mark_all_dirty();
    }

    pub fn alternate_screen(&self) -> bool {
        self.alternate
    }

    /// Switches between the main and the alternate screen (?47, ?1047). `clear_alternate` clears
    /// the alternate screen first when entering it, or when leaving it (?1047).
    pub fn set_alternate_screen(&mut self, on: bool, clear_alternate: bool) {
        if on == self.alternate {
            return;
        }
        if clear_alternate {
            let blank = self.blank_line();
            for line in &mut self.alt_lines {
                *line = blank.clone();
            }
        }
        self.alternate = on;
        self.cursor.row = self.cursor.row.min(self.rows - 1);
        self.cursor.pending_wrap = false;
        self.mark_all_dirty();
    }

    pub fn scroll_top(&self) -> usize {
        self.top
    }

    pub fn scroll_bottom(&self) -> usize {
        self.bottom
    }

    /// DECSTBM with 0-based rows (bottom inclusive); an empty or inverted region is ignored.
    /// Homes the cursor.
    pub fn set_scroll_region(&mut self, top: i32, bottom: i32) {
        let top = top.max(0);
        let bottom = bottom.min(self.rows as i32 - 1);
        if top >= bottom {
            return;
        }
        self.top = top as usize;
        self.bottom = bottom as usize;
        self.move_to(0, 0);
    }

    /// G0 / G1 designation (ESC ( / ESC )) and SO / SI.
    pub fn designate_charset(&mut self, slot: u8, charset: Charset) {
        match slot {
            0 => self.cursor.g0 = charset,
            1 => self.cursor.g1 = charset,
            _ => {}
        }
    }

    pub fn shift_out(&mut self) {
        self.cursor.shifted = true;
    }

    pub fn shift_in(&mut self) {
        self.cursor.shifted = false;
    }

    fn map_charset(&self, cp: char) -> char {
        if cp as u32 >= 0x80 {
            return cp;
        }
        match if self.cursor.shifted {
            self.cursor.g1
        } else {
            self.cursor.g0
        } {
            Charset::Ascii => cp,
            Charset::DecSpecialGraphics => dec_special_graphics(cp),
            Charset::Uk => {
                if cp == '#' {
                    '\u{00A3}'
                } else {
                    cp
                }
            }
        }
    }

    fn clamp_column(&self, column: i32) -> usize {
        column.clamp(0, self.columns as i32 - 1) as usize
    }

    fn mark_dirty(&mut self, row: usize) {
        self.dirty[row] = true;
        self.any_dirty = true;
    }

    fn mark_dirty_rows(&mut self, from: usize, to: usize) {
        for row in from..=to.min(self.rows - 1) {
            self.dirty[row] = true;
        }
        self.any_dirty = true;
    }

    // ---- What changed -----------------------------------------------------------------------

    /// The row's cells changed since clear_dirty() (the cursor's moves are not changes).
    pub fn is_row_dirty(&self, row: usize) -> bool {
        self.all_dirty || self.dirty[row]
    }

    pub fn any_dirty(&self) -> bool {
        self.any_dirty
    }

    /// Lines that went into the scrollback since clear_dirty() (a view scrolled back keeps
    /// showing the same lines by moving up as many).
    pub fn scrolled_into_history(&self) -> usize {
        self.scrolled_into_history
    }

    pub fn clear_dirty(&mut self) {
        self.dirty.fill(false);
        self.all_dirty = false;
        self.any_dirty = false;
        self.scrolled_into_history = 0;
    }

    pub fn mark_all_dirty(&mut self) {
        self.all_dirty = true;
        self.any_dirty = true;
    }

    // ---- Lines ------------------------------------------------------------------------------

    fn clear_line(columns: usize, pen: &Pen, line: &mut Line) {
        line.cells.clear();
        line.cells.resize(columns, Cell::blank(pen));
        line.clusters.clear();
        line.wrapped = false;
    }

    fn blank_line(&self) -> Line {
        Line {
            cells: vec![Cell::blank(&self.cursor.pen); self.columns],
            ..Line::default()
        }
    }

    fn push_history(&mut self, mut line: Line) {
        if self.history_limit == 0 {
            return;
        }
        // Trailing plain blanks are not kept (a wrapped line keeps them: its text goes on).
        if !line.wrapped {
            let mut n = line.cells.len();
            while n > 0 && line.cells[n - 1].is_plain_blank() {
                n -= 1;
            }
            if n < line.cells.len() {
                line.cells.truncate(n);
                if line.cells.capacity() > 2 * n + 16 {
                    line.cells.shrink_to_fit();
                }
            }
        }
        if self.history.len() < self.history_limit {
            self.history.push(line);
            self.history_count += 1;
        } else {
            self.history[self.history_start] = line;
            self.history_start = (self.history_start + 1) % self.history.len();
        }
        self.scrolled_into_history += 1;
    }

    fn take_newest_history(&mut self) -> Line {
        let at = (self.history_start + self.history_count - 1) % self.history.len();
        let line = std::mem::take(&mut self.history[at]);
        if self.history_start == 0 && at == self.history.len() - 1 {
            self.history.pop();
        } else {
            // A full ring: make it linear first, so the newest line is the last element.
            let mut linear = Vec::with_capacity(self.history_count - 1);
            for i in 0..self.history_count - 1 {
                let k = (self.history_start + i) % self.history.len();
                linear.push(std::mem::take(&mut self.history[k]));
            }
            self.history = linear;
            self.history_start = 0;
        }
        self.history_count -= 1;
        line
    }

    fn fix_wide_edges(line: &mut Line, from: usize, to: usize) {
        let size = line.cells.len();
        if from > 0 && from < size && line.cells[from].is_wide_tail() {
            orphan(line, from - 1);
        }
        if to > 0 && to < size && line.cells[to - 1].is_wide() && line.cells[to].is_wide_tail() {
            orphan(line, to);
        }
    }

    fn blank_cells(pen: &Pen, line: &mut Line, from: usize, to: usize) {
        let to = to.min(line.cells.len());
        if from >= to {
            return;
        }
        Self::fix_wide_edges(line, from, to);
        let blank = Cell::blank(pen);
        if from == 0 && to == line.cells.len() {
            line.clusters.clear();
        }
        for column in from..to {
            if line.cells[column].attrs & attr::CLUSTER != 0 && !line.clusters.is_empty() {
                line.clusters.remove(&column);
            }
            line.cells[column] = blank;
        }
    }

    fn write_cell(pen: &Pen, line: &mut Line, column: usize, cp: char, width: usize) {
        Self::fix_wide_edges(line, column, column + width);
        if line.cells[column].attrs & attr::CLUSTER != 0 {
            line.clusters.remove(&column);
        }
        let cell = Cell {
            ch: cp,
            fg: pen.fg,
            bg: pen.bg,
            attrs: pen.attrs & attr::ATTRIBUTE_MASK,
            link: pen.link,
        };
        line.cells[column] = cell;
        if width == 2 {
            line.cells[column].attrs |= attr::WIDE;
            if line.cells[column + 1].attrs & attr::CLUSTER != 0 {
                line.clusters.remove(&(column + 1));
            }
            let mut tail = line.cells[column];
            tail.ch = '\0';
            tail.attrs &= !(attr::WIDE | attr::CLUSTER);
            line.cells[column + 1] = tail;
        }
    }

    fn join_previous(&mut self, cp: char) {
        let column = if self.cursor.pending_wrap {
            self.cursor.column
        } else if self.cursor.column == 0 {
            return; // Nothing before it on this row: dropped.
        } else {
            self.cursor.column - 1
        };
        let row = self.cursor.row;
        let line = self.cursor_line();
        let mut column = column;
        if line.cells[column].is_wide_tail() && column > 0 {
            column -= 1;
        }
        let cell = line.cells[column];
        if cell.ch == '\0' {
            return;
        }
        let cluster = line.clusters.entry(column).or_default();
        if cell.attrs & attr::CLUSTER == 0 {
            cluster.clear();
            cluster.push(cell.ch);
            line.cells[column].attrs |= attr::CLUSTER;
        }
        if units(cluster) >= MAX_CLUSTER_LENGTH {
            return;
        }
        cluster.push(cp);
        self.mark_dirty(row);
    }

    /// `cp` joins the cell before it as grapheme_clusters says.
    fn joins_cluster(&mut self, cp: char) -> bool {
        let before = std::mem::replace(&mut self.previous, cp);
        if !self.grapheme_clusters {
            return false;
        }
        if is_regional_indicator(cp) {
            // (Pairs: the first opens a flag, the second closes it.)
            self.flag_open = !self.flag_open || !is_regional_indicator(before);
            return !self.flag_open;
        }
        self.flag_open = false;
        (before == '\u{200D}' && is_pictographic(cp))
            || (is_skin_tone(cp) && is_pictographic(before))
    }

    // ---- Printing and moving ----------------------------------------------------------------

    /// `cp` at the cursor through the active character set: a wide character takes two cells
    /// (wrapping first when only one is left), a zero-width one joins the cell before the cursor.
    pub fn print(&mut self, cp: char) {
        let mapped = self.map_charset(cp);
        let mut width = char_width(mapped);
        if self.joins_cluster(mapped) {
            width = 0;
        } else if self.flag_open {
            width = 2; // (a flag: two columns, as its emoji has)
        }
        if width == 0 {
            self.join_previous(mapped);
            return;
        }
        if width == 2 && self.columns < 2 {
            width = 1;
        }
        if self.cursor.pending_wrap {
            self.cursor_line().wrapped = true;
            self.cursor.column = 0;
            self.index();
        }
        if width == 2 && self.cursor.column == self.columns - 1 {
            if self.auto_wrap {
                // One cell left: it stays blank and the character goes to the next row.
                let (pen, column, columns, row) = (
                    self.cursor.pen,
                    self.cursor.column,
                    self.columns,
                    self.cursor.row,
                );
                let line = self.cursor_line();
                Self::blank_cells(&pen, line, column, columns);
                line.wrapped = true;
                self.mark_dirty(row);
                self.cursor.column = 0;
                self.index();
            } else {
                self.cursor.column = self.columns - 2;
            }
        }
        if self.insert_mode {
            self.insert_chars(width as i32);
        }
        let (pen, column) = (self.cursor.pen, self.cursor.column);
        Self::write_cell(&pen, self.cursor_line(), column, mapped, width);
        self.last_char = Some(cp);
        self.mark_dirty(self.cursor.row);
        self.cursor.column += width;
        if self.cursor.column >= self.columns {
            self.cursor.column = self.columns - 1;
            self.cursor.pending_wrap = self.auto_wrap;
        }
    }

    pub fn carriage_return(&mut self) {
        self.cursor.column = 0;
        self.cursor.pending_wrap = false;
    }

    pub fn backspace(&mut self) {
        self.cursor.pending_wrap = false;
        self.cursor.column = self.cursor.column.saturating_sub(1);
    }

    /// LF, VT, FF and IND: down a row, scrolling the region at its bottom (CR too in LNM).
    pub fn line_feed(&mut self) {
        self.index();
        if self.new_line_mode {
            self.carriage_return();
        }
    }

    /// IND without LNM's carriage return.
    pub fn index(&mut self) {
        self.cursor.pending_wrap = false;
        if self.cursor.row == self.bottom {
            self.scroll_region_up(self.top, self.bottom, 1);
        } else if self.cursor.row < self.rows - 1 {
            self.cursor.row += 1;
        }
    }

    /// RI: up a row, scrolling the region down at its top.
    pub fn reverse_index(&mut self) {
        self.cursor.pending_wrap = false;
        if self.cursor.row == self.top {
            self.scroll_region_down(self.top, self.bottom, 1);
        } else if self.cursor.row > 0 {
            self.cursor.row -= 1;
        }
    }

    /// NEL.
    pub fn next_line(&mut self) {
        self.carriage_return();
        self.index();
    }

    /// HT: to the next tab stop (or the last column), `count` times.
    pub fn tab(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        let mut n = 0;
        while n < count && self.cursor.column < self.columns - 1 {
            let mut column = self.cursor.column + 1;
            while column < self.columns - 1 && !self.tab_stops[column] {
                column += 1;
            }
            self.cursor.column = column;
            n += 1;
        }
    }

    /// CBT.
    pub fn back_tab(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        let mut n = 0;
        while n < count && self.cursor.column > 0 {
            let mut column = self.cursor.column - 1;
            while column > 0 && !self.tab_stops[column] {
                column -= 1;
            }
            self.cursor.column = column;
            n += 1;
        }
    }

    /// HTS.
    pub fn set_tab_stop(&mut self) {
        self.tab_stops[self.cursor.column] = true;
    }

    /// TBC: 0 the tab stop at the cursor, 3 every tab stop.
    pub fn clear_tab_stop(&mut self, mode: i32) {
        match mode {
            0 => self.tab_stops[self.cursor.column] = false,
            3 => self.tab_stops.fill(false),
            _ => {}
        }
    }

    fn reset_tab_stops(&mut self, from: usize) {
        self.tab_stops.resize(self.columns, false);
        for column in from..self.columns {
            self.tab_stops[column] = column > 0 && column % 8 == 0;
        }
    }

    /// CUP / HVP with 0-based coordinates (rows relative to the region in origin mode).
    pub fn move_to(&mut self, row: i32, column: i32) {
        self.move_to_row(row);
        self.move_to_column(column);
    }

    /// VPA with a 0-based row (relative to the region in origin mode).
    pub fn move_to_row(&mut self, row: i32) {
        self.cursor.pending_wrap = false;
        self.cursor.row = if self.cursor.origin_mode {
            (i64::from(row) + self.top as i64).clamp(self.top as i64, self.bottom as i64) as usize
        } else {
            row.clamp(0, self.rows as i32 - 1) as usize
        };
    }

    /// CHA / HPA with a 0-based column.
    pub fn move_to_column(&mut self, column: i32) {
        self.cursor.pending_wrap = false;
        self.cursor.column = self.clamp_column(column);
    }

    /// CUU (stopping at the region's top when the cursor is inside it).
    pub fn move_up(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        let limit = if self.cursor.row >= self.top {
            self.top
        } else {
            0
        };
        self.cursor.row = self
            .cursor
            .row
            .saturating_sub(count.max(0) as usize)
            .max(limit);
    }

    /// CUD (stopping at the region's bottom when the cursor is inside it).
    pub fn move_down(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        let limit = if self.cursor.row <= self.bottom {
            self.bottom
        } else {
            self.rows - 1
        };
        self.cursor.row = (self.cursor.row + count.max(0) as usize).min(limit);
    }

    /// CUF.
    pub fn move_forward(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        self.cursor.column = (self.cursor.column + count.max(0) as usize).min(self.columns - 1);
    }

    /// CUB.
    pub fn move_backward(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        self.cursor.column = self.cursor.column.saturating_sub(count.max(0) as usize);
    }

    // ---- Editing ----------------------------------------------------------------------------

    /// ED: 0 cursor to end, 1 start to cursor, 2 the screen, 3 the scrollback.
    pub fn erase_in_display(&mut self, mode: i32) {
        let (pen, columns, rows, row) = (self.cursor.pen, self.columns, self.rows, self.cursor.row);
        match mode {
            0 => {
                self.erase_in_line(0);
                for line in &mut self.active_lines_mut()[row + 1..rows] {
                    Self::blank_cells(&pen, line, 0, columns);
                    line.wrapped = false;
                }
                self.mark_dirty_rows(row, rows - 1);
            }
            1 => {
                for line in &mut self.active_lines_mut()[..row] {
                    Self::blank_cells(&pen, line, 0, columns);
                    line.wrapped = false;
                }
                self.erase_in_line(1);
                self.mark_dirty_rows(0, row);
            }
            2 => {
                for line in self.active_lines_mut() {
                    Self::blank_cells(&pen, line, 0, columns);
                    line.wrapped = false;
                }
                self.cursor.pending_wrap = false;
                self.mark_all_dirty();
            }
            3 => self.clear_history(),
            _ => {}
        }
    }

    /// EL: 0 cursor to end, 1 start to cursor, 2 the line.
    pub fn erase_in_line(&mut self, mode: i32) {
        let (pen, columns, column, row) = (
            self.cursor.pen,
            self.columns,
            self.cursor.column,
            self.cursor.row,
        );
        self.cursor.pending_wrap = false;
        let line = self.cursor_line();
        match mode {
            0 => {
                Self::blank_cells(&pen, line, column, columns);
                line.wrapped = false;
            }
            1 => Self::blank_cells(&pen, line, 0, column + 1),
            2 => {
                Self::blank_cells(&pen, line, 0, columns);
                line.wrapped = false;
            }
            _ => return,
        }
        self.mark_dirty(row);
    }

    /// ICH at the cursor.
    pub fn insert_chars(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        let (pen, columns, column, row) = (
            self.cursor.pen,
            self.columns,
            self.cursor.column,
            self.cursor.row,
        );
        let count = (count.max(0) as usize).min(columns - column);
        if count == 0 {
            return;
        }
        let line = self.cursor_line();
        // A wide character split by the insertion, or losing its right half off the end, goes.
        if line.cells[column].is_wide_tail() {
            orphan(line, column - 1);
            orphan(line, column);
        }
        let last_kept = columns as isize - count as isize - 1;
        if last_kept >= column as isize && line.cells[last_kept as usize].is_wide() {
            orphan(line, last_kept as usize);
        }
        line.cells[column..columns].rotate_right(count);
        line.cells[column..column + count].fill(Cell::blank(&pen));
        if !line.clusters.is_empty() {
            let moved: HashMap<usize, String> = line
                .clusters
                .drain()
                .filter_map(|(k, v)| {
                    let key = if k < column { k } else { k + count };
                    (key < columns).then_some((key, v))
                })
                .collect();
            line.clusters = moved;
        }
        self.mark_dirty(row);
    }

    /// DCH at the cursor.
    pub fn delete_chars(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        let (pen, columns, column, row) = (
            self.cursor.pen,
            self.columns,
            self.cursor.column,
            self.cursor.row,
        );
        let count = (count.max(0) as usize).min(columns - column);
        if count == 0 {
            return;
        }
        let line = self.cursor_line();
        if line.cells[column].is_wide_tail() {
            orphan(line, column - 1);
            orphan(line, column);
        }
        let end = column + count; // first cell kept after the deleted ones
        if end < columns && line.cells[end].is_wide_tail() {
            orphan(line, end);
        }
        if !line.clusters.is_empty() {
            let moved: HashMap<usize, String> = line
                .clusters
                .drain()
                .filter_map(|(k, v)| {
                    if k < column {
                        Some((k, v))
                    } else if k >= end {
                        Some((k - count, v))
                    } else {
                        None
                    }
                })
                .collect();
            line.clusters = moved;
        }
        line.cells[column..].rotate_left(count);
        let len = line.cells.len();
        line.cells[len - count..].fill(Cell::blank(&pen));
        self.mark_dirty(row);
    }

    /// ECH at the cursor.
    pub fn erase_chars(&mut self, count: i32) {
        self.cursor.pending_wrap = false;
        let (pen, columns, column, row) = (
            self.cursor.pen,
            self.columns,
            self.cursor.column,
            self.cursor.row,
        );
        let count = (count.max(0) as usize).min(columns - column);
        if count == 0 {
            return;
        }
        Self::blank_cells(&pen, self.cursor_line(), column, column + count);
        self.mark_dirty(row);
    }

    /// IL at the cursor's row, inside the scroll region only.
    pub fn insert_lines(&mut self, count: i32) {
        if self.cursor.row < self.top || self.cursor.row > self.bottom {
            return;
        }
        self.scroll_region_down(self.cursor.row, self.bottom, count);
        self.cursor.column = 0;
        self.cursor.pending_wrap = false;
    }

    /// DL at the cursor's row, inside the scroll region only.
    pub fn delete_lines(&mut self, count: i32) {
        if self.cursor.row < self.top || self.cursor.row > self.bottom {
            return;
        }
        // Deleted lines are gone: only lines scrolled off the top of the screen go into the
        // scrollback.
        let top = self.cursor.row;
        let bottom = self.bottom;
        let count = (count.max(0) as usize).min(bottom - top + 1);
        if count > 0 {
            let (pen, columns) = (self.cursor.pen, self.columns);
            let lines = self.active_lines_mut();
            lines[top..=bottom].rotate_left(count);
            for line in &mut lines[bottom + 1 - count..=bottom] {
                Self::clear_line(columns, &pen, line);
            }
            self.mark_dirty_rows(top, bottom);
        }
        self.cursor.column = 0;
        self.cursor.pending_wrap = false;
    }

    /// SU: the region's content up (into the scrollback when the region starts at the top).
    pub fn scroll_up(&mut self, count: i32) {
        self.scroll_region_up(self.top, self.bottom, count);
    }

    /// SD: the region's content down.
    pub fn scroll_down(&mut self, count: i32) {
        self.scroll_region_down(self.top, self.bottom, count);
    }

    fn scroll_region_up(&mut self, top: usize, bottom: usize, count: i32) {
        let count = (count.max(0) as usize).min(bottom - top + 1);
        if count == 0 {
            return;
        }
        let to_history = top == 0 && !self.alternate;
        if to_history {
            for i in 0..count {
                let line = std::mem::take(&mut self.main_lines[top + i]);
                self.push_history(line);
            }
        }
        let (pen, columns) = (self.cursor.pen, self.columns);
        let lines = self.active_lines_mut();
        lines[top..=bottom].rotate_left(count);
        for line in &mut lines[bottom + 1 - count..=bottom] {
            Self::clear_line(columns, &pen, line);
        }
        self.mark_dirty_rows(top, bottom);
    }

    fn scroll_region_down(&mut self, top: usize, bottom: usize, count: i32) {
        let count = (count.max(0) as usize).min(bottom - top + 1);
        if count == 0 {
            return;
        }
        let (pen, columns) = (self.cursor.pen, self.columns);
        let lines = self.active_lines_mut();
        lines[top..=bottom].rotate_right(count);
        for line in &mut lines[top..top + count] {
            Self::clear_line(columns, &pen, line);
        }
        self.mark_dirty_rows(top, bottom);
    }

    /// REP: the last printed character again `count` times.
    pub fn repeat_last(&mut self, count: i32) {
        let Some(cp) = self.last_char else {
            return;
        };
        let count = (count.max(0) as usize).min(self.columns * self.rows);
        for _ in 0..count {
            self.print(cp);
        }
    }

    /// DECALN: the screen full of 'E', margins reset, cursor home.
    pub fn alignment_test(&mut self) {
        self.top = 0;
        self.bottom = self.rows - 1;
        self.cursor.origin_mode = false;
        let e = Cell {
            ch: 'E',
            ..Cell::default()
        };
        let columns = self.columns;
        for line in self.active_lines_mut() {
            line.cells.clear();
            line.cells.resize(columns, e);
            line.clusters.clear();
            line.wrapped = false;
        }
        self.cursor.row = 0;
        self.cursor.column = 0;
        self.cursor.pending_wrap = false;
        self.mark_all_dirty();
    }

    // ---- State ------------------------------------------------------------------------------

    /// DECSC: position, pen, origin mode, pending wrap and character sets of the active screen.
    pub fn save_cursor(&mut self) {
        if self.alternate {
            self.saved_alt = self.cursor;
            self.has_saved_alt = true;
        } else {
            self.saved_main = self.cursor;
            self.has_saved_main = true;
        }
    }

    /// DECRC (home with the default pen when nothing was saved).
    pub fn restore_cursor(&mut self) {
        let has = if self.alternate {
            self.has_saved_alt
        } else {
            self.has_saved_main
        };
        self.cursor = if !has {
            CursorState::default()
        } else if self.alternate {
            self.saved_alt
        } else {
            self.saved_main
        };
        self.cursor.row = self.cursor.row.min(self.rows - 1);
        if self.cursor.column > self.columns - 1 {
            self.cursor.column = self.columns - 1;
            self.cursor.pending_wrap = false;
        }
        if !self.auto_wrap {
            self.cursor.pending_wrap = false;
        }
    }

    /// `lines` (the main or the alternate screen's) resized: cut or padded, rows taken off its top
    /// (into the main scrollback) or back from the scrollback. How far its content moved down
    /// (negative: up) — its cursors follow.
    fn resize_screen(
        &mut self,
        main: bool,
        cursor_row: usize,
        columns: usize,
        rows: usize,
        old_rows: usize,
    ) -> isize {
        let mut lines = std::mem::take(if main {
            &mut self.main_lines
        } else {
            &mut self.alt_lines
        });
        for line in &mut lines {
            resize_line(line, columns);
        }
        let mut shift = 0;
        if rows < old_rows {
            // The cursor's row stays on the screen: the rows above it go first (into the main
            // screen's scrollback), else the rows below.
            let up = (cursor_row + 1).saturating_sub(rows);
            let gone: Vec<Line> = lines.drain(..up.min(lines.len())).collect();
            if main {
                for line in gone {
                    self.push_history(line);
                }
            }
            lines.truncate(rows);
            shift = -(up as isize);
        } else if rows > old_rows {
            let mut pulled = 0;
            if main && !self.alternate {
                let want = rows - old_rows;
                while pulled < want && self.history_count > 0 {
                    let mut line = self.take_newest_history();
                    resize_line(&mut line, columns);
                    lines.insert(0, line);
                    pulled += 1;
                }
            }
            let blank = self.blank_line();
            lines.resize(rows, blank);
            shift = pulled as isize;
        }
        if main {
            self.main_lines = lines;
        } else {
            self.alt_lines = lines;
        }
        shift
    }

    /// New size. Another width on the main screen reflows it (reflow(), the default): the lines of
    /// the scrollback and the screen are wrapped again at the new width — text that wrapped is
    /// joined, long lines wrap — and the cursor stays on its character. Otherwise (the alternate
    /// screen, reflow off, the height alone) content is kept, not reflowed: lines are cut or
    /// padded, the cursor is clamped; a shorter main screen pushes its top rows into the
    /// scrollback when the cursor would fall off, a taller one takes lines back from it. Margins
    /// reset, both screens' saved cursors clamped.
    pub fn resize(&mut self, columns: i32, rows: i32) {
        let columns = columns.clamp(1, MAX_COLUMNS) as usize;
        let rows = rows.clamp(1, MAX_ROWS) as usize;
        if columns == self.columns && rows == self.rows {
            return;
        }
        let old_columns = self.columns;
        let old_rows = self.rows;
        let pen = self.cursor.pen;
        self.cursor.pen = Pen::default(); // new lines are plain blanks
        self.columns = columns;

        let main_cursor_row = if self.alternate {
            self.saved_main.row
        } else {
            self.cursor.row
        };
        let alt_cursor_row = if self.alternate {
            self.cursor.row
        } else {
            self.saved_alt.row
        };
        // Another width on the main screen: its text wrapped again (the cursor placed by
        // reflow_main).
        let reflowing = self.reflow && !self.alternate && columns != old_columns;
        let mut main_shift = 0;
        if reflowing {
            self.reflow_main(columns, rows);
        } else {
            main_shift = self.resize_screen(true, main_cursor_row, columns, rows, old_rows);
        }
        let alt_shift = self.resize_screen(false, alt_cursor_row, columns, rows, old_rows);
        self.rows = rows;

        let clamp_cursor = |c: &mut CursorState, shift: isize| {
            c.row = (c.row as isize + shift).clamp(0, rows as isize - 1) as usize;
            if c.column > columns - 1 {
                c.column = columns - 1;
            }
            c.pending_wrap = false;
        };
        if !reflowing {
            let shift = if self.alternate {
                alt_shift
            } else {
                main_shift
            };
            clamp_cursor(&mut self.cursor, shift);
        }
        clamp_cursor(&mut self.saved_main, main_shift);
        clamp_cursor(&mut self.saved_alt, alt_shift);
        self.cursor.pen = pen;

        self.top = 0;
        self.bottom = rows - 1;
        self.reset_tab_stops(old_columns);
        self.dirty = vec![false; rows];
        self.mark_all_dirty();
    }

    pub fn reflow(&self) -> bool {
        self.reflow
    }

    pub fn set_reflow(&mut self, on: bool) {
        self.reflow = on;
    }

    fn reflow_main(&mut self, columns: usize, rows: usize) {
        // Where the cursor and the saved cursor (DECSC) stand, as offsets in their lines of text.
        #[derive(Clone, Copy)]
        struct Tracker {
            /// Its row on the screen before (None: none).
            row: Option<usize>,
            offset: usize,
            line: Option<usize>,
            out_row: usize,
            out_column: usize,
            placed: bool,
        }
        let mut trackers = [
            Tracker {
                row: Some(self.cursor.row),
                offset: 0,
                line: None,
                out_row: 0,
                out_column: 0,
                placed: false,
            },
            Tracker {
                row: self.has_saved_main.then_some(self.saved_main.row),
                offset: 0,
                line: None,
                out_row: 0,
                out_column: 0,
                placed: false,
            },
        ];
        let states = [self.cursor, self.saved_main];

        // The scrollback and the screen as lines of text: rows joined where the text wrapped.
        // Blank rows under the cursors and the last text are left out (they are padding, not
        // lines).
        let mut last_row = self.cursor.row.max(trackers[1].row.unwrap_or(0));
        for row in (last_row + 1..self.rows).rev() {
            if self.main_lines[row]
                .cells
                .iter()
                .any(|c| !c.is_plain_blank())
            {
                last_row = row;
                break;
            }
        }
        let first_screen_row = self.history_count;
        let source: Vec<&Line> = (0..self.history_count)
            .map(|i| self.history_line(i))
            .chain(self.main_lines[..=last_row].iter())
            .collect();

        let mut logical: Vec<Line> = Vec::new();
        let mut open = false;
        for (i, row) in source.iter().enumerate() {
            if !open {
                logical.push(Line::default());
            }
            let index = logical.len() - 1;
            let into = &mut logical[index];
            let base = into.cells.len();
            let screen_row = i as isize - first_screen_row as isize;
            for (t, state) in trackers.iter_mut().zip(states.iter()) {
                if t.row.is_some_and(|r| r as isize == screen_row) {
                    t.line = Some(index);
                    t.offset = base + state.column + usize::from(state.pending_wrap);
                }
            }
            let mut take = row.cells.len();
            // The blank a wide character left at the margin when it wrapped is no text of the line.
            if row.wrapped
                && take > 0
                && i + 1 < source.len()
                && row.cells[take - 1].is_plain_blank()
                && source[i + 1].cells.first().is_some_and(Cell::is_wide)
            {
                take -= 1;
            }
            into.cells.extend_from_slice(&row.cells[..take]);
            for (&k, v) in &row.clusters {
                if k < take {
                    into.clusters.insert(base + k, v.clone());
                }
            }
            open = row.wrapped;
        }

        // Wrapped again at the new width.
        let mut rows_out: Vec<Line> = Vec::new();
        for (index, line) in logical.iter().enumerate() {
            let mut end = line.cells.len();
            while end > 0 && line.cells[end - 1].is_plain_blank() {
                end -= 1;
            }
            let mut pos = 0;
            loop {
                let mut row = Line {
                    cells: Vec::with_capacity(columns),
                    ..Line::default()
                };
                let start = pos;
                while pos < end && row.cells.len() < columns {
                    let cell = line.cells[pos];
                    if cell.is_wide_tail() {
                        pos += 1; // (its head took it along, or lost it)
                        continue;
                    }
                    if cell.is_wide() {
                        if columns < 2 {
                            let mut blank = cell;
                            blank.ch = ' ';
                            blank.attrs &= !(attr::WIDE | attr::CLUSTER);
                            row.cells.push(blank);
                            pos += 2;
                            continue;
                        }
                        // A wide character that does not fit wraps first, the last cell left blank.
                        if row.cells.len() == columns - 1 {
                            break;
                        }
                        if cell.attrs & attr::CLUSTER != 0 {
                            row.clusters.insert(
                                row.cells.len(),
                                line.clusters.get(&pos).cloned().unwrap_or_default(),
                            );
                        }
                        row.cells.push(cell);
                        let mut tail = line.cells.get(pos + 1).copied().unwrap_or_default();
                        tail.ch = '\0';
                        row.cells.push(tail);
                        pos += 2;
                        continue;
                    }
                    if cell.attrs & attr::CLUSTER != 0 {
                        row.clusters.insert(
                            row.cells.len(),
                            line.clusters.get(&pos).cloned().unwrap_or_default(),
                        );
                    }
                    row.cells.push(cell);
                    pos += 1;
                }
                for (k, t) in trackers.iter_mut().enumerate() {
                    if t.line != Some(index) || t.placed || !(t.offset < pos || pos >= end) {
                        continue;
                    }
                    // (The cursor may stand after the text: on this row, or the rows it would
                    // fill — made for it; the saved one stays at this row's end.)
                    let mut column = t.offset as isize - start as isize;
                    let mut extra_rows = 0;
                    while column >= columns as isize && pos >= end && k == 0 {
                        column -= columns as isize;
                        extra_rows += 1;
                    }
                    t.out_row = rows_out.len() + extra_rows;
                    t.out_column = column.clamp(0, columns as isize - 1) as usize;
                    t.placed = true;
                }
                row.wrapped = pos < end;
                row.cells.resize(columns, Cell::default());
                rows_out.push(row);
                if pos >= end {
                    break;
                }
            }
            if trackers[0].line == Some(index) {
                while rows_out.len() <= trackers[0].out_row {
                    rows_out.push(self.blank_line());
                }
            }
        }

        // The screen: the cursor on the row it was on, moved down by as many rows as the text
        // above it grew (blank rows under it take them; more push the top rows into the
        // scrollback), up when the rows under it would not fit; above the screen, the scrollback.
        let cursor = trackers[0];
        let total = rows_out.len() as isize;
        let grown = cursor.out_row as isize - (self.history_count + self.cursor.row) as isize;
        let below = (total - 1 - cursor.out_row as isize).min(rows as isize - 1);
        let cursor_row = (self.cursor.row as isize + grown.max(0))
            .clamp(0, (rows as isize - 1 - below.max(0)).max(0));
        let top = (cursor.out_row as isize - cursor_row).max(0) as usize;
        self.clear_history();
        let mut rows_out = rows_out.into_iter();
        for _ in 0..top {
            if let Some(line) = rows_out.next() {
                self.push_history(line);
            }
        }
        self.main_lines.clear();
        self.main_lines.extend(rows_out.take(rows));
        let blank = self.blank_line();
        self.main_lines.resize(rows, blank);
        self.cursor.row =
            (cursor.out_row as isize - top as isize).clamp(0, rows as isize - 1) as usize;
        self.cursor.column = cursor.out_column;
        self.cursor.pending_wrap = false;
        let saved = trackers[1];
        if saved.placed {
            // (resize() clamps it to the screen afterwards.)
            self.saved_main.row = (saved.out_row as isize - top as isize).max(0) as usize;
            self.saved_main.column = saved.out_column;
            self.saved_main.pending_wrap = false;
        }
        self.scrolled_into_history = 0;
    }

    /// RIS's part: both screens cleared, modes and cursor to their defaults (the scrollback stays).
    pub fn reset(&mut self) {
        self.cursor = CursorState::default();
        self.saved_main = CursorState::default();
        self.saved_alt = CursorState::default();
        self.has_saved_main = false;
        self.has_saved_alt = false;
        self.cursor_visible = true;
        self.cursor_shape = CursorShape::Block;
        self.cursor_blinking = true;
        self.auto_wrap = true;
        self.grapheme_clusters = false;
        self.previous = '\0';
        self.flag_open = false;
        self.insert_mode = false;
        self.new_line_mode = false;
        self.reverse_video = false;
        self.alternate = false;
        self.top = 0;
        self.bottom = self.rows - 1;
        self.last_char = None;
        self.reset_tab_stops(0);
        let blank = self.blank_line();
        for line in self.main_lines.iter_mut().chain(self.alt_lines.iter_mut()) {
            *line = blank.clone();
        }
        self.mark_all_dirty();
    }

    /// DECSTR's part: modes and pen to their defaults, content kept.
    pub fn soft_reset(&mut self) {
        self.cursor_visible = true;
        self.auto_wrap = true;
        self.insert_mode = false;
        self.cursor.origin_mode = false;
        self.cursor.pen = Pen::default();
        self.cursor.shifted = false;
        self.cursor.g0 = Charset::Ascii;
        self.cursor.g1 = Charset::Ascii;
        self.cursor.pending_wrap = false;
        self.top = 0;
        self.bottom = self.rows - 1;
        if self.alternate {
            self.saved_alt = CursorState::default();
            self.has_saved_alt = false;
        } else {
            self.saved_main = CursorState::default();
            self.has_saved_main = false;
        }
    }

    // ---- Hyperlinks (OSC 8) -----------------------------------------------------------------

    /// The id of `uri` for Pen::link (0 when the table of 4096 links is full); the same URI gets
    /// the same id.
    pub fn hyperlink_id(&mut self, uri: &str) -> u16 {
        if uri.is_empty() || units(uri) > MAX_LINK_LENGTH {
            return 0;
        }
        if let Some(at) = self.links.iter().position(|l| l == uri) {
            return (at + 1) as u16;
        }
        if self.links.len() >= MAX_LINKS {
            return 0;
        }
        self.links.push(uri.to_owned());
        self.links.len() as u16
    }

    /// The URI of link `id` ("" for 0 or an unknown id).
    pub fn hyperlink(&self, id: u16) -> &str {
        if id == 0 {
            return "";
        }
        self.links
            .get(usize::from(id) - 1)
            .map_or("", String::as_str)
    }
}
