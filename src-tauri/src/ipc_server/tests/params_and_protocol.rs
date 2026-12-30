//! Tests for Unix control socket handshake, key derivation, parameter mapping, and protocol parity.

use std::time::Duration;

use brulion_app_shell::RpcError;
use brulion_ipc::Platform;
use brulion_ipc::protocol::{CONTROL_PROTOCOL_VERSION, control_error, control_key_for};
use brulion_ipc::transport::{ControlClient, ControlEvent, ControlSocketServer};

use crate::backend::AppBackend;
use crate::ipc_server::bridge::Dispatched;
use crate::ipc_server::dispatch::dispatch_control_method;
use crate::ipc_server::params::map_rpc_error;
use crate::ipc_server::*;

use super::{Stage, silent};

#[test]
fn unix_control_socket_server_answers_hello_from_real_cli_client() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::tempdir().unwrap();
    std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let sock_path = tmp.path().join("brulion-test-control");
    let sock_str = sock_path.to_string_lossy().into_owned();

    let mut server = ControlSocketServer::new();
    server.set_open(true);
    assert!(
        server.listen(&sock_str),
        "control server should bind temp private dir: {}",
        server.error_string()
    );

    let sock_client = sock_str.clone();
    let client_thread = std::thread::spawn(move || {
        let mut client = ControlClient::with_environment(&sock_client, |_| None);
        assert!(
            client.connect(Duration::from_secs(2)),
            "connect failed: {}",
            client.error_string()
        );
        client.call("hello", &QtObject::new(), Duration::from_secs(2))
    });

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut answered = false;
    while std::time::Instant::now() < deadline && !answered {
        for ev in server.poll() {
            if let ControlEvent::Request { request, reply } = ev {
                assert_eq!(request.method, "hello");
                let val = serde_to_qt(&serde_json::json!({
                    "app": "Brulion",
                    "version": env!("CARGO_PKG_VERSION"),
                    "protocol": CONTROL_PROTOCOL_VERSION,
                }));
                assert!(server.answer_ok(&reply, &val));
                answered = true;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let resp = client_thread.join().unwrap();
    assert!(answered);
    assert!(resp.ok, "unexpected error: {}", resp.message);
    assert_eq!(resp.result.get("app").to_qstring(), "Brulion");
    server.close();
}

#[test]
fn detects_remote_control_cli_flag() {
    assert!(has_remote_control_flag(&["brulion", "--remote-control"]));
    assert!(!has_remote_control_flag(&["brulion", "--hidden"]));
    assert!(!has_remote_control_flag(&["--remote-control"]));
}

#[test]
fn key_derivation_matches_brulion_cli_across_platforms_and_profiles() {
    let linux_env = |k: &str| match k {
        "XDG_DATA_HOME" => Some("/tmp/iso/data".to_owned()),
        "XDG_RUNTIME_DIR" => Some("/tmp/iso/run".to_owned()),
        _ => None,
    };
    let (inst, ctrl) = compute_keys_from_env(Platform::Linux, linux_env, "");
    let expected_data = brulion_ipc::profile::app_data_dir(Platform::Linux, linux_env, "");
    assert_eq!(expected_data, "/tmp/iso/data/Brulion/Brulion");
    assert_eq!(
        inst,
        brulion_ipc::instance::key_for(&expected_data, "/tmp/iso/run")
    );
    assert_eq!(ctrl, control_key_for(&inst));

    // Named profile produces distinct socket key.
    let (inst_prof, _) = compute_keys_from_env(Platform::Linux, linux_env, "praca");
    assert_ne!(inst, inst_prof);

    // macOS falls back to TMPDIR when XDG_RUNTIME_DIR is absent.
    let mac_env = |k: &str| match k {
        "HOME" => Some("/Users/jan".to_owned()),
        "TMPDIR" => Some("/var/folders/12/34/T/".to_owned()),
        _ => None,
    };
    let (mac_inst, mac_ctrl) = compute_keys_from_env(Platform::MacOs, mac_env, "");
    assert!(mac_inst.starts_with("/var/folders/12/34/T/brulion-"));
    assert_eq!(mac_ctrl, format!("{mac_inst}-control"));

    // Windows derives canonical named pipe path.
    let win_env = |k: &str| match k {
        "LOCALAPPDATA" => Some(r"C:\Users\Jan\AppData\Local".to_owned()),
        _ => None,
    };
    let (win_inst, win_ctrl) = compute_keys_from_env(Platform::Windows, win_env, "");
    assert!(win_inst.starts_with("brulion-"));
    assert_eq!(win_ctrl, format!(r"\\.\pipe\{win_inst}-control"));
}

#[test]
fn navigate_params_parse_views_routes_and_reject_unknown() {
    // Plain view string
    let p = parse_navigate_params(&serde_json::json!({ "route": "calendar" })).unwrap();
    assert_eq!(p.destination, "calendar");
    assert!(!p.side);

    // CLI alias "journals" & "home" -> "journal"; "all-pages" -> "allPages"
    assert_eq!(
        parse_navigate_params(&serde_json::json!({ "route": "journals" }))
            .unwrap()
            .destination,
        "journal"
    );
    assert_eq!(
        parse_navigate_params(&serde_json::json!({ "route": "home" }))
            .unwrap()
            .destination,
        "journal"
    );
    assert_eq!(
        parse_navigate_params(&serde_json::json!({ "route": "all-pages" }))
            .unwrap()
            .destination,
        "allPages"
    );
    assert_eq!(
        parse_navigate_params(&serde_json::json!({ "route": "web-viewer" }))
            .unwrap()
            .destination,
        "webViewer"
    );

    // Route object with page/date/tag/blockId + side
    let p = parse_navigate_params(&serde_json::json!({
        "route": {
            "view": "calendar",
            "date": "2026-12-10",
            "tag": "#zażółć",
            "page": "Notatka.md",
            "blockId": "^b1"
        },
        "side": true
    }))
    .unwrap();
    assert_eq!(p.destination, "calendar");
    assert!(p.side);
    assert_eq!(p.date.as_deref(), Some("2026-12-10"));
    assert_eq!(p.tag.as_deref(), Some("zażółć"));
    assert_eq!(p.page_id.as_deref(), Some("Notatka.md"));
    assert_eq!(p.block_id.as_deref(), Some("b1"));
    let target = p.to_target_json();
    assert_eq!(target["destination"], "calendar");
    assert_eq!(target["date"], "2026-12-10");
    assert_eq!(target["tag"], "zażółć");

    // Unknown view returns bad_params (never silently falls back to journal)
    let (code, _) =
        parse_navigate_params(&serde_json::json!({ "route": "nonexistent_view" })).unwrap_err();
    assert_eq!(code, control_error::BAD_PARAMS);

    // Missing route returns bad_params
    let (code, _) = parse_navigate_params(&serde_json::json!({})).unwrap_err();
    assert_eq!(code, control_error::BAD_PARAMS);
}

#[test]
fn open_params_parse_ref_defaults_and_locations() {
    let def = parse_open_params(&serde_json::json!({}));
    assert_eq!(def.raw_ref, "today");
    assert_eq!(def.line, None);
    assert_eq!(def.block_id, None);
    assert_eq!(def.heading, None);
    assert!(!def.side);

    let full = parse_open_params(&serde_json::json!({
        "ref": "Projekty/Zażółć",
        "line": 12,
        "blockId": "^abc123",
        "heading": "Zakupy",
        "side": true
    }));
    assert_eq!(full.raw_ref, "Projekty/Zażółć");
    assert_eq!(full.line, Some(12));
    assert_eq!(full.block_id.as_deref(), Some("abc123"));
    assert_eq!(full.heading.as_deref(), Some("Zakupy"));
    assert!(full.side);
}

#[test]
fn command_id_aliases_and_commands_list_shape() {
    assert_eq!(resolve_command_id("journal.today"), "go-journal");
    assert_eq!(resolve_command_id("go.calendar"), "go-calendar");
    assert_eq!(resolve_command_id("theme.toggle"), "toggle-theme");
    assert_eq!(resolve_command_id("go-calendar"), "go-calendar");
    assert_eq!(resolve_command_id("unknown.cmd"), "unknown.cmd");

    let shaped = format_commands_response(&serde_json::json!({
        "commands": [{
            "id": "go-journal",
            "title": "Go to Journal",
            "description": "Today",
            "shortcut": "Ctrl+J",
            "group": "goTo"
        }],
        "recentIds": ["go-journal"]
    }));
    let cmd = &shaped["commands"][0];
    assert_eq!(cmd["id"], "go-journal");
    assert_eq!(cmd["title"], "Go to Journal");
    assert_eq!(cmd["subtitle"], "Today");
    assert_eq!(cmd["shortcut"], "Ctrl+J");
    assert_eq!(cmd["enabled"], true);
}

#[test]
fn set_and_theme_param_parsing() {
    let (key, patch) = parse_set_params(&serde_json::json!({
        "key": "density",
        "value": "compact"
    }))
    .unwrap();
    assert_eq!(key, "density");
    assert_eq!(patch["density"], "compact");

    let (key, patch) = parse_set_params(&serde_json::json!({
        "key": "theme",
        "value": "light"
    }))
    .unwrap();
    assert_eq!(key, "themeMode");
    assert_eq!(patch["themeMode"], "light");

    let (code, _) = parse_set_params(&serde_json::json!({
        "key": "density",
        "value": "not-a-density"
    }))
    .unwrap_err();
    assert_eq!(code, control_error::BAD_PARAMS);

    let (code, _) = parse_set_params(&serde_json::json!({
        "key": "noSuchKey",
        "value": true
    }))
    .unwrap_err();
    assert_eq!(code, control_error::BAD_PARAMS);

    let layer = parse_theme_tokens(&serde_json::json!({
        "accent": "#3a7",
        "radius": 4,
        "dark": { "bg": "#0b0d10" }
    }))
    .unwrap();
    assert!(!layer.is_empty());

    let (code, _) = parse_theme_tokens(&serde_json::json!({
        "accent": "not-a-color"
    }))
    .unwrap_err();
    assert_eq!(code, control_error::BAD_PARAMS);
}

#[test]
fn backend_open_ref_capture_and_live_theme_end_to_end() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("Notatnik");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(
        vault.join("Zażółć.md"),
        "---\naliases: [Żółw]\n---\n# Zażółć gęślą jaźń\n- blok testowy ^blk42\n",
    )
    .unwrap();

    let mut backend = AppBackend::new();
    backend
        .dispatch("vault.open", serde_json::json!({ "path": vault }))
        .unwrap();
    let _ = backend.drain_events();

    // `open` resolves title, path without .md, alias, blockId, today, and rejects missing.
    let by_title = backend
        .resolve_open_ref("Zażółć", None, None, None)
        .unwrap();
    assert_eq!(by_title.view, "page");
    assert_eq!(by_title.path, "Zażółć.md");

    let by_alias = backend.resolve_open_ref("Żółw", None, None, None).unwrap();
    assert_eq!(by_alias.path, "Zażółć.md");

    let by_block = backend
        .resolve_open_ref("^blk42", None, None, None)
        .unwrap();
    assert_eq!(by_block.path, "Zażółć.md");
    assert_eq!(by_block.block_id.as_deref(), Some("blk42"));

    let today = backend.resolve_open_ref("today", None, None, None).unwrap();
    assert_eq!(today.view, "journal");
    assert!(today.date.is_some());

    let missing = backend
        .resolve_open_ref("NieMaTakiejStrony", None, None, None)
        .unwrap_err();
    assert_eq!(map_rpc_error(missing).0, control_error::NOT_FOUND);
    for code in ["note_locked", "note_encrypted", "conflict"] {
        let answer = map_rpc_error(RpcError::new(code, "Strona „Żółw”"));
        assert_eq!(answer, (code.to_owned(), "Strona „Żółw”".to_owned()));
    }

    // `capture` appends a line to today's journal and emits VaultChanged.
    let (cap, events) = backend.quick_capture("Kupić żółty ser");
    let cap = cap.unwrap();
    assert_eq!(cap.kind, "note");
    assert_eq!(cap.text, "Kupić żółty ser");
    assert!(!cap.path.is_empty());
    assert!(!events.is_empty());
    let written = std::fs::read_to_string(vault.join(&cap.path)).unwrap();
    assert!(written.contains("Kupić żółty ser"), "written: {written}");

    // `theme` sets and clears live theme tokens and emits ThemeChanged.
    let layer = parse_theme_tokens(&serde_json::json!({
        "accent": "#3a7",
        "dark": { "bg": "#0b0d10" }
    }))
    .unwrap();
    let (res, events) = backend.set_live_theme_layer(Some(layer));
    assert!(!res.css_vars.is_empty());
    assert!(!events.is_empty());
    assert!(backend.active_theme_layer().is_some());

    let (_res, events) = backend.set_live_theme_layer(None);
    assert!(!events.is_empty());
    assert!(backend.active_theme_layer().is_none());

    // `settings.get` + `format_settings_response` includes density & language.
    let snap = backend
        .dispatch("settings.get", serde_json::json!({}))
        .unwrap();
    let formatted = format_settings_response(&snap);
    let keys: Vec<&str> = formatted["settings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["key"].as_str())
        .collect();
    assert!(keys.contains(&"density"));
    assert!(keys.contains(&"language"));
}

#[test]
fn the_page_and_the_shell_name_the_windows_methods_alike() {
    let page: serde_json::Value =
        serde_json::from_str(include_str!("../../../../web/src/shell/ipcUiMethods.json")).unwrap();
    let names = |key: &str| -> Vec<String> {
        page[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(names("control"), UI_CONTROL_METHODS);
    assert_eq!(names("internal"), UI_INTERNAL_METHODS);
    // Each is a method of the control protocol, which checks its parameters first.
    for name in UI_CONTROL_METHODS {
        assert!(
            brulion_ipc::find_control_method(name).is_some(),
            "{name} is no control method"
        );
    }
}

#[test]
fn every_method_of_the_protocol_has_an_answer() {
    let stage = Stage::new(silent());
    for spec in brulion_ipc::control_methods() {
        // (Quitting needs the real app; the conversations' own methods are tested with them.)
        if spec.name == "quit" || spec.name.starts_with("chat") {
            continue;
        }
        let outcome = dispatch_control_method(
            &stage.handle,
            &stage.runtime.shared,
            spec.name,
            "test",
            &serde_json::json!({}),
        );
        if let Dispatched::Ready(Err(failure)) = &outcome {
            assert_ne!(
                failure.code,
                control_error::UNKNOWN_METHOD,
                "{} has no answer",
                spec.name
            );
        }
    }
}
