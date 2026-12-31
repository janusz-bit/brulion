//! Enablement switches, approval gating, module gating, live reload, and command smoke tests.

use std::fs;

use brulion_extensions::VariantMap;
use serde_json::{Value as JsonValue, json};
use tempfile::tempdir;
use tokio::sync::oneshot;

use crate::backend::AppBackend;

use super::super::EnabledMap;
use super::super::calls::CallStep;
use super::super::commands::{enabled_map_of, search_exercises_if_enabled};
use super::super::dto::{ExtCommandResultDto, ExtNodeDto, LiveExtensionSnapshot};
use super::super::policy::{EXT_APPROVALS_REL, EXT_OVERRIDE_DIR_REL, source_fingerprint};
use super::super::session::{SharedVmState, VmNotebook, VmSession};
use super::super::worker::ensure_session;
use super::{approve, hello_wasm_note, is_loaded, listed, switches};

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

/// A notebook with one extension of each kind that is not built in.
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

    let eval = session.eval_console("return 1", Some(id));
    assert!(!eval.ok);
    let err = eval.error.unwrap_or_default();
    assert!(err.contains(reason), "eval_console({id}): {err}");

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
    assert!(
        !logged(&session, "TOP-LEVEL-RAN"),
        "no top level may have run"
    );
    for id in [
        PAGE_ID,
        WASM_ID,
        FILE_ID,
        "licznik-slow",
        "hello",
        "narzedzie",
    ] {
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
    assert!(!logged(&session, "TOP-LEVEL-RAN"));
    for id in [PAGE_ID, WASM_ID, FILE_ID, "licznik-slow", "hello"] {
        assert_every_call_refused(&mut session, id, "requires approval");
    }

    // An approvals file that cannot be read approves nothing.
    fs::create_dir_all(dir.path().join(".brulion")).expect("create .brulion");
    fs::write(dir.path().join(EXT_APPROVALS_REL), "{ not json").expect("broken approvals");
    session.sync_and_refresh();
    assert!(!is_loaded(&session, PAGE_ID) && !is_loaded(&session, WASM_ID));
    fs::remove_file(dir.path().join(EXT_APPROVALS_REL)).expect("remove broken approvals");

    // 3. Approved: now, and only now, the code runs.
    for rel in [PAGE, "Plugins/Hello.md", FILE] {
        approve(dir.path(), rel);
    }
    session.sync_and_refresh();
    assert!(logged(&session, "TOP-LEVEL-RAN strona"));
    assert!(logged(&session, "TOP-LEVEL-RAN plik"));
    let list = session.list_dto();
    for id in [PAGE_ID, WASM_ID, FILE_ID] {
        let ext = listed(&list, id);
        assert!(ext.enabled, "{id}: {ext:?}");
        assert_eq!(ext.state, "running");
        assert!(ext.errors.is_empty(), "{:?}", ext.errors);
        assert!(is_loaded(&session, id));
    }
    assert!(
        listed(&list, WASM_ID)
            .commands
            .iter()
            .any(|c| c.id == "hello")
    );
    assert!(listed(&list, PAGE_ID).views.iter().any(|v| v.id == "main"));
    let view = session.render_view(PAGE_ID, Some("main"), None);
    assert!(view.error.is_none(), "{:?}", view.error);
    assert_eq!(view.extension_id, PAGE_ID);
    let cmd = session.run_command("hello", "hello", None);
    assert!(cmd.ok, "{:?}", cmd.error);
    let cmd = session.run_command(FILE_ID, "powitaj", None);
    assert!(cmd.ok, "{:?}", cmd.error);
    assert_eq!(cmd.output, "cześć");

    // 4. The page changes (a sync brings another version): the approval no longer covers
    //    it, so the old code is unloaded and the new one never starts.
    fs::write(
        dir.path().join(PAGE),
        page_source("TOP-LEVEL-RAN podmieniona"),
    )
    .expect("page");
    session.sync_and_refresh();
    assert!(!is_loaded(&session, PAGE_ID));
    assert!(!logged(&session, "TOP-LEVEL-RAN podmieniona"));
    assert_eq!(listed(&session.list_dto(), PAGE_ID).state, "approval");
    assert_every_call_refused(&mut session, PAGE_ID, "requires approval");
    assert!(is_loaded(&session, WASM_ID), "the others stay as they were");

    // 5. Switched off again: unloaded at once.
    session.set_enabled_map(&switches(&[
        (PAGE_ID, true),
        (WASM_ID, false),
        (FILE_ID, true),
    ]));
    assert!(!is_loaded(&session, WASM_ID));
    assert_every_call_refused(&mut session, WASM_ID, "switched off");
    assert!(is_loaded(&session, FILE_ID));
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
    // The others are not touched by it.
    assert!(listed(&list, "nawyki").enabled);
    assert!(is_loaded(&session, "nawyki"));

    // On: it loads and renders.
    session.set_enabled_map(&EnabledMap::new());
    assert!(is_loaded(&session, "silownia"));
    let view = session.render_view("silownia", Some("today"), None);
    assert!(view.error.is_none(), "{:?}", view.error);

    // Off again while the session lives: unloaded, not kept running.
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
    fs::write(vault_dir.join(PAGE), page_source("strona")).expect("page");
    fs::write(vault_dir.join("Plugins/Hello.md"), hello_wasm_note()).expect("wasm note");

    // The app's own shell: its list, its switches, its approvals.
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
    assert!(ids.iter().any(|id| id == PAGE_ID), "{ids:?}");
    assert!(ids.iter().any(|id| id == WASM_ID), "{ids:?}");

    let mut session =
        VmSession::open_with(&root, "en", enabled_map_of(&mut backend)).expect("open VM session");
    let list = session.list_dto();
    // Every extension the shell lists is in the VM's list under the same id, once; the VM
    // adds none under an id of its own making.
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

    // Switched on and approved through the shell: the VM takes both as they are.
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
    // The page beside it was neither switched on nor approved.
    assert!(!is_loaded(&session, PAGE_ID));

    // Switched off through the shell: unloaded.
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
fn edited_builtin_source_runs_only_when_approved_and_builtin_is_on() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let edited = dir.path().join(EXT_OVERRIDE_DIR_REL).join("nawyki.luau");
    let override_rel = format!("{EXT_OVERRIDE_DIR_REL}/nawyki.luau");
    let custom_src = "brulion.view(\"edytowany\", function()\n  return brulion.ui.column({ brulion.ui.heading(\"Nawyki po mojemu\") })\nend)\n";
    fs::create_dir_all(edited.parent().expect("override dir")).expect("create override dir");
    fs::write(&edited, custom_src).expect("write edited source");

    // An unapproved `.brulion/extensions/nawyki.luau` (e.g. from sync/import) MUST NOT run:
    // the VM falls back safely to the shipped built-in.
    let mut session = VmSession::open(&root, "pl").expect("open VM session");
    let unapproved_list = session.list_dto();
    let unapproved_habits = listed(&unapproved_list, "nawyki");
    assert!(unapproved_habits.path.is_none());
    assert!(
        !unapproved_habits.views.iter().any(|v| v.id == "edytowany"),
        "unapproved override file in .brulion/extensions/ must never execute"
    );

    // Once approved on this device (as `extensions.saveSource` records), the edited source runs.
    approve(dir.path(), &override_rel);
    session.sync_and_refresh();
    let list = session.list_dto();
    let habits = listed(&list, "nawyki");
    assert!(habits.builtin && habits.enabled);
    assert!(habits.errors.is_empty(), "{:?}", habits.errors);
    assert_eq!(
        habits.path.as_deref(),
        Some(".brulion/extensions/nawyki.luau")
    );
    assert_eq!(
        habits
            .views
            .iter()
            .map(|v| v.id.as_str())
            .collect::<Vec<_>>(),
        ["edytowany"]
    );
    let view = session.render_view("nawyki", Some("edytowany"), None);
    assert!(view.error.is_none(), "{:?}", view.error);
    assert_eq!(view.title, "Nawyki po mojemu");

    // Switched off, the edited source is not run either.
    session.set_enabled_map(&switches(&[("nawyki", false)]));
    assert!(!is_loaded(&session, "nawyki"));
    assert_every_call_refused(&mut session, "nawyki", "switched off");
    session.set_enabled_map(&EnabledMap::new());
    assert!(is_loaded(&session, "nawyki"));

    // "Restore" removes the file: the built-in as shipped is back.
    fs::remove_file(&edited).expect("remove edited source");
    session.sync_and_refresh();
    let list = session.list_dto();
    let habits = listed(&list, "nawyki");
    assert!(habits.path.is_none());
    assert!(!habits.views.is_empty());
    assert!(!habits.views.iter().any(|v| v.id == "edytowany"));
}

