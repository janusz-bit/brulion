//! Embedded X (formerly Twitter) post parsing (`docs/SYNTAX.md` §11 "Embedded X posts").
//!
//! Pure, linear-time, `#![forbid(unsafe_code)]` parsing for:
//! 1. Official X / Twitter HTML embed snippets:
//!    `<blockquote class="twitter-tweet" ...>...</blockquote>`
//!    optionally followed by `<script async src="https://platform.x.com/widgets.js" ...></script>`
//!    (or `platform.twitter.com/widgets.js`).
//! 2. Obsidian-compatible Markdown embed syntax:
//!    `![](https://x.com/<user>/status/<id>)`, `![caption](https://twitter.com/<user>/status/<id>)`,
//!    and `![[https://x.com/<user>/status/<id>]]`.
//!
//! Nothing here executes scripts or touches the network: HTML is strictly tokenized and decoded
//! into typed runs ([`XEmbedRun`]) with URL scheme allowlisting (`http://` and `https://` only).

use crate::inlines::parse_embed_size;

/// Maximum byte length of an opening `<blockquote ...>` tag we scan.
const MAX_OPEN_TAG_BYTES: usize = 4096;
/// Maximum byte length of a single X embed snippet we parse.
const MAX_EMBED_BYTES: usize = 65_536;

/// How an X post embed was written in the Markdown source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XEmbedSourceKind {
    /// Official `<blockquote class="twitter-tweet">` HTML snippet (with optional `widgets.js`).
    Html,
    /// Obsidian-style `![](https://x.com/.../status/...)` or `![[https://x.com/.../status/...]]`.
    MarkdownImage,
}

/// One inline piece inside a paragraph of a parsed X post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XEmbedRun {
    /// Plain decoded text (never raw HTML).
    Text(String),
    /// Safe external `http://` or `https://` hyperlink.
    Link { label: String, href: String },
    /// Explicit line break (`<br>` or single newline inside a paragraph).
    Break,
}

/// Validated X / Twitter status URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XPostUrl {
    /// Numeric tweet / post status ID (ASCII digits only).
    pub status_id: String,
    /// Optional author handle without leading `@` (absent for `/i/status/<id>`).
    pub handle: Option<String>,
    /// Canonical clean `https://x.com/...` URL (tracking query parameters stripped).
    pub canonical_url: String,
}

/// Structured, offline-ready data extracted from an embedded X post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XPostEmbed {
    pub source_kind: XEmbedSourceKind,
    pub status_id: String,
    pub url: String,
    pub author_name: Option<String>,
    pub author_handle: Option<String>,
    pub date_label: Option<String>,
    pub lang: Option<String>,
    pub dir: Option<String>,
    pub caption: Option<String>,
    pub theme_hint: Option<String>,
    pub hide_thread: bool,
    pub hide_cards: bool,
    pub paragraphs: Vec<Vec<XEmbedRun>>,
}

// ---- URL parsing --------------------------------------------------------------------------------

