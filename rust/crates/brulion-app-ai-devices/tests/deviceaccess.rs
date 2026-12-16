use std::collections::BTreeMap;

use brulion_acp::{DeviceKind, Scope, Scopes};
use brulion_app_ai_devices::deviceaccess::{
    PairedClient, allow_for, allow_from_json, allow_json, allowed_access, paired_access, with_scope,
};
use brulion_app_ai_devices::devicethreads::DeviceSnapshot;
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

#[test]
fn paired_access_enriches_from_known_snapshots() {
    let paired = [
        PairedClient {
            id: "dev_tel".to_owned(),
            name: "Telefon Łucji".to_owned(),
            scopes: vec!["see".to_owned(), "steer".to_owned()],
        },
        PairedClient {
            id: String::new(),
            name: "Empty id ignored".to_owned(),
            scopes: vec!["see".to_owned()],
        },
        PairedClient {
            id: "dev_unknown".to_owned(),
            name: "Nieznany".to_owned(),
            scopes: vec!["bogus".to_owned()],
        },
    ];
    let known = [
        DeviceSnapshot {
            id: "this".to_owned(),
            this_device: true,
            kind: DeviceKind::Computer,
            connection: "online".to_owned(),
            ..DeviceSnapshot::default()
        },
        DeviceSnapshot {
            id: "http://host:8790#dev_tel".to_owned(),
            this_device: false,
            kind: DeviceKind::Phone,
            connection: "asleep".to_owned(),
            ..DeviceSnapshot::default()
        },
    ];

    let rows = paired_access(&paired, &known);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].key, "dev_tel");
    assert_eq!(rows[0].kind, DeviceKind::Phone);
    assert_eq!(rows[0].connection, "asleep");
    assert!(rows[0].can_see());
    assert!(rows[0].can_steer());
    assert!(!rows[0].can_start());
    assert!(rows[0].unpairs);

    assert_eq!(rows[1].key, "dev_unknown");
    assert_eq!(rows[1].scopes, Scopes::NONE);
    assert_eq!(rows[1].connection, "");
}

#[test]
fn allowed_access_and_with_scope_and_allow_for() {
    let devices = [
        DeviceSnapshot {
            id: "this".to_owned(),
            this_device: true,
            connection: "online".to_owned(),
            ..DeviceSnapshot::default()
        },
        DeviceSnapshot {
            id: "http://biuro:8790#offer".to_owned(),
            connection: "notPaired".to_owned(),
            ..DeviceSnapshot::default()
        },
        DeviceSnapshot {
            id: "http://dom:8790#host".to_owned(),
            name: "Domowy".to_owned(),
            kind: DeviceKind::Computer,
            connection: "online".to_owned(),
            ..DeviceSnapshot::default()
        },
        DeviceSnapshot {
            id: "http://dom:8790#dev_tab".to_owned(),
            name: "Tablet".to_owned(),
            kind: DeviceKind::Browser,
            connection: "offline".to_owned(),
            ..DeviceSnapshot::default()
        },
    ];

    let mut allow = BTreeMap::new();
    allow.insert("*".to_owned(), Scopes::of(Scope::See));
    allow.insert("http://dom:8790#host".to_owned(), Scope::See | Scope::Steer);

    let rows = allowed_access(&devices, &allow);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].key, "http://dom:8790#host");
    assert!(rows[0].can_see() && rows[0].can_steer() && !rows[0].can_start());
    assert!(!rows[0].unpairs);
    assert_eq!(rows[1].key, "http://dom:8790#dev_tab");
    assert!(rows[1].can_see() && !rows[1].can_steer() && !rows[1].can_start());

    let updated = with_scope(allow, "http://dom:8790#dev_tab", Scope::Start, true);
    let dev_scopes = updated["http://dom:8790#dev_tab"];
    assert!(dev_scopes.contains(Scope::See));
    assert!(dev_scopes.contains(Scope::Start));
    assert!(!dev_scopes.contains(Scope::Steer));

    let cleared = with_scope(updated.clone(), "http://dom:8790#host", Scope::Steer, false);
    assert_eq!(cleared["http://dom:8790#host"], Scopes::of(Scope::See));

    let per_host = allow_for(&updated, "http://dom:8790");
    assert_eq!(per_host.len(), 3);
    assert_eq!(per_host["*"], Scopes::of(Scope::See));
    assert_eq!(per_host["host"], Scope::See | Scope::Steer);
    assert_eq!(per_host["dev_tab"], Scope::See | Scope::Start);
}

