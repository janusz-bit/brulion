//! Comprehensive tests for [`AppLockController`]: defaults (desktop vs mobile), PIN validation,
//! setting/changing/disabling PIN, synchronous and deferred PIN verification, escalating wrong-PIN
//! lockouts persisting across restarts, clock rollback handling, background and idle lock
//! timeouts, input activity reset, device authentication (available, unavailable, revoked),
//! secure window privacy flag, and notification/widget hiding.

use brulion_app_settings::{
    AppLockController, AppLockEvent, AppSettings, DEFAULT_DESKTOP_BACKGROUND_MINUTES,
    DEFAULT_MOBILE_BACKGROUND_MINUTES, KEY_LOCK_FAILURES, KEY_LOCK_LAST_FAILURE, MemoryLockHost,
    SharedEnv, SharedSecrets, SharedSettings,
};

const MINUTE: i64 = 60 * 1000;

fn setup() -> (
    SharedSettings,
    SharedSecrets,
    SharedEnv,
    AppSettings,
    MemoryLockHost,
) {
    let store = SharedSettings::new();
    let secrets = SharedSecrets::default();
    let env = SharedEnv::new();
    let settings = AppSettings::new(
        Box::new(store.clone()),
        Box::new(secrets.clone()),
        Box::new(env.clone()),
    );
    let host = MemoryLockHost::new();
    (store, secrets, env, settings, host)
}

#[test]
fn defaults_desktop_and_mobile() {
    let (_, _, _, settings, mut host) = setup();
    let mut lock = AppLockController::new();
    lock.init(&settings, &mut host);

    assert!(!lock.enabled(&settings));
    assert_eq!(lock.method(&settings), "none");
    assert!(!lock.has_pin(&settings));
    assert!(!lock.locked());
    assert!(lock.lock_on_start(&settings));
    assert_eq!(
        lock.background_minutes(&settings, &host),
        DEFAULT_DESKTOP_BACKGROUND_MINUTES
    );
    assert_eq!(lock.idle_minutes(&settings), 0);
    assert_eq!(lock.secure_window(&settings), "whileLocked");
    assert!(lock.hide_notification_text(&settings));
    assert!(lock.hide_widgets(&settings));
    assert!(!lock.hides_widgets(&settings));
    assert!(!lock.hides_notification_text(&settings));
    assert_eq!(lock.retry_seconds(&host), 0);
    assert_eq!(lock.failures(), 0);
    assert!(!lock.checking());
    assert_eq!(host.last_secure_window(), Some((false, false)));

    host.mobile = true;
    assert_eq!(
        lock.background_minutes(&settings, &host),
        DEFAULT_MOBILE_BACKGROUND_MINUTES
    );
}

#[test]
fn pin_validation_set_change_and_turn_off() {
    let (_, _, _, mut settings, mut host) = setup();
    let mut lock = AppLockController::new();
    lock.init(&settings, &mut host);

    assert!(!AppLockController::valid_pin("123"));
    assert!(AppLockController::valid_pin("1234"));
    assert!(AppLockController::valid_pin("1234567890123456"));
    assert!(!AppLockController::valid_pin("12345678901234567"));
    assert!(!AppLockController::valid_pin("12ab"));

    let bad = lock.set_pin(&mut settings, &mut host, "", "12");
    assert!(!bad.ok);
    assert_eq!(bad.error, "A PIN is 4 to 16 digits.");

    let ok = lock.set_pin(&mut settings, &mut host, "", "2468");
    assert!(ok.ok);
    assert!(lock.enabled(&settings));
    assert_eq!(lock.method(&settings), "pin");
    assert!(lock.has_pin(&settings));
    assert!(lock.hides_widgets(&settings));
    assert!(lock.hides_notification_text(&settings));

    // Changing PIN requires the current PIN.
    let wrong = lock.set_pin(&mut settings, &mut host, "0000", "1357");
    assert!(!wrong.ok);
    assert_eq!(wrong.error, "The current PIN is wrong.");

    let changed = lock.set_pin(&mut settings, &mut host, "2468", "1357");
    assert!(changed.ok);

    // Turning off requires the current PIN.
    let wrong_off = lock.turn_off(&mut settings, &mut host, "2468");
    assert!(!wrong_off.ok);
    assert_eq!(wrong_off.error, "The current PIN is wrong.");

    let off = lock.turn_off(&mut settings, &mut host, "1357");
    assert!(off.ok);
    assert!(!lock.enabled(&settings));
    assert_eq!(lock.method(&settings), "none");
    assert!(!lock.has_pin(&settings));
    assert!(!lock.locked());
}

