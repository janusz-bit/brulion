//! Port of the edit and rename functions of `tests/core/markdown/tst_markdown_edit.cpp` (the
//! journal and template functions are in `edit_journal.rs` and `edit_templates.rs`):
//! statusCharacters, completionDate, leavingDoneAndCancelled, sameStatusUnchanged,
//! orderedNestedCallouts, anyLineTargetsFirstLine, inlineCodeUntouched, logseqKeywords,
//! nonTaskLines (+ _data), untouchableLines, crlfPreserved, nextOccurrenceAbove,
//! whenDoneFromToday, polishRulesAndTimes, otherReferenceDates, copyWithoutDates, noNewInstance,
//! recurringNonTaskLine, logseqRepeaters, catchUpRepeaters, recurringInCalloutCrlf,
//! recurringParsesBack, toggle, removeMarker (+ _data), removeMarkerThenStatus,
//! linesThatCannotBecomeTasks (+ _data), blankLinesInCallouts, tasksInPlainQuotes,
//! hiddenCommentLines, tasksAroundComments, unclosedFenceBlankLines, generatedIds, existingIds,
//! firstLinePlacements, lastLinePlacements, separateIdLines, idempotentAndTakenIds,
//! idsForCopiedLinks, itemOpeningFence, noIdPossible, quoteWithNestedBlocks, htmlIdLines,
//! commentFallbacks, listItemRanges, renameWiki, renamePathQualified, renameSkipsCodeAndComments,
//! renameMarkdownLinks, renameMisc, renameKeepsWrittenForm, renameTags (+ _data),
//! renameTagsOnlyNaming, renameTagsRewritesFrontmatterKey, renameLinksAndTags, retargetLinks
//! (+ _data), retargetLinksOnlyLinks, retargetTags (+ _data), endToEnd. The C++'s line -1 is
//! `usize::MAX` here (out of range either way). Rust-only: `multibyte_checkbox`,
//! `comment_in_indentation`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};

use brulion_dates::{QtLocale, UiLocale};
use brulion_markdown::*;
use jiff::civil::{Date, date, datetime};
use jiff::tz::TimeZone;

const TODAY: Date = date(2026, 10, 14);

fn status(src: &str, line: usize, s: TaskStatus) -> String {
    set_task_status(src, line, s, TODAY)
}

fn status_on(src: &str, line: usize, s: TaskStatus, today: Date) -> String {
    set_task_status(src, line, s, today)
}

fn first_line(s: &str) -> &str {
    s.split('\n').next().unwrap()
}

