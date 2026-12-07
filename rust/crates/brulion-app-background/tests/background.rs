//! Ports every test function and `_data()` row from `tests/app/background/tst_background.cpp`
//! plus additional edge tests for `brulion-app-background`.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_background::*;
use brulion_dates::UiLocale;
use brulion_index::{Links, VaultIndex};
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_reminders::scheduler::{DEFAULT_MAX_SCHEDULED, ReminderScheduler, SchedulerEnv};
use brulion_reminders::{NotificationSink, ScheduledNotification, local};
use brulion_sync::http::HttpTransport;
use brulion_sync::remote::{LockAttempt, Post, StoreLocker};
use brulion_sync::{FolderStorage, LocalFolderStorage};
use brulion_vault::{ChangeSource, MemFs, StdFs, Vault, VaultClock, VaultFs};
use jiff::tz::TimeZone;

use common::{EventLoop, FakeTimer, FakeWebDavServer, FixedClock, K_NOW_UTC_MS, TempDir};

fn journal() -> &'static str {
    "- [ ] Odebrać paczkę z paczkomatu ⏰ 2026-10-14 17:30\n\
     - ⏰! 2026-10-15 06:30 Pobudka — pociąg do Łodzi\n\
     - [x] Już zrobione ⏰ 2026-10-14 12:00 ✅ 2026-10-14\n"
}

fn notebook_in_mem(fs: &MemFs, root: &str, state_dir: &str) -> Target {
    fs.mkdir_p(root);
    fs.write_file(
        &format!("{root}/journals/2026-10-14.md"),
        journal().as_bytes(),
        Some(K_NOW_UTC_MS),
    );
    fs.write_file(
        &format!("{root}/Zdrowie.md"),
        "- Łyknąć witaminy 🔁 every day ⏰ 2026-10-10 08:00\n".as_bytes(),
        Some(K_NOW_UTC_MS),
    );
    Target {
        root: root.to_owned(),
        state_dir: state_dir.to_owned(),
        vault: "notatnik-dom".to_owned(),
        ring_minutes: 7,
        ..Target::default()
    }
}

fn notebook_on_disk(dir: &TempDir) -> Target {
    let root = dir.file_path("Notatnik");
    dir.write("Notatnik/journals/2026-10-14.md", journal().as_bytes());
    dir.write(
        "Notatnik/Zdrowie.md",
        "- Łyknąć witaminy 🔁 every day ⏰ 2026-10-10 08:00\n".as_bytes(),
    );
    Target {
        root,
        state_dir: dir.file_path("stan"),
        vault: "notatnik-dom".to_owned(),
        ring_minutes: 7,
        ..Target::default()
    }
}

fn run_check(check: &Check, event_loop: &EventLoop) -> Object {
    let finished: Rc<RefCell<Option<Object>>> = Rc::new(RefCell::new(None));
    let slot = finished.clone();
    check.on_finished(Box::new(move |result| {
        *slot.borrow_mut() = Some(result.clone());
    }));
    check.start();
    // Finished must never fire synchronously inside start().
    assert!(
        !check.is_finished(),
        "finished must be queued, not synchronous"
    );
    let ok = event_loop.run_until(|| finished.borrow().is_some());
    assert!(ok, "check did not finish");
    assert!(check.is_finished());
    finished.borrow_mut().take().expect("result")
}

fn titles(result: &Object) -> Vec<String> {
    result
        .value("reminders")
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|item| item.get("title").to_qstring())
                .collect()
        })
        .unwrap_or_default()
}

fn mem_env(fs: &MemFs, clock: &FixedClock, event_loop: &Rc<EventLoop>) -> CheckEnv {
    let c = clock.clone();
    CheckEnv::new(
        Arc::new(fs.clone()),
        Arc::new(clock.clone()),
        Rc::new(move || c.now_ms()),
        event_loop.post(),
    )
}

#[derive(Default)]
struct RecordingSink {
    scheduled: Vec<Vec<ScheduledNotification>>,
}

impl NotificationSink for RecordingSink {
    fn fires_when_closed(&self) -> bool {
        true
    }

    fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        self.scheduled.push(notifications.to_vec());
    }

    fn show_now(&mut self, _: &ScheduledNotification) {}
}

// ---- 1. normalizedInterval + normalizedInterval_data (9 rows) -----------------------------------

#[test]
fn normalized_interval_rows() {
    let rows = [
        ("off", 0, 0),
        ("negative", -5, 0),
        ("too short", 1, 15),
        ("15", 15, 15),
        ("20", 20, 15),
        ("30", 30, 30),
        ("tie goes longer", 45, 60),
        ("hour", 60, 60),
        ("a day", 24 * 60, 60),
    ];
    for (name, minutes, expected) in rows {
        assert_eq!(normalized_interval(minutes), expected, "row: {name}");
    }
}

// ---- 2. targetJsonRoundTrip ---------------------------------------------------------------------

