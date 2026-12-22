//! `writing.h`/`writing.cpp`: the request for the model, its answer cleaned, where it goes.

use std::sync::LazyLock;

use brulion_ai::{Request, text_message};
use brulion_util::strings::utf16_len;
use regex::Regex;

/// What the editor asks the model for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Action {
    #[default]
    Rewrite,
    Continue,
    Summarize,
}

/// "rewrite" | "continue" | "summarize" (`actionName`).
pub fn action_name(action: Action) -> &'static str {
    match action {
        Action::Continue => "continue",
        Action::Summarize => "summarize",
        Action::Rewrite => "rewrite",
    }
}

/// `actionFrom`: the action of a name (Rewrite for an unknown one).
pub fn action_from(name: &str) -> Action {
    match name {
        "continue" => Action::Continue,
        "summarize" => Action::Summarize,
        _ => Action::Rewrite,
    }
}

/// The presets of "Rewrite…", in the menu's order: "shorter", "clearer", "grammar" (spelling and
/// grammar), "formal", "casual", "english", "polish" (translated).
pub fn presets() -> Vec<&'static str> {
    vec![
        "shorter", "clearer", "grammar", "formal", "casual", "english", "polish",
    ]
}

/// What the model is told for a preset; "" for an unknown one.
pub fn preset_instruction(preset: &str) -> String {
    match preset {
        "shorter" => "Make it shorter: say the same in fewer words.",
        "clearer" => "Make it clearer and easier to read, without changing what it says.",
        "grammar" => "Fix its spelling, grammar and punctuation; change nothing else.",
        "formal" => "Make its tone more formal.",
        "casual" => "Make its tone more casual and friendly.",
        "english" => "Translate it into English.",
        "polish" => "Translate it into Polish.",
        _ => "",
    }
    .to_string()
}

/// What follows the user's own words in a request, so the model can tell them from the note's text.
const USER_ASKS: &str = "The user also asks:";

/// The longest target language [`translate_instruction`] keeps, in characters.
pub const MAX_TARGET_LANGUAGE: usize = 40;

/// "Translate it into German." for a target language such as "German"; "" when `language` holds
/// no name. The name comes from a window's list, but the command takes any text, so it is cut to
/// one line of letters, digits, spaces and `-'().` (at most [`MAX_TARGET_LANGUAGE`] characters):
/// a language field is not a second place for an instruction.
pub fn translate_instruction(language: &str) -> String {
    let kept: String = language
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '\'' | '(' | ')' | '.'))
        .collect();
    let name: String = brulion_qt::simplified(&kept)
        .chars()
        .take(MAX_TARGET_LANGUAGE)
        .collect();
    let name = name.trim();
    if name.is_empty() {
        String::new()
    } else {
        format!("Translate it into {name}.")
    }
}

/// What a rewrite is told, from the three things a window collects: a preset (one of
/// [`presets`], or `"translate"` with its `target_language`), and the user's own `instruction`.
/// All that are given reach the model: the preset's sentence first, then the user's words
/// marked as theirs ("The user also asks: …"); the user's words alone, as they are, when there is
/// no preset (or an unknown one, or `"translate"` without a language); the preset alone when
/// there are none. "" when nothing is given ([`problem`] then asks for an instruction).
pub fn compose_instruction(preset: &str, target_language: &str, instruction: &str) -> String {
    let preset = preset.trim();
    let from_preset = if preset == "translate" {
        translate_instruction(target_language)
    } else {
        preset_instruction(preset)
    };
    let own = instruction.trim();
    match (from_preset.is_empty(), own.is_empty()) {
        (true, _) => own.to_owned(),
        (false, true) => from_preset,
        (false, false) => format!("{from_preset} {USER_ASKS} {own}"),
    }
}

