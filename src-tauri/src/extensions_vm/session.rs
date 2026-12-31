//! Vault-scoped sandboxed Luau/WASM VM session types and initialization.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use brulion_app_shell::{ExtensionContributionDto, one_line_label};
use brulion_extensions::appapi::{
    notebook_setting, notebook_setting_rows, notebook_setting_value, notebook_settings,
};
use brulion_extensions::notebookhost::{NotebookHost, Options as HostOptions, SeenPages};
use brulion_extensions::reactions::{Reactions, Step};
use brulion_extensions::{
    Engine, Extension, Host, TimerSpec, Variant, VariantExt, VariantMap, vtext,
};
use brulion_index::resolve::NameTable;
use brulion_index::{SharedPath, VaultIndex};
use brulion_notebook::dialect_config;
use brulion_vault::config::VAULT_CONFIG_PATH;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};
use brulion_wasm_plugins::{WasmEngine, WasmLimits, WasmPlugin};

use crate::backend::AppBackend;
use crate::extension_timers::{
    ExtNotificationEventDto, ExtensionNotifyLimiter, ExtensionTimerManager, TIMERS_KEY,
    resolve_notify_page_path,
};
use crate::ipc_server::{parse_ipc_image_command, resolve_command_id};
use crate::paths::{normalize_root_str, validate_root};
use crate::reactions::{ReactionFeed, Stopped};

use super::app_bridge::{
    AppHostBridge, DeviceSettingOutcome, PendingAppAction, validate_app_navigate,
};
use super::app_settings::{
    SAFE_DEVICE_SETTINGS, find_safe_device_setting, is_restricted_app_setting, nearest_name,
    validate_and_apply_notebook_setting, vault_config_variant_map,
};
use super::calls::{AiCall, CallCapture};
use super::convert::{builtin_name, normalize_locale};
use super::dto::{
    ExtConsoleHistoryDto, ExtConsoleLineDto, ExtTimerDto, ExtViewResultDto, LiveExtensionInfoDto,
    LiveExtensionSnapshot,
};
use super::policy::{index_vault_files, module_gate, source_fingerprint};
use super::{
    CONSOLE_EXT_ID, DEFAULT_VM_LIMITS, EnabledMap, MAX_CONSOLE_RING, MAX_REACTION_ASKS,
    MAX_REACTION_GROWTH, MAX_REACTION_WRITES, NOTIFY_SEQ, REACTION_WRITES_TIME, STOPPED_KEY,
    ViewParamsCache, is_builtin_id,
};

// ---------------------------------------------------------------------------
// Vault-scoped sandboxed Luau VM Session (runs on worker thread or unit tests)
// ---------------------------------------------------------------------------

/// Whether an extension's code may run on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RunState {
    /// Switched on and — for code that comes from the notebook — approved: loaded in the VM.
    Running,
    /// Switched off on this device: nothing of it is loaded.
    Off,
    /// Switched on, but this version of its code has no approval on this device.
    Approval,
    /// Switched on and approved, yet it cannot run (its errors say why).
    Blocked,
    /// Switched on and approved, but failed while loading in the VM.
    Error,
}

impl RunState {
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Off => "off",
            Self::Approval => "approval",
            Self::Blocked => "blocked",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct LoadedExtensionMeta {
    /// The id `extensions.list` gives it: a built-in's own ("silownia"), `wasm:<path>`,
    /// `page:<path>` or `file:<path>`.
    pub(super) id: String,
    pub(super) name: String,
    pub(super) description: String,
    pub(super) builtin: bool,
    pub(super) permissions: Vec<String>,
    pub(super) path: Option<String>,
    pub(super) errors: Vec<String>,
    /// The id a macro (`{{ext:licznik-slow/…}}`) names it by: the title's slug, "" for none.
    pub(super) alias: String,
    pub(super) state: RunState,
    /// A page that replaces a built-in runs under the built-in's id.
    pub(super) runs_as: Option<String>,
    /// Its code was loaded for this run (`app load`): the id it was loaded by and who sent it.
    pub(super) live: Option<(String, String)>,
}

impl LoadedExtensionMeta {
    /// Whether `name` is its id or its other name: live code of that name takes its place.
    pub(super) fn is_named(&self, name: &str) -> bool {
        self.id == name || (!self.alias.is_empty() && self.alias == name)
    }
}

/// What tells one version of live code from another: its source and what it may do.
pub(super) fn live_key(source: &str, permissions: &[String]) -> String {
    let mut permissions: Vec<&str> = permissions.iter().map(String::as_str).collect();
    permissions.sort_unstable();
    format!(
        "live:{}:{}",
        source_fingerprint(source),
        permissions.join(",")
    )
}

/// Code ready to be loaded into one of the two engines.
pub(super) enum ExtCode {
    Luau(Box<Extension>),
    /// Verified WASM binary (embedded or companion bytes already checked against device approval).
    Wasm(Box<WasmPlugin>),
    /// A built-in as shipped: its compiled WASM plugin when this build has one, else its Luau.
    Builtin(Box<Extension>),
}

/// One extension found in the notebook or built in, with what may be loaded of it.
pub(super) struct Candidate {
    pub(super) meta: LoadedExtensionMeta,
    /// `None`: nothing of it runs (switched off, not approved, nothing runnable).
    pub(super) code: Option<ExtCode>,
    /// What the loaded code is known by: the same key means the same code, kept as it is.
    pub(super) key: String,
}

/// An extension loaded in one of the engines.
#[derive(Debug, Clone)]
pub(super) struct LoadedRecord {
    pub(super) key: String,
    pub(super) permissions: Vec<String>,
    pub(super) error: Option<String>,
}

/// Everything outside the indexed notes that decides which code is loaded: when neither this
/// nor the notes nor the switches change, the loaded extensions stay as they are.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct LoadInputs {
    /// `.brulion/ext-approvals.json`, as it is on disk.
    pub(super) approvals: Vec<u8>,
    /// The built-ins' edited sources (`.brulion/extensions/<id>.luau`), by built-in id.
    pub(super) overrides: Vec<(String, String)>,
    /// Path, size and modification time of the notebook's `.luau` and `.wasm` files.
    pub(super) code_files: Vec<(String, i64, i64)>,
}

