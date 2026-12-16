//! Two-way sync of a CalDAV calendar's tasks with the task lines of a notebook, against
//! [`FakeCalDav`]: the first sync (the server's tasks land on the calendar's page — subtasks under
//! their parents), a sync with nothing to do, edits on either side, both sides in different fields
//! (merged) and in the same one (the newer wins, or both stay), deletions both ways with the guard,
//! a recurring task completed in Brulion, a second device of the same notebook, moved lines and
//! subtasks, events changed in Brulion (the outbox and its conflicts), events changed by
//! brulion-cli (its inbox, taken under the device's lock), Polish text, broken members, a server
//! that cannot be reached, free/busy checks (`tst_caldav_tasks`), the two multi-device Radicale
//! scenarios played over [`FakeCalDav`] (`tst_caldav_radicale`), [`SyncRunner`], and property
//! tests.

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use brulion_caldav::calendarsync::{BusyCheck, CalendarRunReport, CalendarSync};
use brulion_caldav::client::CalDavClient;
use brulion_caldav::eventchange::{
    EventIntent, EventMoment, IntentKind, event_fields, events_of, inbox_folder,
    instance_from_text, new_event_uid, new_intent_id, pending_intents, post_intent,
};
use brulion_caldav::events::occurrences;
use brulion_caldav::files::MemFiles;
use brulion_caldav::rrule::ExpandLimits;
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarState, CalendarStore, ConflictPolicy,
    EventChange, EventChangeKind, LogKind,
};
use brulion_caldav::taskmap::{block_id_for_uid, uid_for_block_id};
use brulion_dates::{DateSpec, iso_date};
use brulion_index::VaultIndex;
use brulion_markdown::TaskStatus;
use brulion_markdown::edit::set_task_status;
use brulion_notebook::dialect_config;
use brulion_qurl::Url;
use brulion_sync::errors::{WebDavError, WebDavErrorCode};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::scheduler::SyncRunner;
use brulion_sync::synctypes::{SyncAction, SyncReport, SyncRunOptions, SyncTrigger};
use brulion_vault::types::ChangeSource;
use brulion_vault::{MemFs, Vault, VaultClock};
use common::{FakeCalDav, FakeCalendar, Loop, TestLocker};
use jiff::civil::{Date, date, time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use proptest::prelude::*;
use regex::Regex;

const PAGE: &str = "Kalendarze/Praca.md";

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("Europe/Warsaw zone bundled")
}

fn utc(y: i16, m: i8, d: i8, h: i8, min: i8) -> Timestamp {
    date(y, m, d)
        .to_datetime(time(h, min, 0, 0))
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp()
}

fn warsaw_ts(y: i16, m: i8, d: i8, h: i8, min: i8) -> Timestamp {
    date(y, m, d)
        .to_datetime(time(h, min, 0, 0))
        .to_zoned_datetime(warsaw())
        .unwrap()
        .timestamp()
}

fn vtodo(uid: &str, lines: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Nextcloud Tasks//EN\r\n\
         BEGIN:VTODO\r\nUID:{uid}\r\n{lines}END:VTODO\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn vevent(uid: &str, lines: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\n{lines}\
         END:VEVENT\r\nEND:VCALENDAR\r\n"
    )
    .into_bytes()
}

fn praca() -> FakeCalendar {
    FakeCalendar {
        name: "Praca".to_owned(),
        color: "#1e88e5".to_owned(),
        ..FakeCalendar::default()
    }
}

fn member_text(server: &FakeCalDav, name: &str) -> String {
    server
        .member("praca", name)
        .map(|m| String::from_utf8_lossy(&m.data).into_owned())
        .unwrap_or_default()
}

/// The member whose UID is `uid` (Brulion names new members after it).
fn member_of_uid(server: &FakeCalDav, uid: &str) -> String {
    let needle = format!("UID:{uid}");
    for name in server.member_names("praca") {
        if member_text(server, &name).contains(&needle) {
            return name;
        }
    }
    String::new()
}

struct FixedClock {
    ms: i64,
    zone: TimeZone,
}

impl VaultClock for FixedClock {
    fn now_ms(&self) -> i64 {
        self.ms
    }

    fn time_zone(&self) -> TimeZone {
        self.zone.clone()
    }
}

/// A notebook on a device, with its calendars set up for the fake server's "praca".
struct Device {
    loop_: Loop,
    files: Rc<MemFiles>,
    locker: TestLocker,
    vault: Rc<RefCell<Vault>>,
    index: Rc<RefCell<VaultIndex>>,
    store: Rc<RefCell<CalendarStore>>,
    sync: CalendarSync,
}

impl Device {
    fn new(
        loop_: Loop,
        server: &Rc<FakeCalDav>,
        fs: Option<MemFs>,
        policy: ConflictPolicy,
    ) -> Self {
        let fs = fs.unwrap_or_default();
        fs.mkdir_p("/notes");
        fs.mkdir_p("/state");
        let now = warsaw_ts(2026, 11, 20, 10, 0);
        let vault_clock: Arc<dyn VaultClock> = Arc::new(FixedClock {
            ms: now.as_millisecond(),
            zone: warsaw(),
        });
        let mut vault_raw = Vault::new("/notes", "/state", Arc::new(fs), vault_clock);
        vault_raw.open().expect("vault opens");
        let dialect = dialect_config(vault_raw.config());
        let vault = Rc::new(RefCell::new(vault_raw));
        let index = Rc::new(RefCell::new(VaultIndex::new(dialect)));

        let files = Rc::new(MemFiles::new());
        let store = Rc::new(RefCell::new(CalendarStore::new(
            "/state/calendars",
            files.clone(),
        )));
        let opts = server.options();
        let mut settings = CalendarSettings::default();
        settings.accounts.push(Account {
            id: "a-1".to_owned(),
            server: server.url(&opts.root),
            user: opts.user.clone(),
            home_url: server.url(&server.home_path()),
            conflicts: policy,
            ..Account::default()
        });
        settings.calendars.push(CalendarEntry {
            id: "c-1".to_owned(),
            account: "a-1".to_owned(),
            url: server.calendar_url("praca"),
            name: "Praca".to_owned(),
            sync_tasks: true,
            task_page: PAGE.to_owned(),
            ..CalendarEntry::default()
        });
        store.borrow_mut().save_settings(&settings);

        let locker = TestLocker::new();
        let sync = CalendarSync::new(Rc::clone(&store), loop_.post_fn());
        sync.set_vault(Some(&vault), Some(&index));
        let transport: Rc<dyn HttpTransport> = Rc::clone(server) as Rc<dyn HttpTransport>;
        sync.set_transports(Some(transport), None);
        let password = opts.password;
        sync.set_passwords(move |_| password.clone());
        sync.set_zone(Some(warsaw()));
        sync.set_clock(move || now);
        sync.set_locker(Some(locker.locker()));

        let dev = Self {
            loop_,
            files,
            locker,
            vault,
            index,
            store,
            sync,
        };
        dev.reindex();
        dev
    }

    fn reindex(&self) {
        let mut v = self.vault.borrow_mut();
        v.rescan();
        let md = v.markdown_files();
        let mut idx = self.index.borrow_mut();
        for f in md {
            if let Some(text) = v.read_text(&f.path) {
                idx.update(&f.path, &text);
            }
        }
    }

    fn run(&self, confirm: bool) -> CalendarRunReport {
        let out = Rc::new(RefCell::new(None));
        let out2 = Rc::clone(&out);
        self.sync.run(true, confirm, move |r| {
            *out2.borrow_mut() = Some(r.clone());
        });
        self.loop_.drain();
        let report = out
            .borrow_mut()
            .take()
            .expect("calendar sync did not finish");
        self.reindex();
        report
    }

    fn page(&self) -> String {
        self.vault.borrow_mut().read_text(PAGE).unwrap_or_default()
    }

    fn write(&self, text: &str) {
        self.vault.borrow_mut().create_folder("Kalendarze");
        assert!(
            self.vault
                .borrow_mut()
                .write_text(PAGE, text, ChangeSource::User)
        );
        self.index.borrow_mut().update(PAGE, text);
    }

    fn state(&self) -> CalendarState {
        self.store.borrow().state("c-1")
    }
}

#[test]
fn first_sync_brings_the_servers_tasks() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "mleko.ics",
        &vtodo(
            "mleko-1",
            "SUMMARY:Kupić mleko\r\nDUE;VALUE=DATE:20261121\r\nPRIORITY:1\r\nCATEGORIES:zakupy\r\n",
        ),
    );
    server.put_member(
        "praca",
        "lucja.ics",
        &vtodo(
            "040000008200E00074C5B7101A82E008@outlook.com",
            "SUMMARY:Zadzwonić do Łucji\\, pilne\r\nDUE;TZID=America/New_York:20261121T120000\r\n\
             BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;RELATED=END:-PT15M\r\nEND:VALARM\r\n",
        ),
    );
    server.put_member(
        "praca",
        "raport.ics",
        &vtodo(
            "raport",
            "SUMMARY:Raport\r\nSTATUS:COMPLETED\r\nCOMPLETED:20261118T150000Z\r\n\
             DESCRIPTION:Wysłany do szefa\\n- kopia do działu\r\n",
        ),
    );
    server.put_member(
        "praca",
        "raport-a.ics",
        &vtodo(
            "raport-a",
            "SUMMARY:Tabela\r\nRELATED-TO;RELTYPE=PARENT:raport\r\nX-NEXTCLOUD:1\r\n",
        ),
    );
    server.put_member(
        "praca",
        "basen.ics",
        &vtodo(
            "basen",
            "SUMMARY:Basen\r\nDUE;VALUE=DATE:20261123\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\n",
        ),
    );
    // Not a task: an event of the same calendar.
    server.put_member(
        "praca",
        "zebranie.ics",
        &vevent(
            "zebranie",
            "DTSTART:20261121T090000Z\r\nDTEND:20261121T100000Z\r\nSUMMARY:Zebranie\r\n",
        ),
    );

    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    let report = dev.run(false);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(report.downloaded, 6); // five tasks, one event
    let lucja = block_id_for_uid("040000008200E00074C5B7101A82E008@outlook.com");
    let expected = format!(
        "- [ ] Kupić mleko #zakupy ⏫ 📅 2026-11-21 ^{}\n\
         - [ ] Zadzwonić do Łucji, pilne 📅 2026-11-21 18:00 ⏰ 2026-11-21 17:45 ^{lucja}\n\
         - [ ] Basen 🔁 every week on Monday 📅 2026-11-23 ^{}\n\
         - [x] Raport ✅ 2026-11-18 ^{}\n\
         \x20\x20Wysłany do szefa\n\
         \x20\x20\\- kopia do działu\n\
         \t- [ ] Tabela ^{}\n",
        block_id_for_uid("mleko-1"),
        block_id_for_uid("basen"),
        block_id_for_uid("raport"),
        block_id_for_uid("raport-a"),
    );
    assert_eq!(
        dev.page().split('\n').collect::<Vec<_>>(),
        expected.split('\n').collect::<Vec<_>>()
    );
    assert_eq!(dev.state().tasks.len(), 5);
    assert_eq!(dev.state().resources.len(), 6);

    // A second run: nothing to do, nothing written anywhere.
    let before = dev.page();
    server.clear_log();
    let quiet = dev.run(false);
    assert_eq!(
        quiet.downloaded + quiet.uploaded + quiet.deleted_local + quiet.deleted_remote,
        0
    );
    assert_eq!(dev.page(), before);
    assert_eq!(server.count("PUT") + server.count("DELETE"), 0);
    assert_eq!(server.count("REPORT"), 1); // one sync-collection, no multiget
}

