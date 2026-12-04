//! Brulion's event log (UI: "Event log") — the port of the C++ core module `log`
//! (`src/core/log`): what in it is logic.
//!
//! * [`category_group`], [`category_groups`], [`verbosity_categories`], [`Verbosity`] — the
//!   UI's filter groups of the categories and the verbosity switch's filter rules;
//! * [`Level`], [`Entry`], [`format_line`], [`parse_lines`], [`format_time`],
//!   [`truncate_message`] — an entry and its text form: the file `brulion.log` (R8: read and
//!   written byte for byte as the C++ does), the export, "copy line";
//! * [`redact`], [`add_secret`], [`ScopedSecret`], [`SecretRegistry`] — secrets out of free
//!   text: registered live secrets, headers, auth schemes, URL user info, secret-like keys,
//!   Nextcloud app passwords, JWTs;
//! * [`Logger`], [`RotatingFile`], [`LogFiles`] — the ring, collapsed repeats, rate limits,
//!   the rotating file with its session lines, the export;
//! * [`format_bytes`], [`format_ms`], [`slow_scope_text`] — sizes and durations in log lines.
//!
//! The C++ logger stays the sink at the bridge: Qt's message handler, the categories
//! themselves (`QLoggingCategory`), `SlowScope`'s timer, the coalescing timer, the mutex and
//! the files are the host's (R7). Every call that needs the time takes `now` (ms since the
//! epoch); local time is the [`jiff::tz::TimeZone`] the host passes.
//!
//! # Where it matches Qt on purpose
//!
//! The differential test `tests/qt_oracle.rs` gives the C++ module the same inputs (the C++
//! tests' and generated ones: log files, garbage, secrets, sizes) and compares the answers.
//!
//! * Lengths count UTF-16 units as `QString` does: the 4000 of a message (cut never inside a
//!   surrogate pair, "… [+N chars]" counts units), the 4 of a registered secret; the forms of
//!   the registry sort by UTF-16 length, then by UTF-16 units.
//! * Time stamps are `QDateTime::toString`/`fromString` with `"yyyy-MM-dd HH:mm:ss.zzz"` in
//!   local time: exactly 23 characters of ASCII digits, a date `QDate` holds (no year 0); a
//!   local time in a gap moves on by the gap, one in a fold is the first. Years before 1 and
//!   after 9999 are written as Qt writes them ("-0001", "+10000"), with the zone's rule
//!   recurring beyond the instants jiff holds.
//! * The repeat count is read by `QString::toInt` (ASCII white space around and a sign allowed).
//! * Files are read by `QString::fromUtf8`: a leading byte order mark dropped, one U+FFFD per
//!   invalid byte.
//! * These, base64 and `QUrl::toPercentEncoding` are `brulion-qt`'s, shared with the other ports.
//! * The redaction patterns were PCRE2's without Unicode properties: `\s`, `\w` and `\b` are
//!   ASCII, the case-insensitive ones fold as PCRE2 does in UTF mode (`ſ` is an `s`, `K` (U+212A)
//!   a `k`). The lookarounds PCRE2 had (a character before or after the match, `(?!\*\*\*)`)
//!   are checks around each match of the `regex` crate, which keeps the scan linear in time on
//!   hostile text; the possessive quantifiers were where a greedy one gives the same.
//! * Secrets are masked in their `QUrl::toPercentEncoding` (upper- and lower-case) and
//!   `QByteArray::toBase64` forms.
//! * Sizes and durations round an exact tie away from zero (`QString::arg(double, 0, 'f', 1)`:
//!   1280 B is "1.3 KB", where `{:.1}` would write 1.2).
//!
//! # Differences
//!
//! * Lone surrogates cannot reach Rust (the facade's U+FFFD): the C++'s `fixSurrogates` has no
//!   counterpart.
//! * The token buckets' notes that [`Logger::tick`] writes for several categories at once come
//!   in the order of their names (the C++'s in `QHash` order).
//! * The logger owns no thread, timer or mutex: the host locks it, calls [`Logger::tick`] when
//!   its notification fires, and passes the warnings of [`Logger::take_warnings`] to stderr.
//!   The session line's application name and pid come in [`LoggerOptions`].

#![forbid(unsafe_code)]

mod categories;
mod entry;
mod format;
mod logger;
mod redact;

pub use categories::{
    CATEGORIES, Verbosity, category_group, category_groups, verbosity_categories,
};
pub use entry::{
    Entry, Level, MAX_MESSAGE_CHARS, format_line, format_repeat_line, format_time, parse_lines,
    parse_time, truncate_message,
};
pub use format::{format_bytes, format_ms, slow_scope_is_slow, slow_scope_text};
pub use logger::{EXPORT_MAX_BYTES, LogFileName, LogFiles, Logger, LoggerOptions, RotatingFile};
pub use redact::{
    MASK, ScopedSecret, SecretRegistry, add_secret, clear_secrets, redact, redact_patterns,
    remove_secret, secret_count, secrets,
};
