//! `tst_planning_tasks` and `tst_planning_macros`: TaskListModel — sections for a fixed "today"
//! (Monday and Sunday week starts, Sunday as today), rolled-over scheduled tasks, reminder-only
//! tasks, filters (tag incl. sub-tags and page tags, page, folder, priority, status,
//! diacritic-insensitive text), the equivalent query text (and that the query engine agrees),
//! sorting, collapsed sections, `apply_query()`, escaping of the rendered text, choices for the
//! filter menus, macros of extensions, and incremental row updates — the list kept across random
//! edits equals a list built afresh, and a view that reads only the rows the model signals shows
//! the same; edits of notes without tasks compute nothing; an inactive (hidden) list only goes
//! stale. (`QAbstractItemModelTester`'s checks are the mirror's: every event leaves the row count
//! the model reports.)

mod common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use brulion_app_planning::events::ModelEvent;
use brulion_app_planning::fake_host::FakePlanningHost;
use brulion_app_planning::tasks::{
    SECTION_KEYS, TaskListEvent, TaskListModel, TaskListRow, TaskRole, section_label,
};
use brulion_app_planning::util::compare_names;
use brulion_index::QueryCache;
use brulion_markdown::{MacroPiece, MacroPieceKind, MacroView, MacroViewState, Task};
use common::{Mirror, Rng, host};
use jiff::civil::{Weekday, date};

type Host = Rc<FakePlanningHost>;

const VAULT: [(&str, &str); 3] = [
    (
        "journals/2026-10-15.md",
        "- [ ] Zaległe zadanie 📅 2026-10-14\n\
         - [ ] Na dziś 📅 2026-10-15 #praca\n\
         - [ ] Zaplanowane przedwczoraj ⏳ 2026-10-13\n\
         - [ ] Zadzwonić do Ani ⏰ 2026-10-16 09:00 #praca/telefony\n\
         - [ ] Bez daty #dom\n",
    ),
    (
        "Projekty/Dom/Remont.md",
        "---\ntags: remont\n---\n\
         - [ ] Zamówić farbę ⏫ 📅 2026-10-16\n\
         - [/] Zerwać panele 📅 2026-10-18\n\
         - [ ] Odebrać listwy 📅 2026-10-19 ➕ 2026-10-01\n\
         - [ ] Zapłacić ratę 🔁 every month on the 10th 📅 2026-11-10 ➕ 2026-10-02\n\
         - [ ] Kupić żółwia 🔽 🛫 2026-10-20\n\
         - [x] Wnieść meble ✅ 2026-10-13\n\
         - [-] Wynająć kontener ❌ 2026-10-14\n\
         - [x] Stary wpis ✅ 2026-09-01\n",
    ),
    (
        "Książki.md",
        "- [ ] Przeczytać „Lalkę” 🔺 #[[do przeczytania]]\n- [>] Odłożone na potem\n",
    ),
];

const RANDOM_TASK_LINES: [&str; 13] = [
    "- [ ] Zaległe 📅 2026-10-12 #praca",
    "- [ ] Na dziś ⏫ 📅 2026-10-15",
    "- [/] W toku 🔼 ⏳ 2026-10-13",
    "- [ ] Jutro ⏰ 2026-10-16 09:00 #praca/telefony",
    "- [ ] Bez daty #dom",
    "- [ ] W tym tygodniu 🔽 📅 2026-10-17 ➕ 2026-10-01",
    "- [ ] Później 🛫 2026-11-20 ➕ 2026-10-05",
    "- [x] Zrobione ✅ 2026-10-13",
    "- [-] Anulowane ❌ 2026-10-14",
    "- [ ] Link do [[Ż]] i ((b1)) 📅 2026-10-15",
    "- blok o żółwiu ^b1",
    "- [>] Odłożone",
    "  - [ ] Podzadanie 📅 2026-10-16",
];

fn vault_host() -> Host {
    host(&VAULT)
}

/// A model of `today` (the C++'s `setToday` before `setVaultIndex`).
fn model(h: &Host) -> TaskListModel {
    let mut m = TaskListModel::new(h.clone());
    m.set_today("2026-10-15");
    m
}

