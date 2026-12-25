//! Process allocator tuning, heap trimming, and `/proc/<pid>/smaps_rollup` diagnostics on Linux.
//!
//! glibc defaults to `8 * nproc` malloc arenas, which fragments resident memory across Rust,
//! Tokio, GTK, WebKitGTK, and GStreamer threads, and retains freed heap pages inside those
//! arenas instead of returning them to the OS.
//!
//! * [`prepare_linux_allocator_env`] sets `MALLOC_ARENA_MAX=2` when unset or empty (preserving
//!   any explicit user override so child processes `WebKitWebProcess`, `WebKitNetworkProcess`,
//!   and `WebKitGPUProcess` inherit it) and calls `mallopt(M_ARENA_MAX, 2)` on glibc.
//! * [`trim_heap`] calls `malloc_trim(0)` on glibc (`false` no-op elsewhere).
//! * [`schedule_trim`] coalesces and rate-limits background trims so trimming never blocks the
//!   GTK/Tauri main thread or spawns thread storms.
//! * [`parse_smaps_rollup`] and [`read_process_memory_kb`] inspect `Rss` and `Pss` (KiB) for
//!   diagnostic logging (`log::debug!`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Default glibc arena cap applied when `MALLOC_ARENA_MAX` is unset or empty.
pub const DEFAULT_MALLOC_ARENA_MAX: &str = "2";
/// Numeric value matching [`DEFAULT_MALLOC_ARENA_MAX`].
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const DEFAULT_MALLOC_ARENA_MAX_INT: std::ffi::c_int = 2;
/// Environment variable read by glibc (and inherited by WebKitGTK child processes).
pub const MALLOC_ARENA_MAX_VAR: &str = "MALLOC_ARENA_MAX";
/// `M_ARENA_MAX` from glibc `<malloc.h>`.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const M_ARENA_MAX_PARAM: std::ffi::c_int = -8;
/// Minimum interval between consecutive background heap trims.
pub const MIN_TRIM_COOLDOWN: Duration = Duration::from_secs(2);

#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code)]
unsafe extern "C" {
    fn mallopt(param: std::ffi::c_int, value: std::ffi::c_int) -> std::ffi::c_int;
    fn malloc_trim(pad: usize) -> std::ffi::c_int;
}

/// Returns the default `MALLOC_ARENA_MAX` value when `current` is unset or blank, or `None` to
/// preserve an explicit user override.
pub fn resolve_malloc_arena_max(current: Option<&str>) -> Option<&'static str> {
    match current {
        Some(value) if !value.trim().is_empty() => None,
        _ => Some(DEFAULT_MALLOC_ARENA_MAX),
    }
}

/// Configures the Linux glibc allocator at process startup before any threads, GTK, or WebKitGTK
/// spawn, so child processes (`WebKitWebProcess`, `WebKitNetworkProcess`, `WebKitGPUProcess`)
/// inherit `MALLOC_ARENA_MAX=2` unless the user already supplied a non-empty override.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn prepare_linux_allocator_env() {
    let current = std::env::var(MALLOC_ARENA_MAX_VAR).ok();
    let Some(default_max) = resolve_malloc_arena_max(current.as_deref()) else {
        return;
    };
    // SAFETY: called once at the start of `main()` before any worker threads or GTK start
    // (same precondition as `pin_c_numeric_locale()` in `main.rs`).
    unsafe {
        std::env::set_var(MALLOC_ARENA_MAX_VAR, default_max);
    }
    #[cfg(target_env = "gnu")]
    {
        // SAFETY: `mallopt(M_ARENA_MAX, 2)` is a plain glibc tunable call invoked single-threaded
        // before spawning worker threads so this process honours the cap immediately.
        let _ = unsafe { mallopt(M_ARENA_MAX_PARAM, DEFAULT_MALLOC_ARENA_MAX_INT) };
    }
}

/// Returns unused heap pages back to the OS via glibc `malloc_trim(0)`.
///
/// Returns `true` when glibc reports memory was released; returns `false` as a no-op on
/// non-glibc platforms.
#[allow(unsafe_code)]
pub fn trim_heap() -> bool {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: `malloc_trim(0)` is thread-safe in glibc and releases free top/heap pages.
        unsafe { malloc_trim(0) != 0 }
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    {
        false
    }
}

/// Process memory summary read from Linux `/proc/<pid>/smaps_rollup` (in KiB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessMemoryKb {
    pub rss_kb: u64,
    pub pss_kb: Option<u64>,
}

