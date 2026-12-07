//! Logseq syntax helpers (journal titles, page names, block conversion, UUIDs, timestamps)
//! (`tst_io_logseq.cpp`; its importer functions belong to part B).

mod common;

use brulion_dates::DateSpec;
use brulion_io::logseq::{
    JournalTitleFormat, LogbookDrawers, logseq_blocks_to_brulion, logseq_file_name_for_page,
    logseq_page_name_from_file, logseq_timestamp, parse_journal_title, take_logseq_page_properties,
    uuid_from_seed,
};
use common::strings;
use jiff::civil::{Date, date, time};
use regex::Regex;

const UUID: &str = "6523f6a0-1234-4abc-9def-0123456789ab";

#[test]
fn journal_titles() {
    let d = date(2026, 10, 14);
    // format, title, the date (None = no match), formatted
    let rows: Vec<(&str, &str, &str, Option<Date>, &str)> = vec![
        (
            "logseq default",
            "MMM do, yyyy",
            "Oct 14th, 2026",
            Some(d),
            "Oct 14th, 2026",
        ),
        (
            "lower case",
            "MMM do, yyyy",
            "oct 14th, 2026",
            Some(d),
            "Oct 14th, 2026",
        ),
        (
            "1st",
            "MMM do, yyyy",
            "Jan 1st, 2026",
            Some(date(2026, 1, 1)),
            "Jan 1st, 2026",
        ),
        (
            "22nd",
            "MMM do, yyyy",
            "Mar 22nd, 2026",
            Some(date(2026, 3, 22)),
            "Mar 22nd, 2026",
        ),
        (
            "sept",
            "MMM do, yyyy",
            "Sept 3rd, 2026",
            Some(date(2026, 9, 3)),
            "Sep 3rd, 2026",
        ),
        ("no ordinal", "MMM do, yyyy", "Oct 14, 2026", None, ""),
        ("impossible", "MMM do, yyyy", "Feb 30th, 2026", None, ""),
        (
            "roam",
            "MMMM do, yyyy",
            "October 14th, 2026",
            Some(d),
            "October 14th, 2026",
        ),
        ("iso", "yyyy-MM-dd", "2026-10-14", Some(d), "2026-10-14"),
        (
            "file name",
            "yyyy_MM_dd",
            "2026_10_14",
            Some(d),
            "2026_10_14",
        ),
        (
            "weekday",
            "EEE, dd.MM.yyyy",
            "Wed, 14.10.2026",
            Some(d),
            "Wed, 14.10.2026",
        ),
        (
            "long weekday",
            "EEEE, MMMM d, yyyy",
            "Wednesday, October 14, 2026",
            Some(d),
            "Wednesday, October 14, 2026",
        ),
        (
            "day first",
            "do MMMM yyyy",
            "14th October 2026",
            Some(d),
            "14th October 2026",
        ),
        ("us", "MM/dd/yyyy", "10/14/2026", Some(d), "10/14/2026"),
        (
            "quoted literal",
            "'Dzień' yyyy-MM-dd",
            "Dzień 2026-10-14",
            Some(d),
            "Dzień 2026-10-14",
        ),
        (
            "trailing text",
            "yyyy-MM-dd",
            "2026-10-14 notatka",
            None,
            "",
        ),
    ];
    for (name, format, title, expected, formatted) in rows {
        let f = JournalTitleFormat::new(format);
        assert_eq!(f.parse(title), expected, "{name}");
        if let Some(expected) = expected {
            assert_eq!(f.format(expected), formatted, "{name}");
        }
    }
}

#[test]
fn parse_journal_title_fallback() {
    let formats = [JournalTitleFormat::new("MMM do, yyyy")];
    assert_eq!(
        parse_journal_title("Oct 14th, 2026", &formats),
        Some(date(2026, 10, 14))
    );
    assert_eq!(
        parse_journal_title("2026-10-15", &formats),
        Some(date(2026, 10, 15))
    );
    assert_eq!(parse_journal_title("Projekty", &formats), None);
}

