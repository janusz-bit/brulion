//! `ai.h` / `ai.cpp`: the requests of `brulion.ai` to a model the user chose — Anthropic's
//! Messages API, any OpenAI-compatible chat API, or a model on the device (the provider "local").
//! Building the HTTP request and reading the answer are pure functions; [`Client`] sends through
//! the host's [`Http`] and hands a request of the provider "local" to a [`LocalBackend`].

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use brulion_host::{
    Header, Http, HttpCallback, HttpError, HttpRequest as HostRequest, HttpResult, RequestId,
};
use brulion_markdown::Value as Variant;
use brulion_qt::{HostAddress, simplified};
use brulion_qtjson::{JsonFormat, Object, Value as Json, parse, qt_double, to_json};
use brulion_qurl::Url;
use brulion_util::strings::utf16_len;

use crate::local::{LocalModel, local_model, local_models};

/// `QVariantMap`.
pub type VariantMap = std::collections::BTreeMap<String, Variant>;

/// The longest request (system text and messages together, in UTF-16 units): a script cannot send
/// a whole notebook by accident (cost).
pub const MAX_REQUEST_CHARS: usize = 200_000;
/// Anthropic's default answer length (non-streaming requests).
pub const DEFAULT_MAX_TOKENS: i64 = 16_000;
/// The time one request may take (a long answer is written before anything arrives); a request
/// whose answer is shown while it comes may take longer as long as it keeps coming — this long
/// without anything new ends it.
pub const TIMEOUT_MS: u32 = 300_000;
/// The pictures one request may carry.
pub const MAX_REQUEST_IMAGES: usize = 8;

const ANTHROPIC: &str = "anthropic";
const LOCAL: &str = "local";
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// `ai::Settings`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// "anthropic" | "openai" (any compatible API) | "local" (a model on the device).
    pub provider: String,
    /// May be empty for a local server.
    pub api_key: String,
    /// "" = [`default_model`]; "local": a [`LocalModel`]'s id.
    pub model: String,
    /// "" = the provider's own (`https://api.anthropic.com`, `https://api.openai.com/v1`).
    pub base_url: String,
    /// Sent from a web page (Anthropic's API then needs a header for CORS).
    pub browser: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            provider: ANTHROPIC.into(),
            api_key: String::new(),
            model: String::new(),
            base_url: String::new(),
            browser: false,
        }
    }
}

impl Settings {
    /// Can a request be sent? `Err` says what is missing ("no API key", "no model").
    pub fn check(&self) -> Result<(), String> {
        if self.provider == LOCAL {
            // The model's file is the app's to check (it may still be downloading).
            if local_model(self.model.trim()).is_none() {
                return Err(format!(
                    "no such model on this device: \"{}\" (Settings → AI)",
                    self.model.trim()
                ));
            }
        } else if self.provider != ANTHROPIC && self.provider != "openai" {
            return Err(format!("unknown provider \"{}\"", self.provider));
        } else if self.provider == ANTHROPIC
            && self.api_key.trim().is_empty()
            && self.base_url.trim().is_empty()
        {
            return Err("no API key (Settings → AI)".into());
        } else if self.provider == "openai" && self.model.trim().is_empty() {
            return Err("no model (Settings → AI)".into());
        }
        Ok(())
    }

    /// `usable()`.
    pub fn usable(&self) -> bool {
        self.check().is_ok()
    }

    /// Do requests travel unencrypted over a network: a plain http address that is not this
    /// device's own (localhost, 127.0.0.1, ::1)? Never for the model on the device.
    pub fn unencrypted(&self) -> bool {
        if self.provider == LOCAL {
            return false; // nothing travels: an address left from another provider is not used
        }
        let url = Url::new(&base_of(self));
        if url.scheme() != "http" {
            return false;
        }
        let host = url.host().to_lowercase();
        host != "localhost"
            && !host.ends_with(".localhost")
            && !HostAddress::parse(&host).is_loopback()
    }
}

/// A tool the model may call: its name (letters, digits, "_" and "-", at most 64), what it does
/// and when to call it, and its input's JSON schema (an object).
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Object,
}

/// The result of one tool call, sent back in a user message.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolResult {
    /// The call's id ([`Reply::tool_calls`]).
    pub id: String,
    pub content: String,
    pub is_error: bool,
}

/// A picture sent with a message: the bytes of a JPEG (or PNG) file the app wrote itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub data: Vec<u8>,
    pub media_type: String,
}

impl Default for Image {
    fn default() -> Self {
        Self {
            data: Vec::new(),
            media_type: "image/jpeg".into(),
        }
    }
}

/// Loads the picture a script named (as in the notes: "paragon.jpg", "assets/skan.png") ready to
/// send; an error (what `why` was) when there is no such picture or it cannot be read.
pub type ImageLoader<'a> = &'a dyn Fn(&str) -> Result<Image, String>;

/// `ai::Message`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Message {
    /// "user" | "assistant"
    pub role: String,
    pub content: String,
    /// A user's message: its pictures, which the model sees before its text.
    pub images: Vec<Image>,
    /// An assistant turn as the provider wrote it ([`Reply::raw`]), sent back verbatim instead of
    /// `content`.
    pub raw: Vec<u8>,
    /// A user message of tool results instead of `content`.
    pub results: Vec<ToolResult>,
}

/// A message of text.
pub fn text_message(role: &str, content: &str) -> Message {
    Message {
        role: role.into(),
        content: content.into(),
        ..Message::default()
    }
}

/// `ai::Request`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Request {
    pub system: String,
    pub messages: Vec<Message>,
    /// "" = the settings' model.
    pub model: String,
    /// 0 = the provider's default (Anthropic: [`DEFAULT_MAX_TOKENS`]).
    pub max_tokens: i64,
    /// "" | "low" | "medium" | "high" | "xhigh" | "max" (Anthropic's `output_config.effort`).
    pub effort: String,
    pub tools: Vec<Tool>,
    /// The model's thinking shown where it can be.
    pub thoughts: bool,
}

/// Does Anthropic's `model` think by itself and take `thinking: {display: "summarized"}`: Claude
/// Opus 5 and later, Sonnet 5 and later, Haiku 5.5, Fable, Mythos?
pub fn shows_thinking(model: &str) -> bool {
    const FAMILIES: [&str; 5] = [
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-haiku-5",
        "claude-fable-5",
        "claude-mythos-5",
    ];
    FAMILIES.iter().any(|family| {
        model == *family
            || model
                .strip_prefix(family)
                .is_some_and(|r| r.starts_with('-'))
    })
}

/// The models that take Anthropic's server-side fallback (a declined request retried on another
/// model): the current Opus, Fable and Sonnet 5.5 (not Haiku, which has none).
fn takes_fallbacks(model: &str) -> bool {
    [
        "claude-fable-5-1",
        "claude-opus-5-5",
        "claude-opus-5",
        "claude-sonnet-5-5",
    ]
    .contains(&model)
}

/// A tool the model asked for ([`Reply::tool_calls`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// The arguments (`{}` when the model wrote none, or no JSON object).
    pub input: VariantMap,
}

/// `ai::Reply`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reply {
    pub ok: bool,
    pub text: String,
    /// One line: the provider's message when it gave one.
    pub error: String,
    pub model: String,
    /// "end_turn", "max_tokens", "stop", "length" …
    pub stop_reason: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    /// The tools the model asked for (a request with tools).
    pub tool_calls: Vec<ToolCall>,
    /// The assistant's turn as the provider wrote it (compact JSON).
    pub raw: Vec<u8>,
    /// What the model thought before it answered, as it shows it: "" none.
    pub thoughts: String,
}

impl Reply {
    /// An answer that failed with `error`.
    pub fn failed(error: impl Into<String>) -> Self {
        Self {
            error: error.into(),
            ..Self::default()
        }
    }

