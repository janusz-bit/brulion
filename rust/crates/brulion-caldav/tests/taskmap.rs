//! Tasks of CalDAV as task lines: fields read from a line and from a VTODO, a line edited token by
//! token (the rest kept byte for byte), a VTODO patched (what Brulion does not know stays), new
//! lines and VTODOs, how a line keeps its UID, the VTIMEZONE of the device's zone
//! (`tst_caldav_taskmap`).

use brulion_caldav::taskmap::{
    ALL_FIELDS, FIELD_CATEGORIES, FIELD_COMPLETED, FIELD_DESCRIPTION, FIELD_DUE, FIELD_PARENT,
    FIELD_PRIORITY, FIELD_RECURRENCE, FIELD_REMINDERS, FIELD_START, FIELD_STATUS, FIELD_SUMMARY,
    TaskFields, TaskReminder, TodoContext, apply_fields_to_body, block_id_for_uid, changed_fields,
    fields_from_block, fields_from_todo, first_todo, new_task_block_id, new_task_body, new_todo,
    patch_todo, uid_for_block_id, with_fields,
};
use brulion_caldav::zones::ZoneTable;
use brulion_dates::DateSpec;
use brulion_io::ical;
use brulion_markdown::{Block, Priority, TaskStatus, VaultConfig, is_valid_block_id, parse_note};
use brulion_qtjson::{Object, parse};
use jiff::civil::{Date, Time, date};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").expect("the time zone database is bundled for the tests")
}

fn t(h: i8, m: i8) -> Time {
    Time::new(h, m, 0, 0).unwrap()
}

fn spec(d: Date, time: Option<Time>) -> DateSpec {
    DateSpec::new(d, time)
}

fn task_block(line: &str) -> Block {
    let note = parse_note("a.md", line, &VaultConfig::default(), &TimeZone::UTC);
    note.blocks
        .into_iter()
        .find(|b| b.task.is_some())
        .expect("a task block")
}

fn todo_fields(ics: &[u8]) -> TaskFields {
    let mut warnings = Vec::new();
    let roots = ical::parse(ics, &mut warnings);
    let mut zones = ZoneTable::default();
    for r in &roots {
        zones.add_calendar(r);
    }
    fields_from_todo(first_todo(&roots).unwrap(), &zones, &warsaw(), t(9, 0))
}

fn from_todo(todo_lines: &str, extra: &str) -> TaskFields {
    todo_fields(
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{extra}BEGIN:VTODO\r\nUID:t1\r\n{todo_lines}END:VTODO\r\nEND:VCALENDAR\r\n"
        )
        .as_bytes(),
    )
}

fn context() -> TodoContext {
    TodoContext::new(
        date(2026, 11, 20)
            .at(10, 0, 0, 0)
            .to_zoned_datetime(warsaw())
            .unwrap(),
        Some(warsaw()),
    )
}

#[test]
fn fields_from_line() {
    let b = task_block(
        "- [/] Zadzwonić do #Ania jutro #praca #pilne ⏫ 🔁 every week 📅 2026-11-21 18:00 \
         ⏳ 2026-11-20 ⏰ 2026-11-21 17:45 ⏰! 2026-11-21 17:55 ^c1\n\
         \x20 Numer: 600 100 200\n  \\- nie zapomnieć\n  status:: ważne\n",
    );
    let f = fields_from_block(&b, t(9, 0));
    // a tag in the sentence stays text
    assert_eq!(f.summary, "Zadzwonić do #Ania jutro");
    assert_eq!(f.categories, vec!["praca", "pilne"]);
    assert_eq!(f.status, TaskStatus::Doing);
    assert_eq!(f.priority, Priority::High);
    assert_eq!(f.recurrence, "every week");
    assert_eq!(f.due, Some(spec(date(2026, 11, 21), Some(t(18, 0)))));
    assert_eq!(f.start, Some(spec(date(2026, 11, 20), None)));
    assert_eq!(f.reminders.len(), 2);
    assert!(f.reminders[1].alarm);
    assert_eq!(f.description, "Numer: 600 100 200\n- nie zapomnieć");
}