#[test]
fn target_json_round_trip() {
    let mut t = Target {
        root: "/storage/emulated/0/Notatki — żółw".to_owned(),
        state_dir: "/data/user/0/io.github.januszbit.brulion/files/vaults/abc".to_owned(),
        vault: "abc".to_owned(),
        ring_minutes: 25,
        language: "en".to_owned(),
        interval_minutes: 60,
        ..Target::default()
    };
    assert!(t.is_valid());
    assert_eq!(Target::from_json(&t.to_json()), Some(t.clone()));
    assert!(!t.to_json().contains_key("nextcloud"));

    t.follow_outside_links = true;
    assert_eq!(Target::from_json(&t.to_json()), Some(t.clone()));

    t.nextcloud = Some(NextcloudTarget {
        dav_url: "https://chmura.example.pl/remote.php/dav/files/jan/Brulion".to_owned(),
        user: "jan".to_owned(),
        device: "Telefon Łucji".to_owned(),
    });
    let json = t.to_json();
    assert_eq!(Target::from_json(&json), Some(t.clone()));
    // The app password never travels with Target JSON.
    let serialized = to_json(&Value::Object(json), JsonFormat::Compact);
    assert!(!serialized.contains("password"));

    // A folder of the device (a Syncthing folder picked in the system's dialog).
    t.nextcloud = None;
    t.folder = Some(FolderTarget {
        address:
            "content://com.android.externalstorage.documents/tree/primary%3ASyncthing%2FNotatki"
                .to_owned(),
        device: "Telefon Łucji".to_owned(),
    });
    assert_eq!(Target::from_json(&t.to_json()), Some(t.clone()));

    // Missing address: no folder.
    let mut no_addr_folder = Object::new();
    no_addr_folder.insert("device", "x");
    let mut obj = Object::new();
    obj.insert("root", "/n");
    obj.insert("stateDir", "/s");
    obj.insert("vault", "v");
    obj.insert("folder", Value::Object(no_addr_folder));
    assert!(Target::from_json(&obj).expect("target").folder.is_none());
}

// ---- 3. targetJsonIsNormalised ------------------------------------------------------------------

#[test]
fn target_json_is_normalised() {
    let mut nc = Object::new();
    nc.insert("davUrl", "https://x");
    let mut obj = Object::new();
    obj.insert("root", "/n");
    obj.insert("stateDir", "/s");
    obj.insert("vault", "v");
    obj.insert("ringMinutes", 500);
    obj.insert("language", "xx");
    obj.insert("intervalMinutes", 20);
    obj.insert("nextcloud", Value::Object(nc));

    let t = Target::from_json(&obj).expect("normalised target");
    assert_eq!(t.ring_minutes, 60);
    assert_eq!(t.language, "en");
    assert_eq!(t.interval_minutes, 15);
    assert!(t.nextcloud.is_none());
    // Kept from an older version without the key: outside links stay followed.
    assert!(t.follow_outside_links);

    let mut off_obj = Object::new();
    off_obj.insert("root", "/n");
    off_obj.insert("stateDir", "/s");
    off_obj.insert("vault", "v");
    off_obj.insert("intervalMinutes", 0);
    let off = Target::from_json(&off_obj).expect("off target");
    assert!(!off.is_valid());

    assert!(Target::from_json(&Object::new()).is_none());

    let mut no_root = Object::new();
    no_root.insert("stateDir", "/s");
    no_root.insert("vault", "v");
    assert!(Target::from_json(&no_root).is_none());

    let mut int_root = Object::new();
    int_root.insert("root", 5);
    int_root.insert("stateDir", "/s");
    int_root.insert("vault", "v");
    assert!(Target::from_json(&int_root).is_none());
}

// ---- 4. upcomingIsTheSetTheAppHandsAndroid (+ 2 _data rows) -------------------------------------

#[test]
fn upcoming_is_the_set_the_app_hands_android() {
    let rows = [("pl", 10), ("en", 25)];
    let tz = TimeZone::UTC;
    let now = clock_zoned(&FixedClock::utc(K_NOW_UTC_MS));

    for (language, ring_minutes) in rows {
        let mut index = VaultIndex::default();
        index.set_time_zone(tz.clone());
        index.begin_batch(Links::Now);
        index.update("journals/2026-10-14.md", journal());
        index.update(
            "Projekty/Dom.md",
            "- [ ] Malowanie salonu 📅 2026-10-16 ⏰ 2026-10-15 12:00\n",
        );
        for i in 0..80 {
            index.update(
                &format!("Codzienne/{i}.md"),
                &format!("- Krok {i} 🔁 every day ⏰ 2026-10-01 07:{:02}\n", i % 60),
            );
        }
        index.end_batch(Links::Now);

        // What the app's ReminderScheduler hands Android.
        let mut sink = RecordingSink::default();
        let now_clone = now.clone();
        let mut scheduler = ReminderScheduler::new(Box::new(move || now_clone.clone()), tz.clone());
        {
            let mut env = SchedulerEnv {
                index: Some(&index),
                sink: &mut sink,
                store: None,
            };
            scheduler.set_alarm_ring_minutes(&mut env, ring_minutes);
            scheduler.set_locale(
                &mut env,
                if language == "en" {
                    UiLocale::English
                } else {
                    UiLocale::Polish
                },
            );
            scheduler.start(&mut env);
        }
        assert_eq!(sink.scheduled.len(), 1);
        let mut app = sink.scheduled.remove(0);
        for n in &mut app {
            n.vault = "notatnik-dom".to_owned();
        }

        let target = Target {
            root: "/n".to_owned(),
            state_dir: "/s".to_owned(),
            vault: "notatnik-dom".to_owned(),
            ring_minutes,
            language: language.to_owned(),
            ..Target::default()
        };
        let background = upcoming_for(&index, &now, &target, None, None, None);
        assert_eq!(background.len(), DEFAULT_MAX_SCHEDULED as usize);
        assert_eq!(background, app, "mismatch for {language}/{ring_minutes}");
        for n in &background {
            assert_eq!(n.ring_minutes, ring_minutes);
            assert_eq!(n.vault, "notatnik-dom");
        }
    }
}