#[test]
fn edits_on_the_server() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "a.ics",
        &vtodo("a", "SUMMARY:Pierwsze\r\nDUE;VALUE=DATE:20261121\r\n"),
    );
    server.put_member("praca", "b.ics", &vtodo("b", "SUMMARY:Drugie\r\n"));

    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    dev.run(false);

    // Other lines of the page, written by hand, CRLF line endings.
    let mut text = dev.page().replace('\n', "\r\n");
    text.insert_str(0, "Notatki o pracy — ręczne.\r\n\r\n");
    text.push_str("- zwykła lista\r\n");
    dev.write(&text);
    dev.run(false);

    // The server changes one task: only its line changes, byte for byte the rest.
    server.put_member(
        "praca",
        "a.ics",
        &vtodo(
            "a",
            "SUMMARY:Pierwsze — poprawione\r\nDUE;VALUE=DATE:20261124\r\nSTATUS:IN-PROCESS\r\nPRIORITY:5\r\n",
        ),
    );
    let report = dev.run(false);
    assert_eq!(report.downloaded, 1);
    let expected = text.replace(
        "- [ ] Pierwsze 📅 2026-11-21",
        "- [/] Pierwsze — poprawione 📅 2026-11-24 🔼",
    );
    assert_eq!(dev.page(), expected);
    assert_eq!(server.count("PUT"), 0);
}

#[test]
fn edits_in_the_notes() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "a.ics",
        &vtodo(
            "a",
            "SUMMARY:Pierwsze\r\nDUE;VALUE=DATE:20261121\r\nX-APPLE-SORT-ORDER:7\r\nSEQUENCE:2\r\n",
        ),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    dev.run(false);

    // Done in Brulion, with another date and a reminder.
    let text = dev.page().replace(
        "- [ ] Pierwsze 📅 2026-11-21",
        "- [x] Pierwsze ✔ 📅 2026-11-22 18:00 ⏰ 2026-11-22 17:00 ✅ 2026-11-20",
    );
    dev.write(&text);
    server.clear_log();
    let report = dev.run(false);
    assert_eq!(report.uploaded, 1);
    assert_eq!(server.count("PUT"), 1);
    let last_put = server
        .requests()
        .into_iter()
        .rfind(|r| r.method == "PUT")
        .expect("PUT sent");
    assert!(!last_put.if_match.is_empty());

    let data = member_text(&server, "a.ics");
    assert!(data.contains("SUMMARY:Pierwsze ✔"));
    assert!(data.contains("STATUS:COMPLETED"));
    assert!(data.contains("COMPLETED:"));
    assert!(data.contains("DUE;TZID=Europe/Warsaw:20261122T180000"));
    assert!(data.contains("BEGIN:VTIMEZONE"));
    assert!(data.contains("X-APPLE-SORT-ORDER:7")); // what Brulion does not know stays
    assert!(data.contains("SEQUENCE:3"));
    // The reminder of a done task is not sent (it never rings).
    assert!(!data.contains("BEGIN:VALARM"));

    // Nothing more to do afterwards.
    server.clear_log();
    let quiet = dev.run(false);
    assert_eq!(quiet.uploaded + quiet.downloaded, 0);
    assert_eq!(server.count("PUT"), 0);
}

#[test]
fn new_lines_go_to_the_server() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    dev.run(false);
    assert!(!dev.vault.borrow_mut().exists(PAGE)); // nothing came: no page yet

    dev.write(
        "# Praca\n\n- [ ] Przygotować prezentację 📅 2026-11-25 ⏫\n  - [ ] Slajdy o wynikach\n\
         - [x] Stare, zrobione ✅ 2026-11-01\n- [ ] Z własnym id ^moje-id\n- zwykła notatka\n",
    );
    let report = dev.run(false);
    assert_eq!(report.uploaded, 3);
    let page = dev.page();

    // Each line got an id (the done one did not: it is not sent).
    let id_re = Regex::new(r"Przygotować prezentację 📅 2026-11-25 ⏫ \^([a-z0-9]{12})\n").unwrap();
    let caps = id_re.captures(&page).expect(&page);
    assert!(page.contains("- [x] Stare, zrobione ✅ 2026-11-01\n"));
    assert!(page.contains("- [ ] Z własnym id ^moje-id\n"));
    assert!(page.starts_with("# Praca\n\n"));

    let parent_uid = uid_for_block_id(&caps[1]);
    let parent_member = member_of_uid(&server, &parent_uid);
    assert!(!parent_member.is_empty());
    assert!(member_text(&server, &parent_member).contains("SUMMARY:Przygotować prezentację"));
    assert!(member_text(&server, &parent_member).contains("PRIORITY:1"));

    let mut child_found = false;
    for name in server.member_names("praca") {
        let t = member_text(&server, &name);
        if t.contains("SUMMARY:Slajdy o wynikach") {
            child_found = true;
            assert!(t.contains(&format!("RELATED-TO;RELTYPE=PARENT:{parent_uid}")));
        }
    }
    assert!(child_found);
    assert!(!member_of_uid(&server, "brulion-moje-id").is_empty());
    assert_eq!(server.member_names("praca").len(), 3);

    // Next time nothing goes again.
    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0);
    assert_eq!(dev.page(), page);
}

#[test]
fn both_sides_in_different_fields() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "a.ics",
        &vtodo("a", "SUMMARY:Pierwsze\r\nDUE;VALUE=DATE:20261121\r\n"),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    dev.run(false);

    server.put_member(
        "praca",
        "a.ics",
        &vtodo(
            "a",
            "SUMMARY:Pierwsze (serwer)\r\nDUE;VALUE=DATE:20261121\r\n",
        ),
    );
    let text = dev
        .page()
        .replace("📅 2026-11-21", "📅 2026-11-30 ⏳ 2026-11-29");
    dev.write(&text);

    let report = dev.run(false);
    assert_eq!(report.merged, 1);
    assert!(report.conflicts.is_empty());
    assert!(
        dev.page()
            .starts_with("- [ ] Pierwsze (serwer) 📅 2026-11-30 ⏳ 2026-11-29 ^")
    );
    let data = member_text(&server, "a.ics");
    assert!(data.contains("SUMMARY:Pierwsze (serwer)"));
    assert!(data.contains("DUE;VALUE=DATE:20261130"));
    assert!(data.contains("DTSTART;VALUE=DATE:20261129"));

    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0);
}

#[test]
fn same_field_newer_wins() {
    for server_newer in [true, false] {
        let loop_ = Loop::new();
        let server = FakeCalDav::with_defaults(loop_.clone());
        server.add_calendar("praca", praca());
        server.put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Pierwsze\r\n"));
        let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
        dev.run(false);

        let text = dev.page().replace("Pierwsze", "Pierwsze (notatki)");
        dev.write(&text);
        // The note was written now; the server says when it changed its copy.
        let stamp = if server_newer {
            "20991231T000000Z"
        } else {
            "20000101T000000Z"
        };
        server.put_member(
            "praca",
            "a.ics",
            &vtodo(
                "a",
                &format!("SUMMARY:Pierwsze (serwer)\r\nLAST-MODIFIED:{stamp}\r\n"),
            ),
        );
        let report = dev.run(false);
        assert_eq!(report.conflicts, vec!["Pierwsze (notatki)".to_owned()]);
        let winner = if server_newer {
            "Pierwsze (serwer)"
        } else {
            "Pierwsze (notatki)"
        };
        assert!(
            dev.page().starts_with(&format!("- [ ] {winner} ^")),
            "{}",
            dev.page()
        );
        assert!(member_text(&server, "a.ics").contains(&format!("SUMMARY:{winner}")));
        assert!(
            dev.store
                .borrow()
                .log()
                .iter()
                .any(|e| e.kind == LogKind::Conflict && e.code == "newer")
        );
    }
}

#[test]
fn same_field_keep_both() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Pierwsze\r\n"));
    let dev = Device::new(loop_, &server, None, ConflictPolicy::KeepBoth);
    dev.run(false);

    let text = dev.page().replace("Pierwsze", "Pierwsze (notatki)");
    dev.write(&text);
    server.put_member(
        "praca",
        "a.ics",
        &vtodo("a", "SUMMARY:Pierwsze (serwer)\r\n"),
    );

    let report = dev.run(false);
    assert_eq!(report.conflicts.len(), 1);
    let page = dev.page();
    let lines: Vec<&str> = page.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("- [ ] Pierwsze (notatki) ^"));
    assert!(lines[1].starts_with("- [ ] Pierwsze (serwer) ^"));
    assert!(member_text(&server, "a.ics").contains("SUMMARY:Pierwsze (notatki)"));
    assert_eq!(server.member_names("praca").len(), 2);

    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0);
}

#[test]
fn deletions_both_ways() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    for n in ["a", "b", "c", "d"] {
        server.put_member(
            "praca",
            &format!("{n}.ics"),
            &vtodo(n, &format!("SUMMARY:Zadanie {n}\r\n")),
        );
    }
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    dev.run(false);
    let page = dev.page();
    let lines: Vec<&str> = page.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 4);

    // a: deleted on the server, unchanged here -> its line goes.
    server.remove_member("praca", "a.ics");
    // b: deleted here, unchanged on the server -> deleted there.
    // c: deleted on the server, but changed here -> written there again.
    // d: deleted here, but changed on the server -> its line comes back.
    server.remove_member("praca", "c.ics");
    server.put_member(
        "praca",
        "d.ics",
        &vtodo("d", "SUMMARY:Zadanie d, zmienione\r\n"),
    );

    let mut text = String::new();
    for l in &lines {
        if l.contains("Zadanie b") || l.contains("Zadanie d") {
            continue;
        }
        if l.contains("Zadanie c") {
            text.push_str(&l.replace("Zadanie c", "Zadanie c, ważne"));
        } else {
            text.push_str(l);
        }
        text.push('\n');
    }
    dev.write(&text);

    let report = dev.run(false);
    assert_eq!(report.deleted_local, 1);
    assert_eq!(report.deleted_remote, 1);
    let page = dev.page();
    assert!(!page.contains("Zadanie a"));
    assert!(!page.contains("Zadanie b"));
    assert!(page.contains("Zadanie c, ważne"));
    assert!(page.contains("Zadanie d, zmienione"));
    assert!(server.member("praca", "b.ics").is_none());
    assert!(server.member("praca", "c.ics").is_some());
    assert!(member_text(&server, "c.ics").contains("SUMMARY:Zadanie c\\, ważne"));
    assert_eq!(dev.state().tasks.len(), 2);

    server.clear_log();
    let quiet = dev.run(false);
    assert_eq!(
        quiet.deleted_local + quiet.deleted_remote + quiet.uploaded + quiet.downloaded,
        0
    );
}