#[test]
fn lock_on_start_and_sync_and_deferred_unlock() {
    let (store, secrets, env, mut settings, mut host) = setup();
    {
        let mut lock = AppLockController::new();
        lock.init(&settings, &mut host);
        assert!(lock.set_pin(&mut settings, &mut host, "", "4242").ok);
    }

    // Restart with lockOnStart = true (default): starts locked.
    let mut settings2 = AppSettings::new(
        Box::new(store.clone()),
        Box::new(secrets.clone()),
        Box::new(env.clone()),
    );
    let mut lock2 = AppLockController::new();
    lock2.init(&settings2, &mut host);
    assert!(lock2.locked());
    assert_eq!(host.last_secure_window(), Some((true, true)));
    let _ = lock2.take_events();

    // Deferred (non-synchronous) unlock emits VerifyPin job.
    lock2.unlock(&mut settings2, &mut host, "4242");
    assert!(lock2.checking());
    let events = lock2.take_events();
    let job = events
        .iter()
        .find_map(|e| match e {
            AppLockEvent::VerifyPin(job) => Some(job.clone()),
            _ => None,
        })
        .expect("VerifyPin event");
    let verified = job.verify();
    assert!(verified);
    lock2.finish_pin_check(&mut settings2, &mut host, verified);
    assert!(!lock2.checking());
    assert!(!lock2.locked());
    assert!(lock2.take_events().contains(&AppLockEvent::UnlockFinished {
        ok: true,
        error: String::new(),
    }));
    assert_eq!(host.last_secure_window(), Some((false, true)));

    // Synchronous unlock mode.
    lock2.set_synchronous(true);
    lock2.lock_now(&settings2, &mut host);
    assert!(lock2.locked());
    let _ = lock2.take_events();
    lock2.unlock(&mut settings2, &mut host, "4242");
    assert!(!lock2.locked());
    assert!(lock2.take_events().contains(&AppLockEvent::UnlockFinished {
        ok: true,
        error: String::new(),
    }));
}

#[test]
fn wrong_pin_backoff_persists_across_restart() {
    let (store, secrets, env, mut settings, mut host) = setup();
    let mut lock = AppLockController::new();
    lock.set_synchronous(true);
    lock.init(&settings, &mut host);
    assert!(lock.set_pin(&mut settings, &mut host, "", "9876").ok);
    lock.lock_now(&settings, &mut host);

    // First 4 wrong attempts: no wait.
    for attempt in 1..=4 {
        let _ = lock.take_events();
        lock.unlock(&mut settings, &mut host, "0000");
        assert_eq!(lock.failures(), attempt);
        assert_eq!(lock.retry_seconds(&host), 0);
        assert!(lock.take_events().contains(&AppLockEvent::UnlockFinished {
            ok: false,
            error: "Wrong PIN.".to_owned(),
        }));
    }

    // 5th wrong attempt triggers a 30-second wait.
    let _ = lock.take_events();
    lock.unlock(&mut settings, &mut host, "0000");
    assert_eq!(lock.failures(), 5);
    assert_eq!(lock.retry_seconds(&host), 30);
    assert!(lock.take_events().contains(&AppLockEvent::UnlockFinished {
        ok: false,
        error: "Wrong PIN. Try again in 30 second(s).".to_owned(),
    }));

    // Restarting preserves failures and wait time.
    let mut settings2 = AppSettings::new(Box::new(store), Box::new(secrets), Box::new(env));
    let mut lock2 = AppLockController::new();
    lock2.set_synchronous(true);
    lock2.init(&settings2, &mut host);
    assert!(lock2.locked());
    assert_eq!(lock2.failures(), 5);
    assert_eq!(lock2.retry_seconds(&host), 30);

    // Trying during the wait is rejected without changing failures.
    let _ = lock2.take_events();
    lock2.unlock(&mut settings2, &mut host, "9876");
    assert_eq!(lock2.failures(), 5);
    assert!(lock2.locked());
    assert!(lock2.take_events().contains(&AppLockEvent::UnlockFinished {
        ok: false,
        error: "Too many wrong PINs. Try again in 30 second(s).".to_owned(),
    }));

    // After 30 seconds, the correct PIN unlocks and resets failures.
    host.advance(30 * 1000);
    assert_eq!(lock2.retry_seconds(&host), 0);
    let _ = lock2.take_events();
    lock2.unlock(&mut settings2, &mut host, "9876");
    assert!(!lock2.locked());
    assert_eq!(lock2.failures(), 0);
}

