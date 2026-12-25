//! The writer's escaping and the reader's limits against hostile input: what
//! `brulion-drawing::dark_svg` relies on when it rewrites an untrusted SVG through
//! [`Reader`] → [`Writer`].

use brulion_qxml::{ErrorKind, Reader, TokenType, Writer};

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// Every token of the reader, up to and including the last (`Invalid` on an error).
fn read_all(reader: &mut Reader) -> Vec<TokenType> {
    let mut tokens = Vec::new();
    while !reader.at_end() {
        tokens.push(reader.read_next());
    }
    tokens
}

fn written(f: impl FnOnce(&mut Writer)) -> String {
    let mut w = Writer::new();
    f(&mut w);
    String::from_utf8(w.into_bytes()).expect("the writer writes UTF-8")
}

/// What a document reads as: its tokens with their names and texts, and its error.
#[derive(Debug, Default, PartialEq)]
struct Read {
    start_elements: Vec<String>,
    characters: String,
    comments: Vec<String>,
    pis: Vec<(String, Option<String>)>,
    error: Option<ErrorKind>,
}

fn read(xml: &[u8]) -> Read {
    let mut r = Reader::from_bytes(xml);
    let mut out = Read::default();
    while !r.at_end() {
        match r.read_next() {
            TokenType::StartElement => out.start_elements.push(text(r.qualified_name())),
            TokenType::Characters => out.characters.push_str(&text(r.text())),
            TokenType::Comment => out.comments.push(text(r.text())),
            TokenType::ProcessingInstruction => {
                out.pis.push((text(r.pi_target()), r.pi_data().map(text)))
            }
            _ => {}
        }
    }
    if r.has_error() {
        out.error = Some(r.error());
    }
    out
}

// --- the writer ------------------------------------------------------------------------------

#[test]
fn escapes_specials_in_text_and_attributes() {
    let xml = written(|w| {
        w.write_start_element(&utf16("a"));
        w.write_attribute(&utf16("v"), &utf16("<x y=\"1\" z='2'>&amp;\t\n\r"));
        w.write_characters(&utf16("</a><b>&lt;\"'"));
        w.write_end_element();
    });
    assert_eq!(
        xml,
        "<a v=\"&lt;x y=&quot;1&quot; z='2'&gt;&amp;amp;&#9;&#10;&#13;\">&lt;/a&gt;&lt;b&gt;&amp;lt;&quot;'</a>"
    );
    let mut r = Reader::from_bytes(xml.as_bytes());
    assert_eq!(r.read_next(), TokenType::StartDocument);
    assert_eq!(r.read_next(), TokenType::StartElement);
    assert_eq!(r.attributes().len(), 1);
    assert_eq!(
        text(&r.attributes()[0].value),
        "<x y=\"1\" z='2'>&amp;\t\n\r"
    );
    let back = read(xml.as_bytes());
    assert_eq!(back.start_elements, ["a"]);
    assert_eq!(back.characters, "</a><b>&lt;\"'");
    assert_eq!(back.error, None);
}

#[test]
fn leaves_out_characters_xml_forbids() {
    // Every C0 control but \t \n \r, U+FFFE, U+FFFF and lone surrogates are left out of text and
    // attributes; a surrogate pair and the characters around the gaps stay.
    let mut input: Vec<u16> = (0u16..0x20).collect();
    input.extend([
        0xfffe, 0xffff, 0xd800, 0x41, 0xdc00, 0x42, 0xd83d, 0xde00, 0xdbff,
    ]);
    input.extend(utf16("ąćęłńóśźżĄĆĘŁŃÓŚŹŻ"));
    let xml = written(|w| {
        w.write_start_element(&utf16("a"));
        w.write_attribute(&utf16("v"), &input);
        w.write_characters(&input);
        w.write_end_element();
    });
    assert_eq!(
        xml,
        "<a v=\"&#9;&#10;&#13;AB😀ąćęłńóśźżĄĆĘŁŃÓŚŹŻ\">\t\n\rAB😀ąćęłńóśźżĄĆĘŁŃÓŚŹŻ</a>"
    );
    let back = read(xml.as_bytes());
    assert_eq!(back.error, None);
    // (A carriage return in text reads back as a line feed: XML's end-of-line handling.)
    assert_eq!(back.characters, "\t\n\nAB😀ąćęłńóśźżĄĆĘŁŃÓŚŹŻ");
}

