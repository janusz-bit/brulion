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

use brulion_markdown::{ParsedNote, VaultConfig, parse_note};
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
/// lines at its ends.
fn sanitized(text: &str) -> String {
    let mut t = text.replace("\r\n", "\n").replace('\r', "\n");
    // Blank lines at the ends go (a card's padding is no paragraph).
    let start = t.len() - t.trim_start_matches('\n').len();
    t.drain(..start);
    let end = t.trim_end_matches(['\n', ' ', '\t']).len();
    t.truncate(end);
    if t.is_empty() {
        return t;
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
    } else if math {
        t.push_str("\n$$");
    }
    if let Some(open) = t.rfind("<!--")
        && !t[open + 4..].contains("-->")
    {
        t.push_str(" -->");
    }
    t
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
    let mut add = |piece: String, node_id: &str, edge_id: &str| {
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
        });
    };
    for n in &c.nodes {
        if n.is_file() {
            if !n.file.trim().is_empty() {
                add(file_link(n.file.trim(), &n.subpath), &n.id, "");
            }
        } else if n.is_link() {
            add(url_text(&n.url), &n.id, "");
        } else if n.is_group() {
            add(brulion_qt::simplified(&n.label), &n.id, "");
            // The picture is a file of the notebook; one written by hand may be an address (as a
            // link node's) or the picture itself, which is no text to find.
            let picture = n.background.trim();
            let embedded = picture
                .get(..5)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
            if picture.contains("://") {
                add(url_text(picture), &n.id, "");
            } else if !picture.is_empty() && !embedded {
                add(file_link(picture, ""), &n.id, "");
            }
        } else {
            // Text nodes, and the text of a type Brulion does not know.
            add(sanitized(&n.text), &n.id, "");
        }
    }
    for e in &c.edges {
        add(brulion_qt::simplified(&e.label), "", &e.id);
    }
    out
}

/// [`index_text`] of a canvas file (empty for a file that is no canvas).
pub fn index_text_of_file(file_text: &str) -> IndexText {
    read_canvas(file_text)
        .map(|c| index_text(&c))
        .unwrap_or_default()
}

/// The index's ParsedNote of a canvas: `parse_note()` of its index text with everything but blocks,
/// links, headings and tags left out (no tasks, reminders, properties, frontmatter, aliases, block
/// ids, journal day); the title is the file's name without ".canvas".
pub fn index_note(path: &str, index_text: &str, config: &VaultConfig) -> ParsedNote {
    // The tasks are dropped below, so the zone their clocks would be measured in cannot matter.
    let mut note = parse_note(path, index_text, config, &jiff::tz::TimeZone::UTC);
    note.title = canvas_title(path);
    note.frontmatter.clear();
    note.properties.clear();
    note.aliases.clear();
    note.tasks.clear();
    note.reminders.clear();
    note.block_ids.clear();
    note.journal_date = None;
    for b in &mut note.blocks {
        b.task = None;
        b.reminders.clear();
        b.id.clear();
        b.properties.clear();
    }
    note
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
