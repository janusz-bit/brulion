//! Embedded Vimeo, Spotify, SoundCloud, and Loom media parsing
//! (`docs/SYNTAX.md` §11 "Embedded Vimeo, Spotify, SoundCloud, and Loom media").
//!
//! Pure, linear-time, `#![forbid(unsafe_code)]` parsing (zero regex, zero recursion, zero new
//! dependencies) for:
//! 1. Obsidian-compatible Markdown & wiki embeds:
//!    - `![](https://vimeo.com/<id>)`, `![[https://vimeo.com/<id>|Caption]]`
//!    - `![](https://open.spotify.com/track/<id>)`, `![[https://open.spotify.com/episode/<id>|Caption]]`
//!    - `![](https://soundcloud.com/<user>/<track>)`, `![[https://soundcloud.com/<user>/sets/<set>|Caption]]`
//!    - `![](https://www.loom.com/share/<id>)`, `![[https://www.loom.com/share/<id>|Caption]]`
//! 2. Logseq-compatible `{{video <url>}}` embeds (Vimeo and Loom only).
//! 3. Official HTML `<iframe>` embed snippets for all four providers.
//!
//! Nothing here executes scripts or touches the network: HTML is strictly tokenized into
//! validated typed fields with exact host, path, and ID allowlists, userinfo/port rejection,
//! privacy-safe embed URL canonicalization (`dnt=1` on Vimeo, `auto_play=false` on SoundCloud,
//! never `autoplay=1`), and strict byte bounds.

use crate::xembed::{
    attr_value, clean_embed_caption, extract_md_image_url, find_closing_tag,
    find_unescaped_close_bracket, parse_opening_tag, strip_ascii_prefix_ignore_case,
};
use crate::youtubeembed::parse_youtube_timestamp;

/// Maximum byte length of a single-line URL, Markdown, wiki, or macro media embed we parse.
const MAX_OPEN_TAG_BYTES: usize = 4096;
/// Maximum byte length of an HTML `<iframe>` media embed snippet we parse.
const MAX_EMBED_BYTES: usize = 8192;
/// Maximum length of a SoundCloud user, track, or set slug.
const MAX_SOUNDCLOUD_SLUG_LEN: usize = 128;

/// Supported third-party video and audio embed providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaEmbedProvider {
    Vimeo,
    Spotify,
    SoundCloud,
    Loom,
}

impl MediaEmbedProvider {
    /// Lower-case provider identifier (`"vimeo"`, `"spotify"`, `"soundcloud"`, `"loom"`).
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Vimeo => "vimeo",
            Self::Spotify => "spotify",
            Self::SoundCloud => "soundcloud",
            Self::Loom => "loom",
        }
    }

    /// Human-readable provider badge name (`"Vimeo"`, `"Spotify"`, `"SoundCloud"`, `"Loom"`).
    pub const fn display_name(&self) -> &'static str {
        match self {
            Self::Vimeo => "Vimeo",
            Self::Spotify => "Spotify",
            Self::SoundCloud => "SoundCloud",
            Self::Loom => "Loom",
        }
    }

    /// True for video embed providers (Vimeo, Loom).
    pub const fn is_video(&self) -> bool {
        matches!(self, Self::Vimeo | Self::Loom)
    }

    /// True for audio embed providers (Spotify, SoundCloud).
    pub const fn is_audio(&self) -> bool {
        matches!(self, Self::Spotify | Self::SoundCloud)
    }

    /// True when Logseq's `{{video <url>}}` macro is supported (Vimeo, Loom).
    pub const fn supports_video_macro(&self) -> bool {
        matches!(self, Self::Vimeo | Self::Loom)
    }
}

/// How a media embed was written in the Markdown source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaEmbedSourceKind {
    /// Official `<iframe ... src="..."></iframe>` HTML snippet.
    Html,
    /// Obsidian-style `![](url)` or `![[url|Caption]]`.
    MarkdownImage,
    /// Logseq-style `{{video url}}` macro (Vimeo and Loom only).
    Macro,
}

/// Validated media embed URL with canonical watch/listen and privacy-safe embed URLs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaEmbedUrl {
    pub provider: MediaEmbedProvider,
    pub item_id: String,
    pub resource_kind: String,
    pub start_seconds: Option<u32>,
    pub canonical_url: String,
    pub embed_url: String,
}

