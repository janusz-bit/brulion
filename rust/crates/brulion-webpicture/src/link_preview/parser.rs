//! Bounded linear-time, zero-recursion HTML `<meta>` / OpenGraph / Twitter Card / `<title>` /
//! oEmbed parser (`#![forbid(unsafe_code)]`).

use brulion_qurl::Url;

use crate::link_preview::json::{JsonScalar, parse_flat_object};
use crate::link_preview::{LinkPreview, OEmbedMetadata, normalize_preview_url, resolve_public_url};
use crate::picture::is_private_host;

/// Maximum number of leading HTML bytes scanned before stopping (also stops immediately at `</head>`).
pub const MAX_HTML_SCAN_BYTES: usize = 256 * 1024;
/// Maximum Unicode scalar values kept for [`LinkPreview::title`].
pub const MAX_TITLE_CHARS: usize = 240;
/// Maximum Unicode scalar values kept for [`LinkPreview::description`].
pub const MAX_DESCRIPTION_CHARS: usize = 500;
/// Maximum Unicode scalar values kept for [`LinkPreview::site_name`].
pub const MAX_SITE_NAME_CHARS: usize = 120;

const MAX_TAG_BYTES: usize = 8 * 1024;
const MAX_ATTRS_PER_TAG: usize = 64;
const MAX_OEMBED_JSON_BYTES: usize = 64 * 1024;
const MAX_ENTITY_BODY: usize = 16;

/// Returns `true` when `content_type` represents an HTML or XHTML document.
pub fn is_html_content_type(content_type: &str) -> bool {
    let media = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(media.as_str(), "text/html" | "application/xhtml+xml")
}

/// Returns `true` when `content_type` represents a JSON or oEmbed JSON response.
pub fn is_json_content_type(content_type: &str) -> bool {
    let media = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        media.as_str(),
        "application/json" | "application/json+oembed"
    )
}

/// Decodes common HTML named and numeric (`&#...;` / `&#x...;`) character references in a single
/// linear pass without double-decoding and preserving UTF-8 diacritics cleanly.
pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some((decoded, consumed)) = decode_entity_at(&input[i..])
        {
            out.push(decoded);
            i += consumed;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\u{FFFD}');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn decode_entity_at(slice: &str) -> Option<(char, usize)> {
    let rest = slice.strip_prefix('&')?;
    let limit = rest.len().min(MAX_ENTITY_BODY + 1);
    let semi = rest.as_bytes()[..limit].iter().position(|&b| b == b';')?;
    if semi == 0 {
        return None;
    }
    let body = &rest[..semi];
    let consumed = 1 + semi + 1;

    if let Some(num) = body.strip_prefix('#') {
        let cp = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            if hex.is_empty() || hex.len() > 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            u32::from_str_radix(hex, 16).ok()?
        } else {
            if num.is_empty() || num.len() > 7 || !num.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            num.parse::<u32>().ok()?
        };
        if cp == 0 || (0xD800..=0xDFFF).contains(&cp) || cp > 0x10_FFFF {
            return None;
        }
        let ch = char::from_u32(cp)?;
        return Some((ch, consumed));
    }

    let ch = match body {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{00A0}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "laquo" => '\u{00AB}',
        "raquo" => '\u{00BB}',
        "copy" => '\u{00A9}',
        "reg" => '\u{00AE}',
        "trade" => '\u{2122}',
        "middot" => '\u{00B7}',
        "bull" => '\u{2022}',
        _ => return None,
    };
    Some((ch, consumed))
}

