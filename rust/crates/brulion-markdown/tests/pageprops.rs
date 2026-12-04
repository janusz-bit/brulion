//! Port of `tests/core/markdown/tst_markdown_pageprops.cpp`: page properties as typed fields —
//! type inference, reading both property blocks, and the byte-preserving single-property edits of
//! the "Properties" panel. Carries every function: inferType, emptyFallback, names, read,
//! readValues, addTarget, set, remove, add, rename, listItems, convert, parseNumber, checkKey,
//! cleanItems, roundTrip, randomNeverBreaks.

use brulion_markdown::{
    PageProperties, PropertyEditStatus, PropertySource, PropertyType, Value, add_page_list_item,
    add_page_property, check_property_key, clean_list_item, convert_property_value,
    find_frontmatter, fixed_property_type, infer_property_type, page_list_items, parse_frontmatter,
    parse_number_input, parse_property_source, parse_property_type, parse_yaml,
    property_edit_status_name, property_type_name, read_page_properties, remove_page_list_item,
    remove_page_property, rename_page_property, set_page_property, stringify_yaml,
};

fn type_of(name: &str) -> PropertyType {
    parse_property_type(name).unwrap_or(PropertyType::Unsupported)
}

fn source_of(name: &str) -> PropertySource {
    parse_property_source(name).unwrap_or(PropertySource::Yaml)
}

/// A compact description of what read_page_properties found.
fn describe(p: &PageProperties) -> String {
    let mut parts = Vec::new();
    let block = |name: &str, b: &brulion_markdown::PagePropertyBlock| {
        let mut s = format!("{name}[{}-{}", b.first_line, b.last_line);
        if !b.problem.is_empty() {
            s += &format!(",{}", b.problem);
        }
        if !b.editable {
            s += ",ro";
        }
        s + "]"
    };
    if let Some(b) = &p.yaml {
        parts.push(block("yaml", b));
    }
    if let Some(b) = &p.logseq {
        parts.push(block("logseq", b));
    }
    for i in &p.items {
        let mut s = format!(
            "{}{}={}:{}",
            if i.source == PropertySource::Logseq {
                "~"
            } else {
                ""
            },
            i.key,
            property_type_name(i.kind),
            i.text
        );
        if i.empty {
            s += "!e";
        }
        if !i.editable {
            s += "!ro";
        }
        if i.multiline {
            s += "!ml";
        }
        if i.link_date {
            s += "!ld";
        }
        s += &format!("@{}", i.line.map_or(-1, |l| l as i64));
        parts.push(s);
    }
    parts.join(" | ")
}

/// The body after the frontmatter (the whole text without one).
fn body_of(content: &str) -> &str {
    match find_frontmatter(content) {
        Some(fm) => &content[fm.body_start..],
        None => content,
    }
}

/// The frontmatter mapping without `skip`, canonical.
fn keys_without(content: &str, skip: &[&str]) -> String {
    let mut data = parse_frontmatter(content).data;
    for k in skip {
        data.remove(*k);
    }
    stringify_yaml(&data, &[])
}

fn ll(n: i64) -> Value {
    Value::Int(n)
}

fn s(text: &str) -> Value {
    Value::String(text.into())
}

