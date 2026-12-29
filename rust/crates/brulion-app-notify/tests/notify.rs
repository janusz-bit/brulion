//! Ports every test function and row of `tests/app/notify/tst_notify.cpp` (30 functions), plus
//! DST and asynchronous bus-reply coverage.

use std::collections::BTreeMap;

use brulion_app_notify::testing::{FakeBus, FakeClock};
use brulion_app_notify::*;
use brulion_qtjson::{Object, Value};
use brulion_qxml::{ReadElementText, Reader, TokenType};
use brulion_reminders::{NotificationSink, ScheduledNotification, local, native_id_for};
use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ZonedDateTime};

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone")
}

fn dt(y: i16, m: i8, d: i8, h: i8, min: i8) -> ZonedDateTime {
    dts(y, m, d, h, min, 0, 0)
}

fn dts(y: i16, m: i8, d: i8, h: i8, min: i8, s: i8, ms: i32) -> ZonedDateTime {
    local(date(y, m, d).at(h, min, s, ms * 1_000_000), &warsaw()).expect("local time")
}

fn caps(list: &[&str]) -> Vec<String> {
    list.iter().map(|&s| s.to_owned()).collect()
}

fn toast_caps() -> Vec<String> {
    caps(&["actions", "body", "sound", "persistence"])
}

fn reminder() -> ScheduledNotification {
    let mut n = ScheduledNotification::new("0123456789abcdef", dt(2026, 10, 14, 18, 0));
    n.native_id = 4242;
    n.title = "Kupić mleko i żółty ser".to_owned();
    n.body = "Dom & ogród <b> · termin: dziś 18:00".to_owned();
    n.path = "journals/2026-10-14.md".to_owned();
    n.line = 3;
    n
}

fn task_reminder() -> ScheduledNotification {
    let mut n = reminder();
    n.id = "aaaabbbbccccdddd".to_owned();
    n.native_id = 5151;
    n.title = "Zapłacić za źródło wody".to_owned();
    n.task_line = Some(2);
    n
}

fn alarm() -> ScheduledNotification {
    let mut n = reminder();
    n.id = "fedcba9876543210".to_owned();
    n.native_id = 77;
    n.title = "Pobudka na lotnisko".to_owned();
    n.body = "Podróże".to_owned();
    n.alarm = true;
    n.ring_minutes = 1;
    n
}

#[derive(Debug, Default)]
struct Toast {
    well_formed: bool,
    root: String,
    attributes: BTreeMap<String, String>,
    texts: Vec<String>,
    labels: Vec<String>,
    arguments: Vec<String>,
    activation_types: Vec<String>,
    has_audio: bool,
    audio: BTreeMap<String, String>,
}

fn read_toast(xml: &str) -> Toast {
    let mut toast = Toast::default();
    let mut r = Reader::from_bytes(xml.as_bytes());
    while !r.at_end() {
        if r.read_next() != TokenType::StartElement {
            continue;
        }
        let name = String::from_utf16_lossy(r.name());
        let mut attrs = BTreeMap::new();
        for a in r.attributes() {
            attrs.insert(
                String::from_utf16_lossy(&a.qualified_name),
                String::from_utf16_lossy(&a.value),
            );
        }
        if toast.root.is_empty() {
            toast.root = name;
            toast.attributes = attrs;
        } else if name == "text" {
            let text = String::from_utf16_lossy(
                &r.read_element_text(ReadElementText::ErrorOnUnexpectedElement),
            );
            toast.texts.push(text);
        } else if name == "action" {
            toast
                .labels
                .push(attrs.get("content").cloned().unwrap_or_default());
            toast
                .arguments
                .push(attrs.get("arguments").cloned().unwrap_or_default());
            toast
                .activation_types
                .push(attrs.get("activationType").cloned().unwrap_or_default());
        } else if name == "audio" {
            toast.has_audio = true;
            toast.audio = attrs;
        }
    }
    toast.well_formed = !r.has_error();
    toast
}

#[test]
fn message_for_reminder() {
    let d = build_desktop_notification(
        &reminder(),
        &caps(&["actions", "body-markup"]),
        10,
        0,
        &SoundChoice::default(),
    );
    assert_eq!(d.app_name, "Brulion");
    assert_eq!(d.app_icon, "io.github.januszbit.brulion");
    assert_eq!(d.replaces_id, 0);
    assert_eq!(d.summary, "Kupić mleko i żółty ser");
    // The server reads markup: note text is escaped, never markup.
    assert_eq!(d.body, "Dom &amp; ogród &lt;b&gt; · termin: dziś 18:00");
    assert_eq!(
        d.actions,
        caps(&[
            "default",
            "Open note",
            "snooze",
            "Snooze 10 min",
            "ok",
            "OK"
        ])
    );
    assert_eq!(d.hints.get("urgency"), Some(&HintValue::Byte(1)));
    assert_eq!(
        d.hints.get("desktop-entry"),
        Some(&HintValue::String("io.github.januszbit.brulion".to_owned()))
    );
    assert!(!d.hints.contains_key("sound-name"));
    assert!(!d.hints.contains_key("resident"));
    assert_eq!(d.expire_timeout, -1);
}

#[test]
fn message_of_the_app() {
    // An AI chat's answer (is_message()): Open and OK, nothing to snooze or mark done.
    let mut n = task_reminder();
    n.id = format!("{MESSAGE_ID_PREFIX}AI/2026-11-15 Co jutro.md");
    n.title = "Co jutro".to_owned();
    n.body = "Zapłać czynsz <dziś>".to_owned();
    assert!(is_message(&n));
    assert!(!is_message(&reminder()));

    let d = build_desktop_notification(
        &n,
        &caps(&["actions", "body-markup"]),
        10,
        0,
        &SoundChoice::default(),
    );
    assert_eq!(d.summary, "Co jutro");
    assert_eq!(d.body, "Zapłać czynsz &lt;dziś&gt;");
    assert_eq!(d.actions, caps(&["default", "Open", "ok", "OK"]));

    let toast = read_toast(&build_toast_xml(
        &build_desktop_notification(&n, &toast_caps(), 10, 0, &SoundChoice::default()),
        13,
    ));
    assert!(toast.well_formed);
    assert_eq!(toast.labels, caps(&["OK"]));
}

#[test]
fn message_for_task_reminder() {
    // Done between Snooze and OK (GNOME shows three buttons).
    let d = build_desktop_notification(
        &task_reminder(),
        &caps(&["actions"]),
        10,
        0,
        &SoundChoice::default(),
    );
    assert_eq!(
        d.actions,
        caps(&[
            "default",
            "Open note",
            "snooze",
            "Snooze 10 min",
            "done",
            "Done",
            "ok",
            "OK"
        ])
    );
    assert!(
        build_desktop_notification(&task_reminder(), &[], 10, 0, &SoundChoice::default())
            .actions
            .is_empty()
    );
    // Not a task: no "Done".
    assert!(
        !build_desktop_notification(
            &reminder(),
            &caps(&["actions"]),
            10,
            0,
            &SoundChoice::default()
        )
        .actions
        .iter()
        .any(|a| a == "done")
    );

    // The Windows toast: three buttons, "Done" activates action=done.
    let toast = read_toast(&build_toast_xml(
        &build_desktop_notification(
            &task_reminder(),
            &toast_caps(),
            10,
            0,
            &SoundChoice::default(),
        ),
        12,
    ));
    assert!(toast.well_formed);
    assert_eq!(toast.labels, caps(&["Snooze 10 min", "Done", "OK"]));
    assert_eq!(toast.arguments[1], "brulion-toast:id=12&action=done");
    assert_eq!(parse_toast_arguments(&toast.arguments[1]).action, "done");
}

#[test]
fn message_for_alarm() {
    let d = build_desktop_notification(
        &alarm(),
        &caps(&["actions"]),
        5,
        33,
        &SoundChoice::default(),
    );
    assert_eq!(d.summary, "⏰ Pobudka na lotnisko");
    assert_eq!(d.replaces_id, 33);
    assert_eq!(d.hints.get("urgency"), Some(&HintValue::Byte(2)));
    assert_eq!(
        d.hints.get("sound-name"),
        Some(&HintValue::String("alarm-clock-elapsed".to_owned()))
    );
    assert_eq!(d.hints.get("resident"), Some(&HintValue::Bool(true)));
    assert_eq!(d.expire_timeout, 0);
    assert_eq!(d.actions[3], "Snooze 5 min");
}

