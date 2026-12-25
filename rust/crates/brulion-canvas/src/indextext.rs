//! What the notebook's index reads of a canvas (`indextext.h`, docs/SYNTAX.md §2 "Canvases"): its
//! cards as one Markdown text — each text node's Markdown, a file node as a link to its file
//! (`[[Projekty/Plan.md#Cele]]`), a link node's URL, a group's label and its background picture
//! (`[[assets/tło.png]]`), an edge's label, one after
//! another in the canvas's order with a blank line between them —, so the links count as the
//! canvas's links (backlinks, the graph, unreferenced files), its words are found by search, and a
//! line of it leads back to its card. The index keeps this text as the canvas's content; nothing
//! else of a note applies to a canvas (no tasks, reminders, properties, aliases, block ids or
//! journal days: those of a card are its text only, never armed or written).
//!
//! On a rename or move (docs/SYNTAX.md §2 "Rewriting on rename and move") the canvas's file paths
//! and its text nodes' links are rewritten in the file itself: [`rewrite_canvas`].

use std::collections::HashSet;
use std::sync::Arc;

use brulion_markdown::structure::StructureOptions;
use brulion_markdown::{
    Block, Heading, Link, ParseOptions, ParsedNote, SharedText, VaultConfig, parse_note_with,
};
use brulion_qurl::{ParsingMode, Url};

use crate::canvas::{Canvas, canvas_title, read_canvas, write_canvas};

/// The lines of the index text that come from one node or edge (0-based, inclusive).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexSegment {
    pub first_line: usize,
    pub last_line: usize,
    /// "" for an edge's label.
    pub node_id: String,
    /// "" for a node.
    pub edge_id: String,
    /// How many bytes at the end of the segment are not the card's: they close a formula or a comment
    /// it leaves open. A formula or a comment that never ends hides no link in a note, so the links
    /// are those of the card without them.
    pub closing: usize,
}

/// The index text of a canvas and where its lines come from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexText {
    pub text: String,
    pub segments: Vec<IndexSegment>,
}

/// A fence line's character and length ("```", "~~~~"), or `None`.
fn fence_of(line: &str) -> Option<(u8, usize)> {
    let t = line.trim().as_bytes();
    if t.len() < 3 || (t[0] != b'`' && t[0] != b'~') {
        return None;
    }
    let n = t.iter().take_while(|&&c| c == t[0]).count();
    (n >= 3).then_some((t[0], n))
}

/// A text node's Markdown as one piece of the index text: LF, what is left open closed, no blank
/// lines at its ends; and [`IndexSegment::closing`].
fn sanitized(text: &str) -> (String, usize) {
    let mut t = text.replace("\r\n", "\n").replace('\r', "\n");
    // Blank lines at the ends go (a card's padding is no paragraph).
    let start = t.len() - t.trim_start_matches('\n').len();
    t.drain(..start);
    let end = t.trim_end_matches(['\n', ' ', '\t']).len();
    t.truncate(end);
    if t.is_empty() {
        return (t, 0);
    }
    let mut fence: Option<(u8, usize)> = None;
    let mut math = false;
    for line in t.split('\n') {
        let f = fence_of(line);
        match (fence, f) {
            (None, Some(f)) => {
                fence = Some(f);
                continue;
            }
            (Some((c, n)), f) => {
                if let Some((fc, fnn)) = f
                    && fc == c
                    && fnn >= n
                    && line.trim().len() == fnn
                {
                    fence = None;
                }
                continue;
            }
            (None, None) => {}
        }
        if line.trim() == "$$" {
            math = !math;
        }
    }
    if let Some((c, n)) = fence {
        t.push('\n');
        t.extend(std::iter::repeat_n(char::from(c), n));
    }
    // (An open fence is code to its end in a note, too.)
    let own = t.len();
    if fence.is_none() && math {
        t.push_str("\n$$");
    }
    if let Some(open) = t.rfind("<!--")
        && !t[open + 4..].contains("-->")
    {
        t.push_str(" -->");
    }
    let closing = t.len() - own;
    (t, closing)
}

/// The text of a card that leaves a formula or a comment open, as the index has it but for the end
/// that closes it; `None` for any other.
pub fn open_text(text: &str) -> Option<String> {
    let (mut text, closing) = sanitized(text);
    text.truncate(text.len() - closing);
    (closing > 0).then_some(text)
}

fn wiki_safe(s: &str) -> bool {
    !s.contains(['[', ']', '|', '#', '^', '\n', '\r'])
}

