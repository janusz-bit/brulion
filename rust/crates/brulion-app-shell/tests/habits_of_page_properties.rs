//! Habits that are pages, and definitions edited between two changes in the view (docs/SYNTAX.md
//! "Habits"):
//! 1. A page whose properties (YAML frontmatter or leading lines) have `habit` / `nawyk` is a habit
//!    of the view, as of the built-in `nawyki` plugin (`brulion-cli habit list`), and is ticked,
//!    deleted, added again and renamed like any other. Of the frontmatter nothing changes but the
//!    value itself.
//! 2. A habit that was made in the view while the view did not show the page's keeps what it has.
//! 3. An edit of a definition is followed whenever no other schedule was chosen in the form since,
//!    in whatever order notes are edited, looked at and ticked.

mod habit_harness;

use std::collections::BTreeMap;
use std::path::Path;

use brulion_app_shell::{AppShell, HabitEntry, UiLanguage};
use brulion_extensions::VariantExt;
use brulion_text::fnv1a64_hex;
use brulion_vault::MemFs;
use habit_harness::*;
use serde_json::{Value, json};

/// What a page is as a habit, for one notebook.
struct Page {
    label: &'static str,
    files: &'static [(&'static str, &'static str)],
    /// Of each habit: its name, schedule and start, as [`brief`] writes them.
    habits: &'static [&'static str],
}

/// A habit's name and schedule, and the start of one due by days: that of one due on weekdays is
/// no day it is due on.
fn brief(shown: &str) -> String {
    let end = shown.find(", streak").unwrap_or(shown.len());
    let brief = &shown[..end];
    let is_by_days = brief.contains(": daily") || brief.contains(": every");
    let from = brief.find(", from").filter(|_| !is_by_days);
    brief[..from.unwrap_or(brief.len())].to_string()
}

#[test]
fn a_page_is_a_habit_by_its_properties_in_every_form() {
    let pages = [
        Page {
            label: "plain",
            files: &[("Bieg.md", "---\nhabit: pn, śr\n---\nTreść\n")],
            habits: &["Bieg: on [1, 3]"],
        },
        Page {
            label: "nawyk in double quotes",
            files: &[("Bieg.md", "---\nnawyk: \"wt, czw\"\n---\n")],
            habits: &["Bieg: on [2, 4]"],
        },
        Page {
            label: "single quotes",
            files: &[("Bieg.md", "---\nhabit: 'co 2 dni'\n---\n")],
            habits: &["Bieg: every Some(2) days, from 2026-12-22"],
        },
        Page {
            label: "a flow list",
            files: &[("Bieg.md", "---\nhabit: [pn, pt]\n---\n")],
            habits: &["Bieg: on [1, 5]"],
        },
        Page {
            label: "a block list",
            files: &[("Bieg.md", "---\nhabit:\n  - pn\n  - sob\n---\n")],
            habits: &["Bieg: on [1, 6]"],
        },
        Page {
            label: "a date for a schedule",
            files: &[("Bieg.md", "---\nhabit: 2026-10-05\n---\n")],
            habits: &["Bieg: Invalid 0"],
        },
        Page {
            label: "true for every day",
            files: &[("Bieg.md", "---\nhabit: true\n---\n")],
            habits: &["Bieg: daily, from 2026-12-22"],
        },
        Page {
            label: "a comment behind it",
            files: &[("Bieg.md", "---\nhabit: pt # w piątki\n---\n")],
            habits: &["Bieg: on [5]"],
        },
        Page {
            label: "upper case keys",
            files: &[
                ("A.md", "---\nHabit: pn\n---\n"),
                ("B.md", "---\nNAWYK: wt\n---\n"),
            ],
            habits: &["A: on [1]", "B: on [2]"],
        },
        Page {
            label: "an empty text",
            files: &[("Bieg.md", "---\nhabit: \"\"\n---\n")],
            habits: &["Bieg: daily, from 2026-12-22"],
        },
        Page {
            label: "no value at all is no property",
            files: &[("Bieg.md", "---\nhabit:\n---\n")],
            habits: &[],
        },
        Page {
            label: "start as a date",
            files: &[(
                "Bieg.md",
                "---\nhabit: codziennie\nstart: 2026-12-10\n---\n",
            )],
            habits: &["Bieg: daily, from 2026-12-10"],
        },
        Page {
            label: "start as a link",
            files: &[(
                "Bieg.md",
                "---\nhabit: codziennie\nstart: [[2026-12-11]]\n---\n",
            )],
            habits: &["Bieg: daily, from 2026-12-11"],
        },
        Page {
            label: "od as a quoted link",
            files: &[(
                "Bieg.md",
                "---\nnawyk: codziennie\nod: \"[[2026-12-12]]\"\n---\n",
            )],
            habits: &["Bieg: daily, from 2026-12-12"],
        },
        Page {
            label: "named by the file, not by title, alias or tags",
            files: &[(
                "Sport/🏃 Bieg po łące.md",
                "---\ntitle: Inny tytuł\naliases: [Jogging]\ntags: [zdrowie]\nhabit: pn\n---\n",
            )],
            habits: &["🏃 Bieg po łące: on [1]"],
        },
        Page {
            label: "CRLF behind a byte order mark",
            files: &[(
                "Bieg.md",
                "\u{feff}---\r\nhabit: co 2 dni\r\nstart: 2026-12-10\r\n---\r\nTreść\r\n",
            )],
            habits: &["Bieg: every Some(2) days, from 2026-12-10"],
        },
        Page {
            label: "leading lines after a frontmatter",
            files: &[(
                "Bieg.md",
                "---\nstart: 2026-12-10\n---\nhabit:: co 2 dni\n\nTreść\n",
            )],
            habits: &["Bieg: every Some(2) days, from 2026-12-10"],
        },
        Page {
            label: "a leading line counts before the frontmatter",
            files: &[("Bieg.md", "---\nhabit: pn\n---\nhabit:: wt\n")],
            habits: &["Bieg: on [2]"],
        },
        Page {
            label: "habit counts before nawyk, wherever it stands",
            files: &[("Bieg.md", "---\nhabit: pn\n---\nnawyk:: wt\n")],
            habits: &["Bieg: on [1]"],
        },
        Page {
            label: "the page's own goes before a block of its name",
            files: &[("Bieg.md", "---\nhabit: pn\n---\n- Bieg\n  habit:: wt\n")],
            habits: &["Bieg: on [1]"],
        },
        Page {
            label: "a block of an earlier page goes before it",
            files: &[
                ("A.md", "- Bieg\n  habit:: wt\n"),
                ("Bieg.md", "---\nhabit: pn\n---\n"),
            ],
            habits: &["Bieg: on [2]"],
        },
        Page {
            label: "another page of the same title without the property",
            files: &[
                ("Bieg.md", "Notatka o bieganiu.\n"),
                ("Sport/Bieg.md", "---\nhabit: pn\n---\n"),
            ],
            habits: &["Bieg: on [1]"],
        },
        Page {
            label: "in a folder with a # in its name",
            files: &[("C# i inne/Bieg.md", "---\nhabit: pn\n---\n")],
            habits: &["Bieg: on [1]"],
        },
        Page {
            label: "a page in a folder with a # beside another of its title",
            files: &[
                ("C# i inne/Bieg.md", "---\nhabit: pn\n---\n"),
                ("Z/Bieg.md", "Notatka.\n"),
            ],
            habits: &["Bieg: on [1]"],
        },
        Page {
            label: "two pages of one title: the first by path",
            files: &[
                ("Zdrowie/Bieg.md", "---\nhabit: wt\n---\n"),
                ("Sport/Bieg.md", "---\nhabit: pn\n---\n"),
            ],
            habits: &["Bieg: on [1]"],
        },
        Page {
            label: "a frontmatter that is never closed is none",
            files: &[("Bieg.md", "---\nhabit: pn\n")],
            habits: &[],
        },
        Page {
            label: "conflict copies and hidden folders are passed over",
            files: &[
                (
                    "Bieg.sync-conflict-20261201-101010-ABCDEFG.md",
                    "---\nhabit: pn\n---\n",
                ),
                (".trash/Marsz.md", "---\nhabit: pn\n---\n"),
                ("Tajne.mdenc", "---\nhabit: pn\n---\n"),
            ],
            habits: &[],
        },
    ];
    for page in &pages {
        let (mut shell, _) = notebook(page.files);
        let shows: Vec<String> = shown(&mut shell).iter().map(|h| brief(h)).collect();
        assert_eq!(shows, page.habits, "{}", page.label);
        if !page.label.contains("conflict copies") {
            agrees(page.label, &mut shell, page.files, "pl");
        }
    }
}

