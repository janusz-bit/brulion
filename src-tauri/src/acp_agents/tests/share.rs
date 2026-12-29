use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;

use brulion_acp::{hostoffer, remote};
use brulion_qtjson::{Object as QtObject, Value as QtValue};
use brulion_tailscale::{Status as TailscaleStatus, parse_status};
use tauri::Manager;

#[cfg(unix)]
use crate::acp_agents::commands::{acp_agents_manage, acp_discover_agents};
use crate::acp_agents::commands::{
    acp_devices_manage, exchange_remote_pairing_code, execute_acp_devices_manage,
};
use crate::acp_agents::current_utc_ms;
#[cfg(unix)]
use crate::acp_agents::discovery::discover_agents_in_dirs;
use crate::acp_agents::dto::AcpAgentInfoDto;
use crate::acp_agents::runtime::AcpAgentsRuntime;
use crate::acp_agents::share::{
    acp_share_configure, acp_share_status, build_acp_share_grant_args, build_acp_share_serve_args,
    build_share_status_with, build_share_status_with_explicit, generate_pairing_code_8,
    join_share_command, load_share_clients_from_file, normalize_share_scopes,
    persist_pairing_code_to_file, publish_share_host_offer_to_vault, select_share_agents,
    update_device_scopes_in_file,
};
#[cfg(unix)]
use crate::acp_agents::share::{acp_share_start, acp_share_stop};
use crate::acp_agents::tailscale::{
    ISOLATED_PROFILE_ENV, NO_TAILSCALE_PROBE_ENV, host_tailscale_probe_disabled_in_env,
    inspect_offer_input, read_notebook_host_offers, tailscale_status_to_dto,
};
use crate::backend::AppBackend;
#[cfg(unix)]
use crate::paths::PersistedAcpAgentConfig;
use crate::paths::{PersistedAcpDevice, PersistedAcpState, save_acp_state};

#[test]
fn acp_share_args_csprng_pairing_state_and_scope_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let state_file = dir.path().join("acp-remote.json");

    // 1. Trust tailnet enabled -> MUST NOT emit non-existent `--trust-tailnet`.
    let args_trusted = build_acp_share_serve_args(
        8790,
        &state_file,
        Some("/vault"),
        true,
        true,
        Path::new("/app data/agent-share/agents.json"),
    );
    assert!(!args_trusted.iter().any(|a| a == "--trust-tailnet"));
    // It ends with the app that holds its input.
    assert!(args_trusted.iter().any(|a| a == "--stop-on-eof"));
    assert!(!args_trusted.iter().any(|a| a == "--no-tailnet-trust"));
    assert!(
        args_trusted
            .windows(2)
            .any(|w| w == ["--agents", "/app data/agent-share/agents.json"])
    );
    assert!(!args_trusted.iter().any(|a| a == "--agent"));

    // 2. Trust tailnet disabled -> MUST pass `--no-tailnet-trust`.
    let args_untrusted = build_acp_share_serve_args(
        8790,
        &state_file,
        None,
        false,
        false,
        Path::new("/agents.json"),
    );
    assert!(args_untrusted.iter().any(|a| a == "--no-tailnet-trust"));
    assert!(!args_untrusted.iter().any(|a| a == "--trust-tailnet"));

    // 3. CSPRNG pairing code format + persistence into acp-remote.json matching host.rs hash.
    let code1 = generate_pairing_code_8();
    let code2 = generate_pairing_code_8();
    assert_eq!(code1.len(), 9);
    assert_eq!(&code1[4..5], "-");
    assert_ne!(code1, code2);
    let exp = current_utc_ms() + 600_000;
    persist_pairing_code_to_file(&state_file, &code1, exp).unwrap();
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&state_file).unwrap()).unwrap();
    assert_eq!(saved["format"], "brulion-acp-host");
    let raw_code = remote::normalize_pairing_code(&code1);
    assert_eq!(
        saved["pairing"]["hash"],
        brulion_crypto::sha256_hex(raw_code.as_bytes())
    );

    // 4. Loading paired clients from acp-remote.json and positional scope grant args.
    let populated = serde_json::json!({
        "format": "brulion-acp-host",
        "version": 1,
        "devices": [{
            "id": "dev_phone",
            "name": "Pixel",
            "tokenHash": "a".repeat(64),
            "lastUsed": "2026-12-13T10:00:00Z",
            "scopes": ["see", "steer"]
        }]
    });
    fs::write(&state_file, populated.to_string()).unwrap();
    let clients = load_share_clients_from_file(&state_file);
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].id, "dev_phone");
    assert_eq!(clients[0].scopes, vec!["see", "steer"]);

    // Scope normalization accepts CLI names and maps legacy UI names cleanly.
    let mapped = normalize_share_scopes(&[
        "notes".to_owned(),
        "code".to_owned(),
        "start".to_owned(),
        "bogus".to_owned(),
    ]);
    assert_eq!(mapped, vec!["see", "steer", "start"]);
    let grant_args = build_acp_share_grant_args("dev_phone", &mapped, &state_file);
    assert!(!grant_args.iter().any(|a| a == "--scopes"));
    assert_eq!(grant_args[grant_args.len() - 2], "dev_phone");
    assert_eq!(grant_args[grant_args.len() - 1], "see,steer,start");

    update_device_scopes_in_file(&state_file, "dev_phone", &["see".to_owned()]).unwrap();
    let after = load_share_clients_from_file(&state_file);
    assert_eq!(after[0].scopes, vec!["see"]);
}

