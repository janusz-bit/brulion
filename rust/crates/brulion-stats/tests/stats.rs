//! `tst_stats.cpp` ported function by function, every row (a lone surrogate is U+FFFD at the
//! bridge; a negative word count has no counterpart): words of plain text, characters, reading
//! minutes, the readable text of Markdown and its counts, a selection, malformed Markdown, a large
//! page.

use brulion_stats::*;

#[test]
fn words() {
    let rows: &[(&str, &str, usize)] = &[
        ("empty", "", 0),
        ("spaces only", "  \t \n ", 0),
        ("polish sentence", "Zażółć gęślą jaźń.", 3),
        ("capitals with diacritics", "ŁÓDŹ ŚWIĘTOKRZYSKIE ŻÓŁW", 3),
        ("hyphenated", "biało-czerwony e-mail Bielsko-Biała", 3),
        ("abbreviations", "m.in. np. tzw. itd. p.n.e.", 5),
        ("numbers", "3,14 10:30 2026-10-14 100% 1/2", 5),
        (
            "dash alone is no word",
            "Warszawa — Kraków – Gdańsk - Sopot",
            4,
        ),
        ("punctuation alone", "Tak , nie ! ? … „ ”", 2),
        ("quotes stick to words", "„Pan Tadeusz” (epopeja)", 3),
        ("emoji alone", "Dobrze 👍 🙂 bardzo", 2),
        ("emoji in a word", "super👍", 1),
        ("address", "zob. https://example.com/a-b?c=d#e", 2),
        ("e-mail address", "pisz: jan.kowalski@example.pl", 2),
        // A no-break space after a one-letter word (Polish typesetting) still separates words…
        (
            "nbsp after one-letter word",
            "Idę w\u{00a0}las i\u{00a0}pole",
            5,
        ),
        // …but groups the thousands of a number.
        ("nbsp groups digits", "1\u{00a0}000\u{00a0}000 zł", 2),
        ("thin space groups digits", "12\u{2009}345,67", 1),
        ("nbsp between digit and letter", "5\u{00a0}kg", 2),
        ("zero-width space separates", "jeden\u{200b}dwa", 2),
        ("tabs and line breaks", "jeden\tdwa\ntrzy\r\ncztery", 4),
        // "ą" as a + combining ogonek is one letter of one word.
        ("decomposed diacritics", "za\u{0328}b ga\u{0328}ska", 2),
        ("letters beyond the BMP", "\u{1D400}\u{1D401} abc", 2),
        ("cyrillic and greek", "Привет мир αβγ", 3),
        ("apostrophe", "don't rock'n'roll", 2),
        // (A lone surrogate is U+FFFD at the bridge.)
        ("lone surrogate", "\u{FFFD} słowo", 1),
    ];
    for (name, text, words) in rows {
        assert_eq!(count_words(text), *words, "{name}");
        assert_eq!(count_plain_text(text).words, *words, "{name}");
    }
}

#[test]
fn characters() {
    let rows: &[(&str, &str, usize, usize)] = &[
        ("empty", "", 0, 0),
        ("polish", "Zażółć gęślą", 12, 11),
        ("line breaks are not characters", "ab\ncd\r\nef", 6, 6),
        ("tab and nbsp are spaces", "a\tb\u{00a0}c", 5, 3),
        ("decomposed ogonek is one", "a\u{0328}", 1, 1),
        ("emoji with skin tone is one", "👍🏽!", 2, 2),
        ("family emoji is one", "👨\u{200d}👩\u{200d}👧", 1, 1),
        ("flag is one", "🇵🇱", 1, 1),
    ];
    for (name, text, characters, no_spaces) in rows {
        let stats = count_plain_text(text);
        assert_eq!(stats.characters, *characters, "{name}");
        assert_eq!(stats.characters_no_spaces, *no_spaces, "{name}");
    }
}

#[test]
fn reading_minutes_rows() {
    // (The C++'s "negative" row has no counterpart: counts are `usize`.)
    let rows: &[(&str, usize, usize)] = &[
        ("none", 0, 0),
        ("one word", 1, 1),
        ("below one and a half", 299, 1),
        ("one and a half rounds up", 300, 2),
        ("exactly two", 400, 2),
        ("long", 10_000, 50),
    ];
    for (name, words, minutes) in rows {
        assert_eq!(reading_minutes(*words), *minutes, "{name}");
    }
}

