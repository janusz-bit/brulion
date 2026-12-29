//! Embedded Bluesky, Reddit, CodePen, and Figma parsing
//! (`docs/SYNTAX.md` §11 "Embedded Bluesky, Reddit, CodePen, and Figma content").
//!
//! Pure, linear-time, `#![forbid(unsafe_code)]` parsing (zero regex, zero recursion, zero new
//! dependencies) for:
//! 1. **Bluesky** (`bsky.app/profile/<handle-or-did>/post/<rkey>`,
//!    `embed.bsky.app/embed/<actor>/app.bsky.feed.post/<rkey>`):
//!    - Obsidian `![](url)` / `![[url|Caption]]`
//!    - Official `<blockquote class="bluesky-embed" ...>...</blockquote>` + optional companion
//!      `<script async src="https://embed.bsky.app/static/embed.js" ...></script>`
//!    - Official `<iframe src="https://embed.bsky.app/..."></iframe>`
//! 2. **Reddit** (`{www.,old.,}reddit.com/r/<sub>/comments/<id>/...`,
//!    `embed.reddit.com/r/<sub>/comments/<id>/...`):
//!    - Obsidian `![](url)` / `![[url|Caption]]`
//!    - Official `<blockquote class="reddit-embed-bq" ...>...</blockquote>` + optional companion
//!      `<script async src="https://embed.reddit.com/widgets.js" ...></script>`
//!    - Official `<iframe src="https://embed.reddit.com/..."></iframe>`
//! 3. **CodePen** (`codepen.io/<user>/pen/<slug>`, `codepen.io/<user>/embed/[preview/]<slug>`):
//!    - Obsidian `![](url)` / `![[url|Caption]]`
//!    - Official `<iframe>` snippets
//! 4. **Figma** (`{www.,}figma.com/{file,design,board,proto}/<key>[/<slug>]`,
//!    `embed.figma.com/{file,design,board,proto}/<key>[/<slug>]`,
//!    `{www.,}figma.com/embed?embed_host=share&url=<encoded>`):
//!    - Obsidian `![](url)` / `![[url|Caption]]`
//!    - Official `<iframe>` snippets
//!
//! Nothing here executes scripts or touches the network: HTML is strictly tokenized and decoded
//! into typed runs ([`SocialEmbedRun`]) with URL scheme allowlisting (`http://` and `https://`
//! only), strict host/path/ID allowlists, userinfo/port rejection, duplicate-`src` rejection,
//! `<script>`/`<style>` stripping, and hard byte bounds.

use crate::xembed::{
    attr_value, clean_embed_caption, decode_html_entities, extract_md_image_url, find_closing_tag,
    find_unescaped_close_bracket, parse_opening_tag, strip_ascii_prefix_ignore_case,
};

/// Maximum byte length of an opening tag, single-line URL, Markdown/wiki embed, or `<script>` tag.
const MAX_OPEN_TAG_BYTES: usize = 4096;
/// Maximum byte length of an HTML `<iframe>` embed snippet we parse.
const MAX_IFRAME_EMBED_BYTES: usize = 8192;
/// Maximum byte length of an HTML `<blockquote>` embed snippet we parse.
const MAX_BLOCKQUOTE_EMBED_BYTES: usize = 65_536;
/// Maximum length of a Reddit or Figma path slug.
const MAX_SLUG_LEN: usize = 128;

/// Supported third-party social and developer embed providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SocialEmbedProvider {
    Bluesky,
    Reddit,
    CodePen,
    Figma,
}

impl SocialEmbedProvider {
    /// Lower-case provider identifier (`"bluesky"`, `"reddit"`, `"codepen"`, `"figma"`).
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Bluesky => "bluesky",
            Self::Reddit => "reddit",
            Self::CodePen => "codepen",
            Self::Figma => "figma",
        }
    }

    /// Human-readable provider badge name (`"Bluesky"`, `"Reddit"`, `"CodePen"`, `"Figma"`).
    pub const fn display_name(&self) -> &'static str {
        match self {
            Self::Bluesky => "Bluesky",
            Self::Reddit => "Reddit",
            Self::CodePen => "CodePen",
            Self::Figma => "Figma",
        }
    }

    /// True for social post providers (Bluesky, Reddit).
    pub const fn is_social(&self) -> bool {
        matches!(self, Self::Bluesky | Self::Reddit)
    }

    /// True for developer / design canvas providers (CodePen, Figma).
    pub const fn is_developer(&self) -> bool {
        matches!(self, Self::CodePen | Self::Figma)
    }

    /// Official iframe embed origin for strict `postMessage` and sandbox allowlisting.
    pub const fn embed_origin(&self) -> &'static str {
        match self {
            Self::Bluesky => "https://embed.bsky.app",
            Self::Reddit => "https://embed.reddit.com",
            Self::CodePen => "https://codepen.io",
            Self::Figma => "https://embed.figma.com",
        }
    }
}

/// How a social or developer embed was written in the Markdown source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialEmbedSourceKind {
    /// Official HTML snippet (`<blockquote>` + optional companion `<script>`, or `<iframe>`).
    Html,
    /// Obsidian-style `![](url)` or `![[url|Caption]]`.
    MarkdownImage,
}

/// One inline piece inside a paragraph of a parsed `<blockquote>` embed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocialEmbedRun {
    /// Plain decoded text (never raw HTML).
    Text(String),
    /// Safe external `http://` or `https://` hyperlink.
    Link { label: String, href: String },
    /// Explicit line break (`<br>` or single newline inside a paragraph).
    Break,
}

/// Validated Bluesky, Reddit, CodePen, or Figma embed URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialEmbedUrl {
    pub provider: SocialEmbedProvider,
    pub item_id: String,
    pub resource_kind: String,
    pub author_handle: Option<String>,
    pub community: Option<String>,
    pub canonical_url: String,
    pub embed_url: String,
}

/// Structured, offline-ready data extracted from an embedded Bluesky, Reddit, CodePen, or Figma
/// item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialEmbed {
    pub provider: SocialEmbedProvider,
    pub source_kind: SocialEmbedSourceKind,
    pub item_id: String,
    pub resource_kind: String,
    pub url: String,
    pub embed_url: String,
    pub title: Option<String>,
    pub author_name: Option<String>,
    pub author_handle: Option<String>,
    pub community: Option<String>,
    pub date_label: Option<String>,
    pub lang: Option<String>,
    pub dir: Option<String>,
    pub caption: Option<String>,
    pub paragraphs: Vec<Vec<SocialEmbedRun>>,
}

