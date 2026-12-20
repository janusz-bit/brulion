//! Embedded YouTube video parsing (`docs/SYNTAX.md` §11 "Embedded YouTube videos").
//!
//! Pure, linear-time, `#![forbid(unsafe_code)]` parsing for:
//! 1. Obsidian-compatible Markdown & wiki embeds:
//!    - `![](https://www.youtube.com/watch?v=<id>)`
//!    - `![caption](https://youtu.be/<id>?t=83)`
//!    - `![caption|640x360](https://www.youtube.com/shorts/<id>)`
//!    - `![](<https://www.youtube.com/live/<id>>)`
//!    - `![[https://www.youtube.com/watch?v=<id>]]`
//!    - `![[https://youtu.be/<id>|caption]]`
//! 2. Logseq-compatible `{{video https://www.youtube.com/watch?v=<id>}}` embeds.
//! 3. Official YouTube HTML `<iframe>` embed snippets:
//!    `<iframe ... src="https://www.youtube.com/embed/<id>..." ...></iframe>`
//!    (or `youtube-nocookie.com/embed/<id>`).
//!
//! Nothing here executes scripts or touches the network: HTML is strictly tokenized into
//! validated typed fields (`video_id`, optional `start_seconds`, optional `playlist_id`,
//! sanitized `caption`) with strict host and scheme allowlisting.

use crate::xembed::{
    attr_value, clean_embed_caption, extract_md_image_url, find_closing_tag,
    find_unescaped_close_bracket, parse_opening_tag, strip_ascii_prefix_ignore_case,
};

/// Maximum byte length of a single-line YouTube Markdown/macro embed we parse.
const MAX_OPEN_TAG_BYTES: usize = 4096;
/// Maximum byte length of an HTML `<iframe>` YouTube embed snippet we parse.
const MAX_EMBED_BYTES: usize = 8192;
/// Maximum start timestamp accepted (24 hours, matching `docs/SYNTAX.md` §2 media fragments).
const MAX_START_SECONDS: u32 = 86_400;

/// How a YouTube video embed was written in the Markdown source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YouTubeEmbedSourceKind {
    /// Official `<iframe src="https://www.youtube.com/embed/..."></iframe>` snippet.
    Html,
    /// Obsidian-style `![](https://youtube.com/...)` or `![[https://youtu.be/...]]`.
    MarkdownImage,
    /// Logseq-style `{{video https://youtube.com/...}}` macro.
    Macro,
}

/// Validated YouTube video URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YouTubeUrl {
    /// Exact 11-character YouTube video identifier (`[A-Za-z0-9_-]{11}`).
    pub video_id: String,
    /// Optional start offset in seconds (`1..=86_400`).
    pub start_seconds: Option<u32>,
    /// Optional sanitized playlist ID (`list=...`).
    pub playlist_id: Option<String>,
    /// True when the source URL used the `/shorts/<id>` path.
    pub is_shorts: bool,
    /// Canonical clean watch URL (`https://www.youtube.com/watch?v=<id>[&t=<n>s]`).
    pub canonical_url: String,
    /// Canonical privacy-enhanced embed URL (`https://www.youtube-nocookie.com/embed/<id>?rel=0...`).
    pub embed_url: String,
}

/// Structured, offline-ready data extracted from an embedded YouTube video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YouTubeEmbed {
    pub source_kind: YouTubeEmbedSourceKind,
    pub video_id: String,
    pub url: String,
    pub embed_url: String,
    pub caption: Option<String>,
    pub start_seconds: Option<u32>,
    pub playlist_id: Option<String>,
    pub is_shorts: bool,
}

// ---- URL & timestamp parsing --------------------------------------------------------------------

