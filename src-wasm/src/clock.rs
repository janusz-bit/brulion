//! Platform-neutral [`BrowserClock`] implementing [`brulion_host::Clock`].
//!
//! - On `wasm32`, reads live wall-clock time and local calendar fields from JavaScript's
//!   `Date.now()` / `new Date()` via `js-sys`.
//! - On native hosts (integration tests), reads `std::time::SystemTime` or an injected
//!   deterministic timestamp constructed with [`BrowserClock::fixed`] /
//!   [`BrowserClock::fixed_utc_ms`].

use std::sync::atomic::{AtomicU64, Ordering};

use brulion_host::Clock;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

#[derive(Debug, Clone)]
struct FixedTime {
    local: DateTime,
    utc_ms: i64,
    time_zone: TimeZone,
}

/// Host [`Clock`] implementation shared by `brulion-wasm` on both `wasm32` and native hosts.
#[derive(Debug)]
pub struct BrowserClock {
    fixed: Option<FixedTime>,
    start_utc_ms: i64,
    monotonic_ms: AtomicU64,
}

impl Default for BrowserClock {
    fn default() -> Self {
        Self::new()
    }
}

impl BrowserClock {
    /// Create a live clock backed by `js_sys::Date` on `wasm32` and `SystemTime` natively.
    pub fn new() -> Self {
        Self {
            fixed: None,
            start_utc_ms: live_utc_ms(),
            monotonic_ms: AtomicU64::new(0),
        }
    }

    /// Create a deterministic UTC clock pinned to `epoch_ms` milliseconds since Unix epoch.
    pub fn fixed_utc_ms(epoch_ms: i64) -> Self {
        let local = utc_ms_to_datetime(epoch_ms, &TimeZone::UTC);
        Self::fixed(local, epoch_ms, TimeZone::UTC)
    }

    /// Create a deterministic clock pinned to an explicit local civil [`DateTime`], UTC epoch
    /// millisecond timestamp, and [`TimeZone`].
    pub fn fixed(local: DateTime, utc_ms: i64, time_zone: TimeZone) -> Self {
        Self {
            fixed: Some(FixedTime {
                local,
                utc_ms,
                time_zone,
            }),
            start_utc_ms: utc_ms,
            monotonic_ms: AtomicU64::new(0),
        }
    }

    /// Advance the monotonic counter by `delta_ms` milliseconds (useful in deterministic tests).
    pub fn advance_monotonic_ms(&self, delta_ms: u64) {
        self.monotonic_ms.fetch_add(delta_ms, Ordering::Relaxed);
    }

    /// Resolve the active [`TimeZone`] for [`brulion_app_shell::ShellConfig`].
    pub fn time_zone(&self) -> TimeZone {
        if let Some(fixed) = &self.fixed {
            return fixed.time_zone.clone();
        }
        live_time_zone()
    }
}

impl Clock for BrowserClock {
    fn now_local(&self) -> DateTime {
        if let Some(fixed) = &self.fixed {
            return fixed.local;
        }
        live_local_datetime()
    }

    fn now_utc_ms(&self) -> i64 {
        if let Some(fixed) = &self.fixed {
            return fixed.utc_ms;
        }
        live_utc_ms()
    }

    fn monotonic_ms(&self) -> u64 {
        if self.fixed.is_some() {
            return self.monotonic_ms.load(Ordering::Relaxed);
        }
        let elapsed = u64::try_from(live_utc_ms().saturating_sub(self.start_utc_ms)).unwrap_or(0);
        let prev = self.monotonic_ms.fetch_max(elapsed, Ordering::Relaxed);
        prev.max(elapsed)
    }
}

fn utc_ms_to_datetime(epoch_ms: i64, tz: &TimeZone) -> DateTime {
    Timestamp::from_millisecond(epoch_ms).map_or_else(
        |_| jiff::civil::date(2026, 1, 1).at(0, 0, 0, 0),
        |ts| tz.to_datetime(ts),
    )
}

#[cfg(target_arch = "wasm32")]
fn live_utc_ms() -> i64 {
    let now = js_sys::Date::now();
    if now.is_finite() {
        now.trunc() as i64
    } else {
        0
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn live_utc_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};

    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(dur.as_millis()).unwrap_or(i64::MAX)
}

#[cfg(target_arch = "wasm32")]
fn live_local_datetime() -> DateTime {
    let date = js_sys::Date::new_0();
    let year = i16::try_from(date.get_full_year()).unwrap_or(2026);
    // JavaScript `Date.prototype.getMonth()` is 0-based (0..=11); `jiff` uses 1..=12.
    let month = i8::try_from(date.get_month() + 1).unwrap_or(1);
    let day = i8::try_from(date.get_date()).unwrap_or(1);
    let hour = i8::try_from(date.get_hours()).unwrap_or(0);
    let minute = i8::try_from(date.get_minutes()).unwrap_or(0);
    let second = i8::try_from(date.get_seconds()).unwrap_or(0);
    let subsec_nanos = i32::try_from(date.get_milliseconds())
        .unwrap_or(0)
        .saturating_mul(1_000_000);
    DateTime::new(year, month, day, hour, minute, second, subsec_nanos)
        .unwrap_or_else(|_| jiff::civil::date(2026, 1, 1).at(0, 0, 0, 0))
}

#[cfg(not(target_arch = "wasm32"))]
fn live_local_datetime() -> DateTime {
    utc_ms_to_datetime(live_utc_ms(), &TimeZone::UTC)
}

#[cfg(target_arch = "wasm32")]
fn live_time_zone() -> TimeZone {
    use jiff::tz::Offset;

    let offset_minutes = js_sys::Date::new_0().get_timezone_offset();
    if !offset_minutes.is_finite() {
        return TimeZone::UTC;
    }
    // JavaScript `getTimezoneOffset()` is positive west of UTC (e.g. -60 for UTC+1).
    let offset_secs = -(offset_minutes.round() as i32).saturating_mul(60);
    Offset::from_seconds(offset_secs)
        .map(TimeZone::fixed)
        .unwrap_or(TimeZone::UTC)
}

#[cfg(not(target_arch = "wasm32"))]
fn live_time_zone() -> TimeZone {
    TimeZone::UTC
}