/// Structured, offline-ready data extracted from an embedded Vimeo, Spotify, SoundCloud, or Loom
/// item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaEmbed {
    pub provider: MediaEmbedProvider,
    pub source_kind: MediaEmbedSourceKind,
    pub item_id: String,
    pub resource_kind: String,
    pub url: String,
    pub embed_url: String,
    pub caption: Option<String>,
    pub start_seconds: Option<u32>,
}

// ---- Shared URL helpers -------------------------------------------------------------------------

struct ParsedHttpUrl<'a> {
    host: String,
    segments: Vec<&'a str>,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

fn split_http_url(raw: &str) -> Option<ParsedHttpUrl<'_>> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_OPEN_TAG_BYTES
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }

    let rest = strip_ascii_prefix_ignore_case(trimmed, "https://")
        .or_else(|| strip_ascii_prefix_ignore_case(trimmed, "http://"))?;

    let slash = rest.find('/')?;
    let authority = &rest[..slash];
    // Reject empty authority, userinfo credentials (`user@host`), explicit `:port`, or backslash.
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains(':')
        || authority.contains('\\')
    {
        return None;
    }
    let host = authority.to_ascii_lowercase();

    let path_and_more = &rest[slash + 1..];
    let (before_frag, fragment) = match path_and_more.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (path_and_more, None),
    };
    let (raw_path, query) = match before_frag.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (before_frag, None),
    };
    if raw_path.contains('\\') {
        return None;
    }
    let path = raw_path.trim_end_matches('/');
    if path.is_empty() {
        return None;
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.iter().any(|s| s.is_empty()) {
        return None;
    }

    Some(ParsedHttpUrl {
        host,
        segments,
        query,
        fragment,
    })
}

fn find_query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k.eq_ignore_ascii_case(key)
            && !v.is_empty()
        {
            return Some(v);
        }
    }
    None
}

fn is_nonzero_digits(s: &str, max_len: usize) -> bool {
    !s.is_empty()
        && s.len() <= max_len
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.bytes().any(|b| b != b'0')
}

fn is_ascii_hex_range(s: &str, min_len: usize, max_len: usize) -> bool {
    (min_len..=max_len).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn percent_encode_url_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() + 16);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
    }
    out
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_strict(input: &str) -> Option<String> {
    if input.is_empty() || input.len() > MAX_OPEN_TAG_BYTES {
        return None;
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let decoded = if b == b'%' {
            let hi = hex_nibble(*bytes.get(i + 1)?)?;
            let lo = hex_nibble(*bytes.get(i + 2)?)?;
            i += 3;
            (hi << 4) | lo
        } else {
            i += 1;
            b
        };
        // Reject NUL and ASCII control bytes.
        if decoded < 0x20 || decoded == 0x7f {
            return None;
        }
        out.push(decoded);
    }
    String::from_utf8(out).ok()
}

// ---- Vimeo --------------------------------------------------------------------------------------

