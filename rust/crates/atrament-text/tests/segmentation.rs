//! tst_atrament_text_segmentation ported: grapheme clusters, word movement, line break
//! opportunities. The rows keep the C++ test's UTF-16 offsets, turned into byte offsets by
//! `b()`; the rows with lone surrogates are left out (a `&str` cannot hold one).

use atrament_text::segmentation::grapheme_boundaries;
use atrament_text::*;

/// The byte offset of UTF-16 offset `u` (inside a surrogate pair: inside the character's bytes).
fn b(text: &str, u: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units == u {
            return i;
        }
        if units + c.len_utf16() > u {
            return i + 2; // between the halves of a surrogate pair
        }
        units += c.len_utf16();
    }
    text.len()
}

fn bs(text: &str, us: &[usize]) -> Vec<usize> {
    us.iter().map(|&u| b(text, u)).collect()
}

fn boundaries_forward(text: &str) -> Vec<usize> {
    let mut out = vec![0];
    let mut b = 0;
    while b < text.len() {
        let next = next_grapheme_boundary(text, b);
        assert!(next > b, "no progress at {b}");
        out.push(next);
        b = next;
    }
    out
}

fn boundaries_backward(text: &str) -> Vec<usize> {
    let mut out = vec![text.len()];
    let mut b = text.len();
    while b > 0 {
        let previous = previous_grapheme_boundary(text, b);
        assert!(previous < b, "no progress at {b}");
        out.insert(0, previous);
        b = previous;
    }
    out
}

/// The text with "|" at every allowed break and "‖" at every mandatory one (but the last).
fn marked_breaks(text: &str) -> String {
    let breaks = line_breaks(text);
    let mut out = String::new();
    for (i, c) in text.char_indices() {
        if i > 0 {
            match breaks[i] {
                BreakKind::Allowed => out.push('|'),
                BreakKind::Mandatory => out.push('‖'),
                BreakKind::None => {}
            }
        }
        out.push(c);
    }
    out
}

#[test]
fn read_chars() {
    let text = "ą😀x";
    let mut i = 0;
    assert_eq!(read_char(text, &mut i), Some('ą'));
    assert_eq!(i, 2);
    assert_eq!(read_char(text, &mut i), Some('😀'));
    assert_eq!(i, 6);
    assert_eq!(read_char(text, &mut i), Some('x'));
    assert_eq!(read_char(text, &mut i), None); // at the end: nothing, no move
    assert_eq!(i, 7);
    let mut inside = 3; // inside 😀's bytes: the character it is in
    assert_eq!(read_char(text, &mut inside), Some('😀'));
    assert_eq!(inside, 6);
    let mut past = 99;
    assert_eq!(read_char(text, &mut past), None);
    assert_eq!(past, 7);
}

#[test]
fn graphemes() {
    let rows: &[(&str, &str, &[usize])] = &[
        ("plain Polish", "Zażółć", &[0, 1, 2, 3, 4, 5, 6]),
        ("é precomposed", "é", &[0, 1]),
        ("é decomposed", "e\u{301}", &[0, 2]),
        ("ą precomposed", "ąx", &[0, 1, 2]),
        ("ą decomposed", "a\u{328}x", &[0, 2, 3]),
        ("Ą with two marks", "A\u{328}\u{301}b", &[0, 3, 4]),
        ("CR LF", "a\r\nb", &[0, 1, 3, 4]),
        ("CR CR LF", "\r\r\n", &[0, 1, 3]),
        ("LF CR", "\n\r", &[0, 1, 2]),
        ("mark after LF", "\n\u{301}", &[0, 1, 2]),
        ("skin tone", "👍🏽!", &[0, 4, 5]),
        ("ZWJ family", "👨\u{200D}👩\u{200D}👧x", &[0, 8, 9]),
        ("ZWJ after a letter", "a\u{200D}b", &[0, 2, 3]),
        ("ZWJ then a letter after emoji", "👨\u{200D}b", &[0, 3, 4]),
        ("flag", "🇵🇱", &[0, 4]),
        ("two flags", "🇵🇱🇩🇪", &[0, 4, 8]),
        ("three indicators", "🇵🇱🇩", &[0, 4, 6]),
        ("indicators after a letter", "a🇵🇱🇩🇪", &[0, 1, 5, 9]),
        ("keycap", "1\u{FE0F}\u{20E3} 2", &[0, 3, 4, 5]),
        ("heart VS16", "❤\u{FE0F}", &[0, 2]),
        (
            "tag sequence",
            "🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}a",
            &[0, 14, 15],
        ),
        ("Hangul syllables", "한글", &[0, 1, 2]),
        (
            "Hangul jamo",
            "\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}",
            &[0, 3, 5],
        ),
        ("LVT + T", "한\u{11AB}a", &[0, 2, 3]), // 한 is LVT: GB8
        ("LV syllable + T", "하\u{11AB}", &[0, 2]), // 하 is LV
        ("Devanagari spacing mark", "कि", &[0, 2]),
        ("prepend", "\u{600}١", &[0, 2]),
        ("replacement character", "a�b", &[0, 1, 2, 3]),
        ("empty", "", &[0]),
    ];
    for &(name, text, boundaries) in rows {
        let boundaries = bs(text, boundaries);
        assert_eq!(boundaries_forward(text), boundaries, "{name}");
        assert_eq!(boundaries_backward(text), boundaries, "{name}");
        let mut all = Vec::new();
        grapheme_boundaries(text, &mut all);
        assert_eq!(all, boundaries, "{name}");
        for i in 0..=text.len() {
            // Never inside a character's bytes.
            assert_eq!(
                is_grapheme_boundary(text, i),
                boundaries.contains(&i),
                "{name} at {i}"
            );
        }
    }
}

