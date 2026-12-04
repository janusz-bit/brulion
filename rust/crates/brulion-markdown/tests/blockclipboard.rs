//! Port of `tests/core/markdown/tst_markdown_blockclipboard.cpp`. Carries every function:
//! topRowsOfASelection, markdownOfBlocks, plainText, inlineMarkup, blockIdsForAPaste (each with
//! its `_data` rows), copiedMarkdownReadsBackAsTheSameBlocks, idsOfPastedBlocks,
//! malformedInputNeverBreaks, largeSelectionIsLinear.

use std::time::{Duration, Instant};

use brulion_markdown::{
    BlockDocument, PlainTextOptions, block_ids_of, blocks_markdown, blocks_plain_text,
    strip_inline_markup, top_rows, without_block_ids,
};

#[test]
fn inline_markup() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "wiki links",
            "[[Strona]] i [[Strona|alias]]",
            "Strona i alias",
        ),
        ("an embed", "![[obraz.png]]", "obraz.png"),
        (
            "Markdown links and images",
            "[tekst](https://a.pl) ![alt](b.png)",
            "tekst alt",
        ),
        (
            "emphasis",
            "**gruby** __też__ ~~skreślony~~ ==zaznaczony== `kod`",
            "gruby też skreślony zaznaczony kod",
        ),
        (
            "single marks around words",
            "*kursywa* i _też_",
            "kursywa i też",
        ),
        (
            "marks inside words stay",
            "snake_case_name i 2*3*4",
            "snake_case_name i 2*3*4",
        ),
        (
            "tags and dates stay",
            "#praca ⏰ 2026-10-15 09:00 📅 jutro",
            "#praca ⏰ 2026-10-15 09:00 📅 jutro",
        ),
        ("lines kept", "a **b**\nc", "a b\nc"),
        (
            "unbalanced brackets",
            "[[niezamknięty i [x](",
            "[[niezamknięty i [x](",
        ),
        ("Polish", "**Zażółć** gęślą jaźń", "Zażółć gęślą jaźń"),
        (
            "code spans are their code",
            "Warunek `x == 0` i `__init__` oraz `a*b*c`",
            "Warunek x == 0 i __init__ oraz a*b*c",
        ),
        (
            "links inside code stay",
            "`[[Strona]]` i [[Strona]]",
            "[[Strona]] i Strona",
        ),
        ("double backticks", "``a ` b`` i `` `x` ``", "a ` b i `x`"),
        (
            "an unclosed backtick",
            "jeden ` dwa\n`trzy`",
            "jeden ` dwa\ntrzy",
        ),
        (
            "unpaired marks stay",
            "2**3 i a == b oraz ~~ i __",
            "2**3 i a == b oraz ~~ i __",
        ),
        (
            "emphasis around code",
            "**ważne `x`** i ==`y`==",
            "ważne x i y",
        ),
        ("nested pairs", "**__żółć__** ~~==b==~~", "żółć b"),
        (
            "coloured highlights",
            "<mark style=\"background: #FF5582A6;\">**gęślą**</mark> i <mark>x</mark>",
            "gęślą i x",
        ),
        (
            "lone mark tag stays",
            "<mark>otwarte i `<mark>kod</mark>`",
            "<mark>otwarte i <mark>kod</mark>",
        ),
        ("private-use characters", "\u{e000} `kod`", "\u{e000} kod"),
    ];
    for &(name, text, expected) in rows {
        assert_eq!(strip_inline_markup(text), expected, "row {name}");
    }
}

/// "Kupić żółć i źdźbło — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ" with no-break spaces after one-letter words.
const POLISH: &str = "Kupić żółć i\u{a0}źdźbło w\u{a0}domu — ąćęłńóśźż ĄĆĘŁŃÓŚŹŻ";

/// The C++'s rows (`QList<int>`; a negative row is an invalid one: past the end here).
fn rows(r: &[i64]) -> Vec<usize> {
    r.iter()
        .map(|&x| usize::try_from(x).unwrap_or(usize::MAX))
        .collect()
}

