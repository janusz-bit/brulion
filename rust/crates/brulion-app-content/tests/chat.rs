//! The AI chat's models (`tst_content_chat.cpp`): the growing answer's live tail (split and held
//! back), the conversations' list (sections, search by words, the excerpt of a far match) and the
//! messages of a conversation. What needs the app's turns (a model's server, a change asked in a
//! conversation, notifications, side chats' wake-ups) is not here: the host answers for it.

mod common;

use brulion_app_content::chat::{
    ChatListModel, ChatMessageModel, match_excerpt, shown_tail, split_live_tail,
};
use brulion_app_content::events::ListView;
use brulion_app_content::fake_host::epoch_ms;
use common::*;
use jiff::civil::date;

#[test]
fn split_title_of_a_conversation() {
    assert_eq!(
        brulion_chat::split_title("2026-11-15 Co mam jutro"),
        ("2026-11-15".to_string(), "Co mam jutro".to_string())
    );
    assert_eq!(
        brulion_chat::split_title("Bez daty"),
        (String::new(), "Bez daty".to_string())
    );
}

#[test]
fn live_tail_split() {
    // found, lang, code, before, after, closed
    let rows = [
        (
            "no fence",
            "Zwykły tekst `kod`",
            ["0", "", "", "Zwykły tekst `kod`", "", "0"],
        ),
        ("just opened", "```py", ["1", "py", "", "", "", "0"]),
        (
            "open",
            "```py\ndef żółw():\n    return 1",
            ["1", "py", "def żółw():\n    return 1", "", "", "0"],
        ),
        (
            "open, a line ended",
            "```py\nx = 1\n",
            ["1", "py", "x = 1", "", "", "0"],
        ),
        (
            "open, a blank line",
            "```py\nx = 1\n\n",
            ["1", "py", "x = 1\n", "", "", "0"],
        ),
        (
            "text before",
            "Uruchom:\n```console\n$ python3 -m unittest",
            ["1", "console", "$ python3 -m unittest", "Uruchom:", "", "0"],
        ),
        (
            "closed, text after",
            "~~~~diff title\n-a\n+b\n~~~~\nGotowe.",
            ["1", "diff", "-a\n+b", "", "Gotowe.", "1"],
        ),
        (
            "shorter fence does not close",
            "````ts\n```\nx",
            ["1", "ts", "```\nx", "", "", "0"],
        ),
        (
            "other kind does not close",
            "```\n~~~\nx",
            ["1", "", "~~~\nx", "", "", "0"],
        ),
        (
            "indented",
            "  ```sh\n  ls\n    cd x\n ok",
            ["1", "sh", "ls\n  cd x\nok", "", "", "0"],
        ),
        (
            "four spaces: no fence",
            "    ```py\nx",
            ["0", "", "", "    ```py\nx", "", "0"],
        ),
        (
            "inline code, no fence",
            "```a``` dalej",
            ["0", "", "", "```a``` dalej", "", "0"],
        ),
    ];
    for (row, tail, parts) in rows {
        let t = split_live_tail(tail);
        let got = [
            if t.found { "1" } else { "0" }.to_string(),
            t.lang.clone(),
            t.code.clone(),
            t.before.clone(),
            t.after.clone(),
            if t.closed { "1" } else { "0" }.to_string(),
        ];
        assert_eq!(got.to_vec(), parts.to_vec(), "{row}");
        if t.found {
            assert!(
                tail.contains(&t.source)
                    && (t.source.trim().starts_with("```") || t.source.trim().starts_with("~~~")),
                "{row}: {}",
                t.source
            );
        }
    }
}

/// The prefixes of `text` at character boundaries.
fn prefixes(text: &str) -> impl Iterator<Item = &str> {
    (0..=text.len())
        .filter(move |n| text.is_char_boundary(*n))
        .map(move |n| &text[..n])
}

#[test]
fn live_tail_grows() {
    // Every prefix of an answer's code block: each step's code starts with the step before's.
    let answer = "Plik:\n```python\nimport units\n\nprint(units.TBSP)  # łyżka\n```\n";
    let mut last = String::new();
    for prefix in prefixes(answer).skip(1) {
        let t = split_live_tail(prefix);
        if !t.found || t.lang != "python" {
            continue;
        }
        assert!(t.code.starts_with(&last), "{last} → {}", t.code);
        last = t.code;
    }
    assert_eq!(last, "import units\n\nprint(units.TBSP)  # łyżka");
}

