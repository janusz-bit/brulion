//! Regression tests for Habits (#1062):
//! 1. Definitions whose names carry a tag, a wikilink, a checkbox/task keyword, or an alternative
//!    list marker (`- Bieg #zdrowie`, `- [[Bieg]]`, `- [ ] Bieg`, `+ Bieg`, Polish equivalents,
//!    `+ [ ] Żółw`, `- [x] Żółw`, `- TODO Żółw`, `1. Żółw`, `- [[Katalog/Żółw|Żółw]]`) are
//!    recognized as the same habit when re-added by plain name, never append a duplicate, keep
//!    clean journal check lines, and match `brulion-cli habit list`.
//! 2. False-positive contexts (HTML comments, table cells, mid-sentence/inline prose, code inside
//!    list items or quotes, and lines directly below a heading, plus `%% ... %%` comments and
//!    `$$ ... $$` formulas) are ignored just like `brulion-cli habit list`.

mod habit_harness;

use brulion_app_shell::{HabitScheduleKind, HabitsToggleResult};
use habit_harness::*;
use serde_json::json;

fn count_habit_props(text: &str) -> usize {
    text.matches("habit::").count() + text.matches("nawyk::").count()
}

#[test]
fn decorated_definitions_match_plain_name_for_checks_and_readd_without_duplicates() {
    let cases = [
        ("- Bieg #zdrowie\n  habit:: codziennie\n", "Bieg"),
        ("- [[Bieg]]\n  habit:: codziennie\n", "Bieg"),
        ("- [ ] Bieg\n  habit:: codziennie\n", "Bieg"),
        ("+ Bieg\n  habit:: codziennie\n", "Bieg"),
        ("- Żółw #zdrowie\n  habit:: codziennie\n", "Żółw"),
        ("- [[Żółw]]\n  habit:: codziennie\n", "Żółw"),
        ("- [ ] Żółw\n  habit:: codziennie\n", "Żółw"),
        ("+ Żółw\n  habit:: codziennie\n", "Żółw"),
        ("+ [ ] Żółw\n  habit:: codziennie\n", "Żółw"),
        ("- [x] Żółw\n  habit:: codziennie\n", "Żółw"),
        ("- TODO Żółw\n  habit:: codziennie\n", "Żółw"),
        ("1. Żółw\n   habit:: codziennie\n", "Żółw"),
        ("- [[Katalog/Żółw|Żółw]]\n  habit:: codziennie\n", "Żółw"),
    ];

    for (definition, plain_name) in cases {
        let check_line = format!("- [x] {plain_name} #nawyk\n");
        let files = [
            ("Nawyki.md", definition),
            ("journals/2026-12-21.md", check_line.as_str()),
        ];
        let (mut shell, fs) = notebook(&files);

        // 1. Journal check parity with `brulion-cli habit list`.
        let initial = only_habit(&mut shell);
        assert_eq!(initial.name, plain_name, "def={definition:?}");
        assert_eq!(
            initial.completed_dates,
            ["2026-12-21"],
            "def={definition:?}"
        );
        agrees(&format!("initial {definition:?}"), &mut shell, &files, "pl");

        // 2. Logging today produces a clean check line (never `- [x] [ ] ...` or `- [x] + ...`).
        log(&mut shell, plain_name, "2026-12-22", "done");
        let written_day = note(&fs, "journals/2026-12-22.md");
        assert!(
            !written_day.contains("- [x] [ ]")
                && !written_day.contains("- [x] [x]")
                && !written_day.contains("- [x] + ")
                && !written_day.contains("- [x] TODO ")
                && !written_day.contains("- [x] 1. "),
            "dirty check line written for {definition:?}: {written_day:?}"
        );
        assert!(
            written_day.contains(plain_name),
            "check line missing {plain_name:?} for {definition:?}: {written_day:?}"
        );

        // 3. Re-adding while active does NOT append a duplicate definition.
        let before_active_readd = note(&fs, "Nawyki.md");
        rpc(
            &mut shell,
            "habits.create",
            json!({
                "name": plain_name,
                "scheduleKind": "daily",
                "writeToMarkdown": true,
            }),
        );
        assert_eq!(
            count_habit_props(&note(&fs, "Nawyki.md")),
            1,
            "active re-add appended duplicate for {definition:?}:\n{}",
            note(&fs, "Nawyki.md")
        );
        assert_eq!(
            note(&fs, "Nawyki.md"),
            before_active_readd,
            "active re-add should not alter {definition:?}"
        );

        // 4. Delete + re-add by plain name updates the single existing definition in place.
        let (mut shell, fs) = notebook(&files);
        let id = only_habit(&mut shell).id;
        delete(&mut shell, &id);
        let readded: HabitsToggleResult = serde_json::from_value(rpc(
            &mut shell,
            "habits.create",
            json!({
                "name": plain_name,
                "scheduleKind": "weekdays",
                "weekdays": [2, 4],
                "writeToMarkdown": true,
            }),
        ))
        .unwrap();
        assert_eq!(readded.habit.name, plain_name, "def={definition:?}");
        assert_eq!(
            readded.habit.schedule_kind,
            HabitScheduleKind::Weekdays,
            "def={definition:?}"
        );
        assert_eq!(readded.habit.weekdays, vec![2, 4], "def={definition:?}");
        assert_eq!(
            readded.habit.completed_dates,
            ["2026-12-21"],
            "def={definition:?}"
        );
        let after_readd = note(&fs, "Nawyki.md");
        assert_eq!(
            count_habit_props(&after_readd),
            1,
            "delete+re-add appended duplicate for {definition:?}:\n{after_readd}"
        );
        assert!(
            after_readd.contains("wt, czw"),
            "delete+re-add did not update schedule in place for {definition:?}:\n{after_readd}"
        );

        // Subsequent note edit is followed.
        let edited = after_readd.replace("wt, czw", "co 2 dni");
        put(&fs, "Nawyki.md", &edited);
        reopen(&mut shell);
        let after_edit = only_habit(&mut shell);
        assert_eq!(
            after_edit.schedule_kind,
            HabitScheduleKind::EveryNDays,
            "def={definition:?}"
        );
        assert_eq!(after_edit.schedule_interval, Some(2), "def={definition:?}");
    }
}