#[test]
fn top_rows_of_a_selection() {
    let outline = "- a\n\t- b\n\t\t- c\n\t- d\n- e\n";
    let cases: &[(&str, &str, &[i64], &[usize])] = &[
        ("a parent and its children", outline, &[0, 1, 2, 3], &[0]),
        ("children only", outline, &[2, 1], &[1]),
        ("rising through levels", outline, &[2, 3, 4], &[2, 3, 4]),
        (
            "duplicates and order",
            outline,
            &[4, 3, 3, 1, 4],
            &[1, 3, 4],
        ),
        ("invalid rows", outline, &[-1, 5, 99], &[]),
        ("empty", outline, &[], &[]),
        (
            "frontmatter never",
            "---\na: 1\n---\ntyp:: plan\n\n- x\n",
            &[0, 1, 2],
            &[2],
        ),
    ];
    for &(name, content, r, tops) in cases {
        assert_eq!(
            top_rows(&BlockDocument::new(content), &rows(r)),
            tops,
            "{name}"
        );
    }
}

#[test]
fn markdown_of_blocks() {
    let tasks = format!("- [x] Zrobione ✅ 2026-10-15\n- [ ] {POLISH} 📅 2026-10-20\n");
    let tasks_md = format!("- [x] Zrobione ✅ 2026-10-15\n- [ ] {POLISH} 📅 2026-10-20");
    let polish = format!("- {POLISH}\n");
    let polish_md = format!("- {POLISH}");
    let cases: Vec<(&str, &str, &[i64], &str)> = vec![
        (
            "one paragraph",
            "Akapit pierwszy.\n\nAkapit drugi.\n",
            &[0],
            "Akapit pierwszy.",
        ),
        (
            "an item with tab-indented children",
            "- a\n\t- b\n\t\t- c\n- d\n",
            &[0],
            "- a\n\t- b\n\t\t- c",
        ),
        (
            "a parent and its children, selected one by one",
            "- a\n\t- b\n\t\t- c\n- d\n",
            &[0, 1, 2],
            "- a\n\t- b\n\t\t- c",
        ),
        (
            "nested, tabs",
            "- a\n\t- b\n\t\t- c\n\t- e\n",
            &[1],
            "- b\n\t- c",
        ),
        (
            "nested, two spaces",
            "- a\n  - b\n    - c\n",
            &[1],
            "- b\n  - c",
        ),
        (
            "nested, four spaces",
            "- a\n    - b\n        - c\n",
            &[1],
            "- b\n    - c",
        ),
        // b at column 2, c at column 4 written with a tab: the tab keeps 2 of its 4 columns.
        (
            "nested, mixed tabs and spaces",
            "- a\n  - b\n\t- c\n",
            &[1],
            "- b\n  - c",
        ),
        (
            "continuation lines",
            "- a\n\t- b\n\t  ciąg dalszy\n",
            &[1],
            "- b\n  ciąg dalszy",
        ),
        (
            "rising through levels (2 -> 1 -> 0)",
            "- a\n\t- b\n\t\t- c\n\t- d\n- e\n",
            &[2, 3, 4],
            "- c\n- d\n- e",
        ),
        (
            "rising with children",
            "- a\n\t- b\n\t\t- c\n\t\t\t- c1\n\t- d\n\t\t- d1\n",
            &[2, 4],
            "- c\n\t- c1\n- d\n\t- d1",
        ),
        (
            "CRLF in, LF out, no BOM",
            "\u{FEFF}- a\r\n\t- b\r\n- c\r\n",
            &[0, 1, 2],
            "- a\n\t- b\n- c",
        ),
        (
            "old Mac line ends",
            "Pierwszy\r\rDrugi\r",
            &[0, 1],
            "Pierwszy\n\nDrugi",
        ),
        (
            "blank lines kept, none trailing",
            "Akapit 1\n\n\nAkapit 2\n\nAkapit 3\n",
            &[0, 1],
            "Akapit 1\n\n\nAkapit 2",
        ),
        (
            "a loose list item",
            "- a\n\n  dalszy akapit\n- b\n",
            &[0],
            "- a\n\n  dalszy akapit",
        ),
        (
            "numbering as written",
            "1. a\n2. b\n3. c\n4. d\n",
            &[2, 3],
            "3. c\n4. d",
        ),
        ("tasks with their dates", &tasks, &[0, 1], &tasks_md),
        (
            "Polish text and no-break spaces exactly",
            &polish,
            &[0],
            &polish_md,
        ),
        (
            "a code fence",
            "Tekst\n\n```js\nconst a = 1;\n\n```\n\nPo\n",
            &[1],
            "```js\nconst a = 1;\n\n```",
        ),
        (
            "an unclosed code fence",
            "- a\n\n```\nkod bez końca\n",
            &[1],
            "```\nkod bez końca",
        ),
        (
            "a callout",
            "> [!note] Uwaga\n> treść\n\nPo\n",
            &[0],
            "> [!note] Uwaga\n> treść",
        ),
        (
            "a table",
            "| a | b |\n|---|---|\n| 1 | 2 |\n",
            &[0],
            "| a | b |\n|---|---|\n| 1 | 2 |",
        ),
        ("a formula", "$$\nx^2\n$$\n\nTekst\n", &[0], "$$\nx^2\n$$"),
        (
            "ids and properties",
            "- zadanie ^abc123\n  typ:: plan\n- inne\n",
            &[0],
            "- zadanie ^abc123\n  typ:: plan",
        ),
        (
            "frontmatter left out",
            "---\ntytuł: x\n---\n# Nagłówek\n\nTekst\n",
            &[0, 1, 2],
            "# Nagłówek\n\nTekst",
        ),
        (
            "page properties left out",
            "tags:: x\n\n- a\n",
            &[0, 1],
            "- a",
        ),
        (
            "a list and a paragraph",
            "- a\n- b\n\nAkapit\n",
            &[1, 2],
            "- b\n\nAkapit",
        ),
        (
            "not adjacent: separated as written",
            "Akapit 1\n\nAkapit 2\n\nAkapit 3\n",
            &[0, 2],
            "Akapit 1\n\nAkapit 3",
        ),
        (
            "not adjacent: a blank line where they would merge",
            "- a\n- b\n\nAkapit\n",
            &[0, 2],
            "- a\n\nAkapit",
        ),
        ("nothing selected", "- a\n", &[], ""),
        ("invalid rows", "- a\n", &[-3, 7], ""),
        ("an empty document", "", &[0], ""),
        ("a lone empty bullet", "- \n- b\n", &[0], "- "),
        (
            "lazy continuation",
            "- a\n\t- b\nleniwa linia\n",
            &[1],
            "- b\nleniwa linia",
        ),
    ];
    for (name, content, r, expected) in cases {
        let doc = BlockDocument::new(content);
        assert_eq!(
            blocks_markdown(&doc, &top_rows(&doc, &rows(r))),
            expected,
            "{name}"
        );
    }
}

