//! Tests for the OS adapter state machines:
//! * `WindowsToastBus` (porting `tests/app/notify/tst_windowstoastbus.cpp` over `FakeWinToastHost`,
//!   plus generation tracking and Action Center timeout behavior);
//! * `AndroidNotifier` (over `FakeAndroidBridge`);
//! * `DBusNotificationBus` (over `FakeDBusTransport`);
//! * `WebNotifierSink` (over `FakeWebHost`).

use brulion_app_notify::testing::{
    FakeAndroidBridge, FakeClock, FakeDBusTransport, FakeWebHost, FakeWinToastHost,
};
use brulion_app_notify::*;
use brulion_qtjson::{Object, Value};
use brulion_reminders::{NotificationSink, ScheduledNotification, local, native_id_for};
use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ZonedDateTime};

const TEST_AUMID: &str = "JanuszBit.Brulion.test-toastbus";

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone")
}

fn dt(y: i16, m: i8, d: i8, h: i8, min: i8) -> ZonedDateTime {
    local(date(y, m, d).at(h, min, 0, 0), &warsaw()).expect("local time")
}

fn sample_reminder() -> ScheduledNotification {
    let mut n = ScheduledNotification::new("0123456789abcdef", dt(2026, 10, 27, 9, 0));
    n.title = "Zadzwonić do pani Łucji — żółć <b>&\"'".to_owned();
    n.body = "Test powiadomień Brulionu (CI)".to_owned();
    n.path = "journals/2026-10-27.md".to_owned();
    n.line = 1;
    n
}

// ---- WindowsToastBus (tst_windowstoastbus.cpp) --------------------------------------------------

#[test]
fn windows_toast_bus_facts() {
    let host = FakeWinToastHost::new();
    host.borrow_mut()
        .registered_aumids
        .push(TEST_AUMID.to_owned());
    let bus = WindowsToastBus::new(TEST_AUMID, host.boxed());

    assert_eq!(bus.name(), "toast");
    assert_eq!(bus.app_user_model_id(), TEST_AUMID);
    assert!(!bus.supports_sound_files());
    assert!(bus.is_available());

    let alarm_msg = |sound: &str| {
        let mut n = sample_reminder();
        n.alarm = true;
        build_desktop_notification(
            &n,
            &["actions".to_owned()],
            10,
            0,
            &SoundChoice::new(SoundMode::Custom, sound, ""),
        )
    };
    assert!(bus.rings_itself(&alarm_msg("Looping.Alarm")));
    assert!(!bus.rings_itself(&alarm_msg("Mail")));
    assert_eq!(bus.theme_sounds(), windows_toast_sounds());
    assert!(bus.capabilities().iter().any(|c| c == "actions"));
    assert!(!bus.capabilities().iter().any(|c| c == "body-markup"));
}

#[test]
fn windows_toast_bus_show_replace_close_clear() {
    let host = FakeWinToastHost::new();
    host.borrow_mut()
        .registered_aumids
        .push(TEST_AUMID.to_owned());
    let mut bus = WindowsToastBus::new(TEST_AUMID, host.boxed());
    assert!(bus.is_available());

    let message = build_desktop_notification(
        &sample_reminder(),
        &bus.capabilities(),
        10,
        0,
        &SoundChoice::new(SoundMode::Silent, "", ""),
    );
    let id = match bus.notify(1, &message) {
        NotifyOutcome::Immediate(id) => id,
        NotifyOutcome::Pending => panic!("WindowsToastBus replies synchronously"),
    };
    assert!(id > 0);
    let gen1 = bus.generation_of(id).expect("generation tracked");

    // Replacing reuses the tag and bumps the generation.
    let mut again = message.clone();
    again.replaces_id = id;
    let replaced = match bus.notify(2, &again) {
        NotifyOutcome::Immediate(id) => id,
        NotifyOutcome::Pending => panic!("sync"),
    };
    assert_eq!(replaced, id);
    let gen2 = bus.generation_of(id).expect("generation bumped");
    assert!(gen2 > gen1);

    let tag = id.to_string();
    assert_eq!(bus.history_tags(), vec![tag.clone()]);

    // Stale Dismissed from the replaced toast is ignored.
    assert!(bus.on_dismissed(id, gen1, 2).is_none());
    // TimedOut (reason 1) keeps the toast tracked so clicks from Action Center still work.
    assert!(bus.on_dismissed(id, gen2, 1).is_none());
    assert_eq!(bus.generation_of(id), Some(gen2));

    // Activation parses strictly and emits ActionInvoked.
    assert!(bus.on_activated("not-a-toast").is_none());
    assert_eq!(
        bus.on_activated(&toast_arguments(id, "snooze")),
        Some(BusEvent::ActionInvoked {
            id,
            action: "snooze".to_owned(),
        })
    );

    bus.close(id);
    assert!(bus.history_tags().is_empty());

    // At quit nothing stays behind.
    let second = match bus.notify(3, &message) {
        NotifyOutcome::Immediate(id) => id,
        NotifyOutcome::Pending => panic!("sync"),
    };
    assert!(second != 0 && second != id);
    assert_eq!(bus.history_tags(), vec![second.to_string()]);
    bus.clear_all();
    assert!(bus.history_tags().is_empty());
}

