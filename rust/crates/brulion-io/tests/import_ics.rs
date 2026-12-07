//! The iCalendar importer: events on journal pages, to-dos as tasks, time zones, recurrence,
//! alarms (`tst_io_import_ics.cpp`). The C++ test runs in a system zone with DST
//! (`useCentralEuropeanTime`) to catch date arithmetic done in the system zone; the Rust importer
//! never reads the system zone for these (a calendar's times go through `ImportOptions::time_zone`).

mod imp;

use brulion_io::importers::builtin_registry;
use imp::*;
use jiff::tz::TimeZone;

fn calendar(body: &str) -> Vec<u8> {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//PL\r\n{body}END:VCALENDAR\r\n")
        .replace('\n', "\r\n")
        .replace("\r\r\n", "\r\n")
        .into_bytes()
}

const EVENTS: &str = "X-WR-CALNAME:Praca\n\
BEGIN:VTIMEZONE\nTZID:Europe/Warsaw\nEND:VTIMEZONE\n\
BEGIN:VEVENT\nUID:e1\nSUMMARY:Spotkanie zespołu\n\
DTSTART;TZID=Europe/Warsaw:20261014T100000\nDTEND;TZID=Europe/Warsaw:20261014T113000\n\
RRULE:FREQ=WEEKLY;BYDAY=WE\nLOCATION:Sala 5\\, piętro 2\n\
DESCRIPTION:Agenda:\\n- budżet\\n# nie nagłówek\n\
BEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-PT15M\nEND:VALARM\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Lot do Krakowa\nDTSTART:20261014T060000Z\nDURATION:PT1H30M\n\
BEGIN:VALARM\nACTION:AUDIO\nTRIGGER;VALUE=DATE-TIME:20261014T040000Z\nEND:VALARM\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Urlop\nDTSTART;VALUE=DATE:20261020\nDTEND;VALUE=DATE:20261023\n\
BEGIN:VALARM\nTRIGGER:-PT15H\nACTION:DISPLAY\nEND:VALARM\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Odwołane\nSTATUS:CANCELLED\nDTSTART:20261014T120000Z\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Wyjątek serii\nRECURRENCE-ID;TZID=Europe/Warsaw:20261021T100000\n\
DTSTART;TZID=Europe/Warsaw:20261021T110000\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Bez daty\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Co drugi wtorek\nDTSTART;VALUE=DATE:20261013\nRRULE:FREQ=MONTHLY;BYDAY=2TU\n\
END:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Z końcem\nDTSTART:20261014T150000\nRRULE:FREQ=DAILY;COUNT=3\nEND:VEVENT\n\
BEGIN:VTODO\nSUMMARY:Raport kwartalny\nDUE;VALUE=DATE:20261031\nDTSTART;VALUE=DATE:20261025\n\
PRIORITY:1\nCATEGORIES:praca,Finanse firmy\nSTATUS:NEEDS-ACTION\nRRULE:FREQ=MONTHLY;BYMONTHDAY=-1\n\
BEGIN:VALARM\nTRIGGER;RELATED=END:-PT2H\nACTION:DISPLAY\nEND:VALARM\nEND:VTODO\n\
BEGIN:VTODO\nSUMMARY:Zrobione\nSTATUS:COMPLETED\nCOMPLETED:20261010T120000Z\n\
DUE:20261009T080000Z\nBEGIN:VALARM\nTRIGGER:-PT1H\nEND:VALARM\nEND:VTODO\n\
BEGIN:VTODO\nSUMMARY:W toku\nSTATUS:IN-PROCESS\nPRIORITY:5\nEND:VTODO\n";