/// Bounded monotonic ring buffer of Luau console & extension output lines (`app console`).
#[derive(Debug, Default)]
pub(super) struct ConsoleLogBuffer {
    pub(super) last_n: u64,
    pub(super) lines: VecDeque<ExtConsoleLineDto>,
}

impl ConsoleLogBuffer {
    pub(super) fn push(&mut self, kind: &str, text: &str, source: &str) -> u64 {
        self.last_n = self.last_n.saturating_add(1);
        let n = self.last_n;
        if self.lines.len() >= MAX_CONSOLE_RING {
            self.lines.pop_front();
        }
        self.lines.push_back(ExtConsoleLineDto {
            n,
            kind: kind.to_owned(),
            text: text.to_owned(),
            source: source.to_owned(),
        });
        n
    }

    pub(super) fn query(&self, since: Option<u64>, limit: usize) -> ExtConsoleHistoryDto {
        let cap = limit.clamp(1, 1000);
        let first = self.lines.front().map_or(0, |l| l.n);
        let last = self.last_n;
        let lines: Vec<ExtConsoleLineDto> = match since {
            Some(s) => self
                .lines
                .iter()
                .filter(|l| l.n > s)
                .take(cap)
                .cloned()
                .collect(),
            None => {
                let skip = self.lines.len().saturating_sub(cap);
                self.lines.iter().skip(skip).cloned().collect()
            }
        };
        let next = lines.last().map_or(last, |l| l.n);
        ExtConsoleHistoryDto {
            lines,
            next,
            first,
            last,
        }
    }
}

/// Live-loaded IPC Luau or WASM extension active for the current run (`app load`).
#[derive(Debug, Clone)]
pub(super) struct LiveOverride {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) source: String,
    pub(super) permissions: Vec<String>,
    pub(super) who: String,
    pub(super) wasm_base64: Option<String>,
    pub(super) wasm_bytes: Option<Vec<u8>>,
}

impl LiveOverride {
    pub(super) fn to_info(&self) -> LiveExtensionInfoDto {
        LiveExtensionInfoDto {
            id: self.id.clone(),
            title: self.title.clone(),
            who: self.who.clone(),
            permissions: self.permissions.clone(),
            state: "running".to_owned(),
            error: None,
        }
    }

    pub(super) fn to_snapshot(&self) -> LiveExtensionSnapshot {
        LiveExtensionSnapshot {
            id: self.id.clone(),
            title: self.title.clone(),
            source: self.source.clone(),
            permissions: self.permissions.clone(),
            who: self.who.clone(),
            wasm_base64: self.wasm_base64.clone(),
        }
    }
}

/// What the VM's sessions and the app read of each other without a request to the worker.
#[derive(Clone, Default)]
pub(super) struct SharedVmState {
    pub(super) console_log: Arc<Mutex<ConsoleLogBuffer>>,
    pub(super) live_registry: Arc<Mutex<LiveRegistryState>>,
    /// What `brulion.aiModel()` answers: the model of Settings → AI, as the last request found it.
    pub(super) ai_model: Arc<Mutex<VariantMap>>,
    /// Told after every request what the extensions react to.
    pub(super) feed: Arc<ReactionFeed>,
    /// What the extensions of the notebooks that were open wrote and showed in the last hour, by the
    /// notebook's folder: opening it again begins no new hour.
    pub(super) spent: Arc<Mutex<HashMap<String, (ReactionWrites, ExtensionNotifyLimiter)>>>,
    /// Live Tauri app host bridge serving `brulion.app` state, commands, device settings, and UI
    /// actions (attached lazily on the first request with an `AppHandle`).
    pub(super) host_bridge: Arc<Mutex<Option<Arc<dyn AppHostBridge>>>>,
}

/// Shared snapshot of active live IPC extensions and their UI contributions.
#[derive(Debug, Default)]
pub(super) struct LiveRegistryState {
    pub(super) extensions: BTreeMap<String, LiveExtensionInfoDto>,
    pub(super) contributions: Vec<ExtensionContributionDto>,
    /// The ids they run under ([`VmSession::live_run_id`]).
    pub(super) running_ids: Vec<String>,
}

