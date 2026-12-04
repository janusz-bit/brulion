//! The port of `tests/core/applock/tst_applock.cpp`: when the lock engages — on start, after the
//! background, after idle time, on "Lock now" — and when it does not (off, a short absence,
//! input), the waits after wrong PINs (also across a restart and a clock set back), and the PIN's
//! stored hash (valid PINs only, a wrong one refused, a malformed record matches nothing).

use brulion_applock::*;

const MINUTE: i64 = 60 * 1000;

fn on(background_minutes: i32, idle_minutes: i32, lock_on_start: bool) -> Policy {
    Policy {
        enabled: true,
        background_minutes,
        idle_minutes,
        lock_on_start,
        ..Policy::default()
    }
}

#[test]
fn off_never_locks() {
    let mut s = LockState::new();
    s.started(0);
    assert!(!s.locked());
    s.went_to_background(1000);
    assert!(!s.came_to_foreground(100 * MINUTE));
    assert!(!s.tick(1000 * MINUTE));
    s.lock_now();
    assert!(!s.locked());
    assert_eq!(s.next_deadline(), -1);
}

#[test]
fn locks_on_start() {
    let mut s = LockState::new();
    s.set_policy(on(0, 0, true));
    s.started(0);
    assert!(s.locked());
    s.unlocked(10);
    assert!(!s.locked());
    let mut t = LockState::new();
    t.set_policy(on(0, 0, false));
    t.started(0);
    assert!(!t.locked());
}

#[test]
fn background() {
    let rows = [
        ("at once, a second away", 0, 1000, true),
        ("at once, no time away", 0, 0, true),
        ("5 min, 4:59 away", 5, 5 * MINUTE - 1000, false),
        ("5 min, 5:00 away", 5, 5 * MINUTE, true),
        ("5 min, an hour away", 5, 60 * MINUTE, true),
    ];
    for (name, minutes, away, locks) in rows {
        let mut s = LockState::new();
        s.set_policy(on(minutes, 0, false));
        s.started(0);
        s.went_to_background(10 * MINUTE);
        assert_eq!(s.came_to_foreground(10 * MINUTE + away), locks, "{name}");
        assert_eq!(s.locked(), locks, "{name}");
    }
}

#[test]
fn background_repeats_and_clock_back() {
    let mut s = LockState::new();
    s.set_policy(on(5, 0, false));
    s.started(0);
    // Several "background" events: the first one's time counts.
    s.went_to_background(1000);
    s.went_to_background(4 * MINUTE);
    assert!(s.came_to_foreground(5 * MINUTE + 1000));
    // A foreground without a background before is nothing.
    s.unlocked(6 * MINUTE);
    assert!(!s.came_to_foreground(100 * MINUTE));
    // A monotonic clock that went back (a restore of state): locked, to be safe.
    s.went_to_background(10 * MINUTE);
    assert!(s.came_to_foreground(9 * MINUTE));
}

#[test]
fn idle() {
    let mut s = LockState::new();
    s.set_policy(on(0, 10, false));
    s.started(0);
    assert_eq!(s.next_deadline(), 10 * MINUTE);
    assert!(!s.tick(9 * MINUTE));
    s.activity(9 * MINUTE);
    assert_eq!(s.next_deadline(), 19 * MINUTE);
    assert!(!s.tick(18 * MINUTE));
    assert!(s.tick(19 * MINUTE));
    assert!(s.locked());
    assert_eq!(s.next_deadline(), -1); // locked: nothing due
    s.unlocked(20 * MINUTE);
    assert_eq!(s.next_deadline(), 30 * MINUTE);
    // In the background no idle lock runs (the background's own rule does).
    s.went_to_background(21 * MINUTE);
    assert_eq!(s.next_deadline(), -1);
    assert!(!s.tick(100 * MINUTE));
    // No idle minutes: never.
    let mut n = LockState::new();
    n.set_policy(on(0, 0, false));
    n.started(0);
    assert_eq!(n.next_deadline(), -1);
}

#[test]
fn lock_now_and_unlock() {
    let mut s = LockState::new();
    s.set_policy(on(0, 0, false));
    s.started(0);
    assert!(!s.locked());
    s.lock_now();
    assert!(s.locked());
    // Already locked: coming back does not report a new lock.
    s.went_to_background(1);
    assert!(!s.came_to_foreground(2));
    assert!(s.locked());
    s.unlocked(3);
    assert!(!s.locked());
}