#[test]
fn utf8_of_lone_surrogates_in_names_and_raw_text() {
    // `write()` (names, CDATA, comments) encodes as Qt's UTF-8 encoder does: a lone surrogate as
    // U+FFFD, a high surrogate at the very end left out.
    let xml = written(|w| {
        w.write_start_element(&utf16("a"));
        w.write_cdata(&[0x78, 0xd800, 0x79, 0xd83d, 0xde00, 0xd800]);
        w.write_comment(&[0xdc00, 0x2d, 0xd83d, 0xde00, 0xdbff]);
        w.write_end_element();
    });
    assert_eq!(xml, "<a><![CDATA[x\u{fffd}y😀]]><!--\u{fffd}-😀--></a>");
    let back = read(xml.as_bytes());
    assert_eq!(back.error, None);
    assert_eq!(back.characters, "x\u{fffd}y😀");
    assert_eq!(back.comments, ["\u{fffd}-😀"]);
    // A dash before a high surrogate at the very end: the surrogate goes, and the dash is then the
    // comment's last.
    let xml = written(|w| w.write_comment(&[0x61, 0x2d, 0xd800]));
    assert_eq!(xml, "<!--a- -->");
    assert_eq!(read(format!("<a>{xml}</a>").as_bytes()).comments, ["a- "]);
    // Names are written as given: a lone surrogate in one is U+FFFD, which is no name character —
    // a caller passes names a reader read.
    let xml = written(|w| {
        w.write_start_element(&[0x61, 0xdc00, 0x62]);
        w.write_end_element();
    });
    assert_eq!(xml, "<a\u{fffd}b/>");
}

#[test]
fn cdata_with_its_end_is_split() {
    // Qt's way: `]]>` inside the text closes one section after `]]` and opens the next with `>`.
    let xml = written(|w| {
        w.write_start_element(&utf16("a"));
        w.write_cdata(&utf16("a]]>b"));
        w.write_end_element();
    });
    assert_eq!(xml, "<a><![CDATA[a]]]]><![CDATA[>b]]></a>");
    for xml in [xml.as_str(), "<a><![CDATA[a]]]]><![CDATA[>b]]></a>"] {
        let back = read(xml.as_bytes());
        assert_eq!(back.error, None, "{xml}");
        assert_eq!(back.characters, "a]]>b", "{xml}");
    }
    for (input, expected) in [
        ("", "<![CDATA[]]>"),
        ("]]>", "<![CDATA[]]]]><![CDATA[>]]>"),
        ("]]>]]>", "<![CDATA[]]]]><![CDATA[>]]]]><![CDATA[>]]>"),
        ("]]]>>", "<![CDATA[]]]]]><![CDATA[>>]]>"),
        ("]]", "<![CDATA[]]]]>"),
        ("<a/>&amp;", "<![CDATA[<a/>&amp;]]>"),
    ] {
        let xml = written(|w| {
            w.write_start_element(&utf16("r"));
            w.write_cdata(&utf16(input));
            w.write_end_element();
        });
        assert_eq!(xml, format!("<r>{expected}</r>"), "{input:?}");
        let back = read(xml.as_bytes());
        assert_eq!(back.error, None, "{input:?}");
        assert_eq!(back.characters, input, "{input:?}");
        assert_eq!(back.start_elements, ["r"], "{input:?}");
    }
}

#[test]
fn cdata_leaves_out_characters_xml_forbids() {
    // A control character in CDATA is not well-formed XML; left out first, so that leaving it out
    // cannot join `]]` and `>` into the section's end.
    let xml = written(|w| {
        w.write_start_element(&utf16("a"));
        w.write_cdata(&utf16("x\u{0}\u{1b}]]\u{8}>y\u{ffff}\u{fffe}\t\n"));
        w.write_end_element();
    });
    assert_eq!(xml, "<a><![CDATA[x]]]]><![CDATA[>y\t\n]]></a>");
    let back = read(xml.as_bytes());
    assert_eq!(back.error, None);
    assert_eq!(back.characters, "x]]>y\t\n");
    assert_eq!(back.start_elements, ["a"]);
}