#[test]
fn a_page_habit_is_ticked_as_a_link_and_its_page_stays() {
    let page = "---\r\nhabit: codziennie # rano\r\n---\r\nTreść bez końca linii";
    let (mut shell, fs) = notebook(&[("Bieg żółwia.md", page)]);
    log(&mut shell, "Bieg żółwia", "2026-12-22", "done");
    assert_eq!(
        note(&fs, "journals/2026-12-22.md"),
        "- [x] [[Bieg żółwia]] #nawyk ✅ 2026-12-22\n"
    );
    assert_eq!(note(&fs, "Bieg żółwia.md"), page);
    assert_eq!(
        shown(&mut shell),
        ["Bieg żółwia: daily, from 2026-12-22, streak 1, Some(100) %, done [\"2026-12-22\"]"]
    );
    let files = [
        ("Bieg żółwia.md", page),
        (
            "journals/2026-12-22.md",
            "- [x] [[Bieg żółwia]] #nawyk ✅ 2026-12-22",
        ),
    ];
    agrees("ticked", &mut shell, &files, "pl");
}

/// A notebook where the page habit "Bieg" of `page` was deleted and added again on `weekdays`.
fn page_added_again(page: &str, weekdays: &[u8]) -> (AppShell, MemFs) {
    let (mut shell, fs) = notebook(&[("Bieg.md", page)]);
    let id = id_of(&mut shell, "Bieg");
    delete(&mut shell, &id);
    assert_eq!(shown(&mut shell), Vec::<String>::new(), "deleted: {page:?}");
    assert_eq!(note(&fs, "Bieg.md"), page);
    add(&mut shell, "Bieg", weekdays, true);
    (shell, fs)
}

#[test]
fn a_page_habit_added_again_changes_the_value_alone_and_follows_it() {
    for (before, after) in [
        (
            "---\nhabit: codziennie\n---\nTreść\n",
            "---\nhabit: wt, czw\n---\nTreść\n",
        ),
        (
            "\u{feff}---\r\ntitle: Żółw # tytuł\r\n# komentarz\r\nnawyk:   \"pn\"\r\ntags: [a]\r\n---\r\n- Bieg\r\n  habit:: sob",
            "\u{feff}---\r\ntitle: Żółw # tytuł\r\n# komentarz\r\nnawyk:   \"wt, czw\"\r\ntags: [a]\r\n---\r\n- Bieg\r\n  habit:: sob",
        ),
        ("---\nHabit : pn\n---", "---\nHabit : wt, czw\n---"),
        // What the page says already: nothing is written.
        (
            "---\nhabit: \"wt, czw\" # tak\n---\n",
            "---\nhabit: \"wt, czw\" # tak\n---\n",
        ),
        // Leading lines, also behind a frontmatter.
        (
            "---\ntags: [a]\n---\nhabit:: codziennie\nstart:: 2026-12-01\n",
            "---\ntags: [a]\n---\nhabit:: wt, czw\n",
        ),
    ] {
        let (mut shell, fs) = page_added_again(before, &[2, 4]);
        assert_eq!(note(&fs, "Bieg.md"), after, "{before:?}");
        assert_eq!(
            brief(&shown_of(&mut shell, "Bieg")),
            "Bieg: on [2, 4]",
            "{before:?}"
        );
        assert_eq!(shown(&mut shell).len(), 1, "one habit: {before:?}");
        assert!(
            fs.file("/vault/Nawyki.md").is_none(),
            "no second definition: {before:?}"
        );
        put(&fs, "Bieg.md", &after.replace("wt, czw", "co 3 dni"));
        reopen(&mut shell);
        assert_eq!(
            brief(&shown_of(&mut shell, "Bieg")),
            "Bieg: every Some(3) days, from 2026-12-22",
            "followed: {before:?}"
        );
    }
}

#[test]
fn a_frontmatter_that_cannot_take_the_value_stays_and_is_not_followed() {
    for page in [
        // Its `start` would have to go as well.
        "---\nhabit: codziennie\nstart: 2026-12-01\n---\n",
        "---\nhabit: codziennie # rano\n---\n",
        "---\nhabit: [pn, pt]\n---\n",
        "---\nhabit:\n  - pn\n  - pt\n---\n",
        "---\nhabit: >\n  codziennie\n---\n",
        "---\nhabit: co 2\n  dni\n---\n",
        "---\nhabit: pn\nhabit: pt\n---\n",
        "---\n  habit: pn\n---\n",
        "---\nhabit: pn\n---\nhabit:: pt %% nie %%\n",
        "---\nhabit: &rytm codziennie\nspacer: *rytm\n---\n",
        "---\nspacer: &rytm codziennie\nhabit: *rytm\n---\n",
        "---\nhabit: !!str pn\n---\n",
    ] {
        let (mut shell, fs) = page_added_again(page, &[2, 4]);
        assert_eq!(note(&fs, "Bieg.md"), page, "{page:?}");
        assert!(
            fs.file("/vault/Nawyki.md").is_none(),
            "no second definition: {page:?}"
        );
        assert_eq!(shown(&mut shell).len(), 1, "one habit: {page:?}");
        assert_eq!(
            brief(&shown_of(&mut shell, "Bieg")),
            "Bieg: on [2, 4]",
            "{page:?}"
        );
        put(&fs, "Bieg.md", "---\nhabit: sob\n---\n");
        reopen(&mut shell);
        assert_eq!(
            brief(&shown_of(&mut shell, "Bieg")),
            "Bieg: on [2, 4]",
            "follows no note: {page:?}"
        );
    }
}

#[test]
fn a_page_habit_renamed_follows_its_page_and_deleted_stays_hidden() {
    let page = "---\nhabit: pn\n---\n";
    let (mut shell, fs) = notebook(&[("Bieg.md", page)]);
    let params = json!({ "habitId": id_of(&mut shell, "Bieg"), "name": "Trucht" });
    rpc(&mut shell, "habits.update", params);
    assert_eq!(brief(&shown_of(&mut shell, "Trucht")), "Trucht: on [1]");
    assert_eq!(shown(&mut shell).len(), 1);
    put(&fs, "Bieg.md", "---\nhabit: wt\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Trucht")), "Trucht: on [2]");
    // It is no page of its new name: its check names it.
    log(&mut shell, "Trucht", "2026-12-22", "done");
    assert_eq!(
        note(&fs, "journals/2026-12-22.md"),
        "- [x] Trucht #nawyk ✅ 2026-12-22\n"
    );
    let id = id_of(&mut shell, "Trucht");
    delete(&mut shell, &id);
    assert_eq!(shown(&mut shell), Vec::<String>::new());
    assert_eq!(note(&fs, "Bieg.md"), "---\nhabit: wt\n---\n");
}

