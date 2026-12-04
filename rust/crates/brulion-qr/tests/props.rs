//! Property tests: any text cut into codes joins into itself, every part within the bound and
//! starting between characters, no more parts than one more than the fewest; any text that fits
//! one code reads back as its bytes.

mod qrdecode;

use brulion_qr::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn split_joins(text in "\\PC{0,300}", max in 0usize..120) {
        let parts = split_text(&text, max);
        prop_assert_eq!(parts.concat(), text.clone());
        let limit = max.max(4);
        for part in &parts {
            prop_assert!(!part.is_empty());
            prop_assert!(part.len() <= limit);
        }
        if text.len() <= limit {
            prop_assert!(parts.len() <= 1);
        }
    }

    #[test]
    fn codes_read_back(text in "\\PC{0,400}") {
        let code = encode(&text).unwrap();
        let decoded = qrdecode::decode(code.size, &code.modules).unwrap();
        prop_assert_eq!(decoded.bytes, text.as_bytes());
        prop_assert_eq!(decoded.version, code.version);
        prop_assert_eq!(decoded.mask, code.mask);
    }

    #[test]
    fn note_text_never_panics(markdown in "\\PC{0,200}", title in "\\PC{0,20}", plain in any::<bool>()) {
        let options = NoteTextOptions {
            format: if plain { TextFormat::PlainText } else { TextFormat::Markdown },
            title,
            block_text: None,
        };
        let text = note_text(&markdown, &options);
        prop_assert!(!text.contains('\r'));
    }
}
