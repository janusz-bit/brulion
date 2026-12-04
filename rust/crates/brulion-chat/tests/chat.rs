//! The rows of `tests/core/chat/tst_chat.cpp`: a page's messages (frontmatter and a title
//! before them, indentation, blank lines and fenced code, Logseq tabs, CRLF, look-alikes), the
//! page it is about, messages written and appended byte for byte, new pages, titles, the
//! journal's line, the history, times, pictures, partners, parents, marks, flags, cuts by turns,
//! going back and forking, side chats and wake messages.

use brulion_chat::*;

fn roles(c: &Conversation) -> String {
    c.messages
        .iter()
        .map(|m| if m.role == Role::User { 'U' } else { 'A' })
        .collect()
}

fn dt(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> DateTime {
    jiff::civil::date(y, mo, d).at(h, mi, 0, 0)
}

fn append(content: &str, role: Role, markdown: &str) -> String {
    append_message(content, role, markdown, None, "pl")
}

fn fmt(role: Role, markdown: &str) -> String {
    format_message(role, markdown, "\n", None, "pl")
}

fn new_conv(question: &str, page: &str, language: &str) -> String {
    new_conversation(question, page, language, None, "", "")
}

#[test]
fn parses_messages() {
    let page = "---\nzadania: ignoruj\n---\n\
                - 🧑 Co mam jutro do zrobienia? ([[Dom]])\n\
                - 🤖 Jutro masz trzy zadania:\n\
                \n\
                \x20 - zapłacić czynsz — [[Dom]]\n\
                \x20   - przelew\n\
                \x20 - oddać raport\n\
                \n\
                \x20 Coś jeszcze?\n\
                \n\
                - 🧑 Przesuń czynsz na piątek\n";
    let c = parse(page);
    assert_eq!(roles(&c), "UAU");
    assert_eq!(c.page, "Dom");
    assert_eq!(c.messages[0].text, "Co mam jutro do zrobienia? ([[Dom]])");
    assert_eq!(c.messages[0].line, 3);
    assert_eq!(
        c.messages[1].text,
        "Jutro masz trzy zadania:\n\n- zapłacić czynsz — [[Dom]]\n  - przelew\n- oddać raport\n\nCoś jeszcze?"
    );
    assert_eq!(c.messages[1].line, 4);
    assert_eq!(c.messages[1].end_line, 10);
    assert_eq!(c.messages[2].text, "Przesuń czynsz na piątek");
    assert_eq!(c.messages[2].line, 12);
}

#[test]
fn parses_code_and_outlines() {
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "code under a message",
            "- 🤖\n  ```luau\n  print(\"zażółć\")\n\n  - 🧑 not a message\n  ```\n",
            "A",
            "```luau\nprint(\"zażółć\")\n\n- 🧑 not a message\n```",
        ),
        (
            "a fence at the start of a line",
            "- 🧑 Pokaż\n```\n- 🤖 inside the code\n```\n- 🤖 Gotowe\n",
            "UA",
            "Gotowe",
        ),
        (
            "tabs (Logseq)",
            "- 🧑 Pytanie\n- 🤖 Odpowiedź\n\t- punkt\n\t\t- głębiej\n",
            "UA",
            "Odpowiedź\n- punkt\n\t- głębiej",
        ),
        (
            "CRLF",
            "- 🧑 Ąę\r\n- 🤖 Óż\r\n  dalej\r\n",
            "UA",
            "Óż\ndalej",
        ),
        (
            "a line typed between messages",
            "- 🧑 Pytanie\n- 🤖 Odpowiedź\n  więcej\n- moja notatka\n",
            "UA",
            "Odpowiedź\nwięcej\n- moja notatka",
        ),
        ("other markers", "* 🧑 gwiazdka\n+ 🤖 plus\n", "UA", "plus"),
        ("a bare marker", "- 🧑 Pytanie\n- 🤖\n", "UA", ""),
        (
            "no final line break",
            "- 🧑 Pytanie\n- 🤖 bez końca",
            "UA",
            "bez końca",
        ),
        (
            "look-alikes",
            "- 🧑x\n-🤖 no space\n  - 🤖 indented\n🧑 no marker\n",
            "",
            "",
        ),
        (
            "a title before the messages",
            "# Rozmowa\n\nWstęp.\n- 🧑 Pytanie\n",
            "U",
            "Pytanie",
        ),
        (
            "frontmatter that looks like one",
            "---\nlista:\n- 🧑 w frontmatterze\n---\n- 🤖 Odpowiedź\n",
            "A",
            "Odpowiedź",
        ),
        (
            "an unclosed frontmatter",
            "---\n- 🧑 Pytanie\n",
            "U",
            "Pytanie",
        ),
        ("empty", "", "", ""),
    ];
    for (name, page, r, last) in rows {
        let c = parse(page);
        assert_eq!(&roles(&c), r, "{name}");
        if let Some(m) = c.messages.last() {
            assert_eq!(&m.text, last, "{name}");
        }
    }
}

#[test]
fn the_page_it_is_about() {
    let rows = [
        ("- 🧑 Streść ([[Dom]])\n", "Dom"),
        ("- 🧑 Co tu? ([[Projekty/Dom|dom]])  \n", "Projekty/Dom"),
        ("- 🧑 Co tu? ([[Dom#Ogród]])\n", "Dom"),
        ("- 🧑 Co z [[Dom]] i reszta?\n", ""),
        ("- 🧑 Pytanie\n  ([[Dom]])\n", ""),
        ("- 🧑 Pytanie\n- 🤖 Tak\n- 🧑 A to? ([[Dom]])\n", ""),
        ("- 🤖 Cześć ([[Dom]])\n- 🧑 Hej ([[Praca]])\n", "Praca"),
    ];
    for (page, about) in rows {
        assert_eq!(parse(page).page, about, "{page}");
    }
}

#[test]
fn formats_messages() {
    use Role::*;
    let rows: &[(&str, Role, &str, &str)] = &[
        (
            "one line",
            User,
            "  Zażółć gęślą jaźń  ",
            "- 🧑 Zażółć gęślą jaźń\n",
        ),
        (
            "lines and blank lines",
            Assistant,
            "\n\nPierwsza\n\n- punkt\n  - podpunkt\n\n\n",
            "- 🤖 Pierwsza\n\n  - punkt\n    - podpunkt\n",
        ),
        (
            "a list first",
            Assistant,
            "- jeden\n- dwa",
            "- 🤖\n  - jeden\n  - dwa\n",
        ),
        (
            "a heading first",
            Assistant,
            "## Plan\ntekst",
            "- 🤖\n  ## Plan\n  tekst\n",
        ),
        (
            "code first",
            Assistant,
            "```luau\nprint(1)\n\nprint(2)\n```",
            "- 🤖\n  ```luau\n  print(1)\n\n  print(2)\n  ```\n",
        ),
        (
            "an unclosed fence",
            Assistant,
            "Kod:\n~~~~\nx = 1",
            "- 🤖 Kod:\n  ~~~~\n  x = 1\n  ~~~~\n",
        ),
        (
            "reminders",
            Assistant,
            "Masz ⏰ 2026-11-16 09:00 i ⏰! 2026-11-17, (@2026-11-18 10:00) oraz ⏰ jutro",
            "- 🤖 Masz `⏰ 2026-11-16 09:00` i `⏰! 2026-11-17`, `(@2026-11-18 10:00)` oraz ⏰ jutro\n",
        ),
        (
            "a reminder in a code span",
            User,
            "To `⏰ 2026-11-16` i ``a ⏰ 2026-11-16 b``",
            "- 🧑 To `⏰ 2026-11-16` i ``a ⏰ 2026-11-16 b``\n",
        ),
        (
            "an unmatched backtick",
            User,
            "a ` b ⏰ 2026-11-16",
            "- 🧑 a ` b `⏰ 2026-11-16`\n",
        ),
        (
            "a reminder in code",
            Assistant,
            "x\n```\n⏰ 2026-11-16 09:00\n```",
            "- 🤖 x\n  ```\n  ⏰ 2026-11-16 09:00\n  ```\n",
        ),
        (
            "a reminder on a later line",
            Assistant,
            "x\n- [ ] czynsz ⏰ 2026-11-16",
            "- 🤖 x\n  - [ ] czynsz `⏰ 2026-11-16`\n",
        ),
        ("empty", Assistant, "  \n ", "- 🤖\n"),
    ];
    for (name, role, markdown, expected) in rows {
        assert_eq!(&fmt(*role, markdown), expected, "{name}");
    }
}