/// "Bieg" as the view of 0.54.0 had it beside a page it did not show: added on Tuesdays and
/// Thursdays, ticked on two of them. `write`: with its definition in `Nawyki.md`. The page,
/// `Bieg.md`, comes after that with `page`, as the view begins to read it.
fn made_in_the_view(write: bool, page: &str) -> (AppShell, MemFs, String) {
    let (mut shell, fs) = notebook(&[]);
    add(&mut shell, "Bieg", &[2, 4], write);
    log(&mut shell, "Bieg", "2026-12-15", "done");
    log(&mut shell, "Bieg", "2026-12-17", "done");
    let before = shown_of(&mut shell, "Bieg");
    put(&fs, "Bieg.md", page);
    reopen(&mut shell);
    (shell, fs, before)
}

#[test]
fn a_habit_made_in_the_view_beside_a_page_keeps_what_it_has() {
    for write in [true, false] {
        let (mut shell, fs, before) = made_in_the_view(write, "---\nhabit: codziennie\n---\n");
        assert_eq!(
            shown(&mut shell),
            std::slice::from_ref(&before),
            "write {write}"
        );
        log(&mut shell, "Bieg", "2026-12-22", "done");
        let ticked = shown_of(&mut shell, "Bieg");
        assert_eq!(brief(&ticked), brief(&before), "write {write}");
        assert!(ticked.contains("2026-12-15"), "{ticked}");
        assert_eq!(note(&fs, "Bieg.md"), "---\nhabit: codziennie\n---\n");
        // Choosing the page's schedule follows the page from then on.
        let params = json!({ "habitId": id_of(&mut shell, "Bieg"), "scheduleKind": "daily" });
        rpc(&mut shell, "habits.update", params);
        put(&fs, "Bieg.md", "---\nhabit: sob\n---\n");
        reopen(&mut shell);
        assert_eq!(
            brief(&shown_of(&mut shell, "Bieg")),
            "Bieg: on [6]",
            "write {write}"
        );
    }
}

#[test]
fn a_habit_made_in_the_view_takes_the_start_of_its_page_and_keeps_its_days() {
    let page = "---\nhabit: codziennie\nstart: 2026-12-17\n---\n";
    let (mut shell, _, _) = made_in_the_view(false, page);
    assert_eq!(
        shown(&mut shell),
        ["Bieg: on [2, 4], from 2026-12-17, streak 1, Some(100) %, \
          done [\"2026-12-15\", \"2026-12-17\"]"]
    );
}

#[test]
fn the_block_a_habit_was_made_with_is_followed_until_it_says_what_the_page_says() {
    let page = "---\nhabit: codziennie\n---\n";
    let (mut shell, fs, _) = made_in_the_view(true, page);
    let block = note(&fs, "Nawyki.md");
    put(&fs, "Nawyki.md", &block.replace("wt, czw", "pt"));
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Bieg")), "Bieg: on [5]");
    // With its own block gone the page is the one definition.
    put(&fs, "Nawyki.md", "nic\n");
    reopen(&mut shell);
    assert_eq!(
        brief(&shown_of(&mut shell, "Bieg")),
        "Bieg: daily, from 2026-12-15"
    );
}

#[test]
fn a_schedule_the_file_holds_as_daily_is_not_the_every_day_of_a_page() {
    for (value, schedule) in [
        ("co drugi wtorek", "Invalid 0"),
        ("co 2 dni", "every Some(2) days"),
    ] {
        let (mut shell, fs) = notebook(&[("Nawyki.md", &format!("- Bieg\n  habit:: {value}\n"))]);
        // A tick of another day saves the habit, in the form the file has for it.
        add(&mut shell, "Czytanie", &[], false);
        log(&mut shell, "Czytanie", "2026-12-21", "done");
        put(&fs, "A.md", "Treść\n");
        put(&fs, "Bieg.md", "---\nhabit: codziennie\n---\n");
        reopen(&mut shell);
        let shown = brief(&shown_of(&mut shell, "Bieg"));
        assert!(
            shown.starts_with(&format!("Bieg: {schedule}")),
            "{value}: {shown}"
        );
    }
}

#[test]
fn a_habit_that_says_what_its_page_says_follows_the_page() {
    let (mut shell, fs) = notebook(&[]);
    add(&mut shell, "Bieg", &[], true);
    put(&fs, "Bieg.md", "---\nhabit: codziennie\n---\n");
    reopen(&mut shell);
    assert_eq!(shown(&mut shell).len(), 1);
    log(&mut shell, "Bieg", "2026-12-22", "done");
    put(&fs, "Bieg.md", "---\nhabit: wt\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Bieg")), "Bieg: on [2]");
    assert_eq!(shown(&mut shell).len(), 1);
}

#[test]
fn a_habit_of_a_page_follows_the_page_when_a_block_of_its_name_comes_later() {
    let (mut shell, fs) = notebook(&[("Bieg.md", "---\nhabit: pn\n---\n")]);
    log(&mut shell, "Bieg", "2026-12-21", "done");
    put(&fs, "Nawyki.md", "- Bieg\n  habit:: sob\n");
    put(&fs, "Bieg.md", "---\nhabit: wt\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Bieg")), "Bieg: on [2]");
    assert_eq!(shown(&mut shell).len(), 1);
}

#[test]
fn a_habit_the_view_had_under_a_name_with_a_tag_gets_no_second_one_from_the_page() {
    // Made in the view with and without its definition; the block's one was ticked, which saved it.
    for write in [true, false] {
        let (mut shell, fs) = notebook(&[]);
        add(&mut shell, "Bieg #sport", &[2], write);
        log(
            &mut shell,
            if write { "Bieg" } else { "Bieg #sport" },
            "2026-12-15",
            "done",
        );
        let before = shown(&mut shell);
        put(&fs, "Bieg.md", "---\nhabit: codziennie\n---\n");
        reopen(&mut shell);
        assert_eq!(shown(&mut shell), before, "write {write}");
    }
}

/// A habit of a block ticked in the view, and then a page called so but for a tag or a link: the
/// page is held back. With the id of the habit.
fn beside_a_held_back_page(name: &str) -> (AppShell, MemFs, String) {
    let block = format!("- {name}\n  habit:: pn\n");
    let (mut shell, fs) = notebook(&[("Nawyki.md", &block)]);
    let id = only_habit(&mut shell).id;
    log(&mut shell, "Joga", "2026-12-14", "done");
    put(&fs, "Joga.md", "---\nhabit: wt\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Joga")), "Joga: on [1]");
    assert_eq!(only_habit(&mut shell).id, id, "{name}");
    (shell, fs, id)
}

#[test]
fn a_page_that_was_held_back_takes_no_place_of_a_deleted_or_renamed_habit() {
    for name in ["Joga #zdrowie", "[[Joga]]"] {
        let (mut shell, _, id) = beside_a_held_back_page(name);
        delete(&mut shell, &id);
        assert_eq!(shown(&mut shell), Vec::<String>::new(), "{name} deleted");

        let (mut shell, _, id) = beside_a_held_back_page(name);
        let renamed = json!({ "habitId": id, "name": "Rozciąganie" });
        rpc(&mut shell, "habits.update", renamed);
        shown(&mut shell);
        let habit = only_habit(&mut shell);
        assert_eq!(habit.name, "Rozciąganie", "{name} renamed");
        assert_eq!(habit.completed_dates, ["2026-12-14"], "{name} renamed");
    }
    // Also where no block stands that gave the habit.
    let (mut shell, fs, id) = beside_a_held_back_page("Joga #zdrowie");
    put(&fs, "Nawyki.md", "");
    reopen(&mut shell);
    delete(&mut shell, &id);
    assert_eq!(shown(&mut shell), Vec::<String>::new());
}

#[test]
fn a_page_held_back_once_stays_so_when_the_block_goes_too() {
    let (mut shell, fs, id) = beside_a_held_back_page("Joga #zdrowie");
    delete(&mut shell, &id);
    put(&fs, "Nawyki.md", "- inne\n");
    reopen(&mut shell);
    assert_eq!(shown(&mut shell), Vec::<String>::new());

    let (mut shell, fs, id) = beside_a_held_back_page("Joga #zdrowie");
    let renamed = json!({ "habitId": id, "name": "Rozciąganie" });
    rpc(&mut shell, "habits.update", renamed);
    put(&fs, "Nawyki.md", "- inne\n");
    reopen(&mut shell);
    assert_eq!(only_habit(&mut shell).name, "Rozciąganie");
}