/// What the model is told for `action`: for a rewrite the preset, its target language and the
/// user's words together ([`compose_instruction`]); Continue and Summarize take the user's words
/// alone — a preset or language passed along is no part of them, and [`request`] marks the words
/// as the user's once.
pub fn instruction_for(
    action: Action,
    preset: &str,
    target_language: &str,
    instruction: &str,
) -> String {
    if action == Action::Rewrite {
        compose_instruction(preset, target_language, instruction)
    } else {
        instruction.trim().to_owned()
    }
}

/// The most characters (UTF-16 units) of a model's answer, or of the text it is compared with,
/// that [`clean`] and [`diff`] take from a shell that sends them in (the answer's token budget
/// is at most 16000).
pub const MAX_ANSWER: usize = 100_000;

/// The most characters (UTF-16 units) of a selection sent (a script's `brulion.ai` may send more;
/// the editor keeps a request a model on the device can still read).
pub const MAX_TEXT: usize = 20000;
/// The text around it sent along, at most this much (UTF-16 units) on each side (cut at a word).
pub const MAX_CONTEXT: usize = 1500;

/// `writing::Input`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Input {
    pub action: Action,
    /// Rewrite: what to do with the text — the user's words or a preset's instruction.
    pub instruction: String,
    /// The text to rewrite or sum up; Continue: the text written so far (up to the caret), whose
    /// end is continued. Markdown as the note holds it.
    pub text: String,
    /// What comes before it in the note (context; cut to [`MAX_CONTEXT`] by [`request`]).
    pub before: String,
    /// What comes after it in the note (context).
    pub after: String,
    /// The page's name.
    pub page: String,
    /// The text is part of one block's line(s) in the outline (no list marker or heading of its
    /// own is wanted back), not whole blocks or the source's paragraphs (`inline_`).
    pub inline: bool,
}

/// Why `input` cannot be sent ("" when it can): no text, a text over [`MAX_TEXT`], a Rewrite
/// without an instruction.
pub fn problem(input: &Input) -> String {
    if input.text.trim().is_empty() {
        return if input.action == Action::Continue {
            "there is no text before the caret to continue"
        } else {
            "there is no text to work on"
        }
        .to_string();
    }
    let length = utf16_len(&input.text);
    if input.action != Action::Continue && length > MAX_TEXT {
        return format!("the text is too long ({length} characters; at most {MAX_TEXT})");
    }
    if input.action == Action::Rewrite && input.instruction.trim().is_empty() {
        return "say how to rewrite it".to_string();
    }
    String::new()
}

const SYSTEM: &str = "You are the writing assistant of the notes app Brulion. You get a part of the user's note \
and what to do with it. Reply with the resulting text alone: no preamble, no explanation, \
no quotes or code fence around it. Keep the note's Markdown as it is: links [[…]], tags #…, \
tasks - [ ] and - [x], due dates 📅 …, reminders ⏰ …, the list's markers and indentation, \
line breaks where they belong. Keep the text's language unless you are asked to translate \
it. Never add facts the text does not give.";

/// At most `max` UTF-16 units of `text`: its end (`from_end`) or its start, cut at a word, never
/// in the middle of a letter beyond the basic plane.
fn around(text: &str, max: usize, from_end: bool) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= max {
        return text.to_string();
    }
    let space = u16::from(b' ');
    if from_end {
        let mut from = units.len() - max;
        if (0xDC00..0xE000).contains(&units[from]) {
            from += 1;
        }
        if let Some(offset) = units[from..].iter().position(|&u| u == space)
            && offset < 80
        {
            from += offset + 1;
        }
        return format!("…{}", String::from_utf16_lossy(&units[from..]));
    }
    let mut to = max;
    if to > 0 && (0xD800..0xDC00).contains(&units[to - 1]) {
        to -= 1;
    }
    if let Some(found) = units[..=to].iter().rposition(|&u| u == space)
        && found > 0
        && (found as i64) > (to as i64) - 80
    {
        to = found;
    }
    format!("{}…", String::from_utf16_lossy(&units[..to]))
}