#[test]
fn message_without_capabilities() {
    let mut n = reminder();
    let d = build_desktop_notification(&n, &[], 10, 0, &SoundChoice::default());
    assert!(d.actions.is_empty());
    assert_eq!(d.body, n.body);

    n.title = "   ".to_owned();
    assert_eq!(
        build_desktop_notification(&n, &[], 10, 0, &SoundChoice::default()).summary,
        n.body
    );
    n.body.clear();
    assert_eq!(
        build_desktop_notification(&n, &[], 10, 0, &SoundChoice::default()).summary,
        "Reminder"
    );
    n.alarm = true;
    assert_eq!(
        build_desktop_notification(&n, &[], 10, 0, &SoundChoice::default()).summary,
        "⏰ Alarm"
    );
    // Snooze lengths are clamped to the settings' range.
    assert_eq!(
        build_desktop_notification(
            &reminder(),
            &caps(&["actions"]),
            500,
            0,
            &SoundChoice::default()
        )
        .actions[3],
        "Snooze 120 min"
    );
    assert_eq!(
        build_desktop_notification(
            &reminder(),
            &caps(&["actions"]),
            0,
            0,
            &SoundChoice::default()
        )
        .actions[3],
        "Snooze 1 min"
    );
}

#[test]
fn show_and_actions() {
    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 18, 0));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    notifier.set_snooze_minutes(15);
    assert!(!notifier.fires_when_closed());
    assert_eq!(notifier.backend(), "dbus");
    assert!(notifier.can_show());

    notifier.show_now(&reminder());
    assert_eq!(bus.borrow().sent.len(), 1);
    assert_eq!(bus.borrow().sent[0].actions[3], "Snooze 15 min");
    assert_eq!(notifier.shown_count(), 1);
    let first = bus.borrow().next_id;

    // Other programs' notifications share the bus.
    notifier.on_action_invoked(999, "default");
    assert!(notifier.take_events().is_empty());

    notifier.on_action_invoked(first, "snooze");
    let events = notifier.take_events();
    assert_eq!(events.len(), 1);
    match &events[0] {
        NotifierEvent::SnoozeRequested {
            notification,
            minutes,
        } => {
            assert_eq!(notification.id, reminder().id);
            assert_eq!(*minutes, 15);
        }
        other => panic!("unexpected event: {other:?}"),
    }
    assert_eq!(bus.borrow().closed, vec![first]);
    assert_eq!(notifier.shown_count(), 0);
    notifier.on_action_invoked(first, "snooze"); // handled once
    assert!(notifier.take_events().is_empty());

    notifier.show_now(&reminder());
    let next_id = bus.borrow().next_id;
    notifier.on_action_invoked(next_id, "default");
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::Activated {
            path: "journals/2026-10-14.md".to_owned(),
            line: 3,
        }]
    );

    notifier.show_now(&reminder());
    let next_id = bus.borrow().next_id;
    notifier.on_action_invoked(next_id, "ok");
    assert!(notifier.take_events().is_empty());
    assert_eq!(bus.borrow().closed.len(), 3);

    notifier.show_now(&reminder());
    let next_id = bus.borrow().next_id;
    notifier.on_notification_closed(next_id, 2);
    assert_eq!(notifier.shown_count(), 0);
}

#[test]
fn done_action() {
    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 18, 0));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());

    let mut task = task_reminder();
    task.vault = "/home/ewa/Zeszyt ąę".to_owned();
    notifier.show_now(&task);
    let id = bus.borrow().next_id;
    notifier.on_action_invoked(4711, "done"); // another program's notification
    assert!(notifier.take_events().is_empty());

    notifier.on_action_invoked(id, "done");
    let events = notifier.take_events();
    assert_eq!(events.len(), 1);
    match &events[0] {
        NotifierEvent::DoneRequested { notification, day } => {
            assert_eq!(notification.id, task_reminder().id);
            assert_eq!(notification.task_line, Some(2));
            assert_eq!(notification.vault, task.vault);
            assert!(day.is_none()); // today's date, chosen by the shell
        }
        other => panic!("unexpected event: {other:?}"),
    }
    assert_eq!(bus.borrow().closed, vec![id]);
    assert_eq!(notifier.shown_count(), 0);
    notifier.on_action_invoked(id, "done"); // handled once
    assert!(notifier.take_events().is_empty());

    // "Done" on a ringing alarm of a task stops it.
    let mut task_alarm = alarm();
    task_alarm.task_line = Some(0);
    notifier.show_now(&task_alarm);
    assert_eq!(notifier.ringing_count(), 1);
    assert!(notifier.ring_timer_active());
    assert!(
        bus.borrow()
            .sent
            .last()
            .unwrap()
            .actions
            .iter()
            .any(|a| a == "done")
    );
    let id = bus.borrow().next_id;
    notifier.on_action_invoked(id, "done");
    assert_eq!(notifier.ringing_count(), 0);
    assert!(!notifier.ring_timer_active());
    assert_eq!(notifier.take_events().len(), 1);
}

#[test]
fn same_reminder_replaces_its_notification() {
    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 18, 0));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    notifier.show_now(&reminder());
    notifier.show_now(&reminder());
    assert_eq!(bus.borrow().sent.len(), 2);
    assert_eq!(bus.borrow().sent[1].replaces_id, bus.borrow().next_id);
    assert_eq!(notifier.shown_count(), 1);
}

#[test]
fn tray_fallback() {
    let bus = FakeBus::new();
    bus.borrow_mut().fail = true; // no notification daemon answers
    let clock = FakeClock::new(dt(2026, 10, 14, 18, 0));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    notifier.show_now(&reminder());
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::TrayMessageRequested {
            title: "Kupić mleko i żółty ser".to_owned(),
            body: reminder().body,
        }]
    );
    assert_eq!(notifier.shown_count(), 0);

    let mut tray_only = DesktopNotifier::new(None, clock.clock());
    assert_eq!(tray_only.backend(), "none");
    assert!(!tray_only.can_show());
    tray_only.set_tray_available(true);
    assert_eq!(tray_only.backend(), "tray");
    assert!(tray_only.can_show());
    tray_only.show_now(&alarm());
    assert_eq!(
        tray_only.take_events(),
        vec![NotifierEvent::TrayMessageRequested {
            title: "⏰ Pobudka na lotnisko".to_owned(),
            body: "Podróże".to_owned(),
        }]
    );
}

#[test]
fn alarms_ring_until_handled() {
    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 6, 30));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    notifier.set_ring_interval_ms(20);

    notifier.show_now(&alarm());
    let id = bus.borrow().next_id;
    assert_eq!(notifier.ringing_count(), 1);
    assert!(notifier.ring_timer_active());

    notifier.fire_ring_timer();
    notifier.fire_ring_timer();
    assert!(bus.borrow().sent.len() >= 3); // sent again (sound again) …
    assert_eq!(bus.borrow().sent.last().unwrap().replaces_id, id); // … in place
    assert_eq!(
        bus.borrow().sent.last().unwrap().hints.get("sound-name"),
        Some(&HintValue::String("alarm-clock-elapsed".to_owned()))
    );

    // After its ring time it stays on screen, silently.
    clock.advance_secs(61);
    notifier.fire_ring_timer();
    assert_eq!(notifier.ringing_count(), 0);
    assert!(!notifier.ring_timer_active());
    let sent = bus.borrow().sent.len();
    notifier.fire_ring_timer();
    assert_eq!(bus.borrow().sent.len(), sent);
    assert_eq!(notifier.shown_count(), 1);

    // An action stops a ringing alarm at once.
    let mut other = alarm();
    other.id = "1111111111111111".to_owned();
    notifier.show_now(&other);
    assert_eq!(notifier.ringing_count(), 1);
    let other_id = bus.borrow().next_id;
    notifier.on_action_invoked(other_id, "ok");
    assert_eq!(notifier.ringing_count(), 0);

    // Ordinary reminders never ring.
    notifier.show_now(&reminder());
    assert_eq!(notifier.ringing_count(), 0);
}

#[test]
fn activation_token_is_handed_over() {
    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 18, 0));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    notifier.show_now(&reminder());
    let id = bus.borrow().next_id;
    notifier.on_activation_token(id, "token-źdźbło");
    notifier.on_action_invoked(id, "default");
    assert_eq!(
        notifier.take_events(),
        vec![
            NotifierEvent::ActivationToken("token-źdźbło".to_owned()),
            NotifierEvent::Activated {
                path: "journals/2026-10-14.md".to_owned(),
                line: 3,
            },
        ]
    );

    // Tokens of other programs' notifications (the signal is broadcast) are not ours to use.
    notifier.show_now(&reminder());
    let id = bus.borrow().next_id;
    notifier.on_activation_token(4711, "token-innego-programu");
    notifier.on_action_invoked(4711, "default");
    notifier.on_action_invoked(id, "default");
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::Activated {
            path: "journals/2026-10-14.md".to_owned(),
            line: 3,
        }]
    );
}

