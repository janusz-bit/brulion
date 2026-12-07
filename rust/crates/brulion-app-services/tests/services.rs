//! Unit and property tests for `HookServer`, `ThemePages`, `AppController`, `navigation`, and `tabs`.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_services::appcontroller::{
    AppController, AppEvent, AppHost, AppStatus, LaunchOptions, Platform, SyncStatus,
    parse_launch_options, parse_route_option, untouched_period_text,
};
use brulion_app_services::appshare::StdShareFs;
use brulion_app_services::hookserver::{
    DEFAULT_HOOK_PORT, HOOK_TOKEN_VARIABLE, HookConfig, HookLaunch, HookServer, HookServerEvent,
    hook_arguments,
};
use brulion_app_services::navigation::{
    ROUTE_VIEWS, RouteHistory, home_route, normalize_route, same_route, view_route,
};
use brulion_app_services::serverprocess::{FakeProcessHost, ProcessHost};
use brulion_app_services::tabs::TabSet;
use brulion_app_services::themepages::{
    AppearanceSnapshot, ThemePages, ThemePagesHost, build_exported_theme_page, format_theme_issue,
};
use brulion_extensions::appapi::ThemeLayer;
use brulion_extensions::host::Variant;
use brulion_extensions::themepage::{ThemeIssue, ThemeIssueKind};
use brulion_host::Clock;
use brulion_host::testing::FixedClock;
use brulion_markdown::{ParsedNote, VaultConfig as MdConfig, parse_note};
use brulion_notebook::pages::CreatedPage;
use brulion_qtjson::Object;
use brulion_tailscale::{HostAddress, Status as TailscaleStatus};
use brulion_vault::{MemFs, SystemClock, Vault, VaultClock, VaultFs};
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use proptest::prelude::*;

fn make_clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        date(2026, 11, 22).at(9, 15, 0, 0),
        1_795_338_900_000,
    ))
}

// ================================================================================================
// HookServer tests
// ================================================================================================