    /// `brulion.ai`'s answer: `{text, model, stopReason, inputTokens, outputTokens, raw, toolCalls
    /// = [{id, name, input}] (only when there are some), thoughts (only when there are some)}` or
    /// `{error}`.
    pub fn to_variant(&self) -> VariantMap {
        let mut out = VariantMap::new();
        if !self.ok {
            let error = if self.error.is_empty() {
                "no answer"
            } else {
                &self.error
            };
            out.insert("error".into(), Variant::String(error.into()));
            return out;
        }
        out.insert("text".into(), Variant::String(self.text.clone()));
        out.insert("model".into(), Variant::String(self.model.clone()));
        out.insert(
            "stopReason".into(),
            Variant::String(self.stop_reason.clone()),
        );
        out.insert("inputTokens".into(), Variant::Int(self.input_tokens));
        out.insert("outputTokens".into(), Variant::Int(self.output_tokens));
        out.insert(
            "raw".into(),
            Variant::String(brulion_qt::from_utf8(&self.raw)),
        );
        if !self.tool_calls.is_empty() {
            let calls = self
                .tool_calls
                .iter()
                .map(|call| {
                    let mut map = VariantMap::new();
                    map.insert("id".into(), Variant::String(call.id.clone()));
                    map.insert("name".into(), Variant::String(call.name.clone()));
                    map.insert("input".into(), Variant::Map(call.input.clone()));
                    Variant::Map(map)
                })
                .collect();
            out.insert("toolCalls".into(), Variant::List(calls));
        }
        if !self.thoughts.is_empty() {
            out.insert("thoughts".into(), Variant::String(self.thoughts.clone()));
        }
        out
    }
}

/// What a model has written so far of an answer on its way.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Partial {
    /// Of its answer (a tool call it writes is no part of it).
    pub text: String,
    /// What it thinks before it answers (a model that shows its thinking).
    pub thoughts: String,
    /// The tokens written so far — thoughts and calls too — and the time that took (the model on
    /// the device: its speed; 0: not known, a provider on the network).
    pub tokens: i32,
    pub writing_ms: i64,
}

/// The model used when the settings name none: "claude-opus-5-5" for Anthropic, "" (the user
/// names one) for an OpenAI-compatible API, the first model's id for "local".
pub fn default_model(provider: &str) -> String {
    if provider == LOCAL {
        return local_models()
            .first()
            .map(|m| m.id.clone())
            .unwrap_or_default();
    }
    if provider == ANTHROPIC {
        "claude-opus-5-5".into()
    } else {
        String::new()
    }
}

fn model_of(settings: &Settings, request: &Request) -> String {
    if !request.model.is_empty() {
        return request.model.clone();
    }
    if settings.model.is_empty() {
        default_model(&settings.provider)
    } else {
        settings.model.clone()
    }
}

fn base_of(settings: &Settings) -> String {
    let mut base = settings.base_url.trim().to_string();
    if base.is_empty() {
        base = if settings.provider == ANTHROPIC {
            "https://api.anthropic.com".into()
        } else {
            "https://api.openai.com/v1".into()
        };
    }
    while base.ends_with('/') {
        base.pop();
    }
    base
}

fn object(pairs: Vec<(&str, Json)>) -> Object {
    let mut object = Object::new();
    for (key, value) in pairs {
        object.insert(key, value);
    }
    object
}

fn compact(value: &Json) -> String {
    to_json(value, JsonFormat::Compact)
}

// ---- Variants ------------------------------------------------------------------------------------

/// `QVariant::isValid() && !isNull()`.
fn given(value: Option<&Variant>) -> Option<&Variant> {
    value.filter(|v| !v.is_null())
}

/// `QJsonValue::fromVariant`.
pub fn variant_to_json(value: &Variant) -> Json {
    match value {
        Variant::Null => Json::Null,
        Variant::Bool(b) => Json::Bool(*b),
        Variant::Int(n) => Json::Integer(*n),
        Variant::Double(d) => qt_double(*d),
        Variant::String(s) => Json::from(s.as_str()),
        Variant::StringList(list) => {
            Json::Array(list.iter().map(|s| Json::from(s.as_str())).collect())
        }
        Variant::List(list) => Json::Array(list.iter().map(variant_to_json).collect()),
        Variant::Map(map) => {
            let mut object = Object::new();
            for (key, value) in map {
                object.insert(key.as_str(), variant_to_json(value));
            }
            Json::Object(object)
        }
        Variant::Date(_) | Variant::DateTime(_) => Json::from(value.to_qstring()),
    }
}

/// `QJsonValue::toVariant`.
pub fn json_to_variant(value: &Json) -> Variant {
    match value {
        Json::Null | Json::Undefined => Variant::Null,
        Json::Bool(b) => Variant::Bool(*b),
        Json::Integer(n) => Variant::Int(*n),
        Json::Double(d) => Variant::Double(*d),
        Json::String(s) => Variant::String(s.as_str().to_string()),
        Json::Array(list) => Variant::List(list.iter().map(json_to_variant).collect()),
        Json::Object(object) => Variant::Map(object_to_map(object)),
    }
}

/// `QJsonObject::toVariantMap`.
pub fn object_to_map(object: &Object) -> VariantMap {
    object
        .iter()
        .map(|(key, value)| (key.as_str().to_string(), json_to_variant(value)))
        .collect()
}

/// `QVariant::toDouble(&ok)`.
fn variant_to_double(value: &Variant) -> Option<f64> {
    match value {
        Variant::Bool(b) => Some(f64::from(u8::from(*b))),
        Variant::Int(n) => Some(*n as f64),
        Variant::Double(d) => Some(*d),
        Variant::String(s) => brulion_qt::to_double(s),
        _ => None,
    }
}

/// A tool's input schema from a script's table: maps and lists as JSON objects and arrays; an
/// empty `properties` (a script's `{}`, which reads as a list) an object.
fn schema_json(value: &Variant, key: &str) -> Json {
    match value {
        Variant::Map(map) => {
            let mut out = Object::new();
            for (k, v) in map {
                out.insert(k.as_str(), schema_json(v, k));
            }
            Json::Object(out)
        }
        Variant::List(list) => {
            if list.is_empty() && key == "properties" {
                return Json::Object(Object::new());
            }
            Json::Array(list.iter().map(|v| schema_json(v, "")).collect())
        }
        other => variant_to_json(other),
    }
}

/// The text of an assistant's turn of the other provider (a conversation that changed provider):
/// Anthropic's text blocks, or an OpenAI-compatible message's content.
fn raw_text(raw: &Json) -> String {
    if raw.is_object() {
        return raw.get("content").to_qstring();
    }
    let mut text = String::new();
    for block in raw.items() {
        if block.get("type").to_qstring() == "text" {
            text.push_str(&block.get("text").to_qstring());
        }
    }
    text
}

/// `QJsonDocument::fromJson(bytes)`: the document, or null (undefined) when it does not parse.
fn from_json(bytes: &[u8]) -> Json {
    parse(bytes).unwrap_or(Json::Undefined)
}

/// The thoughts of an OpenAI-compatible message: llama.cpp's server, vLLM and DeepSeek say
/// reasoning_content, others reasoning.
fn reasoning_of(message: &Json) -> String {
    for key in ["reasoning_content", "reasoning"] {
        if let Some(text) = message.get(key).as_str()
            && !text.is_empty()
        {
            return text.to_string();
        }
    }
    String::new()
}

fn one_line(text: &str) -> String {
    let text = simplified(text);
    if utf16_len(&text) > 400 {
        format!("{}…", brulion_qt::left(&text, 399))
    } else {
        text
    }
}

/// What a failed HTTP exchange means to a user (the provider's own message when it has one).
fn http_error(status: u16, message: &str) -> String {
    let what = match status {
        400 => "the request was refused",
        401 => "the API key was refused",
        402 => "no credit left on the API account",
        403 => "not allowed for this key",
        404 => "no such model or address",
        413 => "the request is too large",
        429 => "too many requests, or no credit left: try again later",
        500 | 502 | 503 => "the provider had an error: try again later",
        529 => "the provider is overloaded: try again later",
        _ => "the provider answered with an error",
    };
    let what = format!("{what} (HTTP {status})");
    if message.is_empty() {
        what
    } else {
        format!("{what}: {}", one_line(message))
    }
}

