//! The host's part of the notebook's index cache (docs/TAURI.md "The cold start",
//! docs/PERFORMANCE.md "Cold start: the index cache").
//!
//! `brulion-app-shell` reads `<notebook>/.brulion/state/index-cache.bin` when it opens a
//! notebook and decides when the file is due, but owns no timer and starts no thread. Here are
//! both: the `brulion-index-cache-keeper` thread asks the shell for its next step (a save a few
//! seconds after an open that parsed notes; at the latest ten minutes after the first change not
//! saved yet), and the encoding and the atomic write of the file run on a
//! `brulion-index-cache` thread of their own — so no IPC command ever waits for a write. The
//! cache is also written when the app goes to the background (Android: the activity pauses;
//! desktop: the window hides to the tray) and when it ends ([`on_exit`] waits for the write).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use brulion_app_shell::{IndexCacheConfig, IndexCacheStep, WorkerJob, WorkerPool};
use tauri::{AppHandle, Manager, Runtime};

use crate::backend::AppBackend;

/// Set (to anything) to open notebooks without the index cache: nothing is read from it and
/// nothing written (measurements, a suspected cache problem). `brulion-cli` knows it too.
pub const DISABLE_ENV: &str = "BRULION_NO_INDEX_CACHE";

/// How often the keeper looks in while nothing is scheduled (a change of a note schedules a
/// save inside the shell at once; this only finds out about it).
const IDLE_POLL: Duration = Duration::from_secs(30);

/// How many cache files are being encoded or written right now ([`wait_for_writes`]).
static WRITING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn writing() -> std::sync::MutexGuard<'static, usize> {
    WRITING.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// One write under way; dropped when it ends, however it ends.
struct WriteInProgress;

impl WriteInProgress {
    fn begin() -> Self {
        *writing() += 1;
        Self
    }
}

impl Drop for WriteInProgress {
    fn drop(&mut self) {
        let mut count = writing();
        *count = count.saturating_sub(1);
        WRITING.1.notify_all();
    }
}

/// Runs a job of the cache keeper (encoding a snapshot, writing the file) on a thread of its
/// own; on this thread when none can be started, so the job is never lost.
fn run_on_writer_thread(job: WorkerJob) {
    let slot = Arc::new(Mutex::new(Some((job, WriteInProgress::begin()))));
    let for_thread = Arc::clone(&slot);
    let run = |slot: &Mutex<Option<(WorkerJob, WriteInProgress)>>| {
        let taken = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((job, _in_progress)) = taken {
            job();
        }
    };
    let spawned = std::thread::Builder::new()
        .name("brulion-index-cache".to_owned())
        .spawn(move || run(&for_thread));
    if let Err(e) = spawned {
        log::warn!("cannot start the index cache thread ({e}); writing on this one");
        run(&slot);
    }
}

/// The shell's index cache settings for this app: on, written by a thread of its own — or `None`
/// when [`DISABLE_ENV`] is set.
pub fn shell_config() -> Option<IndexCacheConfig> {
    if std::env::var_os(DISABLE_ENV).is_some() {
        return None;
    }
    Some(IndexCacheConfig {
        workers: WorkerPool::new(1, run_on_writer_thread),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        ..IndexCacheConfig::default()
    })
}

/// Waits until every cache file being written is on disk (the app ends, a test looks at it).
pub fn wait_for_writes() {
    let mut count = writing();
    while *count > 0 {
        count = WRITING.1.wait(count).unwrap_or_else(|e| e.into_inner());
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{:.1} MB", bytes as f64 / f64::from(1_u32 << 20))
    } else {
        format!("{:.0} kB", bytes as f64 / 1024.0)
    }
}

/// Whether this start has logged a save yet ([`report`]).
static FIRST_SAVE_LOGGED: AtomicBool = AtomicBool::new(false);
/// Whether this start has warned of a failed save yet.
static FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);

/// The log lines of what a step did (a save, or why one failed). The first save of a start is
/// one of the startup lines (stderr too): it tells whether the next start will find a cache.
fn report(step: &IndexCacheStep) {
    if let Some(bytes) = step.saved_bytes {
        let line = format!(
            "index cache saved: {} in {} ms",
            format_bytes(bytes),
            step.saved_ms.unwrap_or(0)
        );
        if FIRST_SAVE_LOGGED.swap(true, Ordering::AcqRel) {
            log::info!("{line}");
        } else {
            crate::startup::emit(&format!("startup: {line}"));
        }
    }
    if let Some(error) = &step.failed {
        // Once per start as a warning: a folder that cannot be written fails every time.
        if FAILURE_LOGGED.swap(true, Ordering::AcqRel) {
            log::debug!("index cache not saved: {error}");
        } else {
            log::warn!("index cache not saved: {error}");
        }
    }
}

/// Starts the thread that keeps the open notebook's cache file up to date. It holds the backend
/// only for the shell's short steps (a slice of the snapshot, a few milliseconds); the encoding
/// and the write happen on the writer thread.
pub fn spawn_keeper<R: Runtime>(app: AppHandle<R>) {
    let spawned = std::thread::Builder::new()
        .name("brulion-index-cache-keeper".to_owned())
        .spawn(move || {
            loop {
                let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
                    return;
                };
                let step = state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .index_cache_step();
                report(&step);
                let wait = step.next_ms.map_or(IDLE_POLL, |ms| {
                    Duration::from_millis(ms.max(1)).min(IDLE_POLL)
                });
                std::thread::sleep(wait);
            }
        });
    if let Err(e) = spawned {
        log::warn!("cannot start the index cache keeper: {e}");
    }
}

