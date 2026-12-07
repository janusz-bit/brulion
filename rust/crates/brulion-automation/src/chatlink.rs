//! Prompt links (`chatlink.h`, docs/UI.md "Automation", "AI chat"): `brulion://chat?prompt=…&
//! partner=…&page=…` opens a new conversation of the AI chat with the prompt in its field — never
//! sent: the user reads it and presses Send. A prompt comes from anywhere (a web page, a message,
//! a QR code), so what it cannot show is taken out before it is shown: zero-width characters,
//! bidirectional controls, Unicode tag characters (U+E0000…, which a model reads as ASCII though
//! nobody sees them), the variation selectors that hide bytes after an emoji, and every other
//! format character — and the view then says that the prompt had such characters, which may hide
//! instructions. A long prompt is cut at [`MAX_PROMPT_LENGTH`]. Pure.
//!
//! ```
//! use brulion_automation::{clean_prompt, chat_link_uri, MAX_PROMPT_LENGTH};
//! let p = clean_prompt("Podsumuj\u{200B} tę stronę", MAX_PROMPT_LENGTH);
//! assert_eq!((p.text.as_str(), p.hidden), ("Podsumuj tę stronę", 1));
//! assert_eq!(chat_link_uri("Co mam jutro?", "acp:claude", ""), "brulion://chat?prompt=Co%20mam%20jutro%3F&partner=acp%3Aclaude");
//! ```

use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::qt::{size, trimmed};
use crate::uri::{Action, Request, build_uri};

/// The longest prompt a link puts into the field (UTF-16 units, after the hidden characters are
/// taken out); the rest is left out.
pub const MAX_PROMPT_LENGTH: usize = 8000;

/// A prompt as a link gives it to the chat.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanedPrompt {
    /// Without the hidden characters, line breaks as "\n", cut at the limit.
    pub text: String,
    /// How many hidden characters were taken out.
    pub hidden: usize,
    /// It was longer than the limit.
    pub capped: bool,
}

const ZERO_WIDTH_JOINER: u32 = 0x200D;

fn is_variation_selector(code: u32) -> bool {
    (0xFE00..=0xFE0F).contains(&code) || (0xE0100..=0xE01EF).contains(&code)
}

/// A character an emoji sequence is made of (pictographs, dingbats, arrows and the like): a
/// zero-width joiner between two of them is the emoji's own (a family: man, ZWJ, woman, ZWJ,
/// girl), not something hidden.
fn is_emoji_like(code: u32) -> bool {
    code >= 0x1F000
        || (0x2190..=0x2BFF).contains(&code)
        || (0x2300..=0x23FF).contains(&code)
        || matches!(
            code,
            0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x3030 | 0x303D | 0x3297 | 0x3299
        )
}

/// `code` is a character a reader does not see but a model may read: a format character (Unicode
/// category Cf: zero-width space, joiners, word joiner, soft hyphen, bidirectional marks and
/// controls, the invisible operators, the byte order mark, interlinear annotations, tag
/// characters), a variation selector (U+FE00–U+FE0F, U+E0100–U+E01EF) or a Hangul filler. A
/// zero-width joiner between two emoji and one variation selector right after a visible
/// character stay (an emoji's own sequence: [`clean_prompt`]).
pub fn is_hidden_character(code: u32) -> bool {
    if is_variation_selector(code) {
        return true;
    }
    // Hangul fillers: letters that draw nothing.
    if matches!(code, 0x115F | 0x1160 | 0x3164 | 0xFFA0) {
        return true;
    }
    char::from_u32(code).is_some_and(|c| c.general_category() == GeneralCategory::Format)
}

/// `prompt` without its hidden characters (but a zero-width joiner between two emoji, and a
/// single U+FE0E/U+FE0F after a visible character), line and paragraph separators as "\n",
/// whitespace around it trimmed, cut at `limit` UTF-16 units (never inside a surrogate pair).
pub fn clean_prompt(prompt: &str, limit: usize) -> CleanedPrompt {
    let codes: Vec<u32> = prompt.chars().map(u32::from).collect();
    let mut out = CleanedPrompt::default();
    let mut kept: Vec<u32> = Vec::with_capacity(codes.len());
    for (i, &code) in codes.iter().enumerate() {
        if code == 0x2028 || code == 0x2029 {
            // Line and paragraph separators: a line break.
            kept.push(u32::from('\n'));
            continue;
        }
        if !is_hidden_character(code) {
            kept.push(code);
            continue;
        }
        let before = kept.last().copied().unwrap_or(0);
        // One text or emoji presentation selector after a visible character: the emoji's own.
        if (code == 0xFE0E || code == 0xFE0F)
            && before != 0
            && !is_hidden_character(before)
            && !char::from_u32(before).is_some_and(brulion_util::unicode::is_space)
        {
            kept.push(code);
            continue;
        }
        // A joiner between two emoji (the one before may end in its presentation selector).
        if code == ZERO_WIDTH_JOINER && codes.get(i + 1).is_some_and(|&next| is_emoji_like(next)) {
            let base = if before == 0xFE0F && kept.len() > 1 {
                kept[kept.len() - 2]
            } else {
                before
            };
            if is_emoji_like(base) {
                kept.push(code);
                continue;
            }
        }
        out.hidden += 1;
    }
    let text: String = kept.iter().filter_map(|&c| char::from_u32(c)).collect();
    let text = trimmed(&text);
    if size(text) > limit {
        out.text = crate::qt::left(text, limit).to_owned();
        out.capped = true;
    } else {
        out.text = text.to_owned();
    }
    out
}

/// The prompt link of `prompt` — "brulion://chat?prompt=…" with `partner` (who answers:
/// "acp:claude", an extension's "id/command"; "" the default) and `page` (the page the
/// conversation is about) when given. The prompt is cleaned and capped first, as the app reads it.
pub fn chat_link_uri(prompt: &str, partner: &str, page: &str) -> String {
    let mut request = Request {
        action: Action::Chat,
        ..Request::default()
    };
    let text = clean_prompt(prompt, MAX_PROMPT_LENGTH).text;
    if !text.is_empty() {
        request.params.push(("prompt".into(), text));
    }
    let who = clean_prompt(partner, 200).text;
    if !who.is_empty() {
        request.params.push(("partner".into(), who));
    }
    let about = clean_prompt(page, 500).text;
    if !about.is_empty() {
        request.params.push(("page".into(), about));
    }
    build_uri(&request)
}
