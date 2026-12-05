//! tst_dataview_expression.cpp ported: Dataview formulas of query views and the expression
//! language of Obsidian Bases over a small Polish notebook. "Now" is Wednesday 2026-10-14, 10:00.

use std::rc::Rc;

use brulion_dataview::eval::Bound;
use brulion_dataview::*;
use brulion_index::indexcache::FileStat;
use brulion_index::{VaultConfig, VaultIndex};
use jiff::civil::datetime;

fn lines(l: &[&str]) -> String {
    l.join("\n")
}

fn build() -> VaultIndex {
    let mut index = VaultIndex::new(VaultConfig::default());
    index.update(
        "Książki/Lalka.md",
        &lines(&[
            "---",
            "autor: \"[[Bolesław Prus]]\"",
            "cena: 39.9",
            "strony: 680",
            "ocena: 5",
            "przeczytana: true",
            "wydano: 1890-01-01",
            "tags: [książka, klasyka/polska]",
            "Data zakupu: 2026-10-01",
            "gatunki: [powieść, realizm]",
            "---",
            "Zobacz [[Bolesław Prus]] i ![[okładka.png]].",
        ]),
    );
    index.update(
        "Książki/Quo vadis.md",
        &lines(&[
            "---",
            "autor: \"[[Henryk Sienkiewicz]]\"",
            "cena: 25",
            "strony: 600",
            "przeczytana: false",
            "tags: [książka]",
            "---",
            "Treść.",
        ]),
    );
    index.update(
        "Ludzie/Bolesław Prus.md",
        &lines(&["---", "urodzony: 1847", "---", "Pisarz."]),
    );
    index.update("Ludzie/Henryk Sienkiewicz.md", "Pisarz.");
    index.update("Książki/okładka.png", "");
    index
}

fn options() -> Options {
    let mtime = jiff::tz::TimeZone::UTC
        .to_ambiguous_timestamp(datetime(2026, 10, 10, 12, 0, 0, 0))
        .compatible()
        .expect("time")
        .as_millisecond();
    Options {
        current_path: "Książki/Lalka.md".to_owned(),
        now: datetime(2026, 10, 14, 10, 0, 0, 0),
        stat: Some(Rc::new(move |path: &str| {
            Some(FileStat {
                size: if path.ends_with(".png") { 2048 } else { 100 },
                mtime_ms: mtime,
            })
        })),
        ..Options::default()
    }
}

