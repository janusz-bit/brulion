//! The host's event loop and network for the tests: tasks, delayed tasks (virtual time), and an
//! [`Http`] double whose answers come from a function of the request, one at a time, when the
//! loop says (a request the function does not answer stays open for good: a stalled connection).
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use brulion_host::{Http, HttpCallback, HttpError, HttpRequest, HttpResult, RequestId};
use brulion_sync::{Post, Task};

type Responder = Box<dyn FnMut(&HttpRequest) -> Option<HttpResult>>;

/// An [`Http`] answered by a function.
pub struct Net {
    pending: RefCell<VecDeque<(RequestId, HttpRequest, HttpCallback)>>,
    responder: RefCell<Responder>,
    next: Cell<u64>,
}

impl std::fmt::Debug for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Net").finish_non_exhaustive()
    }
}

impl Net {
    pub fn new(responder: impl FnMut(&HttpRequest) -> Option<HttpResult> + 'static) -> Rc<Net> {
        Rc::new(Net {
            pending: RefCell::new(VecDeque::new()),
            responder: RefCell::new(Box::new(responder)),
            next: Cell::new(1),
        })
    }

    /// Answers the oldest request; false when there is none.
    pub fn run_one(&self) -> bool {
        let next = self.pending.borrow_mut().pop_front();
        let Some((_, request, done)) = next else {
            return false;
        };
        let answer = (self.responder.borrow_mut())(&request);
        if let Some(result) = answer {
            done(result);
        }
        true
    }
}

impl Http for Net {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = RequestId(self.next.get());
        self.next.set(id.0 + 1);
        self.pending.borrow_mut().push_back((id, request, done));
        id
    }

    fn cancel(&self, id: RequestId) {
        let found = {
            let mut pending = self.pending.borrow_mut();
            let at = pending.iter().position(|(queued, _, _)| *queued == id);
            at.and_then(|at| pending.remove(at))
        };
        if let Some((_, _, done)) = found {
            done(Err(HttpError::Cancelled));
        }
    }
}

/// The host's event loop: tasks run in order, then the networks answer, then delayed tasks run
/// (virtual time moves on).
#[derive(Default)]
pub struct EventLoop {
    tasks: RefCell<VecDeque<Task>>,
    delayed: RefCell<Vec<(u64, u64, Task)>>,
    nets: RefCell<Vec<Rc<Net>>>,
    now_ms: Cell<u64>,
    seq: Cell<u64>,
}

impl EventLoop {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn post(self: &Rc<Self>) -> Post {
        let me = self.clone();
        Rc::new(move |task| me.tasks.borrow_mut().push_back(task))
    }

    pub fn post_after(self: &Rc<Self>) -> Rc<dyn Fn(u32, Task)> {
        let me = self.clone();
        Rc::new(move |ms, task| {
            let seq = me.seq.get();
            me.seq.set(seq + 1);
            me.delayed
                .borrow_mut()
                .push((me.now_ms.get() + u64::from(ms), seq, task));
        })
    }

    pub fn monotonic(self: &Rc<Self>) -> Rc<dyn Fn() -> i64> {
        let me = self.clone();
        Rc::new(move || me.now_ms.get() as i64)
    }

    pub fn add_net(&self, net: &Rc<Net>) {
        self.nets.borrow_mut().push(net.clone());
    }

    fn step(&self) -> bool {
        let task = self.tasks.borrow_mut().pop_front();
        if let Some(task) = task {
            task();
            return true;
        }
        let nets: Vec<Rc<Net>> = self.nets.borrow().clone();
        for net in nets {
            if net.run_one() {
                return true;
            }
        }
        let due = {
            let mut delayed = self.delayed.borrow_mut();
            let first = delayed
                .iter()
                .enumerate()
                .min_by_key(|(_, (due, seq, _))| (*due, *seq))
                .map(|(i, _)| i);
            first.map(|i| delayed.remove(i))
        };
        if let Some((due, _, task)) = due {
            self.now_ms.set(self.now_ms.get().max(due));
            task();
            return true;
        }
        false
    }

    /// Runs until `done` holds or nothing is left; false when it never held.
    pub fn run_until(&self, done: impl Fn() -> bool) -> bool {
        for _ in 0..2_000_000 {
            if done() {
                return true;
            }
            if !self.step() {
                return done();
            }
        }
        done()
    }

    pub fn run_all(&self) {
        self.run_until(|| false);
    }
}
