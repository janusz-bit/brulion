//! Port of `tests/core/markdown/tst_markdown_linkformat.cpp`: heading fragments, the heading
//! matcher, unique fragments for duplicate headings, the text of every kind of reference and PDF
//! page fragments. Carries every test function: headingFragments (+ _data), longHeading, keys,
//! matches (+ _data), pdfFragmentPage (+ _data), find (+ _data), unique (+ _data), notUnique,
//! references (+ _data), copiedLinksReadBack (+ _data).

use std::time::{Duration, Instant};

use brulion_markdown::{
    Heading, LinkKind, ReferenceKind, extract_inline, find_heading, format_reference,
    heading_fragment, heading_key, heading_matches, pdf_fragment_page, unique_heading_fragment,
};

fn h(level: usize, text: &str, line: usize) -> Heading {
    Heading {
        level,
        text: text.into(),
        line,
    }
}

/// A page with duplicate heading names under different parents.
fn sample_headings() -> Vec<Heading> {
    vec![
        h(1, "# Projekt", 0),            // 0
        h(2, "## Plan", 2),              // 1
        h(3, "### Zadania", 4),          // 2
        h(2, "## Budżet **2026**", 6),   // 3
        h(3, "### Zadania", 8),          // 4
        h(1, "# Archiwum", 10),          // 5
        h(2, "## Plan", 12),             // 6
        h(2, "## C# i C++", 14),         // 7
        h(2, "## Spotkanie #praca", 16), // 8
    ]
}

#[test]
fn heading_fragments() {
    let rows: &[(&str, &str, &str)] = &[
        ("plain polish", "Plan na wrzesień", "Plan na wrzesień"),
        ("bold", "Zażółć **gęślą** jaźń", "Zażółć gęślą jaźń"),
        ("italic", "*Ważne* sprawy", "Ważne sprawy"),
        (
            "strike highlight code",
            "~~stare~~ ==nowe== `kod`",
            "stare nowe kod",
        ),
        ("single = and ~ stay", "a = b ~ c", "a = b ~ c"),
        (
            "underscores stay",
            "funkcja __init__ i snake_case",
            "funkcja __init__ i snake_case",
        ),
        ("tag", "Plan #praca", "Plan praca"),
        ("nested tag", "Remont #dom/łazienka", "Remont dom/łazienka"),
        (
            "bracket tag",
            "Spotkanie #[[Dział sprzedaży]]",
            "Spotkanie Dział sprzedaży",
        ),
        ("pipe", "A | B", "A B"),
        ("hash in a word", "C# i C++", "C i C++"),
        ("wiki alias", "Spotkanie [[Ania|Anią]]", "Spotkanie Anią"),
        ("wiki link", "Spotkanie z [[Ania]]", "Spotkanie z Ania"),
        (
            "wiki heading",
            "Notatki [[Projekty/Dom#Plan]]",
            "Notatki Projekty/Dom Plan",
        ),
        (
            "markdown link",
            "Zobacz [opis](https://example.com/a:b)",
            "Zobacz opis",
        ),
        ("block id", "Tytuł ^abc123", "Tytuł"),
        ("caret inside", "x^2 i y^3", "x 2 i y 3"),
        ("colon", "Q&A: test", "Q&A test"),
        ("comment", "Plan %%szkic%% końcowy", "Plan szkic końcowy"),
        ("backslash", "a\\b\\#c", "a b c"),
        ("brackets", "Lista [x] i [y]", "Lista x i y"),
        ("emoji", "📅 Plan 🎉", "📅 Plan 🎉"),
        ("atx markers", "## Nagłówek ##", "Nagłówek"),
        ("atx and tag", "### #praca i dom", "praca i dom"),
        (
            "nbsp and tabs",
            "  Plan\u{a0}na\twrzesie\u{144}\u{a0} ",
            "Plan na wrzesie\u{144}",
        ),
        (
            "nfd to nfc",
            "Z\u{307}o\u{301}\u{142}w",
            "\u{17b}\u{f3}\u{142}w",
        ),
        (
            "first line only",
            "Plan\n  id:: 6f1c0e2a-1b2c-4d5e-8f90-a1b2c3d4e5f6",
            "Plan",
        ),
        ("crlf", "Plan\r\n", "Plan"),
        (
            "block ref stays",
            "Zadanie ((abc123))",
            "Zadanie ((abc123))",
        ),
        ("empty", "", ""),
        ("blank", "   \t ", ""),
        ("only reserved", "#|^", ""),
        ("only markup", "****", ""),
        (
            "unclosed link",
            "Plan [[niedokończony",
            "Plan niedokończony",
        ),
    ];
    for &(name, heading, fragment) in rows {
        assert_eq!(heading_fragment(heading), fragment, "row {name}");
        // Nothing in a fragment splits or ends a wiki link.
        assert!(
            !fragment.chars().any(|c| "#|^[]\\:".contains(c)),
            "row {name}: {fragment}"
        );
    }
}

