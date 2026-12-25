//! An agent of a paired computer, as the thread of its session holds it: the stream of the
//! protocol's lines ([`brulion_acp::remote::RemoteStream`], which counts them, sends what was lost
//! on the way again and never twice) over the app's HTTP client, and what the user is told when the
//! computer does not take a message.
//!
//! The stream lives on one thread and hears of its requests by callbacks. The requests run on
//! Tauri's runtime; their answers come back through the session's own queue (`answered`), so that
//! the session's thread waits for everything at one place.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use brulion_acp::remote::{
    End, REPLACED_STREAM, RemoteErrorKind, RemoteStream, RemoteTurn, StreamEvent,
    cancel_remote_turn, fetch_remote_turn, normalize_remote_base,
};
use brulion_acp::{APP_FEATURE, CODE_FEATURE, SCRATCH_FEATURE};
use brulion_host::{
    Clock, Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, HttpResult, RequestId,
};
use brulion_tr::tr;
use tauri_plugin_http::reqwest;

use crate::send_failure::public_words;

/// How long a message may wait for the computer to take it, with no word from there, until it is
/// given back to the user.
pub(crate) const UNSENT_LIMIT_MS: u64 = 60_000;
/// So many times longer while the computer answers and only its agent says nothing yet: one started
/// for the first time may have to be downloaded there (`npx`).
const AGENT_START_FACTOR: u64 = 4;
/// So many times longer at most, however much the agent says without taking the message.
const WAIT_IN_ALL_FACTOR: u64 = 15;
/// The waits between tries after a failure: a network that is back is found within seconds.
const RETRY_DELAYS_MS: [i32; 12] = [
    500, 1000, 2000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 15_000,
];
/// An answer of the computer is 4 MiB at most, but for one message bigger than that (a picture).
const MAX_ANSWER_BYTES: usize = 64 * 1024 * 1024;

/// The computer and its agent.
#[derive(Clone)]
pub(crate) struct RemoteAgentTarget {
    pub base_url: String,
    pub token: String,
    pub agent_id: String,
    /// As the user knows the computer.
    pub device_name: String,
    /// [`UNSENT_LIMIT_MS`] but in tests.
    pub unsent_limit_ms: u64,
}

impl RemoteAgentTarget {
    /// The first line of what the computer says, as it is shown and saved: with nothing in it of
    /// what this device told it alone, its token and the computer's address.
    fn public_line(&self, detail: &str) -> Option<String> {
        let line = detail.lines().find(|line| !line.trim().is_empty())?;
        let base = self.base_url.trim().trim_end_matches('/');
        let url = reqwest::Url::parse(base).ok();
        // (A short name alone is a word like any other, and often what the user calls it.)
        let host = url.as_ref().and_then(|url| url.host_str());
        let host = host.unwrap_or_default().trim_matches(['[', ']']);
        let authority = url.as_ref().map_or("", |url| url.authority());
        public_words(line, &[self.token.trim(), base, authority, host])
    }
}

/// The answer to one of the stream's requests, on its way to the session's thread.
pub(crate) struct HttpAnswer {
    id: u64,
    result: HttpResult,
    /// The request may have reached the computer: false when no connection was made.
    has_left: bool,
}

pub(crate) type AnswerSink = Arc<dyn Fn(HttpAnswer) + Send + Sync>;

/// Why the session with the computer's agent is over, or a message to it is not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LinkFailure {
    /// The message waited for [`UNSENT_LIMIT_MS`]; `reached`: the computer answers, its agent says
    /// nothing ([`AGENT_START_FACTOR`]).
    Unsent { reached: bool },
    /// The computer may have the message: the connection was lost before it said so.
    Doubtful,
    /// The computer has the message; how its turn went is not to be learned.
    AnswerLost,
    /// The user stopped the turn before its message left this device.
    Stopped,
    Ended {
        why: End,
        detail: String,
        code: String,
    },
}

impl LinkFailure {
    pub(crate) fn connection_lost() -> Self {
        LinkFailure::Ended {
            why: End::Unreachable,
            detail: String::new(),
            code: String::new(),
        }
    }

