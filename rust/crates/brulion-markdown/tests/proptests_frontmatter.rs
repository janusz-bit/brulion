//! Property tests of the frontmatter and properties modules: no input (notes come from anywhere)
//! makes the YAML subset, the frontmatter locator or the property-line matcher panic; the
//! single-key edits change only the key's lines (every other byte and line ending kept); and
//! what the serializer writes reads back as the same map.

use brulion_markdown::frontmatter::*;
use brulion_markdown::properties::*;
use brulion_markdown::{Value, VariantMap};
use brulion_text::{Line, detect_eol, split_lines};
use proptest::prelude::*;

/// Text made of the pieces YAML frontmatter is made of, so random input reaches deep into the
/// parser.
fn yamlish() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "a",
        "tags",
        "zażółć",
        "Łódź",
        "ĄĘ",
        "😀",
        "e\u{301}",
        "1",
        "-3.5",
        "1e3",
        "007",
        "true",
        "null",
        "~",
        ":",
        ": ",
        "::",
        "-",
        "- ",
        "[",
        "]",
        "{",
        "}",
        ",",
        "#",
        " #",
        "|",
        "|-",
        "|+",
        ">",
        ">-",
        "'",
        "''",
        "\"",
        "\\",
        "\\u0105",
        "\\uD83D",
        "\\x4",
        "\\U0001F600",
        "\\",
        " ",
        "  ",
        "\t",
        "\n",
        "\r\n",
        "\r",
        "\u{feff}",
        "\u{3000}",
        "\u{a0}",
        "\u{85}",
        "\u{2028}",
        "---",
        "...",
        "[[",
        "]]",
        "((",
        "))",
        "key",
        "k::",
        "?",
        "&",
        "*",
        "%",
        "@",
        "`",
        "!",
    ]);
    prop::collection::vec(piece, 0..60).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    #[test]
    fn nothing_panics(text in yamlish()) {
        let (map, keys) = parse_yaml_with_keys(&text);
        prop_assert!(keys.iter().all(|k| map.contains_key(k)));
        prop_assert_eq!(&parse_yaml(&text), &map);
        let r = parse_frontmatter(&text);
        prop_assert!(r.body_start <= text.len() && text.is_char_boundary(r.body_start));
        if let Some(fm) = find_frontmatter(&text) {
            prop_assert!(text.is_char_boundary(fm.yaml_start));
            prop_assert_eq!(&text[fm.yaml_start..fm.yaml_start + fm.yaml.len()], fm.yaml.as_str());
            prop_assert!(fm.body_start <= text.len() && text.is_char_boundary(fm.body_start));
        } else {
            prop_assert_eq!(r.body_start, 0);
        }
        for line in split_lines(&text) {
            let t = line.text;
            if let Some(p) = match_property_line(t) {
                prop_assert!(p.value_from <= p.value_to && p.value_to <= t.len());
                prop_assert!(t.is_char_boundary(p.value_from) && t.is_char_boundary(p.value_to));
                parse_property_value(&p.key, &t[p.value_from..p.value_to]);
            }
            if let Some(k) = split_yaml_key_line(t) {
                prop_assert!(k.colon < k.rest || k.rest == t.len());
                prop_assert!(t.is_char_boundary(k.rest));
            }
            let c = yaml_comment_start(t, 0);
            prop_assert!(t.is_char_boundary(c));
            parse_property_value("tags", t);
            names_from(&Value::String(t.to_string()), true);
        }
        is_yaml_mapping(&text);
        stringify_yaml(&map, &keys);
        frontmatter_properties(&map);
    }

    #[test]
    fn values_never_panic_names(text in yamlish()) {
        for value in parse_yaml(&text).values() {
            names_from(value, true);
            names_from(value, false);
        }
    }
}

// ---- single-key edits --------------------------------------------------------------------------

/// One frontmatter entry or a stray line, with `\n` breaks (the document's eol is set later).
fn fm_line() -> impl Strategy<Value = String> {
    let key = prop::sample::select(vec!["title", "tags", "zażółć", "\"q k\"", "a", "😀"]);
    let value = prop::sample::select(vec![
        "",
        " Dom",
        " żółw # c",
        " [a, b]",
        " [a,\n  b\n]",
        " {x: 1,\n}",
        "\n  - a\n  - b",
        "\n- a\n\n- b",
        " |\n  x\n\n  y",
        " 'it''s'",
        " \"a\\\"b\"",
        "\n  n: 1",
        " 1",
    ]);
    prop_oneof![
        4 => (key, value).prop_map(|(k, v)| format!("{k}:{v}")),
        1 => prop::sample::select(vec!["# komentarz", "", "  ", "  wcięta", "- luźna", "tekst"]).prop_map(String::from),
    ]
}

