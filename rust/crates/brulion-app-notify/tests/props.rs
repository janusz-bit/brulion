//! Property-based tests (`proptest`) for `brulion-app-notify`.

use brulion_app_notify::testing::{FakeBus, FakeClock};
use brulion_app_notify::*;
use brulion_qtjson::Value;
use brulion_qxml::Reader;
use brulion_reminders::{NotificationSink, ScheduledNotification, local};
use jiff::ToSpan;
use jiff::civil::date;
use jiff::tz::TimeZone;
use proptest::prelude::*;

fn arb_any_string(max_len: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(any::<char>(), 0..=max_len).prop_map(|v| v.into_iter().collect())
}

fn arb_mode() -> impl Strategy<Value = SoundMode> {
    prop_oneof![
        Just(SoundMode::Default),
        Just(SoundMode::Custom),
        Just(SoundMode::VibrateOnly),
        Just(SoundMode::Silent),
    ]
}

fn arb_sound_choice() -> impl Strategy<Value = SoundChoice> {
    (arb_mode(), "\\PC{0,40}", "\\PC{0,40}")
        .prop_map(|(mode, uri, title)| SoundChoice::new(mode, uri, title))
}

proptest! {
    #[test]
    fn normalized_sound_is_idempotent_and_valid(choice in arb_sound_choice()) {
        let once = normalized_sound(choice);
        let twice = normalized_sound(once.clone());
        prop_assert_eq!(&once, &twice);
        prop_assert!(!(once.mode == SoundMode::Custom && once.uri.is_empty()));
        prop_assert_eq!(once.uri.trim(), once.uri.as_str());
    }

    #[test]
    fn sound_json_round_trips_normalized(choice in arb_sound_choice()) {
        let norm = normalized_sound(choice);
        let round = sound_from_json(&sound_to_json(&norm));
        prop_assert_eq!(round, norm);
    }

    #[test]
    fn toast_arguments_round_trip(
        id in 1u32..=u32::MAX,
        action in prop_oneof![Just("default"), Just("snooze"), Just("ok"), Just("done")],
    ) {
        let encoded = toast_arguments(id, action);
        let decoded = parse_toast_arguments(&encoded);
        prop_assert!(decoded.valid);
        prop_assert_eq!(decoded.id, id);
        prop_assert_eq!(decoded.action, action);
    }

    #[test]
    fn toast_arguments_parser_never_accepts_malformed(s in "\\PC{0,64}") {
        let parsed = parse_toast_arguments(&s);
        if parsed.valid {
            prop_assert!(parsed.id >= 1);
            prop_assert!(matches!(parsed.action.as_str(), "default" | "snooze" | "ok" | "done"));
            prop_assert!(s.starts_with("brulion-toast:id="));
        }
    }

    #[test]
    fn toast_xml_is_always_well_formed(
        title in arb_any_string(60),
        body in arb_any_string(80),
        alarm in any::<bool>(),
        task in any::<bool>(),
        snooze in -50i32..300,
        id in 1u32..=u32::MAX,
        sound in arb_sound_choice(),
    ) {
        let tz = TimeZone::get("Europe/Warsaw").unwrap();
        let at = local(date(2026, 10, 14).at(18, 0, 0, 0), &tz).unwrap();
        let mut n = ScheduledNotification::new("prop-id", at);
        n.title = title;
        n.body = body;
        n.alarm = alarm;
        n.task_line = task.then_some(0);

        let caps: Vec<String> = ["actions", "body", "sound", "persistence"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let msg = build_desktop_notification(&n, &caps, snooze, 0, &sound);
        let xml = build_toast_xml(&msg, id);

        let mut reader = Reader::from_bytes(xml.as_bytes());
        while !reader.at_end() {
            reader.read_next();
        }
        prop_assert!(!reader.has_error(), "invalid XML: {xml}");
    }

    #[test]
    fn android_payload_done_round_trip_keeps_local_wall_clock(
        day_offset in 0i64..400,
        hour in 0i8..24,
        minute in 0i8..60,
        line in 0usize..1000,
        vault in "[a-zA-Z0-9/_ąęółśżźćń -]{0,24}",
    ) {
        let tz = TimeZone::get("Europe/Warsaw").unwrap();
        let base_day = date(2026, 1, 1)
            .checked_add(day_offset.days())
            .unwrap();
        let at = local(base_day.at(hour, minute, 0, 0), &tz).unwrap();
        let mut n = ScheduledNotification::new("prop-occ-id", at.clone());
        n.path = "notatki/Żółć.md".to_owned();
        n.line = line;
        n.title = "Tytuł".to_owned();
        n.vault = vault.clone();

        let mut item = android_reminder_item(&n);
        item.insert("day", brulion_dates::iso_date(base_day));
        let back = android_done_requests(&[Value::Object(item)], &tz);
        prop_assert_eq!(back.len(), 1);
        prop_assert_eq!(&back[0].notification.id, &n.id);
        prop_assert_eq!(back[0].notification.at.datetime(), at.datetime());
        prop_assert_eq!(&back[0].notification.path, &n.path);
        prop_assert_eq!(back[0].notification.line, line);
        prop_assert_eq!(&back[0].notification.vault, &vault);
        prop_assert_eq!(back[0].day, Some(base_day));
    }

    #[test]
    fn desktop_notifier_invariants_hold_over_random_ops(
        ops in prop::collection::vec(0u8..7, 0..40),
        windows_mode in any::<bool>(),
    ) {
        let tz = TimeZone::get("Europe/Warsaw").unwrap();
        let start = local(date(2026, 10, 25).at(1, 55, 0, 0), &tz).unwrap();
        let clock = FakeClock::new(start);
        let bus = if windows_mode {
            FakeBus::windows_like()
        } else {
            FakeBus::new()
        };
        let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
        let mut ids: Vec<u32> = Vec::new();

        for (step, op) in ops.into_iter().enumerate() {
            match op {
                0 => {
                    let mut n = ScheduledNotification::new(format!("r-{step}"), clock.now());
                    n.title = format!("Przypomnienie {step}");
                    notifier.show_now(&n);
                    ids.push(bus.borrow().next_id);
                }
                1 => {
                    let mut n = ScheduledNotification::new(format!("a-{step}"), clock.now());
                    n.title = format!("Alarm {step}");
                    n.alarm = true;
                    n.ring_minutes = 1;
                    n.task_line = Some(step);
                    notifier.show_now(&n);
                    ids.push(bus.borrow().next_id);
                }
                2 => {
                    clock.advance_secs(35);
                    notifier.fire_ring_timer();
                }
                3 => {
                    if let Some(&id) = ids.last() {
                        notifier.on_action_invoked(id, "snooze");
                    }
                }
                4 => {
                    if let Some(&id) = ids.first() {
                        notifier.on_action_invoked(id, "done");
                    }
                }
                5 => {
                    if let Some(&id) = ids.pop() {
                        notifier.on_notification_closed(id, 2);
                    }
                }
                _ => {
                    notifier.set_sounds(
                        SoundChoice::new(SoundMode::Silent, "", ""),
                        SoundChoice::new(SoundMode::Custom, "Looping.Alarm2", ""),
                    );
                }
            }
            prop_assert!(notifier.ringing_count() <= notifier.shown_count());
            prop_assert_eq!(notifier.ring_timer_active(), notifier.ringing_count() > 0);
        }
    }
}