/// The notebook a request runs in: its folder and the device state folder `AppShell` keeps for
/// it (`<app data>/vaults/<vault id>`, or the notebook's own `.brulion/state` without one — see
/// `brulion_app_shell::AppShell::device_state_dir`). The VM opens the notebook on that same
/// folder, so it reads and writes the one `store.json` the shell and `brulion-cli` use: the
/// extensions' settings (`extensions/settings/<id>`) among its keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmNotebook {
    /// The notebook's folder (absolute).
    pub root: String,
    /// The notebook's device state folder, as `AppShell` resolved it (absolute).
    pub device_state: String,
}

impl VmNotebook {
    /// The notebook open in `backend` with its device state folder; `None` without one.
    pub fn of_backend(backend: &AppBackend) -> Option<Self> {
        let root = backend.active_vault_path()?;
        // `AppShell` has a device state folder for every notebook it opened: without one the
        // notebook is not open there, and the VM must not run on a store of its own instead.
        let device_state = backend
            .device_state_dir()
            .filter(|dir| !dir.trim().is_empty())?;
        Some(Self {
            root: normalize_root_str(root),
            device_state: device_state.to_owned(),
        })
    }

    /// The notebook at `root` with its device state in its own `.brulion/state`, where
    /// `AppShell` keeps it without a data folder of its own (tests that do not look at it).
    #[cfg(test)]
    pub(super) fn in_notebook_state(root: &str) -> Self {
        let root = normalize_root_str(root);
        let device_state = format!("{}/.brulion/state", root.trim_end_matches('/'));
        Self { root, device_state }
    }
}

/// What the reactions of one extension wrote since `since`.
#[derive(Debug)]
pub(super) struct Written {
    pub(super) since: Instant,
    pub(super) writes: usize,
    pub(super) grown: usize,
    /// Requests to the model.
    pub(super) asked: usize,
}

/// How much reactions may write: nobody watches them, and what they are told of comes from a sync
/// too. A command or an action, which the user starts, has no such limit.
#[derive(Debug, Default)]
pub(super) struct ReactionWrites {
    /// Whether a reaction runs now.
    pub(super) counting: bool,
    /// Whether that one made a page.
    pub(super) made: bool,
    pub(super) of: HashMap<String, Written>,
    /// Who came to the end of what it may since the session looked last.
    pub(super) over: Vec<(String, Stopped)>,
}

impl ReactionWrites {
    /// `extension` writes a page that grows by `grown` bytes.
    pub(super) fn write(
        &mut self,
        extension: &str,
        grown: usize,
        now: Instant,
    ) -> Result<(), String> {
        if !self.counting {
            return Ok(());
        }
        let so_far = self.so_far(extension, now);
        let after = so_far.grown.saturating_add(grown);
        if so_far.writes >= MAX_REACTION_WRITES || after > MAX_REACTION_GROWTH {
            self.over.push((extension.to_owned(), Stopped::Writes));
            return Err(format!(
                "too much: the reactions of an extension make at most {MAX_REACTION_WRITES} \
                 writes and add at most {} MB in an hour",
                MAX_REACTION_GROWTH / 1_000_000
            ));
        }
        so_far.writes += 1;
        so_far.grown = after;
        Ok(())
    }

    /// A reaction of `extension` asks the model.
    pub(super) fn ask(&mut self, extension: &str, now: Instant) -> Result<(), String> {
        let so_far = self.so_far(extension, now);
        if so_far.asked >= MAX_REACTION_ASKS {
            self.over.push((extension.to_owned(), Stopped::Asks));
            return Err(format!(
                "too much: the reactions of an extension ask the model at most \
                 {MAX_REACTION_ASKS} times in an hour"
            ));
        }
        so_far.asked += 1;
        Ok(())
    }

    fn so_far(&mut self, extension: &str, now: Instant) -> &mut Written {
        let fresh = || Written {
            since: now,
            writes: 0,
            grown: 0,
            asked: 0,
        };
        let so_far = self.of.entry(extension.to_owned()).or_insert_with(fresh);
        if now.saturating_duration_since(so_far.since) >= REACTION_WRITES_TIME {
            *so_far = fresh();
        }
        so_far
    }
}

/// What a call that waits for an answer knew of the notebook.
pub(super) struct Parked {
    pub(super) extension: String,
    /// The notes as they were.
    pub(super) texts: HashMap<SharedPath, Arc<str>>,
    /// … and where the names of the notes led.
    pub(super) names: Arc<NameTable>,
    /// What it read, and has to read again already.
    pub(super) seen: SeenPages,
}

/// The timers extensions started, each with its extension (`None`: stopped).
type TimerCalls = Rc<RefCell<Vec<(String, Option<TimerSpec>)>>>;

