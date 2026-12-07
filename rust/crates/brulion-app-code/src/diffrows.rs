//! The rows of the changes panel's own diff view and of its file list as a tree — pure
//! functions, the port of `src/app/gitpanel/gitdiffrows.{h,cpp}` (docs/CODE-GIT.md "The panel"):
//!
//! * [`diff_rows`] — hunks of a line diff ([`crate::diff::diff_sequences`], Myers): a "hunk" row
//!   before each (`@@ -a,b +c,d @@`, the lines it changes on each side — what `stage_hunk` and
//!   its kin take), "skip" rows for the unchanged lines between, word changes of paired lines;
//! * [`find_rows`], [`longest_line`], [`line_html`] — search in the rows, a line's rich text;
//! * [`tree_rows`] — the changed files under their folders;
//! * [`review_comment`], [`selected_ranges`], [`language_of`] — a comment on lines of the diff.
//!
//! Every row has every field (the QML delegate reads them all): [`DiffRow`] is the C++'s
//! `QVariantMap` with its keys as fields. Lines are compared without their terminators; with
//! `ignore_whitespace` without any whitespace (`git diff -w`).
//!
//! # Differences from the C++
//!
//! * Word changes and the marks of [`line_html`] walk characters (code points), where the C++
//!   walks UTF-16 units: two emoji sharing a high surrogate keep a common "prefix" of half a
//!   character there, none here. `longest_line` still counts UTF-16 units (a tab is 4).
//! * A row is a struct, the change rows of the file list are [`Change`]s (the keys of
//!   `CodeGit.changes`).

use brulion_codefiles::{CodeState, CodeToken, code_token_name, has_syntax, lex_code_line};
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::{case_fold, case_fold_char, is_letter_or_number, is_space, to_lower};
use std::collections::HashMap;

use crate::diff::{DEFAULT_MAX_COST, DiffKind, DiffOp, diff_sequences};

/// `diffRows`' options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiffOptions {
    pub split: bool,
    pub ignore_whitespace: bool,
    /// Unchanged lines kept around each change; < 0 all of them (no "skip" rows).
    pub context: i32,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            split: false,
            ignore_whitespace: false,
            context: 3,
        }
    }
}

/// What a row is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowKind {
    Hunk,
    #[default]
    Equal,
    Delete,
    Insert,
    /// Split: a deleted line beside the line that replaced it.
    Change,
    Skip,
}

impl RowKind {
    /// The name QML reads: "hunk", "equal", "delete", "insert", "change", "skip".
    pub fn name(self) -> &'static str {
        match self {
            RowKind::Hunk => "hunk",
            RowKind::Equal => "equal",
            RowKind::Delete => "delete",
            RowKind::Insert => "insert",
            RowKind::Change => "change",
            RowKind::Skip => "skip",
        }
    }
}

/// A part of a line that is changed or not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seg {
    pub text: String,
    pub changed: bool,
}

/// One row of the diff view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: RowKind,
    /// The hunk's index (-1 for "skip").
    pub hunk: i32,
    /// 1-based line numbers (0: none on that side).
    pub old_no: i32,
    pub new_no: i32,
    /// Unified: the line (an "equal" row's new text); "hunk": its header; split: "".
    pub line: String,
    /// Split: the old and the new line.
    pub left_line: String,
    pub right_line: String,
    /// Word changes of a paired line (empty: none).
    pub segs: Vec<Seg>,
    pub left_segs: Vec<Seg>,
    pub right_segs: Vec<Seg>,
    /// "skip": how many unchanged lines it stands for.
    pub hidden_lines: i32,
    /// "hunk": the lines it changes on each side (a deletion counts on the new side at the line it
    /// comes before, an insertion on the old side likewise — `gitcli::Hunk`'s rule).
    pub old_first: i32,
    pub old_last: i32,
    pub new_first: i32,
    pub new_last: i32,
}

fn new_row(kind: RowKind, hunk: i32) -> DiffRow {
    DiffRow {
        kind,
        hunk,
        ..DiffRow::default()
    }
}

/// The lines of `text` without their terminators (a last line without one too; nothing after a
/// final newline).
fn lines_of(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
        let mut line = &text[start..end];
        if let Some(stripped) = line.strip_suffix('\r') {
            line = stripped;
        }
        out.push(line.to_string());
        start = end + 1;
    }
    out
}