#[test]
fn hook_server_local_tailnet_and_stale_lookup_handling() {
    let host = Rc::new(RefCell::new(FakeProcessHost::new()));
    let clock = make_clock();
    let mut hs = HookServer::new(
        Rc::clone(&host) as Rc<RefCell<dyn ProcessHost>>,
        Arc::clone(&clock) as Arc<dyn Clock>,
    );
    hs.set_command(vec!["/usr/bin/brulion-cli".to_owned()]);
    assert!(!hs.available()); // no grant yet

    let revoked = Rc::new(RefCell::new(Vec::<String>::new()));
    let revoked_cb = Rc::clone(&revoked);
    hs.set_grants(
        Box::new(|| "secret-hook-token-1".to_owned()),
        Box::new(move |tok| revoked_cb.borrow_mut().push(tok.to_owned())),
    );
    assert!(hs.available());
    assert_eq!(hs.state(), "off");

    // Enable on localhost with invalid port -> normalized to DEFAULT_HOOK_PORT; trailing slashes stripped.
    hs.set_config(HookConfig {
        enabled: true,
        address: String::new(),
        port: 80,
        public_url: "https://hooks.example.com///".to_owned(),
    });
    assert_eq!(hs.config().port, DEFAULT_HOOK_PORT);
    assert_eq!(hs.config().public_url, "https://hooks.example.com");
    assert_eq!(hs.state(), "starting");

    let serial = hs
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            HookServerEvent::LookupTailscale { serial } => Some(serial),
            _ => None,
        })
        .expect("lookup event");

    // Stale serial is ignored.
    hs.on_tailscale_status(serial.wrapping_sub(1), None, "stale");
    assert_eq!(host.borrow().processes.len(), 0);

    // Matching serial launches server with token in env (never on CLI args).
    hs.on_tailscale_status(serial, None, "not running");
    assert_eq!(host.borrow().processes.len(), 1);
    let spawned = host.borrow().last().expect("spawned").clone();
    assert!(
        !spawned
            .spec
            .arguments
            .iter()
            .any(|a| a.contains("secret-hook-token"))
    );
    assert_eq!(
        spawned
            .spec
            .environment
            .as_ref()
            .and_then(|e| e.get(HOOK_TOKEN_VARIABLE))
            .map(String::as_str),
        Some("secret-hook-token-1")
    );

    // Announce running.
    hs.on_stdout(
        spawned.handle,
        b"{\"ok\":true,\"result\":{\"url\":\"http://127.0.0.1:8791\"}}\n",
    );
    assert_eq!(hs.state(), "running");
    assert_eq!(hs.base_url(), "https://hooks.example.com");
    assert!(hs.status().contains("https://hooks.example.com"));

    // Switch to tailnet without Tailscale running -> revokes old grant and fails cleanly.
    hs.set_config(HookConfig {
        enabled: true,
        address: "tailnet".to_owned(),
        port: 8791,
        public_url: String::new(),
    });
    assert_eq!(revoked.borrow().as_slice(), &["secret-hook-token-1"]);
    // Simulate the stopped localhost server exiting after stdin closed.
    host.borrow_mut().mark_exited(spawned.handle);
    hs.on_exited(spawned.handle, 0, false);
    let serial2 = hs
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            HookServerEvent::LookupTailscale { serial } => Some(serial),
            _ => None,
        })
        .expect("lookup 2");
    hs.on_tailscale_status(serial2, None, "daemon stopped");
    assert_eq!(hs.state(), "failed");
    assert!(hs.status().contains("Tailscale"));

    // Now supply a running Tailscale status -> starts on IPv4 with MagicDNS public URL.
    hs.set_config(HookConfig {
        enabled: true,
        address: "tailnet".to_owned(),
        port: 8792,
        public_url: String::new(),
    });
    let serial3 = hs
        .take_events()
        .into_iter()
        .find_map(|e| match e {
            HookServerEvent::LookupTailscale { serial } => Some(serial),
            _ => None,
        })
        .expect("lookup 3");
    let ts = TailscaleStatus {
        backend_state: "Running".to_owned(),
        dns_name: "laptop.tail123.ts.net".to_owned(),
        addresses: vec![HostAddress::parse("100.64.0.9")],
        ..TailscaleStatus::default()
    };
    hs.on_tailscale_status(serial3, Some(&ts), "");
    assert_eq!(hs.tailnet_name(), "laptop.tail123.ts.net");
    let last = host.borrow().last().expect("spawned tailnet").clone();
    assert!(last.spec.arguments.contains(&"100.64.0.9".to_owned()));
    assert!(
        last.spec
            .arguments
            .contains(&"http://laptop.tail123.ts.net:8792".to_owned())
    );

    // Verify pure arguments helper.
    let args = hook_arguments(&HookLaunch::default());
    assert_eq!(
        args,
        vec![
            "app",
            "hooks",
            "serve",
            "--listen",
            "127.0.0.1",
            "--port",
            "8791",
            "--stop-on-eof"
        ]
    );
}

// ================================================================================================
// ThemePages tests
// ================================================================================================

struct FakeThemeHost {
    open: bool,
    ready: bool,
    notebook_id: String,
    notebook_theme: String,
    bools: HashMap<String, bool>,
    strings: HashMap<String, String>,
    notes: BTreeMap<String, (ParsedNote, String)>,
    installed_fonts: Vec<String>,
    applied: Vec<(String, ThemeLayer)>,
    vault: Vault,
}

impl FakeThemeHost {
    fn new() -> Self {
        let fs = Arc::new(MemFs::new());
        let mut vault = Vault::new(
            "/vault",
            "",
            Arc::clone(&fs) as Arc<dyn VaultFs>,
            Arc::new(SystemClock) as Arc<dyn VaultClock>,
        );
        vault.open().expect("open vault");
        Self {
            open: true,
            ready: true,
            notebook_id: "nb-1".to_owned(),
            notebook_theme: String::new(),
            bools: HashMap::new(),
            strings: HashMap::new(),
            notes: BTreeMap::new(),
            installed_fonts: vec!["Inter".to_owned()],
            applied: Vec::new(),
            vault,
        }
    }

