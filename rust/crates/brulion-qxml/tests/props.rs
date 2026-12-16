//! Properties of the writer read back by the reader: for any UTF-16 text (Polish letters, emoji,
//! lone surrogates, C0 controls, XML's special characters, `]]>`, `--`, `?>`, U+FFFE, U+FFFF)
//! the document written is well-formed and reads back as the text without what XML forbids.

use brulion_qxml::{Reader, TokenType, Writer};
use proptest::prelude::*;

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Pieces a text is made of, the hostile ones more often than chance would give them.
fn piece() -> impl Strategy<Value = Vec<u16>> {
    prop_oneof![
        3 => "[a-zA-Z0-9 ]{1,4}".prop_map(|s| utf16(&s)),
        3 => prop::sample::select(&["ą", "ć", "ę", "ł", "ń", "ó", "ś", "ź", "ż", "Ą", "Ć", "Ę", "Ł", "Ń", "Ó", "Ś", "Ź", "Ż"][..])
            .prop_map(utf16),
        2 => prop::sample::select(&["😀", "🐢", "👩‍💻", "\u{10ffff}", "\u{fffd}", "\u{feff}"][..]).prop_map(utf16),
        3 => prop::sample::select(&["<", ">", "&", "\"", "'", "]]>", "]]", "--", "-", "-->", "<!--", "?>", "?", "<![CDATA[", "&amp;", "&lt;", "</a>"][..])
            .prop_map(utf16),
        2 => prop::sample::select(&["\t", "\n", "\r", "\r\n", " "][..]).prop_map(utf16),
        2 => (0u16..0x20).prop_map(|c| vec![c]),
        1 => prop::sample::select(&[0xfffeu16, 0xffff, 0x7f, 0x85, 0x2028][..]).prop_map(|c| vec![c]),
        2 => (0xd800u16..0xe000).prop_map(|c| vec![c]),
        1 => any::<u16>().prop_map(|c| vec![c]),
    ]
}

fn text16() -> impl Strategy<Value = Vec<u16>> {
    prop::collection::vec(piece(), 0..24).prop_map(|p| p.concat())
}

fn forbidden(c: u32) -> bool {
    matches!(c, 0x00..=0x08 | 0x0b | 0x0c | 0x0e..=0x1f | 0xfffe | 0xffff)
}

/// The text as characters, a lone surrogate as `None`.
fn chars(s: &[u16]) -> Vec<Option<char>> {
    char::decode_utf16(s.iter().copied())
        .map(Result::ok)
        .collect()
}