pub(super) struct VmSession {
    pub(super) vault_root: String,
    /// The notebook's device state folder ([`VmNotebook::device_state`]).
    pub(super) device_state: String,
    pub(super) locale: String,
    pub(super) vault: Rc<RefCell<Vault>>,
    pub(super) index: Rc<RefCell<VaultIndex>>,
    pub(super) engine: Engine,
    pub(super) wasm_engine: WasmEngine,
    pub(super) capture: Rc<RefCell<CallCapture>>,
    pub(super) console_log: Arc<Mutex<ConsoleLogBuffer>>,
    pub(super) live_overrides: BTreeMap<String, LiveOverride>,
    pub(super) live_registry: Arc<Mutex<LiveRegistryState>>,
    pub(super) meta: Vec<LoadedExtensionMeta>,
    pub(super) last_view_params: ViewParamsCache,
    /// Last successful rendered view per `(ext_id, view_id)` so a suspended WASM call can keep
    /// displaying its view without re-entering a parked `wasmi` store.
    pub(super) last_rendered_views: HashMap<(String, String), ExtViewResultDto>,
    /// The extension each live suspended call `(call_id, is_wasm)` belongs to, and how often the
    /// command asked the model before it.
    pub(super) suspended_meta: HashMap<(i64, bool), (String, u32)>,
    /// The calls that wait for the model, by the id of their [`AiTicket`].
    pub(super) ai_calls: BTreeMap<u64, AiCall>,
    /// The switches of `extensions.list` (id → on), as the last request gave them.
    pub(super) enabled_map: EnabledMap,
    /// What is loaded and running in the engines, by id (failed loads are never inserted here).
    pub(super) loaded: HashMap<String, LoadedRecord>,
    /// Extensions whose latest code failed to load, tracked separately so they are not retried on
    /// every refresh while still excluded from `loaded` / `"running"`.
    pub(super) failed: HashMap<String, LoadedRecord>,
    /// The inputs the loaded set was made from (`None`: nothing loaded yet).
    pub(super) inputs: Option<LoadInputs>,
    /// The app gave its switches: what the user switched on is loaded.
    pub(super) switches_known: bool,
    /// Which reactions are to run, and of what.
    pub(super) reactions: Reactions,
    /// What happened to the notes while extensions ran that [`Self::reactions`] has yet to hear
    /// of.
    pub(super) steps: Rc<RefCell<Vec<Step>>>,
    pub(super) reaction_writes: Rc<RefCell<ReactionWrites>>,
    pub(super) shown: Rc<RefCell<ExtensionNotifyLimiter>>,
    pub(super) ext_titles: Rc<RefCell<HashMap<String, String>>>,
    /// The extensions whose reactions were stopped ([`Stopped`]), and why; kept in the device state.
    pub(super) stopped: BTreeMap<String, String>,
    /// The monotonic clock those answers are counted by (tests set another).
    pub(super) now: Box<dyn Fn() -> Instant>,
    /// The wall clock in epoch ms used by persistent timers and `brulion.notify` rate limiting
    /// (tests swap in a fake clock).
    pub(super) wall_now_ms: Rc<RefCell<Box<dyn Fn() -> i64>>>,
    /// What the user has yet to hear of that.
    pub(super) untold: Vec<String>,
    /// The calls that wait for an answer, by their number and engine.
    pub(super) parked: RefCell<HashMap<(i64, bool), Parked>>,
    /// [`NotebookHost::seen`].
    pub(super) seen: Rc<RefCell<SeenPages>>,
    /// Of the calls since the last [`Self::settle`].
    pub(super) timer_calls: TimerCalls,
    pub(super) timers: ExtensionTimerManager,
    /// Whether reactions may run ([`ReactionFeed::may_run`]).
    pub(super) feed: Arc<ReactionFeed>,
    /// Live app host bridge (when running inside the Tauri app).
    pub(super) host_bridge: Arc<Mutex<Option<Arc<dyn AppHostBridge>>>>,
}

impl VmSession {
    /// A session with every switch at its default: the built-ins on, the notebook's own
    /// extensions off.
    #[cfg(test)]
    pub(super) fn open(vault_root: &str, locale: &str) -> Result<Self, String> {
        Self::open_with(vault_root, locale, EnabledMap::new())
    }

    #[cfg(test)]
    pub(super) fn open_with(
        vault_root: &str,
        locale: &str,
        enabled_map: EnabledMap,
    ) -> Result<Self, String> {
        Self::open_notebook_with(
            &VmNotebook::in_notebook_state(vault_root),
            locale,
            enabled_map,
        )
    }

    #[cfg(test)]
    pub(super) fn open_notebook_with(
        notebook: &VmNotebook,
        locale: &str,
        enabled_map: EnabledMap,
    ) -> Result<Self, String> {
        Self::open_with_shared(
            notebook,
            locale,
            enabled_map,
            SharedVmState::default(),
            BTreeMap::new(),
        )
    }

