//! Pictures from the internet in notes (`webpicture/webpicture.h`): web URLs, private hosts, the
//! redirect rule, the format by the bytes' signature, the attachment's and the UI's names.

use brulion_tailscale::{HostAddress, Protocol};
use brulion_util::unicode::case_fold_char;

use brulion_qurl::{ParsingMode, Url};

/// Largest picture fetched (a bigger one fails with `FetchError::TooLarge`).
pub const MAX_BYTES: i64 = 20 * 1024 * 1024;
/// A fetch without progress for this long fails (`FetchError::Timeout`).
pub const TIMEOUT_MS: i64 = 30 * 1000;

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    let mut chars = s.chars();
    prefix.chars().all(|p| {
        chars
            .next()
            .is_some_and(|c| case_fold_char(c) == case_fold_char(p))
    })
}

/// `target` (a Markdown picture's destination as written) is an http: or https: URL with a
/// host — a picture from the internet. Other schemes (ftp:, data:, file:, javascript:) are not.
pub fn is_web_url(target: &str) -> bool {
    web_url(target).is_some()
}

/// The URL of a web target ([`is_web_url`]): parsed strictly, else tolerantly, as QUrl does.
pub fn web_url(target: &str) -> Option<Url> {
    let trimmed = target.trim();
    if !starts_with_ci(trimmed, "http://") && !starts_with_ci(trimmed, "https://") {
        return None;
    }
    let mut url = Url::parse(trimmed, ParsingMode::Strict);
    if !url.is_valid() {
        url = Url::parse(trimmed, ParsingMode::Tolerant);
    }
    let scheme = url.scheme();
    (url.is_valid() && (scheme == "http" || scheme == "https") && !url.host().is_empty())
        .then_some(url)
}

/// The IPv4 address of `a` — its own, or the one an IPv6 address maps (`::ffff:a.b.c.d`, `::`).
fn ipv4_of(a: &HostAddress) -> Option<u32> {
    match a.protocol() {
        Protocol::IPv4 => a.to_ipv4_address(),
        Protocol::IPv6 => {
            let b = a.to_ipv6_address();
            if b[..10].iter().any(|&x| x != 0) {
                return None;
            }
            let low = u32::from_be_bytes([b[12], b[13], b[14], b[15]]);
            match (b[10], b[11]) {
                (0xff, 0xff) => Some(low),
                (0, 0) if low == 0 => Some(0),
                _ => None,
            }
        }
        Protocol::Unknown => None,
    }
}

/// `host` (a URL's host as [`Url::host`] gives it) is this device or a private network: the IP
/// addresses that are loopback, private-use (10/8, 172.16/12, 192.168/16, fc00::/7), shared
/// (100.64/10: carrier NAT, Tailscale), link-local (169.254/16, fe80::/10), site-local
/// (fec0::/10) or unspecified (0.0.0.0/8, ::), also IPv4-mapped; and the names of a home network
/// by their form: one label ("localhost", "nas") or ending with .localhost, .local, .lan, .home,
/// .home.arpa, .internal, .intranet, .corp, .private, .localdomain or .fritz.box. Names are not
/// resolved.
pub fn is_private_host(host: &str) -> bool {
    let mut name: String = host.trim().chars().flat_map(char::to_lowercase).collect();
    if name.starts_with('[') && name.ends_with(']') {
        name = name.get(1..name.len() - 1).unwrap_or_default().to_owned();
    }
    if name.ends_with('.') {
        name.pop();
    }
    if name.is_empty() {
        return false;
    }
    let address = HostAddress::parse(&name);
    if address.protocol() == Protocol::Unknown {
        if !name.contains('.') {
            return true;
        }
        const SUFFIXES: [&str; 11] = [
            ".localhost",
            ".local",
            ".lan",
            ".home",
            ".home.arpa",
            ".internal",
            ".intranet",
            ".corp",
            ".private",
            ".localdomain",
            ".fritz.box",
        ];
        let dotted = format!(".{name}");
        return SUFFIXES.iter().any(|s| dotted.ends_with(s));
    }
    if let Some(v4) = ipv4_of(&address) {
        return v4 >> 24 == 0                      // 0.0.0.0/8, "this host"
            || v4 & 0xffc0_0000 == 0x6440_0000    // 100.64.0.0/10, shared address space
            || v4 >> 24 == 127                    // loopback
            || v4 >> 24 == 10                     // private use
            || v4 & 0xfff0_0000 == 0xac10_0000
            || v4 & 0xffff_0000 == 0xc0a8_0000
            || v4 & 0xffff_0000 == 0xa9fe_0000; // link-local
    }
    let b = address.to_ipv6_address();
    b == [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]   // ::1
        || (b[0] == 0xfe && b[1] & 0xc0 == 0xc0)            // fec0::/10, site-local
        || (b[0] == 0xfe && b[1] & 0xc0 == 0x80)            // fe80::/10, link-local
        || b[0] & 0xfe == 0xfc // fc00::/7, unique local
}

/// A redirect of a picture request first sent to `from` may be followed to `to`: http(s),
/// never from https to http, never from a host of the internet to a private one (`is_private`).
/// A private `from` may lead to any host.
pub fn redirect_allowed(from: &Url, to: &Url, is_private: &dyn Fn(&str) -> bool) -> bool {
    let scheme = to.scheme();
    if !to.is_valid() || to.host().is_empty() || (scheme != "http" && scheme != "https") {
        return false;
    }
    if from.scheme() == "https" && scheme != "https" {
        return false;
    }
    is_private(&from.host()) || !is_private(&to.host())
}

