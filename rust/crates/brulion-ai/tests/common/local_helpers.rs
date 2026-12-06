//! Helpers of the local-model tests (`tst_ai_local.cpp`): goldens, requests, a fake runner.

use brulion_ai::ai::{Image, Message, Request, Tool, ToolResult, text_message};
use brulion_ai::localfmt::{Piece, Prompt};
use brulion_ai::localrunner::{LocalRunner, Params, RunResult, Status};
use brulion_qtjson::{JsonFormat, Object, Value as Json, parse, to_json};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub const FORMAT: &str = "lfm3";

pub fn tag(token: &str) -> Piece {
    Piece::special(token)
}

pub fn text(words: &str) -> Piece {
    Piece::text(words)
}

/// A prompt as one text (a picture as "<__image__>"), as the goldens have it.
pub fn joined(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|p| {
            if p.image.is_empty() {
                p.text.as_str()
            } else {
                "<__image__>"
            }
        })
        .collect()
}

/// Pieces with the texts next to each other as one (a runner's output and a prompt compare).
pub fn merged(pieces: &[Piece]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for piece in pieces {
        let plain = |p: &Piece| !p.special && p.image.is_empty();
        if plain(piece) && out.last().is_some_and(plain) {
            if let Some(last) = out.last_mut() {
                last.text.push_str(&piece.text);
            }
        } else if piece.special || !piece.image.is_empty() || !piece.text.is_empty() {
            out.push(piece.clone());
        }
    }
    out
}

pub fn tool_of(json: &Json) -> Tool {
    Tool {
        name: json.get("name").to_qstring(),
        description: json.get("description").to_qstring(),
        schema: json.get("input").to_object(),
    }
}

/// A golden case's request.
pub fn request_of(json: &Json) -> Request {
    let mut request = Request {
        system: json.get("system").to_qstring(),
        ..Request::default()
    };
    if !json.get("thinking").to_bool() {
        request.effort = "low".into();
    }
    for tool in json.get("tools").to_array() {
        request.tools.push(tool_of(&tool));
    }
    for m in json.get("messages").to_array() {
        let mut message: Message =
            text_message(&m.get("role").to_qstring(), &m.get("content").to_qstring());
        if m.as_object().is_some_and(|o| o.contains_key("raw")) {
            message.raw =
                to_json(&Json::Object(m.get("raw").to_object()), JsonFormat::Compact).into_bytes();
        }
        for r in m.get("results").to_array() {
            message.results.push(ToolResult {
                id: r.get("id").to_qstring(),
                content: r.get("content").to_qstring(),
                is_error: r.get("isError").to_bool(),
            });
        }
        for i in 0..m.get("images").to_int() {
            message.images.push(Image {
                data: format!("picture {i}").into_bytes(),
                media_type: "image/jpeg".into(),
            });
        }
        request.messages.push(message);
    }
    request
}

/// The golden cases (tests/data/lfm3-prompts.json, written by lfm3_goldens.py from llama.cpp).
pub fn goldens() -> Vec<Json> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/lfm3-prompts.json");
    std::fs::read(path)
        .ok()
        .and_then(|bytes| parse(&bytes).ok())
        .map(|doc| doc.to_array())
        .unwrap_or_default()
}

pub fn search_tool() -> Tool {
    Tool {
        name: "search_notes".into(),
        description: "Searches.".into(),
        schema: parse(
            br#"{"type": "object", "properties": {"query": {"type": "string"}, "limit": {"type": "integer"}, "exact": {"type": "boolean"}, "tags": {"type": "array"}, "where": {"type": "object"}, "weight": {"type": ["number", "null"]}}, "required": ["query"]}"#,
        )
        .expect("a schema")
        .to_object(),
    }
}

pub fn ask(question: &str, thinking: bool) -> Request {
    let mut request = Request {
        messages: vec![text_message("user", question)],
        ..Request::default()
    };
    if !thinking {
        request.effort = "low".into();
    }
    request
}

