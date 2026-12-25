//! The Agent Client Protocol to an agent on another computer (`remote.h`, docs/CLI.md "AI agents
//! for other devices"): `brulion-cli acp serve` there starts the agent in its copy of the notebook
//! and relays the protocol; this side keeps the conversation with [`crate::Client`] exactly as with
//! an agent of its own, only the bytes go over HTTPS (a stream of lines through
//! `brulion_host::Http`).
//!
//! The host's API, JSON over HTTP ([`REMOTE_API_PREFIX`]):
//!
//! ```text
//! POST   pair {code, device}                → {token, device: {id, name}}   (no token: a pairing code)
//! GET    info                               → {protocol, version, host, root, tools, features,
//!                                              agents: [{id, name, command}], sync}
//! POST   streams {agent, features}          → {stream, root, features}
//! POST   streams/<id>/send {from, messages} → {received}
//! GET    streams/<id>/receive?after=N&wait=S → {messages: [{seq, message}], closed, why}
//! DELETE streams/<id>                       → the agent's process ends
//! GET    sessions/<id>/turn?wait=S          → the last turn of a session (RemoteTurn)
//! POST   sessions/<id>/turn {question, optionId} → the turn
//! DELETE sessions/<id>/turn                 → the agent stops that turn
//! ```
//!
//! Every request but `pair` carries `Authorization: Bearer <token>`. The C++'s `QObject`s become
//! plain structs: a stream's signals come out of [`RemoteStream::take_events`], its `QTimer`s are
//! state the host drives ([`RemoteStream::run_timers`], [`RemoteStream::next_timer_ms`]), time comes
//! from the host's [`Clock`] and HTTP from [`Http`]; callbacks are posted by the host.

use std::cell::{RefCell, RefMut};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_host::{Clock, Header, Http, HttpCallback, HttpError, HttpRequest, HttpResult};
use brulion_qt::from_utf8;
use brulion_qtjson::{Object, Value, parse};
use brulion_qurl::{ParsingMode, Url, UrlQuery};
use brulion_util::strings::utf16_len;

use crate::codehost::read_checkpoint;
use crate::json::{array, compact, obj, object, string, strings};
use crate::text::trimmed;

/// What the host lent for HTTP (its callbacks run on the host's main thread, where the streams
/// live: not `Send`).
pub type HttpHandle = Rc<dyn Http>;
/// What the host lent for time.
pub type ClockHandle = Arc<dyn Clock + Send + Sync>;

/// The version of the host's API this side speaks ([`RemoteInfo::protocol`]).
pub const REMOTE_PROTOCOL: i32 = 1;
/// Where the API is under the host's address ("https://agent.example.com" → …/acp/v1/info).
pub const REMOTE_API_PREFIX: &str = "acp/v1/";
/// The longest a receive waits on the host for something to say (seconds).
pub const REMOTE_WAIT_SECONDS: i32 = 25;
/// The pause before a host is asked again that answered at once and with nothing.
const HASTY_PAUSE_MS: u64 = 1000;
/// The messages sent in one request at most, and their bytes (more than one message only within
/// it: the host takes 16 MiB at most).
pub const REMOTE_MAX_BATCH: usize = 64;
pub const REMOTE_MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
/// The time a request may take besides a receive's wait.
pub const REQUEST_TIMEOUT_MS: u32 = 30_000;

/// The address of `endpoint` ("info", "streams/s_1/send") under the host's address `base` (its
/// path kept: "https://example.com/brulion" → https://example.com/brulion/acp/v1/info).
pub fn remote_url(base: &Url, endpoint: &str) -> Url {
    let mut url = base.clone();
    let mut path = url.path_pretty();
    while path.ends_with('/') {
        path.pop();
    }
    let query = endpoint.find('?');
    let own = query.map_or(endpoint, |at| &endpoint[..at]);
    url.set_path_decoded(&format!("{path}/{REMOTE_API_PREFIX}{own}"));
    if let Some(at) = query {
        url.set_query(&endpoint[at + 1..]);
    }
    url
}

/// The host's address as the user typed it, made one: a scheme added ("agent.example.com" →
/// https://agent.example.com), the path's last "/" and any "/acp/v1/…" dropped. Invalid: an empty
/// (invalid) URL (also for a scheme other than http and https, user info, a query).
pub fn normalize_remote_base(typed: &str) -> Url {
    let invalid = || Url::new("");
    let mut text = trimmed(typed).to_owned();
    if text.is_empty() {
        return invalid();
    }
    if !text.contains("://") {
        text.insert_str(0, "https://");
    }
    let mut url = Url::parse(&text, ParsingMode::Strict);
    if !url.is_valid()
        || url.host().is_empty()
        || (url.scheme() != "https" && url.scheme() != "http")
        || !url.user_info_is_empty()
        || url.has_query()
        || url.has_fragment()
    {
        return invalid();
    }
    let mut path = url.path_pretty();
    if let Some(api) = path.find("/acp/v1") {
        path.truncate(api);
    }
    while path.ends_with('/') {
        path.pop();
    }
    url.set_path_decoded(&path);
    url
}