/// Parses a Vimeo video URL (`vimeo.com/<id>`, `vimeo.com/<id>/<hash>`, `vimeo.com/video/<id>`,
/// `vimeo.com/manage/videos/<id>[/<hash>]`, or `player.vimeo.com/video/<id>`).
///
/// The resulting `embed_url` always sets `dnt=1` and never sets `autoplay=1`.
pub fn parse_vimeo_url(raw: &str) -> Option<MediaEmbedUrl> {
    let url = split_http_url(raw)?;
    let is_player = url.host == "player.vimeo.com";
    let is_web = matches!(url.host.as_str(), "vimeo.com" | "www.vimeo.com");
    if !is_player && !is_web {
        return None;
    }

    let (id_raw, path_hash) = if is_player {
        match url.segments.as_slice() {
            [video_seg, id] if video_seg.eq_ignore_ascii_case("video") => (*id, None),
            _ => return None,
        }
    } else {
        match url.segments.as_slice() {
            [id] => (*id, None),
            [seg, id] if seg.eq_ignore_ascii_case("video") => (*id, None),
            [id, hash] => (*id, Some(*hash)),
            [manage, videos, id]
                if manage.eq_ignore_ascii_case("manage")
                    && videos.eq_ignore_ascii_case("videos") =>
            {
                (*id, None)
            }
            [manage, videos, id, hash]
                if manage.eq_ignore_ascii_case("manage")
                    && videos.eq_ignore_ascii_case("videos") =>
            {
                (*id, Some(*hash))
            }
            _ => return None,
        }
    };

    if !is_nonzero_digits(id_raw, 20) {
        return None;
    }
    let privacy_hash = match path_hash {
        Some(h) => {
            if !is_ascii_hex_range(h, 6, 32) {
                return None;
            }
            Some(h.to_ascii_lowercase())
        }
        None => url
            .query
            .and_then(|q| find_query_param(q, "h"))
            .filter(|h| is_ascii_hex_range(h, 6, 32))
            .map(|h| h.to_ascii_lowercase()),
    };

    let start_seconds = url
        .fragment
        .and_then(|frag| find_query_param(frag, "t"))
        .or_else(|| url.query.and_then(|q| find_query_param(q, "t")))
        .and_then(parse_youtube_timestamp);

    let mut canonical_url = format!("https://vimeo.com/{id_raw}");
    if let Some(h) = &privacy_hash {
        canonical_url.push('/');
        canonical_url.push_str(h);
    }
    if let Some(secs) = start_seconds {
        canonical_url.push_str(&format!("#t={secs}s"));
    }

    let mut embed_url = format!("https://player.vimeo.com/video/{id_raw}?");
    if let Some(h) = &privacy_hash {
        embed_url.push_str("h=");
        embed_url.push_str(h);
        embed_url.push('&');
    }
    embed_url.push_str("dnt=1");
    if let Some(secs) = start_seconds {
        embed_url.push_str(&format!("#t={secs}s"));
    }

    Some(MediaEmbedUrl {
        provider: MediaEmbedProvider::Vimeo,
        item_id: id_raw.to_owned(),
        resource_kind: "video".to_owned(),
        start_seconds,
        canonical_url,
        embed_url,
    })
}

/// True when `raw` is a valid Vimeo video URL.
pub fn is_vimeo_url(raw: &str) -> bool {
    parse_vimeo_url(raw).is_some()
}

// ---- Spotify ------------------------------------------------------------------------------------

/// Parses a Spotify URL (`open.spotify.com/{track,album,playlist,episode,show}/<id>`, optional
/// `/intl-xx/` locale prefix, `/embed/<kind>/<id>`, or `/embed-podcast/{episode,show}/<id>`).
pub fn parse_spotify_url(raw: &str) -> Option<MediaEmbedUrl> {
    let url = split_http_url(raw)?;
    if url.host != "open.spotify.com" {
        return None;
    }

    let (kind_raw, id_raw, podcast_only) = match url.segments.as_slice() {
        [kind, id] => (*kind, *id, false),
        [prefix, kind, id] if prefix.eq_ignore_ascii_case("embed") => (*kind, *id, false),
        [prefix, kind, id] if prefix.eq_ignore_ascii_case("embed-podcast") => (*kind, *id, true),
        [intl, kind, id] if is_spotify_intl_segment(intl) => (*kind, *id, false),
        _ => return None,
    };

    let kind = kind_raw.to_ascii_lowercase();
    let allowed = if podcast_only {
        matches!(kind.as_str(), "episode" | "show")
    } else {
        matches!(
            kind.as_str(),
            "track" | "album" | "playlist" | "episode" | "show"
        )
    };
    if !allowed {
        return None;
    }

    if id_raw.len() != 22 || !id_raw.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }

    let start_seconds = url
        .query
        .and_then(|q| find_query_param(q, "t"))
        .and_then(parse_youtube_timestamp);

    let mut canonical_url = format!("https://open.spotify.com/{kind}/{id_raw}");
    let mut embed_url = format!("https://open.spotify.com/embed/{kind}/{id_raw}");
    if let Some(secs) = start_seconds {
        let suffix = format!("?t={secs}");
        canonical_url.push_str(&suffix);
        embed_url.push_str(&suffix);
    }

    Some(MediaEmbedUrl {
        provider: MediaEmbedProvider::Spotify,
        item_id: id_raw.to_owned(),
        resource_kind: kind,
        start_seconds,
        canonical_url,
        embed_url,
    })
}

fn is_spotify_intl_segment(s: &str) -> bool {
    let Some(rest) = strip_ascii_prefix_ignore_case(s, "intl-") else {
        return false;
    };
    (2..=12).contains(&rest.len())
        && !rest.starts_with('-')
        && !rest.ends_with('-')
        && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// True when `raw` is a valid Spotify embed URL.
pub fn is_spotify_url(raw: &str) -> bool {
    parse_spotify_url(raw).is_some()
}

// ---- SoundCloud ---------------------------------------------------------------------------------

fn is_valid_soundcloud_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_SOUNDCLOUD_SLUG_LEN
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
}