#[test]
fn fields_from_vtodo() {
    let zone = "BEGIN:VTIMEZONE\r\nTZID:Moja strefa\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\n\
                TZOFFSETFROM:-0500\r\nTZOFFSETTO:-0500\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
    let mut f = from_todo(
        "SUMMARY:Kupić mleko\\, masło\r\nSTATUS:NEEDS-ACTION\r\nDUE;TZID=America/New_York:20261121T120000\r\n\
         DTSTART;VALUE=DATE:20261120\r\nPRIORITY:2\r\nCATEGORIES:Zakupy,Dom\r\nCATEGORIES:Ważne\r\n\
         RRULE:FREQ=WEEKLY;BYDAY=MO,FR\r\nDESCRIPTION:Pierwsza\\nDruga\r\n\
         RELATED-TO;RELTYPE=PARENT:rodzic\r\n\
         BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;RELATED=END:-PT15M\r\nEND:VALARM\r\n\
         BEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER;VALUE=DATE-TIME:20261121T160000Z\r\nEND:VALARM\r\n\
         BEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-P1D\r\nEND:VALARM\r\n",
        "",
    );
    assert_eq!(f.summary, "Kupić mleko, masło");
    assert_eq!(f.status, TaskStatus::Todo);
    assert_eq!(f.due, Some(spec(date(2026, 11, 21), Some(t(18, 0)))));
    assert_eq!(f.start, Some(spec(date(2026, 11, 20), None)));
    assert_eq!(f.priority, Priority::High);
    assert_eq!(f.categories, vec!["Zakupy", "Dom", "Ważne"]);
    assert_eq!(f.recurrence, "every week on Monday, Friday");
    assert_eq!(f.description, "Pierwsza\nDruga");
    assert_eq!(f.parent_uid, "rodzic");
    // the e-mail alarm is not Brulion's
    assert_eq!(f.reminders.len(), 2);
    assert_eq!(f.reminders[0].at, spec(date(2026, 11, 21), Some(t(17, 45))));
    assert_eq!(f.reminders[1].at, spec(date(2026, 11, 21), Some(t(17, 0))));
    assert!(f.reminders[1].alarm);
    // Completed, a custom zone, a summary with token characters.
    f = from_todo(
        "SUMMARY:Raport 📅 2026-01-01 ^abc\r\nSTATUS:COMPLETED\r\nCOMPLETED:20261119T230500Z\r\n\
         DUE;TZID=Moja strefa:20261119T120000\r\nPRIORITY:9\r\n",
        zone,
    );
    assert_eq!(f.summary, "Raport 2026-01-01");
    assert_eq!(f.status, TaskStatus::Done);
    // 23:05 UTC is past midnight in Warsaw
    assert_eq!(f.completed, Some(date(2026, 11, 20)));
    assert_eq!(f.due, Some(spec(date(2026, 11, 19), Some(t(18, 0)))));
    assert_eq!(f.priority, Priority::Low);
    // A rule Brulion cannot write keeps its simplest form.
    f = from_todo("SUMMARY:X\r\nRRULE:FREQ=MONTHLY;BYDAY=2TU\r\n", "");
    assert_eq!(f.recurrence, "");
    f = from_todo(
        "SUMMARY:X\r\nRRULE:FREQ=DAILY;COUNT=5\r\nSTATUS:IN-PROCESS\r\n",
        "",
    );
    assert_eq!(f.recurrence, "every day");
    assert_eq!(f.status, TaskStatus::Doing);
    f = from_todo("SUMMARY:X\r\nSTATUS:CANCELLED\r\n", "");
    assert_eq!(f.status, TaskStatus::Cancelled);
}

#[test]
fn new_line() {
    let mut f = TaskFields {
        summary: "Zapłacić rachunek za prąd".to_owned(),
        categories: vec![
            "Dom i ogród".to_owned(),
            "2026".to_owned(),
            "rachunki".to_owned(),
        ],
        priority: Priority::Medium,
        recurrence: "every month on the 10th".to_owned(),
        start: Some(spec(date(2026, 12, 1), None)),
        due: Some(spec(date(2026, 12, 10), Some(t(12, 0)))),
        reminders: vec![TaskReminder {
            at: spec(date(2026, 12, 10), Some(t(9, 0))),
            alarm: false,
        }],
        description: "Konto: 12 3456\n- przelewem\n# nie gotówką".to_owned(),
        ..TaskFields::default()
    };
    let body = new_task_body(&f, "cabc123def456");
    assert_eq!(
        body,
        "[ ] Zapłacić rachunek za prąd #Dom-i-ogród #rachunki 🔼 🔁 every month on the 10th ⏳ 2026-12-01 \
         📅 2026-12-10 12:00 ⏰ 2026-12-10 09:00 ^cabc123def456\nKonto: 12 3456\n\\- przelewem\n\\# nie gotówką"
    );
    // Read back, the line has the same fields (categories as tags).
    let b = task_block(&format!("- {}", body.replace('\n', "\n  ")));
    let back = fields_from_block(&b, t(9, 0));
    assert_eq!(b.id, "cabc123def456");
    let expected = TaskFields {
        categories: vec!["Dom-i-ogród".to_owned(), "rachunki".to_owned()],
        ..f.clone()
    };
    assert_eq!(changed_fields(&back, &expected), 0);
    // Done: ✅ and no reminders.
    f.status = TaskStatus::Done;
    f.completed = Some(date(2026, 12, 9));
    assert!(new_task_body(&f, "x").contains("✅ 2026-12-09 ^x"));
    assert!(!new_task_body(&f, "x").contains('⏰'));
}

