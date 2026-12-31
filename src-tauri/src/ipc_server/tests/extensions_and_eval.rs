//! Tests for Luau extensions, settings, events, revert, palette commands, docs, images, and eval.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use brulion_ipc::protocol::control_error;
use tauri::Manager;

use crate::backend::AppBackend;
use crate::extensions_vm::ExtensionRuntimeDto;
use crate::ipc_server::params::{add_what_the_vm_knows, ui_only_commands};
use crate::ipc_server::*;
use crate::rpc::SHELL_EVENT;

use super::{Stage, ask, silent};

#[test]
fn an_extension_is_listed_with_its_state_and_the_events_it_hears() {
    use crate::extensions_vm::{ExtensionCommandRefDto, ExtensionViewRefDto};
    let extension = |id: &str, path: Option<&str>| ExtensionRuntimeDto {
        id: id.to_owned(),
        name: "Żółw".to_owned(),
        description: String::new(),
        builtin: path.is_none(),
        enabled: true,
        state: "running".to_owned(),
        permissions: vec!["write".to_owned()],
        path: path.map(str::to_owned),
        commands: vec![ExtensionCommandRefDto {
            id: "licz".to_owned(),
            label: "Policz żółwie".to_owned(),
        }],
        views: vec![ExtensionViewRefDto {
            id: "panel".to_owned(),
            title: "Staw".to_owned(),
            panel: None,
        }],
        errors: Vec::new(),
        hooks: vec!["change".to_owned(), "open".to_owned()],
        reactions_stopped: None,
        live: None,
    };
    let mut stopped = extension("page:Zbieg.md", Some("Zbieg.md"));
    stopped.hooks.clear();
    stopped.reactions_stopped = Some("model".to_owned());
    stopped.errors = vec!["pierwszy".to_owned(), "drugi".to_owned()];
    let mut live = extension("żywe", None);
    live.live = Some("agent".to_owned());
    live.hooks.clear();
    live.reactions_stopped = Some("writes".to_owned());
    let known = [
        live,
        extension("fiszki", None),
        stopped,
        extension("plik", Some(".brulion/extensions/plik.luau")),
    ];
    let mut answer = serde_json::json!({ "extensions": [
        { "id": "fiszki", "trusted": true,
          "commands": [{ "id": "powtorki", "title": "Powtórki", "description": "Zacznij" }],
          "views": [{ "id": "talia", "title": "Talia", "icon": "layers" }] }, { "id": "page:Zbieg.md" }, { "id": "plik" },
        { "id": "nieznane" }
    ], "live": [{ "id": "żywe", "state": "running" }, { "id": "fiszki" }] });
    add_what_the_vm_knows(&mut answer, &known);
    let all = &answer["extensions"];
    assert_eq!(
        all[0],
        serde_json::json!({
            "id": "fiszki", "trusted": true, "title": "Żółw", "kind": "builtin",
            "state": "running", "message": "", "permissions": ["write"],
            "commands": [{ "id": "powtorki", "title": "Powtórki", "description": "Zacznij" }],
            "views": [{ "id": "talia", "title": "Talia", "icon": "layers" }],
            "hooks": ["change", "open"]
        })
    );
    assert_eq!(all[1]["kind"], "page");
    // What only the VM knows has the same shape.
    for page in [&all[1], &all[2]] {
        let commands = serde_json::json!([{ "id": "licz", "title": "Policz żółwie" }]);
        assert_eq!(page["commands"], commands);
        let views = serde_json::json!([{ "id": "panel", "title": "Staw" }]);
        assert_eq!(page["views"], views);
    }
    assert_eq!(all[1]["path"], "Zbieg.md");
    assert_eq!(all[1]["message"], "pierwszy\ndrugi");
    assert_eq!(all[1]["hooks"], serde_json::json!([]));
    assert_eq!(all[1]["reactionsStopped"], "model");
    assert_eq!(all[2]["kind"], "file");
    assert_eq!(all[3], serde_json::json!({ "id": "nieznane" }));
    assert_eq!(
        answer["live"],
        serde_json::json!([
            { "id": "żywe", "state": "running", "hooks": [], "reactionsStopped": "writes" },
            { "id": "fiszki" }
        ])
    );
}

#[test]
fn settings_and_set_cover_all_desktop_app_settings_fields() {
    let mut backend = AppBackend::new();
    let snapshot = backend
        .dispatch("settings.get", serde_json::json!({}))
        .unwrap();
    let formatted = format_settings_response(&snapshot);
    let listed_keys: std::collections::BTreeSet<String> = formatted["settings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["key"].as_str().map(str::to_owned))
        .collect();

    let desktop_snapshot_keys: std::collections::BTreeSet<String> = snapshot
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| !k.starts_with("android"))
        .cloned()
        .collect();

    // Every single non-Android key from AppSettingsSnapshot must be listed AND settable.
    assert_eq!(listed_keys, desktop_snapshot_keys);
    assert!(listed_keys.len() >= 51, "got {} keys", listed_keys.len());
    for key in &desktop_snapshot_keys {
        assert_eq!(
            canonical_setting_key(key),
            Some(key.as_str()),
            "missing canonical_setting_key for `{key}`"
        );
    }

    // Verify newly added structured keys validate against AppSettingsPatch.
    let (k1, _) = parse_set_params(&serde_json::json!({
        "key": "ocrFormats",
        "value": ["png", "pdf"]
    }))
    .unwrap();
    assert_eq!(k1, "ocrFormats");
    let (k2, _) = parse_set_params(&serde_json::json!({
        "key": "reminder_sound",
        "value": { "mode": "default", "uri": "", "title": "" }
    }))
    .unwrap();
    assert_eq!(k2, "reminderSound");
    let (k3, _) = parse_set_params(&serde_json::json!({
        "key": "alarmSound",
        "value": { "mode": "silent", "uri": "", "title": "" }
    }))
    .unwrap();
    assert_eq!(k3, "alarmSound");
}

