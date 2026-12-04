//! `tests/core/markdown/tst_markdown_frontmatter.cpp`, every function (YAML frontmatter subset:
//! location, parsing, serialization and single-key edits), then the Rust side's own rows: the
//! internal helpers (`frontmatter_p.h`), byte offsets and the known differences.
//!
//! In escaped strings `\x5c` is a backslash (a YAML escape such as `\x5cu0105` is `\u0105`).

use brulion_markdown::frontmatter::*;
use brulion_markdown::{Value, VariantMap};
use jiff::civil::{date, datetime};

fn s(text: &str) -> Value {
    Value::String(text.into())
}

fn ll(n: i64) -> Value {
    Value::Int(n)
}

fn list(items: Vec<Value>) -> Value {
    Value::List(items)
}

fn map(entries: Vec<(&str, Value)>) -> VariantMap {
    entries
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
}

fn get<'a>(m: &'a VariantMap, key: &str) -> &'a Value {
    m.get(key)
        .unwrap_or_else(|| panic!("no key {key:?} in {m:?}"))
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

#[test]
fn no_frontmatter() {
    for src in [
        "# Title\n",
        "",
        "\n---\na: 1\n---\n",
        "---\na: 1\nno closing",
    ] {
        let r = parse_frontmatter(src);
        assert!(r.data.is_empty(), "{src:?}");
        assert_eq!(r.body_start, 0, "{src:?}");
        assert_eq!(r.body_start_line, 0, "{src:?}");
    }
    assert!(find_frontmatter("---").is_none());
}

#[test]
fn body_start() {
    let src = "---\ntitle: Dom\n---\nBody";
    let r = parse_frontmatter(src);
    assert_eq!(r.data, map(vec![("title", s("Dom"))]));
    assert_eq!(r.body_start, src.find("Body").unwrap());
    assert_eq!(r.body_start_line, 3);
}

#[test]
fn crlf_bom_dots_trailing_spaces() {
    let src = "\u{feff}--- \r\na: 1\r\n...\r\nBody";
    let r = parse_frontmatter(src);
    assert_eq!(r.data, map(vec![("a", ll(1))]));
    assert_eq!(&src[r.body_start..], "Body");
    assert_eq!(r.body_start_line, 3);
}

#[test]
fn empty_and_at_end() {
    let r = parse_frontmatter("---\n---\nx");
    assert!(r.data.is_empty());
    assert_eq!(r.body_start, 8);
    assert_eq!(r.body_start_line, 2);
    let r = parse_frontmatter("---\na: b\n---");
    assert_eq!(r.data, map(vec![("a", s("b"))]));
    assert_eq!(r.body_start, 12);
    let fm = find_frontmatter("---\na: b\n---").expect("frontmatter");
    assert_eq!(fm.end_line, 2);
    assert_eq!(fm.yaml, "a: b\n");
}

#[test]
fn plain_scalars() {
    let r = parse_yaml(
        "a: text\nb: 12\nc: -3.5\nd: true\ne: False\nf: null\ng: ~\nh:\ni: 2026-10-14\nj: 007\nk: 1e3",
    );
    assert_eq!(get(&r, "a"), &s("text"));
    assert_eq!(get(&r, "b"), &ll(12));
    assert_eq!(get(&r, "c"), &Value::Double(-3.5));
    assert_eq!(get(&r, "d"), &Value::Bool(true));
    assert_eq!(get(&r, "e"), &Value::Bool(false));
    assert!(get(&r, "f").is_null());
    assert!(get(&r, "g").is_null());
    assert!(get(&r, "h").is_null());
    assert_eq!(get(&r, "i"), &s("2026-10-14"));
    assert_eq!(get(&r, "j"), &s("007"));
    assert_eq!(get(&r, "k"), &Value::Double(1000.0));
    assert_eq!(r.len(), 11);
}