#[test]
fn page_replacing_a_builtin_does_so_only_when_switched_on_and_approved() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let rel = "Moje nawyki.md";
    let id = "page:Moje nawyki.md";
    fs::write(
        dir.path().join(rel),
        "---\ntags: [extension]\noverrides: nawyki\n---\n\n```luau\nbrulion.view(\"cień\", function()\n  return brulion.ui.column({ brulion.ui.heading(\"Podmienione nawyki\") })\nend)\n```\n",
    )
    .expect("write shadow page");

    // Found in the notebook, it changes nothing by itself.
    let mut session = VmSession::open(&root, "pl").expect("open VM session");
    let list = session.list_dto();
    assert_eq!(listed(&list, id).state, "off");
    assert!(!listed(&list, "nawyki").views.iter().any(|v| v.id == "cień"));
    assert!(listed(&list, "nawyki").path.is_none());

    session.set_enabled_map(&switches(&[(id, true)]));
    assert_eq!(listed(&session.list_dto(), id).state, "approval");
    assert!(
        !listed(&session.list_dto(), "nawyki")
            .views
            .iter()
            .any(|v| v.id == "cień")
    );

    // Switched on and approved: the built-in runs the page's code, under its own id.
    approve(dir.path(), rel);
    session.sync_and_refresh();
    let list = session.list_dto();
    assert_eq!(listed(&list, id).state, "running");
    assert_eq!(listed(&list, "nawyki").path.as_deref(), Some(rel));
    assert!(listed(&list, "nawyki").views.iter().any(|v| v.id == "cień"));
    assert!(
        !is_loaded(&session, id),
        "the page's code runs as the built-in only"
    );
    for target in ["nawyki", id] {
        let view = session.render_view(target, Some("cień"), None);
        assert!(view.error.is_none(), "{target}: {:?}", view.error);
        assert_eq!(view.title, "Podmienione nawyki");
    }

    // With the built-in switched off the page does not run in its place.
    session.set_enabled_map(&switches(&[(id, true), ("nawyki", false)]));
    assert!(!is_loaded(&session, "nawyki"));
    assert_every_call_refused(&mut session, "nawyki", "switched off");
    assert_eq!(listed(&session.list_dto(), id).state, "blocked");
}