    fn add_note(&mut self, path: &str, content: &str) {
        let parsed = parse_note(path, content, &MdConfig::default(), &TimeZone::UTC);
        self.notes
            .insert(path.to_owned(), (parsed, content.to_owned()));
    }
}

impl ThemePagesHost for FakeThemeHost {
    fn is_open(&self) -> bool {
        self.open
    }
    fn is_ready(&self) -> bool {
        self.ready
    }
    fn notebook_id(&self) -> String {
        self.notebook_id.clone()
    }
    fn notebook_theme(&self) -> String {
        self.notebook_theme.clone()
    }
    fn set_notebook_theme(&mut self, path: &str) -> bool {
        self.notebook_theme = path.to_owned();
        true
    }
    fn setting_bool(&self, key: &str, default: bool) -> bool {
        self.bools.get(key).copied().unwrap_or(default)
    }
    fn setting_string(&self, key: &str) -> String {
        self.strings.get(key).cloned().unwrap_or_default()
    }
    fn set_setting_bool(&mut self, key: &str, value: bool) {
        self.bools.insert(key.to_owned(), value);
    }
    fn set_setting_string(&mut self, key: &str, value: &str) {
        self.strings.insert(key.to_owned(), value.to_owned());
    }
    fn all_notes(&self) -> Vec<(String, ParsedNote)> {
        self.notes
            .iter()
            .map(|(p, (n, _))| (p.clone(), n.clone()))
            .collect()
    }
    fn note(&self, path: &str) -> Option<ParsedNote> {
        self.notes.get(path).map(|(n, _)| n.clone())
    }
    fn content(&self, path: &str) -> String {
        self.notes
            .get(path)
            .map(|(_, c)| c.clone())
            .unwrap_or_default()
    }
    fn font_installed(&self, family: &str) -> bool {
        self.installed_fonts.iter().any(|f| f == family)
    }
    fn apply_page_theme(&mut self, path: &str, layer: &ThemeLayer) {
        self.applied.push((path.to_owned(), layer.clone()));
    }
    fn appearance_snapshot(&self) -> AppearanceSnapshot {
        let mut snap = AppearanceSnapshot::default();
        snap.light_palette
            .insert("bg".to_owned(), Variant::String("#ffffff".to_owned()));
        snap.light_palette
            .insert("accent".to_owned(), Variant::String("#1f8a80".to_owned()));
        snap.dark_palette
            .insert("bg".to_owned(), Variant::String("#14110c".to_owned()));
        snap.ui_font_family = "Inter".to_owned();
        snap
    }
    fn language(&self) -> String {
        "pl".to_owned()
    }
    fn today(&self) -> Date {
        date(2026, 11, 22)
    }
    fn with_vault_mut(
        &mut self,
        f: &mut dyn FnMut(&mut Vault) -> CreatedPage,
    ) -> Option<CreatedPage> {
        Some(f(&mut self.vault))
    }
}

