//! `tst_planning_actions`: PlanningActions and the pure helpers behind it — toggling tasks through
//! an EditorHost (✅ date, recurring tasks, a line that moved, a task that is gone, undo only while
//! the file is unchanged), every status of the status menu (no status included), appending blocks
//! to a page (template bullets, CRLF, continuation lines), dates added from Tasks' quick date menu,
//! the lines written by the calendar and natural-language quick add (Polish and English).
//!
//! The C++ test's `FakeEditorHost` also answers the index questions (`taskIndex()`); here the
//! editor's fake host holds the files and a `FakePlanningHost` the index, which `Fixture::sync()`
//! fills from them (the C++ re-sets `vaultIndex` where the files changed).

mod common;

use std::rc::Rc;

use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_planning::actions::{ActionsEvent, PlanningActions};
use brulion_app_planning::fake_host::FakePlanningHost;
use brulion_app_planning::util::{append_block, plain_text};
use brulion_markdown::{LinkPartTarget, LinkPartTargetKind, Value};

struct Fixture {
    editor: Rc<FakeEditorHost>,
    planning: Rc<FakePlanningHost>,
    actions: PlanningActions,
}

impl Fixture {
    fn new() -> Self {
        let editor = Rc::new(FakeEditorHost::new());
        let planning = Rc::new(FakePlanningHost::new(&[]));
        let actions = PlanningActions::new(editor.clone(), planning.clone());
        Fixture {
            editor,
            planning,
            actions,
        }
    }

    fn with_file(path: &str, content: &str) -> Self {
        let f = Fixture::new();
        f.editor.set_file(path, content);
        f
    }

    /// The index holds the editor's files as they are now.
    fn sync(&self) {
        let paths = self.editor.files();
        let files: Vec<(String, String)> = paths
            .iter()
            .map(|p| (p.clone(), self.editor.file(p)))
            .collect();
        self.planning.edit(|i| {
            for (p, c) in &files {
                i.update(p, c);
            }
        });
    }

    fn file(&self, path: &str) -> String {
        self.editor.file(path)
    }

    fn failures(&mut self) -> usize {
        self.actions
            .take_events()
            .iter()
            .filter(|e| matches!(e, ActionsEvent::Failed(_)))
            .count()
    }
}

fn int(n: i64) -> Value {
    Value::Int(n)
}

fn string(s: &str) -> Value {
    Value::String(s.to_owned())
}

#[test]
fn toggle_and_undo() {
    let mut f = Fixture::new();
    let page = "- [ ] Zamówić farbę 📅 2026-10-16\n- [ ] Zerwać panele\n";
    f.editor.set_file("Dom.md", page);
    f.actions.set_today("2026-10-15");

    assert!(f.actions.toggle_task("Dom.md", 1, "Zerwać panele"));
    assert_eq!(
        f.file("Dom.md"),
        "- [ ] Zamówić farbę 📅 2026-10-16\n- [x] Zerwać panele ✅ 2026-10-15\n"
    );
    let changed: Vec<ActionsEvent> = f
        .actions
        .take_events()
        .into_iter()
        .filter(|e| matches!(e, ActionsEvent::TaskChanged { .. }))
        .collect();
    assert_eq!(
        changed,
        [ActionsEvent::TaskChanged {
            path: "Dom.md".into(),
            line: 1,
            status: "done".into()
        }]
    );
    assert!(f.actions.can_undo());
    assert!(f.actions.undo());
    assert_eq!(f.file("Dom.md"), page);
    assert!(!f.actions.can_undo());

    // Undo refuses when the file changed in the meantime.
    assert!(f.actions.set_task_status("Dom.md", 0, "doing", ""));
    assert!(f.file("Dom.md").starts_with("- [/] "));
    f.editor
        .external_write("Dom.md", &format!("{}- nowa linia\n", f.file("Dom.md")));
    f.actions.take_events();
    assert!(!f.actions.undo());
    assert_eq!(f.failures(), 1);
    assert!(f.file("Dom.md").ends_with("- nowa linia\n"));
}

#[test]
fn undo_refusal_is_reported() {
    let mut f = Fixture::with_file("Dom.md", "- [ ] A\n");
    assert!(f.actions.set_task_status("Dom.md", 0, "doing", ""));
    f.editor.external_write("Dom.md", "- [/] A\n- inna\n");
    f.actions.take_events();
    assert!(!f.actions.undo());
    assert_eq!(f.failures(), 1);
}