// The block being written holds back an unfinished last line that would draw an empty shape ("a
// dangling empty bullet appears while streaming").
#[test]
fn live_tail_holds_back() {
    let list = "- tbsp: 14,79 ml\n- łyżeczka: 4,93 ml";
    let with = |tail: &str| format!("{list}{tail}");
    let rows = [
        ("bare bullet", with("\n- "), list.to_string()),
        ("bare bullet, no space yet", with("\n-"), list.to_string()),
        ("bullet's first letter", with("\n- ż"), with("\n- ż")),
        (
            "star bullet",
            "Lista:\n* ".to_string(),
            "Lista:".to_string(),
        ),
        ("plus bullet", "+".to_string(), "".to_string()),
        ("nested bullet", with("\n  - "), list.to_string()),
        (
            "bare number",
            "1. Jeden\n2.".to_string(),
            "1. Jeden".to_string(),
        ),
        (
            "bare number, paren",
            "1) Jeden\n2) ".to_string(),
            "1) Jeden".to_string(),
        ),
        (
            "number's text",
            "1. Jeden\n2. D".to_string(),
            "1. Jeden\n2. D".to_string(),
        ),
        (
            "a number, no list",
            "Wynik:\n12".to_string(),
            "Wynik:\n12".to_string(),
        ),
        (
            "negative number",
            "Wynik:\n-3".to_string(),
            "Wynik:\n-3".to_string(),
        ),
        (
            "task box begun",
            "- [x] Mąka\n- [".to_string(),
            "- [x] Mąka".to_string(),
        ),
        (
            "task box",
            "- [x] Mąka\n- [ ] ".to_string(),
            "- [x] Mąka".to_string(),
        ),
        ("task's text", "- [ ] C".to_string(), "- [ ] C".to_string()),
        (
            "link, not a box",
            "- [Groceries](g.md)".to_string(),
            "- [Groceries](g.md)".to_string(),
        ),
        (
            "bare quote",
            "> Cytat\n>".to_string(),
            "> Cytat".to_string(),
        ),
        ("quoted bullet", "> - ".to_string(), "".to_string()),
        ("lone hash", "Wstęp.\n\n#".to_string(), "Wstęp.".to_string()),
        ("heading's hashes", "## ".to_string(), "".to_string()),
        ("heading's text", "## Ł".to_string(), "## Ł".to_string()),
        ("a tag", "#zakupy".to_string(), "#zakupy".to_string()),
        ("seven hashes", "#######".to_string(), "#######".to_string()),
        (
            "fence's first backticks",
            "Kod:\n``".to_string(),
            "Kod:".to_string(),
        ),
        (
            "fence opened, no code",
            "Kod:\n```py".to_string(),
            "Kod:".to_string(),
        ),
        (
            "fence opened, its newline",
            "Kod:\n```py\n".to_string(),
            "Kod:".to_string(),
        ),
        (
            "fence's first code",
            "Kod:\n```py\nx".to_string(),
            "Kod:\n```py\nx".to_string(),
        ),
        (
            "a bullet in code",
            "```md\n- ".to_string(),
            "```md\n- ".to_string(),
        ),
        (
            "after a closed fence",
            "```\nx\n```\n- ".to_string(),
            "```\nx\n```".to_string(),
        ),
        ("inline code", "Użyj `".to_string(), "Użyj `".to_string()),
        (
            "table's header alone",
            "Jednostki:\n| Nazwa | ml |".to_string(),
            "Jednostki:".to_string(),
        ),
        (
            "table's header ended",
            "Jednostki:\n| Nazwa | ml |\n".to_string(),
            "Jednostki:".to_string(),
        ),
        (
            "delimiter being written",
            "Jednostki:\n| Nazwa | ml |\n|---|--".to_string(),
            "Jednostki:".to_string(),
        ),
        (
            "delimiter ended: header alone",
            "Jednostki:\n| Nazwa | ml |\n|---|--:|\n".to_string(),
            "Jednostki:".to_string(),
        ),
        (
            "first row open",
            "| Nazwa | ml |\n|---|--:|\n| łyżka | 14".to_string(),
            "".to_string(),
        ),
        (
            "first row ended",
            "| Nazwa | ml |\n|---|--:|\n| łyżka | 14,79 |\n".to_string(),
            "| Nazwa | ml |\n|---|--:|\n| łyżka | 14,79 |\n".to_string(),
        ),
        (
            "second row open",
            "| Nazwa | ml |\n|---|--:|\n| łyżka | 14,79 |\n| szklanka | 2".to_string(),
            "| Nazwa | ml |\n|---|--:|\n| łyżka | 14,79 |".to_string(),
        ),
        (
            "no delimiter: paragraph of pipes",
            "| a |\n| b |\n".to_string(),
            "".to_string(),
        ),
        (
            "plain text",
            "Dodałem łyżki".to_string(),
            "Dodałem łyżki".to_string(),
        ),
        ("empty", "".to_string(), "".to_string()),
        ("CR LF", "- a\r\n- ".to_string(), "- a".to_string()),
    ];
    for (row, tail, shown) in rows {
        assert_eq!(shown_tail(&tail), shown, "{row}");
    }
}

