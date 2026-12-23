//! Doubles of the host's traits for the crates' tests: a fixed clock, HTTP and processes that
//! answer from a script. Their callbacks run when the test says ([`FakeHttp::run_pending`]), as a
//! host's would on its main thread later.

use crate::{
    Clock, Command, Exit, Http, HttpCallback, HttpError, HttpRequest, HttpResult, Output,
    ProcessCallback, ProcessId, RequestId, Spawner,
};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

/// A clock standing still at a given local time (and its UTC milliseconds), moved by hand. Each
/// clock stops at the end of its range rather than wrapping (the monotonic one at `u64::MAX`, the
/// UTC one at `i64::MIN`/`i64::MAX`, the local one at [`jiff::civil::DateTime::MIN`]/`MAX`).
#[derive(Debug)]
pub struct FixedClock {
    local: Mutex<jiff::civil::DateTime>,
    utc_ms: AtomicI64,
    monotonic_ms: AtomicU64,
}

impl FixedClock {
    pub fn new(local: jiff::civil::DateTime, utc_ms: i64) -> Self {
        Self {
            local: Mutex::new(local),
            utc_ms: AtomicI64::new(utc_ms),
            monotonic_ms: AtomicU64::new(0),
        }
    }

    /// Moves every clock on by `ms` (the local one too, as a wall clock would); a negative `ms`
    /// moves the wall clocks back and leaves the monotonic one where it is.
    pub fn advance(&self, ms: i64) {
        self.go_on(ms, ms);
    }

    /// The device sleeps for `ms`: the wall clocks go on, the monotonic one stands still, as on
    /// Linux and macOS.
    pub fn sleep(&self, ms: i64) {
        self.go_on(ms, 0);
    }

    fn go_on(&self, ms: i64, mono_ms: i64) {
        let mut local = self.local.lock().unwrap_or_else(|e| e.into_inner());
        *local = local
            .checked_add(jiff::SignedDuration::from_millis(ms))
            .unwrap_or(if ms < 0 {
                jiff::civil::DateTime::MIN
            } else {
                jiff::civil::DateTime::MAX
            });
        // Every writer holds the local clock's lock, so a load and a store cannot interleave with
        // another advance, and the three clocks move together.
        let utc = self.utc_ms.load(Ordering::SeqCst);
        self.utc_ms.store(utc.saturating_add(ms), Ordering::SeqCst);
        if mono_ms > 0 {
            let mono = self.monotonic_ms.load(Ordering::SeqCst);
            self.monotonic_ms.store(
                mono.saturating_add(mono_ms.unsigned_abs()),
                Ordering::SeqCst,
            );
        }
    }
}

impl Clock for FixedClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        *self.local.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn now_utc_ms(&self) -> i64 {
        self.utc_ms.load(Ordering::SeqCst)
    }
    fn monotonic_ms(&self) -> u64 {
        self.monotonic_ms.load(Ordering::SeqCst)
    }
}

type Responder = Box<dyn FnMut(&HttpRequest) -> HttpResult + Send>;

/// HTTP answered by a function of the request; requests and callbacks wait until
/// [`FakeHttp::run_pending`].
pub struct FakeHttp {
    responder: Mutex<Responder>,
    pending: Mutex<VecDeque<(RequestId, HttpRequest, HttpCallback)>>,
    sent: Mutex<Vec<HttpRequest>>,
    next: AtomicU64,
}

impl std::fmt::Debug for FakeHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeHttp").finish_non_exhaustive()
    }
}

impl FakeHttp {
    pub fn new(responder: impl FnMut(&HttpRequest) -> HttpResult + Send + 'static) -> Self {
        Self {
            responder: Mutex::new(Box::new(responder)),
            pending: Mutex::new(VecDeque::new()),
            sent: Mutex::new(Vec::new()),
            next: AtomicU64::new(1),
        }
    }

    /// Answers every request sent so far (and those their callbacks send), in order; returns
    /// how many were answered.
    pub fn run_pending(&self) -> usize {
        let mut answered = 0;
        loop {
            let next = self
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pop_front();
            let Some((_, request, done)) = next else {
                return answered;
            };
            let result = (self.responder.lock().unwrap_or_else(|e| e.into_inner()))(&request);
            done(result);
            answered += 1;
        }
    }

