//! Property tests: any page reads as lines with text and no line break of its own; words never
//! outnumber the characters that are not white space; plain text without white space is one word
//! or none.

use brulion_stats::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn any_page_reads(markdown in "\\PC{0,200}", page in any::<bool>()) {
        let options = CountOptions { page };
        let text = readable_text(&markdown, &options);
        prop_assert!(!text.contains('\r'));
        for line in text.split('\n') {
            prop_assert!(text.is_empty() || !line.trim().is_empty());
        }
        let stats = count_markdown(&markdown, &options);
        prop_assert!(stats.words <= stats.characters_no_spaces);
        prop_assert!(stats.characters_no_spaces <= stats.characters);
        prop_assert_eq!(stats.reading_minutes, reading_minutes(stats.words));
    }

    #[test]
    fn one_run_is_one_word(run in "[a-zżółć0-9.,'-]{1,20}") {
        prop_assert!(count_words(&run) <= 1);
    }
}