#[test]
fn round_trips() {
    for markdown in [
        "Pierwszy akapit.\n\nDrugi, z [[Linkiem]].",
        "Lista:\n- a\n  - b\n1. c",
        "```luau\nlocal x = 1\n\n  return x\n```\nKoniec.",
        "- [ ] zadanie\n- [x] zrobione",
    ] {
        let page = append(
            &append("", Role::User, "Pytanie"),
            Role::Assistant,
            markdown,
        );
        let c = parse(&page);
        assert_eq!(roles(&c), "UA");
        assert_eq!(c.messages.last().unwrap().text, markdown);
    }
}

#[test]
fn appends_byte_for_byte() {
    let rows = [
        ("", "- 🤖 Tak\n  dobrze\n"),
        ("- 🧑 Ą\n", "- 🧑 Ą\n- 🤖 Tak\n  dobrze\n"),
        ("- 🧑 Ą", "- 🧑 Ą\n- 🤖 Tak\n  dobrze\n"),
        (
            "---\r\nzadania: ignoruj\r\n---\r\n- 🧑 Ą",
            "---\r\nzadania: ignoruj\r\n---\r\n- 🧑 Ą\r\n- 🤖 Tak\r\n  dobrze\r\n",
        ),
        ("- 🧑 Ą\n\n", "- 🧑 Ą\n\n- 🤖 Tak\n  dobrze\n"),
    ];
    for (content, expected) in rows {
        assert_eq!(
            append(content, Role::Assistant, "Tak\r\ndobrze"),
            expected,
            "{content:?}"
        );
    }
}

#[test]
fn new_conversations() {
    let rows = [
        (
            "Co mam jutro?",
            "",
            "pl",
            "---\nzadania: ignoruj\n---\n- 🧑 Co mam jutro?\n",
        ),
        (
            "What is due?\nAnd later?",
            "Dom",
            "en",
            "---\ntasks: ignore\n---\n- 🧑 What is due? ([[Dom]])\n  And later?\n",
        ),
        (
            "  ",
            "Dom",
            "pl",
            "---\nzadania: ignoruj\n---\n- 🧑 ([[Dom]])\n",
        ),
        (
            "```\nx\n```",
            "Dom",
            "pl",
            "---\nzadania: ignoruj\n---\n- 🧑 ([[Dom]])\n  ```\n  x\n  ```\n",
        ),
    ];
    for (question, page, language, expected) in rows {
        let content = new_conv(question, page, language);
        assert_eq!(content, expected);
        let c = parse(&content);
        assert_eq!(roles(&c), "U");
        assert_eq!(c.page, page);
    }
}

#[test]
fn page_titles() {
    let long_word = "ż".repeat(80);
    let sixty = format!("AI/2026-11-15 {}", "ż".repeat(60));
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "Co mam jutro do zrobienia?",
            "pl",
            "AI/2026-11-15 Co mam jutro do zrobienia",
        ),
        (
            "Streść [[Projekty/Dom|dom]] i **[[Praca#Plan]]** `x`!",
            "pl",
            "AI/2026-11-15 Streść dom i Praca x",
        ),
        ("a/b: c? <d> | e #f ^g", "pl", "AI/2026-11-15 a b c d e f g"),
        (
            "Przygotuj mi proszę dokładny plan przeprowadzki z listą rzeczy do spakowania",
            "pl",
            "AI/2026-11-15 Przygotuj mi proszę dokładny plan przeprowadzki z listą",
        ),
        (&long_word, "pl", &sixty),
        (
            "\n```\nkod\n```\n- Druga linia\n",
            "pl",
            "AI/2026-11-15 kod",
        ),
        ("- [ ] Zadanie", "pl", "AI/2026-11-15 Zadanie"),
        ("???", "pl", "AI/2026-11-15 Rozmowa"),
        ("", "en", "AI/2026-11-15 Conversation"),
        ("...ukryty", "pl", "AI/2026-11-15 ukryty"),
    ];
    for (question, language, title) in rows {
        assert_eq!(
            page_title(question, jiff::civil::date(2026, 11, 15), language),
            title
        );
        assert!(in_folder(title));
    }
}

#[test]
fn folders() {
    assert_eq!(folder(), "AI");
    assert!(in_folder("AI/2026-11-15 Pytanie"));
    assert!(in_folder("ai/x.md"));
    assert!(!in_folder("AI"));
    assert!(!in_folder("AIx/a"));
    assert!(!in_folder("Projekty/AI/a"));
    assert_eq!(
        journal_entry("AI/2026-11-15 Pytanie"),
        "- 🤖 [[AI/2026-11-15 Pytanie]]"
    );
}

#[test]
fn histories() {
    let c = parse(
        "- 🤖 Witaj\n- 🧑 Pierwsze\n- 🧑 Drugie\n- 🤖\n- 🤖 Odpowiedź\n  dalej\n- 🧑 Trzecie\n",
    );
    let h = history(&c, 0, true);
    assert_eq!(h.len(), 3);
    assert_eq!(h[0].role, "user");
    assert_eq!(h[0].content, "Pierwsze\n\nDrugie");
    assert_eq!(h[1].role, "assistant");
    assert_eq!(h[1].content, "Odpowiedź\ndalej");
    assert_eq!(h[2].content, "Trzecie");
    assert!(history(&parse("- 🤖 tylko AI\n"), 0, true).is_empty());
    assert!(history(&Conversation::default(), 0, true).is_empty());
}

#[test]
fn times_of_messages() {
    let rows = [
        (
            "Polish",
            "- 🧑 Pytanie\n  czas:: 2026-11-15 09:12\n- 🤖 Odpowiedź\n  czas:: 2026-11-15 09:13\n  dalej\n",
            "UA",
            "09:12 09:13",
            "Odpowiedź\ndalej",
        ),
        (
            "English, a list first",
            "- 🧑 Q\n  time:: 2026-11-15 21:05\n- 🤖\n  time:: 2026-11-15 21:06\n  - one\n  - two\n",
            "UA",
            "21:05 21:06",
            "- one\n- two",
        ),
        (
            "an old page: none",
            "- 🧑 Pytanie\n- 🤖 Odpowiedź\n",
            "UA",
            "- -",
            "Odpowiedź",
        ),
        (
            "a tab (Logseq), any case",
            "- 🧑 Pytanie\n\tCZAS:: 2026-11-15 7:05\n\tdalej\n",
            "U",
            "07:05",
            "Pytanie\ndalej",
        ),
        (
            "not the first line under it: text",
            "- 🧑 Pytanie\n  dalej\n  czas:: 2026-11-15 09:12\n",
            "U",
            "-",
            "Pytanie\ndalej\nczas:: 2026-11-15 09:12",
        ),
        (
            "malformed: text",
            "- 🧑 Pytanie\n  czas:: wczoraj\n",
            "U",
            "-",
            "Pytanie\nczas:: wczoraj",
        ),
        (
            "no such day: text",
            "- 🧑 Pytanie\n  czas:: 2026-02-30 09:12\n",
            "U",
            "-",
            "Pytanie\nczas:: 2026-02-30 09:12",
        ),
        (
            "no such hour: text",
            "- 🧑 Pytanie\n  czas:: 2026-11-15 25:00\n",
            "U",
            "-",
            "Pytanie\nczas:: 2026-11-15 25:00",
        ),
        (
            "at the margin: no message's",
            "- 🧑 Pytanie\nczas:: 2026-11-15 09:12\n",
            "U",
            "-",
            "Pytanie\nczas:: 2026-11-15 09:12",
        ),
        (
            "CRLF",
            "- 🧑 Ą\r\n  czas:: 2026-11-15 09:12\r\n  ę\r\n",
            "U",
            "09:12",
            "Ą\nę",
        ),
    ];
    for (name, page, r, times, last) in rows {
        let c = parse(page);
        assert_eq!(roles(&c), r, "{name}");
        let got: Vec<String> = c
            .messages
            .iter()
            .map(|m| {
                m.time.map_or("-".to_owned(), |t| {
                    format!("{:02}:{:02}", t.hour(), t.minute())
                })
            })
            .collect();
        assert_eq!(got.join(" "), times, "{name}");
        assert_eq!(c.messages.last().unwrap().text, last, "{name}");
        if let Some(t) = c.messages[0].time {
            assert_eq!(t.date(), jiff::civil::date(2026, 11, 15));
        }
    }
}

