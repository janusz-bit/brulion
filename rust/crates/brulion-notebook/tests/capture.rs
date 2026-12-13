//! `tst_notebook_capture`: quick capture lines — Polish and English phrases become tasks with a
//! reminder (⏰, a time given) or a due date (📅), notes about the past stay notes, an existing
//! token or checkbox is kept, further lines are continuation lines.

mod common;

use brulion_dates::{UiLocale, Weekday};
use brulion_notebook::{CaptureKind, CaptureLine, build_capture_line, capture_kind_name};
use common::now;

fn build(input: &str) -> CaptureLine {
    build_capture_line(input, Some(&now()), Weekday::Monday, UiLocale::Polish)
}

#[test]
fn capture_line() {
    // (name, input, block, kind)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "reminder",
            "Kupić mleko jutro o 18",
            "- [ ] Kupić mleko ⏰ 2026-10-15 18:00",
            "reminder",
        ),
        (
            "weekday due",
            "Oddać książkę w piątek",
            "- [ ] Oddać książkę 📅 2026-10-16",
            "due",
        ),
        (
            "in two hours",
            "Zadzwonić do Łukasza za 2 godziny",
            "- [ ] Zadzwonić do Łukasza ⏰ 2026-10-14 12:30",
            "reminder",
        ),
        (
            "tomorrow at 9",
            "Zadzwonić do Łukasza jutro o 9",
            "- [ ] Zadzwonić do Łukasza ⏰ 2026-10-15 09:00",
            "reminder",
        ),
        (
            "explicit date and time",
            "Odebrać garnitur 20.10 o 17:30",
            "- [ ] Odebrać garnitur ⏰ 2026-10-20 17:30",
            "reminder",
        ),
        (
            "existing checkbox",
            "- [ ] Spotkanie z zespołem w poniedziałek o 9:30",
            "- [ ] Spotkanie z zespołem ⏰ 2026-10-19 09:30",
            "reminder",
        ),
        (
            "logseq keyword",
            "TODO Wysłać fakturę 15 października",
            "- TODO Wysłać fakturę 📅 2026-10-15",
            "due",
        ),
        (
            "numbered",
            "1. Przeczytać rozdział jutro",
            "1. [ ] Przeczytać rozdział 📅 2026-10-15",
            "due",
        ),
        (
            "english",
            "Call mom tomorrow at 6pm",
            "- [ ] Call mom ⏰ 2026-10-15 18:00",
            "reminder",
        ),
        (
            "capitals",
            "ŻÓŁW jutro 9:00",
            "- [ ] ŻÓŁW ⏰ 2026-10-15 09:00",
            "reminder",
        ),
        (
            "typed without diacritics",
            "Basen w srode",
            "- [ ] Basen 📅 2026-10-21",
            "due",
        ),
        (
            "only a date",
            "jutro o 9",
            "- [ ] jutro o 9 ⏰ 2026-10-15 09:00",
            "reminder",
        ),
        (
            "past is a note",
            "Wczoraj byłem u dentysty",
            "- Wczoraj byłem u dentysty",
            "note",
        ),
        (
            "past, lower case",
            "wczoraj byłem u lekarza",
            "- wczoraj byłem u lekarza",
            "note",
        ),
        (
            "plain note",
            "Pomysł: żółta ściana w salonie",
            "- Pomysł: żółta ściana w salonie",
            "note",
        ),
        (
            "amount is no time",
            "Podwyżka o 5 zł",
            "- Podwyżka o 5 zł",
            "note",
        ),
        (
            "token kept",
            "Kupić mleko ⏰ 2026-10-20 10:00",
            "- Kupić mleko ⏰ 2026-10-20 10:00",
            "note",
        ),
        (
            "due token kept",
            "Kupić mleko 📅 2026-10-20 jutro",
            "- Kupić mleko 📅 2026-10-20 jutro",
            "note",
        ),
        (
            "more lines",
            "\nLista zakupów jutro\r\nmleko\n\n  chleb  \n\n",
            "- [ ] Lista zakupów 📅 2026-10-15\n  mleko\n\n  chleb",
            "due",
        ),
        ("empty", "  \n \n", "", ""),
        ("nothing", "", "", ""),
    ];
    for (name, input, block, kind) in rows {
        let line = build(input);
        assert_eq!(line.block, block, "{name}");
        assert_eq!(capture_kind_name(line.kind), kind, "{name}");
    }
}

