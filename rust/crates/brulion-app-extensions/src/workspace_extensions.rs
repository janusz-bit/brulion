//! Core extension coordinator for the open notebook (`workspaceextensions.{h,cpp}`,
//! `workspaceapp.cpp`; docs/EXTENSIONS.md).
//!
//! Manages the Luau [`Engine`], built-in extensions, notebook extension pages and their
//! device-local approval/trust state, live code loaded by remote clients, commands, views,
//! hooks, questions (`ask`/`choose`/`form`), AI requests & chat partners, countdown timers &
//! native alarms, extension settings, console evaluation, and `brulion.app` state.
//!
//! UI-free (R7): Qt signals become [`ExtensionsEvent`]s drained via
//! [`WorkspaceExtensions::take_events`], `QTimer`s become [`ExtensionTimer`] start/stop events
//! driven via [`WorkspaceExtensions::on_timer`], and AI replies are delivered through
//! [`WorkspaceExtensions::poll_ai`].

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use brulion_ai::{
    Client as AiClient, DoneCallback, ImageLoader, LocalBackend, Partial, PartialCallback, Pending,
    Post, Reply, Request, Settings as AiSettings, Transport, local_model, model_info, request_from,
    text_message,
};
use brulion_dates::{Date, decimal_comma, iso_date, ui_language, ui_locale_or};
use brulion_extensions::appapi::{
    Contribution, InputRule, TagStyle, ViewReplacement, contribution_table, input_rule_table,
    replaceable_views, replaced_route, tag_style_table, theme_layer_table, variant_to_json,
    view_replacement_table,
};
use brulion_extensions::builtin::{builtin_extension, builtin_extensions, builtin_for};
use brulion_extensions::events::{
    ChangeBatch, NoteChange, Origin, TaskState, changed_tasks, task_states,
};
use brulion_extensions::macros::MacroCache;
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions};
use brulion_extensions::pageextension::{
    DiffKind, MAX_APPROVED_CODE, PageExtension, approved_code_store_key, approved_store_key,
    builtin_source_page, code_block_at, code_diff, error_line, is_extension_page,
    new_extension_page, off_store_key, permissions_from, read_page_extension,
};
use brulion_extensions::share::{approve_in_store, approved_code, copy_extension, run_id_of};
use brulion_extensions::text::left;
use brulion_extensions::typecheck::{TypeChecker, TypeProblem};
use brulion_extensions::viewtree::{format_number, parse_number};
use brulion_extensions::{
    CallResult, CommandInfo, Engine, Extension, HookInfo, Host, Limits, QuestionLimits, Status,
    ThemeInfo, TimerSpec, Variant, VariantExt, VariantMap, ViewInfo, vmap, vtext,
};
use brulion_index::VaultIndex;
use brulion_markdown::parse_note;
use brulion_notebook::{PathProblemKind, create_page, delete_path, dialect_config, follow_events};
use brulion_qtjson::{JsonFormat, Object as JsonObject, Value as JsonValue, to_json};
use brulion_reminders::{ScheduledNotification, native_id_for};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use brulion_vault::{ChangeSource, Vault, VaultChange};
use jiff::Timestamp;
use sha1::{Digest, Sha1};

use crate::events::{ExtensionTimer, ExtensionsEvent};
use crate::host::{AiPictureLoader, Clock, NotebookOpener, SystemClock};
use crate::models::{ExtensionConsoleModel, ExtensionFormModel, ExtensionListModel, ExtensionRow};

pub(crate) const CONSOLE_ID: &str = "*console*";
const MAX_APPROVED: usize = 300;
const TIMERS_KEY: &str = "extensions/timers";
const LATE_TIMER_MS: i64 = 24 * 60 * 60 * 1000;
const MAX_SELECTION_CHARS: usize = 200_000;
const MAX_BUTTONS: usize = 64;

/// Callback invoked when `brulion.app.<op>` runs inside Luau.
pub type AppCallHandler =
    Rc<RefCell<dyn FnMut(&str, &str, &VariantMap) -> Result<Variant, String>>>;
/// Callback invoked when `brulion.notify` runs inside Luau:
/// `(extension, extension_title, title, text, page) -> Result<(), String>`.
pub type NotifyCallHandler =
    Rc<RefCell<dyn FnMut(&str, &str, &str, &str, &str) -> Result<(), String>>>;
/// Callback invoked to show a desktop/OS notification when a timer ends without a native alarm.
pub type NotifierFn = Rc<RefCell<dyn FnMut(&str, &str)>>;
/// Callback invoked to arm a platform alarm for a timer; returns `true` if armed natively.
pub type TimerArmFn = Rc<RefCell<dyn FnMut(&ScheduledNotification) -> bool>>;
/// Callback invoked to cancel a previously armed platform alarm by notification id.
pub type TimerCancelFn = Rc<RefCell<dyn FnMut(&str)>>;

#[derive(Debug, Clone)]
pub(crate) struct PageEntry {
    pub(crate) page: PageExtension,
    pub(crate) builtin: String,
    pub(crate) run_id: String,
    pub(crate) state: String,
    pub(crate) message: String,
    pub(crate) error_line: Option<usize>,
    pub(crate) types: Vec<TypeProblem>,
    pub(crate) typed_hash: String,
}

#[derive(Debug, Clone)]
pub(crate) struct LiveEntry {
    pub(crate) source: String,
    pub(crate) permissions: Vec<String>,
    pub(crate) title: String,
    pub(crate) who: String,
    pub(crate) error: String,
    pub(crate) error_line: Option<usize>,
}

#[derive(Debug, Clone)]
struct EditorSave {
    text_hash: [u8; 20],
    base_hash: String,
}

#[derive(Debug, Clone, Default)]
struct Changing {
    origin: Origin,
    by: String,
    depth: i64,
    existed: bool,
    tasks_known: bool,
    tasks: Vec<TaskState>,
}

#[derive(Debug, Clone, Default)]
struct CallContext {
    extension: String,
    view: String,
    chat: String,
    from_action: bool,
    console: bool,
    toast: bool,
    hook: bool,
    hook_id: i64,
    hook_event: String,
    depth: i64,
}

#[derive(Debug, Clone)]
struct WaitingQuestion {
    call: i64,
    chat: String,
    request: VariantMap,
}

#[derive(Debug, Clone)]
struct RunningTimer {
    spec: TimerSpec,
    remaining: i64,
    end_ms: i64,
    native: bool,
}

#[derive(Debug, Clone, Default)]
struct ResultButton {
    extension: String,
    view: String,
    action: String,
    command: String,
    page: String,
    args: VariantMap,
}

#[derive(Debug, Clone)]
struct DeferredHook {
    event: String,
    arg: VariantMap,
    only_extension: String,
}

#[derive(Debug, Clone)]
struct WrittenChange {
    path: String,
    extension: String,
    depth: i64,
    existed: bool,
    tasks_known: bool,
    prev_tasks: Vec<TaskState>,
}

/// Shared interior state bridged between `NotebookHost` synchronous callbacks and
/// [`WorkspaceExtensions`] so callbacks never re-entrantly borrow `WorkspaceExtensions`.
struct HostBridge {
    logs: Vec<(String, String)>,
    print_capture: Option<Vec<String>>,
    statuses: Vec<(String, String)>,
    status_chat: String,
    timer_ops: Vec<(String, TimerSpec)>,
    setting_changes: Vec<String>,
    app_changed: bool,
    written: Vec<WrittenChange>,
    running_depth: i64,
    listen_tasks: bool,
    approved: HashSet<String>,
    off: HashSet<String>,
    page_run_ids: HashMap<String, String>,
    titles: HashMap<String, String>,
    live_owners: HashMap<String, String>,
    ai_settings: AiSettings,
    local_ai: Option<Rc<dyn LocalBackend>>,
    app_handler: Option<AppCallHandler>,
    notify_handler: Option<NotifyCallHandler>,
}

impl Default for HostBridge {
    fn default() -> Self {
        Self {
            logs: Vec::new(),
            print_capture: None,
            statuses: Vec::new(),
            status_chat: String::new(),
            timer_ops: Vec::new(),
            setting_changes: Vec::new(),
            app_changed: false,
            written: Vec::new(),
            running_depth: 0,
            listen_tasks: false,
            approved: HashSet::new(),
            off: HashSet::new(),
            page_run_ids: HashMap::new(),
            titles: HashMap::new(),
            live_owners: HashMap::new(),
            ai_settings: AiSettings::default(),
            local_ai: None,
            app_handler: None,
            notify_handler: None,
        }
    }
}

#[derive(Debug)]
enum AiInboxItem {
    CallReply {
        generation: u64,
        call: i64,
        reply: Reply,
    },
    TestReply {
        generation: u64,
        reply: Reply,
    },
    Partial {
        generation: u64,
        chat: String,
        text: String,
        thoughts: String,
    },
}

/// A simple `io::FileEntry`-like pair passed to [`WorkspaceExtensions::macro_texts`] for export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFile {
    pub path: String,
    pub data: Vec<u8>,
}

/// Manages all extensions, Luau execution, macros, timers, hooks, AI chat partners, and live
/// code for an open notebook (`WorkspaceExtensions`).
pub struct WorkspaceExtensions {
    pub(crate) clock: Rc<dyn Clock>,
    pub(crate) vault: Option<Rc<RefCell<Vault>>>,
    pub(crate) index: Option<Rc<RefCell<VaultIndex>>>,
    pub(crate) engine: Option<Engine>,
    host: Option<Rc<RefCell<NotebookHost>>>,
    bridge: Rc<RefCell<HostBridge>>,

    pub(crate) language: String,
    pub(crate) enabled: Vec<String>,
    limits: Limits,
    type_checker: Option<Rc<dyn TypeChecker>>,
    notebook_opener: Option<Rc<dyn NotebookOpener>>,
    ai_pictures: Option<Rc<dyn AiPictureLoader>>,

    notifier: Option<NotifierFn>,
    timer_arm: Option<TimerArmFn>,
    timer_cancel: Option<TimerCancelFn>,

    list: ExtensionListModel,
    pub(crate) console: ExtensionConsoleModel,
    fields: ExtensionFormModel,

    pub(crate) pages: HashMap<String, PageEntry>,
    pub(crate) live: HashMap<String, LiveEntry>,
    scanned: bool,
    opened: bool,
    day: Date,
    pending_paths: Vec<String>,
    editor_saves: HashMap<String, EditorSave>,

    approved: HashSet<String>,
    approved_order: Vec<String>,
    off: HashSet<String>,

    pub(crate) loaded_keys: HashMap<String, String>,
    last_good: HashMap<String, Extension>,
    pub(crate) load_errors: HashMap<String, String>,
    hook_failures: HashMap<i64, i32>,

    batch: ChangeBatch,
    changing: HashMap<String, Changing>,
    running_depth: i64,
    deferred_hooks: Vec<DeferredHook>,
    open_hooks_pending: bool,

    current: CallContext,
    calls: HashMap<i64, CallContext>,
    reconcile_pending: bool,

    question_call: i64,
    question_kind: String,
    question_title: String,
    question_options: Vec<String>,
    question_chat: String,
    question_request: VariantMap,
    question_serial: i64,
    waiting_questions: Vec<WaitingQuestion>,
    chat_question_serial: i64,

    ai_client: AiClient,
    ai_settings: AiSettings,
    local_ai: Option<Rc<dyn LocalBackend>>,
    ai_inbox: Arc<Mutex<Vec<AiInboxItem>>>,
    ai_requests: HashMap<i64, Pending>,
    ai_pending: usize,
    generation: u64,

    timers: HashMap<String, RunningTimer>,
    late_timers: Vec<(String, TimerSpec)>,
    rest_total: i64,
    rest_remaining: i64,
    rest_label: String,
    rest_timer_active: bool,

    settings_for: HashMap<String, VariantMap>,
    flashcards_due: i64,

    selection_path: String,
    selection: String,

    buttons: HashMap<i64, ResultButton>,
    last_button: i64,

    // App / route state (`workspaceapp.cpp`)
    app_revision: i64,
    app_change_pending: bool,
    shown_replacements: Vec<Variant>,
    last_route: VariantMap,
    route_event: VariantMap,

    // Macros state (`workspacemacros.cpp`)
    pub(crate) macros: MacroCache,
    pub(crate) macro_names: HashSet<String>,
    pub(crate) macro_signature: String,
    pub(crate) macro_spent_ms: HashMap<String, i64>,
    pub(crate) macro_timer_active: bool,
    pub(crate) macros_changed_timer_active: bool,

    revision: i64,
    pub(crate) events: Vec<ExtensionsEvent>,
}

impl std::fmt::Debug for WorkspaceExtensions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceExtensions")
            .field("attached", &self.vault.is_some())
            .field("language", &self.language)
            .field("enabled", &self.enabled)
            .field("pages", &self.pages.len())
            .field("live", &self.live.len())
            .field("revision", &self.revision)
            .field("app_revision", &self.app_revision)
            .field("flashcards_due", &self.flashcards_due)
            .finish_non_exhaustive()
    }
}

impl Default for WorkspaceExtensions {
    fn default() -> Self {
        Self::new(Rc::new(SystemClock::new()))
    }
}

impl WorkspaceExtensions {
    pub fn new(clock: Rc<dyn Clock>) -> Self {
        let day = clock.now().date();
        let immediate_post: Post = Rc::new(|task| task());
        let mut fields = ExtensionFormModel::new();
        fields.set_comma(true);
        Self {
            clock,
            vault: None,
            index: None,
            engine: None,
            host: None,
            bridge: Rc::new(RefCell::new(HostBridge::default())),
            language: "pl".into(),
            enabled: Vec::new(),
            limits: Limits::default(),
            type_checker: None,
            notebook_opener: None,
            ai_pictures: None,
            notifier: None,
            timer_arm: None,
            timer_cancel: None,
            list: ExtensionListModel::new(),
            console: ExtensionConsoleModel::new(),
            fields,
            pages: HashMap::new(),
            live: HashMap::new(),
            scanned: false,
            opened: false,
            day,
            pending_paths: Vec::new(),
            editor_saves: HashMap::new(),
            approved: HashSet::new(),
            approved_order: Vec::new(),
            off: HashSet::new(),
            loaded_keys: HashMap::new(),
            last_good: HashMap::new(),
            load_errors: HashMap::new(),
            hook_failures: HashMap::new(),
            batch: ChangeBatch::default(),
            changing: HashMap::new(),
            running_depth: 0,
            deferred_hooks: Vec::new(),
            open_hooks_pending: false,
            current: CallContext::default(),
            calls: HashMap::new(),
            reconcile_pending: false,
            question_call: 0,
            question_kind: String::new(),
            question_title: String::new(),
            question_options: Vec::new(),
            question_chat: String::new(),
            question_request: VariantMap::new(),
            question_serial: 0,
            waiting_questions: Vec::new(),
            chat_question_serial: 0,
            ai_client: AiClient::new(Transport::None, immediate_post),
            ai_settings: AiSettings::default(),
            local_ai: None,
            ai_inbox: Arc::new(Mutex::new(Vec::new())),
            ai_requests: HashMap::new(),
            ai_pending: 0,
            generation: 0,
            timers: HashMap::new(),
            late_timers: Vec::new(),
            rest_total: 0,
            rest_remaining: 0,
            rest_label: String::new(),
            rest_timer_active: false,
            settings_for: HashMap::new(),
            flashcards_due: 0,
            selection_path: String::new(),
            selection: String::new(),
            buttons: HashMap::new(),
            last_button: 0,
            app_revision: 0,
            app_change_pending: false,
            shown_replacements: Vec::new(),
            last_route: VariantMap::new(),
            route_event: VariantMap::new(),
            macros: MacroCache::default(),
            macro_names: HashSet::new(),
            macro_signature: String::new(),
            macro_spent_ms: HashMap::new(),
            macro_timer_active: false,
            macros_changed_timer_active: false,
            revision: 0,
            events: Vec::new(),
        }
    }

