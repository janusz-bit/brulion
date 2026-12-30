//! Sandbox limits, built-in extensions, device state, and gym exercise search tests.

use std::fs;
use std::path::Path;

use serde_json::{Value as JsonValue, json};
use tempfile::tempdir;

use crate::backend::AppBackend;
use crate::paths::normalize_root_str;

use super::super::CONSOLE_EXT_ID;
use super::super::EnabledMap;
use super::super::session::{SharedVmState, VmNotebook, VmSession};
use super::super::worker::{ensure_session, search_exercises};
use super::{approve, find_button_by_action, hello_wasm_note, listed, switches};

#[test]
fn engine_loads_builtin_extensions_including_silownia() {
    let dir = tempdir().expect("temp vault");
    fs::write(
        dir.path().join("Custom Hello.md"),
        "---\ntags: [extension]\ndescription: Custom test view\n---\n\n```luau\nbrulion.view(\"hello\", function()\n  return brulion.ui.column({\n    brulion.ui.heading(\"Hello Custom\"),\n    brulion.ui.text(\"From vault page\"),\n  })\nend)\n```\n",
    )
    .expect("write user extension page");
    approve(dir.path(), "Custom Hello.md");

    let mut session = VmSession::open_with(
        &dir.path().to_string_lossy(),
        "pl",
        switches(&[("page:Custom Hello.md", true)]),
    )
    .expect("open VM session");
    let list = session.list_dto();
    assert!(list.available);
    assert!(list.active_vault_path.is_some());
    assert!(
        !list.extensions.iter().any(|e| e.id == CONSOLE_EXT_ID),
        "internal console extension must stay hidden"
    );

    for builtin_id in ["silownia", "nawyki", "fiszki", "asystent"] {
        let ext = list
            .extensions
            .iter()
            .find(|e| e.id == builtin_id)
            .unwrap_or_else(|| panic!("missing builtin {builtin_id}"));
        assert!(ext.builtin, "{builtin_id} should be builtin");
        assert!(
            ext.errors.is_empty(),
            "{builtin_id} had load errors: {:?}",
            ext.errors
        );
    }

    let gym = list
        .extensions
        .iter()
        .find(|e| e.id == "silownia")
        .expect("silownia present");
    assert!(
        gym.views.iter().any(|v| v.id == "today"),
        "silownia should expose today view"
    );
    assert!(
        gym.views.iter().any(|v| v.id == "catalog"),
        "silownia should expose catalog view"
    );

    let custom = listed(&list, "page:Custom Hello.md");
    assert!(!custom.builtin);
    assert!(custom.enabled);
    assert!(custom.errors.is_empty(), "{:?}", custom.errors);
    // By its id in the list, and by the short id a macro names it by.
    for id in ["page:Custom Hello.md", "custom-hello"] {
        let rendered = session.render_view(id, Some("hello"), None);
        assert!(rendered.error.is_none(), "{id}: {:?}", rendered.error);
        assert_eq!(rendered.title, "Hello Custom");
    }
}

#[test]
fn console_eval_runs_luau_in_sandbox_and_blocks_unsafe_globals() {
    let dir = tempdir().expect("temp vault");
    fs::write(dir.path().join("Note One.md"), "# Note One\nHello world\n").expect("write note");

    let mut session =
        VmSession::open(&dir.path().to_string_lossy(), "en").expect("open VM session");

    let math_res = session.eval_console("print('hi from luau')\nreturn 6 * 7", None);
    assert!(math_res.ok, "{:?}", math_res.error);
    assert_eq!(math_res.output, "42");
    assert_eq!(math_res.value, serde_json::json!(42));
    assert!(
        math_res.logs.iter().any(|l| l.contains("hi from luau")),
        "logs: {:?}",
        math_res.logs
    );

    let pages_res = session.eval_console("return #brulion.pages()", None);
    assert!(pages_res.ok, "{:?}", pages_res.error);
    assert_eq!(pages_res.value, serde_json::json!(1));

    let sandbox_res = session.eval_console(
        "return { io = io == nil, loadstring = loadstring == nil, dofile = dofile == nil, load = load == nil, req = require == nil, os_exec = (os and os.execute) == nil, os_getenv = (os and os.getenv) == nil, os_remove = (os and os.remove) == nil, string_dump = (string and string.dump) == nil }",
        None,
    );
    assert!(sandbox_res.ok, "{:?}", sandbox_res.error);
    for key in [
        "io",
        "loadstring",
        "dofile",
        "load",
        "req",
        "os_exec",
        "os_getenv",
        "os_remove",
        "string_dump",
    ] {
        assert_eq!(
            sandbox_res.value.get(key),
            Some(&JsonValue::Bool(true)),
            "sandbox global check failed for {key}: {:?}",
            sandbox_res.value
        );
    }

    let readonly_res = session.eval_console("string.rep = nil", None);
    assert!(
        !readonly_res.ok,
        "expected read-only sandbox violation when mutating string library"
    );
}