#[test]
fn toast_xml_rows() {
    let buttons = caps(&["Snooze 10 min", "OK"]);
    let reminder_texts = caps(&[
        "Kupić mleko i żółty ser",
        "Dom & ogród <b> · termin: dziś 18:00",
    ]);
    let alarm_texts = caps(&["⏰ Pobudka na lotnisko", "Podróże"]);
    let custom = |uri: &str| SoundChoice::new(SoundMode::Custom, uri, "");
    let event = |name: &str| format!("ms-winsoundevent:Notification.{name}");

    let mut markup = reminder();
    markup.title = "Zadzwonić do pani Łucji — żółć, ęą <b>&\"'".to_owned();
    markup.body = "<i>&amp; \"cytat\" 'apostrof'</i> ]]> <!-- x -->".to_owned();

    // Note: Rust &str cannot hold lone UTF-16 surrogates (R5); control chars and U+FFFE are tested.
    let mut control = reminder();
    control.title = "Linia\u{0001} dwa\u{0007}".to_owned();
    control.body = "a\u{0000}bc 😀 \t\u{FFFE}".to_owned();

    let mut untitled = alarm();
    untitled.title.clear();
    untitled.body.clear();

    struct Row {
        name: &'static str,
        notification: ScheduledNotification,
        caps: Vec<String>,
        sound: SoundChoice,
        scenario: &'static str,
        duration: &'static str,
        texts: Vec<String>,
        labels: Vec<String>,
        audio_src: String,
        loop_sound: bool,
    }

    let rows = vec![
        Row {
            name: "reminder",
            notification: reminder(),
            caps: toast_caps(),
            sound: SoundChoice::default(),
            scenario: "",
            duration: "long",
            texts: reminder_texts.clone(),
            labels: buttons.clone(),
            audio_src: String::new(),
            loop_sound: false,
        },
        Row {
            name: "alarm",
            notification: alarm(),
            caps: toast_caps(),
            sound: SoundChoice::default(),
            scenario: "alarm",
            duration: "",
            texts: alarm_texts.clone(),
            labels: buttons.clone(),
            audio_src: event("Looping.Alarm"),
            loop_sound: true,
        },
        Row {
            name: "alarm, silent",
            notification: alarm(),
            caps: toast_caps(),
            sound: SoundChoice::new(SoundMode::Silent, "", ""),
            scenario: "alarm",
            duration: "",
            texts: alarm_texts.clone(),
            labels: buttons.clone(),
            audio_src: "silent".to_owned(),
            loop_sound: false,
        },
        Row {
            name: "alarm, Looping.Alarm3",
            notification: alarm(),
            caps: toast_caps(),
            sound: custom("Looping.Alarm3"),
            scenario: "alarm",
            duration: "",
            texts: alarm_texts.clone(),
            labels: buttons.clone(),
            audio_src: event("Looping.Alarm3"),
            loop_sound: true,
        },
        Row {
            name: "alarm, a short sound",
            notification: alarm(),
            caps: toast_caps(),
            sound: custom("Reminder"),
            scenario: "alarm",
            duration: "",
            texts: alarm_texts.clone(),
            labels: buttons.clone(),
            audio_src: event("Reminder"),
            loop_sound: false,
        },
        Row {
            name: "alarm, a sound file",
            notification: alarm(),
            caps: toast_caps(),
            sound: custom("file:///C:/D%C5%BAwi%C4%99ki/budzik.wav"),
            scenario: "alarm",
            duration: "",
            texts: alarm_texts.clone(),
            labels: buttons.clone(),
            audio_src: String::new(),
            loop_sound: false,
        },
        Row {
            name: "reminder, Looping.Call2: once",
            notification: reminder(),
            caps: toast_caps(),
            sound: custom("Looping.Call2"),
            scenario: "",
            duration: "long",
            texts: reminder_texts.clone(),
            labels: buttons.clone(),
            audio_src: event("Looping.Call2"),
            loop_sound: false,
        },
        Row {
            name: "reminder, Linux theme name",
            notification: reminder(),
            caps: toast_caps(),
            sound: custom("bell"),
            scenario: "",
            duration: "long",
            texts: reminder_texts.clone(),
            labels: buttons.clone(),
            audio_src: String::new(),
            loop_sound: false,
        },
        Row {
            name: "reminder, Linux name with a Windows sound",
            notification: reminder(),
            caps: toast_caps(),
            sound: custom("message-new-instant"),
            scenario: "",
            duration: "long",
            texts: reminder_texts.clone(),
            labels: buttons.clone(),
            audio_src: event("IM"),
            loop_sound: false,
        },
        Row {
            name: "reminder, unknown name",
            notification: reminder(),
            caps: toast_caps(),
            sound: custom("Looping.Alarm11"),
            scenario: "",
            duration: "long",
            texts: reminder_texts.clone(),
            labels: buttons.clone(),
            audio_src: String::new(),
            loop_sound: false,
        },
        Row {
            name: "reminder, silent",
            notification: reminder(),
            caps: toast_caps(),
            sound: SoundChoice::new(SoundMode::Silent, "", ""),
            scenario: "",
            duration: "long",
            texts: reminder_texts,
            labels: buttons.clone(),
            audio_src: "silent".to_owned(),
            loop_sound: false,
        },
        Row {
            name: "markup is text",
            texts: vec![markup.title.clone(), markup.body.clone()],
            notification: markup,
            caps: toast_caps(),
            sound: SoundChoice::default(),
            scenario: "",
            duration: "long",
            labels: buttons.clone(),
            audio_src: String::new(),
            loop_sound: false,
        },
        Row {
            name: "characters XML cannot carry",
            notification: control,
            caps: toast_caps(),
            sound: SoundChoice::default(),
            scenario: "",
            duration: "long",
            texts: caps(&["Linia dwa", "abc 😀 \t"]),
            labels: buttons,
            audio_src: String::new(),
            loop_sound: false,
        },
        Row {
            name: "alarm without actions or text",
            notification: untitled,
            caps: Vec::new(),
            sound: SoundChoice::default(),
            scenario: "",
            duration: "long",
            texts: caps(&["⏰ Alarm"]),
            labels: Vec::new(),
            audio_src: event("Looping.Alarm"),
            loop_sound: false,
        },
    ];

    for row in &rows {
        let message = build_desktop_notification(&row.notification, &row.caps, 10, 0, &row.sound);
        let xml = build_toast_xml(&message, 42);
        let toast = read_toast(&xml);
        assert!(toast.well_formed, "{}: {xml}", row.name);
        assert_eq!(toast.root, "toast", "{}", row.name);
        assert_eq!(
            toast.attributes.get("launch").map(String::as_str),
            Some("brulion-toast:id=42&action=default"),
            "{}",
            row.name
        );
        assert_eq!(
            toast
                .attributes
                .get("scenario")
                .map(String::as_str)
                .unwrap_or(""),
            row.scenario,
            "{}",
            row.name
        );
        assert_eq!(
            toast
                .attributes
                .get("duration")
                .map(String::as_str)
                .unwrap_or(""),
            row.duration,
            "{}",
            row.name
        );
        assert_eq!(toast.texts, row.texts, "{}", row.name);
        assert_eq!(toast.labels, row.labels, "{}", row.name);
        if !row.labels.is_empty() {
            assert_eq!(
                toast.arguments,
                caps(&[
                    "brulion-toast:id=42&action=snooze",
                    "brulion-toast:id=42&action=ok",
                ]),
                "{}",
                row.name
            );
            assert_eq!(
                toast.activation_types,
                caps(&["foreground", "foreground"]),
                "{}",
                row.name
            );
        }
        if row.audio_src.is_empty() {
            assert!(!toast.has_audio, "{}: {xml}", row.name);
        } else if row.audio_src == "silent" {
            assert_eq!(
                toast.audio.get("silent").map(String::as_str),
                Some("true"),
                "{}",
                row.name
            );
            assert!(!toast.audio.contains_key("src"), "{}", row.name);
        } else {
            assert_eq!(
                toast.audio.get("src").map(String::as_str),
                Some(row.audio_src.as_str()),
                "{}",
                row.name
            );
            assert_eq!(
                toast.audio.get("loop").map(String::as_str).unwrap_or(""),
                if row.loop_sound { "true" } else { "" },
                "{}",
                row.name
            );
        }
        assert_eq!(
            toast_loops_its_sound(&message),
            row.loop_sound,
            "{}",
            row.name
        );
        assert!(!xml.contains("<b>"), "{}", row.name);
        assert!(!xml.contains("<i>"), "{}", row.name);
    }
}

