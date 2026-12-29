//! BlockDocument — the editable model behind the block editor (`blockdocument.h`; docs/UI.md "The
//! block editor").
//!
//! A note is a flat list of blocks in document order: every list item (at any depth) is a block,
//! and every other top-level block (paragraph, heading, code, table, quote, callout, rule, HTML,
//! frontmatter) is a block of depth 0 with an empty prefix. A callout or quote is one block
//! together with everything inside it. Each block owns a contiguous range of lines: its own text
//! (`prefix` + `body`) and the blank lines after it (`trailing`).
//!
//! Empty paragraphs (blank blocks: Enter at the start of a paragraph, a document's last empty
//! paragraph) exist only in memory: in the text they are blank lines, which a re-read puts into
//! the blank lines of the block before. [`BlockDocument::blank_blocks`] /
//! [`BlockDocument::restore_blank_blocks`] carry them across a re-read of the same text.
//!
//! Round trip: `to_string()` reproduces the original content byte for byte when nothing changed
//! (any mix of blocks, tabs/spaces/numbering, CRLF, BOM, missing final newline). Operations
//! rewrite only the blocks they touch; everything else keeps its exact bytes. The only edits to
//! neighbours are the ones Markdown needs to keep the structure: a blank line between blocks that
//! would otherwise merge (e.g. a paragraph inserted after a list item), renumbering of an affected
//! ordered list (an item whose number gets a digit more or less takes its other lines along, and
//! its children when other Markdown readers would no longer see them as such), the final line break
//! when the last block changes, removing the indentation of a non-list block that follows a list
//! item (it would continue the item), the indentation of a list that would come under the item now
//! before it (a block that Tab or `convert_to_list` made an item; one moved there, when the list
//! stands four columns in or more), a blank line before a `---` rule that becomes the first line
//! (it would open YAML frontmatter), a line that closes the fenced code a list item leaves open,
//! when the code would go on into the blocks after it, and a blank line after a block with a `$$`
//! line that opens a display formula it does not close, when a later line that is only `$$` would
//! close it.
//!
//! Every operation returns an [`EditResult`]: ordered row changes (for a list model's begin/end
//! calls) plus a suggested focus block and caret position. Folding is device-local and not part of
//! the document; operations that depend on it take a `collapsed` flag.
//!
//! Versions and undo: block uids are unique in the process (an `AtomicU64`; a copy of a document
//! shares them), so a block keeps its identity across documents. [`BlockDocument::version`] is a
//! cheap snapshot (each block's uid and exact text, shared with the document through `Arc<str>`);
//! [`BlockDocument::diff_from`] after an edit is a [`Delta`] — the smallest run of blocks that
//! differs, a block in both versions with only its changed range of text. An undo step keeps that
//! delta: [`BlockDocument::revert`] / [`BlockDocument::reapply`] turn the document into the other
//! version exactly (text, empty paragraphs, uids), parsing only the blocks the step changes.
//! [`BlockDocument::composed`] joins two consecutive deltas (typing).
//!
//! Typing: every operation ends with the normalisations above over the whole document. `set_body`
//! therefore remembers the block it has just normalised around; the next `set_body` of that block
//! that leaves its kind and list marker alone changes the block only
//! ([`BlockDocument::is_typing_in`], [`BlockDocument::set_typing_shortcut`]) — with the same result
//! as the long way.
//!
//! # Differences from the C++
//!
//! * Body positions (a split's cursor, a result's caret) are byte offsets of the body; a cursor
//!   inside a character is moved back to its start.
//! * Indices are `usize`; the C++'s `-1` is `None` (`insert_after(None, …)` inserts at the start,
//!   a result's focus / cursor `None` keeps the current one, `parent` `None` is top level). An
//!   index out of range changes nothing, as in the C++.
//! * [`Delta::size`] counts bytes (the C++: UTF-16 units).
//! * `revert` / `reapply` return `None` where the C++ sets `*ok` to false.
//! * An indent, an outdent, a move, a block made a list item and a list item made a paragraph write
//!   the C++'s indentation only where it reads back as the outline shown; else the lines go by
//!   their columns (`keep_outline`).
//! * The first child of an item stands where every Markdown reader sees a child (`child_indent`;
//!   the C++: one step of the note further in), and it stays one when the number above it gets a
//!   digit more or less.
//! * Code that a list item leaves open never takes in the blocks after it: the text has a line that
//!   closes it (`close_fences`). The line is none of the block's own: its body and
//!   [`BlockDocument::block_source`] stay as they were written, so an editor in which the code is
//!   still being typed shows what was typed.
//! * `adopt_uids` does not assert that uids stay unique (the C++ does in debug builds).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock};

use brulion_text::{Eol, Line, detect_eol, split_lines};
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::edit;
use crate::frontmatter::find_frontmatter;
use crate::lines::{
    OpenForComments, chars_for_columns, columns_of, comment_ranges_behind, doc_comment_ranges,
    indent_of, is_blank, is_space_or_tab, mask_ranges,
};
use crate::parse::parse_note_of;
use crate::structure::{
    LineRole, ListMarker, OwnLine, Structure, StructureOptions, UnclosedFence, match_list_marker,
    parse_part, parse_structure, pre_order, text_columns,
};
use crate::tasks::{TaskMarkerKind, keyword_for, match_task_marker};
use crate::types::{BlockKind, ParsedNote, TaskStatus, VaultConfig};

const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// From this column on a top-level list item is code to other Markdown readers.
const CODE_COLUMN: usize = 4;

/// One block (one row of the block editor).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BlockEntry {
    /// Unique in the process (survives moves; undo / redo restore the uids of the blocks they
    /// bring back; a copy of the document shares them).
    pub uid: u64,
    pub kind: BlockKind,
    /// Indentation + list marker + spacing ("\t- ", "  1. "); "" for non-list blocks.
    pub prefix: String,
    /// Editable text without the prefix, lines joined by "\n"; list item continuation lines
    /// without their indentation.
    pub body: String,
    /// Outline depth (list nesting); 0 for non-list blocks.
    pub depth: usize,
    /// Index of the parent list item, `None` for top-level blocks.
    pub parent: Option<usize>,
    pub heading_level: usize,
    /// Fenced code language ("calc", "query", …).
    pub lang: String,
    pub task_status: Option<TaskStatus>,
    /// `^id` / `id::` of the block, empty if none.
    pub block_id: String,
    /// Blank lines after the block, verbatim (kept for the round trip).
    pub trailing: Arc<str>,
    /// First document line of the block in the current text.
    pub line: usize,
}

/// What kind of row change a [`BlockChange`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockChangeType {
    /// Rows `[first, first + count)` were removed.
    Removed,
    /// Rows `[first, first + count)` moved before row `destination` (beginMoveRows convention).
    Moved,
    /// Rows `[first, first + count)` were inserted.
    Inserted,
    /// Rows `[first, first + count)` changed their data.
    Changed,
}

/// One step of the row changes made by an operation. Steps are applied in order; each step's
/// indices refer to the rows as they are after the previous steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockChange {
    pub kind: BlockChangeType,
    pub first: usize,
    pub count: usize,
    /// Moves only.
    pub destination: Option<usize>,
}

impl BlockChange {
    fn new(kind: BlockChangeType, first: usize, count: usize) -> Self {
        BlockChange {
            kind,
            first,
            count,
            destination: None,
        }
    }
}

/// What an operation changed and where the caret should go.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditResult {
    /// Empty when nothing changed.
    pub changes: Vec<BlockChange>,
    /// Block that should hold the caret, `None` = keep the current one.
    pub focus: Option<usize>,
    /// Caret position (byte offset) in that block's body, `None` = keep / end.
    pub cursor: Option<usize>,
}

impl EditResult {
    pub fn changed(&self) -> bool {
        !self.changes.is_empty()
    }

    fn focus_only(focus: Option<usize>) -> Self {
        EditResult {
            focus,
            ..EditResult::default()
        }
    }
}

/// Rows `[first, first + count)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowRange {
    pub first: usize,
    pub count: usize,
}

impl RowRange {
    /// The last row (`count` is at least 1 for a range a document returns).
    pub fn last(&self) -> usize {
        self.first + self.count - 1
    }
}

/// An empty paragraph (a blank block) of a document: its first line ([`BlockEntry::line`]) and how
/// many lines it spans (more than one with line breaks typed into it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlankBlock {
    pub line: usize,
    pub lines: usize,
}

/// Result of `ensure_block_id` ([`BlockDocument::apply_block_id`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BlockIdResult {
    /// Empty when the block cannot carry an id.
    pub id: String,
    /// The change when an id had to be added.
    pub edit: EditResult,
}

/// A fenced code block's lines without its fences ([`BlockEntry::body`] keeps them: "```text" …
/// "```"; an unclosed block: to its end; a body without fences as it is).
pub fn fenced_code(body: &str) -> String {
    // `^\s*(```|~~~)` (PCRE's `\s` without Unicode properties: ASCII white space).
    fn is_fence(line: &str) -> bool {
        let t = line.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
        t.starts_with("```") || t.starts_with("~~~")
    }
    let mut lines: Vec<&str> = body.split('\n').collect();
    if lines.first().is_some_and(|l| is_fence(l)) {
        lines.remove(0);
    }
    if lines.last().is_some_and(|l| is_fence(l)) {
        lines.pop();
    }
    lines.join("\n")
}

// --- versions and deltas -------------------------------------------------------------------------

/// The parts of a document outside its blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockEdges {
    bom: bool,
    leading: String,
    eol: Eol,
    final_newline: bool,
}

/// What a version keeps of one block: its identity and exact text (everything else is derived).
#[derive(Debug, Clone)]
struct BlockSource {
    uid: u64,
    own: Arc<str>,
    closing: Arc<str>,
    eol: Eol,
    trailing: Arc<str>,
}

#[derive(Debug)]
struct BlockVersionData {
    blocks: Vec<BlockSource>,
    edges: BlockEdges,
}

/// A block in both versions of a delta. Index v of each array is a version (0 older, 1 newer):
/// its own text differs in `[from, from + text[v].len())` (empty texts when only the block's
/// place, closing line, terminator or blank lines changed); `size` is the size of the whole own
/// text.
#[derive(Debug, Clone)]
struct BlockOwnEdit {
    from: usize,
    text: [String; 2],
    size: [usize; 2],
    closing: [Arc<str>; 2],
    eol: [Eol; 2],
    trailing: [Arc<str>; 2],
}

/// One version's side of a delta.
#[derive(Debug, Clone)]
struct BlockDeltaSide {
    /// Blocks of the whole document.
    count: usize,
    edges: BlockEdges,
    /// The run's uids in order (from [`BlockDeltaData::first`]).
    run: Vec<u64>,
    /// Blocks of the run that the other version does not have.
    only: BTreeMap<u64, BlockSource>,
}

#[derive(Debug)]
struct BlockDeltaData {
    /// The run's first block (the same index in both versions).
    first: usize,
    side: [BlockDeltaSide; 2],
    both: BTreeMap<u64, BlockOwnEdit>,
}

/// The document's blocks at one moment — their uids and exact text, and the document's edges —
/// to diff against after an edit ([`BlockDocument::diff_from`]). Taking one costs a reference
/// count per block string, no copy of text.
#[derive(Debug, Clone, Default)]
pub struct Version {
    d: Option<Arc<BlockVersionData>>,
}

impl Version {
    pub fn is_null(&self) -> bool {
        self.d.is_none()
    }
}

/// What an edit changed: the smallest run of blocks that differs between two versions (uid or
/// text: own lines, closing line, line terminator, blank lines after), the document's edges in
/// both (BOM, leading blank lines, line terminator, final newline) and the block counts. A block in
/// both versions keeps only the changed range of its text, a block in one of them its whole text —
/// what an undo step keeps instead of the page.
#[derive(Debug, Clone, Default)]
pub struct Delta {
    d: Option<Arc<BlockDeltaData>>,
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        match &self.d {
            None => true,
            Some(d) => {
                d.side[0].run.is_empty()
                    && d.side[1].run.is_empty()
                    && d.side[0].edges == d.side[1].edges
            }
        }
    }

    /// Bytes held (the C++: characters).
    pub fn size(&self) -> usize {
        let Some(d) = &self.d else {
            return 0;
        };
        let mut n = 0;
        for side in &d.side {
            for b in side.only.values() {
                n += b.own.len() + b.closing.len() + b.eol.as_str().len() + b.trailing.len();
            }
        }
        for e in d.both.values() {
            n += e.text[0].len() + e.text[1].len();
            if !same_text(&e.closing[0], &e.closing[1]) {
                n += e.closing[0].len() + e.closing[1].len();
            }
            if e.eol[0] != e.eol[1] {
                n += e.eol[0].as_str().len() + e.eol[1].as_str().len();
            }
            if !same_text(&e.trailing[0], &e.trailing[1]) {
                n += e.trailing[0].len() + e.trailing[1].len();
            }
        }
        if d.side[0].edges != d.side[1].edges {
            for side in &d.side {
                n += if side.edges.bom {
                    BYTE_ORDER_MARK.len_utf8()
                } else {
                    0
                } + side.edges.leading.len()
                    + side.edges.eol.as_str().len();
            }
        }
        n
    }
}

/// Block uids are unique in the process: an undo step brings blocks back with their uids, and a
/// model that replaces its content gives the blocks it keeps their old uids.
fn next_uid() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Equal strings, decided by their shared data first (the untouched blocks of two versions share
/// their strings).
fn same_text(a: &Arc<str>, b: &Arc<str>) -> bool {
    Arc::ptr_eq(a, b) || a == b
}

fn same_source(a: &BlockSource, b: &BlockSource) -> bool {
    a.uid == b.uid
        && same_text(&a.own, &b.own)
        && same_text(&a.closing, &b.closing)
        && a.eol == b.eol
        && same_text(&a.trailing, &b.trailing)
}

/// The lengths of the common prefix and suffix of two strings (not overlapping), on character
/// boundaries.
fn common_ends(a: &str, b: &str) -> (usize, usize) {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let max = x.len().min(y.len());
    let mut p = 0;
    while p < max && x[p] == y[p] {
        p += 1;
    }
    let mut s = 0;
    while s < max - p && x[x.len() - 1 - s] == y[y.len() - 1 - s] {
        s += 1;
    }
    // The prefixes are the same bytes, so a boundary of one is a boundary of the other (and so
    // for the suffixes).
    while !a.is_char_boundary(p) {
        p -= 1;
    }
    while !a.is_char_boundary(a.len() - s) {
        s -= 1;
    }
    (p, s)
}

/// The delta between two runs of blocks that start at block `first` of their versions (the
/// blocks before and after the runs are the same in both); equal blocks at the ends of the runs
/// are left out of it.
fn diff_runs(
    first: usize,
    older: &[BlockSource],
    newer: &[BlockSource],
    counts: [usize; 2],
    edges: [BlockEdges; 2],
) -> BlockDeltaData {
    let max = older.len().min(newer.len());
    let mut p = 0;
    while p < max && same_source(&older[p], &newer[p]) {
        p += 1;
    }
    let mut s = 0;
    while s < max - p && same_source(&older[older.len() - 1 - s], &newer[newer.len() - 1 - s]) {
        s += 1;
    }
    let [older_edges, newer_edges] = edges;
    let mut side0 = BlockDeltaSide {
        count: counts[0],
        edges: older_edges,
        run: Vec::new(),
        only: BTreeMap::new(),
    };
    let mut side1 = BlockDeltaSide {
        count: counts[1],
        edges: newer_edges,
        run: Vec::new(),
        only: BTreeMap::new(),
    };
    let mut both: BTreeMap<u64, BlockOwnEdit> = BTreeMap::new();
    let in_newer: BTreeMap<u64, usize> = (p..newer.len() - s).map(|k| (newer[k].uid, k)).collect();
    for o in &older[p..older.len() - s] {
        side0.run.push(o.uid);
        let Some(&found) = in_newer.get(&o.uid) else {
            side0.only.insert(o.uid, o.clone());
            continue;
        };
        let n = &newer[found];
        let mut e = BlockOwnEdit {
            from: 0,
            text: [String::new(), String::new()],
            size: [o.own.len(), n.own.len()],
            closing: [o.closing.clone(), n.closing.clone()],
            eol: [o.eol, n.eol],
            trailing: [o.trailing.clone(), n.trailing.clone()],
        };
        if !same_text(&o.own, &n.own) {
            let (cp, cs) = common_ends(&o.own, &n.own);
            e.from = cp;
            e.text = [
                o.own[cp..o.own.len() - cs].to_string(),
                n.own[cp..n.own.len() - cs].to_string(),
            ];
        }
        both.insert(o.uid, e);
    }
    for b in &newer[p..newer.len() - s] {
        side1.run.push(b.uid);
        if !both.contains_key(&b.uid) {
            side1.only.insert(b.uid, b.clone());
        }
    }
    BlockDeltaData {
        first: first + p,
        side: [side0, side1],
        both,
    }
}

/// The run of version `to` of a delta from the run of version `from` (`run`: its blocks as they
/// are); `None` when `run` is not exactly that version's run (other uids, order or text).
fn convert_run(
    d: &BlockDeltaData,
    from: usize,
    to: usize,
    run: &[BlockSource],
) -> Option<Vec<BlockSource>> {
    let have = &d.side[from];
    if run.len() != have.run.len() {
        return None;
    }
    // Blocks in both versions: their index in `run`.
    let mut kept: BTreeMap<u64, usize> = BTreeMap::new();
    for (k, b) in run.iter().enumerate() {
        if b.uid != have.run[k] {
            return None;
        }
        if let Some(only) = have.only.get(&b.uid) {
            if !same_source(only, b) {
                return None;
            }
            continue;
        }
        let e = d.both.get(&b.uid)?;
        let text = &e.text[from];
        if b.own.len() != e.size[from]
            || b.own.get(e.from..e.from + text.len()) != Some(text.as_str())
            || b.closing != e.closing[from]
            || b.eol != e.eol[from]
            || b.trailing != e.trailing[from]
        {
            return None;
        }
        kept.insert(b.uid, k);
    }
    let want = &d.side[to];
    let mut out = Vec::with_capacity(want.run.len());
    for uid in &want.run {
        if let Some(only) = want.only.get(uid) {
            out.push(only.clone());
            continue;
        }
        let e = d.both.get(uid)?;
        let b = &run[*kept.get(uid)?];
        let mut t = BlockSource {
            uid: *uid,
            own: b.own.clone(),
            closing: e.closing[to].clone(),
            eol: e.eol[to],
            trailing: e.trailing[to].clone(),
        };
        if e.text[from] != e.text[to] {
            let mut own = String::with_capacity(b.own.len() + e.text[to].len());
            own.push_str(&b.own[..e.from]);
            own.push_str(&e.text[to]);
            own.push_str(&b.own[e.from + e.text[from].len()..]);
            t.own = Arc::from(own);
        }
        out.push(t);
    }
    Some(out)
}

// --- text helpers --------------------------------------------------------------------------------

fn ends_with_eol(s: &str) -> bool {
    s.ends_with('\n') || s.ends_with('\r')
}

/// Only spaces, tabs and line breaks (blank lines).
fn is_blank_lines(s: &str) -> bool {
    s.bytes()
        .all(|c| c == b'\n' || c == b'\r' || is_space_or_tab(c))
}

/// "\n", "\r\n" and a lone "\r" each end a line: every '\n' and every '\r', less the '\r' right
/// before a '\n'.
fn count_line_breaks(s: &str) -> usize {
    let b = s.as_bytes();
    let mut line_feeds = 0;
    let mut carriage_returns = 0;
    for &c in b {
        line_feeds += usize::from(c == b'\n');
        carriage_returns += usize::from(c == b'\r');
    }
    if carriage_returns == 0 {
        return line_feeds;
    }
    let pairs = b.windows(2).filter(|w| w == b"\r\n").count();
    line_feeds + carriage_returns - pairs
}

/// The first lines of the blocks: top-level blocks and list items nested in top-level lists
/// (callouts and quotes are one block with everything inside them).
fn block_starts(st: &Structure<'_>) -> Vec<usize> {
    let mut included = vec![false; st.nodes.len()];
    let mut starts: Vec<usize> = Vec::new();
    for (n, parent) in pre_order(st) {
        let node = &st.nodes[n];
        let list_child = parent.is_some_and(|p| {
            node.kind == BlockKind::ListItem
                && st.nodes[p].kind == BlockKind::ListItem
                && included[p]
        });
        if parent.is_none() || list_child {
            included[n] = true;
            starts.push(node.line);
        }
    }
    starts.sort_unstable();
    starts.dedup();
    starts
}

/// "\r\n" and "\r" become "\n".
fn normalize_newlines(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
}

/// The line terminator of a block's lines: the first one inside its text `own`, else `after` (the
/// one after the block), else `document` (the document's).
fn lines_eol(own: &str, after: Eol, document: Eol) -> Eol {
    let b = own.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'\n' {
            return Eol::Lf;
        }
        if c == b'\r' {
            return if b.get(i + 1) == Some(&b'\n') {
                Eol::CrLf
            } else {
                Eol::Cr
            };
        }
    }
    if after.is_none() { document } else { after }
}

/// The first line of `s`, without its terminator.
fn first_line(s: &str) -> &str {
    match s.find(['\n', '\r']) {
        Some(i) => &s[..i],
        None => s,
    }
}

fn join_line_range(lines: &[Line<'_>], from: usize, to: usize, with_last_eol: bool) -> String {
    let mut out = String::new();
    for (k, l) in lines.iter().enumerate().take(to).skip(from) {
        out.push_str(l.text);
        if k + 1 < to || with_last_eol {
            out.push_str(l.eol.as_str());
        }
    }
    out
}

/// A prefix that can be followed by text ("-" -> "- ").
fn spaced_prefix(prefix: &str) -> Cow<'_, str> {
    if prefix.is_empty() || prefix.ends_with([' ', '\t']) {
        Cow::Borrowed(prefix)
    } else {
        Cow::Owned(format!("{prefix} "))
    }
}

/// The list marker of a (possibly unspaced) prefix such as "- ", "  3. " or "-".
fn marker_of_prefix(prefix: &str) -> Option<ListMarker> {
    let probe = format!("{}x", spaced_prefix(prefix));
    match_list_marker(&probe)
}

/// The marker ("10.") of a list item with these lines.
fn marker_of(own: &str) -> Option<&str> {
    match_list_marker(first_line(own)).map(|lm| &own[lm.marker_from..lm.marker_end])
}

/// A list item's lines with another marker.
fn with_marker(own: &str, marker: &str) -> String {
    match match_list_marker(first_line(own)) {
        Some(lm) => format!(
            "{}{marker}{}",
            &own[..lm.marker_from],
            &own[lm.marker_end..]
        ),
        None => own.to_string(),
    }
}

/// The column other Markdown readers take a list item's text to begin at: where it stands, but
/// right behind the marker when it is five columns or more away from it (it is code then).
fn text_column(lm: &ListMarker) -> usize {
    let marker_end = lm.indent.col + (lm.marker_end - lm.marker_from);
    if lm.content_col > marker_end + CODE_COLUMN {
        marker_end + 1
    } else {
        lm.content_col
    }
}

/// Where a list item stands: the column of its marker, and the one its text begins at
/// ([`text_column`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    marker: usize,
    text: usize,
}

impl Place {
    /// Of the list item with this first line.
    fn of(first: &str) -> Option<Place> {
        match_list_marker(first).map(|lm| Place {
            marker: lm.indent.col,
            text: text_column(&lm),
        })
    }

    /// How many columns a line of the item's text at column `col` goes (or fenced `code` that
    /// opens there) when the item goes `to` another place: as many as the text does. What stands
    /// before the text goes with the marker, at most up to the text; code there goes further in
    /// with the text all the same, or its lines would lose indentation to it.
    fn goes_by(self, to: Place, col: usize, code: bool) -> isize {
        let by_text = to.text as isize - self.text as isize;
        if col >= self.text {
            return by_text;
        }
        let by_marker = to.marker as isize - self.marker as isize;
        let by = if code {
            by_marker.max(by_text)
        } else {
            by_marker
        };
        let col = col as isize;
        (col + by).clamp(to.marker as isize + 1, to.text as isize) - col
    }
}