#[test]
fn mass_deletion_waits_for_confirmation() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    for i in 0..10 {
        server.put_member(
            "praca",
            &format!("t{i}.ics"),
            &vtodo(&format!("t{i}"), &format!("SUMMARY:Zadanie {i}\r\n")),
        );
    }
    let dev = Device::new(loop_.clone(), &server, None, ConflictPolicy::Newer);
    dev.run(false);

    // The page emptied (another program, a broken sync): nothing is deleted on the server yet.
    dev.write("# Praca\n");
    let report = dev.run(false);
    assert!(report.needs_confirmation);
    assert_eq!(report.pending_deletions.len(), 10);
    assert_eq!(server.member_names("praca").len(), 10);
    assert_eq!(report.deleted_remote, 0);

    // Confirmed: done.
    let report = dev.run(true);
    assert!(!report.needs_confirmation);
    assert_eq!(report.deleted_remote, 10);
    assert!(server.member_names("praca").is_empty());

    // A calendar suddenly empty on the server: nothing removed from the notes.
    let other = FakeCalDav::with_defaults(loop_.clone());
    other.add_calendar("praca", praca());
    for i in 0..8 {
        other.put_member(
            "praca",
            &format!("t{i}.ics"),
            &vtodo(&format!("t{i}"), &format!("SUMMARY:Zadanie {i}\r\n")),
        );
    }
    other.set_options(|o| o.sync_collection = false); // a listing every time
    let dev2 = Device::new(loop_, &other, None, ConflictPolicy::Newer);
    dev2.run(false);
    let before = dev2.page();
    for i in 0..8 {
        other.remove_member("praca", &format!("t{i}.ics"));
    }
    let report = dev2.run(false);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert!(report.needs_confirmation);
    assert_eq!(report.pending_deletions.len(), 8);
    assert_eq!(dev2.page(), before);
}

/// A `Depth: 1` listing whose own entry says `507 Insufficient Storage` (the server cut it short):
/// the members it left out are not gone — no resource is dropped, no task line removed.
#[test]
fn truncated_listing_removes_nothing() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.set_options(|o| o.sync_collection = false); // a listing every time
    server.add_calendar("praca", praca());
    let names = [
        "a.ics",
        "b.ics",
        "c.ics",
        "d.ics",
        "e.ics",
        "f.ics",
        "g.ics",
        "Spotkanie z Łucją ąćęłńóśźż.ics",
    ];
    for (i, n) in names.iter().enumerate() {
        server.put_member(
            "praca",
            n,
            &vtodo(&format!("t{i}"), &format!("SUMMARY:Zadanie {i} żółć\r\n")),
        );
    }
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    let first = dev.run(false);
    assert!(!first.error.is_error(), "{}", first.error.message);
    assert_eq!(dev.state().resources.len(), 8);
    assert_eq!(dev.state().tasks.len(), 8);
    let before = dev.page();
    assert!(before.contains("Zadanie 7 żółć"));

    // The calendar's own href without its slash: compared with one all the same.
    let home = server.home_path();
    let calendar = format!("{home}praca/");
    let own = format!("{home}praca");
    let listed: Vec<(String, String)> = names[..3]
        .iter()
        .map(|n| {
            let etag = server.member("praca", n).expect("member").etag;
            (format!("{calendar}{n}"), etag)
        })
        .collect();
    server.set_hook(move |request: &TransportRequest, path: &str| {
        if request.method != "PROPFIND" || path != calendar || request.header("depth") != "1" {
            return None;
        }
        let mut body = format!(
            "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">\
             <d:response><d:href>{own}</d:href>\
             <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response>"
        );
        for (href, etag) in &listed {
            body.push_str(&format!(
                "<d:response><d:href>{href}</d:href><d:propstat><d:prop>\
                 <d:getetag>\"{etag}\"</d:getetag><d:resourcetype/></d:prop>\
                 <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
            ));
        }
        body.push_str("</d:multistatus>");
        Some(TransportResponse::with_status(207, body.as_bytes()))
    });
    let report = dev.run(false);
    assert_eq!(report.deleted_local, 0);
    assert_eq!(report.deleted_remote, 0);
    assert_eq!(dev.state().resources.len(), 8);
    assert_eq!(dev.state().tasks.len(), 8);
    assert_eq!(dev.page(), before);
    assert_eq!(server.member_names("praca").len(), 8);
}

/// A sync-collection that says "more" (507 on the calendar) on every one of its 50 rounds: the
/// run fails and the token is not saved, so the rest is asked for again next time.
#[test]
fn endless_sync_collection_keeps_the_token() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "lucja.ics",
        &vtodo("lucja", "SUMMARY:Spotkanie z Łucją ąćęłńóśźż\r\n"),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    let first = dev.run(false);
    assert!(!first.error.is_error(), "{}", first.error.message);
    let token = dev.state().sync_token;
    assert!(!token.is_empty());

    let home = server.home_path();
    let calendar = format!("{home}praca/");
    let rounds = Rc::new(Cell::new(0));
    let rounds2 = Rc::clone(&rounds);
    server.set_hook(move |request: &TransportRequest, path: &str| {
        if request.method != "REPORT"
            || path != calendar
            || !String::from_utf8_lossy(&request.body).contains("sync-collection")
        {
            return None;
        }
        rounds2.set(rounds2.get() + 1);
        let n = rounds2.get();
        let body = format!(
            "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\">\
             <d:response><d:href>{calendar}</d:href>\
             <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response>\
             <d:sync-token>http://dav.example.pl/sync/more-{n}</d:sync-token></d:multistatus>"
        );
        Some(TransportResponse::with_status(207, body.as_bytes()))
    });
    let report = dev.run(false);
    assert!(report.error.is_error());
    assert_eq!(rounds.get(), 50);
    assert_eq!(dev.state().sync_token, token);
    assert!(dev.page().contains("Spotkanie z Łucją ąćęłńóśźż"));
}

#[test]
fn recurring_task_completed_here() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "basen.ics",
        &vtodo(
            "basen",
            "SUMMARY:Basen\r\nDUE;VALUE=DATE:20261123\r\nRRULE:FREQ=WEEKLY\r\n",
        ),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    dev.run(false);
    let id = block_id_for_uid("basen");

    // Completed in Brulion: the next occurrence is written above it (SYNTAX §5).
    let completed = set_task_status(&dev.page(), 0, TaskStatus::Done, date(2026, 11, 20));
    assert!(completed.contains("📅 2026-11-30"));
    dev.write(&completed);

    let report = dev.run(false);
    assert_eq!(report.uploaded, 1);
    let page = dev.page();
    let lines: Vec<&str> = page.lines().filter(|l| !l.is_empty()).collect();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].starts_with("- [ ] Basen 🔁 every week 📅 2026-11-30")
            && lines[0].ends_with(&format!(" ^{id}")),
        "{}",
        lines[0]
    );
    assert!(lines[1].starts_with("- [x] Basen"));
    assert!(!lines[1].contains('^'));

    // The server's task goes on with the next date (as task apps keep a series).
    let data = member_text(&server, "basen.ics");
    assert!(data.contains("DUE;VALUE=DATE:20261130"));
    assert!(!data.contains("STATUS:COMPLETED"));
    assert_eq!(server.member_names("praca").len(), 1);

    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0); // the done line stays the note's record
}

#[test]
fn second_device_pairs_lines() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Pierwsze\r\n"));

    let laptop = Device::new(loop_.clone(), &server, None, ConflictPolicy::Newer);
    laptop.write("- [ ] Z laptopa\n");
    laptop.run(false);
    let page = laptop.page();

    // The phone gets the same notes (Syncthing) and syncs the calendar for the first time.
    let phone_fs = MemFs::new();
    phone_fs.mkdir_p("/notes/Kalendarze");
    assert!(phone_fs.write_file(&format!("/notes/{PAGE}"), page.as_bytes(), None));
    let phone = Device::new(loop_, &server, Some(phone_fs), ConflictPolicy::Newer);

    server.clear_log();
    let report = phone.run(false);
    assert_eq!(report.uploaded, 0);
    assert_eq!(server.count("PUT"), 0);
    assert_eq!(phone.page(), page);
    assert_eq!(phone.state().tasks.len(), 2);
    assert_eq!(server.member_names("praca").len(), 2);
}

#[test]
fn moved_line_keeps_syncing() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Pierwsze\r\n"));

    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    dev.run(false);

    // The line moved into a journal: still the same task.
    let line = dev.page().trim().to_owned();
    dev.vault.borrow_mut().create_folder("journals");
    assert!(dev.vault.borrow_mut().write_text(
        "journals/2026-11-20.md",
        &format!("- Dzisiaj\n  {line}\n"),
        ChangeSource::User,
    ));
    dev.write("");
    dev.reindex();

    server.put_member(
        "praca",
        "a.ics",
        &vtodo("a", "SUMMARY:Pierwsze, z serwera\r\n"),
    );
    let report = dev.run(false);
    assert_eq!(report.deleted_remote, 0);
    let journal = dev
        .vault
        .borrow_mut()
        .read_text("journals/2026-11-20.md")
        .unwrap();
    assert!(journal.contains("  - [ ] Pierwsze, z serwera ^"));
    assert!(dev.page().is_empty());
    assert_eq!(dev.state().tasks["a"].note, "journals/2026-11-20.md");
}