#[test]
fn comment_cannot_end_early_or_inject_markup() {
    // XML forbids `--` in a comment and a comment ending in `-` (`--->`): Qt only asserts it in a
    // debug build and writes the text raw in a release one, which here let a comment end early and
    // the rest of its text become markup. A space now parts every two dashes and follows a last
    // one.
    let rows = [
        ("plain żółć 😀", "plain żółć 😀"),
        ("", ""),
        ("-->", "- ->"),
        ("--", "- - "),
        ("-", "- "),
        ("---", "- - - "),
        ("a--b", "a- -b"),
        ("x--><evil/><!--y", "x- -><evil/><!- -y"),
        ("ends with dash-", "ends with dash- "),
        ("\u{0}-\u{1}-\u{fffe}>", "- ->"),
    ];
    for (input, expected) in rows {
        let xml = written(|w| {
            w.write_start_element(&utf16("a"));
            w.write_comment(&utf16(input));
            w.write_end_element();
        });
        assert_eq!(xml, format!("<a><!--{expected}--></a>"), "{input:?}");
        let back = read(xml.as_bytes());
        assert_eq!(back.error, None, "{input:?}");
        assert_eq!(back.start_elements, ["a"], "{input:?}");
        assert_eq!(back.comments, [expected], "{input:?}");
    }
}

#[test]
fn comment_read_back_is_written_unchanged() {
    // What dark_svg does: a comment read is written again. A reader never returns `--` or a last
    // `-`, so such a comment comes out byte for byte.
    let src = "<a><!-- a - b -\u{9}c ąę 😀 <b/> ]]> ?> --></a>";
    let mut r = Reader::from_bytes(src.as_bytes());
    let mut w = Writer::new();
    while !r.at_end() {
        match r.read_next() {
            TokenType::StartElement => w.write_start_element(r.qualified_name()),
            TokenType::EndElement => w.write_end_element(),
            TokenType::Comment => w.write_comment(r.text()),
            _ => {}
        }
    }
    assert!(!r.has_error());
    assert_eq!(String::from_utf8(w.into_bytes()).unwrap(), src);
    // And the reader refuses what the writer now avoids.
    for bad in ["<a><!-- a -- b --></a>", "<a><!-- a ---></a>"] {
        assert_eq!(
            read(bad.as_bytes()).error,
            Some(ErrorKind::NotWellFormed),
            "{bad}"
        );
    }
}

#[test]
fn processing_instruction_cannot_end_early() {
    // `?>` in a processing instruction's data ends it (Qt asserts it away in a debug build only).
    let rows = [
        (Some("href=\"a.css\" ąę"), Some("href=\"a.css\" ąę")),
        (Some("?>"), Some("? >")),
        (Some("a?><evil/><?b"), Some("a? ><evil/><?b")),
        (Some("??>>"), Some("?? >>")),
        (Some("x\u{0}?\u{1}>"), Some("x? >")),
        (None, None),
    ];
    for (data, expected) in rows {
        let data16 = data.map(utf16);
        let xml = written(|w| {
            w.write_start_element(&utf16("a"));
            w.write_processing_instruction(&utf16("pi"), data16.as_deref());
            w.write_end_element();
        });
        let back = read(xml.as_bytes());
        assert_eq!(back.error, None, "{data:?} → {xml}");
        assert_eq!(back.start_elements, ["a"], "{data:?}");
        assert_eq!(
            back.pis,
            [("pi".to_string(), expected.map(String::from))],
            "{data:?}"
        );
    }
}

#[test]
fn writer_edge_cases() {
    // Nothing written: nothing, not even the newline of an end.
    assert_eq!(written(|w| w.write_end_document()), "");
    // An end with no start is ignored.
    assert_eq!(
        written(|w| {
            w.write_end_element();
            w.write_start_element(&utf16("a"));
            w.write_end_element();
            w.write_end_element();
        }),
        "<a/>"
    );
    // The end of a document closes what is open.
    assert_eq!(
        written(|w| {
            w.write_start_element(&utf16("a"));
            w.write_start_element(&utf16("b"));
            w.write_characters(&utf16("ż"));
            w.write_end_document();
        }),
        "<a><b>ż</b></a>\n"
    );
    // Entity references and a DTD are written as given (callers pass what a reader read).
    assert_eq!(
        written(|w| {
            w.write_dtd(&utf16("<!DOCTYPE a>"));
            w.write_start_element(&utf16("a"));
            w.write_entity_reference(&utf16("ent"));
            w.write_end_element();
        }),
        "<!DOCTYPE a><a>&ent;</a>"
    );
    // Auto-formatting with tabs.
    let mut w = Writer::new();
    w.set_auto_formatting(true);
    w.set_auto_formatting_indent(-1);
    w.write_start_element(&utf16("a"));
    w.write_start_element(&utf16("b"));
    w.write_end_element();
    w.write_comment(&utf16("c"));
    w.write_end_element();
    assert_eq!(
        String::from_utf8(w.into_bytes()).unwrap(),
        "\n<a>\n\t<b/><!--c-->\n</a>"
    );
}

