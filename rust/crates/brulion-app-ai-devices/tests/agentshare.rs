use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_ai_devices::agentshare::{
    AgentShare, AgentShareEvent, AgentShareHost, AppGrant, DEFAULT_PORT, HostOfferRow, Launch,
    OwnHost, SOCKET_VARIABLE, ServerState, TOKEN_VARIABLE, TailnetComputer, lan_address,
    offers_from, serve_arguments, tailnet_computers,
};
use brulion_app_ai_devices::testing::{
    FakeAgentsSource, FakeShareHost, as_agents_source, temp_test_dir,
};
use brulion_app_ai_devices::types::AgentConfig;
use brulion_host::testing::{FakeSpawner, FixedClock};
use brulion_host::{Exit, Output, Spawner};
use brulion_qt::HostAddress;
use brulion_qtjson::{Object, parse as parse_json};
use brulion_tailscale::{Peer, Status as TailscaleStatus};
use jiff::civil::DateTime;

#[test]
fn serve_arguments_modes_and_errors() {
    let base = Launch {
        root: "/notes/brulion".to_owned(),
        agents_file: "/data/agents.json".to_owned(),
        projects_file: "/data/projects.json".to_owned(),
        ..Launch::default()
    };

    // Automatic Tailscale with trust on.
    let ts = serve_arguments(&Launch {
        tailscale: true,
        trust: true,
        ..base.clone()
    })
    .expect("tailscale args");
    assert!(ts.contains(&"--tailscale".to_owned()));
    assert!(ts.contains(&"--projects".to_owned()));
    assert!(!ts.contains(&"--no-tailnet-trust".to_owned()));

    // Automatic Tailscale with trust off.
    let ts_no_trust = serve_arguments(&Launch {
        tailscale: true,
        trust: false,
        ..base.clone()
    })
    .expect("tailscale no trust");
    assert!(ts_no_trust.contains(&"--no-tailnet-trust".to_owned()));

    // Automatic LAN fallback.
    let lan = serve_arguments(&Launch {
        lan: "192.168.1.10".to_owned(),
        ..base.clone()
    })
    .expect("lan args");
    assert!(lan.contains(&"--listen".to_owned()));
    assert!(lan.contains(&"192.168.1.10".to_owned()));
    assert!(lan.contains(&"--allow-http".to_owned()));
    assert!(lan.contains(&"http://192.168.1.10:8790".to_owned()));

    // No network at all.
    let err = serve_arguments(&base).expect_err("no network");
    assert!(err.contains("no address"));

    // Typed HTTPS tailnet -> --tailscale-serve.
    let ts_https = serve_arguments(&Launch {
        address: "https://nixos.tail1ea20e.ts.net".to_owned(),
        ..base.clone()
    })
    .expect("ts https");
    assert!(ts_https.contains(&"--tailscale-serve".to_owned()));
    assert!(ts_https.contains(&"https://nixos.tail1ea20e.ts.net".to_owned()));

    // Typed HTTP tailnet with custom port -> --tailscale --port 9000.
    let ts_http = serve_arguments(&Launch {
        address: "nixos.tail1ea20e.ts.net:9000".to_owned(),
        ..base.clone()
    })
    .expect("ts http");
    assert!(ts_http.contains(&"--tailscale".to_owned()));
    assert!(ts_http.contains(&"9000".to_owned()));

    // Typed HTTPS reverse proxy -> listens on loopback.
    let proxy = serve_arguments(&Launch {
        address: "https://agents.example.com".to_owned(),
        ..base.clone()
    })
    .expect("https proxy");
    assert!(proxy.contains(&"127.0.0.1".to_owned()));
    assert!(!proxy.contains(&"--allow-http".to_owned()));

    // Typed loopback HTTP -> no --allow-http needed.
    let loopback = serve_arguments(&Launch {
        address: "http://127.0.0.1:9999".to_owned(),
        ..base.clone()
    })
    .expect("loopback");
    assert!(!loopback.contains(&"--allow-http".to_owned()));
    assert!(loopback.contains(&"9999".to_owned()));

    // Typed plain hostname over HTTP -> refused.
    assert!(
        serve_arguments(&Launch {
            address: "http://agents.example.com".to_owned(),
            ..base.clone()
        })
        .is_err()
    );
}

#[test]
fn lan_address_prefers_private_ipv4_and_skips_tailnet_and_link_local() {
    let addrs = vec![
        HostAddress::parse("::1"),
        HostAddress::parse("127.0.0.1"),
        HostAddress::parse("169.254.10.20"),
        HostAddress::parse("100.80.1.2"),
        HostAddress::parse("203.0.113.5"),
        HostAddress::parse("192.168.1.42"),
    ];
    assert_eq!(lan_address(&addrs), "192.168.1.42");

    // Falls back to public IPv4 when no private address exists.
    let public_only = vec![
        HostAddress::parse("127.0.0.1"),
        HostAddress::parse("100.64.0.1"),
        HostAddress::parse("203.0.113.5"),
    ];
    assert_eq!(lan_address(&public_only), "203.0.113.5");

    // Empty when only loopback / IPv6 / link-local / tailnet.
    let none = vec![
        HostAddress::parse("::1"),
        HostAddress::parse("169.254.1.1"),
        HostAddress::parse("100.100.100.100"),
    ];
    assert_eq!(lan_address(&none), "");
}