    /// For the user, in their language; never the token or an address.
    pub(crate) fn text(&self, target: &RemoteAgentTarget) -> String {
        let device = || target.device_name.clone();
        match self {
            LinkFailure::Doubtful => tr!(
                "brulion::acp_remote_stream",
                "The connection to “%1” was lost. It may have the message already.",
                device()
            ),
            LinkFailure::AnswerLost => tr!(
                "brulion::acp_remote_stream",
                "“%1” has the message, but the answer did not come back.",
                device()
            ),
            LinkFailure::Stopped => tr!(
                "brulion::acp_remote_stream",
                "Stopped. The message was not sent."
            ),
            LinkFailure::Unsent { reached: false } => tr!(
                "brulion::acp_remote_stream",
                "Could not reach “%1”. The message was not sent.",
                device()
            ),
            LinkFailure::Unsent { reached: true } => tr!(
                "brulion::acp_remote_stream",
                "The agent on “%1” does not answer. The message was not sent.",
                device()
            ),
            LinkFailure::Ended { why, detail, code } => match (*why, code.as_str()) {
                (End::Unauthorized, _) => tr!(
                    "brulion::acp_remote_stream",
                    "“%1” no longer accepts this device. Pair it again.",
                    device()
                ),
                (End::Version, _) => tr!(
                    "brulion::acp_remote_stream",
                    "Brulion on “%1” is too old or too new for this one. Update both.",
                    device()
                ),
                (End::Unreachable, _) => tr!(
                    "brulion::acp_remote_stream",
                    "The connection to “%1” was lost.",
                    device()
                ),
                (End::Refused, "unknown_agent") => tr!(
                    "brulion::acp_remote_stream",
                    "“%1” does not share the agent “%2”.",
                    device(),
                    target.agent_id.clone()
                ),
                (End::Refused, "too_many_streams") => tr!(
                    "brulion::acp_remote_stream",
                    "Too many agents work on “%1” now. Try again when one is done.",
                    device()
                ),
                (End::Refused, "scope") => tr!(
                    "brulion::acp_remote_stream",
                    "“%1” does not let this device use its agents.",
                    device()
                ),
                (End::Refused, _) => match target.public_line(detail) {
                    Some(words) => tr!(
                        "brulion::acp_remote_stream",
                        "“%1” refused the message: %2",
                        device(),
                        words
                    ),
                    None => tr!(
                        "brulion::acp_remote_stream",
                        "“%1” refused the message.",
                        device()
                    ),
                },
                (End::AgentEnded, _) if detail == REPLACED_STREAM => tr!(
                    "brulion::acp_remote_stream",
                    "Another thread started the agent on “%1” again.",
                    device()
                ),
                _ => match target.public_line(detail) {
                    Some(words) if *why == End::AgentEnded => tr!(
                        "brulion::acp_remote_stream",
                        "The agent on “%1” ended: %2",
                        device(),
                        words
                    ),
                    _ => tr!(
                        "brulion::acp_remote_stream",
                        "The agent on “%1” ended.",
                        device()
                    ),
                },
            },
        }
    }
}

/// Numbers the requests of all links: a late answer of one that is over is no answer of the next.
static LAST_REQUEST: AtomicU64 = AtomicU64::new(0);

/// The app's HTTP client as the stream asks for it. It follows no redirect: every request carries
/// the device's token.
struct SessionHttp {
    client: reqwest::Client,
    answers: AnswerSink,
    waiting: RefCell<HashMap<u64, HttpCallback>>,
    /// The batches of lines on their way.
    sends: RefCell<HashSet<u64>>,
}

/// Every request makes a connection of its own: one kept from before may be dead by now, and a
/// message lost with it would look like one that may have arrived.
fn new_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .pool_max_idle_per_host(0)
        .build()
        .map_err(|e| format!("Cannot build HTTP client for remote ACP: {e}"))
}

fn is_send(request: &HttpRequest) -> bool {
    request.method == "POST" && request.url.ends_with("/send")
}

async fn run_request(
    client: reqwest::Client,
    request: HttpRequest,
    has_left: &mut bool,
) -> HttpResult {
    *has_left = true;
    let mut failed = |e: reqwest::Error| {
        *has_left = !e.is_connect();
        if e.is_timeout() {
            HttpError::Timeout
        } else {
            HttpError::Network(e.without_url().to_string())
        }
    };
    let method = reqwest::Method::from_bytes(request.method.as_bytes())
        .map_err(|e| HttpError::Network(e.to_string()))?;
    let mut builder = client.request(method, &request.url).body(request.body);
    for header in &request.headers {
        builder = builder.header(header.name.as_str(), header.value.as_str());
    }
    if request.timeout_ms > 0 {
        builder = builder.timeout(Duration::from_millis(u64::from(request.timeout_ms)));
    }
    let mut response = builder.send().await.map_err(&mut failed)?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(&mut failed)? {
        if body.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err(HttpError::Network("the answer is too large".to_owned()));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(HttpResponse {
        status,
        headers: Vec::<Header>::new(),
        body,
    })
}

impl Http for SessionHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = LAST_REQUEST.fetch_add(1, Ordering::Relaxed) + 1;
        if is_send(&request) {
            self.sends.borrow_mut().insert(id);
        }
        self.waiting.borrow_mut().insert(id, done);
        let (client, answers) = (self.client.clone(), Arc::clone(&self.answers));
        tauri::async_runtime::spawn(async move {
            let mut has_left = false;
            let result = run_request(client, request, &mut has_left).await;
            answers(HttpAnswer {
                id,
                result,
                has_left,
            });
        });
        RequestId(id)
    }

    fn cancel(&self, id: RequestId) {
        if let Some(done) = self.waiting.borrow_mut().remove(&id.0) {
            done(Err(HttpError::Cancelled));
        }
    }
}