#[test]
fn session_keeps_loaded_extensions_until_their_code_or_switch_changes() {
    let dir = tempdir().expect("temp vault");
    let root = VmNotebook::in_notebook_state(&dir.path().to_string_lossy());
    let counter = |greeting: &str| {
        format!(
            "---\ntags: [extension]\n---\n\n```luau\nlocal renders = 0\nbrulion.view(\"main\", function()\n  renders = renders + 1\n  return brulion.ui.column({{ brulion.ui.heading(\"{greeting} \" .. renders) }})\nend)\n```\n"
        )
    };
    fs::write(dir.path().join(PAGE), counter("Render")).expect("page");
    approve(dir.path(), PAGE);
    let on = switches(&[(PAGE_ID, true)]);

    let mut slot: Option<VmSession> = None;
    let shared = SharedVmState::default();
    let title = |slot: &mut Option<VmSession>, locale: Option<&str>, map: Option<&EnabledMap>| {
        let session = ensure_session(slot, &root, locale, map, &shared).expect("session");
        let _ = session.list_dto();
        session.render_view(PAGE_ID, Some("main"), None).title
    };

    // Each request — a list, a render — finds the session as the last one left it: the
    // page's own counter goes on instead of starting over with freshly loaded code.
    assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Render 1");
    assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Render 2");
    // Another note changes: nothing of the extension did.
    fs::write(dir.path().join("Zakupy.md"), "- mleko\n- żółty ser\n").expect("note");
    assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Render 3");
    // The remote control's call names neither a language nor the switches.
    assert_eq!(title(&mut slot, None, None), "Render 4");

    // Its code changes and is approved: loaded anew.
    fs::write(dir.path().join(PAGE), counter("Nowy")).expect("page");
    approve(dir.path(), PAGE);
    assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Nowy 1");
    assert_eq!(title(&mut slot, Some("pl"), Some(&on)), "Nowy 2");

    // Switched off: unloaded with the very request that says so.
    let off = switches(&[(PAGE_ID, false)]);
    let session =
        ensure_session(&mut slot, &root, Some("pl"), Some(&off), &shared).expect("session");
    assert!(!is_loaded(session, PAGE_ID));
    // A new language makes a new session; the switches go with it.
    let session = ensure_session(&mut slot, &root, Some("en"), None, &shared).expect("session");
    assert_eq!(session.locale, "en");
    assert!(!is_loaded(session, PAGE_ID));
    assert_eq!(listed(&session.list_dto(), PAGE_ID).state, "off");
}

