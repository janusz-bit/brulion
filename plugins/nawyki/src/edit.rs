//! Pure Markdown content-in -> content-out editors for habit definitions (block habits,
//! leading page-property habits, YAML frontmatter habits, and section insertion).
//! Every untouched line, line ending (`\r\n`, `\n`, `\r`, no-final-EOL), and UTF-8 BOM
//! is preserved byte-for-byte.

use std::borrow::Cow;

use crate::i18n::simplify;
use crate::syntax::strip_trailing_block_id;

/// Canonical 16-hex-digit FNV-1a 64 hash matching `brulion_text::fnv1a64_hex`.
pub fn fnv1a64_hex(data: &[u8]) -> String {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for &byte in data {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:016x}")
}

/// Canonical habit ID (`hab-<16 hex>`), matching `brulion-app-shell/src/study.rs::habit_id`.
pub fn habit_id(identity_key: &str) -> String {
    format!("hab-{}", fnv1a64_hex(identity_key.as_bytes()))
}

/// Whether `path` points to a whole-note encrypted file (`.mdenc` or `.encrypted`).
pub fn is_encrypted_path(path: &str) -> bool {
    let trimmed = path.trim();
    [".mdenc", ".encrypted"].iter().any(|ext| {
        trimmed.len() >= ext.len()
            && trimmed.is_char_boundary(trimmed.len() - ext.len())
            && trimmed[trimmed.len() - ext.len()..].eq_ignore_ascii_case(ext)
    })
}

/// Formats a positive finite numeric goal cleanly without spurious trailing `.0`.
pub fn format_goal_number(v: f64) -> String {
    if !v.is_finite() {
        return String::new();
    }
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0');
    let s = s.trim_end_matches('.');
    s.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    LineOutOfRange,
    NotEditableDefinition,
    UnsupportedFrontmatter,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum PropPatch<T> {
    #[default]
    Keep,
    Set(T),
    Clear,
}

#[derive(Debug, Default, Clone)]
pub struct HabitEditPatch {
    pub new_write_name: Option<String>,
    pub schedule: Option<String>,
    pub start: PropPatch<String>,
    pub goal: PropPatch<String>,
    pub unit: PropPatch<String>,
    pub icon: PropPatch<String>,
    pub paused: PropPatch<bool>,
    pub archived: PropPatch<bool>,
}

#[derive(Debug, Clone)]
struct RawLine<'a> {
    text: Cow<'a, str>,
    eol: &'a str,
}

fn split_preserving_eol(content: &str) -> Vec<RawLine<'_>> {
    let mut out = Vec::new();
    let b = content.as_bytes();
    let n = b.len();
    let mut start = 0;
    let mut i = 0;
    while i < n {
        if b[i] == b'\r' {
            let eol_start = i;
            i += 1;
            if i < n && b[i] == b'\n' {
                i += 1;
            }
            out.push(RawLine {
                text: Cow::Borrowed(&content[start..eol_start]),
                eol: &content[eol_start..i],
            });
            start = i;
        } else if b[i] == b'\n' {
            out.push(RawLine {
                text: Cow::Borrowed(&content[start..i]),
                eol: &content[i..i + 1],
            });
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < n {
        out.push(RawLine {
            text: Cow::Borrowed(&content[start..n]),
            eol: "",
        });
    }
    out
}

fn join_preserving_eol(lines: &[RawLine<'_>]) -> String {
    let total: usize = lines.iter().map(|l| l.text.len() + l.eol.len()).sum();
    let mut out = String::with_capacity(total);
    for l in lines {
        out.push_str(&l.text);
        out.push_str(l.eol);
    }
    out
}

fn preferred_eol<'a>(lines: &[RawLine<'a>]) -> &'a str {
    lines
        .iter()
        .map(|l| l.eol)
        .find(|e| !e.is_empty())
        .unwrap_or("\n")
}

fn leading_indent_cols(s: &str) -> (usize, usize) {
    let mut col = 0;
    let mut bytes = 0;
    for &c in s.as_bytes() {
        match c {
            b' ' => col += 1,
            b'\t' => col += 4 - (col % 4),
            _ => break,
        }
        bytes += 1;
    }
    (col, bytes)
}

/// Returns `(indent_slice, list_marker_and_ws_end_byte)` if `line` starts a Markdown list item.
fn parse_list_prefix(line: &str) -> Option<(&str, usize)> {
    let (_, indent_bytes) = leading_indent_cols(line);
    let rest = &line[indent_bytes..];
    let after_marker = if let Some(after) = rest.strip_prefix(['-', '*', '+']) {
        if !after.starts_with([' ', '\t']) {
            return None;
        }
        after
    } else {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if !(1..=9).contains(&digits) {
            return None;
        }
        let after_digits = &rest[digits..];
        let after_punct = after_digits
            .strip_prefix('.')
            .or_else(|| after_digits.strip_prefix(')'))?;
        if !after_punct.starts_with([' ', '\t']) {
            return None;
        }
        after_punct
    };
    let ws = after_marker
        .bytes()
        .take_while(|&c| c == b' ' || c == b'\t')
        .count();
    let end = line.len() - after_marker.len() + ws;
    Some((&line[..indent_bytes], end))
}

/// Parses optional task checkbox or Logseq task keyword after a list marker.
fn parse_task_prefix_len(after_list: &str) -> usize {
    if let Some(after_open) = after_list.strip_prefix('[')
        && let Some(ch) = after_open.chars().next()
        && ch != ']'
        && ch.len_utf16() == 1
        && let Some(after_close) = after_open[ch.len_utf8()..].strip_prefix(']')
        && (after_close.is_empty() || after_close.starts_with([' ', '\t']))
    {
        let ws = after_close
            .bytes()
            .take_while(|&c| c == b' ' || c == b'\t')
            .count();
        return after_list.len() - after_close.len() + ws;
    }
    const KEYWORDS: [&str; 10] = [
        "IN-PROGRESS",
        "CANCELLED",
        "CANCELED",
        "WAITING",
        "LATER",
        "DOING",
        "TODO",
        "DONE",
        "WAIT",
        "NOW",
    ];
    for kw in KEYWORDS {
        if let Some(after) = after_list.strip_prefix(kw)
            && (after.is_empty() || after.starts_with([' ', '\t']))
        {
            let ws = after
                .bytes()
                .take_while(|&c| c == b' ' || c == b'\t')
                .count();
            return kw.len() + ws;
        }
    }
    0
}

