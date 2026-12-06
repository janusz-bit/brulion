//! The threads the loader, the replace scan and the cache keeper may use (`indexloader.h`'s
//! `WorkerPool`). The core never starts threads itself (R7): the host passes a pool; the
//! default — no threads — does all the work on the calling thread, a slice at a time
//! (WebAssembly).

use std::sync::Arc;

/// A job for a pool thread.
pub type Job = Box<dyn FnOnce() + Send>;

/// Told, on any thread, that something is ready for the owner (the C++'s queued `resultsReady()`
/// signal): the host then calls the owner's `step()` on the owner's thread.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Threads the host lends: `start` runs a job on one of them.
#[derive(Clone, Default)]
pub struct WorkerPool {
    /// Parse workers (the pool needs one thread more: the full-text index builder). 0 = inline.
    pub threads: usize,
    /// Run a job on a pool thread.
    pub start: Option<Arc<dyn Fn(Job) + Send + Sync>>,
}

impl std::fmt::Debug for WorkerPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerPool")
            .field("threads", &self.threads)
            .field("start", &self.start.as_ref().map(|_| "<fn>"))
            .finish()
    }
}

impl WorkerPool {
    /// A pool of `threads` workers started by `start`.
    pub fn new(threads: usize, start: impl Fn(Job) + Send + Sync + 'static) -> Self {
        Self {
            threads,
            start: Some(Arc::new(start)),
        }
    }

    /// No threads: everything on the calling thread.
    pub fn is_inline(&self) -> bool {
        self.threads == 0 || self.start.is_none()
    }

    /// Runs `job` on a pool thread (on the calling thread for an inline pool).
    pub fn run(&self, job: Job) {
        match &self.start {
            Some(start) if self.threads > 0 => start(job),
            _ => job(),
        }
    }
}