// --- the reader ------------------------------------------------------------------------------

fn billion_laughs(levels: usize) -> String {
    let mut dtd = String::from("<!DOCTYPE lolz [\n<!ENTITY lol0 \"lol\">\n");
    for i in 1..levels {
        let refs = format!("&lol{};", i - 1).repeat(10);
        dtd.push_str(&format!("<!ENTITY lol{i} \"{refs}\">\n"));
    }
    format!("{dtd}]>\n<lolz>&lol{};</lolz>", levels - 1)
}

#[test]
fn billion_laughs_stops_at_the_expansion_limit() {
    // 10 levels of 10 references: 3·10⁹ characters if expanded; the default limit (4096) stops it
    // with a well-formedness error after a few kilobytes of text.
    let xml = billion_laughs(10);
    let mut r = Reader::from_bytes(xml.as_bytes());
    let mut chars = 0usize;
    let mut tokens = 0usize;
    while !r.at_end() {
        tokens += 1;
        assert!(tokens < 100_000, "the reader does not stop");
        if r.read_next() == TokenType::Characters {
            chars += r.text().len();
        }
    }
    assert_eq!(r.error(), ErrorKind::NotWellFormed);
    assert!(chars <= 4096 + 64, "{chars} characters expanded");
}

#[test]
fn expansion_limit_is_the_reader_s_setting() {
    // 3 levels: 3·10² = 300 characters. Under a limit of 100 that is an error; under the default
    // it reads.
    let xml = billion_laughs(3);
    let mut r = Reader::from_bytes(xml.as_bytes());
    r.set_entity_expansion_limit(100);
    read_all(&mut r);
    assert_eq!(r.error(), ErrorKind::NotWellFormed);
    let back = read(xml.as_bytes());
    assert_eq!(back.error, None);
    assert_eq!(back.characters, "lol".repeat(100));
}

#[test]
fn quadratic_blowup_is_limited_per_reference() {
    // Qt's limit is for one expansion (the count starts again after each top-level reference), so
    // one large entity referenced many times reads — its text no longer than the limit per
    // reference — while the same entity over the limit is an error at its first reference.
    let refs = "&big;".repeat(1000);
    let ok = format!(
        "<!DOCTYPE a [<!ENTITY big \"{}\">]><a>{refs}</a>",
        "x".repeat(4096)
    );
    let back = read(ok.as_bytes());
    assert_eq!(back.error, None);
    assert_eq!(back.characters.len(), 1000 * 4096);
    let over = format!(
        "<!DOCTYPE a [<!ENTITY big \"{}\">]><a>{refs}</a>",
        "x".repeat(4097)
    );
    let back = read(over.as_bytes());
    assert_eq!(back.error, Some(ErrorKind::NotWellFormed));
    assert_eq!(back.characters, "");
}

#[test]
fn entities_are_limited_in_all_too() {
    // 300 KB that would be 400 million characters, in the text and in attributes. (Qt reads them.)
    let entity = format!("<!DOCTYPE a [<!ENTITY a \"{}\">]>", "x".repeat(4000));
    for body in [
        format!("<a>{}</a>", "&a;".repeat(100_000)),
        format!("<a>{}</a>", "<b c=\"&a;\"/>".repeat(100_000)),
    ] {
        let mut r = Reader::from_bytes(format!("{entity}{body}").as_bytes());
        let mut expanded = 0;
        while !r.at_end() {
            match r.read_next() {
                TokenType::Characters => expanded += r.text().len(),
                TokenType::StartElement => {
                    expanded += r.attributes().iter().map(|a| a.value.len()).sum::<usize>();
                }
                _ => {}
            }
        }
        assert_eq!(r.error(), ErrorKind::NotWellFormed);
        assert!(expanded <= 16_000_000, "{expanded}");
    }
    // The entities of XML itself are no such, however many.
    let back = read(format!("<a>{}</a>", "&amp;&#10;".repeat(200_000)).as_bytes());
    assert_eq!(back.error, None);
    assert_eq!(back.characters.len(), 400_000);
}

