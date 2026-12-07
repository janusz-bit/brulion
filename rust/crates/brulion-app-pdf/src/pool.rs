//! PDF render priorities and idle reader pool (`src/app/pdf/pdfrenderpool.{h,cpp}`).
//!
//! No OS thread pool or `QTimer` lives inside this crate (docs/RUST.md R7):
//! * [`RenderPriority`] orders jobs submitted to the host's worker pool (at most
//!   [`MAX_RENDER_THREADS`] = 2 threads on native platforms; inline on single-threaded hosts).
//! * [`PdfReaderPool`] leases open [`PdfReader`] instances behind RAII [`ReaderLease`] guards,
//!   reuses idle readers by `(file, version, password)`, caps idle readers at
//!   [`PdfReaderPool::MAX_IDLE_PER_FILE`] per file and [`PdfReaderPool::MAX_IDLE`] total, tracks
//!   in-memory passwords with reference-counted holds, supports suspending idle readers during
//!   sync runs, and exposes timer/event state ([`PdfReaderPool::closer_timer_active`],
//!   [`PdfReaderPool::close_expired`], [`PdfReaderPool::take_events`]).

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use crate::backend::{MonotonicClock, PdfBackend, PdfCapabilities, PdfInfo, PdfReader};

/// Maximum worker threads the host render pool should run (mirrors `PdfRenderPool::MaxThreads`).
pub const MAX_RENDER_THREADS: usize = 2;

/// Priority of a background PDF task (higher value runs first; mirrors `PdfRenderPool::Priority`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i32)]
pub enum RenderPriority {
    Search = 1,
    Sizes = 2,
    Outline = 3,
    Thumbnail = 4,
    Links = 5,
    Detail = 8,
    Selection = 9,
    Page = 10,
}

/// Events emitted by [`PdfReaderPool`] (replaces the `pageFailed` Qt signal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReaderPoolEvent {
    /// A page failed to render on a worker thread.
    PageFailed {
        file: String,
        version: String,
        page: i32,
    },
}

struct IdleEntry {
    file: String,
    version: String,
    password: String,
    reader: Box<dyn PdfReader + Send>,
    since_ms: i64,
}

struct HeldPassword {
    password: String,
    holders: usize,
}

#[derive(Default)]
struct PoolState {
    idle: VecDeque<IdleEntry>,
    opened: usize,
    passwords: HashMap<String, HeldPassword>,
    closer_active: bool,
    events: Vec<ReaderPoolEvent>,
}

struct ReaderPoolInner {
    backend: Arc<dyn PdfBackend>,
    clock: Arc<dyn MonotonicClock>,
    suspended: AtomicI32,
    state: Mutex<PoolState>,
}

impl ReaderPoolInner {
    fn lock_state(&self) -> std::sync::MutexGuard<'_, PoolState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn give_back(
        &self,
        file: String,
        version: String,
        password: String,
        reader: Box<dyn PdfReader + Send>,
    ) {
        if reader.lost() {
            return;
        }
        let mut closed: Vec<Box<dyn PdfReader + Send>> = Vec::new();
        {
            let mut state = self.lock_state();
            if self.suspended.load(Ordering::Acquire) > 0 {
                return;
            }
            if !password.is_empty()
                && state.passwords.get(&file).map(|h| h.password.as_str())
                    != Some(password.as_str())
            {
                return;
            }
            // Drop any idle reader of an older version of the same file.
            let mut kept = VecDeque::with_capacity(state.idle.len() + 1);
            while let Some(entry) = state.idle.pop_front() {
                if entry.file == file && entry.version != version {
                    closed.push(entry.reader);
                } else {
                    kept.push_back(entry);
                }
            }
            kept.push_front(IdleEntry {
                file: file.clone(),
                version,
                password,
                reader,
                since_ms: self.clock.now_ms(),
            });
            let mut per_file = 0usize;
            let mut all = 0usize;
            while let Some(entry) = kept.pop_front() {
                let over_file = if entry.file == file {
                    per_file += 1;
                    per_file > PdfReaderPool::MAX_IDLE_PER_FILE
                } else {
                    false
                };
                if over_file || all + 1 > PdfReaderPool::MAX_IDLE {
                    closed.push(entry.reader);
                } else {
                    all += 1;
                    state.idle.push_back(entry);
                }
            }
            state.closer_active = !state.idle.is_empty();
        }
        drop(closed);
    }
}

/// Shared pool of idle [`PdfReader`] instances (`brulion::pdfview::PdfReaderPool`).
///
/// Cheaply cloneable (`Arc`-backed) and `Send + Sync` so worker threads can acquire leases while
/// the UI thread manages passwords, sync suspension, expiry ticks, and failure events.
#[derive(Clone)]
pub struct PdfReaderPool {
    inner: Arc<ReaderPoolInner>,
}

