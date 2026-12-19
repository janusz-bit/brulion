//! `tst_index_internals.cpp`: the index's internal helpers — name collation, excerpts, edit
//! distance, name ranking, link targets, the compact path sets of the lookup maps — the derived
//! lists patched instead of built again, and the change log (`changes_since`).
//!
//! Random inputs come from `common::compare::Rng` (the C++'s `QRandomGenerator` gives others); a
//! lone surrogate of the C++'s random names is U+FFFD here (it cannot reach Rust). Positions are
//! byte offsets, lengths of excerpts UTF-16 units as in the C++.

#![allow(clippy::type_complexity, clippy::needless_late_init)]

mod common;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use brulion_index::access::{build_count, link_keys};
use brulion_index::resolve::*;
use brulion_index::smallsets::{PathCounts, PathRc, PathSet, SMALL_LIMIT};
use brulion_index::suggest::*;
use brulion_index::textutil::*;
use brulion_index::*;
use brulion_text::fold_key;
use brulion_util::paths;
use brulion_util::unicode::{to_lower, to_upper};
use common::compare::Rng;

fn u16s(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn from16(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

fn p(s: &str) -> PathRc {
    Arc::from(s)
}

// ---- the reference ranking (rankName() before it visited the name's words as views) ------------

fn ref_find(hay: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.len() > hay.len() {
        return None;
    }
    (from..=hay.len() - needle.len()).find(|&i| hay[i..].starts_with(needle))
}

fn ref_subsequence_span(name: &[u16], q: &[u16]) -> Option<usize> {
    let (mut start, mut j) = (0, 0);
    for (i, &c) in name.iter().enumerate() {
        if j >= q.len() {
            break;
        }
        if c != q[j] {
            continue;
        }
        if j == 0 {
            start = i;
        }
        j += 1;
        if j == q.len() {
            return Some(i - start + 1);
        }
    }
    None
}

fn ref_occurs_at_word_start(name: &[u16], q: &[u16]) -> bool {
    let mut from = 0;
    while let Some(i) = ref_find(name, q, from) {
        let before = from16(&name[..i]).chars().next_back();
        if i == 0 || !before.is_some_and(is_token_char) {
            return true;
        }
        from = i + 1;
    }
    false
}

fn reference_rank_name(name: &str, q: &str) -> NameRank {
    let (n, qq) = (u16s(name), u16s(q));
    if qq.is_empty() || n.is_empty() {
        return NameRank::None;
    }
    if n == qq {
        return NameRank::Exact;
    }
    if n.starts_with(&qq) {
        return NameRank::Prefix;
    }
    if ref_find(&n, &qq, 0).is_some() {
        return if ref_occurs_at_word_start(&n, &qq) {
            NameRank::WordPrefix
        } else {
            NameRank::Contains
        };
    }
    let name_words: Vec<Vec<u16>> = words(name).iter().map(|w| u16s(w)).collect();
    let query_words: Vec<Vec<u16>> = words(q).iter().map(|w| u16s(w)).collect();
    if query_words.len() > 1
        && query_words
            .iter()
            .all(|qw| name_words.iter().any(|w| w.starts_with(qw)))
    {
        return NameRank::WordPrefix;
    }
    if qq.len() >= 4 {
        let max = if qq.len() >= 7 { 2 } else { 1 };
        for w in &name_words {
            if bounded_edit_distance_units(&qq, &w[..w.len().min(qq.len())], max) <= max
                || bounded_edit_distance_units(&qq, w, max) <= max
            {
                return NameRank::FuzzyClose;
            }
        }
    }
    if qq.len() >= 2
        && let Some(span) = ref_subsequence_span(&n, &qq)
    {
        return if span <= qq.len() * 2 {
            NameRank::FuzzyClose
        } else {
            NameRank::Fuzzy
        };
    }
    NameRank::None
}

const PARTS: &[&str] = &[
    "kawa",
    "Kawiarnia",
    "dom",
    "Jana",
    "spotkanie",
    "zespołu",
    "Łódź",
    "żółw",
    "źdźbło",
    "Strona",
    "12",
    "007",
    "raport",
    "roczny",
    "Ελλάδα",
    "привет",
    "日記",
    "😀",
    "Z\u{307}ywiec",
    "İ",
    "ß",
    "\u{fffd}", // (the C++'s lone surrogate)
    "é",
    "x",
];
const SEPARATORS: &[&str] = &[" ", "/", "-", "_", "  ", ".", ""];

fn random_name(r: &mut Rng) -> String {
    let mut s = String::new();
    let n = 1 + r.bounded(4);
    for i in 0..n {
        if i > 0 {
            s += SEPARATORS[r.bounded(SEPARATORS.len())];
        }
        s += PARTS[r.bounded(PARTS.len())];
    }
    s
}

fn random_query(r: &mut Rng, name: &str) -> String {
    let units = u16s(name);
    let q = match r.bounded(7) {
        0 => from16(&units[..1 + r.bounded(units.len().max(1))]),
        1 => {
            let w = words(name);
            if w.is_empty() {
                name.to_owned()
            } else {
                w[r.bounded(w.len())].clone()
            }
        }
        2 => {
            let mut q = units.clone();
            if q.len() > 2 {
                let i = r.bounded(q.len() - 1);
                match r.bounded(3) {
                    0 => {
                        q.remove(i);
                    }
                    1 => q.swap(i, i + 1),
                    _ => q.insert(i, u16::from(b'q')),
                }
            }
            from16(&q)
        }
        3 => {
            let mut w = words(name);
            w.reverse();
            let cut: Vec<String> = w
                .iter()
                .map(|x| {
                    let u = u16s(x);
                    from16(&u[..1 + r.bounded(u.len())])
                })
                .collect();
            cut.join(" ")
        }
        4 => {
            let step = 2 + r.bounded(3);
            from16(&units.iter().step_by(step).copied().collect::<Vec<_>>())
        }
        _ => random_name(r),
    };
    fold_key(&q)
}

// ---- tests ----------------------------------------------------------------------------------------

#[test]
fn compare_names_rows() {
    let rows: &[(&str, &str, &str, i32)] = &[
        ("numbers by value", "Strona 2", "Strona 10", -1),
        ("leading zeros", "Strona 007", "Strona 8", -1),
        ("l before ł", "Lublin", "Łódź", -1),
        ("ł before m", "Łódź", "Mława", -1),
        ("z < ź < ż", "Zakopane", "Źródło", -1),
        ("ź before ż", "Źródło", "Żywiec", -1),
        ("a before ą regardless of the rest", "az", "ąb", -1),
        ("c before ć", "Cyrk", "Ćma", -1),
        ("ó after o", "Oza", "Ósemka", -1),
        ("case-insensitive", "apple", "Banana", -1),
        ("prefix first", "Dom", "Dom Jana", -1),
        ("same letters: code units decide", "Dom", "dom", -1),
        ("other accents like base", "éclair", "ecz", -1),
        ("nfd equals nfc", "Z\u{307}ywiec", "Żywiec", 0),
        ("equal", "Kawa", "Kawa", 0),
        ("empty first", "", "a", -1),
    ];
    for &(row, a, b, sign) in rows {
        let ab = compare_names(a, b);
        let ba = compare_names(b, a);
        if sign == 0 {
            assert_eq!(ab == Ordering::Equal, a == b, "{row}");
            assert_eq!(ab, ba.reverse(), "{row}");
        } else {
            assert_eq!(ab == Ordering::Less, sign < 0, "{row}");
            assert_eq!(ba == Ordering::Less, sign > 0, "{row}");
        }
    }
}

#[test]
fn excerpt_around_rules() {
    // (Byte offsets of "krótka".)
    assert_eq!(
        excerpt_around("  krótka\tlinia  ", 2, 9, 120),
        "krótka linia"
    );
    let words = "abc ".repeat(60);
    let e = excerpt_around(&words, 120, 123, 40);
    assert!(e.starts_with('…') && e.ends_with('…'));
    assert!(e.encode_utf16().count() <= 42);
    assert!(!e.contains("  "));
    assert!(!excerpt_around(&words, 0, 3, 40).starts_with('…'));
    assert!(!excerpt_around(&words, 236, 239, 40).ends_with('…'));
    // Never cuts a surrogate pair (in Rust a String cannot hold half of one; the cut lands at
    // the C++'s place: the UTF-16 units are counted the same).
    let emoji = "😀".repeat(100);
    let cut = excerpt_around(&emoji, 200, 204, 31);
    assert!(cut.chars().filter(|&c| c == '😀').count() >= 14, "{cut}");
}

#[test]
fn line_excerpt_rows() {
    let rows: &[(&str, &str, usize, &str)] = &[
        ("list item", "  - tekst żółwia", 4, "tekst żółwia"),
        ("task", "- [x] zrobione ^abc-1", 6, "zrobione"),
        ("ordered", "12. punkt", 4, "punkt"),
        ("heading", "## Nagłówek", 3, "Nagłówek"),
        ("quote", "> > cytat", 4, "cytat"),
        ("match inside the marker keeps it", "- [ ] x", 0, "- [ ] x"),
        ("id kept when matched", "tekst ^abc", 7, "tekst ^abc"),
        ("caret without blank", "a^b", 0, "a^b"),
        ("plain", "zwykły tekst", 0, "zwykły tekst"),
    ];
    for &(row, line, start, expected) in rows {
        assert_eq!(
            line_excerpt(line, start, start + 1, EXCERPT_LENGTH),
            expected,
            "{row}"
        );
    }
}

#[test]
fn excerpt_start_rules() {
    assert_eq!(
        excerpt_start("krótki\ntekst", EXCERPT_LENGTH),
        "krótki tekst"
    );
    let long_text = "słowo ".repeat(40);
    let e = excerpt_start(&long_text, 50);
    assert!(e.ends_with('…'));
    assert!(e.encode_utf16().count() <= 51);
    assert!(!e.contains("słow…"));
    let no_spaces = "x".repeat(200);
    assert_eq!(excerpt_start(&no_spaces, 50).encode_utf16().count(), 51);
}

#[test]
fn edit_distance() {
    let rows: &[(&str, &str, &str, usize, usize)] = &[
        ("equal", "kawa", "kawa", 1, 0),
        ("substitution", "kawa", "kara", 1, 1),
        ("insertion", "kawa", "kawka", 1, 1),
        ("deletion", "kawa", "kaw", 1, 1),
        ("transposition", "kawa", "kwaa", 1, 1),
        ("two edits, max 1", "kawa", "kora", 1, 2),
        ("two edits, max 2", "kawa", "kora", 2, 2),
        ("length gap", "kawa", "kawalerka", 2, 3),
        ("empty", "", "ab", 2, 2),
        ("polish letters", "żółw", "żołw", 1, 1),
        ("long", "spotkanie", "spatkonie", 2, 2),
    ];
    for &(row, a, b, max, expected) in rows {
        assert_eq!(bounded_edit_distance(a, b, max), expected, "{row}");
        assert_eq!(bounded_edit_distance(b, a, max), expected, "{row}");
    }
}

#[test]
fn rank_name_rows() {
    let rows: &[(&str, &str, &str, NameRank)] = &[
        ("exact", "kawa", "kawa", NameRank::Exact),
        ("prefix", "kawiarnia", "kaw", NameRank::Prefix),
        ("word prefix", "dobra kawa", "kaw", NameRank::WordPrefix),
        (
            "word prefix after slash",
            "projekty/dom",
            "dom",
            NameRank::WordPrefix,
        ),
        ("contains", "sekawa", "kaw", NameRank::Contains),
        (
            "all words start words",
            "jan kowalski",
            "kow jan",
            NameRank::WordPrefix,
        ),
        (
            "prefix of the first word",
            "spotkanie zespolu",
            "spot",
            NameRank::Prefix,
        ),
        ("one typo", "spotkanie", "sptkanie", NameRank::FuzzyClose),
        (
            "typo in word beginning",
            "raport roczny",
            "rapo5",
            NameRank::FuzzyClose,
        ),
        (
            "characters close together",
            "karwasz",
            "kw",
            NameRank::FuzzyClose,
        ),
        (
            "characters spread out",
            "kalendarz wydarzen",
            "kw",
            NameRank::Fuzzy,
        ),
        ("no match", "herbata", "kawa", NameRank::None),
        ("empty query", "herbata", "", NameRank::None),
        ("empty name", "", "a", NameRank::None),
    ];
    for &(row, name, query, rank) in rows {
        assert_eq!(rank_name(name, query), rank, "{row}");
    }
}

#[test]
fn rank_name_matches_reference() {
    let mut r = Rng::new(20261017);
    let mut seen = [0usize; NameRank::Exact as usize + 1];
    for _ in 0..50000 {
        let name = fold_key(&random_name(&mut r));
        let q = random_query(&mut r, &name);
        let expected = reference_rank_name(&name, &q);
        assert_eq!(rank_name(&name, &q), expected, "{name} / {q}");
        assert_eq!(
            rank_name_with(&name, &RankQuery::new(&q)),
            expected,
            "{name} / {q}"
        );
        seen[expected as usize] += 1;
    }
    for (rank, n) in seen.iter().enumerate() {
        assert!(*n > 100, "rank {rank} seen {n} times");
    }
}

#[test]
fn for_each_word_visits_words() {
    let mut r = Rng::new(7);
    for _ in 0..20000 {
        let s = random_name(&mut r);
        let mut seen = Vec::new();
        assert!(for_each_word(&s, |w| {
            seen.push(w.to_owned());
            true
        }));
        assert_eq!(seen, words(&s));
        if seen.is_empty() {
            continue;
        }
        let k = r.bounded(seen.len());
        let mut visits = 0;
        assert!(!for_each_word(&s, |_| {
            let go = visits < k;
            visits += 1;
            go
        }));
        assert_eq!(visits, k + 1);
    }
}

#[test]
fn name_sort_keys_compare_like_names() {
    let mut r = Rng::new(11);
    for _ in 0..20000 {
        let a = random_name(&mut r);
        let mut b = if r.bounded(4) == 0 {
            a.clone()
        } else {
            random_name(&mut r)
        };
        if r.bounded(3) == 0 {
            b = to_upper(&b);
        }
        assert_eq!(
            brulion_text::compare_name_keys(
                &brulion_text::name_sort_key(&a),
                &a,
                &brulion_text::name_sort_key(&b),
                &b
            ),
            compare_names(&a, &b),
            "{a} / {b}"
        );
    }
}

#[test]
fn name_table_overlay_resolves_like_a_copy() {
    let mut r = Rng::new(20261023);
    let names = ["Dom", "dom", "Łąka", "Plan", "Żółw"];
    let folders = ["", "A", "Projekty", "Projekty/Dom", "B/C"];
    let path_in = |folder: &str, file: &str| {
        if folder.is_empty() {
            file.to_owned()
        } else {
            format!("{folder}/{file}")
        }
    };
    #[derive(Clone)]
    struct File {
        path: String,
        aliases: Vec<String>,
        note: bool,
    }
    for _ in 0..200 {
        let mut files: Vec<File> = Vec::new();
        for _ in 0..10 {
            let folder = folders[r.bounded(folders.len())];
            let name = names[r.bounded(names.len())];
            let note = r.bounded(4) != 0;
            let mut f = File {
                path: path_in(
                    folder,
                    &format!("{name}{}", if note { ".md" } else { ".png" }),
                ),
                aliases: Vec::new(),
                note,
            };
            if f.note && r.bounded(3) == 0 {
                f.aliases = vec![format!("{} alias", names[r.bounded(names.len())])];
            }
            if !files.iter().any(|o| o.path == f.path) {
                files.push(f);
            }
        }
        let mut base = NameTable::new();
        for f in &files {
            if f.note {
                base.add_note(&p(&f.path), &f.aliases);
            } else {
                base.add_attachment(&p(&f.path));
            }
        }
        let mut copy = base.clone();
        let mut overlay = NameTable::overlay(Arc::new(base));
        for _ in 0..4 {
            if files.is_empty() {
                break;
            }
            let f = files.remove(r.bounded(files.len()));
            if f.note {
                copy.remove_note(&f.path, &f.aliases);
                overlay.remove_note(&f.path, &f.aliases);
            } else {
                copy.remove_attachment(&f.path);
                overlay.remove_attachment(&f.path);
            }
            if r.bounded(3) == 0 {
                continue;
            }
            let mut moved = f.clone();
            moved.path = path_in(folders[r.bounded(folders.len())], paths::basename(&f.path));
            if moved.note {
                copy.add_note(&p(&moved.path), &moved.aliases);
                overlay.add_note(&p(&moved.path), &moved.aliases);
            } else {
                copy.add_attachment(&p(&moved.path));
                overlay.add_attachment(&p(&moved.path));
            }
            files.push(moved);
        }
        let mut targets = Vec::new();
        for n in names {
            targets.extend([
                n.to_owned(),
                format!("{n}.md"),
                format!("{n}.png"),
                format!("{n} alias"),
            ]);
            for folder in folders {
                targets.push(path_in(folder, n));
                targets.push(path_in(folder, &format!("{n}.png")));
            }
        }
        for t in &targets {
            assert_eq!(
                overlay.resolve_note(t, TargetForm::Parsed),
                copy.resolve_note(t, TargetForm::Parsed),
                "{t}"
            );
            for folder in folders {
                let from = path_in(folder, "Notatka.md");
                assert_eq!(
                    overlay.resolve(t, &from, TargetForm::Parsed),
                    copy.resolve(t, &from, TargetForm::Parsed),
                    "{t} from {from}"
                );
            }
        }
    }
}

#[test]
fn lower_matches_to_lower() {
    for text in [
        "",
        "projekty/dom.md",
        "Projekty/DOM Jana.MD",
        "@[`{AZaz09",
        "Zażółć GĘŚLĄ Jaźń",
        "ABC/Łąka",
        "ΣΊΣΥΦΟΣ Straße",
    ] {
        assert_eq!(lower(text), to_lower(text), "{text}");
        assert_eq!(lower("Zażółć GĘŚLĄ Jaźń"), "zażółć gęślą jaźń");
    }
    let mut r = Rng::new(23);
    for _ in 0..2000 {
        let mut s = String::new();
        for _ in 0..r.bounded(12) {
            let c = if r.bounded(3) == 0 {
                0xA0 + r.bounded(0x200) as u32
            } else {
                0x20 + r.bounded(0x5F) as u32
            };
            s.push(char::from_u32(c).unwrap());
        }
        assert_eq!(lower(&s), to_lower(&s));
    }
}

#[test]
fn clean_target_rows() {
    let rows: &[(&str, &str, &str, &str)] = &[
        ("plain", "Dom", "Dom", "dom"),
        ("path + md", "Projekty/Dom.md", "Projekty/Dom.md", "dom"),
        (
            "brackets, alias, heading",
            "[[Projekty/Dom#Plan|dom]]",
            "Projekty/Dom",
            "dom",
        ),
        ("escaped pipe", "Dom\\|alias", "Dom", "dom"),
        ("block", "Dom#^abc", "Dom", "dom"),
        ("backslashes", "a\\b\\Żółw", "a/b/Żółw", "żółw"),
        (
            "attachment",
            "assets/Foto.PNG",
            "assets/Foto.PNG",
            "foto.png",
        ),
        ("relative", "../Zakupy.md", "../Zakupy.md", "zakupy"),
        ("only fragment", "#^abc", "", ""),
        (
            "nfd",
            "Z\u{307}o\u{301}\u{142}w",
            "Z\u{307}o\u{301}\u{142}w",
            "żółw",
        ),
    ];
    for &(row, target, clean, key) in rows {
        assert_eq!(clean_target(target, TargetForm::Raw), clean, "{row}");
        assert_eq!(link_key(target, TargetForm::Raw), key, "{row}");
    }
}

#[test]
fn parsed_targets_keep_hash_and_pipe() {
    let rows: &[(&str, &str, &str, &str)] = &[
        ("hash", "C#.md", "C#.md", "c#"),
        ("pipe", "Notatki/A|B.md", "Notatki/A|B.md", "a|b"),
        ("spaces trimmed", "  Dom  ", "Dom", "dom"),
        ("backslashes", "a\\Dom", "a/Dom", "dom"),
        ("brackets stay", "[[x]]", "[[x]]", "[[x]]"),
    ];
    for &(row, target, clean, key) in rows {
        assert_eq!(clean_target(target, TargetForm::Parsed), clean, "{row}");
        assert_eq!(link_key(target, TargetForm::Parsed), key, "{row}");
        let keys = alias_link_keys(target);
        assert!(keys.contains(&key.to_owned()), "{row}");
        assert!(keys.contains(&link_key(target, TargetForm::Raw)), "{row}");
    }
}

#[test]
fn attachment_extensions() {
    let rows: &[(&str, bool)] = &[
        (".png", true),
        (".PDF", true),
        (".mp3", true),
        (".excalidraw", true),
        (".abcdefghijk", false),
        (".md", false),
        (".markdown", false),
        ("", false),
        (".", false),
        (". smith", false),
        (".10", false),
        (".2", false),
        (".łódź", false),
        (".a-b", false),
    ];
    for &(ext, attachment) in rows {
        assert_eq!(is_attachment_extension(ext), attachment, "{ext}");
    }
}

#[test]
fn glob_match_rows() {
    let as60 = "a".repeat(60);
    let stars = "*a".repeat(16);
    let rows: Vec<(&str, String, String, bool, bool)> = vec![
        ("literal", "zakupy".into(), "zakupy".into(), false, true),
        (
            "literal, longer text",
            "zakupy2".into(),
            "zakupy".into(),
            false,
            false,
        ),
        (
            "literal prefix",
            "zakupy2".into(),
            "zakupy".into(),
            true,
            true,
        ),
        (
            "star inside",
            "journals/2026-10-13".into(),
            "journals/*-13".into(),
            false,
            true,
        ),
        (
            "star both sides",
            "zakupy".into(),
            "*akup*".into(),
            false,
            true,
        ),
        ("star only", "cokolwiek".into(), "*".into(), false, true),
        ("star matches empty", "ab".into(), "a*b".into(), false, true),
        (
            "needs backtracking",
            "aXbXc".into(),
            "a*b*c".into(),
            false,
            true,
        ),
        (
            "last literal missing",
            "abc".into(),
            "a*d".into(),
            false,
            false,
        ),
        (
            "prefix with star",
            "projekty/dom/plan".into(),
            "proj*/dom".into(),
            true,
            true,
        ),
        (
            "prefix mismatch",
            "projekty/dom".into(),
            "*/kot".into(),
            true,
            false,
        ),
        ("empty pattern", "x".into(), "".into(), false, false),
        ("empty pattern, prefix", "x".into(), "".into(), true, true),
        ("empty text", "".into(), "*".into(), false, true),
        (
            "regex syntax is literal",
            "a.b".into(),
            "a.b".into(),
            false,
            true,
        ),
        (
            "dot is no wildcard",
            "axb".into(),
            "a.b".into(),
            false,
            false,
        ),
        ("polish", "zażółć".into(), "za*ć".into(), false, true),
        ("emoji", "🚀 start".into(), "🚀*".into(), false, true),
        (
            "many stars, match",
            format!("{as60}xy"),
            format!("{stars}*x*y"),
            false,
            true,
        ),
        (
            "many stars, early match only",
            format!("{}x{as60}y", "a".repeat(20)),
            format!("{stars}*x*y"),
            false,
            true,
        ),
        (
            "many stars, no match",
            format!("x{as60}"),
            format!("{stars}*x"),
            false,
            false,
        ),
    ];
    for (row, text, pattern, prefix_only, matched) in rows {
        assert_eq!(glob_match(&text, &pattern, prefix_only), matched, "{row}");
    }
}

fn utf16_sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
    v
}

#[test]
fn path_set_matches_a_set() {
    let rows: &[(&str, usize, usize, u64)] = &[
        ("empty", 0, 0, 1),
        ("one path", 1, 50, 2),
        ("up to the limit", SMALL_LIMIT, 400, 3),
        ("over the limit", SMALL_LIMIT + 1, 600, 4),
        ("many paths", 300, 5000, 5),
    ];
    let path_of = |i: usize| match i % 3 {
        0 => format!("Projekty/Łódź {i}.md"),
        1 => format!("Żółw/{i}.md"),
        _ => format!("Z\u{307}o\u{301}\u{142}w/{i}.md"),
    };
    for &(row, universe, steps, seed) in rows {
        let mut rng = Rng::new(seed);
        let mut set = PathSet::new();
        let mut reference: BTreeSet<String> = BTreeSet::new();
        assert!(set.is_empty());
        for i in 0..universe {
            let path = path_of(i);
            let fresh = reference.insert(path.clone());
            assert_eq!(set.insert(&p(&path)), fresh, "{row}");
        }
        for _ in 0..steps {
            let path = path_of(rng.bounded(universe));
            if rng.bounded(2) == 0 {
                let fresh = reference.insert(path.clone());
                assert_eq!(set.insert(&p(&path)), fresh, "{row}");
            } else {
                assert_eq!(set.remove(&path), reference.remove(&path), "{row}");
            }
            assert_eq!(set.len(), reference.len(), "{row}");
            assert_eq!(set.contains(&path), reference.contains(&path), "{row}");
        }
        let expected = utf16_sorted(reference.iter().cloned().collect());
        assert_eq!(common::strs(&set.sorted()), expected, "{row}");
        let iterated = utf16_sorted(set.iter().map(|p| p.to_string()).collect());
        assert_eq!(iterated, expected, "{row}");
        let mut visited = Vec::new();
        set.for_each(|p| visited.push(p.to_string()));
        assert_eq!(utf16_sorted(visited), expected, "{row}");
        assert_eq!(set.is_empty(), reference.is_empty(), "{row}");
        let mut copy = set.clone();
        copy.insert(&p("Nowa ścieżka.md"));
        assert!(!set.contains("Nowa ścieżka.md"), "{row}");
        assert_eq!(copy.len(), set.len() + 1, "{row}");
    }
}

#[test]
fn path_set_borders() {
    let name = |i: usize| format!("n{i:03}.md");
    let mut set = PathSet::new();
    for i in 0..SMALL_LIMIT {
        assert!(set.insert(&p(&name(i))));
    }
    assert!(!set.insert(&p("n000.md")));
    assert!(set.insert(&p("n999.md")));
    assert_eq!(set.len(), SMALL_LIMIT + 1);
    for i in 0..SMALL_LIMIT / 2 + 1 {
        assert!(set.remove(&name(i)));
    }
    assert_eq!(set.len(), SMALL_LIMIT / 2);
    assert!(!set.remove("n000.md"));
    assert_eq!(&**set.sorted().last().unwrap(), "n999.md");
    assert_eq!(set.min_by(|a, b| a > b).as_deref(), Some("n999.md"));
    assert_eq!(PathSet::new().min_by(|a, b| a < b), None);
}

#[test]
fn path_counts_match_a_map() {
    let rows: &[(&str, usize, usize, u64)] = &[
        ("one path", 1, 60, 11),
        ("around the limit", SMALL_LIMIT + 3, 2000, 12),
        ("many paths", 200, 6000, 13),
    ];
    for &(row, universe, steps, seed) in rows {
        let mut rng = Rng::new(seed);
        let mut counts = PathCounts::new();
        let mut reference: BTreeMap<String, i32> = BTreeMap::new();
        for _ in 0..steps {
            let path = format!("Dziennik/2026-10-{} środa.md", rng.bounded(universe));
            match rng.bounded(4) {
                0 | 1 => {
                    counts.add(&p(&path));
                    *reference.entry(path.clone()).or_insert(0) += 1;
                }
                2 => {
                    let dropped = counts.subtract(&path);
                    let expected = match reference.get_mut(&path) {
                        Some(v) => {
                            *v -= 1;
                            *v == 0
                        }
                        None => false,
                    };
                    if expected {
                        reference.remove(&path);
                    }
                    assert_eq!(dropped, expected, "{row}");
                }
                _ => {
                    let n = rng.bounded(4) as i32;
                    counts.set(&p(&path), n);
                    if n > 0 {
                        reference.insert(path.clone(), n);
                    } else {
                        reference.remove(&path);
                    }
                }
            }
            assert_eq!(counts.len(), reference.len(), "{row}");
            assert_eq!(
                counts.value(&path),
                reference.get(&path).copied().unwrap_or(0),
                "{row}"
            );
        }
        let keys = utf16_sorted(reference.keys().cloned().collect());
        assert_eq!(common::strs(&counts.keys()), keys, "{row}");
        let mut iterated: BTreeMap<String, i32> = BTreeMap::new();
        counts.for_each(|p, c| {
            iterated.insert(p.to_string(), c);
        });
        assert_eq!(iterated, reference, "{row}");
        let first = keys.first().cloned().unwrap_or_else(|| "x".into());
        assert_eq!(counts.remove(&first), !keys.is_empty(), "{row}");
    }
}

#[test]
fn target_kinds() {
    assert!(is_external_target("https://example.com"));
    assert!(is_external_target("mailto:jan@example.com"));
    assert!(is_external_target("obsidian://open?vault=x"));
    assert!(!is_external_target("C:/notes/a.md"));
    assert!(!is_external_target("C:\\notes\\a.md"));
    assert!(!is_external_target("Projekty/Dom.md"));
    assert!(!is_external_target("1abc:x"));
    assert!(!is_external_target("Żółw:x"));
    assert!(!is_external_target(""));
    assert!(is_page_target("Dom", TargetForm::Raw));
    assert!(is_page_target("Dom.md", TargetForm::Raw));
    assert!(is_page_target("Dr. Smith", TargetForm::Raw));
    assert!(is_page_target("Dom#^abc", TargetForm::Raw));
    assert!(!is_page_target("foto.png", TargetForm::Raw));
    assert!(!is_page_target("plik.PDF", TargetForm::Raw));
    assert!(is_page_target("Spotkanie 14.10.2026", TargetForm::Raw));
    assert!(is_page_target("v1.2", TargetForm::Raw));
    assert!(is_page_target("C#.md", TargetForm::Parsed));
    assert!(!is_page_target("a#b.png", TargetForm::Parsed));
    let mut set = PathSet::new();
    for s in ["b/Note.md", "a/Note.md", "long/Note.md"] {
        set.insert(&p(s));
    }
    assert_eq!(pick_best(&set).as_deref(), Some("a/Note.md"));
    assert_eq!(pick_best(&PathSet::new()), None);
}

#[test]
fn repeated_strings_are_shared() {
    // Difference: the markdown crate keeps no string pool, so the parse's tag keys and task
    // markers are not shared (the C++'s second half); the index's link keys are.
    let mut index = VaultIndex::default();
    index.update("a.md", "- [ ] [[Żółw]] #praca\n");
    index.update("b.md", "- [ ] o [[żółw]] #Praca\n- [x] [[Inny]]\n");
    index.update("Żółw.md", "treść\n");
    let (a, b) = (link_keys(&index, "a.md"), link_keys(&index, "b.md"));
    assert_eq!(a.len(), 1);
    assert_eq!(b.len(), 2);
    assert_eq!(a[0], b[0]);
    assert!(Arc::ptr_eq(&a[0], &b[0]));
    index.update("a.md", "- [ ] [[ŻÓŁW]] znowu #praca\n");
    let a = link_keys(&index, "a.md");
    assert!(Arc::ptr_eq(&a[0], &link_keys(&index, "b.md")[0]));
}

/// Everything the lists say, as lines.
fn read_all(i: &VaultIndex) -> Vec<String> {
    let mut out = common::strs(&i.paths());
    for t in i.tasks().iter() {
        out.push(format!("{}:{}:{}", t.path, t.task.line, t.task.text));
    }
    for r in i.reminders().iter() {
        out.push(format!(
            "{}:{:?}:{}",
            r.path, r.reminder.at, r.reminder.text
        ));
    }
    for j in i.journals().iter() {
        out.push(format!("{}{}", j.date, j.path));
    }
    for t in i.tags().iter() {
        out.push(format!("{}={}{}", t.tag, t.count, t.display));
    }
    out.extend(common::strs(&i.notes_with_queries()));
    for k in i.property_keys().iter() {
        out.push(format!("{}{}", k.key, k.count));
    }
    out.push(i.unlinked_references("Żółw.md").len().to_string()); // byRelevance
    out
}

fn fresh(files: &BTreeMap<String, String>) -> VaultIndex {
    let mut f = VaultIndex::default();
    for (p, c) in files {
        f.update(p, c);
    }
    f
}

#[test]
fn lists_are_patched_not_rebuilt() {
    let start: BTreeMap<String, String> = [
        (
            "journals/2026-10-14.md",
            "- [ ] zadanie 📅 2026-10-15 #praca\n- przypomnienie ⏰ 2026-10-16 10:00\n",
        ),
        (
            "Żółw.md",
            "- [x] karmienie #zwierzęta\n```query\ntag:praca\n```\n",
        ),
        (
            "Dom.md",
            "---\nstatus: aktywny\n---\n- [ ] malowanie ⏰ 2026-10-20 18:00\n",
        ),
        ("zebra.md", "- tekst o Żółw\n"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .collect();
    let mut index = fresh(&start);
    read_all(&index);
    let lists = [
        "sorted",
        "byRelevance",
        "paths",
        "tasks",
        "reminders",
        "journals",
        "tags",
        "queryNotes",
        "propertyKeys",
    ];
    let counts = |index: &VaultIndex| -> Vec<usize> {
        lists
            .iter()
            .map(|l| build_count(index, l).expect("a list"))
            .collect()
    };
    let built = counts(&index);
    for c in &built {
        assert_eq!(*c, 1);
    }
    assert_eq!(build_count(&index, "no such list"), None);

    let mut files = start.clone();
    files.insert(
        "journals/2026-10-14.md".into(),
        "- [ ] zadanie zmienione 📅 2026-10-15 #praca\n- [ ] nowe ⏰ 2026-10-14 08:00\n\
         - przypomnienie ⏰ 2026-10-16 10:00\n"
            .into(),
    );
    files.insert(
        "Dom.md".into(),
        "---\nstatus: aktywny\n---\n- [/] malowanie salonu ⏰ 2026-10-20 18:00\n".into(),
    );
    for path in ["journals/2026-10-14.md", "Dom.md"] {
        index.update(path, &files[path]);
    }
    let patched = read_all(&index);
    assert_eq!(counts(&index), built);
    assert_eq!(patched, read_all(&fresh(&files)));

    files.insert("Ąbc.md".into(), "- [ ] w nowej notatce\n".into());
    index.update("Ąbc.md", &files["Ąbc.md"]);
    files.remove("zebra.md");
    index.remove("zebra.md");
    files.insert("Żółw.md".into(), "- [x] karmienie #zwierzeta\n".into());
    index.update("Żółw.md", &files["Żółw.md"]);
    assert_eq!(read_all(&index), read_all(&fresh(&files)));
    let after = counts(&index);
    for (i, l) in lists.iter().enumerate() {
        assert_eq!(after[i], built[i] + usize::from(*l == "tags"), "{l}");
    }

    for i in 0..MAX_UNREAD_PATCHES + 5 {
        let path = format!("bulk/{i}.md");
        let text = format!("- [ ] zadanie {i}\n");
        files.insert(path.clone(), text.clone());
        index.update(&path, &text);
    }
    assert_eq!(read_all(&index), read_all(&fresh(&files)));
    assert_eq!(build_count(&index, "tasks"), Some(built[3] + 1));
}

#[test]
fn for_each_note_visits_in_path_order() {
    // (The first lines of noteCacheFollowsTheIndex; NoteCache itself waits for its port.)
    let mut index = VaultIndex::default();
    index.update("b.md", "- [ ] jeden\n- [ ] dwa\n");
    index.update("a.md", "- bez zadań\n");
    index.update("Ż.md", "- [x] żółw\n");
    let mut visited = Vec::new();
    index.for_each_note(|path, _| visited.push(path.to_owned()));
    assert_eq!(visited, common::strs(&index.paths()));
}

// noteCacheFollowsTheIndex: needs notecache.rs (IndexFollower, NoteCache). Remove the `cfg` once
// it is ported.
#[test]
fn note_cache_follows_the_index() {
    use brulion_index::notecache::*;
    use std::collections::BTreeMap;
    let mut index = VaultIndex::default();
    index.update("b.md", "- [ ] jeden\n- [ ] dwa\n");
    index.update("a.md", "- bez zadań\n");
    index.update("Ż.md", "- [x] żółw\n");
    let mut compute = |_: &str, note: &brulion_markdown::ParsedNote| note.tasks.len();
    let keep = |count: &usize| *count > 0;
    let describe = |values: &BTreeMap<std::sync::Arc<str>, usize>| -> Vec<String> {
        values.iter().map(|(p, c)| format!("{p}={c}")).collect()
    };
    let mut plain = NoteCache::<usize>::default();
    let mut filled = NoteCache::<usize>::default();
    assert!(
        plain
            .sync(&index, "k", false, &mut compute, &keep, None)
            .full
    );
    let fill = |index: &VaultIndex, values: &mut BTreeMap<std::sync::Arc<str>, usize>| {
        for t in index.tasks().iter() {
            *values.entry(t.path.clone()).or_insert(0) += 1;
        }
    };
    assert!(
        filled
            .sync(
                &index,
                "k",
                false,
                &mut compute,
                &keep,
                Some(&mut |v: &mut BTreeMap<std::sync::Arc<str>, usize>| fill(&index, v))
            )
            .full
    );
    assert_eq!(describe(plain.values()), ["b.md=2", "Ż.md=1"]);
    assert_eq!(describe(filled.values()), describe(plain.values()));
    assert!(
        !plain
            .sync(&index, "k", false, &mut compute, &keep, None)
            .any()
    );
    index.update("a.md", "- [ ] teraz z zadaniem\n");
    index.remove("Ż.md");
    let s = plain.sync(&index, "k", false, &mut compute, &keep, None);
    assert!(!s.full);
    assert_eq!(common::strs(&s.changed), ["a.md", "Ż.md"]);
    assert_eq!(describe(plain.values()), ["a.md=1", "b.md=2"]);
    assert!(
        !filled
            .sync(
                &index,
                "k",
                false,
                &mut compute,
                &keep,
                Some(&mut |v: &mut BTreeMap<std::sync::Arc<str>, usize>| fill(&index, v))
            )
            .full
    );
    assert_eq!(describe(filled.values()), describe(plain.values()));
    assert!(
        !plain
            .sync(&index, "k", true, &mut compute, &keep, None)
            .full
    );
    index.update("c.md", "- [ ] nowa\n");
    assert!(
        plain
            .sync(&index, "k", true, &mut compute, &keep, None)
            .full
    );
    assert!(
        plain
            .sync(&index, "inny", true, &mut compute, &keep, None)
            .full
    );
    plain.clear();
    assert!(plain.values().is_empty());
    assert!(
        plain
            .sync(&index, "inny", true, &mut compute, &keep, None)
            .full
    );
    assert_eq!(describe(plain.values()), ["a.md=1", "b.md=2", "c.md=1"]);
}

#[test]
fn changes_since() {
    let mut index = VaultIndex::default();
    assert!(index.changes_since(0).complete);
    assert!(index.changes_since(0).notes.is_empty());
    assert!(!index.changes_since(1).complete);
    assert!(!index.changes_since(-1).complete);
    let other = VaultIndex::default();
    assert_ne!(index.serial(), other.serial());

    let mut v = index.version();
    index.update("Żółw.md", "- tekst ^blok\n- [[Brak]]\n");
    let mut c = index.changes_since(v);
    assert!(c.complete);
    assert_eq!(common::strs(&c.notes), ["Żółw.md"]);
    assert!(c.names);
    assert!(index.changes_since(index.version()).complete);
    assert!(index.changes_since(index.version()).notes.is_empty());

    index.update("Ala.md", "- pokazuje ((blok))\n");
    index.update("Ola.md", "- nic\n");
    v = index.version();
    index.update("Żółw.md", "- tekst zmieniony ^blok\n- [[Brak]]\n");
    c = index.changes_since(v);
    assert_eq!(common::strs(&c.notes), ["Ala.md", "Żółw.md"]);
    assert!(!c.names);
    index.update("Żółw.md", "- tekst zmieniony ^blok\n- [[Brak]]\n");
    assert_eq!(index.changes_since(v).notes, c.notes);

    v = index.version();
    index.update("Brak.md", "- jestem\n");
    c = index.changes_since(v);
    assert_eq!(common::strs(&c.notes), ["Brak.md", "Żółw.md"]);
    assert!(c.names);

    v = index.version();
    index.update("Ola.md", "---\naliases: [Ała]\n---\n- nic\n");
    assert!(index.changes_since(v).names);
    v = index.version();
    index.update("A.md", "- inny ^blok\n");
    c = index.changes_since(v);
    assert!(common::strs(&c.notes).contains(&"Ala.md".to_owned()));
    assert_eq!(&*index.block_by_id("blok").unwrap().path, "A.md");

    v = index.version();
    index.remove("Ola.md");
    c = index.changes_since(v);
    assert_eq!(common::strs(&c.notes), ["Ola.md"]);
    assert!(c.names);
    v = index.version();
    index.rename("Brak.md", "x/Nowy.md", "- jestem\n");
    c = index.changes_since(v);
    assert_eq!(common::strs(&c.notes), ["Brak.md", "x/Nowy.md", "Żółw.md"]);
    assert!(c.names);

    v = index.version();
    index.update("zdjęcie.png", "");
    c = index.changes_since(v);
    assert!(c.complete && c.names);
    assert!(c.notes.is_empty());

    let older = index.version();
    index.update("Ala.md", "- inaczej\n");
    index.update("A.md", "- znowu ^blok\n");
    c = index.changes_since(older);
    assert_eq!(common::strs(&c.notes), ["A.md", "Ala.md"]);
    assert!(!c.names);

    v = index.version();
    let mut config = VaultConfig {
        journals_folder: "dziennik".into(),
        ..Default::default()
    };
    index.set_config(config.clone());
    assert!(!index.changes_since(v).complete);
    assert!(index.changes_since(index.version()).complete);
    v = index.version();
    // (The C++ changes newPagesFolder, a field the Rust VaultConfig does not have: another one
    // parsing does not read.)
    config.page_mode = brulion_markdown::NoteMode::Outline;
    index.set_config(config);
    assert_eq!(index.version(), v);
    index.clear();
    assert!(!index.changes_since(v).complete);
    v = index.version();
    for i in 0..=MAX_LOGGED_CHANGES {
        index.update("n.md", &format!("- wersja {i}\n"));
    }
    assert!(!index.changes_since(v).complete);
    assert!(index.changes_since(v + 1).complete);
    assert_eq!(common::strs(&index.changes_since(v + 1).notes), ["n.md"]);
}