#[test]
fn huge_integers_and_times() {
    let r = parse_yaml("id: 12345678901234567890\nt: 10:30\nx: 1e400");
    assert_eq!(get(&r, "id"), &s("12345678901234567890"));
    assert_eq!(get(&r, "t"), &s("10:30"));
    assert_eq!(get(&r, "x"), &s("1e400"));
}

#[test]
fn quoting_escapes_comments() {
    let y = concat!(
        "a: \"zażółć \x5c\"gęślą\x5c\" \x5cn jaźń \x5cu0105 \x5cx41\"\n",
        "b: 'it''s # not a comment'\n",
        "c: value # comment\n",
        "d: \"#tag\" # c\n",
        "e: http://example.com/#frag\n",
        "# full line comment\n",
        "\"quoted key\": 1\n",
        "'single key': 2"
    );
    let r = parse_yaml(y);
    assert_eq!(get(&r, "a"), &s("zażółć \"gęślą\" \n jaźń ą A"));
    assert_eq!(get(&r, "b"), &s("it's # not a comment"));
    assert_eq!(get(&r, "c"), &s("value"));
    assert_eq!(get(&r, "d"), &s("#tag"));
    assert_eq!(get(&r, "e"), &s("http://example.com/#frag"));
    assert_eq!(get(&r, "quoted key"), &ll(1));
    assert_eq!(get(&r, "single key"), &ll(2));
    assert_eq!(r.len(), 7);
}

#[test]
fn multi_line_scalars() {
    let r = parse_yaml("a: one\n  two\n  three\nb: \"x\n  y\"");
    assert_eq!(get(&r, "a"), &s("one two three"));
    assert_eq!(get(&r, "b"), &s("x y"));
}

#[test]
fn flow_collections() {
    let r =
        parse_yaml("tags: [a, \"b c\", 3, true]\nm: {x: 1, \"y z\": [p, q]}\nempty: []\nem: {}");
    assert_eq!(
        get(&r, "tags"),
        &list(vec![s("a"), s("b c"), ll(3), Value::Bool(true)])
    );
    assert_eq!(
        get(&r, "m"),
        &Value::Map(map(vec![("x", ll(1)), ("y z", list(vec![s("p"), s("q")]))]))
    );
    assert_eq!(get(&r, "empty"), &list(vec![]));
    assert_eq!(get(&r, "em"), &Value::Map(VariantMap::new()));
    let multi = parse_yaml("tags: [\n  a,\n  b\n]\nnext: 1");
    assert_eq!(get(&multi, "tags"), &list(vec![s("a"), s("b")]));
    assert_eq!(get(&multi, "next"), &ll(1));
}

#[test]
fn unquoted_wiki_links_are_nested_lists() {
    let r = parse_yaml("related: [[Strona A]]");
    assert_eq!(get(&r, "related"), &list(vec![list(vec![s("Strona A")])]));
}

#[test]
fn block_sequences() {
    let r = parse_yaml("aliases:\n  - Dom\n  - \"Mój dom\"\ntags:\n- a\n- b # c\n");
    assert_eq!(get(&r, "aliases"), &list(vec![s("Dom"), s("Mój dom")]));
    assert_eq!(get(&r, "tags"), &list(vec![s("a"), s("b")]));
}

#[test]
fn nested_maps_and_sequences_of_maps() {
    let r = parse_yaml(
        "author:\n  name: Jan\n  links:\n    - a\n    - b\nitems:\n  - name: x\n    qty: 2\n  - name: y\n    qty: 3\n  - plain\n",
    );
    assert_eq!(
        get(&r, "author"),
        &Value::Map(map(vec![
            ("name", s("Jan")),
            ("links", list(vec![s("a"), s("b")]))
        ]))
    );
    assert_eq!(
        get(&r, "items"),
        &list(vec![
            Value::Map(map(vec![("name", s("x")), ("qty", ll(2))])),
            Value::Map(map(vec![("name", s("y")), ("qty", ll(3))])),
            s("plain"),
        ])
    );
}