/// Parses an official YouTube video URL into its validated video ID, optional start offset,
/// optional playlist ID, and canonical watch + `youtube-nocookie.com` embed URLs.
///
/// Accepts:
/// - `https://www.youtube.com/watch?v=<11-char-id>[&t=...][&start=...][&list=...]`
/// - `https://youtu.be/<11-char-id>[?t=...][&list=...]`
/// - `https://www.youtube.com/shorts/<11-char-id>`
/// - `https://www.youtube.com/live/<11-char-id>`
/// - `https://www.youtube.com/embed/<11-char-id>`
/// - `https://www.youtube-nocookie.com/embed/<11-char-id>`
/// - `https://m.youtube.com/watch?v=<11-char-id>`
/// - `https://music.youtube.com/watch?v=<11-char-id>`
pub fn parse_youtube_url(raw: &str) -> Option<YouTubeUrl> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_OPEN_TAG_BYTES
        || trimmed.chars().any(char::is_whitespace)
    {
        return None;
    }

    let rest = strip_ascii_prefix_ignore_case(trimmed, "https://")
        .or_else(|| strip_ascii_prefix_ignore_case(trimmed, "http://"))?;

    let slash = rest.find('/')?;
    let authority = &rest[..slash];
    // Reject credentials (`user@host`) or explicit `:port` in authority.
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return None;
    }
    let host = authority.to_ascii_lowercase();
    let is_short_host = matches!(host.as_str(), "youtu.be" | "www.youtu.be");
    let is_nocookie_host = matches!(
        host.as_str(),
        "youtube-nocookie.com" | "www.youtube-nocookie.com"
    );
    let is_standard_host = matches!(
        host.as_str(),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com"
    );
    if !is_short_host && !is_nocookie_host && !is_standard_host {
        return None;
    }

    let path_and_more = &rest[slash + 1..];
    let (before_frag, fragment) = match path_and_more.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (path_and_more, None),
    };
    let (raw_path, query) = match before_frag.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (before_frag, None),
    };
    let path = raw_path.trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    let (video_id_raw, is_shorts) = if is_short_host {
        match segments.as_slice() {
            [id] => (*id, false),
            _ => return None,
        }
    } else if is_nocookie_host {
        match segments.as_slice() {
            [kind, id] if kind.eq_ignore_ascii_case("embed") => (*id, false),
            _ => return None,
        }
    } else {
        match segments.as_slice() {
            [kind] if kind.eq_ignore_ascii_case("watch") => {
                let id = query.and_then(|q| find_query_param(q, "v"))?;
                (id, false)
            }
            [kind, id] if kind.eq_ignore_ascii_case("embed") => (*id, false),
            [kind, id] if kind.eq_ignore_ascii_case("shorts") => (*id, true),
            [kind, id] if kind.eq_ignore_ascii_case("live") => (*id, false),
            [kind, id] if kind.eq_ignore_ascii_case("v") => (*id, false),
            _ => return None,
        }
    };

    if !is_valid_youtube_video_id(video_id_raw) {
        return None;
    }
    let video_id = video_id_raw.to_owned();

    let start_seconds = query
        .and_then(|q| {
            find_query_param(q, "t")
                .or_else(|| find_query_param(q, "start"))
                .or_else(|| find_query_param(q, "time_continue"))
        })
        .and_then(parse_youtube_timestamp)
        .or_else(|| {
            fragment.and_then(|frag| {
                find_query_param(frag, "t")
                    .or_else(|| find_query_param(frag, "start"))
                    .and_then(parse_youtube_timestamp)
            })
        });

    let playlist_id = query
        .and_then(|q| find_query_param(q, "list"))
        .filter(|id| is_valid_playlist_id(id))
        .map(str::to_owned);

    let canonical_url =
        build_canonical_watch_url(&video_id, start_seconds, playlist_id.as_deref(), is_shorts);
    let embed_url = build_embed_url(&video_id, start_seconds, playlist_id.as_deref());

    Some(YouTubeUrl {
        video_id,
        start_seconds,
        playlist_id,
        is_shorts,
        canonical_url,
        embed_url,
    })
}

/// True when `raw` is a valid YouTube video URL.
pub fn is_youtube_url(raw: &str) -> bool {
    parse_youtube_url(raw).is_some()
}