fn url_text(url: &str) -> String {
    let u = url.trim();
    if u.is_empty() {
        return String::new();
    }
    let parsed = Url::parse(u, ParsingMode::Strict);
    // An address with a scheme as an autolink (a link of the canvas); else its text.
    if parsed.is_valid() && !parsed.scheme().is_empty() && !u.contains(' ') && !u.contains('>') {
        return format!("<{u}>");
    }
    u.to_owned()
}

/// The link a file node is written as in the index text: `[[path#subpath]]`, or `[name](path)`
/// (percent-encoded) for a path a wiki link cannot hold (`[`, `]`, `|`, `#`, `^`).
pub fn file_link(path: &str, subpath: &str) -> String {
    let mut sub = subpath.trim().to_owned();
    if !sub.is_empty() && !sub.starts_with('#') {
        sub.insert(0, '#');
    }
    let fragment = if sub.len() > 1 { &sub[1..] } else { "" };
    // (A fragment may hold '#' — a heading path — and '^' for a block: allowed after the first '#'.)
    let fragment_safe = !fragment.contains(['[', ']', '|', '\n']);
    if wiki_safe(path) && fragment_safe {
        return if fragment.is_empty() {
            format!("[[{path}]]")
        } else {
            format!("[[{path}#{fragment}]]")
        };
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.replace('[', "(").replace(']', ")");
    let encoded = brulion_qt::to_percent_encoding(path.as_bytes(), b"/", b"");
    format!("[{name}]({encoded})")
}

/// The canvas's cards as the Markdown text the index reads (above). A text node's text is kept as
/// written but for what would leak into the next card: line endings as LF, an unclosed code fence
/// or `$$` block closed, an unclosed comment ended; the text never starts with frontmatter.
pub fn index_text(c: &Canvas) -> IndexText {
    let mut out = IndexText::default();
    let mut line = 0;
    let mut add = |piece: String, closing: usize, node_id: &str, edge_id: &str| {
        if piece.trim().is_empty() {
            return;
        }
        if !out.text.is_empty() {
            out.text.push_str("\n\n");
            line += 2;
        } else if piece.starts_with("---") {
            out.text.push('\n'); // never frontmatter
            line += 1;
        }
        let first = line;
        out.text.push_str(&piece);
        line += piece.bytes().filter(|&b| b == b'\n').count();
        out.segments.push(IndexSegment {
            first_line: first,
            last_line: line,
            node_id: node_id.to_owned(),
            edge_id: edge_id.to_owned(),
            closing,
        });
    };
    for n in &c.nodes {
        if n.is_file() {
            if !n.file.trim().is_empty() {
                add(file_link(n.file.trim(), &n.subpath), 0, &n.id, "");
            }
        } else if n.is_link() {
            add(url_text(&n.url), 0, &n.id, "");
        } else if n.is_group() {
            add(brulion_qt::simplified(&n.label), 0, &n.id, "");
            // The picture is a file of the notebook; one written by hand may be an address (as a
            // link node's) or the picture itself, which is no text to find.
            let picture = n.background.trim();
            let embedded = picture
                .get(..5)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
            if picture.contains("://") {
                add(url_text(picture), 0, &n.id, "");
            } else if !picture.is_empty() && !embedded {
                add(file_link(picture, ""), 0, &n.id, "");
            }
        } else {
            // Text nodes, and the text of a type Brulion does not know.
            let (text, closing) = sanitized(&n.text);
            add(text, closing, &n.id, "");
        }
    }
    for e in &c.edges {
        add(brulion_qt::simplified(&e.label), 0, "", &e.id);
    }
    out
}

/// [`index_text`] of a canvas file (empty for a file that is no canvas).
pub fn index_text_of_file(file_text: &str) -> IndexText {
    read_canvas(file_text)
        .map(|c| index_text(&c))
        .unwrap_or_default()
}

/// The index's ParsedNote of a canvas, from its index text `text` ([`IndexText::text`]) and the
/// `segments` of it: blocks, links, headings and tags, and nothing else of a note (no tasks,
/// reminders, properties, frontmatter, aliases, block ids, journal day); the title is the file's
/// name without ".canvas".
///
/// Each segment is parsed as a text of its own, so nothing a card or a label leaves open (code, a
/// comment, a formula, HTML, a list) or begins with reaches another card: that holds for every
/// sign of the dialect, those of later versions too. The blocks' texts share `text`.
pub fn index_note(
    path: &str,
    text: &Arc<str>,
    segments: &[IndexSegment],
    config: &VaultConfig,
) -> ParsedNote {
    let options = ParseOptions {
        structure: StructureOptions {
            frontmatter: false,
            page_properties: false,
        },
        // The tasks are dropped, so the zone their clocks would be measured in cannot matter.
        time_zone: jiff::tz::TimeZone::UTC,
    };
    let mut note = ParsedNote {
        path: path.to_owned(),
        title: canvas_title(path),
        ..ParsedNote::default()
    };
    let mut tags: HashSet<String> = HashSet::new();
    let mut lines = line_starts(text);
    for s in segments {
        let (Some(from), Some(to)) = (lines(s.first_line), lines(s.last_line + 1)) else {
            continue;
        };
        // (Without the line break that ends the segment's last line.)
        let to = if text[from..to].ends_with('\n') {
            to - 1
        } else {
            to
        };
        let read = |to| parse_note_with("", &Arc::from(&text[from..to]), config, &options, None);
        let mut part = read(to);
        if s.closing > 0 {
            part.links = read(to - s.closing).links;
        }
        let first_block = note.blocks.len();
        note.blocks.extend(part.blocks.into_iter().map(|b| Block {
            kind: b.kind,
            line: b.line + s.first_line,
            end_line: b.end_line + s.first_line,
            own_end_line: b.own_end_line + s.first_line,
            depth: b.depth,
            heading_level: b.heading_level,
            parent: b.parent.map(|p| p + first_block),
            raw: moved(&b.raw, text, from),
            text: moved(&b.text, text, from),
            lang: b.lang,
            tags: b.tags,
            children: b.children.into_iter().map(|c| c + first_block).collect(),
            ..Block::default()
        }));
        note.links.extend(part.links.into_iter().map(|l| Link {
            line: l.line + s.first_line,
            from: l.from + from,
            to: l.to + from,
            ..l
        }));
        note.headings
            .extend(part.headings.into_iter().map(|h| Heading {
                line: h.line + s.first_line,
                ..h
            }));
        for tag in part.tags {
            if !tags.contains(&tag) {
                tags.insert(tag.clone());
                note.tags.push(tag);
            }
        }
    }
    note.blocks.shrink_to_fit();
    note.links.shrink_to_fit();
    note.headings.shrink_to_fit();
    note
}

/// Where the lines of `text` start, asked for in rising order; the end of the text for the line
/// after its last one, `None` beyond that.
fn line_starts(text: &str) -> impl FnMut(usize) -> Option<usize> + '_ {
    let (mut line, mut at) = (0, 0);
    move |wanted| {
        while line < wanted {
            if at >= text.len() {
                return None;
            }
            at = text[at..].find('\n').map_or(text.len(), |n| at + n + 1);
            line += 1;
        }
        (line == wanted).then_some(at)
    }
}

