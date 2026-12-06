//! LFM3 (Liquid AI): ChatML turns, the tools as JSON lines in the system turn, tool calls as XML
//! (`local.cpp`). Written after the model's own chat template (chat_template.jinja of
//! LiquidAI/LFM3-1.7B and LFM3-VL-2B). Every tag below is one token of the model's vocabulary.

use brulion_qtjson::{JsonFormat, Object, Value as Json, parse, to_json};

use crate::ai::{Partial, Reply, Request, Tool, ToolCall, object_to_map};
use crate::localdetail::{
    Call, Writer, gbnf_literal, json_text, parameter_type, spaced_json, turn_of, value_json,
};
use crate::localfmt::{Grammar, Piece, Prompt, thinks};

pub const FORMAT: &str = "lfm3";
const BOS: &str = "<|startoftext|>";
const TURN_START: &str = "<|im_start|>";
const TURN_END: &str = "<|im_end|>";
const THINK: &str = "<think>";
const THINK_END: &str = "</think>";
const TOOLS: &str = "<tools>";
const TOOLS_END: &str = "</tools>";
const CALL: &str = "<tool_call>";
const CALL_END: &str = "</tool_call>";
const FUNCTION: &str = "<function=";
const FUNCTION_END: &str = "</function>";
const PARAMETER: &str = "<parameter=";
const PARAMETER_END: &str = "</parameter>";
const RESPONSE: &str = "<tool_response>";
const RESPONSE_END: &str = "</tool_response>";

pub fn prompt(request: &Request) -> Prompt {
    let mut prompt = Prompt {
        thinking: thinks(request),
        stops: vec![TURN_START.into(), BOS.into()],
        ..Prompt::default()
    };
    let mut out = Writer::new();
    out.tag(BOS);

    // The system turn: the system text, then every tool as a line of JSON.
    if !request.system.is_empty() || !request.tools.is_empty() {
        out.tag(TURN_START);
        out.text(&format!("system\n{}", request.system));
        if !request.tools.is_empty() {
            let lines: Vec<String> = request
                .tools
                .iter()
                .map(|tool| {
                    format!(
                        "{{\"name\": {}, \"description\": {}, \"parameters\": {}}}",
                        json_text(&tool.name),
                        json_text(&tool.description),
                        spaced_json(&Json::Object(tool.schema.clone()))
                    )
                })
                .collect();
            if !request.system.is_empty() {
                out.text("\n\n");
            }
            out.tag(TOOLS);
            out.text(&format!("\n{}\n", lines.join("\n")));
            out.tag(TOOLS_END);
        }
        out.tag(TURN_END);
        out.text("\n");
    }
    prompt.stable = out.size();

    // The model's thoughts stay only in the turns after the user's last message (the tool loop of
    // the question being answered): earlier ones are dropped, as its template does.
    let last_user = request
        .messages
        .iter()
        .rposition(|m| m.role == "user" && m.results.is_empty());

    let mut last_call_ids: Vec<String> = Vec::new(); // of the assistant's turn before results
    for (i, m) in request.messages.iter().enumerate() {
        if m.role == "assistant" {
            let turn = turn_of(m);
            out.tag(TURN_START);
            out.text("assistant\n");
            out.tag(THINK);
            if turn.thought && last_user.is_none_or(|last| i > last) {
                out.text(&turn.thoughts);
            }
            out.tag(THINK_END);
            out.text(&turn.content);
            last_call_ids.clear();
            for (c, call) in turn.calls.iter().enumerate() {
                last_call_ids.push(call.id.clone());
                if c > 0 {
                    out.text("\n\n");
                }
                out.tag(CALL);
                out.text("\n");
                out.tag(FUNCTION);
                out.text(&format!("{}>\n", call.name));
                for (name, value) in &call.parameters {
                    out.tag(PARAMETER);
                    out.text(&format!("{name}>\n{value}\n"));
                    out.tag(PARAMETER_END);
                    out.text("\n");
                }
                out.tag(FUNCTION_END);
                out.text("\n");
                out.tag(CALL_END);
            }
            out.tag(TURN_END);
            out.text("\n");
        } else if !m.results.is_empty() {
            // Each result a turn of its own, in the order of the calls it answers.
            let mut results = m.results.clone();
            let size = last_call_ids.len();
            results.sort_by_key(|r| {
                last_call_ids
                    .iter()
                    .position(|id| *id == r.id)
                    .unwrap_or(size)
            });
            for result in &results {
                out.tag(TURN_START);
                out.text("tool\n");
                out.tag(RESPONSE);
                let content = if result.is_error {
                    format!("Error: {}", result.content)
                } else {
                    result.content.clone()
                };
                out.text(&format!("\n{content}\n"));
                out.tag(RESPONSE_END);
                out.tag(TURN_END);
                out.text("\n");
            }
        } else {
            out.tag(TURN_START);
            out.text("user\n");
            for image in &m.images {
                out.image(&image.data);
            }
            out.text(&m.content);
            out.tag(TURN_END);
            out.text("\n");
        }
    }

    // Where the answer starts: inside its thoughts, or after none.
    out.tag(TURN_START);
    out.text("assistant\n");
    out.tag(THINK);
    if !prompt.thinking {
        out.tag(THINK_END);
    }
    prompt.pieces = out.pieces();
    prompt
}

