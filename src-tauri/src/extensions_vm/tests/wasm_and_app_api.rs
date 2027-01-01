//! Companion WASM TOCTOU/integrity, `brulion.app` security, timer lifecycle, and notify tests.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;

use brulion_extensions::{CallResult, Status, vtext};
use brulion_wasm_plugins::MAX_WASM_BYTES;
use serde_json::{Value as JsonValue, json};
use tempfile::tempdir;

use crate::reactions::News;

use super::super::convert::extract_action_feedback;
use super::super::policy::EXT_APPROVALS_REL;
use super::super::session::VmSession;
use super::policy_and_approval::assert_every_call_refused;
use super::reactions_support::{Notebook, TestAppHostBridge};
use super::{approve, is_loaded, listed, switches};

fn approve_with_companion(root: &Path, note_rel: &str, companion_rel: &str) {
    let text = fs::read_to_string(root.join(note_rel)).expect("read note to approve");
    let wasm_bytes = fs::read(root.join(companion_rel)).expect("read companion to approve");
    let file = root.join(EXT_APPROVALS_REL);
    let mut doc: JsonValue = fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_else(|| json!({ "approvals": {} }));
    doc["approvals"][note_rel] = json!({
        "hash": brulion_app_shell::approval_fingerprint_bytes(&text, Some(&wasm_bytes)),
        "source": text,
        "permissions": [],
        "approvedAtMs": 0,
    });
    fs::create_dir_all(file.parent().expect("approvals folder")).expect("create .brulion");
    fs::write(
        &file,
        serde_json::to_vec_pretty(&doc).expect("encode approvals"),
    )
    .expect("write approvals");
}

fn example_hello_wasm_bytes() -> Vec<u8> {
    let wasm_path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm");
    fs::read(&wasm_path).expect("example_hello.wasm fixture")
}

fn listener_wasm_bytes() -> Vec<u8> {
    include_bytes!("../../../../rust/crates/brulion-wasm-plugins/tests/fixtures/listener.wasm")
        .to_vec()
}

#[test]
fn companion_wasm_replaced_between_discover_and_apply_does_not_load_unapproved_binary() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let note_rel = "Plugins/Listener.md";
    let companion_rel = "Plugins/listener.wasm";
    let id = "wasm:Plugins/Listener.md";

    fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
    fs::write(dir.path().join(companion_rel), listener_wasm_bytes())
        .expect("write approved listener.wasm");
    fs::write(
        dir.path().join(note_rel),
        "---\ntags: [plugin, wasm]\nwasm: listener.wasm\npermissions: [write]\n---\n\n# Listener\n",
    )
    .expect("write plugin note");
    approve_with_companion(dir.path(), note_rel, companion_rel);

    // Open with the plugin disabled so it is not loaded yet, then switch it on and run
    // `discover` directly to create the TOCTOU window before `apply_candidates`.
    let mut session = VmSession::open(&root, "en").expect("open VM session");
    assert!(!is_loaded(&session, id));
    session.enabled_map = switches(&[(id, true)]);

    let inputs = session.read_load_inputs();
    let candidates = session.discover(&inputs);

    // TOCTOU attack: overwrite the companion binary on disk with an unapproved 4-command
    // plugin after `discover` verified the approval hash and before `apply_candidates` loads.
    fs::write(dir.path().join(companion_rel), example_hello_wasm_bytes())
        .expect("overwrite companion .wasm with unapproved binary");

    session.apply_candidates(candidates);

    let list = session.list_dto();
    let ext = listed(&list, id);
    assert_eq!(ext.state, "running");
    assert!(
        ext.commands.is_empty(),
        "unapproved replacement example_hello.wasm must NEVER be loaded; got commands: {:?}",
        ext.commands
    );
    assert_eq!(
        session
            .wasm_engine
            .commands()
            .iter()
            .filter(|c| c.extension == id)
            .count(),
        0,
        "unapproved replacement binary must not register any commands in WasmEngine"
    );
    let cmd = session.run_command(id, "hello", None);
    assert!(
        !cmd.ok,
        "command from unapproved replacement binary must not exist"
    );
    let loaded_hooks: BTreeSet<String> = session
        .wasm_engine
        .hooks("")
        .into_iter()
        .filter(|h| h.extension == id)
        .map(|h| h.event)
        .collect();
    assert_eq!(
        loaded_hooks,
        BTreeSet::from(["save".to_owned(), "task".to_owned()]),
        "the verified approved listener.wasm binary should be the one running"
    );

    // Subsequent discovery after syncing disk state sees the modified companion and marks it
    // as requiring fresh approval, unloading the plugin.
    session.sync_and_refresh();
    let after_list = session.list_dto();
    let after = listed(&after_list, id);
    assert_eq!(after.state, "approval");
    assert!(!after.enabled);
    assert!(!is_loaded(&session, id));
    assert_every_call_refused(&mut session, id, "requires approval");
}