    pub(super) fn open_with_shared(
        notebook: &VmNotebook,
        locale: &str,
        enabled_map: EnabledMap,
        shared: SharedVmState,
        live_overrides: BTreeMap<String, LiveOverride>,
    ) -> Result<Self, String> {
        let SharedVmState {
            console_log,
            live_registry,
            ai_model,
            feed,
            spent,
            host_bridge,
        } = shared;
        let root_path = validate_root(&notebook.root)?;
        let root_norm = normalize_root_str(&root_path.to_string_lossy());
        let device_state = notebook.device_state.trim();
        if device_state.is_empty() || !Path::new(device_state).is_absolute() {
            return Err(format!(
                "Cannot open vault for Luau VM: no device state folder for {root_norm}"
            ));
        }
        let lang = normalize_locale(Some(locale));

        let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
        let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
        // The device state `AppShell` uses for this notebook: one `store.json` (the extensions'
        // settings among its keys) and one version history for the shell, the VM and
        // `brulion-cli`.
        let mut vault_raw = Vault::new(&root_norm, device_state, fs, clock);
        // Whatever an extension stores (`brulion.setSetting`) is saved at once — merged with
        // the keys others saved in the meantime — so the shell and the next run read it.
        vault_raw.store().set_flush_delay(0);
        vault_raw.leave_outside_changes_to_another();
        vault_raw
            .open()
            .map_err(|e| format!("Cannot open vault for Luau VM: {e}"))?;

        let mut index_raw = VaultIndex::new(dialect_config(vault_raw.config()));
        index_raw.set_time_zone(jiff::tz::TimeZone::system());
        index_vault_files(&mut vault_raw, &mut index_raw);
        let _ = vault_raw.take_events();

        let vault = Rc::new(RefCell::new(vault_raw));
        let index = Rc::new(RefCell::new(index_raw));
        let capture = Rc::new(RefCell::new(CallCapture::default()));
        let steps = Rc::new(RefCell::new(Vec::new()));
        let (written, shown_before) = spent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&root_norm)
            .unwrap_or_default();
        let reaction_writes = Rc::new(RefCell::new(written));
        let shown = Rc::new(RefCell::new(shown_before));
        let stopped = vault.borrow().store_ref().get(STOPPED_KEY);
        let stopped = stopped.as_object().into_iter().flat_map(|kept| kept.iter());
        let stopped = stopped
            .map(|(id, why)| (id.as_str().to_string(), why.to_qstring()))
            .collect();
        let timer_calls = TimerCalls::default();
        let wall_now_ms: Rc<RefCell<Box<dyn Fn() -> i64>>> =
            Rc::new(RefCell::new(Box::new(|| {
                jiff::Timestamp::now().as_millisecond()
            })));
        let ext_titles = Rc::new(RefCell::new(HashMap::from([(
            CONSOLE_EXT_ID.to_owned(),
            "Luau console".to_owned(),
        )])));
        let timers = ExtensionTimerManager::from_store(
            &vault.borrow().store_ref().get(TIMERS_KEY),
            (wall_now_ms.borrow())(),
        );

