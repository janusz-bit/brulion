//! `VaultIndex::task_dependency_overview`: the dependency state of every task, worked out once for
//! the whole list (docs/SYNTAX.md §5 "Dependencies"): blocked, blocking, missing ids and cycles,
//! also for ids written twice, ids of another note, done and cancelled tasks, ids with Polish
//! letters, and chains and rings of thousands of tasks.

mod common;

use std::time::{Duration, Instant};

use brulion_index::*;

const A: &str = "A.md";
const B: &str = "Sub/B.md";

/// The overview entry of the task with `text`.
fn info_of(index: &VaultIndex, text: &str) -> TaskDependencyInfo {
    let tasks = index.tasks();
    let at = tasks
        .iter()
        .position(|t| t.task.text == text)
        .unwrap_or_else(|| panic!("no task {text:?}"));
    listed(index).swap_remove(at)
}

/// The state of every task of the list, in its order.
fn listed(index: &VaultIndex) -> Vec<TaskDependencyInfo> {
    index.task_dependency_overview().listed().cloned().collect()
}

fn flags(index: &VaultIndex, text: &str) -> (bool, usize, bool, bool) {
    let i = info_of(index, text);
    (i.blocked, i.blocking, i.missing, i.cycle)
}

fn fill(index: &mut VaultIndex) {
    index.update(
        A,
        "- [ ] Fundament 🆔 fund\n\
         - [ ] Ściany 🆔 sciany ⛔ fund\n\
         - [ ] Dach ⛔ fund,sciany\n\
         - [x] Projekt 🆔 proj\n\
         - [ ] Pozwolenie ⛔ proj\n\
         - [-] Anulowane 🆔 anul\n\
         - [ ] Po anulowanym ⛔ anul\n\
         - [ ] Nieznane ⛔ nikt\n\
         - [x] Zrobione, a czeka ⛔ fund,nikt\n",
    );
    index.update(
        B,
        "- [ ] Żwir ⛔ fund\n\
         - [ ] Kura 🆔 kura ⛔ jajko\n\
         - [ ] Jajko 🆔 jajko ⛔ kura\n\
         - [ ] Sam 🆔 sam ⛔ sam\n\
         - [ ] Dwa 🆔 dwa\n\
         - [x] Dwa, zrobione 🆔 dwa\n\
         - [ ] Czeka na dwa ⛔ dwa\n\
         - [x] Dwa i dwa 🆔 zdwa\n\
         - [x] Dwa i dwa bis 🆔 zdwa\n\
         - [ ] Czeka na zrobione dwa ⛔ zdwa\n",
    );
}

#[test]
fn every_task_has_an_entry_in_the_order_of_the_list() {
    let mut index = VaultIndex::default();
    fill(&mut index);
    assert_eq!(listed(&index).len(), index.tasks().len());
    assert!(listed(&VaultIndex::default()).is_empty());
}

#[test]
fn blocked_blocking_missing_and_cycle() {
    // (text, blocked, blocking, missing, cycle)
    let rows: &[(&str, bool, usize, bool, bool)] = &[
        // Three open tasks wait for it: the walls, the roof, and the gravel of another note.
        ("Fundament", false, 3, false, false),
        ("Ściany", true, 1, false, false),
        ("Dach", true, 0, false, false),
        // Done, cancelled: they block nothing and nothing waits any more.
        ("Projekt", false, 0, false, false),
        ("Pozwolenie", false, 0, false, false),
        ("Anulowane", false, 0, false, false),
        ("Po anulowanym", false, 0, false, false),
        ("Nieznane", false, 0, true, false),
        // A done task is not blocked and flags nothing, though its ids are as they are.
        ("Zrobione, a czeka", false, 0, false, false),
        ("Żwir", true, 0, false, false),
        ("Kura", true, 1, false, true),
        ("Jajko", true, 1, false, true),
        // Waits for itself: blocks nothing, nothing waits for it, but it is flagged.
        ("Sam", false, 0, false, true),
        // An id written twice: one is open, so it blocks.
        ("Czeka na dwa", true, 0, false, false),
        ("Dwa", false, 1, false, false),
        ("Czeka na zrobione dwa", false, 0, false, false),
    ];
    let mut index = VaultIndex::default();
    fill(&mut index);
    for &(text, blocked, blocking, missing, cycle) in rows {
        assert_eq!(
            flags(&index, text),
            (blocked, blocking, missing, cycle),
            "{text}"
        );
    }
}