/// Is an item at column `col` a child to every Markdown reader when its parent's text begins at
/// `text_col`? (Brulion asks only that it is deeper than the parent's marker. To others it is no
/// child before the text, and code from the fourth column behind it on.)
fn is_child_column(col: usize, text_col: usize) -> bool {
    (text_col..text_col + CODE_COLUMN).contains(&col)
}

/// Indentation for continuation lines derived from a list prefix: "\t- " -> "\t  ".
fn default_cont_indent(prefix: &str) -> String {
    let mut out = String::new();
    for c in spaced_prefix(prefix).chars() {
        if c == ' ' || c == '\t' {
            out.push(c);
        } else {
            out.extend(std::iter::repeat_n(' ', c.len_utf16()));
        }
    }
    out
}

/// The task marker that a new block continuing `body` starts with ("[ ] ", "TODO ", "").
fn task_continuation(body: &str) -> String {
    let Some(marker) = match_task_marker(body, 0) else {
        return String::new();
    };
    if marker.kind == TaskMarkerKind::Checkbox {
        return "[ ] ".to_string();
    }
    keyword_for(TaskStatus::Todo, &marker.marker) + " "
}

fn trim_start_blanks(s: &str) -> &str {
    &s[indent_of(s).chars..]
}

fn leading_blanks(s: &str) -> &str {
    &s[..indent_of(s).chars]
}

/// A non-list block's text as a top-level list item: "- " before its first line, two spaces
/// before the others (blank lines stay as they are). The indentation of the first line goes, and as
/// much of the others': code counts its lines' from the line that opens it.
fn as_list_item(own: &str) -> String {
    let mut out = String::with_capacity(own.len() + 8);
    let first = indent_of(own).col;
    for (k, l) in split_lines(own).iter().enumerate() {
        if k == 0 {
            out.push_str("- ");
            out.push_str(trim_start_blanks(l.text));
        } else if is_blank(l.text) {
            out.push_str(l.text);
        } else {
            out.push_str("  ");
            out.push_str(&behind(l.text, first));
        }
        out.push_str(l.eol.as_str());
    }
    out
}

/// Re-indent one line from indentation `from` to `to` (visual delta for other indentation).
fn reindent_line(line: &str, from: &str, to: &str) -> String {
    if let Some(rest) = line.strip_prefix(from) {
        return format!("{to}{rest}");
    }
    let delta = columns_of(to) as isize - columns_of(from) as isize;
    if delta > 0 {
        return match to.strip_prefix(from) {
            Some(extra) => format!("{extra}{line}"),
            None => format!("{}{line}", " ".repeat(delta as usize)),
        };
    }
    if delta < 0 {
        return line[chars_for_columns(line, delta.unsigned_abs())..].to_string();
    }
    line.to_string()
}

/// reindent_line() for every line of a block that is not blank.
fn reindent(own: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(own.len() + 8);
    for l in split_lines(own) {
        if is_blank(l.text) {
            out.push_str(l.text);
        } else {
            out.push_str(&reindent_line(l.text, from, to));
        }
        out.push_str(l.eol.as_str());
    }
    out
}

/// A line without its first `columns` columns of indentation, as Markdown takes the indentation of
/// the line that opens fenced code off the others: what a tab across them is worth behind them
/// stays, as spaces.
fn behind(line: &str, columns: usize) -> String {
    let ws = &line[..chars_for_columns(line, columns)];
    let rest = columns_of(ws).saturating_sub(columns);
    format!("{}{}", " ".repeat(rest), &line[ws.len()..])
}

/// The lines of a block without the indentation of its first one.
fn unindent(own: &str) -> String {
    let columns = indent_of(own).col;
    let mut out = String::with_capacity(own.len());
    for l in split_lines(own) {
        if is_blank(l.text) {
            out.push_str(l.text);
        } else {
            out.push_str(&behind(l.text, columns));
        }
        out.push_str(l.eol.as_str());
    }
    out
}

/// Lines written anew, with the line breaks of the block `own` whose lines they are (more of them
/// can follow).
fn with_line_breaks(lines: &[String], own: &str) -> String {
    let mut out = String::with_capacity(own.len() + 8);
    for (line, l) in lines.iter().zip(split_lines(own)) {
        out.push_str(line);
        out.push_str(l.eol.as_str());
    }
    out
}

/// The indentation that puts another line where the text of `line` is, behind its list marker.
fn text_indent(line: &str) -> String {
    match match_list_marker(line) {
        Some(lm) => default_cont_indent(&line[..lm.content_start]),
        None => leading_blanks(line).to_string(),
    }
}

/// Gives the fenced code in `now`, the last lines of `read` at other places, the indentation it
/// had: to every Markdown reader that begins at the column of the line that opens the code. (A tab
/// is worth another number of columns there, and lines before an item's text and behind it can have
/// gone different ways.) Where code that an item left open goes on over an ancestor's text now, that
/// text stays in the item, too. `open`: the list items that are open where `now` begins, by the
/// columns of their markers, outermost first.
fn keep_code(read: &Structure<'_>, now: &mut [String], mut open: Vec<usize>) {
    if !read.content.contains("```") && !read.content.contains("~~~") {
        return;
    }
    let mut lines: Vec<(usize, LineRole, usize)> = Vec::with_capacity(read.lines.len());
    for (n, node) in read.nodes.iter().enumerate() {
        lines.extend(node.own.iter().map(|own| (own.view.line, own.role, n)));
    }
    lines.sort_unstable_by_key(|&(line, ..)| line);
    let before = read.lines.len() - now.len();
    let mut code: Option<(usize, usize, String)> = None; // whose it is, and where it began
    let mut goes_on: Option<String> = None; // where code began that goes on over other text now
    for (line, role, n) in lines.into_iter().filter(|&(line, ..)| line >= before) {
        let (was, goes) = (read.lines[line].text, &mut now[line - before]);
        let first = read.nodes[n].kind == BlockKind::ListItem && read.nodes[n].line == line;
        if first {
            (code, goes_on) = (None, None);
        } else if !is_blank(was) {
            let marker = open.last().copied();
            let is_behind = |line: &str| marker.is_none_or(|marker| indent_of(line).col > marker);
            let left_open = code.as_ref().filter(|(owner, ..)| *owner != n);
            if let Some((_, _, to)) = left_open.filter(|_| is_behind(goes)) {
                goes_on = Some(to.clone());
            }
            // (A lazy line or one that closed the ancestor's code ends that code there.)
            if let Some(to) = goes_on.as_ref().filter(|_| !is_behind(goes)) {
                *goes = format!("{to}{}", trim_start_blanks(goes));
            }
        }
        let col = indent_of(goes).col;
        let of_code = code.as_ref().filter(|(owner, ..)| *owner == n);
        match (role, of_code) {
            (LineRole::Fence, Some(_)) => code = None,
            _ if is_blank(was) => {}
            (LineRole::Code, Some((_, from, to))) => {
                let text = behind(was, *from);
                // (A line that is not behind the item's marker ends the item's code.)
                let marker = open.last().copied();
                if marker.is_some_and(|marker| col <= marker)
                    || behind(goes, columns_of(to)) != text
                {
                    // As far before the line that opens the code as it was.
                    let before = from.saturating_sub(indent_of(was).col);
                    let least = marker.map_or(0, |marker| marker + 1);
                    let col = columns_of(to).saturating_sub(before).max(least);
                    let to = &to[..chars_for_columns(to, col)];
                    *goes = if columns_of(to) == col {
                        format!("{to}{text}")
                    } else {
                        format!("{}{text}", " ".repeat(col))
                    };
                }
            }
            _ => {
                // The items it does not stand behind end here. (Text before all of them is lazy.)
                let stands_behind = open.partition_point(|&marker| marker < col);
                if first || stands_behind > 0 || role == LineRole::Fence {
                    open.truncate(stands_behind);
                }
                if first {
                    open.push(col);
                }
                if role == LineRole::Fence {
                    code = Some((n, columns_of(&text_indent(was)), text_indent(goes)));
                }
            }
        }
    }
}

/// Whitespace up to column `want` for a line whose own is `ws`, when the item it belongs to goes
/// from indentation `from` to `to`: the line's own where that gives the column, else `to` filled
/// up with spaces. (A tab covers the columns left to its tab stop: behind other spaces, or
/// dropped whole, it is worth another number of them.)
fn indent_to(want: usize, ws: &str, from: &str, to: &str) -> String {
    let moved = ws.strip_prefix(from).map(|rest| format!("{to}{rest}"));
    let cut = columns_of(from).saturating_sub(columns_of(to));
    let kept = &ws[chars_for_columns(ws, cut)..];
    let fits = [ws, moved.as_deref().unwrap_or(ws), kept]
        .into_iter()
        .find(|s| columns_of(s) == want);
    if let Some(fits) = fits {
        return fits.to_string();
    }
    let base = if columns_of(to) <= want { to } else { "" };
    format!("{base}{}", " ".repeat(want - columns_of(base)))
}

/// The first line of a list item behind indentation `ws`, its text as far behind the marker as it
/// was: a tab between them can be worth another number of columns there.
fn item_line_at(first: &str, ws: &str) -> String {
    let now = format!("{ws}{}", trim_start_blanks(first));
    let markers = match_list_marker(first).zip(match_list_marker(&now));
    let Some((was, is)) = markers else {
        return now;
    };
    let width = was.content_col - was.indent.col;
    if is.content_col - is.indent.col == width {
        return now;
    }
    let blanks = " ".repeat(width - (was.marker_end - was.marker_from));
    format!(
        "{}{blanks}{}",
        &now[..is.marker_end],
        &now[is.content_start..]
    )
}

/// The first of a list item's own lines that is an ancestor's text, shown as this block's last
/// lines: on its own the block ends before it.
fn ancestors_text(own: &str) -> Option<usize> {
    let marker_col = indent_of(own).col;
    let shallow = |l: &Line<'_>| !is_blank(l.text) && indent_of(l.text).col <= marker_col;
    if !split_lines(own)[1..].iter().any(shallow) {
        return None;
    }
    // (It starts with a list item: no frontmatter, no page properties.)
    let read = block_starts(&parse_structure(own, StructureOptions::default()));
    read.get(1).copied()
}

/// A list item's own lines with its marker behind indentation `to`. The lines after the first go
/// by their columns: text at the item's text column stays there, and what stands behind that column
/// is the text's (a tab of code). A line before it goes deeper with the item and otherwise stays,
/// but never behind that column. The lines of an ancestor's text keep their places to each other
/// and stay in the list (deeper than `root`, the column of its outermost item; it was `root_was`).
fn place_item(own: &str, to: &str, root: usize, root_was: Option<usize>) -> String {
    let first = format!("{to}{}", trim_start_blanks(first_line(own)));
    let first = first.as_str();
    let lines = split_lines(own);
    let Some(old) = match_list_marker(lines[0].text) else {
        return own.to_string();
    };
    let (from, to) = (leading_blanks(own), leading_blanks(first));
    let text_col = match_list_marker(first).map_or(old.content_col, |lm| lm.content_col);
    let deeper = columns_of(to).saturating_sub(old.indent.col);
    let ancestors = ancestors_text(own);
    // Where the text begins, before and after.
    let (mut was, mut is) = (old.content_col, text_col);
    let mut out = String::with_capacity(own.len() + 8);
    out.push_str(first);
    out.push_str(lines[0].eol.as_str());
    for (k, l) in lines.iter().enumerate().skip(1) {
        if is_blank(l.text) {
            out.push_str(l.text);
            out.push_str(l.eol.as_str());
            continue;
        }
        if ancestors == Some(k) {
            was = indent_of(l.text).col;
            // (Still the ancestor's, or else at the item's text: before it, a tab that ends behind
            // it would be taken for indentation the next time.)
            is = Some(was + deeper)
                .filter(|&col| col > root && col <= columns_of(to))
                .unwrap_or(text_col);
        }
        let ws = &l.text[..chars_for_columns(l.text, was)];
        let col = columns_of(ws);
        // (A line that is not even behind the marker is the item's text only as long as it is
        // behind no marker further out: deeper in, it would be the parent's text.)
        let to_text = col >= was || (deeper > 0 && col <= old.indent.col);
        let leaves_list = ancestors.is_some_and(|first| k > first)
            && col + deeper <= root
            && root_was.is_some_and(|root| col > root);
        let want = if to_text || leaves_list {
            is
        } else {
            (col + deeper).min(is)
        };
        out.push_str(&indent_to(want, ws, from, to));
        out.push_str(&l.text[ws.len()..]);
        out.push_str(l.eol.as_str());
    }
    out
}

/// The fenced code in a list item's text, as the document shows it (see [`shown_code`]).
struct ShownCode {
    /// For each line of the text that is code: how many bytes of its indentation are not shown, and
    /// how many blanks are, of a tab that goes past those columns.
    lines: Vec<Option<(usize, usize)>>,
    /// How many columns of its lines are not shown of the code that opens on the item's first line.
    of_first: Option<usize>,
}

/// How the fenced code in a list item's text `read`, which begins at column `text_col`, is shown.
/// A line of code loses as many columns as the line that opens the code, so that it stays as far
/// in behind that one as it is, which is all that Markdown counts. (Any other line loses those
/// before the item's text.)
fn shown_code(read: &Structure<'_>, text_col: usize) -> ShownCode {
    let mut out = ShownCode {
        lines: vec![None; read.lines.len()],
        of_first: None,
    };
    let line = |own: &OwnLine| read.lines[own.view.line].text;
    // (All of a tab across the text's column is before the text.)
    let before_text = |own: &OwnLine| {
        let line = line(own);
        columns_of(&line[..chars_for_columns(line, text_col)])
    };
    for node in &read.nodes {
        // (Between a line that closes code and the next that opens some there is none.)
        for (k, open) in node.own.iter().enumerate() {
            let code = node.own[k + 1..].iter();
            let code = code.take_while(|l| l.role == LineRole::Code);
            if open.role != LineRole::Fence {
                continue;
            }
            let hidden = if open.view.line == 0 {
                // The code begins where the text does. A tab in front of every line of it that goes
                // past that column is not shown at all.
                let lines = code.clone().filter(|l| !is_blank(line(l)));
                let hidden = lines.map(before_text).min().unwrap_or(text_col);
                let hidden = hidden.max(text_col);
                out.of_first = Some(hidden);
                hidden
            } else {
                before_text(open)
            };
            for own in code {
                let bytes = chars_for_columns(line(own), hidden);
                let past = columns_of(&line(own)[..bytes]).saturating_sub(hidden);
                out.lines[own.view.line] = Some((bytes, past));
            }
        }
    }
    out
}

/// A list item's lines after the first without their indentation: up to the item's text column,
/// from line `ancestors` on ([`ancestors_text`]) up to that line's own column.
fn wrapped_texts(own: &str, ancestors: Option<usize>) -> Vec<&str> {
    let mut text_col = match_list_marker(first_line(own)).map_or(0, |lm| lm.content_col);
    let mut out = Vec::new();
    for (k, l) in split_lines(own).iter().enumerate().skip(1) {
        if ancestors == Some(k) {
            text_col = indent_of(l.text).col;
        }
        let text = &l.text[chars_for_columns(l.text, text_col)..];
        out.push(if is_blank(text) { "" } else { text });
    }
    out
}

/// The lines of a list item after its first one, now `own`, read back as they did in `shown`, its
/// text before an edit under the items `above` ([`ShownRow::above`]): the same texts, all of them
/// this block's (`root`: the column of the outermost item of its list, its own for a top-level
/// one), and none before the item's text that was not.
fn wrapped_lines_read_as(own: &str, shown: &str, above: &[usize], root: usize) -> bool {
    if !own.contains(['\n', '\r']) {
        return true;
    }
    if ancestors_text(own).is_some() {
        // (Read below the outermost item: any item between them takes the same lines.)
        let mut text = " ".repeat(root);
        text.push_str("- x\n");
        text.push_str(own);
        let read = block_starts(&parse_structure(&text, StructureOptions::default()));
        if root >= indent_of(own).col || read != [0, 1] {
            return false;
        }
    }
    let ancestors = ancestors_text(shown);
    let marker_col = indent_of(own).col;
    let text_at = |own: &str| match_list_marker(first_line(own)).map_or(0, |lm| lm.content_col);
    let (text_col, text_was) = (text_at(own), text_at(shown));
    let lines = split_lines(own);
    if let Some(k) = ancestors {
        // Neither the ancestor's any more nor at the item's text: see place_item().
        let col = indent_of(lines[k].text).col;
        if col > marker_col && col < text_col {
            return false;
        }
    }
    // (Behind the marker of an item further out, but not behind its own, a line of the item
    // would become that other one's text, unless it was already.)
    let further_out = |l: &Line<'_>, root: usize, marker_col: usize| {
        !is_blank(l.text) && (root + 1..=marker_col).contains(&indent_of(l.text).col)
    };
    let was_at = indent_of(shown).col;
    if lines
        .iter()
        .zip(split_lines(shown))
        .take(ancestors.unwrap_or(lines.len()))
        .skip(1)
        .any(|(l, was)| {
            let was_already = |&root: &usize| further_out(&was, root, was_at);
            let before_text = |l: &Line<'_>, text: usize| indent_of(l.text).col < text;
            (further_out(l, root, marker_col) && !above.first().is_some_and(was_already))
                || (!is_blank(l.text) && before_text(l, text_col) && !before_text(&was, text_was))
        })
    {
        return false;
    }
    wrapped_texts(own, ancestors) == wrapped_texts(shown, ancestors)
}

/// Does a block of kind `b` directly after a block of kind `a` need a blank line between them to
/// stay a separate block? (A paragraph after a list item would be a lazy continuation, …)
pub(crate) fn needs_blank_line(a: BlockKind, b: BlockKind) -> bool {
    match a {
        BlockKind::Paragraph
        | BlockKind::Html
        | BlockKind::Quote
        | BlockKind::Callout
        | BlockKind::Table => true,
        BlockKind::ListItem => b != BlockKind::ListItem,
        _ => false,
    }
}

/// Those of the columns `open` of list items (outermost first) that count for the lines `own`, with
/// the `comments` there, read behind them: the outermost one, and each that one of the lines stands
/// behind.
fn columns_above(open: &[usize], own: &str, comments: &[(usize, usize)]) -> Vec<usize> {
    let mut columns: BTreeSet<usize> = open.first().copied().into_iter().collect();
    for col in text_columns(own, comments) {
        columns.extend(open[..open.partition_point(|&c| c < col)].last());
    }
    columns.into_iter().collect()
}

/// Lines with a list item at each of the `columns`.
fn markers_at(columns: &[usize]) -> String {
    let marker = |&col: &usize| format!("{}- x\n", " ".repeat(col));
    columns.iter().map(marker).collect()
}

/// Can a line of `text` open or close fenced code?
fn may_fence(text: &str) -> bool {
    text.contains("```") || text.contains("~~~")
}

/// The comments of `text` on its own.
fn comments_in(text: &str) -> Vec<(usize, usize)> {
    if !text.contains("%%") {
        return Vec::new();
    }
    doc_comment_ranges(text, &split_lines(text))
}

/// What a note has open for comments where block `block` begins, read on from block to block.
#[derive(Debug, Default)]
struct CommentsRead {
    block: usize,
    open: OpenForComments,
    /// The blocks that can begin in a comment: those behind the first one with `%%`, up to the last
    /// one with it, which can end the comment. `None`: not looked for yet.
    inside: Option<Range<usize>>,
    /// A comment went on over the end of a block read so far.
    went_over_an_end: bool,
    /// The block from which closes_code() reads the note, with what is open for comments there.
    closes_from: Option<(usize, OpenForComments)>,
    /// How many bytes closes_code() has read.
    closes_read: usize,
}

/// How many bytes of a note are read, for all its rows together, to know whether the lines that close
/// their code do so. (Where hundreds of rows leave code open behind a comment, each letter would take
/// longer and longer; the rows after that get their line without a look at the note.)
const MOST_READ_TO_CLOSE: usize = 4 * 1024 * 1024;

/// Reads what is `open` for comments on over a block and the blank lines behind it.
fn read_comments_on(open: &mut OpenForComments, own: &str, trailing: &str) {
    comment_ranges_behind(open, &split_lines(own));
    if !trailing.is_empty() {
        comment_ranges_behind(open, &split_lines(trailing));
    }
}

/// The comments in the `lines` of a note. `open`: what the note has open for comments where they
/// begin; `goes_on`: a comment that they leave open ends behind them.
fn comments_behind(lines: &str, open: &OpenForComments, goes_on: bool) -> Vec<(usize, usize)> {
    if !lines.contains("%%") && !(goes_on && open.has_comment()) {
        return Vec::new();
    }
    let end = if goes_on { "%%" } else { "" };
    let lines_to_end = format!("{lines}{end}");
    let mut comments = comment_ranges_behind(&mut open.clone(), &split_lines(&lines_to_end));
    for (_, to) in &mut comments {
        *to = (*to).min(lines.len());
    }
    comments
}

