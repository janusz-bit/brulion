//! The port of `tests/core/applock/tst_applock.cpp`: when the lock engages — on start, after the
//! background, after idle time, on "Lock now" — and when it does not (off, a short absence,
//! input), the waits after wrong PINs (also across a restart; a clock set back never shortens
//! them, nor does one set forward within a run), and the PIN's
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
    s.failed_attempt(1000, 1000);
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
        assert!(s.attempt_allowed(t0 + i, t0 + i));
        s.failed_attempt(t0 + i, t0 + i);
    }
    assert!(s.attempt_allowed(t0 + 4, t0 + 4)); // the fifth is still free
    s.failed_attempt(t0 + 4, t0 + 4);
    assert_eq!(s.retry_at(), t0 + 4 + 30 * 1000);
    assert!(!s.attempt_allowed(t0 + 10 * 1000, t0 + 10 * 1000));
    assert!(s.attempt_allowed(t0 + 4 + 30 * 1000, t0 + 4 + 30 * 1000));
    // Kept across a restart: the app stores attempts() and restores them.
    let saved = s.attempts();
    let mut again = LockState::new();
    again.set_policy(on(0, 0, true));
    again.started(0);
    again.restore_attempts(saved);
    assert!(!again.attempt_allowed(t0 + 20 * 1000, t0 + 20 * 1000));
    // A clock set back before the last failure: still blocked (else setting the clock back
    // before each guess would skip every wait).
    assert!(!again.attempt_allowed(t0 - MINUTE, t0 - MINUTE));
    // A success forgets them.
    again.unlocked(1);
    assert_eq!(again.attempts().failures, 0);
    assert_eq!(again.retry_at(), 0);
}

/// A state with `failures` wrong PINs, the last at wall-clock `at`.
fn failed(failures: i32, at: i64) -> LockState {
    let mut s = LockState::new();
    s.set_policy(on(0, 0, true));
    s.started(0);
    s.restore_attempts(Attempts {
        failures,
        last_failure: at,
    });
    s
}

#[test]
fn clock_set_back_restarts_the_wait() {
    let t0: i64 = 1_763_650_000_000;
    let mut s = failed(5, t0);
    // The clock goes back a minute: blocked, and the anchor moves to the rollback.
    assert!(!s.attempt_allowed(t0 - MINUTE, t0 - MINUTE));
    assert_eq!(s.retry_wait_ms(t0 - MINUTE, t0 - MINUTE), 30_000);
    assert!(s.observe_wall_clock(t0 - MINUTE, t0 - MINUTE));
    assert_eq!(s.attempts().last_failure, t0 - MINUTE);
    assert_eq!(s.retry_at(), t0 - MINUTE + 30_000);
    assert!(!s.observe_wall_clock(t0 - MINUTE, t0 - MINUTE)); // nothing new
    assert!(!s.attempt_allowed(t0 - MINUTE + 29_999, t0 - MINUTE + 29_999));
    assert_eq!(
        s.retry_wait_ms(t0 - MINUTE + 29_999, t0 - MINUTE + 29_999),
        1
    );
    assert!(!s.observe_wall_clock(t0 - MINUTE + 29_999, t0 - MINUTE + 29_999)); // forward: no change
    assert!(s.attempt_allowed(t0 - MINUTE + 30_000, t0 - MINUTE + 30_000));
    assert_eq!(
        s.retry_wait_ms(t0 - MINUTE + 30_000, t0 - MINUTE + 30_000),
        0
    );
    // A guess then counts from its own time.
    s.failed_attempt(t0 - MINUTE + 30_000, t0 - MINUTE + 30_000);
    assert_eq!(s.retry_at(), t0 - MINUTE + 30_000 + MINUTE);
}

