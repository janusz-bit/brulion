//! URL, header and encoding helpers for WebDAV (`url.h`, all pure). The patterns the C++ writes
//! as `QRegularExpression`s are `regex` ones here, with PCRE's `$` (end, or before a final "\n")
//! kept where a pattern ends in it.

use std::sync::LazyLock;

use brulion_qt::to_percent_encoding;
use brulion_qurl::{ParsingMode, Url};
use brulion_util::paths;
use brulion_util::unicode::{nfc, to_lower};
use regex::Regex;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("regex")
}

/// `^[a-z][a-z0-9+.-]*://`, case-insensitive.
static SCHEME: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^[a-z][a-z0-9+.\-]*://"));

fn has_scheme(s: &str) -> bool {
    SCHEME.is_match(s)
}

fn is_hex_digit(c: u8) -> bool {
    c.is_ascii_hexdigit()
}

/// Every '%' starts a complete two-digit escape.
fn has_valid_escapes(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            if i + 2 >= b.len() || !is_hex_digit(b[i + 1]) || !is_hex_digit(b[i + 2]) {
                return false;
            }
            i += 2;
        }
        i += 1;
    }
    true
}

fn decode_segments(path: &str) -> String {
    path.split('/')
        .map(decode_segment)
        .collect::<Vec<_>>()
        .join("/")
}

/// `[?#].*$` (dot matching everything) removed: the text before the first '?' or '#'.
fn strip_query_and_fragment(s: &str) -> &str {
    s.find(['?', '#']).map_or(s, |i| &s[..i])
}

fn non_empty_segments(path: &str) -> Vec<&str> {
    path.split('/').filter(|s| !s.is_empty()).collect()
}

/// `QUrl::toPercentEncoding(text)`: all but RFC 3986's unreserved characters encoded.
fn percent_encoded(text: &str) -> String {
    to_percent_encoding(text.as_bytes(), b"", b"")
}

/// Percent-encode every segment of a vault path, dropping empty segments:
/// "Notatki/Zażółć gęślą.md" → "Notatki/Za%C5%BC%C3%B3%C5%82%C4%87%20g%C4%99%C5%9Bl%C4%85.md".
pub fn encode_path(path: &str) -> String {
    non_empty_segments(path)
        .into_iter()
        .map(percent_encoded)
        .collect::<Vec<_>>()
        .join("/")
}

/// Decode one percent-encoded URL path segment (UTF-8). A segment with a malformed escape
/// ("100%", "%zz") or with bytes that are not UTF-8 is returned as written.
pub fn decode_segment(segment: &str) -> String {
    if !segment.contains('%') || !has_valid_escapes(segment) {
        return segment.to_owned();
    }
    let bytes = brulion_qt::from_percent_encoding(segment.as_bytes());
    String::from_utf8(bytes).unwrap_or_else(|_| segment.to_owned())
}

/// Remove trailing slashes: "https://h/a//" → "https://h/a".
pub fn trim_trailing_slashes(s: &str) -> &str {
    s.trim_end_matches('/')
}

/// The leftmost match of a pattern ending in PCRE's `$`: `at_end` is the pattern with `\z`,
/// `before_newline` the pattern followed by `(\n)\z` (its match ends before that "\n").
fn pcre_dollar_match(at_end: &Regex, before_newline: &Regex, s: &str) -> Option<(usize, usize)> {
    let a = at_end.find(s).map(|m| (m.start(), m.end()));
    let b = before_newline.captures(s).map(|c| {
        (
            c.get(0).map_or(0, |m| m.start()),
            c.get(1).map_or(0, |m| m.start()),
        )
    });
    match (a, b) {
        (Some(a), Some(b)) => Some(if b.0 < a.0 { b } else { a }),
        (a, b) => a.or(b),
    }
}

fn remove_range(s: &str, range: Option<(usize, usize)>) -> String {
    match range {
        Some((from, to)) => format!("{}{}", &s[..from], &s[to..]),
        None => s.to_owned(),
    }
}