// ---- Shared URL helpers -------------------------------------------------------------------------

struct ParsedHttpUrl<'a> {
    host: String,
    segments: Vec<&'a str>,
    query: Option<&'a str>,
}

fn split_http_url(raw: &str) -> Option<ParsedHttpUrl<'_>> {
    let trimmed = raw.trim_matches(|c| c == ' ' || c == '\t');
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
    let before_frag = match path_and_more.split_once('#') {
        Some((b, _)) => b,
        None => path_and_more,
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

fn is_safe_http_url(url: &str) -> bool {
    let trimmed = url.trim();
    let rest = if let Some(r) = strip_ascii_prefix_ignore_case(trimmed, "https://") {
        r
    } else if let Some(r) = strip_ascii_prefix_ignore_case(trimmed, "http://") {
        r
    } else {
        return false;
    };
    !rest.is_empty() && !trimmed.chars().any(char::is_whitespace) && !rest.starts_with('/')
}

fn contains_script_tag_marker(s: &str) -> bool {
    find_ascii_ignore_case(s, "<script").is_some()
        || find_ascii_ignore_case(s, "</script").is_some()
}

// ---- Bluesky ------------------------------------------------------------------------------------

fn is_valid_bluesky_handle(s: &str) -> bool {
    if !(3..=253).contains(&s.len()) || !s.contains('.') {
        return false;
    }
    let labels: Vec<&str> = s.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for (idx, label) in labels.iter().enumerate() {
        if !(1..=63).contains(&label.len())
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
        // TLD label must start with an ASCII letter (rejects raw IPv4 addresses).
        if idx + 1 == labels.len() && !label.as_bytes()[0].is_ascii_alphabetic() {
            return false;
        }
    }
    true
}

fn is_valid_bluesky_did(s: &str) -> bool {
    if let Some(plc_id) = strip_ascii_prefix_ignore_case(s, "did:plc:") {
        return (10..=64).contains(&plc_id.len())
            && plc_id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    }
    if let Some(web_domain) = strip_ascii_prefix_ignore_case(s, "did:web:") {
        return is_valid_bluesky_handle(web_domain);
    }
    false
}

fn is_valid_bluesky_actor(s: &str) -> bool {
    is_valid_bluesky_did(s) || is_valid_bluesky_handle(s)
}

fn is_valid_bluesky_rkey(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
}

fn parse_bluesky_at_uri(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_OPEN_TAG_BYTES
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let rest = strip_ascii_prefix_ignore_case(trimmed, "at://")?;
    if rest.contains(['?', '#', '\\']) {
        return None;
    }
    let segments: Vec<&str> = rest.split('/').collect();
    let [actor, collection, rkey] = segments.as_slice() else {
        return None;
    };
    if !collection.eq_ignore_ascii_case("app.bsky.feed.post")
        || !is_valid_bluesky_actor(actor)
        || !is_valid_bluesky_rkey(rkey)
    {
        return None;
    }
    Some((actor.to_ascii_lowercase(), (*rkey).to_owned()))
}

/// Parses a Bluesky post URL (`https://bsky.app/profile/<handle-or-did>/post/<rkey>` or
/// `https://embed.bsky.app/embed/<actor>/app.bsky.feed.post/<rkey>`).
pub fn parse_bluesky_url(raw: &str) -> Option<SocialEmbedUrl> {
    let url = split_http_url(raw)?;
    let (actor_raw, rkey_raw) = if matches!(url.host.as_str(), "bsky.app" | "www.bsky.app") {
        match url.segments.as_slice() {
            [profile, actor, post, rkey]
                if profile.eq_ignore_ascii_case("profile") && post.eq_ignore_ascii_case("post") =>
            {
                (*actor, *rkey)
            }
            _ => return None,
        }
    } else if url.host == "embed.bsky.app" {
        match url.segments.as_slice() {
            [embed, actor, collection, rkey]
                if embed.eq_ignore_ascii_case("embed")
                    && collection.eq_ignore_ascii_case("app.bsky.feed.post") =>
            {
                (*actor, *rkey)
            }
            _ => return None,
        }
    } else {
        return None;
    };

    if !is_valid_bluesky_actor(actor_raw) || !is_valid_bluesky_rkey(rkey_raw) {
        return None;
    }
    let actor = actor_raw.to_ascii_lowercase();
    let author_handle = (!is_valid_bluesky_did(&actor)).then(|| actor.clone());
    let canonical_url = format!("https://bsky.app/profile/{actor}/post/{rkey_raw}");
    let embed_url = format!("https://embed.bsky.app/embed/{actor}/app.bsky.feed.post/{rkey_raw}");

    Some(SocialEmbedUrl {
        provider: SocialEmbedProvider::Bluesky,
        item_id: format!("{actor}/{rkey_raw}"),
        resource_kind: "post".to_owned(),
        author_handle,
        community: None,
        canonical_url,
        embed_url,
    })
}

/// True when `raw` is a valid Bluesky post URL.
pub fn is_bluesky_url(raw: &str) -> bool {
    parse_bluesky_url(raw).is_some()
}

// ---- Reddit -------------------------------------------------------------------------------------

fn is_valid_reddit_subreddit(s: &str) -> bool {
    (2..=32).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn is_valid_reddit_id(s: &str) -> bool {
    (1..=16).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_valid_reddit_username(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
}

/// Validates a Reddit slug: returns `Some(true)` for a clean ASCII slug that can stay in the
/// canonical URL, `Some(false)` for a valid percent-encoded non-ASCII slug (omitted from the
/// canonical URL), or `None` for invalid/disallowed slugs (such as file extensions containing `.`).
fn classify_reddit_slug(slug: &str) -> Option<bool> {
    if slug.is_empty() || slug.len() > MAX_SLUG_LEN * 3 {
        return None;
    }
    if slug.len() <= MAX_SLUG_LEN
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Some(true);
    }
    let decoded = percent_decode_strict(slug)?;
    if decoded.is_empty()
        || decoded.len() > MAX_SLUG_LEN * 2
        || decoded
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '.' | '/' | '\\' | '<' | '>' | '"' | '\''))
    {
        return None;
    }
    Some(false)
}