#[test]
fn recursive_entities_are_errors() {
    for xml in [
        "<!DOCTYPE a [<!ENTITY e \"&e;\">]><a>&e;</a>",
        "<!DOCTYPE a [<!ENTITY e \"&f;\"><!ENTITY f \"&e;\">]><a>&e;</a>",
        "<!DOCTYPE a [<!ENTITY e \"&e;\">]><a b=\"&e;\"/>",
    ] {
        let back = read(xml.as_bytes());
        assert_eq!(back.error, Some(ErrorKind::NotWellFormed), "{xml}");
    }
}

#[test]
fn external_entities_are_never_fetched() {
    // The reader has no I/O: a SYSTEM or PUBLIC entity is reported as a reference to resolve, or
    // refused, never read from the file or the network it names.
    for xml in [
        "<!DOCTYPE a [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]><a>&xxe;</a>",
        "<!DOCTYPE a [<!ENTITY xxe SYSTEM \"http://127.0.0.1:1/x\">]><a>&xxe;</a>",
        "<!DOCTYPE a [<!ENTITY xxe PUBLIC \"-//X//Y\" \"file:///etc/hostname\">]><a>&xxe;</a>",
        "<!DOCTYPE a [<!ENTITY % p SYSTEM \"file:///etc/passwd\"> %p;]><a/>",
        "<!DOCTYPE a SYSTEM \"file:///etc/passwd\"><a>&ext;</a>",
        "<!DOCTYPE a [<!ENTITY xxe SYSTEM \"file:///etc/passwd\">]><a b=\"&xxe;\"/>",
    ] {
        let mut r = Reader::from_bytes(xml.as_bytes());
        let mut seen = String::new();
        let mut references = Vec::new();
        while !r.at_end() {
            match r.read_next() {
                TokenType::Characters => seen.push_str(&text(r.text())),
                TokenType::EntityReference => references.push(text(r.name())),
                TokenType::StartElement => {
                    for a in r.attributes() {
                        seen.push_str(&text(&a.value));
                    }
                }
                _ => {}
            }
        }
        assert!(!seen.contains("root"), "{xml}: {seen:?}");
        assert!(seen.trim().is_empty(), "{xml}: {seen:?}");
        assert!(
            r.has_error() || references.iter().all(|n| n == "xxe" || n == "ext"),
            "{xml}: {references:?}"
        );
    }
}

#[test]
fn deep_nesting_does_not_overflow_the_stack() {
    // The parser is table-driven: 100 000 nested elements are read on a heap stack.
    const DEPTH: usize = 100_000;
    let mut xml = String::with_capacity(DEPTH * 8);
    xml.push_str(&"<a>".repeat(DEPTH));
    xml.push('ż');
    xml.push_str(&"</a>".repeat(DEPTH));
    // A small thread stack, so that recursion per level would show.
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut r = Reader::from_bytes(xml.as_bytes());
            let (mut starts, mut ends, mut depth, mut max) = (0usize, 0usize, 0usize, 0usize);
            while !r.at_end() {
                match r.read_next() {
                    TokenType::StartElement => {
                        starts += 1;
                        depth += 1;
                        max = max.max(depth);
                    }
                    TokenType::EndElement => {
                        ends += 1;
                        depth -= 1;
                    }
                    _ => {}
                }
            }
            (starts, ends, max, r.has_error())
        })
        .unwrap();
    assert_eq!(handle.join().unwrap(), (DEPTH, DEPTH, DEPTH, false));

    // Unclosed, and the writer writing as deep.
    let handle = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let xml = "<a>".repeat(DEPTH);
            let mut r = Reader::from_bytes(xml.as_bytes());
            read_all(&mut r);
            let reader_error = r.error();
            let mut w = Writer::new();
            for _ in 0..DEPTH {
                w.write_start_element(&utf16("b"));
            }
            w.write_end_document();
            let written = w.into_bytes();
            let mut r = Reader::from_bytes(&written);
            read_all(&mut r);
            (reader_error, r.has_error(), written.len())
        })
        .unwrap();
    let (unclosed, error, len) = handle.join().unwrap();
    assert_eq!(unclosed, ErrorKind::PrematureEnd);
    assert!(!error);
    // `<b>` and `</b>` for all but the innermost `<b/>`, then "\n".
    assert_eq!(len, 7 * (DEPTH - 1) + 4 + 1);
}

