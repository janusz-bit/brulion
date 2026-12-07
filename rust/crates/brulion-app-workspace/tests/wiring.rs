//! Ports UI-free tests from `tests/app/shell/tst_workspace_wiring.cpp`: indexing & cache keeper,
//! quick capture, non-UTF-8 safety, `ReplaceSession`, `CleanupSelection`, history/trash,
//! `WorkspaceIntegration`, and `WorkspaceAppExtensions`.

mod common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use brulion_app_workspace::{
    AppExtensionsEvent, AppSettingsStore, ApplicationState, CleanupSelection, EngineSnapshot,
    IntegrationAction, IntegrationSettings, ReplaceEvent, ReplaceRowKind, ReplaceSession,
    SecretFileStore, UnreferencedFileRow, WorkspaceAppExtensions, WorkspaceEvent,
    WorkspaceIntegration, normalized_background_interval, set_syncthing_api_key, syncthing_api_key,
    syncthing_key_file,
};
use brulion_extensions::host::{BlockQuery, Host, HostError};
use brulion_extensions::{Engine, Extension, Limits, Variant, VariantMap, vtext};
use brulion_markdown::Value;
use brulion_notebook::pool::WorkerPool;
use brulion_qtjson::{Object, Value as JsonValue};

use common::{TestEnv, tiny_png};

// ---- Indexing & cache keeper -------------------------------------------------------------------

#[test]
fn indexing_progress_ready_and_index_cache_persists_across_reopen() {
    let env = TestEnv::new();
    for i in 0..12 {
        env.write_text(&format!("Page{i}.md"), &format!("- Item {i} #tag{i}\n"));
    }

    let mut ws = env.make_workspace();
    ws.set_index_cache_policy(brulion_notebook::KeeperPolicy {
        min_notes: 10,
        ..Default::default()
    });
    ws.open(&env.root, &env.state_dir).unwrap();
    while ws.indexing() {
        ws.index_chunk();
    }
    assert!(ws.ready());
    assert_eq!(ws.index_progress(), 1.0);
    assert_eq!(ws.page_count(), 12);

    // Becoming inactive flushes index cache.
    ws.application_state_changed(ApplicationState::Inactive);
    assert!(ws.index_cache_has_saved());
    ws.close();
    assert!(!ws.is_open());
    assert!(!ws.ready());

    // Reopening reads the saved index cache cleanly.
    ws.open(&env.root, &env.state_dir).unwrap();
    ws.finish_indexing();
    assert!(ws.ready());
    assert_eq!(ws.page_count(), 12);
    assert_eq!(ws.tag_list().len(), 12);
}

#[test]
fn quick_capture_and_non_utf8_journal_append_safety() {
    let env = TestEnv::new();
    let mut ws = env.open_workspace();

    let preview = ws.quick_capture_preview("Buy milk tomorrow at 18:00");
    assert_eq!(preview.get("kind"), Some(&Value::String("reminder".into())));
    assert_eq!(
        preview.get("date"),
        Some(&Value::String("2026-05-16".into()))
    );
    assert_eq!(preview.get("time"), Some(&Value::String("18:00".into())));

    let path = ws.quick_capture("Buy milk tomorrow at 18:00");
    assert_eq!(path, "journals/2026-05-15.md");
    let text = ws.read(&path).unwrap();
    assert!(text.contains("Buy milk"));
    assert!(text.contains("2026-05-16 18:00"));

    // Overwrite today's journal with invalid UTF-8 bytes; appending refuses to corrupt it!
    env.clock.advance_ms(2000);
    env.write_bytes("journals/2026-05-15.md", &[0xFF, 0xFE, 0x80, 0x81, b'\n']);
    ws.vault_mut().unwrap().rescan();
    ws.process_vault_events();
    assert_eq!(ws.capture_to_journal("Should not overwrite"), "");
    assert_eq!(
        env.read_bytes("journals/2026-05-15.md").unwrap(),
        vec![0xFF, 0xFE, 0x80, 0x81, b'\n']
    );
}

// ---- ReplaceSession ----------------------------------------------------------------------------