#[test]
fn writes_times() {
    let at = dt(2026, 11, 15, 9, 12);
    assert_eq!(
        format_message(Role::User, "Zażółć", "\n", Some(at), "pl"),
        "- 🧑 Zażółć\n  czas:: 2026-11-15 09:12\n"
    );
    assert_eq!(
        format_message(Role::Assistant, "- jeden\n- dwa", "\n", Some(at), "en"),
        "- 🤖\n  time:: 2026-11-15 09:12\n  - jeden\n  - dwa\n"
    );
    assert_eq!(
        format_message(Role::Assistant, "", "\r\n", Some(at), "pl"),
        "- 🤖\r\n  czas:: 2026-11-15 09:12\r\n"
    );
    assert_eq!(
        format_message(Role::User, "bez czasu", "\n", None, "pl"),
        "- 🧑 bez czasu\n"
    );
    // The key the page uses already, else its frontmatter's language, else the one given.
    assert_eq!(
        append_message(
            "- 🧑 Q\n  time:: 2026-11-15 09:00\n",
            Role::Assistant,
            "A",
            Some(at),
            "pl"
        ),
        "- 🧑 Q\n  time:: 2026-11-15 09:00\n- 🤖 A\n  time:: 2026-11-15 09:12\n"
    );
    assert_eq!(
        append_message(
            "---\nzadania: ignoruj\n---\n- 🧑 Q\n",
            Role::Assistant,
            "A",
            Some(at),
            "en"
        ),
        "---\nzadania: ignoruj\n---\n- 🧑 Q\n- 🤖 A\n  czas:: 2026-11-15 09:12\n"
    );
    assert_eq!(
        append_message("- 🧑 Q\n", Role::Assistant, "A", Some(at), "en"),
        "- 🧑 Q\n- 🤖 A\n  time:: 2026-11-15 09:12\n"
    );
    // Written and read back: the same text and time.
    let later = dt(2026, 11, 15, 9, 13);
    let page = append_message(
        &new_conversation("Co mam jutro?", "Dom", "pl", Some(at), "", ""),
        Role::Assistant,
        "Jutro:\n\n- czynsz",
        Some(later),
        "pl",
    );
    let c = parse(&page);
    assert_eq!(roles(&c), "UA");
    assert_eq!(c.page, "Dom");
    assert_eq!(c.messages[0].text, "Co mam jutro? ([[Dom]])");
    assert_eq!(c.messages[0].time, Some(at));
    assert_eq!(c.messages[0].end_line, 4);
    assert_eq!(c.messages[1].text, "Jutro:\n\n- czynsz");
    assert_eq!(c.messages[1].time, Some(later));
    // The model gets no time line.
    assert_eq!(history(&c, 0, true)[0].content, "Co mam jutro? ([[Dom]])");
}

#[test]
fn partners() {
    let rows = [
        (
            "---\nzadania: ignoruj\n---\n- 🧑 Ą\n",
            "pirat/rozmowa",
            "---\nzadania: ignoruj\npartner: pirat/rozmowa\n---\n- 🧑 Ą\n",
        ),
        (
            "---\npartner: stary\ntasks: ignore\n---\n- 🧑 Ą\n",
            "nowy",
            "---\npartner: nowy\ntasks: ignore\n---\n- 🧑 Ą\n",
        ),
        (
            "---\nzadania: ignoruj\nPartner: stary\n---\n- 🧑 Ą\n",
            "",
            "---\nzadania: ignoruj\n---\n- 🧑 Ą\n",
        ),
        ("- 🧑 Ą\n", "", "- 🧑 Ą\n"),
        ("- 🧑 Ą\n", "pirat", "---\npartner: pirat\n---\n- 🧑 Ą\n"),
        (
            "---\r\nzadania: ignoruj\r\npartner: a\r\n---\r\n- 🧑 Ą\r\n",
            "b",
            "---\r\nzadania: ignoruj\r\npartner: b\r\n---\r\n- 🧑 Ą\r\n",
        ),
        ("---\n- 🧑 Ą\n", "b", "---\npartner: b\n---\n---\n- 🧑 Ą\n"),
    ];
    for (content, partner, expected) in rows {
        let changed = set_partner(content, partner);
        assert_eq!(changed, expected);
        assert_eq!(parse(&changed).partner, partner);
        assert_eq!(set_partner(&changed, partner), changed);
    }
}

#[test]
fn code_threads() {
    let start = new_conversation("Napraw testy żółwia", "", "pl", None, "acp:claude", "");
    assert_eq!(parse(&start).project, "");
    let mut thread = set_field(&start, "project", "brulion");
    thread = set_field(
        &thread,
        "worktree",
        "\"/home/ala/.brulion/worktrees/brulion/napraw testy\"",
    );
    thread = set_field(&thread, "branch", "brulion/napraw-testy");
    let c = parse(&thread);
    assert_eq!(c.project, "brulion");
    assert_eq!(
        c.worktree,
        "/home/ala/.brulion/worktrees/brulion/napraw testy"
    );
    assert_eq!(c.branch, "brulion/napraw-testy");
    assert_eq!(c.partner, "acp:claude");
    assert_eq!(c.messages.len(), 1);
    assert_eq!(c.messages[0].text, "Napraw testy żółwia");
    // Changed in place, then taken out; the rest stays byte for byte.
    let moved = set_field(&thread, "branch", "main");
    assert_eq!(parse(&moved).branch, "main");
    assert_eq!(moved.matches("branch:").count(), 1);
    assert_eq!(
        set_field(&set_field(&moved, "branch", ""), "worktree", ""),
        set_field(&start, "project", "brulion")
    );
    // One line, whatever is given.
    let sneaky = set_field(&start, "project", "x\npartner: acp:zly");
    assert_eq!(parse(&sneaky).partner, "acp:claude");
    assert_eq!(parse(&sneaky).project, "x partner: acp:zly");
    // CRLF pages keep their line endings; a page without a frontmatter gets one.
    let crlf = "---\r\nzadania: ignoruj\r\n---\r\n- 🧑 Hej\r\n";
    assert_eq!(
        set_field(crlf, "project", "p"),
        "---\r\nzadania: ignoruj\r\nproject: p\r\n---\r\n- 🧑 Hej\r\n"
    );
    assert_eq!(
        set_field("- 🧑 Hej\n", "project", "p"),
        "---\nproject: p\n---\n- 🧑 Hej\n"
    );
}

