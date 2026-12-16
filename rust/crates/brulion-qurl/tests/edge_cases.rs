//! Fixed edge cases pinning Qt's behaviour: inet_aton's IPv4 forms, path normalisation, query
//! values with delimiters and Polish letters, IDNA hosts, and hostile escapes.

use brulion_qurl::{ParsingMode, Url, UrlQuery, encode_query_value, from_percent_encoding};

fn host(text: &str) -> (String, bool) {
    let u = Url::parse(&format!("http://{text}/"), ParsingMode::Strict);
    (u.host(), u.is_valid())
}

/// `QIPAddressUtils::parseIp4`'s forms (the valid rows of Qt's `tst_QIpAddress::parseIp4`),
/// written back dotted.
#[test]
fn inet_aton_forms() {
    for (text, dotted) in [
        ("127.1", "127.0.0.1"),
        ("0x7f.1", "127.0.0.1"),
        ("0x7F.0.0.1", "127.0.0.1"),
        ("2130706433", "127.0.0.1"),
        ("0177.0.0.1", "127.0.0.1"),
        ("0177.1", "127.0.0.1"),
        ("0x7f.0x1", "127.0.0.1"),
        ("0", "0.0.0.0"),
        ("000.000.000.000", "0.0.0.0"),
        ("000001.000002.000000003.000000000004", "1.2.3.4"),
        ("012.0250.0377.0377", "10.168.255.255"),
        ("0xa.0xa.0x7f.0xff", "10.10.127.255"),
        ("1.2.3", "1.2.0.3"),
        ("1.2", "1.0.0.2"),
        ("1", "0.0.0.1"),
        ("1.2.257", "1.2.1.1"),
        ("1.0x010101", "1.1.1.1"),
        ("4294967295", "255.255.255.255"),
        ("0xffffffff", "255.255.255.255"),
    ] {
        assert_eq!(host(text), (dotted.to_owned(), true), "{text}");
        let u = Url::new(&format!("http://{text}:8080/ścieżka"));
        assert_eq!(
            u.to_encoded(),
            format!("http://{dotted}:8080/%C5%9Bcie%C5%BCka")
        );
    }
}

/// No IPv4 address (the invalid rows of `tst_QIpAddress::parseIp4` and overflows): QUrl takes
/// such a host as a name — kept as it is when it is a valid one, the URL invalid when not.
#[test]
fn not_inet_aton() {
    for text in [
        "256.0.0.1",
        "08.0.0.1",
        "09",
        "0xfffffffff",
        "4294967296",
        "999999999999999999999",
        "2.2.2.257",
        "257.2.2.2",
        "2.2.0x01010101",
        "2.0x01010101",
        "1.2.3.4.5",
        "0x1g",
        "1.2.3a.4",
        "a.2.3.4",
        "1.",
        "1.2.3.4.",
    ] {
        assert_eq!(host(text), (text.to_owned(), true), "{text}");
    }
    for text in [
        ".", "..", "...", "....", ".1.2.3", "1.2.3..4", "1..2", "-1", "-1.1",
    ] {
        assert!(!host(text).1, "{text}");
    }
}

#[test]
fn ipv6_and_future_hosts() {
    assert_eq!(host("[::1]"), ("::1".to_owned(), true));
    assert_eq!(
        host("[0:0:0:0:0:ffff:7f00:1]"),
        ("::ffff:127.0.0.1".to_owned(), true)
    );
    assert!(!host("[v7.ż]").1);
    for bad in [
        "[",
        "[]",
        "[::1",
        "[:::]",
        "[::1%25]",
        "[1:2:3:4:5:6:7:8:9]",
        "[v]",
        "[v.x]",
    ] {
        assert!(!host(bad).1, "{bad}");
    }
}

/// `adjusted(NormalizePathSegments)`: ".." above the root dropped, repeated slashes kept
/// (but in a file URL), the path then percent-encoded.
#[test]
fn path_normalization() {
    for (url, path) in [
        ("http://h/..", "/"),
        ("http://h/../../a", "/a"),
        ("http://h//a//../b", "//a/b"),
        ("http://h/a/b/c/./../../g", "/a/g"),
        ("http://h/mid/content=5/../6", "/mid/6"),
        ("http://h/a/..", "/"),
        ("http://h/a/.", "/a/"),
        ("http://h/a/./", "/a/"),
        (
            "http://h/zażółć/./gęślą/../jaźń 😀",
            "/za%C5%BC%C3%B3%C5%82%C4%87/ja%C5%BA%C5%84%20%F0%9F%98%80",
        ),
        ("http://h/%2E%2E/a", "/a"),
        ("http://h/a/..%2Fb/../c", "/a/c"),
        ("file:///a//b/./c/..", "/a/b/"),
        ("file:///../a", "/../a"),
    ] {
        assert_eq!(Url::new(url).normalized_path_fully_encoded(), path, "{url}");
    }
}

/// `QUrl::resolved` with the TODO's paths against a base.
#[test]
fn resolving_dot_segments() {
    let base = Url::new("http://a/b/c/d;p?q");
    for (relative, resolved) in [
        ("../../../g", "http://a/g"),
        ("/./g", "http://a/g"),
        ("/../g", "http://a/g"),
        ("mid/content=5/../6", "http://a/b/c/mid/6"),
        ("./../../g/.", "http://a/g/"),
        ("g/..", "http://a/b/c/"),
        ("zażółć/./../ż", "http://a/b/c/%C5%BC"),
    ] {
        assert_eq!(
            base.resolved(&Url::new(relative)).to_encoded(),
            resolved,
            "{relative}"
        );
    }
}