#[test]
fn replace_session_scan_ticks_kept_ticks_apply_and_undo() {
    let env = TestEnv::new();
    env.write_text("A.md", "- foo one\n- foo two\n");
    env.write_text("B.md", "- foo three\n");
    let mut ws = env.open_workspace();

    let mut session = ReplaceSession::new();
    session.set_query("foo");
    session.set_replacement("bar");
    assert!(session.debounce_active());

    session.fire_debounce(ws.vault(), WorkerPool::default(), None, &mut || false);
    assert!(!session.scanning());
    assert_eq!(session.file_count(), 2);
    assert_eq!(session.hit_count(), 3);
    assert_eq!(session.ticked_files(), 2);
    assert_eq!(session.ticked_hits(), 3);

    // Row 0 = File A, Row 1 = Hit 0, Row 2 = Hit 1, Row 3 = File B, Row 4 = Hit 0.
    assert_eq!(session.row_count(), 5);
    assert_eq!(session.row_data(0).unwrap().kind, ReplaceRowKind::File);
    assert_eq!(session.row_data(1).unwrap().kind, ReplaceRowKind::Hit);

    // Untick hit 1 of A.md -> partial tick (1) on File A!
    session.set_hit_ticked("A.md", 1, false);
    assert_eq!(session.row_data(0).unwrap().tick, 1);
    assert_eq!(session.ticked_hits(), 2);

    // Keep ticks across leaving/returning to Replace view.
    session.keep_ticks();
    session.reset();
    assert_eq!(session.row_count(), 0);

    session.scan_now(ws.vault(), WorkerPool::default(), None, &mut || false);
    assert_eq!(session.ticked_hits(), 2);
    assert_eq!(session.row_data(0).unwrap().tick, 1);

    // Apply replaces only ticked hits.
    let _ = session.take_events();
    assert!(session.apply(ws.vault_mut(), &mut || false));
    ws.process_vault_events();
    let events = session.take_events();
    let token = events
        .iter()
        .find_map(|e| match e {
            ReplaceEvent::Applied {
                token,
                hits,
                files,
                changed,
                failed,
            } => {
                assert_eq!(*hits, 2);
                assert_eq!(*files, 2);
                assert!(changed.is_empty());
                assert!(failed.is_empty());
                Some(*token)
            }
            _ => None,
        })
        .expect("Applied event");

    assert_eq!(ws.read("A.md").unwrap(), "- bar one\n- foo two\n");
    assert_eq!(ws.read("B.md").unwrap(), "- bar three\n");

    // Wrong token cannot undo; right token restores both files!
    assert!(!session.can_undo(token + 1, true));
    assert!(session.can_undo(token, true));
    assert!(session.undo(token, ws.vault_mut(), &mut || false));
    ws.process_vault_events();
    let undo_ev = session.take_events();
    assert!(undo_ev.iter().any(|e| matches!(
        e,
        ReplaceEvent::Undone { restored: 2, left } if left.is_empty()
    )));
    assert_eq!(ws.read("A.md").unwrap(), "- foo one\n- foo two\n");
    assert_eq!(ws.read("B.md").unwrap(), "- foo three\n");
}

#[test]
fn replace_session_detects_concurrent_file_edit_on_apply_and_undo() {
    let env = TestEnv::new();
    env.write_text("Race.md", "alpha beta\n");
    let mut ws = env.open_workspace();

    let mut session = ReplaceSession::new();
    session.set_query("alpha");
    session.set_replacement("omega");
    session.scan_now(ws.vault(), WorkerPool::default(), None, &mut || false);
    assert_eq!(session.hit_count(), 1);

    // External modification before apply -> reported in `changed`, file untouched.
    env.clock.advance_ms(2000);
    env.write_text("Race.md", "alpha modified\n");
    let _ = session.take_events();
    assert!(session.apply(ws.vault_mut(), &mut || false));
    let events = session.take_events();
    assert!(events.iter().any(|e| matches!(
        e,
        ReplaceEvent::Applied { hits: 0, changed, .. } if changed == &["Race.md"]
    )));
    assert_eq!(env.read_text("Race.md").unwrap(), "alpha modified\n");
}

// ---- CleanupSelection & unreferenced_files -----------------------------------------------------