#[test]
fn shadow_builtin_companion_wasm_replaced_between_discover_and_apply_does_not_load_unapproved_binary()
 {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let note_rel = "Plugins/FiszkiShadow.md";
    let companion_rel = "Plugins/listener.wasm";
    let id = "wasm:Plugins/FiszkiShadow.md";

    fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
    fs::write(dir.path().join(companion_rel), listener_wasm_bytes())
        .expect("write approved listener.wasm");
    fs::write(
        dir.path().join(note_rel),
        "---\ntags: [plugin, wasm]\noverrides: fiszki\nwasm: listener.wasm\npermissions: [write]\n---\n\n# Fiszki Shadow\n",
    )
    .expect("write shadow plugin note");
    approve_with_companion(dir.path(), note_rel, companion_rel);

    let mut session = VmSession::open(&root, "en").expect("open VM session");
    session.enabled_map = switches(&[(id, true)]);

    let inputs = session.read_load_inputs();
    let candidates = session.discover(&inputs);

    // Overwrite the shadow's companion `.wasm` on disk between `discover` and `apply_candidates`.
    fs::write(dir.path().join(companion_rel), example_hello_wasm_bytes())
        .expect("overwrite shadow companion .wasm");

    session.apply_candidates(candidates);

    let list = session.list_dto();
    let fiszki = listed(&list, "fiszki");
    assert_eq!(fiszki.path.as_deref(), Some(note_rel));
    assert!(
        !fiszki.commands.iter().any(|c| c.id == "hello"),
        "unapproved replacement binary must NEVER load into built-in shadow; got commands: {:?}",
        fiszki.commands
    );

    // Subsequent sync revokes the shadow's approval and falls back to the shipped built-in.
    session.sync_and_refresh();
    let after_list = session.list_dto();
    assert_eq!(listed(&after_list, id).state, "approval");
    assert!(listed(&after_list, "fiszki").path.is_none());
}

#[test]
fn unchanged_approved_companion_wasm_with_polish_paths_loads_and_runs() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let note_rel = "Wtyczki/Zażółć gęślą.md";
    let companion_name = "zażółć-wtyczka.wasm";
    let companion_rel = format!("Wtyczki/{companion_name}");
    let id = "wasm:Wtyczki/Zażółć gęślą.md";
    let hello_bytes = example_hello_wasm_bytes();

    fs::create_dir_all(dir.path().join("Wtyczki")).expect("create Wtyczki dir");
    fs::write(dir.path().join(&companion_rel), &hello_bytes).expect("write Polish companion .wasm");
    let note = brulion_wasm_plugins::pack_wasm_plugin_note(
        &hello_bytes,
        &brulion_wasm_plugins::PackPluginOptions {
            title: "Zażółć gęślą".into(),
            description: "Wtyczka z polską nazwą pliku ąćęłńóśźż".into(),
            permissions: vec!["write".into()],
            overrides: String::new(),
            gzip: false,
            companion_file: Some(companion_name.into()),
            ui_lang: "pl".into(),
        },
    )
    .expect("pack companion note");
    fs::write(dir.path().join(note_rel), &note).expect("write Polish plugin note");
    approve_with_companion(dir.path(), note_rel, &companion_rel);

    let mut session =
        VmSession::open_with(&root, "pl", switches(&[(id, true)])).expect("open VM session");
    let list = session.list_dto();
    let ext = listed(&list, id);
    assert_eq!(ext.state, "running");
    assert!(ext.enabled);
    assert!(ext.errors.is_empty(), "{:?}", ext.errors);
    assert_eq!(ext.commands.len(), 2, "{:?}", ext.commands);
    assert_eq!(
        session
            .wasm_engine
            .commands()
            .iter()
            .filter(|c| c.extension == id)
            .count(),
        4,
        "example_hello.wasm registers 4 total commands (2 offered + 2 hidden)"
    );
    assert!(ext.commands.iter().any(|c| c.id == "hello"));

    let cmd = session.run_command(id, "hello", None);
    assert!(cmd.ok, "{:?}", cmd.error);
    assert!(
        cmd.output.contains("run #1"),
        "expected first run counter in output: {}",
        cmd.output
    );

    // Stays running in-place across subsequent refresh when unchanged (counter advances).
    session.sync_and_refresh();
    assert_eq!(listed(&session.list_dto(), id).state, "running");
    assert!(is_loaded(&session, id));
    let cmd2 = session.run_command(id, "hello", None);
    assert!(cmd2.ok, "{:?}", cmd2.error);
    assert!(
        cmd2.output.contains("run #2"),
        "unchanged companion plugin should stay loaded in-place: {}",
        cmd2.output
    );
}