#[test]
fn required_module_page_runs_only_in_its_approved_version() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    fs::write(
        dir.path().join("Biblioteka.md"),
        "---\ntags: [extension]\n---\n\n```luau\nreturn { nazwa = \"biblioteka\" }\n```\n",
    )
    .expect("module page");
    fs::write(
        dir.path().join(PAGE),
        "---\ntags: [extension]\n---\n\n```luau\nbrulion.view(\"main\", function()\n  local ok, lib = pcall(brulion.require, \"Biblioteka\")\n  local text = ok and lib.nazwa or (\"ERR \" .. tostring(lib))\n  return brulion.ui.column({ brulion.ui.heading(text) })\nend)\n```\n",
    )
    .expect("page");
    approve(dir.path(), PAGE);

    let mut session =
        VmSession::open_with(&root, "pl", switches(&[(PAGE_ID, true)])).expect("open VM session");
    // An approved extension cannot pull in code that nobody approved.
    let view = session.render_view(PAGE_ID, Some("main"), None);
    assert!(view.error.is_none(), "{:?}", view.error);
    assert!(
        view.title.contains("waits for approval"),
        "unexpected: {}",
        view.title
    );

    approve(dir.path(), "Biblioteka.md");
    let view = session.render_view(PAGE_ID, Some("main"), None);
    assert_eq!(view.title, "biblioteka");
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
    let broken_rel = "Broken.md";
    let broken_id = "page:Broken.md";
    fs::write(
        dir.path().join(broken_rel),
        "---\ntags: [extension]\n---\n\n```luau\nerror(\"boom during load\")\n```\n",
    )
    .expect("write broken extension");
    approve(dir.path(), broken_rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(broken_id, true)])).expect("open VM session");
    assert!(
        !session.loaded.contains_key(broken_id),
        "failed extension load MUST NOT be inserted into self.loaded"
    );
    let list = session.list_dto();
    let meta = listed(&list, broken_id);
    assert_eq!(meta.state, "error");
    assert!(!meta.enabled);
    assert!(
        meta.errors.iter().any(|e| e.contains("boom during load")),
        "expected load error recorded, got: {:?}",
        meta.errors
    );
    let rendered = session.render_view(broken_id, None, None);
    assert!(rendered.error.is_some());
}

#[test]
fn dispatch_action_form_state_overrides_default_payload() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let rel = "FormCheck.md";
    let id = "page:FormCheck.md";
    fs::write(
        dir.path().join(rel),
        "---\ntags: [extension]\n---\n\n```luau\nlocal last_value = \"none\"\nbrulion.view(\"main\", function()\n  return brulion.ui.column({ brulion.ui.heading(last_value) })\nend, {\n  submit = function(args)\n    last_value = tostring(args.name or \"missing\")\n    return { message = last_value }\n  end\n})\n```\n",
    )
    .expect("write form test extension");
    approve(dir.path(), rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
    let res = session.dispatch_action(
        id,
        Some("main"),
        "submit",
        Some(&json!({ "name": "static-default" })),
        Some(&json!({ "name": "user-entered" })),
    );
    assert!(res.ok, "action failed: {:?}", res.error);
    assert_eq!(res.toast.as_deref(), Some("user-entered"));
    assert_eq!(res.view.title, "user-entered");
}