/// Parses an official X / Twitter status URL (`x.com` or `twitter.com`, including `www.` and
/// `mobile.` subdomains).
///
/// Accepts:
/// - `https://x.com/<handle>/status/<id>[/...][?query][#frag]`
/// - `https://twitter.com/<handle>/statuses/<id>`
/// - `https://x.com/i/status/<id>`
/// - `https://x.com/i/web/status/<id>`
pub fn parse_x_post_url(raw: &str) -> Option<XPostUrl> {
    let trimmed = raw.trim();
    let rest = strip_ascii_prefix_ignore_case(trimmed, "https://")
        .or_else(|| strip_ascii_prefix_ignore_case(trimmed, "http://"))?;

    let slash = rest.find('/')?;
    let authority = &rest[..slash];
    // Reject credentials (`user@host`) or unexpected characters in authority.
    if authority.contains('@') || authority.contains(':') {
        return None;
    }
    let host = authority.to_ascii_lowercase();
    if !matches!(
        host.as_str(),
        "x.com"
            | "www.x.com"
            | "mobile.x.com"
            | "twitter.com"
            | "www.twitter.com"
            | "mobile.twitter.com"
            | "m.twitter.com"
            | "fxtwitter.com"
            | "vxtwitter.com"
            | "fixupx.com"
    ) {
        return None;
    }

    let path_and_more = &rest[slash + 1..];
    let path_end = path_and_more
        .find(['?', '#'])
        .unwrap_or(path_and_more.len());
    let path = path_and_more[..path_end].trim_end_matches('/');
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

    let (handle, id_raw, tail_start) = match segments.as_slice() {
        [user, kind, id, ..]
            if (kind.eq_ignore_ascii_case("status") || kind.eq_ignore_ascii_case("statuses"))
                && !user.eq_ignore_ascii_case("i") =>
        {
            if !is_valid_x_handle(user) {
                return None;
            }
            (Some((*user).to_owned()), *id, 3usize)
        }
        [i_seg, kind, id, ..]
            if i_seg.eq_ignore_ascii_case("i")
                && (kind.eq_ignore_ascii_case("status")
                    || kind.eq_ignore_ascii_case("statuses")) =>
        {
            (None, *id, 3usize)
        }
        [i_seg, web_seg, kind, id, ..]
            if i_seg.eq_ignore_ascii_case("i")
                && web_seg.eq_ignore_ascii_case("web")
                && (kind.eq_ignore_ascii_case("status")
                    || kind.eq_ignore_ascii_case("statuses")) =>
        {
            (None, *id, 4usize)
        }
        _ => return None,
    };

    // Only allow benign post-subpaths (empty, `/photo/1`, `/video/1`, `/analytics`, `/quotes`, etc.)
    // Reject file extensions on the status id itself.
    if !is_valid_status_id(id_raw) {
        return None;
    }
    if let Some(next_seg) = segments.get(tail_start)
        && !matches!(
            next_seg.to_ascii_lowercase().as_str(),
            "photo" | "video" | "history" | "analytics" | "quotes" | "retweets" | "likes"
        )
    {
        return None;
    }

    let canonical_url = match &handle {
        Some(h) => format!("https://x.com/{h}/status/{id_raw}"),
        None => format!("https://x.com/i/status/{id_raw}"),
    };

    Some(XPostUrl {
        status_id: id_raw.to_owned(),
        handle,
        canonical_url,
    })
}

/// True when `raw` is a valid X / Twitter post status URL.
pub fn is_x_post_url(raw: &str) -> bool {
    parse_x_post_url(raw).is_some()
}

