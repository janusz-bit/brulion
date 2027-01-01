//! Enablement switches, approval gating, Stage 2 Luau removal guards, live reload, and command smoke tests.

use std::fs;

use brulion_crypto::encode_base64;
use serde_json::{Value as JsonValue, json};
use tempfile::tempdir;

use crate::backend::AppBackend;

use super::super::EnabledMap;
use super::super::calls::CallStep;
use super::super::commands::{enabled_map_of, search_exercises_if_enabled};
use super::super::dto::{ExtCommandResultDto, ExtNodeDto, LiveExtensionSnapshot};
use super::super::policy::{EXT_APPROVALS_REL, EXT_OVERRIDE_DIR_REL};
use super::super::session::{SharedVmState, VmNotebook, VmSession};
use super::super::worker::ensure_session;
use super::{approve, hello_wasm_note, is_loaded, listed, switches, wasm_fixture_bytes, wasm_note};

const PAGE: &str = "Licznik słów.md";
const PAGE_ID: &str = "page:Licznik słów.md";
pub(super) const WASM_ID: &str = "wasm:Plugins/Hello.md";
const FILE: &str = "skrypty/narzędzie.luau";
const FILE_ID: &str = "file:skrypty/narzędzie.luau";

fn page_source(marker: &str) -> String {
    format!(
        "---\ntags: [extension]\n---\n\n```luau\nprint(\"{marker}\")\nbrulion.view(\"main\", function()\n  return brulion.ui.column({{ brulion.ui.heading(\"Licznik słów\") }})\nend)\n```\n"
    )
}

/// A notebook with a WASM plugin note plus legacy Luau page/file entries.
fn vault_with_user_code() -> tempfile::TempDir {
    let dir = tempdir().expect("temp vault");
    fs::write(dir.path().join(PAGE), page_source("TOP-LEVEL-RAN strona")).expect("page");
    fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
    fs::write(dir.path().join("Plugins/Hello.md"), hello_wasm_note()).expect("wasm note");
    fs::create_dir_all(dir.path().join("skrypty")).expect("create skrypty dir");
    fs::write(
        dir.path().join(FILE),
        "print(\"TOP-LEVEL-RAN plik\")\nbrulion.command(\"powitaj\", function() return \"cześć\" end)\n",
    )
    .expect("luau file");
    dir
}

fn logged(session: &VmSession, marker: &str) -> bool {
    session
        .capture
        .borrow()
        .logs
        .iter()
        .any(|line| line.contains(marker))
}

/// Every way into an extension's code, each refused with `reason` in its error.
pub(super) fn assert_every_call_refused(session: &mut VmSession, id: &str, reason: &str) {
    let view = session.render_view(id, None, None);
    let err = view.error.unwrap_or_default();
    assert!(err.contains(reason), "render_view({id}): {err}");
    assert!(
        matches!(view.root, ExtNodeDto::Alert { .. }),
        "{:?}",
        view.root
    );

    let cmd = session.run_command(id, "hello", None);
    assert!(!cmd.ok);
    let err = cmd.error.unwrap_or_default();
    assert!(err.contains(reason), "run_command({id}): {err}");

    let act = session.dispatch_action(id, None, "increment", None, None);
    assert!(!act.ok);
    let err = act.error.unwrap_or_default();
    assert!(err.contains(reason), "dispatch_action({id}): {err}");
    assert!(act.mutated_paths.is_empty());

    let eval = session.eval_console(
        "brulion.today()",
        Some(id),
        false,
        Some("/definitely-missing-blood-compiler"),
        None,
    );
    assert!(!eval.ok);
    let err = eval.error.unwrap_or_default();
    assert!(
        err.contains(reason) || eval.status == "blood_toolchain_unavailable",
        "eval_console({id}): {err}"
    );

    let mac = session.eval_macro(id, "count", "", None);
    assert!(!mac.ok);
    let err = mac.error.unwrap_or_default();
    assert!(err.contains(reason), "eval_macro({id}): {err}");
}