fn list(items: &[&str]) -> Value {
    Value::StringList(items.iter().map(|s| s.to_string()).collect())
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// ---- types ------------------------------------------------------------------------------------------

#[test]
fn infer_type() {
    // YAML: the value's source after "k: "; Logseq: the raw text.
    let rows: &[(&str, &str, &str, &str, &str)] = &[
        ("bool", "yaml", "gotowe", "true", "checkbox"),
        ("integer", "yaml", "liczba", "12", "number"),
        ("negative float", "yaml", "liczba", "-3.5", "number"),
        ("exponent", "yaml", "liczba", "1e3", "number"),
        ("quoted number", "yaml", "kod", "\"12\"", "text"),
        ("date", "yaml", "termin", "2026-10-28", "date"),
        ("invalid date", "yaml", "termin", "2026-02-30", "text"),
        ("polish date", "yaml", "termin", "28.10.2026", "text"),
        (
            "datetime T",
            "yaml",
            "kiedy",
            "2026-10-28T09:30",
            "datetime",
        ),
        (
            "datetime space",
            "yaml",
            "kiedy",
            "2026-10-28 09:30",
            "datetime",
        ),
        (
            "datetime seconds",
            "yaml",
            "kiedy",
            "2026-10-28T09:30:00",
            "datetime",
        ),
        ("flow list", "yaml", "lista", "[a, b]", "list"),
        ("empty list", "yaml", "lista", "[]", "list"),
        ("quoted link list", "yaml", "rel", "[\"[[Dom]]\"]", "list"),
        ("unquoted link", "yaml", "rel", "[[Dom]]", "list"),
        ("map", "yaml", "meta", "{a: 1}", "unsupported"),
        ("list of maps", "yaml", "meta", "[{a: 1}]", "unsupported"),
        ("nested list", "yaml", "meta", "[[a, b]]", "unsupported"),
        ("null", "yaml", "pusta", "", "text"),
        ("tags string", "yaml", "Tags", "\"#a #b\"", "tags"),
        ("alias", "yaml", "alias", "Dom", "aliases"),
        ("empty tags", "yaml", "tags", "", "tags"),
        ("text", "yaml", "tytuł", "Zażółć gęślą jaźń", "text"),
        ("block scalar", "yaml", "opis", "|\n  a\n  b", "text"),
        ("bool", "logseq", "done", "true", "checkbox"),
        ("bool any case", "logseq", "done", "FALSE", "checkbox"),
        ("integer", "logseq", "n", "12", "number"),
        ("negative", "logseq", "n", "-0.5", "number"),
        ("decimal comma", "logseq", "n", "3,5", "text"),
        ("thousands", "logseq", "n", "1 200", "text"),
        ("date", "logseq", "termin", "2026-10-28", "date"),
        ("date link", "logseq", "termin", "[[2026-10-28]]", "date"),
        (
            "datetime",
            "logseq",
            "kiedy",
            "2026-10-28 09:30",
            "datetime",
        ),
        ("links", "logseq", "rel", "[[A]], [[B]]", "list"),
        ("hash tags", "logseq", "rel", "#a, #b", "list"),
        (
            "text with comma",
            "logseq",
            "opis",
            "zwykły tekst, z przecinkiem",
            "text",
        ),
        ("tags", "logseq", "tags", "a, b", "tags"),
        ("empty", "logseq", "status", "", "text"),
    ];
    for &(row, source, key, value, kind) in rows {
        let src = source_of(source);
        let v = if src == PropertySource::Yaml {
            parse_yaml(&format!("k: {value}"))
                .remove("k")
                .unwrap_or_default()
        } else {
            s(value)
        };
        assert_eq!(
            property_type_name(infer_property_type(key, &v, src, PropertyType::Text)),
            kind,
            "row {row} ({source})"
        );
    }
}

#[test]
fn empty_fallback() {
    assert_eq!(
        infer_property_type(
            "x",
            &Value::Null,
            PropertySource::Yaml,
            PropertyType::Number
        ),
        PropertyType::Number
    );
    assert_eq!(
        infer_property_type("x", &s(""), PropertySource::Logseq, PropertyType::Date),
        PropertyType::Date
    );
    assert_eq!(
        infer_property_type(
            "aliases",
            &Value::Null,
            PropertySource::Yaml,
            PropertyType::Date
        ),
        PropertyType::Aliases
    );
}

#[test]
fn names() {
    use PropertyType::*;
    for t in [
        Text,
        Number,
        Checkbox,
        Date,
        DateTime,
        List,
        Tags,
        Aliases,
        Unsupported,
    ] {
        assert_eq!(parse_property_type(property_type_name(t)), Some(t));
    }
    assert_eq!(parse_property_type("DATE"), Some(Date));
    assert_eq!(parse_property_type("kolor"), None);
    assert_eq!(
        parse_property_source("logseq"),
        Some(PropertySource::Logseq)
    );
    assert_eq!(parse_property_source("toml"), None);
    assert_eq!(
        property_edit_status_name(PropertyEditStatus::KeyExists),
        "keyExists"
    );
    assert_eq!(fixed_property_type("Tag"), Some(Tags));
    assert_eq!(fixed_property_type("ALIAS"), Some(Aliases));
    assert_eq!(fixed_property_type("tagi"), None);
}

// ---- reading ----------------------------------------------------------------------------------------

#[test]
fn read() {
    let rows: &[(&str, &str, &str)] = &[
        (
            "all yaml types",
            "---\ntytuł: Dom\nliczba: 3\ngotowe: true\ntermin: 2026-10-28\nkiedy: 2026-10-28T09:30\n\
             tags: [a, \"#b\"]\naliases: Domek\nrel:\n  - [[Dom]]\n  - x\nbrulion: outline\n---\nTreść\n",
            "yaml[0-12] | tytuł=text:Dom@1 | liczba=number:3@2 | gotowe=checkbox:true@3 | \
             termin=date:2026-10-28@4 | kiedy=datetime:2026-10-28T09:30@5 | tags=tags:a, b@6 | \
             aliases=aliases:Domek@7 | rel=list:[[Dom]], x@8",
        ),
        (
            "logseq",
            "tags:: a, #b\nstatus:: w toku\nilość:: 3\n\n- x\n",
            "logseq[0-1] | ~tags=tags:a, b@0 | ~status=text:w toku@1",
        ),
        (
            "both blocks",
            "---\na: 1\n---\n\nb:: [[X]], [[Y]]\nc:: [[2026-10-28]]\n- c\n",
            "yaml[0-2] | logseq[4-5] | a=number:1@1 | ~b=list:[[X]], [[Y]]@4 | \
             ~c=date:[[2026-10-28]]!ld@5",
        ),
        (
            "bom logseq",
            "\u{feff}tags:: a\n",
            "logseq[0-0] | ~tags=tags:a@0",
        ),
        (
            "bom crlf yaml",
            "\u{feff}---\r\na: x\r\n---\r\nB",
            "yaml[0-2] | a=text:x@1",
        ),
        ("dots", "---\na: 1\n...\nB", "yaml[0-2] | a=number:1@1"),
        (
            "comments",
            "---\n# komentarz\na: x # c\n---\n",
            "yaml[0-3] | a=text:x@2",
        ),
        (
            "duplicates",
            "---\na: 1\nb: 2\na: 3\n---\n",
            "yaml[0-4] | a=number:3@1 | b=number:2@2",
        ),
        (
            "indented root",
            "---\n  a: 1\n  b: 2\n---\n",
            "yaml[0-3,indented,ro] | a=number:1!ro@-1 | b=number:2!ro@-1",
        ),
        (
            "horizontal rules",
            "---\nżółw\n---\n",
            "yaml[0-2,notMapping,ro]",
        ),
        ("unclosed", "---\nżółw\n", ""),
        (
            "comment before logseq",
            "%%komentarz%%\ntags:: a\n",
            "logseq[1-1] | ~tags=tags:a@1",
        ),
        (
            "comment in value",
            "status:: w toku %%notatka%%\n",
            "logseq[0-0] | ~status=text:w toku@0",
        ),
        (
            "polish key",
            "---\nźródło: Wikipedia\n---\n",
            "yaml[0-2] | źródło=text:Wikipedia@1",
        ),
        (
            "multi-line",
            "---\nopis: |\n  a\n  b\n---\n",
            "yaml[0-4] | opis=text:a b!ml@1",
        ),
        (
            "map",
            "---\nmeta:\n  a: 1\n---\n",
            "yaml[0-3] | meta=unsupported:{…}!ro@1",
        ),
        (
            "empty values",
            "---\na:\ntags:\nl: []\n---\n",
            "yaml[0-4] | a=text:!e@1 | tags=tags:!e@2 | l=list:!e@3",
        ),
        (
            "only the note mode",
            "---\nbrulion: document\n---\n",
            "yaml[0-2]",
        ),
        (
            "shortest double",
            "---\nx: 2.50\n---\n",
            "yaml[0-2] | x=number:2.5@1",
        ),
        (
            "logseq empty",
            "status::\n",
            "logseq[0-0] | ~status=text:!e@0",
        ),
        (
            "logseq checkbox number",
            "done:: TRUE\nn:: -0.5\n",
            "logseq[0-1] | ~done=checkbox:TRUE@0 | ~n=number:-0.5@1",
        ),
        (
            "row body without newline",
            "---\na: [x, y]\n---",
            "yaml[0-2] | a=list:x, y@1",
        ),
        ("no properties", "# Tytuł\n\n- a\n", ""),
    ];
    for &(row, content, expected) in rows {
        assert_eq!(
            describe(&read_page_properties(content)),
            expected,
            "row {row}"
        );
    }
}

#[test]
fn read_values() {
    let p = read_page_properties(
        "---\nn: 3\nd: 2.5\nok: false\nl:\n  - [[Dom]]\n  - 12\ntags: \"#a #b\"\n---\nrel:: [[A]], #b\n",
    );
    assert_eq!(p.items.len(), 6);
    assert_eq!(p.items[0].value, ll(3));
    assert_eq!(p.items[1].value, Value::Double(2.5));
    assert_eq!(p.items[2].value, Value::Bool(false));
    assert_eq!(p.items[3].items, strings(&["[[Dom]]", "12"]));
    assert_eq!(p.items[4].items, strings(&["a", "b"]));
    assert_eq!(p.items[5].items, strings(&["[[A]]", "#b"]));
    assert!(std::ptr::eq(
        p.find(PropertySource::Logseq, "REL").expect("REL"),
        &p.items[5]
    ));
    assert!(p.find(PropertySource::Yaml, "N").is_none());
    assert_eq!(
        page_list_items(&p, PropertyType::Tags),
        strings(&["a", "b"])
    );
}

#[test]
fn add_target() {
    assert_eq!(
        read_page_properties("# x").add_target(),
        PropertySource::Yaml
    );
    assert!(read_page_properties("# x").can_add());
    assert_eq!(
        read_page_properties("tags:: a\n").add_target(),
        PropertySource::Logseq
    );
    assert_eq!(
        read_page_properties("---\nbrulion: outline\n---\ntags:: a\n").add_target(),
        PropertySource::Yaml
    );
    assert!(!read_page_properties("---\n  a: 1\n---\n").can_add());
    assert!(!read_page_properties("---\nżółw\n---\n").can_add());
}

// ---- setting ----------------------------------------------------------------------------------------

struct SetRow {
    name: &'static str,
    source: &'static str,
    content: String,
    key: String,
    value: Value,
    kind: &'static str,
    expected: String,
    status: &'static str,
}

fn set_rows() -> Vec<SetRow> {
    let mut rows = Vec::new();
    let mut row = |name: &'static str,
                   source: &'static str,
                   content: &str,
                   key: &str,
                   value: Value,
                   kind: &'static str,
                   expected: &str,
                   status: &'static str| {
        rows.push(SetRow {
            name,
            source,
            content: content.into(),
            key: key.into(),
            value,
            kind,
            expected: if status == "changed" {
                expected.into()
            } else {
                content.into()
            },
            status,
        });
    };
    let y = "yaml";
    let l = "logseq";
    let c = "changed";
    let none = Value::Null;
    // Replacing in place: the key part and a comment of the line stay as written.
    row(
        "replace keeps key and comment",
        y,
        "---\nStatus :  stary   # komentarz\nb: 1\n---\nx\n",
        "Status",
        s("nowy"),
        "text",
        "---\nStatus : nowy   # komentarz\nb: 1\n---\nx\n",
        c,
    );
    row(
        "quoted key",
        y,
        "---\n\"klucz: z dwukropkiem\": x\n---\n",
        "klucz: z dwukropkiem",
        s("wartość"),
        "text",
        "---\n\"klucz: z dwukropkiem\": wartość\n---\n",
        c,
    );
    row(
        "y is a boolean elsewhere",
        y,
        "---\na: x\n---\n",
        "a",
        s("y"),
        "text",
        "---\na: \"y\"\n---\n",
        c,
    );
    row(
        "polish key and value",
        y,
        "---\nźródło: Wikipedia\n---\n",
        "źródło",
        s("Zażółć gęślą jaźń"),
        "text",
        "---\nźródło: Zażółć gęślą jaźń\n---\n",
        c,
    );
    row(
        "null value",
        y,
        "---\na:\nb: 1\n---\n",
        "a",
        s("x"),
        "text",
        "---\na: x\nb: 1\n---\n",
        c,
    );
    row(
        "block scalar replaced",
        y,
        "---\nopis: |\n  stary\n  tekst\nb: 1\n---\n",
        "opis",
        s("nowy"),
        "text",
        "---\nopis: nowy\nb: 1\n---\n",
        c,
    );
    row(
        "duplicates dropped",
        y,
        "---\na: 1\nb: 2\na: 3\n---\n",
        "a",
        ll(4),
        "number",
        "---\na: 4\nb: 2\n---\n",
        c,
    );
    row(
        "crlf replace",
        y,
        "---\r\na: 1\r\n---\r\nB\r\n",
        "a",
        ll(2),
        "number",
        "---\r\na: 2\r\n---\r\nB\r\n",
        c,
    );
    // Appending a key before the closing delimiter.
    row(
        "append",
        y,
        "---\ntitle: Dom\n---\nBody\n",
        "status",
        s("w toku"),
        "text",
        "---\ntitle: Dom\nstatus: w toku\n---\nBody\n",
        c,
    );
    row(
        "append crlf",
        y,
        "---\r\ntitle: Ćma\r\n---\r\n",
        "a",
        s("b"),
        "text",
        "---\r\ntitle: Ćma\r\na: b\r\n---\r\n",
        c,
    );
    row(
        "append mixed",
        y,
        "---\ntitle: a\r\n---\nx\n",
        "b",
        s("c"),
        "text",
        "---\ntitle: a\r\nb: c\r\n---\nx\n",
        c,
    );
    row(
        "append dots",
        y,
        "--- \na: 1\n... \nBody",
        "b",
        ll(2),
        "number",
        "--- \na: 1\nb: 2\n... \nBody",
        c,
    );
    row(
        "append to empty block",
        y,
        "---\n---\nBody",
        "a",
        s("x"),
        "text",
        "---\na: x\n---\nBody",
        c,
    );
    row(
        "append bom",
        y,
        "\u{feff}---\ntags: x\n---\n",
        "a",
        s("b"),
        "text",
        "\u{feff}---\ntags: x\na: b\n---\n",
        c,
    );
    row(
        "append at the end",
        y,
        "---\na: 1\n---",
        "b",
        s("x"),
        "text",
        "---\na: 1\nb: x\n---",
        c,
    );
    row(
        "append after a comment",
        y,
        "---\n# tylko komentarz\n---\n",
        "a",
        ll(1),
        "number",
        "---\n# tylko komentarz\na: 1\n---\n",
        c,
    );
    row(
        "nested key is another key",
        y,
        "---\nmeta:\n  status: x\n---\n",
        "status",
        s("nowy"),
        "text",
        "---\nmeta:\n  status: x\nstatus: nowy\n---\n",
        c,
    );
    // A page without frontmatter gets one.
    row(
        "create",
        y,
        "# Tytuł\n\nTreść\n",
        "status",
        s("w toku"),
        "text",
        "---\nstatus: w toku\n---\n# Tytuł\n\nTreść\n",
        c,
    );
    row(
        "create in empty note",
        y,
        "",
        "a",
        s("x"),
        "text",
        "---\na: x\n---\n",
        c,
    );
    row(
        "create bom",
        y,
        "\u{feff}Treść",
        "a",
        s("x"),
        "text",
        "\u{feff}---\na: x\n---\nTreść",
        c,
    );
    row(
        "create no final newline",
        y,
        "x",
        "a",
        s("b"),
        "text",
        "---\na: b\n---\nx",
        c,
    );
    row(
        "create lone cr",
        y,
        "a\rb",
        "a",
        s("x"),
        "text",
        "---\ra: x\r---\ra\rb",
        c,
    );
    row(
        "create crlf",
        y,
        "- a\r\n",
        "tags",
        list(&["x"]),
        "tags",
        "---\r\ntags:\r\n  - x\r\n---\r\n- a\r\n",
        c,
    );
    row(
        "create before unclosed dashes",
        y,
        "---\nżółw\n",
        "a",
        s("x"),
        "text",
        "---\na: x\n---\n---\nżółw\n",
        c,
    );
    // Quoting what another YAML reader would read differently.
    row(
        "yes quoted",
        y,
        "---\na: x\n---\n",
        "a",
        s("yes"),
        "text",
        "---\na: \"yes\"\n---\n",
        c,
    );
    row(
        "true quoted",
        y,
        "---\na: x\n---\n",
        "a",
        s("true"),
        "text",
        "---\na: \"true\"\n---\n",
        c,
    );
    row(
        "number text quoted",
        y,
        "---\na: x\n---\n",
        "a",
        s("12"),
        "text",
        "---\na: \"12\"\n---\n",
        c,
    );
    row(
        "link quoted",
        y,
        "---\na: x\n---\n",
        "a",
        s("[[Dom]]"),
        "text",
        "---\na: \"[[Dom]]\"\n---\n",
        c,
    );
    row(
        "colon quoted",
        y,
        "---\na: x\n---\n",
        "a",
        s("a: b"),
        "text",
        "---\na: \"a: b\"\n---\n",
        c,
    );
    row(
        "hash quoted",
        y,
        "---\na: x\n---\n",
        "a",
        s("#x"),
        "text",
        "---\na: \"#x\"\n---\n",
        c,
    );
    row(
        "ends trimmed",
        y,
        "---\na: x\n---\n",
        "a",
        s("  lead  "),
        "text",
        "---\na: lead\n---\n",
        c,
    );
    row(
        "tak stays plain",
        y,
        "---\na: x\n---\n",
        "a",
        s("tak"),
        "text",
        "---\na: tak\n---\n",
        c,
    );
    row(
        "multi-line",
        y,
        "---\na: x\nb: 1\n---\n",
        "a",
        s("linia 1\nlinia 2"),
        "text",
        "---\na: |-\n  linia 1\n  linia 2\nb: 1\n---\n",
        c,
    );
    row(
        "multi-line crlf",
        y,
        "---\r\na: x\r\n---\r\n",
        "a",
        s("ż\r\nź"),
        "text",
        "---\r\na: |-\r\n  ż\r\n  ź\r\n---\r\n",
        c,
    );
    row(
        "empty text",
        y,
        "---\na: x # c\n---\n",
        "a",
        s(""),
        "text",
        "---\na: # c\n---\n",
        c,
    );
    // A text committed as it was keeps its form (the field trims the ends of what it holds).
    row(
        "block scalar committed unchanged",
        y,
        "---\nnotatka: |\n  linia 1\n  linia 2\nkoszt: 5\n---\n",
        "notatka",
        s("linia 1\nlinia 2\n"),
        "text",
        "",
        "unchanged",
    );
    row(
        "block scalar committed trimmed",
        y,
        "---\nnotatka: |\r\n  żółw\r\n  jaźń\r\n---\r\n",
        "notatka",
        s("żółw\njaźń"),
        "text",
        "",
        "unchanged",
    );
    row(
        "quoted blanks committed unchanged",
        y,
        "---\ntytul: \" a \"\n---\n",
        "tytul",
        s(" a "),
        "text",
        "",
        "unchanged",
    );
    row(
        "quoted blanks committed trimmed",
        y,
        "---\ntytul: \" a \"\n---\n",
        "tytul",
        s("a"),
        "text",
        "",
        "unchanged",
    );
    row(
        "block scalar changed",
        y,
        "---\nnotatka: |\n  linia 1\n---\n",
        "notatka",
        s("linia 1\nlinia 2"),
        "text",
        "---\nnotatka: |-\n  linia 1\n  linia 2\n---\n",
        c,
    );
    // Comment lines under a value written on its key line stay with the key.
    row(
        "comment line under the value kept",
        y,
        "---\nstatus: a\n  # uwaga do kosztu\nkoszt: 1\n---\n",
        "status",
        s("b"),
        "text",
        "---\nstatus: b\n  # uwaga do kosztu\nkoszt: 1\n---\n",
        c,
    );
    row(
        "comment lines and blank kept crlf",
        y,
        "---\r\nstatus: a # c\r\n  # ż\r\n\r\n  # ź\r\nb: 1\r\n---\r\n",
        "status",
        s("Zażółć"),
        "text",
        "---\r\nstatus: Zażółć # c\r\n  # ż\r\n\r\n  # ź\r\nb: 1\r\n---\r\n",
        c,
    );
    row(
        "comment line under an empty value kept",
        y,
        "---\nstatus:\n  # do uzupełnienia\n---\n",
        "status",
        s("x"),
        "text",
        "---\nstatus: x\n  # do uzupełnienia\n---\n",
        c,
    );
    row(
        "comment line kept when emptied",
        y,
        "---\nkoszt: 5\n  # netto\n---\n",
        "koszt",
        Value::Null,
        "number",
        "---\nkoszt:\n  # netto\n---\n",
        c,
    );
    row(
        "comment line kept under a new list",
        y,
        "---\nl: a\n  # uwaga\nb: 1\n---\n",
        "l",
        list(&["a", "b"]),
        "list",
        "---\nl:\n  - a\n  - b\n  # uwaga\nb: 1\n---\n",
        c,
    );
    row(
        "comment line kept under a flow list",
        y,
        "---\nl: [\"a\"] # c\n  # uwaga\n---\n",
        "l",
        list(&["a", "b"]),
        "list",
        "---\nl: [\"a\", b] # c\n  # uwaga\n---\n",
        c,
    );
    row(
        "block scalar lines are no comments",
        y,
        "---\nopis: |\n  # nagłówek\n  tekst\n---\n",
        "opis",
        s("nowy"),
        "text",
        "---\nopis: nowy\n---\n",
        c,
    );
    // Under a new block scalar a comment line would read as its text: it goes with the old value.
    row(
        "comment line under a new block scalar",
        y,
        "---\nopis: a\n  # uwaga\nb: 1\n---\n",
        "opis",
        s("żółw\njaźń"),
        "text",
        "---\nopis: |-\n  żółw\n  jaźń\nb: 1\n---\n",
        c,
    );
    // Numbers, checkboxes, dates.
    row(
        "decimal comma",
        y,
        "---\na: 1\n---\n",
        "a",
        s("3,5"),
        "number",
        "---\na: 3.5\n---\n",
        c,
    );
    row(
        "thousands",
        y,
        "---\na: 1\n---\n",
        "a",
        s("1 200"),
        "number",
        "---\na: 1200\n---\n",
        c,
    );
    row(
        "not a number",
        y,
        "---\na: 1\n---\n",
        "a",
        s("abc"),
        "number",
        "",
        "invalidValue",
    );
    row(
        "same number",
        y,
        "---\na: 3.5\n---\n",
        "a",
        s("3,5"),
        "number",
        "",
        "unchanged",
    );
    row(
        "empty number",
        y,
        "---\na: 1\n---\n",
        "a",
        s(""),
        "number",
        "---\na:\n---\n",
        c,
    );
    row(
        "checkbox",
        y,
        "---\na: false\n---\n",
        "a",
        Value::Bool(true),
        "checkbox",
        "---\na: true\n---\n",
        c,
    );
    row(
        "checkbox from text",
        y,
        "---\n---\n",
        "gotowe",
        s("false"),
        "checkbox",
        "---\ngotowe: false\n---\n",
        c,
    );
    row(
        "checkbox invalid",
        y,
        "---\na: false\n---\n",
        "a",
        s("może"),
        "checkbox",
        "",
        "invalidValue",
    );
    row(
        "date",
        y,
        "---\nt: x\n---\n",
        "t",
        s("2026-10-28"),
        "date",
        "---\nt: 2026-10-28\n---\n",
        c,
    );
    row(
        "not a date",
        y,
        "---\nt: x\n---\n",
        "t",
        s("28.10.2026"),
        "date",
        "",
        "invalidValue",
    );
    row(
        "datetime new",
        y,
        "---\nt: x\n---\n",
        "t",
        s("2026-10-28 09:30"),
        "datetime",
        "---\nt: 2026-10-28T09:30\n---\n",
        c,
    );
    row(
        "datetime keeps space",
        y,
        "---\nt: 2026-10-27 08:00\n---\n",
        "t",
        s("2026-10-28T09:30"),
        "datetime",
        "---\nt: 2026-10-28 09:30\n---\n",
        c,
    );
    row(
        "datetime keeps seconds",
        y,
        "---\nt: 2026-10-27T08:00:15\n---\n",
        "t",
        s("2026-10-28 09:30"),
        "datetime",
        "---\nt: 2026-10-28T09:30:00\n---\n",
        c,
    );
    // Lists keep their style.
    row(
        "block list indent 0",
        y,
        "---\ntags:\n- a\n- b\n---\n",
        "tags",
        list(&["a", "b", "c"]),
        "tags",
        "---\ntags:\n- a\n- b\n- c\n---\n",
        c,
    );
    row(
        "block list item kept",
        y,
        "---\nlista:\n  - \"x\"  # pierwszy\n  - y\n---\n",
        "lista",
        list(&["x", "z"]),
        "list",
        "---\nlista:\n  - \"x\"  # pierwszy\n  - z\n---\n",
        c,
    );
    row(
        "block list fewer",
        y,
        "---\ntags:\n  - a\n  - b\n---\n",
        "tags",
        list(&["b"]),
        "tags",
        "---\ntags:\n  - b\n---\n",
        c,
    );
    row(
        "block list unquoted link kept",
        y,
        "---\nrel:\n  - [[Dom]]\n---\n",
        "rel",
        list(&["[[Dom]]", "[[Ogród]]"]),
        "list",
        "---\nrel:\n  - [[Dom]]\n  - \"[[Ogród]]\"\n---\n",
        c,
    );
    row(
        "block list dash spacing",
        y,
        "---\nl:\n  -   x\n---\n",
        "l",
        list(&["x", "w"]),
        "list",
        "---\nl:\n  -   x\n  -   w\n---\n",
        c,
    );
    row(
        "flow list stays flow",
        y,
        "---\nlista: [a, \"b\"]\n---\n",
        "lista",
        list(&["a", "b", "c, d"]),
        "list",
        "---\nlista: [a, \"b\", \"c, d\"]\n---\n",
        c,
    );
    row(
        "flow list over lines",
        y,
        "---\nlista: [a,\n  b]\nc: 1\n---\n",
        "lista",
        list(&["a", "b", "c"]),
        "list",
        "---\nlista: [a, b, c]\nc: 1\n---\n",
        c,
    );
    row(
        "scalar tags become a block list",
        y,
        "---\ntags: a, b\n---\n",
        "tags",
        list(&["a", "b", "c"]),
        "tags",
        "---\ntags:\n  - a\n  - b\n  - c\n---\n",
        c,
    );
    row(
        "new list follows block style",
        y,
        "---\nx:\n- a\n---\n",
        "l",
        list(&["w"]),
        "list",
        "---\nx:\n- a\nl:\n- w\n---\n",
        c,
    );
    row(
        "empty list",
        y,
        "---\nlista: [a]\n---\n",
        "lista",
        list(&[]),
        "list",
        "---\nlista: []\n---\n",
        c,
    );
    row(
        "empty list keeps its type",
        y,
        "---\nlista:\n---\n",
        "lista",
        list(&[]),
        "list",
        "---\nlista: []\n---\n",
        c,
    );
    row(
        "tags lose hash",
        y,
        "---\ntags: []\n---\n",
        "tags",
        list(&["#dom"]),
        "tags",
        "---\ntags:\n  - dom\n---\n",
        c,
    );
    row(
        "polish items deduplicated",
        y,
        "---\nlista:\n  - Łódź\n---\n",
        "lista",
        list(&["Łódź", "żółw", "Żółw"]),
        "list",
        "---\nlista:\n  - Łódź\n  - żółw\n---\n",
        c,
    );
    row(
        "same list",
        y,
        "---\ntags: [a, b]\n---\n",
        "tags",
        list(&["a", "b"]),
        "tags",
        "",
        "unchanged",
    );
    row(
        "same text",
        y,
        "---\na: \"x\"\n---\n",
        "a",
        s("x"),
        "text",
        "",
        "unchanged",
    );
    row(
        "bad alias",
        y,
        "---\naliases: []\n---\n",
        "aliases",
        list(&["a|b"]),
        "aliases",
        "",
        "invalidValue",
    );
    // Refused.
    row(
        "indented root",
        y,
        "---\n  a: 1\n---\n",
        "b",
        s("x"),
        "text",
        "",
        "unsafe",
    );
    row(
        "not a mapping",
        y,
        "---\nżółw\n---\n",
        "a",
        s("x"),
        "text",
        "",
        "unsafe",
    );
    row(
        "reserved",
        y,
        "---\na: 1\n---\n",
        "brulion",
        s("outline"),
        "text",
        "",
        "reserved",
    );
    row(
        "reserved any case",
        y,
        "---\na: 1\n---\n",
        "Brulion",
        s("x"),
        "text",
        "",
        "reserved",
    );
    row(
        "key exists in another case",
        y,
        "---\nStatus: a\n---\n",
        "status",
        s("b"),
        "text",
        "",
        "keyExists",
    );
    row(
        "key exists in logseq lines",
        y,
        "---\na: 1\n---\nstatus:: a\n",
        "Status",
        s("b"),
        "text",
        "",
        "keyExists",
    );
    row(
        "empty key",
        y,
        "---\na: 1\n---\n",
        "",
        s("b"),
        "text",
        "",
        "invalidKey",
    );
    row(
        "key with line break",
        y,
        "---\na: 1\n---\n",
        "a\nb",
        s("b"),
        "text",
        "",
        "invalidKey",
    );

    row(
        "replace",
        l,
        "status:: stary\n\n- x\n",
        "status",
        s("nowy"),
        "text",
        "status:: nowy\n\n- x\n",
        c,
    );
    row(
        "fill empty",
        l,
        "status::\n- x\n",
        "status",
        s("w toku"),
        "text",
        "status:: w toku\n- x\n",
        c,
    );
    row(
        "set empty",
        l,
        "status:: x\n- y\n",
        "status",
        s(""),
        "text",
        "status::\n- y\n",
        c,
    );
    row(
        "case-insensitive key",
        l,
        "Status:: x\n",
        "status",
        s("y"),
        "text",
        "Status:: y\n",
        c,
    );
    row(
        "add",
        l,
        "tags:: a\n\n- x\n",
        "status",
        s("nowy"),
        "text",
        "tags:: a\nstatus:: nowy\n\n- x\n",
        c,
    );
    row(
        "add crlf",
        l,
        "tags:: a\r\n- x\r\n",
        "status",
        s("nowy"),
        "text",
        "tags:: a\r\nstatus:: nowy\r\n- x\r\n",
        c,
    );
    row(
        "add after last line",
        l,
        "status:: a",
        "b",
        s("c"),
        "text",
        "status:: a\nb:: c",
        c,
    );
    row(
        "bom",
        l,
        "\u{feff}tags:: a\n",
        "tags",
        list(&["a", "b"]),
        "tags",
        "\u{feff}tags:: a, b\n",
        c,
    );
    row(
        "links",
        l,
        "rel:: [[a]], [[b]]\n",
        "rel",
        list(&["[[a]]", "[[b]]", "c"]),
        "list",
        "rel:: [[a]], [[b]], [[c]]\n",
        c,
    );
    row(
        "tag with comma",
        l,
        "tags:: a, b\n",
        "tags",
        list(&["a", "b", "c, d"]),
        "tags",
        "tags:: a, b, [[c, d]]\n",
        c,
    );
    row(
        "hash style kept",
        l,
        "tags:: #a, #b\n",
        "tags",
        list(&["a", "b", "c"]),
        "tags",
        "tags:: #a, #b, #c\n",
        c,
    );
    row(
        "line break becomes space",
        l,
        "opis:: x\n",
        "opis",
        s("a\nb"),
        "text",
        "opis:: a b\n",
        c,
    );
    row(
        "date link kept",
        l,
        "termin:: [[2026-10-27]]\n",
        "termin",
        s("2026-10-28"),
        "date",
        "termin:: [[2026-10-28]]\n",
        c,
    );
    row(
        "number",
        l,
        "ilosc:: 3\n",
        "ilosc",
        s("3,5"),
        "number",
        "ilosc:: 3.5\n",
        c,
    );
    row(
        "checkbox",
        l,
        "done:: false\n",
        "done",
        Value::Bool(true),
        "checkbox",
        "done:: true\n",
        c,
    );
    row(
        "same value",
        l,
        "status:: x\n",
        "status",
        s("x"),
        "text",
        "",
        "unchanged",
    );
    row(
        "polish key",
        l,
        "tags:: a\n",
        "źródło",
        s("x"),
        "text",
        "",
        "invalidKey",
    );
    row(
        "key in yaml",
        l,
        "---\nstatus: a\n---\ntags:: x\n",
        "Status",
        s("b"),
        "text",
        "",
        "keyExists",
    );
    row(
        "comment would swallow lines",
        l,
        "a:: 1\nb:: 2\n\n- tekst %%x%%\n",
        "a",
        s("%%"),
        "text",
        "",
        "unsafe",
    );
    row(
        "no logseq lines",
        l,
        "# x\n",
        "a",
        s("b"),
        "text",
        "",
        "notFound",
    );
    // A value committed as it was keeps its form.
    row(
        "number as written",
        l,
        "ilosc:: 1.50\n",
        "ilosc",
        s("1.50"),
        "number",
        "",
        "unchanged",
    );
    row(
        "number leading zeros",
        l,
        "ilosc:: 007\n",
        "ilosc",
        s("007"),
        "number",
        "",
        "unchanged",
    );
    row(
        "number plus",
        l,
        "ilosc:: +5\n",
        "ilosc",
        s("+5"),
        "number",
        "",
        "unchanged",
    );
    row(
        "number same value",
        l,
        "ilosc:: 1.50\n",
        "ilosc",
        Value::Double(1.5),
        "number",
        "",
        "unchanged",
    );
    row(
        "number changed",
        l,
        "ilosc:: 1.50\n",
        "ilosc",
        s("1,75"),
        "number",
        "ilosc:: 1.75\n",
        c,
    );
    row(
        "text number becomes one",
        l,
        "ilosc:: 1,5\n",
        "ilosc",
        Value::Double(1.5),
        "number",
        "ilosc:: 1.5\n",
        c,
    );
    row(
        "checkbox as written",
        l,
        "done:: TRUE\n",
        "done",
        Value::Bool(true),
        "checkbox",
        "",
        "unchanged",
    );
    // A list is links and tags: a text's parts become links.
    row(
        "text becomes a list",
        l,
        "autorzy:: a, b\n",
        "autorzy",
        list(&["a", "b"]),
        "list",
        "autorzy:: [[a]], [[b]]\n",
        c,
    );
    row(
        "polish list",
        l,
        "miejsca:: Łódź\n",
        "miejsca",
        list(&["Łódź", "#żółw"]),
        "list",
        "miejsca:: [[Łódź]], #żółw\n",
        c,
    );
    row(
        "list item no link can hold",
        l,
        "rel:: [[a]]\n",
        "rel",
        list(&["[[a]]", "x]]y"]),
        "list",
        "",
        "invalidValue",
    );
    let _ = none;
    rows
}

