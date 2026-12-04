//! Pictures from the internet in notes (docs/SYNTAX.md §2 "Pictures from the internet",
//! docs/ARCHITECTURE.md "Data safety") — the port of the C++ core module `webpicture`
//! (`src/core/webpicture`): `![alt](https://example.com/photo.jpg)`.
//!
//! * [`web_url`], [`is_web_url`] — a picture's destination that is an http(s) URL with a host;
//! * [`is_private_host`], [`redirect_allowed`] — this device and its private network, never
//!   reached by a redirect from the internet;
//! * [`sniff_format`] — the picture format by the bytes' signature;
//! * [`attachment_name`], [`display_name`] — the names a picture from a URL gets;
//! * [`PictureCache`] — the device's cache, one file per URL (the folder lent: [`CacheFs`]);
//! * [`PictureFetcher`] — the download rules (limits, redirects, the queue) over the network
//!   the host lends ([`PictureHttp`], R7);
//! * [`Url`] — the URL as `QUrl` parses, keeps and writes it (`brulion-qurl`, ported for this
//!   crate).
//!
//! # Where it matches Qt on purpose
//!
//! The differential test `tests/qt_oracle.rs` gives the C++ module and this crate the same
//! inputs (the C++ tests' URLs, generated ones and mutations of them, hosts, redirects, bytes)
//! and compares the answers: validity, scheme, host, port, the decoded path, `toEncoded()`, the
//! cache key (SHA-1 of it), the display and attachment names, privacy, redirects, formats.
//!
//! * [`Url`] ports `qurl.cpp`/`qurlrecode.cpp`: strict, then tolerant parsing as `webUrl` does;
//!   the recoder's tables (unreserved `%XX` decoded, delimiters left, `"<>\^`{|}` and controls
//!   encoded, hex digits upper-cased, a stray '%' making every '%' a "%25"); the decoded path's
//!   bytes ≥ 0x80 as U+FFFD; ports that wrap as Qt's `unsigned long` does.
//! * Hosts: `QIPAddressUtils` (IPv4 in inet_aton's forms, written back dotted; IPv6 written
//!   RFC 5952 as Qt does, a zone after "%25"), and `qt_ACE_do`: UTS #46 mapping, the label
//!   checks, Punycode, and Qt's whitelist of the top-level domains shown in Unicode (".pl",
//!   ".de", ".com" … in Unicode, ".xyz" in ACE).
//! * `QHostAddress::setAddress` and its classification (`brulion-tailscale`'s port), also for
//!   IPv4-mapped IPv6 addresses.
//!
//! # Differences
//!
//! * UTS #46's mapping table is approximated (lower case, then NFKC; white space, controls and
//!   unassigned characters disallowed; the usual default-ignorables ignored); the bidi rules are
//!   not checked and a joiner (ZWJ, ZWNJ) is valid only after a virama: names in Latin, Greek
//!   and Cyrillic letters come out as Qt's, rarer ones may not.
//! * IPvFuture hosts (`[v1.x]`) are refused; a host with white space around an IPv4 address is
//!   no address here.
//! * An attachment name is cut at 120 UTF-16 units never inside a surrogate pair (QString's
//!   `left(120)` could keep half of one).
//! * The fetcher is a state machine over a lent network: the host reports redirects, the
//!   announced length, progress and the end; events come back as [`FetchEvent`]s; a refused
//!   URL's failure is returned at once (the C++ posts it to its event loop).
//! * The cache prunes files used at the same second by name (the C++ in its hash's order).

#![forbid(unsafe_code)]

mod cache;
mod fetcher;
mod picture;

pub use brulion_qurl::{ParsingMode, Url};
pub use cache::{CacheFs, DEFAULT_CACHE_BYTES, PictureCache, TOUCH_INTERVAL_SECS, key_of};
pub use fetcher::{
    FetchError, FetchEvent, Finished, MAX_PARALLEL, MAX_REDIRECTS, NetworkError, PictureFetcher,
    PictureHttp, PictureRequest, error_name,
};
pub use picture::{
    MAX_BYTES, TIMEOUT_MS, attachment_name, display_name, is_private_host, is_web_url,
    redirect_allowed, sniff_format, web_url,
};