#[test]
fn long_heading() {
    let mut heading = String::new();
    for i in 0..1000 {
        heading += &format!("ż#[[{}", i % 10);
    }
    let start = Instant::now();
    let fragment = heading_fragment(&heading);
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(fragment.len() <= heading.len());
    assert!(fragment.starts_with("ż 0ż 1ż 2"), "{fragment}");
    // Too long to be named in a link: no unique fragment (a block id is used instead).
    assert_eq!(unique_heading_fragment(&[h(1, &heading, 0)], 0), "");
}

#[test]
fn keys() {
    assert_eq!(
        heading_key("Zażółć **Gęślą** Jaźń #Praca"),
        "zazolc gesla jazn praca"
    );
    assert_eq!(heading_key("ŻÓŁW"), heading_key("żółw"));
    assert_eq!(heading_key(""), "");
}

#[test]
fn matches() {
    let rows: &[(&str, &str, &str, bool)] = &[
        ("folded", "zazolc gesla jazn", "Zażółć **gęślą** jaźń", true),
        (
            "upper case",
            "PLAN NA WRZESIEŃ",
            "## Plan na wrzesień",
            true,
        ),
        ("path", "Rodzic#Dziecko", "Dziecko", true),
        ("legacy whole", "C# i C++", "C# i C++", true),
        ("copied", "C i C++", "## C# i C++", true),
        ("trailing spaces", "Plan  ", "Plan", true),
        ("tag", "Plan praca", "Plan #praca", true),
        ("colon", "Q&A test", "Q&A: test", true),
        ("block id", "Tytuł", "Tytuł ^abc123", true),
        ("prefix only", "Plan", "Planowanie", false),
        ("tag alone", "praca", "Plan #praca", false),
        ("empty fragment", "", "Plan", false),
        ("empty heading", "Plan", "", false),
        ("both empty", "", "", false),
        ("only hashes", "##", "##", false),
    ];
    for &(name, fragment, heading, matched) in rows {
        assert_eq!(heading_matches(fragment, heading), matched, "row {name}");
    }
}

#[test]
fn pdf_fragment_page_rows() {
    let rows: &[(&str, &str, u32)] = &[
        ("page=3", "page=3", 3),
        ("upper-case key", "PAGE=3", 3),
        ("spaces around", " page = 7 ", 7),
        ("zero", "page=0", 0),
        ("negative", "page=-2", 0),
        ("plus sign", "page=+4", 0),
        ("letters", "page=abc", 0),
        ("digits then letters", "page=3abc", 0),
        ("too large", "page=99999999999", 0),
        ("the largest", "page=1000000", 1_000_000),
        ("one more than the largest", "page=1000001", 0),
        ("Obsidian's height only", "height=400", 0),
        ("page and height", "page=3&height=400", 3),
        ("height and page", "height=400&page=5", 5),
        ("empty", "", 0),
        ("key only", "page", 0),
        ("no value", "page=", 0),
        ("Polish key", "strona=3", 0),
        ("full-width digit", "page=２", 0),
        ("a heading, not a page", "Zażółć gęślą jaźń", 0),
        ("empty pairs", "&&page=2&", 2),
        ("leading zeros", "page=007", 7),
    ];
    for &(name, fragment, page) in rows {
        assert_eq!(pdf_fragment_page(fragment), page, "row {name}");
    }
}