#[test]
fn toast_xml_actions_and_samples() {
    // Every known action becomes a button; unknown ones do not.
    let mut d =
        build_desktop_notification(&reminder(), &toast_caps(), 5, 0, &SoundChoice::default());
    d.actions
        .extend(caps(&["done", "Zrobione", "rm -rf", "Zło"]));
    let toast = read_toast(&build_toast_xml(&d, u32::MAX));
    assert!(toast.well_formed);
    assert_eq!(toast.labels, caps(&["Snooze 5 min", "OK", "Zrobione"]));
    assert_eq!(
        toast.arguments.last().unwrap(),
        "brulion-toast:id=4294967295&action=done"
    );
    let done = parse_toast_arguments(toast.arguments.last().unwrap());
    assert!(done.valid);
    assert_eq!(done.id, u32::MAX);
    assert_eq!(done.action, "done");

    // A reminder that waits for the user (expire timeout 0) stays on screen too.
    let mut d =
        build_desktop_notification(&reminder(), &toast_caps(), 5, 0, &SoundChoice::default());
    d.expire_timeout = 0;
    assert_eq!(
        read_toast(&build_toast_xml(&d, 1))
            .attributes
            .get("scenario")
            .map(String::as_str),
        Some("reminder")
    );

    // "Play sample": a passing toast without buttons; the alarm's sample sounds like an alarm.
    for kind in [SoundKind::Reminder, SoundKind::Alarm] {
        let toast = read_toast(&build_toast_xml(
            &build_sound_preview(kind, &SoundChoice::default(), 0),
            9,
        ));
        assert!(toast.well_formed);
        assert!(!toast.attributes.contains_key("scenario"));
        assert!(!toast.attributes.contains_key("duration"));
        assert!(toast.labels.is_empty());
        assert_eq!(toast.has_audio, kind == SoundKind::Alarm);
        if kind == SoundKind::Alarm {
            assert_eq!(
                toast.audio.get("src").map(String::as_str),
                Some("ms-winsoundevent:Notification.Looping.Alarm")
            );
            assert!(!toast.audio.contains_key("loop"));
        }
    }
    let toast = read_toast(&build_toast_xml(
        &build_sound_preview(
            SoundKind::Reminder,
            &SoundChoice::new(SoundMode::Custom, "Mail", ""),
            0,
        ),
        9,
    ));
    assert_eq!(
        toast.audio.get("src").map(String::as_str),
        Some("ms-winsoundevent:Notification.Mail")
    );
}

#[test]
fn toast_sounds() {
    let sounds = windows_toast_sounds();
    assert_eq!(sounds.len(), 25);
    assert_eq!(sounds[0], "Default");
    assert!(sounds.iter().any(|s| s == "Looping.Alarm"));
    assert!(sounds.iter().any(|s| s == "Looping.Alarm10"));
    assert!(sounds.iter().any(|s| s == "Looping.Call10"));
    assert!(!sounds.iter().any(|s| s == "Looping.Alarm1"));
    for sound in &sounds {
        assert_eq!(windows_toast_sound_for(sound), *sound);
        assert!(!is_sound_file(sound));
    }
    assert_eq!(
        windows_toast_sound_for(default_alarm_theme_sound()),
        "Looping.Alarm"
    );
    assert_eq!(
        windows_toast_sound_for("phone-incoming-call"),
        "Looping.Call"
    );
    assert!(windows_toast_sound_for("bell").is_empty());
    assert!(windows_toast_sound_for("default").is_empty()); // case matters
    assert!(windows_toast_sound_for("").is_empty());
}

#[test]
fn toast_arguments_rows() {
    let rows: &[(&str, &str, bool, u32, &str)] = &[
        (
            "click",
            "brulion-toast:id=7&action=default",
            true,
            7,
            "default",
        ),
        (
            "snooze",
            "brulion-toast:id=101&action=snooze",
            true,
            101,
            "snooze",
        ),
        ("ok", "brulion-toast:id=1&action=ok", true, 1, "ok"),
        ("done", "brulion-toast:id=3&action=done", true, 3, "done"),
        (
            "largest id",
            "brulion-toast:id=4294967295&action=ok",
            true,
            u32::MAX,
            "ok",
        ),
        (
            "leading zeros",
            "brulion-toast:id=0007&action=ok",
            true,
            7,
            "ok",
        ),
        ("empty", "", false, 0, ""),
        ("prefix only", "brulion-toast:", false, 0, ""),
        ("another prefix", "toast:id=7&action=ok", false, 0, ""),
        (
            "upper-case prefix",
            "BRULION-TOAST:id=7&action=ok",
            false,
            0,
            "",
        ),
        ("id 0", "brulion-toast:id=0&action=ok", false, 0, ""),
        ("negative id", "brulion-toast:id=-1&action=ok", false, 0, ""),
        ("plus sign", "brulion-toast:id=+5&action=ok", false, 0, ""),
        ("space", "brulion-toast:id= 5&action=ok", false, 0, ""),
        (
            "too large",
            "brulion-toast:id=4294967296&action=ok",
            false,
            0,
            "",
        ),
        (
            "far too large",
            "brulion-toast:id=99999999999&action=ok",
            false,
            0,
            "",
        ),
        ("hex", "brulion-toast:id=0x1f&action=ok", false, 0, ""),
        ("other digits", "brulion-toast:id=٣&action=ok", false, 0, ""),
        ("no id", "brulion-toast:id=&action=ok", false, 0, ""),
        (
            "unknown action",
            "brulion-toast:id=7&action=drzemka",
            false,
            0,
            "",
        ),
        ("empty action", "brulion-toast:id=7&action=", false, 0, ""),
        ("no action", "brulion-toast:id=7", false, 0, ""),
        ("swapped", "brulion-toast:action=ok&id=7", false, 0, ""),
        (
            "extra &",
            "brulion-toast:id=7&action=ok&path=/etc",
            false,
            0,
            "",
        ),
        (
            "injected quote",
            "brulion-toast:id=7&action=ok\"",
            false,
            0,
            "",
        ),
        (
            "trailing space",
            "brulion-toast:id=7&action=ok ",
            false,
            0,
            "",
        ),
    ];

    for &(name, arguments, valid, id, action) in rows {
        let activation = parse_toast_arguments(arguments);
        assert_eq!(activation.valid, valid, "{name}");
        assert_eq!(activation.id, id, "{name}");
        assert_eq!(activation.action, action, "{name}");
        if valid {
            let again = parse_toast_arguments(&toast_arguments(id, action));
            assert!(again.valid, "{name}");
            assert_eq!(again.id, id, "{name}");
            assert_eq!(again.action, action, "{name}");
        }
    }
}

#[test]
fn toast_permission_rows() {
    let rows = [
        ("allowed", true, ToastSetting::Enabled, true),
        ("not known yet", true, ToastSetting::Unknown, true),
        (
            "off for Brulion",
            true,
            ToastSetting::DisabledForApplication,
            false,
        ),
        (
            "off for all apps",
            true,
            ToastSetting::DisabledForUser,
            false,
        ),
        (
            "group policy",
            true,
            ToastSetting::DisabledByGroupPolicy,
            false,
        ),
        ("manifest", true, ToastSetting::DisabledByManifest, false),
        ("unregistered", false, ToastSetting::Enabled, false),
        (
            "unregistered, not known",
            false,
            ToastSetting::Unknown,
            false,
        ),
    ];
    for (name, registered, setting, allowed) in rows {
        assert_eq!(toasts_allowed(registered, setting), allowed, "{name}");
    }
}

#[test]
fn bus_that_rings_itself() {
    let bus = FakeBus::windows_like();
    let clock = FakeClock::new(dt(2026, 10, 14, 6, 30));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    assert_eq!(notifier.backend(), "toast");
    assert_eq!(notifier.theme_sounds(), windows_toast_sounds());
    assert!(!notifier.supports_sound_files());
    assert!(notifier.sound_modes().contains(&SoundMode::Custom));

    notifier.set_ring_interval_ms(20);
    notifier.set_sounds(
        SoundChoice::default(),
        SoundChoice::new(SoundMode::Custom, "Looping.Alarm3", ""),
    );
    notifier.show_now(&alarm());
    let id = bus.borrow().next_id;
    assert_eq!(bus.borrow().sent.len(), 1);
    assert_eq!(
        bus.borrow().sent[0].hints.get("sound-name"),
        Some(&HintValue::String("Looping.Alarm3".to_owned()))
    );
    assert_eq!(notifier.ringing_count(), 1);

    // Rings by itself: firing the timer does not re-send.
    notifier.fire_ring_timer();
    notifier.fire_ring_timer();
    assert_eq!(bus.borrow().sent.len(), 1);
    assert_eq!(notifier.ringing_count(), 1);

    clock.advance_secs(61);
    notifier.fire_ring_timer();
    assert_eq!(notifier.ringing_count(), 0);
    assert_eq!(bus.borrow().sent.len(), 2);
    assert_eq!(bus.borrow().sent.last().unwrap().replaces_id, id);
    assert_eq!(
        bus.borrow()
            .sent
            .last()
            .unwrap()
            .hints
            .get("suppress-sound"),
        Some(&HintValue::Bool(true))
    );
    assert!(
        !bus.borrow()
            .sent
            .last()
            .unwrap()
            .hints
            .contains_key("sound-name")
    );
    assert_eq!(
        bus.borrow().sent.last().unwrap().actions,
        bus.borrow().sent[0].actions
    );
    notifier.fire_ring_timer();
    assert_eq!(bus.borrow().sent.len(), 2);
    assert_eq!(notifier.shown_count(), 1);

    // An action before the time is over: no silent copy.
    let mut other = alarm();
    other.id = "2222222222222222".to_owned();
    notifier.show_now(&other);
    assert_eq!(notifier.ringing_count(), 1);
    let other_id = bus.borrow().next_id;
    notifier.on_action_invoked(other_id, "snooze");
    assert_eq!(notifier.ringing_count(), 0);
    clock.advance_secs(600);
    notifier.fire_ring_timer();
    assert_eq!(bus.borrow().sent.len(), 3);
}