// ---- A request from a script's table ---------------------------------------------------------------

/// `^[A-Za-z0-9_-]{1,64}$` as `QRegularExpression` matches it: `$` also before a final "\n".
fn is_tool_name(name: &str) -> bool {
    let name = name.strip_suffix('\n').unwrap_or(name);
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

struct Loading<'a> {
    images: Option<ImageLoader<'a>>,
    pictures: usize,
}

impl Loading<'_> {
    /// A message's pictures, loaded: an error when one cannot be sent.
    fn load(&mut self, names: Option<&Variant>, message: &mut Message) -> Result<(), String> {
        let Some(names) = given(names) else {
            return Ok(());
        };
        let Variant::List(list) = names else {
            return Err("images must be a list of picture names".into());
        };
        for v in list {
            let name = v.to_qstring().trim().to_string();
            if !matches!(v, Variant::String(_)) || name.is_empty() {
                return Err("images must be a list of picture names".into());
            }
            self.pictures += 1;
            if self.pictures > MAX_REQUEST_IMAGES {
                return Err(format!(
                    "at most {MAX_REQUEST_IMAGES} pictures in a request"
                ));
            }
            let Some(loader) = self.images else {
                return Err("pictures cannot be sent from here".into());
            };
            match loader(&name) {
                Ok(image) if !image.data.is_empty() => message.images.push(image),
                Ok(_) => return Err(format!("the picture \"{name}\": cannot be read")),
                Err(why) => {
                    let why = if why.is_empty() {
                        "cannot be read"
                    } else {
                        &why
                    };
                    return Err(format!("the picture \"{name}\": {why}"));
                }
            }
        }
        Ok(())
    }
}

/// A request from `brulion.ai`'s argument: `{prompt = "…"}` or `{messages = {…}}`, with system,
/// model, maxTokens (1–128000), effort, thoughts (a boolean) and tools; `Err` says why it is not
/// one. A message is `{role, content}`, an assistant's `{role = "assistant", raw = reply.raw}` or
/// a user's `{role = "user", results = {{id, content, isError?}}}`; the last one is the user's.
/// Pictures: `images = {"name", …}` next to `prompt`, or in a user's message with content — at
/// most [`MAX_REQUEST_IMAGES`] in a request, each loaded by `images` (without a loader a request
/// with pictures is refused).
pub fn request_from(table: &VariantMap, images: Option<ImageLoader>) -> Result<Request, String> {
    let mut r = Request::default();
    let mut chars: usize = 0;
    let mut loading = Loading {
        images,
        pictures: 0,
    };
    let prompt = given(table.get("prompt"));
    let messages = table.get("messages");
    if let Some(prompt) = prompt {
        let Variant::String(prompt) = prompt else {
            return Err("prompt must be a text".into());
        };
        let mut message = text_message("user", prompt);
        loading.load(table.get("images"), &mut message)?;
        r.messages.push(message);
    } else if let Some(Variant::List(list)) = messages {
        for m in list {
            let empty = VariantMap::new();
            let map = match m {
                Variant::Map(map) => map,
                _ => &empty,
            };
            let role = map.get("role").map(Variant::to_qstring).unwrap_or_default();
            if role != "user" && role != "assistant" {
                return Err("a message's role must be \"user\" or \"assistant\"".into());
            }
            let mut message = text_message(&role, "");
            let raw = given(map.get("raw"));
            let results = given(map.get("results"));
            if let (true, Some(raw)) = (role == "assistant", raw) {
                // A reply's turn sent back verbatim (its thinking blocks are checked by the API).
                message.raw = raw.to_qstring().into_bytes();
                let doc = parse(&message.raw);
                let container = matches!(doc, Ok(Json::Array(_) | Json::Object(_)));
                if !matches!(raw, Variant::String(_)) || !container {
                    return Err("an assistant's raw must be a reply's raw, unchanged".into());
                }
                chars += message.raw.len();
            } else if let (true, Some(results)) = (role == "user", results) {
                let list = match results {
                    Variant::List(list) if !list.is_empty() => list,
                    _ => return Err("results must be a list of {id, content, isError?}".into()),
                };
                for v in list {
                    let result = match v {
                        Variant::Map(map) => map,
                        _ => &empty,
                    };
                    let id = result
                        .get("id")
                        .map(Variant::to_qstring)
                        .unwrap_or_default();
                    let content = result.get("content");
                    if id.is_empty() || !matches!(content, Some(Variant::String(_))) {
                        return Err("a result needs the call's id and a content text".into());
                    }
                    let content = content.map(Variant::to_qstring).unwrap_or_default();
                    chars += utf16_len(&content);
                    message.results.push(ToolResult {
                        id,
                        content,
                        is_error: result.get("isError").is_some_and(variant_to_bool),
                    });
                }
            } else {
                let Some(Variant::String(content)) = map.get("content") else {
                    return Err("a message's content must be a text".into());
                };
                message.content = content.clone();
                if let Some(names) = given(map.get("images")) {
                    if role != "user" {
                        return Err("only a user's message has pictures".into());
                    }
                    loading.load(Some(names), &mut message)?;
                }
            }
            r.messages.push(message);
        }
        if r.messages.last().is_none_or(|m| m.role != "user") {
            return Err("the last message must be the user's".into());
        }
    } else {
        return Err("the request needs a prompt (or messages)".into());
    }
    for m in &r.messages {
        chars += utf16_len(&m.content);
    }
    if let Some(tools) = given(table.get("tools")) {
        let Variant::List(list) = tools else {
            return Err("tools must be a list of {name, description, input}".into());
        };
        for v in list {
            let empty = VariantMap::new();
            let map = match v {
                Variant::Map(map) => map,
                _ => &empty,
            };
            let name = map.get("name").map(Variant::to_qstring).unwrap_or_default();
            let description = map
                .get("description")
                .map(Variant::to_qstring)
                .unwrap_or_default();
            if !is_tool_name(&name) {
                return Err(format!(
                    "a tool's name must be letters, digits, _ or - (at most 64): \"{name}\""
                ));
            }
            if r.tools.iter().any(|t| t.name == name) {
                return Err(format!("two tools are named \"{name}\""));
            }
            let mut schema = match given(map.get("input")) {
                Some(input) => schema_json(input, "").to_object(),
                None => Object::new(),
            };
            if !schema.contains_key("type") {
                schema.insert("type", "object");
            }
            if schema.value("type").to_qstring() != "object" {
                return Err("a tool's input must be a schema of type \"object\"".into());
            }
            if !schema.contains_key("properties") {
                schema.insert("properties", Json::Object(Object::new()));
            }
            chars += utf16_len(&description) + compact(&Json::Object(schema.clone())).len();
            r.tools.push(Tool {
                name,
                description,
                schema,
            });
        }
        if r.tools.len() > 64 {
            return Err("at most 64 tools".into());
        }
    }
    if let Some(system) = given(table.get("system")) {
        let Variant::String(system) = system else {
            return Err("system must be a text".into());
        };
        r.system = system.clone();
        chars += utf16_len(system);
    }
    if chars > MAX_REQUEST_CHARS {
        return Err(format!(
            "the request is too long ({chars} characters; at most {MAX_REQUEST_CHARS})"
        ));
    }
    if let Some(model) = given(table.get("model")) {
        r.model = model.to_qstring().trim().to_string();
    }
    if let Some(max) = given(table.get("maxTokens")) {
        match variant_to_double(max) {
            Some(n) if n.is_finite() && (1.0..=128_000.0).contains(&n) && n == n.floor() => {
                r.max_tokens = n as i64;
            }
            _ => return Err("maxTokens must be a whole number from 1 to 128000".into()),
        }
    }
    if let Some(effort) = given(table.get("effort")) {
        r.effort = effort.to_qstring();
        if !EFFORTS.contains(&r.effort.as_str()) {
            return Err(format!("effort must be one of: {}", EFFORTS.join(", ")));
        }
    }
    if let Some(thoughts) = given(table.get("thoughts")) {
        let Variant::Bool(thoughts) = thoughts else {
            return Err("thoughts must be true or false".into());
        };
        r.thoughts = *thoughts;
    }
    Ok(r)
}

