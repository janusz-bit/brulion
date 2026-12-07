//! A lasting connection to the running app's control socket for a server of `brulion-cli` that the
//! app starts and that must never block on the app (`asynccontrolclient.h`): `acp serve` of the
//! app's agent sharing, which follows and steers the app's conversations for the user's phone.
//! A state machine (R7): the host's loop owns the socket and the clock (milliseconds, any origin)
//! and tells it what happened; it says what to do ([`ClientAction`]) and hands the answers back.
//!
//! * Ready once the app accepted its `hello {token, client}`: only then do calls go out. Requests
//!   are multiplexed on the one connection by their ids; their answers come in any order.
//! * Every call is answered once, and never inside [`AsyncControlClient::call`] itself: the app's
//!   answer; or a transport failure — `disconnected` when the link is down or drops before the
//!   answer (every call waiting fails then), `no_answer` after the call's time. Collect them with
//!   [`AsyncControlClient::take_answers`].
//! * Gone, not listening yet, or refusing the token: connected again and again after a wait that
//!   grows with the failures in a row ([`AsyncControlClient::set_retry_delays`], 250 ms … 5 s)
//!   until [`AsyncControlClient::stop`]. Only this user's process is talked to.

use std::collections::HashMap;

use brulion_qtjson::Object;

use crate::client::{Response, hello_params, request_line, response_object, response_of};
use crate::protocol::{clean_client_name, listener_problem};

/// The longest answer line taken (the app's answers are bounded far below it).
const MAX_ANSWER_BYTES: usize = 32 * 1024 * 1024;

/// A call's name: [`AsyncControlClient::take_answers`] says whose answer it is.
pub type CallId = u64;

/// What the host is to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClientAction {
    /// Connect a socket to the app's control socket, then tell [`AsyncControlClient::connected`]
    /// or [`AsyncControlClient::socket_error`].
    Connect,
    /// Write these bytes (request lines with their line breaks).
    Write(Vec<u8>),
    /// Close the socket.
    Close,
}

#[derive(Clone, Debug)]
struct Pending {
    call: CallId,
    deadline: u64,
}

/// The asynchronous client's state.
#[derive(Debug)]
pub struct AsyncControlClient {
    key: String,
    token: String,
    client: String,
    delays: Vec<u64>,
    failures: usize,
    running: bool,
    ready: bool,
    /// A socket exists (connecting or connected).
    socket: bool,
    hello_id: i64,
    next_id: i64,
    next_call: CallId,
    hello: Object,
    error: String,
    retry_at: Option<u64>,
    pending: HashMap<i64, Pending>,
    buffer: Vec<u8>,
    actions: Vec<ClientAction>,
    answers: Vec<(CallId, Response)>,
    ready_changes: Vec<bool>,
}

impl AsyncControlClient {
    /// `key` the app's control socket, `token` the grant it gave, `client` the name its log says.
    pub fn new(key: &str, token: &str, client: &str) -> AsyncControlClient {
        AsyncControlClient {
            key: key.to_owned(),
            token: token.trim().to_owned(),
            client: clean_client_name(client),
            delays: vec![250, 500, 1000, 2000, 5000],
            failures: 0,
            running: false,
            ready: false,
            socket: false,
            hello_id: 0,
            next_id: 1,
            next_call: 1,
            hello: Object::new(),
            error: String::new(),
            retry_at: None,
            pending: HashMap::new(),
            buffer: Vec::new(),
            actions: Vec::new(),
            answers: Vec::new(),
            ready_changes: Vec::new(),
        }
    }

    /// The control socket's key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The waits (ms) before connecting again after the first, second … failure in a row (the
    /// last repeats). Default 250, 500, 1000, 2000, 5000.
    pub fn set_retry_delays(&mut self, ms: &[u64]) {
        self.delays = ms.to_vec();
    }

    /// The app accepted the hello: calls go through.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// The app's answer to the hello (`{protocol, version, methods …}`; `{}` while not ready).
    pub fn hello(&self) -> &Object {
        &self.hello
    }

    /// Why the link is down: the app's refusal, why connecting failed ("" while ready, or before
    /// the first try).
    pub fn last_error(&self) -> &str {
        &self.error
    }

    /// Calls waiting for their answers.
    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    /// Connects (and again whenever the link drops) until [`AsyncControlClient::stop`].
    pub fn start(&mut self, _now: u64) {
        if self.running {
            return;
        }
        self.running = true;
        self.failures = 0;
        self.connect_now();
    }

    /// Ends the link: the calls waiting fail (`disconnected`).
    pub fn stop(&mut self) {
        self.running = false;
        self.retry_at = None;
        if self.socket {
            self.socket = false;
            self.actions.push(ClientAction::Close);
        }
        self.hello_id = 0;
        self.buffer.clear();
        let mut pending: Vec<(i64, Pending)> =
            std::mem::take(&mut self.pending).into_iter().collect();
        pending.sort_by_key(|(id, _)| *id);
        self.set_ready(false);
        for (_, p) in pending {
            self.fail_later(p.call, "disconnected", "The link to the app was ended");
        }
    }

    fn connect_now(&mut self) {
        if !self.running || self.socket {
            return;
        }
        self.socket = true;
        self.actions.push(ClientAction::Connect);
    }

    /// The socket connected: `peer_uid` is the process listening there (-1: it could not be
    /// read), `own_uid` this process's. Another user's is not talked to.
    pub fn connected(&mut self, peer_uid: i64, own_uid: i64, now: u64) {
        if !self.socket {
            return;
        }
        let problem = listener_problem(peer_uid, own_uid, &self.key);
        if !problem.is_empty() {
            self.dropped(&problem, now);
            return;
        }
        let who = hello_params(&self.token, &self.client).unwrap_or_default();
        self.hello_id = self.next_id;
        self.next_id += 1;
        let line = request_line(self.hello_id, "hello", &who);
        self.actions.push(ClientAction::Write(line));
    }

