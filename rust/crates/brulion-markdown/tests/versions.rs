//! `merge_note_versions` / `join_versions`: "Keep both" of a sync conflict. Nothing of either
//! version may be lost, whatever its frontmatter looks like, and what comes out has one
//! frontmatter only (docs/SYNTAX.md §4 "Two versions of a note kept in one").

use std::collections::BTreeSet;

use brulion_markdown::frontmatter::{find_frontmatter, frontmatter_entries, parse_frontmatter};
use brulion_markdown::{Value, VaultConfig, join_versions, merge_note_versions, parse_note};
use brulion_text::split_lines;
use proptest::prelude::*;

/// (what, this device's version, the other version, the note that keeps both)
const CASES: &[(&str, &str, &str, &str)] = &[
    (
        "no frontmatter at all",
        "Wersja z komputera.\n",
        "Wersja z telefonu — źdźbło.\n",
        "Wersja z komputera.\n\n---\n\nWersja z telefonu — źdźbło.\n",
    ),
    (
        "no line break at the end",
        "Łąka",
        "Żuraw",
        "Łąka\n\n---\n\nŻuraw",
    ),
    (
        "a blank line at the end is not doubled",
        "Łąka\n\n",
        "\nŻuraw\n",
        "Łąka\n\n---\n\nŻuraw\n",
    ),
    (
        "only this version has one",
        "---\nstatus: w toku\n---\n\nMoja.\n",
        "Ich.\n",
        "---\nstatus: w toku\n---\n\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "only the other version has one: it goes to the top",
        "# Mój plan\n",
        "---\nstatus: gotowe # wreszcie\n---\n\n# Ich plan\n",
        "---\nstatus: gotowe # wreszcie\n---\n# Mój plan\n\n---\n\n# Ich plan\n",
    ),
    (
        "both, with different keys, a comment and the order kept",
        "---\n# mój nagłówek\ntytuł: Ściana\nstatus: w toku\n---\nMoja.\n",
        "---\n# kto za to płaci\npłatnik: Żaneta\nkwota: 12.5\n---\nIch.\n",
        "---\n# mój nagłówek\ntytuł: Ściana\nstatus: w toku\n# kto za to płaci\npłatnik: Żaneta\nkwota: 12.5\n---\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "one key with two values: this one stays, the other is readable at its text",
        "---\nstatus: w toku\nautor: Ewa\n---\n\nMoja.\n",
        "---\nautor: Ewa\nstatus: gotowe\n---\n\nIch.\n",
        "---\nstatus: w toku\nautor: Ewa\n---\n\nMoja.\n\n---\n\n```yaml\nstatus: gotowe\n```\n\nIch.\n",
    ),
    (
        "a comment beside an equal value is not lost",
        "---\nstatus: w toku\n---\nMoja.\n",
        "---\n# pilne!\nstatus: w toku # do piątku\n# koniec\n---\nIch.\n",
        "---\nstatus: w toku\n---\nMoja.\n\n---\n\n```yaml\n# pilne!\nstatus: w toku # do piątku\n# koniec\n```\n\nIch.\n",
    ),
    (
        "lists get the items of both, in the style of this one",
        "---\ntags: [dom, żółw]\nosoby:\n  - Ewa # szefowa\n  - \"Łukasz\"\n---\nMoja.\n",
        "---\ntags:\n  - remont\n  - Dom\nosoby: [Łukasz, Żaneta]\n---\nIch.\n",
        "---\ntags: [dom, żółw, remont]\nosoby:\n  - Ewa # szefowa\n  - \"Łukasz\"\n  - Żaneta\n---\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "a flow list over several lines, with a comment",
        "---\nosoby: [Ewa, # szefowa\n  Łukasz]\n---\nMoja.\n",
        "---\nmiejsca: [Łódź,\n  Gdańsk]\n---\nIch.\n",
        "---\nosoby: [Ewa, # szefowa\n  Łukasz]\nmiejsca: [Łódź,\n  Gdańsk]\n---\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "a list of numbers would become one of texts: it stays, the other one is readable",
        "---\nlata: [2025, 2026]\n---\nMoja.\n",
        "---\nlata: [2026, 2027]\n---\nIch.\n",
        "---\nlata: [2025, 2026]\n---\nMoja.\n\n---\n\n```yaml\nlata: [2026, 2027]\n```\n\nIch.\n",
    ),
    (
        "tags written as a text are a list of tags",
        "---\ntags: dom, ogród\n---\nMoja.\n",
        "---\ntags: remont\n---\nIch.\n",
        "---\ntags:\n  - dom\n  - ogród\n  - remont\n---\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "an empty value gives way",
        "---\ntermin:\ntags: []\nstatus: w toku\n---\nMoja.\n",
        "---\n# ustalone z Ewą\ntermin: 2027-01-10\ntags: [dom]\nstatus:\n---\nIch.\n",
        "---\n# ustalone z Ewą\ntermin: 2027-01-10\ntags: [dom]\nstatus: w toku\n---\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "a mapping and a block text that differ stay whole",
        "---\nadres:\n  miasto: Łódź\nopis: |\n  pierwszy\n\n  drugi\n---\nMoja.\n",
        "---\nadres:\n  miasto: Gdańsk\n  kod: 80-001\nopis: |\n  trzeci: # nie komentarz\n---\nIch.\n",
        "---\nadres:\n  miasto: Łódź\nopis: |\n  pierwszy\n\n  drugi\n---\nMoja.\n\n---\n\n```yaml\nadres:\n  miasto: Gdańsk\n  kod: 80-001\nopis: |\n  trzeci: # nie komentarz\n```\n\nIch.\n",
    ),
    (
        "a key in another letter case is the same property",
        "---\nStatus: w toku\n---\nMoja.\n",
        "---\nstatus: gotowe\n---\nIch.\n",
        "---\nStatus: w toku\n---\nMoja.\n\n---\n\n```yaml\nstatus: gotowe\n```\n\nIch.\n",
    ),
    (
        "the same text once, only the properties differ",
        "---\nstatus: w toku\n---\n\nTo samo: zażółć.\n",
        "---\nstatus: gotowe\ntermin: 2027-01-10\n---\nTo samo: zażółć.",
        "---\nstatus: w toku\ntermin: 2027-01-10\n---\n\nTo samo: zażółć.\n\n---\n\n```yaml\nstatus: gotowe\n```\n",
    ),
    (
        "CRLF: what is added ends as this version's lines do",
        "---\r\nstatus: w toku\r\n---\r\nMoja.\r\n",
        "---\r\nstatus: gotowe\r\nautor: Ewa\r\n---\r\nIch.\r\n",
        "---\r\nstatus: w toku\r\nautor: Ewa\r\n---\r\nMoja.\r\n\r\n---\r\n\r\n```yaml\r\nstatus: gotowe\r\n```\r\n\r\nIch.\r\n",
    ),
    (
        "mixed line ends: each text keeps its own",
        "---\r\nstatus: w toku\r\n---\r\nMoja.\nDruga.\r\n",
        "---\nautor: Ewa\n---\nIch.\nTeż.\r\n",
        "---\r\nstatus: w toku\r\nautor: Ewa\r\n---\r\nMoja.\nDruga.\r\n\r\n---\r\n\r\nIch.\nTeż.\r\n",
    ),
    (
        "a byte order mark stands only at the start",
        "\u{feff}---\nstatus: w toku\n---\nMoja.\n",
        "\u{feff}---\nautor: Ewa\n---\nIch.\n",
        "\u{feff}---\nstatus: w toku\nautor: Ewa\n---\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "a byte order mark before the other version's frontmatter",
        "\u{feff}Moja.\n",
        "---\nautor: Ewa\n---\nIch.\n",
        "\u{feff}---\nautor: Ewa\n---\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "rules in the texts are text",
        "---\nstatus: w toku\n---\nMoja.\n\n---\n\nPo linii.\n",
        "---\nautor: Ewa\n---\n---\nIch.\n\n---\nstatus: to jest tekst\n---\n",
        "---\nstatus: w toku\nautor: Ewa\n---\nMoja.\n\n---\n\nPo linii.\n\n---\n\n---\nIch.\n\n---\nstatus: to jest tekst\n---\n",
    ),
    (
        "a rule this version starts with is not made a frontmatter",
        "---\nMoja: po linii.\n",
        "Ich.\n",
        "\n---\nMoja: po linii.\n\n---\n\nIch.\n",
    ),
    (
        "nor when the other version's frontmatter comes above it",
        "---\nMoja: po linii.\n",
        "---\nautor: Ewa\n---\nIch.\n",
        "---\nautor: Ewa\n---\n---\nMoja: po linii.\n\n---\n\nIch.\n",
    ),
    (
        "a frontmatter closed by dots, and one that ends the file",
        "---\nstatus: w toku\n...\nMoja.\n",
        "---\nautor: Ewa\n---",
        "---\nstatus: w toku\nautor: Ewa\n...\nMoja.\n",
    ),
    (
        "an empty frontmatter",
        "---\n---\nMoja.\n",
        "---\nautor: Ewa\n---\nIch.\n",
        "---\nautor: Ewa\n---\nMoja.\n\n---\n\nIch.\n",
    ),
    (
        "a text without words, properties only",
        "---\nstatus: w toku\n---\n",
        "---\nstatus: gotowe\n---\nIch.\n",
        "---\nstatus: w toku\n---\n```yaml\nstatus: gotowe\n```\n\nIch.\n",
    ),
    (
        "a text of blanks does not run into the other one",
        "\t",
        "---\nautor: Ewa\n---\nIch.\n",
        "---\nautor: Ewa\n---\n\t\nIch.\n",
    ),
    (
        "a comment on the first line of a block text is not lost",
        "---\nopis: |\n  pierwszy\n---\nMoja.\n",
        "---\nopis: | # do poprawy\n  pierwszy\n---\nIch.\n",
        "---\nopis: |\n  pierwszy\n---\nMoja.\n\n---\n\n```yaml\nopis: | # do poprawy\n  pierwszy\n```\n\nIch.\n",
    ),
    (
        "nor this version's, when its block text is empty",
        "---\nopis: | # do uzupełnienia\n---\nMoja.\n",
        "---\nopis: |\n  pierwszy\n---\nIch.\n",
        "---\nopis: | # do uzupełnienia\n---\nMoja.\n\n---\n\n```yaml\nopis: |\n  pierwszy\n```\n\nIch.\n",
    ),
    (
        "the same text once when only this version has a frontmatter",
        "---\nstatus: w toku\n---\n\nTo samo: zażółć.\n",
        "To samo: zażółć.\r\n",
        "---\nstatus: w toku\n---\n\nTo samo: zażółć.\n",
    ),
    (
        "and when only the other one has it",
        "To samo: zażółć.\n",
        "---\nstatus: w toku\n---\n\nTo samo: zażółć.\r\n",
        "---\nstatus: w toku\n---\nTo samo: zażółć.\n",
    ),
    (
        "and when neither has one",
        "To samo: zażółć.\n",
        "\nTo samo: zażółć.\n",
        "To samo: zażółć.\n",
    ),
    (
        "this version is a frontmatter alone, its last line without an end",
        "---\nstatus: w toku\n---",
        "Ich.\n",
        "---\nstatus: w toku\n---\nIch.\n",
    ),
    (
        "a value that is no name is not dropped from the tags",
        "---\ntags: true\n---\nMoja.\n",
        "---\ntags: dom\n---\nIch.\n",
        "---\ntags: true\n---\nMoja.\n\n---\n\n```yaml\ntags: dom\n```\n\nIch.\n",
    ),
    ("an empty version adds nothing", "", "Ich.\n", "Ich.\n"),
    ("nor on the other side", "Moja.\r\n", "", "Moja.\r\n"),
];

