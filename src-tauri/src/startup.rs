//! Startup synchronization gate for Tauri commands that depend on `.setup(...)`-managed state.
//!
//! In Tauri v2, windows declared in `tauri.conf.json` can start loading the WebView and invoking
//! IPC commands (especially `app.bootstrap` on Android) concurrently while `.setup(...)` is still
//! opening and indexing the active notebook before calling `app.manage(Mutex<AppBackend>)`.
//!
//! [`StartupGate`] is registered on `tauri::Builder` before `.setup(...)`. Early commands await
//! [`wait_ready`] until `.setup(...)` finishes managing every runtime state (or fails/exits).

#![forbid(unsafe_code)]

use std::future::poll_fn;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use tauri::{AppHandle, Manager, Runtime};

const PHASE_PENDING: u8 = 0;
const PHASE_READY: u8 = 1;
const PHASE_FAILED: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
enum GateState {
    Pending,
    Ready,
    Failed(String),
}

struct GateInner {
    state: GateState,
    wakers: Vec<Waker>,
}

/// Async barrier coordinating `.setup(...)` state registration with incoming Tauri IPC commands.
#[derive(Clone)]
pub struct StartupGate {
    phase: Arc<AtomicU8>,
    inner: Arc<Mutex<GateInner>>,
}

impl Default for StartupGate {
    fn default() -> Self {
        Self::new()
    }
}

impl StartupGate {
    /// Creates a new gate in the pending state.
    pub fn new() -> Self {
        Self {
            phase: Arc::new(AtomicU8::new(PHASE_PENDING)),
            inner: Arc::new(Mutex::new(GateInner {
                state: GateState::Pending,
                wakers: Vec::new(),
            })),
        }
    }

    /// Creates a RAII guard for `.setup(...)`.
    ///
    /// Call [`StartupGuard::mark_ready`] once all `app.manage(...)` registrations have completed.
    /// If the guard is dropped before `mark_ready`, all waiters wake with a startup failure error.
    pub fn begin_setup(&self) -> StartupGuard {
        StartupGuard {
            gate: self.clone(),
            completed: false,
        }
    }

    /// Marks startup ready and wakes every waiting command.
    pub fn mark_ready(&self) {
        let wakers = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(inner.state, GateState::Pending) {
                return;
            }
            inner.state = GateState::Ready;
            self.phase.store(PHASE_READY, Ordering::Release);
            std::mem::take(&mut inner.wakers)
        };
        for waker in wakers {
            waker.wake();
        }
    }

    /// Marks startup failed and wakes every waiting command with `reason`.
    pub fn mark_failed(&self, reason: impl Into<String>) {
        let reason = reason.into();
        let wakers = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(inner.state, GateState::Pending) {
                return;
            }
            inner.state = GateState::Failed(reason);
            self.phase.store(PHASE_FAILED, Ordering::Release);
            std::mem::take(&mut inner.wakers)
        };
        for waker in wakers {
            waker.wake();
        }
    }

    /// Waits until `.setup(...)` finishes managing state.
    ///
    /// Once ready, this performs a single atomic load without locking.
    pub async fn wait_ready(&self) -> Result<(), String> {
        if self.phase.load(Ordering::Acquire) == PHASE_READY {
            return Ok(());
        }
        poll_fn(|cx| {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            match &inner.state {
                GateState::Ready => Poll::Ready(Ok(())),
                GateState::Failed(msg) => Poll::Ready(Err(msg.clone())),
                GateState::Pending => {
                    if !inner.wakers.iter().any(|w| w.will_wake(cx.waker())) {
                        inner.wakers.push(cx.waker().clone());
                    }
                    Poll::Pending
                }
            }
        })
        .await
    }
}

/// RAII guard ensuring [`StartupGate`] never stays pending if `.setup(...)` exits early or panics.
pub struct StartupGuard {
    gate: StartupGate,
    completed: bool,
}

impl StartupGuard {
    /// Marks backend initialization as complete and disarms the failure-on-drop fallback.
    pub fn mark_ready(mut self) {
        self.completed = true;
        self.gate.mark_ready();
    }
}

impl Drop for StartupGuard {
    fn drop(&mut self) {
        if !self.completed {
            self.gate.mark_failed(
                "Application startup did not finish initializing backend state".to_owned(),
            );
        }
    }
}

/// Awaits [`StartupGate`] when managed on `app`.
///
/// If no gate is managed (for example in isolated unit tests), returns `Ok(())` immediately.
pub async fn wait_ready<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let gate = app.try_state::<StartupGate>().map(|s| s.inner().clone());
    if let Some(gate) = gate {
        gate.wait_ready().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn waiter_blocks_until_setup_guard_marks_ready() {
        let gate = StartupGate::new();
        let guard = gate.begin_setup();
        let finished = Arc::new(AtomicBool::new(false));

        let gate_for_waiter = gate.clone();
        let finished_for_waiter = Arc::clone(&finished);
        let handle = tauri::async_runtime::spawn(async move {
            let res = gate_for_waiter.wait_ready().await;
            finished_for_waiter.store(true, Ordering::Release);
            res
        });

        // Give the spawned task time to park on the pending gate.
        std::thread::sleep(Duration::from_millis(25));
        assert!(
            !finished.load(Ordering::Acquire),
            "waiter should remain parked until setup finishes managing backend state"
        );

        guard.mark_ready();

        let res = tauri::async_runtime::block_on(handle).expect("waiter task should not panic");
        assert_eq!(res, Ok(()));
        assert!(finished.load(Ordering::Acquire));

        // Fast path after ready completes immediately.
        let fast = tauri::async_runtime::block_on(gate.wait_ready());
        assert_eq!(fast, Ok(()));
    }

    #[test]
    fn dropping_guard_without_mark_ready_unblocks_waiters_with_error() {
        let gate = StartupGate::new();
        let guard = gate.begin_setup();

        let gate_for_waiter = gate.clone();
        let handle = tauri::async_runtime::spawn(async move { gate_for_waiter.wait_ready().await });

        std::thread::sleep(Duration::from_millis(20));
        drop(guard);

        let res = tauri::async_runtime::block_on(handle).expect("waiter task should not panic");
        assert!(
            res.is_err(),
            "dropping setup guard early must wake waiters with an error instead of deadlocking"
        );
    }
}