// The timer (one at a time, across files), "Add dependency…" (🆔 written to the other task) and
// the status history setting of the host.
#[test]
fn clock_dependency_and_history() {
    let mut f = Fixture::new();
    f.editor.set_file("A.md", "- [ ] Pierwsze\n- [ ] Drugie\n");
    f.editor.set_file("B.md", "- [ ] W innym pliku\n");
    f.sync();
    f.actions.set_now("2026-10-15 10:00");
    assert!(f.actions.toggle_clock("B.md", 0, "W innym pliku"));
    assert_eq!(
        f.file("B.md"),
        "- [ ] W innym pliku\n  :LOGBOOK:\n  CLOCK: [2026-10-15 Thu 10:00:00]\n  :END:\n"
    );
    f.sync(); // rebuilt after the write
    f.actions.set_now("2026-10-15 10:30");
    assert!(f.actions.toggle_clock("A.md", 1, "Drugie")); // the other one stops
    assert!(
        f.file("B.md")
            .contains("--[2026-10-15 Thu 10:30:00] =>  00:30:00")
    );
    assert!(
        f.file("A.md")
            .contains("- [ ] Drugie\n  :LOGBOOK:\n  CLOCK: [2026-10-15 Thu 10:30:00]\n")
    );
    assert!(f.actions.undo()); // the task's own file
    assert_eq!(f.file("A.md"), "- [ ] Pierwsze\n- [ ] Drugie\n");

    // A dependency on a task of another file: it gets an id.
    f.sync();
    let candidates = f.actions.dependency_candidates("A.md", 0, "inny");
    assert_eq!(candidates.len(), 1);
    let Value::Map(first) = &candidates[0] else {
        panic!("a map");
    };
    assert_eq!(first["path"], string("B.md"));
    assert!(f.actions.add_dependency("A.md", 0, "Pierwsze", "B.md", 0));
    let b = f.file("B.md");
    let id: String = b
        .split("🆔 ")
        .nth(1)
        .expect("an id")
        .chars()
        .take(6)
        .collect();
    assert_eq!(id.chars().count(), 6);
    assert_eq!(
        f.file("A.md"),
        format!("- [ ] Pierwsze ⛔ {id}\n- [ ] Drugie\n")
    );
    // In the same file.
    f.sync();
    assert!(f.actions.add_dependency("A.md", 1, "Drugie", "A.md", 0));
    assert!(f.file("A.md").contains("- [ ] Drugie ⛔ "));
    assert!(f.file("A.md").starts_with("- [ ] Pierwsze 🆔 "));
    // Not on itself.
    assert!(!f.actions.add_dependency("A.md", 1, "Drugie", "A.md", 1));

    // The status history: logged, "In progress" starts the clock.
    f.editor.set_file("C.md", "- [ ] Historia\n");
    f.editor.set_task_status_history(true);
    f.actions.set_now("2026-10-15 11:00");
    assert!(f.actions.set_task_status("C.md", 0, "doing", "Historia"));
    assert_eq!(
        f.file("C.md"),
        "- [/] Historia\n  :LOGBOOK:\n  CLOCK: [2026-10-15 Thu 11:00:00]\n  State \"DOING\"      from \"TODO\"       [2026-10-15 Thu 11:00]\n  :END:\n"
    );
    f.actions.set_now("2026-10-15 11:20");
    assert!(f.actions.toggle_task("C.md", 0, "Historia"));
    assert!(
        f.file("C.md")
            .contains("CLOCK: [2026-10-15 Thu 11:00:00]--[2026-10-15 Thu 11:20:00] =>  00:20:00")
    );
    assert!(
        f.file("C.md")
            .contains("State \"DONE\"       from \"DOING\"      [2026-10-15 Thu 11:20]")
    );
}

#[test]
fn moved_and_missing_tasks() {
    let mut f = Fixture::new();
    // The view still thinks "Zerwać panele" is on line 0; a line was added above it.
    f.editor
        .set_file("Dom.md", "- nowy wpis\n- [ ] Zerwać panele\n- [ ] Inne\n");
    f.actions.set_today("2026-10-15");
    assert_eq!(
        f.actions
            .locate_task("Dom.md", &f.file("Dom.md"), 0, "Zerwać panele"),
        Some(1)
    );
    assert!(f.actions.toggle_task("Dom.md", 0, "Zerwać panele"));
    assert_eq!(
        f.file("Dom.md"),
        "- nowy wpis\n- [x] Zerwać panele ✅ 2026-10-15\n- [ ] Inne\n"
    );

    // Gone: nothing is written (a plain line is never turned into a task).
    f.actions.take_events();
    let before = f.file("Dom.md");
    assert!(!f.actions.toggle_task("Dom.md", 0, "Usunięte zadanie"));
    assert_eq!(f.file("Dom.md"), before);
    assert_eq!(f.failures(), 1);
    assert!(!f.actions.toggle_task("Brak.md", 0, ""));
    assert!(!f.actions.set_task_status("Dom.md", 2, "bogus", ""));
    // Without a text the task must be exactly on the line.
    assert!(!f.actions.toggle_task("Dom.md", 0, ""));
}

#[test]
fn status_menu_choices() {
    let rows: [(&str, &str, &str, &str); 8] = [
        (
            "in progress",
            "- [ ] Pomalować ścianę",
            "doing",
            "- [/] Pomalować ścianę",
        ),
        (
            "waiting",
            "- [ ] Pomalować ścianę",
            "deferred",
            "- [>] Pomalować ścianę",
        ),
        (
            "cancelled",
            "- [/] Pomalować ścianę",
            "cancelled",
            "- [-] Pomalować ścianę ❌ 2026-10-15",
        ),
        (
            "done",
            "- [>] Pomalować ścianę",
            "done",
            "- [x] Pomalować ścianę ✅ 2026-10-15",
        ),
        (
            "to do",
            "- [x] Pomalować ścianę ✅ 2026-10-01",
            "todo",
            "- [ ] Pomalować ścianę",
        ),
        (
            "no status",
            "- [x] Pomalować ścianę ✅ 2026-10-01",
            "",
            "- Pomalować ścianę",
        ),
        (
            "no status, Logseq",
            "- LATER Pomalować ścianę",
            "",
            "- Pomalować ścianę",
        ),
        (
            "Logseq style kept",
            "- LATER Pomalować ścianę",
            "doing",
            "- NOW Pomalować ścianę",
        ),
    ];
    for (name, line, status, expected) in rows {
        let mut f = Fixture::new();
        let page = format!("# Remont\r\n{line}\r\n- [ ] Inne\r\n");
        f.editor.set_file("Dom.md", &page);
        f.actions.set_today("2026-10-15");
        assert!(
            f.actions
                .set_task_status("Dom.md", 1, status, "Pomalować ścianę"),
            "{name}"
        );
        assert_eq!(
            f.file("Dom.md"),
            format!("# Remont\r\n{expected}\r\n- [ ] Inne\r\n"),
            "{name}"
        );
        let changed: Vec<String> = f
            .actions
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                ActionsEvent::TaskChanged { status, .. } => Some(status),
                _ => None,
            })
            .collect();
        assert_eq!(changed, [status.to_owned()], "{name}");
        // The same status again changes nothing (no status: there is no task to find any more);
        // the toast's Undo puts the line back.
        assert!(
            !f.actions
                .set_task_status("Dom.md", 1, status, "Pomalować ścianę"),
            "{name}"
        );
        assert!(f.actions.undo(), "{name}");
        assert_eq!(f.file("Dom.md"), page, "{name}");
    }
}