/// Parses an ATX heading line into `(level, heading_text_trimmed)`.
fn parse_atx_heading(line: &str) -> Option<(usize, &str)> {
    let s = line.strip_prefix('\u{FEFF}').unwrap_or(line);
    let (col, off) = leading_indent_cols(s);
    if col > 3 {
        return None;
    }
    let rest = &s[off..];
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let after = &rest[hashes..];
    if !after.is_empty() && !after.starts_with([' ', '\t']) {
        return None;
    }
    let mut title = after.trim();
    let without_end = title.trim_end_matches('#');
    if without_end.len() < title.len()
        && (without_end.is_empty() || without_end.ends_with([' ', '\t']))
    {
        title = without_end.trim_end();
    }
    Some((hashes, title))
}

#[derive(Debug, Clone)]
struct BlockPropLine {
    line: usize,
    indent: String,
    key: String,
    key_lower: String,
    /// Trailing ` ^id` if present at the end of this property line.
    block_id: Option<String>,
}

/// Matches a Logseq/Brulion block property line (`<indent><key>:: <value>`).
fn match_block_prop(line_idx: usize, raw: &str) -> Option<BlockPropLine> {
    let s = if line_idx == 0 {
        raw.strip_prefix('\u{FEFF}').unwrap_or(raw)
    } else {
        raw
    };
    let (_, indent_bytes) = leading_indent_cols(s);
    let rest = &s[indent_bytes..];
    let sep = rest.find("::")?;
    let key = rest[..sep].trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
    {
        return None;
    }
    let after_sep = &rest[sep + 2..];
    if !after_sep.is_empty() && !after_sep.starts_with([' ', '\t']) {
        return None;
    }
    let block_id = extract_trailing_block_id(s);
    Some(BlockPropLine {
        line: line_idx,
        indent: s[..indent_bytes].to_string(),
        key: key.to_string(),
        key_lower: key.to_ascii_lowercase(),
        block_id,
    })
}

/// Extracts trailing block ID (without leading space/caret, e.g. `"abc-123"`) from `line`.
fn extract_trailing_block_id(line: &str) -> Option<String> {
    let without = strip_trailing_block_id(line);
    if without.len() == line.len() {
        return None;
    }
    let tail = line[without.len()..].trim();
    tail.strip_prefix('^').map(str::to_string)
}

fn is_habit_meta_prop_key(lower: &str) -> bool {
    matches!(
        lower,
        "habit"
            | "nawyk"
            | "start"
            | "od"
            | "goal"
            | "target"
            | "unit"
            | "icon"
            | "paused"
            | "archived"
    )
}

fn is_fence_open_line(line: &str) -> Option<(u8, usize)> {
    let (col, off) = leading_indent_cols(line);
    if col > 3 {
        return None;
    }
    let b = line.as_bytes();
    let ch = *b.get(off)?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = b[off..].iter().take_while(|&&c| c == ch).count();
    if len < 3 {
        return None;
    }
    if ch == b'`' && line[off + len..].contains('`') {
        return None;
    }
    Some((ch, len))
}

fn is_fence_close_line(line: &str, ch: u8, min_len: usize) -> bool {
    let (_, off) = leading_indent_cols(line);
    let b = line.as_bytes();
    if b.get(off) != Some(&ch) {
        return false;
    }
    let len = b[off..].iter().take_while(|&&c| c == ch).count();
    len >= min_len && line[off + len..].bytes().all(|c| c == b' ' || c == b'\t')
}

