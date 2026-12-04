//! The margin's ticks (`blockmargin`): the rows of `tests/app/editor/tst_editor_margin.cpp` that
//! test its pure functions — which block states give a tick, their labels and descriptions in the
//! page's language, the links a click on them opens. The C++ reads them through PageController's
//! model (row 0 of a page on Wednesday, 14 October 2026); here `margin_ticks_of` of the block.
//!
//! Not here (they need PageController and BlockListModel): `followsTheTextAndTheDay` (the role
//! told when the text or the day changes) and the half of `linksOpenTheChips` that reads the
//! rendered HTML and `activateLink`; the links are checked against `token_chip` instead.

use brulion_app_editor::blockmargin::*;
use brulion_app_editor::blocktext::{shape_of, token_chip};
use brulion_dates::{Date, UiLocale};
use brulion_markdown::{BlockDocument, VaultConfig};

/// Wednesday, 14 October 2026 (the sample notebook's day).
fn today() -> Date {
    jiff::civil::date(2026, 10, 14)
}

fn ticks_at(content: &str, row: usize, today: Option<Date>, locale: UiLocale) -> Vec<MarginTick> {
    let doc = BlockDocument::new(content);
    let e = doc.at(row);
    margin_ticks_of(e, &shape_of(e), today, locale, &english)
}

fn ticks(content: &str) -> Vec<MarginTick> {
    ticks_at(content, 0, Some(today()), UiLocale::Polish)
}

