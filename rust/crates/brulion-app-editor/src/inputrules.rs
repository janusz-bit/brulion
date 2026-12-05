//! Input rules (`inputrules.h`): text the block editor replaces as it is typed (`->` → `→`;
//! docs/EXTENSIONS.md "Input rules", docs/UI.md "Input rules"). Extensions declare them; the host
//! hands them to the editor, which asks [`input_rule_hit`] after each keystroke. Pure functions.
//!
//! ```
//! use brulion_app_editor::inputrules::{InputRule, InputRuleHit, input_rule_hit};
//!
//! let rules = [InputRule::new("->", "→"), InputRule::word("teh", "the")];
//! let hit = |text: &str| input_rule_hit(text, text.len(), 1, &rules);
//! assert_eq!(hit("a ->"), Some(InputRuleHit { from: 2, to: 4, replace: "→".into() }));
//! assert_eq!(hit("`a ->"), None); // inside a code span
//! // A whole word: the space typed after it stays.
//! assert_eq!(hit("teh "), Some(InputRuleHit { from: 0, to: 3, replace: "the".into() }));
//! ```
//!
//! # Where it matches Qt on purpose
//!
//! * A word character is `QChar::isLetterOrNumber`, a mark (Mn, Mc, Me) or `_`, by general
//!   category ([`brulion_util::unicode`]).
//! * Trimmed lines and the URL's word split at `QChar::isSpace` (Unicode White_Space, as
//!   [`str::trim`]); `www.` is compared ignoring case as `QString::startsWith(…,
//!   Qt::CaseInsensitive)` ([`brulion_qt::starts_with_ignoring_case`]).
//! * A line that starts a block (a list item, a heading, a quote) is the C++'s
//!   `QRegularExpression` `^[ \t]*(?:(?:[-*+]|\d{1,9}[.)])(?:[ \t]|$)|#{1,6}(?:[ \t]|$)|>)`
//!   matched by hand: `\d` ASCII only (no `UseUnicodePropertiesOption`), `$` the end of the line
//!   (a line ending in `\r` has no `$` after its marker).
//! * The longest match wins counted in **UTF-16 units**, as `QString::size()`: of a whole-word
//!   rule and a rule ending in the character typed, which is longer can differ between UTF-16 and
//!   bytes ("ąb" against "b,": a tie in UTF-16, where the rule declared last wins).
//! * Formulas and masked code are the C++'s `findMathSpans(maskInlineCode(…))`
//!   ([`brulion_markdown::find_math_spans`], [`brulion_markdown::mask_inline_code`]).
//!
//! # Differences
//!
//! * Positions (`cursor`, `at`, a hit's `from` and `to`) and the count `typed` are byte offsets
//!   (R5). A rule fires on the same typing: "more typed than the match" compares two ranges that
//!   end at the caret, the same answer in bytes and in UTF-16 units.
//! * A `cursor` that is no character boundary matches nothing; an `at` inside a character is
//!   read as the start of that character (the C++ cannot be given one either: positions come
//!   from whole UTF-16 characters, a cut surrogate pair aside).
//! * Rule fields are `r#match` (`match` is a keyword), `replace`, `word`.

use brulion_markdown::{find_frontmatter, find_math_spans, mask_inline_code};
use brulion_qt::starts_with_ignoring_case;
use brulion_util::strings::utf16_len;
use brulion_util::unicode::{is_letter_or_number, is_mark, is_space};

/// One rule: `match` typed before the caret becomes `replace`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputRule {
    /// The text typed before the caret (NFC, one line, not empty).
    pub r#match: String,
    /// What it becomes (one line).
    pub replace: String,
    /// A whole word only: replaced once a character that ends a word follows it.
    pub word: bool,
}

impl InputRule {
    /// A rule that fires as soon as `matched` is typed.
    pub fn new(matched: &str, replace: &str) -> Self {
        InputRule {
            r#match: matched.to_owned(),
            replace: replace.to_owned(),
            word: false,
        }
    }

