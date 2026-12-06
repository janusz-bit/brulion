//! Doubles of the ai tests (`tst_ai.cpp`): an event loop of tasks, a transport that answers when
//! the test says, one that streams its answer in pieces, and a model on the device that answers
//! at once.

use brulion_ai::ai::{
    DataCallback, DoneCallback, LocalBackend, Partial, PartialCallback, Post, Reply, Request,
    Settings, StreamingHttp, Task,
};
use brulion_host::{Http, HttpCallback, HttpError, HttpRequest, HttpResponse, RequestId};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The host's event loop: what is posted runs when the test says.
#[derive(Clone, Default)]
pub struct EventLoop {
    tasks: Rc<RefCell<VecDeque<Task>>>,
}

impl std::fmt::Debug for EventLoop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventLoop").finish_non_exhaustive()
    }
}

impl EventLoop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn post(&self) -> Post {
        let tasks = self.tasks.clone();
        Rc::new(move |task| tasks.borrow_mut().push_back(task))
    }

    /// Runs what is posted (and what that posts), in order.
    pub fn run(&self) -> usize {
        let mut ran = 0;
        loop {
            let task = self.tasks.borrow_mut().pop_front();
            let Some(task) = task else {
                return ran;
            };
            task();
            ran += 1;
        }
    }
}

/// The replies a test collects: `done` callbacks push here.
#[derive(Debug, Clone, Default)]
pub struct Got(pub Arc<Mutex<Vec<Reply>>>);

impl Got {
    pub fn done(&self) -> DoneCallback {
        let list = self.0.clone();
        Box::new(move |reply| lock(&list).push(reply.clone()))
    }

    pub fn calls(&self) -> usize {
        lock(&self.0).len()
    }

    pub fn last(&self) -> Reply {
        lock(&self.0).last().cloned().expect("a reply")
    }
}

/// The partial answers a test collects.
#[derive(Debug, Clone, Default)]
pub struct Seen(pub Arc<Mutex<Vec<Partial>>>);

impl Seen {
    pub fn callback(&self) -> PartialCallback {
        let list = self.0.clone();
        Arc::new(move |p: &Partial| lock(&list).push(p.clone()))
    }

    pub fn list(&self) -> Vec<Partial> {
        lock(&self.0).clone()
    }
}

type Entry = (RequestId, Option<DataCallback>, HttpCallback);

/// A transport that answers every request with `answer` (a status and a body) when
/// [`flush`](Self::flush) is called, handing a streamed answer on in `pieces` first.
#[derive(Default)]
pub struct Transport {
    pub sent: Mutex<Vec<HttpRequest>>,
    pub status: Mutex<u16>,
    pub body: Mutex<Vec<u8>>,
    pub pieces: Mutex<Vec<Vec<u8>>>,
    pub aborted: AtomicBool,
    pending: Mutex<Vec<Entry>>,
    next: AtomicU64,
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transport").finish_non_exhaustive()
    }
}

impl Transport {
    pub fn new() -> Rc<Self> {
        let t = Self::default();
        *lock(&t.status) = 200;
        Rc::new(t)
    }

    pub fn answer(&self, status: u16, body: &[u8]) {
        *lock(&self.status) = status;
        *lock(&self.body) = body.to_vec();
    }

    /// Streams `pieces` (the body is their concatenation).
    pub fn stream(&self, pieces: Vec<Vec<u8>>) {
        *lock(&self.body) = pieces.concat();
        *lock(&self.pieces) = pieces;
    }

    pub fn sent_count(&self) -> usize {
        lock(&self.sent).len()
    }

    /// Answers the requests on their way.
    pub fn flush(&self) {
        let entries: Vec<Entry> = std::mem::take(&mut *lock(&self.pending));
        for (_, on_data, done) in entries {
            if let Some(mut on_data) = on_data {
                for piece in lock(&self.pieces).clone() {
                    on_data(&piece);
                }
            }
            done(Ok(HttpResponse {
                status: *lock(&self.status),
                headers: Vec::new(),
                body: lock(&self.body).clone(),
            }));
        }
    }

    fn add(
        &self,
        request: HttpRequest,
        on_data: Option<DataCallback>,
        done: HttpCallback,
    ) -> RequestId {
        let id = RequestId(self.next.fetch_add(1, Ordering::SeqCst) + 1);
        lock(&self.sent).push(request);
        lock(&self.pending).push((id, on_data, done));
        id
    }
}

impl Http for Transport {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        self.add(request, None, done)
    }

    fn cancel(&self, id: RequestId) {
        self.aborted.store(true, Ordering::SeqCst);
        let entry = {
            let mut pending = lock(&self.pending);
            pending
                .iter()
                .position(|(queued, _, _)| *queued == id)
                .map(|at| pending.remove(at))
        };
        if let Some((_, _, done)) = entry {
            done(Err(HttpError::Cancelled));
        }
    }
}

impl StreamingHttp for Transport {
    fn send_streaming(
        &self,
        request: HttpRequest,
        on_data: DataCallback,
        done: HttpCallback,
    ) -> RequestId {
        self.add(request, Some(on_data), done)
    }
}

/// A model on the device that answers at once (from the event loop).
pub struct FakeLocal {
    pub post: Post,
    pub requests: Mutex<Vec<Request>>,
    pub settings: Mutex<Vec<Settings>>,
    /// Each request: was it watched as it was written.
    pub partials: Mutex<Vec<bool>>,
    pub stopped: Mutex<Option<Arc<AtomicBool>>>,
}

impl std::fmt::Debug for FakeLocal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeLocal").finish_non_exhaustive()
    }
}

impl FakeLocal {
    pub fn new(post: Post) -> Rc<Self> {
        Rc::new(Self {
            post,
            requests: Mutex::new(Vec::new()),
            settings: Mutex::new(Vec::new()),
            partials: Mutex::new(Vec::new()),
            stopped: Mutex::new(None),
        })
    }
}

impl LocalBackend for FakeLocal {
    fn send(
        &self,
        settings: &Settings,
        request: &Request,
        done: DoneCallback,
        partial: Option<PartialCallback>,
        stopped: Arc<AtomicBool>,
    ) {
        lock(&self.settings).push(settings.clone());
        lock(&self.requests).push(request.clone());
        lock(&self.partials).push(partial.is_some());
        *lock(&self.stopped) = Some(stopped);
        let reply = Reply {
            ok: true,
            text: "Z urządzenia.".into(),
            model: settings.model.clone(),
            ..Reply::default()
        };
        (self.post)(Box::new(move || done(&reply)));
    }
}
