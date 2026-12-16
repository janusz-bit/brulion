//! Regressions found by review: `file.name` of an attachment whose extension changes byte length
//! when lower-cased, `date(text, "MMM …")` with a month name matched letter case aside, and
//! malformed queries (huge `LIMIT`, deeply nested parentheses) — never a panic.

use std::cmp::Ordering;

use brulion_dataview::eval::Bound;
use brulion_dataview::*;
use brulion_index::{VaultConfig, VaultIndex};
use jiff::civil::datetime;
use proptest::prelude::*;

fn options() -> Options {
    Options {
        now: datetime(2026, 10, 14, 10, 0, 0, 0),
        ..Options::default()
    }
}

fn index_with(paths: &[&str]) -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update("Notatka.md", "Treść.");
    for p in paths {
        index.update(p, "");
    }
    index
}

/// `source` on the attachment row of `path`, as text, or "error: …".
fn on_attachment(index: &VaultIndex, path: &str, source: &str, syntax: Syntax) -> String {
    let parsed = parse_expression(source, syntax).expect("parses");
    let mut e = Evaluator::new(index, options());
    let row = e.file(path);
    match e.evaluate(&parsed, &row, &Vec::new()) {
        Ok(Value::String(s)) => s.as_str().to_owned(),
        Ok(other) => format!("{other:?}"),
        Err(m) => format!("error: {m}"),
    }
}

#[test]
fn attachment_name_and_ext_with_case_changing_extensions() {
    let cases: &[(&str, &str, &str)] = &[
        // Kelvin sign: 3 bytes, lower-cases to "k" (1 byte).
        ("a.\u{212A}", "a", "k"),
        // Capital I with dot: 2 bytes, lower-cases to "i\u{307}" (3 bytes).
        ("plik.\u{130}", "plik", "i\u{307}"),
        ("Zdjęcia/zdjęcie.JPG", "zdjęcie", "jpg"),
        (".hidden", ".hidden", ""),
        ("noext", "noext", ""),
        ("ąę.tar.gz", "ąę.tar", "gz"),
        ("zażółć.MD", "zażółć", "md"),
        ("kropka.", "kropka", ""),
        ("Folder.z.kropką/ŻÓŁW.PNG", "ŻÓŁW", "png"),
    ];
    let paths: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let index = index_with(&paths);
    for (path, name, ext) in cases {
        let at = |source: &str, syntax: Syntax| on_attachment(&index, path, source, syntax);
        assert_eq!(at("file.name", Syntax::Dataview), *name, "{path}");
        assert_eq!(at("file.ext", Syntax::Dataview), *ext, "{path}");
        assert_eq!(at("file.basename", Syntax::Bases), *name, "{path}");
        assert_eq!(at("file.ext", Syntax::Bases), *ext, "{path}");
        // Bases' `file.name` is the file's name as it is, extension case and all.
        let base = path.rsplit('/').next().unwrap_or(path);
        assert_eq!(at("file.name", Syntax::Bases), base, "{path}");
    }
}

/// `source` (Bases syntax) on the row of `path`, as text, or "error: …".
fn bases_on(index: &VaultIndex, path: &str, source: &str) -> String {
    on_attachment(index, path, source, Syntax::Bases)
}

#[test]
fn bases_file_name_is_the_verbatim_file_name() {
    // (path, file.name, file.basename, file.ext, file.folder)
    let cases: &[(&str, &str, &str, &str, &str)] = &[
        (
            "folder/zdjęcie.JPG",
            "zdjęcie.JPG",
            "zdjęcie",
            "jpg",
            "folder",
        ),
        ("zdjęcie.JPG", "zdjęcie.JPG", "zdjęcie", "jpg", ""),
        ("kropka.", "kropka.", "kropka", "", ""),
        ("a.\u{212A}", "a.\u{212A}", "a", "k", ""),
        ("zażółć.MD", "zażółć.MD", "zażółć", "md", ""),
        (
            "Notatki/Zażółć gęślą jaźń.MD",
            "Zażółć gęślą jaźń.MD",
            "Zażółć gęślą jaźń",
            "md",
            "Notatki",
        ),
        (
            "Głęboko/w/środku/Plik.TxT",
            "Plik.TxT",
            "Plik",
            "txt",
            "Głęboko/w/środku",
        ),
        (".hidden", ".hidden", ".hidden", "", ""),
        ("Ukryte/.Ćma", ".Ćma", ".Ćma", "", "Ukryte"),
        ("noext", "noext", "noext", "", ""),
        ("ąę.Tar.GZ", "ąę.Tar.GZ", "ąę.Tar", "gz", ""),
        ("Notatka.md", "Notatka.md", "Notatka", "md", ""),
    ];
    let paths: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let index = index_with(&paths);
    for (path, name, basename, ext, folder) in cases {
        assert_eq!(bases_on(&index, path, "file.name"), *name, "{path}");
        assert_eq!(bases_on(&index, path, "file.basename"), *basename, "{path}");
        assert_eq!(bases_on(&index, path, "file.ext"), *ext, "{path}");
        assert_eq!(bases_on(&index, path, "file.folder"), *folder, "{path}");
        assert_eq!(bases_on(&index, path, "file.path"), *path, "{path}");
        assert_eq!(bases_on(&index, path, "file.file.name"), *name, "{path}");
    }
}