#[test]
fn clock_set_back_does_not_skip_the_wrong_pin_wait() {
    let (store, secrets, env, mut settings, mut host) = setup();
    let mut lock = AppLockController::new();
    lock.set_synchronous(true);
    lock.init(&settings, &mut host);
    assert!(lock.set_pin(&mut settings, &mut host, "", "9876").ok);
    lock.lock_now(&settings, &mut host);
    for _ in 0..5 {
        lock.unlock(&mut settings, &mut host, "0000");
    }
    assert_eq!(lock.failures(), 5);
    let t0 = host.wall;

    // The clock is set back a minute: even the right PIN is refused, the wait starts again.
    host.wall = t0 - MINUTE;
    assert_eq!(lock.retry_seconds(&host), 30);
    let _ = lock.take_events();
    lock.unlock(&mut settings, &mut host, "9876");
    assert!(lock.locked());
    assert_eq!(lock.failures(), 5);
    assert!(lock.take_events().contains(&AppLockEvent::UnlockFinished {
        ok: false,
        error: "Too many wrong PINs. Try again in 30 second(s).".to_owned(),
    }));
    // The moved anchor is stored at once.
    assert_eq!(settings.value_i64(KEY_LOCK_LAST_FAILURE, 0), t0 - MINUTE);
    assert_eq!(settings.value_i64(KEY_LOCK_FAILURES, 0), 5);

    // Set back again on every try: never let through.
    for _ in 0..20 {
        host.advance(20_000);
        host.wall -= MINUTE;
        lock.unlock(&mut settings, &mut host, "9876");
        assert!(lock.locked());
        assert!(lock.retry_seconds(&host) <= 30);
    }
    let lowest = host.wall;
    assert_eq!(settings.value_i64(KEY_LOCK_LAST_FAILURE, 0), lowest);

    // A restart with the clock still set back keeps the stored anchor.
    let mut settings2 = AppSettings::new(Box::new(store), Box::new(secrets), Box::new(env));
    let mut lock2 = AppLockController::new();
    lock2.set_synchronous(true);
    lock2.init(&settings2, &mut host);
    host.advance(29_999);
    assert_eq!(lock2.retry_seconds(&host), 1);
    lock2.unlock(&mut settings2, &mut host, "9876");
    assert!(lock2.locked());
    host.advance(1);
    assert_eq!(lock2.retry_seconds(&host), 0);
    lock2.unlock(&mut settings2, &mut host, "9876");
    assert!(!lock2.locked());
    assert_eq!(lock2.failures(), 0);
}