fn document() -> impl Strategy<Value = String> {
    (
        prop::collection::vec(fm_line(), 0..6),
        prop::sample::select(vec!["\n", "\r\n", "\r"]),
        prop::sample::select(vec!["", "\u{feff}"]),
        prop::sample::select(vec!["---", "...", "--- "]),
        prop::sample::select(vec![
            "",
            "Treść",
            "# Tytuł\nTreść\n",
            "---\nnie frontmatter",
        ]),
        prop::bool::weighted(0.9),
    )
        .prop_map(|(lines, eol, bom, close, body, with_fm)| {
            let mut out = String::from(bom);
            if with_fm {
                out += "---\n";
                for l in &lines {
                    out += l;
                    out += "\n";
                }
                out += close;
                out += "\n";
            }
            out += body;
            out.replace('\n', eol)
        })
}

fn edit_key() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "title",
        "tags",
        "zażółć",
        "q k",
        "a",
        "😀",
        "nowy",
        "Title",
    ])
    .prop_map(String::from)
}

fn edit_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        Just(Value::Bool(true)),
        Just(Value::Int(-12)),
        Just(Value::Double(2.5)),
        Just(Value::String("Żółw".into())),
        Just(Value::String("a: b # c".into())),
        Just(Value::String("dwie\nlinie\n".into())),
        Just(Value::List(vec![])),
        Just(Value::List(vec![Value::String("ą".into()), Value::Int(1)])),
        Just(Value::StringList(vec!["x, y".into()])),
        Just(Value::Map(VariantMap::from([(
            "k".to_string(),
            Value::String("v".into())
        )]))),
    ]
}

/// A comment line followed by a line that goes on with an entry — an indented one, or a `- `
/// item at column 0 (a block sequence value): the parser skips the comment and reads that line
/// into the entry before it, which the entry's lines do not reach (in the C++ too: `title:` /
/// `# c` / `  x` keeps reading `x` after the key is set to null). `title:` / `# c` / `- x` reads
/// the item the same way here.
fn comment_before_continuation(doc: &str) -> bool {
    let item = |text: &str| {
        let t = text.trim_end();
        t == "-" || t.starts_with("- ")
    };
    let lines = split_lines(doc);
    lines.windows(2).any(|w| {
        w[0].text.trim_start().starts_with('#')
            && (w[1].text.starts_with([' ', '\t']) || item(w[1].text))
    })
}