fn strs(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn rows(m: &TaskListModel) -> Vec<TaskListRow> {
    (0..m.row_count()).filter_map(|r| m.row(r)).collect()
}

fn tasks_only(m: &TaskListModel) -> Vec<TaskListRow> {
    rows(m)
        .into_iter()
        .filter(|r| r.row_type == "task")
        .collect()
}

fn texts(m: &TaskListModel) -> Vec<String> {
    tasks_only(m).into_iter().map(|r| r.text).collect()
}

fn keys(m: &TaskListModel) -> Vec<String> {
    rows(m).into_iter().map(|r| r.key).collect()
}

fn section_keys(m: &TaskListModel) -> Vec<String> {
    m.sections().iter().map(|s| s.key.to_owned()).collect()
}

fn section_count(m: &TaskListModel, key: &str) -> usize {
    m.sections()
        .iter()
        .find(|s| s.key == key)
        .map_or(0, |s| s.count)
}

fn texts_in(m: &TaskListModel, section: &str) -> Vec<String> {
    tasks_only(m)
        .into_iter()
        .filter(|r| r.section == section)
        .map(|r| r.text)
        .collect()
}

fn get(m: &TaskListModel, key: &str) -> TaskListRow {
    m.row(m.row_of_key(key).unwrap_or_else(|| panic!("no row {key}")))
        .expect("a row")
}

/// Every row of the model with what it shows (keys, sections, dates, titles, counts).
fn rows_of(m: &TaskListModel) -> Vec<String> {
    let mut out = vec![format!(
        "total {} open {} overdue {} today {} vault {}",
        m.total_count(),
        m.open_count(),
        m.overdue_count(),
        m.today_count(),
        m.vault_task_count()
    )];
    for r in rows(m) {
        out.push(
            [
                r.row_type,
                r.key,
                r.section,
                r.section_count.to_string(),
                r.text,
                r.status,
                r.page_title,
                r.due,
                r.scheduled,
                r.reminder_spec,
                r.priority.to_string(),
                r.html,
            ]
            .join("|"),
        );
    }
    out
}

/// One row as a view shows it (every role a delegate reads).
fn row_text(m: &TaskListModel, r: usize) -> String {
    let r = m.row(r).expect("a row");
    [
        r.row_type,
        r.key,
        r.section,
        r.section_count.to_string(),
        r.collapsed.to_string(),
        r.text,
        r.status,
        r.page_title,
        r.due,
        r.scheduled,
        r.reminder_spec,
        r.priority.to_string(),
        r.depth.to_string(),
        r.subtask_count.to_string(),
        r.folded.to_string(),
        r.blocked.to_string(),
        r.progress,
        r.html,
    ]
    .join("|")
}

/// Applies one change to the index now (`changed()` at once: the models' delay 0 rebuilds them).
fn edit(
    h: &FakePlanningHost,
    m: &mut TaskListModel,
    f: impl FnOnce(&mut brulion_index::VaultIndex),
) {
    if h.edit(f) {
        m.index_changed();
    }
}

fn content_of(h: &FakePlanningHost, path: &str) -> String {
    h.read(|i| i.content(path).map(|c| c.to_string()))
        .flatten()
        .unwrap_or_default()
}

fn model_events(events: &[TaskListEvent]) -> Vec<ModelEvent<TaskRole>> {
    events
        .iter()
        .filter_map(|e| match e {
            TaskListEvent::Model(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn count_events(events: &[TaskListEvent], pred: impl Fn(&ModelEvent<TaskRole>) -> bool) -> usize {
    model_events(events).iter().filter(|e| pred(e)).count()
}

fn resets(events: &[TaskListEvent]) -> usize {
    count_events(events, |e| matches!(e, ModelEvent::Reset))
}

fn counts(events: &[TaskListEvent]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, TaskListEvent::CountsChanged))
        .count()
}

/// The path of every row `Changed` events name.
fn signalled_paths(m: &TaskListModel, events: &[TaskListEvent]) -> Vec<String> {
    let mut out = Vec::new();
    for e in model_events(events) {
        if let ModelEvent::Changed { first, last, .. } = e {
            for r in first..=last {
                out.push(m.row(r).expect("a row").path);
            }
        }
    }
    out
}

fn first_task(line: &str) -> Task {
    let note = format!("{line}\n");
    let h = host(&[("a.md", note.as_str())]);
    let task = h
        .read(|i| i.tasks().first().map(|r| (*r.task).clone()))
        .flatten();
    task.expect("a task")
}

#[test]
fn section_of() {
    // (name, line, today, week start, section) — Thursday 15 October 2026, Monday start: the week
    // ends on Sunday the 18th.
    let rows: [(&str, &str, &str, i32, &str); 18] = [
        (
            "overdue",
            "- [ ] x 📅 2026-10-14",
            "2026-10-15",
            1,
            "overdue",
        ),
        ("today", "- [ ] x 📅 2026-10-15", "2026-10-15", 1, "today"),
        (
            "scheduled past rolls over",
            "- [ ] x ⏳ 2026-10-01",
            "2026-10-15",
            1,
            "today",
        ),
        (
            "scheduled before due",
            "- [ ] x ⏳ 2026-10-15 📅 2026-10-30",
            "2026-10-15",
            1,
            "today",
        ),
        (
            "tomorrow",
            "- [ ] x 📅 2026-10-16",
            "2026-10-15",
            1,
            "tomorrow",
        ),
        (
            "this week",
            "- [ ] x 📅 2026-10-18",
            "2026-10-15",
            1,
            "thisWeek",
        ),
        ("later", "- [ ] x 📅 2026-10-19", "2026-10-15", 1, "later"),
        ("no date", "- [ ] x", "2026-10-15", 1, "noDate"),
        (
            "start in future",
            "- [ ] x 🛫 2026-10-17",
            "2026-10-15",
            1,
            "thisWeek",
        ),
        (
            "start in past",
            "- [ ] x 🛫 2026-10-01",
            "2026-10-15",
            1,
            "noDate",
        ),
        ("done", "- [x] x 📅 2026-10-01", "2026-10-15", 1, "done"),
        ("cancelled", "- [-] x", "2026-10-15", 1, "done"),
        (
            "deferred overdue",
            "- [>] x 📅 2026-10-01",
            "2026-10-15",
            1,
            "overdue",
        ),
        // Sunday start: the week of the 15th ends on Saturday the 17th.
        (
            "sunday start: sunday is later",
            "- [ ] x 📅 2026-10-18",
            "2026-10-15",
            7,
            "later",
        ),
        (
            "sunday start: saturday",
            "- [ ] x 📅 2026-10-17",
            "2026-10-15",
            7,
            "thisWeek",
        ),
        // Today is Sunday (Monday start): tomorrow is next week, "this week" is empty.
        (
            "sunday today: tomorrow",
            "- [ ] x 📅 2026-10-19",
            "2026-10-18",
            1,
            "tomorrow",
        ),
        (
            "sunday today: later",
            "- [ ] x 📅 2026-10-20",
            "2026-10-18",
            1,
            "later",
        ),
        // Year boundary.
        (
            "new year",
            "- [ ] x 📅 2027-01-01",
            "2026-12-31",
            1,
            "tomorrow",
        ),
    ];
    for (name, line, today, week_start, section) in rows {
        let task = first_task(line);
        let ws = brulion_dates::weekday_of(week_start).unwrap();
        assert_eq!(
            TaskListModel::section_of(
                &task,
                brulion_dates::parse_iso_date(today).unwrap(),
                ws,
                None
            ),
            section,
            "{name}"
        );
    }
}

#[test]
fn sections_of_a_vault() {
    let h = vault_host();
    let mut m = model(&h);
    m.set_week_start(1);
    assert_eq!(
        section_keys(&m),
        strs(&[
            "overdue", "today", "tomorrow", "thisWeek", "later", "noDate", "done"
        ])
    );
    assert_eq!(m.total_count(), 15);
    assert_eq!(m.vault_task_count(), 15);
    assert_eq!(m.open_count(), 12);
    assert_eq!(m.overdue_count(), 1);
    assert_eq!(m.today_count(), 2);
    assert_eq!(texts_in(&m, "overdue"), strs(&["Zaległe zadanie"]));
    // Today: due today, then the rolled-over scheduled task (earlier date first).
    assert_eq!(
        texts_in(&m, "today"),
        strs(&["Zaplanowane przedwczoraj", "Na dziś #praca"])
    );
    // Tomorrow: the reminder-only task (09:00) and the due one; the all-day date sorts first.
    assert_eq!(
        texts_in(&m, "tomorrow"),
        strs(&["Zamówić farbę", "Zadzwonić do Ani #praca/telefony"])
    );
    assert_eq!(texts_in(&m, "thisWeek"), strs(&["Zerwać panele"]));
    assert_eq!(
        texts_in(&m, "later"),
        strs(&["Odebrać listwy", "Kupić żółwia", "Zapłacić ratę"])
    );
    assert_eq!(
        texts_in(&m, "noDate"),
        strs(&[
            "Przeczytać „Lalkę” #do przeczytania",
            "Bez daty #dom",
            "Odłożone na potem"
        ])
    );
    // Done is collapsed: its header is there, its tasks are not.
    assert_eq!(section_count(&m, "done"), 3);
    assert!(texts_in(&m, "done").is_empty());
    let last = m.row(m.row_count() - 1).unwrap();
    assert_eq!(last.row_type, "header");
    assert_eq!(last.section, "done");
    assert!(last.collapsed);
    assert_eq!(last.section_count, 3);

    // Expanded: most recently finished first.
    m.toggle_section("done");
    assert_eq!(
        texts_in(&m, "done"),
        strs(&["Wynająć kontener", "Wnieść meble", "Stary wpis"])
    );
    assert!(!m.collapsed_sections().contains(&"done".to_owned()));
    m.toggle_section("done");
    assert!(texts_in(&m, "done").is_empty());

    // The days a header's section covers (the new look's meta): Today's, Tomorrow's, This week's
    // from the day after tomorrow to Sunday; none for the others, nor for a task row.
    let range = |m: &TaskListModel, section: &str| {
        rows(m)
            .into_iter()
            .find(|r| r.row_type == "header" && r.section == section)
            .map_or("(no header)".to_owned(), |r| r.section_range)
    };
    m.set_locale("pl");
    assert_eq!(range(&m, "today"), "czw 15 paź");
    assert_eq!(range(&m, "tomorrow"), "pt 16 paź");
    assert_eq!(range(&m, "thisWeek"), "sob 17 paź – nd 18 paź");
    for none in ["overdue", "later", "noDate", "done"] {
        assert_eq!(range(&m, none), "", "{none}");
    }
    assert_eq!(m.row(1).unwrap().section_range, "");
    assert_eq!(TaskRole::SectionRange.name(), "sectionRange");
    // On Friday this week has one day left: Sunday.
    m.set_today("2026-10-16");
    assert_eq!(range(&m, "thisWeek"), "nd 18 paź");
    m.set_locale("en");
    assert_eq!(range(&m, "today"), "Fri, Oct 16");
}

#[test]
fn section_labels_are_english_without_a_translator() {
    assert_eq!(
        SECTION_KEYS.map(section_label),
        [
            "Overdue",
            "Today",
            "Tomorrow",
            "This week",
            "Later",
            "No date",
            "Done"
        ]
        .map(String::from)
    );
    assert_eq!(section_label("other"), "other");
}

#[test]
fn task_roles() {
    let h = vault_host();
    let mut m = model(&h);
    let row = m.row_of_key("Projekty/Dom/Remont.md:3").unwrap();
    let t = m.row(row).unwrap();
    assert_eq!(t.text, "Zamówić farbę");
    assert_eq!(t.status, "todo");
    assert_eq!(t.page_title, "Remont");
    assert_eq!(t.folder, "Projekty/Dom");
    assert_eq!(t.due, "2026-10-16");
    assert_eq!(t.due_label, "jutro");
    assert_eq!(t.priority, 4);
    assert_eq!(t.priority_name, "high");
    assert!(!t.is_journal);

    let rec = get(&m, "Projekty/Dom/Remont.md:6");
    assert_eq!(rec.recurrence, "every month on the 10th");
    assert_eq!(rec.recurrence_label, "co miesiąc 10.");
    assert_eq!(rec.created, "2026-10-02");

    let call = get(&m, "journals/2026-10-15.md:3");
    assert_eq!(call.reminder_label, "jutro 09:00");
    assert_eq!(call.reminder_spec, "2026-10-16 09:00"); // what its menu names
    assert!(call.is_journal);
    assert!(call.tags.contains(&"praca/telefony".to_owned()));

    let overdue = get(&m, "journals/2026-10-15.md:0");
    assert!(overdue.overdue);
    assert_eq!(overdue.due_label, "wczoraj");

    // English labels.
    m.set_locale("en");
    assert_eq!(m.row(row).unwrap().due_label, "tomorrow");
    assert_eq!(
        get(&m, "Projekty/Dom/Remont.md:6").recurrence_label,
        "every month on the 10th"
    );
}

// A task's text shows what it links to: a linked page's icon and the text of a [[Page#^id]] block
// follow that page, although the page itself has no tasks.
#[test]
fn task_text_follows_linked_pages() {
    let h = host(&[
        (
            "a.md",
            "- [ ] zadzwonić w sprawie [[Projekt]] — [[Projekt#^abc]]\n",
        ),
        ("Projekt.md", "- cel główny ^abc\n"),
    ]);
    let mut m = TaskListModel::new(h.clone());
    m.set_refresh_delay(0);
    m.vault_index_changed();
    let html = |m: &TaskListModel| get(m, "a.md:0").html;
    assert!(html(&m).contains("cel główny"), "{}", html(&m));
    let before = html(&m);
    edit(&h, &mut m, |i| {
        i.update("Projekt.md", "---\nicon: 🚀\n---\n- cel poprawiony ^abc\n");
    });
    assert!(html(&m).contains("cel poprawiony"), "{}", html(&m));
    assert_ne!(html(&m), before);
}

#[test]
fn html_is_escaped() {
    let h = host(&[("a.md", "- [ ] <b>bold?</b> & [[Strona|link]] #tag\n")]);
    let mut m = TaskListModel::new(h.clone());
    m.vault_index_changed();
    let html = get(&m, "a.md:0").html;
    assert!(html.contains("&lt;b&gt;"), "{html}");
    assert!(!html.contains("<b>bold"));
    assert!(html.contains("&amp;"));
    assert!(html.contains("href=\"page:"));
    assert!(html.contains("href=\"tag:"));
    // A palette change re-renders.
    m.set_palette(HashMap::from([
        ("link".to_owned(), "#ff0000".to_owned()),
        ("unresolved".to_owned(), "#ff0000".to_owned()),
    ]));
    assert!(get(&m, "a.md:0").html.contains("#ff0000"));
}

#[test]
fn filters() {
    // (name, filter, value, count, query)
    let rows: [(&str, &str, &str, usize, &str); 15] = [
        ("tag", "tag", "praca", 2, "type:tasks tag:praca sort:due"),
        (
            "tag with #, upper case",
            "tag",
            "#Praca",
            2,
            "type:tasks tag:praca sort:due",
        ),
        (
            "sub-tag",
            "tag",
            "praca/telefony",
            1,
            "type:tasks tag:praca/telefony sort:due",
        ),
        (
            "page tag",
            "tag",
            "remont",
            8,
            "type:tasks tag:remont sort:due",
        ),
        (
            "tag with space",
            "tag",
            "do przeczytania",
            1,
            "type:tasks tag:\"do przeczytania\" sort:due",
        ),
        (
            "folder",
            "folder",
            "Projekty/",
            8,
            "type:tasks path:Projekty/ sort:due",
        ),
        (
            "page",
            "page",
            "Książki.md",
            2,
            "type:tasks page:Książki sort:due",
        ),
        (
            "priority",
            "priority",
            "highest",
            1,
            "type:tasks priority:highest sort:due",
        ),
        (
            "no priority",
            "priority",
            "none",
            12,
            "type:tasks priority:none sort:due",
        ),
        (
            "open",
            "status",
            "open",
            11,
            "type:tasks status:open sort:due",
        ),
        (
            "done",
            "status",
            "done",
            2,
            "type:tasks status:done sort:due",
        ),
        (
            "deferred",
            "status",
            "deferred",
            1,
            "type:tasks status:deferred sort:due",
        ),
        (
            "text without diacritics",
            "text",
            "zolwia",
            1,
            "type:tasks zolwia sort:due",
        ),
        (
            "two words",
            "text",
            "zamówić FARBĘ",
            1,
            "type:tasks zamówić FARBĘ sort:due",
        ),
        (
            "syntax-looking word",
            "text",
            "tag:x",
            0,
            "type:tasks \"tag:x\" sort:due",
        ),
    ];
    for (name, filter, value, count, query) in rows {
        let h = vault_host();
        let mut m = model(&h);
        m.take_events();
        match filter {
            "tag" => m.set_tag_filter(value),
            "folder" => m.set_folder_filter(value),
            "page" => m.set_page_filter(value),
            "priority" => m.set_priority_filter(value),
            "status" => m.set_status_filter(value),
            _ => m.set_text_filter(value),
        }
        let events = m.take_events();
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, TaskListEvent::FiltersChanged))
                .count(),
            1,
            "{name}"
        );
        assert!(m.filtered(), "{name}");
        assert_eq!(m.total_count(), count, "{name}");
        assert_eq!(m.vault_task_count(), 15, "{name}");
        assert_eq!(m.query_text(), query, "{name}");
        // The query engine agrees with the list ("Show as query" shows the truth).
        let parsed = brulion_index::query::parse_query(&m.query_text()).expect("a query");
        let result = h
            .read(|i| {
                brulion_index::run_query(
                    &parsed,
                    i,
                    date(2026, 10, 15),
                    Weekday::Monday,
                    &Default::default(),
                )
            })
            .unwrap();
        assert_eq!(result.total, count, "{name}");

        m.clear_filters();
        assert!(!m.filtered(), "{name}");
        assert_eq!(m.total_count(), 15, "{name}");
        assert_eq!(m.query_text(), "type:tasks sort:due", "{name}");
    }
}