#[test]
fn background_and_idle_timeouts_and_secure_window() {
    let (_, _, _, mut settings, mut host) = setup();
    let mut lock = AppLockController::new();
    lock.set_synchronous(true);
    lock.init(&settings, &mut host);
    assert!(lock.set_pin(&mut settings, &mut host, "", "1111").ok);

    // Clamping background & idle minutes.
    lock.set_background_minutes(&mut settings, &mut host, 5);
    assert_eq!(lock.background_minutes(&settings, &host), 5);
    lock.set_background_minutes(&mut settings, &mut host, 9999);
    assert_eq!(lock.background_minutes(&settings, &host), 24 * 60);
    lock.set_background_minutes(&mut settings, &mut host, 5);

    // Leaving to background makes window secure immediately.
    lock.application_active_changed(&settings, &mut host, false);
    assert_eq!(host.last_secure_window(), Some((true, true)));
    // Returning after 4 minutes does not lock.
    host.advance(4 * MINUTE);
    lock.application_active_changed(&settings, &mut host, true);
    assert!(!lock.locked());
    assert_eq!(host.last_secure_window(), Some((false, true)));

    // Returning after 5 minutes locks.
    lock.application_active_changed(&settings, &mut host, false);
    host.advance(5 * MINUTE);
    lock.application_active_changed(&settings, &mut host, true);
    assert!(lock.locked());
    lock.unlock(&mut settings, &mut host, "1111");
    assert!(!lock.locked());

    // Idle lock enables WatchInput and schedules tick.
    let _ = lock.take_events();
    lock.set_idle_minutes(&mut settings, &mut host, 2);
    let events = lock.take_events();
    assert!(events.contains(&AppLockEvent::WatchInput(true)));
    assert!(events.contains(&AppLockEvent::ScheduleTick(60_000)));

    // Activity after 1 minute pushes the deadline out.
    host.advance(MINUTE);
    lock.on_input_activity(&host);
    host.advance(MINUTE);
    lock.on_tick(&settings, &mut host);
    assert!(!lock.locked());

    // After another full minute without activity, tick locks the app.
    host.advance(MINUTE);
    lock.on_tick(&settings, &mut host);
    assert!(lock.locked());

    // secureWindow = "always" keeps the window secure even when unlocked in foreground.
    lock.unlock(&mut settings, &mut host, "1111");
    assert_eq!(host.last_secure_window(), Some((false, true)));
    lock.set_secure_window(&mut settings, &mut host, "always");
    assert_eq!(lock.secure_window(&settings), "always");
    assert_eq!(host.last_secure_window(), Some((true, true)));
    lock.set_secure_window(&mut settings, &mut host, "invalid");
    assert_eq!(lock.secure_window(&settings), "whileLocked");
    assert_eq!(host.last_secure_window(), Some((false, true)));

    // Hide toggles.
    lock.set_hide_notification_text(&mut settings, false);
    assert!(!lock.hides_notification_text(&settings));
    lock.set_hide_widgets(&mut settings, false);
    assert!(!lock.hides_widgets(&settings));
}

#[test]
fn device_authentication_flow_and_revocation() {
    let (_, _, _, mut settings, mut host) = setup();
    let mut lock = AppLockController::new();
    lock.init(&settings, &mut host);

    // Unavailable device auth is refused.
    let refused = lock.use_device(&mut settings, &mut host, "");
    assert!(!refused.ok);
    assert!(refused.error.contains("no screen lock"));

    // Enable device auth when available.
    host.device_auth_available = true;
    assert!(lock.use_device(&mut settings, &mut host, "").ok);
    assert!(lock.enabled(&settings));
    assert_eq!(lock.method(&settings), "device");

    lock.lock_now(&settings, &mut host);
    assert!(lock.locked());
    let _ = lock.take_events();
    lock.unlock_with_device(&mut settings, &mut host);
    assert_eq!(host.auth_prompts.len(), 1);
    assert_eq!(host.auth_prompts[0].title, "Unlock Brulion");
    assert_eq!(host.auth_prompts[0].subtitle, "Your notes are locked.");
    assert_eq!(host.auth_prompts[0].cancel, "Cancel");

    // Host reports success.
    lock.on_device_auth_finished(&mut settings, &mut host, true, "");
    assert!(!lock.locked());
    assert!(lock.take_events().contains(&AppLockEvent::UnlockFinished {
        ok: true,
        error: String::new(),
    }));

    // If screen lock was removed on the phone while locked, Brulion unlocks with a notice.
    lock.lock_now(&settings, &mut host);
    host.device_auth_available = false;
    let _ = lock.take_events();
    lock.unlock_with_device(&mut settings, &mut host);
    assert!(!lock.locked());
    let finished = lock.take_events();
    assert!(finished.iter().any(|e| matches!(
        e,
        AppLockEvent::UnlockFinished { ok: true, error } if error.contains("no screen lock any more")
    )));

    // Prompt failure reports error and stays locked.
    host.device_auth_available = true;
    host.device_auth_accepts_request = false;
    lock.lock_now(&settings, &mut host);
    let _ = lock.take_events();
    lock.unlock_with_device(&mut settings, &mut host);
    assert!(lock.locked());
    assert!(lock.take_events().contains(&AppLockEvent::UnlockFinished {
        ok: false,
        error: "The phone's unlock could not be shown.".to_owned(),
    }));
}