#[test]
fn eval_console_load_unload_reload_and_contributions_work_end_to_end() {
    let (mut stage, _vault) = Stage::with_full_runtimes(silent());

    // 1. `eval` prints Polish text and returns a computed value.
    let eval_res = stage.call(
        "eval",
        serde_json::json!({ "code": "print('Zażółć gęślą jaźń'); return 40 + 2" }),
    );
    assert!(eval_res.ok, "{} {}", eval_res.code, eval_res.message);
    assert_eq!(eval_res.result["ok"], true);
    assert_eq!(eval_res.result["value"], 42);
    assert_eq!(
        eval_res.result["printed"],
        serde_json::json!(["Zażółć gęślą jaźń"])
    );

    // 2. `console` returns the numbered console ring buffer and paginates with `since`.
    let console1 = stage.call("console", serde_json::json!({}));
    assert!(console1.ok, "{} {}", console1.code, console1.message);
    let lines = console1.result["lines"].as_array().unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l["text"].as_str() == Some("Zażółć gęślą jaźń")),
        "console lines: {lines:?}"
    );
    let cursor = console1.result["next"].as_u64().unwrap();
    assert!(cursor >= 1);
    let console2 = stage.call("console", serde_json::json!({ "since": cursor }));
    assert!(console2.ok);
    assert_eq!(console2.result["lines"].as_array().unwrap().len(), 0);

    // 3. `load` loads a live Luau extension registering a command, view, and toolbar contribution.
    let luau_src = r#"
        brulion.command("policz", function() return 7 end)
        brulion.view("panel", function()
            return brulion.ui.column({ brulion.ui.heading("Zażółć") })
        end)
        brulion.app.contribute("toolbar", {
            id = "btn-zolc",
            label = "Żółć",
            command = "policz",
        })
    "#;
    let loaded = stage.call(
        "load",
        serde_json::json!({
            "id": "licznik-live",
            "title": "Licznik Żółć",
            "source": luau_src,
            "permissions": "write, app"
        }),
    );
    assert!(loaded.ok, "{} {}", loaded.code, loaded.message);
    assert_eq!(loaded.result["ok"], true);
    assert_eq!(loaded.result["id"], "licznik-live");
    assert_eq!(loaded.result["commands"], serde_json::json!(["policz"]));
    assert_eq!(loaded.result["views"], serde_json::json!(["panel"]));
    assert_eq!(loaded.result["contributions"], 1);

    // 4. `extensions` reports the live extension, and `contributions` exposes its toolbar button.
    let exts = stage.call("extensions", serde_json::json!({}));
    assert!(exts.ok, "{} {}", exts.code, exts.message);
    let listed = exts.result["extensions"].as_array().unwrap();
    assert!(!listed.is_empty());
    for ext in listed {
        assert_eq!(ext["kind"], "builtin", "{ext}");
        assert!(ext["state"].is_string() && ext["hooks"].is_array(), "{ext}");
    }
    assert!(
        exts.result["live"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == "licznik-live")
    );

    let contribs = stage.call("contributions", serde_json::json!({ "slot": "toolbar" }));
    assert!(contribs.ok, "{} {}", contribs.code, contribs.message);
    assert!(
        contribs.result["contributions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["extension"] == "licznik-live" && c["id"] == "btn-zolc"),
        "contributions: {}",
        contribs.result
    );

    let bad_slot = stage.call(
        "contributions",
        serde_json::json!({ "slot": "nieistniejacy" }),
    );
    assert!(!bad_slot.ok);
    assert_eq!(bad_slot.code, control_error::BAD_PARAMS);

    // The window's list has it (it asks after the `extensions.changed` the load emitted), the
    // palette's commands too, and one of them goes to the window to run.
    let overlay = {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch("extensions.list", serde_json::json!({}))
            .unwrap()["overlay"]
            .clone()
    };
    assert_eq!(overlay["live"], serde_json::json!(["licznik-live"]));
    assert_eq!(overlay["commands"][0]["commandId"], "policz");
    assert_eq!(overlay["contributions"][0]["id"], "btn-zolc");
    let palette = stage.call("commands", serde_json::json!({}));
    let entry = |id: &str| -> Option<serde_json::Value> {
        palette.result["commands"]
            .as_array()?
            .iter()
            .find(|c| c["id"] == id)
            .cloned()
    };
    let command = entry("ext.licznik-live.policz").expect("the live command");
    assert_eq!(command["subtitle"], "Licznik Żółć");
    assert!(entry("extview.licznik-live.panel").is_some());
    assert!(entry("ext.silownia.start").is_some());
    assert!(entry("ext.silownia.log-workout").is_none());
    let asked = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    let sink = Arc::clone(&asked);
    tauri::Listener::listen_any(&stage._app, IPC_ACTION_EVENT, move |event| {
        sink.lock()
            .unwrap()
            .push(serde_json::from_str(event.payload()).unwrap());
    });
    let ran = stage.call(
        "command",
        serde_json::json!({ "id": "ext.licznik-live.policz" }),
    );
    assert!(ran.ok, "{} {}", ran.code, ran.message);
    assert_eq!(
        asked.lock().unwrap()[0]["params"],
        serde_json::json!({
            "extensionId": "licznik-live", "commandId": "policz", "viewId": null
        })
    );
    let unknown = stage.call(
        "command",
        serde_json::json!({ "id": "ext.licznik-live.nic" }),
    );
    assert!(!unknown.ok);
    assert_eq!(unknown.code, control_error::NOT_FOUND);

    // 5. Loading invalid Luau returns `ok: false` with `error` & `line`, keeping previous version intact.
    let broken = stage.call(
        "load",
        serde_json::json!({
            "id": "licznik-live",
            "source": "local x = 1\nfunction broken("
        }),
    );
    assert!(broken.ok);
    assert_eq!(broken.result["ok"], false);
    assert!(
        broken.result["error"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    let still_live = stage.call("extensions", serde_json::json!({}));
    assert!(
        still_live.result["live"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["id"] == "licznik-live")
    );

    // 6. `reload` reloads vault extensions while preserving live extensions.
    let reloaded = stage.call("reload", serde_json::json!({}));
    assert!(reloaded.ok, "{} {}", reloaded.code, reloaded.message);
    assert_eq!(reloaded.result["live"], serde_json::json!(["licznik-live"]));

    // 7. `unload` removes the live extension; a second unload returns `not_found`.
    let unloaded = stage.call("unload", serde_json::json!({ "id": "licznik-live" }));
    assert!(unloaded.ok, "{} {}", unloaded.code, unloaded.message);
    assert_eq!(unloaded.result["unloaded"], true);

    let gone = stage.call(
        "command",
        serde_json::json!({ "id": "ext.licznik-live.policz" }),
    );
    assert_eq!(gone.code, control_error::NOT_FOUND);

    let missing = stage.call("unload", serde_json::json!({ "id": "licznik-live" }));
    assert!(!missing.ok);
    assert_eq!(missing.code, control_error::NOT_FOUND);
    assert_eq!(missing.details["live"], serde_json::json!([]));
}

#[test]
fn events_since_and_wait_wakes_on_new_event_without_self_triggering() {
    let (mut stage, _vault) = Stage::with_full_runtimes(silent());

    let initial = stage.call("events", serde_json::json!({}));
    assert!(initial.ok, "{} {}", initial.code, initial.message);
    let since = initial.result["next"].as_u64().unwrap();

    // Calling `events` with `since == next` and a short `wait` must NOT self-trigger on its own poll.
    let empty = stage.call("events", serde_json::json!({ "since": since, "wait": 40 }));
    assert!(empty.ok);
    assert_eq!(empty.result["events"].as_array().unwrap().len(), 0);
    assert_eq!(empty.result["next"].as_u64().unwrap(), since);

    // Long-poll wakes up as soon as another client triggers a change.
    let (waited, set_ans) = stage.serve(move |socket| {
        let sock_wait = socket.clone();
        let waiter = std::thread::spawn(move || {
            ask(
                &sock_wait,
                "events",
                &serde_json::json!({ "since": since, "wait": 5000 }),
                Duration::from_secs(5),
            )
        });
        std::thread::sleep(Duration::from_millis(50));
        let setter = ask(
            &socket,
            "set",
            &serde_json::json!({ "key": "density", "value": "compact" }),
            Duration::from_secs(5),
        );
        (waiter.join().unwrap(), setter)
    });
    assert!(set_ans.ok, "{} {}", set_ans.code, set_ans.message);
    assert!(waited.ok, "{} {}", waited.code, waited.message);
    let new_events = waited.result["events"].as_array().unwrap();
    assert!(!new_events.is_empty());
    assert!(
        new_events
            .iter()
            .all(|ev| ev["id"].as_u64().unwrap_or(0) > since)
    );
}

#[test]
fn revert_filters_by_who_undoes_lifo_and_reports_timeout_when_window_is_silent() {
    let (mut stage, _vault) = Stage::with_full_runtimes(Box::new(|request| {
        Some(Ok(serde_json::json!({
            "handle": request.params["handle"],
            "name": request.params["name"],
            "before": "1",
            "after": request.params["value"],
        })))
    }));

    assert!(
        stage
            .call_as(
                "agent-a",
                "set",
                serde_json::json!({ "key": "density", "value": "compact" })
            )
            .ok
    );
    assert!(
        stage
            .call_as(
                "agent-b",
                "set",
                serde_json::json!({ "key": "vimMode", "value": true })
            )
            .ok
    );
    assert!(
        stage
            .call_as(
                "agent-a",
                "setProperty",
                serde_json::json!({ "handle": "h9", "name": "opacity", "value": "0.3" })
            )
            .ok
    );

    let changes = stage.call("changes", serde_json::json!({}));
    assert!(changes.ok);
    assert_eq!(changes.result["changes"].as_array().unwrap().len(), 3);
    assert!(changes.result["revision"].as_u64().unwrap() >= 3);

    // Revert only `agent-a`: restores density + writes back opacity, leaves `agent-b` untouched.
    let rev_a = stage.call("revert", serde_json::json!({ "who": "agent-a" }));
    assert!(rev_a.ok, "{} {}", rev_a.code, rev_a.message);
    assert_eq!(rev_a.result["undone"], 2);
    assert_eq!(rev_a.result["changes"].as_array().unwrap().len(), 1);
    assert_eq!(rev_a.result["changes"][0]["who"], "agent-b");

    let snap = {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap();
        backend.settings_snapshot()
    };
    assert_eq!(
        serde_json::to_value(snap.density).unwrap(),
        serde_json::json!("comfortable")
    );
    assert!(snap.vim_mode, "agent-b's change must still be active");

    // Now revert remaining changes (agent-b).
    let rev_all = stage.call("revert", serde_json::json!({}));
    assert!(rev_all.ok);
    assert_eq!(rev_all.result["undone"], 1);
    assert_eq!(rev_all.result["changes"].as_array().unwrap().len(), 0);
    let snap_after = {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap();
        backend.settings_snapshot()
    };
    assert!(!snap_after.vim_mode);

    // If the window does not answer setProperty during revert, return TIMEOUT instead of fake ok.
    let mut silent_stage = Stage::new(silent());
    silent_stage.pump.max_wait = Some(Duration::from_millis(40));
    silent_stage.runtime.shared.record_change(
        "setProperty",
        "agent-x",
        Some("opacity".to_owned()),
        serde_json::json!({ "handle": "h1", "name": "opacity", "value": "1" }),
        serde_json::json!({ "handle": "h1", "name": "opacity", "value": "0.2" }),
    );
    let timed_out = silent_stage.call("revert", serde_json::json!({}));
    assert!(!timed_out.ok);
    assert_eq!(timed_out.code, control_error::TIMEOUT);
}

#[test]
fn commands_list_and_command_run_expose_all_ui_only_palette_actions_and_aliases() {
    let mut stage = Stage::new(silent());
    let vault_dir = tempfile::tempdir().unwrap();
    let vault_str = vault_dir.path().to_string_lossy().into_owned();
    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
            .expect("open temp vault");
    }

    // Capture every emitted `IPC_ACTION_EVENT` payload.
    let emitted = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    let emitted_clone = Arc::clone(&emitted);
    tauri::Listener::listen_any(&stage._app, IPC_ACTION_EVENT, move |ev| {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(ev.payload()) {
            emitted_clone.lock().unwrap().push(v);
        }
    });

    let listed = stage.call("commands", serde_json::json!({}));
    assert!(listed.ok, "{} {}", listed.code, listed.message);
    let cmds = listed.result["commands"]
        .as_array()
        .expect("commands array");
    let ids: std::collections::HashSet<&str> =
        cmds.iter().filter_map(|c| c["id"].as_str()).collect();
    // Zero duplicates across backend + UI-only + desktop image commands.
    assert_eq!(ids.len(), cmds.len(), "duplicate command IDs in commands");

    for expected in [
        "open-weekly",
        "open-monthly",
        "open-backups",
        "open-trash",
        "open-drawing",
        "toggle-split",
        "toggle-inspector",
        "toggle-chat-pane",
        "logs-open",
        "page-history",
        "page-qr",
        "show-shortcuts",
        "shortcuts-sheet",
        "resolve-conflicts",
        "global-replace",
        "lock-vault",
        "open-notifications",
        "new-folder",
        "sync-now",
        "vault-copy-image",
        "vault-reveal-image",
        "vault-reveal-path",
        "vault-open-external-file",
    ] {
        assert!(
            ids.contains(expected),
            "app commands must list `{expected}`"
        );
    }

    // Every single UI-only command from `ipcUiCommands.json` must succeed (not `not_found`)
    // and emit an `IPC_ACTION_EVENT` to the WebView.
    for entry in ui_only_commands() {
        let res = stage.call("command", serde_json::json!({ "id": entry.id }));
        assert!(
            res.ok,
            "UI-only command `{}` failed: {} {}",
            entry.id, res.code, res.message
        );
        assert_eq!(res.result["commandId"], entry.id);
        assert_eq!(res.result["uiOnly"], true);
    }

    // Palette aliases resolve to canonical IDs and forward Polish `arg` in `params.arg`.
    let alias_res = stage.call("command", serde_json::json!({ "id": "lifecycle-weekly" }));
    assert!(alias_res.ok, "{} {}", alias_res.code, alias_res.message);
    assert_eq!(alias_res.result["commandId"], "open-weekly");

    let sync_res = stage.call("command", serde_json::json!({ "id": "sync-now" }));
    assert!(sync_res.ok, "{} {}", sync_res.code, sync_res.message);
    assert_eq!(sync_res.result["commandId"], "sync-now");

    // `new-folder` with Polish `arg` creates the folder directly in the vault.
    let folder_res = stage.call(
        "command",
        serde_json::json!({ "id": "new-folder", "arg": "Projekty żółwia" }),
    );
    assert!(folder_res.ok, "{} {}", folder_res.code, folder_res.message);
    assert!(vault_dir.path().join("Projekty żółwia").is_dir());

    // `new-folder` without `arg` forwards the modal trigger to WebView.
    let before_len = emitted.lock().unwrap().len();
    let modal_res = stage.call("command", serde_json::json!({ "id": "new-folder" }));
    assert!(modal_res.ok, "{} {}", modal_res.code, modal_res.message);
    let events = emitted.lock().unwrap();
    assert!(
        events.len() > before_len,
        "new-folder without arg should emit IPC_ACTION_EVENT"
    );
    assert_eq!(events.last().unwrap()["id"], "new-folder");
    assert!(
        events
            .iter()
            .any(|e| e["action"] == "command" && e["id"] == "open-weekly"),
        "expected open-weekly event in {events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| e["action"] == "command" && e["id"] == "sync-now"),
        "expected sync-now event in {events:?}"
    );
}

/// It is another notebook, which only the window may open: it saves what is typed first.
#[test]
fn the_documentation_is_opened_by_the_window() {
    let mut stage = Stage::new(Box::new(|_| {
        Some(Ok(serde_json::json!({
            "route": { "view": "page", "path": "Spis treści.md" },
        })))
    }));
    let vault_dir = tempfile::tempdir().unwrap();
    let vault = vault_dir.path().to_string_lossy().into_owned();
    let handle = stage.handle.clone();
    let backend = |method: &str, params: serde_json::Value| {
        let state = handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend.dispatch(method, params).expect(method)
    };
    backend("vault.open", serde_json::json!({ "path": vault }));
    let before = backend("vault.status", serde_json::json!({}));

    let ids = ["open-docs", "docs.open", "help.docs", "toggle-docs"];
    for id in ids {
        let answer = stage.call("command", serde_json::json!({ "id": id }));
        assert!(answer.ok, "{id}: {} {}", answer.code, answer.message);
        assert_eq!(
            answer.result,
            serde_json::json!({
                "ok": true,
                "id": id,
                "commandId": "open-docs",
                "route": { "view": "page", "path": "Spis treści.md" },
                "message": null,
                "navigate": null,
            })
        );
    }
    let asked = ("toggleDocs".to_owned(), serde_json::json!({}));
    assert_eq!(stage.asked(), vec![asked; ids.len()]);
    let after = backend("vault.status", serde_json::json!({}));
    assert_eq!(after, before, "the shell itself left the notebook");
}

#[test]
fn a_documentation_the_window_did_not_open_is_a_failure() {
    let mut stage = Stage::new(Box::new(|_| {
        Some(Err(MethodFailure::new(
            control_error::FAILED,
            "The notebook that is open was not left",
        )))
    }));
    let answer = stage.call("command", serde_json::json!({ "id": "open-docs" }));
    assert!(!answer.ok);
    assert_eq!(answer.code, control_error::FAILED);
    assert_eq!(answer.message, "The notebook that is open was not left");
}

#[test]
fn command_vault_image_actions_enforce_vault_jail_and_polish_paths() {
    let mut stage = Stage::new(silent());
    let outer = tempfile::tempdir().unwrap();
    let vault_dir = outer.path().join("vault");
    let attachments_dir = vault_dir.join("Załączniki");
    std::fs::create_dir_all(&attachments_dir).unwrap();
    std::fs::create_dir_all(vault_dir.join(".brulion")).unwrap();

    let outside_secret = outer.path().join("secret.png");
    std::fs::write(&outside_secret, b"outside").unwrap();
    std::fs::write(vault_dir.join(".brulion/cache.png"), b"hidden").unwrap();
    std::fs::write(vault_dir.join("Notatka.md"), b"# Notatka").unwrap();
    // A valid vault-relative `.jxl` passes the entire vault jail and reaches the real
    // native copy routine (which returns `needs_fallback_png` cleanly without requiring an
    // X11 display or GTK initialization on headless CI).
    let jxl_rel = "Załączniki/szkic żółwia.jxl";
    std::fs::write(vault_dir.join(jxl_rel), b"not-a-pixbuf").unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside_secret, attachments_dir.join("symlink_escape.png"))
            .unwrap();
    }

    let vault_str = vault_dir.to_string_lossy().into_owned();
    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
            .expect("open temp vault");
    }

    // Missing `arg` is rejected cleanly.
    for cmd in ["vault-copy-image", "vault-reveal-image"] {
        let missing = stage.call("command", serde_json::json!({ "id": cmd }));
        assert!(!missing.ok);
        assert_eq!(missing.code, control_error::BAD_PARAMS);
        assert_eq!(missing.details["param"], "arg");
    }

    // Vault-jail attacks MUST be refused with `bad_params` (never `ok`).
    for bad_path in [
        "../secret.png",
        "/etc/passwd",
        ".brulion/cache.png",
        "Notatka.md",
        "Załączniki/symlink_escape.png",
    ] {
        let copy_bad = stage.call(
            "command",
            serde_json::json!({ "id": "vault-copy-image", "arg": bad_path }),
        );
        assert!(!copy_bad.ok, "copy should reject `{bad_path}`");
        assert_eq!(
            copy_bad.code,
            control_error::BAD_PARAMS,
            "{bad_path}: {copy_bad:?}"
        );

        let reveal_bad = stage.call(
            "command",
            serde_json::json!({ "id": "vault-reveal-image", "arg": bad_path }),
        );
        assert!(!reveal_bad.ok, "reveal should reject `{bad_path}`");
        assert_eq!(
            reveal_bad.code,
            control_error::BAD_PARAMS,
            "{bad_path}: {reveal_bad:?}"
        );
    }

    // Inline prefix form (`vault-copy-image:<relPath>`) also enforces the same vault jail.
    let prefix_bad = stage.call(
        "command",
        serde_json::json!({ "id": "vault-copy-image:../secret.png" }),
    );
    assert!(!prefix_bad.ok);
    assert_eq!(prefix_bad.code, control_error::BAD_PARAMS);

    // Non-existent Polish image maps ENOENT -> `not_found`.
    let enoent = stage.call(
        "command",
        serde_json::json!({
            "id": "vault-copy-image",
            "arg": "Załączniki/nie-ma-żółwia.png"
        }),
    );
    assert!(!enoent.ok);
    assert_eq!(enoent.code, control_error::NOT_FOUND, "{enoent:?}");

    // Valid Polish path inside vault passes vault jail and reaches `vault_copy_image`,
    // reporting `needs_fallback_png` honestly as `failed` (never a fake `{ ok: true }`).
    let jxl = stage.call(
        "command",
        serde_json::json!({ "id": "vault-copy-image", "arg": jxl_rel }),
    );
    assert!(!jxl.ok, "un-decodable .jxl must not fake ok=true");
    assert_eq!(jxl.code, control_error::FAILED, "{jxl:?}");
    assert_eq!(jxl.details["status"], "needs_fallback_png");
    assert_eq!(jxl.details["needsFallbackPng"], true);
    assert_eq!(jxl.details["path"], jxl_rel);
}

