//! The terminal emulator of the Code mode's terminal panel (docs/CODE-TERMINAL.md), ported from
//! `src/core/term`: an xterm-compatible VT parser and screen model, GUI-free and I/O-free.
//!
//! * [`cell`]: [`Color`], [`Pen`], [`Cell`], [`Line`] — a grid position (a code point or a
//!   cluster, its width, colours, attributes, hyperlink) and a line of them;
//! * [`char_width`]: the columns a code point takes (wcwidth()'s: East Asian Wide and Fullwidth 2,
//!   combining marks 0);
//! * [`Parser`]: bytes → print / execute / ESC / CSI / OSC actions (Williams' DEC state machine;
//!   UTF-8 decoded in the ground state, split reads and invalid bytes handled);
//! * [`Screen`]: the main and the alternate screen, the main screen's scrollback, cursor, scroll
//!   region, tab stops, modes, character sets, which rows changed;
//! * [`Terminal`]: Parser + Screen + what the sequences mean; replies to the program's queries,
//!   bell, title (OSC 0/2), working directory (OSC 7), hyperlinks (OSC 8) as [`Event`]s; OSC 52 —
//!   the clipboard — ignored;
//! * [`keys`]: encode_key / encode_paste / encode_text / encode_focus / encode_mouse: the input the
//!   program gets for a key (Qt's key codes), a paste, a mouse event;
//! * [`screentext`]: logical_line(), find_text(): rows joined where the text wrapped, mapped back
//!   to cells — the scrollback's search;
//! * [`links`]: find_links(), resolve_path(): URLs and file paths (path:line:column) in the output
//!   that no OSC 8 marked.
//!
//! Grid positions are rows and columns of cells (no text offsets); positions in text (a logical
//! line's, a link's) are UTF-8 byte offsets (docs/RUST.md R5).
//!
//! ## Against the C++ terminal
//!
//! The port's tests carry every row of `tst_term`, `tst_term_keys`, `tst_term_text` and
//! `tst_term_fuzz`; `scripts/term-differential.py` compares the whole state with the C++
//! terminal's on generated streams. Where it differs (each pinned by a test):
//!
//! * no I/O: the Qt signals are [`Event`]s, [`resolve_path`] asks the host whether a file is there;
//! * [`LogicalLine::index_at`] on an astral character's second cell gives the character's first
//!   byte (the C++ its low surrogate's index);
//! * a title cut at 256 UTF-16 units never splits a surrogate pair;
//! * OSC 7's `file:` URL is read by an own parser doing what `QUrl`'s strict mode does with the
//!   URLs shells send (and with generated garbage: no difference on 50 000 streams).

#![forbid(unsafe_code)]

pub mod cell;
mod charwidth;
mod charwidth_table;
pub mod keys;
pub mod links;
mod parser;
mod screen;
pub mod screentext;
mod terminal;

pub use cell::{Cell, Color, ColorKind, Line, Pen, attr};
pub use charwidth::char_width;
pub use keys::{
    MouseEvent, MouseEventKind, encode_focus, encode_key, encode_mouse, encode_paste, encode_text,
    mouse_wanted,
};
pub use links::{LinkKind, TextLink, clean_path, find_links, link_at, resolve_path};
pub use parser::{CsiParams, Parser, ParserHandler};
pub use screen::{Charset, CursorShape, Screen};
pub use screentext::{CellPos, LogicalLine, TextRange, find_text, logical_line};
pub use terminal::{Event, InputModes, MouseTracking, Terminal};