#[test]
fn copied_markdown_reads_back_as_the_same_blocks() {
    // The copy of a nested range parses back into the same blocks with the same relative depths.
    let content = "- a\n\t- b\n\t\t- [ ] c 📅 2026-10-20\n\t\t\t- c1\n\t- d\n- e\n";
    let doc = BlockDocument::new(content);
    let copy = BlockDocument::new(&blocks_markdown(&doc, &top_rows(&doc, &[2, 3, 4, 5])));
    assert_eq!(copy.count(), 4);
    assert_eq!(copy.at(0).body, "[ ] c 📅 2026-10-20");
    assert_eq!(copy.at(0).depth, 0);
    assert_eq!(copy.at(1).depth, 1);
    assert_eq!(copy.at(2).depth, 0);
    assert_eq!(copy.at(3).depth, 0);
}

#[test]
fn plain_text() {
    let polish = format!("- {POLISH}\n");
    let polish_plain = format!("• {POLISH}");
    let cases: Vec<(&str, &str, &[i64], &str)> = vec![
        (
            "bullets, two spaces per level",
            "- a\n\t- b\n\t\t- c\n- d\n",
            &[0, 3],
            "• a\n  • b\n    • c\n• d",
        ),
        (
            "relative to the top item",
            "- a\n\t- b\n\t\t- c\n",
            &[1],
            "• b\n  • c",
        ),
        (
            "numbers as written",
            "1. pierwszy\n2. drugi\n   1) pod\n",
            &[0, 1],
            "1. pierwszy\n2. drugi\n  1) pod",
        ),
        (
            "tasks",
            "- [ ] Kupić mleko\n- [x] Zrobione ✅ 2026-10-15\n- [-] Anulowane\n- [/] W toku\n",
            &[0, 1, 2, 3],
            "☐ Kupić mleko\n☑ Zrobione ✅ 2026-10-15\n☒ Anulowane\n☐ W toku",
        ),
        (
            "a numbered task",
            "1. [ ] pierwsze\n",
            &[0],
            "1. ☐ pierwsze",
        ),
        (
            "headings without #, emphasis gone",
            "# Tytuł\n\nTekst **pogrubiony** i *kursywa* oraz ==ważne==\n",
            &[0, 1],
            "Tytuł\n\nTekst pogrubiony i kursywa oraz ważne",
        ),
        (
            "a closed ATX heading",
            "## Plan dnia ##\n",
            &[0],
            "Plan dnia",
        ),
        ("a setext heading", "Rozdział\n===\n", &[0], "Rozdział"),
        (
            "a Logseq heading item",
            "- ## Praca\n\t- zadanie\n",
            &[0],
            "• Praca\n  • zadanie",
        ),
        (
            "links as labels, tags and dates stay",
            "Zobacz [[Strona|etykieta]], [[Inna]] i [opis](https://example.com) #tag 📅 2026-10-20\n",
            &[0],
            "Zobacz etykieta, Inna i opis #tag 📅 2026-10-20",
        ),
        (
            "code without fences, verbatim",
            "```js\nconst a = 1; // **nie** zmieniaj\n\tif (x) {}\n```\n",
            &[0],
            "const a = 1; // **nie** zmieniaj\n\tif (x) {}",
        ),
        (
            "block references resolved",
            "Patrz ((abc123)) i ((nieznany))\n",
            &[0],
            "Patrz Treść bloku i ((nieznany))",
        ),
        (
            "ids left out",
            "- zadanie ^abc123\n  id:: 64f0-11\n  typ:: plan\n",
            &[0],
            "• zadanie\n  typ:: plan",
        ),
        (
            "a quote",
            "> Cytat *ważny*\n> druga linia\n",
            &[0],
            "Cytat ważny\ndruga linia",
        ),
        (
            "a callout",
            "> [!note]- Tytuł\n> treść\n",
            &[0],
            "Tytuł\ntreść",
        ),
        (
            "a table as written",
            "| a | **b** |\n|---|---|\n| 1 | 2 |\n",
            &[0],
            "| a | **b** |\n|---|---|\n| 1 | 2 |",
        ),
        ("Polish and no-break spaces", &polish, &[0], &polish_plain),
        (
            "continuation lines",
            "- pierwsza\n  druga\n",
            &[0],
            "• pierwsza\n  druga",
        ),
        (
            "a rule",
            "Przed\n\n---\n\nPo\n",
            &[0, 1, 2],
            "Przed\n\n———\n\nPo",
        ),
        (
            "frontmatter left out",
            "---\na: 1\n---\nTekst\n",
            &[0, 1],
            "Tekst",
        ),
        ("an empty item", "- \n", &[0], "•"),
        ("nothing", "- a\n", &[], ""),
    ];
    let block_text = |id: &str| {
        if id == "abc123" {
            "Treść **bloku**".to_string()
        } else {
            String::new()
        }
    };
    let options = PlainTextOptions {
        block_text: Some(&block_text),
    };
    for (name, content, r, expected) in cases {
        let doc = BlockDocument::new(content);
        assert_eq!(
            blocks_plain_text(&doc, &top_rows(&doc, &rows(r)), &options),
            expected,
            "{name}"
        );
    }
}

