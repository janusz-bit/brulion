//! Vim's patterns (ported from tests/core/vim/tst_vim_pattern.cpp): what `/` `?` `:s` `:g` find —
//! Vim's "magic" syntax, matched by a Pike VM in time linear in the line, so a pattern from
//! anywhere never hangs the editor; the groups `:s` puts back; what is refused. Positions are UTF-8
//! byte offsets (the C++ rows' UTF-16 ones converted).

use brulion_vim::Pattern;
use std::time::Instant;

/// A match's (start, end), or none.
type Found = Option<(usize, usize)>;
/// (name, pattern, text, a column, what is found)
type Row = (&'static str, &'static str, &'static str, usize, Found);

/// (name, pattern, text, from, (start, end) or no match)
const FIND: &[Row] = &[
    ("plain", "żółw", "Mały żółw je", 0, Some((6, 13))),
    ("from after", "a", "abca", 1, Some((3, 4))),
    ("none", "x", "abc", 0, None),
    ("dot", "ż.w", "żółw żaw", 0, Some((8, 12))),
    ("star greedy", "ab*", "abbbc", 0, Some((0, 4))),
    ("star none", "ab*", "ac", 0, Some((0, 1))),
    ("plus", "b\\+", "abbbc", 0, Some((1, 4))),
    ("plus needs one", "x\\+", "abc", 0, None),
    ("optional =", "colou\\=r", "color", 0, Some((0, 5))),
    ("optional ?", "colou\\?r", "colour", 0, Some((0, 6))),
    ("count exact", "a\\{3}", "aaaa", 0, Some((0, 3))),
    ("count range", "a\\{2,3}", "aaaaa", 0, Some((0, 3))),
    ("count at least", "a\\{2,}", "aaaaa", 0, Some((0, 5))),
    ("count at most", "ba\\{,2}", "baaa", 0, Some((0, 3))),
    ("count lazy", "a\\{-1,}", "aaaa", 0, Some((0, 1))),
    ("star lazy", "a.\\{-}c", "abcbc", 0, Some((0, 3))),
    ("bol", "^ab", "abab", 1, None),
    ("bol at start", "^ab", "abab", 0, Some((0, 2))),
    ("eol", "ab$", "abab", 0, Some((2, 4))),
    ("caret inside is text", "a^b", "xa^b", 0, Some((1, 4))),
    ("dollar inside is text", "a$b", "a$b", 0, Some((0, 3))),
    ("class", "[żź]a", "za źa", 0, Some((3, 6))),
    ("class range", "[0-9]\\+", "rok 2026!", 0, Some((4, 8))),
    ("class negated", "[^ ]\\+", "  słowo ", 0, Some((2, 8))),
    ("class bracket first", "[]a]\\+", "x]a]", 0, Some((1, 4))),
    ("class escaped", "[\\]x]", "a]", 0, Some((1, 2))),
    ("range from ]", "[]-a]", "x^", 0, Some((1, 2))),
    ("digit", "\\d\\+", "strona 42", 0, Some((7, 9))),
    ("not digit", "\\D\\+", "12ab3", 0, Some((2, 4))),
    ("space", "a\\sb", "a\tb", 0, Some((0, 3))),
    ("word chars", "\\w\\+", "--żółw_2--", 0, Some((2, 11))),
    ("not word", "\\W\\+", "ab, cd", 0, Some((2, 4))),
    ("word start", "\\<je", "jeże je", 1, Some((6, 8))),
    ("word end", "że\\>", "jeże może", 0, Some((2, 5))),
    ("whole word", "\\<je\\>", "jeże je", 0, Some((6, 8))),
    (
        "alternation",
        "kot\\|pies",
        "mam psa i kota",
        0,
        Some((10, 13)),
    ),
    ("alternation first wins", "a\\|ab", "ab", 0, Some((0, 1))),
    ("group repeated", "\\(ab\\)\\+", "xababa", 0, Some((1, 5))),
    (
        "non-capturing group",
        "\\%(ab\\)\\{2}",
        "abab",
        0,
        Some((0, 4)),
    ),
    ("\\v classes stay", "\\v[(]+", "a((b", 0, Some((1, 3))),
    ("\\v a class with ]", "\\v[]a]+x", "b]ax", 0, Some((1, 4))),
    ("\\V a negated class", "\\V\\[^a]", "ab", 0, Some((1, 2))),
    (
        "\\V a class by \\[",
        "\\V\\[ab]\\+",
        "xaab",
        0,
        Some((1, 4)),
    ),
    ("\\M star literal", "\\Ma*", "aa a*", 0, Some((3, 5))),
    ("\\v Polish", "\\v(ż|ź)+", "aźżb", 0, Some((1, 5))),
    ("\\%[ all", "fu\\%[nc]", "x func", 0, Some((2, 6))),
    ("\\%[ part", "fu\\%[nc]x", "funx", 0, Some((0, 4))),
    ("\\@= ahead", "a\\(b\\)\\@=", "ac ab", 0, Some((3, 4))),
    ("\\@! not ahead", "a\\(b\\)\\@!", "ab ac", 0, Some((3, 4))),
    ("\\@<= behind", "\\(x\\)\\@<=a", "ya xa", 0, Some((4, 5))),
    (
        "\\@<! not behind",
        "\\(x\\)\\@<!a",
        "xa ya",
        0,
        Some((4, 5)),
    ),
    ("\\& both", "\\w*b\\&a\\w", "ac ab", 0, Some((3, 5))),
    ("\\@= at the end", "a\\($\\)\\@=", "ab a", 0, Some((3, 4))),
    (
        "two lookarounds",
        "\\(a\\)\\@<=b\\(c\\)\\@=",
        "bc abd abc",
        0,
        Some((8, 9)),
    ),
    (
        "\\@<= Polish",
        "\\(ż\\)\\@<=ółw",
        "ółw żółw",
        0,
        Some((8, 13)),
    ),
    ("\\{n\\}", "a\\{2\\}", "aaa", 0, Some((0, 2))),
    (
        "nine groups",
        "\\(a\\)\\(b\\)\\(c\\)\\(d\\)\\(e\\)\\(f\\)\\(g\\)\\(h\\)\\(i\\)",
        "xabcdefghi",
        0,
        Some((1, 10)),
    ),
    ("\\zs", "foo\\zsbar", "foobar", 0, Some((3, 6))),
    ("\\ze", "foo\\zebar", "xfoobar", 0, Some((1, 4))),
    (
        "\\zs in a repeat: the last",
        "\\(a\\zs\\)\\+b",
        "aaab",
        0,
        Some((3, 4)),
    ),
    ("escaped dot", "a\\.b", "axb a.b", 0, Some((4, 7))),
    ("escaped star", "a\\*", "aa*", 0, Some((1, 3))),
    ("escaped bracket", "\\[x\\]", "a[x]", 0, Some((1, 4))),
    ("escaped backslash", "a\\\\b", "a\\b", 0, Some((0, 3))),
    ("slash", "a\\/b", "a/b", 0, Some((0, 3))),
    ("tab", "a\\tb", "a\tb", 0, Some((0, 3))),
    ("smartcase lower", "żółw", "ŻÓŁW", 0, Some((0, 7))),
    ("smartcase upper", "Żółw", "żółw Żółw", 0, Some((8, 15))),
    ("\\c ignores case", "\\cŻÓŁW", "żółw", 0, Some((0, 7))),
    ("\\C keeps case", "\\Cżółw", "ŻÓŁW żółw", 0, Some((8, 15))),
    ("escape not uppercase", "\\S\\+", "  Ab", 0, Some((2, 4))),
    ("\\u keeps its case", "\\c\\u", "aB", 0, Some((1, 2))),
    ("\\l keeps its case", "\\l", "Ab", 0, Some((1, 2))),
    ("a range ignores case", "\\c[A-Z]", "1b", 0, Some((1, 2))),
    ("[\\u] keeps its case", "\\c[\\u]", "aB", 0, Some((1, 2))),
    ("empty match", "x*", "abc", 1, Some((1, 1))),
    ("surrogate pair", "😀.", "a😀b", 0, Some((1, 6))),
    ("lone high surrogate at the end", ".", "a�", 1, Some((1, 4))),
    (
        "a class is no character",
        "[\\d]",
        "\u{0}7",
        0,
        Some((1, 2)),
    ),
    (
        "word start after a letter beyond the BMP",
        "\\<x",
        "𝐀x x",
        0,
        Some((6, 7)),
    ),
    (
        "word end not inside a word",
        "ż\\>",
        "żółw ż",
        0,
        Some((8, 10)),
    ),
];

#[test]
fn find() {
    for &(name, pattern, text, from, want) in FIND {
        let p = Pattern::compile(pattern).unwrap_or_else(|e| panic!("{name}: {e}"));
        let got = p.find(text, from).map(|m| (m.start, m.end));
        assert_eq!(got, want, "{name}");
    }
}

/// (name, pattern, text, before, (start, end) or no match)
const FIND_LAST: &[Row] = &[
    ("last before", "ab", "ab ab ab", 6, Some((3, 5))),
    ("one after another", "aa", "aaa", 3, Some((0, 2))),
    ("none before", "b", "ab", 1, None),
    ("from the end", "\\d\\+", "1 22 333", 8, Some((5, 8))),
    ("bol only at 0", "^a", "aaa", 3, Some((0, 1))),
];

#[test]
fn find_last() {
    for &(name, pattern, text, before, want) in FIND_LAST {
        let p = Pattern::compile(pattern).unwrap();
        assert_eq!(
            p.find_last(text, before).map(|m| (m.start, m.end)),
            want,
            "{name}"
        );
    }
}

/// (name, pattern, text, after (None: before the line), (start, end) or no match)
#[allow(clippy::type_complexity)]
const FIND_AFTER: &[(&str, &str, &str, Option<usize>, Found)] = &[
    (
        "past the match it is in",
        "\\d\\+",
        "ab 12 cd 345",
        Some(3),
        Some((9, 12)),
    ),
    ("the next one", "ab", "ab ab", Some(0), Some((3, 5))),
    ("one after another", "aa", "aaaa", Some(0), Some((2, 4))),
    ("before the first", "b", "ab", None, Some((1, 2))),
    ("none after", "a", "ab", Some(0), None),
    ("an empty one at the end", "$", "abc", Some(2), Some((3, 3))),
    (
        "empty ones a character on",
        "x*",
        "abc",
        Some(0),
        Some((1, 1)),
    ),
];

#[test]
fn find_after() {
    for &(name, pattern, text, after, want) in FIND_AFTER {
        let p = Pattern::compile(pattern).unwrap();
        assert_eq!(
            p.find_after(text, after).map(|m| (m.start, m.end)),
            want,
            "{name}"
        );
    }
}

// The groups `:s` puts back: \0 (the whole match) to \9, an unmatched one empty.
#[test]
fn groups() {
    let p = Pattern::compile("\\(\\w\\+\\) \\(\\w\\+\\)\\( !\\)\\=").unwrap();
    let text = "> żółty ser";
    let m = p.find(text, 0).unwrap();
    assert_eq!(m.text(text, 0), "żółty ser");
    assert_eq!(m.text(text, 1), "żółty");
    assert_eq!(m.text(text, 2), "ser");
    assert_eq!(m.text(text, 3), "");
    assert_eq!(m.text(text, 9), "");
    assert_eq!(m.text(text, 10), "");
    // A repeated group keeps its last round.
    let r = Pattern::compile("\\(\\d\\)\\+").unwrap();
    let last = r.find("x123", 0).unwrap();
    assert_eq!(last.text("x123", 1), "3");
}

#[test]
fn refused() {
    let rows: Vec<(&str, String, &str)> = vec![
        ("unclosed group", "\\(ab".into(), "\\( without \\)"),
        ("stray close", "ab\\)".into(), "\\) without \\("),
        ("unclosed class", "[ab".into(), "[ without ]"),
        ("bad count", "a\\{3,1}".into(), "\\{3,1}"),
        ("count above 1000", "a\\{1001}".into(), "\\{1001}"),
        ("ends in a backslash", "ab\\".into(), "ends in \\"),
        ("class ends in a dash", "[a-".into(), "[ without ]"),
        ("class ends in a backslash", "[\\".into(), "[ without ]"),
        ("range backwards", "[z-a]".into(), "goes back"),
        ("unclosed count", "a\\{3".into(), "\\{ without }"),
        (
            "too many groups",
            "\\(a\\)".repeat(10),
            "more than 9 groups",
        ),
        ("nothing to repeat", "\\+a".into(), "nothing to repeat"),
        (
            "\\z of another letter",
            "a\\zxb".into(),
            "not supported: \\zx",
        ),
        ("\\zs repeated", "a\\zs*".into(), "nothing to repeat"),
        ("unknown escape", "\\%d123".into(), "not supported: \\%d"),
        (
            "a repeat of a repeat",
            "a\\+\\+".into(),
            "a repeat of a repeat",
        ),
        ("an unknown letter", "a\\qb".into(), "not supported: \\q"),
        ("a line break", "a\\nb".into(), "not supported: \\n"),
        ("\\_ items", "a\\_sb".into(), "not supported: \\_"),
        ("\\@> atomic", "a\\(b\\)\\@>".into(), "not supported: \\@>"),
        ("\\@ alone", "\\@=a".into(), "nothing to repeat"),
        (
            "a look in a look",
            "a\\(b\\(c\\)\\@=\\)\\@=".into(),
            "not supported: a look inside a look",
        ),
        ("\\%[ empty", "a\\%[]".into(), "\\%[] is empty"),
        ("\\%[ without ]", "a\\%[bc".into(), "\\%[ without ]"),
        ("\\v a class not closed", "\\va[".into(), "[ without ]"),
        ("too long", "a".repeat(1001), "longer than 1000"),
        (
            "too large",
            "\\(\\(a\\{255}\\)\\{255}\\)".into(),
            "too large",
        ),
    ];
    for (name, pattern, error) in rows {
        match Pattern::compile(&pattern) {
            Ok(_) => panic!("{name}: compiled"),
            Err(why) => assert!(why.contains(error), "{name}: {why}"),
        }
    }
}

// A pattern from anywhere never hangs the editor: what makes backtracking engines take
// exponential time takes the Pike VM a time linear in the line.
#[test]
fn hostile_patterns_are_linear() {
    let text = "a".repeat(20000);
    for pattern in [
        "\\(a*\\)*b",
        "\\(a\\|aa\\)*b",
        "\\(a\\{1,10}\\)\\{1,10}b",
        "\\(a*b\\)\\@=a",
        "\\(a*b\\)\\@<=a",
        "a*b\\&a",
    ] {
        let p = Pattern::compile(pattern).unwrap();
        let timer = Instant::now();
        assert!(p.find(&text, 0).is_none(), "{pattern}");
        // (a debug build: a generous limit, as BRULION_TEST_SLOWDOWN gives the C++ one)
        let ms = timer.elapsed().as_millis();
        assert!(ms < 20000, "{pattern}: {ms} ms");
    }
}
