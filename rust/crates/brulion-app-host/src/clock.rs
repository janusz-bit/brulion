//! OS wall-clock and monotonic clock implementation for [`brulion_host::Clock`].

#![forbid(unsafe_code)]

use std::time::Instant;

use brulion_host::Clock;
use jiff::Timestamp;
use jiff::tz::TimeZone;

/// OS wall clock and monotonic clock bridging native host time to [`brulion_host::Clock`].
#[derive(Debug, Clone)]
pub struct SystemHostClock {
    started: Instant,
}

impl SystemHostClock {
    /// Creates a new system clock whose monotonic counter starts at zero now.
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl Default for SystemHostClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemHostClock {
    fn now_local(&self) -> jiff::civil::DateTime {
        TimeZone::system().to_datetime(Timestamp::now())
    }

    fn now_utc_ms(&self) -> i64 {
        Timestamp::now().as_millisecond()
    }

    fn monotonic_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_returns_sane_utc_and_monotonic_values() {
        let clock = SystemHostClock::new();
        let utc_ms = clock.now_utc_ms();
        // Year 2020-01-01T00:00:00Z in milliseconds.
        assert!(utc_ms > 1_577_836_800_000, "unexpected UTC ms: {utc_ms}");
        let m1 = clock.monotonic_ms();
        let m2 = clock.monotonic_ms();
        assert!(m2 >= m1, "monotonic clock went backwards: {m1} -> {m2}");
        let local = clock.now_local();
        assert!(local.year() >= 2020, "unexpected local year: {local}");
    }
}