/// Cleans decoded text for a preview card field: collapses whitespace runs into single ASCII
/// spaces, drops control characters, trims ends, and caps at `max_chars` Unicode scalar values.
fn clean_text_field(raw: &str, max_chars: usize) -> Option<String> {
    let mut out = String::new();
    let mut count = 0usize;
    let mut pending_space = false;

    for ch in raw.chars() {
        if ch.is_whitespace() || ch == '\u{00A0}' {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }
        if pending_space {
            if count >= max_chars {
                break;
            }
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        if count >= max_chars {
            break;
        }
        out.push(ch);
        count += 1;
    }

    let trimmed = out.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Bounds raw HTML bytes to `max_bytes` without slicing in the middle of a multi-byte UTF-8 char.
fn bound_utf8_prefix(bytes: &[u8], max_bytes: usize) -> &[u8] {
    if bytes.len() <= max_bytes {
        return bytes;
    }
    let mut end = max_bytes;
    let mut back = 0;
    while end > 0 && back < 4 && (bytes[end - 1] & 0b1100_0000) == 0b1000_0000 {
        end -= 1;
        back += 1;
    }
    if end > 0 {
        let lead = bytes[end - 1];
        let expected = if lead & 0b1000_0000 == 0 {
            1
        } else if lead & 0b1110_0000 == 0b1100_0000 {
            2
        } else if lead & 0b1111_0000 == 0b1110_0000 {
            3
        } else if lead & 0b1111_1000 == 0b1111_0000 {
            4
        } else {
            1
        };
        if max_bytes - (end - 1) < expected {
            end -= 1;
        }
    }
    &bytes[..end]
}

fn find_ascii_ci(haystack: &[u8], start: usize, needle_lower: &[u8]) -> Option<usize> {
    if needle_lower.is_empty() || start + needle_lower.len() > haystack.len() {
        return None;
    }
    let limit = haystack.len() - needle_lower.len();
    let first = needle_lower[0];
    let mut i = start;
    while i <= limit {
        if haystack[i].to_ascii_lowercase() == first {
            let mut matched = true;
            for (k, &want) in needle_lower.iter().enumerate().skip(1) {
                if haystack[i + k].to_ascii_lowercase() != want {
                    matched = false;
                    break;
                }
            }
            if matched {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn find_bytes(haystack: &[u8], start: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || start + needle.len() > haystack.len() {
        return None;
    }
    haystack[start..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|rel| start + rel)
}

fn floor_char_boundary(text: &str, index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    let mut idx = index;
    while idx > 0 && !text.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

/// Scans an open tag `<name ...>` starting at `<` (index `start`), returning
/// `(tag_name_lower, attrs, next_index)`. Never scans past `MAX_TAG_BYTES` and always advances
/// to a valid UTF-8 character boundary.
fn scan_tag(text: &str, start: usize) -> (String, Vec<(String, &str)>, usize) {
    let bytes = text.as_bytes();
    let max_end = floor_char_boundary(text, start.saturating_add(MAX_TAG_BYTES));
    let mut i = start + 1;

    let name_start = i;
    while i < max_end
        && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b':' | b'_'))
    {
        i += 1;
    }
    let tag_name = text[name_start..i].to_ascii_lowercase();
    let mut attrs = Vec::new();

    while i < max_end {
        while i < max_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= max_end {
            break;
        }
        if bytes[i] == b'>' {
            i += 1;
            break;
        }
        if bytes[i] == b'/' {
            i += 1;
            if i < max_end && bytes[i] == b'>' {
                i += 1;
                break;
            }
            continue;
        }

        // Attribute name
        let key_start = i;
        while i < max_end
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'=' | b'>' | b'/')
        {
            i += 1;
        }
        if i == key_start {
            i += 1;
            continue;
        }
        let key = text[key_start..i].to_ascii_lowercase();

        while i < max_end && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if i < max_end && bytes[i] == b'=' {
            i += 1;
            while i < max_end && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < max_end && matches!(bytes[i], b'"' | b'\'') {
                let quote = bytes[i];
                i += 1;
                let val_start = i;
                while i < max_end && bytes[i] != quote {
                    i += 1;
                }
                let slice = &text[val_start..i];
                if i < max_end && bytes[i] == quote {
                    i += 1;
                }
                slice
            } else {
                let val_start = i;
                while i < max_end && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                &text[val_start..i]
            }
        } else {
            ""
        };

        if attrs.len() < MAX_ATTRS_PER_TAG {
            attrs.push((key, val));
        }
    }

    (tag_name, attrs, i.max(start + 1))
}

fn attr_value<'a>(attrs: &[(String, &'a str)], name: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == name).map(|(_, v)| *v)
}

/// Detailed HTML parse result used internally by [`crate::link_preview::LinkPreviewFetcher`].
#[derive(Debug, Clone)]
pub(crate) struct ParsedHtmlPreview {
    pub preview: LinkPreview,
    pub title_is_fallback: bool,
}

