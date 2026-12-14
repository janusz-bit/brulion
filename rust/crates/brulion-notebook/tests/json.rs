//! `tst_notebook_json`: JSON of the model — the names of statuses, priorities and kinds (also from
//! Polish and German words), and the shapes brulion-cli prints — the keys of the app's maps.

use brulion_dataview::{InlineKind, InlineValue};
use brulion_dates::Weekday;
use brulion_index::query::{QueryOptions, QueryType, parse_query};
use brulion_index::{DEFAULT_SEARCH_LIMIT, VaultIndex, run_query};
use brulion_markdown::VaultConfig as DialectConfig;
use brulion_markdown::parse_note;
use brulion_markdown::types::{BlockKind, LinkKind, Priority, TaskStatus};
use brulion_notebook::*;
use brulion_qtjson::Object;
use brulion_reminders::{CalendarItem, CalendarKind, ScheduledNotification};
use brulion_vault::config::{FlashcardsConfig, VaultConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;

fn keys(o: &Object) -> Vec<String> {
    let mut out: Vec<String> = o.keys().map(str::to_owned).collect();
    out.sort();
    out
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

fn s(o: &Object, key: &str) -> String {
    o.value(key).to_qstring()
}

#[test]
fn status_words() {
    use TaskStatus as S;
    let rows: Vec<(&str, &str, Option<TaskStatus>)> = vec![
        ("todo", "todo", Some(S::Todo)),
        ("open", "open", Some(S::Todo)),
        ("do zrobienia", "Do zrobienia", Some(S::Todo)),
        ("doing", "DOING", Some(S::Doing)),
        ("w toku", "w toku", Some(S::Doing)),
        ("in-progress", "in_progress", Some(S::Doing)),
        ("done", "done", Some(S::Done)),
        ("zrobione", "zrobione", Some(S::Done)),
        ("wykonane", "Wykonane", Some(S::Done)),
        ("cancel", "cancel", Some(S::Cancelled)),
        ("canceled", "canceled", Some(S::Cancelled)),
        ("anulowane", "anulowane", Some(S::Cancelled)),
        ("defer", "defer", Some(S::Deferred)),
        ("odłożone", "odłożone", Some(S::Deferred)),
        ("odlozone", "odlozone", Some(S::Deferred)),
        ("unknown", "gotowe?", None),
        ("empty", "", None),
    ];
    for (name, word, status) in rows {
        let found = task_status_from_name(word);
        assert_eq!(found, status, "{name}");
        if let Some(found) = found {
            assert_eq!(
                task_status_from_name(task_status_name(found)),
                Some(found),
                "{name}"
            );
        }
    }
}

#[test]
fn priority_words() {
    assert_eq!(priority_from_name("najwyższy"), Some(Priority::Highest));
    assert_eq!(priority_from_name("WYSOKI"), Some(Priority::High));
    assert_eq!(priority_from_name("średni"), Some(Priority::Medium));
    assert_eq!(priority_from_name("low"), Some(Priority::Low));
    assert_eq!(priority_from_name("brak"), Some(Priority::None));
    assert_eq!(priority_from_name("pilne"), None);
    assert_eq!(priority_name_of(Priority::None), "");
    assert_eq!(priority_name_of(Priority::Lowest), "lowest");
}

#[test]
fn german_status_words() {
    use TaskStatus as S;
    let rows: &[(&str, Option<TaskStatus>)] = &[
        ("Zu erledigen", Some(S::Todo)),
        ("zu-erledigen", Some(S::Todo)),
        ("zu_erledigen", Some(S::Todo)),
        ("offen", Some(S::Todo)),
        ("In Arbeit", Some(S::Doing)),
        ("IN ARBEIT", Some(S::Doing)),
        ("in-arbeit", Some(S::Doing)),
        ("Erledigt", Some(S::Done)),
        ("fertig", Some(S::Done)),
        ("Abgebrochen", Some(S::Cancelled)),
        ("abbrechen", Some(S::Cancelled)),
        ("storniert", Some(S::Cancelled)),
        ("Zurückgestellt", Some(S::Deferred)),
        ("ZURÜCKGESTELLT", Some(S::Deferred)),
        ("zurueckgestellt", Some(S::Deferred)),
        ("zuru\u{0308}ckgestellt", Some(S::Deferred)),
        ("verschoben", Some(S::Deferred)),
        ("Wartet", Some(S::Deferred)),
        ("  erledigt  ", Some(S::Done)),
        // Polish and English words keep their meaning next to the German ones.
        ("odłożone", Some(S::Deferred)),
        ("Do zrobienia", Some(S::Todo)),
        ("waiting", Some(S::Deferred)),
        // Not statuses.
        ("erledigen", None),
        ("geschlossen?", None),
        ("größe", None),
        ("ß", None),
    ];
    for &(word, status) in rows {
        assert_eq!(task_status_from_name(word), status, "{word:?}");
    }
}

#[test]
fn german_priority_words() {
    use Priority as P;
    let rows: &[(&str, Option<Priority>)] = &[
        ("Höchste", Some(P::Highest)),
        ("HÖCHSTE", Some(P::Highest)),
        ("hoechste", Some(P::Highest)),
        ("ho\u{0308}chste", Some(P::Highest)),
        ("Hoch", Some(P::High)),
        ("Mittel", Some(P::Medium)),
        ("Niedrig", Some(P::Low)),
        ("Niedrigste", Some(P::Lowest)),
        ("Keine", Some(P::None)),
        ("normal", Some(P::None)),
        (" hoch ", Some(P::High)),
        // Polish words keep their meaning next to the German ones.
        ("najwyższy", Some(P::Highest)),
        ("średni", Some(P::Medium)),
        ("najniższy", Some(P::Lowest)),
        // Not priorities.
        ("höher", None),
        ("dringend", None),
        ("groß", None),
        ("", None),
    ];
    for &(word, priority) in rows {
        assert_eq!(priority_from_name(word), priority, "{word:?}");
    }
}

#[test]
fn priority_and_status_words_are_those_of_queries() {
    // The words a task is written with (CLI, MCP, automations) are the words queries filter by.
    for word in [
        "highest",
        "high",
        "medium",
        "low",
        "lowest",
        "none",
        "normal",
        "najwyższy",
        "wysoki",
        "średni",
        "niski",
        "najniższy",
        "brak",
        "normalny",
        "höchste",
        "hoechste",
        "hoch",
        "mittel",
        "niedrig",
        "niedrigste",
        "keine",
    ] {
        let q = parse_query(&format!("priority:{word}"))
            .unwrap_or_else(|e| panic!("{word}: {}", e.english()));
        assert_eq!(
            Some(q.filters[0].priorities[0]),
            priority_from_name(word),
            "{word}"
        );
    }
    for word in [
        "todo",
        "doing",
        "done",
        "cancelled",
        "deferred",
        "do-zrobienia",
        "w-toku",
        "zrobione",
        "anulowane",
        "odłożone",
        "zu-erledigen",
        "in-arbeit",
        "erledigt",
        "fertig",
        "abgebrochen",
        "storniert",
        "zurückgestellt",
        "zurueckgestellt",
        "verschoben",
        "wartet",
    ] {
        let q = parse_query(&format!("status:{word}"))
            .unwrap_or_else(|e| panic!("{word}: {}", e.english()));
        assert_eq!(
            q.filters[0].statuses,
            vec![task_status_from_name(word).unwrap_or_else(|| panic!("{word}"))],
            "{word}"
        );
    }
}

#[test]
fn kind_names() {
    // The names of the JSON export "brulion-export v1" (io uses these functions).
    assert_eq!(block_kind_name(BlockKind::ListItem), "listItem");
    assert_eq!(block_kind_name(BlockKind::Frontmatter), "frontmatter");
    assert_eq!(link_kind_name(LinkKind::BlockRef), "blockRef");
    assert_eq!(link_kind_name(LinkKind::Url), "url");
    assert_eq!(query_type_name(QueryType::Reminders), "reminders");
    assert_eq!(calendar_kind_name(CalendarKind::Scheduled), "scheduled");
    assert_eq!(task_status_name(TaskStatus::Cancelled), "cancelled");
}

#[test]
fn task_and_block_shapes() {
    let note = parse_note(
        "Dom.md",
        "- [ ] Zapłacić rachunek ⏫ 📅 2026-10-20 ⏰ 2026-10-19 18:00 🔁 co miesiąc #dom ^r1\n",
        &DialectConfig::default(),
        &TimeZone::UTC,
    );
    assert_eq!(note.blocks.len(), 1);
    let task = task_json(note.blocks[0].task.as_ref().expect("a task"));
    assert_eq!(
        keys(&task),
        names(&["due", "marker", "priority", "recurrence", "status", "text"])
    );
    assert_eq!(s(&task, "due"), "2026-10-20");
    assert_eq!(s(&task, "priority"), "high");
    assert_eq!(s(&task, "recurrence"), "every month");
    let block = block_json(&note.blocks[0]);
    assert_eq!(s(&block, "kind"), "listItem");
    assert_eq!(s(&block, "blockId"), "r1");
    assert_eq!(
        block.value("reminders").at(0).get("at").to_qstring(),
        "2026-10-19 18:00"
    );
    assert_eq!(block.value("tags").at(0).to_qstring(), "dom");
}

#[test]
fn query_shapes() {
    let mut index = VaultIndex::default();
    index.update(
        "Dom.md",
        "- [ ] Pomalować płot 📅 2026-10-20\n- notatka ⏰ 2026-10-15 09:00\n",
    );
    index.update("journals/2026-10-14.md", "- żółw w ogrodzie\n");
    let today = date(2026, 10, 14);
    let parsed = parse_query("type:tasks").expect("a query");
    let result = query_result_json(
        &index,
        &run_query(
            &parsed,
            &index,
            today,
            Weekday::Monday,
            &QueryOptions::default(),
        ),
    );
    assert_eq!(keys(&result), names(&["groups", "items", "total", "type"]));
    assert_eq!(result.value("total").to_int(), 1);
    let item = result
        .value("items")
        .at(0)
        .as_object()
        .expect("an item")
        .clone();
    assert_eq!(
        keys(&item),
        names(&[
            "depth", "folder", "line", "path", "raw", "task", "text", "title"
        ])
    );
    assert_eq!(s(&item, "text"), "Pomalować płot");
    // Reminders carry {at, alarm}; search hits name the journal day.
    let reminders = parse_query("type:reminders").expect("a query");
    let r = query_result_json(
        &index,
        &run_query(
            &reminders,
            &index,
            today,
            Weekday::Monday,
            &QueryOptions::default(),
        ),
    );
    assert_eq!(
        r.value("items")
            .at(0)
            .get("reminder")
            .get("at")
            .to_qstring(),
        "2026-10-15 09:00"
    );
    let hits = index.search("zolw", DEFAULT_SEARCH_LIMIT);
    assert_eq!(hits.len(), 1);
    let hit = search_hit_json(&hits[0], &DialectConfig::default());
    assert_eq!(s(&hit, "journal"), "2026-10-14");
    assert_eq!(
        keys(&hit),
        names(&[
            "excerpt", "folder", "journal", "line", "path", "score", "title"
        ])
    );
}

#[test]
fn config_and_notifications() {
    let config = vault_config_json(&VaultConfig::default());
    assert_eq!(
        keys(&config),
        names(&[
            "attachmentsFolder",
            "defaultReminderTime",
            "flashcards",
            "journalFileFormat",
            "journalMode",
            "journalTemplate",
            "journalsFolder",
            "monthlyFileFormat",
            "monthlyFolder",
            "monthlyTemplate",
            "newPagesFolder",
            "pageMode",
            "templatesFolder",
            "themePage",
            "weekStartsOn",
            "weeklyFileFormat",
            "weeklyFolder",
            "weeklyTemplate",
        ])
    );
    assert_eq!(s(&config, "weeklyFileFormat"), "yyyy-'W'ww");
    assert_eq!(s(&config, "defaultReminderTime"), "09:00");
    assert_eq!(s(&config, "themePage"), ""); // no theme page picked
    // The flashcards' settings, the notes' review algorithm with them (Settings → Flashcards).
    let mut eased = VaultConfig {
        flashcards: FlashcardsConfig {
            base_ease: 300,
            easy_bonus: 1.5,
            lapses_interval_change: 0.7,
            max_note_interval: 365,
            load_balance: false,
            ..FlashcardsConfig::default()
        },
        ..VaultConfig::default()
    };
    let json = vault_config_json(&eased);
    let fc = json
        .value("flashcards")
        .as_object()
        .expect("flashcards")
        .clone();
    assert_eq!(fc.value("baseEase").to_int(), 300);
    assert_eq!(fc.value("easyBonus").to_double(), 1.5);
    assert_eq!(fc.value("lapsesIntervalChange").to_double(), 0.7);
    assert_eq!(fc.value("maxNoteInterval").to_int(), 365);
    assert!(!fc.value("loadBalance").to_bool_or(true));
    let default_fc = config
        .value("flashcards")
        .as_object()
        .expect("flashcards")
        .clone();
    assert!(default_fc.value("loadBalance").to_bool_or(false));
    // The tags and folders to ignore as the settings' texts.
    eased.flashcards.folders_to_ignore = vec!["Archiwum".into(), "Kursy/2024".into()];
    let json = vault_config_json(&eased);
    assert_eq!(
        json.value("flashcards").get("foldersToIgnore").to_qstring(),
        "Archiwum, Kursy/2024"
    );
    assert_eq!(default_fc.value("tagsToIgnore").to_qstring(), "");
    // FSRS's own parameters as a text the settings give back ("" while they are the defaults).
    assert_eq!(default_fc.value("fsrsWeights").to_qstring(), "");
    eased.flashcards.fsrs_weights = vec![0.3, 1.25];
    let json = vault_config_json(&eased);
    assert_eq!(
        json.value("flashcards").get("fsrsWeights").to_qstring(),
        "0.3, 1.25"
    );
    let n = ScheduledNotification {
        id: "x".into(),
        native_id: 0,
        title: "Zadzwonić do Łukasza".into(),
        body: String::new(),
        at: brulion_reminders::local(date(2026, 10, 15).at(9, 0, 0, 0), &TimeZone::UTC)
            .expect("a zoned time"),
        alarm: false,
        ring_minutes: 0,
        path: "Dom.md".into(),
        line: 3,
        task_line: None,
        vault: String::new(),
    };
    let o = notification_json(&n);
    assert_eq!(s(&o, "at"), "2026-10-15 09:00"); // local wall clock, never UTC
    assert_eq!(o.value("line").to_int(), 3);
    let item = CalendarItem {
        date: date(2026, 10, 15),
        kind: CalendarKind::Due,
        ..CalendarItem::default()
    };
    assert_eq!(s(&calendar_item_json(&item), "time"), "");
    assert_eq!(s(&calendar_item_json(&item), "kind"), "due");
}

fn request(month: Option<jiff::civil::Date>) -> ViewRequest {
    let mut r = ViewRequest::new(date(2026, 10, 14).at(10, 0, 0, 0), TimeZone::UTC);
    r.month = month;
    r
}

/// A ```dataview CALENDAR block as a calendar view (runView "dataview"): the pages of the month's
/// grid on the days of their date, read-only.
#[test]
fn dataview_calendar_view() {
    // (name, source, month, rows "title@date")
    let rows: Vec<(&str, &str, Option<jiff::civil::Date>, Vec<&str>)> = vec![
        (
            "this month",
            "CALENDAR termin",
            None,
            vec!["Łąka@2026-10-20", "Żurawie@2026-11-01"],
        ),
        (
            "next month",
            "CALENDAR termin",
            Some(date(2026, 11, 15)),
            vec!["Żurawie@2026-11-01", "Grudzień@2026-12-05"],
        ),
        (
            "where",
            "CALENDAR termin WHERE status = \"pilne\"",
            None,
            vec!["Łąka@2026-10-20"],
        ),
        (
            "from",
            "CALENDAR termin FROM \"Projekty\"",
            Some(date(2026, 12, 1)),
            vec!["Grudzień@2026-12-05"],
        ),
    ];
    for (name, source, month, expected) in rows {
        let mut index = VaultIndex::default();
        index.update("Łąka.md", "---\ntermin: 2026-10-20\nstatus: pilne\n---\n");
        index.update("Żurawie.md", "termin:: 2026-11-01\n");
        index.update("Projekty/Grudzień.md", "termin:: 2026-12-05\n");
        index.update("Bez daty.md", "termin:: kiedyś\n");
        let view = run_view(&index, "dataview", source, &request(month), None);
        assert!(view.value("ok").to_bool(), "{name}: {}", s(&view, "error"));
        assert_eq!(s(&view, "kind"), "calendar", "{name}");
        assert_eq!(s(&view, "language"), "dataview", "{name}");
        let got: Vec<String> = view
            .value("rows")
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| {
                format!(
                    "{}@{}",
                    row.get("title").to_qstring(),
                    row.get("date").to_qstring()
                )
            })
            .collect();
        assert_eq!(got, expected, "{name}");
        assert!(!view.value("newRow").get("possible").to_bool(), "{name}");
        assert_eq!(s(&view, "groupKind"), "", "{name}"); // nothing to drag
    }
}

#[test]
fn dataview_view_errors() {
    let index = VaultIndex::default();
    let list = run_view(
        &index,
        "dataview",
        "LIST FROM #projekt",
        &request(None),
        None,
    );
    assert!(!list.value("ok").to_bool());
    assert!(s(&list, "error").contains("CALENDAR"));
    let bad = run_view(&index, "dataview", "CALENDAR", &request(None), None);
    assert!(!bad.value("ok").to_bool());
    assert!(s(&bad, "error").contains("needs the date"));
}

#[test]
fn dataview_inline_shape() {
    assert_eq!(s(&dataview_inline_json(None), "kind"), "");
    let v = InlineValue {
        kind: InlineKind::Value,
        markdown: "[[Łąka]]".into(),
        text: "Łąka".into(),
    };
    let json = dataview_inline_json(Some(&v));
    assert_eq!(s(&json, "kind"), "value");
    assert_eq!(s(&json, "markdown"), "[[Łąka]]");
    assert_eq!(s(&json, "text"), "Łąka");
    assert_eq!(keys(&json), names(&["kind", "markdown", "text"]));
    let e = InlineValue {
        kind: InlineKind::Error,
        markdown: String::new(),
        text: "Błąd".into(),
    };
    assert_eq!(s(&dataview_inline_json(Some(&e)), "kind"), "error");
}