#[test]
fn flags() {
    let four = "- 🧑 Pytanie\n- 🤖 Odpowiedź\n- 🧑 Dalej\n- 🤖 Druga\n";
    let rows: Vec<(String, &str)> = vec![
        (format!("---\nzadania: ignoruj\n---\n{four}"), "----"),
        (four.to_owned(), "----"),
        (
            format!("---\nzadania: ignoruj\nzgłoszone: [2]\nukryte: [4]\n---\n{four}"),
            "-R-H",
        ),
        (
            format!("---\ntasks: ignore\nreported: [4]\nhidden: [2]\n---\n{four}"),
            "-H-R",
        ),
        (
            format!("---\nZGŁOSZONE: [2]\nHidden: 4\n---\n{four}"),
            "-R-H",
        ),
        (format!("---\nukryte: 2, 4\n---\n{four}"), "-H-H"),
        (
            format!("---\nukryte:\n  - 2\n  - \"4\"\nzadania: ignoruj\n---\n{four}"),
            "-H-H",
        ),
        (format!("---\nukryte:\n- 2\n- 4\n---\n{four}"), "-H-H"),
        (
            format!("---\nzgłoszone: [2]\nukryte: [2]\n---\n{four}"),
            "-R--",
        ),
        (
            format!("---\nzgłoszone: [2]\nreported: [4]\n---\n{four}"),
            "-R-R",
        ),
        (
            format!("---\nukryte: tak\nzgłoszone: [x, -3, 2.5, 0, 99999999999]\n---\n{four}"),
            "----",
        ),
        (format!("---\nukryte: [9, 4]\n---\n{four}"), "---H"),
        (format!("---\nukryte: [2] # za długie\n---\n{four}"), "-H--"),
        (format!("---\nukryte:[2]\n---\n{four}"), "----"),
        (
            "---\r\nukryte: [2]\r\n---\r\n- 🧑 ą\r\n- 🤖 ę\r\n".to_owned(),
            "-H",
        ),
        (
            "- 🧑 Pytanie\n  ukryte:: [1]\n- 🤖 Odpowiedź\nukryte: [2]\n".to_owned(),
            "--",
        ),
        ("---\nukryte: [1]\n- 🧑 ą\n".to_owned(), "-"),
    ];
    for (page, flags) in rows {
        let got: String = parse(&page)
            .messages
            .iter()
            .map(|m| match m.flag {
                Flag::Reported => 'R',
                Flag::Hidden => 'H',
                Flag::None => '-',
            })
            .collect();
        assert_eq!(got, flags, "{page:?}");
    }
}

#[test]
fn sets_flags() {
    let two = "- 🧑 Zażółć\n- 🤖 Gęślą jaźń\n";
    use Flag::{Hidden as H, None as N, Reported as R};
    let rows: Vec<(&str, String, i32, Flag, &str, String)> = vec![
        (
            "added at the frontmatter's end",
            format!("---\nzadania: ignoruj\npartner: pirat\n---\n{two}"),
            2,
            R,
            "pl",
            format!("---\nzadania: ignoruj\npartner: pirat\nzgłoszone: [2]\n---\n{two}"),
        ),
        (
            "an English page",
            format!("---\ntasks: ignore\n---\n{two}"),
            2,
            H,
            "pl",
            format!("---\ntasks: ignore\nhidden: [2]\n---\n{two}"),
        ),
        (
            "no frontmatter",
            two.into(),
            2,
            H,
            "pl",
            format!("---\nukryte: [2]\n---\n{two}"),
        ),
        (
            "no frontmatter, English",
            two.into(),
            2,
            R,
            "en",
            format!("---\nreported: [2]\n---\n{two}"),
        ),
        (
            "the language of the times",
            "- 🧑 a\n  time:: 2026-11-15 09:12\n- 🤖 b\n".into(),
            2,
            H,
            "pl",
            "---\nhidden: [2]\n---\n- 🧑 a\n  time:: 2026-11-15 09:12\n- 🤖 b\n".into(),
        ),
        (
            "in order",
            format!("---\nukryte: [5]\n---\n{two}"),
            2,
            H,
            "pl",
            format!("---\nukryte: [2, 5]\n---\n{two}"),
        ),
        (
            "from hidden to reported",
            format!("---\nzadania: ignoruj\nukryte: [2, 4]\n---\n{two}"),
            2,
            R,
            "pl",
            format!("---\nzadania: ignoruj\nukryte: [4]\nzgłoszone: [2]\n---\n{two}"),
        ),
        (
            "the last one taken out",
            format!("---\nzadania: ignoruj\nukryte: [2]\npartner: pirat\n---\n{two}"),
            2,
            N,
            "pl",
            format!("---\nzadania: ignoruj\npartner: pirat\n---\n{two}"),
        ),
        (
            "its key as written",
            format!("---\nUkryte: 4\n---\n{two}"),
            2,
            H,
            "pl",
            format!("---\nUkryte: [2, 4]\n---\n{two}"),
        ),
        (
            "a block list becomes a flow list",
            format!("---\nukryte:\n  - 4\n  - 6\nzadania: ignoruj\n---\n{two}"),
            2,
            H,
            "pl",
            format!("---\nukryte: [2, 4, 6]\nzadania: ignoruj\n---\n{two}"),
        ),
        (
            "CRLF",
            "---\r\nzadania: ignoruj\r\n---\r\n- 🧑 a\r\n- 🤖 b\r\n".into(),
            2,
            R,
            "pl",
            "---\r\nzadania: ignoruj\r\nzgłoszone: [2]\r\n---\r\n- 🧑 a\r\n- 🤖 b\r\n".into(),
        ),
        (
            "CRLF without a frontmatter or a last line break",
            "- 🧑 a\r\n- 🤖 b".into(),
            2,
            R,
            "pl",
            "---\r\nzgłoszone: [2]\r\n---\r\n- 🧑 a\r\n- 🤖 b".into(),
        ),
        (
            "two entries of a flag become one",
            format!("---\nzgłoszone: [2]\nreported: [4]\n---\n{two}"),
            6,
            R,
            "pl",
            format!("---\nzgłoszone: [2, 4, 6]\n---\n{two}"),
        ),
        (
            "its mark already",
            format!("---\nukryte: [2]\n---\n{two}"),
            2,
            H,
            "pl",
            format!("---\nukryte: [2]\n---\n{two}"),
        ),
        (
            "no mark to take away",
            format!("---\nzadania: ignoruj\n---\n{two}"),
            2,
            N,
            "pl",
            format!("---\nzadania: ignoruj\n---\n{two}"),
        ),
        ("no message 0", two.into(), 0, H, "pl", two.into()),
        (
            "an unclosed frontmatter",
            "---\nzadania: ignoruj\n- 🧑 a\n- 🤖 b\n".into(),
            2,
            H,
            "en",
            "---\nukryte: [2]\n---\n---\nzadania: ignoruj\n- 🧑 a\n- 🤖 b\n".into(),
        ),
        (
            "closed by ...",
            format!("---\nzadania: ignoruj\n...\n{two}"),
            2,
            H,
            "pl",
            format!("---\nzadania: ignoruj\nukryte: [2]\n...\n{two}"),
        ),
    ];
    for (name, page, number, flag, language, expected) in rows {
        let changed = set_flag(&page, number, flag, language);
        assert_eq!(changed, expected, "{name}");
        if changed == page {
            continue;
        }
        let before = parse(&page);
        let after = parse(&changed);
        assert_eq!(after.messages.len(), before.messages.len(), "{name}");
        for (i, (a, b)) in after.messages.iter().zip(&before.messages).enumerate() {
            assert_eq!(a.text, b.text, "{name}");
            if i + 1 == number as usize {
                assert_eq!(a.flag, flag, "{name}");
            }
        }
        assert_eq!(after.partner, before.partner);
        assert_eq!(
            set_flag(&changed, number, flag, language),
            changed,
            "{name}"
        );
    }
}

#[test]
fn flags_come_and_go() {
    let mut page = new_conv("Co to za roślina?", "", "pl");
    page = append(&page, Role::Assistant, "To **żółw** <script>");
    page = append(&page, Role::User, "A ta?");
    page = append(&page, Role::Assistant, "Paproć.");
    let original = page.clone();
    page = set_flag(&page, 2, Flag::Reported, "pl");
    page = set_flag(&page, 4, Flag::Hidden, "pl");
    assert_eq!(
        page,
        "---\nzadania: ignoruj\nzgłoszone: [2]\nukryte: [4]\n---\n- 🧑 Co to za roślina?\n\
         - 🤖 To **żółw** <script>\n- 🧑 A ta?\n- 🤖 Paproć.\n"
    );
    page = append(&page, Role::User, "Dzięki");
    let c = parse(&page);
    assert_eq!(c.messages[1].flag, Flag::Reported);
    assert_eq!(c.messages[3].flag, Flag::Hidden);
    assert_eq!(c.messages[4].flag, Flag::None);
    let plain = append(&original, Role::User, "Dzięki");
    assert_eq!(history(&c, 0, true), history(&parse(&plain), 0, true));
    page = set_flag(&set_flag(&page, 2, Flag::None, "pl"), 4, Flag::None, "pl");
    assert_eq!(page, plain);
}

