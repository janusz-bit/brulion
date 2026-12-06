//! Pure edits of one block line for `brulion.replaceBlock` and its relatives (`blockedit.h`:
//! content in → content out; the other lines, the line endings and the line's indentation, list
//! marker and trailing fields stay byte for byte).
//!
//! ```text
//! block_line_text("  - [x] [[Przysiad]] 100 kg 5×5 ✅ 2026-11-04") == "[[Przysiad]] 100 kg 5×5 ✅ 2026-11-04"
//! replace_block_text(content, 2, "[[Przysiad]] 100 kg 4×5", Some("x"), today)
//! ```
//!
//! `replace_block_text` keeps what the text the extension writes leaves out: Obsidian Tasks' date
//! fields (✅ ❌ ➕ 📅 ⏳ 🛫, a due, scheduled or start date with its time) wherever they stand in
//! the old text — before a tag too, not in code — and a block id ("^abc123") at its end, unless
//! the new text has its own; they go after the new text, in their order. A status (one checkbox
//! character) is set with `brulion_markdown::set_task_status` (✅ / ❌ dates, a plain line becomes
//! a task, a Logseq keyword stays a keyword).
//!
//! Lines are 0-based; positions are bytes (R5).

use std::sync::LazyLock;

use brulion_dates::Date;
use brulion_markdown::{
    LinkKind, TaskStatus, extract_inline, find_tags, set_block_property as set_property,
};
use brulion_text::Eol;

const BOM: char = '\u{FEFF}';

/// A line and its terminator, owned (the C++'s `text::Line`).
#[derive(Debug, Clone)]
struct Ln {
    text: String,
    eol: Eol,
}

fn lines_of(content: &str) -> Vec<Ln> {
    brulion_text::split_lines(content)
        .into_iter()
        .map(|l| Ln {
            text: l.text.to_string(),
            eol: l.eol,
        })
        .collect()
}

fn join(lines: &[Ln]) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&l.text);
        out.push_str(l.eol.as_str());
    }
    out
}

/// A line inserted next to line `index` ends as that line does, else as the first line that ends.
fn preferred_eol(lines: &[Ln], index: usize) -> Eol {
    if let Some(l) = lines.get(index) {
        if !l.eol.is_none() {
            return l.eol;
        }
    }
    lines
        .iter()
        .map(|l| l.eol)
        .find(|e| !e.is_none())
        .unwrap_or(Eol::Lf)
}

/// How many lines are a note's: a note ending with a line break has a last empty line, no block's.
fn line_count(lines: &[Ln]) -> usize {
    lines.len()
        - usize::from(
            lines.len() > 1
                && lines
                    .last()
                    .is_some_and(|l| l.text.is_empty() && l.eol.is_none()),
        )
}

// indentation, a list marker, then a checkbox or a Logseq keyword (each with the spaces after it)
static LINE_PATTERN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"^([ \t]*(?:[-*+]|[0-9]{1,9}[.)])[ \t]+)(?:(\[(.)\][ \t]+)|((?:TODO|LATER|DOING|NOW|IN-PROGRESS|DONE|CANCELED|CANCELLED|WAITING|WAIT)[ \t]+))?",
    )
    .expect("the line pattern is valid")
});

// An Obsidian Tasks date field — a due, scheduled or start date with an optional time — and the
// spaces before it
static DATE_PATTERN: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    fancy_regex::Regex::new(
        r"[ \t]*(?:(?:✅|❌|➕)\x{FE0F}?[ \t]*[0-9]{4}-[0-9]{2}-[0-9]{2}|(?:📅|⏳|🛫)\x{FE0F}?[ \t]*[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ \t]+[0-9]{1,2}:[0-9]{2})?)(?![0-9:])",
    )
    .expect("the date pattern is valid")
});

// A block id ending a block's text, the spaces before it
static ID_PATTERN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"([ \t]+\^[A-Za-z0-9-]+)[ \t]*$").expect("the id pattern is valid")
});

static FIELD_PATTERN: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"(?:✅|❌|➕|📅|⏳|🛫)|(?:^|[ \t\r\n\x0B\x0C])\^[A-Za-z0-9-]+[ \t\r\n\x0B\x0C]*$",
    )
    .expect("the field pattern is valid")
});

