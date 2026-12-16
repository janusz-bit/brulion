//! Hardening: nesting at Qt's limit on a small thread stack, byte order marks, `\u` escapes
//! (lone, reversed, truncated, not hex), and every finite double written and read back.

use brulion_qtjson::*;

/// The stack of a small worker thread (such as Android's 256 KiB ones).
const SMALL_STACK: usize = 256 * 1024;

fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(f)
        .expect("a thread")
        .join()
        .expect("no panic or stack overflow")
}

fn nested_arrays(depth: usize) -> String {
    format!("{}{}", "[".repeat(depth), "]".repeat(depth))
}

fn nested_objects(depth: usize) -> String {
    // `{"a":{"a":…{}…}}`: `depth` objects.
    format!(
        "{}{{}}{}",
        "{\"a\":".repeat(depth - 1),
        "}".repeat(depth - 1)
    )
}

fn depth(v: &Value) -> usize {
    // Iterative, so that measuring cannot overflow either.
    let mut d = 0;
    let mut v = v;
    loop {
        d += 1;
        v = match v {
            Value::Array(a) if !a.is_empty() => &a[0],
            Value::Object(o) if !o.is_empty() => o.value("a"),
            _ => return d,
        };
    }
}

#[test]
fn nesting_limit_on_a_256_kib_stack() {
    for (name, make) in [
        ("arrays", nested_arrays as fn(usize) -> String),
        ("objects", nested_objects),
    ] {
        let at_limit = make(1024);
        let (ok, depth_read) = on_small_stack(move || {
            let doc = parse(at_limit.as_bytes());
            let d = doc.as_ref().map(depth).unwrap_or(0);
            // (The written text must not overflow either.)
            let text = doc.as_ref().map(|v| to_json(v, JsonFormat::Compact));
            let indented = doc.as_ref().map(|v| to_json(v, JsonFormat::Indented).len());
            (
                doc.is_ok() && text.as_deref() == Ok(at_limit.as_str()) && indented.is_ok(),
                d,
            )
        });
        assert!(ok, "{name}: depth 1024 reads and writes back");
        assert_eq!(depth_read, 1024, "{name}");

        let over = make(1025);
        let error = on_small_stack(move || parse(over.as_bytes()).map(|_| ()));
        let error = error.expect_err(name);
        assert_eq!(error.error, ParseErrorKind::DeepNesting, "{name}");
        assert_eq!(error.error_string(), "too deeply nested document");
    }
}

#[test]
fn far_too_deep_is_refused_on_a_256_kib_stack() {
    // Unclosed and closed, mixed arrays and objects, far beyond the limit.
    for doc in [
        "[".repeat(100_000),
        nested_arrays(50_000),
        "[{\"k\":".repeat(20_000),
    ] {
        let error = on_small_stack(move || parse(doc.as_bytes()).map(|_| ()));
        assert_eq!(error.unwrap_err().error, ParseErrorKind::DeepNesting);
    }
}

#[test]
fn byte_order_marks() {
    const BOM: &str = "\u{feff}";
    // Before a value, and before white space and a value.
    assert_eq!(
        parse(format!("{BOM}[1]").as_bytes()),
        Ok(Value::Array(vec![1.into()]))
    );
    assert_eq!(
        parse(format!("{BOM} \n{{\"ą\":true}}").as_bytes())
            .unwrap()
            .get("ą"),
        &Value::Bool(true)
    );
    // Qt skips one only when more than its three bytes follow: a BOM alone (or with one byte)
    // is read as a value, an illegal number.
    for input in [BOM.to_owned(), format!("{BOM} "), String::new()] {
        let error = parse(input.as_bytes()).expect_err("refused");
        assert!(
            matches!(
                error.error,
                ParseErrorKind::IllegalNumber | ParseErrorKind::IllegalValue
            ),
            "{input:?}: {error:?}"
        );
    }
    assert_eq!(
        parse(BOM.as_bytes()).unwrap_err().error,
        ParseErrorKind::IllegalNumber
    );
    // Only the first BOM is skipped: a second is no value.
    assert_eq!(
        parse(format!("{BOM}{BOM}[]").as_bytes()).unwrap_err().error,
        ParseErrorKind::IllegalNumber
    );
    // After white space it is not skipped.
    assert_eq!(
        parse(format!(" {BOM}[]").as_bytes()).unwrap_err().error,
        ParseErrorKind::IllegalNumber
    );
    // A BOM after the document is garbage.
    assert_eq!(
        parse(format!("[]{BOM}").as_bytes()).unwrap_err().error,
        ParseErrorKind::GarbageAtEnd
    );
    // Half a BOM is not one.
    assert!(parse(b"\xef\xbb[]").is_err());
}

