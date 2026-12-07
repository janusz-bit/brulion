//! What the tests share: JSON from text, the agent played by the test (`tst_acp.cpp`'s `Agent`), and
//! the host a remote test answers (`fakehost.h`).
#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;

use brulion_acp::{Block, Client, ClientEvent, Failure, McpServer, Permission, TurnInput};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

/// A JSON value from its text (the tests' `QJsonObject{…}` literals).
pub fn j(text: &str) -> Value {
    match parse(text.as_bytes()) {
        Ok(v) => v,
        Err(e) => panic!("bad test JSON ({e}): {text}"),
    }
}

/// A JSON object from its text.
pub fn jo(text: &str) -> Object {
    match j(text) {
        Value::Object(o) => o,
        other => panic!("not an object: {other:?}"),
    }
}

/// `{"…"}` text of a string (escaped).
pub fn q(text: &str) -> String {
    to_json(&Value::from(text), JsonFormat::Compact)
}

/// A value by a dotted path ("params.options.0.name"; numbers index arrays), undefined when
/// missing.
pub fn at(o: &Object, path: &str) -> Value {
    let mut current = Value::Object(o.clone());
    for part in path.split('.') {
        current = match (&current, part.parse::<usize>()) {
            (Value::Array(items), Ok(i)) => items.get(i).cloned().unwrap_or(Value::Undefined),
            (Value::Object(o), _) => o.value(part).clone(),
            _ => Value::Undefined,
        };
    }
    current
}

pub fn s(o: &Object, path: &str) -> String {
    at(o, path).to_qstring()
}

/// The turn the tests mostly send.
pub fn input(first: &str, next: &str) -> TurnInput {
    TurnInput {
        cwd: "/home/ala/Notatki".to_owned(),
        mcp_servers: vec![McpServer {
            name: "brulion".to_owned(),
            command: "/usr/bin/brulion-cli".to_owned(),
            args: vec![
                "mcp".to_owned(),
                "--vault".to_owned(),
                "/home/ala/Notatki".to_owned(),
            ],
            env: Vec::new(),
        }],
        first_prompt: vec![Block::text_block(first)],
        prompt: vec![Block::text_block(next)],
        ..TurnInput::default()
    }
}

/// The text of a prompt request's block.
pub fn prompt_text(request: &Object, block: usize) -> String {
    s(request, &format!("params.prompt.{block}.text"))
}

/// The agent, played: what the client sent it (one message a line), and what it says back.
pub struct Agent {
    pub client: Client,
    sent: Rc<RefCell<Vec<Object>>>,
    log: Vec<ClientEvent>,
}

impl Agent {
    pub fn new() -> Self {
        Self::with_version("")
    }

    pub fn with_version(version: &str) -> Self {
        let sent: Rc<RefCell<Vec<Object>>> = Rc::default();
        let sink = Rc::clone(&sent);
        let client = Client::new(
            Box::new(move |line: &[u8]| {
                assert!(line.ends_with(b"\n"));
                assert!(!line[..line.len() - 1].contains(&b'\n'));
                sink.borrow_mut()
                    .push(jo(std::str::from_utf8(line).unwrap()));
            }),
            version,
        );
        Self {
            client,
            sent,
            log: Vec::new(),
        }
    }

    /// Everything sent so far.
    pub fn sent(&self) -> Vec<Object> {
        self.sent.borrow().clone()
    }

    pub fn last_sent(&self) -> Object {
        self.sent.borrow().last().cloned().unwrap_or_default()
    }

    /// The last message sent with `method` (empty: none).
    pub fn last(&self, method: &str) -> Object {
        self.sent
            .borrow()
            .iter()
            .rev()
            .find(|o| s(o, "method") == method)
            .cloned()
            .unwrap_or_default()
    }

    pub fn count(&self, method: &str) -> usize {
        self.sent
            .borrow()
            .iter()
            .filter(|o| s(o, "method") == method)
            .count()
    }

    pub fn write(&mut self, message: Object) {
        let mut full = message;
        full.insert("jsonrpc", "2.0");
        let mut line = to_json(&Value::Object(full), JsonFormat::Compact).into_bytes();
        line.push(b'\n');
        self.client.received(&line);
    }

    pub fn write_text(&mut self, message: &str) {
        self.write(jo(message));
    }

    pub fn reply(&mut self, request: &Object, result: Value) {
        let mut o = Object::new();
        o.insert("id", request.value("id").clone());
        o.insert("result", result);
        self.write(o);
    }

    pub fn reply_error(&mut self, request: &Object, code: i32, message: &str) {
        let mut o = Object::new();
        o.insert("id", request.value("id").clone());
        let mut e = Object::new();
        e.insert("code", code);
        e.insert("message", message);
        o.insert("error", e);
        self.write(o);
    }