#[test]
fn gym_log_render_view_and_exercise_search_work_on_temp_vault() {
    let dir = tempdir().expect("temp vault");
    let mut session =
        VmSession::open(&dir.path().to_string_lossy(), "pl").expect("open VM session");

    let today_res = session.eval_console("brulion.today()", None);
    assert!(today_res.ok, "{:?}", today_res.error);
    let today = today_res.output.trim().to_owned();
    assert_eq!(today.len(), 10, "expected YYYY-MM-DD, got {today}");

    fs::create_dir_all(dir.path().join("journals")).expect("create journals dir");
    let journal_rel = format!("journals/{today}.md");
    fs::write(
        dir.path().join(&journal_rel),
        "- Trening A #trening\n  - [ ] [[Przysiad]] 100 kg 3×5\n",
    )
    .expect("write today workout");
    session.sync_from_disk();

    let rendered = session.render_view("silownia", Some("today"), None);
    assert!(rendered.error.is_none(), "{:?}", rendered.error);
    assert_eq!(rendered.view_id, "today");
    let add_set_payload = find_button_by_action(&rendered.root, "addSet")
        .expect("today workout view should include addSet button")
        .clone();

    let action_res = session.dispatch_action(
        "silownia",
        Some("today"),
        "addSet",
        Some(&add_set_payload),
        None,
    );
    assert!(action_res.ok, "{:?}", action_res.error);
    assert!(
        action_res.mutated_paths.iter().any(|p| p == &journal_rel),
        "expected {journal_rel} in mutated_paths: {:?}",
        action_res.mutated_paths
    );
    let updated = fs::read_to_string(dir.path().join(&journal_rel)).expect("read updated note");
    assert!(
        updated.contains("4×5"),
        "expected updated workout to have 4 sets: {updated}"
    );

    let pl_search = search_exercises(Some("przysiad"), Some("quadriceps"), Some("pl"), Some(10));
    assert!(pl_search.total >= 1);
    assert!(!pl_search.muscles.is_empty());
    let squat_pl = pl_search
        .items
        .iter()
        .find(|item| item.id == "back-squat")
        .expect("back-squat found in Polish search");
    assert!(!squat_pl.instructions.is_empty());

    let en_search = search_exercises(Some("bench press"), Some("chest"), Some("en"), Some(10));
    assert!(en_search.total >= 1);
    let bench_en = en_search.items.first().expect("bench press result present");
    assert!(!bench_en.instructions.is_empty());
}

