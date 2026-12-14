//! `tst_automation_edits`: what brulion:// addresses write — a block at the end or the start of a
//! page, of a heading's section, among a block's children — every other byte kept (CRLF, a BOM,
//! the frontmatter, a template's empty bullet filled) — and the task line an address describes,
//! with Polish and English dates, a reminder's default time, alarms, recurrence and priorities,
//! and the errors of what cannot be read.

mod common;

use brulion_automation::{InsertSpec, Place, TaskSpec, build_task, day_of, insert_block};
use brulion_dates::{UiLocale, Weekday, iso_date};
use common::now;
use jiff::civil::time;
use proptest::prelude::*;

#[test]
fn inserts() {
    // (name, content, block, start, heading, block id, expected, line)
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&str, &str, &str, bool, &str, &str, &str, usize)> = vec![
        (
            "end",
            "- chleb\n",
            "- mleko",
            false,
            "",
            "",
            "- chleb\n- mleko\n",
            1,
        ),
        (
            "end, empty page",
            "",
            "- mleko",
            false,
            "",
            "",
            "- mleko\n",
            0,
        ),
        (
            "end, no final newline",
            "- chleb",
            "- mleko",
            false,
            "",
            "",
            "- chleb\n- mleko\n",
            1,
        ),
        (
            "end, CRLF",
            "# Zakupy\r\n\r\n- chleb\r\n",
            "- mleko\n  2 litry",
            false,
            "",
            "",
            "# Zakupy\r\n\r\n- chleb\r\n- mleko\r\n  2 litry\r\n",
            3,
        ),
        (
            "end, BOM",
            "\u{feff}- chleb\n",
            "- mleko",
            false,
            "",
            "",
            "\u{feff}- chleb\n- mleko\n",
            1,
        ),
        (
            "end, template's empty bullet",
            "## Plan dnia\n- \n",
            "- Zadzwonić do mamy",
            false,
            "",
            "",
            "## Plan dnia\n- Zadzwonić do mamy\n",
            1,
        ),
        (
            "start, empty page",
            "",
            "- mleko",
            true,
            "",
            "",
            "- mleko\n",
            0,
        ),
        (
            "start",
            "- chleb\n- masło\n",
            "- mleko",
            true,
            "",
            "",
            "- mleko\n- chleb\n- masło\n",
            0,
        ),
        (
            "start, after frontmatter",
            "---\ntags: [zakupy]\n---\n- chleb\n",
            "- mleko",
            true,
            "",
            "",
            "---\ntags: [zakupy]\n---\n- mleko\n- chleb\n",
            3,
        ),
        (
            "start, after the title",
            "# Zakupy\n\n- chleb\n",
            "- mleko",
            true,
            "",
            "",
            "# Zakupy\n\n- mleko\n- chleb\n",
            2,
        ),
        (
            "heading's section end",
            "# Zakupy\n\n## Dziś\n- chleb\n  - razowy\n\n## Jutro\n- ser\n",
            "- mleko",
            false,
            "Dziś",
            "",
            "# Zakupy\n\n## Dziś\n- chleb\n  - razowy\n- mleko\n\n## Jutro\n- ser\n",
            5,
        ),
        (
            "heading with hashes, other case",
            "## Dziś\n- chleb\n## Jutro\n",
            "- mleko",
            false,
            "## DZIS",
            "",
            "## Dziś\n- chleb\n- mleko\n## Jutro\n",
            2,
        ),
        (
            "heading, last section",
            "## Jutro\n- ser\n## Dziś\n- chleb\n",
            "- mleko",
            false,
            "Dziś",
            "",
            "## Jutro\n- ser\n## Dziś\n- chleb\n- mleko\n",
            4,
        ),
        (
            "heading, empty section",
            "## Dziś\n## Jutro\n",
            "- mleko",
            false,
            "Dziś",
            "",
            "## Dziś\n- mleko\n## Jutro\n",
            1,
        ),
        (
            "heading, subheadings stay inside",
            "## Dom\n- a\n### Kuchnia\n- b\n## Praca\n",
            "- c",
            false,
            "Dom",
            "",
            "## Dom\n- a\n### Kuchnia\n- b\n- c\n## Praca\n",
            4,
        ),
        (
            "heading path",
            "# A\n## Plan\n- x\n# B\n## Plan\n- y\n",
            "- z",
            false,
            "B#Plan",
            "",
            "# A\n## Plan\n- x\n# B\n## Plan\n- y\n- z\n",
            6,
        ),
        (
            "heading, start",
            "## Dziś\n- chleb\n",
            "- mleko",
            true,
            "Dziś",
            "",
            "## Dziś\n- mleko\n- chleb\n",
            1,
        ),
        (
            "heading, CRLF",
            "## Dziś\r\n- chleb\r\n\r\n## Jutro\r\n",
            "- mleko",
            false,
            "Dziś",
            "",
            "## Dziś\r\n- chleb\r\n- mleko\r\n\r\n## Jutro\r\n",
            2,
        ),
        (
            "block, last child",
            "- Projekt ^p1\n  - krok 1\n- inne\n",
            "- krok 2",
            false,
            "",
            "^p1",
            "- Projekt ^p1\n  - krok 1\n  - krok 2\n- inne\n",
            2,
        ),
        (
            "block, first child",
            "- Projekt ^p1\n  - krok 1\n",
            "- krok 0",
            true,
            "",
            "((p1))",
            "- Projekt ^p1\n  - krok 0\n  - krok 1\n",
            1,
        ),
        (
            "block without children",
            "- Projekt ^p1\n- inne\n",
            "- [ ] krok",
            false,
            "",
            "p1",
            "- Projekt ^p1\n\t- [ ] krok\n- inne\n",
            1,
        ),
    ];
    for (name, content, block, start, heading, block_id, expected, line) in rows {
        let r = insert_block(
            content,
            &InsertSpec {
                block: block.into(),
                place: if start { Place::Start } else { Place::End },
                heading: heading.into(),
                block_id: block_id.into(),
            },
        );
        assert!(r.ok, "{name}: {}", r.error);
        assert_eq!(r.content, expected, "{name}");
        assert_eq!(r.line, Some(line), "{name}");
    }
}

