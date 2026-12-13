//! `tst_reminders_snooze`: snooze_reminder() — in-place token edits (CRLF and every other byte
//! preserved), one-off child bullets for recurring reminders, and the content left alone where
//! there is no reminder.

mod common;

use brulion_dates::{DateSpec, UiLocale};
use brulion_markdown::{BlockKind, VaultConfig};
use brulion_reminders::*;
use common::*;
use jiff::ZonedDateTime;
use jiff::civil::{date, time};
use jiff::tz::{Offset, TimeZone};

fn snooze(content: &str, line: usize, at: &ZonedDateTime) -> String {
    snooze_reminder(content, line, at, &warsaw())
}

fn parse(content: &str) -> brulion_markdown::ParsedNote {
    brulion_markdown::parse::parse_note("a.md", content, &VaultConfig::default(), &warsaw())
}

#[test]
fn replaces_token() {
    let t = dt(2026, 10, 15, 9, 10);
    let bom = "\u{FEFF}";
    let rows: Vec<(&str, String, usize, ZonedDateTime, String)> = vec![
        (
            "task",
            "- [ ] Zadzwonić do Łucji ⏰ 2026-10-15 09:00 #praca".into(),
            0,
            t.clone(),
            "- [ ] Zadzwonić do Łucji ⏰ 2026-10-15 09:10 #praca".into(),
        ),
        (
            "alarm keeps !",
            "- Pobudka ⏰! 2026-10-15 06:30".into(),
            0,
            t.clone(),
            "- Pobudka ⏰! 2026-10-15 09:10".into(),
        ),
        (
            "date only gets a time",
            "- Termin ⏰ 2026-10-15 i dalej".into(),
            0,
            dt(2026, 10, 16, 9, 0),
            "- Termin ⏰ 2026-10-16 09:00 i dalej".into(),
        ),
        (
            "first token only",
            "- Dwa ⏰ 2026-10-15 09:00 ⏰ 2026-10-15 18:00".into(),
            0,
            t.clone(),
            "- Dwa ⏰ 2026-10-15 09:10 ⏰ 2026-10-15 18:00".into(),
        ),
        (
            "obsidian-reminder syntax",
            "- Spotkanie (@2026-10-20 07:30) z ekipą".into(),
            0,
            dt(2026, 10, 20, 8, 0),
            "- Spotkanie (@2026-10-20 08:00) z ekipą".into(),
        ),
        (
            "⏰ preferred over (@…)",
            "- X (@2026-10-20 07:30) ⏰ 2026-10-21 09:00".into(),
            0,
            t.clone(),
            "- X (@2026-10-20 07:30) ⏰ 2026-10-15 09:10".into(),
        ),
        (
            "seconds dropped",
            "- A ⏰ 2026-10-15 09:00".into(),
            0,
            dts(2026, 10, 15, 9, 10, 59, 999),
            "- A ⏰ 2026-10-15 09:10".into(),
        ),
        (
            "variation selector",
            "- A ⏰\u{FE0F} 2026-10-15 09:00 b".into(),
            0,
            t.clone(),
            "- A ⏰ 2026-10-15 09:10 b".into(),
        ),
        (
            "continuation line",
            "- Zadanie\n  notatka ⏰ 2026-10-15 09:00\n- inne".into(),
            1,
            t.clone(),
            "- Zadanie\n  notatka ⏰ 2026-10-15 09:10\n- inne".into(),
        ),
        (
            "paragraph line",
            "Akapit\ndruga ⏰ 2026-10-15 09:00\ntrzecia".into(),
            1,
            t.clone(),
            "Akapit\ndruga ⏰ 2026-10-15 09:10\ntrzecia".into(),
        ),
        (
            "inline code skipped",
            "- `⏰ 2026-10-01 00:00` prawdziwe ⏰ 2026-10-15 09:00".into(),
            0,
            t.clone(),
            "- `⏰ 2026-10-01 00:00` prawdziwe ⏰ 2026-10-15 09:10".into(),
        ),
        (
            "bom and trailing spaces",
            format!("{bom}- A ⏰ 2026-10-15 09:00  \n"),
            0,
            t.clone(),
            format!("{bom}- A ⏰ 2026-10-15 09:10  \n"),
        ),
        (
            "done task",
            "- [x] Zrobione ⏰ 2026-10-15 09:00 ✅ 2026-10-15".into(),
            0,
            t.clone(),
            "- [x] Zrobione ⏰ 2026-10-15 09:10 ✅ 2026-10-15".into(),
        ),
        (
            "comment from an earlier line",
            "- A %%ukryte\n  ⏰ 2026-10-01 09:00%% ⏰ 2026-10-15 09:00".into(),
            1,
            t.clone(),
            "- A %%ukryte\n  ⏰ 2026-10-01 09:00%% ⏰ 2026-10-15 09:10".into(),
        ),
        (
            "bare snoozed bullet",
            "- [ ] Leki 🔁 every day ⏰ 2026-10-15 08:00\n\t- ⏰ 2026-10-15 08:10\n".into(),
            1,
            dt(2026, 10, 15, 8, 20),
            "- [ ] Leki 🔁 every day ⏰ 2026-10-15 08:00\n\t- ⏰ 2026-10-15 08:20\n".into(),
        ),
    ];
    for (name, content, line, at, expected) in rows {
        assert_eq!(snooze(&content, line, &at), expected, "{name}");
    }
}

