//! The text of a note's QR codes (C++ `qr/qrtext.h`): what the codes of a note, or of blocks
//! copied from one, carry — the Markdown as written or the plain text "Copy as plain text" gives,
//! the title first — and that text cut into as many codes as it needs when one cannot hold it.

use brulion_markdown::{BlockDocument, BlockKind, PlainTextOptions, blocks_plain_text, top_rows};
use unicode_segmentation::UnicodeSegmentation;

/// The most codes one text is cut into: a longer text is too long for QR codes.
pub const MAX_CODES: usize = 20;

/// How a note goes into its codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextFormat {
    /// As written: a notes app on the other side (Brulion, Obsidian, Logseq) gets the note whole.
    #[default]
    Markdown,
    /// What the note shows, as "Copy as plain text" gives it (`blocks_plain_text`): for anyone
    /// else.
    PlainText,
}

/// Options of [`note_text`].
#[derive(Default)]
pub struct NoteTextOptions<'a> {
    pub format: TextFormat,
    /// The note's title, first with a blank line after it ("" for none): in Markdown a level-1
    /// heading after the YAML frontmatter and the `key:: value` page properties, in plain text
    /// the title alone. Left out when the note starts with a level-1 heading of its own
    /// ([`has_own_title`]). Line breaks in it become spaces.
    pub title: String,
    /// Plain text: the text of the block a `((id))` reference names ("" unknown: the reference
    /// stays as written).
    pub block_text: Option<&'a dyn Fn(&str) -> String>,
}

impl std::fmt::Debug for NoteTextOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NoteTextOptions")
            .field("format", &self.format)
            .field("title", &self.title)
            .field("block_text", &self.block_text.is_some())
            .finish()
    }
}