/// Parses OpenGraph, Twitter Card, `<title>`, canonical `<link>`, favicon, and oEmbed discovery
/// metadata from an HTML byte slice using [`is_private_host`].
pub fn parse_html_link_preview(base_url: &Url, html: &[u8]) -> LinkPreview {
    parse_html_link_preview_with(base_url, html, &is_private_host)
}

/// Parses link preview metadata from an HTML byte slice using a custom `is_private` host check.
pub fn parse_html_link_preview_with(
    base_url: &Url,
    html: &[u8],
    is_private: &dyn Fn(&str) -> bool,
) -> LinkPreview {
    parse_html_link_preview_detailed(base_url, html, is_private).preview
}

pub(crate) fn parse_html_link_preview_detailed(
    base_url: &Url,
    html: &[u8],
    is_private: &dyn Fn(&str) -> bool,
) -> ParsedHtmlPreview {
    let bounded = bound_utf8_prefix(html, MAX_HTML_SCAN_BYTES);
    let owned = String::from_utf8_lossy(bounded);
    let text = owned.strip_prefix('\u{FEFF}').unwrap_or(&owned);
    let bytes = text.as_bytes();

    let mut og_title: Option<String> = None;
    let mut tw_title: Option<String> = None;
    let mut html_title: Option<String> = None;

    let mut og_desc: Option<String> = None;
    let mut tw_desc: Option<String> = None;
    let mut meta_desc: Option<String> = None;

    let mut og_site: Option<String> = None;
    let mut app_name: Option<String> = None;

    let mut og_url: Option<String> = None;
    let mut canonical_url: Option<String> = None;

    let mut og_image_secure: Option<String> = None;
    let mut og_image_url: Option<String> = None;
    let mut og_image: Option<String> = None;
    let mut tw_image_src: Option<String> = None;
    let mut tw_image: Option<String> = None;

    let mut favicon_icon: Option<String> = None;
    let mut favicon_apple: Option<String> = None;
    let mut oembed_url: Option<String> = None;

    let mut i = 0;
    while i < bytes.len() {
        let Some(lt_rel) = bytes[i..].iter().position(|&b| b == b'<') else {
            break;
        };
        i += lt_rel;

        // HTML comment: <!-- ... -->
        if bytes.get(i..i + 4) == Some(b"<!--") {
            match find_bytes(bytes, i + 4, b"-->") {
                Some(end) => i = end + 3,
                None => break,
            }
            continue;
        }

        // Closing tag: </...>
        if bytes.get(i + 1) == Some(&b'/') {
            let name_start = i + 2;
            let mut j = name_start;
            while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                j += 1;
            }
            let close_name = text[name_start..j].to_ascii_lowercase();
            let next_gt = bytes[j..]
                .iter()
                .position(|&b| b == b'>')
                .map_or(bytes.len(), |p| j + p + 1);
            if close_name == "head" {
                break;
            }
            i = next_gt.max(i + 1);
            continue;
        }

        // Skip doctype / processing instructions: <!...> or <?...>
        if matches!(bytes.get(i + 1), Some(b'!' | b'?')) {
            i = bytes[i + 1..]
                .iter()
                .position(|&b| b == b'>')
                .map_or(bytes.len(), |p| i + 1 + p + 1);
            continue;
        }

        // Non-tag `<` (e.g. stray `<` in text)
        if !matches!(bytes.get(i + 1), Some(b) if b.is_ascii_alphabetic()) {
            i += 1;
            continue;
        }

        let (tag_name, attrs, next_i) = scan_tag(text, i);
        i = next_i;

        match tag_name.as_str() {
            "script" => match find_ascii_ci(bytes, i, b"</script") {
                Some(end) => {
                    i = bytes[end + 8..]
                        .iter()
                        .position(|&b| b == b'>')
                        .map_or(bytes.len(), |p| end + 8 + p + 1);
                }
                None => break,
            },
            "style" => match find_ascii_ci(bytes, i, b"</style") {
                Some(end) => {
                    i = bytes[end + 7..]
                        .iter()
                        .position(|&b| b == b'>')
                        .map_or(bytes.len(), |p| end + 7 + p + 1);
                }
                None => break,
            },
            "title" => {
                let end_limit = floor_char_boundary(text, i.saturating_add(MAX_TAG_BYTES));
                if let Some(close) = find_ascii_ci(&bytes[..end_limit], i, b"</title") {
                    if html_title.is_none() {
                        let decoded = decode_html_entities(&text[i..close]);
                        html_title = clean_text_field(&decoded, MAX_TITLE_CHARS);
                    }
                    i = bytes[close + 7..]
                        .iter()
                        .position(|&b| b == b'>')
                        .map_or(bytes.len(), |p| close + 7 + p + 1);
                }
            }
            "meta" => {
                let Some(content_raw) = attr_value(&attrs, "content") else {
                    continue;
                };
                let key = attr_value(&attrs, "property")
                    .or_else(|| attr_value(&attrs, "name"))
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if key.is_empty() {
                    continue;
                }
                let decoded = decode_html_entities(content_raw);
                match key.as_str() {
                    "og:title" if og_title.is_none() => {
                        og_title = clean_text_field(&decoded, MAX_TITLE_CHARS);
                    }
                    "twitter:title" if tw_title.is_none() => {
                        tw_title = clean_text_field(&decoded, MAX_TITLE_CHARS);
                    }
                    "og:description" if og_desc.is_none() => {
                        og_desc = clean_text_field(&decoded, MAX_DESCRIPTION_CHARS);
                    }
                    "twitter:description" if tw_desc.is_none() => {
                        tw_desc = clean_text_field(&decoded, MAX_DESCRIPTION_CHARS);
                    }
                    "description" if meta_desc.is_none() => {
                        meta_desc = clean_text_field(&decoded, MAX_DESCRIPTION_CHARS);
                    }
                    "og:site_name" if og_site.is_none() => {
                        og_site = clean_text_field(&decoded, MAX_SITE_NAME_CHARS);
                    }
                    "application-name" if app_name.is_none() => {
                        app_name = clean_text_field(&decoded, MAX_SITE_NAME_CHARS);
                    }
                    "og:url" if og_url.is_none() => {
                        og_url = resolve_public_url(base_url, &decoded, is_private)
                            .map(|u| u.to_encoded());
                    }
                    "og:image:secure_url" if og_image_secure.is_none() => {
                        og_image_secure = resolve_public_url(base_url, &decoded, is_private)
                            .map(|u| u.to_encoded());
                    }
                    "og:image:url" if og_image_url.is_none() => {
                        og_image_url = resolve_public_url(base_url, &decoded, is_private)
                            .map(|u| u.to_encoded());
                    }
                    "og:image" if og_image.is_none() => {
                        og_image = resolve_public_url(base_url, &decoded, is_private)
                            .map(|u| u.to_encoded());
                    }
                    "twitter:image:src" if tw_image_src.is_none() => {
                        tw_image_src = resolve_public_url(base_url, &decoded, is_private)
                            .map(|u| u.to_encoded());
                    }
                    "twitter:image" if tw_image.is_none() => {
                        tw_image = resolve_public_url(base_url, &decoded, is_private)
                            .map(|u| u.to_encoded());
                    }
                    _ => {}
                }
            }
            "link" => {
                let Some(rel_raw) = attr_value(&attrs, "rel") else {
                    continue;
                };
                let Some(href_raw) = attr_value(&attrs, "href") else {
                    continue;
                };
                let href_decoded = decode_html_entities(href_raw);
                let mut is_canonical = false;
                let mut is_alternate = false;
                let mut is_icon = false;
                let mut is_apple_icon = false;
                for tok in rel_raw.split_ascii_whitespace() {
                    if tok.eq_ignore_ascii_case("canonical") {
                        is_canonical = true;
                    } else if tok.eq_ignore_ascii_case("alternate") {
                        is_alternate = true;
                    } else if tok.eq_ignore_ascii_case("icon") {
                        is_icon = true;
                    } else if tok.eq_ignore_ascii_case("apple-touch-icon")
                        || tok.eq_ignore_ascii_case("apple-touch-icon-precomposed")
                    {
                        is_apple_icon = true;
                    }
                }

                if is_canonical && canonical_url.is_none() {
                    canonical_url = resolve_public_url(base_url, &href_decoded, is_private)
                        .map(|u| u.to_encoded());
                }
                if is_alternate && oembed_url.is_none() {
                    let link_type = attr_value(&attrs, "type")
                        .unwrap_or("")
                        .split(';')
                        .next()
                        .unwrap_or("")
                        .trim();
                    if link_type.eq_ignore_ascii_case("application/json+oembed") {
                        oembed_url = resolve_public_url(base_url, &href_decoded, is_private)
                            .map(|u| u.to_encoded());
                    }
                }
                if is_icon && favicon_icon.is_none() {
                    favicon_icon = resolve_public_url(base_url, &href_decoded, is_private)
                        .map(|u| u.to_encoded());
                } else if is_apple_icon && favicon_apple.is_none() {
                    favicon_apple = resolve_public_url(base_url, &href_decoded, is_private)
                        .map(|u| u.to_encoded());
                }
            }
            _ => {}
        }
    }

    let (title, title_is_fallback) = if let Some(t) = og_title.or(tw_title) {
        (Some(t), false)
    } else if let Some(t) = html_title {
        (Some(t), true)
    } else {
        (None, false)
    };

    let fallback_url = normalize_preview_url(base_url)
        .map(|u| u.to_encoded())
        .unwrap_or_else(|| base_url.to_encoded());
    let url = og_url.or(canonical_url).unwrap_or(fallback_url);

    let preview = LinkPreview {
        url,
        title,
        description: og_desc.or(tw_desc).or(meta_desc),
        site_name: og_site.or(app_name),
        image_url: og_image_secure
            .or(og_image_url)
            .or(og_image)
            .or(tw_image_src)
            .or(tw_image),
        favicon_url: favicon_icon.or(favicon_apple),
        oembed_url,
    };
    ParsedHtmlPreview {
        preview,
        title_is_fallback,
    }
}