#[test]
fn companion_wasm_with_mismatched_frontmatter_sha256_is_blocked() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let note_rel = "Plugins/BadHash.md";
    let companion_rel = "Plugins/bad.wasm";
    let id = "wasm:Plugins/BadHash.md";

    fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
    fs::write(dir.path().join(companion_rel), example_hello_wasm_bytes())
        .expect("write companion .wasm");
    let wrong_sha = "0".repeat(64);
    fs::write(
        dir.path().join(note_rel),
        format!(
            "---\ntags: [plugin, wasm]\nwasm: bad.wasm\nsha256: {wrong_sha}\npermissions: [write]\n---\n\n# Bad Hash\n"
        ),
    )
    .expect("write note");
    approve_with_companion(dir.path(), note_rel, companion_rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
    let list = session.list_dto();
    let ext = listed(&list, id);
    assert_eq!(ext.state, "blocked");
    assert!(!ext.enabled);
    assert!(!is_loaded(&session, id));
    assert!(
        ext.errors.iter().any(|e| e.contains("sha256")),
        "{:?}",
        ext.errors
    );
    assert_every_call_refused(&mut session, id, "sha256");
}

#[test]
fn companion_wasm_exceeding_max_wasm_bytes_is_blocked() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let note_rel = "Plugins/TooBig.md";
    let companion_rel = "Plugins/toobig.wasm";
    let id = "wasm:Plugins/TooBig.md";

    fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
    let mut oversized = vec![0u8; MAX_WASM_BYTES + 1];
    oversized[..8].copy_from_slice(&[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
    fs::write(dir.path().join(companion_rel), &oversized).expect("write oversized .wasm");
    fs::write(
        dir.path().join(note_rel),
        "---\ntags: [plugin, wasm]\nwasm: toobig.wasm\n---\n\n# Too Big\n",
    )
    .expect("write note");
    approve_with_companion(dir.path(), note_rel, companion_rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
    let list = session.list_dto();
    let ext = listed(&list, id);
    assert_eq!(ext.state, "blocked");
    assert!(!ext.enabled);
    assert!(!is_loaded(&session, id));
    assert!(
        ext.errors.iter().any(|e| e.contains("maximum size")),
        "{:?}",
        ext.errors
    );
    assert_every_call_refused(&mut session, id, "maximum size");
}

#[test]
fn brulion_app_notebook_set_persists_and_headless_window_ops_error() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let plugins_dir = dir.path().join("Plugins");
    fs::create_dir_all(&plugins_dir).expect("create Plugins dir");
    let rel = "Plugins/AppOps.md";
    let id = "wasm:Plugins/AppOps.md";
    fs::write(
        dir.path().join(rel),
        super::wasm_note("e2e_smoke.wasm", "AppOps", &["write", "app", "ai"], ""),
    )
    .expect("write AppOps WASM plugin note");
    approve(dir.path(), rel);

    let mut session =
        VmSession::open_with(&root, "pl", switches(&[(id, true)])).expect("open VM session");

    // 1. Notebook setting `set` must genuinely persist to `.brulion/config.json` and update live getters.
    let res = session.run_command(id, "app-set-notebook", None);
    assert!(res.ok, "app-set-notebook failed: {:?}", res.error);
    assert_eq!(res.value, json!("sunday|7|Żółw/Dziennik"));
    let raw_cfg =
        fs::read_to_string(dir.path().join(".brulion/config.json")).expect("config.json saved");
    assert!(
        raw_cfg.contains("Żółw/Dziennik"),
        "expected Polish journalsFolder in .brulion/config.json: {raw_cfg}"
    );

    // 2. Without a live window host attached, window/device operations MUST return an explicit
    //    error naming the operation — NEVER silent success.
    for op in ["navigate", "open", "back", "run", "toast", "set-device"] {
        let r = session.run_command(id, "app-headless-op", Some(&json!({ "op": op })));
        assert!(
            !r.ok,
            "headless `{op}` must return an explicit error instead of silent success"
        );
    }
}

#[test]
fn brulion_app_refuses_missing_permission_and_sensitive_settings() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let plugins_dir = dir.path().join("Plugins");
    fs::create_dir_all(&plugins_dir).expect("create Plugins dir");
    let no_perm_rel = "Plugins/NoAppPerm.md";
    let no_perm_id = "wasm:Plugins/NoAppPerm.md";
    fs::write(
        dir.path().join(no_perm_rel),
        super::wasm_note("e2e_smoke.wasm", "NoAppPerm", &["write"], ""),
    )
    .expect("write NoAppPerm WASM plugin note");
    approve(dir.path(), no_perm_rel);

    let with_perm_rel = "Plugins/WithAppPerm.md";
    let with_perm_id = "wasm:Plugins/WithAppPerm.md";
    fs::write(
        dir.path().join(with_perm_rel),
        super::wasm_note("e2e_smoke.wasm", "WithAppPerm", &["write", "app", "ai"], ""),
    )
    .expect("write WithAppPerm WASM plugin note");
    approve(dir.path(), with_perm_rel);

    let mut session = VmSession::open_with(
        &root,
        "en",
        switches(&[(no_perm_id, true), (with_perm_id, true)]),
    )
    .expect("open VM session");

    for op in ["set", "navigate", "open", "back", "run", "toast"] {
        let r = session.run_command(no_perm_id, "app-headless-op", Some(&json!({ "op": op })));
        assert!(!r.ok, "op `{op}` without app permission must fail");
        let err = r.error.as_deref().unwrap_or("");
        assert!(
            err.contains("permission denied: app") || err.contains("unapproved permission `app`"),
            "expected app permission error for `{op}`, got: {err:?}"
        );
    }

    let sensitive = [
        "biometricUnlock",
        "screenSecurity",
        "backgroundLockMinutes",
        "encryptionKeyTimeoutMinutes",
        "aiApiKey",
        "syncPassword",
        "remoteControl",
        "followsOutsideLinks",
        "webPicturesShown",
        "restrictedMode",
        "appLock",
        "pin",
    ];
    for key in sensitive {
        let g = session.run_command(with_perm_id, "app-try-get", Some(&json!({ "key": key })));
        assert!(!g.ok, "get({key}) must be refused");
        let s = session.run_command(
            with_perm_id,
            "app-try-set-key",
            Some(&json!({ "key": key, "value": true })),
        );
        assert!(!s.ok, "set({key}) must be refused");
    }
}

