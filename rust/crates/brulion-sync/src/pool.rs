//! A tiny pool running asynchronous jobs with bounded concurrency (`pool_p.h`).
//!
//! A job receives a `done` callback it must call exactly once (synchronously or later; extra
//! calls are ignored). Jobs may add more jobs. After a job finishes, the next ones start from the
//! event loop, so a long queue of synchronous jobs neither recurses nor blocks the loop for long.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use crate::remote::Post;

/// Called once when a job is done (extra calls are ignored).
pub type Done = Box<dyn FnOnce()>;
/// A job.
pub type Job = Box<dyn FnOnce(Done)>;

struct Inner {
    queue: VecDeque<Job>,
    idle: Option<Box<dyn FnOnce()>>,
    limit: usize,
    running: usize,
    started: bool,
    stopped: bool,
    pump_scheduled: bool,
}

/// The pool (clones share it).
#[derive(Clone)]
pub struct JobPool {
    inner: Rc<RefCell<Inner>>,
    post: Post,
}

impl std::fmt::Debug for JobPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let i = self.inner.borrow();
        f.debug_struct("JobPool")
            .field("queued", &i.queue.len())
            .field("running", &i.running)
            .field("stopped", &i.stopped)
            .finish()
    }
}

impl JobPool {
    pub fn new(limit: i32, post: Post) -> Self {
        Self {
            inner: Rc::new(RefCell::new(Inner {
                queue: VecDeque::new(),
                idle: None,
                limit: limit.max(1) as usize,
                running: 0,
                started: false,
                stopped: false,
                pump_scheduled: false,
            })),
            post,
        }
    }

    pub fn add(&self, job: Job) {
        let started = {
            let mut i = self.inner.borrow_mut();
            i.queue.push_back(job);
            i.started
        };
        if started {
            self.schedule_pump();
        }
    }

    /// Start running jobs; `idle` runs once when no job is running and none is left to start
    /// (possibly synchronously, e.g. for an empty queue).
    pub fn start(&self, idle: Box<dyn FnOnce()>) {
        {
            let mut i = self.inner.borrow_mut();
            i.idle = Some(idle);
            i.started = true;
        }
        self.pump();
    }

    /// Start no further jobs; the running ones finish, then `idle` follows.
    pub fn stop(&self) {
        let started = {
            let mut i = self.inner.borrow_mut();
            if i.stopped {
                return;
            }
            i.stopped = true;
            i.started
        };
        if started {
            self.schedule_pump();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.inner.borrow().stopped
    }

    pub fn running(&self) -> usize {
        self.inner.borrow().running
    }

    fn pump(&self) {
        let limit = self.inner.borrow().limit;
        // At most `limit` starts per call: jobs that finish synchronously post the next pump.
        for _ in 0..limit {
            let job = {
                let mut i = self.inner.borrow_mut();
                if i.stopped || i.running >= i.limit {
                    break;
                }
                let Some(job) = i.queue.pop_front() else {
                    break;
                };
                i.running += 1;
                job
            };
            let pool = self.clone();
            let called = Rc::new(Cell::new(false));
            job(Box::new(move || {
                if called.replace(true) {
                    return;
                }
                pool.inner.borrow_mut().running -= 1;
                pool.schedule_pump();
            }));
        }
        let idle = {
            let mut i = self.inner.borrow_mut();
            if i.running == 0 && (i.queue.is_empty() || i.stopped) {
                i.idle.take()
            } else {
                None
            }
        };
        if let Some(idle) = idle {
            idle();
        }
    }

    fn schedule_pump(&self) {
        {
            let mut i = self.inner.borrow_mut();
            if i.pump_scheduled {
                return;
            }
            i.pump_scheduled = true;
        }
        let pool = self.clone();
        (self.post)(Box::new(move || {
            pool.inner.borrow_mut().pump_scheduled = false;
            pool.pump();
        }));
    }
}