fn is_generated_id(id: &str) -> bool {
    id.len() == 6
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

fn parse(content: &str) -> ParsedNote {
    parse_note("a.md", content, &VaultConfig::default(), &TimeZone::UTC)
}

/// The block containing `id` resolves to `line`.
fn resolves(content: &str, id: &str, line: usize) -> bool {
    let n = parse(content);
    n.block_ids
        .get(id)
        .is_some_and(|&b| n.blocks[b].line == line)
}

// --- setTaskStatus: checkboxes -------------------------------------------------------------------

#[test]
fn status_characters() {
    assert_eq!(status("- [ ] a", 0, TaskStatus::Doing), "- [/] a");
    assert_eq!(status("- [ ] a", 0, TaskStatus::Deferred), "- [>] a");
    assert_eq!(status("- [/] a", 0, TaskStatus::Todo), "- [ ] a");
}

#[test]
fn completion_date() {
    assert_eq!(
        status("- [ ] a 📅 2026-10-15", 0, TaskStatus::Done),
        "- [x] a 📅 2026-10-15 ✅ 2026-10-14"
    );
    assert_eq!(
        status("- [ ] a ^id1", 0, TaskStatus::Done),
        "- [x] a ✅ 2026-10-14 ^id1"
    );
    assert_eq!(
        status("- [ ] a   ", 0, TaskStatus::Done),
        "- [x] a ✅ 2026-10-14"
    );
}

#[test]
fn leaving_done_and_cancelled() {
    assert_eq!(
        status("- [x] a ✅ 2026-10-13 ^id1", 0, TaskStatus::Todo),
        "- [ ] a ^id1"
    );
    assert_eq!(
        status("- [x] a ✅ 2026-10-13", 0, TaskStatus::Cancelled),
        "- [-] a ❌ 2026-10-14"
    );
    assert_eq!(
        status("- [-] a ❌ 2026-10-01 b", 0, TaskStatus::Done),
        "- [x] a b ✅ 2026-10-14"
    );
}

#[test]
fn same_status_unchanged() {
    let src = "- [X] a ✅ 2026-10-01";
    assert_eq!(status(src, 0, TaskStatus::Done), src);
}

#[test]
fn ordered_nested_callouts() {
    assert_eq!(
        status("1. [ ] a", 0, TaskStatus::Done),
        "1. [x] a ✅ 2026-10-14"
    );
    assert_eq!(
        status("- p\n\t- [ ] a", 1, TaskStatus::Done),
        "- p\n\t- [x] a ✅ 2026-10-14"
    );
    assert_eq!(
        status("> [!todo]\n> - [ ] a", 1, TaskStatus::Done),
        "> [!todo]\n> - [x] a ✅ 2026-10-14"
    );
}

#[test]
fn any_line_targets_first_line() {
    assert_eq!(
        status("- [ ] a\n  details\n  - child", 1, TaskStatus::Done),
        "- [x] a ✅ 2026-10-14\n  details\n  - child"
    );
}

#[test]
fn inline_code_untouched() {
    assert_eq!(
        status("- [x] use `✅ 2026-01-01`", 0, TaskStatus::Todo),
        "- [ ] use `✅ 2026-01-01`"
    );
}

#[test]
fn logseq_keywords() {
    assert_eq!(status("- TODO a", 0, TaskStatus::Doing), "- DOING a");
    assert_eq!(status("- LATER a", 0, TaskStatus::Doing), "- NOW a");
    assert_eq!(status("- NOW a", 0, TaskStatus::Todo), "- LATER a");
    assert_eq!(
        status("- TODO a", 0, TaskStatus::Cancelled),
        "- CANCELED a ❌ 2026-10-14"
    );
    assert_eq!(status("- TODO a", 0, TaskStatus::Deferred), "- WAITING a");
    assert_eq!(
        status("- DOING [#A] a", 0, TaskStatus::Done),
        "- DONE [#A] a ✅ 2026-10-14"
    );
    assert_eq!(
        status("- DONE a ✅ 2026-10-01", 0, TaskStatus::Todo),
        "- TODO a"
    );
}

#[test]
fn non_task_lines() {
    let rows: &[(&str, &str, TaskStatus, &str)] = &[
        (
            "star item",
            "  * Kup chleb",
            TaskStatus::Todo,
            "  * [ ] Kup chleb",
        ),
        ("plain", "Kup chleb", TaskStatus::Todo, "- [ ] Kup chleb"),
        ("indented", "  wcięty", TaskStatus::Doing, "  - [/] wcięty"),
        ("bare marker", "-", TaskStatus::Todo, "- [ ] "),
        ("empty", "", TaskStatus::Todo, "- [ ] "),
        (
            "done",
            "Zrobione",
            TaskStatus::Done,
            "- [x] Zrobione ✅ 2026-10-14",
        ),
        ("quote", "> cytat", TaskStatus::Todo, "> - [ ] cytat"),
        // Review regression: a byte order mark stays the first character of the file.
        (
            "bom plain",
            "\u{feff}Kup chleb",
            TaskStatus::Todo,
            "\u{feff}- [ ] Kup chleb",
        ),
        (
            "bom indented",
            "\u{feff}  wcięty",
            TaskStatus::Done,
            "\u{feff}  - [x] wcięty ✅ 2026-10-14",
        ),
        (
            "bom quote",
            "\u{feff}> cytat",
            TaskStatus::Todo,
            "\u{feff}> - [ ] cytat",
        ),
        (
            "bom item",
            "\u{feff}- punkt",
            TaskStatus::Doing,
            "\u{feff}- [/] punkt",
        ),
    ];
    for &(name, src, st, expected) in rows {
        assert_eq!(status(src, 0, st), expected, "{name}");
    }
}

#[test]
fn untouchable_lines() {
    let code = "```\n- [ ] x\n```";
    assert_eq!(status(code, 1, TaskStatus::Done), code);
    let fm = "---\na: 1\n---\n";
    assert_eq!(status(fm, 1, TaskStatus::Done), fm);
    assert_eq!(status("- [ ] a", 5, TaskStatus::Done), "- [ ] a");
    assert_eq!(status("- [ ] a", usize::MAX, TaskStatus::Done), "- [ ] a");
    // A line that is only `$$` opens a display formula: "- [ ] $$" would open none and the
    // formula's lines ("+ b", "- c") would become blocks (review regression).
    for math in [
        "$$\nf(x)\n+ b\n$$",
        "- $$\n  a\n  - c\n  $$",
        "> $$\n> a\n> $$",
        "  *   $$  ",
    ] {
        assert_eq!(status(math, 0, TaskStatus::Todo), math);
        assert_eq!(toggle_task(math, 0, TODAY), math);
    }
    assert_eq!(
        status("- $$\n  a\n  $$", 1, TaskStatus::Done),
        "- $$\n  a\n  $$"
    ); // the item's line
    // Its task marker still changes (written elsewhere, it opens no formula).
    assert_eq!(
        status("- [ ] $$", 0, TaskStatus::Done),
        "- [x] $$ ✅ 2026-10-14"
    );
    assert_eq!(
        status("Wzór $$x$$", 0, TaskStatus::Todo),
        "- [ ] Wzór $$x$$"
    );
}

#[test]
fn crlf_preserved() {
    assert_eq!(
        status("head\r\n- [ ] zadanie\r\ntail\r\n", 1, TaskStatus::Done),
        "head\r\n- [x] zadanie ✅ 2026-10-14\r\ntail\r\n"
    );
}

// --- recurring tasks -----------------------------------------------------------------------------

#[test]
fn next_occurrence_above() {
    let src = "  - [ ] Zapłać 📅 2026-10-15 ⏳ 2026-10-13 🛫 2026-10-12 🔁 every week ⏰ 2026-10-15 09:00 ➕ 2026-10-01 ^pay\n  - inne";
    assert_eq!(
        status(src, 0, TaskStatus::Done),
        "  - [ ] Zapłać 📅 2026-10-22 ⏳ 2026-10-20 🛫 2026-10-19 🔁 every week ⏰ 2026-10-22 09:00 ➕ 2026-10-14\n  - [x] Zapłać 📅 2026-10-15 ⏳ 2026-10-13 🛫 2026-10-12 🔁 every week ⏰ 2026-10-15 09:00 ➕ 2026-10-01 ✅ 2026-10-14 ^pay\n  - inne"
    );
}

/// The next occurrence is another task: it does not take the completed one's 🆔 (two open tasks
/// with one id would keep everything that waits for it blocked for ever) — as Obsidian Tasks. Its
/// own ⛔ stays.
#[test]
fn next_occurrence_has_no_task_id() {
    assert_eq!(
        status(
            "- [ ] Podlać kwiaty 🆔 kwiaty ⛔ nawoz ⏫ 🔁 every week 📅 2026-10-14",
            0,
            TaskStatus::Done
        ),
        "- [ ] Podlać kwiaty ⛔ nawoz ⏫ 🔁 every week 📅 2026-10-21\n- [x] Podlać kwiaty 🆔 kwiaty ⛔ nawoz ⏫ 🔁 every week 📅 2026-10-14 ✅ 2026-10-14"
    );
    // Right after the checkbox or a Logseq keyword, right after the rule, written twice.
    let rows: &[(&str, &str)] = &[
        (
            "- [ ] 🆔 abc Zażółć gęślą jaźń 🔁 every day ⏰ 2026-10-14 08:00\n",
            "- [ ] Zażółć gęślą jaźń 🔁 every day ⏰ 2026-10-15 08:00\n- [x] 🆔 abc Zażółć gęślą jaźń 🔁 every day ⏰ 2026-10-14 08:00 ✅ 2026-10-14\n",
        ),
        (
            "- TODO 🆔 abc Zażółć gęślą jaźń 🔁 co tydzień 📅 2026-10-14 ^blk\n",
            "- TODO Zażółć gęślą jaźń 🔁 every week 📅 2026-10-21\n- DONE 🆔 abc Zażółć gęślą jaźń 🔁 every week 📅 2026-10-14 ✅ 2026-10-14 ^blk\n",
        ),
        (
            "- [ ] Leki 🔁 co tydzień 🆔 leki 📅 2026-10-14",
            "- [ ] Leki 🔁 every week 📅 2026-10-21\n- [x] Leki 🔁 every week 🆔 leki 📅 2026-10-14 ✅ 2026-10-14",
        ),
        (
            "- [ ] Dwa 🆔 a 🆔 b 🔁 every day 📅 2026-10-14\n",
            "- [ ] Dwa 🔁 every day 📅 2026-10-15\n- [x] Dwa 🆔 a 🆔 b 🔁 every day 📅 2026-10-14 ✅ 2026-10-14\n",
        ),
    ];
    for (src, expected) in rows {
        assert_eq!(status(src, 0, TaskStatus::Done), *expected, "{src}");
    }
    // In a quote with CRLF, the id last: what waited for the task waits for a done one now.
    let done = status(
        "> - [ ] Leki 🔁 every day 📅 2026-10-14 🆔 leki-1\r\n> - [ ] Popić ⛔ leki-1\r\n",
        0,
        TaskStatus::Done,
    );
    assert_eq!(
        done,
        "> - [ ] Leki 🔁 every day 📅 2026-10-15\r\n> - [x] Leki 🔁 every day 📅 2026-10-14 🆔 leki-1 ✅ 2026-10-14\r\n> - [ ] Popić ⛔ leki-1\r\n"
    );
    let tasks: Vec<(TaskStatus, String)> = parse(&done)
        .tasks
        .iter()
        .map(|t| (t.status, t.id.clone()))
        .collect();
    assert_eq!(
        tasks,
        [
            (TaskStatus::Todo, String::new()),
            (TaskStatus::Done, "leki-1".to_owned()),
            (TaskStatus::Todo, String::new()),
        ]
    );
}

#[test]
fn when_done_from_today() {
    assert_eq!(
        status(
            "- [ ] Podlać 🔁 every 3 days when done 📅 2026-10-01",
            0,
            TaskStatus::Done
        ),
        "- [ ] Podlać 🔁 every 3 days when done 📅 2026-10-17\n- [x] Podlać 🔁 every 3 days when done 📅 2026-10-01 ✅ 2026-10-14"
    );
}

#[test]
fn polish_rules_and_times() {
    assert_eq!(
        status_on(
            "- [ ] Czynsz 📅 2026-01-31 10:00 🔁 co miesiąc",
            0,
            TaskStatus::Done,
            date(2026, 1, 30)
        ),
        "- [ ] Czynsz 📅 2026-02-28 10:00 🔁 every month\n- [x] Czynsz 📅 2026-01-31 10:00 🔁 every month ✅ 2026-01-30"
    );
    assert_eq!(
        status(
            "- [ ] a 🔁 co tydzień w poniedziałek, piątek",
            0,
            TaskStatus::Doing
        ),
        "- [/] a 🔁 every week on Monday, Friday"
    );
    assert_eq!(
        status("- [ ] a 🔁 kiedyś tam", 0, TaskStatus::Doing),
        "- [/] a 🔁 kiedyś tam"
    );
}

#[test]
fn other_reference_dates() {
    assert_eq!(
        first_line(&status(
            "- [ ] a ⏳ 2026-10-14 🔁 every day",
            0,
            TaskStatus::Done
        )),
        "- [ ] a ⏳ 2026-10-15 🔁 every day"
    );
    assert_eq!(
        first_line(&status(
            "- [ ] a ⏰! 2026-10-14 06:30 🔁 every weekday",
            0,
            TaskStatus::Done
        )),
        "- [ ] a ⏰! 2026-10-15 06:30 🔁 every weekday"
    );
    assert_eq!(
        first_line(&status(
            "- [ ] a (@2026-10-16 07:00) 🔁 every week",
            0,
            TaskStatus::Done
        )),
        "- [ ] a (@2026-10-23 07:00) 🔁 every week"
    );
}

#[test]
fn copy_without_dates() {
    assert_eq!(
        status("- [ ] Rozciąganie 🔁 every day", 0, TaskStatus::Done),
        "- [ ] Rozciąganie 🔁 every day\n- [x] Rozciąganie 🔁 every day ✅ 2026-10-14"
    );
}

#[test]
fn no_new_instance() {
    assert_eq!(
        status(
            "- [ ] a 🔁 every blue moon 📅 2026-10-15",
            0,
            TaskStatus::Done
        ),
        "- [x] a 🔁 every blue moon 📅 2026-10-15 ✅ 2026-10-14"
    );
    assert_eq!(
        status(
            "- [ ] a 🔁 every day 📅 2026-10-15",
            0,
            TaskStatus::Cancelled
        ),
        "- [-] a 🔁 every day 📅 2026-10-15 ❌ 2026-10-14"
    );
    assert_eq!(
        status(
            "- [x] a 🔁 every day 📅 2026-10-15 ✅ 2026-10-14",
            0,
            TaskStatus::Done
        ),
        "- [x] a 🔁 every day 📅 2026-10-15 ✅ 2026-10-14"
    );
}

#[test]
fn recurring_non_task_line() {
    assert_eq!(
        status("- Stretch 🔁 every day 📅 2026-10-14", 0, TaskStatus::Done),
        "- [ ] Stretch 🔁 every day 📅 2026-10-15\n- [x] Stretch 🔁 every day 📅 2026-10-14 ✅ 2026-10-14"
    );
}

#[test]
fn logseq_repeaters() {
    let src = "- TODO Zadzwoń\n  SCHEDULED: <2026-10-15 Thu 09:00 +1w>\n  - dziecko";
    assert_eq!(
        status(src, 0, TaskStatus::Done),
        "- TODO Zadzwoń\n  SCHEDULED: <2026-10-22 Thu 09:00 +1w>\n- DONE Zadzwoń ✅ 2026-10-14\n  SCHEDULED: <2026-10-15 Thu 09:00 +1w>\n  - dziecko"
    );
    let when_done = status(
        "- LATER a\n  DEADLINE: <2026-10-01 Thu .+1w>",
        0,
        TaskStatus::Done,
    );
    assert_eq!(
        when_done.split('\n').take(2).collect::<Vec<_>>(),
        ["- LATER a", "  DEADLINE: <2026-10-21 Wed .+1w>"]
    );
}

#[test]
fn catch_up_repeaters() {
    assert_eq!(
        toggle_task(
            "- TODO podlać\n  SCHEDULED: <2026-10-01 Thu ++1w>",
            0,
            TODAY
        ),
        "- TODO podlać\n  SCHEDULED: <2026-10-15 Thu ++1w>\n- DONE podlać ✅ 2026-10-14\n  SCHEDULED: <2026-10-01 Thu ++1w>"
    );
    assert_eq!(
        toggle_task("- TODO a\n  DEADLINE: <2026-10-20 Tue ++1d>", 0, TODAY)
            .split('\n')
            .nth(1),
        Some("  DEADLINE: <2026-10-21 Wed ++1d>")
    );
    assert_eq!(
        toggle_task("- TODO a\n  DEADLINE: <2026-10-01 Thu +1w>", 0, TODAY)
            .split('\n')
            .nth(1),
        Some("  DEADLINE: <2026-10-08 Thu +1w>")
    );
}

#[test]
fn recurring_in_callout_crlf() {
    assert_eq!(
        status(
            "> [!todo]\r\n> - [ ] x 🔁 every day 📅 2026-10-14\r\n",
            1,
            TaskStatus::Done
        ),
        "> [!todo]\r\n> - [ ] x 🔁 every day 📅 2026-10-15\r\n> - [x] x 🔁 every day 📅 2026-10-14 ✅ 2026-10-14\r\n"
    );
}

#[test]
fn recurring_parses_back() {
    let out = status(
        "- [ ] Faktura 📅 2026-10-20 🔁 every month ^f",
        0,
        TaskStatus::Done,
    );
    let n = parse(&out);
    assert_eq!(n.tasks.len(), 2);
    assert_eq!(n.tasks[0].status, TaskStatus::Todo);
    assert_eq!(n.tasks[0].due.unwrap().to_string(), "2026-11-20");
    assert!(n.tasks[0].done_date.is_none());
    assert_eq!(n.tasks[1].status, TaskStatus::Done);
    assert_eq!(n.tasks[1].due.unwrap().to_string(), "2026-10-20");
    assert_eq!(n.tasks[1].done_date, Some(TODAY));
    assert_eq!(n.block_ids.keys().collect::<Vec<_>>(), ["f"]);
}

// --- toggleTask ----------------------------------------------------------------------------------

#[test]
fn toggle() {
    assert_eq!(toggle_task("- [ ] a", 0, TODAY), "- [x] a ✅ 2026-10-14");
    assert_eq!(toggle_task("- [/] a", 0, TODAY), "- [x] a ✅ 2026-10-14");
    assert_eq!(toggle_task("- [>] a", 0, TODAY), "- [x] a ✅ 2026-10-14");
    assert_eq!(toggle_task("- [x] a ✅ 2026-10-01", 0, TODAY), "- [ ] a");
    assert_eq!(toggle_task("- [-] a ❌ 2026-10-01", 0, TODAY), "- [ ] a");
    assert_eq!(
        toggle_task("- WAITING a", 0, TODAY),
        "- DONE a ✅ 2026-10-14"
    );
    assert_eq!(toggle_task("- a", 0, TODAY), "- [ ] a");
    assert_eq!(toggle_task("```\nx\n```", 1, TODAY), "```\nx\n```");
}

// --- removeTaskMarker ("no status") --------------------------------------------------------------

#[test]
fn remove_marker() {
    let rows: &[(&str, &str, usize, &str)] = &[
        ("todo", "- [ ] Kupić mleko", 0, "- Kupić mleko"),
        ("doing", "- [/] Pisać raport", 0, "- Pisać raport"),
        ("deferred", "- [>] Odpisać Żanecie", 0, "- Odpisać Żanecie"),
        (
            "done date",
            "- [x] Zapłacić czynsz 📅 2026-10-10 ✅ 2026-10-09",
            0,
            "- Zapłacić czynsz 📅 2026-10-10",
        ),
        (
            "capital X, block id",
            "- [X] a ✅ 2026-10-01 ^id1",
            0,
            "- a ^id1",
        ),
        (
            "cancelled date",
            "- [-] Wizyta ❌ 2026-10-02 u dentysty",
            0,
            "- Wizyta u dentysty",
        ),
        ("custom character", "- [?] pytanie", 0, "- pytanie"),
        ("only a date", "- [x] ✅ 2026-10-14", 0, "- "),
        // A date right after the marker: one space stays between the list marker and the text.
        ("date first", "- [x] ✅ 2026-10-14 Pranie", 0, "- Pranie"),
        (
            "date first, logseq",
            "- DONE ✅ 2026-10-14 Pranie",
            0,
            "- Pranie",
        ),
        ("tab after the checkbox", "- [ ]\tżółw", 0, "- żółw"),
        ("byte order mark", "\u{feff}- [/] ą", 0, "\u{feff}- ą"),
        ("empty task", "- [ ] ", 0, "- "),
        ("ordered", "3. [ ] trzeci", 0, "3. trzeci"),
        (
            "star, nested",
            "- p\n  * [/] zagnieżdżone",
            1,
            "- p\n  * zagnieżdżone",
        ),
        (
            "continuation line targets the item",
            "- [ ] a\n  szczegóły",
            1,
            "- a\n  szczegóły",
        ),
        ("quote", "> - [ ] w cytacie", 0, "> - w cytacie"),
        (
            "callout",
            "> [!todo] Lista\n> - [x] ząb ✅ 2026-10-01",
            1,
            "> [!todo] Lista\n> - ząb",
        ),
        ("logseq todo", "- TODO zadzwonić", 0, "- zadzwonić"),
        (
            "logseq done",
            "- DONE zadzwonić ✅ 2026-10-01",
            0,
            "- zadzwonić",
        ),
        (
            "logseq waiting, priority",
            "- WAITING [#A] paczka",
            0,
            "- [#A] paczka",
        ),
        (
            "logseq planning kept",
            "- LATER a\n  SCHEDULED: <2026-10-15 Thu>",
            0,
            "- a\n  SCHEDULED: <2026-10-15 Thu>",
        ),
        (
            "dates in code kept",
            "- [x] użyj `✅ 2026-01-01` ✅ 2026-10-01",
            0,
            "- użyj `✅ 2026-01-01`",
        ),
        (
            "recurrence kept as written",
            "- [ ] podlać 🔁 co tydzień",
            0,
            "- podlać 🔁 co tydzień",
        ),
        (
            "comment tail kept",
            "- [x] zadanie ✅ 2026-10-14 %%notatka\nciąg%%",
            0,
            "- zadanie %%notatka\nciąg%%",
        ),
        (
            "crlf",
            "- [ ] a\r\n- [x] b ✅ 2026-10-01\r\nc",
            1,
            "- [ ] a\r\n- b\r\nc",
        ),
        ("not a task", "- zwykły punkt", 0, "- zwykły punkt"),
        ("paragraph", "Akapit", 0, "Akapit"),
        ("in code", "```\n- [ ] kod\n```", 1, "```\n- [ ] kod\n```"),
        ("heading", "# [ ] Nagłówek", 0, "# [ ] Nagłówek"),
        ("out of range", "- [ ] a", 3, "- [ ] a"),
        ("negative line", "- [ ] a", usize::MAX, "- [ ] a"),
        // Text that would open a block over the lines after it (the children's tasks would be
        // gone into code or a formula) keeps being text: its first character is escaped.
        (
            "fence text, child task",
            "- [ ] ```js\n  - [ ] dziecko ⏰ 2026-10-15 09:00\n- [ ] dalej",
            0,
            "- \\```js\n  - [ ] dziecko ⏰ 2026-10-15 09:00\n- [ ] dalej",
        ),
        ("fence text, last item", "- [ ] ```", 0, "- \\```"),
        (
            "tilde fence, done date",
            "- [x] ~~~ ✅ 2026-10-01\n  - [/] żółw",
            0,
            "- \\~~~\n  - [/] żółw",
        ),
        (
            "fence text, logseq",
            "- TODO ```py\n  - TODO dziecko",
            0,
            "- \\```py\n  - TODO dziecko",
        ),
        (
            "lone $$, child task",
            "- [ ] $$\n  - [ ] x\n  $$",
            0,
            "- \\$$\n  - [ ] x\n  $$",
        ),
        // What starts the text right after the marker stays, also when the parser masks it.
        (
            "code span first",
            "- [ ] `npm i` w katalogu",
            0,
            "- `npm i` w katalogu",
        ),
        ("code span first, logseq", "- TODO `a` b", 0, "- `a` b"),
        (
            "comment first",
            "- [ ] %%ważne%% zadzwonić",
            0,
            "- %%ważne%% zadzwonić",
        ),
        (
            "formula first, done date",
            "- [x] $x^2$ policzyć ✅ 2026-10-14",
            0,
            "- $x^2$ policzyć",
        ),
        (
            "date, then a code span",
            "- [x] ✅ 2026-10-14 `kod` ż",
            0,
            "- `kod` ż",
        ),
        (
            "code span is no fence",
            "- [ ] ```npm i``` w katalogu",
            0,
            "- ```npm i``` w katalogu",
        ),
        (
            "formula is no lone $$",
            "- [ ] $$x$$\n  - [ ] y",
            0,
            "- $$x$$\n  - [ ] y",
        ),
    ];
    for &(name, src, line, expected) in rows {
        let out = remove_task_marker(src, line);
        assert_eq!(out, expected, "{name}");
        // The task is gone (the others stay); an unchanged text had none there.
        let before = parse(src).tasks.len();
        let wanted = if out == src { before } else { before - 1 };
        assert_eq!(parse(&out).tasks.len(), wanted, "{name}");
    }
}

#[test]
fn remove_marker_then_status() {
    // Back from "no status": set_task_status makes the plain item a task again.
    let plain = remove_task_marker("- [x] Pranie ✅ 2026-10-01", 0);
    assert_eq!(plain, "- Pranie");
    assert_eq!(status(&plain, 0, TaskStatus::Deferred), "- [>] Pranie");
    assert_eq!(remove_task_marker(&plain, 0), plain);
}

#[test]
fn lines_that_cannot_become_tasks() {
    let rows: &[(&str, &str, usize)] = &[
        ("table header", "| a |\n|---|\n| 1 |", 0),
        ("table delimiter", "| a |\n|---|\n| 1 |", 1),
        ("table row", "| a |\n|---|\n| 1 |", 2),
        ("heading", "# Nagłówek", 0),
        ("setext text", "Tytuł\n===", 0),
        ("setext underline", "Tytuł\n===", 1),
        ("rule", "---", 0),
        ("rule stars", "***", 0),
        ("callout header", "> [!note] Uwaga\n> treść", 0),
        ("heading in callout", "> [!note] Uwaga\n> ## Śródtytuł", 1),
        ("id line", "```\nx\n```\n^kod", 3),
        ("html", "<div>\nx\n</div>", 1),
    ];
    for &(name, src, line) in rows {
        assert_eq!(status(src, line, TaskStatus::Todo), src, "{name}");
        assert_eq!(toggle_task(src, line, TODAY), src, "{name}");
    }
}

#[test]
fn blank_lines_in_callouts() {
    assert_eq!(
        toggle_task("> [!todo] Lista\n> ", 1, TODAY),
        "> [!todo] Lista\n> - [ ] "
    );
    assert_eq!(
        toggle_task("> [!todo] Lista\n>", 1, TODAY),
        "> [!todo] Lista\n> - [ ] "
    );
    assert_eq!(
        toggle_task("> > zagnieżdżony\n> >", 1, TODAY),
        "> > zagnieżdżony\n> > - [ ] "
    );
    assert_eq!(
        toggle_task("> > zagnieżdżony", 0, TODAY),
        "> > - [ ] zagnieżdżony"
    );
    assert_eq!(
        toggle_task("> [!note]\n> > cytat w callout", 1, TODAY),
        "> [!note]\n> > - [ ] cytat w callout"
    );
}

#[test]
fn tasks_in_plain_quotes() {
    assert_eq!(
        toggle_task(
            "> Cytat\n> - [ ] zadanie 🔁 every day 📅 2026-10-14",
            1,
            TODAY
        ),
        "> Cytat\n> - [ ] zadanie 🔁 every day 📅 2026-10-15\n> - [x] zadanie 🔁 every day 📅 2026-10-14 ✅ 2026-10-14"
    );
}

#[test]
fn hidden_comment_lines() {
    let src = "Tekst %%ukryty\nkomentarz\n\nkoniec%% widoczny";
    for line in [1, 2, 3] {
        assert_eq!(status(src, line, TaskStatus::Todo), src);
        assert_eq!(toggle_task(src, line, TODAY), src);
    }
}

#[test]
fn tasks_around_comments() {
    assert_eq!(
        toggle_task("%%\nx\n%% - [ ] zadanie", 2, TODAY),
        "%%\nx\n%% - [x] zadanie ✅ 2026-10-14"
    );
    let done = toggle_task("- [ ] zadanie %%notatka\nciąg%%", 0, TODAY);
    assert_eq!(done, "- [x] zadanie ✅ 2026-10-14 %%notatka\nciąg%%");
    let n = parse(&done);
    assert_eq!(n.tasks[0].status, TaskStatus::Done);
    assert_eq!(n.tasks[0].done_date, Some(TODAY));
    assert_eq!(n.tasks[0].text, "zadanie");
    assert_eq!(
        toggle_task(&done, 0, TODAY),
        "- [ ] zadanie %%notatka\nciąg%%"
    );
    assert_eq!(
        toggle_task("- [ ] a 📅 2026-10-14 🔁 every day %%x\ny%%", 0, TODAY),
        "- [ ] a 📅 2026-10-15 🔁 every day\n- [x] a 📅 2026-10-14 🔁 every day ✅ 2026-10-14 %%x\ny%%"
    );
}

#[test]
fn unclosed_fence_blank_lines() {
    let src = "Tekst\n```\nkod\n\n";
    assert_eq!(toggle_task(src, 3, TODAY), src);
    assert_eq!(toggle_task(src, 4, TODAY), src);
    let callout = "> [!note]\n> ```\n> kod\n>\n\n";
    assert_eq!(toggle_task(callout, 3, TODAY), callout);
    assert_eq!(
        toggle_task(callout, 4, TODAY),
        "> [!note]\n> ```\n> kod\n>\n- [ ] \n"
    );
    assert_eq!(
        toggle_task("```\nkod\n```\n", 3, TODAY),
        "```\nkod\n```\n- [ ] "
    );
}

/// Rust only: a checkbox character of several bytes is replaced by its whole byte range.
#[test]
fn multibyte_checkbox() {
    assert_eq!(
        status("- [ą] żółw", 0, TaskStatus::Done),
        "- [x] żółw ✅ 2026-10-14"
    );
    assert_eq!(
        toggle_task("- [ą] żółw", 0, TODAY),
        "- [x] żółw ✅ 2026-10-14"
    );
    assert_eq!(remove_task_marker("- [ą] żółw", 0), "- żółw");
    assert_eq!(
        status("- [ą] a 🔁 every day 📅 2026-10-14", 0, TaskStatus::Done),
        "- [ ] a 🔁 every day 📅 2026-10-15\n- [x] a 🔁 every day 📅 2026-10-14 ✅ 2026-10-14"
    );
}

/// Rust only (known difference): a multi-line `%%comment%%` that starts in a plain line's
/// indentation (after its quote markers or a byte order mark) — the C++ slices past the visible
/// part there (`QString::first()` beyond its size: an assertion in debug builds); the Rust writes
/// the marker at the start of the visible part and keeps the indentation with the comment.
#[test]
fn comment_in_indentation() {
    assert_eq!(toggle_task("  %%x\ny%%", 0, TODAY), "- [ ]   %%x\ny%%");
    assert_eq!(
        status("  %%x\ny%%", 0, TaskStatus::Done),
        "- [x] ✅ 2026-10-14  %%x\ny%%"
    );
    assert_eq!(toggle_task("> %%x\ny%%", 0, TODAY), "> - [ ]  %%x\ny%%");
    assert_eq!(toggle_task("> > %%x\ny%%", 0, TODAY), "> > - [ ]  %%x\ny%%");
    assert_eq!(
        toggle_task("\u{feff}  %%a\nb%%", 0, TODAY),
        "\u{feff}- [ ]   %%a\nb%%"
    );
}

// --- block ids -----------------------------------------------------------------------------------

#[test]
fn generated_ids() {
    let mut ids = HashSet::new();
    for _ in 0..200 {
        let id = generate_block_id();
        assert!(is_generated_id(&id), "{id}");
        ids.insert(id);
    }
    assert!(ids.len() > 190);
}

#[test]
fn existing_ids() {
    let r = ensure_block_id("- a ^abc\n  more", 1);
    assert_eq!(r.content, "- a ^abc\n  more");
    assert_eq!(r.id, "abc");
    let r = ensure_block_id("- a\n  id:: 6f1c", 0);
    assert_eq!(r.content, "- a\n  id:: 6f1c");
    assert_eq!(r.id, "6f1c");
    assert_eq!(ensure_block_id("| a | b |\n|---|---|\n^tbl", 0).id, "tbl");
}

#[test]
fn first_line_placements() {
    let li = ensure_block_id("- a\n  more\n  - child", 1);
    assert!(is_generated_id(&li.id));
    assert_eq!(li.content, format!("- a ^{}\n  more\n  - child", li.id));
    let h = ensure_block_id("## Tytuł ##  ", 0);
    assert_eq!(h.content, format!("## Tytuł ## ^{}", h.id));
    let c = ensure_block_id("> [!note] T\n> body", 0);
    assert_eq!(c.content, format!("> [!note] T ^{}\n> body", c.id));
    assert!(resolves(&c.content, &c.id, 0));
}

#[test]
fn last_line_placements() {
    let p = ensure_block_id("p1\np2\n\nx", 0);
    assert_eq!(p.content, format!("p1\np2 ^{}\n\nx", p.id));
    assert!(resolves(&p.content, &p.id, 0));
    let q = ensure_block_id("> a\n> b", 0);
    assert_eq!(q.content, format!("> a\n> b ^{}", q.id));
}

#[test]
fn separate_id_lines() {
    let code = ensure_block_id("```\nx\n```\nafter", 1);
    assert_eq!(code.content, format!("```\nx\n```\n^{}\n\nafter", code.id));
    let n = parse(&code.content);
    assert_eq!(n.blocks[n.block_ids[&code.id]].kind, BlockKind::Code);
    let table = ensure_block_id("| a | b |\r\n|---|---|\r\n| 1 | 2 |", 2);
    assert_eq!(
        table.content,
        format!("| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n^{}", table.id)
    );
    let t = parse(&table.content);
    assert_eq!(t.blocks[t.block_ids[&table.id]].kind, BlockKind::Table);
}

#[test]
fn idempotent_and_taken_ids() {
    let first = ensure_block_id("- zadanie", 0);
    let again = ensure_block_id(&first.content, 0);
    assert_eq!(again.content, first.content);
    assert_eq!(again.id, first.id);
    let calls = Cell::new(0);
    let avoided = ensure_block_id_with("- x", 0, |_| {
        calls.set(calls.get() + 1);
        calls.get() < 3
    });
    assert_eq!(calls.get(), 3);
    assert!(is_generated_id(&avoided.id));
}

#[test]
fn ids_for_copied_links() {
    // "Copy block reference" on every kind of block (docs/SYNTAX.md §2 "Copied links").
    let tagged = ensure_block_id("## Plan #praca\n\nTekst", 0);
    assert_eq!(
        tagged.content,
        format!("## Plan #praca ^{}\n\nTekst", tagged.id)
    );
    assert!(resolves(&tagged.content, &tagged.id, 0));
    // CRLF stays byte for byte; only the heading line gets the id.
    let crlf = "# Tytuł\r\n\r\n## Zażółć gęślą jaźń\r\n\r\nKoniec\r\n";
    let heading = ensure_block_id(crlf, 2);
    assert_eq!(
        heading.content,
        format!(
            "# Tytuł\r\n\r\n## Zażółć gęślą jaźń ^{}\r\n\r\nKoniec\r\n",
            heading.id
        )
    );
    // A Logseq heading item.
    let item = ensure_block_id("- ## Zakupy\n\t- chleb", 0);
    assert_eq!(item.content, format!("- ## Zakupy ^{}\n\t- chleb", item.id));
    assert!(resolves(&item.content, &item.id, 0));
    // A callout's title line, a multi-line Polish paragraph (the id on its last line).
    let callout = ensure_block_id("> [!tip] Wskazówka\n> Pij wodę.", 0);
    assert_eq!(
        callout.content,
        format!("> [!tip] Wskazówka ^{}\n> Pij wodę.", callout.id)
    );
    let para = ensure_block_id("Pierwsza linia akapitu,\ndruga ze źdźbłem.\n\nInny", 0);
    assert_eq!(
        para.content,
        format!(
            "Pierwsza linia akapitu,\ndruga ze źdźbłem. ^{}\n\nInny",
            para.id
        )
    );
    assert!(resolves(&para.content, &para.id, 0));
    // The first line of a quote with nested items.
    let quote = ensure_block_id("> Cytat\n> - punkt\n\nDalej", 0);
    assert!(resolves(&quote.content, &quote.id, 0));
    assert_eq!(
        quote.content,
        format!("> Cytat ^{}\n> - punkt\n\nDalej", quote.id)
    );
    // A Logseq UUID is the id as it is: nothing written.
    let uuid = "6f1c0e2a-1b2c-4d5e-8f90-a1b2c3d4e5f6";
    let logseq = format!("- zadanie\n  id:: {uuid}\n- inne");
    let existing = ensure_block_id(&logseq, 0);
    assert_eq!(existing.id, uuid);
    assert_eq!(existing.content, logseq);
    // Ids already used elsewhere (is_taken) are never given: the first candidates refused.
    let refused = RefCell::new(HashSet::new());
    let fresh = ensure_block_id_with("- nowy", 0, |id| {
        let mut r = refused.borrow_mut();
        if r.len() < 5 {
            r.insert(id.to_string());
            return true;
        }
        false
    });
    assert!(is_generated_id(&fresh.id));
    assert!(!refused.borrow().contains(&fresh.id));
}

#[test]
fn item_opening_fence() {
    let r = ensure_block_id("- ```\n  code\n  ```", 0);
    assert_eq!(r.content, format!("- ```\n  code\n  ```\n  ^{}", r.id));
    assert!(resolves(&r.content, &r.id, 0));
}

#[test]
fn no_id_possible() {
    for (src, line) in [
        ("a\n\nb", 1),
        ("---\nx: 1\n---\n", 1),
        ("", 0),
        ("Tekst\n\n```js\nconst a = 1;\n", 3),
        ("> [!note]\n> ```\n> kod", 2),
        ("a %%b\n\nc%%", 0),
    ] {
        let r = ensure_block_id(src, line);
        assert_eq!(r.content, src);
        assert!(r.id.is_empty(), "{src:?}");
    }
}

#[test]
fn quote_with_nested_blocks() {
    let src = "> - a\n> - b\n>\n> tekst\n\nPo";
    let r = ensure_block_id(src, 2);
    assert_eq!(
        r.content,
        format!("> - a\n> - b\n>\n> tekst\n\n^{}\n\nPo", r.id)
    );
    let n = parse(&r.content);
    assert_eq!(n.blocks[n.block_ids[&r.id]].kind, BlockKind::Quote);
    assert_eq!(n.blocks[n.block_ids[&r.id]].line, 0);
    let r3 = ensure_block_id("> - a\n>\n> - b\n## Dalej", 1);
    assert_eq!(
        r3.content,
        format!("> - a\n>\n> - b\n\n^{}\n\n## Dalej", r3.id)
    );
    let n3 = parse(&r3.content);
    assert_eq!(n3.blocks[n3.block_ids[&r3.id]].end_line, 4);
    let r2 = ensure_block_id(src, 1);
    assert_eq!(
        r2.content,
        format!("> - a\n> - b ^{}\n>\n> tekst\n\nPo", r2.id)
    );
    let n2 = parse(&r2.content);
    assert_eq!(n2.blocks[n2.block_ids[&r2.id]].kind, BlockKind::ListItem);
}

#[test]
fn html_id_lines() {
    let r = ensure_block_id("<div>\nśrodek\n</div>\n\nDalej", 1);
    assert_eq!(
        r.content,
        format!("<div>\nśrodek\n</div>\n\n^{}\n\nDalej", r.id)
    );
    assert!(resolves(&r.content, &r.id, 0));
    let r2 = ensure_block_id("<script>\nx()\n</script>\nDalej", 0);
    assert_eq!(
        r2.content,
        format!("<script>\nx()\n</script>\n\n^{}\n\nDalej", r2.id)
    );
    assert!(resolves(&r2.content, &r2.id, 0));
}

#[test]
fn comment_fallbacks() {
    let r = ensure_block_id("- zadanie %%początek\n  komentarza%% koniec", 0);
    assert_eq!(
        r.content,
        format!("- zadanie %%początek\n  komentarza%% koniec ^{}", r.id)
    );
    assert!(resolves(&r.content, &r.id, 0));
    let p = ensure_block_id("pierwsza\ndruga %%komentarz\n\nciąg dalszy%%", 1);
    assert_eq!(
        p.content,
        format!("pierwsza ^{}\ndruga %%komentarz\n\nciąg dalszy%%", p.id)
    );
    assert!(resolves(&p.content, &p.id, 0));
}

// --- listItemRange -------------------------------------------------------------------------------

#[test]
fn list_item_ranges() {
    let range = |from, to| Some(TextRange { from, to });
    let src = "- a\n  - b\n    more b\n  - c\n- d\n\ntext";
    let idx = |s: &str| src.find(s).unwrap();
    assert_eq!(list_item_range(src, 0), range(0, idx("\n- d")));
    let b = idx("  - b");
    assert_eq!(list_item_range(src, 1), range(b, idx("\n  - c")));
    assert_eq!(list_item_range(src, 2), range(b, idx("\n  - c")));
    assert_eq!(list_item_range(src, 4), range(idx("- d"), idx("- d") + 3));
    assert!(list_item_range(src, 5).is_none());
    assert!(list_item_range(src, 6).is_none());
    assert!(list_item_range(src, 99).is_none());
    assert_eq!(list_item_range("- a\r\n  - b\r\n- c", 0), range(0, 10));
    let callout = "> [!todo]\n> - a\n>   - b\n> - c";
    assert_eq!(
        list_item_range(callout, 1),
        range(10, callout.find("\n> - c").unwrap())
    );
}

// --- renameLinks ---------------------------------------------------------------------------------

#[test]
fn rename_wiki() {
    assert_eq!(
        rename_links(
            "[[Old]] [[Old|alias]] [[Old#Nagłówek]] [[Old#^abc]] ![[Old]] ![[Old#^abc|x]]",
            "Old",
            "Nowa strona",
            "",
            ""
        ),
        "[[Nowa strona]] [[Nowa strona|alias]] [[Nowa strona#Nagłówek]] [[Nowa strona#^abc]] ![[Nowa strona]] ![[Nowa strona#^abc|x]]"
    );
    assert_eq!(
        rename_links("[[żółw]] [[ŻÓŁW|Ż]]", "Żółw", "Kot", "", ""),
        "[[Kot]] [[Kot|Ż]]"
    );
    assert_eq!(rename_links("[[żółw]]", "żółw", "Kot", "", ""), "[[Kot]]");
    assert_eq!(
        rename_links("[[ Old ]] [[Old.md]] | [[Old\\|a]] |", "Old", "New", "", ""),
        "[[ New ]] [[New.md]] | [[New\\|a]] |"
    );
}

#[test]
fn rename_path_qualified() {
    assert_eq!(
        rename_links(
            "[[Projekty/Old]] [[projekty/old#h|x]] [[Inne/Old]] [[Old]]",
            "Old",
            "New",
            "Projekty/Old.md",
            "Archiwum/New.md"
        ),
        "[[Archiwum/New]] [[Archiwum/New#h|x]] [[Inne/Old]] [[New]]"
    );
    assert_eq!(
        rename_links("[[Dom/Old]]", "Old", "New", "Projekty/Dom/Old.md", ""),
        "[[Dom/New]]"
    );
    assert_eq!(
        rename_links(
            "[[a/Note]] [[Note]]",
            "Note",
            "Note",
            "a/Note.md",
            "b/Note.md"
        ),
        "[[b/Note]] [[Note]]"
    );
}

#[test]
fn rename_skips_code_and_comments() {
    let src = "[[Older]] [[#Old]] `[[Old]]` %% [[Old]] %%\n```\n[[Old]]\n```\n    [[Old]]";
    let expected = src.replace("    [[Old]]", "    [[New]]");
    assert_eq!(rename_links(src, "Old", "New", "", ""), expected);
}

#[test]
fn rename_markdown_links() {
    assert_eq!(
        rename_links(
            "[x](Old.md) ![i](Old.md#^b) [y](./Old.md#Sekcja%201)",
            "Old",
            "Nowa nazwa",
            "",
            ""
        ),
        "[x](Nowa%20nazwa.md) ![i](Nowa%20nazwa.md#^b) [y](./Nowa%20nazwa.md#Sekcja%201)"
    );
    assert_eq!(
        rename_links(
            "[a](folder/Old%20Name.md) [b](<folder/Old Name.md>) [c](other/Old%20Name.md)",
            "Old Name",
            "New",
            "folder/Old Name.md",
            "dest/New.md"
        ),
        "[a](dest/New.md) [b](<dest/New.md>) [c](other/Old%20Name.md)"
    );
    let external = "[a](https://x.pl/Old.md) [b](Old.png) [c](mailto:Old)";
    assert_eq!(rename_links(external, "Old", "New", "", ""), external);
    // Review regression: '#' would start a fragment and '%XX' would be decoded, so both are
    // percent-encoded (pages synced from other apps may use them); the links parse back.
    let renamed = rename_links("[x](Old.md#H) [y](<Old.md>)", "Old", "C# 100%41", "", "");
    assert_eq!(renamed, "[x](C%23%20100%2541.md#H) [y](<C%23 100%2541.md>)");
    let note = parse(&renamed);
    assert_eq!(note.links.len(), 2);
    assert_eq!(note.links[0].target, "C# 100%41.md");
    assert_eq!(note.links[0].heading, "H");
    assert_eq!(note.links[1].target, "C# 100%41.md");
}

#[test]
fn rename_misc() {
    let src = "Brak linków.\r\n[[Inna]]";
    assert_eq!(rename_links(src, "Old", "New", "", ""), src);
    assert_eq!(rename_links("[[Old]]", "", "New", "", ""), "[[Old]]");
    assert_eq!(rename_links("[[Old]]", "Old", "Old", "", ""), "[[Old]]");
    assert_eq!(
        rename_links(
            "---\r\nup: \"[[Old]]\"\r\n---\r\n- [[Old]]\r\n",
            "Old",
            "New",
            "",
            ""
        ),
        "---\r\nup: \"[[New]]\"\r\n---\r\n- [[New]]\r\n"
    );
}

#[test]
fn rename_keeps_written_form() {
    assert_eq!(
        rename_links(
            "[d](../folder/Old%20Name.md#H) [e](./Old%20Name.md)",
            "Old Name",
            "Nowa nazwa",
            "folder/Old Name.md",
            "folder/Nowa nazwa.md"
        ),
        "[d](../folder/Nowa%20nazwa.md#H) [e](./Nowa%20nazwa.md)"
    );
    assert_eq!(
        rename_links(
            "[[b/Old]] [[a/b/Old|x]] ![[b/Old#^id]]",
            "Old",
            "Nowy",
            "a/b/Old.md",
            "a/b/Nowy.md"
        ),
        "[[b/Nowy]] [[a/b/Nowy|x]] ![[b/Nowy#^id]]"
    );
    assert_eq!(
        rename_links(
            "[[b/Old]] [x](b/Old.md)",
            "Old",
            "Nowy",
            "a/b/Old.md",
            "c/Nowy.md"
        ),
        "[[c/Nowy]] [x](c/Nowy.md)"
    );
    assert_eq!(
        rename_links("[[Old]] [x](Old.md)", "Old", "", "", ""),
        "[[Old]] [x](Old.md)"
    );
    assert_eq!(rename_links("[[Old]]", "Old", "   ", "", ""), "[[Old]]");
}

// --- renameTags ----------------------------------------------------------------------------------

#[test]
fn rename_tags_rows() {
    let rows: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
        (
            "any case",
            "- #Dom #dom #DOM i #domek #dom/łazienka #Domy",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "- #Mieszkanie #Mieszkanie #Mieszkanie i #domek #dom/łazienka #Domy",
        ),
        (
            "bracket form kept",
            "#[[Dom]] #[[ dom ]] #[[Domek]]",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "#[[Mieszkanie]] #[[Mieszkanie]] #[[Domek]]",
        ),
        (
            "to two words",
            "(#dom) #[[dom]]",
            "Dom",
            "Nowy dom",
            "",
            "",
            "(#[[Nowy dom]]) #[[Nowy dom]]",
        ),
        (
            "to no simple tag",
            "#dom, #dom.",
            "Dom",
            "C++",
            "",
            "",
            "#[[C++]], #[[C++]].",
        ),
        (
            "trailing slash",
            "#dom/ i #dom//",
            "dom",
            "Dom2",
            "",
            "",
            "#Dom2/ i #Dom2//",
        ),
        (
            "polish",
            "#Łąka #łąka #laka",
            "Łąka",
            "Polana",
            "",
            "",
            "#Polana #Polana #laka",
        ),
        ("case only", "#dom", "dom", "Dom", "", "", "#Dom"),
        (
            "never in code, comments, formulas",
            "`#dom` %% #dom %% <!-- #dom --> $a #dom b$ https://x.pl/#dom [[x#dom]]\n```\n#dom\n```\n# Dom",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "`#dom` %% #dom %% <!-- #dom --> $a #dom b$ https://x.pl/#dom [[x#dom]]\n```\n#dom\n```\n# Dom",
        ),
        (
            "property items",
            "- zadanie\n  tags:: dom, praca, \"Dom\", #dom, a,#dom",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "- zadanie\n  tags:: Mieszkanie, praca, \"Mieszkanie\", #Mieszkanie, a,#Mieszkanie",
        ),
        (
            "property link left to renameLinks",
            "tags:: [[Dom]], dom",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "tags:: [[Dom]], Mieszkanie",
        ),
        (
            "property name with comma",
            "tag:: dom, praca",
            "Dom",
            "Kowalski, Jan",
            "",
            "",
            "tag:: [[Kowalski, Jan]], praca",
        ),
        (
            "other property",
            "- x\n  typ:: #dom\n  opis:: dom",
            "dom",
            "Dom2",
            "",
            "",
            "- x\n  typ:: #Dom2\n  opis:: dom",
        ),
        (
            "frontmatter flow",
            "---\ntags: [dom, praca, \"Dom\", '#dom']\n---\n- #dom",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "---\ntags: [Mieszkanie, praca, \"Mieszkanie\", '#Mieszkanie']\n---\n- #Mieszkanie",
        ),
        (
            "frontmatter block crlf",
            "---\r\ntags:\r\n  - dom # mój dom\r\n  - \"praca\"\r\nstatus: x\r\n---\r\n",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "---\r\ntags:\r\n  - Mieszkanie # mój dom\r\n  - \"praca\"\r\nstatus: x\r\n---\r\n",
        ),
        (
            "frontmatter quoted scalar",
            "---\ntags: \"dom\"\n---\n",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "---\ntags: \"Mieszkanie\"\n---\n",
        ),
        (
            "frontmatter scalar",
            "---\ntags: dom, praca\n---\n",
            "Dom",
            "Mieszkanie",
            "",
            "",
            "---\ntags: Mieszkanie, praca\n---\n",
        ),
        (
            "path in place",
            "#Projekty/Dom #projekty/dom #Inne/Dom #dom",
            "Dom",
            "Mieszkanie",
            "Projekty/Dom.md",
            "Projekty/Mieszkanie.md",
            "#Projekty/Mieszkanie #projekty/Mieszkanie #Inne/Dom #Mieszkanie",
        ),
        (
            "path suffix",
            "#Stare/Dom #Dom",
            "Dom",
            "Stary dom",
            "Archiwum/Stare/Dom.md",
            "",
            "#[[Stare/Stary dom]] #[[Stary dom]]",
        ),
        (
            "move keeps the name",
            "#Projekty/Dom #Dom #[[Projekty/Dom]]",
            "Dom",
            "Dom",
            "Projekty/Dom.md",
            "Archiwum/Dom.md",
            "#Archiwum/Dom #Dom #[[Archiwum/Dom]]",
        ),
        (
            "path only",
            "#dom #Projekty/Dom",
            "",
            "Mieszkanie",
            "Projekty/Dom.md",
            "Projekty/Mieszkanie.md",
            "#dom #Projekty/Mieszkanie",
        ),
        (
            "crlf kept",
            "- #dom\r\n- tekst\r\n\r\n",
            "dom",
            "Mieszkanie",
            "",
            "",
            "- #Mieszkanie\r\n- tekst\r\n\r\n",
        ),
        (
            "malformed unchanged",
            "#[[Dom #[[Dom|x]] #[[ ]] #[[Dom]x]]",
            "Dom",
            "Nowy",
            "",
            "",
            "#[[Dom #[[Dom|x]] #[[ ]] #[[Dom]x]]",
        ),
        ("empty old name", "#dom", "", "Nowy", "", "", "#dom"),
        ("empty new name", "#dom", "dom", "  ", "", "", "#dom"),
        (
            "new name no tag can hold",
            "#dom #[[dom]]\ntags:: dom",
            "dom",
            "a|b",
            "",
            "",
            "#dom #[[dom]]\ntags:: dom",
        ),
        ("same name", "#Dom #dom", "Dom", "Dom", "", "", "#Dom #dom"),
    ];
    for &(name, content, old_name, new_name, old_path, new_path, expected) in rows {
        let renamed = rename_tags(content, old_name, new_name, old_path, new_path, None);
        assert_eq!(renamed, expected, "{name}");
        // tags_to_rename lists what changes: none exactly when nothing changes.
        assert_eq!(
            tags_to_rename(content, old_name, new_name, old_path, new_path, None).is_empty(),
            renamed == content,
            "{name}"
        );
        // Idempotent.
        assert_eq!(
            rename_tags(&renamed, old_name, new_name, old_path, new_path, None),
            renamed,
            "{name}"
        );
    }
}

