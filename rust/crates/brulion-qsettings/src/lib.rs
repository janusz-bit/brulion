//! `QSettings`' INI dialect, read and written byte for byte — the app's settings file
//! (`Brulion/Brulion.ini`, `Brulion-<profile>/Brulion.ini`), which the app writes and
//! `brulion-cli` reads (docs/RUST.md R8, "What replaces what": `QSettings`), ported from Qt 6's
//! `qsettings.cpp` as its author remembers it (see "Open points": the source is not at hand
//! where this was written; the Qt oracle the coordinator runs decides).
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
//! * A value is escaped ([`ini::escaped_string`]): `\n`, `\"`, `\\`, `\0`, `\xhhhh` for control
//!   characters and everything from U+007F on (UTF-16 units; the hex digit after one is escaped
//!   too), quotes around a value with `,`, `;` or `=` or a space at either end.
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
//! # Open points to check against Qt
//!
//! Marked as such because they are written from memory of `qsettings.cpp`, not from its text:
//!
//! 1. **Key order on write.** Here a key keeps its place from the file it was read from
//!    (`QSettingsIniKey::position`); a new key follows the others, alphabetically. If Qt 6.12
//!    sorts every section, a file with keys out of order is rewritten differently by Qt.
//! 2. **Non-ASCII in values**: here `\xhhhh` escapes of UTF-16 units from U+007F on (what Qt 5 wrote
//!    for its UTF-8 codec); Qt 6 may write raw UTF-8. Both are read.
//! 3. **`;`**: only a line that starts with `;` is a comment here; Qt may also end a line at an
//!    unquoted `;`.
//! 4. A **section twice** in a file: both are read here.
//! 5. **Lines** without `=`: skipped, [`Settings::format_error`] set; Qt's exact handling.
//! 6. [`normalized_key`] drops empty segments (`a//b` is `a/b`, a trailing `/` goes).
//! 7. The path of **macOS** (`~/.config`), **Android** (`<files>/settings`) and the system
//!    scope (`/etc/xdg`, not `XDG_CONFIG_DIRS`).
//! 8. 0x7F is escaped as `\x7f`.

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