pub fn raw_of(raw: &[u8]) -> Json {
    parse(raw).unwrap_or(Json::Undefined)
}

/// An assistant's turn as an OpenAI-style message: its text (`None`: JSON null), its thoughts
/// (`None`: none) and its calls (id, name, the arguments' JSON text).
pub fn assistant_raw(
    content: Option<&str>,
    thoughts: Option<&str>,
    calls: &[(&str, &str, &str)],
) -> Vec<u8> {
    let mut raw = Object::new();
    raw.insert("role", "assistant");
    raw.insert("content", content.map_or(Json::Null, |c| Json::from(c)));
    if let Some(thoughts) = thoughts {
        raw.insert("reasoning_content", thoughts);
    }
    let list: Vec<Json> = calls
        .iter()
        .map(|(id, name, arguments)| {
            let mut function = Object::new();
            function.insert("name", *name);
            function.insert("arguments", *arguments);
            let mut call = Object::new();
            call.insert("id", *id);
            call.insert("type", "function");
            call.insert("function", Json::Object(function));
            Json::Object(call)
        })
        .collect();
    if !list.is_empty() {
        raw.insert("tool_calls", Json::Array(list));
    }
    to_json(&Json::Object(raw), JsonFormat::Compact).into_bytes()
}

/// A runner that writes `answer` to every prompt it has room for: three characters are a token.
#[derive(Debug)]
pub struct FakeRunner {
    pub context: i32,
    pub seeing: bool,
    pub answer: RunResult,
    pub prompts: Vec<Prompt>,
    /// What each run was given.
    pub params: Vec<RunParams>,
}

/// What a run was given (`Params`, with its callback as a flag).
#[derive(Debug, Clone)]
pub struct RunParams {
    pub max_tokens: i32,
    pub reserve_tokens: i32,
    pub temperature: f32,
    pub top_k: i32,
    pub repeat_penalty: f32,
    pub timeout_ms: i32,
    pub has_written: bool,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl FakeRunner {
    pub fn new() -> Self {
        Self {
            context: 4096,
            seeing: false,
            answer: RunResult {
                status: Status::Ok,
                complete: true,
                output_tokens: 3,
                pieces: vec![text("Odpowiedź.")],
                ..RunResult::default()
            },
            prompts: Vec::new(),
            params: Vec::new(),
        }
    }
}

impl Default for FakeRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalRunner for FakeRunner {
    fn context_tokens(&self) -> i32 {
        self.context
    }

    fn sees(&self) -> bool {
        self.seeing
    }

    fn device(&self) -> String {
        "fake".into()
    }

    fn generate(&mut self, prompt: &Prompt, mut params: Params) -> RunResult {
        self.prompts.push(prompt.clone());
        self.params.push(RunParams {
            max_tokens: params.max_tokens,
            reserve_tokens: params.reserve_tokens,
            temperature: params.temperature,
            top_k: params.top_k,
            repeat_penalty: params.repeat_penalty,
            timeout_ms: params.timeout_ms,
            has_written: params.written.is_some(),
            cancel: params.cancel.clone(),
        });
        // Token by token, as a runner hands on what is written.
        if let Some(written) = params.written.as_mut()
            && self.answer.status == Status::Ok
        {
            for i in 1..=self.answer.pieces.len() {
                // (a token a piece, 20 a second)
                written(&self.answer.pieces[..i], i as i32, 50 * i as i64);
            }
        }
        let mut r = self.answer.clone();
        r.prompt_tokens = (joined(&prompt.pieces).chars().count() / 3) as i32;
        r.prompt_limit = self.context - params.reserve_tokens;
        if r.prompt_tokens > r.prompt_limit {
            r.status = Status::TooLong;
            r.error = format!(
                "the request is too long ({} tokens; at most {})",
                r.prompt_tokens, r.prompt_limit
            );
            r.pieces.clear();
        }
        r
    }
}