#[test]
fn theme_pages_scan_pick_device_only_rename_and_export() {
    let mut host = FakeThemeHost::new();
    host.add_note(
        "Motywy/Sepia.md",
        "---\ntags: [motyw]\nopis: Ciepły papier\n---\n```theme\naccent: #1f8a80\nfontUi: Nieistniejąca\nlight:\n  bg: #f4ecd8\n```\n",
    );
    host.add_note("Zwykła.md", "# Zwykła notatka\n");

    let mut tp = ThemePages::new();
    tp.rescan(&mut host);

    let list = tp.pages(&host);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].path, "Motywy/Sepia.md");
    assert_eq!(list[0].description, "Ciepły papier");
    assert_eq!(list[0].light_bg, "#f4ecd8");
    assert_eq!(list[0].issues, 1); // missing font
    assert!(
        tp.page_issue_text("Motywy/Sepia.md")
            .contains("Nieistniejąca")
    );

    // Pick theme for notebook, then switch to device-only and rename file.
    assert!(tp.pick(&mut host, "Motywy/Sepia.md"));
    assert_eq!(tp.current(&host), "Motywy/Sepia.md");
    assert!(tp.page_applied(&host, "Motywy/Sepia.md"));
    assert!(
        host.applied
            .last()
            .is_some_and(|(p, _)| p == "Motywy/Sepia.md")
    );

    tp.set_device_only(&mut host, true);
    assert!(tp.device_only(&host));
    assert_eq!(tp.current(&host), "Motywy/Sepia.md");

    let entry = host.notes.remove("Motywy/Sepia.md").expect("entry");
    host.notes.insert("Motywy/Papier.md".to_owned(), entry);
    tp.on_path_renamed(&mut host, "Motywy/Sepia.md", "Motywy/Papier.md");
    assert_eq!(tp.current(&host), "Motywy/Papier.md");

    // Export current theme into Polish Motywy/Mój motyw.md.
    let exported = tp.export_current(&mut host);
    assert_eq!(exported, "Motywy/Mój motyw.md");

    // Format every issue variant without panicking.
    let issue = ThemeIssue {
        line: 3,
        kind: ThemeIssueKind::UnknownToken,
        token: "acnt".to_owned(),
        value: "#fff".to_owned(),
        detail: "accent".to_owned(),
    };
    assert!(format_theme_issue(&issue).contains("accent"));
    let (md, _) = build_exported_theme_page(&host.appearance_snapshot(), "en", date(2026, 11, 22));
    assert!(md.contains("tags: [theme]"));
}

// ================================================================================================
// Navigation, Tabs, and AppController tests
// ================================================================================================

struct FakeAppHost {
    platform: Platform,
    data_dir: String,
    vault_open: bool,
    vault_root: String,
    last_vault: String,
    last_user: String,
    intro_done: bool,
    existing_folders: Vec<String>,
    saved_tabs: HashMap<String, Vec<u8>>,
    close_to_tray: bool,
    tray_hint_shown: bool,
}

impl Default for FakeAppHost {
    fn default() -> Self {
        Self {
            platform: Platform::Linux,
            data_dir: "/home/u/.local/share/brulion".to_owned(),
            vault_open: false,
            vault_root: String::new(),
            last_vault: String::new(),
            last_user: String::new(),
            intro_done: true,
            existing_folders: vec!["/notes".to_owned()],
            saved_tabs: HashMap::new(),
            close_to_tray: false,
            tray_hint_shown: false,
        }
    }
}

impl AppHost for FakeAppHost {
    fn platform(&self) -> Platform {
        self.platform
    }
    fn version(&self) -> String {
        "0.9.0".to_owned()
    }
    fn data_dir(&self) -> String {
        self.data_dir.clone()
    }
    fn default_vault_path(&self) -> String {
        "/notes".to_owned()
    }
    fn app_storage_vault_path(&self) -> String {
        "/app-notes".to_owned()
    }
    fn ui_language(&self) -> String {
        "pl".to_owned()
    }
    fn today(&self) -> Date {
        date(2026, 11, 22)
    }
    fn intro_done(&self) -> bool {
        self.intro_done
    }
    fn set_intro_done(&mut self, done: bool) {
        self.intro_done = done;
    }
    fn last_vault(&self) -> String {
        self.last_vault.clone()
    }
    fn set_last_vault(&mut self, path: &str) {
        self.last_vault = path.to_owned();
    }
    fn last_user_vault(&self) -> String {
        self.last_user.clone()
    }
    fn set_last_user_vault(&mut self, path: &str) {
        self.last_user = path.to_owned();
    }
    fn load_saved_tabs(&self, vault_id: &str) -> Option<Vec<u8>> {
        self.saved_tabs.get(vault_id).cloned()
    }
    fn save_tabs(&mut self, vault_id: &str, json: &[u8]) {
        self.saved_tabs.insert(vault_id.to_owned(), json.to_vec());
    }
    fn close_to_tray_enabled(&self) -> bool {
        self.close_to_tray
    }
    fn tray_hint_shown(&self) -> bool {
        self.tray_hint_shown
    }
    fn set_tray_hint_shown(&mut self, shown: bool) {
        self.tray_hint_shown = shown;
    }
    fn is_vault_open(&self) -> bool {
        self.vault_open
    }
    fn open_vault_root(&self) -> String {
        self.vault_root.clone()
    }
    fn open_vault_id(&self) -> String {
        if self.vault_open {
            format!("id:{}", self.vault_root)
        } else {
            String::new()
        }
    }
    fn folder_exists(&self, path: &str) -> bool {
        self.existing_folders.iter().any(|f| f == path)
    }
    fn open_vault_folder(&mut self, path: &str, create: bool) -> Result<(), String> {
        if !create && !self.folder_exists(path) {
            return Err("missing".to_owned());
        }
        self.vault_open = true;
        self.vault_root = path.to_owned();
        if !self.existing_folders.iter().any(|f| f == path) {
            self.existing_folders.push(path.to_owned());
        }
        Ok(())
    }
    fn seed_demo_vault(&mut self, _path: &str, _language: &str) -> Result<(), String> {
        Ok(())
    }
    fn seed_docs_vault(&mut self, _path: &str, _language: &str) -> Result<(), String> {
        Ok(())
    }
    fn close_vault_folder(&mut self) {
        self.vault_open = false;
        self.vault_root.clear();
    }
    fn append_journal_blocks(&mut self, _markdown: &str) -> String {
        "Dziennik/2026-11-22.md".to_owned()
    }
    fn capture_to_journal(&mut self, _text: &str) -> String {
        "Dziennik/2026-11-22.md".to_owned()
    }
    fn vault_mut(&mut self) -> Option<&mut Vault> {
        None
    }
}