/// A pairing code as the user typed it, made one: letters upper case, spaces and dashes left out
/// ("abcd-efgh" → "ABCDEFGH").
pub fn normalize_pairing_code(typed: &str) -> String {
    let mut out = String::new();
    for c in typed.chars() {
        if brulion_util::unicode::is_space(c) || c == '-' || c == '–' || c == '—' {
            continue;
        }
        out.extend(c.to_uppercase());
    }
    out
}

/// An agent the host offers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteAgent {
    /// The host's id of it ("claude").
    pub id: String,
    /// As the chat shows it ("Claude Code").
    pub name: String,
    /// The file name of the program the host runs; an older host gives the whole command.
    pub command: String,
}

/// What the host says of itself (GET info).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RemoteInfo {
    pub protocol: i32,
    /// brulion-cli's.
    pub version: String,
    /// The computer's name.
    pub host: String,
    /// The host's notebook folder (absolute, the agent's cwd).
    pub root: String,
    /// Sessions get Brulion's MCP server there.
    pub tools: bool,
    /// What the host does besides relaying ("app": the agent's tools reach the device's app); an
    /// older host names none.
    pub features: Vec<String>,
    pub agents: Vec<RemoteAgent>,
    /// The host's sync with Nextcloud: {enabled, running, last (ISO time), ok, error}.
    pub sync: Object,
}

impl RemoteInfo {
    pub fn from_json(o: &Object) -> Option<RemoteInfo> {
        if !o.value("protocol").is_double() {
            return None;
        }
        let mut info = RemoteInfo {
            protocol: o.value("protocol").to_int(),
            version: string(o, "version"),
            host: string(o, "host"),
            root: string(o, "root"),
            tools: o.value("tools").to_bool(),
            ..RemoteInfo::default()
        };
        for v in array(o, "features") {
            let f = v.to_qstring();
            let f = trimmed(&f);
            if !f.is_empty() && utf16_len(f) <= 40 && !info.features.iter().any(|x| x == f) {
                info.features.push(f.to_owned());
            }
        }
        info.sync = object(o, "sync");
        for v in array(o, "agents") {
            let a = v.to_object();
            let id = string(&a, "id");
            if id.is_empty() {
                continue;
            }
            let name = string(&a, "name");
            info.agents.push(RemoteAgent {
                name: if name.is_empty() { id.clone() } else { name },
                id,
                command: string(&a, "command"),
            });
        }
        Some(info)
    }
}

/// Why a request to the host failed, for the user's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteErrorKind {
    #[default]
    None,
    /// No answer (detail: the transport's words).
    Network,
    /// 401: the device is not paired (any more).
    Unauthorized,
    /// Another 4xx (detail: the host's message).
    Refused,
    /// 5xx (detail: the host's message).
    Server,
    /// An answer that is not the API's (detail: what).
    Malformed,
    /// The host speaks another version of the API (detail: its version).
    Version,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteError {
    pub kind: RemoteErrorKind,
    pub status: i32,
    /// The host's error code ("bad_code", "unknown_agent" …).
    pub code: String,
    pub detail: String,
}

impl RemoteError {
    pub fn failed(&self) -> bool {
        self.kind != RemoteErrorKind::None
    }

    pub fn new(kind: RemoteErrorKind, status: i32, code: &str, detail: &str) -> Self {
        Self {
            kind,
            status,
            code: code.to_owned(),
            detail: detail.to_owned(),
        }
    }
}

/// The error of an answer ([`RemoteErrorKind::None`] for a 2xx answer that is a JSON object; the
/// object in `object`). A request that got no response (the host's [`HttpError`]) is `status` 0.
pub fn remote_error_of(result: &HttpResult, object: Option<&mut Object>) -> RemoteError {
    let mut e = RemoteError::default();
    let response = match result {
        Ok(r) if r.status != 0 => r,
        other => {
            e.kind = RemoteErrorKind::Network;
            e.detail = match other {
                Err(HttpError::Timeout) => "no answer in time".to_owned(),
                Err(HttpError::Network(why)) if !why.is_empty() => why.clone(),
                _ => "no answer".to_owned(),
            };
            return e;
        }
    };
    e.status = i32::from(response.status);
    let parsed = parse(&response.body).ok();
    let is_object = matches!(parsed, Some(Value::Object(_)));
    let body = match &parsed {
        Some(Value::Object(o)) => o.clone(),
        _ => Object::new(),
    };
    let error = body.value("error").to_object();
    e.code = string(&error, "code");
    e.detail = string(&error, "message");
    if let Some(out) = object {
        *out = body;
    }
    if e.status == 401 {
        e.kind = RemoteErrorKind::Unauthorized;
    } else if e.status >= 500 {
        e.kind = RemoteErrorKind::Server;
    } else if e.status >= 400 {
        e.kind = RemoteErrorKind::Refused;
    } else if !(200..300).contains(&e.status) {
        e.kind = RemoteErrorKind::Malformed;
        e.detail = format!("HTTP {}", e.status);
    } else if e.status != 204 && !is_object {
        e.kind = RemoteErrorKind::Malformed;
        e.detail = "the answer is no JSON object".to_owned();
    }
    if e.kind != RemoteErrorKind::None
        && e.kind != RemoteErrorKind::Malformed
        && e.detail.is_empty()
    {
        e.detail = format!("HTTP {}", e.status);
    }
    e
}

