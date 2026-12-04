//! The terminal's cells and lines: what one grid position holds — a code point (or, with combining
//! marks joined to it, a short cluster kept by its line), its width, colours, attributes and
//! hyperlink — and a line of them.

use std::collections::HashMap;

/// A cell's colour: the default (the view's foreground or background), one of the 256 indexed
/// colours (0-15: the view's ANSI palette, 16-231: xterm's 6x6x6 cube, 232-255: its greys) or
/// 24-bit RGB. Four bytes: the kind in the top byte (the C++ `Color`'s layout, so `raw()` crosses
/// the bridge as it is).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Color(u32);

/// What a [`Color`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorKind {
    Default,
    Indexed,
    Rgb,
}

impl Color {
    pub const DEFAULT: Color = Color(0);

    pub const fn indexed(index: u8) -> Color {
        Color((1 << 24) | index as u32)
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color((2 << 24) | ((r as u32) << 16) | ((g as u32) << 8) | b as u32)
    }

    pub const fn from_raw(raw: u32) -> Color {
        Color(raw)
    }

    pub const fn kind(self) -> ColorKind {
        match self.0 >> 24 {
            1 => ColorKind::Indexed,
            2 => ColorKind::Rgb,
            _ => ColorKind::Default,
        }
    }

    pub const fn is_default(self) -> bool {
        self.0 == 0
    }

    /// The palette index (kind() == Indexed).
    pub const fn index(self) -> u8 {
        (self.0 & 0xff) as u8
    }

    /// 0xRRGGBB (kind() == Rgb).
    pub const fn rgb_value(self) -> u32 {
        self.0 & 0xff_ffff
    }

    pub const fn raw(self) -> u32 {
        self.0
    }
}

/// SGR attributes of a cell ([`Cell::attrs`], [`Pen::attrs`]) and the cell's own flags.
pub mod attr {
    pub const BOLD: u16 = 0x0001;
    pub const DIM: u16 = 0x0002;
    pub const ITALIC: u16 = 0x0004;
    pub const UNDERLINE: u16 = 0x0008;
    pub const DOUBLE_UNDERLINE: u16 = 0x0010;
    pub const BLINK: u16 = 0x0020;
    pub const INVERSE: u16 = 0x0040;
    pub const INVISIBLE: u16 = 0x0080;
    pub const STRIKETHROUGH: u16 = 0x0100;
    pub const OVERLINE: u16 = 0x0200;
    /// The SGR attributes (the rest are the cell's own flags).
    pub const ATTRIBUTE_MASK: u16 = 0x0fff;
    /// The cell holds the left half of a two-column character; the next cell is its right half
    /// (ch 0).
    pub const WIDE: u16 = 0x4000;
    /// More code points than `ch` (combining marks): [`super::Line::clusters`] holds the cell's
    /// whole text.
    pub const CLUSTER: u16 = 0x8000;
}

/// What printed characters get: the current SGR state and hyperlink.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pen {
    pub fg: Color,
    pub bg: Color,
    pub attrs: u16,
    /// The OSC 8 hyperlink ([`crate::Screen::hyperlink`]), 0: none.
    pub link: u16,
}

/// One grid position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// The code point; '\0' for the right half of a two-column character.
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    /// Attribute flags ([`attr`]).
    pub attrs: u16,
    /// The OSC 8 hyperlink, 0: none.
    pub link: u16,
}

impl Default for Cell {
    fn default() -> Self {
        Cell {
            ch: ' ',
            fg: Color::DEFAULT,
            bg: Color::DEFAULT,
            attrs: 0,
            link: 0,
        }
    }
}

impl Cell {
    /// A blank cell erased with `pen`'s background (xterm's "background colour erase").
    pub fn blank(pen: &Pen) -> Cell {
        Cell {
            bg: pen.bg,
            ..Cell::default()
        }
    }

    pub fn is_wide_tail(&self) -> bool {
        self.ch == '\0'
    }

    pub fn is_wide(&self) -> bool {
        self.attrs & attr::WIDE != 0
    }

    /// A space with default colours and nothing else: what trailing blanks of a line are.
    pub fn is_plain_blank(&self) -> bool {
        self.ch == ' '
            && self.fg.is_default()
            && self.bg.is_default()
            && self.attrs == 0
            && self.link == 0
    }
}

/// One line of the grid or of the scrollback. A scrollback line may be shorter than the screen
/// (trailing plain blanks are dropped) or longer (the screen got narrower since).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub cells: Vec<Cell>,
    /// The whole text of cells with [`attr::CLUSTER`] (a code point and the combining marks after
    /// it), by column.
    pub clusters: HashMap<usize, String>,
    /// The line goes on in the next one: the text wrapped at the right margin (copying joins
    /// them).
    pub wrapped: bool,
}

impl Line {
    /// The text of the cell at `column`: its cluster, its code point, "" for a wide character's
    /// right half.
    pub fn cell_text(&self, column: usize) -> String {
        let Some(cell) = self.cells.get(column) else {
            return String::new();
        };
        if cell.ch == '\0' {
            return String::new();
        }
        if cell.attrs & attr::CLUSTER != 0
            && let Some(cluster) = self.clusters.get(&column)
        {
            return cluster.clone();
        }
        cell.ch.to_string()
    }

    /// The text of columns `[from, to)` — wide characters' right halves skipped, trailing spaces
    /// kept.
    pub fn text(&self, from: usize, to: usize) -> String {
        let to = to.min(self.cells.len());
        let mut out = String::with_capacity(to.saturating_sub(from));
        for column in from..to {
            let cell = &self.cells[column];
            if cell.ch == '\0' {
                continue;
            }
            if cell.attrs & attr::CLUSTER != 0
                && let Some(cluster) = self.clusters.get(&column)
            {
                out.push_str(cluster);
                continue;
            }
            out.push(cell.ch);
        }
        out
    }

    /// The text of the whole line without trailing spaces.
    pub fn trimmed_text(&self) -> String {
        let mut out = self.text(0, self.cells.len());
        let end = out.trim_end_matches(' ').len();
        out.truncate(end);
        out
    }
}
