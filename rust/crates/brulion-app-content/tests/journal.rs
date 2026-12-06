//! JournalListModel (`tst_content_models.cpp`'s journals…): today first even before its file
//! exists, empty days left out, rows kept across updates, midnight, alternative file names.

mod common;

use brulion_app_content::events::{ListView, ModelEvent};
use brulion_app_content::host::ContentHost;
use brulion_app_content::journal::JournalListModel;
use brulion_app_content::listcore::WorkspaceList;
use common::*;

#[test]
fn journals_today_first() {
    let host = open(&[
        ("journals/2026-10-12.md", "- poniedziałek\n"),
        ("journals/2026-10-13.md", "- wtorek: kupić żółty papier\n"),
        ("journals/2026-10-10.md", "- \n\n"), // nothing written: left out
        ("journals/2026-10-20.md", "- plan na przyszłość\n"), // future: left out
        ("Strona.md", "- zwykła strona\n"),
    ]);
    let (mut model, mut mirror) = start(JournalListModel::new(), &host);
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "date"),
        strings(&["2026-10-14", "2026-10-13", "2026-10-12"])
    );
    assert_eq!(val(&model, 0, "exists"), "false"); // today is listed before its file exists
    assert_eq!(val(&model, 0, "isToday"), "true");
    assert_eq!(val(&model, 0, "path"), "journals/2026-10-14.md");
    assert_eq!(val(&model, 2, "daysAgo"), "2");
    assert_eq!(model.today_path(), "journals/2026-10-14.md");
    assert!(!model.today_exists());
    assert!(!host.exists("journals/2026-10-14.md")); // listing never creates a file

    assert_eq!(model.row_of_date("2026-10-13"), Some(1));
    assert_eq!(model.row_of_date("2026-10-11"), Some(2)); // nearest earlier listed day
    assert_eq!(model.row_of_date("2026-10-30"), Some(0));
    assert_eq!(model.row_of_date("2020-01-01"), Some(2));
    assert_eq!(model.exact_row_of_date("2026-10-11"), None);

    // Writing today's note (the editor's first content) keeps the rows (no reset) and fills in
    // the file; a day emptied while listed stays listed.
    let resets_before = resets(&model);
    let removed_before = removals(&model);
    let path_before = signals(&model, "todayPathChanged");
    assert!(host.write_file("journals/2026-10-14.md", "- Środa: zażółć gęślą jaźń\n"));
    assert!(host.write_file("journals/2026-10-12.md", "- \n"));
    refresh(&mut model, &mut mirror);
    assert_eq!(resets(&model), resets_before);
    assert_eq!(removals(&model), removed_before);
    assert_eq!(val(&model, 0, "exists"), "true");
    assert!(model.today_exists());
    assert_eq!(signals(&model, "todayPathChanged"), path_before + 1);
    assert_eq!(
        col(&model, "date"),
        strings(&["2026-10-14", "2026-10-13", "2026-10-12"])
    );

    // A new day is inserted in place; a deleted one is removed.
    assert!(host.write_file("journals/2026-10-11.md", "- sobota\n"));
    host.remove("journals/2026-10-13.md");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "date"),
        strings(&["2026-10-14", "2026-10-12", "2026-10-11"])
    );
    assert_eq!(resets(&model), resets_before);

    // Empty days on request; a fixed "today".
    model.set_include_empty(true);
    refresh(&mut model, &mut mirror);
    assert!(col(&model, "date").contains(&"2026-10-10".to_string()));
    model.set_today("2026-10-20");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "date")[0], "2026-10-20");
    assert_eq!(val(&model, 0, "exists"), "true");
}

/// The journal's days follow the daily notes only: pages coming and going — the notebook's
/// loading, a new page, a rename of one — compute no days again.
#[test]
fn journals_skip_changes_of_other_notes() {
    let host = open(&[
        ("journals/2026-10-13.md", "- wtorek\n"),
        ("Strona.md", "- strona\n"),
    ]);
    let (mut model, mut mirror) = start(JournalListModel::new(), &host);
    model.set_active(true);
    refresh(&mut model, &mut mirror);
    let refreshed = signals(&model, "refreshed");
    host.put("Nowa strona.md", "- [[2026-10-13]] żółw\n"); // a new name
    changed(&mut model);
    host.put("Strona.md", "- strona, zmieniona\n");
    changed(&mut model);
    host.rename("Strona.md", "Łódź.md");
    changed(&mut model);
    // (Past the refresh delay: nothing is pending.)
    assert_eq!(model.pending_refresh_ms(), None);
    assert_eq!(signals(&model, "refreshed"), refreshed);
    // A new day: listed.
    host.put("journals/2026-10-12.md", "- poniedziałek\n");
    changed(&mut model);
    assert_eq!(model.pending_refresh_ms(), Some(120));
    model.fire_timer();
    mirror.assert_current(&model);
    assert_eq!(signals(&model, "refreshed"), refreshed + 1);
    assert_eq!(
        col(&model, "date"),
        strings(&["2026-10-14", "2026-10-13", "2026-10-12"])
    );
    // A day written (it may stop being blank) or renamed away: computed again.
    host.rename("journals/2026-10-12.md", "Poniedziałek.md");
    changed(&mut model);
    model.fire_timer();
    mirror.assert_current(&model);
    assert_eq!(col(&model, "date"), strings(&["2026-10-14", "2026-10-13"]));
}

