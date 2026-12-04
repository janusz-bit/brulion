//! Ported from tests/core/text/tst_text_find.cpp (every row); ranges are byte ranges.

use brulion_text::*;

const DECOMPOSED_A: &str = "a\u{0328}";
const DECOMPOSED_N: &str = "n\u{0301}";
const BOM: &str = "\u{FEFF}";
const NBSP: &str = "\u{00A0}";

fn found(text: &str, query: &str, options: FindOptions) -> Vec<String> {
    let mut last = 0;
    find_matches(text, query, options, None)
        .into_iter()
        .map(|r| {
            assert!(r.start >= last && r.end > r.start);
            last = r.end;
            text[r].to_string()
        })
        .collect()
}

#[test]
fn find_rows() {
    let none = FindOptions::default();
    let mc = FindOptions {
        match_case: true,
        ..none
    };
    let md = FindOptions {
        match_diacritics: true,
        ..none
    };
    let both = FindOptions {
        match_case: true,
        match_diacritics: true,
        ..none
    };
    let word = FindOptions {
        whole_word: true,
        ..none
    };
    let word_md = FindOptions {
        match_diacritics: true,
        whole_word: true,
        ..none
    };
    let rows: Vec<(&str, String, String, FindOptions, Vec<String>)> = vec![
        (
            "no diacritics, no case",
            "ŻÓŁW i żółw".into(),
            "zolw".into(),
            none,
            vec!["ŻÓŁW".into(), "żółw".into()],
        ),
        (
            "query with diacritics finds without",
            "zolw".into(),
            "ŻÓŁW".into(),
            none,
            vec!["zolw".into()],
        ),
        (
            "every Polish letter, lower",
            "ąćęłńóśźż".into(),
            "acelnoszz".into(),
            none,
            vec!["ąćęłńóśźż".into()],
        ),
        (
            "every Polish letter, upper",
            "ĄĆĘŁŃÓŚŹŻ".into(),
            "acelnoszz".into(),
            none,
            vec!["ĄĆĘŁŃÓŚŹŻ".into()],
        ),
        (
            "gesla",
            "Zażółć gęślą jaźń".into(),
            "gesla".into(),
            none,
            vec!["gęślą".into()],
        ),
        (
            "match case keeps folding diacritics",
            "Łódź łódź".into(),
            "Lodz".into(),
            mc,
            vec!["Łódź".into()],
        ),
        ("match case, none", "ŻÓŁW".into(), "zolw".into(), mc, vec![]),
        (
            "match diacritics",
            "zolw żółw ŻÓŁW".into(),
            "żółw".into(),
            md,
            vec!["żółw".into(), "ŻÓŁW".into()],
        ),
        (
            "match diacritics: plain does not find ą",
            "ą a".into(),
            "a".into(),
            md,
            vec!["a".into()],
        ),
        (
            "match both",
            "Żółw żółw".into(),
            "żółw".into(),
            both,
            vec!["żółw".into()],
        ),
        (
            "decomposed in the text",
            format!("z{DECOMPOSED_A}b"),
            "zab".into(),
            none,
            vec![format!("z{DECOMPOSED_A}b")],
        ),
        (
            "decomposed query, precomposed text",
            "ą".into(),
            DECOMPOSED_A.into(),
            md,
            vec!["ą".into()],
        ),
        (
            "precomposed query, decomposed text",
            format!("{DECOMPOSED_A}b"),
            "ą".into(),
            md,
            vec![DECOMPOSED_A.into()],
        ),
        (
            "marks belong to the letter (folding)",
            format!("{DECOMPOSED_A}b"),
            "a".into(),
            none,
            vec![DECOMPOSED_A.into()],
        ),
        (
            "match diacritics never splits a letter from its mark",
            "x\u{0328} x".into(),
            "x".into(),
            md,
            vec!["x".into()],
        ),
        (
            "overlapping candidates",
            "aaa".into(),
            "aa".into(),
            none,
            vec!["aa".into()],
        ),
        (
            "overlapping, four",
            "aaaa".into(),
            "aa".into(),
            none,
            vec!["aa".into(), "aa".into()],
        ),
        (
            "whole word",
            "kot kotek akot kot.".into(),
            "kot".into(),
            word,
            vec!["kot".into(), "kot".into()],
        ),
        (
            "whole word next to Polish letters",
            "łan żart ąart art".into(),
            "art".into(),
            word,
            vec!["art".into()],
        ),
        (
            "whole word, a Polish letter continues it",
            "panś pan".into(),
            "pan".into(),
            word,
            vec!["pan".into()],
        ),
        (
            "whole word without diacritics",
            "pań pan".into(),
            "pan".into(),
            word,
            vec!["pań".into(), "pan".into()],
        ),
        (
            "whole word, underscore",
            "a_b a".into(),
            "a".into(),
            word,
            vec!["a".into()],
        ),
        (
            "whole word, decomposed letter after",
            format!("pa{DECOMPOSED_N} pan"),
            "pan".into(),
            word_md,
            vec!["pan".into()],
        ),
        (
            "whole word rejected, then found",
            "aba ab".into(),
            "ab".into(),
            word,
            vec!["ab".into()],
        ),
        (
            "emoji around",
            "😀żółw😀".into(),
            "zolw".into(),
            none,
            vec!["żółw".into()],
        ),
        (
            "emoji inside",
            "a😀b".into(),
            "a😀b".into(),
            none,
            vec!["a😀b".into()],
        ),
        (
            "whole word after an emoji",
            "😀kot".into(),
            "kot".into(),
            word,
            vec!["kot".into()],
        ),
        (
            "no-break space equals space",
            format!("w{NBSP}domu"),
            "w domu".into(),
            none,
            vec![format!("w{NBSP}domu")],
        ),
        ("empty query", "abc".into(), "".into(), none, vec![]),
        ("empty text", "".into(), "a".into(), none, vec![]),
        (
            "only marks fold to nothing",
            "\u{0105}".into(),
            "\u{0328}".into(),
            none,
            vec![],
        ),
        (
            "a line break is no query",
            "a\nb".into(),
            "a\nb".into(),
            none,
            vec![],
        ),
        (
            "regex characters are literal",
            "a.b axb (c)".into(),
            "a.b".into(),
            none,
            vec!["a.b".into()],
        ),
        (
            "markup is text",
            "- [ ] **pilne**".into(),
            "[ ] **".into(),
            none,
            vec!["[ ] **".into()],
        ),
        // More: a no-break space with match diacritics, figure and narrow spaces.
        (
            "narrow no-break space",
            "10\u{202F}zł".into(),
            "10 zł".into(),
            md,
            vec!["10\u{202F}zł".into()],
        ),
        (
            "figure space",
            "1\u{2007}2".into(),
            "1 2".into(),
            none,
            vec!["1\u{2007}2".into()],
        ),
    ];
    for (name, text, query, options, expected) in rows {
        assert_eq!(found(&text, &query, options), expected, "{name}");
    }
}

