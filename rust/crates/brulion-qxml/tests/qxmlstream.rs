//! Rows of Qt 6.12's own `tst_qxmlstream.cpp` that apply to what is ported (no devices, no
//! `addData` after an error, no writer errors or auto-formatting), then Brulion's.

use brulion_qxml::{ErrorKind, Reader, TokenType, Writer};

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Every token of `xml` read as Qt's tests read it (`while (!atEnd()) readNext()`).
fn read_all(reader: &mut Reader) -> Vec<TokenType> {
    let mut tokens = Vec::new();
    while !reader.at_end() {
        tokens.push(reader.read_next());
    }
    tokens
}

#[test]
fn false_premature_error() {
    // testFalsePrematureError: an empty document ends prematurely; text before the first tag is
    // no start tag.
    let mut xml = Reader::from_bytes(b"");
    read_all(&mut xml);
    assert_eq!(xml.error(), ErrorKind::PrematureEnd);
    let mut xml = Reader::from_bytes(b"illegal<sta");
    read_all(&mut xml);
    assert!(xml.has_error());
    assert_eq!(xml.error(), ErrorKind::NotWellFormed);
    let mut xml = Reader::from_bytes(b"<start/>");
    read_all(&mut xml);
    assert!(!xml.has_error());
}

#[test]
fn fast_scan_name() {
    // test_fastScanName: 4096 is the limit of a name (with its prefix) the fast scanner takes.
    let b = |n: usize| "b".repeat(n);
    let a = |n: usize| "a".repeat(n);
    let rows = [
        (format!("<a:{}", b(4096 - 1)), ErrorKind::PrematureEnd),
        (format!("<a:{}", b(4096)), ErrorKind::NotWellFormed),
        (format!("<{}:{}", a(4000), b(96)), ErrorKind::PrematureEnd),
        (
            format!("<{}:{}", a(4000), b(96 + 1)),
            ErrorKind::NotWellFormed,
        ),
        (
            format!("<{}:{}", a(4000 + 1), b(96)),
            ErrorKind::NotWellFormed,
        ),
    ];
    for (i, (data, error)) in rows.iter().enumerate() {
        let mut reader = Reader::from_bytes(data.as_bytes());
        let tokens = read_all(&mut reader);
        assert_eq!(tokens.last(), Some(&TokenType::Invalid), "data{}", i + 1);
        assert_eq!(reader.error(), *error, "data{}", i + 1);
    }
}

#[test]
fn invalid_string_characters() {
    // invalidStringCharacters: a control character (here U+001A) is refused in attributes, text,
    // CDATA and names, written or as a character reference.
    const DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";
    let c = '\u{1a}';
    let rows: Vec<(bool, String)> = vec![
        (true, format!("{DECL}<root attr='aa'/>")),
        (false, format!("{DECL}<root attr='{c}'/>")),
        (false, format!("{DECL}<root attr='{c}abc'/>")),
        (false, format!("{DECL}<root attr='abc{c}efgx'/>")),
        (false, format!("{DECL}<root attr='abcde{c}'/>")),
        (true, format!("{DECL}<root attr='aa'>abcx1A</root>")),
        (false, format!("{DECL}<root attr='aa'>{c}</root>")),
        (false, format!("{DECL}<root attr='aa'>abc{c}def</root>")),
        (false, format!("{DECL}<root attr='aa'>abc{c}efg</root>")),
        (false, format!("{DECL}<root attr='aa'>abc{c}</root>")),
        (
            true,
            format!("{DECL}<root attr='aa'><![CDATA[abcdefghi]]></root>"),
        ),
        (
            false,
            format!("{DECL}<root attr='aa'><![CDATA[{c}]]></root>"),
        ),
        (
            false,
            format!("{DECL}<root attr='aa'><![CDATA[{c}abcdefghi]]></root>"),
        ),
        (
            false,
            format!("{DECL}<root attr='aa'><![CDATA[abcd{c}efghi]]></root>"),
        ),
        (
            false,
            format!("{DECL}<root attr='aa'><![CDATA[abcdefghi{c}]]></root>"),
        ),
        (
            false,
            format!("{DECL}<root attr='a{c}a'><![CDATA[abcdefghi{c}]]></root>"),
        ),
        (
            false,
            format!("{DECL}<roo{c}t attr='aa'><![CDATA[abcdefghi]]></roo{c}t>"),
        ),
        (true, format!("{DECL}<root attr='a&#xA0;'/>")),
        (false, format!("{DECL}<root attr='&#x1A;aaa'/>")),
        (false, format!("{DECL}<root attr='aaa&#x1A;aaa'/>")),
        (false, format!("{DECL}<root attr='aaa&#x1A;'/>")),
        (true, format!("{DECL}<root attr='a&#160;'/>")),
        (false, format!("{DECL}<root attr='&#26;aaaa'/>")),
        (false, format!("{DECL}<root attr='aaa&#26;aaaaa'/>")),
        (false, format!("{DECL}<root attr='aaaaaa&#26;'/>")),
        (
            false,
            format!("{DECL}<roo&#x1A;t attr='aa'><![CDATA[abcdefghi]]></roo&#x1A;t>"),
        ),
        (
            false,
            format!("{DECL}<root attr='a&#0;&#x4;&#x1c;a'><![CDATA[abcdefghi]]></root>"),
        ),
    ];
    for (ok, text) in rows {
        // (The test reads a QString: UTF-16.)
        let mut reader = Reader::from_utf16(&utf16(&text));
        read_all(&mut reader);
        assert_eq!(!reader.has_error(), ok, "{text:?}");
    }
}