#[test]
fn block_scalars() {
    let r = parse_yaml(
        "lit: |\n  line 1\n  line 2\n\nfold: >\n  a\n  b\n\n  c\nstrip: |-\n  x\nkeep: |+\n  y\n\nlast: 1",
    );
    assert_eq!(get(&r, "lit"), &s("line 1\nline 2\n"));
    assert_eq!(get(&r, "fold"), &s("a b\nc\n"));
    assert_eq!(get(&r, "strip"), &s("x"));
    assert_eq!(get(&r, "keep"), &s("y\n\n"));
    assert_eq!(get(&r, "last"), &ll(1));
    let c = parse_yaml("a: |\n  # not a comment\n  text\nb: 2");
    assert_eq!(get(&c, "a"), &s("# not a comment\ntext\n"));
    assert_eq!(get(&c, "b"), &ll(2));
}

#[test]
fn keep_chomping_at_end() {
    assert_eq!(get(&parse_yaml("k: |+\n  two\n\n"), "k"), &s("two\n\n"));
    assert_eq!(get(&parse_yaml("k: |+\n  two\n"), "k"), &s("two\n"));
    assert_eq!(get(&parse_yaml("k: |+\n  two\n\nz: 1"), "k"), &s("two\n\n"));
    for v in ["two\n\n", "a\nb\n\n\n", "zażółć\n"] {
        let data = map(vec![("k", s(v)), ("z", ll(1))]);
        assert_eq!(
            parse_frontmatter(&stringify_frontmatter(&data, &[])).data,
            data,
            "{v:?}"
        );
        let single = map(vec![("k", s(v))]);
        assert_eq!(
            parse_frontmatter(&stringify_frontmatter(&single, &[])).data,
            single,
            "{v:?}"
        );
    }
}

#[test]
fn missing_nested_values() {
    let r = parse_yaml("a:\nb: 1");
    assert!(get(&r, "a").is_null());
    assert_eq!(get(&r, "b"), &ll(1));
}

#[test]
fn malformed_never_fails() {
    let r = parse_yaml("a: 1\n???\n  stray: deeper\nb: [unclosed\nc: 3");
    assert_eq!(get(&r, "a"), &ll(1));
    assert_eq!(get(&r, "c"), &ll(3));
    assert!(parse_yaml("- top level list\n- x").is_empty());
    assert!(parse_yaml("just text").is_empty());
    let r = parse_yaml("a: \"unterminated\nb: 2");
    assert!(matches!(get(&r, "a"), Value::String(_)));
    assert_eq!(get(&parse_yaml("a: 1\na: 2"), "a"), &ll(2));
}

#[test]
fn deep_and_random_input() {
    let mut deep = String::new();
    for i in 0..200 {
        deep += &" ".repeat(i * 2);
        deep += &format!("k{i}:\n");
    }
    parse_yaml(&deep);
    parse_yaml(&format!("a: {}", "[".repeat(5000)));
    let chars: Vec<char> = "ab: -[]{}\"'|>#\n\t ,!&*".chars().collect();
    let mut seed: u32 = 7;
    for _ in 0..200 {
        let mut text = String::new();
        for _ in 0..80 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345) % 2_147_483_648;
            text.push(chars[seed as usize % chars.len()]);
        }
        parse_yaml(&text);
    }
}

#[test]
fn key_order() {
    let (_, keys) = parse_yaml_with_keys("zeta: 1\nalpha: 2\nmid: 3\nalpha: 4");
    assert_eq!(keys, strings(&["zeta", "alpha", "mid"]));
    let r = parse_frontmatter("---\nb: 1\na: 2\n---\n");
    assert_eq!(r.keys, strings(&["b", "a"]));
    assert_eq!(stringify_yaml(&r.data, &r.keys), "b: 1\na: 2\n");
    assert_eq!(stringify_yaml(&r.data, &[]), "a: 2\nb: 1\n");
}

#[test]
fn stringify_empty() {
    assert_eq!(stringify_frontmatter(&VariantMap::new(), &[]), "");
}