#[test]
fn live_tail_holds_back_every_prefix() {
    // Every prefix of an answer: what is shown is a prefix of it, never ends in an empty shape,
    // and the whole answer is shown once written.
    let answer = "## Łyżki dodane\n\n- tbsp: **14,79 ml**\n- [ ] testy\n1. Jeden\n> cytat\n\n\
                  | Nazwa | ml |\n|---|--:|\n| łyżka | 14,79 |\n\n```py\nprint(1)\n```\nGotowe.";
    let empty = regex::Regex::new(
        r"(^|\n)[ \t]*((([-*+>]|\d+[.)])[ \t]*)+(\[[ xX]?\]?)?|#{1,6}[ \t]*|`{1,2})$",
    )
    .unwrap();
    for prefix in prefixes(answer) {
        let shown = shown_tail(prefix);
        assert!(prefix.starts_with(&shown), "{prefix}");
        // (Inside a block of code its lines are code: "- " or "`" there is what is written.)
        let code = split_live_tail(&shown);
        if !code.found || code.closed {
            assert!(!empty.is_match(&shown), "{prefix} → {shown}");
        }
    }
    assert_eq!(shown_tail(answer), answer);
}

#[test]
fn a_match_far_into_a_line() {
    let terms = strings(&["zolw"]);
    let line = "**Na początku** była długa opowieść o lesie, rzece i górach, a potem [[Zwierzęta|o \
                zwierzętach]]: na końcu przyszedł żółw.";
    let excerpt = match_excerpt(line, &terms);
    assert!(
        excerpt.starts_with('…') && excerpt.ends_with("przyszedł żółw."),
        "{excerpt}"
    );
    assert!(
        !excerpt.contains("**") && !excerpt.contains("[["),
        "{excerpt}"
    );
    assert!(excerpt.chars().count() < 60);
    // Near the start: all of it.
    assert_eq!(match_excerpt("- Żółw je sałatę", &terms), "Żółw je sałatę");
}

fn at(day: u32) -> i64 {
    epoch_ms(date(2026, 11, day as i8).at(9, 0, 0, 0))
}

fn conversations_for_search() -> Vec<(&'static str, &'static str, i64)> {
    vec![
        (
            "AI/2026-11-10 Przepis na żurek.md",
            "---\nzadania: ignoruj\n---\n- 🧑 Jak ugotować żurek?\n- 🤖 Potrzebujesz zakwasu i białej kiełbasy.\n\n  - zakwas\n  - kiełbasa\n",
            at(10),
        ),
        (
            "AI/2026-11-11 Wakacje w górach.md",
            "---\nzadania: ignoruj\n---\n- 🧑 Gdzie pojechać w góry?\n- 🤖 Zakopane albo Szczyrk — w Zakopanem jest więcej szlaków.\n",
            at(11),
        ),
        (
            "AI/2026-11-12 Stare.md",
            "---\nzadania: ignoruj\nzarchiwizowana: tak\n---\n- 🧑 Co z kiełbasą?\n- 🤖 Zjedz ją.\n",
            at(12),
        ),
    ]
}