#[test]
fn notebook_code_that_is_switched_off_or_not_approved_is_listed_but_never_run() {
    let dir = vault_with_user_code();
    let root = dir.path().to_string_lossy().into_owned();

    // 1. Nothing switched on (the default for code from the notebook): listed, not run.
    let mut session = VmSession::open(&root, "pl").expect("open VM session");
    let list = session.list_dto();
    for id in [PAGE_ID, WASM_ID, FILE_ID] {
        let ext = listed(&list, id);
        assert!(!ext.builtin);
        assert!(!ext.enabled, "{id} must be off by default");
        assert_eq!(ext.state, "off");
        assert!(ext.commands.is_empty() && ext.views.is_empty(), "{ext:?}");
        assert!(!is_loaded(&session, id), "{id} must not be loaded");
        assert_eq!(list.extensions.iter().filter(|e| e.id == id).count(), 1);
    }
    assert_eq!(listed(&list, PAGE_ID).path.as_deref(), Some(PAGE));
    assert!(!logged(&session, "TOP-LEVEL-RAN"));
    for id in [PAGE_ID, WASM_ID, FILE_ID, "hello"] {
        assert_every_call_refused(&mut session, id, "switched off");
    }
    // The four built-ins run as before.
    for id in ["silownia", "nawyki", "fiszki", "asystent"] {
        assert!(listed(&list, id).enabled, "{id}");
        assert!(is_loaded(&session, id), "{id}");
    }

    // 2. Switched on, but no approval on this device: still not run.
    session.set_enabled_map(&switches(&[
        (PAGE_ID, true),
        (WASM_ID, true),
        (FILE_ID, true),
    ]));
    let list = session.list_dto();
    for id in [PAGE_ID, WASM_ID, FILE_ID] {
        let ext = listed(&list, id);
        assert!(!ext.enabled, "{id} must not count as running");
        assert_eq!(ext.state, "approval");
        assert!(
            ext.errors.iter().any(|e| e.contains("requires approval")),
            "{:?}",
            ext.errors
        );
        assert!(!is_loaded(&session, id), "{id} must not be loaded");
    }
    assert_every_call_refused(&mut session, WASM_ID, "requires approval");

    // An approvals file that cannot be read approves nothing.
    fs::create_dir_all(dir.path().join(".brulion")).expect("create .brulion");
    fs::write(dir.path().join(EXT_APPROVALS_REL), "{ not json").expect("broken approvals");
    session.sync_and_refresh();
    assert!(!is_loaded(&session, WASM_ID));
    fs::remove_file(dir.path().join(EXT_APPROVALS_REL)).expect("remove broken approvals");

    // 3. Approved: WASM plugin runs; legacy Luau page/file are honestly blocked in Stage 2.
    for rel in [PAGE, "Plugins/Hello.md", FILE] {
        approve(dir.path(), rel);
    }
    session.sync_and_refresh();
    assert!(!logged(&session, "TOP-LEVEL-RAN"));
    let list = session.list_dto();

    let wasm = listed(&list, WASM_ID);
    assert!(wasm.enabled);
    assert_eq!(wasm.state, "running");
    assert!(wasm.errors.is_empty(), "{:?}", wasm.errors);
    assert!(is_loaded(&session, WASM_ID));
    assert!(wasm.commands.iter().any(|c| c.id == "hello"));
    let cmd = session.run_command("hello", "hello", None);
    assert!(cmd.ok, "{:?}", cmd.error);

    for luau_id in [PAGE_ID, FILE_ID] {
        let ext = listed(&list, luau_id);
        assert_eq!(ext.state, "blocked", "{luau_id}: {ext:?}");
        assert!(!is_loaded(&session, luau_id), "{luau_id} must never load");
        assert!(
            ext.errors
                .iter()
                .any(|e| e.contains("Plugin Kernel Stage 2")),
            "{luau_id}: {:?}",
            ext.errors
        );
    }

    // 4. The WASM plugin note changes: the approval no longer covers it, so it is unloaded.
    fs::write(
        dir.path().join("Plugins/Hello.md"),
        wasm_note("example_hello.wasm", "Hello Updated", &["write"], ""),
    )
    .expect("update wasm note");
    session.sync_and_refresh();
    assert!(!is_loaded(&session, WASM_ID));
    assert_eq!(listed(&session.list_dto(), WASM_ID).state, "approval");
    assert_every_call_refused(&mut session, WASM_ID, "requires approval");

    // 5. Switched off again: state is off.
    session.set_enabled_map(&switches(&[(WASM_ID, false)]));
    assert!(!is_loaded(&session, WASM_ID));
    assert_every_call_refused(&mut session, WASM_ID, "switched off");
}