#[test]
fn sorting() {
    let h = host(&[
        (
            "b.md",
            "- [ ] Niski 🔽 📅 2026-10-20 ➕ 2026-10-03\n- [ ] Wysoki ⏫ 📅 2026-10-21 ➕ 2026-10-01\n",
        ),
        (
            "a.md",
            "- [ ] Średni 🔼 📅 2026-10-22 ➕ 2026-10-02\n- [ ] Brak 📅 2026-10-20\n",
        ),
    ]);
    let mut m = model(&h);
    // Default (due): by date, then priority, then page.
    assert_eq!(texts(&m), strs(&["Brak", "Niski", "Wysoki", "Średni"]));
    m.set_sort_key("priority");
    assert_eq!(texts(&m), strs(&["Wysoki", "Średni", "Brak", "Niski"]));
    assert_eq!(m.query_text(), "type:tasks sort:priority");
    m.set_sort_key("page");
    assert_eq!(texts(&m), strs(&["Średni", "Brak", "Niski", "Wysoki"]));
    m.set_sort_key("created");
    assert_eq!(texts(&m), strs(&["Niski", "Średni", "Wysoki", "Brak"]));
    assert_eq!(m.query_text(), "type:tasks sort:-created");
    m.set_sort_key("bogus");
    assert_eq!(m.sort_key(), "due");
}