/// Parses a Reddit post or comment URL (`reddit.com`, `www.reddit.com`, `old.reddit.com`, or
/// `embed.reddit.com`).
pub fn parse_reddit_url(raw: &str) -> Option<SocialEmbedUrl> {
    let url = split_http_url(raw)?;
    if !matches!(
        url.host.as_str(),
        "reddit.com" | "www.reddit.com" | "old.reddit.com" | "embed.reddit.com"
    ) {
        return None;
    }

    let (sub, post_id, clean_slug, comment_id) = match url.segments.as_slice() {
        [r_seg, sub, comments, post_id]
            if r_seg.eq_ignore_ascii_case("r") && comments.eq_ignore_ascii_case("comments") =>
        {
            (*sub, *post_id, None, None)
        }
        [r_seg, sub, comments, post_id, slug]
            if r_seg.eq_ignore_ascii_case("r") && comments.eq_ignore_ascii_case("comments") =>
        {
            let keep_slug = classify_reddit_slug(slug)?;
            (*sub, *post_id, keep_slug.then_some(*slug), None)
        }
        [r_seg, sub, comments, post_id, slug, comment_id]
            if r_seg.eq_ignore_ascii_case("r") && comments.eq_ignore_ascii_case("comments") =>
        {
            let keep_slug = classify_reddit_slug(slug)?;
            let slug_opt = if slug.eq_ignore_ascii_case("comment") {
                None
            } else {
                keep_slug.then_some(*slug)
            };
            (*sub, *post_id, slug_opt, Some(*comment_id))
        }
        _ => return None,
    };

    if !is_valid_reddit_subreddit(sub) || !is_valid_reddit_id(post_id) {
        return None;
    }
    if let Some(cid) = comment_id
        && !is_valid_reddit_id(cid)
    {
        return None;
    }

    let community = format!("r/{sub}");
    let (resource_kind, item_id, canonical_url, embed_url) = match comment_id {
        Some(cid) => {
            let suffix = match clean_slug {
                Some(slug) => format!("{slug}/{cid}/"),
                None => format!("comment/{cid}/"),
            };
            (
                "comment".to_owned(),
                format!("r/{sub}/comments/{post_id}/comment/{cid}"),
                format!("https://www.reddit.com/r/{sub}/comments/{post_id}/{suffix}"),
                format!("https://embed.reddit.com/r/{sub}/comments/{post_id}/{suffix}"),
            )
        }
        None => {
            let suffix = match clean_slug {
                Some(slug) => format!("{slug}/"),
                None => String::new(),
            };
            (
                "post".to_owned(),
                format!("r/{sub}/comments/{post_id}"),
                format!("https://www.reddit.com/r/{sub}/comments/{post_id}/{suffix}"),
                format!("https://embed.reddit.com/r/{sub}/comments/{post_id}/{suffix}"),
            )
        }
    };

    Some(SocialEmbedUrl {
        provider: SocialEmbedProvider::Reddit,
        item_id,
        resource_kind,
        author_handle: None,
        community: Some(community),
        canonical_url,
        embed_url,
    })
}

/// True when `raw` is a valid Reddit post or comment URL.
pub fn is_reddit_url(raw: &str) -> bool {
    parse_reddit_url(raw).is_some()
}

fn parse_reddit_user_handle(url_or_label: &str) -> Option<String> {
    if let Some(url) = split_http_url(url_or_label)
        && matches!(
            url.host.as_str(),
            "reddit.com" | "www.reddit.com" | "old.reddit.com"
        )
    {
        return match url.segments.as_slice() {
            [seg, user]
                if (seg.eq_ignore_ascii_case("user") || seg.eq_ignore_ascii_case("u"))
                    && is_valid_reddit_username(user) =>
            {
                Some((*user).to_owned())
            }
            _ => None,
        };
    }
    let trimmed = url_or_label.trim();
    if let Some(user) = strip_ascii_prefix_ignore_case(trimmed, "u/")
        .or_else(|| strip_ascii_prefix_ignore_case(trimmed, "/u/"))
        && is_valid_reddit_username(user)
    {
        return Some(user.to_owned());
    }
    None
}

// ---- CodePen ------------------------------------------------------------------------------------

fn is_valid_codepen_user(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
        && !matches!(
            s.to_ascii_lowercase().as_str(),
            "trending"
                | "search"
                | "challenges"
                | "assets"
                | "cdn"
                | "api"
                | "login"
                | "signup"
                | "settings"
                | "about"
                | "docs"
                | "support"
                | "spark"
                | "picks"
                | "popular"
                | "pen"
                | "embed"
        )
}

fn is_valid_codepen_slug(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
}

/// Parses a CodePen pen or embed URL (`https://codepen.io/<user>/pen/<slug>`,
/// `https://codepen.io/<user>/embed/<slug>`, or `https://codepen.io/<user>/embed/preview/<slug>`).
pub fn parse_codepen_url(raw: &str) -> Option<SocialEmbedUrl> {
    let url = split_http_url(raw)?;
    if !matches!(url.host.as_str(), "codepen.io" | "www.codepen.io") {
        return None;
    }
    let (user, slug) = match url.segments.as_slice() {
        [user, kind, slug]
            if kind.eq_ignore_ascii_case("pen") || kind.eq_ignore_ascii_case("embed") =>
        {
            (*user, *slug)
        }
        [user, embed, preview, slug]
            if embed.eq_ignore_ascii_case("embed") && preview.eq_ignore_ascii_case("preview") =>
        {
            (*user, *slug)
        }
        _ => return None,
    };
    if !is_valid_codepen_user(user) || !is_valid_codepen_slug(slug) {
        return None;
    }

    let canonical_url = format!("https://codepen.io/{user}/pen/{slug}");
    let embed_url = format!("https://codepen.io/{user}/embed/{slug}?default-tab=result");

    Some(SocialEmbedUrl {
        provider: SocialEmbedProvider::CodePen,
        item_id: format!("{user}/{slug}"),
        resource_kind: "pen".to_owned(),
        author_handle: Some(user.to_owned()),
        community: None,
        canonical_url,
        embed_url,
    })
}

/// True when `raw` is a valid CodePen pen or embed URL.
pub fn is_codepen_url(raw: &str) -> bool {
    parse_codepen_url(raw).is_some()
}

// ---- Figma --------------------------------------------------------------------------------------