// ---- 5. aMissingFolderFailsAndArmsNothing -------------------------------------------------------

#[test]
fn a_missing_folder_fails_and_arms_nothing() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.root = "/vault/Nie ma takiego".to_owned();

    let check = Check::new(target.clone(), "", mem_env(&fs, &clock, &event_loop));
    let result = run_check(&check, &event_loop);
    assert!(!result.value("ok").to_bool_or(true));
    assert_eq!(result.value("error").to_qstring(), "missing");
    assert!(!result.contains_key("reminders"));
    assert!(fs.metadata(&target.root).is_none()); // never created
}

// ---- 6. anEmptyFolderFailsAndArmsNothing --------------------------------------------------------

#[test]
fn an_empty_folder_fails_and_arms_nothing() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.root = "/vault/Pusty".to_owned();
    assert!(fs.mkdir_p(&target.root));

    let check = Check::new(target, "", mem_env(&fs, &clock, &event_loop));
    let result = run_check(&check, &event_loop);
    assert!(!result.value("ok").to_bool_or(true));
    assert_eq!(result.value("error").to_qstring(), "empty");
}

// ---- 7. anInvalidTargetFails --------------------------------------------------------------------

#[test]
fn an_invalid_target_fails() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();

    let check = Check::new(Target::default(), "", mem_env(&fs, &clock, &event_loop));
    let result = run_check(&check, &event_loop);
    assert!(!result.value("ok").to_bool_or(true));
    assert_eq!(result.value("error").to_qstring(), "invalid");
}

// ---- 8. aCheckReadsTheRemindersOfTheNotebook ----------------------------------------------------

#[test]
fn a_check_reads_the_reminders_of_the_notebook() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");

    let check = Check::new(target.clone(), "", mem_env(&fs, &clock, &event_loop));
    let result = run_check(&check, &event_loop);
    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("vault").to_qstring(), "notatnik-dom");
    assert_eq!(result.value("notes").to_int(), 2);
    assert_eq!(result.value("sync").to_qstring(), "off");

    let got = titles(&result);
    assert!(
        got.iter().any(|t| t == "Odebrać paczkę z paczkomatu"),
        "got: {got:?}"
    );
    assert!(got.iter().any(|t| t == "Pobudka — pociąg do Łodzi"));
    assert!(got.iter().any(|t| t == "Łyknąć witaminy"));
    assert!(!got.iter().any(|t| t == "Już zrobione"));

    for item in result.value("reminders").as_array().expect("reminders") {
        assert_eq!(item.get("vault").to_qstring(), "notatnik-dom");
        assert_eq!(item.get("ringMinutes").to_int(), 7);
        assert!(item.get("id").to_int() > 0);
        assert!(!item.get("key").to_qstring().is_empty());
    }

    // Notes are only read.
    let mut files = fs.files_below(&target.root);
    files.sort();
    assert_eq!(files, vec!["Zdrowie.md", "journals/2026-10-14.md"]);
}

// ---- 9. aCheckSyncsWithNextcloudFirst -----------------------------------------------------------

#[test]
fn a_check_syncs_with_nextcloud_first() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let server = FakeWebDavServer::new(event_loop.clone());
    server.put_text(
        "Notatki/Z komputera.md",
        "- Spotkanie z Łucją ⏰ 2026-10-14 15:45\n",
    );

    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.nextcloud = Some(NextcloudTarget {
        dav_url: server.folder_url(),
        user: server.username.clone(),
        device: "Telefon".to_owned(),
    });

    let mut env = mem_env(&fs, &clock, &event_loop);
    env.transport = Some(server.clone());
    let check = Check::new(target.clone(), server.password.clone(), env);
    let result = run_check(&check, &event_loop);

    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("sync").to_qstring(), "ok");
    assert_eq!(result.value("downloaded").to_int(), 1);
    assert_eq!(result.value("uploaded").to_int(), 2);
    assert_eq!(result.value("notes").to_int(), 3);
    assert!(titles(&result).iter().any(|t| t == "Spotkanie z Łucją"));
    assert!(
        fs.metadata(&format!("{}/Z komputera.md", target.root))
            .is_some_and(|m| m.is_file())
    );
    // Sync bookkeeping lives in the notebook's device state folder.
    assert!(
        fs.metadata(&format!("{}/store.json", target.state_dir))
            .is_some_and(|m| m.is_file())
    );
}