#[test]
fn page_titles_sort_like_compare_names() {
    // Tasks that tie on date and priority are ordered by page title (Polish collation: case- and
    // diacritic-aware, numbers by value), then path and line — in the due and the page sort alike.
    let titles = [
        "Żaba",
        "zebra",
        "Ćma",
        "cma",
        "Strona 2",
        "Strona 10",
        "strona 2b",
        "Ąb",
        "ab",
        "Ab",
        "Łódź",
        "lody",
        "Ośrodek",
        "osa",
        "Ń",
        "ń2",
        "20 lat",
        "3 dni",
        "Źródło",
        "zrodlo",
        "Ślimak",
        "slimak",
        "ęa",
        "Ea",
    ];
    let files: Vec<(String, String)> = titles
        .iter()
        .enumerate()
        .map(|(k, title)| {
            (
                format!("Folder {}/{title}.md", k % 3),
                "- [ ] Pierwsze 📅 2026-10-20\n- [ ] Drugie 📅 2026-10-20\n- [x] Zrobione ✅ 2026-10-10\n"
                    .to_owned(),
            )
        })
        .collect();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let h = host(&refs);
    for sort in ["due", "page", "priority"] {
        let mut m = TaskListModel::new(h.clone());
        m.set_today("2026-10-15");
        m.set_sort_key(sort);
        m.set_collapsed_sections(&[]);
        assert_eq!(m.total_count(), 3 * titles.len());
        let all = rows(&m);
        for pair in all.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if a.row_type != "task" || b.row_type != "task" || a.section != b.section {
                continue;
            }
            let ordered = compare_names(&a.page_title, &b.page_title)
                .then(brulion_util::strings::utf16_cmp(&a.path, &b.path))
                .then(a.line.cmp(&b.line))
                .is_le();
            assert!(
                ordered,
                "{sort}: {} ({}) before {} ({})",
                a.page_title, a.path, b.page_title, b.path
            );
        }
    }
}

#[test]
fn name_sort_keys_order_like_compare_names() {
    let names = [
        "Żaba",
        "zebra",
        "Ćma",
        "cma",
        "Strona 2",
        "Strona 10",
        "strona 02",
        "Ąb",
        "ab",
        "Ab",
        "AB",
        "Łódź",
        "lodz",
        "Ń",
        "n",
        "",
        " ",
        "20 lat",
        "3 dni",
        "a1b",
        "a01b",
        "é",
        "e\u{301}",
        "Ölüdeniz",
        "ß",
        "ss",
        "日本",
        "🙂",
    ];
    for a in names {
        for b in names {
            let by_key = brulion_text::compare_name_keys(
                &brulion_text::name_sort_key(a),
                a,
                &brulion_text::name_sort_key(b),
                b,
            );
            assert_eq!(by_key, compare_names(a, b), "{a} / {b}");
        }
    }
}

#[test]
fn task_keys() {
    // "path:line" as `format!("{path}:{line}")` builds it — also for paths with '%'.
    let h = host(&[
        ("Zwykła strona.md", "- [ ] A\n"),
        ("100% gotowe.md", "Wstęp\n\n- [ ] B\n"),
        ("a%1b%2.md", "- [ ] C\n- [ ] D\n"),
    ]);
    let m = model(&h);
    assert_eq!(m.total_count(), 4);
    for (r, row) in rows(&m).iter().enumerate() {
        if row.row_type != "task" {
            continue;
        }
        assert_eq!(row.key, format!("{}:{}", row.path, row.line));
        assert_eq!(m.row_of_key(&row.key), Some(r));
    }
    assert!(m.row_of_key("Zwykła strona.md:0").is_some());
}

#[test]
fn created_from_qml_rebuilds_once() {
    // QML sets vaultIndex, today, weekStart, locale and palette one after another while it
    // creates the model: one rebuild when the component is complete, the same rows as a model
    // given the same properties directly.
    let h = vault_host();
    let mut direct = TaskListModel::new(h.clone());
    direct.set_today("2026-10-15");
    direct.set_week_start(7);

    let mut m = TaskListModel::new(h.clone());
    m.class_begin();
    m.vault_index_changed();
    m.set_today("2026-10-15");
    m.set_week_start(7);
    m.set_locale("pl");
    m.set_palette(HashMap::from([("link".to_owned(), "#123456".to_owned())]));
    let during = m.take_events();
    assert_eq!(counts(&during), 0);
    assert_eq!(m.row_count(), 0);
    m.component_complete();
    assert_eq!(counts(&m.take_events()), 1);
    assert_eq!(keys(&m), keys(&direct));
    assert_eq!(section_keys(&m), section_keys(&direct));
    // Afterwards every change rebuilds at once.
    m.set_tag_filter("praca");
    assert_eq!(counts(&m.take_events()), 1);
    direct.set_tag_filter("praca");
    assert_eq!(keys(&m), keys(&direct));

    // Nothing set while it was created: nothing to build.
    let mut empty = TaskListModel::new(h.clone());
    empty.class_begin();
    empty.component_complete();
    assert_eq!(counts(&empty.take_events()), 0);
    assert_eq!(empty.row_count(), 0);
}

#[test]
fn apply_query() {
    let h = vault_host();
    let mut m = model(&h);
    assert!(m.apply_query("type:tasks tag:praca status:open sort:priority"));
    assert_eq!(m.tag_filter(), "praca");
    assert_eq!(m.status_filter(), "open");
    assert_eq!(m.sort_key(), "priority");
    assert_eq!(m.total_count(), 2);
    // Polish spellings and a page by its title.
    assert!(m.apply_query("strona:Książki status:odłożone"));
    assert_eq!(m.page_filter(), "Książki.md");
    assert_eq!(m.tag_filter(), "");
    assert_eq!(m.total_count(), 1);
    assert!(m.apply_query("path:Projekty/Dom/ priority:high farbę"));
    assert_eq!(m.folder_filter(), "Projekty/Dom");
    assert_eq!(m.priority_filter(), "high");
    assert_eq!(m.text_filter(), "farbę");
    assert_eq!(m.total_count(), 1);
    // Broken queries change nothing.
    assert!(!m.apply_query("due:<=jutrzejszy"));
    assert_eq!(m.total_count(), 1);
    // The same filters again (a view applies its route twice): nothing to rebuild.
    m.take_events();
    assert!(m.apply_query("path:Projekty/Dom/ priority:high farbę"));
    let again = m.take_events();
    assert_eq!(counts(&again), 0);
    assert!(
        !again
            .iter()
            .any(|e| matches!(e, TaskListEvent::FiltersChanged))
    );
    assert_eq!(m.total_count(), 1);
    assert!(m.apply_query("path:Projekty/Dom/ priority:high farbę sort:page")); // the sort differs
    assert_eq!(counts(&m.take_events()), 1);
    assert_eq!(m.sort_key(), "page");
}