#[test]
fn edit_token_choices() {
    let page = "# Dom\r\n- [ ] Zamówić farbę 📅 2026-10-16 ⏳ 2026-10-14 🛫 2026-10-13 ⏫\r\n- [ ] Zapłacić za żłobek ⏰ 2026-10-15 🔁 every month\r\n";
    let with = |from: &str, to: &str| page.replace(from, to);
    let null = Value::Null;
    // (name, line, kind, value, action, a, b, expected — "" = nothing written)
    let rows = vec![
        (
            "due a week later",
            1,
            "due",
            "2026-10-16",
            "shift",
            int(7),
            int(0),
            with("📅 2026-10-16", "📅 2026-10-23"),
        ),
        (
            "scheduled today",
            1,
            "scheduled",
            "2026-10-14",
            "move",
            int(0),
            null.clone(),
            with("⏳ 2026-10-14", "⏳ 2026-10-15"),
        ),
        (
            "start removed",
            1,
            "start",
            "2026-10-13",
            "remove",
            null.clone(),
            null.clone(),
            with(" 🛫 2026-10-13", ""),
        ),
        (
            "priority",
            1,
            "priority",
            "high",
            "priority",
            string("low"),
            null.clone(),
            with("⏫", "🔽"),
        ),
        // The index gives the reminder the default time (09:00).
        (
            "reminder hour later",
            2,
            "reminder",
            "2026-10-15 09:00",
            "shift",
            int(0),
            int(60),
            with("⏰ 2026-10-15", "⏰ 2026-10-15 10:00"),
        ),
        (
            "reminder alarm",
            2,
            "reminder",
            "2026-10-15 09:00",
            "alarm",
            Value::Bool(true),
            null.clone(),
            with("⏰ 2026-10-15", "⏰! 2026-10-15"),
        ),
        (
            "rule",
            2,
            "recurrence",
            "every month",
            "recurrence",
            string("co tydzień"),
            null.clone(),
            with("🔁 every month", "🔁 every week"),
        ),
        (
            "reminder's block priority",
            2,
            "reminder",
            "2026-10-15 09:00",
            "blockPriority",
            string("highest"),
            null.clone(),
            with("🔁 every month\r\n", "🔁 every month 🔺\r\n"),
        ),
        (
            "value changed meanwhile",
            1,
            "due",
            "2026-10-17",
            "move",
            int(1),
            null.clone(),
            String::new(),
        ),
        (
            "gone",
            1,
            "recurrence",
            "every day",
            "remove",
            null.clone(),
            null.clone(),
            String::new(),
        ),
    ];
    for (name, line, kind, value, action, a, b, expected) in rows {
        let mut f = Fixture::with_file("Dom.md", page);
        f.actions.set_today("2026-10-15");
        let written =
            f.actions
                .edit_token("Dom.md", line, "Zamówić farbę", kind, value, action, &a, &b);
        if expected.is_empty() {
            assert!(!written, "{name}");
            assert_eq!(f.failures(), 1, "{name}");
            assert_eq!(f.file("Dom.md"), page, "{name}");
            continue;
        }
        assert!(written, "{name}");
        assert_eq!(f.file("Dom.md"), expected, "{name}");
        assert!(f.actions.undo(), "{name}");
        assert_eq!(f.file("Dom.md"), page, "{name}");
    }
}

#[test]
fn moved_token_edit() {
    let mut f = Fixture::with_file("Dom.md", "- nowy wpis\n- [ ] Zamówić farbę 📅 2026-10-16\n");
    f.actions.set_today("2026-10-15");
    // The view still has the task on line 0.
    assert!(f.actions.edit_token(
        "Dom.md",
        0,
        "Zamówić farbę",
        "due",
        "2026-10-16",
        "shift",
        &int(1),
        &int(0)
    ));
    assert_eq!(
        f.file("Dom.md"),
        "- nowy wpis\n- [ ] Zamówić farbę 📅 2026-10-17\n"
    );
}

