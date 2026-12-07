//! Narrow host trait [`WidgetHost`] for [`crate::WidgetPublisher`] and its in-memory test double
//! [`FakeWidgetHost`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use brulion_app_planning::host::PlanningHost;
use brulion_dates::Now;
use brulion_index::{Links, VaultIndex};
use brulion_markdown::VaultConfig as DialectConfig;
use brulion_qtjson::{Object, Value};
use brulion_vault::{MemFs, Vault, VaultClock};
use jiff::civil::{DateTime, date};
use jiff::tz::TimeZone;

use crate::snapshot::{IndexPlanningHost, PageRef};

/// What [`crate::WidgetPublisher`] asks of the application shell and platform widget bridge (R7).
pub trait WidgetHost {
    /// Target notebook id whose reminders run (`WorkspaceReminders::doneTarget()`); `""` when no
    /// eligible notebook is open (e.g. documentation vault or onboarding).
    fn done_target(&self) -> String;

    /// Interface language setting (`AppSettings::language()`, e.g. `"pl"`, `"en"`, `"de"`).
    fn language(&self) -> String;

    /// Whether app lock hides notebook contents from home-screen widgets.
    fn hides_widgets(&self) -> bool;

    /// Whether app reminders are enabled (`WorkspaceReminders::enabled()`).
    fn reminders_enabled(&self) -> bool;

    /// Workspace's local wall clock (`Workspace::now()`).
    fn now(&self) -> Now;

    /// System local wall clock (used for `empty_snapshot` and midnight timer calculation).
    fn system_now(&self) -> DateTime {
        self.now().datetime
    }

    /// Display name of the open notebook (`Workspace::name()`).
    fn vault_name(&self) -> String;

    /// Favourite pages (`Workspace::favorites()`).
    fn favorites(&self) -> Vec<PageRef>;

    /// Recent pages (`Workspace::recentPages()`).
    fn recent_pages(&self) -> Vec<PageRef>;

    /// Planning host for reading the open notebook's [`VaultIndex`] (`None` when closed).
    fn planning_host(&self) -> Option<Rc<dyn PlanningHost>>;

    /// Borrows the open [`Vault`] mutably for reading config and computing capture days; returns
    /// `false` if no vault is open.
    fn with_vault_mut(&self, f: &mut dyn FnMut(&mut Vault)) -> bool;

    /// Appends `block` to today's journal (`Workspace::appendJournalBlocks`). Returns the written
    /// journal path on success, or `""` on failure.
    fn append_journal_blocks(&self, block: &str) -> String;

    /// Drains queued quick-add actions targeting `vault_id` (`AndroidBridge::takeWidgetActions`).
    fn take_widget_actions(&self, vault_id: &str) -> Vec<Value>;

    /// Puts failed quick-add actions back into the persisted queue
    /// (`AndroidBridge::requeueWidgetActions`).
    fn requeue_widget_actions(&self, failed: Vec<Value>);

    /// Publishes `snapshot` to the OS widgets (`AndroidBridge::updateWidgets`); returns the count
    /// of placed widgets.
    fn update_widgets(&self, snapshot: Object) -> i32;

    /// Re-sends upcoming reminders after quick add wrote a note directly
    /// (`WorkspaceReminders::resendUpcoming`).
    fn resend_upcoming_reminders(&self);

    /// Shows a toast notification (`kind`: `"success"` or `"error"`).
    fn toast(&self, message: &str, kind: &str);
}

#[derive(Debug)]
struct FixedVaultClock;

impl VaultClock for FixedVaultClock {
    fn now_ms(&self) -> i64 {
        1_793_109_900_000
    }
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
    }
}

/// In-memory [`WidgetHost`] for testing [`crate::WidgetPublisher`].
#[derive(Debug)]
pub struct FakeWidgetHost {
    done_target: RefCell<String>,
    language: RefCell<String>,
    hides_widgets: Cell<bool>,
    reminders_enabled: Cell<bool>,
    now: RefCell<Now>,
    vault_name: RefCell<String>,
    favorites: RefCell<Vec<PageRef>>,
    recent: RefCell<Vec<PageRef>>,
    vault: RefCell<Option<Vault>>,
    index: RefCell<Option<Rc<RefCell<VaultIndex>>>>,
    fs: MemFs,
    queued_actions: RefCell<Vec<Value>>,
    requeued_actions: RefCell<Vec<Value>>,
    fail_append: Cell<bool>,
    appended_blocks: RefCell<Vec<String>>,
    published_snapshots: RefCell<Vec<Object>>,
    placed_widgets: Cell<i32>,
    resent_count: Cell<usize>,
    toasts: RefCell<Vec<(String, String)>>,
}

impl Default for FakeWidgetHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeWidgetHost {
    pub fn new() -> Self {
        let dt = date(2026, 10, 27).at(14, 5, 0, 0);
        Self {
            done_target: RefCell::new(String::new()),
            language: RefCell::new("pl".to_owned()),
            hides_widgets: Cell::new(false),
            reminders_enabled: Cell::new(true),
            now: RefCell::new(Now::floating(dt)),
            vault_name: RefCell::new("Brulion".to_owned()),
            favorites: RefCell::new(Vec::new()),
            recent: RefCell::new(Vec::new()),
            vault: RefCell::new(None),
            index: RefCell::new(None),
            fs: MemFs::new(),
            queued_actions: RefCell::new(Vec::new()),
            requeued_actions: RefCell::new(Vec::new()),
            fail_append: Cell::new(false),
            appended_blocks: RefCell::new(Vec::new()),
            published_snapshots: RefCell::new(Vec::new()),
            placed_widgets: Cell::new(2),
            resent_count: Cell::new(0),
            toasts: RefCell::new(Vec::new()),
        }
    }

