//! The XML the drawing module reads and writes (`xml.rs`): the first start tag of a text as
//! `svgwrite.cpp` finds it, and `palette::dark_svg`. Every expectation is what the C++ (Qt's
//! QXmlStreamReader and QXmlStreamWriter) answered for the input (`tests/oracle/xml.cpp`).

use brulion_drawing::palette::dark_svg;
use brulion_drawing::xml::{StartTag, first_start_tag};

fn tag(text: &str) -> Option<StartTag> {
    first_start_tag(&text.encode_utf16().collect::<Vec<_>>())
}

fn found(name: &str, end: usize, attributes: &[(&str, &str)]) -> Option<StartTag> {
    Some(StartTag {
        name: name.into(),
        attributes: attributes
            .iter()
            .map(|&(n, v)| (n.to_owned(), v.to_owned()))
            .collect(),
        end,
    })
}

#[test]
fn first_start_tag_as_qt_reads_it() {
    let rows: Vec<(&str, Option<StartTag>)> = vec![
        ("<svg width=\"1\">", found("svg", 15, &[("width", "1")])),
        ("<svg width=\"1\"", None), // premature end
        ("<svg>", found("svg", 5, &[])),
        ("<svg", None),
        (
            "<?xml version=\"1.0\"?><svg a=\"&lt;&#x41;&amp;&#x0x42;\"/>",
            found("svg", 55, &[("a", "<A&B")]),
        ),
        // white space in a value normalised (CR LF as one)
        (
            "<svg a=\"x\ty\nz\r\nw\"/>",
            found("svg", 19, &[("a", "x y z w")]),
        ),
        ("<svg x:a=\"1\"/>", None), // undeclared prefix
        (
            "<!DOCTYPE svg [<!ENTITY w \"10\">]><svg width=\"&w;\">",
            found("svg", 50, &[("width", "10")]),
        ),
        ("<svg a=\"1\" a=\"2\">", None),
        ("<svg a=\"<\">", None),
        ("<svg>&undeclared;", found("svg", 5, &[])),
        // a BOM is no character of the text; a swapped one swaps the rest
        ("\u{feff}<svg>", found("svg", 5, &[])),
        ("\u{fffe}<svg>", None),
        // attribute defaults of the DTD, a value of a non-CDATA attribute normalised
        (
            "<!DOCTYPE svg [<!ATTLIST svg width CDATA \"5\" kind NMTOKEN \"  a  b \">]><svg kind=\" c  d \">",
            found("svg", 89, &[("kind", "c d"), ("width", "5")]),
        ),
        ("<?xml version=\"1.1\"?><svg>", None),
        ("<!-- c --><?pi?><svg/>", found("svg", 22, &[])),
        ("<svg\r\n a=\"1\">", found("svg", 13, &[("a", "1")])),
        // the same attribute in one namespace twice
        (
            "<svg xmlns:a=\"urn:x\" xmlns:b=\"urn:x\" a:x=\"1\" b:x=\"2\">",
            None,
        ),
        (
            "<?xml version=\"1.0\" encoding=\"no-such\"?><svg>",
            found("svg", 45, &[]),
        ),
        ("<svg a=\"&#0;\">", None),
        ("<!DOCTYPE svg [<!ENTITY e \"<x>\">]><svg a=\"&e;\">", None),
        ("text<svg>", None),
        ("<?xml version=\"1.0\"?>", None),
        ("<svg:svg xmlns:svg=\"urn:s\">", found("svg", 27, &[])),
    ];
    for (text, expected) in rows {
        assert_eq!(tag(text), expected, "{text:?}");
    }
}

fn dark(svg: &[u8]) -> Option<String> {
    dark_svg(svg).map(|b| String::from_utf8(b).expect("UTF-8"))
}