#[test]
fn vault_os_commands_enforce_vault_jail_and_app_lock() {
    let mut stage = Stage::new(Box::new(|_| None));
    let root = tempfile::tempdir().unwrap();
    let vault_dir = root.path().join("vault");
    let outside_dir = root.path().join("outside");
    let folder = vault_dir.join("Projekty");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(vault_dir.join(".brulion")).unwrap();
    std::fs::create_dir_all(vault_dir.join(".git")).unwrap();
    std::fs::create_dir_all(vault_dir.join(".trash")).unwrap();
    std::fs::create_dir_all(&outside_dir).unwrap();
    let outside_secret = outside_dir.join("secret.md");
    std::fs::write(&outside_secret, b"tajne").unwrap();
    std::fs::write(vault_dir.join(".brulion/config.json"), b"{}").unwrap();
    std::fs::write(vault_dir.join(".git/config"), b"").unwrap();
    std::fs::write(vault_dir.join(".trash/old.md"), b"old").unwrap();
    std::fs::write(folder.join("Żółw.md"), b"# \xC5\xBB\xC3\xB3\xC5\x82w\n").unwrap();

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside_secret, folder.join("escape.md")).unwrap();
        std::os::unix::fs::symlink(
            vault_dir.join(".brulion/config.json"),
            folder.join("hidden_escape.md"),
        )
        .unwrap();
    }

    let vault_str = vault_dir.to_string_lossy().into_owned();
    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch("vault.open", serde_json::json!({ "path": vault_str }))
            .expect("open temp vault");
    }

    // Missing `arg` is rejected cleanly.
    for cmd in ["vault-reveal-path", "vault-open-external-file"] {
        let missing = stage.call("command", serde_json::json!({ "id": cmd }));
        assert!(!missing.ok);
        assert_eq!(missing.code, control_error::BAD_PARAMS);
        assert_eq!(missing.details["param"], "arg");
    }

    // Vault-jail attacks MUST be refused with `bad_params`.
    for bad_path in [
        "../outside/secret.md",
        "..\\outside\\secret.md",
        "%2e%2e/outside/secret.md",
        "/etc/passwd",
        ".brulion/config.json",
        ".git/config",
        ".trash/old.md",
        "Projekty/escape.md",
        "Projekty/hidden_escape.md",
    ] {
        for cmd in ["vault-reveal-path", "vault-open-external-file"] {
            let res = stage.call("command", serde_json::json!({ "id": cmd, "arg": bad_path }));
            assert!(!res.ok, "{cmd} should reject `{bad_path}`");
            assert_eq!(
                res.code,
                control_error::BAD_PARAMS,
                "{cmd} `{bad_path}`: {res:?}"
            );
        }
    }

    // Inline prefix form also enforces the vault jail.
    let prefix_bad = stage.call(
        "command",
        serde_json::json!({ "id": "vault-reveal-path:.brulion/config.json" }),
    );
    assert!(!prefix_bad.ok);
    assert_eq!(prefix_bad.code, control_error::BAD_PARAMS);

    // Non-existent Polish note maps ENOENT -> `not_found`.
    let enoent = stage.call(
        "command",
        serde_json::json!({ "id": "vault-reveal-path", "arg": "Projekty/Nie-ma-żółwia.md" }),
    );
    assert!(!enoent.ok);
    assert_eq!(enoent.code, control_error::NOT_FOUND, "{enoent:?}");

    // Directories are refused by `vault-open-external-file`.
    let dir_err = stage.call(
        "command",
        serde_json::json!({ "id": "vault-open-external-file", "arg": "Projekty" }),
    );
    assert!(!dir_err.ok);
    assert_eq!(dir_err.code, control_error::BAD_PARAMS, "{dir_err:?}");

    // App Lock refuses both commands.
    {
        let state = stage.handle.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap();
        backend
            .dispatch(
                "lock.configure",
                serde_json::json!({ "newPassphrase": "test-pin-1234" }),
            )
            .expect("configure lock");
        backend
            .dispatch("lock.lock", serde_json::json!({}))
            .expect("lock app");
    }
    for cmd in ["vault-reveal-path", "vault-open-external-file"] {
        let locked = stage.call(
            "command",
            serde_json::json!({ "id": cmd, "arg": "Projekty/Żółw.md" }),
        );
        assert!(!locked.ok, "{cmd} must refuse while locked");
        assert!(
            matches!(locked.code.as_str(), "locked" | "refused"),
            "{cmd} unexpected code while locked: {locked:?}"
        );
    }
}