#[test]
fn choices() {
    let h = vault_host();
    let mut m = TaskListModel::new(h.clone());
    m.vault_index_changed();
    let tags = m.tag_choices(50);
    assert!(!tags.is_empty());
    let values: Vec<&str> = tags.iter().map(|t| t.value.as_str()).collect();
    assert!(values.contains(&"praca"));
    assert!(values.contains(&"do przeczytania"));
    assert!(tags[0].label.starts_with('#'));

    let folders = m.folder_choices(50);
    assert_eq!(folders.len(), 3); // journals, Projekty, Projekty/Dom
    assert_eq!(folders[0].value, "journals");
    assert_eq!(folders[1].value, "Projekty");
    assert_eq!(folders[1].count, 8);

    let pages = m.page_choices(50);
    assert_eq!(pages[0].label, "Remont");
    assert_eq!(pages[0].count, 8);

    // TasksFilterBar's palette rows: the same choices, all of them.
    let tag_rows = m.palette_choices("tag");
    assert_eq!(tag_rows.len(), m.tag_choices(0).len());
    assert_eq!(tag_rows[0].title, tags[0].label);
    assert_eq!(tag_rows[0].value, tags[0].value);
    assert_eq!(tag_rows[0].icon, "hash");
    assert_eq!(tag_rows[0].subtitle, format!("{} tasks", tags[0].count));
    let folder_row = &m.palette_choices("folder")[1];
    assert_eq!(folder_row.value, "Projekty");
    assert_eq!(folder_row.icon, "folder");
    assert_eq!(folder_row.subtitle, "8 tasks");
    let page_row = &m.palette_choices("page")[0];
    assert_eq!(page_row.title, "Remont");
    assert_eq!(page_row.icon, "file-text");
    assert_eq!(page_row.subtitle, "Projekty/Dom · 8 tasks");
    assert!(m.palette_choices("nie-ma").is_empty());
}

#[test]
fn incremental_updates() {
    let h = vault_host();
    let mut m = model(&h);
    m.set_refresh_delay(0);
    m.toggle_section("done");
    m.take_events();
    // Tick off "Zamówić farbę": it moves from "tomorrow" to "done".
    let content = content_of(&h, "Projekty/Dom/Remont.md").replace(
        "- [ ] Zamówić farbę ⏫ 📅 2026-10-16",
        "- [x] Zamówić farbę ⏫ 📅 2026-10-16 ✅ 2026-10-15",
    );
    edit(&h, &mut m, |i| i.update("Projekty/Dom/Remont.md", &content));
    assert_eq!(texts_in(&m, "done")[0], "Zamówić farbę");
    let events = m.take_events();
    assert_eq!(resets(&events), 0);
    assert!(count_events(&events, |e| matches!(e, ModelEvent::Moved { .. })) >= 1);
    assert_eq!(
        texts_in(&m, "tomorrow"),
        strs(&["Zadzwonić do Ani #praca/telefony"])
    );

    // A task disappears and a new section appears.
    edit(&h, &mut m, |i| {
        i.update("Nowy.md", "- [ ] Nowe zadanie 📅 2026-10-14\n")
    });
    assert_eq!(m.overdue_count(), 2);
    assert_eq!(resets(&m.take_events()), 0);
    edit(&h, &mut m, |i| i.remove("journals/2026-10-15.md"));
    assert_eq!(m.overdue_count(), 1);
    assert_eq!(texts_in(&m, "overdue"), strs(&["Nowe zadanie"]));
    assert_eq!(resets(&m.take_events()), 0);
}

// Dependencies, subtasks and time (docs/SYNTAX.md §5): the roles, unblocking when the task waited
// for in another note is done (incremental), the time summary.
#[test]
fn dependencies_and_time() {
    let h = host(&[
        (
            "Budowa.md",
            "- [ ] Wylać fundament 🆔 fund\n\
             - [ ] Postawić ściany ⛔ fund\n\
             \x20 - [x] Kupić cegły\n\
             \x20 - [ ] Zamówić dźwig\n\
             \x20 - [-] Anulowane\n\
             - [ ] Dach ⛔ brak\n\
             - [/] Pisanie #praca\n\
             \x20 :LOGBOOK:\n\
             \x20 CLOCK: [2026-10-14 Wed 09:00:00]--[2026-10-14 Wed 10:05:00] =>  01:05:00\n\
             \x20 CLOCK: [2026-10-15 Thu 08:00:00]\n\
             \x20 :END:\n",
        ),
        ("Inna.md", "- [ ] Zamówić żwir ⛔ fund\n"),
    ]);
    let mut m = model(&h);
    m.set_refresh_delay(0);
    let walls = get(&m, "Budowa.md:1");
    assert!(walls.blocked);
    assert_eq!(walls.blocked_by, "Wylać fundament");
    assert_eq!(walls.blocked_by_id, "fund");
    assert_eq!(walls.progress, "1/2");
    assert!(!walls.progress_complete);
    let base = get(&m, "Budowa.md:0");
    assert!(!base.blocked);
    assert_eq!(base.blocking_count, 2);
    assert_eq!(get(&m, "Budowa.md:5").dependency_problem, "missing");
    let writing = get(&m, "Budowa.md:6");
    assert_eq!(writing.time_label, "1 h 05 min + od 08:00");
    assert!(writing.clock_running);
    assert!(get(&m, "Inna.md:0").blocked);

    // Done in its own note: the task in another note is not blocked any more.
    let content = content_of(&h, "Budowa.md").replace("- [ ] Wylać", "- [x] Wylać");
    edit(&h, &mut m, |i| i.update("Budowa.md", &content));
    assert!(!get(&m, "Inna.md:0").blocked);

    // Time per tag today (the running clock up to the end of a fixed today).
    let tags = m.time_summary("tag", "today");
    assert_eq!(tags.rows.len(), 1);
    assert_eq!(tags.rows[0].label, "praca");
    assert_eq!(tags.rows[0].seconds, 16 * 3600 - 1);
    let week = m.time_summary("day", "week");
    assert_eq!(week.rows.len(), 2);
    assert_eq!(week.rows[0].duration, "1 h 05 min");
    assert_eq!(m.time_summary("task", "all").tasks, 1);
}

// Subtasks follow the task they belong to (indented, in the note's order, in its section) —
// unless more urgent than that section; filters apply to them; a flat list without nesting.
#[test]
fn subtasks_under_their_task() {
    let h = host(&[(
        "Projekt.md",
        "- [ ] Przeprowadzka 📅 2026-10-19\n\
         \x20 - [x] Spakować książki ✅ 2026-10-14\n\
         \x20 - notatka bez zadania\n\
         \x20   - [ ] Zamówić kartony\n\
         \x20     - [ ] Policzyć pudła 🔽\n\
         \x20 - [ ] Wypowiedzieć umowę 📅 2026-10-14\n\
         - [x] Stary projekt ✅ 2026-10-01\n\
         \x20 - [ ] Otwarty krok\n\
         \x20 - [x] Zamknięty krok ✅ 2026-10-01\n",
    )]);
    let mut m = TaskListModel::new(h.clone());
    m.set_refresh_delay(0);
    m.set_today("2026-10-15");
    m.set_week_start(1);
    m.set_collapsed_sections(&[]);
    let outline = |m: &TaskListModel| -> Vec<String> {
        rows(m)
            .into_iter()
            .map(|r| {
                if r.row_type == "header" {
                    format!("# {} {}", r.section, r.section_count)
                } else {
                    format!("{}{}", " ".repeat(2 * r.depth), r.text)
                }
            })
            .collect()
    };
    assert_eq!(
        outline(&m),
        strs(&[
            "# overdue 1",
            "Wypowiedzieć umowę",
            "# later 4",
            "Przeprowadzka",
            "  Spakować książki",
            "  Zamówić kartony",
            "    Policzyć pudła",
            "# noDate 1",
            "Otwarty krok",
            "# done 2",
            "Stary projekt",
            "  Zamknięty krok",
        ])
    );
    // A subtask's section is the one it is shown in; the counts by own section stay.
    assert_eq!(
        m.row(m.row_of_key("Projekt.md:1").unwrap())
            .unwrap()
            .section,
        "later"
    );
    assert_eq!(get(&m, "Projekt.md:4").depth, 2);
    assert_eq!(get(&m, "Projekt.md:0").depth, 0);
    assert_eq!(m.total_count(), 8);
    assert_eq!(m.overdue_count(), 1);
    assert_eq!(section_count(&m, "later"), 4);

    // Done: its open subtasks are listed on their own (the done section is no place for them).
    let content = content_of(&h, "Projekt.md").replace(
        "- [ ] Przeprowadzka 📅 2026-10-19",
        "- [x] Przeprowadzka 📅 2026-10-19 ✅ 2026-10-15",
    );
    edit(&h, &mut m, |i| i.update("Projekt.md", &content));
    assert_eq!(
        outline(&m),
        strs(&[
            "# overdue 1",
            "Wypowiedzieć umowę",
            "# noDate 3",
            "Zamówić kartony",
            "  Policzyć pudła",
            "Otwarty krok",
            "# done 4",
            "Przeprowadzka",
            "  Spakować książki",
            "Stary projekt",
            "  Zamknięty krok",
        ])
    );

    // Filters apply to subtasks: open ones only.
    m.set_status_filter("open");
    assert_eq!(
        outline(&m),
        strs(&[
            "# overdue 1",
            "Wypowiedzieć umowę",
            "# noDate 3",
            "Zamówić kartony",
            "  Policzyć pudła",
            "Otwarty krok",
        ])
    );

    // A flat list: every task in its own section.
    m.set_status_filter("all");
    m.set_nest_subtasks(false);
    assert_eq!(
        outline(&m),
        strs(&[
            "# overdue 1",
            "Wypowiedzieć umowę",
            "# noDate 3",
            "Zamówić kartony",
            "Otwarty krok",
            "Policzyć pudła",
            "# done 4",
            "Przeprowadzka",
            "Spakować książki",
            "Stary projekt",
            "Zamknięty krok",
        ])
    );
}