/// Finds a closed YAML frontmatter block (`---` ... `---` / `...`) at the top of `lines`.
/// Returns `Some(end_line)` (0-based index of the closing delimiter line).
fn find_frontmatter_end(lines: &[RawLine<'_>]) -> Option<usize> {
    let first = lines.first()?.text.as_ref();
    let first = first.strip_prefix('\u{FEFF}').unwrap_or(first);
    if first.trim_end_matches([' ', '\t']) != "---" {
        return None;
    }
    for (i, line) in lines.iter().enumerate().skip(1) {
        let t = line.text.trim_end_matches([' ', '\t']);
        if t == "---" || t == "..." {
            return Some(i);
        }
    }
    None
}

struct BlockSpan {
    /// Last 0-based line belonging to this block's own lines (headline + own properties/continuations).
    own_end_line: usize,
    /// Property lines within `(headline + 1)..=own_end_line`.
    props: Vec<BlockPropLine>,
    /// True if there are nested child list items / headings / fences under this block.
    has_children: bool,
    /// True if there are non-property continuation lines or non-habit properties in own lines.
    has_other_own_content: bool,
    /// Indentation to use when inserting new properties into this block.
    prop_indent: String,
}

fn inspect_block_habit(lines: &[RawLine<'_>], line: usize) -> Result<BlockSpan, EditError> {
    if line >= lines.len() {
        return Err(EditError::LineOutOfRange);
    }
    let first_raw = lines[line].text.as_ref();
    let first = if line == 0 {
        first_raw.strip_prefix('\u{FEFF}').unwrap_or(first_raw)
    } else {
        first_raw
    };
    let (base_col, base_indent_bytes) = leading_indent_cols(first);
    let list_info = parse_list_prefix(first);

    let default_prop_indent = if let Some((indent, _)) = list_info {
        format!("{indent}  ")
    } else {
        first[..base_indent_bytes].to_string()
    };

    let mut own_end_line = line;
    let mut props = Vec::new();
    let mut has_children = false;
    let mut has_other_own_content = false;

    for (i, raw) in lines.iter().enumerate().skip(line + 1) {
        let text = raw.text.as_ref();
        if text.trim().is_empty() {
            break;
        }
        let (col, _) = leading_indent_cols(text);
        if list_info.is_some() {
            if col <= base_col {
                break;
            }
            if parse_list_prefix(text).is_some()
                || parse_atx_heading(text).is_some()
                || is_fence_open_line(text).is_some()
            {
                has_children = true;
                break;
            }
        } else if parse_list_prefix(text).is_some()
            || parse_atx_heading(text).is_some()
            || is_fence_open_line(text).is_some()
        {
            break;
        }

        own_end_line = i;
        if let Some(p) = match_block_prop(i, text) {
            if !is_habit_meta_prop_key(&p.key_lower) {
                has_other_own_content = true;
            }
            props.push(p);
        } else {
            has_other_own_content = true;
        }
    }

    let prop_indent = props
        .first()
        .map(|p| p.indent.clone())
        .unwrap_or(default_prop_indent);

    Ok(BlockSpan {
        own_end_line,
        props,
        has_children,
        has_other_own_content,
        prop_indent,
    })
}

/// Replaces the text portion of a block's headline while preserving BOM, indentation, list marker,
/// task status, ATX heading prefix, trailing `^block-id`, and trailing inline comment.
fn rewrite_headline(raw: &str, is_line_zero: bool, new_write_name: &str) -> String {
    let (bom, s) = if is_line_zero && let Some(rest) = raw.strip_prefix('\u{FEFF}') {
        ("\u{FEFF}", rest)
    } else {
        ("", raw)
    };
    let prefix_end = if let Some((_, list_end)) = parse_list_prefix(s) {
        list_end + parse_task_prefix_len(&s[list_end..])
    } else {
        let (col, off) = leading_indent_cols(s);
        let rest = &s[off..];
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        if col <= 3
            && (1..=6).contains(&hashes)
            && matches!(rest.as_bytes().get(hashes), Some(b' ' | b'\t'))
        {
            let after = &rest[hashes..];
            let ws = after
                .bytes()
                .take_while(|&c| c == b' ' || c == b'\t')
                .count();
            off + hashes + ws
        } else {
            off
        }
    };
    let prefix = &s[..prefix_end];
    let old_body = &s[prefix_end..];

    // Preserve trailing block ID if the new name doesn't supply one.
    let block_id_suffix = if extract_trailing_block_id(new_write_name).is_none() {
        extract_trailing_block_id(old_body)
            .map(|id| format!(" ^{id}"))
            .unwrap_or_default()
    } else {
        String::new()
    };

    format!("{bom}{prefix}{new_write_name}{block_id_suffix}")
}

/// Rewrites a block habit definition in place (headline and/or properties), preserving all
/// surrounding lines, frontmatter, comments, block IDs, and line endings byte-for-byte.
pub fn update_block_habit_in_text(
    content: &str,
    line: usize,
    patch: &HabitEditPatch,
) -> Result<String, EditError> {
    let mut lines = split_preserving_eol(content);
    let span = inspect_block_habit(&lines, line)?;
    let eol = preferred_eol(&lines);

    // Ensure the block actually has a defining `habit::` or `nawyk::` property (if schedule is
    // changed or we need the defining line).
    let defining_idx = span
        .props
        .iter()
        .rposition(|p| p.key_lower == "habit")
        .or_else(|| span.props.iter().rposition(|p| p.key_lower == "nawyk"));

    if let Some(new_name) = patch.new_write_name.as_deref() {
        let rewritten = rewrite_headline(lines[line].text.as_ref(), line == 0, new_name);
        lines[line].text = Cow::Owned(rewritten);
    }

    // Track lines to remove, lines to update, and lines to append at `span.own_end_line`.
    let mut to_remove: Vec<usize> = Vec::new();
    let mut orphaned_block_ids: Vec<String> = Vec::new();
    let mut to_append: Vec<String> = Vec::new();

    if let Some(new_sched) = patch.schedule.as_deref() {
        if let Some(prop_pos) = defining_idx {
            let p = &span.props[prop_pos];
            let id_tail = p
                .block_id
                .as_deref()
                .map(|id| format!(" ^{id}"))
                .unwrap_or_default();
            lines[p.line].text =
                Cow::Owned(format!("{}{}:: {new_sched}{id_tail}", p.indent, p.key));
        } else {
            return Err(EditError::NotEditableDefinition);
        }
    }

    let apply_prop = |keys: &[&str],
                      default_key: &str,
                      prop_patch: &PropPatch<String>,
                      lines: &mut [RawLine<'_>],
                      to_remove: &mut Vec<usize>,
                      orphaned_block_ids: &mut Vec<String>,
                      to_append: &mut Vec<String>| {
        let matching: Vec<&BlockPropLine> = span
            .props
            .iter()
            .filter(|p| keys.contains(&p.key_lower.as_str()))
            .collect();
        match prop_patch {
            PropPatch::Keep => {}
            PropPatch::Clear => {
                for p in matching {
                    to_remove.push(p.line);
                    if let Some(id) = &p.block_id {
                        orphaned_block_ids.push(id.clone());
                    }
                }
            }
            PropPatch::Set(val) => {
                if let Some(first) = matching.first() {
                    let id_tail = first
                        .block_id
                        .as_deref()
                        .map(|id| format!(" ^{id}"))
                        .unwrap_or_default();
                    lines[first.line].text =
                        Cow::Owned(format!("{}{}:: {val}{id_tail}", first.indent, first.key));
                    for extra in matching.iter().skip(1) {
                        to_remove.push(extra.line);
                        if let Some(id) = &extra.block_id {
                            orphaned_block_ids.push(id.clone());
                        }
                    }
                } else {
                    to_append.push(format!("{}{default_key}:: {val}", span.prop_indent));
                }
            }
        }
    };

    apply_prop(
        &["start", "od"],
        "start",
        &patch.start,
        &mut lines,
        &mut to_remove,
        &mut orphaned_block_ids,
        &mut to_append,
    );
    apply_prop(
        &["goal", "target"],
        "goal",
        &patch.goal,
        &mut lines,
        &mut to_remove,
        &mut orphaned_block_ids,
        &mut to_append,
    );
    apply_prop(
        &["unit"],
        "unit",
        &patch.unit,
        &mut lines,
        &mut to_remove,
        &mut orphaned_block_ids,
        &mut to_append,
    );
    apply_prop(
        &["icon"],
        "icon",
        &patch.icon,
        &mut lines,
        &mut to_remove,
        &mut orphaned_block_ids,
        &mut to_append,
    );

    let paused_str = match patch.paused {
        PropPatch::Keep => PropPatch::Keep,
        PropPatch::Set(true) => PropPatch::Set("true".to_string()),
        PropPatch::Set(false) | PropPatch::Clear => PropPatch::Clear,
    };
    apply_prop(
        &["paused"],
        "paused",
        &paused_str,
        &mut lines,
        &mut to_remove,
        &mut orphaned_block_ids,
        &mut to_append,
    );

    let archived_str = match patch.archived {
        PropPatch::Keep => PropPatch::Keep,
        PropPatch::Set(true) => PropPatch::Set("true".to_string()),
        PropPatch::Set(false) | PropPatch::Clear => PropPatch::Clear,
    };
    apply_prop(
        &["archived"],
        "archived",
        &archived_str,
        &mut lines,
        &mut to_remove,
        &mut orphaned_block_ids,
        &mut to_append,
    );

    // Apply removals and insertions cleanly, preserving EOLs and moving orphaned block IDs.
    to_remove.sort_unstable();
    to_remove.dedup();
    let had_trailing_eol = lines.last().is_none_or(|l| !l.eol.is_empty());

    let mut out: Vec<RawLine<'_>> = Vec::with_capacity(lines.len() + to_append.len());
    let mut last_own_out_idx = line;

    for (idx, raw) in lines.into_iter().enumerate() {
        if to_remove.binary_search(&idx).is_ok() {
            if idx == span.own_end_line && !to_append.is_empty() {
                for added in to_append.drain(..) {
                    last_own_out_idx = out.len();
                    out.push(RawLine {
                        text: Cow::Owned(added),
                        eol,
                    });
                }
            }
            continue;
        }
        if idx <= span.own_end_line {
            last_own_out_idx = out.len();
        }
        out.push(raw);
        if idx == span.own_end_line && !to_append.is_empty() {
            if let Some(prev) = out.last_mut()
                && prev.eol.is_empty()
            {
                prev.eol = eol;
            }
            for added in to_append.drain(..) {
                last_own_out_idx = out.len();
                out.push(RawLine {
                    text: Cow::Owned(added),
                    eol,
                });
            }
        }
    }

    // Move any orphaned block id from a removed property line to the block's last remaining own line.
    if let Some(id) = orphaned_block_ids.into_iter().last()
        && let Some(target) = out.get_mut(last_own_out_idx)
        && extract_trailing_block_id(target.text.as_ref()).is_none()
    {
        target.text = Cow::Owned(format!("{} ^{id}", target.text.trim_end()));
    }

    if !had_trailing_eol && let Some(last) = out.last_mut() {
        last.eol = "";
    }

    Ok(join_preserving_eol(&out))
}

/// Deletes a block habit definition cleanly:
/// - When the block has no nested child sub-blocks and no non-habit own content, removes the whole
///   block (headline + its habit property lines).
/// - When the block owns nested child sub-blocks (e.g. a sub-list) or non-habit content, removes
///   only its habit property lines (`habit::`, `nawyk::`, `paused::`, `archived::`) so no child
///   content is ever lost or corrupted.
pub fn delete_block_habit_in_text(content: &str, line: usize) -> Result<String, EditError> {
    let lines = split_preserving_eol(content);
    let span = inspect_block_habit(&lines, line)?;
    let had_trailing_eol = lines.last().is_none_or(|l| !l.eol.is_empty());
    let had_bom = lines
        .first()
        .is_some_and(|l| l.text.starts_with('\u{FEFF}'));

    let mut to_remove: Vec<usize> = Vec::new();
    let mut orphaned_block_ids: Vec<String> = Vec::new();

    if !span.has_children && !span.has_other_own_content {
        for i in line..=span.own_end_line {
            to_remove.push(i);
        }
    } else {
        for p in &span.props {
            if matches!(
                p.key_lower.as_str(),
                "habit" | "nawyk" | "paused" | "archived"
            ) {
                to_remove.push(p.line);
                if let Some(id) = &p.block_id {
                    orphaned_block_ids.push(id.clone());
                }
            }
        }
        if to_remove.is_empty() {
            return Err(EditError::NotEditableDefinition);
        }
    }

    to_remove.sort_unstable();
    to_remove.dedup();
    let removed_last = to_remove.last().copied() == Some(lines.len() - 1);

    let mut out: Vec<RawLine<'_>> = Vec::with_capacity(lines.len());
    let mut last_own_out_idx: Option<usize> = None;
    for (idx, raw) in lines.into_iter().enumerate() {
        if to_remove.binary_search(&idx).is_ok() {
            continue;
        }
        if idx >= line && idx <= span.own_end_line {
            last_own_out_idx = Some(out.len());
        }
        out.push(raw);
    }

    if let Some(id) = orphaned_block_ids.into_iter().last()
        && let Some(target_idx) = last_own_out_idx
        && let Some(target) = out.get_mut(target_idx)
        && extract_trailing_block_id(target.text.as_ref()).is_none()
    {
        target.text = Cow::Owned(format!("{} ^{id}", target.text.trim_end()));
    }

    if had_bom
        && to_remove.first() == Some(&0)
        && let Some(first) = out.first_mut()
        && !first.text.starts_with('\u{FEFF}')
    {
        first.text = Cow::Owned(format!("\u{FEFF}{}", first.text));
    }

    if !had_trailing_eol
        && removed_last
        && let Some(last) = out.last_mut()
    {
        last.eol = "";
    }

    Ok(join_preserving_eol(&out))
}

/// Splits a top-level YAML key line (`key: value`) into `(key, value_start_offset)`.
fn split_yaml_key_line(line: &str) -> Option<(&str, usize)> {
    if line.starts_with([' ', '\t', '#']) {
        return None;
    }
    let colon = line.find(':')?;
    let key = line[..colon].trim();
    if key.is_empty() || key.contains([' ', '\t', '"', '\'']) {
        return None;
    }
    let after = &line[colon + 1..];
    if !after.is_empty() && !after.starts_with([' ', '\t']) {
        return None;
    }
    let ws = after
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    Some((key, colon + 1 + ws))
}

/// Returns true if a YAML value slice contains an unquoted `#` comment.
fn yaml_has_inline_comment(value: &str) -> bool {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut prev_space = true;
    for ch in value.chars() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' if prev_space => return true,
                _ => {}
            }
        }
        prev_space = ch == ' ' || ch == '\t';
    }
    false
}

