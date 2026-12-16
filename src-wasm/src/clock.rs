//! Platform-neutral [`BrowserClock`] implementing [`brulion_host::Clock`].
//!
//! - On `wasm32`, reads live wall-clock time and local calendar fields from JavaScript's
//!   `Date.now()` / `new Date()` via `js-sys`.
//! - On native hosts (integration tests), reads `std::time::SystemTime` or an injected
//!   deterministic timestamp constructed with [`BrowserClock::fixed`] /
//!   [`BrowserClock::fixed_utc_ms`].
//!
//! The local time zone carries the browser's real IANA rules: on `wasm32` the clock asks
//! `Intl.DateTimeFormat().resolvedOptions().timeZone` and looks the name up in the time-zone
//! database `jiff` bundles on `wasm32` (`tzdb-bundle-platform` → `jiff-tzdb`), so a `:LOGBOOK:`
//! clock across a daylight-saving change counts the hours that really passed. Only when `Intl`
//! gives no name, or one the database does not know, does it fall back to the fixed offset of
//! `Date.getTimezoneOffset()` ([`resolve_time_zone`], docs/WASM.md "Local time zone").

use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_host::Clock;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{Offset, TimeZone};

/// The longest `Intl` time-zone name looked up in the database (the longest IANA name has 32
/// bytes); anything longer is not a zone name and goes straight to the offset fallback.
const MAX_ZONE_NAME_LEN: usize = 64;

/// What the browser reports about its local time zone at one moment: the IANA name from
/// `Intl.DateTimeFormat().resolvedOptions().timeZone` (if any) and `Date.getTimezoneOffset()`
/// (minutes, positive west of UTC, as JavaScript gives it).
#[derive(Debug, Clone, PartialEq)]
pub struct ZoneProbe {
    /// `resolvedOptions().timeZone`, `None` when `Intl` is missing or gives no string.
    pub iana_name: Option<String>,
    /// `Date.prototype.getTimezoneOffset()` now: `-60` for UTC+1, `-120` for UTC+2.
    pub offset_minutes: f64,
}

impl ZoneProbe {
    /// The [`TimeZone`] this probe stands for ([`resolve_time_zone`]).
    pub fn resolve(&self) -> TimeZone {
        resolve_time_zone(self.iana_name.as_deref(), self.offset_minutes)
    }
}

/// The local [`TimeZone`] for an `Intl` zone name and a JavaScript offset: the IANA zone with its
/// daylight-saving rules when `iana_name` names one the bundled database knows, otherwise the
/// fixed offset `-offset_minutes` (UTC when that is not a finite offset jiff accepts). Empty,
/// blank, over-long, non-ASCII or unknown names (`"Europa/Żółw"`) fall back; nothing panics.
pub fn resolve_time_zone(iana_name: Option<&str>, offset_minutes: f64) -> TimeZone {
    if let Some(name) = iana_name.map(str::trim)
        && !name.is_empty()
        && name.len() <= MAX_ZONE_NAME_LEN
        && name.is_ascii()
        && let Ok(zone) = TimeZone::get(name)
    {
        return zone;
    }
    fixed_offset_zone(offset_minutes)
}

/// `Date.getTimezoneOffset()` minutes (positive west of UTC) as a fixed-offset [`TimeZone`].
fn fixed_offset_zone(offset_minutes: f64) -> TimeZone {
    if !offset_minutes.is_finite() || offset_minutes.abs() > 25.0 * 60.0 {
        return TimeZone::UTC;
    }
    // In range: |offset| <= 1500 minutes, so the cast and the multiplication cannot overflow.
    let offset_secs = -(offset_minutes.round() as i32) * 60;
    Offset::from_seconds(offset_secs)
        .map(TimeZone::fixed)
        .unwrap_or(TimeZone::UTC)
}

type ProbeFn = dyn Fn() -> ZoneProbe + Send + Sync;

/// Where [`BrowserClock::time_zone`] comes from.
enum ZoneSource {
    /// A zone given up front (deterministic clocks, native hosts).
    Static(TimeZone),
    /// Asked anew on every call (the browser), the last answer and its zone kept so an unchanged
    /// probe is not looked up again.
    Probe {
        probe: Box<ProbeFn>,
        last: Mutex<Option<(ZoneProbe, TimeZone)>>,
    },
}