#[test]
fn crlf_preserved() {
    let content =
        "# Plan\r\n\r\n- [ ] Zadzwonić ⏰ 2026-10-15 09:00\r\n- inne ⏰ 2026-10-15 09:00\r\n";
    assert_eq!(
        snooze(content, 2, &dt(2026, 10, 15, 9, 15)),
        "# Plan\r\n\r\n- [ ] Zadzwonić ⏰ 2026-10-15 09:15\r\n- inne ⏰ 2026-10-15 09:00\r\n"
    );
    assert_eq!(
        snooze("a\r- B ⏰ 2026-10-15 09:00\rc", 1, &dt(2026, 10, 15, 9, 15)),
        "a\r- B ⏰ 2026-10-15 09:15\rc"
    );
}

#[test]
fn other_time_zone() {
    let content = "- A ⏰ 2026-10-15 09:00\n- B 🔁 every day ⏰ 2026-10-15 09:00\n";
    let local = dt(2026, 10, 15, 9, 10);
    for hours in [-12i8, 14] {
        let other = local.with_time_zone(TimeZone::fixed(Offset::constant(hours)));
        assert_eq!(snooze(content, 0, &other), snooze(content, 0, &local));
        assert_eq!(snooze(content, 1, &other), snooze(content, 1, &local));
    }
}

#[test]
fn unchanged() {
    let t = dt(2026, 10, 15, 9, 10);
    let one = "- A ⏰ 2026-10-15 09:00";
    // (The C++'s "negative line" and "invalid time" rows have no counterpart: usize, ZonedDateTime.)
    let rows: &[(&str, &str, usize)] = &[
        ("line out of range", one, 1),
        ("empty content", "", 0),
        ("no reminder", "- zwykła linia\n- A ⏰ 2026-10-15 09:00", 0),
        ("inline code only", "- `⏰ 2026-10-15 09:00`", 0),
        ("fenced code", "```\n⏰ 2026-10-15 09:00\n```", 1),
        ("hidden comment", "- A %%⏰ 2026-10-15 09:00%%", 0),
        (
            "frontmatter",
            "---\nremind: ⏰ 2026-10-15 09:00\n---\n- tekst",
            1,
        ),
        ("malformed date", "- A ⏰ 2026-02-30 09:00", 0),
        ("blank line", "- A ⏰ 2026-10-15 09:00\n\n- B", 1),
    ];
    for (name, content, line) in rows {
        assert_eq!(snooze(content, *line, &t), *content, "{name}");
    }
}