fn without_whitespace(line: &str) -> String {
    line.chars().filter(|&c| !is_space(c)).collect()
}

fn is_word(c: char) -> bool {
    is_letter_or_number(c) || c == '_'
}

fn segments_of(chars: &[char], prefix: usize, suffix: usize) -> Vec<Seg> {
    let mut out = Vec::new();
    if prefix > 0 {
        out.push(Seg {
            text: chars[..prefix].iter().collect(),
            changed: false,
        });
    }
    let middle: String = chars[prefix..chars.len() - suffix].iter().collect();
    if !middle.is_empty() {
        out.push(Seg {
            text: middle,
            changed: true,
        });
    }
    if suffix > 0 {
        out.push(Seg {
            text: chars[chars.len() - suffix..].iter().collect(),
            changed: false,
        });
    }
    out
}

/// The changed middle of a paired line (after the common start, before the common end) — the
/// rest unchanged. `None` when the lines have nothing in common (all changed: no highlight).
fn word_changes(a: &str, b: &str) -> Option<(Vec<Seg>, Vec<Seg>)> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let shorter = a.len().min(b.len());
    let mut prefix = 0;
    while prefix < shorter && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < shorter - prefix && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix] {
        suffix += 1;
    }
    // Back to a word's start / end, so whole words are marked.
    while prefix > 0
        && is_word(a[prefix - 1])
        && ((prefix < a.len() && is_word(a[prefix])) || (prefix < b.len() && is_word(b[prefix])))
    {
        prefix -= 1;
    }
    loop {
        if suffix == 0 || !is_word(a[a.len() - suffix]) {
            break;
        }
        let a_before = a.len() as i64 - suffix as i64 - 1;
        let b_before = b.len() as i64 - suffix as i64 - 1;
        let a_word = a_before >= prefix as i64 && is_word(a[a_before as usize]);
        let b_word = b_before >= prefix as i64 && is_word(b[b_before as usize]);
        if !(a_word || b_word) {
            break;
        }
        suffix -= 1;
    }
    if prefix == 0 && suffix == 0 {
        return None;
    }
    Some((
        segments_of(&a, prefix, suffix),
        segments_of(&b, prefix, suffix),
    ))
}

fn mark(line: i32, first: &mut i32, last: &mut i32) {
    if *first == 0 || line < *first {
        *first = line;
    }
    if line > *last {
        *last = line;
    }
}

