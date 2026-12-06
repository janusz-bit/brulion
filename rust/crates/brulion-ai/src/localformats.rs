//! The chat formats of a model of the user's own (`localformats.cpp`; LFM3's own is
//! [`crate::lfm3`]): the turns as llama.cpp's built-in templates write them and tool calls in the
//! Hermes convention as Qwen's templates describe it: the tools as JSON schemas in the system
//! text, a call as `<tool_call>{"name": …, "arguments": …}</tool_call>`, its results as
//! `<tool_response>` in a user's turn. Thoughts as `<think>…</think>`.
//!
//! The turn tokens are control tokens of the model's vocabulary (a `special` piece: one token,
//! else the file is not of the format detected). The tags of calls and thoughts are tokens in
//! some vocabularies only (Qwen's) and letters in others (Llama's): `loose` pieces in the prompt,
//! and in what the model writes either — so the answer is read from its letters, a tag's token
//! included. A note's text is never read as a tag: it is a text piece, tokenized as letters.

use std::sync::OnceLock;

use brulion_qtjson::{JsonFormat, Object, Value as Json, parse, to_json};
use regex::Regex;

use crate::ai::{Message, Partial, Reply, Request, Tool, ToolCall, object_to_map};
use crate::lfm3::function_call;
use crate::localdetail::{
    Call, Turn, Writer, arguments_rule, gbnf_literal, json_rules, json_text, last_question,
    ordered_members, spaced_json, turn_of,
};
use crate::localfmt::{Grammar, Piece, Prompt, thinks};

const THINK: &str = "<think>";
const THINK_END: &str = "</think>";
const TOOLS: &str = "<tools>";
const TOOLS_END: &str = "</tools>";
const CALL: &str = "<tool_call>";
const CALL_END: &str = "</tool_call>";
const RESPONSE: &str = "<tool_response>";
const RESPONSE_END: &str = "</tool_response>";
const THINK_SUFFIX: &str = "+think";

/// A format's family ("chatml" of "chatml+think") and whether its model thinks first.
struct Kind<'a> {
    family: &'a str,
    thinks: bool,
}

fn kind_of(format: &str) -> Kind<'_> {
    match format.strip_suffix(THINK_SUFFIX) {
        Some(family) => Kind {
            family,
            thinks: true,
        },
        None => Kind {
            family: format,
            thinks: false,
        },
    }
}

const FAMILIES: [&str; 7] = [
    "chatml",
    "phi4",
    "llama3",
    "gemma",
    "phi3",
    "mistral",
    "deepseek3",
];

/// Families whose model may think (a "+think" format): their templates have the `<think>` block.
fn can_think(family: &str) -> bool {
    family == "chatml" || family == "deepseek3"
}

/// The words of the Hermes convention after the system text (Qwen3's template, verbatim).
const TOOLS_INTRO: &str = "# Tools\n\nYou may call one or more functions to assist with the user query.\n\nYou are provided with function signatures within ";
const TOOLS_MIDDLE: &str = " XML tags:\n";
const CALLS_INTRO: &str =
    "\n\nFor each function call, return a json object with function name and arguments within ";
const CALLS_EXAMPLE: &str = "\n{\"name\": <function-name>, \"arguments\": <args-json-object>}\n";

/// The tools as the Hermes convention lists them: the introduction, a JSON line per tool, how a
/// call is written. After the system text and a blank line (none without one).
fn write_tools(out: &mut Writer, system: &str, tools: &[Tool]) {
    if !system.is_empty() {
        out.text(&format!("{system}\n\n"));
    }
    out.text(TOOLS_INTRO);
    out.loose_tag(TOOLS);
    out.loose_tag(TOOLS_END);
    out.text(TOOLS_MIDDLE);
    out.loose_tag(TOOLS);
    for tool in tools {
        out.text(&format!(
            "\n{{\"type\": \"function\", \"function\": {{\"name\": {}, \"description\": {}, \"parameters\": {}}}}}",
            json_text(&tool.name),
            json_text(&tool.description),
            spaced_json(&Json::Object(tool.schema.clone()))
        ));
    }
    out.text("\n");
    out.loose_tag(TOOLS_END);
    out.text(CALLS_INTRO);
    out.loose_tag(CALL);
    out.loose_tag(CALL_END);
    out.text(TOOLS_MIDDLE);
    out.loose_tag(CALL);
    out.text(CALLS_EXAMPLE);
    out.loose_tag(CALL_END);
}