#[test]
fn moved_subtask_updates_related_to() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Ścieżka żółwia\r\n"));
    server.put_member("praca", "b.ics", &vtodo("b", "SUMMARY:Zażółć gęślą\r\n"));
    server.put_member(
        "praca",
        "c.ics",
        &vtodo(
            "c",
            "SUMMARY:Jaźń\r\nRELATED-TO;RELTYPE=PARENT:a\r\nRELATED-TO;RELTYPE=SIBLING:x\r\n",
        ),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    assert!(!dev.run(false).error.is_error());
    let (ia, ib, ic) = (
        block_id_for_uid("a"),
        block_id_for_uid("b"),
        block_id_for_uid("c"),
    );
    assert!(dev.page().contains(&format!("\t- [ ] Jaźń ^{ic}")));
    assert_eq!(dev.state().tasks["c"].local.parent_uid, "a");

    // Nothing changed: nothing sent.
    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0);

    // The subtask moved under another task.
    dev.write(&format!(
        "- [ ] Ścieżka żółwia ^{ia}\n- [ ] Zażółć gęślą ^{ib}\n\t- [ ] Jaźń ^{ic}\n"
    ));
    server.clear_log();
    let report = dev.run(false);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(server.count("PUT"), 1);
    assert_eq!(report.uploaded, 1);
    let c = member_text(&server, "c.ics");
    assert!(c.contains("RELATED-TO;RELTYPE=PARENT:b"));
    assert!(!c.contains("RELTYPE=PARENT:a"));
    assert!(c.contains("RELATED-TO;RELTYPE=SIBLING:x")); // other relations stay
    assert!(c.contains("SUMMARY:Jaźń"));
    assert_eq!(dev.state().tasks["c"].local.parent_uid, "b");
    assert_eq!(dev.state().tasks["c"].remote.parent_uid, "b");
    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0);

    // Out to the top level: the parent relation goes, the line stays where it is.
    dev.write(&format!(
        "- [ ] Ścieżka żółwia ^{ia}\n- [ ] Zażółć gęślą ^{ib}\n- [ ] Jaźń ^{ic}\n"
    ));
    let report = dev.run(false);
    assert_eq!(report.uploaded, 1);
    let c = member_text(&server, "c.ics");
    assert!(!c.contains("RELTYPE=PARENT"));
    assert!(c.contains("RELTYPE=SIBLING:x"));
    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0);

    // A top-level task under another one.
    dev.write(&format!(
        "- [ ] Ścieżka żółwia ^{ia}\n\t- [ ] Zażółć gęślą ^{ib}\n- [ ] Jaźń ^{ic}\n"
    ));
    dev.run(false);
    assert!(member_text(&server, "b.ics").contains("RELATED-TO;RELTYPE=PARENT:a"));

    // Moved here and its text edited on the server in the same round: both are kept.
    dev.write(&format!(
        "- [ ] Ścieżka żółwia ^{ia}\n\t- [ ] Jaźń ^{ic}\n- [ ] Zażółć gęślą ^{ib}\n"
    ));
    server.put_member(
        "praca",
        "c.ics",
        &vtodo("c", "SUMMARY:Jaźń 2\r\nRELATED-TO;RELTYPE=SIBLING:x\r\n"),
    );
    let report = dev.run(false);
    assert!(
        report.conflicts.is_empty(),
        "a move and an edit of different fields are no conflict"
    );
    let c = member_text(&server, "c.ics");
    assert!(c.contains("SUMMARY:Jaźń 2"));
    assert!(c.contains("RELATED-TO;RELTYPE=PARENT:a"));
    assert!(dev.page().contains(&format!("Jaźń 2 ^{ic}")));
    assert!(!member_text(&server, "b.ics").contains("RELTYPE=PARENT"));

    // The server moved a task: its line follows (server_moves_subtask), and the move is not undone
    // there.
    server.put_member(
        "praca",
        "c.ics",
        &vtodo("c", "SUMMARY:Jaźń 2\r\nRELATED-TO;RELTYPE=PARENT:b\r\n"),
    );
    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0);
    assert!(member_text(&server, "c.ics").contains("RELTYPE=PARENT:b"));
    assert!(
        dev.page()
            .contains(&format!("- [ ] Zażółć gęślą ^{ib}\n\t- [ ] Jaźń 2 ^{ic}"))
    );
}

#[test]
fn server_moves_subtask() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Ścieżka żółwia\r\n"));
    server.put_member("praca", "b.ics", &vtodo("b", "SUMMARY:Zażółć gęślą\r\n"));
    server.put_member(
        "praca",
        "c.ics",
        &vtodo("c", "SUMMARY:Jaźń\r\nRELATED-TO;RELTYPE=PARENT:a\r\n"),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    assert!(!dev.run(false).error.is_error());
    let ia = format!(" ^{}", block_id_for_uid("a"));
    let ib = format!(" ^{}", block_id_for_uid("b"));
    let ic = format!(" ^{}", block_id_for_uid("c"));
    let top = "# Praca\r\n\r\nWstęp, bez zmian.\r\n\r\n";
    dev.write(&format!(
        "{top}- [ ] Ścieżka żółwia{ia}\r\n\t- [ ] Jaźń{ic}\r\n\t\t- notatka do jaźni\r\n\
         - [ ] Zażółć gęślą{ib}\r\n\r\nKoniec.\r\n"
    ));
    dev.run(false);

    // Under b, with its note.
    server.put_member(
        "praca",
        "c.ics",
        &vtodo("c", "SUMMARY:Jaźń\r\nRELATED-TO;RELTYPE=PARENT:b\r\n"),
    );
    server.clear_log();
    let report = dev.run(false);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(server.count("PUT"), 0);
    assert_eq!(
        dev.page(),
        format!(
            "{top}- [ ] Ścieżka żółwia{ia}\r\n- [ ] Zażółć gęślą{ib}\r\n\t- [ ] Jaźń{ic}\r\n\
             \t\t- notatka do jaźni\r\n\r\nKoniec.\r\n"
        )
    );
    assert_eq!(dev.state().tasks["c"].local.parent_uid, "b");
    server.clear_log();
    dev.run(false);
    assert_eq!(server.count("PUT"), 0);

    // Out to the top level: after the list item it was nested in.
    server.put_member("praca", "c.ics", &vtodo("c", "SUMMARY:Jaźń\r\n"));
    dev.run(false);
    assert_eq!(
        dev.page(),
        format!(
            "{top}- [ ] Ścieżka żółwia{ia}\r\n- [ ] Zażółć gęślą{ib}\r\n- [ ] Jaźń{ic}\r\n\
             \t- notatka do jaźni\r\n\r\nKoniec.\r\n"
        )
    );
    assert!(dev.state().tasks["c"].local.parent_uid.is_empty());

    // Under a task of another note, or under its own subtask (a loop): the line stays.
    let before = dev.page();
    assert!(dev.vault.borrow_mut().write_text(
        "Inne.md",
        "- [ ] Obca ^obca01\n",
        ChangeSource::User,
    ));
    server.put_member(
        "praca",
        "c.ics",
        &vtodo("c", "SUMMARY:Jaźń\r\nRELATED-TO;RELTYPE=PARENT:nie-ma\r\n"),
    );
    let report = dev.run(false);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(dev.page(), before);

    server.put_member("praca", "c.ics", &vtodo("c", "SUMMARY:Jaźń\r\n"));
    dev.run(false);
    dev.write(&format!(
        "{top}- [ ] Ścieżka żółwia{ia}\r\n\t- [ ] Zażółć gęślą{ib}\r\n- [ ] Jaźń{ic}\r\n"
    ));
    dev.run(false);
    assert_eq!(dev.state().tasks["b"].local.parent_uid, "a");
    server.put_member(
        "praca",
        "a.ics",
        &vtodo(
            "a",
            "SUMMARY:Ścieżka żółwia\r\nRELATED-TO;RELTYPE=PARENT:b\r\n",
        ),
    );
    let looped = dev.page();
    let report = dev.run(false);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(dev.page(), looped);
}

#[test]
fn server_moves_subtask_at_the_edges() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    for uid in ["a", "b", "c"] {
        server.put_member(
            "praca",
            &format!("{uid}.ics"),
            &vtodo(uid, &format!("SUMMARY:Zadanie {uid}\r\n")),
        );
    }
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    assert!(!dev.run(false).error.is_error());
    let ia = format!(" ^{}", block_id_for_uid("a"));
    let ib = format!(" ^{}", block_id_for_uid("b"));
    let ic = format!(" ^{}", block_id_for_uid("c"));
    dev.write(&format!(
        "- [ ] Zadanie a{ia}\n- [ ] Zadanie b{ib}\n- [ ] Zadanie c{ic}\n"
    ));
    dev.run(false);

    server.put_member(
        "praca",
        "a.ics",
        &vtodo("a", "SUMMARY:Zadanie a\r\nRELATED-TO;RELTYPE=PARENT:c\r\n"),
    );
    dev.run(false);
    assert_eq!(
        dev.page(),
        format!("- [ ] Zadanie b{ib}\n- [ ] Zadanie c{ic}\n\t- [ ] Zadanie a{ia}\n")
    );

    dev.write(&format!(
        "- [ ] Zadanie b{ib}\n\t- [ ] Zadanie c{ic}\n\t\t- [ ] Zadanie a{ia}\n"
    ));
    dev.run(false);
    assert_eq!(dev.state().tasks["a"].local.parent_uid, "c");
    server.put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Zadanie a\r\n"));
    dev.run(false);
    assert_eq!(
        dev.page(),
        format!("- [ ] Zadanie b{ib}\n\t- [ ] Zadanie c{ic}\n- [ ] Zadanie a{ia}\n")
    );

    let looped = dev.page();
    server.put_member(
        "praca",
        "b.ics",
        &vtodo("b", "SUMMARY:Zadanie b\r\nRELATED-TO;RELTYPE=PARENT:c\r\n"),
    );
    let report = dev.run(false);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(dev.page(), looped);
}