#[test]
fn remote_pairing_exchanges_token_blocks_redirects_and_tailnet_trust_never_bypasses() {
    use std::net::TcpListener;

    // 1. Security: a tailnet host with NO verified local Tailscale status MUST NOT be trusted.
    let unverified = inspect_offer_input("https://stranger.tail1234.ts.net:8790", None, None);
    assert!(unverified.dto.is_tailnet_host);
    assert!(!unverified.dto.trusted);

    // 2. Real POST /acp/v1/pair exchange returns bearer token and rejects HTTP 302 redirect.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        for i in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("POST /acp/v1/pair "));
            let resp = if i == 0 {
                let body =
                    r#"{"token":"tok_secret_pair_123","device":{"id":"dev_99","name":"Desktop"}}"#;
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
            } else {
                "HTTP/1.1 302 Found\r\nLocation: http://evil.example/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
            };
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let base = format!("http://127.0.0.1:{port}");
    let ok_pair = exchange_remote_pairing_code(&base, "ABCD-EFGH", "Desktop").unwrap();
    assert_eq!(ok_pair.token, "tok_secret_pair_123");
    assert_eq!(ok_pair.device_id.as_deref(), Some("dev_99"));

    let redir_err = exchange_remote_pairing_code(&base, "ABCD-EFGH", "Desktop");
    assert!(
        redir_err.is_err(),
        "302 redirect must be rejected instead of followed"
    );
    server.join().unwrap();
}

#[test]
fn fresh_unenabled_profile_does_not_probe_or_surface_host_tailscale_identity() {
    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("shell-state.json");
    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::new()));
    app.manage(AcpAgentsRuntime::with_paths(
        Some(state_path),
        Some(dir.path().join("secret-drops")),
        Some(dir.path().join("cache")),
    ));

    let devices_res = tauri::async_runtime::block_on(acp_devices_manage(
        app.handle().clone(),
        "status".to_owned(),
        None,
        None,
        None,
    ))
    .expect("acp_devices_manage status must succeed");

    assert!(
        !devices_res.tailscale.running,
        "fresh unenabled profile must not surface host tailscale as running: {:?}",
        devices_res.tailscale
    );
    assert!(
        devices_res.tailscale.tailnet.is_empty(),
        "fresh unenabled profile must not leak host tailnet name: {:?}",
        devices_res.tailscale.tailnet
    );
    assert!(
        devices_res.tailscale.dns_name.is_empty(),
        "fresh unenabled profile must not leak host tailscale DNS name: {:?}",
        devices_res.tailscale.dns_name
    );

    let share_res = tauri::async_runtime::block_on(acp_share_status(app.handle().clone(), None))
        .expect("acp_share_status must succeed");
    assert!(
        !share_res.tailscale_available,
        "fresh unenabled profile share status must not probe host tailscale"
    );
    assert!(
        share_res.tailscale_url.is_none(),
        "fresh unenabled profile share status must not leak host tailscale URL: {:?}",
        share_res.tailscale_url
    );
}