#[test]
fn block_ids_for_a_paste() {
    let cases: &[(&str, &str, &[&str], &str)] = &[
        (
            "a caret id",
            "- a ^abc123\n- b ^def456\n",
            &["abc123"],
            "- a\n- b ^def456\n",
        ),
        (
            "an id property",
            "- a\n  id:: 64f0-11\n- b\n",
            &["64f0-11"],
            "- a\n- b\n",
        ),
        ("kept", "- a ^abc123\n", &[], "- a ^abc123\n"),
        (
            "a code block's id line, its code kept",
            "```\nkod ^xyz\n```\n^xyz\n",
            &["xyz"],
            "```\nkod ^xyz\n```\n",
        ),
        (
            "a paragraph, Polish",
            "Zażółć gęślą jaźń ^pl-1\n\nDalej\n",
            &["pl-1"],
            "Zażółć gęślą jaźń\n\nDalej\n",
        ),
        ("no ids at all", "- a\n- b", &["a"], "- a\n- b"),
        ("empty", "", &["x"], ""),
    ];
    for &(name, markdown, drop, expected) in cases {
        assert_eq!(
            without_block_ids(markdown, &|id: &str| drop.contains(&id)),
            expected,
            "{name}"
        );
    }
}

#[test]
fn ids_of_pasted_blocks() {
    assert_eq!(
        block_ids_of("- a ^abc123\n  - b\n    id:: 64f0\n- c ^abc123\n"),
        vec!["abc123".to_string(), "64f0".to_string()]
    );
    assert_eq!(block_ids_of(""), Vec::<String>::new());
}