/// Updates a YAML frontmatter key in place, preserving quotes and rejecting comments, anchors,
/// aliases, tags, multi-line/list values, or duplicate keys (per `docs/SYNTAX.md` lines 1399-1402).
fn rewrite_yaml_scalar_line(
    line: &str,
    new_val: &str,
    require_non_empty: bool,
) -> Result<String, EditError> {
    let (_, rest) = split_yaml_key_line(line).ok_or(EditError::UnsupportedFrontmatter)?;
    let tail = &line[rest..];
    if yaml_has_inline_comment(tail) {
        return Err(EditError::UnsupportedFrontmatter);
    }
    let trimmed_end = line.trim_end().len();
    let value = &line[rest..trimmed_end];
    if value.starts_with(['&', '*', '!', '|', '>', '[', '{']) {
        return Err(EditError::UnsupportedFrontmatter);
    }
    if require_non_empty && value.is_empty() {
        return Err(EditError::UnsupportedFrontmatter);
    }
    let quote = ['"', '\'']
        .into_iter()
        .find(|&q| value.len() >= 2 && value.starts_with(q) && value.ends_with(q))
        .map_or("", |q| if q == '"' { "\"" } else { "'" });
    let prefix = if rest > 0 && line.as_bytes()[rest - 1] == b':' {
        format!("{} ", &line[..rest])
    } else {
        line[..rest].to_string()
    };
    Ok(format!(
        "{prefix}{quote}{new_val}{quote}{}",
        &line[trimmed_end..]
    ))
}

