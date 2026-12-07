//! Line diffs, unified/split/view diff rows with context collapsing and word-level segments,
//! diff stats, two-way conflict hunks, EOL-preserving merge resolution, and HTML segment markup
//! (`src/app/ui/diffhelper.{h,cpp}`).

use std::cell::RefCell;
use std::collections::HashMap;

use brulion_text::{Line, detect_eol, is_word_char, split_lines};
use brulion_util::strings::utf16_len;
use brulion_util::unicode::is_space;

/// One step of an edit script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Equal,
    Delete,
    Insert,
}

/// One step of an edit script between two sequences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffOp {
    pub kind: DiffKind,
    /// Index into the old sequence (`Equal`, `Delete`).
    pub old_index: Option<usize>,
    /// Index into the new sequence (`Equal`, `Insert`).
    pub new_index: Option<usize>,
}

/// Default edit-distance cap above which Myers falls back to a single delete + insert block.
pub const DEFAULT_MAX_COST: usize = 2000;

/// One word-level diff segment inside a paired changed line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordSegment {
    pub text: String,
    pub changed: bool,
}

/// Kind of a row in unified, split, or view diff output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRowKind {
    Equal,
    Delete,
    Insert,
    /// Split view only: a deleted line paired with its replacement.
    Change,
    /// Collapsed run of unchanged lines.
    Skip,
}

impl DiffRowKind {
    /// C++ / QML string representation (`"equal"`, `"delete"`, `"insert"`, `"change"`, `"skip"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Equal => "equal",
            Self::Delete => "delete",
            Self::Insert => "insert",
            Self::Change => "change",
            Self::Skip => "skip",
        }
    }
}

/// One row of [`DiffHelper::unified_rows`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedRow {
    pub kind: DiffRowKind,
    /// 1-based old line number (`0` when absent on that side or for `Skip`).
    pub old_no: usize,
    /// 1-based new line number (`0` when absent on that side or for `Skip`).
    pub new_no: usize,
    /// Line text without terminator (empty for `Skip`).
    pub text: String,
    /// Word-level segments for paired changed lines (empty when unpaired or rewritten).
    pub segments: Vec<WordSegment>,
    /// Hidden line count (`Skip` only).
    pub count: usize,
    /// First hidden old line (`Skip` only).
    pub old_start: usize,
    /// First hidden new line (`Skip` only).
    pub new_start: usize,
}

/// One row of [`DiffHelper::split_rows`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitRow {
    pub kind: DiffRowKind,
    pub old_no: usize,
    pub new_no: usize,
    pub left: String,
    pub right: String,
    pub left_segments: Vec<WordSegment>,
    pub right_segments: Vec<WordSegment>,
    pub count: usize,
    pub old_start: usize,
    pub new_start: usize,
}

/// Unified shape carrying every field of both unified and split rows ([`DiffHelper::view_rows`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewRow {
    pub kind: DiffRowKind,
    pub old_no: usize,
    pub new_no: usize,
    pub count: usize,
    pub old_start: usize,
    pub new_start: usize,
    pub text: String,
    pub left_text: String,
    pub right_text: String,
    pub segments: Vec<WordSegment>,
    pub left_segments: Vec<WordSegment>,
    pub right_segments: Vec<WordSegment>,
}

/// Line counts of a diff ([`DiffHelper::stats`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffStats {
    pub added: usize,
    pub removed: usize,
    pub unchanged: usize,
}

/// One hunk of a two-way merge view ([`DiffHelper::conflict_hunks`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictHunk {
    Same {
        text: String,
        lines: usize,
    },
    Conflict {
        ours: String,
        theirs: String,
        /// 1-based first line in `ours` (`0` when `ours` is empty).
        ours_line: usize,
        /// 1-based first line in `theirs` (`0` when `theirs` is empty).
        theirs_line: usize,
    },
}

impl ConflictHunk {
    pub const fn is_conflict(&self) -> bool {
        matches!(self, Self::Conflict { .. })
    }

    pub const fn kind_str(&self) -> &'static str {
        match self {
            Self::Same { .. } => "same",
            Self::Conflict { .. } => "conflict",
        }
    }
}

/// How one conflict hunk is resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HunkChoiceKind {
    #[default]
    Ours,
    Theirs,
    Both,
    Manual,
}