// `naming` says which tags name the renamed page (the index's tagsNaming()): with
// Archiwum/Stare/Dom.md next to the shorter Inne/Stare/Dom.md, #dom and the path suffix
// #Stare/Dom name the other page and stay.
#[test]
fn rename_tags_only_naming() {
    let content = "---\ntags: [dom, Archiwum/Stare/Dom]\n---\n- #Stare/Dom i #Archiwum/Stare/Dom, #dom\n  tags:: dom, archiwum/stare/dom\n";
    let keys = ["archiwum/stare/dom"];
    let naming = |key: &str| keys.contains(&key);
    let old_path = "Archiwum/Stare/Dom.md";
    assert_eq!(
        rename_tags(content, "Dom", "Stary", old_path, "", Some(&naming)),
        "---\ntags: [dom, Archiwum/Stare/Stary]\n---\n- #Stare/Dom i #Archiwum/Stare/Stary, #dom\n  tags:: dom, archiwum/stare/Stary\n"
    );
    assert_eq!(
        tags_to_rename(content, "Dom", "Stary", old_path, "", Some(&naming)).len(),
        3
    );
    // Without it every tag the names match changes.
    assert_eq!(
        rename_tags(content, "Dom", "Stary", old_path, "", None),
        "---\ntags: [Stary, Archiwum/Stare/Stary]\n---\n- #Stare/Stary i #Archiwum/Stare/Stary, #Stary\n  tags:: Stary, archiwum/stare/Stary\n"
    );
    // A filter accepting nothing changes nothing.
    let nothing = |_: &str| false;
    assert_eq!(
        rename_tags(content, "Dom", "Stary", old_path, "", Some(&nothing)),
        content
    );
    // A form the scan does not place goes through the filter too.
    let nested = "---\ntags: [dom, {a: 1}]\n---\n";
    assert_eq!(
        rename_tags(nested, "dom", "Mieszkanie", "", "", Some(&naming)),
        nested
    );
}

