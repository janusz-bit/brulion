//! Rows of Qt 6.12's own `tst_qstring.cpp` (`toDouble_data`, `fromUtf8_data` with the whole byte
//! array — a `QByteArray` stops at no NUL there) and `tst_qbytearray.cpp`-style rows.

use brulion_qt::{from_utf8, to_double};

#[test]
fn to_double_rows() {
    let ok = [
        ("0.000000000931322574615478515625", 2f64.powi(-30)),
        (" 123.45", 123.45),
        ("0.1e10", 0.1e10),
        ("0.1e-10", 0.1e-10),
        ("1e10", 1.0e10),
        ("1e+10", 1.0e10),
        ("1e-10", 1.0e-10),
        (" 1e10", 1.0e10),
        ("  1e+10", 1.0e10),
        ("   1e-10", 1.0e-10),
        ("1.", 1.0),
        (".1", 0.1),
        ("1.2345", 1.2345),
        ("12345.6", 12345.6),
        ("1.2345e+01", 12.345),
        ("1.2345E+01", 12.345),
        ("123.45 ", 123.45),
        (" 123.45 ", 123.45),
    ];
    for (text, v) in ok {
        assert_eq!(to_double(text), Some(v), "{text:?}");
    }
    for text in ["", "aa123.45aa", "123.45aa", "123erf", "abc"] {
        assert_eq!(to_double(text), None, "{text:?}");
    }
}

#[test]
fn from_utf8_rows() {
    let rows: [(&[u8], &str); 12] = [
        (b"abcdefgh", "abcdefgh"),
        (
            b"\xc3\xb6\xc3\xa4\xc3\xbc\xc3\x96\xc3\x84\xc3\x9c\xc3\xb8\xc3\xa6\xc3\xa5\xc3\x98\xc3\x86\xc3\x85",
            "öäüÖÄÜøæåØÆÅ",
        ),
        (b"\xd7\xa9\xd7\x93\xd7\x92", "\u{5e9}\u{5d3}\u{5d2}"),
        (b"\xe2\x82\xac some text", "€ some text"),
        // An initial byte order mark is dropped, a second one (a ZWNBSP) is not.
        (b"\xef\xbb\xbf", ""),
        (b"\xef\xbb\xbfhello", "hello"),
        (b"\xef\xbb\xbf\xef\xbb\xbf", "\u{feff}"),
        (b"\xef\xbb\xbfhello\xef\xbb\xbf", "hello\u{feff}"),
        (
            b"hello\xe4h\xe4\xe4\xf6\xe4a\xc4",
            "hello\u{fffd}h\u{fffd}\u{fffd}\u{fffd}\u{fffd}a\u{fffd}",
        ),
        (
            b"Prohl\xed\xbee\xe8 plugin\xf9 Netscape",
            "Prohl\u{fffd}\u{fffd}e\u{fffd} plugin\u{fffd} Netscape",
        ),
        (b"\0abcd", "\0abcd"),
        (b"ab\0cd", "ab\0cd"),
    ];
    for (bytes, text) in rows {
        assert_eq!(from_utf8(bytes), text, "{bytes:?}");
    }
    assert_eq!(
        from_utf8("Zażółć gęślą jaźń".as_bytes()),
        "Zażółć gęślą jaźń"
    );
}