/// A device a host relays (acp/devices.h) as an address of its own: the host's with
/// "#device=<id>". Every request to it ([`remote_request`]) names the device — a GET in its query,
/// a POST in its body — and goes to the host: so each of the requests below reaches a device too.
pub fn device_address(host: &Url, device: &str) -> Url {
    let mut out = host_address_of(host);
    if !device.is_empty() {
        out.set_fragment(Some(&format!("device={device}")));
    }
    out
}

/// The device an address names ("" the host itself).
pub fn device_of(address: &Url) -> String {
    let fragment = address.fragment_pretty();
    fragment
        .strip_prefix("device=")
        .map(str::to_owned)
        .unwrap_or_default()
}

/// The host's address without the device.
pub fn host_address_of(address: &Url) -> Url {
    let mut out = address.clone();
    out.set_fragment(None);
    out
}

/// A request of the host's API: `endpoint` under `base` ([`remote_url`], its query after "?"; a
/// device's address names the device), the device's token ("" none), a JSON body (`None` none), the
/// time limits of every request. (The C++ also caps the answer at 64 MiB; the host's [`Http`] has no
/// such limit to set.)
pub fn remote_request(
    method: &str,
    base: &Url,
    endpoint: &str,
    token: &str,
    body: Option<&Object>,
) -> HttpRequest {
    let mut url = remote_url(&host_address_of(base), endpoint);
    let device = device_of(base);
    let mut r = HttpRequest::new(method, "");
    r.headers.push(Header::new("Accept", "application/json"));
    if !token.is_empty() {
        r.headers
            .push(Header::new("Authorization", format!("Bearer {token}")));
    }
    if let Some(body) = body {
        r.headers
            .push(Header::new("Content-Type", "application/json"));
        let mut named = body.clone();
        if !device.is_empty() {
            named.insert("device", device.as_str());
        }
        r.body = compact(&named).into_bytes();
    } else if !device.is_empty() {
        let mut query = UrlQuery::from_url(&url);
        query.add_query_item("device", &device);
        url.set_query(&query.query());
    }
    r.url = url.to_encoded();
    r.timeout_ms = REQUEST_TIMEOUT_MS;
    r
}

/// A device paired with the host (POST pair).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemotePairing {
    pub token: String,
    pub device_id: String,
    pub device_name: String,
}

/// What a finished request tells its owner (the C++'s `std::function` callbacks).
pub type Done<T> = Box<dyn FnOnce(T, RemoteError)>;

/// POST pair: `code` ([`normalize_pairing_code`]) for a token; `device` the name the host lists it
/// by.
pub fn pair_remote(
    http: &dyn Http,
    base: &Url,
    code: &str,
    device: &str,
    done: Done<RemotePairing>,
) {
    let body = obj([
        ("code", normalize_pairing_code(code).into()),
        ("device", device.into()),
    ]);
    http.send(
        remote_request("POST", base, "pair", "", Some(&body)),
        Box::new(move |result| {
            let mut o = Object::new();
            let mut e = remote_error_of(&result, Some(&mut o));
            let mut p = RemotePairing::default();
            if !e.failed() {
                p.token = string(&o, "token");
                let d = object(&o, "device");
                p.device_id = string(&d, "id");
                p.device_name = string(&d, "name");
                if p.token.is_empty() {
                    e = RemoteError::new(
                        RemoteErrorKind::Malformed,
                        e.status,
                        "",
                        "no token in the answer",
                    );
                }
            }
            done(p, e);
        }),
    );
}

/// GET info.
pub fn fetch_remote_info(http: &dyn Http, base: &Url, token: &str, done: Done<RemoteInfo>) {
    http.send(
        remote_request("GET", base, "info", token, None),
        Box::new(move |result| {
            let mut o = Object::new();
            let mut e = remote_error_of(&result, Some(&mut o));
            let mut info = RemoteInfo::default();
            if !e.failed() {
                match RemoteInfo::from_json(&o) {
                    Some(read) => {
                        info = read;
                        if info.protocol != REMOTE_PROTOCOL {
                            e = RemoteError::new(
                                RemoteErrorKind::Version,
                                e.status,
                                "",
                                &info.protocol.to_string(),
                            );
                        }
                    }
                    None => {
                        e = RemoteError::new(
                            RemoteErrorKind::Malformed,
                            e.status,
                            "",
                            "no protocol in the answer",
                        );
                    }
                }
            }
            done(info, e);
        }),
    );
}