#[test]
fn fail_first_timer_without_hook_is_persisted_and_reported() {
    let dir = tempdir().expect("temp vault");
    let plugins_dir = dir.path().join("Plugins");
    fs::create_dir_all(&plugins_dir).expect("create Plugins dir");
    let rel = "Plugins/Herbata.md";
    let id = "wasm:Plugins/Herbata.md";
    fs::write(
        dir.path().join(rel),
        super::wasm_note("e2e_hooks.wasm", "Herbata", &["write", "app", "ai"], ""),
    )
    .expect("write Herbata WASM plugin note");
    approve(dir.path(), rel);
    let mut notebook = Notebook::opened(dir, switches(&[(id, true)]));
    let started = notebook.session.run_command(id, "start-3s", None);
    assert!(started.ok, "{:?}", started.error);
    notebook.session.settle(1);
    assert!(
        notebook.session.report().timer_ms.is_some(),
        "a timer without a hook must still schedule a deadline in report().timer_ms"
    );
    assert!(
        notebook.session.timers.to_store().is_some(),
        "a timer without a hook must be persisted in LocalStore"
    );
}

#[test]
fn fail_first_notify_feedback_preserves_command_message() {
    let feedback = extract_action_feedback(&CallResult {
        status: Status::Ok,
        value: vtext("Gotowe"),
        error: String::new(),
        call: 0,
    });
    assert_eq!(feedback.toast.as_deref(), Some("Gotowe"));
}