/// `QVariant::toBool()`.
fn variant_to_bool(value: &Variant) -> bool {
    match value {
        Variant::Bool(b) => *b,
        Variant::Int(n) => *n != 0,
        Variant::Double(d) => *d != 0.0,
        Variant::String(s) => !(s.is_empty() || s == "0" || s.eq_ignore_ascii_case("false")),
        _ => false,
    }
}

// ---- The HTTP request and its answer ------------------------------------------------------------------

/// `sync::HttpRequest`, as far as the requests of this module use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpCall {
    /// "POST"
    pub method: String,
    /// `QUrl::toEncoded()`.
    pub url: String,
    /// Names in lower case, as the C++ writes them.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub timeout_ms: u32,
    /// The time limit counts only the time without data (an answer read while it comes).
    pub timeout_while_idle: bool,
}

impl HttpCall {
    /// A header's value (case-insensitive name), "" when absent.
    pub fn header(&self, name: &str) -> String {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    }

    pub fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
    }

    /// The request as the host's [`Http`] takes it.
    pub fn to_host(&self) -> HostRequest {
        HostRequest {
            method: self.method.clone(),
            url: self.url.clone(),
            headers: self
                .headers
                .iter()
                .map(|(n, v)| Header::new(n.clone(), v.clone()))
                .collect(),
            body: self.body.clone(),
            timeout_ms: self.timeout_ms,
        }
    }

    /// The body parsed as the JSON object it is.
    pub fn body_json(&self) -> Json {
        from_json(&self.body)
    }
}

/// `sync::HttpResponse`, as far as the answers of this module use it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Response {
    /// 0 = no HTTP answer (see `network_error`).
    pub status: u16,
    pub body: Vec<u8>,
    /// Transport failure (DNS, refused, TLS, timeout).
    pub network_error: String,
    /// The time limit expired.
    pub timed_out: bool,
}

impl Response {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            body: body.into(),
            ..Self::default()
        }
    }

    /// What the host's [`Http`] gave.
    pub fn from_result(result: HttpResult) -> Self {
        match result {
            Ok(response) => Self {
                status: response.status,
                body: response.body,
                ..Self::default()
            },
            Err(HttpError::Network(message)) => Self {
                network_error: message,
                ..Self::default()
            },
            Err(HttpError::Timeout) => Self {
                timed_out: true,
                network_error: "timeout".into(),
                ..Self::default()
            },
            Err(HttpError::Cancelled) => Self {
                network_error: "cancelled".into(),
                ..Self::default()
            },
        }
    }
}

fn user_block(blocks: Vec<Json>, role: &str) -> Json {
    Json::Object(object(vec![
        ("role", Json::from(role)),
        ("content", Json::Array(blocks)),
    ]))
}

/// The HTTP request for `request` with `settings`; `Err` says why it cannot be made. `stream`:
/// the answer comes as server-sent events while it is written ([`StreamReader`]).
pub fn http_request(
    settings: &Settings,
    request: &Request,
    stream: bool,
) -> Result<HttpCall, String> {
    settings.check()?;
    if settings.provider == LOCAL {
        // Answered on the device (Client::send hands it to the LocalBackend): nothing to send.
        return Err("the model on this device takes no network request".into());
    }
    let model = model_of(settings, request);
    let mut headers: Vec<(String, String)> =
        vec![("content-type".into(), "application/json".into())];
    let mut messages: Vec<Json> = Vec::new();
    let mut body = object(vec![("model", Json::from(model.as_str()))]);
    let url;
    if settings.provider == ANTHROPIC {
        // Anthropic's Messages API.
        url = Url::new(&format!("{}/v1/messages", base_of(settings)));
        if !settings.api_key.is_empty() {
            headers.push(("x-api-key".into(), settings.api_key.trim().into()));
        }
        headers.push(("anthropic-version".into(), "2023-06-01".into()));
        if settings.browser {
            headers.push((
                "anthropic-dangerous-direct-browser-access".into(),
                "true".into(),
            ));
        }
        for m in &request.messages {
            if !m.raw.is_empty() {
                // The assistant's content blocks as they came (thinking blocks included).
                let raw = from_json(&m.raw);
                let content = if raw.is_array() {
                    raw.clone()
                } else {
                    Json::from(raw_text(&raw))
                };
                messages.push(Json::Object(object(vec![
                    ("role", Json::from("assistant")),
                    ("content", content),
                ])));
            } else if !m.results.is_empty() {
                // Every result of one turn in one message.
                let blocks = m
                    .results
                    .iter()
                    .map(|result| {
                        let mut block = object(vec![
                            ("type", Json::from("tool_result")),
                            ("tool_use_id", Json::from(result.id.as_str())),
                            ("content", Json::from(result.content.as_str())),
                        ]);
                        if result.is_error {
                            block.insert("is_error", true);
                        }
                        Json::Object(block)
                    })
                    .collect();
                messages.push(user_block(blocks, "user"));
            } else if !m.images.is_empty() {
                // The pictures first, then the text about them.
                let mut blocks: Vec<Json> = m
                    .images
                    .iter()
                    .map(|image| {
                        Json::Object(object(vec![
                            ("type", Json::from("image")),
                            (
                                "source",
                                Json::Object(object(vec![
                                    ("type", Json::from("base64")),
                                    ("media_type", Json::from(image.media_type.as_str())),
                                    ("data", Json::from(brulion_qt::base64::encode(&image.data))),
                                ])),
                            ),
                        ]))
                    })
                    .collect();
                if !m.content.is_empty() {
                    blocks.push(Json::Object(object(vec![
                        ("type", Json::from("text")),
                        ("text", Json::from(m.content.as_str())),
                    ])));
                }
                messages.push(user_block(blocks, &m.role));
            } else {
                messages.push(Json::Object(object(vec![
                    ("role", Json::from(m.role.as_str())),
                    ("content", Json::from(m.content.as_str())),
                ])));
            }
        }
        body.insert(
            "max_tokens",
            if request.max_tokens > 0 {
                request.max_tokens
            } else {
                DEFAULT_MAX_TOKENS
            },
        );
        body.insert("messages", Json::Array(messages));
        if !request.tools.is_empty() {
            let tools = request
                .tools
                .iter()
                .map(|tool| {
                    Json::Object(object(vec![
                        ("name", Json::from(tool.name.as_str())),
                        ("description", Json::from(tool.description.as_str())),
                        ("input_schema", Json::Object(tool.schema.clone())),
                    ]))
                })
                .collect();
            body.insert("tools", Json::Array(tools));
        }
        if !request.system.is_empty() {
            body.insert("system", request.system.as_str());
        }
        if !request.effort.is_empty() {
            body.insert(
                "output_config",
                Json::Object(object(vec![(
                    "effort",
                    Json::from(request.effort.as_str()),
                )])),
            );
        }
        // Its thinking shown: a summary in its thinking blocks (else they come empty). Only the
        // models that think anyway get it — the request costs the same — and take `display`.
        if request.thoughts && shows_thinking(&model) {
            body.insert(
                "thinking",
                Json::Object(object(vec![
                    ("type", Json::from("adaptive")),
                    ("display", Json::from("summarized")),
                ])),
            );
        }
        // A request a model's safeguards decline is answered by the model Anthropic recommends
        // for that kind of request instead of coming back as a refusal.
        if takes_fallbacks(&model) {
            headers.push((
                "anthropic-beta".into(),
                "server-side-fallback-2026-07-01".into(),
            ));
            body.insert("fallbacks", "default");
        }
    } else {
        // An OpenAI-compatible chat API.
        url = Url::new(&format!("{}/chat/completions", base_of(settings)));
        if !settings.api_key.trim().is_empty() {
            headers.push((
                "authorization".into(),
                format!("Bearer {}", settings.api_key.trim()),
            ));
        }
        if !request.system.is_empty() {
            messages.push(Json::Object(object(vec![
                ("role", Json::from("system")),
                ("content", Json::from(request.system.as_str())),
            ])));
        }
        for m in &request.messages {
            if !m.raw.is_empty() {
                // The assistant's message as it came (its tool_calls included).
                let raw = from_json(&m.raw);
                messages.push(match raw {
                    Json::Object(_) => raw,
                    other => Json::Object(object(vec![
                        ("role", Json::from("assistant")),
                        ("content", Json::from(raw_text(&other))),
                    ])),
                });
            } else if !m.results.is_empty() {
                for result in &m.results {
                    let content = if result.is_error {
                        format!("Error: {}", result.content)
                    } else {
                        result.content.clone()
                    };
                    messages.push(Json::Object(object(vec![
                        ("role", Json::from("tool")),
                        ("tool_call_id", Json::from(result.id.as_str())),
                        ("content", Json::from(content)),
                    ])));
                }
            } else if !m.images.is_empty() {
                // The pictures (data: addresses) first, then the text about them.
                let mut parts: Vec<Json> = m
                    .images
                    .iter()
                    .map(|image| {
                        let url = format!(
                            "data:{};base64,{}",
                            image.media_type,
                            brulion_qt::base64::encode(&image.data)
                        );
                        Json::Object(object(vec![
                            ("type", Json::from("image_url")),
                            (
                                "image_url",
                                Json::Object(object(vec![("url", Json::from(url))])),
                            ),
                        ]))
                    })
                    .collect();
                if !m.content.is_empty() {
                    parts.push(Json::Object(object(vec![
                        ("type", Json::from("text")),
                        ("text", Json::from(m.content.as_str())),
                    ])));
                }
                messages.push(user_block(parts, &m.role));
            } else {
                messages.push(Json::Object(object(vec![
                    ("role", Json::from(m.role.as_str())),
                    ("content", Json::from(m.content.as_str())),
                ])));
            }
        }
        body.insert("messages", Json::Array(messages));
        if !request.tools.is_empty() {
            let tools = request
                .tools
                .iter()
                .map(|tool| {
                    Json::Object(object(vec![
                        ("type", Json::from("function")),
                        (
                            "function",
                            Json::Object(object(vec![
                                ("name", Json::from(tool.name.as_str())),
                                ("description", Json::from(tool.description.as_str())),
                                ("parameters", Json::Object(tool.schema.clone())),
                            ])),
                        ),
                    ]))
                })
                .collect();
            body.insert("tools", Json::Array(tools));
        }
        // OpenAI's own API takes max_completion_tokens (its newer models refuse max_tokens);
        // compatible servers take max_tokens.
        if request.max_tokens > 0 {
            body.insert(
                if url.host() == "api.openai.com" {
                    "max_completion_tokens"
                } else {
                    "max_tokens"
                },
                request.max_tokens,
            );
        }
        // (The counts come in a last event of their own.)
        if stream {
            body.insert(
                "stream_options",
                Json::Object(object(vec![("include_usage", Json::Bool(true))])),
            );
        }
    }
    let mut timeout_while_idle = false;
    if stream {
        body.insert("stream", true);
        timeout_while_idle = true; // (a long answer goes on as long as it keeps coming)
    }
    if !url.is_valid() || (url.scheme() != "https" && url.scheme() != "http") {
        return Err(format!("not a web address: {}", base_of(settings)));
    }
    Ok(HttpCall {
        method: "POST".into(),
        url: url.to_encoded(),
        headers,
        body: compact(&Json::Object(body)).into_bytes(),
        timeout_ms: TIMEOUT_MS,
        timeout_while_idle,
    })
}