// ---- 10. aCheckSyncsWithTheFolderOfTheDevice ----------------------------------------------------

#[test]
fn a_check_syncs_with_the_folder_of_the_device() {
    let folder = TempDir::new("device-folder");
    folder.write(
        "Z komputera.md",
        "- Spotkanie z Łucją ⏰ 2026-10-14 15:45\n".as_bytes(),
    );
    let dir = TempDir::new("device-notebook");
    let mut target = notebook_on_disk(&dir);
    target.folder = Some(FolderTarget {
        address: folder.path_str(),
        device: "Telefon".to_owned(),
    });

    let event_loop = EventLoop::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let c = clock.clone();
    let env = CheckEnv::new(
        Arc::new(StdFs::new()),
        Arc::new(clock),
        Rc::new(move || c.now_ms()),
        event_loop.post(),
    );

    let opened: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let opened_rec = opened.clone();
    let check = Check::new(target.clone(), "", env);
    check.set_folder_opener(Some(Rc::new(move |address: &str| {
        opened_rec.borrow_mut().push(address.to_owned());
        let storage: Rc<dyn FolderStorage> = Rc::new(LocalFolderStorage::new(address));
        Some(storage)
    })));

    let result = run_check(&check, &event_loop);
    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(*opened.borrow(), vec![folder.path_str()]);
    assert_eq!(result.value("sync").to_qstring(), "ok");
    assert_eq!(result.value("downloaded").to_int(), 1);
    assert_eq!(result.value("uploaded").to_int(), 2);
    assert!(titles(&result).iter().any(|t| t == "Spotkanie z Łucją"));
    assert!(dir.exists("Notatnik/Z komputera.md"));
    assert!(folder.exists("Zdrowie.md"));
}

// ---- 11. aCheckWithoutTheFolderSkipsTheSync -----------------------------------------------------

#[test]
fn a_check_without_the_folder_skips_the_sync() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.folder = Some(FolderTarget {
        address: "content://com.example.documents/tree/1".to_owned(),
        device: "Telefon".to_owned(),
    });

    let check = Check::new(target, "", mem_env(&fs, &clock, &event_loop));
    check.set_folder_opener(Some(Rc::new(|_| None)));
    let result = run_check(&check, &event_loop);
    assert!(result.value("ok").to_bool());
    assert_eq!(result.value("sync").to_qstring(), "skipped");
    assert!(
        titles(&result)
            .iter()
            .any(|t| t == "Pobudka — pociąg do Łodzi")
    );
}

// ---- 12. aCheckWhileTheAppSyncsOnlySkipsTheSync -------------------------------------------------

#[test]
fn a_check_while_the_app_syncs_only_skips_the_sync() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let server = FakeWebDavServer::new(event_loop.clone());
    server.put_text(
        "Notatki/Z komputera.md",
        "- Spotkanie ⏰ 2026-10-14 15:45\n",
    );

    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.nextcloud = Some(NextcloudTarget {
        dav_url: server.folder_url(),
        user: server.username.clone(),
        device: "Telefon".to_owned(),
    });

    let locked_paths: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let lp = locked_paths.clone();
    let locker: StoreLocker = Rc::new(move |path: &str| {
        lp.borrow_mut().push(path.to_owned());
        LockAttempt::Busy
    });

    let mut env = mem_env(&fs, &clock, &event_loop);
    env.transport = Some(server.clone());
    env.store_locker = Some(locker);
    let check = Check::new(target, server.password.clone(), env);
    let result = run_check(&check, &event_loop);

    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("sync").to_qstring(), "busy");
    assert_eq!(result.value("syncError").to_qstring(), "other-process");
    assert!(server.requests().is_empty());
    assert_eq!(
        *locked_paths.borrow(),
        vec!["/vault/stan/store.json.sync-lock"]
    );

    let got = titles(&result);
    assert!(got.iter().any(|t| t == "Odebrać paczkę z paczkomatu"));
    assert!(!got.iter().any(|t| t == "Spotkanie"));
}

// ---- 13. aCheckWithoutThePasswordSkipsTheSync ---------------------------------------------------

#[test]
fn a_check_without_the_password_skips_the_sync() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let server = FakeWebDavServer::new(event_loop.clone());

    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.nextcloud = Some(NextcloudTarget {
        dav_url: server.folder_url(),
        user: server.username.clone(),
        device: "Telefon".to_owned(),
    });

    let mut env = mem_env(&fs, &clock, &event_loop);
    env.transport = Some(server.clone());
    let check = Check::new(target, "", env);
    let result = run_check(&check, &event_loop);

    assert!(result.value("ok").to_bool());
    assert_eq!(result.value("sync").to_qstring(), "skipped");
    assert!(server.requests().is_empty());
}