#[test]
fn route_normalization_canvas_redirect_and_tabs_persistence() {
    // "home" -> "journals"; canvas page -> "canvas" unless asFile=true.
    assert_eq!(normalize_route(&view_route("home")), home_route());
    let mut canvas_page = Object::new();
    canvas_page.insert("view", "page");
    canvas_page.insert("path", "Plansze/Mapa.canvas");
    canvas_page.insert("heading", "ignored");
    let norm = normalize_route(&canvas_page);
    assert_eq!(norm.value("view").to_qstring(), "canvas");
    assert!(norm.value("heading").is_undefined());

    // TabSet split, detach, attach, save, restore.
    let mut tabs = TabSet::new(home_route());
    let t1 = tabs.active();
    let t2 = tabs.open(&view_route("tasks"), true);
    assert!(tabs.split(t1));
    assert_eq!(tabs.split_tab(), t1);
    assert_eq!(tabs.main_tab(), t2);
    let saved = tabs.save();

    let mut restored = TabSet::new(home_route());
    assert!(restored.restore(&saved));
    assert_eq!(restored.bar().len(), 2);
    assert!(restored.split_focused());
    assert!(same_route(
        &restored.route(restored.main_tab()),
        &view_route("tasks")
    ));
}

#[test]
fn app_controller_lifecycle_cli_options_tray_close_and_instance_messages() {
    let args: Vec<String> = [
        "--vault", "/notes", "--route", "tasks", "--hidden", "--open", "/a.md", "/b.md",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let opts = parse_launch_options(&args);
    assert_eq!(opts.vault, "/notes");
    assert_eq!(opts.route, "tasks");
    assert!(opts.hidden);
    assert_eq!(opts.open_files, vec!["/a.md", "/b.md"]);
    assert_eq!(
        parse_route_option(r#"{"view":"page","path":"Dom.md"}"#)
            .value("path")
            .to_qstring(),
        "Dom.md"
    );
    assert_eq!(untouched_period_text(1), "a day");
    assert_eq!(untouched_period_text(7), "a week");
    assert_eq!(untouched_period_text(14), "14 day(s)");

    let clock = make_clock();
    let mut host = FakeAppHost::default();
    let mut app = AppController::new(
        Arc::clone(&clock) as Arc<dyn Clock>,
        LaunchOptions {
            vault: "/notes".to_owned(),
            route: "tasks".to_owned(),
            ..LaunchOptions::default()
        },
        host.data_dir.clone(),
    );
    app.start(&mut host, &StdShareFs);
    assert_eq!(app.status(), AppStatus::Ready);
    assert_eq!(app.current_view(), "tasks");

    // Docs vault toggles cleanly and preserves last user vault.
    assert!(app.toggle_docs_vault(&mut host, &StdShareFs));
    assert!(app.in_docs_vault(&host));
    assert_eq!(host.last_user, "/notes");
    assert!(app.toggle_docs_vault(&mut host, &StdShareFs));
    assert!(!app.in_docs_vault(&host));
    assert_eq!(host.vault_root, "/notes");

    // Close-to-tray vetoes window close and emits one-time tray hint notification.
    host.close_to_tray = true;
    app.take_events();
    assert!(app.handle_window_close(&mut host));
    let events = app.take_events();
    assert!(events.contains(&AppEvent::HideToTray));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, AppEvent::NotificationRequested { .. }))
    );

    // Instance message "open" for another notebook shows warning toast.
    let mut msg = Object::new();
    msg.insert("vault", "/other-vault");
    msg.insert("path", "Dom.md");
    app.handle_instance_message(&mut host, &StdShareFs, "open", &msg);
    assert!(app.take_events().iter().any(|e| matches!(
        e,
        AppEvent::ToastShown(t) if t.text.contains("/other-vault")
    )));

    // Sync seam updates cleanly.
    app.set_sync_status(
        true,
        SyncStatus {
            state: "idle".to_owned(),
            text: "Synced".to_owned(),
            last_sync: "2026-11-22T09:15:00".to_owned(),
        },
    );
    assert!(app.sync_available());

    // Quit lets window close proceed.
    app.quit(&mut host);
    assert!(!app.handle_window_close(&mut host));
}