#[test]
fn set() {
    for r in set_rows() {
        let src = source_of(r.source);
        let out = set_page_property(&r.content, src, &r.key, &r.value, type_of(r.kind));
        let row = format!("{} ({})", r.name, r.source);
        assert_eq!(property_edit_status_name(out.status), r.status, "row {row}");
        assert_eq!(out.content, r.expected, "row {row}");
        if out.status == PropertyEditStatus::Changed {
            // Idempotent: setting it again changes nothing.
            let props = read_page_properties(&out.content);
            assert!(props.find(src, &r.key).is_some(), "row {row}");
            let again = set_page_property(&out.content, src, &r.key, &r.value, type_of(r.kind));
            assert_eq!(
                property_edit_status_name(again.status),
                "unchanged",
                "row {row}: again"
            );
            if r.source == "yaml" && find_frontmatter(&r.content).is_some() {
                assert_eq!(body_of(&out.content), body_of(&r.content), "row {row}");
                assert_eq!(
                    keys_without(&out.content, &[&r.key]),
                    keys_without(&r.content, &[&r.key]),
                    "row {row}"
                );
            }
        }
    }
}

// ---- removing ---------------------------------------------------------------------------------------

#[test]
fn remove() {
    let y = "yaml";
    let l = "logseq";
    let c = "changed";
    let rows: &[(&str, &str, &str, &str, &str, &str)] = &[
        (
            "only key",
            y,
            "---\nstatus: x\n---\nBody\n",
            "status",
            "Body\n",
            c,
        ),
        (
            "among others",
            y,
            "---\na: 1\nstatus: x\nb: 2\n---\n",
            "status",
            "---\na: 1\nb: 2\n---\n",
            c,
        ),
        (
            "note mode stays",
            y,
            "---\nbrulion: outline\nstatus: x\n---\nB",
            "status",
            "---\nbrulion: outline\n---\nB",
            c,
        ),
        (
            "duplicates",
            y,
            "---\na: 1\nx: 1\na: 2\n---\n",
            "a",
            "---\nx: 1\n---\n",
            c,
        ),
        (
            "comment kept",
            y,
            "---\n# k\na: 1\n---\nx",
            "a",
            "---\n# k\n---\nx",
            c,
        ),
        (
            "list entry",
            y,
            "---\ntags:\n  - a\n  - b\nc: 1\n---\n",
            "tags",
            "---\nc: 1\n---\n",
            c,
        ),
        (
            "body starts with a block",
            y,
            "---\na: 1\n---\n---\ntitle: x\n---\nbody\n",
            "a",
            "---\n---\n---\ntitle: x\n---\nbody\n",
            c,
        ),
        ("bom", y, "\u{feff}---\na: 1\n---\nŻ", "a", "\u{feff}Ż", c),
        (
            "crlf",
            y,
            "---\r\na: 1\r\nb: 2\r\n---\r\nB\r\n",
            "a",
            "---\r\nb: 2\r\n---\r\nB\r\n",
            c,
        ),
        ("not found", y, "---\na: 1\n---\n", "b", "", "notFound"),
        ("no frontmatter", y, "# a\n", "b", "", "notFound"),
        ("unsafe", y, "---\n  a: 1\n---\n", "a", "", "unsafe"),
        (
            "reserved",
            y,
            "---\nbrulion: outline\n---\n",
            "brulion",
            "",
            "reserved",
        ),
        (
            "logseq only line",
            l,
            "tags:: x\n\n- a\n",
            "tags",
            "- a\n",
            c,
        ),
        (
            "logseq among others",
            l,
            "a:: 1\nb:: 2\n\n- x\n",
            "a",
            "b:: 2\n\n- x\n",
            c,
        ),
        ("logseq last line", l, "a:: 1\nb:: 2", "b", "a:: 1", c),
        (
            "logseq after yaml",
            l,
            "---\nx: 1\n---\ntags:: a\n",
            "tags",
            "---\nx: 1\n---\n",
            c,
        ),
        (
            "logseq bom",
            l,
            "\u{feff}tags:: x\n\nB",
            "tags",
            "\u{feff}B",
            c,
        ),
        ("logseq any case", l, "Tags:: x\n", "tags", "", c),
        (
            "logseq duplicates",
            l,
            "a:: 1\nb:: 2\na:: 3\n",
            "a",
            "b:: 2\n",
            c,
        ),
        ("logseq not found", l, "a:: 1\n", "b", "", "notFound"),
        // The body must not start a frontmatter of its own (a rule and a heading would hide).
        (
            "logseq body starts with a rule",
            l,
            "status:: a\n\n---\nfoo: bar\n---\ntekst\n",
            "status",
            "\n---\nfoo: bar\n---\ntekst\n",
            c,
        ),
        (
            "logseq rule right after",
            l,
            "status:: a\n---\nfoo: bar\n---\ntekst\n",
            "status",
            "\n---\nfoo: bar\n---\ntekst\n",
            c,
        ),
        (
            "logseq rule after two lines crlf",
            l,
            "a:: 1\r\nb:: 2\r\n---\r\nż: ź\r\n---\r\n",
            "b",
            "a:: 1\r\n---\r\nż: ź\r\n---\r\n",
            c,
        ),
        (
            "logseq bom rule",
            l,
            "\u{feff}status:: a\n---\nfoo: bar\n---\n",
            "status",
            "\u{feff}\n---\nfoo: bar\n---\n",
            c,
        ),
        // Blank lines in front of `key::` lines do not end them: the next paragraph would become them.
        (
            "logseq next paragraph of properties",
            l,
            "a:: 1\n\nb:: 2\n",
            "a",
            "",
            "unsafe",
        ),
    ];
    for &(row, source, content, key, expected, status) in rows {
        let expected = if status == "changed" {
            expected
        } else {
            content
        };
        let r = remove_page_property(content, source_of(source), key);
        assert_eq!(property_edit_status_name(r.status), status, "row {row}");
        assert_eq!(r.content, expected, "row {row}");
    }
}