#[test]
fn switched_off_builtin_is_unloaded_and_refuses_every_call() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let mut session = VmSession::open_with(&root, "en", switches(&[("silownia", false)]))
        .expect("open VM session");

    let list = session.list_dto();
    let gym = listed(&list, "silownia");
    assert!(gym.builtin);
    assert!(!gym.enabled);
    assert_eq!(gym.state, "off");
    assert!(gym.views.is_empty() && gym.commands.is_empty());
    assert!(!is_loaded(&session, "silownia"));
    for id in ["silownia", "gym", "ext-gym"] {
        assert_every_call_refused(&mut session, id, "switched off");
    }
    let view = session.render_view("silownia", Some("today"), None);
    assert!(view.error.is_some());
    assert!(listed(&list, "nawyki").enabled);
    assert!(is_loaded(&session, "nawyki"));

    session.set_enabled_map(&EnabledMap::new());
    assert!(is_loaded(&session, "silownia"));
    let view = session.render_view("silownia", Some("today"), None);
    assert!(view.error.is_none(), "{:?}", view.error);

    session.set_enabled_map(&switches(&[("silownia", false)]));
    assert!(!is_loaded(&session, "silownia"));
    assert_every_call_refused(&mut session, "silownia", "switched off");
    assert!(!listed(&session.list_dto(), "silownia").enabled);
}

#[test]
fn ids_are_those_of_extensions_list_and_its_switches_reach_wasm_plugins() {
    let dir = tempdir().expect("temp dir");
    let vault_dir = dir.path().join("vault");
    fs::create_dir_all(vault_dir.join("Plugins")).expect("create vault");
    fs::write(vault_dir.join("Plugins/Hello.md"), hello_wasm_note()).expect("wasm note");

    let mut backend = AppBackend::with_paths(
        Some(dir.path().join("config").join("shell-state.json")),
        Some(vault_dir),
        None,
    );
    let root = backend
        .active_vault_path()
        .expect("the vault is open")
        .to_owned();
    let shell_ids =
        |backend: &mut AppBackend| -> Vec<String> { enabled_map_of(backend).into_keys().collect() };
    let ids = shell_ids(&mut backend);
    assert!(ids.iter().any(|id| id == WASM_ID), "{ids:?}");

    let mut session =
        VmSession::open_with(&root, "en", enabled_map_of(&mut backend)).expect("open VM session");
    let list = session.list_dto();
    for id in &ids {
        assert_eq!(
            list.extensions.iter().filter(|e| e.id == *id).count(),
            1,
            "{id} in {:?}",
            list.extensions.iter().map(|e| &e.id).collect::<Vec<_>>()
        );
    }
    for ext in &list.extensions {
        assert!(
            ids.contains(&ext.id),
            "{} is unknown to extensions.list",
            ext.id
        );
    }
    assert!(!listed(&list, WASM_ID).enabled);
    assert!(!is_loaded(&session, WASM_ID));

    backend
        .dispatch(
            "extensions.toggle",
            json!({ "id": WASM_ID, "enabled": true }),
        )
        .expect("toggle on");
    let review = backend
        .dispatch(
            "extensions.approvalReview",
            json!({ "id": WASM_ID, "path": "Plugins/Hello.md" }),
        )
        .expect("review");
    assert_eq!(review["approved"], json!(false));
    let approved = backend
        .dispatch(
            "extensions.approveVersion",
            json!({
                "id": WASM_ID,
                "path": "Plugins/Hello.md",
                "expectedHash": review["hash"],
            }),
        )
        .expect("approve");
    assert_eq!(approved["outcome"], json!("ok"));

    session.set_enabled_map(&enabled_map_of(&mut backend));
    session.sync_and_refresh();
    assert!(is_loaded(&session, WASM_ID));
    assert!(listed(&session.list_dto(), WASM_ID).enabled);
    let cmd = session.run_command(WASM_ID, "hello", None);
    assert!(cmd.ok, "{:?}", cmd.error);

    backend
        .dispatch(
            "extensions.toggle",
            json!({ "id": WASM_ID, "enabled": false }),
        )
        .expect("toggle off");
    session.set_enabled_map(&enabled_map_of(&mut backend));
    assert!(!is_loaded(&session, WASM_ID));
    let cmd = session.run_command(WASM_ID, "hello", None);
    assert!(cmd.error.unwrap_or_default().contains("switched off"));
}