/// WebDAV URL of a Nextcloud user folder:
/// `nextcloud_dav_url("cloud.example.com/", "jan", "Notatki/Brulion")` ==
/// "https://cloud.example.com/remote.php/dav/files/jan/Notatki/Brulion".
/// The server may be given with or without a scheme (default https), with a sub-path, or as a
/// full DAV / web UI URL pasted from the browser (the "/remote.php/…", "/index.php/…",
/// "/apps/…" and "/login" parts are dropped). User name and folder segments are
/// percent-encoded; the folder is normalised. User info typed into the address is dropped.
pub fn nextcloud_dav_url(server: &str, user: &str, folder: &str) -> String {
    static USER_INFO: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?i)^([a-z][a-z0-9+.\-]*://)[^/?#@]*@"));
    static ENTRY_END: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?is)/(?:remote\.php|index\.php)(?:/.*)?\z"));
    static ENTRY_NL: LazyLock<Regex> =
        LazyLock::new(|| re(r"(?is)/(?:remote\.php|index\.php)(?:/.*)?(\n)\z"));
    static WEB_UI_END: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)/(?:apps/[^/]+|login)\z"));
    static WEB_UI_NL: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)/(?:apps/[^/]+|login)(\n)\z"));

    let mut s = server.trim().to_owned();
    if !has_scheme(&s) {
        s = format!("https://{}", s.trim_start_matches('/'));
    }
    s = strip_query_and_fragment(&s).to_owned();
    // "https://jan:secret@host": credentials typed into the address never become part of the
    // WebDAV URL; the account's user and app password are sent as Basic auth.
    s = USER_INFO.replace(&s, "${1}").into_owned();
    s = remove_range(&s, pcre_dollar_match(&ENTRY_END, &ENTRY_NL, &s));
    // Web UI pages pasted from the address bar: ".../apps/files/", ".../login".
    let t = trim_trailing_slashes(&s).to_owned();
    s = remove_range(&t, pcre_dollar_match(&WEB_UI_END, &WEB_UI_NL, &t));
    let s = trim_trailing_slashes(&s);
    let user_part = percent_encoded(&nfc(user.trim()));
    let folder_part = encode_path(&paths::normalize(folder.trim()));
    let mut out = format!("{s}/remote.php/dav/files/{user_part}");
    if !folder_part.is_empty() {
        out.push('/');
        out += &folder_part;
    }
    out
}

/// Decoded path of a URL or absolute path: "https://h/a%20b/%C5%BC.md?x=1" → "/a b/ż.md".
/// Query and fragment are dropped; dot segments of full URLs are resolved.
pub fn url_pathname(url: &str) -> String {
    let mut pathname = url.to_owned();
    if has_scheme(url) {
        let parsed = Url::parse(url, ParsingMode::Tolerant);
        if parsed.is_valid() {
            pathname = parsed.normalized_path_fully_encoded();
        } else {
            let rest = SCHEME.replace(url, "");
            let host_end = rest.find('/').unwrap_or(rest.len());
            pathname = rest[host_end..].to_owned();
        }
    }
    decode_segments(strip_query_and_fragment(&pathname))
}

/// Decoded path of a multistatus `<href>`, which may be a full URL, an absolute path or a path
/// relative to `request_url` (the collection that was listed).
pub fn href_pathname(href: &str, request_url: &str) -> String {
    let h = href.trim();
    if has_scheme(h) || h.starts_with('/') {
        return url_pathname(h);
    }
    let mut dir = url_pathname(request_url);
    dir.truncate(dir.rfind('/').map_or(0, |i| i + 1));
    dir + &decode_segments(strip_query_and_fragment(h))
}

/// `pathname` relative to `base_pathname` (both decoded), compared segment by segment: NFC,
/// with a case-insensitive fallback for proxies that change the case of the prefix. The
/// remaining segments keep the server's spelling. `None` when it lies outside the base or
/// contains "." / ".." segments.
pub fn relative_to(pathname: &str, base_pathname: &str) -> Option<String> {
    let p = non_empty_segments(pathname);
    let b = non_empty_segments(base_pathname);
    if p.len() < b.len() {
        return None;
    }
    let same = |x: &str, y: &str| x == y || to_lower(&nfc(x)) == to_lower(&nfc(y));
    if !b.iter().zip(&p).all(|(x, y)| same(x, y)) {
        return None;
    }
    let rest = &p[b.len()..];
    if rest.iter().any(|s| *s == "." || *s == "..") {
        return None;
    }
    Some(rest.join("/"))
}

/// Base URL + encoded vault path; `dir` appends a slash. `join_url("https://h/dav/", "a b.md")`
/// == "https://h/dav/a%20b.md".
pub fn join_url(base_url: &str, path: &str, dir: bool) -> String {
    let base = trim_trailing_slashes(base_url);
    let encoded = encode_path(path);
    let mut url = if encoded.is_empty() {
        base.to_owned()
    } else {
        format!("{base}/{encoded}")
    };
    if dir {
        url.push('/');
    }
    url
}

/// ETag for storage and comparison: trimmed, without "W/" and without surrounding quotes
/// (also entity-encoded ones as some servers send in XML).
pub fn normalize_etag(etag: &str) -> String {
    let mut s = etag.trim();
    if s.len() >= 2 && s.as_bytes()[..2].eq_ignore_ascii_case(b"W/") {
        s = &s[2..];
    }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = &s[1..s.len() - 1];
    }
    if s.len() >= 12 && s.starts_with("&quot;") && s.ends_with("&quot;") {
        s = &s[6..s.len() - 6];
    }
    s.to_owned()
}

/// ETag in the quoted form If-Match needs: "abc" → "\"abc\"".
pub fn quote_etag(etag: &str) -> String {
    format!("\"{}\"", normalize_etag(etag))
}

/// Authorization header value for HTTP Basic auth; user name and password are UTF-8.
pub fn basic_auth(username: &str, password: &str) -> String {
    format!(
        "Basic {}",
        brulion_qt::base64::encode(format!("{username}:{password}").as_bytes())
    )
}
