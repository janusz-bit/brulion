//! Property tests: a diff read back is both texts, cleaning never panics and keeps its promises,
//! an applied edit keeps what lies outside it.

use brulion_writing::{Action, ChangeKind, Input, apply, clean, diff, edit, problem, request};
use proptest::prelude::*;

fn text() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-zżółćęśą0-9 .,\\-\n\r\t🤖`~\"'„”*#>|:\\[\\]]{0,80}")
        .expect("a pattern")
}

fn action() -> impl Strategy<Value = Action> {
    prop_oneof![
        Just(Action::Rewrite),
        Just(Action::Continue),
        Just(Action::Summarize)
    ]
}

/// A note with one kind of line break: LF, CRLF or lone CR, Polish letters in its lines.
fn note() -> impl Strategy<Value = (String, &'static str)> {
    (
        proptest::collection::vec(
            proptest::string::string_regex("[a-zżółćęśą0-9 .,\\-🤖#>*]{0,15}").expect("a pattern"),
            0..6,
        ),
        prop_oneof![Just("\n"), Just("\r\n"), Just("\r")],
    )
        .prop_map(|(lines, eol)| (lines.join(eol), eol))
}

/// The line breaks of `s`, each as it is written.
fn breaks(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            out.push("\r\n");
            i += 2;
        } else {
            if bytes[i] == b'\r' {
                out.push("\r");
            } else if bytes[i] == b'\n' {
                out.push("\n");
            }
            i += 1;
        }
    }
    out
}

proptest! {
    #[test]
    fn a_diff_reads_back_as_both_texts(a in text(), b in text()) {
        let d = diff(&a, &b);
        let before: String = d.iter().filter(|c| c.kind != ChangeKind::Added).map(|c| c.text.as_str()).collect();
        let after: String = d.iter().filter(|c| c.kind != ChangeKind::Removed).map(|c| c.text.as_str()).collect();
        prop_assert_eq!(before, a);
        prop_assert_eq!(after, b);
        // No empty part, no two of a kind side by side, an addition never before a removal
        // of the same run.
        for pair in d.windows(2) {
            prop_assert!(pair[0].kind != pair[1].kind);
            prop_assert!(pair[0].kind != ChangeKind::Added || pair[1].kind != ChangeKind::Removed);
        }
        prop_assert!(d.iter().all(|c| !c.text.is_empty()));
    }

    #[test]
    fn cleaning_is_safe_and_trimmed(action in action(), original in text(), answer in text(), inline in any::<bool>(), partial in any::<bool>()) {
        let input = Input { action, text: original, inline, ..Input::default() };
        let cleaned = clean(&answer, &input, partial);
        if !inline {
            prop_assert_eq!(cleaned.trim(), cleaned.as_str());
        }
        prop_assert!(!cleaned.contains('\r') || answer.contains('\r'));
    }

    #[test]
    fn an_edit_keeps_what_lies_outside_it(action in action(), original in text(), from in 0usize..120, to in 0usize..120, result in text()) {
        let e = edit(&original, from, to, &result, action);
        prop_assert!(e.from <= e.to && e.to <= original.len());
        prop_assert!(original.is_char_boundary(e.from) && original.is_char_boundary(e.to));
        let applied = apply(&original, &e);
        prop_assert!(applied.starts_with(&original[..e.from]));
        prop_assert!(applied.ends_with(&original[e.to..]));
        if action != Action::Rewrite {
            prop_assert_eq!(e.from, e.to);
        }
    }

    #[test]
    fn requests_are_built_for_any_text(action in action(), body in text(), before in text(), after in text(), instruction in text()) {
        let input = Input { action, text: body, before, after, instruction, ..Input::default() };
        let r = request(&input);
        prop_assert_eq!(r.messages.len(), 1);
        prop_assert!(r.max_tokens >= 600);
        let _ = problem(&input);
    }

    #[test]
    fn an_edit_keeps_the_notes_line_breaks(action in action(), (original, eol) in note(), from in 0usize..120, to in 0usize..120, result in text()) {
        let e = edit(&original, from, to, &result, action);
        let applied = apply(&original, &e);
        // (A note with no line break gets LF.)
        let want = if original.contains('\r') { eol } else { "\n" };
        prop_assert!(breaks(&e.text).iter().all(|&b| b == want), "{:?} in {:?}", e.text, original);
        prop_assert!(breaks(&applied).iter().all(|&b| b == want), "{:?}", applied);
    }

    #[test]
    fn an_edit_at_a_crlf_never_splits_it(action in action(), lines in proptest::collection::vec(proptest::string::string_regex("[a-zżółćęśą0-9 .,\\-🤖#>*]{0,15}").expect("a pattern"), 1..6), trailing in any::<bool>(), pick_from in any::<prop::sample::Index>(), pick_to in any::<prop::sample::Index>(), from_inside in any::<bool>(), result in text()) {
        let mut original = lines.join("\r\n");
        if trailing {
            original.push_str("\r\n");
        }
        // Offsets between a `\r` and its `\n` (one or both), or on any byte.
        let inside: Vec<usize> = original.match_indices("\r\n").map(|(i, _)| i + 1).collect();
        let anywhere = original.len() + 1;
        let to = if inside.is_empty() { pick_to.index(anywhere) } else { inside[pick_to.index(inside.len())] };
        let from = if from_inside && !inside.is_empty() { inside[pick_from.index(inside.len())] } else { pick_from.index(anywhere) };
        let e = edit(&original, from, to, &result, action);
        let split = |at: usize| at > 0 && original.as_bytes().get(at - 1) == Some(&b'\r') && original.as_bytes().get(at) == Some(&b'\n');
        prop_assert!(!split(e.from) && !split(e.to), "{:?} in {:?}", e, original);
        let applied = apply(&original, &e);
        prop_assert!(applied.starts_with(&original[..e.from]));
        prop_assert!(applied.ends_with(&original[e.to..]));
        let want = if original.contains('\r') { "\r\n" } else { "\n" };
        prop_assert!(breaks(&e.text).iter().all(|&b| b == want), "{:?} in {:?}", e.text, original);
        prop_assert!(breaks(&applied).iter().all(|&b| b == want), "{:?}", applied);
    }
}
