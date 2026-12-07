//! Port of `tests/app/shell/tst_appupdates.cpp`: daily GitHub release checks, same/older versions,
//! retry after failure, future clock recovery, offline persistence across restarts, dismissal
//! until a later release, turning off/on, unsupported & non-built-in store builds, startup timer
//! scheduling, and `--update-available` override.

use brulion_app_settings::{
    AppSettings, AppUpdates, AppUpdatesEvent, AppUpdatesOptions, KEY_UPDATES_LAST_CHECK,
    KEY_UPDATES_LATEST, LOOK_EVERY_MS, SettingValue, SharedEnv, SharedSecrets, SharedSettings,
};
use brulion_appupdate::Reply;

const NOON_MS: i64 = 1_793_620_800_000; // 2026-11-02T12:00:00Z
const HOUR_MS: i64 = 60 * 60 * 1000;
const DAY_MS: i64 = 24 * HOUR_MS;

fn ok_reply(tag: &str) -> Reply {
    Reply {
        status: 200,
        error: None,
        body: format!(r#"{{"tag_name":"{tag}"}}"#).into_bytes(),
        too_large: false,
    }
}

fn not_found_reply() -> Reply {
    Reply {
        status: 404,
        error: None,
        body: Vec::new(),
        too_large: false,
    }
}

fn make_updates(
    settings: &AppSettings,
    current: &str,
    supported: bool,
    check_built_in: bool,
    network: bool,
) -> AppUpdates {
    AppUpdates::new(
        settings,
        AppUpdatesOptions {
            current_version: current.to_owned(),
            supported,
            check_built_in,
            network,
            api_url: "https://example.test/latest".to_owned(),
            first_check_delay_ms: 0,
        },
    )
}

fn setup_shared() -> (SharedSettings, SharedSecrets, SharedEnv) {
    (
        SharedSettings::new(),
        SharedSecrets::default(),
        SharedEnv::new(),
    )
}

fn open_shared(store: &SharedSettings, secrets: &SharedSecrets, env: &SharedEnv) -> AppSettings {
    AppSettings::new(
        Box::new(store.clone()),
        Box::new(secrets.clone()),
        Box::new(env.clone()),
    )
}

#[test]
fn shows_a_newer_release() {
    let mut settings = AppSettings::in_memory();
    let mut updates = make_updates(&settings, "0.6.3", true, true, true);
    assert_eq!(updates.available_version(&settings), "");

    let req = updates
        .check_if_due(&settings, NOON_MS)
        .expect("request due");
    assert_eq!(req.url, "https://example.test/latest");
    let _ = updates.take_events();
    updates.on_reply(&mut settings, &ok_reply("v0.7.0"), NOON_MS);
    assert!(
        updates
            .take_events()
            .contains(&AppUpdatesEvent::AvailableChanged)
    );
    assert_eq!(updates.available_version(&settings), "0.7.0");
    assert_eq!(
        updates.release_url(&settings),
        "https://github.com/janusz-bit/brulion/releases/tag/v0.7.0"
    );
}

#[test]
fn nothing_for_the_same_or_an_older_release() {
    for tag in ["v0.6.3", "v0.5.0"] {
        let mut settings = AppSettings::in_memory();
        let mut updates = make_updates(&settings, "0.6.3", true, true, true);
        assert!(updates.check_if_due(&settings, NOON_MS).is_some());
        let _ = updates.take_events();
        updates.on_reply(&mut settings, &ok_reply(tag), NOON_MS);
        assert!(
            updates
                .take_events()
                .contains(&AppUpdatesEvent::AvailableChanged)
        );
        assert_eq!(updates.available_version(&settings), "");
        assert_eq!(updates.release_url(&settings), "");
    }
}

#[test]
fn asks_once_a_day() {
    let mut settings = AppSettings::in_memory();
    let mut updates = make_updates(&settings, "0.6.3", true, true, true);
    assert!(updates.check_if_due(&settings, NOON_MS).is_some());
    updates.on_reply(&mut settings, &ok_reply("v0.7.0"), NOON_MS);

    assert!(
        updates
            .check_if_due(&settings, NOON_MS + 23 * HOUR_MS)
            .is_none()
    );

    assert!(
        updates
            .check_if_due(&settings, NOON_MS + 24 * HOUR_MS)
            .is_some()
    );
    updates.on_reply(&mut settings, &ok_reply("v0.7.0"), NOON_MS + 24 * HOUR_MS);
}

#[test]
fn asks_again_after_a_failure() {
    let mut settings = AppSettings::in_memory();
    let mut updates = make_updates(&settings, "0.6.3", true, true, true);
    assert!(updates.check_if_due(&settings, NOON_MS).is_some());
    updates.on_reply(&mut settings, &not_found_reply(), NOON_MS);
    assert_eq!(updates.available_version(&settings), "");

    // Failure did not record lastCheck, so another check runs immediately.
    assert!(updates.check_if_due(&settings, NOON_MS).is_some());
    updates.on_reply(&mut settings, &ok_reply("v0.7.0"), NOON_MS);
    assert_eq!(updates.available_version(&settings), "0.7.0");
}

#[test]
fn asks_when_the_last_check_is_in_the_future() {
    let mut settings = AppSettings::in_memory();
    settings.set_value(
        KEY_UPDATES_LAST_CHECK,
        SettingValue::Int64(NOON_MS + 365 * DAY_MS),
    );
    let mut updates = make_updates(&settings, "0.6.3", true, true, true);
    assert!(updates.check_if_due(&settings, NOON_MS).is_some());
    updates.on_reply(&mut settings, &ok_reply("v0.7.0"), NOON_MS);
    assert_eq!(updates.available_version(&settings), "0.7.0");
}

#[test]
fn kept_between_runs_and_gone_after_the_update() {
    let (store, secrets, env) = setup_shared();
    {
        let mut settings = open_shared(&store, &secrets, &env);
        let mut updates = make_updates(&settings, "0.6.3", true, true, true);
        assert!(updates.check_if_due(&settings, NOON_MS).is_some());
        updates.on_reply(&mut settings, &ok_reply("v0.7.0"), NOON_MS);
    }
    // Offline next run: cached release still shown.
    let settings = open_shared(&store, &secrets, &env);
    let offline = make_updates(&settings, "0.6.3", true, true, true);
    assert_eq!(offline.available_version(&settings), "0.7.0");
    // Updated to 0.7.0: banner disappears.
    let updated = make_updates(&settings, "0.7.0", true, true, true);
    assert_eq!(updated.available_version(&settings), "");
}

#[test]
fn dismissed_until_a_later_release() {
    let (store, secrets, env) = setup_shared();
    let mut settings = open_shared(&store, &secrets, &env);
    let mut updates = make_updates(&settings, "0.6.3", true, true, true);
    assert!(updates.check_if_due(&settings, NOON_MS).is_some());
    updates.on_reply(&mut settings, &ok_reply("v0.7.0"), NOON_MS);
    let _ = updates.take_events();

    updates.dismiss(&mut settings);
    assert_eq!(
        updates
            .take_events()
            .iter()
            .filter(|e| **e == AppUpdatesEvent::AvailableChanged)
            .count(),
        1
    );
    assert_eq!(updates.available_version(&settings), "");

    let next_run = make_updates(
        &open_shared(&store, &secrets, &env),
        "0.6.3",
        true,
        true,
        true,
    );
    assert_eq!(next_run.available_version(&settings), "");

    // Next day, 0.7.1 is released and shown again.
    let tomorrow = NOON_MS + DAY_MS;
    assert!(updates.check_if_due(&settings, tomorrow).is_some());
    updates.on_reply(&mut settings, &ok_reply("v0.7.1"), tomorrow);
    assert_eq!(updates.available_version(&settings), "0.7.1");
}

#[test]
fn turned_off_and_back_on() {
    let (store, secrets, env) = setup_shared();
    let mut settings = open_shared(&store, &secrets, &env);
    let mut updates = make_updates(&settings, "0.6.3", true, true, true);
    assert!(updates.enabled(&settings));
    assert!(updates.check_if_due(&settings, NOON_MS).is_some());
    updates.on_reply(&mut settings, &ok_reply("v0.7.0"), NOON_MS);

    updates.set_enabled(&mut settings, false, NOON_MS);
    assert_eq!(updates.available_version(&settings), "");

    let two_days_later = NOON_MS + 2 * DAY_MS;
    assert!(updates.check_if_due(&settings, two_days_later).is_none());
    assert!(
        !make_updates(
            &open_shared(&store, &secrets, &env),
            "0.6.3",
            true,
            true,
            true
        )
        .enabled(&settings)
    );

    let _ = updates.take_events();
    updates.set_enabled(&mut settings, true, two_days_later);
    let events = updates.take_events();
    assert!(events.contains(&AppUpdatesEvent::EnabledChanged));
    assert!(events.contains(&AppUpdatesEvent::AvailableChanged));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AppUpdatesEvent::SendRequest(_)))
    );
    updates.on_reply(&mut settings, &ok_reply("v0.7.0"), two_days_later);
    assert_eq!(updates.available_version(&settings), "0.7.0");
}

