use std::collections::BTreeMap;

use brulion_acp::{DeviceKind, Scope, Scopes};
use brulion_app_ai_devices::deviceaccess::{
    PairedClient, allow_for, allow_from_json, allow_json, allowed_access, paired_access, with_scope,
};
use brulion_app_ai_devices::devicethreads::DeviceSnapshot;
use brulion_qtjson::{Object, Value};

#[test]
fn paired_access_enriches_from_known_snapshots() {
    let paired = vec![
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
    let known = vec![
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
    let devices = vec![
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

    let updated = with_scope(allow.clone(), "http://dom:8790#dev_tab", Scope::Start, true);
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
fn allow_json_round_trip_and_invalid_entries_skipped() {
    let mut allow = BTreeMap::new();
    allow.insert("*".to_owned(), Scopes::ALL);
    allow.insert("http://komp:8790#dev_1".to_owned(), Scopes::of(Scope::See));
    allow.insert("http://komp:8790#dev_2".to_owned(), Scopes::NONE);

    let mut json = allow_json(&allow);
    assert_eq!(allow_from_json(&json), allow);

    // Invalid scope name or empty key is dropped.
    json.insert("", Value::Array(vec![Value::from("see")]));
    json.insert("bad", Value::Array(vec![Value::from("fly")]));
    let back = allow_from_json(&json);
    assert!(!back.contains_key(""));
    assert!(!back.contains_key("bad"));
    assert_eq!(back.len(), 3);

    let empty = Object::new();
    assert!(allow_from_json(&empty).is_empty());
}