fn is_reserved_soundcloud_root(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "discover"
            | "search"
            | "stream"
            | "upload"
            | "settings"
            | "pages"
            | "you"
            | "charts"
            | "stations"
            | "people"
            | "messages"
            | "notifications"
            | "signin"
            | "signup"
            | "logout"
            | "jobs"
            | "imprint"
            | "terms-of-use"
            | "mobile"
            | "pro"
            | "go"
            | "creators"
    )
}

fn is_reserved_soundcloud_user_tab(s: &str) -> bool {
    matches!(
        s.to_ascii_lowercase().as_str(),
        "likes"
            | "tracks"
            | "albums"
            | "sets"
            | "reposts"
            | "followers"
            | "following"
            | "popular-tracks"
            | "comments"
            | "recommended"
    )
}

fn parse_soundcloud_web_path(segments: &[&str]) -> Option<MediaEmbedUrl> {
    let (resource_kind, item_id) = match segments {
        [user, track] => {
            if !is_valid_soundcloud_slug(user)
                || is_reserved_soundcloud_root(user)
                || !is_valid_soundcloud_slug(track)
                || is_reserved_soundcloud_user_tab(track)
            {
                return None;
            }
            ("track", format!("{user}/{track}"))
        }
        [user, sets_seg, set_slug] if sets_seg.eq_ignore_ascii_case("sets") => {
            if !is_valid_soundcloud_slug(user)
                || is_reserved_soundcloud_root(user)
                || !is_valid_soundcloud_slug(set_slug)
            {
                return None;
            }
            ("set", format!("{user}/sets/{set_slug}"))
        }
        _ => return None,
    };

    let canonical_url = format!("https://soundcloud.com/{item_id}");
    let embed_url = format!(
        "https://w.soundcloud.com/player/?url={}&auto_play=false",
        percent_encode_url_component(&canonical_url)
    );
    Some(MediaEmbedUrl {
        provider: MediaEmbedProvider::SoundCloud,
        item_id,
        resource_kind: resource_kind.to_owned(),
        start_seconds: None,
        canonical_url,
        embed_url,
    })
}

fn parse_soundcloud_inner_target(raw_inner: &str) -> Option<MediaEmbedUrl> {
    let inner = split_http_url(raw_inner)?;
    if matches!(
        inner.host.as_str(),
        "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com"
    ) {
        return parse_soundcloud_web_path(&inner.segments);
    }
    if inner.host == "api.soundcloud.com" {
        let (prefix, resource_kind, id_raw) = match inner.segments.as_slice() {
            [seg, id] if seg.eq_ignore_ascii_case("tracks") => ("tracks", "track", *id),
            [seg, id] if seg.eq_ignore_ascii_case("playlists") => ("playlists", "set", *id),
            _ => return None,
        };
        if !is_nonzero_digits(id_raw, 20) {
            return None;
        }
        let item_id = format!("{prefix}/{id_raw}");
        let target_api_url = format!("https://api.soundcloud.com/{item_id}");
        let embed_url = format!(
            "https://w.soundcloud.com/player/?url={}&auto_play=false",
            percent_encode_url_component(&target_api_url)
        );
        return Some(MediaEmbedUrl {
            provider: MediaEmbedProvider::SoundCloud,
            item_id,
            resource_kind: resource_kind.to_owned(),
            start_seconds: None,
            canonical_url: embed_url.clone(),
            embed_url,
        });
    }
    None
}

/// Parses a SoundCloud track/set URL (`soundcloud.com/<user>/<track>`,
/// `soundcloud.com/<user>/sets/<set>`) or player URL (`w.soundcloud.com/player/?url=...`).
///
/// The resulting `embed_url` always sets `auto_play=false` and decodes the inner `url` parameter
/// exactly once.
pub fn parse_soundcloud_url(raw: &str) -> Option<MediaEmbedUrl> {
    let url = split_http_url(raw)?;
    if matches!(
        url.host.as_str(),
        "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com"
    ) {
        return parse_soundcloud_web_path(&url.segments);
    }
    if url.host == "w.soundcloud.com" {
        let [player_seg] = url.segments.as_slice() else {
            return None;
        };
        if !player_seg.eq_ignore_ascii_case("player") {
            return None;
        }
        let encoded_target = url.query.and_then(|q| find_query_param(q, "url"))?;
        let decoded_target = percent_decode_strict(encoded_target)?;
        return parse_soundcloud_inner_target(&decoded_target);
    }
    None
}