#[test]
fn insert_errors() {
    let rows = [
        (
            "no such heading",
            "## Dziś\n",
            "- a",
            "Wczoraj",
            "",
            "heading_not_found",
        ),
        (
            "no headings",
            "- a\n",
            "- b",
            "Dziś",
            "",
            "heading_not_found",
        ),
        (
            "no such block",
            "- a ^x1\n",
            "- b",
            "",
            "y2",
            "block_not_found",
        ),
        ("blank block", "- a\n", "  \n", "", "", "empty"),
    ];
    for (name, content, block, heading, block_id, error) in rows {
        let r = insert_block(
            content,
            &InsertSpec {
                block: block.into(),
                place: Place::End,
                heading: heading.into(),
                block_id: block_id.into(),
            },
        );
        assert!(!r.ok, "{name}");
        assert_eq!(r.error, error, "{name}");
    }
}

#[test]
fn builds_tasks() {
    // (name, text, due, remind, alarm, every, priority, parse text, block, reminder)
    #[allow(clippy::type_complexity)]
    let rows: Vec<(&str, &str, &str, &str, bool, &str, &str, bool, &str, &str)> = vec![
        (
            "plain",
            "Kupić żółty ser",
            "",
            "",
            false,
            "",
            "",
            true,
            "- [ ] Kupić żółty ser",
            "",
        ),
        (
            "date in the text: reminder",
            "Zadzwonić do mamy jutro o 18",
            "",
            "",
            false,
            "",
            "",
            true,
            "- [ ] Zadzwonić do mamy ⏰ 2026-11-21 18:00",
            "2026-11-21 18:00",
        ),
        (
            "date in the text: due",
            "Oddać książkę w poniedziałek",
            "",
            "",
            false,
            "",
            "",
            true,
            "- [ ] Oddać książkę 📅 2026-11-23",
            "",
        ),
        (
            "date in the text, alarm",
            "Pobudka jutro o 6:30",
            "",
            "",
            true,
            "",
            "",
            true,
            "- [ ] Pobudka ⏰! 2026-11-21 06:30",
            "2026-11-21 06:30",
        ),
        (
            "date in the text left as text",
            "Kupić mleko jutro",
            "",
            "",
            false,
            "",
            "",
            false,
            "- [ ] Kupić mleko jutro",
            "",
        ),
        (
            "English",
            "Call mum tomorrow at 6pm",
            "",
            "",
            false,
            "",
            "",
            true,
            "- [ ] Call mum ⏰ 2026-11-21 18:00",
            "2026-11-21 18:00",
        ),
        (
            "explicit due",
            "Raport",
            "w piątek",
            "",
            false,
            "",
            "",
            true,
            "- [ ] Raport 📅 2026-11-27",
            "",
        ),
        (
            "ISO due",
            "Raport",
            "2026-12-01",
            "",
            false,
            "",
            "",
            true,
            "- [ ] Raport 📅 2026-12-01",
            "",
        ),
        (
            "reminder without a time",
            "Wizyta",
            "",
            "pojutrze",
            false,
            "",
            "",
            true,
            "- [ ] Wizyta ⏰ 2026-11-22 08:15",
            "2026-11-22 08:15",
        ),
        (
            "alarm",
            "Pociąg",
            "",
            "2026-11-21 05:40",
            true,
            "",
            "",
            true,
            "- [ ] Pociąg ⏰! 2026-11-21 05:40",
            "2026-11-21 05:40",
        ),
        (
            "due and reminder, priority, recurrence",
            "- [ ] Podlać kwiaty\nw salonie",
            "jutro",
            "jutro o 9",
            false,
            "co tydzień",
            "wysoki",
            true,
            "- [ ] Podlać kwiaty w salonie 📅 2026-11-21 ⏰ 2026-11-21 09:00 ⏫ 🔁 every week",
            "2026-11-21 09:00",
        ),
        (
            "priority of no task",
            "Coś",
            "",
            "",
            false,
            "",
            "none",
            true,
            "- [ ] Coś",
            "",
        ),
    ];
    for (name, text, due, remind, alarm, every, priority, parse_text, block, reminder) in rows {
        let spec = TaskSpec {
            text: text.into(),
            due: due.into(),
            remind: remind.into(),
            alarm,
            every: every.into(),
            priority: priority.into(),
            parse_text,
            ..TaskSpec::default()
        };
        let t = build_task(
            &spec,
            &now(),
            Weekday::Monday,
            UiLocale::Polish,
            time(8, 15, 0, 0),
        );
        assert!(t.error.is_empty(), "{name}: {}: {}", t.error, t.detail);
        assert_eq!(t.block, block, "{name}");
        assert_eq!(
            t.reminder.map(|r| r.to_string()).unwrap_or_default(),
            reminder,
            "{name}"
        );
        assert_eq!(t.alarm, alarm && !reminder.is_empty(), "{name}");
    }
}