/// The notebook's device state as `AppShell` keeps it in the app's data folder
/// (`<app data>/vaults/<id>/store.json`), read straight from the disk.
fn stored_device_state(notebook: &VmNotebook) -> JsonValue {
    let file = Path::new(&notebook.device_state).join("store.json");
    let bytes = fs::read(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
    serde_json::from_slice(&bytes).expect("store.json is JSON")
}

/// The gym's own reading of its settings: the weight unit its `weights` command shows in.
fn gym_weights(session: &mut VmSession) -> JsonValue {
    let res = session.run_command("silownia", "weights", None);
    assert!(res.ok, "{:?}", res.error);
    res.value
}

fn set_gym_setting(backend: &mut AppBackend, key: &str, value: JsonValue) {
    backend
        .dispatch(
            "extensions.setSetting",
            json!({ "extensionId": "silownia", "key": key, "value": value }),
        )
        .unwrap_or_else(|e| panic!("extensions.setSetting {key}: {e:?}"));
}

fn gym_setting_in_shell(backend: &mut AppBackend, key: &str) -> JsonValue {
    let res = backend
        .dispatch(
            "extensions.getSettings",
            json!({ "extensionId": "silownia" }),
        )
        .expect("extensions.getSettings");
    res["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["key"] == key))
        .map(|row| row["value"].clone())
        .unwrap_or_else(|| panic!("no row {key}: {res}"))
}

/// The desktop VM runs the extensions on the device state `AppShell` keeps for the notebook:
/// what the settings dialog saves is what a plugin reads — also when the VM was already open —
/// and what a plugin saves with `brulion.setSetting` is on disk at once, next to the keys
/// the shell keeps there.
#[test]
fn vm_reads_and_saves_extension_settings_in_the_shells_device_state() {
    let base = tempdir().expect("temp dir");
    let vault = base.path().join("zażółć notatnik");
    fs::create_dir_all(vault.join("journals")).expect("notebook");
    fs::write(
        vault.join("journals").join("2026-12-01.md"),
        "- 80 kg #waga ąćęłńóśźż\n",
    )
    .expect("weigh-in");
    let app_data = base.path().join("dane aplikacji ąę");
    let app_data_str = app_data.to_string_lossy().replace('\\', "/");
    let mut backend = AppBackend::with_persisted_and_legacy(
        None,
        crate::paths::PersistedVaultState::default(),
        Some(vault.clone()),
        Some(base.path().join("docs")),
        None,
        Some(brulion_app_shell::DeviceStateConfig::in_app_data(
            app_data_str.clone(),
        )),
    );
    let notebook = VmNotebook::of_backend(&backend).expect("the notebook is open");
    assert_eq!(
        Some(notebook.device_state.as_str()),
        backend.device_state_dir()
    );
    assert!(
        notebook
            .device_state
            .starts_with(&format!("{app_data_str}/vaults/")),
        "{notebook:?}"
    );

    // Saved in the settings dialog before the VM opens the notebook.
    set_gym_setting(&mut backend, "unit", json!("lb"));
    set_gym_setting(&mut backend, "rest", json!(90));
    let shared = SharedVmState::default();
    let mut slot: Option<VmSession> = None;
    let request = |slot: &mut Option<VmSession>| -> JsonValue {
        let session = ensure_session(slot, &notebook, Some("pl"), None, &shared).expect("session");
        gym_weights(session)
    };
    let weights = request(&mut slot);
    assert_eq!(weights["unit"], "lb", "{weights}");
    let latest = weights["latest"].as_f64().expect("latest weigh-in");
    assert!((latest - 176.37).abs() < 0.01, "80 kg in lb: {weights}");

    // Changed in the dialog while the VM holds the notebook open: the next request reads it.
    set_gym_setting(&mut backend, "unit", json!("kg"));
    assert_eq!(request(&mut slot)["unit"], "kg");
    set_gym_setting(&mut backend, "unit", json!("lb"));
    assert_eq!(request(&mut slot)["unit"], "lb");

    // A plugin's own `brulion.setSetting` is on disk at once, the shell's keys kept.
    let session = slot.as_mut().expect("open session");
    let saved = session.eval_console(r#"brulion.setSetting("ulubione", "zażółć")"#, None);
    assert!(saved.ok, "{:?}", saved.error);
    let stored = stored_device_state(&notebook);
    assert_eq!(
        stored[format!("extensions/settings/{CONSOLE_EXT_ID}")],
        json!({ "ulubione": "zażółć" }),
        "{stored}"
    );
    assert_eq!(
        stored["extensions/settings/silownia"],
        json!({ "unit": "lb", "rest": 90 }),
        "{stored}"
    );
    assert_eq!(gym_setting_in_shell(&mut backend, "rest"), json!(90));
    // The shell saving after it keeps the plugin's key too.
    set_gym_setting(&mut backend, "rest", json!(105));
    let stored = stored_device_state(&notebook);
    assert_eq!(
        stored[format!("extensions/settings/{CONSOLE_EXT_ID}")],
        json!({ "ulubione": "zażółć" }),
        "{stored}"
    );

    // The next VM (the app started again) reads what the plugin saved.
    drop(slot.take());
    let session = ensure_session(&mut slot, &notebook, Some("pl"), None, &shared).expect("session");
    let read = session.eval_console(r#"return brulion.setting("ulubione")"#, None);
    assert!(read.ok, "{:?}", read.error);
    assert_eq!(read.value, json!("zażółć"));
    assert_eq!(gym_weights(session)["unit"], "lb");
}

/// A notebook without its device state folder is not opened on a store of the VM's own.
#[test]
fn vm_refuses_a_notebook_without_its_device_state() {
    let dir = tempdir().expect("temp vault");
    let root = normalize_root_str(&dir.path().to_string_lossy());
    for device_state in ["", "  ", "relative/state"] {
        let notebook = VmNotebook {
            root: root.clone(),
            device_state: device_state.to_owned(),
        };
        let opened = VmSession::open_notebook_with(&notebook, "pl", EnabledMap::new());
        let error = opened.err().expect("refused");
        assert!(error.contains("no device state folder"), "{error}");
    }
}

#[test]
fn exercises_search_carries_free_exercise_db_pictures() {
    let found = search_exercises(Some("przysiad ze sztangą"), None, Some("pl"), Some(5));
    let squat = found
        .items
        .iter()
        .find(|item| item.id == "back-squat")
        .expect("back-squat found");
    assert_eq!(squat.pictures.len(), 2, "{:?}", squat.pictures);
    assert!(
        squat.pictures[0]
            .starts_with("https://raw.githubusercontent.com/yuhonas/free-exercise-db/")
    );
    assert!(squat.pictures[0].ends_with("/Barbell_Squat/0.jpg"));
    assert!(squat.pictures[1].ends_with("/Barbell_Squat/1.jpg"));
    // On the wire, camelCase; an exercise without frames leaves the key out.
    let wire = serde_json::to_value(squat).expect("serialize item");
    assert_eq!(wire["pictures"][1], json!(squat.pictures[1]));
    let swing = search_exercises(Some("kettlebell-swing"), None, Some("en"), Some(5));
    let swing = swing
        .items
        .iter()
        .find(|item| item.id == "kettlebell-swing")
        .expect("kettlebell-swing found");
    assert!(swing.pictures.is_empty());
    assert!(
        serde_json::to_value(swing)
            .unwrap()
            .get("pictures")
            .is_none()
    );
}

#[test]
fn special_folder_wasm_plugin_note_loads_renders_and_runs_in_tauri_vm() {
    let dir = tempdir().expect("temp vault");
    fs::write(dir.path().join("Alpha.md"), "# Alpha\nHello\n").expect("write note");

    let note_md = hello_wasm_note();

    fs::create_dir_all(dir.path().join("Plugins")).expect("create Plugins dir");
    fs::write(dir.path().join("Plugins/Hello.md"), note_md).expect("write wasm note");
    approve(dir.path(), "Plugins/Hello.md");

    let mut session = VmSession::open_with(
        &dir.path().to_string_lossy(),
        "en",
        switches(&[("wasm:Plugins/Hello.md", true)]),
    )
    .expect("open VM session");
    let list = session.list_dto();
    assert!(list.vm_version.contains("wasmi"));

    let hello_ext = listed(&list, "wasm:Plugins/Hello.md");
    assert!(!hello_ext.builtin);
    assert!(hello_ext.enabled);
    assert!(hello_ext.errors.is_empty(), "{:?}", hello_ext.errors);
    assert!(hello_ext.commands.iter().any(|c| c.id == "hello"));
    assert!(hello_ext.views.iter().any(|v| v.id == "summary"));

    let cmd = session.run_command("wasm:Plugins/Hello.md", "hello", None);
    assert!(cmd.ok, "{:?}", cmd.error);
    assert!(
        cmd.output.contains("Hello from WASM!"),
        "unexpected output: {}",
        cmd.output
    );

    let view = session.render_view("wasm:Plugins/Hello.md", Some("summary"), None);
    assert!(view.error.is_none(), "{:?}", view.error);
    let inc_payload = find_button_by_action(&view.root, "increment")
        .expect("summary view should have increment button")
        .clone();
    let act = session.dispatch_action(
        "wasm:Plugins/Hello.md",
        Some("summary"),
        "increment",
        Some(&inc_payload),
        None,
    );
    assert!(act.ok, "{:?}", act.error);
}

/// `{{ext:nawyki/seria …}}` in a note: the habits are a WebAssembly plugin, whose budget is
/// counted in instructions, not in milliseconds.
#[test]
fn a_macro_of_a_builtin_plugin_shows_its_text() {
    let dir = tempdir().expect("temp vault");
    fs::write(
        dir.path().join("Nawyki.md"),
        "- Czytanie książek\n  habit:: codziennie\n",
    )
    .expect("write habits");
    fs::create_dir_all(dir.path().join("journals")).expect("create journals dir");
    // The day not done yet breaks no streak: three days also when midnight passes meanwhile.
    let today = jiff::tz::TimeZone::system()
        .to_datetime(jiff::Timestamp::now())
        .date();
    for day in today.series(-jiff::Span::new().days(1)).take(3) {
        let check = "- [x] Czytanie książek #nawyk\n";
        fs::write(dir.path().join(format!("journals/{day}.md")), check).expect("write journal");
    }

    let mut session =
        VmSession::open(&dir.path().to_string_lossy(), "pl").expect("open VM session");
    assert!(session.wasm_engine.is_loaded("nawyki"));
    let shown = session.eval_macro("nawyki", "seria", "Czytanie książek", Some("Dom.md"));
    assert!(shown.ok, "{:?}", shown.error);
    assert!(shown.text.starts_with("Seria: 3 dni"), "{}", shown.text);
}