/// The rows of a diff of `old_text` against `new_text`.
pub fn diff_rows(old_text: &str, new_text: &str, options: &DiffOptions) -> Vec<DiffRow> {
    let a = lines_of(old_text);
    let b = lines_of(new_text);
    let mut ids: HashMap<String, i32> = HashMap::new();
    let mut intern = |line: &str| -> i32 {
        let key = if options.ignore_whitespace {
            without_whitespace(line)
        } else {
            line.to_string()
        };
        let next = ids.len() as i32;
        *ids.entry(key).or_insert(next)
    };
    let ka: Vec<i32> = a.iter().map(|l| intern(l)).collect();
    let kb: Vec<i32> = b.iter().map(|l| intern(l)).collect();
    let ops: Vec<DiffOp> = diff_sequences(&ka, &kb, DEFAULT_MAX_COST);

    // The changed ops' ranges, grown by the context and joined where they meet: (from, to).
    let n = ops.len();
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    if options.context < 0 {
        // Everything as one hunk (no "skip" rows); nothing changed: no rows.
        if ops.iter().any(|op| op.kind != DiffKind::Equal) {
            hunks.push((0, n));
        }
    } else {
        let c = options.context as usize;
        let mut i = 0;
        while i < n {
            if ops[i].kind == DiffKind::Equal {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < n && ops[j].kind != DiffKind::Equal {
                j += 1;
            }
            let range = (i.saturating_sub(c), n.min(j + c));
            match hunks.last_mut() {
                Some(last) if range.0 <= last.1 => last.1 = range.1,
                _ => hunks.push(range),
            }
            i = j;
        }
    }

    let mut out: Vec<DiffRow> = Vec::new();
    // The old / new line before op `i` (counting from 1).
    let line_before = |i: usize, old_side: bool| -> i32 {
        for k in (0..i).rev() {
            let index = if old_side {
                ops[k].old_index
            } else {
                ops[k].new_index
            };
            if index >= 0 {
                return index + 1;
            }
        }
        0
    };
    let mut shown = 0usize;
    for (h, &(from, to)) in hunks.iter().enumerate() {
        if from > shown {
            let mut skip = new_row(RowKind::Skip, -1);
            skip.hidden_lines = (from - shown) as i32;
            out.push(skip);
        }
        // The header: starts, counts and the changed lines.
        let mut header = new_row(RowKind::Hunk, h as i32);
        let mut old_count = 0;
        let mut new_count = 0;
        let (mut old_first, mut old_last, mut new_first, mut new_last) = (0, 0, 0, 0);
        let mut o = line_before(from, true) + 1;
        let mut nn = line_before(from, false) + 1;
        let old_start = o;
        let new_start = nn;
        // (gitcli::Hunk's rule: a replaced line counts at the deleted line on the old side.)
        let mut after_delete = false;
        for op in &ops[from..to] {
            match op.kind {
                DiffKind::Equal => {
                    o += 1;
                    nn += 1;
                    old_count += 1;
                    new_count += 1;
                    after_delete = false;
                }
                DiffKind::Delete => {
                    mark(o, &mut old_first, &mut old_last);
                    mark(nn, &mut new_first, &mut new_last);
                    o += 1;
                    old_count += 1;
                    after_delete = true;
                }
                DiffKind::Insert => {
                    mark(nn, &mut new_first, &mut new_last);
                    mark(
                        if after_delete { o - 1 } else { o },
                        &mut old_first,
                        &mut old_last,
                    );
                    nn += 1;
                    new_count += 1;
                }
            }
        }
        // (git's convention: a side with no lines starts at the line before.)
        header.line = format!(
            "@@ -{},{} +{},{} @@",
            if old_count == 0 {
                old_start - 1
            } else {
                old_start
            },
            old_count,
            if new_count == 0 {
                new_start - 1
            } else {
                new_start
            },
            new_count
        );
        header.old_first = old_first;
        header.old_last = old_last;
        header.new_first = new_first;
        header.new_last = new_last;
        out.push(header);

        let mut i = from;
        while i < to {
            let op = ops[i];
            if op.kind == DiffKind::Equal {
                let mut r = new_row(RowKind::Equal, h as i32);
                r.old_no = op.old_index + 1;
                r.new_no = op.new_index + 1;
                if options.split {
                    r.left_line = a[op.old_index as usize].clone();
                    r.right_line = b[op.new_index as usize].clone();
                } else {
                    r.line = b[op.new_index as usize].clone();
                }
                out.push(r);
                i += 1;
                continue;
            }
            // A block of deletions, then of insertions: paired one by one.
            let mut dels: Vec<usize> = Vec::new();
            let mut ins: Vec<usize> = Vec::new();
            while i < to && ops[i].kind == DiffKind::Delete {
                dels.push(ops[i].old_index as usize);
                i += 1;
            }
            while i < to && ops[i].kind == DiffKind::Insert {
                ins.push(ops[i].new_index as usize);
                i += 1;
            }
            let mut del_segs: Vec<Vec<Seg>> = vec![Vec::new(); dels.len()];
            let mut ins_segs: Vec<Vec<Seg>> = vec![Vec::new(); ins.len()];
            for (k, (&d, &n)) in dels.iter().zip(ins.iter()).enumerate() {
                if let Some((sa, sb)) = word_changes(&a[d], &b[n]) {
                    del_segs[k] = sa;
                    ins_segs[k] = sb;
                }
            }
            if options.split {
                for k in 0..dels.len().max(ins.len()) {
                    let left = dels.get(k).copied();
                    let right = ins.get(k).copied();
                    let kind = match (left, right) {
                        (Some(_), Some(_)) => RowKind::Change,
                        (Some(_), None) => RowKind::Delete,
                        _ => RowKind::Insert,
                    };
                    let mut r = new_row(kind, h as i32);
                    if let Some(d) = left {
                        r.old_no = d as i32 + 1;
                        r.left_line = a[d].clone();
                        r.left_segs = del_segs.get(k).cloned().unwrap_or_default();
                    }
                    if let Some(n) = right {
                        r.new_no = n as i32 + 1;
                        r.right_line = b[n].clone();
                        r.right_segs = ins_segs.get(k).cloned().unwrap_or_default();
                    }
                    out.push(r);
                }
            } else {
                for (&d, segs) in dels.iter().zip(del_segs) {
                    let mut r = new_row(RowKind::Delete, h as i32);
                    r.old_no = d as i32 + 1;
                    r.line = a[d].clone();
                    r.segs = segs;
                    out.push(r);
                }
                for (&n, segs) in ins.iter().zip(ins_segs) {
                    let mut r = new_row(RowKind::Insert, h as i32);
                    r.new_no = n as i32 + 1;
                    r.line = b[n].clone();
                    r.segs = segs;
                    out.push(r);
                }
            }
        }
        shown = to;
    }
    if !hunks.is_empty() && shown < n {
        let mut skip = new_row(RowKind::Skip, -1);
        skip.hidden_lines = (n - shown) as i32;
        out.push(skip);
    }
    out
}

/// The indexes of the rows whose line (or left / right line) holds `query`, case-insensitive
/// ("hunk" and "skip" rows never).
pub fn find_rows(rows: &[DiffRow], query: &str) -> Vec<i32> {
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    for (i, r) in rows.iter().enumerate() {
        if r.kind == RowKind::Hunk || r.kind == RowKind::Skip {
            continue;
        }
        if brulion_qt::contains_ignoring_case(&r.line, query)
            || brulion_qt::contains_ignoring_case(&r.left_line, query)
            || brulion_qt::contains_ignoring_case(&r.right_line, query)
        {
            out.push(i as i32);
        }
    }
    out
}

/// The longest line of the rows, in characters (UTF-16 units; a tab counted as 4).
pub fn longest_line(rows: &[DiffRow]) -> i32 {
    fn width(s: &str) -> i32 {
        s.chars()
            .map(|c| if c == '\t' { 4 } else { c.len_utf16() as i32 })
            .sum()
    }
    let mut longest = 0;
    for r in rows {
        if r.kind == RowKind::Hunk {
            continue;
        }
        longest = longest.max(width(&r.line));
        longest = longest.max(width(&r.left_line));
        longest = longest.max(width(&r.right_line));
    }
    longest
}

/// `index_of(query, from, Qt::CaseInsensitive)` on folded characters.
fn find_folded(text: &[char], query: &[char], from: usize) -> Option<usize> {
    if query.is_empty() || query.len() > text.len() {
        return None;
    }
    (from..=text.len() - query.len()).find(|&i| text[i..i + query.len()] == *query)
}

/// What a theme's colour text may hold (`#rrggbb`, `rgba(…)`, a name): nothing that would end the
/// style.
fn is_safe_colour(colour: &str) -> bool {
    !colour.is_empty()
        && colour
            .chars()
            .all(|c| is_letter_or_number(c) || matches!(c, '#' | '(' | ')' | ',' | '.' | ' '))
}

/// `text` as rich text: `segs`' changed parts on `change_colour`, every occurrence of `query`
/// (case-insensitive) on `find_colour`; white space kept (`wrap`: pre-wrap, else pre). Escaped.
/// "" when nothing is marked (the line is plain text then).
///
/// `language` (`language_for_path`'s name; "" or one the lexer does not know: none) adds the
/// line's syntax colours from `palette` (`{token name: colour text}`, `code_token_name`'s names;
/// a kind without one keeps the text's colour, comments are set in italics) — the line lexed on
/// its own (a diff shows lines out of their file: a string or comment opened above starts fresh).
#[allow(clippy::too_many_arguments)]
pub fn line_html(
    text: &str,
    segs: &[Seg],
    change_colour: &str,
    query: &str,
    find_colour: &str,
    wrap: bool,
    language: &str,
    palette: &HashMap<String, String>,
) -> String {
    let chars: Vec<char> = text.chars().collect();
    // Per character: 0 plain, 1 changed, 2 found.
    let mut marks = vec![0u8; chars.len()];
    let mut at = 0usize;
    for s in segs {
        let length = s.text.chars().count();
        if s.changed {
            for m in marks
                .iter_mut()
                .take((at + length).min(chars.len()))
                .skip(at)
            {
                *m = 1;
            }
        }
        at += length;
    }
    if !query.is_empty() {
        let folded: Vec<char> = chars.iter().map(|&c| case_fold_char(c)).collect();
        let q: Vec<char> = query.chars().map(case_fold_char).collect();
        let mut from = 0;
        while let Some(found) = find_folded(&folded, &q, from) {
            for m in marks.iter_mut().skip(found).take(q.len()) {
                *m = 2;
            }
            from = found + q.len().max(1);
        }
    }
    // Per character: the syntax colour's index in `colours` (0 none) and whether it is a comment.
    let mut tokens = vec![0u8; chars.len()];
    let mut colours: Vec<String> = vec![String::new()];
    let mut italic: Vec<bool> = vec![false];
    if !language.is_empty() && !palette.is_empty() && has_syntax(language) {
        let mut state = CodeState::default();
        let spans = lex_code_line(language, text, &mut state);
        let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        let char_at = |byte: usize| starts.partition_point(|&s| s < byte);
        let mut index_of: HashMap<CodeToken, u8> = HashMap::new();
        for span in &spans {
            let index = match index_of.get(&span.kind) {
                Some(&i) => i,
                None => {
                    // (A colour's text from the theme: QColor's name, "#rrggbb" or "rgba(…)";
                    // anything else — a quote that would end the style — is no colour.)
                    let colour = palette
                        .get(code_token_name(span.kind))
                        .cloned()
                        .unwrap_or_default();
                    let safe = is_safe_colour(&colour);
                    let comment = span.kind == CodeToken::Comment;
                    let i = if !safe && !comment {
                        0
                    } else {
                        colours.push(if safe { colour } else { String::new() });
                        italic.push(comment);
                        (colours.len() - 1) as u8
                    };
                    index_of.insert(span.kind, i);
                    i
                }
            };
            let from = char_at(span.from);
            let to = char_at(span.from + span.length);
            for t in tokens.iter_mut().take(to).skip(from) {
                *t = index;
            }
        }
    }
    if !marks.contains(&1) && !marks.contains(&2) && tokens.iter().all(|&t| t == 0) {
        return String::new(); // (nothing to mark or colour: the line as plain text)
    }
    let mut out = if wrap {
        String::from("<span style=\"white-space:pre-wrap\">")
    } else {
        String::from("<span style=\"white-space:pre\">")
    };
    let mut i = 0;
    while i < chars.len() {
        let mut j = i;
        while j < chars.len() && marks[j] == marks[i] && tokens[j] == tokens[i] {
            j += 1;
        }
        let piece_raw: String = chars[i..j].iter().collect();
        let piece = brulion_qt::to_html_escaped(&piece_raw);
        let mut style: Vec<String> = Vec::new();
        if marks[i] != 0 {
            let colour = if marks[i] == 1 {
                change_colour
            } else {
                find_colour
            };
            style.push(format!(
                "background-color:{}",
                brulion_qt::to_html_escaped(colour)
            ));
        }
        let token = tokens[i] as usize;
        if token != 0 {
            if !colours[token].is_empty() {
                style.push(format!("color:{}", colours[token]));
            }
            if italic[token] {
                style.push(String::from("font-style:italic"));
            }
        }
        if style.is_empty() {
            out.push_str(&piece);
        } else {
            out.push_str("<span style=\"");
            out.push_str(&style.join(";"));
            out.push_str("\">");
            out.push_str(&piece);
            out.push_str("</span>");
        }
        i = j;
    }
    out.push_str("</span>");
    out
}

// ---- The tree -------------------------------------------------------------------------------------

/// One row of the changes list (`CodeGit.changes`): `status` is "modified" | "added" | "deleted" |
/// "renamed" | "untracked" | "conflicted".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub old_path: String,
    pub status: String,
    pub letter: String,
    pub staged: bool,
    pub unstaged: bool,
    /// -1: unknown (binary, new and not counted).
    pub additions: i32,
    pub deletions: i32,
    pub binary: bool,
    /// The file's name (a rename's new one).
    pub name: String,
    /// Its folder ("" at the top).
    pub dir: String,
}

