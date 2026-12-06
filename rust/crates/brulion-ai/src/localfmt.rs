//! `ai::local` of `local.h` / `local.cpp`: how a request is written for a model on the device (its
//! chat format, as pieces of text and control tokens) and how its answer is read (the text, the
//! tools it calls).
//!
//! Notes come from anywhere (imports, sync), and a request carries them: what a note says must
//! never read as the conversation's structure. So a prompt is pieces, not one text: a control
//! token (the end of a turn, the start of a tool call) is a piece of its own, marked `special`,
//! and everything else — the user's words, a note, a tool's result — is text in which the same
//! letters are only letters. The runner keeps the two apart, in the prompt and in what the model
//! writes.

use std::collections::HashMap;

use brulion_qt::left;
use brulion_util::strings::utf16_len;

use crate::ai::{Message, Partial, Reply, Request, Tool};
use crate::localdetail::gbnf_literal;
use crate::{lfm3, localformats};

/// What marks a text [`shorten`] cut.
const CUT: &str = "\n[… cut: the model on this device cannot read more at once …]\n";
/// [`shorten`] leaves at least this much of a text.
const MIN_KEPT: i64 = 400;

/// A run of a prompt or of an answer: one of the model's control tokens (`special`: exactly one
/// token, e.g. "<|im_end|>"), plain text, in which nothing is a control token, or a picture (in a
/// prompt: `image` has its bytes and the text is empty).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Piece {
    pub text: String,
    pub special: bool,
    pub image: Vec<u8>,
    /// A control piece that is one token in some vocabularies only — the tags of tool calls and
    /// thoughts in the formats of a model of the user's own ("<tool_call>", "<think>": tokens of
    /// Qwen's vocabulary, plain letters of Llama's): its token where the vocabulary has one, else
    /// its letters (never an error, as a `special` piece the vocabulary lacks is).
    pub loose: bool,
}

impl Piece {
    /// A piece of plain text.
    pub fn text(text: &str) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// A control token.
    pub fn special(token: &str) -> Self {
        Self {
            text: token.into(),
            special: true,
            ..Self::default()
        }
    }

    /// A control token that is a token in some vocabularies only.
    pub fn loose(token: &str) -> Self {
        Self {
            text: token.into(),
            special: true,
            loose: true,
            ..Self::default()
        }
    }
}

/// Tool calls kept to the request's tools ([`tool_grammar`]): llama.cpp's GBNF, which the runner
/// applies from the first of its `triggers` on — free text and thoughts before a call stay free.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Grammar {
    /// The rules, "root" first. `<[@N]>` stands for `tags[N]`: the runner writes its token
    /// (`<[id]>`) where the vocabulary has it as one, else (a loose tag) its letters as a
    /// literal.
    pub rules: String,
    pub tags: Vec<Piece>,
    /// The tags (indexes into `tags`) the grammar starts with: a call begins.
    pub triggers: Vec<usize>,
}

impl Grammar {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// `local::Prompt`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Prompt {
    pub pieces: Vec<Piece>,
    /// Pieces `[0, stable)` are the system text and the tools: the same for every turn of a
    /// conversation and for the next question, so a runner keeps the model's state after them.
    pub stable: usize,
    /// The model thinks before it answers: its answer begins inside its thoughts.
    pub thinking: bool,
    /// Control tokens that end the answer besides the model's own end of turn: a model that
    /// starts another turn by itself has left its own.
    pub stops: Vec<String>,
    /// The runner puts the vocabulary's first token (BOS) before the pieces when its vocabulary
    /// asks for one: the formats that leave it to the tokenizer, as llama.cpp's templates do.
    pub bos: bool,
    /// The request's tools as a grammar ([`tool_grammar`]); empty: a request without tools.
    pub grammar: Grammar,
}

/// Is `format` one this build can write ("lfm3", "chatml", "chatml+think", "llama3", "gemma",
/// "phi3", "phi4", "mistral", "deepseek3", "deepseek3+think")?
pub fn knows_format(format: &str) -> bool {
    format == lfm3::FORMAT || localformats::knows_other_format(format)
}