/// What the model wrote, read: its thoughts, its words, the tools it calls.
#[derive(Debug, Clone, Default)]
pub struct Written {
    /// The request let it think.
    pub thinking: bool,
    pub thoughts: String,
    pub content: String,
    pub calls: Vec<Call>,
}

pub fn written(generated: &[Piece], request: &Request, complete: bool) -> Written {
    let thinking = thinks(request);
    let mut in_thoughts = thinking;
    let mut thoughts = String::new();
    let mut content = String::new();
    let mut calls: Vec<Call> = Vec::new();

    let n = generated.len();
    let is_tag = |i: usize, tag: &str| i < n && generated[i].special && generated[i].text == tag;
    let is_text = |i: usize| i < n && !generated[i].special;
    let is_blank_text = |i: usize| is_text(i) && generated[i].text.trim().is_empty();

    let mut i = 0usize;
    while i < n {
        let piece = &generated[i];
        if !piece.special {
            if in_thoughts {
                thoughts.push_str(&piece.text);
            } else if calls.is_empty() || !piece.text.trim().is_empty() {
                content.push_str(&piece.text); // not the blank lines between two calls
            }
            i += 1;
            continue;
        }
        if piece.text == THINK_END {
            in_thoughts = false;
            i += 1;
            continue;
        }
        if piece.text == THINK {
            // Thinking again before anything was said.
            if content.trim().is_empty() && calls.is_empty() {
                in_thoughts = true;
            }
            i += 1;
            continue;
        }
        if piece.text != CALL {
            break; // a turn's start, a tool's response …: the model left its turn; nothing more is read
        }
        in_thoughts = false;

        // <tool_call> <function= NAME> ( <parameter= NAME> VALUE </parameter> )* </function> </tool_call>
        let mut j = i + 1;
        if is_blank_text(j) {
            j += 1;
        }
        let mut call = Call::default();
        let mut closed = false;
        if is_tag(j, FUNCTION) {
            j += 1;
            if is_text(j) {
                let head = &generated[j].text;
                let name = head.split_once('>').map_or(head.as_str(), |(h, _)| h);
                call.name = name.trim().to_string();
                j += 1;
            }
            while j < n {
                if is_tag(j, PARAMETER) {
                    j += 1;
                    let mut name = String::new();
                    let mut value = String::new();
                    if is_text(j) {
                        let body = &generated[j].text;
                        match body.split_once('>') {
                            Some((head, rest)) => {
                                name = head.trim().to_string();
                                value = rest.to_string();
                            }
                            None => name = body.trim().to_string(),
                        }
                        // The value stands on lines of its own: "<parameter=name>\nvalue\n</parameter>".
                        if let Some(rest) = value.strip_prefix('\n') {
                            value = rest.to_string();
                        }
                        if value.ends_with('\n') {
                            value.pop();
                        }
                        j += 1;
                    }
                    if is_tag(j, PARAMETER_END) {
                        j += 1;
                    } else if j >= n {
                        break; // cut off inside the value: not a call
                    }
                    if !name.is_empty() {
                        call.parameters.push((name, value));
                    }
                } else if is_blank_text(j) {
                    j += 1;
                } else if is_tag(j, FUNCTION_END) {
                    j += 1;
                    closed = true;
                    break;
                } else {
                    break;
                }
            }
        }
        if is_blank_text(j) && is_tag(j + 1, CALL_END) {
            j += 1;
        }
        if is_tag(j, CALL_END) {
            j += 1;
        }
        if closed && !call.name.is_empty() {
            calls.push(call);
        }
        // (A call that was never finished — the answer ran out of tokens — is dropped.)
        i = j.max(i + 1);
    }

    // It ended its turn without ever leaving its thoughts: what it wrote is the answer.
    if in_thoughts && complete && calls.is_empty() {
        content = std::mem::take(&mut thoughts);
    }
    Written {
        thinking,
        thoughts,
        content,
        calls,
    }
}

