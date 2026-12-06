//! `local_p.h`: what the chat formats of `local.h` share (LFM3's, in [`crate::lfm3`]; the formats
//! of a model of the user's own — ChatML, Llama 3, Gemma … — in [`crate::localformats`]).

use brulion_qtjson::{JsonFormat, Object, Value as Json, format_double, parse, to_json};

use crate::ai::{Message, Request, Tool};
use crate::localfmt::Piece;

/// A JSON string literal of `text` (non-ASCII letters as they are).
pub fn json_text(text: &str) -> String {
    let array = to_json(&Json::Array(vec![Json::from(text)]), JsonFormat::Compact);
    // (`mid(1, size - 2)`: without the brackets.)
    array[1..array.len() - 1].to_string()
}

/// The text of a JSON string literal.
pub fn unquoted(literal: &str) -> String {
    match parse(format!("[{literal}]").as_bytes()) {
        Ok(array) => array.at(0).to_qstring(),
        Err(_) => String::new(),
    }
}

/// JSON as a model's template writes it (Python's `json.dumps`: ", " and ": ").
pub fn spaced_json(value: &Json) -> String {
    match value {
        Json::Bool(b) => if *b { "true" } else { "false" }.into(),
        Json::Integer(_) | Json::Double(_) => {
            let d = value.to_double();
            if d.is_finite() && d == d.floor() && d.abs() < 9.0e15 {
                (d as i64).to_string()
            } else {
                format_double(d)
            }
        }
        Json::String(s) => json_text(s.as_str()),
        Json::Array(list) => {
            let parts: Vec<String> = list.iter().map(spaced_json).collect();
            format!("[{}]", parts.join(", "))
        }
        Json::Object(object) => {
            let parts: Vec<String> = object
                .iter()
                .map(|(key, value)| format!("{}: {}", json_text(key.as_str()), spaced_json(value)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        Json::Null | Json::Undefined => "null".into(),
    }
}

/// The members of a JSON object's text in the order written, each name with its value as the
/// model writes a tool's parameter: a string's text, anything else as it stands.
pub fn ordered_members(json: &str) -> Vec<(String, String)> {
    let c: Vec<char> = json.chars().collect();
    let n = c.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    // Past the closing quote of the string literal that starts at `from`; None when it never ends.
    let string_end = |from: usize| -> Option<usize> {
        let mut j = from + 1;
        while j < n {
            if c[j] == '\\' {
                j += 1;
            } else if c[j] == '"' {
                return Some(j + 1);
            }
            j += 1;
        }
        None
    };
    let slice = |from: usize, to: usize| -> String { c[from..to.min(n)].iter().collect() };
    let skip_space = |i: &mut usize| {
        while *i < n && c[*i].is_whitespace() {
            *i += 1;
        }
    };
    skip_space(&mut i);
    if i >= n || c[i] != '{' {
        return out;
    }
    i += 1;
    loop {
        skip_space(&mut i);
        if i >= n || c[i] != '"' {
            break; // the closing brace, or not JSON
        }
        let Some(key_end) = string_end(i) else {
            break;
        };
        let key = unquoted(&slice(i, key_end));
        i = key_end;
        skip_space(&mut i);
        if i >= n || c[i] != ':' {
            break;
        }
        i += 1;
        skip_space(&mut i);
        if i >= n {
            break;
        }
        let value;
        if c[i] == '"' {
            let Some(end) = string_end(i) else {
                break;
            };
            value = unquoted(&slice(i, end));
            i = end;
        } else {
            // A number, true, false, null, a list or an object: up to the comma or brace after it.
            let start = i;
            let mut depth = 0i32;
            while i < n {
                let ch = c[i];
                if ch == '"' {
                    i = string_end(i).unwrap_or(n);
                    continue;
                }
                if ch == '{' || ch == '[' {
                    depth += 1;
                } else if ch == '}' || ch == ']' {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                } else if ch == ',' && depth == 0 {
                    break;
                }
                i += 1;
            }
            value = slice(start, i).trim().to_string();
        }
        out.push((key, value));
        skip_space(&mut i);
        if i >= n || c[i] != ',' {
            break;
        }
        i += 1;
    }
    out
}

/// A tool call of an assistant's turn: its parameters in the order written, as the model's text,
/// and its arguments' JSON text as given (a format that writes them back as JSON).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub parameters: Vec<(String, String)>,
    pub arguments: String,
}

/// An assistant's turn as a prompt writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Turn {
    /// It has thoughts (possibly none written).
    pub thought: bool,
    pub thoughts: String,
    pub content: String,
    pub calls: Vec<Call>,
}

/// A message's turn: from a reply's raw (an OpenAI-style message — this module's own, or an
/// OpenAI-compatible provider's), from another provider's blocks (their text), or its plain text.
pub fn turn_of(message: &Message) -> Turn {
    let mut turn = Turn::default();
    if message.raw.is_empty() {
        turn.content = message.content.clone();
        return turn;
    }
    let raw = parse(&message.raw).unwrap_or(Json::Undefined);
    let Json::Object(object) = &raw else {
        for block in raw.items() {
            if block.get("type").to_qstring() == "text" {
                turn.content.push_str(&block.get("text").to_qstring());
            }
        }
        return turn;
    };
    turn.content = object.value("content").to_qstring();
    let thoughts = object.value("reasoning_content");
    if thoughts.is_string() {
        turn.thought = true;
        turn.thoughts = thoughts.to_qstring();
    }
    for value in object.value("tool_calls").to_array() {
        let function = value.get("function").to_object();
        let arguments = function.value("arguments");
        let mut call = Call {
            id: value.get("id").to_qstring(),
            name: function.value("name").to_qstring(),
            ..Call::default()
        };
        // A text of JSON (OpenAI's way); some servers send the object itself.
        call.arguments = match arguments {
            Json::Object(_) => to_json(arguments, JsonFormat::Compact),
            other => other.to_qstring(),
        };
        call.parameters = ordered_members(&call.arguments);
        turn.calls.push(call);
    }
    turn
}

/// The last user message that is not tool results (`None`: none): a model's thoughts stay only
/// in the turns after it.
pub fn last_question(request: &Request) -> Option<usize> {
    request
        .messages
        .iter()
        .rposition(|m| m.role == "user" && m.results.is_empty())
}

/// The type a tool's schema gives a parameter ("string", "integer" …; "" when it gives none).
pub fn parameter_type(tools: &[Tool], tool: &str, parameter: &str) -> String {
    for t in tools {
        if t.name != tool {
            continue;
        }
        let ty = t
            .schema
            .value("properties")
            .get(parameter)
            .get("type")
            .clone();
        if ty.is_string() {
            return ty.to_qstring();
        }
        for v in ty.to_array() {
            if v.to_qstring() != "null" {
                return v.to_qstring();
            }
        }
    }
    String::new()
}

/// A parameter's text as a JSON value of the type its tool's schema names: a text stays a text
/// ("5" for a string parameter), a number, a truth value, a list or an object is read as one —
/// and written back as the model wrote it. Without a type, what reads as JSON is JSON.
pub fn value_json(text: &str, ty: &str) -> String {
    let trimmed = text.trim();
    let doc = parse(format!("[{trimmed}]").as_bytes());
    let (valid, value) = match &doc {
        Ok(Json::Array(list)) if list.len() == 1 => (true, list[0].clone()),
        _ => (false, Json::Undefined),
    };
    let as_text = || json_text(text);
    match ty {
        "string" => as_text(),
        "integer" | "number" => {
            if valid && value.is_double() {
                trimmed.to_string()
            } else {
                as_text()
            }
        }
        "boolean" => {
            let lower = trimmed.to_lowercase();
            if lower == "true" || lower == "false" {
                lower
            } else {
                as_text()
            }
        }
        "array" => {
            if valid && value.is_array() {
                trimmed.to_string()
            } else {
                as_text()
            }
        }
        "object" => {
            if valid && value.is_object() {
                trimmed.to_string()
            } else {
                as_text()
            }
        }
        _ => {
            if valid && !value.is_string() {
                trimmed.to_string()
            } else {
                as_text()
            }
        }
    }
}

/// A prompt's pieces as they are added: texts next to each other are one piece (a model's
/// tokenizer reads the text between two control tokens as a whole).
#[derive(Debug, Default)]
pub struct Writer {
    pieces: Vec<Piece>,
    split: bool,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tag(&mut self, token: &str) {
        self.pieces.push(Piece {
            text: token.into(),
            special: true,
            ..Piece::default()
        });
    }

    /// A tag that is one token in some vocabularies only (`Piece::loose`).
    pub fn loose_tag(&mut self, token: &str) {
        self.pieces.push(Piece {
            text: token.into(),
            special: true,
            loose: true,
            ..Piece::default()
        });
    }

    pub fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        match self.pieces.last_mut() {
            Some(last) if !self.split && !last.special && last.image.is_empty() => {
                last.text.push_str(text);
            }
            _ => self.pieces.push(Piece {
                text: text.into(),
                ..Piece::default()
            }),
        }
        self.split = false;
    }

    /// Ends the text being written: the next text is a piece of its own (the end of a prompt's
    /// stable part inside a turn).
    pub fn split(&mut self) {
        self.split = true;
    }

    pub fn image(&mut self, data: &[u8]) {
        self.pieces.push(Piece {
            image: data.to_vec(),
            ..Piece::default()
        });
    }

    pub fn size(&self) -> usize {
        self.pieces.len()
    }

    pub fn pieces(&self) -> Vec<Piece> {
        self.pieces.clone()
    }
}

