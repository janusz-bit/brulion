//! A settings file read and written whole.

use brulion_qsettings::{LineEnding, Settings, Value, layered_value, normalized_key};

fn text(s: &Settings) -> String {
    String::from_utf8(s.to_bytes(LineEnding::Lf)).unwrap()
}

fn string(s: &str) -> Value {
    Value::String(s.to_owned())
}

#[test]
fn an_empty_file_has_no_keys_and_writes_nothing() {
    let s = Settings::parse(b"");
    assert!(s.is_empty());
    assert!(s.to_bytes(LineEnding::Lf).is_empty());
    assert!(!s.format_error());
}

#[test]
fn keys_are_written_in_sections() {
    let mut s = Settings::new();
    s.set("vaults/current", string("/home/jan/Notatki"));
    s.set("ui/language", string("pl"));
    s.set("theme", string("dark"));
    s.set("ui/fontScale", Value::Double(1.25));
    s.set("flag", Value::Bool(true));
    assert_eq!(
        text(&s),
        "[General]\nflag=true\ntheme=dark\n\n[ui]\nfontScale=1.25\nlanguage=pl\n\n[vaults]\ncurrent=/home/jan/Notatki\n"
    );
}

#[test]
fn nested_groups_keep_their_slashes_as_backslashes() {
    let mut s = Settings::new();
    s.set("shortcuts/editor/save", string("Ctrl+S"));
    assert_eq!(text(&s), "[shortcuts]\neditor\\save=Ctrl+S\n");
    let back = Settings::parse(text(&s).as_bytes());
    assert_eq!(back.value("shortcuts/editor/save"), Some(&string("Ctrl+S")));
    assert_eq!(back.child_groups("shortcuts"), ["editor"]);
    assert_eq!(back.child_keys("shortcuts/editor"), ["save"]);
}

#[test]
fn what_is_read_is_written_in_the_same_order() {
    let source = "[General]\nzeta=1\nalpha=2\n\n[ui]\nz=1\na=2\n";
    let mut s = Settings::parse(source.as_bytes());
    assert_eq!(text(&s), source);
    // A key set since follows the others of its section.
    s.set("ui/m", string("3"));
    s.set("ui/a", string("9"));
    assert_eq!(
        text(&s),
        "[General]\nzeta=1\nalpha=2\n\n[ui]\nz=1\na=9\nm=3\n"
    );
}

#[test]
fn unknown_keys_and_sections_stay_and_comments_go() {
    let source = "; a comment\n[Unknown Section]\nsome%20key=some value\n\n[ui]\nlanguage=pl\n; another\nfuture=@Rect(1 2 3 4)\n";
    let s = Settings::parse(source.as_bytes());
    assert_eq!(
        s.value("Unknown Section/some key"),
        Some(&string("some value"))
    );
    assert_eq!(
        text(&s),
        "[Unknown%20Section]\nsome%20key=some value\n\n[ui]\nlanguage=pl\nfuture=@Rect(1 2 3 4)\n"
    );
}

#[test]
fn keys_ignore_case_and_keep_the_first_one() {
    let mut s = Settings::parse(b"[UI]\nLanguage=pl\n");
    assert_eq!(s.value("ui/language"), Some(&string("pl")));
    assert!(s.contains("UI/LANGUAGE"));
    s.set("ui/language", string("de"));
    assert_eq!(text(&s), "[UI]\nLanguage=de\n");
    assert_eq!(s.keys(), ["UI/Language"]);
}

#[test]
fn the_general_section_is_read_in_any_case_and_written_with_a_percent_when_named() {
    let s = Settings::parse(b"[general]\na=1\n[%General]\nb=2\n");
    assert_eq!(s.value("a"), Some(&string("1")));
    assert_eq!(s.value("General/b"), Some(&string("2")));
    assert_eq!(text(&s), "[General]\na=1\n\n[%General]\nb=2\n");
}

#[test]
fn a_file_starting_without_a_section_is_general() {
    let s = Settings::parse(b"a=1\r\nb=2\r\n[x]\r\nc=3\r\n");
    assert_eq!(s.value("a"), Some(&string("1")));
    assert_eq!(s.value("b"), Some(&string("2")));
    assert_eq!(s.value("x/c"), Some(&string("3")));
    assert_eq!(
        String::from_utf8(s.to_bytes(LineEnding::CrLf)).unwrap(),
        "[General]\r\na=1\r\nb=2\r\n\r\n[x]\r\nc=3\r\n"
    );
}

#[test]
fn a_byte_order_mark_and_blank_lines_are_skipped() {
    let s = Settings::parse(b"\xef\xbb\xbf\n\n[ui]\n\n  language = pl  \n\n");
    assert_eq!(s.value("ui/language"), Some(&string("pl")));
}

#[test]
fn a_line_without_an_equals_sign_is_a_format_error() {
    let s = Settings::parse(b"[ui]\njunk\nlanguage=pl\n");
    assert!(s.format_error());
    assert_eq!(s.value("ui/language"), Some(&string("pl")));
    assert!(!s.contains("ui/junk"));
    let unterminated = Settings::parse(b"[ui\nlanguage=pl\n");
    assert!(unterminated.format_error());
    assert_eq!(unterminated.value("ui/language"), Some(&string("pl")));
}