/// The format of a model of the user's own, from its GGUF's chat template
/// (`tokenizer.chat_template`) as llama.cpp's own templates tell them apart, with "+think" where
/// the template has the model think first; an LFM model's own is "lfm3". Without a template, its
/// vocabulary's tags. "" when it is none of those this build writes.
pub fn detect_format(
    chat_template: &str,
    architecture: &str,
    vocabulary_tags: &[String],
) -> String {
    localformats::detect_format(chat_template, architecture, vocabulary_tags)
}

/// The family of a format, as people name it ("ChatML", "Llama 3", "Gemma" …; "" unknown).
pub fn format_name(format: &str) -> String {
    localformats::format_name(format)
}

/// The grammar that keeps a model's tool calls to `tools` (none: an empty grammar).
pub fn tool_grammar(format: &str, tools: &[Tool]) -> Grammar {
    if format == lfm3::FORMAT {
        return lfm3::grammar(tools);
    }
    if localformats::knows_other_format(format) {
        return localformats::other_grammar(format, tools);
    }
    Grammar::default()
}

/// A grammar as llama.cpp takes it for one vocabulary: its tags as their tokens (`<[id]>`) or — a
/// loose tag the vocabulary has no token for — as their letters, its triggers as those tokens or
/// as patterns of the letters (`[\s\S]*?(<tool_call>)[\s\S]*`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BoundGrammar {
    pub rules: String,
    pub trigger_tokens: Vec<i32>,
    pub trigger_patterns: Vec<String>,
}