#[test]
fn a_page_is_held_back_by_a_habit_alone() {
    let page = ("Joga.md", "---\nhabit: wt\n---\n");
    // Not by text that only looks like a definition.
    for text in [
        "- [[Joga]] habit:: tak się to zapisuje\n",
        "- Joga #zdrowie habit:: pn\n",
        "# Joga #zdrowie\nhabit:: pn\n",
    ] {
        let (mut shell, _) = notebook(&[page, ("Notatki.md", text)]);
        let all = shown(&mut shell);
        let has_page = all.iter().any(|shown| shown.contains(": on [2],"));
        assert!(has_page, "{text:?}: {all:?}");
    }
    // Nor by the block of a habit that was deleted before the page was one.
    let (mut shell, fs) = notebook(&[("Nawyki.md", "- Joga #zdrowie\n  habit:: pn\n")]);
    let id = only_habit(&mut shell).id;
    delete(&mut shell, &id);
    put(&fs, page.0, page.1);
    reopen(&mut shell);
    assert_eq!(brief(&shown(&mut shell)[0]), "Joga: on [2]");
}

#[test]
fn a_page_held_back_leaves_a_block_of_its_very_name() {
    let (mut shell, _) = notebook(&[
        ("Joga.md", "---\nhabit: wt\n---\n"),
        (
            "Nawyki.md",
            "- Joga #zdrowie\n  habit:: pn\n- Joga\n  habit:: pt\n",
        ),
    ]);
    let all: Vec<String> = shown(&mut shell).iter().map(|s| brief(s)).collect();
    assert_eq!(all, ["Joga: on [5]", "Joga #zdrowie: on [1]"]);
}

#[test]
fn a_block_of_a_held_back_pages_name_defines_a_habit() {
    let (mut shell, fs, id) = beside_a_held_back_page("Joga #zdrowie");
    delete(&mut shell, &id);
    put(&fs, "Zdrowie.md", "- Joga\n  habit:: pt\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown(&mut shell)[0]), "Joga: on [5]");
    log(&mut shell, "Joga", "2026-12-18", "done");
    put(&fs, "Zdrowie.md", "- Joga\n  habit:: sob\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Joga")), "Joga: on [6]");
    assert_eq!(shown(&mut shell).len(), 1);
}

#[test]
fn a_page_stays_apart_from_a_deleted_block_also_after_another_tick() {
    let page = "---\nhabit: co 9 dni\n---\n";
    let notes = |value: &str| format!("- Joga\n  habit:: {value}\n- Bieg\n  habit:: pn\n");
    let (mut shell, fs) = notebook(&[("Nawyki.md", &notes("pn"))]);
    log(&mut shell, "Joga", "2026-12-21", "done");
    put(&fs, "Joga.md", page);
    reopen(&mut shell);
    let id = id_of(&mut shell, "Joga");
    delete(&mut shell, &id);
    log(&mut shell, "Bieg", "2026-12-21", "done");
    reopen(&mut shell);
    add(&mut shell, "Joga", &[4], true);
    assert_eq!(note(&fs, "Joga.md"), page);
    assert_eq!(note(&fs, "Nawyki.md"), notes("czw"));
}

#[test]
fn a_habit_renamed_to_the_name_of_a_page_goes_on_following_its_own_definition() {
    for page in [
        "---\nhabit: codziennie\n---\n",
        "---\nhabit: pn\nstart: 2026-12-20\n---\n",
    ] {
        for block in ["Nawyki.md", "Zdrowie.md"] {
            let (mut shell, fs) = notebook(&[
                (block, "- Marsz\n  habit:: pn\n"),
                ("journals/2026-12-14.md", "- [x] Marsz #nawyk\n"),
                ("journals/2026-12-21.md", "- [x] Marsz #nawyk\n"),
            ]);
            let id = id_of(&mut shell, "Marsz");
            let rename = |shell: &mut AppShell, name: &str| {
                rpc(
                    shell,
                    "habits.update",
                    json!({ "habitId": id, "name": name }),
                );
            };
            rename(&mut shell, "Rower");
            let before = shown(&mut shell);
            put(&fs, "Rower.md", page);
            reopen(&mut shell);
            assert_eq!(shown(&mut shell), before, "{block} {page}");
            log(&mut shell, "Rower", "2026-12-22", "done");
            put(&fs, block, "- Marsz\n  habit:: wt\n");
            reopen(&mut shell);
            assert_eq!(brief(&shown_of(&mut shell, "Rower")), "Rower: on [2]");
            rename(&mut shell, "Spacer");
            put(&fs, block, "- Marsz\n  habit:: pt\n");
            reopen(&mut shell);
            assert_eq!(brief(&shown_of(&mut shell, "Spacer")), "Spacer: on [5]");
        }
    }
}

fn rename_page(shell: &mut AppShell, path: &str, title: &str) {
    let params = json!({ "pageId": path, "title": title });
    rpc(shell, "page.rename", params);
    reopen(shell);
}

#[test]
fn a_page_renamed_takes_its_habit_and_all_its_days_along() {
    // A habit made in the form (`form`) or by the page, by its frontmatter or a leading line.
    for (id, page) in [
        ("form", "---\nhabit: codziennie\n---\n"),
        ("", "---\nhabit: codziennie\n---\n"),
        ("", "habit:: codziennie\n"),
    ] {
        let label = format!("{id:?} {page:?}");
        let days = |days: &[u32]| -> Vec<String> {
            days.iter().map(|day| format!("2026-12-{day}")).collect()
        };
        let made = json!({ "habits": [{ "id": id, "name": "Bieg", "scheduleKind": "daily" }] });
        let made = made.to_string();
        let mut files = vec![
            ("Bieg.md", page),
            // Written by hand, one of them never seen by a tick in the view.
            ("journals/2026-12-17.md", "- [ ] Bieg #nawyk\n"),
            ("journals/2026-12-19.md", "- [x] Bieg #nawyk\n"),
            ("journals/2026-12-20.md", "- [x] [[Bieg]] #nawyk\n"),
        ];
        if !id.is_empty() {
            files.push((STORE, &made));
        }
        let (mut shell, fs) = notebook(&files);
        log(&mut shell, "Bieg", "2026-12-21", "done");
        put(&fs, "journals/2026-12-18.md", "- [x] Bieg #nawyk\n");
        reopen(&mut shell);
        let before = only_habit(&mut shell);
        assert_eq!(before.completed_dates, days(&[18, 19, 20, 21]), "{label}");

        rename_page(&mut shell, "Bieg.md", "Trucht żółwia");
        shown(&mut shell);
        let after = only_habit(&mut shell);
        assert_eq!(after.name, "Trucht żółwia", "{label}");
        let but_for_the_name = |habit: &HabitEntry| shows(habit)[habit.name.len()..].to_string();
        assert_eq!(
            but_for_the_name(&after),
            but_for_the_name(&before),
            "{label}"
        );

        // It follows its page, and a new page of the old name is another habit.
        put(&fs, "Trucht żółwia.md", "---\nhabit: sob\n---\n");
        put(&fs, "Bieg.md", "---\nhabit: pt\n---\n");
        reopen(&mut shell);
        let mut all: Vec<String> = shown(&mut shell).iter().map(|s| brief(s)).collect();
        all.sort();
        assert_eq!(all, ["Bieg: on [5]", "Trucht żółwia: on [6]"], "{label}");
        assert_eq!(
            find_habit(&summary(&mut shell), "Trucht żółwia").completed_dates,
            days(&[18, 19, 20, 21]),
            "{label}"
        );
    }
}

