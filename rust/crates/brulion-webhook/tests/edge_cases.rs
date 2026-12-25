//! The edges of a request's body and path that `webhook.rs` leaves open: JSON behind a byte order
//! mark under every JSON type, a form's malformed and signed `%` escapes (`u8::from_str_radix`
//! takes a leading `+`), Polish letters percent-encoded, the token's path with several trailing
//! slashes, a look-alike segment, another case, a query or a fragment left in it; the cut at
//! [`MAX_TEXT_BYTES`] when a Polish letter or an emoji spans it; the Content-Type's charset quoted,
//! spaced, named twice or empty; the constant-time comparison's length and single-bit differences;
//! and properties over arbitrary bytes and headers.

use brulion_webhook::*;

const FORM: &[u8] = b"application/x-www-form-urlencoded";

fn ok(body: &[u8], content_type: &[u8]) -> Body {
    read_body(body, content_type).unwrap_or_else(|e| {
        panic!(
            "{:?} / {:?}: {e:?}",
            String::from_utf8_lossy(body),
            String::from_utf8_lossy(content_type)
        )
    })
}

#[test]
fn json_behind_a_byte_order_mark() {
    let body = "\u{feff}{\"zwierzę\":\"żółw\",\"liczba\":1}".as_bytes();
    let indented = "{\n    \"liczba\": 1,\n    \"zwierzę\": \"żółw\"\n}";
    for content_type in [
        &b"application/json"[..],
        b"application/json; charset=utf-8",
        b"application/problem+json",
        b"application/vnd.api+json; charset=\"UTF-8\"",
        b"",
        b"text/plain",
        FORM,
    ] {
        let b = ok(body, content_type);
        let name = String::from_utf8_lossy(content_type);
        assert_eq!(b.kind, BodyKind::Json, "{name}");
        assert_eq!(b.text, indented, "{name}");
        assert_eq!(b.bytes, body.len(), "{name}");
        assert!(!b.cut, "{name}");
    }
    // An empty array behind one (QJsonDocument indents it as "[\n]").
    let b = ok(b"\xEF\xBB\xBF[]", b"application/json");
    assert_eq!((b.kind, b.text.as_str()), (BodyKind::Json, "[\n]"));
    // Another media type keeps it text (without the mark).
    let b = ok("\u{feff}[\"ą\"]".as_bytes(), b"text/markdown");
    assert_eq!((b.kind, b.text.as_str()), (BodyKind::Text, "[\"ą\"]"));
    // Two marks: the JSON reader skips one only, so it is no JSON document — the text loses both.
    let two = "\u{feff}\u{feff}{\"a\":\"ł\"}".as_bytes();
    let b = ok(two, b"application/json");
    assert_eq!((b.kind, b.text.as_str()), (BodyKind::Json, "{\"a\":\"ł\"}"));
    let b = ok(two, b"");
    assert_eq!((b.kind, b.text.as_str()), (BodyKind::Text, "{\"a\":\"ł\"}"));
    // A mark alone is a body (not blank), with no text.
    let b = ok(b"\xEF\xBB\xBF", b"application/json");
    assert_eq!((b.kind, b.text.as_str(), b.bytes), (BodyKind::Json, "", 3));
}