/// The answer to an [`http_request`]: the text (Anthropic: the text blocks; OpenAI: the first
/// choice), or an error — refusals, HTTP errors with the provider's message, no connection.
pub fn read_reply(settings: &Settings, response: &Response) -> Reply {
    let mut reply = Reply::default();
    if response.status == 0 {
        reply.error = if response.timed_out {
            format!("no answer in {} minutes", TIMEOUT_MS / 60_000)
        } else {
            format!("no connection: {}", one_line(&response.network_error))
        };
        return reply;
    }
    let doc = parse(&response.body);
    let json = match &doc {
        Ok(Json::Object(object)) => Json::Object(object.clone()),
        _ => Json::Object(Object::new()),
    };
    if !(200..300).contains(&response.status) {
        // Anthropic: {"type": "error", "error": {"type", "message"}}; OpenAI: {"error": {"message"}}.
        let err = json.get("error");
        let message = if err.is_object() {
            err.get("message").to_qstring()
        } else {
            err.to_qstring()
        };
        reply.error = http_error(response.status, &message);
        return reply;
    }
    if !matches!(doc, Ok(Json::Object(_))) {
        reply.error = "the answer is not JSON".into();
        return reply;
    }
    reply.model = json.get("model").to_qstring();
    if settings.provider == ANTHROPIC {
        reply.stop_reason = json.get("stop_reason").to_qstring();
        if reply.stop_reason == "refusal" {
            reply.error = "the model declined to answer".into();
            return reply;
        }
        let mut text = String::new();
        let mut thoughts: Vec<String> = Vec::new();
        let content = json.get("content").to_array();
        for block in &content {
            let kind = block.get("type").to_qstring();
            if kind == "text" {
                text.push_str(&block.get("text").to_qstring());
            } else if kind == "thinking" && !block.get("thinking").to_qstring().trim().is_empty() {
                thoughts.push(block.get("thinking").to_qstring().trim().to_string());
            } else if kind == "tool_use" {
                reply.tool_calls.push(ToolCall {
                    id: block.get("id").to_qstring(),
                    name: block.get("name").to_qstring(),
                    input: object_to_map(&block.get("input").to_object()),
                });
            }
        }
        reply.text = text;
        reply.thoughts = thoughts.join("\n\n");
        reply.raw = compact(&Json::Array(content)).into_bytes();
        let usage = json.get("usage");
        reply.input_tokens = usage.get("input_tokens").to_integer();
        reply.output_tokens = usage.get("output_tokens").to_integer();
    } else {
        let choices = json.get("choices").to_array();
        let Some(first) = choices.first() else {
            reply.error = "the answer has no text".into();
            return reply;
        };
        reply.stop_reason = first.get("finish_reason").to_qstring();
        let message = first.get("message").to_object();
        let message = Json::Object(message);
        if let Some(refusal) = message.as_object().and_then(|o| o.get("refusal"))
            && !refusal.is_null()
        {
            reply.error = format!(
                "the model declined to answer: {}",
                one_line(&refusal.to_qstring())
            );
            return reply;
        }
        reply.text = message.get("content").to_qstring();
        reply.thoughts = reasoning_of(&message).trim().to_string();
        for (idx, call) in message.get("tool_calls").to_array().into_iter().enumerate() {
            let function = call.get("function");
            // The arguments are normally a JSON text (an object), though some compatible servers
            // (e.g. Ollama proxies) may serialize them directly as a JSON object.
            let raw_args = function.get("arguments");
            let arguments = if raw_args.is_object() {
                raw_args.clone()
            } else {
                from_json(raw_args.to_qstring().as_bytes())
            };
            let raw_id = call.get("id").to_qstring();
            let id = if raw_id.is_empty() {
                format!("call_{idx}")
            } else {
                raw_id
            };
            reply.tool_calls.push(ToolCall {
                id,
                name: function.get("name").to_qstring(),
                input: match &arguments {
                    Json::Object(object) => object_to_map(object),
                    _ => VariantMap::new(),
                },
            });
        }
        reply.raw = compact(&message).into_bytes();
        let usage = json.get("usage");
        reply.input_tokens = usage.get("prompt_tokens").to_integer();
        reply.output_tokens = usage.get("completion_tokens").to_integer();
    }
    reply.ok = true;
    reply
}

