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

/// The largest exact integer representable in JavaScript IEEE-754 `number` (`Number.MAX_SAFE_INTEGER`).
const MAX_SAFE_JS_INT: f64 = 9_007_199_254_740_991.0;

/// Parse a strict fixed-clock time-zone specification: either `"Z"` / `"UTC"`, an explicit fixed
/// UTC offset (`+HH:MM`, `-HH:MM`, `UTC+HH:MM`, `UTC-HH:MM`), or a known IANA zone name from the
/// bundled database (`Europe/Warsaw`, `America/New_York`, …). Rejects empty, padded, over-long,
/// non-ASCII, out-of-range, or unknown inputs with an explicit error — never silently falls back.
pub fn parse_fixed_time_zone(spec: &str) -> Result<TimeZone, String> {
    if spec.is_empty()
        || spec.trim() != spec
        || spec.len() > MAX_ZONE_NAME_LEN
        || !spec.is_ascii()
        || spec.bytes().any(|b| b.is_ascii_control())
    {
        return Err(format!("Invalid time zone specification: '{spec}'"));
    }
    if spec == "Z" || spec == "UTC" {
        return Ok(TimeZone::UTC);
    }
    let offset_candidate = spec.strip_prefix("UTC").unwrap_or(spec);
    if offset_candidate.starts_with('+') || offset_candidate.starts_with('-') {
        return parse_fixed_utc_offset(offset_candidate, spec);
    }
    TimeZone::get(spec).map_err(|_| format!("Unknown IANA time zone: '{spec}'"))
}

fn parse_fixed_utc_offset(candidate: &str, original: &str) -> Result<TimeZone, String> {
    let bytes = candidate.as_bytes();
    if bytes.len() != 6 || bytes[3] != b':' {
        return Err(format!(
            "Invalid fixed UTC offset '{original}': expected +HH:MM or -HH:MM"
        ));
    }
    let sign = match bytes[0] {
        b'+' => 1,
        b'-' => -1,
        _ => {
            return Err(format!(
                "Invalid fixed UTC offset '{original}': expected +HH:MM or -HH:MM"
            ));
        }
    };
    if !bytes[1].is_ascii_digit()
        || !bytes[2].is_ascii_digit()
        || !bytes[4].is_ascii_digit()
        || !bytes[5].is_ascii_digit()
    {
        return Err(format!(
            "Invalid fixed UTC offset '{original}': expected +HH:MM or -HH:MM"
        ));
    }
    let hours = i32::from((bytes[1] - b'0') * 10 + (bytes[2] - b'0'));
    let minutes = i32::from((bytes[4] - b'0') * 10 + (bytes[5] - b'0'));
    if hours > 23 || minutes > 59 {
        return Err(format!(
            "Fixed UTC offset '{original}' is out of range (hours 00..=23, minutes 00..=59)"
        ));
    }
    let total_secs = sign * (hours * 3600 + minutes * 60);
    Offset::from_seconds(total_secs)
        .map(TimeZone::fixed)
        .map_err(|err| format!("Fixed UTC offset '{original}' is out of range: {err}"))
}

#[derive(Debug, Clone)]
struct FixedTime {
    local: DateTime,
    utc_ms: i64,
}

#[derive(Debug, Clone)]
struct FixedClockOverride {
    local: DateTime,
    utc_ms: i64,
    time_zone: TimeZone,
}

/// Host [`Clock`] implementation shared by `brulion-wasm` on both `wasm32` and native hosts.
#[derive(Debug)]
pub struct BrowserClock {
    fixed: Option<FixedTime>,
    zone: ZoneSource,
    runtime_override: Mutex<Option<FixedClockOverride>>,
    passed: Mutex<PassedTime>,
    monotonic_ms: AtomicU64,
}

/// A moment on both clocks a browser has: the wall clock, which can be set back, and the time the
/// page has run (`performance.now()`), which may stand still while the computer sleeps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiveTime {
    pub utc_ms: i64,
    pub run_ms: f64,
}

