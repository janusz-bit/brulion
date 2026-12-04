//! A page's look (`pagelook.h`; docs/SYNTAX.md §4 "Page icon and cover"): its icon — an emoji or
//! one of the app's icons — and its cover picture, read from page properties that Obsidian's
//! Iconize and Banners plugins and Logseq read too (`icon`, `banner_icon`; `banner`, `banner_y`),
//! and the values Brulion writes for them.
//!
//! # Differences from the C++
//!
//! * A web cover is an http(s) URL with a host, which the C++ asks `QUrl` (strict, else tolerant
//!   mode). [`is_web_url`] checks the authority by hand as `QUrl` does: user info up to the first
//!   '@', a port of digits up to 65535, an IP literal in brackets, an IPv4 address read as laxly
//!   as Qt reads one (" 2026", "0x1f", "1.2"), else a host name through an approximation of
//!   UTS #46 (QUrl's IDNA): percent-escapes decoded, labels of ASCII letters, digits, '-' and
//!   '_' or other characters mapped by NFKC (spaces, controls, format characters such as ZWJ,
//!   private use, unassigned code points refused; soft hyphen, ZWSP, variation selectors
//!   dropped), no '-' at either end of a label, no mark first, at most 63 characters in Punycode.
//!   The full UTS #46 mapping table and the bidi / CONTEXTJ rules are not applied: a host only
//!   they refuse is a web cover here. A differential run against the C++ (a million generated
//!   values) found no other difference.
//! * Graphemes (an emoji is at most two) come from `unicode-segmentation` (`QTextBoundaryFinder`
//!   in the C++), with Qt's quirk reproduced: a regional indicator right after an
//!   Extended_Pictographic character starts no flag ("😀🇵🇱" is three clusters, no icon).
//!   The Unicode versions of the two may differ for the newest emoji.
//! * A lone surrogate (the C++: never an icon) cannot occur in a Rust string.

use brulion_util::strings::utf16_len;
use brulion_util::unicode::{is_letter, is_mark};
use unicode_segmentation::UnicodeSegmentation;

use crate::inlines::{markdown_destination, parse_wiki_inner, starts_with_ignore_case};
use crate::types::Properties;
use crate::value::Value;

/// The page property keys (lower case; YAML keys are matched case-insensitively).
pub const PAGE_ICON_KEY: &str = "icon";
/// The Banners plugin's icon key.
pub const PAGE_ICON_FALLBACK_KEY: &str = "banner_icon";
pub const PAGE_COVER_KEY: &str = "banner";
pub const PAGE_COVER_POSITION_KEY: &str = "banner_y";

/// The kind of a [`PageIcon`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PageIconKind {
    #[default]
    None,
    Emoji,
    App,
}

/// A page icon.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageIcon {
    pub kind: PageIconKind,
    /// Emoji: the emoji as written (a rocket, a ZWJ family, a keycap "1"); App: the icon's name
    /// in the app's set, Lucide's kebab case ("book-open").
    pub name: String,
}

impl PageIcon {
    pub fn emoji(name: impl Into<String>) -> Self {
        PageIcon {
            kind: PageIconKind::Emoji,
            name: name.into(),
        }
    }

    pub fn app(name: impl Into<String>) -> Self {
        PageIcon {
            kind: PageIconKind::App,
            name: name.into(),
        }
    }

    pub fn is_none(&self) -> bool {
        self.kind == PageIconKind::None
    }
}

/// A value without the quotes a Logseq line may keep ("…" / '…').
fn unquoted(value: &str) -> &str {
    let v = value.trim();
    if v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        return v[1..v.len() - 1].trim();
    }
    v
}

fn emoji(v: &str) -> Option<&str> {
    if v.is_empty() || utf16_len(v) > 32 {
        return None;
    }
    let mut wide = false;
    for c in v.chars() {
        let code = c as u32;
        if is_letter(c) || c.is_whitespace() || code < 0x20 || (0x7F..0xA0).contains(&code) {
            return None;
        }
        if code >= 0x2000 {
            wide = true;
        }
    }
    if !wide || qt_grapheme_count(v) > 2 {
        return None;
    }
    Some(v)
}

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// Extended_Pictographic (UAX #29), read off the grapheme rules: only such a character joins
/// itself across a ZWJ (GB11) without being one that joins what precedes it (Extend,
/// SpacingMark).
fn is_extended_pictographic(c: char) -> bool {
    let mut buf = [0u8; 4];
    let c = c.encode_utf8(&mut buf);
    format!("{c}\u{200D}{c}").graphemes(true).count() == 1
        && format!("a{c}").graphemes(true).count() == 2
}