#[test]
fn stringify_obsidian_style() {
    let data = map(vec![
        ("title", s("Mój dom")),
        ("tags", list(vec![s("dom"), s("projekt")])),
        ("aliases", list(vec![])),
        ("count", ll(3)),
        ("done", Value::Bool(false)),
        ("empty", Value::Null),
        ("date", s("2026-10-14")),
        ("link", s("[[Strona]]")),
        ("colon", s("a: b")),
        ("num", s("42")),
        ("hash", s("#tag")),
    ]);
    let order = strings(&[
        "title", "tags", "aliases", "count", "done", "empty", "date", "link", "colon", "num",
        "hash",
    ]);
    assert_eq!(
        stringify_frontmatter(&data, &order),
        concat!(
            "---\n",
            "title: Mój dom\n",
            "tags:\n",
            "  - dom\n",
            "  - projekt\n",
            "aliases: []\n",
            "count: 3\n",
            "done: false\n",
            "empty:\n",
            "date: 2026-10-14\n",
            "link: \"[[Strona]]\"\n",
            "colon: \"a: b\"\n",
            "num: \"42\"\n",
            "hash: \"#tag\"\n",
            "---\n"
        )
    );
}

#[test]
fn round_trip() {
    let data = map(vec![
        ("title", s("Zażółć gęślą jaźń")),
        ("key with space", s("v")),
        ("tags", list(vec![s("a"), s("b c"), s("#x"), s("1")])),
        (
            "nested",
            Value::Map(map(vec![
                ("a", ll(1)),
                ("b", list(vec![s("x"), s("y")])),
                ("deeper", Value::Map(map(vec![("z", s("ż"))]))),
            ])),
        ),
        (
            "items",
            list(vec![
                Value::Map(map(vec![("name", s("x")), ("qty", ll(2))])),
                Value::Map(map(vec![("name", s("y"))])),
                list(vec![s("p"), s("q")]),
                ll(5),
                Value::Null,
            ]),
        ),
        ("multi", s("line 1\nline 2\n")),
        ("strip", s("a\nb")),
        ("keep", s("k\n\n")),
        ("lead", s("  spaced\nx")),
        ("quote", s("say \"hi\"")),
        ("apostrophe", s("it's")),
        ("empty", s("")),
        ("bool", Value::Bool(true)),
        ("float", Value::Double(1.5)),
        ("neg", ll(-2)),
        ("control", s("tab\there")),
    ]);
    let out = stringify_frontmatter(&data, &[]);
    let parsed = parse_frontmatter(&format!("{out}body"));
    assert_eq!(parsed.data, data);
    assert_eq!(parsed.body_start, out.len());
}

#[test]
fn flow_items_with_commas_quoted() {
    // A comma or bracket anywhere in a flow item would end it: such items are quoted.
    let items = list(vec![s("a, b"), s("c"), s("x]y"), s("ż{ó}")]);
    let maps = list(vec![Value::Map(map(vec![("k, l", s("v"))]))]);
    let data = map(vec![
        ("items", list(vec![items])),
        ("map", list(vec![maps])),
    ]);
    let yaml = stringify_yaml(&data, &[]);
    assert_eq!(
        yaml,
        "items:\n  - [\"a, b\", c, \"x]y\", \"ż{ó}\"]\nmap:\n  - [{\"k, l\": v}]\n"
    );
    assert_eq!(parse_yaml(&yaml), data);
}

#[test]
fn dates_as_local_dates() {
    let data = map(vec![
        ("d", Value::Date(date(2026, 10, 14))),
        ("t", Value::DateTime(datetime(2026, 10, 14, 9, 5, 0, 0))),
    ]);
    assert_eq!(
        stringify_yaml(&data, &[]),
        "d: 2026-10-14\nt: 2026-10-14 09:05\n"
    );
}

