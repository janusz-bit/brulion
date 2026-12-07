//! The behaviours of Qt's value types that Brulion's Rust ports rely on, in one place — each a
//! port of Qt 6.12's own code (its sources are in the Nix store: see `brulion-qurl`'s crate
//! documentation), checked against Qt itself (`tests/qt_oracle.rs`: every helper's rows as the Qt
//! oracle, `rust/tools/qt-oracle`, answered them; `tests/qt_hostaddress.rs`) and with rows ported
//! from Qt's own tests (`tst_qstring`, `tst_qbytearray`, `tst_qdir`, `tst_qrect`).
//!
//! The crates ported "before the bridge" (docs/RUST.md) each had copies of these; this crate is
//! their one home. What Qt's `QChar` and `QString` do with Unicode — character classes, lower and
//! upper case, simple case folding, NFC, UTF-16 lengths and cuts — stays in
//! [`brulion_util::unicode`] and [`brulion_util::strings`], which this crate builds on.
//!
//! | Qt | here |
//! |---|---|
//! | `QString::fromUtf8` | [`from_utf8`] (a leading BOM dropped, one U+FFFD per bad byte) |
//! | `QString::fromLatin1`, `toLatin1` | [`from_latin1`], [`to_latin1`], [`utf16_to_latin1`] |
//! | `QString::simplified`, `left` (UTF-16 units) | [`simplified`], [`left`] |
//! | `QByteArray::fromHex`, `toHex` | [`from_hex`], [`to_hex`] |
//! | `QString::arg` with strings (one or several) | [`arg`] |
//! | `QString::toHtmlEscaped` | [`to_html_escaped`] |
//! | `QTextBoundaryFinder::Grapheme` | [`grapheme_boundaries`], [`graphemes`] |
//! | `compare`/`startsWith`/`endsWith`/`contains(…, Qt::CaseInsensitive)` | [`eq_ignoring_case`], [`starts_with_ignoring_case`], [`ends_with_ignoring_case`], [`strip_suffix_ignoring_case`], [`contains_ignoring_case`] |
//! | `QString::toInt`, `toLongLong`, `toUInt` | [`string_to_i32`], [`string_to_i64`], [`string_to_u32`], [`utf16_to_u32`] |
//! | `QByteArray::toInt`, `toLongLong`, `toUInt`, `toULongLong`; `qstrntoull`; `ascii_isspace` | [`bytes_to_i32`], [`bytes_to_i64`], [`bytes_to_u32`], [`bytes_to_u64`], [`strntoull`], [`ascii_space`] |
//! | `QString::toDouble` | [`to_double`] |
//! | `QString::number(double, 'f' \| 'e' \| 'g', precision)` | [`number_f`], [`number_e`], [`number_g`]; `QLocale::FloatingPointShortest`: [`number_f_shortest`], [`number_e_shortest`] (double-conversion's digits: [`shortest_digits`]) |
//! | `QByteArray::toBase64`, `fromBase64`, `fromBase64Encoding` | [`base64::encode`], [`base64::decode_lenient`] (and `Base64UrlEncoding`: [`base64::decode_lenient_url`]), [`base64::decode_strict`] |
//! | `QByteArray::toPercentEncoding`, `fromPercentEncoding`; `QUrl`'s on text | [`to_percent_encoding`], [`from_percent_encoding`], [`percent_encoded`], [`percent_decoded`] |
//! | `QDir::cleanPath`, `QDir(dir).filePath(name)` | [`clean_path`], [`dir_file_path`] |
//! | `QDate::fromString`, `QDateTime::fromString` with `Qt::ISODate` | [`date_from_iso`], [`date_time_from_iso`] (`tests/qt_isodatetime.rs`) |
//! | `QDateTime::fromString(text, Qt::RFC2822Date)` | [`date_time_from_rfc2822`] (`tests/rfc2822.rs`) |
//! | `QTime::fromString(text, u"HH:mm")`, `u"HH:mm:ss"` | [`time_from_hh_mm`] (`tests/qtime.rs`), [`time_from_hh_mm_ss`] (brulion-dataview's oracle) |
//! | `QHostAddress`, `QIPAddressUtils::parseIp4` | [`HostAddress`], [`host_address::parse_ip4`] |
//! | `QPointF`, `QSizeF`, `QRectF`, `QLineF`, `qFuzzyCompare` | [`geom`] |
//! | `QTimeZone::windowsIdToDefaultIanaId` | [`windows_id_to_default_iana_id`] (CLDR's "001" column, by hand) |
//!
//! Text is UTF-8 (R5): where Qt counts UTF-16 units the functions say so. No I/O (R7).

#![forbid(unsafe_code)]

mod arg;
pub mod base64;
mod boundary;
mod datetime;
mod dir;
pub mod geom;
pub mod host_address;
mod number;
mod percent;
mod text;
mod windows_zones;

pub use arg::arg;
pub use boundary::{grapheme_boundaries, graphemes};
pub use datetime::{
    IsoDateTime, IsoZone, date_from_iso, date_time_from_iso, date_time_from_rfc2822,
    time_from_hh_mm, time_from_hh_mm_ss,
};
pub use dir::{clean_path, dir_file_path};
pub use host_address::{HostAddress, Protocol};
pub use number::{
    ascii_space, bytes_to_i32, bytes_to_i64, bytes_to_u32, bytes_to_u64, number_e,
    number_e_shortest, number_f, number_f_shortest, number_g, shortest_digits, string_to_i32,
    string_to_i64, string_to_u32, strntoull, to_double, utf16_to_u32,
};
pub use percent::{from_percent_encoding, percent_decoded, percent_encoded, to_percent_encoding};
pub use text::{
    contains_ignoring_case, ends_with_ignoring_case, eq_ignoring_case, from_hex, from_latin1,
    from_utf8, left, simplified, starts_with_ignoring_case, strip_suffix_ignoring_case, to_hex,
    to_html_escaped, to_latin1, utf16_to_latin1,
};
pub use windows_zones::windows_id_to_default_iana_id;