fn is_valid_figma_key(s: &str) -> bool {
    (8..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && s.bytes().any(|b| b.is_ascii_alphanumeric())
}

fn is_valid_figma_slug(slug: &str) -> bool {
    if slug.is_empty() || slug.len() > MAX_SLUG_LEN * 3 || slug == "." || slug == ".." {
        return false;
    }
    let Some(decoded) = percent_decode_strict(slug) else {
        return false;
    };
    !decoded.is_empty()
        && decoded.len() <= MAX_SLUG_LEN * 2
        && !decoded
            .chars()
            .any(|c| matches!(c, '/' | '\\' | '<' | '>' | '"' | '\''))
}

fn parse_figma_node_id(query: Option<&str>) -> Option<String> {
    let raw = query.and_then(|q| find_query_param(q, "node-id"))?;
    let decoded = percent_decode_strict(raw)?;
    if (1..=64).contains(&decoded.len())
        && decoded
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
        && decoded.bytes().any(|b| b.is_ascii_digit())
    {
        Some(decoded)
    } else {
        None
    }
}

fn parse_figma_direct(url: &ParsedHttpUrl<'_>) -> Option<SocialEmbedUrl> {
    let (kind_raw, key_raw) = match url.segments.as_slice() {
        [kind, key] => (*kind, *key),
        [kind, key, slug] => {
            if !is_valid_figma_slug(slug) {
                return None;
            }
            (*kind, *key)
        }
        _ => return None,
    };

    let kind = kind_raw.to_ascii_lowercase();
    if !matches!(kind.as_str(), "file" | "design" | "board" | "proto") {
        return None;
    }
    if !is_valid_figma_key(key_raw) {
        return None;
    }

    let node_id = parse_figma_node_id(url.query);
    let mut canonical_url = format!("https://www.figma.com/{kind}/{key_raw}");
    let mut embed_url = format!("https://embed.figma.com/{kind}/{key_raw}?embed-host=share");
    if let Some(node) = node_id {
        let encoded = percent_encode_url_component(&node);
        canonical_url.push_str(&format!("?node-id={encoded}"));
        embed_url.push_str(&format!("&node-id={encoded}"));
    }

    Some(SocialEmbedUrl {
        provider: SocialEmbedProvider::Figma,
        item_id: format!("{kind}/{key_raw}"),
        resource_kind: kind,
        author_handle: None,
        community: None,
        canonical_url,
        embed_url,
    })
}

/// Parses a Figma file, design, board, or prototype URL (`figma.com`, `www.figma.com`,
/// `embed.figma.com`, or legacy `www.figma.com/embed?embed_host=share&url=...`).
pub fn parse_figma_url(raw: &str) -> Option<SocialEmbedUrl> {
    let url = split_http_url(raw)?;
    if url.host == "embed.figma.com" {
        return parse_figma_direct(&url);
    }
    if !matches!(url.host.as_str(), "figma.com" | "www.figma.com") {
        return None;
    }
    // Legacy embed wrapper `https://www.figma.com/embed?embed_host=share&url=<encoded>`
    if let [seg] = url.segments.as_slice()
        && seg.eq_ignore_ascii_case("embed")
    {
        let encoded_target = url.query.and_then(|q| find_query_param(q, "url"))?;
        let decoded_target = percent_decode_strict(encoded_target)?;
        let inner = split_http_url(&decoded_target)?;
        if !matches!(inner.host.as_str(), "figma.com" | "www.figma.com") {
            return None;
        }
        return parse_figma_direct(&inner);
    }
    parse_figma_direct(&url)
}

/// True when `raw` is a valid Figma embed URL.
pub fn is_figma_url(raw: &str) -> bool {
    parse_figma_url(raw).is_some()
}

// ---- Unified URL dispatch -----------------------------------------------------------------------

/// Parses a URL for any of the four supported social/developer embed providers (Bluesky, Reddit,
/// CodePen, Figma).
pub fn parse_social_embed_url(raw: &str) -> Option<SocialEmbedUrl> {
    parse_bluesky_url(raw)
        .or_else(|| parse_reddit_url(raw))
        .or_else(|| parse_codepen_url(raw))
        .or_else(|| parse_figma_url(raw))
}

/// True when `raw` is a valid Bluesky, Reddit, CodePen, or Figma embed URL.
pub fn is_social_embed_url(raw: &str) -> bool {
    parse_social_embed_url(raw).is_some()
}

// ---- Structure helpers (shared with `structure.rs`) ---------------------------------------------

fn trim_up_to_3_spaces(s: &str) -> &str {
    let mut i = 0usize;
    while i < 3 && s.as_bytes().get(i) == Some(&b' ') {
        i += 1;
    }
    &s[i..]
}

fn has_class_token(attrs: &[(String, String)], token: &str) -> bool {
    attr_value(attrs, "class").is_some_and(|cls| {
        cls.split_ascii_whitespace()
            .any(|tok| tok.eq_ignore_ascii_case(token))
    })
}

/// True when `line` begins with an official Bluesky embed `<blockquote class="bluesky-embed">`.
pub fn is_bluesky_embed_blockquote_open(line: &str) -> bool {
    let trimmed = trim_up_to_3_spaces(line);
    parse_opening_tag(trimmed, "blockquote")
        .is_some_and(|(attrs, _)| has_class_token(&attrs, "bluesky-embed"))
}

/// True when `line` begins with an official Reddit embed `<blockquote class="reddit-embed-bq">`.
pub fn is_reddit_embed_blockquote_open(line: &str) -> bool {
    let trimmed = trim_up_to_3_spaces(line);
    parse_opening_tag(trimmed, "blockquote")
        .is_some_and(|(attrs, _)| has_class_token(&attrs, "reddit-embed-bq"))
}

fn is_companion_script_line(line: &str, allowed_srcs: &[&str]) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_OPEN_TAG_BYTES {
        return false;
    }
    let Some((attrs, after_open)) = parse_opening_tag(trimmed, "script") else {
        return false;
    };
    if attrs
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("src"))
        .count()
        != 1
    {
        return false;
    }
    let Some(src) = attr_value(&attrs, "src") else {
        return false;
    };
    let lower = decode_html_entities(src.trim()).trim().to_ascii_lowercase();
    if !allowed_srcs.contains(&lower.as_str()) {
        return false;
    }
    let rest = after_open.trim_start();
    let Some(after_close) = strip_ascii_prefix_ignore_case(rest, "</script") else {
        return false;
    };
    let after_close = after_close.trim_start();
    let Some(tail) = after_close.strip_prefix('>') else {
        return false;
    };
    tail.trim().is_empty()
}