#[test]
fn non_definition_contexts_are_ignored_like_cli_and_left_untouched_on_add() {
    let cases = [
        (
            "html-comment-top",
            "<!--\n- Żółw ąćęłńóśźż\n  habit:: codziennie\n-->\n",
            true,
        ),
        (
            // `brulion-markdown` `structure.rs` does not mask `<!-- ... -->` across nested child
            // list items, so `brulion-cli habit list` still parses this block while the view
            // masks `html_comment_ranges` and ignores it as required by #1062.
            "html-comment-nested",
            "- Zimą\n  <!--\n  - Żółw ąćęłńóśźż\n    habit:: codziennie\n  -->\n",
            false,
        ),
        (
            "html-comment-property",
            "- Żółw ąćęłńóśźż\n  <!--\n  habit:: codziennie\n  -->\n",
            true,
        ),
        (
            "obsidian-comment",
            "%%\n- Żółw ąćęłńóśźż\n  habit:: codziennie\n%%\n",
            true,
        ),
        (
            "table-cell",
            "| Nawyk | Zapis |\n| --- | --- |\n| Żółw ąćęłńóśźż | habit:: codziennie |\n",
            true,
        ),
        (
            "sentence-in-list",
            "- Żółw ąćęłńóśźż habit:: codziennie to tylko przykład.\n",
            true,
        ),
        (
            "sentence-plain",
            "To zdanie ma habit:: codziennie w środku.\n",
            true,
        ),
        (
            "inline-brackets",
            "- Żółw ąćęłńóśźż [habit:: codziennie]\n",
            true,
        ),
        (
            "inline-bullet",
            "- Żółw ąćęłńóśźż habit:: codziennie\n",
            true,
        ),
        (
            "code-in-list-item",
            "- ```md\n  - Żółw ąćęłńóśźż\n    habit:: codziennie\n  ```\n",
            true,
        ),
        (
            "code-in-quote",
            "> ```md\n> - Żółw ąćęłńóśźż\n>   habit:: codziennie\n> ```\n",
            true,
        ),
        (
            "below-heading",
            "## Żółw ąćęłńóśźż\nhabit:: codziennie\n",
            true,
        ),
        (
            "display-math",
            "$$\n- Żółw ąćęłńóśźż\n  habit:: codziennie\n$$\n",
            true,
        ),
    ];

    for (label, text, check_cli_parity) in cases {
        let files = [("Notatka.md", text)];
        let (mut shell, fs) = notebook(&files);
        let sum = summary(&mut shell);
        assert!(
            sum.habits.is_empty(),
            "{label}: expected 0 habits, got {:?}",
            sum.habits
        );
        if check_cli_parity {
            agrees(label, &mut shell, &files, "pl");
        }

        // Adding the real habit leaves the non-definition text verbatim and appends the real block.
        add(&mut shell, "Żółw", &[], true);
        assert_eq!(note(&fs, "Notatka.md"), text, "{label}: touched note");
        let created = note(&fs, "Nawyki.md");
        assert!(
            created.contains("- Żółw\n  habit:: codziennie"),
            "{label}: expected appended definition in Nawyki.md, got:\n{created}"
        );
    }
}