/// A GBNF string literal of `text`.
pub fn gbnf_literal(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The rule name of a tool (letters, digits and '-' only).
pub fn rule_name(tool: &str) -> String {
    tool.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The rules of JSON values every grammar shares (value, object, array, string, number, ws).
pub fn json_rules() -> Vec<String> {
    [
        r##"value ::= object | array | string | number | "true" | "false" | "null""##,
        r##"object ::= "{" ws ( string ws ":" ws value ( ws "," ws string ws ":" ws value )* )? ws "}""##,
        r##"array ::= "[" ws ( value ( ws "," ws value )* )? ws "]""##,
        r##"string ::= "\"" ( [^"\\\x7F\x00-\x1F] | "\\" ( ["\\/bfnrt] | "u" [0-9a-fA-F]{4} ) )* "\"""##,
        r##"number ::= integer ( "." [0-9]{1,16} )? ( [eE] [-+]? [0-9]{1,4} )?"##,
        r##"integer ::= "-"? ( "0" | [1-9] [0-9]{0,15} )"##,
        r##"boolean ::= "true" | "false""##,
        r##"ws ::= [ \t\n]{0,16}"##,
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

/// A JSON value of the type a property's schema names, where it is simple.
fn value_rule(property: &Object) -> String {
    let choices = property.value("enum").to_array();
    if !choices.is_empty() {
        let mut alternatives = Vec::new();
        for choice in &choices {
            if !choice.is_string() {
                return "value".into();
            }
            alternatives.push(gbnf_literal(&json_text(&choice.to_qstring())));
        }
        return format!("( {} )", alternatives.join(" | "));
    }
    let ty = property.value("type").to_qstring();
    if ["string", "integer", "number", "boolean"].contains(&ty.as_str()) {
        return ty;
    }
    "value".into()
}

/// GBNF of a tool's arguments as a JSON object: its schema's keys where it names them, each with
/// a value of its type where that is simple ("string", "integer", "number", "boolean", an enum of
/// strings), any JSON otherwise. Rules are added to `rules` under `prefix`; returns the rule's
/// name.
pub fn arguments_rule(tool: &Tool, prefix: &str, rules: &mut Vec<String>) -> String {
    let properties = tool.schema.value("properties").to_object();
    if properties.is_empty() {
        rules.push(format!("{prefix}-args ::= object"));
        return format!("{prefix}-args");
    }
    let members: Vec<String> = properties
        .iter()
        .map(|(key, value)| {
            format!(
                "{} ws \":\" ws {}",
                gbnf_literal(&json_text(key.as_str())),
                value_rule(&value.to_object())
            )
        })
        .collect();
    rules.push(format!("{prefix}-member ::= {}", members.join(" | ")));
    rules.push(format!(
        "{prefix}-args ::= \"{{\" ws ( {prefix}-member ( ws \",\" ws {prefix}-member )* )? ws \"}}\""
    ));
    format!("{prefix}-args")
}