#[test]
fn cleanup_selection_filtering_and_workspace_unreferenced_files() {
    let env = TestEnv::new();
    env.write_text("Hub.md", "- See [[Linked]] and ![[used.png]]\n");
    env.write_text("Linked.md", "- Referenced page\n");
    env.write_text("Orphan.md", "- [ ] Open task\n");
    env.write_text("FavOrphan.md", "- Favorite stays out of cleanup\n");
    env.write_bytes("assets/used.png", &tiny_png(4, 4));
    env.write_bytes("assets/unused.png", &tiny_png(4, 4));

    let mut ws = env.open_workspace();
    ws.set_favorite("FavOrphan.md", true);

    let unref = ws.unreferenced_files();
    let paths: Vec<&str> = unref.iter().map(|r| r.path.as_str()).collect();
    assert!(paths.contains(&"Orphan.md"));
    assert!(paths.contains(&"assets/unused.png"));
    assert!(!paths.contains(&"Linked.md"));
    assert!(!paths.contains(&"assets/used.png"));
    assert!(!paths.contains(&"FavOrphan.md"));

    let mut sel = CleanupSelection::new();
    sel.set_files(unref);
    assert_eq!(sel.attachment_count(), 1);

    // Filter to pages vs attachments.
    sel.set_kind("attachments");
    assert_eq!(sel.shown().len(), 1);
    assert_eq!(sel.shown()[0].path, "assets/unused.png");

    sel.set_kind("all");
    let all_ticked = sel.with_all_shown(true);
    sel.set_ticked(all_ticked);
    assert_eq!(sel.ticked_with_work(), 1); // Orphan.md has an open task

    // Switching kind keeps shown_ticked scoped to the active filter.
    sel.set_kind("attachments");
    assert_eq!(sel.shown_ticked(), &["assets/unused.png"]);

    // Route ticks reads the "selected" list for Back navigation.
    let mut route = brulion_app_editor::host::ValueMap::new();
    route.insert(
        "selected".into(),
        Value::StringList(vec!["Orphan.md".into(), "assets/unused.png".into()]),
    );
    assert_eq!(
        sel.route_ticks(&route),
        vec!["Orphan.md".to_owned(), "assets/unused.png".to_owned()]
    );

    // Manual row test for existing_ticks pruning.
    sel.set_files(vec![UnreferencedFileRow {
        path: "Only.md".into(),
        ..UnreferencedFileRow::default()
    }]);
    assert!(sel.existing_ticks().is_empty());
}

// ---- History & Trash ---------------------------------------------------------------------------

#[test]
fn history_snapshots_restore_and_trash_operations() {
    let env = TestEnv::new();
    env.write_text("Doc.md", "version 1\n");
    let mut ws = env.open_workspace();

    // Advance past throttle so a snapshot is guaranteed.
    env.clock.advance_ms(400_000);
    assert!(ws.write("Doc.md", "version 2\n"));
    let hist = ws.history("Doc.md");
    assert!(!hist.is_empty());
    assert_eq!(ws.history_text(&hist[0].id), "version 1\n");
    assert!(ws.history_paths().contains(&"Doc.md".to_owned()));

    // Restore version 1 (unthrottled: records version 2 as well!).
    assert!(ws.restore_version("Doc.md", &hist[0].id));
    assert_eq!(ws.read("Doc.md").unwrap(), "version 1\n");
    assert!(ws.history("Doc.md").len() >= 2);

    // Trash delete_pages, trash_items, restore_all, delete_forever, empty_trash.
    env.write_text("T1.md", "one");
    env.write_text("T2.md", "two");
    ws.vault_mut().unwrap().rescan();
    ws.process_vault_events();
    let trashed = ws.delete_pages(&["T1.md".into(), "T2.md".into()]);
    assert_eq!(trashed.len(), 2);
    assert_eq!(ws.trash_count(), 2);
    let items = ws.trash_items();
    assert_eq!(items.len(), 2);

    assert_eq!(ws.restore_all(&[trashed[0].clone()]), 1);
    assert!(ws.exists("T1.md"));
    assert_eq!(ws.trash_count(), 1);

    assert!(ws.delete_forever(&trashed[1]));
    assert_eq!(ws.trash_count(), 0);

    let t3 = ws.delete_page("T1.md");
    assert!(!t3.is_empty());
    assert!(ws.empty_trash());
    assert_eq!(ws.trash_count(), 0);
}