#[test]
fn malformed_input_never_breaks() {
    // Random fragments: the copy of any range never crashes and parses back.
    const PIECES: &[&str] = &[
        "- ",
        "  ",
        "\t",
        "[ ]",
        "#",
        ">",
        "[!note]",
        "```",
        "|",
        "---",
        "%%",
        "[[",
        "]]",
        "^id",
        "::",
        "\n",
        "\n",
        "\r\n",
        "zażółć",
        "1. ",
        "$$",
        "((x))",
        "\u{FEFF}",
        "\u{a0}",
    ];
    let mut seed: u32 = 7;
    let mut rnd = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) % 2_147_483_648;
        if n == 0 { 0 } else { seed as usize % n }
    };
    for _ in 0..400 {
        let mut s = String::new();
        let len = 1 + rnd(60);
        for _ in 0..len {
            s.push_str(PIECES[rnd(PIECES.len())]);
        }
        let doc = BlockDocument::new(&s);
        let a = rnd(doc.count() + 1);
        let b = rnd(doc.count() + 1);
        let selected: Vec<usize> = (a.min(b)..=a.max(b)).collect();
        let md = blocks_markdown(&doc, &top_rows(&doc, &selected));
        assert!(!md.contains('\r'));
        assert_eq!(BlockDocument::new(&md).to_string(), md);
        let _ = blocks_plain_text(
            &doc,
            &top_rows(&doc, &selected),
            &PlainTextOptions::default(),
        );
        let _ = without_block_ids(&s, &|_: &str| true);
    }
}

#[test]
fn large_selection_is_linear() {
    let mut content = String::new();
    for i in 0..5000 {
        content.push_str(if i % 3 == 0 {
            "- punkt "
        } else {
            "\t- podpunkt "
        });
        content.push_str(&format!("{i}\n"));
    }
    let doc = BlockDocument::new(&content);
    let all: Vec<usize> = (0..doc.count()).collect();
    let timer = Instant::now();
    let tops = top_rows(&doc, &all);
    let md = blocks_markdown(&doc, &tops);
    let plain = blocks_plain_text(&doc, &tops, &PlainTextOptions::default());
    assert_eq!(format!("{md}\n"), content);
    assert!(plain.starts_with("• punkt 0\n  • podpunkt 1"));
    let limit = Duration::from_millis(5000 * if cfg!(debug_assertions) { 10 } else { 2 });
    assert!(timer.elapsed() < limit, "{:?}", timer.elapsed());
}