#[test]
fn host_tailscale_probe_env_guard_parses_isolated_and_override_vars() {
    let lookup = |pairs: &[(&str, &str)]| {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |name: &str| map.get(name).cloned()
    };

    assert!(!host_tailscale_probe_disabled_in_env(lookup(&[])));
    assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
        ISOLATED_PROFILE_ENV,
        "1"
    )])));
    assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
        ISOLATED_PROFILE_ENV,
        " TRUE "
    )])));
    assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
        ISOLATED_PROFILE_ENV,
        "yes"
    )])));
    assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
        ISOLATED_PROFILE_ENV,
        "on"
    )])));
    assert!(!host_tailscale_probe_disabled_in_env(lookup(&[(
        ISOLATED_PROFILE_ENV,
        "0"
    )])));
    assert!(!host_tailscale_probe_disabled_in_env(lookup(&[(
        ISOLATED_PROFILE_ENV,
        "false"
    )])));
    assert!(host_tailscale_probe_disabled_in_env(lookup(&[(
        NO_TAILSCALE_PROBE_ENV,
        "1"
    )])));
    // Explicit BRULION_NO_TAILSCALE_PROBE=0 overrides BRULION_ISOLATED_PROFILE=1.
    assert!(!host_tailscale_probe_disabled_in_env(lookup(&[
        (ISOLATED_PROFILE_ENV, "1"),
        (NO_TAILSCALE_PROBE_ENV, "0"),
    ])));
    // Explicit BRULION_NO_TAILSCALE_PROBE=1 overrides BRULION_ISOLATED_PROFILE=0.
    assert!(host_tailscale_probe_disabled_in_env(lookup(&[
        (ISOLATED_PROFILE_ENV, "0"),
        (NO_TAILSCALE_PROBE_ENV, "1"),
    ])));
}