/// Writes what the cache has not saved yet, now: the app goes to the background. Only the
/// snapshot of the index is taken here; the file follows on the writer thread.
pub fn save_now<R: Runtime>(app: &AppHandle<R>) {
    let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
        return;
    };
    let step = state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .save_index_cache();
    report(&step);
}

/// The app ends: the cache is written and the write is waited for.
pub fn on_exit<R: Runtime>(app: &AppHandle<R>) {
    save_now(app);
    wait_for_writes();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_runs_on_the_writer_thread_and_is_waited_for() {
        let (tx, rx) = std::sync::mpsc::channel();
        run_on_writer_thread(Box::new(move || {
            std::thread::sleep(Duration::from_millis(30));
            let name = std::thread::current().name().map(str::to_owned);
            tx.send(name).expect("send");
        }));
        wait_for_writes();
        // Sent before `wait_for_writes` returned: nothing to wait for here.
        let name = rx
            .try_recv()
            .expect("the job finished before the wait ended");
        assert_eq!(name.as_deref(), Some("brulion-index-cache"));
    }

    /// A notebook above the cache's size limit (200 notes), with Polish text.
    fn write_notebook(root: &std::path::Path, notes: usize) {
        std::fs::create_dir_all(root).expect("notebook folder");
        for i in 0..notes {
            std::fs::write(
                root.join(format!("Notatka {i} zażółć.md")),
                format!(
                    "# Notatka {i}\n- TODO Zadanie {i}: gęślą jaźń #pilne\n- Odwołanie do [[Notatka {} zażółć]] ąćęłńóśźż\n",
                    (i + 1) % notes
                ),
            )
            .expect("note");
        }
    }

    #[test]
    fn the_app_writes_the_cache_off_the_backend_and_the_next_start_parses_nothing() {
        const NOTES: usize = 230;
        let tmp = tempfile::tempdir().expect("tempdir");
        let vault = tmp.path().join("Notatnik zażółć");
        write_notebook(&vault, NOTES);
        let state = tmp.path().join("shell-state.json");
        let docs = tmp.path().join("docs");
        let open =
            || AppBackend::with_paths(Some(state.clone()), Some(vault.clone()), Some(docs.clone()));
        let cache = vault.join(crate::paths::INDEX_CACHE_REL);

        // The first start parses every note and writes no cache while it opens.
        let mut backend = open();
        let cold = backend.index_load_stats().expect("notebook open").clone();
        assert_eq!((cold.parsed, cold.from_cache), (NOTES, 0), "{cold:?}");
        assert_eq!(cold.cache, "absent");
        assert!(!cache.exists());
        while backend.warm_search_index(1_000) {}

        // The app goes to the background: the backend only hands the snapshot to the writer
        // thread; the file is that thread's work.
        let step = backend.save_index_cache();
        assert_eq!(
            step.saved_bytes, None,
            "written by the thread, not in the call"
        );
        assert_eq!(step.failed, None);
        wait_for_writes();
        let size = std::fs::metadata(&cache).expect("the cache file").len();
        assert!(size > 0);
        let done = backend.index_cache_step();
        assert_eq!(done.saved_bytes, Some(size));
        assert_eq!(done.next_ms, None, "nothing left to save");
        // No temp file is left beside it.
        let left: Vec<String> = std::fs::read_dir(cache.parent().expect("state dir"))
            .expect("state dir")
            .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
            .filter(|name| name.starts_with(crate::paths::TEMP_PREFIX))
            .collect();
        assert_eq!(left, Vec::<String>::new());
        drop(backend);

        // The next start takes every note and the full-text index from the cache.
        let mut backend = open();
        let warm = backend.index_load_stats().expect("notebook open").clone();
        assert_eq!((warm.parsed, warm.from_cache), (0, NOTES), "{warm:?}");
        assert_eq!(warm.cache, "used");
        assert!(warm.search_from_cache);
        assert!(!backend.warm_search_index(1_000), "no document to build");
        let summary = backend.index_load_summary().expect("summary");
        assert!(
            summary.starts_with("230 notes, 230 from the index cache, 0 parsed (cache used;"),
            "{summary}"
        );

        // A note changed by another program while the app was closed is the only one parsed.
        drop(backend);
        std::fs::write(
            vault.join("Notatka 7 zażółć.md"),
            "# Notatka 7\n- Zmieniona poza aplikacją: źdźbło\n",
        )
        .expect("note");
        let backend = open();
        let changed = backend.index_load_stats().expect("notebook open").clone();
        assert_eq!(
            (changed.parsed, changed.from_cache),
            (1, NOTES - 1),
            "{changed:?}"
        );
    }

    #[test]
    fn sizes_read_well_in_the_log() {
        assert_eq!(format_bytes(512), "0 kB");
        assert_eq!(format_bytes(300 * 1024), "300 kB");
        assert_eq!(format_bytes(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
    }
}
