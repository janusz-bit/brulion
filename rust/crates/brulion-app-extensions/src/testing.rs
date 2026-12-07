//! In-memory test doubles for `brulion-app-extensions`:
//!
//! * [`FakeClock`] — controllable wall-clock, UTC, and monotonic clock.
//! * [`FakePictureHost`] — controllable remote web-picture states and vault asset URLs.
//! * [`FakeAiPictures`] — in-memory image loader for `brulion.ai`.
//! * [`FakeLocalAi`] — scripted `brulion_ai::LocalBackend`.
//! * [`FakeNotebookOpener`] — opens additional [`Vault`]s on a shared [`MemFs`].
//! * [`FakeScriptingHost`] — in-memory [`ScriptingHost`] with default device settings, vault
//!   config sync, commands, route, and theme overrides sink.
//! * [`TestWorkspace`] — wires a [`MemFs`], [`Vault`], [`VaultIndex`], [`WorkspaceExtensions`],
//!   and [`AppScripting`] together for UI-free integration tests.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use brulion_ai::{
    DoneCallback, Image, LocalBackend, LocalModel, PartialCallback, Reply, Request, Settings,
};
use brulion_extensions::{Variant, VariantMap, vtext};
use brulion_index::VaultIndex;
use brulion_notebook::{apply_changes, dialect_config, follow_events, index_file};
use brulion_vault::config::VaultConfig;
use brulion_vault::{
    ChangeSource, MemFs, SystemClock as VaultSystemClock, Vault, VaultClock, VaultFs,
};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

use crate::events::ExtensionTimer;
use crate::host::{
    AiPictureLoader, AppCommandInfo, Clock, NotebookOpener, PictureHost, ScriptingHost,
    WebPictureState,
};
use crate::scripting::AppScripting;
use crate::workspace_extensions::WorkspaceExtensions;

/// Controllable [`Clock`] for deterministic tests.
#[derive(Debug)]
pub struct FakeClock {
    now: Cell<DateTime>,
    utc_ms: Cell<i64>,
    monotonic_ms: Cell<i64>,
}

