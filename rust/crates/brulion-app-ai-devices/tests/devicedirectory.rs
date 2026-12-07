use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use brulion_acp::{DeviceKind, RemoteChat, RemoteDevice, RemoteDevices, Scopes};
use brulion_app_ai_devices::computerchats::Chat as HostChat;
use brulion_app_ai_devices::devicedirectory::{
    DeviceDirectory, DeviceDirectoryEvent, DirectoryHost, Heard, LIST_INTERVAL_MS, Offer,
    address_of, snapshots,
};
use brulion_app_ai_devices::devicethreads::DeviceSnapshot;
use brulion_app_ai_devices::testing::ManualHttp;
use brulion_host::Http;
use brulion_host::testing::FixedClock;
use brulion_qtjson::parse as parse_json;
use jiff::civil::DateTime;

#[test]
fn address_of_resolves_host_relayed_and_ignores_offers() {
    assert_eq!(address_of("http://biuro:8790#host"), "http://biuro:8790");
    assert_eq!(
        address_of("http://biuro:8790#dev_pixel"),
        "http://biuro:8790#device=dev_pixel"
    );
    assert_eq!(address_of("http://biuro:8790#offer"), "");
    assert_eq!(address_of("this"), "");
    assert_eq!(address_of("#host"), "");
}

#[test]
fn snapshots_deduplicates_relayed_devices_by_kind_and_name_keeping_newest() {
    let now = 1_795_435_200_000i64;
    let self_dev = DeviceSnapshot {
        id: "this".to_owned(),
        name: "Laptop".to_owned(),
        this_device: true,
        ..DeviceSnapshot::default()
    };
    let hosts = [
        DirectoryHost {
            url: "http://h1:8790".to_owned(),
            token: "t1".to_owned(),
            name: "H1".to_owned(),
            own: false,
        },
        DirectoryHost {
            url: "http://h2:8790".to_owned(),
            token: "t2".to_owned(),
            name: "H2".to_owned(),
            own: true, // own server is NOT listed as a separate host snapshot
        },
    ];
    let mut heard = HashMap::new();
    heard.insert(
        "http://h1:8790".to_owned(),
        Heard {
            reached: true,
            devices: true,
            app_runs: true,
            heard_at: Some(now),
            list: RemoteDevices {
                you: "dev_self".to_owned(),
                devices: vec![
                    RemoteDevice {
                        id: "host".to_owned(),
                        app: true,
                        ..RemoteDevice::default()
                    },
                    RemoteDevice {
                        id: "dev_self".to_owned(),
                        name: "Laptop".to_owned(),
                        ..RemoteDevice::default()
                    },
                    RemoteDevice {
                        id: "dev_phone_old".to_owned(),
                        name: "Pixel".to_owned(),
                        kind: DeviceKind::Phone,
                        last_seen: Some(now - 60_000),
                        active: true,
                        scopes: Scopes::ALL,
                        ..RemoteDevice::default()
                    },
                ],
            },
            chats: HashMap::new(),
        },
    );
    heard.insert(
        "http://h2:8790".to_owned(),
        Heard {
            reached: true,
            devices: true,
            app_runs: true,
            heard_at: Some(now),
            list: RemoteDevices {
                you: String::new(),
                devices: vec![RemoteDevice {
                    id: "dev_phone_new".to_owned(),
                    name: "Pixel".to_owned(),
                    kind: DeviceKind::Phone,
                    last_seen: Some(now - 5_000),
                    active: true,
                    scopes: Scopes::ALL,
                    ..RemoteDevice::default()
                }],
            },
            chats: HashMap::new(),
        },
    );
    let offers = [
        Offer {
            url: "http://h1:8790".to_owned(),
            name: "H1 dup".to_owned(),
        },
        Offer {
            url: "http://nowy:8790".to_owned(),
            name: "Nowy".to_owned(),
        },
    ];

    let snaps = snapshots(self_dev, &hosts, &heard, &[], &offers, now, &HashMap::new());
    let ids: Vec<&str> = snaps.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "this",
            "http://h1:8790#host",
            "http://h2:8790#dev_phone_new",
            "http://nowy:8790#offer",
        ]
    );
}