#[test]
fn events_and_todos() {
    let r = import_with(
        "ics",
        &[bytes("praca.ics", &calendar(EVENTS))],
        &options(""),
    );
    assert_eq!(
        paths_of(&r),
        [
            "Praca.md",
            "journals/2026-10-13.md",
            "journals/2026-10-14.md",
            "journals/2026-10-20.md"
        ]
    );
    assert_eq!(
        text_at(&r, "journals/2026-10-14.md"),
        "- 08:00–09:30 Lot do Krakowa ⏰! 2026-10-14 06:00\n\
- 10:00–11:30 Spotkanie zespołu 🔁 every week on Wednesday ⏰ 2026-10-14 09:45\n  location:: Sala 5, piętro 2\n  Agenda:\n  \\- budżet\n  \\# nie nagłówek\n\
- 15:00 Z końcem 🔁 every day\n"
    );
    assert_eq!(
        text_at(&r, "journals/2026-10-20.md"),
        "- Urlop (→ 2026-10-22) ⏰ 2026-10-19 09:00\n"
    );
    assert_eq!(text_at(&r, "journals/2026-10-13.md"), "- Co drugi wtorek\n");
    assert_eq!(
        text_at(&r, "Praca.md"),
        "- [ ] Raport kwartalny #praca #Finanse-firmy ⏫ ⏳ 2026-10-25 📅 2026-10-31 🔁 every month on the last ⏰ 2026-10-30 22:00\n\
- [x] Zrobione 📅 2026-10-09 10:00 ✅ 2026-10-10\n\
- [/] W toku 🔼\n"
    );
    for f in &r.files {
        assert_eq!(f.append, f.path.starts_with("journals/"), "{}", f.path);
    }
    assert_eq!(r.warnings.len(), 3); // no start date, simplified rule, unsupported rule
}

#[test]
fn journal_settings_and_target_folder() {
    let mut o = options("Kalendarze");
    o.config.journals_folder = "Dziennik".to_owned();
    o.config.journal_file_format = "dd.MM.yyyy".to_owned();
    let data = calendar(
        "BEGIN:VEVENT\nSUMMARY:A\nDTSTART;VALUE=DATE:20261014\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:B\nDTSTART;VALUE=DATE:20261014\nEND:VEVENT\n\
BEGIN:VTODO\nSUMMARY:Zadanie\nEND:VTODO\n",
    );
    let r = import_with("ics", &[bytes("dom.ics", &data)], &o);
    assert_eq!(
        paths_of(&r),
        ["Dziennik/14.10.2026.md", "Kalendarze/dom.md"]
    );
    assert_eq!(text_at(&r, "Dziennik/14.10.2026.md"), "- A\n- B\n");
    assert_eq!(text_at(&r, "Kalendarze/dom.md"), "- [ ] Zadanie\n");
}

#[test]
fn unknown_zone_and_malformed() {
    let data = calendar(
        "garbage line without colon\n\
BEGIN:VEVENT\nSUMMARY:Mars\nDTSTART;TZID=Mars/Olympus:20261014T100000\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Zła data\nDTSTART:2026-13-45\nEND:VEVENT\n",
    );
    let r = import_with("ics", &[bytes("x.ics", &data)], &options(""));
    assert_eq!(text_at(&r, "journals/2026-10-14.md"), "- 10:00 Mars\n");
    assert_eq!(r.warnings.len(), 3); // malformed line, missing start, unknown zone
    let empty = import_with("ics", &[bytes("y.ics", b"\xFF\xFE garbage")], &options(""));
    assert!(empty.files.is_empty());
}

#[test]
fn untitled_todo() {
    let data = calendar("BEGIN:VTODO\nDUE:20261014T120000\nEND:VTODO\n");
    let r = import_with("ics", &[bytes("z.ics", &data)], &options(""));
    assert_eq!(
        text_at(&r, "z.md"),
        "- [ ] (no title) 📅 2026-10-14 12:00\n"
    );
}

#[test]
fn dollars_show_as_written() {
    // A calendar's texts hold no formulas: their dollars that would pair (also across the
    // description's lines) are escaped, the others stay as written (SYNTAX §11).
    let data = calendar(
        "BEGIN:VEVENT\nSUMMARY:Kino $x$\nDTSTART;VALUE=DATE:20261014\n\
LOCATION:Sala $5\nDESCRIPTION:Bilet $10\\nparking 5$\\n$3 i $4\nEND:VEVENT\n\
BEGIN:VTODO\nSUMMARY:Zapłacić $5\\, nie 10$\nEND:VTODO\n",
    );
    let r = import_with("ics", &[bytes("kino.ics", &data)], &options(""));
    let day = text_at(&r, "journals/2026-10-14.md");
    // The location (a property) stays as written; its dollar would pair with the text's.
    assert_eq!(
        day,
        "- Kino \\$x$\n  location:: Sala $5\n  Bilet \\$10\n  parking 5\\$\n  $3 i $4\n"
    );
    for exported in [false, true] {
        let shown = shown_text(&day, exported);
        for line in ["Kino $x$", "Bilet $10", "parking 5$", "$3 i $4"] {
            assert!(shown.contains(line), "{shown}");
        }
    }
    let tasks = text_at(&r, "kino.md");
    assert_eq!(tasks, "- [ ] Zapłacić \\$5, nie 10$\n");
    assert!(shown_text(&tasks, false).contains("Zapłacić $5, nie 10$"));
}