// Folded subtasks: hidden rows, counts kept, the fold follows its task when an edit moves it.
#[test]
fn folding_subtasks() {
    let h = host(&[(
        "Remont.md",
        "- [ ] Łazienka 📅 2026-10-19\n\
         \x20 - [ ] Kafelki\n\
         \x20   - [ ] Fuga\n\
         \x20 - [x] Wanna ✅ 2026-10-14\n\
         - [ ] Kuchnia 📅 2026-10-19\n",
    )]);
    let mut m = TaskListModel::new(h.clone());
    m.set_refresh_delay(0);
    m.set_today("2026-10-15");
    m.set_week_start(1);
    assert_eq!(
        texts(&m),
        strs(&["Łazienka", "Kafelki", "Fuga", "Wanna", "Kuchnia"])
    );
    assert_eq!(get(&m, "Remont.md:0").subtask_count, 3);
    assert_eq!(get(&m, "Remont.md:1").subtask_count, 1);
    assert_eq!(get(&m, "Remont.md:4").subtask_count, 0);

    // A task without subtasks does not fold.
    m.toggle_subtasks("Remont.md:4");
    assert!(!get(&m, "Remont.md:4").folded);

    m.toggle_subtasks("Remont.md:1");
    assert_eq!(
        texts(&m),
        strs(&["Łazienka", "Kafelki", "Wanna", "Kuchnia"])
    );
    assert!(get(&m, "Remont.md:1").folded);
    m.toggle_subtasks("Remont.md:0");
    assert_eq!(texts(&m), strs(&["Łazienka", "Kuchnia"]));
    assert_eq!(m.row_of_key("Remont.md:3"), None);
    assert_eq!(section_count(&m, "later"), 5); // folded ones still count
    assert_eq!(get(&m, "Remont.md:0").subtask_count, 3);

    // A line above: the folds move with their tasks.
    let content = format!("- [ ] Projekt\n{}", content_of(&h, "Remont.md"));
    edit(&h, &mut m, |i| i.update("Remont.md", &content));
    assert_eq!(texts(&m), strs(&["Łazienka", "Kuchnia", "Projekt"]));
    assert!(get(&m, "Remont.md:1").folded);

    // Unfolded: the inner fold is still there.
    m.set_subtasks_folded("Remont.md:1", false);
    assert_eq!(
        texts(&m),
        strs(&["Łazienka", "Kafelki", "Wanna", "Kuchnia", "Projekt"])
    );
    m.toggle_subtasks("Remont.md:2");
    assert_eq!(
        texts(&m),
        strs(&["Łazienka", "Kafelki", "Fuga", "Wanna", "Kuchnia", "Projekt"])
    );

    // Its subtasks gone, a task is not folded any more (none come back folded).
    m.toggle_subtasks("Remont.md:2");
    edit(&h, &mut m, |i| {
        i.update(
            "Remont.md",
            "- [ ] Łazienka 📅 2026-10-19\n  - [ ] Kafelki\n",
        );
    });
    assert_eq!(texts(&m), strs(&["Łazienka", "Kafelki"]));
    assert!(!get(&m, "Remont.md:1").folded);
    edit(&h, &mut m, |i| {
        i.update(
            "Remont.md",
            "- [ ] Łazienka 📅 2026-10-19\n  - [ ] Kafelki\n    - [ ] Fuga\n",
        );
    });
    assert_eq!(texts(&m), strs(&["Łazienka", "Kafelki", "Fuga"]));
}

#[test]
fn empty_and_no_index() {
    let none_host = host(&[]);
    none_host.close();
    let mut none = TaskListModel::new(none_host.clone());
    none.vault_index_changed();
    assert_eq!(none.row_count(), 0);
    assert_eq!(none.total_count(), 0);
    assert_eq!(none.query_text(), "type:tasks sort:due");
    let h = host(&[("a.md", "Brak zadań tutaj.\n")]);
    let mut m = TaskListModel::new(h.clone());
    m.vault_index_changed();
    assert_eq!(m.row_count(), 0);
    assert!(m.sections().is_empty());
    assert_eq!(m.vault_task_count(), 0);
}

#[test]
fn many_tasks() {
    // A big vault: thousands of tasks build and sections stay consistent.
    let mut files: Vec<(String, String)> = Vec::new();
    for p in 0..300 {
        let mut content = String::new();
        for t in 0..15 {
            let due = brulion_dates::add_days(date(2026, 10, 1), (p * 15 + t) % 60).unwrap();
            content.push_str(&format!(
                "- [{}] Zadanie {t} na stronie {p} 📅 {}\n",
                if t % 5 == 0 { 'x' } else { ' ' },
                brulion_dates::iso_date(due)
            ));
        }
        files.push((format!("Strony/Strona {p}.md"), content));
    }
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let h = host(&refs);
    let m = model(&h);
    assert_eq!(m.total_count(), 4500);
    let sum: usize = m.sections().iter().map(|s| s.count).sum();
    assert_eq!(sum, 4500);
    assert_eq!(section_count(&m, "done"), 900);
}