#[test]
fn a_page_written_with_another_title_takes_its_habit_along() {
    let made = json!({ "habits": [{ "id": "form", "name": "Bieg", "scheduleKind": "daily" }] });
    let page = "---\nhabit: codziennie\n---\n";
    let (mut shell, _) = notebook(&[
        ("Bieg.md", page),
        ("journals/2026-12-18.md", "- [x] Bieg #nawyk\n"),
        (STORE, &made.to_string()),
    ]);
    log(&mut shell, "Bieg", "2026-12-21", "done");
    let params = json!({ "pageId": "Bieg.md", "content": page, "title": "Trucht" });
    rpc(&mut shell, "page.write", params);
    reopen(&mut shell);
    let habit = only_habit(&mut shell);
    assert_eq!(habit.name, "Trucht");
    assert_eq!(habit.completed_dates, ["2026-12-18", "2026-12-21"]);
}

#[test]
fn a_check_of_a_renamed_page_is_taken_back_in_the_journal() {
    for page in ["---\nhabit: codziennie\n---\n", "habit:: codziennie\n"] {
        let (mut shell, fs) = notebook(&[("Bieg.md", page)]);
        for day in ["2026-12-19", "2026-12-20", "2026-12-21"] {
            log(&mut shell, "Bieg", day, "done");
        }
        rename_page(&mut shell, "Bieg.md", "Trucht");
        let opened =
            note(&fs, "journals/2026-12-20.md").replace("[x] [[Trucht]]", "[ ] [[Trucht]]");
        assert!(opened.contains("- [ ] [[Trucht]] #nawyk"), "{opened}");
        put(&fs, "journals/2026-12-20.md", &opened);
        put(&fs, "journals/2026-12-19.md", "Bez nawyku\n");
        reopen(&mut shell);
        let habit = only_habit(&mut shell);
        assert_eq!(habit.name, "Trucht");
        assert_eq!(habit.completed_dates, ["2026-12-21"], "{page:?}");
    }
}

#[test]
fn a_page_renamed_takes_no_day_of_a_habit_that_only_got_a_tag() {
    for page in ["---\nhabit: codziennie\n---\n", "habit:: codziennie\n"] {
        let (mut shell, _) = notebook(&[("Bieg.md", page)]);
        log(&mut shell, "Bieg", "2026-12-20", "done");
        let id = only_habit(&mut shell).id;
        let params = json!({ "habitId": id, "name": "Bieg #rano" });
        rpc(&mut shell, "habits.update", params);
        log(&mut shell, "Bieg #rano", "2026-12-21", "done");
        rename_page(&mut shell, "Bieg.md", "Trucht");
        let habit = only_habit(&mut shell);
        assert_eq!(habit.name, "Bieg #rano");
        assert_eq!(
            habit.completed_dates,
            ["2026-12-20", "2026-12-21"],
            "{page:?}"
        );
    }
}

#[test]
fn a_page_renamed_leaves_a_name_typed_in_the_view_and_another_habit() {
    let page = "---\nhabit: pn\n---\n";
    let (mut shell, fs) = notebook(&[("Bieg.md", page)]);
    let id = only_habit(&mut shell).id;
    let params = json!({ "habitId": id, "name": "Rozruch" });
    rpc(&mut shell, "habits.update", params);
    rename_page(&mut shell, "Bieg.md", "Trucht");
    assert_eq!(only_habit(&mut shell).name, "Rozruch");
    put(&fs, "Trucht.md", "---\nhabit: sob\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Rozruch")), "Rozruch: on [6]");
    assert_eq!(shown(&mut shell).len(), 1);

    // The new name is another habit's already: that one takes the checks that are links to the
    // page, with its own days, and the page's habit stays under its old name.
    let (mut shell, _) = notebook(&[("Bieg.md", page), ("Nawyki.md", "- Trucht\n  habit:: pt\n")]);
    log(&mut shell, "Bieg", "2026-12-14", "done");
    log(&mut shell, "Trucht", "2026-12-18", "done");
    let (mut other, fs) = notebook(&[("Bieg.md", page)]);
    rename_page(&mut other, "Bieg.md", "Trucht");
    assert!(
        fs.file(&format!("/vault/{STORE}")).is_none(),
        "a habit that was never saved is not saved for a page's new name"
    );
    assert_eq!(brief(&shown_of(&mut other, "Trucht")), "Trucht: on [1]");
    rename_page(&mut shell, "Bieg.md", "Trucht");
    let all = summary(&mut shell).habits;
    let done: Vec<&String> = all.iter().flat_map(|h| &h.completed_dates).collect();
    assert!(done.iter().any(|day| *day == "2026-12-18"), "{all:?}");
    let names: Vec<&String> = all.iter().map(|h| &h.name).collect();
    assert_eq!(names, ["Bieg", "Trucht"]);
    assert_eq!(brief(&shown_of(&mut shell, "Trucht")), "Trucht: on [5]");
}

#[test]
fn the_checks_of_a_renamed_page_are_no_days_of_a_habit_with_a_tag() {
    let (mut shell, _) = notebook(&[
        ("Bieg.md", "habit:: pn\n"),
        ("Nawyki.md", "- Bieg #rano\n  habit:: pt\n"),
        ("journals/2026-12-18.md", "- [x] Bieg #nawyk\n"),
    ]);
    log(&mut shell, "Bieg", "2026-12-21", "done");
    rename_page(&mut shell, "Bieg.md", "Trucht");
    let all = summary(&mut shell);
    assert_eq!(all.habits.len(), 2, "{all:?}");
    for habit in &all.habits {
        let days: &[&str] = match habit.name.as_str() {
            "Trucht" => &["2026-12-18", "2026-12-21"],
            _ => &[],
        };
        assert_eq!(habit.completed_dates, days, "{}", habit.name);
    }
}

#[test]
fn a_renamed_page_is_followed_under_the_name_of_a_deleted_habit() {
    let page = |days: &str| format!("---\nhabit: {days}\n---\n");
    let (mut shell, fs) = notebook(&[("Bieg.md", &page("pn")), ("Trucht.md", &page("pt"))]);
    log(&mut shell, "Bieg", "2026-12-21", "done");
    let id = id_of(&mut shell, "Trucht");
    delete(&mut shell, &id);
    rpc(&mut shell, "page.delete", json!({ "pageId": "Trucht.md" }));
    rename_page(&mut shell, "Bieg.md", "Trucht");
    put(&fs, "Trucht.md", &page("sob"));
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Trucht")), "Trucht: on [6]");
}

#[test]
fn a_habit_added_again_follows_its_renamed_page_and_no_new_one() {
    let (mut shell, fs) = notebook(&[("Bieg.md", "---\nhabit: pn\n---\n")]);
    let id = only_habit(&mut shell).id;
    delete(&mut shell, &id);
    add(&mut shell, "Bieg", &[1], true);
    rename_page(&mut shell, "Bieg.md", "Trucht");
    put(&fs, "Bieg.md", "---\nhabit: pt\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Trucht")), "Trucht: on [1]");
    put(&fs, "Trucht.md", "---\nhabit: sob\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Trucht")), "Trucht: on [6]");
}

#[test]
fn the_name_that_is_shown_is_no_new_one() {
    let (mut shell, fs) = notebook(&[("Nawyki.md", "- Medytacja #rano\n  habit:: pn\n")]);
    let id = only_habit(&mut shell).id;
    let params = json!({
        "habitId": id, "name": "Medytacja", "scheduleKind": "weekdays", "weekdays": [2],
    });
    rpc(&mut shell, "habits.update", params);
    assert_eq!(store(&fs)["habits"][0]["name"], "Medytacja #rano");
}

#[test]
fn nothing_is_kept_of_the_page_of_a_deleted_habit() {
    let (mut shell, fs) = notebook(&[("Bieg.md", "---\nhabit: pn\n---\n")]);
    log(&mut shell, "Bieg", "2026-12-21", "done");
    let entries = |fs: &MemFs| store(fs)["deletedIds"].to_string();
    assert!(entries(&fs).contains("page:hab-"), "{}", entries(&fs));
    let id = only_habit(&mut shell).id;
    delete(&mut shell, &id);
    assert!(!entries(&fs).contains("page:hab-"), "{}", entries(&fs));
}

