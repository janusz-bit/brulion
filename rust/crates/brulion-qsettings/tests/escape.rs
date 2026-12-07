//! The escapes of keys and values, row by row with the bytes Qt 6's `qsettings.cpp` gives (see
//! the crate's "Open points" for the rows that are from memory of it).

use brulion_qsettings::Value;
use brulion_qsettings::ini::{
    escaped_key, escaped_string, escaped_string_list, escaped_value, string_to_variant,
    unescape_string_list, unescaped_key, unescaped_value, variant_to_string,
};

fn esc(s: &str) -> String {
    let mut out = String::new();
    escaped_string(s, &mut out);
    out
}

#[test]
fn keys_are_escaped() {
    let rows: &[(&str, &str)] = &[
        ("ui/language", "ui\\language"),
        ("plain-key_1.x", "plain-key_1.x"),
        ("a b", "a%20b"),
        ("żółw", "%U017C%F3%U0142w"),
        ("é", "%E9"),
        ("😀", "%UD83D%UDE00"),
        ("100%", "100%25"),
        ("a\\b", "a%5Cb"),
        ("a=b;c", "a%3Db%3Bc"),
        ("", ""),
    ];
    for (key, want) in rows {
        assert_eq!(escaped_key(key), *want, "escaping {key:?}");
    }
}

#[test]
fn keys_are_unescaped() {
    let rows: &[(&str, &str)] = &[
        ("ui\\language", "ui/language"),
        ("a%20b", "a b"),
        ("%U017C%F3%U0142w", "żółw"),
        ("%UD83D%UDE00", "😀"),
        ("%41", "A"),
        ("100%", "100%"),
        ("%zz", "%zz"),
        ("%4", "%4"),
        ("%U12", "%U12"),
        ("%UXYZW", "%UXYZW"),
        ("plain", "plain"),
        ("", ""),
    ];
    for (raw, want) in rows {
        assert_eq!(unescaped_key(raw.as_bytes()), *want, "unescaping {raw:?}");
    }
}

#[test]
fn strings_are_escaped() {
    let rows: &[(&str, &str)] = &[
        ("plain", "plain"),
        ("", ""),
        ("a,b", "\"a,b\""),
        ("a;b", "\"a;b\""),
        ("a=b", "\"a=b\""),
        (" lead", "\" lead\""),
        ("trail ", "\"trail \""),
        (" ", "\" \""),
        ("inner space", "inner space"),
        ("tab\there", "tab\\there"),
        ("line\nbreak", "line\\nbreak"),
        ("say \"hi\"", "say \\\"hi\\\""),
        ("C:\\x", "C:\\\\x"),
        ("\0", "\\0"),
        ("\u{1}a", "\\x1\\x61"),
        ("\u{1}z", "\\x1z"),
        ("\u{7}\u{8}\u{c}\u{b}\r", "\\a\\b\\f\\v\\r"),
        ("\u{7f}", "\u{7f}"),
        (
            "@ByteArray(\u{ff}\u{80}\u{e9})",
            "@ByteArray(\\xff\\x80\\xe9)",
        ),
        ("\u{0}1", "\\0\\x31"),
        ("\u{0}z", "\\0z"),
        ("ł", "ł"),
        ("łb", "łb"),
        ("łz", "łz"),
        ("łłb", "łłb"),
        ("é", "é"),
        ("😀", "😀"),
        ("a,\n", "\"a,\\n\""),
        ("zażółć gęślą jaźń", "zażółć gęślą jaźń"),
    ];
    for (text, want) in rows {
        assert_eq!(esc(text), *want, "escaping {text:?}");
    }
}

#[test]
fn string_lists_are_escaped() {
    let list = |items: &[&str]| -> String {
        let items: Vec<String> = items.iter().map(|s| (*s).to_owned()).collect();
        let mut out = String::new();
        escaped_string_list(&items, &mut out);
        out
    };
    assert_eq!(list(&[]), "@Invalid()");
    assert_eq!(list(&["a"]), "a");
    assert_eq!(list(&["a", "b"]), "a, b");
    assert_eq!(list(&["a,b", "c"]), "\"a,b\", c");
    assert_eq!(list(&[""]), "");
    assert_eq!(list(&["", ""]), ", ");
    assert_eq!(list(&[" x", "y "]), "\" x\", \"y \"");
}

