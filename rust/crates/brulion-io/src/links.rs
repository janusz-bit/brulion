//! Link rewriting for imports and exports: find the wiki links, embeds, Markdown links / images
//! and block references of a note (exactly those `parse_note` reports — never in code, comments or
//! HTML blocks) and splice replacements in (`links_p.h`, `links.cpp`).

use std::sync::LazyLock;

use brulion_markdown::{LinkKind, ParsedNote, VaultConfig, parse_note};
use brulion_util::unicode::is_space;
use jiff::tz::TimeZone;
use regex::Regex;

/// A link found in a note.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundLink {
    /// Wiki, Embed, Markdown, BlockRef or BlockEmbed (no Url).
    pub kind: LinkKind,
    /// Markdown image `![alt](dest)`.
    pub image: bool,
    /// Wiki target / decoded Markdown path / block id.
    pub target: String,
    pub heading: String,
    pub block_id: String,
    /// Wiki alias (after `|`); Markdown: the label as written.
    pub display: String,
    /// Markdown: destination as written (still encoded).
    pub destination: String,
    /// Markdown: title part as written (with quotes), empty when none.
    pub title: String,
    /// The whole link as written.
    pub raw: String,
    /// Markdown links to "https:", "mailto:", … (target = URL).
    pub has_url_scheme: bool,
}

struct MarkdownParts {
    image: bool,
    label: String,
    destination: String,
    title: String,
}

/// Split the source of a Markdown link / image (`[label](dest "title")`).
fn parse_markdown_source(source: &str) -> Option<MarkdownParts> {
    let s: Vec<char> = source.chars().collect();
    let at = |i: usize| s.get(i).copied();
    let slice = |from: usize, to: usize| -> String {
        s[from.min(s.len())..to.min(s.len())].iter().collect()
    };
    let mut image = false;
    let mut i = 0;
    if at(0) == Some('!') {
        image = true;
        i = 1;
    }
    if at(i) != Some('[') || s.last() != Some(&')') {
        return None;
    }
    let mut depth = 0i32;
    let mut close: Option<usize> = None;
    let mut j = i;
    while j < s.len() {
        match s[j] {
            '\\' => j += 1,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
            _ => {}
        }
        j += 1;
    }
    let close = close?;
    if at(close + 1) != Some('(') {
        return None;
    }
    let label = slice(i + 1, close);
    let mut k = close + 2;
    while k < s.len() && is_space(s[k]) {
        k += 1;
    }
    let dest_from = k;
    if at(k) == Some('<') {
        let gt = s[k..].iter().position(|&c| c == '>')? + k;
        k = gt + 1;
    } else {
        let mut parens = 0;
        while k + 1 < s.len() {
            let c = s[k];
            if c == '\\' {
                k += 2;
                continue;
            }
            if is_space(c) {
                break;
            }
            if c == '(' {
                parens += 1;
            } else if c == ')' {
                if parens == 0 {
                    break;
                }
                parens -= 1;
            }
            k += 1;
        }
        k = k.min(s.len() - 1);
    }
    let destination = slice(dest_from, k);
    let title = slice(k, s.len() - 1).trim().to_owned();
    Some(MarkdownParts {
        image,
        label,
        destination,
        title,
    })
}

fn has_scheme(target: &str) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]{1,31}:").expect("the scheme pattern is valid")
    });
    RE.is_match(target)
}

/// Replace links of `content`: `replace` returns the new source of a link or `None` to keep it.
/// Everything else is preserved byte for byte.
pub fn replace_links(content: &str, replace: &dyn Fn(&FoundLink) -> Option<String>) -> String {
    let note: ParsedNote = parse_note("note.md", content, &VaultConfig::default(), &TimeZone::UTC);
    let mut out = String::new();
    let mut last = 0usize;
    let mut changed = false;
    for l in &note.links {
        if l.kind == LinkKind::Url || l.from < last || l.from >= l.to || l.to > content.len() {
            continue;
        }
        let Some(raw) = content.get(l.from..l.to) else {
            continue;
        };
        let mut found = FoundLink {
            kind: l.kind,
            image: false,
            target: l.target.clone(),
            heading: l.heading.clone(),
            block_id: l.block_id.clone(),
            display: l.display.clone(),
            destination: String::new(),
            title: String::new(),
            raw: raw.to_owned(),
            has_url_scheme: false,
        };
        if l.kind == LinkKind::Markdown {
            let Some(parts) = parse_markdown_source(raw) else {
                continue;
            };
            found.image = parts.image;
            found.display = parts.label;
            found.destination = parts.destination;
            found.title = parts.title;
            found.has_url_scheme = has_scheme(&l.target);
        }
        let Some(replacement) = replace(&found) else {
            continue;
        };
        if replacement == found.raw {
            continue;
        }
        out.push_str(&content[last..l.from]);
        out.push_str(&replacement);
        last = l.to;
        changed = true;
    }
    if !changed {
        return content.to_owned();
    }
    out.push_str(&content[last..]);
    out
}