/// An assistant's tool calls as the Hermes convention writes them (Qwen3's template): each on
/// its own lines, after a line break when something comes before it.
fn write_calls(out: &mut Writer, turn: &Turn) {
    for (c, call) in turn.calls.iter().enumerate() {
        if c > 0 || !turn.content.is_empty() {
            out.text("\n");
        }
        out.loose_tag(CALL);
        let arguments = if call.arguments.trim().is_empty() {
            "{}"
        } else {
            &call.arguments
        };
        out.text(&format!(
            "\n{{\"name\": \"{}\", \"arguments\": {arguments}}}\n",
            call.name
        ));
        out.loose_tag(CALL_END);
    }
}

/// A turn's thoughts as Qwen3's template keeps them (in the turns after the last question).
fn write_thoughts(out: &mut Writer, thoughts: &str) {
    out.loose_tag(THINK);
    let inner = thoughts.trim_start_matches('\n').trim_end_matches('\n');
    out.text(&format!("\n{inner}\n"));
    out.loose_tag(THINK_END);
    out.text("\n\n");
}

/// A message of tool results, in the order of the calls they answer: each as `<tool_response>`
/// lines (`line_first`: a line break before the first one too).
fn write_results(out: &mut Writer, m: &Message, call_ids: &[String], line_first: bool) {
    let mut results = m.results.clone();
    let size = call_ids.len();
    results.sort_by_key(|r| call_ids.iter().position(|id| *id == r.id).unwrap_or(size));
    for (i, result) in results.iter().enumerate() {
        if i > 0 || line_first {
            out.text("\n");
        }
        out.loose_tag(RESPONSE);
        let content = if result.is_error {
            format!("Error: {}", result.content)
        } else {
            result.content.clone()
        };
        out.text(&format!("\n{content}\n"));
        out.loose_tag(RESPONSE_END);
    }
}

// ---- The families ----------------------------------------------------------------------------

/// The body of a turn of `m` (no turn tokens): a user's pictures and words, an assistant's words
/// (with its thoughts after the last question) and calls, or tool results. `trim`: the family's
/// template trims a message (Llama 3, Gemma).
fn write_body(
    out: &mut Writer,
    m: &Message,
    index: usize,
    last_user: Option<usize>,
    call_ids: &[String],
    trim: bool,
    results_line_first: bool,
) {
    if m.role == "assistant" {
        let mut turn = turn_of(m);
        if turn.thought
            && last_user.is_none_or(|last| index > last)
            && !turn.thoughts.trim().is_empty()
        {
            write_thoughts(out, &turn.thoughts);
            turn.content = turn.content.trim_start_matches('\n').to_string();
        }
        out.text(if trim {
            turn.content.trim()
        } else {
            &turn.content
        });
        write_calls(out, &turn);
    } else if !m.results.is_empty() {
        write_results(out, m, call_ids, results_line_first);
    } else {
        for image in &m.images {
            out.image(&image.data);
        }
        out.text(if trim { m.content.trim() } else { &m.content });
    }
}

/// The calls' ids of an assistant's message (results that follow are put in their order).
fn call_ids_of(m: &Message) -> Vec<String> {
    turn_of(m).calls.into_iter().map(|c| c.id).collect()
}