// ---- adding ("Add property") ------------------------------------------------------------------------

#[test]
fn add() {
    let y = "yaml";
    let l = "logseq";
    let c = "changed";
    let page = "---\nstatus: w toku # wybrany\ntags: [projekt, dom]\nźródło: Wikipedia\n---\n- a\n";
    let rows: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
        // An existing key is never overwritten by adding it.
        ("existing key", y, page, "status", "text", "", "keyExists"),
        ("existing tags", y, page, "tags", "tags", "", "keyExists"),
        (
            "existing in another case",
            y,
            page,
            "STATUS",
            "text",
            "",
            "keyExists",
        ),
        (
            "existing decomposed",
            y,
            page,
            "z\u{301}ro\u{301}d\u{142}o",
            "text",
            "",
            "keyExists",
        ),
        (
            "existing in logseq lines",
            y,
            "---\na: 1\n---\nstatus:: x\n",
            "Status",
            "text",
            "",
            "keyExists",
        ),
        (
            "existing in yaml",
            l,
            "---\na: 1\n---\nstatus:: x\n",
            "a",
            "text",
            "",
            "keyExists",
        ),
        (
            "existing logseq",
            l,
            "status:: x\n",
            "status",
            "text",
            "",
            "keyExists",
        ),
        // New keys are written with an empty value.
        (
            "new",
            y,
            page,
            "koszt",
            "number",
            "---\nstatus: w toku # wybrany\ntags: [projekt, dom]\nźródło: Wikipedia\nkoszt:\n---\n- a\n",
            c,
        ),
        (
            "new list",
            y,
            "---\na: 1\n---\n",
            "autorzy",
            "list",
            "---\na: 1\nautorzy: []\n---\n",
            c,
        ),
        (
            "new frontmatter",
            y,
            "- żółw\n",
            "status",
            "text",
            "---\nstatus:\n---\n- żółw\n",
            c,
        ),
        (
            "into the note mode block",
            y,
            "---\nbrulion: outline\n---\n- a\n",
            "status",
            "text",
            "---\nbrulion: outline\nstatus:\n---\n- a\n",
            c,
        ),
        (
            "new logseq",
            l,
            "status:: x\n",
            "termin",
            "date",
            "status:: x\ntermin::\n",
            c,
        ),
        // Refused keys.
        ("reserved", y, page, "brulion", "text", "", "reserved"),
        ("empty", y, page, "  ", "text", "", "invalidKey"),
        (
            "polish logseq key",
            l,
            "status:: x\n",
            "źródło",
            "text",
            "",
            "invalidKey",
        ),
    ];
    for &(row, source, content, key, kind, expected, status) in rows {
        let expected = if status == "changed" {
            expected
        } else {
            content
        };
        let t = type_of(kind);
        let empty = if t == PropertyType::List || t == PropertyType::Tags {
            list(&[])
        } else {
            Value::Null
        };
        let r = add_page_property(content, source_of(source), key, &empty, t);
        assert_eq!(property_edit_status_name(r.status), status, "row {row}");
        assert_eq!(r.content, expected, "row {row}");
    }
}