/// `source` (Dataview syntax) evaluated with nothing bound.
fn dataview(index: &VaultIndex, source: &str, bound: &Bound) -> Result<Value, String> {
    let parsed = parse_expression(source, Syntax::Dataview).map_err(|e| e.to_string())?;
    let mut e = Evaluator::new(index, options());
    let row = e.page("Notatka.md");
    e.evaluate(&parsed, &row, bound).map_err(|e| e.to_string())
}

fn ymd(v: &Value) -> Option<(i16, i8, i8)> {
    match v {
        Value::Date(d) => {
            let at = d.civil_in(&jiff::tz::TimeZone::UTC);
            Some((at.year(), at.month(), at.day()))
        }
        _ => None,
    }
}

#[test]
fn month_names_matched_case_aside_advance_by_their_own_bytes() {
    let index = index_with(&[]);
    // "ſ" (long s, 2 bytes) folds to "s": the parser must step over 4 bytes, not 3. A format
    // with a time is read field by field (`parse_date_time`), one without by `qt_format`.
    for (text, format, want) in [
        ("ſep 5", "MMM d", Some((1900, 9, 5))),
        ("SEP 5", "MMM d", Some((1900, 9, 5))),
        ("ſeptember 5 2026", "MMMM d yyyy", Some((2026, 9, 5))),
        ("5 ſep 2026", "d MMM yyyy", Some((2026, 9, 5))),
        ("ſep 5 10:30", "MMM d HH:mm", Some((1900, 9, 5))),
        (
            "ſEPTEMBER 5 2026 10:30",
            "MMMM d yyyy HH:mm",
            Some((2026, 9, 5)),
        ),
        (
            "5 ſep 2026 10:30 pm",
            "d MMM yyyy hh:mm a",
            Some((2026, 9, 5)),
        ),
        ("aug 5 10:30", "MMM d HH:mm", Some((1900, 8, 5))),
    ] {
        let source = format!("date(\"{text}\", \"{format}\")");
        let got = dataview(&index, &source, &Vec::new()).expect("evaluates");
        assert_eq!(ymd(&got), want, "{source}: {got:?}");
    }
    // Polish names are not C-locale month names: no date, never a panic.
    for text in [
        "5 września 2026",
        "5 wrz 2026",
        "5 źdź 2026",
        "5 🦕 2026",
        "5 ſ",
        "5 ſep",
        "5 września 2026 10:30",
        "5 ſe 2026 10:30",
        "5 sep 2026 10:30 \u{212A}M",
    ] {
        for format in [
            "d MMM yyyy",
            "d MMMM yyyy",
            "d MMM yyyy HH:mm",
            "d MMMM yyyy HH:mm",
            "d MMM yyyy hh:mm a",
        ] {
            let source = format!("date(\"{text}\", \"{format}\")");
            if let Ok(v) = dataview(&index, &source, &Vec::new()) {
                assert!(ymd(&v).is_none(), "{source}: {v:?}");
            }
        }
    }
}

#[test]
fn huge_limit_is_a_clean_error() {
    for q in [
        "LIST\nLIMIT 1e300",
        "LIST\nLIMIT 1e309",
        "LIST\nLIMIT 99999999999999999999999",
        "LIST\nLIMIT -1",
        "LIST\nLIMIT NaN",
    ] {
        assert!(parse_query(q).is_err(), "{q}");
    }
}

#[test]
fn deep_nesting_is_a_clean_error() {
    let index = index_with(&[]);
    for (open, close) in [("(", ")"), ("[", "]"), ("-", ""), ("!", "")] {
        let deep = format!("{}1{}", open.repeat(10_000), close.repeat(10_000));
        for syntax in [Syntax::Dataview, Syntax::Bases] {
            assert!(
                parse_expression(&deep, syntax).is_err(),
                "{open} {syntax:?}"
            );
        }
        assert!(parse_query(&format!("TABLE {deep}")).is_err(), "{open}");
        let _ = evaluate_inline(&deep, &index, &options());
    }
}