#[test]
fn bus_that_rings_itself_short_sound() {
    let bus = FakeBus::windows_like();
    let clock = FakeClock::new(dt(2026, 10, 14, 6, 30));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    notifier.set_ring_interval_ms(20);
    notifier.set_sounds(
        SoundChoice::default(),
        SoundChoice::new(SoundMode::Custom, "Mail", ""),
    );
    notifier.show_now(&alarm());
    let id = bus.borrow().next_id;
    assert_eq!(notifier.ringing_count(), 1);
    assert!(!toast_loops_its_sound(&bus.borrow().sent[0]));

    notifier.fire_ring_timer();
    notifier.fire_ring_timer();
    assert!(bus.borrow().sent.len() >= 3);
    for sent in &bus.borrow().sent {
        assert_eq!(
            sent.hints.get("sound-name"),
            Some(&HintValue::String("Mail".to_owned()))
        );
        assert_ne!(
            sent.hints.get("suppress-sound"),
            Some(&HintValue::Bool(true))
        );
    }
    assert_eq!(bus.borrow().sent.last().unwrap().replaces_id, id);

    clock.advance_secs(61);
    notifier.fire_ring_timer();
    assert_eq!(notifier.ringing_count(), 0);
    let sent = bus.borrow().sent.len();
    notifier.fire_ring_timer();
    assert_eq!(bus.borrow().sent.len(), sent); // nothing more, not even a silent copy
    assert_ne!(
        bus.borrow()
            .sent
            .last()
            .unwrap()
            .hints
            .get("suppress-sound"),
        Some(&HintValue::Bool(true))
    );
    assert_eq!(notifier.shown_count(), 1);

    // Switched to a looping sound while it rings: sent once more (looping), then left alone,
    // and a silent copy when the time is over.
    let mut other = alarm();
    other.id = "3333333333333333".to_owned();
    notifier.show_now(&other);
    let other_id = bus.borrow().next_id;
    notifier.set_sounds(
        SoundChoice::default(),
        SoundChoice::new(SoundMode::Custom, "Looping.Alarm2", ""),
    );
    notifier.fire_ring_timer();
    assert_eq!(
        bus.borrow().sent.last().unwrap().hints.get("sound-name"),
        Some(&HintValue::String("Looping.Alarm2".to_owned()))
    );
    assert_eq!(bus.borrow().sent.last().unwrap().replaces_id, other_id);
    let looped = bus.borrow().sent.len();
    notifier.fire_ring_timer();
    notifier.fire_ring_timer();
    assert_eq!(bus.borrow().sent.len(), looped);
    assert_eq!(notifier.ringing_count(), 1);

    clock.advance_secs(61);
    notifier.fire_ring_timer();
    assert_eq!(notifier.ringing_count(), 0);
    assert_eq!(bus.borrow().sent.len(), looped + 1);
    assert_eq!(
        bus.borrow()
            .sent
            .last()
            .unwrap()
            .hints
            .get("suppress-sound"),
        Some(&HintValue::Bool(true))
    );
}

#[test]
fn android_payload() {
    let a = reminder();
    let mut b = alarm();
    b.native_id = 0; // derived from the id
    b.ring_minutes = 99; // clamped to 60
    b.line = 0;

    let payload = android_reminder_payload(&[a.clone(), b.clone()]);
    assert_eq!(payload.len(), 2);
    let first = payload[0].as_object().unwrap();
    assert_eq!(first.value("id").to_int(), 4242);
    assert_eq!(first.value("title").to_qstring(), "Kupić mleko i żółty ser");
    assert_eq!(first.value("body").to_qstring(), a.body);
    assert_eq!(
        first.value("at").to_integer(),
        a.at.timestamp().as_millisecond()
    );
    assert!(first.value("at").is_double());
    assert!(!first.value("alarm").to_bool());
    assert_eq!(first.value("ringMinutes").to_int(), 10);
    assert_eq!(first.value("path").to_qstring(), "journals/2026-10-14.md");
    assert_eq!(first.value("line").to_int(), 3);

    let second = payload[1].as_object().unwrap();
    assert_eq!(second.value("id").to_int(), native_id_for(&b.id));
    assert!(second.value("id").to_int() > 0);
    assert!(second.value("alarm").to_bool());
    assert_eq!(second.value("ringMinutes").to_int(), 60);
    assert_eq!(second.value("line").to_int(), 0);
    assert!(android_reminder_payload(&[]).is_empty());

    // The occurrence ("Done" names it): its id and wall-clock time, and whether it is on a task.
    assert_eq!(first.value("key").to_qstring(), a.id);
    assert_eq!(first.value("local").to_qstring(), "2026-10-14T18:00");
    assert!(!first.value("task").to_bool());

    let mut task = task_reminder();
    task.at = dt(2026, 10, 25, 2, 30); // DST fall-back night in Europe/Warsaw
    let item = android_reminder_item(&task);
    assert!(item.value("task").to_bool());
    assert_eq!(item.value("local").to_qstring(), "2026-10-25T02:30");

    // The notebook: Android keeps a tap queued until it is open.
    assert_eq!(first.value("vault").to_qstring(), "");
    task.vault = "/home/ewa/Notatki-źródła".to_owned();
    assert_eq!(
        android_reminder_item(&task).value("vault").to_qstring(),
        "/home/ewa/Notatki-źródła"
    );
}

#[test]
fn android_timer_payload() {
    let mut rest = ScheduledNotification::new(
        "brulion-timer:/home/ewa/Notatki-źródła:silownia",
        dts(2026, 11, 20, 18, 1, 30, 250),
    );
    rest.native_id = native_id_for(&rest.id);
    rest.title = "Przerwa is over".to_owned();
    rest.body = "Czas na kolejną serię.".to_owned();
    rest.task_line = Some(4); // (never "Done")
    rest.alarm = true; // (never an alarm)
    rest.vault = "/home/ewa/Notatki-źródła".to_owned();

    let item = android_timer_item(&rest);
    assert!(item.value("timer").to_bool());
    assert_eq!(item.value("id").to_int(), rest.native_id);
    assert_eq!(
        item.value("at").to_integer(),
        rest.at.timestamp().as_millisecond()
    );
    assert!(!item.value("task").to_bool());
    assert!(!item.value("alarm").to_bool());
    assert_eq!(item.value("title").to_qstring(), "Przerwa is over");
    assert_eq!(item.value("body").to_qstring(), "Czas na kolejną serię.");
    assert_eq!(item.value("path").to_qstring(), "");
    assert_eq!(item.value("vault").to_qstring(), rest.vault);
    // A reminder's item is no timer.
    assert!(!android_reminder_item(&reminder()).contains_key("timer"));
}

#[test]
fn android_message_payload() {
    let mut question = ScheduledNotification::new(
        "brulion-message:AI/2026-11-28 Remont.md",
        dts(2026, 11, 28, 18, 0, 1, 0),
    );
    question.native_id = native_id_for(&question.id);
    question.title = "Remont".to_owned();
    question.body = "Claude Code pyta: Zapisać Zgoda.md?".to_owned();
    question.path = "AI/2026-11-28 Remont.md".to_owned();
    question.task_line = Some(2); // (never "Done")
    question.alarm = true;
    question.ring_minutes = 2;

    let item = android_message_item(&question);
    assert!(item.value("timer").to_bool());
    assert!(!item.value("task").to_bool());
    assert!(item.value("alarm").to_bool());
    assert_eq!(item.value("ringMinutes").to_int(), 2);
    assert_eq!(item.value("path").to_qstring(), question.path);
    assert_eq!(item.value("body").to_qstring(), question.body);

    question.alarm = false;
    let item = android_message_item(&question);
    assert!(!item.value("alarm").to_bool());
    assert!(item.value("timer").to_bool());
}

#[test]
fn timers_armed_apart() {
    let clock = FakeClock::new(dt(2026, 11, 20, 18, 0));
    let mut notifier = DesktopNotifier::new(None, clock.clock());

    let mut rest = ScheduledNotification::new(
        "brulion-timer:a:silownia",
        clock
            .now()
            .checked_add(SignedDuration::from_secs(120))
            .unwrap(),
    );
    rest.title = "Przerwa is over".to_owned();
    let mut focus = rest.clone();
    focus.id = "brulion-timer:a:skupienie".to_owned();
    focus.at = rest.at.checked_add(SignedDuration::from_secs(-60)).unwrap();

    assert!(!notifier.arm_timer(rest.clone()));
    assert!(!notifier.arm_timer(focus.clone()));
    assert_eq!(notifier.timers().len(), 2);
    assert_eq!(notifier.timers()[0].id, focus.id); // soonest first

    notifier.schedule(&[reminder()]);
    notifier.schedule(&[]);
    assert_eq!(notifier.timers().len(), 2);

    rest.at = rest
        .at
        .checked_add(SignedDuration::from_secs(-100))
        .unwrap();
    assert!(!notifier.arm_timer(rest.clone()));
    assert_eq!(notifier.timers().len(), 2);
    assert_eq!(notifier.timers()[0].id, rest.id);

    notifier.cancel_timer(&rest.id);
    assert_eq!(notifier.timers().len(), 1);
    notifier.cancel_timer("brulion-timer:a:nic"); // unknown: nothing
    assert_eq!(notifier.timers().len(), 1);
}

