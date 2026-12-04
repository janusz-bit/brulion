//! Property tests: any text reads without a panic; a message appended reads back as written;
//! edits of the frontmatter keep the messages and are idempotent.

use brulion_chat::*;
use proptest::prelude::*;

fn page() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            Just("---".to_owned()),
            Just("- 🧑 Zażółć".to_owned()),
            Just("- 🤖 gęślą".to_owned()),
            Just("  czas:: 2026-11-15 09:12".to_owned()),
            Just("  ```".to_owned()),
            Just("ukryte: [2]".to_owned()),
            Just("pinned: true".to_owned()),
            Just("partner: x".to_owned()),
            "[ a-zżó🦕\\-:#`!\\[\\]]{0,12}",
        ],
        0..12,
    )
    .prop_map(|lines| lines.join("\n"))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn anything_reads(text in "\\PC{0,300}", p in page()) {
        for t in [&text, &p] {
            let c = parse(t);
            let _ = history(&c, 0, true);
            let _ = prompts(&c);
            let _ = first_sent(&c, 100);
            let _ = preview(t, 10);
            let _ = page_title(t, jiff::civil::date(2026, 11, 15), "pl");
            for m in &c.messages {
                prop_assert!(m.line <= m.end_line);
            }
        }
    }

    #[test]
    fn an_appended_message_reads_back(words in "[a-zA-Ząćęłńóśźż ,.]{1,40}", lines in 1usize..4, p in page()) {
        let markdown = vec![words.trim().to_owned(); lines].join("\n");
        prop_assume!(!markdown.trim().is_empty());
        // A page whose fences are all closed: the message after it is a message.
        prop_assume!(!p.contains("```"));
        let before = parse(&p).messages.len();
        let page = append_message(&p, Role::Assistant, &markdown, None, "pl");
        let c = parse(&page);
        prop_assert_eq!(c.messages.len(), before + 1);
        prop_assert_eq!(&c.messages.last().unwrap().text, &markdown);
        prop_assert!(page.starts_with(&p));
    }

    #[test]
    fn frontmatter_edits_keep_messages(p in page(), number in 1i32..5, on in any::<bool>()) {
        let texts = |s: &str| parse(s).messages.into_iter().map(|m| m.text).collect::<Vec<_>>();
        let flagged = set_flag(&p, number, Flag::Hidden, "pl");
        prop_assert_eq!(set_flag(&flagged, number, Flag::Hidden, "pl"), flagged.clone());
        let marked = set_mark(&p, Mark::Pinned, on, "en");
        prop_assert_eq!(set_mark(&marked, Mark::Pinned, on, "en"), marked.clone());
        prop_assert_eq!(parse(&marked).pinned, on);
        let fielded = set_field(&p, "project", "żółw");
        prop_assert_eq!(parse(&fielded).project, "żółw");
        // A page that has a frontmatter keeps its messages (a made one goes before the page).
        if parse(&p).messages.iter().all(|m| m.line > 0) {
            prop_assert_eq!(texts(&marked), texts(&p));
        }
    }
}