/// The grapheme clusters of `v` as `QTextBoundaryFinder` counts them: UAX #29, except that a
/// regional indicator right after an Extended_Pictographic character starts no flag in Qt (its
/// state machine leaves GB12/13 out there), so "😀🇵🇱" is three clusters.
fn qt_grapheme_count(v: &str) -> usize {
    let mut count = v.graphemes(true).count();
    let mut prev: Option<char> = None;
    let mut run = 0;
    let mut run_after_pictograph = false;
    for c in v.chars().chain(std::iter::once('\0')) {
        if is_regional_indicator(c) {
            if run == 0 {
                run_after_pictograph = prev.is_some_and(is_extended_pictographic);
            }
            run += 1;
        } else {
            // An even run pairs differently after a pictograph: one cluster more.
            if run > 0 && run % 2 == 0 && run_after_pictograph {
                count += 1;
            }
            run = 0;
        }
        prev = Some(c);
    }
    count
}

/// `LiBookOpen` → "book-open"; `None` when it is no Iconize Lucide name.
fn lucide_name(v: &str) -> Option<String> {
    let b = v.as_bytes();
    if b.len() < 3 || b.len() > 64 || !v.starts_with("Li") || !b[2].is_ascii_uppercase() {
        return None;
    }
    let mut out = String::with_capacity(b.len() + 4);
    for i in 2..b.len() {
        let c = b[i];
        if c.is_ascii_uppercase() {
            if !out.is_empty() {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase() as char);
        } else if c.is_ascii_digit() {
            if !out.is_empty() && !b[i - 1].is_ascii_digit() {
                out.push('-');
            }
            out.push(c as char);
        } else if c.is_ascii_lowercase() {
            if b[i - 1].is_ascii_digit() {
                out.push('-');
            }
            out.push(c as char);
        } else {
            return None;
        }
    }
    Some(out)
}