#[test]
fn on_app_callback_works_and_luau_overlay_pushes_to_app_shell() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let rel = "AppOverlayExt.md";
    let id = "page:AppOverlayExt.md";
    fs::write(
        dir.path().join(rel),
        concat!(
            "---\ntags: [extension]\npermissions: [app]\n---\n\n",
            "```luau\n",
            "brulion.view(\"main\", function()\n",
            "  local st = brulion.app.state()\n",
            "  return brulion.ui.column({ brulion.ui.heading(\"lang:\" .. tostring(st.language)) })\n",
            "end)\n",
            "brulion.app.contribute(\"toolbar\", {\n",
            "  id = \"hello_btn\",\n",
            "  label = \"Hello Luau\",\n",
            "  view = \"main\"\n",
            "})\n",
            "brulion.app.theme({ accent = \"#ff3366\" })\n",
            "brulion.app.inputRule({ match = \"->\", replace = \"→\" })\n",
            "```\n"
        ),
    )
    .expect("write app overlay ext");
    approve(dir.path(), rel);

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(id, true)])).expect("open VM session");
    let view = session.render_view(id, Some("main"), None);
    assert!(view.error.is_none(), "on_app should work: {:?}", view.error);
    assert_eq!(view.title, "lang:en");

    let overlay = session.collect_host_overlay(false);
    assert!(
        overlay.contributions.iter().any(|c| c.id == "hello_btn"),
        "expected toolbar contribution in overlay: {:?}",
        overlay.contributions
    );
    assert!(
        overlay.input_rules.iter().any(|r| r.replace == "→"),
        "expected input rule in overlay: {:?}",
        overlay.input_rules
    );
    assert!(
        !overlay.theme_vars.is_empty(),
        "expected theme CSS variables in overlay"
    );

    // Push Luau overlay into AppBackend -> AppShell::set_host_extension_overlay.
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
            .is_some_and(|arr| arr.iter().any(|c| c["id"] == "hello_btn")),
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
        // (The VM lists by name, the shell as the manifest registers them.)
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
fn live_code_is_listed_offered_and_taken_out_by_its_row() {
    let dir = tempdir().expect("temp vault");
    let rel = "Licznik słów.md";
    let page_id = "page:Licznik słów.md";
    fs::write(
        dir.path().join(rel),
        page_source("ze strony").replace(
            "end)\n```\n",
            "end)\nbrulion.command('licz', function() return 'strona' end)\n```\n",
        ),
    )
    .expect("page");
    approve(dir.path(), rel);
    let mut backend = AppBackend::with_paths(None, Some(dir.path().to_path_buf()), None);
    backend
        .dispatch(
            "extensions.toggle",
            json!({ "id": page_id, "enabled": true }),
        )
        .expect("toggle");
    let mut session = VmSession::open_with(
        &dir.path().to_string_lossy(),
        "pl",
        switches(&[(page_id, true)]),
    )
    .expect("session");
    let mut told = |session: &VmSession| -> JsonValue {
        backend.update_host_extension_overlay(Some(session.collect_host_overlay(false)));
        backend
            .dispatch("extensions.list", json!({}))
            .expect("extensions.list")["overlay"]
            .clone()
    };
    let commands = |overlay: &JsonValue| -> Vec<String> {
        overlay["commands"]
            .as_array()
            .expect("commands")
            .iter()
            .map(|c| {
                format!(
                    "{} | {} | {}",
                    c["extension"].as_str().unwrap_or_default(),
                    c["extensionTitle"].as_str().unwrap_or_default(),
                    c["label"].as_str().unwrap_or_default()
                )
            })
            .collect()
    };
    assert_eq!(
        commands(&told(&session)),
        ["page:Licznik słów.md | Licznik słów | licz"]
    );
    assert!(listed(&session.list_dto(), page_id).live.is_none());

    // New live code: a row of its own, its command and labelled view offered at once.
    let spec = |id: &str, label: &str, says: &str| LiveExtensionSnapshot {
        id: id.to_owned(),
        title: "Na\nżywo".to_owned(),
        source: format!(
            "brulion.command('licz', function() return '{says}' end, {{ label = '{label}' }})\n\
             brulion.view('panel', function() return {{ brulion.ui.heading('x') }} end, {{}}, {{ label = 'Panel \\u{{202e}}na żywo' }})"
        ),
        permissions: vec!["write".to_owned()],
        who: "Claude".to_owned(),
        wasm_base64: None,
    };
    assert!(
        session
            .load_live_extension(spec("nowe", "Policz\\nto", "nowe"), false)
            .result
            .ok
    );
    let row = listed(&session.list_dto(), "nowe").clone();
    assert_eq!(row.live.as_deref(), Some("Claude"));
    assert!(row.path.is_none() && row.enabled);
    let overlay = told(&session);
    assert_eq!(overlay["live"], json!(["nowe"]));
    assert_eq!(
        commands(&overlay),
        [
            "nowe | Na żywo | Policz to",
            "page:Licznik słów.md | Licznik słów | licz"
        ]
    );
    assert!(
        overlay["destinations"]
            .as_array()
            .is_some_and(|d| d.iter().any(|d| d["label"] == "Panel na żywo")),
        "{overlay}"
    );
    assert!(session.unload_live_extension("nowe", false).0.unloaded);
    assert_eq!(commands(&told(&session)).len(), 1);
    assert!(!session.unload_live_extension("nowe", false).0.unloaded);

    // Live code over the page of the same name: the page's row runs it, and gives it back.
    let loaded = session.load_live_extension(spec("licznik-slow", "Licz", "żywe"), false);
    assert!(loaded.result.ok && loaded.result.replaced);
    assert_eq!(loaded.result.commands, ["licz"]);
    assert_eq!(
        listed(&session.list_dto(), page_id).live.as_deref(),
        Some("Claude")
    );
    assert_eq!(told(&session)["live"], json!([page_id]));
    let ran = |session: &mut VmSession| session.run_command(page_id, "licz", None).output;
    assert_eq!(ran(&mut session), "żywe");
    assert!(session.unload_live_extension(page_id, false).0.unloaded);
    assert_eq!(ran(&mut session), "strona");
    assert!(listed(&session.list_dto(), page_id).live.is_none());
}

