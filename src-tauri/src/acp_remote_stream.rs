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
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use brulion_acp::remote::{End, RemoteStream, StreamEvent, normalize_remote_base};
use brulion_acp::{APP_FEATURE, CODE_FEATURE, SCRATCH_FEATURE};
use brulion_host::{
    Clock, Header, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, HttpResult, RequestId,
};
use brulion_tr::tr;
use tauri_plugin_http::reqwest;

use crate::acp_agents::build_no_redirect_http_client;

/// How long a message may wait for the computer to take it, with no word from there, until it is
/// given back to the user.
pub(crate) const UNSENT_LIMIT_MS: u64 = 60_000;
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

/// The answer to one of the stream's requests, on its way to the session's thread.
pub(crate) struct HttpAnswer {
    id: u64,
    result: HttpResult,
}

pub(crate) type AnswerSink = Arc<dyn Fn(HttpAnswer) + Send + Sync>;

/// Why the session with the computer's agent is over, or a message to it is not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LinkFailure {
    /// The message waited for [`UNSENT_LIMIT_MS`]; `reached`: the computer answers, its agent says
    /// nothing.
    Unsent { reached: bool },
    Ended {
        why: End,
        detail: String,
        code: String,
    },
}

impl LinkFailure {
    /// For the user, in their language; never the token or an address.
    pub(crate) fn text(&self, target: &RemoteAgentTarget) -> String {
        let device = || target.device_name.clone();
        match self {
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
            LinkFailure::Ended { why, detail, code } => match (why, code.as_str()) {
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
                (End::Refused, _) if !detail.is_empty() => tr!(
                    "brulion::acp_remote_stream",
                    "“%1” refused the message: %2",
                    device(),
                    detail.clone()
                ),
                (End::AgentEnded, _) if !detail.is_empty() => tr!(
                    "brulion::acp_remote_stream",
                    "The agent on “%1” ended: %2",
                    device(),
                    detail.clone()
                ),
                _ => tr!(
                    "brulion::acp_remote_stream",
                    "The agent on “%1” ended.",
                    device()
                ),
            },
        }
    }
}

/// The app's HTTP client as the stream asks for it. It follows no redirect: every request carries
/// the device's token.
struct SessionHttp {
    client: reqwest::Client,
    answers: AnswerSink,
    next_id: Cell<u64>,
    waiting: RefCell<HashMap<u64, HttpCallback>>,
}

async fn run_request(client: reqwest::Client, request: HttpRequest) -> HttpResult {
    let failed = |e: reqwest::Error| {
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
    let mut response = builder.send().await.map_err(failed)?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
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
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        self.waiting.borrow_mut().insert(id, done);
        let (client, answers) = (self.client.clone(), Arc::clone(&self.answers));
        tauri::async_runtime::spawn(async move {
            let result = run_request(client, request).await;
            answers(HttpAnswer { id, result });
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
    /// Its number among the lines sent; none while the session it goes to is being made.
    line: Option<i64>,
}

pub(crate) struct RemoteLink {
    target: RemoteAgentTarget,
    http: Rc<SessionHttp>,
    stream: RemoteStream,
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
            client: build_no_redirect_http_client(10, 60)?,
            answers,
            next_id: Cell::new(1),
            waiting: RefCell::new(HashMap::new()),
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
            line: None,
        }));
    }

    /// Its turn was stopped or is over: nobody waits for it any more.
    pub(crate) fn forget_prompt(&self) {
        self.waiting.set(None);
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

    pub(crate) fn answered(&self, answer: HttpAnswer) {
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
        (waited >= self.target.unsent_limit_ms).then(|| LinkFailure::Unsent {
            // (All sent so far has arrived: it is the agent that does not answer.)
            reached: self.stream.is_started() && self.stream.taken() == self.stream.written(),
        })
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