#[test]
fn polls_devices_persists_known_probes_tailnet_and_checks_another_in_use() {
    let http = Rc::new(ManualHttp::new());
    let now = 1_795_435_200_000i64;
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        now,
    ));

    let stored = Rc::new(RefCell::new(Vec::<u8>::new()));
    let stored_load = Rc::clone(&stored);
    let stored_save = Rc::clone(&stored);

    let mut dir = DeviceDirectory::new(
        Rc::clone(&http) as Rc<dyn Http>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    dir.set_this_device("Mój Laptop", DeviceKind::Computer);
    dir.set_storage(
        Some(Rc::new(move || stored_load.borrow().clone())),
        Some(Rc::new(move |bytes: &[u8]| {
            *stored_save.borrow_mut() = bytes.to_vec();
        })),
    );
    dir.set_hosts(vec![DirectoryHost {
        url: "http://biuro:8790".to_owned(),
        token: "tok".to_owned(),
        name: "Biuro".to_owned(),
        own: false,
    }]);
    dir.set_active(true);

    let req = http
        .take_method_matching("GET", "devices")
        .expect("GET devices");
    let body = parse_json(
        r#"{
            "you": "dev_me",
            "devices": [
                {"id": "host", "name": "Biuro", "kind": "computer", "app": true, "active": true},
                {"id": "dev_phone", "name": "Telefon Żółty", "kind": "phone", "active": true, "lastSeen": "2026-11-23T11:59:45.000Z", "lastActive": "2026-11-23T11:59:50.000Z", "scopes": ["see", "steer"]}
            ]
        }"#
        .as_bytes(),
    )
    .expect("json")
    .to_object();
    req.reply_json(200, &body);

    assert_eq!(
        dir.take_events(),
        vec![DeviceDirectoryEvent::RelayedChanged]
    );
    assert_eq!(dir.relayed().len(), 1);
    assert_eq!(dir.relayed()[0].url, "http://biuro:8790#device=dev_phone");
    assert!(dir.another_in_use(Some(now - 60_000)));
    assert!(!dir.another_in_use(Some(now)));
    assert!(!stored.borrow().is_empty());

    // Tailnet peer probe: 401 unauthorized adds offer; non-401 ignored.
    dir.set_tailnet_peers(vec![
        Offer {
            url: "http://dom.ts.net:8790".to_owned(),
            name: "Dom".to_owned(),
        },
        Offer {
            url: "http://other.ts.net:8790".to_owned(),
            name: "Other".to_owned(),
        },
    ]);
    let p1 = http.take_matching("dom.ts.net").expect("probe dom");
    p1.reply_error(401, "unauthorized", "need token");
    let p2 = http.take_matching("other.ts.net").expect("probe other");
    p2.reply_network_error("refused");

    dir.with_threads(|t| {
        let ids: Vec<String> = (0..t.row_count())
            .filter_map(|i| t.row(i))
            .map(|r| r.device_id)
            .collect();
        let id_strs: Vec<&str> = ids.iter().map(String::as_str).collect();
        assert!(id_strs.contains(&"http://dom.ts.net:8790#offer"));
        assert!(!id_strs.contains(&"http://other.ts.net:8790#offer"));
    });

    // Periodic timer triggers another GET devices.
    clock.advance(LIST_INTERVAL_MS as i64);
    dir.run_timers();
    assert!(http.take_method_matching("GET", "devices").is_some());

    // Sample preview mode populates devices and active threads.
    dir.show_sample(now);
    assert_eq!(dir.active_threads().len(), 2);

    // Reloading into a fresh directory restores known devices before any HTTP response.
    let mut dir2 = DeviceDirectory::new(
        Rc::clone(&http) as Rc<dyn Http>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    let stored_load2 = Rc::clone(&stored);
    dir2.set_storage(Some(Rc::new(move || stored_load2.borrow().clone())), None);
    dir2.set_host_chats(Some(Rc::new(|| {
        vec![HostChat {
            row: RemoteChat {
                path: "AI/test.md".to_owned(),
                name: "Test".to_owned(),
                state: "running".to_owned(),
                ..RemoteChat::default()
            },
            url: "http://biuro:8790".to_owned(),
            host: "Biuro".to_owned(),
        }]
    })));
    dir2.set_hosts(vec![DirectoryHost {
        url: "http://biuro:8790".to_owned(),
        token: "tok".to_owned(),
        name: "Biuro".to_owned(),
        own: false,
    }]);
    assert_eq!(dir2.relayed().len(), 1);
}