#[test]
fn apply_to_body() {
    let rows: [(&str, &str, u32, &str); 12] = [
        (
            "done",
            "[ ] Kupić mleko 📅 2026-11-21 ^c1",
            FIELD_STATUS,
            "[x] Kupić mleko 📅 2026-11-21 ✅ 2026-11-20 ^c1",
        ),
        (
            "logseq keyword",
            "TODO Kupić mleko ^c1",
            FIELD_STATUS,
            "DONE Kupić mleko ✅ 2026-11-20 ^c1",
        ),
        (
            "due changed",
            "[ ] Kupić mleko 📅 2026-11-21 ^c1",
            FIELD_DUE,
            "[ ] Kupić mleko 📅 2026-11-22 18:00 ^c1",
        ),
        (
            "due added",
            "[ ] Kupić mleko ^c1",
            FIELD_DUE,
            "[ ] Kupić mleko 📅 2026-11-22 18:00 ^c1",
        ),
        (
            "start on 🛫",
            "[ ] Kupić mleko 🛫 2026-11-01 ^c1",
            FIELD_START,
            "[ ] Kupić mleko 🛫 2026-11-19 ^c1",
        ),
        (
            "priority removed",
            "[ ] Kupić mleko ⏫ 📅 2026-11-21 ^c1",
            FIELD_PRIORITY,
            "[ ] Kupić mleko 📅 2026-11-21 ^c1",
        ),
        (
            "summary, tokens and tags kept",
            "[ ] Kupić mleko #zakupy ⏫ 📅 2026-11-21 ^c1",
            FIELD_SUMMARY,
            "[ ] Kupić mleko i chleb #zakupy ⏫ 📅 2026-11-21 ^c1",
        ),
        (
            "categories",
            "[ ] Kupić mleko #zakupy ⏫ ^c1",
            FIELD_CATEGORIES,
            "[ ] Kupić mleko #dom #Ważne ⏫ ^c1",
        ),
        (
            "reminders replaced",
            "[ ] Kupić mleko ⏰ 2026-11-21 09:00 ^c1",
            FIELD_REMINDERS,
            "[ ] Kupić mleko ⏰! 2026-11-22 17:30 ^c1",
        ),
        (
            "recurrence",
            "[ ] Basen 🔁 every week 📅 2026-11-23 ^c1",
            FIELD_RECURRENCE,
            "[ ] Basen 🔁 every 2 weeks 📅 2026-11-23 ^c1",
        ),
        (
            "description, properties kept",
            "[ ] Kupić mleko ^c1\nstara linia\nstatus:: ważne",
            FIELD_DESCRIPTION,
            "[ ] Kupić mleko ^c1\nstatus:: ważne\nnowa\n\\- lista",
        ),
        (
            "cancelled",
            "[ ] Kupić mleko ^c1",
            FIELD_STATUS,
            "[-] Kupić mleko ❌ 2026-11-20 ^c1",
        ),
    ];
    for (name, body, mask, expected) in rows {
        let mut f = TaskFields {
            summary: "Kupić mleko i chleb".to_owned(),
            status: if name == "cancelled" {
                TaskStatus::Cancelled
            } else {
                TaskStatus::Done
            },
            completed: Some(date(2026, 11, 20)),
            due: Some(spec(date(2026, 11, 22), Some(t(18, 0)))),
            start: Some(spec(date(2026, 11, 19), None)),
            priority: Priority::None,
            categories: vec!["dom".to_owned(), "Ważne".to_owned()],
            reminders: vec![TaskReminder {
                at: spec(date(2026, 11, 22), Some(t(17, 30))),
                alarm: true,
            }],
            recurrence: "every 2 weeks".to_owned(),
            description: "nowa\n- lista".to_owned(),
            ..TaskFields::default()
        };
        if mask & FIELD_REMINDERS != 0 {
            f.status = TaskStatus::Todo;
        }
        assert_eq!(
            apply_fields_to_body(body, &f, mask, date(2026, 11, 20)),
            expected,
            "{name}"
        );
    }
}