fn chat_host(
    files: &[(&str, &str, i64)],
) -> std::rc::Rc<brulion_app_content::fake_host::FakeContentHost> {
    let host = open(&[]);
    for (path, content, mtime) in files {
        host.put_at(path, content, *mtime);
    }
    host
}

/// The characters of `text` at `positions` (byte offsets), concatenated.
fn chars_at(text: &str, positions: &[usize]) -> String {
    positions
        .iter()
        .map(|p| text[*p..].chars().next().expect("a character"))
        .collect()
}

#[test]
fn searching_the_conversations() {
    // query, titles, matchText, marked characters, matchLine
    let rows = [
        (
            "nothing",
            "",
            vec!["Wakacje w górach", "Przepis na żurek"],
            "",
            "",
            -1_i64,
        ),
        (
            "a name, without diacritics",
            "zurek",
            vec!["Przepis na żurek"],
            "",
            "żurek",
            -1,
        ),
        (
            "a message",
            "KIEŁBASY",
            vec!["Przepis na żurek"],
            "Potrzebujesz zakwasu i białej kiełbasy.",
            "kiełbasy",
            4,
        ),
        (
            "archived ones too",
            "kiełbas",
            vec!["Przepis na żurek", "Stare"],
            "Potrzebujesz zakwasu i białej kiełbasy.",
            "kiełbas",
            4,
        ),
        (
            "all the words, one message",
            "szlakow zakopane",
            vec!["Wakacje w górach"],
            "Zakopane albo Szczyrk — w Zakopanem jest więcej szlaków.",
            "ZakopaneZakopaneszlaków",
            4,
        ),
        (
            "words of two messages",
            "zakwas pojechać",
            vec![],
            "",
            "",
            -1,
        ),
        (
            "not the name: a message",
            "góry",
            vec!["Wakacje w górach"],
            "Gdzie pojechać w góry?",
            "góry",
            3,
        ),
        (
            "its user's",
            "ugotować",
            vec!["Przepis na żurek"],
            "Jak ugotować żurek?",
            "ugotować",
            3,
        ),
        ("no such words", "nic takiego", vec![], "", "", -1),
    ];
    for (row, query, titles, match_text, marks, match_line) in rows {
        let host = chat_host(&conversations_for_search());
        let (mut list, mut mirror) = start(ChatListModel::new(), &host);
        refresh(&mut list, &mut mirror);
        let queried = signals(&list, "queryChanged");
        list.set_query(query);
        mirror.assert_current(&list);
        assert_eq!(
            signals(&list, "queryChanged") - queried,
            usize::from(!query.is_empty()),
            "{row}"
        );
        let got = col(&list, "title");
        assert_eq!(
            got,
            titles.iter().map(|t| t.to_string()).collect::<Vec<_>>(),
            "{row}"
        );
        if titles.is_empty() {
            continue;
        }
        assert_eq!(val(&list, 0, "matchText"), match_text, "{row}");
        assert_eq!(val(&list, 0, "matchLine"), match_line.to_string(), "{row}");
        assert_eq!(
            list.match_line_at(0),
            usize::try_from(match_line).ok(),
            "{row}"
        );
        // The marked characters: of the match's line, else of the title.
        let chat = list.chat(0).unwrap();
        let (text, positions) = if match_text.is_empty() {
            (chat.title.clone(), chat.title_matches.clone())
        } else {
            (chat.match_text.clone(), chat.match_matches.clone())
        };
        assert_eq!(chars_at(&text, &positions), marks, "{row}");
    }
}