#[test]
fn events_changed_here() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "zebranie.ics",
        &vevent(
            "zebranie",
            "DTSTART:20261121T090000Z\r\nSUMMARY:Zebranie\r\nLAST-MODIFIED:20261101T000000Z\r\n",
        ),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    dev.run(false);
    assert_eq!(dev.state().resources.len(), 1);

    // A new event and an edit, queued (offline) and sent with the next run.
    let create = EventChange {
        kind: EventChangeKind::Create,
        uid: "nowe-wydarzenie".to_owned(),
        data: vevent(
            "nowe-wydarzenie",
            "DTSTART:20261122T090000Z\r\nSUMMARY:Śniadanie\r\n",
        ),
        ..EventChange::default()
    };
    assert!(dev.sync.queue_event("c-1", create));
    let mut edit = EventChange {
        kind: EventChangeKind::Update,
        uid: "zebranie".to_owned(),
        path: format!("{}praca/zebranie.ics", server.home_path()),
        data: vevent(
            "zebranie",
            "DTSTART:20261121T100000Z\r\nSUMMARY:Zebranie (przesunięte)\r\n",
        ),
        ..EventChange::default()
    };
    assert!(dev.sync.queue_event("c-1", edit.clone()));
    assert_eq!(dev.state().outbox.len(), 2);
    assert_eq!(dev.state().resources.len(), 2); // shown at once

    let report = dev.run(false);
    assert_eq!(report.uploaded, 2);
    assert!(dev.state().outbox.is_empty());
    assert!(member_text(&server, "zebranie.ics").contains("przesunięte"));
    assert!(member_text(&server, "nowe-wydarzenie.ics").contains("Śniadanie"));

    // Changed on the server meanwhile (newer): the server's version stays, the conflict is logged.
    edit.data = vevent(
        "zebranie",
        "DTSTART:20261121T110000Z\r\nSUMMARY:Zebranie (moje)\r\n",
    );
    edit.at = Some(utc(2026, 11, 20, 9, 0));
    edit.if_match.clear();
    assert!(dev.sync.queue_event("c-1", edit));
    server.put_member(
        "praca",
        "zebranie.ics",
        &vevent(
            "zebranie",
            "DTSTART:20261121T120000Z\r\nSUMMARY:Zebranie (serwer)\r\n\
             LAST-MODIFIED:20261120T100000Z\r\n",
        ),
    );
    let conflict = dev.run(false);
    assert_eq!(conflict.conflicts.len(), 1);
    assert!(member_text(&server, "zebranie.ics").contains("(serwer)"));
    let res_path = format!("{}praca/zebranie.ics", server.home_path());
    assert!(String::from_utf8_lossy(&dev.state().resources[&res_path].data).contains("(serwer)"));

    // Deleted here: deleted there.
    let del = EventChange {
        kind: EventChangeKind::Delete,
        uid: "nowe-wydarzenie".to_owned(),
        path: format!("{}praca/nowe-wydarzenie.ics", server.home_path()),
        ..EventChange::default()
    };
    assert!(dev.sync.queue_event("c-1", del));
    dev.run(false);
    assert!(server.member("praca", "nowe-wydarzenie.ics").is_none());
}

#[test]
fn events_from_the_inbox() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "stand.ics",
        &vevent(
            "stand",
            "DTSTART;TZID=Europe/Warsaw:20261116T093000\r\n\
             DTEND;TZID=Europe/Warsaw:20261116T094500\r\n\
             RRULE:FREQ=DAILY;COUNT=5\r\nSUMMARY:Stand-up\r\n",
        ),
    );
    let dev = Device::new(loop_.clone(), &server, None, ConflictPolicy::Newer);
    dev.run(false);

    let folder = dev.store.borrow().folder().to_owned();
    let minute = Cell::new(0i8);
    let post = |mut i: EventIntent| -> bool {
        let m = minute.get();
        minute.set(m + 1);
        let at = utc(2026, 11, 20, 9, m);
        i.at = Some(at);
        i.id = new_intent_id(at);
        if i.calendar_id.is_empty() {
            i.calendar_id = "c-1".to_owned();
        }
        post_intent(dev.files.as_ref(), &folder, &i)
    };

    // brulion-cli asked: a meeting, one stand-up left out, an event of a calendar gone, a change of
    // an event that is not there — and a file that is no change at all.
    let mut create = EventIntent {
        kind: IntentKind::Create,
        uid: "brulion-event-cli".to_owned(),
        ..EventIntent::default()
    };
    create.patch.title = Some("Spotkanie z Łucją".to_owned());
    create.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 11, 23),
        Some(time(10, 0, 0, 0)),
    )));
    create.patch.reminder_minutes = Some(15);
    assert!(post(create.clone()));

    let skip = EventIntent {
        kind: IntentKind::Delete,
        uid: "stand".to_owned(),
        instance: instance_from_text("20261118T093000@Europe/Warsaw"),
        ..EventIntent::default()
    };
    assert!(post(skip));

    let mut gone = create.clone();
    gone.calendar_id = "c-9".to_owned();
    assert!(post(gone));

    let mut missing = EventIntent {
        uid: "brak".to_owned(),
        ..EventIntent::default()
    };
    missing.patch.title = Some("Nic".to_owned());
    assert!(post(missing));

    dev.files.put(
        &format!("{}/20261120T095900000-zepsuty.json", inbox_folder(&folder)),
        b"{\"kind\": \"cre",
    );

    // Taken at once, before any run: shown, waiting to be sent, the inbox empty; the refused ones
    // in the log with what was wrong.
    let changed = Rc::new(RefCell::new(Vec::<String>::new()));
    let changed2 = Rc::clone(&changed);
    dev.sync.on_calendar_changed(move |id| {
        changed2.borrow_mut().push(id.to_owned());
    });
    let logged = dev.store.borrow().log().len();
    assert_eq!(dev.sync.take_inbox(), 2);
    assert!(pending_intents(dev.files.as_ref(), &folder, 1000).is_empty());
    assert_eq!(dev.sync.take_inbox(), 0); // (nothing left)
    assert_eq!(dev.state().outbox.len(), 2);
    assert!(!changed.borrow().is_empty());
    let log: Vec<_> = dev.store.borrow().log().into_iter().skip(logged).collect();
    assert_eq!(log.len(), 3);
    for e in &log {
        assert_eq!(e.kind, LogKind::Error);
        assert_eq!(e.code, "cli-change");
    }
    assert!(log[0].text.contains("No calendar"));
    assert!(log[1].text.contains("No event"));
    assert_eq!(log[1].name, "Praca");
    assert!(log[2].text.contains("zepsuty"));

    // Sent with the next run.
    dev.run(false);
    assert!(dev.state().outbox.is_empty());
    let made = member_of_uid(&server, "brulion-event-cli");
    assert!(member_text(&server, &made).contains("SUMMARY:Spotkanie z Łucją"));
    assert!(member_text(&server, &made).contains("DTSTART;TZID=Europe/Warsaw:20261123T100000"));
    assert!(member_text(&server, &made).contains("TRIGGER:-PT15M"));
    assert!(
        member_text(&server, "stand.ics").contains("EXDATE;TZID=Europe/Warsaw:20261118T093000")
    );

    // Taken twice (its file came back): still one event; the run takes it as it starts.
    assert!(post(create.clone()));
    dev.run(false);
    assert!(pending_intents(dev.files.as_ref(), &folder, 1000).is_empty());
    let copies = server
        .member_names("praca")
        .iter()
        .filter(|name| member_text(&server, name).contains("UID:brulion-event-cli"))
        .count();
    assert_eq!(copies, 1);

    // Another process of the device syncs (it holds the lock): the inbox waits for it.
    let mut rename = EventIntent {
        uid: "brulion-event-cli".to_owned(),
        ..EventIntent::default()
    };
    rename.patch.title = Some("Spotkanie z Łucją i Kubą".to_owned());
    assert!(post(rename.clone()));
    {
        let _other = dev
            .locker
            .try_lock(&format!("{folder}/sync.lock"))
            .expect("lock free");
        assert_eq!(dev.sync.take_inbox(), 0);
        assert_eq!(pending_intents(dev.files.as_ref(), &folder, 1000).len(), 1);
    }
    assert_eq!(dev.sync.take_inbox(), 1);
    dev.run(false);
    assert!(member_text(&server, &made).contains("SUMMARY:Spotkanie z Łucją i Kubą"));

    // Asked while a run runs: taken once it is over.
    let report = Rc::new(RefCell::new(None));
    let report2 = Rc::clone(&report);
    dev.sync.run(true, false, move |r| {
        *report2.borrow_mut() = Some(r.clone());
    });
    assert!(dev.sync.is_running());
    rename.patch.title = Some("Spotkanie przy kawie".to_owned());
    assert!(post(rename));
    assert_eq!(dev.sync.take_inbox(), 0);
    loop_.drain();
    assert!(report.borrow().is_some());
    assert!(pending_intents(dev.files.as_ref(), &folder, 1000).is_empty());
    let made_path = format!("{}praca/{made}", server.home_path());
    assert!(
        String::from_utf8_lossy(&dev.state().resources[&made_path].data)
            .contains("Spotkanie przy kawie")
    );

    // The calendar's state cannot be saved: the new event stays in the inbox and is taken once it
    // can be.
    let mut later = create;
    later.uid = "brulion-event-pozniej".to_owned();
    later.patch.title = Some("Później".to_owned());
    assert!(post(later));
    dev.files.set_fail_writes(true);
    assert_eq!(dev.sync.take_inbox(), 0);
    assert_eq!(pending_intents(dev.files.as_ref(), &folder, 1000).len(), 1);
    dev.files.set_fail_writes(false);
    assert_eq!(dev.sync.take_inbox(), 1);
    assert!(pending_intents(dev.files.as_ref(), &folder, 1000).is_empty());
    assert!(dev.state().resources.contains_key(&format!(
        "{}praca/brulion-event-pozniej.ics",
        server.home_path()
    )));

    // A store without a folder has no inbox.
    let memory = Rc::new(RefCell::new(CalendarStore::in_memory()));
    let none = CalendarSync::new(memory, loop_.post_fn());
    assert_eq!(none.take_inbox(), 0);
}

#[test]
fn event_changed_on_both_sides_keep_both() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        "zebranie.ics",
        &vevent(
            "zebranie",
            "DTSTART:20261121T090000Z\r\nSUMMARY:Zebranie\r\nLAST-MODIFIED:20261101T000000Z\r\n",
        ),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::KeepBoth);
    dev.run(false);

    let edit = EventChange {
        kind: EventChangeKind::Update,
        uid: "zebranie".to_owned(),
        path: format!("{}praca/zebranie.ics", server.home_path()),
        data: vevent(
            "zebranie",
            "DTSTART:20261121T110000Z\r\nSUMMARY:Zebranie (moje)\r\n",
        ),
        ..EventChange::default()
    };
    assert!(dev.sync.queue_event("c-1", edit));
    server.put_member(
        "praca",
        "zebranie.ics",
        &vevent(
            "zebranie",
            "DTSTART:20261121T120000Z\r\nSUMMARY:Zebranie (serwer)\r\n\
             LAST-MODIFIED:20261120T100000Z\r\n",
        ),
    );
    dev.run(false);
    dev.run(false);

    assert!(member_text(&server, "zebranie.ics").contains("(serwer)"));
    let copy = server
        .member_names("praca")
        .into_iter()
        .find(|name| name != "zebranie.ics" && member_text(&server, name).contains("(moje)"))
        .expect("conflict copy created");
    assert!(
        copy.starts_with("zebranie-") && copy.ends_with(".ics"),
        "{copy}"
    );
    let copy_uid = &copy[..copy.len() - 4];
    assert!(member_text(&server, &copy).contains(&format!("UID:{copy_uid}")));
}