/// A question of the agent (session/request_permission) that waits on the host for this device's
/// answer, in a turn whose stream this device lost.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RemoteQuestion {
    /// The host's id of it ([`answer_remote_question`]).
    pub id: String,
    /// What the agent asks: {toolCall, options}, as for [`crate::read_permission`].
    pub request: Object,
}

impl RemoteQuestion {
    pub fn is_empty(&self) -> bool {
        self.id.is_empty()
    }
}

/// How the last turn of a session on the host stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RemoteTurnState {
    #[default]
    Running,
    Done,
    Failed,
}

/// The last turn of a session on the host (GET sessions/<id>/turn): how a turn went on whose
/// stream this device lost — Android ended the app meanwhile, the network was gone for long.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RemoteTurn {
    pub state: RemoteTurnState,
    /// The turn's own id ([`crate::TurnInput::turn_id`]), "" when its prompt had none.
    pub id: String,
    /// What the agent said.
    pub text: String,
    /// The titles of its tool calls.
    pub tools: Vec<String>,
    /// Done: the agent's ("end_turn", "cancelled" …).
    pub stop_reason: String,
    /// Failed: why (the host's words).
    pub error: String,
    pub asking: bool,
    /// Running: the question that waits for this device (an older host keeps none: it answers
    /// "cancelled" while `asking`).
    pub question: RemoteQuestion,
    /// A thread's turn: the checkpoint the host took before it ("" none).
    pub checkpoint: String,
    pub checkpoint_at: String,
}

impl RemoteTurn {
    pub fn from_json(o: &Object) -> Option<RemoteTurn> {
        let state = match string(o, "state").as_str() {
            "running" => RemoteTurnState::Running,
            "done" => RemoteTurnState::Done,
            "failed" => RemoteTurnState::Failed,
            _ => return None,
        };
        let mut t = RemoteTurn {
            state,
            id: string(o, "turn"),
            text: string(o, "text"),
            ..RemoteTurn::default()
        };
        for v in array(o, "tools") {
            let title = v.to_qstring();
            if !trimmed(&title).is_empty() {
                t.tools.push(trimmed(&title).to_owned());
            }
        }
        t.stop_reason = string(o, "stopReason");
        t.error = string(o, "error");
        t.asking = o.value("asking").to_bool();
        let question = object(o, "question");
        if t.state == RemoteTurnState::Running && !string(&question, "id").is_empty() {
            t.question.id = string(&question, "id");
            t.question.request = obj([
                ("toolCall", question.value("toolCall").clone()),
                ("options", question.value("options").clone()),
            ]);
        }
        // (A thread's turn: the checkpoint taken before it.)
        let checkpoint = object(o, "checkpoint");
        let params = obj([
            ("sessionId", o.value("session").clone()),
            ("checkpoint", Value::Object(checkpoint)),
        ]);
        if let Some(c) = read_checkpoint(&params) {
            t.checkpoint = c.id;
            t.checkpoint_at = c.at;
        }
        Some(t)
    }
}

/// `done` of a request that answers with a turn.
fn turn_callback(done: Done<RemoteTurn>) -> HttpCallback {
    Box::new(move |result| {
        let mut o = Object::new();
        let mut e = remote_error_of(&result, Some(&mut o));
        let mut turn = RemoteTurn::default();
        if !e.failed() {
            match RemoteTurn::from_json(&o) {
                Some(read) => turn = read,
                None => {
                    e = RemoteError::new(
                        RemoteErrorKind::Malformed,
                        e.status,
                        "",
                        "no turn in the answer",
                    );
                }
            }
        }
        done(turn, e);
    })
}

/// GET sessions/<session>/turn, waiting up to `wait_seconds` (≤ [`REMOTE_WAIT_SECONDS`]) while it
/// runs (an answer comes sooner when the turn changes: it ends, or the agent asks). The host takes
/// it that this device lost the stream of the turn: the stream ends with the turn, and questions of
/// the agent in it wait for this device in the turn (`question`) — answered "cancelled" there only
/// once nobody asked for them for a while. A turn the host does not know (it was started again, an
/// old host): [`RemoteErrorKind::Refused`], status 404.
pub fn fetch_remote_turn(
    http: &dyn Http,
    base: &Url,
    token: &str,
    session: &str,
    wait_seconds: i32,
    done: Done<RemoteTurn>,
) {
    // (The address encodes what a path cannot carry; the host decodes it.)
    let wait = wait_seconds.clamp(0, REMOTE_WAIT_SECONDS);
    let endpoint = format!("sessions/{session}/turn?wait={wait}");
    let mut request = remote_request("GET", base, &endpoint, token, None);
    request.timeout_ms += wait as u32 * 1000; // (the long poll's own wait)
    http.send(request, turn_callback(done));
}