fn is_valid_status_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 25 && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_valid_x_handle(s: &str) -> bool {
    !s.is_empty() && s.len() <= 32 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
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

// ---- Structure helpers (shared with `structure.rs`) ---------------------------------------------

/// True when `line` begins with an X embed opening `<blockquote ...>` tag carrying class
/// `twitter-tweet` or `twitter-video`.
pub fn is_x_embed_blockquote_open(line: &str) -> bool {
    let trimmed = trim_up_to_3_spaces(line);
    parse_opening_tag(trimmed, "blockquote").is_some_and(|(attrs, _)| has_x_embed_class(&attrs))
}

/// True when `line` is solely X's official widgets `<script>` tag
/// (`https://platform.x.com/widgets.js` or `https://platform.twitter.com/widgets.js`) with an
/// empty body.
pub fn is_x_widgets_script_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_OPEN_TAG_BYTES {
        return false;
    }
    let Some((attrs, after_open)) = parse_opening_tag(trimmed, "script") else {
        return false;
    };
    let Some(src) = attr_value(&attrs, "src") else {
        return false;
    };
    if !is_x_widgets_script_src(&src) {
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

fn is_x_widgets_script_src(raw: &str) -> bool {
    let decoded = decode_html_entities(raw.trim());
    let lower = decoded.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "https://platform.x.com/widgets.js"
            | "http://platform.x.com/widgets.js"
            | "//platform.x.com/widgets.js"
            | "https://platform.twitter.com/widgets.js"
            | "http://platform.twitter.com/widgets.js"
            | "//platform.twitter.com/widgets.js"
    )
}

fn has_x_embed_class(attrs: &[(String, String)]) -> bool {
    attr_value(attrs, "class").is_some_and(|cls| {
        cls.split_ascii_whitespace().any(|tok| {
            tok.eq_ignore_ascii_case("twitter-tweet") || tok.eq_ignore_ascii_case("twitter-video")
        })
    })
}

/// True when `line` contains a closing `</blockquote>` tag (case-insensitive).
pub(crate) fn contains_blockquote_close(line: &str) -> bool {
    find_closing_tag(line, "blockquote").is_some()
}

// ---- Top-level embed parser ---------------------------------------------------------------------

/// Parses either an official X HTML embed snippet or an Obsidian-style X post Markdown embed.
pub fn parse_x_embed(input: &str) -> Option<XPostEmbed> {
    parse_x_embed_html(input).or_else(|| parse_x_embed_markdown_image(input))
}

/// Parses an Obsidian-style standalone X post embed:
/// - `![](https://x.com/user/status/123)`
/// - `![caption](https://x.com/user/status/123)`
/// - `![](<https://x.com/user/status/123>)`
/// - `![[https://x.com/user/status/123]]`
/// - `![[https://x.com/user/status/123|caption]]`
pub fn parse_x_embed_markdown_image(input: &str) -> Option<XPostEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.len() > MAX_OPEN_TAG_BYTES {
        return None;
    }

    // 1. Wiki-embed `![[https://x.com/.../status/...(|caption)]]`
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
        let parsed = parse_x_post_url(raw_url)?;
        let caption = clean_embed_caption(raw_display);
        return Some(XPostEmbed {
            source_kind: XEmbedSourceKind::MarkdownImage,
            status_id: parsed.status_id,
            url: parsed.canonical_url,
            author_name: None,
            author_handle: parsed.handle,
            date_label: None,
            lang: None,
            dir: None,
            caption,
            theme_hint: None,
            hide_thread: false,
            hide_cards: false,
            paragraphs: Vec::new(),
        });
    }

    // 2. Markdown image `![alt](url)` or `![alt](<url>)` or `![alt](url "title")`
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
    let parsed = parse_x_post_url(raw_url)?;
    let caption = clean_embed_caption(alt);

    Some(XPostEmbed {
        source_kind: XEmbedSourceKind::MarkdownImage,
        status_id: parsed.status_id,
        url: parsed.canonical_url,
        author_name: None,
        author_handle: parsed.handle,
        date_label: None,
        lang: None,
        dir: None,
        caption,
        theme_hint: None,
        hide_thread: false,
        hide_cards: false,
        paragraphs: Vec::new(),
    })
}

pub(crate) fn clean_embed_caption(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let dims = parse_embed_size(trimmed);
    let text = if dims.width.is_some() {
        dims.alt.trim()
    } else {
        trimmed
    };
    if text.is_empty() {
        None
    } else {
        Some(text.to_owned())
    }
}

pub(crate) fn find_unescaped_close_bracket(s: &str, start: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b']' => return Some(i),
            b'[' => return None,
            _ => i += 1,
        }
    }
    None
}

pub(crate) fn extract_md_image_url(dest: &str) -> Option<&str> {
    if let Some(rest) = dest.strip_prefix('<') {
        let end = rest.find('>')?;
        let url = rest[..end].trim();
        let tail = rest[end + 1..].trim();
        if tail.is_empty() || is_md_title(tail) {
            return Some(url);
        }
        return None;
    }
    let split = dest.find(char::is_whitespace).unwrap_or(dest.len());
    let url = &dest[..split];
    let tail = dest[split..].trim();
    if tail.is_empty() || is_md_title(tail) {
        Some(url)
    } else {
        None
    }
}