#[test]
fn strings_are_unescaped() {
    let one = |raw: &str| {
        let r = unescape_string_list(raw.as_bytes());
        assert!(!r.is_list, "{raw:?} is no list");
        r.string
    };
    assert_eq!(one(""), "");
    assert_eq!(one("  hi  "), "hi");
    assert_eq!(one("\"  hi  \""), "  hi  ");
    assert_eq!(one("\t hi\t"), "hi");
    assert_eq!(one("a b"), "a b");
    assert_eq!(one("\\x142"), "ł");
    assert_eq!(one("\\x142\\x62"), "łb");
    assert_eq!(one("\\x142z"), "łz");
    assert_eq!(one("\\101"), "A");
    assert_eq!(one("\\0"), "\0");
    assert_eq!(one("\\n\\t\\\\\\\""), "\n\t\\\"");
    assert_eq!(one("\\a\\b\\f\\v\\r\\?\\'"), "\u{7}\u{8}\u{c}\u{b}\r?'");
    assert_eq!(one("\\q"), "");
    assert_eq!(one("a\\"), "a");
    assert_eq!(one("\\x"), "");
    assert_eq!(one("\\xzz"), "zz");
    assert_eq!(one("żółć"), "żółć");
    assert_eq!(one("\\xd83d\\xde00"), "😀");
    assert_eq!(one("\"a\"b"), "ab");
    assert_eq!(one("ab   "), "ab");
    assert_eq!(one("a\\x20"), "a ");
    assert_eq!(one("a\\\nb"), "ab");
    assert_eq!(one("a\\\r\nb"), "ab");
    assert_eq!(one("a\\\n\rb"), "ab");
    assert_eq!(one("\"a,b\""), "a,b");
    assert_eq!(one("\"a\\\"b\""), "a\"b");
    assert_eq!(one("\"\""), "");
}

#[test]
fn lists_are_unescaped() {
    let list = |raw: &str| {
        let r = unescape_string_list(raw.as_bytes());
        assert!(r.is_list, "{raw:?} is a list");
        r.list
    };
    assert_eq!(list("a, b"), ["a", "b"]);
    assert_eq!(list("a,b,c"), ["a", "b", "c"]);
    assert_eq!(list("\"a,b\", c"), ["a,b", "c"]);
    assert_eq!(list(", "), ["", ""]);
    assert_eq!(list("a,"), ["a", ""]);
    assert_eq!(list("a,   b"), ["a", "b"]);
    assert_eq!(list("a\t,\tb"), ["a", "b"]);
    assert_eq!(list("\" x\", \"y \""), [" x", "y "]);
    assert_eq!(list("Zażółć, gęślą"), ["Zażółć", "gęślą"]);
}

#[test]
fn variants_are_text() {
    assert_eq!(variant_to_string(&Value::Bool(true)), "true");
    assert_eq!(variant_to_string(&Value::Bool(false)), "false");
    assert_eq!(variant_to_string(&Value::Int(-5)), "-5");
    assert_eq!(variant_to_string(&Value::UInt(7)), "7");
    assert_eq!(
        variant_to_string(&Value::LongLong(-9_000_000_000)),
        "-9000000000"
    );
    assert_eq!(
        variant_to_string(&Value::ULongLong(18_446_744_073_709_551_615)),
        "18446744073709551615"
    );
    assert_eq!(variant_to_string(&Value::Double(1.5)), "1.5");
    assert_eq!(variant_to_string(&Value::Double(0.1)), "0.1");
    assert_eq!(variant_to_string(&Value::Double(1e20)), "1e+20");
    assert_eq!(variant_to_string(&Value::Double(-0.0)), "-0");
    assert_eq!(variant_to_string(&Value::String("@x".into())), "@@x");
    assert_eq!(
        variant_to_string(&Value::String("a\0b".into())),
        "@String(a\0b)"
    );
    assert_eq!(
        variant_to_string(&Value::ByteArray(b"abc".to_vec())),
        "@ByteArray(abc)"
    );
    assert_eq!(variant_to_string(&Value::Invalid), "@Invalid()");
    assert_eq!(variant_to_string(&Value::NullString), "");
    assert_eq!(
        variant_to_string(&Value::Raw("@Rect(1 2 3 4)".into())),
        "@Rect(1 2 3 4)"
    );
}

#[test]
fn text_is_variants() {
    assert_eq!(string_to_variant("plain"), Value::String("plain".into()));
    assert_eq!(string_to_variant("42"), Value::String("42".into()));
    assert_eq!(string_to_variant("@@x"), Value::String("@x".into()));
    assert_eq!(string_to_variant("@Invalid()"), Value::Invalid);
    assert_eq!(
        string_to_variant("@ByteArray(abc)"),
        Value::ByteArray(b"abc".to_vec())
    );
    assert_eq!(
        string_to_variant("@ByteArray()"),
        Value::ByteArray(Vec::new())
    );
    assert_eq!(
        string_to_variant("@String(a b)"),
        Value::String("a b".into())
    );
    assert_eq!(
        string_to_variant("@Foo(x)"),
        Value::String("@Foo(x)".into())
    );
    assert_eq!(
        string_to_variant("@Rect(1 2 3 4)"),
        Value::Raw("@Rect(1 2 3 4)".into())
    );
    assert_eq!(
        string_to_variant("@Size(1 2)"),
        Value::Raw("@Size(1 2)".into())
    );
    assert_eq!(
        string_to_variant("@Point(1 2)"),
        Value::Raw("@Point(1 2)".into())
    );
    assert_eq!(
        string_to_variant("@Variant(\0\0\0\u{7f})"),
        Value::Raw("@Variant(\0\0\0\u{7f})".into())
    );
    assert_eq!(string_to_variant("@"), Value::String("@".into()));
    assert_eq!(
        string_to_variant("@ByteArray(abc"),
        Value::String("@ByteArray(abc".into())
    );
}