#[test]
fn flag_keys() {
    assert_eq!(flag_key(Flag::Reported, "pl"), "zgłoszone");
    assert_eq!(flag_key(Flag::Hidden, "pl"), "ukryte");
    assert_eq!(flag_key(Flag::Reported, "en"), "reported");
    assert_eq!(flag_key(Flag::Hidden, "de"), "hidden");
    assert_eq!(flag_key(Flag::None, "pl"), "");
}

#[test]
fn partner_of_a_page() {
    assert_eq!(
        parse("---\npartner: \"pirat/rozmowa\"\n---\n- 🧑 Ą\n").partner,
        "pirat/rozmowa"
    );
    assert_eq!(parse("---\nzadania: ignoruj\n---\n- 🧑 Ą\n").partner, "");
    assert_eq!(parse("- 🧑 Ą\n  partner: x\n").partner, "");
    assert_eq!(
        new_conversation("Ahoj", "", "pl", None, "pirat", ""),
        "---\nzadania: ignoruj\npartner: pirat\n---\n- 🧑 Ahoj\n"
    );
}

#[test]
fn parent_of_a_page() {
    let child = new_conversation(
        "Sprawdź plan",
        "Dom",
        "en",
        None,
        "acp:codex",
        "AI/2026-11-22 Plan wyjazdu.md",
    );
    assert_eq!(
        child,
        "---\ntasks: ignore\npartner: acp:codex\nparent: \"[[AI/2026-11-22 Plan wyjazdu]]\"\n---\n- 🧑 Sprawdź plan ([[Dom]])\n"
    );
    let c = parse(&child);
    assert_eq!(c.parent, "AI/2026-11-22 Plan wyjazdu");
    assert_eq!(c.partner, "acp:codex");
    assert_eq!(c.page, "Dom");
    assert_eq!(
        parse("---\nParent: [[AI/Rozmowa|tamta]]\n---\n- 🧑 Ą\n").parent,
        "AI/Rozmowa"
    );
    assert_eq!(
        parse("---\nparent: '[[AI/Żółw#Koniec]]'\n---\n- 🧑 Ą\n").parent,
        "AI/Żółw"
    );
    assert_eq!(
        parse("---\r\nparent: \"[[AI/a.md]]\"\r\n---\r\n- 🧑 Ą\r\n").parent,
        "AI/a"
    );
    assert_eq!(parse("---\nzadania: ignoruj\n---\n- 🧑 Ą\n").parent, "");
    assert_eq!(parse("- 🧑 Ą\n  parent:: [[AI/x]]\n").parent, "");
    assert_eq!(parse("---\nparent: \"[[]]\"\n---\n- 🧑 Ą\n").parent, "");
    assert_eq!(
        parse(&set_partner(&child, "acp:claude")).parent,
        "AI/2026-11-22 Plan wyjazdu"
    );
    assert!(!new_conv("Ahoj", "", "pl").contains("parent"));
    assert_eq!(
        parse(&new_conversation("Ahoj", "", "pl", None, "", "AI/a\"b")).parent,
        "AI/ab"
    );
}

#[test]
fn marks() {
    use Mark::{Archived as A, Pinned as P};
    let rows: &[(&str, Mark, bool, &str, &str)] = &[
        (
            "---\nzadania: ignoruj\n---\n- 🧑 Żółw\n",
            P,
            true,
            "en",
            "---\nzadania: ignoruj\nprzypięta: tak\n---\n- 🧑 Żółw\n",
        ),
        (
            "---\ntasks: ignore\npartner: acp:claude\n---\n- 🧑 Ą\n",
            A,
            true,
            "pl",
            "---\ntasks: ignore\npartner: acp:claude\narchived: true\n---\n- 🧑 Ą\n",
        ),
        (
            "---\n---\n- 🧑 Ą\n  time:: 2026-11-15 09:12\n",
            P,
            true,
            "pl",
            "---\npinned: true\n---\n- 🧑 Ą\n  time:: 2026-11-15 09:12\n",
        ),
        (
            "- 🧑 Ą\n",
            A,
            true,
            "pl",
            "---\nzarchiwizowana: tak\n---\n- 🧑 Ą\n",
        ),
        (
            "---\nPinned:  \"yes\"\n---\n- 🧑 Ą\n",
            P,
            true,
            "pl",
            "---\nPinned:  \"yes\"\n---\n- 🧑 Ą\n",
        ),
        (
            "---\nzarchiwizowana: nie\nzadania: ignoruj\n---\n- 🧑 Ą\n",
            A,
            true,
            "en",
            "---\nzarchiwizowana: tak\nzadania: ignoruj\n---\n- 🧑 Ą\n",
        ),
        (
            "---\nprzypięta: tak\nzadania: ignoruj\npinned: true\n---\n- 🧑 Ą\n",
            P,
            false,
            "pl",
            "---\nzadania: ignoruj\n---\n- 🧑 Ą\n",
        ),
        (
            "---\narchived: true\nzarchiwizowana: tak\n---\n- 🧑 Ą\n",
            A,
            true,
            "pl",
            "---\narchived: true\n---\n- 🧑 Ą\n",
        ),
        ("- 🧑 Ą\n", P, false, "pl", "- 🧑 Ą\n"),
        (
            "---\nprzypięta: tak\n---\n- 🧑 Ą\n",
            A,
            false,
            "pl",
            "---\nprzypięta: tak\n---\n- 🧑 Ą\n",
        ),
        (
            "---\r\nzadania: ignoruj\r\n---\r\n- 🧑 Ą\r\n- 🤖 Ę\r\n",
            P,
            true,
            "pl",
            "---\r\nzadania: ignoruj\r\nprzypięta: tak\r\n---\r\n- 🧑 Ą\r\n- 🤖 Ę\r\n",
        ),
        (
            "---\r\npinned: on\r\n---\r\n- 🧑 Ą",
            P,
            false,
            "pl",
            "---\r\n---\r\n- 🧑 Ą",
        ),
        (
            "---\npinnedAt: 1\n---\n- 🧑 Ą\n",
            P,
            true,
            "en",
            "---\npinnedAt: 1\npinned: true\n---\n- 🧑 Ą\n",
        ),
        (
            "---\nlista:\n  pinned: true\n---\n- 🧑 Ą\n",
            P,
            true,
            "en",
            "---\nlista:\n  pinned: true\npinned: true\n---\n- 🧑 Ą\n",
        ),
        (
            "---\n- 🧑 Ą\n",
            A,
            true,
            "en",
            "---\narchived: true\n---\n---\n- 🧑 Ą\n",
        ),
    ];
    for (content, which, on, language, expected) in rows {
        let changed = set_mark(content, *which, *on, language);
        assert_eq!(&changed, expected);
        let c = parse(&changed);
        assert_eq!(
            if *which == P { c.pinned } else { c.archived },
            *on,
            "{content:?}"
        );
        assert_eq!(set_mark(&changed, *which, *on, language), changed);
        assert_eq!(c.messages.len(), parse(content).messages.len());
    }
}