#[test]
fn allow_json_round_trip_skips_empty_keys_and_fails_closed() {
    let mut allow = BTreeMap::new();
    allow.insert("*".to_owned(), Scopes::ALL);
    allow.insert("http://komp:8790#dev_1".to_owned(), Scopes::of(Scope::See));
    allow.insert("http://komp:8790#dev_2".to_owned(), Scopes::NONE);

    let mut json = allow_json(&allow);
    assert_eq!(allow_from_json(&json), allow);

    // An empty key is dropped; a key whose scope names are all unknown stays, with no scopes
    // (it fails closed instead of falling back to "*").
    json.insert("", Value::Array(vec![Value::from("see")]));
    json.insert("bad", Value::Array(vec![Value::from("fly")]));
    let back = allow_from_json(&json);
    assert!(!back.contains_key(""));
    assert_eq!(back.get("bad"), Some(&Scopes::NONE));
    assert_eq!(back.len(), 4);

    let empty = Object::new();
    assert!(allow_from_json(&empty).is_empty());
}

fn phone(id: &str) -> DeviceSnapshot {
    DeviceSnapshot {
        id: id.to_owned(),
        name: "Telefon".to_owned(),
        kind: DeviceKind::Phone,
        connection: "online".to_owned(),
        ..DeviceSnapshot::default()
    }
}

fn object_of(json: &str) -> Object {
    parse(json.as_bytes())
        .expect("test JSON parses")
        .as_object()
        .expect("test JSON is an object")
        .clone()
}

/// The scopes `allowed_access` gives the device `id` under the allow-list stored as `json`.
fn scopes_for(json: &str, id: &str) -> Scopes {
    let allow = allow_from_json(&object_of(json));
    let rows = allowed_access(&[phone(id)], &allow);
    assert_eq!(rows.len(), 1);
    rows[0].scopes
}

const ALL_WILDCARD: &str = r#""*": ["see", "steer", "start"]"#;