#[test]
fn line_stays_line_after_edits() {
    // Every field at once: the line still parses to them.
    let f = TaskFields {
        summary: "Napisać list, ważny".to_owned(),
        status: TaskStatus::Doing,
        due: Some(spec(date(2027, 1, 5), None)),
        priority: Priority::Low,
        categories: vec!["listy".to_owned()],
        reminders: vec![TaskReminder {
            at: spec(date(2027, 1, 4), Some(t(8, 0))),
            alarm: false,
        }],
        recurrence: "every year".to_owned(),
        ..TaskFields::default()
    };
    let body = apply_fields_to_body("[ ] Stare ⏫ ^cid", &f, ALL_FIELDS, date(2026, 11, 20));
    let b = task_block(&format!("- {body}"));
    assert_eq!(b.id, "cid");
    assert_eq!(changed_fields(&fields_from_block(&b, t(9, 0)), &f), 0);
}

#[test]
fn patch_keeps_unknown() {
    let ics = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Nextcloud Tasks//EN\r\nBEGIN:VTODO\r\nUID:t1\r\n\
SUMMARY:Stare\r\nX-APPLE-SORT-ORDER:42\r\nSEQUENCE:3\r\nCLASS:PRIVATE\r\nPERCENT-COMPLETE:40\r\n\
ATTACH:https://example.pl/plik.pdf\r\nBEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-P1D\r\n\
SUMMARY:x\r\nEND:VALARM\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\nEND:VALARM\r\n\
END:VTODO\r\nEND:VCALENDAR\r\n";
    let mut f = TaskFields {
        summary: "Nowe; z przecinkiem, i ąę".to_owned(),
        status: TaskStatus::Done,
        completed: Some(date(2026, 11, 20)),
        reminders: vec![TaskReminder {
            at: spec(date(2026, 11, 21), Some(t(9, 0))),
            alarm: false,
        }],
        ..TaskFields::default()
    };
    let ctx = context();
    let patched = patch_todo(
        ics,
        &f,
        FIELD_SUMMARY | FIELD_STATUS | FIELD_REMINDERS,
        &ctx,
    );
    assert!(!patched.is_empty());
    let text = String::from_utf8(patched.clone()).unwrap();
    assert!(text.contains("X-APPLE-SORT-ORDER:42"));
    assert!(text.contains("CLASS:PRIVATE"));
    assert!(text.contains("ATTACH:https://example.pl/plik.pdf"));
    assert!(text.contains("ACTION:EMAIL"));
    // Brulion's alarms replaced
    assert!(!text.contains("TRIGGER:-PT5M"));
    // a done task rings no more
    assert!(!text.contains("TRIGGER;VALUE=DATE-TIME"));
    assert!(text.contains("SUMMARY:Nowe\\; z przecinkiem\\, i ąę"));
    assert!(text.contains("STATUS:COMPLETED"));
    assert!(text.contains("COMPLETED:20261120T090000Z"));
    assert!(text.contains("PERCENT-COMPLETE:100"));
    assert!(text.contains("SEQUENCE:4"));
    assert!(text.contains("PRODID:-//Nextcloud Tasks//EN"));
    // Read back: the fields written.
    let back = todo_fields(&patched);
    assert_eq!(
        changed_fields(&back, &f)
            & (FIELD_SUMMARY | FIELD_STATUS | FIELD_REMINDERS | FIELD_COMPLETED),
        0
    );
    // Reopened: COMPLETED goes, the old PERCENT-COMPLETE of 100 too.
    f.status = TaskStatus::Todo;
    let reopened = String::from_utf8(patch_todo(
        &patched,
        &f,
        FIELD_STATUS | FIELD_REMINDERS,
        &ctx,
    ))
    .unwrap();
    assert!(reopened.contains("TRIGGER;VALUE=DATE-TIME:20261121T080000Z"));
    assert!(!reopened.contains("COMPLETED:"));
    assert!(!reopened.contains("PERCENT-COMPLETE"));
    assert!(reopened.contains("STATUS:NEEDS-ACTION"));
    assert!(
        patch_todo(
            b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n",
            &f,
            FIELD_STATUS,
            &ctx
        )
        .is_empty()
    );
}