static LIST_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]*(?:[-*+]|[0-9]{1,9}[.)])[ \t]+").expect("a pattern"));
static BLOCK_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[ \t]*(?:[-*+]|[0-9]{1,9}[.)])[ \t]+|#{1,6}[ \t]|>|```|~~~|\|)")
        .expect("a pattern")
});
static LIST_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[-*+]|[0-9]{1,9}[.)])[ \t]+(?:\[[ xX/-]\][ \t]+)?").expect("a pattern")
});
static FENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(`{3,}|~{3,})[A-Za-z0-9_+-]*[ \t]*\n").expect("a pattern"));
static PREAMBLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:here is|here's|here are|sure|certainly|of course|oto|poniżej|proszę|jasne|oczywiście)\b[^\n]{0,120}:[ \t]*\n+",
    )
    .expect("a pattern")
});

fn starts_list(s: &str) -> bool {
    LIST_START.is_match(s)
}

fn starts_block(s: &str) -> bool {
    BLOCK_START.is_match(s)
}

/// `task`, then the user's own words when there are any, marked as theirs (the dialog lets one
/// type an instruction for Continue and Summarize too).
fn with_user_words(task: &str, instruction: &str) -> String {
    let own = instruction.trim();
    if own.is_empty() {
        task.to_owned()
    } else {
        format!("{task} {USER_ASKS} {own}")
    }
}

/// The request for the model: a system text that says to give back the new text alone, keeping
/// the note's Markdown (links, tags, tasks, dates, reminders, the list's structure) and its
/// language; the instruction, the page's name, the context and the text in one user message.
/// Effort "low" (an answer at once; the model on the device does not think first), the answer's
/// length after the text's.
pub fn request(input: &Input) -> Request {
    let mut r = Request {
        system: SYSTEM.to_string(),
        effort: "low".to_string(),
        ..Request::default()
    };
    let mut parts: Vec<String> = Vec::new();
    match input.action {
        Action::Rewrite => parts.push(format!(
            "Rewrite the text below: {}",
            input.instruction.trim()
        )),
        Action::Continue => parts.push(with_user_words(
            "Continue the text below where it ends: write what comes next — a sentence or two, or the next \
items when it ends in a list —, in its language, tone and format. Reply with the continuation \
alone, without repeating the text.",
            &input.instruction,
        )),
        Action::Summarize => parts.push(with_user_words(
            "Sum the text below up in a short paragraph (at most three sentences), in its language. Reply \
with the summary alone.",
            &input.instruction,
        )),
    }
    if !input.page.trim().is_empty() {
        parts.push(format!("The note: {}", input.page.trim()));
    }
    // (Continue: the text is what comes before the caret; nothing more before it.)
    let text = if input.action == Action::Continue {
        around(&input.text, MAX_TEXT, true)
    } else {
        input.text.clone()
    };
    if input.action != Action::Continue && !input.before.trim().is_empty() {
        parts.push(format!(
            "Before it in the note (context, not to repeat):\n<before>\n{}\n</before>",
            around(&input.before, MAX_CONTEXT, true).trim()
        ));
    }
    parts.push(format!("<text>\n{text}\n</text>"));
    if !input.after.trim().is_empty() {
        parts.push(format!(
            "After it in the note (context, not to repeat):\n<after>\n{}\n</after>",
            around(&input.after, MAX_CONTEXT, false).trim()
        ));
    }
    if input.inline {
        parts.push(
            if input.text.contains('\n') {
                "The text is a part of one item of the note: give back text for its place, without a \
list marker or heading of its own."
            } else {
                "The text is a part of one line of the note: give back one line for its place, \
without a list marker or heading of its own."
            }
            .to_string(),
        );
    }
    match input.action {
        Action::Rewrite => {
            parts.push("Reply with the rewritten text alone.".to_string());
            r.max_tokens = (utf16_len(&input.text) as i64 + 600).clamp(1000, 16000);
        }
        Action::Continue => r.max_tokens = 800,
        Action::Summarize => r.max_tokens = 600,
    }
    r.messages.push(text_message("user", &parts.join("\n\n")));
    r
}

/// The quotes a whole answer may come in: opening, closing.
const QUOTES: [(char, char); 7] = [
    ('"', '"'),
    ('\'', '\''),
    ('\u{201E}', '\u{201D}'),
    ('\u{201C}', '\u{201D}'),
    ('\u{00AB}', '\u{00BB}'),
    ('\u{201A}', '\u{2019}'),
    ('\u{2018}', '\u{2019}'),
];

/// The model's answer as it goes into the note: trimmed; a fence around all of it, a preamble
/// line ("Here is the rewritten text:", "Oto …:") and quotes around it that the text has not
/// taken off; an inline text without the list marker it did not have, on one line when it was on
/// one; a continuation without the end of the text it repeated. Also for an answer still coming
/// (`partial`: a fence opened but not closed yet goes too).
pub fn clean(answer: &str, input: &Input, partial: bool) -> String {
    let mut s = answer.replace("\r\n", "\n").trim().to_string();
    let original = input.text.trim();
    // A fence around all of it (```markdown … ```); still coming: its opening alone.
    let fence_match = FENCE
        .captures(&s)
        .map(|m| (m[1].to_string(), m.get(0).map_or(0, |g| g.end())));
    if let Some((fence, whole)) = fence_match
        && !original.starts_with(&fence)
    {
        let inner = &s[whole..];
        let closed = inner.ends_with(&fence)
            && (inner.len() == fence.len()
                || inner.as_bytes()[inner.len() - fence.len() - 1] == b'\n');
        if closed {
            s = inner[..inner.len() - fence.len()].trim().to_string();
        } else if partial {
            s = inner.trim().to_string();
        }
    }
    // A preamble ("Here is the rewritten text:", "Oto poprawiony tekst:") before the text.
    let preamble_end = PREAMBLE.find(&s).map(|m| m.end());
    if let Some(end) = preamble_end
        && end < s.len()
        && !PREAMBLE.is_match(&format!("{original}\n"))
    {
        s = s[end..].trim().to_string();
    }
    // Quotes around all of it that the text did not have.
    for (first, last) in QUOTES {
        if s.starts_with(first)
            && s.ends_with(last)
            && s.chars().count() >= 2
            && !original.starts_with(first)
        {
            let inner = &s[first.len_utf8()..s.len() - last.len_utf8()];
            // ("a" and "b": no quote around all)
            if !inner.contains(first) && !inner.contains(last) {
                s = inner.trim().to_string();
            }
            break;
        }
    }
    if input.inline {
        // A part of one block's text: no list marker of its own; one line for one line.
        if !starts_list(original) && starts_list(&s) {
            let marker_end = LIST_MARKER.find(&s).map(|m| m.end());
            if let Some(end) = marker_end {
                s.replace_range(..end, "");
            }
        }
        if !input.text.contains('\n') {
            s = brulion_qt::simplified(&s);
        }
    }
    if input.action == Action::Continue && !s.is_empty() {
        // The end of the text written again before what comes next.
        let text = original;
        let most = utf16_len(&s).min(utf16_len(text)).min(2000);
        let mut cuts: Vec<(usize, usize)> = Vec::new();
        let mut units = 0;
        for (byte, c) in s.char_indices() {
            if (12..=most).contains(&units) {
                cuts.push((units, byte));
            }
            units += c.len_utf16();
        }
        if (12..=most).contains(&units) {
            cuts.push((units, s.len()));
        }
        for &(_, byte) in cuts.iter().rev() {
            if text.ends_with(&s[..byte]) {
                s = s[byte..].trim().to_string();
                break;
            }
        }
    }
    s
}

/// A change of a text: bytes `from..to` replaced by `text`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Edit {
    pub from: usize,
    pub to: usize,
    pub text: String,
}

/// The nearest character boundary of `text` at or before `at` (clamped to the text).
fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The nearest place of `text` at or before `at` where an edit may go: a character boundary
/// (clamped to the text) that is not between the `\r` and the `\n` of a CRLF pair (such a place
/// moves back before the `\r`, so a CRLF is never split in two line breaks).
fn edit_boundary(text: &str, at: usize) -> usize {
    let at = floor_boundary(text, at);
    let bytes = text.as_bytes();
    if at > 0 && bytes[at - 1] == b'\r' && bytes.get(at) == Some(&b'\n') {
        at - 1
    } else {
        at
    }
}

/// The bytes of the whitespace at the start of `s`.
fn leading_space(s: &str) -> usize {
    s.len() - s.trim_start().len()
}

/// The bytes of the whitespace at the end of `s`.
fn trailing_space(s: &str) -> usize {
    s.len() - s.trim_end().len()
}

/// The line break `text` is written with: its first one (CRLF, a lone CR or LF); LF when it has
/// none.
fn line_ending(text: &str) -> &'static str {
    match text.find(['\r', '\n']) {
        Some(i) if text[i..].starts_with("\r\n") => "\r\n",
        Some(i) if text.as_bytes()[i] == b'\r' => "\r",
        _ => "\n",
    }
}

/// `s` with each of its line breaks (CRLF, a lone CR, LF) written as `eol`.
fn with_line_ending(s: &str, eol: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str(eol);
            }
            '\n' => out.push_str(eol),
            c => out.push(c),
        }
    }
    out
}

/// The line breaks at the start of `s` (CRLF, a lone CR or LF each one).
fn leading_breaks(s: &str) -> usize {
    let bytes = s.as_bytes();
    let (mut i, mut n) = (0, 0);
    while i < bytes.len() && (bytes[i] == b'\n' || bytes[i] == b'\r') {
        i += if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            2
        } else {
            1
        };
        n += 1;
    }
    n
}

/// The text that "Replace" writes in place of `text` — the block's, or the selection's — for the
/// cleaned `result`, worked out by the rules of [`edit`] so that no caller joins by hand:
/// Rewrite and Summarize — in place of the text, the whitespace around it kept; Continue — the
/// text with the continuation after it, on a line of its own when it starts a list item, after a
/// space as the text wants (none before `, ` or `.`). The blanks a selection ends in go behind the
/// continuation, not between it and the text; a text that ends in a line break is continued on the
/// next line and ends in that line break again, so that what follows the selection is not drawn
/// into it. An empty `result` changes nothing.
pub fn replacement(text: &str, result: &str, action: Action) -> String {
    match action {
        Action::Continue => {
            let body = text.trim_end().len();
            // (Of the whole text, so that the line ending is the note's.)
            let continued = |at: usize| apply(text, &edit(text, at, at, result, Action::Continue));
            match text[body..].find(['\r', '\n']) {
                _ if result.trim().is_empty() => text.to_string(),
                Some(i) if body > 0 => continued(text.len()) + &text[body + i..],
                None if body > 0 => continued(body),
                _ => continued(text.len()),
            }
        }
        Action::Rewrite | Action::Summarize => {
            apply(text, &edit(text, 0, text.len(), result, Action::Rewrite))
        }
    }
}

/// The line breaks a text needs after the last line of `before` to be read as text: one after a
/// line of a code fence (on that line it would undo the fence), two after a table row (the line
/// right under a table is one more row in GFM), none after any other line.
fn breaks_after(before: &str) -> usize {
    let line = before.rsplit(['\n', '\r']).next().unwrap_or_default();
    let line = line.trim();
    let backticks = line.starts_with("```") && !line.trim_start_matches('`').contains('`');
    if backticks || line.starts_with("~~~") {
        1
    } else if line.len() > 1 && line.starts_with('|') && line.ends_with('|') {
        2
    } else {
        0
    }
}

