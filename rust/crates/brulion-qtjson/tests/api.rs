//! The value API (`QJsonValue`'s conversions, `QJsonObject`'s order and lookups), Qt's error
//! texts, and properties of the reader and writer.

use brulion_qtjson::*;

#[test]
fn conversions_are_qjsonvalue_s() {
    let doc = parse(
        r#"{"b":true,"s":"żółw","i":42,"d":2.5,"w":3.0,"big":1e300,"n":null,"t":"true"}"#
            .as_bytes(),
    )
    .expect("a document");
    assert!(doc.get("b").to_bool());
    assert!(!doc.get("t").to_bool()); // a string is no bool
    assert!(doc.get("missing").to_bool_or(true));
    assert!(doc.get("missing").is_undefined());
    assert_eq!(doc.get("s").to_qstring(), "żółw");
    assert_eq!(doc.get("i").to_qstring(), "");
    assert_eq!(doc.get("i").to_int(), 42);
    assert_eq!(doc.get("w"), &Value::Integer(3)); // (a whole double is read as an integer)
    assert_eq!(doc.get("d").to_int_or(-1), -1); // (not whole)
    assert_eq!(doc.get("d").to_double(), 2.5);
    assert_eq!(doc.get("big").to_integer_or(-1), -1);
    assert_eq!(doc.get("big").to_int_or(-1), -1);
    assert_eq!(doc.get("s").to_double_or(7.0), 7.0);
    assert!(doc.get("n").is_null());
    assert_eq!(doc.get("s").get("x"), &Value::Undefined);
    assert_eq!(parse(b"[1,2]").unwrap().at(1).to_int(), 2);
    assert!(parse(b"[1,2]").unwrap().at(5).is_undefined());
    assert_eq!(Value::Integer(i64::from(i32::MAX) + 1).to_int_or(-1), -1);
    assert_eq!(Value::Double(-4.0).to_int(), -4);
}

#[test]
fn keys_in_qt_s_order() {
    let doc =
        parse("{\"ż\":1,\"z\":2,\"Z\":3,\"a\":4,\"😀\":5,\"\u{ff01}\":6}".as_bytes()).unwrap();
    let keys: Vec<&str> = doc.as_object().unwrap().keys().collect();
    // Read without escapes: by code point.
    assert_eq!(keys, ["Z", "a", "z", "ż", "\u{ff01}", "😀"]);
    // Inserted by a program: QString's order (UTF-16 code units: the emoji's surrogates first).
    let mut o = Object::new();
    for (i, k) in ["ż", "z", "Z", "a", "😀", "\u{ff01}"]
        .into_iter()
        .enumerate()
    {
        o.insert(k, i as i64);
    }
    assert_eq!(
        o.keys().collect::<Vec<_>>(),
        ["Z", "a", "z", "ż", "😀", "\u{ff01}"]
    );
    o.insert("a", "nowa wartość");
    assert_eq!(o.len(), 6);
    assert_eq!(o.value("a").as_str(), Some("nowa wartość"));
    assert_eq!(o.remove("z"), Some(Value::Integer(1)));
    assert!(!o.contains_key("z"));
    assert_eq!(
        to_json(&Value::Object(o), JsonFormat::Compact),
        "{\"Z\":2,\"a\":\"nowa wartość\",\"ż\":0,\"😀\":4,\"\u{ff01}\":5}"
    );
}

#[test]
fn insert_in_order_appends_and_keeps_qstring_order_and_last_value() {
    // In QString's order (the emoji's surrogates before U+FF01), as a sorted store gives them,
    // then out of order, then again: each order gives the same object.
    let sorted = ["Z", "a", "z", "ż", "😀", "\u{ff01}"];
    let mut in_order = Object::new();
    for (i, k) in sorted.iter().enumerate() {
        in_order.insert(*k, i as i64);
    }
    let mut reversed = Object::new();
    for (i, k) in sorted.iter().enumerate().rev() {
        reversed.insert(*k, i as i64);
    }
    assert_eq!(in_order, reversed);
    assert_eq!(in_order.keys().collect::<Vec<_>>(), sorted);
    // The last key again replaces its value (no second member).
    in_order.insert("\u{ff01}", "żółw");
    in_order.insert("Z", "zażółć");
    assert_eq!(in_order.len(), sorted.len());
    assert_eq!(in_order.value("\u{ff01}").as_str(), Some("żółw"));
    assert_eq!(in_order.value("Z").as_str(), Some("zażółć"));
    // A key that sorts before the last one goes in its place, not at the end.
    in_order.insert("b", true);
    assert_eq!(
        in_order.keys().collect::<Vec<_>>(),
        ["Z", "a", "b", "z", "ż", "😀", "\u{ff01}"]
    );
}

#[test]
fn a_key_with_a_byte_order_mark() {
    // Qt keeps it in the key (which sorts and is found by it) but its text lacks it.
    let doc = parse("{\"\u{feff}klucz\":1,\"b\":2}".as_bytes()).unwrap();
    let o = doc.as_object().unwrap();
    assert_eq!(o.keys().collect::<Vec<_>>(), ["b", "klucz"]);
    assert!(o.get("klucz").is_none());
    assert_eq!(o.get("\u{feff}klucz"), Some(&Value::Integer(1)));
    assert_eq!(to_json(&doc, JsonFormat::Compact), "{\"b\":2,\"klucz\":1}");
    // Escaped, it stays.
    let doc = parse(b"[\"\\ufeffx\"]").unwrap();
    assert_eq!(doc.at(0).as_str(), Some("\u{feff}x"));
}