/// The message of the turn that the computer has not taken yet.
#[derive(Debug, Clone, Copy)]
struct Waiting {
    /// Since when nothing came from the computer.
    since: u64,
    /// Since when it waits at all.
    from: u64,
    /// Its number among the lines sent; none while the session it goes to is being made.
    line: Option<i64>,
}

pub(crate) struct RemoteLink {
    target: RemoteAgentTarget,
    http: Rc<SessionHttp>,
    stream: RemoteStream,
    /// The computer may have the lines before this one without this side hearing so: an answer to a
    /// batch got lost.
    doubtful_before: Cell<i64>,
    clock: Arc<dyn Clock + Send + Sync>,
    waiting: Cell<Option<Waiting>>,
}

impl RemoteLink {
    /// Asks the computer to start its agent; what is written meanwhile waits.
    pub(crate) fn open(
        target: RemoteAgentTarget,
        answers: AnswerSink,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, String> {
        // (A request brings its own time limit.)
        let http = Rc::new(SessionHttp {
            client: new_client()?,
            answers,
            waiting: RefCell::new(HashMap::new()),
            sends: RefCell::new(HashSet::new()),
        });
        let stream = RemoteStream::new(
            Rc::clone(&http) as Rc<dyn Http>,
            Arc::clone(&clock),
            &normalize_remote_base(&target.base_url),
            target.token.trim(),
            &target.agent_id,
        );
        stream.set_retry_delays(&RETRY_DELAYS_MS);
        stream.set_features(&[APP_FEATURE, CODE_FEATURE, SCRATCH_FEATURE].map(str::to_owned));
        stream.start();
        Ok(Self {
            target,
            http,
            stream,
            doubtful_before: Cell::new(0),
            clock,
            waiting: Cell::new(None),
        })
    }

    pub(crate) fn target(&self) -> &RemoteAgentTarget {
        &self.target
    }

    /// The lines of the protocol, for the agent.
    pub(crate) fn write(&self, bytes: &[u8]) {
        for line in bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
            if let Some(waiting) = self.waiting.get()
                && waiting.line.is_none()
                && is_prompt(line)
            {
                self.waiting.set(Some(Waiting {
                    line: Some(self.stream.written()),
                    ..waiting
                }));
            }
            self.stream.write(line);
        }
    }

    /// A message of the user is about to go: [`Self::take_delivered`] says when it is there.
    pub(crate) fn expect_prompt(&self) {
        self.waiting.set(Some(Waiting {
            since: self.clock.monotonic_ms(),
            from: self.clock.monotonic_ms(),
            line: None,
        }));
    }

    /// Its turn was stopped or is over: nobody waits for it any more.
    pub(crate) fn forget_prompt(&self) {
        self.waiting.set(None);
    }

    /// Nothing goes through the stream any more.
    pub(crate) fn is_ended(&self) -> bool {
        self.stream.is_ended()
    }

    /// What the computer says against the message, as the user is told.
    pub(crate) fn refusal_text(&self, detail: &str) -> String {
        let refused = LinkFailure::Ended {
            why: End::Refused,
            detail: detail.to_owned(),
            code: String::new(),
        };
        refused.text(&self.target)
    }

    /// The error the agent answers a message with, as the user is told.
    pub(crate) fn error_text(&self, detail: &str) -> String {
        let words = self.target.public_line(detail);
        words.unwrap_or_else(|| LinkFailure::AnswerLost.text(&self.target))
    }

    /// The computer does not have the message yet.
    pub(crate) fn is_prompt_unsent(&self) -> bool {
        self.waiting.get().is_some()
    }

    /// The computer has the message; true once.
    pub(crate) fn take_delivered(&self) -> bool {
        let is_taken = self
            .waiting
            .get()
            .and_then(|waiting| waiting.line)
            .is_some_and(|line| self.stream.taken() > line);
        if is_taken {
            self.waiting.set(None);
        }
        is_taken
    }

    /// The line of the message that is waited for; none: it was not written yet.
    pub(crate) fn prompt_line(&self) -> Option<i64> {
        self.waiting.get().and_then(|waiting| waiting.line)
    }

    /// The computer said that it has this line.
    pub(crate) fn has_taken(&self, line: i64) -> bool {
        self.stream.taken() > line
    }

