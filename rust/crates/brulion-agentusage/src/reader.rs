//! `reader.h`: `UsageReader` — the usage history of agents' session logs
//! ([`crate::history`]) read off the calling thread, at most every [`UsageReader::REFRESH_MS`]
//! per log source: a source is a provider and its log folders, so two agents of one account
//! (Claude Code with two models) share one reading. [`UsageReader::refresh`] starts a reading
//! when the last reading started longer ago than that, `refresh(force)` at once unless one is on
//! its way.
//!
//! The thread is the host's (R7): `refresh` gives a [`ReadJob`], a plain function the host runs
//! on a thread of its own — one reading at a time, as the C++'s pool of one — and hands its
//! [`ReadOutcome`] back to [`UsageReader::finished`] on the thread that owns the reader. A
//! reader dropped cancels the readings on their way (the host waits for its thread itself); the
//! outcome of a cancelled one keeps the last history.
//!
//! ```text
//! let job = reader.refresh(&source, false)?;
//! let outcome = std::thread::spawn(move || job.run()).join()?;
//! reader.finished(outcome);
//! ```

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_host::Clock;
use jiff::tz::TimeZone;

use crate::history::{
    MAX_UNPACKED_BYTES, ReadOptions, ReadStats, Source, cache_file_for, read_history_with,
};
use crate::usage::History;

/// The event log's category of the C++ module (`lcApp`).
const LOG_TARGET: &str = "brulion.app";

#[derive(Debug, Default)]
struct Entry {
    history: History,
    requested_at_ms: Option<i64>,
    busy: bool,
    cancel: Option<Arc<AtomicBool>>,
}

/// One reading, to run on the host's thread.
#[derive(Debug)]
pub struct ReadJob {
    key: String,
    source: Source,
    cache_file: String,
    time_zone: TimeZone,
    now_ms: i64,
    cancel: Arc<AtomicBool>,
}

/// What a reading gave: for [`UsageReader::finished`].
#[derive(Debug, Clone, PartialEq)]
pub struct ReadOutcome {
    key: String,
    pub history: History,
    pub stats: ReadStats,
}

impl ReadJob {
    /// The source's key (what [`UsageReader::take_changed`] gives).
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Reads the logs (blocking).
    pub fn run(self) -> ReadOutcome {
        let mut options = ReadOptions::new(self.now_ms);
        options.cache_file = self.cache_file;
        options.time_zone = self.time_zone;
        options.cancel = Some(&*self.cancel);
        options.max_unpacked_bytes = MAX_UNPACKED_BYTES;
        let mut stats = ReadStats::default();
        let history = read_history_with(&self.source, &options, &mut stats);
        ReadOutcome {
            key: self.key,
            history,
            stats,
        }
    }
}

/// The usage histories of agents' sources, read at most every five minutes each.
pub struct UsageReader {
    cache_dir: String,
    clock: Arc<dyn Clock>,
    time_zone: TimeZone,
    entries: HashMap<String, Entry>,
    changed: Vec<String>,
}

impl std::fmt::Debug for UsageReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UsageReader")
            .field("cache_dir", &self.cache_dir)
            .finish_non_exhaustive()
    }
}

impl UsageReader {
    /// The shortest time between two readings of one source (but a forced refresh).
    pub const REFRESH_MS: i64 = 5 * 60 * 1000;

    /// `cache_dir`: the app's cache folder (the cache files go into its agent-usage/; "" none).
    /// The days' time zone is UTC until [`Self::set_time_zone`] (the C++'s default is the
    /// computer's, which the host knows).
    pub fn new(cache_dir: &str, clock: Arc<dyn Clock>) -> Self {
        Self {
            cache_dir: cache_dir.to_owned(),
            clock,
            time_zone: TimeZone::UTC,
            entries: HashMap::new(),
            changed: Vec::new(),
        }
    }

    /// The days' time zone (the computer's).
    pub fn set_time_zone(&mut self, zone: TimeZone) {
        self.time_zone = zone;
    }

    /// The last history of `source` (`read_at_ms` `None`: never read).
    pub fn history(&self, source: &Source) -> History {
        match self.entries.get(&source.key()) {
            Some(entry) => entry.history.clone(),
            None => History {
                provider: source.provider,
                ..History::default()
            },
        }
    }

    /// A reading of it is on its way.
    pub fn busy(&self, source: &Source) -> bool {
        self.entries.get(&source.key()).is_some_and(|e| e.busy)
    }

    /// When the last reading of it started (UTC ms; `None`: never).
    pub fn requested_at_ms(&self, source: &Source) -> Option<i64> {
        self.entries
            .get(&source.key())
            .and_then(|e| e.requested_at_ms)
    }

    /// The keys of the sources whose `history()` or `busy()` changed since the last call (the
    /// `changed` signal).
    pub fn take_changed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.changed)
    }

    /// Starts a reading when the last one is older than [`Self::REFRESH_MS`]; `force`: now
    /// (Refresh) unless one is on its way. `Some`: the job for the host's thread.
    pub fn refresh(&mut self, source: &Source, force: bool) -> Option<ReadJob> {
        if !source.valid() {
            return None;
        }
        let key = source.key();
        let at = self.clock.now_utc_ms();
        let entry = self.entries.entry(key.clone()).or_default();
        if entry.busy {
            return None;
        }
        if !force
            && entry
                .requested_at_ms
                .is_some_and(|last| at - last < Self::REFRESH_MS)
        {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        entry.requested_at_ms = Some(at);
        entry.busy = true;
        entry.cancel = Some(Arc::clone(&cancel));
        self.changed.push(key.clone());
        Some(ReadJob {
            key,
            source: source.clone(),
            cache_file: if self.cache_dir.is_empty() {
                String::new()
            } else {
                cache_file_for(&self.cache_dir, source)
            },
            time_zone: self.time_zone.clone(),
            now_ms: at,
            cancel,
        })
    }

    /// The reading of `outcome` ended (on the thread that owns the reader).
    pub fn finished(&mut self, outcome: ReadOutcome) {
        let ReadOutcome {
            key,
            history,
            stats,
        } = outcome;
        if !stats.cancelled {
            log::info!(
                target: LOG_TARGET,
                "{} usage read: {} files, {} changed, {} requests counted, {} repeats left out{}",
                history.provider.name(),
                history.files,
                stats.files_read,
                stats.events,
                stats.duplicates,
                if stats.cache_rebuilt {
                    " (cache rebuilt)"
                } else {
                    ""
                }
            );
        }
        let entry = self.entries.entry(key.clone()).or_default();
        entry.busy = false;
        entry.cancel = None;
        // (A cancelled reading keeps the last history.)
        if history.error != "cancelled" {
            entry.history = history;
        }
        self.changed.push(key);
    }

    /// Cancels every reading on its way (their outcomes keep the last histories).
    pub fn cancel_all(&self) {
        for entry in self.entries.values() {
            if let Some(cancel) = &entry.cancel {
                cancel.store(true, Ordering::Relaxed);
            }
        }
    }
}

impl Drop for UsageReader {
    fn drop(&mut self) {
        self.cancel_all();
    }
}