/// `[[target#heading|display]]` / `![[target#^block]]`. Empty parts are left out.
pub fn wiki_link(
    target: &str,
    heading: &str,
    block_id: &str,
    display: &str,
    embed: bool,
) -> String {
    let mut out = String::from(if embed { "![[" } else { "[[" });
    out.push_str(target);
    if !heading.is_empty() {
        out.push('#');
        out.push_str(heading);
    } else if !block_id.is_empty() {
        out.push_str("#^");
        out.push_str(block_id);
    }
    if !display.is_empty() {
        out.push('|');
        out.push_str(display);
    }
    out.push_str("]]");
    out
}

/// `[label](destination "title")` / `![label](destination)`; `destination` is written as given.
pub fn markdown_link(label: &str, destination: &str, image: bool, title: &str) -> String {
    let mut out = String::from(if image { "![" } else { "[" });
    out.push_str(label);
    out.push_str("](");
    out.push_str(destination);
    if !title.is_empty() {
        out.push(' ');
        out.push_str(title);
    }
    out.push(')');
    out
}

/// Percent-encode a path for a Markdown link destination (spaces, parentheses, `<>`, `%`, `#`,
/// `?`, `\`, control characters); `/` and non-ASCII letters are kept.
pub fn encode_link_path(path: &str) -> String {
    const SPECIAL: &str = " ()<>%#?\\[]\"`{}|^";
    let mut out = String::with_capacity(path.len() + 8);
    for c in path.chars() {
        let u = c as u32;
        if u < 0x20 || u == 0x7f || SPECIAL.contains(c) {
            out.push_str(&format!("%{u:02X}"));
        } else {
            out.push(c);
        }
    }
    out
}

/// Decode %XX sequences (UTF-8); invalid sequences stay as written.
pub fn percent_decode(text: &str) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    fn hex(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    }
    let utf8 = text.as_bytes();
    let mut bytes = Vec::with_capacity(utf8.len());
    let mut i = 0;
    while i < utf8.len() {
        if utf8[i] == b'%'
            && i + 2 < utf8.len()
            && let (Some(hi), Some(lo)) = (hex(utf8[i + 1]), hex(utf8[i + 2]))
            && (hi != 0 || lo != 0)
        {
            // %00 stays literal
            bytes.push(hi * 16 + lo);
            i += 3;
            continue;
        }
        bytes.push(utf8[i]);
        i += 1;
    }
    match String::from_utf8(bytes) {
        Ok(decoded) => decoded,
        Err(_) => text.to_owned(),
    }
}

/// Relative path from folder `from_dir` to `to` ("a/b", "a/c/x.png" → "../c/x.png").
pub fn relative_path(from_dir: &str, to: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|p| !p.is_empty()).collect();
    let target: Vec<&str> = to.split('/').filter(|p| !p.is_empty()).collect();
    let mut common = 0;
    while common < from.len() && common + 1 < target.len() && from[common] == target[common] {
        common += 1;
    }
    let mut parts: Vec<&str> = vec![".."; from.len() - common];
    parts.extend_from_slice(&target[common..]);
    parts.join("/")
}

/// "#heading" / "#^id" fragment for Markdown destinations (encoded), empty when none.
pub fn markdown_fragment(heading: &str, block_id: &str) -> String {
    if !heading.is_empty() {
        return format!("#{}", encode_link_path(heading));
    }
    if !block_id.is_empty() {
        return format!("#^{block_id}");
    }
    String::new()
}