/// DELETE sessions/<session>/turn: the agent stops it.
pub fn cancel_remote_turn(http: &dyn Http, base: &Url, token: &str, session: &str) {
    let endpoint = format!("sessions/{session}/turn");
    http.send(
        remote_request("DELETE", base, &endpoint, token, None),
        Box::new(|_| {}),
    );
}

/// POST sessions/<session>/turn {question, optionId}: this device's answer to the question
/// `question` ([`RemoteQuestion::id`]) of that turn — `option_id` one of the agent's options, ""
/// declines it ("cancelled"). `done` gets the turn as it is then; a question that waits no more
/// (answered, or it waited too long) is [`RemoteErrorKind::Refused`], status 404, code
/// "no_question".
pub fn answer_remote_question(
    http: &dyn Http,
    base: &Url,
    token: &str,
    session: &str,
    question: &str,
    option_id: &str,
    done: Done<RemoteTurn>,
) {
    let body = obj([
        ("question", question.into()),
        ("optionId", option_id.into()),
    ]);
    http.send(
        remote_request(
            "POST",
            base,
            &format!("sessions/{session}/turn"),
            token,
            Some(&body),
        ),
        turn_callback(done),
    );
}

// ---- RemoteStream ---------------------------------------------------------------------------------------

/// What a host says of a stream it ended as the device opened another one for the same agent.
pub const REPLACED_STREAM: &str = "replaced by a new stream of the device";

/// Why a stream ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The agent's process ended on the host (detail: its last words).
    AgentEnded,
    /// The device is not paired any more.
    Unauthorized,
    /// The host no longer knows the stream (it was restarted, or it gave the stream up).
    Gone,
    /// The host could not be reached for longer than `unreachable_ms` (detail: the last failure).
    Unreachable,
    /// The host refused to start the agent, or a message to it (detail: its message; code: its
    /// error code).
    Refused,
    /// The host speaks another version of the API.
    Version,
}

/// What a stream's signals say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// The agent's process runs on the host; `root` its notebook folder there.
    Started { root: String },
    /// What the agent said: whole lines, each ending with "\n" (for [`crate::Client::received`]).
    Received { bytes: Vec<u8> },
    /// The stream is over (never after `stop()`); `code`: the host's error code where it gave one.
    Ended {
        why: End,
        detail: String,
        code: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timer {
    /// The lines written in one go go in one batch.
    Flush,
    Open,
    Send,
    Poll,
}

struct StreamState {
    id: String,
    root: String,
    features: Vec<String>,
    host_features: Vec<String>,
    ended: bool,
    opening: bool,
    /// Sending: every line written, those the host has (`sent`) dropped from the front.
    queue: VecDeque<Vec<u8>>,
    /// Lines the host confirmed (the `from` of the next batch).
    sent: i64,
    /// The end of the last batch that was sent, whether the host confirmed it or not.
    posted: i64,
    sending: bool,
    /// A flush waits for the host's timer.
    flush_due: bool,
    /// The last message received.
    after: i64,
    polling: bool,
    /// Failed requests in a row.
    failures: i32,
    /// The first failure of a run of them (-1: none).
    failing_since: i64,
    retry_delays: Vec<i32>,
    unreachable_ms: i64,
    wait_seconds: i32,
    events: Vec<StreamEvent>,
    /// (the time it is due, what to do), in the order they were set.
    timers: Vec<(u64, Timer)>,
}

struct StreamCore {
    http: HttpHandle,
    clock: ClockHandle,
    base: Url,
    token: String,
    agent: String,
    state: RefCell<StreamState>,
}

impl StreamCore {
    fn state_mut(&self) -> RefMut<'_, StreamState> {
        self.state.borrow_mut()
    }

    fn request(&self, method: &str, endpoint: &str, body: Option<&Object>) -> HttpRequest {
        remote_request(method, &self.base, endpoint, &self.token, body)
    }

    fn now(&self) -> i64 {
        self.clock.monotonic_ms() as i64
    }

    /// Sends a request; its answer goes to `then` while the stream lives.
    fn send(
        self: &Rc<Self>,
        request: HttpRequest,
        then: impl FnOnce(&Rc<StreamCore>, HttpResult) + 'static,
    ) {
        let weak: Weak<StreamCore> = Rc::downgrade(self);
        self.http.send(
            request,
            Box::new(move |result| {
                if let Some(core) = weak.upgrade() {
                    then(&core, result);
                }
            }),
        );
    }
}