#[test]
fn form_escapes() {
    // (A form that does not decode stays the text it was.)
    let rows: &[(&str, &[u8], BodyKind, &str)] = &[
        (
            "Polish letters",
            b"za%C5%BC%C3%B3%C5%82%C4%87+g%C4%99%C5%9Bl%C4%85=ja%C5%BA%C5%84",
            BodyKind::Form,
            "zażółć gęślą: jaźń",
        ),
        ("lower-case hex", b"%c5%bc=%c3%b3", BodyKind::Form, "ż: ó"),
        (
            "plus escaped",
            b"a=1%2B1+%3D+2",
            BodyKind::Form,
            "a: 1+1 = 2",
        ),
        (
            "ampersand and equals escaped",
            b"a%26b=c%3Dd",
            BodyKind::Form,
            "a&b: c=d",
        ),
        (
            "a name alone",
            b"a=1&flaga",
            BodyKind::Form,
            "a: 1\nflaga: ",
        ),
        ("empty pairs skipped", b"&&a=1&&", BodyKind::Form, "a: 1"),
        // `u8::from_str_radix` reads "+9" as 9 (a tab, which a form may hold): refused.
        ("plus sign", b"a=%+9", BodyKind::Text, "a=%+9"),
        ("plus sign, letter", b"a=%+A", BodyKind::Text, "a=%+A"),
        ("minus sign", b"a=%-1", BodyKind::Text, "a=%-1"),
        ("lone percent", b"a=%", BodyKind::Text, "a=%"),
        ("one digit", b"a=%a", BodyKind::Text, "a=%a"),
        (
            "one digit, then more",
            b"a=%4&b=1",
            BodyKind::Text,
            "a=%4&b=1",
        ),
        ("not hex", b"a=%zz", BodyKind::Text, "a=%zz"),
        ("space inside", b"a=% 1", BodyKind::Text, "a=% 1"),
        ("bad escape in a name", b"%G0=1", BodyKind::Text, "%G0=1"),
        ("NUL decoded", b"a=%00", BodyKind::Text, "a=%00"),
        (
            "escape character decoded",
            b"a=%1B%5B31m",
            BodyKind::Text,
            "a=%1B%5B31m",
        ),
        ("half a letter", b"a=%C5", BodyKind::Text, "a=%C5"),
        ("Latin-2 letter", b"a=%BF", BodyKind::Text, "a=%BF"),
        // (A tab and line ends decoded are fine.)
        ("tab decoded", b"a=x%09y", BodyKind::Form, "a: x\ty"),
    ];
    for &(name, body, kind, text) in rows {
        let b = ok(body, FORM);
        assert_eq!(b.kind, kind, "{name}");
        assert_eq!(b.text, text, "{name}");
    }
    // A form's look without its type is text.
    let b = ok(b"a=%C5%BC", b"text/plain");
    assert_eq!((b.kind, b.text.as_str()), (BodyKind::Text, "a=%C5%BC"));
}

#[test]
fn path_edges() {
    let t = "Zz09_-".repeat(7) + "q";
    assert!(is_token(&t));
    let rows: Vec<(&str, String, bool)> = vec![
        ("several trailing slashes", format!("/hooks/{t}///"), true),
        ("doubled leading slash", format!("//hooks/{t}"), true),
        ("prefix with a dot", format!("/./hooks/{t}"), true),
        ("look-alike segment", format!("/xhooks/{t}"), false),
        (
            "look-alike behind a prefix",
            format!("/a/xhooks/{t}"),
            false,
        ),
        ("upper-case segment", format!("/HOOKS/{t}"), false),
        ("mixed-case segment", format!("/Hooks/{t}"), false),
        ("no leading slash", format!("hooks/{t}"), false),
        ("empty segment between", format!("/hooks//{t}"), false),
        ("hooks after the token", format!("/{t}/hooks"), false),
        ("query left in", format!("/hooks/{t}?a=1"), false),
        ("fragment left in", format!("/hooks/{t}#x"), false),
        ("token with a dot", format!("/hooks/{}.", &t[..42]), false),
        ("token with a plus", format!("/hooks/{}+", &t[..42]), false),
        (
            "token with an equals sign",
            format!("/hooks/{}=", &t[..42]),
            false,
        ),
        ("token with a space", format!("/hooks/{} ", &t[..42]), false),
        (
            "token with a Polish letter",
            format!("/hooks/{}ż", &t[..41]),
            false,
        ),
        ("percent-encoded slash", format!("/hooks%2F{t}"), false),
        ("slashes only", "///".to_owned(), false),
    ];
    for (name, path, hook) in rows {
        let token = token_of_path(path.as_bytes());
        if hook {
            assert_eq!(token, t, "{name}");
        } else {
            assert_eq!(token, "", "{name}");
        }
    }
    let mut bytes = format!("/hooks/{}", &t[..42]).into_bytes();
    bytes.push(0xc5);
    assert_eq!(token_of_path(&bytes), "", "a byte that is no UTF-8");
    let mut bytes = b"/\xff\xfe/hooks/".to_vec();
    bytes.extend_from_slice(t.as_bytes());
    assert_eq!(token_of_path(&bytes), t, "no UTF-8 in the prefix");
}