#[test]
fn brulion_app_eval_reads_live_state_commands_settings_and_applies_actions() {
    let (mut stage, vault_dir) = Stage::with_full_runtimes(Box::new(|request| {
        if request.method == UI_STATE_METHOD {
            return Some(Ok(serde_json::json!({
                "currentRoute": { "view": "page", "path": "Żółw.md" },
                "window": { "width": 1280, "height": 800, "visible": true, "active": true },
                "touchUi": false,
            })));
        }
        None
    }));
    // Seed a Polish page and report live UI state as the main window does.
    std::fs::write(vault_dir.path().join("Żółw.md"), "# Żółw\nLinia druga\n")
        .expect("write Polish page");
    {
        let backend = stage.handle.state::<Mutex<AppBackend>>();
        let mut b = backend.lock().unwrap();
        b.on_extension_writes(&vault_dir.path().to_string_lossy(), &["Żółw.md".to_owned()]);
        let _ = b.drain_events();
    }
    stage.runtime.report_ui_state(UiLiveState {
        destination: "page".to_owned(),
        page_id: "Żółw.md".to_owned(),
        page_title: "Żółw".to_owned(),
        focused: true,
        ..UiLiveState::default()
    });

    let emitted_actions = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    let emitted_shell = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
    {
        let sink = Arc::clone(&emitted_actions);
        tauri::Listener::listen_any(&stage._app, IPC_ACTION_EVENT, move |ev| {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(ev.payload()) {
                sink.lock().unwrap().push(v);
            }
        });
    }
    {
        let sink = Arc::clone(&emitted_shell);
        tauri::Listener::listen_any(&stage._app, SHELL_EVENT, move |ev| {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(ev.payload()) {
                sink.lock().unwrap().push(v);
            }
        });
    }

    // 1. `brulion.app.state()` must reflect live view, page, dark flag, and language — not constants.
    let st = stage.call(
        "eval",
        serde_json::json!({ "code": "return brulion.app.state()" }),
    );
    assert!(
        st.ok && st.result["ok"] == true,
        "state eval failed: {st:?}"
    );
    let state_val = &st.result["value"];
    assert_eq!(
        state_val["view"], "page",
        "expected live view, got: {state_val}"
    );
    assert_eq!(
        state_val["path"], "Żółw.md",
        "expected live path, got: {state_val}"
    );
    assert_eq!(
        state_val["page"], "Żółw",
        "expected live page, got: {state_val}"
    );
    assert_eq!(
        state_val["dark"], true,
        "expected live dark=true, got: {state_val}"
    );

    // 2. `brulion.app.commands()` must return live palette commands (non-empty).
    let cmds = stage.call(
        "eval",
        serde_json::json!({ "code": "return brulion.app.commands()" }),
    );
    assert!(
        cmds.ok && cmds.result["ok"] == true,
        "commands eval failed: {cmds:?}"
    );
    let cmd_arr = cmds.result["value"].as_array().expect("commands array");
    assert!(
        !cmd_arr.is_empty() && cmd_arr.iter().any(|c| c["id"] == "go-tasks"),
        "expected live palette commands including go-tasks, got: {cmd_arr:?}"
    );

    // 3. `brulion.app.settings()` must include device (`theme`) AND notebook (`weekStartsOn`)
    //    settings, while excluding App Lock / encryption / remote control / secrets.
    let settings = stage.call(
        "eval",
        serde_json::json!({ "code": "return brulion.app.settings()" }),
    );
    assert!(
        settings.ok && settings.result["ok"] == true,
        "settings eval failed: {settings:?}"
    );
    let list = settings.result["value"].as_array().expect("settings array");
    assert!(
        list.iter()
            .any(|s| s["key"] == "theme" && s["scope"] == "device"),
        "expected device setting `theme`, got: {list:?}"
    );
    assert!(
        list.iter()
            .any(|s| s["key"] == "weekStartsOn" && s["scope"] == "notebook"),
        "expected notebook setting `weekStartsOn`, got: {list:?}"
    );
    for forbidden in [
        "biometricUnlock",
        "screenSecurity",
        "backgroundLockMinutes",
        "encryptionKeyTimeoutMinutes",
        "webPicturesShown",
        "autoLoadXEmbeds",
        "autoLoadYouTubeEmbeds",
        "autoLoadMediaEmbeds",
        "autoLoadSocialEmbeds",
        "autoLoadLinkPreviews",
        "autoSaveLinksOffline",
        "followsOutsideLinks",
    ] {
        assert!(
            !list.iter().any(|s| s["key"] == forbidden),
            "sensitive setting `{forbidden}` must not appear in brulion.app.settings()"
        );
    }

    // 4. `get("theme")` and `set("theme", "light")` must read & apply to real AppBackend.
    let before_theme = stage.call(
        "eval",
        serde_json::json!({ "code": "return brulion.app.get(\"theme\")" }),
    );
    assert!(
        before_theme.ok && before_theme.result["ok"] == true,
        "get(theme) failed: {before_theme:?}"
    );

    let set_theme = stage.call(
        "eval",
        serde_json::json!({
            "code": "brulion.app.set(\"theme\", \"light\")\nreturn brulion.app.get(\"theme\") .. \"|\" .. tostring(brulion.app.state().dark)"
        }),
    );
    assert!(
        set_theme.ok && set_theme.result["ok"] == true,
        "set(theme) failed: {set_theme:?}"
    );
    assert_eq!(set_theme.result["value"], "light|false");
    let app_settings = stage.call("settings", serde_json::json!({}));
    assert!(app_settings.ok);
    let mode_row = app_settings.result["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["key"] == "themeMode")
        .expect("themeMode row");
    assert_eq!(mode_row["value"], "light");

    // 5. `navigate("calendar")`, `open("Żółw", { line = 2 })`, `run("go.tasks")`, `back()`,
    //    and `toast(...)` must all take effect after the call returns.
    let nav = stage.call(
        "eval",
        serde_json::json!({ "code": "brulion.app.navigate(\"calendar\")" }),
    );
    assert!(
        nav.ok && nav.result["ok"] == true,
        "navigate failed: {nav:?}"
    );

    let opened = stage.call(
        "eval",
        serde_json::json!({ "code": "brulion.app.open(\"Żółw\", { line = 2 })" }),
    );
    assert!(
        opened.ok && opened.result["ok"] == true,
        "open failed: {opened:?}"
    );

    let ran = stage.call(
        "eval",
        serde_json::json!({ "code": "brulion.app.run(\"go.tasks\")" }),
    );
    assert!(ran.ok && ran.result["ok"] == true, "run failed: {ran:?}");

    let went_back = stage.call("eval", serde_json::json!({ "code": "brulion.app.back()" }));
    assert!(
        went_back.ok && went_back.result["ok"] == true,
        "back failed: {went_back:?}"
    );

    let toasted = stage.call(
        "eval",
        serde_json::json!({ "code": "brulion.app.toast(\"Gotowe żółw\", { tone = \"success\" })" }),
    );
    assert!(
        toasted.ok && toasted.result["ok"] == true,
        "toast failed: {toasted:?}"
    );

    let actions = emitted_actions.lock().unwrap().clone();
    assert!(
        actions
            .iter()
            .any(|a| a["action"] == "navigate" && a["destination"] == "calendar"),
        "expected navigate calendar action, got: {actions:?}"
    );
    assert!(
        actions
            .iter()
            .any(|a| a["action"] == "open" && a["path"] == "Żółw.md"),
        "expected open Żółw.md action, got: {actions:?}"
    );
    assert!(
        actions
            .iter()
            .any(|a| a["action"] == "command" && a["id"] == "nav-back"),
        "expected nav-back action, got: {actions:?}"
    );

    let shell_events = emitted_shell.lock().unwrap().clone();
    assert!(
        shell_events
            .iter()
            .any(|e| e["type"] == "navigate" && e["target"]["destination"] == "tasks"),
        "expected ShellEvent::Navigate to tasks from run(\"go.tasks\"), got: {shell_events:?}"
    );
    assert!(
        shell_events.iter().any(|e| e["type"] == "toast"
            && e["message"] == "Gotowe żółw"
            && e["tone"] == "success"),
        "expected ShellEvent::Toast with tone success, got: {shell_events:?}"
    );

    // 6. Unknown command in `run` must error with a nearest-command suggestion.
    let bad_run = stage.call(
        "eval",
        serde_json::json!({ "code": "brulion.app.run(\"go.task\")" }),
    );
    assert!(
        bad_run.ok && bad_run.result["ok"] == false,
        "unknown command must fail: {bad_run:?}"
    );
    assert!(
        bad_run.result["error"]
            .as_str()
            .unwrap_or("")
            .contains("go-tasks")
            || bad_run.result["error"]
                .as_str()
                .unwrap_or("")
                .contains("go.tasks"),
        "expected nearest command suggestion, got: {bad_run:?}"
    );
}

#[test]
fn stage1_live_wasm_load_inspect_docs_and_unload_over_ipc() {
    let fixture_bytes = std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm"),
    )
    .expect("read example_hello.wasm fixture");
    let valid_b64 = brulion_crypto::encode_base64(&fixture_bytes);

    let (mut stage, _vault) = Stage::with_full_runtimes(silent());

    // 1. Load live WASM plugin over the real control socket (runs brulion-ipc check_request).
    let loaded = stage.call(
        "load",
        serde_json::json!({
            "id": "pk-stage1-ipc",
            "title": "Wtyczka Żółć",
            "wasmBase64": valid_b64,
            "permissions": ["write"],
        }),
    );
    assert!(loaded.ok, "{} {}", loaded.code, loaded.message);
    assert_eq!(loaded.result["ok"], true);
    assert_eq!(loaded.result["abiVersion"], 1);
    let gen1 = loaded.result["generation"].as_u64().expect("gen 1");
    assert!(gen1 >= 1);

    // 2. runtimeInspect exposes the live ephemeral WASM plugin and ABI [1, 2].
    let inspect1 = stage.call("runtimeInspect", serde_json::json!({}));
    assert!(inspect1.ok, "{} {}", inspect1.code, inspect1.message);
    assert_eq!(inspect1.result["abiSupported"], serde_json::json!([1, 2]));
    let live1 = inspect1.result["plugins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "pk-stage1-ipc")
        .expect("pk-stage1-ipc in runtimeInspect");
    assert_eq!(live1["ephemeral"], true);
    assert_eq!(live1["generation"].as_u64(), Some(gen1));

    // 3. Failed reload keeps gen 1 active.
    let bad = stage.call(
        "load",
        serde_json::json!({
            "id": "pk-stage1-ipc",
            "title": "Broken",
            "wasmBase64": brulion_crypto::encode_base64(b"not-a-wasm-binary"),
            "permissions": ["write"],
        }),
    );
    assert!(bad.ok, "{} {}", bad.code, bad.message);
    assert_eq!(bad.result["ok"], false);
    assert_eq!(bad.result["generation"].as_u64(), Some(gen1));

    // 4. Reload advances generation; pluginDocsList & pluginDocsRead return Polish title and reject traversal.
    let reloaded = stage.call(
        "load",
        serde_json::json!({
            "id": "pk-stage1-ipc",
            "title": "Wtyczka Żółć v2",
            "wasmBase64": valid_b64,
            "permissions": ["write"],
        }),
    );
    assert!(reloaded.ok, "{} {}", reloaded.code, reloaded.message);
    assert_eq!(reloaded.result["ok"], true);
    assert!(reloaded.result["generation"].as_u64().unwrap() > gen1);

    let docs_list = stage.call("pluginDocsList", serde_json::json!({}));
    assert!(docs_list.ok, "{} {}", docs_list.code, docs_list.message);
    assert!(
        docs_list.result["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["id"] == "pk-stage1-ipc")
    );

    let doc_read = stage.call(
        "pluginDocsRead",
        serde_json::json!({ "id": "pk-stage1-ipc", "outline": false }),
    );
    assert!(doc_read.ok, "{} {}", doc_read.code, doc_read.message);
    assert!(
        doc_read.result["content"]
            .as_str()
            .unwrap_or("")
            .contains("Wtyczka Żółć v2")
    );

    let bad_topic = stage.call(
        "pluginDocsRead",
        serde_json::json!({ "id": "pk-stage1-ipc", "topic": "../secret" }),
    );
    assert!(!bad_topic.ok, "path traversal topic must be rejected");

    // 5. Unload removes the live WASM plugin.
    let unloaded = stage.call("unload", serde_json::json!({ "id": "pk-stage1-ipc" }));
    assert!(unloaded.ok, "{} {}", unloaded.code, unloaded.message);
    assert_eq!(unloaded.result["unloaded"], true);
    let inspect_after = stage.call("runtimeInspect", serde_json::json!({}));
    assert!(inspect_after.ok);
    assert!(
        !inspect_after.result["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "pk-stage1-ipc")
    );
}