    /// Answers `initialize`; `extra`: members (a JSON object's text, or "") replacing the result's.
    pub fn initialize(&mut self, extra: &str) {
        let mut result = jo(
            r#"{"protocolVersion":1,"agentInfo":{"name":"fake-agent","title":"Fake Agent","version":"1.0"},
                "agentCapabilities":{"promptCapabilities":{"image":true}},"authMethods":[]}"#,
        );
        if !extra.is_empty() {
            for (k, v) in jo(extra).iter() {
                result.insert(k.clone(), v.clone());
            }
        }
        let request = self.last("initialize");
        self.reply(&request, Value::Object(result));
    }

    pub fn update(&mut self, session: &str, update: &str) {
        let mut params = Object::new();
        params.insert("sessionId", session);
        params.insert("update", jo(update));
        let mut o = Object::new();
        o.insert("method", "session/update");
        o.insert("params", params);
        self.write(o);
    }

    pub fn chunk(&mut self, session: &str, text: &str) {
        self.chunk_of(session, text, "agent_message_chunk");
    }

    pub fn chunk_of(&mut self, session: &str, text: &str, kind: &str) {
        let update = format!(
            r#"{{"sessionUpdate":{},"content":{{"type":"text","text":{}}}}}"#,
            q(kind),
            q(text)
        );
        self.update(session, &update);
    }

    /// Answers the last `session/new` with this session id.
    pub fn new_session(&mut self, id: &str) {
        let request = self.last("session/new");
        self.reply(&request, j(&format!(r#"{{"sessionId":{}}}"#, q(id))));
    }

    /// The prompt's answer.
    pub fn end_turn(&mut self, stop_reason: &str) {
        let request = self.last("session/prompt");
        self.reply(
            &request,
            j(&format!(r#"{{"stopReason":{}}}"#, q(stop_reason))),
        );
    }

    /// Every event so far (the C++'s signal spies), in order.
    pub fn events(&mut self) -> &[ClientEvent] {
        self.log.extend(self.client.take_events());
        &self.log
    }

    /// (conversation, text, stop reason) of every `finished`.
    pub fn finished(&mut self) -> Vec<(String, String, String)> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::Finished {
                    key,
                    text,
                    stop_reason,
                } => Some((key.clone(), text.clone(), stop_reason.clone())),
                _ => None,
            })
            .collect()
    }

    pub fn failed(&mut self) -> Vec<(String, Failure)> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::Failed { key, failure } => Some((key.clone(), failure.clone())),
                _ => None,
            })
            .collect()
    }

    /// (conversation, text, thoughts) of every `progress`.
    pub fn progress(&mut self) -> Vec<(String, String, String)> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::Progress {
                    key,
                    text,
                    thoughts,
                } => Some((key.clone(), text.clone(), thoughts.clone())),
                _ => None,
            })
            .collect()
    }

    /// (conversation, text) of every `status`.
    pub fn status(&mut self) -> Vec<(String, String)> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::Status { key, text } => Some((key.clone(), text.clone())),
                _ => None,
            })
            .collect()
    }

    /// The conversation of every `ownTurnStarted`.
    pub fn own_turns(&mut self) -> Vec<String> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::OwnTurnStarted { key } => Some(key.clone()),
                _ => None,
            })
            .collect()
    }

    /// (conversation, count) of every `backgroundChanged`.
    pub fn background_changes(&mut self) -> Vec<(String, usize)> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::BackgroundChanged { key, count } => Some((key.clone(), *count)),
                _ => None,
            })
            .collect()
    }

    pub fn asked(&mut self) -> Vec<(String, Permission)> {
        self.events()
            .iter()
            .filter_map(|e| match e {
                ClientEvent::PermissionAsked { key, permission } => {
                    Some((key.clone(), permission.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// How many events of this kind (by a predicate) so far.
    pub fn count_events(&mut self, pick: impl Fn(&ClientEvent) -> bool) -> usize {
        self.events().iter().filter(|e| pick(e)).count()
    }
}

// ---- the host the remote tests answer (`fakehost.h` and the tests' own hosts) ----------------------------

use std::sync::{Arc, Mutex};

use brulion_acp::{ClockHandle, HttpHandle};
use brulion_host::testing::FixedClock;
use brulion_host::{
    Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, HttpResult, RequestId,
};
use brulion_qurl::{Url, UrlQuery};

/// A request waiting for its answer.
pub struct Pending {
    pub request: HttpRequest,
    pub done: HttpCallback,
}

impl Pending {
    pub fn url(&self) -> Url {
        Url::new(&self.request.url)
    }

    /// The path under /acp/v1/ ("" when there is none).
    pub fn endpoint(&self) -> String {
        endpoint_of(&self.request)
    }

    pub fn body(&self) -> Object {
        body_of(&self.request)
    }

    pub fn query(&self) -> UrlQuery {
        UrlQuery::from_url(&self.url())
    }
}

pub fn endpoint_of(request: &HttpRequest) -> String {
    let path = Url::new(&request.url).path_decoded();
    match path.find("/acp/v1/") {
        Some(at) => path[at + 8..].to_owned(),
        None => path,
    }
}

pub fn body_of(request: &HttpRequest) -> Object {
    match brulion_qtjson::parse(&request.body) {
        Ok(Value::Object(o)) => o,
        _ => Object::new(),
    }
}

#[derive(Default)]
struct HostInner {
    pending: Vec<Pending>,
    log: Vec<HttpRequest>,
}

/// A host the test answers: every request waits in `pending` until answered.
#[derive(Default)]
pub struct FakeHost {
    inner: Mutex<HostInner>,
}

impl std::fmt::Debug for FakeHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FakeHost")
    }
}

impl Http for FakeHost {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let mut inner = self.inner.lock().unwrap();
        inner.log.push(request.clone());
        inner.pending.push(Pending { request, done });
        RequestId(inner.log.len() as u64)
    }

    fn cancel(&self, _id: RequestId) {}
}

impl FakeHost {
    pub fn new() -> Rc<FakeHost> {
        Rc::new(FakeHost::default())
    }

    pub fn handle(self: &Rc<Self>) -> HttpHandle {
        Rc::clone(self) as HttpHandle
    }

    /// Every request sent, in order.
    pub fn log(&self) -> Vec<HttpRequest> {
        self.inner.lock().unwrap().log.clone()
    }

    pub fn pending_len(&self) -> usize {
        self.inner.lock().unwrap().pending.len()
    }

    pub fn clear_pending(&self) {
        self.inner.lock().unwrap().pending.clear();
    }

    /// The first request waiting whose endpoint ends with `suffix` (`None`: none), taken.
    pub fn take(&self, suffix: &str) -> Option<Pending> {
        let mut inner = self.inner.lock().unwrap();
        let at = inner
            .pending
            .iter()
            .position(|p| p.endpoint().ends_with(suffix))?;
        Some(inner.pending.remove(at))
    }

    /// The first request waiting, taken (`FakeHost::take()` of `fakehost.h`).
    pub fn take_first(&self) -> Pending {
        let mut inner = self.inner.lock().unwrap();
        assert!(!inner.pending.is_empty(), "no request waits");
        inner.pending.remove(0)
    }

    pub fn waiting(&self, suffix: &str) -> bool {
        self.inner
            .lock()
            .unwrap()
            .pending
            .iter()
            .any(|p| p.endpoint().ends_with(suffix))
    }

    /// The oldest request waiting whose method is `method` and whose path ends with `end`.
    pub fn find(&self, method: &str, end: &str) -> Option<usize> {
        self.inner
            .lock()
            .unwrap()
            .pending
            .iter()
            .position(|p| p.request.method == method && p.url().path_decoded().ends_with(end))
    }

    pub fn request_at(&self, i: usize) -> HttpRequest {
        self.inner.lock().unwrap().pending[i].request.clone()
    }

    pub fn body_at(&self, i: usize) -> Object {
        body_of(&self.request_at(i))
    }

    pub fn query_at(&self, i: usize) -> UrlQuery {
        UrlQuery::from_url(&Url::new(&self.request_at(i).url))
    }

    /// Answers the request `i` with a JSON body (status 0: no answer at all; 204: no body).
    pub fn answer(&self, i: usize, status: u16, body: &str) {
        let pending = self.inner.lock().unwrap().pending.remove(i);
        let result = if status == 0 {
            Err(HttpError::Network(String::new()))
        } else if status == 204 {
            Ok(HttpResponse {
                status,
                ..HttpResponse::default()
            })
        } else {
            json_response(status, body)
        };
        (pending.done)(result);
    }
}

/// An answer with a JSON body.
pub fn json_response(status: u16, body: &str) -> HttpResult {
    Ok(HttpResponse {
        status,
        headers: vec![Header::new("content-type", "application/json")],
        body: to_json(
            &Value::Object(jo(if body.is_empty() { "{}" } else { body })),
            JsonFormat::Compact,
        )
        .into_bytes(),
    })
}

/// The host's error answer.
pub fn error_response(status: u16, code: &str, message: &str) -> HttpResult {
    json_response(
        status,
        &format!(
            r#"{{"error":{{"code":{},"message":{}}}}}"#,
            q(code),
            q(message)
        ),
    )
}

/// No answer at all (the transport's words).
pub fn offline() -> HttpResult {
    Err(HttpError::Network("Network unreachable".to_owned()))
}

/// A clock the test moves.
pub fn test_clock() -> (Arc<FixedClock>, ClockHandle) {
    let clock = Arc::new(FixedClock::new(
        jiff::civil::date(2026, 12, 6).at(12, 0, 0, 0),
        0,
    ));
    let handle: ClockHandle = clock.clone();
    (clock, handle)
}