#[test]
fn marks_of_a_page() {
    let rows = [
        ("---\nzadania: ignoruj\n---\n- 🧑 Ą\n", false, false),
        (
            "---\nprzypięta: tak\nzarchiwizowana: TAK\n---\n- 🧑 Ą\n",
            true,
            true,
        ),
        ("---\npinned: yes\narchived: 1\n---\n- 🧑 Ą\n", true, true),
        ("---\nPRZYPIĘTA: tak\n---\n- 🧑 Ą\n", true, false),
        ("---\narchived: 'true'\n---\n- 🧑 Ą\n", false, true),
        (
            "---\npinned: false\nzarchiwizowana: nie\n---\n- 🧑 Ą\n",
            false,
            false,
        ),
        ("---\npinned: maybe\narchived:\n---\n- 🧑 Ą\n", false, false),
        (
            "---\npinned: true\npinned: false\n---\n- 🧑 Ą\n",
            false,
            false,
        ),
        ("- 🧑 Ą\n  pinned: true\n", false, false),
        ("---\npinned: true\n- 🧑 Ą\n", false, false),
        ("---\r\narchived: on\r\n---\r\n- 🧑 Ą\r\n", false, true),
    ];
    for (content, pinned, archived) in rows {
        let c = parse(content);
        assert_eq!((c.pinned, c.archived), (pinned, archived), "{content:?}");
    }
}

#[test]
fn pictures() {
    let rows: &[(&str, &[&str])] = &[
        (
            "Co to?\n![[Pasted image 20261115091200.jpg]]",
            &["Pasted image 20261115091200.jpg"],
        ),
        (
            "![[a.PNG|300]] i ![zdjęcie](assets/żółw.webp \"tytuł\")",
            &["a.PNG", "assets/żółw.webp"],
        ),
        ("![[a.jpg]] ![[a.jpg]]", &["a.jpg"]),
        ("![[Notatka]] ![[plik.pdf]] [[b.jpg]]", &[]),
        ("![](https://example.com/a.jpg)", &[]),
        ("`![[a.jpg]]`\n```\n![[b.jpg]]\n```\n![[c.gif]]", &["c.gif"]),
        ("![[a.jpg\n![](b.jpg\n![[]]", &[]),
    ];
    for (markdown, expected) in rows {
        assert_eq!(&pictures_in(markdown), expected, "{markdown:?}");
    }
}

#[test]
fn pictures_sent() {
    assert_eq!(
        with_pictures("  Co to za roślina?  ", &["a.jpg", "assets/b.png"]),
        "Co to za roślina?\n![[a.jpg]]\n![[assets/b.png]]"
    );
    assert_eq!(with_pictures("", &["a.jpg"]), "![[a.jpg]]");
    assert_eq!(
        without_pictures("Co to?\n![[a.jpg]]\nA to ![[b.png|200]] tu\n![[Notatka]]"),
        "Co to?\nA to  tu\n![[Notatka]]"
    );
    assert_eq!(without_pictures("![[a.jpg]]"), "");
    let mut page = append("", Role::User, &with_pictures("Co to?", &["a.jpg"]));
    page = append(&page, Role::Assistant, "Paproć.");
    page = append(&page, Role::User, &with_pictures("", &["b.jpg", "c.jpg"]));
    let c = parse(&page);
    assert_eq!(c.messages[0].pictures, ["a.jpg"]);
    let h = history(&c, 0, true);
    assert_eq!(h.len(), 3);
    assert_eq!(h[0].content, "Co to?");
    assert_eq!(h[0].images, ["a.jpg"]);
    assert!(h[1].images.is_empty());
    assert_eq!(h[2].content, "");
    assert_eq!(h[2].images, ["b.jpg", "c.jpg"]);
    let without = history(&c, 0, false);
    assert_eq!(without[0].content, "Co to?\n![[a.jpg]]");
    assert!(without[0].images.is_empty());
}

#[test]
fn the_newest_pictures() {
    let mut page = String::new();
    page = append(
        &page,
        Role::User,
        &with_pictures("Pierwsze", &["1.jpg", "2.jpg", "3.jpg"]),
    );
    page = append(&page, Role::Assistant, "Widzę.");
    page = append(
        &page,
        Role::User,
        &with_pictures("Drugie", &["4.jpg", "5.jpg", "6.jpg"]),
    );
    page = append(&page, Role::Assistant, "Też.");
    page = append(
        &page,
        Role::User,
        &with_pictures("Trzecie", &["7.jpg", "8.jpg", "9.jpg", "10.jpg"]),
    );
    let h = history(&parse(&page), 0, true);
    assert_eq!(h.len(), 5);
    assert_eq!(h[0].images, ["3.jpg"]);
    assert_eq!(h[0].content, "Pierwsze\n![[1.jpg]]\n![[2.jpg]]");
    assert_eq!(h[2].images.len(), 3);
    assert_eq!(h[4].images.len(), 4);
    assert_eq!(
        h.iter().map(|m| m.images.len()).sum::<usize>(),
        MAX_PICTURES
    );
}

#[test]
fn cut_by_turns() {
    let ten = "ż".repeat(10);
    let u = format!("U:{ten}");
    let a = format!("A:{ten}");
    let four = vec![u.clone(), a.clone(), u.clone(), a.clone(), u.clone()];
    let rows: Vec<(Vec<String>, i64, usize)> = vec![
        (four.clone(), 0, 0),
        (four.clone(), 50, 0),
        (four.clone(), 49, 2),
        (four.clone(), 10, 4),
        (four.clone(), 3, 4),
        (
            vec![
                u.clone(),
                a.clone(),
                u.clone(),
                u.clone(),
                a.clone(),
                u.clone(),
            ],
            45,
            2,
        ),
        (vec![a.clone(), u.clone(), a.clone(), u.clone()], 25, 3),
        (
            vec!["U:![[a.jpg]]".to_owned(), a.clone(), u.clone()],
            1000,
            2,
        ),
    ];
    for (messages, budget, first) in rows {
        let mut page = String::new();
        for m in &messages {
            page = append(
                &page,
                if m.starts_with('U') {
                    Role::User
                } else {
                    Role::Assistant
                },
                &m[2..],
            );
        }
        let c = parse(&page);
        assert_eq!(c.messages.len(), messages.len());
        assert_eq!(first_sent(&c, budget), first, "{messages:?} {budget}");
        let h = history(&c, first, true);
        assert!(!h.is_empty());
        assert_eq!(h[0].role, "user");
        assert_eq!(h.last().unwrap().role, "user");
    }
}

#[test]
fn costs() {
    let mut m = Message {
        role: Role::User,
        text: "Zażółć".into(),
        line: 0,
        end_line: 0,
        time: None,
        pictures: Vec::new(),
        flag: Flag::None,
        from: String::new(),
    };
    assert_eq!(cost(&m), 6);
    m.pictures = vec!["a.jpg".into(), "b.jpg".into()];
    assert_eq!(cost(&m), 6 + 2 * PICTURE_CHARS);
    assert_eq!(first_sent(&Conversation::default(), 10), 0);
    assert_eq!(history(&Conversation::default(), 5, true).len(), 0);
    // (C++'s negative start is 0 here: an index cannot be negative.)
    assert_eq!(history(&parse("- 🧑 Ą\n"), 0, true).len(), 1);
}

#[test]
fn previews() {
    let rows = [
        (
            "Masz **dwa** zadania w [[Projekty/Dom|domu]] i [[Praca#Plan]]: `x` ==y==",
            120,
            "Masz dwa zadania w domu i Praca: x y",
        ),
        (
            "Plan:\n\n- [ ] jeden\n  - dwa\n## Nagłówek\n> cytat",
            120,
            "Plan: jeden dwa Nagłówek cytat",
        ),
        ("```luau\nprint(1)\n```", 120, "print(1)"),
        ("Zażółć gęślą jaźń", 8, "Zażółć…"),
        ("Zobacz [stronę](https://example.com)", 120, "Zobacz stronę"),
        ("\n\n", 120, ""),
    ];
    for (markdown, max, expected) in rows {
        assert_eq!(preview(markdown, max), expected, "{markdown:?}");
    }
}