#[test]
fn unknown_scope_names_are_ignored_per_name_and_never_widen() {
    let id = "https://h#phone";
    for json in [
        r#"{"https://h#phone": ["see", "future"]}"#.to_owned(),
        format!(r#"{{{ALL_WILDCARD}, "https://h#phone": ["see", "future"]}}"#),
        format!(r#"{{{ALL_WILDCARD}, "https://h#phone": ["future", "see", "see"]}}"#),
    ] {
        assert_eq!(scopes_for(&json, id), Scopes::of(Scope::See), "{json}");
        let allow = allow_from_json(&object_of(&json));
        assert_eq!(allow.get(id), Some(&Scopes::of(Scope::See)), "{json}");
    }
}

#[test]
fn only_unknown_scope_names_fail_closed() {
    let id = "https://h#phone";
    for json in [
        r#"{"https://h#phone": ["future_only"]}"#.to_owned(),
        format!(r#"{{{ALL_WILDCARD}, "https://h#phone": ["future_only"]}}"#),
        // Names are exact: case and whitespace variants are unknown, not "see".
        format!(r#"{{{ALL_WILDCARD}, "https://h#phone": ["SEE", " see", "see ", "Steer", ""]}}"#),
    ] {
        assert_eq!(scopes_for(&json, id), Scopes::NONE, "{json}");
    }
}

#[test]
fn malformed_device_entries_fail_closed() {
    let id = "https://h#phone";
    for value in [
        r#""invalid""#,
        "123",
        "null",
        "true",
        r#"{"see": true}"#,
        r#"[42]"#,
        r#"[null, {"see": 1}, ["see"]]"#,
    ] {
        for wildcard in ["", ALL_WILDCARD] {
            let sep = if wildcard.is_empty() { "" } else { ", " };
            let json = format!(r#"{{{wildcard}{sep}"https://h#phone": {value}}}"#);
            assert_eq!(scopes_for(&json, id), Scopes::NONE, "{json}");
        }
    }
    // Non-string items are ignored per item; the valid names beside them stay.
    let json = format!(r#"{{{ALL_WILDCARD}, "https://h#phone": ["see", 42, null, "steer"]}}"#);
    assert_eq!(scopes_for(&json, id), Scope::See | Scope::Steer);
}

#[test]
fn wildcard_with_unknown_names_keeps_known_ones() {
    let allow = allow_from_json(&object_of(r#"{"*": ["see", "future"]}"#));
    assert_eq!(allow.get("*"), Some(&Scopes::of(Scope::See)));
    assert_eq!(
        scopes_for(r#"{"*": ["see", "future"]}"#, "https://h#phone"),
        Scopes::of(Scope::See)
    );
    assert_eq!(
        scopes_for(r#"{"*": ["future"]}"#, "https://h#phone"),
        Scopes::NONE
    );
    assert_eq!(
        scopes_for(r#"{"*": "everything"}"#, "https://h#phone"),
        Scopes::NONE
    );

    // Toggling a scope on a device absent from the list starts from the narrowed wildcard.
    let updated = with_scope(allow, "https://h#phone", Scope::Steer, true);
    assert_eq!(updated["https://h#phone"], Scope::See | Scope::Steer);
    assert_eq!(
        allow_for(&updated, "https://h")["*"],
        Scopes::of(Scope::See)
    );
}

#[test]
fn with_scope_on_a_fail_closed_entry_starts_from_none() {
    let json = format!(r#"{{{ALL_WILDCARD}, "https://h#phone": ["future_only"]}}"#);
    let allow = allow_from_json(&object_of(&json));
    let updated = with_scope(allow, "https://h#phone", Scope::See, true);
    assert_eq!(updated["https://h#phone"], Scopes::of(Scope::See));
}

#[test]
fn polish_device_ids_round_trip_and_fail_closed() {
    let id = "https://h#telefon-zażółć-ąćęłńóśźż";
    let mut allow = BTreeMap::new();
    allow.insert("*".to_owned(), Scopes::ALL);
    allow.insert(id.to_owned(), Scope::See | Scope::Start);
    let text = to_json(&Value::Object(allow_json(&allow)), JsonFormat::Compact);
    assert!(text.contains("telefon-zażółć-ąćęłńóśźż"));
    assert_eq!(allow_from_json(&object_of(&text)), allow);
    assert_eq!(scopes_for(&text, id), Scope::See | Scope::Start);

    let json = format!(r#"{{{ALL_WILDCARD}, "{id}": ["przyszłość", "żółw"]}}"#);
    assert_eq!(scopes_for(&json, id), Scopes::NONE);
    let json = format!(r#"{{{ALL_WILDCARD}, "{id}": ["start", "przyszłość"]}}"#);
    assert_eq!(scopes_for(&json, id), Scopes::of(Scope::Start));
}

#[test]
fn valid_entries_and_absent_devices_keep_their_behaviour() {
    let id = "https://h#phone";
    assert_eq!(scopes_for(r#"{"https://h#phone": []}"#, id), Scopes::NONE);
    assert_eq!(
        scopes_for(&format!(r#"{{{ALL_WILDCARD}, "https://h#phone": []}}"#), id),
        Scopes::NONE
    );
    assert_eq!(
        scopes_for(r#"{"https://h#phone": ["steer", "start"]}"#, id),
        Scope::Steer | Scope::Start
    );
    // A device genuinely absent from the list follows "*", and with no "*" everything.
    assert_eq!(scopes_for(r#"{"*": ["see"]}"#, id), Scopes::of(Scope::See));
    assert_eq!(scopes_for(r#"{"*": []}"#, id), Scopes::NONE);
    assert_eq!(
        scopes_for(r#"{"https://h#other": ["see"]}"#, id),
        Scopes::ALL
    );
    assert_eq!(scopes_for("{}", id), Scopes::ALL);
}