#[test]
fn a_page_deleted_beside_a_tagged_habit_is_added_again_in_its_frontmatter() {
    // Of the two properties the frontmatter's `habit` is the page's.
    let page = |value: &str| format!("---\nhabit: {value}\n---\nnawyk:: wt\n");
    let (mut shell, fs) = notebook(&[("Bieg.md", &page("wt"))]);
    add(&mut shell, "Bieg #rano", &[6], true);
    let id = id_of(&mut shell, "Bieg");
    delete(&mut shell, &id);
    add(&mut shell, "Bieg", &[1, 3, 5], true);
    assert_eq!(note(&fs, "Bieg.md"), page("pn, śr, pt"));
    let all: Vec<String> = shown(&mut shell).iter().map(|s| brief(s)).collect();
    assert_eq!(all, ["Bieg #rano: on [6]", "Bieg: on [1, 3, 5]"]);
}

#[test]
fn a_habit_that_followed_a_block_and_not_its_page_is_added_again_in_the_block() {
    let page = "---\nhabit: co 9 dni\n---\n";
    // The page came when the view had the block's habit, or is held back beside a tagged one.
    for other in ["", "- Joga #a\n  habit:: wt\n"] {
        let notes = |value: &str| format!("{other}- Joga\n  habit:: {value}\n");
        let (mut shell, fs) = notebook(&[("Nawyki.md", &notes("pn"))]);
        if other.is_empty() {
            log(&mut shell, "Joga", "2026-12-21", "done");
        }
        put(&fs, "Joga.md", page);
        reopen(&mut shell);
        assert_eq!(brief(&shown_of(&mut shell, "Joga")), "Joga: on [1]");
        let id = id_of(&mut shell, "Joga");
        delete(&mut shell, &id);
        let left = usize::from(!other.is_empty());
        assert_eq!(shown(&mut shell).len(), left, "{other:?}");

        add(&mut shell, "Joga", &[4], true);
        assert_eq!(note(&fs, "Joga.md"), page, "{other:?}");
        assert_eq!(note(&fs, "Nawyki.md"), notes("czw"), "{other:?}");
        put(&fs, "Nawyki.md", &notes("sob"));
        reopen(&mut shell);
        assert_eq!(brief(&shown_of(&mut shell, "Joga")), "Joga: on [6]");
    }
}

#[test]
fn a_page_that_was_never_shown_is_not_changed_however_often_its_name_is_added() {
    let page = "---\nhabit: wt\n---\n";
    let beside_a_habit_without_a_definition = || {
        let (mut shell, fs) = notebook(&[]);
        let id = add(&mut shell, "Joga #zdrowie", &[1], false).id;
        put(&fs, "Joga.md", page);
        reopen(&mut shell);
        assert_eq!(shown(&mut shell).len(), 1);
        (shell, fs, id)
    };
    let (mut shell, fs, _) = beside_a_habit_without_a_definition();
    add(&mut shell, "Joga", &[4], true);
    add(&mut shell, "Joga", &[5], true);
    assert_eq!(note(&fs, "Joga.md"), page, "twice");

    let (mut shell, fs, _) = beside_a_habit_without_a_definition();
    let id = add(&mut shell, "Joga", &[4], true).id;
    delete(&mut shell, &id);
    add(&mut shell, "Joga", &[5], true);
    assert_eq!(note(&fs, "Joga.md"), page, "deleted between");

    let (mut shell, fs, id) = beside_a_habit_without_a_definition();
    delete(&mut shell, &id);
    assert_eq!(shown(&mut shell), Vec::<String>::new());
    add(&mut shell, "Joga", &[4], true);
    assert_eq!(note(&fs, "Joga.md"), page, "the other deleted");
    assert_eq!(brief(&shown_of(&mut shell, "Joga")), "Joga: on [4]");

    // Renamed to the page's very name, it goes on with what it has.
    let (mut shell, fs, id) = beside_a_habit_without_a_definition();
    let params = json!({ "habitId": id, "name": "Joga" });
    rpc(&mut shell, "habits.update", params);
    assert_eq!(brief(&shown_of(&mut shell, "Joga")), "Joga: on [1]");
    delete(&mut shell, &id);
    add(&mut shell, "Joga", &[4], true);
    assert_eq!(note(&fs, "Joga.md"), page, "renamed");

    // Added with the page's own schedule, the habit is the page's.
    let (mut shell, fs, id) = beside_a_habit_without_a_definition();
    delete(&mut shell, &id);
    add(&mut shell, "Joga", &[2], true);
    put(&fs, "Joga.md", "---\nhabit: sob\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Joga")), "Joga: on [6]");
}

#[test]
fn a_habit_beside_a_held_back_page_is_added_again_with_its_days() {
    for name in ["Joga #zdrowie", "[[Joga]]"] {
        let (mut shell, fs, id) = beside_a_held_back_page(name);
        delete(&mut shell, &id);
        let added = add(&mut shell, "Joga", &[4], true);
        assert_eq!(added.completed_dates, ["2026-12-14"], "{name}");
        assert_eq!(note(&fs, "Joga.md"), "---\nhabit: wt\n---\n", "{name}");
        assert_eq!(
            note(&fs, "Nawyki.md"),
            format!("- {name}\n  habit:: czw\n"),
            "{name}"
        );
        shown(&mut shell);
        assert_eq!(brief(&shows(&only_habit(&mut shell))), "Joga: on [4]");
    }
}

#[test]
fn a_page_that_was_held_back_is_not_changed_by_a_new_habit() {
    for write in [true, false] {
        let (mut shell, fs, _) = beside_a_held_back_page("Joga #zdrowie");
        let added = add(&mut shell, "Joga", &[4], write);
        assert_eq!(note(&fs, "Joga.md"), "---\nhabit: wt\n---\n");
        assert_eq!(brief(&shows(&added)), "Joga: on [4]");
        assert_eq!(brief(&shown_of(&mut shell, "Joga")), "Joga: on [4]");
    }
}

#[test]
fn a_page_and_a_block_called_so_but_for_a_tag_are_one_habit_before_the_first_tick_too() {
    for name in ["Joga #zdrowie", "[[Joga]]"] {
        // In both orders of the paths.
        for path in ["Aaa.md", "Nawyki.md"] {
            let block = format!("- {name}\n  habit:: pn\n");
            let (mut shell, _) = notebook(&[
                (path, &block),
                ("Joga.md", "---\nhabit: wt\n---\n"),
                ("journals/2026-12-21.md", "- [x] [[Joga]] #nawyk\n"),
            ]);
            shown(&mut shell);
            let habit = only_habit(&mut shell);
            assert_eq!(brief(&shows(&habit)), "Joga: on [1]", "{name} {path}");
            assert_eq!(habit.completed_dates, ["2026-12-21"], "{name} {path}");
        }
    }
}

/// How many definitions of a habit the notes of `paths` hold.
fn definitions(fs: &MemFs, paths: &[&str]) -> usize {
    let lines = |path: &&str| {
        let text = note(fs, path);
        let is_one = |line: &&str| line.contains("habit:") || line.contains("nawyk:");
        text.lines().filter(is_one).count()
    };
    paths.iter().map(lines).sum()
}