/// Checks if a YAML frontmatter line at `idx` has indented continuation lines (list or multi-line).
fn yaml_key_has_multiline_tail(lines: &[RawLine<'_>], idx: usize, fm_end: usize) -> bool {
    lines
        .get(idx + 1)
        .filter(|_| idx + 1 < fm_end)
        .is_some_and(|next| {
            let t = next.text.as_ref();
            !t.trim().is_empty() && (t.starts_with([' ', '\t']) || t.trim_start().starts_with("- "))
        })
}

/// Updates a page habit (YAML frontmatter and/or leading `key:: value` lines) in place.
pub fn update_page_habit_in_text(
    content: &str,
    patch: &HabitEditPatch,
) -> Result<String, EditError> {
    let mut lines = split_preserving_eol(content);
    let eol = preferred_eol(&lines);
    let fm_end = find_frontmatter_end(&lines);

    let fm_has_habit = fm_end.is_some_and(|end| {
        (1..end).any(|i| {
            split_yaml_key_line(lines[i].text.as_ref()).is_some_and(|(k, _)| {
                k.eq_ignore_ascii_case("habit") || k.eq_ignore_ascii_case("nawyk")
            })
        })
    });

    if let Some(end) = fm_end
        && fm_has_habit
    {
        let mut to_remove: Vec<usize> = Vec::new();
        let mut to_insert_before_end: Vec<String> = Vec::new();

        let find_yaml_keys = |lines: &[RawLine<'_>], names: &[&str]| -> Vec<usize> {
            (1..end)
                .filter(|&i| {
                    split_yaml_key_line(lines[i].text.as_ref())
                        .is_some_and(|(k, _)| names.iter().any(|n| k.eq_ignore_ascii_case(n)))
                })
                .collect()
        };

        if let Some(new_sched) = patch.schedule.as_deref() {
            let mut found = find_yaml_keys(&lines, &["habit"]);
            if found.is_empty() {
                found = find_yaml_keys(&lines, &["nawyk"]);
            }
            let [at] = found[..] else {
                return Err(EditError::UnsupportedFrontmatter);
            };
            if yaml_key_has_multiline_tail(&lines, at, end) {
                return Err(EditError::UnsupportedFrontmatter);
            }
            let rewritten = rewrite_yaml_scalar_line(lines[at].text.as_ref(), new_sched, true)?;
            lines[at].text = Cow::Owned(rewritten);
        }

        let mut apply_yaml_prop = |names: &[&str],
                                   default_key: &str,
                                   prop: &PropPatch<String>|
         -> Result<(), EditError> {
            let found = find_yaml_keys(&lines, names);
            match prop {
                PropPatch::Keep => {}
                PropPatch::Clear => {
                    for &at in &found {
                        if yaml_key_has_multiline_tail(&lines, at, end) {
                            return Err(EditError::UnsupportedFrontmatter);
                        }
                        to_remove.push(at);
                    }
                }
                PropPatch::Set(val) => {
                    if found.is_empty() {
                        to_insert_before_end.push(format!("{default_key}: {val}"));
                    } else {
                        let [at] = found[..] else {
                            return Err(EditError::UnsupportedFrontmatter);
                        };
                        if yaml_key_has_multiline_tail(&lines, at, end) {
                            return Err(EditError::UnsupportedFrontmatter);
                        }
                        let rewritten =
                            rewrite_yaml_scalar_line(lines[at].text.as_ref(), val, false)?;
                        lines[at].text = Cow::Owned(rewritten);
                    }
                }
            }
            Ok(())
        };

        apply_yaml_prop(&["start", "od"], "start", &patch.start)?;
        apply_yaml_prop(&["goal", "target"], "goal", &patch.goal)?;
        apply_yaml_prop(&["unit"], "unit", &patch.unit)?;
        apply_yaml_prop(&["icon"], "icon", &patch.icon)?;
        let paused_str = match patch.paused {
            PropPatch::Keep => PropPatch::Keep,
            PropPatch::Set(true) => PropPatch::Set("true".to_string()),
            PropPatch::Set(false) | PropPatch::Clear => PropPatch::Clear,
        };
        apply_yaml_prop(&["paused"], "paused", &paused_str)?;
        let archived_str = match patch.archived {
            PropPatch::Keep => PropPatch::Keep,
            PropPatch::Set(true) => PropPatch::Set("true".to_string()),
            PropPatch::Set(false) | PropPatch::Clear => PropPatch::Clear,
        };
        apply_yaml_prop(&["archived"], "archived", &archived_str)?;

        to_remove.sort_unstable();
        to_remove.dedup();
        let mut out = Vec::with_capacity(lines.len() + to_insert_before_end.len());
        for (i, raw) in lines.into_iter().enumerate() {
            if to_remove.binary_search(&i).is_ok() {
                continue;
            }
            if i == end {
                for added in to_insert_before_end.drain(..) {
                    out.push(RawLine {
                        text: Cow::Owned(added),
                        eol,
                    });
                }
            }
            out.push(raw);
        }
        return Ok(join_preserving_eol(&out));
    }

    // Otherwise, look for leading `key:: value` page property lines (after frontmatter if any).
    let body_start = fm_end.map_or(0, |e| e + 1);
    let mut leading_end = body_start;
    let mut leading_props = Vec::new();
    for (i, raw) in lines.iter().enumerate().skip(body_start) {
        if let Some(p) = match_block_prop(i, raw.text.as_ref()) {
            leading_props.push(p);
            leading_end = i + 1;
        } else {
            break;
        }
    }
    let def_pos = leading_props
        .iter()
        .rposition(|p| p.key_lower == "habit")
        .or_else(|| leading_props.iter().rposition(|p| p.key_lower == "nawyk"));
    if def_pos.is_none() {
        return Err(EditError::NotEditableDefinition);
    }

    let mut to_remove: Vec<usize> = Vec::new();
    let mut to_append: Vec<String> = Vec::new();
    let had_trailing_eol = lines.last().is_none_or(|l| !l.eol.is_empty());

    if let Some(new_sched) = patch.schedule.as_deref()
        && let Some(pos) = def_pos
    {
        let p = &leading_props[pos];
        let bom = if p.line == 0 && lines[0].text.starts_with('\u{FEFF}') {
            "\u{FEFF}"
        } else {
            ""
        };
        lines[p.line].text = Cow::Owned(format!("{bom}{}{}:: {new_sched}", p.indent, p.key));
    }

    let apply_leading = |keys: &[&str],
                         default_key: &str,
                         prop: &PropPatch<String>,
                         lines: &mut [RawLine<'_>],
                         to_remove: &mut Vec<usize>,
                         to_append: &mut Vec<String>| {
        let matching: Vec<&BlockPropLine> = leading_props
            .iter()
            .filter(|p| keys.contains(&p.key_lower.as_str()))
            .collect();
        match prop {
            PropPatch::Keep => {}
            PropPatch::Clear => {
                for p in matching {
                    to_remove.push(p.line);
                }
            }
            PropPatch::Set(val) => {
                if let Some(first) = matching.first() {
                    let bom = if first.line == 0 && lines[0].text.starts_with('\u{FEFF}') {
                        "\u{FEFF}"
                    } else {
                        ""
                    };
                    lines[first.line].text =
                        Cow::Owned(format!("{bom}{}{}:: {val}", first.indent, first.key));
                    for extra in matching.iter().skip(1) {
                        to_remove.push(extra.line);
                    }
                } else {
                    to_append.push(format!("{default_key}:: {val}"));
                }
            }
        }
    };

    apply_leading(
        &["start", "od"],
        "start",
        &patch.start,
        &mut lines,
        &mut to_remove,
        &mut to_append,
    );
    apply_leading(
        &["goal", "target"],
        "goal",
        &patch.goal,
        &mut lines,
        &mut to_remove,
        &mut to_append,
    );
    apply_leading(
        &["unit"],
        "unit",
        &patch.unit,
        &mut lines,
        &mut to_remove,
        &mut to_append,
    );
    apply_leading(
        &["icon"],
        "icon",
        &patch.icon,
        &mut lines,
        &mut to_remove,
        &mut to_append,
    );
    let paused_str = match patch.paused {
        PropPatch::Keep => PropPatch::Keep,
        PropPatch::Set(true) => PropPatch::Set("true".to_string()),
        PropPatch::Set(false) | PropPatch::Clear => PropPatch::Clear,
    };
    apply_leading(
        &["paused"],
        "paused",
        &paused_str,
        &mut lines,
        &mut to_remove,
        &mut to_append,
    );
    let archived_str = match patch.archived {
        PropPatch::Keep => PropPatch::Keep,
        PropPatch::Set(true) => PropPatch::Set("true".to_string()),
        PropPatch::Set(false) | PropPatch::Clear => PropPatch::Clear,
    };
    apply_leading(
        &["archived"],
        "archived",
        &archived_str,
        &mut lines,
        &mut to_remove,
        &mut to_append,
    );

    to_remove.sort_unstable();
    to_remove.dedup();
    let insert_after = leading_end.saturating_sub(1);
    let mut out = Vec::with_capacity(lines.len() + to_append.len());
    for (i, raw) in lines.into_iter().enumerate() {
        if to_remove.binary_search(&i).is_ok() {
            if i == insert_after && !to_append.is_empty() {
                for added in to_append.drain(..) {
                    out.push(RawLine {
                        text: Cow::Owned(added),
                        eol,
                    });
                }
            }
            continue;
        }
        out.push(raw);
        if i == insert_after && !to_append.is_empty() {
            if let Some(prev) = out.last_mut()
                && prev.eol.is_empty()
            {
                prev.eol = eol;
            }
            for added in to_append.drain(..) {
                out.push(RawLine {
                    text: Cow::Owned(added),
                    eol,
                });
            }
        }
    }
    if !had_trailing_eol && let Some(last) = out.last_mut() {
        last.eol = "";
    }
    Ok(join_preserving_eol(&out))
}

/// Removes a page habit definition (`habit:` / `nawyk:` and `paused:` / `archived:`) from YAML
/// frontmatter and/or leading page properties, leaving all other frontmatter keys and body prose
/// intact.
pub fn delete_page_habit_in_text(content: &str) -> Result<String, EditError> {
    let lines = split_preserving_eol(content);
    let fm_end = find_frontmatter_end(&lines);
    let had_trailing_eol = lines.last().is_none_or(|l| !l.eol.is_empty());
    let had_bom = lines
        .first()
        .is_some_and(|l| l.text.starts_with('\u{FEFF}'));

    let mut to_remove: Vec<usize> = Vec::new();
    let mut found_defining = false;

    if let Some(end) = fm_end {
        for i in 1..end {
            if let Some((k, _)) = split_yaml_key_line(lines[i].text.as_ref()) {
                let is_def = k.eq_ignore_ascii_case("habit") || k.eq_ignore_ascii_case("nawyk");
                let is_status =
                    k.eq_ignore_ascii_case("paused") || k.eq_ignore_ascii_case("archived");
                if is_def || is_status {
                    if yaml_key_has_multiline_tail(&lines, i, end) {
                        return Err(EditError::UnsupportedFrontmatter);
                    }
                    if is_def {
                        found_defining = true;
                    }
                    to_remove.push(i);
                }
            }
        }
        // If every line inside the frontmatter is being removed (no remaining keys or comments),
        // remove the now-empty `---` ... `---` wrapper too.
        if found_defining {
            let remaining_inner =
                (1..end).any(|i| !to_remove.contains(&i) && !lines[i].text.trim().is_empty());
            if !remaining_inner {
                to_remove.push(0);
                for i in 1..=end {
                    to_remove.push(i);
                }
            }
        }
    }

    // Also check leading `habit::` / `nawyk::` lines right after frontmatter.
    let body_start = fm_end.map_or(0, |e| e + 1);
    for (i, raw) in lines.iter().enumerate().skip(body_start) {
        if let Some(p) = match_block_prop(i, raw.text.as_ref()) {
            let is_def = p.key_lower == "habit" || p.key_lower == "nawyk";
            let is_status = p.key_lower == "paused" || p.key_lower == "archived";
            if is_def || is_status {
                if is_def {
                    found_defining = true;
                }
                to_remove.push(i);
            }
        } else {
            break;
        }
    }

    if !found_defining {
        return Err(EditError::NotEditableDefinition);
    }

    to_remove.sort_unstable();
    to_remove.dedup();
    let removed_last = to_remove.last().copied() == Some(lines.len() - 1);

    let mut out: Vec<RawLine<'_>> = Vec::with_capacity(lines.len());
    for (i, raw) in lines.into_iter().enumerate() {
        if to_remove.binary_search(&i).is_ok() {
            continue;
        }
        out.push(raw);
    }

    if had_bom
        && to_remove.first() == Some(&0)
        && let Some(first) = out.first_mut()
        && !first.text.starts_with('\u{FEFF}')
    {
        first.text = Cow::Owned(format!("\u{FEFF}{}", first.text));
    }

    if !had_trailing_eol
        && removed_last
        && let Some(last) = out.last_mut()
    {
        last.eol = "";
    }

    Ok(join_preserving_eol(&out))
}

/// Inserts `block` (multi-line Markdown without trailing newline) at the end of the named heading
/// section `section` (ignoring code fences, frontmatter, and HTML comments). If no matching
/// heading exists, appends a new `## <section>` heading followed by `block`.
pub fn insert_habit_in_section(content: &str, section: &str, block: &str) -> String {
    let target_title = simplify(section.trim_start_matches('#').trim());
    let target_lower = target_title.to_lowercase();

    if content.is_empty() {
        return format!("## {target_title}\n{block}\n");
    }

    let mut lines = split_preserving_eol(content);
    let eol = preferred_eol(&lines);
    let fm_end = find_frontmatter_end(&lines);
    let start_idx = fm_end.map_or(0, |e| e + 1);

    let mut fence: Option<(u8, usize)> = None;
    let mut in_html_comment = false;
    let mut found: Option<(usize, usize)> = None; // (line_idx, level)
    let mut section_end: Option<usize> = None;

    for (i, raw) in lines.iter().enumerate().skip(start_idx) {
        let t = raw.text.as_ref();
        if let Some((ch, len)) = fence {
            if is_fence_close_line(t, ch, len) {
                fence = None;
            }
            continue;
        }
        if in_html_comment {
            if t.contains("-->") {
                in_html_comment = false;
            }
            continue;
        }
        if let Some(open) = is_fence_open_line(t) {
            fence = Some(open);
            continue;
        }
        let (col, off) = leading_indent_cols(t);
        if col <= 3
            && let Some(after) = t[off..].strip_prefix("<!--")
        {
            if !after.contains("-->") {
                in_html_comment = true;
            }
            continue;
        }
        if let Some((level, title)) = parse_atx_heading(t) {
            if let Some((_, found_level)) = found {
                if level <= found_level {
                    section_end = Some(i);
                    break;
                }
            } else if simplify(title).to_lowercase() == target_lower {
                found = Some((i, level));
            }
        }
    }

    let block_lines: Vec<RawLine<'_>> = block
        .lines()
        .map(|l| RawLine {
            text: Cow::Owned(l.to_string()),
            eol,
        })
        .collect();

    if let Some((heading_idx, _)) = found {
        // Insert before trailing blank lines preceding the next section heading, so section
        // spacing stays clean.
        let mut insert_at = section_end.unwrap_or(lines.len());
        while insert_at > heading_idx + 1 && lines[insert_at - 1].text.trim().is_empty() {
            insert_at -= 1;
        }
        if insert_at > 0 && lines[insert_at - 1].eol.is_empty() {
            lines[insert_at - 1].eol = eol;
        }
        for (offset, bl) in block_lines.into_iter().enumerate() {
            lines.insert(insert_at + offset, bl);
        }
        return join_preserving_eol(&lines);
    }

    // Section heading not found: append a new `## <title>` section at the end.
    if let Some(last) = lines.last_mut()
        && last.eol.is_empty()
    {
        last.eol = eol;
    }
    if lines.last().is_some_and(|l| !l.text.trim().is_empty()) {
        lines.push(RawLine {
            text: Cow::Borrowed(""),
            eol,
        });
    }
    lines.push(RawLine {
        text: Cow::Owned(format!("## {target_title}")),
        eol,
    });
    lines.extend(block_lines);
    join_preserving_eol(&lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_habit_id_matches_brulion_text_format() {
        let id = habit_id("medytacja");
        assert!(id.starts_with("hab-"));
        assert_eq!(id.len(), 20);
        assert_ne!(habit_id("leki #rano"), habit_id("leki #wieczór"));
    }

    #[test]
    fn encrypted_path_detection() {
        assert!(is_encrypted_path("Tajne.mdenc"));
        assert!(is_encrypted_path("folder/Sekret.MDENC"));
        assert!(is_encrypted_path("Old.encrypted"));
        assert!(!is_encrypted_path("Nawyki.md"));
        assert!(!is_encrypted_path("Nawyki"));
    }

    #[test]
    fn update_block_preserves_crlf_comments_block_id_and_nawyk_key() {
        let src = "---\r\ntags: [a]\r\n---\r\n<!-- c -->\r\n- Medytacja ^h1\r\n  nawyk:: codziennie\r\n  start:: 2026-10-01 ^h2\r\n- Inny\r\n  habit:: pn, śr, pt\r\n";
        let patch = HabitEditPatch {
            new_write_name: Some("Medytacja źródłowa".into()),
            schedule: Some("3 razy w tygodniu".into()),
            start: PropPatch::Clear,
            goal: PropPatch::Set("20".into()),
            unit: PropPatch::Set("min".into()),
            icon: PropPatch::Set("🧘".into()),
            paused: PropPatch::Set(true),
            archived: PropPatch::Keep,
        };
        let out = update_block_habit_in_text(src, 4, &patch).unwrap();
        assert_eq!(
            out,
            "---\r\ntags: [a]\r\n---\r\n<!-- c -->\r\n- Medytacja źródłowa ^h1\r\n  nawyk:: 3 razy w tygodniu\r\n  goal:: 20\r\n  unit:: min\r\n  icon:: 🧘\r\n  paused:: true ^h2\r\n- Inny\r\n  habit:: pn, śr, pt\r\n"
        );
    }

    #[test]
    fn delete_block_handles_nested_parent_and_child_lists() {
        let src = "- Rutyna\n  - Medytacja\n    habit:: codziennie\n  - Czytanie\n    habit:: 3 razy w tygodniu\n    - Książka\n";
        let after_med = delete_block_habit_in_text(src, 1).unwrap();
        assert_eq!(
            after_med,
            "- Rutyna\n  - Czytanie\n    habit:: 3 razy w tygodniu\n    - Książka\n"
        );
        let after_read = delete_block_habit_in_text(&after_med, 1).unwrap();
        assert_eq!(after_read, "- Rutyna\n  - Czytanie\n    - Książka\n");
    }

    #[test]
    fn page_frontmatter_update_refuses_comments_and_anchors() {
        let with_comment = "---\nhabit: codziennie # keep\n---\nBody\n";
        let patch = HabitEditPatch {
            schedule: Some("pn, śr, pt".into()),
            ..HabitEditPatch::default()
        };
        assert_eq!(
            update_page_habit_in_text(with_comment, &patch),
            Err(EditError::UnsupportedFrontmatter)
        );

        let with_anchor = "---\nhabit: &a codziennie\n---\nBody\n";
        assert_eq!(
            update_page_habit_in_text(with_anchor, &patch),
            Err(EditError::UnsupportedFrontmatter)
        );

        let quoted = "---\ntags: [x]\nhabit: \"codziennie\"\n---\nBody\n";
        let updated = update_page_habit_in_text(quoted, &patch).unwrap();
        assert_eq!(
            updated,
            "---\ntags: [x]\nhabit: \"pn, śr, pt\"\n---\nBody\n"
        );
    }

    #[test]
    fn section_insertion_respects_headings_and_code_fences() {
        let src = "# Plan\n```md\n## Poranek\n```\n## Poranek\n- Kawa\n\n## Wieczór\n- Sen\n";
        let out = insert_habit_in_section(src, "Poranek", "- Bieg\n  habit:: codziennie");
        assert_eq!(
            out,
            "# Plan\n```md\n## Poranek\n```\n## Poranek\n- Kawa\n- Bieg\n  habit:: codziennie\n\n## Wieczór\n- Sen\n"
        );
    }
}