// ---- renaming ---------------------------------------------------------------------------------------

#[test]
fn rename() {
    let y = "yaml";
    let l = "logseq";
    let c = "changed";
    let rows: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
        (
            "value lines kept",
            y,
            "---\na: 1\nb:\n  - x\n  -  \"y\" # c\n---\n",
            "b",
            "lista",
            "---\na: 1\nlista:\n  - x\n  -  \"y\" # c\n---\n",
            c,
        ),
        (
            "rest of the line kept",
            y,
            "---\nstatus :  x  # c\n---\n",
            "status",
            "stan",
            "---\nstan:  x  # c\n---\n",
            c,
        ),
        (
            "quoted new key",
            y,
            "---\na: 1\n---\n",
            "a",
            "a: b",
            "---\n\"a: b\": 1\n---\n",
            c,
        ),
        (
            "polish key",
            y,
            "---\nzrodlo: x\n---\n",
            "zrodlo",
            "źródło",
            "---\nźródło: x\n---\n",
            c,
        ),
        (
            "case only",
            y,
            "---\nstatus: 1\n---\n",
            "status",
            "Status",
            "---\nStatus: 1\n---\n",
            c,
        ),
        (
            "duplicates",
            y,
            "---\na: 1\nb: 2\na: 3\n---\n",
            "a",
            "c",
            "---\nb: 2\nc: 3\n---\n",
            c,
        ),
        (
            "exists",
            y,
            "---\na: 1\nb: 2\n---\n",
            "a",
            "B",
            "",
            "keyExists",
        ),
        (
            "reserved",
            y,
            "---\na: 1\n---\n",
            "a",
            "brulion",
            "",
            "reserved",
        ),
        ("empty", y, "---\na: 1\n---\n", "a", "", "", "invalidKey"),
        ("not found", y, "---\na: 1\n---\n", "x", "y", "", "notFound"),
        ("same", y, "---\na: 1\n---\n", "a", "a", "", "unchanged"),
        (
            "logseq",
            l,
            "status:: x\n",
            "status",
            "stan",
            "stan:: x\n",
            c,
        ),
        (
            "logseq polish",
            l,
            "status:: x\n",
            "status",
            "źródło",
            "",
            "invalidKey",
        ),
        (
            "logseq exists",
            l,
            "status:: x\ntags:: a\n",
            "status",
            "Tags",
            "",
            "keyExists",
        ),
        (
            "logseq case only",
            l,
            "status:: x\n",
            "STATUS",
            "Status",
            "Status:: x\n",
            c,
        ),
    ];
    for &(row, source, content, old_key, new_key, expected, status) in rows {
        let expected = if status == "changed" {
            expected
        } else {
            content
        };
        let r = rename_page_property(content, source_of(source), old_key, new_key);
        assert_eq!(property_edit_status_name(r.status), status, "row {row}");
        assert_eq!(r.content, expected, "row {row}");
    }
}