#[test]
fn live_code_loaded_again_over_a_page_takes_its_new_permissions_and_ends_its_calls() {
    let dir = tempdir().expect("temp vault");
    let rel = "Licznik słów.md";
    let page_id = "page:Licznik słów.md";
    fs::write(
        dir.path().join(rel),
        "---\ntags: [extension]\n---\n\n```luau\nbrulion.command('pytaj', function() return 'strona' end)\n```\n",
    )
    .expect("page");
    approve(dir.path(), rel);
    let mut session = VmSession::open_with(
        &dir.path().to_string_lossy(),
        "pl",
        switches(&[(page_id, true)]),
    )
    .expect("session");
    // By the page's name: it runs under the page's id.
    let spec = |source: &str, permissions: &[&str]| LiveExtensionSnapshot {
        id: "licznik-slow".to_owned(),
        title: "Na żywo".to_owned(),
        source: source.to_owned(),
        permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
        who: "Claude".to_owned(),
        wasm_base64: None,
    };
    let asks = "brulion.command('pytaj', function() return brulion.ai('Cześć') end)";
    let entries = |session: &VmSession| -> Vec<String> {
        session
            .engine
            .extensions()
            .into_iter()
            .filter(|id| id.contains("icznik"))
            .collect()
    };

    assert!(
        session
            .load_live_extension(spec(asks, &["ai"]), false)
            .result
            .ok
    );
    let CallStep::Model { mut ticket, .. } = session.start_command(page_id, "pytaj", None, None)
    else {
        panic!("it asks the model");
    };

    // The same code without the permission: the call that waits is over, the next is refused.
    assert!(
        session
            .load_live_extension(spec(asks, &[]), false)
            .result
            .ok
    );
    assert_eq!(
        ticket.call_gone.try_recv(),
        Err(oneshot::error::TryRecvError::Closed)
    );
    assert!(
        session
            .answer_model(ticket.id, VariantMap::new(), 0)
            .is_none()
    );
    assert!(listed(&session.list_dto(), page_id).permissions.is_empty());
    let refused = |session: &mut VmSession| {
        let why = session.run_command(page_id, "pytaj", None).error;
        assert!(
            why.as_deref()
                .is_some_and(|e| e.contains("permission denied: ai")),
            "{why:?}"
        );
    };
    refused(&mut session);

    // Code that does not load: the version before it goes on, once and under the page's id.
    let broken = session.load_live_extension(spec("to nie jest luau(", &["ai"]), false);
    assert!(!broken.result.ok);
    assert_eq!(entries(&session), [page_id]);
    refused(&mut session);
    assert_eq!(
        listed(&session.list_dto(), page_id).live.as_deref(),
        Some("Claude")
    );

    assert!(
        session
            .unload_live_extension("licznik-slow", false)
            .0
            .unloaded
    );
    assert_eq!(entries(&session), [page_id]);
    assert_eq!(session.run_command(page_id, "pytaj", None).output, "strona");

    // Nor does broken code take the page's own place.
    assert!(!session.load_live_extension(spec("(", &[]), false).result.ok);
    assert_eq!(entries(&session), [page_id]);
    assert_eq!(session.run_command(page_id, "pytaj", None).output, "strona");
}