#[test]
fn clock_set_back_on_every_tick_never_lets_a_guess_through() {
    let t0: i64 = 1_763_650_000_000;
    let mut s = failed(9, t0); // a 15-minute wait
    // Each second of real time the attacker sets the clock back a minute.
    let mut wall = t0;
    let mut lowest = t0;
    for _ in 0..(20 * 60) {
        wall += 1000 - MINUTE;
        lowest = lowest.min(wall);
        s.observe_wall_clock(wall, wall);
        assert!(!s.attempt_allowed(wall, wall), "allowed at {wall}");
        assert!(s.retry_wait_ms(wall, wall) <= 15 * MINUTE);
    }
    assert_eq!(s.attempts().last_failure, lowest);
    // Once the clock stops going back, the full 15 minutes from the lowest time.
    assert!(!s.attempt_allowed(lowest + 15 * MINUTE - 1, lowest + 15 * MINUTE - 1));
    assert!(s.attempt_allowed(lowest + 15 * MINUTE, lowest + 15 * MINUTE));
}

#[test]
fn clock_set_back_survives_a_restart() {
    let t0: i64 = 1_763_650_000_000;
    let mut s = failed(6, t0); // a 1-minute wait
    let back = t0 - 3 * MINUTE;
    assert!(s.observe_wall_clock(back, back));
    let saved = s.attempts();
    assert_eq!(
        saved,
        Attempts {
            failures: 6,
            last_failure: back
        }
    );
    // The app restarts with the clock still set back: the stored anchor holds.
    let mut again = failed(0, 0);
    again.restore_attempts(saved);
    assert!(!again.observe_wall_clock(back + 10_000, back + 10_000));
    assert!(!again.attempt_allowed(back + 10_000, back + 10_000));
    assert_eq!(again.retry_wait_ms(back + 10_000, back + 10_000), 50_000);
    assert!(again.attempt_allowed(back + MINUTE, back + MINUTE));
    // Had the anchor not been stored, the old one only makes the wait longer, never shorter.
    let mut unsaved = failed(6, t0);
    assert!(unsaved.observe_wall_clock(back + 10_000, back + 10_000));
    assert!(!unsaved.attempt_allowed(back + MINUTE, back + MINUTE));
    assert!(unsaved.attempt_allowed(back + 10_000 + MINUTE, back + 10_000 + MINUTE));
}

#[test]
fn clock_set_back_without_a_wait_changes_nothing() {
    let t0: i64 = 1_763_650_000_000;
    for failures in [-3, 0, 1, 4] {
        let mut s = failed(failures, t0);
        assert!(
            !s.observe_wall_clock(t0 - MINUTE, t0 - MINUTE),
            "{failures}"
        );
        assert_eq!(s.attempts().last_failure, t0, "{failures}");
        assert!(s.attempt_allowed(t0 - MINUTE, t0 - MINUTE), "{failures}");
        assert!(s.attempt_allowed(i64::MIN, i64::MIN), "{failures}");
        assert_eq!(s.retry_at(), 0, "{failures}");
        assert_eq!(s.retry_wait_ms(t0 - MINUTE, t0 - MINUTE), 0, "{failures}");
    }
}

#[test]
fn extreme_wall_times() {
    // An anchor at the end of time: the wait saturates instead of overflowing.
    let mut s = failed(5, i64::MAX);
    assert_eq!(s.retry_at(), i64::MAX);
    assert!(!s.attempt_allowed(i64::MAX - 1, i64::MAX - 1));
    assert!(s.attempt_allowed(i64::MAX, i64::MAX));
    assert_eq!(s.retry_wait_ms(0, 0), 30_000);
    assert!(s.observe_wall_clock(0, 0));
    assert!(!s.attempt_allowed(29_999, 29_999));
    assert!(s.attempt_allowed(30_000, 30_000));
    // A clock at the start of time.
    assert!(s.observe_wall_clock(i64::MIN, i64::MIN));
    assert_eq!(s.retry_at(), i64::MIN + 30_000);
    assert!(!s.attempt_allowed(i64::MIN, i64::MIN));
    assert_eq!(s.retry_wait_ms(i64::MIN, i64::MIN), 30_000);
    assert!(s.attempt_allowed(i64::MIN + 30_000, i64::MIN + 30_000));
    // Negative and zero times: a wait ending exactly at 0 is not "no wait".
    let mut s = failed(5, -30_000);
    assert_eq!(s.retry_at(), 0);
    assert!(!s.attempt_allowed(-1, -1));
    assert_eq!(s.retry_wait_ms(-1, -1), 1);
    assert!(s.attempt_allowed(0, 0));
    assert!(s.observe_wall_clock(-40_000, -40_000));
    assert!(!s.attempt_allowed(-10_001, -10_001));
    assert!(s.attempt_allowed(-10_000, -10_000));
    // Guesses at the extremes.
    let mut s = failed(4, 0);
    s.failed_attempt(i64::MIN, i64::MIN);
    assert!(!s.attempt_allowed(i64::MIN + 29_999, i64::MIN + 29_999));
    assert!(s.attempt_allowed(i64::MIN + 30_000, i64::MIN + 30_000));
    s.failed_attempt(i64::MAX, i64::MAX);
    assert!(!s.attempt_allowed(i64::MAX - 1, i64::MAX - 1));
    assert!(s.observe_wall_clock(i64::MAX - 1, i64::MAX - 1));
    // (The end of the wait saturates at the end of time.)
    assert_eq!(s.retry_at(), i64::MAX);
    assert_eq!(s.retry_wait_ms(i64::MAX - 1, i64::MAX - 1), 1);
    assert!(s.observe_wall_clock(0, 0));
    assert_eq!(s.retry_wait_ms(0, 0), MINUTE);
}