/// Reads the `lines` of a note behind list items at those of the columns `above` that count for
/// them. `open` and `goes_on` as in comments_behind(). `take` gets what was read, and the line of it
/// that they begin on.
fn read_below<R>(
    above: &[usize],
    lines: &str,
    (open, goes_on): (&OpenForComments, bool),
    take: impl FnOnce(&Structure<'_>, usize) -> R,
) -> R {
    let mut comments = comments_behind(lines, open, goes_on);
    let markers = markers_at(&columns_above(above, lines, &comments));
    for (from, to) in &mut comments {
        *from += markers.len();
        *to += markers.len();
    }
    let first = count_line_breaks(&markers);
    let text = markers + lines;
    take(&parse_part(&text, comments), first)
}

/// A list item whose marker an edit puts elsewhere or gives another number, with its other lines
/// still where they were.
#[derive(Debug, Clone)]
struct MovedItem {
    /// The place its lines stand for.
    was: Place,
    /// Its first line now; `None` when the item goes and leaves its children.
    first: Option<String>,
}

/// Such items, by the row or the line they begin on.
type MovedItems = BTreeMap<usize, MovedItem>;

/// A line of a list item's text when the item goes from one of the `places` to the other and the
/// line `by` columns with it: its indentation up to column `cut` is written anew, everything
/// behind that stays. `blanks`: the indentation of the item's first line, before and after.
fn moved_line(
    line: &str,
    cut: usize,
    by: isize,
    (was, is): (Place, Place),
    [from, to]: [&str; 2],
) -> String {
    let ws = &line[..chars_for_columns(line, cut)];
    // (A tab that goes past the cut ends the indentation all the same.)
    let width = columns_of(ws);
    let goes = (width.min(cut) as isize + by).max(0) as usize;
    let want = if is_blank(line) && width < cut {
        width.min(is.text)
    } else if is_blank(line) || width > was.marker {
        goes.max(is.marker + 1)
    } else if width > is.text {
        goes
    } else {
        width // (a closing fence stands anywhere)
    };
    if want == width {
        return line.to_string();
    }
    // (Behind another indentation the tab can go as far past the cut again.)
    let past = want + width.saturating_sub(cut);
    let ws_now = Some(indent_to(past, ws, from, to))
        .filter(|ws| chars_for_columns(ws, want) == ws.len())
        .unwrap_or_else(|| indent_to(want, ws, from, to));
    format!("{ws_now}{}", &line[ws.len()..])
}

/// The lines of `text` when the list items that begin on the lines of `moved` have the first lines
/// given there. The other lines of such an item's text go along ([`Place::goes_by`]), after its
/// children too, and fenced code goes as a whole: what stands behind the indentation that Markdown
/// takes off a line stays as it is. The text after a child of an item that goes is that child's
/// then. The text of every other item stays where it is, but for what comes after a child that goes
/// further out: it goes with it, or it would be the child's.
fn lines_along(text: &str, moved: &MovedItems) -> Vec<String> {
    let read = parse_structure(text, StructureOptions::default());
    let line_of = |own: &OwnLine| read.lines[own.view.line].text;
    let first_of = |line: usize| match moved.get(&line) {
        Some(item) => item.first.as_deref(),
        None => Some(read.lines[line].text),
    };
    let mut out: Vec<String> = read.lines.iter().map(|l| l.text.to_string()).collect();
    for node in &read.nodes {
        let first = first_of(node.line);
        let place = match moved.get(&node.line) {
            Some(item) => Some(item.was),
            None => first.and_then(Place::of),
        };
        let Some(place) = place else {
            continue;
        };
        if let Some(first) = first {
            out[node.line] = first.to_string();
        }
        // The text after a child: the column its first line stands at, and how many children came
        // before it.
        let mut behind_child = (0, 0);
        let mut own = node.own.as_slice();
        while let Some(opening) = own.first() {
            let code = opening.role == LineRole::Fence;
            let closing = own[1..].iter().position(|l| l.role == LineRole::Fence);
            let (mut piece, rest) = own.split_at(match closing {
                _ if !code => 1,
                Some(n) => n + 2,
                None => own.len(),
            });
            own = rest;
            let col = if opening.view.line == node.line {
                piece = &piece[1..]; // (the first line is written)
                node.content_col
            } else {
                indent_of(line_of(opening)).col
            };
            if col <= place.marker {
                continue; // (a lazy line: it stands before every marker)
            }
            let children = &node.children;
            let after = children.partition_point(|&c| read.nodes[c].line < opening.view.line);
            let child = after.checked_sub(1).and_then(|n| {
                let first = first_of(read.nodes[children[n]].line)?;
                Some((first, Place::of(first)?))
            });
            let ends_child = behind_child.1 != after && opening.role != LineRole::Blank;
            if ends_child {
                behind_child = (col, after);
            }
            let (first, was, is) = match (first, child) {
                (Some(first), _) => match Place::of(first) {
                    Some(is) => (first, place, is),
                    None => continue,
                },
                // The child's text from here on: it goes to where that begins, or to the marker of
                // the child's last child, behind which it would be that one's.
                (None, Some((first, mut is))) => {
                    let text = behind_child.0.max(place.marker + 1);
                    let last = read.nodes[children[after - 1]].children.last();
                    let last = last.and_then(|&c| first_of(read.nodes[c].line));
                    if let Some(last) = last.and_then(Place::of) {
                        is.text = is.text.min(last.marker).max(is.marker + 1);
                    }
                    (first, Place { text, ..place }, is)
                }
                (None, None) => continue,
            };
            let mut by = was.goes_by(is, col, code);
            let mut cut = was.text;
            let mut blanks = [read.lines[node.line].text, first].map(leading_blanks);
            if let Some((first, child)) = child.filter(|&(_, child)| ends_child && child != is)
                && by > child.marker as isize - col as isize
            {
                // (Further in than the child's marker it would be the child's.)
                by = child.marker as isize - col as isize;
                cut = col;
                let line = read.nodes[children[after - 1]].line;
                blanks = [read.lines[line].text, first].map(leading_blanks);
            }
            if was == is && by == 0 {
                continue;
            }
            // The indentation can end in a tab that goes past the text before and after. (Where an
            // item goes out it goes as well, and so does the text behind a child, or it would be
            // the child's.)
            let at_text = |line: &str| {
                let ends = |place: Place| chars_for_columns(line, place.text);
                indent_of(line).col >= was.text.max(is.text) && ends(was) == ends(is)
            };
            let can_stay = by >= 0 || (after == 0 && was.marker == is.marker);
            if can_stay && piece.iter().map(line_of).all(|l| is_blank(l) || at_text(l)) {
                continue;
            }
            for own in piece {
                out[own.view.line] = moved_line(line_of(own), cut, by, (was, is), blanks);
            }
        }
    }
    keep_code(&read, &mut out, Vec::new());
    out
}

fn empty_text() -> Arc<str> {
    static EMPTY: LazyLock<Arc<str>> = LazyLock::new(|| Arc::from(""));
    EMPTY.clone()
}

// --- the document --------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct Item {
    entry: BlockEntry,
    /// Exact source of the block's own lines, without the final terminator.
    own: Arc<str>,
    /// The line close_fences() wrote behind them, with the line break before it; mostly empty.
    closing: Arc<str>,
    /// Terminator after the last of these lines ([`Eol::None`] at the end of the document).
    eol: Eol,
    /// Indentation written before continuation lines (list items).
    cont_indent: String,
    /// List items: visual column of the marker.
    marker_col: Option<usize>,
    /// Uid of the parent at the last recompute (0 = top level).
    parent_uid: u64,
    /// At the last recompute.
    has_children: bool,
    /// Bumped whenever the entry's data changes.
    version: u64,
    // Position-dependent parse options derive() used (frontmatter / page properties are only
    // recognised at the top of the document); recompute() re-derives when they change.
    frontmatter_allowed: bool,
    properties_allowed: bool,
    /// A `$$` line of the block's text opens a display formula its text does not close:
    /// separate_display_math() keeps it from later blocks.
    display_math_open: bool,
    /// Fenced code of the block's text that its text does not close: close_fences() keeps it from
    /// later blocks.
    open_fence: Option<UnclosedFence>,
    /// The block's text has what may be a fence, and `%%`. Which of these begin a comment, and
    /// which fences count with it, depends on the blocks before it too.
    may_fence: bool,
    may_comment: bool,
    /// Cached line-break counts for `own`, `closing`, and `entry.trailing` (avoids rescanning all
    /// bytes of every block on `recompute()` / `index_at_line()`).
    own_line_breaks: usize,
    closing_line_breaks: usize,
    trailing_line_breaks: usize,
    /// Cached `own.split(['\n', '\r']).any(|line| !is_blank(line))`.
    has_text: bool,
    /// Cached ordered list marker `(number, delimiter_byte)` when `entry.kind == ListItem` and
    /// ordered; `None` otherwise.
    ordered_marker: Option<(u32, u8)>,
    /// Lazily extracted `(tags, links)` for the displayed body (after any task marker), invalidated
    /// whenever `own` changes.
    inline_summary: OnceLock<(Vec<String>, Vec<String>)>,
}

/// Summary booleans tracked incrementally as document-level counters on `BlockDocument`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ItemFlags {
    may_fence: bool,
    may_comment: bool,
    display_math_open: bool,
    ordered: bool,
}

impl Item {
    fn flags(&self) -> ItemFlags {
        ItemFlags {
            may_fence: self.may_fence || !self.closing.is_empty(),
            may_comment: self.may_comment,
            display_math_open: self.display_math_open,
            ordered: self.ordered_marker.is_some(),
        }
    }

    fn set_own_arc(&mut self, own: Arc<str>) {
        self.own_line_breaks = count_line_breaks(&own);
        self.has_text = own.split(['\n', '\r']).any(|line| !is_blank(line));
        self.own = own;
        self.inline_summary = OnceLock::new();
    }

    fn set_closing_arc(&mut self, closing: Arc<str>) {
        self.closing_line_breaks = count_line_breaks(&closing);
        self.closing = closing;
    }

    fn set_trailing_arc(&mut self, trailing: Arc<str>) {
        self.trailing_line_breaks = count_line_breaks(&trailing);
        self.entry.trailing = trailing;
    }

    /// Its lines in the document's text up to the blank ones, with the last one's terminator.
    fn lines(&self) -> [&str; 3] {
        [&self.own, &self.closing, self.eol.as_str()]
    }

    /// The line breaks in [`lines`](Self::lines).
    fn line_breaks(&self) -> usize {
        self.own_line_breaks + self.closing_line_breaks + usize::from(!self.eol.is_none())
    }

    /// The line that closes its open `fence`: indented as the text of the line that opened it.
    fn closing_line(&self, fence: UnclosedFence) -> String {
        let mut line = if fence.line == 0 {
            self.cont_indent.clone()
        } else {
            text_indent(split_lines(&self.own)[fence.line].text)
        };
        line.extend(std::iter::repeat_n(char::from(fence.ch), fence.length));
        line
    }

    fn has_text(&self) -> bool {
        self.has_text
    }

    /// The block can be a comment and nothing else. A reader takes that for a blank line: code left
    /// open before it goes on behind it, too.
    fn begins_with_comment(&self) -> bool {
        trim_start_blanks(&self.own).starts_with("%%")
    }
}

/// A row as the outline shows it, for an edit that moves rows to other indentations.
#[derive(Debug, Clone)]
struct ShownRow {
    /// Its own text before the edit.
    own: Arc<str>,
    /// How deep the edit puts it.
    depth: usize,
    /// The items it was under before the edit, by the columns of their markers, outermost first,
    /// where a line of it does not stand behind its own ([`columns_above`]).
    above: Vec<usize>,
}

#[derive(Debug, Clone, Copy)]
struct PositionalOptions {
    frontmatter: bool,
    properties: bool,
}

#[derive(Debug, Clone, Default)]
struct Snapshot {
    uids: Vec<u64>,
    versions: Vec<u64>,
}

/// The typing shortcut: the block the last `set_body` normalised around, while `epoch` is still
/// the document's (nothing else happened to the document since); `checked` once
/// typing_settled() said the block may change alone.
#[derive(Debug, Clone, Copy, Default)]
struct Typing {
    uid: u64,
    epoch: u64,
    checked: bool,
}

/// The editable model behind the block editor (see the module docs).
#[derive(Debug, Clone)]
pub struct BlockDocument {
    items: Vec<Arc<Item>>,
    /// O(log N) lookup from block `uid` to its current row index in `items` (shared across clones).
    uid_index: Arc<BTreeMap<u64, usize>>,
    /// Incremental document-level counts of structural features so single-block edits skip
    /// whole-document fence/comment/math/renumbering passes in O(1) when none are present.
    fence_count: usize,
    comment_count: usize,
    open_math_count: usize,
    ordered_count: usize,
    /// Cached truth of `compute_ends_fixed()`: avoids O(N) scans in `ends_fixed()` when true.
    ends_are_fixed: bool,
    /// True once `close_fences()` has run for the current document state (or `fence_count == 0`).
    /// Prevents `set_own_or_fast` from skipping an initial `close_fences()` pass on a freshly
    /// loaded or delta-applied document that already contains fences.
    fences_normalised: bool,
    /// U+FEFF at the very start, kept separately.
    bom: bool,
    /// Blank lines before the first block.
    leading: String,
    eol: Eol,
    final_newline: bool,
    /// Counts the changes: every changed block (touch()) and every recompute(), which each
    /// operation that changes anything ends with.
    epoch: u64,
    typing: Typing,
    typing_shortcut: bool,
    /// The list items whose numbers an edit has changed so far, by uid: the marker each one had
    /// before, which its other lines still stand for (follow_numbers()).
    renumbered: BTreeMap<u64, String>,
}

impl Default for BlockDocument {
    fn default() -> Self {
        BlockDocument {
            items: Vec::new(),
            uid_index: Arc::new(BTreeMap::new()),
            fence_count: 0,
            comment_count: 0,
            open_math_count: 0,
            ordered_count: 0,
            ends_are_fixed: true,
            fences_normalised: true,
            bom: false,
            leading: String::new(),
            eol: Eol::Lf,
            final_newline: true,
            epoch: 0,
            typing: Typing::default(),
            typing_shortcut: true,
            renumbered: BTreeMap::new(),
        }
    }
}

impl fmt::Display for BlockDocument {
    /// The document text; byte-identical to the original when nothing changed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.bom {
            f.write_str("\u{FEFF}")?;
        }
        f.write_str(&self.leading)?;
        for it in &self.items {
            for part in it.lines() {
                f.write_str(part)?;
            }
            f.write_str(&it.entry.trailing)?;
        }
        Ok(())
    }
}

static DERIVE_CONFIG: LazyLock<VaultConfig> = LazyLock::new(VaultConfig::default);

impl BlockDocument {
    pub fn new(content: &str) -> Self {
        let mut doc = BlockDocument::default();
        doc.set_content_from(content, &[]);
        doc
    }

    /// [`BlockDocument::new`] lending the parse of the blocks of `reuse` (see
    /// [`BlockDocument::set_content_reusing`]).
    pub fn with_reuse(content: &str, reuse: &BlockDocument) -> Self {
        let mut doc = BlockDocument::default();
        doc.set_content_from(content, &reuse.items);
        doc
    }

    /// Replace the whole document (all uids are new).
    pub fn set_content(&mut self, content: &str) {
        self.set_content_from(content, &[]);
    }

    /// Replace the whole document (all uids are new). A block of `reuse` with the same text and
    /// the same position-dependent parse options lends its parse instead of parsing the text
    /// again: undo / redo re-read a long page that is mostly unchanged. The result is the same as
    /// without `reuse`, but that the line which closes a block's open code stays the document's
    /// ([`BlockDocument::closed_source`]) while the blocks after it need it: the code may be being
    /// typed when the note changes elsewhere. (In a block with another text now, the line is text
    /// of the block as any other: somebody may have written it.)
    pub fn set_content_reusing(&mut self, content: &str, reuse: &BlockDocument) {
        self.set_content_from(content, &reuse.items);
    }

    /// [`BlockDocument::set_content_reusing`] with this document's own blocks.
    pub fn reread(&mut self, content: &str) {
        let previous = std::mem::take(&mut self.items);
        self.set_content_from(content, &previous);
    }

    fn set_content_from(&mut self, content: &str, previous: &[Arc<Item>]) {
        // The parsed blocks of `previous` by text and options, and those with a line that closes
        // their code by the text they have with it.
        let mut parsed: BTreeMap<(&str, bool, bool), usize> = BTreeMap::new();
        let mut closed: BTreeMap<String, usize> = BTreeMap::new();
        for (k, it) in previous.iter().enumerate() {
            parsed.insert((&it.own, it.frontmatter_allowed, it.properties_allowed), k);
            if !it.closing.is_empty() {
                closed.insert(format!("{}{}", it.own, it.closing), k);
            }
        }

        self.items.clear();
        self.fence_count = 0;
        self.comment_count = 0;
        self.open_math_count = 0;
        self.ordered_count = 0;
        self.bom = content.starts_with(BYTE_ORDER_MARK);
        let text = if self.bom {
            &content[BYTE_ORDER_MARK.len_utf8()..]
        } else {
            content
        };
        self.eol = detect_eol(text);
        self.final_newline = text.is_empty() || ends_with_eol(text);

        let st = parse_structure(text, StructureOptions::default());
        let lines = &st.lines;
        let line_count = lines.len();

        let mut starts = block_starts(&st);

        // Lines before the first block: blank lines are kept aside; text there (a comment)
        // becomes a paragraph block so it stays editable.
        let first_start = starts.first().copied().unwrap_or(line_count);
        let first_text = (0..first_start).find(|&k| !is_blank(lines[k].text));
        if let Some(t) = first_text {
            starts.insert(0, t);
        }
        self.leading = join_line_range(lines, 0, first_text.unwrap_or(first_start), true);

        self.items.reserve(starts.len());
        for s in 0..starts.len() {
            let from = starts[s];
            let to = starts.get(s + 1).copied().unwrap_or(line_count);
            let mut last = to - 1;
            while last > from && is_blank(lines[last].text) {
                last -= 1;
            }
            let item = Self::make_item(
                &join_line_range(lines, from, last + 1, false),
                lines[last].eol,
                &join_line_range(lines, last + 1, to, true),
            );
            self.items.push(Arc::new(item));
        }
        for i in 0..self.items.len() {
            let options = self.positional_options(i);
            let known = |own: &str| {
                let key = (own, options.frontmatter, options.properties);
                parsed.get(&key).copied()
            };
            let own = self.items[i].own.clone();
            if known(&own).is_none()
                && let Some(&k) = closed.get(&*own)
            {
                let item = Arc::make_mut(&mut self.items[i]);
                item.set_own_arc(previous[k].own.clone());
                item.set_closing_arc(previous[k].closing.clone());
            }
            let known = known(&self.items[i].own);
            match known {
                Some(k) => {
                    Self::take_derived(Arc::make_mut(&mut self.items[i]), &previous[k]);
                }
                None => {
                    Self::derive_item(Arc::make_mut(&mut self.items[i]), options);
                }
            }
        }
        self.rebuild_summary_and_index();
        if !closed.is_empty() {
            self.keep_needed_closings();
        }
        self.recompute();
        self.ends_are_fixed = self.compute_ends_fixed();
        self.fences_normalised = self.fence_count == 0;
    }

    /// The document text with one allocation of the final size (the editor asks for it at every
    /// keystroke); the same as `to_string()`.
    pub fn text(&self) -> String {
        let mut size = self.leading.len() + if self.bom { 3 } else { 0 };
        for it in &self.items {
            size += it.lines().map(str::len).iter().sum::<usize>() + it.entry.trailing.len();
        }
        let mut out = String::with_capacity(size);
        if self.bom {
            out.push(BYTE_ORDER_MARK);
        }
        out.push_str(&self.leading);
        for it in &self.items {
            out.extend(it.lines());
            out.push_str(&it.entry.trailing);
        }
        out
    }

    pub fn count(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Block `i` (`i < count()`; panics otherwise).
    pub fn at(&self, i: usize) -> &BlockEntry {
        &self.items[i].entry
    }

    /// Raw Markdown of block `i` without its trailing blank lines (prefix + body as written).
    pub fn block_source(&self, i: usize) -> &str {
        &self.items[i].own
    }

    /// Shared handle to the raw Markdown of block `i` without its trailing blank lines.
    pub fn block_source_arc(&self, i: usize) -> Arc<str> {
        Arc::clone(&self.items[i].own)
    }

    /// True when block `i` of `self` and block `j` of `other` share the exact same underlying
    /// immutable item snapshot (implying identical UID, kind, body, and metadata).
    pub fn block_ptr_eq(&self, i: usize, other: &BlockDocument, j: usize) -> bool {
        self.items
            .get(i)
            .zip(other.items.get(j))
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    }

    /// Cached inline tags and link targets (`Wiki`, `Embed`, `Markdown`) for the displayed body of
    /// block `i` (after any leading task marker). Computed lazily on first request and invalidated
    /// automatically whenever block `i`'s text changes.
    pub fn block_inline_tags_and_links(&self, i: usize) -> (&[String], &[String]) {
        let item = &self.items[i];
        let (tags, links) = item.inline_summary.get_or_init(|| {
            let body = &item.entry.body;
            let start = match_task_marker(body, 0).map_or(0, |m| m.content_start);
            let display = &body[start..];
            if !display.contains('[') && !display.contains('#') {
                return (Vec::new(), Vec::new());
            }
            let inline = crate::inlines::extract_inline(display, 0, 0);
            let links = inline
                .links
                .into_iter()
                .filter(|l| {
                    matches!(
                        l.kind,
                        crate::types::LinkKind::Wiki
                            | crate::types::LinkKind::Embed
                            | crate::types::LinkKind::Markdown
                    ) && !l.target.is_empty()
                })
                .map(|l| l.target)
                .collect();
            (inline.tags, links)
        });
        (tags.as_slice(), links.as_slice())
    }

    /// [`block_source`](Self::block_source) as the document's text has it: with the line that
    /// closes code the block leaves open, where the code would take in the blocks after it.
    pub fn closed_source(&self, i: usize) -> Cow<'_, str> {
        let it = &self.items[i];
        if it.closing.is_empty() {
            Cow::Borrowed(&it.own)
        } else {
            Cow::Owned(format!("{}{}", it.own, it.closing))
        }
    }

    /// Index of the block with `uid`.
    pub fn index_of_uid(&self, uid: u64) -> Option<usize> {
        self.uid_index.get(&uid).copied()
    }

    /// Index of the block containing document line `line` (incl. its trailing blank lines).
    pub fn index_at_line(&self, line: usize) -> Option<usize> {
        // The last block that starts at or before `line` (the blocks are in line order).
        let found = self
            .items
            .partition_point(|it| it.entry.line <= line)
            .checked_sub(1)?;
        if found == self.count() - 1 {
            let it = &self.items[found];
            let end = it.entry.line + it.line_breaks() + it.trailing_line_breaks;
            if line > end {
                return None;
            }
        }
        Some(found)
    }

    /// Line terminator used for new lines ("\n" or "\r\n", detected from the content).
    pub fn eol(&self) -> Eol {
        self.eol
    }

    pub fn parent(&self, i: usize) -> Option<usize> {
        self.items.get(i).and_then(|it| it.entry.parent)
    }

    /// The block and all its descendants (list items nested under it); `None` for an invalid `i`.
    pub fn subtree_range(&self, i: usize) -> Option<RowRange> {
        if i >= self.count() {
            return None;
        }
        Some(RowRange {
            first: i,
            count: self.subtree_end(i) - i,
        })
    }

    pub fn has_children(&self, i: usize) -> bool {
        i + 1 < self.count() && self.items[i + 1].entry.parent == Some(i)
    }

    // --- blank blocks (empty paragraphs) ---------------------------------------------------------

    /// The blank blocks — empty paragraphs, which exist only in memory: in the text they are blank
    /// lines, so a document read from text has none. Their lines and line counts, ascending.
    pub fn blank_blocks(&self) -> Vec<BlankBlock> {
        self.items
            .iter()
            .filter(|it| it.entry.kind == BlockKind::Paragraph && is_blank_lines(&it.own))
            .map(|it| BlankBlock {
                line: it.entry.line,
                lines: count_line_breaks(&it.own) + 1,
            })
            .collect()
    }

    /// Make blank blocks of the blank lines at `blocks` (as `blank_blocks()` returned them for this
    /// text) again: the text stays byte for byte, only the blocks change (other uids stay). A
    /// block whose lines are not all blank lines before the first block or after a block is
    /// ignored. Returns how many were made. Meant for a document just read from text.
    pub fn restore_blank_blocks(&mut self, blocks: &[BlankBlock]) -> usize {
        let mut wanted = blocks.to_vec();
        wanted.sort_by_key(|b| b.line);
        let mut made = 0;
        for b in &wanted {
            if b.lines < 1 {
                continue;
            }
            // The run of blank lines that holds the block: the blank lines before the first block
            // (pos = 0) or the ones after block pos - 1. A block made before (an overlapping or
            // repeated entry) is that block, its lines are no run.
            let mut pos = 0;
            while pos < self.count() && self.items[pos].entry.line <= b.line {
                pos += 1;
            }
            let start = match pos.checked_sub(1) {
                None => 0,
                Some(k) => self.items[k].entry.line + self.items[k].line_breaks(),
            };
            if b.line < start {
                continue; // a line of the block's own text
            }
            let run: String = match pos.checked_sub(1) {
                None => self.leading.clone(),
                Some(k) => self.items[k].entry.trailing.to_string(),
            };
            let run_lines = split_lines(&run);
            // split_lines() ends with an empty line after a final terminator: no line of the run.
            let last_line = run_lines[run_lines.len() - 1];
            let run_count =
                run_lines.len() - usize::from(last_line.text.is_empty() && last_line.eol.is_none());
            let index = b.line - start;
            let end = index + b.lines; // one past the block's last line
            let mut x = Self::make_item("", Eol::None, "");
            if end <= run_count {
                x.set_own_arc(Arc::from(join_line_range(&run_lines, index, end, false)));
                x.eol = run_lines[end - 1].eol;
                x.set_trailing_arc(Arc::from(join_line_range(
                    &run_lines,
                    end,
                    run_lines.len(),
                    true,
                )));
            } else {
                // Its last line one past the end of a text that ends with a line break: an empty
                // paragraph at the very end of a page without a final newline (fix_ends() writes
                // it that way).
                let last = pos == self.count();
                let terminated = if run.is_empty() {
                    pos == 0 || !self.items[pos - 1].eol.is_none()
                } else {
                    ends_with_eol(&run)
                };
                if !last || end != run_count + 1 || !terminated {
                    continue;
                }
                x.set_own_arc(Arc::from(join_line_range(
                    &run_lines, index, run_count, true,
                )));
                self.final_newline = false;
            }
            let rest = join_line_range(&run_lines, 0, index, true);
            match pos.checked_sub(1) {
                None => self.leading = rest,
                Some(k) => Arc::make_mut(&mut self.items[k]).set_trailing_arc(Arc::from(rest)),
            }
            x.entry.line = b.line;
            self.items.insert(pos, Arc::new(x));
            let positional = self.positional_options(pos);
            Self::derive_item(Arc::make_mut(&mut self.items[pos]), positional);
            made += 1;
        }
        if made > 0 {
            self.rebuild_summary_and_index();
            self.recompute();
            self.ends_are_fixed = self.compute_ends_fixed();
            self.fences_normalised = self.fence_count == 0;
        }
        made
    }