#[test]
fn recurring_gets_child_bullet() {
    let rows: &[(&str, &str, usize, ZonedDateTime, &str)] = &[
        (
            "first child, tab",
            "- [ ] Leki 🔁 every day ⏰ 2026-10-15 08:00\n- następne\n",
            0,
            dt(2026, 10, 15, 8, 10),
            "- [ ] Leki 🔁 every day ⏰ 2026-10-15 08:00\n\t- ⏰ 2026-10-15 08:10\n- następne\n",
        ),
        (
            "before existing children (their style)",
            "- [ ] Leki 🔁 codziennie ⏰ 2026-10-15 08:00\n  - notatka\n",
            0,
            dt(2026, 10, 15, 8, 10),
            "- [ ] Leki 🔁 codziennie ⏰ 2026-10-15 08:00\n  - ⏰ 2026-10-15 08:10\n  - notatka\n",
        ),
        (
            "alarm, no final newline",
            "- Pobudka 🔁 every weekday ⏰! 2026-10-15 06:30",
            0,
            dt(2026, 10, 15, 6, 40),
            "- Pobudka 🔁 every weekday ⏰! 2026-10-15 06:30\n\t- ⏰! 2026-10-15 06:40",
        ),
        (
            "CRLF",
            "- [ ] Leki 🔁 codziennie ⏰ 2026-10-15 08:00\r\n- inne\r\n",
            0,
            dt(2026, 10, 15, 8, 10),
            "- [ ] Leki 🔁 codziennie ⏰ 2026-10-15 08:00\r\n\t- ⏰ 2026-10-15 08:10\r\n- inne\r\n",
        ),
        (
            "nested item",
            "- Projekt\n\t- [ ] Raport 🔁 every week ⏰ 2026-10-16 10:00\n- koniec\n",
            1,
            dt(2026, 10, 16, 11, 0),
            "- Projekt\n\t- [ ] Raport 🔁 every week ⏰ 2026-10-16 10:00\n\t\t- ⏰ 2026-10-16 11:00\n- koniec\n",
        ),
        (
            "after the block's own lines",
            "- TODO Podlać ⏰ 2026-10-15 19:00\n  SCHEDULED: <2026-10-15 Thu .+1d>\n",
            0,
            dt(2026, 10, 15, 19, 30),
            "- TODO Podlać ⏰ 2026-10-15 19:00\n  SCHEDULED: <2026-10-15 Thu .+1d>\n\t- ⏰ 2026-10-15 19:30\n",
        ),
        (
            "the alarm of the ⏰! token, not of an earlier (@…)",
            "- Pobudka (@2026-10-15 06:00) ⏰! 2026-10-15 06:30 🔁 every day\n",
            0,
            dt(2026, 10, 15, 6, 40),
            "- Pobudka (@2026-10-15 06:00) ⏰! 2026-10-15 06:30 🔁 every day\n\t- ⏰! 2026-10-15 06:40\n",
        ),
        (
            "reminder on a continuation line",
            "- Basen 🔁 co tydzień\n  przypomnij ⏰ 2026-10-15 07:00\n",
            1,
            dt(2026, 10, 15, 7, 30),
            "- Basen 🔁 co tydzień\n  przypomnij ⏰ 2026-10-15 07:00\n\t- ⏰ 2026-10-15 07:30\n",
        ),
    ];
    for (name, content, line, at, expected) in rows {
        assert_eq!(snooze(content, *line, at), *expected, "{name}");
    }
}