#[test]
fn unsupported_and_store_build_never_ask() {
    let mut settings = AppSettings::in_memory();
    settings.set_value(KEY_UPDATES_LATEST, SettingValue::String("0.7.0".to_owned()));

    // Unsupported platform.
    let mut unsupported = make_updates(&settings, "0.6.3", false, true, true);
    assert!(!unsupported.supported());
    unsupported.start();
    assert!(unsupported.check_if_due(&settings, NOON_MS).is_none());
    assert!(unsupported.take_events().is_empty());
    assert_eq!(unsupported.available_version(&settings), "");

    // Store build (BRULION_UPDATE_CHECK=OFF): never supported even when options.supported is true.
    let mut store_build = make_updates(&settings, "0.6.3", true, false, true);
    assert!(!store_build.supported());
    store_build.start();
    assert!(store_build.check_if_due(&settings, NOON_MS).is_none());
    assert!(store_build.take_events().is_empty());
    store_build.set_latest_for_this_run("99.0.0");
    assert_eq!(store_build.available_version(&settings), "");
}

#[test]
fn start_schedules_timers_and_manual_override_skips_network() {
    let settings = AppSettings::in_memory();
    let mut updates = make_updates(&settings, "0.6.3", true, true, true);
    updates.start();
    let events = updates.take_events();
    assert!(events.contains(&AppUpdatesEvent::ScheduleFirstCheck(0)));
    assert!(events.contains(&AppUpdatesEvent::StartPeriodicTimer(LOOK_EVERY_MS)));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, AppUpdatesEvent::SendRequest(_)))
    );

    // Manual override (--update-available): network = false, never asks GitHub or writes latest.
    let mut manual = make_updates(&settings, "0.6.3", true, true, false);
    manual.set_latest_for_this_run("99.0.0");
    assert_eq!(manual.available_version(&settings), "99.0.0");
    assert!(manual.check_if_due(&settings, NOON_MS).is_none());
    assert_eq!(settings.value_string(KEY_UPDATES_LATEST, ""), "");
}