#[test]
fn lone_surrogates_are_kept_for_writing() {
    let doc = parse(b"[\"a\\ud800b\"]").unwrap();
    let Value::String(s) = doc.at(0) else {
        panic!()
    };
    assert_eq!(s.as_str(), "a\u{fffd}b");
    assert_eq!(s.lone_surrogates(), Some(&[0x61u16, 0xd800, 0x62][..]));
    assert_eq!(to_json(&doc, JsonFormat::Compact), "[\"a\\ud800b\"]");
}

/// `QJsonParseError::offset`: where the parser stood (rows Qt 6.12 answered through the vault's
/// oracle: an unterminated string's offset lies one past the end; a lone value's is 0).
#[test]
fn error_offsets() {
    let rows: [(&[u8], ParseErrorKind, usize); 8] = [
        (b"{ to nie jest JSON", ParseErrorKind::UnterminatedObject, 3),
        (b"{\"t", ParseErrorKind::UnterminatedString, 4),
        (b"{\"a\\u00e9", ParseErrorKind::UnterminatedString, 10),
        (b"\"journals\"", ParseErrorKind::IllegalValue, 0),
        (b"", ParseErrorKind::IllegalValue, 0),
        (b"true", ParseErrorKind::IllegalValue, 0),
        (b"{} x", ParseErrorKind::GarbageAtEnd, 3),
        (b"[1 2]", ParseErrorKind::MissingValueSeparator, 4),
    ];
    for (json, kind, offset) in rows {
        let error = parse(json).expect_err("refused");
        assert_eq!(
            (error.error, error.offset),
            (kind, offset),
            "{:?}",
            String::from_utf8_lossy(json)
        );
    }
}

#[test]
fn error_texts() {
    let cases: &[(&[u8], &str)] = &[
        (b"{", "unterminated object"),
        (b"{\"a\" 1}", "missing name separator"),
        (b"[1", "unterminated array"),
        (b"[1 2]", "missing value separator"),
        (b"\"tekst\"", "illegal value"),
        (b"[1e400]", "illegal number"),
        (b"[\"\\u12\"]", "invalid escape sequence"),
        (b"[\"\xc3\"]", "invalid UTF8 string"),
        (b"[\"abc", "unterminated string"),
        (b"[1,]", "object is missing after a comma"),
        (b"[1] x", "garbage at the end of the document"),
    ];
    for &(input, text) in cases {
        assert_eq!(
            parse(input).unwrap_err().error_string(),
            text,
            "{:?}",
            String::from_utf8_lossy(input)
        );
    }
    let deep = format!("{}{}", "[".repeat(1025), "]".repeat(1025));
    assert_eq!(
        parse(deep.as_bytes()).unwrap_err().to_string(),
        "too deeply nested document"
    );
}

#[test]
fn doubles_as_qt_writes_them() {
    let rows = [
        (1.5, "1.5"),
        (1e20, "1e+20"),
        (0.5, "0.5"),
        (1e-7, "1e-07"),
        (1e-4, "1e-04"),
        (0.001, "0.001"),
        (2.5e-3, "0.0025"),
        (-1.5e300, "-1.5e+300"),
        (1.2345678901234567e19, "12345678901234567000"),
        (123456.0, "123456"),
        (5e-324, "5e-324"),
        (f64::MAX, "1.7976931348623157e+308"),
        (-0.0, "0"),
        (0.1 + 0.2, "0.30000000000000004"),
    ];
    for (d, text) in rows {
        assert_eq!(format_double(d), text, "{d:e}");
    }
    assert_eq!(
        to_json(
            &Value::Array(vec![f64::NAN.into(), f64::INFINITY.into()]),
            JsonFormat::Compact
        ),
        "[null,null]"
    );
}

#[test]
fn layout() {
    let doc = parse(br#"{"a":[],"b":{},"c":[1,{"d":"e"}]}"#).unwrap();
    assert_eq!(
        to_json(&doc, JsonFormat::Indented),
        "{\n    \"a\": [\n    ],\n    \"b\": {\n    },\n    \"c\": [\n        1,\n        {\n            \"d\": \"e\"\n        }\n    ]\n}\n"
    );
    assert_eq!(
        to_json(&parse(b"[]").unwrap(), JsonFormat::Indented),
        "[\n]\n"
    );
    assert_eq!(
        to_json(&Value::from("x\u{1}\u{7f}"), JsonFormat::Indented),
        "\"x\\u0001\u{7f}\""
    );
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    fn value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            any::<i64>().prop_map(Value::Integer),
            any::<f64>()
                .prop_filter("finite, not whole", |d| d.is_finite() && d.fract() != 0.0)
                .prop_map(Value::Double),
            "\\PC{0,12}".prop_map(Value::from),
        ];
        leaf.prop_recursive(3, 24, 4, |inner| {
            prop_oneof![
                proptest::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
                proptest::collection::vec(("[a-zżó😀]{0,4}", inner), 0..4).prop_map(|members| {
                    let mut o = Object::new();
                    for (k, v) in members {
                        o.insert(k, v);
                    }
                    Value::Object(o)
                }),
            ]
        })
    }

    proptest! {
        #[test]
        fn anything_reads_without_panicking(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            let _ = parse(&bytes);
        }

        #[test]
        fn written_documents_read_back_the_same(v in value()) {
            let doc = Value::Array(vec![v]);
            for format in [JsonFormat::Compact, JsonFormat::Indented] {
                let text = to_json(&doc, format);
                let back = parse(text.as_bytes()).expect("reads back");
                prop_assert_eq!(to_json(&back, format), text);
            }
        }

        #[test]
        fn doubles_read_back_exactly(d in any::<f64>().prop_filter("finite", |d| d.is_finite())) {
            let text = format_double(d);
            let back: f64 = text.parse().expect("a number");
            prop_assert!(back == d || (back == 0.0 && d == 0.0));
        }
    }
}