// A frontmatter value the items cannot express: the key is written anew (the page keeps its
// tags, now with the new name).
#[test]
fn rename_tags_rewrites_frontmatter_key() {
    let content = "---\ntitle: Notatka\ntags: dom praca # dwa tagi\nstatus: x\n---\n- #dom\n";
    let renamed = rename_tags(content, "Dom", "Nowy dom", "", "", None);
    let note = parse(&renamed);
    assert_eq!(note.tags, ["nowy dom", "praca"]);
    assert!(renamed.starts_with("---\ntitle: Notatka\n"), "{renamed}");
    assert!(
        renamed.contains("\nstatus: x\n---\n- #[[Nowy dom]]\n"),
        "{renamed}"
    );
    assert_eq!(
        tags_to_rename(content, "Dom", "Nowy dom", "", "", None).len(),
        2
    );
    // A form the scan does not place: the names are still renamed.
    let nested = "---\ntags: [dom, {a: 1}]\n---\n";
    let renamed_nested = rename_tags(nested, "dom", "Mieszkanie", "", "", None);
    assert_eq!(parse(&renamed_nested).tags, ["mieszkanie"]);
    let unplaced = tags_to_rename(nested, "dom", "Mieszkanie", "", "", None);
    assert_eq!(unplaced.len(), 1);
    assert_eq!((unplaced[0].from, unplaced[0].to), (NO_RANGE, NO_RANGE));
}