#[test]
fn the_name_that_is_shown_adds_its_habit_again_in_place() {
    for (defined, shown_name) in [
        (
            "- Bieganie #zdrowie\n  habit:: pn, śr, pt\n  start:: 2026-10-05\n",
            "Bieganie",
        ),
        ("- [[Nawyki/Joga|Joga]]\n  habit:: codziennie\n", "Joga"),
    ] {
        for write in [true, false] {
            let (mut shell, fs) = notebook(&[("Nawyki.md", defined)]);
            log(&mut shell, shown_name, "2026-12-21", "done");
            let id = id_of(&mut shell, shown_name);
            delete(&mut shell, &id);
            let added = add(&mut shell, shown_name, &[2, 4], write);
            assert_eq!(added.name, shown_name, "{defined:?}");
            assert_eq!(added.completed_dates, ["2026-12-21"], "{defined:?}");
            let after = shown_of(&mut shell, shown_name);
            assert!(after.contains(": on [2, 4]"), "{after}");
            assert!(after.contains("done [\"2026-12-21\"]"), "{after}");
            assert_eq!(shown(&mut shell).len(), 1);
            assert_eq!(definitions(&fs, &["Nawyki.md"]), 1, "{defined:?} {write}");
        }
    }
}

#[test]
fn a_name_that_was_deleted_is_added_again_as_that_habit() {
    // A habit made in the view beside a definition shown under its name, both gone since.
    let (mut shell, _) = notebook(&[
        ("Nawyki.md", "- Bieg #sport\n  habit:: pn\n"),
        ("journals/2026-12-21.md", "- [x] Bieg #nawyk\n"),
    ]);
    let params = json!({ "habitId": id_of(&mut shell, "Bieg"), "name": "Trucht" });
    rpc(&mut shell, "habits.update", params);
    add(&mut shell, "Bieg", &[], false);
    for name in ["Trucht", "Bieg"] {
        let id = id_of(&mut shell, name);
        delete(&mut shell, &id);
    }
    let added = add(&mut shell, "Bieg", &[], false);
    assert_eq!(added.completed_dates, ["2026-12-21"]);
}

#[test]
fn a_shown_name_that_two_definitions_have_decides_nothing() {
    let defined = "- Leki #rano\n  habit:: codziennie\n- Leki #wieczór\n  habit:: codziennie\n";
    let (mut shell, fs) = notebook(&[("Nawyki.md", defined)]);
    for name in ["Leki #rano", "Leki #wieczór"] {
        let id = id_of(&mut shell, name);
        delete(&mut shell, &id);
    }
    add(&mut shell, "Leki", &[2], true);
    assert_eq!(definitions(&fs, &["Nawyki.md"]), 3);
    add(&mut shell, "Leki #rano", &[4], true);
    assert_eq!(definitions(&fs, &["Nawyki.md"]), 3);
    assert!(shown_of(&mut shell, "Leki #rano").contains(": on [4]"));
}

#[test]
fn a_new_habit_is_answered_with_the_name_it_is_shown_with() {
    let (mut shell, _) = notebook(&[]);
    let added = add(&mut shell, "Rozciąganie #zdrowie", &[], true);
    assert_eq!(added.name, "Rozciąganie");
    assert_eq!(only_habit(&mut shell).name, "Rozciąganie");
    // Without a definition it is called what was typed.
    let added = add(&mut shell, "Woda #dom", &[], false);
    assert_eq!(added.name, "Woda #dom");
    assert_eq!(
        find_habit(&summary(&mut shell), "Woda #dom").name,
        "Woda #dom"
    );
}

#[test]
fn a_page_is_not_followed_on_the_day_of_the_update_for_its_start() {
    // As 0.54.0 left it: a habit of a block, ticked on three days, beside a page it did not read.
    let (mut shell, fs) = notebook(&[("Nawyki.md", "- Bieg\n  habit:: codziennie\n")]);
    for day in ["2026-12-20", "2026-12-21", "2026-12-22"] {
        log(&mut shell, "Bieg", day, "done");
    }
    let before = shown(&mut shell);
    put(
        &fs,
        "Bieg.md",
        "---\nhabit: codziennie\nstart: 2026-10-01\n---\n",
    );
    reopen(&mut shell);
    assert_eq!(shown(&mut shell), before);
    log(&mut shell, "Bieg", "2026-12-22", "done");
    assert_eq!(shown(&mut shell), before);
    // With its start in the block as well, the two say the same.
    put(
        &fs,
        "Nawyki.md",
        "- Bieg\n  habit:: codziennie\n  start:: 2026-10-01\n",
    );
    reopen(&mut shell);
    log(&mut shell, "Bieg", "2026-12-22", "done");
    put(&fs, "Bieg.md", "---\nhabit: sob\nstart: 2026-10-01\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Bieg")), "Bieg: on [6]");
}

#[test]
fn one_tick_after_block_and_page_agree_follows_the_page() {
    let page = "---\nhabit: codziennie\n---\n";
    let (mut shell, fs, _) = made_in_the_view(true, page);
    let block = note(&fs, "Nawyki.md");
    put(&fs, "Nawyki.md", &block.replace("wt, czw", "codziennie"));
    reopen(&mut shell);
    log(&mut shell, "Bieg", "2026-12-22", "done");
    put(&fs, "Bieg.md", "---\nhabit: sob\n---\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Bieg")), "Bieg: on [6]");
}

#[test]
fn the_line_that_makes_a_page_a_habit_is_the_one_that_counts() {
    // `habit:` of the frontmatter goes before a leading `nawyk::`.
    let page = "---\nhabit: pn\n---\nnawyk:: sob\n";
    let (mut shell, fs) = page_added_again(page, &[3, 4]);
    assert_eq!(
        note(&fs, "Bieg.md"),
        "---\nhabit: śr, czw\n---\nnawyk:: sob\n"
    );
    assert_eq!(brief(&shown_of(&mut shell, "Bieg")), "Bieg: on [3, 4]");
    put(&fs, "Bieg.md", "---\nhabit: pt\n---\nnawyk:: sob\n");
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Bieg")), "Bieg: on [5]");

    // A habit of 0.54.0, which read the leading line alone, goes on with it.
    let (mut shell, fs) = notebook(&[("Bieg.md", "nawyk:: sob\n")]);
    log(&mut shell, "Bieg", "2026-12-19", "done");
    put(&fs, "Bieg.md", page);
    reopen(&mut shell);
    assert_eq!(brief(&shown_of(&mut shell, "Bieg")), "Bieg: on [6]");
}

#[test]
fn a_page_whose_name_a_link_cannot_say_is_ticked_in_the_file() {
    for name in ["Bieg #sport", "C# nauka"] {
        let path = format!("{name}.md");
        let page = "---\nhabit: codziennie\n---\n";
        let (mut shell, fs) = notebook(&[(&path, page)]);
        log(&mut shell, name, "2026-12-22", "done");
        assert!(
            fs.file("/vault/journals/2026-12-22.md").is_none(),
            "{name}: a line the command line reads otherwise"
        );
        let shown = shown_of(&mut shell, name);
        assert!(shown.contains("done [\"2026-12-22\"]"), "{shown}");
        agrees_on_names(name, &mut shell, &[(&path, page)]);
    }
}

/// The view and the plugin call the habits of `files` the same.
fn agrees_on_names(label: &str, shell: &mut AppShell, files: &[(&str, &str)]) {
    let plugin = run_nawyki_list(files, TODAY, "pl", 30);
    let plugin: Vec<String> = plugin
        .get("habits")
        .to_list()
        .iter()
        .map(|h| h.get("name").to_qstring())
        .collect();
    let view: Vec<String> = summary(shell).habits.into_iter().map(|h| h.name).collect();
    assert_eq!(view, plugin, "{label}");
}