impl Default for Change {
    fn default() -> Self {
        Self {
            path: String::new(),
            old_path: String::new(),
            status: String::new(),
            letter: String::new(),
            staged: false,
            unstaged: false,
            additions: -1,
            deletions: -1,
            binary: false,
            name: String::new(),
            dir: String::new(),
        }
    }
}

/// A tree row is a folder or a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    Folder,
    File,
}

/// A row of the file list as a tree: a change row with the tree's keys. For a folder `change.path`
/// is its folder and `change.name` what the row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub kind: TreeKind,
    pub change: Change,
    pub depth: i32,
    pub collapsed: bool,
    /// A folder's files, nested ones too (0 for a file).
    pub file_count: i32,
}

#[derive(Default)]
struct Folder {
    folders: HashMap<String, Folder>,
    files: Vec<Change>,
    file_count: i32,
}

fn add_file(root: &mut Folder, change: &Change) {
    let path = change.path.trim_end_matches('/');
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let mut f = root;
    f.file_count += 1;
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        f = f.folders.entry((*part).to_string()).or_default();
        f.file_count += 1;
    }
    f.files.push(change.clone());
}

fn sorted_names(folder: &Folder) -> Vec<&String> {
    let mut names: Vec<&String> = folder.folders.keys().collect();
    names.sort_by(|a, b| utf16_cmp(a, b));
    names
}