// ---- the header's tags and aliases ------------------------------------------------------------------

#[test]
fn list_items() {
    let t = "tags";
    let a = "aliases";
    let c = "changed";
    let rows: &[(&str, &str, &str, bool, &str, &str, &str)] = &[
        (
            "add to flow",
            "---\ntags: [a, b]\n---\n",
            t,
            true,
            "c",
            "---\ntags: [a, b, c]\n---\n",
            c,
        ),
        (
            "add to block",
            "---\ntags:\n  - a\n---\n",
            t,
            true,
            "#b",
            "---\ntags:\n  - a\n  - b\n---\n",
            c,
        ),
        (
            "add singular key",
            "---\ntag: a\n---\n",
            t,
            true,
            "b",
            "---\ntag:\n  - a\n  - b\n---\n",
            c,
        ),
        (
            "add missing key",
            "---\ntitle: x\n---\n",
            t,
            true,
            "dom",
            "---\ntitle: x\ntags:\n  - dom\n---\n",
            c,
        ),
        (
            "add logseq",
            "tags:: a\n\n- x\n",
            t,
            true,
            "b",
            "tags:: a, b\n\n- x\n",
            c,
        ),
        (
            "add alias to logseq page",
            "tags:: a\n",
            a,
            true,
            "Dom",
            "tags:: a\naliases:: Dom\n",
            c,
        ),
        (
            "add without properties",
            "# Tytuł\n",
            t,
            true,
            "x",
            "---\ntags:\n  - x\n---\n# Tytuł\n",
            c,
        ),
        (
            "add duplicate",
            "---\ntags: [Żółw]\n---\n",
            t,
            true,
            "żółw",
            "",
            "unchanged",
        ),
        (
            "add duplicate in logseq",
            "---\na: 1\n---\ntags:: x\n",
            t,
            true,
            "#X",
            "",
            "unchanged",
        ),
        (
            "add bad alias",
            "---\naliases: []\n---\n",
            a,
            true,
            "a|b",
            "",
            "invalidValue",
        ),
        (
            "add empty",
            "---\ntags: []\n---\n",
            t,
            true,
            "#",
            "",
            "invalidValue",
        ),
        (
            "add to unsafe",
            "---\n  tags: [a]\n---\n",
            t,
            true,
            "b",
            "",
            "unsafe",
        ),
        (
            "remove from both",
            "---\ntags: [a, b]\n---\ntags:: a, c\n",
            t,
            false,
            "A",
            "---\ntags: [b]\n---\ntags:: c\n",
            c,
        ),
        (
            "remove last",
            "---\ntitle: x\ntags: [a]\n---\n",
            t,
            false,
            "#a",
            "---\ntitle: x\n---\n",
            c,
        ),
        (
            "remove singular",
            "---\ntag: a\n---\nB",
            t,
            false,
            "a",
            "B",
            c,
        ),
        (
            "remove alias",
            "---\naliases:\n  - Dom\n  - Domek\n---\n",
            a,
            false,
            "dom",
            "---\naliases:\n  - Domek\n---\n",
            c,
        ),
        (
            "remove logseq only",
            "tags:: a, b\n",
            t,
            false,
            "b",
            "tags:: a\n",
            c,
        ),
        (
            "remove missing",
            "---\ntags: [a]\n---\n",
            t,
            false,
            "x",
            "",
            "notFound",
        ),
    ];
    for &(row, content, kind, add, item, expected, status) in rows {
        let expected = if status == "changed" {
            expected
        } else {
            content
        };
        let k = type_of(kind);
        let r = if add {
            add_page_list_item(content, k, item)
        } else {
            remove_page_list_item(content, k, item)
        };
        assert_eq!(property_edit_status_name(r.status), status, "row {row}");
        assert_eq!(r.content, expected, "row {row}");
    }
}