#[test]
fn entities_and_white_space() {
    // entitiesAndWhitespace_1: with a DTD an unknown entity is a reference to report.
    let mut reader = Reader::from_utf16(&utf16(
        "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.1//EN\" \"http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd\"><test>&extEnt;</test>",
    ));
    let tokens = read_all(&mut reader);
    let count = |t: TokenType| tokens.iter().filter(|&&x| x == t).count();
    assert_eq!(count(TokenType::EntityReference), 1);
    assert_eq!(count(TokenType::Characters), 0);
    assert!(!reader.has_error());
    // entitiesAndWhitespace_2: without one it is an error.
    let mut reader = Reader::from_utf16(&utf16("<test>&extEnt;</test>"));
    let tokens = read_all(&mut reader);
    let count = |t: TokenType| tokens.iter().filter(|&&x| x == t).count();
    assert_eq!(count(TokenType::EntityReference), 0);
    assert_eq!(count(TokenType::Characters), 0);
    assert!(reader.has_error());
}

fn written(f: impl FnOnce(&mut Writer)) -> String {
    let mut w = Writer::new();
    f(&mut w);
    String::from_utf8(w.into_bytes()).expect("UTF-8")
}

#[test]
fn write_characters_and_attributes() {
    // writeCharacters_data / writeAttribute_data (the valid rows; Qt flags the invalid ones as an
    // error, which the writer here does not keep — it leaves the characters out).
    let rows = [
        ("", "", ""),
        ("Hello, world", "Hello, world", "Hello, world"),
        ("Bokmål", "Bokmål", "Bokmål"),
        ("Ελληνικά", "Ελληνικά", "Ελληνικά"),
        ("\u{10000}", "\u{10000}", "\u{10000}"),
        ("<", "&lt;", "&lt;"),
        (">", "&gt;", "&gt;"),
        ("&", "&amp;", "&amp;"),
        ("\"", "&quot;", "&quot;"),
        ("\t", "\t", "&#9;"),
        ("\n", "\n", "&#10;"),
        ("\r", "\r", "&#13;"),
        (
            "Zażółć gęślą jaźń",
            "Zażółć gęślą jaźń",
            "Zażółć gęślą jaźń",
        ),
    ];
    for (input, characters, attribute) in rows {
        let text = written(|w| {
            w.write_start_element(&utf16("a"));
            w.write_characters(&utf16(input));
            w.write_end_element();
        });
        assert_eq!(text, format!("<a>{characters}</a>"), "{input:?}");
        let text = written(|w| {
            w.write_start_element(&utf16("a"));
            w.write_attribute(&utf16("b"), &utf16(input));
            w.write_end_element();
        });
        assert_eq!(text, format!("<a b=\"{attribute}\"/>"), "{input:?}");
    }
    for invalid in ["\0", "\u{b}", "\u{c}", "\u{1f}", "\u{fffe}", "\u{ffff}"] {
        let text = written(|w| {
            w.write_start_element(&utf16("a"));
            w.write_characters(&utf16(invalid));
            w.write_end_element();
        });
        assert_eq!(text, "<a></a>", "{invalid:?}");
    }
}

