//! The clients' requests over the host's [`Http`] (R7): what `sync::HttpTransport` and
//! `NetworkHttpTransport` are in the C++.
//!
//! [`Http::send`]'s callback is `Send`, the clients' callbacks (and a [`crate::RepoSync`]'s run)
//! are not: they share `Rc`s, as brulion-sync's do. The callback given to the host therefore holds
//! only the number of its call; the handler waits in a table of the thread the client lives on
//! (the host's main thread: "its callbacks run on the host's main thread") and is taken from it
//! when the answer comes. A client that is dropped takes its handlers out of the table: late
//! answers are dropped, as the C++ clients' `QPointer`s drop them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_host::{Header, Http, HttpError, HttpRequest, HttpResult};
use brulion_sync::Post;

/// What a cancelled call answers (no transport sends a negative status).
pub const CANCELLED_STATUS: i32 = -1;

/// A finished request (`sync::HttpResponse`): status 0 is "no HTTP answer" (`network_error` says
/// why, `timed_out` whether it ran out of time), [`CANCELLED_STATUS`] a call cancelled.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reply {
    pub status: i32,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
    pub network_error: String,
    pub timed_out: bool,
}

impl Reply {
    /// An answer with `status` and `body`.
    pub fn new(status: i32, body: impl Into<Vec<u8>>) -> Self {
        Reply {
            status,
            body: body.into(),
            ..Reply::default()
        }
    }

    /// The first header named `name` (ASCII case-insensitive), "" when there is none.
    pub fn header(&self, name: &str) -> &str {
        self.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map_or("", |h| h.value.as_str())
    }

    pub fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|h| h.name.eq_ignore_ascii_case(name))
    }

    /// The reply with one more header.
    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push(Header::new(name, value));
        self
    }

    pub(crate) fn from_result(result: HttpResult) -> Self {
        match result {
            Ok(response) => Reply {
                status: i32::from(response.status),
                headers: response.headers,
                body: response.body,
                network_error: String::new(),
                timed_out: false,
            },
            Err(HttpError::Network(message)) => Reply {
                network_error: message,
                ..Reply::default()
            },
            Err(HttpError::Timeout) => Reply {
                network_error: "Timeout".to_owned(),
                timed_out: true,
                ..Reply::default()
            },
            Err(HttpError::Cancelled) => Reply::cancelled(),
        }
    }

    pub(crate) fn cancelled() -> Self {
        Reply {
            status: CANCELLED_STATUS,
            network_error: "Cancelled".to_owned(),
            ..Reply::default()
        }
    }
}

/// What handles a reply.
pub(crate) type Handler = Box<dyn FnOnce(&Reply)>;

type Open = HashMap<u64, Box<dyn FnOnce(HttpResult)>>;

thread_local! {
    /// The handlers of the calls open on this thread, by call number.
    static OPEN: RefCell<Open> = RefCell::new(HashMap::new());
}

static NEXT_CALL: AtomicU64 = AtomicU64::new(1);

fn take_handler(call: u64) -> Option<Box<dyn FnOnce(HttpResult)>> {
    OPEN.with(|open| open.borrow_mut().remove(&call))
}

/// Sends `request` over `http` without a client to cancel it: `handler` gets the reply once,
/// later (one-off questions, such as which API a server speaks).
pub(crate) fn send_once(http: &Rc<dyn Http>, request: HttpRequest, handler: Handler) {
    let call = NEXT_CALL.fetch_add(1, Ordering::Relaxed);
    OPEN.with(|open| {
        open.borrow_mut().insert(
            call,
            Box::new(move |result: HttpResult| handler(&Reply::from_result(result))),
        );
    });
    http.send(
        request,
        Box::new(move |result| {
            if let Some(handler) = take_handler(call) {
                handler(result);
            }
        }),
    );
}

/// A client's requests: sends them over [`Http`], keeps its open calls, answers them with
/// "cancelled" on [`Transport::cancel_all`].
pub(crate) struct Transport {
    http: Rc<dyn Http>,
    post: Post,
    /// Calls sent and maybe not answered yet.
    calls: RefCell<Vec<u64>>,
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Transport").finish_non_exhaustive()
    }
}

impl Transport {
    pub(crate) fn new(http: Rc<dyn Http>, post: Post) -> Self {
        Transport {
            http,
            post,
            calls: RefCell::new(Vec::new()),
        }
    }

    pub(crate) fn post(&self) -> &Post {
        &self.post
    }

    /// Sends `request`; `handler` gets the reply once, later — unless the call is cancelled or the
    /// transport dropped first.
    pub(crate) fn send(&self, request: HttpRequest, handler: Handler) {
        let call = NEXT_CALL.fetch_add(1, Ordering::Relaxed);
        OPEN.with(|open| {
            open.borrow_mut().insert(
                call,
                Box::new(move |result: HttpResult| handler(&Reply::from_result(result))),
            );
            let mut calls = self.calls.borrow_mut();
            calls.retain(|id| open.borrow().contains_key(id));
            calls.push(call);
        });
        self.http.send(
            request,
            Box::new(move |result| {
                if let Some(handler) = take_handler(call) {
                    handler(result);
                }
            }),
        );
    }

    /// Answers every open call with Cancelled, from the event loop (their late answers are
    /// dropped).
    pub(crate) fn cancel_all(&self) {
        let calls = std::mem::take(&mut *self.calls.borrow_mut());
        for call in calls {
            if let Some(handler) = take_handler(call) {
                (self.post)(Box::new(move || handler(Err(HttpError::Cancelled))));
            }
        }
    }

    /// Runs `task` from the event loop.
    pub(crate) fn later(&self, task: Box<dyn FnOnce()>) {
        (self.post)(task);
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        let calls = std::mem::take(&mut *self.calls.borrow_mut());
        // (A thread that is going away has no table left to clean.)
        let _ = OPEN.try_with(|open| {
            if let Ok(mut open) = open.try_borrow_mut() {
                for call in calls {
                    open.remove(&call);
                }
            }
        });
    }
}