    /// A whole-word rule.
    pub fn word(matched: &str, replace: &str) -> Self {
        InputRule {
            word: true,
            ..InputRule::new(matched, replace)
        }
    }
}

/// The range of the text a rule replaces (bytes) and what goes there.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InputRuleHit {
    /// Where the replaced text starts (bytes).
    pub from: usize,
    /// Where it ends (bytes; a whole-word rule's typed character after it stays).
    pub to: usize,
    /// What goes there.
    pub replace: String,
}

/// A character that is part of a word: a letter, a digit, a combining mark, `_`.
fn is_word_char(c: char) -> bool {
    c == '_' || is_letter_or_number(c) || is_mark(c)
}

/// The character that ends right before `at` and its length in bytes (`None` at the start, past
/// the end or inside a character).
fn char_before(text: &str, at: usize) -> Option<(char, usize)> {
    if at == 0 || at > text.len() || !text.is_char_boundary(at) {
        return None;
    }
    let c = text[..at].chars().next_back()?;
    Some((c, c.len_utf8()))
}

/// A fence line (``` or ~~~, at least three, after up to three spaces): its marker and length.
fn fence_of(line: &str) -> Option<(u8, usize)> {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() && i < 3 && b[i] == b' ' {
        i += 1;
    }
    if i >= b.len() || (b[i] != b'`' && b[i] != b'~') {
        return None;
    }
    let c = b[i];
    let n = b[i..].iter().take_while(|&&x| x == c).count();
    (n >= 3).then_some((c, n))
}

fn closes_fence(line: &str, marker: u8, length: usize) -> bool {
    // (The trimmed line is the run alone: in bytes as in UTF-16 units, the run being ASCII.)
    fence_of(line).is_some_and(|(m, n)| m == marker && n >= length && line.trim().len() == n)
}

/// A line that starts a Markdown block of its own (a list item, a heading, a quote): source mode
/// has them one under another, a code span or a comment of the line above ends before it.
fn starts_block(line: &str) -> bool {
    let b = line.as_bytes();
    let mut i = b.iter().take_while(|&&c| c == b' ' || c == b'\t').count();
    let ends_marker = |at: usize| at == b.len() || b[at] == b' ' || b[at] == b'\t';
    match b.get(i) {
        Some(b'-' | b'*' | b'+') => ends_marker(i + 1),
        Some(b'#') => {
            let n = b[i..].iter().take_while(|&&c| c == b'#').count();
            n <= 6 && ends_marker(i + n)
        }
        Some(b'>') => true,
        Some(c) if c.is_ascii_digit() => {
            let n = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            i += n;
            n <= 9 && matches!(b.get(i), Some(b'.' | b')')) && ends_marker(i + 1)
        }
        _ => false,
    }
}

/// Where a whole-word match of `length` bytes would end: before the character typed last, which
/// has to end a word (and be all of the typing past the match); `None` otherwise.
fn word_end(text: &str, cursor: usize, typed: usize, length: usize) -> Option<usize> {
    let (last, boundary) = char_before(text, cursor)?;
    if is_word_char(last) || typed > length + boundary {
        return None;
    }
    Some(cursor - boundary)
}

/// No letter or digit right before `from`: a word starts there.
fn starts_word(text: &str, from: usize) -> bool {
    char_before(text, from).is_none_or(|(c, _)| !is_word_char(c))
}

/// `rule` matching the text typed before `cursor` (`typed` bytes), or `None`.
fn rule_match(text: &str, cursor: usize, typed: usize, rule: &InputRule) -> Option<InputRuleHit> {
    let m = rule.r#match.len();
    if m == 0 {
        return None;
    }
    let end = if rule.word {
        word_end(text, cursor, typed, m)?
    } else if typed > m {
        return None;
    } else {
        cursor
    };
    if end < m || text.get(end - m..end) != Some(rule.r#match.as_str()) {
        return None;
    }
    if rule.word && !starts_word(text, end - m) {
        return None;
    }
    Some(InputRuleHit {
        from: end - m,
        to: end,
        replace: rule.replace.clone(),
    })
}