/// Parses an oEmbed JSON payload using [`is_private_host`] for URL validation.
///
/// The `html` field is intentionally ignored to prevent script/iframe injection; `thumbnail_url`
/// (and `url` for `type == "photo"`) are strictly validated as public `http(s)` URLs.
pub fn parse_oembed_json(base_url: &Url, json: &[u8]) -> Option<OEmbedMetadata> {
    parse_oembed_json_with(base_url, json, &is_private_host)
}

/// Parses an oEmbed JSON payload using a custom `is_private` host check.
pub fn parse_oembed_json_with(
    base_url: &Url,
    json: &[u8],
    is_private: &dyn Fn(&str) -> bool,
) -> Option<OEmbedMetadata> {
    let map = parse_flat_object(json, MAX_OEMBED_JSON_BYTES)?;

    let str_field = |key: &str| -> Option<&str> {
        match map.get(key) {
            Some(JsonScalar::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    };

    let kind = str_field("type").and_then(|s| clean_text_field(s, 32));
    let title = str_field("title").and_then(|s| clean_text_field(s, MAX_TITLE_CHARS));
    let description =
        str_field("description").and_then(|s| clean_text_field(s, MAX_DESCRIPTION_CHARS));
    let author_name =
        str_field("author_name").and_then(|s| clean_text_field(s, MAX_SITE_NAME_CHARS));
    let provider_name =
        str_field("provider_name").and_then(|s| clean_text_field(s, MAX_SITE_NAME_CHARS));

    let mut thumbnail_url = str_field("thumbnail_url")
        .and_then(|raw| resolve_public_url(base_url, raw, is_private))
        .map(|u| u.to_encoded());
    if thumbnail_url.is_none()
        && kind
            .as_deref()
            .is_some_and(|k| k.eq_ignore_ascii_case("photo"))
    {
        thumbnail_url = str_field("url")
            .and_then(|raw| resolve_public_url(base_url, raw, is_private))
            .map(|u| u.to_encoded());
    }

    let meta = OEmbedMetadata {
        kind,
        title,
        description,
        author_name,
        provider_name,
        thumbnail_url,
    };
    if meta.title.is_none()
        && meta.description.is_none()
        && meta.provider_name.is_none()
        && meta.author_name.is_none()
        && meta.thumbnail_url.is_none()
    {
        return None;
    }
    Some(meta)
}