// ---- An answer read while it comes ---------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct OpenAiCall {
    id: String,
    name: String,
    arguments: String,
}

/// An answer that comes as server-sent events ([`http_request`] with `stream`), read while it
/// comes: [`feed`](Self::feed) takes the body's pieces as they arrive (an event may span pieces),
/// [`partial`](Self::partial) is what the model has written so far, and
/// [`message`](Self::message) the answer as the provider gives it at once, which [`read_reply`]
/// reads.
#[derive(Debug, Clone)]
pub struct StreamReader {
    anthropic: bool,
    /// A line not ended yet.
    line: Vec<u8>,
    /// The last character was a `\r`.
    after_cr: bool,
    /// The data of the event being read.
    data: Vec<u8>,
    partial: Partial,
    error: String,
    /// Anthropic: its message_start's message, then its deltas.
    message: Object,
    /// Anthropic: the content blocks, by index.
    blocks: Vec<Object>,
    /// Anthropic: a tool_use block's input JSON so far, by index.
    inputs: Vec<String>,
    model: String,
    text: String,
    refusal: String,
    /// The server's name for the thoughts: "reasoning_content" | "reasoning".
    thoughts_key: String,
    finish: String,
    usage: Object,
    calls: Vec<OpenAiCall>,
}

impl StreamReader {
    pub fn new(provider: &str) -> Self {
        Self {
            anthropic: provider == ANTHROPIC,
            line: Vec::new(),
            after_cr: false,
            data: Vec::new(),
            partial: Partial::default(),
            error: String::new(),
            message: Object::new(),
            blocks: Vec::new(),
            inputs: Vec::new(),
            model: String::new(),
            text: String::new(),
            refusal: String::new(),
            thoughts_key: String::new(),
            finish: String::new(),
            usage: Object::new(),
            calls: Vec::new(),
        }
    }

    /// What the model has written so far.
    pub fn partial(&self) -> &Partial {
        &self.partial
    }

    /// An error the provider sent in the stream ("": none).
    pub fn error(&self) -> &str {
        &self.error
    }

    /// The next piece of the body; true when [`partial`](Self::partial) changed.
    pub fn feed(&mut self, piece: &[u8]) -> bool {
        // Server-sent events: lines ending in \n, \r\n or \r; "data: …" lines, joined, make an
        // event's data, an empty line ends it; "event:", "id:", comments (":") and the rest are
        // not needed.
        let mut changed = false;
        for &c in piece {
            if c == b'\r' || (c == b'\n' && !self.after_cr) {
                let line = std::mem::take(&mut self.line);
                changed = self.on_line(&line) || changed;
            } else if c != b'\n' {
                self.line.push(c);
            }
            self.after_cr = c == b'\r'; // (the \n of a \r\n ends no second line)
        }
        changed
    }

    fn on_line(&mut self, text: &[u8]) -> bool {
        if text.is_empty() {
            if self.data.is_empty() {
                return false;
            }
            let data = std::mem::take(&mut self.data);
            return self.event(&data);
        }
        let Some(mut value) = text.strip_prefix(b"data:") else {
            return false;
        };
        if let Some(rest) = value.strip_prefix(b" ") {
            value = rest;
        }
        if !self.data.is_empty() {
            self.data.push(b'\n');
        }
        self.data.extend_from_slice(value);
        false
    }

    fn event(&mut self, data: &[u8]) -> bool {
        if data == b"[DONE]" {
            return false;
        }
        let Ok(Json::Object(event)) = parse(data) else {
            return false;
        };
        let event = Json::Object(event);
        // Anthropic: {"type": "error", "error": {"type", "message"}}; OpenAI: {"error": {"message"}}.
        let err = event.get("error");
        if !err.is_undefined() && !err.is_null() {
            self.error = if err.is_object() {
                err.get("message").to_qstring()
            } else {
                err.to_qstring()
            };
            if self.error.is_empty() {
                self.error = "the provider stopped the answer".into();
            }
            return false;
        }
        if self.anthropic {
            self.anthropic_event(&event)
        } else {
            self.openai_event(&event)
        }
    }

    fn anthropic_event(&mut self, event: &Json) -> bool {
        let kind = event.get("type").to_qstring();
        let index = event.get("index").to_integer_or(-1);
        if kind == "message_start" {
            self.message = event.get("message").to_object();
            return false;
        }
        if kind == "content_block_start" && (0..4096).contains(&index) {
            let index = index as usize;
            while self.blocks.len() <= index {
                self.blocks.push(Object::new());
                self.inputs.push(String::new());
            }
            self.blocks[index] = event.get("content_block").to_object();
            let block_kind = self.blocks[index].value("type").to_qstring();
            if block_kind == "text" || block_kind == "thinking" {
                let start = self.blocks[index].value(&block_kind).to_qstring();
                if start.is_empty() {
                    return false;
                }
                if block_kind == "text" {
                    self.partial.text.push_str(&start);
                } else {
                    self.partial.thoughts.push_str(&start);
                }
                return true;
            }
            return false;
        }
        if kind == "content_block_delta" && index >= 0 && (index as usize) < self.blocks.len() {
            let index = index as usize;
            let delta = event.get("delta");
            let delta_kind = delta.get("type").to_qstring();
            let block = &mut self.blocks[index];
            let append = |block: &mut Object, key: &str, more: &str| {
                let joined = format!("{}{more}", block.value(key).to_qstring());
                block.insert(key, joined);
            };
            if delta_kind == "text_delta" {
                let more = delta.get("text").to_qstring();
                append(block, "text", &more);
                self.partial.text.push_str(&more);
                return !more.is_empty();
            }
            if delta_kind == "thinking_delta" {
                let more = delta.get("thinking").to_qstring();
                append(block, "thinking", &more);
                self.partial.thoughts.push_str(&more);
                return !more.is_empty();
            }
            if delta_kind == "signature_delta" {
                append(block, "signature", &delta.get("signature").to_qstring());
            } else if delta_kind == "input_json_delta" {
                self.inputs[index].push_str(&delta.get("partial_json").to_qstring());
            } else if delta_kind == "citations_delta" {
                let mut citations = block.value("citations").to_array();
                citations.push(delta.get("citation").clone());
                block.insert("citations", Json::Array(citations));
            }
            return false;
        }
        if kind == "content_block_stop" && index >= 0 && (index as usize) < self.blocks.len() {
            let index = index as usize;
            let block = &mut self.blocks[index];
            let block_kind = block.value("type").to_qstring();
            if block_kind == "tool_use" || block_kind == "server_tool_use" {
                // The input as one JSON object ("" when the call takes no arguments).
                match parse(self.inputs[index].as_bytes()) {
                    Ok(Json::Object(input)) => block.insert("input", Json::Object(input)),
                    _ => {
                        if self.inputs[index].trim().is_empty() && !block.value("input").is_object()
                        {
                            block.insert("input", Json::Object(Object::new()));
                        }
                    }
                }
            }
            return false;
        }
        if kind == "message_delta" {
            let delta = event.get("delta").to_object();
            for (key, value) in delta.iter() {
                self.message.insert(key.clone(), value.clone());
            }
            // The counts so far (output_tokens: all of the answer's).
            let mut usage = self.message.value("usage").to_object();
            let more = event.get("usage").to_object();
            for (key, value) in more.iter() {
                if !value.is_null() {
                    usage.insert(key.clone(), value.clone());
                }
            }
            self.message.insert("usage", Json::Object(usage));
        }
        false
    }