// ---- where nothing is replaced (input_rule_protected) ------------------------------------------

/// The block-level state of the lines read so far: inside fenced code (its fence) or a `$$`
/// formula.
#[derive(Default)]
struct Lines {
    in_fence: bool,
    in_display: bool,
    fence_marker: u8,
    fence_length: usize,
}

/// A line before the caret's (it starts at `start`, the next one at `next`): the state after it;
/// `paragraph` moves to where a paragraph starts — after a blank line or a closing line, at a line
/// that starts a block of its own.
fn step_line(s: &mut Lines, line: &str, start: usize, next: usize, paragraph: &mut usize) {
    if s.in_fence {
        if closes_fence(line, s.fence_marker, s.fence_length) {
            s.in_fence = false;
            *paragraph = next;
        }
        return;
    }
    if s.in_display {
        if line.trim() == "$$" {
            s.in_display = false;
            *paragraph = next;
        }
        return;
    }
    if let Some((marker, length)) = fence_of(line) {
        *s = Lines {
            in_fence: true,
            in_display: false,
            fence_marker: marker,
            fence_length: length,
        };
    } else if line.trim() == "$$" {
        s.in_display = true;
    } else if line.trim().is_empty() {
        *paragraph = next;
    } else if starts_block(line) {
        *paragraph = start; // a list item, a heading or a quote: no code span reaches into it
    }
}

/// The caret's line in the state `s`: `None` inside fenced code or a `$$` formula (or on a
/// fence's own line: its info string), else where its paragraph starts.
fn caret_line(s: &Lines, line: &str, start: usize, paragraph: usize) -> Option<usize> {
    if s.in_fence || s.in_display || fence_of(line).is_some() || line.trim() == "$$" {
        return None;
    }
    Some(if starts_block(line) { start } else { paragraph })
}

/// Where the paragraph of the caret — at the end of `prefix` — starts, read line by line (fenced
/// code and `$$` formulas inside the text; code spans and formulas end at a blank line or a new
/// block); `None` when the caret is in fenced code or a `$$` formula.
fn paragraph_start(prefix: &str) -> Option<usize> {
    let mut lines = Lines::default();
    let mut paragraph = 0;
    let mut start = 0;
    while let Some(nl) = prefix[start..].find('\n') {
        let end = start + nl;
        step_line(
            &mut lines,
            &prefix[start..end],
            start,
            end + 1,
            &mut paragraph,
        );
        start = end + 1;
    }
    caret_line(&lines, &prefix[start..], start, paragraph)
}

/// A code span (one still open at the end too) or a `%%` comment open at the end of `para`.
fn in_code_span_or_comment(para: &str) -> bool {
    let b = para.as_bytes();
    let mut open_run = 0; // the backticks that opened the span the text is in
    let mut comment = false;
    let mut i = 0;
    while i < b.len() {
        if open_run == 0 && b[i] == b'\\' && b.get(i + 1) == Some(&b'`') {
            i += 1; // an escaped backtick
        } else if b[i] == b'`' {
            let n = b[i..].iter().take_while(|&&c| c == b'`').count();
            // Outside a span (and a comment) the run opens one, inside one the same count closes it.
            open_run = match open_run {
                0 if comment => 0,
                0 => n,
                open if open == n => 0,
                open => open,
            };
            i += n - 1;
        } else if open_run == 0 && b[i] == b'%' && b.get(i + 1) == Some(&b'%') {
            comment = !comment;
            i += 1;
        }
        i += 1;
    }
    open_run > 0 || comment
}

/// A formula around the end of `para`: one the text (`rest` after the caret) already closes, or
/// one opened before the caret that a `$` (`$$`) typed here would close (after a letter: a `$`
/// after a space closes nothing).
fn in_formula(para: &str, rest: &str) -> bool {
    let pos = para.len();
    [rest, "x$", "x$$"].iter().any(|after| {
        let text = format!("{para}{after}");
        find_math_spans(&mask_inline_code(&text))
            .iter()
            .any(|span| span.content_from <= pos && span.content_to > pos)
    })
}

