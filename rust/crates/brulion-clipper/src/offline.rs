//! Pure-Rust, `#![forbid(unsafe_code)]`, strictly iterative offline archiving engine for social
//! posts (X, Bluesky, Reddit), media/developer embeds (YouTube, Vimeo, Spotify, SoundCloud, Loom,
//! CodePen, Figma), and arbitrary web pages/articles.
//!
//! Security invariants:
//! * Every input URL is validated through [`brulion_webpicture::validate_public_preview_url`]
//!   (public `http://` / `https://` only; rejects userinfo credentials, control chars, >2048 bytes,
//!   and loopback/RFC1918/link-local/CGNAT/ULA/local-DNS hosts).
//! * Fetch plans point solely to allowlisted public unauthenticated endpoints (official oEmbed,
//!   public FxTwitter / VxTwitter / syndication / ATProto / Reddit JSON enrichment, or the target page itself).
//! * Zero raw untrusted network HTML is ever emitted into Markdown: social blockquotes are parsed
//!   through `brulion-markdown::{xembed,socialembed}` and re-serialized strictly HTML-escaped with
//!   zero `<script>` tags so they safely round-trip back through the offline parsers.
//! * Media URLs extracted from enrichment JSON are strictly host-allowlisted and validated as
//!   public `https://` (or `http://` for test/direct web-page assets via caller validation).
//! * Zero recursion across all functions.

use brulion_markdown::mediaembed::{MediaEmbedProvider, parse_media_embed_url};
use brulion_markdown::socialembed::{
    SocialEmbed, SocialEmbedProvider, SocialEmbedRun, parse_social_embed_html,
    parse_social_embed_url,
};
use brulion_markdown::xembed::{XEmbedRun, XPostEmbed, parse_x_embed_html, parse_x_post_url};
use brulion_markdown::youtubeembed::parse_youtube_url;
use brulion_qtjson::{Value as JsonValue, parse as parse_json};
use brulion_qurl::{ParsingMode, Url};
use brulion_util::strings::utf16_len;
use brulion_webpicture::{
    LinkPreview, is_private_host, parse_html_link_preview, parse_oembed_json,
    validate_public_preview_url,
};

/// Maximum number of images archived for a single social post or embed.
pub const MAX_POST_IMAGES: usize = 4;
/// Maximum number of images archived for a full web page/article.
pub const MAX_PAGE_IMAGES: usize = 12;
/// Maximum byte size of a single archived image (5 MiB).
pub const MAX_ARCHIVE_IMAGE_BYTES: usize = 5 * 1024 * 1024;
/// Maximum combined byte size of archived images per URL (20 MiB).
pub const MAX_ARCHIVE_TOTAL_IMAGE_BYTES: usize = 20 * 1024 * 1024;
/// Maximum byte size of an oEmbed JSON response (64 KiB).
pub const MAX_OEMBED_RESPONSE_BYTES: usize = 64 * 1024;
/// Maximum byte size of social enrichment JSON (128 KiB for X/Bluesky, 256 KiB for Reddit).
pub const MAX_SOCIAL_JSON_BYTES: usize = 128 * 1024;
/// Maximum byte size of Reddit thread JSON (256 KiB).
pub const MAX_REDDIT_JSON_BYTES: usize = 256 * 1024;
/// Maximum byte size of a fetched web page HTML document (2 MiB).
pub const MAX_WEBPAGE_HTML_BYTES: usize = 2 * 1024 * 1024;
/// Maximum byte length of serialized offline Markdown snippet / excerpt.
const MAX_SUMMARY_DESC_CHARS: usize = 420;
/// Maximum Reddit selftext excerpt kept inside an inline blockquote.
const MAX_REDDIT_BODY_CHARS: usize = 1800;

/// Direct binary file extensions excluded from HTML offline archiving.
const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "gif", "webp", "avif", "svg", "bmp", "ico", "mp3", "wav", "ogg",
    "m4a", "flac", "aac", "opus", "mp4", "webm", "mov", "ogv", "m4v", "mkv", "pdf", "zip", "gz",
    "tar", "7z", "rar", "dmg", "exe", "apk", "aab", "wasm", "bin", "iso",
];

/// Supported offline archive target kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OfflineArchiveKind {
    XPost,
    BlueskyPost,
    RedditPost,
    YouTube,
    Media,
    Developer,
    WebPage,
}

impl OfflineArchiveKind {
    /// Stable lowercase identifier exposed across RPC, CLI, and frontend.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::XPost => "x_post",
            Self::BlueskyPost => "bluesky_post",
            Self::RedditPost => "reddit_post",
            Self::YouTube => "youtube",
            Self::Media => "media",
            Self::Developer => "developer",
            Self::WebPage => "webpage",
        }
    }
}

/// Validated, classified public URL ready for offline archiving.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineTarget {
    pub kind: OfflineArchiveKind,
    pub canonical_url: String,
    pub provider: String,
    pub item_id: Option<String>,
    pub author_handle: Option<String>,
    pub community: Option<String>,
    pub at_uri: Option<String>,
    pub is_webpage_html: bool,
}

/// Expected response format of a single fetch step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchFormat {
    Json,
    Html,
}

/// Single allowlisted, bounded unauthenticated HTTP GET step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchStep {
    pub url: String,
    pub format: FetchFormat,
    pub max_bytes: usize,
    pub accept: &'static str,
}

/// Ordered allowlisted fetch plan for an [`OfflineTarget`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineFetchPlan {
    pub primary: FetchStep,
    pub enrichment: Option<FetchStep>,
    pub enrichment_fallbacks: Vec<FetchStep>,
}

impl OfflineFetchPlan {
    /// Ordered enrichment steps to try until one yields parsed metadata/images.
    pub fn enrichment_steps(&self) -> Vec<&FetchStep> {
        let mut out = Vec::with_capacity(1 + self.enrichment_fallbacks.len());
        if let Some(step) = &self.enrichment {
            out.push(step);
        }
        for step in &self.enrichment_fallbacks {
            out.push(step);
        }
        out
    }
}

/// Parsed social/media payload extracted from allowlisted enrichment JSON.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SocialEnrichment {
    pub text: Option<String>,
    pub title: Option<String>,
    pub author_name: Option<String>,
    pub author_handle: Option<String>,
    pub date_label: Option<String>,
    pub lang: Option<String>,
    pub image_urls: Vec<String>,
}

/// Percent-encode a string strictly per RFC 3986 unreserved characters for query parameters.
pub fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Returns `true` when `path` ends with a known direct binary/media extension.
fn has_binary_extension(path: &str) -> bool {
    let clean = path.split(['?', '#']).next().unwrap_or(path);
    let last = clean.rsplit('/').next().unwrap_or(clean);
    let Some((_, ext)) = last.rsplit_once('.') else {
        return false;
    };
    let lower = ext.to_ascii_lowercase();
    BINARY_EXTENSIONS.contains(&lower.as_str())
}