#[test]
fn malformed_documents_are_errors_not_panics() {
    let rows: &[&[u8]] = &[
        b"<a>",
        b"<a><b></a></b>",
        b"<a b=\"1></a>",
        b"<a b=1/>",
        b"<a b=\"<\"/>",
        b"<a>&;</a>",
        b"<a>&#xD800;</a>",
        b"<a>&#0;</a>",
        b"<a>&#x110000;</a>",
        b"<a>&#99999999999999999999;</a>",
        b"<a>\x01</a>",
        b"<a>\xef\xbf\xbe</a>", // U+FFFE
        b"<a>\xed\xa0\x80</a>", // a UTF-8 surrogate
        b"<a>\xc3</a>",         // a cut sequence
        b"<a><![CDATA[x</a>",
        b"<a><!-- x </a>",
        b"<a><?pi x </a>",
        b"<?xml version='1.0'?><?xml version='1.0'?><a/>",
        b"<a/><?xml version='1.0'?>",
        b"<!DOCTYPE a [<!ENTITY e \"<b>\">]><a>&e;</a>",
        b"<!DOCTYPE a [<!ENTITY",
        b"<!DOCTYPE a [<!ELEMENT a (#PCDATA)> <!ATTLIST a b CDATA",
        b"<a xmlns:p=''><p:b/></a>",
        b"<a:b:c/>",
        b"<1a/>",
        b"</a>",
        b"text",
        b"<a></a>trailing",
    ];
    for &xml in rows {
        let back = read(xml);
        assert!(back.error.is_some(), "{:?}", String::from_utf8_lossy(xml));
    }
}

#[test]
fn oversized_attributes_and_text() {
    // 4 MB attribute values and text are read whole, in time.
    let big = "ąę😀<&>".repeat(200_000);
    let xml = written(|w| {
        w.write_start_element(&utf16("a"));
        w.write_attribute(&utf16("v"), &utf16(&big));
        w.write_attribute(&utf16("w"), &utf16(&big));
        w.write_characters(&utf16(&big));
        w.write_end_element();
    });
    let mut r = Reader::from_bytes(xml.as_bytes());
    assert_eq!(r.read_next(), TokenType::StartDocument);
    assert_eq!(r.read_next(), TokenType::StartElement);
    assert_eq!(r.attributes().len(), 2);
    assert_eq!(text(&r.attributes()[0].value), big);
    assert_eq!(text(&r.attributes()[1].value), big);
    let mut chars = String::new();
    while !r.at_end() {
        if r.read_next() == TokenType::Characters {
            chars.push_str(&text(r.text()));
        }
    }
    assert!(!r.has_error());
    assert_eq!(chars, big);
    // Many attributes, and a duplicate among them.
    let mut many = String::from("<a");
    for i in 0..10_000 {
        many.push_str(&format!(" a{i}=\"{i}\""));
    }
    let ok = format!("{many}/>");
    let mut r = Reader::from_bytes(ok.as_bytes());
    r.read_next();
    assert_eq!(r.read_next(), TokenType::StartElement);
    assert_eq!(r.attributes().len(), 10_000);
    let dup = format!("{many} a5000=\"x\"/>");
    assert_eq!(read(dup.as_bytes()).error, Some(ErrorKind::NotWellFormed));
    // A duplicate through namespaces: two prefixes for one URI.
    let ns_dup = b"<a xmlns:p='u' xmlns:q='u' p:x='1' q:x='2'/>";
    assert_eq!(read(ns_dup).error, Some(ErrorKind::NotWellFormed));
}