#[test]
fn ranges_are_of_the_original() {
    let text = format!("{DECOMPOSED_A} żółw");
    assert_eq!(
        find_matches(&text, "zolw", FindOptions::default(), None),
        vec![4..11]
    );
    assert_eq!(
        find_matches("😀ą😀", "a", FindOptions::default(), None),
        vec![4..6]
    );
    assert_eq!(
        find_matches("İ", "i", FindOptions::default(), None),
        vec![0..2]
    );
    // With match diacritics, İ lower-cases to i (its simple mapping, as QChar::toLower).
    let md = FindOptions {
        match_diacritics: true,
        ..FindOptions::default()
    };
    assert_eq!(find_matches("İ", "i", md, None), vec![0..2]);
}

#[test]
fn inside_link() {
    let rows: &[(&str, bool)] = &[
        ("kot w domu", false),
        ("zobacz [[kot]] tu", true),
        ("[[Strona|kot]]", true),
        ("[x](kot.md)", true),
        ("[kot](x.md)", false),
        ("[[a]] kot", false),
        ("kot [[a]]", false),
        ("[[a\nkot]]", false),
    ];
    for (line, inside) in rows {
        let text = format!("wstęp\n{line}\nkoniec");
        let found = find_matches(&text, "kot", FindOptions::default(), None);
        assert_eq!(found.len(), 1, "{line}");
        assert_eq!(is_inside_link(&text, found[0].clone()), *inside, "{line}");
    }
}

#[test]
fn max_hits() {
    let none = FindOptions::default();
    assert_eq!(find_matches("a a a", "a", none, Some(2)).len(), 2);
    assert_eq!(find_matches("a a a", "a", none, Some(0)).len(), 0);
    assert_eq!(find_matches("a a a", "a", none, None).len(), 3);
}

#[test]
fn diacritics_map() {
    let f = fold_diacritics_with_map(&format!("Ż{DECOMPOSED_A}"));
    assert_eq!(f.text, "Za");
    assert_eq!(f.to_original(1), 2);
    assert_eq!(f.to_original(2), 5);
}

#[test]
fn replace_rows() {
    let rows: Vec<(&str, String, &str, &str, String)> = vec![
        (
            "CRLF kept",
            "żółw\r\nŻÓŁW\r\n".into(),
            "zolw",
            "kot",
            "kot\r\nkot\r\n".into(),
        ),
        ("lone CR kept", "a\ra\n".into(), "a", "b", "b\rb\n".into()),
        (
            "BOM kept",
            format!("{BOM}żółw\n"),
            "zolw",
            "kot",
            format!("{BOM}kot\n"),
        ),
        ("no final line break", "x a".into(), "a", "ą", "x ą".into()),
        ("empty replacement", "a b a".into(), "a", "", " b ".into()),
        ("longer replacement", "a".into(), "a", "😀😀", "😀😀".into()),
        (
            "decomposed goes whole",
            format!("{DECOMPOSED_A} b"),
            "a",
            "x",
            "x b".into(),
        ),
        ("nothing found", "a\r\n".into(), "z", "x", "a\r\n".into()),
    ];
    for (name, text, query, by, result) in rows {
        let ranges = find_matches(&text, query, FindOptions::default(), None);
        assert_eq!(replace_matches(&text, &ranges, by), result, "{name}");
    }
}

#[test]
fn replace_skips_bad_ranges() {
    assert_eq!(replace_matches("abcd", &[2..3, 0..1, 9..10], "x"), "abxd");
    assert_eq!(replace_matches("abcd", &[0..2, 1..3], "x"), "xcd");
    // (Not a character boundary: skipped rather than cutting a letter.)
    assert_eq!(replace_matches("żółw", &[1..2, 4..6], "x"), "żóxw");
}