// ---- 14. aFailingSyncStillArmsWhatThePhoneHas ---------------------------------------------------

#[test]
fn a_failing_sync_still_arms_what_the_phone_has() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let server = FakeWebDavServer::new(event_loop.clone());

    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.nextcloud = Some(NextcloudTarget {
        dav_url: server.folder_url(),
        user: server.username.clone(),
        device: "Telefon".to_owned(),
    });

    let mut env = mem_env(&fs, &clock, &event_loop);
    env.transport = Some(server);
    let check = Check::new(target, "złe hasło", env);
    let result = run_check(&check, &event_loop);

    assert!(result.value("ok").to_bool());
    assert_eq!(result.value("sync").to_qstring(), "failed");
    assert_eq!(result.value("syncError").to_qstring(), "auth");
    assert!(
        titles(&result)
            .iter()
            .any(|t| t == "Pobudka — pociąg do Łodzi")
    );
}

// ---- 15. aCheckArmsTheAlarmsOfCalendarEvents ----------------------------------------------------

struct FakeCalendarAlarms {
    fs: MemFs,
}

impl CalendarAlarmProvider for FakeCalendarAlarms {
    fn event_notifications(
        &self,
        calendars_dir: &str,
        from: &jiff::ZonedDateTime,
        to: &jiff::ZonedDateTime,
        _locale: UiLocale,
    ) -> Vec<ScheduledNotification> {
        let bytes = self
            .fs
            .file(&format!("{calendars_dir}/calendars.json"))
            .unwrap_or_default();
        let Ok(Value::Object(settings)) = brulion_qtjson::parse(&bytes) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let Some(cals) = settings.value("calendars").as_array() else {
            return out;
        };
        for cal in cals {
            if !cal.get("alarms").to_bool() {
                continue;
            }
            let at = local(
                jiff::civil::date(2026, 10, 14).at(17, 45, 0, 0),
                from.time_zone(),
            )
            .expect("alarm time");
            if at >= *from && at <= *to {
                let mut n = ScheduledNotification::new(
                    format!("cal:{}:z:2026-10-14T17:45", cal.get("id").to_qstring()),
                    at,
                );
                n.title = "Zebranie zespołu".to_owned();
                n.body = format!("{} · dziś 18:00", cal.get("name").to_qstring());
                n.path = "calendar:2026-10-14".to_owned();
                out.push(n);
            }
        }
        out
    }
}

#[test]
fn a_check_arms_the_alarms_of_calendar_events() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");

    // Two calendars: c-1 has alarms enabled, c-2 has alarms disabled.
    let settings = r#"{
        "accounts": [{ "id": "a-1" }],
        "calendars": [
            { "id": "c-1", "account": "a-1", "name": "Praca c-1", "alarms": true, "syncTasks": false },
            { "id": "c-2", "account": "a-1", "name": "Praca c-2", "alarms": false, "syncTasks": false }
        ]
    }"#;
    fs.write_file(
        &format!("{}/calendars/calendars.json", target.state_dir),
        settings.as_bytes(),
        Some(K_NOW_UTC_MS),
    );

    let mut env = mem_env(&fs, &clock, &event_loop);
    env.calendar_alarms = Some(Rc::new(FakeCalendarAlarms { fs: fs.clone() }));

    let check = Check::new(target, "", env);
    let result = run_check(&check, &event_loop);
    assert!(result.value("ok").to_bool(), "{result:?}");

    let meeting_count = titles(&result)
        .iter()
        .filter(|t| t.as_str() == "Zebranie zespołu")
        .count();
    assert_eq!(meeting_count, 1);

    for item in result.value("reminders").as_array().expect("reminders") {
        if item.get("title").to_qstring() != "Zebranie zespołu" {
            continue;
        }
        assert_eq!(item.get("local").to_qstring(), "2026-10-14T17:45");
        assert_eq!(item.get("path").to_qstring(), "calendar:2026-10-14");
        assert_eq!(item.get("vault").to_qstring(), "notatnik-dom");
        assert_eq!(item.get("ringMinutes").to_int(), 7);
        assert!(item.get("id").to_int() > 0);
    }
}

// ---- 16. aCheckSyncsCalDavTasks -----------------------------------------------------------------

struct NoopCalHandle;
impl CalendarSyncHandle for NoopCalHandle {
    fn cancel(&self) {}
}

struct FakeCalDavTaskSync {
    post: Post,
    calls: Rc<Cell<usize>>,
    expected_password: String,
}

