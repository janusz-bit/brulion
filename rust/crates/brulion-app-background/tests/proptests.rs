//! Property tests for `brulion-app-background`: interval normalisation, `Target` JSON round-trips
//! and normalisation, secret file sanitising, and hostile `AutomationRunner` inputs.

mod common;

use std::sync::Arc;

use brulion_app_background::*;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_vault::MemFs;
use proptest::prelude::*;

use common::{FixedClock, K_AUTOMATION_NOW_UTC_MS};

fn arb_non_empty_text() -> impl Strategy<Value = String> {
    prop::string::string_regex("[A-Za-z0-9/ _ąćęłńóśźżĄĆĘŁŃÓŚŹŻ—.-]{1,40}")
        .expect("regex")
        .prop_filter("non-empty", |s| !s.is_empty())
}

fn arb_lang() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("pl".to_owned()),
        Just("en".to_owned()),
        Just("de".to_owned())
    ]
}

proptest! {
    #[test]
    fn normalized_interval_always_in_choices_and_monotonic(a in -10_000i32..10_000, b in -10_000i32..10_000) {
        let na = normalized_interval(a);
        let nb = normalized_interval(b);
        prop_assert!(INTERVAL_CHOICES.contains(&na));
        prop_assert!(INTERVAL_CHOICES.contains(&nb));
        prop_assert_eq!(normalized_interval(na), na);
        if a <= 0 {
            prop_assert_eq!(na, 0);
        }
        if a <= b {
            prop_assert!(na <= nb);
        }
    }

    #[test]
    fn target_json_round_trip_preserves_valid_targets(
        root in arb_non_empty_text(),
        state_dir in arb_non_empty_text(),
        vault in arb_non_empty_text(),
        ring_minutes in 1i32..=60,
        language in arb_lang(),
        interval_idx in 0usize..4,
        follow_outside_links in any::<bool>(),
        hide_text in any::<bool>(),
        nc_dav in proptest::option::of((arb_non_empty_text(), arb_non_empty_text(), ".*")),
        folder in proptest::option::of((arb_non_empty_text(), ".*")),
    ) {
        let target = Target {
            root,
            state_dir,
            vault,
            ring_minutes,
            language,
            interval_minutes: INTERVAL_CHOICES[interval_idx],
            follow_outside_links,
            hide_text,
            nextcloud: nc_dav.map(|(dav_url, user, device)| NextcloudTarget {
                dav_url,
                user,
                device,
            }),
            folder: folder.map(|(address, device)| FolderTarget { address, device }),
        };
        let json = target.to_json();
        prop_assert_eq!(Target::from_json(&json), Some(target.clone()));
        prop_assert_eq!(target.is_valid(), target.interval_minutes > 0);
    }

    #[test]
    fn target_from_json_always_normalises_arbitrary_values(
        root in ".*",
        state_dir in ".*",
        vault in ".*",
        ring_minutes in any::<i32>(),
        language in ".*",
        interval_minutes in any::<i32>(),
    ) {
        let mut obj = Object::new();
        obj.insert("root", root.as_str());
        obj.insert("stateDir", state_dir.as_str());
        obj.insert("vault", vault.as_str());
        obj.insert("ringMinutes", ring_minutes);
        obj.insert("language", language.as_str());
        obj.insert("intervalMinutes", interval_minutes);

        match Target::from_json(&obj) {
            None => {
                prop_assert!(root.is_empty() || state_dir.is_empty() || vault.is_empty());
            }
            Some(t) => {
                prop_assert!((1..=60).contains(&t.ring_minutes));
                prop_assert!(INTERVAL_CHOICES.contains(&t.interval_minutes));
                prop_assert!(matches!(t.language.as_str(), "en" | "pl" | "de"));
                prop_assert!(t.follow_outside_links);
                let serialized = to_json(&Value::Object(t.to_json()), JsonFormat::Compact);
                prop_assert!(serialized.contains("\"vault\""));
            }
        }
    }

    #[test]
    fn sanitize_account_id_never_contains_path_separators_or_dots(raw in "\\PC{0,80}") {
        let safe = sanitize_account_id(&raw);
        prop_assert!(!safe.contains('/'));
        prop_assert!(!safe.contains('\\'));
        prop_assert!(!safe.contains('.'));
        prop_assert!(!safe.contains('\0'));
        prop_assert!(safe.chars().all(|c| c == '-' || brulion_util::unicode::is_letter_or_number(c)));
    }

    #[test]
    fn automation_runner_never_panics_on_hostile_input(
        uri in "\\PC{0,120}",
        id in "\\PC{0,250}",
        root in "\\PC{0,80}",
        policy in "\\PC{0,20}",
    ) {
        let fs = Arc::new(MemFs::new());
        let clock = Arc::new(FixedClock::utc(K_AUTOMATION_NOW_UTC_MS));
        let mut runner = AutomationRunner::new("/data", fs, clock);

        let mut target = Object::new();
        target.insert("root", root.as_str());
        target.insert("policy", policy.as_str());
        let mut job = Object::new();
        job.insert("uri", uri.as_str());
        job.insert("id", id.as_str());
        job.insert("target", Value::Object(target));

        let result = runner.run(&job);
        prop_assert!(result.contains_key("ok"));
        prop_assert!(!result.value("ok").to_bool());
        prop_assert!(!result.value("error").to_qstring().is_empty());
    }
}