#[test]
fn isolated_and_fresh_profiles_skip_host_tailscaled_probe_while_enabled_profiles_discover_devices()
{
    use std::sync::atomic::AtomicUsize;

    let mock_status_json = br#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "laptop.tail1ea20e.ts.net.",
                "HostName": "laptop",
                "TailscaleIPs": ["100.98.93.10"],
                "UserID": 42
            },
            "CurrentTailnet": { "Name": "jan.github" },
            "User": { "42": { "LoginName": "jan@github", "DisplayName": "Jan" } },
            "Peer": {
                "node-workstation": {
                    "DNSName": "nixos.tail1ea20e.ts.net.",
                    "HostName": "nixos",
                    "OS": "linux",
                    "Online": true,
                    "UserID": 42
                }
            }
        }"#;
    let sample_status = parse_status(mock_status_json).expect("valid mock status");
    let make_probe = |counter: &Arc<AtomicUsize>, st: &TailscaleStatus| {
        let counter = Arc::clone(counter);
        let st = st.clone();
        move || {
            counter.fetch_add(1, Ordering::SeqCst);
            let dto = tailscale_status_to_dto(&st);
            (Some(st), dto)
        }
    };

    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("shell-state.json");
    let runtime = AcpAgentsRuntime::with_paths(
        Some(state_path.clone()),
        Some(dir.path().join("secret-drops")),
        Some(dir.path().join("cache")),
    );

    // 1. Fresh unenabled profile -> status MUST NOT probe host tailscaled.
    let calls = Arc::new(AtomicUsize::new(0));
    let fresh = execute_acp_devices_manage(
        &runtime,
        None,
        "status",
        None,
        None,
        None,
        false,
        make_probe(&calls, &sample_status),
    )
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!fresh.tailscale.running);
    assert!(fresh.tailscale.tailnet.is_empty());
    assert!(fresh.tailscale.dns_name.is_empty());
    assert!(fresh.tailscale.peers.is_empty());

    // 2. Explicit user inspectOffer on non-isolated profile opts in and probes tailscaled.
    let inspect = execute_acp_devices_manage(
        &runtime,
        None,
        "inspectOffer",
        Some("brulion://pair?url=https%3A%2F%2Fnixos.tail1ea20e.ts.net%3A8790&code=ABCD-EFGH"),
        None,
        None,
        false,
        make_probe(&calls, &sample_status),
    )
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(inspect.tailscale.running);
    assert_eq!(inspect.tailscale.tailnet, "jan.github");
    assert!(inspect.inspected_offer.as_ref().unwrap().trusted);

    // Subsequent status in the same opted-in session continues probing normally.
    let after_opt_in = execute_acp_devices_manage(
        &runtime,
        None,
        "status",
        None,
        None,
        None,
        false,
        make_probe(&calls, &sample_status),
    )
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(after_opt_in.tailscale.running);

    // 3. Persist a paired device (with Polish diacritics) -> a fresh runtime probes on status.
    let mut persisted = PersistedAcpState::default();
    persisted.acp_devices.push(PersistedAcpDevice {
        id: "dev_pl_1".to_owned(),
        name: "Stacja robocza zażółć".to_owned(),
        host: "nixos.tail1ea20e.ts.net".to_owned(),
        url: "https://nixos.tail1ea20e.ts.net:8790".to_owned(),
        token: "tok_test_123".to_owned(),
        tailnet_trusted: true,
        trust_reason: "a device of jan@github in the tailnet".to_owned(),
        device_kind: "computer".to_owned(),
        agents: vec!["claude".to_owned()],
        paired_at: "2026-12-14T10:00:00Z".to_owned(),
    });
    save_acp_state(&state_path, &persisted).unwrap();

    let reloaded_runtime = AcpAgentsRuntime::with_paths(
        Some(state_path.clone()),
        Some(dir.path().join("secret-drops")),
        Some(dir.path().join("cache")),
    );
    let calls_paired = Arc::new(AtomicUsize::new(0));
    let paired_status = execute_acp_devices_manage(
        &reloaded_runtime,
        None,
        "status",
        None,
        None,
        None,
        false,
        make_probe(&calls_paired, &sample_status),
    )
    .unwrap();
    assert_eq!(calls_paired.load(Ordering::SeqCst), 1);
    assert!(paired_status.tailscale.running);
    assert_eq!(paired_status.tailscale.tailnet, "jan.github");
    assert_eq!(paired_status.devices.len(), 1);
    assert_eq!(paired_status.devices[0].name, "Stacja robocza zażółć");

    // 4. Isolated profile (env_disabled = true) MUST NEVER probe even with paired devices
    //    or explicit inspectOffer.
    let calls_iso = Arc::new(AtomicUsize::new(0));
    let iso_status = execute_acp_devices_manage(
        &reloaded_runtime,
        None,
        "status",
        None,
        None,
        None,
        true,
        make_probe(&calls_iso, &sample_status),
    )
    .unwrap();
    assert_eq!(calls_iso.load(Ordering::SeqCst), 0);
    assert!(!iso_status.tailscale.running);
    assert!(iso_status.tailscale.tailnet.is_empty());

    let iso_inspect = execute_acp_devices_manage(
        &reloaded_runtime,
        None,
        "inspectOffer",
        Some("brulion://pair?url=https%3A%2F%2Fnixos.tail1ea20e.ts.net%3A8790&code=ABCD-EFGH"),
        None,
        None,
        true,
        make_probe(&calls_iso, &sample_status),
    )
    .unwrap();
    assert_eq!(calls_iso.load(Ordering::SeqCst), 0);
    assert!(!iso_inspect.tailscale.running);
    assert!(iso_inspect.tailscale.tailnet.is_empty());
    assert!(!iso_inspect.inspected_offer.as_ref().unwrap().trusted);

    // 5. Removing the last paired device returns the profile to unenabled state (no probe).
    let calls_remove = Arc::new(AtomicUsize::new(0));
    let removed = execute_acp_devices_manage(
        &reloaded_runtime,
        None,
        "remove",
        None,
        Some("dev_pl_1"),
        None,
        false,
        make_probe(&calls_remove, &sample_status),
    )
    .unwrap();
    assert!(removed.ok);
    assert!(removed.devices.is_empty());
    assert_eq!(calls_remove.load(Ordering::SeqCst), 0);
    assert!(!removed.tailscale.running);
    assert!(removed.tailscale.tailnet.is_empty());

    // 6. Synced notebook host offer enables normal Tailscale probing on non-isolated profiles.
    let vault_dir = dir.path().join("vault");
    fs::create_dir_all(vault_dir.join(".brulion")).unwrap();
    let offer_cfg = hostoffer::with_host_offer(
        &QtObject::new(),
        &hostoffer::HostOffer {
            url: "https://nixos.tail1ea20e.ts.net:8790".to_owned(),
            host: "nixos".to_owned(),
            agents: vec![remote::RemoteAgent {
                id: "claude".to_owned(),
                name: "Claude".to_owned(),
                command: String::new(),
            }],
        },
    );
    fs::write(
        vault_dir.join(".brulion").join("config.json"),
        brulion_qtjson::to_json(
            &QtValue::Object(offer_cfg),
            brulion_qtjson::JsonFormat::Indented,
        ),
    )
    .unwrap();
    let calls_offer = Arc::new(AtomicUsize::new(0));
    let with_offer = execute_acp_devices_manage(
        &reloaded_runtime,
        Some(vault_dir.to_str().unwrap()),
        "status",
        None,
        None,
        None,
        false,
        make_probe(&calls_offer, &sample_status),
    )
    .unwrap();
    assert_eq!(calls_offer.load(Ordering::SeqCst), 1);
    assert!(with_offer.tailscale.running);
    assert_eq!(with_offer.notebook_offers.len(), 1);

    // 7. Share status respects both fresh-profile gating and isolated-profile hard block.
    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::new()));
    let share_dir = tempfile::tempdir().unwrap();
    let share_state_path = share_dir.path().join("shell-state.json");
    let share_remote_path = share_dir.path().join("acp-remote.json");
    app.manage(AcpAgentsRuntime::with_paths(
        Some(share_state_path),
        Some(share_dir.path().join("secret-drops")),
        Some(share_dir.path().join("cache")),
    ));

    let calls_share_fresh = Arc::new(AtomicUsize::new(0));
    let share_fresh = build_share_status_with(
        app.handle(),
        false,
        make_probe(&calls_share_fresh, &sample_status),
    );
    assert_eq!(calls_share_fresh.load(Ordering::SeqCst), 0);
    assert!(!share_fresh.tailscale_available);
    assert!(share_fresh.tailscale_url.is_none());

    // Add a persisted share client -> non-isolated probes, isolated still skips.
    fs::write(
        &share_remote_path,
        serde_json::json!({
            "format": "brulion-acp-host",
            "version": 1,
            "devices": [{
                "id": "dev_phone",
                "name": "Telefon",
                "tokenHash": "a".repeat(64),
                "lastUsed": "2026-12-14T10:00:00Z",
                "scopes": ["see"]
            }]
        })
        .to_string(),
    )
    .unwrap();

    let calls_share_enabled = Arc::new(AtomicUsize::new(0));
    let share_enabled = build_share_status_with(
        app.handle(),
        false,
        make_probe(&calls_share_enabled, &sample_status),
    );
    assert_eq!(calls_share_enabled.load(Ordering::SeqCst), 1);
    assert!(share_enabled.tailscale_available);
    assert_eq!(
        share_enabled.tailscale_url.as_deref(),
        Some("http://laptop.tail1ea20e.ts.net:8790")
    );

    let calls_share_iso = Arc::new(AtomicUsize::new(0));
    let share_iso = build_share_status_with(
        app.handle(),
        true,
        make_probe(&calls_share_iso, &sample_status),
    );
    assert_eq!(calls_share_iso.load(Ordering::SeqCst), 0);
    assert!(!share_iso.tailscale_available);
    assert!(share_iso.tailscale_url.is_none());
}