impl CalendarSyncProvider for FakeCalDavTaskSync {
    fn sync_tasks(
        &self,
        _calendars_dir: &str,
        vault: &Rc<RefCell<Vault>>,
        _index: &Rc<RefCell<VaultIndex>>,
        _transport: Rc<dyn HttpTransport>,
        passwords: CalendarPasswords,
        now: &jiff::ZonedDateTime,
        done: CalendarSyncDone,
    ) -> Box<dyn CalendarSyncHandle> {
        self.calls.set(self.calls.get() + 1);
        let password = passwords("a-1");
        if password != self.expected_password {
            (self.post)(Box::new(move || {
                done(CalendarSyncReport {
                    failed: true,
                    ..CalendarSyncReport::default()
                });
            }));
            return Box::new(NoopCalHandle);
        }
        // Convert UTC 2026-10-14 15:00Z into the notebook's local wall-clock time.
        let utc_alarm = jiff::Timestamp::from_millisecond(1_791_990_000_000).expect("ts");
        let local_alarm = utc_alarm.to_zoned_datetime(now.time_zone().clone());
        let alarm_text = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            local_alarm.year(),
            local_alarm.month(),
            local_alarm.day(),
            local_alarm.hour(),
            local_alarm.minute(),
        );
        let line = format!("- [ ] Zadzwonić do lekarza 📅 2026-10-15 ⏰ {alarm_text} ^c1lekarz\n");
        let ok = vault
            .borrow_mut()
            .write_text("Kalendarze/Praca.md", &line, ChangeSource::Sync);
        assert!(ok, "writing CalDAV task page must succeed");

        (self.post)(Box::new(move || {
            done(CalendarSyncReport {
                downloaded: 1,
                uploaded: 0,
                cancelled: false,
                failed: false,
            });
        }));
        Box::new(NoopCalHandle)
    }
}

#[test]
fn a_check_syncs_caldav_tasks() {
    let fs = MemFs::new();
    let warsaw = TimeZone::get("Europe/Warsaw").expect("Warsaw tz");
    // 2026-10-14 10:00 in Warsaw (CEST = UTC+2 -> 08:00Z).
    let now_warsaw_ms = local(jiff::civil::date(2026, 10, 14).at(10, 0, 0, 0), &warsaw)
        .expect("now")
        .timestamp()
        .as_millisecond();
    let clock = FixedClock::in_zone(now_warsaw_ms, warsaw);
    let event_loop = EventLoop::new();
    let server = FakeWebDavServer::new(event_loop.clone());
    let target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");

    let settings = r#"{
        "accounts": [{ "id": "a-1", "server": "https://cal.example.pl", "user": "jan" }],
        "calendars": [{
            "id": "c-1",
            "account": "a-1",
            "name": "Praca",
            "syncTasks": true,
            "taskPage": "Kalendarze/Praca.md"
        }]
    }"#;
    fs.write_file(
        &format!("{}/calendars/calendars.json", target.state_dir),
        settings.as_bytes(),
        Some(now_warsaw_ms),
    );

    let calls = Rc::new(Cell::new(0usize));
    let cal_sync = Rc::new(FakeCalDavTaskSync {
        post: event_loop.post(),
        calls: calls.clone(),
        expected_password: "hasło-caldav".to_owned(),
    });

    let mut env = mem_env(&fs, &clock, &event_loop);
    env.transport = Some(server.clone());
    env.calendar_sync = Some(cal_sync.clone());
    let check = Check::new(target.clone(), "", env);
    check.set_calendar_passwords(Some(Rc::new(|_| "hasło-caldav".to_owned())));
    let result = run_check(&check, &event_loop);

    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("calendars").to_qstring(), "ok");
    assert_eq!(result.value("calendarsDownloaded").to_int(), 1);
    assert!(titles(&result).iter().any(|t| t == "Zadzwonić do lekarza"));
    let page = String::from_utf8(
        fs.file(&format!("{}/Kalendarze/Praca.md", target.root))
            .expect("task page"),
    )
    .expect("utf8");
    // 15:00Z in Warsaw (CEST = UTC+2) is 17:00.
    assert!(
        page.starts_with("- [ ] Zadzwonić do lekarza 📅 2026-10-15 ⏰ 2026-10-14 17:00 ^c"),
        "unexpected task page: {page}"
    );
    assert_eq!(calls.get(), 1);

    // Without passwords, nothing is requested and calendars stays "off".
    let mut quiet_env = mem_env(&fs, &clock, &event_loop);
    quiet_env.transport = Some(server);
    quiet_env.calendar_sync = Some(cal_sync);
    let quiet = Check::new(target, "", quiet_env);
    let quiet_result = run_check(&quiet, &event_loop);
    assert_eq!(quiet_result.value("calendars").to_qstring(), "off");
    assert_eq!(calls.get(), 1);
}

// ---- Additional edge tests ----------------------------------------------------------------------

#[test]
fn a_file_as_root_fails_with_not_a_folder() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    fs.write_file("/vault/plik.md", b"hello", Some(K_NOW_UTC_MS));
    let target = Target {
        root: "/vault/plik.md".to_owned(),
        state_dir: "/vault/stan".to_owned(),
        vault: "v".to_owned(),
        ..Target::default()
    };
    let check = Check::new(target, "", mem_env(&fs, &clock, &event_loop));
    let result = run_check(&check, &event_loop);
    assert!(!result.value("ok").to_bool_or(true));
    assert_eq!(result.value("error").to_qstring(), "not-a-folder");
}