#[test]
fn broken_members_and_offline() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", "zly.ics", b"to nie jest kalendarz");
    server.put_member(
        "praca",
        "bez-uid.ics",
        b"BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nSUMMARY:Bez UID\r\nEND:VTODO\r\nEND:VCALENDAR\r\n",
    );
    server.put_member("praca", "ok.ics", &vtodo("ok", "SUMMARY:Dobre\r\n"));

    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    let report = dev.run(false);
    assert!(!report.error.is_error());
    assert_eq!(dev.page().matches("- [ ]").count(), 1);

    // The server cannot be reached: an error, the notes as they were.
    let before = dev.page();
    server.set_options(|o| o.origin = "https://gdzie-indziej.example.pl".to_owned());
    let offline = dev.run(false);
    assert!(offline.error.is(WebDavErrorCode::Network));
    assert_eq!(dev.page(), before);
    assert_eq!(dev.state().error, "network");

    // No password: an error of its own.
    dev.sync.set_passwords(|_| String::new());
    let no_password = dev.run(false);
    assert_eq!(no_password.failed, vec!["c-1".to_owned()]);
}

#[test]
fn busy_check() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    let dev = Device::new(loop_.clone(), &server, None, ConflictPolicy::Newer);

    let posted = Rc::new(RefCell::new(Vec::<u8>::new()));
    let posted2 = Rc::clone(&posted);
    server.set_hook(move |request: &TransportRequest, path: &str| {
        if request.method == "REPORT"
            && String::from_utf8_lossy(&request.body).contains("free-busy-query")
        {
            return Some(TransportResponse::with_status(
                200,
                b"BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\n\
                  FREEBUSY:20261130T080000Z/PT1H,20261130T083000Z/PT1H\r\n\
                  END:VFREEBUSY\r\nEND:VCALENDAR\r\n",
            ));
        }
        if request.method == "POST" && path.ends_with("/outbox/jan/") {
            *posted2.borrow_mut() = request.body.clone();
            return Some(TransportResponse::with_status(
                200,
                b"<C:schedule-response xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\
                  <C:response><C:recipient><D:href>mailto:ala@example.pl</D:href></C:recipient>\
                  <C:request-status>2.0</C:request-status><C:calendar-data>\
                  BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\nFREEBUSY:20261130T120000Z/PT1H\r\n\
                  END:VFREEBUSY\r\nEND:VCALENDAR\r\n</C:calendar-data></C:response>\
                  </C:schedule-response>",
            ));
        }
        None
    });

    let from = utc(2026, 11, 30, 0, 0);
    let to = utc(2026, 12, 1, 0, 0);
    let check = |attendees: &[&str]| -> BusyCheck {
        let out = Rc::new(RefCell::new(None));
        let out2 = Rc::clone(&out);
        let list: Vec<String> = attendees.iter().map(|s| (*s).to_owned()).collect();
        dev.sync.busy("c-1", &list, from, to, move |b| {
            *out2.borrow_mut() = Some(b);
        });
        loop_.drain();
        out.borrow_mut().take().expect("busy answered")
    };

    // No outbox known yet: the calendar's own periods, the invitees not asked.
    let b = check(&["ala@example.pl"]);
    assert!(b.problem.is_empty());
    assert_eq!(b.calendar.len(), 1); // merged: 8:00–9:30
    assert_eq!(b.calendar[0].end, utc(2026, 11, 30, 9, 30));
    assert!(b.attendees.is_empty());
    assert_eq!(b.attendees_problem, "no-outbox");
    assert!(posted.borrow().is_empty());

    // With the account's outbox and address: the invitee's too.
    let mut settings = dev.store.borrow().settings();
    settings.accounts[0].outbox_url = server.url("/dav/outbox/jan/");
    settings.accounts[0].addresses = vec!["jan@example.pl".to_owned()];
    dev.store.borrow_mut().save_settings(&settings);
    let b = check(&["ala@example.pl"]);
    assert!(b.attendees_problem.is_empty());
    assert_eq!(b.attendees.len(), 1);
    assert_eq!(b.attendees[0].periods[0].start, utc(2026, 11, 30, 12, 0));
    assert!(String::from_utf8_lossy(&posted.borrow()).contains("ORGANIZER:mailto:jan@example.pl"));

    // Nobody to ask: the outbox is not.
    posted.borrow_mut().clear();
    let b = check(&[]);
    assert!(posted.borrow().is_empty());
    assert!(b.attendees_problem.is_empty());

    // The outbox kept in the store.
    assert_eq!(
        CalendarStore::new("/state/calendars", dev.files.clone())
            .settings()
            .accounts[0]
            .outbox_url,
        server.url("/dav/outbox/jan/")
    );

    // An address of no account's: without one the invitees are not asked.
    settings.accounts[0].addresses.clear();
    dev.store.borrow_mut().save_settings(&settings);
    assert_eq!(check(&["ala@example.pl"]).attendees_problem, "no-address");

    // An unknown calendar, no password.
    let none = Rc::new(RefCell::new(None));
    let none2 = Rc::clone(&none);
    dev.sync.busy("brak", &[], from, to, move |x| {
        *none2.borrow_mut() = Some(x);
    });
    loop_.drain();
    assert_eq!(none.borrow().as_ref().unwrap().problem, "unknown-calendar");
    dev.sync.set_passwords(|_| String::new());
    assert_eq!(check(&[]).problem, "auth");
}

// ---- tst_caldav_radicale scenarios over FakeCalDav ----------------------------------------------

#[test]
fn radicale_discovery_and_two_way_sync() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar(
        "zadania",
        FakeCalendar::named("Zadania", "#1e88e5", &["VTODO"]),
    );
    server.put_member(
        "zadania",
        "ser.ics",
        &vtodo(
            "ser-1",
            "SUMMARY:Kupić żółty ser\r\nDUE;VALUE=DATE:20261121\r\n",
        ),
    );

    let opts = server.options();
    let transport: Rc<dyn HttpTransport> = Rc::clone(&server) as Rc<dyn HttpTransport>;
    let client = CalDavClient::new(
        Rc::clone(&transport),
        &Url::new(&server.url(&opts.root)),
        &opts.user,
        &opts.password,
    );
    let found = Rc::new(RefCell::new(None));
    let found2 = Rc::clone(&found);
    client.discover(move |d| *found2.borrow_mut() = Some(d));
    loop_.drain();
    let found = found.borrow_mut().take().expect("discovery answered");
    assert!(!found.error.is_error(), "{}", found.error.message);
    let calendar = found
        .calendars
        .iter()
        .find(|c| c.name == "Zadania")
        .expect("Zadania calendar discovered");
    assert!(calendar.holds_tasks());
    assert!(!calendar.sync_token.is_empty());

    let fs = MemFs::new();
    fs.mkdir_p("/notes");
    fs.mkdir_p("/state");
    let now = warsaw_ts(2026, 11, 20, 10, 0);
    let mut vault_raw = Vault::new(
        "/notes",
        "/state",
        Arc::new(fs),
        Arc::new(FixedClock {
            ms: now.as_millisecond(),
            zone: warsaw(),
        }),
    );
    vault_raw.open().unwrap();
    let dialect = dialect_config(vault_raw.config());
    let vault = Rc::new(RefCell::new(vault_raw));
    let index = Rc::new(RefCell::new(VaultIndex::new(dialect)));
    let store = Rc::new(RefCell::new(CalendarStore::new(
        "/state/calendars",
        Rc::new(MemFiles::new()),
    )));
    let mut settings = CalendarSettings::default();
    settings.accounts.push(Account {
        id: "a-1".to_owned(),
        server: server.url(&opts.root),
        user: opts.user.clone(),
        home_url: found.home_url.clone(),
        ..Account::default()
    });
    settings.calendars.push(CalendarEntry {
        id: "c-1".to_owned(),
        account: "a-1".to_owned(),
        url: calendar.url.clone(),
        name: calendar.name.clone(),
        sync_tasks: true,
        task_page: "Kalendarze/Zadania.md".to_owned(),
        ..CalendarEntry::default()
    });
    store.borrow_mut().save_settings(&settings);
    let sync = CalendarSync::new(Rc::clone(&store), loop_.post_fn());
    sync.set_vault(Some(&vault), Some(&index));
    sync.set_transports(Some(Rc::clone(&transport)), None);
    let pw = opts.password.clone();
    sync.set_passwords(move |_| pw.clone());
    sync.set_zone(Some(warsaw()));
    sync.set_clock(move || now);

    let run = || -> CalendarRunReport {
        let out = Rc::new(RefCell::new(None));
        let out2 = Rc::clone(&out);
        sync.run(true, false, move |r| *out2.borrow_mut() = Some(r.clone()));
        loop_.drain();
        out.borrow_mut().take().unwrap()
    };

    // First run brings initial task.
    let report = run();
    assert!(!report.error.is_error(), "{}", report.error.message);
    let page = vault
        .borrow_mut()
        .read_text("Kalendarze/Zadania.md")
        .unwrap();
    assert!(
        page.contains("- [ ] Kupić żółty ser 📅 2026-11-21 ^c"),
        "{page}"
    );

    // Edit + new line go to server.
    let mut text = page.replace("Kupić żółty ser", "Kupić żółty ser i masło");
    text.push_str("- [ ] Zadzwonić do Łucji 📅 2026-11-22 18:00 ⏰ 2026-11-22 17:30\n");
    assert!(
        vault
            .borrow_mut()
            .write_text("Kalendarze/Zadania.md", &text, ChangeSource::User)
    );
    let report = run();
    assert!(!report.error.is_error());
    assert_eq!(report.uploaded, 2);
    let quiet = run();
    assert_eq!(quiet.uploaded + quiet.downloaded, 0);

    // Another app moves the call under the cheese via RELATED-TO on the server.
    let cal_url = Url::new(&calendar.url);
    let got = Rc::new(RefCell::new(None));
    let got2 = Rc::clone(&got);
    client.changes(&cal_url, "", move |c| *got2.borrow_mut() = Some(c));
    loop_.drain();
    let paths: Vec<String> = got
        .borrow_mut()
        .take()
        .unwrap()
        .changed
        .into_iter()
        .map(|r| r.path)
        .collect();
    let fetched = Rc::new(RefCell::new(None));
    let fetched2 = Rc::clone(&fetched);
    client.fetch(&cal_url, &paths, move |r, _| {
        *fetched2.borrow_mut() = Some(r);
    });
    loop_.drain();
    let data = fetched.borrow_mut().take().unwrap();
    let cheese = data
        .iter()
        .find(|r| String::from_utf8_lossy(&r.data).contains("SUMMARY:Kupić żółty ser i masło"))
        .expect("cheese on server");
    let call = data
        .iter()
        .find(|r| String::from_utf8_lossy(&r.data).contains("SUMMARY:Zadzwonić do Łucji"))
        .expect("call on server");
    let uid_re = Regex::new(r"\r?\nUID:([^\r\n]+)").unwrap();
    let cheese_text = String::from_utf8_lossy(&cheese.data);
    let cheese_uid = uid_re
        .captures(&cheese_text)
        .unwrap()
        .get(1)
        .unwrap()
        .as_str();
    let moved = String::from_utf8_lossy(&call.data).replace(
        "END:VTODO",
        &format!("RELATED-TO;RELTYPE=PARENT:{cheese_uid}\r\nEND:VTODO"),
    );
    let written = Rc::new(RefCell::new(None));
    let written2 = Rc::clone(&written);
    client.put(&call.path, moved.as_bytes(), &call.etag, move |w| {
        *written2.borrow_mut() = Some(w);
    });
    loop_.drain();
    assert!(!written.borrow().as_ref().unwrap().error.is_error());

    let report = run();
    assert!(!report.error.is_error());
    let nested = vault
        .borrow_mut()
        .read_text("Kalendarze/Zadania.md")
        .unwrap();
    let re =
        Regex::new(r"- \[ \] Kupić żółty ser i masło[^\n]*\n\t- \[ \] Zadzwonić do Łucji").unwrap();
    assert!(re.is_match(&nested), "{nested}");
    let quiet = run();
    assert_eq!(quiet.uploaded + quiet.downloaded, 0);
}