// "Add date" (the quick date menu of Tasks): the token added to the task's first line (before its
// block id, CRLF kept), found again when the line moved, replaced, removed, undone.
#[test]
fn set_task_date() {
    let page = "- nowy wpis\r\n- [ ] Kupić żółty ser ^ser01\r\n  notatka\r\n";
    let mut f = Fixture::with_file("Zakupy.md", page);
    f.actions.set_today("2026-11-10");
    // The view still has the task on line 0.
    assert!(
        f.actions
            .set_task_date("Zakupy.md", 0, "Kupić żółty ser", "due", "2026-11-11")
    );
    assert_eq!(
        f.file("Zakupy.md"),
        "- nowy wpis\r\n- [ ] Kupić żółty ser 📅 2026-11-11 ^ser01\r\n  notatka\r\n"
    );
    assert!(f.actions.can_undo());
    assert!(f.actions.undo());
    assert_eq!(f.file("Zakupy.md"), page);

    assert!(f.actions.set_task_date(
        "Zakupy.md",
        1,
        "Kupić żółty ser",
        "scheduled",
        "2026-11-16 09:30"
    ));
    assert_eq!(
        f.file("Zakupy.md"),
        "- nowy wpis\r\n- [ ] Kupić żółty ser ⏳ 2026-11-16 09:30 ^ser01\r\n  notatka\r\n"
    );
    assert!(
        f.actions
            .set_task_date("Zakupy.md", 1, "Kupić żółty ser", "scheduled", "2026-11-17")
    );
    assert_eq!(
        f.file("Zakupy.md"),
        "- nowy wpis\r\n- [ ] Kupić żółty ser ⏳ 2026-11-17 ^ser01\r\n  notatka\r\n"
    );
    assert!(
        f.actions
            .set_task_date("Zakupy.md", 1, "Kupić żółty ser", "scheduled", "")
    );
    assert_eq!(f.file("Zakupy.md"), page);

    // Malformed requests write nothing; a task that is gone fails.
    assert!(
        !f.actions
            .set_task_date("Zakupy.md", 1, "Kupić żółty ser", "reminder", "2026-11-11")
    );
    assert!(
        !f.actions
            .set_task_date("Zakupy.md", 1, "Kupić żółty ser", "due", "jutro")
    );
    f.actions.take_events();
    assert!(
        !f.actions
            .set_task_date("Zakupy.md", 1, "Kupić mleko", "due", "2026-11-11")
    );
    assert_eq!(f.failures(), 1);
    assert_eq!(f.file("Zakupy.md"), page);
}

// "Delete" swiped on a Tasks row: the task's list item with its notes and subtasks and its line
// break (CRLF kept elsewhere), found again when the line moved; the last line takes the break
// before it; undone; a task that is gone or no list item fails and writes nothing.
#[test]
fn delete_task() {
    let mut f = Fixture::new();
    let page = "- nowy wpis\r\n- [ ] Kupić żółty ser ^ser01\r\n  notatka\r\n  - [ ] Sprawdzić cenę\r\n- [ ] Zostaje\r\n";
    f.editor.set_file("Zakupy.md", page);
    // The view still has the task on line 0.
    assert!(f.actions.delete_task("Zakupy.md", 0, "Kupić żółty ser"));
    assert_eq!(f.file("Zakupy.md"), "- nowy wpis\r\n- [ ] Zostaje\r\n");
    assert!(f.actions.can_undo());
    assert!(f.actions.undo());
    assert_eq!(f.file("Zakupy.md"), page);
    // A subtask alone: its parent and its notes stay.
    assert!(f.actions.delete_task("Zakupy.md", 3, "Sprawdzić cenę"));
    assert_eq!(
        f.file("Zakupy.md"),
        "- nowy wpis\r\n- [ ] Kupić żółty ser ^ser01\r\n  notatka\r\n- [ ] Zostaje\r\n"
    );
    assert!(f.actions.undo());

    // The last line without a break: the break before it goes ("\n" and "\r\n").
    f.editor.set_file("Koniec.md", "# Lista\n- [ ] Ostatnie");
    assert!(f.actions.delete_task("Koniec.md", 1, "Ostatnie"));
    assert_eq!(f.file("Koniec.md"), "# Lista");
    f.editor.set_file("Koniec.md", "# Lista\r\n- [ ] Ostatnie");
    assert!(f.actions.delete_task("Koniec.md", 1, "Ostatnie"));
    assert_eq!(f.file("Koniec.md"), "# Lista");
    // The only line: nothing is left.
    f.editor.set_file("Jedno.md", "- [ ] Jedyne");
    assert!(f.actions.delete_task("Jedno.md", 0, "Jedyne"));
    assert_eq!(f.file("Jedno.md"), "");
    // Its break "\n" in a file of "\n".
    f.editor
        .set_file("Dwa.md", "- [ ] Pierwsze\n- [ ] Drugie\n");
    assert!(f.actions.delete_task("Dwa.md", 0, "Pierwsze"));
    assert_eq!(f.file("Dwa.md"), "- [ ] Drugie\n");

    // Gone (another text), or a task that is no list item (a Logseq keyword paragraph): nothing.
    f.actions.take_events();
    assert!(!f.actions.delete_task("Zakupy.md", 1, "Kupić mleko"));
    assert_eq!(f.failures(), 1);
    assert_eq!(f.file("Zakupy.md"), page);
    f.editor.set_file("Akapit.md", "TODO Zadanie w akapicie\n");
    assert!(!f.actions.delete_task("Akapit.md", 0, "Zadanie w akapicie"));
    assert_eq!(f.file("Akapit.md"), "TODO Zadanie w akapicie\n");
    assert!(!f.actions.delete_task("Brak.md", 0, "Nic")); // a page that cannot be read
}