impl HunkChoiceKind {
    /// Parse a choice string (`"theirs"`, `"both"`, `"manual"`, anything else → `Ours`).
    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "theirs" => Self::Theirs,
            "both" => Self::Both,
            "manual" => Self::Manual,
            _ => Self::Ours,
        }
    }
}

/// Choice and optional manual text for one conflict hunk.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HunkChoice {
    pub choice: HunkChoiceKind,
    pub text: String,
}

impl HunkChoice {
    pub fn ours() -> Self {
        Self {
            choice: HunkChoiceKind::Ours,
            text: String::new(),
        }
    }

    pub fn theirs() -> Self {
        Self {
            choice: HunkChoiceKind::Theirs,
            text: String::new(),
        }
    }

    pub fn both() -> Self {
        Self {
            choice: HunkChoiceKind::Both,
            text: String::new(),
        }
    }

    pub fn manual(text: impl Into<String>) -> Self {
        Self {
            choice: HunkChoiceKind::Manual,
            text: text.into(),
        }
    }
}

// ---- Myers O(ND) diff -----------------------------------------------------------------------

fn myers(a: &[i32], b: &[i32], offset: usize, max_cost: usize, out: &mut Vec<DiffOp>) -> bool {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let limit = ((n + m) as usize).min(max_cost) as isize;
    let base = limit + 1;
    let mut furthest = vec![0isize; (limit * 2 + 3) as usize];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found: isize = -1;
    let mut d: isize = 0;
    while d <= limit && found < 0 {
        let mut k = -d;
        while k <= d {
            let down = k == -d
                || (k != d
                    && furthest[(base + k - 1) as usize] < furthest[(base + k + 1) as usize]);
            let mut x = if down {
                furthest[(base + k + 1) as usize]
            } else {
                furthest[(base + k - 1) as usize] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            furthest[(base + k) as usize] = x;
            if x >= n && y >= m {
                found = d;
                break;
            }
            k += 2;
        }
        trace.push(furthest[(base - d) as usize..=(base + d) as usize].to_vec());
        d += 1;
    }
    if found < 0 {
        return false;
    }

    let mut reversed = Vec::new();
    let mut x = n;
    let mut y = m;
    let mut d = found;
    while d > 0 {
        let before = &trace[(d - 1) as usize];
        let at = |k: isize| before[(k + d - 1) as usize];
        let k = x - y;
        let down = k == -d || (k != d && at(k - 1) < at(k + 1));
        let prev_k = if down { k + 1 } else { k - 1 };
        let prev_x = at(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            reversed.push(DiffOp {
                kind: DiffKind::Equal,
                old_index: Some(offset + (x - 1) as usize),
                new_index: Some(offset + (y - 1) as usize),
            });
            x -= 1;
            y -= 1;
        }
        if down {
            reversed.push(DiffOp {
                kind: DiffKind::Insert,
                old_index: None,
                new_index: Some(offset + (y - 1) as usize),
            });
        } else {
            reversed.push(DiffOp {
                kind: DiffKind::Delete,
                old_index: Some(offset + (x - 1) as usize),
                new_index: None,
            });
        }
        x = prev_x;
        y = prev_y;
        d -= 1;
    }
    while x > 0 && y > 0 {
        reversed.push(DiffOp {
            kind: DiffKind::Equal,
            old_index: Some(offset + (x - 1) as usize),
            new_index: Some(offset + (y - 1) as usize),
        });
        x -= 1;
        y -= 1;
    }
    reversed.reverse();
    out.extend(reversed);
    true
}

fn order_regions(ops: &mut [DiffOp]) {
    let mut i = 0;
    while i < ops.len() {
        if ops[i].kind == DiffKind::Equal {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < ops.len() && ops[j].kind != DiffKind::Equal {
            j += 1;
        }
        let mut region: Vec<DiffOp> = ops[i..j]
            .iter()
            .copied()
            .filter(|op| op.kind == DiffKind::Delete)
            .collect();
        region.extend(
            ops[i..j]
                .iter()
                .copied()
                .filter(|op| op.kind != DiffKind::Delete),
        );
        ops[i..j].copy_from_slice(&region);
        i = j;
    }
}

/// Minimal edit script between two sequences of interned tokens (Myers O(ND)). Deletions come
/// before insertions within each changed region. When the edit distance exceeds `max_cost`, the
/// remaining middle part is emitted as one delete block followed by one insert block.
pub fn diff_sequences(a: &[i32], b: &[i32], max_cost: usize) -> Vec<DiffOp> {
    let n = a.len();
    let m = b.len();
    let mut pre = 0;
    while pre < n && pre < m && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < n - pre && suf < m - pre && a[n - 1 - suf] == b[m - 1 - suf] {
        suf += 1;
    }
    let mut ops = Vec::with_capacity(n.max(m) + 8);
    for i in 0..pre {
        ops.push(DiffOp {
            kind: DiffKind::Equal,
            old_index: Some(i),
            new_index: Some(i),
        });
    }
    let an = n - pre - suf;
    let bm = m - pre - suf;
    let solved = an != 0
        && bm != 0
        && myers(
            &a[pre..pre + an],
            &b[pre..pre + bm],
            pre,
            max_cost.max(1),
            &mut ops,
        );
    if !solved {
        for i in 0..an {
            ops.push(DiffOp {
                kind: DiffKind::Delete,
                old_index: Some(pre + i),
                new_index: None,
            });
        }
        for j in 0..bm {
            ops.push(DiffOp {
                kind: DiffKind::Insert,
                old_index: None,
                new_index: Some(pre + j),
            });
        }
    }
    for k in 0..suf {
        ops.push(DiffOp {
            kind: DiffKind::Equal,
            old_index: Some(n - suf + k),
            new_index: Some(m - suf + k),
        });
    }
    order_regions(&mut ops);
    ops
}

fn lines_of(s: &str) -> Vec<Line<'_>> {
    let mut lines = split_lines(s);
    if lines
        .last()
        .is_some_and(|l| l.text.is_empty() && l.eol.is_none())
    {
        lines.pop();
    }
    lines
}

fn intern_strs<'a>(
    items: impl IntoIterator<Item = &'a str>,
    ids: &mut HashMap<&'a str, i32>,
) -> Vec<i32> {
    let mut out = Vec::new();
    for item in items {
        let next_id = ids.len() as i32;
        let id = *ids.entry(item).or_insert(next_id);
        out.push(id);
    }
    out
}