/// Where `result` goes in `text` whose `from..to` (byte offsets) was sent: Rewrite — in place of
/// it, the whitespace around the selection kept; Continue — at `to`, after a space or a line
/// break as the text there wants ([`breaks_after`]); Summarize — after `to` as a paragraph of its own (a blank line
/// before it, and after it when text follows). Positions are clamped to the text. The line breaks
/// put in follow the note's own (CRLF, a lone CR or LF: [`line_ending`]), the answer's too; a
/// position between a CRLF's `\r` and `\n` moves before the `\r`.
pub fn edit(text: &str, from: usize, to: usize, result: &str, action: Action) -> Edit {
    // (Neither inside a character nor between a CRLF's `\r` and `\n`: every place computed
    // from them below then keeps each CRLF whole.)
    let mut from = edit_boundary(text, from);
    let mut to = edit_boundary(text, to);
    if from > to {
        std::mem::swap(&mut from, &mut to);
    }
    let eol = line_ending(text);
    let inserted = with_line_ending(result.trim(), eol);
    match action {
        Action::Rewrite => {
            let selected = &text[from..to];
            let lead = leading_space(selected);
            if lead == selected.len() {
                return Edit {
                    from,
                    to,
                    text: inserted,
                };
            }
            Edit {
                from: from + lead,
                to: to - trailing_space(selected),
                text: inserted,
            }
        }
        Action::Continue => {
            if inserted.is_empty() {
                return Edit {
                    from: to,
                    to,
                    text: String::new(),
                };
            }
            let before = &text[..to];
            let rest = &text[to..];
            let at_line_end = rest
                .split(['\n', '\r'])
                .next()
                .is_some_and(|line| line.trim().is_empty());
            let breaks = if at_line_end { breaks_after(before) } else { 0 };
            let mut out = String::new();
            if before.is_empty() || before.ends_with(['\n', '\r']) {
                // (Its own line already.)
            } else if starts_block(&inserted) {
                out.push_str(eol);
            } else if breaks > 0 {
                out.push_str(&eol.repeat(breaks));
            } else if before
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_whitespace())
            {
                let punctuation = inserted.chars().next().is_some_and(|c| {
                    matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '…')
                });
                if !punctuation {
                    out.push(' ');
                }
            }
            out.push_str(&inserted);
            if rest.chars().next().is_some_and(|c| !c.is_whitespace()) {
                out.push(' ');
            }
            Edit {
                from: to,
                to,
                text: out,
            }
        }
        Action::Summarize => {
            // After the paragraph the selection ends in.
            let bytes = text.as_bytes();
            let mut at = to;
            if at > 0 && at < text.len() && bytes[at - 1] != b'\n' && bytes[at - 1] != b'\r' {
                // The first blank line after it: two line breaks in a row, however written.
                let blank = ["\n\n", "\n\r\n", "\r\r"]
                    .iter()
                    .filter_map(|b| text[at..].find(b))
                    .min()
                    .map(|i| at + i);
                at = blank.unwrap_or(text.len());
            }
            // Back before the line breaks there: the summary goes after the text, before the blank.
            while at > from && (bytes[at - 1] == b'\n' || bytes[at - 1] == b'\r') {
                at -= 1;
            }
            let before = &text[..at];
            let rest = &text[at..];
            let mut out = String::new();
            if !before.trim().is_empty() {
                out.push_str(eol);
                out.push_str(eol);
            }
            out.push_str(&inserted);
            // What follows: a blank line between (the line breaks there now count).
            let breaks = leading_breaks(rest);
            if !rest.trim().is_empty() {
                for _ in breaks..2 {
                    out.push_str(eol);
                }
            } else if breaks == 0 && !rest.is_empty() {
                out.push_str(eol);
            }
            Edit {
                from: at,
                to: at,
                text: out,
            }
        }
    }
}

/// `text` with `edit` made.
pub fn apply(text: &str, edit: &Edit) -> String {
    let from = floor_boundary(text, edit.from);
    let to = floor_boundary(text, edit.to).max(from);
    format!("{}{}{}", &text[..from], edit.text, &text[to..])
}