#[test]
fn the_shell_is_told_which_builtins_the_notebooks_own_code_replaces() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let rel = "Moja siłownia.md";
    let id = "page:Moja siłownia.md";
    fs::write(
        dir.path().join(rel),
        "---\ntags: [extension]\noverrides: silownia\n---\n\n```luau\nbrulion.command('moje', function() return 'moje' end)\n```\n",
    )
    .expect("page");
    approve(dir.path(), rel);
    let told = |session: &VmSession| {
        serde_json::to_value(session.collect_host_overlay(false)).expect("overlay")["replaced"]
            .clone()
    };
    let mut session = VmSession::open_with(&root, "pl", switches(&[(id, false)])).expect("session");
    assert_eq!(told(&session), json!([]));
    session.set_enabled_map(&switches(&[(id, true)]));
    assert_eq!(session.run_command("silownia", "moje", None).output, "moje");
    assert_eq!(told(&session), json!(["silownia"]));
    // The device's own edit of a built-in is no code of the notebook.
    session.set_enabled_map(&switches(&[(id, false)]));
    let edited = "brulion.command('moje', function() return 'zmienione' end)";
    let own = format!("{EXT_OVERRIDE_DIR_REL}/silownia.luau");
    fs::create_dir_all(dir.path().join(EXT_OVERRIDE_DIR_REL)).expect("folder");
    fs::write(dir.path().join(&own), edited).expect("edited source");
    approve(dir.path(), &own);
    session.sync_and_refresh();
    assert_eq!(
        session.run_command("silownia", "moje", None).output,
        "zmienione"
    );
    assert_eq!(told(&session), json!([]));
}

#[test]
fn module_gate_accepts_page_prefixed_approval_key() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let mod_text =
        "---\ntags: [extension]\n---\n\n```luau\nreturn { value = \"from-page-key\" }\n```\n";
    fs::write(dir.path().join("ModPage.md"), mod_text).expect("module page");
    fs::write(
        dir.path().join(PAGE),
        "---\ntags: [extension]\n---\n\n```luau\nbrulion.view(\"main\", function()\n  local lib = brulion.require(\"ModPage\")\n  return brulion.ui.column({ brulion.ui.heading(lib.value) })\nend)\n```\n",
    )
    .expect("main page");
    approve(dir.path(), PAGE);

    // Approve the module ONLY under `page:ModPage.md` (not bare `ModPage.md`).
    let approvals_file = dir.path().join(EXT_APPROVALS_REL);
    let mut doc: JsonValue = serde_json::from_slice(&fs::read(&approvals_file).unwrap()).unwrap();
    doc["approvals"]["page:ModPage.md"] = json!({
        "hash": source_fingerprint(mod_text),
        "source": mod_text,
        "permissions": [],
        "approvedAtMs": 0,
    });
    fs::write(&approvals_file, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();

    let mut session =
        VmSession::open_with(&root, "en", switches(&[(PAGE_ID, true)])).expect("open VM session");
    let view = session.render_view(PAGE_ID, Some("main"), None);
    assert!(
        view.error.is_none(),
        "module_gate should accept page: key: {:?}",
        view.error
    );
    assert_eq!(view.title, "from-page-key");
}