#[test]
fn polish_and_emoji_in_names_values_and_text() {
    let xml =
        "<żółw xmlns:ę='urn:ąę' ę:źdźbło='Łódź 😀'><ę:ŚĆ>ąćęłńóśźżĄĆĘŁŃÓŚŹŻ 🐢👩‍💻</ę:ŚĆ></żółw>";
    let mut r = Reader::from_utf16(&utf16(xml));
    assert_eq!(r.read_next(), TokenType::StartDocument);
    assert_eq!(r.read_next(), TokenType::StartElement);
    assert_eq!(text(r.name()), "żółw");
    assert_eq!(text(&r.attributes()[0].name), "źdźbło");
    assert_eq!(text(&r.attributes()[0].namespace_uri), "urn:ąę");
    assert_eq!(text(&r.attributes()[0].value), "Łódź 😀");
    assert_eq!(r.read_next(), TokenType::StartElement);
    assert_eq!(text(r.name()), "ŚĆ");
    assert_eq!(text(r.namespace_uri()), "urn:ąę");
    assert_eq!(r.read_next(), TokenType::Characters);
    assert_eq!(text(r.text()), "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ 🐢👩‍💻");
    read_all(&mut r);
    assert!(!r.has_error());
    // An emoji is no name character.
    assert!(read("<😀/>".as_bytes()).error.is_some());
    // The same document in UTF-16 bytes with a BOM, both byte orders, and UTF-8 with a BOM.
    let mut le = vec![0xff, 0xfe];
    le.extend(utf16(xml).iter().flat_map(|u| u.to_le_bytes()));
    let mut be = vec![0xfe, 0xff];
    be.extend(utf16(xml).iter().flat_map(|u| u.to_be_bytes()));
    let mut bom8 = vec![0xef, 0xbb, 0xbf];
    bom8.extend(xml.as_bytes());
    for bytes in [le, be, bom8] {
        let back = read(&bytes);
        assert_eq!(back.error, None);
        assert_eq!(back.start_elements, ["żółw", "ę:ŚĆ"]);
        assert_eq!(back.characters, "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ 🐢👩‍💻");
    }
}

#[test]
fn line_ends_are_normalized() {
    let xml = b"<a b='x\r\ny\rz\nw'>1\r\n2\r3\n4\r\r\n<![CDATA[5\r\n6\r]]><!--7\r\n8--></a>";
    let mut r = Reader::from_bytes(xml);
    r.read_next();
    assert_eq!(r.read_next(), TokenType::StartElement);
    // In an attribute every line end is a space.
    assert_eq!(text(&r.attributes()[0].value), "x y z w");
    let back = read(xml);
    assert_eq!(back.error, None);
    assert_eq!(back.characters, "1\n2\n3\n4\n\n5\n6\n");
    assert_eq!(back.comments, ["7\n8"]);
}

#[test]
fn empty_inputs() {
    assert_eq!(read(b"").error, Some(ErrorKind::PrematureEnd));
    assert_eq!(read(&[]).error, Some(ErrorKind::PrematureEnd));
    assert_eq!(read(b"   ").error, Some(ErrorKind::PrematureEnd));
    assert_eq!(read(b"\xef\xbb\xbf").error, Some(ErrorKind::PrematureEnd));
    let mut r = Reader::from_utf16(&[]);
    read_all(&mut r);
    assert_eq!(r.error(), ErrorKind::PrematureEnd);
    assert_eq!(read(b"<a/>").error, None);
    assert_eq!(read(b"<a></a>").characters, "");
}

#[test]
fn processing_instructions_and_namespaces() {
    let xml = b"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\
        <?xml-stylesheet href='a.css'?><r xmlns='urn:d' xmlns:p='urn:p'><?t?><p:c p:x='1' y='2'/></r>";
    let mut r = Reader::from_bytes(xml);
    assert_eq!(r.read_next(), TokenType::StartDocument);
    assert_eq!(r.document_encoding(), Some(&utf16("UTF-8")[..]));
    assert_eq!(r.read_next(), TokenType::ProcessingInstruction);
    assert_eq!(text(r.pi_target()), "xml-stylesheet");
    assert_eq!(r.pi_data().map(text), Some("href='a.css'".into()));
    assert_eq!(r.read_next(), TokenType::StartElement);
    assert_eq!(text(r.namespace_uri()), "urn:d");
    assert_eq!(r.read_next(), TokenType::ProcessingInstruction);
    assert_eq!(text(r.pi_target()), "t");
    assert_eq!(r.read_next(), TokenType::StartElement);
    assert_eq!(text(r.namespace_uri()), "urn:p");
    let attrs = r.attributes();
    assert_eq!(attrs.len(), 2);
    assert_eq!(text(&attrs[0].namespace_uri), "urn:p");
    // An unprefixed attribute is in no namespace, not the default one.
    assert_eq!(text(&attrs[1].namespace_uri), "");
    read_all(&mut r);
    assert!(!r.has_error());
    // A PI named xml (any case) past the start is an error; `xml` names nothing to redeclare.
    for bad in [
        &b"<a><?XmL x?></a>"[..],
        b"<a xmlns:xml='urn:other'/>",
        b"<a xmlns:xmlns='urn:x'/>",
    ] {
        assert!(
            read(bad).error.is_some(),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
}