impl FakeClock {
    /// Create a clock fixed at `year-month-day hour:minute:00`.
    pub fn at(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Self {
        let date = Date::new(year, month, day).expect("valid date");
        let time = Time::new(hour, minute, 0, 0).expect("valid time");
        let dt = DateTime::from_parts(date, time);
        let utc_ms = dt
            .to_zoned_datetime(TimeZone::UTC)
            .map(|z| z.timestamp().as_millisecond())
            .unwrap_or(1_794_650_400_000);
        Self {
            now: Cell::new(dt),
            utc_ms: Cell::new(utc_ms),
            monotonic_ms: Cell::new(1000),
        }
    }

    pub fn set_now(&self, dt: DateTime) {
        self.now.set(dt);
        if let Ok(z) = dt.to_zoned_datetime(TimeZone::UTC) {
            self.utc_ms.set(z.timestamp().as_millisecond());
        }
    }

    pub fn advance_secs(&self, secs: i64) {
        self.utc_ms.set(self.utc_ms.get() + secs * 1000);
        self.monotonic_ms.set(self.monotonic_ms.get() + secs * 1000);
        if let Ok(ts) = jiff::Timestamp::from_millisecond(self.utc_ms.get()) {
            self.now.set(ts.to_zoned_datetime(TimeZone::UTC).datetime());
        }
    }

    pub fn advance_ms(&self, ms: i64) {
        self.utc_ms.set(self.utc_ms.get() + ms);
        self.monotonic_ms.set(self.monotonic_ms.get() + ms);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime {
        self.now.get()
    }

    fn utc_ms(&self) -> i64 {
        self.utc_ms.get()
    }

    fn monotonic_ms(&self) -> i64 {
        self.monotonic_ms.get()
    }

    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

/// Controllable [`PictureHost`] for testing [`crate::ExtensionViewModel`] pictures.
#[derive(Debug, Default)]
pub struct FakePictureHost {
    states: RefCell<HashMap<String, WebPictureState>>,
    requested: RefCell<Vec<String>>,
    asset_prefix: String,
}

impl FakePictureHost {
    pub fn new() -> Self {
        Self {
            states: RefCell::new(HashMap::new()),
            requested: RefCell::new(Vec::new()),
            asset_prefix: "file:///vault/".into(),
        }
    }

    pub fn set_web_state(&self, url: &str, state: WebPictureState) {
        self.states.borrow_mut().insert(url.to_string(), state);
    }

    pub fn requested(&self) -> Vec<String> {
        self.requested.borrow().clone()
    }
}

impl PictureHost for FakePictureHost {
    fn web_picture(&self, url: &str) -> WebPictureState {
        self.states
            .borrow()
            .get(url)
            .cloned()
            .unwrap_or_else(WebPictureState::ask)
    }

    fn load_web_picture(&self, url: &str) {
        self.requested.borrow_mut().push(url.to_string());
        self.states
            .borrow_mut()
            .insert(url.to_string(), WebPictureState::loading());
    }

    fn asset_url(&self, path: &str) -> String {
        format!("{}{path}", self.asset_prefix)
    }
}

/// In-memory [`AiPictureLoader`].
#[derive(Debug, Default)]
pub struct FakeAiPictures {
    images: RefCell<HashMap<String, Image>>,
}

impl FakeAiPictures {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, name: &str, data: Vec<u8>, media_type: &str) {
        self.images.borrow_mut().insert(
            name.to_string(),
            Image {
                data,
                media_type: media_type.to_string(),
            },
        );
    }
}

impl AiPictureLoader for FakeAiPictures {
    fn load_picture(&self, name: &str) -> Result<Image, String> {
        self.images
            .borrow()
            .get(name)
            .cloned()
            .ok_or_else(|| format!("no picture “{name}”"))
    }
}

type Responder = Box<dyn FnMut(&Request) -> Reply>;

/// Scripted [`LocalBackend`] for AI extension tests.
pub struct FakeLocalAi {
    responder: RefCell<Responder>,
    requests: RefCell<Vec<Request>>,
    model: Option<LocalModel>,
    context_tokens: i32,
}

impl std::fmt::Debug for FakeLocalAi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeLocalAi")
            .field("requests", &self.requests.borrow().len())
            .finish_non_exhaustive()
    }
}

impl FakeLocalAi {
    pub fn new(responder: impl FnMut(&Request) -> Reply + 'static) -> Self {
        Self {
            responder: RefCell::new(Box::new(responder)),
            requests: RefCell::new(Vec::new()),
            model: None,
            context_tokens: 8192,
        }
    }

    pub fn with_model(mut self, model: LocalModel, context_tokens: i32) -> Self {
        self.model = Some(model);
        self.context_tokens = context_tokens;
        self
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.borrow().clone()
    }
}

impl LocalBackend for FakeLocalAi {
    fn send(
        &self,
        _settings: &Settings,
        request: &Request,
        done: DoneCallback,
        _partial: Option<PartialCallback>,
        _stopped: Arc<AtomicBool>,
    ) {
        self.requests.borrow_mut().push(request.clone());
        let reply = (self.responder.borrow_mut())(request);
        done(&reply);
    }

    fn model(&self, id: &str) -> Option<LocalModel> {
        self.model
            .clone()
            .or_else(|| brulion_ai::local_model(id).cloned())
    }

    fn context_tokens(&self, _model: &LocalModel) -> i32 {
        self.context_tokens
    }
}

/// Opens target [`Vault`]s over a shared [`MemFs`] for `copy_to_notebook` tests.
#[derive(Debug, Clone)]
pub struct FakeNotebookOpener {
    fs: MemFs,
    state_root: String,
}

impl FakeNotebookOpener {
    pub fn new(fs: MemFs, state_root: impl Into<String>) -> Self {
        Self {
            fs,
            state_root: state_root.into(),
        }
    }
}

