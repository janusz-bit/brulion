//! Property tests: whatever lines and names come from a log, nothing panics and the counts stay
//! what they should be; a history read in two steps through the cache is the history read at
//! once; reports add up.

mod common;

use brulion_agentlimits::Provider;
use brulion_agentusage::{
    CodexState, DayUse, History, Tokens, claude_event, codex_event, in_folder, last_days,
    may_carry_usage, normalized_model, price_of, report,
};
use common::*;
use jiff::civil::date;
use proptest::prelude::*;

proptest! {
    #[test]
    fn bytes_never_break_the_line_readers(line in prop::collection::vec(any::<u8>(), 0..300)) {
        let claude = claude_event(&line, "/x");
        if let Some(e) = &claude.event {
            prop_assert!(e.tokens.input >= 0 && e.tokens.output >= 0 && e.tokens.requests == 1);
            prop_assert!(e.msecs >= 0);
        }
        let mut state = CodexState::default();
        let codex = codex_event(&line, &mut state);
        if let Some(e) = &codex.event {
            prop_assert!(e.tokens.cache_read >= 0 && e.tokens.input >= 0 && e.tokens.requests == 1);
            prop_assert!(e.tokens.reasoning <= e.tokens.output);
        }
        for provider in [Provider::None, Provider::Claude, Provider::Codex] {
            let _ = may_carry_usage(provider, &line);
        }
    }

    #[test]
    fn numbers_in_lines_stay_counts(
        input in prop_oneof![Just("-3".to_owned()), Just("1e300".to_owned()), Just("null".to_owned()),
                             Just("7.5".to_owned()), (0u64..u64::MAX).prop_map(|n| n.to_string())],
        output in prop_oneof![Just("0".to_owned()), Just("\"9\"".to_owned()), (0u32..100000).prop_map(|n| n.to_string())],
        cached in prop_oneof![Just("-1".to_owned()), (0u32..2000000).prop_map(|n| n.to_string())],
    ) {
        let claude = format!(
            r#"{{"type":"assistant","timestamp":"2026-11-24T10:00:00Z","message":{{"usage":{{"input_tokens":{input},"output_tokens":{output},"cache_read_input_tokens":{cached},"cache_creation_input_tokens":{cached}}}}}}}"#
        );
        if let Some(e) = claude_event(claude.as_bytes(), "").event {
            prop_assert!(e.tokens.input >= 0 && e.tokens.cache_read >= 0);
            prop_assert!(e.tokens.cache_write_5m >= 0 && e.tokens.output >= 0);
        }
        let codex = format!(
            r#"{{"timestamp":"2026-11-24T10:00:00Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{input},"cached_input_tokens":{cached},"output_tokens":{output}}}}}}}}}"#
        );
        let mut state = CodexState::default();
        if let Some(e) = codex_event(codex.as_bytes(), &mut state).event {
            // (Cached input is part of the input: never more than it.)
            prop_assert!(e.tokens.input >= 0 && e.tokens.cache_read >= 0);
            prop_assert!(e.tokens.input + e.tokens.cache_read >= e.tokens.cache_read);
        }
    }

    #[test]
    fn names_are_normalized_the_same_with_a_prefix_or_in_upper_case(name in "[a-z0-9][a-z0-9.-]{0,24}") {
        let plain = normalized_model(&name);
        prop_assert_eq!(normalized_model(&format!("openai/{name}")), plain.clone());
        prop_assert_eq!(normalized_model(&format!(" {} ", name.to_uppercase())), plain.clone());
        prop_assert_eq!(price_of(&name), price_of(&name.to_uppercase()));
        prop_assert!(plain.len() <= name.len());
    }

    #[test]
    fn a_folder_is_in_itself(folder in "[a-zA-Z0-9 /_żółć-]{0,40}") {
        prop_assert_eq!(in_folder(&folder, &folder), !folder.trim().is_empty());
        if !folder.trim().is_empty() && !folder.trim().ends_with('/') {
            let inner = format!("{}/x", folder.trim_end());
            prop_assert!(in_folder(&inner, &folder), "{inner:?} in {folder:?}");
        }
    }

    #[test]
    fn reports_add_up(uses in prop::collection::vec(
        (0i8..3, 0u8..3, 0u8..2, 0i64..1_000_000, 0i64..1000, prop::sample::select(vec![0u8, 1, 2, 4])), 0..30)
    ) {
        let models = ["claude-opus-5-5", "gpt-5.4", "unknown-model"];
        let projects = ["/a", "/a/b", "/c"];
        let days: Vec<DayUse> = uses
            .iter()
            .map(|&(day, model, project, input, output, flags)| DayUse {
                date: date(2026, 11, 20 + day),
                model: models[usize::from(model)].to_owned(),
                project: projects[usize::from(project)].to_owned(),
                flags,
                tokens: Tokens { input, output, requests: 1, ..Tokens::default() },
                logged_cost: 0.5,
            })
            .collect();
        let h = History { days, ..History::default() };
        let r = report(&h, &last_days(date(2026, 11, 22), 3, ""));
        prop_assert_eq!(r.total.tokens.requests, uses.len() as i64);
        prop_assert_eq!(r.days.len(), 3);
        let by_day: i64 = r.days.iter().map(|d| d.totals.tokens.requests).sum();
        let by_model: i64 = r.models.iter().map(|d| d.totals.tokens.requests).sum();
        let by_project: i64 = r.projects.iter().map(|d| d.totals.tokens.requests).sum();
        prop_assert_eq!(by_day, uses.len() as i64);
        prop_assert_eq!(by_model, uses.len() as i64);
        prop_assert_eq!(by_project, uses.len() as i64);
        let cost: f64 = r.models.iter().map(|m| m.totals.cost).sum();
        prop_assert!((cost - r.total.cost).abs() < 1e-6);
        // The models come in the order of their cost.
        prop_assert!(r.models.windows(2).all(|w| w[0].totals.cost >= w[1].totals.cost));
        // A folder narrows the report to what is in it.
        let narrow = report(&h, &last_days(date(2026, 11, 22), 3, "/a"));
        let inside = uses.iter().filter(|u| u.2 < 2).count() as i64;
        prop_assert_eq!(narrow.total.tokens.requests, inside);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// A log read in two steps (a part, then what is appended) through the cache gives the same
    /// history as the whole read at once without one.
    #[test]
    fn a_cache_changes_nothing(
        messages in prop::collection::vec((0u32..6, 0u32..4, 1i64..500, 0u8..3, 0u8..2), 1..25),
        split in 0usize..25,
    ) {
        let dir = TempDir::new();
        let file = dir.file("projects/p/s.jsonl");
        let lines: Vec<Vec<u8>> = messages
            .iter()
            .map(|&(id, minute, input, project, model)| {
                let u = ClaudeUse {
                    time: format!("2026-11-24T10:{:02}:00Z", minute * 17 % 60),
                    input,
                    model: ["claude-opus-5-5", "claude-haiku-5-5"][usize::from(model)].to_owned(),
                    cwd: format!("/home/ola/projekt{project}"),
                    ..ClaudeUse::default().numbered(id)
                };
                claude_line(&u)
            })
            .collect();
        let at = split.min(lines.len());
        write_file(&file, &lines[..at].concat());
        let cache = dir.file("cache.json");
        let first = brulion_agentusage::read_history(&claude_source(dir.path()), &options(&cache));
        append_file(&file, &lines[at..].concat());
        touch(&file, 7);
        let cached = brulion_agentusage::read_history(&claude_source(dir.path()), &options(&cache));
        let whole = brulion_agentusage::read_history(&claude_source(dir.path()), &options(""));
        prop_assert_eq!(&cached.days, &whole.days);
        prop_assert_eq!(cached.skipped_lines, 0);
        let unique: std::collections::HashSet<u32> = messages.iter().map(|m| m.0).collect();
        prop_assert_eq!(total_of(&whole).tokens.requests, unique.len() as i64);
        prop_assert!(total_of(&first).tokens.requests <= unique.len() as i64);
    }
}
