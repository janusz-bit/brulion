//! Property tests: the lexers take any line in any language (spans in order, on character
//! boundaries); the matcher's positions ascend inside the path; cleaned paths stay clean;
//! mentions and links never panic.

use brulion_codefiles::*;
use proptest::prelude::*;

const LANGUAGES: [&str; 20] = [
    "cpp", "rust", "go", "js", "python", "sh", "nix", "sql", "html", "json", "yaml", "toml",
    "markdown", "diff", "css", "less", "blood", "perl", "latex", "makefile",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn lexers_take_anything(lines in prop::collection::vec("\\PC{0,40}", 1..5), language in prop::sample::select(LANGUAGES.to_vec())) {
        let mut state = CodeState::default();
        for line in &lines {
            let mut last = 0;
            for s in lex_code_line(language, line, &mut state) {
                prop_assert!(s.from >= last && s.length > 0 && s.from + s.length <= line.len());
                prop_assert!(line.is_char_boundary(s.from) && line.is_char_boundary(s.from + s.length));
                last = s.from + s.length;
            }
        }
    }

    #[test]
    fn positions_ascend(query in "[a-zżółAZ/]{1,6}", path in "[a-zA-Zżółw/._-]{1,40}") {
        let ns = path.rfind('/').map_or(0, |s| s + 1);
        let m = match_path(&prepare_query(&query), &path, ns);
        prop_assert_eq!(m.score, score_path(&prepare_query(&query), &path, ns));
        for w in m.positions.windows(2) {
            prop_assert!(w[0] < w[1]);
        }
        for &p in &m.positions {
            prop_assert!(p < path.len() && path.is_char_boundary(p));
        }
    }

    #[test]
    fn clean_paths_stay_clean(path in "[a-z./\\\\]{0,20}") {
        let clean = clean_relative_path(&path);
        prop_assert_eq!(clean_relative_path(&clean), clean.clone());
    }

    #[test]
    fn helpers_take_anything(text in "\\PC{0,40}", caret in 0usize..50) {
        let _ = (mention_at(&text, caret), hash_at(&text, caret), with_mention(&text, caret, "a b"), with_hash(&text, caret, "#1"));
        let _ = (mention_end(&text, caret, "x"), hash_end(&text, caret, ""), mentioned_paths(&text), threads_named(&text));
        let _ = (parse_file_link(&text), review_label(&text), language_for_path(&text));
    }
}