#[test]
fn quotes_foreign_scalars() {
    let data = map(vec![
        ("a", s("yes")),
        ("b", s("No")),
        ("c", s("on")),
        ("d", s("OFF")),
        ("e", s("y")),
        ("f", s("007")),
        ("g", s("0x1F")),
        ("h", s("0o17")),
        ("i", s("1_000")),
        ("j", s(".inf")),
        ("k", s("-.Inf")),
        ("l", s(".NaN")),
        ("m", s("+12")),
        ("o", s("1:20")),
    ]);
    let yaml = stringify_yaml(&data, &[]);
    for v in data.values() {
        let text = v.to_qstring();
        assert!(yaml.contains(&format!("\"{text}\"")), "{text}");
    }
    assert_eq!(parse_yaml(&yaml), data);
}

#[test]
fn keeps_ordinary_strings_plain() {
    let data = map(vec![
        ("a", s("yesterday")),
        ("d", s("2026-10-14")),
        ("t", s("Notatka 1")),
        ("x", s("none")),
        ("ż", s("ółw")),
    ]);
    assert_eq!(
        stringify_yaml(&data, &[]),
        "a: yesterday\nd: 2026-10-14\nt: Notatka 1\nx: none\nż: ółw\n"
    );
    assert_eq!(stringify_yaml(&map(vec![("n", ll(1))]), &[]), "\"n\": 1\n");
    assert_eq!(
        parse_yaml(&stringify_yaml(&map(vec![("n", ll(1))]), &[])),
        map(vec![("n", ll(1))])
    );
}

#[test]
fn set_value_in_place() {
    let src =
        "---\r\ntitle: Stary\r\ntags:\r\n  - a\r\n  - b\r\n# komentarz\r\nz: 1\r\n---\r\nTreść\r\n";
    assert_eq!(
        set_frontmatter_value(src, "title", &s("Nowy tytuł")),
        "---\r\ntitle: Nowy tytuł\r\ntags:\r\n  - a\r\n  - b\r\n# komentarz\r\nz: 1\r\n---\r\nTreść\r\n"
    );
    assert_eq!(
        set_frontmatter_value(src, "tags", &list(vec![s("ż")])),
        "---\r\ntitle: Stary\r\ntags:\r\n  - ż\r\n# komentarz\r\nz: 1\r\n---\r\nTreść\r\n"
    );
    assert_eq!(
        set_frontmatter_value(src, "nowy", &Value::Bool(true)),
        "---\r\ntitle: Stary\r\ntags:\r\n  - a\r\n  - b\r\n# komentarz\r\nz: 1\r\nnowy: true\r\n---\r\nTreść\r\n"
    );
    assert_eq!(
        remove_frontmatter_value(src, "tags"),
        "---\r\ntitle: Stary\r\n# komentarz\r\nz: 1\r\n---\r\nTreść\r\n"
    );
    assert_eq!(remove_frontmatter_value(src, "brak"), src);
    // Sequence items at the key's indentation belong to the key.
    assert_eq!(
        set_frontmatter_value("---\ntags:\n- a\n- b\nx: 1\n---\n", "tags", &s("c")),
        "---\ntags: c\nx: 1\n---\n"
    );
}

#[test]
fn set_value_creates_frontmatter() {
    assert_eq!(
        set_frontmatter_value("# Tytuł\n", "alias", &s("Dom")),
        "---\nalias: Dom\n---\n# Tytuł\n"
    );
    assert_eq!(set_frontmatter_value("", "a", &ll(1)), "---\na: 1\n---\n");
    assert_eq!(
        set_frontmatter_value("\u{feff}x", "a", &Value::Null),
        "\u{feff}---\na:\n---\nx"
    );
    assert_eq!(remove_frontmatter_value("# x", "a"), "# x");
}

// ---- the Rust side's own rows (checked against the C++ with an oracle program) ---------------

#[test]
fn byte_offsets_after_polish_text() {
    let src = "\u{feff}---\nżółw: ąę\n---\nTreść";
    let fm = find_frontmatter(src).expect("frontmatter");
    assert_eq!(fm.yaml_start, 7); // BOM (3 bytes) + "---\n"
    assert_eq!(&src[fm.body_start..], "Treść");
    assert_eq!(fm.yaml, "żółw: ąę\n");
    assert_eq!(parse_frontmatter(src).body_start, fm.body_start);
}