#[test]
fn fail_first_render_view_does_not_leak_another_extensions_timer() {
    let dir = tempdir().expect("temp vault");
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let a_rel = "Plugins/ZegarA.md";
    let a_id = "wasm:Plugins/ZegarA.md";
    let b_rel = "Plugins/WidokB.md";
    let b_id = "wasm:Plugins/WidokB.md";
    fs::write(
        dir.path().join(a_rel),
        super::wasm_note("e2e_hooks.wasm", "ZegarA", &["write", "app", "ai"], ""),
    )
    .expect("ZegarA");
    fs::write(dir.path().join(b_rel), super::hello_wasm_note()).expect("WidokB");
    approve(dir.path(), a_rel);
    approve(dir.path(), b_rel);
    let mut notebook = Notebook::opened(dir, switches(&[(a_id, true), (b_id, true)]));
    let started = notebook.session.run_command(a_id, "start-long", None);
    assert!(started.ok, "{:?}", started.error);
    let view_b = notebook.session.render_view(b_id, Some("summary"), None);
    assert!(
        view_b.timer.is_none(),
        "extension B's view must never inherit extension A's last_timer: {:?}",
        view_b.timer
    );
}

#[test]
fn timer_lifecycle_live_end_replace_stop_and_banner_stop_with_fake_clock() {
    let base_ms = jiff::Timestamp::now().as_millisecond();
    let dir = tempdir().expect("temp vault");
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let s_rel = "Plugins/Skupienie.md";
    let s_id = "wasm:Plugins/Skupienie.md";
    let h_rel = "Plugins/Herbata.md";
    let h_id = "wasm:Plugins/Herbata.md";
    fs::write(
        dir.path().join(s_rel),
        super::wasm_note("e2e_hooks.wasm", "Skupienie", &["write", "app", "ai"], ""),
    )
    .expect("Skupienie");
    fs::write(
        dir.path().join(h_rel),
        super::wasm_note("e2e_hooks.wasm", "Herbata", &["write", "app", "ai"], ""),
    )
    .expect("Herbata");
    approve(dir.path(), s_rel);
    approve(dir.path(), h_rel);
    let mut notebook = Notebook::opened(dir, switches(&[(s_id, true), (h_id, true)]));
    let clock = notebook.attach_fake_clock(base_ms);

    let started = notebook.session.run_command(s_id, "start-short", None);
    assert!(started.ok, "{:?}", started.error);
    notebook.session.settle(1);
    assert_eq!(notebook.session.report().timer_ms, Some(base_ms + 2_000));
    assert!(notebook.session.timers.to_store().is_some());
    assert_eq!(notebook.bridge.state().armed_alarms.len(), 1);
    assert_eq!(
        notebook
            .bridge
            .state()
            .timer_updates
            .last()
            .map(|u| u.timers.len()),
        Some(1)
    );

    // Replace before the 2s deadline expires: old deadline must never fire.
    clock.store(base_ms + 1_000, Ordering::Relaxed);
    let replaced = notebook.session.run_command(s_id, "start-long", None);
    assert!(replaced.ok, "{:?}", replaced.error);
    notebook.session.settle(1);
    assert_eq!(notebook.session.report().timer_ms, Some(base_ms + 31_000));

    clock.store(base_ms + 3_000, Ordering::Relaxed);
    let none_yet = notebook.react(News::default());
    assert!(none_yet.ended_timers.is_empty());
    assert!(notebook.heard().is_empty());
    assert!(notebook.bridge.state().ended_timers.is_empty());

    // Start a second extension's timer; both coexist sorted soonest-first.
    let tea = notebook.session.run_command(h_id, "start-short", None);
    assert!(tea.ok, "{:?}", tea.error);
    notebook.session.settle(1);
    let listed = notebook.session.list_timers_dto();
    assert_eq!(listed.timers.len(), 2);
    assert_eq!(listed.timers[0].extension_id, h_id);
    assert_eq!(listed.timers[1].extension_id, s_id);

    // Stop Herbata from the banner via stop_timer_by_id: alarm cancelled, Skupienie kept.
    let after_stop = notebook.session.stop_timer_by_id(&format!("ext:{h_id}"));
    assert_eq!(after_stop.timers.len(), 1);
    assert_eq!(after_stop.timers[0].extension_id, s_id);
    assert_eq!(notebook.bridge.state().cancelled_alarms.len(), 1);

    // Advance to Skupienie's deadline: fires exactly once with Polish diacritics intact.
    clock.store(base_ms + 31_000, Ordering::Relaxed);
    let fired = notebook.react(News::default());
    assert_eq!(fired.ended_timers.len(), 1);
    assert_eq!(fired.ended_timers[0].label, "Herbata żółwia");
    assert_eq!(fired.ended_timers[0].message, "Gotowa ąćęłńóśźż");
    assert!(!fired.ended_timers[0].late);
    assert_eq!(
        notebook.heard(),
        ["timer: label=Herbata żółwia; late=false; seconds=30"]
    );
    assert_eq!(notebook.bridge.state().ended_timers.len(), 1);
    assert_eq!(notebook.session.report().timer_ms, None);
    assert!(notebook.session.timers.to_store().is_none());

    // Subsequent react tick must never re-fire.
    let again = notebook.react(News::default());
    assert!(again.ended_timers.is_empty());
    assert!(notebook.heard().is_empty());
    assert_eq!(notebook.bridge.state().ended_timers.len(), 1);

    // Stopping from code (`brulion::stop_timer()`) cancels cleanly and never fires.
    clock.store(base_ms + 40_000, Ordering::Relaxed);
    let restarted = notebook.session.run_command(s_id, "start-long", None);
    assert!(restarted.ok, "{:?}", restarted.error);
    notebook.session.settle(1);
    let stopped = notebook.session.run_command(s_id, "stop-timer", None);
    assert!(stopped.ok, "{:?}", stopped.error);
    notebook.session.settle(1);
    assert_eq!(notebook.session.report().timer_ms, None);
    assert!(notebook.session.timers.to_store().is_none());
    clock.store(base_ms + 90_000, Ordering::Relaxed);
    let silent = notebook.react(News::default());
    assert!(silent.ended_timers.is_empty());
    assert!(notebook.heard().is_empty());
}