#[test]
fn android_done_requests_parsed() {
    let obj = |pairs: &[(&str, Value)]| {
        let mut o = Object::new();
        for (k, v) in pairs {
            o.insert(*k, v.clone());
        }
        Value::Object(o)
    };

    let array = vec![
        obj(&[
            ("key", Value::from("aaaabbbbccccdddd")),
            ("local", Value::from("2026-10-25T02:30")),
            ("path", Value::from("dziennik/Łódź.md")),
            ("line", Value::from(4)),
            ("title", Value::from("Zapłacić za źródło wody")),
            ("day", Value::from("2026-10-26")),
            ("vault", Value::from("zeszyt-ąę")),
        ]),
        // No day (or a broken one): completed with today's date.
        obj(&[
            ("key", Value::from("k2")),
            ("local", Value::from("2026-10-14T09:00")),
            ("path", Value::from("a.md")),
            ("line", Value::from(-3)),
            ("day", Value::from("wczoraj")),
        ]),
        // Broken: no key, no note, no or malformed time, not an object.
        obj(&[
            ("local", Value::from("2026-10-14T09:00")),
            ("path", Value::from("a.md")),
        ]),
        obj(&[
            ("key", Value::from("k")),
            ("local", Value::from("2026-10-14T09:00")),
        ]),
        obj(&[("key", Value::from("k")), ("path", Value::from("a.md"))]),
        obj(&[
            ("key", Value::from("k")),
            ("local", Value::from("2026-13-14T09:00")),
            ("path", Value::from("a.md")),
        ]),
        Value::from(7),
    ];

    let tz = warsaw();
    let requests = android_done_requests(&array, &tz);
    assert_eq!(requests.len(), 2);

    let n = &requests[0].notification;
    assert_eq!(n.id, "aaaabbbbccccdddd");
    assert_eq!(n.at, dt(2026, 10, 25, 2, 30)); // local wall-clock time on DST fall-back night
    assert_eq!(n.at.time_zone().iana_name(), Some("Europe/Warsaw"));
    assert_eq!(n.path, "dziennik/Łódź.md");
    assert_eq!(n.line, 4);
    assert_eq!(n.title, "Zapłacić za źródło wody");
    assert_eq!(requests[0].day, Some(date(2026, 10, 26)));
    assert_eq!(n.vault, "zeszyt-ąę");

    assert_eq!(requests[1].notification.line, 0);
    assert_eq!(requests[1].notification.vault, "");
    assert!(requests[1].day.is_none());
    assert!(android_done_requests(&[], &tz).is_empty());

    // What the payload sends comes back as the same occurrence.
    let mut task = task_reminder();
    task.vault = "zeszyt-ąę".to_owned();
    let mut tapped = android_reminder_item(&task);
    tapped.insert("day", "2026-10-14");
    let back = &android_done_requests(&[Value::Object(tapped)], &tz)[0];
    assert_eq!(back.notification.id, task.id);
    assert_eq!(back.notification.at, task.at);
    assert_eq!(back.notification.path, task.path);
    assert_eq!(back.notification.line, task.line);
    assert_eq!(back.notification.vault, task.vault);
}

#[test]
fn sound_choice_keys() {
    for mode in [
        SoundMode::Default,
        SoundMode::Custom,
        SoundMode::VibrateOnly,
        SoundMode::Silent,
    ] {
        assert_eq!(sound_mode_from_key(sound_mode_key(mode)), Some(mode));
    }
    assert_eq!(sound_mode_from_key("głośno"), None);
    assert_eq!(sound_mode_from_key(""), None);

    assert_eq!(sound_kind_from_key("alarm"), Some(SoundKind::Alarm));
    assert_eq!(sound_kind_key(SoundKind::Reminder), "reminder");
    assert_eq!(sound_kind_from_key("budzik"), None);

    let padded = SoundChoice::new(SoundMode::Custom, "  bell \n", "  Dzwonek   szkolny ");
    assert_eq!(
        normalized_sound(padded),
        SoundChoice::new(SoundMode::Custom, "bell", "Dzwonek szkolny")
    );
    assert_eq!(
        normalized_sound(SoundChoice::new(SoundMode::Custom, "   ", "")).mode,
        SoundMode::Default
    );

    let remembered = SoundChoice::new(SoundMode::Silent, "content://media/27", "Żuraw");
    assert_eq!(normalized_sound(remembered.clone()), remembered);
    assert!(!remembered.is_custom());
    assert_eq!(sound_from_json(&sound_to_json(&remembered)), remembered);

    let mut nonsense = Object::new();
    nonsense.insert("mode", "nonsense");
    assert_eq!(sound_from_json(&nonsense), SoundChoice::default());
    assert_eq!(sound_from_json(&Object::new()), SoundChoice::default());
}

#[test]
fn sound_files() {
    assert!(is_sound_file(
        "file:///home/ja/D%C5%BAwi%C4%99ki/%C4%87ma.oga"
    ));
    assert!(is_sound_file(
        "/usr/share/sounds/freedesktop/stereo/bell.oga"
    ));
    assert!(!is_sound_file("bell"));
    assert!(!is_sound_file("content://media/internal/audio/media/27"));
    assert_eq!(
        sound_file_path("file:///home/ja/D%C5%BAwi%C4%99ki/%C4%87ma%20nocna.oga"),
        "/home/ja/Dźwięki/ćma nocna.oga"
    );
    assert_eq!(
        sound_file_path("/home/ja/./Dźwięki//dzwonek.wav"),
        "/home/ja/Dźwięki/dzwonek.wav"
    );
    assert_eq!(sound_file_path("bell"), "");
    assert!(
        desktop_theme_sounds()
            .iter()
            .any(|s| s == default_alarm_theme_sound())
    );
    assert_eq!(desktop_theme_sounds().len(), 5);
}

#[test]
fn desktop_sound_hints_rows() {
    let file = "file:///home/ja/D%C5%BAwi%C4%99ki/%C5%BCuraw.oga";
    let path = "/home/ja/Dźwięki/żuraw.oga";
    let rows = [
        (
            "reminder default",
            false,
            SoundMode::Default,
            "",
            "",
            "",
            false,
        ),
        (
            "reminder theme",
            false,
            SoundMode::Custom,
            "message-new-instant",
            "message-new-instant",
            "",
            false,
        ),
        (
            "reminder file",
            false,
            SoundMode::Custom,
            file,
            "",
            path,
            false,
        ),
        (
            "reminder silent",
            false,
            SoundMode::Silent,
            "bell",
            "",
            "",
            true,
        ),
        (
            "reminder vibrate",
            false,
            SoundMode::VibrateOnly,
            "",
            "",
            "",
            true,
        ),
        (
            "alarm default",
            true,
            SoundMode::Default,
            "",
            "alarm-clock-elapsed",
            "",
            false,
        ),
        (
            "alarm theme",
            true,
            SoundMode::Custom,
            "phone-incoming-call",
            "phone-incoming-call",
            "",
            false,
        ),
        ("alarm file", true, SoundMode::Custom, path, "", path, false),
        (
            "alarm custom without uri",
            true,
            SoundMode::Custom,
            "",
            "alarm-clock-elapsed",
            "",
            false,
        ),
        ("alarm silent", true, SoundMode::Silent, "", "", "", true),
    ];

    for (name, is_alarm, mode, uri, sound_name, sound_file, suppress) in rows {
        let n = if is_alarm { alarm() } else { reminder() };
        let sound = SoundChoice::new(mode, uri, "");
        let d = build_desktop_notification(&n, &caps(&["actions", "sound"]), 10, 0, &sound);
        assert_eq!(
            d.hints
                .get("sound-name")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            sound_name,
            "{name}"
        );
        assert_eq!(
            d.hints.contains_key("sound-name"),
            !sound_name.is_empty(),
            "{name}"
        );
        assert_eq!(
            d.hints
                .get("sound-file")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            sound_file,
            "{name}"
        );
        assert_eq!(
            d.hints.contains_key("sound-file"),
            !sound_file.is_empty(),
            "{name}"
        );
        assert_eq!(
            d.hints
                .get("suppress-sound")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            suppress,
            "{name}"
        );
        assert_eq!(d.hints.contains_key("suppress-sound"), suppress, "{name}");
        assert_eq!(
            d.hints.get("urgency"),
            Some(&HintValue::Byte(if is_alarm { 2 } else { 1 })),
            "{name}"
        );
        assert_eq!(
            d.hints
                .get("resident")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            is_alarm,
            "{name}"
        );
        assert_eq!(d.expire_timeout, if is_alarm { 0 } else { -1 }, "{name}");
        assert_eq!(d.actions.len(), 6, "{name}");

        // Sample notification of "Play sample":
        let kind = if is_alarm {
            SoundKind::Alarm
        } else {
            SoundKind::Reminder
        };
        let sample = build_sound_preview(kind, &sound, 7);
        assert_eq!(
            sample
                .hints
                .get("sound-name")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            sound_name,
            "{name} sample"
        );
        assert_eq!(
            sample
                .hints
                .get("sound-file")
                .and_then(|v| v.as_str())
                .unwrap_or(""),
            sound_file,
            "{name} sample"
        );
        assert_eq!(
            sample
                .hints
                .get("suppress-sound")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
            suppress,
            "{name} sample"
        );
        assert_eq!(
            sample.hints.get("urgency"),
            Some(&HintValue::Byte(1)),
            "{name} sample"
        );
        assert_eq!(
            sample.hints.get("transient"),
            Some(&HintValue::Bool(true)),
            "{name} sample"
        );
        assert!(!sample.hints.contains_key("resident"), "{name} sample");
        assert!(sample.actions.is_empty(), "{name} sample");
        assert_eq!(sample.replaces_id, 7, "{name} sample");
        assert!(sample.expire_timeout > 0, "{name} sample");
        assert_eq!(
            sample.summary,
            if is_alarm {
                "⏰ Alarm sound"
            } else {
                "Reminder sound"
            },
            "{name} sample"
        );
    }
}