#[test]
fn grapheme_inside_cluster() {
    // x, the family (1..9), a + ogonek + acute (9..12), y — in UTF-16 units.
    let text = "x👨\u{200D}👩\u{200D}👧ą\u{301}y";
    for inside in b(text, 1) + 1..b(text, 9) {
        assert_eq!(next_grapheme_boundary(text, inside), b(text, 9));
        assert_eq!(previous_grapheme_boundary(text, inside), b(text, 1));
    }
    assert_eq!(next_grapheme_boundary(text, b(text, 9)), b(text, 11));
    assert_eq!(next_grapheme_boundary(text, b(text, 10)), b(text, 11));
    assert_eq!(next_grapheme_boundary(text, b(text, 10) + 1), b(text, 11)); // inside ̀'s bytes
    assert_eq!(previous_grapheme_boundary(text, b(text, 10)), b(text, 9));
    assert_eq!(previous_grapheme_boundary(text, b(text, 11)), b(text, 9));
    assert_eq!(next_grapheme_boundary(text, b(text, 11)), b(text, 12));
}

#[test]
fn grapheme_out_of_range() {
    let text = "ab";
    assert_eq!(next_grapheme_boundary(text, 7), 2);
    assert_eq!(previous_grapheme_boundary(text, 0), 0);
    assert_eq!(previous_grapheme_boundary(text, 9), 1);
    assert!(is_grapheme_boundary(text, 0));
    assert!(is_grapheme_boundary(text, 2));
    assert!(!is_grapheme_boundary(text, 3));
    assert_eq!(next_grapheme_boundary("", 0), 0);
    assert_eq!(previous_grapheme_boundary("", 0), 0);
    // Many regional indicators: pairs counted from the start, wherever the search begins.
    let flags = "\u{1F1F5}".repeat(9);
    assert_eq!(
        previous_grapheme_boundary(&flags, flags.len()),
        b(&flags, 16)
    );
    assert_eq!(next_grapheme_boundary(&flags, b(&flags, 13)), b(&flags, 16));
    assert_eq!(
        previous_grapheme_boundary(&flags, b(&flags, 13)),
        b(&flags, 12)
    );
}