// Kept across random edits (only the changed notes evaluated and merged in), the list equals a
// model built afresh: rows, sections, counts, keys, the rich text; every sort.
#[test]
fn incremental_matches_full_rebuild() {
    for (seed, sort, status) in [
        (3u32, "due", "all"),
        (11, "priority", "all"),
        (42, "page", "open"),
        (2026, "created", "all"),
    ] {
        let paths = [
            "journals/2026-10-15.md",
            "Dom.md",
            "Ż.md",
            "żółw.md",
            "x/Ala.md",
            "Łódź.md",
            "Lodz.md",
        ];
        let h = host(&[]);
        let cache = Rc::new(RefCell::new(QueryCache::new()));
        let mut m = TaskListModel::new(h.clone());
        m.set_query_cache(cache.clone());
        m.set_refresh_delay(0);
        m.set_today("2026-10-15");
        m.set_sort_key(sort);
        m.set_status_filter(status);
        m.set_collapsed_sections(&[]);
        let mut rng = Rng::new(seed);
        let mut partial = 0;
        for step in 0..60 {
            let path = paths[rng.bounded(paths.len())];
            let op = rng.bounded(100);
            if op < 75 {
                let mut content = String::new();
                for _ in 0..1 + rng.bounded(5) {
                    content.push_str(RANDOM_TASK_LINES[rng.bounded(RANDOM_TASK_LINES.len())]);
                    content.push('\n');
                }
                h.edit(|i| i.update(path, &content));
            } else if op < 90 {
                h.edit(|i| i.remove(path));
            } else {
                let to = paths[rng.bounded(paths.len())];
                let existing = h.read(|i| i.note(path).is_some()).unwrap_or(false);
                if to != path && existing {
                    let content = content_of(&h, path);
                    h.edit(|i| i.rename(path, to, &content));
                }
            }
            m.refresh();
            if !cache.borrow().last_sync().full {
                partial += 1;
            }
            let mut fresh = TaskListModel::new(h.clone());
            fresh.set_today("2026-10-15");
            fresh.set_sort_key(sort);
            fresh.set_status_filter(status);
            fresh.set_collapsed_sections(&[]);
            assert_eq!(rows_of(&m), rows_of(&fresh), "{sort} step {step}");
            for r in 0..m.row_count() {
                let key = m.row(r).unwrap().key;
                assert_eq!(m.row_of_key(&key), Some(r), "{sort} step {step}");
            }
        }
        assert!(partial > 20, "{sort}: {partial}");
    }
}

// A hidden list (TasksView kept by ShellRouteView, the side panel's tasks out of sight) computes
// nothing after index changes: it only goes stale, and is computed when active again.
#[test]
fn inactive_list_goes_stale() {
    let h = vault_host();
    let mut m = TaskListModel::new(h.clone());
    m.set_refresh_delay(0);
    m.set_today("2026-10-15");
    m.set_active(false);
    m.vault_index_changed(); // the first fill
    let total = m.total_count();
    assert!(total > 0);
    assert!(!m.is_stale());
    let built = m.rebuild_count();
    edit(&h, &mut m, |i| {
        i.update("Nowy.md", "- [ ] Nowe zadanie na wczoraj 📅 2026-10-14\n");
    });
    assert_eq!(m.rebuild_count(), built);
    assert_eq!(m.total_count(), total);
    assert!(m.is_stale());
    m.take_events();
    m.set_active(true); // shown again: computed before anything reads it
    assert_eq!(
        m.take_events()
            .iter()
            .filter(|e| matches!(e, TaskListEvent::ActiveChanged))
            .count(),
        1
    );
    assert!(!m.is_stale());
    assert_eq!(m.total_count(), total + 1);
    assert_eq!(
        texts_in(&m, "overdue").last().unwrap(),
        "Nowe zadanie na wczoraj"
    );
    // Shown again with nothing changed: nothing computed.
    m.set_active(false);
    m.set_active(true);
    assert_eq!(m.rebuild_count(), built + 1);
    // A debounced change on its way when the view is hidden waits for it.
    m.set_refresh_delay(150);
    edit(&h, &mut m, |i| i.remove("Nowy.md"));
    assert!(m.refresh_timer_active());
    m.set_active(false);
    assert!(!m.refresh_timer_active());
    m.fire_refresh_timer(); // stopped: nothing
    assert_eq!(m.total_count(), total + 1);
    assert!(m.is_stale());
    m.set_active(true);
    assert_eq!(m.total_count(), total);
    // The model's own properties are computed while inactive (the view's filters).
    m.set_active(false);
    m.set_status_filter("done");
    assert!(m.total_count() > 0 && m.total_count() < total);
    assert_eq!(m.open_count(), 0);
}

// An autosave of a note without tasks (before and after) computes nothing and signals nothing; an
// edit of one task signals only the rows of its note's tasks.
#[test]
fn edits_without_tasks_compute_nothing() {
    let mut files: Vec<(&str, &str)> = VAULT.to_vec();
    files.push(("Notatka.md", "- luźna myśl o żółwiu\n"));
    let h = host(&files);
    let mut m = model(&h);
    m.set_refresh_delay(0);
    m.take_events();
    let built = m.rebuild_count();
    edit(&h, &mut m, |i| {
        i.update(
            "Notatka.md",
            "- luźna myśl o żółwiu, zmieniona\n- [[Książki]]\n",
        );
    });
    assert_eq!(m.rebuild_count(), built);
    assert!(m.take_events().is_empty());
    // A task's text: its note's tasks are made again, only their rows are signalled.
    let content = content_of(&h, "Książki.md")
        .replace("Przeczytać „Lalkę”", "Przeczytać „Lalkę” i „Faraona”");
    edit(&h, &mut m, |i| i.update("Książki.md", &content));
    assert_eq!(m.rebuild_count(), built + 1);
    let events = m.take_events();
    assert_eq!(
        count_events(&events, |e| !matches!(e, ModelEvent::Changed { .. })),
        0
    );
    assert_eq!(
        signalled_paths(&m, &events),
        strs(&["Książki.md", "Książki.md"])
    );
    assert!(texts(&m).contains(&"Przeczytać „Lalkę” i „Faraona” #do przeczytania".to_owned()));
    // A task without a date in a note without tasks: a row and its section count.
    edit(&h, &mut m, |i| {
        i.update("Notatka.md", "- [ ] Nakarmić żółwia\n")
    });
    let events = m.take_events();
    assert_eq!(
        count_events(&events, |e| matches!(e, ModelEvent::Inserted { .. })),
        1
    );
    assert_eq!(resets(&events), 0);
    assert!(count_events(&events, |e| matches!(e, ModelEvent::Changed { .. })) >= 1); // the header: the count
    assert_eq!(m.total_count(), 16);
}

// Kept across random edits through the index's signal (changed notes merged in, notes without
// tasks skipped), the list equals a list built afresh, and a view that reads only the rows the
// model signals (inserted, moved, Changed) shows what the model holds.
#[test]
fn signalled_rows_match_a_fresh_list() {
    for (seed, nest) in [(7u32, true), (99, false), (2027, true)] {
        let paths = [
            "journals/2026-10-15.md",
            "Dom.md",
            "Ż.md",
            "żółw.md",
            "x/Ala.md",
            "Łódź.md",
            "Notatka.md",
        ];
        let plain_lines = [
            "- zwykła notatka o żółwiu",
            "- link do [[Dom]]",
            "Akapit bez zadań.",
            "  - wcięty blok",
        ];
        let h = host(&[]);
        let mut m = TaskListModel::new(h.clone());
        m.set_refresh_delay(0);
        m.set_today("2026-10-15");
        m.set_nest_subtasks(nest);
        m.set_collapsed_sections(&["later"]);
        m.take_events();
        let mut mirror = Mirror::new(m.row_count(), &|r| row_text(&m, r));
        let mut rng = Rng::new(seed);
        let mut skipped = 0;
        for step in 0..80 {
            let path = paths[rng.bounded(paths.len())];
            let op = rng.bounded(100);
            let built = m.rebuild_count();
            let mut content = String::new();
            if op < 80 {
                // Often a note without tasks (an ordinary page being typed in).
                let plain = rng.bounded(3) == 0;
                for _ in 0..1 + rng.bounded(5) {
                    let line = if plain {
                        plain_lines[rng.bounded(plain_lines.len())]
                    } else if rng.bounded(RANDOM_TASK_LINES.len() + plain_lines.len())
                        < RANDOM_TASK_LINES.len()
                    {
                        RANDOM_TASK_LINES[rng.bounded(RANDOM_TASK_LINES.len())]
                    } else {
                        plain_lines[rng.bounded(plain_lines.len())]
                    };
                    content.push_str(line);
                    content.push('\n');
                }
            }
            let to = paths[rng.bounded(paths.len())];
            let existing = h.read(|i| i.note(path).is_some()).unwrap_or(false);
            let moved_content = content_of(&h, path);
            edit(&h, &mut m, |i| {
                if op < 80 {
                    i.update(path, &content);
                } else if op < 92 {
                    i.remove(path);
                } else if to != path && existing {
                    i.rename(path, to, &moved_content);
                }
            });
            if m.rebuild_count() == built {
                skipped += 1;
            }
            let ctx = format!("seed {seed} step {step}");
            let events = model_events(&m.take_events());
            mirror.apply(&events, m.row_count(), &|r| row_text(&m, r));
            assert_eq!(mirror.rows.len(), m.row_count(), "{ctx}");
            assert_eq!(
                mirror.rows,
                Mirror::current(m.row_count(), &|r| row_text(&m, r)),
                "{ctx}"
            );
            let mut fresh = TaskListModel::new(h.clone());
            fresh.set_today("2026-10-15");
            fresh.set_nest_subtasks(nest);
            fresh.set_collapsed_sections(&["later"]);
            assert_eq!(rows_of(&m), rows_of(&fresh), "{ctx}");
        }
        // (The C++ asks for 5: its random numbers differ.)
        assert!(skipped >= 3, "seed {seed}: {skipped}");
    }
}