#[test]
fn desktop_notifier_plays_the_chosen_sounds() {
    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 6, 30));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    assert_eq!(
        notifier.sound_modes(),
        vec![SoundMode::Default, SoundMode::Custom, SoundMode::Silent]
    );
    assert!(notifier.supports_sound_files());
    assert!(!notifier.has_system_sound_picker());
    assert!(!notifier.has_system_sound_settings());
    assert_eq!(notifier.theme_sounds(), desktop_theme_sounds());
    assert!(!notifier.pick_sound(SoundKind::Alarm));
    assert!(!notifier.open_system_sound_settings(SoundKind::Alarm));

    notifier.set_ring_interval_ms(20);
    notifier.set_sounds(
        SoundChoice::new(SoundMode::Silent, "bell", ""),
        SoundChoice::new(
            SoundMode::Custom,
            "file:///home/ja/budzik%20%C5%BC.oga",
            "budzik ż.oga",
        ),
    );
    assert_eq!(notifier.sound(SoundKind::Reminder).mode, SoundMode::Silent);

    notifier.show_now(&reminder());
    assert_eq!(
        bus.borrow()
            .sent
            .last()
            .unwrap()
            .hints
            .get("suppress-sound"),
        Some(&HintValue::Bool(true))
    );
    assert!(
        !bus.borrow()
            .sent
            .last()
            .unwrap()
            .hints
            .contains_key("sound-name")
    );

    notifier.show_now(&alarm());
    assert_eq!(
        bus.borrow().sent.last().unwrap().hints.get("sound-file"),
        Some(&HintValue::String("/home/ja/budzik ż.oga".to_owned()))
    );
    assert!(
        !bus.borrow()
            .sent
            .last()
            .unwrap()
            .hints
            .contains_key("sound-name")
    );

    let before = bus.borrow().sent.len();
    notifier.fire_ring_timer();
    notifier.fire_ring_timer();
    assert!(bus.borrow().sent.len() >= before + 2);
    assert_eq!(
        bus.borrow().sent.last().unwrap().hints.get("sound-file"),
        Some(&HintValue::String("/home/ja/budzik ż.oga".to_owned()))
    );
    assert!(
        !bus.borrow()
            .sent
            .last()
            .unwrap()
            .hints
            .contains_key("sound-name")
    );

    clock.advance_secs(120);
    notifier.fire_ring_timer();
    assert_eq!(notifier.ringing_count(), 0);
}

#[test]
fn desktop_sound_preview() {
    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 18, 0));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());

    assert!(notifier.preview_sound(
        SoundKind::Reminder,
        &SoundChoice::new(SoundMode::Custom, "bell", "")
    ));
    assert_eq!(bus.borrow().sent.len(), 1);
    assert_eq!(
        bus.borrow().sent.last().unwrap().hints.get("sound-name"),
        Some(&HintValue::String("bell".to_owned()))
    );
    assert_eq!(bus.borrow().sent.last().unwrap().replaces_id, 0);
    let sample = bus.borrow().next_id;

    // The next sample replaces the first one; samples are no reminders.
    assert!(notifier.preview_sound(SoundKind::Alarm, &SoundChoice::default()));
    assert_eq!(bus.borrow().sent.last().unwrap().replaces_id, sample);
    assert_eq!(
        bus.borrow().sent.last().unwrap().hints.get("sound-name"),
        Some(&HintValue::String("alarm-clock-elapsed".to_owned()))
    );
    assert_eq!(notifier.shown_count(), 0);
    assert_eq!(notifier.ringing_count(), 0);
    notifier.on_action_invoked(sample, "default");
    assert!(notifier.take_events().is_empty());

    // The service refuses: say so.
    bus.borrow_mut().fail = true;
    assert!(notifier.preview_sound(SoundKind::Alarm, &SoundChoice::default()));
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::ErrorOccurred(sound_text(
            SoundText::NoService
        ))]
    );

    // No notification service at all: nothing to play the sound.
    let mut tray_only = DesktopNotifier::new(None, clock.clock());
    assert!(!tray_only.preview_sound(SoundKind::Reminder, &SoundChoice::default()));
    let errs = tray_only.take_events();
    assert_eq!(errs.len(), 1);
    assert!(matches!(&errs[0], NotifierEvent::ErrorOccurred(msg) if !msg.is_empty()));
}

#[test]
fn android_sound_payload() {
    let ringtone = SoundChoice::new(
        SoundMode::Custom,
        " content://media/internal/audio/media/27 ",
        "Żółta łódź",
    );
    let vibrate = SoundChoice::new(
        SoundMode::VibrateOnly,
        "content://media/internal/audio/media/5",
        "Stary",
    );
    let settings = android_sound_settings(&ringtone, &vibrate);
    let keys: Vec<&str> = settings.keys().collect();
    assert_eq!(keys, vec!["alarm", "reminder"]);
    let r = settings.value("reminder").as_object().unwrap();
    assert_eq!(r.value("mode").to_qstring(), "custom");
    assert_eq!(
        r.value("uri").to_qstring(),
        "content://media/internal/audio/media/27"
    );
    assert_eq!(r.value("title").to_qstring(), "Żółta łódź");
    let a = settings.value("alarm").as_object().unwrap();
    assert_eq!(a.value("mode").to_qstring(), "vibrate");

    assert_eq!(
        android_sound_item(&SoundChoice::new(SoundMode::Custom, "", ""))
            .value("mode")
            .to_qstring(),
        "default"
    );
    assert_eq!(
        android_sound_item(&SoundChoice::new(SoundMode::Silent, "", ""))
            .value("mode")
            .to_qstring(),
        "silent"
    );

    let preview = android_sound_preview(SoundKind::Alarm, &ringtone);
    assert_eq!(preview.value("kind").to_qstring(), "alarm");
    assert_eq!(preview.value("mode").to_qstring(), "custom");
    assert_eq!(
        android_sound_preview(SoundKind::Reminder, &SoundChoice::default())
            .value("kind")
            .to_qstring(),
        "reminder"
    );

    let mut picked_obj = Object::new();
    picked_obj.insert("mode", "custom");
    picked_obj.insert("uri", "content://media/external/audio/media/9");
    picked_obj.insert("title", "Kukułka ąę");
    assert_eq!(
        android_picked_sound(&picked_obj),
        Some(SoundChoice::new(
            SoundMode::Custom,
            "content://media/external/audio/media/9",
            "Kukułka ąę"
        ))
    );

    let mut default_obj = Object::new();
    default_obj.insert("mode", "default");
    default_obj.insert("uri", "");
    assert_eq!(
        android_picked_sound(&default_obj),
        Some(SoundChoice::default())
    );

    let mut err_obj = Object::new();
    err_obj.insert("error", "no ringtone picker");
    assert_eq!(android_picked_sound(&err_obj), None);
    assert_eq!(android_picked_sound(&Object::new()), None);

    let mut bad_mode = Object::new();
    bad_mode.insert("mode", "głośny");
    assert_eq!(android_picked_sound(&bad_mode), None);
}

#[test]
fn desktop_notifier_defaults_and_clamping() {
    // Mirrors tst_notify::platformFactory for the desktop notifier.
    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 18, 0));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    assert!(!notifier.fires_when_closed());
    assert!(["dbus", "toast", "tray", "none"].contains(&notifier.backend().as_str()));

    notifier.set_snooze_minutes(0);
    assert_eq!(notifier.snooze_minutes(), 1);
    notifier.set_snooze_minutes(1000);
    assert_eq!(notifier.snooze_minutes(), 120);

    notifier.schedule(&[reminder(), alarm()]);
    assert_eq!(notifier.scheduled().len(), 2);
    notifier.schedule(&[]);
    assert!(notifier.scheduled().is_empty());

    assert!(!notifier.sound_modes().contains(&SoundMode::VibrateOnly));
    assert!(notifier.sound_modes().contains(&SoundMode::Custom));

    notifier.set_sounds(
        SoundChoice::new(SoundMode::Custom, "", ""),
        SoundChoice::new(SoundMode::Silent, "", ""),
    );
    assert_eq!(notifier.sound(SoundKind::Reminder).mode, SoundMode::Default);
    assert_eq!(notifier.sound(SoundKind::Alarm).mode, SoundMode::Silent);
}