pub fn reply(generated: &[Piece], request: &Request, complete: bool) -> Reply {
    let w = written(generated, request, complete);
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
        let members: Vec<String> = call
            .parameters
            .iter()
            .map(|(name, value)| {
                format!(
                    "{}: {}",
                    json_text(name),
                    value_json(value, &parameter_type(&request.tools, &call.name, name))
                )
            })
            .collect();
        let arguments = format!("{{{}}}", members.join(", "));
        // Unique in the conversation: the turn's number (its messages so far) and the call's.
        let id = format!("call_{}_{}", request.messages.len(), c + 1);
        let input = match parse(arguments.as_bytes()) {
            Ok(Json::Object(object)) => object_to_map(&object),
            _ => Default::default(),
        };
        reply.tool_calls.push(ToolCall {
            id: id.clone(),
            name: call.name.clone(),
            input,
        });
        raw_calls.push(function_call(&id, &call.name, &arguments));
    }
    let mut raw = Object::new();
    raw.insert("role", "assistant");
    raw.insert("content", w.content.as_str());
    if w.thinking {
        raw.insert("reasoning_content", w.thoughts.as_str());
    }
    if !raw_calls.is_empty() {
        raw.insert("tool_calls", Json::Array(raw_calls));
    }
    reply.raw = to_json(&Json::Object(raw), JsonFormat::Compact).into_bytes();
    reply
}

/// `{id, type: "function", function: {name, arguments}}`.
pub fn function_call(id: &str, name: &str, arguments: &str) -> Json {
    let mut function = Object::new();
    function.insert("name", name);
    function.insert("arguments", arguments);
    let mut call = Object::new();
    call.insert("id", id);
    call.insert("type", "function");
    call.insert("function", Json::Object(function));
    Json::Object(call)
}

/// A value of LFM3's parameter (its text on lines of its own) of the type its schema names, where
/// that is simple: an enum's words, a number, true or false; anything else up to `</parameter>`.
fn value_rule(property: &Object) -> String {
    let choices = property.value("enum").to_array();
    if !choices.is_empty() {
        let mut alternatives = Vec::new();
        for choice in &choices {
            if !choice.is_string() {
                return "free".into();
            }
            alternatives.push(gbnf_literal(&choice.to_qstring()));
        }
        return format!("( {} ) \"\\n\"", alternatives.join(" | "));
    }
    match property.value("type").to_qstring().as_str() {
        "integer" => "lfm-integer".into(),
        "number" => "lfm-number".into(),
        "boolean" => "lfm-boolean".into(),
        _ => "free".into(),
    }
}

/// LFM3's calls as a grammar: `<tool_call> <function=NAME> (<parameter=KEY> VALUE </parameter>)*
/// </function> </tool_call>`, every tag its token — a name of the request's tools, a key of its
/// schema.
pub fn grammar(tools: &[Tool]) -> Grammar {
    let mut grammar = Grammar::default();
    if tools.is_empty() {
        return grammar;
    }
    for tag in [
        CALL,
        FUNCTION,
        FUNCTION_END,
        CALL_END,
        PARAMETER,
        PARAMETER_END,
    ] {
        grammar.tags.push(Piece::special(tag));
    }
    grammar.triggers = vec![0];
    let mut names: Vec<String> = Vec::new();
    let mut tool_rules: Vec<String> = Vec::new();
    for (i, tool) in tools.iter().enumerate() {
        let prefix = format!("t{i}");
        names.push(prefix.clone());
        let properties = tool.schema.value("properties").to_object();
        let mut parameters: Vec<String> = properties
            .iter()
            .map(|(key, value)| {
                format!(
                    "{} {}",
                    gbnf_literal(&format!("{}>\n", key.as_str())),
                    value_rule(&value.to_object())
                )
            })
            .collect();
        if parameters.is_empty() {
            parameters.push(r#"[a-zA-Z0-9_-]{1,64} ">\n" free"#.into());
        }
        tool_rules.push(format!(
            "{prefix} ::= {} {prefix}-param*",
            gbnf_literal(&format!("{}>\n", tool.name))
        ));
        tool_rules.push(format!(
            "{prefix}-param ::= <[@4]> ( {} ) <[@5]> \"\\n\"?",
            parameters.join(" | ")
        ));
    }
    let mut rules: Vec<String> = Vec::new();
    rules.push(r#"root ::= call ( "\n"{0,2} call )*"#.into());
    rules.push(format!(
        "call ::= <[@0]> \"\\n\"? <[@1]> ( {} ) <[@2]> \"\\n\"? <[@3]>",
        names.join(" | ")
    ));
    rules.extend(tool_rules);
    // A text's letters, not "any token but </parameter>": llama.cpp refuses, where a token is
    // asked for, a token that holds no whole letter (the middle bytes of "⏰" in LFM3's
    // vocabulary), and the model wrote "⭐" for a reminder's "⏰". The parameter's end still ends
    // it.
    rules.push(r"free ::= [^\x00]*".into());
    rules.push(r#"lfm-integer ::= "-"? [0-9]{1,15} "\n""#.into());
    rules.push(r#"lfm-number ::= "-"? [0-9]{1,15} ( "." [0-9]{1,15} )? "\n""#.into());
    rules.push(r#"lfm-boolean ::= ( "true" | "false" ) "\n""#.into());
    grammar.rules = format!("{}\n", rules.join("\n"));
    grammar
}