#[test]
fn windows_toast_bus_unregistered_id_and_failures() {
    for id in ["JanuszBit.Brulion.niezarejestrowany-żółw", ""] {
        let host = FakeWinToastHost::new();
        let mut bus = WindowsToastBus::new(id, host.boxed());
        assert!(!bus.is_available());
        let msg = build_desktop_notification(
            &sample_reminder(),
            &bus.capabilities(),
            5,
            0,
            &SoundChoice::default(),
        );
        assert_eq!(bus.notify(1, &msg), NotifyOutcome::Immediate(0));
        bus.close(1);
        bus.clear_all();
        assert!(bus.history_tags().is_empty());
    }

    // Show error and Failed callback record last_error and emit NotificationClosed(4).
    let host = FakeWinToastHost::new();
    host.borrow_mut()
        .registered_aumids
        .push(TEST_AUMID.to_owned());
    host.borrow_mut().show_error = Some("0x80070005 Access denied".to_owned());
    let mut bus = WindowsToastBus::new(TEST_AUMID, host.boxed());
    let msg = build_desktop_notification(
        &sample_reminder(),
        &bus.capabilities(),
        5,
        0,
        &SoundChoice::default(),
    );
    assert_eq!(bus.notify(1, &msg), NotifyOutcome::Immediate(0));
    assert_eq!(bus.last_error(), "0x80070005 Access denied");

    host.borrow_mut().show_error = None;
    let shown = match bus.notify(2, &msg) {
        NotifyOutcome::Immediate(id) => id,
        NotifyOutcome::Pending => panic!("sync"),
    };
    assert!(shown > 0);
    assert!(bus.last_error().is_empty());
    let generation = bus.generation_of(shown).unwrap();
    assert_eq!(
        bus.on_failed(shown, generation, "0x80004005"),
        Some(BusEvent::NotificationClosed {
            id: shown,
            reason: 4,
        })
    );
    assert_eq!(bus.last_error(), "0x80004005");
}

// ---- DBusNotificationBus ------------------------------------------------------------------------

#[test]
fn dbus_bus_capabilities_and_recovery() {
    let transport = FakeDBusTransport::new(true);
    let mut bus = DBusNotificationBus::new(transport.boxed());
    // Optimistically available before GetCapabilities finishes.
    assert!(bus.is_available());
    assert_eq!(transport.borrow().capability_tickets.len(), 1);

    bus.on_capabilities_reply(Err("No daemon"));
    assert!(!bus.is_available());
    assert!(bus.capabilities().is_empty());

    // A daemon appears later and succeeds on Notify: becomes available and re-queries capabilities.
    let msg = build_desktop_notification(&sample_reminder(), &[], 10, 0, &SoundChoice::default());
    assert_eq!(bus.notify(7, &msg), NotifyOutcome::Pending);
    assert_eq!(transport.borrow().notified.len(), 1);
    let ev = bus.on_notify_reply(7, Ok(42));
    assert_eq!(ev, BusEvent::NotifyReplied { ticket: 7, id: 42 });
    assert!(bus.is_available());
    assert_eq!(transport.borrow().capability_tickets.len(), 2);

    bus.on_capabilities_reply(Ok(vec!["actions".to_owned(), "body-markup".to_owned()]));
    assert_eq!(bus.capabilities(), vec!["actions", "body-markup"]);

    // Notify failure marks unavailable and returns id 0.
    assert_eq!(
        bus.on_notify_reply(8, Err("Timed out")),
        BusEvent::NotifyReplied { ticket: 8, id: 0 }
    );
    assert!(!bus.is_available());

    bus.close(0); // ignored
    bus.close(42);
    assert_eq!(transport.borrow().closed, vec![42]);

    // Disconnected session bus.
    let offline = FakeDBusTransport::new(false);
    let mut offline_bus = DBusNotificationBus::new(offline.boxed());
    assert!(!offline_bus.is_available());
    assert!(offline.borrow().capability_tickets.is_empty());
    assert_eq!(offline_bus.notify(1, &msg), NotifyOutcome::Immediate(0));
}