#[test]
fn desktop_async_notify_and_reassigned_ring_id() {
    let bus = FakeBus::new();
    bus.borrow_mut().async_mode = true;
    let clock = FakeClock::new(dt(2026, 10, 25, 2, 30)); // DST fall-back night
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());

    notifier.show_now(&alarm());
    assert_eq!(notifier.shown_count(), 0); // waiting for async reply
    let (ticket, id) = bus.borrow_mut().pending_tickets.remove(0);
    notifier.handle_bus_event(BusEvent::NotifyReplied { ticket, id });
    assert_eq!(notifier.shown_count(), 1);
    assert_eq!(notifier.ringing_count(), 1);

    // Server assigns a new id on re-ring: old id moves to the new id.
    notifier.fire_ring_timer();
    let (ring_ticket, _) = bus.borrow_mut().pending_tickets.remove(0);
    let reassigned_id = id + 50;
    notifier.on_notify_reply(ring_ticket, reassigned_id);
    assert_eq!(notifier.shown_count(), 1);
    assert_eq!(notifier.ringing_count(), 1);

    // Old id no longer matches; new id does.
    notifier.on_action_invoked(id, "ok");
    assert_eq!(notifier.shown_count(), 1);
    notifier.on_action_invoked(reassigned_id, "ok");
    assert_eq!(notifier.shown_count(), 0);
    assert_eq!(notifier.ringing_count(), 0);
}

#[test]
fn dst_spring_forward_and_fall_back_wall_clock() {
    let tz = warsaw();
    // Spring-forward: 2026-03-29 02:30 does not exist in Europe/Warsaw (clocks jump 02:00 -> 03:00).
    // brulion_reminders::local resolves a gap forward by the gap (matching Qt), keeping a valid instant.
    let gap = local(date(2026, 3, 29).at(2, 30, 0, 0), &tz).expect("spring-forward local");
    let mut n = task_reminder();
    n.at = gap.clone();
    let item = android_reminder_item(&n);
    assert_eq!(item.value("local").to_qstring(), "2026-03-29T03:30");

    // Fall-back: 2026-10-25 02:30 occurs twice; local wall-clock stays 02:30 and round-trips.
    let overlap = local(date(2026, 10, 25).at(2, 30, 0, 0), &tz).expect("fall-back local");
    n.at = overlap.clone();
    let mut item = android_reminder_item(&n);
    assert_eq!(item.value("local").to_qstring(), "2026-10-25T02:30");
    item.insert("day", "2026-10-25");
    let parsed = android_done_requests(&[Value::Object(item)], &tz);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].notification.at, overlap);
    assert_eq!(parsed[0].day, Some(date(2026, 10, 25)));
}

#[test]
fn desktop_notifier_redacts_when_locked_including_rering_fallback_and_actions() {
    use std::cell::Cell;
    use std::rc::Rc;

    let bus = FakeBus::new();
    let clock = FakeClock::new(dt(2026, 10, 14, 18, 0));
    let mut notifier = DesktopNotifier::new(Some(bus.boxed()), clock.clock());
    let locked = Rc::new(Cell::new(false));
    let locked_for_cb = Rc::clone(&locked);
    notifier.set_redactor(Some(Box::new(move |n| {
        if !locked_for_cb.get() {
            return None;
        }
        let body = if n.alarm {
            "Alarm — unlock Brulion to view"
        } else {
            "Reminder — unlock Brulion to view"
        };
        Some(("Brulion".to_owned(), body.to_owned()))
    })));

    // Unlocked: full content and actions appear.
    let mut n = task_reminder();
    n.title = "Tajne zadanie ąćęłńóśźż".to_owned();
    n.body = "Ważna treść <ok>".to_owned();
    n.alarm = true;
    n.ring_minutes = 5;
    notifier.show_now(&n);
    let first_id = {
        let b = bus.borrow();
        assert_eq!(b.sent.len(), 1);
        let shown_unlocked = &b.sent[0];
        assert!(shown_unlocked.summary.contains("Tajne zadanie ąćęłńóśźż"));
        assert!(shown_unlocked.actions.iter().any(|a| a == "snooze"));
        assert!(shown_unlocked.actions.iter().any(|a| a == "done"));
        b.next_id
    };

    // Lock mid-alarm: the next ring replaces the notification with redacted content & sound hints.
    locked.set(true);
    notifier.fire_ring_timer();
    assert_eq!(bus.borrow().sent.len(), 2);
    let rering = bus.borrow().sent[1].clone();
    assert_eq!(rering.replaces_id, first_id);
    assert_eq!(rering.summary, "Brulion");
    assert_eq!(rering.body, "Alarm — unlock Brulion to view");
    assert!(!rering.summary.contains("Tajne"));
    assert!(!rering.body.contains("Ważna"));
    assert_eq!(rering.hints.get("urgency"), Some(&HintValue::Byte(2)));
    assert_eq!(rering.hints.get("resident"), Some(&HintValue::Bool(true)));
    assert_eq!(rering.expire_timeout, 0);
    assert_eq!(rering.actions[0], "ok");
    assert!(!rering.actions.iter().any(|a| a == "snooze"));
    assert!(!rering.actions.iter().any(|a| a == "done"));
    assert!(!rering.actions.iter().any(|a| a == "default"));

    // Windows toast XML built from the redacted notification leaks nothing.
    let xml = build_toast_xml(&rering, first_id);
    assert!(!xml.contains("Tajne"));
    assert!(!xml.contains("Ważna"));
    assert!(xml.contains("Alarm — unlock Brulion to view"));

    // While locked, snooze/done are blocked and default activation strips path & line.
    notifier.on_action_invoked(first_id, "snooze");
    assert!(notifier.take_events().is_empty());

    notifier.show_now(&n);
    let id2 = bus.borrow().next_id;
    notifier.on_action_invoked(id2, "done");
    assert!(notifier.take_events().is_empty());

    notifier.show_now(&n);
    let id3 = bus.borrow().next_id;
    notifier.on_action_invoked(id3, "default");
    assert_eq!(
        notifier.take_events(),
        vec![NotifierEvent::Activated {
            path: String::new(),
            line: 0,
        }]
    );

    // Tray fallback (no OS bus) also redacts title and body when locked.
    let mut tray_notifier = DesktopNotifier::new(None, clock.clock());
    tray_notifier.set_tray_available(true);
    tray_notifier.set_redactor(Some(Box::new(|_| {
        Some((
            "Brulion".to_owned(),
            "Reminder — unlock Brulion to view".to_owned(),
        ))
    })));
    let mut rem = reminder();
    rem.title = "Poufne spotkanie żółw".to_owned();
    rem.body = "Hasło 123".to_owned();
    tray_notifier.show_now(&rem);
    assert_eq!(
        tray_notifier.take_events(),
        vec![NotifierEvent::TrayMessageRequested {
            title: "Brulion".to_owned(),
            body: "Reminder — unlock Brulion to view".to_owned(),
        }]
    );

    // Direct helper HTML-escapes body when body-markup is advertised.
    let escaped = build_redacted_desktop_notification(
        &rem,
        &["body-markup".to_owned(), "actions".to_owned()],
        "  Brulion  ",
        "Reminder <locked> & private",
        7,
        &SoundChoice::default(),
    );
    assert_eq!(escaped.summary, "Brulion");
    assert_eq!(escaped.body, "Reminder &lt;locked&gt; &amp; private");
    assert_eq!(escaped.replaces_id, 7);
    assert_eq!(escaped.actions.len(), 2);
    assert_eq!(escaped.actions[0], "ok");
}

#[test]
fn desktop_timer_notification_shows_ok_only_without_snooze_or_done() {
    let mut timer = ScheduledNotification::new(
        "brulion-timer:vault-żółć:skupienie",
        dt(2026, 12, 29, 16, 0),
    );
    timer.title = "Sesja żółwia is over".to_owned();
    timer.body = "Czas na przerwę ąćęłńóśźż".to_owned();
    timer.task_line = Some(3);
    let d = build_desktop_notification(
        &timer,
        &["actions".to_owned(), "body-markup".to_owned()],
        10,
        0,
        &SoundChoice::default(),
    );
    assert_eq!(d.summary, "Sesja żółwia is over");
    assert_eq!(d.body, "Czas na przerwę ąćęłńóśźż");
    assert_eq!(d.actions, vec!["ok".to_owned(), "OK".to_owned()]);
}
