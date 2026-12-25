//! What the hooks hear (`tst_extensions_events.cpp`): a task's status found again after an edit —
//! ticked in the editor or by an extension, a Logseq keyword, a recurring task's completion, tasks
//! of one text, the dates ticking adds —, and a burst of changes as each extension's hooks get it:
//! never its own writes, every other extension's, a sync's and the editor's, a daily note made, a
//! chain of hooks answering hooks cut off.

use brulion_dates::TimeZone;
use brulion_extensions::events::{
    ChangeBatch, NoteChange, Origin, TaskChange, TaskState, changed_tasks, origin_name, task_states,
};
use brulion_extensions::{VariantExt, VariantMap};
use brulion_markdown::{VaultConfig, parse_note};

fn tasks_of(content: &str, path: &str) -> Vec<TaskState> {
    let note = parse_note(path, content, &VaultConfig::default(), &TimeZone::UTC);
    task_states(&note, content)
}

fn describe(changes: &[TaskChange]) -> String {
    changes
        .iter()
        .map(|c| {
            format!(
                "{}:[{}]→[{}]@{}",
                c.after.plain,
                c.before.status,
                c.after.status,
                c.after.line + 1
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn change(path: &str, origin: Origin, by: &str, depth: i64) -> NoteChange {
    let name = path.rsplit('/').next().unwrap_or(path);
    NoteChange {
        path: path.into(),
        page: name[..name.len() - 3].into(),
        origin,
        by: by.into(),
        depth,
        ..NoteChange::default()
    }
}

fn strings(map: &VariantMap, key: &str) -> Vec<String> {
    map.get(key).map(|v| v.to_string_list()).unwrap_or_default()
}

#[test]
fn tasks_found_again() {
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "ticked",
            "- [ ] Zapłacić czynsz 📅 2026-11-13\n",
            "- [x] Zapłacić czynsz 📅 2026-11-13 ✅ 2026-11-14\n",
            "Zapłacić czynsz:[ ]→[x]@1", // (plain: without the task's fields)
        ),
        (
            "reopened",
            "- [x] Kupić mleko ✅ 2026-11-14 10:05\n",
            "- [ ] Kupić mleko\n",
            "Kupić mleko:[x]→[ ]@1",
        ),
        (
            "in progress, a line above added",
            "- [ ] Pomalować pokój\n",
            "- nowy punkt\n- [/] Pomalować pokój\n",
            "Pomalować pokój:[ ]→[/]@2",
        ),
        (
            "cancelled",
            "- [ ] Żółw\n",
            "- [-] Żółw ❌ 2026-11-14\n",
            "Żółw:[ ]→[-]@1",
        ),
        (
            "Logseq keyword",
            "- TODO Zadzwonić do mamy\n",
            "- DONE Zadzwonić do mamy\n",
            "Zadzwonić do mamy:[ ]→[x]@1",
        ),
        // The next occurrence goes above the done one, with the next date: the done one changed.
        (
            "recurring",
            "- [ ] Podlać kwiaty 🔁 co tydzień 📅 2026-11-14\n",
            "- [ ] Podlać kwiaty 🔁 co tydzień 📅 2026-11-21\n- [x] Podlać kwiaty 🔁 co tydzień 📅 2026-11-14 ✅ 2026-11-14\n",
            "Podlać kwiaty:[ ]→[x]@2",
        ),
        (
            "one text twice, the second ticked",
            "- [ ] pompki\n- [ ] pompki\n",
            "- [ ] pompki\n- [x] pompki\n",
            "pompki:[ ]→[x]@2",
        ),
        (
            "rewritten and ticked: no task's change",
            "- [ ] Kupić chleb\n",
            "- [x] Kupić chleb żytni\n",
            "",
        ),
        ("added done", "- a\n", "- a\n- [x] Nowe zadanie\n", ""),
        ("removed", "- [ ] Stare\n- [ ] Inne\n", "- [ ] Inne\n", ""),
        (
            "nothing changed",
            "- [ ] A\n- [x] B\n",
            "- [ ] A\n- [x] B\n",
            "",
        ),
        (
            "CRLF, nested",
            "- Projekt\r\n  - [ ] krok pierwszy\r\n",
            "- Projekt\r\n  - [x] krok pierwszy\r\n",
            "krok pierwszy:[ ]→[x]@2",
        ),
        (
            "malformed lines",
            "- [ \n- []\n- [ ] ok\n",
            "- [x \n- [x]\n- [x] ok\n",
            "ok:[ ]→[x]@3",
        ),
    ];
    for (name, before, after, changes) in rows {
        assert_eq!(
            describe(&changed_tasks(
                &tasks_of(before, "Dom.md"),
                &tasks_of(after, "Dom.md")
            )),
            changes,
            "{name}"
        );
    }
}

#[test]
fn task_states_of_a_note() {
    let tasks = tasks_of(
        "# Dom\n\n- [ ] Zapłacić czynsz #dom\n- tekst\n  - [x] [[Książki/Lalka|Lalka]] ✅ 2026-11-01\n",
        "Dom.md",
    );
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0].line, 2);
    assert_eq!(tasks[0].status, " ");
    assert_eq!(tasks[0].text, "Zapłacić czynsz #dom");
    assert_eq!(tasks[0].plain, "Zapłacić czynsz");
    assert_eq!(tasks[1].status, "x");
    assert_eq!(tasks[1].key, "[[Książki/Lalka|Lalka]]"); // (the done date is no part of it)
    assert_eq!(tasks[1].plain, "Lalka");
    assert!(tasks_of("", "Dom.md").is_empty());
}