    /// Every request sent, in order.
    pub fn sent(&self) -> Vec<HttpRequest> {
        self.sent.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Http for FakeHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = RequestId(self.next.fetch_add(1, Ordering::SeqCst));
        self.sent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(request.clone());
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back((id, request, done));
        id
    }

    fn cancel(&self, id: RequestId) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = pending.iter().position(|(queued, _, _)| *queued == id) {
            let (_, _, done) = pending.remove(at).expect("position is in range");
            drop(pending);
            done(Err(HttpError::Cancelled));
        }
    }
}

type Runner = Box<dyn FnMut(&Command) -> Output + Send>;

/// Processes answered by a function of the command, when [`FakeSpawner::run_pending`] says.
pub struct FakeSpawner {
    runner: Mutex<Runner>,
    pending: Mutex<VecDeque<(ProcessId, Command, ProcessCallback)>>,
    next: AtomicU64,
}

impl std::fmt::Debug for FakeSpawner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeSpawner").finish_non_exhaustive()
    }
}

impl FakeSpawner {
    pub fn new(runner: impl FnMut(&Command) -> Output + Send + 'static) -> Self {
        Self {
            runner: Mutex::new(Box::new(runner)),
            pending: Mutex::new(VecDeque::new()),
            next: AtomicU64::new(1),
        }
    }

    /// Ends every process started so far, in order; returns how many.
    pub fn run_pending(&self) -> usize {
        let mut ended = 0;
        loop {
            let next = self
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pop_front();
            let Some((_, command, done)) = next else {
                return ended;
            };
            let output = (self.runner.lock().unwrap_or_else(|e| e.into_inner()))(&command);
            done(output);
            ended += 1;
        }
    }
}

impl Spawner for FakeSpawner {
    fn spawn(&self, command: Command, done: ProcessCallback) -> ProcessId {
        let id = ProcessId(self.next.fetch_add(1, Ordering::SeqCst));
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push_back((id, command, done));
        id
    }