#[test]
fn pinned_and_archived() {
    let host = chat_host(&[
        (
            "AI/2026-11-12 Łąka.md",
            "---\nzadania: ignoruj\n---\n- 🧑 Łąka\n- 🤖 Kwitnie.\n",
            at(12),
        ),
        (
            "AI/2026-11-13 Żółw.md",
            "---\nprzypięta: tak\n---\n- 🧑 Żółw\n- 🤖 Wolno.\n",
            at(13),
        ),
        (
            "AI/2026-11-14 Źródło.md",
            "- 🧑 Źródło?\n- 🤖 W górach.\n",
            at(14),
        ),
        (
            "AI/2026-11-10 Gęś.md",
            "---\nprzypięta: tak\nzarchiwizowana: tak\n---\n- 🧑 Gęś\n- 🤖 Gę.\n",
            at(13),
        ),
        (
            "AI/2026-11-11 Ćma.md",
            "---\ntasks: ignore\narchived: true\n---\n- 🧑 Ćma?\n- 🤖 Nocny motyl.\n",
            at(11),
        ),
    ]);
    let (mut list, mut mirror) = start(ChatListModel::new(), &host);
    refresh(&mut list, &mut mirror);
    // The pinned on top, the others newest first; the archived folded (counted).
    let listed = |l: &ChatListModel| -> Vec<String> {
        (0..l.row_count())
            .map(|i| format!("[{}] {}", val(l, i, "section"), val(l, i, "title")))
            .collect()
    };
    assert_eq!(
        listed(&list),
        strings(&["[pinned] Żółw", "[recent] Źródło", "[recent] Łąka"])
    );
    assert_eq!(list.archived_count(), 2);
    assert_eq!(list.pinned_count(), 1);
    assert_eq!(val(&list, 0, "pinned"), "true");
    assert_eq!(val(&list, 0, "archived"), "false");
    // Unfolded: at the bottom (archived wins over pinned).
    let shown = signals(&list, "showArchivedChanged");
    list.set_show_archived(true);
    mirror.assert_current(&list);
    assert_eq!(signals(&list, "showArchivedChanged"), shown + 1);
    assert_eq!(
        listed(&list),
        strings(&[
            "[pinned] Żółw",
            "[recent] Źródło",
            "[recent] Łąka",
            "[archived] Gęś",
            "[archived] Ćma",
        ])
    );
    assert_eq!(val(&list, 3, "pinned"), "true");
    assert_eq!(val(&list, 3, "archived"), "true");
    list.set_show_archived(false);
    // The page archived (its frontmatter written): out of the list.
    let spring = "AI/2026-11-14 Źródło.md";
    host.put_at(
        spring,
        "---\nzarchiwizowana: tak\n---\n- 🧑 Źródło?\n- 🤖 W górach.\n",
        at(14),
    );
    refresh(&mut list, &mut mirror);
    assert_eq!(list.row_of(spring), None);
    assert_eq!(list.archived_count(), 3);
    host.put_at(spring, "- 🧑 Źródło?\n- 🤖 W górach.\n", at(14));
    refresh(&mut list, &mut mirror);
    assert!(list.row_of(spring).is_some());
    assert_eq!(list.path_at(0), "AI/2026-11-13 Żółw.md");
    assert_eq!(list.paths().len(), list.row_count());
}

// What needs the user (a question, a failure, an unread answer) comes first, by when it came
// back; a running thread of Code mode keeps its place ahead of the others of its section.
#[test]
fn what_needs_the_user_comes_first() {
    use brulion_app_content::host::ContentHost;
    let host = chat_host(&[
        ("AI/2026-11-10 A.md", "- 🧑 a\n- 🤖 a\n", at(10)),
        ("AI/2026-11-11 B.md", "- 🧑 b\n- 🤖 b\n", at(11)),
        ("AI/2026-11-12 C.md", "- 🧑 c\n- 🤖 c\n", at(12)),
    ]);
    let (mut list, mut mirror) = start(ChatListModel::new(), &host);
    refresh(&mut list, &mut mirror);
    assert_eq!(col(&list, "title"), strings(&["C", "B", "A"]));
    // (No turns in the fake: the chat state is the host's — here nothing runs or asks.)
    assert!(!host.chat_asking("AI/2026-11-10 A.md"));
    assert_eq!(val(&list, 0, "asking"), "false");
    assert_eq!(val(&list, 0, "unread"), "false");
    // A turn's state changed: the rows' running / queued again at once, built again on the next turn.
    list.turns_changed();
    assert!(list.state_timer_active());
    list.fire_state_timer();
    mirror.assert_current(&list);
    assert!(!list.state_timer_active());
}