#[test]
fn cut_at_polish_letters_and_emoji() {
    // Each character placed so that it starts `before` bytes ahead of the limit.
    for (letter, width) in [("ą", 2), ("ż", 2), ("ł", 2), ("€", 3), ("🙂", 4)] {
        assert_eq!(letter.len(), width);
        for before in 1..=width {
            let mut body = "a".repeat(MAX_TEXT_BYTES - before);
            body.push_str(letter);
            body.push_str("ółw");
            let b = ok(body.as_bytes(), b"text/plain; charset=utf-8");
            assert!(b.cut, "{letter} {before}");
            let fits = before == width;
            let expected = if fits {
                format!("{}{letter}", "a".repeat(MAX_TEXT_BYTES - before))
            } else {
                "a".repeat(MAX_TEXT_BYTES - before)
            };
            assert_eq!(b.text, expected, "{letter} {before}");
            assert_eq!(b.bytes, body.len(), "{letter} {before}");
            // The longest prefix that fits: the next character would not.
            let next = body[b.text.len()..].chars().next().unwrap();
            assert!(
                b.text.len() + next.len_utf8() > MAX_TEXT_BYTES,
                "{letter} {before}"
            );
        }
        // Exactly the limit with the letter last: whole.
        let mut body = "a".repeat(MAX_TEXT_BYTES - width);
        body.push_str(letter);
        let b = ok(body.as_bytes(), b"text/plain");
        assert!(!b.cut, "{letter}");
        assert_eq!(b.text, body, "{letter}");
    }
    // Text of Polish letters only: the cut lands on an even byte.
    let body = "żółć".repeat(MAX_TEXT_BYTES);
    let b = ok(body.as_bytes(), b"");
    assert!(b.cut);
    assert_eq!(b.text.len(), MAX_TEXT_BYTES);
    assert!(body.starts_with(&b.text));
    let body = format!("a{}", "ż".repeat(MAX_TEXT_BYTES));
    let b = ok(body.as_bytes(), b"");
    assert_eq!(b.text.len(), MAX_TEXT_BYTES - 1);
    // A form's decoded lines are cut as well.
    let mut form = b"opis=".to_vec();
    form.extend(b"%C5%BC".repeat(MAX_TEXT_BYTES));
    let b = ok(&form, FORM);
    assert_eq!(b.kind, BodyKind::Form);
    assert!(b.cut);
    assert_eq!(
        b.text,
        format!("opis: {}", "ż".repeat((MAX_TEXT_BYTES - 6) / 2))
    );
    // `cut_utf8` itself at every limit inside a 4-byte character.
    let text = "ż🙂ł";
    let rows = [
        (0, ""),
        (1, ""),
        (2, "ż"),
        (3, "ż"),
        (4, "ż"),
        (5, "ż"),
        (6, "ż🙂"),
        (7, "ż🙂"),
    ];
    for (max, head) in rows {
        assert_eq!(cut_utf8(text, max), (head.to_owned(), true), "{max}");
    }
    assert_eq!(cut_utf8(text, 8), (text.to_owned(), false));
    assert_eq!(cut_utf8("", 0), (String::new(), false));
}