#[test]
fn the_overview_agrees_with_the_single_task_answers_for_open_tasks() {
    // (A task that is done or cancelled is flagged by the C++ index's own search in
    // `task_dependencies`, `qt_oracle_vault`; the overview flags nothing on one.)
    let mut index = VaultIndex::default();
    fill(&mut index);
    let overview = listed(&index);
    for (at, t) in index.tasks().iter().enumerate() {
        if matches!(
            t.task.status,
            brulion_markdown::TaskStatus::Done | brulion_markdown::TaskStatus::Cancelled
        ) {
            continue;
        }
        let one = index.task_dependencies(&t.path, t.block);
        let text = &t.task.text;
        assert_eq!(overview[at].blocked, one.blocked, "{text}: blocked");
        assert_eq!(overview[at].missing, one.missing, "{text}: missing");
        assert_eq!(overview[at].cycle, one.cycle, "{text}: cycle");
        assert_eq!(
            overview[at].blocking > 0,
            index.is_task_blocking(&t.path, t.block),
            "{text}: blocking"
        );
        // (The single answer keeps the entry of an own id that nothing else carries.)
        let shown = one
            .depends_on
            .iter()
            .filter(|d| !(d.tasks.is_empty() && index.has_task_id(&d.id)))
            .count();
        assert_eq!(overview[at].depends_on.len(), shown, "{text}: ids");
    }
}

#[test]
fn each_id_says_what_it_waits_for() {
    let mut index = VaultIndex::default();
    fill(&mut index);
    let text_of = |link: &DependencyLink| link.task.as_ref().map(|t| t.task.text.clone());

    let roof = info_of(&index, "Dach");
    let states: Vec<_> = roof
        .depends_on
        .iter()
        .map(|l| (l.id.as_str(), l.state))
        .collect();
    assert_eq!(
        states,
        [
            ("fund", DependencyState::Open),
            ("sciany", DependencyState::Open)
        ]
    );
    assert_eq!(text_of(&roof.depends_on[0]).as_deref(), Some("Fundament"));
    assert_eq!(text_of(&roof.depends_on[1]).as_deref(), Some("Ściany"));

    let permit = info_of(&index, "Pozwolenie");
    assert_eq!(permit.depends_on[0].state, DependencyState::Closed);
    assert_eq!(text_of(&permit.depends_on[0]).as_deref(), Some("Projekt"));

    let unknown = info_of(&index, "Nieznane");
    assert_eq!(unknown.depends_on[0].state, DependencyState::Missing);
    assert_eq!(unknown.depends_on[0].task, None);

    // The open one of two carriers of an id is the one shown, whichever comes first.
    let waiting = info_of(&index, "Czeka na dwa");
    assert_eq!(waiting.depends_on[0].state, DependencyState::Open);
    assert_eq!(text_of(&waiting.depends_on[0]).as_deref(), Some("Dwa"));

    // A task that waits for its own id, which nothing else carries: no `⛔` entry (there is no
    // other task to show, and a "closed" one would call the open task finished); the cycle flag
    // says it.
    let own = info_of(&index, "Sam");
    assert!(own.depends_on.is_empty(), "{own:?}");
    assert!(own.cycle);

    // A done task still shows its ids (the chip is red only while an open task is waited for).
    let done = info_of(&index, "Zrobione, a czeka");
    assert_eq!(done.depends_on[0].state, DependencyState::Open);
    assert_eq!(done.depends_on[1].state, DependencyState::Missing);
}

#[test]
fn a_task_never_counts_itself_when_its_id_is_written_twice() {
    // `🆔 x ⛔ x` twice over: each waits for itself and for the other one.
    let mut index = VaultIndex::default();
    index.update(A, "- [ ] Jeden 🆔 x ⛔ x\n- [ ] Drugi 🆔 x ⛔ x\n");
    for text in ["Jeden", "Drugi"] {
        assert_eq!(flags(&index, text), (true, 1, false, true), "{text}");
    }
    // The other one done: only the own id is left.
    index.update(A, "- [ ] Jeden 🆔 x ⛔ x\n- [x] Drugi 🆔 x ⛔ x\n");
    assert_eq!(flags(&index, "Jeden"), (false, 0, false, true));
}