#[test]
fn ticks_of_blocks() {
    // (name, content, kinds, labels)
    let rows: &[(&str, &str, &[&str], &[&str])] = &[
        (
            "overdue by a day",
            "- [ ] Zamówić płytki do łazienki 📅 2026-10-13\n",
            &["overdue"],
            &["−1 d"],
        ),
        (
            "overdue by two weeks",
            "- [ ] Zapłacić ratę za robociznę 📅 2026-09-30\n",
            &["overdue"],
            &["−14 d"],
        ),
        (
            "doing is open",
            "- [/] Malować przedpokój 📅 2026-10-12\n",
            &["overdue"],
            &["−2 d"],
        ),
        (
            "Logseq TODO with a DEADLINE",
            "- TODO Oddać raport\n  DEADLINE: <2026-10-12 Mon>\n",
            &["overdue"],
            &["−2 d"],
        ),
        (
            "due today is not overdue",
            "- [ ] Kupić klej do płytek 📅 2026-10-14\n",
            &[],
            &[],
        ),
        (
            "due later",
            "- [ ] Zerwać stare panele 📅 2026-10-17\n",
            &[],
            &[],
        ),
        (
            "done task",
            "- [x] Wybrać kolor ścian 📅 2026-10-07 ✅ 2026-10-07\n",
            &[],
            &[],
        ),
        (
            "cancelled task",
            "- [-] Kupić żyrandol 📅 2026-10-01\n",
            &[],
            &[],
        ),
        (
            "deferred task",
            "- [>] Zadzwonić do sąsiada 📅 2026-10-10\n",
            &[],
            &[],
        ),
        (
            "a due date without a task",
            "- Termin minął 📅 2026-10-10\n",
            &[],
            &[],
        ),
        (
            "scheduled in the past",
            "- [ ] Zacząć malowanie ⏳ 2026-10-10\n",
            &[],
            &[],
        ),
        (
            "reminder today",
            "- Spotkanie z ekipą remontową ⏰ 2026-10-14 17:30\n",
            &["reminder"],
            &["17:30"],
        ),
        (
            "reminder tomorrow",
            "- Zadzwonić do mamy ⏰ 2026-10-15 17:30\n",
            &["reminder"],
            &["jutro 17:30"],
        ),
        (
            "alarm within the week",
            "- [ ] Odebrać listwy z marketu ⏰! 2026-10-19 16:00\n",
            &["reminder"],
            &["pn 16:00"],
        ),
        (
            "reminder in three weeks",
            "- Przegląd auta ⏰ 2026-11-03 09:00\n",
            &["reminder"],
            &["wt 3 lis 09:00"],
        ),
        (
            "reminder next year",
            "- Ubezpieczenie ⏰ 2027-01-05 09:00\n",
            &["reminder"],
            &["5 sty 2027 09:00"],
        ),
        (
            "reminder in the past",
            "- Odebrać paczkę ⏰ 2026-10-13 09:00\n",
            &["reminder"],
            &["wczoraj 09:00"],
        ),
        (
            "reminder without a time",
            "- Śmieci ⏰ 2026-10-16\n",
            &["reminder"],
            &["pt"],
        ),
        (
            "obsidian-reminder",
            "- Wymiana opon (@2026-10-15 08:00)\n",
            &["reminder"],
            &["jutro 08:00"],
        ),
        (
            "recurring: its next time",
            "- Podlać kwiaty ⏰ 2026-10-01 18:00 🔁 every week\n",
            &["reminder"],
            &["jutro 18:00"],
        ),
        (
            "recurring in Polish",
            "- Podlać kwiaty ⏰ 2026-10-07 08:00 🔁 co tydzień\n",
            &["reminder"],
            &["08:00"],
        ),
        (
            "two reminders: the next one",
            "- Dwa razy ⏰ 2026-10-13 09:00 ⏰ 2026-10-16 09:00\n",
            &["reminder"],
            &["pt 09:00"],
        ),
        (
            "reminder of an open task",
            "- [ ] Kupić klej do płytek ⏰ 2026-10-15 09:00\n",
            &["reminder"],
            &["jutro 09:00"],
        ),
        (
            "reminder of a done task",
            "- [x] Kupić taśmę malarską ⏰ 2026-10-15 09:00\n",
            &[],
            &[],
        ),
        (
            "alarm of a cancelled task",
            "- [-] Odwołane ⏰! 2026-10-15 09:00\n",
            &[],
            &[],
        ),
        (
            "overdue with a reminder",
            "- [ ] Zamówić płytki do łazienki 📅 2026-10-13 ⏰ 2026-10-16 09:00\n",
            &["overdue", "reminder"],
            &["−1 d", "pt 09:00"],
        ),
        (
            "in inline code",
            "- `⏰ 2026-10-15 09:00` w kodzie\n",
            &[],
            &[],
        ),
        (
            "in a code block",
            "```\n- [ ] x 📅 2026-10-01 ⏰ 2026-10-15 09:00\n```\n",
            &[],
            &[],
        ),
        (
            "a malformed date",
            "- Zły dzień ⏰ 2026-13-45 09:00\n",
            &[],
            &[],
        ),
        ("an empty item", "- \n", &[], &[]),
        (
            "a paragraph",
            "Spotkanie ⏰ 2026-10-15 17:30\n",
            &["reminder"],
            &["jutro 17:30"],
        ),
        (
            "a heading",
            "## Odbiór mieszkania ⏰ 2026-10-15 12:00\n",
            &["reminder"],
            &["jutro 12:00"],
        ),
        (
            "a heading in a list item",
            "- ## Odbiór ⏰ 2026-10-15 12:00\n",
            &["reminder"],
            &["jutro 12:00"],
        ),
        (
            "a quote",
            "> Pamiętaj ⏰ 2026-10-15 07:00\n",
            &["reminder"],
            &["jutro 07:00"],
        ),
    ];
    for &(name, content, kinds, labels) in rows {
        let t = ticks(content);
        let got_kinds: Vec<&str> = t.iter().map(|t| margin_tick_kind_name(t.kind)).collect();
        let got_labels: Vec<&str> = t.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(got_kinds, kinds, "{name}");
        assert_eq!(got_labels, labels, "{name}");
        // Every tick says what it is.
        assert!(t.iter().all(|t| !t.description.is_empty()), "{name}");
    }
}

#[test]
fn descriptions() {
    let t = ticks("- [ ] Zamówić płytki 📅 2026-10-11 ⏰! 2026-10-15 07:30\n");
    // (No translator here: the English source with the dates in the page's language.)
    let descriptions: Vec<&str> = t.iter().map(|t| t.description.as_str()).collect();
    assert_eq!(
        descriptions,
        ["Overdue by 3 day(s), due nd 11 paź", "Alarm jutro 07:30"]
    );
    assert!(!t[0].alarm);
    assert!(t[1].alarm);
    assert_eq!(
        margin_tick_names(&t),
        "Overdue by 3 day(s), due nd 11 paź; Alarm jutro 07:30"
    );
}