#[test]
fn charsets() {
    let accepted: &[&[u8]] = &[
        b"text/plain; charset=\"UTF-8\"",
        b"text/plain; charset=\"utf-8\"",
        b"text/plain;charset=utf-8",
        b"text/plain ; charset = utf-8 ",
        b"text/plain;\tcharset\t=\t\"Utf-8\"\t",
        b"TEXT/PLAIN; CHARSET=UTF-8",
        b"text/plain; charset=utf8",
        b"text/plain; charset=US-ASCII",
        b"text/plain; format=flowed; charset=utf-8; delsp=yes",
        b"text/plain; charset=utf-8; charset=\"UTF-8\"",
        b"text/plain; format=flowed",
        b"text/plain; flowed",
        b"text/plain;",
        b"text/plain; ;; ",
        b"; charset=utf-8",
        b"text/plain; xcharset=latin1",
        b"text/plain; charset-x=latin1",
    ];
    for &content_type in accepted {
        let b = ok("Gęś".as_bytes(), content_type);
        assert_eq!(
            (b.kind, b.text.as_str()),
            (BodyKind::Text, "Gęś"),
            "{}",
            String::from_utf8_lossy(content_type)
        );
    }
    let refused: &[&[u8]] = &[
        b"text/plain; charset=latin1",
        b"text/plain; charset=\"iso-8859-2\"",
        b"text/plain; charset=windows-1250",
        b"text/plain; charset=utf-8; charset=latin1",
        b"text/plain; charset=latin1; charset=utf-8",
        b"text/plain; charset=",
        b"text/plain; charset=\"\"",
        b"text/plain; charset=\"",
        b"text/plain; charset='utf-8'",
        b"text/plain; charset=\"utf-8",
        b"text/plain; charset=utf-8\"",
        b"text/plain; charset=utf-16",
        b"text/plain; charset=utf_8",
        b"text/plain; charset=utf-8 x",
    ];
    for &content_type in refused {
        assert_eq!(
            read_body("Gęś".as_bytes(), content_type),
            Err(BodyError::Charset),
            "{}",
            String::from_utf8_lossy(content_type)
        );
        // Even an empty body is refused for its charset (the header is read first).
        assert_eq!(read_body(b"", content_type), Err(BodyError::Charset));
    }
    // Too large wins over a charset.
    let too_large = vec![b'a'; MAX_BODY_BYTES + 1];
    assert_eq!(
        read_body(&too_large, b"text/plain; charset=latin1"),
        Err(BodyError::TooLarge)
    );
    // Exactly the largest body is taken.
    let largest = vec![b'a'; MAX_BODY_BYTES];
    let b = ok(&largest, b"text/plain");
    assert!(b.cut);
    assert_eq!(b.bytes, MAX_BODY_BYTES);
}

#[test]
fn same_token_edges() {
    let t = "Zz09_-".repeat(7) + "q";
    assert!(same_token(&t, &t.clone()));
    assert!(same_token("", ""));
    assert!(!same_token("", "a"));
    assert!(!same_token("a", ""));
    assert!(!same_token("", &t));
    // Lengths alone tell them apart, even when the longer one goes on with NUL bytes.
    assert!(!same_token("abc", "abc\0"));
    assert!(!same_token("abc\0\0", "abc"));
    assert!(!same_token("\0", ""));
    // One bit apart at the start, in the middle and at the end.
    for at in [0, TOKEN_CHARS / 2, TOKEN_CHARS - 1] {
        for bit in 0..7 {
            let mut bytes = t.clone().into_bytes();
            bytes[at] ^= 1 << bit;
            let other = String::from_utf8(bytes).unwrap();
            assert!(!same_token(&t, &other), "{at} {bit}");
            assert!(!same_token(&other, &t), "{at} {bit}");
        }
    }
    // Multi-byte text: compared as bytes.
    assert!(same_token("żółw", "żółw"));
    assert!(!same_token("żółw", "żółv"));
    assert!(!same_token("ż", "z"));
}

mod properties {
    use super::*;
    use proptest::prelude::*;

