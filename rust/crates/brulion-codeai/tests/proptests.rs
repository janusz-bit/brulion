//! Property tests: the readers never panic and keep their limits, `bounded` and `head_and_tail`
//! never cut a letter and keep within their room.

use brulion_codeai::{
    MAX_BRANCH_CHARS, MAX_TITLE_CHARS, bounded, head_and_tail, read_branch_name, read_pull_request,
    read_title,
};
use brulion_util::strings::utf16_len;
use proptest::prelude::*;

fn answer() -> impl Strategy<Value = String> {
    proptest::string::string_regex(
        "[a-zA-Zżółć0-9 .,:;…*#`'\"„”«»{}\\[\\]/\\\\\\-\n\r\t😀𠀀]{0,200}",
    )
    .expect("a pattern")
}

proptest! {
    #[test]
    fn readers_keep_their_limits(text in answer(), semantic in any::<bool>()) {
        let title = read_title(&text);
        prop_assert!(utf16_len(&title) <= MAX_TITLE_CHARS);
        prop_assert!(!title.contains('\n'));
        let name = read_branch_name(&text, semantic);
        prop_assert!(utf16_len(&name) <= MAX_BRANCH_CHARS);
        let pr = read_pull_request(&text);
        prop_assert!(!pr.title.contains('\n'));
        prop_assert_eq!(pr.body.trim(), pr.body.as_str());
    }

    #[test]
    fn any_bytes_are_read(text in any::<String>()) {
        let _ = read_title(&text);
        let _ = read_branch_name(&text, true);
        let _ = read_pull_request(&text);
    }

    #[test]
    fn bounded_keeps_its_limit(text in answer(), max in 0usize..120) {
        let out = bounded(&text, max);
        if utf16_len(&text) <= max {
            prop_assert_eq!(out, text);
        } else {
            prop_assert!(out.ends_with("\n[truncated]"));
            prop_assert!(utf16_len(&out) <= max + utf16_len("\n[truncated]"));
            prop_assert!(text.starts_with(&out[..out.len() - "\n[truncated]".len()]));
        }
    }

    #[test]
    fn head_and_tail_keeps_its_room(text in answer(), max in 0usize..200) {
        let out = head_and_tail(&text, max);
        prop_assert!(utf16_len(&out) <= max);
        if utf16_len(&text) <= max {
            prop_assert_eq!(out, text);
        } else if !out.is_empty() {
            let (head, tail) = out.split_once("\n[Content truncated]\n").expect("a mark");
            prop_assert!(text.starts_with(head));
            prop_assert!(text.ends_with(tail));
        }
    }
}