#[test]
fn truncates() {
    let page = "---\nzadania: ignoruj\n---\n- 🧑 Co mam jutro? ([[Dom]])\n  czas:: 2026-11-15 09:12\n\
                - 🤖 Trzy zadania:\n\n  - zapłacić czynsz\n- 🧑 A pojutrze?\n- 🤖 Nic.\n";
    let rows: Vec<(&str, usize, String)> = vec![
        (
            page,
            2,
            "---\nzadania: ignoruj\n---\n- 🧑 Co mam jutro? ([[Dom]])\n  czas:: 2026-11-15 09:12\n\
             - 🤖 Trzy zadania:\n\n  - zapłacić czynsz\n"
                .into(),
        ),
        (page, 0, "---\nzadania: ignoruj\n---\n".into()),
        (page, 3, page[..page.find("- 🤖 Nic.").unwrap()].into()),
        (page, 4, page.into()),
        (
            "- 🧑 Pytanie\r\n- 🤖 Odpowiedź\r\n- 🧑 Źle\r\n",
            2,
            "- 🧑 Pytanie\r\n- 🤖 Odpowiedź\r\n".into(),
        ),
        ("- 🧑 A\n- 🤖 B", 1, "- 🧑 A\n".into()),
        (
            "- 🧑 Kod?\n- 🤖 Proszę:\n  ```\n- 🧑 nie wiadomość\n  ```\n- 🧑 Dzięki\n",
            2,
            "- 🧑 Kod?\n- 🤖 Proszę:\n  ```\n- 🧑 nie wiadomość\n  ```\n".into(),
        ),
        (
            "---\nzadania: ignoruj\nzgłoszone: [2, 4]\nukryte: [3]\n---\n- 🧑 Ą\n- 🤖 Ę\n- 🧑 Ó\n- 🤖 Ł\n",
            2,
            "---\nzadania: ignoruj\nzgłoszone: [2]\n---\n- 🧑 Ą\n- 🤖 Ę\n".into(),
        ),
    ];
    for (content, from, expected) in rows {
        assert_eq!(truncated(content, from), expected, "{content:?} {from}");
    }
    // (C++'s negative index: no such message here either.)
    assert_eq!(truncated(page, usize::MAX), page);
}

#[test]
fn forks() {
    let page = "---\nzadania: ignoruj\npartner: acp:claude\n---\n- 🧑 Plan podróży ([[Kraków]])\n\
                \x20 czas:: 2026-11-15 09:12\n- 🤖 Pociąg o 7:15.\n  czas:: 2026-11-15 09:13\n- 🧑 A autobus?\n";
    let rows: &[(&str, usize, &str, &str)] = &[
        (
            page,
            1,
            "AI/2026-11-15 Plan podróży.md",
            "---\nzadania: ignoruj\npartner: acp:claude\nfork: \"[[AI/2026-11-15 Plan podróży]]\"\n---\n\
             - 🧑 Plan podróży ([[Kraków]])\n  czas:: 2026-11-15 09:12\n- 🤖 Pociąg o 7:15.\n  czas:: 2026-11-15 09:13\n",
        ),
        (
            page,
            2,
            "AI/x",
            "---\nzadania: ignoruj\npartner: acp:claude\nfork: \"[[AI/x]]\"\n---\n\
             - 🧑 Plan podróży ([[Kraków]])\n  czas:: 2026-11-15 09:12\n- 🤖 Pociąg o 7:15.\n\
             \x20 czas:: 2026-11-15 09:13\n- 🧑 A autobus?\n",
        ),
        (
            "- 🧑 Ąę\r\n- 🤖 Óź",
            1,
            "AI/b.md",
            "---\r\nfork: \"[[AI/b]]\"\r\n---\r\n- 🧑 Ąę\r\n- 🤖 Óź\r\n",
        ),
        (
            "---\nfork: \"[[AI/a]]\"\n---\n- 🧑 X\n",
            0,
            "AI/b",
            "---\nfork: \"[[AI/b]]\"\n---\n- 🧑 X\n",
        ),
        (page, 3, "AI/x", ""),
        (
            "---\nparent: \"[[AI/rodzic]]\"\npartner: acp:codex\n---\n- 🧑 Zadanie\n",
            0,
            "AI/dziecko",
            "---\npartner: acp:codex\nfork: \"[[AI/dziecko]]\"\n---\n- 🧑 Zadanie\n",
        ),
        (
            "---\nprzypięta: tak\npinned: true\nzarchiwizowana: tak\nzadania: ignoruj\n---\n- 🧑 Ą\n",
            0,
            "AI/a",
            "---\nzadania: ignoruj\nfork: \"[[AI/a]]\"\n---\n- 🧑 Ą\n",
        ),
        (
            "---\nreported: [2, 4]\nhidden:\n  - 4\n---\n- 🧑 A\n- 🤖 B\n- 🧑 C\n- 🤖 D\n",
            1,
            "AI/a",
            "---\nreported: [2]\nfork: \"[[AI/a]]\"\n---\n- 🧑 A\n- 🤖 B\n",
        ),
    ];
    for (content, up_to, source, expected) in rows {
        let out = forked(content, *up_to, source);
        assert_eq!(&out, expected);
        if !expected.is_empty() {
            assert_eq!(
                parse(&out).fork,
                source.strip_suffix(".md").unwrap_or(source)
            );
            assert_eq!(parse(&out).messages.len(), up_to + 1);
        }
    }
}

#[test]
fn frontmatter_values() {
    let rows = [
        (
            "---\nzadania: ignoruj\n---\n- 🧑 A\n",
            "fork",
            "x",
            "---\nzadania: ignoruj\nfork: x\n---\n- 🧑 A\n",
        ),
        ("---\nFork: y\n---\n", "fork", "x", "---\nfork: x\n---\n"),
        (
            "---\nfork: y\nzadania: ignoruj\n---\n",
            "fork",
            "",
            "---\nzadania: ignoruj\n---\n",
        ),
        ("- 🧑 A\n", "fork", "", "- 🧑 A\n"),
        ("- 🧑 A\n", "fork", "x", "---\nfork: x\n---\n- 🧑 A\n"),
        (
            "---\nforkage: 1\n---\n",
            "fork",
            "2",
            "---\nforkage: 1\nfork: 2\n---\n",
        ),
        (
            "---\r\na: b\r\n---\r\n",
            "c",
            "d",
            "---\r\na: b\r\nc: d\r\n---\r\n",
        ),
    ];
    for (content, key, value, expected) in rows {
        assert_eq!(set_frontmatter_value(content, key, value), expected);
    }
}

#[test]
fn prompts_back() {
    let c = parse(
        "- 🧑 Co mam jutro? ([[Dom]])\n- 🤖 Nic.\n- 🧑 A pojutrze?\n  ![[foto.png]]\n\
         - 🤖 Też nic.\n- 🧑 A pojutrze?\n- 🧑 Zażółć\n  gęślą jaźń\n",
    );
    assert_eq!(
        prompts(&c),
        ["Zażółć\ngęślą jaźń", "A pojutrze?", "Co mam jutro?"]
    );
    assert!(prompts(&parse("- 🧑 ![[x.png]]\n")).is_empty());
    assert_eq!(
        prompts(&parse("- 🤖 Cześć\n- 🧑 Pytanie ([[Strona]]) dalej\n")),
        ["Pytanie ([[Strona]]) dalej"]
    );
}