/// One thing that happens to a notebook with the habit "Bieg".
#[derive(Debug, Clone, Copy)]
enum Step {
    /// The value in its definition is edited.
    Note(&'static str),
    /// Another schedule is chosen in the form: weekdays, or none for every day.
    Form(&'static [u8]),
    /// The habit is renamed in the form and back, its schedule as it was.
    Rename,
    /// A day is ticked in the view.
    Tick,
    /// The notebook is looked at and opened again.
    Start,
}

use Step::{Form, Note, Rename, Start, Tick};

/// The schedule of "Bieg" after `steps`, in a notebook where `definition` writes it with a value,
/// `pn` at first.
fn after(definition: fn(&str) -> (&'static str, String), steps: &[Step]) -> String {
    let (path, text) = definition("pn");
    let (mut shell, fs) = notebook(&[(path, &text)]);
    for step in steps {
        match *step {
            Note(value) => put(&fs, path, &definition(value).1),
            Form(weekdays) => {
                let id = id_of(&mut shell, "Bieg");
                let kind = if weekdays.is_empty() {
                    "daily"
                } else {
                    "weekdays"
                };
                let params = json!({ "habitId": id, "scheduleKind": kind, "weekdays": weekdays });
                rpc(&mut shell, "habits.update", params);
            }
            Rename => {
                let id = id_of(&mut shell, "Bieg");
                for name in ["Trucht", "Bieg"] {
                    let params = json!({ "habitId": id, "name": name });
                    rpc(&mut shell, "habits.update", params);
                }
            }
            Tick => log(&mut shell, "Bieg", "2026-12-21", "done"),
            Start => {
                shown(&mut shell);
            }
        }
        reopen(&mut shell);
    }
    let shown = brief(&shown_of(&mut shell, "Bieg"));
    let schedule = shown.strip_prefix("Bieg: ").unwrap_or(&shown);
    schedule.split(", from").next().unwrap().to_string()
}

fn in_a_block(value: &str) -> (&'static str, String) {
    ("Nawyki.md", format!("- Bieg\n  habit:: {value}\n"))
}

fn in_a_frontmatter(value: &str) -> (&'static str, String) {
    ("Bieg.md", format!("---\nhabit: {value}\n---\n"))
}

#[test]
fn an_edit_of_the_definition_is_followed_in_every_order_of_events() {
    let orders: &[(&[Step], &str)] = &[
        (&[Note("wt"), Note("śr")], "on [3]"),
        (&[Tick, Note("wt"), Note("śr")], "on [3]"),
        (&[Tick, Note("wt"), Start, Note("śr")], "on [3]"),
        (
            &[Note("wt"), Tick, Note("śr"), Start, Note("czw")],
            "on [4]",
        ),
        (&[Tick, Note("co 2 dni"), Note("pt")], "on [5]"),
        (
            &[Note("co 2 dni"), Tick, Note("codziennie"), Note("pt")],
            "on [5]",
        ),
        (&[Rename, Note("wt")], "on [2]"),
        (&[Tick, Rename, Note("wt"), Note("śr")], "on [3]"),
        // Another one chosen in the form counts.
        (&[Form(&[6]), Note("wt")], "on [6]"),
        (&[Tick, Form(&[6]), Note("wt"), Note("śr")], "on [6]"),
        // The definition's own chosen again in the form is no other one.
        (&[Form(&[6]), Form(&[1]), Note("wt")], "on [2]"),
        (
            &[Form(&[]), Form(&[1]), Start, Note("wt"), Note("śr")],
            "on [3]",
        ),
        (&[Note("wt"), Form(&[6]), Form(&[2]), Note("śr")], "on [3]"),
        // Once both are the same and a change in the view has seen it, the note leads again.
        (&[Form(&[6]), Note("sob"), Tick, Note("wt")], "on [2]"),
        (&[Form(&[6]), Note("sob"), Rename, Note("wt")], "on [2]"),
        // Without one the file says what it said before: as if both never were the same.
        (&[Form(&[6]), Note("sob"), Note("wt")], "on [6]"),
        (&[Form(&[6]), Note("sob"), Start, Note("wt")], "on [6]"),
    ];
    for definition in [in_a_block, in_a_frontmatter] {
        for (steps, schedule) in orders {
            let got = after(definition, steps);
            assert_eq!(&got, schedule, "{:?} {steps:?}", definition("…").0);
        }
    }
}

#[test]
fn a_file_of_an_older_version_is_compared_with_what_it_says() {
    let id = format!("hab-{}", fnv1a64_hex(b"bieg"));
    let habit = |edited: Option<bool>| -> Value {
        let mut habit = json!({
            "id": id, "name": "Bieg", "targetPerWeek": 1, "scheduleKind": "weekdays",
            "weekdays": [1], "completedDates": [], "skippedDates": [], "valuesByDate": {},
        });
        if let Some(edited) = edited {
            habit["scheduleEdited"] = json!(edited);
        }
        habit
    };
    // 0.54.0 kept where the schedule came from: the note was edited twice since.
    let of_0_54_0 = json!({
        "habits": [habit(Some(false))], "deletedIds": [format!("schedule:{id}:1")],
    });
    // 0.53.0 did not, and it did not follow the note: the edit looks like a choice.
    let of_0_53_0 = json!({ "habits": [habit(None)] });
    for (file, schedule) in [(of_0_54_0, "on [3]"), (of_0_53_0, "on [1]")] {
        for (path, text) in [in_a_block("śr"), in_a_frontmatter("śr")] {
            let (mut shell, _) = notebook(&[(path, &text), (STORE, &file.to_string())]);
            assert_eq!(
                brief(&shown_of(&mut shell, "Bieg")),
                format!("Bieg: {schedule}"),
                "{path} {file}"
            );
        }
    }
}

#[test]
fn a_locked_or_encrypted_notebook_gives_no_habit_of_an_encrypted_page() {
    let (mut shell, fs) = notebook(&[("Bieg.md", "---\nhabit: pn\n---\nTajne\n")]);
    rpc(
        &mut shell,
        "encryption.encryptNote",
        json!({ "pageId": "Bieg.md", "password": "zażółć-gęślą-12" }),
    );
    assert!(fs.file("/vault/Bieg.md").is_none());
    assert_eq!(shown(&mut shell), Vec::<String>::new(), "unlocked");
    rpc(
        &mut shell,
        "encryption.lockNote",
        json!({ "pageId": "Bieg.mdenc" }),
    );
    assert_eq!(shown(&mut shell), Vec::<String>::new(), "locked");
}

/// The notes of the documentation notebook in one language, with a tick for each habit the
/// reference's examples and the guide define.
fn documentation(lang: &str) -> Vec<(String, String)> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/guide")
        .join(lang);
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&folder).expect("the guide") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "md") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            files.push((name, std::fs::read_to_string(&path).unwrap()));
        }
    }
    files.sort();
    files
}

/// The fenced Markdown of the reference's "Habits" section that defines habits.
fn reference_example() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/SYNTAX.md");
    let text = std::fs::read_to_string(path).expect("the reference");
    let section = text.split("\n### Habits\n").nth(1).expect("Habits");
    let block = section.split("```markdown\n").nth(1).expect("an example");
    block.split("```").next().unwrap().to_string()
}

#[test]
fn the_view_and_the_plugin_agree_on_the_reference_and_the_guide() {
    let names = BTreeMap::from([
        ("en", (UiLanguage::En, "habit")),
        ("pl", (UiLanguage::Pl, "nawyk")),
        ("de", (UiLanguage::De, "habit")),
    ]);
    for (lang, (ui, tag)) in names {
        let mut files = documentation(lang);
        files.push(("Przykład.md".into(), reference_example()));
        files.push((
            "Ćwiczenia oddechowe.md".into(),
            "---\nhabit: codziennie\nstart: 2026-12-01\n---\n".into(),
        ));
        let checks: String = ["Ćwiczenia oddechowe", "Medytacja", "Bieganie", "Czytanie"]
            .iter()
            .map(|name| format!("- [x] {name} #{tag} ✅ 2026-12-21\n"))
            .collect();
        files.push(("journals/2026-12-21.md".into(), checks));
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();

        let (mut shell, fs) = make_shell_on(ui, TODAY);
        for &(path, text) in &files {
            put(&fs, path, text);
        }
        reopen(&mut shell);
        agrees(lang, &mut shell, &files, lang);
    }
}