    fn kill(&self, id: ProcessId) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = pending.iter().position(|(queued, _, _)| *queued == id) {
            let (_, _, done) = pending.remove(at).expect("position is in range");
            drop(pending);
            done(Output {
                exit: Exit::Crashed,
                stdout: Vec::new(),
                stderr: Vec::new(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Header, HttpResponse};
    use std::sync::Arc;

    #[test]
    fn fixed_clock_moves_by_hand() {
        let start = jiff::civil::date(2026, 10, 14).at(23, 59, 30, 0);
        let clock = FixedClock::new(start, 1_000);
        assert_eq!(clock.now_local(), start);
        clock.advance(45_000);
        assert_eq!(
            clock.now_local(),
            jiff::civil::date(2026, 10, 15).at(0, 0, 15, 0)
        );
        assert_eq!(clock.now_utc_ms(), 46_000);
        assert_eq!(clock.monotonic_ms(), 45_000);
        clock.advance(-15_000); // the wall clock goes back, the monotonic one does not
        assert_eq!(clock.now_utc_ms(), 31_000);
        assert_eq!(clock.monotonic_ms(), 45_000);
    }

    #[test]
    fn fake_http_answers_later_and_cancels() {
        let http = FakeHttp::new(|request| {
            if request.url.ends_with("/brak") {
                return Ok(HttpResponse {
                    status: 404,
                    ..Default::default()
                });
            }
            Ok(HttpResponse {
                status: 200,
                headers: vec![Header::new("Content-Type", "text/plain; charset=utf-8")],
                body: "Zażółć".as_bytes().to_vec(),
            })
        });
        let results = Arc::new(Mutex::new(Vec::new()));
        let sink = |results: &Arc<Mutex<Vec<HttpResult>>>| {
            let results = Arc::clone(results);
            Box::new(move |r: HttpResult| results.lock().unwrap().push(r)) as HttpCallback
        };
        http.send(
            HttpRequest::new("GET", "https://example.org/a"),
            sink(&results),
        );
        let cancelled = http.send(
            HttpRequest::new("GET", "https://example.org/b"),
            sink(&results),
        );
        http.send(
            HttpRequest::new("GET", "https://example.org/brak"),
            sink(&results),
        );
        assert!(
            results.lock().unwrap().is_empty(),
            "never before send returns"
        );
        http.cancel(cancelled);
        http.cancel(RequestId(999)); // unknown: nothing
        assert_eq!(http.run_pending(), 2);
        let results = results.lock().unwrap();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0], Err(HttpError::Cancelled));
        let ok = results[1].as_ref().unwrap();
        assert_eq!(ok.status, 200);
        assert_eq!(ok.header("content-type"), Some("text/plain; charset=utf-8"));
        assert_eq!(ok.body, "Zażółć".as_bytes());
        assert_eq!(results[2].as_ref().unwrap().status, 404);
        assert_eq!(http.sent().len(), 3);
    }

    #[test]
    fn fake_spawner_runs_and_kills() {
        let spawner = FakeSpawner::new(|command| Output {
            exit: Exit::Code(if command.args.is_empty() { 1 } else { 0 }),
            stdout: command.args.join(" ").into_bytes(),
            stderr: Vec::new(),
        });
        let outputs = Arc::new(Mutex::new(Vec::new()));
        let sink = |outputs: &Arc<Mutex<Vec<Output>>>| {
            let outputs = Arc::clone(outputs);
            Box::new(move |o: Output| outputs.lock().unwrap().push(o)) as ProcessCallback
        };
        spawner.spawn(Command::new("git").arg("status").arg("ąę"), sink(&outputs));
        let killed = spawner.spawn(Command::new("sleep"), sink(&outputs));
        spawner.kill(killed);
        assert_eq!(spawner.run_pending(), 1);
        let outputs = outputs.lock().unwrap();
        assert_eq!(outputs[0].exit, Exit::Crashed);
        assert_eq!(outputs[1].exit, Exit::Code(0));
        assert_eq!(outputs[1].stdout, "status ąę".as_bytes());
    }

    #[test]
    fn cancel_and_kill_take_the_entry_out_of_the_queue() {
        let http = FakeHttp::new(|_| Ok(HttpResponse::default()));
        let a = http.send(HttpRequest::new("GET", "https://a"), Box::new(|_| {}));
        let b = http.send(HttpRequest::new("GET", "https://b"), Box::new(|_| {}));
        http.cancel(a);
        let queued: Vec<RequestId> = http.pending.lock().unwrap().iter().map(|e| e.0).collect();
        assert_eq!(queued, [b]);
        let c = http.send(HttpRequest::new("GET", "https://c"), Box::new(|_| {}));
        assert_eq!(c, RequestId(3), "a cancelled id is not handed out again");
        assert_eq!(http.run_pending(), 2);
        assert!(http.pending.lock().unwrap().is_empty());

        let spawner = FakeSpawner::new(|_| Output {
            exit: Exit::Code(0),
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
        let p = spawner.spawn(Command::new("a"), Box::new(|_| {}));
        let q = spawner.spawn(Command::new("b"), Box::new(|_| {}));
        spawner.kill(q);
        let queued: Vec<ProcessId> = spawner
            .pending
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.0)
            .collect();
        assert_eq!(queued, [p]);
        assert_eq!(
            spawner.spawn(Command::new("c"), Box::new(|_| {})),
            ProcessId(3)
        );
    }

    #[test]
    fn fixed_clock_keeps_utc_as_a_signed_value() {
        let clock = FixedClock::new(jiff::civil::date(1969, 12, 31).at(23, 0, 0, 0), -3_600_000);
        assert_eq!(clock.utc_ms.load(Ordering::SeqCst), -3_600_000);
        clock.advance(3_600_000);
        assert_eq!(clock.now_utc_ms(), 0);
        assert_eq!(
            clock.now_local(),
            jiff::civil::date(1970, 1, 1).at(0, 0, 0, 0)
        );
    }
}