#[test]
fn find() {
    let rows: &[(&str, &str, Option<usize>)] = &[
        ("first of duplicates", "Plan", Some(1)),
        ("folded", "zadania", Some(2)),
        ("path", "Budżet 2026#Zadania", Some(4)),
        ("folded path", "budzet 2026#ZADANIA", Some(4)),
        ("full path", "Projekt#Budżet 2026#Zadania", Some(4)),
        ("skipped level", "Projekt#Zadania", Some(2)),
        ("other parent", "Archiwum#Plan", Some(6)),
        ("unknown parent: last segment", "Archiwum#Zadania", Some(2)),
        ("legacy whole fragment", "C# i C++", Some(7)),
        ("copied fragment", "C i C++", Some(7)),
        ("tag hash", "Spotkanie praca", Some(8)),
        ("written with the tag", "Spotkanie #praca", Some(8)),
        ("empty segments", "#Archiwum##Plan#", Some(6)),
        ("unknown", "Nieznany", None),
        ("empty", "", None),
        ("hashes only", "###", None),
        ("spaces", "   ", None),
    ];
    for &(name, fragment, index) in rows {
        assert_eq!(
            find_heading(&sample_headings(), fragment),
            index,
            "row {name}"
        );
        assert_eq!(find_heading(&[], fragment), None, "row {name}");
    }
}

#[test]
fn unique() {
    let rows: &[(&str, usize, &str)] = &[
        ("unique name", 0, "Projekt"),
        ("duplicate: parent path", 1, "Projekt#Plan"),
        ("nearest parent", 2, "Plan#Zadania"),
        ("markup in the parent", 4, "Budżet 2026#Zadania"),
        ("other branch", 6, "Archiwum#Plan"),
        ("hash removed", 7, "C i C++"),
        ("tag", 8, "Spotkanie praca"),
        ("out of range", 9, ""),
        // The C++'s -1: no index below 0 here, the largest one is out of range too.
        ("negative", usize::MAX, ""),
    ];
    let headings = sample_headings();
    for &(name, index, fragment) in rows {
        assert_eq!(
            unique_heading_fragment(&headings, index),
            fragment,
            "row {name}"
        );
        if !fragment.is_empty() {
            // The copied link leads back.
            assert_eq!(find_heading(&headings, fragment), Some(index), "row {name}");
        }
    }
}

#[test]
fn not_unique() {
    // The same path twice: no fragment names the second one alone.
    let twice = [h(1, "A", 0), h(2, "B", 1), h(1, "A", 2), h(2, "B", 3)];
    assert_eq!(unique_heading_fragment(&twice, 3), "");
    assert_eq!(unique_heading_fragment(&twice, 1), "");
    // Top-level duplicates have no parents to tell them apart.
    let top = [h(1, "Notatki", 0), h(1, "notatki", 1)];
    assert_eq!(unique_heading_fragment(&top, 0), "");
    // A heading with no text, an empty parent skipped.
    let empty = [h(1, "#", 0), h(2, "X", 1), h(1, "P", 2), h(2, "X", 3)];
    assert_eq!(unique_heading_fragment(&empty, 0), "");
    assert_eq!(unique_heading_fragment(&empty, 1), "");
    assert_eq!(unique_heading_fragment(&empty, 3), "P#X");
    // A path that the whole-fragment rule would give to another heading is not used.
    let clash = [h(1, "A B", 0), h(1, "A", 1), h(2, "B", 2), h(2, "B", 3)];
    assert_eq!(find_heading(&clash, "A#B"), Some(0));
    assert_eq!(unique_heading_fragment(&clash, 2), "");
}