#[test]
fn disable_unlocks() {
    let mut s = LockState::new();
    s.set_policy(on(0, 0, true));
    s.started(0);
    s.failed_attempt(1000);
    assert!(s.locked());
    s.disable();
    assert!(!s.locked());
    assert_eq!(s.attempts().failures, 0);
    // A policy turned off unlocks too.
    s.set_policy(on(0, 0, true));
    s.lock_now();
    let off = Policy {
        enabled: false,
        ..on(0, 0, true)
    };
    s.set_policy(off);
    assert!(!s.locked());
}

#[test]
fn retry_delays() {
    for i in 0..=4 {
        assert_eq!(retry_delay_ms(i), 0);
    }
    assert_eq!(retry_delay_ms(5), 30 * 1000);
    assert_eq!(retry_delay_ms(6), MINUTE);
    assert_eq!(retry_delay_ms(7), 2 * MINUTE);
    assert_eq!(retry_delay_ms(8), 5 * MINUTE);
    assert_eq!(retry_delay_ms(9), 15 * MINUTE);
    assert_eq!(retry_delay_ms(1000), 15 * MINUTE);
    // (Negative counts, a corrupt store: no wait, as the C++.)
    assert_eq!(retry_delay_ms(-3), 0);
    assert_eq!(retry_delay_ms(i32::MAX), 15 * MINUTE);
}

#[test]
fn wrong_pins() {
    let t0: i64 = 1_763_650_000_000; // wall clock, ms
    let mut s = LockState::new();
    s.set_policy(on(0, 0, true));
    s.started(0);
    for i in 0..4 {
        assert!(s.attempt_allowed(t0 + i));
        s.failed_attempt(t0 + i);
    }
    assert!(s.attempt_allowed(t0 + 4)); // the fifth is still free
    s.failed_attempt(t0 + 4);
    assert_eq!(s.retry_at(), t0 + 4 + 30 * 1000);
    assert!(!s.attempt_allowed(t0 + 10 * 1000));
    assert!(s.attempt_allowed(t0 + 4 + 30 * 1000));
    // Kept across a restart: the app stores attempts() and restores them.
    let saved = s.attempts();
    let mut again = LockState::new();
    again.set_policy(on(0, 0, true));
    again.started(0);
    again.restore_attempts(saved);
    assert!(!again.attempt_allowed(t0 + 20 * 1000));
    // A clock set back before the last failure: allowed (no lock-out for good).
    assert!(again.attempt_allowed(t0 - MINUTE));
    // A success forgets them.
    again.unlocked(1);
    assert_eq!(again.attempts().failures, 0);
    assert_eq!(again.retry_at(), 0);
}

#[test]
fn pin_validity() {
    let rows = [
        ("4 digits", "1234", true),
        ("16 digits", "1234567890123456", true),
        ("3 digits", "123", false),
        ("17 digits", "12345678901234567", false),
        ("letters", "12a4", false),
        ("polish", "żółw", false),
        ("arabic-indic digits", "١٢٣٤", false),
        ("space", "12 34", false),
        ("empty", "", false),
    ];
    for (name, pin, valid) in rows {
        assert_eq!(is_valid_pin(pin), valid, "{name}");
        assert_eq!(hash_pin(pin).is_empty(), !valid, "{name}");
    }
}

#[test]
fn pin_hash() {
    let stored = hash_pin("2580");
    assert!(stored.starts_with("pbkdf2-sha512$210000$"));
    assert!(!stored.contains("2580"));
    assert!(verify_pin(&stored, "2580"));
    assert!(!verify_pin(&stored, "2581"));
    assert!(!verify_pin(&stored, "25800"));
    assert!(!verify_pin(&stored, "abcd"));
    assert!(!verify_pin("", "2580"));
    assert!(!verify_pin("garbage", "2580"));
    // Salted: one PIN, two different records.
    assert_ne!(hash_pin("2580"), stored);
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn pin_validity_matches_its_definition(pin in "\\PC{0,20}") {
            let digits = pin.chars().all(|c| c.is_ascii_digit());
            let count = pin.chars().count();
            prop_assert_eq!(is_valid_pin(&pin), digits && (4..=16).contains(&count));
        }

        #[test]
        fn retry_waits_never_shrink(failures in 0i32..100) {
            prop_assert!(retry_delay_ms(failures + 1) >= retry_delay_ms(failures));
        }
    }
}