fn is_md_title(tail: &str) -> bool {
    (tail.starts_with('"') && tail.ends_with('"') && tail.len() >= 2)
        || (tail.starts_with('\'') && tail.ends_with('\'') && tail.len() >= 2)
        || (tail.starts_with('(') && tail.ends_with(')') && tail.len() >= 2)
}

/// Parses an official X / Twitter HTML embed snippet (`<blockquote class="twitter-tweet">...`
/// with optional trailing `platform.x.com/widgets.js` or `platform.twitter.com/widgets.js`).
pub fn parse_x_embed_html(input: &str) -> Option<XPostEmbed> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_EMBED_BYTES {
        return None;
    }

    let (bq_attrs, after_open) = parse_opening_tag(trimmed, "blockquote")?;
    if !has_x_embed_class(&bq_attrs) {
        return None;
    }
    let (close_start, close_end) = find_closing_tag(after_open, "blockquote")?;
    let inner = &after_open[..close_start];
    let trailing = after_open[close_end..].trim();
    if !trailing.is_empty() && !is_x_widgets_script_line(trailing) {
        return None;
    }

    let theme_hint = attr_value(&bq_attrs, "data-theme").and_then(|v| {
        let low = v.trim().to_ascii_lowercase();
        matches!(low.as_str(), "dark" | "light").then_some(low)
    });
    let hide_thread = attr_value(&bq_attrs, "data-conversation")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("none"));
    let hide_cards = attr_value(&bq_attrs, "data-cards")
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("hidden"));
    let mut lang = attr_value(&bq_attrs, "data-lang").and_then(|v| sanitize_lang(&v));
    let mut dir: Option<String> = None;

    // Extract `<p ...>...</p>` blocks and collect everything outside `<p>` as the attribution tail.
    let mut paragraphs: Vec<Vec<XEmbedRun>> = Vec::new();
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

    // Locate the canonical status link (prefer links in the attribution tail; fall back to any
    // status link inside the blockquote for minimal `<blockquote class="twitter-tweet"><a href="..."></a></blockquote>`).
    let tail_links = collect_anchor_links(&tail_html);
    let mut matched_link: Option<(XPostUrl, String, usize)> = None;
    for link in tail_links.iter().rev() {
        if let Some(parsed) = parse_x_post_url(&link.href) {
            matched_link = Some((parsed, link.label.clone(), link.start));
            break;
        }
    }

    let (parsed_url, date_label, attribution_prefix) =
        if let Some((parsed, label, start)) = matched_link {
            let date = clean_date_label(&label);
            let prefix = strip_tags_and_decode(&tail_html[..start]);
            (parsed, date, prefix)
        } else {
            // Fallback: scan all anchor tags inside `inner`.
            let all_links = collect_anchor_links(inner);
            let mut fallback = None;
            for link in all_links.iter().rev() {
                if let Some(parsed) = parse_x_post_url(&link.href) {
                    fallback = Some((parsed, clean_date_label(&link.label)));
                    break;
                }
            }
            let (parsed, date) = fallback?;
            let prefix = strip_tags_and_decode(&tail_html);
            (parsed, date, prefix)
        };

    let (author_name, parsed_handle) = parse_attribution(&attribution_prefix);
    let author_handle = parsed_handle.or(parsed_url.handle);

    Some(XPostEmbed {
        source_kind: XEmbedSourceKind::Html,
        status_id: parsed_url.status_id,
        url: parsed_url.canonical_url,
        author_name,
        author_handle,
        date_label,
        lang,
        dir,
        caption: None,
        theme_hint,
        hide_thread,
        hide_cards,
        paragraphs,
    })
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
    let t = label.trim();
    if t.is_empty() || parse_x_post_url(t).is_some() {
        None
    } else {
        Some(t.to_owned())
    }
}