#[test]
fn start_document() {
    // writeWithUtf8Codec, garbageInXMLPrologDefaultCodec (an empty element written as a start and
    // an end).
    let text = written(|w| {
        w.write_start_document(&utf16("1.0"));
        w.write_start_element(&utf16("Foo"));
        w.write_end_element();
        w.write_end_document();
    });
    assert_eq!(text, "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Foo/>\n");
}

#[test]
fn tokens_names_and_offsets() {
    let svg = "<?xml version='1.0'?><svg xmlns='http://www.w3.org/2000/svg' xmlns:x='urn:x' x:a='1'><x:g>żółw<![CDATA[<]]></x:g><?pi dane?><!--c--></svg>";
    let mut r = Reader::from_bytes(svg.as_bytes());
    use TokenType::*;
    assert_eq!(r.read_next(), StartDocument);
    assert_eq!(r.document_version(), Some(&utf16("1.0")[..]));
    assert_eq!(r.read_next(), StartElement);
    assert_eq!(r.name(), utf16("svg"));
    assert_eq!(r.namespace_uri(), utf16("http://www.w3.org/2000/svg"));
    assert_eq!(r.attributes().len(), 1);
    assert_eq!(r.attributes()[0].qualified_name, utf16("x:a"));
    assert_eq!(r.attributes()[0].value, utf16("1"));
    assert_eq!(r.read_next(), StartElement);
    assert_eq!(r.name(), utf16("g"));
    assert_eq!(r.prefix(), utf16("x"));
    assert_eq!(r.qualified_name(), utf16("x:g"));
    assert_eq!(r.read_next(), Characters);
    assert_eq!(r.text(), utf16("żółw"));
    assert!(!r.is_cdata());
    assert_eq!(r.read_next(), Characters);
    assert!(r.is_cdata());
    assert_eq!(r.text(), utf16("<"));
    assert_eq!(r.read_next(), EndElement);
    assert_eq!(r.read_next(), ProcessingInstruction);
    assert_eq!(r.pi_target(), utf16("pi"));
    assert_eq!(r.pi_data(), Some(&utf16("dane")[..]));
    assert_eq!(r.read_next(), Comment);
    assert_eq!(r.text(), utf16("c"));
    assert_eq!(r.read_next(), EndElement);
    assert_eq!(r.read_next(), EndDocument);
    assert!(r.at_end());
    assert!(!r.has_error());
    assert_eq!(r.character_offset(), svg.encode_utf16().count());
    // Without namespace processing no namespace is resolved, and `xmlns` is an attribute.
    let mut r = Reader::from_bytes(b"<a:b xmlns:a='u'/>");
    r.set_namespace_processing(false);
    assert_eq!(r.read_next(), StartDocument);
    assert_eq!(r.read_next(), StartElement);
    assert_eq!(r.qualified_name(), utf16("a:b"));
    assert_eq!(r.namespace_uri(), utf16(""));
    assert_eq!(r.attributes().len(), 1);
    assert_eq!(r.attributes()[0].qualified_name, utf16("xmlns:a"));
    // A prefix nobody declared is an error with it.
    let mut r = Reader::from_bytes(b"<a:b/>");
    read_all(&mut r);
    assert_eq!(r.error(), ErrorKind::NotWellFormed);
    // Garbage.
    for bad in [
        &b"<"[..],
        b"<a></b>",
        b"<a/><b/>",
        b"\xff\xfe<",
        b"<a x='1' x='2'/>",
    ] {
        let mut r = Reader::from_bytes(bad);
        read_all(&mut r);
        assert!(r.has_error(), "{bad:?}");
    }
}