#[test]
fn tailnet_computers_and_offers_from_filter_correctly() {
    let status = TailscaleStatus {
        backend_state: "Running".to_owned(),
        user_id: 42,
        peers: vec![
            Peer {
                dns_name: "biuro.tail1ea20e.ts.net".to_owned(),
                host_name: "Biuro Łucji".to_owned(),
                os: "linux".to_owned(),
                online: true,
                user_id: 42,
            },
            Peer {
                dns_name: "pixel.tail1ea20e.ts.net".to_owned(),
                host_name: "Pixel".to_owned(),
                os: "android".to_owned(),
                online: true,
                user_id: 42,
            },
            Peer {
                dns_name: "offline.tail1ea20e.ts.net".to_owned(),
                host_name: "Offline".to_owned(),
                os: "linux".to_owned(),
                online: false,
                user_id: 42,
            },
            Peer {
                dns_name: "other.tail1ea20e.ts.net".to_owned(),
                host_name: "Other".to_owned(),
                os: "linux".to_owned(),
                online: true,
                user_id: 99,
            },
            Peer {
                dns_name: "bez-nazwy.tail1ea20e.ts.net".to_owned(),
                host_name: String::new(),
                os: "windows".to_owned(),
                online: true,
                user_id: 42,
            },
        ],
        ..TailscaleStatus::default()
    };
    let comps = tailnet_computers(&status, DEFAULT_PORT);
    assert_eq!(
        comps,
        vec![
            TailnetComputer {
                url: "http://biuro.tail1ea20e.ts.net:8790".to_owned(),
                name: "Biuro Łucji".to_owned(),
            },
            TailnetComputer {
                url: "http://bez-nazwy.tail1ea20e.ts.net:8790".to_owned(),
                name: "bez-nazwy".to_owned(),
            },
        ]
    );

    let cfg = parse_json(
        br#"{
            "agentHosts": [
                {"url": "http://own.tail1ea20e.ts.net:8790", "host": "Laptop", "agents": [{"id": "claude", "name": "Claude"}]},
                {"url": "http://biuro.tail1ea20e.ts.net:8790", "host": "Biuro", "agents": [
                    {"id": "claude", "name": "Claude Code"},
                    {"id": "codex", "name": "Codex"}
                ]}
            ]
        }"#,
    )
    .expect("json")
    .to_object();
    let added = vec![(
        "http://biuro.tail1ea20e.ts.net:8790".to_owned(),
        "claude".to_owned(),
    )];
    let offers = offers_from(&cfg, "", "laptop", &added);
    assert_eq!(
        offers,
        vec![HostOfferRow {
            url: "http://biuro.tail1ea20e.ts.net:8790".to_owned(),
            host: "Biuro".to_owned(),
            agent: "codex".to_owned(),
            name: "Codex".to_owned(),
        }]
    );
}