#[test]
fn hide_text_strips_note_details_in_polish_and_english() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();

    for (language, expected_reminder_title) in [("pl", "Przypomnienie"), ("en", "Reminder")] {
        let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
        target.language = language.to_owned();
        target.hide_text = true;
        let check = Check::new(target, "", mem_env(&fs, &clock, &event_loop));
        let result = run_check(&check, &event_loop);
        assert!(result.value("ok").to_bool());
        for item in result.value("reminders").as_array().expect("reminders") {
            let expected = if item.get("alarm").to_bool() {
                "Alarm"
            } else {
                expected_reminder_title
            };
            assert_eq!(item.get("title").to_qstring(), expected);
            assert_eq!(item.get("body").to_qstring(), "Brulion");
        }
    }
}

#[test]
fn sync_timeout_cancels_sync_and_still_arms_existing_reminders() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let timer = FakeTimer::new();
    let server = FakeWebDavServer::new(event_loop.clone());
    server.put_text(
        "Notatki/Z komputera.md",
        "- Spotkanie ⏰ 2026-10-14 15:45\n",
    );
    server.set_paused(true);

    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.nextcloud = Some(NextcloudTarget {
        dav_url: server.folder_url(),
        user: server.username.clone(),
        device: "Telefon".to_owned(),
    });

    let mut env = mem_env(&fs, &clock, &event_loop);
    env.transport = Some(server.clone());
    env.timer = Some(timer.clone());
    let check = Check::new(target, "hasło-źdźbło", env);
    check.set_sync_timeout(500);
    check.start();

    // Pump until sync starts and arms the timeout timer with PROPFIND in flight.
    event_loop.run_all();
    assert!(!check.is_finished());
    assert_eq!(timer.active_count(), 1);
    assert_eq!(timer.recorded_delays(), vec![500]);

    // Fire timeout: cancels the sync; once the in-flight PROPFIND returns, sync stops without
    // downloading and reminders are still computed from what is already on disk.
    assert!(timer.fire_next());
    server.set_paused(false);
    server.release_all();
    event_loop.run_all();
    assert!(check.is_finished());

    let result = check.result();
    assert!(result.value("ok").to_bool(), "{result:?}");
    assert_eq!(result.value("sync").to_qstring(), "failed");
    let got = titles(&result);
    assert!(got.iter().any(|t| t == "Pobudka — pociąg do Łodzi"));
    assert!(!got.iter().any(|t| t == "Spotkanie"));
}

struct TestCheckHost {
    target: Object,
    app_data_dir: String,
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn VaultClock>,
    event_loop: Rc<EventLoop>,
    timer: Rc<FakeTimer>,
    transport: Option<Rc<dyn HttpTransport>>,
    finished: RefCell<Vec<Object>>,
}

impl BackgroundCheckHost for TestCheckHost {
    fn target_json(&self) -> Object {
        self.target.clone()
    }

    fn on_finished(&self, result: Object) {
        self.finished.borrow_mut().push(result);
    }

    fn app_data_dir(&self) -> String {
        self.app_data_dir.clone()
    }

    fn fs(&self) -> Arc<dyn VaultFs> {
        self.fs.clone()
    }

    fn clock(&self) -> Arc<dyn VaultClock> {
        self.clock.clone()
    }

    fn monotonic_ms(&self) -> Rc<dyn Fn() -> i64> {
        let clock = self.clock.clone();
        Rc::new(move || clock.now_ms())
    }

    fn post(&self) -> Post {
        self.event_loop.post()
    }

    fn timer(&self) -> Option<Rc<dyn BackgroundTimer>> {
        Some(self.timer.clone())
    }

    fn http_transport(&self) -> Option<Rc<dyn HttpTransport>> {
        self.transport.clone()
    }
}