fn starts_at(data: &[u8], at: usize, prefix: &[u8]) -> bool {
    data.len() >= at + prefix.len() && &data[at..at + prefix.len()] == prefix
}

/// An ISO base media file ("ftyp" box) whose major or a compatible brand is AVIF.
fn is_avif(data: &[u8]) -> bool {
    if !starts_at(data, 4, b"ftyp") {
        return false;
    }
    let box_size = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let end = data.len().min(box_size.max(16));
    let mut at = 8;
    while at + 4 <= end {
        let brand = &data[at..at + 4];
        if brand == b"avif" || brand == b"avis" {
            return true;
        }
        at += if at == 8 { 8 } else { 4 };
    }
    false
}

/// An SVG document: after a byte order mark and white space, an XML declaration, a comment, a
/// doctype or the root itself, and an `<svg` element in the first 4 KB before any `<html`.
fn is_svg(data: &[u8]) -> bool {
    let mut head: Vec<u8> = data[..data.len().min(4096)].to_ascii_lowercase();
    if head.starts_with(b"\xef\xbb\xbf") {
        head.drain(..3);
    }
    let space = |b: &u8| matches!(b, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r');
    let start = head.iter().position(|b| !space(b)).unwrap_or(head.len());
    let end = head
        .iter()
        .rposition(|b| !space(b))
        .map_or(start, |e| e + 1);
    let head = &head[start..end];
    if !head.starts_with(b"<?xml")
        && !head.starts_with(b"<svg")
        && !head.starts_with(b"<!--")
        && !head.starts_with(b"<!doctype svg")
    {
        return false;
    }
    let find = |needle: &[u8]| head.windows(needle.len()).position(|w| w == needle);
    match (find(b"<svg"), find(b"<html")) {
        (Some(_), None) => true,
        (Some(svg), Some(html)) => html > svg,
        _ => false,
    }
}

/// The picture format of `data` by its signature — "png", "jpg", "gif", "webp", "bmp", "ico",
/// "avif", "svg" — or "" when the bytes are no picture (an HTML error page, a login form).
pub fn sniff_format(data: &[u8]) -> &'static str {
    if starts_at(data, 0, b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if starts_at(data, 0, b"\xff\xd8\xff") {
        "jpg"
    } else if starts_at(data, 0, b"GIF87a") || starts_at(data, 0, b"GIF89a") {
        "gif"
    } else if starts_at(data, 0, b"RIFF") && starts_at(data, 8, b"WEBP") {
        "webp"
    } else if starts_at(data, 0, b"BM") && data.len() >= 26 && starts_at(data, 6, b"\0\0\0\0") {
        "bmp"
    } else if starts_at(data, 0, b"\0\0\x01\0")
        && data.len() >= 22
        && (data[4] != 0 || data[5] != 0)
    {
        "ico"
    } else if is_avif(data) {
        "avif"
    } else if is_svg(data) {
        "svg"
    } else {
        ""
    }
}

/// File extensions (lower case, with the dot) of a format; the first is written for a new name.
fn extensions_of(format: &str) -> Vec<String> {
    if format == "jpg" {
        vec![".jpg".into(), ".jpeg".into(), ".jpe".into()]
    } else {
        vec![format!(".{format}")]
    }
}

/// The last segment of the URL's path, percent-decoded and trimmed ("" when the path names no
/// file).
fn last_segment(url: &Url) -> String {
    let path = url.path_decoded();
    let path = path.trim_end_matches('/');
    path[path.rfind('/').map_or(0, |p| p + 1)..]
        .trim()
        .to_owned()
}

/// The attachment's file name for a picture from `url` in `format` ([`sniff_format`]): the URL
/// path's last segment, percent-decoded and made file-name-safe, with the format's extension (an
/// existing picture extension of the same format kept as written: ".jpeg", ".JPG"); "<host>
/// picture.<ext>" when the path names no file.
pub fn attachment_name(url: &Url, format: &str) -> String {
    use brulion_util::paths::{PICTURE_EXTENSIONS, sanitize_file_name};
    let extensions = extensions_of(format);
    let mut name = last_segment(url);
    if !name.is_empty() {
        name = sanitize_file_name(&name);
        if name == "Untitled" {
            name.clear();
        }
    }
    if name.is_empty() {
        name = sanitize_file_name(&format!("{} picture", url.host()));
    }
    // The name's own extension: kept when it is the format's, else the format's is appended.
    let dot = name.rfind('.').filter(|&d| d > 0);
    let ext: String = dot
        .map(|d| name[d..].chars().flat_map(char::to_lowercase).collect())
        .unwrap_or_default();
    if extensions.contains(&ext) {
        return name;
    }
    if let Some(d) = dot
        && PICTURE_EXTENSIONS.contains(&ext.as_str())
    {
        name.truncate(d);
    }
    let kept = &name[..brulion_util::strings::cut_length(&name, 120)];
    format!("{}{}", kept.trim(), extensions[0])
}

/// How the UI names a picture from `url`: its host and the path's last segment, decoded
/// ("example.com › zdjęcie.jpg"); just the host when the path names no file.
pub fn display_name(url: &Url) -> String {
    let file = last_segment(url);
    if file.is_empty() {
        url.host()
    } else {
        format!("{} › {file}", url.host())
    }
}