#[test]
fn next_word_ends() {
    let rows: &[(&str, &str, &[usize])] = &[
        ("Polish", "Zażółć gęślą jaźń", &[6, 12, 17]),
        ("apostrophe", "don't stop", &[5, 10]),
        ("typographic apostrophe", "don’t", &[5]),
        ("decimal point", "3.14 i 1,5", &[4, 6, 10]),
        ("thousands", "10.000 zł", &[6, 9]),
        ("comma between letters", "a,b", &[1, 2, 3]),
        ("punctuation", "Tak, nie!", &[3, 4, 8, 9]),
        ("dots", "e.g. ...", &[3, 4, 6, 7, 8]),
        ("spaces", "  a   b  ", &[3, 7, 9]),
        ("letters and digits", "abc123 x2", &[6, 9]),
        ("underscore", "snake_case", &[10]),
        ("combining mark", "za\u{328}b c", &[4, 6]),
        ("emoji", "ab👍cd", &[2, 4, 6]),
        ("ZWJ emoji", "👨\u{200D}👩\u{200D}👧 ok", &[8, 11]),
        ("ideographs", "日本語", &[1, 2, 3]),
        ("trailing apostrophe", "ludzie' x", &[6, 7, 9]),
        ("line break", "raz\ndwa", &[3, 7]),
        ("NBSP", "a\u{A0}b", &[1, 3]),
    ];
    for &(name, text, ends) in rows {
        let mut got = Vec::new();
        let mut o = 0;
        while o < text.len() {
            let next = next_word_end(text, o);
            assert!(next > o, "{name}");
            got.push(next);
            o = next;
        }
        assert_eq!(got, bs(text, ends), "{name}");
    }
}

#[test]
fn previous_word_starts() {
    let rows: &[(&str, &str, &[usize])] = &[
        ("Polish", "Zażółć gęślą jaźń", &[13, 7, 0]),
        ("apostrophe", "don't stop", &[6, 0]),
        ("decimal point", "3.14 i 1,5", &[7, 5, 0]),
        ("punctuation", "Tak, nie!", &[8, 5, 3, 0]),
        ("spaces", "  a   b  ", &[6, 2, 0]),
        ("emoji", "ab👍cd", &[4, 2, 0]),
        ("ideographs", "日本語", &[2, 1, 0]),
    ];
    for &(name, text, starts) in rows {
        let mut got = Vec::new();
        let mut o = text.len();
        while o > 0 {
            let previous = previous_word_start(text, o);
            assert!(previous < o, "{name}");
            got.push(previous);
            o = previous;
        }
        assert_eq!(got, bs(text, starts), "{name}");
    }
    // From inside a word: its start.
    let t = "Zażółć gęślą jaźń";
    assert_eq!(previous_word_start(t, b(t, 10)), b(t, 7));
    assert_eq!(next_word_end(t, b(t, 9)), b(t, 12));
}

#[test]
fn words_at() {
    let polish = "Zażółć gęślą jaźń";
    let rows: &[(&str, &str, usize, usize, usize)] = &[
        ("first word", polish, 2, 0, 6),
        ("at a word's start", polish, 7, 7, 12),
        ("just after a word", polish, 6, 0, 6),
        ("at the end", polish, 17, 13, 17),
        ("space run", "a   b", 2, 1, 4),
        ("apostrophe", "don't stop", 3, 0, 5),
        ("number", "x 1,5 y", 3, 2, 5),
        ("punctuation alone", "a ! b", 2, 2, 3),
        ("after punctuation", "Tak, nie", 4, 4, 5),
        ("emoji", "ab👍cd", 2, 2, 4),
        ("inside a surrogate pair", "ab👍cd", 3, 2, 4),
        ("combining mark", "za\u{328}b c", 2, 0, 4),
    ];
    for &(name, text, offset, start, end) in rows {
        assert_eq!(
            word_at(text, b(text, offset)),
            b(text, start)..b(text, end),
            "{name}"
        );
    }
    // Inside a two-byte letter's bytes: its word.
    assert_eq!(word_at(polish, 3), 0..b(polish, 6));
}

#[test]
fn words_on_empty_and_out_of_range() {
    assert_eq!(word_at("", 0), 0..0);
    assert_eq!(word_at("", 3), 0..0);
    assert_eq!(next_word_end("", 0), 0);
    assert_eq!(previous_word_start("", 5), 0);
    assert_eq!(next_word_end("abc def", 100), 7);
    assert_eq!(previous_word_start("abc def", 100), 4);
    assert_eq!(previous_word_start("   ", 3), 0);
    assert_eq!(next_word_end("   ", 0), 3);
    assert_eq!(word_at("abc", 99), 0..3);
}