#[test]
fn recurring_paragraph() {
    let content = "Spotkanie 🔁 every week ⏰ 2026-10-15 09:00\n\nInny akapit\n";
    let out = snooze(content, 0, &dt(2026, 10, 15, 9, 30));
    assert!(
        out.starts_with("Spotkanie 🔁 every week ⏰ 2026-10-15 09:00\n"),
        "{out}"
    );
    assert!(out.ends_with("Inny akapit\n"), "{out}");
    let note = parse(&out);
    assert_eq!(note.reminders.len(), 2);
    assert_eq!(note.reminders[0].recurrence, "every week");
    assert_eq!(
        note.reminders[1].at,
        DateSpec::new(date(2026, 10, 15), Some(time(9, 30, 0, 0)))
    );
    assert!(note.reminders[1].recurrence.is_empty());
    let b = brulion_markdown::parse::block_at_line(&note, note.reminders[1].line).unwrap();
    assert_eq!(note.blocks[b].kind, BlockKind::ListItem);
}

#[test]
fn recurring_in_callout() {
    let callout = "> [!todo] Codziennie\r\n> - [ ] Leki 🔁 every day ⏰ 2026-10-15 08:00\r\n";
    let content = format!("{callout}\r\nDalej\r\n");
    let out = snooze(&content, 1, &dt(2026, 10, 15, 8, 10));
    assert!(out.starts_with(callout), "{out}");
    assert!(out.ends_with("Dalej\r\n"), "{out}");
    assert_eq!(
        out.matches('\n').count(),
        out.matches("\r\n").count(),
        "{out}"
    );
    let note = parse(&out);
    assert_eq!(note.reminders.len(), 2);
    assert_eq!(note.reminders[0].recurrence, "every day");
    assert_eq!(
        note.reminders[1].at,
        DateSpec::new(date(2026, 10, 15), Some(time(8, 10, 0, 0)))
    );
    assert!(note.reminders[1].recurrence.is_empty());
}

/// A recurring reminder of a paragraph, a heading or a task in a callout has no list item to hang
/// a child bullet on: the one-off bullet written after the block repeats the reminder's text, so
/// its notification is titled as the snoozed one is — not with the page's title.
#[test]
fn recurring_outside_a_list_keeps_its_text() {
    // (name, content, line, snoozed, the notification's title)
    let rows: &[(&str, &str, usize, &str, &str)] = &[
        (
            "paragraph",
            "Wynieść śmieci 🔁 every week ⏰ 2026-10-15 19:00\n\nInny akapit\n",
            0,
            "Wynieść śmieci 🔁 every week ⏰ 2026-10-15 19:00\n\n- Wynieść śmieci ⏰ 2026-10-15 19:10\n\nInny akapit\n",
            "Wynieść śmieci",
        ),
        (
            "heading",
            "# Zażółć gęślą jaźń ⏰ 2026-10-15 19:00 🔁 every day\ntekst\n",
            0,
            "# Zażółć gęślą jaźń ⏰ 2026-10-15 19:00 🔁 every day\n- Zażółć gęślą jaźń ⏰ 2026-10-15 19:10\n\ntekst\n",
            "Zażółć gęślą jaźń",
        ),
        (
            "task in a callout",
            "> [!todo] Codziennie\n> - [ ] Leki 🔁 every day ⏰ 2026-10-15 19:00\n\nDalej\n",
            1,
            "> [!todo] Codziennie\n> - [ ] Leki 🔁 every day ⏰ 2026-10-15 19:00\n\n- Leki ⏰ 2026-10-15 19:10\n\nDalej\n",
            "Leki",
        ),
        (
            "a paragraph of several lines, no final newline",
            "Pierwsza linia\ndruga ⏰ 2026-10-15 19:00 🔁 every day\ntrzecia linia",
            1,
            "Pierwsza linia\ndruga ⏰ 2026-10-15 19:00 🔁 every day\ntrzecia linia\n\n- Pierwsza linia druga trzecia linia ⏰ 2026-10-15 19:10",
            "Pierwsza linia druga trzecia linia",
        ),
    ];
    for (name, content, line, expected, title) in rows {
        let snoozed = snooze(content, *line, &dt(2026, 10, 15, 19, 10));
        assert_eq!(snoozed, *expected, "{name}");
        let index = index_of(&files(&[("Dom.md", &snoozed)]));
        let list = notifications_between(
            &index,
            &dt(2026, 10, 15, 19, 5),
            &dt(2026, 10, 15, 19, 15),
            UiLocale::Polish,
        );
        assert_eq!(
            keys(&list),
            [format!("2026-10-15 19:10 {title}")],
            "{name}: {snoozed}"
        );
    }
    // Nothing to repeat (the paragraph is its tokens): a bare bullet, as before.
    assert_eq!(
        snooze(
            "⏰ 2026-10-15 19:00 🔁 every day\n",
            0,
            &dt(2026, 10, 15, 19, 10)
        ),
        "⏰ 2026-10-15 19:00 🔁 every day\n\n- ⏰ 2026-10-15 19:10\n"
    );
}