#[test]
fn numbers_as_qt_reads_them() {
    let r = parse_yaml(concat!(
        "a: 1.\nb: .5\nc: +1.5\nd: 1e-400\ne: 2e-324\nf: 5e-324\ng: +12\nh: -0\n",
        "i: 0.0e-999\nk: -.0\nl: +0\nm: 9007199254740992\nn: -9007199254740991\no: 1E+2"
    ));
    assert_eq!(get(&r, "a"), &Value::Double(1.0));
    assert_eq!(get(&r, "b"), &Value::Double(0.5));
    assert_eq!(get(&r, "c"), &Value::Double(1.5));
    // A non-zero number that underflows to zero is no number for Qt.
    assert_eq!(get(&r, "d"), &s("1e-400"));
    assert_eq!(get(&r, "e"), &s("2e-324"));
    assert_eq!(get(&r, "f"), &Value::Double(5e-324));
    assert_eq!(get(&r, "g"), &ll(12));
    assert_eq!(get(&r, "h"), &ll(0));
    assert_eq!(get(&r, "i"), &Value::Double(0.0));
    assert!(matches!(get(&r, "k"), Value::Double(d) if *d == 0.0 && d.is_sign_negative()));
    assert_eq!(get(&r, "l"), &ll(0));
    assert_eq!(get(&r, "m"), &s("9007199254740992"));
    assert_eq!(get(&r, "n"), &ll(-9_007_199_254_740_991));
    assert_eq!(get(&r, "o"), &Value::Double(100.0));
}

#[test]
fn doubles_written_as_qt_writes_them() {
    let data = map(vec![
        ("a", Value::Double(100000.0)),
        ("b", Value::Double(0.1)),
        ("c", Value::Double(f64::NAN)),
        ("d", Value::Double(f64::INFINITY)),
        ("e", Value::Double(f64::NEG_INFINITY)),
        ("f", Value::Double(3.0)),
    ]);
    assert_eq!(
        stringify_yaml(&data, &[]),
        "a: 1e+05\nb: 0.1\nc: \"NaN\"\nd: \"Infinity\"\ne: \"-Infinity\"\nf: 3\n"
    );
}

#[test]
fn surrogate_escapes() {
    // A pair of escapes is one astral character; a lone half is dropped (known difference: the
    // C++ keeps it as a lone UTF-16 unit, which `QString::toUtf8` drops).
    let r = parse_yaml("a: \"\x5cuD83D\x5cuDE00|\x5cuD800|\x5cuDC00|\x5cU0001F600|\x5cuD83Dx\"");
    assert_eq!(get(&r, "a"), &s("😀|||😀|x"));
}

#[test]
fn escapes_of_every_kind() {
    let r = parse_yaml(concat!(
        "a: \"\x5c0\x5cb\x5cf\x5ce\x5ca\x5cv\x5c/\x5c \x5c\t\x5cN\x5c_\x5cL\x5cP\x5cq\x5cż\x5cx4\"\n",
        "b: \"\x5cx4g\x5cU00110000\"\n",
    ));
    assert_eq!(
        get(&r, "a"),
        &s("\0\u{8}\u{c}\u{1b}\u{7}\u{b}/ \t\u{85}\u{a0}\u{2028}\u{2029}qżx4")
    );
    assert_eq!(get(&r, "b"), &s("x4gU00110000"));
}