#[test]
fn no_echoes() {
    // Two extensions and the editor: each hears everyone's changes but its own.
    let mut batch = ChangeBatch::default();
    assert!(batch.is_empty());
    assert!(batch.add(change(
        "Projekty.md",
        Origin::Extension,
        "indeks-projektow",
        1
    )));
    assert!(batch.add(change("Dom.md", Origin::Extension, "przeglad-zadan", 1)));
    assert!(batch.add(change("Zakupy.md", Origin::App, "", 0)));
    let index = batch.change_event("indeks-projektow");
    assert_eq!(strings(&index, "pages"), vec!["Dom", "Zakupy"]);
    assert_eq!(strings(&index, "paths"), vec!["Dom.md", "Zakupy.md"]);
    assert_eq!(strings(&index, "by"), vec!["przeglad-zadan"]);
    assert_eq!(strings(&index, "sources"), vec!["extension", "app"]);
    let review = batch.change_event("przeglad-zadan");
    assert_eq!(strings(&review, "pages"), vec!["Projekty", "Zakupy"]);
    assert_eq!(strings(&batch.change_event("trzecie"), "pages").len(), 3);
    assert_eq!(batch.depth_for("indeks-projektow"), 1);
    assert_eq!(batch.depth_for("trzecie"), 1);

    // What only one extension wrote is nothing for it.
    let mut own = ChangeBatch::default();
    own.add(change(
        "Projekty.md",
        Origin::Extension,
        "indeks-projektow",
        1,
    ));
    assert!(own.change_event("indeks-projektow").is_empty());
    assert_eq!(
        strings(&own.change_event("inne"), "by"),
        vec!["indeks-projektow"]
    );
    assert_eq!(own.depth_for("indeks-projektow"), 0);
}

#[test]
fn a_burst_is_from_outside_when_the_user_had_no_part_in_it() {
    let from = |origins: &[Origin]| {
        let mut batch = ChangeBatch::default();
        for origin in origins {
            batch.add(change("Żółw.md", *origin, "", 0));
        }
        batch.is_from_outside()
    };
    assert!(from(&[Origin::Sync]) && from(&[Origin::Other]));
    assert!(from(&[Origin::Extension, Origin::Sync]), "an answer before");
    assert!(!from(&[Origin::Sync, Origin::App]));
    assert!(!from(&[Origin::Extension]) && !from(&[]));
}

#[test]
fn pages_of_one_name_are_two_paths() {
    let mut batch = ChangeBatch::default();
    batch.add(change("Projekty/Dom.md", Origin::Sync, "", 0));
    batch.add(change("Archiwum/Dom.md", Origin::Sync, "", 0));
    batch.add(change("Archiwum/Dom.md", Origin::App, "", 0)); // (the same page again: once)
    let e = batch.change_event("x");
    assert_eq!(strings(&e, "pages"), vec!["Dom"]);
    assert_eq!(
        strings(&e, "paths"),
        vec!["Projekty/Dom.md", "Archiwum/Dom.md"]
    );
    assert_eq!(strings(&e, "sources"), vec!["sync", "app"]);
    assert!(strings(&e, "by").is_empty());
}