/// XML's end-of-line handling: CR LF and a lone CR read as LF.
fn normalized(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// The text `write_characters` and `write_attribute` keep: what XML allows, no lone surrogates.
fn escaped_model(s: &[u16]) -> String {
    chars(s)
        .into_iter()
        .flatten()
        .filter(|&c| !forbidden(c as u32))
        .collect()
}

/// The text `write_cdata` keeps: what XML allows, a lone surrogate as U+FFFD but a high one at the
/// very end left out.
fn cdata_model(s: &[u16]) -> String {
    let mut kept: Vec<u16> = s
        .iter()
        .copied()
        .filter(|&c| !forbidden(c.into()))
        .collect();
    if kept.last().is_some_and(|c| (0xd800..0xdc00).contains(c)) {
        kept.pop();
    }
    char::decode_utf16(kept)
        .map(|c| c.unwrap_or('\u{fffd}'))
        .collect()
}

/// What a document reads as.
#[derive(Debug, Default)]
struct Read {
    starts: Vec<String>,
    characters: String,
    attributes: Vec<(String, String)>,
    comments: Vec<String>,
    pis: Vec<(String, Option<String>)>,
    error: bool,
}

fn read(xml: &[u8]) -> Read {
    let mut r = Reader::from_bytes(xml);
    let mut out = Read::default();
    let s = String::from_utf16_lossy;
    while !r.at_end() {
        match r.read_next() {
            TokenType::StartElement => {
                out.starts.push(s(r.qualified_name()));
                for a in r.attributes() {
                    out.attributes.push((s(&a.qualified_name), s(&a.value)));
                }
            }
            TokenType::Characters => out.characters.push_str(&s(r.text())),
            TokenType::Comment => out.comments.push(s(r.text())),
            TokenType::ProcessingInstruction => {
                out.pis.push((s(r.pi_target()), r.pi_data().map(s)));
            }
            _ => {}
        }
    }
    out.error = r.has_error();
    out
}

fn document(f: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_start_document(&utf16("1.0"));
    w.write_start_element(&utf16("r"));
    f(&mut w);
    w.write_start_element(&utf16("end"));
    w.write_end_document();
    let bytes = w.into_bytes();
    assert!(
        std::str::from_utf8(&bytes).is_ok(),
        "the writer writes UTF-8"
    );
    bytes
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn characters_read_back(text in text16()) {
        let xml = document(|w| w.write_characters(&text));
        let back = read(&xml);
        prop_assert!(!back.error, "{}", String::from_utf8_lossy(&xml));
        prop_assert_eq!(back.starts, ["r", "end"]);
        prop_assert_eq!(back.characters, normalized(&escaped_model(&text)));
    }

    #[test]
    fn attributes_read_back_exactly(a in text16(), b in text16()) {
        let xml = document(|w| {
            w.write_start_element(&utf16("e"));
            w.write_attribute(&utf16("a"), &a);
            w.write_attribute(&utf16("ąę-b"), &b);
            w.write_end_element();
        });
        let back = read(&xml);
        prop_assert!(!back.error, "{}", String::from_utf8_lossy(&xml));
        prop_assert_eq!(back.starts, ["r", "e", "end"]);
        // (Escaped tab, line feed and carriage return survive attribute normalization.)
        prop_assert_eq!(
            back.attributes,
            [("a".to_string(), escaped_model(&a)), ("ąę-b".to_string(), escaped_model(&b))]
        );
    }

    #[test]
    fn cdata_reads_back(text in text16()) {
        let xml = document(|w| w.write_cdata(&text));
        let back = read(&xml);
        prop_assert!(!back.error, "{}", String::from_utf8_lossy(&xml));
        prop_assert_eq!(back.starts, ["r", "end"]);
        prop_assert_eq!(back.characters, normalized(&cdata_model(&text)));
    }

    #[test]
    fn comment_stays_one_comment(text in text16()) {
        let xml = document(|w| w.write_comment(&text));
        let back = read(&xml);
        prop_assert!(!back.error, "{}", String::from_utf8_lossy(&xml));
        prop_assert_eq!(back.starts, ["r", "end"]);
        prop_assert_eq!(back.comments.len(), 1);
        prop_assert_eq!(back.characters, "");
        // Only spaces are added: the comment without them is the text the CDATA model keeps.
        let model = normalized(&cdata_model(&text));
        prop_assert_eq!(back.comments[0].replace(' ', ""), model.replace(' ', ""));
        if !model.contains("--") && !model.ends_with('-') {
            prop_assert_eq!(&back.comments[0], &model);
        }
    }

    #[test]
    fn processing_instruction_stays_one(text in text16()) {
        let xml = document(|w| w.write_processing_instruction(&utf16("pi"), Some(&text)));
        let back = read(&xml);
        prop_assert!(!back.error, "{}", String::from_utf8_lossy(&xml));
        prop_assert_eq!(back.starts, ["r", "end"]);
        prop_assert_eq!(back.pis.len(), 1);
        prop_assert_eq!(&back.pis[0].0, "pi");
        prop_assert_eq!(back.characters, "");
        let model = normalized(&cdata_model(&text));
        // Only spaces are added, and the reader drops the white space the data starts with.
        let data = back.pis[0].1.clone().unwrap_or_default();
        let squeezed = |s: &str| s.chars().filter(|c| !matches!(c, ' ' | '\t' | '\n')).collect::<String>();
        prop_assert_eq!(squeezed(&data), squeezed(&model));
    }

    #[test]
    fn mixed_content_round_trips(parts in prop::collection::vec((0u8..4, text16()), 0..8)) {
        // Text, CDATA, comments and elements in any order: one well-formed document whose text
        // is the texts in order.
        let xml = document(|w| {
            for (kind, text) in &parts {
                match kind {
                    0 => w.write_characters(text),
                    1 => w.write_cdata(text),
                    2 => w.write_comment(text),
                    _ => {
                        w.write_start_element(&utf16("ż"));
                        w.write_attribute(&utf16("v"), text);
                        w.write_characters(text);
                        w.write_end_element();
                    }
                }
            }
        });
        let back = read(&xml);
        prop_assert!(!back.error, "{}", String::from_utf8_lossy(&xml));
        // Line ends are normalized per text node: text written in two calls is one node (a CR
        // at the end of one and an LF at the start of the next are one line end); any markup
        // between parts them.
        let mut expected = String::new();
        let mut node = String::new();
        let mut starts = vec!["r".to_string()];
        for (kind, text) in &parts {
            if *kind == 0 {
                node.push_str(&escaped_model(text));
                continue;
            }
            expected.push_str(&normalized(&std::mem::take(&mut node)));
            match kind {
                1 => expected.push_str(&normalized(&cdata_model(text))),
                2 => {}
                _ => {
                    expected.push_str(&normalized(&escaped_model(text)));
                    starts.push("ż".into());
                }
            }
        }
        expected.push_str(&normalized(&node));
        starts.push("end".into());
        prop_assert_eq!(back.starts, starts);
        prop_assert_eq!(back.characters, expected);
    }

    #[test]
    fn reader_never_panics_on_bytes(bytes in prop::collection::vec(any::<u8>(), 0..256)) {
        let mut r = Reader::from_bytes(&bytes);
        let mut n = 0;
        while !r.at_end() {
            r.read_next();
            n += 1;
            prop_assert!(n < 10_000);
        }
    }

    #[test]
    fn reader_never_panics_on_xmlish_text(text in prop::collection::vec(
        prop_oneof![
            piece(),
            prop::sample::select(&["<a>", "</a>", "<b x='1'>", "<!DOCTYPE a [", "<!ENTITY e \"", "&e;", "]>", "<?", "<!", "/>", "=", "'", "xmlns:p='u'", "<p:a>"][..]).prop_map(utf16),
        ],
        0..32,
    ).prop_map(|p| p.concat())) {
        let mut r = Reader::from_utf16(&text);
        let mut n = 0;
        while !r.at_end() {
            r.read_next();
            n += 1;
            prop_assert!(n < 10_000);
        }
    }
}