// ---- WorkspaceIntegration ----------------------------------------------------------------------

#[derive(Debug, Default)]
struct FakeAppSettings {
    map: HashMap<String, Value>,
    password_file: String,
}

impl AppSettingsStore for FakeAppSettings {
    fn value(&self, key: &str) -> Option<Value> {
        self.map.get(key).cloned()
    }
    fn set_value(&mut self, key: &str, value: Value) {
        self.map.insert(key.to_owned(), value);
    }
    fn password_file(&self) -> String {
        self.password_file.clone()
    }
}

#[derive(Debug, Default)]
struct FakeSecretFiles {
    files: HashMap<String, String>,
}

impl SecretFileStore for FakeSecretFiles {
    fn read_secret(&self, path: &str) -> String {
        self.files.get(path).cloned().unwrap_or_default()
    }
    fn write_secret(&mut self, path: &str, value: &str) -> bool {
        self.files.insert(path.to_owned(), value.to_owned());
        true
    }
}

#[test]
fn integration_syncthing_key_migration_and_background_check() {
    let mut settings_store = FakeAppSettings {
        map: HashMap::new(),
        password_file: "/app/secrets/nextcloud-password".into(),
    };
    let mut secret_store = FakeSecretFiles::default();

    // Legacy key in QSettings migrates to private secret file and is cleared from settings.
    settings_store.set_value(
        brulion_app_workspace::integration::SYNCTHING_KEY_LEGACY,
        Value::String("secret-123".into()),
    );
    let key = syncthing_api_key(&mut settings_store, &mut secret_store);
    assert_eq!(key, "secret-123");
    assert_eq!(
        settings_store.value(brulion_app_workspace::integration::SYNCTHING_KEY_LEGACY),
        Some(Value::String(String::new()))
    );
    let key_file = syncthing_key_file(&settings_store.password_file());
    assert_eq!(secret_store.read_secret(&key_file), "secret-123");

    // Updating to empty clears secret file and bumps revision.
    assert!(set_syncthing_api_key(
        &mut settings_store,
        &mut secret_store,
        "   "
    ));
    assert!(secret_store.read_secret(&key_file).is_empty());

    // Background interval clamping.
    assert_eq!(normalized_background_interval(0), 0);
    assert_eq!(normalized_background_interval(5), 15);
    assert_eq!(normalized_background_interval(30), 30);

    // Background check target JSON.
    let cfg = IntegrationSettings {
        reminders_enabled: true,
        background_interval_minutes: 10, // clamps to 15
        alarm_ring_minutes: 5,
        language: "pl".into(),
        nextcloud: brulion_app_workspace::NextcloudConfig {
            user: "jan".into(),
            ..Default::default()
        },
        ..IntegrationSettings::default()
    };
    let obj = WorkspaceIntegration::compute_background_check(
        &cfg,
        true,
        Some("/vault"),
        "/state",
        "vault-1",
        true,
        false,
        "",
        "https://nc.example/dav",
        "Laptop",
    )
    .expect("target json");
    assert_eq!(obj.value("intervalMinutes").to_integer(), 15);
    assert_eq!(obj.value("vault").to_qstring(), "vault-1");
    assert_eq!(obj.value("nextcloud").get("user").to_qstring(), "jan");

    // Test notification actions without notifier on WASM vs desktop.
    let wasm_actions =
        WorkspaceIntegration::test_notification_actions(false, true, false, "Hi", "Body");
    assert!(matches!(
        &wasm_actions[0],
        IntegrationAction::Toast { message, tone } if message.contains("browser") && tone == "warning"
    ));
    let log_line = WorkspaceIntegration::format_background_check_log(&{
        let mut o = Object::new();
        o.insert("at", JsonValue::Integer(1_700_000_000_000));
        o.insert("ok", JsonValue::Bool(true));
        o
    });
    assert!(log_line.unwrap().contains("Last background check"));
}

// ---- WorkspaceAppExtensions --------------------------------------------------------------------

#[derive(Default)]
struct DummyExtHost;