fn emit_folder(
    folder: &Folder,
    prefix: &str,
    depth: i32,
    collapsed: &[String],
    out: &mut Vec<TreeRow>,
) {
    for key in sorted_names(folder) {
        // A chain of folders with only one folder in each: one row.
        let mut name = key.clone();
        let mut f = &folder.folders[key];
        while f.files.is_empty() && f.folders.len() == 1 {
            let (next_name, next) = f.folders.iter().next().expect("one folder");
            name.push('/');
            name.push_str(next_name);
            f = next;
        }
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let folded = collapsed.contains(&path);
        out.push(TreeRow {
            kind: TreeKind::Folder,
            change: Change {
                path: path.clone(),
                name,
                dir: prefix.to_string(),
                ..Change::default()
            },
            depth,
            collapsed: folded,
            file_count: f.file_count,
        });
        if !folded {
            emit_folder(f, &path, depth + 1, collapsed, out);
        }
    }
    let mut files: Vec<&Change> = folder.files.iter().collect();
    // (by the folded names in UTF-16 order)
    files.sort_by(|x, y| utf16_cmp(&case_fold(&x.name), &case_fold(&y.name)));
    for c in files {
        out.push(TreeRow {
            kind: TreeKind::File,
            change: c.clone(),
            depth,
            collapsed: false,
            file_count: 0,
        });
    }
}