// One change naming thousands of notes (the page they all link to appears or goes): the list takes
// their items in one pass over the cache's matches and merges them, and equals a fresh list (the
// links' rich text follows the new target). (The C++ also measures the time against a fresh
// build; here the claim is that the cache evaluates only the changed notes.)
#[test]
fn change_naming_many_notes_stays_cheap() {
    const NOTES: usize = 600;
    let files: Vec<(String, String)> = (0..NOTES)
        .map(|i| {
            (
                format!("Notatki/n{i:04}.md"),
                format!(
                    "- [ ] zadanie {i} o [[Żółta łódź]] 📅 2026-10-{}\n",
                    10 + i % 10
                ),
            )
        })
        .collect();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let h = host(&refs);
    let cache = Rc::new(RefCell::new(QueryCache::new()));
    let mut m = TaskListModel::new(h.clone());
    m.set_query_cache(cache.clone());
    m.set_refresh_delay(0);
    m.set_today("2026-10-15");
    m.set_status_filter("all");
    assert_eq!(m.total_count(), NOTES);
    for rep in 0..3 {
        // A page without tasks: no new title in the list, so the changed notes are merged.
        if rep % 2 == 0 {
            h.edit(|i| i.update("Żółta łódź.md", "Strona o łodzi\n"));
        } else {
            h.edit(|i| i.remove("Żółta łódź.md"));
        }
        m.refresh();
        assert!(!cache.borrow().last_sync().full, "rep {rep}");
        assert_eq!(
            cache.borrow().last_sync().changed.len(),
            NOTES + 1,
            "rep {rep}"
        );
        let mut fresh = TaskListModel::new(h.clone());
        fresh.set_today("2026-10-15");
        fresh.set_status_filter("all");
        fresh.refresh();
        assert_eq!(rows_of(&m), rows_of(&fresh), "rep {rep}");
    }
}

// ---- tst_planning_macros ----------------------------------------------------------------------

const SQUAT: &str = "Siłownia.md:0";
const ROWING: &str = "Siłownia.md:1";

fn value(text: &str) -> MacroView {
    MacroView {
        pieces: vec![MacroPiece {
            kind: MacroPieceKind::Text,
            text: text.to_owned(),
            ..MacroPiece::default()
        }],
        ..MacroView::default()
    }
}

fn gym_host() -> Host {
    host(&[(
        "Siłownia.md",
        "- [ ] Przysiad {{ext:silownia/rekord Przysiad}} 📅 2026-10-15\n\
         - [ ] Wiosłowanie `{{ext:silownia/rekord Wiosło}}` 📅 2026-10-15\n\
         - [ ] Bieg — żółw 📅 2026-10-15\n",
    )])
}

#[test]
fn macros_without_a_host_as_written() {
    let h = gym_host();
    let mut m = model(&h);
    assert!(m.row_of_key(SQUAT).is_some());
    assert!(
        get(&m, SQUAT)
            .html
            .contains("{{ext:silownia/rekord Przysiad}}"),
        "{}",
        get(&m, SQUAT).html
    );
    // Given a host that renders macros, the rows rendered before show its values.
    m.take_events();
    h.set_macro_view("silownia/inne", value("inne"));
    m.host_changed();
    assert!(!model_events(&m.take_events()).is_empty());
    assert!(
        !get(&m, SQUAT).html.contains("{{ext:"),
        "{}",
        get(&m, SQUAT).html
    );
    assert!(get(&m, SQUAT).html.contains('…'), "{}", get(&m, SQUAT).html);
}

#[test]
fn macro_values_follow_the_host() {
    let h = gym_host();
    h.set_macro_view("silownia/inne", value("inne"));
    let mut m = model(&h);
    assert!(get(&m, SQUAT).html.contains('…'), "{}", get(&m, SQUAT).html);
    // In a code span a macro is text.
    assert!(
        get(&m, ROWING)
            .html
            .contains("{{ext:silownia/rekord Wiosło}}"),
        "{}",
        get(&m, ROWING).html
    );
    // (Every row read once: only the rows that showed a macro are asked again.)
    let html_of = |m: &TaskListModel, r: usize| m.row(r).unwrap().html;
    m.take_events();
    let mut mirror = Mirror::new(m.row_count(), &|r| html_of(&m, r));

    h.set_macro_view("silownia/rekord Przysiad", value("120 kg <script>"));
    m.macros_changed();
    mirror.apply(&model_events(&m.take_events()), m.row_count(), &|r| {
        html_of(&m, r)
    });
    assert_eq!(mirror.changed_rows, 1);
    assert_eq!(
        mirror.rows,
        Mirror::current(m.row_count(), &|r| html_of(&m, r))
    );
    assert!(
        get(&m, SQUAT).html.contains("120 kg &lt;script&gt;"),
        "{}",
        get(&m, SQUAT).html
    );
    // The same value again: no row changes.
    h.set_macro_view("silownia/rekord Przysiad", value("120 kg <script>"));
    m.macros_changed();
    mirror.apply(&model_events(&m.take_events()), m.row_count(), &|r| {
        html_of(&m, r)
    });
    assert_eq!(mirror.changed_rows, 1);

    // Waiting for approval on this device: the placeholder, as in the editor.
    let unapproved = MacroView {
        state: MacroViewState::Unapproved,
        ..MacroView::default()
    };
    h.set_macro_view("silownia/rekord Przysiad", unapproved);
    m.macros_changed();
    mirror.apply(&model_events(&m.take_events()), m.row_count(), &|r| {
        html_of(&m, r)
    });
    assert_eq!(mirror.changed_rows, 2);
    assert!(
        get(&m, SQUAT).html.contains("uruchomić?"),
        "{}",
        get(&m, SQUAT).html
    );

    // Hidden: nothing is rendered until the list is shown again.
    m.set_active(false);
    h.set_macro_view("silownia/rekord Przysiad", value("125 kg"));
    m.macros_changed();
    mirror.apply(&model_events(&m.take_events()), m.row_count(), &|r| {
        html_of(&m, r)
    });
    assert_eq!(mirror.changed_rows, 2);
    m.set_active(true);
    mirror.apply(&model_events(&m.take_events()), m.row_count(), &|r| {
        html_of(&m, r)
    });
    assert_eq!(mirror.changed_rows, 3);
    assert_eq!(
        mirror.rows,
        Mirror::current(m.row_count(), &|r| html_of(&m, r))
    );
    assert!(
        get(&m, SQUAT).html.contains("125 kg"),
        "{}",
        get(&m, SQUAT).html
    );
}