#[test]
fn a_cycle_is_broken_by_a_done_or_cancelled_task_and_closes_again_when_reopened() {
    let mut index = VaultIndex::default();
    index.update(
        A,
        "- [ ] A 🆔 a ⛔ b\n- [ ] B 🆔 b ⛔ c\n- [ ] C 🆔 c ⛔ a\n- [ ] D ⛔ a\n",
    );
    assert_eq!(flags(&index, "A"), (true, 2, false, true));
    assert_eq!(flags(&index, "B"), (true, 1, false, true));
    assert_eq!(flags(&index, "C"), (true, 1, false, true));
    // D waits for a cycle but is not on it.
    assert_eq!(flags(&index, "D"), (true, 0, false, false));

    index.update(
        A,
        "- [ ] A 🆔 a ⛔ b\n- [x] B 🆔 b ⛔ c\n- [ ] C 🆔 c ⛔ a\n- [ ] D ⛔ a\n",
    );
    for text in ["A", "C"] {
        assert!(
            !info_of(&index, text).cycle,
            "{text} is no longer on a cycle"
        );
    }
    assert!(!info_of(&index, "A").blocked, "its blocker is done");
    assert!(info_of(&index, "C").blocked);

    index.update(
        A,
        "- [ ] A 🆔 a ⛔ b\n- [-] B 🆔 b ⛔ c\n- [ ] C 🆔 c ⛔ a\n- [ ] D ⛔ a\n",
    );
    assert!(!info_of(&index, "A").cycle && !info_of(&index, "C").cycle);

    index.update(
        A,
        "- [ ] A 🆔 a ⛔ b\n- [ ] B 🆔 b ⛔ c\n- [ ] C 🆔 c ⛔ a\n- [ ] D ⛔ a\n",
    );
    assert!(info_of(&index, "B").cycle, "reopened: a cycle again");
}

#[test]
fn a_cycle_through_two_notes_is_found() {
    let mut index = VaultIndex::default();
    index.update(A, "- [ ] Kura 🆔 kura ⛔ jajko\n");
    index.update(B, "- [ ] Jajko 🆔 jajko ⛔ kura\n");
    assert!(info_of(&index, "Kura").cycle && info_of(&index, "Jajko").cycle);
    index.remove(B);
    let kura = info_of(&index, "Kura");
    assert!(!kura.cycle && kura.missing && !kura.blocked, "{kura:?}");
}

#[test]
fn ids_stop_at_the_first_letter_that_is_not_ascii() {
    // docs/SYNTAX.md: `[A-Za-z0-9_-]` only, so `zażółć` is the id `za` followed by text.
    let mut index = VaultIndex::default();
    index.update(
        A,
        "- [ ] Gęś 🆔 zażółć\n- [ ] Czeka ⛔ za\n- [ ] Czeka na gęś ⛔ zażółć\n",
    );
    assert_eq!(index.tasks()[0].task.id, "za");
    assert!(info_of(&index, "Czeka").blocked);
    // The rest of the word is text: it stays in the task's description.
    assert!(info_of(&index, "Czeka na gęśżółć").blocked);
    assert!(!info_of(&index, "Czeka").missing);
    // Ids are case-sensitive.
    index.update(A, "- [ ] Gęś 🆔 Abc\n- [ ] Czeka ⛔ abc\n");
    let waiting = info_of(&index, "Czeka");
    assert!(waiting.missing && !waiting.blocked);
}

#[test]
fn a_chain_of_five_thousand_tasks_is_one_walk() {
    let n = 5000;
    let mut text = String::new();
    for i in 0..n {
        if i == 0 {
            text.push_str(&format!("- [ ] Zadanie {i} 🆔 t{i}\n"));
        } else {
            text.push_str(&format!("- [ ] Zadanie {i} 🆔 t{i} ⛔ t{}\n", i - 1));
        }
    }
    let mut index = VaultIndex::default();
    index.update(A, &text);
    let began = Instant::now();
    let overview = listed(&index);
    let took = began.elapsed();
    assert_eq!(overview.len(), n);
    assert!(!overview[0].blocked && overview[0].blocking == 1);
    assert!(
        overview[1..]
            .iter()
            .all(|i| i.blocked && !i.cycle && !i.missing)
    );
    assert!(overview[..n - 1].iter().all(|i| i.blocking == 1));
    assert_eq!(overview[n - 1].blocking, 0);
    assert!(
        took < Duration::from_secs(5),
        "one walk over 5000 tasks took {took:?}"
    );

    // Closing the root of the chain at its other end: the ring of 5000 is a cycle, all in one go.
    let mut ring = text.replace("🆔 t0\n", &format!("🆔 t0 ⛔ t{}\n", n - 1));
    ring.push('\n');
    index.update(A, &ring);
    let overview = listed(&index);
    assert!(
        overview.iter().all(|i| i.cycle && i.blocked),
        "a ring of {n} tasks"
    );
    assert!(overview.iter().all(|i| i.blocking == 1));
}

#[test]
fn an_id_carried_by_thousands_of_tasks_stays_linear() {
    let n = 3000;
    let mut text = String::new();
    for i in 0..n {
        text.push_str(&format!("- [ ] Nosi {i} 🆔 wspolny\n"));
    }
    for i in 0..n {
        text.push_str(&format!("- [ ] Czeka {i} ⛔ wspolny\n"));
    }
    let mut index = VaultIndex::default();
    index.update(A, &text);
    let began = Instant::now();
    let overview = listed(&index);
    assert!(began.elapsed() < Duration::from_secs(5));
    assert!(
        overview[..n]
            .iter()
            .all(|i| !i.blocked && i.blocking == n && !i.cycle)
    );
    assert!(overview[n..].iter().all(|i| i.blocked && !i.cycle));
}

