//! `tests/core/markdown/tst_markdown_taskdeps.cpp` (`taskdeps.h`): validIds (+ _data), generate,
//! setId (+ _data), dependencies (+ _data), progress (+ _data). Its `parse` function is in
//! `taskdeps_parse.rs`.

use jiff::tz::TimeZone;
use std::collections::BTreeSet;

use brulion_markdown::{
    SubtaskProgress, VaultConfig, add_task_dependency, generate_task_id, is_valid_task_id,
    parse_note, remove_task_dependency, set_task_id, subtask_progress,
};

#[test]
fn valid_ids() {
    let rows: &[(&str, &str, bool)] = &[
        ("plain", "abc123", true),
        ("dash and underscore", "a-b_C", true),
        ("empty", "", false),
        ("space", "a b", false),
        ("comma", "a,b", false),
        ("polish", "zażółć", false),
        ("emoji", "⛔", false),
    ];
    for &(name, id, valid) in rows {
        assert_eq!(is_valid_task_id(id), valid, "{name}");
    }
}

#[test]
fn generate() {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for _ in 0..50 {
        let id = generate_task_id(|c| seen.contains(c));
        assert_eq!(id.len(), 6);
        assert!(is_valid_task_id(&id));
        assert_eq!(id, id.to_lowercase());
        assert!(!seen.contains(&id));
        seen.insert(id);
    }
    // Everything of six characters taken: longer ids.
    let mut calls = 0;
    let longer = generate_task_id(|c| {
        calls += 1;
        c.len() == 6
    });
    assert_eq!(longer.len(), 7);
    assert!(calls > 100);
}

#[test]
fn set_id() {
    let rows: &[(&str, &str, usize, &str, &str)] = &[
        (
            "before the first token",
            "- [ ] Kupić mleko ⏫ 📅 2026-11-05\n",
            0,
            "abc123",
            "- [ ] Kupić mleko 🆔 abc123 ⏫ 📅 2026-11-05\n",
        ),
        (
            "at the end, before a block id",
            "- [ ] Kupić mleko  ^blok1\n",
            0,
            "abc123",
            "- [ ] Kupić mleko 🆔 abc123  ^blok1\n",
        ),
        ("no tokens", "- [ ] żółw\n", 0, "x", "- [ ] żółw 🆔 x\n"),
        (
            "before ⛔",
            "- [ ] a ⛔ q 📅 2026-11-05\n",
            0,
            "x",
            "- [ ] a 🆔 x ⛔ q 📅 2026-11-05\n",
        ),
        (
            "replaced",
            "- [ ] a 🆔 old ⏫\n",
            0,
            "new1",
            "- [ ] a 🆔 new1 ⏫\n",
        ),
        ("removed", "- [ ] a 🆔 old ⏫\n", 0, "", "- [ ] a ⏫\n"),
        (
            "logseq priority stays first",
            "- TODO [#A] zadanie\n",
            0,
            "x",
            "- TODO [#A] zadanie 🆔 x\n",
        ),
        (
            "token in code is no token",
            "- [ ] a `📅 2026-11-05`\n",
            0,
            "x",
            "- [ ] a `📅 2026-11-05` 🆔 x\n",
        ),
        (
            "any line of the item, CRLF",
            "- [ ] a\r\n  opis\r\n- [ ] b\r\n",
            1,
            "x",
            "- [ ] a 🆔 x\r\n  opis\r\n- [ ] b\r\n",
        ),
        ("invalid id", "- [ ] a\n", 0, "z ę", "- [ ] a\n"),
        ("no task", "- a\n", 0, "x", "- a\n"),
        ("same id", "- [ ] a 🆔 x\n", 0, "x", "- [ ] a 🆔 x\n"),
    ];
    for &(name, content, line, id, expected) in rows {
        assert_eq!(set_task_id(content, line, id), expected, "{name}");
    }
}

#[test]
fn dependencies() {
    let rows: &[(&str, &str, &str, &str, &str, &str)] = &[
        (
            "after the id",
            "- [ ] a 🆔 me ⏫ 📅 2026-11-05\n",
            "dep1",
            "- [ ] a 🆔 me ⛔ dep1 ⏫ 📅 2026-11-05\n",
            "dep1",
            "- [ ] a 🆔 me ⏫ 📅 2026-11-05\n",
        ),
        (
            "without an id: before the tokens",
            "- [ ] a 🔁 every day 📅 2026-11-05\n",
            "dep1",
            "- [ ] a ⛔ dep1 🔁 every day 📅 2026-11-05\n",
            "dep1",
            "- [ ] a 🔁 every day 📅 2026-11-05\n",
        ),
        (
            "appended to the list",
            "- [ ] a ⛔ x,y\n",
            "z",
            "- [ ] a ⛔ x,y,z\n",
            "y",
            "- [ ] a ⛔ x,z\n",
        ),
        (
            "already listed",
            "- [ ] a ⛔ x, y\n",
            "y",
            "- [ ] a ⛔ x, y\n",
            "q",
            "- [ ] a ⛔ x, y\n",
        ),
        (
            "plain end",
            "- [ ] Łąka\n",
            "k",
            "- [ ] Łąka ⛔ k\n",
            "k",
            "- [ ] Łąka\n",
        ),
        (
            "removed from every token",
            "- [ ] a ⛔ x ⛔ y,x\n",
            "y",
            "- [ ] a ⛔ x ⛔ y,x\n",
            "x",
            "- [ ] a ⛔ y\n",
        ),
        (
            "invalid id",
            "- [ ] a\n",
            "a,b",
            "- [ ] a\n",
            "a,b",
            "- [ ] a\n",
        ),
    ];
    for &(name, content, add, added, remove, removed) in rows {
        let a = add_task_dependency(content, 0, add);
        assert_eq!(a, added, "{name}");
        assert_eq!(remove_task_dependency(&a, 0, remove), removed, "{name}");
        // What was written reads back.
        if a != content {
            let note = parse_note("a.md", &a, &VaultConfig::default(), &TimeZone::UTC);
            assert!(note.tasks[0].depends_on.iter().any(|d| d == add), "{name}");
        }
    }
}

#[test]
fn progress() {
    let tree = "- [ ] projekt\n\
                \x20 - [x] jeden\n\
                \x20 - [ ] dwa\n\
                \x20   - [x] dwa a\n\
                \x20   - [-] dwa b (anulowane)\n\
                \x20 - notatka bez zadania\n\
                \x20   - [/] pod notatką\n\
                - [ ] inne\n";
    let rows: &[(&str, &str, usize, usize, usize)] = &[
        ("nested, cancelled left out", tree, 0, 2, 4),
        ("a subtask with subtasks", tree, 2, 1, 1),
        ("no subtasks", tree, 7, 0, 0),
        ("only cancelled", "- [ ] a\n  - [-] b\n", 0, 0, 0),
        ("logseq", "- TODO a\n\t- DONE b\n\t- LATER c\n", 0, 1, 2),
        ("out of range", "- [ ] a\n", 5, 0, 0),
    ];
    for &(name, content, block, done, total) in rows {
        let note = parse_note("a.md", content, &VaultConfig::default(), &TimeZone::UTC);
        assert_eq!(
            subtask_progress(&note, block),
            SubtaskProgress { done, total },
            "{name}"
        );
    }
}