// Together with rename_links, as the workspace's page rename runs them: every reference follows.
#[test]
fn rename_links_and_tags() {
    let content = "---\naliases: [x]\ntags: [Dom, \"[[Dom]]\"]\n---\n- [[Dom]] i #dom\n  tags:: [[Dom]], dom\n- `#dom` #domek\n";
    let renamed = rename_tags(
        &rename_links(content, "Dom", "Mój dom", "", ""),
        "Dom",
        "Mój dom",
        "",
        "",
        None,
    );
    assert_eq!(
        renamed,
        "---\naliases: [x]\ntags: [Mój dom, \"[[Mój dom]]\"]\n---\n- [[Mój dom]] i #[[Mój dom]]\n  tags:: [[Mój dom]], Mój dom\n- `#dom` #domek\n"
    );
    assert_eq!(parse(&renamed).tags, ["mój dom", "domek"]);
}

// --- retargetLinks / retargetTags (what a move writes) -------------------------------------------

/// Edits for the links of `content` (parse_note order) numbered in `targets`.
fn edits_for(content: &str, targets: &BTreeMap<usize, String>) -> Vec<LinkEdit> {
    let note = parse_note("", content, &VaultConfig::default(), &TimeZone::UTC);
    targets
        .iter()
        .filter_map(|(&k, v)| {
            note.links.get(k).map(|l| LinkEdit {
                from: l.from,
                to: l.to,
                new_target: v.clone(),
            })
        })
        .collect()
}

