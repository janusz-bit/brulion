//! Work the host runs (`taskrunner_p.h`'s `TaskRunner`, architecture principle 8: core starts no
//! threads): a [`Task`] is one long piece of work that can stop between steps. The host calls
//! [`Task::step`] where it likes — in a loop on a thread of its own pool ([`run_to_end`], the C++'s
//! pool job: steps of [`POOL_STEP_MS`]), or one slice per turn of its event loop
//! ([`INLINE_SLICE_MS`]: the browser has no threads) — and takes the result when `step` says
//! it is done. A task holds no reference to its owner, so the host may move it to a thread.

use std::time::Instant;

/// The budget of one step on a pool's thread, as the C++ runner gives it.
pub const POOL_STEP_MS: u32 = 100;
/// The budget of one slice on the owner's thread, as the C++ runner gives it.
pub const INLINE_SLICE_MS: u32 = 8;

/// Work that can stop between steps.
pub trait Task: Send {
    /// Work for about `budget_ms` (a single file may take longer). `true` when finished.
    fn step(&mut self, budget_ms: u32) -> bool;
}

/// Steps `task` ([`POOL_STEP_MS`] at a time) until it is finished: what a pool's thread runs.
pub fn run_to_end<T: Task + ?Sized>(task: &mut T) {
    while !task.step(POOL_STEP_MS) {}
}

/// A stopwatch for a step's budget.
#[derive(Debug)]
pub(crate) struct Clock(Instant);

impl Clock {
    pub(crate) fn start() -> Self {
        Clock(Instant::now())
    }

    /// Whole milliseconds since it started.
    pub(crate) fn elapsed_ms(&self) -> u128 {
        self.0.elapsed().as_millis()
    }

    /// The budget is used up.
    pub(crate) fn over(&self, budget_ms: u32) -> bool {
        self.elapsed_ms() >= u128::from(budget_ms)
    }
}