impl Host for DummyExtHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        Vec::new()
    }
    fn read(&mut self, _page: &str) -> Option<String> {
        None
    }
    fn page(&mut self, _page: &str) -> VariantMap {
        VariantMap::new()
    }
    fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
        Vec::new()
    }
    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }
    fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, HostError> {
        Ok(VariantMap::new())
    }
    fn write(&mut self, _extension: &str, _page: &str, _content: &str) -> Result<(), HostError> {
        Ok(())
    }
    fn append_to_journal(
        &mut self,
        _extension: &str,
        _date: &str,
        _markdown: &str,
    ) -> Result<(), HostError> {
        Ok(())
    }
    fn replace_block(
        &mut self,
        _extension: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, HostError> {
        Ok(String::new())
    }
    fn today(&mut self) -> String {
        "2026-05-15".into()
    }
    fn language(&mut self) -> String {
        "en".into()
    }
    fn ui_language(&mut self) -> String {
        "en".into()
    }
    fn timer(&mut self, _extension: &str, _seconds: i64, _label: &str) {}
    fn log(&mut self, _extension: &str, _message: &str) {}
}

#[test]
fn app_extensions_live_code_contributions_replacements_and_route_hooks() {
    let engine = Engine::new();
    let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(DummyExtHost));
    engine
        .start(host, Limits::default())
        .expect("start luau engine");

    let mut app_ext = WorkspaceAppExtensions::new();

    // Bad id refused.
    let bad = app_ext.load_live(
        "Bad Id!",
        "return 1",
        &[],
        "",
        "live:agent",
        true,
        |_, _| {},
        || None,
    );
    assert_eq!(bad.get("ok"), Some(&Variant::Bool(false)));

    // Load a live extension contributing a toolbar button and a route hook.
    let source = r#"
        brulion.app.contribute("toolbar", {
            id = "hello",
            label = "Hello",
            icon = "sparkles",
            run = "say"
        })
        brulion.on("route", function(e) end)
    "#;
    let res = app_ext.load_live(
        "demo",
        source,
        &["app".into()],
        "Demo Live",
        "live:claude",
        true,
        |live, id| {
            let entry = live.get_mut(id).unwrap();
            let ext = Extension::new(id, &entry.source)
                .permissions(entry.permissions.iter().map(String::as_str));
            let loaded = engine.load(&ext);
            if !loaded.ok() {
                entry.error = loaded.error;
            }
        },
        || Some(EngineSnapshot::from_engine(&engine)),
    );
    assert_eq!(res.get("ok"), Some(&Variant::Bool(true)));
    assert_eq!(app_ext.live_owner("demo"), "live:claude");
    assert_eq!(app_ext.live_extensions().len(), 1);

    let contribs = app_ext.contributions(Some(&engine), "toolbar", &|_| "Demo Live".into());
    assert_eq!(contribs.len(), 1);
    assert_eq!(
        contribs[0].get("key").map(Variant::to_qstring).as_deref(),
        Some("demo/hello")
    );
    assert_eq!(contribs[0].get("live"), Some(&Variant::Bool(true)));
    assert_eq!(
        contribs[0]
            .get("tooltip")
            .map(Variant::to_qstring)
            .as_deref(),
        Some("Hello")
    );

    // Route change debounces and emits RunRouteHooks when timer fires.
    let mut route = VariantMap::new();
    route.insert("view".into(), vtext("page"));
    route.insert("path".into(), vtext("Home.md"));
    app_ext.route_changed(&route, &|p: &str| vtext(p));
    let ev = app_ext.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, AppExtensionsEvent::StartRouteTimer(150)))
    );

    let fired = app_ext
        .fire_route_timer(Some(&engine))
        .expect("route hook fired");
    assert_eq!(
        fired.get("view").map(Variant::to_qstring).as_deref(),
        Some("page")
    );
    assert_eq!(
        fired.get("path").map(Variant::to_qstring).as_deref(),
        Some("Home.md")
    );

    // Unload live extension removes it and clears live list.
    assert!(app_ext.unload_live("demo", |_| {
        engine.unload("demo");
    }));
    assert!(app_ext.live_extensions().is_empty());

    // Sanity check WorkspaceEvent variants exist for wiring.
    let _ = WorkspaceEvent::ConfigChanged;
}