    /// Opens an in-memory vault and index populated with `files` (`(path, content)`).
    pub fn open_vault(&self, root: &str, files: &[(&str, &str)]) {
        assert!(self.fs.mkdir_p(root));
        for &(path, content) in files {
            let full = format!("{root}/{path}");
            assert!(self.fs.write_file(&full, content.as_bytes(), None));
        }
        let mut vault = Vault::new(
            root,
            "/tmp/widget-state",
            Arc::new(self.fs.clone()),
            Arc::new(FixedVaultClock),
        );
        vault.open().expect("fake vault opens");
        let id = vault.id().to_owned();

        let mut idx = VaultIndex::new(DialectConfig::default());
        idx.begin_batch(Links::Now);
        for &(path, content) in files {
            idx.update(path, content);
        }
        idx.end_batch(Links::Now);
        idx.take_changed();

        *self.done_target.borrow_mut() = id;
        *self.vault.borrow_mut() = Some(vault);
        *self.index.borrow_mut() = Some(Rc::new(RefCell::new(idx)));
    }

    pub fn close_vault(&self) {
        self.done_target.borrow_mut().clear();
        *self.vault.borrow_mut() = None;
        *self.index.borrow_mut() = None;
    }

    pub fn set_done_target(&self, id: &str) {
        *self.done_target.borrow_mut() = id.to_owned();
    }

    pub fn set_language(&self, lang: &str) {
        *self.language.borrow_mut() = lang.to_owned();
    }

    pub fn set_hides_widgets(&self, hide: bool) {
        self.hides_widgets.set(hide);
    }

    pub fn set_reminders_enabled(&self, enabled: bool) {
        self.reminders_enabled.set(enabled);
    }

    pub fn set_now(&self, dt: DateTime) {
        *self.now.borrow_mut() = Now::floating(dt);
    }

    pub fn set_favorites(&self, pages: Vec<PageRef>) {
        *self.favorites.borrow_mut() = pages;
    }

    pub fn set_recent(&self, pages: Vec<PageRef>) {
        *self.recent.borrow_mut() = pages;
    }

    pub fn set_queued_actions(&self, actions: Vec<Value>) {
        *self.queued_actions.borrow_mut() = actions;
    }

    pub fn set_fail_append(&self, fail: bool) {
        self.fail_append.set(fail);
    }

    pub fn published_snapshots(&self) -> Vec<Object> {
        self.published_snapshots.borrow().clone()
    }

    pub fn appended_blocks(&self) -> Vec<String> {
        self.appended_blocks.borrow().clone()
    }

    pub fn requeued_actions(&self) -> Vec<Value> {
        self.requeued_actions.borrow().clone()
    }

    pub fn resent_count(&self) -> usize {
        self.resent_count.get()
    }

    pub fn toasts(&self) -> Vec<(String, String)> {
        self.toasts.borrow().clone()
    }
}

impl WidgetHost for FakeWidgetHost {
    fn done_target(&self) -> String {
        self.done_target.borrow().clone()
    }

    fn language(&self) -> String {
        self.language.borrow().clone()
    }

    fn hides_widgets(&self) -> bool {
        self.hides_widgets.get()
    }

    fn reminders_enabled(&self) -> bool {
        self.reminders_enabled.get()
    }

    fn now(&self) -> Now {
        self.now.borrow().clone()
    }

    fn vault_name(&self) -> String {
        self.vault_name.borrow().clone()
    }

    fn favorites(&self) -> Vec<PageRef> {
        self.favorites.borrow().clone()
    }

    fn recent_pages(&self) -> Vec<PageRef> {
        self.recent.borrow().clone()
    }

    fn planning_host(&self) -> Option<Rc<dyn PlanningHost>> {
        let idx = self.index.borrow().as_ref().map(Rc::clone)?;
        let now = self.now.borrow().datetime;
        let host: Rc<dyn PlanningHost> = Rc::new(IndexPlanningHost::new(idx, now));
        Some(host)
    }

    fn with_vault_mut(&self, f: &mut dyn FnMut(&mut Vault)) -> bool {
        let mut slot = self.vault.borrow_mut();
        let Some(vault) = slot.as_mut() else {
            return false;
        };
        f(vault);
        true
    }

    fn append_journal_blocks(&self, block: &str) -> String {
        if self.fail_append.get() {
            return String::new();
        }
        self.appended_blocks.borrow_mut().push(block.to_owned());
        "journals/2026-10-27.md".to_owned()
    }

    fn take_widget_actions(&self, _vault_id: &str) -> Vec<Value> {
        std::mem::take(&mut *self.queued_actions.borrow_mut())
    }

    fn requeue_widget_actions(&self, failed: Vec<Value>) {
        *self.requeued_actions.borrow_mut() = failed;
    }

    fn update_widgets(&self, snapshot: Object) -> i32 {
        self.published_snapshots.borrow_mut().push(snapshot);
        self.placed_widgets.get()
    }

    fn resend_upcoming_reminders(&self) {
        self.resent_count.set(self.resent_count.get() + 1);
    }

    fn toast(&self, message: &str, kind: &str) {
        self.toasts
            .borrow_mut()
            .push((message.to_owned(), kind.to_owned()));
    }
}