    /// Connecting failed or the socket broke (`why`: its error).
    pub fn socket_error(&mut self, why: &str, now: u64) {
        self.dropped(why, now);
    }

    /// The app closed the connection.
    pub fn closed(&mut self, now: u64) {
        self.dropped("The app closed the connection", now);
    }

    /// Bytes read from the socket.
    pub fn received(&mut self, data: &[u8], now: u64) {
        if !self.socket {
            return;
        }
        self.buffer.extend_from_slice(data);
        // An answer may end the link (a refused hello): then nothing more is read.
        while self.socket {
            let Some(end) = self.buffer.iter().position(|&b| b == b'\n') else {
                if self.buffer.len() > MAX_ANSWER_BYTES {
                    self.dropped(
                        &format!("The app's answer is longer than {MAX_ANSWER_BYTES} bytes"),
                        now,
                    );
                }
                return;
            };
            let raw: Vec<u8> = self.buffer.drain(..=end).collect();
            let o = response_object(&raw);
            let id = o.value("id");
            if !id.is_double() {
                continue; // (no answer of ours: a line that was no request, answered with null)
            }
            let n = id.to_integer_or(-1);
            let r = response_of(&o);
            if n == self.hello_id && self.hello_id != 0 {
                self.hello_id = 0;
                if !r.ok {
                    // The token is no grant (any more): said once, tried again after a while.
                    let why = format!("The app refused the grant: {} ({})", r.message, r.code);
                    self.dropped(&why, now);
                    return;
                }
                self.hello = r.result.as_object().cloned().unwrap_or_default();
                self.error.clear();
                self.failures = 0;
                self.set_ready(true);
                continue;
            }
            self.answer(n, r);
        }
    }

    /// The link is gone (`why`): every call waiting fails, and it is connected again later.
    fn dropped(&mut self, why: &str, now: u64) {
        if !self.socket {
            return;
        }
        self.socket = false;
        self.actions.push(ClientAction::Close);
        self.hello_id = 0;
        self.hello = Object::new();
        self.buffer.clear();
        self.error = why.to_owned();
        let mut pending: Vec<(i64, Pending)> =
            std::mem::take(&mut self.pending).into_iter().collect();
        pending.sort_by_key(|(id, _)| *id);
        self.set_ready(false);
        for (_, p) in pending {
            self.fail_later(
                p.call,
                "disconnected",
                &format!("The link to the app dropped: {why}"),
            );
        }
        if !self.running {
            return;
        }
        let delay = if self.delays.is_empty() {
            1000
        } else {
            self.delays[self.failures.min(self.delays.len() - 1)]
        };
        self.failures += 1;
        self.retry_at = Some(now + delay);
    }

    fn set_ready(&mut self, ready: bool) {
        if self.ready != ready {
            self.ready = ready;
            self.ready_changes.push(ready);
        }
    }

    fn answer(&mut self, id: i64, response: Response) {
        if let Some(p) = self.pending.remove(&id) {
            self.answers.push((p.call, response));
        } // (else one that timed out: its late answer dropped)
    }

    fn fail_later(&mut self, call: CallId, code: &str, message: &str) {
        self.answers
            .push((call, Response::transport_failure(code, message)));
    }

    /// Sends `method` with `params`; the answer (or a transport failure) is taken with
    /// [`AsyncControlClient::take_answers`], at most `timeout_ms` later — never before `call`
    /// returns.
    pub fn call(&mut self, method: &str, params: &Object, timeout_ms: u64, now: u64) -> CallId {
        let call = self.next_call;
        self.next_call += 1;
        if !self.ready || !self.socket {
            let message = if self.error.is_empty() {
                "Not connected to the app".to_owned()
            } else {
                format!("Not connected to the app: {}", self.error)
            };
            self.fail_later(call, "disconnected", &message);
            return call;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.pending.insert(
            id,
            Pending {
                call,
                deadline: now.saturating_add(timeout_ms),
            },
        );
        self.actions
            .push(ClientAction::Write(request_line(id, method, params)));
        call
    }

    /// The time has come (`now`): calls without an answer in time fail (`no_answer`), and a
    /// connection that waited long enough is tried again.
    pub fn poll(&mut self, now: u64) {
        let mut due: Vec<(u64, i64)> = self
            .pending
            .iter()
            .filter(|(_, p)| p.deadline <= now)
            .map(|(id, p)| (p.deadline, *id))
            .collect();
        due.sort_unstable();
        for (_, id) in due {
            if let Some(p) = self.pending.remove(&id) {
                self.fail_later(p.call, "no_answer", "The app did not answer in time");
            }
        }
        if self.retry_at.is_some_and(|at| at <= now) {
            self.retry_at = None;
            self.connect_now();
        }
    }

    /// When [`AsyncControlClient::poll`] is next due (a call's end, the next try to connect).
    pub fn next_wakeup(&self) -> Option<u64> {
        self.pending
            .values()
            .map(|p| p.deadline)
            .chain(self.retry_at)
            .min()
    }

    /// What the host is to do now.
    pub fn take_actions(&mut self) -> Vec<ClientAction> {
        std::mem::take(&mut self.actions)
    }

    /// The calls answered since: their ids and answers, in the order they came.
    pub fn take_answers(&mut self) -> Vec<(CallId, Response)> {
        std::mem::take(&mut self.answers)
    }

    /// `readyChanged`: the link came up (hello accepted: true) or went down (false), in order.
    pub fn take_ready_changes(&mut self) -> Vec<bool> {
        std::mem::take(&mut self.ready_changes)
    }
}
