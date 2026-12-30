//! Pure-Rust, `#![forbid(unsafe_code)]`, SSRF-guarded link preview parser, fetcher, and
//! device-local cache (OpenGraph / Twitter Card / `<title>` / oEmbed).

pub mod cache;
pub mod fetcher;
pub mod json;
pub mod parser;
pub mod sha256;

use brulion_qurl::{ParsingMode, Url};

use crate::picture::{is_private_host, web_url};

pub use cache::{
    CachedLinkPreview, DEFAULT_PREVIEW_CACHE_BYTES, DEFAULT_PREVIEW_CACHE_ENTRIES,
    DEFAULT_PREVIEW_TTL_SECS, LinkPreviewCache, PREVIEW_TOUCH_INTERVAL_SECS, StdCacheFs,
};
pub use fetcher::{
    DEFAULT_MAX_HTML_BYTES, DEFAULT_MAX_OEMBED_BYTES, DEFAULT_PREVIEW_TIMEOUT_MS, LinkPreviewError,
    LinkPreviewEvent, LinkPreviewFetcher, link_preview_error_name,
};
pub use parser::{
    MAX_DESCRIPTION_CHARS, MAX_HTML_SCAN_BYTES, MAX_SITE_NAME_CHARS, MAX_TITLE_CHARS,
    decode_html_entities, is_html_content_type, is_json_content_type, parse_html_link_preview,
    parse_html_link_preview_with, parse_oembed_json, parse_oembed_json_with,
};
pub use sha256::{sha256, sha256_hex};

/// Maximum encoded byte length allowed for any preview URL (canonical, image, favicon, oEmbed).
pub const MAX_URL_BYTES: usize = 2048;

/// Extracted, sanitized metadata for a web bookmark preview card.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LinkPreview {
    /// Canonical (or normalized fetched) public `http(s)` URL.
    pub url: String,
    /// Page title (`og:title` > `twitter:title` > oEmbed `title` > `<title>`).
    pub title: Option<String>,
    /// Page description (`og:description` > `twitter:description` > `meta[name=description]` > oEmbed).
    pub description: Option<String>,
    /// Publisher / site name (`og:site_name` > `application-name` > oEmbed `provider_name`).
    pub site_name: Option<String>,
    /// Strictly validated public `http(s)` thumbnail URL (never `javascript:`, `data:`, or private hosts).
    pub image_url: Option<String>,
    /// Strictly validated public `http(s)` favicon URL.
    pub favicon_url: Option<String>,
    /// Strictly validated public `http(s)` oEmbed JSON endpoint URL.
    pub oembed_url: Option<String>,
}

impl LinkPreview {
    /// Returns `true` when no human-visible metadata fields were extracted.
    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.description.is_none()
            && self.site_name.is_none()
            && self.image_url.is_none()
    }

    /// Merges sanitized oEmbed metadata into this preview.
    ///
    /// When `override_fallback_title` is `true` (the existing title came only from `<title>`),
    /// an oEmbed `title` replaces it. Otherwise oEmbed fills only missing fields.
    pub fn apply_oembed(&mut self, oembed: &OEmbedMetadata, override_fallback_title: bool) {
        if let Some(title) = &oembed.title
            && (self.title.is_none() || override_fallback_title)
        {
            self.title = Some(title.clone());
        }
        if self.description.is_none()
            && let Some(desc) = &oembed.description
        {
            self.description = Some(desc.clone());
        }
        if self.site_name.is_none()
            && let Some(provider) = &oembed.provider_name
        {
            self.site_name = Some(provider.clone());
        }
        if self.image_url.is_none()
            && let Some(thumb) = &oembed.thumbnail_url
        {
            self.image_url = Some(thumb.clone());
        }
    }
}

/// Sanitized subset of an oEmbed JSON response (the `html` field is intentionally ignored).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OEmbedMetadata {
    pub kind: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub author_name: Option<String>,
    pub provider_name: Option<String>,
    pub thumbnail_url: Option<String>,
}

pub(crate) fn has_control_chars(text: &str) -> bool {
    text.bytes().any(|b| b < 0x20 || b == 0x7F)
}