#[test]
fn new_todo_has_zone() {
    let f = TaskFields {
        summary: "Spotkanie".to_owned(),
        due: Some(spec(date(2026, 11, 21), Some(t(18, 0)))),
        parent_uid: "rodzic-1".to_owned(),
        ..TaskFields::default()
    };
    let mut ctx = context();
    let ics = new_todo("brulion-abc", &f, &ctx);
    let text = String::from_utf8(ics.clone()).unwrap();
    assert!(text.contains("BEGIN:VTIMEZONE\r\nTZID:Europe/Warsaw"));
    assert!(text.contains("DUE;TZID=Europe/Warsaw:20261121T180000"));
    assert!(text.contains("RELATED-TO;RELTYPE=PARENT:rodzic-1"));
    assert!(text.contains("UID:brulion-abc"));
    assert!(text.contains("STATUS:NEEDS-ACTION"));
    // The VTIMEZONE written reads back as Warsaw's rules (no database needed to read it).
    let mut warnings = Vec::new();
    let roots = ical::parse(&ics, &mut warnings);
    let mut zones = ZoneTable::default();
    zones.add_calendar(&roots[0]);
    let zone = zones
        .definition("Europe/Warsaw")
        .expect("the zone is written");
    let utc_ms = |y: i16, m: i8, d: i8| {
        date(y, m, d)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp()
            .as_millisecond()
    };
    assert_eq!(zone.offset_at_utc(utc_ms(2027, 7, 1)), Some(7200));
    assert_eq!(zone.offset_at_utc(utc_ms(2027, 12, 1)), Some(3600));
    // UTC: no zone.
    ctx.zone = Some(TimeZone::UTC);
    assert!(
        !String::from_utf8(new_todo("u", &f, &ctx))
            .unwrap()
            .contains("VTIMEZONE")
    );
}

#[test]
fn patch_related_to() {
    type RelatedToRow<'a> = (&'a str, &'a str, &'a str, Vec<&'a str>, Vec<&'a str>);
    let rows: Vec<RelatedToRow<'_>> = vec![
        (
            "none to a parent",
            "SUMMARY:Zażółć\r\n",
            "rodzic",
            vec!["RELATED-TO;RELTYPE=PARENT:rodzic", "SUMMARY:Zażółć"],
            vec![],
        ),
        (
            "parent changed",
            "SUMMARY:A\r\nRELATED-TO;RELTYPE=PARENT:stary\r\n",
            "nowy",
            vec!["RELTYPE=PARENT:nowy"],
            vec!["stary"],
        ),
        (
            "no RELTYPE is the parent",
            "SUMMARY:A\r\nRELATED-TO:stary\r\n",
            "nowy",
            vec!["RELTYPE=PARENT:nowy"],
            vec!["RELATED-TO:stary"],
        ),
        (
            "out to the top level",
            "SUMMARY:A\r\nRELATED-TO;RELTYPE=PARENT:stary\r\n",
            "",
            vec!["SUMMARY:A"],
            vec!["RELATED-TO"],
        ),
        (
            "other relations stay",
            "SUMMARY:A\r\nRELATED-TO;RELTYPE=CHILD:dziecko\r\nRELATED-TO;RELTYPE=PARENT:stary\r\n\
             RELATED-TO;RELTYPE=SIBLING:brat\r\n",
            "nowy",
            vec![
                "RELTYPE=CHILD:dziecko",
                "RELTYPE=SIBLING:brat",
                "RELTYPE=PARENT:nowy",
            ],
            vec!["stary"],
        ),
        (
            "an escaped uid",
            "SUMMARY:A\r\n",
            "a,b;c",
            vec!["RELTYPE=PARENT:a\\,b\\;c"],
            vec![],
        ),
    ];
    for (name, lines, parent, has, has_not) in rows {
        let ics = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:x\r\n{lines}END:VTODO\r\nEND:VCALENDAR\r\n"
        );
        let ctx = context();
        let mut f = todo_fields(ics.as_bytes());
        f.parent_uid = parent.to_owned();
        let out = String::from_utf8(patch_todo(ics.as_bytes(), &f, FIELD_PARENT, &ctx)).unwrap();
        assert!(!out.is_empty(), "{name}");
        for h in &has {
            assert!(out.contains(h), "{name}: {h} in {out}");
        }
        for h in &has_not {
            assert!(!out.contains(h), "{name}: {h} in {out}");
        }
        // Read back, the parent is the one set (an escaped UID unescaped).
        assert_eq!(todo_fields(out.as_bytes()).parent_uid, parent, "{name}");
        let was = todo_fields(ics.as_bytes()).parent_uid;
        assert_eq!(
            changed_fields(&todo_fields(ics.as_bytes()), &f),
            if parent == was { 0 } else { FIELD_PARENT },
            "{name}"
        );
    }
}

