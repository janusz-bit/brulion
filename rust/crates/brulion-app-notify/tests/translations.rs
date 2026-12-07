//! Verifies every `tr!` context and source string in `brulion-app-notify` against a Polish
//! translator (in its own integration test binary so the global translator never races).

use std::sync::Arc;

use brulion_app_notify::testing::{FakeAndroidBridge, FakeClock};
use brulion_app_notify::*;
use brulion_reminders::{NotificationSink, ScheduledNotification, local};
use jiff::civil::date;
use jiff::tz::TimeZone;

fn polish(context: &str, text: &str, _disambiguation: &str) -> Option<String> {
    match (context, text) {
        ("brulion::notify::DesktopNotifier", "Alarm") => Some("Alarm".into()),
        ("brulion::notify::DesktopNotifier", "Reminder") => Some("Przypomnienie".into()),
        ("brulion::notify::DesktopNotifier", "Open") => Some("Otwórz".into()),
        ("brulion::notify::DesktopNotifier", "Open note") => Some("Otwórz notatkę".into()),
        ("brulion::notify::DesktopNotifier", "Snooze %n min") => Some("Drzemka %n min".into()),
        ("brulion::notify::DesktopNotifier", "Done") => Some("Zrobione".into()),
        ("brulion::notify::DesktopNotifier", "OK") => Some("OK".into()),
        ("brulion::notify::Notifier", "Reminder sound") => Some("Dźwięk przypomnień".into()),
        ("brulion::notify::Notifier", "Alarm sound") => Some("Dźwięk alarmów".into()),
        ("brulion::notify::Notifier", "This is how reminders will sound.") => {
            Some("Tak będą brzmieć przypomnienia.".into())
        }
        ("brulion::notify::Notifier", "This is how alarms will sound.") => {
            Some("Tak będą brzmieć alarmy.".into())
        }
        (
            "brulion::notify::Notifier",
            "No notification service on this desktop: sounds cannot be played.",
        ) => Some("Brak usługi powiadomień na tym pulpicie: nie da się odtworzyć dźwięku.".into()),
        ("brulion::notify::Notifier", "This phone has no ringtone picker.") => {
            Some("Ten telefon nie ma okna wyboru dzwonka.".into())
        }
        ("brulion::notify::Notifier", "This sound cannot be played.") => {
            Some("Nie da się odtworzyć tego dźwięku.".into())
        }
        ("brulion::notify::Notifier", "Could not change the sound of reminders.") => {
            Some("Nie udało się zmienić dźwięku przypomnień.".into())
        }
        ("brulion::notify::Notifier", "The browser does not allow notifications for Brulion.") => {
            Some("Przeglądarka nie zezwala Brulionowi na powiadomienia.".into())
        }
        ("brulion::notify::AndroidNotifier", "Could not schedule reminders: %1") => {
            Some("Nie udało się zaplanować przypomnień: %1".into())
        }
        _ => None,
    }
}

#[test]
fn polish_translations_match_cpp_contexts() {
    brulion_tr::set_translator(Some(Arc::new(polish)));

    let tz = TimeZone::get("Europe/Warsaw").unwrap();
    let at = local(date(2026, 10, 14).at(18, 0, 0, 0), &tz).unwrap();

    // Untitled reminder & task actions
    let mut n = ScheduledNotification::new("id1", at.clone());
    n.task_line = Some(1);
    let d = build_desktop_notification(&n, &["actions".to_owned()], 15, 0, &SoundChoice::default());
    assert_eq!(d.summary, "Przypomnienie");
    assert_eq!(
        d.actions,
        vec![
            "default",
            "Otwórz notatkę",
            "snooze",
            "Drzemka 15 min",
            "done",
            "Zrobione",
            "ok",
            "OK"
        ]
    );

    // App message
    let mut m = ScheduledNotification::new(format!("{MESSAGE_ID_PREFIX}chat"), at.clone());
    m.title = "Czat".to_owned();
    let dm =
        build_desktop_notification(&m, &["actions".to_owned()], 10, 0, &SoundChoice::default());
    assert_eq!(dm.actions, vec!["default", "Otwórz", "ok", "OK"]);

    // Sound texts
    assert_eq!(sound_text(SoundText::ReminderSample), "Dźwięk przypomnień");
    assert_eq!(sound_text(SoundText::AlarmSample), "Dźwięk alarmów");
    assert_eq!(
        sound_text(SoundText::ReminderSampleBody),
        "Tak będą brzmieć przypomnienia."
    );
    assert_eq!(
        sound_text(SoundText::AlarmSampleBody),
        "Tak będą brzmieć alarmy."
    );
    assert_eq!(
        sound_text(SoundText::NoService),
        "Brak usługi powiadomień na tym pulpicie: nie da się odtworzyć dźwięku."
    );
    assert_eq!(
        sound_text(SoundText::NoPicker),
        "Ten telefon nie ma okna wyboru dzwonka."
    );
    assert_eq!(
        sound_text(SoundText::CannotPlay),
        "Nie da się odtworzyć tego dźwięku."
    );
    assert_eq!(
        sound_text(SoundText::CannotApply),
        "Nie udało się zmienić dźwięku przypomnień."
    );
    assert_eq!(
        sound_text(SoundText::BrowserRefused),
        "Przeglądarka nie zezwala Brulionowi na powiadomienia."
    );

    // Android schedule error
    let bridge = FakeAndroidBridge::new();
    bridge.borrow_mut().schedule_result = AndroidScheduleResult {
        ok: false,
        scheduled: 0,
        exact: false,
        error: "błąd".to_owned(),
    };
    let clock = FakeClock::new(at);
    let mut android = AndroidNotifier::new(bridge.boxed(), clock.clock());
    android.schedule(&[n]);
    assert_eq!(
        android.take_events(),
        vec![NotifierEvent::ErrorOccurred(
            "Nie udało się zaplanować przypomnień: błąd".to_owned()
        )]
    );

    brulion_tr::set_translator(None);
}
