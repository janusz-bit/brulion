//! The full-text index's background upkeep on the host's threads (the C++'s
//! `VaultIndex::setSearchWorker(pool.start)`): the index hands out one job at a time
//! (`take_search_job`), a pool thread tokenises it (`SearchJob::run`), the owner applies it
//! (`apply_search_job`) — the pump keeps that going. Without threads the host calls
//! `VaultIndex::search_step` itself.

use std::sync::{Arc, Mutex};

use brulion_index::VaultIndex;
use brulion_index::vaultindex::SearchJob;

use crate::pool::{Waker, WorkerPool};

/// Runs the index's search jobs on a pool (see the module's comment).
pub struct SearchPump {
    pool: WorkerPool,
    finished: Arc<Mutex<Vec<SearchJob>>>,
    waker: Option<Waker>,
    running: usize,
}

impl std::fmt::Debug for SearchPump {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchPump")
            .field("running", &self.running)
            .finish_non_exhaustive()
    }
}

impl SearchPump {
    /// `waker`: told on a pool thread when a job finished (the host then calls [`Self::pump`]).
    pub fn new(pool: WorkerPool, waker: Option<Waker>) -> Self {
        Self {
            pool,
            finished: Arc::new(Mutex::new(Vec::new())),
            waker,
            running: 0,
        }
    }

    /// Jobs out on the pool.
    pub fn running(&self) -> usize {
        self.running
    }

    /// Applies the jobs that finished and starts the next one (the owner's thread). A no-op for a
    /// pool without threads: the index's own `search_step` does the work there.
    pub fn pump(&mut self, index: &mut VaultIndex) {
        let done = std::mem::take(&mut *self.finished.lock().unwrap_or_else(|e| e.into_inner()));
        for job in done {
            index.apply_search_job(job);
            self.running = self.running.saturating_sub(1);
        }
        if self.pool.is_inline() {
            return;
        }
        index.set_search_worker(true);
        if self.running > 0 {
            return;
        }
        let Some(mut job) = index.take_search_job(&mut || false) else {
            return;
        };
        self.running += 1;
        let finished = self.finished.clone();
        let waker = self.waker.clone();
        self.pool.run(Box::new(move || {
            job.run();
            finished.lock().unwrap_or_else(|e| e.into_inner()).push(job);
            if let Some(waker) = waker {
                waker();
            }
        }));
    }
}