#[test]
fn clock_set_forward_does_not_end_the_wait() {
    let t0: i64 = 1_763_650_000_000; // wall clock
    let m0: i64 = 12_345; // monotonic clock
    let mut s = failed(4, t0 - MINUTE);
    s.failed_attempt(t0, m0); // the fifth: 30 s
    // The wall clock jumps ahead, real time does not: still the full wait.
    for jump in [30_000, MINUTE, 15 * MINUTE, 400 * 24 * 60 * MINUTE] {
        assert!(!s.observe_wall_clock(t0 + jump, m0), "{jump}");
        assert!(!s.attempt_allowed(t0 + jump, m0), "{jump}");
        assert_eq!(s.retry_wait_ms(t0 + jump, m0), 30_000, "{jump}");
    }
    assert!(!s.attempt_allowed(i64::MAX, m0));
    // (The wall-clock time alone says the wait is over.)
    assert_eq!(s.retry_at(), t0 + 30_000);
    // Real time passes: the longer of the two waits counts.
    assert_eq!(s.retry_wait_ms(t0 + 10_000, m0 + 20_000), 20_000);
    assert_eq!(s.retry_wait_ms(t0 + 20_000, m0 + 10_000), 20_000);
    assert!(!s.attempt_allowed(t0 + 15 * MINUTE, m0 + 29_999));
    assert_eq!(s.retry_wait_ms(t0 + 15 * MINUTE, m0 + 29_999), 1);
    assert!(s.attempt_allowed(t0 + 15 * MINUTE, m0 + 30_000));
    assert!(!s.attempt_allowed(t0 + 29_999, m0 + 30_000));
    assert!(s.attempt_allowed(t0 + 30_000, m0 + 30_000));
    // The next wrong PIN counts from its own times on both clocks.
    s.failed_attempt(t0 + 15 * MINUTE, m0 + 30_000);
    assert!(!s.attempt_allowed(t0 + 30 * MINUTE, m0 + 30_000 + MINUTE - 1));
    assert!(s.attempt_allowed(t0 + 30 * MINUTE, m0 + 30_000 + MINUTE));
    // A success forgets both.
    s.unlocked(0);
    assert!(s.attempt_allowed(i64::MIN, i64::MIN));
}

#[test]
fn clock_set_forward_before_every_guess_never_shortens_a_wait() {
    // The attacker sets the wall clock forward by the current wait before every guess.
    let mut s = failed(0, 0);
    let mut wall: i64 = 1_763_650_000_000;
    let mut mono: i64 = 0;
    let mut checked = 0;
    for _ in 0..10_000 {
        wall += retry_delay_ms(s.attempts().failures);
        mono += 1; // a millisecond of real time per guess
        s.observe_wall_clock(wall, mono);
        if s.attempt_allowed(wall, mono) {
            s.failed_attempt(wall, mono);
            checked += 1;
        }
    }
    // Five free guesses; the sixth needs 30 s of real time.
    assert_eq!(checked, 5);
    assert_eq!(s.retry_wait_ms(wall, mono), 30_000 - (mono - 5));
}