#[test]
fn timer_survives_restart_and_expired_while_closed_fires_once_or_skips_unapproved() {
    let base_ms = jiff::Timestamp::now().as_millisecond();
    let dir = tempdir().expect("temp vault");
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let rel = "Plugins/Zegar.md";
    let id = "wasm:Plugins/Zegar.md";
    fs::write(
        dir.path().join(rel),
        super::wasm_note("e2e_hooks.wasm", "Zegar", &["write", "app", "ai"], ""),
    )
    .expect("Zegar");
    approve(dir.path(), rel);
    let mut notebook = Notebook::opened(dir, switches(&[(id, true)]));
    let _clock = notebook.attach_fake_clock(base_ms);
    let started = notebook.session.run_command(id, "start-long", None);
    assert!(started.ok, "{:?}", started.error);
    let mut on = notebook.session.enabled_map.clone();
    let Notebook {
        mut session, dir, ..
    } = notebook;
    session.settle(1);
    session.persist_device_state();
    drop(session);

    // Reopen while still running: persisted timer stays active and gets re-armed.
    let bridge_running = TestAppHostBridge::new();
    let reopened = Notebook::opened_with_bridge(dir, on.clone(), bridge_running.clone());
    assert_eq!(reopened.session.report().timer_ms, Some(base_ms + 30_000));
    assert_eq!(bridge_running.state().armed_alarms.len(), 1);
    assert_eq!(
        bridge_running
            .state()
            .timer_updates
            .last()
            .map(|u| u.timers.len()),
        Some(1)
    );
    let Notebook { session, dir, .. } = reopened;
    drop(session);

    // Reopen past expiry: fires once retroactively as late=true after "open", then clears store.
    let bridge_late = TestAppHostBridge::new();
    let mut late_nb = Notebook::opened_with_bridge(dir, on.clone(), bridge_late.clone());
    late_nb.attach_fake_clock(base_ms + 31_000);
    let round = late_nb.react(News {
        opened: true,
        opened_ms: base_ms + 31_000,
        ..News::default()
    });
    assert_eq!(round.ended_timers.len(), 1);
    assert!(round.ended_timers[0].late);
    let heard = late_nb.heard();
    assert!(heard[0].starts_with("open: "), "{heard:?}");
    assert_eq!(
        heard[1..],
        ["timer: label=Herbata żółwia; late=true; seconds=30"]
    );
    assert_eq!(bridge_late.state().ended_timers.len(), 1);
    assert!(bridge_late.state().ended_timers[0].late);
    assert!(late_nb.session.timers.to_store().is_none());

    let second = late_nb.react(News::default());
    assert!(second.ended_timers.is_empty());
    assert!(late_nb.heard().is_empty());

    // Start another timer, revoke approval before reopening past expiry: must be skipped.
    late_nb.attach_fake_clock(base_ms);
    let started2 = late_nb.session.run_command(id, "start-long", None);
    assert!(started2.ok, "{:?}", started2.error);
    let Notebook {
        mut session, dir, ..
    } = late_nb;
    session.settle(1);
    session.persist_device_state();
    drop(session);
    fs::write(dir.path().join(EXT_APPROVALS_REL), r#"{"approvals":{}}"#).expect("revoke approvals");
    on.insert(id.to_owned(), true);
    let bridge_revoked = TestAppHostBridge::new();
    let mut revoked_nb = Notebook::opened_with_bridge(dir, on, bridge_revoked.clone());
    revoked_nb.attach_fake_clock(base_ms + 31_000);
    let skipped = revoked_nb.react(News {
        opened: true,
        opened_ms: base_ms + 31_000,
        ..News::default()
    });
    assert!(skipped.ended_timers.is_empty());
    assert!(bridge_revoked.state().ended_timers.is_empty());
    assert!(revoked_nb.heard().is_empty());
    assert_eq!(bridge_revoked.state().cancelled_alarms.len(), 1);
    assert!(revoked_nb.session.timers.to_store().is_none());
}

#[test]
fn notify_sliding_window_rate_limit_and_suppression_reasons_with_fake_clock() {
    let base_ms = 1_800_000_000_000;
    let dir = tempdir().expect("temp vault");
    fs::create_dir_all(dir.path().join("Plugins")).expect("Plugins dir");
    let p1_rel = "Plugins/Pierwsze.md";
    let p1_id = "wasm:Plugins/Pierwsze.md";
    let p2_rel = "Plugins/Drugie.md";
    let p2_id = "wasm:Plugins/Drugie.md";
    fs::write(
        dir.path().join(p1_rel),
        super::wasm_note("e2e_hooks.wasm", "Pierwsze", &["write", "app", "ai"], ""),
    )
    .expect("Pierwsze");
    fs::write(
        dir.path().join(p2_rel),
        super::wasm_note("e2e_hooks.wasm", "Drugie", &["write", "app", "ai"], ""),
    )
    .expect("Drugie");
    approve(dir.path(), p1_rel);
    approve(dir.path(), p2_rel);
    let mut notebook = Notebook::opened(dir, switches(&[(p1_id, true), (p2_id, true)]));
    notebook.write("Łódź.md", "# Łódź\n");
    notebook.session.sync_from_disk();
    let clock = notebook.attach_fake_clock(base_ms);

    let burst = notebook
        .session
        .run_command(p1_id, "notify-burst", Some(&json!({ "count": 11 })));
    assert!(burst.ok, "{:?}", burst.error);
    assert_eq!(burst.value["shown"], json!(10));
    assert!(
        burst.value["lastReason"]
            .as_str()
            .unwrap_or("")
            .contains("10 an hour"),
        "{:?}",
        burst.value
    );

    // Separate extension is not affected by Pierwsze's quota.
    let other = notebook
        .session
        .run_command(p2_id, "notify-burst", Some(&json!({ "count": 1 })));
    assert_eq!(other.value["shown"], json!(1));

    // Exactly +1h after base_ms, Pierwsze may notify again.
    clock.store(base_ms + 3_600_000, Ordering::Relaxed);
    let recovered =
        notebook
            .session
            .run_command(p1_id, "notify-burst", Some(&json!({ "count": 1 })));
    assert_eq!(recovered.value["shown"], json!(1));

    // Suppression reasons: turned off, locked, unavailable, restricted mode.
    notebook.bridge.state().notifications_enabled = false;
    let off = notebook
        .session
        .run_command(p2_id, "notify-burst", Some(&json!({ "count": 1 })));
    assert_eq!(off.value["shown"], json!(0));
    assert_eq!(off.value["lastReason"], json!("turned off"));
    notebook.bridge.state().notifications_enabled = true;

    notebook.bridge.state().locked = true;
    let locked = notebook
        .session
        .run_command(p2_id, "notify-burst", Some(&json!({ "count": 1 })));
    assert_eq!(locked.value["shown"], json!(0));
    assert_eq!(locked.value["lastReason"], json!("locked"));
    notebook.bridge.state().locked = false;

    notebook.bridge.state().available = false;
    let unavail = notebook
        .session
        .run_command(p2_id, "notify-burst", Some(&json!({ "count": 1 })));
    assert_eq!(unavail.value["shown"], json!(0));
    assert_eq!(unavail.value["lastReason"], json!("not available here"));
    notebook.bridge.state().available = true;

    // Restricted Mode refuses notebook extensions.
    notebook.session.feed.window(true, None);
    let restricted =
        notebook
            .session
            .run_command(p2_id, "notify-burst", Some(&json!({ "count": 1 })));
    assert_eq!(restricted.value["shown"], json!(0));
    assert_eq!(restricted.value["lastReason"], json!("restricted mode"));
    notebook.session.feed.window(false, None);

    // Detached bridge returns "not available here".
    let saved_bridge = notebook.session.host_bridge.lock().unwrap().take();
    let detached =
        notebook
            .session
            .run_command(p2_id, "notify-burst", Some(&json!({ "count": 1 })));
    assert_eq!(detached.value["shown"], json!(0));
    assert_eq!(detached.value["lastReason"], json!("not available here"));
    *notebook.session.host_bridge.lock().unwrap() = saved_bridge;
}

#[test]
fn live_wasm_load_rollback_unload_and_inspect_docs() {
    use brulion_crypto::encode_base64;

    let fixture_bytes = std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../rust/crates/brulion-wasm-plugins/tests/fixtures/example_hello.wasm"),
    )
    .expect("read example_hello.wasm fixture");
    let valid_b64 = encode_base64(&fixture_bytes);

    let mut notebook = Notebook::opened(tempdir().expect("temp vault"), switches(&[]));

    // 1. Load read-only live WASM plugin (gen 1 — activates immediately).
    let loaded = notebook.session.load_live_extension(
        super::super::dto::LiveExtensionSnapshot {
            id: "live-wasm-test".to_owned(),
            title: "Live WASM Żółć".to_owned(),
            source: String::new(),
            permissions: Vec::new(),
            who: "agent".to_owned(),
            wasm_base64: Some(valid_b64.clone()),
        },
        false,
    );
    assert!(loaded.result.ok, "{:?}", loaded.result.error);
    assert_eq!(loaded.result.abi_version, Some(1));
    let g1 = loaded.result.generation.expect("gen 1");
    assert!(loaded.result.commands.iter().any(|c| c == "hello"));
    assert!(
        loaded
            .overlay
            .runtime_plugins
            .iter()
            .any(|p| p.id == "live-wasm-test" && p.ephemeral && p.generation == g1)
    );

    // 2. Broken WASM reload MUST fail AND keep gen 1 live untouched.
    let bad = notebook.session.load_live_extension(
        super::super::dto::LiveExtensionSnapshot {
            id: "live-wasm-test".to_owned(),
            title: "Broken".to_owned(),
            source: String::new(),
            permissions: Vec::new(),
            who: "agent".to_owned(),
            wasm_base64: Some(encode_base64(b"not a wasm module")),
        },
        false,
    );
    assert!(!bad.result.ok);
    assert_eq!(bad.result.generation, Some(g1));
    assert!(notebook.session.wasm_engine.is_loaded("live-wasm-test"));

    // 3. inspect_runtime_dto & list_plugin_docs_dto include the live WASM plugin.
    let inspect = notebook.session.inspect_runtime_dto();
    assert_eq!(inspect.abi_supported, vec![1, 2]);
    assert!(
        inspect
            .plugins
            .iter()
            .any(|p| p.id == "live-wasm-test" && p.generation == g1)
    );
    let docs = notebook.session.list_plugin_docs_dto();
    assert!(docs.plugins.iter().any(|d| d.id == "live-wasm-test"));
    let doc = notebook
        .session
        .read_plugin_doc_dto("live-wasm-test", None, false, None)
        .expect("read live WASM README");
    assert!(doc.content.contains("Live WASM Żółć"));

    // 4. Unload removes the live WASM plugin and its overlay entry.
    let (unloaded, overlay_after) = notebook
        .session
        .unload_live_extension("live-wasm-test", false);
    assert!(unloaded.unloaded);
    assert!(!notebook.session.wasm_engine.is_loaded("live-wasm-test"));
    assert!(
        !overlay_after
            .runtime_plugins
            .iter()
            .any(|p| p.id == "live-wasm-test")
    );
}
