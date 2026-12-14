//! Property tests of tokens, block properties, clozes, encrypted fragments and journal paths: no
//! input — Polish, emoji, combining marks, token emoji, `\r\n` / `\r`, malformed syntax — makes
//! them panic or return a range off a character boundary; edits keep the untouched bytes and line
//! endings; written journal paths read back.

use brulion_dates::{Date, QtLocale};
use brulion_markdown::tokens::remove_ranges;
use brulion_markdown::*;
use proptest::prelude::*;

/// Pieces of note text around the tokens' syntax.
const PIECES: &[&str] = &[
    "📅",
    "📆",
    "🗓️",
    "⏳",
    "⌛",
    "🛫",
    "➕",
    "✅",
    "❌",
    "🔁",
    "⏰",
    "⏰!",
    "⏰\u{fe0f}!",
    "🆔",
    "⛔",
    "🏁",
    "🔺",
    "⏫",
    "🔼",
    "🔽",
    "⏬",
    "(@",
    ")",
    "(",
    "[#A]",
    "[#C]",
    "[#",
    "SCHEDULED:",
    "DEADLINE:",
    "<",
    ">",
    "^",
    "^abc-1",
    "#",
    "#tag",
    "%%",
    "`",
    "2026-10-15",
    "2026-02-30",
    "2026-1-5",
    "10:00",
    "9:30",
    "25:00",
    "T07:05",
    "-",
    "--",
    ".+1w",
    "++2d",
    "+3m",
    "every week",
    "co tydzień",
    ",",
    "abc",
    "x1",
    "żółw",
    "ąćęłńóśźż",
    "Zażółć gęślą jaźń",
    "😀",
    "👍🏽",
    "e\u{301}",
    "\u{301}",
    "\u{328}",
    "🔐",
    "🔐γ ",
    "%%🔐γ ",
    "💡",
    " 🔐",
    " 🔐%%",
    "{{",
    "}}",
    "{{c1::",
    "{{cloze ",
    "::",
    "0",
    "12",
    "\n",
    "\r\n",
    "\r",
    "\t",
    " ",
    " ",
    "  ",
    "\u{a0}",
    "\u{3000}",
    "- ",
    "k:: ",
    "Key::",
    "\u{feff}",
];

fn note_text() -> impl Strategy<Value = String> {
    proptest::collection::vec(proptest::sample::select(PIECES), 0..24).prop_map(|v| v.concat())
}

/// Random characters too (any scalar value), mixed with the pieces.
fn wild_text() -> impl Strategy<Value = String> {
    prop_oneof![
        note_text(),
        any::<String>(),
        (note_text(), any::<String>(), note_text()).prop_map(|(a, b, c)| a + &b + &c),
    ]
}

fn on_boundary(s: &str, i: usize) -> bool {
    i <= s.len() && s.is_char_boundary(i)
}

/// A line of the property block: list items, properties, children, noise.
fn block_line() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("  k:: 1".to_string()),
        Just("  Key:: x".to_string()),
        Just("  ilość:: 3".to_string()),
        Just("key:: v".to_string()),
        Just("  - dziecko".to_string()),
        Just("12. b".to_string()),
        Just("\t- tab".to_string()),
        Just("a:::b".to_string()),
        Just(String::new()),
        note_text().prop_map(|t| t.replace(['\n', '\r'], "")),
    ]
}

fn eol() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(&["\n", "\r\n", "\r"][..])
}

fn block_content() -> impl Strategy<Value = String> {
    (
        proptest::collection::vec((block_line(), eol()), 0..6),
        proptest::option::of(eol()),
    )
        .prop_map(|(lines, last)| {
            let mut s = String::from("- zadanie żółw");
            for (text, e) in lines {
                s.push_str(e);
                s.push_str(&text);
            }
            if let Some(e) = last {
                s.push_str(e);
            }
            s
        })
}