    /// The computer may have the message without having said so.
    pub(crate) fn is_doubtful(&self) -> bool {
        self.prompt_line()
            .is_some_and(|line| self.is_line_doubtful(line))
    }

    /// As [`Self::is_doubtful`], for this line.
    fn is_line_doubtful(&self, line: i64) -> bool {
        line < self.doubtful_before.get() && !self.has_taken(line)
    }

    /// As [`Self::is_doubtful`], or the message is on its way in this moment.
    pub(crate) fn may_have_arrived(&self) -> bool {
        self.prompt_line()
            .is_some_and(|line| self.may_have_line(line))
    }

    /// As [`Self::may_have_arrived`], for this line.
    pub(crate) fn may_have_line(&self, line: i64) -> bool {
        let is_sending = !self.http.sends.borrow().is_empty();
        let is_posted = is_sending && line < self.stream.posted();
        self.is_line_doubtful(line) || is_posted && !self.has_taken(line)
    }

    /// Asks the computer for the last turn of the agent's session `session`, `wait` seconds for its
    /// end; `None`: it knows of none. Also when the stream is over.
    pub(crate) fn ask_turn(
        &self,
        session: &str,
        wait: i32,
        done: impl FnOnce(Result<Option<RemoteTurn>, ()>) + 'static,
    ) {
        let base = normalize_remote_base(&self.target.base_url);
        fetch_remote_turn(
            &*self.http,
            &base,
            self.target.token.trim(),
            session,
            wait,
            Box::new(move |turn, error| {
                done(match error.kind {
                    RemoteErrorKind::None => Ok(Some(turn)),
                    RemoteErrorKind::Refused if error.status == 404 => Ok(None),
                    _ => Err(()),
                });
            }),
        );
    }

    pub(crate) fn cancel_turn(&self, session: &str) {
        let base = normalize_remote_base(&self.target.base_url);
        cancel_remote_turn(&*self.http, &base, self.target.token.trim(), session);
    }

    pub(crate) fn answered(&self, answer: HttpAnswer) {
        if self.http.sends.borrow_mut().remove(&answer.id) {
            let is_lost = match &answer.result {
                Ok(response) => response.status >= 500,
                Err(_) => answer.has_left,
            };
            if is_lost {
                // (One batch is on its way at a time.)
                self.doubtful_before.set(self.stream.posted());
            }
        }
        let done = self.http.waiting.borrow_mut().remove(&answer.id);
        if let Some(done) = done {
            done(answer.result);
        }
    }

    /// Does what is due and answers what the stream has to say.
    pub(crate) fn poll(&self) -> Vec<StreamEvent> {
        self.stream.run_timers();
        let events = self.stream.take_events();
        if !events.is_empty()
            && let Some(waiting) = self.waiting.get()
        {
            self.waiting.set(Some(Waiting {
                since: self.clock.monotonic_ms(),
                ..waiting
            }));
        }
        events
    }

    /// The message waited too long.
    pub(crate) fn overdue(&self) -> Option<LinkFailure> {
        let waiting = self.waiting.get()?;
        let waited = self.clock.monotonic_ms().saturating_sub(waiting.since);
        // (All sent so far has arrived: it is the agent that does not answer.)
        let reached = self.stream.is_started() && self.stream.taken() == self.stream.written();
        let factor = if reached { AGENT_START_FACTOR } else { 1 };
        if !self.http.sends.borrow().is_empty() && waited < self.target.unsent_limit_ms * 2 {
            // (Its last try tells within its own time limit whether it left this device.)
            return None;
        }
        let in_all = self.clock.monotonic_ms().saturating_sub(waiting.from);
        let is_over = waited >= self.target.unsent_limit_ms * factor
            || in_all >= self.target.unsent_limit_ms * WAIT_IN_ALL_FACTOR;
        is_over.then_some(LinkFailure::Unsent { reached })
    }

    /// How long the session's thread may sleep, `most` milliseconds at most.
    pub(crate) fn sleep_ms(&self, most: u64) -> u64 {
        self.stream.next_timer_ms().map_or(most, |due| {
            due.saturating_sub(self.clock.monotonic_ms()).min(most)
        })
    }

    /// All that was written has arrived, or never will.
    pub(crate) fn is_flushed(&self) -> bool {
        self.stream.is_ended()
            || !self.stream.is_started()
            || self.stream.taken() == self.stream.written()
    }

    /// The agent's process ends on the computer (after its turn, if one runs).
    pub(crate) fn stop(&self) {
        self.stream.stop();
    }
}

fn is_prompt(line: &[u8]) -> bool {
    brulion_qtjson::parse(line)
        .is_ok_and(|message| message.get("method").as_str() == Some("session/prompt"))
}

#[cfg(test)]
mod tests;