fn parse_rollup_kb_line(line: &str, prefix: &str) -> Option<u64> {
    let rest = line.strip_prefix(prefix)?.trim();
    let mut parts = rest.split_whitespace();
    let num = parts.next()?.parse::<u64>().ok()?;
    if let Some(unit) = parts.next()
        && !unit.eq_ignore_ascii_case("kB")
    {
        return None;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(num)
}

/// Parses `Rss:` and `Pss:` (in KiB) from Linux `/proc/<pid>/smaps_rollup` contents.
///
/// Returns `None` when `Rss:` is missing or malformed. If `Pss:` is absent or malformed while
/// `Rss:` is valid, `pss_kb` is `None`.
pub fn parse_smaps_rollup(content: &str) -> Option<ProcessMemoryKb> {
    let mut rss_kb = None;
    let mut pss_kb = None;
    for line in content.lines() {
        if rss_kb.is_none()
            && let Some(val) = parse_rollup_kb_line(line, "Rss:")
        {
            rss_kb = Some(val);
        } else if pss_kb.is_none()
            && let Some(val) = parse_rollup_kb_line(line, "Pss:")
        {
            pss_kb = Some(val);
        }
        if rss_kb.is_some() && pss_kb.is_some() {
            break;
        }
    }
    rss_kb.map(|rss_kb| ProcessMemoryKb { rss_kb, pss_kb })
}

/// Reads `Rss` and `Pss` (KiB) from `/proc/<pid>/smaps_rollup` on Linux.
pub fn read_process_memory_kb(pid: u32) -> Option<ProcessMemoryKb> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
        parse_smaps_rollup(&text)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

/// Reads `Rss` and `Pss` (KiB) for the current process on Linux.
pub fn read_self_memory_kb() -> Option<ProcessMemoryKb> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/self/smaps_rollup").ok()?;
        parse_smaps_rollup(&text)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Coalescing and cooldown state machine for background heap trimming.
#[derive(Debug)]
pub struct TrimScheduler {
    in_flight: AtomicBool,
    last_completed: Mutex<Option<Instant>>,
}

impl Default for TrimScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl TrimScheduler {
    pub const fn new() -> Self {
        Self {
            in_flight: AtomicBool::new(false),
            last_completed: Mutex::new(None),
        }
    }

    /// Attempts to reserve a trim slot at `now`, rejecting calls while another trim is running
    /// or before `cooldown` has elapsed since the previous trim completed.
    pub fn try_begin_at(&self, now: Instant, cooldown: Duration) -> Option<TrimGuard<'_>> {
        if self
            .in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return None;
        }
        let too_soon = self
            .last_completed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|prev| now.saturating_duration_since(prev) < cooldown);
        if too_soon {
            self.in_flight.store(false, Ordering::Release);
            return None;
        }
        Some(TrimGuard {
            scheduler: self,
            completed_at: None,
        })
    }
}

/// RAII guard that releases [`TrimScheduler`]'s in-flight flag on drop (even on panic).
#[derive(Debug)]
pub struct TrimGuard<'a> {
    scheduler: &'a TrimScheduler,
    completed_at: Option<Instant>,
}

impl TrimGuard<'_> {
    /// Marks the trim as finished at `now` so the cooldown window starts from `now`.
    pub fn mark_completed_at(&mut self, now: Instant) {
        self.completed_at = Some(now);
    }
}