/// True when `line` is solely Bluesky's official embed `<script>` tag
/// (`https://embed.bsky.app/static/embed.js`) with an empty body.
pub fn is_bluesky_embed_script_line(line: &str) -> bool {
    is_companion_script_line(
        line,
        &[
            "https://embed.bsky.app/static/embed.js",
            "http://embed.bsky.app/static/embed.js",
            "//embed.bsky.app/static/embed.js",
        ],
    )
}

/// True when `line` is solely Reddit's official embed `<script>` tag
/// (`https://embed.reddit.com/widgets.js`) with an empty body.
pub fn is_reddit_embed_script_line(line: &str) -> bool {
    is_companion_script_line(
        line,
        &[
            "https://embed.reddit.com/widgets.js",
            "http://embed.reddit.com/widgets.js",
            "//embed.reddit.com/widgets.js",
        ],
    )
}

/// Returns the trimmed text following the first `</blockquote>` on `line`, if any.
pub(crate) fn trailing_after_blockquote_close(line: &str) -> Option<&str> {
    let (_, close_end) = find_closing_tag(line, "blockquote")?;
    Some(line[close_end..].trim())
}

// ---- Top-level embed parsers --------------------------------------------------------------------

/// Parses an embedded Bluesky, Reddit, CodePen, or Figma item from any supported syntax:
/// 1. Official HTML snippets (`<blockquote class="bluesky-embed">`,
///    `<blockquote class="reddit-embed-bq">`, or `<iframe>`)
/// 2. Obsidian-compatible `![](url)` / `![[url|Caption]]`
pub fn parse_social_embed(input: &str) -> Option<SocialEmbed> {
    parse_social_embed_html(input).or_else(|| parse_social_embed_markdown_image(input))
}

/// Parses an Obsidian-compatible standalone Bluesky, Reddit, CodePen, or Figma Markdown or wiki
/// embed.
pub fn parse_social_embed_markdown_image(input: &str) -> Option<SocialEmbed> {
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
        let parsed = parse_social_embed_url(raw_url)?;
        let caption = clean_embed_caption(raw_display);
        return Some(SocialEmbed {
            provider: parsed.provider,
            source_kind: SocialEmbedSourceKind::MarkdownImage,
            item_id: parsed.item_id,
            resource_kind: parsed.resource_kind,
            url: parsed.canonical_url,
            embed_url: parsed.embed_url,
            title: None,
            author_name: None,
            author_handle: parsed.author_handle,
            community: parsed.community,
            date_label: None,
            lang: None,
            dir: None,
            caption,
            paragraphs: Vec::new(),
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
    let parsed = parse_social_embed_url(raw_url)?;
    let caption = clean_embed_caption(alt);

    Some(SocialEmbed {
        provider: parsed.provider,
        source_kind: SocialEmbedSourceKind::MarkdownImage,
        item_id: parsed.item_id,
        resource_kind: parsed.resource_kind,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        title: None,
        author_name: None,
        author_handle: parsed.author_handle,
        community: parsed.community,
        date_label: None,
        lang: None,
        dir: None,
        caption,
        paragraphs: Vec::new(),
    })
}

/// Parses an official Bluesky `<blockquote>`, Reddit `<blockquote>`, or CodePen/Figma/Bluesky/Reddit
/// `<iframe>` HTML embed snippet without executing HTML or scripts.
pub fn parse_social_embed_html(input: &str) -> Option<SocialEmbed> {
    parse_bluesky_blockquote_html(input)
        .or_else(|| parse_reddit_blockquote_html(input))
        .or_else(|| parse_social_embed_iframe_html(input))
}

fn parse_bluesky_blockquote_html(input: &str) -> Option<SocialEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_BLOCKQUOTE_EMBED_BYTES {
        return None;
    }
    let (bq_attrs, after_open) = parse_opening_tag(trimmed, "blockquote")?;
    if !has_class_token(&bq_attrs, "bluesky-embed") {
        return None;
    }
    if bq_attrs.iter().any(|(_, v)| contains_script_tag_marker(v)) {
        return None;
    }
    let (close_start, close_end) = find_closing_tag(after_open, "blockquote")?;
    let inner = &after_open[..close_start];
    let trailing = after_open[close_end..].trim();
    if !trailing.is_empty() && !is_bluesky_embed_script_line(trailing) {
        return None;
    }

    let at_uri = match attr_value(&bq_attrs, "data-bluesky-uri") {
        Some(raw) => Some(parse_bluesky_at_uri(&raw)?),
        None => None,
    };

    let (paragraphs, tail_html, lang, dir) = extract_paragraphs_and_tail(inner, &bq_attrs);

    // Prefer a Bluesky post link in the attribution tail; fall back to any anchor inside `inner`.
    let tail_links = collect_anchor_links(tail_html.as_str());
    let mut matched_link: Option<(SocialEmbedUrl, String, usize)> = None;
    for link in tail_links.iter().rev() {
        if let Some(parsed) = parse_bluesky_url(&link.href) {
            matched_link = Some((parsed, link.label.clone(), link.start));
            break;
        }
    }

    let (link_url, date_label, attribution_prefix) =
        if let Some((parsed, label, start)) = matched_link {
            (
                Some(parsed),
                clean_date_label(&label),
                strip_tags_and_decode(&tail_html[..start]),
            )
        } else {
            let all_links = collect_anchor_links(inner);
            let mut fallback = None;
            for link in all_links.iter().rev() {
                if let Some(parsed) = parse_bluesky_url(&link.href) {
                    fallback = Some((parsed, clean_date_label(&link.label)));
                    break;
                }
            }
            let prefix = strip_tags_and_decode(&tail_html);
            match fallback {
                Some((parsed, date)) => (Some(parsed), date, prefix),
                None => (None, None, prefix),
            }
        };

    let (item_id, canonical_url, embed_url, url_handle) = match (at_uri, link_url) {
        (Some((uri_actor, uri_rkey)), Some(link)) => {
            // Ensure the anchor post rkey matches `data-bluesky-uri` to prevent spoofing.
            let link_rkey = link.item_id.rsplit_once('/').map(|(_, r)| r)?;
            if link_rkey != uri_rkey {
                return None;
            }
            let embed =
                format!("https://embed.bsky.app/embed/{uri_actor}/app.bsky.feed.post/{uri_rkey}");
            (
                link.item_id,
                link.canonical_url,
                embed,
                link.author_handle
                    .or_else(|| (!is_valid_bluesky_did(&uri_actor)).then_some(uri_actor)),
            )
        }
        (Some((uri_actor, uri_rkey)), None) => {
            let canonical = format!("https://bsky.app/profile/{uri_actor}/post/{uri_rkey}");
            let embed =
                format!("https://embed.bsky.app/embed/{uri_actor}/app.bsky.feed.post/{uri_rkey}");
            let handle = (!is_valid_bluesky_did(&uri_actor)).then(|| uri_actor.clone());
            (format!("{uri_actor}/{uri_rkey}"), canonical, embed, handle)
        }
        (None, Some(link)) => (
            link.item_id,
            link.canonical_url,
            link.embed_url,
            link.author_handle,
        ),
        (None, None) => return None,
    };

    let (author_name, parsed_handle) = parse_bluesky_attribution(&attribution_prefix);
    let author_handle = parsed_handle.or(url_handle);

    Some(SocialEmbed {
        provider: SocialEmbedProvider::Bluesky,
        source_kind: SocialEmbedSourceKind::Html,
        item_id,
        resource_kind: "post".to_owned(),
        url: canonical_url,
        embed_url,
        title: None,
        author_name,
        author_handle,
        community: None,
        date_label,
        lang,
        dir,
        caption: None,
        paragraphs,
    })
}

fn parse_reddit_blockquote_html(input: &str) -> Option<SocialEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_BLOCKQUOTE_EMBED_BYTES {
        return None;
    }
    let (bq_attrs, after_open) = parse_opening_tag(trimmed, "blockquote")?;
    if !has_class_token(&bq_attrs, "reddit-embed-bq") {
        return None;
    }
    if bq_attrs.iter().any(|(_, v)| contains_script_tag_marker(v)) {
        return None;
    }
    let (close_start, close_end) = find_closing_tag(after_open, "blockquote")?;
    let inner = &after_open[..close_start];
    let trailing = after_open[close_end..].trim();
    if !trailing.is_empty() && !is_reddit_embed_script_line(trailing) {
        return None;
    }

    let (paragraphs, _tail_html, lang, dir) = extract_paragraphs_and_tail(inner, &bq_attrs);
    let links = collect_anchor_links(inner);

    let mut primary: Option<(SocialEmbedUrl, String)> = None;
    let mut discussion_title: Option<String> = None;
    let mut author_handle: Option<String> = None;

    for link in &links {
        if let Some(parsed) = parse_reddit_url(&link.href) {
            let label = collapse_whitespace(&link.label);
            if primary.is_none() {
                primary = Some((parsed, label));
            } else if discussion_title.is_none()
                && !label.is_empty()
                && parse_reddit_url(&label).is_none()
            {
                discussion_title = Some(label);
            }
            continue;
        }
        if author_handle.is_none() {
            author_handle = parse_reddit_user_handle(&link.href)
                .or_else(|| parse_reddit_user_handle(&link.label));
        }
    }

    let (parsed, primary_label) = primary?;
    let title = if !primary_label.is_empty()
        && parse_reddit_url(&primary_label).is_none()
        && !(parsed.resource_kind == "comment" && primary_label.eq_ignore_ascii_case("comment"))
    {
        Some(primary_label)
    } else {
        discussion_title
    };

    Some(SocialEmbed {
        provider: SocialEmbedProvider::Reddit,
        source_kind: SocialEmbedSourceKind::Html,
        item_id: parsed.item_id,
        resource_kind: parsed.resource_kind,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        title,
        author_name: None,
        author_handle,
        community: parsed.community,
        date_label: None,
        lang,
        dir,
        caption: None,
        paragraphs,
    })
}

