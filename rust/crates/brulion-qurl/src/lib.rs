//! A URL as `QUrl` parses, keeps and writes it — ported from Qt 6.12's `qurl.cpp`,
//! `qurlrecode.cpp` and `qurlidna.cpp` for the modules that move to Rust (`webpicture` first,
//! `codefiles`' file links): [`Url::parse`] in strict and tolerant mode, the parts in the
//! percent-encoding QUrl keeps them in, [`Url::host`] (IPv4 in inet_aton's forms written back
//! dotted, IPv6 as Qt writes it, names through IDNA with Qt's whitelist of the top-level domains
//! shown in Unicode), [`Url::path_decoded`], [`Url::to_encoded`], [`Url::to_display_string`],
//! [`Url::to_local_file`] — and [`from_percent_encoding`].
//!
//! # Where it matches Qt on purpose
//!
//! Everything it does, checked by `brulion-webpicture`'s differential test against Qt (5619
//! inputs): the recoder's tables (unreserved `%XX` decoded, delimiters left, `"<>\^`{|}` and
//! controls encoded, hex digits upper-cased, a stray '%' making every '%' a "%25" in tolerant
//! mode), the decoded path's bytes ≥ 0x80 as U+FFFD, ports that wrap as Qt's `unsigned long`
//! does, an empty top-level domain counting as whitelisted (Qt's `equal()`).
//!
//! Also Qt's on purpose (pinned by the tests): `qt_normalizePathSegments` is RFC 3986's
//! `remove_dot_segments` for an absolute path but where a "." or ".." brings it back to the root
//! with a slash after it (one slash is dropped: "//./a" is "/a"), a relative path stays relative
//! ("a/.." is ""), and a file URL's repeated slashes collapse; non-canonical Punycode is shown
//! decoded and written canonically ("xn--zzzz" is "xn--zzzza"), Punycode that does not decode is
//! kept as ACE, and [`from_percent_encoding`] drops a leading byte order mark.
//!
//! # Differences
//!
//! * UTS #46's mapping table is approximated (lower case, then NFKC; white space, controls and
//!   unassigned characters disallowed; the usual default-ignorables ignored); the bidi rules are
//!   not checked and a joiner (ZWJ, ZWNJ) is valid only after a virama: names in Latin, Greek
//!   and Cyrillic letters come out as Qt's, rarer ones may not.
//! * A host with white space around an IPv4 address is no address here.
//! * Only what the ported modules use: the setters of the path, the query and the fragment, a small
//!   [`UrlQuery`] (the items of a query read and added), no relative resolution.
//!
//! `QHostAddress`, `QDir::cleanPath` (re-exported as [`clean_path`]) and the percent-decoding under
//! [`from_percent_encoding`] are `brulion-qt`'s, shared with the other ports.

#![forbid(unsafe_code)]

mod idna;
mod query;
mod url;

/// `QDir::cleanPath` (`brulion-qt`'s, re-exported: it lived here first).
pub use brulion_qt::clean_path;
pub use query::{UrlQuery, encode_query_value};
pub use url::{ParsingMode, Url, from_percent_encoding};