impl fmt::Debug for PdfReaderPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfReaderPool")
            .field("idle_count", &self.idle_count())
            .field("opened_count", &self.opened_count())
            .field("idle_suspended", &self.idle_suspended())
            .field("closer_timer_active", &self.closer_timer_active())
            .finish()
    }
}

impl PdfReaderPool {
    pub const MAX_IDLE_PER_FILE: usize = 2;
    pub const MAX_IDLE: usize = 4;
    pub const IDLE_CLOSE_MS: i64 = 10_000;
    pub const CLOSER_INTERVAL_MS: i64 = Self::IDLE_CLOSE_MS / 4;

    pub fn new(backend: Arc<dyn PdfBackend>, clock: Arc<dyn MonotonicClock>) -> Self {
        Self {
            inner: Arc::new(ReaderPoolInner {
                backend,
                clock,
                suspended: AtomicI32::new(0),
                state: Mutex::new(PoolState::default()),
            }),
        }
    }

    pub fn capabilities(&self) -> PdfCapabilities {
        self.inner.backend.capabilities()
    }

    /// Current monotonic timestamp in milliseconds from the pool's host clock.
    pub fn now_ms(&self) -> i64 {
        self.inner.clock.now_ms()
    }

    /// Acquires a reader of `file` at `version` with `password` (empty string for none).
    ///
    /// Reuses an idle reader matching `(file, version, password)` if available; otherwise opens a
    /// new reader through the backend. Returns `(lease, info)` on success or `Err(info)` on failure.
    pub fn acquire(
        &self,
        file: &str,
        version: &str,
        password: &str,
    ) -> Result<(ReaderLease, PdfInfo), PdfInfo> {
        let reused = {
            let mut state = self.inner.lock_state();
            let pos = state.idle.iter().position(|idle| {
                idle.file == file && idle.version == version && idle.password == password
            });
            pos.and_then(|idx| state.idle.remove(idx))
                .map(|entry| entry.reader)
        };

        let (reader, info) = if let Some(mut reader) = reused {
            reader.attach_to_current_thread();
            let info = PdfInfo {
                pages: reader.page_count(),
                page_points: vec![reader.page_size(1)],
                error: String::new(),
                locked: false,
            };
            (reader, info)
        } else {
            let (mut reader, info) = self.inner.backend.open(file, password)?;
            {
                let mut state = self.inner.lock_state();
                state.opened += 1;
            }
            reader.attach_to_current_thread();
            (reader, info)
        };

        let lease = ReaderLease {
            pool: Arc::clone(&self.inner),
            file: file.to_owned(),
            version: version.to_owned(),
            password: password.to_owned(),
            reader: Some(reader),
        };
        Ok((lease, info))
    }

    /// Reference-counted hold on `password` for `file` in memory only (never persisted).
    pub fn hold_password(&self, file: &str, password: &str) {
        if file.is_empty() || password.is_empty() {
            return;
        }
        let mut state = self.inner.lock_state();
        let held = state
            .passwords
            .entry(file.to_owned())
            .or_insert_with(|| HeldPassword {
                password: String::new(),
                holders: 0,
            });
        held.password = password.to_owned();
        held.holders += 1;
    }

    /// Releases one hold on `file`'s password; the last release forgets it and closes all idle
    /// readers of `file` that were opened with a password.
    pub fn release_password(&self, file: &str) {
        let mut closed: Vec<Box<dyn PdfReader + Send>> = Vec::new();
        {
            let mut state = self.inner.lock_state();
            let remove = match state.passwords.get_mut(file) {
                Some(held) => {
                    held.holders = held.holders.saturating_sub(1);
                    held.holders == 0
                }
                None => return,
            };
            if !remove {
                return;
            }
            state.passwords.remove(file);
            let mut kept = VecDeque::with_capacity(state.idle.len());
            while let Some(entry) = state.idle.pop_front() {
                if entry.file == file && !entry.password.is_empty() {
                    closed.push(entry.reader);
                } else {
                    kept.push_back(entry);
                }
            }
            state.idle = kept;
            if state.idle.is_empty() {
                state.closer_active = false;
            }
        }
        drop(closed);
    }

    /// Currently held in-memory password for `file`, or empty string when none is held.
    pub fn password(&self, file: &str) -> String {
        let state = self.inner.lock_state();
        state
            .passwords
            .get(file)
            .map(|h| h.password.clone())
            .unwrap_or_default()
    }

