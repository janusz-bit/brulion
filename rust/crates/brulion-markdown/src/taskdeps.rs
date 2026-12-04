//! Obsidian Tasks dependencies (`taskdeps.h`, docs/SYNTAX.md §5 "Dependencies"): a task's id
//! `🆔 abc123` and the ids it waits for `⛔ abc123,def456`, and the subtask progress of a parent
//! task ("3/5").
//!
//! The edits are "content in → content out" on a whole file and the task at `line` (any line of
//! it); only the task's first line changes, written in Obsidian Tasks' order (description, 🆔, ⛔,
//! priority, 🔁, dates…): a new 🆔 goes before the first metadata token of the line (at its end
//! when it has none, before a trailing block id), a new ⛔ right after the 🆔.

use brulion_text::{join_lines, split_lines};
use brulion_util::strings::random_text;
use jiff::tz::TimeZone;

use crate::lines::{is_space_or_tab, is_task_id_char, mask_inline_code};
use crate::parse::{block_at_line, parse_note};
use crate::tokens::{DEPENDS_ON, TASK_ID, Token, TokenKind, block_id_at_end, find_tokens};
use crate::types::{BlockKind, ParsedNote, TaskStatus, VaultConfig};

/// Tokens that Obsidian Tasks writes after the description (Brulion's reminders too): a new 🆔
/// or ⛔ goes before the first of them.
fn is_layout_token(kind: TokenKind) -> bool {
    !matches!(kind, TokenKind::LogseqPriority | TokenKind::Planning)
}

/// The task's first line in the file's lines, `None` when `line` holds no task.
fn task_first_line(content: &str, line: usize) -> Option<usize> {
    let note = parse_note("", content, &VaultConfig::default(), &TimeZone::UTC);
    let b = block_at_line(&note, line)?;
    let block = &note.blocks[b];
    (block.kind == BlockKind::ListItem && block.task.is_some()).then_some(block.line)
}

/// Rewrite the task's first line with `edit` (line in, line out).
fn edit_first_line(content: &str, line: usize, edit: impl FnOnce(&str) -> String) -> String {
    let Some(first) = task_first_line(content, line) else {
        return content.to_string();
    };
    let mut lines = split_lines(content);
    let Some(l) = lines.get_mut(first) else {
        return content.to_string();
    };
    let before = l.text;
    let after = edit(before);
    if after == before {
        return content.to_string();
    }
    l.text = &after;
    join_lines(&lines)
}

/// `line` with `token` inserted (`tokens` found in its masked text): before the first layout
/// token other than `skip` ("🆔 x " inserted there), else at the end before a block id and
/// trailing blanks (" 🆔 x" there).
fn insert_token(line: &str, tokens: &[Token], skip: TokenKind, token: &str) -> String {
    if let Some(t) = tokens
        .iter()
        .find(|t| is_layout_token(t.kind) && t.kind != skip)
    {
        return format!("{}{} {}", &line[..t.from], token, &line[t.from..]);
    }
    let mut at = block_id_at_end(line).map_or(line.len(), |id| id.from);
    let b = line.as_bytes();
    while at > 0 && is_space_or_tab(b[at - 1]) {
        at -= 1;
    }
    format!("{} {}{}", &line[..at], token, &line[at..])
}

/// `line` without `[from, to)` and the blanks before it (one adjacent space).
fn remove_range(line: &str, from: usize, mut to: usize) -> String {
    let b = line.as_bytes();
    let mut f = from;
    while f > 0 && is_space_or_tab(b[f - 1]) {
        f -= 1;
    }
    if f == 0 {
        // At the start: the blanks after it go instead.
        f = from;
        while to < b.len() && is_space_or_tab(b[to]) {
            to += 1;
        }
    }
    format!("{}{}", &line[..f], &line[to..])
}

fn ids_of(value: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in value.split(',') {
        let part = part.trim();
        if !part.is_empty() && !out.iter().any(|o| o == part) {
            out.push(part.to_string());
        }
    }
    out
}

fn line_tokens(line: &str) -> Vec<Token> {
    find_tokens(&mask_inline_code(line))
}

/// An Obsidian Tasks id: one or more of `[A-Za-z0-9_-]`.
pub fn is_valid_task_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(is_task_id_char)
}