impl LiveTime {
    /// The milliseconds since `start`: the longer of what the two clocks say.
    pub fn since(self, start: Self) -> u64 {
        self.wall_since(start).max(self.run_since(start))
    }

    fn wall_since(self, start: Self) -> u64 {
        u64::try_from(self.utc_ms.saturating_sub(start.utc_ms)).unwrap_or(0)
    }

    fn run_since(self, start: Self) -> u64 {
        // (A float cast saturates, and gives 0 for a negative number and a NaN.)
        (self.run_ms - start.run_ms) as u64
    }
}

/// How far the two clocks may be apart before one of them counts as set or stopped; less is their
/// rounding, which would add up if every reading were a step of its own.
const CLOCKS_AGREE_MS: u64 = 1_000;

/// The time that has passed, counted in steps: a new one starts where the clocks part. Measured
/// from the start alone, the hours a computer slept (told by the wall clock) would hide a wall
/// clock set back after them.
#[derive(Debug)]
struct PassedTime {
    step_from: LiveTime,
    before_ms: u64,
}

impl PassedTime {
    fn starting(at: LiveTime) -> Self {
        Self {
            step_from: at,
            before_ms: 0,
        }
    }

    /// The milliseconds from the start until `now`.
    fn until(&mut self, now: LiveTime) -> u64 {
        let passed = self.before_ms.saturating_add(now.since(self.step_from));
        if now
            .wall_since(self.step_from)
            .abs_diff(now.run_since(self.step_from))
            > CLOCKS_AGREE_MS
        {
            *self = Self {
                step_from: now,
                before_ms: passed,
            };
        }
        passed
    }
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
            runtime_override: Mutex::new(None),
            passed: Mutex::new(PassedTime::starting(live_time())),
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
            runtime_override: Mutex::new(None),
            passed: Mutex::new(PassedTime::starting(LiveTime {
                utc_ms,
                run_ms: 0.0,
            })),
            monotonic_ms: AtomicU64::new(0),
        }
    }

    /// Opt-in runtime override for test harnesses: pin this clock to a deterministic UTC timestamp
    /// (`utc_ms`) and optional IANA time zone or fixed UTC offset (`+HH:MM` / `-HH:MM`, defaulting
    /// to UTC when `tz_spec` is `None`), or pass `(None, None)` to clear the override and return
    /// to live browser wall-clock time and zone probing.
    ///
    /// Rejects out-of-range timestamps, malformed/unknown time zones, or setting a time zone
    /// without a timestamp, leaving the previous clock state untouched on error.
    pub fn set_fixed_utc_ms(
        &self,
        utc_ms: Option<i64>,
        tz_spec: Option<&str>,
    ) -> Result<(), String> {
        let next = match utc_ms {
            None => {
                if let Some(spec) = tz_spec {
                    return Err(format!(
                        "Cannot set fixed time zone '{spec}' without a fixed UTC timestamp"
                    ));
                }
                None
            }
            Some(ms) => {
                let ts = Timestamp::from_millisecond(ms)
                    .map_err(|err| format!("Fixed UTC timestamp {ms} is out of range: {err}"))?;
                let time_zone = match tz_spec {
                    Some(spec) => parse_fixed_time_zone(spec)?,
                    None => TimeZone::UTC,
                };
                let local = time_zone.to_datetime(ts);
                Some(FixedClockOverride {
                    local,
                    utc_ms: ms,
                    time_zone,
                })
            }
        };
        *self
            .runtime_override
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = next;
        Ok(())
    }

    /// JavaScript-ergonomic wrapper around [`Self::set_fixed_utc_ms`] that accepts an IEEE-754
    /// `f64` millisecond timestamp and explicitly rejects `NaN`, infinities, fractional values,
    /// and values outside `±Number.MAX_SAFE_INTEGER`.
    pub fn set_fixed_utc_ms_f64(
        &self,
        utc_ms: Option<f64>,
        tz_spec: Option<&str>,
    ) -> Result<(), String> {
        match utc_ms {
            None => self.set_fixed_utc_ms(None, tz_spec),
            Some(raw) => {
                if !raw.is_finite() || raw.fract() != 0.0 || raw.abs() > MAX_SAFE_JS_INT {
                    return Err(format!(
                        "Invalid fixed UTC timestamp: {raw} (expected a finite integer millisecond value)"
                    ));
                }
                self.set_fixed_utc_ms(Some(raw as i64), tz_spec)
            }
        }
    }

    /// Returns `true` when this clock is pinned (either constructed fixed or overridden at runtime).
    pub fn is_fixed(&self) -> bool {
        self.fixed.is_some()
            || self
                .runtime_override
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .is_some()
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

    /// Advance the monotonic counter by `delta_ms` milliseconds (useful in deterministic tests),
    /// stopping at `u64::MAX` rather than wrapping back to a smaller value.
    pub fn advance_monotonic_ms(&self, delta_ms: u64) {
        self.monotonic_ms
            .update(Ordering::Relaxed, Ordering::Relaxed, |ms| {
                ms.saturating_add(delta_ms)
            });
    }

    /// Resolve the active [`TimeZone`] for [`brulion_app_shell::ShellConfig`] — asked again on
    /// every call, so a browser whose zone changed (an OS time-zone switch, or a fixed-offset
    /// fallback across a daylight-saving change) gives the new one.
    pub fn time_zone(&self) -> TimeZone {
        if let Some(override_clock) = self
            .runtime_override
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            return override_clock.time_zone.clone();
        }
        self.zone.current()
    }
}

