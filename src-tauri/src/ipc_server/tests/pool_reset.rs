//! Tests for the F4 test-harness pool reset (`command test-pool-reset <folder>`).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use brulion_ipc::protocol::control_error;
use tauri::WebviewWindowBuilder;
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};

use crate::backend::AppBackend;
use crate::ipc_server::bridge::Dispatched;
use crate::ipc_server::bridge::MethodFailure;
use crate::ipc_server::dispatch::dispatch_control_method;
use crate::ipc_server::pool_reset::{
    POOL_ENV, POOL_RESET_COMMAND, pool_reset_notebook, pool_reset_target, pool_rpc, pool_today,
};
use crate::ipc_server::runtime::IpcShared;

/// What the page's own RPC needs of an app, and its main window.
struct Stage {
    app: tauri::App<MockRuntime>,
    window: tauri::WebviewWindow<MockRuntime>,
    shared: IpcShared,
}

fn stage() -> Stage {
    let gate = crate::startup::StartupGate::new();
    gate.mark_ready();
    let app = mock_builder()
        .manage(gate)
        .manage(crate::watch::Watchers::default())
        .manage(crate::automation::AutomationRuntime::default())
        .manage(crate::notebook_windows::NotebookWindows::default())
        .manage(Mutex::new(AppBackend::new()))
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, crate::tray::MAIN_WINDOW, Default::default())
        .build()
        .unwrap();
    let shared = IpcShared::new("test".to_owned(), String::new(), true);
    Stage {
        app,
        window,
        shared,
    }
}

impl Stage {
    fn rpc(&self, method: &str, params: serde_json::Value) -> serde_json::Value {
        pool_rpc(self.app.handle(), &self.window, method, params)
            .unwrap_or_else(|e| panic!("{method}: {} {}", e.code, e.message))
    }

    fn reset(&self, target: &Path, root: &Path) -> Result<(), MethodFailure> {
        pool_reset_notebook(self.app.handle(), &self.shared, &self.window, target, root)
    }
}

fn temp_root(dir: &tempfile::TempDir) -> PathBuf {
    dir.path().canonicalize().unwrap()
}

#[test]
fn the_reset_is_refused_unless_the_process_was_started_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let fresh = dir.path().join("fresh");
    std::fs::create_dir(&fresh).unwrap();
    let failure = pool_reset_target(false, fresh.to_str(), &temp_root(&dir)).unwrap_err();
    assert_eq!(failure.code, control_error::REFUSED);
    assert!(failure.message.contains(POOL_ENV), "{}", failure.message);
    assert!(pool_reset_target(true, fresh.to_str(), &temp_root(&dir)).is_ok());
}

#[test]
fn the_reset_takes_only_an_empty_folder_inside_the_temporary_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = temp_root(&dir);
    let code = |arg: Option<&str>| pool_reset_target(true, arg, &root).unwrap_err().code;

    assert_eq!(code(None), control_error::BAD_PARAMS);
    assert_eq!(code(Some("  ")), control_error::BAD_PARAMS);
    assert_eq!(code(Some("relative/Żółć")), control_error::BAD_PARAMS);
    assert_eq!(
        code(dir.path().join("none").to_str()),
        control_error::BAD_PARAMS,
        "a folder that is not there"
    );

    let file = dir.path().join("plik.md");
    std::fs::write(&file, "x").unwrap();
    assert_eq!(code(file.to_str()), control_error::BAD_PARAMS, "a file");

    let used = dir.path().join("Żółć");
    std::fs::create_dir(&used).unwrap();
    std::fs::write(used.join("Żółć.md"), "- notatka").unwrap();
    assert_eq!(
        code(used.to_str()),
        control_error::REFUSED,
        "a folder with a note"
    );

    let elsewhere = dir.path().canonicalize().unwrap().join("gdzie-indziej");
    std::fs::create_dir(&elsewhere).unwrap();
    let narrow = root.join("tests");
    std::fs::create_dir(&narrow).unwrap();
    let failure = pool_reset_target(true, elsewhere.to_str(), &narrow).unwrap_err();
    assert_eq!(failure.code, control_error::REFUSED);
    assert!(failure.message.contains("temporary"), "{}", failure.message);
}

#[test]
fn a_dot_dot_cannot_leave_the_temporary_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = temp_root(&dir).join("tests");
    std::fs::create_dir(&root).unwrap();
    let sibling = temp_root(&dir).join("sibling");
    std::fs::create_dir(&sibling).unwrap();
    let sneaky = root.join("..").join("sibling");
    let failure = pool_reset_target(true, sneaky.to_str(), &root).unwrap_err();
    assert_eq!(failure.code, control_error::REFUSED);
}

