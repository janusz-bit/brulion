//! Spans of an input in which natural-language dates are never recognised (`dates/protect_p.h`):
//! URLs, e-mail addresses, wiki links and embeds, Markdown links, inline code, tags, dates that
//! already are canonical tokens ("📅 2026-10-15", "(@2026-10-15 09:00)", Logseq "SCHEDULED:
//! <2026-10-15 Thu 10:00 .+1w>"), recurrence rules ("🔁 co tydzień w sobotę") and property lines
//! ("termin:: 2026-10-15"). Callers strip a recognised phrase from the text, so a match inside
//! "https://blog.pl/2026/10/15/post" or "[[Spotkanie w piątek]]" would corrupt it.
//!
//! Every pattern is linear: repeated character classes stop at the next opening delimiter;
//! e-mail addresses are found by expanding around each '@'; a 🔁 rule is looked for in a bounded
//! window.

use std::sync::OnceLock;

use fancy_regex::Regex;

use brulion_text::unicode_regex;
use brulion_util::unicode::{is_letter_or_number, is_symbol_other};

use crate::recurrence::parse_recurrence;

fn patterns() -> &'static [Regex] {
    static LIST: OnceLock<Vec<Regex>> = OnceLock::new();
    LIST.get_or_init(|| {
        [
            // Bare URLs: "https://…", "mailto:…" and "www.…" up to the next whitespace.
            r"(?<![\p{L}\p{N}])(?:https?|ftp|file|mailto):[^\s<>]*",
            r"(?<![\p{L}\p{N}.])www\.[^\s<>]*",
            // Wiki links and embeds ("[[Page]]", "![[Page#^id]]", the tag form "#[[multi word]]").
            r"!?\[\[[^\[\]\n]*\]\]",
            // Markdown links and images: "[text](target)".
            r"!?\[[^\[\]\n]*\]\([^()\s]*\)",
            // Inline code.
            r"`[^`\n]*`",
            // Tags (SYNTAX §3): after the start, whitespace or "("; not all digits ("#1" is no tag).
            r"(?<![^\s(])#(?![\p{N}]+(?![\p{L}\p{N}_/-]))[\p{L}\p{N}_/-]+",
            // Canonical date tokens: 📅 ⏳ 🛫 ➕ ✅ ❌ ⏰ (⏰! alarm), optional " HH:mm".
            r"[\x{1F4C5}\x{23F3}\x{1F6EB}\x{2795}\x{2705}\x{274C}\x{23F0}]\x{FE0F}?!?[ \t]*[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ Tt][0-9]{1,2}:[0-9]{2})?",
            // The obsidian-reminder plugin: "(@2026-10-15 09:00)".
            r"\(@[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ Tt][0-9]{1,2}:[0-9]{2})?\)",
            // Logseq / org-mode timestamps (SYNTAX §5); inactive ones always with a weekday.
            r"<[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ \t][^<>\n]*)?>",
            r"\[[0-9]{4}-[0-9]{2}-[0-9]{2}[ \t][^\[\]\n]*\]",
            // Block and page property lines (SYNTAX §4): "termin:: 2026-10-15" ("std::sort" is no
            // property: "::" must be followed by whitespace or the line end).
            r"(?m)^[ \t]*(?:[-*+][ \t]+)?[a-z0-9_-]+::(?=[ \t\r\n]|\z)[^\r\n]*",
        ]
        .iter()
        .map(|p| unicode_regex(p))
        .collect()
    })
}

fn is_email_local_char(c: char) -> bool {
    is_letter_or_number(c) || matches!(c, '.' | '_' | '%' | '+' | '-')
}

fn is_email_domain_char(c: char) -> bool {
    is_letter_or_number(c) || matches!(c, '.' | '-')
}

/// Marks e-mail addresses ("jan.jutro@firma.pl"). Linear: expansions stop at the next '@'.
fn mark_emails(text: &str, mask: &mut [bool]) {
    for (at, _) in text.match_indices('@') {
        let local = text[..at].trim_end_matches(is_email_local_char);
        let start = local.len();
        let domain_len = text[at + 1..].len()
            - text[at + 1..]
                .trim_start_matches(is_email_domain_char)
                .len();
        // Trailing dots end the sentence, not the domain.
        let domain = text[at + 1..at + 1 + domain_len].trim_end_matches('.');
        let end = at + 1 + domain.len();
        // A domain needs a dot ("a@b" is no address).
        if start < at && domain.contains('.') {
            mask[start..end].fill(true);
        }
    }
}

/// The Obsidian Tasks recurrence signifier 🔁.
const REPEAT_MARK: &str = "\u{1F501}";
/// The longest rule looked at after 🔁 (in UTF-16 units, as the C++ counts) and its most words.
const MAX_RULE_LENGTH: usize = 200;
const MAX_RULE_WORDS: usize = 24;

/// A rule ends at a line break or at the next emoji (📅 ⏳ ✅ ⏰ 🔁 🔺 … are other task tokens):
/// any character outside the BMP (a surrogate pair in the C++) or of category So.
fn ends_recurrence_rule(c: char) -> bool {
    c == '\n' || c == '\r' || (c as u32) > 0xFFFF || is_symbol_other(c)
}

/// The ends (exclusive) of the words after a 🔁 that may still belong to its rule, shortest
/// first.
fn rule_word_ends(text: &str, rule_start: usize) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut units = 0;
    let mut chars = text[rule_start..].char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if units >= MAX_RULE_LENGTH || ends.len() >= MAX_RULE_WORDS {
            break;
        }
        units += c.len_utf16();
        if ends_recurrence_rule(c) {
            break;
        }
        if c.is_whitespace() {
            continue;
        }
        // A word cut off by the limit is no candidate ("every weekday" must not end as "every week").
        let word_ends = match chars.peek() {
            None => true,
            Some(&(_, next)) => next.is_whitespace() || ends_recurrence_rule(next),
        };
        if word_ends {
            ends.push(rule_start + i + c.len_utf8());
        }
    }
    ends
}

/// Marks "🔁 <rule>": the emoji plus the longest run of words after it that parses as a rule, so a
/// phrase typed after the rule stays findable ("🔁 co tydzień jutro" → "jutro").
fn mark_recurrence_rules(text: &str, mask: &mut [bool]) {
    for (at, _) in text.match_indices(REPEAT_MARK) {
        let rule_start = at + REPEAT_MARK.len();
        let ends = rule_word_ends(text, rule_start);
        let end = ends
            .iter()
            .rev()
            .find(|&&e| parse_recurrence(&text[rule_start..e]).is_some())
            .copied()
            .unwrap_or(rule_start);
        mask[at..end].fill(true);
    }
}

/// A mask over `folded` (text after `brulion_text::fold_key`): byte i is set when it belongs to
/// a URL, link, code span, tag, e-mail address, canonical date token, 🔁 rule or property line.
pub fn protected_mask(folded: &str) -> Vec<bool> {
    let mut mask = vec![false; folded.len()];
    for re in patterns() {
        for m in re.find_iter(folded) {
            let Ok(m) = m else { break };
            mask[m.start()..m.end()].fill(true);
        }
    }
    mark_emails(folded, &mut mask);
    mark_recurrence_rules(folded, &mut mask);
    mask
}