impl StreamState {
    fn retry_delay(&self, failures: i32) -> i32 {
        if self.retry_delays.is_empty() {
            return 1000;
        }
        let last = self.retry_delays.len() as i32 - 1;
        self.retry_delays[(failures - 1).clamp(0, last) as usize]
    }

    fn end(&mut self, why: End, detail: &str, code: &str) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.queue.clear();
        self.events.push(StreamEvent::Ended {
            why,
            detail: detail.to_owned(),
            code: code.to_owned(),
        });
    }
}

/// A failed try of a request: the stream ends, or the request is tried again after a delay
/// (`again`); true when it is.
fn failed_try(core: &StreamCore, st: &mut StreamState, error: &RemoteError, again: Timer) -> bool {
    match error.kind {
        RemoteErrorKind::Unauthorized => {
            st.end(End::Unauthorized, &error.detail, &error.code);
            return false;
        }
        RemoteErrorKind::Version => {
            st.end(End::Version, &error.detail, &error.code);
            return false;
        }
        RemoteErrorKind::Refused if error.status == 404 || error.status == 410 => {
            st.end(End::Gone, &error.detail, &error.code);
            return false;
        }
        // The same messages would be refused again (a gap in their count, more bytes than the host
        // takes), and what the agent says meanwhile keeps the stream from ever counting as
        // unreachable. (408 and 429 pass: tried again, as a refusal of any other request.)
        RemoteErrorKind::Refused if again == Timer::Send && !matches!(error.status, 408 | 429) => {
            st.end(End::Refused, &error.detail, &error.code);
            return false;
        }
        _ => {}
    }
    let now = core.now();
    if st.failing_since < 0 {
        st.failing_since = now;
    }
    if now - st.failing_since >= st.unreachable_ms {
        st.end(End::Unreachable, &error.detail, &error.code);
        return false;
    }
    st.failures += 1;
    let delay = st.retry_delay(st.failures).max(0) as u64;
    st.timers.push((now as u64 + delay, again));
    true
}

fn open(core: &Rc<StreamCore>) {
    let request = {
        let mut st = core.state_mut();
        st.opening = true;
        let mut body = obj([("agent", core.agent.as_str().into())]);
        if !st.features.is_empty() {
            body.insert("features", strings(&st.features));
        }
        core.request("POST", "streams", Some(&body))
    };
    core.send(request, |core, result| {
        let mut o = Object::new();
        let e = remote_error_of(&result, Some(&mut o));
        let mut st = core.state_mut();
        if st.ended {
            return;
        }
        if e.failed() {
            if e.kind == RemoteErrorKind::Refused {
                st.opening = false;
                st.end(End::Refused, &e.detail, &e.code);
                return;
            }
            if !failed_try(core, &mut st, &e, Timer::Open) {
                st.opening = false;
            }
            return;
        }
        st.opening = false;
        st.failures = 0;
        st.failing_since = -1;
        st.id = string(&o, "stream");
        st.root = string(&o, "root");
        // (Only what the device asked for: a host names nothing else into it.)
        st.host_features.clear();
        for v in array(&o, "features") {
            let f = v.to_qstring();
            if st.features.contains(&f) && !st.host_features.contains(&f) {
                st.host_features.push(f);
            }
        }
        if st.id.is_empty() {
            st.end(End::Refused, "no stream in the answer", "");
            return;
        }
        let root = st.root.clone();
        st.events.push(StreamEvent::Started { root });
        drop(st);
        flush(core);
        poll(core);
    });
}

fn flush(core: &Rc<StreamCore>) {
    let request = {
        let mut st = core.state_mut();
        if st.ended || st.sending || st.queue.is_empty() || st.id.is_empty() {
            return;
        }
        let mut messages: Vec<Value> = Vec::new();
        let count = st.queue.len().min(REMOTE_MAX_BATCH);
        let mut bytes = 0usize;
        for (i, line) in st.queue.iter().take(count).enumerate() {
            // (A batch of big messages — pictures of a prompt, a screenshot for the agent — stays
            // within what the host takes in one request: the rest goes in the next.)
            bytes += line.len();
            if i > 0 && bytes > REMOTE_MAX_BATCH_BYTES {
                break;
            }
            // (A line that is no JSON object goes as text: the host drops it and says so in its log.)
            messages.push(match parse(line) {
                Ok(Value::Object(o)) => Value::Object(o),
                _ => Value::from(from_utf8(line)),
            });
        }
        st.posted = st.sent + messages.len() as i64;
        let body = obj([
            ("from", st.sent.into()),
            ("messages", Value::Array(messages)),
        ]);
        st.sending = true;
        core.request("POST", &format!("streams/{}/send", st.id), Some(&body))
    };
    core.send(request, |core, result| {
        let mut o = Object::new();
        let e = remote_error_of(&result, Some(&mut o));
        {
            let mut st = core.state_mut();
            if st.ended {
                return;
            }
            if e.failed() {
                if !failed_try(core, &mut st, &e, Timer::Send) {
                    st.sending = false;
                }
                return;
            }
            st.sending = false;
            st.failures = 0;
            st.failing_since = -1;
            // The host says how many it has of all sent: those are dropped here.
            let received = o.value("received").to_integer_or(st.sent);
            let taken = (received - st.sent).clamp(0, st.queue.len() as i64);
            st.queue.drain(..taken as usize);
            st.sent += taken;
            if taken == 0 {
                // (It answers, and took nothing: the same is not sent at full speed.)
                st.sending = true;
                st.timers
                    .push((core.now() as u64 + HASTY_PAUSE_MS, Timer::Send));
                return;
            }
        }
        flush(core);
    });
}