/// ChatML (Qwen, SmolLM, Hermes …) and Phi-4's variant of it.
fn chatml_prompt(request: &Request, thinking_model: bool, phi4: bool) -> Prompt {
    let start = "<|im_start|>";
    let end = "<|im_end|>";
    let sep = "<|im_sep|>";
    let mut prompt = Prompt {
        bos: true,
        stops: vec![start.into()],
        ..Prompt::default()
    };
    let mut out = Writer::new();
    let open = |out: &mut Writer, role: &str| {
        out.tag(start);
        if phi4 {
            out.text(role);
            out.tag(sep);
        } else {
            out.text(&format!("{role}\n"));
        }
    };
    let close = |out: &mut Writer| {
        out.tag(end);
        if !phi4 {
            out.text("\n");
        }
    };
    if !request.tools.is_empty() {
        open(&mut out, "system");
        write_tools(&mut out, &request.system, &request.tools);
        close(&mut out);
    } else if !request.system.is_empty() {
        open(&mut out, "system");
        out.text(&request.system);
        close(&mut out);
    }
    prompt.stable = out.size();

    let last_user = last_question(request);
    let mut call_ids: Vec<String> = Vec::new();
    for (i, m) in request.messages.iter().enumerate() {
        if m.role == "assistant" {
            open(&mut out, "assistant");
            write_body(&mut out, m, i, last_user, &call_ids, false, false);
            close(&mut out);
            call_ids = call_ids_of(m);
        } else if !m.results.is_empty() {
            // (Qwen3: "<|im_start|>user" and each response on lines of its own.)
            out.tag(start);
            out.text("user");
            if phi4 {
                out.tag(sep);
            }
            write_body(&mut out, m, i, last_user, &call_ids, false, !phi4);
            close(&mut out);
        } else {
            open(&mut out, "user");
            write_body(&mut out, m, i, last_user, &call_ids, false, false);
            close(&mut out);
        }
    }
    open(&mut out, "assistant");
    // A model that thinks unless told not to (Qwen3's enable_thinking): an empty block tells it.
    if thinking_model && !thinks(request) {
        out.loose_tag(THINK);
        out.text("\n\n");
        out.loose_tag(THINK_END);
        out.text("\n\n");
    }
    prompt.pieces = out.pieces();
    prompt
}

/// Llama 3 (3.0 … 3.3): headers with the role, each message trimmed.
fn llama3_prompt(request: &Request) -> Prompt {
    let header = "<|start_header_id|>";
    let header_end = "<|end_header_id|>";
    let end = "<|eot_id|>";
    let mut prompt = Prompt {
        bos: true,
        stops: vec![header.into()],
        ..Prompt::default()
    };
    let mut out = Writer::new();
    let open = |out: &mut Writer, role: &str| {
        out.tag(header);
        out.text(role);
        out.tag(header_end);
        out.text("\n\n");
    };
    if !request.tools.is_empty() || !request.system.is_empty() {
        open(&mut out, "system");
        if request.tools.is_empty() {
            out.text(request.system.trim());
        } else {
            write_tools(&mut out, request.system.trim(), &request.tools);
        }
        out.tag(end);
    }
    prompt.stable = out.size();
    let last_user = last_question(request);
    let mut call_ids: Vec<String> = Vec::new();
    for (i, m) in request.messages.iter().enumerate() {
        open(
            &mut out,
            if m.role == "assistant" {
                "assistant"
            } else {
                "user"
            },
        );
        write_body(&mut out, m, i, last_user, &call_ids, true, false);
        out.tag(end);
        if m.role == "assistant" {
            call_ids = call_ids_of(m);
        }
    }
    open(&mut out, "assistant");
    prompt.pieces = out.pieces();
    prompt
}

/// Gemma (2, 3): no system turn — its text goes before the first user's message —, the
/// assistant is "model", each message trimmed.
fn gemma_prompt(request: &Request) -> Prompt {
    let start = "<start_of_turn>";
    let end = "<end_of_turn>";
    let mut prompt = Prompt {
        bos: true,
        stops: vec![start.into()],
        ..Prompt::default()
    };
    let mut out = Writer::new();
    let mut system_due = !request.tools.is_empty() || !request.system.is_empty();
    let last_user = last_question(request);
    let mut call_ids: Vec<String> = Vec::new();
    for (i, m) in request.messages.iter().enumerate() {
        let assistant = m.role == "assistant";
        out.tag(start);
        out.text(if assistant { "model\n" } else { "user\n" });
        if system_due && !assistant {
            if request.tools.is_empty() {
                out.text(request.system.trim());
            } else {
                write_tools(&mut out, request.system.trim(), &request.tools);
            }
            out.text("\n\n");
            // (The system text and the tools are the stable start: a piece of their own, so the
            // runner can keep the model's state after them.)
            out.split();
            prompt.stable = out.size();
            system_due = false;
        }
        write_body(&mut out, m, i, last_user, &call_ids, true, false);
        out.tag(end);
        out.text("\n");
        if assistant {
            call_ids = call_ids_of(m);
        }
    }
    out.tag(start);
    out.text("model\n");
    prompt.pieces = out.pieces();
    prompt
}