    fn openai_event(&mut self, event: &Json) -> bool {
        let model = event.get("model").to_qstring();
        if !model.is_empty() {
            self.model = model;
        }
        if event.get("usage").is_object() {
            self.usage = event.get("usage").to_object();
        }
        let mut changed = false;
        for choice in event.get("choices").to_array() {
            if choice.get("index").to_integer_or(0) != 0 {
                continue; // (the first choice is the answer)
            }
            let delta = if choice.get("delta").is_object() {
                choice.get("delta")
            } else {
                choice.get("message")
            };
            let more = delta.get("content").to_qstring();
            if !more.is_empty() {
                self.text.push_str(&more);
                self.partial.text.push_str(&more);
                changed = true;
            }
            let more = delta.get("refusal").to_qstring();
            if !more.is_empty() {
                self.refusal.push_str(&more);
            }
            // Thoughts: llama.cpp's server, vLLM and DeepSeek say reasoning_content, others
            // reasoning. Never append both when a proxy emits both fields in the same delta.
            for key in ["reasoning_content", "reasoning"] {
                let more = delta.get(key).to_qstring();
                if more.is_empty() {
                    continue;
                }
                self.thoughts_key = key.into();
                self.partial.thoughts.push_str(&more);
                changed = true;
                break;
            }
            for call in delta.get("tool_calls").to_array() {
                let function = call.get("function");
                let id = call.get("id").to_qstring();
                let name = function.get("name").to_qstring();
                // A call by its index; tolerate servers (such as Ollama) that omit `index`, emit
                // `id: null` on continuation chunks, or reuse `index: 0` across distinct call ids.
                let mut at = call.get("index").to_integer_or(-1);
                if at < 0 {
                    if !id.is_empty() {
                        at = self
                            .calls
                            .iter()
                            .position(|c| c.id == id)
                            .unwrap_or(self.calls.len()) as i64;
                    } else {
                        let starts_new_without_id = !self.calls.is_empty()
                            && !name.is_empty()
                            && !self.calls.last().unwrap().arguments.is_empty();
                        at = if self.calls.is_empty() || starts_new_without_id {
                            self.calls.len() as i64
                        } else {
                            self.calls.len() as i64 - 1
                        };
                    }
                } else if (at as usize) < self.calls.len() {
                    let existing = &self.calls[at as usize];
                    if !id.is_empty() && !existing.id.is_empty() && existing.id != id {
                        at = self
                            .calls
                            .iter()
                            .position(|c| c.id == id)
                            .unwrap_or(self.calls.len()) as i64;
                    } else if id.is_empty()
                        && !name.is_empty()
                        && !existing.name.is_empty()
                        && !existing.arguments.is_empty()
                    {
                        at = self.calls.len() as i64;
                    }
                }
                if at >= 256 {
                    continue;
                }
                let at = at as usize;
                while self.calls.len() <= at {
                    self.calls.push(OpenAiCall::default());
                }
                let c = &mut self.calls[at];
                if !id.is_empty() {
                    c.id = id;
                }
                if !name.is_empty() {
                    c.name.push_str(&name);
                }
                let raw_args = function.get("arguments");
                if raw_args.is_object() {
                    c.arguments.push_str(&compact(raw_args));
                } else {
                    c.arguments.push_str(&raw_args.to_qstring());
                }
            }
            let finish = choice.get("finish_reason").to_qstring();
            if !finish.is_empty() {
                self.finish = finish;
            }
        }
        changed
    }

    /// The answer so far as one JSON object (after the last event: all of it).
    pub fn message(&self) -> Object {
        if self.anthropic {
            let mut message = self.message.clone();
            // After a fallback in the middle of the answer (the server's: the same request on
            // another model, on the same stream), what came before its last `fallback` block is
            // sent back without the declined part's thinking and tool calls — its text is the
            // answer's start.
            let boundary = self
                .blocks
                .iter()
                .rposition(|b| b.value("type").to_qstring() == "fallback");
            let mut content: Vec<Json> = Vec::new();
            for (i, block) in self.blocks.iter().enumerate() {
                if block.is_empty() {
                    continue;
                }
                let kind = block.value("type").to_qstring();
                if boundary.is_some_and(|b| i < b) && kind != "text" && kind != "fallback" {
                    continue;
                }
                content.push(Json::Object(block.clone()));
            }
            message.insert("content", Json::Array(content));
            return message;
        }
        let mut message = object(vec![("role", Json::from("assistant"))]);
        message.insert(
            "content",
            if !self.text.is_empty() || self.calls.is_empty() {
                Json::from(self.text.as_str())
            } else {
                Json::Null
            },
        );
        if !self.partial.thoughts.is_empty() {
            message.insert(self.thoughts_key.as_str(), self.partial.thoughts.as_str());
        }
        if !self.refusal.is_empty() {
            message.insert("refusal", self.refusal.as_str());
        }
        if !self.calls.is_empty() {
            let calls = self
                .calls
                .iter()
                .enumerate()
                .map(|(idx, call)| {
                    let id = if call.id.is_empty() {
                        format!("call_{idx}")
                    } else {
                        call.id.clone()
                    };
                    Json::Object(object(vec![
                        ("id", Json::from(id)),
                        ("type", Json::from("function")),
                        (
                            "function",
                            Json::Object(object(vec![
                                ("name", Json::from(call.name.as_str())),
                                ("arguments", Json::from(call.arguments.as_str())),
                            ])),
                        ),
                    ]))
                })
                .collect();
            message.insert("tool_calls", Json::Array(calls));
        }
        let mut completion = object(vec![
            ("model", Json::from(self.model.as_str())),
            (
                "choices",
                Json::Array(vec![Json::Object(object(vec![
                    ("index", Json::Integer(0)),
                    ("message", Json::Object(message)),
                    ("finish_reason", Json::from(self.finish.as_str())),
                ]))]),
            ),
        ]);
        if !self.usage.is_empty() {
            completion.insert("usage", Json::Object(self.usage.clone()));
        }
        completion
    }
}

/// The answer to a streamed [`http_request`]: its events read ([`StreamReader`]) as [`read_reply`]
/// reads an answer that came at once — which it also reads as such when a server answered at
/// once (an error, a server that does not stream).
pub fn read_stream(settings: &Settings, response: &Response) -> Reply {
    if response.timed_out {
        return Reply::failed(format!(
            "nothing more came for {} minutes",
            TIMEOUT_MS / 60_000
        ));
    }
    // An error's answer (JSON), no answer at all, or a server that answered at once.
    let trimmed = response
        .body
        .iter()
        .position(|b| !b.is_ascii_whitespace() && *b != 0x0b)
        .map(|at| &response.body[at..]);
    if !(200..300).contains(&response.status) || trimmed.is_some_and(|b| b.starts_with(b"{")) {
        return read_reply(settings, response);
    }
    let mut reader = StreamReader::new(&settings.provider);
    reader.feed(&response.body);
    reader.feed(b"\n\n"); // (a last event without its empty line)
    if !reader.error().is_empty() {
        return Reply::failed(format!(
            "the provider stopped the answer: {}",
            one_line(reader.error())
        ));
    }
    let whole = Response {
        body: compact(&Json::Object(reader.message())).into_bytes(),
        ..response.clone()
    };
    read_reply(settings, &whole)
}

// ---- Requests ----------------------------------------------------------------------------------------

/// A task for the host's event loop. Not `Send`: it runs on the host's main thread, where the
/// callers' single-threaded state lives (R7).
pub type Task = Box<dyn FnOnce()>;
/// Runs a task from the event loop, never inside the call.
pub type Post = Rc<dyn Fn(Task)>;
/// Called once with the answer, on the host's main thread.
pub type DoneCallback = Box<dyn FnOnce(&Reply)>;
/// Called with the answer so far, as often as it changes. The one callback that is `Send`: a model
/// on the device writes on a worker thread, and its [`LocalBackend`] hands each state of the
/// answer on from there (a provider on the network calls it on the main thread).
pub type PartialCallback = Arc<dyn Fn(&Partial) + Send + Sync>;
/// The body's pieces of a streamed answer, in order, on the host's main thread.
pub type DataCallback = Box<dyn FnMut(&[u8])>;