/// Parses `"— Michael Helcig (@mhelcig)"` into `(Some("Michael Helcig"), Some("mhelcig"))`.
fn parse_attribution(raw: &str) -> (Option<String>, Option<String>) {
    let mut s = raw.trim();
    // Strip leading em-dash / en-dash / hyphens (`—`, `–`, `--`, `-`).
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

    // Look for trailing `(@handle)` (last occurrence, so names with parentheses keep working).
    if let Some(open) = s.rfind("(@") {
        let after = &s[open + 2..];
        if let Some(close) = after.find(')') {
            let candidate = after[..close].trim();
            if is_valid_x_handle(candidate) {
                let name_part = s[..open].trim();
                let name = (!name_part.is_empty()).then(|| name_part.to_owned());
                return (name, Some(candidate.to_owned()));
            }
        }
    }

    // Standalone `@handle`
    if let Some(stripped) = s.strip_prefix('@')
        && is_valid_x_handle(stripped)
    {
        return (None, Some(stripped.to_owned()));
    }

    (Some(s.to_owned()), None)
}

// ---- Paragraph & inline run tokenizer -----------------------------------------------------------

fn push_paragraph_chunks(p_body: &str, out: &mut Vec<Vec<XEmbedRun>>) {
    let normalized = p_body.replace("\r\n", "\n").replace('\r', "\n");
    // Split on blank lines (`\n[ \t]*\n+`) into distinct visual paragraphs.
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

fn tokenize_inline_html(html: &str) -> Vec<XEmbedRun> {
    let mut runs: Vec<XEmbedRun> = Vec::new();
    let mut i = 0usize;
    let bytes = html.as_bytes();
    let mut text_start = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        // Flush pending plain text.
        if i > text_start {
            push_decoded_text_with_autolinks(&html[text_start..i], &mut runs);
        }

        // Check `<br>` / `<br/>` / `<br />`
        if let Some(end_rel) = match_br_tag(&html[i..]) {
            push_break(&mut runs);
            i += end_rel;
            text_start = i;
            continue;
        }

        // Check `<script>` / `<style>`: skip element + body completely.
        if let Some((_, after_open)) = parse_opening_tag(&html[i..], "script") {
            let consumed_open = html.len() - i - after_open.len();
            if let Some((_, close_end)) = find_closing_tag(after_open, "script") {
                i += consumed_open + close_end;
            } else {
                i = html.len();
            }
            text_start = i;
            continue;
        }
        if let Some((_, after_open)) = parse_opening_tag(&html[i..], "style") {
            let consumed_open = html.len() - i - after_open.len();
            if let Some((_, close_end)) = find_closing_tag(after_open, "style") {
                i += consumed_open + close_end;
            } else {
                i = html.len();
            }
            text_start = i;
            continue;
        }

        // Check `<a ...>label</a>`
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
                    runs.push(XEmbedRun::Link { label, href });
                } else if !label.is_empty() {
                    push_text(&mut runs, &label);
                }
                i += consumed_open + close_end;
                text_start = i;
                continue;
            }
        }

        // Any other HTML tag (`<span>`, `</b>`, `<!-- ... -->`, etc.): strip the tag itself while
        // keeping inner text on subsequent iterations.
        if let Some(tag_len) = match_any_tag(&html[i..]) {
            i += tag_len;
            text_start = i;
            continue;
        }

        // Not a valid tag (literal `<`, e.g. `a < b`): treat as text.
        text_start = i;
        i += 1;
    }

    if text_start < html.len() {
        push_decoded_text_with_autolinks(&html[text_start..], &mut runs);
    }

    trim_runs(runs)
}

fn push_decoded_text_with_autolinks(raw: &str, runs: &mut Vec<XEmbedRun>) {
    let decoded = decode_html_entities(raw);
    for (line_idx, line) in decoded.split('\n').enumerate() {
        if line_idx > 0 {
            push_break(runs);
        }
        push_line_with_autolinks(line, runs);
    }
}

