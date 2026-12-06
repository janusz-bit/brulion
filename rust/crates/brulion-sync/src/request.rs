//! Sending one request through an [`HttpTransport`] with the guarantees the clients rely on
//! (`request_p.h`): the callback runs exactly once, always from the event loop, and the limit of
//! an answer's size holds whatever carried the request.
//!
//! Differences from the C++: the time limit of the request is the transport's — the C++ also
//! armed a `QTimer` of its own, the core has no timers (R7) — and "only while the context object
//! lives" is the caller's (the clients check their own liveness in the callbacks).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::http::{HttpTransport, PieceFn, TransportRequest, TransportResponse, body_limit};
use crate::remote::{Callback, Post};

/// One finished request as the observer sees it (`HttpExchange` with its URL and its error).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exchange {
    pub method: String,
    /// The request's URL, user info removed.
    pub url: String,
    /// 0: no HTTP answer.
    pub status: i32,
    pub timed_out: bool,
    pub network_error: String,
    pub elapsed_ms: i64,
    /// The request's body.
    pub bytes_sent: i64,
    /// The answer's body.
    pub bytes_received: i64,
    pub content_type: String,
    pub protocol: String,
}

/// Observes every finished request (timing, sizes, status; also timeouts), right before `done`.
pub type ExchangeObserver = Box<dyn FnOnce(&Exchange)>;

/// The clock in ms (a monotonic one).
pub type NowMs = Rc<dyn Fn() -> i64>;

struct Pending {
    done: RefCell<Option<Callback<TransportResponse>>>,
    observe: RefCell<Option<ExchangeObserver>>,
    finished: Cell<bool>,
    in_send: Cell<bool>,
    started: i64,
    now: NowMs,
    method: String,
    url: String,
    bytes_sent: i64,
    max_body_bytes: i64,
    /// Bytes of the answer handed to the request's body sink.
    streamed: Cell<i64>,
}

impl Pending {
    fn finish(&self, answer: TransportResponse) {
        if self.finished.replace(true) {
            return;
        }
        // The limit holds whatever carried the request: a transport that reads no network (the
        // in-memory server of the tests) hands over all it has.
        let response = if answer.body.len() as i64 > body_limit(self.max_body_bytes) {
            TransportResponse::oversized(&self.method, &self.url, self.max_body_bytes)
        } else {
            answer
        };
        if let Some(observe) = self.observe.borrow_mut().take() {
            let url = brulion_qurl::Url::parse(&self.url, brulion_qurl::ParsingMode::Tolerant);
            observe(&Exchange {
                method: self.method.clone(),
                url: if url.is_valid() {
                    url.to_string_removing(true, false, false)
                } else {
                    self.url.clone()
                },
                status: response.status,
                timed_out: response.timed_out,
                network_error: response.network_error.clone(),
                elapsed_ms: (self.now)() - self.started,
                bytes_sent: self.bytes_sent,
                bytes_received: response.body.len() as i64 + self.streamed.get(),
                content_type: response.header("content-type"),
                protocol: response.protocol.clone(),
            });
        }
        if let Some(done) = self.done.borrow_mut().take() {
            done(response);
        }
    }
}

/// Sends `request` through `transport`. `done` runs exactly once — never inside this call. A
/// request without a transport fails with "No HTTP transport". `observe` (optional) runs right
/// before `done` with the exchange.
pub fn send_request(
    transport: Option<&Rc<dyn HttpTransport>>,
    post: &Post,
    now: &NowMs,
    request: TransportRequest,
    done: Callback<TransportResponse>,
    observe: Option<ExchangeObserver>,
) {
    let pending = Rc::new(Pending {
        done: RefCell::new(Some(done)),
        observe: RefCell::new(observe),
        finished: Cell::new(false),
        in_send: Cell::new(true),
        started: now(),
        now: Rc::clone(now),
        method: request.method.clone(),
        url: request.url.clone(),
        bytes_sent: request
            .body_reader
            .as_ref()
            .map_or(request.body.len() as i64, |b| b.size),
        max_body_bytes: request.max_body_bytes,
        streamed: Cell::new(0),
    });
    let mut sent = request;
    if let Some(sink) = sent.body_sink.take() {
        // Pieces after the answer (a late one) go nowhere: refused, which stops the transport's
        // request.
        let counted: PieceFn = {
            let pending = Rc::clone(&pending);
            Rc::new(move |piece: &[u8]| {
                if pending.finished.get() {
                    return false;
                }
                pending
                    .streamed
                    .set(pending.streamed.get() + piece.len() as i64);
                sink(piece)
            })
        };
        sent.body_sink = Some(counted);
    }
    let Some(transport) = transport else {
        let pending = Rc::clone(&pending);
        post(Box::new(move || {
            pending.finish(TransportResponse {
                network_error: "No HTTP transport".to_owned(),
                ..TransportResponse::default()
            });
        }));
        return;
    };
    let in_flight = Rc::clone(&pending);
    let post_again = Rc::clone(post);
    transport.send(
        sent,
        Box::new(move |response| {
            if in_flight.in_send.get() {
                // A transport answering synchronously: deliver from the event loop all the same.
                let pending = Rc::clone(&in_flight);
                post_again(Box::new(move || pending.finish(response)));
                return;
            }
            in_flight.finish(response);
        }),
    );
    pending.in_send.set(false);
}