#[test]
fn tailscale_share_uses_http_for_status_pairing_uri_and_host_offer() {
    let mock_status_json = br#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "laptop.tail1ea20e.ts.net.",
                "HostName": "laptop",
                "TailscaleIPs": ["100.98.93.10"],
                "UserID": 42
            },
            "CurrentTailnet": { "Name": "jan.github" },
            "User": { "42": { "LoginName": "jan@github", "DisplayName": "Jan" } }
        }"#;
    let sample_status = parse_status(mock_status_json).expect("valid mock status");

    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("shell-state.json");
    let vault_dir = dir.path().join("vault");
    fs::create_dir_all(vault_dir.join(".brulion")).unwrap();
    fs::write(vault_dir.join(".brulion").join("config.json"), "{}").unwrap();

    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::new()));
    app.manage(AcpAgentsRuntime::with_paths(
        Some(state_path),
        Some(dir.path().join("secret-drops")),
        Some(dir.path().join("cache")),
    ));

    {
        let rt = app.state::<AcpAgentsRuntime>();
        let mut host = rt.share_host.lock().unwrap();
        host.port = 8790;
        host.use_tailscale = true;
        host.trust_tailnet = true;
        host.pairing_code = Some("ABCD-EFGH".to_owned());
        host.pairing_expires_at_ms = Some(current_utc_ms() + 600_000);
    }

    let status = build_share_status_with_explicit(app.handle(), false, false, || {
        let dto = tailscale_status_to_dto(&sample_status);
        (Some(sample_status.clone()), dto)
    });
    assert!(status.tailscale_available);
    assert_eq!(
        status.tailscale_url.as_deref(),
        Some("http://laptop.tail1ea20e.ts.net:8790")
    );
    assert_eq!(
        status.pairing_uri.as_deref(),
        Some("brulion://pair?url=http%3A%2F%2Flaptop.tail1ea20e.ts.net%3A8790&code=ABCD-EFGH")
    );
    assert!(status.pairing_qr_svg.is_some());

    // Host offer published into `<vault>/.brulion/config.json` uses `http://` too.
    let discovered = vec![AcpAgentInfoDto {
        id: "claude".to_owned(),
        name: "Claude Code".to_owned(),
        command: "claude".to_owned(),
        args: Vec::new(),
        installed: true,
        resolved_path: Some("/usr/bin/claude".to_owned()),
        protocol: "acp".to_owned(),
        note: None,
    }];
    publish_share_host_offer_to_vault(
        vault_dir.to_str().unwrap(),
        None,
        &status,
        &select_share_agents(&discovered),
    );
    let offers = read_notebook_host_offers(vault_dir.to_str());
    assert_eq!(offers.len(), 1);
    assert_eq!(offers[0].url, "http://laptop.tail1ea20e.ts.net:8790");
}