#[test]
fn the_reset_leaves_the_notebook_its_files_its_settings_and_what_the_protocol_kept() {
    let dir = tempfile::tempdir().unwrap();
    let root = temp_root(&dir);
    let first = root.join("pierwszy");
    let second = root.join("drugi");
    let third = root.join("trzeci");
    for folder in [&first, &second, &third] {
        std::fs::create_dir(folder).unwrap();
    }
    let stage = stage();

    // Test A: a notebook with a Polish note, a changed setting, a theme, a kept action.
    stage.reset(&first, &root).unwrap();
    let baseline = stage.rpc("settings.get", serde_json::json!({}));
    std::fs::write(first.join("Żółć.md"), "- Zażółć gęślą jaźń 🙂\n").unwrap();
    stage.rpc(
        "settings.set",
        serde_json::json!({ "patch": { "dark": !baseline["dark"].as_bool().unwrap() } }),
    );
    *stage.shared.live_theme_tokens.lock().unwrap() =
        Some(("a".to_owned(), serde_json::json!({ "accent": "#3a7" })));
    stage
        .shared
        .keep_action(serde_json::json!({ "action": "navigate", "destination": "tasks" }));
    stage.shared.record_change(
        "set",
        "test",
        None,
        serde_json::json!({}),
        serde_json::json!({}),
    );
    stage.shared.ui_state.lock().unwrap().destination = "tasks".to_owned();
    assert_ne!(
        stage.rpc("settings.get", serde_json::json!({}))["dark"],
        baseline["dark"]
    );

    // Test B starts: nothing of A is there.
    stage.reset(&second, &root).unwrap();
    let status = stage.rpc("vault.status", serde_json::json!({}));
    assert_eq!(status["open"], true);
    assert_eq!(
        Path::new(status["path"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        second.canonicalize().unwrap()
    );
    assert_eq!(status["pageCount"], 0, "{status}");
    assert!(
        !first.exists(),
        "the notebook of test A is deleted with its device state"
    );
    let recent = status["recentVaults"].to_string();
    assert!(
        !recent.contains("pierwszy"),
        "the notebook list still names test A: {recent}"
    );
    assert_eq!(stage.rpc("settings.get", serde_json::json!({})), baseline);
    assert!(stage.shared.live_theme_tokens.lock().unwrap().is_none());
    assert!(stage.shared.take_pending_actions().is_empty());
    assert_eq!(stage.shared.ui_state.lock().unwrap().destination, "journal");
    assert!(stage.shared.changes.lock().unwrap().is_empty());

    // And a third: B's files go as well.
    std::fs::write(second.join("B.md"), "- b").unwrap();
    stage.reset(&third, &root).unwrap();
    assert!(!second.exists());
    assert!(third.exists());
}

#[test]
fn a_notebook_outside_the_temporary_folder_is_left_in_its_place() {
    // The notebook that is open when a harness takes over is not its own to delete when it
    // lies where a user's notebooks do: its files stay, it only leaves the list.
    let dir = tempfile::tempdir().unwrap();
    let root = temp_root(&dir).join("tmp");
    let fresh = root.join("swiezy");
    let user = temp_root(&dir).join("Dokumenty");
    std::fs::create_dir_all(&fresh).unwrap();
    std::fs::create_dir(&user).unwrap();
    std::fs::write(user.join("Żółć.md"), "- moja notatka").unwrap();
    let stage = stage();
    stage.rpc("vault.open", serde_json::json!({ "path": user }));

    stage.reset(&fresh, &root).unwrap();

    assert!(user.join("Żółć.md").exists());
    let status = stage.rpc("vault.status", serde_json::json!({}));
    assert!(!status["recentVaults"].to_string().contains("Dokumenty"));
}

#[test]
fn the_welcome_note_of_the_first_notebook_is_in_each_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let root = temp_root(&dir);
    let (first, second, third) = (root.join("a"), root.join("b"), root.join("c"));
    for folder in [&first, &second, &third] {
        std::fs::create_dir(folder).unwrap();
    }
    let stage = stage();
    // The notebook the app made for itself, with the note a first start writes.
    stage.rpc(
        "vault.create",
        serde_json::json!({ "name": "Brulion", "path": first }),
    );
    let (page_id, _) = pool_today(stage.app.handle(), &stage.window).expect("today's journal");
    let welcome = "- Witaj w Brulionie — Zażółć gęślą jaźń #start\n";
    stage.rpc(
        "page.write",
        serde_json::json!({ "pageId": page_id, "content": welcome }),
    );

    stage.reset(&second, &root).unwrap();
    let (page_id, text) = pool_today(stage.app.handle(), &stage.window).unwrap();
    assert_eq!(text, welcome);
    assert!(
        second.join(&page_id).is_file(),
        "a file, from the first moment"
    );

    // What a test wrote into it is not what the next one is given.
    stage.rpc(
        "page.write",
        serde_json::json!({ "pageId": page_id, "content": "- coś innego\n" }),
    );
    stage.reset(&third, &root).unwrap();
    assert_eq!(
        pool_today(stage.app.handle(), &stage.window).unwrap().1,
        welcome
    );
}

#[test]
fn the_command_is_refused_in_a_process_that_was_not_started_for_it() {
    // (The tests' process has no BRULION_E2E_POOL: a client of the remote control cannot
    // switch the app to another folder by naming one.)
    assert!(std::env::var_os(POOL_ENV).is_none());
    let dir = tempfile::tempdir().unwrap();
    let fresh = temp_root(&dir).join("swiezy");
    std::fs::create_dir(&fresh).unwrap();
    let stage = stage();
    let params = serde_json::json!({ "id": POOL_RESET_COMMAND, "arg": fresh });
    let Dispatched::Ready(Err(failure)) = dispatch_control_method(
        stage.app.handle(),
        &stage.shared,
        "command",
        "test",
        &params,
    ) else {
        panic!("the command was not refused");
    };
    assert_eq!(failure.code, control_error::REFUSED);
    assert!(failure.message.contains(POOL_ENV), "{}", failure.message);
    let status = stage.rpc("vault.status", serde_json::json!({}));
    assert_eq!(status["open"], false, "nothing was opened: {status}");
}