/// Query values with the delimiters and Polish letters: written escaped, read back as given.
#[test]
fn query_values() {
    for (value, encoded) in [
        ("a&b", "a%26b"),
        ("a=b", "a%3Db"),
        ("a+b", "a+b"),
        ("a b", "a%20b"),
        ("#x", "%23x"),
        ("100%", "100%25"),
        ("%zz", "%25zz"),
        ("%4", "%254"),
        ("%", "%25"),
        (
            "ąćęłńóśźż",
            "%C4%85%C4%87%C4%99%C5%82%C5%84%C3%B3%C5%9B%C5%BA%C5%BC",
        ),
        (
            "ZAŻÓŁĆ GĘŚLĄ JAŹŃ",
            "ZA%C5%BB%C3%93%C5%81%C4%86%20G%C4%98%C5%9AL%C4%84%20JA%C5%B9%C5%83",
        ),
        ("😀", "%F0%9F%98%80"),
        ("\"<>\\^`{|}", "%22%3C%3E%5C%5E%60%7B%7C%7D"),
        ("\u{0}\u{7f}", "%00%7F"),
    ] {
        assert_eq!(encode_query_value(value), encoded, "{value:?}");
        assert_eq!(from_percent_encoding(encoded), value, "{value:?}");
        let mut query = UrlQuery::new();
        query.add_query_item("k", value);
        query.add_query_item("ż", "1");
        assert_eq!(query.query(), format!("k={encoded}&%C5%BC=1"));
        let url = Url::new(&format!("http://h/?{}#f", query.query()));
        let back = UrlQuery::from_url(&url);
        assert_eq!(back.query_item_value_decoded("k"), value, "{value:?}");
        assert!(back.has_query_item("ż"));
        assert_eq!(back.query_item_value("ż"), "1");
    }
    // A value whose every '%' is an escape keeps them (upper-case, unreserved decoded), as
    // QUrlQuery::addQueryItem does.
    assert_eq!(encode_query_value("%41%2f%c5%bc"), "A%2F%C5%BC");
    assert_eq!(encode_query_value("%e2%82"), "%E2%82");
    assert_eq!(encode_query_value("%00"), "%00");
    assert_eq!(encode_query_value("%41%"), "%2541%25");
    // PrettyDecoded keeps delimiters escaped; FullyDecoded does not.
    let q = UrlQuery::from_query("k=a%26b%3Dc%20%C5%BC");
    assert_eq!(q.query_item_value("k"), "a%26b%3Dc ż");
    assert_eq!(q.query_item_value_decoded("k"), "a&b=c ż");
    assert_eq!(UrlQuery::from_query("&&a&=b&c=").query(), "a&=b&c=");
}

/// `QUrl::fromPercentEncoding`: a '%' too near the end stays, a non-hex digit counts as -1, the
/// bytes then read as UTF-8 (a bad byte U+FFFD, a leading byte order mark dropped).
#[test]
fn hostile_percent_decoding() {
    for (text, decoded) in [
        ("%", "%"),
        ("%4", "%4"),
        ("a%", "a%"),
        ("%41", "A"),
        ("%zz", "\u{fffd}"),
        ("%e2%82", "\u{fffd}\u{fffd}"),
        ("%e2%82%ac", "€"),
        ("%00", "\u{0}"),
        ("%C5%BC%c3%b3%", "żó%"),
        ("ż%C5", "ż\u{fffd}"),
        ("%EF%BB%BFa", "a"),
        ("+", "+"),
    ] {
        assert_eq!(from_percent_encoding(text), decoded, "{text:?}");
    }
}

/// Hosts through IDNA: lower-cased and mapped, shown in Unicode only for a top-level domain on
/// Qt's whitelist, always written as ACE.
#[test]
fn idna_hosts() {
    for (text, shown, encoded) in [
        ("zażółć.pl", "zażółć.pl", "xn--za-6ja4f8n1l.pl"),
        ("ZAŻÓŁĆ.PL", "zażółć.pl", "xn--za-6ja4f8n1l.pl"),
        ("xn--za-6ja4f8n1l.pl", "zażółć.pl", "xn--za-6ja4f8n1l.pl"),
        (
            "gęślą-jaźń.example",
            "xn--gl-ja-4wa2lnovg3l.example",
            "xn--gl-ja-4wa2lnovg3l.example",
        ),
        ("Gęślą-Jaźń.pl", "gęślą-jaźń.pl", "xn--gl-ja-4wa2lnovg3l.pl"),
        // UTS #46 nontransitional processing (Qt 6's default): 'ß' stays.
        ("straße.de", "straße.de", "xn--strae-oqa.de"),
        ("łódź.com", "łódź.com", "xn--d-uga0v4h.com"),
        ("łódź.xyz", "xn--d-uga0v4h.xyz", "xn--d-uga0v4h.xyz"),
        // Non-canonical Punycode decodes, and is then written canonically (as Qt does).
        ("xn--zzzz.pl", "箲箥.pl", "xn--zzzza.pl"),
        // Punycode that does not decode (an overflow) is a valid ASCII label: kept as ACE.
        (
            "xn--99999999999.pl",
            "xn--99999999999.pl",
            "xn--99999999999.pl",
        ),
    ] {
        let u = Url::parse(&format!("https://{text}/"), ParsingMode::Strict);
        assert!(u.is_valid(), "{text}");
        assert_eq!(u.host(), shown, "{text}");
        assert_eq!(u.to_encoded(), format!("https://{encoded}/"), "{text}");
    }
    for bad in [
        "xn--a-ą.pl",
        "-zażółć.pl",
        "zażółć..pl",
        "ex ample.pl",
        "%zz.pl",
        &format!("{}.pl", "ż".repeat(64)),
    ] {
        let u = Url::parse(&format!("https://{bad}/"), ParsingMode::Strict);
        assert!(!u.is_valid(), "{bad}");
    }
}
