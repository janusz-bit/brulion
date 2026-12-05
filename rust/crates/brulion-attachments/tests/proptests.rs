//! The extractors and decoders read untrusted bytes: random and damaged input never panics, takes
//! bounded time, and what comes out keeps its invariants (words inside their text, limits held).

use std::io::Cursor;
use std::time::Instant;

use brulion_attachments::*;
use proptest::prelude::*;

const STARY_DOC: &[u8] = include_bytes!("../../../../tests/data/office/stary.doc");
const ASCII_DOC: &[u8] = include_bytes!("../../../../tests/data/office/ascii.doc");

fn compound_prefix() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..4096).prop_map(|mut v| {
        let mut h = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        h.resize(30, 0);
        h.extend([9, 0]);
        h.append(&mut v);
        h
    })
}

fn rtf_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(
        prop_oneof![
            Just(b"\\par ".to_vec()),
            Just(b"{".to_vec()),
            Just(b"}".to_vec()),
            Just(b"\\'e9".to_vec()),
            Just(b"\\u-10179?".to_vec()),
            Just(b"\\uc8 ".to_vec()),
            Just(b"{\\*\\x ".to_vec()),
            Just(b"\\ansicpg1250".to_vec()),
            prop::collection::vec(any::<u8>(), 0..8),
        ],
        0..200,
    )
    .prop_map(|v| [b"{\\rtf1 ".to_vec(), v.concat()].concat())
}

fn limits(max_text: usize) -> DocumentLimits {
    DocumentLimits {
        max_text_chars: max_text,
        part_chars: 50,
        ..DocumentLimits::default()
    }
}

fn pages_units(t: &DocumentText) -> usize {
    t.pages.iter().map(|p| p.encode_utf16().count()).sum()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn records_and_manifests(bytes in prop::collection::vec(any::<u8>(), 0..2048)) {
        let mut b = b"BRAT\x01\x00\x00\x00".to_vec();
        b.extend_from_slice(&bytes);
        for data in [&bytes, &b] {
            if let Some(r) = decode_record(data) {
                for p in &r.pages {
                    let units = p.text.encode_utf16().count() as i64;
                    for w in &p.words {
                        prop_assert!(w.start >= 0 && w.length > 0 && i64::from(w.start) + i64::from(w.length) <= units);
                    }
                }
                prop_assert_eq!(decode_record(&encode_record(&r)), Some(r));
            }
            let _ = decode_record_page(data, 1);
            let _ = read_record_info(&mut Cursor::new(data.to_vec()));
            let _ = decode_manifest(data);
        }
    }

    #[test]
    fn rtf_holds_its_limit(rtf in rtf_bytes(), max in 0usize..200) {
        let t = extract_document_text(&mut Cursor::new(rtf), DocumentFormat::Rtf, &limits(max), &mut || false).unwrap();
        // Paragraphs and their line breaks within the limit (the pages' joins are those breaks).
        prop_assert!(pages_units(&t) <= max + t.pages.len());
    }

    #[test]
    fn compound_files_never_panic(bytes in compound_prefix(), max in 1usize..1000) {
        for format in [DocumentFormat::Doc, DocumentFormat::Ppt] {
            let t = extract_document_text(&mut Cursor::new(bytes.clone()), format, &limits(max), &mut || false);
            prop_assert!(t.is_some());
        }
    }

    #[test]
    fn damaged_word_files(seed in any::<u64>(), n in 1usize..16, cut in any::<bool>()) {
        let mut x = seed | 1;
        for source in [STARY_DOC, ASCII_DOC] {
            let mut bytes = source.to_vec();
            for _ in 0..n {
                x ^= x << 13; x ^= x >> 7; x ^= x << 17;
                let i = (x % bytes.len() as u64) as usize;
                bytes[i] = (x >> 32) as u8;
            }
            if cut {
                bytes.truncate((x % bytes.len() as u64) as usize);
            }
            let start = Instant::now();
            let t = extract_document_text(&mut Cursor::new(bytes), DocumentFormat::Doc, &limits(200), &mut || false);
            prop_assert!(t.is_some());
            prop_assert!(start.elapsed().as_secs() < 5);
        }
    }

    #[test]
    fn search_text_helpers(text in "\\PC{0,300}", query in "\\PC{0,20}", max in 0usize..300) {
        let terms = vec![brulion_text::fold_key(&query)];
        let e = excerpt(&text, &terms, max);
        prop_assert!(e.encode_utf16().count() <= max.max(20) + 4);
        let _ = find_text(&text, &query, &terms);
        let _ = parse_search_filters(&text);
    }
}