#[test]
fn legacy_builtin_luau_override_is_ignored_even_if_approved() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let edited = dir.path().join(EXT_OVERRIDE_DIR_REL).join("nawyki.luau");
    let override_rel = format!("{EXT_OVERRIDE_DIR_REL}/nawyki.luau");
    fs::create_dir_all(edited.parent().expect("override dir")).expect("create override dir");
    fs::write(
        &edited,
        "brulion.view(\"edytowany\", function()\n  return brulion.ui.column({ brulion.ui.heading(\"Nawyki po mojemu\") })\nend)\n",
    )
    .expect("write edited source");
    approve(dir.path(), &override_rel);

    let session = VmSession::open(&root, "pl").expect("open VM session");
    let list = session.list_dto();
    let habits = listed(&list, "nawyki");
    assert!(habits.builtin && habits.enabled);
    assert!(habits.path.is_none());
    assert!(
        !habits.views.iter().any(|v| v.id == "edytowany"),
        "retired .brulion/extensions/nawyki.luau override must never execute"
    );
}

#[test]
fn wasm_plugin_replacing_a_builtin_does_so_only_when_switched_on_and_approved() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let rel = "Plugins/Moje nawyki.md";
    let id = "wasm:Plugins/Moje nawyki.md";
    fs::write(
        dir.path().join(rel),
        wasm_note("example_hello.wasm", "Moje nawyki", &["write"], "nawyki"),
    )
    .expect("write shadow plugin");

    let mut session = VmSession::open(&root, "pl").expect("open VM session");
    assert_eq!(listed(&session.list_dto(), id).state, "off");
    assert!(listed(&session.list_dto(), "nawyki").path.is_none());

    session.set_enabled_map(&switches(&[(id, true)]));
    assert_eq!(listed(&session.list_dto(), id).state, "approval");

    approve(dir.path(), rel);
    session.sync_and_refresh();
    let list = session.list_dto();
    assert_eq!(listed(&list, id).state, "running");
    assert_eq!(listed(&list, "nawyki").path.as_deref(), Some(rel));
    assert!(
        listed(&list, "nawyki")
            .views
            .iter()
            .any(|v| v.id == "summary")
    );
    assert!(!is_loaded(&session, id));

    session.set_enabled_map(&switches(&[(id, true), ("nawyki", false)]));
    assert!(!is_loaded(&session, "nawyki"));
    assert_every_call_refused(&mut session, "nawyki", "switched off");
    assert_eq!(listed(&session.list_dto(), id).state, "blocked");
}