/// A controller with PIN `9876`, locked, after five wrong PINs (a 30-second wait).
fn five_wrong(settings: &mut AppSettings, host: &mut MemoryLockHost) -> AppLockController {
    let mut lock = AppLockController::new();
    lock.set_synchronous(true);
    lock.init(settings, host);
    assert!(lock.set_pin(settings, host, "", "9876").ok);
    lock.lock_now(settings, host);
    for _ in 0..5 {
        lock.unlock(settings, host, "0000");
    }
    assert_eq!(lock.failures(), 5);
    lock
}

#[test]
fn clock_set_forward_does_not_skip_the_wrong_pin_wait() {
    let (store, secrets, env, mut settings, mut host) = setup();
    let mut lock = five_wrong(&mut settings, &mut host);

    // The wall clock jumps 30 s (then a whole day) ahead, real time does not move: still waiting.
    for jump in [30_000, 24 * 60 * MINUTE] {
        host.wall += jump;
        assert_eq!(lock.retry_seconds(&host), 30, "jump {jump}");
        let _ = lock.take_events();
        lock.unlock(&mut settings, &mut host, "9876");
        assert!(lock.locked(), "jump {jump}");
        assert_eq!(lock.failures(), 5);
        assert!(lock.take_events().contains(&AppLockEvent::UnlockFinished {
            ok: false,
            error: "Too many wrong PINs. Try again in 30 second(s).".to_owned(),
        }));
    }

    // Brute force with the clock set forward by the current wait before each guess, real time
    // standing still: nothing past the fifth guess is even checked.
    for guess in 0..100 {
        host.wall += 15 * MINUTE;
        lock.unlock(&mut settings, &mut host, &format!("{:04}", 1000 + guess));
        assert_eq!(lock.failures(), 5);
        assert!(lock.locked());
    }

    // Real time passes: 29.999 s is not enough, 30 s is.
    host.monotonic += 29_999;
    assert_eq!(lock.retry_seconds(&host), 1);
    lock.unlock(&mut settings, &mut host, "9876");
    assert!(lock.locked());
    host.monotonic += 1;
    assert_eq!(lock.retry_seconds(&host), 0);

    // A restart forgets the real-time anchor: the stored wall-clock anchor decides alone.
    let mut settings2 = AppSettings::new(Box::new(store), Box::new(secrets), Box::new(env));
    let mut lock2 = AppLockController::new();
    lock2.set_synchronous(true);
    lock2.init(&settings2, &mut host);
    assert_eq!(lock2.failures(), 5);
    assert_eq!(lock2.retry_seconds(&host), 0);
    lock2.unlock(&mut settings2, &mut host, "9876");
    assert!(!lock2.locked());
    assert_eq!(lock2.failures(), 0);
}

/// What a current-PIN check looks like to the three PIN-guarded calls.
#[derive(Clone, Copy, Debug)]
enum Guarded {
    SetPin,
    UseDevice,
    TurnOff,
}

fn guarded(
    which: Guarded,
    lock: &mut AppLockController,
    settings: &mut AppSettings,
    host: &mut MemoryLockHost,
    current: &str,
) -> brulion_app_settings::LockResult {
    match which {
        Guarded::SetPin => lock.set_pin(settings, host, current, "1357"),
        Guarded::UseDevice => lock.use_device(settings, host, current),
        Guarded::TurnOff => lock.turn_off(settings, host, current),
    }
}

/// An unlocked controller with PIN `2468` (and a device check available).
fn unlocked_with_pin(settings: &mut AppSettings, host: &mut MemoryLockHost) -> AppLockController {
    host.device_auth_available = true;
    let mut lock = AppLockController::new();
    lock.set_synchronous(true);
    lock.init(settings, host);
    assert!(lock.set_pin(settings, host, "", "2468").ok);
    assert!(!lock.locked());
    lock
}

