//! Ports every test function of `tests/app/notify/tst_notify_sounds.cpp` (10 functions).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use brulion_app_notify::testing::{FakeNotifier, MemorySoundStorage};
use brulion_app_notify::*;

const RINGTONE: &str = "content://media/internal/audio/media/27";

fn as_notifier_rc(n: &Rc<RefCell<FakeNotifier>>) -> Rc<RefCell<dyn Notifier>> {
    n.clone()
}

fn as_storage_rc(s: &Rc<RefCell<MemorySoundStorage>>) -> Rc<RefCell<dyn SoundStorage>> {
    s.clone()
}

/// Minimal key=value file storage mimicking INI persistence for `real_settings_file`.
struct FileSoundStorage {
    path: PathBuf,
    values: BTreeMap<String, String>,
}

impl FileSoundStorage {
    fn open(path: PathBuf) -> Self {
        let mut values = BTreeMap::new();
        if let Ok(content) = std::fs::read_to_string(&path) {
            for line in content.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    values.insert(k.to_owned(), v.to_owned());
                }
            }
        }
        Self { path, values }
    }

    fn flush(&self) {
        let mut out = String::new();
        for (k, v) in &self.values {
            out.push_str(k);
            out.push('=');
            out.push_str(v);
            out.push('\n');
        }
        std::fs::write(&self.path, out).expect("write settings file");
    }
}

impl SoundStorage for FileSoundStorage {
    fn load(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }

    fn store(&mut self, key: &str, value: &str) {
        self.values.insert(key.to_owned(), value.to_owned());
        self.flush();
    }
}

#[test]
fn defaults_without_anything() {
    let mut sounds = ReminderSounds::new();
    assert_eq!(sounds.choice(SoundKind::Reminder), SoundChoice::default());
    assert_eq!(sounds.reminder().value("mode").to_qstring(), "default");
    assert_eq!(sounds.alarm().value("mode").to_qstring(), "default");
    assert_eq!(sounds.modes(), vec!["default", "silent"]);
    assert!(!sounds.system_picker());
    assert!(!sounds.system_settings());
    assert!(!sounds.sound_files());
    assert!(sounds.theme_sounds().is_empty());
    assert!(!sounds.pick("alarm"));
    assert!(!sounds.open_system_settings("alarm"));

    assert!(!sounds.preview("alarm")); // nothing plays it
    assert_eq!(
        sounds.take_events(),
        vec![ReminderSoundsEvent::PreviewRequested("alarm".to_owned())]
    );

    // Without a notifier only default and silence exist; no storage: kept in memory.
    assert!(sounds.set_mode("alarm", "silent"));
    assert_eq!(sounds.choice(SoundKind::Alarm).mode, SoundMode::Silent);
    assert!(!sounds.set_mode("alarm", "vibrate"));
    assert!(!sounds.set_custom("alarm", RINGTONE, ""));
}

#[test]
fn settings_keys() {
    assert_eq!(
        ReminderSounds::settings_key(SoundKind::Reminder, "mode"),
        "reminders/sound/reminder/mode"
    );
    assert_eq!(
        ReminderSounds::settings_key(SoundKind::Alarm, "uri"),
        "reminders/sound/alarm/uri"
    );
}