#[test]
fn breaks() {
    let rows: &[(&str, &str, &str)] = &[
        ("spaces", "Zażółć gęślą jaźń", "Zażółć |gęślą |jaźń"),
        ("space run", "a   b", "a   |b"),
        ("leading spaces", "  a", "  |a"),
        ("tab", "a\tb", "a\t|b"),
        (
            "hyphen between letters",
            "biało-czerwony",
            "biało-|czerwony",
        ),
        ("en dash between letters", "Kraków–Gdańsk", "Kraków–|Gdańsk"),
        ("hyphen between digits", "2-3", "2-3"),
        ("hyphen before a digit", "a-3", "a-3"),
        ("hyphen after a space", "a -b", "a |-b"),
        ("double hyphen", "a--b", "a--b"),
        ("dash between spaces", "tak – nie", "tak |– |nie"),
        ("em dash", "a—b", "a|—|b"),
        ("slash", "and/or", "and/|or"),
        ("fraction", "1/2", "1/2"),
        ("URL", "a.pl/x/y", "a.pl/|x/|y"),
        ("double slash", "a//b", "a//|b"),
        ("ideographs", "日本語", "日|本|語"),
        ("CJK closing punctuation", "日本。語", "日|本。|語"),
        ("CJK brackets", "（日本）語", "（日|本）|語"),
        ("small kana", "きゃく", "きゃ|く"),
        ("ideograph and Latin", "a日b", "a|日|b"),
        ("emoji between spaces", "x 😀 y", "x |😀 |y"),
        ("emoji between letters", "a😀b", "a|😀|b"),
        ("emoji with skin tone", "a👍🏽b", "a|👍🏽|b"),
        ("flags", "🇵🇱🇩🇪", "🇵🇱|🇩🇪"),
        ("closing punctuation", "word.", "word."),
        ("closing after space", "Bonjour !", "Bonjour !"),
        ("brackets", "(a b) c", "(a |b) |c"),
        ("opening then space", "( a", "( a"),
        ("Polish quotes", "„Cytat” – tak", "„Cytat” |– |tak"),
        ("guillemets", "«a» b", "«a» |b"),
        ("ASCII quotes", "x \"a\"b", "x |\"a\"b"),
        ("numbers", "1,5 i 10.000", "1,5 |i |10.000"),
        ("no break after a comma", "a,b", "a,b"),
        ("question", "co? nie!", "co? |nie!"),
        ("NBSP", "10\u{A0}zł", "10\u{A0}zł"),
        ("NBSP after space", "a \u{A0}b", "a |\u{A0}b"),
        ("figure space", "1\u{2007}0", "1\u{2007}0"),
        ("narrow NBSP", "a\u{202F}b", "a\u{202F}b"),
        ("word joiner", "a\u{2060}b c", "a\u{2060}b |c"),
        ("zero width space", "a\u{200B}b", "a\u{200B}|b"),
        ("soft hyphen", "kon\u{AD}stan", "kon\u{AD}|stan"),
        ("LF", "a\nb", "a\n‖b"),
        ("CR LF", "a\r\nb", "a\r\n‖b"),
        ("CR", "a\rb", "a\r‖b"),
        ("line separator", "a\u{2028}b", "a\u{2028}‖b"),
        ("paragraph separator", "a\u{2029}b", "a\u{2029}‖b"),
        ("space before LF", "a \nb", "a \n‖b"),
        ("double LF", "a\n\nb", "a\n‖\n‖b"),
        ("combining mark", "za\u{328} b", "za\u{328} |b"),
    ];
    for &(name, text, marked) in rows {
        assert_eq!(marked_breaks(text), marked, "{name}");
    }
}

#[test]
fn breaks_invariants() {
    for text in [
        "",
        "a",
        "Zażółć gęślą jaźń, ĄĆĘŁŃÓŚŹŻ — 1,5 zł/kg",
        "👨\u{200D}👩\u{200D}👧 🇵🇱 1\u{FE0F}\u{20E3} 👍🏽",
        "\u{FFFD} \u{FFFD}",
        "abc\n",
    ] {
        let breaks = line_breaks(text);
        assert_eq!(breaks.len(), text.len() + 1);
        assert_eq!(*breaks.last().unwrap(), BreakKind::Mandatory);
        if !text.is_empty() {
            assert_eq!(breaks[0], BreakKind::None);
        }
        for (i, &kind) in breaks.iter().enumerate().take(text.len()).skip(1) {
            if kind != BreakKind::None {
                assert!(is_grapheme_boundary(text, i), "{text:?} at {i}");
            }
        }
    }
}