/// Phi-3 (3, 3.5): a token per role, a line after it.
fn phi3_prompt(request: &Request) -> Prompt {
    let end = "<|end|>";
    let mut prompt = Prompt {
        bos: true,
        stops: vec!["<|user|>".into(), "<|system|>".into()],
        ..Prompt::default()
    };
    let mut out = Writer::new();
    let open = |out: &mut Writer, role: &str| {
        out.tag(&format!("<|{role}|>"));
        out.text("\n");
    };
    let close = |out: &mut Writer| {
        out.tag(end);
        out.text("\n");
    };
    if !request.tools.is_empty() || !request.system.is_empty() {
        open(&mut out, "system");
        if request.tools.is_empty() {
            out.text(&request.system);
        } else {
            write_tools(&mut out, &request.system, &request.tools);
        }
        close(&mut out);
    }
    prompt.stable = out.size();
    let last_user = last_question(request);
    let mut call_ids: Vec<String> = Vec::new();
    for (i, m) in request.messages.iter().enumerate() {
        open(
            &mut out,
            if m.role == "assistant" {
                "assistant"
            } else {
                "user"
            },
        );
        write_body(&mut out, m, i, last_user, &call_ids, false, false);
        close(&mut out);
        if m.role == "assistant" {
            call_ids = call_ids_of(m);
        }
    }
    open(&mut out, "assistant");
    prompt.pieces = out.pieces();
    prompt
}

/// Mistral's v7 template (Mistral Small 3, Ministral …), as llama.cpp writes it: a space after
/// each opening tag, an assistant's turn ended with `</s>`.
fn mistral_prompt(request: &Request) -> Prompt {
    let mut prompt = Prompt {
        bos: true,
        stops: vec!["[INST]".into()],
        ..Prompt::default()
    };
    let mut out = Writer::new();
    if !request.tools.is_empty() || !request.system.is_empty() {
        out.tag("[SYSTEM_PROMPT]");
        out.text(" ");
        if request.tools.is_empty() {
            out.text(&request.system);
        } else {
            write_tools(&mut out, &request.system, &request.tools);
        }
        out.tag("[/SYSTEM_PROMPT]");
    }
    prompt.stable = out.size();
    let last_user = last_question(request);
    let mut call_ids: Vec<String> = Vec::new();
    for (i, m) in request.messages.iter().enumerate() {
        if m.role == "assistant" {
            out.text(" ");
            write_body(&mut out, m, i, last_user, &call_ids, false, false);
            out.tag("</s>");
            call_ids = call_ids_of(m);
        } else {
            out.tag("[INST]");
            out.text(" ");
            write_body(&mut out, m, i, last_user, &call_ids, false, false);
            out.tag("[/INST]");
        }
    }
    prompt.pieces = out.pieces();
    prompt
}

/// DeepSeek V3 and R1 (its distilled Qwen and Llama models too): the system text first, then a
/// token for each side; R1 thinks in a `<think>` block the prompt opens.
fn deepseek_prompt(request: &Request, thinking_model: bool) -> Prompt {
    let user = "<｜User｜>";
    let assistant = "<｜Assistant｜>";
    let end = "<｜end▁of▁sentence｜>";
    let mut prompt = Prompt {
        bos: true,
        stops: vec![user.into()],
        ..Prompt::default()
    };
    let mut out = Writer::new();
    if !request.tools.is_empty() || !request.system.is_empty() {
        if request.tools.is_empty() {
            out.text(&request.system);
        } else {
            write_tools(&mut out, &request.system, &request.tools);
        }
        out.text("\n\n");
    }
    prompt.stable = out.size();
    let mut call_ids: Vec<String> = Vec::new();
    let past_end = Some(request.messages.len());
    for (i, m) in request.messages.iter().enumerate() {
        if m.role == "assistant" {
            out.tag(assistant);
            // (R1's template drops every turn's thoughts.)
            write_body(&mut out, m, i, past_end, &call_ids, false, false);
            out.tag(end);
            call_ids = call_ids_of(m);
        } else {
            out.tag(user);
            write_body(&mut out, m, i, past_end, &call_ids, false, false);
        }
    }
    out.tag(assistant);
    if thinking_model {
        out.loose_tag(THINK);
        if thinks(request) {
            out.text("\n");
            prompt.thinking = true; // (the answer begins inside its thoughts)
        } else {
            out.text("\n\n");
            out.loose_tag(THINK_END);
            out.text("\n\n");
        }
    }
    prompt.pieces = out.pieces();
    prompt
}

// ---- What the model wrote --------------------------------------------------------------------