const VERSIONS: &[EncryptedVersion] = &[
    EncryptedVersion::Gamma,
    EncryptedVersion::Beta,
    EncryptedVersion::Alpha,
    EncryptedVersion::Obsolete,
];

fn any_date() -> impl Strategy<Value = Date> {
    (1i16..=9999, 1i8..=12, 1i8..=31)
        .prop_filter_map("a real day", |(y, m, d)| Date::new(y, m, d).ok())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn find_tokens_ranges_are_sound(s in wild_text()) {
        let mut last = 0;
        for t in find_tokens(&s) {
            prop_assert!(t.from >= last && t.from < t.to, "{t:?}");
            prop_assert!(on_boundary(&s, t.from) && on_boundary(&s, t.to), "{t:?}");
            if let (Some(f), Some(e)) = (t.value_from, t.value_to) {
                prop_assert!(t.from <= f && f <= e && e <= t.to, "{t:?}");
                prop_assert!(on_boundary(&s, f) && on_boundary(&s, e), "{t:?}");
            }
            prop_assert_eq!(t.has_date(), t.date.is_some());
            last = t.to;
        }
    }

    #[test]
    fn strip_tokens_never_panics(s in wild_text()) {
        let out = strip_tokens(&s);
        prop_assert!(out.len() <= s.len());
        prop_assert_eq!(out.trim(), out.as_str());
    }

    #[test]
    fn remove_ranges_never_panics(
        s in wild_text(),
        ranges in proptest::collection::vec((0usize..200, 0usize..200), 0..6),
    ) {
        let out = remove_ranges(&s, ranges.clone());
        prop_assert!(out.len() <= s.len());
        if ranges.is_empty() {
            prop_assert_eq!(out, s);
        }
    }

    #[test]
    fn single_line_helpers_never_panic(s in wild_text()) {
        if let Some(m) = block_id_at_end(&s) {
            prop_assert!(m.from <= m.to && on_boundary(&s, m.from) && m.to == s.len());
            prop_assert!(is_valid_block_id(&m.id));
        }
        let id = standalone_block_id(&s);
        prop_assert!(id.is_empty() || is_valid_block_id(id));
        let _ = parse_logseq_timestamp(&s);
    }

    #[test]
    fn find_clozes_ranges_are_sound(s in wild_text()) {
        let mut last = 0;
        for c in find_clozes(&s) {
            prop_assert!(last <= c.from && c.from + 2 <= c.text_from && c.text_from < c.text_to);
            prop_assert!(c.text_to + 2 <= c.to && c.to <= s.len());
            prop_assert!(on_boundary(&s, c.text_from) && on_boundary(&s, c.text_to));
            if let Some((f, t)) = c.hint {
                prop_assert!(c.text_to + 2 == f && f <= t && t + 2 == c.to && c.number > 0);
            }
            prop_assert!(!s[c.text_from..c.text_to].trim().is_empty());
            last = c.to;
        }
    }

    #[test]
    fn encrypted_fragments_never_panic(s in wild_text()) {
        let spans = find_encrypted_fragments(&s);
        let mut last = 0;
        for e in &spans {
            prop_assert!(last <= e.from && e.from < e.payload_from && e.payload_from <= e.payload_to);
            prop_assert!(e.payload_to < e.to && e.to <= s.len());
            prop_assert!(on_boundary(&s, e.from) && on_boundary(&s, e.to));
            let again = encrypted_fragment_at(&s, e.from, e.to);
            prop_assert_eq!(again.as_ref(), Some(e));
            last = e.to;
        }
        let masked = mask_encrypted_fragments(&s);
        prop_assert_eq!(masked.len(), s.len());
        prop_assert_eq!(
            masked.bytes().filter(|&b| b == b'\n' || b == b'\r').count(),
            s.bytes().filter(|&b| b == b'\n' || b == b'\r').count()
        );
        let _ = replace_encrypted_fragments(&s, "🔒");
        let _ = is_valid_encrypted_hint(&s);
        let _ = is_encrypted_note_path(&s);
        for from in [0, s.len() / 2] {
            let _ = encrypted_fragment_at(&s, from, s.len());
        }
    }

    #[test]
    fn written_fragments_read_back(
        hint in note_text().prop_map(|t| t.replace(['🔐', '💡', '\n', '\r'], "")),
        payload in "[A-Za-z0-9+/]{64,120}={0,2}",
        hidden in any::<bool>(),
        version in proptest::sample::select(VERSIONS),
        before in note_text().prop_map(|t| t.replace('🔐', "")),
    ) {
        prop_assert!(is_valid_encrypted_hint(&hint));
        let fragment = encrypted_fragment_text(version, hidden, &hint, &payload);
        let text = format!("{before}{fragment}");
        let spans = find_encrypted_fragments(&text);
        prop_assert_eq!(spans.len(), 1, "{}", text);
        // A `%%` the text ends with before a visible fragment makes it a hidden one.
        if !before.ends_with("%%") {
            prop_assert_eq!(spans[0].from, before.len());
            prop_assert_eq!(spans[0].hidden, hidden);
        }
        prop_assert_eq!(spans[0].version, version);
        prop_assert_eq!(&spans[0].hint, &hint);
        prop_assert_eq!(&text[spans[0].payload_from..spans[0].payload_to], payload.as_str());
    }

    #[test]
    fn set_block_property_keeps_other_bytes(
        content in block_content(),
        own_end in 0usize..8,
        key in proptest::sample::select(&["k", "key", "Key", "ilość", "a-b_c", "zły klucz", ""][..]),
        value in proptest::sample::select(&["v", " v ", "", "  ", "żółw", "a:: b", "x\ny"][..]),
    ) {
        let Some(out) = set_block_property(&content, 0, own_end, key, value) else {
            prop_assert!(key.is_empty() || key.contains(' ') || value.contains('\n'));
            return Ok(());
        };
        let before = brulion_text::split_lines(&content);
        let after = brulion_text::split_lines(&out);
        // The block's first line keeps its text, and the bytes after the block stay as they were
        // at the end.
        prop_assert_eq!(before[0].text, after[0].text);
        let end = own_end.min(before.len() - 1);
        if end + 1 < before.len() {
            let tail = &content[before[end + 1].start..];
            prop_assert!(out.ends_with(tail), "{:?} lost the tail {:?}", out, tail);
            // ... and read back as the same lines: no line ending left next to the block joins
            // another (a lone "\r" before an empty line ending in "\n" would read as one "\r\n").
            let tail_lines = before.len() - end - 1;
            prop_assert!(after.len() >= tail_lines, "{:?}", out);
            let texts = |ls: &[brulion_text::Line<'_>]| {
                ls.iter().map(|l| (l.text.to_string(), l.eol)).collect::<Vec<_>>()
            };
            prop_assert_eq!(
                texts(&after[after.len() - tail_lines..]),
                texts(&before[end + 1..]),
                "{:?} -> {:?}",
                content,
                out
            );
        }
        // Only property lines come and go or change: every other line keeps its text and its
        // place when the result is read again (no two lines read back as one).
        let others = |ls: &[brulion_text::Line<'_>]| {
            ls.iter()
                .map(|l| l.text.to_string())
                .filter(|t| !t.contains("::"))
                .collect::<Vec<_>>()
        };
        prop_assert_eq!(others(&after), others(&before), "{:?} -> {:?}", content, out);
        // Only line endings the text already used (or "\n" when it had none).
        let used: Vec<_> = before.iter().map(|l| l.eol).filter(|e| !e.is_none()).collect();
        for l in &after {
            prop_assert!(
                l.eol.is_none()
                    || used.contains(&l.eol)
                    || (used.is_empty() && l.eol.as_str() == "\n")
            );
        }
        // What was set reads back, and setting it again changes nothing.
        let whole = usize::MAX;
        let once = set_block_property(&content, 0, whole, key, value).unwrap();
        prop_assert_eq!(set_block_property(&once, 0, whole, key, value).unwrap(), once.clone());
        let read = block_property_text(&once, 0, whole, key);
        if value.trim().is_empty() {
            prop_assert_eq!(read, None);
        } else {
            prop_assert_eq!(read.as_deref(), Some(value.trim()));
        }
    }

    #[test]
    fn block_property_text_never_panics(s in wild_text(), line in 0usize..4, end in 0usize..6, key in wild_text()) {
        let _ = block_property_text(&s, line, end, &key);
        let _ = set_block_property(&s, line, end, "k", "v");
        let _ = is_block_property_key(&key);
    }

    #[test]
    fn journal_paths_read_back(
        d in any_date(),
        format in proptest::sample::select(&[
            "yyyy-MM-dd", "yyyy_MM_dd", "dd.MM.yyyy", "yyyy/MM/dd", "MMM d, yyyy", "d MMMM yyyy",
            "yyyy/MM/yyyy-MM-dd", "yyyy/MM-MMMM/yyyy-MM-dd-dddd", "yyyy/yyyy-MM-dd dddd", "MM-dd", "",
        ][..]),
        folder in proptest::sample::select(&["journals", "Dziennik/", "", "Żółw/dni"][..]),
        polish in any::<bool>(),
    ) {
        let config = VaultConfig {
            journal_file_format: format.to_string(),
            journals_folder: folder.to_string(),
            ..VaultConfig::default()
        };
        let locale = if polish { QtLocale::Polish } else { QtLocale::C };
        let path = journal_path_for_date(d, &config, locale);
        prop_assert_eq!(journal_date_from_path(&path, &config), Some(d), "{}", path);
    }

    #[test]
    fn journal_dates_never_panic(s in wild_text(), format in note_text()) {
        let config = VaultConfig { journal_file_format: format, ..VaultConfig::default() };
        let _ = journal_date_from_path(&s, &config);
        let _ = journal_date_from_link_target(&s, &config);
    }
}