#[test]
fn both_versions_are_kept_in_one_note() {
    let mut wrong = Vec::new();
    for (what, ours, theirs, expected) in CASES {
        let out = merge_note_versions(ours, theirs);
        if out != *expected {
            wrong.push(format!(
                "{what}:\n  got      {out:?}\n  expected {expected:?}"
            ));
        }
        if let Err(lost) = nothing_lost(ours, theirs, &out) {
            wrong.push(format!("{what}: {lost}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A frontmatter that another YAML reader refuses or that says something else there, or that is
/// none: nothing is taken apart, both files stand whole.
#[test]
fn a_frontmatter_that_is_no_plain_mapping_is_left_whole() {
    let good = "---\nstatus: w toku\n---\nMoja — ąćę.\n";
    let mut wrong = Vec::new();
    for bad in [
        "---\ntytuł: \"nie zamknięty\nstatus: x\n---\nIch.\n",
        "---\nstatus: \"w toku\" od piątku\n---\nIch.\n",
        "---\ntags: [dom, ogród\n---\nIch.\n",
        "---\nlinki: [[Dom]] i [[Ogród]]\n---\nIch.\n",
        "---\ntytuł: jeden: dwa\n---\nIch.\n",
        "---\nstatus: a\nstatus: b\n---\nIch.\n",
        "---\nstatus: a\nStatus: b\n---\nIch.\n",
        "---\nbaza: &b\n  x: 1\ndom: *b\n---\nIch.\n",
        "---\nautor: Ewa\nto nie jest klucz\n---\nIch.\n",
        "---\nopis: | &kotwica\n  pierwszy\n---\nIch.\n",
        "---\nopis: >- tekst\n  pierwszy\n---\nIch.\n",
        "---\n  wcięty: tak\n---\nIch.\n",
        "---\nZwykły tekst między liniami.\n---\nIch.\n",
        "---\n- a\n- b\n---\nIch.\n",
        "---\nosoby:\n  - \"Ewa\n---\nIch.\n",
    ] {
        for (ours, theirs) in [(good, bad), (bad, good)] {
            let out = merge_note_versions(ours, theirs);
            let whole = out.contains(ours) && out.contains(theirs);
            if !whole {
                wrong.push(format!("{ours:?} + {theirs:?}: {out:?}"));
            }
            // The first file's frontmatter is still the note's, if it had one.
            let before = find_frontmatter(ours).map(|f| f.yaml);
            if find_frontmatter(&out).map(|f| f.yaml) != before {
                wrong.push(format!("another frontmatter in {out:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The values set aside are code: no tag, task or property of the note.
#[test]
fn what_is_set_aside_is_no_property_and_no_tag() {
    let out = merge_note_versions(
        "---\nprojekt: Dom\n---\nMoja.\n",
        "---\nprojekt: \"#sad\"\n---\nIch.\n",
    );
    let config = VaultConfig::default();
    let note = parse_note("Notatka.md", &out, &config, &jiff::tz::TimeZone::UTC);
    assert!(note.tags.is_empty(), "{:?}", note.tags);
    assert_eq!(
        parse_frontmatter(&out).data.get("projekt"),
        Some(&Value::String("Dom".into()))
    );
}

#[test]
fn joined_texts_are_kept_byte_for_byte() {
    for (ours, theirs, expected) in [
        ("a\r\n", "b\n", "a\r\n\r\n---\r\n\r\nb\n"),
        ("---\na", "\u{feff}b", "\n---\na\n\n---\n\nb"),
        ("---", "b", "\n---\n\n---\n\nb"),
        ("---\nx: 1\n---", "b", "---\nx: 1\n---\n\n---\n\nb"),
        ("", "\u{feff}b", "\u{feff}b"),
        ("a", "\u{feff}", "a"),
    ] {
        assert_eq!(join_versions(ours, theirs), expected, "{ours:?} {theirs:?}");
    }
}

// ---- nothing is lost, whatever is merged -----------------------------------------------------------

fn fold(key: &str) -> String {
    key.to_lowercase()
}

/// `read`, a property of the result, says what `value` says.
fn has(read: &Value, value: &Value) -> bool {
    let items = |v: &Value, separators: &[char]| -> BTreeSet<String> {
        match v {
            Value::List(items) => items.iter().map(|i| fold(&i.to_qstring())).collect(),
            // `tags: dom, #ogród` or `tags: dom ogród` is a list of names.
            other => fold(&other.to_qstring())
                .split(separators)
                .map(|s| s.trim().trim_start_matches('#').to_owned())
                .filter(|s| !s.is_empty())
                .collect(),
        }
    };
    let empty = match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::List(l) => l.is_empty(),
        Value::Map(m) => m.is_empty(),
        _ => false,
    };
    let read_items = items(read, &[]);
    empty
        || read == value
        || (read.is_list()
            && [&[','][..], &[',', ' '][..]]
                .iter()
                .any(|by| read_items.is_superset(&items(value, by))))
}

/// Every text and every property of both versions is in `out`.
fn nothing_lost(ours: &str, theirs: &str, out: &str) -> Result<(), String> {
    let out = out.strip_prefix('\u{feff}').unwrap_or(out);
    let out_lines: BTreeSet<&str> = split_lines(out).iter().map(|l| l.text).collect();
    let out_data = parse_frontmatter(out).data;
    for (side, content) in [("this version", ours), ("the other version", theirs)] {
        let content = content.strip_prefix('\u{feff}').unwrap_or(content);
        let fm = find_frontmatter(content);
        let body = &content[fm.as_ref().map_or(0, |f| f.body_start)..];
        for line in split_lines(body) {
            if !line.text.trim().is_empty() && !out_lines.contains(line.text) {
                return Err(format!("{side}: the line {:?} is lost", line.text));
            }
        }
        if side == "this version" && !out.contains(body) {
            return Err("this version's text is not whole".to_owned());
        }
        let Some(fm) = fm else { continue };
        let lines = split_lines(content);
        let data = parse_frontmatter(content).data;
        let entries = frontmatter_entries(&lines, fm.end_line);
        for (i, line) in lines.iter().enumerate().take(fm.end_line).skip(1) {
            if line.text.trim().is_empty() || out_lines.contains(line.text) {
                continue;
            }
            let said = entries
                .iter()
                .find(|e| (e.first..e.last).contains(&i))
                .is_some_and(|e| {
                    out_data
                        .iter()
                        .find(|(k, _)| fold(k) == fold(&e.key))
                        .is_some_and(|(_, read)| {
                            data.get(&e.key).is_some_and(|value| has(read, value))
                        })
                });
            if !said {
                return Err(format!("{side}: the property line {:?} is lost", line.text));
            }
        }
    }
    Ok(())
}

fn value_text() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "w toku",
        "gotowe",
        "żółć # komentarz",
        "\"a: ź\"",
        "'#x'",
        "2027-01-10",
        "12",
        "3.5",
        "true",
        "",
        "[]",
        "[dom, ogród]",
        "[dom, \"łąka, staw\"]",
        "[2025, 2026]",
        "{a: 1}",
        "{ a: 2 }",
        "\n  - dom\n  - Ściana # tu",
        "\n  - łąka",
        "\n  - {a: 1}",
        "\n  miasto: Łódź",
        "|\n  wiersz\n  # drugi",
    ])
    .prop_map(str::to_owned)
}

fn header() -> impl Strategy<Value = String> {
    let key = prop::sample::select(vec!["tags", "Tags", "status", "źródło", "aliases", "lista"]);
    let entry = (
        key,
        value_text(),
        prop::option::of(prop::sample::select(vec!["# uwaga", "# źdźbło", ""])),
    );
    prop::collection::vec(entry, 0..5).prop_map(|entries| {
        let mut seen = BTreeSet::new();
        let mut out = String::from("---\n");
        for (key, value, above) in entries {
            if !seen.insert(fold(key)) {
                continue;
            }
            if let Some(above) = above {
                out.push_str(above);
                out.push('\n');
            }
            let gap = if value.starts_with('\n') || value.is_empty() {
                ""
            } else {
                " "
            };
            out.push_str(&format!("{key}:{gap}{value}\n"));
        }
        out.push_str("---\n");
        out
    })
}

fn body() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec![
            "Zażółć gęślą jaźń",
            "- punkt",
            "---",
            "",
            "```",
            "klucz: wartość",
            "tags:: x",
            "źródło",
        ]),
        0..6,
    )
    .prop_map(|lines| lines.join("\n"))
}

fn note() -> impl Strategy<Value = String> {
    note_with(prop::option::of(header()).prop_map(Option::unwrap_or_default))
}

fn note_with(header: impl Strategy<Value = String>) -> impl Strategy<Value = String> {
    (header, body(), 0..3u8, any::<bool>()).prop_map(|(header, body, ends, bom)| {
        let text = format!("{header}{body}");
        let text = match ends {
            0 => text,
            1 => text.replace('\n', "\r\n"),
            // Every other line ends differently.
            _ => split_lines(&text)
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let eol = if l.eol.is_none() {
                        ""
                    } else if i % 2 == 0 {
                        "\n"
                    } else {
                        "\r\n"
                    };
                    format!("{}{eol}", l.text)
                })
                .collect(),
        };
        format!("{}{text}", if bom { "\u{feff}" } else { "" })
    })
}

/// Pieces a frontmatter and a note are made of, in any order: mostly malformed.
fn wild() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "---", "...", "\n", "\n", "\n", "\r\n", "\r", "a", "ż", "tags", "status", ":", ": ", "- ",
        "  ", "[", "]", "{", "}", "\"", "'", "#", " # ", "|", ">", "&", "*", "```", ",", "1",
        "\u{feff}", "\t", "é", "::",
    ]);
    (
        prop::collection::vec(piece, 0..24),
        prop::sample::select(vec!["", "---\n", "\u{feff}---\r\n"]),
    )
        .prop_map(|(pieces, start)| format!("{start}{}", pieces.concat()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// Every line of both texts is in the result, exactly one frontmatter leads it, and every
    /// property of both is there or stands beside the other version's text.
    #[test]
    fn nothing_of_either_version_is_lost(ours in note(), theirs in note()) {
        let out = merge_note_versions(&ours, &theirs);
        prop_assert_eq!(nothing_lost(&ours, &theirs, &out), Ok(()), "{:?}", out);

        let header = |s: &str| find_frontmatter(s).map(|f| f.end_line);
        match (header(&ours), header(&theirs)) {
            (None, None) => prop_assert_eq!(header(&out), None, "{:?}", &out),
            // The other version's `---` lines may be rules with text between them.
            (None, Some(_)) => {}
            (Some(_), _) => prop_assert!(header(&out).is_some(), "{:?}", &out),
        }
        let after_mark = out.strip_prefix('\u{feff}').unwrap_or(&out);
        prop_assert!(!after_mark.contains('\u{feff}'), "{:?}", &out);
    }

    /// Two frontmatters become one: the delimiters of the second are gone, and what `---` lines
    /// are left are the note's own two, the texts' and one rule between them.
    #[test]
    fn two_frontmatters_become_one(
        ours in note_with(header()),
        theirs in note_with(header()),
    ) {
        let out = merge_note_versions(&ours, &theirs);
        prop_assert_eq!(nothing_lost(&ours, &theirs, &out), Ok(()), "{:?}", out);
        let rules_after_header = |s: &str| {
            let fm = find_frontmatter(s).expect("a frontmatter");
            split_lines(&s[fm.body_start..])
                .iter()
                .filter(|l| l.text == "---")
                .count()
        };
        prop_assert!(
            rules_after_header(&out) <= rules_after_header(&ours) + rules_after_header(&theirs) + 1,
            "{:?}", &out
        );
    }

    #[test]
    fn no_input_loses_a_line_or_panics(ours in wild(), theirs in wild()) {
        let out = merge_note_versions(&ours, &theirs);
        prop_assert_eq!(nothing_lost(&ours, &theirs, &out), Ok(()), "{:?}", out);
        let joined = join_versions(&ours, &theirs);
        let text = |s: &str| s.strip_prefix('\u{feff}').unwrap_or(s).to_owned();
        prop_assert!(joined.contains(&text(&ours)) && joined.contains(&text(&theirs)));
    }
}