#[test]
fn task_priority_words() {
    // (priority as written, the task's priority mark)
    let rows: &[(&str, &str)] = &[
        ("highest", " 🔺"),
        ("high", " ⏫"),
        ("medium", " 🔼"),
        ("low", " 🔽"),
        ("lowest", " ⏬"),
        ("none", ""),
        // Polish, with and without diacritics.
        ("najwyższy", " 🔺"),
        ("Najwyzszy", " 🔺"),
        ("wysoki", " ⏫"),
        ("średni", " 🔼"),
        ("niski", " 🔽"),
        ("najniższy", " ⏬"),
        ("brak", ""),
        // German, with umlauts, written out and in capitals.
        ("höchste", " 🔺"),
        ("Höchste", " 🔺"),
        ("HÖCHSTE", " 🔺"),
        ("hoechste", " 🔺"),
        ("ho\u{0308}chste", " 🔺"),
        ("hoch", " ⏫"),
        ("  Hoch\t", " ⏫"),
        ("mittel", " 🔼"),
        ("niedrig", " 🔽"),
        ("Niedrigste", " ⏬"),
        ("keine", ""),
    ];
    for &(priority, mark) in rows {
        let spec = TaskSpec {
            text: "Müll rausbringen, Straße fegen".into(),
            priority: priority.into(),
            parse_text: false,
            ..TaskSpec::default()
        };
        let t = build_task(
            &spec,
            &now(),
            Weekday::Monday,
            UiLocale::German,
            time(8, 15, 0, 0),
        );
        assert!(t.error.is_empty(), "{priority}: {}: {}", t.error, t.detail);
        assert_eq!(
            t.block,
            format!("- [ ] Müll rausbringen, Straße fegen{mark}"),
            "{priority}"
        );
    }
    for priority in ["dringend", "höher", "groß", "ß", "wichtig!", "pilne"] {
        let spec = TaskSpec {
            text: "Müll rausbringen".into(),
            priority: priority.into(),
            ..TaskSpec::default()
        };
        let t = build_task(
            &spec,
            &now(),
            Weekday::Monday,
            UiLocale::German,
            time(8, 15, 0, 0),
        );
        assert_eq!(t.error, "bad_priority", "{priority}");
        assert_eq!(t.detail, priority, "{priority}");
        assert!(t.block.is_empty(), "{priority}");
    }
}