impl fmt::Debug for ZoneSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Static(zone) => f.debug_tuple("Static").field(zone).finish(),
            Self::Probe { last, .. } => f
                .debug_struct("Probe")
                .field("last", &last.lock().ok().and_then(|l| l.clone()))
                .finish_non_exhaustive(),
        }
    }
}

impl ZoneSource {
    fn probe(probe: Box<ProbeFn>) -> Self {
        Self::Probe {
            probe,
            last: Mutex::new(None),
        }
    }

    fn current(&self) -> TimeZone {
        match self {
            Self::Static(zone) => zone.clone(),
            Self::Probe { probe, last } => {
                let now = probe();
                let mut last = last.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some((seen, zone)) = last.as_ref()
                    && *seen == now
                {
                    return zone.clone();
                }
                let zone = now.resolve();
                *last = Some((now, zone.clone()));
                zone
            }
        }
    }
}

#[derive(Debug, Clone)]
struct FixedTime {
    local: DateTime,
    utc_ms: i64,
}

/// Host [`Clock`] implementation shared by `brulion-wasm` on both `wasm32` and native hosts.
#[derive(Debug)]
pub struct BrowserClock {
    fixed: Option<FixedTime>,
    zone: ZoneSource,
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
            zone: live_zone_source(),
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
            fixed: Some(FixedTime { local, utc_ms }),
            zone: ZoneSource::Static(time_zone),
            start_utc_ms: utc_ms,
            monotonic_ms: AtomicU64::new(0),
        }
    }

    /// Replace where this clock's time zone comes from by `probe`, asked on every
    /// [`Self::time_zone`] call and resolved with [`resolve_time_zone`] — what the live `wasm32`
    /// clock does with `Intl` and `Date`. Lets native tests play a browser whose zone name or
    /// offset changes while the page stays open.
    #[must_use]
    pub fn with_zone_probe(
        mut self,
        probe: impl Fn() -> ZoneProbe + Send + Sync + 'static,
    ) -> Self {
        self.zone = ZoneSource::probe(Box::new(probe));
        self
    }

    /// Advance the monotonic counter by `delta_ms` milliseconds (useful in deterministic tests).
    pub fn advance_monotonic_ms(&self, delta_ms: u64) {
        self.monotonic_ms.fetch_add(delta_ms, Ordering::Relaxed);
    }

    /// Resolve the active [`TimeZone`] for [`brulion_app_shell::ShellConfig`] — asked again on
    /// every call, so a browser whose zone changed (an OS time-zone switch, or a fixed-offset
    /// fallback across a daylight-saving change) gives the new one.
    pub fn time_zone(&self) -> TimeZone {
        self.zone.current()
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
fn live_zone_source() -> ZoneSource {
    ZoneSource::probe(Box::new(live_zone_probe))
}

#[cfg(not(target_arch = "wasm32"))]
fn live_zone_source() -> ZoneSource {
    ZoneSource::Static(TimeZone::UTC)
}

/// The browser's zone now: `Intl.DateTimeFormat().resolvedOptions().timeZone` and
/// `new Date().getTimezoneOffset()`.
#[cfg(target_arch = "wasm32")]
fn live_zone_probe() -> ZoneProbe {
    ZoneProbe {
        iana_name: intl_time_zone_name(),
        offset_minutes: js_sys::Date::new_0().get_timezone_offset(),
    }
}

#[cfg(target_arch = "wasm32")]
fn intl_time_zone_name() -> Option<String> {
    use js_sys::{Array, Intl, Object, Reflect};
    use wasm_bindgen::JsValue;

    // `new Intl.DateTimeFormat()` throws where `Intl` is missing: ask first.
    let intl = Reflect::get(&js_sys::global(), &JsValue::from_str("Intl")).ok()?;
    let date_time_format = Reflect::get(&intl, &JsValue::from_str("DateTimeFormat")).ok()?;
    if !date_time_format.is_function() {
        return None;
    }
    let format = Intl::DateTimeFormat::new(&Array::new(), &Object::new());
    let options = format.resolved_options();
    Reflect::get(&options, &JsValue::from_str("timeZone"))
        .ok()?
        .as_string()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn fixed_minutes(zone: &TimeZone) -> Option<i32> {
        zone.to_fixed_offset().ok().map(|o| o.seconds() / 60)
    }

    #[test]
    fn known_iana_names_resolve_to_their_rules_not_a_fixed_offset() {
        for name in [
            "Europe/Warsaw",
            "America/New_York",
            "UTC",
            " Europe/Warsaw\n",
        ] {
            let zone = resolve_time_zone(Some(name), -60.0);
            assert_eq!(zone.iana_name(), Some(name.trim()), "{name:?}");
        }
        let warsaw = resolve_time_zone(Some("Europe/Warsaw"), -60.0);
        assert!(warsaw.to_fixed_offset().is_err(), "Warsaw has DST rules");
        let summer = "2026-07-01T12:00:00Z".parse::<Timestamp>().unwrap();
        let winter = "2026-01-01T12:00:00Z".parse::<Timestamp>().unwrap();
        assert_eq!(warsaw.to_offset(summer).seconds(), 2 * 3600);
        assert_eq!(warsaw.to_offset(winter).seconds(), 3600);
    }

    #[test]
    fn missing_blank_malformed_and_unknown_names_fall_back_to_the_offset() {
        let long = "A/".repeat(200);
        let names: [Option<&str>; 10] = [
            None,
            Some(""),
            Some("   "),
            Some("\t\n"),
            Some("Europa/Żółw"),
            Some("Zażółć gęślą jaźń — ąćęłńóśźż"),
            Some("Invalid/Zone"),
            Some("../../etc/passwd"),
            Some("Europe/Warsaw\0"),
            Some(long.as_str()),
        ];
        for name in names {
            let zone = resolve_time_zone(name, -120.0);
            assert_eq!(zone.iana_name(), None, "{name:?}");
            assert_eq!(fixed_minutes(&zone), Some(120), "{name:?}");
            // West of UTC: getTimezoneOffset() is positive.
            assert_eq!(fixed_minutes(&resolve_time_zone(name, 300.0)), Some(-300));
        }
    }

    #[test]
    fn offsets_jiff_cannot_hold_fall_back_to_utc_without_panicking() {
        for minutes in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1e12,
            -1e12,
            2000.0,
        ] {
            let zone = resolve_time_zone(Some("Europa/Żółw"), minutes);
            assert_eq!(zone, TimeZone::UTC, "{minutes}");
        }
        assert_eq!(fixed_minutes(&resolve_time_zone(None, -330.4)), Some(330));
    }

    #[test]
    fn probe_clock_asks_on_every_call_and_follows_a_zone_change() {
        let probe = Arc::new(Mutex::new(ZoneProbe {
            iana_name: None,
            offset_minutes: -60.0,
        }));
        let calls = Arc::new(AtomicU64::new(0));
        let clock = {
            let (probe, calls) = (Arc::clone(&probe), Arc::clone(&calls));
            BrowserClock::fixed_utc_ms(1_790_000_000_000).with_zone_probe(move || {
                calls.fetch_add(1, Ordering::Relaxed);
                probe.lock().unwrap().clone()
            })
        };
        assert_eq!(fixed_minutes(&clock.time_zone()), Some(60));
        // The offset fallback across a daylight-saving change.
        probe.lock().unwrap().offset_minutes = -120.0;
        assert_eq!(fixed_minutes(&clock.time_zone()), Some(120));
        // Intl starts naming the zone, then the OS switches zones.
        probe.lock().unwrap().iana_name = Some("Europe/Warsaw".into());
        assert_eq!(clock.time_zone().iana_name(), Some("Europe/Warsaw"));
        assert_eq!(clock.time_zone(), TimeZone::get("Europe/Warsaw").unwrap());
        *probe.lock().unwrap() = ZoneProbe {
            iana_name: Some("America/New_York".into()),
            offset_minutes: 240.0,
        };
        assert_eq!(clock.time_zone().iana_name(), Some("America/New_York"));
        assert_eq!(calls.load(Ordering::Relaxed), 5, "asked on every call");
    }

    #[test]
    fn fixed_clock_keeps_its_given_zone() {
        let warsaw = TimeZone::get("Europe/Warsaw").unwrap();
        let clock = BrowserClock::fixed(
            jiff::civil::date(2026, 10, 25).at(1, 30, 0, 0),
            1_792_884_600_000,
            warsaw.clone(),
        );
        assert_eq!(clock.time_zone(), warsaw);
        assert_eq!(BrowserClock::fixed_utc_ms(0).time_zone(), TimeZone::UTC);
    }
}