/// `text` as a regular expression matching it (the letters that mean something there escaped).
fn regex_literal(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if ".^$|()*+?[]{}\\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `grammar` for a vocabulary whose tags are `tokens` (a tag's text → its token); `Err` with the
/// tag when one that is not loose is none of them — the file is not of the format's model. An
/// empty grammar binds to empty rules.
pub fn bind_grammar(
    grammar: &Grammar,
    tokens: &HashMap<String, i32>,
) -> Result<BoundGrammar, String> {
    let mut bound = BoundGrammar {
        rules: grammar.rules.clone(),
        ..BoundGrammar::default()
    };
    for (i, tag) in grammar.tags.iter().enumerate() {
        let token = tokens.get(&tag.text).copied().unwrap_or(-1);
        if token < 0 && !tag.loose {
            return Err(tag.text.clone());
        }
        let with = if token >= 0 {
            format!("<[{token}]>")
        } else {
            gbnf_literal(&tag.text)
        };
        bound.rules = bound.rules.replace(&format!("<[@{i}]>"), &with);
        if !grammar.triggers.contains(&i) {
            continue;
        }
        if token >= 0 {
            bound.trigger_tokens.push(token);
        } else {
            bound
                .trigger_patterns
                .push(format!("[\\s\\S]*?({})[\\s\\S]*", regex_literal(&tag.text)));
        }
    }
    Ok(bound)
}

/// Does the model think before answering this request? Unless its effort is "low".
pub fn thinks(request: &Request) -> bool {
    request.effort != "low"
}

/// Does `request` carry a picture?
pub fn has_images(request: &Request) -> bool {
    request.messages.iter().any(|m| !m.images.is_empty())
}

/// `request` as the model's prompt, ending where its answer starts. Texts go in unchanged:
/// fitting them into the model's context is [`shorten`]'s job. Pictures become pieces before
/// their message's text (a model that cannot see them: the caller refuses the request first).
pub fn prompt(format: &str, request: &Request) -> Prompt {
    if format == lfm3::FORMAT {
        let mut prompt = lfm3::prompt(request);
        prompt.grammar = lfm3::grammar(&request.tools);
        return prompt;
    }
    if localformats::knows_other_format(format) {
        return localformats::other_prompt(format, request);
    }
    Prompt::default()
}

/// The model's answer from what it generated after [`prompt`] of the same request, without the
/// token that ended its turn. `complete`: it ended the turn itself (false: it ran out of tokens,
/// so a half-written tool call is dropped and the stop reason is "length"). The reply's raw is an
/// OpenAI-style assistant message — content, reasoning_content, tool_calls with the arguments in
/// the order and the words the model wrote — which [`prompt`] writes back exactly.
pub fn reply(format: &str, generated: &[Piece], request: &Request, complete: bool) -> Reply {
    if format == lfm3::FORMAT {
        return lfm3::reply(generated, request, complete);
    }
    if localformats::knows_other_format(format) {
        return localformats::other_reply(format, generated, request, complete);
    }
    Reply::failed(format!("unknown model format \"{format}\""))
}

/// What the model has written so far of its answer (after [`prompt`] of `request`): its words
/// and its thoughts as [`reply`] would read them, without a tool call it is writing.
pub fn partial(format: &str, generated: &[Piece], request: &Request) -> Partial {
    if localformats::knows_other_format(format) {
        return localformats::other_partial(format, generated, request);
    }
    if format != lfm3::FORMAT {
        return Partial::default();
    }
    let written = lfm3::written(generated, request, false);
    // (A text in front of a call that is being written may be its start: the blank before it.)
    Partial {
        text: written.content.trim().to_string(),
        thoughts: written.thoughts.trim().to_string(),
        ..Partial::default()
    }
}

// ---- shorten --------------------------------------------------------------------------------------

/// The first `count` UTF-16 units of `text`, never half of a letter outside the basic plane.
fn left_of(text: &str, count: i64) -> &str {
    left(text, count.max(0) as usize)
}

/// The last `count` UTF-16 units of `text`, never half of a letter outside the basic plane.
fn right_of(text: &str, count: i64) -> &str {
    let size = utf16_len(text) as i64;
    let count = count.clamp(0, size);
    if count >= size {
        return text;
    }
    let skip = size - count;
    let mut offset = 0i64;
    for (at, c) in text.char_indices() {
        if offset >= skip {
            return &text[at..];
        }
        offset += c.len_utf16() as i64;
    }
    ""
}

/// A tool's result cut to `keep` characters: its end goes.
fn cut_end(text: &str, keep: i64) -> String {
    let text = text.strip_suffix(CUT).unwrap_or(text);
    format!("{}{CUT}", left_of(text, keep))
}

/// A message cut to `keep` characters: its middle goes (its start and its end — the question —
/// stay); a message cut before loses more around the same place.
fn cut_middle(text: &str, keep: i64) -> String {
    let Some(at) = text.find(CUT) else {
        let head = keep * 6 / 10;
        return format!(
            "{}{CUT}{}",
            left_of(text, head),
            right_of(text, keep - head)
        );
    };
    let head = &text[..at];
    let tail = &text[at + CUT.len()..];
    let total = (utf16_len(head) as i64 + utf16_len(tail) as i64).max(1);
    let kept_head = keep * utf16_len(head) as i64 / total;
    format!(
        "{}{CUT}{}",
        left_of(head, kept_head),
        right_of(tail, keep - kept_head)
    )
}

/// Takes about `chars` characters out of `request` so that it fits a small model's context: from
/// its longest texts first — a tool's result loses its end, a message its middle (its start and
/// its question stay) — each marked as cut. Returns how many characters went (0: nothing left to
/// cut; the system text, the tools and the model's own turns are never cut).
pub fn shorten(request: &mut Request, chars: i32) -> i32 {
    let chars = i64::from(chars);
    let cut_size = utf16_len(CUT) as i64;
    let mut removed = 0i64;
    while removed < chars {
        // The longest text that may go: a tool's result, or a message's own text.
        let mut longest: Option<(usize, Option<usize>, i64)> = None;
        for (mi, m) in request.messages.iter().enumerate() {
            for (ri, r) in m.results.iter().enumerate() {
                let size = utf16_len(&r.content) as i64;
                if longest.is_none_or(|(_, _, best)| size > best) {
                    longest = Some((mi, Some(ri), size));
                }
            }
            if is_plain(m) {
                let size = utf16_len(&m.content) as i64;
                if longest.is_none_or(|(_, _, best)| size > best) {
                    longest = Some((mi, None, size));
                }
            }
        }
        let Some((mi, ri, before)) = longest else {
            break;
        };
        let keep = MIN_KEPT.max(before - (chars - removed) - cut_size);
        if keep + cut_size >= before {
            break; // nothing long enough is left
        }
        let message = &mut request.messages[mi];
        let target = match ri {
            Some(ri) => &mut message.results[ri].content,
            None => &mut message.content,
        };
        let shorter = if ri.is_some() {
            cut_end(target, keep)
        } else {
            cut_middle(target, keep)
        };
        let after = utf16_len(&shorter) as i64;
        *target = shorter;
        if after >= before {
            break;
        }
        removed += before - after;
    }
    removed as i32
}

fn is_plain(m: &Message) -> bool {
    m.raw.is_empty() && m.results.is_empty()
}