#[test]
fn choices_are_stored_and_read_back() {
    let map = Rc::new(RefCell::new(MemorySoundStorage::new()));
    let notifier = Rc::new(RefCell::new(FakeNotifier::new()));
    {
        let mut sounds = ReminderSounds::new();
        sounds.set_storage(Some(as_storage_rc(&map)));
        sounds.set_notifier(Some(as_notifier_rc(&notifier)));
        let _ = sounds.take_events();

        assert!(sounds.set_custom("alarm", RINGTONE, "  Żółta   łódź "));
        assert_eq!(sounds.take_events(), vec![ReminderSoundsEvent::Changed]);
        assert!(sounds.set_mode("reminder", "vibrate"));
        assert_eq!(sounds.take_events(), vec![ReminderSoundsEvent::Changed]);
        // The same choice again changes nothing.
        assert!(sounds.set_mode("reminder", "vibrate"));
        assert!(sounds.take_events().is_empty());
    }
    assert_eq!(
        map.borrow().get("reminders/sound/alarm/mode"),
        Some("custom")
    );
    assert_eq!(
        map.borrow().get("reminders/sound/alarm/uri"),
        Some(RINGTONE)
    );
    assert_eq!(
        map.borrow().get("reminders/sound/alarm/title"),
        Some("Żółta łódź")
    );
    assert_eq!(
        map.borrow().get("reminders/sound/reminder/mode"),
        Some("vibrate")
    );

    // The next start reads them back and hands them to the notifier.
    let next = Rc::new(RefCell::new(FakeNotifier::new()));
    let mut again = ReminderSounds::new();
    again.set_storage(Some(as_storage_rc(&map)));
    again.set_notifier(Some(as_notifier_rc(&next)));
    assert_eq!(
        again.choice(SoundKind::Alarm),
        SoundChoice::new(SoundMode::Custom, RINGTONE, "Żółta łódź")
    );
    assert_eq!(
        again.choice(SoundKind::Reminder).mode,
        SoundMode::VibrateOnly
    );
    assert_eq!(next.borrow().sound(SoundKind::Alarm).uri, RINGTONE);
    assert_eq!(
        next.borrow().sound(SoundKind::Reminder).mode,
        SoundMode::VibrateOnly
    );
    assert!(next.borrow().applied >= 1);
}