// "Add date" → "Pick a date…" switched to "Reminder" / "Alarm": a reminder appended to the task's
// first line (before its block id, CRLF kept), next to one it has; undone.
#[test]
fn add_task_reminder() {
    let page = "- nowy wpis\r\n- [ ] Odebrać paczkę ⏰ 2026-11-11 08:00 ^pak1\r\n  notatka\r\n";
    let mut f = Fixture::with_file("Poczta.md", page);
    f.actions.set_today("2026-11-10");
    assert!(f.actions.add_task_reminder(
        "Poczta.md",
        0,
        "Odebrać paczkę",
        "2026-11-12 17:30",
        true
    ));
    assert_eq!(
        f.file("Poczta.md"),
        "- nowy wpis\r\n- [ ] Odebrać paczkę ⏰ 2026-11-11 08:00 ⏰! 2026-11-12 17:30 ^pak1\r\n  notatka\r\n"
    );
    assert!(f.actions.undo());
    assert_eq!(f.file("Poczta.md"), page);
    assert!(f.actions.add_task_reminder(
        "Poczta.md",
        1,
        "Odebrać paczkę",
        "2026-11-12 17:30",
        false
    ));
    assert_eq!(
        f.file("Poczta.md"),
        "- nowy wpis\r\n- [ ] Odebrać paczkę ⏰ 2026-11-11 08:00 ⏰ 2026-11-12 17:30 ^pak1\r\n  notatka\r\n"
    );
    assert!(f.actions.undo());

    // No date, a task that is gone: nothing written.
    assert!(
        !f.actions
            .add_task_reminder("Poczta.md", 1, "Odebrać paczkę", "jutro", false)
    );
    f.actions.take_events();
    assert!(
        !f.actions
            .add_task_reminder("Poczta.md", 1, "Wysłać list", "2026-11-12 17:30", false)
    );
    assert_eq!(f.failures(), 1);
    assert_eq!(f.file("Poczta.md"), page);
}

#[test]
fn stale_line_with_an_equal_token() {
    // A line was added above (a sync); the index still has "Zapłacić rachunek" on line 1, which
    // now holds "Kupić chleb" with the same date: the task by its text is edited.
    let mut f = Fixture::with_file(
        "Dom.md",
        "- nowy wpis\n- [ ] Kupić chleb 📅 2026-10-20\n- [ ] Zapłacić rachunek 📅 2026-10-20\n",
    );
    f.actions.set_today("2026-10-15");
    assert!(f.actions.edit_token(
        "Dom.md",
        1,
        "Zapłacić rachunek",
        "due",
        "2026-10-20",
        "shift",
        &int(1),
        &int(0)
    ));
    assert_eq!(
        f.file("Dom.md"),
        "- nowy wpis\n- [ ] Kupić chleb 📅 2026-10-20\n- [ ] Zapłacić rachunek 📅 2026-10-21\n"
    );
    // A reminder of a plain bullet (no task with that text): its line.
    f.editor
        .set_file("Leki.md", "- Witaminy ⏰ 2026-10-16 08:00\n");
    assert!(f.actions.edit_token(
        "Leki.md",
        0,
        "Witaminy",
        "reminder",
        "2026-10-16 08:00",
        "alarm",
        &Value::Bool(true),
        &Value::Null
    ));
    assert_eq!(f.file("Leki.md"), "- Witaminy ⏰! 2026-10-16 08:00\n");
}

#[test]
fn token_menu_info() {
    // (name, page, kind, value, menu, rule, priority, logseq)
    type Row<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        bool,
        &'a str,
        &'a str,
        bool,
    );
    let rows: [Row; 7] = [
        // The index's rule is the whole token's text; the menu edits the rule at its start.
        (
            "rule with words after it",
            "- [ ] Zakupy 🔁 co tydzień kupić mleko\n",
            "recurrence",
            "co tydzień kupić mleko",
            true,
            "every week",
            "",
            false,
        ),
        (
            "reminder: the block's rule",
            "- [ ] Leki ⏰ 2026-10-20 09:00 🔁 co tydzień do mamy ⏫\n",
            "reminder",
            "2026-10-20 09:00",
            true,
            "every week",
            "high",
            false,
        ),
        (
            "logseq priority",
            "- TODO [#B] Raport 📅 2026-10-20\n",
            "priority",
            "medium",
            true,
            "",
            "medium",
            true,
        ),
        (
            "due of a logseq task",
            "- TODO [#A] Raport 📅 2026-10-20\n",
            "due",
            "2026-10-20",
            true,
            "",
            "high",
            true,
        ),
        // Logseq planning lines are no tokens the menus edit: no menu.
        (
            "SCHEDULED: line",
            "- TODO Raport\n  SCHEDULED: <2026-10-20 Tue .+1w>\n",
            "scheduled",
            "2026-10-20",
            false,
            "",
            "",
            false,
        ),
        (
            "value gone",
            "- [ ] Raport 📅 2026-10-21\n",
            "due",
            "2026-10-20",
            false,
            "",
            "",
            false,
        ),
        (
            "unknown kind",
            "- [ ] Raport 📅 2026-10-20\n",
            "journal",
            "2026-10-20",
            false,
            "",
            "",
            false,
        ),
    ];
    for (name, page, kind, value, menu, rule, priority, logseq) in rows {
        let mut f = Fixture::with_file("Dom.md", page);
        f.actions.set_today("2026-10-15");
        let info = f.actions.token_menu("Dom.md", 0, "Raport", kind, value);
        assert_eq!(info.is_some(), menu, "{name}");
        let Some(info) = info else { continue };
        assert_eq!(info.rule, rule, "{name}");
        assert_eq!(info.priority, priority, "{name}");
        assert_eq!(info.logseq, logseq, "{name}");
    }
}