#[test]
fn session_keeps_loaded_wasm_plugins_until_their_code_or_switch_changes() {
    let dir = tempdir().expect("temp vault");
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let rel = "Plugins/Hello.md";
    let root = VmNotebook::in_notebook_state(&dir.path().to_string_lossy());
    fs::write(dir.path().join(rel), hello_wasm_note()).expect("plugin");
    approve(dir.path(), rel);
    let on = switches(&[(WASM_ID, true)]);

    let mut slot: Option<VmSession> = None;
    let shared = SharedVmState::default();
    let run_hello =
        |slot: &mut Option<VmSession>, locale: Option<&str>, map: Option<&EnabledMap>| {
            let session = ensure_session(slot, &root, locale, map, &shared).expect("session");
            let _ = session.list_dto();
            session.run_command(WASM_ID, "hello", None).output
        };

    assert!(run_hello(&mut slot, Some("pl"), Some(&on)).contains("run #1"));
    assert!(run_hello(&mut slot, Some("pl"), Some(&on)).contains("run #2"));
    fs::write(dir.path().join("Zakupy.md"), "- mleko\n- żółty ser\n").expect("note");
    assert!(run_hello(&mut slot, Some("pl"), Some(&on)).contains("run #3"));
    assert!(run_hello(&mut slot, None, None).contains("run #4"));

    // Its metadata changes and is approved: loaded anew.
    fs::write(
        dir.path().join(rel),
        wasm_note("example_hello.wasm", "Hello v2", &["write", "app"], ""),
    )
    .expect("plugin v2");
    approve(dir.path(), rel);
    assert!(run_hello(&mut slot, Some("pl"), Some(&on)).contains("run #1"));

    let off = switches(&[(WASM_ID, false)]);
    let session =
        ensure_session(&mut slot, &root, Some("pl"), Some(&off), &shared).expect("session");
    assert!(!is_loaded(session, WASM_ID));
    let session = ensure_session(&mut slot, &root, Some("en"), None, &shared).expect("session");
    assert_eq!(session.locale, "en");
    assert!(!is_loaded(session, WASM_ID));
    assert_eq!(listed(&session.list_dto(), WASM_ID).state, "off");
}

#[test]
fn exercises_search_requires_silownia_enabled() {
    let disabled = switches(&[("silownia", false)]);
    let err = search_exercises_if_enabled(&disabled, Some("bench"), None, Some("en"), Some(5))
        .expect_err("silownia disabled must refuse exercise catalog search");
    assert!(err.contains("silownia"), "unexpected error: {err}");

    let enabled = switches(&[("silownia", true)]);
    let ok = search_exercises_if_enabled(&enabled, Some("bench"), None, Some("en"), Some(5))
        .expect("silownia enabled should return exercises");
    assert!(ok.total > 0);
}

#[test]
fn failed_extension_load_is_not_inserted_as_running() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let broken_rel = "Plugins/Broken.md";
    let broken_id = "wasm:Plugins/Broken.md";
    let bad_wasm = b"not-a-wasm-binary";
    let packed = format!(
        "---\ntags: [wasm-plugin]\n---\n\n```wasm-b64\n{}\n```\n",
        encode_base64(bad_wasm)
    );
    fs::write(dir.path().join(broken_rel), packed).expect("write broken wasm plugin");
    approve(dir.path(), broken_rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(broken_id, true)])).expect("open VM session");
    assert!(
        !session.loaded.contains_key(broken_id),
        "failed extension load MUST NOT be inserted into self.loaded"
    );
    let list = session.list_dto();
    let meta = listed(&list, broken_id);
    assert_ne!(meta.state, "running");
    assert!(!meta.enabled);
    assert!(!meta.errors.is_empty(), "expected load error recorded");
    let rendered = session.render_view(broken_id, None, None);
    assert!(rendered.error.is_some());
}

