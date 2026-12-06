//! The links Brulion copies to a page or a block (`links.h`, docs/SYNTAX.md §2 "Copied links"),
//! computed from a note's text so that the editor's "Copy link" and `brulion-cli block link` give
//! the same text.

use brulion_index::VaultIndex;
use brulion_markdown::types::{BlockKind, Heading};
use brulion_markdown::{
    BlockDocument, BlockEntry, LinkPartTarget, LinkPartTargetKind, ReferenceKind, VaultConfig,
    format_reference, journal_date_from_path, match_task_marker, parse_link_part_url, tag_syntax,
    unique_heading_fragment,
};
use brulion_qt::percent_decoded;
use brulion_util::paths;

/// A callback of a link lookup: a path → the target that names it ("" when none).
pub type ShortestTarget<'a> = &'a dyn Fn(&str) -> String;
/// A callback resolving a title → a page's path ("" when none).
pub type ResolveTitle<'a> = &'a dyn Fn(&str) -> String;
/// `resolveLink(target, from)`: a link target written on `from` → the page's path, "" when none.
pub type ResolveLink<'a> = &'a dyn Fn(&str, &str) -> String;
/// `resolvePart(target, part, from)`: [`VaultIndex::resolve_link_part`].
pub type ResolvePart<'a> = &'a dyn Fn(&str, usize, &str) -> Option<LinkPartTarget>;

/// A folder's path as a `path:` query value (docs/SYNTAX.md §10): bare when it is one token, else
/// quoted ("Projekty/Zażółć gęślą/" with its quotes), by « » when it holds a '"'.
fn query_path_value(path: &str) -> String {
    let bare = !path.starts_with("//")
        && !path.contains("[[")
        && !path.contains("]]")
        && !path.chars().any(|c| {
            brulion_util::unicode::is_space(c) || matches!(c, ',' | '"' | '„' | '“' | '«')
        });
    if bare {
        return path.to_owned();
    }
    if !path.contains('"') {
        return format!("\"{path}\"");
    }
    if !path.contains('»') {
        return format!("«{path}»");
    }
    path.to_owned() // no quote can hold it
}

/// "## Title" → 2: an ATX heading marker (up to three spaces before it, a space or the end
/// after).
fn atx_level(line: &str) -> usize {
    let b = line.as_bytes();
    let mut k = 0;
    while k < b.len() && k < 3 && b[k] == b' ' {
        k += 1;
    }
    let mut level = 0;
    while k < b.len() && b[k] == b'#' && level < 7 {
        level += 1;
        k += 1;
    }
    if level == 0 || level > 6 || (k < b.len() && b[k] != b' ' && b[k] != b'\t') {
        return 0;
    }
    level
}

/// A block as a heading of the page, as the editor lists them: a Markdown heading, or a list item
/// whose text — after a task checkbox — starts with "## " (Logseq writes headings inside list
/// items): its level, first line and line; `None` for others.
fn heading_of(e: &BlockEntry) -> Option<Heading> {
    let first_line = |s: &str| s.split('\n').next().unwrap_or_default().to_owned();
    let (first, level) = match e.kind {
        BlockKind::Heading => (first_line(&e.body), e.heading_level),
        BlockKind::ListItem => {
            let from = match_task_marker(&e.body, 0).map_or(0, |m| m.content_start);
            let first = first_line(&e.body[from..]);
            let level = atx_level(&first);
            (first, level)
        }
        _ => return None,
    };
    (level > 0).then_some(Heading {
        level,
        text: first,
        line: e.line,
    })
}