    /// Closes every idle reader of `file` (called when a file changes on disk or is removed).
    pub fn forget(&self, file: &str) {
        let mut closed: Vec<Box<dyn PdfReader + Send>> = Vec::new();
        {
            let mut state = self.inner.lock_state();
            let mut kept = VecDeque::with_capacity(state.idle.len());
            while let Some(entry) = state.idle.pop_front() {
                if entry.file == file {
                    closed.push(entry.reader);
                } else {
                    kept.push_back(entry);
                }
            }
            state.idle = kept;
            if state.idle.is_empty() {
                state.closer_active = false;
            }
        }
        drop(closed);
    }

    /// Closes every idle reader immediately.
    pub fn close_idle(&self) {
        let mut closed: Vec<Box<dyn PdfReader + Send>> = Vec::new();
        {
            let mut state = self.inner.lock_state();
            while let Some(entry) = state.idle.pop_front() {
                closed.push(entry.reader);
            }
            state.closer_active = false;
        }
        drop(closed);
    }

    /// Closes idle readers that have been unused for at least [`Self::IDLE_CLOSE_MS`].
    ///
    /// Called by the host when its periodic closer timer ([`Self::CLOSER_INTERVAL_MS`]) fires.
    pub fn close_expired(&self) {
        let now = self.inner.clock.now_ms();
        let mut closed: Vec<Box<dyn PdfReader + Send>> = Vec::new();
        {
            let mut state = self.inner.lock_state();
            let mut kept = VecDeque::with_capacity(state.idle.len());
            while let Some(entry) = state.idle.pop_front() {
                if now.saturating_sub(entry.since_ms) >= Self::IDLE_CLOSE_MS {
                    closed.push(entry.reader);
                } else {
                    kept.push_back(entry);
                }
            }
            state.idle = kept;
            if state.idle.is_empty() {
                state.closer_active = false;
            }
        }
        drop(closed);
    }

    /// Suspends idle caching (reference-counted) and closes all currently idle readers.
    pub fn suspend_idle(&self) {
        self.inner.suspended.fetch_add(1, Ordering::AcqRel);
        self.close_idle();
    }

    /// Resumes idle caching (unpaired calls are ignored).
    pub fn resume_idle(&self) {
        let _ = self
            .inner
            .suspended
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
                (v > 0).then_some(v - 1)
            });
    }

    pub fn idle_suspended(&self) -> bool {
        self.inner.suspended.load(Ordering::Acquire) > 0
    }

    pub fn idle_count(&self) -> usize {
        self.inner.lock_state().idle.len()
    }

    pub fn opened_count(&self) -> usize {
        self.inner.lock_state().opened
    }

    /// Whether the host's periodic expiry timer should be running.
    pub fn closer_timer_active(&self) -> bool {
        self.inner.lock_state().closer_active
    }

    /// Records that `page` (1-based) of `file` at `version` failed to draw.
    pub fn report_failure(&self, file: &str, version: &str, page: i32) {
        let mut state = self.inner.lock_state();
        state.events.push(ReaderPoolEvent::PageFailed {
            file: file.to_owned(),
            version: version.to_owned(),
            page,
        });
    }

    /// Drains queued [`ReaderPoolEvent`]s (host forwards `PageFailed` to active [`crate::PdfViewModel`]s).
    pub fn take_events(&self) -> Vec<ReaderPoolEvent> {
        let mut state = self.inner.lock_state();
        std::mem::take(&mut state.events)
    }
}

/// Exclusive lease of an open [`PdfReader`]; returns the reader to its [`PdfReaderPool`] on drop.
pub struct ReaderLease {
    pool: Arc<ReaderPoolInner>,
    file: String,
    version: String,
    password: String,
    reader: Option<Box<dyn PdfReader + Send>>,
}

impl fmt::Debug for ReaderLease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReaderLease")
            .field("file", &self.file)
            .field("version", &self.version)
            .field("has_password", &!self.password.is_empty())
            .field("active", &self.reader.is_some())
            .finish()
    }
}

impl Deref for ReaderLease {
    type Target = dyn PdfReader + Send;

    fn deref(&self) -> &Self::Target {
        self.reader
            .as_deref()
            .expect("ReaderLease always holds a reader until Drop")
    }
}

impl DerefMut for ReaderLease {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.reader
            .as_deref_mut()
            .expect("ReaderLease always holds a reader until Drop")
    }
}

impl Drop for ReaderLease {
    fn drop(&mut self) {
        if let Some(mut reader) = self.reader.take() {
            reader.detach_from_thread();
            self.pool.give_back(
                std::mem::take(&mut self.file),
                std::mem::take(&mut self.version),
                std::mem::take(&mut self.password),
                reader,
            );
        }
    }
}