#[derive(Debug, Default)]
struct Written {
    /// The model may have thought (a "+think" format).
    thinking: bool,
    thoughts: String,
    content: String,
    calls: Vec<Call>,
}

fn head_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^<function=([^>\n]+)>").expect("a valid pattern"))
}

fn parameter_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"<parameter=([^>\n]+)>\n?([\s\S]*?)\n?</parameter>").expect("a valid pattern")
    })
}

/// A call's body in the Hermes convention: `{"name": …, "arguments": {…}}` (also "parameters",
/// the arguments as a text of JSON, a ```json fence around it) — or as LFM3 and Qwen3.5 write
/// one, `<function=name>` with `<parameter=key>` lines.
fn call_of(body: &str) -> Option<Call> {
    let mut text = body.trim().to_string();
    if text.starts_with("```") {
        text = match text.find('\n') {
            Some(line) => text[line + 1..].to_string(),
            None => String::new(),
        };
        if let Some(rest) = text.strip_suffix("```") {
            text = rest.to_string();
        }
        text = text.trim().to_string();
    }
    let mut call = Call::default();
    if text.starts_with("<function=") {
        let name = head_regex().captures(&text)?;
        call.name = name[1].trim().to_string();
        let mut arguments = Object::new();
        for p in parameter_regex().captures_iter(&text) {
            let key = p[1].trim().to_string();
            arguments.insert(key.as_str(), &p[2]);
            call.parameters.push((key, p[2].to_string()));
        }
        call.arguments = to_json(&Json::Object(arguments), JsonFormat::Compact);
        return if call.name.is_empty() {
            None
        } else {
            Some(call)
        };
    }
    let open = text.find('{')?;
    let close = text.rfind('}')?;
    if close <= open {
        return None;
    }
    let text = &text[open..=close];
    let members = ordered_members(text);
    let mut arguments: Option<String> = None;
    let mut named = false;
    for (key, value) in members {
        if key == "name" && !named {
            call.name = value.trim().to_string();
            named = true;
        } else if (key == "arguments" || key == "parameters") && arguments.is_none() {
            arguments = Some(value);
        }
    }
    if call.name.is_empty() {
        return None;
    }
    let mut arguments = arguments.unwrap_or_default();
    if !matches!(parse(arguments.as_bytes()), Ok(Json::Object(_))) {
        arguments = "{}".into(); // (none, or no object: the tool says what it lacks)
    }
    call.parameters = ordered_members(&arguments);
    call.arguments = arguments;
    Some(call)
}

/// Is `text` a tool call written without its tags — a JSON object naming one of `tools`, as
/// Llama 3 writes them unasked?
fn bare_call(text: &str, tools: &[Tool]) -> Option<Call> {
    let t = text.trim();
    if !t.starts_with('{') || !t.ends_with('}') {
        return None;
    }
    let Ok(Json::Object(object)) = parse(t.as_bytes()) else {
        return None;
    };
    let name = object.value("name").to_qstring();
    let known = tools.iter().any(|tool| tool.name == name);
    if !known || !(object.value("arguments").is_object() || object.value("parameters").is_object())
    {
        return None;
    }
    call_of(t)
}

/// Is the end of `text` the start of `tag` (a tag being written)? How many of its letters.
fn tag_start(text: &str, tag: &str) -> usize {
    let max = text.len().min(tag.len() - 1);
    (1..=max)
        .rev()
        .find(|&n| text.as_bytes().ends_with(&tag.as_bytes()[..n]))
        .unwrap_or(0)
}