fn push_line_with_autolinks(line: &str, runs: &mut Vec<XEmbedRun>) {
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
        // Require start-of-line or whitespace / opening punctuation before a bare URL.
        if url_start > cursor {
            let prev = line[..url_start].chars().next_back();
            if prev.is_some_and(|c| c.is_alphanumeric()) {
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
            runs.push(XEmbedRun::Link {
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

fn push_text(runs: &mut Vec<XEmbedRun>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(XEmbedRun::Text(prev)) = runs.last_mut() {
        prev.push_str(text);
    } else {
        runs.push(XEmbedRun::Text(text.to_owned()));
    }
}

fn push_break(runs: &mut Vec<XEmbedRun>) {
    if !runs.is_empty() && !matches!(runs.last(), Some(XEmbedRun::Break)) {
        runs.push(XEmbedRun::Break);
    }
}

fn trim_runs(mut runs: Vec<XEmbedRun>) -> Vec<XEmbedRun> {
    while matches!(runs.first(), Some(XEmbedRun::Break)) {
        runs.remove(0);
    }
    while matches!(runs.last(), Some(XEmbedRun::Break)) {
        runs.pop();
    }
    if let Some(XEmbedRun::Text(first)) = runs.first_mut() {
        let trimmed = first.trim_start().to_owned();
        *first = trimmed;
        if first.is_empty() {
            runs.remove(0);
        }
    }
    if let Some(XEmbedRun::Text(last)) = runs.last_mut() {
        let trimmed = last.trim_end().to_owned();
        *last = trimmed;
        if last.is_empty() {
            runs.pop();
        }
    }
    runs
}

// ---- Lightweight HTML tag / attribute / entity scanner ------------------------------------------

struct AnchorHit {
    start: usize,
    href: String,
    label: String,
}

fn collect_anchor_links(html: &str) -> Vec<AnchorHit> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    while let Some((start, attrs, body_start)) = find_next_opening_tag(html, cursor, "a") {
        let Some((close_rel, close_end_rel)) = find_closing_tag(&html[body_start..], "a") else {
            cursor = body_start;
            continue;
        };
        let href = attr_value(&attrs, "href")
            .map(|v| decode_html_entities(v.trim()))
            .unwrap_or_default();
        let label = strip_tags_and_decode(&html[body_start..body_start + close_rel]);
        out.push(AnchorHit { start, href, label });
        cursor = body_start + close_end_rel;
    }
    out
}

fn strip_tags_and_decode(html: &str) -> String {
    let mut raw = String::with_capacity(html.len());
    let mut i = 0usize;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(tag_len) = match_any_tag(&html[i..])
        {
            i += tag_len;
            continue;
        }
        let ch = html[i..].chars().next().unwrap();
        raw.push(ch);
        i += ch.len_utf8();
    }
    decode_html_entities(&raw)
}

pub(crate) fn attr_value(attrs: &[(String, String)], name: &str) -> Option<String> {
    attrs
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
}

pub(crate) fn parse_opening_tag<'a>(
    s: &'a str,
    tag_name: &str,
) -> Option<(Vec<(String, String)>, &'a str)> {
    let after_lt = s.strip_prefix('<')?;
    let after_name = strip_ascii_prefix_ignore_case(after_lt, tag_name)?;
    let next_byte = after_name.as_bytes().first().copied()?;
    if !next_byte.is_ascii_whitespace() && next_byte != b'>' && next_byte != b'/' {
        return None;
    }
    let limit = after_name.floor_char_boundary(after_name.len().min(MAX_OPEN_TAG_BYTES));
    let scan = &after_name[..limit];
    let bytes = scan.as_bytes();
    let mut i = 0usize;
    let mut attrs: Vec<(String, String)> = Vec::new();

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        if bytes[i] == b'>' {
            let total_consumed = 1 + tag_name.len() + i + 1;
            return Some((attrs, &s[total_consumed..]));
        }
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'>') {
            let total_consumed = 1 + tag_name.len() + i + 2;
            return Some((attrs, &s[total_consumed..]));
        }
        // Attribute name
        let name_start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'-' | b'_' | b':' | b'.'))
        {
            i += 1;
        }
        if i == name_start {
            return None;
        }
        let key = scan[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if bytes.get(i) == Some(&b'=') {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                return None;
            }
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let quote = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                if i >= bytes.len() {
                    return None;
                }
                let v = decode_html_entities(&scan[v_start..i]);
                i += 1;
                v
            } else {
                let v_start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'>' | b'"' | b'\'' | b'<' | b'`')
                {
                    i += 1;
                }
                decode_html_entities(&scan[v_start..i])
            }
        } else {
            String::new()
        };
        attrs.push((key, val));
    }
    None
}