#[test]
fn readable() {
    let rows: &[(&str, &str, &str, usize)] = &[
        ("plain paragraph", "Ala ma kota.\n", "Ala ma kota.", 3),
        (
            "frontmatter left out",
            "---\ntags: [praca, dom]\ntytuł: Zażółć\n---\n# Nagłówek\nTreść strony.\n",
            "Nagłówek\nTreść strony.",
            3,
        ),
        (
            "frontmatter after BOM",
            "\u{feff}---\na: b\n---\nTekst",
            "Tekst",
            1,
        ),
        (
            "page properties at the top",
            "tags:: praca\nalias:: Zadania\n\nPierwszy akapit",
            "Pierwszy akapit",
            2,
        ),
        (
            "block properties anywhere",
            "- Zadanie domowe\n  priorytet:: wysoki\n  id:: 650c1b2a-1234\n",
            "Zadanie domowe",
            2,
        ),
        (
            "headings",
            "# Jeden\n## Dwa trzy\n###### Sześć\n#tag zostaje",
            "Jeden\nDwa trzy\nSześć\n#tag zostaje",
            6,
        ),
        ("setext underline", "Tytuł\n=====\nTekst", "Tytuł\nTekst", 2),
        (
            "list markers",
            "- jeden\n* dwa\n+ trzy\n1. cztery\n12) pięć\n-5 stopni",
            "jeden\ndwa\ntrzy\ncztery\npięć\n-5 stopni",
            7,
        ),
        ("empty bullet", "-\n- \n- tekst", "tekst", 1),
        (
            "tasks",
            "- [ ] Kupić mleko 📅 2026-10-15\n- [x] Zrobione ✅ 2026-10-14\n- TODO Zadzwonić [#A]",
            "Kupić mleko\nZrobione\nZadzwonić",
            4,
        ),
        (
            "reminders and recurrence",
            "Spotkanie ⏰ 2026-10-15 09:00 🔁 every week\nPobudka ⏰! 2026-10-16 06:30",
            "Spotkanie\nPobudka",
            2,
        ),
        (
            "block ids",
            "Akapit z id ^abc123\n\n```\nkod\n```\n^kod1",
            "Akapit z id",
            3,
        ),
        (
            "emphasis",
            "**gruby** *pochyły* ~~skreślony~~ ==zakreślony== `kod`",
            "gruby pochyły skreślony zakreślony kod",
            5,
        ),
        (
            "wiki links",
            "[[Strona]] [[Folder/Inna strona|etykieta]] [[Strona#Nagłówek]]",
            "Strona etykieta Strona#Nagłówek",
            3,
        ),
        (
            "markdown link counts its label only",
            "Zobacz [ten artykuł](https://example.com/bardzo/dlugi-adres) teraz",
            "Zobacz ten artykuł teraz",
            4,
        ),
        (
            "bare address is one word",
            "https://example.com/a b",
            "https://example.com/a b",
            2,
        ),
        (
            "autolink",
            "<https://example.com> i <mailto:jan@example.pl>",
            "https://example.com i mailto:jan@example.pl",
            3,
        ),
        (
            "embeds and pictures",
            "Przed ![[Rysunek.svg]] ![zdjęcie kota](assets/kot.png) po",
            "Przed po",
            2,
        ),
        ("embedded page alone", "![[Inna strona]]\nTekst", "Tekst", 1),
        (
            "block references",
            "Jak w ((abc123)) wyżej",
            "Jak w wyżej",
            3,
        ),
        (
            "footnotes",
            "Zdanie[^1] dalej.\n[^1]: Przypis.",
            "Zdanie dalej.\nPrzypis.",
            3,
        ),
        (
            "comments",
            "Widać %%nie widać%% to\n%%\nukryte\nlinie\n%%\nKoniec <!-- html -->",
            "Widać to\nKoniec",
            3,
        ),
        (
            "html comment over lines",
            "A <!-- jeden\ndwa --> B",
            "A\nB",
            2,
        ),
        (
            "html tags",
            "<b>pogrubiony</b> <span style=\"x\">tekst</span> a < b i 2 > 1",
            "pogrubiony tekst a < b i 2 > 1",
            7,
        ),
        (
            "quotes and callouts",
            "> Cytat jeden\n> > zagnieżdżony\n> [!note] Tytuł uwagi\n> treść",
            "Cytat jeden\nzagnieżdżony\nTytuł uwagi\ntreść",
            6,
        ),
        ("rules", "Przed\n---\n***\n_ _ _\nPo", "Przed\nPo", 2),
        (
            "tables",
            "| Imię | Wiek |\n|---|:---:|\n| Zażółć | 12 |\n| a \\| b | |",
            "Imię Wiek\nZażółć 12\na | b",
            6,
        ),
        (
            "fenced code left out",
            "Tekst\n```js\nconst słowo = 1;\n```\nDalej",
            "Tekst\nDalej",
            2,
        ),
        ("tilde fence", "~~~~\n```\nwewnątrz\n```\n~~~~\nPo", "Po", 1),
        (
            "unclosed fence runs to the end",
            "Tekst\n```\nkod do końca\n",
            "Tekst",
            1,
        ),
        (
            "fence in a list item",
            "- Przykład:\n  ```calc\n  2+2\n  ```\n- Dalej",
            "Przykład:\nDalej",
            2,
        ),
        (
            "fence in a quote",
            "> ```\n> kod\n> ```\n> cytat",
            "cytat",
            1,
        ),
        (
            "backticks in info string are no fence",
            "```a`b```\ntekst",
            "a`b\ntekst",
            2,
        ),
        (
            "query block",
            "```query\ntask where done = false\n```",
            "",
            0,
        ),
        (
            "display formula",
            "Wzór:\n$$\nE = mc^2\n$$\n$$a+b$$\nKoniec",
            "Wzór:\nKoniec",
            2,
        ),
        ("escapes", "\\*nie kursywa\\* 2\\*3", "*nie kursywa* 2*3", 3),
        ("crlf", "# Tytuł\r\n- punkt\r\n", "Tytuł\npunkt", 2),
        (
            "logseq planning",
            "- TODO Raport\n  SCHEDULED: <2026-10-15 Thu>",
            "Raport",
            1,
        ),
        (
            "tag with spaces",
            "#[[Wiele słów]] koniec",
            "#Wiele słów koniec",
            3,
        ),
    ];
    for (name, markdown, readable, words) in rows {
        let options = CountOptions::default();
        assert_eq!(readable_text(markdown, &options), *readable, "{name}");
        let stats = count_markdown(markdown, &options);
        assert_eq!(stats.words, *words, "{name}");
        assert_eq!(stats, count_plain_text(readable), "{name}");
    }
}