impl NotebookOpener for FakeNotebookOpener {
    fn open_notebook(&self, root: &str) -> Result<Vault, String> {
        let name = root
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("nb");
        let state_dir = format!("{}/{name}", self.state_root);
        self.fs.mkdir_p(&state_dir);
        let fs_arc: Arc<dyn VaultFs> = Arc::new(self.fs.clone());
        let clock_arc: Arc<dyn VaultClock> = Arc::new(VaultSystemClock);
        let mut vault = Vault::new(root, &state_dir, fs_arc, clock_arc);
        vault.open()?;
        Ok(vault)
    }
}

/// In-memory [`ScriptingHost`] with default device settings matching `AppSettings`.
#[derive(Debug)]
pub struct FakeScriptingHost {
    pub device: BTreeMap<String, Variant>,
    pub vault: Option<Rc<RefCell<Vault>>>,
    pub theme_pages: Vec<String>,
    pub dark_mode: bool,
    pub language: String,
    pub route: VariantMap,
    pub commands: Vec<AppCommandInfo>,
    pub theme_overrides: VariantMap,
    pub shared: Option<VariantMap>,
}

impl Default for FakeScriptingHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeScriptingHost {
    pub fn new() -> Self {
        let mut device = BTreeMap::new();
        device.insert("theme".into(), vtext("system"));
        device.insert("accent".into(), vtext("coral"));
        device.insert("customAccent".into(), vtext("#d95b43"));
        device.insert("lightSurface".into(), vtext("paper"));
        device.insert("darkSurface".into(), vtext("graphite"));
        device.insert("density".into(), vtext("comfortable"));
        device.insert("fontScale".into(), Variant::Double(1.0));
        device.insert("uiFont".into(), vtext(""));
        device.insert("reducedMotion".into(), Variant::Bool(false));
        device.insert("sidebarHidden".into(), Variant::StringList(Vec::new()));
        device.insert(
            "sidebarSections".into(),
            Variant::StringList(vec!["pages".into(), "favorites".into(), "recent".into()]),
        );
        device.insert(
            "bottomNav".into(),
            Variant::StringList(vec![
                "journals".into(),
                "allPages".into(),
                "search".into(),
                "tasks".into(),
                "calendar".into(),
            ]),
        );
        device.insert("railExpands".into(), Variant::Bool(true));
        device.insert("statusBar".into(), Variant::Bool(true));
        device.insert("sidePanel".into(), Variant::Bool(false));
        device.insert("editorFont".into(), vtext("sans"));
        device.insert("editorFontFamily".into(), vtext(""));
        device.insert("monoFont".into(), vtext(""));
        device.insert("editorFontSize".into(), Variant::Int(16));
        device.insert("editorWidth".into(), Variant::Int(760));
        device.insert("lineSpacing".into(), vtext("normal"));
        device.insert("sourceMode".into(), Variant::Bool(false));
        device.insert("propertiesExpanded".into(), Variant::Bool(false));
        device.insert("webPictures".into(), Variant::Bool(false));
        device.insert("pictureFrames".into(), Variant::Bool(true));
        device.insert("lightPictureBacking".into(), Variant::Bool(false));
        device.insert("codeLineNumbers".into(), Variant::Bool(false));
        device.insert("taskStatusHistory".into(), Variant::Bool(false));
        device.insert("spellCheck".into(), Variant::Bool(false));
        device.insert("wordCount".into(), Variant::Bool(false));
        device.insert("focusMode".into(), Variant::Bool(false));
        device.insert("readingMode".into(), Variant::Bool(false));
        device.insert("typewriter".into(), Variant::Bool(false));
        device.insert("vim".into(), Variant::Bool(false));
        device.insert("gym".into(), Variant::Bool(false));
        device.insert("habits".into(), Variant::Bool(false));
        device.insert("flashcards".into(), Variant::Bool(false));
        device.insert("assistant".into(), Variant::Bool(false));
        device.insert("reminders".into(), Variant::Bool(true));
        device.insert("snoozeMinutes".into(), Variant::Int(10));
        device.insert("alarmRingMinutes".into(), Variant::Int(10));
        device.insert("notifyMissed".into(), Variant::Bool(true));
        device.insert("closeToTray".into(), Variant::Bool(false));
        device.insert("trayClick".into(), vtext("calendar"));

        let mut route = VariantMap::new();
        route.insert("view".into(), vtext("journals"));

        let commands = vec![
            AppCommandInfo {
                id: "go.calendar".into(),
                label: "Calendar".into(),
                category: "Navigation".into(),
                shortcut: String::new(),
            },
            AppCommandInfo {
                id: "go.tasks".into(),
                label: "Tasks".into(),
                category: "Navigation".into(),
                shortcut: String::new(),
            },
            AppCommandInfo {
                id: "theme.toggle".into(),
                label: "Toggle theme".into(),
                category: "Appearance".into(),
                shortcut: String::new(),
            },
        ];

        Self {
            device,
            vault: None,
            theme_pages: Vec::new(),
            dark_mode: false,
            language: "en".into(),
            route,
            commands,
            theme_overrides: VariantMap::new(),
            shared: None,
        }
    }
}