/// Validates and classifies a public `http(s)` URL for offline archiving.
///
/// Rejects malformed URLs, non-`http(s)` schemes, userinfo credentials, control chars, >2048 bytes,
/// private/loopback/RFC1918/link-local/CGNAT/ULA/local-DNS hosts, and direct binary file URLs.
pub fn classify_offline_url(raw: &str) -> Option<OfflineTarget> {
    let validated = validate_public_preview_url(raw)?;
    let encoded = validated.to_encoded();

    if let Some(x) = parse_x_post_url(&encoded) {
        return Some(OfflineTarget {
            kind: OfflineArchiveKind::XPost,
            canonical_url: x.canonical_url,
            provider: "x".to_owned(),
            item_id: Some(x.status_id),
            author_handle: x.handle,
            community: None,
            at_uri: None,
            is_webpage_html: false,
        });
    }

    if let Some(social) = parse_social_embed_url(&encoded) {
        return match social.provider {
            SocialEmbedProvider::Bluesky => {
                let at_uri = social.item_id.split_once('/').and_then(|(actor, rkey)| {
                    actor
                        .starts_with("did:")
                        .then(|| format!("at://{actor}/app.bsky.feed.post/{rkey}"))
                });
                Some(OfflineTarget {
                    kind: OfflineArchiveKind::BlueskyPost,
                    canonical_url: social.canonical_url,
                    provider: "bluesky".to_owned(),
                    item_id: Some(social.item_id),
                    author_handle: social.author_handle,
                    community: None,
                    at_uri,
                    is_webpage_html: false,
                })
            }
            SocialEmbedProvider::Reddit => Some(OfflineTarget {
                kind: OfflineArchiveKind::RedditPost,
                canonical_url: social.canonical_url,
                provider: "reddit".to_owned(),
                item_id: Some(social.item_id),
                author_handle: social.author_handle,
                community: social.community,
                at_uri: None,
                is_webpage_html: false,
            }),
            SocialEmbedProvider::CodePen => Some(OfflineTarget {
                kind: OfflineArchiveKind::Developer,
                canonical_url: social.canonical_url,
                provider: "codepen".to_owned(),
                item_id: Some(social.item_id),
                author_handle: social.author_handle,
                community: None,
                at_uri: None,
                is_webpage_html: true,
            }),
            SocialEmbedProvider::Figma => Some(OfflineTarget {
                kind: OfflineArchiveKind::Developer,
                canonical_url: social.canonical_url,
                provider: "figma".to_owned(),
                item_id: Some(social.item_id),
                author_handle: None,
                community: None,
                at_uri: None,
                is_webpage_html: true,
            }),
        };
    }

    if let Some(yt) = parse_youtube_url(&encoded) {
        return Some(OfflineTarget {
            kind: OfflineArchiveKind::YouTube,
            canonical_url: yt.canonical_url,
            provider: "youtube".to_owned(),
            item_id: Some(yt.video_id),
            author_handle: None,
            community: None,
            at_uri: None,
            is_webpage_html: false,
        });
    }

    if let Some(media) = parse_media_embed_url(&encoded) {
        return Some(OfflineTarget {
            kind: OfflineArchiveKind::Media,
            canonical_url: media.canonical_url,
            provider: media.provider.as_str().to_owned(),
            item_id: Some(media.item_id),
            author_handle: None,
            community: None,
            at_uri: None,
            is_webpage_html: false,
        });
    }

    let url_path = encoded
        .split_once("://")
        .map(|(_, rest)| rest.split_once('/').map_or("", |(_, p)| p))
        .unwrap_or("");
    if has_binary_extension(url_path) {
        return None;
    }

    Some(OfflineTarget {
        kind: OfflineArchiveKind::WebPage,
        canonical_url: encoded,
        provider: "web".to_owned(),
        item_id: None,
        author_handle: None,
        community: None,
        at_uri: None,
        is_webpage_html: true,
    })
}

/// Builds the allowlisted, unauthenticated fetch plan for `target`.
pub fn build_fetch_plan(target: &OfflineTarget) -> OfflineFetchPlan {
    let enc_url = percent_encode_query(&target.canonical_url);
    match target.kind {
        OfflineArchiveKind::XPost => {
            let (enrichment, enrichment_fallbacks) = match target.item_id.as_deref() {
                Some(id) => {
                    let enc_id = percent_encode_query(id);
                    let token = x_syndication_token(id);
                    (
                        Some(FetchStep {
                            url: format!("https://api.fxtwitter.com/status/{enc_id}"),
                            format: FetchFormat::Json,
                            max_bytes: MAX_SOCIAL_JSON_BYTES,
                            accept: "application/json",
                        }),
                        vec![
                            FetchStep {
                                url: format!("https://api.vxtwitter.com/i/status/{enc_id}"),
                                format: FetchFormat::Json,
                                max_bytes: MAX_SOCIAL_JSON_BYTES,
                                accept: "application/json",
                            },
                            FetchStep {
                                url: format!(
                                    "https://cdn.syndication.twimg.com/tweet-result?id={enc_id}&lang=en&token={token}"
                                ),
                                format: FetchFormat::Json,
                                max_bytes: MAX_SOCIAL_JSON_BYTES,
                                accept: "application/json",
                            },
                        ],
                    )
                }
                None => (None, Vec::new()),
            };
            OfflineFetchPlan {
                primary: FetchStep {
                    url: format!(
                        "https://publish.x.com/oembed?url={enc_url}&omit_script=true&dnt=true"
                    ),
                    format: FetchFormat::Json,
                    max_bytes: MAX_OEMBED_RESPONSE_BYTES,
                    accept: "application/json",
                },
                enrichment,
                enrichment_fallbacks,
            }
        }
        OfflineArchiveKind::BlueskyPost => {
            let enrichment = target.at_uri.as_deref().map(bluesky_thread_fetch_step);
            OfflineFetchPlan {
                primary: FetchStep {
                    url: format!("https://embed.bsky.app/oembed?url={enc_url}"),
                    format: FetchFormat::Json,
                    max_bytes: MAX_OEMBED_RESPONSE_BYTES,
                    accept: "application/json",
                },
                enrichment,
                enrichment_fallbacks: Vec::new(),
            }
        }
        OfflineArchiveKind::RedditPost => {
            let enrichment = match (target.community.as_deref(), target.item_id.as_deref()) {
                (Some(sub), Some(id)) => {
                    let sub_clean = sub.trim_start_matches("r/").trim_start_matches('/');
                    let post_id = if id.contains('/') {
                        id.split('/').nth(3).unwrap_or("")
                    } else {
                        id
                    };
                    if !sub_clean.is_empty() && !post_id.is_empty() {
                        Some(FetchStep {
                            url: format!(
                                "https://www.reddit.com/r/{}/comments/{}.json?raw_json=1",
                                percent_encode_query(sub_clean),
                                percent_encode_query(post_id)
                            ),
                            format: FetchFormat::Json,
                            max_bytes: MAX_REDDIT_JSON_BYTES,
                            accept: "application/json",
                        })
                    } else {
                        None
                    }
                }
                _ => None,
            };
            OfflineFetchPlan {
                primary: FetchStep {
                    url: format!("https://www.reddit.com/oembed?url={enc_url}"),
                    format: FetchFormat::Json,
                    max_bytes: MAX_OEMBED_RESPONSE_BYTES,
                    accept: "application/json",
                },
                enrichment,
                enrichment_fallbacks: Vec::new(),
            }
        }
        OfflineArchiveKind::YouTube => OfflineFetchPlan {
            primary: FetchStep {
                url: format!("https://www.youtube.com/oembed?url={enc_url}&format=json"),
                format: FetchFormat::Json,
                max_bytes: MAX_OEMBED_RESPONSE_BYTES,
                accept: "application/json",
            },
            enrichment: None,
            enrichment_fallbacks: Vec::new(),
        },
        OfflineArchiveKind::Media => {
            let endpoint = match target.provider.as_str() {
                "vimeo" => format!("https://vimeo.com/api/oembed.json?url={enc_url}"),
                "spotify" => format!("https://open.spotify.com/oembed?url={enc_url}"),
                "soundcloud" => {
                    format!("https://soundcloud.com/oembed?url={enc_url}&format=json")
                }
                "loom" => format!("https://www.loom.com/v1/oembed?url={enc_url}"),
                _ => target.canonical_url.clone(),
            };
            OfflineFetchPlan {
                primary: FetchStep {
                    url: endpoint,
                    format: if matches!(
                        target.provider.as_str(),
                        "vimeo" | "spotify" | "soundcloud" | "loom"
                    ) {
                        FetchFormat::Json
                    } else {
                        FetchFormat::Html
                    },
                    max_bytes: MAX_OEMBED_RESPONSE_BYTES,
                    accept: "application/json",
                },
                enrichment: None,
                enrichment_fallbacks: Vec::new(),
            }
        }
        OfflineArchiveKind::Developer | OfflineArchiveKind::WebPage => OfflineFetchPlan {
            primary: FetchStep {
                url: target.canonical_url.clone(),
                format: FetchFormat::Html,
                max_bytes: MAX_WEBPAGE_HTML_BYTES,
                accept: "text/html,application/xhtml+xml",
            },
            enrichment: None,
            enrichment_fallbacks: Vec::new(),
        },
    }
}