#[test]
fn summary_escaping() {
    let data = calendar(
        "BEGIN:VEVENT\nSUMMARY:# [[Nie link]] *gwiazdki*\\nDruga linia\nDTSTART;VALUE=DATE:20261014\nEND:VEVENT\n",
    );
    let r = import_with("ics", &[bytes("x.ics", &data)], &options(""));
    // The summary starts the bullet's content: block syntax there is escaped too.
    assert_eq!(
        text_at(&r, "journals/2026-10-14.md"),
        "- \\# \\[\\[Nie link\\]\\] \\*gwiazdki\\* Druga linia\n"
    );
    let list = calendar(
        "BEGIN:VEVENT\nSUMMARY:- nie lista\nDTSTART;VALUE=DATE:20261015\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:1. nie numer\nDTSTART:20261015T080000\nEND:VEVENT\n",
    );
    let l = import_with("ics", &[bytes("l.ics", &list)], &options(""));
    assert_eq!(
        text_at(&l, "journals/2026-10-15.md"),
        "- \\- nie lista\n- 08:00 1. nie numer\n"
    );
}

#[test]
fn byte_order_mark() {
    // Some Windows tools write a UTF-8 BOM before BEGIN:VCALENDAR.
    let mut data = b"\xEF\xBB\xBF".to_vec();
    data.extend(calendar(
        "BEGIN:VEVENT\nSUMMARY:Zebranie\nDTSTART;VALUE=DATE:20261014\nEND:VEVENT\n",
    ));
    let r = import_with("ics", &[bytes("bom.ics", &data)], &options(""));
    assert_eq!(text_at(&r, "journals/2026-10-14.md"), "- Zebranie\n");
    assert!(r.warnings.is_empty());
    let registry = builtin_registry();
    assert_eq!(
        registry
            .detect_importer(&[bytes("eksport", &data)], false)
            .map(|i| i.id().to_owned()),
        Some("ics".to_owned())
    );
}

#[test]
fn relative_times_across_dst() {
    // Durations and alarm offsets are computed in the vault's wall-clock zone (Europe/Warsaw here,
    // DST change on 2026-03-29 at 01:00 UTC). Days are nominal (-P1D: same time the day before),
    // hours exact (RFC 5545 3.3.6).
    let data = calendar(
        "BEGIN:VEVENT\nSUMMARY:Dyżur\nDTSTART:20260329T003000Z\nDURATION:PT2H\nEND:VEVENT\n\
BEGIN:VEVENT\nSUMMARY:Wizyta\nDTSTART;TZID=Europe/Warsaw:20260329T100000\n\
BEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-P1D\nEND:VALARM\n\
BEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-PT24H\nEND:VALARM\nEND:VEVENT\n",
    );
    let mut utc = options("");
    utc.time_zone = TimeZone::UTC;
    let a = import_with("ics", &[bytes("d.ics", &data)], &utc);
    assert_eq!(
        text_at(&a, "journals/2026-03-29.md"),
        "- 00:30–02:30 Dyżur\n- 08:00 Wizyta ⏰ 2026-03-28 08:00\n"
    );
    let w = import_with("ics", &[bytes("d.ics", &data)], &options(""));
    assert_eq!(
        text_at(&w, "journals/2026-03-29.md"),
        "- 01:30–04:30 Dyżur\n- 10:00 Wizyta ⏰ 2026-03-28 10:00 ⏰ 2026-03-28 09:00\n"
    );
}