/// True when `raw` is a valid SoundCloud embed URL.
pub fn is_soundcloud_url(raw: &str) -> bool {
    parse_soundcloud_url(raw).is_some()
}

// ---- Loom ---------------------------------------------------------------------------------------

/// Parses a Loom video URL (`loom.com/share/<32-hex>` or `loom.com/embed/<32-hex>`).
pub fn parse_loom_url(raw: &str) -> Option<MediaEmbedUrl> {
    let url = split_http_url(raw)?;
    if !matches!(url.host.as_str(), "loom.com" | "www.loom.com") {
        return None;
    }

    let [kind, id_raw] = url.segments.as_slice() else {
        return None;
    };
    if !kind.eq_ignore_ascii_case("share") && !kind.eq_ignore_ascii_case("embed") {
        return None;
    }
    if id_raw.len() != 32 || !id_raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let item_id = id_raw.to_ascii_lowercase();

    let start_seconds = url
        .query
        .and_then(|q| find_query_param(q, "t"))
        .or_else(|| url.fragment.and_then(|frag| find_query_param(frag, "t")))
        .and_then(parse_youtube_timestamp);

    let mut canonical_url = format!("https://www.loom.com/share/{item_id}");
    let mut embed_url = format!("https://www.loom.com/embed/{item_id}");
    if let Some(secs) = start_seconds {
        let suffix = format!("?t={secs}");
        canonical_url.push_str(&suffix);
        embed_url.push_str(&suffix);
    }

    Some(MediaEmbedUrl {
        provider: MediaEmbedProvider::Loom,
        item_id,
        resource_kind: "video".to_owned(),
        start_seconds,
        canonical_url,
        embed_url,
    })
}

/// True when `raw` is a valid Loom video URL.
pub fn is_loom_url(raw: &str) -> bool {
    parse_loom_url(raw).is_some()
}

// ---- Unified dispatch ---------------------------------------------------------------------------

/// Parses a URL for any of the four supported media embed providers (Vimeo, Spotify, SoundCloud,
/// Loom).
pub fn parse_media_embed_url(raw: &str) -> Option<MediaEmbedUrl> {
    parse_vimeo_url(raw)
        .or_else(|| parse_spotify_url(raw))
        .or_else(|| parse_soundcloud_url(raw))
        .or_else(|| parse_loom_url(raw))
}

/// True when `raw` is a valid Vimeo, Spotify, SoundCloud, or Loom embed URL.
pub fn is_media_embed_url(raw: &str) -> bool {
    parse_media_embed_url(raw).is_some()
}

/// Parses an embedded Vimeo, Spotify, SoundCloud, or Loom item from any supported syntax:
/// 1. Official `<iframe src="..."></iframe>` HTML snippet
/// 2. Obsidian-compatible `![](url)` / `![[url|Caption]]`
/// 3. Logseq-compatible `{{video url}}` (Vimeo and Loom only)
pub fn parse_media_embed(input: &str) -> Option<MediaEmbed> {
    parse_media_embed_html(input)
        .or_else(|| parse_media_embed_markdown_image(input))
        .or_else(|| parse_media_embed_macro(input))
}

/// Parses an Obsidian-compatible standalone Vimeo, Spotify, SoundCloud, or Loom Markdown or wiki
/// embed.
pub fn parse_media_embed_markdown_image(input: &str) -> Option<MediaEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.len() > MAX_OPEN_TAG_BYTES {
        return None;
    }

    // 1. Wiki-embed `![[url(|caption)]]`
    if let Some(inner) = trimmed
        .strip_prefix("![[")
        .and_then(|s| s.strip_suffix("]]"))
    {
        if inner.contains("]]") || inner.contains("[[") {
            return None;
        }
        let (raw_url, raw_display) = match inner.split_once('|') {
            Some((u, d)) => (u.trim(), d.trim()),
            None => (inner.trim(), ""),
        };
        let parsed = parse_media_embed_url(raw_url)?;
        let caption = clean_embed_caption(raw_display);
        return Some(MediaEmbed {
            provider: parsed.provider,
            source_kind: MediaEmbedSourceKind::MarkdownImage,
            item_id: parsed.item_id,
            resource_kind: parsed.resource_kind,
            url: parsed.canonical_url,
            embed_url: parsed.embed_url,
            caption,
            start_seconds: parsed.start_seconds,
        });
    }

    // 2. Markdown image `![alt](url)`, `![alt](<url>)`, or `![alt](url "title")`
    if !trimmed.starts_with("![") || !trimmed.ends_with(')') {
        return None;
    }
    let close_bracket = find_unescaped_close_bracket(trimmed, 2)?;
    let alt = &trimmed[2..close_bracket];
    if trimmed.as_bytes().get(close_bracket + 1) != Some(&b'(') {
        return None;
    }
    let dest_inner = trimmed[close_bracket + 2..trimmed.len() - 1].trim();
    if dest_inner.is_empty() {
        return None;
    }
    let raw_url = extract_md_image_url(dest_inner)?;
    let parsed = parse_media_embed_url(raw_url)?;
    let caption = clean_embed_caption(alt);

    Some(MediaEmbed {
        provider: parsed.provider,
        source_kind: MediaEmbedSourceKind::MarkdownImage,
        item_id: parsed.item_id,
        resource_kind: parsed.resource_kind,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        caption,
        start_seconds: parsed.start_seconds,
    })
}