#[test]
fn snooze_an_occurrence() {
    let page = "- Leki ⏰ 2026-10-10 08:00 🔁 every day\n";
    let mut f = Fixture::with_file("Dom.md", page);
    f.actions.set_today("2026-10-15");
    assert!(
        f.actions
            .snooze_reminder("Dom.md", 0, "", "2026-10-10 08:00", "2026-10-15 09:00")
    );
    assert_eq!(
        f.file("Dom.md"),
        "- Leki ⏰ 2026-10-10 08:00 🔁 every day\n\t- ⏰ 2026-10-15 09:00\n"
    );
    assert!(f.actions.undo());
    assert_eq!(f.file("Dom.md"), page);
    assert!(
        !f.actions
            .snooze_reminder("Dom.md", 0, "", "2026-10-10 08:00", "jutro")
    );
}

#[test]
fn snooze_finds_the_reminder_again() {
    // The calendar's menu on another date of "Lek" keeps line 3; whatever the file holds by the
    // time "An hour later" is chosen, only that reminder is snoozed.
    let lek = "- [ ] Lek 🔁 every day ⏰ 2026-10-27 09:00\n";
    let faktura = "- [ ] Faktura ⏰ 2026-10-28 15:00\n";
    let child = "\t- ⏰ 2026-10-29 10:00\n";
    let rows: [(&str, String, String); 5] = [
        (
            "on its line",
            format!("# Dom\n\n- x\n{lek}"),
            format!("# Dom\n\n- x\n{lek}{child}"),
        ),
        // A line was added above since the menu opened: line 3 is another task's one-off reminder.
        (
            "moved down, another reminder on the line",
            format!("# Dom\n\n- x\n{faktura}{lek}"),
            format!("# Dom\n\n- x\n{faktura}{lek}{child}"),
        ),
        (
            "on a continuation line",
            "# Dom\n\n- x\n- [ ] Lek 🔁 every day\n  ⏰ 2026-10-27 09:00\n".to_owned(),
            format!("# Dom\n\n- x\n- [ ] Lek 🔁 every day\n  ⏰ 2026-10-27 09:00\n{child}"),
        ),
        (
            "gone: the one-off of another task stays",
            format!("# Dom\n\n- x\n{faktura}"),
            String::new(),
        ),
        (
            "its time changed meanwhile",
            "# Dom\n\n- x\n- [ ] Lek 🔁 every day ⏰ 2026-10-27 08:30\n".to_owned(),
            String::new(),
        ),
    ];
    for (name, page, expected) in rows {
        let mut f = Fixture::with_file("Dom.md", &page);
        f.actions.set_today("2026-10-29");
        let ok =
            f.actions
                .snooze_reminder("Dom.md", 3, "Lek", "2026-10-27 09:00", "2026-10-29 10:00");
        assert_eq!(ok, !expected.is_empty(), "{name}");
        assert_eq!(
            f.file("Dom.md"),
            if expected.is_empty() {
                page.clone()
            } else {
                expected.clone()
            },
            "{name}"
        );
        assert_eq!(f.failures(), usize::from(expected.is_empty()), "{name}");
    }
}

#[test]
fn copied_links() {
    let f = Fixture::with_file("Projekty/Dom.md", "- x\n");
    assert_eq!(
        f.actions.link_text("tag:wa%C5%BCne%20sprawy", ""),
        "#[[ważne sprawy]]"
    );
    assert_eq!(f.actions.link_text("tag:dom", ""), "#dom");
    assert_eq!(
        f.actions.link_text("page:Dom#Plan", "Inne.md"),
        "[[Dom#Plan]]"
    );
    assert_eq!(
        f.actions.link_text("page:Nowa%20strona", ""),
        "[[Nowa strona]]"
    );
    assert_eq!(f.actions.link_text("block:abc", ""), "((abc))");
    assert_eq!(
        f.actions.link_text("ext:https://example.org", ""),
        "https://example.org"
    );
    assert_eq!(f.actions.link_text("date:1-2", ""), "");
}

#[test]
fn missing_links() {
    let rows: [(&str, &str, bool); 9] = [
        ("existing page", "page:Dom", false),
        ("existing page, heading", "page:Dom#Plan", false),
        (
            "existing page, Polish name",
            "page:Za%C5%BC%C3%B3%C5%82%C4%87",
            false,
        ),
        ("no such page", "page:Notatki%20z%20wyk%C5%82adu%205", true),
        ("no such page, heading", "page:Nowa%20strona#Plan", true),
        ("tag", "tag:wa%C5%BCne", false),
        ("block", "block:abc", false),
        ("address", "ext:https://example.org", false),
        ("unknown scheme", "date:1-2", false),
    ];
    for (name, url, missing) in rows {
        let f = Fixture::with_file("Projekty/Dom.md", "- x\n");
        f.editor.set_file("Zażółć.md", "- y\n");
        assert_eq!(f.actions.link_missing(url, "Zadania.md"), missing, "{name}");
    }
}