// ---- AndroidNotifier ----------------------------------------------------------------------------

#[test]
fn android_notifier_schedule_timers_done_and_sounds() {
    let bridge = FakeAndroidBridge::new();
    let clock = FakeClock::new(dt(2026, 10, 25, 2, 30));
    let mut notifier = AndroidNotifier::new(bridge.boxed(), clock.clock());
    assert_eq!(notifier.backend(), "android");
    assert!(notifier.fires_when_closed());
    assert!(notifier.can_show());
    assert!(notifier.has_system_sound_picker());
    assert!(notifier.has_system_sound_settings());
    assert_eq!(
        notifier.sound_modes(),
        vec![
            SoundMode::Default,
            SoundMode::Custom,
            SoundMode::VibrateOnly,
            SoundMode::Silent,
        ]
    );

    // schedule() stores and arms on the bridge.
    let r = sample_reminder();
    notifier.schedule(std::slice::from_ref(&r));
    assert_eq!(notifier.scheduled().len(), 1);
    assert_eq!(bridge.borrow().scheduled_payloads.len(), 1);

    // show_now() merges into the scheduled set with at >= now + 2s.
    let mut test_notif = ScheduledNotification::new(
        "test-now",
        clock
            .now()
            .checked_add(SignedDuration::from_secs(-30))
            .unwrap(),
    );
    test_notif.title = "Test".to_owned();
    notifier.show_now(&test_notif);
    assert_eq!(bridge.borrow().scheduled_payloads.len(), 2);
    let last_batch = bridge.borrow().scheduled_payloads.last().unwrap().clone();
    assert_eq!(last_batch.len(), 2);
    let added = last_batch[1].as_object().unwrap();
    assert_eq!(
        added.value("at").to_integer(),
        clock
            .now()
            .checked_add(SignedDuration::from_secs(2))
            .unwrap()
            .timestamp()
            .as_millisecond()
    );

    // show_message() schedules via timer item (+1s); falls back to show_now on failure.
    let mut msg = ScheduledNotification::new("brulion-message:AI/x.md", clock.now());
    msg.alarm = true;
    notifier.show_message(&msg);
    assert_eq!(bridge.borrow().scheduled_timers.len(), 1);
    assert!(bridge.borrow().scheduled_timers[0].value("alarm").to_bool());
    assert!(bridge.borrow().scheduled_timers[0].value("timer").to_bool());

    bridge.borrow_mut().timer_result.ok = false;
    bridge.borrow_mut().timer_result.error = "no permission".to_owned();
    notifier.show_message(&msg);
    assert_eq!(bridge.borrow().scheduled_payloads.len(), 3); // fell back to show_now

    // arm_timer: exact -> true, inexact -> false.
    bridge.borrow_mut().timer_result = AndroidScheduleResult {
        ok: true,
        scheduled: 1,
        exact: true,
        error: String::new(),
    };
    let mut timer = ScheduledNotification::new(
        "brulion-timer:v:gym",
        clock
            .now()
            .checked_add(SignedDuration::from_secs(90))
            .unwrap(),
    );
    timer.native_id = native_id_for(&timer.id);
    assert!(notifier.arm_timer(timer.clone()));
    bridge.borrow_mut().timer_result.exact = false;
    assert!(!notifier.arm_timer(timer.clone()));
    notifier.cancel_timer(&timer.id);
    assert_eq!(bridge.borrow().cancelled_timers, vec![timer.native_id]);

    // Done requests stay queued until set_done_target() names their vault.
    let mut done_obj = Object::new();
    done_obj.insert("key", "k1");
    done_obj.insert("local", "2026-10-25T02:30");
    done_obj.insert("path", "dziennik/Łódź.md");
    done_obj.insert("line", 5);
    done_obj.insert("title", "Zadanie");
    done_obj.insert("day", "2026-10-25");
    done_obj.insert("vault", "zeszyt-ąę");
    bridge
        .borrow_mut()
        .done_queues
        .insert("zeszyt-ąę".to_owned(), vec![Value::Object(done_obj)]);
    notifier.on_done_requests_queued();
    assert!(notifier.take_events().is_empty()); // no target yet

    notifier.set_done_target("zeszyt-ąę");
    let events = notifier.take_events();
    assert_eq!(events.len(), 1);
    assert!(matches!(
        &events[0],
        NotifierEvent::DoneRequested { notification, day }
            if notification.id == "k1" && *day == Some(date(2026, 10, 25))
    ));

    // Background check deduplicates unchanged targets and retries after errors.
    let mut target = Object::new();
    target.insert("vault", "zeszyt-ąę");
    notifier.set_background_check(&target);
    notifier.set_background_check(&target);
    assert_eq!(bridge.borrow().background_targets.len(), 1);

    // Sound picker, preview, settings, error reporting.
    assert!(notifier.pick_sound(SoundKind::Alarm));
    assert_eq!(bridge.borrow().picks.len(), 1);
    assert_eq!(bridge.borrow().picks[0].0, 1);
    let mut picked = Object::new();
    picked.insert("mode", "custom");
    picked.insert("uri", "content://media/9");
    picked.insert("title", "Kukułka");
    notifier.on_sound_picked(1, &picked);
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::SoundPicked {
            kind: SoundKind::Alarm,
            choice: SoundChoice::new(SoundMode::Custom, "content://media/9", "Kukułka"),
        }]
    );

    let mut err_pick = Object::new();
    err_pick.insert("error", "missing");
    notifier.on_sound_picked(0, &err_pick);
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::ErrorOccurred(sound_text(
            SoundText::NoPicker
        ))]
    );

    bridge.borrow_mut().preview_ok = false;
    assert!(!notifier.preview_sound(SoundKind::Alarm, &SoundChoice::default()));
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::ErrorOccurred(sound_text(
            SoundText::CannotPlay
        ))]
    );
    // Silent preview failure does not emit CannotPlay.
    assert!(!notifier.preview_sound(
        SoundKind::Alarm,
        &SoundChoice::new(SoundMode::Silent, "", "")
    ));
    assert!(notifier.take_events().is_empty());

    assert!(notifier.open_system_sound_settings(SoundKind::Reminder));
    assert_eq!(bridge.borrow().opened_settings, vec![0]);

    bridge.borrow_mut().sounds_answer = Object::new();
    notifier.set_sounds(SoundChoice::default(), SoundChoice::default());
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::ErrorOccurred(sound_text(
            SoundText::CannotApply
        ))]
    );

    // Schedule failure emits translated error.
    bridge.borrow_mut().schedule_result = AndroidScheduleResult {
        ok: false,
        scheduled: 0,
        exact: false,
        error: "alarm limit".to_owned(),
    };
    notifier.schedule(&[r]);
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::ErrorOccurred(
            "Could not schedule reminders: alarm limit".to_owned()
        )]
    );
}