/// Parses a Logseq-style `{{video <url>}}` macro embed for video providers (Vimeo and Loom only).
pub fn parse_media_embed_macro(input: &str) -> Option<MediaEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.len() > MAX_OPEN_TAG_BYTES {
        return None;
    }
    let inner = trimmed
        .strip_prefix("{{")
        .and_then(|s| s.strip_suffix("}}"))?
        .trim();
    let after_head = strip_ascii_prefix_ignore_case(inner, "video")?;
    let first_byte = after_head.as_bytes().first().copied()?;
    if !first_byte.is_ascii_whitespace() {
        return None;
    }
    let raw_url = after_head.trim();
    if raw_url.is_empty() || raw_url.chars().any(char::is_whitespace) {
        return None;
    }
    let parsed = parse_media_embed_url(raw_url)?;
    if !parsed.provider.supports_video_macro() {
        return None;
    }
    Some(MediaEmbed {
        provider: parsed.provider,
        source_kind: MediaEmbedSourceKind::Macro,
        item_id: parsed.item_id,
        resource_kind: parsed.resource_kind,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        caption: None,
        start_seconds: parsed.start_seconds,
    })
}

fn is_generic_player_title(title: &str) -> bool {
    matches!(
        title.trim().to_ascii_lowercase().as_str(),
        "vimeo video player"
            | "spotify embed"
            | "spotify"
            | "soundcloud"
            | "soundcloud player"
            | "loom video player"
    )
}

/// Parses an official Vimeo, Spotify, SoundCloud, or Loom `<iframe ... src="..."></iframe>` HTML
/// embed snippet without executing HTML or scripts.
pub fn parse_media_embed_html(input: &str) -> Option<MediaEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_EMBED_BYTES {
        return None;
    }
    let (attrs, after_open) = parse_opening_tag(trimmed, "iframe")?;
    // Reject duplicate `src` attributes to prevent parser-differential smuggling.
    if attrs
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("src"))
        .count()
        != 1
    {
        return None;
    }
    let consumed = trimmed.len().saturating_sub(after_open.len());
    let is_self_closing = trimmed[..consumed].ends_with("/>");
    let tail = after_open.trim();
    if tail.is_empty() {
        if !is_self_closing {
            return None;
        }
    } else {
        if is_self_closing {
            return None;
        }
        let (close_start, close_end) = find_closing_tag(tail, "iframe")?;
        if tail[..close_start].contains('<') || !tail[close_end..].trim().is_empty() {
            return None;
        }
    }

    let raw_src = attr_value(&attrs, "src")?;
    let trimmed_src = raw_src.trim();
    let normalized_src = if let Some(rest) = trimmed_src.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        trimmed_src.to_owned()
    };
    let parsed = parse_media_embed_url(&normalized_src)?;

    let caption = attr_value(&attrs, "title").and_then(|raw_title| {
        let cleaned = raw_title.trim();
        if cleaned.is_empty() || is_generic_player_title(cleaned) {
            None
        } else {
            Some(cleaned.to_owned())
        }
    });

    Some(MediaEmbed {
        provider: parsed.provider,
        source_kind: MediaEmbedSourceKind::Html,
        item_id: parsed.item_id,
        resource_kind: parsed.resource_kind,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        caption,
        start_seconds: parsed.start_seconds,
    })
}