#[test]
fn recurring_completion() {
    let mut f = Fixture::with_file(
        "Dom.md",
        "- [ ] Podlać kwiaty 🔁 every week on Saturday 📅 2026-10-17\n",
    );
    f.actions.set_today("2026-10-15");
    assert!(f.actions.toggle_task("Dom.md", 0, "Podlać kwiaty"));
    let file = f.file("Dom.md");
    let lines: Vec<&str> = file.split('\n').collect();
    assert_eq!(
        lines[0],
        "- [ ] Podlać kwiaty 🔁 every week on Saturday 📅 2026-10-24"
    );
    assert!(lines[1].starts_with("- [x] Podlać kwiaty"));
    let status: Vec<String> = f
        .actions
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            ActionsEvent::TaskChanged { status, .. } => Some(status),
            _ => None,
        })
        .collect();
    assert_eq!(status[0], "done");
}

#[test]
fn append_block_to_page() {
    let mut f = Fixture::with_file("journals/2026-10-16.md", "# Piątek\r\n- \r\n");
    let line = f.actions.task_line("Kupić farbę", "2026-10-16");
    assert!(f.actions.append_block("journals/2026-10-16.md", &line));
    assert_eq!(
        f.file("journals/2026-10-16.md"),
        "# Piątek\r\n- [ ] Kupić farbę 📅 2026-10-16\r\n"
    );
    // A missing page is created.
    assert!(
        f.actions
            .append_block("journals/2026-10-17.md", "- Pierwszy wpis")
    );
    assert_eq!(f.file("journals/2026-10-17.md"), "- Pierwszy wpis\n");
    assert!(!f.actions.append_block("journals/2026-10-17.md", "   "));
    assert!(f.actions.can_undo());
}

#[test]
fn append_block_pure() {
    let rows: [(&str, &str, &str, &str); 9] = [
        ("empty page", "", "- a", "- a\n"),
        ("no final newline", "- x", "- a", "- x\n- a\n"),
        ("trailing blank lines", "- x\n\n\n", "- a", "- x\n- a\n"),
        ("template bullet", "## Plan\n- \n", "- a", "## Plan\n- a\n"),
        ("crlf kept", "- x\r\n", "- a", "- x\r\n- a\r\n"),
        (
            "continuation lines",
            "- x\n",
            "- a\nb\n c",
            "- x\n- a\n  b\n  c\n",
        ),
        (
            "paragraph block",
            "Tekst\n",
            "Akapit\ndalej",
            "Tekst\nAkapit\ndalej\n",
        ),
        ("only whitespace", "- x\n", "\n  \n", "- x\n"),
        (
            "diacritics",
            "- zażółć\n",
            "- gęślą jaźń",
            "- zażółć\n- gęślą jaźń\n",
        ),
    ];
    for (name, content, block, expected) in rows {
        assert_eq!(append_block(content, block), expected, "{name}");
    }
}

#[test]
fn lines() {
    let f = Fixture::new();
    assert_eq!(
        f.actions.task_line("  Kupić mleko \n i chleb ", ""),
        "- [ ] Kupić mleko i chleb"
    );
    assert_eq!(
        f.actions.task_line("- [ ] Już zadanie", "2026-10-16"),
        "- [ ] Już zadanie 📅 2026-10-16"
    );
    assert_eq!(f.actions.task_line("Bez daty", "bogus"), "- [ ] Bez daty");
    assert_eq!(
        f.actions
            .reminder_line("Zadzwonić do mamy", "2026-10-16 18:00", false, ""),
        "- Zadzwonić do mamy ⏰ 2026-10-16 18:00"
    );
    assert_eq!(
        f.actions
            .reminder_line("Pobudka", "2026-10-16 05:45", true, "every weekday"),
        "- Pobudka ⏰! 2026-10-16 05:45 🔁 every weekday"
    );
    // A date without a time takes the vault's default reminder time.
    assert_eq!(
        f.actions.reminder_line("Czynsz", "2026-11-10", false, ""),
        "- Czynsz ⏰ 2026-11-10 09:00"
    );
}

#[test]
fn quick_add() {
    // Thursday 15 October 2026, 10:00. (name, input, locale, line, kind, when)
    let rows: [(&str, &str, &str, &str, &str, &str); 8] = [
        (
            "tomorrow at 9 with a tag",
            "Zadzwonić do Ani jutro o 9 #praca",
            "pl",
            "- [ ] Zadzwonić do Ani #praca ⏰ 2026-10-16 09:00",
            "reminder",
            "jutro 09:00",
        ),
        (
            "weekday without time",
            "Oddać książkę w piątek",
            "pl",
            "- [ ] Oddać książkę 📅 2026-10-16",
            "due",
            "jutro",
        ),
        (
            "explicit date",
            "Przegląd auta 20.10",
            "pl",
            "- [ ] Przegląd auta 📅 2026-10-20",
            "due",
            "wt 20 paź",
        ),
        (
            "no date",
            "Kupić chleb",
            "pl",
            "- [ ] Kupić chleb",
            "task",
            "",
        ),
        (
            "past stays text",
            "Zapłacić za wczoraj",
            "pl",
            "- [ ] Zapłacić za wczoraj",
            "task",
            "",
        ),
        ("only a date", "jutro", "pl", "- [ ] jutro", "task", ""),
        (
            "typed checkbox",
            "- [ ] Podlać kwiaty pojutrze",
            "pl",
            "- [ ] Podlać kwiaty 📅 2026-10-17",
            "due",
            "sob 17 paź",
        ),
        (
            "english",
            "Call Ann tomorrow at 9am",
            "en",
            "- [ ] Call Ann ⏰ 2026-10-16 09:00",
            "reminder",
            "tomorrow 09:00",
        ),
    ];
    for (name, input, locale, line, kind, when) in rows {
        let mut f = Fixture::new();
        f.actions.set_now("2026-10-15 10:00");
        f.actions.set_locale(locale);
        let r = f.actions.parse_quick_add(input);
        assert!(r.ok, "{name}");
        assert_eq!(r.line, line, "{name}");
        assert_eq!(r.kind, kind, "{name}");
        assert_eq!(r.when, when, "{name}");
    }
}