/// The page part of every link Brulion copies to `path` (docs/SYNTAX.md §2 "Copied links") — the
/// "Copy link" of the page menu, the folder tree and the editor, and `brulion-cli block link`
/// alike: a daily note by its file name ([[2026-10-22]] reads as the date, also before the note
/// exists); any other page by the shortest [[target]] that reaches it from anywhere,
/// `VaultIndex::link_target` — the title, or the shortest folder path suffix ("Projekty/Dom")
/// when the title names another page too —, which `shortest_target` gives ("" when the index has
/// no such page). A page the index does not have yet (a new one) by its title, or by its path
/// without ".md" when the title leads to another page (`resolve_title`: title → path).
pub fn page_link_target(
    path: &str,
    config: &VaultConfig,
    shortest_target: Option<ShortestTarget<'_>>,
    resolve_title: Option<ResolveTitle<'_>>,
) -> String {
    if path.is_empty() {
        return String::new();
    }
    let title = paths::page_title(path);
    // A daily note by its file name ([[2026-10-22]] reads as the date), also before it exists.
    if journal_date_from_path(path, config).is_some() {
        return title.to_owned();
    }
    // The shortest target that reaches the page ("Dom", "Projekty/Dom" next to another Dom).
    let shortest = shortest_target.map(|f| f(path)).unwrap_or_default();
    if !shortest.is_empty() {
        return shortest;
    }
    // Not indexed yet (a new page): the title, unless it leads to another page (the same name in
    // another folder) — then the path. A title that leads nowhere yet will lead here once the
    // page is saved.
    let resolved = resolve_title.map(|f| f(title)).unwrap_or_default();
    if resolved.is_empty() || resolved == path {
        return title.to_owned();
    }
    paths::strip_markdown_extension(path).to_owned()
}

/// [`page_link_target`] with the index's `link_target` and `resolve_link` (no index: the title).
pub fn page_link_target_in(path: &str, config: &VaultConfig, index: Option<&VaultIndex>) -> String {
    let Some(index) = index else {
        return page_link_target(path, config, None, None);
    };
    let shortest = |p: &str| index.link_target(p, "").unwrap_or_default();
    let resolve = |title: &str| {
        index
            .resolve_link(title, "")
            .map(|p| p.to_string())
            .unwrap_or_default()
    };
    page_link_target(path, config, Some(&shortest), Some(&resolve))
}

/// What a link menu's "Copy link" copies ([`copied_link`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CopiedLink {
    pub text: String,
    /// page: the linked page's path ("" when it does not exist); part: the page's or the
    /// folder's.
    pub path: String,
    /// part: naming a folder — its vault path (then `text` is "<folder>/", maybe quoted).
    pub folder: String,
}

/// What a link menu's "Copy link" copies for a link of rendered text (`url`: an `InlineRenderer`
/// URL) written on `from_path`: `#tag` / `#[[tag with spaces]]` for tag:, `((id))` for block:, the
/// address for ext:, and for page: `[[target#fragment]]` with the page by [`page_link_target`] (a
/// `[[#Heading]]` names `from_path`) — as written when no page has that name (`path` "" then).
/// For a path part of a link (part:, docs/SYNTAX.md §2 "Path parts"; `resolve_part`:
/// `VaultIndex::resolve_link_part`): a page by `[[page_link_target()]]`, a folder by its path with
/// a trailing '/' as a `path:` query filter takes it (`Klienci/Firma/`; quoted when it is not one
/// token: `"Projekty/Zażółć gęślą/"`), a new page by `[[prefix]]` as written; empty for a
/// malformed part: URL or without `resolve_part`. `resolve_link(target, from)`: a link target
/// written on `from` → the page's path, "" when none. Empty `text` for other URLs.
pub fn copied_link(
    url: &str,
    from_path: &str,
    config: &VaultConfig,
    resolve_link: Option<ResolveLink<'_>>,
    shortest_target: Option<ShortestTarget<'_>>,
    resolve_part: Option<ResolvePart<'_>>,
) -> CopiedLink {
    let Some(colon) = url.find(':').filter(|&c| c > 0) else {
        return CopiedLink::default();
    };
    let scheme = &url[..colon];
    let rest = &url[colon + 1..];
    // `[[page]]` by the target every copied link uses: a link pasted on any page reaches it.
    let page_link = |page: &str, suffix: &str| -> String {
        let resolve_title = |title: &str| resolve_link.map(|f| f(title, "")).unwrap_or_default();
        let target = page_link_target(page, config, shortest_target, Some(&resolve_title));
        format!("[[{target}{suffix}]]")
    };
    let only_text = |text: String| CopiedLink {
        text,
        ..CopiedLink::default()
    };
    match scheme {
        "part" => {
            let parsed = parse_link_part_url(url);
            let part = match (parsed, resolve_part) {
                (Some(p), Some(resolve)) => resolve(&p.target, p.part, from_path),
                _ => None,
            };
            let Some(part) = part else {
                return CopiedLink::default();
            };
            match part.kind {
                LinkPartTargetKind::Page => CopiedLink {
                    text: page_link(&part.path, ""),
                    path: part.path,
                    folder: String::new(),
                },
                LinkPartTargetKind::Folder => CopiedLink {
                    text: query_path_value(&format!("{}/", part.path)),
                    path: part.path.clone(),
                    folder: part.path,
                },
                LinkPartTargetKind::New => only_text(format!("[[{}]]", part.prefix)),
            }
        }
        "tag" => only_text(tag_syntax(&percent_decoded(rest))),
        "block" => only_text(format!("(({rest}))")),
        "ext" => only_text(rest.to_owned()),
        "page" => {
            let mut target = rest.to_owned();
            let mut suffix = String::new();
            if let Some(hash) = rest.find('#') {
                target = rest[..hash].to_owned();
                suffix = format!("#{}", percent_decoded(&rest[hash + 1..]));
            }
            let target = percent_decoded(&target);
            let resolved = if target.is_empty() {
                from_path.to_owned()
            } else {
                resolve_link
                    .map(|f| f(&target, from_path))
                    .unwrap_or_default()
            };
            if resolved.is_empty() {
                return only_text(if target.is_empty() {
                    String::new()
                } else {
                    format!("[[{target}{suffix}]]")
                });
            }
            CopiedLink {
                text: page_link(&resolved, &suffix),
                path: resolved,
                folder: String::new(),
            }
        }
        _ => CopiedLink::default(),
    }
}