#[test]
fn selection() {
    // A selection is no page: a `---` line at its start is a rule, the lines after it are text.
    let text = "---\nsłowo: wartość\n---\nDalej";
    let selection = CountOptions { page: false };
    assert_eq!(readable_text(text, &selection), "słowo: wartość\nDalej");
    assert_eq!(readable_text(text, &CountOptions::default()), "Dalej");
    // Markup inside a block's selected text is handled as in a page.
    let in_block = count_markdown("**Ważne** [[Strona|zadanie]] 📅 2026-10-15", &selection);
    assert_eq!(in_block.words, 2);
    assert_eq!(in_block.characters, 13);
    assert_eq!(in_block.characters_no_spaces, 12);
    assert_eq!(in_block.reading_minutes, 1);
}

#[test]
fn malformed() {
    let deep = format!("{}głęboko", "> ".repeat(500));
    let mut rows: Vec<(&str, &str, usize)> = vec![
        ("unclosed frontmatter", "---\ntytuł: Zażółć\nTreść", 3),
        ("only frontmatter", "---\na: b\n---", 0),
        (
            "unclosed comment hides the rest",
            "Widać %% a potem\nnic",
            1,
        ),
        ("unclosed html comment", "A <!-- B\nC", 1),
        ("unclosed display formula", "Tekst\n$$\nx = 1\n", 1),
        ("unpaired emphasis stays", "2**3 a == b **pół", 4),
        ("broken link", "[[Bez końca i [tekst](bez nawiasu", 5),
        ("lone brackets", "[ ] ( ) [[ ]] (( ))", 0),
        ("only markup", "# \n- \n> \n|---|\n**", 0),
        ("control characters", "a\u{0000}b\u{0007} c", 2),
        ("lone surrogates", "\u{FFFD} \u{FFFD}x", 1),
        ("only a BOM", "\u{feff}", 0),
        ("long list marker number", "1234567890. nie lista", 3),
    ];
    rows.push(("deep quotes", &deep, 1));
    for (name, markdown, words) in rows {
        assert_eq!(
            count_markdown(markdown, &CountOptions::default()).words,
            words,
            "{name}"
        );
    }
}

#[test]
fn large_page() {
    // A long page is counted in one linear pass (the footer counts after a pause in typing).
    let mut page = String::from("---\ntags: [test]\n---\n");
    for i in 0..20_000 {
        page += &format!(
            "- [ ] Zażółć **gęślą** jaźń [[Strona|link]] 📅 2026-10-15 ^abc12{i}\n  ```\n  kod się nie liczy\n  ```\n"
        );
    }
    let started = std::time::Instant::now();
    let stats = count_markdown(&page, &CountOptions::default());
    assert_eq!(stats.words, 20_000 * 4);
    assert_eq!(stats.reading_minutes, 400);
    assert!(started.elapsed().as_secs() < 60);
}