impl Clock for BrowserClock {
    fn now_local(&self) -> DateTime {
        if let Some(override_clock) = self
            .runtime_override
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            return override_clock.local;
        }
        if let Some(fixed) = &self.fixed {
            return fixed.local;
        }
        live_local_datetime()
    }

    fn now_utc_ms(&self) -> i64 {
        if let Some(override_clock) = self
            .runtime_override
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            return override_clock.utc_ms;
        }
        if let Some(fixed) = &self.fixed {
            return fixed.utc_ms;
        }
        live_utc_ms()
    }

    fn monotonic_ms(&self) -> u64 {
        if self.is_fixed() {
            return self.monotonic_ms.load(Ordering::Relaxed);
        }
        let elapsed = self
            .passed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .until(live_time());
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

fn live_time() -> LiveTime {
    LiveTime {
        utc_ms: live_utc_ms(),
        run_ms: live_run_ms(),
    }
}

/// `performance.now()` of the page or worker, 0 where there is none.
#[cfg(target_arch = "wasm32")]
fn live_run_ms() -> f64 {
    use js_sys::{Function, Reflect, global};
    use wasm_bindgen::JsCast;

    Reflect::get(&global(), &"performance".into())
        .and_then(|performance| {
            Reflect::get(&performance, &"now".into())?
                .dyn_into::<Function>()?
                .call0(&performance)
        })
        .ok()
        .and_then(|now| now.as_f64())
        .unwrap_or(0.0)
}

#[cfg(not(target_arch = "wasm32"))]
fn live_run_ms() -> f64 {
    use std::sync::OnceLock;
    use std::time::Instant;

    static STARTED: OnceLock<Instant> = OnceLock::new();
    STARTED.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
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

    fn civil(y: i16, mo: i8, d: i8, h: i8, mi: i8, s: i8, ms: i32) -> DateTime {
        jiff::civil::date(y, mo, d).at(h, mi, s, ms * 1_000_000)
    }

    fn fallback() -> DateTime {
        civil(2026, 1, 1, 0, 0, 0, 0)
    }

    #[test]
    fn fixed_utc_ms_maps_to_utc_civil_time() {
        let cases = [
            (0, civil(1970, 1, 1, 0, 0, 0, 0)),
            (-1, civil(1969, 12, 31, 23, 59, 59, 999)),
            (-86_400_000, civil(1969, 12, 31, 0, 0, 0, 0)),
            // Leap day, last millisecond, and the next one.
            (1_835_481_599_999, civil(2028, 2, 29, 23, 59, 59, 999)),
            (1_835_481_600_000, civil(2028, 3, 1, 0, 0, 0, 0)),
            // Year boundary.
            (1_798_761_599_999, civil(2026, 12, 31, 23, 59, 59, 999)),
            (1_798_761_600_000, civil(2027, 1, 1, 0, 0, 0, 0)),
            // Before the Gregorian reform and far before the epoch.
            (-12_219_292_800_000, civil(1582, 10, 15, 0, 0, 0, 0)),
        ];
        for (ms, want) in cases {
            let clock = BrowserClock::fixed_utc_ms(ms);
            assert_eq!(clock.now_local(), want, "{ms}");
            assert_eq!(clock.now_utc_ms(), ms, "{ms}");
            assert_eq!(clock.monotonic_ms(), 0, "{ms}");
            assert_eq!(clock.time_zone(), TimeZone::UTC, "{ms}");
            // Stable: a fixed clock does not move.
            assert_eq!(clock.now_local(), want, "{ms}");
            assert_eq!(clock.now_utc_ms(), ms, "{ms}");
        }
    }

    #[test]
    fn utc_ms_to_datetime_covers_the_whole_timestamp_range_and_falls_back_outside_it() {
        let min_ms = Timestamp::MIN.as_millisecond();
        let max_ms = Timestamp::MAX.as_millisecond();
        assert_eq!(
            utc_ms_to_datetime(min_ms, &TimeZone::UTC),
            TimeZone::UTC.to_datetime(Timestamp::MIN)
        );
        assert_eq!(utc_ms_to_datetime(min_ms, &TimeZone::UTC).year(), -9999);
        let at_max = utc_ms_to_datetime(max_ms, &TimeZone::UTC);
        assert_eq!(at_max.year(), 9999);
        assert_ne!(at_max, fallback());
        for ms in [
            i64::MIN,
            i64::MIN + 1,
            min_ms - 1,
            max_ms + 1,
            i64::MAX - 1,
            i64::MAX,
        ] {
            assert_eq!(utc_ms_to_datetime(ms, &TimeZone::UTC), fallback(), "{ms}");
            let clock = BrowserClock::fixed_utc_ms(ms);
            assert_eq!(clock.now_local(), fallback(), "{ms}");
            // The UTC milliseconds stay what was given, even when the civil time cannot.
            assert_eq!(clock.now_utc_ms(), ms, "{ms}");
        }
        // Any zone at the range's ends: no panic, the zone's offset applied.
        let warsaw = TimeZone::get("Europe/Warsaw").unwrap();
        for ms in [min_ms, max_ms, 0, i64::MIN, i64::MAX] {
            let _ = utc_ms_to_datetime(ms, &warsaw);
        }
        assert_eq!(
            utc_ms_to_datetime(0, &warsaw),
            civil(1970, 1, 1, 1, 0, 0, 0)
        );
        assert_eq!(
            utc_ms_to_datetime(1_782_907_200_000, &warsaw),
            civil(2026, 7, 1, 14, 0, 0, 0),
            "summer time in Warsaw is UTC+2"
        );
    }

    #[test]
    fn fixed_clock_reports_its_given_local_time_and_utc_ms_verbatim() {
        let local = civil(2028, 2, 29, 9, 15, 0, 0);
        let zone = TimeZone::fixed(Offset::from_seconds(3600).unwrap());
        let clock = BrowserClock::fixed(local, 1_835_424_900_000, zone.clone());
        assert_eq!(clock.now_local(), local);
        assert_eq!(clock.now_utc_ms(), 1_835_424_900_000);
        assert_eq!(clock.time_zone(), zone);
        // Not cross-checked against each other: the caller's pair is the clock's truth.
        let odd = BrowserClock::fixed(local, i64::MIN, TimeZone::UTC);
        assert_eq!(odd.now_local(), local);
        assert_eq!(odd.now_utc_ms(), i64::MIN);
    }

    #[test]
    fn advance_monotonic_ms_on_a_fixed_clock_adds_up() {
        let clock = BrowserClock::fixed_utc_ms(0);
        assert_eq!(clock.monotonic_ms(), 0);
        clock.advance_monotonic_ms(0);
        assert_eq!(clock.monotonic_ms(), 0);
        clock.advance_monotonic_ms(250);
        assert_eq!(clock.monotonic_ms(), 250);
        clock.advance_monotonic_ms(1);
        clock.advance_monotonic_ms(0);
        assert_eq!(clock.monotonic_ms(), 251);
        // Advancing never touches the wall clock of a fixed clock.
        assert_eq!(clock.now_utc_ms(), 0);
        assert_eq!(clock.now_local(), civil(1970, 1, 1, 0, 0, 0, 0));
        clock.advance_monotonic_ms(u64::MAX - 251);
        assert_eq!(clock.monotonic_ms(), u64::MAX);
    }

    #[test]
    fn advance_monotonic_ms_saturates_instead_of_wrapping_backwards() {
        let clock = BrowserClock::fixed_utc_ms(0);
        clock.advance_monotonic_ms(u64::MAX - 1);
        clock.advance_monotonic_ms(2);
        assert_eq!(clock.monotonic_ms(), u64::MAX, "wrapped past u64::MAX");
        clock.advance_monotonic_ms(u64::MAX);
        assert_eq!(clock.monotonic_ms(), u64::MAX);
        let live = BrowserClock::new();
        live.advance_monotonic_ms(u64::MAX);
        live.advance_monotonic_ms(10);
        assert_eq!(live.monotonic_ms(), u64::MAX, "wrapped past u64::MAX");
    }

    #[test]
    fn live_clock_reads_the_system_time_in_utc() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let sys = || {
            i64::try_from(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_millis(),
            )
            .unwrap()
        };
        let before = sys();
        let clock = BrowserClock::default();
        let utc = clock.now_utc_ms();
        let local = clock.now_local();
        let after = sys();
        assert!(
            before <= utc && utc <= after,
            "{before} <= {utc} <= {after}"
        );
        let before_local = utc_ms_to_datetime(before, &TimeZone::UTC);
        let after_local = utc_ms_to_datetime(sys(), &TimeZone::UTC);
        assert!(before_local <= local && local <= after_local);
        assert_eq!(clock.time_zone(), TimeZone::UTC);
        assert!(live_local_datetime() >= local);
    }

    #[test]
    fn live_monotonic_ms_never_goes_backwards() {
        let clock = BrowserClock::new();
        let mut prev = clock.monotonic_ms();
        for _ in 0..1000 {
            let now = clock.monotonic_ms();
            assert!(now >= prev, "{now} < {prev}");
            prev = now;
        }
        // A counter already ahead of the wall clock (here: advanced by hand) is kept, not
        // replaced by the smaller elapsed time (`fetch_max`, not a store).
        clock.advance_monotonic_ms(3_600_000);
        let ahead = clock.monotonic_ms();
        assert!(ahead >= 3_600_000, "{ahead}");
        assert!(clock.monotonic_ms() >= ahead);
    }

    /// Each reading goes on from the last one by what is given for the two clocks.
    fn readings(steps: &[(i64, f64)]) -> Vec<u64> {
        let mut at = LiveTime {
            utc_ms: 1_796_652_000_000,
            run_ms: 20.0,
        };
        let mut passed = PassedTime::starting(at);
        steps
            .iter()
            .map(|&(wall, run)| {
                at.utc_ms += wall;
                at.run_ms += run;
                passed.until(at)
            })
            .collect()
    }

    #[test]
    fn a_wall_clock_set_back_never_holds_the_time_still_a_sleep_before_or_after_it() {
        const MINUTE: i64 = 60_000;
        const HOUR: i64 = 60 * MINUTE;
        let minute = (MINUTE, 60_000.0);
        // Asleep for eight hours, then the wall clock is set back one hour.
        assert_eq!(
            readings(&[(8 * HOUR, 5.0), minute, (-HOUR, 60_000.0), minute]),
            [
                8 * HOUR,
                8 * HOUR + MINUTE,
                8 * HOUR + 2 * MINUTE,
                8 * HOUR + 3 * MINUTE
            ]
            .map(|ms| ms as u64)
        );
        // Set back first: the sleep after it is still told by the wall clock.
        assert_eq!(
            readings(&[(-HOUR, 60_000.0), (HOUR / 2, 5.0), minute]),
            [MINUTE, 31 * MINUTE, 32 * MINUTE].map(|ms| ms as u64)
        );
    }

    #[test]
    fn asking_often_does_not_make_the_time_run_faster() {
        // Browsers round their clocks: here the wall clock moves with every second reading alone.
        let told = readings(&[(0, 50.0), (100, 50.0)].repeat(100));
        assert_eq!(told.last(), Some(&10_000));
    }

    /// A start only the wall clock can be measured from: the page's own time stands still.
    fn wall_only(utc_ms: i64) -> Mutex<PassedTime> {
        Mutex::new(PassedTime::starting(LiveTime {
            utc_ms,
            run_ms: f64::MAX,
        }))
    }

    #[test]
    fn live_monotonic_ms_holds_when_the_wall_clock_steps_backwards() {
        // A clock started "an hour from now" sees the wall clock an hour behind its start: what
        // a step backwards of the system clock looks like.
        let now = live_utc_ms();
        let stepped_back = BrowserClock {
            fixed: None,
            zone: ZoneSource::Static(TimeZone::UTC),
            runtime_override: Mutex::new(None),
            passed: wall_only(now + 3_600_000),
            monotonic_ms: AtomicU64::new(0),
        };
        assert_eq!(stepped_back.monotonic_ms(), 0);
        stepped_back.advance_monotonic_ms(5_000);
        assert_eq!(
            stepped_back.monotonic_ms(),
            5_000,
            "kept across the step back"
        );
        assert_eq!(stepped_back.monotonic_ms(), 5_000);

        // Elapsed time already counted survives the wall clock jumping back behind it.
        let started_earlier = BrowserClock {
            fixed: None,
            zone: ZoneSource::Static(TimeZone::UTC),
            runtime_override: Mutex::new(None),
            passed: wall_only(now - 60_000),
            monotonic_ms: AtomicU64::new(0),
        };
        let first = started_earlier.monotonic_ms();
        assert!(first >= 60_000, "{first}");
        let rewound = BrowserClock {
            passed: wall_only(now + 60_000),
            ..started_earlier
        };
        assert!(
            rewound.monotonic_ms() >= first,
            "went backwards after a step back"
        );

        // Extreme starts: the subtraction saturates, nothing panics or wraps.
        for start in [i64::MIN, i64::MAX] {
            let clock = BrowserClock {
                fixed: None,
                zone: ZoneSource::Static(TimeZone::UTC),
                runtime_override: Mutex::new(None),
                passed: wall_only(start),
                monotonic_ms: AtomicU64::new(0),
            };
            let a = clock.monotonic_ms();
            assert!(clock.monotonic_ms() >= a);
            if start == i64::MAX {
                assert_eq!(a, 0, "a start far ahead counts as no time passed");
            } else {
                assert_eq!(a, i64::MAX as u64, "saturated, not wrapped to 0");
            }
        }
    }

    #[test]
    fn runtime_fixed_clock_switches_cleanly_between_live_iana_and_fixed_offsets() {
        let clock = BrowserClock::new();
        assert!(!clock.is_fixed());

        // Pin to 2026-07-01T12:00:00Z in Europe/Warsaw (CEST = UTC+2 -> 14:00 local).
        let summer_ms = 1_782_907_200_000_i64;
        clock
            .set_fixed_utc_ms(Some(summer_ms), Some("Europe/Warsaw"))
            .unwrap();
        assert!(clock.is_fixed());
        assert_eq!(clock.now_utc_ms(), summer_ms);
        assert_eq!(clock.now_local(), civil(2026, 7, 1, 14, 0, 0, 0));
        assert_eq!(clock.time_zone().iana_name(), Some("Europe/Warsaw"));

        // Switch in place to a fixed UTC offset (+05:30).
        clock
            .set_fixed_utc_ms(Some(summer_ms), Some("+05:30"))
            .unwrap();
        assert_eq!(clock.now_local(), civil(2026, 7, 1, 17, 30, 0, 0));
        assert_eq!(fixed_minutes(&clock.time_zone()), Some(330));

        // Support UTC-prefixed offsets and Z, and default to UTC when tz_spec is None.
        clock
            .set_fixed_utc_ms(Some(summer_ms), Some("UTC-04:00"))
            .unwrap();
        assert_eq!(clock.now_local(), civil(2026, 7, 1, 8, 0, 0, 0));
        assert_eq!(fixed_minutes(&clock.time_zone()), Some(-240));

        clock
            .set_fixed_utc_ms_f64(Some(summer_ms as f64), None)
            .unwrap();
        assert_eq!(clock.now_local(), civil(2026, 7, 1, 12, 0, 0, 0));
        assert_eq!(clock.time_zone(), TimeZone::UTC);

        // Clearing restores live wall-clock time.
        clock.set_fixed_utc_ms(None, None).unwrap();
        assert!(!clock.is_fixed());
        assert_eq!(clock.time_zone(), TimeZone::UTC);
        assert!(clock.now_utc_ms() > 0);
    }

    #[test]
    fn runtime_fixed_clock_rejects_invalid_inputs_without_mutating_state() {
        let clock = BrowserClock::new();
        let pinned_ms = 1_797_940_800_000_i64; // 2026-12-22T12:00:00Z
        clock
            .set_fixed_utc_ms(Some(pinned_ms), Some("Europe/Warsaw"))
            .unwrap();

        // Invalid f64 values (NaN, infinities, fractional, out of JS safe int range).
        for bad in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1_797_940_800_000.5,
            1e20,
            -1e20,
        ] {
            assert!(
                clock.set_fixed_utc_ms_f64(Some(bad), Some("UTC")).is_err(),
                "expected error for {bad}"
            );
        }

        // Out-of-range i64 timestamps outside jiff::Timestamp bounds.
        for bad_i64 in [
            i64::MIN,
            i64::MAX,
            Timestamp::MIN.as_millisecond() - 1,
            Timestamp::MAX.as_millisecond() + 1,
        ] {
            assert!(
                clock.set_fixed_utc_ms(Some(bad_i64), Some("UTC")).is_err(),
                "expected error for {bad_i64}"
            );
        }

        // Cannot set a timezone without a timestamp.
        assert!(clock.set_fixed_utc_ms(None, Some("Europe/Warsaw")).is_err());

        // Malformed, padded, non-ASCII, over-long, unknown, or out-of-range timezones.
        let long_zone = "A/".repeat(64);
        for bad_tz in [
            "",
            "   ",
            " Europe/Warsaw",
            "Europe/Warsaw ",
            "Europe/Warsaw\n",
            "Europa/Żółw",
            "Invalid/Zone",
            "+24:00",
            "-24:00",
            "+12:60",
            "+1:00",
            "+0100",
            "UTC+abc",
            "Europe/Warsaw\0",
            long_zone.as_str(),
        ] {
            assert!(
                clock
                    .set_fixed_utc_ms(Some(pinned_ms), Some(bad_tz))
                    .is_err(),
                "expected error for timezone {bad_tz:?}"
            );
        }

        // Prior valid pinned state remained completely intact after all rejected calls.
        assert_eq!(clock.now_utc_ms(), pinned_ms);
        assert_eq!(clock.time_zone().iana_name(), Some("Europe/Warsaw"));
    }
}