fn written(
    format: &str,
    generated: &[Piece],
    request: &Request,
    complete: bool,
    partial: bool,
) -> Written {
    let kind = kind_of(format);
    let all: String = generated.iter().map(|p| p.text.as_str()).collect();

    let mut out = Written {
        thinking: kind.thinks,
        ..Written::default()
    };
    let mut pos = 0usize;
    // Its thoughts: from the start (a prompt that opened them) or from a <think> it writes first.
    let mut in_thoughts = kind.thinks && kind.family == "deepseek3" && thinks(request);
    if !in_thoughts {
        let at = all.len() - all.trim_start().len();
        if all[at..].starts_with(THINK) {
            in_thoughts = true;
            pos = at + THINK.len();
        } else if partial && tag_start(&all[at..], THINK) == all.len() - at && at < all.len() {
            return out; // (its first letters may be the tag)
        }
    }
    if in_thoughts {
        let Some(end) = all[pos..].find(THINK_END).map(|e| e + pos) else {
            let mut thoughts = all[pos..].to_string();
            if partial {
                let cut = tag_start(&thoughts, THINK_END);
                thoughts.truncate(thoughts.len() - cut);
            }
            if complete && !partial {
                out.content = thoughts; // (it never left its thoughts: what it wrote is the answer)
            } else {
                out.thoughts = thoughts;
            }
            return out;
        };
        out.thoughts = all[pos..end].to_string();
        out.thinking = true;
        pos = end + THINK_END.len();
    }

    let mut rest = all[pos..].to_string();
    let mut content = String::new();
    loop {
        let Some(at) = rest.find(CALL) else {
            if partial {
                let cut = tag_start(&rest, CALL);
                rest.truncate(rest.len() - cut);
            }
            if out.calls.is_empty() || !rest.trim().is_empty() {
                content.push_str(&rest);
            }
            break;
        };
        if out.calls.is_empty() || !rest[..at].trim().is_empty() {
            content.push_str(&rest[..at]);
        }
        if partial {
            break; // (a call being written: not shown)
        }
        let body_start = at + CALL.len();
        let end = rest[body_start..].find(CALL_END).map(|e| e + body_start);
        let body;
        match end {
            None => {
                if !complete {
                    break; // cut off inside the call: not a call
                }
                body = rest[body_start..].to_string(); // (it ended its turn without the closing tag)
                rest.clear();
            }
            Some(end) => {
                body = rest[body_start..end].to_string();
                rest = rest[end + CALL_END.len()..].to_string();
            }
        }
        if let Some(call) = call_of(&body) {
            out.calls.push(call);
        }
        if end.is_none() {
            break;
        }
    }
    if !partial
        && out.calls.is_empty()
        && let Some(call) = bare_call(&content, &request.tools)
    {
        out.calls.push(call);
        content.clear();
    }
    out.content = content;
    out
}

// ---- The grammar ------------------------------------------------------------------------------

pub fn other_grammar(_format: &str, tools: &[Tool]) -> Grammar {
    // (Every other format writes its calls the same way.)
    let mut grammar = Grammar::default();
    if tools.is_empty() {
        return grammar;
    }
    grammar.tags = vec![Piece::loose(CALL), Piece::loose(CALL_END)];
    grammar.triggers = vec![0];
    let mut names: Vec<String> = Vec::new();
    let mut tool_rules: Vec<String> = Vec::new();
    for (i, tool) in tools.iter().enumerate() {
        let prefix = format!("t{i}");
        let mut own: Vec<String> = Vec::new();
        let arguments = arguments_rule(tool, &prefix, &mut own);
        names.push(prefix.clone());
        // (Each tool: its name with its arguments, then their rules.)
        tool_rules.push(format!(
            "{prefix} ::= {} ws \",\" ws \"\\\"arguments\\\"\" ws \":\" ws {arguments}",
            gbnf_literal(&json_text(&tool.name))
        ));
        tool_rules.extend(own);
    }
    let mut rules: Vec<String> = Vec::new();
    rules.push("root ::= call ( ws call )*".into());
    rules.push(format!(
        "call ::= <[@0]> ws \"{{\" ws \"\\\"name\\\"\" ws \":\" ws ( {} ) ws \"}}\" ws <[@1]>",
        names.join(" | ")
    ));
    rules.extend(tool_rules);
    rules.extend(json_rules());
    grammar.rules = format!("{}\n", rules.join("\n"));
    grammar
}

pub fn knows_other_format(format: &str) -> bool {
    let kind = kind_of(format);
    FAMILIES.contains(&kind.family) && (!kind.thinks || can_think(kind.family))
}

pub fn other_prompt(format: &str, request: &Request) -> Prompt {
    let kind = kind_of(format);
    let mut prompt = match kind.family {
        "chatml" => chatml_prompt(request, kind.thinks, false),
        "phi4" => chatml_prompt(request, false, true),
        "llama3" => llama3_prompt(request),
        "gemma" => gemma_prompt(request),
        "phi3" => phi3_prompt(request),
        "mistral" => mistral_prompt(request),
        "deepseek3" => deepseek_prompt(request, kind.thinks),
        _ => return Prompt::default(),
    };
    prompt.grammar = other_grammar(format, &request.tools);
    prompt
}