/// Removing `key:: v` between a lone "\r" ending and an empty line ending in "\n": the line before
/// takes over the removed line's "\n", so the empty line stays a line of its own (writing the
/// lone "\r" before the empty line's "\n" would read back as one "\r\n" ending, one line fewer).
#[test]
fn removed_line_between_cr_and_empty_line_keeps_them_apart() {
    let content = "- zadanie żółw\rkey:: v\n\n  k:: 1";
    let out = set_block_property(content, 0, 1, "key", "").unwrap();
    assert_eq!(out, "- zadanie żółw\n\n  k:: 1");
    assert_eq!(
        brulion_text::split_lines(&out).len(),
        brulion_text::split_lines(content).len() - 1
    );
}

/// CI's `set_block_property_keeps_other_bytes` case: the property line follows an empty line
/// ending in a lone "\r". The line before taking over the removed line's "\n" must not leave the
/// first line's lone "\r" before that empty "\n" line (one "\r\n" when read again): every line
/// stays a line of its own, and no line ending is made that the text did not use.
#[test]
fn removed_line_after_empty_lone_cr_line_keeps_lines_apart() {
    let content = "- zadanie żółw\r\r  ilość:: 3\n\n";
    let out = set_block_property(content, 0, 2, "ilość", "").unwrap();
    assert_eq!(out, "- zadanie żółw\n\n\n");
    let before = brulion_text::split_lines(content);
    let after = brulion_text::split_lines(&out);
    assert_eq!(after.len(), before.len() - 1);
    assert!(after.iter().all(|l| l.text != "  ilość:: 3"));
    assert_eq!(set_block_property(&out, 0, 2, "ilość", "").unwrap(), out);
}