#[test]
fn radicale_events_through_the_inbox() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar(
        "spotkania",
        FakeCalendar::named("Spotkania", "#43a047", &["VEVENT"]),
    );
    server.put_member(
        "spotkania",
        "stand.ics",
        &vevent(
            "stand",
            "DTSTART;TZID=Europe/Warsaw:20261201T093000\r\n\
             DTEND;TZID=Europe/Warsaw:20261201T094500\r\n\
             RRULE:FREQ=DAILY;COUNT=5\r\nSUMMARY:Stand-up\r\n",
        ),
    );
    let opts = server.options();
    let make_dev = || {
        let files = Rc::new(MemFiles::new());
        let store = Rc::new(RefCell::new(CalendarStore::new(
            "/state/calendars",
            files.clone(),
        )));
        let mut settings = CalendarSettings::default();
        settings.accounts.push(Account {
            id: "a-1".to_owned(),
            server: server.url(&opts.root),
            user: opts.user.clone(),
            home_url: server.url(&server.home_path()),
            ..Account::default()
        });
        settings.calendars.push(CalendarEntry {
            id: "c-1".to_owned(),
            account: "a-1".to_owned(),
            url: server.calendar_url("spotkania"),
            name: "Spotkania".to_owned(),
            ..CalendarEntry::default()
        });
        store.borrow_mut().save_settings(&settings);
        let sync = CalendarSync::new(Rc::clone(&store), loop_.post_fn());
        let transport: Rc<dyn HttpTransport> = Rc::clone(&server) as Rc<dyn HttpTransport>;
        sync.set_transports(Some(transport), None);
        sync.set_zone(Some(warsaw()));
        let pw = opts.password.clone();
        sync.set_passwords(move |_| pw.clone());
        sync.set_clock(|| warsaw_ts(2026, 12, 1, 8, 0));
        (files, store, sync)
    };
    let (files_a, store_a, sync_a) = make_dev();
    let (_files_b, store_b, sync_b) = make_dev();

    let run = |sync: &CalendarSync| -> CalendarRunReport {
        let out = Rc::new(RefCell::new(None));
        let out2 = Rc::clone(&out);
        sync.run(true, false, move |r| *out2.borrow_mut() = Some(r.clone()));
        loop_.drain();
        out.borrow_mut().take().unwrap()
    };
    let shown = |store: &Rc<RefCell<CalendarStore>>, from: Date, to: Date| -> Vec<String> {
        let data = events_of(&store.borrow().state("c-1"));
        let (occ, _) = occurrences(&data, from, to, &warsaw(), &ExpandLimits::default());
        occ.into_iter()
            .map(|o| {
                format!(
                    "{} {:02}:{:02} {}",
                    iso_date(o.start.date),
                    o.start.time.hour(),
                    o.start.time.minute(),
                    data.events[o.event].summary
                )
            })
            .collect()
    };

    let report = run(&sync_a);
    assert!(!report.error.is_error());
    assert_eq!(
        shown(&store_a, date(2026, 12, 1), date(2026, 12, 3)).len(),
        3
    );

    let at = Cell::new(utc(2026, 12, 1, 8, 0));
    let folder = store_a.borrow().folder().to_owned();
    let post = |mut i: EventIntent| -> bool {
        let now = at.get();
        at.set(now.checked_add(SignedDuration::from_millis(1)).unwrap());
        i.calendar_id = "c-1".to_owned();
        i.at = Some(now);
        i.id = new_intent_id(now);
        post_intent(files_a.as_ref(), &folder, &i)
    };

    let mut lunch = EventIntent {
        kind: IntentKind::Create,
        uid: new_event_uid(),
        ..EventIntent::default()
    };
    lunch.patch.title = Some("Obiad z Zosią — żurek".to_owned());
    lunch.patch.location = Some("Kraków, Rynek Główny".to_owned());
    lunch.patch.times.start = Some(EventMoment::Day(DateSpec::new(
        date(2026, 12, 4),
        Some(time(13, 0, 0, 0)),
    )));
    lunch.patch.times.end = Some(EventMoment::Time(time(14, 30, 0, 0)));
    lunch.patch.reminder_minutes = Some(15);
    assert!(post(lunch.clone()));

    let mut later = EventIntent {
        kind: IntentKind::Change,
        uid: "stand".to_owned(),
        instance: instance_from_text("20261202T093000@Europe/Warsaw"),
        ..EventIntent::default()
    };
    later.patch.times.start = Some(EventMoment::Time(time(10, 30, 0, 0)));
    assert!(post(later));

    let skip = EventIntent {
        kind: IntentKind::Delete,
        uid: "stand".to_owned(),
        instance: instance_from_text("20261203T093000@Europe/Warsaw"),
        ..EventIntent::default()
    };
    assert!(post(skip));

    let report = run(&sync_a);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(report.uploaded, 2);
    assert!(pending_intents(files_a.as_ref(), &folder, 1000).is_empty());
    assert!(store_a.borrow().state("c-1").outbox.is_empty());

    // Back on the other device, as written.
    let report = run(&sync_b);
    assert!(!report.error.is_error(), "{}", report.error.message);
    assert_eq!(
        shown(&store_b, date(2026, 12, 1), date(2026, 12, 4)),
        [
            "2026-12-01 09:30 Stand-up",
            "2026-12-02 10:30 Stand-up",
            "2026-12-04 09:30 Stand-up",
            "2026-12-04 13:00 Obiad z Zosią — żurek",
        ]
    );
    let there = events_of(&store_b.borrow().state("c-1"));
    let fields = event_fields(&there, &lunch.uid, None, &warsaw()).expect("lunch on B");
    assert_eq!(fields.edit.location, "Kraków, Rynek Główny");
    assert_eq!(fields.edit.end_time, Some(time(14, 30, 0, 0)));
    assert_eq!(fields.edit.reminder_minutes, 15);

    // Moved a day on, then deleted: both reach the other device.
    let mut mv = EventIntent {
        kind: IntentKind::Change,
        uid: lunch.uid.clone(),
        ..EventIntent::default()
    };
    mv.patch.times.start = Some(EventMoment::Day(DateSpec::day(date(2026, 12, 5))));
    assert!(post(mv));
    assert_eq!(sync_a.take_inbox(), 1);
    run(&sync_a);
    run(&sync_b);
    assert_eq!(
        shown(&store_b, date(2026, 12, 5), date(2026, 12, 5))
            .last()
            .unwrap(),
        "2026-12-05 13:00 Obiad z Zosią — żurek"
    );

    let gone = EventIntent {
        kind: IntentKind::Delete,
        uid: lunch.uid.clone(),
        ..EventIntent::default()
    };
    assert!(post(gone));
    run(&sync_a);
    run(&sync_b);
    assert!(
        event_fields(
            &events_of(&store_b.borrow().state("c-1")),
            &lunch.uid,
            None,
            &warsaw()
        )
        .is_err()
    );
}

// ---- SyncRunner, run_one, cancel, discover, report conversion -----------------------------------