#[test]
fn retarget_links_rows() {
    let rows: &[(&str, &str, &[&str], &str)] = &[
        (
            "bare to path",
            "- [[Dom]] i [[Ogród]]",
            &["0=Projekty/Dom"],
            "- [[Projekty/Dom]] i [[Ogród]]",
        ),
        (
            "alias, heading, block, embed kept",
            "[[Dom|mój dom]] [[Dom#Kuchnia]] [[Dom#^abc123]] ![[Dom#^abc123|x]] ![[plan.png]]",
            &[
                "0=Projekty/Dom",
                "1=Projekty/Dom",
                "2=Projekty/Dom",
                "3=Projekty/Dom",
                "4=Archiwum/plan.png",
            ],
            "[[Projekty/Dom|mój dom]] [[Projekty/Dom#Kuchnia]] [[Projekty/Dom#^abc123]] ![[Projekty/Dom#^abc123|x]] ![[Archiwum/plan.png]]",
        ),
        (
            "blanks and table pipe kept",
            "| [[ Dom ]] | [[Dom\\|alias]] |",
            &["0=Projekty/Dom", "1=Projekty/Dom"],
            "| [[ Projekty/Dom ]] | [[Projekty/Dom\\|alias]] |",
        ),
        (
            "polish names",
            "[[Żółw]] [[łąka]]",
            &["0=Zwierzęta/Żółw", "1=Łąki/Łąka"],
            "[[Zwierzęta/Żółw]] [[Łąki/Łąka]]",
        ),
        (
            "markdown plain dest encoded",
            "[a](Mój%20dom.md) ![b](plan.png) [c](Dom.md#Sekcja%201)",
            &[
                "0=Projekty/Mój dom.md",
                "1=Archiwum (stare)/plan.png",
                "2=Projekty/Dom.md",
            ],
            "[a](Projekty/Mój%20dom.md) ![b](Archiwum%20%28stare%29/plan.png) [c](Projekty/Dom.md#Sekcja%201)",
        ),
        (
            "markdown angle dest",
            "[a](<Mój dom.md>) [b](<x.md#H>)",
            &["0=Projekty/Mój dom.md", "1=a<b>/C# 100%.md"],
            "[a](<Projekty/Mój dom.md>) [b](<a%3Cb%3E/C%23 100%25.md#H>)",
        ),
        // The percent-encoding as written: letters beyond ASCII (upper or lower case hex), %20
        // in angle brackets.
        (
            "markdown encoded letters kept encoded",
            "[a](Projekty/%C5%BB%C3%B3%C5%82w.md) [b](%c5%bc.md) [c](<M%C3%B3j%20dom.md>)",
            &[
                "0=Archiwum/Żółw nowy.md",
                "1=Nowe/żółć.md",
                "2=Projekty/Mój dom.md",
            ],
            "[a](Archiwum/%C5%BB%C3%B3%C5%82w%20nowy.md) [b](Nowe/%c5%bc%c3%b3%c5%82%c4%87.md) [c](<Projekty/M%C3%B3j%20dom.md>)",
        ),
        (
            "markdown letters as they are, emoji",
            "[a](Ł%C4%85ka.md) [b](Łąka.md)",
            &["0=Łąki/Łąka 🌼.md", "1=Łąki/Łąka 🌼.md"],
            "[a](%C5%81%C4%85ki/%C5%81%C4%85ka%20%F0%9F%8C%BC.md) [b](Łąki/Łąka%20🌼.md)",
        ),
        (
            "markdown relative",
            "[a](../Dom.md) [b](./Dom.md \"tytuł\")",
            &["0=Archiwum/Dom.md", "1=Archiwum/Dom.md"],
            "[a](Archiwum/Dom.md) [b](Archiwum/Dom.md \"tytuł\")",
        ),
        (
            "same target unchanged",
            "[[Dom]] [x](Dom.md)",
            &["0=Dom", "1=Dom.md"],
            "[[Dom]] [x](Dom.md)",
        ),
        (
            "crlf and bom kept",
            "\u{feff}---\r\nup: \"[[Dom]]\"\r\n---\r\n- [[Dom]]\r\n- tekst\r\n",
            &["0=Projekty/Dom", "1=Projekty/Dom"],
            "\u{feff}---\r\nup: \"[[Projekty/Dom]]\"\r\n---\r\n- [[Projekty/Dom]]\r\n- tekst\r\n",
        ),
        (
            "invalid targets ignored",
            "[[a]] [[b]] [[c]] [[d]] [[e]] [x](f.md)",
            &["0=", "1=x|y", "2=x#y", "3=x]]y", "4=x\ny", "5=  "],
            "[[a]] [[b]] [[c]] [[d]] [[e]] [x](f.md)",
        ),
        (
            "urls and block refs untouched",
            "[a](https://x.pl/Dom.md) ((abc123)) <https://x.pl>",
            &["0=Projekty/Dom.md", "1=x", "2=x"],
            "[a](https://x.pl/Dom.md) ((abc123)) <https://x.pl>",
        ),
    ];
    for &(name, content, targets, expected) in rows {
        let by_link: BTreeMap<usize, String> = targets
            .iter()
            .map(|t| {
                let (k, v) = t.split_once('=').unwrap();
                (k.parse().unwrap(), v.to_string())
            })
            .collect();
        let edits = edits_for(content, &by_link);
        let out = retarget_links(content, &edits, None);
        assert_eq!(out, expected, "{name}");
        // The same with the links of a parse the caller has (the index's, with a path).
        let parsed = parse_note(
            "Notatki/Spotkanie.md",
            content,
            &VaultConfig::default(),
            &TimeZone::UTC,
        );
        assert_eq!(
            retarget_links(content, &edits, Some(&parsed.links)),
            expected,
            "{name}"
        );
        // The links still parse, with their alias / heading / block id.
        let before = parse_note("", content, &VaultConfig::default(), &TimeZone::UTC);
        let after = parse_note("", &out, &VaultConfig::default(), &TimeZone::UTC);
        assert_eq!(after.links.len(), before.links.len(), "{name}");
        for (i, (a, b)) in after.links.iter().zip(&before.links).enumerate() {
            assert_eq!(a.kind, b.kind, "{name}");
            assert_eq!(a.display, b.display, "{name}");
            assert_eq!(a.heading, b.heading, "{name}");
            assert_eq!(a.block_id, b.block_id, "{name}");
            let wanted = by_link.get(&i).map_or("", String::as_str);
            if out != content && !wanted.trim().is_empty() && a.kind != LinkKind::Url {
                assert_eq!(a.target.trim(), wanted, "{name}");
            }
        }
    }
}