    // ---- configuration & dependencies -----------------------------------------------------------

    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
        if let Some(engine) = &self.engine {
            engine.set_limits(limits);
        }
    }

    pub fn set_type_checker(&mut self, checker: Option<Rc<dyn TypeChecker>>) {
        self.type_checker = checker;
    }

    pub fn set_notebook_opener(&mut self, opener: Option<Rc<dyn NotebookOpener>>) {
        self.notebook_opener = opener;
    }

    pub fn set_ai_client(&mut self, transport: Transport, post: Post) {
        let mut client = AiClient::new(transport, post);
        client.set_local(self.local_ai.clone());
        self.ai_client = client;
    }

    pub fn set_ai_settings(&mut self, settings: AiSettings) {
        self.ai_settings = settings.clone();
        self.bridge.borrow_mut().ai_settings = settings;
    }

    pub fn set_local_ai(&mut self, backend: Option<Rc<dyn LocalBackend>>) {
        self.local_ai = backend.clone();
        self.ai_client.set_local(backend.clone());
        self.bridge.borrow_mut().local_ai = backend;
    }

    pub fn set_ai_pictures(&mut self, loader: Option<Rc<dyn AiPictureLoader>>) {
        self.ai_pictures = loader;
    }

    pub fn set_app_handler(&mut self, handler: Option<AppCallHandler>) {
        self.bridge.borrow_mut().app_handler = handler;
    }

    pub fn set_notify_handler(&mut self, handler: Option<NotifyCallHandler>) {
        self.bridge.borrow_mut().notify_handler = handler;
    }

    pub fn set_notifier(&mut self, notifier: Option<NotifierFn>) {
        self.notifier = notifier;
    }

    pub fn set_timer_alarms(&mut self, arm: Option<TimerArmFn>, cancel: Option<TimerCancelFn>) {
        self.timer_arm = arm;
        self.timer_cancel = cancel;
    }

    // ---- accessors ------------------------------------------------------------------------------

    pub fn list(&self) -> &ExtensionListModel {
        &self.list
    }

    pub fn list_mut(&mut self) -> &mut ExtensionListModel {
        &mut self.list
    }

    pub fn console(&self) -> &ExtensionConsoleModel {
        &self.console
    }

    pub fn console_mut(&mut self) -> &mut ExtensionConsoleModel {
        &mut self.console
    }

    pub fn form(&self) -> &ExtensionFormModel {
        &self.fields
    }

    pub fn form_mut(&mut self) -> &mut ExtensionFormModel {
        &mut self.fields
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn enabled(&self) -> &[String] {
        &self.enabled
    }

    pub fn flashcards_enabled(&self) -> bool {
        self.enabled.iter().any(|id| id == "fiszki")
    }

    pub fn habits_enabled(&self) -> bool {
        self.enabled.iter().any(|id| id == "nawyki")
    }

    pub fn gym_enabled(&self) -> bool {
        self.enabled.iter().any(|id| id == "silownia")
    }

    pub fn flashcards_due(&self) -> i64 {
        self.flashcards_due
    }

    pub fn revision(&self) -> i64 {
        self.revision
    }

    pub fn app_revision(&self) -> i64 {
        self.app_revision
    }

    pub fn ai_pending(&self) -> usize {
        self.ai_pending
    }

    pub fn is_waiting(&self) -> bool {
        !self.question_kind.is_empty()
    }

    pub fn question_kind(&self) -> &str {
        &self.question_kind
    }

    pub fn question_title(&self) -> &str {
        &self.question_title
    }

    pub fn question_options(&self) -> &[String] {
        &self.question_options
    }

    pub fn question_serial(&self) -> i64 {
        self.question_serial
    }

    pub fn chat_question_serial(&self) -> i64 {
        self.chat_question_serial
    }

    pub fn rest_total(&self) -> i64 {
        self.rest_total
    }

    pub fn rest_remaining(&self) -> i64 {
        self.rest_remaining
    }

    pub fn rest_label(&self) -> &str {
        &self.rest_label
    }

    pub fn rest_running(&self) -> bool {
        self.rest_remaining > 0
    }

    pub fn rest_text(&self) -> String {
        format!(
            "{}:{:02}",
            self.rest_remaining / 60,
            self.rest_remaining % 60
        )
    }

    pub fn is_attached(&self) -> bool {
        self.vault.is_some()
    }

    /// Attached vault index handle (used by [`crate::ExtensionViewModel`] for links and pictures).
    pub fn index_rc(&self) -> Option<Rc<RefCell<VaultIndex>>> {
        self.index.clone()
    }

    pub fn is_engine_running(&self) -> bool {
        self.engine.as_ref().is_some_and(Engine::is_running)
    }

    pub fn today(&self) -> Date {
        self.clock.now().date()
    }

    /// Read a file from the attached vault (helper used by `AppScripting::activate` for `"share"`).
    pub fn read_vault_file(&self, path: &str) -> String {
        self.vault
            .as_ref()
            .and_then(|v| v.borrow_mut().read_text(path))
            .unwrap_or_default()
    }

    /// Drain emitted events.
    pub fn take_events(&mut self) -> Vec<ExtensionsEvent> {
        std::mem::take(&mut self.events)
    }

    /// Drop cached bundled data files (e.g. when the app goes to background).
    pub fn drop_data(&self) {
        if let Some(engine) = &self.engine {
            engine.drop_data();
        }
    }

    // ---- attach / detach / timers ---------------------------------------------------------------

    pub fn attach(&mut self, vault: Rc<RefCell<Vault>>, index: Rc<RefCell<VaultIndex>>) {
        self.vault = Some(vault);
        self.index = Some(index);
        self.pages.clear();
        self.scanned = false;
        self.opened = false;
        self.day = self.today();
        self.start_timer(ExtensionTimer::DayCheck, 10_000, true);
        self.load_trust();
        self.load_timers();
        self.reload();
    }

    pub fn detach(&mut self) {
        self.waiting_questions.clear();
        self.cancel_question();
        for timer in [
            ExtensionTimer::ChangeFlush,
            ExtensionTimer::ProcessPages,
            ExtensionTimer::FlashcardsDue,
            ExtensionTimer::FlashcardsDueClock,
            ExtensionTimer::MacroRun,
            ExtensionTimer::MacrosChanged,
            ExtensionTimer::DayCheck,
            ExtensionTimer::RouteHooks,
            ExtensionTimer::DeferredHooks,
        ] {
            self.stop_timer_event(timer);
        }
        if self.flashcards_due != 0 {
            self.flashcards_due = 0;
            self.events.push(ExtensionsEvent::FlashcardsDueChanged);
        }
        self.engine = None;
        self.host = None;
        self.live.clear();
        self.schedule_app_changed();
        self.vault = None;
        self.index = None;
        self.pages.clear();
        self.scanned = false;
        self.pending_paths.clear();
        self.calls.clear();
        self.stop_ai_requests();
        self.question_call = 0;
        self.generation += 1;
        self.approved.clear();
        self.approved_order.clear();
        self.off.clear();
        self.editor_saves.clear();
        self.loaded_keys.clear();
        self.last_good.clear();
        self.load_errors.clear();
        self.hook_failures.clear();
        self.macros.clear();
        self.macro_timer_active = false;
        self.macros_changed_timer_active = false;
        self.batch.clear();
        self.changing.clear();
        self.deferred_hooks.clear();
        self.open_hooks_pending = false;
        self.opened = false;
        self.clear_selection();
        self.late_timers.clear();
        if !self.timers.is_empty() {
            self.timers.clear();
            self.rest_timer_active = false;
            self.stop_timer_event(ExtensionTimer::RestTick);
            self.rest_remaining = 0;
            self.events.push(ExtensionsEvent::RestChanged);
            self.events.push(ExtensionsEvent::TimersChanged);
        }
        self.sync_bridge_metadata();
        self.refresh_list();
        self.events.push(ExtensionsEvent::CommandsChanged);
        self.bump_revision();
    }

    /// Drive a host timer callback (R7).
    pub fn on_timer(&mut self, timer: ExtensionTimer) {
        match timer {
            ExtensionTimer::ChangeFlush => self.flush_changed(),
            ExtensionTimer::ProcessPages => self.process_pages(),
            ExtensionTimer::RestTick => self.tick_rest(),
            ExtensionTimer::DayCheck => self.check_day(),
            ExtensionTimer::MacroRun => {
                self.macro_timer_active = false;
                self.run_macros();
            }
            ExtensionTimer::MacrosChanged => {
                self.macros_changed_timer_active = false;
                self.events.push(ExtensionsEvent::MacrosChanged);
            }
            ExtensionTimer::AppChanged => {
                self.flush_app_changed();
            }
            ExtensionTimer::RouteHooks => {
                self.run_route_hooks();
            }
            ExtensionTimer::FlashcardsDue | ExtensionTimer::FlashcardsDueClock => {
                self.refresh_flashcards_due();
            }
            ExtensionTimer::DeferredHooks => {
                self.flush_deferred_hooks();
            }
        }
    }

    /// Notify that `VaultIndex` changed (equivalent to Qt's `VaultIndex::changed` connection).
    pub fn on_index_changed(&mut self) {
        self.events.push(ExtensionsEvent::Changed);
        self.start_timer(ExtensionTimer::FlashcardsDue, 1500, false);
    }

    pub fn set_language(&mut self, language: &str) {
        let lang = ui_language(language).to_string();
        if lang == self.language {
            return;
        }
        self.language = lang.clone();
        self.fields.set_comma(decimal_comma(ui_locale_or(&lang)));
        self.reload();
    }

    pub fn set_enabled(&mut self, ids: Vec<String>) {
        if ids == self.enabled {
            return;
        }
        self.enabled = ids;
        self.events.push(ExtensionsEvent::EnabledChanged);
        self.reconcile();
        self.start_timer(ExtensionTimer::FlashcardsDue, 1500, false);
    }

    pub fn set_flashcard_settings(&mut self, settings: VariantMap) {
        if self.settings_for.get("fiszki") == Some(&settings) {
            return;
        }
        self.settings_for.insert("fiszki".into(), settings);
        self.events.push(ExtensionsEvent::Changed);
        self.start_timer(ExtensionTimer::FlashcardsDue, 1500, false);
    }

    pub fn refresh_flashcards_due(&mut self) {
        self.stop_timer_event(ExtensionTimer::FlashcardsDue);
        let mut due = 0i64;
        if self.engine.is_some() && self.flashcards_enabled() {
            if self.is_engine_running() || self.is_waiting() {
                self.start_timer(ExtensionTimer::FlashcardsDue, 1500, false);
                return;
            }
            let mut ctx = VariantMap::new();
            ctx.insert("page".into(), vtext(""));
            ctx.insert("selection".into(), vtext(""));
            ctx.insert(
                "args".into(),
                Variant::Map(self.with_settings("fiszki", &VariantMap::new())),
            );
            let r = self.call_engine(|e| e.run_command("fiszki", "count", &ctx));
            if r.ok() {
                let n = r.value.to_map();
                due = n.get("due").map(VariantExt::to_i64).unwrap_or(0)
                    + n.get("new").map(VariantExt::to_i64).unwrap_or(0);
            } else if r.status != Status::NotFound {
                log::warn!("flashcards' count: {}", first_line(&r.error));
            }
        }
        if self.flashcards_enabled() && self.engine.is_some() {
            self.start_timer(ExtensionTimer::FlashcardsDueClock, 300_000, true);
        } else {
            self.stop_timer_event(ExtensionTimer::FlashcardsDueClock);
        }
        if due != self.flashcards_due {
            self.flashcards_due = due;
            self.events.push(ExtensionsEvent::FlashcardsDueChanged);
        }
    }

    pub fn reload(&mut self) {
        if !self.waiting_questions.is_empty() {
            self.waiting_questions.clear();
            self.chat_question_serial += 1;
            self.events.push(ExtensionsEvent::ChatQuestionsChanged);
        }
        self.cancel_question();
        let chats: Vec<String> = self
            .calls
            .values()
            .filter(|c| !c.chat.is_empty())
            .map(|c| c.chat.clone())
            .collect();
        self.engine = None;
        self.host = None;
        self.calls.clear();
        self.stop_ai_requests();
        for chat in chats {
            self.events.push(ExtensionsEvent::ChatFailed {
                chat,
                error: tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "The AI assistant was loaded again meanwhile: try again."
                ),
            });
        }
        self.question_call = 0;
        self.generation += 1;
        self.loaded_keys.clear();
        self.load_errors.clear();
        self.hook_failures.clear();
        self.schedule_app_changed();
        self.reconcile();
        if self.engine.is_none() {
            self.events.push(ExtensionsEvent::CommandsChanged);
            self.events.push(ExtensionsEvent::Changed);
        }
    }

    pub fn reload_all(&mut self) {
        self.reload();
        self.console.append(
            "info",
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "Extensions loaded again."
            ),
            "",
        );
    }

    // ---- engine setup & bridge ------------------------------------------------------------------

    fn sync_bridge_metadata(&self) {
        let mut b = self.bridge.borrow_mut();
        b.approved = self.approved.clone();
        b.off = self.off.clone();
        b.page_run_ids = self
            .pages
            .iter()
            .map(|(p, e)| (p.clone(), e.run_id.clone()))
            .collect();
        b.titles.clear();
        b.titles.insert(
            CONSOLE_ID.into(),
            tr!("brulion::shell::WorkspaceExtensions", "Luau console"),
        );
        for builtin in builtin_extensions() {
            let t = if self.language == "pl" {
                builtin.title_pl
            } else {
                builtin.title_en
            };
            b.titles.insert(builtin.extension.id, t.to_string());
        }
        for e in self.pages.values() {
            if e.state != "duplicate" {
                b.titles.insert(e.run_id.clone(), e.page.title.clone());
            }
        }
        b.live_owners.clear();
        for (id, l) in &self.live {
            if !l.title.is_empty() {
                b.titles.insert(id.clone(), l.title.clone());
            }
            b.live_owners.insert(id.clone(), l.who.clone());
        }
        b.running_depth = self.running_depth;
        b.listen_tasks = self
            .engine
            .as_ref()
            .is_some_and(|e| !e.hooks("task").is_empty());
    }

    fn ensure_engine(&mut self) -> bool {
        if self.engine.is_some() {
            return true;
        }
        let (Some(vault), Some(index)) = (self.vault.clone(), self.index.clone()) else {
            return false;
        };
        self.sync_bridge_metadata();

        let clock = self.clock.clone();
        let bridge_mod = self.bridge.clone();
        let options = HostOptions {
            now: Some(Rc::new(move || clock.now())),
            language: self.language.clone(),
            ui_language: self.language.clone(),
            update_index: false,
            max_blocks: 20_000,
            dry_run: false,
            module_allowed: Some(Rc::new(move |path: &str, hash: &str| {
                let b = bridge_mod.borrow();
                if !b.approved.contains(hash) {
                    return "waits for approval on this device (Settings → Extensions, or Run on its page)".into();
                }
                let norm = paths::normalize(path);
                if let Some(run_id) = b.page_run_ids.get(&norm)
                    && b.off.contains(run_id)
                {
                    return "is switched off on this device".into();
                }
                String::new()
            })),
            type_checker: self.type_checker.clone(),
        };

        let mut host = NotebookHost::new(vault.clone(), index.clone(), options);

        // on_extension_timer
        let bridge_timer = self.bridge.clone();
        host.on_extension_timer = Some(Box::new(move |ext: &str, spec: &TimerSpec| {
            bridge_timer
                .borrow_mut()
                .timer_ops
                .push((ext.to_string(), spec.clone()));
        }));

        // on_setting_changed
        let bridge_setting = self.bridge.clone();
        host.on_setting_changed = Some(Box::new(move |ext: &str| {
            bridge_setting
                .borrow_mut()
                .setting_changes
                .push(ext.to_string());
        }));

        // on_app
        let bridge_app = self.bridge.clone();
        host.on_app = Some(Box::new(
            move |ext: &str, op: &str, args: &VariantMap| -> Result<Variant, String> {
                let handler = bridge_app.borrow().app_handler.clone();
                let Some(handler) = handler else {
                    return Err("the app is not here".into());
                };
                let mut f = handler.borrow_mut();
                f(ext, op, args)
            },
        ));

        // on_app_changed
        let bridge_app_changed = self.bridge.clone();
        host.on_app_changed = Some(Box::new(move |_ext: &str| {
            bridge_app_changed.borrow_mut().app_changed = true;
        }));

        // on_notify
        let bridge_notify = self.bridge.clone();
        host.on_notify = Some(Box::new(
            move |ext: &str, spec: &brulion_extensions::NotifySpec| -> Result<(), String> {
                let (handler, ext_title) = {
                    let b = bridge_notify.borrow();
                    (
                        b.notify_handler.clone(),
                        b.titles
                            .get(ext)
                            .cloned()
                            .unwrap_or_else(|| ext.to_string()),
                    )
                };
                let Some(handler) = handler else {
                    return Err("not available here".into());
                };
                let mut f = handler.borrow_mut();
                f(ext, &ext_title, &spec.title, &spec.text, &spec.page)
            },
        ));

        // on_log
        let bridge_log = self.bridge.clone();
        host.on_log = Some(Box::new(move |ext: &str, text: &str| {
            let mut b = bridge_log.borrow_mut();
            if let Some(captured) = &mut b.print_capture
                && captured.len() < 1000
            {
                captured.push(text.to_string());
            }
            log::info!("extension {ext}: {text}");
            b.logs.push((ext.to_string(), text.to_string()));
        }));

        // on_ai_model
        let bridge_ai = self.bridge.clone();
        host.on_ai_model = Some(Box::new(move || -> VariantMap {
            let b = bridge_ai.borrow();
            if b.ai_settings.provider != "local" {
                return model_info(&b.ai_settings, None, 0);
            }
            let model = if let Some(local) = &b.local_ai {
                local.model(&b.ai_settings.model)
            } else {
                local_model(&b.ai_settings.model).cloned()
            };
            let ctx_tokens = match (&model, &b.local_ai) {
                (Some(m), Some(local)) => local.context_tokens(m),
                _ => 0,
            };
            model_info(&b.ai_settings, model.as_ref(), ctx_tokens)
        }));

        // on_status
        let bridge_status = self.bridge.clone();
        host.on_status = Some(Box::new(move |_ext: &str, text: &str| {
            let mut b = bridge_status.borrow_mut();
            if !b.status_chat.is_empty() {
                let chat = b.status_chat.clone();
                b.statuses.push((chat, text.to_string()));
            }
        }));

        // on_written: snapshot old index state, sync Vault -> VaultIndex immediately so later
        // reads in the same Luau call see the write, and record the extension write for hooks!
        let bridge_written = self.bridge.clone();
        let vault_w = vault.clone();
        let index_w = index.clone();
        host.on_written = Some(Box::new(move |ext: &str, path: &str| {
            let norm = paths::normalize(path);
            let (depth, listen_tasks) = {
                let b = bridge_written.borrow();
                (b.running_depth + 1, b.listen_tasks)
            };
            let (existed, tasks_known, prev_tasks) = {
                let idx = index_w.borrow();
                if let Some(note) = idx.note(&norm) {
                    if listen_tasks {
                        let content = idx.content(&norm).unwrap_or_default();
                        (true, true, task_states(note, &content))
                    } else {
                        (true, false, Vec::new())
                    }
                } else {
                    (false, false, Vec::new())
                }
            };
            // Sync vault events into index right away (preserves C++ immediate update).
            {
                let mut v = vault_w.borrow_mut();
                let mut idx = index_w.borrow_mut();
                let events = v.take_events();
                if events.is_empty() {
                    if let Some(content) = v.read_text(&norm) {
                        idx.update(&norm, &content);
                    }
                } else {
                    let _ = follow_events(&mut v, &mut idx, events);
                }
            }
            bridge_written.borrow_mut().written.push(WrittenChange {
                path: norm,
                extension: ext.to_string(),
                depth,
                existed,
                tasks_known,
                prev_tasks,
            });
        }));

        let host_rc = Rc::new(RefCell::new(host));
        let host_dyn: Rc<RefCell<dyn Host>> = Rc::clone(&host_rc) as Rc<RefCell<dyn Host>>;
        let engine = Engine::new();
        if let Err(err) = engine.start(host_dyn, self.limits) {
            log::warn!("extensions: {err}");
            return false;
        }
        self.host = Some(host_rc);
        self.engine = Some(engine);
        self.loaded_keys.clear();
        self.hook_failures.clear();
        true
    }

    fn call_engine<R>(&mut self, f: impl FnOnce(&Engine) -> R) -> R {
        self.sync_bridge_metadata();
        let result = {
            let engine = self.engine.as_ref().expect("engine started");
            f(engine)
        };
        self.drain_bridge();
        result
    }

    /// Process side effects queued by `NotebookHost` callbacks during an `Engine` call.
    pub(crate) fn drain_bridge(&mut self) {
        let (logs, statuses, timer_ops, setting_changes, app_changed, written) = {
            let mut b = self.bridge.borrow_mut();
            (
                std::mem::take(&mut b.logs),
                std::mem::take(&mut b.statuses),
                std::mem::take(&mut b.timer_ops),
                std::mem::take(&mut b.setting_changes),
                std::mem::replace(&mut b.app_changed, false),
                std::mem::take(&mut b.written),
            )
        };

        for (ext, text) in logs {
            let source = if ext == CONSOLE_ID {
                String::new()
            } else {
                self.title(&ext)
            };
            self.console.append("print", text, source);
        }
        for (chat, text) in statuses {
            self.events.push(ExtensionsEvent::ChatStatus { chat, text });
        }
        for (ext, spec) in timer_ops {
            if spec.seconds > 0 {
                self.start_timer_for(&ext, spec);
            } else {
                self.stop_timer(&ext);
            }
        }
        for ext in setting_changes {
            if !self.macros.extension_changed(&ext).is_empty() {
                self.schedule_macros();
            }
        }
        if app_changed {
            self.schedule_app_changed();
        }
        if !written.is_empty() {
            self.process_written(written);
        }
    }

    fn process_written(&mut self, written: Vec<WrittenChange>) {
        let mut changed_paths: Vec<String> = Vec::new();
        for w in written {
            if !changed_paths.contains(&w.path) {
                changed_paths.push(w.path.clone());
            }
            self.changing.entry(w.path).or_insert(Changing {
                origin: Origin::Extension,
                by: w.extension,
                depth: w.depth,
                existed: w.existed,
                tasks_known: w.tasks_known,
                tasks: w.prev_tasks,
            });
        }
        self.notes_changed(&changed_paths);
        self.on_index_changed();
    }

    // ---- trust & device state -------------------------------------------------------------------

    fn is_approved(&self, hash: &str) -> bool {
        self.approved.contains(hash)
    }

    fn load_trust(&mut self) {
        self.approved.clear();
        self.approved_order.clear();
        self.off.clear();
        let Some(vault) = &self.vault else { return };
        let v = vault.borrow();
        let store = v.store_ref();
        if let JsonValue::Array(items) = store.get(approved_store_key()) {
            for item in &items {
                let hash = item.to_qstring();
                if hash.len() == 64 && !self.approved.contains(&hash) {
                    self.approved.insert(hash.clone());
                    self.approved_order.push(hash);
                }
            }
        }
        if let JsonValue::Array(items) = store.get(off_store_key()) {
            for item in &items {
                let id = item.to_qstring();
                if !id.is_empty() {
                    self.off.insert(id);
                }
            }
        }
        self.sync_bridge_metadata();
    }

    fn store_trust(&mut self) {
        let Some(vault) = &self.vault else { return };
        let mut v = vault.borrow_mut();
        let store = v.store();
        let approved_json = JsonValue::Array(
            self.approved_order
                .iter()
                .map(|s| JsonValue::from(s.as_str()))
                .collect(),
        );
        store.set(approved_store_key(), approved_json);
        let mut off_list: Vec<String> = self.off.iter().cloned().collect();
        off_list.sort();
        let off_json = JsonValue::Array(
            off_list
                .iter()
                .map(|s| JsonValue::from(s.as_str()))
                .collect(),
        );
        store.set(off_store_key(), off_json);
    }

    fn add_approved(&mut self, hash: &str) {
        if hash.is_empty() {
            return;
        }
        self.approved_order.retain(|h| h != hash);
        self.approved_order.push(hash.to_string());
        self.approved.insert(hash.to_string());
        while self.approved_order.len() > MAX_APPROVED {
            let old = self.approved_order.remove(0);
            self.approved.remove(&old);
        }
        self.store_trust();
        self.sync_bridge_metadata();
    }

    fn remember_approved(&mut self, entry: &PageEntry) {
        let Some(vault) = &self.vault else { return };
        let mut v = vault.borrow_mut();
        let store = v.store();
        let mut code = JsonObject::new();
        code.insert("hash", entry.page.hash.as_str());
        code.insert(
            "permissions",
            JsonValue::Array(
                entry
                    .page
                    .permissions
                    .iter()
                    .map(|p| JsonValue::from(p.as_str()))
                    .collect(),
            ),
        );
        code.insert("title", entry.page.title.as_str());
        if utf16_len(&entry.page.code) <= MAX_APPROVED_CODE {
            code.insert("code", entry.page.code.as_str());
        }
        store.set(
            &approved_code_store_key(&entry.run_id),
            JsonValue::Object(code),
        );
    }

    // ---- extension pages ------------------------------------------------------------------------

    /// Called once the notebook's index has finished its initial scan.
    pub fn index_ready(&mut self) {
        self.scanned = true;
        self.scan_pages();
        self.reconcile();
        if !self.opened {
            self.opened = true;
            self.open_hooks_pending = true;
            self.start_timer(ExtensionTimer::DeferredHooks, 0, false);
        }
    }

    fn scan_pages(&mut self) {
        self.pages.clear();
        let found: Vec<String> = {
            let Some(index) = &self.index else { return };
            let idx = index.borrow();
            let mut list = Vec::new();
            idx.for_each_note(|path, note| {
                if is_extension_page(note) {
                    list.push(path.to_string());
                }
            });
            list
        };
        for path in found {
            self.update_page(&path);
        }
    }

    fn update_page(&mut self, path: &str) -> bool {
        let norm = paths::normalize(path);
        let note_and_content = {
            let Some(index) = &self.index else {
                return false;
            };
            if !paths::is_markdown(&norm) {
                None
            } else {
                let idx = index.borrow();
                idx.note(&norm)
                    .filter(|n| is_extension_page(n))
                    .map(|n| (n.clone(), idx.content(&norm).unwrap_or_default()))
            }
        };
        let Some((note, content)) = note_and_content else {
            return self.pages.remove(&norm).is_some();
        };
        let page = read_page_extension(&norm, &note, &content);
        let builtin = builtin_for(if page.overrides.is_empty() {
            &page.id
        } else {
            &page.overrides
        });
        let run_id = if builtin.is_empty() {
            page.id.clone()
        } else {
            builtin.clone()
        };
        let mut entry = PageEntry {
            page,
            builtin,
            run_id,
            state: String::new(),
            message: String::new(),
            error_line: None,
            types: Vec::new(),
            typed_hash: String::new(),
        };
        if let Some(old) = self.pages.get(&norm).cloned() {
            // Trust follows this device's own editing unless new permissions are requested.
            if let Some(saved) = self.editor_saves.get(&norm)
                && old.page.hash != entry.page.hash
                && self.is_approved(&old.page.hash)
                && saved.text_hash == content_key(&content)
                && saved.base_hash == old.page.hash
                && entry
                    .page
                    .permissions
                    .iter()
                    .all(|p| old.page.permissions.contains(p))
            {
                self.add_approved(&entry.page.hash);
                self.remember_approved(&entry);
            }
            if old.page.hash == entry.page.hash
                && old.page.source == entry.page.source
                && old.page.title == entry.page.title
                && old.page.description == entry.page.description
                && old.page.problems == entry.page.problems
                && old.run_id == entry.run_id
            {
                return false;
            }
            entry.state = old.state;
            if old.typed_hash == entry.page.hash {
                entry.types = old.types;
                entry.typed_hash = old.typed_hash;
            }
        }
        let typed = entry.typed_hash == entry.page.hash;
        self.pages.insert(norm.clone(), entry);
        if !typed {
            self.check_types(&norm);
        }
        true
    }

    fn check_types(&mut self, path: &str) {
        let Some(checker) = self.type_checker.clone() else {
            return;
        };
        if !checker.available() {
            return;
        }
        let Some(entry) = self.pages.get(path) else {
            return;
        };
        if entry.page.blocks == 0 {
            return;
        }
        let source = entry.page.source.clone();
        let hash = entry.page.hash.clone();
        let title = entry.page.title.clone();
        let problems = checker.check(&source, 2000);
        if let Some(e) = self.pages.get_mut(path)
            && e.page.hash == hash
        {
            e.types = problems.clone();
            e.typed_hash = hash;
            if !problems.is_empty() {
                self.console
                    .append("info", describe_type_problems(&problems, &title), title);
            }
            self.refresh_list();
            self.bump_revision();
        }
    }

    /// Snapshot task states before `changes` are applied to `VaultIndex`.
    pub fn notes_changing(&mut self, changes: &[VaultChange]) {
        let Some(index) = &self.index else { return };
        let Some(engine) = &self.engine else { return };
        let hooks = engine.hooks("");
        let listening = hooks
            .iter()
            .any(|h| matches!(h.event.as_str(), "change" | "task" | "journal"));
        if !listening {
            return;
        }
        let listen_tasks = hooks.iter().any(|h| h.event == "task");
        let writer = engine.running_extension();
        let idx = index.borrow();
        for c in changes {
            for raw in [&c.path, &c.old_path] {
                if raw.is_empty() || !paths::is_markdown(raw) {
                    continue;
                }
                let path = paths::normalize(raw);
                if self.changing.contains_key(&path) {
                    continue;
                }
                let mut ch = Changing::default();
                if !writer.is_empty() {
                    ch.origin = Origin::Extension;
                    ch.by = writer.clone();
                    ch.depth = self.running_depth + 1;
                } else {
                    ch.origin = match c.source {
                        ChangeSource::Sync => Origin::Sync,
                        ChangeSource::User => Origin::App,
                        _ => Origin::Other,
                    };
                }
                if let Some(note) = idx.note(&path) {
                    ch.existed = true;
                    if listen_tasks {
                        let content = idx.content(&path).unwrap_or_default();
                        ch.tasks = task_states(note, &content);
                        ch.tasks_known = true;
                    }
                }
                self.changing.insert(path, ch);
            }
        }
    }

    /// Notify that `changed_paths` were updated in `VaultIndex`.
    pub fn notes_changed(&mut self, changed_paths: &[String]) {
        if self.index.is_none() {
            return;
        }
        let normalized: Vec<String> = changed_paths.iter().map(|p| paths::normalize(p)).collect();
        if !self.macros.notes_changed(&normalized).is_empty() {
            self.schedule_macros();
        }
        if self.scanned {
            for path in &normalized {
                if !self.pending_paths.contains(path) {
                    self.pending_paths.push(path.clone());
                }
            }
            self.start_timer(ExtensionTimer::ProcessPages, 0, false);
        }
        let hooked = self
            .engine
            .as_ref()
            .is_some_and(|e| !e.hooks("").is_empty());
        let writer = self
            .engine
            .as_ref()
            .map(Engine::running_extension)
            .unwrap_or_default();
        if let Some(index) = &self.index {
            let idx = index.borrow();
            for path in &normalized {
                let changing = self.changing.remove(path).unwrap_or_default();
                if !hooked || !paths::is_markdown(path) {
                    continue;
                }
                let note = idx.note(path);
                let mut change = NoteChange {
                    path: path.clone(),
                    page: note
                        .map(|n| n.title.clone())
                        .unwrap_or_else(|| paths::page_title(path).to_string()),
                    origin: changing.origin,
                    by: changing.by,
                    depth: changing.depth,
                    created: !changing.existed && note.is_some(),
                    deleted: note.is_none(),
                    date: note
                        .and_then(|n| n.journal_date)
                        .map(iso_date)
                        .unwrap_or_default(),
                };
                if change.by.is_empty() && !writer.is_empty() {
                    change.origin = Origin::Extension;
                    change.by = writer.clone();
                    change.depth = self.running_depth + 1;
                }
                if !self.batch.add(change.clone()) {
                    continue;
                }
                if changing.tasks_known
                    && let Some(note) = note
                {
                    let content = idx.content(path).unwrap_or_default();
                    let after_tasks = task_states(note, &content);
                    let diff = changed_tasks(&changing.tasks, &after_tasks);
                    self.batch.add_tasks(&change, &diff);
                }
            }
        }
        self.changing.clear();
        if !self.batch.is_empty() || self.batch.dropped() > 0 {
            self.start_timer(ExtensionTimer::ChangeFlush, 600, false);
        }
    }

    /// Process pending changed extension pages and reconcile running extensions.
    pub fn process_pages(&mut self) {
        if self.is_engine_running() {
            self.start_timer(ExtensionTimer::ProcessPages, 0, false);
            return;
        }
        let paths = std::mem::take(&mut self.pending_paths);
        let mut pages_changed = false;
        for path in paths {
            let changed = self.update_page(&path);
            pages_changed = changed || pages_changed;
            self.editor_saves.remove(&path);
        }
        if pages_changed {
            self.reconcile();
        }
    }

    /// Notify that the editor on this device saved `path` with `content` (optionally over `base`
    /// text). Keeps approval when the user edited an already-approved page without adding
    /// permissions, and schedules `save` hooks.
    pub fn saved_by_editor(&mut self, path: &str, content: &str, base: Option<&str>) {
        let norm = paths::normalize(path);
        if self.pages.contains_key(&norm) {
            let base_hash = if let Some(base_text) = base {
                let base_key = content_key(base_text);
                if let Some(before) = self.editor_saves.get(&norm)
                    && before.text_hash == base_key
                {
                    before.base_hash.clone()
                } else {
                    let (cfg, tz) = match &self.index {
                        Some(idx) => {
                            let i = idx.borrow();
                            (i.config().clone(), i.time_zone().clone())
                        }
                        None => (
                            brulion_markdown::VaultConfig::default(),
                            self.clock.time_zone(),
                        ),
                    };
                    let parsed = parse_note(&norm, base_text, &cfg, &tz);
                    read_page_extension(&norm, &parsed, base_text).hash
                }
            } else {
                String::new()
            };
            self.editor_saves.insert(
                norm.clone(),
                EditorSave {
                    text_hash: content_key(content),
                    base_hash,
                },
            );
        }
        if self
            .engine
            .as_ref()
            .is_none_or(|e| e.hooks("save").is_empty())
            || !paths::is_markdown(&norm)
        {
            return;
        }
        let mut event = VariantMap::new();
        event.insert("page".into(), vtext(paths::page_title(&norm)));
        event.insert("path".into(), vtext(norm));
        self.deferred_hooks.push(DeferredHook {
            event: "save".into(),
            arg: event,
            only_extension: String::new(),
        });
        self.start_timer(ExtensionTimer::DeferredHooks, 0, false);
    }

    // ---- hooks ----------------------------------------------------------------------------------

    /// Flush buffered `change`, `task`, and `journal` hooks (`flushChanged`).
    pub fn flush_changed(&mut self) {
        if self.is_engine_running() {
            self.start_timer(ExtensionTimer::ChangeFlush, 600, false);
            return;
        }
        let batch = std::mem::take(&mut self.batch);
        if batch.dropped() > 0 {
            let msg = tr!(
                "brulion::shell::WorkspaceExtensions",
                "Extensions answering each other's changes stopped after %1 rounds: %n change(s) not passed on.",
                ChangeBatch::MAX_DEPTH
            )
            .replace("%n", &batch.dropped().to_string());
            self.console.append("info", msg, "");
        }
        if self.engine.is_none() || batch.is_empty() {
            return;
        }
        let hooks = self
            .engine
            .as_ref()
            .map(|e| e.hooks(""))
            .unwrap_or_default();
        for h in hooks {
            let mut events: Vec<VariantMap> = Vec::new();
            if h.event == "change" {
                let e = batch.change_event(&h.extension);
                if !e.is_empty() {
                    events.push(e);
                }
            } else if h.event == "task" {
                events = batch.task_events(&h.extension);
            } else if h.event == "journal" {
                events = batch.journal_events(&h.extension);
            }
            for e in events {
                if self
                    .engine
                    .as_ref()
                    .is_none_or(|eng| eng.hooks(&h.event).is_empty())
                {
                    break;
                }
                let depth = batch.depth_for(&h.extension);
                self.run_hook(&h, &e, depth);
            }
        }
    }

    /// Run hooks for `event` (optionally limited to `only_extension`).
    pub fn run_hooks(&mut self, event: &str, arg: &VariantMap, only_extension: &str) {
        if self.engine.is_none() {
            return;
        }
        if self.is_engine_running() {
            self.deferred_hooks.push(DeferredHook {
                event: event.to_string(),
                arg: arg.clone(),
                only_extension: only_extension.to_string(),
            });
            self.start_timer(ExtensionTimer::DeferredHooks, 0, false);
            return;
        }
        let hooks = self
            .engine
            .as_ref()
            .map(|e| e.hooks(event))
            .unwrap_or_default();
        for h in hooks {
            if only_extension.is_empty() || h.extension == only_extension {
                self.run_hook(&h, arg, 0);
            }
        }
    }

    /// Run queued post-open, save, and deferred hooks (`ExtensionTimer::DeferredHooks`).
    pub fn flush_deferred_hooks(&mut self) {
        if self.open_hooks_pending {
            self.open_hooks_pending = false;
            if self.vault.is_some() {
                let mut open_arg = VariantMap::new();
                open_arg.insert("date".into(), vtext(iso_date(self.today())));
                self.run_hooks("open", &open_arg, "");
                let late = std::mem::take(&mut self.late_timers);
                for (extension, spec) in late {
                    let mut arg = VariantMap::new();
                    arg.insert("label".into(), vtext(&spec.label));
                    arg.insert("seconds".into(), Variant::Int(spec.seconds));
                    arg.insert("late".into(), Variant::Bool(true));
                    self.run_hooks("timer", &arg, &extension);
                }
            }
        }
        let queued = std::mem::take(&mut self.deferred_hooks);
        for item in queued {
            self.run_hooks(&item.event, &item.arg, &item.only_extension);
        }
    }

    fn run_hook(&mut self, h: &HookInfo, arg: &VariantMap, depth: i64) {
        if self.engine.is_none() {
            return;
        }
        self.current = CallContext {
            hook: true,
            hook_id: h.id,
            hook_event: h.event.clone(),
            extension: h.extension.clone(),
            depth,
            ..CallContext::default()
        };
        let before = std::mem::replace(&mut self.running_depth, depth);
        let result = self.call_engine(|e| e.run_hook(h.id, arg));
        self.handle_result(result);
        self.running_depth = before;
        self.current = CallContext::default();
    }

    /// Check whether the local calendar day rolled over and fire `day` hooks (`checkDay`).
    pub fn check_day(&mut self) {
        let today = self.today();
        if today == self.day {
            return;
        }
        let previous = std::mem::replace(&mut self.day, today);
        let mut arg = VariantMap::new();
        arg.insert("date".into(), vtext(iso_date(today)));
        arg.insert("previous".into(), vtext(iso_date(previous)));
        self.run_hooks("day", &arg, "");
    }

    fn hook_result(&mut self, ctx: &CallContext, r: &CallResult) {
        if r.status == Status::NotFound || self.engine.is_none() {
            return;
        }
        if r.ok() {
            self.hook_failures.remove(&ctx.hook_id);
            if !r.value.is_null() {
                self.console.append(
                    "result",
                    format_value(&r.value, 0),
                    self.title(&ctx.extension),
                );
            }
            return;
        }
        log::warn!(
            "extension {}, hook {}: {}",
            ctx.extension,
            ctx.hook_event,
            r.error
        );
        self.console
            .append("error", &r.error, self.title(&ctx.extension));
        let count = {
            let entry = self.hook_failures.entry(ctx.hook_id).or_insert(0);
            *entry += 1;
            *entry
        };
        if count >= 3 {
            if let Some(engine) = &self.engine {
                engine.remove_hook(ctx.hook_id);
            }
            self.hook_failures.remove(&ctx.hook_id);
            let ext_title = self.title(&ctx.extension);
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "%1: its reaction to “%2” failed three times and is off until the extension is loaded again.",
                    ext_title,
                    ctx.hook_event
                ),
                "error",
            );
        }
    }

    // ---- reconciliation & extension list --------------------------------------------------------

    pub fn reconcile(&mut self) {
        if self.is_waiting() {
            self.reconcile_pending = true;
            return;
        }
        self.reconcile_pending = false;

        let mut want: BTreeMap<String, Extension> = BTreeMap::new();
        for b in builtin_extensions() {
            if self.enabled.contains(&b.extension.id) {
                want.insert(b.extension.id.clone(), b.extension);
            }
        }

        let mut page_paths: Vec<String> = self.pages.keys().cloned().collect();
        page_paths.sort();
        let mut taken: HashSet<String> = HashSet::new();
        for path in page_paths {
            let Some(e) = self.pages.get_mut(&path) else {
                continue;
            };
            e.message = e.page.problems.join("; ");
            e.error_line = None;
            if e.page.blocks == 0 {
                e.state = "problem".into();
                continue;
            }
            if taken.contains(&e.run_id) {
                e.state = "duplicate".into();
                continue;
            }
            taken.insert(e.run_id.clone());
            if self.live.contains_key(&e.run_id) {
                e.state = "live".into();
                continue;
            }
            if !e.builtin.is_empty() && !self.enabled.contains(&e.builtin) {
                e.state = "builtinOff".into();
            } else if self.off.contains(&e.run_id) {
                e.state = "off".into();
            } else if !self.approved.contains(&e.page.hash) {
                e.state = "approval".into();
            } else {
                let mut x = e.page.extension();
                x.id = e.run_id.clone();
                if !e.builtin.is_empty() {
                    x.data = builtin_extension(&e.builtin).data;
                }
                want.insert(e.run_id.clone(), x);
                e.state = "running".into();
            }
        }

        // Live code overrides any page or built-in of the same id.
        for (id, entry) in &self.live {
            let mut x = Extension {
                id: id.clone(),
                source: entry.source.clone(),
                permissions: entry.permissions.clone(),
                name: if entry.title.is_empty() {
                    id.clone()
                } else {
                    entry.title.clone()
                },
                ..Extension::default()
            };
            if builtin_for(id) == *id {
                x.data = builtin_extension(id).data;
            }
            want.insert(id.clone(), x);
        }

        let mut loaded = false;
        if !want.is_empty() && self.ensure_engine() {
            let currently_loaded: Vec<String> = self.loaded_keys.keys().cloned().collect();
            for id in currently_loaded {
                if !want.contains_key(&id) {
                    if let Some(engine) = &self.engine {
                        engine.unload(&id);
                    }
                    self.loaded_keys.remove(&id);
                    self.load_errors.remove(&id);
                    loaded = true;
                }
            }
            for (id, ext) in &want {
                let key = format!("{}#{}", load_key(ext), self.module_key(id));
                if self.loaded_keys.get(id).map(String::as_str) == Some(key.as_str())
                    && !self.load_errors.contains_key(id)
                {
                    continue;
                }
                loaded = true;
                self.hook_failures.clear();
                let r = self.call_engine(|e| e.load(ext));
                let after_key = format!("{}#{}", load_key(ext), self.module_key(id));
                self.loaded_keys.insert(id.clone(), after_key);
                if r.ok() {
                    self.last_good.insert(id.clone(), ext.clone());
                    self.load_errors.remove(id);
                    continue;
                }
                self.load_errors.insert(id.clone(), r.error.clone());
                log::warn!("extension {id}: {}", r.error);
                self.console.append("error", &r.error, self.title(id));
                if let Some(good) = self.last_good.get(id).cloned()
                    && load_key(&good) != key
                {
                    let restored = self.call_engine(|e| e.load(&good));
                    if !restored.ok() {
                        self.last_good.remove(id);
                    }
                }
            }
        } else if self.engine.is_some() {
            let ids: Vec<String> = self.loaded_keys.keys().cloned().collect();
            for id in ids {
                if let Some(engine) = &self.engine {
                    engine.unload(&id);
                }
                loaded = true;
            }
            self.loaded_keys.clear();
            self.load_errors.clear();
        }

        for (id, entry) in &mut self.live {
            let err = self.load_errors.get(id).cloned().unwrap_or_default();
            entry.error = first_line(&err).to_string();
            let err_name = if entry.title.is_empty() {
                id.as_str()
            } else {
                entry.title.as_str()
            };
            entry.error_line = if err.is_empty() {
                None
            } else {
                error_line(err_name, &entry.error)
            };
        }
        for e in self.pages.values_mut() {
            if e.state != "running" {
                continue;
            }
            if let Some(err) = self.load_errors.get(&e.run_id) {
                e.state = "error".into();
                e.message = first_line(err).to_string();
                e.error_line = error_line(&e.page.title, &e.message);
            }
        }
        self.sync_bridge_metadata();
        self.refresh_list();
        if loaded {
            self.events.push(ExtensionsEvent::CommandsChanged);
            self.events.push(ExtensionsEvent::Changed);
        }
        self.macros_reset();
        self.bump_revision();
    }

    fn module_key(&self, id: &str) -> String {
        let Some(engine) = &self.engine else {
            return String::new();
        };
        let mut parts = Vec::new();
        for path in engine.modules_of(id) {
            if let Some(e) = self.page_at(&path) {
                let approved = if self.is_approved(&e.page.hash) {
                    "+"
                } else {
                    "-"
                };
                let off = if self.off.contains(&e.run_id) {
                    "off"
                } else {
                    ""
                };
                parts.push(format!("{path}={}{approved}{off}", e.page.hash));
            } else {
                parts.push(format!("{path}=gone"));
            }
        }
        parts.join("|")
    }

    fn refresh_list(&mut self) {
        let commands = self.commands();
        let views = self.views();
        let hooks = self
            .engine
            .as_ref()
            .map(|e| e.hooks(""))
            .unwrap_or_default();

        let fill_counts = |id: &str, row: &mut ExtensionRow| {
            let Some(engine) = &self.engine else { return };
            if !engine.is_loaded(id) {
                return;
            }
            row.settings = engine.settings_of(id).len();
            for module in engine.modules_of(id) {
                let name = self
                    .page_at(&module)
                    .map(|e| e.page.title.clone())
                    .unwrap_or_else(|| paths::page_title(&module).to_string());
                row.modules.push(name);
            }
            row.commands = commands.iter().filter(|c| c.extension == id).count();
            row.views = views.iter().filter(|v| v.extension == id).count();
            row.hooks = hooks.iter().filter(|h| h.extension == id).count();
        };

        let mut rows = Vec::new();
        for b in builtin_extensions() {
            let id = b.extension.id;
            let on = self.enabled.contains(&id);
            let mut row = ExtensionRow {
                id: id.clone(),
                title: self.title(&id),
                kind: "builtin".into(),
                state: if on {
                    "running".into()
                } else {
                    "builtinOff".into()
                },
                permissions: translated_permissions(&b.extension.permissions),
                ..ExtensionRow::default()
            };
            for e in self.pages.values() {
                if e.builtin != id || e.state == "duplicate" {
                    continue;
                }
                row.path = e.page.path.clone();
                if on && (e.state == "running" || e.state == "error") {
                    row.state = "overridden".into();
                }
            }
            if on && self.live.contains_key(&id) {
                row.state = "live".into();
            }
            if on {
                fill_counts(&id, &mut row);
            }
            rows.push(row);
        }

        let mut pages: Vec<&PageEntry> = self.pages.values().collect();
        pages.sort_by(|a, b| {
            a.page
                .title
                .to_lowercase()
                .cmp(&b.page.title.to_lowercase())
                .then_with(|| a.page.path.cmp(&b.page.path))
        });
        for e in pages {
            let type_message = e.types.first().map_or_else(String::new, |p| {
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "line %1: %2",
                    p.line,
                    p.message
                )
            });
            let mut row = ExtensionRow {
                id: e.run_id.clone(),
                title: e.page.title.clone(),
                kind: "page".into(),
                state: e.state.clone(),
                message: e.message.clone(),
                path: e.page.path.clone(),
                permissions: translated_permissions(&e.page.permissions),
                description: e.page.description.clone(),
                error_line: e.error_line,
                types: e.types.len(),
                type_message,
                ..ExtensionRow::default()
            };
            if e.state == "running" || e.state == "error" {
                fill_counts(&e.run_id, &mut row);
            }
            rows.push(row);
        }

        let mut live_ids: Vec<&String> = self.live.keys().collect();
        live_ids.sort();
        for id in live_ids {
            let l = &self.live[id];
            let mut row = ExtensionRow {
                id: id.clone(),
                title: if l.title.is_empty() {
                    id.clone()
                } else {
                    l.title.clone()
                },
                kind: "live".into(),
                state: if l.error.is_empty() {
                    "running".into()
                } else {
                    "error".into()
                },
                message: l.error.clone(),
                error_line: l.error_line,
                permissions: translated_permissions(&l.permissions),
                description: l.who.strip_prefix("live:").unwrap_or(&l.who).to_string(),
                ..ExtensionRow::default()
            };
            fill_counts(id, &mut row);
            rows.push(row);
        }
        self.list.set_rows(rows);
    }

    fn bump_revision(&mut self) {
        self.revision += 1;
        self.events.push(ExtensionsEvent::RevisionChanged);
    }

    // ---- page queries & approval ----------------------------------------------------------------

    pub(crate) fn page_at(&self, path: &str) -> Option<&PageEntry> {
        self.pages.get(&paths::normalize(path))
    }

    pub fn page_state(&self, path: &str) -> String {
        self.page_at(path)
            .map(|e| e.state.clone())
            .unwrap_or_default()
    }

    pub fn page_message(&self, path: &str) -> String {
        self.page_at(path)
            .map(|e| e.message.clone())
            .unwrap_or_default()
    }

    pub fn page_error_line(&self, path: &str) -> Option<usize> {
        self.page_at(path).and_then(|e| e.error_line)
    }

    pub fn page_type_count(&self, path: &str) -> usize {
        self.page_at(path).map_or(0, |e| e.types.len())
    }

    pub fn page_type_message(&self, path: &str) -> String {
        let Some(first) = self.page_at(path).and_then(|e| e.types.first()) else {
            return String::new();
        };
        tr!(
            "brulion::shell::WorkspaceExtensions",
            "line %1: %2",
            first.line,
            first.message
        )
    }

    pub fn page_type_line(&self, path: &str) -> Option<usize> {
        self.page_at(path)
            .and_then(|e| e.types.first())
            .and_then(|p| usize::try_from(p.line - 1).ok())
    }

    pub fn page_hash(&self, path: &str) -> String {
        self.page_at(path)
            .map(|e| e.page.hash.clone())
            .unwrap_or_default()
    }

    pub fn page_extension(&self, path: &str) -> String {
        self.page_at(path)
            .map(|e| e.run_id.clone())
            .unwrap_or_default()
    }

    pub fn waiting_approval(&self) -> usize {
        self.pages
            .values()
            .filter(|e| e.state == "approval")
            .count()
    }

    pub fn approve(&mut self, path: &str) {
        let Some(hash) = self.page_at(path).map(|e| e.page.hash.clone()) else {
            return;
        };
        let _ = self.approve_version(path, &hash);
    }

    pub fn approve_version(&mut self, path: &str, hash: &str) -> String {
        let Some(entry) = self.page_at(path).cloned() else {
            return "gone".into();
        };
        if entry.page.hash != hash {
            return "changed".into();
        }
        self.add_approved(&entry.page.hash);
        self.remember_approved(&entry);
        self.off.remove(&entry.run_id);
        self.store_trust();
        self.console.append(
            "info",
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "Approved on this device: %1",
                entry.page.title
            ),
            "",
        );
        self.reconcile();
        String::new()
    }

    pub fn approval_review(&self, path: &str) -> VariantMap {
        let Some(e) = self.page_at(path) else {
            return VariantMap::new();
        };
        let before = self
            .vault
            .as_ref()
            .map(|v| approved_code(Some(v.borrow().store_ref()), &e.run_id))
            .unwrap_or_default();
        let earlier = before
            .get("permissions")
            .map(Variant::to_string_list)
            .unwrap_or_default();
        let mut permissions = Vec::new();
        let mut added = Vec::new();
        for p in &e.page.permissions {
            let label = permission_text(p);
            permissions.push(label.clone());
            if !before.is_empty() && !earlier.contains(p) {
                added.push(label);
            }
        }
        let mut old = before
            .get("code")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let mut compared = before.contains_key("code");
        if !compared && !e.builtin.is_empty() && before.is_empty() {
            let page = builtin_source_page(&builtin_extension(&e.builtin), &self.language);
            let parsed = parse_note(
                &e.page.path,
                &page,
                &brulion_markdown::VaultConfig::default(),
                &self.clock.time_zone(),
            );
            old = read_page_extension(&e.page.path, &parsed, &page).code;
            compared = true;
        }
        let diff = code_diff(if compared { &old } else { "" }, &e.page.code, 3);
        let mut lines = Vec::with_capacity(diff.len());
        let mut added_lines = 0i64;
        let mut removed_lines = 0i64;
        for l in diff {
            let kind = match l.kind {
                DiffKind::Same => "same",
                DiffKind::Added => {
                    added_lines += 1;
                    "added"
                }
                DiffKind::Removed => {
                    removed_lines += 1;
                    "removed"
                }
                DiffKind::Skipped => "skipped",
            };
            lines.push(vmap([
                ("kind", vtext(kind)),
                ("text", vtext(l.text)),
                ("line", Variant::Int(l.line as i64)),
                ("count", Variant::Int(l.count as i64)),
            ]));
        }
        let mut out = VariantMap::new();
        out.insert("path".into(), vtext(&e.page.path));
        out.insert("title".into(), vtext(&e.page.title));
        out.insert("hash".into(), vtext(&e.page.hash));
        out.insert(
            "approved".into(),
            Variant::Bool(self.is_approved(&e.page.hash)),
        );
        out.insert("permissions".into(), Variant::StringList(permissions));
        out.insert("newPermissions".into(), Variant::StringList(added));
        out.insert("before".into(), Variant::Bool(compared));
        out.insert(
            "builtin".into(),
            vtext(if !e.builtin.is_empty() && before.is_empty() {
                self.title(&e.builtin)
            } else {
                String::new()
            }),
        );
        out.insert("lines".into(), Variant::List(lines));
        out.insert("added".into(), Variant::Int(added_lines));
        out.insert("removed".into(), Variant::Int(removed_lines));
        out.insert(
            "oldCode".into(),
            vtext(if compared { old } else { String::new() }),
        );
        out.insert("code".into(), vtext(&e.page.code));
        out.insert("description".into(), vtext(&e.page.description));
        out
    }

    pub fn set_page_on(&mut self, path: &str, on: bool) {
        let Some(run_id) = self.page_at(path).map(|e| e.run_id.clone()) else {
            return;
        };
        if on == !self.off.contains(&run_id) {
            return;
        }
        if on {
            self.off.remove(&run_id);
        } else {
            self.off.insert(run_id);
        }
        self.store_trust();
        self.reconcile();
    }

    pub fn create_extension(&mut self) -> String {
        let Some(vault_rc) = self.vault.clone() else {
            return String::new();
        };
        let polish = self.language == "pl";
        let content = new_extension_page(&self.language);
        let (created, dialect_cfg) = {
            let mut v = vault_rc.borrow_mut();
            let c = create_page(
                &mut v,
                if polish {
                    "Moje rozszerzenie"
                } else {
                    "My extension"
                },
                Some(if polish { "Rozszerzenia" } else { "Extensions" }),
                None,
                &content,
                ChangeSource::User,
            );
            let cfg = dialect_config(v.config());
            (c, cfg)
        };
        if created.path.is_empty() {
            return String::new();
        }
        if !created.existing {
            let note = parse_note(
                &created.path,
                &content,
                &dialect_cfg,
                &self.clock.time_zone(),
            );
            let page = read_page_extension(&created.path, &note, &content);
            let run_id = run_id_of(&page);
            let entry = PageEntry {
                page,
                builtin: String::new(),
                run_id,
                state: String::new(),
                message: String::new(),
                error_line: None,
                types: Vec::new(),
                typed_hash: String::new(),
            };
            self.add_approved(&entry.page.hash);
            self.remember_approved(&entry);
            self.reconcile();
        }
        created.path
    }

    pub fn edit_builtin_source(&mut self, builtin_id: &str) -> String {
        let Some(vault_rc) = self.vault.clone() else {
            return String::new();
        };
        for e in self.pages.values() {
            if e.builtin == builtin_id {
                return e.page.path.clone();
            }
        }
        let b = builtin_extension(builtin_id);
        if b.id.is_empty() {
            return String::new();
        }
        let mut name = builtin_id.to_string();
        for x in builtin_extensions() {
            if x.extension.id == builtin_id {
                name = if self.language == "pl" {
                    x.title_pl.to_string()
                } else {
                    x.title_en.to_string()
                };
            }
        }
        let folder = if self.language == "pl" {
            "Rozszerzenia"
        } else {
            "Extensions"
        };
        let content = builtin_source_page(&b, &self.language);
        let (created, dialect_cfg) = {
            let mut v = vault_rc.borrow_mut();
            let c = create_page(
                &mut v,
                &name,
                Some(folder),
                None,
                &content,
                ChangeSource::User,
            );
            let cfg = dialect_config(v.config());
            (c, cfg)
        };
        if created.path.is_empty() {
            return String::new();
        }
        if !created.existing {
            let note = parse_note(
                &created.path,
                &content,
                &dialect_cfg,
                &self.clock.time_zone(),
            );
            let page = read_page_extension(&created.path, &note, &content);
            let run_id = run_id_of(&page);
            let entry = PageEntry {
                page,
                builtin: builtin_id.to_string(),
                run_id,
                state: String::new(),
                message: String::new(),
                error_line: None,
                types: Vec::new(),
                typed_hash: String::new(),
            };
            self.add_approved(&entry.page.hash);
            self.remember_approved(&entry);
            self.reconcile();
        }
        created.path
    }

    pub fn override_page(&self, builtin_id: &str) -> String {
        let mut found = String::new();
        for e in self.pages.values() {
            if e.builtin == builtin_id
                && e.state != "duplicate"
                && (found.is_empty() || e.page.path < found)
            {
                found = e.page.path.clone();
            }
        }
        found
    }

    pub fn restore_builtin(&mut self, builtin_id: &str) -> bool {
        let Some(vault_rc) = self.vault.clone() else {
            return false;
        };
        let pages_of: Vec<String> = self
            .pages
            .values()
            .filter(|e| e.builtin == builtin_id)
            .map(|e| e.page.path.clone())
            .collect();
        if pages_of.is_empty() {
            return false;
        }
        let mut ok = true;
        let mut v = vault_rc.borrow_mut();
        for path in pages_of {
            let deleted = delete_path(&mut v, &path, ChangeSource::User);
            ok = deleted.problem.kind == PathProblemKind::None && ok;
        }
        ok
    }

    // ---- commands, views, titles ----------------------------------------------------------------

    pub fn commands(&self) -> Vec<CommandInfo> {
        self.engine
            .as_ref()
            .map(Engine::commands)
            .unwrap_or_default()
    }

    pub fn views(&self) -> Vec<ViewInfo> {
        self.engine.as_ref().map(Engine::views).unwrap_or_default()
    }

    pub fn title(&self, extension: &str) -> String {
        if extension == CONSOLE_ID {
            return tr!("brulion::shell::WorkspaceExtensions", "Luau console");
        }
        if let Some(live) = self.live.get(extension)
            && !live.title.is_empty()
        {
            return live.title.clone();
        }
        for builtin in builtin_extensions() {
            if builtin.extension.id == extension {
                return if self.language == "pl" {
                    builtin.title_pl.to_string()
                } else {
                    builtin.title_en.to_string()
                };
            }
        }
        for e in self.pages.values() {
            if e.run_id == extension && e.state != "duplicate" {
                return e.page.title.clone();
            }
        }
        extension.to_string()
    }

    pub fn view_title(&self, extension: &str, view: &str) -> String {
        for v in self.views() {
            if v.extension == extension && v.name == view {
                return if v.label.is_empty() {
                    view.to_string()
                } else {
                    v.label
                };
            }
        }
        view.to_string()
    }

    fn with_settings(&self, extension: &str, values: &VariantMap) -> VariantMap {
        let Some(base) = self.settings_for.get(extension) else {
            return values.clone();
        };
        let mut out = base.clone();
        for (k, v) in values {
            out.insert(k.clone(), v.clone());
        }
        out
    }

    pub fn run_command(&mut self, extension: &str, name: &str) {
        self.run_command_with(
            extension,
            name,
            "",
            None,
            &VariantMap::new(),
            &VariantMap::new(),
        );
    }

    pub fn run_command_with(
        &mut self,
        extension: &str,
        name: &str,
        path: &str,
        line: Option<usize>,
        args: &VariantMap,
        context: &VariantMap,
    ) {
        if self.engine.is_none() {
            return;
        }
        let selection = if !self.selection.is_empty()
            && (path.is_empty() || paths::normalize(&self.selection_path) == paths::normalize(path))
        {
            self.selection.clone()
        } else {
            String::new()
        };
        self.clear_selection();

        let mut ctx = VariantMap::new();
        ctx.insert(
            "page".into(),
            vtext(if path.is_empty() {
                ""
            } else {
                paths::page_title(path)
            }),
        );
        ctx.insert("selection".into(), vtext(selection));
        ctx.insert(
            "args".into(),
            Variant::Map(self.with_settings(extension, args)),
        );
        if !path.is_empty()
            && let Some(line_idx) = line
            && let Some(host) = &self.host
        {
            let block = host.borrow().block_at(path, line_idx);
            if !block.is_empty() {
                ctx.insert("block".into(), Variant::Map(block));
            }
        }
        for key in ["folder", "path", "shared"] {
            if let Some(val) = context.get(key) {
                ctx.insert(key.into(), val.clone());
            }
        }
        self.cancel_command_question();
        self.current = CallContext {
            extension: extension.to_string(),
            ..CallContext::default()
        };
        let r = self.call_engine(|e| e.run_command(extension, name, &ctx));
        self.handle_result(r);
        self.current = CallContext::default();
    }

    pub fn run_block_command(&mut self, command: &str, path: &str, line: usize, selection: &str) {
        if command == "*/run" {
            self.run_code_at(path, line);
            return;
        }
        let Some((ext, name)) = command.split_once('/') else {
            return;
        };
        if ext.is_empty() {
            return;
        }
        self.offer_selection(path, selection);
        self.run_command_with(
            ext,
            name,
            path,
            Some(line),
            &VariantMap::new(),
            &VariantMap::new(),
        );
    }

    pub fn offer_selection(&mut self, path: &str, text: &str) {
        self.selection_path = path.to_string();
        self.selection = left(text, MAX_SELECTION_CHARS).to_string();
    }

    pub fn clear_selection(&mut self) {
        self.selection_path.clear();
        self.selection.clear();
    }

    pub fn render(
        &mut self,
        extension: &str,
        view: &str,
        params: &VariantMap,
    ) -> Result<VariantMap, String> {
        if self.engine.is_none() || self.is_waiting() {
            return Ok(VariantMap::new());
        }
        let merged = self.with_settings(extension, params);
        let r = self.call_engine(|e| e.render(extension, view, &merged));
        if r.status == Status::Suspended {
            if let Some(engine) = &self.engine {
                engine.cancel_call(r.call);
            }
            return Err(tr!(
                "brulion::shell::WorkspaceExtensions",
                "A view cannot wait for a question or for AI: ask in a command or an action."
            ));
        }
        if r.status == Status::NotFound {
            return Ok(VariantMap::new());
        }
        if !r.ok() {
            log::warn!("extension view {extension}/{view}: {}", r.error);
            return Err(first_line(&r.error).to_string());
        }
        Ok(r.value.to_map())
    }

    pub fn act(&mut self, extension: &str, view: &str, action: &str, args: &VariantMap) -> bool {
        if self.engine.is_none() {
            return false;
        }
        self.cancel_command_question();
        self.current = CallContext {
            from_action: true,
            extension: extension.to_string(),
            view: view.to_string(),
            ..CallContext::default()
        };
        let merged = self.with_settings(extension, args);
        let r = self.call_engine(|e| e.act(extension, view, action, &merged));
        let ok = r.ok() || r.status == Status::Suspended;
        self.handle_result(r);
        self.current = CallContext::default();
        ok
    }

    fn handle_result(&mut self, r: CallResult) {
        let ctx = if r.call != 0 {
            self.calls
                .get(&r.call)
                .cloned()
                .unwrap_or_else(|| self.current.clone())
        } else {
            self.current.clone()
        };
        if r.status == Status::Suspended {
            self.calls.insert(r.call, ctx.clone());
            let request = r.value.to_map();
            if request.get("kind").map(Variant::to_qstring).as_deref() == Some("ai") {
                self.dispatch_ai(
                    r.call,
                    &request
                        .get("request")
                        .map(VariantExt::to_map)
                        .unwrap_or_default(),
                );
                return;
            }
            if ctx.hook {
                if let Some(engine) = &self.engine {
                    engine.cancel_call(r.call);
                }
                self.calls.remove(&r.call);
                let err = CallResult {
                    status: Status::Error,
                    value: Variant::Null,
                    error: format!(
                        "brulion.on(\"{}\"): a hook cannot ask a question",
                        ctx.hook_event
                    ),
                    call: 0,
                };
                self.hook_result(&ctx, &err);
                return;
            }
            self.ask(r.call, &ctx.chat, request);
            return;
        }
        if r.call != 0 {
            self.calls.remove(&r.call);
        }
        if !ctx.chat.is_empty() {
            self.chat_result(&ctx.chat, &r);
        } else if ctx.console {
            self.console_result(&r, ctx.toast);
        } else if ctx.hook {
            self.hook_result(&ctx, &r);
        } else {
            self.handle(&r, &ctx);
        }
    }

    fn handle(&mut self, result: &CallResult, ctx: &CallContext) {
        match result.status {
            Status::Suspended => {
                self.set_question(&result.value.to_map());
                return;
            }
            Status::Ok => self.show_result(&result.value, ctx),
            Status::NotFound => {}
            _ => {
                log::warn!("extension: {}", result.error);
                self.console.append("error", &result.error, "");
                if ctx.from_action && result.error.contains("stale:") {
                    self.emit_message(
                        tr!(
                            "brulion::shell::WorkspaceExtensions",
                            "The line changed in the meantime. The view shows it again; nothing was written."
                        ),
                        "info",
                    );
                } else if result.status == Status::Timeout {
                    self.emit_message(
                        tr!(
                            "brulion::shell::WorkspaceExtensions",
                            "The extension took too long and was stopped."
                        ),
                        "error",
                    );
                } else if result.status == Status::OutOfMemory {
                    self.emit_message(
                        tr!(
                            "brulion::shell::WorkspaceExtensions",
                            "The extension needed too much memory and was stopped."
                        ),
                        "error",
                    );
                } else {
                    self.emit_message(
                        tr!(
                            "brulion::shell::WorkspaceExtensions",
                            "The extension failed: %1",
                            first_line(&result.error)
                        ),
                        "error",
                    );
                }
            }
        }
        self.events.push(ExtensionsEvent::Changed);
    }

    fn show_result(&mut self, value: &Variant, ctx: &CallContext) {
        if let Variant::String(s) = value {
            if !s.is_empty() {
                self.emit_message(s.clone(), "info");
            }
            return;
        }
        let Variant::Map(map) = value else { return };
        let text = map
            .get("message")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if text.is_empty() {
            return;
        }
        let tone = map.get("tone").map(Variant::to_qstring).unwrap_or_default();
        let kind = match tone.as_str() {
            "success" | "error" | "warning" => tone.as_str(),
            _ => "info",
        };
        let b = map
            .get("button")
            .map(VariantExt::to_map)
            .unwrap_or_default();
        let label = b.get("label").map(Variant::to_qstring).unwrap_or_default();
        let mut button = ResultButton {
            extension: ctx.extension.clone(),
            args: b.get("args").map(VariantExt::to_map).unwrap_or_default(),
            ..ResultButton::default()
        };
        let action = b.get("action").map(Variant::to_qstring).unwrap_or_default();
        let command = b
            .get("command")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let page = b.get("page").map(Variant::to_qstring).unwrap_or_default();
        if !action.is_empty() && !ctx.view.is_empty() {
            button.view = ctx.view.clone();
            button.action = action;
        } else if !command.is_empty() {
            button.command = command;
        } else if !page.is_empty() {
            button.page = page;
        }
        if label.is_empty()
            || (button.action.is_empty() && button.command.is_empty() && button.page.is_empty())
        {
            self.emit_message(text, kind);
            return;
        }
        self.last_button += 1;
        let id = self.last_button;
        self.buttons.insert(id, button);
        if self.buttons.len() > MAX_BUTTONS {
            self.buttons.remove(&(id - MAX_BUTTONS as i64));
        }
        self.events.push(ExtensionsEvent::MessageWithButton {
            text,
            tone: kind.to_string(),
            label,
            id,
        });
    }

    pub fn press_button(&mut self, id: i64) {
        let Some(button) = self.buttons.remove(&id) else {
            return;
        };
        if !button.page.is_empty() {
            self.events
                .push(ExtensionsEvent::PageRequested(button.page));
        } else if !button.action.is_empty() {
            self.act(
                &button.extension,
                &button.view,
                &button.action,
                &button.args,
            );
        } else if !button.command.is_empty() {
            self.run_command_with(
                &button.extension,
                &button.command,
                "",
                None,
                &button.args,
                &VariantMap::new(),
            );
        }
    }

    pub fn forget_button(&mut self, id: i64) {
        self.buttons.remove(&id);
    }

    // ---- console --------------------------------------------------------------------------------

    fn ensure_console(&mut self) -> bool {
        if !self.ensure_engine() {
            return false;
        }
        if self
            .engine
            .as_ref()
            .is_some_and(|e| e.is_loaded(CONSOLE_ID))
        {
            return true;
        }
        let console = Extension {
            id: CONSOLE_ID.into(),
            name: "console".into(),
            permissions: vec!["ai".into(), "app".into(), "write".into()],
            ..Extension::default()
        };
        let r = self.call_engine(|e| e.load(&console));
        if !r.ok() {
            self.console.append("error", &r.error, "");
        }
        r.ok()
    }

    pub fn evaluate(&mut self, code: &str) {
        if code.trim().is_empty() {
            return;
        }
        self.evaluate_in(code, "console", code.trim(), false);
    }

    pub fn run_code_at(&mut self, path: &str, line: usize) {
        let norm = paths::normalize(path);
        let (content, note_title) = match &self.index {
            Some(idx) => {
                let i = idx.borrow();
                let c = i.content(&norm).map(|s| s.to_string()).unwrap_or_default();
                let t = i
                    .note(&norm)
                    .map(|n| n.title.clone())
                    .unwrap_or_else(|| paths::page_title(&norm).to_string());
                (c, t)
            }
            None => (String::new(), paths::page_title(&norm).to_string()),
        };
        let code = code_block_at(&content, line);
        if code.trim().is_empty() {
            self.emit_message(
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "Put the cursor in a ```luau block to run it."
                ),
                "info",
            );
            return;
        }
        self.evaluate_in(&code, &note_title, code.trim(), true);
    }

    fn evaluate_in(&mut self, code: &str, name: &str, echo: &str, toast: bool) {
        self.console.append("input", echo, "");
        if !self.ensure_console() {
            self.console.append(
                "error",
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "The Luau engine is not available: open a notebook first."
                ),
                "",
            );
            return;
        }
        self.cancel_command_question();
        self.current = CallContext {
            console: true,
            toast,
            ..CallContext::default()
        };
        let r = self.call_engine(|e| e.evaluate(CONSOLE_ID, code, name));
        self.handle_result(r);
        self.current = CallContext::default();
    }

    fn console_result(&mut self, result: &CallResult, toast: bool) {
        let shown = if result.ok() {
            if !result.value.is_null() {
                let formatted = format_value(&result.value, 0);
                self.console.append("result", &formatted, "");
                formatted
            } else {
                String::new()
            }
        } else {
            let first = first_line(&result.error).to_string();
            let lines: Vec<&str> = result.error.split('\n').collect();
            let one_frame = lines.len() == 3 && lines[1] == "stack traceback:";
            self.console
                .append("error", if one_frame { &first } else { &result.error }, "");
            first
        };
        if toast && !shown.is_empty() {
            let snippet = left(&shown, 300);
            if result.ok() {
                self.emit_message(format!("Luau: {snippet}"), "info");
            } else {
                self.emit_message(
                    tr!("brulion::shell::WorkspaceExtensions", "Luau: %1", snippet),
                    "error",
                );
            }
        }
        self.refresh_list();
        self.events.push(ExtensionsEvent::CommandsChanged);
        self.events.push(ExtensionsEvent::Changed);
        self.bump_revision();
    }

    // ---- questions (ask / choose / form) --------------------------------------------------------

    fn set_question(&mut self, question: &VariantMap) {
        self.question_kind = question
            .get("kind")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        let title_key = if self.question_kind == "form" {
            "title"
        } else {
            "prompt"
        };
        self.question_title = question
            .get(title_key)
            .map(Variant::to_qstring)
            .unwrap_or_default();
        self.question_options = question
            .get("options")
            .map(Variant::to_string_list)
            .unwrap_or_default();
        let fields = question
            .get("fields")
            .map(VariantExt::to_list)
            .unwrap_or_default();
        self.fields.reset(&fields);
        self.question_serial += 1;
        self.events.push(ExtensionsEvent::QuestionChanged);
    }

    fn ask(&mut self, call: i64, chat: &str, request: VariantMap) {
        if !self.question_kind.is_empty() {
            if !chat.is_empty() {
                self.waiting_questions.push(WaitingQuestion {
                    call,
                    chat: chat.to_string(),
                    request,
                });
                self.chat_question_serial += 1;
                self.events.push(ExtensionsEvent::ChatQuestionsChanged);
                return;
            }
            if !self.question_chat.is_empty() {
                self.waiting_questions.insert(
                    0,
                    WaitingQuestion {
                        call: self.question_call,
                        chat: self.question_chat.clone(),
                        request: self.question_request.clone(),
                    },
                );
                self.chat_question_serial += 1;
                self.events.push(ExtensionsEvent::ChatQuestionsChanged);
            } else {
                self.cancel_question();
            }
        }
        self.question_call = call;
        self.question_chat = chat.to_string();
        self.question_request = request.clone();
        self.set_question(&request);
    }

    fn show_waiting_question(&mut self) {
        if !self.question_kind.is_empty()
            || self.waiting_questions.is_empty()
            || self.engine.is_none()
        {
            return;
        }
        let next = self.waiting_questions.remove(0);
        self.chat_question_serial += 1;
        self.events.push(ExtensionsEvent::ChatQuestionsChanged);
        self.question_call = next.call;
        self.question_chat = next.chat;
        self.question_request = next.request.clone();
        self.set_question(&next.request);
    }

    fn cancel_command_question(&mut self) {
        if !self.question_kind.is_empty() && self.question_chat.is_empty() {
            self.cancel_question();
        }
    }

    pub fn chat_question(&self, path: &str) -> VariantMap {
        if path.is_empty() {
            return VariantMap::new();
        }
        let shape = |request: &VariantMap| {
            let kind = request
                .get("kind")
                .map(Variant::to_qstring)
                .unwrap_or_default();
            let title_key = if kind == "form" { "title" } else { "prompt" };
            let mut m = VariantMap::new();
            m.insert("kind".into(), vtext(kind));
            m.insert(
                "title".into(),
                vtext(
                    request
                        .get(title_key)
                        .map(Variant::to_qstring)
                        .unwrap_or_default(),
                ),
            );
            m.insert(
                "options".into(),
                Variant::StringList(
                    request
                        .get("options")
                        .map(Variant::to_string_list)
                        .unwrap_or_default(),
                ),
            );
            m
        };
        if !self.question_kind.is_empty() && self.question_chat == path {
            return shape(&self.question_request);
        }
        for q in &self.waiting_questions {
            if q.chat == path {
                return shape(&q.request);
            }
        }
        VariantMap::new()
    }

    pub fn chat_question_kind(&self, path: &str) -> String {
        self.chat_question(path)
            .get("kind")
            .map(Variant::to_qstring)
            .unwrap_or_default()
    }

    pub fn chat_question_title(&self, path: &str) -> String {
        self.chat_question(path)
            .get("title")
            .map(Variant::to_qstring)
            .unwrap_or_default()
    }

    pub fn chat_question_options(&self, path: &str) -> Vec<String> {
        self.chat_question(path)
            .get("options")
            .map(Variant::to_string_list)
            .unwrap_or_default()
    }

    pub fn answer_chat(&mut self, path: &str, option: &str) {
        if self.engine.is_none() || path.is_empty() {
            return;
        }
        if !self.question_kind.is_empty() && self.question_chat == path {
            self.answer_choice(option);
            return;
        }
        let Some(pos) = self.waiting_questions.iter().position(|q| q.chat == path) else {
            return;
        };
        if self.waiting_questions[pos]
            .request
            .get("kind")
            .map(Variant::to_qstring)
            .as_deref()
            == Some("choose")
        {
            let opts = self.waiting_questions[pos]
                .request
                .get("options")
                .map(Variant::to_string_list)
                .unwrap_or_default();
            if !opts.iter().any(|o| o == option) {
                return;
            }
        }
        let q = self.waiting_questions.remove(pos);
        self.chat_question_serial += 1;
        self.events.push(ExtensionsEvent::ChatQuestionsChanged);
        let r = self.resume_call(q.call, &vtext(option));
        self.handle_result(r);
        self.show_waiting_question();
        if self.reconcile_pending && !self.is_waiting() {
            self.reconcile();
        }
    }

    fn answer(&mut self, value: Variant) {
        if self.engine.is_none() || self.question_kind.is_empty() {
            return;
        }
        let call = std::mem::replace(&mut self.question_call, 0);
        self.question_kind.clear();
        self.question_title.clear();
        self.question_options.clear();
        self.question_chat.clear();
        self.question_request.clear();
        self.events.push(ExtensionsEvent::QuestionChanged);
        let r = self.resume_call(call, &value);
        self.handle_result(r);
        self.show_waiting_question();
        if self.reconcile_pending && !self.is_waiting() {
            self.reconcile();
        }
    }

    fn resume_call(&mut self, call: i64, value: &Variant) -> CallResult {
        let chat = self
            .calls
            .get(&call)
            .map(|c| c.chat.clone())
            .unwrap_or_default();
        let prev_chat = {
            let mut b = self.bridge.borrow_mut();
            std::mem::replace(&mut b.status_chat, chat)
        };
        let r = self.call_engine(|e| e.resume_call(call, value));
        self.bridge.borrow_mut().status_chat = prev_chat;
        r
    }

    pub fn answer_text(&mut self, text: &str) {
        self.answer(vtext(text));
    }

    pub fn answer_choice(&mut self, option: &str) {
        if self.question_kind == "choose" && !self.question_options.iter().any(|o| o == option) {
            return;
        }
        self.answer(vtext(option));
    }

    pub fn answer_form(&mut self) {
        let values = self.fields.values();
        self.answer(Variant::Map(values));
    }

    pub fn cancel_question(&mut self) {
        if self.question_kind.is_empty() {
            return;
        }
        let kind = self.question_kind.clone();
        self.answer(if kind == "ask" {
            vtext("")
        } else {
            Variant::Null
        });
    }

    // ---- AI & chat partners ---------------------------------------------------------------------

    fn stop_ai_requests(&mut self) {
        let pending: Vec<Pending> = self.ai_requests.drain().map(|(_, p)| p).collect();
        for p in pending {
            p.stop();
        }
        if self.ai_pending > 0 {
            self.ai_pending = 0;
            self.events.push(ExtensionsEvent::AiPendingChanged);
        }
    }

    fn dispatch_ai(&mut self, call: i64, table: &VariantMap) {
        let loader_rc = self.ai_pictures.clone();
        let loader_closure = |name: &str| -> Result<brulion_ai::Image, String> {
            match &loader_rc {
                Some(loader) => loader.load_picture(name),
                None => Err("pictures are not available here".into()),
            }
        };
        let image_loader: Option<ImageLoader<'_>> = if self.ai_pictures.is_some() {
            Some(&loader_closure)
        } else {
            None
        };
        let request = match request_from(table, image_loader) {
            Ok(req) => req,
            Err(err) => {
                let mut reply = VariantMap::new();
                reply.insert("error".into(), vtext(err));
                let r = self.resume_call(call, &Variant::Map(reply));
                self.handle_result(r);
                return;
            }
        };

        let ctx = self.calls.get(&call).cloned().unwrap_or_default();
        if ctx.chat.is_empty() {
            if ctx.console {
                self.console.append(
                    "info",
                    tr!("brulion::shell::WorkspaceExtensions", "Asking AI…"),
                    "",
                );
            } else {
                self.emit_message(
                    tr!("brulion::shell::WorkspaceExtensions", "Asking AI…"),
                    "info",
                );
            }
        }

        let generation = self.generation;
        let inbox_done = self.ai_inbox.clone();
        let done: DoneCallback = Box::new(move |reply: &Reply| {
            let mut q = inbox_done.lock().unwrap_or_else(|e| e.into_inner());
            q.push(AiInboxItem::CallReply {
                generation,
                call,
                reply: reply.clone(),
            });
        });

        let partial: Option<PartialCallback> = if !ctx.chat.is_empty() {
            let inbox_part = self.ai_inbox.clone();
            let chat = ctx.chat.clone();
            Some(Arc::new(move |p: &Partial| {
                let mut q = inbox_part.lock().unwrap_or_else(|e| e.into_inner());
                q.push(AiInboxItem::Partial {
                    generation,
                    chat: chat.clone(),
                    text: p.text.clone(),
                    thoughts: p.thoughts.clone(),
                });
            }))
        } else {
            None
        };

        self.ai_pending += 1;
        self.events.push(ExtensionsEvent::AiPendingChanged);
        let pending = self
            .ai_client
            .send(&self.ai_settings, &request, done, partial);
        self.ai_requests.insert(call, pending);
        self.poll_ai();
    }

    /// Process any AI partial or final replies delivered by the AI client/local runner.
    pub fn poll_ai(&mut self) {
        let items = {
            let mut q = self.ai_inbox.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut *q)
        };
        for item in items {
            match item {
                AiInboxItem::Partial {
                    generation,
                    chat,
                    text,
                    thoughts,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.events.push(ExtensionsEvent::ChatPartial {
                        chat,
                        text,
                        thoughts,
                    });
                }
                AiInboxItem::CallReply {
                    generation,
                    call,
                    reply,
                } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.ai_requests.remove(&call);
                    self.ai_pending = self.ai_pending.saturating_sub(1);
                    self.events.push(ExtensionsEvent::AiPendingChanged);
                    if !self.calls.contains_key(&call) {
                        continue;
                    }
                    if self.engine.is_none() {
                        if let Some(ctx) = self.calls.remove(&call)
                            && !ctx.chat.is_empty()
                        {
                            self.events.push(ExtensionsEvent::ChatFailed {
                                chat: ctx.chat,
                                error: tr!(
                                    "brulion::shell::WorkspaceExtensions",
                                    "The AI assistant was loaded again meanwhile: try again."
                                ),
                            });
                        }
                        continue;
                    }
                    let answer = Variant::Map(reply.to_variant());
                    let r = self.resume_call(call, &answer);
                    self.handle_result(r);
                }
                AiInboxItem::TestReply { generation, reply } => {
                    if generation != self.generation {
                        continue;
                    }
                    self.ai_pending = self.ai_pending.saturating_sub(1);
                    self.events.push(ExtensionsEvent::AiPendingChanged);
                    if reply.ok {
                        let simplified = brulion_qt::simplified(&reply.text);
                        let snippet = left(&simplified, 80);
                        self.emit_message(
                            tr!(
                                "brulion::shell::WorkspaceExtensions",
                                "AI answers (%1): %2",
                                reply.model,
                                snippet
                            ),
                            "success",
                        );
                    } else {
                        self.emit_message(
                            tr!("brulion::shell::WorkspaceExtensions", "AI: %1", reply.error),
                            "error",
                        );
                    }
                }
            }
        }
    }

    pub fn test_ai(&mut self) {
        let mut req = Request {
            messages: vec![text_message("user", "Say OK.")],
            max_tokens: 1024,
            ..Request::default()
        };
        if self.ai_settings.provider == "anthropic" || self.ai_settings.provider == "local" {
            req.effort = "low".into();
        }
        self.ai_pending += 1;
        self.events.push(ExtensionsEvent::AiPendingChanged);
        let generation = self.generation;
        let inbox = self.ai_inbox.clone();
        let done: DoneCallback = Box::new(move |reply: &Reply| {
            let mut q = inbox.lock().unwrap_or_else(|e| e.into_inner());
            q.push(AiInboxItem::TestReply {
                generation,
                reply: reply.clone(),
            });
        });
        let _ = self.ai_client.send(&self.ai_settings, &req, done, None);
        self.poll_ai();
    }

    /// Available chat partners (`[{id, label, extension, name}]`).
    pub fn chat_partners(&self) -> Vec<Variant> {
        let mut out = Vec::new();
        for c in self.commands() {
            if !c.chat {
                continue;
            }
            out.push(vmap([
                ("id", vtext(format!("{}/{}", c.extension, c.name))),
                ("label", vtext(&c.label)),
                ("extension", vtext(&c.extension)),
                ("name", vtext(&c.name)),
            ]));
        }
        out
    }

    pub fn partner_label(&self, partner: &str) -> String {
        for c in self.commands() {
            if c.chat && format!("{}/{}", c.extension, c.name) == partner {
                return c.label;
            }
        }
        partner.to_string()
    }

    /// Start a chat partner turn (`runChat`).
    pub fn run_chat(
        &mut self,
        path: &str,
        partner: &str,
        messages: Vec<Variant>,
        context: &VariantMap,
    ) {
        let (ext, cmd) = if partner.is_empty() {
            ("asystent", "chat")
        } else if let Some((e, c)) = partner.split_once('/') {
            (e, c)
        } else {
            (partner, "chat")
        };
        let loaded = self.engine.as_ref().is_some_and(|e| e.is_loaded(ext));
        if !loaded {
            let error = if ext == "asystent" {
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "The AI assistant is off: switch it on in Settings → AI."
                )
            } else {
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "The chat partner “%1” is not running: switch its extension on, or choose another partner.",
                    partner
                )
            };
            self.events.push(ExtensionsEvent::ChatFailed {
                chat: path.to_string(),
                error,
            });
            return;
        }
        let mut ctx = context.clone();
        ctx.insert("messages".into(), Variant::List(messages));
        self.current = CallContext {
            extension: ext.to_string(),
            chat: path.to_string(),
            ..CallContext::default()
        };
        let prev_chat = {
            let mut b = self.bridge.borrow_mut();
            std::mem::replace(&mut b.status_chat, path.to_string())
        };
        let r = self.call_engine(|e| e.run_command(ext, cmd, &ctx));
        self.bridge.borrow_mut().status_chat = prev_chat;
        self.handle_result(r);
        self.current = CallContext::default();
    }

    pub fn stop_chat(&mut self, path: &str) {
        let call_ids: Vec<i64> = self
            .calls
            .iter()
            .filter(|(_, c)| c.chat == path)
            .map(|(id, _)| *id)
            .collect();
        for call in call_ids {
            if let Some(pending) = self.ai_requests.remove(&call) {
                pending.stop();
                self.ai_pending = self.ai_pending.saturating_sub(1);
                self.events.push(ExtensionsEvent::AiPendingChanged);
            }
            if let Some(engine) = &self.engine {
                engine.cancel_call(call);
            }
            self.calls.remove(&call);
            if self.question_call == call && !self.question_kind.is_empty() {
                self.question_call = 0;
                self.question_kind.clear();
                self.question_title.clear();
                self.question_options.clear();
                self.question_chat.clear();
                self.question_request.clear();
                self.events.push(ExtensionsEvent::QuestionChanged);
                self.show_waiting_question();
            }
        }
        let before = self.waiting_questions.len();
        self.waiting_questions.retain(|q| q.chat != path);
        if self.waiting_questions.len() != before {
            self.chat_question_serial += 1;
            self.events.push(ExtensionsEvent::ChatQuestionsChanged);
        }
    }

    fn chat_result(&mut self, path: &str, r: &CallResult) {
        match r.status {
            Status::Ok => {
                let text = match &r.value {
                    Variant::String(s) => s.trim().to_string(),
                    _ => String::new(),
                };
                if text.is_empty() {
                    self.events.push(ExtensionsEvent::ChatFailed {
                        chat: path.to_string(),
                        error: tr!(
                            "brulion::shell::WorkspaceExtensions",
                            "The AI assistant gave no answer."
                        ),
                    });
                } else {
                    self.events.push(ExtensionsEvent::ChatAnswered {
                        chat: path.to_string(),
                        text,
                    });
                }
            }
            Status::NotFound => {
                self.events.push(ExtensionsEvent::ChatFailed {
                    chat: path.to_string(),
                    error: tr!(
                        "brulion::shell::WorkspaceExtensions",
                        "The AI assistant is off: switch it on in Settings → AI."
                    ),
                });
            }
            Status::Timeout => {
                self.events.push(ExtensionsEvent::ChatFailed {
                    chat: path.to_string(),
                    error: tr!(
                        "brulion::shell::WorkspaceExtensions",
                        "The extension took too long and was stopped."
                    ),
                });
            }
            Status::OutOfMemory => {
                self.events.push(ExtensionsEvent::ChatFailed {
                    chat: path.to_string(),
                    error: tr!(
                        "brulion::shell::WorkspaceExtensions",
                        "The extension needed too much memory and was stopped."
                    ),
                });
            }
            _ => {
                log::warn!("AI chat: {}", r.error);
                self.console.append("error", &r.error, "");
                let first = first_line(&r.error);
                let error = if let Some(idx) = first.find("brulion.ai: ") {
                    tr!(
                        "brulion::shell::WorkspaceExtensions",
                        "AI: %1",
                        &first[idx + 6..]
                    )
                } else {
                    tr!(
                        "brulion::shell::WorkspaceExtensions",
                        "The extension failed: %1",
                        first
                    )
                };
                self.events.push(ExtensionsEvent::ChatFailed {
                    chat: path.to_string(),
                    error,
                });
            }
        }
        self.events.push(ExtensionsEvent::Changed);
    }

    // ---- countdown timers & platform alarms -----------------------------------------------------

    pub fn start_rest(&mut self, seconds: i64, label: &str) {
        self.start_timer_for(
            "silownia",
            TimerSpec {
                seconds,
                label: label.to_string(),
                message: String::new(),
            },
        );
    }

    pub fn start_timer_for(&mut self, extension: &str, mut spec: TimerSpec) {
        spec.seconds = spec.seconds.max(1);
        let end_ms = self.clock.utc_ms() + spec.seconds * 1000;
        let mut timer = RunningTimer {
            remaining: spec.seconds,
            end_ms,
            native: false,
            spec: spec.clone(),
        };
        if let Some(arm) = self.timer_arm.clone()
            && self.vault.is_some()
        {
            let notification = self.timer_notification(extension, &timer);
            timer.native = arm.borrow_mut()(&notification);
        }
        self.timers.insert(extension.to_string(), timer);
        self.store_timers();
        if extension == "silownia" {
            self.rest_total = spec.seconds;
            self.rest_remaining = spec.seconds;
            self.rest_label = if spec.label.is_empty() {
                tr!("brulion::shell::WorkspaceExtensions", "Rest")
            } else {
                spec.label
            };
            self.events.push(ExtensionsEvent::RestChanged);
        }
        self.rest_timer_active = true;
        self.start_timer(ExtensionTimer::RestTick, 250, true);
        self.events.push(ExtensionsEvent::TimersChanged);
    }

    pub fn stop_rest(&mut self) {
        self.stop_timer("silownia");
    }

    pub fn stop_timer(&mut self, extension: &str) {
        if self.timers.remove(extension).is_none() {
            return;
        }
        if let Some(cancel) = self.timer_cancel.clone()
            && self.vault.is_some()
        {
            let id = self.timer_notification_id(extension);
            cancel.borrow_mut()(&id);
        }
        self.store_timers();
        if extension == "silownia" {
            self.rest_remaining = 0;
            self.events.push(ExtensionsEvent::RestChanged);
        }
        if self.timers.is_empty() {
            self.rest_timer_active = false;
            self.stop_timer_event(ExtensionTimer::RestTick);
        }
        self.events.push(ExtensionsEvent::TimersChanged);
    }

    pub fn timers(&self) -> Vec<Variant> {
        let mut running: Vec<(&String, &RunningTimer)> = self.timers.iter().collect();
        running.sort_by(|a, b| a.1.end_ms.cmp(&b.1.end_ms).then_with(|| a.0.cmp(b.0)));
        running
            .into_iter()
            .map(|(extension, t)| {
                let name = self.title(extension);
                let label = if t.spec.label.is_empty() {
                    name.clone()
                } else {
                    t.spec.label.clone()
                };
                let text = format!("{}:{:02}", t.remaining / 60, t.remaining % 60);
                vmap([
                    ("extension", vtext(extension)),
                    ("title", vtext(name)),
                    ("label", vtext(label)),
                    ("remaining", Variant::Int(t.remaining)),
                    ("total", Variant::Int(t.spec.seconds)),
                    ("text", vtext(text)),
                ])
            })
            .collect()
    }

    pub fn tick_rest(&mut self) {
        let now_ms = self.clock.utc_ms();
        let mut changed_any = false;
        let mut ended: Vec<String> = Vec::new();
        for (ext, t) in &mut self.timers {
            let left_secs = (t.end_ms - now_ms + 999) / 1000;
            if left_secs <= 0 {
                ended.push(ext.clone());
                continue;
            }
            if left_secs != t.remaining {
                t.remaining = left_secs;
                changed_any = true;
                if ext == "silownia" {
                    self.rest_remaining = left_secs;
                    self.events.push(ExtensionsEvent::RestChanged);
                }
            }
        }
        ended.sort();
        for ext in &ended {
            self.timer_ended(ext);
        }
        if self.timers.is_empty() {
            self.rest_timer_active = false;
            self.stop_timer_event(ExtensionTimer::RestTick);
        }
        if changed_any && ended.is_empty() {
            self.events.push(ExtensionsEvent::TimersChanged);
        }
    }

    fn timer_ended(&mut self, extension: &str) {
        let Some(t) = self.timers.remove(extension) else {
            return;
        };
        self.store_timers();
        if extension == "silownia" {
            self.rest_remaining = 0;
            self.events.push(ExtensionsEvent::RestChanged);
        }
        self.events.push(ExtensionsEvent::TimersChanged);
        let label = if t.spec.label.is_empty() {
            self.title(extension)
        } else {
            t.spec.label.clone()
        };
        let (heading, body) = self.timer_words(extension, &t.spec);
        if !t.native {
            if let Some(cancel) = self.timer_cancel.clone()
                && self.vault.is_some()
            {
                let id = self.timer_notification_id(extension);
                cancel.borrow_mut()(&id);
            }
            if let Some(notify) = self.notifier.clone() {
                notify.borrow_mut()(&heading, &body);
            }
        }
        let msg = if !t.spec.message.is_empty() {
            t.spec.message.clone()
        } else {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "%1 is over: %2",
                label,
                body
            )
        };
        self.emit_message(msg, "info");
        let mut arg = VariantMap::new();
        arg.insert("label".into(), vtext(&t.spec.label));
        arg.insert("seconds".into(), Variant::Int(t.spec.seconds));
        arg.insert("late".into(), Variant::Bool(false));
        self.run_hooks("timer", &arg, extension);
    }

    pub fn timer_notification_id(&self, extension: &str) -> String {
        let vault_id = self
            .vault
            .as_ref()
            .map(|v| v.borrow().id().to_string())
            .unwrap_or_default();
        format!("brulion-timer:{vault_id}:{extension}")
    }

    fn timer_words(&self, extension: &str, spec: &TimerSpec) -> (String, String) {
        let label = if spec.label.is_empty() {
            self.title(extension)
        } else {
            spec.label.clone()
        };
        let body = if !spec.message.is_empty() {
            spec.message.clone()
        } else if extension == "silownia" {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "Time for the next set."
            )
        } else {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "The timer of %1 has ended.",
                self.title(extension)
            )
        };
        (
            tr!("brulion::shell::WorkspaceExtensions", "%1 is over", label),
            body,
        )
    }

    fn timer_notification(&self, extension: &str, timer: &RunningTimer) -> ScheduledNotification {
        let id = self.timer_notification_id(extension);
        let ts = Timestamp::from_millisecond(timer.end_ms).unwrap_or(Timestamp::UNIX_EPOCH);
        let at = ts.to_zoned_datetime(self.clock.time_zone());
        let (heading, body) = self.timer_words(extension, &timer.spec);
        let mut n = ScheduledNotification::new(&id, at);
        n.native_id = native_id_for(&id);
        n.title = left(&heading, brulion_reminders::MAX_TITLE_LENGTH).to_string();
        n.body = body;
        n.vault = self
            .vault
            .as_ref()
            .map(|v| v.borrow().id().to_string())
            .unwrap_or_default();
        n
    }

    fn store_timers(&mut self) {
        let Some(vault) = &self.vault else { return };
        let mut v = vault.borrow_mut();
        let store = v.store();
        let mut obj = JsonObject::new();
        for (ext, t) in &self.timers {
            let mut item = JsonObject::new();
            item.insert("label", t.spec.label.as_str());
            item.insert("message", t.spec.message.as_str());
            item.insert("seconds", t.spec.seconds);
            item.insert("end", t.end_ms);
            item.insert("native", t.native);
            obj.insert(ext.as_str(), JsonValue::Object(item));
        }
        if obj.is_empty() {
            store.remove(TIMERS_KEY);
        } else {
            store.set(TIMERS_KEY, JsonValue::Object(obj));
        }
    }

    fn load_timers(&mut self) {
        self.late_timers.clear();
        let stored = {
            let Some(vault) = &self.vault else { return };
            let v = vault.borrow();
            match v.store_ref().get(TIMERS_KEY) {
                JsonValue::Object(o) => o,
                _ => return,
            }
        };
        if stored.is_empty() {
            return;
        }
        let now_ms = self.clock.utc_ms();
        for (k, val) in stored.iter() {
            let Some(o) = val.as_object() else { continue };
            let ext = k.as_str().to_string();
            let spec = TimerSpec {
                label: left(&o.value("label").to_qstring(), 100).to_string(),
                message: left(&o.value("message").to_qstring(), 300).to_string(),
                seconds: o.value("seconds").to_integer().clamp(1, 86_400),
            };
            let end_ms = o.value("end").to_integer();
            if end_ms <= 0 || end_ms > now_ms + 86_400_000 + 60_000 {
                continue;
            }
            if end_ms <= now_ms {
                if now_ms - end_ms <= LATE_TIMER_MS {
                    self.late_timers.push((ext, spec));
                }
                continue;
            }
            let remaining = (end_ms - now_ms + 999) / 1000;
            let mut timer = RunningTimer {
                spec: spec.clone(),
                remaining,
                end_ms,
                native: o.value("native").to_bool(),
            };
            if let Some(arm) = self.timer_arm.clone() {
                let notification = self.timer_notification(&ext, &timer);
                timer.native = arm.borrow_mut()(&notification);
            }
            self.timers.insert(ext.clone(), timer);
            if ext == "silownia" {
                self.rest_total = spec.seconds;
                self.rest_remaining = remaining;
                self.rest_label = if spec.label.is_empty() {
                    tr!("brulion::shell::WorkspaceExtensions", "Rest")
                } else {
                    spec.label
                };
                self.events.push(ExtensionsEvent::RestChanged);
            }
        }
        self.store_timers();
        if !self.timers.is_empty() {
            self.rest_timer_active = true;
            self.start_timer(ExtensionTimer::RestTick, 250, true);
            self.events.push(ExtensionsEvent::TimersChanged);
        }
    }

    // ---- extension-defined settings (`brulion.settings`) ----------------------------------------

    pub fn settings_of(&self, extension: &str) -> Vec<Variant> {
        let Some(engine) = &self.engine else {
            return Vec::new();
        };
        let values = engine.setting_values(extension);
        let comma = decimal_comma(ui_locale_or(&self.language));
        engine
            .settings_of(extension)
            .into_iter()
            .map(|f| {
                let field = f.to_map();
                let key = field
                    .get("key")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                let current = values.get(&key).cloned().unwrap_or(Variant::Null);
                let mut row = VariantMap::new();
                row.insert("key".into(), vtext(&key));
                row.insert(
                    "label".into(),
                    vtext(
                        field
                            .get("label")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "kind".into(),
                    vtext(
                        field
                            .get("kind")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "description".into(),
                    vtext(
                        field
                            .get("description")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "step".into(),
                    Variant::Double(field.get("step").map(VariantExt::to_f64).unwrap_or(1.0)),
                );
                row.insert(
                    "unit".into(),
                    vtext(
                        field
                            .get("unit")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "options".into(),
                    Variant::StringList(
                        field
                            .get("options")
                            .map(Variant::to_string_list)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "placeholder".into(),
                    vtext(
                        field
                            .get("placeholder")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "multiline".into(),
                    Variant::Bool(field.get("multiline").is_some_and(VariantExt::to_bool)),
                );
                row.insert(
                    "secret".into(),
                    Variant::Bool(field.get("secret").is_some_and(VariantExt::to_bool)),
                );
                row.insert("hasMin".into(), Variant::Bool(field.contains_key("min")));
                row.insert("hasMax".into(), Variant::Bool(field.contains_key("max")));
                row.insert(
                    "min".into(),
                    Variant::Double(field.get("min").map(VariantExt::to_f64).unwrap_or(0.0)),
                );
                row.insert(
                    "max".into(),
                    Variant::Double(field.get("max").map(VariantExt::to_f64).unwrap_or(0.0)),
                );
                row.insert(
                    "command".into(),
                    vtext(
                        field
                            .get("command")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "buttonText".into(),
                    vtext(
                        field
                            .get("button")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "icon".into(),
                    vtext(
                        field
                            .get("icon")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert(
                    "tone".into(),
                    vtext(
                        field
                            .get("tone")
                            .map(Variant::to_qstring)
                            .unwrap_or_default(),
                    ),
                );
                row.insert("currentText".into(), vtext(current.to_qstring()));
                row.insert("currentNumber".into(), Variant::Double(current.to_f64()));
                row.insert("currentOn".into(), Variant::Bool(current.to_bool()));
                row.insert(
                    "display".into(),
                    vtext(format_number(current.to_f64(), comma)),
                );
                Variant::Map(row)
            })
            .collect()
    }

    pub fn settings_count(&self, extension: &str) -> usize {
        self.engine
            .as_ref()
            .map_or(0, |e| e.settings_of(extension).len())
    }

    pub fn set_setting(&mut self, extension: &str, key: &str, value: &Variant) -> bool {
        let (Some(engine), Some(host)) = (&self.engine, &self.host) else {
            return false;
        };
        let fields = engine.settings_of(extension);
        for f in fields {
            let field = f.to_map();
            if field.get("key").map(Variant::to_qstring).as_deref() != Some(key) {
                continue;
            }
            let kind = field
                .get("kind")
                .map(Variant::to_qstring)
                .unwrap_or_default();
            if kind == "button" || kind == "heading" {
                return false;
            }
            let stored = match kind.as_str() {
                "number" => {
                    let parsed = match value {
                        Variant::String(s) => {
                            let unit = field
                                .get("unit")
                                .map(Variant::to_qstring)
                                .unwrap_or_default();
                            parse_number(s, &unit)
                        }
                        Variant::Int(n) => Some(*n as f64),
                        Variant::Double(d) => Some(*d),
                        _ => None,
                    };
                    let Some(mut num) = parsed.filter(|n| n.is_finite()) else {
                        return false;
                    };
                    if let Some(min) = field.get("min") {
                        num = num.max(min.to_f64());
                    }
                    if let Some(max) = field.get("max") {
                        num = num.min(max.to_f64());
                    }
                    if num == num.floor() && num.abs() < 1e15 {
                        Variant::Int(num as i64)
                    } else {
                        Variant::Double(num)
                    }
                }
                "toggle" => Variant::Bool(value.to_bool()),
                "choice" => {
                    let s = value.to_qstring();
                    let opts = field
                        .get("options")
                        .map(Variant::to_string_list)
                        .unwrap_or_default();
                    if !opts.contains(&s) {
                        return false;
                    }
                    Variant::String(s)
                }
                _ => {
                    let s = value.to_qstring();
                    if utf16_len(&s) > QuestionLimits::SETTING_TEXT {
                        return false;
                    }
                    Variant::String(s)
                }
            };
            if host
                .borrow_mut()
                .set_setting(extension, key, &stored)
                .is_err()
            {
                return false;
            }
            self.drain_bridge();
            self.events.push(ExtensionsEvent::Changed);
            self.bump_revision();
            return true;
        }
        false
    }

    pub fn reset_settings(&mut self, extension: &str) {
        let Some(engine) = &self.engine else { return };
        let Some(host) = &self.host else { return };
        let keys: Vec<String> = engine
            .settings_of(extension)
            .into_iter()
            .filter_map(|f| {
                let k = f.to_map().get("key")?.to_qstring();
                (!k.is_empty()).then_some(k)
            })
            .collect();
        for key in keys {
            let _ = host
                .borrow_mut()
                .set_setting(extension, &key, &Variant::Null);
        }
        self.drain_bridge();
        self.events.push(ExtensionsEvent::Changed);
        self.bump_revision();
    }

    // ---- sharing between notebooks --------------------------------------------------------------

    pub fn copy_to_notebook(&mut self, path: &str, root: &str, replace: bool) -> String {
        let Some(entry) = self.page_at(path).cloned() else {
            return tr!(
                "brulion::shell::WorkspaceExtensions",
                "This page is no extension."
            );
        };
        let (Some(vault_rc), Some(index_rc)) = (self.vault.clone(), self.index.clone()) else {
            return tr!(
                "brulion::shell::WorkspaceExtensions",
                "This page is no extension."
            );
        };
        if root.is_empty()
            || brulion_qt::clean_path(root) == brulion_qt::clean_path(vault_rc.borrow().root_path())
        {
            return tr!(
                "brulion::shell::WorkspaceExtensions",
                "Choose another notebook."
            );
        }
        let Some(opener) = self.notebook_opener.clone() else {
            return tr!(
                "brulion::shell::WorkspaceExtensions",
                "Extensions cannot be copied here."
            );
        };
        let mut target = match opener.open_notebook(root) {
            Ok(v) => v,
            Err(err) => {
                return if err.is_empty() {
                    tr!(
                        "brulion::shell::WorkspaceExtensions",
                        "The notebook cannot be opened."
                    )
                } else {
                    err
                };
            }
        };
        let report = {
            let idx = index_rc.borrow();
            copy_extension(&idx, &entry.page.path, &mut target, replace)
        };
        if !report.error.is_empty() {
            return report.error;
        }
        if !report.conflicts.is_empty() {
            return "conflict".into();
        }
        for page in &report.pages {
            if self.is_approved(&page.hash) {
                approve_in_store(Some(target.store()), page);
            }
        }
        target.store().flush();
        let dir_name = dir_name_of(root);
        let msg = if report.written.is_empty() {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "%1 is in %2 already.",
                entry.page.title,
                dir_name
            )
        } else {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "%1 copied to %2 (%n page(s)).",
                entry.page.title,
                dir_name
            )
            .replace("%n", &report.written.len().to_string())
        };
        self.emit_message(msg, "success");
        String::new()
    }

    // ---- brulion.app & live code (`workspaceapp.cpp`) -------------------------------------------

    fn schedule_app_changed(&mut self) {
        if self.app_change_pending {
            return;
        }
        self.app_change_pending = true;
        self.start_timer(ExtensionTimer::AppChanged, 0, false);
    }

    /// Flush coalesced `AppChanged` notification (`scheduleAppChanged`'s zero-timer callback).
    pub fn flush_app_changed(&mut self) {
        if !self.app_change_pending {
            return;
        }
        self.app_change_pending = false;
        self.app_revision += 1;
        self.events.push(ExtensionsEvent::AppRevisionChanged);
        self.follow_view_replacements();
    }

    fn follow_view_replacements(&mut self) {
        let mut shown = Vec::new();
        if let Some(engine) = &self.engine {
            for builtin in replaceable_views() {
                if let Some(r) = engine.view_replacement(builtin) {
                    shown.push(Variant::Map(view_replacement_table(&r)));
                }
            }
        }
        if shown == self.shown_replacements {
            return;
        }
        self.shown_replacements = shown;
        self.events.push(ExtensionsEvent::ViewReplacementsChanged);
    }

    pub fn shown_route(&self, route: &VariantMap) -> VariantMap {
        let view = route
            .get("view")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if let Some(replacement) = self.engine.as_ref().and_then(|e| e.view_replacement(&view)) {
            replaced_route(route, &replacement)
        } else {
            route.clone()
        }
    }

    pub fn contributions(&self, slot: &str) -> Vec<Variant> {
        let Some(engine) = &self.engine else {
            return Vec::new();
        };
        engine
            .contributions(slot)
            .into_iter()
            .map(|c: Contribution| {
                let mut row = contribution_table(&c);
                for key in [
                    "icon", "tooltip", "tone", "command", "view", "page", "run", "insert",
                ] {
                    row.entry(key.into()).or_insert_with(|| vtext(""));
                }
                row.entry("params".into())
                    .or_insert_with(|| Variant::Map(VariantMap::new()));
                row.insert("title".into(), vtext(self.title(&c.extension)));
                row.insert("key".into(), vtext(format!("{}/{}", c.extension, c.id)));
                row.insert(
                    "live".into(),
                    Variant::Bool(self.live.contains_key(&c.extension)),
                );
                if row
                    .get("tooltip")
                    .map(Variant::to_qstring)
                    .unwrap_or_default()
                    .is_empty()
                {
                    row.insert("tooltip".into(), vtext(&c.label));
                }
                Variant::Map(row)
            })
            .collect()
    }

    pub fn contribution(&self, slot: &str, extension: &str, id: &str) -> VariantMap {
        for v in self.contributions(slot) {
            let row = v.to_map();
            if row.get("extension").map(Variant::to_qstring).as_deref() == Some(extension)
                && row.get("id").map(Variant::to_qstring).as_deref() == Some(id)
            {
                return row;
            }
        }
        VariantMap::new()
    }

    pub fn contributions_key(&self, slot: &str) -> String {
        let list = Variant::List(self.contributions(slot));
        to_json(&variant_to_json(&list), JsonFormat::Compact)
    }

    pub fn themes(&self) -> Vec<ThemeInfo> {
        self.engine.as_ref().map(Engine::themes).unwrap_or_default()
    }

    pub fn input_rules(&self) -> Vec<InputRule> {
        self.engine
            .as_ref()
            .map(Engine::input_rules)
            .unwrap_or_default()
    }

    pub fn tag_styles(&self) -> Vec<TagStyle> {
        self.engine
            .as_ref()
            .map(Engine::tag_styles)
            .unwrap_or_default()
    }

    pub fn view_replacements(&self) -> Vec<ViewReplacement> {
        self.engine
            .as_ref()
            .map(Engine::view_replacements)
            .unwrap_or_default()
    }

    pub fn route_changed(&mut self, route: &VariantMap) {
        let view = route
            .get("view")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if view.is_empty() {
            return;
        }
        let mut event = VariantMap::new();
        event.insert("view".into(), vtext(&view));
        event.insert(
            "previous".into(),
            vtext(
                self.last_route
                    .get("view")
                    .map(Variant::to_qstring)
                    .unwrap_or_default(),
            ),
        );
        let path = route
            .get("path")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if !path.is_empty() {
            event.insert("path".into(), vtext(&path));
            let np = self.note_params(&path);
            if let Some(page) = np.get("page") {
                event.insert("page".into(), page.clone());
            }
        }
        let date = route
            .get("date")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if !date.is_empty() {
            event.insert("date".into(), vtext(date));
        }
        if view == "extension" {
            event.insert(
                "extension".into(),
                vtext(
                    route
                        .get("extension")
                        .map(Variant::to_qstring)
                        .unwrap_or_default(),
                ),
            );
            event.insert(
                "name".into(),
                vtext(
                    route
                        .get("name")
                        .map(Variant::to_qstring)
                        .unwrap_or_default(),
                ),
            );
        }
        self.last_route = route.clone();
        self.route_event = event;
        self.start_timer(ExtensionTimer::RouteHooks, 150, false);
    }

    pub fn run_route_hooks(&mut self) {
        if self
            .engine
            .as_ref()
            .is_none_or(|e| e.hooks("route").is_empty())
            || self.route_event.is_empty()
        {
            return;
        }
        let event = std::mem::take(&mut self.route_event);
        self.run_hooks("route", &event, "");
    }

    /// Load temporary live code for a remote client (`loadLive` in `workspaceapp.cpp`).
    pub fn load_live(
        &mut self,
        id: &str,
        source: &str,
        permissions: &[String],
        title: &str,
        who: &str,
    ) -> VariantMap {
        if !is_live_id(id) {
            return map_from([
                ("ok", Variant::Bool(false)),
                (
                    "error",
                    vtext(
                        "an id is lower-case letters, digits, - and _ (at most 64), as a page's id",
                    ),
                ),
            ]);
        }
        if self.vault.is_none() || self.index.is_none() {
            return map_from([
                ("ok", Variant::Bool(false)),
                ("error", vtext("no notebook is open")),
            ]);
        }
        let mut unknown = Vec::new();
        let canonical = permissions_from(permissions, Some(&mut unknown));
        if !unknown.is_empty() {
            return map_from([
                ("ok", Variant::Bool(false)),
                (
                    "error",
                    vtext(format!("unknown permission: {}", unknown.join(", "))),
                ),
            ]);
        }
        let replaced = self.live.contains_key(id);
        let previous = self.live.get(id).cloned();
        self.live.insert(
            id.to_string(),
            LiveEntry {
                source: source.to_string(),
                permissions: canonical.clone(),
                title: title.trim().to_string(),
                who: who.to_string(),
                error: String::new(),
                error_line: None,
            },
        );
        self.last_good.remove(id);
        self.reconcile();

        let entry = self.live[id].clone();
        let name = if entry.title.is_empty() {
            id.to_string()
        } else {
            entry.title.clone()
        };
        let mut out = VariantMap::new();
        out.insert("ok".into(), Variant::Bool(entry.error.is_empty()));
        out.insert("id".into(), vtext(id));
        out.insert("replaced".into(), Variant::Bool(replaced));

        if !entry.error.is_empty() {
            out.insert("error".into(), vtext(&entry.error));
            if let Some(line) = entry.error_line {
                out.insert("line".into(), Variant::Int(line as i64 + 1));
            }
            if let Some(prev) = previous {
                self.live.insert(id.to_string(), prev);
            } else {
                self.live.remove(id);
            }
            self.reconcile();
            let client = who.strip_prefix("live:").unwrap_or(who);
            self.console.append(
                "error",
                tr!(
                    "brulion::shell::WorkspaceExtensions",
                    "%1 sent live code that failed: %2",
                    client,
                    entry.error
                ),
                name,
            );
            self.events.push(ExtensionsEvent::LiveChanged);
            return out;
        }

        let mut commands = Vec::new();
        let mut views = Vec::new();
        let mut hooks = Vec::new();
        let mut contributions = Vec::new();
        if let Some(engine) = &self.engine {
            for c in engine.commands() {
                if c.extension == id {
                    commands.push(vmap([("name", vtext(c.name)), ("label", vtext(c.label))]));
                }
            }
            for v in engine.views() {
                if v.extension == id {
                    views.push(vmap([
                        ("name", vtext(v.name)),
                        ("label", vtext(v.label)),
                        ("panel", vtext(v.panel)),
                    ]));
                }
            }
            for h in engine.hooks("") {
                if h.extension == id {
                    hooks.push(h.event);
                }
            }
            for c in engine.contributions("") {
                if c.extension == id {
                    contributions.push(Variant::Map(contribution_table(&c)));
                }
            }
            for t in engine.themes() {
                if t.extension == id {
                    out.insert("theme".into(), Variant::Map(theme_layer_table(&t.layer)));
                }
            }
            let rules: Vec<Variant> = engine
                .input_rules()
                .into_iter()
                .filter(|r| r.extension == id)
                .map(|r| Variant::Map(input_rule_table(&r)))
                .collect();
            let styles: Vec<Variant> = engine
                .tag_styles()
                .into_iter()
                .filter(|s| s.extension == id)
                .map(|s| Variant::Map(tag_style_table(&s)))
                .collect();
            if !rules.is_empty() {
                out.insert("inputRules".into(), Variant::List(rules));
            }
            if !styles.is_empty() {
                out.insert("tagStyles".into(), Variant::List(styles));
            }
            let replacements: Vec<Variant> = engine
                .view_replacements()
                .into_iter()
                .filter(|r| r.extension == id)
                .map(|r| Variant::Map(view_replacement_table(&r)))
                .collect();
            if !replacements.is_empty() {
                out.insert("replacedViews".into(), Variant::List(replacements));
            }
        }
        out.insert("commands".into(), Variant::List(commands));
        out.insert("views".into(), Variant::List(views));
        out.insert("hooks".into(), Variant::StringList(hooks));
        out.insert("contributions".into(), Variant::List(contributions));
        out.insert("permissions".into(), Variant::StringList(canonical));
        let client = who.strip_prefix("live:").unwrap_or(who);
        let msg = if replaced {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "%1 loaded new live code.",
                client
            )
        } else {
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "%1 loaded live code.",
                client
            )
        };
        self.console.append("info", msg, name);
        log::info!("extensions: live code {id} from {who}");
        self.events.push(ExtensionsEvent::LiveChanged);
        out
    }

    pub fn unload_live(&mut self, id: &str) -> bool {
        let Some(entry) = self.live.remove(id) else {
            return false;
        };
        let name = if entry.title.is_empty() {
            id.to_string()
        } else {
            entry.title
        };
        self.last_good.remove(id);
        self.reconcile();
        self.console.append(
            "info",
            tr!(
                "brulion::shell::WorkspaceExtensions",
                "Live code taken out."
            ),
            name,
        );
        self.events.push(ExtensionsEvent::LiveChanged);
        true
    }

    pub fn live_extensions(&self) -> Vec<Variant> {
        let mut ids: Vec<&String> = self.live.keys().collect();
        ids.sort();
        ids.into_iter()
            .map(|id| {
                let l = &self.live[id];
                let mut row = VariantMap::new();
                row.insert("id".into(), vtext(id));
                row.insert(
                    "title".into(),
                    vtext(if l.title.is_empty() { id } else { &l.title }),
                );
                row.insert("who".into(), vtext(&l.who));
                row.insert(
                    "permissions".into(),
                    Variant::StringList(l.permissions.clone()),
                );
                row.insert(
                    "state".into(),
                    vtext(if l.error.is_empty() {
                        "running"
                    } else {
                        "error"
                    }),
                );
                if !l.error.is_empty() {
                    row.insert("error".into(), vtext(&l.error));
                    if let Some(line) = l.error_line {
                        row.insert("line".into(), Variant::Int(line as i64 + 1));
                    }
                }
                Variant::Map(row)
            })
            .collect()
    }

    pub fn live_owner(&self, extension: &str) -> String {
        self.live
            .get(extension)
            .map(|l| l.who.clone())
            .unwrap_or_default()
    }

    /// Borrow-free lookup of a live extension's owner (safe to call from inside `on_app`
    /// callbacks while `WorkspaceExtensions` is running a Luau call).
    pub fn live_owner_lookup(&self) -> Rc<dyn Fn(&str) -> String> {
        let bridge = self.bridge.clone();
        Rc::new(move |ext: &str| {
            bridge
                .borrow()
                .live_owners
                .get(ext)
                .cloned()
                .unwrap_or_default()
        })
    }

    pub fn evaluate_for(&mut self, code: &str, extension: &str) -> VariantMap {
        if code.trim().is_empty() {
            return map_from([("ok", Variant::Bool(false)), ("error", vtext("no code"))]);
        }
        if !self.ensure_console() {
            return map_from([
                ("ok", Variant::Bool(false)),
                ("error", vtext("no notebook is open")),
            ]);
        }
        let env = if extension.is_empty() {
            CONSOLE_ID
        } else {
            extension
        };
        if !self.engine.as_ref().is_some_and(|e| e.is_loaded(env)) {
            return map_from([
                ("ok", Variant::Bool(false)),
                ("error", vtext(format!("no extension “{extension}” runs"))),
            ]);
        }
        if self.is_engine_running() {
            return map_from([
                ("ok", Variant::Bool(false)),
                ("error", vtext("an extension's call runs: try again")),
            ]);
        }
        let source = if extension.is_empty() {
            tr!("brulion::shell::WorkspaceExtensions", "live")
        } else {
            self.title(extension)
        };
        self.console.append("input", code.trim(), source);

        self.bridge.borrow_mut().print_capture = Some(Vec::new());
        self.current = CallContext {
            console: true,
            ..CallContext::default()
        };
        let mut r = self.call_engine(|e| e.evaluate(env, code, "live"));
        self.current = CallContext::default();
        let printed = self
            .bridge
            .borrow_mut()
            .print_capture
            .take()
            .unwrap_or_default();

        if r.status == Status::Suspended {
            if let Some(engine) = &self.engine {
                engine.cancel_call(r.call);
            }
            r = CallResult {
                status: Status::Error,
                value: Variant::Null,
                error: "live:1: the code waits for a question or a model; a live evaluation cannot (run a command that does instead)".into(),
                call: 0,
            };
        }

        let mut out = VariantMap::new();
        out.insert("ok".into(), Variant::Bool(r.ok()));
        out.insert("printed".into(), Variant::StringList(printed));
        if r.ok() {
            if !r.value.is_null() {
                out.insert("value".into(), r.value.clone());
            }
            self.console.append(
                "result",
                if r.value.is_null() {
                    String::new()
                } else {
                    r.value.to_qstring()
                },
                "",
            );
        } else {
            let message = if !r.error.is_empty() {
                r.error.clone()
            } else if r.status == Status::Timeout {
                "the code took too long".into()
            } else {
                "the code failed".into()
            };
            let first = first_line(&message).to_string();
            out.insert("error".into(), vtext(&first));
            if message.contains('\n') {
                out.insert("traceback".into(), vtext(&message));
            }
            if let Some(line) = error_line("live", &message) {
                out.insert("line".into(), Variant::Int(line as i64 + 1));
            }
            self.console.append("error", first, "");
        }
        self.refresh_list();
        self.events.push(ExtensionsEvent::CommandsChanged);
        self.events.push(ExtensionsEvent::Changed);
        self.bump_revision();
        out
    }

    // ---- helpers --------------------------------------------------------------------------------

    pub(crate) fn emit_message(&mut self, text: impl Into<String>, tone: &str) {
        self.events.push(ExtensionsEvent::Message {
            text: text.into(),
            tone: tone.to_string(),
        });
    }

    pub(crate) fn start_timer(&mut self, timer: ExtensionTimer, ms: i32, repeating: bool) {
        self.events.push(ExtensionsEvent::StartTimer {
            timer,
            ms,
            repeating,
        });
    }

    pub(crate) fn stop_timer_event(&mut self, timer: ExtensionTimer) {
        self.events.push(ExtensionsEvent::StopTimer { timer });
    }
}

// ---- free helpers -------------------------------------------------------------------------------

fn content_key(content: &str) -> [u8; 20] {
    let mut hasher = Sha1::new();
    hasher.update(content.as_bytes());
    hasher.finalize().into()
}

fn hex_of(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn load_key(e: &Extension) -> String {
    let mut input = String::new();
    input.push_str(&e.name);
    input.push('\n');
    input.push_str(&e.permissions.join(","));
    input.push('\n');
    input.push_str(&e.source_file);
    input.push('\n');
    if let Some(emb) = e.embedded_source {
        input.push_str(emb);
    } else {
        input.push_str(&e.source);
    }
    hex_of(&content_key(&input))
}

pub(crate) fn first_line(text: &str) -> &str {
    text.split('\n').next().unwrap_or("")
}

fn permission_text(p: &str) -> String {
    match p {
        "write" => tr!("brulion::shell::WorkspaceExtensions", "change notes"),
        "ai" => tr!("brulion::shell::WorkspaceExtensions", "use AI"),
        "app" => tr!("brulion::shell::WorkspaceExtensions", "change the app"),
        other => other.to_string(),
    }
}

fn translated_permissions(permissions: &[String]) -> Vec<String> {
    permissions.iter().map(|p| permission_text(p)).collect()
}

fn describe_type_problems(problems: &[TypeProblem], title: &str) -> String {
    problems
        .iter()
        .map(|p| {
            format!(
                "{title}:{}:{}: {} ({})",
                p.line, p.column, p.message, p.kind
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_live_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    id.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn is_lua_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Format a [`Variant`] as Luau would write it (`formatValue` in `workspaceextensions.cpp`).
pub fn format_value(v: &Variant, depth: usize) -> String {
    match v {
        Variant::Null => "nil".into(),
        Variant::Bool(b) => if *b { "true" } else { "false" }.into(),
        Variant::Int(n) => n.to_string(),
        Variant::Double(d) => brulion_qt::number_g(*d, 15),
        Variant::List(_) | Variant::StringList(_) => {
            if depth > 4 {
                return "{…}".into();
            }
            let list = v.to_list();
            let mut parts: Vec<String> = list
                .iter()
                .take(100)
                .map(|item| format_value(item, depth + 1))
                .collect();
            if list.len() > 100 {
                parts.push("…".into());
            }
            format!("{{{}}}", parts.join(", "))
        }
        Variant::Map(map) => {
            if depth > 4 {
                return "{…}".into();
            }
            let parts: Vec<String> = map
                .iter()
                .take(100)
                .map(|(k, val)| {
                    let key = if is_lua_identifier(k) {
                        k.clone()
                    } else {
                        format!("[\"{k}\"]")
                    };
                    format!("{key} = {}", format_value(val, depth + 1))
                })
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        other => {
            let text = other.to_qstring();
            if depth == 0 {
                text
            } else {
                format!("\"{text}\"")
            }
        }
    }
}

fn dir_name_of(root: &str) -> String {
    let clean = brulion_qt::clean_path(root);
    let trimmed = clean.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed).to_string()
}

fn map_from<const N: usize>(pairs: [(&str, Variant); N]) -> VariantMap {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}