fn polish_text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(
            &[
                "a",
                "ą",
                "ć",
                "ę",
                "ł",
                "ń",
                "ó",
                "ś",
                "ź",
                "ż",
                "Ż",
                "e\u{301}",
                "\u{308}",
                "🦕",
                "👩\u{200D}💻",
                "🇵🇱",
                " ",
                "x",
                "\u{212A}",
                "\u{130}",
                "ſ",
            ][..],
        ),
        0..16,
    )
    .prop_map(|parts| parts.concat())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, .. ProptestConfig::default() })]

    #[test]
    fn text_functions_stay_utf8_and_never_panic(
        s in polish_text(),
        a in -20i32..20,
        b in -20i32..20,
    ) {
        let index = index_with(&[]);
        let bound: Bound = vec![
            ("s".to_owned(), Value::string(s.as_str())),
            ("a".to_owned(), Value::Number(f64::from(a))),
            ("b".to_owned(), Value::Number(f64::from(b))),
        ];
        for source in [
            "substring(s, a)",
            "substring(s, a, b)",
            "truncate(s, a)",
            "truncate(s, a, \"…\")",
            "padleft(s, a)",
            "padleft(s, a, \"ż\")",
            "padright(s, a, \"🦕\")",
            "slice(s, a)",
            "slice(s, a, b)",
            "slice(split(s, \"\"), a, b)",
        ] {
            if let Ok(Value::String(t)) = dataview(&index, source, &bound) {
                // A `&str` is valid UTF-8 by construction; check it round-trips its chars.
                prop_assert_eq!(t.as_str().chars().collect::<String>(), t.as_str());
            }
        }
        for source in [
            "s.slice(a, b)",
            "s.slice(a)",
            "s.split(\"\").slice(a, b).join(\"\")",
            "s.reverse()",
            "s.title()",
            "s.lower()",
        ] {
            let parsed = parse_expression(source, Syntax::Bases).expect("parses");
            let mut e = Evaluator::new(&index, options());
            let row = e.page("Notatka.md");
            let _ = e.evaluate(&parsed, &row, &bound);
        }
    }
}

fn mixed_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Boolean),
        prop::sample::select(
            &[
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                -0.0,
                0.0,
                1.0,
                -1.5,
                1e300,
                f64::MIN_POSITIVE,
            ][..]
        )
        .prop_map(Value::Number),
        (-1000i32..1000).prop_map(|n| Value::Number(f64::from(n) / 4.0)),
        polish_text().prop_map(Value::string),
        (2000i16..2030, 1i8..=12, 1i8..=28, any::<bool>()).prop_map(|(y, m, d, t)| {
            Value::date(DateValue::civil(
                datetime(y, m, d, if t { 13 } else { 0 }, 0, 0, 0),
                t,
            ))
        }),
    ];
    leaf.prop_recursive(2, 12, 4, |inner| {
        prop::collection::vec(inner, 0..4).prop_map(|items| Value::list(items).expect("small list"))
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, .. ProptestConfig::default() })]

    #[test]
    fn sort_comparator_is_a_total_order(
        a in mixed_value(),
        b in mixed_value(),
        c in mixed_value(),
    ) {
        let index = index_with(&[]);
        let mut ctx = Context::new(&index, options());
        let mut cmp = |x: &Value, y: &Value| compare(x, y, &mut ctx).expect("compares");
        // Reflexive.
        for x in [&a, &b, &c] {
            prop_assert_eq!(cmp(x, x), Ordering::Equal);
        }
        // Antisymmetric.
        for (x, y) in [(&a, &b), (&b, &c), (&a, &c)] {
            prop_assert_eq!(cmp(x, y), cmp(y, x).reverse());
        }
        // Transitive, over every ordering of the three.
        let all = [&a, &b, &c];
        for i in 0..3 {
            for j in 0..3 {
                for k in 0..3 {
                    let (x, y, z) = (all[i], all[j], all[k]);
                    let (xy, yz, xz) = (cmp(x, y), cmp(y, z), cmp(x, z));
                    if xy != Ordering::Greater && yz != Ordering::Greater {
                        prop_assert_ne!(xz, Ordering::Greater, "{:?} {:?} {:?}", x, y, z);
                    }
                    if xy == Ordering::Equal && yz == Ordering::Equal {
                        prop_assert_eq!(xz, Ordering::Equal);
                    }
                }
            }
        }
    }
}