#[test]
fn current_pin_checks_are_throttled_counted_and_stored() {
    let overlong = "1".repeat(4096);
    let wrong_pins = [
        "0000",
        "",
        "żółć",
        "２４６８", // full-width digits
        "2468 ",
        "24680",
        overlong.as_str(),
    ];
    for which in [Guarded::SetPin, Guarded::UseDevice, Guarded::TurnOff] {
        let (_, _, _, mut settings, mut host) = setup();
        let mut lock = unlocked_with_pin(&mut settings, &mut host);

        // Wrong (or malformed) current PINs count as failures and are stored at once.
        for (i, wrong) in wrong_pins.iter().take(5).enumerate() {
            let _ = lock.take_events();
            let res = guarded(which, &mut lock, &mut settings, &mut host, wrong);
            assert!(!res.ok, "{which:?} {wrong:?}");
            assert_eq!(res.error, "The current PIN is wrong.", "{which:?}");
            let failures = i32::try_from(i + 1).unwrap();
            assert_eq!(lock.failures(), failures, "{which:?} {wrong:?}");
            assert_eq!(
                settings.value_i64(KEY_LOCK_FAILURES, 0),
                i64::from(failures),
                "{which:?}"
            );
            assert_eq!(settings.value_i64(KEY_LOCK_LAST_FAILURE, 0), host.wall);
            assert!(lock.take_events().contains(&AppLockEvent::AttemptsChanged));
        }
        assert_eq!(lock.retry_seconds(&host), 30);
        assert_eq!(lock.method(&settings), "pin", "{which:?}");

        // During the wait even the right PIN is refused, and nothing changes; other malformed
        // PINs are refused the same way without counting.
        for current in ["2468", wrong_pins[5], wrong_pins[6]] {
            let res = guarded(which, &mut lock, &mut settings, &mut host, current);
            assert!(!res.ok, "{which:?}");
            assert_eq!(
                res.error, "Too many wrong PINs. Try again in 30 second(s).",
                "{which:?}"
            );
            assert_eq!(lock.failures(), 5);
            assert_eq!(lock.method(&settings), "pin");
            assert!(lock.has_pin(&settings));
        }

        // Setting the wall clock forward (and back) changes nothing while real time stands still.
        host.wall += 15 * MINUTE;
        let res = guarded(which, &mut lock, &mut settings, &mut host, "2468");
        assert!(!res.ok, "{which:?} after a forward jump");
        host.wall -= 30 * MINUTE;
        let res = guarded(which, &mut lock, &mut settings, &mut host, "2468");
        assert!(!res.ok, "{which:?} after a set-back");
        assert_eq!(
            settings.value_i64(KEY_LOCK_LAST_FAILURE, 0),
            host.wall,
            "a set-back moves the stored anchor"
        );

        // Once the wait is over (on both clocks) the right PIN works and forgets the failures.
        host.advance(30_000);
        let res = guarded(which, &mut lock, &mut settings, &mut host, "2468");
        assert!(res.ok, "{which:?}: {}", res.error);
        assert_eq!(lock.failures(), 0, "{which:?}");
        assert_eq!(settings.value_i64(KEY_LOCK_FAILURES, -1), 0, "{which:?}");
        assert_eq!(lock.retry_seconds(&host), 0);
        match which {
            Guarded::SetPin => assert_eq!(lock.method(&settings), "pin"),
            Guarded::UseDevice => assert_eq!(lock.method(&settings), "device"),
            Guarded::TurnOff => assert_eq!(lock.method(&settings), "none"),
        }
    }
}

#[test]
fn current_pin_checks_share_the_wait_with_unlock() {
    let (_, _, _, mut settings, mut host) = setup();
    let mut lock = unlocked_with_pin(&mut settings, &mut host);
    // Four wrong current PINs while unlocked, then the lock engages: the fifth wrong unlock
    // starts the wait, and the next current-PIN check is refused too.
    for _ in 0..4 {
        assert!(!lock.turn_off(&mut settings, &mut host, "1111").ok);
    }
    lock.lock_now(&settings, &mut host);
    lock.unlock(&mut settings, &mut host, "1111");
    assert_eq!(lock.failures(), 5);
    assert_eq!(lock.retry_seconds(&host), 30);
    host.advance(30_000);
    lock.unlock(&mut settings, &mut host, "2468");
    assert!(!lock.locked());
    assert_eq!(lock.failures(), 0);
    // A failure after the wait counts from 0 again: four more are free.
    for _ in 0..4 {
        assert_eq!(
            lock.set_pin(&mut settings, &mut host, "9999", "1357").error,
            "The current PIN is wrong."
        );
    }
    assert_eq!(lock.retry_seconds(&host), 0);
    assert!(lock.set_pin(&mut settings, &mut host, "2468", "1357").ok);
    assert_eq!(lock.failures(), 0);
}