/// A value as one line of text for comparing.
fn show(v: &Value, e: &mut Evaluator<'_>) -> String {
    match v {
        Value::Null => "null".to_owned(),
        Value::Boolean(b) => b.to_string(),
        Value::Number(n) => brulion_qt::number_g(*n, 12),
        Value::String(s) => format!("\"{}\"", s.as_str()),
        Value::Date(d) => {
            let at = d.civil_in(&jiff::tz::TimeZone::UTC);
            if d.has_time {
                format!("{} {:02}:{:02}", at.date(), at.hour(), at.minute())
            } else {
                at.date().to_string()
            }
        }
        Value::Duration(d) => format!("dur({}m,{}ms)", d.months, d.ms),
        Value::Link(l) => format!("[[{}]]{}", l.path, if l.embed { "!" } else { "" }),
        Value::List(l) => {
            let parts: Vec<String> = l.items.iter().map(|i| show(i, e)).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Object(_) => format!("{{{}}}", e.bases_type_name(v).expect("type")),
        Value::Function(_) => "fn".to_owned(),
    }
}

fn eval_in(index: &VaultIndex, source: &str, syntax: Syntax, path: &str, bound: &Bound) -> String {
    let parsed = match parse_expression(source, syntax) {
        Ok(p) => p,
        Err(e) => return format!("error: {e}"),
    };
    let mut e = Evaluator::new(index, options());
    let row = e.file(path);
    match e.evaluate(&parsed, &row, bound) {
        Ok(v) => show(&v, &mut e),
        Err(m) => format!("error: {m}"),
    }
}

fn eval(index: &VaultIndex, source: &str, syntax: Syntax) -> String {
    eval_in(index, source, syntax, "Książki/Lalka.md", &Vec::new())
}

#[test]
fn dataview_formulas() {
    let index = build();
    for (source, expected) in [
        ("cena * 2", "79.8"),
        ("round(cena * 1.23, 2)", "49.08"),
        ("data-zakupu", "2026-10-01"),
        ("file.name", "\"Lalka\""),
        ("wydano + dur(1 year)", "1891-01-01"),
        ("\"Strony: \" + strony", "\"Strony: 680\""),
        ("autor.urodzony", "1847"),
        ("foo(1)", "error: "),
        ("cena cena", "error: "),
        ("", "error: "),
    ] {
        let got = eval(&index, source, Syntax::Dataview);
        if expected == "error: " {
            assert!(got.starts_with(expected), "{source}: {got}");
        } else {
            assert_eq!(got, expected, "{source}");
        }
    }
}

#[test]
fn bases_expressions() {
    let index = build();
    for (source, expected) in [
        ("cena", "39.9"),
        ("note.strony", "680"),
        ("note[\"Data zakupu\"]", "2026-10-01"),
        ("cena > 30 && przeczytana", "true"),
        ("!przeczytana || ocena == 5", "true"),
        ("ocena === 5", "true"),
        ("ocena != 5", "false"),
        ("1 + 2 * 3 - 4 / 2", "5"),
        ("strony % 7", "1"),
        ("\"Cena: \" + cena.toFixed(2) + ' zł'", "\"Cena: 39.90 zł\""),
        ("brak", "null"),
        ("brak > 3", "false"),
        ("file.name", "\"Lalka.md\""),
        ("file.basename", "\"Lalka\""),
        ("file.ext", "\"md\""),
        ("file.folder", "\"Książki\""),
        ("file.path", "\"Książki/Lalka.md\""),
        ("file.size", "100"),
        ("file.mtime", "2026-10-10 12:00"),
        ("file.hasTag(\"książka\")", "true"),
        ("file.hasTag(\"klasyka\")", "true"),
        ("file.hasTag(\"x\", \"KSIĄŻKA\")", "true"),
        ("file.hasTag(\"klasyk\")", "false"),
        ("file.inFolder(\"Książki\")", "true"),
        ("file.inFolder(\"Ludzie\")", "false"),
        ("file.hasLink(\"Bolesław Prus\")", "true"),
        ("file.hasLink(autor)", "true"),
        ("file.hasProperty(\"ocena\")", "true"),
        ("file.hasProperty(\"wydawca\")", "false"),
        ("file.asLink()", "[[Książki/Lalka.md]]"),
        ("this.file.name", "\"Lalka.md\""),
        ("autor == this", "false"),
        ("autor == link(\"Bolesław Prus\")", "true"),
        ("autor == \"Bolesław Prus\"", "true"),
        ("autor.asFile().properties.urodzony", "1847"),
        ("file.embeds.length", "1"),
        ("file.links.length", "2"),
        ("file.tags.contains(\"#książka\")", "true"),
        ("file.basename.contains(\"al\")", "true"),
        ("\"żółw\".containsAll(\"ż\", \"w\")", "true"),
        ("\"żółw\".containsAny(\"x\", \"ó\")", "true"),
        ("file.basename.startsWith(\"La\")", "true"),
        ("\"ŻÓŁW\".lower()", "\"żółw\""),
        ("\"pan tadeusz\".title()", "\"Pan Tadeusz\""),
        ("\"  hi  \".trim()", "\"hi\""),
        ("\"hello\".slice(1, 4)", "\"ell\""),
        ("\"hello\".slice(-3)", "\"llo\""),
        ("\"a,b,c,d\".split(\",\", 3)", "[\"a\", \"b\", \"c\"]"),
        ("\"a:b:c\".replace(\":\", \"-\")", "\"a-b-c\""),
        ("\"ab\".repeat(3)", "\"ababab\""),
        ("\"żółw\".reverse()", "\"włóż\""),
        ("\"żółw\".length", "4"),
        ("\"\".isEmpty()", "true"),
        ("brak.isEmpty()", "true"),
        ("(3.14159).toFixed(2)", "\"3.14\""),
        ("(2.3333).round(2)", "2.33"),
        ("(2.5).round()", "3"),
        ("(-5).abs()", "5"),
        ("(2.1).ceil() + (2.9).floor()", "5"),
        ("number(\"3.4\") + number(true)", "4.4"),
        ("max(1, 5, 3) - min(4, 2)", "3"),
        ("today()", "2026-10-14"),
        ("now()", "2026-10-14 10:00"),
        (
            "date(\"2024-12-01\") + \"1M\" + \"4h\" + \"3m\"",
            "2025-01-01 04:03",
        ),
        ("today() - \"1 week\"", "2026-10-07"),
        ("file.mtime > now() - \"1 week\"", "true"),
        ("(today() - date(\"2026-10-04\")).days", "10"),
        ("now().year * 100 + now().month", "202610"),
        (
            "date(\"2025-05-27 09:05\").format(\"YYYY-MM-DD HH:mm, dddd D MMMM\")",
            "\"2025-05-27 09:05, Tuesday 27 May\"",
        ),
        ("today().format(\"[Week] W\")", "\"Week 42\""),
        ("now().date()", "2026-10-14"),
        ("now().time()", "\"10:00:00\""),
        ("wydano < \"1900-01-01\"", "true"),
        ("today() + duration(\"1d\") * 2", "2026-10-16"),
        ("today() - \"tuesday\"", "null"),
        ("gatunki.contains(\"realizm\")", "true"),
        ("[1, 2, 3, 4].filter(value > 2)", "[3, 4]"),
        ("[5, 6, 7].filter(index != 1)", "[5, 7]"),
        ("[1, 2, 3].map(value + 1)", "[2, 3, 4]"),
        ("[1, 2, 3].reduce(acc + value, 0)", "6"),
        (
            "[3, 9, 4].reduce(if(acc == null || value > acc, value, acc), null)",
            "9",
        ),
        ("gatunki.join(\" / \")", "\"powieść / realizm\""),
        ("[3, 1, 2, 3].unique().sort()", "[1, 2, 3]"),
        ("[1, [2, 3]].flat()", "[1, 2, 3]"),
        ("gatunki[1]", "\"realizm\""),
        ("list(\"x\")", "[\"x\"]"),
        ("[1, 2, 6].mean()", "3"),
        ("gatunki.length", "2"),
        (
            "\"x\".isType(\"string\") && cena.isType(\"number\") && file.isType(\"file\")",
            "true",
        ),
        ("(0).isTruthy()", "false"),
        ("(123).toString()", "\"123\""),
        ("if(przeczytana, \"tak\", \"nie\")", "\"tak\""),
        ("if(!przeczytana, \"tak\")", "null"),
        ("{\"a\": 1, b: 2}.keys()", "[\"a\", \"b\"]"),
        ("html(\"<b>x</b>\")", "\"<b>x</b>\""),
        ("escapeHTML(\"<b>\")", "\"&lt;b&gt;\""),
        ("image(\"okładka.png\")", "[[Książki/okładka.png]]!"),
        (
            "link(\"https://obsidian.md\", \"Obsidian\")",
            "\"[Obsidian](https://obsidian.md)\"",
        ),
        ("values.length", "null"),
    ] {
        assert_eq!(eval(&index, source, Syntax::Bases), expected, "{source}");
    }
}

#[test]
fn relative_dates() {
    let index = build();
    let past = eval(
        &index,
        "date(\"2026-10-11 10:00\").relative()",
        Syntax::Bases,
    );
    assert!(
        past.starts_with("\"3 day") && past.ends_with(" ago\""),
        "{past}"
    );
    let future = eval(&index, "(now() + \"2h\").relative()", Syntax::Bases);
    assert!(future.starts_with("\"in 2 hour"), "{future}");
    assert_eq!(
        eval(&index, "now().relative()", Syntax::Bases),
        "\"in a few seconds\""
    );
}

#[test]
fn bases_attachment_rows() {
    let index = build();
    let at = |s: &str| eval_in(&index, s, Syntax::Bases, "Książki/okładka.png", &Vec::new());
    assert_eq!(at("file.name"), "\"okładka.png\"");
    assert_eq!(at("file.ext == \"png\" && file.size > 1000"), "true");
    assert_eq!(at("file.hasTag(\"książka\")"), "false");
    assert_eq!(at("file.backlinks.length"), "1");
    assert_eq!(at("cena"), "null");
}

#[test]
fn bases_bound_names() {
    let index = build();
    let bound: Bound = vec![
        (
            "formula".to_owned(),
            Value::map(vec![("netto".to_owned(), Value::Number(10.0))]).expect("map"),
        ),
        (
            "values".to_owned(),
            Value::list(vec![Value::Number(1.0), Value::Number(4.0)]).expect("list"),
        ),
    ];
    let at = |s: &str| eval_in(&index, s, Syntax::Bases, "Książki/Lalka.md", &bound);
    assert_eq!(at("formula.netto * 2"), "20");
    assert_eq!(at("values.mean().round(3)"), "2.5");
    assert_eq!(at("formula[\"netto\"]"), "10");
}

#[test]
fn bases_formula_references() {
    let e = parse_expression(
        "formula.Netto + formula[\"vat\"] * formula.netto",
        Syntax::Bases,
    )
    .expect("parses");
    assert_eq!(e.formulas(), ["netto", "vat"]);
}

#[test]
fn properties() {
    for (source, syntax, property) in [
        ("koszt", Syntax::Dataview, "koszt"),
        ("koszt * 2", Syntax::Dataview, ""),
        ("status", Syntax::Bases, "status"),
        ("note.Status", Syntax::Bases, "Status"),
        ("note[\"Due date\"]", Syntax::Bases, "Due date"),
        ("file.name", Syntax::Bases, ""),
        ("status.lower()", Syntax::Bases, ""),
    ] {
        assert_eq!(
            parse_expression(source, syntax).expect("parses").property(),
            property,
            "{source}"
        );
    }
}

#[test]
fn bases_errors() {
    for (source, fragment) in [
        ("/abc/.matches(file.name)", "Regular expressions"),
        ("file.name.replace(/a/g, \"b\")", "Regular expressions"),
        ("file.name.shout()", "shout"),
        ("plugin(1)", "plugin"),
        ("if(true)", "if"),
        ("\"abc", ""),
        ("(1 + 2", ""),
        ("1 +", ""),
        ("   ", ""),
        ("1 # 2", ""),
        ("(1)(2)", ""),
    ] {
        let error = parse_expression(source, Syntax::Bases)
            .err()
            .unwrap_or_else(|| panic!("{source}"));
        assert!(error.english().contains(fragment), "{error}");
    }
}

#[test]
fn limits() {
    let index = build();
    let deep = format!("{}1{}", "(".repeat(200), ")".repeat(200));
    assert!(parse_expression(&deep, Syntax::Bases).is_err());
    let chain = format!("1{}", " + 1".repeat(400));
    assert!(parse_expression(&chain, Syntax::Bases).is_err());
    assert!(eval(&index, "\"ab\".repeat(100000000)", Syntax::Bases).starts_with("error: "));
    let lp = "[1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map([1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map([1, 2, 3, 4, 5, 6, 7, 8, 9, 10].map(\"x\".repeat(1000000))))";
    assert!(eval(&index, lp, Syntax::Bases).starts_with("error: "));
}

#[test]
fn evaluator_steps_are_shared() {
    let index = build();
    let o = Options {
        max_steps: 2000,
        ..options()
    };
    let mut e = Evaluator::new(&index, o);
    let expr = parse_expression(
        "[1, 2, 3, 4, 5, 6, 7, 8].map(value * 2).sum()",
        Syntax::Bases,
    )
    .expect("parses");
    let mut failed = false;
    for _ in 0..1000 {
        let row = e.page("Książki/Lalka.md");
        if e.evaluate(&expr, &row, &Vec::new()).is_err() {
            failed = true;
            break;
        }
    }
    assert!(failed);
    assert!(e.exhausted());
}