#[test]
fn shared_command_splits_into_the_same_words() {
    use brulion_cli_serve::acp::host::split_command;

    for words in [
        vec!["/usr/bin/agent"],
        vec!["/opt/my tools/agent", "--flag", "two words", ""],
        vec!["", "", "x"],
        vec![
            "C:\\Program Files\\Agent\\agent.exe",
            "C:\\dir with space\\",
            "C:\\dir\\",
        ],
        vec!["\\\\server\\share\\a b\\", "\\", "\\\\", "\\ \\"],
        vec!["\"", "\"\"", "a\"b", "\"a b\"", "a\" \"b"],
        vec!["\\\"", "\"\\", "a\\\"b c\\\"", "\\\\\"\\\\\" "],
        vec!["{\"key\": \"C:\\\\x y\"}", "a=b;c:d", "'single' $HOME `x`"],
        vec![
            "zażółć gęślą\\",
            "tab\there",
            "line\nbreak",
            "\u{a0}nbsp\u{2003}",
        ],
    ] {
        let line = join_share_command(words.iter().copied());
        assert_eq!(split_command(&line), words, "{line}");
    }
    // Every word of up to five of the characters that matter, beside a neighbour.
    let mut all = vec![String::new()];
    let mut last = all.clone();
    for _ in 0..5 {
        last = last
            .iter()
            .flat_map(|w| ['"', '\\', ' ', 'a'].map(|c| format!("{w}{c}")))
            .collect();
        all.extend(last.iter().cloned());
    }
    for word in &all {
        let words = [word.as_str(), word.as_str(), "z"];
        let line = join_share_command(words.into_iter());
        assert_eq!(split_command(&line), words, "{line}");
    }
}

