//! Property-based tests (`proptest`) for core invariants of `brulion-app-chats`.

use brulion_acp::{Diff, Permission, PermissionOption, PlanEntry, ToolCall};
use brulion_app_chats::agents::{auto_answer, keep_last, lines, plain_output, text_before};
use brulion_app_chats::chats::{
    MAX_WORK_LOG_CALLS, MAX_WORK_LOG_OUTPUT, aside_question, is_aside, mention_at, mention_end,
    split_written, thoughts_tail, tokens_per_second, with_mention, work_log_entry,
};
use brulion_app_chats::tools::{ToolStep, done_count, tool_summary, tools_answer};
use brulion_util::strings::utf16_len;
use proptest::prelude::*;

proptest! {
    #[test]
    fn split_written_preserves_content_and_never_panics(markdown in "\\PC{0,200}") {
        let (settled, rest) = split_written(&markdown);
        if settled.is_empty() {
            prop_assert_eq!(rest, markdown);
        } else {
            prop_assert!(markdown.starts_with(&settled));
            prop_assert!(markdown.ends_with(&rest));
            prop_assert!(settled.len() + rest.len() <= markdown.len());
        }
    }

    #[test]
    fn thoughts_tail_respects_bound_and_unicode(text in "\\PC{0,250}", limit in 1usize..120) {
        let out = thoughts_tail(&text, limit);
        // Either untouched (trimmed) or prefixed with "…" and bounded by limit + 1 UTF-16 unit.
        if utf16_len(text.trim()) <= limit {
            prop_assert_eq!(out, text.trim());
        } else {
            prop_assert!(out.starts_with('…'));
            prop_assert!(utf16_len(&out) <= limit + 1);
        }
    }

    #[test]
    fn tokens_per_second_is_non_negative_and_finite(
        deltas in prop::collection::vec((1i64..500, 0i32..50), 0..20),
        window in 100i64..5000,
    ) {
        let mut samples = Vec::new();
        let mut t = 0i64;
        let mut tok = 0i32;
        for (dt, dk) in deltas {
            t += dt;
            tok += dk;
            samples.push((t, tok));
        }
        let rate = tokens_per_second(&samples, window);
        prop_assert!(rate.is_finite());
        prop_assert!(rate >= 0.0);
    }

    #[test]
    fn mention_at_and_with_mention_preserve_utf8_boundaries(
        prefix in "[a-zA-Ząćęłńóśźż0-9 ]{0,20}",
        query in "[a-zA-Ząćęłńóśźż0-9_/-]{0,15}",
        suffix in "[a-zA-Z0-9 .,]{0,20}",
        title in "[a-zA-Ząćęłńóśźż0-9 ]{1,15}",
    ) {
        let before = format!("{prefix} @{query}");
        let caret = before.len();
        let full = format!("{before}{suffix}");
        let found = mention_at(&full, caret);
        prop_assert!(found.is_some());
        let (start, found_q) = found.unwrap();
        prop_assert!(full.is_char_boundary(start));
        prop_assert_eq!(found_q, query);
        if !title.trim().is_empty() {
            let replaced = with_mention(&full, caret, &title).unwrap();
            let end = mention_end(&full, caret, &title);
            prop_assert!(replaced.is_char_boundary(end));
            prop_assert!(replaced[..end].ends_with("]] "));
        }
    }

    #[test]
    fn tool_summary_never_empty_for_non_empty_steps(
        kinds in prop::collection::vec(
            prop_oneof![
                Just("read"),
                Just("edit"),
                Just("delete"),
                Just("move"),
                Just("search"),
                Just("execute"),
                Just("fetch"),
                Just("think"),
                Just("custom"),
            ],
            1..20,
        ),
        statuses in prop::collection::vec(
            prop_oneof![Just("completed"), Just("failed"), Just("in_progress")],
            1..20,
        ),
    ) {
        let steps: Vec<ToolStep> = kinds
            .iter()
            .zip(statuses.iter().cycle())
            .map(|(k, s)| ToolStep::new(*k, *s))
            .collect();
        let summary = tool_summary(&steps);
        prop_assert!(!summary.is_empty());
        prop_assert!(done_count(&steps) <= steps.len());
        let answer = tools_answer(&steps, &[]);
        prop_assert_eq!(answer, summary);
    }

    #[test]
    fn auto_answer_never_approves_plans(
        mode in prop_oneof![Just("ask"), Just("edits"), Just("all")],
        kind in prop_oneof![Just("read"), Just("edit"), Just("execute"), Just("switch_mode")],
        plan in "[a-zA-Z0-9 ]{1,30}",
    ) {
        let perm = Permission {
            kind: kind.to_owned(),
            plan,
            options: vec![PermissionOption {
                id: "allow".to_owned(),
                name: "Allow".to_owned(),
                kind: "allow_once".to_owned(),
            }],
            ..Permission::default()
        };
        prop_assert_eq!(auto_answer(mode, &perm), None);
    }

    #[test]
    fn text_before_roundtrips_unique_replacement(
        head in "[a-z ]{0,20}",
        old in "[A-Z]{2,8}",
        new in "[0-9]{2,8}",
        tail in "[a-z ]{0,20}",
    ) {
        let before_orig = format!("{head}{old}{tail}");
        let after_orig = format!("{head}{new}{tail}");
        let diff = Diff {
            path: "note.md".to_owned(),
            old_text: old,
            new_text: new,
        };
        let (reconstructed, known) = text_before(&after_orig, Some(&diff), true);
        prop_assert!(known);
        prop_assert_eq!(reconstructed, before_orig);
    }

    #[test]
    fn plain_output_never_grows(text in "\\PC{0,120}") {
        let out = plain_output(&text);
        prop_assert!(out.len() <= text.len());
    }

    #[test]
    fn lines_and_keep_last_stay_valid_utf8(
        text in "\\PC{0,150}",
        start in 0i32..20,
        limit in 0i32..20,
        byte_limit in 0i64..100,
    ) {
        let sliced = lines(&text, start, limit);
        prop_assert!(sliced.len() <= text.len());
        let (kept, cut) = keep_last(text.as_bytes(), byte_limit);
        prop_assert!(std::str::from_utf8(&kept).is_ok());
        prop_assert!(kept.len() <= text.len());
        if byte_limit > 0 && (text.len() as i64) > byte_limit {
            prop_assert!(cut);
            prop_assert!((kept.len() as i64) <= byte_limit);
        }
    }

    #[test]
    fn work_log_entry_always_bounded(
        call_count in 0usize..90,
        plan_count in 0usize..70,
        output_len in 0usize..1500,
    ) {
        let tools: Vec<ToolCall> = (0..call_count)
            .map(|i| ToolCall {
                title: format!("T{i}"),
                kind: "read".to_owned(),
                status: "completed".to_owned(),
                output: "a".repeat(output_len),
                ..ToolCall::default()
            })
            .collect();
        let plan: Vec<PlanEntry> = (0..plan_count).map(|_| PlanEntry::default()).collect();
        let entry = work_log_entry(1, 10, &tools, &plan);
        prop_assert!(entry.value("tools").items().len() <= MAX_WORK_LOG_CALLS);
        prop_assert!(entry.value("plan").items().len() <= 50);
        for item in entry.value("tools").items() {
            let out = item.to_object().value("output").to_qstring();
            prop_assert!(utf16_len(&out) <= MAX_WORK_LOG_OUTPUT + 1);
        }
    }

    #[test]
    fn aside_command_parsing_is_consistent(body in "[a-zA-Ząćęłńóśźż0-9 ]{0,40}") {
        let cmd = format!("/btw {body}");
        prop_assert!(is_aside(&cmd));
        prop_assert_eq!(aside_question(&cmd), body.trim());
    }
}