/// The file list as a tree: a "folder" row for each folder (a chain of folders with nothing else
/// in them in one row: "src/app/ui"), its files under it, folded ones' contents left out. Folders
/// first, then files, each by name.
pub fn tree_rows(changes: &[Change], collapsed: &[String]) -> Vec<TreeRow> {
    let mut root = Folder::default();
    for c in changes {
        add_file(&mut root, c);
    }
    let mut out = Vec::new();
    emit_folder(&root, "", 0, collapsed, &mut out);
    out
}

// ---- Review comments ------------------------------------------------------------------------------

/// The language of a fenced code block for a file's name ("cpp", "qml", "python" …; "" none).
pub fn language_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or("");
    if name == "CMakeLists.txt" {
        return "cmake".to_string();
    }
    if name == "Makefile" {
        return "makefile".to_string();
    }
    if name == "Dockerfile" {
        return "dockerfile".to_string();
    }
    let suffix = match name.rfind('.') {
        Some(i) => to_lower(&name[i + 1..]),
        None => return String::new(),
    };
    let language = match suffix.as_str() {
        "c" => "c",
        "h" | "hpp" | "cpp" | "cc" | "cxx" => "cpp",
        "qml" => "qml",
        "js" | "mjs" => "javascript",
        "jsx" => "jsx",
        "ts" => "typescript",
        "tsx" => "tsx",
        "py" => "python",
        "rs" => "rust",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "cs" => "csharp",
        "rb" => "ruby",
        "php" => "php",
        "lua" => "lua",
        "luau" => "luau",
        "sh" | "bash" | "zsh" => "bash",
        "nix" => "nix",
        "cmake" => "cmake",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" => "xml",
        "html" => "html",
        "css" => "css",
        "scss" => "scss",
        "sql" => "sql",
        "md" | "markdown" => "markdown",
        "dart" => "dart",
        "zig" => "zig",
        "hs" => "haskell",
        "ex" => "elixir",
        "vue" => "vue",
        "svelte" => "svelte",
        "ini" => "ini",
        "diff" => "diff",
        _ => "",
    };
    language.to_string()
}

/// The first and last line numbers on each side (0, 0: none of that side).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineRanges {
    pub old_first: i32,
    pub old_last: i32,
    pub new_first: i32,
    pub new_last: i32,
}