#[test]
fn share_lifecycle_grants_offers_and_cli_commands() {
    let dir = temp_test_dir("agentshare");
    let host = Rc::new(FakeShareHost::new(dir.to_string_lossy()));
    *host.vault_root.borrow_mut() = Some(dir.join("vault").to_string_lossy().into_owned());
    *host.vault_config.borrow_mut() = Some("{}".to_owned());
    *host.tailscale_answer.borrow_mut() = Some((
        Some(TailscaleStatus {
            backend_state: "Running".to_owned(),
            dns_name: "nixos.tail1ea20e.ts.net".to_owned(),
            addresses: vec![HostAddress::parse("100.64.0.5")],
            ..TailscaleStatus::default()
        }),
        String::new(),
    ));

    let agents = Rc::new(FakeAgentsSource::new(vec![AgentConfig {
        id: "claude".to_owned(),
        name: "Claude Code".to_owned(),
        command: "claude".to_owned(),
        tools: true,
        ..AgentConfig::default()
    }]));

    let spawner = Rc::new(FakeSpawner::new(|cmd| {
        let joined = cmd.args.join(" ");
        let body = if joined.contains("acp pair") {
            r#"{"ok":true,"result":{"code":"ABCD-EFGH","link":"brulion://pair?code=ABCDEFGH","expires":"2026-11-23T12:15:00Z"}}"#
        } else if joined.contains("acp clients") {
            r#"{"ok":true,"result":{"devices":[{"id":"dev_1","name":"Telefon Żanety","lastUsed":"2026-11-23T11:00:00Z","scopes":["see","steer"]}]}}"#
        } else {
            r#"{"ok":true}"#
        };
        Output {
            exit: Exit::Code(0),
            stdout: body.as_bytes().to_vec(),
            stderr: Vec::new(),
        }
    }));

    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        1_795_435_200_000,
    ));

    let mut share = AgentShare::new(
        Rc::clone(&host) as Rc<dyn AgentShareHost>,
        as_agents_source(&agents),
        Rc::clone(&spawner) as Rc<dyn Spawner>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    share.set_command(vec!["/usr/bin/brulion-cli".to_owned()]);
    assert!(share.available());
    assert_eq!(share.state(), "off");

    let revoked = Rc::new(RefCell::new(Vec::<String>::new()));
    let revoked_cb = Rc::clone(&revoked);
    share.set_app_grants(
        Some(Rc::new(|| AppGrant {
            socket: "/tmp/brulion.sock".to_owned(),
            token: "grant-tok-1".to_owned(),
        })),
        Some(Rc::new(move |t: &str| {
            revoked_cb.borrow_mut().push(t.to_owned());
        })),
    );

    // Turning on before notebook is set -> waiting("notebook").
    share.set_settings(true, "", true);
    clock.advance(400);
    share.run_timers();
    assert_eq!(share.state(), "notebook");

    // Set shareable notebook -> detects tailscale -> starts server with grant env.
    share.set_notebook(&dir.join("vault").to_string_lossy(), true);
    clock.advance(400);
    share.run_timers();
    host.flush_tailscale();
    assert_eq!(share.state(), "starting");
    assert_eq!(
        share.automatic_address(),
        "http://nixos.tail1ea20e.ts.net:8790"
    );
    assert_eq!(share.app_token(), "grant-tok-1");
    let launch = host.launches.borrow().last().cloned().expect("launched");
    assert!(
        launch
            .env
            .iter()
            .any(|(k, v)| k == SOCKET_VARIABLE && v.as_deref() == Some("/tmp/brulion.sock"))
    );
    assert!(
        launch
            .env
            .iter()
            .any(|(k, v)| k == TOKEN_VARIABLE && v.as_deref() == Some("grant-tok-1"))
    );

    // Server announces running in tailnet -> writes offer in vault config & counts devices.
    *host.server_state.borrow_mut() = ServerState::Running;
    let announced = parse_json(
        br#"{"url":"http://nixos.tail1ea20e.ts.net:8790","tailnet":{"trust":true,"login":"ola@github"}}"#,
    )
    .expect("json")
    .to_object();
    share.on_server_announced(&announced);
    assert_eq!(share.state(), "running");
    assert!(share.tailnet());
    assert_eq!(share.owner(), "ola@github");
    assert!(!share.unencrypted());
    assert_ne!(share.own_host(), OwnHost::default());
    assert!(
        host.vault_config
            .borrow()
            .as_deref()
            .unwrap_or("")
            .contains("agentHosts")
    );

    // CLI clients output updates devices + paired_devices.
    spawner.run_pending();
    share.poll_cli();
    assert_eq!(share.devices(), 1);
    assert_eq!(share.paired_devices().len(), 1);
    assert_eq!(share.paired_devices()[0].name, "Telefon Żanety");

    // Pairing code flow.
    share.new_pairing();
    assert!(share.pairing());
    spawner.run_pending();
    share.poll_cli();
    assert!(!share.pairing());
    assert_eq!(share.pair_code(), "ABCD-EFGH");
    assert_eq!(share.pair_expires(), "12:15");
    share.close_pairing();
    assert_eq!(share.pair_code(), "");

    // Grant & unpairAll.
    share.set_device_scope("dev_1", "start", true);
    spawner.run_pending();
    share.poll_cli();
    share.unpair_all();
    spawner.run_pending();
    share.poll_cli();
    let events = share.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        AgentShareEvent::Message { kind, .. } if kind == "success"
    )));

    // Turning off removes offer and revokes app grant.
    share.set_settings(false, "", true);
    clock.advance(400);
    share.run_timers();
    *host.server_state.borrow_mut() = ServerState::Stopped;
    share.on_server_state_changed();
    assert_eq!(share.state(), "off");
    assert_eq!(revoked.borrow().as_slice(), &["grant-tok-1".to_owned()]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn server_announced_non_tailnet_marks_unencrypted() {
    let dir = temp_test_dir("agentshare-lan");
    let host = Rc::new(FakeShareHost::new(dir.to_string_lossy()));
    let agents = Rc::new(FakeAgentsSource::new(Vec::new()));
    let spawner = Rc::new(FakeSpawner::new(|_| Output {
        exit: Exit::Code(0),
        stdout: b"{}".to_vec(),
        stderr: Vec::new(),
    }));
    let clock = Arc::new(FixedClock::new(
        DateTime::constant(2026, 11, 23, 12, 0, 0, 0),
        0,
    ));
    let mut share = AgentShare::new(
        Rc::clone(&host) as Rc<dyn AgentShareHost>,
        as_agents_source(&agents),
        Rc::clone(&spawner) as Rc<dyn Spawner>,
        Arc::clone(&clock) as Arc<dyn brulion_host::Clock>,
    );
    share.set_command(vec!["brulion-cli".to_owned()]);
    *host.server_state.borrow_mut() = ServerState::Running;
    share.set_settings(true, "192.168.1.10", true);
    let mut obj = Object::new();
    obj.insert("url", "http://192.168.1.10:8790");
    share.on_server_announced(&obj);
    assert!(share.unencrypted());
    assert!(share.status().contains("not encrypted"));

    let _ = std::fs::remove_dir_all(&dir);
}