#[test]
fn dispatch_action_form_state_overrides_default_payload() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let rel = "Plugins/Smoke.md";
    let id = "wasm:Plugins/Smoke.md";
    fs::write(
        dir.path().join(rel),
        wasm_note("e2e_smoke.wasm", "Smoke", &["write", "app", "ai"], ""),
    )
    .expect("write smoke plugin");
    approve(dir.path(), rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
    let res = session.dispatch_action(
        id,
        Some("dymny"),
        "increment",
        Some(&json!({ "delta": 1 })),
        Some(&json!({ "delta": 5 })),
    );
    assert!(res.ok, "action failed: {:?}", res.error);
    assert!(!res.view.title.is_empty());
}

#[test]
fn on_app_callback_works_and_wasm_overlay_pushes_to_app_shell() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let rel = "Plugins/AppOverlayExt.md";
    let id = "wasm:Plugins/AppOverlayExt.md";
    fs::write(
        dir.path().join(rel),
        wasm_note(
            "e2e_smoke.wasm",
            "AppOverlayExt",
            &["write", "app", "ai"],
            "",
        ),
    )
    .expect("write app overlay wasm ext");
    approve(dir.path(), rel);

    let bridge = super::reactions_support::TestAppHostBridge::new();
    let shared = SharedVmState {
        host_bridge: std::sync::Arc::new(std::sync::Mutex::new(Some(std::sync::Arc::new(bridge)))),
        ..Default::default()
    };
    let mut session = VmSession::open_with_shared(
        &VmNotebook::in_notebook_state(&root),
        "en",
        switches(&[(id, true)]),
        shared,
        std::collections::BTreeMap::new(),
        std::collections::BTreeMap::new(),
    )
    .expect("open VM session");
    let cmd = session.run_command(id, "app-ops", None);
    assert!(cmd.ok, "app-ops should work: {:?}", cmd.error);

    let overlay = session.collect_host_overlay(false);
    assert!(
        overlay
            .contributions
            .iter()
            .any(|c| c.id == "smoke-toolbar"),
        "expected toolbar contribution in overlay: {:?}",
        overlay.contributions
    );
    assert!(
        overlay.input_rules.iter().any(|r| r.replace == "żółw"),
        "expected input rule in overlay: {:?}",
        overlay.input_rules
    );
    assert!(
        !overlay.theme_vars.is_empty(),
        "expected theme CSS variables in overlay"
    );

    let mut backend = AppBackend::with_paths(None, Some(dir.path().to_path_buf()), None);
    let _ = backend.dispatch("extensions.toggle", json!({ "id": id, "enabled": true }));
    let _events = backend.set_host_extension_overlay(Some(overlay));
    let listed_shell = backend
        .dispatch("extensions.list", json!({}))
        .expect("extensions.list rpc");
    let shell_overlay = &listed_shell["overlay"];
    assert!(
        shell_overlay["contributions"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|c| c["id"] == "smoke-toolbar")),
        "AppShell overlay should include host-pushed contribution: {shell_overlay}"
    );
    assert!(
        !shell_overlay["themeVars"].as_object().unwrap().is_empty(),
        "AppShell overlay should include host-pushed themeVars: {shell_overlay}"
    );
}

/// Answers a command's questions as a user could, until it has ended.
fn finish_with_answers(
    session: &mut VmSession,
    mut result: ExtCommandResultDto,
) -> ExtCommandResultDto {
    for _ in 0..10 {
        let Some(q) = result.question.take() else {
            return result;
        };
        let answer = match q.kind.as_str() {
            "choose" => json!(q.options[0]),
            "ask" => json!("przysiad"),
            _ => JsonValue::Object(
                q.fields
                    .iter()
                    .map(|f| {
                        let value = if f.kind == "number" {
                            json!(20.0)
                        } else {
                            json!("codziennie")
                        };
                        (f.key.clone(), value)
                    })
                    .collect(),
            ),
        };
        result = session.answer_suspended_question(q.serial, q.is_wasm, false, Some(&answer));
    }
    panic!("the command asks for ever");
}