#[test]
fn sync_runner_and_report_mapping() {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member("praca", "a.ics", &vtodo("a", "SUMMARY:Jeden\r\n"));
    let dev = Device::new(loop_.clone(), &server, None, ConflictPolicy::Newer);

    // Driven through SyncRunner trait.
    let got = Rc::new(RefCell::new(None::<SyncReport>));
    let got2 = Rc::clone(&got);
    let opts = SyncRunOptions {
        trigger: SyncTrigger::Manual,
        ..SyncRunOptions::default()
    };
    dev.sync.start_sync(
        opts,
        Box::new(move |r| *got2.borrow_mut() = Some(r.clone())),
    );
    loop_.drain();
    let sr = got.borrow_mut().take().expect("SyncRunner finished");
    assert_eq!(sr.downloaded, 1);
    assert!(!sr.cancelled);
    assert!(sr.started.is_some());
    assert!(sr.finished.is_some());
    assert!(!sr.failed());

    // Cancel before the loop ticks finishes as cancelled.
    let cancelled = Rc::new(RefCell::new(None::<SyncReport>));
    let cancelled2 = Rc::clone(&cancelled);
    dev.sync.start_sync(
        SyncRunOptions::default(),
        Box::new(move |r| *cancelled2.borrow_mut() = Some(r.clone())),
    );
    dev.sync.cancel_sync();
    loop_.drain();
    assert!(cancelled.borrow().as_ref().unwrap().cancelled);

    // run_one syncs a single calendar; discover finds it through CalendarSync.
    let one = Rc::new(RefCell::new(None::<CalendarRunReport>));
    let one2 = Rc::clone(&one);
    dev.sync
        .run_one("c-1", move |r| *one2.borrow_mut() = Some(r.clone()));
    loop_.drain();
    assert!(!one.borrow().as_ref().unwrap().error.is_error());

    let disc = Rc::new(RefCell::new(None));
    let disc2 = Rc::clone(&disc);
    let o = server.options();
    dev.sync
        .discover(&server.url(&o.root), &o.user, &o.password, move |d| {
            *disc2.borrow_mut() = Some(d);
        });
    loop_.drain();
    let d = disc.borrow_mut().take().unwrap();
    assert!(!d.error.is_error());
    assert_eq!(d.calendars.len(), 1);
    assert_eq!(d.calendars[0].name, "Praca");

    // Pending deletions and fatal network errors map into SyncReport accurately.
    let report = CalendarRunReport {
        refreshed: 0,
        downloaded: 0,
        uploaded: 0,
        failed: vec!["c-1".to_owned()],
        error: WebDavError::make(WebDavErrorCode::Network, "offline", "https://example.pl"),
        needs_confirmation: true,
        pending_deletions: vec!["Zadanie".to_owned()],
        ..CalendarRunReport::default()
    };
    let mapped = report.to_sync_report(&warsaw());
    assert!(mapped.failed());
    assert!(mapped.remote_error.is(WebDavErrorCode::Network));
    assert_eq!(mapped.errors.len(), 1);
    assert_eq!(mapped.errors[0].path, "c-1");
    assert_eq!(mapped.errors[0].code, "network");
    assert!(mapped.needs_confirmation);
    assert_eq!(mapped.pending_deletions.len(), 1);
    assert_eq!(mapped.pending_deletions[0].action, SyncAction::DeleteLocal);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Syncing any valid server VTODO settles in one run: the second run makes no PUT/DELETE and
    /// leaves the note byte for byte as it was.
    #[test]
    fn task_sync_is_idempotent(
        summary in "[A-Za-ząćęłńóśźż0-9]{1,30}",
        priority in 0u8..=9,
        day in 1i8..=28,
        done in any::<bool>(),
    ) {
        let loop_ = Loop::new();
        let server = FakeCalDav::with_defaults(loop_.clone());
        server.add_calendar("praca", praca());
        let mut lines = format!("SUMMARY:{summary}\r\nDUE;VALUE=DATE:202611{day:02}\r\n");
        if priority > 0 {
            lines.push_str(&format!("PRIORITY:{priority}\r\n"));
        }
        if done {
            lines.push_str("STATUS:COMPLETED\r\nCOMPLETED:20261119T120000Z\r\n");
        }
        server.put_member("praca", "item.ics", &vtodo("item-1", &lines));
        let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
        let first = dev.run(false);
        prop_assert!(!first.error.is_error());
        prop_assert_eq!(first.downloaded, 1);
        let page = dev.page();
        server.clear_log();
        let second = dev.run(false);
        prop_assert_eq!(second.downloaded + second.uploaded + second.deleted_local + second.deleted_remote, 0);
        prop_assert_eq!(server.count("PUT") + server.count("DELETE"), 0);
        prop_assert_eq!(dev.page(), page);
    }

    /// `to_sync_report` preserves every counter and treats non-network errors as per-item errors.
    #[test]
    fn to_sync_report_preserves_counts(
        refreshed in 0i32..20,
        downloaded in 0i32..20,
        uploaded in 0i32..20,
        deleted_local in 0i32..20,
        deleted_remote in 0i32..20,
        merged in 0i32..20,
    ) {
        let report = CalendarRunReport {
            refreshed,
            downloaded,
            uploaded,
            deleted_local,
            deleted_remote,
            merged,
            failed: vec!["c-1".to_owned()],
            error: WebDavError::make(WebDavErrorCode::Auth, "denied", ""),
            ..CalendarRunReport::default()
        };
        let sr = report.to_sync_report(&TimeZone::UTC);
        prop_assert_eq!(sr.downloaded, downloaded + refreshed);
        prop_assert_eq!(sr.uploaded, uploaded);
        prop_assert_eq!(sr.deleted_local, deleted_local);
        prop_assert_eq!(sr.deleted_remote, deleted_remote);
        prop_assert_eq!(sr.merged, merged);
        prop_assert!(!sr.failed()); // auth on one calendar is a per-item error, not fatal
        prop_assert_eq!(sr.errors.len(), 1);
    }
}

/// How the calendar-multiget of a changed member answers in [`changed_member`].
#[derive(Clone, Copy)]
enum Multiget {
    /// The member is left out of the 207.
    Omitted,
    /// A propstat with this status and no calendar-data.
    PropstatStatus(i32),
    /// The response's own status (gone: 404, 410).
    ResponseStatus(i32),
    /// The data, with the href written as given (`{path}` = the member's path, encoded).
    Data(&'static str),
}

const ZDZBLO: &str = "zadanie-źdźbło.ics";

/// A member synced once, then changed on the server (a new ETag listed by sync-collection), and
/// the second run with the multiget answering `multiget` and a GET of the member answering `get`
/// (`None`: the server's own answer). Returns the device, the token after the first run and the
/// second run's report.
fn changed_member(
    multiget: Multiget,
    get: Option<i32>,
) -> (Device, Rc<FakeCalDav>, String, CalendarRunReport) {
    let loop_ = Loop::new();
    let server = FakeCalDav::with_defaults(loop_.clone());
    server.add_calendar("praca", praca());
    server.put_member(
        "praca",
        ZDZBLO,
        &vtodo("zdzblo", "SUMMARY:Stare źdźbło\r\n"),
    );
    let dev = Device::new(loop_, &server, None, ConflictPolicy::Newer);
    let first = dev.run(false);
    assert!(!first.error.is_error(), "{}", first.error.message);
    let token = dev.state().sync_token;
    assert!(!token.is_empty());
    assert!(dev.page().contains("Stare źdźbło"));

    server.put_member(
        "praca",
        ZDZBLO,
        &vtodo("zdzblo", "SUMMARY:Nowe źdźbło ąćęłńóśźż\r\n"),
    );
    let new_etag = server.member("praca", ZDZBLO).expect("member").etag;
    let member = format!("{}praca/{ZDZBLO}", server.home_path());
    let mut u = Url::new("");
    u.set_path_decoded(&member);
    let encoded = u.to_encoded();
    assert!(encoded.contains("%C5%BAd%C5%BAb%C5%82o"), "{encoded}");
    let lower = Regex::new("%[0-9A-F]{2}")
        .unwrap()
        .replace_all(&encoded, |c: &regex::Captures| c[0].to_lowercase())
        .into_owned();
    let origin = server.options().origin;
    server.set_hook(move |request: &TransportRequest, path: &str| {
        if request.method == "GET" && path == member {
            return get.map(|s| TransportResponse::with_status(s, b""));
        }
        if request.method != "REPORT"
            || !String::from_utf8_lossy(&request.body).contains("calendar-multiget")
        {
            return None;
        }
        let response = match multiget {
            Multiget::Omitted => String::new(),
            Multiget::PropstatStatus(s) => format!(
                "<d:response><d:href>{encoded}</d:href><d:propstat><d:prop>\
                 <c:calendar-data/><d:getetag/></d:prop>\
                 <d:status>HTTP/1.1 {s} Nope</d:status></d:propstat></d:response>"
            ),
            Multiget::ResponseStatus(s) => format!(
                "<d:response><d:href>{encoded}</d:href>\
                 <d:status>HTTP/1.1 {s} Gone</d:status></d:response>"
            ),
            Multiget::Data(href) => format!(
                "<d:response><d:href>{}</d:href><d:propstat><d:prop>\
                 <d:getetag>\"{new_etag}\"</d:getetag><c:calendar-data>{}</c:calendar-data>\
                 </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
                href.replace("{origin}", &origin)
                    .replace("{lower}", &lower)
                    .replace("{encoded}", &encoded)
                    .replace("{path}", &member),
                String::from_utf8_lossy(&vtodo("zdzblo", "SUMMARY:Nowe źdźbło ąćęłńóśźż\r\n"))
            ),
        };
        let body = format!(
            "<?xml version=\"1.0\"?><d:multistatus xmlns:d=\"DAV:\" \
             xmlns:c=\"urn:ietf:params:xml:ns:caldav\">{response}</d:multistatus>"
        );
        Some(TransportResponse::with_status(207, body.as_bytes()))
    });
    server.clear_log();
    let report = dev.run(false);
    (dev, server, token, report)
}

/// The multiget leaves a changed member out, or answers it without data (500, 403), and a GET
/// of it fails too: the run fails and keeps the token, so the change is listed again next time.
#[test]
fn multiget_without_the_data_keeps_the_token() {
    for (label, multiget, get) in [
        ("omitted", Multiget::Omitted, 500),
        ("omitted, GET 403", Multiget::Omitted, 403),
        ("propstat 500", Multiget::PropstatStatus(500), 500),
        ("propstat 403", Multiget::PropstatStatus(403), 403),
    ] {
        let (dev, server, token, report) = changed_member(multiget, Some(get));
        assert!(report.error.is_error(), "{label}: no error");
        assert_eq!(dev.state().sync_token, token, "{label}");
        assert!(dev.page().contains("Stare źdźbło"), "{label}");
        assert_eq!(server.count("GET"), 1, "{label}");
    }
}

/// The multiget leaves a changed member out, or answers it without data: a GET of it brings it.
#[test]
fn multiget_without_the_data_falls_back_to_get() {
    for (label, multiget) in [
        ("omitted", Multiget::Omitted),
        ("propstat 500", Multiget::PropstatStatus(500)),
        ("propstat 403", Multiget::PropstatStatus(403)),
    ] {
        let (dev, server, token, report) = changed_member(multiget, None);
        assert!(
            !report.error.is_error(),
            "{label}: {}",
            report.error.message
        );
        assert_ne!(dev.state().sync_token, token, "{label}");
        assert!(dev.page().contains("Nowe źdźbło ąćęłńóśźż"), "{label}");
        assert_eq!(server.count("GET"), 1, "{label}");
    }
}

/// A changed member the multiget answers 404 or 410 for is gone: no error, the token advances
/// and the member leaves the local state. A 404 inside a propstat is confirmed with a GET.
#[test]
fn multiget_gone_member_advances_the_token() {
    for (label, multiget, get, gets) in [
        ("404", Multiget::ResponseStatus(404), 500, 0),
        ("410", Multiget::ResponseStatus(410), 500, 0),
        (
            "propstat 404, GET 404",
            Multiget::PropstatStatus(404),
            404,
            1,
        ),
        ("omitted, GET 410", Multiget::Omitted, 410, 1),
    ] {
        let (dev, server, token, report) = changed_member(multiget, Some(get));
        assert!(
            !report.error.is_error(),
            "{label}: {}",
            report.error.message
        );
        assert_ne!(dev.state().sync_token, token, "{label}");
        assert!(
            !dev.state().resources.keys().any(|p| p.ends_with(ZDZBLO)),
            "{label}"
        );
        assert_eq!(server.count("GET"), gets, "{label}");
    }
}

/// The multiget's hrefs as servers write them (percent-encoded, raw Polish, absolute, a
/// lower-case escape) match the members asked for: nothing is fetched again.
#[test]
fn multiget_hrefs_match_however_written() {
    for href in [
        "{encoded}",
        "{path}",
        "{origin}{encoded}",
        "{origin}{path}",
        "{lower}",
    ] {
        let (dev, server, token, report) = changed_member(Multiget::Data(href), Some(500));
        assert!(!report.error.is_error(), "{href}: {}", report.error.message);
        assert_ne!(dev.state().sync_token, token, "{href}");
        assert!(dev.page().contains("Nowe źdźbło ąćęłńóśźż"), "{href}");
        assert_eq!(server.count("GET"), 0, "{href}");
    }
}
