//! Property tests of the parsers: whatever bytes come from a file or a server, nothing panics, a
//! window's percentage is within 0–100 and the windows are in the order of their kinds.

mod common;

use brulion_agentlimits::{
    Failure, Kind, Limits, Provider, claude_credentials, claude_usage, codex_credentials,
    codex_usage, credentials_file, provider_of,
};
use common::*;
use proptest::prelude::*;
use std::collections::HashMap;

fn kind_rank(kind: Kind) -> u8 {
    match kind {
        Kind::Session => 0,
        Kind::Weekly => 1,
        Kind::Model => 2,
        Kind::Monthly => 3,
    }
}

fn check(limits: &Limits) -> Result<(), TestCaseError> {
    for w in &limits.windows {
        prop_assert!((0.0..=100.0).contains(&w.used_percent), "{w:?}");
    }
    prop_assert!(
        limits
            .windows
            .windows(2)
            .all(|pair| kind_rank(pair[0].kind) <= kind_rank(pair[1].kind)),
        "{limits:?}"
    );
    if limits.failure == Failure::Malformed {
        prop_assert!(limits.windows.is_empty());
    }
    Ok(())
}

/// A JSON number text: any finite double, an integer, or something that is not a number.
fn number() -> impl Strategy<Value = String> {
    prop_oneof![
        (-1.0e6..1.0e6f64).prop_map(|d| format!("{d}")),
        any::<i64>().prop_map(|i| i.to_string()),
        Just("null".to_owned()),
        Just("\"7\"".to_owned()),
        Just("1e400".to_owned()),
    ]
}

fn time() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("null".to_owned()),
        Just("\"2026-11-22T18:00:00.413528+00:00\"".to_owned()),
        Just("\"2026-11-22T18:00:00Z\"".to_owned()),
        Just("\"nie data\"".to_owned()),
        (0u32..9999999).prop_map(|n| format!("\"2026-11-22T18:00:00.{n}-05:30\"")),
    ]
}

proptest! {
    #[test]
    fn bytes_never_break_the_readers(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        for limits in [
            claude_usage(&bytes, Some(1)),
            codex_usage(&bytes, Some(1)),
        ] {
            check(&limits)?;
        }
        let _ = claude_credentials(&bytes);
        let _ = codex_credentials(&bytes);
    }

    #[test]
    fn claude_answers_stay_in_range(
        five in number(), week in number(), model in number(), extra in number(),
        reset in time(), name in "[A-Za-zżółć _-]{0,12}",
    ) {
        let json = format!(
            r#"{{"five_hour":{{"utilization":{five},"resets_at":{reset}}},
                "seven_day":{{"utilization":{week},"resets_at":{reset}}},
                "seven_day_{name}":{{"utilization":{model},"resets_at":{reset}}},
                "limits":[{{"kind":"weekly_scoped","percent":{model},"scope":{{"model":{{"display_name":"{name}"}}}}}}],
                "extra_usage":{{"is_enabled":true,"monthly_limit":{extra},"used_credits":{week},"utilization":{five}}}}}"#
        );
        check(&claude_usage(json.as_bytes(), Some(1_795_357_800_000)))?;
    }

    #[test]
    fn codex_answers_stay_in_range(
        used in number(), seconds in number(), after in number(), at in number(),
        plan in prop::sample::select(vec!["free", "go", "plus", "pro", ""]),
    ) {
        let window = format!(
            r#"{{"used_percent":{used},"limit_window_seconds":{seconds},"reset_after_seconds":{after},"reset_at":{at}}}"#
        );
        let json = format!(
            r#"{{"plan_type":"{plan}","rate_limit":{{"primary_window":{window},"secondary_window":{window}}},
                "additional_rate_limits":[{{"limit_name":"Model","rate_limit":{{"primary_window":{window}}}}}]}}"#
        );
        check(&codex_usage(json.as_bytes(), Some(1_795_357_800_000)))?;
    }

    #[test]
    fn commands_and_names_never_break_the_lookups(
        words in prop::collection::vec("[ -~żółć=/.~-]{0,24}", 0..6),
        name in "\\PC{0,20}",
        home in "[/a-z~ ]{0,12}",
        variable in "[A-Z_=a-z/]{0,20}",
    ) {
        let provider = provider_of(&words, &name);
        let environment = HashMap::from([
            ("CLAUDE_CONFIG_DIR".to_owned(), variable.clone()),
            ("CODEX_HOME".to_owned(), variable),
        ]);
        for p in [Provider::None, Provider::Claude, Provider::Codex] {
            let file = credentials_file(p, &words, &environment, &home);
            prop_assert_eq!(file.is_empty(), p == Provider::None);
        }
        if provider == Provider::None {
            let lower = name.to_lowercase();
            prop_assert!(!lower.contains("claude") && !lower.contains("codex"));
        }
    }
}

#[test]
fn the_common_answers_pass_the_same_checks() {
    for json in [CLAUDE_MAX, CLAUDE_SCOPED] {
        check(&claude_usage(json.as_bytes(), Some(checked()))).unwrap();
    }
    for json in [CODEX_PLUS, CODEX_FREE] {
        check(&codex_usage(json.as_bytes(), Some(checked()))).unwrap();
    }
}