fn valid_app_name(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 64
        || name.starts_with('-')
        || name.ends_with('-')
        || name.contains("--")
    {
        return false;
    }
    name.bytes()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// A character UTS #46 maps to nothing (soft hyphen, zero-width space, word joiner, BOM,
/// variation selectors): `QUrl` drops it from a host.
fn is_ignored_in_host(c: char) -> bool {
    matches!(
        c,
        '\u{AD}'
            | '\u{34F}'
            | '\u{180B}'..='\u{180D}'
            | '\u{180F}'
            | '\u{200B}'
            | '\u{2060}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{E0100}'..='\u{E01EF}'
    )
}

/// A non-ASCII character no host may hold: spaces, controls and format characters (ZWJ, bidi
/// controls), private use, unassigned code points, U+FFFC/U+FFFD.
fn is_disallowed_in_host(c: char) -> bool {
    use unicode_properties::{GeneralCategory as G, UnicodeGeneralCategory};
    c.is_whitespace()
        || matches!(c, '\u{FFFC}' | '\u{FFFD}')
        || matches!(
            c.general_category(),
            G::Control
                | G::Format
                | G::PrivateUse
                | G::Surrogate
                | G::Unassigned
                | G::LineSeparator
                | G::ParagraphSeparator
                | G::SpaceSeparator
        )
}

/// An ASCII character a host label may hold (after UTS #46 mapping).
fn is_host_ascii(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// The length of the Punycode (RFC 3492) of `label`, without the "xn--" prefix.
fn punycode_len(label: &str) -> usize {
    const BASE: u64 = 36;
    fn adapt(delta: u64, points: u64, first: bool) -> u64 {
        let mut delta = if first { delta / 700 } else { delta / 2 };
        delta += delta / points;
        let mut k = 0;
        while delta > ((BASE - 1) * 26) / 2 {
            delta /= BASE - 1;
            k += BASE;
        }
        k + (BASE * delta) / (delta + 38)
    }
    let cps: Vec<u64> = label.chars().map(|c| u64::from(c as u32)).collect();
    let basic = cps.iter().filter(|&&c| c < 0x80).count();
    let mut out = basic + usize::from(basic > 0);
    let (mut n, mut delta, mut bias, mut h) = (0x80u64, 0u64, 72u64, basic);
    while h < cps.len() {
        let Some(&m) = cps.iter().filter(|&&c| c >= n).min() else {
            break;
        };
        delta += (m - n) * (h as u64 + 1);
        n = m;
        for &c in &cps {
            if c < n {
                delta += 1;
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        1
                    } else if k >= bias + 26 {
                        26
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out += 1;
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out += 1;
                bias = adapt(delta, h as u64 + 1, h == basic);
                delta = 0;
                h += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    out
}

/// A label of a host name as UTS #46 (QUrl's IDNA) takes it, approximately: ASCII letters,
/// digits, '-' and '_'; other characters mapped by NFKC and lower-cased (one that maps to other
/// ASCII, "！" or "․", is refused); no '-' at either end, no combining mark first, at most 63
/// characters in its ASCII form ("xn--" and the Punycode for a non-ASCII label).
fn valid_host_label(label: &str) -> bool {
    use unicode_normalization::UnicodeNormalization;
    let mut mapped = String::with_capacity(label.len());
    for c in label.chars() {
        if c.is_ascii() {
            if !is_host_ascii(c) {
                return false;
            }
            mapped.push(c.to_ascii_lowercase());
            continue;
        }
        if is_ignored_in_host(c) {
            continue;
        }
        if is_disallowed_in_host(c) {
            return false;
        }
        for m in std::iter::once(c).nfkc() {
            if m.is_ascii() && !is_host_ascii(m) {
                return false;
            }
            mapped.extend(m.to_lowercase());
        }
    }
    let mapped: String = mapped.nfc().collect();
    if mapped.is_empty()
        || mapped.starts_with('-')
        || mapped.ends_with('-')
        || mapped.chars().next().is_some_and(is_mark)
    {
        return false;
    }
    if mapped.is_ascii() {
        return mapped.len() <= 63;
    }
    !mapped.starts_with("xn--") && 4 + punycode_len(&mapped) <= 63
}

/// A host name (not an IP literal) `QUrl` takes: percent-escapes decoded, labels split at '.'
/// (and the ideographic full stops), every label valid; the last one may be empty ("a.pl.").
fn valid_reg_name(host: &str) -> bool {
    let decoded;
    let host = if host.contains('%') {
        let b = host.as_bytes();
        let mut bytes = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                let hex = |k: usize| b.get(k).and_then(|&c| (c as char).to_digit(16));
                let (Some(h), Some(l)) = (hex(i + 1), hex(i + 2)) else {
                    return false;
                };
                bytes.push((h * 16 + l) as u8);
                i += 3;
            } else {
                bytes.push(b[i]);
                i += 1;
            }
        }
        match String::from_utf8(bytes) {
            Ok(s) => {
                decoded = s;
                decoded.as_str()
            }
            Err(_) => return false,
        }
    } else {
        host
    };
    let labels: Vec<&str> = host
        .split(['.', '\u{3002}', '\u{FF0E}', '\u{FF61}'])
        .collect();
    let last = labels.len() - 1;
    labels.iter().enumerate().all(|(k, label)| {
        if label.is_empty() {
            k == last && k > 0
        } else {
            valid_host_label(label)
        }
    })
}

/// `strtoull` with base 0 at `p` as Qt's `qstrntoull` reads a part of an IPv4 address: blanks
/// skipped, an optional '+', "0x" for hex, a leading '0' for octal. The value and where it ends.
fn ip4_part(b: &[u8], mut p: usize) -> Option<(u64, usize)> {
    while p < b.len() && matches!(b[p], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        p += 1;
    }
    if b.get(p) == Some(&b'+') {
        p += 1;
    }
    let mut radix = 10;
    if b.get(p) == Some(&b'0') {
        if matches!(b.get(p + 1), Some(b'x' | b'X'))
            && b.get(p + 2).is_some_and(u8::is_ascii_hexdigit)
        {
            radix = 16;
            p += 2;
        } else {
            radix = 8;
        }
    }
    let start = p;
    let mut value: u64 = 0;
    while let Some(d) = b.get(p).and_then(|&c| (c as char).to_digit(radix)) {
        value = value
            .checked_mul(u64::from(radix))?
            .checked_add(u64::from(d))?;
        p += 1;
    }
    (p > start).then_some((value, p))
}

/// An IPv4 address as Qt reads one in a host (`QIPAddressUtils::parseIp4`): one to four parts
/// separated by '.', each as [`ip4_part`] reads it, the last filling the remaining bytes
/// ("1.2" is 1.0.0.2, " 2026" and "0x1f" are addresses too).
fn is_qt_ip4(host: &str) -> bool {
    let b = host.as_bytes();
    if b.is_empty() || !host.is_ascii() {
        return false;
    }
    let mut p = 0;
    for dots in 0..4 {
        let Some((value, end)) = ip4_part(b, p) else {
            return false;
        };
        let at = b.get(end).copied();
        let limit: u64 = match (at, dots) {
            (Some(b'.'), _) | (_, 3) => 0xff,
            (_, 2) => 0xffff,
            (_, 1) => 0xff_ffff,
            _ => 0xffff_ffff,
        };
        if value > limit {
            return false;
        }
        if dots == 3 || at.is_none() {
            return at.is_none();
        }
        if at != Some(b'.') {
            return false;
        }
        p = end + 1;
    }
    false
}

/// The inside of `[…]`: an IPv6 address (hex digits, ':' and '.') or an IPvFuture (`v1.x`).
fn valid_ip_literal(inner: &str) -> bool {
    if let Some(rest) = inner.strip_prefix(['v', 'V']) {
        let Some((version, address)) = rest.split_once('.') else {
            return false;
        };
        return !version.is_empty()
            && version.bytes().all(|c| c.is_ascii_hexdigit())
            && !address.is_empty()
            && address
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:".contains(&c));
    }
    inner.contains(':')
        && inner
            .bytes()
            .all(|c| c.is_ascii_hexdigit() || c == b':' || c == b'.')
}

/// An http(s) URL with a host (the C++: valid for `QUrl`, scheme http or https, a host). The
/// path, query and fragment do not matter (`QUrl`'s tolerant mode takes any); the authority is
/// checked: user info up to the first '@', a host ([`valid_reg_name`] or an IP literal), a port
/// of digits up to 65535 (or none after the ':').
pub fn is_web_url(text: &str) -> bool {
    let Some(scheme) = starts_with_ignore_case(text, "http://")
        .or_else(|| starts_with_ignore_case(text, "https://"))
    else {
        return false;
    };
    // (A scheme folded to ASCII, "httpſ://", is no valid scheme for QUrl.)
    if !text[..scheme].is_ascii() {
        return false;
    }
    let rest = &text[scheme..];
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let host_port = authority
        .find('@')
        .map_or(authority, |at| &authority[at + 1..]);
    let port = if let Some(literal) = host_port.strip_prefix('[') {
        let Some(close) = literal.find(']') else {
            return false;
        };
        if !valid_ip_literal(&literal[..close]) {
            return false;
        }
        match &literal[close + 1..] {
            "" => "",
            after => match after.strip_prefix(':') {
                Some(port) => port,
                None => return false,
            },
        }
    } else {
        let (host, port) = host_port.rsplit_once(':').unwrap_or((host_port, ""));
        if !is_qt_ip4(host) && !valid_reg_name(host) {
            return false;
        }
        port
    };
    port.bytes().all(|c| c.is_ascii_digit())
        && (port.is_empty() || port.parse::<u32>().is_ok_and(|p| p <= 65535))
}

/// `^[A-Za-z][A-Za-z0-9+.-]+:` — a URL scheme of two or more characters (so not a drive "C:").
fn has_scheme(target: &str) -> bool {
    let b = target.as_bytes();
    if b.is_empty() || !b[0].is_ascii_alphabetic() {
        return false;
    }
    let mut i = 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'+' | b'.' | b'-')) {
        i += 1;
    }
    i >= 2 && i < b.len() && b[i] == b':'
}

/// `QUrl::fromPercentEncoding`: every `%XX` decoded, the bytes read as UTF-8 (an invalid
/// sequence becomes U+FFFD).
fn from_percent_encoding(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let b = s.as_bytes();
    let hex = |c: u8| (c as char).to_digit(16);
    let mut bytes = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            bytes.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        bytes.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The kind of a [`PageCover`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PageCoverKind {
    #[default]
    None,
    File,
    Web,
}

/// A page cover.
#[derive(Debug, Clone, PartialEq)]
pub struct PageCover {
    pub kind: PageCoverKind,
    /// File: the link target as written (`[[assets/okładka.jpg]]` → "assets/okładka.jpg";
    /// resolved like any link); Web: the http(s) URL.
    pub target: String,
    /// The vertical position of the picture in the cover's band: 0 top … 1 bottom (default ½).
    pub position: f64,
}

impl Default for PageCover {
    fn default() -> Self {
        PageCover {
            kind: PageCoverKind::None,
            target: String::new(),
            position: 0.5,
        }
    }
}

/// A link target (or URL) as a cover.
fn cover_of(target: &str) -> PageCover {
    let target = target.trim();
    let mut cover = PageCover::default();
    if target.is_empty() || target.contains(['\n', '\r']) {
        return cover;
    }
    if is_web_url(target) {
        cover.kind = PageCoverKind::Web;
        cover.target = target.to_string();
        return cover;
    }
    // Any other scheme (javascript:, data:, file:; C: is a drive) is no cover.
    if has_scheme(target) {
        return cover;
    }
    cover.kind = PageCoverKind::File;
    cover.target = target.to_string();
    cover
}

/// The icon a property value names (trimmed; quotes of a Logseq value dropped):
/// * an emoji — at most two grapheme clusters, at most 32 UTF-16 units, no letters, no blanks or
///   control characters, and at least one character from U+2000 on (so "1", "-", "ab" are none);
/// * an app icon written as Iconize writes Lucide icons — "Li" and the name in Pascal case
///   (`LiBookOpen` → "book-open", `LiAlarmClock` → "alarm-clock"; a run of digits is a word of
///   its own: `LiHeading1` → "heading-1");
///
/// anything else (other icon packs `FasHome`, `RiHome`, words, links) → None: shown nowhere, kept
/// in the file as it is. Whether an app icon exists in this build is the app's to check.
pub fn parse_page_icon(value: &str) -> PageIcon {
    let v = unquoted(value);
    if let Some(name) = lucide_name(v) {
        if valid_app_name(&name) {
            return PageIcon::app(name);
        }
        return PageIcon::default();
    }
    emoji(v).map_or_else(PageIcon::default, PageIcon::emoji)
}

/// What Brulion writes for `icon`: the emoji itself, or "Li" + the name in Pascal case; "" for
/// None.
pub fn page_icon_value(icon: &PageIcon) -> String {
    match icon.kind {
        PageIconKind::None => String::new(),
        PageIconKind::Emoji => emoji(&icon.name).unwrap_or_default().to_string(),
        PageIconKind::App => {
            if !valid_app_name(&icon.name) {
                return String::new();
            }
            let mut out = String::from("Li");
            let mut upper = true;
            for c in icon.name.chars() {
                if c == '-' {
                    upper = true;
                    continue;
                }
                out.push(if upper { c.to_ascii_uppercase() } else { c });
                upper = false;
            }
            out
        }
    }
}

/// The cover a property value names: `![[file]]`, `[[file]]`, `[[file|alias]]` (an alias and a
/// fragment dropped), `![alt](file)`, `![alt](<file with spaces>)`, a bare path (`assets/a.png`)
/// or an http(s) URL with a host (also inside `![](…)`). A YAML list (an unquoted `[[file]]`) is
/// read by its first item. Anything else (empty, other schemes such as `javascript:` or `data:`,
/// a line break) → None.
pub fn parse_page_cover(value: &Value) -> PageCover {
    let text = match value {
        Value::StringList(items) => match items.first() {
            Some(first) => first.clone(),
            None => return PageCover::default(),
        },
        Value::List(items) => match items.first() {
            Some(first) => first.to_qstring(),
            None => return PageCover::default(),
        },
        Value::String(s) => s.clone(),
        _ => return PageCover::default(),
    };
    let text = unquoted(&text);
    if text.is_empty() {
        return PageCover::default();
    }
    let v = text.strip_prefix('!').unwrap_or(text);
    if v.starts_with("[[") && v.ends_with("]]") && v.len() >= 4 {
        let inner = &v[2..v.len() - 2];
        if inner.contains("]]") || inner.contains("[[") {
            return PageCover::default();
        }
        return match parse_wiki_inner(inner) {
            Some(parts) if !parts.target.is_empty() => cover_of(&parts.target),
            _ => PageCover::default(),
        };
    }
    if v.starts_with('[') {
        // The whole value is the one picture: markdown_destination() reads only a complete link.
        let Some(dest) = markdown_destination(v) else {
            return PageCover::default();
        };
        let target = &v[dest.from..dest.to];
        if is_web_url(target) {
            return cover_of(target);
        }
        return cover_of(&from_percent_encoding(target));
    }
    if text.starts_with('!') {
        return PageCover::default();
    }
    cover_of(text)
}

/// `QString::toDouble`: white space around it allowed; `None` when it is no number, overflows
/// or underflows from non-zero digits (Qt says not ok for both).
fn to_double(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty()
        || t.bytes()
            .any(|b| b.is_ascii_alphabetic() && b != b'e' && b != b'E')
    {
        return None;
    }
    let value: f64 = t.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    if value == 0.0 {
        let mantissa = t.split(['e', 'E']).next().unwrap_or("");
        if mantissa.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
            return None;
        }
    }
    Some(value)
}

/// A `banner_y` value as a position: a number 0 … 1 (also as text, a decimal comma allowed);
/// anything else (out of range, not a number) → the default ½.
pub fn parse_cover_position(value: &Value) -> f64 {
    let v = match value {
        Value::Double(d) => Some(*d),
        Value::Int(i) => Some(*i as f64),
        Value::String(s) => to_double(&unquoted(s).replace(',', ".")),
        _ => None,
    };
    match v {
        Some(v) if v.is_finite() && (0.0..=1.0).contains(&v) => v,
        _ => 0.5,
    }
}

/// What Brulion writes for a cover: `![[target]]` for a file (Banners' own form), the URL for a
/// picture from the internet; "" for None.
pub fn page_cover_value(cover: &PageCover) -> String {
    match cover.kind {
        PageCoverKind::None => String::new(),
        PageCoverKind::Web => cover.target.trim().to_string(),
        PageCoverKind::File => format!("![[{}]]", cover.target.trim()),
    }
}

/// What Brulion writes for a position: the number rounded to two decimals ("0.25", "0", "1")
/// (`QString::number(…, 'g', 3)` of it).
pub fn cover_position_value(position: f64) -> String {
    let position = if position.is_finite() { position } else { 0.5 };
    let rounded = (position.clamp(0.0, 1.0) * 100.0).round() / 100.0;
    let text = format!("{rounded:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    text.to_string()
}

/// The icon and cover of a page.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageLook {
    pub icon: PageIcon,
    pub cover: PageCover,
}

/// The look of a page from its properties as `parse_note` keeps them (`ParsedNote::properties`:
/// keys lower case): `icon`, else `banner_icon`; `banner` with `banner_y`.
pub fn page_look(properties: &Properties) -> PageLook {
    let mut look = PageLook::default();
    for key in [PAGE_ICON_KEY, PAGE_ICON_FALLBACK_KEY] {
        if let Some(Value::String(s)) = properties.get(key) {
            look.icon = parse_page_icon(s);
            if !look.icon.is_none() {
                break;
            }
        }
    }
    let null = Value::Null;
    look.cover = parse_page_cover(properties.get(PAGE_COVER_KEY).unwrap_or(&null));
    if look.cover.kind != PageCoverKind::None {
        look.cover.position =
            parse_cover_position(properties.get(PAGE_COVER_POSITION_KEY).unwrap_or(&null));
    }
    look
}