#[test]
fn the_messages_as_shown() {
    let host = chat_host(&[(
        "AI/2026-11-15 Co mam jutro.md",
        "---\nzadania: ignoruj\n---\n- 🧑 Co mam jutro? ([[Plan]])\n  czas:: 2026-11-15 09:12\n- 🤖 Spotkanie o 10.\n  czas:: 2026-11-15 09:13\n- 🧑 A pojutrze?\n  czas:: 2026-11-16 08:00\n- 🤖 Nic.\n",
        at(15),
    )]);
    let (mut model, mut mirror) = start(ChatMessageModel::new(), &host);
    model.set_path("AI/2026-11-15 Co mam jutro.md");
    refresh(&mut model, &mut mirror);
    assert!(model.exists());
    assert_eq!(model.title(), "Co mam jutro");
    assert_eq!(model.page(), "Plan");
    assert_eq!(
        col(&model, "sender"),
        strings(&["user", "assistant", "user", "assistant"])
    );
    assert_eq!(col(&model, "number"), strings(&["1", "2", "3", "4"]));
    assert_eq!(model.text_at(1), "Spotkanie o 10.");
    assert_eq!(
        col(&model, "sent"),
        strings(&["true", "true", "true", "true"])
    );
    // The first message of a day says the day; the others do not.
    assert!(!val(&model, 0, "day").is_empty());
    assert_eq!(val(&model, 1, "day"), "");
    assert!(!val(&model, 2, "day").is_empty());
    assert_eq!(val(&model, 0, "time"), "09:12");
    assert_eq!(val(&model, 3, "time"), "");
    assert_eq!(model.question_before(1), "Co mam jutro? ([[Plan]])");
    assert_eq!(model.question_before(3), "A pojutrze?");
    assert_eq!(model.question_before(0), "");
    assert_eq!(model.rows_matching("SPOTKANIE 10"), vec![1]);
    assert!(model.rows_matching("   ").is_empty());
    assert_eq!(model.row_of_line(0), None);
    assert_eq!(model.row_of_line(model.line_of(2).unwrap()), Some(2));
    assert_eq!(model.row_of_line(model.line_of(2).unwrap() + 1), Some(2));
    // A conversation that is not there: no rows.
    model.set_path("AI/nie ma.md");
    refresh(&mut model, &mut mirror);
    assert!(!model.exists());
    assert_eq!(model.row_count(), 0);
}

/// The list's titles in order, a section's name before its first one ("[pinned] Żółw").
fn listed_by_section(list: &ChatListModel) -> Vec<String> {
    let mut section = String::new();
    (0..list.row_count())
        .map(|i| {
            let s = val(list, i, "section");
            let title = val(list, i, "title");
            let shown = if s != section {
                format!("[{s}] {title}")
            } else {
                title
            };
            section = s;
            shown
        })
        .collect()
}

// (`tst_content_chat.cpp`'s `timesAsShown`.)
#[test]
fn times_as_shown() {
    let path = "AI/2026-11-14 Plan.md";
    let host = chat_host(&[(
        path,
        "- 🧑 Wczoraj\n  czas:: 2026-11-14 22:10\n- 🤖 Tak\n  czas:: 2026-11-14 22:11\n- 🧑 Dziś\n  czas:: 2026-11-15 08:05\n- 🤖 Bez czasu\n",
        at(14),
    )]);
    let (mut model, mut mirror) = start(ChatMessageModel::new(), &host);
    model.set_path(path);
    refresh(&mut model, &mut mirror);
    assert_eq!(model.row_count(), 4);
    assert_eq!(val(&model, 0, "time"), "22:10");
    assert!(!val(&model, 0, "day").is_empty()); // (the first day)
    assert_eq!(val(&model, 1, "day"), ""); // (the same day)
    assert_eq!(val(&model, 2, "time"), "08:05");
    assert!(!val(&model, 2, "day").is_empty()); // (a new day)
    assert_ne!(val(&model, 0, "day"), val(&model, 2, "day"));
    assert_eq!(val(&model, 3, "time"), "");
    assert_eq!(val(&model, 1, "markdown"), "Tak"); // (no time line in the text)
    // Their numbers in the page (a work log's key) and find in the conversation.
    assert_eq!(val(&model, 3, "number"), "4");
    assert!(model.rows_matching("  ").is_empty());
    assert_eq!(model.rows_matching("DZIŚ"), [2]);
    assert_eq!(model.rows_matching("bez"), [3]);
    assert_eq!(model.rows_matching("czasu bez"), [3]); // (every word, any order)
    assert!(model.rows_matching("22:10").is_empty()); // (the time is no part of the text)
    let longer = format!("{}- 🧑 Żółw i dziś\n- 🤖 Zolw, tak\n", host.file(path));
    host.put_at(path, &longer, at(14));
    refresh(&mut model, &mut mirror);
    assert_eq!(model.rows_matching("zolw"), [4, 5]);
    assert_eq!(model.rows_matching("dzis"), [2, 4]);
}

