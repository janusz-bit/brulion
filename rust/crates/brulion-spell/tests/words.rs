//! `tst_spell_words.cpp` ported function by function, every row: prose with Polish letters,
//! hyphens and apostrophes; code, formulas, links, URLs, tags, task and date tokens, block ids,
//! properties, HTML skipped; numbers, acronyms, mixed case, file names and paths skipped;
//! surrogate pairs, decomposed letters and malformed syntax. Positions are bytes here (the C++'s
//! UTF-16 positions converted where a row names one).

use brulion_spell::*;

fn words_of(text: &str, line_start: bool) -> Vec<String> {
    find_words(text, line_start)
        .iter()
        .map(|w| text[w.from..w.to].to_owned())
        .collect()
}

/// The byte offset of UTF-16 position `units` of `text` (past the end: as far past it).
fn byte_of(text: &str, units: usize) -> usize {
    let mut u = 0;
    for (i, c) in text.char_indices() {
        if u >= units {
            return i;
        }
        u += c.len_utf16();
    }
    text.len() + (units - u)
}

#[test]
fn words() {
    let rows: &[(&str, &str, &[&str])] = &[
        ("empty", "", &[]),
        ("only spaces", "   \t ", &[]),
        ("polish", "Zażółć gęślą jaźń", &["Zażółć", "gęślą", "jaźń"]),
        ("capitals with diacritics", "ŹRÓDŁO Źródło", &["Źródło"]),
        (
            "punctuation",
            "Kot, pies; ryba: „słowo” (nawias) — myślnik!",
            &["Kot", "pies", "ryba", "słowo", "nawias", "myślnik"],
        ),
        (
            "hyphenated",
            "biało-czerwony flag-ship",
            &["biało-czerwony", "flag-ship"],
        ),
        (
            "unicode hyphen",
            "biało\u{2010}czerwony",
            &["biało\u{2010}czerwony"],
        ),
        (
            "dash is no hyphen",
            "tak - nie – może",
            &["tak", "nie", "może"],
        ),
        (
            "hyphens at the ends",
            "-przed po- -oba-",
            &["przed", "po", "oba"],
        ),
        (
            "apostrophes",
            "don't O’Brien rock’n’roll",
            &["don't", "O’Brien", "rock’n’roll"],
        ),
        (
            "quotes are no apostrophes",
            "'cytat' ‘inny’",
            &["cytat", "inny"],
        ),
        ("single letters", "a i w z kot", &["kot"]),
        (
            "numbers",
            "mam 3 koty i 2026 rok, 3.14 oraz 10x",
            &["mam", "koty", "rok", "oraz"],
        ),
        ("digits in words", "mp3 COVID-19 B2B v2 trzy", &["trzy"]),
        ("underscore", "snake_case _x_ słowo", &["słowo"]),
        ("acronyms", "NASA i PDF oraz OK", &["oraz"]),
        ("acronym inflected", "PDF-y", &["PDF-y"]),
        ("mixed case", "iPhone QtQuick McDonald Kraków", &["Kraków"]),
        (
            "file names and domains",
            "plik notatka.md i example.com, e.g. tak",
            &["plik", "tak"],
        ),
        ("sentence end", "Koniec. Początek", &["Koniec", "Początek"]),
        // Shortcuts and key names (UX benchmark round 5: "Ctrl" underlined in "(Ctrl+Shift+N, …)").
        (
            "shortcuts",
            "Naciśnij (Ctrl+Shift+N, potem Alt+↑) albo Cmd++ i Strg + J teraz",
            &["Naciśnij", "potem", "albo", "teraz"],
        ),
        (
            "key names",
            "Ctrl albo Esc, AltGr i PgUp zostają",
            &["albo", "zostają"],
        ),
        (
            "modifier words without a key",
            "Control panel, Shift happens, Alternative",
            &["Control", "panel", "Shift", "happens", "Alternative"],
        ),
        (
            "key names inside words",
            "Escape Ctrlx",
            &["Escape", "Ctrlx"],
        ),
        (
            "email",
            "pisz na jan.kowalski@example.com dziś",
            &["pisz", "na", "dziś"],
        ),
        (
            "mention and path",
            "@janek src/core/spell ścieżka C:\\Users\\jan",
            &["ścieżka"],
        ),
        ("latex command outside a formula", "\\alpha jest", &["jest"]),
        (
            "decomposed letters",
            "zaz\u{0307}o\u{0301}łc\u{0301}",
            &["zaz\u{0307}o\u{0301}łc\u{0301}"],
        ),
        (
            "emoji between words",
            "kot😀pies 🐈 mysz",
            &["kot", "pies", "mysz"],
        ),
        ("letters outside the BMP", "𝒜𝒷𝒸 słowo", &["𝒜𝒷𝒸", "słowo"]),
        (
            "line break inside",
            "pierwsza\ndruga",
            &["pierwsza", "druga"],
        ),
        ("no-break space", "kot\u{00A0}pies", &["kot", "pies"]),
        ("soft hyphen", "dłu\u{00AD}gie", &["dłu\u{00AD}gie"]),
        (
            "emphasis",
            "**gruby** *pochyły* _też_ ~~skreślony~~ ==zakreślony==",
            &["gruby", "pochyły", "też", "skreślony", "zakreślony"],
        ),
        ("heading", "## Nagłówek strony", &["Nagłówek", "strony"]),
        ("list and quote", "> - pozycja listy", &["pozycja", "listy"]),
        (
            "inline code",
            "użyj `printf wartośc` teraz",
            &["użyj", "teraz"],
        ),
        (
            "double backticks",
            "a ``kod ` w środku`` koniec",
            &["koniec"],
        ),
        (
            "unclosed backtick",
            "zostaje `otwarty",
            &["zostaje", "otwarty"],
        ),
        (
            "comment",
            "widać %%ukryte słowa%% dalej",
            &["widać", "dalej"],
        ),
        (
            "html comment",
            "tekst <!-- uwaga autora --> tak",
            &["tekst", "tak"],
        ),
        (
            "inline math",
            "wzór $\\frac{abc}{xyz}$ obok",
            &["wzór", "obok"],
        ),
        ("display math", "$$sin cos tan$$ po", &["po"]),
        (
            "dollars are no formula",
            "kosztuje $5 albo $10",
            &["kosztuje", "albo"],
        ),
        (
            "wiki link",
            "zobacz [[Projekty/Dom Wiśniewskich|dom]] jutro",
            &["zobacz", "jutro"],
        ),
        ("embed", "![[Szkic.excalidraw]] obraz", &["obraz"]),
        ("block ref", "patrz ((abc-def)) tu", &["patrz", "tu"]),
        (
            "markdown link text checked",
            "[strona główna](https://example.com/strona) koniec",
            &["strona", "główna", "koniec"],
        ),
        (
            "markdown link angle",
            "[opis](<Moje notatki/plik.md>)",
            &["opis"],
        ),
        (
            "picture alt",
            "![zdjęcie kota](assets/kot.png)",
            &["zdjęcie", "kota"],
        ),
        (
            "bare url",
            "strona https://www.przykład.pl/ścieżka?q=słowo#kotwica i dalej",
            &["strona", "dalej"],
        ),
        ("autolink", "<https://example.com/abc> tekst", &["tekst"]),
        ("www", "www.przyklad.pl", &[]),
        (
            "malformed link",
            "[[niedomknięty link",
            &["niedomknięty", "link"],
        ),
        (
            "tags",
            "#praca #[[Jan Kowalski]] #Remont/Łazienka zrobić",
            &["zrobić"],
        ),
        ("hash in a word is no tag", "C# i F#", &[]),
        (
            "task tokens",
            "Zadzwonić 📅 2026-10-15 ⏰ 2026-10-14 09:00 🔁 co tydzień w poniedziałek",
            &["Zadzwonić"],
        ),
        ("priority and done", "zrobić ⏫ ✅ 2026-10-01", &["zrobić"]),
        ("logseq priority", "[#A] zadanie", &["zadanie"]),
        ("logseq planning", "SCHEDULED: <2026-10-15 Thu>", &[]),
        (
            "logseq timestamp",
            "spotkanie <2026-10-15 Thu 10:00>",
            &["spotkanie"],
        ),
        ("task keyword", "TODO kupić mleko", &["kupić", "mleko"]),
        ("task keyword in a list", "- DONE gotowe", &["gotowe"]),
        ("checkbox", "- [x] zrobione", &["zrobione"]),
        ("block id", "ważny blok ^abc123", &["ważny", "blok"]),
        ("property", "status:: rozpoczęty", &["rozpoczęty"]),
        ("callout", "> [!warning] Uwaga tutaj", &["Uwaga", "tutaj"]),
        (
            "html",
            "<span class=\"duże\">tekst</span>&nbsp;koniec &amp;",
            &["tekst", "koniec"],
        ),
        (
            "macro",
            "{{embed [[strona]]}} oraz {{query (todo now)}} tak",
            &["oraz", "tak"],
        ),
        ("footnote", "tekst[^uwaga] dalej", &["tekst", "dalej"]),
    ];
    for (name, text, words) in rows {
        assert_eq!(words_of(text, true), *words, "{name}");
    }
}