/// An [`Http`] that hands the body of an answer on as it arrives (`HttpRequest::onData`: an
/// answer read while it comes — a model's, as server-sent events). The response still carries all
/// of it. A host without it implements [`Http`] only: the answer then comes whole at the end.
pub trait StreamingHttp: Http {
    /// As [`Http::send`]; `on_data` gets each piece of a 2xx answer's body, on the host's main
    /// thread, before `done`.
    fn send_streaming(
        &self,
        request: HostRequest,
        on_data: DataCallback,
        done: HttpCallback,
    ) -> RequestId;
}

/// What the provider "local" is answered by: the app's model runner in builds that have one.
/// [`Client::send`] calls it on the host's main thread (so it is not `Send`: it may hold the
/// [`Post`]); the model itself runs on its own worker thread, which only `partial` and `stopped`
/// reach. `done` is called once, from the event loop (the main thread); `partial` (when given) gets the answer while the
/// model writes it; `stopped` set ([`Pending::stop`], or the backend's own: a model removed) ends
/// the request — a model writing it stops, one still waiting is never asked.
pub trait LocalBackend {
    fn send(
        &self,
        settings: &Settings,
        request: &Request,
        done: DoneCallback,
        partial: Option<PartialCallback>,
        stopped: Arc<AtomicBool>,
    );

    /// The model `id` answers with ("": the default) — the app's own models of the user too;
    /// nothing for an unknown one.
    fn model(&self, id: &str) -> Option<LocalModel> {
        local_model(id).cloned()
    }

    /// The tokens it holds at once (0: not known).
    fn context_tokens(&self, _model: &LocalModel) -> i32 {
        0
    }
}

/// What a model's worker thread reaches (through the partial answers' callback).
struct Shared {
    partial: Option<PartialCallback>,
    /// `done` was called (or is on its way).
    over: bool,
}

/// A request's state: [`Shared`] behind a lock, the rest on the host's main thread only.
struct State {
    shared: Arc<Mutex<Shared>>,
    done: RefCell<Option<DoneCallback>>,
    abort: RefCell<Option<Box<dyn FnOnce()>>>,
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn finish(state: &State, reply: &Reply) {
    {
        let mut shared = lock(&state.shared);
        if shared.over {
            return;
        }
        shared.over = true;
        shared.partial = None;
    }
    let done = state.done.borrow_mut().take();
    if let Some(done) = done {
        done(reply);
    }
}

/// A request on its way ([`Client::send`]). [`stop`](Self::stop) ends it: nothing more of its
/// answer comes, `done` gets the error "stopped" (from the event loop), the provider's connection
/// is closed and the model on the device stops writing.
pub struct Pending {
    state: Rc<State>,
    stopped: Arc<AtomicBool>,
    post: Post,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pending")
            .field("stopped", &self.stopped())
            .finish_non_exhaustive()
    }
}

impl Pending {
    pub fn stop(&self) {
        {
            let mut shared = lock(&self.state.shared);
            if shared.over {
                return;
            }
            self.stopped.store(true, Ordering::SeqCst);
            shared.partial = None;
            shared.over = true;
        }
        let done = self.state.done.borrow_mut().take();
        let abort = self.state.abort.borrow_mut().take();
        // Said at once — whatever the transport or the model do now is not waited for.
        if let Some(abort) = abort {
            abort();
        }
        (self.post)(Box::new(move || {
            if let Some(done) = done {
                done(&Reply::failed("stopped"));
            }
        }));
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

/// How the client reaches the network.
#[derive(Clone)]
pub enum Transport {
    /// No network here.
    None,
    /// A host that gives an answer whole.
    Plain(Rc<dyn Http>),
    /// A host that hands an answer on as it comes.
    Streaming(Rc<dyn StreamingHttp>),
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Transport::None => "Transport::None",
            Transport::Plain(_) => "Transport::Plain",
            Transport::Streaming(_) => "Transport::Streaming",
        })
    }
}

/// `ai::Client`.
pub struct Client {
    transport: Transport,
    post: Post,
    local: Option<Rc<dyn LocalBackend>>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("transport", &self.transport)
            .field("local", &self.local.is_some())
            .finish_non_exhaustive()
    }
}

impl Client {
    /// `post` runs a task from the host's event loop, never inside the call.
    pub fn new(transport: Transport, post: Post) -> Self {
        Self {
            transport,
            post,
            local: None,
        }
    }

    /// What answers the provider "local" (none: this build runs no model itself).
    pub fn set_local(&mut self, backend: Option<Rc<dyn LocalBackend>>) {
        self.local = backend;
    }

    /// Sends `request`; `done` is called once, from the event loop (also for errors before
    /// sending, and after [`Pending::stop`]). `partial`, when given, gets the answer while it is
    /// written, as often as it changes (a provider on the network then streams it).
    pub fn send(
        &self,
        settings: &Settings,
        request: &Request,
        done: DoneCallback,
        partial: Option<PartialCallback>,
    ) -> Pending {
        let state = Rc::new(State {
            shared: Arc::new(Mutex::new(Shared {
                partial,
                over: false,
            })),
            done: RefCell::new(Some(done)),
            abort: RefCell::new(None),
        });
        let pending = Pending {
            state: state.clone(),
            stopped: Arc::new(AtomicBool::new(false)),
            post: self.post.clone(),
        };
        let fail = |why: String| {
            // From the event loop, as an answer would come.
            let state = state.clone();
            (self.post)(Box::new(move || finish(&state, &Reply::failed(why))));
        };
        // (Partial answers go through `state`: none after the end or a stop.)
        let on_partial: Option<PartialCallback> = {
            let has = lock(&state.shared).partial.is_some();
            has.then(|| {
                let shared = state.shared.clone();
                Arc::new(move |p: &Partial| {
                    let f = {
                        let shared = lock(&shared);
                        if shared.over {
                            return;
                        }
                        shared.partial.clone()
                    };
                    if let Some(f) = f {
                        f(p); // (it may stop the request)
                    }
                }) as PartialCallback
            })
        };

        let usable = settings.check();
        if settings.provider == LOCAL && usable.is_ok() {
            let Some(backend) = &self.local else {
                fail("this build of Brulion runs no model on the device".into());
                return pending;
            };
            let for_done = state.clone();
            backend.send(
                settings,
                request,
                Box::new(move |reply| finish(&for_done, reply)),
                on_partial,
                pending.stopped.clone(),
            );
            return pending;
        }
        let stream = on_partial.is_some();
        let call = match http_request(settings, request, stream) {
            Ok(call) => call,
            Err(error) => {
                fail(if error.is_empty() {
                    "no network here".into()
                } else {
                    error
                });
                return pending;
            }
        };
        let settings_copy = settings.clone();
        let for_done = state.clone();
        let done: HttpCallback = Box::new(move |result| {
            let response = Response::from_result(result);
            let reply = if stream {
                read_stream(&settings_copy, &response)
            } else {
                read_reply(&settings_copy, &response)
            };
            finish(&for_done, &reply);
        });
        let host_request = call.to_host();
        let abort: Box<dyn FnOnce()> = match &self.transport {
            Transport::None => {
                fail("no network here".into());
                return pending;
            }
            Transport::Plain(http) => {
                let id = http.send(host_request, done);
                let http = http.clone();
                Box::new(move || http.cancel(id))
            }
            Transport::Streaming(http) => {
                let id = if let Some(on_partial) = on_partial {
                    let mut reader = StreamReader::new(&settings.provider);
                    let on_data: DataCallback = Box::new(move |piece| {
                        if reader.feed(piece) {
                            on_partial(reader.partial());
                        }
                    });
                    http.send_streaming(host_request, on_data, done)
                } else {
                    http.send(host_request, done)
                };
                let http = http.clone();
                Box::new(move || http.cancel(id))
            }
        };
        *state.abort.borrow_mut() = Some(abort);
        pending
    }
}