impl ScriptingHost for FakeScriptingHost {
    fn device_setting(&self, key: &str) -> Variant {
        self.device.get(key).cloned().unwrap_or(Variant::Null)
    }

    fn set_device_setting(&mut self, key: &str, value: &Variant) -> Result<(), String> {
        self.device.insert(key.to_string(), value.clone());
        Ok(())
    }

    fn is_notebook_open(&self) -> bool {
        self.vault.as_ref().is_some_and(|v| v.borrow().is_open())
    }

    fn vault_config(&self) -> Option<VaultConfig> {
        let v = self.vault.as_ref()?;
        let guard = v.borrow();
        guard.is_open().then(|| guard.config().clone())
    }

    fn save_vault_config(&mut self, config: &VaultConfig) -> Result<(), String> {
        let Some(v) = &self.vault else {
            return Err("no notebook open".into());
        };
        if v.borrow_mut().save_config(config) {
            Ok(())
        } else {
            Err("could not save config".into())
        }
    }

    fn is_theme_page(&self, path: &str) -> bool {
        self.theme_pages.iter().any(|p| p == path)
    }

    fn dark_mode(&self) -> bool {
        self.dark_mode
    }

    fn language(&self) -> String {
        self.language.clone()
    }

    fn notebook_name(&self) -> String {
        "Test".into()
    }

    fn notebook_path(&self) -> String {
        self.vault
            .as_ref()
            .map(|v| v.borrow().root_path().to_string())
            .unwrap_or_default()
    }

    fn current_route(&self) -> VariantMap {
        self.route.clone()
    }

    fn commands(&self) -> Vec<AppCommandInfo> {
        self.commands.clone()
    }

    fn set_theme_overrides(&mut self, overrides: &VariantMap) {
        self.theme_overrides = overrides.clone();
    }

    fn shared_content(&self) -> Option<VariantMap> {
        self.shared.clone()
    }
}

/// Complete in-memory test workspace (`MemFs` + `Vault` + `VaultIndex` + `WorkspaceExtensions`).
#[derive(Debug)]
pub struct TestWorkspace {
    pub fs: MemFs,
    pub clock: Rc<FakeClock>,
    pub vault: Rc<RefCell<Vault>>,
    pub index: Rc<RefCell<VaultIndex>>,
    pub extensions: WorkspaceExtensions,
}