#[test]
fn references() {
    use ReferenceKind::*;
    let uuid = "6f1c0e2a-1b2c-4d5e-8f90-a1b2c3d4e5f6";
    let ref_text = format!("(({uuid}))");
    let embed_text = format!("!(({uuid}))");
    let rows: &[(&str, ReferenceKind, &str, &str, &str, &str)] = &[
        (
            "page",
            PageLink,
            "Zakupy/Spożywcze",
            "",
            "",
            "[[Zakupy/Spożywcze]]",
        ),
        (
            "page embed",
            PageEmbed,
            "Zakupy/Spożywcze",
            "",
            "",
            "![[Zakupy/Spożywcze]]",
        ),
        (
            "heading",
            HeadingLink,
            "Dom",
            "Plan na wrzesień",
            "",
            "[[Dom#Plan na wrzesień]]",
        ),
        (
            "heading embed",
            HeadingEmbed,
            "Dom",
            "Plan na wrzesień",
            "",
            "![[Dom#Plan na wrzesień]]",
        ),
        (
            "heading path",
            HeadingLink,
            "Dom",
            "Rodzic#Dziecko",
            "",
            "[[Dom#Rodzic#Dziecko]]",
        ),
        (
            "journal block",
            BlockLink,
            "2026-10-22",
            "",
            "abc123",
            "[[2026-10-22#^abc123]]",
        ),
        (
            "block link embed",
            BlockLinkEmbed,
            "2026-10-22",
            "",
            "abc123",
            "![[2026-10-22#^abc123]]",
        ),
        ("block ref", BlockRef, "Dom", "", "abc123", "((abc123))"),
        ("logseq uuid", BlockRef, "Dom", "", uuid, &ref_text),
        ("block embed", BlockEmbed, "Dom", "", uuid, &embed_text),
        (
            "block ref without page",
            BlockRef,
            "",
            "",
            "abc123",
            "((abc123))",
        ),
        ("no fragment", HeadingLink, "Dom", "", "", "[[Dom]]"),
        ("no fragment embed", HeadingEmbed, "Dom", "", "", "![[Dom]]"),
        ("no id link", BlockLink, "Dom", "", "", "[[Dom]]"),
        ("no id ref", BlockRef, "Dom", "", "", "[[Dom]]"),
        ("no id embed", BlockEmbed, "Dom", "", "", "![[Dom]]"),
        (
            "same page heading",
            HeadingLink,
            "",
            "Plan",
            "",
            "[[#Plan]]",
        ),
        (
            "same page block",
            BlockLink,
            "",
            "",
            "abc123",
            "[[#^abc123]]",
        ),
        ("no page", PageLink, "", "", "", ""),
        ("no page embed", PageEmbed, "", "", "", ""),
        ("nothing at all", BlockRef, "", "", "", ""),
    ];
    for &(name, kind, page, fragment, id, text) in rows {
        assert_eq!(
            format_reference(kind, page, fragment, id),
            text,
            "row {name}"
        );
    }
}

#[test]
fn copied_links_read_back() {
    // What the copy commands write parses back as a link to that heading of that page.
    let rows: &[(&str, &str)] = &[
        ("polish", "Zażółć **gęślą** jaźń"),
        ("tag and colon", "Q&A: #praca | notatki"),
        ("link", "Spotkanie [[Ania|Anią]] ^abc"),
        ("brackets", "Lista [x]]"),
        ("hash", "C# i C++"),
        ("comment", "Plan %%[[x]]%%"),
    ];
    for &(name, heading) in rows {
        let fragment = heading_fragment(heading);
        assert!(!fragment.is_empty(), "row {name}");
        let page = "Projekty/Dom remontu";
        for kind in [ReferenceKind::HeadingLink, ReferenceKind::HeadingEmbed] {
            let text = format_reference(kind, page, &fragment, "");
            let scan = extract_inline(&format!("Zobacz {text} koniec"), 0, 0);
            assert_eq!(scan.links.len(), 1, "row {name}");
            let link = &scan.links[0];
            let expected_kind = if kind == ReferenceKind::HeadingLink {
                LinkKind::Wiki
            } else {
                LinkKind::Embed
            };
            assert_eq!(link.kind, expected_kind, "row {name}");
            assert_eq!(link.target, page, "row {name}");
            assert_eq!(link.heading, fragment, "row {name}");
            assert!(link.block_id.is_empty(), "row {name}");
            assert!(heading_matches(&link.heading, heading), "row {name}");
            assert_eq!(
                find_heading(&[h(2, "Inny", 0), h(2, heading, 1)], &link.heading),
                Some(1),
                "row {name}"
            );
            assert!(scan.tags.is_empty(), "row {name}");
        }
        let block = extract_inline(
            &format_reference(ReferenceKind::BlockLink, page, "", "abc-123"),
            0,
            0,
        );
        assert_eq!(block.links.len(), 1, "row {name}");
        assert_eq!(block.links[0].block_id, "abc-123", "row {name}");
        let r = extract_inline(
            &format_reference(ReferenceKind::BlockRef, page, "", "abc-123"),
            0,
            0,
        );
        assert_eq!(r.links.len(), 1, "row {name}");
        assert_eq!(r.links[0].kind, LinkKind::BlockRef, "row {name}");
        assert_eq!(r.links[0].target, "abc-123", "row {name}");
    }
}