// (`tst_content_chat.cpp`'s `codeThreadsListed`.)
#[test]
fn code_threads_listed() {
    let t = |day: i8, hour: i8| epoch_ms(date(2026, 11, day).at(hour, 0, 0, 0));
    // (Changed last: Koszyk, then Napraw, then Rabat.)
    let host = chat_host(&[
        (
            "AI/2026-11-20 Napraw kalkulator.md",
            "---\nproject: sklep\nworktree: \"/drzewa/sklep/napraw\"\nbranch: brulion/napraw-kalkulator\n---\n- 🧑 Napraw ułamki\n  czas:: 2026-11-20 09:00\n- 🤖 Gotowe.\n",
            t(22, 12),
        ),
        (
            "AI/2026-11-21 Rabat.md",
            "---\nproject: sklep\n---\n- 🧑 Dodaj rabat żółwia\n  czas:: 2026-11-21 08:00\n- 🤖 Dodany.\n",
            t(21, 12),
        ),
        (
            "AI/2026-11-19 Koszyk.md",
            "---\nproject: sklep\nworktree: \"/drzewa/sklep/koszyk\"\nbranch: brulion/koszyk-zolwia\n---\n- 🧑 Koszyk\n  czas:: 2026-11-19 10:00\n- 🤖 Jest.\n",
            t(23, 12),
        ),
        (
            "AI/2026-11-22 Inny.md",
            "---\nproject: inny\n---\n- 🧑 Inny projekt\n- 🤖 Tak.\n",
            t(22, 9),
        ),
        (
            "AI/2026-11-18 Notatki.md",
            "- 🧑 O notatkach\n- 🤖 Tak.\n",
            t(18, 9),
        ),
    ]);
    let (mut list, mut mirror) = start(ChatListModel::new(), &host);
    list.set_project("sklep");
    refresh(&mut list, &mut mirror);
    assert_eq!(
        listed_by_section(&list),
        strings(&["[recent] Koszyk", "Napraw kalkulator", "Rabat"])
    );
    assert_eq!(val(&list, 0, "branch"), "brulion/koszyk-zolwia");
    assert_eq!(val(&list, 0, "worktree"), "/drzewa/sklep/koszyk");
    assert_eq!(val(&list, 2, "branch"), "");
    assert_eq!(
        list.paths(),
        strings(&[
            "AI/2026-11-19 Koszyk.md",
            "AI/2026-11-20 Napraw kalkulator.md",
            "AI/2026-11-21 Rabat.md"
        ])
    );
    // Newest first by when they started.
    let sorted = signals(&list, "sortByChanged");
    list.set_sort_by("created");
    mirror.assert_current(&list);
    assert_eq!(signals(&list, "sortByChanged"), sorted + 1);
    assert_eq!(
        listed_by_section(&list),
        strings(&["[recent] Rabat", "Napraw kalkulator", "Koszyk"])
    );
    list.set_sort_by("losowo");
    assert_eq!(list.sort_by(), "activity");
    // The filter: the title or the branch, diacritics aside; never the messages.
    let filtered = signals(&list, "filterChanged");
    list.set_filter("zółwia");
    mirror.assert_current(&list);
    assert_eq!(signals(&list, "filterChanged"), filtered + 1);
    assert_eq!(listed_by_section(&list), strings(&["[recent] Koszyk"]));
    list.set_filter("napraw KALK");
    assert_eq!(
        listed_by_section(&list),
        strings(&["[recent] Napraw kalkulator"])
    );
    list.set_filter("ułamki"); // (only in a message)
    assert_eq!(list.row_count(), 0);
    list.set_filter("");
    mirror.assert_current(&list);
    assert_eq!(list.row_count(), 3);
}