#[test]
fn values_with_quotes_and_lines_come_back() {
    let mut s = Settings::new();
    let rows = [
        ("a/one", "line\nbreak"),
        ("a/two", "quote \" and \\ backslash"),
        ("a/three", ",\\"),
        ("a/four", "  padded  "),
        ("a/five", "zażółć gęślą jaźń"),
        ("a/six", "x=y;z"),
        ("a/seven", ""),
    ];
    for (k, v) in rows {
        s.set(k, string(v));
    }
    let back = Settings::parse(&s.to_bytes(LineEnding::Lf));
    for (k, v) in rows {
        assert_eq!(back.value(k), Some(&string(v)), "{k}");
    }
    assert!(!back.format_error());
}

#[test]
fn a_quoted_string_may_run_over_lines() {
    let s = Settings::parse(b"[a]\nk=\"one\ntwo\"\nj=3\n");
    assert_eq!(s.value("a/k"), Some(&string("one\ntwo")));
    assert_eq!(s.value("a/j"), Some(&string("3")));
}

#[test]
fn remove_takes_the_group_with_it() {
    let mut s = Settings::new();
    s.set("a/b", string("1"));
    s.set("a/c/d", string("2"));
    s.set("ab", string("3"));
    s.set("x", string("4"));
    s.remove("a");
    assert_eq!(s.keys(), ["ab", "x"]);
    s.remove("");
    assert!(s.is_empty());
}

#[test]
fn keys_are_normalized() {
    assert_eq!(normalized_key("a//b/"), "a/b");
    assert_eq!(normalized_key("/a"), "a");
    assert_eq!(normalized_key("a"), "a");
    let mut s = Settings::new();
    s.set("a//b", string("1"));
    assert_eq!(s.value("a/b"), Some(&string("1")));
}

#[test]
fn recent_notebooks_are_a_variant_and_come_back() {
    let entry = |path: &str, name: &str, opened: &str| {
        Value::map([
            ("path", string(path)),
            ("name", string(name)),
            ("lastOpened", string(opened)),
        ])
    };
    for entries in [
        vec![entry("/home/jan/Notatki", "Notatki", "2026-12-06T08:00:00")],
        vec![entry("/a", "A", "x"), entry("/zażółć", "Zażółć", "")],
        vec![
            entry("/a", "A", "x"),
            entry("/b,c", "B=C", ";"),
            entry("/c", "", "z"),
        ],
    ] {
        let mut s = Settings::new();
        s.set("vaults/recent", Value::List(entries.clone()));
        let bytes = s.to_bytes(LineEnding::Lf);
        assert!(bytes.is_ascii(), "the file stays ASCII");
        let back = Settings::parse(&bytes);
        assert_eq!(
            back.value("vaults/recent"),
            Some(&Value::List(entries.clone()))
        );
        assert_eq!(back.to_bytes(LineEnding::Lf), bytes);
    }
}

#[test]
fn a_lists_values_read_back_as_strings_or_lists() {
    let mut s = Settings::new();
    s.set("a/none", Value::StringList(Vec::new()));
    s.set("a/one", Value::StringList(vec!["x".into()]));
    s.set("a/two", Value::StringList(vec!["x".into(), "y, z".into()]));
    let back = Settings::parse(&s.to_bytes(LineEnding::Lf));
    assert_eq!(back.value("a/none"), Some(&Value::Invalid));
    assert_eq!(back.value("a/one"), Some(&string("x")));
    assert_eq!(
        back.value("a/two"),
        Some(&Value::StringList(vec!["x".into(), "y, z".into()]))
    );
    assert_eq!(back.value("a/one").unwrap().to_string_list(), ["x"]);
}

#[test]
fn values_ask_the_first_layer_that_has_the_key() {
    let user = Settings::parse(b"[ui]\nlanguage=pl\n");
    let system = Settings::parse(b"[ui]\nlanguage=de\ntheme=dark\n");
    let layers = [&user, &system];
    assert_eq!(layered_value(&layers, "ui/language"), Some(&string("pl")));
    assert_eq!(layered_value(&layers, "ui/theme"), Some(&string("dark")));
    assert_eq!(layered_value(&layers, "ui/none"), None);
}

#[test]
fn a_hand_edited_file_with_escapes_in_keys_and_values() {
    let s = Settings::parse("[ui]\nzażółć=gęślą\n".as_bytes());
    // Raw UTF-8 in a key reads as Latin-1 characters, as Qt reads it.
    assert_eq!(s.keys().len(), 1);
    assert_eq!(s.value("ui/zażółć"), None);
    let s = Settings::parse(b"[ui]\nza%U017C%F3%U0142%U0107=g\\x119\\x15b\\x142\\x105\n");
    assert_eq!(s.value("ui/zażółć"), Some(&string("gęślą")));
}