impl TestWorkspace {
    pub fn new(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Self {
        let fs = MemFs::new();
        fs.mkdir_p("/vault");
        fs.mkdir_p("/state/vault");
        let fs_arc: Arc<dyn VaultFs> = Arc::new(fs.clone());
        let clock_arc: Arc<dyn VaultClock> = Arc::new(VaultSystemClock);
        let mut vault = Vault::new("/vault", "/state/vault", fs_arc, clock_arc);
        vault.open().expect("open mem vault");
        let cfg = dialect_config(vault.config());
        let mut index = VaultIndex::new(cfg);
        index.set_time_zone(TimeZone::UTC);

        let vault_rc = Rc::new(RefCell::new(vault));
        let index_rc = Rc::new(RefCell::new(index));
        let clock = Rc::new(FakeClock::at(year, month, day, hour, minute));
        let clock_dyn: Rc<dyn Clock> = Rc::clone(&clock) as Rc<dyn Clock>;
        let mut extensions = WorkspaceExtensions::new(clock_dyn);
        extensions
            .set_notebook_opener(Some(Rc::new(FakeNotebookOpener::new(fs.clone(), "/state"))));
        extensions.attach(vault_rc.clone(), index_rc.clone());
        extensions.index_ready();
        extensions.on_timer(ExtensionTimer::DeferredHooks);

        Self {
            fs,
            clock,
            vault: vault_rc,
            index: index_rc,
            extensions,
        }
    }

    /// Write a note into the vault, sync `VaultIndex`, and notify `WorkspaceExtensions`
    /// (`notes_changing` -> `apply_changes` -> `notes_changed` -> `process_pages`).
    pub fn write_note(&mut self, path: &str, content: &str, source: ChangeSource) {
        let events = {
            let mut v = self.vault.borrow_mut();
            assert!(v.write_text(path, content, source), "write_text failed");
            v.take_events()
        };
        let mut changes = Vec::new();
        for ev in events {
            if let brulion_vault::VaultEvent::Changed { changes: c, .. } = ev {
                changes.extend(c);
            }
        }
        self.extensions.notes_changing(&changes);
        {
            let mut v = self.vault.borrow_mut();
            let mut idx = self.index.borrow_mut();
            apply_changes(&mut v, &mut idx, &changes);
        }
        let changed_paths: Vec<String> = changes.iter().map(|c| c.path.clone()).collect();
        self.extensions.notes_changed(&changed_paths);
        self.extensions.process_pages();
    }

    /// Read a note from the vault.
    pub fn read_note(&self, path: &str) -> String {
        self.vault.borrow_mut().read_text(path).unwrap_or_default()
    }

    /// Index an already-written file (e.g. an attachment) into `VaultIndex`.
    pub fn sync_file(&mut self, path: &str) {
        let mut v = self.vault.borrow_mut();
        let mut idx = self.index.borrow_mut();
        index_file(&mut v, &mut idx, path);
        let events = v.take_events();
        let _ = follow_events(&mut v, &mut idx, events);
    }

    /// Flush all pending timers commonly used in tests (`ProcessPages`, `DeferredHooks`,
    /// `ChangeFlush`, `AppChanged`, `RouteHooks`, `MacroRun`, `MacrosChanged`).
    pub fn flush(&mut self) {
        self.extensions.on_timer(ExtensionTimer::ProcessPages);
        self.extensions.on_timer(ExtensionTimer::DeferredHooks);
        self.extensions.on_timer(ExtensionTimer::ChangeFlush);
        self.extensions.on_timer(ExtensionTimer::AppChanged);
        self.extensions.on_timer(ExtensionTimer::RouteHooks);
        self.extensions.on_timer(ExtensionTimer::MacroRun);
        self.extensions.on_timer(ExtensionTimer::MacrosChanged);
        self.extensions.poll_ai();
    }

    /// Connect an [`AppScripting`] + [`FakeScriptingHost`] pair as `brulion.app`'s handler.
    pub fn connect_scripting(
        &mut self,
        scripting: Rc<RefCell<AppScripting>>,
        host: Rc<RefCell<FakeScriptingHost>>,
    ) {
        host.borrow_mut().vault = Some(self.vault.clone());
        let live_owner = self.extensions.live_owner_lookup();
        let sc = scripting.clone();
        let h = host.clone();
        self.extensions.set_app_handler(Some(Rc::new(RefCell::new(
            move |ext: &str, op: &str, args: &VariantMap| -> Result<Variant, String> {
                let owner = live_owner(ext);
                let owner_opt = (!owner.is_empty()).then_some(owner.as_str());
                let mut host_guard = h.borrow_mut();
                sc.borrow_mut()
                    .call(&mut *host_guard, ext, owner_opt, op, args)
            },
        ))));
    }
}