/// Formats a start timestamp in seconds as `m:ss` or `h:mm:ss`.
pub fn format_youtube_timestamp(total_seconds: u32) -> String {
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn is_valid_youtube_video_id(s: &str) -> bool {
    s.len() == 11
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_valid_playlist_id(s: &str) -> bool {
    (2..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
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

/// Parses a YouTube start offset (`83`, `83s`, `1m23s`, `1h2m3s`, `1:23`, `1:02:03`) into seconds.
/// Returns `None` for 0, malformed strings, or offsets above 24 hours.
pub fn parse_youtube_timestamp(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 24 {
        return None;
    }

    // Plain integer seconds (`83`) or seconds with trailing `s` (`83s`)
    let plain_digits = trimmed
        .strip_suffix('s')
        .or_else(|| trimmed.strip_suffix('S'))
        .unwrap_or(trimmed);
    if !plain_digits.is_empty() && plain_digits.bytes().all(|b| b.is_ascii_digit()) {
        let secs = plain_digits.parse::<u32>().ok()?;
        return (1..=MAX_START_SECONDS).contains(&secs).then_some(secs);
    }

    // Colon form `mm:ss` or `hh:mm:ss`
    if trimmed.contains(':') {
        let parts: Vec<&str> = trimmed.split(':').collect();
        let secs = match parts.as_slice() {
            [m, s]
                if !m.is_empty()
                    && !s.is_empty()
                    && m.bytes().all(|b| b.is_ascii_digit())
                    && s.bytes().all(|b| b.is_ascii_digit()) =>
            {
                let mins = m.parse::<u32>().ok()?;
                let sec = s.parse::<u32>().ok()?;
                if sec >= 60 {
                    return None;
                }
                mins.checked_mul(60)?.checked_add(sec)?
            }
            [h, m, s]
                if !h.is_empty()
                    && !m.is_empty()
                    && !s.is_empty()
                    && h.bytes().all(|b| b.is_ascii_digit())
                    && m.bytes().all(|b| b.is_ascii_digit())
                    && s.bytes().all(|b| b.is_ascii_digit()) =>
            {
                let hrs = h.parse::<u32>().ok()?;
                let mins = m.parse::<u32>().ok()?;
                let sec = s.parse::<u32>().ok()?;
                if mins >= 60 || sec >= 60 {
                    return None;
                }
                hrs.checked_mul(3600)?
                    .checked_add(mins.checked_mul(60)?)?
                    .checked_add(sec)?
            }
            _ => return None,
        };
        return (1..=MAX_START_SECONDS).contains(&secs).then_some(secs);
    }

    // Unit form (`1h2m3s`, `1m23s`, `2m`, `1h30s`)
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    let mut total = 0u32;
    let mut last_rank = 0u8; // 1 = h, 2 = m, 3 = s
    while i < bytes.len() {
        let num_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == num_start || i >= bytes.len() {
            return None;
        }
        let val = trimmed[num_start..i].parse::<u32>().ok()?;
        let (rank, mult) = match bytes[i].to_ascii_lowercase() {
            b'h' => (1u8, 3600u32),
            b'm' => (2u8, 60u32),
            b's' => (3u8, 1u32),
            _ => return None,
        };
        if rank <= last_rank {
            return None;
        }
        last_rank = rank;
        total = total.checked_add(val.checked_mul(mult)?)?;
        i += 1;
    }
    (1..=MAX_START_SECONDS).contains(&total).then_some(total)
}

fn build_canonical_watch_url(
    video_id: &str,
    start_seconds: Option<u32>,
    playlist_id: Option<&str>,
    is_shorts: bool,
) -> String {
    if is_shorts {
        let mut url = format!("https://www.youtube.com/shorts/{video_id}");
        let mut has_query = false;
        if let Some(secs) = start_seconds
            && secs > 0
        {
            url.push_str(&format!("?t={secs}s"));
            has_query = true;
        }
        if let Some(list) = playlist_id {
            url.push_str(if has_query { "&list=" } else { "?list=" });
            url.push_str(list);
        }
        return url;
    }
    let mut url = format!("https://www.youtube.com/watch?v={video_id}");
    if let Some(secs) = start_seconds
        && secs > 0
    {
        url.push_str(&format!("&t={secs}s"));
    }
    if let Some(list) = playlist_id {
        url.push_str("&list=");
        url.push_str(list);
    }
    url
}

fn build_embed_url(
    video_id: &str,
    start_seconds: Option<u32>,
    playlist_id: Option<&str>,
) -> String {
    let mut url = format!("https://www.youtube-nocookie.com/embed/{video_id}?rel=0");
    if let Some(secs) = start_seconds
        && secs > 0
    {
        url.push_str(&format!("&start={secs}"));
    }
    if let Some(list) = playlist_id {
        url.push_str(&format!("&list={list}"));
    }
    url
}

// ---- Top-level embed parser ---------------------------------------------------------------------

/// Parses an embedded YouTube video from any of the three supported syntaxes:
/// 1. Official `<iframe src="https://www.youtube.com/embed/..."></iframe>` HTML snippet
/// 2. Obsidian-compatible `![](https://www.youtube.com/watch?v=...)` / `![[https://youtu.be/...]]`
/// 3. Logseq-compatible `{{video https://www.youtube.com/watch?v=...}}`
pub fn parse_youtube_embed(input: &str) -> Option<YouTubeEmbed> {
    parse_youtube_embed_html(input)
        .or_else(|| parse_youtube_embed_markdown_image(input))
        .or_else(|| parse_youtube_embed_macro(input))
}

/// Parses an Obsidian-compatible standalone YouTube Markdown or wiki embed:
/// - `![](https://www.youtube.com/watch?v=dQw4w9WgXcQ)`
/// - `![Caption](https://youtu.be/dQw4w9WgXcQ?t=83)`
/// - `![Caption|640x360](https://www.youtube.com/shorts/AbCdEf12345)`
/// - `![](<https://www.youtube.com/watch?v=dQw4w9WgXcQ>)`
/// - `![[https://youtu.be/dQw4w9WgXcQ]]`
/// - `![[https://youtu.be/dQw4w9WgXcQ|Caption]]`
pub fn parse_youtube_embed_markdown_image(input: &str) -> Option<YouTubeEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.len() > MAX_OPEN_TAG_BYTES {
        return None;
    }

    // 1. Wiki-embed `![[https://youtu.be/...(|caption)]]`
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
        let parsed = parse_youtube_url(raw_url)?;
        let caption = clean_embed_caption(raw_display);
        return Some(YouTubeEmbed {
            source_kind: YouTubeEmbedSourceKind::MarkdownImage,
            video_id: parsed.video_id,
            url: parsed.canonical_url,
            embed_url: parsed.embed_url,
            caption,
            start_seconds: parsed.start_seconds,
            playlist_id: parsed.playlist_id,
            is_shorts: parsed.is_shorts,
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
    let parsed = parse_youtube_url(raw_url)?;
    let caption = clean_embed_caption(alt);

    Some(YouTubeEmbed {
        source_kind: YouTubeEmbedSourceKind::MarkdownImage,
        video_id: parsed.video_id,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        caption,
        start_seconds: parsed.start_seconds,
        playlist_id: parsed.playlist_id,
        is_shorts: parsed.is_shorts,
    })
}

/// Parses a Logseq-style `{{video https://www.youtube.com/watch?v=...}}` macro embed.
pub fn parse_youtube_embed_macro(input: &str) -> Option<YouTubeEmbed> {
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
    let parsed = parse_youtube_url(raw_url)?;
    Some(YouTubeEmbed {
        source_kind: YouTubeEmbedSourceKind::Macro,
        video_id: parsed.video_id,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        caption: None,
        start_seconds: parsed.start_seconds,
        playlist_id: parsed.playlist_id,
        is_shorts: parsed.is_shorts,
    })
}

/// Parses an official YouTube `<iframe ... src="https://www.youtube.com/embed/..."></iframe>`
/// (or `youtube-nocookie.com/embed/...`) HTML embed snippet without executing HTML or scripts.
pub fn parse_youtube_embed_html(input: &str) -> Option<YouTubeEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_EMBED_BYTES {
        return None;
    }
    let (attrs, after_open) = parse_opening_tag(trimmed, "iframe")?;
    let consumed = trimmed.len().saturating_sub(after_open.len());
    let is_self_closing = trimmed[..consumed].ends_with("/>");
    // Allow either self-closing `<iframe ... />` (nothing after) or `<iframe>...</iframe>` with
    // nothing after the closing tag and no nested HTML tags inside.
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
    let parsed = parse_youtube_url(&normalized_src)?;

    let caption = attr_value(&attrs, "title").and_then(|raw_title| {
        let cleaned = raw_title.trim();
        if cleaned.is_empty() || cleaned.eq_ignore_ascii_case("youtube video player") {
            None
        } else {
            Some(cleaned.to_owned())
        }
    });

    Some(YouTubeEmbed {
        source_kind: YouTubeEmbedSourceKind::Html,
        video_id: parsed.video_id,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        caption,
        start_seconds: parsed.start_seconds,
        playlist_id: parsed.playlist_id,
        is_shorts: parsed.is_shorts,
    })
}