/// Returns `true` if `url` is a valid public `http://` or `https://` URL with no userinfo,
/// non-empty non-private host, and encoded length within [`MAX_URL_BYTES`].
pub(crate) fn is_valid_public_url(url: &Url, is_private: &dyn Fn(&str) -> bool) -> bool {
    if !url.is_valid() {
        return false;
    }
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return false;
    }
    if url.has_user_info() || !url.user_info_is_empty() {
        return false;
    }
    let host = url.host();
    if host.is_empty() || is_private(&host) {
        return false;
    }
    let encoded = url.to_encoded();
    !encoded.is_empty() && encoded.len() <= MAX_URL_BYTES && !has_control_chars(&encoded)
}

/// Validates that `raw` is a public `http://` or `https://` URL without userinfo or control chars.
pub fn validate_public_preview_url(raw: &str) -> Option<Url> {
    validate_public_preview_url_with(raw, &is_private_host)
}

/// Validates that `raw` is a public `http://` or `https://` URL using a custom `is_private` check.
pub fn validate_public_preview_url_with(
    raw: &str,
    is_private: &dyn Fn(&str) -> bool,
) -> Option<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_BYTES || has_control_chars(trimmed) {
        return None;
    }
    let url = web_url(trimmed)?;
    is_valid_public_url(&url, is_private).then_some(url)
}

/// Checks whether `raw` begins with an explicit RFC 3986 scheme (`scheme:`).
fn explicit_scheme(raw: &str) -> Option<&str> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b':' {
            return Some(&raw[..idx]);
        }
        if !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
            return None;
        }
    }
    None
}

/// Resolves an absolute or relative URL string against `base_url` and validates that the result
/// is a public `http://` or `https://` URL with no userinfo and non-private host.
pub(crate) fn resolve_public_url(
    base_url: &Url,
    raw: &str,
    is_private: &dyn Fn(&str) -> bool,
) -> Option<Url> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_URL_BYTES || has_control_chars(trimmed) {
        return None;
    }
    if let Some(scheme) = explicit_scheme(trimmed) {
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        return validate_public_preview_url_with(trimmed, is_private);
    }
    if !base_url.is_valid() {
        return None;
    }
    let mut rel = Url::parse(trimmed, ParsingMode::Strict);
    if !rel.is_valid() {
        rel = Url::parse(trimmed, ParsingMode::Tolerant);
    }
    if !rel.is_valid() {
        return None;
    }
    let resolved = base_url.resolved(&rel);
    is_valid_public_url(&resolved, is_private).then_some(resolved)
}

/// Normalizes a preview URL for caching: strips `#fragment`, drops default ports (`:80` for
/// `http`, `:443` for `https`), and ensures an empty path becomes `/`.
pub fn normalize_preview_url(url: &Url) -> Option<Url> {
    if !url.is_valid() {
        return None;
    }
    let scheme = url.scheme();
    if (scheme != "http" && scheme != "https")
        || url.host().is_empty()
        || url.has_user_info()
        || !url.user_info_is_empty()
    {
        return None;
    }

    let mut clean = url.clone();
    clean.set_fragment(None);
    let encoded = clean.to_encoded();
    let sep = encoded.find("://")?;
    let auth_start = sep + 3;
    let rest = &encoded[auth_start..];
    let auth_end_rel = rest.find(['/', '?']).unwrap_or(rest.len());
    let mut authority = &rest[..auth_end_rel];
    let after_auth = &rest[auth_end_rel..];

    let default_port_suffix = match (scheme, clean.port()) {
        ("http", 80) => Some(":80"),
        ("https", 443) => Some(":443"),
        _ => None,
    };
    if let Some(suffix) = default_port_suffix
        && let Some(stripped) = authority.strip_suffix(suffix)
    {
        authority = stripped;
    }

    let mut rebuilt = String::with_capacity(encoded.len() + 1);
    rebuilt.push_str(&encoded[..auth_start]);
    rebuilt.push_str(authority);
    if after_auth.is_empty() || after_auth.starts_with('?') {
        rebuilt.push('/');
    }
    rebuilt.push_str(after_auth);

    let normalized = Url::parse(&rebuilt, ParsingMode::Strict);
    normalized.is_valid().then_some(normalized)
}

/// Returns the lowercase 64-char SHA-256 hex cache key for a normalized URL.
pub fn preview_cache_key(url: &Url) -> String {
    let encoded = normalize_preview_url(url)
        .map(|u| u.to_encoded())
        .unwrap_or_else(|| url.to_encoded());
    sha256_hex(encoded.as_bytes())
}