proptest! {
    #[test]
    fn prop_tab_set_invariants_hold_under_arbitrary_ops(
        ops in prop::collection::vec(0u8..9, 1..60),
    ) {
        let mut tabs = TabSet::new(home_route());
        for (idx, op) in ops.into_iter().enumerate() {
            let view = ROUTE_VIEWS[idx % ROUTE_VIEWS.len()];
            let route = match view {
                "page" | "history" | "drawing" | "canvas" => {
                    let mut r = Object::new();
                    r.insert("view", view);
                    r.insert("path", format!("P{idx}.md"));
                    r
                }
                "journal" => {
                    let mut r = Object::new();
                    r.insert("view", "journal");
                    r.insert("date", "2026-11-22");
                    r
                }
                _ => view_route(view),
            };
            match op {
                0 => { let _ = tabs.open(&route, true); }
                1 => { let _ = tabs.open_window(&route); }
                2 => { let _ = tabs.navigate(0, &route); }
                3 => { let _ = tabs.back(0); }
                4 => { let _ = tabs.forward(0); }
                5 => { let _ = tabs.split(0); }
                6 => { let _ = tabs.close_split(); }
                7 => { let id = tabs.active(); let _ = tabs.close(id); }
                _ => {
                    let next = tabs.neighbour(1);
                    let _ = tabs.select(next);
                }
            }
            // Core TabSet invariants always hold:
            prop_assert!(!tabs.bar().is_empty());
            prop_assert!(tabs.index_of(tabs.main_tab()).is_some());
            prop_assert!(tabs.split_tab() == 0 || (tabs.index_of(tabs.split_tab()).is_some() && tabs.split_tab() != tabs.main_tab()));
            prop_assert!(tabs.contains(tabs.active()));
        }
        // Save/restore roundtrip preserves valid bar state.
        let json = tabs.save();
        let mut copy = TabSet::new(home_route());
        prop_assert!(copy.restore(&json));
        prop_assert!(!copy.bar().is_empty());
    }

    #[test]
    fn prop_route_history_never_exceeds_max_depth(n in 1usize..140) {
        let mut h = RouteHistory::new(home_route());
        for i in 0..n {
            let mut r = Object::new();
            r.insert("view", "page");
            r.insert("path", format!("Strona_{i}.md"));
            h.navigate(&r);
        }
        prop_assert!(h.back_routes().len() <= RouteHistory::MAX_DEPTH);
    }
}