/// Computes the deterministic `react-tweet`-style token for `cdn.syndication.twimg.com/tweet-result`.
fn x_syndication_token(status_id: &str) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let Ok(id) = status_id.trim().parse::<f64>() else {
        return "x".to_owned();
    };
    if !id.is_finite() || id <= 0.0 {
        return "x".to_owned();
    }
    let val = (id / 1e15) * std::f64::consts::PI;
    if !val.is_finite() || val < 0.0 {
        return "x".to_owned();
    }

    let mut int_part = val.trunc() as u64;
    let mut frac_part = val.fract();
    let mut out = String::with_capacity(20);

    let mut int_digits = Vec::new();
    while int_part > 0 {
        int_digits.push(DIGITS[(int_part % 36) as usize] as char);
        int_part /= 36;
    }
    for ch in int_digits.into_iter().rev() {
        if ch != '0' {
            out.push(ch);
        }
    }

    for _ in 0..12 {
        frac_part *= 36.0;
        let digit = (frac_part.trunc() as usize).min(35);
        frac_part -= digit as f64;
        if digit != 0 {
            out.push(DIGITS[digit] as char);
        }
        if frac_part == 0.0 {
            break;
        }
    }

    if out.is_empty() { "x".to_owned() } else { out }
}

/// Builds the Bluesky ATProto public thread fetch step for a validated `at://` post URI.
pub fn bluesky_thread_fetch_step(at_uri: &str) -> FetchStep {
    FetchStep {
        url: format!(
            "https://public.api.bsky.app/xrpc/app.bsky.feed.getPostThread?uri={}&depth=0&parentHeight=0",
            percent_encode_query(at_uri)
        ),
        format: FetchFormat::Json,
        max_bytes: MAX_SOCIAL_JSON_BYTES,
        accept: "application/json",
    }
}

/// Extracts `data-bluesky-uri="at://..."` from a Bluesky oEmbed HTML snippet if present.
pub fn extract_bluesky_at_uri_from_html(html: &str) -> Option<String> {
    let bytes = html.as_bytes();
    let needle = b"data-bluesky-uri";
    let mut i = 0;
    while i + needle.len() < bytes.len() {
        if bytes[i..i + needle.len()].eq_ignore_ascii_case(needle) {
            let mut j = i + needle.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= bytes.len() {
                    return None;
                }
                let quote = bytes[j];
                let (start, end) = if quote == b'"' || quote == b'\'' {
                    let s = j + 1;
                    let rel = bytes[s..].iter().position(|&b| b == quote)?;
                    (s, s + rel)
                } else {
                    let s = j;
                    let rel = bytes[s..]
                        .iter()
                        .position(|&b| b.is_ascii_whitespace() || b == b'>')
                        .unwrap_or(bytes.len() - s);
                    (s, s + rel)
                };
                let candidate = std::str::from_utf8(&bytes[start..end]).ok()?.trim();
                if candidate.starts_with("at://")
                    && candidate.contains("/app.bsky.feed.post/")
                    && !candidate.bytes().any(|b| b < 0x20 || b == 0x7F)
                    && candidate.len() <= 256
                {
                    return Some(candidate.to_owned());
                }
            }
        }
        i += 1;
    }
    None
}

// ---- JSON extraction helpers --------------------------------------------------------------------

fn json_str<'a>(val: &'a JsonValue, key: &str) -> Option<&'a str> {
    let obj = val.as_object()?;
    obj.value(key).as_str()
}

fn json_non_empty_str<'a>(val: &'a JsonValue, key: &str) -> Option<&'a str> {
    json_str(val, key).map(str::trim).filter(|s| !s.is_empty())
}