#[test]
fn frontmatter_entries_rows() {
    let src = "---\ntitle: A\ntags:\n- a\n\n  - b\n\"q k\" : 1\nflow: {a: 1,\n}\n# c\nend: |\n  x\n\n---\nbody\n";
    let lines = brulion_text::split_lines(src);
    let fm = find_frontmatter(src).expect("frontmatter");
    let entries = frontmatter_entries(&lines, fm.end_line);
    let got: Vec<(&str, usize, usize)> = entries
        .iter()
        .map(|e| (e.key.as_str(), e.first, e.last))
        .collect();
    assert_eq!(
        got,
        vec![
            ("title", 1, 2),
            ("tags", 2, 6),
            ("q k", 6, 7),
            ("flow", 7, 9),
            ("end", 10, 12)
        ]
    );
    assert_eq!(frontmatter_entries_of(&lines, fm.end_line, "flow").len(), 1);
    assert_eq!(
        rebuild_lines(&lines, &entries[1..2], Some(1), "x: 1\n"),
        "---\nx: 1\ntitle: A\n\"q k\" : 1\nflow: {a: 1,\n}\n# c\nend: |\n  x\n\n---\nbody\n"
    );
}

#[test]
fn yaml_mapping_and_comments() {
    assert!(is_yaml_mapping("a: 1\n"));
    assert!(is_yaml_mapping(""));
    assert!(is_yaml_mapping("# only a comment\n\n"));
    assert!(!is_yaml_mapping("- a\n"));
    assert!(!is_yaml_mapping("Zwykły tekst\n"));
    assert_eq!(yaml_comment_start("a: b # c", 0), 5);
    assert_eq!(yaml_comment_start("a: 'b # c' # d", 0), 11);
    assert_eq!(yaml_comment_start("ż: x#y", 0), 7);
    assert_eq!(yaml_comment_start("#x", 0), 0);
    assert_eq!(yaml_comment_start("ąę", 0), 4);
}

#[test]
fn yaml_key_lines() {
    let k = split_yaml_key_line("żółw :  wartość  ").expect("key line");
    assert_eq!((k.key.as_str(), k.colon, k.rest), ("żółw", 8, 11));
    let k = split_yaml_key_line("\"a b\": x").expect("key line");
    assert_eq!((k.key.as_str(), k.colon, k.rest), ("a b", 5, 7));
    let k = split_yaml_key_line("key:").expect("key line");
    assert_eq!((k.colon, k.rest), (3, 4));
    assert!(split_yaml_key_line("- a: b").is_none());
    assert!(split_yaml_key_line("no colon").is_none());
}

#[test]
fn serializer_pieces() {
    assert_eq!(yaml_string("zwykły"), "zwykły");
    assert_eq!(yaml_string("a: b"), "\"a: b\"");
    assert_eq!(yaml_string("\u{1}\u{7f}"), "\"\x5cu0001\x5cu007f\"");
    assert_eq!(yaml_string("\u{2028}"), "\"\u{2028}\"");
    assert_eq!(yaml_flow_string("a,b"), "\"a,b\"");
    assert_eq!(yaml_flow_string("ab"), "ab");
    assert_eq!(yaml_scalar(&Value::Null).as_deref(), Some("null"));
    assert_eq!(yaml_scalar(&list(vec![])), None);
    assert_eq!(yaml_scalar(&Value::StringList(vec![])), None);
    assert_eq!(
        yaml_block_scalar("a\n\nb\n\n", "  "),
        Some(strings(&["|+", "  a", "", "  b", ""]))
    );
    assert_eq!(yaml_block_scalar("a", "  "), Some(strings(&["|-", "  a"])));
    assert_eq!(yaml_block_scalar(" a\n", "  "), None);
    assert_eq!(yaml_block_scalar("a\r\n", "  "), None);
    assert_eq!(yaml_block_scalar("\n\n", "  "), None);
    assert_eq!(
        yaml_quoted("\u{8}\u{c}\"\x5c\r"),
        "\"\x5cb\x5cf\x5c\"\x5c\x5c\x5cr\""
    );
}

#[test]
fn string_lists_written_as_lists() {
    let data = map(vec![
        ("a", Value::StringList(strings(&["x", "y z"]))),
        (
            "b",
            list(vec![
                Value::StringList(strings(&["p", "q, r"])),
                Value::Map(VariantMap::new()),
            ]),
        ),
    ]);
    assert_eq!(
        stringify_yaml(&data, &[]),
        "a:\n  - x\n  - y z\nb:\n  - [p, \"q, r\"]\n  - {}\n"
    );
}