#[test]
fn real_settings_file() {
    let dir =
        std::env::temp_dir().join(format!("brulion-notify-sounds-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("Brulion.ini");
    let _ = std::fs::remove_file(&file);

    let notifier = Rc::new(RefCell::new(FakeNotifier::new()));
    {
        let store: Rc<RefCell<dyn SoundStorage>> =
            Rc::new(RefCell::new(FileSoundStorage::open(file.clone())));
        let mut sounds = ReminderSounds::new();
        sounds.set_storage(Some(store));
        sounds.set_notifier(Some(as_notifier_rc(&notifier)));
        assert!(sounds.set_custom(
            "reminder",
            "content://media/external/audio/media/ćma",
            "Ćma, ąę"
        ));
        assert!(sounds.set_mode("alarm", "silent"));
    }

    let store: Rc<RefCell<dyn SoundStorage>> =
        Rc::new(RefCell::new(FileSoundStorage::open(file.clone())));
    let mut sounds = ReminderSounds::new();
    sounds.set_storage(Some(store));
    sounds.set_notifier(Some(as_notifier_rc(&notifier)));
    assert_eq!(
        sounds.choice(SoundKind::Reminder),
        SoundChoice::new(
            SoundMode::Custom,
            "content://media/external/audio/media/ćma",
            "Ćma, ąę"
        )
    );
    assert_eq!(sounds.choice(SoundKind::Alarm).mode, SoundMode::Silent);

    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn broken_stored_values_are_the_default() {
    let map = Rc::new(RefCell::new(MemorySoundStorage::new()));
    map.borrow_mut()
        .insert("reminders/sound/reminder/mode", "głośno");
    map.borrow_mut()
        .insert("reminders/sound/alarm/mode", "custom"); // no uri

    let notifier = Rc::new(RefCell::new(FakeNotifier::new()));
    let mut sounds = ReminderSounds::new();
    sounds.set_storage(Some(as_storage_rc(&map)));
    sounds.set_notifier(Some(as_notifier_rc(&notifier)));
    assert_eq!(sounds.choice(SoundKind::Reminder), SoundChoice::default());
    assert_eq!(sounds.choice(SoundKind::Alarm), SoundChoice::default());
}

#[test]
fn modes_of_the_platform() {
    let map = Rc::new(RefCell::new(MemorySoundStorage::new()));
    map.borrow_mut()
        .insert("reminders/sound/alarm/mode", "vibrate"); // copied from a phone

    let mut desktop_inner = FakeNotifier::new();
    desktop_inner.modes = vec![SoundMode::Default, SoundMode::Custom, SoundMode::Silent];
    desktop_inner.picker = false;
    desktop_inner.themes = desktop_theme_sounds();
    let desktop = Rc::new(RefCell::new(desktop_inner));

    let mut sounds = ReminderSounds::new();
    sounds.set_storage(Some(as_storage_rc(&map)));
    let _ = sounds.take_events();
    sounds.set_notifier(Some(as_notifier_rc(&desktop)));
    let cap_events = sounds
        .take_events()
        .into_iter()
        .filter(|e| *e == ReminderSoundsEvent::CapabilitiesChanged)
        .count();
    assert_eq!(cap_events, 1);

    assert_eq!(sounds.modes(), vec!["default", "custom", "silent"]);
    assert!(!sounds.system_picker());
    assert!(sounds.sound_files());
    assert_eq!(sounds.theme_sounds(), desktop_theme_sounds());

    // Vibration does not exist here: the default plays.
    assert_eq!(sounds.choice(SoundKind::Alarm).mode, SoundMode::Default);
    assert_eq!(
        desktop.borrow().sound(SoundKind::Alarm).mode,
        SoundMode::Default
    );
    assert!(!sounds.set_mode("alarm", "vibrate"));

    // Theme sounds and files are the desktop's custom sounds; anything else is refused.
    assert!(sounds.set_custom("alarm", "phone-incoming-call", ""));
    assert_eq!(
        sounds.choice(SoundKind::Alarm),
        SoundChoice::new(SoundMode::Custom, "phone-incoming-call", "")
    );
    assert!(!sounds.set_custom("alarm", "rm -rf", ""));
    assert!(sounds.set_custom(
        "reminder",
        "file:///home/ja/D%C5%BAwi%C4%99ki/%C5%BCuraw%20nocny.oga",
        ""
    ));
    assert_eq!(sounds.choice(SoundKind::Reminder).title, "żuraw nocny.oga");
    assert_eq!(
        desktop.borrow().sound(SoundKind::Reminder).uri,
        "file:///home/ja/D%C5%BAwi%C4%99ki/%C5%BCuraw%20nocny.oga"
    );
    assert!(!sounds.set_custom("reminder", "   ", ""));
    assert!(!sounds.set_custom("budzik", "bell", ""));
    assert!(!sounds.pick("alarm")); // no system picker
    assert!(desktop.borrow().picks.is_empty());
}

#[test]
fn windows_sounds() {
    let map = Rc::new(RefCell::new(MemorySoundStorage::new()));
    let mut windows_inner = FakeNotifier::new();
    windows_inner.modes = vec![SoundMode::Default, SoundMode::Custom, SoundMode::Silent];
    windows_inner.picker = false;
    windows_inner.files = false;
    windows_inner.themes = vec![
        "Default".to_owned(),
        "Mail".to_owned(),
        "Looping.Alarm".to_owned(),
        "Looping.Alarm3".to_owned(),
    ];
    let windows = Rc::new(RefCell::new(windows_inner));

    let mut sounds = ReminderSounds::new();
    sounds.set_storage(Some(as_storage_rc(&map)));
    sounds.set_notifier(Some(as_notifier_rc(&windows)));
    assert!(!sounds.sound_files());
    assert_eq!(sounds.theme_sounds(), windows.borrow().themes);
    assert!(sounds.set_custom("alarm", "Looping.Alarm3", ""));
    assert_eq!(
        windows.borrow().sound(SoundKind::Alarm),
        SoundChoice::new(SoundMode::Custom, "Looping.Alarm3", "")
    );
    assert!(!sounds.set_custom("reminder", "file:///C:/D%C5%BAwi%C4%99ki/dzwonek.wav", ""));
    assert!(!sounds.set_custom("reminder", "C:/Dźwięki/dzwonek.wav", ""));
    assert!(!sounds.set_custom("reminder", "bell", "")); // Linux name not offered on Windows
    assert_eq!(sounds.choice(SoundKind::Reminder).mode, SoundMode::Default);
}

#[test]
fn ringtone_needs_a_choice_first() {
    let map = Rc::new(RefCell::new(MemorySoundStorage::new()));
    let android = Rc::new(RefCell::new(FakeNotifier::new()));
    let android_dyn = as_notifier_rc(&android);

    let mut sounds = ReminderSounds::new();
    sounds.set_storage(Some(as_storage_rc(&map)));
    sounds.set_notifier(Some(android_dyn.clone()));

    // "Ringtone" with none chosen yet: nothing changes (the page opens the picker).
    assert!(!sounds.set_mode("reminder", "custom"));
    assert_eq!(sounds.choice(SoundKind::Reminder).mode, SoundMode::Default);
    assert!(sounds.pick("reminder"));
    assert_eq!(android.borrow().picks, vec![SoundKind::Reminder]);

    // The picker answers: stored and played.
    let event = android.borrow_mut().answer(
        SoundKind::Reminder,
        SoundChoice::new(SoundMode::Custom, RINGTONE, "Kukułka"),
    );
    assert!(sounds.handle_notifier_event(&android_dyn, &event));
    assert_eq!(
        sounds.choice(SoundKind::Reminder),
        SoundChoice::new(SoundMode::Custom, RINGTONE, "Kukułka")
    );
    assert_eq!(
        map.borrow().get("reminders/sound/reminder/uri"),
        Some(RINGTONE)
    );
    assert_eq!(android.borrow().sound(SoundKind::Reminder).uri, RINGTONE);

    // Another mode keeps the ringtone; "Ringtone" brings it back without the picker.
    assert!(sounds.set_mode("reminder", "silent"));
    assert_eq!(sounds.reminder().value("uri").to_qstring(), RINGTONE);
    assert_eq!(
        android.borrow().sound(SoundKind::Reminder).mode,
        SoundMode::Silent
    );
    assert!(sounds.set_mode("reminder", "custom"));
    assert_eq!(sounds.choice(SoundKind::Reminder).mode, SoundMode::Custom);
    assert_eq!(android.borrow().picks.len(), 1);

    // "Default" picked in the system picker: the default sound.
    let event = android
        .borrow_mut()
        .answer(SoundKind::Alarm, SoundChoice::default());
    assert!(sounds.handle_notifier_event(&android_dyn, &event));
    assert_eq!(sounds.choice(SoundKind::Alarm), SoundChoice::default());
    assert!(!sounds.set_mode("alarm", "nonsense"));
    assert!(!sounds.set_mode("budzik", "silent"));
}

#[test]
fn previews_and_system_settings() {
    let android = Rc::new(RefCell::new(FakeNotifier::new()));
    let mut sounds = ReminderSounds::new();
    sounds.set_notifier(Some(as_notifier_rc(&android)));
    let _ = sounds.take_events();

    assert!(sounds.set_mode("alarm", "vibrate"));
    let _ = sounds.take_events();
    assert!(sounds.preview("alarm"));
    assert_eq!(
        sounds.take_events(),
        vec![ReminderSoundsEvent::PreviewRequested("alarm".to_owned())]
    );
    assert_eq!(android.borrow().previews.len(), 1);
    assert_eq!(android.borrow().previews[0].0, SoundKind::Alarm);
    assert_eq!(android.borrow().previews[0].1.mode, SoundMode::VibrateOnly);

    assert!(sounds.set_mode("reminder", "silent"));
    let _ = sounds.take_events();
    assert!(!sounds.preview("reminder")); // nothing to hear
    assert!(!sounds.preview("budzik"));
    assert_eq!(
        sounds.take_events(),
        vec![ReminderSoundsEvent::PreviewRequested("reminder".to_owned())]
    );

    assert!(sounds.system_settings());
    assert!(sounds.open_system_settings("reminder"));
    assert!(!sounds.open_system_settings("x"));
    assert_eq!(android.borrow().settings_opened, vec![SoundKind::Reminder]);
}

#[test]
fn notifier_changes_are_followed() {
    let first = Rc::new(RefCell::new(FakeNotifier::new()));
    let mut second_inner = FakeNotifier::new();
    second_inner.modes = vec![SoundMode::Default, SoundMode::Silent];
    let second = Rc::new(RefCell::new(second_inner));
    let first_dyn = as_notifier_rc(&first);
    let second_dyn = as_notifier_rc(&second);

    let mut sounds = ReminderSounds::new();
    sounds.set_notifier(Some(first_dyn.clone()));
    assert!(sounds.set_custom("alarm", RINGTONE, ""));

    // A notifier of a platform without ringtones: default plays; the first one's picker answers
    // do not count any more.
    sounds.set_notifier(Some(second_dyn));
    assert_eq!(
        second.borrow().sound(SoundKind::Alarm).mode,
        SoundMode::Default
    );
    let stale_event = first.borrow_mut().answer(
        SoundKind::Reminder,
        SoundChoice::new(SoundMode::Silent, "", ""),
    );
    assert!(!sounds.handle_notifier_event(&first_dyn, &stale_event));
    assert_eq!(sounds.choice(SoundKind::Reminder).mode, SoundMode::Default);

    sounds.set_notifier(None);
    assert_eq!(sounds.modes(), vec!["default", "silent"]);
}