    // --- versions and undo -----------------------------------------------------------------------

    /// The uid and exact text of blocks `[from, to)`.
    fn sources_of(&self, from: usize, to: usize) -> Vec<BlockSource> {
        self.items[from..to]
            .iter()
            .map(|it| BlockSource {
                uid: it.entry.uid,
                own: it.own.clone(),
                closing: it.closing.clone(),
                eol: it.eol,
                trailing: it.entry.trailing.clone(),
            })
            .collect()
    }

    fn edges(&self) -> BlockEdges {
        BlockEdges {
            bom: self.bom,
            leading: self.leading.clone(),
            eol: self.eol,
            final_newline: self.final_newline,
        }
    }

    fn set_edges(&mut self, edges: &BlockEdges) {
        self.bom = edges.bom;
        self.leading = edges.leading.clone();
        self.eol = edges.eol;
        self.final_newline = edges.final_newline;
        self.ends_are_fixed = false;
    }

    pub fn version(&self) -> Version {
        Version {
            d: Some(Arc::new(BlockVersionData {
                blocks: self.sources_of(0, self.count()),
                edges: self.edges(),
            })),
        }
    }

    /// The change from `older` (a version of this document) to the document as it is; empty when
    /// nothing differs.
    pub fn diff_from(&self, older: &Version) -> Delta {
        let Some(od) = &older.d else {
            return Delta::default();
        };
        let old = &od.blocks;
        // The blocks at both ends that no edit touched share their strings with the version: the
        // common prefix and suffix cost a pointer comparison per block.
        let same = |o: usize, n: usize| {
            let b = &old[o];
            let it = &self.items[n];
            b.uid == it.entry.uid
                && same_text(&b.own, &it.own)
                && same_text(&b.closing, &it.closing)
                && b.eol == it.eol
                && same_text(&b.trailing, &it.entry.trailing)
        };
        let max = old.len().min(self.count());
        let mut p = 0;
        while p < max && same(p, p) {
            p += 1;
        }
        let mut s = 0;
        while s < max - p && same(old.len() - 1 - s, self.count() - 1 - s) {
            s += 1;
        }
        let now = self.edges();
        if p + s == old.len() && p + s == self.count() && now == od.edges {
            return Delta::default();
        }
        Delta {
            d: Some(Arc::new(diff_runs(
                p,
                &old[p..old.len() - s],
                &self.sources_of(p, self.count() - s),
                [old.len(), self.count()],
                [od.edges.clone(), now],
            ))),
        }
    }

    /// Undo: turn the document from the delta's newer version back into the older one, exactly
    /// (text, empty paragraphs, uids); the parse of unchanged blocks is kept, changed and restored
    /// blocks are parsed again. No normalisation runs: the version comes back as it was. Row
    /// changes like every operation (a block in both versions whose text differs: Changed; only
    /// the edges changed: row 0 Changed, nothing on a document with no blocks); no focus. `None`
    /// (nothing changes) when the document is not that version (block count, edges, the run's uids
    /// or text differ).
    pub fn revert(&mut self, delta: &Delta) -> Option<EditResult> {
        self.apply_delta(delta, 1, 0)
    }

    /// Redo: the older version of the delta into the newer one (see [`BlockDocument::revert`]).
    pub fn reapply(&mut self, delta: &Delta) -> Option<EditResult> {
        self.apply_delta(delta, 0, 1)
    }

    fn apply_delta(&mut self, delta: &Delta, from: usize, to: usize) -> Option<EditResult> {
        // An empty delta changes nothing.
        let Some(d) = &delta.d else {
            return Some(EditResult::default());
        };
        let n = d.side[from].run.len();
        if self.count() != d.side[from].count
            || self.edges() != d.side[from].edges
            || d.first + n > self.count()
        {
            return None;
        }
        let target = convert_run(d, from, to, &self.sources_of(d.first, d.first + n))?;

        let before = self.snapshot();
        let current: BTreeMap<u64, usize> = (d.first..d.first + n)
            .map(|k| (self.items[k].entry.uid, k))
            .collect();
        // The version's run: a block that is here keeps its parse unless its own text changes (its
        // version goes up when its text does: a Changed row); a block only that version has is new
        // here (an Inserted row) and is parsed.
        let mut run: Vec<Arc<Item>> = Vec::with_capacity(target.len());
        let mut parse: Vec<bool> = Vec::with_capacity(target.len());
        for b in target {
            let mut it = Item::default();
            let mut own_changed = true;
            if let Some(&at) = current.get(&b.uid) {
                it = (*self.items[at]).clone();
                own_changed = !same_text(&it.own, &b.own);
                if own_changed
                    || !same_text(&it.closing, &b.closing)
                    || it.eol != b.eol
                    || !same_text(&it.entry.trailing, &b.trailing)
                {
                    it.version += 1;
                }
            }
            it.entry.uid = b.uid;
            if own_changed {
                it.set_own_arc(b.own);
            } else {
                it.own = b.own;
            }
            it.set_closing_arc(b.closing);
            it.eol = b.eol;
            it.set_trailing_arc(b.trailing);
            run.push(Arc::new(it));
            parse.push(own_changed);
        }
        self.items.splice(d.first..d.first + n, run);
        self.set_edges(&d.side[to].edges);
        // In order: the parse options of a block depend on the kinds of the blocks before it
        // (recompute() then re-derives blocks whose options changed).
        for (k, &p) in parse.iter().enumerate() {
            if p {
                let pos = d.first + k;
                let positional = self.positional_options(pos);
                Self::derive_item(Arc::make_mut(&mut self.items[pos]), positional);
            }
        }
        self.rebuild_summary_and_index();
        self.recompute();
        self.ends_are_fixed = self.compute_ends_fixed();
        self.fences_normalised = self.fence_count == 0;
        let mut r = self.row_changes(&before, None, None);
        // Only the edges changed (a BOM, the blank lines before the first block): the text did,
        // which a caller learns from changed rows. A document with no blocks has no row to report
        // it with.
        if r.changes.is_empty() && d.side[from].edges != d.side[to].edges && self.count() > 0 {
            r.changes
                .push(BlockChange::new(BlockChangeType::Changed, 0, 1));
        }
        Some(r)
    }

    /// Typing merges compose at every keystroke: the most untouched blocks between two runs.
    pub const MAX_COMPOSE_GAP: usize = 64;
    /// ... and the most blocks a joined run may span.
    pub const MAX_COMPOSE_RUN: usize = 256;

    /// `first` (A -> B) followed by `second` (B -> C) as one delta A -> C, where this document is
    /// C; it costs the blocks of both runs and those between them. `None` when they do not chain
    /// (counts, edges, the runs' blocks), or — `bounded`: typing merges — when more than
    /// [`Self::MAX_COMPOSE_GAP`] untouched blocks lie between the runs or the joined run would
    /// span more than [`Self::MAX_COMPOSE_RUN`] blocks. Unbounded, runs any distance apart join.
    pub fn composed(&self, first: &Delta, second: &Delta, bounded: bool) -> Option<Delta> {
        let Some(a) = &first.d else {
            return Some(second.clone());
        };
        let Some(b) = &second.d else {
            return Some(first.clone());
        };
        // a: A -> B, b: B -> C (this document).
        if a.side[1].count != b.side[0].count
            || a.side[1].edges != b.side[0].edges
            || self.count() != b.side[1].count
            || self.edges() != b.side[1].edges
        {
            return None;
        }
        // Both runs in B: one window of B over them (with the untouched blocks between them).
        let end1 = a.first + a.side[1].run.len();
        let end2 = b.first + b.side[0].run.len();
        if bounded
            && a.first.max(b.first) as isize - end1.min(end2) as isize
                > Self::MAX_COMPOSE_GAP as isize
        {
            return None;
        }
        let lo = a.first.min(b.first);
        let hi_b = end1.max(end2);
        let hi_c = (hi_b + b.side[1].run.len()).checked_sub(b.side[0].run.len())?;
        if hi_b > b.side[0].count
            || hi_c > self.count()
            || hi_c < lo
            || (bounded && hi_b.max(hi_c) - lo > Self::MAX_COMPOSE_RUN)
        {
            return None;
        }
        // The window in C, back to B (the second run turned back), back to A (the first one).
        let window_c = self.sources_of(lo, hi_c);
        let at2 = b.first - lo;
        let size2 = b.side[1].run.len();
        if at2 + size2 > window_c.len() {
            return None;
        }
        let run2 = convert_run(b, 1, 0, &window_c[at2..at2 + size2])?;
        let mut window_b = window_c[..at2].to_vec();
        window_b.extend(run2);
        window_b.extend_from_slice(&window_c[at2 + size2..]);
        let at1 = a.first - lo;
        let size1 = a.side[1].run.len();
        if at1 + size1 > window_b.len() {
            return None;
        }
        let run1 = convert_run(a, 1, 0, &window_b[at1..at1 + size1])?;
        let mut window_a = window_b[..at1].to_vec();
        window_a.extend(run1);
        window_a.extend_from_slice(&window_b[at1 + size1..]);
        Some(Delta {
            d: Some(Arc::new(diff_runs(
                lo,
                &window_a,
                &window_c,
                [a.side[0].count, b.side[1].count],
                [a.side[0].edges.clone(), b.side[1].edges.clone()],
            ))),
        })
    }

    /// Give blocks the uids of another version of this document (a model replacing its content:
    /// the blocks it keeps keep their identity). `uids`: block index -> uid; each uid at most once
    /// and none used by another block of this document.
    pub fn adopt_uids(&mut self, uids: &[(usize, u64)]) {
        if uids.is_empty() {
            return;
        }
        for &(i, uid) in uids {
            if i < self.count() && uid != 0 && self.items[i].entry.uid != uid {
                Arc::make_mut(&mut self.items[i]).entry.uid = uid;
            }
        }
        self.rebuild_uid_index();
        self.recompute(); // the parents' uids
    }

    // --- summary counters & uid index ------------------------------------------------------------

    fn add_flags(&mut self, f: ItemFlags) {
        self.fence_count += usize::from(f.may_fence);
        self.comment_count += usize::from(f.may_comment);
        self.open_math_count += usize::from(f.display_math_open);
        self.ordered_count += usize::from(f.ordered);
    }

    fn adjust_flags(&mut self, old: ItemFlags, new: ItemFlags) {
        if old == new {
            return;
        }
        self.fence_count =
            self.fence_count + usize::from(new.may_fence) - usize::from(old.may_fence);
        self.comment_count =
            self.comment_count + usize::from(new.may_comment) - usize::from(old.may_comment);
        self.open_math_count = self.open_math_count + usize::from(new.display_math_open)
            - usize::from(old.display_math_open);
        self.ordered_count =
            self.ordered_count + usize::from(new.ordered) - usize::from(old.ordered);
    }

    fn rebuild_uid_index(&mut self) {
        let mut map = BTreeMap::new();
        for (idx, it) in self.items.iter().enumerate() {
            map.entry(it.entry.uid).or_insert(idx);
        }
        self.uid_index = Arc::new(map);
    }

    fn rebuild_summary_and_index(&mut self) {
        let mut fence = 0;
        let mut comment = 0;
        let mut math = 0;
        let mut ordered = 0;
        let mut map = BTreeMap::new();
        for (idx, it) in self.items.iter().enumerate() {
            let f = it.flags();
            fence += usize::from(f.may_fence);
            comment += usize::from(f.may_comment);
            math += usize::from(f.display_math_open);
            ordered += usize::from(f.ordered);
            map.entry(it.entry.uid).or_insert(idx);
        }
        self.fence_count = fence;
        self.comment_count = comment;
        self.open_math_count = math;
        self.ordered_count = ordered;
        self.uid_index = Arc::new(map);
    }

    // --- items -----------------------------------------------------------------------------------

    fn make_item(own: &str, eol: Eol, trailing: &str) -> Item {
        let mut it = Item {
            eol,
            ..Item::default()
        };
        it.set_own_arc(Arc::from(own));
        it.entry.uid = next_uid();
        it.set_trailing_arc(if trailing.is_empty() {
            empty_text()
        } else {
            Arc::from(trailing)
        });
        it
    }

    /// The position-dependent parse options of block `i` (frontmatter / page properties are only
    /// recognised at the top of the document).
    fn positional_options(&self, i: usize) -> PositionalOptions {
        PositionalOptions {
            frontmatter: i == 0 && self.leading.is_empty(),
            // Only frontmatter blocks before this one (checked backwards: O(1) in practice).
            properties: self.items[..i]
                .iter()
                .rev()
                .all(|it| it.entry.kind == BlockKind::Frontmatter),
        }
    }

    fn derive(&mut self, i: usize) {
        let positional = self.positional_options(i);
        let old = self.items[i].flags();
        Self::derive_item(Arc::make_mut(&mut self.items[i]), positional);
        let new = self.items[i].flags();
        self.adjust_flags(old, new);
    }

    fn derive_item(it: &mut Item, positional: PositionalOptions) {
        // A block is parsed on its own; frontmatter and page properties are only possible at the
        // top of the document. Everything set here depends only on `own` and these two options
        // (take_derived() copies it).
        let options = StructureOptions {
            frontmatter: positional.frontmatter,
            page_properties: positional.properties,
        };
        it.frontmatter_allowed = options.frontmatter;
        it.properties_allowed = options.page_properties;
        it.inline_summary = OnceLock::new();
        let own = it.own.clone();
        let read = parse_structure(&own, options);
        it.display_math_open = read.display_math_open_at_end;
        it.open_fence = read.fence_open_at_end;
        (it.may_fence, it.may_comment) = (may_fence(&own), own.contains("%%"));
        // (No clock of a block is read here: any zone.)
        let note = parse_note_of("", &own, &read, &DERIVE_CONFIG, &TimeZone::UTC, None);
        let e = &mut it.entry;
        match note.blocks.first() {
            Some(b) => {
                e.kind = b.kind;
                e.heading_level = b.heading_level;
                e.lang.clone_from(&b.lang);
                e.task_status = b.task.as_ref().map(|t| t.status);
                e.block_id.clone_from(&b.id);
            }
            None => {
                e.kind = BlockKind::Paragraph;
                e.heading_level = 0;
                e.lang.clear();
                e.task_status = None;
                e.block_id.clear();
            }
        }

        let lm = if e.kind == BlockKind::ListItem {
            match_list_marker(first_line(&it.own))
        } else {
            None
        };
        let Some(lm) = lm else {
            if e.kind == BlockKind::ListItem {
                e.kind = BlockKind::Paragraph;
            }
            e.prefix.clear();
            it.marker_col = None;
            it.ordered_marker = None;
            it.cont_indent.clear();
            e.body = normalize_newlines(&it.own).into_owned(); // its lines joined by "\n"
            return;
        };
        let lines = split_lines(&it.own);
        let first = lines[0].text;
        e.prefix = first[..lm.content_start].to_string();
        it.marker_col = Some(lm.indent.col);
        it.ordered_marker = lm.ordered.then_some((lm.number, lm.bullet));
        let mut body = String::with_capacity(it.own.len());
        body.push_str(&first[lm.content_start..]);
        let code = shown_code(&read, lm.content_col);
        let mut cont: &str = "";
        let mut cont_found = false;
        for (l, code_line) in lines.iter().zip(code.lines).skip(1) {
            let t = l.text;
            let c = chars_for_columns(t, lm.content_col);
            let (hidden, blanks) = code_line.unwrap_or((c, 0));
            body.push('\n');
            body.extend(std::iter::repeat_n(' ', blanks));
            body.push_str(&t[hidden..]);
            if !cont_found && !is_blank(t) {
                cont_found = true;
                // (In front of code that opens on the first line go as many columns as are not
                // shown, or it would not keep its place behind that line.)
                let columns = columns_of(&t[..c]);
                if code
                    .of_first
                    .map_or(columns >= lm.content_col, |of| of == columns)
                {
                    cont = &t[..c];
                }
            }
        }
        it.cont_indent = if cont.is_empty() {
            default_cont_indent(&e.prefix)
        } else {
            cont.to_string()
        };
        e.body = body;
    }

    /// What derive() sets, from a block with the same text and options (keep the two in step).
    fn take_derived(to: &mut Item, from: &Item) {
        to.entry.kind = from.entry.kind;
        to.entry.heading_level = from.entry.heading_level;
        to.entry.lang.clone_from(&from.entry.lang);
        to.entry.task_status = from.entry.task_status;
        to.entry.block_id.clone_from(&from.entry.block_id);
        to.entry.prefix.clone_from(&from.entry.prefix);
        to.entry.body.clone_from(&from.entry.body);
        to.marker_col = from.marker_col;
        to.ordered_marker = from.ordered_marker;
        to.cont_indent.clone_from(&from.cont_indent);
        to.frontmatter_allowed = from.frontmatter_allowed;
        to.properties_allowed = from.properties_allowed;
        to.display_math_open = from.display_math_open;
        to.open_fence = from.open_fence;
        to.may_fence = from.may_fence;
        to.may_comment = from.may_comment;
        to.inline_summary = from.inline_summary.clone();
    }

    fn set_own(&mut self, i: usize, own: &str) {
        if *self.items[i].own == *own {
            return;
        }
        Arc::make_mut(&mut self.items[i]).set_own_arc(Arc::from(own));
        self.derive(i);
        self.touch(i);
        self.debug_assert_item_invariants(i);
    }

    #[cfg(debug_assertions)]
    fn debug_assert_item_invariants(&self, i: usize) {
        let it = &self.items[i];
        debug_assert_eq!(
            it.own_line_breaks,
            count_line_breaks(&it.own),
            "item {i} own_line_breaks drifted from own"
        );
        debug_assert_eq!(
            it.closing_line_breaks,
            count_line_breaks(&it.closing),
            "item {i} closing_line_breaks drifted from closing"
        );
        debug_assert_eq!(
            it.trailing_line_breaks,
            count_line_breaks(&it.entry.trailing),
            "item {i} trailing_line_breaks drifted from trailing"
        );
        debug_assert_eq!(
            it.has_text,
            it.own.split(['\n', '\r']).any(|line| !is_blank(line)),
            "item {i} has_text drifted from own"
        );
    }

    #[cfg(not(debug_assertions))]
    fn debug_assert_item_invariants(&self, _i: usize) {}

    /// `edited` — block `i`'s own text after an [`edit`] function ran on it alone — with the line
    /// breaks that function added written as the block's are. A one-line block has no terminator
    /// for the function to copy (it falls back to "\n"): they take the one after the block, else
    /// the document's.
    fn with_own_eol(&self, i: usize, edited: String) -> String {
        let item = &self.items[i];
        if item.own.contains(['\n', '\r']) {
            return edited;
        }
        match lines_eol(&item.own, item.eol, self.eol) {
            Eol::Lf | Eol::None => edited,
            eol => edited.replace('\n', eol.as_str()),
        }
    }

    fn touch(&mut self, i: usize) {
        Arc::make_mut(&mut self.items[i]).version += 1;
        self.epoch += 1;
    }

    fn serialize_body(&self, item: &Item, body: &str) -> String {
        let body = normalize_newlines(body);
        let eol = lines_eol(&item.own, item.eol, self.eol).as_str();
        let mut lines = body.split('\n');
        let first = lines.next().unwrap_or("");
        if item.entry.kind != BlockKind::ListItem {
            let mut out = String::with_capacity(body.len() + 8);
            out.push_str(first);
            for l in lines {
                out.push_str(eol);
                out.push_str(l);
            }
            return out;
        }
        let mut out = if first.is_empty() {
            item.entry.prefix.clone()
        } else {
            spaced_prefix(&item.entry.prefix).into_owned()
        };
        out.push_str(first);
        let default_cont;
        let cont = if item.cont_indent.is_empty() {
            default_cont = default_cont_indent(&item.entry.prefix);
            &default_cont
        } else {
            &item.cont_indent
        };
        for l in lines {
            out.push_str(eol);
            if !l.is_empty() {
                out.push_str(cont);
                out.push_str(l);
            }
        }
        out
    }

    /// Re-derive blocks whose position-dependent parse options changed: an edit before them (a
    /// removed first block, an edited frontmatter, …) can turn `key:: value` lines into page
    /// properties or back into a paragraph, exactly as a fresh parse of the text would.
    fn rederive_positional(&mut self) {
        let mut only_frontmatter_before = true;
        for i in 0..self.count() {
            let frontmatter = i == 0 && self.leading.is_empty();
            let it = &self.items[i];
            if frontmatter != it.frontmatter_allowed
                || only_frontmatter_before != it.properties_allowed
            {
                let old = it.entry.clone();
                self.derive(i);
                let now = &self.items[i].entry;
                if now.kind != old.kind
                    || now.body != old.body
                    || now.prefix != old.prefix
                    || now.heading_level != old.heading_level
                    || now.block_id != old.block_id
                    || now.task_status != old.task_status
                {
                    self.touch(i);
                }
            }
            only_frontmatter_before =
                only_frontmatter_before && self.items[i].entry.kind == BlockKind::Frontmatter;
        }
    }

    fn recompute(&mut self) {
        self.epoch += 1; // whatever led here changed the document (the typing shortcut starts over)
        self.rederive_positional();
        let mut stack: Vec<usize> = Vec::new();
        let mut line = count_line_breaks(&self.leading);
        for i in 0..self.count() {
            let old_depth = self.items[i].entry.depth;
            let (new_depth, new_parent) = if self.items[i].entry.kind != BlockKind::ListItem {
                stack.clear();
                (0, None)
            } else {
                let col = self.items[i].marker_col;
                while let Some(&top) = stack.last() {
                    if col <= self.items[top].marker_col {
                        stack.pop();
                    } else {
                        break;
                    }
                }
                let parent = stack.last().copied();
                let depth = stack.len();
                stack.push(i);
                (depth, parent)
            };
            let parent_uid = new_parent.map_or(0, |p| self.items[p].entry.uid);
            let structural_changed =
                new_depth != old_depth || parent_uid != self.items[i].parent_uid;
            if structural_changed
                || self.items[i].entry.parent != new_parent
                || self.items[i].entry.line != line
            {
                let it = Arc::make_mut(&mut self.items[i]);
                it.entry.depth = new_depth;
                it.entry.parent = new_parent;
                it.parent_uid = parent_uid;
                it.entry.line = line;
                if structural_changed {
                    it.version += 1;
                    self.epoch += 1;
                }
            }
            let it = &self.items[i];
            line += it.line_breaks() + it.trailing_line_breaks;
        }
        for i in 0..self.count() {
            let kids = self.has_children(i);
            if kids != self.items[i].has_children {
                let it = Arc::make_mut(&mut self.items[i]);
                it.has_children = kids;
                it.version += 1;
                self.epoch += 1;
            }
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            uids: self.items.iter().map(|it| it.entry.uid).collect(),
            versions: self.items.iter().map(|it| it.version).collect(),
        }
    }

    /// A `---` rule on the very first line with any `---` / `...` line below it would make
    /// everything between them YAML frontmatter on reload: a blank line before it keeps it a rule.
    fn protect_leading_rule(&mut self) {
        if self.leading_rule_safe() {
            return;
        }
        if find_frontmatter(&self.text()).is_some() {
            self.leading = self.eol.as_str().to_string();
            self.ends_are_fixed = false;
        }
    }

    /// No `---` on the very first line that is not frontmatter already: whatever the other blocks
    /// say, protect_leading_rule() has nothing to do.
    fn leading_rule_safe(&self) -> bool {
        match self.items.first() {
            None => true,
            Some(first) => {
                !self.leading.is_empty()
                    || first.entry.kind == BlockKind::Frontmatter
                    || !first.own.starts_with("---")
            }
        }
    }