#[test]
fn dark_svg_as_qt_writes_it() {
    let rows: Vec<(&[u8], Option<&str>)> = vec![
        (
            b"<svg fill=\"#fff\" stroke=\" #000000 \" style=\"color:#000;stop-color : #123;x-color:#fff\"><style>.a{fill:#ffffff}#b{color:#abc}</style><g fill=\"red\"/></svg>",
            Some(
                "<svg fill=\"#121212\" stroke=\"#ededed\" style=\"color:#ededed;stop-color : #c5d4e3;x-color:#fff\"><style>.a{fill:#121212}#b{color:#41505e}</style><g fill=\"red\"/></svg>\n",
            ),
        ),
        (
            b"<?xml version=\"1.0\"?>\n<svg/>",
            Some("<?xml version=\"1.0\" encoding=\"UTF-8\"?><svg/>\n"),
        ),
        (
            b"<svg><![CDATA[a]]]]><![CDATA[>b]]></svg>",
            Some("<svg><![CDATA[a]]]]><![CDATA[>b]]></svg>\n"),
        ),
        (
            b"<svg a=\"x\ty&#9;z&#10;w&#13;\" b='\"'>a\tb&#13;c&gt;d\"e'</svg>",
            Some("<svg a=\"x y&#9;z&#10;w&#13;\" b=\"&quot;\">a\tb\rc&gt;d&quot;e'</svg>\n"),
        ),
        (
            b"<!DOCTYPE svg SYSTEM \"s.dtd\">\n<svg>&ent;</svg>",
            Some("<!DOCTYPE svg SYSTEM \"s.dtd\"><svg>&ent;</svg>\n"),
        ),
        (b"<svg/>trailing", None),
        (
            b"<svg><?pi?><?pi ?><?pi  data ?><!--k--></svg>",
            Some("<svg><?pi?><?pi ?><?pi data ?><!--k--></svg>\n"),
        ),
        (b"<svg>", None),
        (b"<a>", None), // (less than four bytes: no encoding)
        (b"", None),
        (
            b"<svg xlink:href=\"#a\" xmlns:q=\"u\"/>",
            Some("<svg xlink:href=\"#a\" xmlns:q=\"u\"/>\n"),
        ),
        (
            b"<svg><x:style>a{fill:#fff}</x:style><style><![CDATA[b{stroke:#000}]]></style></svg>",
            Some(
                "<svg><x:style>a{fill:#121212}</x:style><style><![CDATA[b{stroke:#ededed}]]></style></svg>\n",
            ),
        ),
        (
            b"<!DOCTYPE svg [<!ENTITY c \"#ff0000\">]><svg fill=\"&c;\">&c;</svg>",
            Some("<!DOCTYPE svg [<!ENTITY c \"#ff0000\">]><svg fill=\"#ff9090\">#ff0000</svg>\n"),
        ),
        (
            b"<!DOCTYPE svg [<!ATTLIST rect fill CDATA \"#00f\">]><svg><rect/></svg>",
            Some("<!DOCTYPE svg [<!ATTLIST rect fill CDATA \"#00f\">]><svg><rect fill=\"#cdcdff\"/></svg>\n"),
        ),
        (
            b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><svg>\xb3\xf3d\xbc</svg>",
            Some("<?xml version=\"1.0\" encoding=\"UTF-8\"?><svg>³ód¼</svg>\n"),
        ),
        (b"<svg>\xc5</svg>", None),
        (b"<svg/>\xc5", Some("<svg/>\n")), // an unfinished sequence at the end: no error
        (b"\xef\xbb\xbf<svg/>", Some("<svg/>\n")),
        (
            b"\xff\xfe<\x00s\x00v\x00g\x00 \x00f\x00i\x00l\x00l\x00=\x00\"\x00#\x00f\x00f\x00f\x00\"\x00/\x00>\x00",
            Some("<svg fill=\"#121212\"/>\n"),
        ),
        (
            b"<?xml version=\"1.0\" encoding=\"windows-1252\"?><svg/>",
            Some("<?xml version=\"1.0\" encoding=\"UTF-8\"?><svg/>\n"),
        ),
        (b"<svg><style></style></svg>", Some("<svg><style/></svg>\n")),
    ];
    for (svg, expected) in rows {
        assert_eq!(
            dark(svg).as_deref(),
            expected,
            "{:?}",
            String::from_utf8_lossy(svg)
        );
    }
}

/// Seeded random texts out of XML's pieces (and random bytes): the reader and the writer end
/// on every one of them, without a panic (debug arithmetic checked).
#[test]
fn any_input_ends() {
    use rand::{Rng, SeedableRng};
    const PIECES: [&str; 48] = [
        "<",
        ">",
        "&",
        ";",
        "\"",
        "'",
        "=",
        "/",
        "?",
        "!",
        "-",
        ":",
        " ",
        "\n",
        "\r",
        "]",
        "[",
        "#",
        "%",
        "x",
        "svg",
        "\0",
        "\u{fffe}",
        "ą",
        "😀",
        "&amp;",
        "&#x41;",
        "&#65;",
        "&e;",
        "%p;",
        "<!--",
        "-->",
        "<![CDATA[",
        "]]>",
        "<?",
        "?>",
        "xmlns:a=\"u\"",
        "a:b",
        "<a>",
        "</a>",
        "<!DOCTYPE svg [",
        "<!ENTITY e \"<a>&e;\">",
        "<!ENTITY % p \"x\">",
        "<!ATTLIST svg a CDATA \"1\">",
        "(a|b)",
        "#FIXED",
        "<?xml version=\"1.0\" encoding=\"latin1\"?>",
        "\u{feff}",
    ];
    let mut rng = rand::rngs::StdRng::seed_from_u64(20261204);
    for _ in 0..20000 {
        let n = rng.random_range(1..30);
        let text: String = (0..n)
            .map(|_| PIECES[rng.random_range(0..PIECES.len())])
            .collect();
        let units: Vec<u16> = text.encode_utf16().collect();
        let _ = first_start_tag(&units);
        let _ = dark_svg(text.as_bytes());
        let bytes: Vec<u8> = (0..rng.random_range(0..40)).map(|_| rng.random()).collect();
        let _ = dark_svg(&bytes);
        let units: Vec<u16> = (0..rng.random_range(0..20))
            .map(|_| rng.random_range(0..0x80u16).max(0x20))
            .collect();
        let _ = first_start_tag(&units);
    }
}