        let mut host_raw = NotebookHost::new(
            Rc::clone(&vault),
            Rc::clone(&index),
            HostOptions {
                language: lang.clone(),
                ui_language: lang.clone(),
                update_index: true,
                max_blocks: 20_000,
                dry_run: false,
                module_allowed: Some(module_gate(root_norm.clone())),
                ..HostOptions::default()
            },
        );
        {
            let cap = Rc::clone(&capture);
            let ring = Arc::clone(&console_log);
            host_raw.on_log = Some(Box::new(move |ext, msg| {
                cap.borrow_mut().push_log(ext, msg);
                let src = if ext.is_empty() || ext == CONSOLE_EXT_ID {
                    "console"
                } else {
                    ext
                };
                ring.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push("print", msg, src);
            }));
        }
        {
            let cap = Rc::clone(&capture);
            let steps = Rc::clone(&steps);
            host_raw.on_written = Some(Box::new(move |ext, path| {
                cap.borrow_mut().push_mutated(path);
                steps.borrow_mut().push(Step::Written {
                    extension: ext.to_owned(),
                    path: path.to_owned(),
                });
            }));
        }
        {
            let writes = Rc::clone(&reaction_writes);
            host_raw.on_may_write = Some(Box::new(move |ext, grown| {
                writes.borrow_mut().write(ext, grown, Instant::now())
            }));
            let writes = Rc::clone(&reaction_writes);
            host_raw.on_made = Some(Box::new(move |_, _| writes.borrow_mut().made = true));
        }
        {
            let steps = Rc::clone(&steps);
            host_raw.on_outside_change = Some(Box::new(move |path, held, there| {
                steps.borrow_mut().push(Step::Outside {
                    path: path.to_owned(),
                    held,
                    there,
                });
            }));
        }
        {
            let cap = Rc::clone(&capture);
            let calls = Rc::clone(&timer_calls);
            host_raw.on_extension_timer = Some(Box::new(move |ext, spec| {
                calls
                    .borrow_mut()
                    .push((ext.to_owned(), (spec.seconds > 0).then(|| spec.clone())));
                let mut guard = cap.borrow_mut();
                if spec.seconds > 0 {
                    guard.last_timer = Some(ExtTimerDto {
                        extension_id: ext.to_owned(),
                        seconds: spec.seconds,
                        label: spec.label.clone(),
                        message: spec.message.clone(),
                    });
                } else {
                    guard.last_timer = None;
                }
            }));
        }
        {
            let cap = Rc::clone(&capture);
            let calls = Rc::clone(&timer_calls);
            host_raw.on_timer = Some(Box::new(move |ext, seconds, label| {
                calls.borrow_mut().push((
                    ext.to_owned(),
                    (seconds > 0).then(|| TimerSpec {
                        seconds,
                        label: label.to_owned(),
                        message: String::new(),
                    }),
                ));
                let mut guard = cap.borrow_mut();
                if seconds > 0 {
                    guard.last_timer = Some(ExtTimerDto {
                        extension_id: ext.to_owned(),
                        seconds,
                        label: label.to_owned(),
                        message: String::new(),
                    });
                } else {
                    guard.last_timer = None;
                }
            }));
        }
        {
            #[cfg(test)]
            let cap = Rc::clone(&capture);
            let shown = Rc::clone(&shown);
            let ext_titles_for_notify = Rc::clone(&ext_titles);
            let index_for_notify = Rc::clone(&index);
            let bridge_for_notify = Arc::clone(&host_bridge);
            let feed_for_notify = Arc::clone(&feed);
            let live_for_notify = Arc::clone(&live_registry);
            let wall_now_for_notify = Rc::clone(&wall_now_ms);
            let lang_for_notify = lang.clone();
            host_raw.on_notify = Some(Box::new(move |ext, spec| {
                if spec.text.trim().is_empty() {
                    return Err("empty".to_owned());
                }
                let is_live = live_for_notify
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .running_ids
                    .iter()
                    .any(|running| running == ext);
                if feed_for_notify.is_restricted()
                    && !is_builtin_id(ext)
                    && ext != CONSOLE_EXT_ID
                    && !is_live
                {
                    return Err("restricted mode".to_owned());
                }
                let Some(host) = bridge_for_notify
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone()
                else {
                    return Err("not available here".to_owned());
                };
                if host.is_locked() {
                    return Err("locked".to_owned());
                }
                if !host.extension_notifications_enabled() {
                    return Err("turned off".to_owned());
                }
                if !host.can_deliver_notifications() {
                    return Err("not available here".to_owned());
                }
                // Validate/resolve `page` before checking quota so a missing or traversal target
                // never burns one of the extension's 10 hourly slots.
                let page_raw = spec.page.trim();
                let (page, page_path) = if page_raw.is_empty() {
                    (None, None)
                } else {
                    let resolved = resolve_notify_page_path(&index_for_notify.borrow(), page_raw)?;
                    (Some(page_raw.to_owned()), Some(resolved))
                };
                let now_ms = (wall_now_for_notify.borrow())();
                shown.borrow_mut().check_available(ext, now_ms)?;
                let ext_title = {
                    let titles = ext_titles_for_notify.borrow();
                    titles
                        .get(ext)
                        .filter(|s| !s.trim().is_empty())
                        .cloned()
                        .unwrap_or_else(|| {
                            let builtin = builtin_name(ext, &lang_for_notify);
                            if !builtin.trim().is_empty() {
                                builtin
                            } else {
                                ext.to_owned()
                            }
                        })
                };
                let delivery = ExtNotificationEventDto {
                    id: format!("ext-notify-{}", NOTIFY_SEQ.fetch_add(1, Ordering::Relaxed)),
                    extension_id: ext.to_owned(),
                    extension_title: one_line_label(&ext_title, ext),
                    title: spec.title.clone(),
                    text: spec.text.clone(),
                    page,
                    page_path,
                    timestamp_ms: now_ms,
                    delivered_os: false,
                };
                let _delivered_os = host.deliver_extension_notification(&delivery)?;
                shown.borrow_mut().record(ext, now_ms);
                #[cfg(test)]
                cap.borrow_mut()
                    .notifications
                    .push(ExtNotificationEventDto {
                        delivered_os: _delivered_os,
                        ..delivery
                    });
                Ok(())
            }));
        }
        host_raw.on_ai_model = Some(Box::new(move || {
            ai_model.lock().unwrap_or_else(|e| e.into_inner()).clone()
        }));
        {
            let cap = Rc::clone(&capture);
            let vault_for_app = Rc::clone(&vault);
            let index_for_app = Rc::clone(&index);
            let shown = Rc::clone(&shown);
            let writes = Rc::clone(&reaction_writes);
            let wall_now_for_app = Rc::clone(&wall_now_ms);
            let lang_for_app = lang.clone();
            let bridge_for_app = Arc::clone(&host_bridge);
            host_raw.on_app = Some(Box::new(move |ext, operation, args| {
                let bridge = bridge_for_app
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let read_vault_cfg =
                    || -> VariantMap { vault_config_variant_map(vault_for_app.borrow().config()) };
                match operation {
                    "state" => {
                        if let Some(host) = bridge {
                            return host.app_state(&lang_for_app).map(Variant::Map);
                        }
                        let mut state = VariantMap::new();
                        state.insert("view".into(), vtext(""));
                        state.insert("route".into(), Variant::Map(VariantMap::new()));
                        state.insert("platform".into(), vtext(std::env::consts::OS));
                        state.insert(
                            "touch".into(),
                            Variant::Bool(cfg!(any(target_os = "android", target_os = "ios"))),
                        );
                        state.insert("narrow".into(), Variant::Bool(false));
                        state.insert("dark".into(), Variant::Bool(false));
                        state.insert("width".into(), Variant::Int(0));
                        state.insert("height".into(), Variant::Int(0));
                        state.insert("sidePanel".into(), Variant::Bool(false));
                        state.insert("language".into(), vtext(&lang_for_app));
                        state.insert("version".into(), vtext(env!("CARGO_PKG_VERSION")));
                        Ok(Variant::Map(state))
                    }
                    "commands" => {
                        let Some(host) = bridge else {
                            return Err(
                                "brulion.app.commands requires a running app window".to_owned()
                            );
                        };
                        let list = host.app_commands()?.into_iter().map(Variant::Map).collect();
                        Ok(Variant::List(list))
                    }
                    "settings" => {
                        let mut rows = if let Some(host) = bridge {
                            host.app_device_settings()?
                        } else {
                            Vec::new()
                        };
                        let cfg = read_vault_cfg();
                        rows.extend(notebook_setting_rows(&cfg));
                        Ok(Variant::List(rows))
                    }
                    "get" => {
                        let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                        if is_restricted_app_setting(&key) {
                            return Err(format!(
                                "setting “{key}” is restricted and cannot be accessed by extensions"
                            ));
                        }
                        if let Some(host) = bridge.as_ref()
                            && let Some(val) = host.app_get_device_setting(&key)?
                        {
                            return Ok(val);
                        }
                        let cfg = read_vault_cfg();
                        match notebook_setting(&key) {
                            Some(setting) => Ok(notebook_setting_value(setting, &cfg)),
                            None => {
                                if bridge.is_none() && find_safe_device_setting(&key).is_some() {
                                    return Err(format!(
                                        "setting “{key}” requires a running app window"
                                    ));
                                }
                                let candidates = SAFE_DEVICE_SETTINGS
                                    .iter()
                                    .map(|s| s.key)
                                    .chain(notebook_settings().iter().map(|s| s.key));
                                match nearest_name(&key, candidates) {
                                    Some(near) => Err(format!(
                                        "unknown setting “{key}” (did you mean “{near}”?)"
                                    )),
                                    None => Err(format!("unknown setting “{key}”")),
                                }
                            }
                        }
                    }
                    "set" => {
                        let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
                        if is_restricted_app_setting(&key) {
                            return Err(format!(
                                "setting “{key}” is restricted and cannot be changed by extensions"
                            ));
                        }
                        let value = args.get("value").cloned().unwrap_or(Variant::Null);
                        if validate_and_apply_notebook_setting(
                            &mut vault_for_app.borrow_mut(),
                            &index_for_app.borrow(),
                            &key,
                            &value,
                        )? {
                            let md_cfg = dialect_config(vault_for_app.borrow().config());
                            index_for_app.borrow_mut().set_config(md_cfg);
                            cap.borrow_mut().push_mutated(VAULT_CONFIG_PATH);
                            return Ok(Variant::Null);
                        }
                        let Some(host) = bridge else {
                            return Err(format!(
                                "brulion.app.set(“{key}”) requires a running app window"
                            ));
                        };
                        match host.app_set_device_setting(&key, &value)? {
                            DeviceSettingOutcome::Applied => Ok(Variant::Null),
                            DeviceSettingOutcome::Deferred(action) => {
                                cap.borrow_mut().app_actions.push(action);
                                Ok(Variant::Null)
                            }
                            DeviceSettingOutcome::NotFound => {
                                let candidates = SAFE_DEVICE_SETTINGS
                                    .iter()
                                    .map(|s| s.key)
                                    .chain(notebook_settings().iter().map(|s| s.key));
                                match nearest_name(&key, candidates) {
                                    Some(near) => Err(format!(
                                        "unknown setting “{key}” (did you mean “{near}”?)"
                                    )),
                                    None => Err(format!("unknown setting “{key}”")),
                                }
                            }
                        }
                    }
                    "navigate" => {
                        if bridge.is_none() {
                            return Err(
                                "brulion.app.navigate requires a running app window".to_owned()
                            );
                        }
                        let (parsed, raw_params) = validate_app_navigate(args)?;
                        cap.borrow_mut()
                            .app_actions
                            .push(PendingAppAction::Navigate {
                                parsed: Box::new(parsed),
                                raw_params,
                            });
                        Ok(Variant::Null)
                    }
                    "open" => {
                        if bridge.is_none() {
                            return Err("brulion.app.open requires a running app window".to_owned());
                        }
                        let target = args
                            .get("page")
                            .or_else(|| args.get("path"))
                            .or_else(|| args.get("target"))
                            .map(Variant::to_qstring)
                            .unwrap_or_default();
                        let trimmed = target.trim();
                        if trimmed.is_empty() {
                            return Err("the page's name is empty".to_owned());
                        }
                        let line = args.get("line").and_then(|v| match v {
                            Variant::Int(n) if *n >= 1 => Some(*n),
                            Variant::Double(d) if d.is_finite() && *d >= 1.0 => Some(*d as i64),
                            _ => None,
                        });
                        let side = args.get("side").is_some_and(Variant::to_bool);
                        cap.borrow_mut().app_actions.push(PendingAppAction::Open {
                            page: trimmed.to_owned(),
                            line,
                            side,
                        });
                        Ok(Variant::Null)
                    }
                    "back" => {
                        if bridge.is_none() {
                            return Err("brulion.app.back requires a running app window".to_owned());
                        }
                        cap.borrow_mut().app_actions.push(PendingAppAction::Back);
                        Ok(Variant::Null)
                    }
                    "run" => {
                        let Some(host) = bridge else {
                            return Err("brulion.app.run requires a running app window".to_owned());
                        };
                        let raw_id = args
                            .get("id")
                            .map(Variant::to_qstring)
                            .unwrap_or_default()
                            .trim()
                            .to_owned();
                        if raw_id.is_empty() {
                            return Err("command id is empty".to_owned());
                        }
                        if parse_ipc_image_command(&raw_id, None).is_some() {
                            return Err(format!(
                                "command “{raw_id}” cannot be run from an extension"
                            ));
                        }
                        let cmds = host.app_commands()?;
                        let known_ids: Vec<String> = cmds
                            .iter()
                            .filter_map(|m| m.get("id").map(Variant::to_qstring))
                            .filter(|s| !s.is_empty())
                            .collect();
                        let canonical = resolve_command_id(&raw_id);
                        let found = known_ids.iter().any(|id| id == &raw_id || id == canonical);
                        if !found {
                            let near = nearest_name(&raw_id, known_ids.iter().map(String::as_str))
                                .or_else(|| {
                                    nearest_name(canonical, known_ids.iter().map(String::as_str))
                                });
                            return match near {
                                Some(suggestion) => Err(format!(
                                    "unknown command “{raw_id}” (did you mean “{suggestion}”?)"
                                )),
                                None => Err(format!("unknown command “{raw_id}”")),
                            };
                        }
                        cap.borrow_mut()
                            .app_actions
                            .push(PendingAppAction::Run { raw_id });
                        Ok(Variant::Null)
                    }
                    "toast" => {
                        let in_reaction = writes.borrow().counting;
                        if !in_reaction && bridge.is_none() {
                            return Err(
                                "brulion.app.toast requires a running app window".to_owned()
                            );
                        }
                        let msg = args
                            .get("text")
                            .or_else(|| args.get("message"))
                            .map(Variant::to_qstring)
                            .unwrap_or_default();
                        let trimmed = msg.trim();
                        if trimmed.is_empty() {
                            return Err("the text is empty".to_owned());
                        }
                        let tone = args
                            .get("tone")
                            .map(Variant::to_qstring)
                            .filter(|s| !s.trim().is_empty());
                        let button = args.get("button").and_then(|v| {
                            let m = v.to_map();
                            let label = m.get("label")?.to_qstring();
                            let cmd = m.get("command")?.to_qstring();
                            (!label.trim().is_empty() && !cmd.trim().is_empty())
                                .then_some((label, cmd))
                        });
                        if in_reaction {
                            if let Err(why) = shown
                                .borrow_mut()
                                .one_more(ext, (wall_now_for_app.borrow())())
                            {
                                log::debug!("extension {ext}: a message is not shown: {why}");
                                return Ok(Variant::Null);
                            }
                            if tone.is_none() && button.is_none() {
                                // Plain reaction toasts flow through `round.notices` so the
                                // extension title is prefixed and delivered once the round settles.
                                cap.borrow_mut().notices.push(trimmed.to_owned());
                                return Ok(Variant::Null);
                            }
                            if bridge.is_none() {
                                return Err(
                                    "brulion.app.toast requires a running app window".to_owned()
                                );
                            }
                        }
                        cap.borrow_mut().app_actions.push(PendingAppAction::Toast {
                            extension: ext.to_owned(),
                            text: trimmed.to_owned(),
                            tone,
                            button,
                        });
                        Ok(Variant::Null)
                    }
                    other => Err(format!("unsupported brulion.app operation “{other}”")),
                }
            }));
        }