// ---- conversions ------------------------------------------------------------------------------------

#[test]
fn convert() {
    let rows: Vec<(&str, Value, &str, &str, Option<Value>)> = vec![
        (
            "text to list",
            s("a, [[b, c]], d"),
            "text",
            "list",
            Some(list(&["a", "[[b, c]]", "d"])),
        ),
        (
            "list to text",
            list(&["a", "b"]),
            "list",
            "text",
            Some(s("a, b")),
        ),
        (
            "list to tags",
            list(&["#a", "b"]),
            "list",
            "tags",
            Some(list(&["a", "b"])),
        ),
        (
            "tags to aliases",
            list(&["a"]),
            "tags",
            "aliases",
            Some(list(&["a"])),
        ),
        (
            "text to number",
            s("3,5"),
            "text",
            "number",
            Some(Value::Double(3.5)),
        ),
        ("text to number fails", s("abc"), "text", "number", None),
        ("number to text", ll(12), "number", "text", Some(s("12"))),
        ("tak", s("Tak"), "text", "checkbox", Some(Value::Bool(true))),
        (
            "nie",
            s("nie"),
            "text",
            "checkbox",
            Some(Value::Bool(false)),
        ),
        ("maybe", s("może"), "text", "checkbox", None),
        (
            "checkbox to text",
            Value::Bool(true),
            "checkbox",
            "text",
            Some(s("true")),
        ),
        (
            "text to date",
            s("2026-10-28"),
            "text",
            "date",
            Some(s("2026-10-28")),
        ),
        (
            "datetime text to date",
            s("2026-10-28T09:30"),
            "text",
            "date",
            Some(s("2026-10-28")),
        ),
        (
            "date to datetime",
            s("2026-10-28"),
            "date",
            "datetime",
            Some(s("2026-10-28T00:00")),
        ),
        (
            "datetime to date",
            s("2026-10-28 09:30"),
            "datetime",
            "date",
            Some(s("2026-10-28")),
        ),
        ("text to date fails", s("jutro"), "text", "date", None),
        (
            "empty stays empty",
            Value::Null,
            "text",
            "number",
            Some(Value::Null),
        ),
        (
            "empty to list",
            Value::Null,
            "text",
            "list",
            Some(list(&[])),
        ),
    ];
    for (row, value, from, to, expected) in rows {
        assert_eq!(
            convert_property_value(&value, type_of(from), type_of(to)),
            expected,
            "row {row}"
        );
    }
}