/// A new id, 6 characters `[a-z0-9]` as Obsidian Tasks makes them, not one `is_taken` refuses
/// (longer ids when the short ones run out: one more character every 100 attempts).
pub fn generate_task_id(mut is_taken: impl FnMut(&str) -> bool) -> String {
    const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyz0123456789";
    let mut attempt = 0;
    loop {
        let id = random_text(ALPHABET, 6 + attempt / 100);
        if !is_taken(&id) {
            return id;
        }
        attempt += 1;
    }
}

/// The task at `line` gets id `id` (an existing 🆔 is replaced; "" removes it). Not a task, an
/// invalid id or the same id: unchanged.
pub fn set_task_id(content: &str, line: usize, id: &str) -> String {
    if !id.is_empty() && !is_valid_task_id(id) {
        return content.to_string();
    }
    edit_first_line(content, line, |text| {
        let tokens = line_tokens(text);
        if let Some(t) = tokens.iter().find(|t| t.kind == TokenKind::TaskId) {
            if id.is_empty() {
                return remove_range(text, t.from, t.to);
            }
            if let (Some(vf), Some(vt)) = (t.value_from, t.value_to) {
                return format!("{}{}{}", &text[..vf], id, &text[vt..]);
            }
            return text.to_string();
        }
        if id.is_empty() {
            return text.to_string();
        }
        insert_token(text, &tokens, TokenKind::TaskId, &format!("{TASK_ID} {id}"))
    })
}

/// The task at `line` waits for `id` too: ",id" added to its ⛔ token, else ` ⛔ id` written after
/// its 🆔 (where a 🆔 would go when it has none). Already listed, not a task or an invalid id:
/// unchanged.
pub fn add_task_dependency(content: &str, line: usize, id: &str) -> String {
    if !is_valid_task_id(id) {
        return content.to_string();
    }
    edit_first_line(content, line, |text| {
        let tokens = line_tokens(text);
        let mut deps: Option<&Token> = None;
        let mut own: Option<&Token> = None;
        for t in &tokens {
            if t.kind == TokenKind::DependsOn {
                if ids_of(&t.value).iter().any(|i| i == id) {
                    return text.to_string();
                }
                deps = deps.or(Some(t));
            } else if t.kind == TokenKind::TaskId && own.is_none() {
                own = Some(t);
            }
        }
        if let Some(d) = deps
            && let Some(vt) = d.value_to
        {
            return format!("{},{}{}", &text[..vt], id, &text[vt..]);
        }
        let token = format!("{DEPENDS_ON} {id}");
        if let Some(o) = own {
            return format!("{} {}{}", &text[..o.to], token, &text[o.to..]);
        }
        insert_token(text, &tokens, TokenKind::DependsOn, &token)
    })
}

/// `id` taken out of the task's ⛔ tokens; a token left without ids goes (with one adjacent
/// space). Not listed: unchanged.
pub fn remove_task_dependency(content: &str, line: usize, id: &str) -> String {
    edit_first_line(content, line, |text| {
        let tokens = line_tokens(text);
        let mut out = text.to_string();
        // Back to front: earlier offsets stay valid.
        for t in tokens.iter().rev() {
            if t.kind != TokenKind::DependsOn {
                continue;
            }
            let mut ids = ids_of(&t.value);
            let before = ids.len();
            ids.retain(|i| i != id);
            if ids.len() == before {
                continue;
            }
            if ids.is_empty() {
                out = remove_range(&out, t.from, t.to);
            } else if let (Some(vf), Some(vt)) = (t.value_from, t.value_to) {
                out = format!("{}{}{}", &out[..vf], ids.join(","), &out[vt..]);
            }
        }
        out
    })
}

/// Subtask progress of a task block (SYNTAX §5 "Subtasks"): the tasks among its descendants (at
/// any depth); `done` counts the done ones, `total` all but the cancelled ones (a cancelled
/// subtask is neither done nor waiting). `total` 0: nothing to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SubtaskProgress {
    pub done: usize,
    pub total: usize,
}

/// [`SubtaskProgress`] of block `block_index` of `note` (out of range: zero).
pub fn subtask_progress(note: &ParsedNote, block_index: usize) -> SubtaskProgress {
    let mut out = SubtaskProgress::default();
    let Some(block) = note.blocks.get(block_index) else {
        return out;
    };
    let mut stack = block.children.clone();
    while let Some(i) = stack.pop() {
        let Some(b) = note.blocks.get(i) else {
            continue;
        };
        if let Some(task) = &b.task {
            if task.status == TaskStatus::Done {
                out.done += 1;
            }
            if task.status != TaskStatus::Cancelled {
                out.total += 1;
            }
        }
        stack.extend_from_slice(&b.children);
    }
    out
}