    /// Lines after the first of list item `i` do not stand behind its marker: they are an
    /// ancestor's text, or wrapped with no indentation at all.
    fn shows_ancestors_text(&self, i: usize) -> bool {
        let it = &self.items[i];
        let further_out =
            |line: &str| !is_blank(line) && Some(indent_of(line).col) <= it.marker_col;
        it.own.split(['\n', '\r']).skip(1).any(further_out)
    }

    /// The blocks that can begin in a comment, as in [`CommentsRead::inside`].
    fn inside_comments(&self, comments: &mut CommentsRead) -> Range<usize> {
        if self.comment_count == 0 {
            return 0..0;
        }
        let find = || {
            let may_comment = |it: &Arc<Item>| it.may_comment;
            let last = self.items.iter().rposition(may_comment)?;
            Some(self.items.iter().position(may_comment)? + 1..last + 1)
        };
        let inside = comments
            .inside
            .get_or_insert_with(|| find().unwrap_or(0..0));
        inside.clone()
    }

    /// Does block `i` begin in a comment? In the note it has no list marker there then, and is no
    /// end of a list: its lines are read behind the items before it. `comments` as in read_blocks().
    fn begins_in_comment(&self, i: usize, comments: &mut CommentsRead) -> bool {
        self.inside_comments(comments).contains(&i) && {
            self.read_comments(i, comments);
            comments.open.has_comment()
        }
    }