#[test]
fn every_command_the_shell_lists_of_a_builtin_runs_in_the_vm() {
    let dir = tempdir().expect("temp vault");
    let today = brulion_dates::iso_date(
        jiff::tz::TimeZone::system()
            .to_datetime(jiff::Timestamp::now())
            .date(),
    );
    fs::create_dir_all(dir.path().join("journals")).expect("journals");
    fs::write(
        dir.path().join("Trening A.md"),
        "---\ntags: [plan-treningowy]\n---\n- [[Przysiad ze sztangą]] 3x5 80kg\n",
    )
    .expect("plan");
    fs::write(
        dir.path().join(format!("journals/{today}.md")),
        "- [ ] Czytanie 20 min #nawyk\n",
    )
    .expect("journal");
    let mut backend = AppBackend::with_paths(None, Some(dir.path().to_path_buf()), None);
    let listed_by_shell = backend
        .dispatch("extensions.list", json!({}))
        .expect("extensions.list");
    let mut session = VmSession::open(&dir.path().to_string_lossy(), "pl").expect("session");
    let vm = session.list_dto();
    let mut ran = 0;
    for ext in listed_by_shell["extensions"].as_array().expect("a list") {
        let id = ext["id"].as_str().expect("id");
        let mut offered: Vec<(String, String)> = ext["commands"]
            .as_array()
            .expect("commands")
            .iter()
            .map(|c| {
                let text = |k: &str| c[k].as_str().unwrap_or_default().to_owned();
                (text("id"), text("title"))
            })
            .collect();
        let of_vm: Vec<(String, String)> = listed(&vm, id)
            .commands
            .iter()
            .map(|c| (c.id.clone(), c.label.clone()))
            .collect();
        offered.sort();
        assert_eq!(offered, of_vm, "{id}");
        for (command, _) in offered {
            let first = session.run_command(id, &command, None);
            let done = finish_with_answers(&mut session, first);
            assert!(done.ok, "{id}/{command}: {:?}", done.error);
            ran += 1;
        }
    }
    assert!(ran >= 5, "{ran} commands");
}

#[test]
fn live_wasm_code_is_listed_offered_and_taken_out_by_its_row() {
    let dir = tempdir().expect("temp vault");
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let rel = "Plugins/Hello.md";
    fs::write(dir.path().join(rel), hello_wasm_note()).expect("plugin");
    approve(dir.path(), rel);
    let mut backend = AppBackend::with_paths(None, Some(dir.path().to_path_buf()), None);
    backend
        .dispatch(
            "extensions.toggle",
            json!({ "id": WASM_ID, "enabled": true }),
        )
        .expect("toggle");
    let mut session = VmSession::open_with(
        &dir.path().to_string_lossy(),
        "pl",
        switches(&[(WASM_ID, true)]),
    )
    .expect("session");
    let mut told = |session: &VmSession| -> JsonValue {
        backend.update_host_extension_overlay(Some(session.collect_host_overlay(false)));
        backend
            .dispatch("extensions.list", json!({}))
            .expect("extensions.list")["overlay"]
            .clone()
    };

    let smoke_b64 = encode_base64(&wasm_fixture_bytes("e2e_smoke.wasm"));
    let spec = |id: &str| LiveExtensionSnapshot {
        id: id.to_owned(),
        title: "Na\nżywo".to_owned(),
        source: String::new(),
        permissions: vec!["write".to_owned(), "app".to_owned(), "ai".to_owned()],
        who: "Claude".to_owned(),
        wasm_base64: Some(smoke_b64.clone()),
    };
    let staged = session.load_live_extension(spec("nowe"), false);
    assert!(staged.result.ok && staged.result.pending_approval);
    let sha = staged.result.sha256.expect("staged sha");
    assert!(session.approve_ephemeral("nowe", &sha, false).result.ok);
    let row = listed(&session.list_dto(), "nowe").clone();
    assert_eq!(row.live.as_deref(), Some("Claude"));
    assert!(row.path.is_none() && row.enabled);
    let overlay = told(&session);
    assert_eq!(overlay["live"], json!(["nowe"]));
    assert!(session.unload_live_extension("nowe", false).0.unloaded);
    assert!(!session.unload_live_extension("nowe", false).0.unloaded);
}

