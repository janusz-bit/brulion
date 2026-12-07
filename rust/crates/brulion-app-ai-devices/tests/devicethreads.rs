use brulion_acp::{DeviceKind, RemoteChat, RemoteChatPartner, Scope};
use brulion_app_ai_devices::devicethreads::{
    ActiveThreads, DeviceSnapshot, DeviceThreads, DeviceThreadsEvent, RowKind, device_rows,
};

fn chat(path: &str, state: &str, ended: &str) -> RemoteChat {
    RemoteChat {
        path: path.to_owned(),
        name: path.to_owned(),
        state: state.to_owned(),
        ended: ended.to_owned(),
        partner_name: "Claude Code".to_owned(),
        ..RemoteChat::default()
    }
}

#[test]
fn device_rows_orders_this_device_then_paired_by_recency_then_unpaired() {
    let devices = vec![
        DeviceSnapshot {
            id: "offer#offer".to_owned(),
            name: "Niesparowany".to_owned(),
            connection: "notPaired".to_owned(),
            last_active: Some(9_000),
            ..DeviceSnapshot::default()
        },
        DeviceSnapshot {
            id: "old#host".to_owned(),
            name: "Starszy".to_owned(),
            connection: "online".to_owned(),
            last_active: Some(1_000),
            chats: vec![
                chat("AI/ended-old.md", "idle", "2026-11-23T08:00:00Z"),
                chat("AI/running.md", "running", ""),
                chat("AI/ended-new.md", "idle", "2026-11-23T10:00:00Z"),
            ],
            ..DeviceSnapshot::default()
        },
        DeviceSnapshot {
            id: "this".to_owned(),
            name: "Ten komputer".to_owned(),
            this_device: true,
            connection: "online".to_owned(),
            last_active: Some(500),
            ..DeviceSnapshot::default()
        },
        DeviceSnapshot {
            id: "new#host".to_owned(),
            name: "Nowszy".to_owned(),
            connection: "online".to_owned(),
            last_active: Some(5_000),
            ..DeviceSnapshot::default()
        },
    ];

    let rows = device_rows(&devices);
    let device_order: Vec<&str> = rows
        .iter()
        .filter(|r| r.chat.is_none())
        .map(|r| devices[r.device].id.as_str())
        .collect();
    assert_eq!(
        device_order,
        vec!["this", "new#host", "old#host", "offer#offer"]
    );

    let old_chats: Vec<&str> = rows
        .iter()
        .filter(|r| devices[r.device].id == "old#host" && r.chat.is_some())
        .map(|r| devices[r.device].chats[r.chat.expect("chat")].path.as_str())
        .collect();
    assert_eq!(
        old_chats,
        vec!["AI/running.md", "AI/ended-new.md", "AI/ended-old.md"]
    );
}

#[test]
fn model_counts_roles_actions_and_active_filter() {
    let mut model = DeviceThreads::new();
    let mut asking = chat("AI/pytanie.md", "asking", "");
    asking.question = "Czy zapisać plik żółw.md?".to_owned();
    let mut failed = chat("AI/blad.md", "failed", "2026-11-23T09:00:00Z");
    failed.failure = "brak połączenia".to_owned();
    let mut code = chat("AI/kod.md", "queued", "");
    code.project = "brulion".to_owned();
    code.branch = "main".to_owned();
    code.changed = 3;

    model.set_devices(vec![
        DeviceSnapshot {
            id: "this".to_owned(),
            name: "Laptop".to_owned(),
            kind: DeviceKind::Computer,
            this_device: true,
            connection: "online".to_owned(),
            last_seen: Some(2_000),
            last_active: Some(2_000),
            chats: vec![code],
            ..DeviceSnapshot::default()
        },
        DeviceSnapshot {
            id: "http://biuro:8790#host".to_owned(),
            name: "Biuro".to_owned(),
            kind: DeviceKind::Computer,
            this_device: false,
            connection: "online".to_owned(),
            last_seen: Some(3_000),
            last_active: Some(3_000),
            scopes: Scope::See | Scope::Start,
            chats: vec![
                asking,
                failed,
                chat("AI/gotowe.md", "idle", "2026-11-23T08:00:00Z"),
            ],
            agents: vec![RemoteChatPartner {
                id: "acp:claude".to_owned(),
                name: "Claude Code".to_owned(),
                running: 1,
            }],
        },
        DeviceSnapshot {
            id: "http://nowy:8790#offer".to_owned(),
            name: "Nowy".to_owned(),
            connection: "notPaired".to_owned(),
            ..DeviceSnapshot::default()
        },
    ]);

    assert_eq!(model.running_count(), 1);
    assert_eq!(model.waiting_count(), 1);
    assert_eq!(model.other_devices(), 2);
    assert_eq!(model.elsewhere_running(), 0);
    assert_eq!(model.elsewhere_waiting(), 1);

    let events = model.take_events();
    assert!(events.contains(&DeviceThreadsEvent::ModelReset));
    assert!(events.contains(&DeviceThreadsEvent::CountsChanged));

    // Row 0: this device; Row 1: code thread; Row 2: Biuro device; Row 3: asking; Row 4: failed; Row 5: idle->ended; Row 6: offer.
    let r1 = model.row(1).expect("code row");
    assert_eq!(r1.row_kind, RowKind::Thread);
    assert_eq!(r1.thread_kind, "code");
    assert_eq!(r1.changed_files, 3);
    assert!(r1.can_steer && r1.can_start);

    let r2 = model.row(2).expect("biuro device row");
    assert_eq!(r2.row_kind, RowKind::Device);
    assert!(!r2.can_steer && r2.can_start);

    let r3 = model.row(3).expect("asking row");
    assert!(r3.waiting_for_you);
    assert_eq!(r3.status, "Czy zapisać plik żółw.md?");
    assert_eq!(r3.updated, Some(3_000));

    let r4 = model.row(4).expect("failed row");
    assert_eq!(r4.status, "brak połączenia");

    let r5 = model.row(5).expect("ended row");
    assert_eq!(r5.state, "ended");

    // ActiveThreads accepts only queued/running/asking threads (rows 1 and 3).
    assert_eq!(ActiveThreads::accepted_indices(&model), vec![1, 3]);
    assert_eq!(ActiveThreads::rows(&model).len(), 2);

    // Actions and guards.
    model.open(0); // device row ignored
    model.open(3);
    model.start(0, "acp:claude", "hello"); // thisDevice ignored
    model.start(2, "acp:claude", "   "); // blank ignored
    model.start(2, "acp:unknown", "hi"); // unknown partner ignored
    model.start(2, "acp:claude", "  Uruchom testy  ");
    model.pair(2); // paired ignored
    model.pair(6); // notPaired emitted

    assert_eq!(
        model.take_events(),
        vec![
            DeviceThreadsEvent::OpenRequested {
                device_id: "http://biuro:8790#host".to_owned(),
                path: "AI/pytanie.md".to_owned(),
            },
            DeviceThreadsEvent::StartRequested {
                device_id: "http://biuro:8790#host".to_owned(),
                partner: "acp:claude".to_owned(),
                text: "Uruchom testy".to_owned(),
            },
            DeviceThreadsEvent::PairRequested {
                device_id: "http://nowy:8790#offer".to_owned(),
            },
        ]
    );
}