/// A day and a month in a street's name are no date: the line stays a note with the address as
/// typed (it used to lose the name and gain a due date months away). Neither are the end of a
/// school year and the number of a version or a chapter. A date typed next to them still makes
/// the task.
#[test]
fn names_are_no_dates() {
    // (locale, input, block, kind)
    let rows = [
        (
            UiLocale::Polish,
            "Odebrać paczkę z ul. 3 Maja 12",
            "- Odebrać paczkę z ul. 3 Maja 12",
            "note",
        ),
        (
            UiLocale::Polish,
            "Spotkanie na placu 1 Maja",
            "- Spotkanie na placu 1 Maja",
            "note",
        ),
        (
            UiLocale::Polish,
            "Dojechać na Rondo 11 Listopada",
            "- Dojechać na Rondo 11 Listopada",
            "note",
        ),
        (
            UiLocale::English,
            "Pick up the parcel from 12 May Street",
            "- Pick up the parcel from 12 May Street",
            "note",
        ),
        (
            UiLocale::German,
            "Treffen Straße des 17. Juni 135",
            "- Treffen Straße des 17. Juni 135",
            "note",
        ),
        (
            UiLocale::Polish,
            "Odebrać paczkę z ul. 3 Maja 12 w piątek o 18",
            "- [ ] Odebrać paczkę z ul. 3 Maja 12 ⏰ 2026-10-16 18:00",
            "reminder",
        ),
        (
            UiLocale::Polish,
            "Urodziny Żanety 3 maja",
            "- [ ] Urodziny Żanety 📅 2027-05-03",
            "due",
        ),
        (
            UiLocale::Polish,
            "Koniec roku szkolnego",
            "- Koniec roku szkolnego",
            "note",
        ),
        (
            UiLocale::Polish,
            "Akademia na koniec roku szkolnego",
            "- Akademia na koniec roku szkolnego",
            "note",
        ),
        (
            UiLocale::Polish,
            "Bug w wersji 2.11",
            "- Bug w wersji 2.11",
            "note",
        ),
        (
            UiLocale::English,
            "Read chapter 3.10",
            "- Read chapter 3.10",
            "note",
        ),
        (
            UiLocale::German,
            "Lies Kapitel 3.10",
            "- Lies Kapitel 3.10",
            "note",
        ),
        (
            UiLocale::Polish,
            "Oddać raport do końca roku",
            "- [ ] Oddać raport 📅 2026-12-31",
            "due",
        ),
        (
            UiLocale::Polish,
            "Wydać nową wersję do 15.11",
            "- [ ] Wydać nową wersję 📅 2026-11-15",
            "due",
        ),
    ];
    for (locale, input, block, kind) in rows {
        let line = build_capture_line(input, Some(&now()), Weekday::Monday, locale);
        assert_eq!(line.block, block, "{input}");
        assert_eq!(capture_kind_name(line.kind), kind, "{input}");
    }
}

#[test]
fn when_and_text() {
    let line = build("Kupić mleko jutro o 18");
    assert_eq!(line.text, "Kupić mleko");
    assert_eq!(line.when.expect("a date").to_string(), "2026-10-15 18:00");
    // English input understood with the English locale ("10/11" = October 11).
    let en = build_capture_line(
        "Dentist 10/11 3pm",
        Some(&now()),
        Weekday::Monday,
        UiLocale::English,
    );
    // (passed this year: next year)
    assert_eq!(en.block, "- [ ] Dentist ⏰ 2027-10-11 15:00");
    // Without a clock nothing is parsed.
    assert_eq!(
        build_capture_line("jutro o 9", None, Weekday::Monday, UiLocale::Polish).kind,
        CaptureKind::Note
    );
    // A note has no date.
    assert_eq!(build("Pomysł na prezent").when, None);
}

#[test]
fn hostile_input() {
    // Very long text and control characters never crash; the first line decides.
    let long_line = format!("{} jutro o 9", "ą".repeat(20000));
    let line = build(&long_line);
    assert_eq!(line.kind, CaptureKind::Reminder);
    assert!(line.block.ends_with("⏰ 2026-10-15 09:00"));
    let nul = build("a\0b jutro");
    assert_ne!(nul.kind, CaptureKind::Empty);
}