#[test]
fn page_names() {
    let rows = [
        ("plain", "Zażółć.md", "Zażółć"),
        (
            "namespace",
            "Projekty___Dom___Kuchnia.md",
            "Projekty/Dom/Kuchnia",
        ),
        ("legacy slash", "a%2Fb.md", "a/b"),
        ("question", "What%3F.md", "What?"),
        ("percent", "100%25 done.md", "100% done"),
        ("invalid escape", "bad%ZZ.md", "bad%ZZ"),
        ("org", "notatka.org", "notatka"),
    ];
    for (name, file, page) in rows {
        assert_eq!(logseq_page_name_from_file(file), page, "{name}");
    }
}

#[test]
fn file_names() {
    let rows = [
        ("namespace", "a/b", "a___b"),
        ("question", "What?", "What%3F"),
        ("percent", "100% done", "100%25 done"),
        ("hidden", ".hidden", "%2Ehidden"),
        ("polish colon", "Zażółć: gęślą", "Zażółć%3A gęślą"),
        ("hash", "C# notes", "C%23 notes"),
    ];
    for (name, page, file) in rows {
        assert_eq!(logseq_file_name_for_page(page), file, "{name}");
        assert_eq!(
            logseq_page_name_from_file(&format!("{file}.md")),
            page,
            "{name}"
        );
    }
}

#[test]
fn uuids() {
    let shape = Regex::new("^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")
        .unwrap();
    let a = uuid_from_seed("abc123");
    assert!(shape.is_match(&a), "{a}");
    assert_eq!(uuid_from_seed("abc123"), a);
    assert_ne!(uuid_from_seed("abc124"), a);
    assert!(shape.is_match(&uuid_from_seed("")));
    assert!(shape.is_match(&uuid_from_seed("żółw")));
    // SHA-1 of "abc" is a9993e364706816aba3e25717850c26c9cd0d89d: its first 16 bytes with the
    // version and variant bits set.
    assert_eq!(
        uuid_from_seed("abc"),
        "a9993e36-4706-416a-ba3e-25717850c26c"
    );
}

#[test]
fn timestamps() {
    assert_eq!(
        logseq_timestamp(DateSpec::new(date(2026, 10, 15), None), ""),
        "<2026-10-15 Thu>"
    );
    assert_eq!(
        logseq_timestamp(
            DateSpec::new(date(2026, 10, 15), Some(time(10, 0, 0, 0))),
            ".+1w"
        ),
        "<2026-10-15 Thu 10:00 .+1w>"
    );
}

#[test]
fn page_properties() {
    let rows: Vec<(&str, &str, Vec<&str>, &str)> = vec![
        (
            "leading lines",
            "title:: Projekty/Dom\nalias:: Dom, Remont\ntags:: praca\n\n- blok\n",
            vec!["title", "alias", "tags"],
            "- blok\n",
        ),
        (
            "first bullet",
            "- alias:: X\n  tags:: a\n- blok",
            vec!["alias", "tags"],
            "- blok",
        ),
        (
            "normal block",
            "- zwykły blok\n  key:: v",
            vec![],
            "- zwykły blok\n  key:: v",
        ),
        (
            "mixed bullet",
            "- tags:: a\n  zwykła linia\n- b",
            vec![],
            "- tags:: a\n  zwykła linia\n- b",
        ),
        ("upper case key", "Type:: Book\n- x", vec!["type"], "- x"),
        ("empty", "", vec![], ""),
    ];
    for (name, content, keys, body) in rows {
        let p = take_logseq_page_properties(content);
        assert_eq!(p.keys, strings(&keys), "{name}");
        assert_eq!(p.body, body, "{name}");
    }
}

#[test]
fn page_property_values() {
    let p = take_logseq_page_properties("alias:: Dom, Remont\ntags:: [[praca]], #dom\n- x");
    assert_eq!(p.values["alias"], "Dom, Remont");
    assert_eq!(p.values["tags"], "[[praca]], #dom");
}