#[test]
fn uids() {
    assert_eq!(block_id_for_uid("brulion-k3x9a2b4c6d8"), "k3x9a2b4c6d8");
    assert_eq!(uid_for_block_id("k3x9a2b4c6d8"), "brulion-k3x9a2b4c6d8");
    let id = block_id_for_uid("040000008200E00074C5B7101A82E00800000000@google.com");
    assert_eq!(id.chars().count(), 13);
    assert!(id.starts_with('c'));
    assert!(is_valid_block_id(&id));
    // stable
    assert_eq!(
        block_id_for_uid("040000008200E00074C5B7101A82E00800000000@google.com"),
        id
    );
    assert_ne!(block_id_for_uid("zażółć-gęślą"), id);
    // nothing after the prefix
    assert!(block_id_for_uid("brulion-").starts_with('c'));
    // not an id
    assert!(block_id_for_uid("brulion-a b").starts_with('c'));
    let fresh = new_task_block_id();
    assert_eq!(fresh.chars().count(), 12);
    assert!(is_valid_block_id(&fresh));
    assert_ne!(fresh, new_task_block_id());
}

#[test]
fn json() {
    let f = TaskFields {
        summary: "Żółw".to_owned(),
        status: TaskStatus::Deferred,
        due: Some(spec(date(2026, 11, 21), Some(t(18, 0)))),
        start: Some(spec(date(2026, 11, 20), None)),
        priority: Priority::Highest,
        completed: Some(date(2026, 11, 19)),
        recurrence: "every day".to_owned(),
        reminders: vec![TaskReminder {
            at: spec(date(2026, 11, 21), Some(t(9, 0))),
            alarm: true,
        }],
        categories: vec!["a".to_owned()],
        description: "opis\nlinia".to_owned(),
        parent_uid: "p".to_owned(),
    };
    assert_eq!(TaskFields::from_json(&f.to_json()), f);
    let odd = parse(br#"{"status": 99, "due": "jutro"}"#)
        .unwrap()
        .to_object();
    assert_eq!(TaskFields::from_json(&odd).status, TaskStatus::Deferred);
    assert_eq!(TaskFields::from_json(&odd).due, None);
    assert_eq!(TaskFields::from_json(&Object::new()), TaskFields::default());
}

#[test]
fn normalisation() {
    let mut a = TaskFields {
        summary: "  Kupić   mleko ".to_owned(),
        status: TaskStatus::Deferred,
        priority: Priority::Highest,
        // not done: no completion date
        completed: Some(date(2026, 1, 1)),
        categories: vec!["Zakupy".to_owned(), "dom".to_owned()],
        recurrence: "co tydzień".to_owned(),
        ..TaskFields::default()
    };
    let mut b = TaskFields {
        summary: "Kupić mleko".to_owned(),
        status: TaskStatus::Todo,
        priority: Priority::High,
        categories: vec!["DOM".to_owned(), "zakupy".to_owned()],
        recurrence: "every week".to_owned(),
        ..TaskFields::default()
    };
    assert_eq!(changed_fields(&a, &b), 0);
    b.priority = Priority::Medium;
    assert_eq!(changed_fields(&a, &b), FIELD_PRIORITY);
    let merged = with_fields(&a, &b, FIELD_PRIORITY);
    assert_eq!(merged.priority, Priority::Medium);
    assert_eq!(merged.summary, a.summary);
    a.reminders.clear();
}

#[test]
fn a_todo_context_without_a_zone_writes_floating_times() {
    let f = TaskFields {
        summary: "Pływające".to_owned(),
        due: Some(spec(date(2026, 11, 21), Some(t(18, 0)))),
        ..TaskFields::default()
    };
    let now: ZonedDateTime = Timestamp::from_second(1_790_000_000)
        .unwrap()
        .to_zoned_datetime(TimeZone::UTC);
    let ctx = TodoContext::new(now, None);
    let text = String::from_utf8(new_todo("f", &f, &ctx)).unwrap();
    assert!(text.contains("DUE:20261121T180000\r\n"), "{text}");
    assert!(!text.contains("VTIMEZONE"));
}