#[cfg(unix)]
fn write_program(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "#!/bin/sh\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// The agents as the server that is given the app's file has them.
#[cfg(unix)]
fn served_agents(path: &Path) -> Vec<(String, String, Vec<String>)> {
    use brulion_cli_serve::acp::host::{load_host_agents, split_command};
    use brulion_cli_serve::host::StdStateFs;

    load_host_agents(path.to_str().unwrap(), &[], &StdStateFs::new())
        .expect("the server takes the app's file")
        .into_iter()
        .map(|a| (a.id, a.name, split_command(&a.command)))
        .collect()
}

#[cfg(unix)]
#[test]
fn every_installed_agent_is_shared_with_its_found_program() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("moje programy");
    write_program(&bin.join("claude-agent-acp"));
    write_program(&bin.join("agent"));
    let own = |id: &str, name: &str, command: &str, args: &[&str]| PersistedAcpAgentConfig {
        id: id.to_owned(),
        name: name.to_owned(),
        command: command.to_owned(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
    };
    let long_id = "a".repeat(64);
    let discovered = discover_agents_in_dirs(
        std::slice::from_ref(&bin),
        &[
            own(
                "moj",
                "Mój: a=b",
                "agent",
                &["--dir", "C:\\a b\\", "k=\"v\""],
            ),
            own(&long_id, "", "agent", &[]),
            own("brak", "Nie ma", "nie-ma-takiego", &[]),
            own("claude", "Podwójny", "agent", &[]),
            own("zły id", "Zły", "agent", &[]),
        ],
    );
    let shared = select_share_agents(&discovered);
    let file = dir.path().join("agents.json");
    fs::write(&file, serde_json::to_vec(&shared).unwrap()).unwrap();
    let program = |name: &str| bin.join(name).to_string_lossy().into_owned();
    assert_eq!(
        served_agents(&file),
        vec![
            (
                "claude".to_owned(),
                "Claude Code".to_owned(),
                vec![program("claude-agent-acp")]
            ),
            (
                "moj".to_owned(),
                "Mój: a=b".to_owned(),
                vec![
                    program("agent"),
                    "--dir".to_owned(),
                    "C:\\a b\\".to_owned(),
                    "k=\"v\"".to_owned(),
                ]
            ),
            (long_id.clone(), long_id, vec![program("agent")]),
        ]
    );
}

#[cfg(unix)]
#[test]
fn running_share_hears_of_agents_that_change() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    fs::create_dir_all(vault.join(".brulion")).unwrap();
    let config = vault.join(".brulion").join("config.json");
    fs::write(&config, "{}").unwrap();
    let program = dir.path().join("bin").join("agent");
    write_program(&program);

    let app = tauri::test::mock_app();
    let backend = AppBackend::with_paths(
        Some(dir.path().join("app").join("shell-state.json")),
        Some(vault.clone()),
        Some(dir.path().join("docs")),
    );
    app.manage(Mutex::new(backend));
    app.manage(AcpAgentsRuntime::with_paths(
        Some(dir.path().join("app").join("shell-state.json")),
        Some(dir.path().join("secret-drops")),
        Some(dir.path().join("cache")),
    ));
    let runtime = app.state::<AcpAgentsRuntime>();
    let file = dir
        .path()
        .join("app")
        .join("agent-share")
        .join("agents.json");
    let manage = |action: &str, id: &str| {
        tauri::async_runtime::block_on(acp_agents_manage(
            app.handle().clone(),
            action.to_owned(),
            Some(id.to_owned()),
            Some("Mój".to_owned()),
            Some(program.to_string_lossy().into_owned()),
            Some(vec!["--key".to_owned(), "s3cret".to_owned()]),
        ))
        .expect("manage the agents");
    };
    let is_served = |id: &str| served_agents(&file).iter().any(|(i, ..)| i == id);
    let is_offered = |id: &str| {
        let raw = fs::read_to_string(&config).unwrap();
        assert!(
            !raw.contains("s3cret") && !raw.contains("bin/agent"),
            "{raw}"
        );
        raw.contains(&format!("\"{id}\""))
    };

    // Nothing is written while nothing is shared.
    manage("add", "pierwszy");
    assert!(!file.exists());

    {
        let mut host = runtime.share_host.lock().unwrap();
        host.running = true;
        host.vault_root = Some(vault.to_string_lossy().into_owned());
    }
    manage("add", "drugi");
    assert!(is_served("pierwszy") && is_served("drugi"));
    assert!(is_offered("pierwszy") && is_offered("drugi"));
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    manage("remove", "drugi");
    assert!(is_served("pierwszy") && !is_served("drugi"));
    assert!(!is_offered("drugi"));

    // An agent whose program went away or came is noticed when the app looks for agents.
    let discover = || {
        tauri::async_runtime::block_on(acp_discover_agents(app.handle().clone()))
            .expect("discover the agents");
    };
    fs::remove_file(&program).unwrap();
    discover();
    assert!(!is_served("pierwszy"));
    write_program(&program);
    discover();
    assert!(is_served("pierwszy"));

    // Another notebook is opened: the offer stays with the one that is served.
    let other = dir.path().join("inny żółw");
    fs::create_dir_all(other.join(".brulion")).unwrap();
    let other_config = other.join(".brulion").join("config.json");
    fs::write(&other_config, "{}").unwrap();
    app.state::<Mutex<AppBackend>>()
        .lock()
        .unwrap()
        .dispatch(
            "vault.open",
            serde_json::json!({ "path": other.to_string_lossy() }),
        )
        .expect("open the other notebook");
    let others = fs::read(&other_config).unwrap();
    manage("add", "trzeci");
    assert!(is_offered("trzeci"));
    assert_eq!(fs::read(&other_config).unwrap(), others);

    // Sharing turned off leaves no commands behind, and no offer.
    tauri::async_runtime::block_on(acp_share_stop(app.handle().clone())).expect("stop");
    assert!(!file.exists());
    assert!(!is_offered("trzeci") && !is_offered("pierwszy"));
    assert_eq!(fs::read(&other_config).unwrap(), others);

    // The app quits while sharing is being turned on: nothing is written after that.
    runtime.end_sharing_on_exit();
    let start = acp_share_start(app.handle().clone(), None, Some(false), Some(false));
    let status = tauri::async_runtime::block_on(start).expect("start");
    assert!(!status.running && !file.exists());
    assert_eq!(fs::read(&other_config).unwrap(), others);
}