#[test]
fn blocks() {
    let rows: Vec<(&str, String, String)> = vec![
        (
            "markers",
            "- TODO kup mleko\n- DOING pisz\n- DONE gotowe\n- LATER potem\n- NOW teraz\n- CANCELED nie\n\
             - CANCELLED nie2\n- WAITING czekam\n- WAIT też\n- IN-PROGRESS w toku\n- TODOs nie zadanie\n- TODO\n"
                .to_owned(),
            "- [ ] kup mleko\n- [/] pisz\n- [x] gotowe\n- [ ] potem\n- [/] teraz\n- [-] nie\n- [-] nie2\n\
             - [>] czekam\n- [>] też\n- [/] w toku\n- TODOs nie zadanie\n- [ ] \n"
                .to_owned(),
        ),
        (
            "priorities",
            "- TODO [#A] pilne\n- TODO zwykłe [#C]\n- [#B] nie zadanie\n".to_owned(),
            "- [ ] pilne ⏫\n- [ ] zwykłe 🔽\n- [#B] nie zadanie\n".to_owned(),
        ),
        (
            "planning",
            "- TODO raport\n  SCHEDULED: <2026-10-15 Thu 10:00 .+1w>\n  DEADLINE: <2026-10-20 Tue>\n".to_owned(),
            "- [ ] raport ⏳ 2026-10-15 10:00 📅 2026-10-20 🔁 every week when done\n".to_owned(),
        ),
        (
            "planning one line",
            "- TODO x\n  SCHEDULED: <2026-10-15 Thu> DEADLINE: <2026-10-16 Fri +1m>\n".to_owned(),
            "- [ ] x ⏳ 2026-10-15 📅 2026-10-16 🔁 every month\n".to_owned(),
        ),
        (
            "id and collapsed",
            format!("- blok z id\n  id:: {UUID}\n  collapsed:: true\n\t- dziecko\n"),
            format!("- blok z id ^{UUID}\n\t- dziecko\n"),
        ),
        // The drawer stays as written: Brulion reads Logseq's clocks and status history.
        (
            "logbook",
            "- DONE zadanie\n  SCHEDULED: <2026-10-14 Wed>\n  :LOGBOOK:\n\
             \x20 CLOCK: [2026-10-14 Wed 10:00:00]--[2026-10-14 Wed 11:00:00] =>  01:00:00\n\
             \x20 State \"DONE\"       from \"DOING\"      [2026-10-14 Wed 11:00]\n\
             \x20 :END:\n  dalszy tekst\n"
                .to_owned(),
            "- [x] zadanie ⏳ 2026-10-14\n  :LOGBOOK:\n\
             \x20 CLOCK: [2026-10-14 Wed 10:00:00]--[2026-10-14 Wed 11:00:00] =>  01:00:00\n\
             \x20 State \"DONE\"       from \"DOING\"      [2026-10-14 Wed 11:00]\n\
             \x20 :END:\n  dalszy tekst\n"
                .to_owned(),
        ),
        (
            "logbook running clock, tabs, crlf",
            "- projekt\r\n\t- NOW pisać rozdział\r\n\t  :LOGBOOK:\r\n\t  CLOCK: [2026-11-03 Tue 10:00:00]\r\n\
             \t  :END:\r\n\t  id:: abc\r\n"
                .to_owned(),
            "- projekt\r\n\t- [/] pisać rozdział ^abc\r\n\t  :LOGBOOK:\r\n\t  CLOCK: [2026-11-03 Tue 10:00:00]\r\n\
             \t  :END:\r\n"
                .to_owned(),
        ),
        // Lines inside the drawer are its own: never taken as the block's id or converted.
        (
            "logbook lines untouched",
            "- TODO ż\n  :LOGBOOK:\n  id:: w-szufladzie\n  {{embed [[Strona]]}}\n  SCHEDULED: <2026-10-15 Thu>\n\
             \x20 :END:\n"
                .to_owned(),
            "- [ ] ż\n  :LOGBOOK:\n  id:: w-szufladzie\n  {{embed [[Strona]]}}\n  SCHEDULED: <2026-10-15 Thu>\n\
             \x20 :END:\n"
                .to_owned(),
        ),
        (
            "logbook last line",
            "- DONE x\n  :LOGBOOK:\n  :END:".to_owned(),
            "- [x] x\n  :LOGBOOK:\n  :END:".to_owned(),
        ),
        (
            "embeds",
            "- {{embed [[Strona]]}}\n- {{embed ((abc-123))}}\n- `{{embed [[kod]]}}`\nTekst {{embed [[Inna]]}}\n"
                .to_owned(),
            "- ![[Strona]]\n- !((abc-123))\n- `{{embed [[kod]]}}`\nTekst ![[Inna]]\n".to_owned(),
        ),
        (
            "code block item",
            "- ```js\n  TODO nie\n  id:: x\n  ```\n- TODO tak\n".to_owned(),
            "- ```js\n  TODO nie\n  id:: x\n  ```\n- [ ] tak\n".to_owned(),
        ),
        (
            "code inside item",
            "- TODO zadanie\n  ```\n  SCHEDULED: <2026-10-15 Thu>\n  ```\n".to_owned(),
            "- [ ] zadanie\n  ```\n  SCHEDULED: <2026-10-15 Thu>\n  ```\n".to_owned(),
        ),
        (
            "crlf tabs",
            "- TODO a\r\n\t- DONE b\r\n\t  id:: abc\r\n".to_owned(),
            "- [ ] a\r\n\t- [x] b ^abc\r\n".to_owned(),
        ),
        (
            "text kept",
            "Tekst TODO nie\n# Nagłówek\n\nSCHEDULED: <2026-10-15 Thu>\n".to_owned(),
            "Tekst TODO nie\n# Nagłówek\n\nSCHEDULED: <2026-10-15 Thu>\n".to_owned(),
        ),
        ("logseq id wins", "- blok ^old\n  id:: new-id\n".to_owned(), "- blok ^new-id\n".to_owned()),
        ("uuid sanitised", "- blok\n  id:: a_b.c\n".to_owned(), "- blok ^a-b-c\n".to_owned()),
        (
            "empty bullet planning",
            "- \n  SCHEDULED: <2026-10-15 Thu>\n".to_owned(),
            "- ⏳ 2026-10-15\n".to_owned(),
        ),
        (
            "properties kept",
            "- blok\n  typ:: książka\n".to_owned(),
            "- blok\n  typ:: książka\n".to_owned(),
        ),
        ("star bullet", "* TODO gwiazdka\n".to_owned(), "* [ ] gwiazdka\n".to_owned()),
        // A code span right after the keyword is the task's text (it was dropped with the space).
        (
            "code span first",
            "- TODO `npm i` w katalogu\n- DONE `ą`\n".to_owned(),
            "- [ ] `npm i` w katalogu\n- [x] `ą`\n".to_owned(),
        ),
        ("removed last line", "- x\n  id:: y".to_owned(), "- x ^y\n".to_owned()),
        // Lines that cannot be converted stay as written (never silently dropped).
        (
            "unparsable planning kept",
            "- TODO x\n  SCHEDULED: <2026-13-45 Thu>\n".to_owned(),
            "- [ ] x\n  SCHEDULED: <2026-13-45 Thu>\n".to_owned(),
        ),
        (
            "unterminated logbook kept",
            "- DONE x\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00]\n  notatka\n- następny\n".to_owned(),
            "- [x] x\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00]\n  notatka\n- następny\n".to_owned(),
        ),
    ];
    for (name, input, expected) in rows {
        assert_eq!(
            logseq_blocks_to_brulion(&input, LogbookDrawers::Keep),
            expected,
            "{name}"
        );
    }
}

// For an export to apps that do not read Logseq's drawers (Obsidian).
#[test]
fn blocks_logbook_removed() {
    let rows = [
        (
            "removed",
            "- DONE zadanie\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00]--[2026-10-14 Wed 11:00] =>  01:00:00\n\
             \x20 :END:\n  dalszy tekst\n",
            "- [x] zadanie\n  dalszy tekst\n",
        ),
        (
            "lower case, crlf",
            "- DONE a\r\n  :logbook:\r\n  CLOCK: [2026-10-14 Wed 10:00]\r\n  :end:\r\n",
            "- [x] a\r\n",
        ),
        (
            "unterminated kept",
            "- DONE x\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00]\n  notatka\n- następny\n",
            "- [x] x\n  :LOGBOOK:\n  CLOCK: [2026-10-14 Wed 10:00]\n  notatka\n- następny\n",
        ),
    ];
    for (name, input, expected) in rows {
        assert_eq!(
            logseq_blocks_to_brulion(input, LogbookDrawers::Remove),
            expected,
            "{name}"
        );
    }
}