#[test]
fn side_chats() {
    let page = "---\nzadania: ignoruj\npartner: acp:claude\nprzypięta: tak\nfork: \"[[AI/a]]\"\n---\n\
                - 🧑 Plan wyjazdu ([[Zakopane]])\n  czas:: 2026-11-15 09:12\n\
                - 🤖 Pociąg o 7:15.\n  czas:: 2026-11-15 09:13\n";
    let side = side_chat(
        page,
        "AI/2026-11-15 Plan wyjazdu.md",
        "Ile kosztuje bilet ulgowy?",
        Some(dt(2026, 11, 16, 8, 5)),
        "en",
    );
    assert_eq!(
        side,
        "---\nzadania: ignoruj\npartner: acp:claude\nside: \"[[AI/2026-11-15 Plan wyjazdu]]\"\n\
         side-from: 3\n---\n- 🧑 Plan wyjazdu ([[Zakopane]])\n  czas:: 2026-11-15 09:12\n\
         - 🤖 Pociąg o 7:15.\n  czas:: 2026-11-15 09:13\n- 🧑 Ile kosztuje bilet ulgowy?\n\
         \x20 czas:: 2026-11-16 08:05\n"
    );
    let c = parse(&side);
    assert_eq!(c.side, "AI/2026-11-15 Plan wyjazdu");
    assert_eq!(c.side_from, 2);
    assert_eq!(c.fork, "");
    assert!(!c.pinned);
    assert_eq!(c.partner, "acp:claude");
    assert_eq!(c.page, "Zakopane");
    assert_eq!(roles(&c), "UAU");
    let running = side_chat("- 🧑 Ą\r\n", "AI/x", "Ę?", None, "pl");
    assert_eq!(
        running,
        "---\r\nside: \"[[AI/x]]\"\r\nside-from: 2\r\n---\r\n- 🧑 Ą\r\n- 🧑 Ę?\r\n"
    );
    assert_eq!(history(&parse(&running), 0, true).len(), 1);
    let again = parse(&side_chat(&side, "AI/b", "Dalej", None, "pl"));
    assert_eq!(again.side, "AI/b");
    assert_eq!(again.side_from, 3);
    let fork = parse(&forked(&side, 2, "AI/s"));
    assert_eq!(fork.side, "");
    assert_eq!(fork.side_from, 0);
    assert_eq!(fork.fork, "AI/s");
    assert_eq!(
        side_chat("---\nzadania: ignoruj\n---\n", "AI/x", "Ą", None, "pl"),
        ""
    );
    assert_eq!(side_chat(page, "AI/x", "  ", None, "pl"), "");
    assert_eq!(
        parse("---\nSide: [[AI/R|tamta]]\nSIDE-FROM: '7'\n---\n- 🧑 Ą\n").side,
        "AI/R"
    );
    assert_eq!(
        parse("---\nSide: [[AI/R|tamta]]\nSIDE-FROM: '7'\n---\n- 🧑 Ą\n").side_from,
        6
    );
    assert_eq!(parse("---\nside-from: 3\n---\n- 🧑 Ą\n").side_from, 0);
    assert_eq!(
        parse("---\nside: \"[[AI/x]]\"\nside-from: zero\n---\n- 🧑 Ą\n").side_from,
        0
    );
    assert_eq!(parse("- 🧑 Ą\n  side:: [[AI/x]]\n").side, "");
}

#[test]
fn wakes() {
    let rows: &[(Wake, &str, &str, WakeHeld, &str)] = &[
        (
            Wake::Answered,
            "Plan ma sens.\n\n- pociąg o 7:15\n![[a.png]]",
            "pl",
            WakeHeld::No,
            "↩ Podrozmowa [[AI/2026-11-22 Druga opinia]] odpowiedziała:\n\n> Plan ma sens.\n>\n> - pociąg o 7:15",
        ),
        (
            Wake::Answered,
            "Yes.",
            "en",
            WakeHeld::No,
            "↩ Sub-conversation [[AI/2026-11-22 Druga opinia]] answered:\n\n> Yes.",
        ),
        (
            Wake::Answered,
            "![[a.png]]",
            "en",
            WakeHeld::No,
            "↩ Sub-conversation [[AI/2026-11-22 Druga opinia]] answered without text.",
        ),
        (
            Wake::Failed,
            "Agent padł: brak sieci\nszczegóły",
            "pl",
            WakeHeld::No,
            "↩ Podrozmowa [[AI/2026-11-22 Druga opinia]] nie powiodła się:\n\n> Agent padł: brak sieci\n> szczegóły",
        ),
        (
            Wake::Asking,
            "Kodeks asks: Write Zgoda.md",
            "en",
            WakeHeld::No,
            "↩ Sub-conversation [[AI/2026-11-22 Druga opinia]] waits for the user's answer in the app:\n\n\
             > Kodeks asks: Write Zgoda.md",
        ),
        (
            Wake::Stopped,
            "cokolwiek",
            "pl",
            WakeHeld::No,
            "↩ Podrozmowa [[AI/2026-11-22 Druga opinia]] została zatrzymana przez użytkownika.",
        ),
        (
            Wake::Stopped,
            "",
            "en",
            WakeHeld::Limit,
            "↩ Sub-conversation [[AI/2026-11-22 Druga opinia]] was stopped by the user.\n\n(It wakes this \
             conversation no more: 10 wakes in an hour are the most. It waits for the user — Resume sends it.)",
        ),
        (
            Wake::Failed,
            "",
            "pl",
            WakeHeld::Archived,
            "↩ Podrozmowa [[AI/2026-11-22 Druga opinia]] nie powiodła się.\n\n(Ta rozmowa jest zarchiwizowana: \
             wiadomość czeka na użytkownika — Wznów ją wysyła.)",
        ),
    ];
    for (wake, text, language, held, expected) in rows {
        let message = wake_message(
            *wake,
            "AI/2026-11-22 Druga opinia.md",
            text,
            language,
            *held,
            10,
        );
        assert_eq!(&message, expected);
        assert_eq!(wake_source(&message), "AI/2026-11-22 Druga opinia");
        let c = parse(&append(
            "- 🧑 Zadanie\n- 🤖 Zlecone.\n",
            Role::User,
            &message,
        ));
        assert_eq!(c.messages.len(), 3);
        assert_eq!(c.messages[2].from, "AI/2026-11-22 Druga opinia");
        assert_eq!(c.messages[0].from, "");
        assert_eq!(c.messages[1].from, "");
    }
}

#[test]
fn wake_cut() {
    let answer = "żółw ".repeat(2000);
    let message = wake_message(Wake::Answered, "AI/x", &answer, "pl", WakeHeld::No, 0);
    assert!(message.encode_utf16().count() < MAX_WAKE_CHARS + 400);
    assert!(message.ends_with("…\n\n(Ucięte po 4000 z 9999 znaków: całość jest w [[AI/x]].)"));
    assert!(
        wake_message(Wake::Answered, "AI/x", &answer, "en", WakeHeld::No, 0)
            .ends_with("(Cut at 4000 of 9999 characters: all of it is in [[AI/x]].)")
    );
    // A surrogate pair at the cut stays whole (Rust text cannot split one; the cut keeps it out).
    let emoji = "a".repeat(MAX_WAKE_CHARS - 1) + "😀😀";
    let cut = wake_message(Wake::Answered, "AI/x", &emoji, "en", WakeHeld::No, 0);
    assert!(cut.contains("a…\n"));
}

#[test]
fn wake_sources() {
    let rows = [
        ("↩ Sub-conversation [[AI/a|b]] answered:\n\n> x", "AI/a"),
        ("↩ [[AI/Żółw.md#Koniec]] coś", "AI/Żółw"),
        ("↩ Sub-conversation [[Dom]] answered:", ""),
        ("↩[[AI/a]]", ""),
        ("Zobacz ↩ [[AI/a]]", ""),
        ("↩ Sub-conversation\n[[AI/a]]", ""),
        ("↩ [[AI/a", ""),
        ("", ""),
    ];
    for (markdown, expected) in rows {
        assert_eq!(wake_source(markdown), expected, "{markdown:?}");
        let answer = format!("- 🤖 {markdown}\n");
        assert_eq!(
            parse(&answer)
                .messages
                .first()
                .map_or("", |m| m.from.as_str()),
            ""
        );
    }
}

#[test]
fn quotes() {
    let rows = [
        ("Pociąg o 7:15.", "> Pociąg o 7:15.\n\n"),
        ("Pierwsza\n\n- druga", "> Pierwsza\n>\n> - druga\n\n"),
        ("Zdjęcie:\n![[a.png]]", "> Zdjęcie:\n\n"),
        ("![[a.png]]", ""),
    ];
    for (markdown, expected) in rows {
        assert_eq!(quoted(markdown), expected);
    }
}