/// The links to a block ([`block_links`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockLinks {
    /// The block id (without '^').
    pub id: String,
    /// The id was written now: `content` carries it.
    pub added: bool,
    /// The note with the id.
    pub content: String,
    /// The block's first line (0-based).
    pub line: usize,
    /// "((id))" — the Logseq reference, resolved in the whole notebook.
    pub ref_text: String,
    /// "[[Page#^id]]".
    pub wiki_link: String,
    /// "!((id))"; a heading: "![[Page#Heading]]" (a unique name), else "![[Page#^id]]".
    pub embed: String,
    /// "[[Page#Heading]]" for a heading with a unique name, else "".
    pub heading_link: String,
}

/// The links to the block containing `line` of `content` (any line of the block, also a blank line
/// after it), adding a block id (`BlockDocument::ensure_block_id`, avoiding ids `is_taken` knows)
/// when it has none. `None` for a line in no block or a block that cannot carry an id
/// (frontmatter, an unclosed code fence).
pub fn block_links(
    content: &str,
    line: usize,
    page_target: &str,
    is_taken: Option<&dyn Fn(&str) -> bool>,
) -> Option<BlockLinks> {
    let mut doc = BlockDocument::new(content);
    let row = doc.index_at_line(line)?;
    let ensured = doc.ensure_block_id(row, is_taken);
    if ensured.id.is_empty() {
        return None;
    }
    let mut out = BlockLinks {
        id: ensured.id,
        content: doc.text(),
        ..BlockLinks::default()
    };
    out.added = out.content != content;
    out.line = doc.at(row).line;
    out.ref_text = format_reference(ReferenceKind::BlockRef, "", "", &out.id);
    out.wiki_link = format_reference(ReferenceKind::BlockLink, page_target, "", &out.id);
    out.embed = format_reference(ReferenceKind::BlockEmbed, "", "", &out.id);
    // A heading: its name, or a heading path when another heading has that name too (the editor's
    // documentHeadings(): every heading-shaped block, its first line).
    if heading_of(doc.at(row)).is_some() {
        let mut headings: Vec<Heading> = Vec::new();
        let mut index = None;
        for i in 0..doc.count() {
            let Some(heading) = heading_of(doc.at(i)) else {
                continue;
            };
            if i == row {
                index = Some(headings.len());
            }
            headings.push(heading);
        }
        let fragment = index
            .map(|k| unique_heading_fragment(&headings, k))
            .unwrap_or_default();
        if fragment.is_empty() {
            // A heading's section embeds through its page ("![[Dom#^id]]"), as the editor copies it.
            out.embed = format_reference(ReferenceKind::BlockLinkEmbed, page_target, "", &out.id);
        } else {
            out.heading_link =
                format_reference(ReferenceKind::HeadingLink, page_target, &fragment, "");
            out.embed = format_reference(ReferenceKind::HeadingEmbed, page_target, &fragment, "");
        }
    }
    Some(out)
}