#[test]
fn journals_midnight_rollover() {
    // The app runs over midnight (the view binds `today`, which changes at 00:00): yesterday's
    // row must stop saying "today", the new day comes first without rebuilding the kept rows (a
    // day being edited keeps its delegate and editor).
    let host = open(&[
        ("journals/2026-10-14.md", "- piszę o północy: zażółć\n"),
        ("journals/2026-10-13.md", "- wtorek\n"),
    ]);
    let (mut model, mut mirror) = start(JournalListModel::new(), &host);
    model.set_today("2026-10-14");
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "date"), strings(&["2026-10-14", "2026-10-13"]));
    assert_eq!(val(&model, 0, "isToday"), "true");

    let (resets0, removed0, path0) = (
        resets(&model),
        removals(&model),
        signals(&model, "todayPathChanged"),
    );
    let events0 = model.events().len();
    model.set_today("2026-10-15");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "date"),
        strings(&["2026-10-15", "2026-10-14", "2026-10-13"])
    );
    assert_eq!(resets(&model), resets0);
    assert_eq!(removals(&model), removed0);
    assert_eq!(val(&model, 0, "isToday"), "true");
    assert_eq!(val(&model, 0, "exists"), "false");
    assert_eq!(val(&model, 1, "isToday"), "false");
    assert_eq!(val(&model, 1, "daysAgo"), "1");
    assert_eq!(val(&model, 2, "daysAgo"), "2");
    // The views learn about it: the kept rows' isToday / daysAgo changed.
    let kept_rows_changed = model.events()[events0..]
        .iter()
        .any(|e| matches!(e, ModelEvent::Changed { first, last, .. } if *first <= 1 && *last >= 2));
    assert!(
        kept_rows_changed,
        "no dataChanged for the days kept over midnight"
    );
    assert_eq!(signals(&model, "todayPathChanged"), path0 + 1);
    assert_eq!(model.today_path(), "journals/2026-10-15.md");
    assert!(!model.today_exists());
    assert!(!host.exists("journals/2026-10-15.md"));

    // Yesterday's note had nothing in it when midnight came: it stays listed (it may be the day
    // being edited) while its file exists.
    assert!(host.write_file("journals/2026-10-15.md", "- \n"));
    model.set_today("2026-10-16");
    refresh(&mut model, &mut mirror);
    assert_eq!(
        col(&model, "date"),
        strings(&["2026-10-16", "2026-10-15", "2026-10-14", "2026-10-13"])
    );
    assert_eq!(val(&model, 1, "isToday"), "false");
}

#[test]
fn journals_show_the_complete_index_at_once() {
    // At start-up the shell and its lists exist before the notebook is indexed: the first refresh
    // sees no notes yet. When indexing ends, the list refreshes on the next turn (`on_ready`),
    // not after its debounce.
    let host = open(&[]);
    let (mut model, mut mirror) = start(JournalListModel::new(), &host);
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "date"), strings(&["2026-10-14"])); // today only, nothing indexed
    host.put("journals/2026-10-13.md", "- wtorek: zażółć gęślą jaźń\n");
    host.put("journals/2026-10-12.md", "- poniedziałek\n");
    model.on_ready();
    assert_eq!(model.pending_refresh_ms(), Some(0));
    model.fire_timer();
    mirror.assert_current(&model);
    assert_eq!(
        col(&model, "date"),
        strings(&["2026-10-14", "2026-10-13", "2026-10-12"])
    );
}

#[test]
fn journals_alternative_names_and_close() {
    let host = open(&[
        ("journals/2026_10_13.md", "- Logseq\n"),
        ("journals/2026-10-13.md", "- Brulion\n"),
    ]);
    let (mut model, mut mirror) = start(JournalListModel::new(), &host);
    refresh(&mut model, &mut mirror);
    assert_eq!(col(&model, "date"), strings(&["2026-10-14", "2026-10-13"]));
    assert_eq!(val(&model, 1, "path"), "journals/2026-10-13.md"); // the configured name
    host.set_open(false);
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 0);
    assert_eq!(model.count(), 0);
}

#[test]
fn inactive_journal_goes_stale_and_catches_up() {
    // (docs/PERFORMANCE.md "Only what is on screen": a hidden list computes nothing.)
    let host = open(&[("journals/2026-10-13.md", "- wtorek\n")]);
    let (mut model, mut mirror) = start(JournalListModel::new(), &host);
    refresh(&mut model, &mut mirror);
    model.set_active(false);
    host.put("journals/2026-10-12.md", "- poniedziałek\n");
    changed(&mut model);
    assert!(model.is_stale());
    assert_eq!(model.pending_refresh_ms(), None);
    assert_eq!(col(&model, "date"), strings(&["2026-10-14", "2026-10-13"]));
    model.set_active(true);
    mirror.assert_current(&model);
    assert!(!model.is_stale());
    assert_eq!(
        col(&model, "date"),
        strings(&["2026-10-14", "2026-10-13", "2026-10-12"])
    );
}