#[test]
fn module_gate_refuses_unapproved_disk_overwrite_before_index_refresh() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let mod_path = "Biblioteka żółć.md";
    let mod_v1 = "---\ntags: [extension]\n---\n\n```luau\nreturn { version = \"v1\" }\n```\n";
    let mod_v2 = "---\ntags: [extension]\n---\n\n```luau\nreturn { version = \"v2\" }\n```\n";
    let mod_v3 = "---\ntags: [extension]\n---\n\n```luau\nreturn { version = \"v3\" }\n```\n";
    fs::write(dir.path().join(mod_path), mod_v1).expect("write v1 module");
    fs::write(
        dir.path().join(PAGE),
        concat!(
            "---\ntags: [extension]\npermissions: [write]\n---\n\n",
            "```luau\n",
            "brulion.view(\"main\", function()\n",
            "  local ok, lib = pcall(brulion.require, \"Biblioteka żółć\")\n",
            "  local text = ok and lib.version or (\"ERR \" .. tostring(lib))\n",
            "  return brulion.ui.column({ brulion.ui.heading(text) })\n",
            "end)\n",
            "brulion.command(\"dry_rewrite\", function(ctx)\n",
            "  local check = brulion.checkExtension(\"DryCheck\", ctx.args.code)\n",
            "  if check.ok then return \"OK\" end\n",
            "  return \"ERR \" .. tostring(check.error)\n",
            "end)\n",
            "```\n",
        ),
    )
    .expect("write main page");
    approve(dir.path(), PAGE);
    approve(dir.path(), mod_path);

    // 1. Unmodified approved module still runs and returns "v1".
    {
        let mut session = VmSession::open_with(&root, "pl", switches(&[(PAGE_ID, true)]))
            .expect("open VM session for v1");
        let view = session.render_view(PAGE_ID, Some("main"), None);
        assert!(view.error.is_none(), "{:?}", view.error);
        assert_eq!(view.title, "v1");
    }

    // 2. Open VmSession (index holds approved v1), then overwrite on disk with unapproved v2
    // without refreshing the index. `module_gate` MUST refuse v2 rather than approving stale
    // indexed v1 while `NotebookHost::module` executes v2 from disk.
    let mut session = VmSession::open_with(&root, "pl", switches(&[(PAGE_ID, true)]))
        .expect("open VM session before overwrite");
    fs::write(dir.path().join(mod_path), mod_v2).expect("overwrite module on disk with v2");

    let refused = session.render_view(PAGE_ID, Some("main"), None);
    assert!(refused.error.is_none(), "{:?}", refused.error);
    assert!(
        refused.title.contains("waits for approval"),
        "unapproved disk overwrite must be refused, got: {}",
        refused.title
    );
    assert!(
        !refused.title.contains("v2"),
        "unapproved v2 must never execute, got: {}",
        refused.title
    );

    // 3. Approving the updated v2 allows it to run cleanly.
    approve(dir.path(), mod_path);
    let approved = session.render_view(PAGE_ID, Some("main"), None);
    assert!(approved.error.is_none(), "{:?}", approved.error);
    assert_eq!(approved.title, "v2");

    // 4. An unapproved dry-run rewrite inside `brulion.checkExtension` must also be refused.
    let dry_code = format!(
        "---\ntags: [extension]\npermissions: [write]\n---\n```luau\nbrulion.write({mod_path:?}, {mod_v3:?})\nlocal lib = brulion.require(\"Biblioteka żółć\")\nassert(lib.version == \"v3\")\n```\n"
    );
    let dry = session.run_command(PAGE_ID, "dry_rewrite", Some(&json!({ "code": dry_code })));
    assert!(dry.ok, "{:?}", dry.error);
    assert!(
        dry.output.contains("waits for approval"),
        "unapproved dry-run rewrite must be refused, got: {}",
        dry.output
    );

    // 5. Even after v2 was already required once in this session, overwriting on disk with
    // unapproved v3 without refreshing the index causes the next require to fail closed.
    fs::write(dir.path().join(mod_path), mod_v3).expect("overwrite module on disk with v3");
    let after_cached = session.render_view(PAGE_ID, Some("main"), None);
    assert!(after_cached.error.is_none(), "{:?}", after_cached.error);
    assert!(
        after_cached.title.contains("waits for approval"),
        "overwrite after prior require must still fail closed, got: {}",
        after_cached.title
    );
}

#[test]
fn module_gate_accepts_bom_prefixed_approved_polish_module() {
    let dir = tempdir().expect("temp vault");
    let root = dir.path().to_string_lossy().into_owned();
    let mod_path = "Biblioteka żółć.md";
    let mod_bom =
        "\u{feff}---\ntags: [extension]\n---\n\n```luau\nreturn { value = \"bom-ok\" }\n```\n";
    fs::write(dir.path().join(mod_path), mod_bom).expect("write BOM module");
    fs::write(
        dir.path().join(PAGE),
        "---\ntags: [extension]\n---\n\n```luau\nbrulion.view(\"main\", function()\n  local lib = brulion.require(\"Biblioteka żółć\")\n  return brulion.ui.column({ brulion.ui.heading(lib.value) })\nend)\n```\n",
    )
    .expect("write main page");
    approve(dir.path(), PAGE);

    // Approve the BOM-prefixed module under `page:<path>` (as `extensions.approveVersion` does
    // on raw UTF-8 file bytes).
    let approvals_file = dir.path().join(EXT_APPROVALS_REL);
    let mut doc: JsonValue = serde_json::from_slice(&fs::read(&approvals_file).unwrap()).unwrap();
    doc["approvals"][format!("page:{mod_path}")] = json!({
        "hash": source_fingerprint(mod_bom),
        "source": mod_bom,
        "permissions": [],
        "approvedAtMs": 0,
    });
    fs::write(&approvals_file, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();

    let mut session =
        VmSession::open_with(&root, "pl", switches(&[(PAGE_ID, true)])).expect("open VM session");
    let view = session.render_view(PAGE_ID, Some("main"), None);
    assert!(view.error.is_none(), "{:?}", view.error);
    assert_eq!(view.title, "bom-ok");
}