    /// The items that the lines of block `i` are read behind, of those `open` before it.
    /// `comments` as in read_blocks().
    fn above_lines<'a>(
        &self,
        i: usize,
        open: &'a [usize],
        comments: &mut CommentsRead,
    ) -> &'a [usize] {
        if self.begins_in_comment(i, comments) {
            return open;
        }
        &open[..open.partition_point(|&c| Some(c) < self.items[i].marker_col)]
    }

    /// The list items that are open behind row `k`, by the columns of their markers, outermost
    /// first; `open` were open before it. (A line of an ancestor's text ends the items it does not
    /// stand behind, and a comment can make one of a line that begins in it.) `comments` as in
    /// read_blocks().
    fn read_on(&self, k: usize, open: &mut Vec<usize>, comments: &mut CommentsRead) {
        let it = &self.items[k];
        let begins_in_comment = self.begins_in_comment(k, comments);
        if begins_in_comment || (it.marker_col.is_none() && it.begins_with_comment()) {
            // The first text behind the comment ends what it does not stand in, and with none there
            // nothing ends.
            let goes_on = self.inside_comments(comments).contains(&(k + 1));
            self.read_comments(k, comments);
            let in_comments = comments_behind(&it.own, &comments.open, goes_on);
            let Some(&col) = text_columns(&it.own, &in_comments).first() else {
                return;
            };
            open.truncate(open.partition_point(|&c| c < col));
        } else {
            if it.marker_col.is_some() || it.has_text() {
                open.truncate(open.partition_point(|&c| Some(c) < it.marker_col));
            }
            if !it.may_comment && !self.shows_ancestors_text(k) {
                open.extend(it.marker_col);
                return;
            }
        }
        let read = self.read_blocks(k..k + 1, &it.own, open, comments, |read, _| {
            read.items_open_at_end.clone()
        });
        let was_open = |c: &&usize| open.contains(c);
        let innermost = read.iter().rfind(was_open).copied();
        let begun: Vec<usize> = read.iter().filter(|c| !was_open(c)).copied().collect();
        open.truncate(open.partition_point(|&c| Some(c) <= innermost));
        open.extend(begun);
    }

    /// The list items that are open where list item `i` begins and take it as a child, by the
    /// columns of their markers, outermost first. `comments` as in read_blocks().
    fn open_above(&self, i: usize, comments: &mut CommentsRead) -> Vec<usize> {
        self.open_above_next(i, &mut None, comments)
    }

    /// The outermost of the list items around block `i`, itself when nothing is around it. (The
    /// text behind a comment that a block begins with can stand in any of those before it.)
    fn outermost_above(&self, i: usize) -> usize {
        let begins_with_comment = self.items[i].begins_with_comment();
        let around = if begins_with_comment { usize::MAX } else { 0 };
        let (mut first, mut outermost) = (i, self.items[i].marker_col.unwrap_or(around));
        for (k, it) in self.items[..i].iter().enumerate().rev() {
            match it.marker_col {
                _ if outermost == 0 => break,
                Some(col) if col < outermost => (first, outermost) = (k, col),
                None if it.has_text() && !it.may_comment => break,
                _ => {}
            }
        }
        first
    }

    /// open_above() of one row after another: `read` is the row up to which the list has been read
    /// for the ones before, and what is open there.
    fn open_above_next(
        &self,
        i: usize,
        read: &mut Option<(usize, Vec<usize>)>,
        comments: &mut CommentsRead,
    ) -> Vec<usize> {
        let (from, mut open) = read
            .take()
            .unwrap_or_else(|| (i, self.open_before(i, comments)));
        for k in from..i {
            self.read_on(k, &mut open, comments);
        }
        let col = self.items[i].marker_col;
        let above = open[..open.partition_point(|&c| Some(c) < col)].to_vec();
        *read = Some((i, open));
        above
    }

    /// The list items that are open behind the rows before block `i`, as far as its lines can stand
    /// in them, by the columns of their markers, outermost first. `comments` as in read_blocks().
    fn open_before(&self, i: usize, comments: &mut CommentsRead) -> Vec<usize> {
        let mut first = self.outermost_above(i);
        // (Where a comment can hide its marker, the items count that were open before that.)
        let inside = self.inside_comments(comments);
        if inside.contains(&first) {
            first = self.outermost_above(inside.start - 1);
        }
        let mut open = Vec::new();
        for k in first..i {
            self.read_on(k, &mut open, comments);
        }
        open
    }

    /// [`read_below`] of the `lines` of the blocks `blocks`. `above`:
    /// [`above_lines`](Self::above_lines) of the first; `comments`: read up to a block before it.
    fn read_blocks<R>(
        &self,
        blocks: Range<usize>,
        lines: &str,
        above: &[usize],
        comments: &mut CommentsRead,
        take: impl FnOnce(&Structure<'_>, usize) -> R,
    ) -> R {
        let goes_on = self.inside_comments(comments).contains(&blocks.end);
        if goes_on || lines.contains("%%") {
            self.read_comments(blocks.start, comments);
        }
        read_below(above, lines, (&comments.open, goes_on), take)
    }

    /// Reads `comments` on up to block `i`.
    fn read_comments(&self, i: usize, comments: &mut CommentsRead) {
        // (For comments, code that a list item leaves open goes on behind the item, up to a line
        // that closes it.)
        for k in comments.block..i {
            let trailing = &self.items[k].entry.trailing;
            read_comments_on(&mut comments.open, &self.closed_source(k), trailing);
            comments.went_over_an_end |= comments.open.has_comment();
        }
        comments.block = i;
    }

    /// The fenced code that the text of list item `i` leaves open. `above`:
    /// [`above_lines`](Self::above_lines) of it; `comments` as in read_blocks().
    fn open_code(
        &self,
        i: usize,
        above: &[usize],
        comments: &mut CommentsRead,
    ) -> Option<UnclosedFence> {
        let it = &self.items[i];
        // (On its own the item can take a line of the ancestor's text for its own, `%%` that is in
        // code for a comment, and what is in a comment from above for its text.)
        if !it.may_fence
            || !(it.may_comment
                || self.shows_ancestors_text(i)
                || self.begins_in_comment(i, comments))
        {
            return it.open_fence;
        }
        self.read_blocks(i..i + 1, &it.own, above, comments, |read, first| {
            let mut fence = read.fence_open_at_end?;
            fence.line -= first;
            Some(fence)
        })
    }

    /// Would the code that list item `i` leaves open go on into the blocks after it when the note
    /// is read again?
    fn code_runs_on(
        &self,
        i: usize,
        fence: UnclosedFence,
        above: &[usize],
        comments: &mut CommentsRead,
    ) -> bool {
        let it = &self.items[i];
        let Some(next) = self.items[i + 1..].iter().find(|it| it.has_text()) else {
            return false;
        };
        // (A line at or before every marker ends the list's code, unless it closes it.)
        let line = first_line(&next.own);
        let marker = it
            .marker_col
            .filter(|_| !self.begins_in_comment(i, comments));
        let outermost = above.first().copied().or(marker);
        if Some(indent_of(line).col) <= outermost && !line.contains(['%', char::from(fence.ch)]) {
            return false;
        }
        // (A comment that begins behind the item can go on over other blocks.)
        let mut open = next.begins_with_comment().then(|| {
            self.read_comments(i, comments);
            comments.open.clone()
        });
        let (mut lines, mut behind, mut end) = (String::new(), 0, i);
        for (k, it) in self.items[i..].iter().enumerate() {
            lines.push_str(&it.own);
            end += 1;
            let is_in_comment = open.as_ref().is_some_and(OpenForComments::has_comment);
            if k > 0 && it.has_text() && !it.begins_with_comment() && !is_in_comment {
                break;
            }
            if let Some(open) = &mut open {
                read_comments_on(open, &it.own, &it.entry.trailing);
            }
            lines.push('\n');
            lines.push_str(&it.entry.trailing);
            if !ends_with_eol(&lines) {
                lines.push('\n');
            }
            if k == 0 {
                behind = count_line_breaks(&lines);
            }
        }
        self.read_blocks(i..end, &lines, above, comments, |read, first| {
            let mut nodes = read.nodes.iter().map(|node| &node.own);
            // (A comment from above can end in what is after the item: the fence was in it.)
            let is_fence =
                |own: &OwnLine| own.view.line == first + fence.line && own.role == LineRole::Fence;
            let code = nodes.find(|own| own.iter().any(is_fence));
            code.is_some_and(|own| own.iter().any(|own| own.view.line >= first + behind))
        })
    }

    /// Does the text of block `i` end in a comment? A line written behind it is in it, too, then.
    /// `comments` as in read_blocks().
    fn ends_in_comment(&self, i: usize, comments: &mut CommentsRead) -> bool {
        self.inside_comments(comments).contains(&(i + 1)) && {
            self.read_comments(i, comments);
            let mut open = comments.open.clone();
            comment_ranges_behind(&mut open, &split_lines(&self.items[i].own));
            open.has_comment()
        }
    }

    /// Is the line `closing` behind block `i` the end of fenced code in the note? What an edit makes
    /// of a comment, or takes out of one, can turn the marker of the block into the text of another
    /// one there, and the line would begin code. `comments` as in read_blocks().
    fn closes_code(&self, i: usize, closing: &str, comments: &mut CommentsRead) -> bool {
        // (Up to the first comment the note has the blocks that the document has.)
        let behind_comment = self.inside_comments(comments).start;
        if behind_comment == 0 || i < behind_comment {
            return true;
        }
        if comments.closes_read > MOST_READ_TO_CLOSE {
            return true;
        }
        let from = || {
            let mut first = self.outermost_above(behind_comment - 1);
            // (A text right before a list item goes on in it when a comment leaves the item empty.)
            let is_right_before =
                |it: &Item| it.marker_col.is_none() && it.entry.trailing.is_empty();
            if first > 0 && is_right_before(&self.items[first - 1]) {
                first -= 1;
            }
            let mut before = CommentsRead::default();
            self.read_comments(first, &mut before);
            (first, before.open)
        };
        let (first, open) = comments.closes_from.get_or_insert_with(from);
        let mut lines = String::new();
        for it in &self.items[*first..i] {
            lines.extend(it.lines());
            lines.push_str(&it.entry.trailing);
        }
        lines.push_str(&self.items[i].own);
        lines.push_str(closing);
        comments.closes_read += lines.len();
        read_below(&[], &lines, (open, false), |read, _| {
            let mut own = read.nodes.iter().flat_map(|node| &node.own);
            let closing = |own: &OwnLine| {
                own.view.line + 1 == read.lines.len() && own.role == LineRole::Fence
            };
            read.fence_open_at_end.is_none() && own.any(closing)
        })
    }

    /// What has to stand behind the lines of block `i` to close the fenced code of a list item: a
    /// line with the line break before it, or nothing. `open`: the list items open before it;
    /// `comments` as in read_blocks().
    fn needed_closing(&self, i: usize, open: &[usize], comments: &mut CommentsRead) -> String {
        let it = &self.items[i];
        if !it.may_fence || !self.is_list_item(i) {
            return String::new();
        }
        let above = self.above_lines(i, open, comments);
        match self.open_code(i, above, comments) {
            Some(fence)
                if self.code_runs_on(i, fence, above, comments)
                    && !self.ends_in_comment(i, comments) =>
            {
                let eol = lines_eol(&it.own, it.eol, self.eol).as_str();
                let mut closing = format!("{eol}{}", it.closing_line(fence));
                if !self.closes_code(i, &closing, comments) {
                    closing.clear();
                }
                closing
            }
            _ => String::new(),
        }
    }

    /// Fenced code that a list item leaves open is closed where it would take in the blocks after
    /// it (SYNTAX §4): read again, they are the blocks the outline shows. The line is the
    /// document's, as the blank lines between blocks are: none of the block's text, and gone when
    /// nothing needs it any more.
    ///
    /// Outside lists code left open goes on to the end of the note, as Markdown has it: there the
    /// blocks typed after its first line are its next lines.
    fn close_fences(&mut self) {
        if self.fence_count == 0 {
            self.fences_normalised = true;
            return;
        }
        let mut open: Vec<usize> = Vec::new();
        let mut comments = CommentsRead::default();
        for i in 0..self.count() {
            let closing = self.needed_closing(i, &open, &mut comments);
            if *closing != *self.items[i].closing {
                let old = self.items[i].flags();
                Arc::make_mut(&mut self.items[i]).set_closing_arc(Arc::from(closing));
                let new = self.items[i].flags();
                self.adjust_flags(old, new);
                self.touch(i);
            }
            self.read_on(i, &mut open, &mut comments);
        }
        self.fences_normalised = true;
    }

    /// A line that closes the code of a block, and that the blocks after it do not need (any more),
    /// is the block's own text: something else than close_fences() wrote it.
    fn keep_needed_closings(&mut self) {
        if self.fence_count == 0 {
            return;
        }
        let mut open: Vec<usize> = Vec::new();
        let mut comments = CommentsRead::default();
        for i in 0..self.count() {
            let it = &self.items[i];
            if !it.closing.is_empty()
                && *self.needed_closing(i, &open, &mut comments) != *it.closing
            {
                let old = self.items[i].flags();
                let closed = Arc::from(self.closed_source(i));
                let item = Arc::make_mut(&mut self.items[i]);
                item.set_own_arc(closed);
                item.set_closing_arc(empty_text());
                let mid = self.items[i].flags();
                self.adjust_flags(old, mid);
                self.derive(i);
            }
            self.read_on(i, &mut open, &mut comments);
        }
    }

    /// close_fences() has nothing to do, whatever block `i` was changed to: the lines that close
    /// its code, and that of the block with text before it, stay as they are.
    fn closings_stand(&self, i: usize) -> bool {
        let stands = |k: usize| {
            let it = &self.items[k];
            if !self.is_list_item(k) || !it.may_fence {
                return it.closing.is_empty();
            }
            let mut comments = CommentsRead::default();
            let open = self.open_before(k, &mut comments);
            *self.needed_closing(k, &open, &mut comments) == *it.closing
        };
        let before = (0..i).rev().find(|&k| self.items[k].has_text());
        stands(i) && before.is_none_or(|k| stands(k) && !self.may_hide_more_after_code(k))
    }

    /// Block `i` has what may be the end of a comment, and there may be code left open before it.
    /// The code goes on behind the comment, too, whatever blocks that hides.
    fn may_hide_more_after_code(&self, i: usize) -> bool {
        self.items[i].may_comment && self.items[..i].iter().any(|it| it.may_fence)
    }

    /// The text of block `i` can decide on the code that another block leaves open: on what is in a
    /// comment, and with it on the items that the lines behind it stand in.
    fn decides_on_open_code(&self, i: usize) -> bool {
        if self.fence_count == 0 {
            return false;
        }
        let (before, later) = (&self.items[..i], &self.items[i + 1..]);
        let (may_fence, may_comment) = (
            |it: &Arc<Item>| it.may_fence,
            |it: &Arc<Item>| it.may_comment,
        );
        let is_code_later = later.iter().any(may_fence);
        if self.items[i].may_comment {
            return is_code_later || before.iter().any(may_fence);
        }
        if self.items[i].may_fence && is_code_later && later.iter().any(may_comment) {
            return true;
        }
        if self.comment_count == 0 {
            return false;
        }
        // (In a note with comments any text can: see closes_code().)
        let leaves_open = |it: &Arc<Item>| it.open_fence.is_some() || !it.closing.is_empty();
        let mut comments = CommentsRead::default();
        let inside = self.inside_comments(&mut comments);
        inside.end > 0
            && (self.items.iter().any(leaves_open)
                || !inside.is_empty() && self.items.iter().any(may_fence) && {
                    self.read_comments(inside.end - 1, &mut comments);
                    comments.went_over_an_end
                })
    }

    /// A block whose `$$` line opens a display formula it does not close: read again, the formula
    /// would go on over the lines after the block up to a blank line, and a line that is only `$$`
    /// there would close it — every block in between would be formula text. A blank line after the
    /// block keeps the blocks the editor shows (SYNTAX §11: a blank line ends such a formula).
    fn separate_display_math(&mut self) {
        if self.open_math_count == 0 {
            return;
        }
        // A line that closes the formula: only `$$`, comments aside (as the parser reads it).
        fn may_close(line: &str) -> bool {
            if !line.contains("%%") {
                return line.trim() == "$$";
            }
            mask_ranges(line, &comments_in(line)).trim() == "$$"
        }
        // A search that found nothing stopped at the block with a blank line: no block before it
        // closes a formula, so a block before it needs no search (linear on an outline of `- $$`
        // items).
        let mut no_close_before = 0;
        let mut i = 0;
        while i + 1 < self.count() {
            if !self.items[i].display_math_open
                || !self.items[i].entry.trailing.is_empty()
                || i < no_close_before
            {
                i += 1;
                continue;
            }
            let mut closes = false;
            let mut stop = self.count(); // where the search ended without a closing line
            let mut j = i + 1;
            while j < self.count() && !closes {
                let mut blank = false;
                for l in split_lines(&self.items[j].own) {
                    blank = is_blank(l.text);
                    closes = !blank && may_close(l.text);
                    if blank || closes {
                        break;
                    }
                }
                if !closes && (blank || !self.items[j].entry.trailing.is_empty()) {
                    stop = j;
                    break;
                }
                j += 1;
            }
            if !closes {
                no_close_before = stop;
                i += 1;
                continue;
            }
            let doc_eol = self.eol;
            let it = Arc::make_mut(&mut self.items[i]);
            if it.eol.is_none() {
                it.eol = doc_eol;
            }
            it.set_trailing_arc(Arc::from(doc_eol.as_str()));
            self.ends_are_fixed = false;
            self.touch(i);
            i += 1;
        }
    }

    /// The normalisations every edit ends with, recompute() and the row changes since `before`.
    fn finish(
        &mut self,
        before: &Snapshot,
        focus: Option<usize>,
        cursor: Option<usize>,
    ) -> EditResult {
        if !self.renumbered.is_empty() {
            self.close_fences(); // (the rows below are read as what the outline shows)
            self.follow_numbers();
        }
        self.normalise();
        self.row_changes(before, focus, cursor)
    }

    /// What the blocks around an edit need to stay the blocks the outline shows.
    fn normalise(&mut self) {
        self.protect_leading_rule();
        self.close_fences();
        self.separate_display_math();
        self.recompute();
    }

    /// The row changes since `before`: removed, moved, inserted rows, then rows whose version
    /// changed.
    fn row_changes(
        &self,
        before: &Snapshot,
        focus: Option<usize>,
        cursor: Option<usize>,
    ) -> EditResult {
        let mut r = EditResult {
            changes: Vec::new(),
            focus,
            cursor,
        };
        let count = self.count();
        // The same blocks in the same order: only the versions are compared.
        if before.uids.len() == count
            && before
                .uids
                .iter()
                .zip(&self.items)
                .all(|(&u, it)| u == it.entry.uid)
        {
            let mut i = 0;
            while i < count {
                if before.versions[i] == self.items[i].version {
                    i += 1;
                    continue;
                }
                let first = i;
                while i < count && before.versions[i] != self.items[i].version {
                    i += 1;
                }
                r.changes
                    .push(BlockChange::new(BlockChangeType::Changed, first, i - first));
            }
            return r;
        }
        let old_version: BTreeMap<u64, u64> = before
            .uids
            .iter()
            .copied()
            .zip(before.versions.iter().copied())
            .collect();
        let now: BTreeSet<u64> = self.items.iter().map(|it| it.entry.uid).collect();

        // 1. Removed rows (runs from the end so earlier indices stay valid).
        let mut work = before.uids.clone();
        let mut k = work.len();
        while k > 0 {
            if now.contains(&work[k - 1]) {
                k -= 1;
                continue;
            }
            let end = k;
            while k > 0 && !now.contains(&work[k - 1]) {
                k -= 1;
            }
            r.changes
                .push(BlockChange::new(BlockChangeType::Removed, k, end - k));
            work.drain(k..end);
        }
        // 2. Moves: bring the remaining rows into their new order (always moving rows up).
        let target: Vec<u64> = self
            .items
            .iter()
            .map(|it| it.entry.uid)
            .filter(|u| old_version.contains_key(u))
            .collect();
        let mut p = 0;
        while p < target.len() {
            if work[p] == target[p] {
                p += 1;
                continue;
            }
            let Some(q) = work[p + 1..]
                .iter()
                .position(|&u| u == target[p])
                .map(|q| q + p + 1)
            else {
                break;
            };
            let mut len = 1;
            while p + len < target.len() && q + len < work.len() && work[q + len] == target[p + len]
            {
                len += 1;
            }
            r.changes.push(BlockChange {
                kind: BlockChangeType::Moved,
                first: q,
                count: len,
                destination: Some(p),
            });
            work[p..q + len].rotate_left(q - p);
            p += len;
        }
        // 3. Inserted rows (runs in ascending order of their final position).
        let mut i = 0;
        while i < count {
            if old_version.contains_key(&self.items[i].entry.uid) {
                i += 1;
                continue;
            }
            let first = i;
            while i < count && !old_version.contains_key(&self.items[i].entry.uid) {
                i += 1;
            }
            r.changes.push(BlockChange::new(
                BlockChangeType::Inserted,
                first,
                i - first,
            ));
        }
        // 4. Changed rows.
        let changed = |i: usize| {
            old_version
                .get(&self.items[i].entry.uid)
                .is_some_and(|&v| v != self.items[i].version)
        };
        let mut i = 0;
        while i < count {
            if !changed(i) {
                i += 1;
                continue;
            }
            let first = i;
            while i < count && changed(i) {
                i += 1;
            }
            r.changes
                .push(BlockChange::new(BlockChangeType::Changed, first, i - first));
        }
        r
    }

    // --- outline helpers -------------------------------------------------------------------------

    /// Number of frontmatter / page-property blocks at the top: they only work there, so they
    /// never move and nothing is moved or inserted above them.
    fn pinned_count(&self) -> usize {
        self.items
            .iter()
            .take_while(|it| it.entry.kind == BlockKind::Frontmatter)
            .count()
    }

    fn is_list_item(&self, i: usize) -> bool {
        self.items[i].entry.kind == BlockKind::ListItem
    }

    fn is_text_block(&self, i: usize) -> bool {
        matches!(
            self.items[i].entry.kind,
            BlockKind::ListItem | BlockKind::Paragraph | BlockKind::Heading
        )
    }

    fn subtree_end(&self, i: usize) -> usize {
        if !self.is_list_item(i) {
            return i + 1;
        }
        let depth = self.items[i].entry.depth;
        let mut j = i + 1;
        while j < self.count() && self.is_list_item(j) && self.items[j].entry.depth > depth {
            j += 1;
        }
        j
    }

    fn prev_sibling(&self, i: usize) -> Option<usize> {
        let depth = self.items[i].entry.depth;
        let parent = self.items[i].entry.parent;
        for j in (0..i).rev() {
            let e = &self.items[j].entry;
            if e.depth < depth {
                return None;
            }
            if e.depth == depth {
                return (e.parent == parent).then_some(j);
            }
        }
        None
    }

    fn next_sibling(&self, i: usize) -> Option<usize> {
        let j = self.subtree_end(i);
        let e = &self.items.get(j)?.entry;
        (e.depth == self.items[i].entry.depth && e.parent == self.items[i].entry.parent)
            .then_some(j)
    }

    fn leading_whitespace(&self, i: usize) -> &str {
        if !self.is_list_item(i) {
            return "";
        }
        leading_blanks(&self.items[i].own)
    }

    fn indent_unit(&self) -> String {
        for i in 0..self.count() {
            let Some(p) = self.items[i].entry.parent else {
                continue;
            };
            if !self.is_list_item(i) {
                continue;
            }
            let ws = self.leading_whitespace(i);
            let pws = self.leading_whitespace(p);
            if ws.len() > pws.len() && ws.starts_with(pws) {
                return ws[pws.len()..].to_string();
            }
        }
        "\t".to_string()
    }

    /// The indentation of the first child of list item `parent`, whose text begins at `text_col`:
    /// the note's own step further in where every Markdown reader sees a child there
    /// ([`is_child_column`]), else up to the parent's text — with tabs in a list that is indented
    /// with them.
    fn child_indent(&self, parent: usize, text_col: usize) -> String {
        let ws = self.leading_whitespace(parent);
        let unit = self.indent_unit();
        let mut indent = format!("{ws}{unit}");
        if !is_child_column(columns_of(&indent), text_col) {
            let tabs = unit.contains('\t') && !ws.ends_with(' ');
            indent.truncate(ws.len());
            while columns_of(&indent) < text_col {
                indent.push(if tabs { '\t' } else { ' ' });
            }
        }
        indent
    }

    fn sibling_prefix(&self, reference: usize, increment: bool) -> String {
        let prefix = spaced_prefix(&self.items[reference].entry.prefix).into_owned();
        let Some(lm) = marker_of_prefix(&prefix) else {
            return "- ".to_string();
        };
        if !lm.ordered {
            return prefix;
        }
        // Lazy numbering ("1. 1. 1.": a sibling has the same number) keeps the same number.
        let same_number = |other: Option<usize>| {
            other.is_some_and(|o| {
                self.is_list_item(o)
                    && marker_of_prefix(&self.items[o].entry.prefix)
                        .is_some_and(|olm| olm.ordered && olm.number == lm.number)
            })
        };
        let mut number = lm.number;
        if increment
            && !same_number(self.prev_sibling(reference))
            && !same_number(self.next_sibling(reference))
        {
            number += 1;
        }
        format!(
            "{}{number}{}",
            &prefix[..lm.marker_from],
            &prefix[lm.marker_end - 1..]
        )
    }

    fn child_prefix(&self, parent: usize) -> String {
        if self.has_children(parent) {
            return self.sibling_prefix(parent + 1, false);
        }
        let marker = match marker_of_prefix(&self.items[parent].entry.prefix) {
            Some(lm) if lm.ordered => format!("1{}", lm.bullet as char),
            Some(lm) => (lm.bullet as char).to_string(),
            None => "-".to_string(),
        };
        let indent = self.child_indent(parent, self.text_column_of(parent));
        format!("{indent}{marker} ")
    }

    fn shift_indent(&mut self, first: usize, end: usize, from: &str, to: &str) {
        if from == to {
            return;
        }
        for i in first..end {
            let shifted = reindent(&self.items[i].own, from, to);
            self.set_own(i, &shifted);
        }
    }

    /// All that is under list item `i`, with its children at indentation `to`.
    fn children_at(&self, i: usize, to: &str) -> MovedItems {
        let mut out = MovedItems::new();
        let mut from = "";
        for k in i + 1..self.subtree_end(i) {
            if self.items[k].entry.parent == Some(i) {
                // (Each child by its own indentation: siblings need not be indented alike.)
                from = self.leading_whitespace(k);
            }
            let first = first_line(&self.items[k].own);
            let Some(was) = Place::of(first) else {
                continue;
            };
            let want = (was.marker + columns_of(to)).saturating_sub(columns_of(from));
            let ws = indent_to(want, leading_blanks(first), from, to);
            let first = Some(item_line_at(first, &ws));
            out.insert(k, MovedItem { was, first });
        }
        out
    }

    /// List item `i` and rows under it, `moved`, get other first lines, and their text goes along
    /// wherever it is shown ([`lines_along`]). `above`: [`open_above`](Self::open_above) of the item.
    fn move_items(&mut self, i: usize, moved: MovedItems, above: &[usize]) {
        let rows = i..self.subtree_end(i);
        let mut text = String::new();
        let mut starts = Vec::with_capacity(rows.len()); // the line each row begins on
        let mut line = 0;
        for it in &self.items[rows.clone()] {
            starts.push(line);
            let from = text.len();
            text.extend(it.lines());
            text.push_str(&it.entry.trailing);
            if !ends_with_eol(&text) {
                text.push('\n');
            }
            line += count_line_breaks(&text[from..]);
        }
        let above = markers_at(&columns_above(above, &text, &comments_in(&text)));
        let first = count_line_breaks(&above);
        let moved = moved
            .into_iter()
            .map(|(k, item)| (first + starts[k - i], item))
            .collect();
        let lines = lines_along(&(above + &text), &moved);
        for (k, start) in rows.zip(starts) {
            let own = with_line_breaks(&lines[first + start..], &self.items[k].own);
            self.set_own(k, &own);
        }
    }

    /// The rows as the outline shows them, for keep_outline().
    fn shown_rows(&self) -> Vec<ShownRow> {
        let (mut open, mut comments) = (Vec::new(), CommentsRead::default());
        let row = |(i, it): (usize, &Arc<Item>)| {
            let mut above = Vec::new();
            if let Some(col) = it.marker_col.filter(|_| self.shows_ancestors_text(i)) {
                let further_out = &open[..open.partition_point(|&c| c < col)];
                above = columns_above(further_out, &it.own, &comments_in(&it.own));
            }
            self.read_on(i, &mut open, &mut comments);
            ShownRow {
                own: it.own.clone(),
                depth: it.entry.depth,
                above,
            }
        };
        self.items.iter().enumerate().map(row).collect()
    }

    /// An edit has written the rows `moved` at their new indentations; `shown` is every row in its
    /// new order, at the depth the outline gives it. Rows whose new bytes read back as something
    /// else are written anew from their old ones, by columns: a tab is worth fewer columns behind
    /// spaces, and siblings need not be indented alike, so a row can have come out beside its
    /// parent or under its sibling, or a line of it outside its list. What is under such a row goes
    /// with it. The row after the moved ones is written only when a list has joined the one before
    /// it: it then comes out to that one.
    fn keep_outline(&mut self, shown: &[ShownRow], moved: Range<usize>) {
        // Siblings of the row after the moved ones: not before its column, or it would be a child
        // of the last of them.
        let next = (moved.end < self.count() && self.is_list_item(moved.end)).then(|| {
            let depth = shown[moved.end].depth;
            let from = (moved.start..moved.end)
                .rev()
                .take_while(|&k| self.is_list_item(k) && shown[k].depth >= depth)
                .last();
            (from.unwrap_or(moved.end), depth)
        });
        let mut path: Vec<usize> = Vec::new(); // the last row at each depth, to the row before
        let mut anew = vec![false; self.count()]; // the rows given another indentation here
        let mut joined = false;
        let (mut open, mut comments) = (None, CommentsRead::default()); // see open_above_next()
        for i in 0..self.count() {
            let in_moved = moved.contains(&i);
            let Some(mut col) = self.items[i].marker_col else {
                // (Only lists have an indentation to give and take.)
                if in_moved {
                    self.set_own(i, &shown[i].own);
                }
                // An indented block after a list whose items moved out would continue the last one.
                let list = path.first().and_then(|&r| self.items[r].marker_col);
                if i >= moved.start
                    && list.is_some_and(|col| indent_of(&self.items[i].own).col > col)
                {
                    self.ensure_separated(Some(i - 1));
                }
                if i >= moved.end {
                    break; // the list ends, and with it what depends on the moved rows
                }
                path.clear();
                continue;
            };
            let depth = shown[i].depth.min(path.len());
            if i >= moved.start {
                let parent = depth.checked_sub(1).map(|d| path[d]);
                if let Some(p) = parent.filter(|&p| anew[p]) {
                    // As it stood under its parent, by the same whitespace.
                    let (from, to) = (leading_blanks(&shown[p].own), self.leading_whitespace(p));
                    let shifted = reindent(&shown[i].own, from, to);
                    col = indent_of(&shifted).col;
                    self.set_own(i, &shifted);
                    anew[i] = true;
                }
                let column = |r: usize| self.items[r].marker_col.unwrap_or(0);
                let before = path.get(depth).copied();
                let was = indent_of(&shown[i].own).col;
                // (A top-level item that is no code to others must not become it for the sake of
                // the list after it, nor hand such an indentation on to the next one it passes.)
                let after = next
                    .filter(|&(from, d)| in_moved && i >= from && depth == d)
                    .map(|_| moved.end)
                    .filter(|&r| depth > 0 || column(r) < CODE_COLUMN || column(r) <= was);
                let mut want = col;
                if let Some(p) = parent
                    && col <= column(p)
                {
                    // As far under its parent as it was.
                    let step = was.saturating_sub(indent_of(&shown[p].own).col);
                    want = column(p) + step.max(1);
                }
                want = after.map_or(want, |r| want.max(column(r)));
                want = before.map_or(want, |r| want.min(column(r)));
                let ws = if want == col {
                    self.leading_whitespace(i).to_string()
                } else if let Some(r) = [before, after]
                    .into_iter()
                    .flatten()
                    .find(|&r| column(r) == want)
                {
                    self.leading_whitespace(r).to_string()
                } else {
                    let (from, to) = parent.map_or(("", ""), |p| {
                        (leading_blanks(&shown[p].own), self.leading_whitespace(p))
                    });
                    indent_to(want, leading_blanks(&shown[i].own), from, to)
                };
                let root = if depth == 0 { want } else { column(path[0]) };
                if want != col {
                    joined |= !in_moved;
                    anew[i] = true;
                }
                let own = &shown[i].own;
                // (The lines of an item that got another number still stand for the one it had.)
                let had = self.renumbered.get(&self.items[i].entry.uid).cloned();
                let as_it_stands = |own: &Arc<str>| match &had {
                    Some(marker) => Arc::from(with_marker(own, marker)),
                    None => own.clone(),
                };
                let stood = as_it_stands(own);
                let reads_as_before = || {
                    let stands = as_it_stands(&self.items[i].own);
                    wrapped_lines_read_as(&stands, &stood, &shown[i].above, root)
                };
                if want != col || ((in_moved || joined) && !reads_as_before()) {
                    let root_was = shown[i].above.first().copied();
                    let placed = place_item(&stood, &ws, root, root_was);
                    self.set_own(i, &placed);
                    if let Some(marker) = marker_of(own).filter(|_| had.is_some()) {
                        self.set_own(i, &with_marker(&placed, marker));
                    }
                }
                // (An ancestor's code can be another item's now, before whose marker it would end.)
                let ancestors = !shown[i].above.is_empty();
                if (anew[i] || in_moved || ancestors) && may_fence(own) {
                    let text = markers_at(&shown[i].above) + own;
                    let read = parse_structure(&text, StructureOptions::default());
                    let now = split_lines(&self.items[i].own);
                    let mut lines: Vec<String> = now.iter().map(|l| l.text.to_string()).collect();
                    let above = self.open_above_next(i, &mut open, &mut comments);
                    keep_code(&read, &mut lines, above);
                    let with_code = with_line_breaks(&lines, &self.items[i].own);
                    self.set_own(i, &with_code);
                }
            }
            path.truncate(depth);
            path.push(i);
        }
    }

    /// What renumber_children() writes: (block, number) for every ordered item among the children
    /// of `parent` (`None`: the top level) whose number is not the one its run gives it.
    fn renumbering(&self, parent: Option<usize>, restart_uid: u64) -> Vec<(usize, u32)> {
        if self.ordered_count == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut children = Vec::new();
        for i in parent.map_or(0, |p| p + 1)..self.count() {
            let e = self.at(i);
            if let Some(p) = parent
                && e.depth <= self.at(p).depth
            {
                break;
            }
            if e.parent == parent && (parent.is_some() || e.depth == 0) {
                children.push(i);
            }
        }
        // Runs of consecutive ordered items with the same delimiter.
        let mut k = 0;
        while k < children.len() {
            let Some((first_num, first_bullet)) = self.items[children[k]].ordered_marker else {
                k += 1;
                continue;
            };
            let mut run = vec![children[k]];
            let mut numbers = vec![first_num];
            let mut j = k + 1;
            while j < children.len() {
                match self.items[children[j]].ordered_marker {
                    Some((num, bullet)) if bullet == first_bullet => {
                        run.push(children[j]);
                        numbers.push(num);
                    }
                    _ => break,
                }
                j += 1;
            }
            k = j;
            let lazy = run.len() >= 2 && numbers.iter().all(|&n| n == numbers[0]);
            if lazy {
                continue;
            }
            // A run that an operation has just started (its first item is `restart_uid`) counts
            // from 1. Otherwise the run keeps its smallest number as start (a moved first item
            // keeps "1.").
            let start = if restart_uid != 0 && self.at(run[0]).uid == restart_uid {
                1
            } else {
                numbers.iter().copied().min().unwrap_or(1)
            };
            for (r, &row) in run.iter().enumerate() {
                let want = start + r as u32;
                if numbers[r] != want {
                    out.push((row, want));
                }
            }
        }
        out
    }

    fn renumber_children(&mut self, parent: Option<usize>, restart_uid: u64) {
        // The numbers first, then the texts: writing one item's number changes nothing another
        // item's number is read from (its kind, its marker).
        for (i, want) in self.renumbering(parent, restart_uid) {
            let own = self.items[i].own.clone();
            // The first line's marker ("2." may end that line, its text on the next ones).
            let Some(marker) = marker_of(&own) else {
                continue;
            };
            let uid = self.items[i].entry.uid;
            let was = self.renumbered.entry(uid);
            was.or_insert_with(|| marker.to_string());
            let delimiter = &marker[marker.len() - 1..];
            self.set_own(i, &with_marker(&own, &format!("{want}{delimiter}")));
        }
    }

    /// An item whose number has a digit more or less after the edit (however often it was counted
    /// anew on the way) takes the other lines of its text along, and its children when other
    /// Markdown readers would no longer see one of them as such.
    fn follow_numbers(&mut self) {
        let renumbered = std::mem::take(&mut self.renumbered);
        let (mut open, mut comments) = (Vec::new(), CommentsRead::default());
        let mut changed = Vec::new(); // the item, its place before and after, open_above() it
        for i in 0..self.count() {
            let it = &self.items[i];
            if let Some(marker) = renumbered.get(&it.entry.uid)
                && let first = first_line(&it.own)
                && let Some(was) = Place::of(&with_marker(first, marker))
                && let Some(is) = Place::of(first).filter(|&is| is != was)
            {
                let above = open.partition_point(|&col| col < is.marker);
                changed.push((i, was, is, open[..above].to_vec()));
            }
            self.read_on(i, &mut open, &mut comments);
        }
        // (The last ones first: where a child goes with its parent, its lines stand for its own
        // number already.)
        for (i, was, is, above) in changed.into_iter().rev() {
            self.follow_number(i, (was, is), &above);
        }
    }

    /// follow_numbers() of list item `i`; `above` as in move_items().
    fn follow_number(&mut self, i: usize, (was, is): (Place, Place), above: &[usize]) {
        let first = Some(first_line(&self.items[i].own).to_string());
        let lost = (i + 1..self.subtree_end(i)).any(|k| {
            let it = &self.items[k];
            let col = it.marker_col.unwrap_or(0);
            it.entry.parent == Some(i)
                && is_child_column(col, was.text)
                && !is_child_column(col, is.text)
        });
        // (All of them to one column: one that stays could be the parent of the next.)
        let mut moved = if lost {
            self.children_at(i, &self.child_indent(i, is.text))
        } else {
            MovedItems::new()
        };
        moved.insert(i, MovedItem { was, first });
        self.move_items(i, moved, above);
    }

    /// The column at which other Markdown readers see the text of list item `i` begin.
    fn text_column_of(&self, i: usize) -> usize {
        marker_of_prefix(&self.items[i].entry.prefix)
            .map_or(columns_of(self.leading_whitespace(i)) + 2, |lm| {
                text_column(&lm)
            })
    }

    /// renumber_around() of block `i` would change nothing: the ordered lists among its siblings
    /// and its children count as they should.
    fn numbering_settled(&self, i: usize) -> bool {
        self.renumbering(self.items[i].entry.parent, 0).is_empty()
            && (!self.is_list_item(i) || self.renumbering(Some(i), 0).is_empty())
    }

    fn renumber_around(&mut self, uid: u64) {
        let Some(i) = self.index_of_uid(uid) else {
            return;
        };
        self.renumber_children(self.items[i].entry.parent, 0);
        if self.is_list_item(i) {
            self.renumber_children(Some(i), 0);
        }
    }

    /// Block `i + 1` is an indented non-list block right after list item `i`.
    fn continues_list_item(&self, i: usize) -> bool {
        self.is_list_item(i)
            && !self.is_list_item(i + 1)
            && self.at(i + 1).kind != BlockKind::Frontmatter
            && indent_of(&self.items[i + 1].own).chars > 0
    }

    /// ensure_separated(i) would change nothing.
    fn separated(&self, i: Option<usize>) -> bool {
        let Some(i) = i else {
            return true;
        };
        if i + 1 >= self.count() {
            return true;
        }
        if self.continues_list_item(i) {
            return false;
        }
        let it = &self.items[i];
        !it.entry.trailing.is_empty() || !needs_blank_line(it.entry.kind, self.at(i + 1).kind)
    }

    fn ensure_separated(&mut self, i: Option<usize>) {
        let Some(i) = i else {
            return;
        };
        if i + 1 >= self.count() {
            return;
        }
        // An indented non-list block after a list item would continue that item: unindent it.
        if self.continues_list_item(i) {
            let unindented = unindent(&self.items[i + 1].own);
            self.set_own(i + 1, &unindented);
        }
        let next_kind = self.at(i + 1).kind;
        let doc_eol = self.eol;
        if !self.items[i].entry.trailing.is_empty()
            || !needs_blank_line(self.items[i].entry.kind, next_kind)
        {
            return;
        }
        let it = Arc::make_mut(&mut self.items[i]);
        if it.eol.is_none() {
            it.eol = doc_eol;
        }
        it.set_trailing_arc(Arc::from(doc_eol.as_str()));
        self.ends_are_fixed = false;
        self.touch(i);
    }

    fn fix_ends(&mut self) {
        if self.ends_are_fixed {
            return;
        }
        let doc_eol = self.eol;
        if !self.items.is_empty() && !self.leading.is_empty() && !ends_with_eol(&self.leading) {
            self.leading.push_str(doc_eol.as_str());
        }
        for i in 0..self.count().saturating_sub(1) {
            let needs_eol = self.items[i].eol.is_none();
            let needs_trailing_eol = !self.items[i].entry.trailing.is_empty()
                && !ends_with_eol(&self.items[i].entry.trailing);
            if needs_eol || needs_trailing_eol {
                let it = Arc::make_mut(&mut self.items[i]);
                if needs_eol {
                    it.eol = doc_eol;
                }
                if needs_trailing_eol {
                    let next = Arc::from(format!("{}{}", it.entry.trailing, doc_eol.as_str()));
                    it.set_trailing_arc(next);
                    it.version += 1;
                    self.epoch += 1;
                }
            }
        }
        let final_newline = self.final_newline;
        if let Some(last) = self.items.last() {
            let tail_eol = if last.entry.trailing.is_empty() {
                !last.eol.is_none()
            } else {
                ends_with_eol(&last.entry.trailing)
            };
            if final_newline && !tail_eol {
                let last = Arc::make_mut(self.items.last_mut().unwrap());
                if last.entry.trailing.is_empty() {
                    last.eol = doc_eol;
                } else {
                    let next = Arc::from(format!("{}{}", last.entry.trailing, doc_eol.as_str()));
                    last.set_trailing_arc(next);
                }
            } else if !final_newline && tail_eol && last.entry.trailing.is_empty() {
                let last = Arc::make_mut(self.items.last_mut().unwrap());
                last.eol = Eol::None;
            }
        }
        self.ends_are_fixed = true;
    }

    /// fix_ends() would change nothing.
    fn ends_fixed(&self) -> bool {
        self.ends_are_fixed || self.compute_ends_fixed()
    }

    fn compute_ends_fixed(&self) -> bool {
        let Some(last) = self.items.last() else {
            return true;
        };
        if !self.leading.is_empty() && !ends_with_eol(&self.leading) {
            return false;
        }
        for it in &self.items[..self.count() - 1] {
            if it.eol.is_none()
                || (!it.entry.trailing.is_empty() && !ends_with_eol(&it.entry.trailing))
            {
                return false;
            }
        }
        let tail_eol = if last.entry.trailing.is_empty() {
            !last.eol.is_none()
        } else {
            ends_with_eol(&last.entry.trailing)
        };
        if self.final_newline {
            tail_eol
        } else {
            !(tail_eol && last.entry.trailing.is_empty())
        }
    }

    fn insert_item(&mut self, pos: usize, mut item: Item, take_trailing_from_previous: bool) {
        let doc_eol = self.eol;
        if take_trailing_from_previous && pos > 0 {
            let prev = Arc::make_mut(&mut self.items[pos - 1]);
            let taken_trailing = std::mem::replace(&mut prev.entry.trailing, empty_text());
            prev.trailing_line_breaks = 0;
            item.set_trailing_arc(taken_trailing);
            item.eol = if prev.eol.is_none() {
                Eol::None
            } else {
                doc_eol
            };
            if prev.eol.is_none() {
                prev.eol = doc_eol;
            }
            if !item.entry.trailing.is_empty() {
                self.touch(pos - 1);
            }
        } else {
            item.eol = doc_eol;
            item.set_trailing_arc(empty_text());
        }
        self.add_flags(item.flags());
        self.items.insert(pos, Arc::new(item));
        self.ends_are_fixed = false;
        self.fences_normalised = false;
        self.rebuild_uid_index();
        self.debug_assert_item_invariants(pos);
    }

    fn remove_items(&mut self, first: usize, end: usize) {
        // Rows that ended the document without a final line break: the block before them ends it
        // so too, unless blank lines follow it.
        let no_final_break = end == self.count() && self.items[end - 1].eol.is_none();
        self.items.drain(first..end);
        if no_final_break && first > 0 && self.items[first - 1].entry.trailing.is_empty() {
            Arc::make_mut(&mut self.items[first - 1]).eol = Eol::None;
        }
        self.ends_are_fixed = false;
        self.fences_normalised = false;
        self.rebuild_summary_and_index();
    }

    fn swap_ranges(&mut self, a0: usize, b0: usize, b1: usize) {
        let ws_a = self.leading_whitespace(a0).to_string();
        let ws_b = self.leading_whitespace(b0).to_string();
        let both_lists = self.is_list_item(a0) && self.is_list_item(b0);
        // Separators stay where they are: the one between the two ranges and the one after them.
        let (last_a, last_b) = (b0 - 1, b1 - 1);
        if self.items[last_a].entry.trailing != self.items[last_b].entry.trailing {
            Arc::make_mut(&mut self.items[last_a]).version += 1;
            Arc::make_mut(&mut self.items[last_b]).version += 1;
        }
        let trailing_a = self.items[last_a].entry.trailing.clone();
        let trailing_b = self.items[last_b].entry.trailing.clone();
        let eol_a = self.items[last_a].eol;
        let eol_b = self.items[last_b].eol;
        {
            let a = Arc::make_mut(&mut self.items[last_a]);
            a.set_trailing_arc(trailing_b);
            a.eol = eol_b;
        }
        {
            let b = Arc::make_mut(&mut self.items[last_b]);
            b.set_trailing_arc(trailing_a);
            b.eol = eol_a;
        }
        let mut shown = self.shown_rows();
        shown[a0..b1].rotate_left(b0 - a0);
        self.items[a0..b1].rotate_left(b0 - a0);
        self.ends_are_fixed = false;
        self.fences_normalised = false;
        self.rebuild_uid_index();
        // Keep each position's indentation so siblings stay siblings.
        let nb = b1 - b0;
        if both_lists && ws_a != ws_b {
            self.shift_indent(a0, a0 + nb, &ws_b, &ws_a);
            self.shift_indent(a0 + nb, b1, &ws_a, &ws_b);
        }
        self.keep_outline(&shown, a0..b1);
    }

    // --- operations ------------------------------------------------------------------------------

    /// Replace the body of block `i`. Continuation lines of a list item get the block's
    /// indentation; "\r\n" in `text` is accepted. The block's kind follows its new text (typing
    /// "# " makes a heading, "- " a list item, …).
    pub fn set_body(&mut self, i: usize, text: &str) -> EditResult {
        if i >= self.count() {
            return EditResult::default();
        }
        let body = normalize_newlines(text);
        if *body == self.at(i).body {
            return EditResult::default();
        }
        let own = self.serialize_body(&self.items[i], &body);
        self.set_own_or_fast(i, &own)
    }

    /// Update block `i`'s raw `own` lines via an O(1) incremental fast path when all cross-block
    /// structural invariants are provably preserved, falling back transparently to
    /// [`Self::normalised_body`] whenever any document-level normalisation might apply.
    fn set_own_or_fast(&mut self, i: usize, own: &str) -> EditResult {
        if *own == *self.items[i].own {
            let before = self.snapshot();
            self.set_own(i, own);
            return self.normalised_body(&before, i);
        }
        let uid = self.items[i].entry.uid;
        let typing_already_checked =
            self.typing.epoch == self.epoch && self.typing.uid == uid && self.typing.checked;
        let fast_allowed = self.typing_shortcut
            && (typing_already_checked
                || (self.ends_are_fixed
                    && self.open_math_count == 0
                    && (self.fence_count == 0
                        || (self.fences_normalised && !self.decides_on_open_code(i)))
                    && (self.ordered_count == 0 || self.numbering_settled(i))));
        if !fast_allowed {
            let before = self.snapshot();
            self.set_own(i, own);
            return self.normalised_body(&before, i);
        }
        // As long as the new text leaves alone everything the rest of the document reads of this
        // block — its kind, its list marker and its column, an open `$$` or code fence — and the
        // blocks next to it need no blank line or unindenting for it, the long way would change
        // this block and the line numbers after it, nothing else.
        let (kind, marker_col, prefix, had_text, line_breaks) = {
            let was = &self.items[i];
            (
                was.entry.kind,
                was.marker_col,
                was.entry.prefix.clone(),
                was.has_text(),
                was.own_line_breaks,
            )
        };
        self.set_own(i, own);
        let now = &self.items[i];
        if now.entry.kind == kind
            && now.has_text() == had_text
            && now.marker_col == marker_col
            && now.entry.prefix == prefix
            && !now.display_math_open
            && (self.fence_count == 0 || (!self.decides_on_open_code(i) && self.closings_stand(i)))
            && self.leading_rule_safe()
            && self.separated(i.checked_sub(1))
            && self.separated(Some(i))
        {
            let lines_now = now.own_line_breaks;
            if lines_now != line_breaks {
                for j in i + 1..self.count() {
                    let line = &mut Arc::make_mut(&mut self.items[j]).entry.line;
                    *line = *line + lines_now - line_breaks;
                }
            }
            self.typing = Typing {
                uid,
                epoch: self.epoch,
                checked: true,
            };
            return EditResult {
                changes: vec![BlockChange::new(BlockChangeType::Changed, i, 1)],
                ..EditResult::default()
            };
        }
        // The text reaches further: the long way from here, as if nothing had been tried — its
        // snapshot is the document before the text changed (set_own() raised this block's
        // version).
        let mut before = self.snapshot();
        before.versions[i] -= 1;
        self.normalised_body(&before, i)
    }

    /// What the block at `i` is with the text `source` (as [`block_source`](Self::block_source)
    /// gives it) in its place: its kind, its prefix and its body.
    pub fn entry_as(&self, i: usize, source: &str) -> BlockEntry {
        self.item_as(i, source).entry
    }

    fn item_as(&self, i: usize, source: &str) -> Item {
        let mut item = Self::make_item(source, self.items[i].eol, "");
        Self::derive_item(&mut item, self.positional_options(i));
        item
    }

    /// As [`set_body`](Self::set_body), on what block `i` was as `source`: a marker that came with
    /// the body it has now goes with that body ("- punkt" typed into a paragraph made a list item;
    /// "punkt" typed over the paragraph's `source` makes it a paragraph again).
    pub fn set_body_over(&mut self, i: usize, source: &str, text: &str) -> EditResult {
        if i >= self.count() {
            return EditResult::default();
        }
        let own = self.serialize_body(&self.item_as(i, source), text);
        if *own == *self.items[i].own {
            return EditResult::default();
        }
        self.set_own_or_fast(i, &own)
    }

    /// The rest of set_body() after the block's text is in place: the long way.
    fn normalised_body(&mut self, before: &Snapshot, i: usize) -> EditResult {
        let uid = self.at(i).uid;
        self.recompute();
        self.renumber_around(uid);
        self.ensure_separated(i.checked_sub(1));
        self.ensure_separated(Some(i));
        self.fix_ends();
        let r = self.finish(before, None, None);
        // The next edit of this block, if nothing else happens first, may be typing.
        self.typing = Typing {
            uid,
            epoch: self.epoch,
            checked: false,
        };
        r
    }

    /// What the short way of set_body() skips has nothing to do, whatever is typed into block `i`
    /// next: the document's ends, formulas left open by any block, the comments of the note, the
    /// numbering of the lists the block is in. The rest is looked at with the new text.
    fn typing_settled(&self, i: usize) -> bool {
        self.ends_fixed()
            && self.open_math_count == 0
            && (self.fence_count == 0 || (self.fences_normalised && !self.decides_on_open_code(i)))
            && (self.ordered_count == 0 || self.numbering_settled(i))
    }

    /// The next `set_body` of block `i` takes the short way (the module docs, "Typing") when its
    /// text keeps the block's kind and list marker: the last change of the document was a
    /// `set_body` of this block and nothing in the document waits to be normalised.
    pub fn is_typing_in(&self, i: usize) -> bool {
        self.typing_shortcut
            && i < self.count()
            && self.typing.epoch == self.epoch
            && self.typing.uid == self.items[i].entry.uid
            && (self.typing.checked || self.typing_settled(i))
    }

    /// Off: every `set_body` goes the long way (tests and measurements compare the two). On by
    /// default.
    pub fn set_typing_shortcut(&mut self, on: bool) {
        self.typing_shortcut = on;
        self.typing = Typing::default();
    }

    /// Enter at `cursor` (a byte offset of the body) in block `i` (list items, paragraphs,
    /// headings): the text after the cursor moves to a new block; line breaks right at the split
    /// point are dropped. List items: same indentation and marker (numbered lists continue:
    /// 3. -> 4.), tasks continue with `[ ] ` (or TODO/LATER); a block with children gets the new
    /// block as its first child unless `collapsed`. Paragraphs/headings: the new block is a
    /// paragraph (separated by a blank line). Cursor 0 in a non-empty block, or a cursor within or
    /// right after the task marker of a task with text, inserts an empty block (for a task an
    /// empty task) before it instead; the original keeps its status, children and uid. Focus: the
    /// new block (caret after a task marker), or the original block for an insertion before it
    /// (caret after its task marker, else 0).
    pub fn split(&mut self, i: usize, cursor: usize, collapsed: bool) -> EditResult {
        if i >= self.count() || !self.is_text_block(i) {
            return EditResult::default();
        }
        let before = self.snapshot();
        let e = self.at(i).clone();
        let mut c = cursor.min(e.body.len());
        while !e.body.is_char_boundary(c) {
            c -= 1;
        }
        // Line breaks at the split point are dropped: Enter on an empty line of a multi-line
        // block must not leave blank lines at the end of one block and the start of the other.
        let head = e.body[..c].trim_end_matches('\n');
        let tail = e.body[c..].trim_start_matches('\n');

        if e.kind == BlockKind::ListItem {
            let cont = task_continuation(&e.body);
            let mut x = Self::make_item("", self.eol, "");
            x.entry.kind = BlockKind::ListItem;
            // A cursor inside or right after the task marker of a task with text counts as the
            // start (the editor hides the marker, so its caret 0 is after it): the text keeps its
            // status.
            let mut at_start = c == 0;
            let mut caret = 0;
            if let Some(m) = match_task_marker(&e.body, 0)
                && c <= m.content_start
                && m.content_start < e.body.len()
            {
                at_start = true;
                caret = m.content_start;
            }
            if at_start && !e.body.is_empty() {
                // Enter at the start: an empty block above, the caret stays in this one.
                x.entry.prefix.clone_from(&e.prefix);
                x.cont_indent.clone_from(&self.items[i].cont_indent);
                x.set_own_arc(Arc::from(self.serialize_body(&x, &cont)));
                self.insert_item(i, x, false);
                self.derive(i);
                self.recompute();
                self.renumber_around(self.at(i).uid);
                self.ensure_separated(i.checked_sub(1));
                self.fix_ends();
                let focus = self.index_of_uid(e.uid);
                return self.finish(&before, focus, Some(caret));
            }
            let own = self.serialize_body(&self.items[i], head);
            self.set_own(i, &own);
            let as_child = !collapsed && self.has_children(i);
            x.entry.prefix = if as_child {
                self.child_prefix(i)
            } else {
                self.sibling_prefix(i, true)
            };
            x.cont_indent = default_cont_indent(&x.entry.prefix);
            let new_body = if cont.is_empty() {
                tail.to_string()
            } else {
                format!("{cont}{}", trim_start_blanks(tail))
            };
            x.set_own_arc(Arc::from(self.serialize_body(&x, &new_body)));
            let new_uid = x.entry.uid;
            let pos = if as_child { i + 1 } else { self.subtree_end(i) };
            self.insert_item(pos, x, true);
            self.derive(pos);
            self.recompute();
            self.renumber_around(new_uid);
            self.ensure_separated(pos.checked_sub(1));
            self.ensure_separated(Some(pos));
            self.fix_ends();
            let focus = self.index_of_uid(new_uid);
            return self.finish(&before, focus, Some(cont.len()));
        }

        // Paragraph / heading: the text after the cursor becomes a paragraph.
        if c == 0 && !e.body.is_empty() {
            let x = Self::make_item("", self.eol, "");
            self.insert_item(i, x, false);
            self.derive(i);
            self.recompute();
            self.ensure_separated(i.checked_sub(1));
            self.ensure_separated(Some(i));
            self.fix_ends();
            return self.finish(&before, Some(i + 1), Some(0));
        }
        let own = self.serialize_body(&self.items[i], head);
        self.set_own(i, &own);
        let mut x = Self::make_item("", self.eol, "");
        x.set_own_arc(Arc::from(self.serialize_body(&x, tail)));
        self.insert_item(i + 1, x, true);
        self.derive(i + 1);
        self.recompute();
        self.ensure_separated(Some(i));
        self.ensure_separated(Some(i + 1));
        self.fix_ends();
        self.finish(&before, Some(i + 1), Some(0))
    }

    /// Insert a new block after block `i` (`None` = at the start). A list item at `depth` (clamped
    /// to 0 … depth(i) + 1): deeper than `i` makes it the first child of `i`, otherwise it follows
    /// the subtree of `i`'s ancestor at that depth; its marker style follows its siblings. With
    /// `list_item` false the block is a top-level block written as given (`body` is Markdown)
    /// after the top-level subtree of `i`. A block is never inserted before or between the
    /// frontmatter / page-property blocks at the top (it goes right after them).
    pub fn insert_after(
        &mut self,
        i: Option<usize>,
        body: &str,
        depth: usize,
        list_item: bool,
    ) -> EditResult {
        if i.is_some_and(|i| i >= self.count()) {
            return EditResult::default();
        }
        let before = self.snapshot();
        let text = normalize_newlines(body);
        let mut x = Self::make_item("", self.eol, "");
        let uid = x.entry.uid;
        let mut pos;
        if !list_item {
            pos = 0;
            if let Some(i) = i {
                let mut root = i;
                while let Some(p) = self.items[root].entry.parent {
                    root = p;
                }
                pos = self.subtree_end(root);
            }
            x.set_own_arc(Arc::from(self.serialize_body(&x, &text)));
        } else {
            x.entry.kind = BlockKind::ListItem;
            match i {
                Some(i) if self.is_list_item(i) => {
                    if depth > self.at(i).depth {
                        pos = i + 1;
                        x.entry.prefix = self.child_prefix(i);
                    } else {
                        let mut anc = i;
                        while self.at(anc).depth > depth
                            && let Some(p) = self.at(anc).parent
                        {
                            anc = p;
                        }
                        pos = self.subtree_end(anc);
                        x.entry.prefix = self.sibling_prefix(anc, true);
                    }
                }
                _ => {
                    pos = i.map_or(0, |i| i + 1);
                    let reference =
                        (0..self.count()).find(|&j| self.is_list_item(j) && self.at(j).depth == 0);
                    x.entry.prefix = match reference {
                        Some(r) => self.sibling_prefix(r, false),
                        None => "- ".to_string(),
                    };
                    if let Some(lm) = marker_of_prefix(&x.entry.prefix)
                        && lm.ordered
                    {
                        x.entry.prefix = format!(
                            "{}1{}",
                            &x.entry.prefix[..lm.marker_from],
                            &x.entry.prefix[lm.marker_end - 1..]
                        );
                    }
                }
            }
            x.cont_indent = default_cont_indent(&x.entry.prefix);
            x.set_own_arc(Arc::from(self.serialize_body(&x, &text)));
        }
        // Never before or between the frontmatter / page-property blocks (they only work at the
        // top).
        let pinned = self.pinned_count();
        let clamped = pos < pinned;
        pos = pos.max(pinned);
        self.insert_item(pos, x, pos > 0 && !clamped);
        self.derive(pos);
        self.recompute();
        self.renumber_around(uid);
        self.ensure_separated(pos.checked_sub(1));
        self.ensure_separated(Some(pos));
        self.fix_ends();
        let focus = self.index_of_uid(uid);
        let cursor = focus.map(|f| self.at(f).body.len());
        self.finish(&before, focus, cursor)
    }

    /// Backspace at the start of block `i`: its body is appended to the previous block (list
    /// items, paragraphs, headings); an empty block is just removed. Children stay in place (they
    /// follow the previous block). Focus: the previous block, caret at the join. When the previous
    /// block is not a text block (code, table, …) nothing changes; focus points at it.
    pub fn merge_with_previous(&mut self, i: usize) -> EditResult {
        if i == 0 || i >= self.count() {
            return EditResult::default();
        }
        let p = i - 1;
        let before = self.snapshot();
        let prev_uid = self.at(p).uid;
        let caret = self.is_text_block(p).then(|| self.at(p).body.len());
        if self.is_text_block(i) && self.at(i).body.is_empty() {
            self.remove_items(i, i + 1);
        } else if self.is_text_block(i) && self.is_text_block(p) {
            let joined = format!("{}{}", self.at(p).body, self.at(i).body);
            let trailing = self.items[i].entry.trailing.clone();
            let eol = self.items[i].eol;
            {
                let prev = Arc::make_mut(&mut self.items[p]);
                prev.set_trailing_arc(trailing);
                prev.eol = eol;
            }
            self.ends_are_fixed = false;
            let own = self.serialize_body(&self.items[p], &joined);
            self.set_own(p, &own);
            self.touch(p);
            self.remove_items(i, i + 1);
        } else {
            return EditResult::focus_only(Some(p));
        }
        self.recompute();
        self.renumber_around(prev_uid);
        let np = self.index_of_uid(prev_uid);
        self.ensure_separated(np);
        self.fix_ends();
        self.finish(&before, np, caret)
    }

    /// Remove block `i` (and its descendants when `with_children`; otherwise they move up to the
    /// previous block / parent). Focus: the previous block (caret at its end), or the new first
    /// block when the first one was removed.
    pub fn remove(&mut self, i: usize, with_children: bool) -> EditResult {
        self.remove_impl(i, with_children, false)
    }

    /// Remove block `i` alone: its children stay, in their order, one level up — they become
    /// the siblings it had, in its place — so the file reads back the way the blocks were shown.
    /// [`BlockDocument::remove`] leaves their indentation as it was, and they would silently
    /// belong to the block before (or become an indented code block when there is none). Focus
    /// as in `remove`.
    pub fn remove_lifting_children(&mut self, i: usize) -> EditResult {
        self.remove_impl(i, false, true)
    }

    fn remove_impl(&mut self, i: usize, with_children: bool, lift_children: bool) -> EditResult {
        if i >= self.count() {
            return EditResult::default();
        }
        let before = self.snapshot();
        if lift_children && !with_children && self.is_list_item(i) && self.has_children(i) {
            let mut moved = self.children_at(i, self.leading_whitespace(i));
            if let Some(was) = Place::of(first_line(&self.items[i].own)) {
                moved.insert(i, MovedItem { was, first: None });
            }
            self.move_items(i, moved, &self.open_above(i, &mut CommentsRead::default()));
        }
        let parent_uid = self.at(i).parent.map_or(0, |p| self.at(p).uid);
        let end = if with_children {
            self.subtree_end(i)
        } else {
            i + 1
        };
        self.remove_items(i, end);
        self.recompute();
        let parent = if parent_uid != 0 {
            self.index_of_uid(parent_uid)
        } else {
            None
        };
        self.renumber_children(parent, 0);
        if !with_children && i < self.count() {
            self.renumber_around(self.at(i).uid);
        }
        self.ensure_separated(i.checked_sub(1));
        self.fix_ends();
        self.finish_at(&before, i)
    }

    /// finish() with the focus a removal at `i` leaves: the block before it (caret at its end), or
    /// the new first block.
    fn finish_at(&mut self, before: &Snapshot, i: usize) -> EditResult {
        let focus = if i > 0 {
            Some(i - 1)
        } else if i < self.count() {
            Some(i)
        } else {
            None
        };
        let cursor = focus
            .filter(|&f| f < self.count() && self.is_text_block(f))
            .map(|f| self.at(f).body.len());
        self.finish(before, focus, cursor)
    }

    /// The non-list block `i` as a top-level list item. (It can join the lists before and after it
    /// into one.)
    fn become_list_item(&mut self, i: usize) {
        let own = as_list_item(&self.items[i].own);
        self.set_own(i, &own);
        let shown = self.shown_rows();
        self.keep_outline(&shown, i..i + 1);
    }

    /// Turn a non-list block (paragraph, heading, quote, code, …) into a top-level list item
    /// "- …" (continuation lines indented). Frontmatter and rules cannot be converted.
    pub fn convert_to_list(&mut self, i: usize) -> EditResult {
        if i >= self.count()
            || self.is_list_item(i)
            || matches!(self.at(i).kind, BlockKind::Frontmatter | BlockKind::Rule)
        {
            return EditResult::default();
        }
        let before = self.snapshot();
        self.become_list_item(i);
        self.recompute();
        self.renumber_children(None, 0);
        self.ensure_separated(i.checked_sub(1));
        self.ensure_separated(Some(i));
        self.fix_ends();
        self.finish(&before, Some(i), None)
    }

    /// The inverse for a top-level list item `i` — the document mode's Backspace at the start of
    /// a list item and Enter on an empty one: the block becomes what its text is without the list
    /// (a paragraph, or a heading / code block / quote when the text is one) in the same place.
    /// The marker and a task checkbox go, continuation lines lose the item's indentation, and its
    /// children move one level out. The list items around it stay lists (a blank line separates
    /// them from the block). Nested items and non-list blocks: nothing changes. Focus: the block,
    /// caret at the start.
    pub fn convert_to_paragraph(&mut self, i: usize) -> EditResult {
        if i >= self.count() || !self.is_list_item(i) || self.at(i).parent.is_some() {
            return EditResult::default();
        }
        let before = self.snapshot();
        let uid = self.at(i).uid;
        // The children move one level out: to the indentation of the item itself.
        let end = self.subtree_end(i);
        let mut shown = self.shown_rows();
        for row in &mut shown[i + 1..end] {
            row.depth -= 1;
        }
        if end > i + 1 {
            let from = self.leading_whitespace(i + 1).to_string();
            let to = self.leading_whitespace(i).to_string();
            self.shift_indent(i + 1, end, &from, &to);
        }
        let mut body = self.at(i).body.as_str();
        if let Some(marker) = match_task_marker(body, 0) {
            body = &body[marker.content_start..];
        }
        // The item's own lines without the marker and the continuation indentation (the body
        // holds them that way), with the block's line terminator.
        let it = &self.items[i];
        let eol = lines_eol(&it.own, it.eol, self.eol).as_str();
        let own = normalize_newlines(body)
            .split('\n')
            .collect::<Vec<_>>()
            .join(eol);
        self.set_own(i, &own);
        self.touch(i);
        self.keep_outline(&shown, i + 1..end);
        self.recompute();
        self.renumber_children(None, 0);
        let ni = self.index_of_uid(uid);
        self.ensure_separated(ni.and_then(|n| n.checked_sub(1)));
        self.ensure_separated(ni);
        self.fix_ends();
        let focus = self.index_of_uid(uid);
        self.finish(&before, focus, Some(0))
    }

    /// Tab: make list item `i` (with its subtree) the last child of its previous sibling. A
    /// paragraph or other non-list block is first converted to a list item (`convert_to_list`).
    pub fn indent(&mut self, i: usize) -> EditResult {
        let before = self.snapshot();
        match self.indent_one(i) {
            Some(row) => self.finish(&before, Some(row), None),
            None => EditResult::default(),
        }
    }

    /// indent() up to finish(): the block's row, `None` when it cannot be indented.
    fn indent_one(&mut self, i: usize) -> Option<usize> {
        if i >= self.count() {
            return None;
        }
        let uid = self.at(i).uid;
        if !self.is_list_item(i) {
            if matches!(self.at(i).kind, BlockKind::Frontmatter | BlockKind::Rule) {
                return None;
            }
            self.become_list_item(i);
            self.recompute();
            self.ensure_separated(i.checked_sub(1));
            self.ensure_separated(Some(i));
        }
        if let Some(s) = self.prev_sibling(i)
            && self.is_list_item(s)
        {
            let old_parent_uid = self.at(i).parent.map_or(0, |p| self.at(p).uid);
            let sibling_uid = self.at(s).uid;
            let last_child = (s + 1..i).rfind(|&j| self.at(j).parent == Some(s));
            let new_ws = match last_child {
                Some(c) => self.leading_whitespace(c).to_string(),
                None => self.child_indent(s, self.text_column_of(s)),
            };
            let old_ws = self.leading_whitespace(i).to_string();
            let end = self.subtree_end(i);
            let mut shown = self.shown_rows();
            for row in &mut shown[i..end] {
                row.depth += 1;
            }
            self.shift_indent(i, end, &old_ws, &new_ws);
            self.keep_outline(&shown, i..end);
            self.recompute();
            let old_parent = if old_parent_uid != 0 {
                self.index_of_uid(old_parent_uid)
            } else {
                None
            };
            self.renumber_children(old_parent, 0);
            let sibling = self.index_of_uid(sibling_uid);
            self.renumber_children(sibling, uid);
        }
        self.fix_ends();
        self.index_of_uid(uid)
    }

    /// Shift+Tab: move list item `i` (with its subtree) one level up, in place; its following
    /// siblings become its children (Logseq's default, non-"logical" outdenting).
    pub fn outdent(&mut self, i: usize) -> EditResult {
        let before = self.snapshot();
        match self.outdent_one(i) {
            Some(row) => self.finish(&before, Some(row), None),
            None => EditResult::default(),
        }
    }

    /// outdent() up to finish(): the item's row, `None` when it has no parent.
    fn outdent_one(&mut self, i: usize) -> Option<usize> {
        if i >= self.count() || !self.is_list_item(i) {
            return None;
        }
        let p = self.at(i).parent?;
        let uid = self.at(i).uid;
        let parent_uid = self.at(p).uid;
        let first_child_before = if self.has_children(i) {
            self.at(i + 1).uid
        } else {
            0
        };
        let new_ws = self.leading_whitespace(p).to_string();
        let old_ws = self.leading_whitespace(i).to_string();
        let end = self.subtree_end(i);
        let mut shown = self.shown_rows();
        for row in &mut shown[i..end] {
            row.depth -= 1;
        }
        self.shift_indent(i, end, &old_ws, &new_ws);
        self.keep_outline(&shown, i..end);
        self.recompute();
        let parent = self.index_of_uid(parent_uid);
        self.renumber_children(parent, 0);
        if let Some(ni) = self.index_of_uid(uid) {
            self.renumber_children(self.at(ni).parent, 0);
            // Former following siblings that now start this item's children are numbered from 1.
            let first_child = if self.has_children(ni) {
                self.at(ni + 1).uid
            } else {
                0
            };
            let restart = if first_child != first_child_before {
                first_child
            } else {
                0
            };
            self.renumber_children(Some(ni), restart);
        }
        self.fix_ends();
        self.index_of_uid(uid)
    }

    /// Alt+Up: swap the subtree of `i` with the previous sibling subtree (top-level blocks of any
    /// kind are siblings); nothing changes without such a sibling. The frontmatter /
    /// page-property blocks at the top never move and nothing moves above them.
    pub fn move_up(&mut self, i: usize) -> EditResult {
        self.move_range_up(i, i)
    }

    /// Alt+Down: see [`BlockDocument::move_up`].
    pub fn move_down(&mut self, i: usize) -> EditResult {
        self.move_range_down(i, i)
    }

    /// Toggle the status of the task on line `line_in_block` of block `i` with the semantics of
    /// [`edit::toggle_task`] (✅ dates, a non-task becomes a task); completing a recurring list
    /// item inserts its next occurrence as a new block before it (inside a quote or callout the
    /// copy stays in that block).
    pub fn toggle_task(&mut self, i: usize, today: Date, line_in_block: usize) -> EditResult {
        if i >= self.count() {
            return EditResult::default();
        }
        let own = edit::toggle_task(&self.items[i].own, line_in_block, today);
        let own = self.with_own_eol(i, own);
        self.apply_task_edit(i, line_in_block, &own)
    }

    /// Set the status of the task on line `line_in_block` of block `i` ([`edit::set_task_status`];
    /// see [`BlockDocument::toggle_task`]).
    pub fn set_task_status(
        &mut self,
        i: usize,
        status: TaskStatus,
        today: Date,
        line_in_block: usize,
    ) -> EditResult {
        if i >= self.count() {
            return EditResult::default();
        }
        let own = edit::set_task_status(&self.items[i].own, line_in_block, status, today);
        let own = self.with_own_eol(i, own);
        self.apply_task_edit(i, line_in_block, &own)
    }

    /// The block id of `i`, adding one (` ^abc123`, see [`edit::ensure_block_id`]) when missing;
    /// ids already used in this document, and those for which `is_taken` returns true (e.g. ids
    /// used elsewhere in the vault — `((id))` references resolve vault-wide), are avoided.
    pub fn ensure_block_id(
        &mut self,
        i: usize,
        is_taken: Option<&dyn Fn(&str) -> bool>,
    ) -> BlockIdResult {
        if i >= self.count() {
            return BlockIdResult::default();
        }
        if !self.at(i).block_id.is_empty() {
            return BlockIdResult {
                id: self.at(i).block_id.clone(),
                edit: EditResult::default(),
            };
        }
        let r = {
            let used = self.block_ids();
            edit::ensure_block_id_with(&self.items[i].own, 0, |id| {
                used.contains(id) || is_taken.is_some_and(|f| f(id))
            })
        };
        let content = self.with_own_eol(i, r.content);
        self.apply_block_id(i, r.id, &content)
    }

    /// Internal: the rest of `toggleTask` / `setTaskStatus` once `edit.h` has written block `i`'s
    /// new text `new_own` (the task on line `line_in_block` of its own text). Completing a
    /// recurring list item inserts its next occurrence as a new block before it (inside a quote
    /// or callout the copy stays in that block).
    pub fn apply_task_edit(&mut self, i: usize, line_in_block: usize, new_own: &str) -> EditResult {
        if i >= self.count() || *new_own == *self.items[i].own {
            return EditResult::default();
        }
        let before = self.snapshot();
        let uid = self.at(i).uid;
        let lines = split_lines(new_own);
        let inserted = lines
            .len()
            .saturating_sub(split_lines(&self.items[i].own).len());
        if inserted > 0 && line_in_block == 0 && match_list_marker(lines[0].text).is_some() {
            // The next occurrence of a recurring list item was inserted above: it becomes its own
            // block (inside a quote or callout it stays part of that block).
            self.set_own(i, &join_line_range(&lines, inserted, lines.len(), false));
            let x = Self::make_item(&join_line_range(&lines, 0, inserted, false), self.eol, "");
            self.insert_item(i, x, false);
            self.derive(i);
        } else {
            self.set_own(i, new_own);
        }
        self.recompute();
        self.renumber_around(uid);
        let ni = self.index_of_uid(uid);
        self.ensure_separated(ni.and_then(|n| n.checked_sub(1)));
        self.ensure_separated(ni);
        self.fix_ends();
        self.finish(&before, ni, None)
    }

    /// Internal: the block ids of this document (what `ensureBlockId` avoids besides the vault's).
    pub fn block_ids(&self) -> BTreeSet<&str> {
        self.items
            .iter()
            .filter(|it| !it.entry.block_id.is_empty())
            .map(|it| it.entry.block_id.as_str())
            .collect()
    }

    /// Internal: the rest of `ensureBlockId` once `edit.h` has written the new id `id` into block
    /// `i`'s text (`content`); an empty `id` (the block cannot carry one) changes nothing.
    pub fn apply_block_id(&mut self, i: usize, id: String, content: &str) -> BlockIdResult {
        if id.is_empty() || i >= self.count() {
            return BlockIdResult::default();
        }
        let before = self.snapshot();
        self.set_own(i, content);
        self.recompute();
        self.fix_ends();
        BlockIdResult {
            id,
            edit: self.finish(&before, None, None),
        }
    }

    // --- ranges: a block selection (docs/UI.md "Selecting and copying") ----------------------------
    // Rows [first, last] stand for their top blocks — the rows whose parent is outside the range —
    // each with its whole subtree (folded children too). One EditResult for the whole range.

    /// The top blocks of rows `[first, last]`, ascending; frontmatter / page-property blocks are
    /// left out. Empty for an invalid range.
    pub fn range_tops(&self, first: usize, last: usize) -> Vec<usize> {
        if last >= self.count() || first > last {
            return Vec::new();
        }
        (first..=last)
            .filter(|&i| {
                self.at(i).kind != BlockKind::Frontmatter
                    && self.at(i).parent.is_none_or(|p| p < first)
            })
            .collect()
    }

    /// Remove rows `[first, last]` with the whole subtrees of their top blocks; ordered lists
    /// around them are renumbered. Focus: the block before the range (caret at its end), else the
    /// new first block.
    pub fn remove_range(&mut self, first: usize, last: usize) -> EditResult {
        if last >= self.count() || first > last {
            return EditResult::default();
        }
        let before = self.snapshot();
        // The rows to go: [first, end) — the range with the subtrees of its blocks.
        let mut end = first;
        let mut parents: Vec<u64> = Vec::new(); // lists that lose items; 0: the top level
        for i in first..=last {
            end = end.max(self.subtree_end(i));
            let p = self.at(i).parent;
            let parent_uid = p.map_or(0, |p| self.at(p).uid);
            if p.is_none_or(|p| p < first) && !parents.contains(&parent_uid) {
                parents.push(parent_uid);
            }
        }
        self.remove_items(first, end);
        self.recompute();
        for uid in parents {
            if uid == 0 {
                self.renumber_children(None, 0);
            } else if let Some(p) = self.index_of_uid(uid) {
                self.renumber_children(Some(p), 0);
            }
        }
        self.ensure_separated(first.checked_sub(1));
        self.fix_ends();
        self.finish_at(&before, first)
    }

    /// Tab on a range: every top block becomes the last child of its previous sibling (`indent`) —
    /// all or nothing: when one of them cannot go one level deeper (the first item of a list, a
    /// block after a non-list block) nothing changes (Logseq).
    pub fn indent_range(&mut self, first: usize, last: usize) -> EditResult {
        let tops: Vec<u64> = self
            .range_tops(first, last)
            .into_iter()
            .map(|i| self.at(i).uid)
            .collect();
        if tops.is_empty() {
            return EditResult::default();
        }
        let before = self.snapshot();
        let saved_items = self.items.clone();
        let saved_leading = self.leading.clone();
        let saved_uid_index = self.uid_index.clone();
        let saved_counts = (
            self.fence_count,
            self.comment_count,
            self.open_math_count,
            self.ordered_count,
            self.ends_are_fixed,
            self.fences_normalised,
        );
        for &uid in &tops {
            let Some(i) = self.index_of_uid(uid) else {
                continue;
            };
            let depth = self.at(i).depth;
            self.indent_one(i);
            self.normalise();
            let deeper = self
                .index_of_uid(uid)
                .is_some_and(|ni| self.is_list_item(ni) && self.at(ni).depth == depth + 1);
            if !deeper {
                // All or nothing: one block that cannot go deeper keeps the whole range as it was.
                self.items = saved_items;
                self.leading = saved_leading;
                self.uid_index = saved_uid_index;
                (
                    self.fence_count,
                    self.comment_count,
                    self.open_math_count,
                    self.ordered_count,
                    self.ends_are_fixed,
                    self.fences_normalised,
                ) = saved_counts;
                self.renumbered.clear();
                return EditResult::default();
            }
        }
        let focus = self.index_of_uid(tops[0]);
        self.finish(&before, focus, None)
    }

    /// Shift+Tab on a range: every top list item that has a parent moves one level up
    /// (`outdent`), the last one first, so the range keeps its order. Nothing changes when none
    /// can.
    pub fn outdent_range(&mut self, first: usize, last: usize) -> EditResult {
        let tops: Vec<u64> = self
            .range_tops(first, last)
            .into_iter()
            .map(|i| self.at(i).uid)
            .collect();
        if tops.is_empty() {
            return EditResult::default();
        }
        let before = self.snapshot();
        let mut any = false;
        for &uid in tops.iter().rev() {
            if let Some(i) = self.index_of_uid(uid)
                && self.outdent_one(i).is_some()
            {
                self.normalise();
                any = true;
            }
        }
        if !any {
            return EditResult::default();
        }
        let focus = self.index_of_uid(tops[0]);
        self.finish(&before, focus, None)
    }

    /// The top blocks of a range when they are consecutive siblings.
    fn sibling_tops(&self, first: usize, last: usize) -> Option<Vec<usize>> {
        let tops = self.range_tops(first, last);
        if tops.is_empty() {
            return None;
        }
        for k in 1..tops.len() {
            if self.next_sibling(tops[k - 1]) != Some(tops[k]) {
                return None;
            }
        }
        Some(tops)
    }

    /// Alt+Up on a range of sibling blocks (consecutive siblings, each with its subtree): swapped
    /// with the previous sibling subtree. Nothing changes without one, when the top blocks are not
    /// consecutive siblings (a range rising through levels) or when it would move the
    /// frontmatter / page-property blocks or something above them.
    pub fn move_range_up(&mut self, first: usize, last: usize) -> EditResult {
        let Some(tops) = self.sibling_tops(first, last) else {
            return EditResult::default();
        };
        let a = tops[0];
        let end = self.subtree_end(tops[tops.len() - 1]);
        let Some(s) = self.prev_sibling(a) else {
            return EditResult::default();
        };
        if s < self.pinned_count() {
            return EditResult::default();
        }
        let before = self.snapshot();
        let uid = self.at(a).uid;
        self.swap_ranges(s, a, end);
        self.recompute();
        self.renumber_around(uid);
        self.ensure_separated(s.checked_sub(1));
        self.ensure_separated((s + (end - a)).checked_sub(1));
        self.ensure_separated(end.checked_sub(1));
        self.fix_ends();
        let focus = self.index_of_uid(uid);
        self.finish(&before, focus, None)
    }

    /// Alt+Down on a range of sibling blocks: see [`BlockDocument::move_range_up`].
    pub fn move_range_down(&mut self, first: usize, last: usize) -> EditResult {
        let Some(tops) = self.sibling_tops(first, last) else {
            return EditResult::default();
        };
        let a = tops[0];
        let Some(t) = self.next_sibling(tops[tops.len() - 1]) else {
            return EditResult::default();
        };
        if a < self.pinned_count() {
            return EditResult::default();
        }
        let before = self.snapshot();
        let uid = self.at(a).uid;
        let end = self.subtree_end(t);
        self.swap_ranges(a, t, end);
        self.recompute();
        self.renumber_around(uid);
        self.ensure_separated(a.checked_sub(1));
        self.ensure_separated((a + (end - t)).checked_sub(1));
        self.ensure_separated(end.checked_sub(1));
        self.fix_ends();
        let focus = self.index_of_uid(uid);
        self.finish(&before, focus, None)
    }
}