impl Drop for TrimGuard<'_> {
    fn drop(&mut self) {
        if let Some(at) = self.completed_at {
            *self
                .scheduler
                .last_completed
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(at);
        }
        self.scheduler.in_flight.store(false, Ordering::Release);
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
static TRIM_SCHEDULER: TrimScheduler = TrimScheduler::new();

/// Schedules a coalesced, rate-limited background `malloc_trim(0)` on Linux glibc.
///
/// Safe to call from the GTK/Tauri main thread or RPC handlers: it never blocks waiting for the
/// trim and drops overlapping requests while a trim is in flight or within [`MIN_TRIM_COOLDOWN`].
pub fn schedule_trim(reason: &'static str) {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        let Some(mut guard) = TRIM_SCHEDULER.try_begin_at(Instant::now(), MIN_TRIM_COOLDOWN) else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("brulion-mem-trim".to_owned())
            .spawn(move || {
                let before = read_self_memory_kb();
                let released = trim_heap();
                let after = read_self_memory_kb();
                guard.mark_completed_at(Instant::now());
                log::debug!(
                    "memory trim ({reason}): released={released}, before={before:?}, after={after:?}"
                );
            });
        if let Err(err) = spawned {
            log::debug!("memory trim ({reason}) skipped: cannot spawn thread: {err}");
        }
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    {
        let _ = reason;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_malloc_arena_max_sets_default_only_when_unset_or_blank() {
        assert_eq!(resolve_malloc_arena_max(None), Some("2"));
        assert_eq!(resolve_malloc_arena_max(Some("")), Some("2"));
        assert_eq!(resolve_malloc_arena_max(Some("   \t ")), Some("2"));
        assert_eq!(resolve_malloc_arena_max(Some("1")), None);
        assert_eq!(resolve_malloc_arena_max(Some("4")), None);
        assert_eq!(resolve_malloc_arena_max(Some("8")), None);
    }

    #[test]
    fn parse_smaps_rollup_handles_valid_missing_and_malformed_inputs() {
        let valid = "\
555cbbd7d000-7fffb6ec4000 ---p 00000000 00:00 0 [rollup]
Rss:               123456 kB
Pss:                98765 kB
Private_Dirty:      40000 kB
";
        assert_eq!(
            parse_smaps_rollup(valid),
            Some(ProcessMemoryKb {
                rss_kb: 123_456,
                pss_kb: Some(98_765),
            })
        );

        let no_pss = "Rss: 4096 kB\nShared_Clean: 1024 kB\n";
        assert_eq!(
            parse_smaps_rollup(no_pss),
            Some(ProcessMemoryKb {
                rss_kb: 4096,
                pss_kb: None,
            })
        );

        let malformed_pss = "Rss: 2048 kB\nPss: not-a-number kB\n";
        assert_eq!(
            parse_smaps_rollup(malformed_pss),
            Some(ProcessMemoryKb {
                rss_kb: 2048,
                pss_kb: None,
            })
        );

        assert_eq!(parse_smaps_rollup(""), None);
        assert_eq!(parse_smaps_rollup("Pss: 1024 kB\n"), None);
        assert_eq!(parse_smaps_rollup("Rss: -10 kB\n"), None);
        assert_eq!(parse_smaps_rollup("Rss: 100 MB\n"), None);
        assert_eq!(parse_smaps_rollup("Rss: 100 kB extra\n"), None);
    }

    #[test]
    fn trim_scheduler_coalesces_in_flight_and_enforces_cooldown() {
        let scheduler = TrimScheduler::new();
        let t0 = Instant::now();
        let cooldown = Duration::from_secs(2);

        // First call starts immediately.
        let mut first = scheduler
            .try_begin_at(t0, cooldown)
            .expect("first trim allowed");

        // Overlapping call while first is in flight is coalesced.
        assert!(
            scheduler
                .try_begin_at(t0 + Duration::from_secs(10), cooldown)
                .is_none()
        );

        // Finish at t0 + 100ms; next call inside cooldown is throttled.
        first.mark_completed_at(t0 + Duration::from_millis(100));
        drop(first);
        assert!(
            scheduler
                .try_begin_at(t0 + Duration::from_millis(500), cooldown)
                .is_none()
        );
        assert!(
            scheduler
                .try_begin_at(t0 + Duration::from_millis(2099), cooldown)
                .is_none()
        );

        // At cooldown boundary, trimming is permitted again.
        let second = scheduler
            .try_begin_at(t0 + Duration::from_millis(2100), cooldown)
            .expect("trim allowed after cooldown");
        // Dropping without mark_completed_at (e.g. spawn failure or panic) releases in_flight
        // without imposing a fake cooldown.
        drop(second);
        assert!(
            scheduler
                .try_begin_at(t0 + Duration::from_millis(2101), cooldown)
                .is_some()
        );
    }

    #[test]
    fn trim_heap_smoke_test() {
        // Allocate and drop a buffer so glibc has reclaimable memory on Linux; on non-glibc
        // platforms `trim_heap` is a safe no-op returning `false`.
        let buf = vec![42_u8; 4 * 1024 * 1024];
        assert_eq!(buf.len(), 4 * 1024 * 1024);
        drop(buf);
        let _released = trim_heap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn read_self_memory_kb_reads_proc_smaps_rollup_when_available() {
        if let Some(mem) = read_self_memory_kb() {
            assert!(mem.rss_kb > 0);
        }
    }
}