#[test]
fn quick_add_empty() {
    let f = Fixture::new();
    assert!(!f.actions.parse_quick_add("   ").ok);
    assert!(!f.actions.parse_quick_add("- [ ] ").ok);
}

#[test]
fn open_links() {
    let mut f = Fixture::with_file("Projekty/Dom.md", "# Dom\n");
    let route = |f: &Fixture, key: &str| -> Value {
        f.editor
            .last_route()
            .expect("a route")
            .0
            .get(key)
            .cloned()
            .unwrap_or_default()
    };
    assert!(
        f.actions
            .open_link("page:Dom#%5Eabc123", "Zadania.md", false)
    );
    assert_eq!(route(&f, "view"), string("page"));
    assert_eq!(route(&f, "path"), string("Projekty/Dom.md"));
    assert_eq!(route(&f, "blockId"), string("abc123"));
    // A page that does not exist yet: the host resolves the target.
    assert!(
        f.actions
            .open_link("page:Nowa%20strona", "Zadania.md", false)
    );
    assert_eq!(route(&f, "target"), string("Nowa strona"));
    assert!(f.actions.open_link("tag:praca%2Fpilne", "", false));
    assert_eq!(route(&f, "view"), string("tag"));
    assert_eq!(route(&f, "tag"), string("praca/pilne"));
    assert!(f.actions.open_link("block:xyz789", "", false));
    assert_eq!(route(&f, "blockId"), string("xyz789"));
    assert!(!f.actions.open_link("javascript:alert(1)", "", false));
    assert!(!f.actions.open_link("nonsense", "", false));
}

// A path part of a link in Tasks and the calendar (part:, docs/SYNTAX.md §2 "Path parts").
#[test]
fn link_parts() {
    // (name, url, linkPartTarget, missing, linkText)
    let rows: [(&str, &str, &str, bool, &str); 5] = [
        ("a page", "part:1:Firma%2FAdam", "page", false, "[[Firma]]"),
        (
            "a folder",
            "part:1:Projekty%2FZa%C5%BC%C3%B3%C5%82%C4%87",
            "folder",
            false,
            "Projekty/",
        ),
        (
            "a new page",
            "part:1:Nowa%2FStrona",
            "new",
            true,
            "[[Nowa]]",
        ),
        ("malformed", "part:2:Firma%2FAdam", "", false, ""),
        ("a page link", "page:Firma", "", false, "[[Firma]]"),
    ];
    for (name, url, target, missing, text) in rows {
        let f = Fixture::with_file("Firma.md", "- firma\n");
        f.editor.set_file("Firma/Adam.md", "- Adam\n");
        f.editor
            .set_file("Projekty/Zażółć/Notatki.md", "- notatki\n");
        // (What the index's `resolveLinkPart` says: the fake computes none.)
        f.editor.set_link_part(
            "Firma/Adam",
            1,
            LinkPartTarget {
                kind: LinkPartTargetKind::Page,
                path: "Firma.md".into(),
                prefix: "Firma".into(),
            },
        );
        f.editor.set_link_part(
            "Projekty/Zażółć",
            1,
            LinkPartTarget {
                kind: LinkPartTargetKind::Folder,
                path: "Projekty".into(),
                prefix: "Projekty".into(),
            },
        );
        f.editor.set_link_part(
            "Nowa/Strona",
            1,
            LinkPartTarget {
                kind: LinkPartTargetKind::New,
                path: String::new(),
                prefix: "Nowa".into(),
            },
        );
        let from = "journals/2026-10-14.md";
        assert_eq!(f.actions.link_part_target(url, from), target, "{name}");
        assert_eq!(f.actions.link_missing(url, from), missing, "{name}");
        assert_eq!(f.actions.link_text(url, from), text, "{name}");
    }
}

#[test]
fn open_link_parts() {
    let mut f = Fixture::new();
    assert!(f.actions.open_link(
        "part:1:Firma%2FAdam%20co%C5%9Btam",
        "journals/2026-10-14.md",
        true
    ));
    assert_eq!(f.editor.navigation_count(), 1);
    let (route, new_pane) = f.editor.last_route().expect("a route");
    assert!(new_pane);
    assert_eq!(route["target"], string("Firma"));
    assert_eq!(route["linkTarget"], string("Firma/Adam cośtam"));
    assert_eq!(route["linkPart"], int(1));
    assert_eq!(route["from"], string("journals/2026-10-14.md"));
    assert!(!f.actions.open_link("part:0:Firma%2FAdam", "", false));
    assert!(!f.actions.open_link("part:1:Firma", "", false));
    assert_eq!(f.editor.navigation_count(), 1);
}

#[test]
fn plain_text_helper() {
    assert_eq!(
        plain_text("Zobacz [[Projekty/Dom#Plan|plan domu]] i [[Książki 2026]]"),
        "Zobacz plan domu i Książki 2026"
    );
    assert_eq!(
        plain_text("**Ważne** ==zaznaczone== `kod` [tekst](https://x.pl)"),
        "Ważne zaznaczone kod tekst"
    );
    assert_eq!(
        plain_text("  wiele    spacji\n i linii "),
        "wiele spacji i linii"
    );
}