type HtmlAttrs = Vec<(String, String)>;
type OpeningTagMatch = (usize, HtmlAttrs, usize);

fn find_next_opening_tag(html: &str, from: usize, tag_name: &str) -> Option<OpeningTagMatch> {
    let mut cursor = from;
    while let Some(rel) = html[cursor..].find('<') {
        let pos = cursor + rel;
        if let Some((attrs, after)) = parse_opening_tag(&html[pos..], tag_name) {
            let body_start = html.len() - after.len();
            return Some((pos, attrs, body_start));
        }
        cursor = pos + 1;
    }
    None
}

pub(crate) fn find_closing_tag(html: &str, tag_name: &str) -> Option<(usize, usize)> {
    let mut cursor = 0usize;
    while let Some(rel) = html[cursor..].find("</") {
        let pos = cursor + rel;
        let rest = &html[pos + 2..];
        if let Some(after_name) = strip_ascii_prefix_ignore_case(rest, tag_name) {
            let trimmed = after_name.trim_start_matches(|c: char| c.is_ascii_whitespace());
            if let Some(after_gt) = trimmed.strip_prefix('>') {
                let end = html.len() - after_gt.len();
                return Some((pos, end));
            }
        }
        cursor = pos + 2;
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

/// Decodes common named and numeric (`&#123;`, `&#x1F600;`) HTML character references.
pub(crate) fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while let Some(rel) = input[cursor..].find('&') {
        let amp = cursor + rel;
        out.push_str(&input[cursor..amp]);
        let after = &input[amp + 1..];
        let max_scan = after.len().min(16);
        if let Some(semi) = after.as_bytes()[..max_scan].iter().position(|&b| b == b';') {
            let entity = &after[..semi];
            if let Some(decoded) = decode_single_entity(entity) {
                out.push_str(&decoded);
                cursor = amp + 1 + semi + 1;
                continue;
            }
        }
        out.push('&');
        cursor = amp + 1;
    }
    out.push_str(&input[cursor..]);
    out
}

fn decode_single_entity(entity: &str) -> Option<String> {
    if let Some(num) = entity.strip_prefix('#') {
        let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            u32::from_str_radix(hex, 16).ok()?
        } else {
            num.parse::<u32>().ok()?
        };
        if code == 0 {
            return None;
        }
        return char::from_u32(code).map(|c| c.to_string());
    }
    let s = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{00A0}",
        "mdash" => "\u{2014}",
        "ndash" => "\u{2013}",
        "hellip" => "\u{2026}",
        "lsquo" => "\u{2018}",
        "rsquo" => "\u{2019}",
        "ldquo" => "\u{201C}",
        "rdquo" => "\u{201D}",
        "laquo" => "\u{00AB}",
        "raquo" => "\u{00BB}",
        "copy" => "\u{00A9}",
        "middot" => "\u{00B7}",
        _ => return None,
    };
    Some(s.to_owned())
}

fn trim_up_to_3_spaces(s: &str) -> &str {
    let mut i = 0usize;
    while i < 3 && s.as_bytes().get(i) == Some(&b' ') {
        i += 1;
    }
    &s[i..]
}

pub(crate) fn strip_ascii_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() < prefix.len() {
        return None;
    }
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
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