fn is_generic_iframe_title(title: &str) -> bool {
    matches!(
        title.trim().to_ascii_lowercase().as_str(),
        "codepen" | "codepen embed" | "figma" | "figma embed" | "bluesky" | "reddit" | "iframe"
    )
}

fn parse_social_embed_iframe_html(input: &str) -> Option<SocialEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_IFRAME_EMBED_BYTES {
        return None;
    }
    let (attrs, after_open) = parse_opening_tag(trimmed, "iframe")?;
    // Reject duplicate or missing `src` attributes to prevent parser-differential smuggling.
    if attrs
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("src"))
        .count()
        != 1
    {
        return None;
    }
    if attrs.iter().any(|(_, v)| contains_script_tag_marker(v)) {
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
    let parsed = parse_social_embed_url(&normalized_src)?;

    let caption = attr_value(&attrs, "title").and_then(|raw_title| {
        let cleaned = raw_title.trim();
        if cleaned.is_empty() || is_generic_iframe_title(cleaned) {
            None
        } else {
            Some(cleaned.to_owned())
        }
    });

    Some(SocialEmbed {
        provider: parsed.provider,
        source_kind: SocialEmbedSourceKind::Html,
        item_id: parsed.item_id,
        resource_kind: parsed.resource_kind,
        url: parsed.canonical_url,
        embed_url: parsed.embed_url,
        title: None,
        author_name: None,
        author_handle: parsed.author_handle,
        community: parsed.community,
        date_label: None,
        lang: None,
        dir: None,
        caption,
        paragraphs: Vec::new(),
    })
}

// ---- Blockquote body, attribution & inline HTML scanner -----------------------------------------

fn extract_paragraphs_and_tail(
    inner: &str,
    bq_attrs: &[(String, String)],
) -> (
    Vec<Vec<SocialEmbedRun>>,
    String,
    Option<String>,
    Option<String>,
) {
    let mut lang = attr_value(bq_attrs, "data-lang")
        .or_else(|| attr_value(bq_attrs, "lang"))
        .and_then(|v| sanitize_lang(&v));
    let mut dir = attr_value(bq_attrs, "dir").and_then(|v| sanitize_dir(&v));
    let mut paragraphs: Vec<Vec<SocialEmbedRun>> = Vec::new();
    let mut tail_html = String::new();
    let mut cursor = 0usize;

    while cursor < inner.len() {
        if let Some((p_start, p_attrs, p_body_start)) = find_next_opening_tag(inner, cursor, "p") {
            tail_html.push_str(&inner[cursor..p_start]);
            if lang.is_none() {
                lang = attr_value(&p_attrs, "lang").and_then(|v| sanitize_lang(&v));
            }
            if dir.is_none() {
                dir = attr_value(&p_attrs, "dir").and_then(|v| sanitize_dir(&v));
            }
            let (p_close_rel, p_close_end_rel) = find_closing_tag(&inner[p_body_start..], "p")
                .unwrap_or((inner.len() - p_body_start, inner.len() - p_body_start));
            let p_body = &inner[p_body_start..p_body_start + p_close_rel];
            push_paragraph_chunks(p_body, &mut paragraphs);
            cursor = p_body_start + p_close_end_rel;
        } else {
            tail_html.push_str(&inner[cursor..]);
            break;
        }
    }

    (paragraphs, tail_html, lang, dir)
}