    fn is_control(c: char) -> bool {
        (c < '\u{20}' && !matches!(c, '\t' | '\n' | '\r')) || c == '\u{7f}'
    }

    /// Nothing but what `QByteArray::trimmed()` takes off. (Rust's `trim_ascii()` leaves the
    /// vertical tab, which is blank here.)
    fn is_blank(bytes: &[u8]) -> bool {
        bytes.iter().all(|b| b" \t\n\x0b\x0c\r".contains(b))
    }

    proptest! {
        #[test]
        fn any_bytes_any_header(body in proptest::collection::vec(any::<u8>(), 0..300),
                                content_type in proptest::collection::vec(any::<u8>(), 0..60)) {
            match read_body(&body, &content_type) {
                Ok(b) => {
                    prop_assert!(b.text.len() <= MAX_TEXT_BYTES);
                    prop_assert_eq!(b.bytes, body.len());
                    prop_assert!(!b.cut);
                    // Taken only when it was UTF-8 (a blank body is ASCII white space).
                    prop_assert!(std::str::from_utf8(&body).is_ok());
                    prop_assert_eq!(b.kind == BodyKind::Empty, is_blank(&body));
                    if b.kind == BodyKind::Text {
                        prop_assert!(!b.text.chars().any(is_control));
                    }
                }
                Err(BodyError::TooLarge) => prop_assert!(false, "a small body is never too large"),
                Err(BodyError::NotUtf8) => prop_assert!(std::str::from_utf8(&body).is_err()),
                Err(BodyError::Binary) => {
                    let text = std::str::from_utf8(&body).unwrap();
                    prop_assert!(text.chars().any(is_control));
                }
                Err(BodyError::Charset) => {
                    prop_assert!(content_type.to_ascii_lowercase().windows(7).any(|w| w == b"charset"));
                }
            }
        }

        #[test]
        fn polish_text_cut_near_the_limit(extra in 0usize..40, offset in 0usize..4,
                                          letters in proptest::collection::vec(
                                              proptest::sample::select(vec!['ą', 'ć', 'ę', 'ł', 'ń', 'ó', 'ś', 'ź', 'ż', 'a', '€', '🙂']),
                                              1..20)) {
            let mut text = "a".repeat(MAX_TEXT_BYTES - 40 - offset);
            while text.len() < MAX_TEXT_BYTES + extra {
                text.extend(letters.iter());
            }
            let b = read_body(text.as_bytes(), b"text/plain; charset=utf-8").unwrap();
            prop_assert_eq!(b.kind, BodyKind::Text);
            prop_assert!(text.starts_with(&b.text));
            prop_assert!(b.text.len() <= MAX_TEXT_BYTES);
            prop_assert_eq!(b.cut, text.len() > MAX_TEXT_BYTES);
            if b.cut {
                // The longest prefix that fits.
                let next = text[b.text.len()..].chars().next().unwrap();
                prop_assert!(b.text.len() + next.len_utf8() > MAX_TEXT_BYTES);
            }
        }

        #[test]
        fn forms_of_any_text_round_trip(pairs in proptest::collection::vec(
                                            ("[a-zżółćęśąźń]{1,8}", "[ -~ąćęłńóśźż\t]{0,12}"), 1..5)) {
            let encode = |s: &str| -> String {
                s.bytes().map(|b| match b {
                    b' ' => "+".to_owned(),
                    b'a'..=b'z' | b'0'..=b'9' => char::from(b).to_string(),
                    _ => format!("%{b:02X}"),
                }).collect()
            };
            let body: Vec<String> = pairs.iter().map(|(n, v)| format!("{}={}", encode(n), encode(v))).collect();
            let b = read_body(body.join("&").as_bytes(), FORM).unwrap();
            prop_assert_eq!(b.kind, BodyKind::Form);
            let lines: Vec<String> = pairs.iter().map(|(n, v)| format!("{n}: {v}")).collect();
            prop_assert_eq!(b.text, lines.join("\n"));
        }
    }
}