/// What `brulion-cli task list` does: ask for the dependencies of every task, one after the other.
/// A chain of five thousand tasks in one note took minutes before the answer was kept.
#[test]
fn asking_task_by_task_costs_one_walk_over_a_chain() {
    let n = 5000;
    let mut text = String::from("- [ ] Zadanie 0 🆔 t0\n");
    for i in 1..n {
        text.push_str(&format!("- [ ] Zadanie {i} 🆔 t{i} ⛔ t{}\n", i - 1));
    }
    let mut index = VaultIndex::default();
    index.update(A, &text);
    let began = Instant::now();
    let mut blocked = 0;
    for t in index.tasks().iter() {
        let deps = index.task_dependencies(&t.path, t.block);
        assert!(!deps.cycle && !deps.missing);
        blocked += usize::from(deps.blocked);
    }
    let took = began.elapsed();
    assert_eq!(blocked, n - 1);
    assert!(
        took < Duration::from_secs(20),
        "task by task over {n} chained tasks took {took:?}"
    );
}

#[test]
fn the_kept_overview_follows_every_change_of_a_note() {
    let mut index = VaultIndex::default();
    index.update(A, "- [ ] Jeden 🆔 a ⛔ b\n");
    index.update(B, "- [ ] Dwa 🆔 b ⛔ a\n");
    let before = index.task_dependency_overview();
    assert!(before.listed().all(|i| i.cycle));
    // The same answer, the same allocation, until a note changes.
    assert!(std::sync::Arc::ptr_eq(
        &before,
        &index.task_dependency_overview()
    ));
    index.update(B, "- [x] Dwa 🆔 b ⛔ a\n");
    let after = index.task_dependency_overview();
    assert!(after.listed().all(|i| !i.cycle), "{after:?}");
    index.update(B, "- [ ] Dwa 🆔 b ⛔ a\n");
    assert!(index.task_dependency_overview().listed().all(|i| i.cycle));
    index.remove(B);
    assert!(!index.task_dependencies(A, 0).cycle);
}

#[test]
fn tasks_of_a_note_the_list_leaves_out_still_block_and_are_waited_for() {
    // `tasks:: ignore` (docs/SYNTAX.md §5 "Ignoring a page's tasks"): not in the list, but their
    // ids are carried and their `⛔` count, as `task_dependencies` has always answered.
    let mut index = VaultIndex::default();
    index.update(A, "tasks:: ignore\n\n- [ ] Ukryte 🆔 sekret ⛔ jawne\n");
    index.update(B, "- [ ] Jawne 🆔 jawne\n- [ ] Czeka na ukryte ⛔ sekret\n");
    assert_eq!(
        index.tasks().len(),
        2,
        "the ignored note's task is not listed"
    );
    let waiting = info_of(&index, "Czeka na ukryte");
    assert!(waiting.blocked && !waiting.missing, "{waiting:?}");
    assert_eq!(
        waiting.depends_on[0].task.as_ref().unwrap().task.text,
        "Ukryte"
    );
    // The ignored task blocks the one it waits for, and it has a state of its own to ask for.
    assert_eq!(info_of(&index, "Jawne").blocking, 1);
    let hidden = index.task_dependency_overview().get(A, 1).cloned().unwrap();
    assert!(hidden.blocked);
    // On a cycle through the ignored note.
    index.update(
        B,
        "- [ ] Jawne 🆔 jawne ⛔ sekret\n- [ ] Czeka na ukryte ⛔ sekret\n",
    );
    assert!(info_of(&index, "Jawne").cycle);
    assert!(index.task_dependency_overview().get(A, 1).unwrap().cycle);
    assert!(index.task_dependencies(A, 1).cycle);
}

#[test]
fn a_tasks_own_id_is_left_out_only_when_no_other_task_carries_it() {
    let mut index = VaultIndex::default();
    index.update(
        A,
        "- [x] Zrobiony 🆔 a ⛔ a\n\
         - [ ] Mieszany 🆔 b ⛔ b,c\n\
         - [x] Cel 🆔 c\n\
         - [ ] Para 🆔 d ⛔ d\n\
         - [x] Druga 🆔 d\n",
    );
    assert!(info_of(&index, "Zrobiony").depends_on.is_empty());
    let ids = |text: &str| {
        info_of(&index, text)
            .depends_on
            .iter()
            .map(|l| (l.id.clone(), l.state))
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("Mieszany"), [("c".to_owned(), DependencyState::Closed)]);
    assert_eq!(ids("Para"), [("d".to_owned(), DependencyState::Closed)]);
}