#[test]
fn line_start_only_at_start() {
    // Not the start of a line: "TODO" and "key::" are text then (TODO is an acronym anyway).
    assert_eq!(
        words_of("status:: rozpoczęty", false),
        ["status", "rozpoczęty"]
    );
    assert_eq!(words_of("TODO kupić", false), ["kupić"]);
}

#[test]
fn ranges() {
    let text = "Zażółć gęślą, np. tak.";
    let words = find_words(text, true);
    assert_eq!(words.len(), 4);
    let span = |from: usize, to: usize, dot: bool| WordSpan {
        from: byte_of(text, from),
        to: byte_of(text, to),
        dot,
    };
    assert_eq!(words[0], span(0, 6, false));
    assert_eq!(words[1], span(7, 12, false));
    assert_eq!(words[2], span(14, 16, true));
    assert_eq!(words[3], span(18, 21, true));
    assert_eq!(checked_text(text, &words[2]), "np.");
    assert_eq!(checked_text(text, &words[0]), "Zażółć");
    let malformed = WordSpan {
        from: 5,
        to: 2,
        dot: false,
    };
    assert_eq!(checked_text(text, &malformed), "");
    let outside = WordSpan {
        from: 0,
        to: 999,
        dot: false,
    };
    assert_eq!(checked_text(text, &outside), "");
    // (Rust only) a span inside a character.
    let inside = WordSpan {
        from: 0,
        to: 3,
        dot: false,
    };
    assert_eq!(checked_text(text, &inside), "");
}