/// `text` with every line break as "\n" and without a byte order mark.
fn with_line_feeds(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

fn is_blank(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n')
}

/// `text` without the blank lines before its first line and without the blanks after its last
/// character (the indentation of the first line stays: an indented line means something).
fn trimmed_lines(text: &str) -> String {
    let b = text.as_bytes();
    let mut begin = 0;
    for (i, &c) in b.iter().enumerate() {
        if !is_blank(c) {
            break;
        }
        if c == b'\n' {
            begin = i + 1;
        }
    }
    let mut end = b.len();
    while end > begin && is_blank(b[end - 1]) {
        end -= 1;
    }
    text[begin..end].to_owned()
}

/// The first row after the frontmatter and the page properties; `doc.count()` when none.
fn first_content_row(doc: &BlockDocument) -> usize {
    (0..doc.count())
        .find(|&row| doc.at(row).kind != BlockKind::Frontmatter)
        .unwrap_or(doc.count())
}

fn starts_with_own_title(doc: &BlockDocument) -> bool {
    let row = first_content_row(doc);
    row < doc.count() && doc.at(row).kind == BlockKind::Heading && doc.at(row).heading_level == 1
}

/// Where line `line` (from 0) of `text` starts; its length past the last line.
fn offset_of_line(text: &str, line: usize) -> usize {
    let mut at = 0;
    for _ in 0..line {
        match text[at..].find('\n') {
            Some(next) => at += next + 1,
            None => return text.len(),
        }
    }
    at
}

/// A title on one line.
fn one_line(title: &str) -> String {
    title.replace(['\r', '\n'], " ").trim().to_owned()
}

/// The text of the codes of `markdown` — a note, or blocks copied from one:
///   * Markdown: the text as written, its line breaks "\n" (CRLF and CR become LF), without a
///     byte order mark, blank lines before the first line or trailing blanks;
///   * PlainText: `blocks_plain_text` of every block — no frontmatter, page properties or block
///     ids; list items with "• ", tasks with ☐ / ☑ / ☒, headings without their "#", links as their
///     labels.
///
/// "" when there is nothing to share, whatever the title: no block besides the frontmatter and
/// the page properties.
pub fn note_text(markdown: &str, options: &NoteTextOptions<'_>) -> String {
    let text = with_line_feeds(markdown);
    let doc = BlockDocument::new(&text);
    let first = first_content_row(&doc);
    if first >= doc.count() {
        return String::new();
    }
    let title = if starts_with_own_title(&doc) {
        String::new()
    } else {
        one_line(&options.title)
    };
    if options.format == TextFormat::PlainText {
        let rows: Vec<usize> = (0..doc.count()).collect();
        let plain = PlainTextOptions {
            block_text: options.block_text,
        };
        let body = trimmed_lines(&blocks_plain_text(&doc, &top_rows(&doc, &rows), &plain));
        if body.is_empty() {
            return String::new();
        }
        return if title.is_empty() {
            body
        } else {
            format!("{title}\n\n{body}")
        };
    }
    if title.is_empty() {
        return trimmed_lines(&text);
    }
    // The heading goes right before the first block: after the frontmatter and the page
    // properties, which have to stay first.
    let at = offset_of_line(&text, doc.at(first).line);
    let mut head = text[..at].to_owned();
    if !head.is_empty() && !head.ends_with('\n') {
        head.push('\n');
    }
    trimmed_lines(&format!("{head}# {title}\n\n{}", &text[at..]))
}

/// `markdown` starts with a level-1 heading of its own, after its frontmatter and page
/// properties: [`note_text`] leaves the title out.
pub fn has_own_title(markdown: &str) -> bool {
    starts_with_own_title(&BlockDocument::new(&with_line_feeds(markdown)))
}

/// The UTF-8 bytes of `text` — what its code holds.
pub fn utf8_size(text: &str) -> usize {
    text.len()
}

/// A place where a part may end: after byte `at`.
#[derive(Clone, Copy)]
struct Cut {
    at: usize,
    /// How good a place it is: 0 after a line break, 1 after a space or tab, 2 between two other
    /// characters, 3 inside a character (between the code points of one grapheme cluster).
    rank: u8,
}

/// Every place `text` may be cut, ascending; its end is one, its start is not.
fn cuts_of(text: &str) -> Vec<Cut> {
    let mut cuts = Vec::new();
    for (start, cluster) in text.grapheme_indices(true) {
        // The code points inside the cluster: places of the last resort.
        for (i, _) in cluster.char_indices().skip(1) {
            cuts.push(Cut {
                at: start + i,
                rank: 3,
            });
        }
        let rank = match cluster.chars().next_back() {
            Some('\n') => 0,
            Some(' ' | '\t') => 1,
            _ => 2,
        };
        cuts.push(Cut {
            at: start + cluster.len(),
            rank,
        });
    }
    cuts
}

/// `text` cut into parts of at most `max_bytes` UTF-8 bytes each (one code holds
/// [`crate::MAX_BYTES`]) (taken as at least 4, so that
/// any character fits), one code each: [] for "", [text] when it fits one. As few parts as hold
/// it, of about the same size: each ends after a line break near its even share, else after a
/// space or tab, else between two characters — never inside one (a letter with its combining
/// marks, an emoji sequence; inside a cluster only when the cluster alone is larger than
/// `max_bytes`). Joined, the parts are `text` again.
pub fn split_text(text: &str, max_bytes: usize) -> Vec<String> {
    let max_bytes = max_bytes.max(4);
    if text.is_empty() {
        return Vec::new();
    }
    let total = text.len();
    if total <= max_bytes {
        return vec![text.to_owned()];
    }
    let cuts = cuts_of(text);
    let mut parts = Vec::new();
    let mut start = 0; // where the next part starts, and how many bytes come before it
    let mut first = 0; // the first cut after `start`
    while total - start > max_bytes {
        let remaining = total - start;
        let count = remaining.div_ceil(max_bytes); // parts still needed, 2 or more
        let share = remaining.div_ceil(count); // their even share
        // The shortest this part may be: the rest still fits `count - 1` parts.
        let least = remaining.saturating_sub((count - 1) * max_bytes);
        // The cut of `cuts[first..]` whose part is [lo, hi] bytes long and at most `max_rank`:
        // the lowest rank, then the nearest to the even share.
        let best = |lo: usize, hi: usize, max_rank: u8| {
            let mut found: Option<(usize, u8, usize)> = None;
            for (i, cut) in cuts.iter().enumerate().skip(first) {
                let size = cut.at - start;
                if size > hi {
                    break;
                }
                if size < lo || cut.rank > max_rank {
                    continue;
                }
                let distance = size.abs_diff(share);
                if found.is_none_or(|(_, rank, d)| {
                    cut.rank < rank || (cut.rank == rank && distance < d)
                }) {
                    found = Some((i, cut.rank, distance));
                }
            }
            found.map(|(i, _, _)| i)
        };
        // Near the even share (within a quarter of it) first, then anywhere the rest still fits.
        let pick = best(
            least.max(share - share / 4),
            max_bytes.min(share + share / 4),
            2,
        )
        .or_else(|| best(least, max_bytes, 2))
        .or_else(|| best(least, max_bytes, 3))
        .unwrap_or_else(|| {
            // No cut leaves the rest that few parts (a character across the limit): the
            // longest part that fits, the rest takes one part more.
            let mut pick = first;
            let mut i = first;
            while i < cuts.len() && cuts[i].at - start <= max_bytes {
                pick = i;
                i += 1;
            }
            pick
        });
        let cut = cuts[pick];
        parts.push(text[start..cut.at].to_owned());
        start = cut.at;
        first = pick + 1;
    }
    parts.push(text[start..].to_owned());
    parts
}