fn sanitize_lang(raw: &str) -> Option<String> {
    let t = raw.trim();
    if !t.is_empty()
        && t.len() <= 16
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        Some(t.to_owned())
    } else {
        None
    }
}

fn sanitize_dir(raw: &str) -> Option<String> {
    let low = raw.trim().to_ascii_lowercase();
    matches!(low.as_str(), "ltr" | "rtl" | "auto").then_some(low)
}

fn clean_date_label(label: &str) -> Option<String> {
    let t = collapse_whitespace(label);
    if t.is_empty() || parse_social_embed_url(&t).is_some() {
        None
    } else {
        Some(t)
    }
}

fn collapse_whitespace(raw: &str) -> String {
    let mut out = String::new();
    for word in raw.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// Parses `"— Łukasz Żółć (@lukasz.bsky.social)"` into
/// `(Some("Łukasz Żółć"), Some("lukasz.bsky.social"))`.
fn parse_bluesky_attribution(raw: &str) -> (Option<String>, Option<String>) {
    let mut s = raw.trim();
    while let Some(rest) = s
        .strip_prefix('\u{2014}')
        .or_else(|| s.strip_prefix('\u{2013}'))
        .or_else(|| s.strip_prefix("--"))
        .or_else(|| s.strip_prefix('-'))
    {
        s = rest.trim_start();
    }
    if s.is_empty() {
        return (None, None);
    }

    if let Some(open) = s.rfind("(@") {
        let after = &s[open + 2..];
        if let Some(close) = after.find(')') {
            let candidate = after[..close].trim();
            if is_valid_bluesky_handle(candidate) {
                let name_part = s[..open].trim();
                let name = (!name_part.is_empty()).then(|| collapse_whitespace(name_part));
                return (name, Some(candidate.to_ascii_lowercase()));
            }
        }
    }

    if let Some(stripped) = s.strip_prefix('@')
        && is_valid_bluesky_handle(stripped)
    {
        return (None, Some(stripped.to_ascii_lowercase()));
    }

    let cleaned = collapse_whitespace(s);
    if cleaned.is_empty() {
        (None, None)
    } else {
        (Some(cleaned), None)
    }
}

fn push_paragraph_chunks(p_body: &str, out: &mut Vec<Vec<SocialEmbedRun>>) {
    let normalized = p_body.replace("\r\n", "\n").replace('\r', "\n");
    let mut current = String::new();
    let mut chunks: Vec<String> = Vec::new();
    for line in normalized.split('\n') {
        if line.trim().is_empty() {
            if !current.trim().is_empty() {
                chunks.push(std::mem::take(&mut current));
            }
        } else {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(line);
        }
    }
    if !current.trim().is_empty() {
        chunks.push(current);
    }

    for chunk in chunks {
        let runs = tokenize_inline_html(&chunk);
        if !runs.is_empty() {
            out.push(runs);
        }
    }
}

fn tokenize_inline_html(html: &str) -> Vec<SocialEmbedRun> {
    let mut runs: Vec<SocialEmbedRun> = Vec::new();
    let mut i = 0usize;
    let bytes = html.as_bytes();
    let mut text_start = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if i > text_start {
            push_decoded_text_with_autolinks(&html[text_start..i], &mut runs);
        }

        if let Some(end_rel) = match_br_tag(&html[i..]) {
            push_break(&mut runs);
            i += end_rel;
            text_start = i;
            continue;
        }

        // Skip `<script>` / `<style>` elements and their entire body.
        if let Some(skipped) = skip_element_with_body(&html[i..], "script")
            .or_else(|| skip_element_with_body(&html[i..], "style"))
        {
            i += skipped;
            text_start = i;
            continue;
        }

        if let Some((attrs, after_open)) = parse_opening_tag(&html[i..], "a") {
            let consumed_open = html.len() - i - after_open.len();
            if let Some((close_start, close_end)) = find_closing_tag(after_open, "a") {
                let raw_label = strip_tags_and_decode(&after_open[..close_start]);
                let href = attr_value(&attrs, "href")
                    .map(|v| decode_html_entities(v.trim()))
                    .unwrap_or_default();
                let label = if raw_label.trim().is_empty() {
                    href.clone()
                } else {
                    raw_label
                };
                if is_safe_http_url(&href) && !label.is_empty() {
                    runs.push(SocialEmbedRun::Link { label, href });
                } else if !label.is_empty() {
                    push_text(&mut runs, &label);
                }
                i += consumed_open + close_end;
                text_start = i;
                continue;
            }
        }

        if let Some(tag_len) = match_any_tag(&html[i..]) {
            i += tag_len;
            text_start = i;
            continue;
        }

        text_start = i;
        i += 1;
    }

    if text_start < html.len() {
        push_decoded_text_with_autolinks(&html[text_start..], &mut runs);
    }

    trim_runs(runs)
}

fn push_decoded_text_with_autolinks(raw: &str, runs: &mut Vec<SocialEmbedRun>) {
    let decoded = decode_html_entities(raw);
    for (line_idx, line) in decoded.split('\n').enumerate() {
        if line_idx > 0 {
            push_break(runs);
        }
        push_line_with_autolinks(line, runs);
    }
}

fn push_line_with_autolinks(line: &str, runs: &mut Vec<SocialEmbedRun>) {
    let mut cursor = 0usize;
    while cursor < line.len() {
        let rest = &line[cursor..];
        let next_https = find_ascii_ignore_case(rest, "https://");
        let next_http = find_ascii_ignore_case(rest, "http://");
        let next = match (next_https, next_http) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let Some(rel) = next else {
            push_text(runs, rest);
            break;
        };
        let url_start = cursor + rel;
        if url_start > cursor {
            let prev = line[..url_start].chars().next_back();
            if prev.is_some_and(char::is_alphanumeric) {
                let advance = url_start + 4;
                push_text(runs, &line[cursor..advance]);
                cursor = advance;
                continue;
            }
            push_text(runs, &line[cursor..url_start]);
        }

        let after_start = &line[url_start..];
        let raw_end = after_start
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\''))
            .unwrap_or(after_start.len());
        let candidate = &after_start[..raw_end];
        let (clean, trailing_len) = strip_trailing_url_punct(candidate);
        if is_safe_http_url(clean) && clean.len() > "https://".len() {
            runs.push(SocialEmbedRun::Link {
                label: clean.to_owned(),
                href: clean.to_owned(),
            });
            if trailing_len > 0 {
                push_text(runs, &candidate[candidate.len() - trailing_len..]);
            }
        } else {
            push_text(runs, candidate);
        }
        cursor = url_start + raw_end;
    }
}