// --- Locator: one block of a note, as set_content() would split and derive it --------------------

/// One note's blocks as `BlockDocument::new(content)` splits them, found by line without splitting
/// and parsing the whole note: `note` is `parse_note()` of the same `content` (its blocks are the
/// structure's nodes, in the order and with the parents the document splits by).
/// [`Locator::entry_at_line`] gives what `at(index_at_line(line))` of `BlockDocument::new(content)`
/// gives — kind, prefix, body, heading level, language, task status, block id, first line and the
/// blank lines after it; not the uid, depth and parent (0, 0, `None`) — parsing only that block
/// (and the frontmatter blocks before it), `None` where `index_at_line()` is `None`. The linked
/// references of a page render one block of each referring note this way.
#[derive(Debug, Clone)]
pub struct Locator {
    /// The content without a byte order mark.
    text: String,
    /// Where line k starts.
    starts: Vec<usize>,
    /// Where its text ends (its terminator starts).
    ends: Vec<usize>,
    /// The first line of each block.
    block_starts: Vec<usize>,
    leading_empty: bool,
}

impl Locator {
    pub fn new(content: &str, note: &ParsedNote) -> Self {
        let text = content
            .strip_prefix(BYTE_ORDER_MARK)
            .unwrap_or(content)
            .to_string();
        // set_content()'s lines (split_lines(): "\n", "\r\n", a lone "\r"), without copying them.
        let b = text.as_bytes();
        let n = b.len();
        let mut starts = vec![0];
        let mut ends = Vec::new();
        let mut i = 0;
        while i < n {
            let c = b[i];
            if c != b'\n' && c != b'\r' {
                i += 1;
                continue;
            }
            ends.push(i);
            if c == b'\r' && i + 1 < n && b[i + 1] == b'\n' {
                i += 1;
            }
            starts.push(i + 1);
            i += 1;
        }
        ends.push(n);
        let line_count = starts.len();

        // set_content()'s block starts: the top-level nodes and the list items nested in included
        // list items — the note's blocks are those nodes in the same pre-order (parents first).
        let blocks = &note.blocks;
        let mut included = vec![false; blocks.len()];
        let mut block_starts = Vec::new();
        for (i, bl) in blocks.iter().enumerate() {
            let list_child = bl.parent.is_some_and(|p| {
                p < i
                    && bl.kind == BlockKind::ListItem
                    && blocks[p].kind == BlockKind::ListItem
                    && included[p]
            });
            if (bl.parent.is_none() || list_child) && bl.line < line_count {
                included[i] = true;
                block_starts.push(bl.line);
            }
        }
        block_starts.sort_unstable();
        block_starts.dedup();
        let mut loc = Locator {
            text,
            starts,
            ends,
            block_starts,
            leading_empty: true,
        };
        // Text before the first block (a comment) is a paragraph block of its own.
        let first_start = loc.block_starts.first().copied().unwrap_or(line_count);
        let first_text = (0..first_start).find(|&k| !is_blank(loc.line_text(k)));
        if let Some(t) = first_text {
            loc.block_starts.insert(0, t);
        }
        loc.leading_empty = first_text.unwrap_or(first_start) == 0;
        loc
    }