pub fn other_reply(format: &str, generated: &[Piece], request: &Request, complete: bool) -> Reply {
    let w = written(format, generated, request, complete, false);
    let stop_reason = if !w.calls.is_empty() {
        "tool_calls"
    } else if complete {
        "stop"
    } else {
        "length"
    };
    let mut reply = Reply {
        ok: true,
        text: w.content.trim().to_string(),
        thoughts: w.thoughts.trim().to_string(),
        stop_reason: stop_reason.into(),
        ..Reply::default()
    };
    let mut raw_calls: Vec<Json> = Vec::new();
    for (c, call) in w.calls.iter().enumerate() {
        let id = format!("call_{}_{}", request.messages.len(), c + 1);
        let input = match parse(call.arguments.as_bytes()) {
            Ok(Json::Object(object)) => object_to_map(&object),
            _ => Default::default(),
        };
        reply.tool_calls.push(ToolCall {
            id: id.clone(),
            name: call.name.clone(),
            input,
        });
        raw_calls.push(function_call(&id, &call.name, &call.arguments));
    }
    let mut raw = Object::new();
    raw.insert("role", "assistant");
    raw.insert("content", w.content.as_str());
    if w.thinking || !w.thoughts.is_empty() {
        raw.insert("reasoning_content", w.thoughts.as_str());
    }
    if !raw_calls.is_empty() {
        raw.insert("tool_calls", Json::Array(raw_calls));
    }
    reply.raw = to_json(&Json::Object(raw), JsonFormat::Compact).into_bytes();
    reply
}

pub fn other_partial(format: &str, generated: &[Piece], request: &Request) -> Partial {
    let w = written(format, generated, request, false, true);
    Partial {
        text: w.content.trim().to_string(),
        thoughts: w.thoughts.trim().to_string(),
        ..Partial::default()
    }
}

pub fn detect_format(
    chat_template: &str,
    architecture: &str,
    vocabulary_tags: &[String],
) -> String {
    let has = |needle: &str| chat_template.contains(needle);
    let arch = architecture.to_lowercase();
    let think = has("<think>");
    let with_thinking = |family: &str| {
        if think && knows_other_format(&format!("{family}+think")) {
            format!("{family}+think")
        } else {
            family.to_string()
        }
    };
    if arch == "lfm3" || (arch.starts_with("lfm") && has("<function=")) {
        return "lfm3".into();
    }
    if !chat_template.is_empty() {
        // In llama.cpp's order (llm_chat_detect_template), of the families written here.
        if has("<|im_start|>") {
            if has("<|im_sep|>") {
                return "phi4".into();
            }
            if has("<end_of_utterance>") {
                return String::new(); // (SmolVLM: not ChatML)
            }
            return with_thinking("chatml");
        }
        if chat_template.starts_with("mistral") || has("[INST]") {
            return if has("[SYSTEM_PROMPT]") {
                "mistral".into()
            } else {
                String::new()
            };
        }
        if has("<|assistant|>") && has("<|end|>") {
            return "phi3".into();
        }
        if has("<start_of_turn>") {
            return "gemma".into();
        }
        if has("<|start_header_id|>") && has("<|end_header_id|>") {
            return "llama3".into();
        }
        if has("<｜Assistant｜>") && has("<｜User｜>") && has("<｜end▁of▁sentence｜>") {
            return with_thinking("deepseek3");
        }
        return String::new();
    }
    // No template: the tags its vocabulary has.
    let tag = |t: &str| vocabulary_tags.iter().any(|v| v == t);
    if tag("<|im_start|>") && tag("<|im_end|>") {
        let family = if tag("<|im_sep|>") { "phi4" } else { "chatml" };
        return family.into();
    }
    if tag("<|start_header_id|>") && tag("<|eot_id|>") {
        return "llama3".into();
    }
    if tag("<start_of_turn>") {
        return "gemma".into();
    }
    String::new()
}

pub fn format_name(format: &str) -> String {
    let family = format.strip_suffix(THINK_SUFFIX).unwrap_or(format);
    let name = match family {
        "lfm3" => "LFM3",
        "chatml" => "ChatML",
        "phi4" => "Phi-4",
        "llama3" => "Llama 3",
        "gemma" => "Gemma",
        "phi3" => "Phi-3",
        "mistral" => "Mistral",
        "deepseek3" => "DeepSeek",
        _ => "",
    };
    name.into()
}
