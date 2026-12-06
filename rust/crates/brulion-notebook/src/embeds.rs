//! A block placed right after (or before) the block that embeds an attachment (`embeds.h`,
//! docs/UI.md "PDF viewer": "Draw on this page" puts the new drawing under the PDF it was drawn
//! on, in a note that is not open in an editor). Pure: content in, content out — untouched bytes
//! and line endings stay as they were.
//!
//! ```text
//! insert_block_after_embed("- Wykład ![[Fizyka.pdf]]\n- Dalej\n", 0, is_fizyka, "![[Fizyka s. 4.svg]]")
//!   -> "- Wykład ![[Fizyka.pdf]]\n- ![[Fizyka s. 4.svg]]\n- Dalej\n", line 1, after_embed
//! ```

use brulion_markdown::types::{BlockKind, LinkKind};
use brulion_markdown::{BlockDocument, EditResult, extract_inline};

/// What an insertion did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EmbedInsertion {
    /// The new text (untouched bytes and line endings preserved).
    pub content: String,
    /// First line of the inserted block; `None` where the C++ has -1 (nothing was inserted).
    pub line: Option<usize>,
    /// False: no block embeds the file (any more) — appended at the end.
    pub after_embed: bool,
}

/// Block `i` of `doc` embeds an attachment `embeds_it` accepts.
fn block_embeds(doc: &BlockDocument, i: usize, embeds_it: &dyn Fn(&str) -> bool) -> bool {
    let e = doc.at(i);
    if matches!(
        e.kind,
        BlockKind::Code | BlockKind::Frontmatter | BlockKind::Rule
    ) || !e.body.contains("![")
    {
        return false;
    }
    let scan = extract_inline(&e.body, 0, 0);
    scan.links.iter().any(|link| {
        let embed = link.kind == LinkKind::Embed
            || (link.kind == LinkKind::Markdown && e.body.as_bytes().get(link.from) == Some(&b'!'));
        embed && !link.target.is_empty() && embeds_it(&link.target)
    })
}

fn insert_beside_embed(
    content: &str,
    line_hint: i64,
    embeds_it: Option<&dyn Fn(&str) -> bool>,
    block_body: &str,
    before: bool,
) -> EmbedInsertion {
    let mut out = EmbedInsertion::default();
    let mut doc = BlockDocument::new(content);
    let mut found: Option<usize> = None;
    if let Some(embeds_it) = embeds_it {
        let hinted = usize::try_from(line_hint)
            .ok()
            .and_then(|l| doc.index_at_line(l));
        match hinted {
            Some(h) if block_embeds(&doc, h, embeds_it) => found = Some(h),
            _ => {
                let mut best = i64::MAX;
                for i in 0..doc.count() {
                    let distance =
                        (i64::try_from(doc.at(i).line).unwrap_or(i64::MAX) - line_hint).abs();
                    // (Strictly nearer: on a tie the earlier block stays.)
                    if distance < best && block_embeds(&doc, i, embeds_it) {
                        best = distance;
                        found = Some(i);
                    }
                }
            }
        }
    }
    let edit: EditResult = if let Some(found) = found {
        let list_item = doc.at(found).kind == BlockKind::ListItem;
        let depth = if list_item { doc.at(found).depth } else { 0 };
        let mut edit = doc.insert_after(Some(found), block_body, depth, list_item);
        out.after_embed = true;
        if before && let Some(focus) = edit.focus.filter(|&f| f < doc.count()) {
            edit = doc.move_up(focus);
        }
        edit
    } else {
        let last = doc.count().checked_sub(1);
        let list_item = last.is_none_or(|l| doc.at(l).kind == BlockKind::ListItem);
        doc.insert_after(last, block_body, 0, list_item)
    };
    out.content = doc.text();
    if let Some(focus) = edit.focus.filter(|&f| f < doc.count()) {
        out.line = Some(doc.at(focus).line);
    }
    out
}

/// `block_body` (e.g. "![[Wykład 3 s. 4.svg]]") as a block of its own right after the block that
/// embeds the attachment — `embeds_it(target)` decides for each `![[…]]` / `![…](…)` target of a
/// block (as the parser reads it: fragments such as `#page=3` split off, a Markdown destination
/// percent-decoded): the block at `line_hint` when it still embeds it, else the nearest such block
/// (ties: the earlier one), else appended after the last block. The new block takes the style of
/// the one it follows: after a list item a list item at the same depth (in an ordered list the
/// later items are numbered on, as the editor's Enter does), after any other block a paragraph
/// (after a paragraph or a quote a blank line between them; a heading needs none). Appended: a
/// list item after a list, else a paragraph; an empty note gets a list item. Embeds inside code
/// blocks and the frontmatter never count (nor inside inline code or formulas).
pub fn insert_block_after_embed(
    content: &str,
    line_hint: i64,
    embeds_it: Option<&dyn Fn(&str) -> bool>,
    block_body: &str,
) -> EmbedInsertion {
    insert_beside_embed(content, line_hint, embeds_it, block_body, false)
}

/// The same right before that block (the drawing editor's "Previous PDF page" puts the drawing
/// of the previous page above the current one's): inserted after it as above, then moved above it
/// (the block with its children swapped with the new one); with no block embedding it, appended as
/// above (`after_embed` false).
pub fn insert_block_before_embed(
    content: &str,
    line_hint: i64,
    embeds_it: Option<&dyn Fn(&str) -> bool>,
    block_body: &str,
) -> EmbedInsertion {
    insert_beside_embed(content, line_hint, embeds_it, block_body, true)
}