fn strip_trailing_url_punct(url: &str) -> (&str, usize) {
    let mut clean = url;
    while let Some(last) = clean.chars().next_back() {
        let drop = match last {
            '.' | ',' | ';' | ':' | '!' | '?' => true,
            ')' => {
                let opens = clean.bytes().filter(|&b| b == b'(').count();
                let closes = clean.bytes().filter(|&b| b == b')').count();
                closes > opens
            }
            ']' => {
                let opens = clean.bytes().filter(|&b| b == b'[').count();
                let closes = clean.bytes().filter(|&b| b == b']').count();
                closes > opens
            }
            _ => false,
        };
        if drop {
            clean = &clean[..clean.len() - last.len_utf8()];
        } else {
            break;
        }
    }
    (clean, url.len() - clean.len())
}

fn push_text(runs: &mut Vec<SocialEmbedRun>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(SocialEmbedRun::Text(prev)) = runs.last_mut() {
        prev.push_str(text);
    } else {
        runs.push(SocialEmbedRun::Text(text.to_owned()));
    }
}

fn push_break(runs: &mut Vec<SocialEmbedRun>) {
    if !runs.is_empty() && !matches!(runs.last(), Some(SocialEmbedRun::Break)) {
        runs.push(SocialEmbedRun::Break);
    }
}

fn trim_runs(mut runs: Vec<SocialEmbedRun>) -> Vec<SocialEmbedRun> {
    while matches!(runs.first(), Some(SocialEmbedRun::Break)) {
        runs.remove(0);
    }
    while matches!(runs.last(), Some(SocialEmbedRun::Break)) {
        runs.pop();
    }
    if let Some(SocialEmbedRun::Text(first)) = runs.first_mut() {
        let trimmed = first.trim_start().to_owned();
        *first = trimmed;
        if first.is_empty() {
            runs.remove(0);
        }
    }
    if let Some(SocialEmbedRun::Text(last)) = runs.last_mut() {
        let trimmed = last.trim_end().to_owned();
        *last = trimmed;
        if last.is_empty() {
            runs.pop();
        }
    }
    runs
}

struct AnchorHit {
    start: usize,
    href: String,
    label: String,
}

fn collect_anchor_links(html: &str) -> Vec<AnchorHit> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while cursor < html.len() {
        let Some(rel) = html[cursor..].find('<') else {
            break;
        };
        let pos = cursor + rel;
        if let Some(skipped) = skip_element_with_body(&html[pos..], "script")
            .or_else(|| skip_element_with_body(&html[pos..], "style"))
        {
            cursor = pos + skipped;
            continue;
        }
        if let Some((attrs, after_open)) = parse_opening_tag(&html[pos..], "a") {
            let body_start = html.len() - after_open.len();
            let Some((close_rel, close_end_rel)) = find_closing_tag(&html[body_start..], "a")
            else {
                cursor = body_start;
                continue;
            };
            let href = attr_value(&attrs, "href")
                .map(|v| decode_html_entities(v.trim()))
                .unwrap_or_default();
            let label = strip_tags_and_decode(&html[body_start..body_start + close_rel]);
            out.push(AnchorHit {
                start: pos,
                href,
                label,
            });
            cursor = body_start + close_end_rel;
            continue;
        }
        cursor = pos + 1;
    }
    out
}

fn skip_element_with_body(s: &str, tag_name: &str) -> Option<usize> {
    let (_, after_open) = parse_opening_tag(s, tag_name)?;
    let consumed_open = s.len() - after_open.len();
    if let Some((_, close_end)) = find_closing_tag(after_open, tag_name) {
        Some(consumed_open + close_end)
    } else {
        Some(s.len())
    }
}

fn strip_tags_and_decode(html: &str) -> String {
    let mut raw = String::with_capacity(html.len());
    let mut i = 0usize;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(skipped) = skip_element_with_body(&html[i..], "script")
                .or_else(|| skip_element_with_body(&html[i..], "style"))
            {
                i += skipped;
                continue;
            }
            if let Some(tag_len) = match_any_tag(&html[i..]) {
                i += tag_len;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap();
        raw.push(ch);
        i += ch.len_utf8();
    }
    decode_html_entities(&raw)
}

type HtmlAttrs = Vec<(String, String)>;
type OpeningTagMatch = (usize, HtmlAttrs, usize);

fn find_next_opening_tag(html: &str, from: usize, tag_name: &str) -> Option<OpeningTagMatch> {
    let mut cursor = from;
    while let Some(rel) = html[cursor..].find('<') {
        let pos = cursor + rel;
        if let Some(skipped) = skip_element_with_body(&html[pos..], "script")
            .or_else(|| skip_element_with_body(&html[pos..], "style"))
        {
            cursor = pos + skipped;
            continue;
        }
        if let Some((attrs, after)) = parse_opening_tag(&html[pos..], tag_name) {
            let body_start = html.len() - after.len();
            return Some((pos, attrs, body_start));
        }
        cursor = pos + 1;
    }
    None
}

fn match_br_tag(s: &str) -> Option<usize> {
    let rest = strip_ascii_prefix_ignore_case(s, "<br")?;
    let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
    trimmed
        .strip_prefix("/>")
        .or_else(|| trimmed.strip_prefix('>'))
        .map(|after| s.len() - after.len())
}

fn match_any_tag(s: &str) -> Option<usize> {
    if let Some(rest) = s.strip_prefix("<!--") {
        let end = rest.find("-->")?;
        return Some(4 + end + 3);
    }
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'<') {
        return None;
    }
    let mut i = 1usize;
    if bytes.get(i) == Some(&b'/') {
        i += 1;
    }
    if !bytes.get(i).is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let limit = bytes.len().min(MAX_OPEN_TAG_BYTES);
    let mut quote: Option<u8> = None;
    while i < limit {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn find_ascii_ignore_case(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    for i in 0..=hb.len() - nb.len() {
        if hb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
            return Some(i);
        }
    }
    None
}