/// Byte offset where line `i` starts (the document's length past the last line).
fn line_start(content: &str, lines: &[Line<'_>], i: usize) -> usize {
    lines.get(i).map_or(content.len(), |l| l.start)
}

/// The edit's lines: `(from, to)` byte range the key's last entry takes (an insertion point when
/// the key is absent), or `None` without frontmatter.
fn key_region(content: &str, key: &str) -> Option<(usize, usize, bool)> {
    let fm = find_frontmatter(content)?;
    let lines = split_lines(content);
    let found = frontmatter_entries_of(&lines, fm.end_line, key);
    Some(match found.last() {
        Some(e) => (
            line_start(content, &lines, e.first),
            line_start(content, &lines, e.last),
            true,
        ),
        None => {
            let at = line_start(content, &lines, fm.end_line);
            (at, at, false)
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    #[test]
    fn set_changes_only_the_key_lines(doc in document(), key in edit_key(), value in edit_value()) {
        let out = set_frontmatter_value(&doc, &key, &value);
        prop_assert_eq!(&out, &set_frontmatter_value(&doc, &key, &value));
        let eol = detect_eol(&doc).as_str();
        let middle = match key_region(&doc, &key) {
            Some((from, to, _)) => {
                prop_assert!(out.starts_with(&doc[..from]));
                prop_assert!(out.ends_with(&doc[to..]));
                prop_assert!(out.len() >= from + doc.len() - to);
                out[from..out.len() - (doc.len() - to)].to_string()
            }
            None => {
                let bom = if doc.starts_with('\u{feff}') { 3 } else { 0 };
                prop_assert!(out.starts_with(&doc[..bom]));
                prop_assert!(out.ends_with(&doc[bom..]));
                let head = &out[bom..out.len() - (doc.len() - bom)];
                let open = format!("---{eol}");
                let close = format!("{eol}---{eol}");
                prop_assert!(head.starts_with(&open));
                prop_assert!(head.ends_with(&close));
                head.to_string()
            }
        };
        // The new lines end with the document's own line ending.
        prop_assert!(middle.ends_with(eol));
        for l in split_lines(&middle) {
            prop_assert!(l.eol.is_none() || l.eol.as_str() == eol);
        }
        // The value reads back from a document of well-formed entries.
        let parsed = parse_frontmatter(&out);
        let well_formed = find_frontmatter(&doc).is_none()
            || (!doc.contains(['\'', '"', '[', '{', '|']) && !comment_before_continuation(&doc));
        if well_formed && let Some(got) = parsed.data.get(&key) {
            let want = match &value {
                Value::StringList(l) => Value::List(l.iter().map(|s| Value::String(s.clone())).collect()),
                v => v.clone(),
            };
            prop_assert_eq!(got, &want);
        }
    }

    #[test]
    fn remove_drops_only_the_key_lines(doc in document(), key in edit_key()) {
        let out = remove_frontmatter_value(&doc, &key);
        match key_region(&doc, &key) {
            Some((from, to, true)) => {
                prop_assert_eq!(out, format!("{}{}", &doc[..from], &doc[to..]));
            }
            _ => prop_assert_eq!(out, doc),
        }
    }

    #[test]
    fn set_then_remove_restores_a_new_key(doc in document(), value in edit_value()) {
        // A key the document does not have: setting and removing it gives the document back.
        if find_frontmatter(&doc).is_some() {
            let out = set_frontmatter_value(&doc, "nowy-klucz", &value);
            prop_assert_eq!(remove_frontmatter_value(&out, "nowy-klucz"), doc);
        }
    }
}

// ---- stringify → parse ---------------------------------------------------------------------------

/// Strings the serializer must keep: Polish letters, emoji, quotes, YAML indicators, line breaks
/// and tabs. Not read back, in the C++ either (a block scalar takes its indentation from its
/// first line with content): a blank-only line inside a multi-line string, a multi-line string
/// whose first line with content starts with a blank; no `\r` is generated.
fn yaml_text() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "a", "Z", "ż", "ó", "ł", "ę", "😀", "1", "0", ".", " ", ":", ": ", "#", " #", "-", "- ",
        "[", "]", "{", "}", ",", "|", ">", "'", "\"", "\\", "\t", "\n", "yes", "null", "~", "true",
        "1e3", "007", "0x1F", "1:20", "&", "*", "!", "%", "@", "`", "?", "[[", "]]",
    ]);
    prop::collection::vec(piece, 0..12)
        .prop_map(|pieces| pieces.concat())
        .prop_filter(
            "a blank-only line in a multi-line string does not read back",
            |s| !s.contains('\n') || s.split('\n').all(|l| l.is_empty() || !l.trim().is_empty()),
        )
        .prop_filter("a block scalar's first line sets its indentation", |s| {
            !s.contains('\n')
                || !s
                    .split('\n')
                    .find(|l| !l.is_empty())
                    .is_some_and(|l| l.starts_with([' ', '\t']))
        })
}

fn scalar() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        (-9_007_199_254_740_991i64..=9_007_199_254_740_991).prop_map(Value::Int),
        // Integral doubles are written as integers ("3"), which read back as Int.
        (-1_000_000i64..1_000_000).prop_map(|n| Value::Double(n as f64 + 0.25)),
        Just(Value::Double(1e20)),
        Just(Value::Double(-1.5e-7)),
        yaml_text().prop_map(Value::String),
    ]
}

/// A key of a nested map: plain (a quoted key at the start of a `- ` item is read as a value, in
/// the C++ too).
fn plain_key() -> impl Strategy<Value = String> {
    "[a-zA-Ząęółżź][a-zA-Ząęółżź0-9_ -]{0,6}"
        .prop_map(|k| k.trim().to_string())
        .prop_filter("plain", |k| yaml_string(k) == *k)
}

fn value() -> impl Strategy<Value = Value> {
    scalar().prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::List),
            prop::collection::btree_map(plain_key(), inner, 0..4).prop_map(Value::Map),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    #[test]
    fn stringify_parse_round_trip(data in prop::collection::btree_map(yaml_text(), value(), 0..6)) {
        let out = stringify_frontmatter(&data, &[]);
        let parsed = parse_frontmatter(&format!("{out}body"));
        prop_assert_eq!(&parsed.data, &data, "{}", out);
        if !data.is_empty() {
            prop_assert_eq!(parsed.body_start, out.len());
        }
        let keys: Vec<String> = data.keys().rev().cloned().collect();
        let (again, read_keys) = parse_yaml_with_keys(&stringify_yaml(&data, &keys));
        prop_assert_eq!(&again, &data);
        prop_assert_eq!(read_keys, keys);
    }
}