/// Line diff of two texts (lines compared without terminators).
pub fn diff_lines(old_text: &str, new_text: &str) -> Vec<DiffOp> {
    let old_lines = lines_of(old_text);
    let new_lines = lines_of(new_text);
    let mut ids = HashMap::new();
    let a = intern_strs(old_lines.iter().map(|l| l.text), &mut ids);
    let b = intern_strs(new_lines.iter().map(|l| l.text), &mut ids);
    diff_sequences(&a, &b, DEFAULT_MAX_COST)
}

// ---- Word segments & walking ----------------------------------------------------------------

fn is_word_or_astral(c: char) -> bool {
    is_word_char(c) || u32::from(c) > 0xFFFF
}

fn tokenize(s: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let Some(c) = s[i..].chars().next() else {
            break;
        };
        let mut j = i + c.len_utf8();
        if is_word_or_astral(c) {
            while let Some(next) = s[j..].chars().next() {
                if is_word_or_astral(next) {
                    j += next.len_utf8();
                } else {
                    break;
                }
            }
        } else if is_space(c) {
            while let Some(next) = s[j..].chars().next() {
                if is_space(next) {
                    j += next.len_utf8();
                } else {
                    break;
                }
            }
        }
        tokens.push(&s[i..j]);
        i = j;
    }
    tokens
}