#[test]
fn translated_descriptions() {
    // (Rust only) the texts go through the translator, %n and %1 filled in after it.
    let polish = |source: &'static str, n: Option<i64>| -> String {
        match (source, n) {
            ("Overdue by %n day(s), due %1", Some(1)) => "Po terminie o %n dzień, termin %1".into(),
            ("Overdue by %n day(s), due %1", _) => "Po terminie o %n dni, termin %1".into(),
            ("Reminder %1", _) => "Przypomnienie %1".into(),
            (other, _) => other.into(),
        }
    };
    let doc = BlockDocument::new("- [ ] Płytki 📅 2026-10-13 ⏰ 2026-10-15 09:00\n");
    let e = doc.at(0);
    let t = margin_ticks_of(e, &shape_of(e), Some(today()), UiLocale::Polish, &polish);
    assert_eq!(t[0].description, "Po terminie o 1 dzień, termin wczoraj");
    assert_eq!(t[1].description, "Przypomnienie jutro 09:00");
}

#[test]
fn languages() {
    let content =
        "- [ ] Płytki 📅 2026-10-13\n- Mama ⏰ 2026-10-15 17:30\n- Listwy ⏰ 2026-10-19 16:00\n";
    for (locale, labels) in [
        (UiLocale::English, ["−1 d", "tomorrow 17:30", "Mon 16:00"]),
        (UiLocale::German, ["−1 d", "morgen 17:30", "Mo. 16:00"]),
    ] {
        let got: Vec<String> = (0..3)
            .map(|row| {
                ticks_at(content, row, Some(today()), locale)
                    .first()
                    .map(|t| t.label.clone())
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(got, labels, "{locale:?}");
    }
}

#[test]
fn links_open_the_chips() {
    // A tick's link is its chip's: the reminder's dialog, the due date's menu.
    let content = "- [ ] Zamówić płytki do łazienki 📅 2026-10-13 ⏰ 2026-10-16 09:00\n- ## Odbiór ⏰ 2026-10-15 12:00\n";
    let doc = BlockDocument::new(content);
    let t = ticks_at(content, 0, Some(today()), UiLocale::Polish);
    assert_eq!(t.len(), 2);
    assert!(t[0].link.starts_with("date:"));
    assert!(t[1].link.starts_with("reminder:"));
    let body = &doc.at(0).body;
    let config = VaultConfig::default();
    let due = token_chip(body, &t[0].link, 0, true, &config).unwrap();
    assert_eq!(due.kind, "due");
    let reminder = token_chip(body, &t[1].link, 0, true, &config).unwrap();
    assert_eq!(reminder.kind, "reminder");
    assert_eq!(&body[reminder.from..reminder.to], "⏰ 2026-10-16 09:00");
    // The link names UTF-16 units of the rendered text, as the InlineRenderer's hrefs.
    assert_eq!(t[1].link, "reminder:45-63");
    // A heading inside a list item: its link names its own text (from the edit offset).
    let e = doc.at(1);
    let shape = shape_of(e);
    let heading = &ticks_at(content, 1, Some(today()), UiLocale::Polish)[0].link;
    let opened = token_chip(&e.body, heading, shape.edit_offset, false, &config).unwrap();
    assert_eq!(&e.body[opened.from..opened.to], "⏰ 2026-10-15 12:00");
}

#[test]
fn without_today() {
    // (Rust only) no day: no overdue tick, absolute dates.
    let t = ticks_at(
        "- [ ] Płytki 📅 2026-10-13 ⏰ 2026-10-15 09:00\n",
        0,
        None,
        UiLocale::Polish,
    );
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].kind, MarginTickKind::Reminder);
    assert_eq!(t[0].label, "15 paź 2026 09:00");
}

#[test]
fn kind_names() {
    assert_eq!(margin_tick_kind_name(MarginTickKind::Overdue), "overdue");
    assert_eq!(margin_tick_kind_name(MarginTickKind::Reminder), "reminder");
    // Kinds the views draw that nothing gives yet.
    assert_eq!(margin_tick_kind_name(MarginTickKind::Agent), "agent");
    assert_eq!(margin_tick_kind_name(MarginTickKind::Conflict), "conflict");
    assert_eq!(margin_tick_names(&[]), "");
}