/// The old and the new lines rows `from..=to` show (either order; hunk and skip rows left out).
pub fn selected_ranges(rows: &[DiffRow], from: i32, to: i32) -> LineRanges {
    let (from, to) = if from > to { (to, from) } else { (from, to) };
    let mut r = LineRanges::default();
    let low = from.max(0);
    let high = to.min(rows.len() as i32 - 1);
    let mut i = low;
    while i <= high {
        let row = &rows[i as usize];
        i += 1;
        if row.kind == RowKind::Hunk || row.kind == RowKind::Skip {
            continue;
        }
        if row.old_no > 0 {
            r.old_first = if r.old_first == 0 {
                row.old_no
            } else {
                r.old_first.min(row.old_no)
            };
            r.old_last = r.old_last.max(row.old_no);
        }
        if row.new_no > 0 {
            r.new_first = if r.new_first == 0 {
                row.new_no
            } else {
                r.new_first.min(row.new_no)
            };
            r.new_last = r.new_last.max(row.new_no);
        }
    }
    r
}

/// A review comment for the chat: where (`path`, the lines), the lines of rows `from..=to` in a
/// fenced block (the file's language; "diff" with + / − when the lines are not all of one side)
/// and the comment.
pub fn review_comment(path: &str, rows: &[DiffRow], from: i32, to: i32, comment: &str) -> String {
    let (from, to) = if from > to { (to, from) } else { (from, to) };
    let from = from.max(0);
    let to = to.min(rows.len() as i32 - 1);
    let mut new_lines: Vec<String> = Vec::new();
    let mut diff_lines: Vec<String> = Vec::new();
    let (mut new_first, mut new_last, mut old_first, mut old_last) = (0, 0, 0, 0);
    let mut removed = false;
    let mut i = from;
    while i <= to {
        let r = &rows[i as usize];
        i += 1;
        if r.kind == RowKind::Hunk || r.kind == RowKind::Skip {
            continue;
        }
        if r.new_no > 0 {
            mark(r.new_no, &mut new_first, &mut new_last);
        }
        if r.old_no > 0 {
            mark(r.old_no, &mut old_first, &mut old_last);
        }
        let split = r.line.is_empty() && (!r.left_line.is_empty() || !r.right_line.is_empty());
        let old_text = if split { &r.left_line } else { &r.line };
        let new_text = if split { &r.right_line } else { &r.line };
        match r.kind {
            RowKind::Equal => {
                new_lines.push(new_text.clone());
                diff_lines.push(format!(" {new_text}"));
            }
            RowKind::Delete => {
                removed = true;
                diff_lines.push(format!("-{old_text}"));
            }
            RowKind::Insert => {
                new_lines.push(new_text.clone());
                diff_lines.push(format!("+{new_text}"));
            }
            RowKind::Change => {
                removed = true;
                diff_lines.push(format!("-{old_text}"));
                new_lines.push(new_text.clone());
                diff_lines.push(format!("+{new_text}"));
            }
            RowKind::Hunk | RowKind::Skip => {}
        }
    }
    let where_text = if new_first > 0 {
        if new_first == new_last {
            format!("line {new_first}")
        } else {
            format!("lines {new_first}\u{2013}{new_last}")
        }
    } else if old_first > 0 {
        if old_first == old_last {
            format!("old line {old_first}")
        } else {
            format!("old lines {old_first}\u{2013}{old_last}")
        }
    } else {
        String::new()
    };
    let mut out = if where_text.is_empty() {
        format!("`{path}`:\n")
    } else {
        format!("`{path}` {where_text}:\n")
    };
    let as_diff = removed;
    let body = if as_diff { &diff_lines } else { &new_lines };
    // A fence longer than any run of backticks in the lines.
    let mut ticks = 3;
    for l in body {
        let mut run = 0;
        for c in l.chars() {
            run = if c == '`' { run + 1 } else { 0 };
            ticks = ticks.max(run + 1);
        }
    }
    let fence = "`".repeat(ticks);
    out.push_str(&fence);
    out.push_str(&if as_diff {
        "diff".to_string()
    } else {
        language_of(path)
    });
    out.push('\n');
    out.push_str(&body.join("\n"));
    out.push('\n');
    out.push_str(&fence);
    out.push('\n');
    let note = comment.trim();
    if !note.is_empty() {
        out.push_str(note);
        out.push('\n');
    }
    out
}