fn merge_segments(tokens: &[&str], mut changed: Vec<bool>) -> Vec<WordSegment> {
    for i in 1..tokens.len().saturating_sub(1) {
        if !changed[i] && changed[i - 1] && changed[i + 1] && tokens[i].trim().is_empty() {
            changed[i] = true;
        }
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_changed = false;
    for (i, &tok) in tokens.iter().enumerate() {
        if i > 0 && changed[i] != current_changed {
            out.push(WordSegment {
                text: std::mem::take(&mut current),
                changed: current_changed,
            });
        }
        current_changed = changed[i];
        current.push_str(tok);
    }
    if !current.is_empty() {
        out.push(WordSegment {
            text: current,
            changed: current_changed,
        });
    }
    out
}

fn word_segments(old_line: &str, new_line: &str) -> (Vec<WordSegment>, Vec<WordSegment>) {
    let old_tokens = tokenize(old_line);
    let new_tokens = tokenize(new_line);
    let mut ids = HashMap::new();
    let a = intern_strs(old_tokens.iter().copied(), &mut ids);
    let b = intern_strs(new_tokens.iter().copied(), &mut ids);
    let ops = diff_sequences(&a, &b, 400);
    let mut old_changed = vec![true; old_tokens.len()];
    let mut new_changed = vec![true; new_tokens.len()];
    let mut same = 0usize;
    for op in ops {
        if op.kind == DiffKind::Equal
            && let (Some(oi), Some(ni)) = (op.old_index, op.new_index)
        {
            old_changed[oi] = false;
            new_changed[ni] = false;
            if !old_tokens[oi].trim().is_empty() {
                same += utf16_len(old_tokens[oi]);
            }
        }
    }
    let longest = utf16_len(old_line.trim()).max(utf16_len(new_line.trim()));
    if longest == 0 || same * 5 < longest * 2 {
        return (Vec::new(), Vec::new());
    }
    (
        merge_segments(&old_tokens, old_changed),
        merge_segments(&new_tokens, new_changed),
    )
}

#[derive(Default)]
struct Region {
    deleted: Vec<usize>,
    inserted: Vec<usize>,
}

fn walk<S>(
    ops: &[DiffOp],
    state: &mut S,
    mut on_equal: impl FnMut(&mut S, usize, usize),
    mut on_region: impl FnMut(&mut S, &Region),
) {
    let mut region = Region::default();
    let flush = |region: &mut Region, state: &mut S, on_region: &mut dyn FnMut(&mut S, &Region)| {
        if !region.deleted.is_empty() || !region.inserted.is_empty() {
            on_region(state, region);
        }
        region.deleted.clear();
        region.inserted.clear();
    };
    for &op in ops {
        match op.kind {
            DiffKind::Equal => {
                flush(&mut region, state, &mut on_region);
                if let (Some(o), Some(n)) = (op.old_index, op.new_index) {
                    on_equal(state, o, n);
                }
            }
            DiffKind::Delete => {
                if let Some(o) = op.old_index {
                    region.deleted.push(o);
                }
            }
            DiffKind::Insert => {
                if let Some(n) = op.new_index {
                    region.inserted.push(n);
                }
            }
        }
    }
    flush(&mut region, state, &mut on_region);
}

fn collapse<T: Clone>(
    rows: Vec<T>,
    context: i32,
    is_equal: impl Fn(&T) -> bool,
    line_nos: impl Fn(&T) -> (usize, usize),
    make_skip: impl Fn(usize, usize, usize) -> T,
) -> Vec<T> {
    if context < 0 {
        return rows;
    }
    let ctx = context as usize;
    let mut out = Vec::new();
    let n = rows.len();
    let mut i = 0;
    while i < n {
        if !is_equal(&rows[i]) {
            out.push(rows[i].clone());
            i += 1;
            continue;
        }
        let mut j = i;
        while j < n && is_equal(&rows[j]) {
            j += 1;
        }
        let keep_before = if i == 0 { 0 } else { ctx };
        let keep_after = if j == n { 0 } else { ctx };
        let hidden = (j - i) as isize - keep_before as isize - keep_after as isize;
        if hidden < 2 {
            out.extend_from_slice(&rows[i..j]);
        } else {
            out.extend_from_slice(&rows[i..i + keep_before]);
            let (old_start, new_start) = line_nos(&rows[i + keep_before]);
            out.push(make_skip(hidden as usize, old_start, new_start));
            out.extend_from_slice(&rows[j - keep_after..j]);
        }
        i = j;
    }
    out
}

fn with_eol(text: &str, eol: &str) -> String {
    if eol == "\n" && !text.contains('\r') {
        return text.to_string();
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if eol != "\n" {
        normalized.replace('\n', eol)
    } else {
        normalized
    }
}

fn has_line_break(s: &str) -> bool {
    s.contains('\n') || s.contains('\r')
}

fn append_piece(out: &mut String, piece: &str, eol: &str) {
    if piece.is_empty() {
        return;
    }
    if !out.is_empty() && !out.ends_with('\n') && !out.ends_with('\r') {
        out.push_str(eol);
    }
    out.push_str(piece);
}

fn joined_lines(lines: &[Line<'_>], indexes: &[usize]) -> String {
    let mut out = String::new();
    for &i in indexes {
        out.push_str(lines[i].text);
        out.push_str(lines[i].eol.as_str());
    }
    out
}

// ---- DiffHelper (with one-entry cache) ------------------------------------------------------

#[derive(Debug, Clone)]
struct CachedDiff {
    old_text: String,
    new_text: String,
    ops: Vec<DiffOp>,
}

/// Stateful helper caching the most recent [`diff_lines`] result across `stats`, `unified_rows`,
/// `split_rows`, `view_rows`, and `conflict_hunks`.
#[derive(Debug, Default)]
pub struct DiffHelper {
    cache: RefCell<Option<CachedDiff>>,
}

impl DiffHelper {
    pub fn new() -> Self {
        Self::default()
    }

    fn cached_diff(&self, old_text: &str, new_text: &str) -> Vec<DiffOp> {
        let mut slot = self.cache.borrow_mut();
        if let Some(c) = slot.as_ref()
            && c.old_text == old_text
            && c.new_text == new_text
        {
            return c.ops.clone();
        }
        let ops = diff_lines(old_text, new_text);
        *slot = Some(CachedDiff {
            old_text: old_text.to_string(),
            new_text: new_text.to_string(),
            ops: ops.clone(),
        });
        ops
    }

    /// Unified diff rows (deletions before insertions), collapsing unchanged runs outside
    /// `context` (`context < 0` keeps all lines).
    pub fn unified_rows(&self, old_text: &str, new_text: &str, context: i32) -> Vec<UnifiedRow> {
        let old_lines = lines_of(old_text);
        let new_lines = lines_of(new_text);
        let ops = self.cached_diff(old_text, new_text);
        let mut rows = Vec::new();
        walk(
            &ops,
            &mut rows,
            |rows, o, n| {
                rows.push(UnifiedRow {
                    kind: DiffRowKind::Equal,
                    old_no: o + 1,
                    new_no: n + 1,
                    text: old_lines[o].text.to_string(),
                    segments: Vec::new(),
                    count: 0,
                    old_start: 0,
                    new_start: 0,
                });
            },
            |rows, r| {
                let pairs = r.deleted.len().min(r.inserted.len());
                let segs: Vec<(Vec<WordSegment>, Vec<WordSegment>)> = (0..pairs)
                    .map(|p| {
                        word_segments(old_lines[r.deleted[p]].text, new_lines[r.inserted[p]].text)
                    })
                    .collect();
                for (p, &o) in r.deleted.iter().enumerate() {
                    rows.push(UnifiedRow {
                        kind: DiffRowKind::Delete,
                        old_no: o + 1,
                        new_no: 0,
                        text: old_lines[o].text.to_string(),
                        segments: if p < pairs {
                            segs[p].0.clone()
                        } else {
                            Vec::new()
                        },
                        count: 0,
                        old_start: 0,
                        new_start: 0,
                    });
                }
                for (p, &n) in r.inserted.iter().enumerate() {
                    rows.push(UnifiedRow {
                        kind: DiffRowKind::Insert,
                        old_no: 0,
                        new_no: n + 1,
                        text: new_lines[n].text.to_string(),
                        segments: if p < pairs {
                            segs[p].1.clone()
                        } else {
                            Vec::new()
                        },
                        count: 0,
                        old_start: 0,
                        new_start: 0,
                    });
                }
            },
        );
        collapse(
            rows,
            context,
            |r| r.kind == DiffRowKind::Equal,
            |r| (r.old_no, r.new_no),
            |count, old_start, new_start| UnifiedRow {
                kind: DiffRowKind::Skip,
                old_no: 0,
                new_no: 0,
                text: String::new(),
                segments: Vec::new(),
                count,
                old_start,
                new_start,
            },
        )
    }

    /// Side-by-side rows: paired changed lines are `Change`, unpaired ones `Delete` / `Insert`.
    pub fn split_rows(&self, old_text: &str, new_text: &str, context: i32) -> Vec<SplitRow> {
        let old_lines = lines_of(old_text);
        let new_lines = lines_of(new_text);
        let ops = self.cached_diff(old_text, new_text);
        let mut rows = Vec::new();
        walk(
            &ops,
            &mut rows,
            |rows, o, n| {
                rows.push(SplitRow {
                    kind: DiffRowKind::Equal,
                    old_no: o + 1,
                    new_no: n + 1,
                    left: old_lines[o].text.to_string(),
                    right: new_lines[n].text.to_string(),
                    left_segments: Vec::new(),
                    right_segments: Vec::new(),
                    count: 0,
                    old_start: 0,
                    new_start: 0,
                });
            },
            |rows, r| {
                let count = r.deleted.len().max(r.inserted.len());
                for p in 0..count {
                    let old_idx = r.deleted.get(p).copied();
                    let new_idx = r.inserted.get(p).copied();
                    let left = old_idx.map_or_else(String::new, |o| old_lines[o].text.to_string());
                    let right = new_idx.map_or_else(String::new, |n| new_lines[n].text.to_string());
                    let (left_segments, right_segments) = if old_idx.is_some() && new_idx.is_some()
                    {
                        word_segments(&left, &right)
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    let kind = match (old_idx.is_some(), new_idx.is_some()) {
                        (true, true) => DiffRowKind::Change,
                        (true, false) => DiffRowKind::Delete,
                        (false, _) => DiffRowKind::Insert,
                    };
                    rows.push(SplitRow {
                        kind,
                        old_no: old_idx.map_or(0, |o| o + 1),
                        new_no: new_idx.map_or(0, |n| n + 1),
                        left,
                        right,
                        left_segments,
                        right_segments,
                        count: 0,
                        old_start: 0,
                        new_start: 0,
                    });
                }
            },
        );
        collapse(
            rows,
            context,
            |r| r.kind == DiffRowKind::Equal,
            |r| (r.old_no, r.new_no),
            |count, old_start, new_start| SplitRow {
                kind: DiffRowKind::Skip,
                old_no: 0,
                new_no: 0,
                left: String::new(),
                right: String::new(),
                left_segments: Vec::new(),
                right_segments: Vec::new(),
                count,
                old_start,
                new_start,
            },
        )
    }

    /// Unified or split rows normalised into [`ViewRow`] (all fields populated).
    pub fn view_rows(
        &self,
        old_text: &str,
        new_text: &str,
        split: bool,
        context: i32,
    ) -> Vec<ViewRow> {
        if split {
            self.split_rows(old_text, new_text, context)
                .into_iter()
                .map(|r| ViewRow {
                    kind: r.kind,
                    old_no: r.old_no,
                    new_no: r.new_no,
                    count: r.count,
                    old_start: r.old_start,
                    new_start: r.new_start,
                    text: String::new(),
                    left_text: r.left,
                    right_text: r.right,
                    segments: Vec::new(),
                    left_segments: r.left_segments,
                    right_segments: r.right_segments,
                })
                .collect()
        } else {
            self.unified_rows(old_text, new_text, context)
                .into_iter()
                .map(|r| ViewRow {
                    kind: r.kind,
                    old_no: r.old_no,
                    new_no: r.new_no,
                    count: r.count,
                    old_start: r.old_start,
                    new_start: r.new_start,
                    text: r.text,
                    left_text: String::new(),
                    right_text: String::new(),
                    segments: r.segments,
                    left_segments: Vec::new(),
                    right_segments: Vec::new(),
                })
                .collect()
        }
    }

    /// Added, removed, and unchanged line counts.
    pub fn stats(&self, old_text: &str, new_text: &str) -> DiffStats {
        let ops = self.cached_diff(old_text, new_text);
        let mut s = DiffStats::default();
        for op in ops {
            match op.kind {
                DiffKind::Insert => s.added += 1,
                DiffKind::Delete => s.removed += 1,
                DiffKind::Equal => s.unchanged += 1,
            }
        }
        s
    }

    /// Two-way conflict hunks in document order, keeping original bytes and terminators.
    pub fn conflict_hunks(&self, ours: &str, theirs: &str) -> Vec<ConflictHunk> {
        let ours_lines = lines_of(ours);
        let theirs_lines = lines_of(theirs);
        let ops = self.cached_diff(ours, theirs);
        let mut hunks = Vec::new();
        let mut same: Vec<usize> = Vec::new();
        let flush_same = |same: &mut Vec<usize>, hunks: &mut Vec<ConflictHunk>| {
            if !same.is_empty() {
                hunks.push(ConflictHunk::Same {
                    text: joined_lines(&ours_lines, same),
                    lines: same.len(),
                });
                same.clear();
            }
        };
        walk(
            &ops,
            &mut same,
            |same, o, _| same.push(o),
            |same, r| {
                flush_same(same, &mut hunks);
                hunks.push(ConflictHunk::Conflict {
                    ours: joined_lines(&ours_lines, &r.deleted),
                    theirs: joined_lines(&theirs_lines, &r.inserted),
                    ours_line: r.deleted.first().map_or(0, |&i| i + 1),
                    theirs_line: r.inserted.first().map_or(0, |&i| i + 1),
                });
            },
        );
        flush_same(&mut same, &mut hunks);
        hunks
    }

    /// Resolve `hunks` using per-conflict `choices`, preserving line endings.
    pub fn resolve_hunks(&self, hunks: &[ConflictHunk], choices: &[HunkChoice]) -> String {
        resolve_hunks(hunks, choices)
    }

    /// Indexes of `Conflict` hunks in `hunks`.
    pub fn conflict_indexes(&self, hunks: &[ConflictHunk]) -> Vec<usize> {
        conflict_indexes(hunks)
    }

    /// Resolve `hunks` with parallel string slices of choices (`""` → `"ours"`) and manual texts.
    pub fn resolve_hunks_with(
        &self,
        hunks: &[ConflictHunk],
        choices: &[String],
        texts: &[String],
    ) -> String {
        resolve_hunks_with(hunks, choices, texts)
    }

    /// Escaped rich text (`white-space:pre-wrap`) of `segments` with changed pieces highlighted.
    pub fn segments_html(&self, segments: &[WordSegment], highlight: &str) -> String {
        segments_html(segments, highlight)
    }
}

/// Resolve `hunks` using per-conflict `choices`, preserving line endings.
pub fn resolve_hunks(hunks: &[ConflictHunk], choices: &[HunkChoice]) -> String {
    let mut all = String::new();
    for h in hunks {
        match h {
            ConflictHunk::Same { text, .. } => all.push_str(text),
            ConflictHunk::Conflict { ours, .. } => all.push_str(ours),
        }
    }
    let eol = detect_eol(&all).as_str();
    let mut out = String::new();
    let mut conflict = 0usize;
    for h in hunks {
        match h {
            ConflictHunk::Same { text, .. } => append_piece(&mut out, text, eol),
            ConflictHunk::Conflict { ours, theirs, .. } => {
                let c = choices.get(conflict);
                conflict += 1;
                let kind = c.map_or(HunkChoiceKind::Ours, |ch| ch.choice);
                match kind {
                    HunkChoiceKind::Theirs => append_piece(&mut out, theirs, eol),
                    HunkChoiceKind::Both => {
                        append_piece(&mut out, ours, eol);
                        append_piece(&mut out, theirs, eol);
                    }
                    HunkChoiceKind::Manual => {
                        let sides = format!("{ours}{theirs}");
                        let piece_eol = if has_line_break(&sides) {
                            detect_eol(&sides).as_str()
                        } else {
                            eol
                        };
                        let manual_text = c.map_or("", |ch| ch.text.as_str());
                        append_piece(&mut out, &with_eol(manual_text, piece_eol), eol);
                    }
                    HunkChoiceKind::Ours => append_piece(&mut out, ours, eol),
                }
            }
        }
    }
    out
}

/// Indexes of `Conflict` hunks in `hunks`.
pub fn conflict_indexes(hunks: &[ConflictHunk]) -> Vec<usize> {
    hunks
        .iter()
        .enumerate()
        .filter_map(|(i, h)| h.is_conflict().then_some(i))
        .collect()
}

/// Resolve `hunks` with parallel choice strings (`""` counts as `"ours"`) and manual texts.
pub fn resolve_hunks_with(hunks: &[ConflictHunk], choices: &[String], texts: &[String]) -> String {
    let list: Vec<HunkChoice> = choices
        .iter()
        .enumerate()
        .map(|(i, choice)| HunkChoice {
            choice: HunkChoiceKind::from_str_lossy(if choice.is_empty() {
                "ours"
            } else {
                choice.as_str()
            }),
            text: texts.get(i).cloned().unwrap_or_default(),
        })
        .collect();
    resolve_hunks(hunks, &list)
}

/// Escaped rich text (white-space preserved) of `segments` with changed pieces highlighted.
pub fn segments_html(segments: &[WordSegment], highlight: &str) -> String {
    let mut out = String::from("<span style=\"white-space:pre-wrap\">");
    let open = format!(
        "<span style=\"background-color:{}\">",
        brulion_qt::to_html_escaped(highlight)
    );
    for seg in segments {
        let escaped = brulion_qt::to_html_escaped(&seg.text);
        if seg.changed {
            out.push_str(&open);
            out.push_str(&escaped);
            out.push_str("</span>");
        } else {
            out.push_str(&escaped);
        }
    }
    out.push_str("</span>");
    out
}