#[test]
fn surrogates_stay_whole() {
    let text = "𝒜𝒷𝒸 słowo";
    let words = find_words(text, true);
    assert_eq!(words.len(), 2);
    assert_eq!(words[0].from, 0);
    assert_eq!(words[0].to, byte_of(text, 6));
}

#[test]
fn word_at_rows() {
    // (The C++'s "negative" row has no counterpart: positions are `usize`.)
    let rows: &[(&str, &str, usize, &str)] = &[
        ("start", "zażółć gęślą", 0, "zażółć"),
        ("inside", "zażółć gęślą", 9, "gęślą"),
        ("caret after", "zażółć gęślą", 6, "zażółć"),
        ("end", "zażółć gęślą", 12, "gęślą"),
        ("in a link", "[[Strona]] tak", 4, ""),
        ("in code", "`kod` tak", 2, ""),
        ("between", "kot  pies", 4, ""),
        ("out of range", "kot", 99, ""),
    ];
    for (name, text, position, word) in rows {
        let w = word_at(text, byte_of(text, *position), true);
        assert_eq!(w.map_or("", |w| &text[w.from..w.to]), *word, "{name}");
    }
}

#[test]
fn normalized() {
    let rows = [
        ("plain", "zażółć", "zażółć"),
        ("typographic apostrophe", "don’t", "don't"),
        ("modifier apostrophe", "donʼt", "don't"),
        ("unicode hyphens", "a\u{2010}b\u{2011}c", "a-b-c"),
        ("soft hyphen", "dłu\u{00AD}gie", "długie"),
        ("decomposed", "z\u{0307}o\u{0301}\u{0142}w", "żółw"),
    ];
    for (name, word, normalized) in rows {
        assert_eq!(normalized_word(word), normalized, "{name}");
    }
}

#[test]
fn hyphens() {
    assert_eq!(hyphen_parts("biało-czerwony"), ["biało", "czerwony"]);
    assert_eq!(hyphen_parts("a\u{2010}b"), ["a", "b"]);
    assert!(hyphen_parts("słowo").is_empty());
    assert!(hyphen_parts("-").is_empty());
}

#[test]
fn long_line_is_linear() {
    // A long paragraph (and one long run without spaces) is scanned quickly.
    let text = "słowo [[link]] `kod` #tag ".repeat(20000);
    let started = std::time::Instant::now();
    assert_eq!(find_words(&text, true).len(), 20000);
    assert!(started.elapsed().as_secs() < 30);
    assert_eq!(find_words(&"a".repeat(100_000), true).len(), 1);
}