/// A wiki link or embed not closed yet, or a Markdown link's destination still open.
fn in_link_target(masked: &str) -> bool {
    if let Some(wiki) = masked.rfind("[[")
        && !masked[wiki..].contains("]]")
    {
        return true;
    }
    masked
        .rfind("](")
        .is_some_and(|destination| !masked[destination..].contains(')'))
}

/// The word the text ends in is a URL (`https://…`, `www.…`, `<…`).
fn ends_in_url(masked: &str) -> bool {
    let word = masked
        .char_indices()
        .rev()
        .find(|&(_, c)| is_space(c))
        .map_or(0, |(i, c)| i + c.len_utf8());
    let token = &masked[word..];
    token.contains("://") || starts_with_ignoring_case(token, "www.") || token.starts_with('<')
}

/// The largest character boundary at or before `at` (clamped to the text).
fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The position `at` (bytes) of a block's text lies where nothing is replaced as it is typed —
/// judged by the text before it, as it is being typed: inside a code span (closed or still open),
/// a fenced code block or a `$$` display formula within the text, an inline formula, a `%%`
/// comment, a wiki link (`[[…`, `![[…`), a Markdown link's destination (`](…`) or a URL.
pub fn input_rule_protected(text: &str, at: usize) -> bool {
    let at = floor_boundary(text, at);
    let prefix = &text[..at];
    let Some(paragraph) = paragraph_start(prefix) else {
        return true; // fenced code or a `$$` formula
    };
    let para = &prefix[paragraph..];
    if in_code_span_or_comment(para) || in_formula(para, &text[at..]) {
        return true;
    }
    // Link targets and URLs (code spans blanked: a `[[` in code opens nothing).
    let masked = mask_inline_code(para);
    in_link_target(&masked) || ends_in_url(&masked)
}

/// [`input_rule_hit`]'s match alone, without asking whether the place is protected: source mode
/// matches on the caret's line (cheap at every keystroke) and asks [`source_input_rule_protected`]
/// of the whole text only when a rule matched.
pub fn input_rule_match(
    text: &str,
    cursor: usize,
    typed: usize,
    rules: &[InputRule],
) -> Option<InputRuleHit> {
    if rules.is_empty() || typed < 1 || cursor < typed || cursor > text.len() {
        return None;
    }
    // The longest match (in UTF-16 units, as the C++) wins; of equally long ones the rule declared
    // last.
    let mut best: Option<(InputRuleHit, usize)> = None;
    for rule in rules.iter().rev() {
        let length = utf16_len(&rule.r#match);
        if best.as_ref().is_some_and(|(_, best)| *best >= length) {
            continue;
        }
        if let Some(hit) = rule_match(text, cursor, typed, rule) {
            best = Some((hit, length));
        }
    }
    best.map(|(hit, _)| hit)
}

/// The rule that fires after `typed` bytes were typed (inserted) right before `cursor` in a
/// block's text `text`: the longest match ending at the caret (a later rule wins a tie); a `word`
/// rule when the character typed last ends a word (not a letter, a digit, a mark or `_`) and the
/// match starts one — that character stays after the replacement. Nothing fires when more was
/// typed than the match (a paste), and never inside code, math, a comment, a link's target or a
/// URL: [`input_rule_protected`].
pub fn input_rule_hit(
    text: &str,
    cursor: usize,
    typed: usize,
    rules: &[InputRule],
) -> Option<InputRuleHit> {
    let hit = input_rule_match(text, cursor, typed, rules)?;
    (!input_rule_protected(text, hit.from)).then_some(hit)
}

/// [`input_rule_protected`] over a page's whole Markdown source (source mode), and its
/// frontmatter (the YAML between the first `---` lines: no rule replaces there either).
pub fn source_input_rule_protected(source: &str, at: usize) -> bool {
    if find_frontmatter(source).is_some_and(|front| at < front.body_start) {
        return true;
    }
    input_rule_protected(source, at)
}