#[test]
fn chains_end() {
    let mut batch = ChangeBatch::default();
    assert!(batch.add(change(
        "A.md",
        Origin::Extension,
        "a",
        ChangeBatch::MAX_DEPTH
    )));
    assert!(!batch.add(change(
        "B.md",
        Origin::Extension,
        "b",
        ChangeBatch::MAX_DEPTH + 1
    )));
    assert_eq!(batch.dropped(), 1);
    assert_eq!(strings(&batch.change_event("c"), "pages"), vec!["A"]);
    assert_eq!(batch.depth_for("c"), ChangeBatch::MAX_DEPTH);
    batch.clear();
    assert!(batch.is_empty());
    assert_eq!(batch.dropped(), 0);
}

#[test]
fn task_events() {
    let mut batch = ChangeBatch::default();
    let mut note = change(
        "journals/2026-11-14.md",
        Origin::Extension,
        "przeglad-zadan",
        1,
    );
    note.page = "2026-11-14".into();
    note.date = "2026-11-14".into();
    batch.add(note.clone());
    let before = "- [ ] Zapłacić czynsz\n";
    let after = "- [x] Zapłacić czynsz ✅ 2026-11-14\n";
    batch.add_tasks(
        &note,
        &changed_tasks(&tasks_of(before, &note.path), &tasks_of(after, &note.path)),
    );
    assert!(batch.task_events("przeglad-zadan").is_empty()); // its own tick
    let events = batch.task_events("indeks-projektow");
    assert_eq!(events.len(), 1);
    let e = &events[0];
    assert_eq!(e["task"].to_qstring(), "x");
    assert_eq!(e["previous"].to_qstring(), " ");
    assert_eq!(e["plain"].to_qstring(), "Zapłacić czynsz");
    assert_eq!(e["line"].to_i64(), 1);
    assert_eq!(e["date"].to_qstring(), "2026-11-14");
    assert_eq!(e["source"].to_qstring(), "extension");
    assert_eq!(e["by"].to_qstring(), "przeglad-zadan");
    assert!(
        e["ref"]
            .to_qstring()
            .starts_with("journals/2026-11-14.md#L1@")
    );
}

#[test]
fn task_flood() {
    // A sync of a year's journal does not run a hook ten thousand times.
    let mut batch = ChangeBatch::default();
    let (mut before, mut after) = (String::new(), String::new());
    for i in 0..ChangeBatch::MAX_TASKS + 50 {
        before.push_str(&format!("- [ ] zadanie {i}\n"));
        after.push_str(&format!("- [x] zadanie {i}\n"));
    }
    let note = change("Dużo.md", Origin::Sync, "", 0);
    batch.add(note.clone());
    batch.add_tasks(
        &note,
        &changed_tasks(&tasks_of(&before, "Dom.md"), &tasks_of(&after, "Dom.md")),
    );
    assert_eq!(batch.task_events("x").len(), ChangeBatch::MAX_TASKS);
    assert_eq!(batch.left_out(), 50);
    assert_eq!(batch.dropped(), 0, "too many is not too deep");
}

#[test]
fn journal_events() {
    let mut batch = ChangeBatch::default();
    let mut made = change("journals/2026-11-15.md", Origin::App, "", 0);
    made.created = true;
    made.date = "2026-11-15".into();
    batch.add(made);
    let mut edited = change("journals/2026-11-14.md", Origin::App, "", 0);
    edited.date = "2026-11-14".into(); // (not made: changed)
    batch.add(edited);
    let mut page = change("Nowa.md", Origin::App, "", 0);
    page.created = true; // (no daily note)
    batch.add(page);
    let mut synced = change("journals/2026-11-16.md", Origin::Sync, "", 0);
    synced.created = true;
    synced.date = "2026-11-16".into();
    batch.add(synced);
    let events = batch.journal_events("x");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0]["date"].to_qstring(), "2026-11-15");
    assert_eq!(events[0]["source"].to_qstring(), "app");
    assert_eq!(events[1]["source"].to_qstring(), "sync");
    assert_eq!(origin_name(Origin::Other), "other");
}