// Edits must name a link exactly: ranges in code, comments, overlapping or out of range do
// nothing.
#[test]
fn retarget_links_only_links() {
    let content = "`[[Dom]]` %% [[Dom]] %%\n```\n[[Dom]]\n```\n- [[Dom]] [[Inny]]";
    let code = content.find("[[Dom]]").unwrap();
    let comment = code + 1 + content[code + 1..].find("[[Dom]]").unwrap();
    let fence = comment + 1 + content[comment + 1..].find("[[Dom]]").unwrap();
    let real = content.rfind("[[Dom]]").unwrap();
    let edit = |from: usize, to: usize, target: &str| LinkEdit {
        from,
        to,
        new_target: target.to_string(),
    };
    let nothing = vec![
        edit(code, code + 7, "X"),
        edit(comment, comment + 7, "X"),
        edit(fence, fence + 7, "X"),
        edit(real, real + 6, "X"),
        edit(real + 1, real + 7, "X"),
        // (The C++'s {-5, 3}: a range that ends before it starts.)
        edit(5, 3, "X"),
        edit(real, content.len() + 10, "X"),
    ];
    assert_eq!(retarget_links(content, &nothing, None), content);
    assert_eq!(retarget_links(content, &[], None), content);
    let mut expected = content.to_string();
    expected.replace_range(real..real + 7, "[[Projekty/Dom]]");
    let mut with_real = nothing.clone();
    with_real.push(edit(real, real + 7, "Projekty/Dom"));
    assert_eq!(retarget_links(content, &with_real, None), expected);
    // Two edits for one link: one of them is written.
    let two = retarget_links(
        content,
        &[
            edit(real, real + 7, "Projekty/Dom"),
            edit(real, real + 7, "Y"),
        ],
        None,
    );
    assert_eq!(two.matches("[[").count(), content.matches("[[").count());
}