fn poll(core: &Rc<StreamCore>) {
    let asked_at;
    let request = {
        let mut st = core.state_mut();
        if st.ended || st.polling || st.id.is_empty() {
            return;
        }
        st.polling = true;
        asked_at = core.now();
        let endpoint = format!(
            "streams/{}/receive?after={}&wait={}",
            st.id, st.after, st.wait_seconds
        );
        let mut r = core.request("GET", &endpoint, None);
        r.timeout_ms = REQUEST_TIMEOUT_MS + (st.wait_seconds.max(0) as u32) * 1000;
        r
    };
    core.send(request, move |core, result| {
        let mut o = Object::new();
        let e = remote_error_of(&result, Some(&mut o));
        {
            let mut st = core.state_mut();
            if st.ended {
                return;
            }
            if e.failed() {
                if !failed_try(core, &mut st, &e, Timer::Poll) {
                    st.polling = false;
                }
                return;
            }
            st.polling = false;
            st.failures = 0;
            st.failing_since = -1;
            let mut bytes: Vec<u8> = Vec::new();
            for v in array(&o, "messages") {
                let entry = v.to_object();
                let seq = entry.value("seq").to_integer_or(-1);
                if seq <= st.after {
                    continue; // (already heard: an answer that came twice)
                }
                st.after = seq;
                if let Value::Object(message) = entry.value("message") {
                    bytes.extend_from_slice(compact(message).as_bytes());
                    bytes.push(b'\n');
                }
            }
            let has_nothing = bytes.is_empty();
            if !has_nothing {
                st.events.push(StreamEvent::Received { bytes });
            }
            if o.value("closed").to_bool() {
                st.end(End::AgentEnded, &string(&o, "why"), "");
                return;
            }
            let waited = core.now() - asked_at;
            if has_nothing && st.wait_seconds > 0 && waited < HASTY_PAUSE_MS as i64 {
                // (It did not wait for something to say: it is not asked at full speed.)
                st.polling = true;
                st.timers
                    .push((core.now() as u64 + HASTY_PAUSE_MS, Timer::Poll));
                return;
            }
        }
        poll(core);
    });
}

/// One agent's process on the host and the protocol's lines to and from it.
pub struct RemoteStream {
    core: Rc<StreamCore>,
}

impl std::fmt::Debug for RemoteStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let st = self.core.state_mut();
        f.debug_struct("RemoteStream")
            .field("id", &st.id)
            .field("ended", &st.ended)
            .finish_non_exhaustive()
    }
}

impl RemoteStream {
    /// A stream of `agent` on the host at `base` (a device's address too), the device's `token`.
    pub fn new(http: HttpHandle, clock: ClockHandle, base: &Url, token: &str, agent: &str) -> Self {
        Self {
            core: Rc::new(StreamCore {
                http,
                clock,
                base: base.clone(),
                token: token.to_owned(),
                agent: agent.to_owned(),
                state: RefCell::new(StreamState {
                    id: String::new(),
                    root: String::new(),
                    features: Vec::new(),
                    host_features: Vec::new(),
                    ended: false,
                    opening: false,
                    queue: VecDeque::new(),
                    sent: 0,
                    posted: 0,
                    sending: false,
                    flush_due: false,
                    after: 0,
                    polling: false,
                    failures: 0,
                    failing_since: -1,
                    retry_delays: vec![1000, 2000, 5000, 10000, 30000],
                    unreachable_ms: 15 * 60 * 1000,
                    wait_seconds: REMOTE_WAIT_SECONDS,
                    events: Vec::new(),
                    timers: Vec::new(),
                }),
            }),
        }
    }

    /// What the device does besides the protocol, named in the stream's request (before
    /// [`Self::start`]: "app" when the app answers the calls of the agent's tools).
    pub fn set_features(&self, features: &[String]) {
        self.core.state_mut().features = features.to_vec();
    }

    /// Of those, what the host takes for this stream (its answer; none before `Started`, and none
    /// from an older host).
    pub fn host_features(&self) -> Vec<String> {
        self.core.state_mut().host_features.clone()
    }