fn is_allowed_host_or_sub(url_str: &str, allowed_hosts: &[&str]) -> bool {
    let Some(parsed) = validate_public_preview_url(url_str) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let host = parsed.host().to_ascii_lowercase();
    if host.is_empty() || is_private_host(&host) {
        return false;
    }
    allowed_hosts.iter().any(|allowed| {
        host == *allowed
            || host
                .strip_suffix(allowed)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

fn push_unique_url(out: &mut Vec<String>, candidate: &str, allowed_hosts: &[&str], limit: usize) {
    if out.len() >= limit {
        return;
    }
    let trimmed = candidate.trim();
    if trimmed.is_empty() || !is_allowed_host_or_sub(trimmed, allowed_hosts) {
        return;
    }
    if !out.iter().any(|existing| existing == trimmed) {
        out.push(trimmed.to_owned());
    }
}

/// Extracts sanitized oEmbed fields (`title`, `author_name`, `provider_name`, `thumbnail_url`,
/// and raw `html` solely for typed parsing through `brulion-markdown`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedOEmbed {
    pub title: Option<String>,
    pub author_name: Option<String>,
    pub provider_name: Option<String>,
    pub thumbnail_url: Option<String>,
    pub html: Option<String>,
}

/// Parses an oEmbed JSON response safely, keeping `html` only for downstream typed parsing.
pub fn parse_oembed_payload(bytes: &[u8]) -> Option<ParsedOEmbed> {
    if bytes.is_empty() || bytes.len() > MAX_OEMBED_RESPONSE_BYTES {
        return None;
    }
    let _ = std::str::from_utf8(bytes).ok()?;
    let base = Url::parse("https://example.invalid/", ParsingMode::Strict);
    let meta = parse_oembed_json(&base, bytes);
    let root = parse_json(bytes).ok()?;
    let raw_html = json_non_empty_str(&root, "html").map(ToOwned::to_owned);
    let out = ParsedOEmbed {
        title: meta.as_ref().and_then(|m| m.title.clone()),
        author_name: meta.as_ref().and_then(|m| m.author_name.clone()),
        provider_name: meta.as_ref().and_then(|m| m.provider_name.clone()),
        thumbnail_url: meta
            .as_ref()
            .and_then(|m| m.thumbnail_url.clone())
            .filter(|u| validate_public_preview_url(u).is_some()),
        html: raw_html,
    };
    if out.title.is_none()
        && out.author_name.is_none()
        && out.provider_name.is_none()
        && out.thumbnail_url.is_none()
        && out.html.is_none()
    {
        return None;
    }
    Some(out)
}

/// Allowed X image CDN hosts (strictly HTTPS raster images; never `video.twimg.com`).
const ALLOWED_X_IMAGE_HOSTS: &[&str] = &["pbs.twimg.com"];

/// Returns a lower-resolution `pbs.twimg.com` fallback URL when `url` requests `?name=orig`
/// (replacing `name=orig` with `name=large`), so oversized original uploads can still be archived
/// offline. Returns `None` for non-`pbs.twimg.com` hosts or URLs without `name=orig`.
pub fn x_image_fallback_url(url: &str) -> Option<String> {
    if !is_allowed_host_or_sub(url, ALLOWED_X_IMAGE_HOSTS) {
        return None;
    }
    let (without_frag, frag) = match url.split_once('#') {
        Some((before, f)) => (before, Some(f)),
        None => (url, None),
    };
    let (base, query) = without_frag.split_once('?')?;
    let mut changed = false;
    let mut rebuilt = String::with_capacity(query.len() + 4);
    for (idx, part) in query.split('&').enumerate() {
        if idx > 0 {
            rebuilt.push('&');
        }
        if part == "name=orig" {
            rebuilt.push_str("name=large");
            changed = true;
        } else {
            rebuilt.push_str(part);
        }
    }
    if !changed {
        return None;
    }
    let mut out = format!("{base}?{rebuilt}");
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    Some(out)
}

fn canonical_x_image_dedup_key(url: &str) -> String {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    if let Some((scheme, rest)) = without_query.split_once("://") {
        let (host, path) = match rest.split_once('/') {
            Some((h, p)) => (h, p),
            None => (rest, ""),
        };
        format!(
            "{}://{}/{}",
            scheme.to_ascii_lowercase(),
            host.to_ascii_lowercase(),
            path
        )
    } else {
        without_query.to_owned()
    }
}

fn push_unique_x_image_url(out: &mut Vec<String>, candidate: &str) {
    if out.len() >= MAX_POST_IMAGES {
        return;
    }
    let trimmed = candidate.trim();
    if trimmed.is_empty() || !is_allowed_host_or_sub(trimmed, ALLOWED_X_IMAGE_HOSTS) {
        return;
    }
    let key = canonical_x_image_dedup_key(trimmed);
    if !out
        .iter()
        .any(|existing| canonical_x_image_dedup_key(existing) == key)
    {
        out.push(trimmed.to_owned());
    }
}

fn parse_fxtwitter_status(root: &JsonValue, status: &JsonValue) -> Option<SocialEnrichment> {
    if json_non_empty_str(status, "type").is_some_and(|t| t.eq_ignore_ascii_case("tombstone")) {
        return None;
    }
    // Check explicit numeric error codes when present on the envelope (`code: 404`, etc.).
    let code_val = root.get("code");
    if code_val.is_double() && code_val.to_integer_or(200) != 200 {
        return None;
    }

    let raw_text_val = status.get("raw_text");
    let text = json_non_empty_str(raw_text_val, "text")
        .or_else(|| json_non_empty_str(status, "text"))
        .map(ToOwned::to_owned);
    let author = status.get("author");
    let mut out = SocialEnrichment {
        text,
        author_name: json_non_empty_str(author, "name").map(ToOwned::to_owned),
        author_handle: json_non_empty_str(author, "screen_name").map(ToOwned::to_owned),
        date_label: json_non_empty_str(status, "created_at").map(ToOwned::to_owned),
        lang: json_non_empty_str(status, "lang").map(ToOwned::to_owned),
        ..SocialEnrichment::default()
    };

    let media = status.get("media");
    if let Some(photos) = media.get("photos").as_array() {
        for photo in photos {
            if let Some(url) = json_non_empty_str(photo, "url") {
                push_unique_x_image_url(&mut out.image_urls, url);
            }
        }
    }
    if let Some(all) = media.get("all").as_array() {
        for item in all {
            match json_non_empty_str(item, "type") {
                Some("photo") => {
                    if let Some(url) = json_non_empty_str(item, "url") {
                        push_unique_x_image_url(&mut out.image_urls, url);
                    }
                }
                Some("video" | "gif") => {
                    if let Some(thumb) = json_non_empty_str(item, "thumbnail_url") {
                        push_unique_x_image_url(&mut out.image_urls, thumb);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(videos) = media.get("videos").as_array() {
        for video in videos {
            if let Some(thumb) = json_non_empty_str(video, "thumbnail_url") {
                push_unique_x_image_url(&mut out.image_urls, thumb);
            }
        }
    }

    let article = status.get("article");
    if let Some(cover_url) = json_non_empty_str(
        article.get("cover_media").get("media_info"),
        "original_img_url",
    ) {
        push_unique_x_image_url(&mut out.image_urls, cover_url);
    }
    if let Some(entities) = article.get("media_entities").as_array() {
        for entity in entities {
            if let Some(url) = json_non_empty_str(entity.get("media_info"), "original_img_url") {
                push_unique_x_image_url(&mut out.image_urls, url);
            }
        }
    }

    if out.image_urls.is_empty()
        && let Some(card_img) = json_non_empty_str(status.get("card").get("image"), "url")
    {
        push_unique_x_image_url(&mut out.image_urls, card_img);
    }

    if out.text.is_none()
        && out.author_name.is_none()
        && out.author_handle.is_none()
        && out.image_urls.is_empty()
    {
        return None;
    }
    Some(out)
}

fn parse_vxtwitter_status(root: &JsonValue) -> Option<SocialEnrichment> {
    let mut out = SocialEnrichment {
        text: json_non_empty_str(root, "text").map(ToOwned::to_owned),
        author_name: json_non_empty_str(root, "user_name").map(ToOwned::to_owned),
        author_handle: json_non_empty_str(root, "user_screen_name").map(ToOwned::to_owned),
        date_label: json_non_empty_str(root, "date").map(ToOwned::to_owned),
        lang: json_non_empty_str(root, "lang").map(ToOwned::to_owned),
        ..SocialEnrichment::default()
    };

    if let Some(extended) = root.get("media_extended").as_array() {
        for item in extended {
            match json_non_empty_str(item, "type") {
                Some("image") => {
                    if let Some(url) = json_non_empty_str(item, "url")
                        .or_else(|| json_non_empty_str(item, "thumbnail_url"))
                    {
                        push_unique_x_image_url(&mut out.image_urls, url);
                    }
                }
                Some("video" | "gif") => {
                    if let Some(thumb) = json_non_empty_str(item, "thumbnail_url") {
                        push_unique_x_image_url(&mut out.image_urls, thumb);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(urls) = root.get("mediaURLs").as_array() {
        for val in urls {
            if let Some(url) = val.as_str() {
                push_unique_x_image_url(&mut out.image_urls, url);
            }
        }
    }

    if out.text.is_none()
        && out.author_name.is_none()
        && out.author_handle.is_none()
        && out.image_urls.is_empty()
    {
        return None;
    }
    Some(out)
}

fn parse_legacy_x_syndication(root: &JsonValue) -> Option<SocialEnrichment> {
    let mut out = SocialEnrichment {
        text: json_non_empty_str(root, "text").map(ToOwned::to_owned),
        date_label: json_non_empty_str(root, "created_at").map(ToOwned::to_owned),
        lang: json_non_empty_str(root, "lang").map(ToOwned::to_owned),
        ..SocialEnrichment::default()
    };

    let user = root.get("user");
    if user.is_object() {
        out.author_name = json_non_empty_str(user, "name").map(ToOwned::to_owned);
        out.author_handle = json_non_empty_str(user, "screen_name").map(ToOwned::to_owned);
    }

    if let Some(photos) = root.get("photos").as_array() {
        for photo in photos {
            if let Some(url) = json_non_empty_str(photo, "url") {
                push_unique_x_image_url(&mut out.image_urls, url);
            }
        }
    }
    if let Some(details) = root.get("mediaDetails").as_array() {
        for item in details {
            if let Some(url) = json_non_empty_str(item, "media_url_https") {
                push_unique_x_image_url(&mut out.image_urls, url);
            }
        }
    }
    if let Some(poster) = json_non_empty_str(root.get("video"), "poster") {
        push_unique_x_image_url(&mut out.image_urls, poster);
    }

    if out.text.is_none()
        && out.author_name.is_none()
        && out.author_handle.is_none()
        && out.image_urls.is_empty()
    {
        return None;
    }
    Some(out)
}

/// Parses X post enrichment JSON from any supported unauthenticated endpoint:
/// FxTwitter v1 (`root.tweet`), FxTwitter v2 (`root.status` or `root.thread[0]`),
/// VxTwitter (top-level `user_screen_name` / `media_extended` / `mediaURLs`),
/// or legacy X Syndication (`user` / `photos` / `mediaDetails` / `video.poster`).
///
/// Strictly extracts up to [`MAX_POST_IMAGES`] allowlisted `https://pbs.twimg.com/...` URLs
/// (never `video.twimg.com` or private/arbitrary hosts), deduplicated by canonical path.
pub fn parse_x_enrichment_json(bytes: &[u8]) -> Option<SocialEnrichment> {
    if bytes.is_empty() || bytes.len() > MAX_SOCIAL_JSON_BYTES {
        return None;
    }
    let root = parse_json(bytes).ok()?;
    let root_obj = root.as_object()?;

    // 1. FxTwitter v1 (`tweet`), v2 (`status`), or v2 thread (`thread[0]`).
    let fx_status = if root_obj.value("tweet").is_object() {
        Some(root_obj.value("tweet"))
    } else if root_obj.value("status").is_object() {
        Some(root_obj.value("status"))
    } else {
        root_obj
            .value("thread")
            .as_array()
            .and_then(|arr| arr.first())
            .filter(|v| v.is_object())
    };
    if let Some(status) = fx_status {
        return parse_fxtwitter_status(&root, status);
    }

    // Error envelope without tweet/status object (e.g. `{"code":404,"message":"NOT_FOUND"}`).
    let code_val = root_obj.value("code");
    if code_val.is_double() && code_val.to_integer_or(200) != 200 {
        return None;
    }

    // 2. VxTwitter shape.
    if root_obj.contains_key("user_screen_name")
        || root_obj.contains_key("user_name")
        || root_obj.contains_key("media_extended")
        || root_obj.contains_key("mediaURLs")
    {
        return parse_vxtwitter_status(&root);
    }

    // 3. Legacy X Syndication shape.
    parse_legacy_x_syndication(&root)
}

/// Backward-compatible alias for [`parse_x_enrichment_json`].
pub fn parse_x_syndication_json(bytes: &[u8]) -> Option<SocialEnrichment> {
    parse_x_enrichment_json(bytes)
}

/// Parses Bluesky's public `app.bsky.feed.getPostThread` JSON strictly extracting post
/// text/author/date and up to [`MAX_POST_IMAGES`] allowlisted `https://cdn.bsky.app/...` URLs.
pub fn parse_bluesky_thread_json(bytes: &[u8]) -> Option<SocialEnrichment> {
    if bytes.is_empty() || bytes.len() > MAX_SOCIAL_JSON_BYTES {
        return None;
    }
    let root = parse_json(bytes).ok()?;
    let thread = root.as_object()?.value("thread");
    let post = thread.as_object()?.value("post");
    let post_obj = post.as_object()?;

    let mut out = SocialEnrichment::default();
    let author = post_obj.value("author");
    out.author_name = json_non_empty_str(author, "displayName").map(ToOwned::to_owned);
    out.author_handle = json_non_empty_str(author, "handle").map(ToOwned::to_owned);

    let record = post_obj.value("record");
    out.text = json_non_empty_str(record, "text").map(ToOwned::to_owned);
    out.date_label = json_non_empty_str(record, "createdAt")
        .or_else(|| json_non_empty_str(post, "indexedAt"))
        .map(ToOwned::to_owned);
    if let Some(langs) = record.as_object().and_then(|o| o.value("langs").as_array()) {
        out.lang = langs
            .first()
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
    }

    const ALLOWED: &[&str] = &["cdn.bsky.app"];
    let embed = post_obj.value("embed");
    collect_bluesky_embed_images(embed, &mut out.image_urls, ALLOWED);
    // Also inspect `embed.media` for `recordWithMedia` embeds (non-recursive).
    if let Some(media) = embed.as_object().map(|o| o.value("media")) {
        collect_bluesky_embed_images(media, &mut out.image_urls, ALLOWED);
    }

    if out.text.is_none()
        && out.author_name.is_none()
        && out.author_handle.is_none()
        && out.image_urls.is_empty()
    {
        return None;
    }
    Some(out)
}

fn collect_bluesky_embed_images(embed: &JsonValue, out: &mut Vec<String>, allowed: &[&str]) {
    let Some(obj) = embed.as_object() else {
        return;
    };
    if let Some(images) = obj.value("images").as_array() {
        for img in images {
            if let Some(url) =
                json_non_empty_str(img, "fullsize").or_else(|| json_non_empty_str(img, "thumb"))
            {
                push_unique_url(out, url, allowed, MAX_POST_IMAGES);
            }
        }
    }
    if let Some(thumb) = json_non_empty_str(embed, "thumbnail") {
        push_unique_url(out, thumb, allowed, MAX_POST_IMAGES);
    }
}

/// Parses Reddit's public post JSON (`/r/<sub>/comments/<id>.json?raw_json=1`) strictly extracting
/// title, author, selftext excerpt, and up to [`MAX_POST_IMAGES`] allowlisted
/// `https://i.redd.it/...` / `https://preview.redd.it/...` image URLs.
pub fn parse_reddit_post_json(bytes: &[u8]) -> Option<SocialEnrichment> {
    if bytes.is_empty() || bytes.len() > MAX_REDDIT_JSON_BYTES {
        return None;
    }
    let root = parse_json(bytes).ok()?;
    let listing = root.as_array()?.first()?;
    let children = listing
        .as_object()?
        .value("data")
        .as_object()?
        .value("children")
        .as_array()?;
    let data = children.first()?.as_object()?.value("data");

    let mut out = SocialEnrichment {
        title: json_non_empty_str(data, "title").map(ToOwned::to_owned),
        author_handle: json_non_empty_str(data, "author")
            .filter(|a| *a != "[deleted]")
            .map(ToOwned::to_owned),
        text: json_non_empty_str(data, "selftext")
            .map(|s| truncate_chars(s, MAX_REDDIT_BODY_CHARS)),
        ..SocialEnrichment::default()
    };

    const ALLOWED: &[&str] = &["i.redd.it", "preview.redd.it"];
    if let Some(url) = json_non_empty_str(data, "url_overridden_by_dest")
        .or_else(|| json_non_empty_str(data, "url"))
    {
        push_unique_url(&mut out.image_urls, url, ALLOWED, MAX_POST_IMAGES);
    }
    if let Some(images) = data
        .as_object()
        .and_then(|o| o.value("preview").as_object())
        .and_then(|o| o.value("images").as_array())
    {
        for img in images {
            if let Some(src_url) = img
                .as_object()
                .and_then(|o| o.value("source").as_object())
                .and_then(|o| o.value("url").as_str())
            {
                push_unique_url(&mut out.image_urls, src_url, ALLOWED, MAX_POST_IMAGES);
            }
        }
    }
    if let Some(media_meta) = data
        .as_object()
        .and_then(|o| o.value("media_metadata").as_object())
    {
        for key in media_meta.keys() {
            if out.image_urls.len() >= MAX_POST_IMAGES {
                break;
            }
            if let Some(url) = media_meta
                .value(key)
                .as_object()
                .and_then(|o| o.value("s").as_object())
                .and_then(|o| o.value("u").as_str())
            {
                push_unique_url(&mut out.image_urls, url, ALLOWED, MAX_POST_IMAGES);
            }
        }
    }

    if out.title.is_none()
        && out.author_handle.is_none()
        && out.text.is_none()
        && out.image_urls.is_empty()
    {
        return None;
    }
    Some(out)
}

// ---- HTML escaping & canonical offline serializers ----------------------------------------------

fn escape_html_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c < ' ' && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

fn escape_html_attr(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c < ' ' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn sanitize_lang_tag(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 24 {
        return None;
    }
    if t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        Some(t.to_owned())
    } else {
        None
    }
}

fn sanitize_dir_tag(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ltr" => Some("ltr"),
        "rtl" => Some("rtl"),
        "auto" => Some("auto"),
        _ => None,
    }
}

fn is_safe_http_href(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let trimmed = input.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_owned();
    }
    let keep: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{}\u{2026}", keep.trim_end())
}

fn clean_single_line(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = false;
    for ch in input.chars() {
        if ch.is_control() || ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_owned()
}

fn render_plain_text_paragraphs_html(text: &str, lang: Option<&str>, dir: Option<&str>) -> String {
    let mut p_open = String::from("<p");
    if let Some(l) = lang.and_then(sanitize_lang_tag) {
        p_open.push_str(" lang=\"");
        p_open.push_str(&escape_html_attr(&l));
        p_open.push('"');
    }
    if let Some(d) = dir.and_then(sanitize_dir_tag) {
        p_open.push_str(" dir=\"");
        p_open.push_str(d);
        p_open.push('"');
    }
    p_open.push('>');

    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::new();
    for para in normalized.split("\n\n") {
        let trimmed = para.trim();
        if trimmed.is_empty() {
            continue;
        }
        out.push_str(&p_open);
        let mut first_line = true;
        for line in trimmed.split('\n') {
            if !first_line {
                out.push_str("<br>");
            }
            first_line = false;
            out.push_str(&escape_html_text(line));
        }
        out.push_str("</p>");
    }
    out
}

fn render_x_runs_html(
    paragraphs: &[Vec<XEmbedRun>],
    lang: Option<&str>,
    dir: Option<&str>,
) -> String {
    let mut p_open = String::from("<p");
    if let Some(l) = lang.and_then(sanitize_lang_tag) {
        p_open.push_str(" lang=\"");
        p_open.push_str(&escape_html_attr(&l));
        p_open.push('"');
    }
    if let Some(d) = dir.and_then(sanitize_dir_tag) {
        p_open.push_str(" dir=\"");
        p_open.push_str(d);
        p_open.push('"');
    }
    p_open.push('>');

    let mut out = String::new();
    for runs in paragraphs {
        if runs.is_empty() {
            continue;
        }
        out.push_str(&p_open);
        for run in runs {
            match run {
                XEmbedRun::Text(t) => out.push_str(&escape_html_text(t)),
                XEmbedRun::Link { label, href } => {
                    if is_safe_http_href(href) {
                        out.push_str("<a href=\"");
                        out.push_str(&escape_html_attr(href));
                        out.push_str("\">");
                        out.push_str(&escape_html_text(if label.is_empty() {
                            href
                        } else {
                            label
                        }));
                        out.push_str("</a>");
                    } else {
                        out.push_str(&escape_html_text(label));
                    }
                }
                XEmbedRun::Break => out.push_str("<br>"),
            }
        }
        out.push_str("</p>");
    }
    out
}

fn render_social_runs_html(
    paragraphs: &[Vec<SocialEmbedRun>],
    lang: Option<&str>,
    dir: Option<&str>,
) -> String {
    let mut p_open = String::from("<p");
    if let Some(l) = lang.and_then(sanitize_lang_tag) {
        p_open.push_str(" lang=\"");
        p_open.push_str(&escape_html_attr(&l));
        p_open.push('"');
    }
    if let Some(d) = dir.and_then(sanitize_dir_tag) {
        p_open.push_str(" dir=\"");
        p_open.push_str(d);
        p_open.push('"');
    }
    p_open.push('>');

    let mut out = String::new();
    for runs in paragraphs {
        if runs.is_empty() {
            continue;
        }
        out.push_str(&p_open);
        for run in runs {
            match run {
                SocialEmbedRun::Text(t) => out.push_str(&escape_html_text(t)),
                SocialEmbedRun::Link { label, href } => {
                    if is_safe_http_href(href) {
                        out.push_str("<a href=\"");
                        out.push_str(&escape_html_attr(href));
                        out.push_str("\">");
                        out.push_str(&escape_html_text(if label.is_empty() {
                            href
                        } else {
                            label
                        }));
                        out.push_str("</a>");
                    } else {
                        out.push_str(&escape_html_text(label));
                    }
                }
                SocialEmbedRun::Break => out.push_str("<br>"),
            }
        }
        out.push_str("</p>");
    }
    out
}

fn x_runs_plain_char_len(paragraphs: &[Vec<XEmbedRun>]) -> usize {
    let mut len = 0usize;
    for (idx, runs) in paragraphs.iter().enumerate() {
        if idx > 0 {
            len += 2;
        }
        for run in runs {
            match run {
                XEmbedRun::Text(t) => len += t.chars().count(),
                XEmbedRun::Link { label, href } => {
                    len += if label.is_empty() {
                        href.chars().count()
                    } else {
                        label.chars().count()
                    };
                }
                XEmbedRun::Break => len += 1,
            }
        }
    }
    len
}

/// Renders a canonical, strictly HTML-escaped, zero-`<script>` X post `<blockquote>`
/// guaranteed to round-trip back through `brulion-markdown::xembed::parse_x_embed_html`.
pub fn render_x_offline_blockquote(
    canonical_url: &str,
    parsed: Option<&XPostEmbed>,
    enrichment: Option<&SocialEnrichment>,
) -> String {
    let url = parsed
        .map(|p| p.url.as_str())
        .filter(|u| is_safe_http_href(u))
        .unwrap_or(canonical_url);
    let lang = parsed
        .and_then(|p| p.lang.as_deref())
        .or_else(|| enrichment.and_then(|e| e.lang.as_deref()));
    let dir = parsed.and_then(|p| p.dir.as_deref());
    let author_name = parsed
        .and_then(|p| p.author_name.as_deref())
        .or_else(|| enrichment.and_then(|e| e.author_name.as_deref()));
    let author_handle = parsed
        .and_then(|p| p.author_handle.as_deref())
        .or_else(|| enrichment.and_then(|e| e.author_handle.as_deref()));
    let date_label = parsed
        .and_then(|p| p.date_label.as_deref())
        .or_else(|| enrichment.and_then(|e| e.date_label.as_deref()))
        .unwrap_or("x.com");

    let enr_text = enrichment.and_then(|e| e.text.as_deref());
    let body_html = if let Some(p) = parsed
        && !p.paragraphs.is_empty()
    {
        let oembed_len = x_runs_plain_char_len(&p.paragraphs);
        if let Some(full) = enr_text
            && full.chars().count() > 280
            && full.chars().count() > oembed_len
        {
            render_plain_text_paragraphs_html(full, lang, dir)
        } else {
            render_x_runs_html(&p.paragraphs, lang, dir)
        }
    } else if let Some(text) = enr_text {
        render_plain_text_paragraphs_html(text, lang, dir)
    } else {
        String::new()
    };

    let mut out = String::from("<blockquote class=\"twitter-tweet\">");
    out.push_str(&body_html);
    out.push_str("&mdash; ");
    match (author_name, author_handle) {
        (Some(name), Some(handle)) => {
            out.push_str(&escape_html_text(&clean_single_line(name)));
            out.push_str(" (@");
            out.push_str(&escape_html_text(&clean_single_line(
                handle.trim_start_matches('@'),
            )));
            out.push_str(") ");
        }
        (Some(name), None) => {
            out.push_str(&escape_html_text(&clean_single_line(name)));
            out.push(' ');
        }
        (None, Some(handle)) => {
            out.push('@');
            out.push_str(&escape_html_text(&clean_single_line(
                handle.trim_start_matches('@'),
            )));
            out.push(' ');
        }
        (None, None) => {
            out.push_str("X ");
        }
    }
    out.push_str("<a href=\"");
    out.push_str(&escape_html_attr(url));
    out.push_str("\">");
    out.push_str(&escape_html_text(&clean_single_line(date_label)));
    out.push_str("</a></blockquote>");
    out
}

/// Renders a canonical, strictly HTML-escaped, zero-`<script>` Bluesky `<blockquote>`
/// guaranteed to round-trip back through `brulion-markdown::socialembed::parse_social_embed_html`.
pub fn render_bluesky_offline_blockquote(
    canonical_url: &str,
    at_uri: Option<&str>,
    parsed: Option<&SocialEmbed>,
    enrichment: Option<&SocialEnrichment>,
) -> String {
    let url = parsed
        .map(|p| p.url.as_str())
        .filter(|u| is_safe_http_href(u))
        .unwrap_or(canonical_url);
    let lang = parsed
        .and_then(|p| p.lang.as_deref())
        .or_else(|| enrichment.and_then(|e| e.lang.as_deref()));
    let dir = parsed.and_then(|p| p.dir.as_deref());
    let author_name = parsed
        .and_then(|p| p.author_name.as_deref())
        .or_else(|| enrichment.and_then(|e| e.author_name.as_deref()));
    let author_handle = parsed
        .and_then(|p| p.author_handle.as_deref())
        .or_else(|| enrichment.and_then(|e| e.author_handle.as_deref()));
    let date_label = parsed
        .and_then(|p| p.date_label.as_deref())
        .or_else(|| enrichment.and_then(|e| e.date_label.as_deref()))
        .unwrap_or("bsky.app");

    let body_html = if let Some(p) = parsed
        && !p.paragraphs.is_empty()
    {
        render_social_runs_html(&p.paragraphs, lang, dir)
    } else if let Some(text) = enrichment.and_then(|e| e.text.as_deref()) {
        render_plain_text_paragraphs_html(text, lang, dir)
    } else {
        String::new()
    };

    let mut out = String::from("<blockquote class=\"bluesky-embed\"");
    if let Some(uri) = at_uri
        && uri.starts_with("at://")
        && uri.contains("/app.bsky.feed.post/")
    {
        out.push_str(" data-bluesky-uri=\"");
        out.push_str(&escape_html_attr(uri));
        out.push('"');
    }
    out.push('>');
    out.push_str(&body_html);
    out.push_str("&mdash; ");
    match (author_name, author_handle) {
        (Some(name), Some(handle)) => {
            out.push_str(&escape_html_text(&clean_single_line(name)));
            out.push_str(" (@");
            out.push_str(&escape_html_text(&clean_single_line(
                handle.trim_start_matches('@'),
            )));
            out.push_str(") ");
        }
        (Some(name), None) => {
            out.push_str(&escape_html_text(&clean_single_line(name)));
            out.push(' ');
        }
        (None, Some(handle)) => {
            out.push('@');
            out.push_str(&escape_html_text(&clean_single_line(
                handle.trim_start_matches('@'),
            )));
            out.push(' ');
        }
        (None, None) => {
            out.push_str("Bluesky ");
        }
    }
    out.push_str("<a href=\"");
    out.push_str(&escape_html_attr(url));
    out.push_str("\">");
    out.push_str(&escape_html_text(&clean_single_line(date_label)));
    out.push_str("</a></blockquote>");
    out
}

/// Renders a canonical, strictly HTML-escaped, zero-`<script>` Reddit `<blockquote>`
/// guaranteed to round-trip back through `brulion-markdown::socialembed::parse_social_embed_html`.
pub fn render_reddit_offline_blockquote(
    canonical_url: &str,
    community: Option<&str>,
    parsed: Option<&SocialEmbed>,
    enrichment: Option<&SocialEnrichment>,
) -> String {
    let url = parsed
        .map(|p| p.url.as_str())
        .filter(|u| is_safe_http_href(u))
        .unwrap_or(canonical_url);
    let subreddit = parsed
        .and_then(|p| p.community.as_deref())
        .or(community)
        .map(|s| s.trim_start_matches("r/").trim_start_matches('/'))
        .filter(|s| !s.is_empty());
    let title = parsed
        .and_then(|p| p.title.as_deref())
        .or_else(|| enrichment.and_then(|e| e.title.as_deref()))
        .unwrap_or("Reddit post");
    let author_handle = parsed
        .and_then(|p| p.author_handle.as_deref())
        .or_else(|| enrichment.and_then(|e| e.author_handle.as_deref()))
        .map(|h| h.trim_start_matches("u/").trim_start_matches('/'))
        .filter(|h| !h.is_empty());

    let mut out = String::from("<blockquote class=\"reddit-embed-bq\"><p><a href=\"");
    out.push_str(&escape_html_attr(url));
    out.push_str("\">");
    out.push_str(&escape_html_text(&clean_single_line(title)));
    out.push_str("</a></p>");

    if let Some(p) = parsed
        && !p.paragraphs.is_empty()
    {
        out.push_str(&render_social_runs_html(
            &p.paragraphs,
            p.lang.as_deref(),
            p.dir.as_deref(),
        ));
    } else if let Some(text) = enrichment.and_then(|e| e.text.as_deref()) {
        out.push_str(&render_plain_text_paragraphs_html(text, None, None));
    }

    if author_handle.is_some() || subreddit.is_some() {
        out.push_str("<p>");
        if let Some(user) = author_handle {
            out.push_str("by <a href=\"https://www.reddit.com/user/");
            out.push_str(&escape_html_attr(user));
            out.push_str("/\">u/");
            out.push_str(&escape_html_text(user));
            out.push_str("</a>");
            if subreddit.is_some() {
                out.push(' ');
            }
        }
        if let Some(sub) = subreddit {
            out.push_str("in <a href=\"https://www.reddit.com/r/");
            out.push_str(&escape_html_attr(sub));
            out.push_str("/\">r/");
            out.push_str(&escape_html_text(sub));
            out.push_str("</a>");
        }
        out.push_str("</p>");
    }
    out.push_str("</blockquote>");
    out
}

/// Parses an X oEmbed HTML snippet safely through `brulion-markdown::xembed`.
pub fn parse_verified_x_oembed_html(html: &str) -> Option<XPostEmbed> {
    parse_x_embed_html(html)
}

/// Parses a Bluesky or Reddit oEmbed HTML snippet safely through `brulion-markdown::socialembed`.
pub fn parse_verified_social_oembed_html(html: &str) -> Option<SocialEmbed> {
    parse_social_embed_html(html)
}

/// Escapes caption text inside Obsidian `![caption](url)` syntax.
pub fn escape_markdown_alt(input: &str) -> String {
    let cleaned = clean_single_line(input);
    let mut out = String::with_capacity(cleaned.len());
    for ch in cleaned.chars() {
        match ch {
            '[' | ']' => {
                out.push('\\');
                out.push(ch);
            }
            c => out.push(c),
        }
    }
    out
}

/// Renders an Obsidian-compatible offline media/developer embed (`![Title — Author](url)`).
pub fn render_embed_markdown(
    canonical_url: &str,
    title: Option<&str>,
    author: Option<&str>,
    provider: &str,
) -> String {
    let mut parts = Vec::new();
    if let Some(t) = title.map(clean_single_line).filter(|s| !s.is_empty()) {
        parts.push(t);
    }
    if let Some(a) = author.map(clean_single_line).filter(|s| !s.is_empty())
        && !parts.iter().any(|p| p == &a)
    {
        parts.push(a);
    }
    let caption = if parts.is_empty() {
        provider.to_owned()
    } else {
        parts.join(" — ")
    };
    format!("![{}]({})", escape_markdown_alt(&caption), canonical_url)
}

/// Appends saved local image embeds (`![[...]]`) below `primary_block` separated by blank lines.
pub fn append_saved_images(primary_block: &str, saved_embeds: &[String]) -> String {
    let mut out = primary_block.trim_end().to_owned();
    for embed in saved_embeds {
        let trimmed = embed.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(trimmed);
    }
    out
}

// ---- Readable HTML extraction (strictly iterative, zero recursion) ------------------------------

/// Strips non-content boilerplate tags (and their inner content) iteratively.
const DROP_WITH_CONTENT_TAGS: &[&str] = &[
    "script", "style", "noscript", "template", "svg", "form", "nav", "header", "footer", "aside",
    "iframe", "object", "embed",
];

fn starts_tag_name_at(bytes: &[u8], pos: usize, tag: &str) -> bool {
    let end = pos + tag.len();
    if end > bytes.len() {
        return false;
    }
    if !bytes[pos..end].eq_ignore_ascii_case(tag.as_bytes()) {
        return false;
    }
    match bytes.get(end) {
        None => true,
        Some(b) => b.is_ascii_whitespace() || *b == b'>' || *b == b'/',
    }
}

fn find_tag_close_angle(bytes: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    let mut quote: u8 = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
        } else if b == b'"' || b == b'\'' {
            quote = b;
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn extract_tag_inner_html<'a>(html: &'a str, tag: &str) -> Option<&'a str> {
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut open_end = None;
    let mut depth = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if i + 4 <= bytes.len() && &bytes[i..i + 4] == b"<!--" {
            if let Some(rel) = html[i + 4..].find("-->") {
                i = i + 4 + rel + 3;
                continue;
            }
            break;
        }
        let is_close = bytes.get(i + 1) == Some(&b'/');
        let name_start = if is_close { i + 2 } else { i + 1 };
        if starts_tag_name_at(bytes, name_start, tag) {
            let Some(gt) = find_tag_close_angle(bytes, name_start) else {
                break;
            };
            if is_close {
                if depth > 0 {
                    depth -= 1;
                    if depth == 0
                        && let Some(start) = open_end
                    {
                        return Some(&html[start..i]);
                    }
                }
            } else {
                let self_closing = gt > name_start && bytes[gt - 1] == b'/';
                if !self_closing {
                    if depth == 0 {
                        open_end = Some(gt + 1);
                    }
                    depth += 1;
                }
            }
            i = gt + 1;
            continue;
        }
        i += 1;
    }

    open_end.map(|start| &html[start..])
}

fn count_visible_text_chars(html: &str) -> usize {
    let mut count = 0usize;
    let mut in_tag = false;
    for ch in html.chars() {
        if ch == '<' {
            in_tag = true;
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag && !ch.is_whitespace() {
            count += 1;
        }
    }
    count
}

fn strip_boilerplate_tags(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len().min(MAX_WEBPAGE_HTML_BYTES));
    let mut i = 0;
    let mut skip_tag: Option<(&'static str, usize)> = None;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            if skip_tag.is_none() {
                let ch = html[i..].chars().next().unwrap_or(' ');
                out.push(ch);
                i += ch.len_utf8();
            } else {
                i += 1;
            }
            continue;
        }

        // Skip HTML comments.
        if i + 4 <= bytes.len() && &bytes[i..i + 4] == b"<!--" {
            if let Some(rel) = html[i + 4..].find("-->") {
                i = i + 4 + rel + 3;
                continue;
            }
            break;
        }

        let is_close = bytes.get(i + 1) == Some(&b'/');
        let name_start = if is_close { i + 2 } else { i + 1 };

        if let Some((active, depth)) = skip_tag {
            if starts_tag_name_at(bytes, name_start, active) {
                let Some(gt) = find_tag_close_angle(bytes, name_start) else {
                    break;
                };
                if is_close {
                    skip_tag = if depth <= 1 {
                        None
                    } else {
                        Some((active, depth - 1))
                    };
                } else {
                    let self_closing = gt > name_start && bytes[gt - 1] == b'/';
                    if !self_closing {
                        skip_tag = Some((active, depth + 1));
                    }
                }
                i = gt + 1;
                continue;
            }
            i += 1;
            continue;
        }

        if !is_close
            && let Some(&matched) = DROP_WITH_CONTENT_TAGS
                .iter()
                .find(|&&tag| starts_tag_name_at(bytes, name_start, tag))
        {
            let Some(gt) = find_tag_close_angle(bytes, name_start) else {
                break;
            };
            let self_closing = gt > name_start && bytes[gt - 1] == b'/';
            if !self_closing {
                skip_tag = Some((matched, 1));
            }
            i = gt + 1;
            continue;
        }

        let Some(gt) = find_tag_close_angle(bytes, name_start) else {
            break;
        };
        out.push_str(&html[i..=gt]);
        i = gt + 1;
    }

    out
}

/// Extracts a readable HTML fragment from a full web page without executing scripts or recursion.
///
/// Prefers `<article>` or `<main>` when present and containing at least 120 non-whitespace chars;
/// otherwise falls back to `<body>` (or the whole document). Always strips `<script>`, `<style>`,
/// `<noscript>`, `<template>`, `<svg>`, `<form>`, `<nav>`, `<header>`, `<footer>`, `<aside>`,
/// `<iframe>`, `<object>`, and `<embed>`.
pub fn extract_readable_html(raw_html: &str) -> String {
    let bounded = if raw_html.len() > MAX_WEBPAGE_HTML_BYTES {
        let mut end = MAX_WEBPAGE_HTML_BYTES;
        while end > 0 && !raw_html.is_char_boundary(end) {
            end -= 1;
        }
        &raw_html[..end]
    } else {
        raw_html
    };

    if let Some(article) = extract_tag_inner_html(bounded, "article") {
        let cleaned = strip_boilerplate_tags(article);
        if count_visible_text_chars(&cleaned) >= 120 {
            return cleaned;
        }
    }
    if let Some(main) = extract_tag_inner_html(bounded, "main") {
        let cleaned = strip_boilerplate_tags(main);
        if count_visible_text_chars(&cleaned) >= 120 {
            return cleaned;
        }
    }
    let body = extract_tag_inner_html(bounded, "body").unwrap_or(bounded);
    strip_boilerplate_tags(body)
}

/// Extracts HTML metadata (`title`, `description`, `site_name`, `image_url`) via `brulion-webpicture`.
pub fn parse_webpage_preview(raw_html: &str, final_url: &str) -> LinkPreview {
    let base = Url::parse(final_url, ParsingMode::Strict);
    if base.is_valid() {
        parse_html_link_preview(&base, raw_html.as_bytes())
    } else {
        LinkPreview {
            url: final_url.to_owned(),
            ..LinkPreview::default()
        }
    }
}

/// Localized folder name for archived web pages (`Clippings`, `Wycinki`, `Ausschnitte`).
pub fn clippings_folder_for_language(language: &str) -> &'static str {
    match language.trim().to_ascii_lowercase().as_str() {
        "pl" => "Wycinki",
        "de" => "Ausschnitte",
        _ => "Clippings",
    }
}

fn escape_yaml_double_quoted(value: &str) -> String {
    let cleaned = clean_single_line(value);
    let mut out = String::with_capacity(cleaned.len() + 2);
    for ch in cleaned.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c => out.push(c),
        }
    }
    out
}

/// Sanitizes an archived page title into a safe vault note basename (<= 90 UTF-16 code units).
pub fn sanitize_archive_title(raw: &str, fallback_host: &str) -> String {
    let cleaned = clean_single_line(raw);
    let mut out = String::with_capacity(cleaned.len());
    for ch in cleaned.chars() {
        if matches!(
            ch,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '[' | ']' | '#'
        ) {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    let collapsed = clean_single_line(&out)
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    let base = if collapsed.is_empty() {
        clean_single_line(fallback_host)
            .trim_matches(|c: char| c == '.' || c.is_whitespace())
            .to_owned()
    } else {
        collapsed
    };
    let final_base = if base.is_empty() {
        "Archived page".to_owned()
    } else {
        base
    };
    if utf16_len(&final_base) <= 90 {
        return final_base;
    }
    let mut cut = String::new();
    let mut units = 0usize;
    for ch in final_base.chars() {
        let w = ch.len_utf16();
        if units + w > 90 {
            break;
        }
        units += w;
        cut.push(ch);
    }
    cut.trim().to_owned()
}

/// Renders a complete archived web page note with safe YAML frontmatter.
pub fn render_webpage_archive_note(
    source_url: &str,
    title: &str,
    author: Option<&str>,
    site_name: Option<&str>,
    published: Option<&str>,
    archived_date: &str,
    markdown_body: &str,
) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!(
        "title: \"{}\"\n",
        escape_yaml_double_quoted(title)
    ));
    out.push_str(&format!(
        "source: \"{}\"\n",
        escape_yaml_double_quoted(source_url)
    ));
    if let Some(a) = author.map(clean_single_line).filter(|s| !s.is_empty()) {
        out.push_str(&format!("author: \"{}\"\n", escape_yaml_double_quoted(&a)));
    }
    if let Some(s) = site_name.map(clean_single_line).filter(|s| !s.is_empty()) {
        out.push_str(&format!("site: \"{}\"\n", escape_yaml_double_quoted(&s)));
    }
    if let Some(p) = published.map(clean_single_line).filter(|s| !s.is_empty()) {
        out.push_str(&format!(
            "published: \"{}\"\n",
            escape_yaml_double_quoted(&p)
        ));
    }
    out.push_str(&format!(
        "archived: \"{}\"\n",
        escape_yaml_double_quoted(archived_date)
    ));
    out.push_str("tags:\n  - offline-archive\n---\n\n");
    out.push_str(&format!("# {}\n\n", clean_single_line(title)));
    out.push_str(markdown_body.trim());
    out.push('\n');
    out
}

/// Renders a compact inline summary callout block for an archived web page.
pub fn render_webpage_inline_summary(
    source_url: &str,
    title: &str,
    site_name: Option<&str>,
    description: Option<&str>,
    archive_link_target: Option<&str>,
    cover_embed: Option<&str>,
) -> String {
    let heading = clean_single_line(title);
    let display_title = if heading.is_empty() {
        source_url.to_owned()
    } else {
        heading
    };
    let mut out = format!("> [!summary] {display_title}\n");
    let site_label = site_name
        .map(clean_single_line)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            Url::parse(source_url, ParsingMode::Strict)
                .host()
                .trim_start_matches("www.")
                .to_owned()
        });
    if let Some(target) = archive_link_target.map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!(
            "> [{}]({}) · [[{}]]\n",
            escape_markdown_alt(&site_label),
            source_url,
            target
        ));
    } else {
        out.push_str(&format!(
            "> [{}]({})\n",
            escape_markdown_alt(&site_label),
            source_url
        ));
    }
    if let Some(desc) = description.map(clean_single_line).filter(|s| !s.is_empty()) {
        let short = truncate_chars(&desc, MAX_SUMMARY_DESC_CHARS);
        out.push_str(&format!(">\n> {short}\n"));
    }
    let trimmed = out.trim_end().to_owned();
    if let Some(embed) = cover_embed.map(str::trim).filter(|s| !s.is_empty()) {
        format!("{trimmed}\n\n{embed}")
    } else {
        trimmed
    }
}

/// Maps a [`MediaEmbedProvider`] to its canonical oEmbed label.
pub fn media_provider_display_name(provider: MediaEmbedProvider) -> &'static str {
    provider.display_name()
}