/// `part`, a text of a card parsed on its own, in the whole index text `whole`, where the card
/// starts at `from`.
fn moved(part: &SharedText, whole: &Arc<str>, from: usize) -> SharedText {
    if part.is_slice() {
        SharedText::slice(whole, from + part.from(), from + part.to())
    } else {
        part.clone()
    }
}

/// The node (or the edge) a 0-based line of the index text comes from: `(node id, edge id)` — the
/// node's id and "" for a node's line, "" and the edge's id for an edge label's; `None` for a line
/// of no card (the C++ gives "" for both).
pub fn node_at_line(text: &IndexText, line: usize) -> Option<(String, String)> {
    text.segments
        .iter()
        .find(|s| line >= s.first_line && line <= s.last_line)
        .map(|s| (s.node_id.clone(), s.edge_id.clone()))
}

/// A canvas file with each text node's text passed through `text` and each file path (file nodes,
/// groups' backgrounds) through `path` (return the argument for no change); every other byte kept.
/// Returns the file (as it is when nothing changes) and the number of paths changed; `None` when it
/// is no canvas.
pub fn rewrite_canvas(
    file_text: &str,
    text: &mut dyn FnMut(&str) -> String,
    path: &mut dyn FnMut(&str) -> String,
) -> Option<(String, usize)> {
    let mut c = read_canvas(file_text).ok()?;
    let mut changed = false;
    let mut paths = 0;
    for n in &mut c.nodes {
        if n.is_text() {
            let t = text(&n.text);
            if t != n.text {
                n.text = t;
                changed = true;
            }
        }
        if n.is_file() && !n.file.is_empty() {
            let p = path(&n.file);
            if !p.is_empty() && p != n.file {
                n.file = p;
                changed = true;
                paths += 1;
            }
        }
        if n.is_group() && !n.background.is_empty() {
            let p = path(&n.background);
            if !p.is_empty() && p != n.background {
                n.background = p;
                changed = true;
                paths += 1;
            }
        }
    }
    Some((
        if changed {
            write_canvas(&c)
        } else {
            file_text.to_owned()
        },
        paths,
    ))
}