fn string_of(json: &str) -> JsonString {
    match parse(json.as_bytes()).expect(json).at(0) {
        Value::String(s) => s.clone(),
        other => panic!("{json}: {other:?}"),
    }
}

#[test]
fn unicode_escapes() {
    // A pair is one character, written back as UTF-8.
    let s = string_of(r#"["\ud83d\ude00"]"#);
    assert_eq!(s.as_str(), "😀");
    assert_eq!(s.lone_surrogates(), None);
    assert_eq!(
        to_json(&Value::Array(vec![Value::String(s)]), JsonFormat::Compact),
        "[\"😀\"]"
    );
    // Upper-case hex too; Polish letters escaped and raw.
    assert_eq!(string_of(r#"["\uD83D\uDE00"]"#).as_str(), "😀");
    assert_eq!(
        string_of(r#"["\u0105\u0107\u0119\u0142\u0144\u00f3\u015b\u017a\u017c"]"#).as_str(),
        "ąćęłńóśźż"
    );
    assert_eq!(string_of("[\"ąćęłńóśźż\\n\"]").as_str(), "ąćęłńóśźż\n");

    // Lone and reversed surrogates are kept, and written back as Qt writes them.
    for (json, units) in [
        (r#"["\ud800"]"#, &[0xd800u16][..]),
        (r#"["\udc00"]"#, &[0xdc00][..]),
        (r#"["\udc00\ud800"]"#, &[0xdc00, 0xd800][..]),
        (r#"["\ud800\ud800"]"#, &[0xd800, 0xd800][..]),
        (r#"["ą\ud83d"]"#, &[0x105, 0xd83d][..]),
        (r#"["\ud83dx\ude00"]"#, &[0xd83d, 0x78, 0xde00][..]),
    ] {
        let s = string_of(json);
        assert_eq!(s.lone_surrogates(), Some(units), "{json}");
        assert!(s.as_str().contains('\u{fffd}'), "{json}");
        let doc = Value::Array(vec![Value::String(s.clone())]);
        let written = to_json(&doc, JsonFormat::Compact);
        assert_eq!(written.to_lowercase(), json.to_lowercase(), "{json}");
        assert_eq!(string_of(&written), s, "{json}");
    }
    // A pair split across a raw high and an escaped low surrogate is no pair in Rust's UTF-8
    // (a raw surrogate is illegal UTF-8).
    assert_eq!(
        parse(b"[\"\xed\xa0\xbd\\ude00\"]").unwrap_err().error,
        ParseErrorKind::IllegalUtf8String
    );

    // Truncated and non-hex escapes are illegal.
    for json in [
        r#"["\u"]"#,
        r#"["\u1"]"#,
        r#"["\u12"]"#,
        r#"["\u123"]"#,
        r#"["\u12g4"]"#,
        r#"["\uzzzz"]"#,
        r#"["\u-123"]"#,
        r#"["\u+123"]"#,
        r#"["\u 123"]"#,
        "[\"\\u\u{105}12\"]",
    ] {
        assert_eq!(
            parse(json.as_bytes()).unwrap_err().error,
            ParseErrorKind::IllegalEscapeSequence,
            "{json}"
        );
    }
    // A backslash at the very end, or an escape cut by the end.
    for json in [&b"[\"\\"[..], b"[\"\\u12", b"[\"\\ud83d\\u"] {
        let error = parse(json).unwrap_err();
        assert!(
            matches!(
                error.error,
                ParseErrorKind::IllegalEscapeSequence | ParseErrorKind::UnterminatedString
            ),
            "{:?}: {error:?}",
            String::from_utf8_lossy(json)
        );
    }
    // An unknown escape is the character itself; raw control characters are taken.
    assert_eq!(string_of(r#"["\x\q\'"]"#).as_str(), "xq'");
    assert_eq!(
        string_of("[\"a\u{1}\tb\u{1f}\"]").as_str(),
        "a\u{1}\tb\u{1f}"
    );
    assert_eq!(string_of(r#"["\u0000"]"#).as_str(), "\0");
    assert_eq!(
        to_json(
            &Value::Array(vec!["\0\u{1}\u{1f}\u{7f}".into()]),
            JsonFormat::Compact
        ),
        "[\"\\u0000\\u0001\\u001f\u{7f}\"]"
    );
}

/// A double written as Qt writes it reads back as the same number. Qt reads a whole number that
/// fits 64 bits as an integer (`QJsonValue` keeps it so), and never writes `-0`: `-0.0` reads back
/// as the integer 0 (equal as a number, its sign lost, as in Qt). Any other double reads back
/// bit for bit. NaN and the infinities are written as `null`.
fn assert_double_reads_back(d: f64) {
    let text = format_double(d);
    let doc = parse(format!("[{text}]").as_bytes()).unwrap_or_else(|e| panic!("{d:e} {text}: {e}"));
    match doc.at(0) {
        Value::Double(back) => assert_eq!(back.to_bits(), d.to_bits(), "{d:e} → {text}"),
        Value::Integer(n) => {
            assert_eq!(d.fract(), 0.0, "{d:e} → {text}");
            assert_eq!(*n as f64, d, "{d:e} → {text}");
        }
        other => panic!("{d:e} → {text}: {other:?}"),
    }
    // Through the writer of documents too.
    let written = to_json(&Value::Array(vec![Value::Double(d)]), JsonFormat::Compact);
    assert_eq!(written, format!("[{text}]"));
}

#[test]
fn edge_doubles_read_back() {
    let edges = [
        5e-324,
        -5e-324,
        f64::from_bits(1),
        f64::from_bits(0x000f_ffff_ffff_ffff), // the largest subnormal
        f64::MIN_POSITIVE,
        -f64::MIN_POSITIVE,
        f64::MIN_POSITIVE * (1.0 + f64::EPSILON),
        1e21,
        1e-7,
        1e-5,
        1e-4,
        1e15,
        1e16,
        1e17,
        1e20,
        1e22,
        1e23,
        123456789012345680000.0,
        0.1,
        0.3,
        2.0f64.powi(53),
        2.0f64.powi(53) + 2.0,
        2.0f64.powi(63),
        -(2.0f64.powi(63)),
        2.0f64.powi(64),
        f64::MAX,
        f64::MIN,
        f64::EPSILON,
        1.0 - f64::EPSILON / 2.0,
        std::f64::consts::PI,
        -1.5e300,
        f64::from_bits(1e23f64.to_bits() - 1), // (the double just below 1e23)
        0.0,
    ];
    for d in edges {
        assert_double_reads_back(d);
    }
    // -0.0: written "0", read as the integer 0 (Qt has no -0 in JSON).
    assert_eq!(format_double(-0.0), "0");
    assert_eq!(parse(b"[-0.0]").unwrap().at(0), &Value::Integer(0));
    assert_eq!(parse(b"[-0]").unwrap().at(0), &Value::Integer(0));
    assert_double_reads_back(-0.0);
    // Not finite: `null`.
    for d in [f64::NAN, -f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            to_json(&Value::Array(vec![Value::Double(d)]), JsonFormat::Compact),
            "[null]"
        );
    }
    // Every power of ten and two in range, and the doubles next to them.
    for e in -324..=308 {
        let d: f64 = format!("1e{e}").parse().unwrap();
        if d != 0.0 {
            for x in [
                d,
                f64::from_bits(d.to_bits() + 1),
                f64::from_bits(d.to_bits() - 1),
            ] {
                assert_double_reads_back(x);
                assert_double_reads_back(-x);
            }
        }
    }
    for e in -1074..=1023 {
        assert_double_reads_back(2.0f64.powi(e));
    }
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    /// Strings with Polish letters, emoji, control characters and (in values) lone surrogates.
    fn text() -> impl Strategy<Value = JsonString> {
        prop_oneof![
            "[a-zA-Z0-9ąćęłńóśźżĄĆĘŁŃÓŚŹŻ😀 \"\\\\/\n\t\u{1}\u{7f}]{0,10}"
                .prop_map(JsonString::from),
            proptest::collection::vec(
                prop_oneof![
                    Just(0xd800u16),
                    Just(0xdc00),
                    Just(0xd83d),
                    Just(0xde00),
                    Just(0x0105),
                    Just(0x017c),
                    Just(0x0041),
                    Just(0x0000),
                ],
                0..8
            )
            .prop_map(|units| JsonString::from_utf16(&units)),
        ]
    }

    /// A double as Qt reads it back: a whole one that fits 64 bits is an integer.
    fn as_read(d: f64) -> Value {
        const LIMIT: f64 = 9_223_372_036_854_775_808.0; // 2^63
        if d.fract() == 0.0 && (-LIMIT..LIMIT).contains(&d) {
            Value::Integer(d as i64)
        } else {
            Value::Double(d)
        }
    }

    fn value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            any::<i64>().prop_map(Value::Integer),
            any::<f64>()
                .prop_filter("finite", |d| d.is_finite())
                .prop_map(as_read),
            text().prop_map(Value::String),
        ];
        leaf.prop_recursive(5, 48, 5, |inner| {
            prop_oneof![
                proptest::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
                // (Keys without lone surrogates or U+E000…U+FFFF: a program's and the parser's
                // orders of keys are the same then — see `Object`.)
                proptest::collection::vec(("[aząćęłńóśźż😀\\\\\"]{0,4}", inner), 0..5).prop_map(
                    |members| {
                        let mut o = Object::new();
                        for (k, v) in members {
                            o.insert(k, v);
                        }
                        Value::Object(o)
                    }
                ),
            ]
        })
    }

    /// Pieces of JSON, good and broken, to glue together.
    const JSON_PIECES: &[&[u8]] = &[
        b"[",
        b"]",
        b"{",
        b"}",
        b":",
        b",",
        b"\"",
        b"\\",
        b"\\u",
        b"\\ud83d",
        b"\\udc00",
        b"1",
        b"-",
        b".",
        b"e",
        b"+",
        b"0",
        b"null",
        b"tru",
        b" ",
        b"\xef\xbb\xbf",
        "ą".as_bytes(),
        b"\xc3",
        b"\xed\xa0\x80",
        b"\x00",
    ];

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        #[test]
        fn arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
            let _ = parse(&bytes);
        }

        #[test]
        fn json_like_bytes_never_panic(
            parts in proptest::collection::vec(
                proptest::sample::select(JSON_PIECES),
                0..48,
            )
        ) {
            let _ = parse(&parts.concat());
        }

        #[test]
        fn written_values_read_back_equal(v in value()) {
            for doc in [Value::Array(vec![v.clone()]), {
                let mut o = Object::new();
                o.insert("ąćęłńóśźż", v);
                Value::Object(o)
            }] {
                for format in [JsonFormat::Compact, JsonFormat::Indented] {
                    let text = to_json(&doc, format);
                    let back = parse(text.as_bytes()).expect("reads back");
                    prop_assert_eq!(&back, &doc, "{}", text);
                }
            }
        }

        #[test]
        fn finite_doubles_read_back(d in any::<f64>().prop_filter("finite", |d| d.is_finite())) {
            assert_double_reads_back(d);
        }

        #[test]
        fn subnormal_doubles_read_back(bits in 1u64..0x0010_0000_0000_0000, negative: bool) {
            let d = f64::from_bits(bits);
            assert_double_reads_back(if negative { -d } else { d });
        }

        #[test]
        fn doubles_of_any_bits_read_back(bits: u64) {
            let d = f64::from_bits(bits);
            if d.is_finite() {
                assert_double_reads_back(d);
            }
        }
    }
}