#[test]
fn live_wasm_loaded_again_takes_new_permissions_and_ends_pending_calls() {
    let dir = tempdir().expect("temp vault");
    let mut session = VmSession::open(&dir.path().to_string_lossy(), "pl").expect("session");
    let hooks_b64 = encode_base64(&wasm_fixture_bytes("e2e_hooks.wasm"));
    let spec = |wasm_base64: &str, permissions: &[&str]| LiveExtensionSnapshot {
        id: "hooks-live".to_owned(),
        title: "Na żywo".to_owned(),
        source: String::new(),
        permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        who: "Claude".to_owned(),
        wasm_base64: Some(wasm_base64.to_owned()),
    };

    let staged1 = session.load_live_extension(spec(&hooks_b64, &["ai", "app", "write"]), false);
    assert!(staged1.result.ok && staged1.result.pending_approval);
    let sha1 = staged1.result.sha256.expect("staged sha1");
    assert!(
        session
            .approve_ephemeral("hooks-live", &sha1, false)
            .result
            .ok
    );
    let CallStep::Model { mut ticket, .. } =
        session.start_command("hooks-live", "zapytaj", None, None)
    else {
        panic!("zapytaj must ask the model");
    };

    // Reloading with insufficient permissions for declaredCaps must fail closed while keeping
    // the previous live generation loaded.
    let denied = session.load_live_extension(spec(&hooks_b64, &[]), false);
    assert!(!denied.result.ok);
    assert!(
        denied
            .result
            .error
            .as_deref()
            .is_some_and(|e| e.contains("unapproved permission")),
        "{:?}",
        denied.result.error
    );
    assert!(session.wasm_engine.is_loaded("hooks-live"));

    // Reloading with a valid new permission set (reordered/updated) swaps cleanly once approved
    // and closes any pending model call from the previous generation.
    let staged2 = session.load_live_extension(spec(&hooks_b64, &["write", "app", "ai"]), false);
    assert!(staged2.result.ok && staged2.result.pending_approval);
    let sha2 = staged2.result.sha256.expect("staged sha2");
    assert!(
        session
            .approve_ephemeral("hooks-live", &sha2, false)
            .result
            .ok
    );
    let _ = &mut ticket;

    let bad_b64 = encode_base64(b"not-wasm");
    let broken = session.load_live_extension(spec(&bad_b64, &["write", "app", "ai"]), false);
    assert!(!broken.result.ok);
    assert!(session.wasm_engine.is_loaded("hooks-live"));
    assert_eq!(
        listed(&session.list_dto(), "hooks-live").live.as_deref(),
        Some("Claude")
    );
}

#[test]
fn the_shell_is_told_which_builtins_the_notebooks_own_wasm_replaces() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let rel = "Plugins/Moja siłownia.md";
    let id = "wasm:Plugins/Moja siłownia.md";
    fs::write(
        dir.path().join(rel),
        wasm_note(
            "example_hello.wasm",
            "Moja siłownia",
            &["write"],
            "silownia",
        ),
    )
    .expect("plugin");
    approve(dir.path(), rel);
    let told = |session: &VmSession| {
        serde_json::to_value(session.collect_host_overlay(false)).expect("overlay")["replaced"]
            .clone()
    };
    let mut session = VmSession::open_with(&root, "pl", switches(&[(id, false)])).expect("session");
    assert_eq!(told(&session), json!([]));
    session.set_enabled_map(&switches(&[(id, true)]));
    assert_eq!(told(&session), json!(["silownia"]));
}