// ---- WebNotifierSink ----------------------------------------------------------------------------

#[test]
fn web_notifier_sink_behavior() {
    let host = FakeWebHost::new();
    let mut sink = WebNotifierSink::new(host.boxed());
    assert_eq!(sink.backend(), "browser");
    assert!(!sink.fires_when_closed());
    assert!(sink.can_show());

    let mut n = sample_reminder();
    n.alarm = true;
    sink.show_now(&n);
    assert_eq!(host.borrow().tones, vec![true]);
    assert_eq!(host.borrow().shown.len(), 1);
    assert!(host.borrow().shown[0].title.starts_with("⏰ "));
    assert!(!host.borrow().shown[0].silent);

    // Silent alarm plays no tone and passes silent = true.
    sink.set_sounds(
        SoundChoice::default(),
        SoundChoice::new(SoundMode::Silent, "", ""),
    );
    sink.show_now(&n);
    assert_eq!(host.borrow().tones.len(), 1);
    assert!(host.borrow().shown[1].silent);

    // Alarm preview: loud plays tone and returns true; silent returns false without tone.
    assert!(sink.preview_sound(SoundKind::Alarm, &SoundChoice::default()));
    assert_eq!(host.borrow().tones.len(), 2);
    assert!(!sink.preview_sound(
        SoundKind::Alarm,
        &SoundChoice::new(SoundMode::Silent, "", "")
    ));

    // Reminder preview: shows sample notification; denied permission emits BrowserRefused.
    assert!(sink.preview_sound(SoundKind::Reminder, &SoundChoice::default()));
    assert_eq!(
        host.borrow().shown.last().unwrap().id,
        "brulion-sound-sample"
    );

    host.borrow_mut().permission = WebPermission::Denied;
    assert!(!sink.can_show());
    assert!(!sink.preview_sound(SoundKind::Reminder, &SoundChoice::default()));
    assert_eq!(
        sink.take_events(),
        vec![NotifierEvent::ErrorOccurred(sound_text(
            SoundText::BrowserRefused
        ))]
    );

    // Click activation ignores empty paths (e.g. sound preview clicks).
    sink.on_activated("", 0);
    assert!(sink.take_events().is_empty());
    sink.on_activated("journals/2026-10-27.md", 4);
    assert_eq!(
        sink.take_events(),
        vec![NotifierEvent::Activated {
            path: "journals/2026-10-27.md".to_owned(),
            line: 4,
        }]
    );
}