        let seen = Rc::clone(&host_raw.seen);
        let host: Rc<RefCell<dyn Host>> = Rc::new(RefCell::new(host_raw));
        let engine = Engine::new();
        engine.start(Rc::clone(&host), DEFAULT_VM_LIMITS)?;
        let wasm_engine = WasmEngine::new();
        wasm_engine.start(host, WasmLimits::default())?;

        let mut session = Self {
            vault_root: root_norm,
            device_state: device_state.to_owned(),
            locale: lang,
            vault,
            index,
            engine,
            wasm_engine,
            capture,
            console_log,
            live_overrides,
            live_registry,
            meta: Vec::new(),
            last_view_params: HashMap::new(),
            last_rendered_views: HashMap::new(),
            suspended_meta: HashMap::new(),
            ai_calls: BTreeMap::new(),
            enabled_map,
            loaded: HashMap::new(),
            failed: HashMap::new(),
            inputs: None,
            switches_known: false,
            reactions: Reactions::default(),
            steps,
            reaction_writes,
            shown,
            ext_titles,
            stopped,
            now: Box::new(Instant::now),
            wall_now_ms,
            untold: Vec::new(),
            parked: RefCell::default(),
            seen,
            timer_calls,
            timers,
            feed,
            host_bridge: Arc::clone(&host_bridge),
        };
        // Hidden sandboxed environment for the Interactive Luau Console.
        let console_ext = Extension::new(CONSOLE_EXT_ID, "")
            .permissions(["write", "app"])
            .named("console");
        let _ = session.engine.load(&console_ext);
        session.refresh_extensions(true);
        session.sync_live_registry();
        session.settle(1);
        let now_ms = (session.wall_now_ms.borrow())();
        let vault_id = session.vault.borrow().id().to_owned();
        let locale = session.locale.clone();
        let rearm_requests = session
            .timers
            .arm_requests(now_ms, &vault_id, &locale, |id| {
                session.extension_display_title(id)
            });
        if !rearm_requests.is_empty() {
            if let Some(host) = session.current_host_bridge() {
                let before = session.timers.to_store();
                for req in &rearm_requests {
                    let armed = host.arm_platform_timer(req);
                    session.timers.set_native_armed(
                        &req.extension_id,
                        &req.timer_id,
                        req.end_ms,
                        armed,
                    );
                }
                if session.timers.to_store() != before {
                    session.keep_timers();
                }
            }
            session.emit_timers_state(Vec::new());
        }
        Ok(session)
    }
}
