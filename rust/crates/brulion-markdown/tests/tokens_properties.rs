//! `tests/core/markdown/tst_markdown_tokens.cpp`, the functions that exercise `properties.h`
//! (the "properties" section): topLevelCommas, refNames, propertyValues, propertyLines,
//! frontmatterConversion, namesFromValues. The file's token, task-marker, masking and line
//! functions are ported into `tests/tokens.rs`. Then the Rust side's own rows.

use brulion_markdown::properties::*;
use brulion_markdown::{Value, VariantMap};

fn s(text: &str) -> Value {
    Value::String(text.into())
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn string_list(items: &[&str]) -> Value {
    Value::StringList(strings(items))
}

fn map(entries: Vec<(&str, Value)>) -> VariantMap {
    entries
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
}

#[test]
fn top_level_commas() {
    assert_eq!(
        split_top_level_commas("[[a, b]], c, \"d, e\", ((x,y))"),
        strings(&["[[a, b]]", " c", " \"d, e\"", " ((x,y))"])
    );
}

#[test]
fn ref_names() {
    assert_eq!(ref_name("[[Strona]]"), "Strona");
    assert_eq!(ref_name("#[[Dwa słowa]]"), "Dwa słowa");
    assert_eq!(ref_name("#zakupy/spożywcze"), "zakupy/spożywcze");
    assert!(ref_name("#123").is_empty());
    assert!(ref_name("tekst").is_empty());
    assert_eq!(clean_name(" \"#[[x]]\" "), "x");
    assert_eq!(clean_name("'y'"), "y");
}

#[test]
fn property_values() {
    assert_eq!(
        parse_property_value("related", "[[A]], [[B C]], #d").to_string_list(),
        strings(&["A", "B C", "d"])
    );
    assert_eq!(
        parse_property_value("related", "[[A]]").to_string_list(),
        strings(&["A"])
    );
    assert_eq!(
        parse_property_value("note", "[[A]] and text"),
        s("[[A]] and text")
    );
    assert_eq!(parse_property_value("price", "12,50 zł"), s("12,50 zł"));
    assert_eq!(parse_property_value("empty", "   "), s(""));
    assert_eq!(
        parse_property_value("tags", "a, #b, [[c d]]").to_string_list(),
        strings(&["a", "b", "c d"])
    );
    assert_eq!(
        parse_property_value("alias", "Jedyny").to_string_list(),
        strings(&["Jedyny"])
    );
    assert_eq!(
        parse_property_value("aliases", "").to_string_list(),
        Vec::<String>::new()
    );
    assert_eq!(
        parse_property_value("aliases", ""),
        Value::StringList(vec![])
    );
}

#[test]
fn property_lines() {
    let p = match_property_line("key:: value  ").expect("property line");
    assert_eq!(p.key, "key");
    assert_eq!(p.value_from, 6);
    assert_eq!(p.value_to, 11);
    let p = match_property_line("D-e_f::").expect("property line");
    assert_eq!(p.value_from, p.value_to);
    assert!(match_property_line("std::vector is not").is_none());
    assert!(match_property_line(" key:: v").is_none());
    assert!(match_property_line("klucz ąę:: v").is_none());
    assert!(match_property_line(":: v").is_none());
}

#[test]
fn frontmatter_conversion() {
    let data = map(vec![
        ("Title", s("T")),
        ("count", Value::Int(3)),
        ("ok", Value::Bool(true)),
        ("ratio", Value::Double(1.5)),
        (
            "list",
            Value::List(vec![s("a"), Value::Int(2), Value::List(vec![s("Link")])]),
        ),
        ("map", Value::Map(map(vec![("a", Value::Int(1))]))),
        ("none", Value::Null),
    ]);
    let props = frontmatter_properties(&data);
    assert_eq!(props.len(), 5);
    assert_eq!(props["title"], s("T"));
    assert_eq!(props["count"], s("3"));
    assert_eq!(props["ok"], s("true"));
    assert_eq!(props["ratio"], s("1.5"));
    assert_eq!(
        props["list"].to_string_list(),
        strings(&["a", "2", "[[Link]]"])
    );
}

#[test]
fn names_from_values() {
    assert_eq!(
        frontmatter_get(&map(vec![("Tags", s("x"))]), &["tags"]),
        Some(&s("x"))
    );
    assert_eq!(frontmatter_get(&VariantMap::new(), &["tags"]), None);
    assert_eq!(names_from(&s("a, b c"), true), strings(&["a", "b", "c"]));
    assert_eq!(names_from(&s("a, b c"), false), strings(&["a", "b c"]));
    assert_eq!(
        names_from(
            &Value::List(vec![
                s("#x"),
                s("#y #z"),
                Value::Int(5),
                Value::List(vec![s("Link")])
            ]),
            true
        ),
        strings(&["x", "y", "z", "5", "Link"])
    );
    assert_eq!(names_from(&Value::Null, true), Vec::<String>::new());
    assert_eq!(
        unique_case_insensitive(&["Łódź", "łódź", "Kraków"]),
        strings(&["Łódź", "Kraków"])
    );
}

// ---- the Rust side's own rows (checked against the C++ with an oracle program) ---------------

#[test]
fn property_line_offsets_are_bytes() {
    let p = match_property_line("opis::\tzażółć gęślą \t").expect("property line");
    assert_eq!(p.key, "opis");
    assert_eq!(p.key_from, 0);
    assert_eq!(p.value_from, 7);
    assert_eq!(p.value_to, 7 + "zażółć gęślą".len());
    assert!(match_property_line("k::x").is_none());
    assert!(match_property_line("k:").is_none());
    let p = match_property_line("k::  \t ").expect("property line");
    assert_eq!((p.value_from, p.value_to), (3, 3));
}

#[test]
fn ref_names_unicode() {
    // Letters, marks and astral characters are tag characters; a space or a dot is not.
    assert_eq!(ref_name("#zaz\u{307}o\u{301}łć"), "zaz\u{307}o\u{301}łć");
    assert_eq!(ref_name("#😀"), "😀");
    assert_eq!(ref_name("#a.b"), "");
    assert_eq!(ref_name("#"), "");
    assert_eq!(ref_name("[[]]"), "");
    assert_eq!(ref_name("[[ ]]"), "");
    assert_eq!(ref_name("[[a]b]]"), "");
    assert_eq!(ref_name("#١٢"), "١٢"); // Arabic-Indic digits are not ASCII digits
    assert_eq!(clean_name("[[]]"), "");
    assert_eq!(clean_name("\""), "\"");
    assert_eq!(clean_name("#\"x\""), "\"x\"");
}

#[test]
fn names_split_on_ascii_white_space_only() {
    // PCRE's `\s` without Unicode properties: a no-break space does not split.
    assert_eq!(
        names_from(&s("a\u{a0}b c\td"), true),
        strings(&["a\u{a0}b", "c", "d"])
    );
    assert_eq!(
        names_from(
            &Value::List(vec![s("#a\u{a0}#b"), s("#a\t#b"), s("#a b")]),
            true
        ),
        strings(&["a\u{a0}#b", "a", "b", "a b"])
    );
    assert_eq!(
        names_from(&s("[[a b]], #[[c d]] e"), true),
        strings(&["a b", "[[c d]] e"])
    );
    assert_eq!(names_from(&Value::Double(2.5), true), strings(&["2.5"]));
    assert_eq!(names_from(&Value::Bool(true), true), Vec::<String>::new());
    assert_eq!(
        names_from(&Value::StringList(strings(&[" #x ", "y"])), false),
        strings(&["x", "y"])
    );
}

#[test]
fn frontmatter_values_of_every_kind() {
    let data = map(vec![
        ("ŻÓŁW", Value::Double(1e20)),
        (
            "list",
            Value::List(vec![
                Value::Null,
                Value::Map(VariantMap::new()),
                Value::Bool(false),
                Value::Double(0.5),
            ]),
        ),
        ("strings", Value::StringList(strings(&["a"]))),
        ("date", Value::Date(jiff::civil::date(2026, 1, 2))),
    ]);
    let props = frontmatter_properties(&data);
    assert_eq!(props.len(), 3);
    assert_eq!(props["żółw"], s("1e+20"));
    assert_eq!(props["list"], string_list(&["false", "0.5"]));
    assert_eq!(props["strings"], string_list(&["a"]));
}

#[test]
fn frontmatter_get_first_key_found() {
    let data = map(vec![("Aliases", s("x")), ("ALIAS", s("y"))]);
    assert_eq!(frontmatter_get(&data, &["alias", "aliases"]), Some(&s("y")));
    assert_eq!(frontmatter_get(&data, &["aliases", "alias"]), Some(&s("x")));
    assert_eq!(
        frontmatter_get(&map(vec![("a", Value::Null)]), &["a"]),
        Some(&Value::Null)
    );
}

#[test]
fn unique_after_nfc() {
    // "ż" written with a combining dot is the same name.
    assert_eq!(
        unique_case_insensitive(&["Żółw", "z\u{307}ółw", "ŻÓŁW", "żółwie"]),
        strings(&["Żółw", "żółwie"])
    );
}

#[test]
fn lone_surrogate_escape_names() {
    // Known difference: the C++ keeps a lone `\uD800` in the string, its whitespace regex then
    // fails and the string stays one name ("a  b"); here the half is dropped and the string split.
    let data = brulion_markdown::parse_yaml("v: \"a \x5cuD800 b\"");
    assert_eq!(data["v"], s("a  b"));
    assert_eq!(names_from(&data["v"], true), strings(&["a", "b"]));
    assert_eq!(names_from(&data["v"], false), strings(&["a  b"]));
}