#[test]
fn restart_forgets_the_monotonic_anchor_but_a_reload_does_not() {
    let t0: i64 = 1_763_650_000_000;
    let mut s = failed(4, t0);
    s.failed_attempt(t0, 1_000);
    // Loading the stored attempts again in the same run (a notebook mounted again): the real
    // time of the wrong PIN still counts.
    s.restore_attempts(s.attempts());
    assert!(!s.attempt_allowed(t0 + 30_000, 1_000));
    // A new run (a restart): only the stored wall-clock anchor is known.
    let mut again = failed(0, 0);
    again.restore_attempts(s.attempts());
    assert!(!again.attempt_allowed(t0 + 29_999, 0));
    assert!(again.attempt_allowed(t0 + 30_000, 0));
    // A right current PIN (asked for before a change of the lock) forgets the wrong ones.
    s.reset_attempts();
    assert_eq!(s.attempts(), Attempts::default());
    assert!(s.attempt_allowed(t0, 1_000));
    assert!(s.locked(), "forgetting the wrong PINs does not unlock");
}

#[test]
fn monotonic_clock_going_back_is_bounded() {
    let t0: i64 = 1_763_650_000_000;
    let mut s = failed(4, t0);
    s.failed_attempt(t0, 50 * MINUTE);
    // A host whose monotonic clock restarted near 0: the wait starts again from there, at most
    // one delay, never stuck until the old anchor comes back.
    assert!(!s.observe_wall_clock(t0 + MINUTE, 10));
    assert!(!s.attempt_allowed(t0 + MINUTE, 10 + 29_999));
    assert!(s.attempt_allowed(t0 + MINUTE, 10 + 30_000));
    // Without a wait nothing moves.
    let mut free = failed(0, 0);
    free.failed_attempt(t0, 50 * MINUTE);
    assert!(!free.observe_wall_clock(t0, 0));
    assert!(free.attempt_allowed(t0, 0));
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

        /// Real time only goes forward; the wall clock follows it but may be set back any
        /// number of times by any amount (an attacker before each guess, or a broken clock).
        /// Whatever the order, a wrong PIN while a wait runs is never let through less than the
        /// full delay of real time after the previous one, the wait shown never exceeds the
        /// delay, and a restart (stored and restored attempts) changes nothing.
        #[test]
        fn clock_set_back_never_shortens_a_wait(
            start in -1_000_000_000_000i64..4_000_000_000_000,
            ops in prop::collection::vec(
                prop_oneof![
                    (0i64..20 * MINUTE).prop_map(Op::Wait),
                    (1i64..400 * 24 * 60 * MINUTE).prop_map(Op::SetBack),
                    Just(Op::Guess),
                    Just(Op::Restart),
                ],
                1..200,
            ),
        ) {
            let mut s = LockState::new();
            s.set_policy(on(0, 0, true));
            s.started(0);
            let mut real: i64 = 0;
            let mut wall = start;
            let mut last_guess_real: Option<i64> = None;
            for op in ops {
                match op {
                    Op::Wait(dt) => {
                        real += dt;
                        wall += dt;
                    }
                    Op::SetBack(k) => wall -= k,
                    Op::Restart => {
                        let saved = s.attempts();
                        s = LockState::new();
                        s.set_policy(on(0, 0, true));
                        s.started(0);
                        s.restore_attempts(saved);
                    }
                    Op::Guess => {
                        let before = s.attempts();
                        s.observe_wall_clock(wall, real);
                        prop_assert!(s.attempts().last_failure <= before.last_failure);
                        prop_assert_eq!(s.attempts().failures, before.failures);
                        let delay = retry_delay_ms(s.attempts().failures);
                        let wait = s.retry_wait_ms(wall, real);
                        prop_assert!((0..=delay).contains(&wait));
                        let allowed = s.attempt_allowed(wall, real);
                        prop_assert_eq!(allowed, wait == 0);
                        if allowed {
                            if let Some(prev) = last_guess_real {
                                prop_assert!(
                                    real - prev >= delay,
                                    "a guess {} ms after the last, the wait is {}",
                                    real - prev,
                                    delay
                                );
                            }
                            s.failed_attempt(wall, real);
                            last_guess_real = Some(real);
                        }
                    }
                }
            }
        }

        /// Real time and the wall clock move together, but the wall clock may also be set
        /// forward or back by any amount at any time, and the app may restart. Within one run a
        /// wrong PIN while a wait runs is never let through before the full delay of real time
        /// since the previous one; the wait shown is never more than the delay, and is the
        /// longer of the wall-clock and the real-time wait.
        #[test]
        fn clock_set_forward_never_shortens_a_wait_within_a_run(
            start in -1_000_000_000_000i64..4_000_000_000_000,
            ops in prop::collection::vec(
                prop_oneof![
                    (0i64..20 * MINUTE).prop_map(ClockOp::Wait),
                    (1i64..400 * 24 * 60 * MINUTE).prop_map(ClockOp::SetForward),
                    (1i64..400 * 24 * 60 * MINUTE).prop_map(ClockOp::SetBack),
                    Just(ClockOp::Guess),
                    Just(ClockOp::Restart),
                ],
                1..200,
            ),
        ) {
            let mut s = LockState::new();
            s.set_policy(on(0, 0, true));
            s.started(0);
            let mut real: i64 = 0;
            let mut wall = start;
            // Real time of the previous checked guess in this run.
            let mut last_guess_real: Option<i64> = None;
            for op in ops {
                match op {
                    ClockOp::Wait(dt) => {
                        real += dt;
                        wall += dt;
                    }
                    ClockOp::SetForward(k) => wall += k,
                    ClockOp::SetBack(k) => wall -= k,
                    ClockOp::Restart => {
                        let saved = s.attempts();
                        s = LockState::new();
                        s.set_policy(on(0, 0, true));
                        s.started(real);
                        s.restore_attempts(saved);
                        last_guess_real = None;
                    }
                    ClockOp::Guess => {
                        s.observe_wall_clock(wall, real);
                        let delay = retry_delay_ms(s.attempts().failures);
                        let wait = s.retry_wait_ms(wall, real);
                        prop_assert!((0..=delay).contains(&wait));
                        let allowed = s.attempt_allowed(wall, real);
                        prop_assert_eq!(allowed, wait == 0);
                        if let Some(prev) = last_guess_real {
                            // The real-time part of the wait alone.
                            let real_wait = (prev + delay - real).clamp(0, delay);
                            prop_assert!(wait >= real_wait);
                            if allowed {
                                prop_assert!(
                                    real - prev >= delay,
                                    "a guess {} ms after the last, the wait is {}",
                                    real - prev,
                                    delay
                                );
                            }
                        }
                        if allowed {
                            s.failed_attempt(wall, real);
                            last_guess_real = Some(real);
                        }
                    }
                }
            }
        }

        /// Without observing the clock at all, a time before the anchor is never allowed while
        /// a wait runs, and observing never moves the anchor forward.
        #[test]
        fn attempt_allowed_alone_never_ends_a_wait_early(
            failures in 0i32..20,
            anchor in any::<i64>(),
            now in any::<i64>(),
        ) {
            let mut s = LockState::new();
            s.restore_attempts(Attempts { failures, last_failure: anchor });
            let delay = retry_delay_ms(failures);
            prop_assert_eq!(
                s.attempt_allowed(now, now),
                delay == 0 || i128::from(now) >= i128::from(anchor) + i128::from(delay)
            );
            let changed = s.observe_wall_clock(now, now);
            prop_assert_eq!(changed, delay > 0 && now < anchor);
            prop_assert_eq!(s.attempts().last_failure, if changed { now } else { anchor });
            if delay > 0 && now < anchor {
                prop_assert!(!s.attempt_allowed(now, now));
            }
        }
    }

    #[derive(Clone, Debug)]
    enum ClockOp {
        Wait(i64),
        SetForward(i64),
        SetBack(i64),
        Guess,
        Restart,
    }

    #[derive(Clone, Debug)]
    enum Op {
        Wait(i64),
        SetBack(i64),
        Guess,
        Restart,
    }
}
