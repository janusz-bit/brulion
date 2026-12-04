//! Property tests: words of any line are ordered, apart, on character boundaries and give a text
//! to check; the word at a position is one of them; edit distances are symmetric and bounded;
//! dictionary encodings read back what they wrote.

use brulion_spell::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(160))]

    #[test]
    fn words_are_ordered_spans(text in "\\PC{0,120}", line_start in any::<bool>()) {
        let words = find_words(&text, line_start);
        let mut last = 0;
        for w in &words {
            prop_assert!(w.from >= last && w.from < w.to && w.to <= text.len());
            prop_assert!(text.is_char_boundary(w.from) && text.is_char_boundary(w.to));
            prop_assert!(!checked_text(&text, w).is_empty());
            prop_assert_eq!(w.dot, text[w.to..].starts_with('.'));
            last = w.to;
        }
        for (i, _) in text.char_indices() {
            if let Some(w) = word_at(&text, i, line_start) {
                prop_assert!(words.contains(&w));
                prop_assert!(w.from <= i && i <= w.to);
            }
        }
    }

    #[test]
    fn edit_distances(a in "[a-zżółć]{0,8}", b in "[a-zżółć]{0,8}", limit in 0usize..4) {
        let d = edit_distance(&a, &b, limit);
        prop_assert_eq!(d, edit_distance(&b, &a, limit));
        prop_assert!(d <= limit + 1);
        prop_assert_eq!(edit_distance(&a, &a, limit), 0);
    }

    #[test]
    fn latin2_round_trip(text in "[a-zA-ZąćęłńóśźżĄĆĘŁŃÓŚŹŻ ,.'-]{0,30}") {
        let bytes = encode_dictionary_text(&text, b"ISO8859-2").unwrap();
        prop_assert_eq!(bytes.len(), text.chars().count());
        prop_assert_eq!(decode_dictionary_text(&bytes, b"ISO-8859-2"), text);
    }
}
