//! Shared UI-free theme tokens, theme pages controller, diff/text/date/JS helpers, and memory
//! policy — the Rust port of `src/app/ui/` (`themepalette`, `diffhelper`, `texthelper`,
//! `dateshelper`, `memorypolicy`, `jshelper`) and `src/app/shell/themepages.*` (docs/RUST.md
//! Phase 7).
//!
//! No Qt, no QML, no async runtime, no I/O of its own (R7): the same crate powers Tauri v2 CSS
//! custom properties, the browser WASM build, and transitional Qt facades.
//!
//! | Module | C++ source | What |
//! |---|---|---|
//! | [`palette`] | `ui/themepalette.{h,cpp}` | Nocny 2 & classic surfaces, WCAG 2 accent derivation, semantic roles & syntax colours, modal scrim, overrides, [`palette::ThemeColors`], CSS custom properties, Polish font family filter |
//! | [`themepages`] | `shell/themepages.{h,cpp}` | [`themepages::ThemePages`] controller over [`themepages::ThemePagesHost`]: `#motyw`/`#theme` listing, swatches, notebook vs device-only pick, missing/rename tracking, live apply, export, translated issue descriptions |
//! | [`diff`] | `ui/diffhelper.{h,cpp}` | Myers O(ND) diff, line diff, unified & split & view rows with context collapsing and word-level segments, diff stats, two-way conflict hunks & EOL-preserving resolution, HTML segment markup |
//! | [`text`] | `ui/texthelper.{h,cpp}` | Diacritic folding, fzf-like fuzzy matching & ranking (UTF-8 byte offsets, R5), match markup, shortcut key caps, link hover & find highlight, coloured highlights, page icons |
//! | [`dates`] | `ui/dateshelper.{h,cpp}` | Natural-language date parsing, human/short/long formatting, recurrence rules & next occurrences, localised names, 42-cell month grids, date/time arithmetic & lenient time normalizer |
//! | [`memory`] | `ui/memorypolicy.{h,cpp}`, `memoryhost.h` | Pure state machine for memory conservation: away/idle/release timers as explicit monotonic deadlines, low-memory handling, host cache release events |
//! | [`js`] | `ui/jshelper.{h,cpp}` | Pure string, number, regular expression, list, map, and JSON stringify helpers |
//!
//! # Differences from the C++ (pinned by tests)
//!
//! * **UTF-8 byte offsets (R5):** [`text::fuzzy_match`], [`text::mark_matches_html`],
//!   [`text::set_highlight`], [`dates::NaturalDateResult`], and [`js::index_of`] / [`js::search`]
//!   report byte offsets; character-indexed JS string slicing ([`js::slice`], [`js::substring`],
//!   [`js::char_at`], [`js::pad_start`], [`js::pad_end`]) counts Unicode scalar values so it never
//!   splits a multi-byte character.
//! * **No global singletons or timers (R7):** [`palette::ThemeOverrides`] is a value passed into
//!   [`palette::ThemeColors`]; [`dates::DatesHelper`] takes its clock from the host instead of
//!   reading the system clock or owning a `QTimer`; [`memory::MemoryPolicy`] exposes timer
//!   deadlines driven by the host's monotonic clock.
//! * **Interface texts (R12):** [`themepages::issue_text`] uses `tr!` in the C++ context
//!   `"brulion::shell::ThemePages"` with exact source strings; texts stay English unless a
//!   translator is installed.

#![forbid(unsafe_code)]

pub mod dates;
pub mod diff;
pub mod js;
pub mod memory;
pub mod palette;
pub mod text;
pub mod themepages;