/// `@Variant(…)`: the stream's bytes as Latin-1 text, escaped like any value (the byte after a
/// `\0` that is a hexadecimal digit — the `a` of "a" — is written `\x61`).
#[test]
fn variants_are_streams() {
    let list = Value::List(vec![Value::String("a".into())]);
    assert_eq!(
        escaped_value(&list),
        "@Variant(\\0\\0\\0\\t\\0\\0\\0\\x1\\0\\0\\0\\n\\0\\0\\0\\x2\\0\\x61)"
    );
    assert_eq!(unescaped_value(escaped_value(&list).as_bytes()), list);

    let int = Value::List(vec![Value::Int(7), Value::Bool(true)]);
    // Two values: a comma separated list of the two values' text.
    assert_eq!(escaped_value(&int), "7, true");
    assert_eq!(
        unescaped_value(b"7, true"),
        Value::StringList(vec!["7".into(), "true".into()])
    );

    let map = Value::map([
        ("path", Value::String("/n".into())),
        ("name", Value::String("n".into())),
    ]);
    let one = Value::List(vec![map]);
    assert_eq!(unescaped_value(escaped_value(&one).as_bytes()), one);
    // Keys in `QMap`'s order: name before path.
    let Value::List(items) = &one else {
        unreachable!()
    };
    let Value::Map(pairs) = &items[0] else {
        unreachable!()
    };
    assert_eq!(pairs[0].0, "name");
}

#[test]
fn lists_of_variants() {
    // One value starting with a single `@`: the whole list is read as variants.
    assert_eq!(
        unescaped_value(b"@Invalid(), @ByteArray(x)"),
        Value::List(vec![Value::Invalid, Value::ByteArray(b"x".to_vec())])
    );
    // `@@` is the string `@x`; with no single `@` the list stays strings.
    assert_eq!(
        unescaped_value(b"@@x, y"),
        Value::StringList(vec!["@x".into(), "y".into()])
    );
    // A string list's `@` is doubled on the way out.
    assert_eq!(
        escaped_value(&Value::StringList(vec!["@x".into(), "y".into()])),
        "@@x, y"
    );
    assert_eq!(escaped_value(&Value::StringList(Vec::new())), "@Invalid()");
    assert_eq!(escaped_value(&Value::List(Vec::new())), "@Invalid()");
    assert_eq!(unescaped_value(b"@Invalid()"), Value::Invalid);
}

#[test]
fn conversions_are_qvariants() {
    let s = |t: &str| Value::String(t.to_owned());
    assert!(s("true").to_bool());
    assert!(s("1").to_bool());
    assert!(!s("false").to_bool());
    assert!(!s("FALSE").to_bool());
    assert!(!s("0").to_bool());
    assert!(!s("").to_bool());
    assert!(s("yes").to_bool());
    assert_eq!(s("42").to_int(), Some(42));
    assert_eq!(s(" 42 ").to_int(), Some(42));
    assert_eq!(s("4x").to_int(), None);
    assert_eq!(s("1.5").to_double(), Some(1.5));
    assert_eq!(s("x").to_double(), None);
    assert_eq!(Value::Int(3).to_qstring(), "3");
    assert_eq!(s("x").to_string_list(), ["x"]);
    assert_eq!(
        Value::StringList(vec!["a".into(), "b".into()]).to_string_list(),
        ["a", "b"]
    );
    assert!(s("x").to_list().is_empty());
    assert_eq!(Value::Double(2.0).to_int(), Some(2));
    assert_eq!(Value::Double(2.5).to_int(), None);
}

/// Qt 6's UTF-8 decoder strips a BOM only on the first decoded run of a value, keeping one that
/// follows an escape. (Case `value_bom` of the Qt oracle.)
#[test]
fn a_bom_starting_a_run_of_text_is_dropped() {
    let read = |raw: &str| unescape_string_list(raw.as_bytes()).string;
    assert_eq!(read("\u{feff}x"), "x");
    assert_eq!(read("a\u{feff}b"), "a\u{feff}b");
    assert_eq!(read("a\\n\u{feff}b"), "a\n\u{feff}b");
    assert_eq!(read("\"\u{feff}x\""), "x");
}
