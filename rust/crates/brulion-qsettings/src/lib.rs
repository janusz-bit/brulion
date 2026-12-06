//! `QSettings`' INI dialect, read and written byte for byte — the app's settings file
//! (`Brulion/Brulion.ini`, `Brulion-<profile>/Brulion.ini`), which the app writes and
//! `brulion-cli` reads (docs/RUST.md R8, "What replaces what": `QSettings`), ported from Qt 6's
//! `qsettings.cpp` as its author remembers it (see "Against Qt itself": golden files written by a
//! real `QSettings` decide).
//!
//! | Module | Qt | What |
//! |---|---|---|
//! | [`value`] | `QVariant` | [`Value`]: the variants a settings file holds and `toInt()`, `toBool()`, `toStringList()` … on them |
//! | [`ini`] | `iniEscapedKey`, `iniUnescapedKey`, `iniEscapedString`, `iniEscapedStringList`, `iniUnescapedStringList`, `variantToString`, `stringToVariant`, `stringListToVariantList` | the escapes and the text of values |
//! | [`stream`] (private) | `QDataStream` (Qt 4.0) | the bytes inside `@Variant(…)` |
//! | [`settings`] | `QConfFileSettingsPrivate` | [`Settings`]: [`Settings::parse`] a file, [`Settings::value`], [`Settings::set`], [`Settings::remove`], [`Settings::to_bytes`] |
//! | [`paths`] | `QSettings`' default paths, `QStandardPaths::GenericConfigLocation` | [`settings_file`], [`settings_files`] as a pure function of [`Platform`] and [`Environment`] |
//!
//! # The format
//!
//! ```text
//! [General]                       keys without a "/" (the section is also read as "general")
//! ui\language=pl                  "ui/language" lives in [ui] when written by hand; Qt writes it
//!                                 in the section of its first part: see below
//! [vaults]
//! current=/home/jan/Notatki
//! recent=@Variant(\0\0\0\t\0\0\0\x1\0\0\0\b\0\0\0\x3\0\0\0\x6\0n\0a\0m\0e…)
//! ```
//!
//! * A key `a/b/c` is the key `b\c` in the section `[a]`; a key without `/` is in `[General]`.
//!   Keys and section names are escaped ([`ini::escaped_key`]: `%XX`, `%UXXXX`, `/` as `\`) and
//!   compared without regard to case; the case first written is kept.
//! * A value is escaped ([`ini::escaped_string`]): `\n`, `\"`, `\\`, `\0`, `\xhh` for control
//!   characters and U+007F (the hex digit after one is escaped too; everything else, Polish
//!   letters included, is written as UTF-8), quotes around a value with `,`, `;` or `=` or a space at either end.
//! * A string list is its elements separated by `, `; none is `@Invalid()`; one is the plain string
//!   (so it reads back as a string: [`Value::to_string_list`] and the caller's own rule).
//! * Booleans and numbers are their text (`true`, `42`, `1.5`); what is read is always a string
//!   or a list: [`Value::to_bool`], [`Value::to_int`], [`Value::to_double`] convert as
//!   `QVariant` does.
//! * `@ByteArray(…)`, `@Invalid()`, `@String(…)` (a string with a NUL), `@@x` (the string `@x`),
//!   `@Variant(…)` (a list, a map or any variant Qt streams as `QDataStream` of version 4.0, the
//!   bytes as Latin-1 text: Brulion's `vaults/recent` is one). Types this crate does not decode
//!   (`@Rect`, `@Size`, `@Point`, `@DateTime`, `@Variant` of another type) are kept as text
//!   ([`Value::Raw`]) and written back unchanged.
//! * What is written: sections in `QString` order (`[General]` first), a blank line between them,
//!   the keys of a section in the order they were read in (the ones set since after them, in
//!   `QString` order), no file at all (zero bytes) for no keys; unknown keys and sections stay
//!   (a file is read whole and written whole), comments do not (Qt drops them too).
//!
//! # Known differences from Qt
//!
//! * Text is UTF-8 (R5): a lone surrogate (`\xd800` alone) reads as U+FFFD; `QString` null-ness
//!   is kept only inside `@Variant(…)` ([`Value::NullString`]); a null `QByteArray` is an empty one.
//! * Only one file is read: [`settings_files`] names the fallback chain (the user's file of the
//!   organization, the system's), [`layered_value`] asks several [`Settings`] in order; Qt merges
//!   them itself (a user file written does not copy fallback values).
//! * No locking, no watching, no atomic replace: reading and writing bytes is the host's
//!   (`std::fs`, with `QSaveFile`'s rename).
//! * `Float`, `QChar`, `QDate`, `QTime`, `QUrl`, `long` … inside a stream are kept as text.
//!
//! # Against Qt itself
//!
//! `tests/golden.rs` reads the golden files of `tests/data/qsettings/<case>.ini` — what a real
//! `QSettings(path, IniFormat)` writes, checked by `tests/ipc/tst_ipc_settings_ini.cpp` (the core
//! workflow's ctest) — and writes and reads the same cases. The points below were written from
//! memory of `qsettings.cpp`; each has a case whose golden file states what is believed, and the
//! C++ test fails, printing the bytes Qt wrote, where Qt differs: correct the file from that log
//! and the code to match it (status of each: docs/RUST.md, brulion-qsettings row).
//!
//! 1. **Key order on write** (cases `order_fresh`, `order_case`, `rewrite`): here a key keeps its
//!    place from the file it was read from (`QSettingsIniKey::position`); a new key follows the
//!    others, in `QString` order (capitals first); sections in `QString` order. If Qt 6.12 sorts
//!    every section, a file with keys out of order is rewritten differently by Qt.
//! 2. **Non-ASCII in values** (`value_unicode`, `polish`, `bytearray_high`, `vaults_recent`):
//!    written raw as UTF-8 (Qt 6's files are UTF-8; Qt 5 wrote `\xhhhh` escapes of UTF-16 units);
//!    both are read. Bytes from 0x80 of a `QByteArray` or a stream are Latin-1 characters, so two
//!    bytes of UTF-8 each.
//! 3. **`;`**: only a line that starts with `;` is a comment here; Qt may also end a line at an
//!    unquoted `;`.
//! 4. A **section twice** in a file: both are read here.
//! 5. **Lines** without `=`: skipped, [`Settings::format_error`] set; Qt's exact handling.
//! 6. [`normalized_key`] drops empty segments (`a//b` is `a/b`, a trailing `/` goes) and takes
//!    `\` for `/` (`key_backslash`).
//! 7. The path of **macOS** (`~/.config`), **Android** (`<files>/settings`) and the system
//!    scope (`/etc/xdg`, not `XDG_CONFIG_DIRS`).
//! 8. 0x7F is escaped as `\x7f` (`value_escapes`).
//! 9. How a **double** is spelled (`double_formats`: `1e+100`, `1e-07`, `1234567`).
//! 10. The `[General]` section and a group called `General` (`general_section`: `[%General]`),
//!     `@Invalid()` for an empty list and an invalid variant (`string_lists`, `invalid`), a list
//!     of one value as `@Variant(…)` (`variant_single_list`), `QRect`/`QSize`/`QPoint`
//!     (`qt_geometry`, kept as text).

#![forbid(unsafe_code)]

pub mod ini;
pub mod paths;
pub mod settings;
mod stream;
pub mod value;

pub use paths::{
    Environment, Platform, settings_file, settings_files, system_config_folder, user_config_folder,
};
pub use settings::{LineEnding, Settings, layered_value, normalized_key};
pub use value::{Value, double_text};