    /// Starts the agent on the host (POST streams), then receives from it.
    pub fn start(&self) {
        {
            let st = self.core.state_mut();
            if st.ended || st.opening || !st.id.is_empty() {
                return;
            }
        }
        open(&self.core);
    }

    /// A line of the protocol to the agent (a JSON-RPC message, its "\n" or not): sent in order, in
    /// batches (the lines written before the host runs the timers go together), again after a
    /// failure — once each.
    pub fn write(&self, line: &[u8]) {
        let mut st = self.core.state_mut();
        if st.ended {
            return;
        }
        let mut end = line.len();
        while end > 0 && (line[end - 1] == b'\n' || line[end - 1] == b'\r') {
            end -= 1;
        }
        if end == 0 {
            return;
        }
        st.queue.push_back(line[..end].to_vec());
        if st.id.is_empty() || st.flush_due {
            return;
        }
        // (The lines the client writes in one go — a turn's requests — go in one batch.)
        st.flush_due = true;
        let now = self.core.now() as u64;
        st.timers.push((now, Timer::Flush));
    }

    /// How many lines were written so far: the number the next one gets.
    pub fn written(&self) -> i64 {
        let st = self.core.state_mut();
        st.sent + st.queue.len() as i64
    }

    /// How many of them were sent to the host, which may not have said that it has them.
    pub fn posted(&self) -> i64 {
        self.core.state_mut().posted
    }

    /// How many of them the host said it has: those with a smaller number arrived.
    pub fn taken(&self) -> i64 {
        self.core.state_mut().sent
    }

    /// Ends the stream (DELETE: the agent's process ends on the host); nothing more is heard.
    pub fn stop(&self) {
        let request = {
            let mut st = self.core.state_mut();
            if st.ended {
                return;
            }
            st.ended = true;
            st.queue.clear();
            if st.id.is_empty() {
                return;
            }
            self.core
                .request("DELETE", &format!("streams/{}", st.id), None)
        };
        self.core.http.send(request, Box::new(|_| {}));
    }

    /// Runs the timers that are due (the stream's `QTimer`s): the host calls it when
    /// [`Self::next_timer_ms`] has come.
    pub fn run_timers(&self) {
        let now = self.core.now() as u64;
        loop {
            let due = {
                let mut st = self.core.state_mut();
                // (The earliest first, those due together in the order they were set.)
                let Some(first) = st
                    .timers
                    .iter()
                    .enumerate()
                    .filter(|(_, (due, _))| *due <= now)
                    .min_by_key(|(i, (due, _))| (*due, *i))
                    .map(|(i, _)| i)
                else {
                    return;
                };
                st.timers.remove(first).1
            };
            match due {
                Timer::Flush => {
                    self.core.state_mut().flush_due = false;
                    flush(&self.core);
                }
                Timer::Open => {
                    if !self.core.state_mut().ended {
                        open(&self.core);
                    }
                }
                Timer::Send => {
                    {
                        let mut st = self.core.state_mut();
                        if st.ended {
                            continue;
                        }
                        st.sending = false;
                    }
                    flush(&self.core);
                }
                Timer::Poll => {
                    {
                        let mut st = self.core.state_mut();
                        if st.ended {
                            continue;
                        }
                        st.polling = false;
                    }
                    poll(&self.core);
                }
            }
        }
    }

    /// The time (the clock's monotonic milliseconds) the next timer is due, if one waits.
    pub fn next_timer_ms(&self) -> Option<u64> {
        self.core
            .state_mut()
            .timers
            .iter()
            .map(|(due, _)| *due)
            .min()
    }

    /// What the stream's signals said since the last call.
    pub fn take_events(&self) -> Vec<StreamEvent> {
        std::mem::take(&mut self.core.state_mut().events)
    }

    pub fn is_started(&self) -> bool {
        !self.core.state_mut().id.is_empty()
    }

    pub fn is_ended(&self) -> bool {
        self.core.state_mut().ended
    }

    pub fn id(&self) -> String {
        self.core.state_mut().id.clone()
    }

    /// The host's notebook folder ("" before `Started`).
    pub fn root(&self) -> String {
        self.core.state_mut().root.clone()
    }

    /// How long the host may stay unreachable before the stream ends (default 15 minutes).
    pub fn set_unreachable_ms(&self, ms: i64) {
        self.core.state_mut().unreachable_ms = ms;
    }

    pub fn unreachable_ms(&self) -> i64 {
        self.core.state_mut().unreachable_ms
    }

    /// The waits between tries after a failure (default 1, 2, 5, 10, 30 s; the last one repeats).
    pub fn set_retry_delays(&self, ms: &[i32]) {
        self.core.state_mut().retry_delays = ms.to_vec();
    }

    /// How long a receive waits on the host (seconds, default [`REMOTE_WAIT_SECONDS`]).
    pub fn set_wait_seconds(&self, seconds: i32) {
        self.core.state_mut().wait_seconds = seconds;
    }
}