#[test]
fn acp_share_configure_persists_across_reloads_and_explicit_probe_unlocks_fresh_profile() {
    use std::sync::atomic::AtomicUsize;

    let mock_status_json = br#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "nixos.tail1ea20e.ts.net.",
                "HostName": "nixos",
                "TailscaleIPs": ["100.108.227.25"],
                "UserID": 42
            },
            "CurrentTailnet": { "Name": "jan.github" },
            "User": { "42": { "LoginName": "jan@github", "DisplayName": "Jan" } }
        }"#;
    let sample_status = parse_status(mock_status_json).expect("valid mock status");
    let make_probe = |counter: &Arc<AtomicUsize>, st: &TailscaleStatus| {
        let counter = Arc::clone(counter);
        let st = st.clone();
        move || {
            counter.fetch_add(1, Ordering::SeqCst);
            let dto = tailscale_status_to_dto(&st);
            (Some(st), dto)
        }
    };

    let dir = tempfile::tempdir().unwrap();
    let state_path = dir.path().join("shell-state.json");

    let app = tauri::test::mock_app();
    app.manage(Mutex::new(AppBackend::new()));
    app.manage(AcpAgentsRuntime::with_paths(
        Some(state_path.clone()),
        Some(dir.path().join("secret-drops")),
        Some(dir.path().join("cache")),
    ));

    // 1. Fresh profile with default non-probing status skips tailscaled probe.
    let calls = Arc::new(AtomicUsize::new(0));
    let fresh = build_share_status_with_explicit(
        app.handle(),
        false,
        false,
        make_probe(&calls, &sample_status),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!fresh.tailscale_available);
    assert!(fresh.tailscale_url.is_none());

    // 2. Isolated profile (env_disabled=true) skips even when explicit_probe=true.
    let iso_calls = Arc::new(AtomicUsize::new(0));
    let iso = build_share_status_with_explicit(
        app.handle(),
        true,
        true,
        make_probe(&iso_calls, &sample_status),
    );
    assert_eq!(iso_calls.load(Ordering::SeqCst), 0);
    assert!(!iso.tailscale_available);

    // 3. Explicit user request on non-isolated fresh profile probes tailscaled and opts in.
    let explicit = build_share_status_with_explicit(
        app.handle(),
        false,
        true,
        make_probe(&calls, &sample_status),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(explicit.tailscale_available);
    assert_eq!(
        explicit.tailscale_url.as_deref(),
        Some("http://nixos.tail1ea20e.ts.net:8790")
    );

    // Subsequent non-explicit status in the same session remains opted in.
    let followup = build_share_status_with_explicit(
        app.handle(),
        false,
        false,
        make_probe(&calls, &sample_status),
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(followup.tailscale_available);

    // 4. `acp_share_configure` persists port, use_tailscale, and trust_tailnet to disk.
    let configured = tauri::async_runtime::block_on(acp_share_configure(
        app.handle().clone(),
        Some(8891),
        Some(true),
        Some(false),
    ))
    .expect("acp_share_configure must succeed");
    assert_eq!(configured.port, 8891);
    assert!(configured.use_tailscale);
    assert!(!configured.trust_tailnet);

    // 5. Reloading into a brand-new AcpAgentsRuntime hydrates the persisted share config.
    let reloaded_app = tauri::test::mock_app();
    reloaded_app.manage(Mutex::new(AppBackend::new()));
    reloaded_app.manage(AcpAgentsRuntime::with_paths(
        Some(state_path),
        Some(dir.path().join("secret-drops")),
        Some(dir.path().join("cache")),
    ));
    let reload_calls = Arc::new(AtomicUsize::new(0));
    let reloaded = build_share_status_with_explicit(
        reloaded_app.handle(),
        false,
        false,
        make_probe(&reload_calls, &sample_status),
    );
    assert_eq!(reloaded.port, 8891);
    assert!(reloaded.use_tailscale);
    assert!(!reloaded.trust_tailnet);
    assert_eq!(reload_calls.load(Ordering::SeqCst), 1);
    assert!(reloaded.tailscale_available);
    assert_eq!(
        reloaded.tailscale_url.as_deref(),
        Some("http://nixos.tail1ea20e.ts.net:8891")
    );
}