#[test]
fn parse_number() {
    let rows: &[(&str, &str, bool, bool, f64)] = &[
        ("decimal comma", "3,5", true, false, 3.5),
        ("thousands", "1 200", true, true, 1200.0),
        ("both", "1 200,50", true, false, 1200.5),
        ("negative", "-7", true, true, -7.0),
        ("plus", "+2", true, true, 2.0),
        ("exponent", "1e3", true, true, 1000.0),
        ("dot thousands", "1.000,5", true, false, 1000.5),
        ("comma thousands", "1,000.5", true, false, 1000.5),
        ("nbsp", "12\u{a0}345", true, true, 12345.0),
        ("minus sign", "\u{2212}5", true, true, -5.0),
        ("leading dot", ",25", true, false, 0.25),
        ("big", "9007199254740993", true, false, 9007199254740993.0),
        ("letters", "abc", false, false, 0.0),
        ("empty", "", false, false, 0.0),
        ("several commas", "1,2,3", false, false, 0.0),
        ("nan", "NaN", false, false, 0.0),
        ("infinity", "Infinity", false, false, 0.0),
        ("two dots", "1.2.3", false, false, 0.0),
        ("unit", "90 min", false, false, 0.0),
    ];
    for &(row, text, ok, integer, value) in rows {
        let n = parse_number_input(text);
        assert_eq!(n.is_some(), ok, "row {row}");
        match n {
            None => {}
            Some(Value::Int(i)) => {
                assert!(integer, "row {row}: an integer");
                assert_eq!(i as f64, value, "row {row}");
            }
            Some(Value::Double(d)) => {
                assert!(!integer, "row {row}: a double");
                assert_eq!(d, value, "row {row}");
            }
            Some(other) => panic!("row {row}: {other:?}"),
        }
    }
}

#[test]
fn check_key() {
    let rows: &[(&str, &str, &str, &str)] = &[
        ("fine", "status", "yaml", ""),
        ("empty", "", "yaml", "empty"),
        ("blank", "  ", "yaml", "empty"),
        ("line break", "a\nb", "yaml", "lineBreak"),
        ("reserved", "brulion", "yaml", "reserved"),
        ("reserved case", "Brulion", "yaml", "reserved"),
        ("polish yaml", "źródło", "yaml", ""),
        ("polish logseq", "źródło", "logseq", "logseqKey"),
        ("logseq chars", "my-key_2", "logseq", ""),
        ("logseq space", "a b", "logseq", "logseqKey"),
        ("logseq brulion", "brulion", "logseq", ""),
    ];
    for &(row, key, source, problem) in rows {
        assert_eq!(
            check_property_key(key, source_of(source)),
            problem,
            "row {row}"
        );
    }
}

#[test]
fn clean_items() {
    assert_eq!(clean_list_item(PropertyType::Tags, " #dom "), "dom");
    assert_eq!(
        clean_list_item(PropertyType::Tags, "#[[mój dom]]"),
        "mój dom"
    );
    assert_eq!(clean_list_item(PropertyType::Tags, "a\nb"), "");
    assert_eq!(clean_list_item(PropertyType::Aliases, " Domek "), "Domek");
    for bad in ["[[x", "x]]", "a|b", "a#b", "a^b"] {
        assert_eq!(clean_list_item(PropertyType::Aliases, bad), "", "{bad}");
    }
}

// ---- round trips and malformed input ----------------------------------------------------------------

#[test]
fn round_trip() {
    let y = "yaml";
    let rows: &[(&str, &str)] = &[
        (y, "---\na: 1\n---\nB\n"),
        (y, "# Tytuł\n"),
        (y, ""),
        (y, "\u{feff}x"),
        (y, "x"),
        (y, "a\r\nb\r\n"),
        (y, "tags:: a\n\n- x\n"),
        (y, "---\na: 1\n# k\n---\n"),
        (y, "---\r\nźródło: \"Wikipedia\"  # skąd\r\n---\r\n"),
        ("logseq", "tags:: a\n\n- x\n"),
        ("logseq", "a:: 1"),
        ("logseq", "\u{feff}a:: 1\r\nb:: 2\r\n"),
    ];
    for (n, &(source, content)) in rows.iter().enumerate() {
        let row = format!("{} {source}", n + 1);
        let src = source_of(source);
        for (value, kind) in [
            (s("Zażółć"), "text"),
            (list(&["a", "b"]), "list"),
            (ll(42), "number"),
            (s("2026-10-28"), "date"),
            (Value::Null, "text"),
        ] {
            let added = set_page_property(content, src, "nowy", &value, type_of(kind));
            assert_eq!(
                added.status,
                PropertyEditStatus::Changed,
                "row {row} {kind}"
            );
            let removed = remove_page_property(&added.content, src, "nowy");
            assert_eq!(
                removed.status,
                PropertyEditStatus::Changed,
                "row {row} {kind}"
            );
            assert_eq!(removed.content, content, "row {row} {kind}");
        }
    }
}

#[test]
fn random_never_breaks() {
    let chars: Vec<char> = "ab: -[]{}\"'|>#\n\t ,!&*%".chars().collect();
    let mut seed: u32 = 11;
    let mut next = || {
        seed = ((u64::from(seed) * 1_103_515_245 + 12345) % 2_147_483_648) as u32;
        seed
    };
    for n in 0..300 {
        let mut yaml = String::new();
        for _ in 0..60 {
            yaml.push(chars[next() as usize % chars.len()]);
        }
        let content = format!(
            "{}{yaml}\n---\nBody ż\n",
            if n % 3 == 0 { "" } else { "---\n" }
        );
        let body = body_of(&content).to_string();
        let results = [
            set_page_property(
                &content,
                PropertySource::Yaml,
                "status",
                &s("x"),
                PropertyType::Text,
            ),
            set_page_property(
                &content,
                PropertySource::Yaml,
                "a",
                &list(&["p, q"]),
                PropertyType::List,
            ),
            remove_page_property(&content, PropertySource::Yaml, "a"),
            rename_page_property(&content, PropertySource::Yaml, "a", "b"),
            add_page_list_item(&content, PropertyType::Tags, "dom"),
            set_page_property(
                &content,
                PropertySource::Logseq,
                "a",
                &s("y"),
                PropertyType::Text,
            ),
        ];
        for r in results {
            if r.status != PropertyEditStatus::Changed {
                assert_eq!(r.content, content);
                continue;
            }
            // Changed: the body after a frontmatter that was there stays byte-identical.
            if find_frontmatter(&content).is_some() && find_frontmatter(&r.content).is_some() {
                assert_eq!(body_of(&r.content), body, "{content:?}");
            }
            assert!(!r.content.is_empty());
        }
    }
}
