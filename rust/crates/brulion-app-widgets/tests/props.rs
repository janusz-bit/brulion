//! Property tests for `brulion-app-widgets`.

use brulion_app_widgets::{
    WidgetAction, WidgetActionKind, empty_snapshot, locked_snapshot, snapshot_to_json_indented,
    widget_action_block, widget_action_from_json, widget_action_to_json, widget_actions,
};
use brulion_qtjson::{Value, parse};
use jiff::civil::{Date, Time, date, time};
use proptest::prelude::*;

fn arb_date() -> impl Strategy<Value = Option<Date>> {
    prop_oneof![
        Just(None),
        (2020i16..=2035, 1i8..=12, 1i8..=28).prop_map(|(y, m, d)| Some(date(y, m, d))),
    ]
}

fn arb_time() -> impl Strategy<Value = Option<Time>> {
    prop_oneof![
        Just(None),
        (0i8..24, 0i8..60).prop_map(|(h, m)| Some(time(h, m, 0, 0))),
    ]
}

proptest! {
    #[test]
    fn widget_action_json_round_trip(
        id in "[a-zA-Z0-9_-]{1,16}",
        is_note in any::<bool>(),
        text in "[a-zA-Z0-9 ąćęłńóśźż\\n]{0,60}",
        date_opt in arb_date(),
        time_opt in arb_time(),
        alarm_raw in any::<bool>(),
        vault in "[a-z0-9-]{0,12}",
        added in "[0-9T:-]{0,16}",
    ) {
        // Normalize invariants enforced by widget_action_from_json:
        // time requires date; alarm requires time.
        let time_eff = if date_opt.is_some() { time_opt } else { None };
        let alarm_eff = alarm_raw && time_eff.is_some();
        let action = WidgetAction {
            id,
            kind: if is_note { WidgetActionKind::Note } else { WidgetActionKind::Task },
            text,
            date: date_opt,
            time: time_eff,
            alarm: alarm_eff,
            vault,
            added,
        };
        let json = widget_action_to_json(&action);
        let parsed = widget_action_from_json(&json).expect("round-trips");
        prop_assert_eq!(&parsed, &action);
        prop_assert_eq!(widget_action_block(&parsed), widget_action_block(&action));
    }

    #[test]
    fn widget_actions_deduplicates_by_id(
        ids in prop::collection::vec("[a-e]{1,2}", 0..20),
    ) {
        let array: Vec<Value> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let a = WidgetAction {
                    id: id.clone(),
                    kind: WidgetActionKind::Task,
                    text: format!("Zadanie {i}"),
                    ..WidgetAction::default()
                };
                Value::Object(widget_action_to_json(&a))
            })
            .collect();
        let parsed = widget_actions(&array);
        let mut seen = std::collections::HashSet::new();
        for a in &parsed {
            prop_assert!(seen.insert(a.id.clone()));
        }
        let expected_unique: std::collections::HashSet<&String> = ids.iter().collect();
        prop_assert_eq!(parsed.len(), expected_unique.len());
    }

    #[test]
    fn empty_and_locked_snapshots_parse_cleanly(
        y in 2020i16..=2035,
        m in 1i8..=12,
        d in 1i8..=28,
        h in 0i8..24,
        min in 0i8..60,
        locale in prop_oneof!["pl", "en", "de", "xx", ""],
    ) {
        let now = date(y, m, d).at(h, min, 0, 0);
        let empty = empty_snapshot(now, &locale);
        let json = snapshot_to_json_indented(&empty);
        let reparsed = parse(json.as_bytes()).expect("valid JSON");
        prop_assert_eq!(reparsed.as_object(), Some(&empty));

        let locked = locked_snapshot(&empty);
        prop_assert!(locked.value("locked").to_bool());
        prop_assert!(locked.value("tasks").is_undefined());
        prop_assert!(locked.value("calendar").is_undefined());
        prop_assert!(locked.value("notes").is_undefined());
        let locked_json = snapshot_to_json_indented(&locked);
        prop_assert!(parse(locked_json.as_bytes()).is_ok());
    }
}
