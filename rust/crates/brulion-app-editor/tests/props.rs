//! Property tests of the helpers: block moves keep the document's blocks (a permutation of them,
//! each body and uid kept, the text read back the same) and its text valid; input rules never cut
//! a character, at any byte position (boundaries or not), in Polish, emoji and combining text.
//! (The undo stack's property — random edits give back exact bytes — is in `undostack.rs`.)

use brulion_app_editor::blockmove::{BlockPlace, apply_move_step, plan_block_move};
use brulion_app_editor::inputrules::{
    InputRule, input_rule_hit, input_rule_match, input_rule_protected, source_input_rule_protected,
};
use brulion_app_editor::sourceinputrules::SourceInputRules;
use brulion_markdown::BlockDocument;
use proptest::prelude::*;

const WORDS: &[&str] = &[
    "zażółć",
    "gęślą",
    "jaźń",
    "ŁÓDŹ",
    "🦕",
    "👩‍👩‍👧",
    "🇵🇱",
    "a\u{301}",
    "e\u{328}",
    "żółw",
    "x",
    "[[Dom]]",
    "`kod`",
    "$x$",
    "%%k%%",
];

fn outline() -> impl Strategy<Value = String> {
    let item = (
        0usize..4,
        prop::sample::select(vec!["-", "*", "+", "1.", "2)"]),
        prop::sample::select(WORDS.to_vec()),
        prop::sample::select(vec!["", "[ ] ", "[x] "]),
        any::<bool>(),
    );
    (
        prop::collection::vec(item, 1..10),
        any::<bool>(),
        any::<bool>(),
        prop::sample::select(vec!["\t", "  ", "    "]),
    )
        .prop_map(|(items, crlf, paragraph, indent)| {
            let eol = if crlf { "\r\n" } else { "\n" };
            let mut out = String::new();
            if paragraph {
                out += &format!("Akapit źdźbło 🦕.{eol}{eol}");
            }
            let mut depth = 0usize;
            for (d, marker, word, task, more) in items {
                depth = d.min(depth + 1);
                out += &format!("{}{marker} {task}{word}{eol}", indent.repeat(depth));
                if more {
                    out += &format!("{}  ciąg dalszy ąę{eol}", indent.repeat(depth));
                }
            }
            out
        })
}

/// The blocks' bodies and uids, sorted: what a move keeps.
fn blocks(doc: &BlockDocument) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = (0..doc.count())
        .map(|i| (doc.at(i).body.clone(), doc.at(i).uid))
        .collect();
    out.sort();
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn moves_keep_the_blocks(
        text in outline(),
        first in 0usize..12,
        len in 0usize..3,
        gap in 0usize..13,
        depth in 0usize..4,
    ) {
        let mut doc = BlockDocument::new(&text);
        let place = BlockPlace { gap, depth };
        let Some(steps) = plan_block_move(&doc, first, first + len, place) else {
            return Ok(());
        };
        // The plan leaves the document as it was.
        prop_assert_eq!(doc.text(), text.clone());
        let before = blocks(&doc);
        let tops = doc.range_tops(first, first + len);
        let (a, b) = (doc.at(tops[0]).uid, doc.at(*tops.last().unwrap()).uid);
        for s in steps {
            apply_move_step(&mut doc, a, b, s);
        }
        let after = doc.text();
        prop_assert!(std::str::from_utf8(after.as_bytes()).is_ok());
        prop_assert_eq!(blocks(&doc), before);
        // The text reads back as the same blocks in the same order.
        let again = BlockDocument::new(&after);
        prop_assert_eq!(again.count(), doc.count());
        for i in 0..doc.count() {
            prop_assert_eq!(&again.at(i).body, &doc.at(i).body);
            prop_assert_eq!(again.at(i).depth, doc.at(i).depth);
        }
    }

    #[test]
    fn rules_never_cut_a_character(
        words in prop::collection::vec(
            prop::sample::select(vec![
                "zażółć", "ż", "ą", "🦕", "👩‍👩‍👧", "🇵🇱", "a\u{301}", "\u{301}", "->", "-", ">",
                "`", "$", "%%", "[[", "](", "https://", " ", "\n", "\r\n", "teh", "ąb", ",", "---\n",
            ]),
            0..12,
        ),
        cursor in 0usize..80,
        typed in 0usize..10,
    ) {
        let text: String = words.concat();
        let rules = [
            InputRule::new("->", "→"),
            InputRule::new("ż>", "ż→"),
            InputRule::word("teh", "the"),
            InputRule::word("ąb", "AB"),
            InputRule::new("🦕>", "🦖"),
            InputRule::new("\u{301}-", "!"),
        ];
        for hit in [
            input_rule_match(&text, cursor, typed, &rules),
            input_rule_hit(&text, cursor, typed, &rules),
        ]
        .into_iter()
        .flatten()
        {
            prop_assert!(hit.from <= hit.to && hit.to <= cursor);
            prop_assert!(text.is_char_boundary(hit.from) && text.is_char_boundary(hit.to));
            let mut replaced = text.clone();
            replaced.replace_range(hit.from..hit.to, &hit.replace);
        }
        // Any byte position, past the end too: an answer, never a panic.
        for at in 0..=text.len() + 2 {
            let _ = input_rule_protected(&text, at);
            let _ = source_input_rule_protected(&text, at);
        }
        // Source mode's state machine at any position.
        let mut watch = SourceInputRules::new(&text);
        watch.begin_typing();
        if watch.changed(&text, cursor.min(text.len() + 1), 0, typed, &rules) {
            watch.end_typing();
            if let Some(edit) = watch.apply_pending(&text) {
                prop_assert!(text.is_char_boundary(edit.from) && text.is_char_boundary(edit.to));
                let _ = edit.applied(&text);
            }
        }
    }
}