#[test]
fn retarget_tags_rows() {
    let rows: &[(&str, &str, &[&str], &str)] = &[
        (
            "bare to path",
            "- #dom i #Dom, #domek #dom/kuchnia",
            &["dom=Projekty/Dom"],
            "- #Projekty/Dom i #Projekty/Dom, #domek #dom/kuchnia",
        ),
        (
            "path to path",
            "#Projekty/Dom #projekty/dom #[[Projekty/Dom]]",
            &["projekty/dom=Archiwum/Dom"],
            "#Archiwum/Dom #Archiwum/Dom #[[Archiwum/Dom]]",
        ),
        (
            "to words",
            "#dom",
            &["dom=Projekty/Mój dom"],
            "#[[Projekty/Mój dom]]",
        ),
        (
            "polish",
            "#żółw #ŻÓŁW #zolw",
            &["żółw=Zwierzęta/Żółw"],
            "#Zwierzęta/Żółw #Zwierzęta/Żółw #zolw",
        ),
        (
            "properties and frontmatter",
            "---\r\ntags: [dom, praca]\r\n---\r\n- x\r\n  tags:: dom, praca\r\n",
            &["dom=Projekty/Dom"],
            "---\r\ntags: [Projekty/Dom, praca]\r\n---\r\n- x\r\n  tags:: Projekty/Dom, praca\r\n",
        ),
        ("several", "#a #b #c", &["a=X/A", "c=Y/C"], "#X/A #b #Y/C"),
        (
            "never in code",
            "`#dom` %% #dom %%\n```\n#dom\n```",
            &["dom=X/Dom"],
            "`#dom` %% #dom %%\n```\n#dom\n```",
        ),
        ("no tag can hold it", "#dom", &["dom=a|b"], "#dom"),
        ("nothing to do", "#dom", &[], "#dom"),
    ];
    for &(name, content, names, expected) in rows {
        let map: HashMap<String, String> = names
            .iter()
            .map(|n| {
                let (k, v) = n.split_once('=').unwrap();
                (k.to_string(), v.to_string())
            })
            .collect();
        let out = retarget_tags(content, &map);
        assert_eq!(out, expected, "{name}");
        assert_eq!(retarget_tags(&out, &map), out, "{name}"); // idempotent
    }
}

// --- end to end (archive index test) -------------------------------------------------------------

#[test]
fn end_to_end() {
    let day = date(2026, 10, 14);
    let def = VaultConfig::default();
    let path = journal_path_for_date(day, &def, QtLocale::C);
    let tpl = apply_template(
        "# {{date:dddd}}\n- [ ] {{cursor}}Przegląd [[Projekt]] ⏰ {{date}} 09:30",
        &TemplateVars {
            now: datetime(2026, 10, 14, 8, 0, 0, 0),
            title: "x",
            locale: UiLocale::Polish,
            end: None,
            variable: None,
        },
    );
    assert_eq!(
        tpl.text,
        "# środa\n- [ ] Przegląd [[Projekt]] ⏰ 2026-10-14 09:30"
    );
    let note = parse_note(&path, &tpl.text, &def, &TimeZone::UTC);
    assert_eq!(note.journal_date, Some(day));
    assert_eq!(note.reminders[0].at.to_string(), "2026-10-14 09:30");
    assert_eq!(note.reminders[0].text, "Przegląd [[Projekt]]");
    assert_eq!(note.reminders[0].line, 1);
    let done = toggle_task(&tpl.text, 1, day);
    let after = parse_note(&path, &done, &def, &TimeZone::UTC);
    assert_eq!(after.tasks[0].status, TaskStatus::Done);
    assert_eq!(after.tasks[0].done_date, Some(day));
    assert!(rename_links(&done, "Projekt", "Remont", "", "").contains("[[Remont]]"));
    assert_eq!(strip_tokens("Przegląd ⏰ 2026-10-14 09:30"), "Przegląd");
}