    fn line_text(&self, k: usize) -> &str {
        &self.text[self.starts[k]..self.ends[k]]
    }

    /// Block `j` of the document with its own lines, their terminator and the blank lines after.
    fn item_at(&self, j: usize) -> Item {
        let line_count = self.starts.len();
        let from = self.block_starts[j];
        let to = self.block_starts.get(j + 1).copied().unwrap_or(line_count);
        let mut last = to - 1;
        while last > from && is_blank(self.line_text(last)) {
            last -= 1;
        }
        let text = &self.text;
        let next = if last + 1 < line_count {
            self.starts[last + 1]
        } else {
            text.len()
        };
        let end = if to < line_count {
            self.starts[to]
        } else {
            text.len()
        };
        let eol = match &text[self.ends[last]..next] {
            "\n" => Eol::Lf,
            "\r\n" => Eol::CrLf,
            "\r" => Eol::Cr,
            _ => Eol::None,
        };
        let mut it = Item {
            eol,
            ..Item::default()
        };
        it.set_own_arc(Arc::from(&text[self.starts[from]..self.ends[last]]));
        it.set_trailing_arc(Arc::from(&text[next..end]));
        it.entry.line = from;
        it
    }

    pub fn entry_at_line(&self, line: usize) -> Option<BlockEntry> {
        if line >= self.starts.len() {
            return None; // (index_at_line(): past the last block's lines)
        }
        let s = self
            .block_starts
            .partition_point(|&b| b <= line)
            .checked_sub(1)?;
        // positional_options(): frontmatter only first (no blank lines before it), page properties
        // only after frontmatter blocks — those before it are derived to know (one in practice).
        let mut only_frontmatter = true;
        for j in 0..s {
            if !only_frontmatter {
                break;
            }
            let mut before = self.item_at(j);
            BlockDocument::derive_item(
                &mut before,
                PositionalOptions {
                    frontmatter: j == 0 && self.leading_empty,
                    properties: true,
                },
            );
            only_frontmatter = before.entry.kind == BlockKind::Frontmatter;
        }
        let mut it = self.item_at(s);
        BlockDocument::derive_item(
            &mut it,
            PositionalOptions {
                frontmatter: s == 0 && self.leading_empty,
                properties: only_frontmatter,
            },
        );
        Some(it.entry)
    }
}

#[cfg(test)]
mod invariant_tests {
    use super::*;

    fn assert_doc_invariants(doc: &BlockDocument, ctx: &str) {
        let mut fence = 0usize;
        let mut comment = 0usize;
        let mut math = 0usize;
        let mut ordered = 0usize;
        for (i, it) in doc.items.iter().enumerate() {
            assert_eq!(
                it.own_line_breaks,
                count_line_breaks(&it.own),
                "{ctx}: item {i} own_line_breaks"
            );
            assert_eq!(
                it.closing_line_breaks,
                count_line_breaks(&it.closing),
                "{ctx}: item {i} closing_line_breaks"
            );
            assert_eq!(
                it.trailing_line_breaks,
                count_line_breaks(&it.entry.trailing),
                "{ctx}: item {i} trailing_line_breaks"
            );
            assert_eq!(
                it.has_text,
                it.own.split(['\n', '\r']).any(|l| !is_blank(l)),
                "{ctx}: item {i} has_text"
            );
            let expected_ordered = if it.entry.kind == BlockKind::ListItem {
                marker_of_prefix(&it.entry.prefix)
                    .filter(|lm| lm.ordered)
                    .map(|lm| (lm.number, lm.bullet))
            } else {
                None
            };
            assert_eq!(
                it.ordered_marker, expected_ordered,
                "{ctx}: item {i} ordered_marker"
            );
            assert_eq!(
                doc.uid_index.get(&it.entry.uid).copied(),
                Some(i),
                "{ctx}: item {i} uid_index"
            );
            let f = it.flags();
            fence += usize::from(f.may_fence);
            comment += usize::from(f.may_comment);
            math += usize::from(f.display_math_open);
            ordered += usize::from(f.ordered);
        }
        assert_eq!(doc.uid_index.len(), doc.items.len(), "{ctx}: uid_index len");
        assert_eq!(doc.fence_count, fence, "{ctx}: fence_count");
        assert_eq!(doc.comment_count, comment, "{ctx}: comment_count");
        assert_eq!(doc.open_math_count, math, "{ctx}: open_math_count");
        assert_eq!(doc.ordered_count, ordered, "{ctx}: ordered_count");
        if doc.ends_are_fixed {
            assert!(
                doc.compute_ends_fixed(),
                "{ctx}: ends_are_fixed true when compute_ends_fixed is false"
            );
        }
        if doc.fences_normalised && doc.fence_count > 0 {
            let mut probe = doc.clone();
            let before_text = probe.text();
            probe.close_fences();
            assert_eq!(
                probe.text(),
                before_text,
                "{ctx}: fences_normalised true when close_fences would change document"
            );
        }
    }

    #[test]
    fn incremental_metadata_never_drifts_across_mutations() {
        let initial = "\
---\ntytuł: Łódź\n---\n\
- Żółw 0\n\
- Żółw 1\n  ```\n  kod 1\n\
1. Pierwszy\n\
2. Drugi %%\n\
- $$\n\
Akapit końcowy";
        let mut doc = BlockDocument::new(initial);
        assert_doc_invariants(&doc, "new");

        let v0 = doc.version();
        doc.insert_after(Some(2), "nowe dziecko ąćęłńóśźż", 1, true);
        assert_doc_invariants(&doc, "insert_after child under open fence");

        doc.split(1, 3, false);
        assert_doc_invariants(&doc, "split list item middle");

        doc.split(1, 0, false);
        assert_doc_invariants(&doc, "split list item start");

        let last = doc.count() - 1;
        doc.split(last, 6, false);
        assert_doc_invariants(&doc, "split paragraph middle");

        doc.set_body(1, "```js\nlet a = 1;");
        assert_doc_invariants(&doc, "set_body unclosed fence");

        let src = doc.block_source(1).to_owned();
        doc.set_body_over(1, &src, "Zwykły tekst ąćęłńóśźż");
        assert_doc_invariants(&doc, "set_body_over plain");

        doc.indent_range(0, doc.count() - 1);
        assert_doc_invariants(&doc, "indent_range rollback");

        doc.convert_to_list(doc.count() - 1);
        assert_doc_invariants(&doc, "convert_to_list");

        doc.convert_to_paragraph(doc.count() - 1);
        assert_doc_invariants(&doc, "convert_to_paragraph");

        doc.merge_with_previous(doc.count() - 1);
        assert_doc_invariants(&doc, "merge_with_previous");

        doc.move_up(2);
        assert_doc_invariants(&doc, "move_up");

        doc.remove(2, false);
        assert_doc_invariants(&doc, "remove");

        let delta = doc.diff_from(&v0);
        assert!(doc.revert(&delta).is_some());
        assert_doc_invariants(&doc, "revert");

        assert!(doc.reapply(&delta).is_some());
        assert_doc_invariants(&doc, "reapply");

        let text = doc.text();
        doc.reread(&text);
        assert_doc_invariants(&doc, "reread");
    }
}