/// `text` with what its code spans hold blanked out (the same length in bytes): a field there is
/// code.
fn without_code(text: &str) -> String {
    let mut out = text.as_bytes().to_vec();
    let mut i = 0;
    while i < out.len() {
        if out[i] != b'`' {
            i += 1;
            continue;
        }
        let mut ticks = 0;
        while i + ticks < out.len() && out[i + ticks] == b'`' {
            ticks += 1;
        }
        let fence = vec![b'`'; ticks];
        let from = i + ticks;
        let close = out[from..]
            .windows(ticks)
            .position(|w| w == fence.as_slice())
            .map(|p| from + p);
        let Some(close) = close else {
            break; // no closing run: plain text from here on
        };
        for byte in &mut out[from..close] {
            *byte = b' ';
        }
        i = close + ticks;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// The date fields of `text` wherever they stand (outside code) and its block id, in their order,
/// each with the spaces before it: what the new text of the block keeps.
fn kept_fields(text: &str) -> String {
    let plain = without_code(text);
    let mut kept = String::new();
    for m in DATE_PATTERN.find_iter(&plain).flatten() {
        let field = &text[m.start()..m.end()];
        if !field.chars().next().is_some_and(char::is_whitespace) {
            kept.push(' ');
        }
        kept.push_str(field);
    }
    if let Some(id) = ID_PATTERN.captures(&plain).and_then(|c| c.get(1)) {
        kept.push_str(&text[id.start()..id.end()]);
    }
    kept
}

/// Where the text starts: after a BOM, the indentation, the list marker and the checkbox or
/// keyword.
fn text_start(line: &str) -> usize {
    let bom = if line.starts_with(BOM) {
        BOM.len_utf8()
    } else {
        0
    };
    if let Some(m) = LINE_PATTERN.find(&line[bom..]) {
        return bom + m.end();
    }
    let mut i = bom;
    for c in line[bom..].chars() {
        if !c.is_whitespace() {
            break;
        }
        i += c.len_utf8();
    }
    i
}

/// The text of a block's first line after its indentation, list marker and checkbox or Logseq
/// task keyword, verbatim otherwise; a paragraph's line trimmed.
pub fn block_line_text(line: &str) -> String {
    line[text_start(line)..].trim().to_string()
}

/// The status character of a task line ("x", " ", "-", "/", ">"…; a Logseq keyword as its
/// checkbox character), `None` for a line that is no task.
pub fn task_character(line: &str) -> Option<String> {
    let line = line.strip_prefix(BOM).unwrap_or(line);
    let caps = LINE_PATTERN.captures(line)?;
    if let Some(c) = caps.get(3).filter(|m| !m.as_str().is_empty()) {
        return Some(c.as_str().to_string());
    }
    if let Some(k) = caps.get(4).filter(|m| !m.as_str().is_empty()) {
        let status = brulion_markdown::status_from_keyword(k.as_str().trim())?;
        return Some(brulion_markdown::status_char(status).to_string());
    }
    None
}

/// `content` with the text of line `line` replaced by `text` and, when `task` is set and differs,
/// the task's status changed; `None` when the line does not exist or `text` has a line break.
pub fn replace_block_text(
    content: &str,
    line: usize,
    text: &str,
    task: Option<&str>,
    today: Date,
) -> Option<String> {
    if text.contains(['\n', '\r']) {
        return None;
    }
    let mut lines = lines_of(content);
    if line >= lines.len() {
        return None;
    }
    let old = lines[line].text.clone();
    let start = text_start(&old);
    let old_text = &old[start..];

    let mut new_text = text.trim().to_string();
    if !FIELD_PATTERN.is_match(&without_code(&new_text)) {
        let kept = kept_fields(old_text);
        if new_text.is_empty() {
            new_text.push_str(kept.trim());
        } else {
            new_text.push_str(&kept);
        }
    }
    lines[line].text = format!("{}{}", &old[..start], new_text);
    let mut result = join(&lines);

    if let Some(task) = task {
        if brulion_util::strings::utf16_len(task) == 1 {
            let current = task_character(&lines[line].text);
            let wanted = brulion_markdown::status_from_checkbox(task.chars().next().unwrap_or(' '));
            let same = current.as_deref().is_some_and(|c| {
                brulion_markdown::status_from_checkbox(c.chars().next().unwrap_or(' ')) == wanted
            });
            if !same {
                result = brulion_markdown::set_task_status(&result, line, wanted, today);
            }
        }
    }
    Some(result)
}

fn leading_space(line: &str) -> String {
    let bom = if line.starts_with(BOM) {
        BOM.len_utf8()
    } else {
        0
    };
    line[bom..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

/// The lines of a script's markdown: any line break, the trailing empty lines left out.
fn markdown_lines(markdown: &str) -> Vec<String> {
    let text = markdown.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    lines
}

/// The words of a line as a reader takes them (`brulion.plain`, a block's `plain`): `[[links]]`
/// as their labels (the alias, else the target's last part without its heading or ".md"), tags
/// left out, white space single; only the first line of `text`.
pub fn plain_words(text: &str) -> String {
    let line = text.split('\n').next().unwrap_or("");
    struct Cut {
        from: usize,
        to: usize,
        with: String,
    }
    let mut cuts: Vec<Cut> = Vec::new();
    for tag in find_tags(line) {
        cuts.push(Cut {
            from: tag.from,
            to: tag.to,
            with: String::new(),
        });
    }
    let scan = extract_inline(line, 0, 0);
    for link in &scan.links {
        if link.kind != LinkKind::Wiki && link.kind != LinkKind::Embed {
            continue;
        }
        let mut label = link.display.trim().to_string();
        if label.is_empty() {
            label = link.target.clone();
            if let Some(hash) = label.find('#') {
                label.truncate(hash);
            }
            if let Some(slash) = label.rfind('/') {
                label = label[slash + 1..].to_string();
            }
            if brulion_qt::ends_with_ignoring_case(&label, ".md") {
                label.truncate(label.len() - 3);
            }
        }
        cuts.push(Cut {
            from: link.from,
            to: link.to,
            with: label,
        });
    }
    cuts.sort_by_key(|c| c.from);
    let mut out = String::new();
    let mut at = 0;
    for cut in &cuts {
        if cut.from < at || cut.to > line.len() {
            continue; // inside an earlier cut (the link of a #[[tag]])
        }
        out.push_str(&line[at..cut.from]);
        out.push(' ');
        out.push_str(&cut.with);
        out.push(' ');
        at = cut.to;
    }
    out.push_str(&line[at..]);
    brulion_qt::simplified(&out)
}

/// Where `insert_block_lines` puts new lines: before the block, after it (and its children), or
/// as its last child.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Before,
    After,
    Child,
}

/// `content` with the lines of `markdown` (line breaks "\n", "\r\n" or "\r"; trailing empty lines
/// dropped) inserted around the block whose first line is `line` and whose last line, its
/// children included, is `end_line`. Every line gets the block's indentation; as a child also
/// `child_indent` after it (the indentation of the block's first child beyond its own, or one
/// level: a tab where the block is indented with tabs, else two spaces, when "" is given). New
/// lines end as the note's lines do; a note without a final line break keeps having none. The
/// second value is the first new line's number afterwards. `None` when the lines do not exist or
/// `markdown` is empty.
pub fn insert_block_lines(
    content: &str,
    line: usize,
    end_line: usize,
    markdown: &str,
    place: Placement,
    child_indent: &str,
) -> Option<(String, usize)> {
    let mut lines = lines_of(content);
    let count = line_count(&lines);
    if end_line < line || end_line >= count {
        return None;
    }
    let added = markdown_lines(markdown);
    if added.is_empty() {
        return None;
    }
    let mut indent = leading_space(&lines[line].text);
    if place == Placement::Child {
        let more = if child_indent.is_empty() {
            if indent.contains('\t') { "\t" } else { "  " }.to_string()
        } else {
            child_indent.to_string()
        };
        indent.push_str(&more);
    }
    let at = if place == Placement::Before {
        line
    } else {
        end_line + 1
    };
    let eol = preferred_eol(&lines, at.saturating_sub(1));
    let mut inserted: Vec<Ln> = added
        .iter()
        .map(|t| Ln {
            text: if t.trim().is_empty() {
                String::new()
            } else {
                format!("{indent}{t}")
            },
            eol,
        })
        .collect();
    if at >= lines.len() || (at == count && lines[at - 1].eol.is_none()) {
        // After the note's last line, which has no line break: it gets one, the new last line
        // none.
        lines[at - 1].eol = eol;
        if let Some(last) = inserted.last_mut() {
            last.eol = Eol::None;
        }
    }
    for (i, l) in inserted.drain(..).enumerate() {
        lines.insert(at + i, l);
    }
    Some((join(&lines), at))
}

/// `content` without lines `line` … `end_line` (a block with its children); a note that had no
/// final line break still has none. `None` when the lines do not exist.
pub fn remove_block_lines(content: &str, line: usize, end_line: usize) -> Option<String> {
    let mut lines = lines_of(content);
    let count = line_count(&lines);
    if end_line < line || end_line >= count {
        return None;
    }
    let was_last = end_line == lines.len() - 1;
    lines.drain(line..=end_line);
    if was_last {
        if let Some(last) = lines.last_mut() {
            last.eol = Eol::None; // the note ended without a line break: it still does
        }
    }
    Some(join(&lines))
}

/// `content` with the property `key` of the block at `line` (its own lines up to `own_end_line`)
/// set to `value` (see `brulion_markdown::set_block_property`).
pub fn set_block_property(
    content: &str,
    line: usize,
    own_end_line: usize,
    key: &str,
    value: &str,
) -> Option<String> {
    set_property(content, line, own_end_line, key, value)
}

// Lines as written (brulion.replaceLine, brulion.insertLine, brulion.removeLine): no indentation,
// marker or field is added or kept — the script gives each whole line; every other line and every
// line ending stays.

/// `content` with line `line` replaced by `text`, its line ending kept; `None` when the line does
/// not exist or `text` has a line break.
pub fn replace_line_text(content: &str, line: usize, text: &str) -> Option<String> {
    if text.contains(['\n', '\r']) {
        return None;
    }
    let mut lines = lines_of(content);
    if line >= line_count(&lines) {
        return None;
    }
    // A BOM belongs to the file, not to the line the script read.
    let bom = line == 0 && lines[0].text.starts_with(BOM);
    lines[line].text = if bom && !text.starts_with(BOM) {
        format!("{BOM}{text}")
    } else {
        text.to_string()
    };
    Some(join(&lines))
}

/// `content` with the lines of `text` (line breaks "\n", "\r\n" or "\r"; nothing dropped — an
/// empty line stays one) inserted before (`before`) or after line `line`, as written. New lines
/// end as the note's lines do; a note without a final line break keeps having none. The second
/// value is the first new line's number afterwards. `None` when the line does not exist.
pub fn insert_lines_at(
    content: &str,
    line: usize,
    text: &str,
    before: bool,
) -> Option<(String, usize)> {
    let mut lines = lines_of(content);
    let count = line_count(&lines);
    if line >= count {
        return None;
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let at = if before { line } else { line + 1 };
    let eol = preferred_eol(&lines, at.saturating_sub(1));
    let mut inserted: Vec<Ln> = normalized
        .split('\n')
        .map(|t| Ln {
            text: t.to_string(),
            eol,
        })
        .collect();
    // Before the first line of a note with a BOM: the BOM stays the file's first character.
    if at == 0 && lines[0].text.starts_with(BOM) {
        lines[0].text.remove(0);
        inserted[0].text.insert(0, BOM);
    }
    if at >= lines.len() || (at == count && lines[at - 1].eol.is_none()) {
        lines[at - 1].eol = eol;
        if let Some(last) = inserted.last_mut() {
            last.eol = Eol::None;
        }
    }
    for (i, l) in inserted.drain(..).enumerate() {
        lines.insert(at + i, l);
    }
    Some((join(&lines), at))
}

/// `content` without line `line` (a note that had no final line break still has none); `None`
/// when the line does not exist.
pub fn remove_line_at(content: &str, line: usize) -> Option<String> {
    // The first line of a note with a BOM: the BOM stays, on the line that becomes the first.
    let lines = lines_of(content);
    if line == 0 && lines.first().is_some_and(|l| l.text.starts_with(BOM)) {
        let mut out = remove_block_lines(content, 0, 0)?;
        if !out.is_empty() {
            out.insert(0, BOM);
        }
        return Some(out);
    }
    remove_block_lines(content, line, line)
}

/// The task status a checkbox character names (`markdown::statusFromCheckbox`).
pub fn status_of(ch: char) -> TaskStatus {
    brulion_markdown::status_from_checkbox(ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> Date {
        brulion_dates::make_date(2026, 11, 11).unwrap()
    }

    #[test]
    fn line_text_and_task_character() {
        // (line, text, task; "∅" = no task)
        let rows: [(&str, &str, &str); 10] = [
            ("- [[Przysiad]] 100 kg", "[[Przysiad]] 100 kg", "∅"),
            ("\t  - [x] Łąka ✅ 2026-11-04", "Łąka ✅ 2026-11-04", "x"),
            ("  * [ ] a", "a", " "),
            ("12. [/] w toku", "w toku", "/"),
            ("- DONE czytanie", "czytanie", "x"),
            ("- TODO czytanie", "czytanie", " "),
            ("- DONEX a", "DONEX a", "∅"),
            ("  Akapit  ", "Akapit", "∅"),
            ("- ", "", "∅"),
            ("\u{FEFF}- [x] a", "a", "x"),
        ];
        for (line, text, task) in rows {
            assert_eq!(block_line_text(line), text, "{line:?}");
            assert_eq!(task_character(line).unwrap_or("∅".into()), task, "{line:?}");
        }
    }

    #[test]
    fn replace_rows() {
        // (name, content, line, text, task ("" = keep), expected ("∅" = refused))
        let rows: Vec<(&str, &str, usize, &str, &str, &str)> = vec![
            (
                "text",
                "a\r\n- [ ] stare\r\nb",
                1,
                "nowe",
                "",
                "a\r\n- [ ] nowe\r\nb",
            ),
            ("done", "- [ ] x\n", 0, "y", "x", "- [x] y ✅ 2026-11-11\n"),
            (
                "undone",
                "- [x] y ✅ 2026-11-04\n",
                0,
                "y",
                " ",
                "- [ ] y\n",
            ),
            (
                "done date kept",
                "  - [x] y ✅ 2026-11-04\n",
                0,
                "z",
                "",
                "  - [x] z ✅ 2026-11-04\n",
            ),
            (
                "same status",
                "- [x] y ✅ 2026-11-04\n",
                0,
                "z",
                "X",
                "- [x] z ✅ 2026-11-04\n",
            ),
            (
                "block id kept",
                "- a ^abc123\n",
                0,
                "b",
                "",
                "- b ^abc123\n",
            ),
            (
                "own fields win",
                "- a ✅ 2026-11-04 ^abc\n",
                0,
                "b ✅ 2026-11-05",
                "",
                "- b ✅ 2026-11-05\n",
            ),
            (
                "date before a tag",
                "- [ ] Zapłacić czynsz 📅 2026-11-13 #rachunki\n",
                0,
                "Zapłacić czynsz #rachunki",
                "x",
                "- [x] Zapłacić czynsz #rachunki 📅 2026-11-13 ✅ 2026-11-11\n",
            ),
            (
                "dates around a tag",
                "- [ ] a ⏳ 2026-11-12 #dom 📅 2026-11-20 ^id-1\n",
                0,
                "b",
                "",
                "- [ ] b ⏳ 2026-11-12 📅 2026-11-20 ^id-1\n",
            ),
            (
                "a due date's time",
                "- [ ] a 📅 2026-11-20 10:00 #dom\n",
                0,
                "b",
                "",
                "- [ ] b 📅 2026-11-20 10:00\n",
            ),
            (
                "not a time",
                "- [ ] a 📅 2026-11-20 10:00:30\n",
                0,
                "b",
                "",
                "- [ ] b 📅 2026-11-20\n",
            ),
            (
                "a date in code is code",
                "- [ ] napisz `📅 2026-11-20` w notatce ✅ 2026-11-04\n",
                0,
                "inaczej",
                "",
                "- [ ] inaczej ✅ 2026-11-04\n",
            ),
            (
                "own field in code is none",
                "- [ ] a 📅 2026-11-20\n",
                0,
                "b `📅 2026-12-01`",
                "",
                "- [ ] b `📅 2026-12-01` 📅 2026-11-20\n",
            ),
            (
                "no text: the dates alone",
                "- [ ] a 📅 2026-11-20 #dom\n",
                0,
                "",
                "",
                "- [ ] 📅 2026-11-20\n",
            ),
            ("plain becomes a task", "- a\n", 0, "a", " ", "- [ ] a\n"),
            (
                "logseq keyword",
                "- TODO a\n",
                0,
                "b",
                "x",
                "- DONE b ✅ 2026-11-11\n",
            ),
            (
                "bom and last line",
                "\u{FEFF}- a",
                0,
                "ż",
                "",
                "\u{FEFF}- ż",
            ),
            (
                "paragraph keeps its indentation",
                "  akapit\n",
                0,
                "inny",
                "",
                "  inny\n",
            ),
            ("no such line", "- a\n", 5, "b", "", "∅"),
            ("line break", "- a\n", 0, "b\nc", "", "∅"),
        ];
        for (name, content, line, text, task, expected) in rows {
            let result = replace_block_text(
                content,
                line,
                text,
                if task.is_empty() { None } else { Some(task) },
                today(),
            );
            assert_eq!(result.as_deref().unwrap_or("∅"), expected, "{name}");
        }
    }

    #[test]
    fn plain_words_drop_tags_and_show_labels() {
        assert_eq!(plain_words("Kupić [[Mleko|mleka]] #dom"), "Kupić mleka");
        assert_eq!(
            plain_words("[[Projekty/Remont#Plan]] teraz"),
            "Remont teraz"
        );
        assert_eq!(plain_words("a  b\nc"), "a b");
    }

    #[test]
    fn inserting_and_removing_lines_keeps_the_endings() {
        let (out, first) =
            insert_block_lines("- a\n  - b\n- c", 0, 1, "x\ny", Placement::After, "").unwrap();
        assert_eq!(out, "- a\n  - b\nx\ny\n- c");
        assert_eq!(first, 2);
        let (out, _) = insert_block_lines("- a", 0, 0, "b", Placement::After, "").unwrap();
        assert_eq!(out, "- a\nb");
        let (out, _) = insert_block_lines("- a\r\n", 0, 0, "b", Placement::Child, "").unwrap();
        assert_eq!(out, "- a\r\n  b\r\n");
        assert_eq!(
            insert_block_lines("- a\n", 3, 3, "b", Placement::After, ""),
            None
        );
        assert_eq!(
            insert_block_lines("- a\n", 0, 0, " \n", Placement::After, ""),
            None
        );
        assert_eq!(remove_block_lines("a\nb\nc", 1, 2).as_deref(), Some("a\n"));
        assert_eq!(
            remove_block_lines("a\nb\nc\n", 0, 1).as_deref(),
            Some("c\n")
        );
        assert_eq!(remove_block_lines("a\n", 4, 4), None);
        assert_eq!(
            replace_line_text("a\nb\n", 1, "ż").as_deref(),
            Some("a\nż\n")
        );
        assert_eq!(replace_line_text("a\n", 0, "x\ny"), None);
        assert_eq!(
            replace_line_text("\u{FEFF}a\n", 0, "b").as_deref(),
            Some("\u{FEFF}b\n")
        );
        let (out, first) = insert_lines_at("a\nb", 0, "x\n\ny", false).unwrap();
        assert_eq!(out, "a\nx\n\ny\nb");
        assert_eq!(first, 1);
        assert_eq!(
            remove_line_at("\u{FEFF}a\nb", 0).as_deref(),
            Some("\u{FEFF}b")
        );
        assert_eq!(remove_line_at("a\nb", 1).as_deref(), Some("a"));
    }
}