#[test]
fn task_errors() {
    let rows = [
        ("no text", "  \n ", "", "", "", "", "missing_text"),
        ("only a marker", "- [ ] ", "", "", "", "", "missing_text"),
        (
            "due no date",
            "a",
            "kiedyś",
            "",
            "",
            "",
            "date_not_understood",
        ),
        (
            "remind no date",
            "a",
            "",
            "???",
            "",
            "",
            "date_not_understood",
        ),
        (
            "bad recurrence",
            "a",
            "",
            "",
            "czasami",
            "",
            "recurrence_not_understood",
        ),
        ("bad priority", "a", "", "", "", "pilne!!", "bad_priority"),
    ];
    for (name, text, due, remind, every, priority, error) in rows {
        let spec = TaskSpec {
            text: text.into(),
            due: due.into(),
            remind: remind.into(),
            every: every.into(),
            priority: priority.into(),
            ..TaskSpec::default()
        };
        let t = build_task(
            &spec,
            &now(),
            Weekday::Monday,
            UiLocale::Polish,
            time(9, 0, 0, 0),
        );
        assert_eq!(t.error, error, "{name}");
        assert!(t.block.is_empty(), "{name}");
    }
}

#[test]
fn names_a_day() {
    let rows = [
        ("iso", "2026-02-03", "2026-02-03"),
        ("today", "today", "2026-11-20"),
        ("dziś", "dziś", "2026-11-20"),
        ("wczoraj", "wczoraj", "2026-11-19"),
        ("w poniedziałek", "w poniedziałek", "2026-11-23"),
        ("without diacritics", "przedwczoraj", "2026-11-18"),
        ("English", "yesterday", "2026-11-19"),
        ("other words", "wczoraj u lekarza", ""),
        ("no date", "Zakupy", ""),
        ("empty", "", ""),
        ("bad iso", "2026-02-30", ""),
    ];
    for (name, phrase, day) in rows {
        let d = day_of(phrase, &now(), Weekday::Monday, UiLocale::Polish);
        assert_eq!(d.map(iso_date).unwrap_or_default(), day, "{name}");
    }
}

// ---- Beyond the C++ rows ----

proptest! {
    /// Whatever the page holds, the block is added once and every other line stays.
    #[test]
    fn the_end_of_a_page_keeps_every_line(lines in prop::collection::vec("[a-zżółć][a-zżółć ]{0,11}", 0..8)) {
        let content: String = lines.iter().map(|l| format!("- {l}\n")).collect();
        let r = insert_block(&content, &InsertSpec { block: "- nowy".into(), ..InsertSpec::default() });
        prop_assert!(r.ok);
        prop_assert!(r.content.starts_with(&content));
        prop_assert!(r.content.ends_with("- nowy\n"));
        prop_assert_eq!(r.line, Some(content.matches('\n').count()));
    }
}