#[test]
fn background_check_session_handles_invalid_secrets_and_timeout() {
    let fs = MemFs::new();
    let clock = FixedClock::utc(K_NOW_UTC_MS);
    let event_loop = EventLoop::new();
    let timer = FakeTimer::new();

    // 1. Invalid target finishes immediately without starting any check.
    let invalid_host = Rc::new(TestCheckHost {
        target: Object::new(),
        app_data_dir: "/app".to_owned(),
        fs: Arc::new(fs.clone()),
        clock: Arc::new(clock.clone()),
        event_loop: event_loop.clone(),
        timer: timer.clone(),
        transport: None,
        finished: RefCell::new(Vec::new()),
    });
    let session = BackgroundCheckSession::start(invalid_host.clone());
    assert!(session.is_finished());
    assert_eq!(invalid_host.finished.borrow().len(), 1);
    let r = &invalid_host.finished.borrow()[0];
    assert!(!r.value("ok").to_bool_or(true));
    assert_eq!(r.value("error").to_qstring(), "invalid");
    assert_eq!(r.value("sync").to_qstring(), "off");

    // 2. Valid target with Nextcloud secret stored in appDataDir/secrets/nextcloud-password.
    let server = FakeWebDavServer::new(event_loop.clone());
    server.put_text("Notatki/Z chmury.md", "- Test ⏰ 2026-10-14 16:00\n");
    let mut target = notebook_in_mem(&fs, "/vault/Notatnik", "/vault/stan");
    target.nextcloud = Some(NextcloudTarget {
        dav_url: server.folder_url(),
        user: server.username.clone(),
        device: "Telefon".to_owned(),
    });
    fs.write_file(
        &nextcloud_password_path("/app"),
        server.password.as_bytes(),
        Some(K_NOW_UTC_MS),
    );
    let ok_host = Rc::new(TestCheckHost {
        target: target.to_json(),
        app_data_dir: "/app".to_owned(),
        fs: Arc::new(fs.clone()),
        clock: Arc::new(clock.clone()),
        event_loop: event_loop.clone(),
        timer: FakeTimer::new(),
        transport: Some(server.clone()),
        finished: RefCell::new(Vec::new()),
    });
    let session = BackgroundCheckSession::start(ok_host.clone());
    event_loop.run_all();
    assert!(session.is_finished());
    assert_eq!(ok_host.finished.borrow().len(), 1);
    let r = &ok_host.finished.borrow()[0];
    assert!(r.value("ok").to_bool());
    assert_eq!(r.value("sync").to_qstring(), "ok");
    assert!(titles(r).iter().any(|t| t == "Test"));

    // 3. Whole-check timeout delivers exactly one timeout result even if queued tasks run later.
    server.set_paused(true);
    let timeout_timer = FakeTimer::new();
    let timeout_host = Rc::new(TestCheckHost {
        target: target.to_json(),
        app_data_dir: "/app".to_owned(),
        fs: Arc::new(fs),
        clock: Arc::new(clock),
        event_loop: event_loop.clone(),
        timer: timeout_timer.clone(),
        transport: Some(server.clone()),
        finished: RefCell::new(Vec::new()),
    });
    let session = BackgroundCheckSession::start_with_timeout(timeout_host.clone(), 1000);
    event_loop.run_all();
    assert!(!session.is_finished());
    assert!(timeout_timer.fire_next());
    server.set_paused(false);
    server.release_all();
    event_loop.run_all();
    assert!(session.is_finished());
    assert_eq!(timeout_host.finished.borrow().len(), 1);
    let r = &timeout_host.finished.borrow()[0];
    assert!(!r.value("ok").to_bool_or(true));
    assert_eq!(r.value("error").to_qstring(), "timeout");
}

#[test]
fn secret_readers_and_account_sanitizing() {
    let fs = MemFs::new();
    assert_eq!(sanitize_account_id("a-1/../etc/passwd"), "a-1etcpasswd");
    assert_eq!(sanitize_account_id("konto_Łódź-2!"), "kontoŁódź-2");
    assert_eq!(
        caldav_password_path("/app", "a-1/../x"),
        "/app/secrets/caldav-a-1x"
    );
    fs.write_file(
        &caldav_password_path("/app", "a-1"),
        b"  tajne-has\xc5\x82o \n",
        Some(K_NOW_UTC_MS),
    );
    assert_eq!(read_caldav_password(&fs, "/app", "a-1"), "tajne-hasło");
    assert_eq!(read_caldav_password(&fs, "/app", "missing"), "");

    fs.write_file(
        &nextcloud_password_path("/app"),
        b" haslo-z-spacja ",
        Some(K_NOW_UTC_MS),
    );
    assert_eq!(read_nextcloud_password(&fs, "/app"), " haslo-z-spacja ");
}

#[test]
fn android_reminder_payload_clamps_and_derives_native_ids() {
    let at = local(
        jiff::civil::date(2026, 10, 14).at(17, 30, 0, 0),
        &TimeZone::UTC,
    )
    .expect("at");
    let mut n = ScheduledNotification::new("occ-żółć", at);
    n.title = "Zadanie".to_owned();
    n.body = "Zakupy".to_owned();
    n.alarm = true;
    n.ring_minutes = 999;
    n.path = "Zakupy.md".to_owned();
    n.line = 4;
    n.task_line = Some(4);
    n.vault = "v1".to_owned();

    let item = android_reminder_item(&n);
    assert!(item.value("id").to_int() > 0);
    assert_eq!(item.value("ringMinutes").to_int(), 60);
    assert_eq!(item.value("local").to_qstring(), "2026-10-14T17:30");
    assert!(item.value("alarm").to_bool());
    assert!(item.value("task").to_bool());
    assert_eq!(item.value("line").to_int(), 4);
    assert_eq!(item.value("vault").to_qstring(), "v1");
    assert_eq!(android_reminder_payload(&[n]).len(), 1);
}