/// The one-off bullet of a quote: the note's line endings, the alarm and the text's own markup
/// are kept; the quote's block id stays the quote's alone, and a token inside a code span stays
/// inside it (the bullet has one reminder).
#[test]
fn recurring_quote_keeps_its_markup_and_its_block_id() {
    let quote = "> Pamiętaj o **lekach** dla [[Babcia|babci]] #zdrowie ⏰! 2026-10-15 19:00 🔁 every day ^abc123\r\n";
    let content = format!("{quote}\r\nDalej\r\n");
    let out = snooze(&content, 0, &dt(2026, 10, 15, 19, 10));
    assert_eq!(
        out,
        format!(
            "{quote}\r\n- Pamiętaj o **lekach** dla [[Babcia|babci]] #zdrowie ⏰! 2026-10-15 19:10\r\n\r\nDalej\r\n"
        )
    );
    let index = index_of(&files(&[("Zdrowie.md", &out)]));
    let list = notifications_between(
        &index,
        &dt(2026, 10, 15, 19, 5),
        &dt(2026, 10, 15, 19, 15),
        UiLocale::Polish,
    );
    assert_eq!(
        keys(&list),
        ["2026-10-15 19:10 Pamiętaj o lekach dla babci #zdrowie"]
    );
    assert!(list[0].alarm);

    let code = "Akapit z `⏰ 2026-10-01 00:00` w kodzie ⏰ 2026-10-15 19:00 🔁 every day\n";
    let out = snooze(code, 0, &dt(2026, 10, 15, 19, 10));
    assert_eq!(
        out,
        format!("{code}\n- Akapit z `⏰ 2026-10-01 00:00` w kodzie ⏰ 2026-10-15 19:10\n")
    );
    let note = parse(&out);
    assert_eq!(note.reminders.len(), 2, "{out}");
    assert_eq!(
        note.reminders[1].at,
        DateSpec::new(date(2026, 10, 15), Some(time(19, 10, 0, 0)))
    );
}

#[test]
fn snoozed_occurrence_is_one_off() {
    let content = "- [ ] Leki 🔁 every day ⏰ 2026-10-15 08:00\n- inne\n";
    let snoozed = snooze(content, 0, &dt(2026, 10, 15, 8, 10));
    let mut index = index_of(&files(&[("Zdrowie.md", &snoozed)]));
    let list = upcoming_notifications(&index, &dt(2026, 10, 15, 8, 5), 2, 64, UiLocale::Polish)
        .notifications;
    assert_eq!(
        keys(&list),
        [
            "2026-10-15 08:10 Leki",
            "2026-10-16 08:00 Leki",
            "2026-10-17 08:00 Leki"
        ]
    );
    assert_eq!(list[0].line, 1);
    index.update("Zdrowie.md", &snoozed.replace("- [ ]", "- [x]"));
    assert!(
        upcoming_notifications(&index, &dt(2026, 10, 15, 8, 5), 2, 64, UiLocale::Polish)
            .notifications
            .is_empty()
    );
}
