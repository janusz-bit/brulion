//! WorkspaceSync — sync controller of the open vault (`workspacesync.h`, `workspacesync.cpp`):
//! Nextcloud/WebDAV (plain or end-to-end encrypted), device-folder sync (`FolderDavTransport`),
//! local Syncthing daemon status, and conflict copies.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Read;
use std::rc::{Rc, Weak};

use brulion_canvas::canvas::is_canvas_path;
use brulion_dates::ui_language;
use brulion_drawing::drawingfile::looks_like_drawing_file;
use brulion_drawing::excalidraw::HEAD_BYTES;
use brulion_log::redact;
use brulion_qt::{IsoDateTime, contains_ignoring_case, date_time_from_iso, number_f};
use brulion_qurl::{ParsingMode, Url};
use brulion_sync::encryptingtransport::EncryptingTransport;
use brulion_sync::encryption::Keys;
use brulion_sync::encryptionkeys::KEY_FILE_PATH;
use brulion_sync::http::HttpTransport;
use brulion_sync::{
    ConflictSource, FileVersion, FolderDavTransport, ProgressPhase, Remote, SchedulerTimers,
    SyncEngine, SyncHistory, SyncReport, SyncRunner, SyncScheduler, SyncState, SyncTime,
    SyncTrigger, SyncthingClient, SyncthingError, SyncthingFolder, SyncthingStatus, WebDavClient,
    WebDavErrorCode, device_folder_id, device_folder_url, find_conflicts, is_sync_text_path,
    nextcloud_dav_url, sanitize_device_name, sync_action_name, sync_state_name,
    web_dav_error_code_name,
};
use brulion_tr::tr;
use brulion_util::paths;
use brulion_vault::{ChangeSource, LocalStore, Vault, VaultChange};

use crate::config::{
    DeviceFolderSettings, NextcloudSettings, SyncthingSettings, default_folder,
    discover_syncthing_config, is_loopback_url, same_nextcloud_account,
};
use crate::host::{
    BackgroundRunner, DefaultPlatform, FolderOpener, PlatformKind, PostedBackgroundRunner,
    RuntimeTimers, SyncPlatform, SyncRuntime, file_name_of, format_human_iso, iso_of,
    monotonic_from_runtime, post_from_runtime, write_bytes_keeping_history,
    write_text_keeping_history,
};
use crate::types::{
    AppStatus, ConflictDetailsView, ConflictView, LiveSyncView, PendingDeletionView, SyncEvent,
    SyncFileErrorView, SyncReportView, SyncthingStatusView,
};

const DAILY_MS: i64 = 24 * 60 * 60 * 1000;
/// Device folder: polled every 5 minutes (Syncthing can update files anytime), edits after 5 s.
const FOLDER_INTERVAL_MS: i64 = 5 * 60 * 1000;
const FOLDER_DEBOUNCE_MS: i64 = 5000;

/// Check whether `path` on `vault`'s filesystem starts like an Excalidraw/SVG drawing file.
fn local_file_is_drawing(vault: &Vault, rel_path: &str) -> bool {
    let abs = vault.absolute_path(rel_path);
    let fs = vault.fs();
    let Ok(mut reader) = fs.open_read(&abs) else {
        return false;
    };
    let mut buf = [0u8; HEAD_BYTES];
    let mut len = 0;
    while len < buf.len() {
        match reader.read(&mut buf[len..]) {
            Ok(0) => break,
            Ok(n) => len += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
    looks_like_drawing_file(rel_path, &buf[..len])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyCheck {
    None,
    Waiting,
    Asking,
    Done,
}

pub(crate) struct Inner {
    pub(crate) runtime: Rc<dyn SyncRuntime>,
    pub(crate) background: Rc<dyn BackgroundRunner>,
    pub(crate) platform: Rc<dyn SyncPlatform>,
    pub(crate) vault: Option<Rc<RefCell<Vault>>>,
    pub(crate) store: Option<Rc<RefCell<LocalStore>>>,
    pub(crate) transport: Option<Rc<dyn HttpTransport>>,
    pub(crate) folder_transport: Option<Rc<FolderDavTransport>>,
    pub(crate) device_folder: DeviceFolderSettings,
    pub(crate) folder_opener: Option<FolderOpener>,
    pub(crate) folder_notice: String,
    pub(crate) encrypting: Option<Rc<EncryptingTransport>>,
    pub(crate) client: Option<Rc<WebDavClient>>,
    pub(crate) engine: Option<Rc<SyncEngine>>,
    pub(crate) scheduler: Option<SyncScheduler>,
    pub(crate) held: bool,
    pub(crate) hold_ready: Option<Box<dyn FnOnce()>>,
    pub(crate) syncthing: Option<Rc<SyncthingClient>>,
    pub(crate) nextcloud: NextcloudSettings,
    pub(crate) syncthing_settings: SyncthingSettings,
    pub(crate) device_name: String,
    pub(crate) language: String,
    pub(crate) clock_override: Rc<RefCell<Option<Rc<dyn Fn() -> SyncTime>>>>,
    pub(crate) online_check: Option<Rc<dyn Fn() -> bool>>,
    pub(crate) automatic: bool,
    pub(crate) pdf_readers_suspended: bool,
    pub(crate) discovery: bool,
    pub(crate) app_active: bool,
    pub(crate) testing: i32,
    pub(crate) encryption_busy: i32,
    pub(crate) key_check: KeyCheck,
    pub(crate) encrypted_elsewhere: bool,
    pub(crate) syncthing_status: SyncthingStatusView,
    pub(crate) syncthing_folder_id: String,
    pub(crate) syncthing_generation: i32,
    pub(crate) conflicts: Vec<ConflictView>,
    pub(crate) history: Option<SyncHistory>,
    pub(crate) live: Option<LiveSyncView>,
    pub(crate) last_status_text: String,
    pub(crate) shared_notice: String,

    // Timers (all driven through `runtime.start_timer` / `cancel_timer`).
    pub(crate) start_timer: i32,
    pub(crate) syncthing_timer: i32,
    pub(crate) syncthing_timer_active: bool,
    pub(crate) live_timer: i32,
    pub(crate) live_tick_timer: i32,
    pub(crate) live_tick_active: bool,

    // In-flight one-shot WebDAV clients (testConnection, encryption setup/password change, moved note).
    pub(crate) next_probe_id: u64,
    pub(crate) active_probes: HashMap<u64, Rc<WebDavClient>>,

    // Configurable PBKDF2 rounds (default: DEFAULT_ITERATIONS = 600_000).
    pub(crate) kdf_iterations: u32,

    pub(crate) events: Vec<SyncEvent>,
}

impl Inner {
    pub(crate) fn emit(&mut self, event: SyncEvent) {
        self.events.push(event);
    }

    pub(crate) fn now(&self) -> SyncTime {
        let override_clock = self.clock_override.borrow().clone();
        match override_clock {
            Some(c) => c(),
            None => self.runtime.now(),
        }
    }

    pub(crate) fn local_time_of(&self, utc_ms: i64) -> IsoDateTime {
        self.runtime.local_time_of(utc_ms)
    }

    pub(crate) fn utc_ms_of(&self, dt: &IsoDateTime) -> i64 {
        self.runtime.utc_ms_of(dt)
    }

    pub(crate) fn human(&self, dt: Option<&IsoDateTime>) -> String {
        let today = self.now().local;
        format_human_iso(dt, Some(&today), &self.language)
    }

    pub(crate) fn human_ms(&self, ms: Option<i64>) -> String {
        let Some(ms) = ms else {
            return String::new();
        };
        let dt = self.local_time_of(ms);
        self.human(Some(&dt))
    }

    pub(crate) fn uses_device_folder(&self) -> bool {
        self.device_folder.is_complete()
    }

    pub(crate) fn folder_shared(&self) -> bool {
        self.nextcloud.is_complete() && !self.nextcloud.shared_with.is_empty()
    }

    pub(crate) fn locked(&self) -> bool {
        if self.vault.is_none() || self.uses_device_folder() || !self.nextcloud.is_complete() {
            return false;
        }
        if self.nextcloud.encrypted {
            self.encrypting.is_none()
        } else {
            self.encrypted_elsewhere
        }
    }

    pub(crate) fn sync_blocked(&self) -> bool {
        matches!(self.key_check, KeyCheck::Waiting | KeyCheck::Asking) || self.encrypted_elsewhere
    }

    pub(crate) fn effective_device_name(&self) -> String {
        if !self.device_name.is_empty() {
            return self.device_name.clone();
        }
        match self.platform.kind() {
            PlatformKind::Android => "Android".to_owned(),
            PlatformKind::Wasm => "Przeglądarka".to_owned(),
            PlatformKind::Desktop => {
                let host = self.platform.host_name();
                if host.is_empty() || host == "localhost" {
                    "Komputer".to_owned()
                } else {
                    host
                }
            }
        }
    }

    pub(crate) fn device_name_sanitized(&self) -> String {
        sanitize_device_name(&self.effective_device_name())
    }

    pub(crate) fn current_dav_url(&self) -> String {
        dav_url_for(
            &self.nextcloud.url,
            &self.nextcloud.user,
            &self.nextcloud.folder,
        )
    }

    pub(crate) fn device_folder_url(&self) -> String {
        if self.uses_device_folder() {
            device_folder_url(&device_folder_id(&self.device_folder.address))
        } else {
            String::new()
        }
    }

    pub(crate) fn shared_folder_text(&self) -> String {
        tr!(
            "brulion::shell::WorkspaceSync",
            "Not syncing: the notebook “%1” on this device syncs with the same server folder “%2”. Choose another folder for one of them in the Nextcloud settings.",
            file_name_of(&self.nextcloud.shared_with),
            default_folder(&self.nextcloud.folder)
        )
    }

    pub(crate) fn folder_shared_with(&self) -> String {
        if self.folder_shared() {
            file_name_of(&self.nextcloud.shared_with)
        } else {
            String::new()
        }
    }

    pub(crate) fn state(&self) -> String {
        if self.locked() {
            return "locked".to_owned();
        }
        let Some(scheduler) = &self.scheduler else {
            return if self.vault.is_some() && self.folder_shared() {
                "error".to_owned()
            } else {
                "disabled".to_owned()
            };
        };
        let s = scheduler.status();
        // Started by hand only (not automatic): between runs it is idle, not "disabled".
        if s.state == SyncState::Disabled {
            return if s.last_error_code.is_empty() {
                "idle".to_owned()
            } else {
                "error".to_owned()
            };
        }
        sync_state_name(s.state).to_owned()
    }

    pub(crate) fn error_text(&self, code: &str, fallback: &str) -> String {
        if self.uses_device_folder() {
            let name = &self.device_folder.name;
            match code {
                "forbidden" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "Brulion no longer has access to the folder “%1”. Choose it again in Settings → Sync.",
                        name
                    );
                }
                "not-found" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "The folder “%1” is gone. Choose it again in Settings → Sync.",
                        name
                    );
                }
                "server" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "The folder “%1” cannot be reached (a memory card taken out?). Brulion will try again later.",
                        name
                    );
                }
                "timeout" | "stalled" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "The folder “%1” stopped answering, so the sync was stopped. Brulion will try again.",
                        name
                    );
                }
                "remote-empty" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "Sync paused: the folder “%1” is empty although it was synced before.",
                        name
                    );
                }
                "insufficient-storage" => {
                    return tr!(
                        "brulion::shell::WorkspaceSync",
                        "There is no space left on the storage of the folder “%1”.",
                        name
                    );
                }
                _ => {}
            }
        }
        match code {
            "auth" => tr!(
                "brulion::shell::WorkspaceSync",
                "Wrong user name or app password."
            ),
            "forbidden" => tr!(
                "brulion::shell::WorkspaceSync",
                "The server refused access to the folder."
            ),
            "not-found" => tr!(
                "brulion::shell::WorkspaceSync",
                "The folder was not found on the server."
            ),
            "network" => tr!(
                "brulion::shell::WorkspaceSync",
                "Cannot reach the server. Check the address and the connection."
            ),
            "timeout" => tr!(
                "brulion::shell::WorkspaceSync",
                "The server did not answer in time."
            ),
            "parse" => tr!(
                "brulion::shell::WorkspaceSync",
                "This address does not lead to a WebDAV folder. Check the server address."
            ),
            "insufficient-storage" => tr!(
                "brulion::shell::WorkspaceSync",
                "There is no space left on the server."
            ),
            "oversized" => tr!(
                "brulion::shell::WorkspaceSync",
                "The server sent more data than Brulion accepts, so the sync was stopped. Check the folder on the server."
            ),
            "server" => tr!(
                "brulion::shell::WorkspaceSync",
                "The server reported an error. Brulion will try again later."
            ),
            "stalled" => tr!(
                "brulion::shell::WorkspaceSync",
                "The server stopped answering, so the sync was stopped. Brulion will try again."
            ),
            "local-empty" => tr!(
                "brulion::shell::WorkspaceSync",
                "Sync paused: the notebook folder looks empty although it was synced before."
            ),
            "remote-empty" => tr!(
                "brulion::shell::WorkspaceSync",
                "Sync paused: the folder on the server is empty although it was synced before."
            ),
            "vault-unavailable" => tr!(
                "brulion::shell::WorkspaceSync",
                "The notebook folder is not available (an unmounted card or drive?)."
            ),
            "other-process" => tr!(
                "brulion::shell::WorkspaceSync",
                "The background check is syncing this notebook right now. Brulion will try again shortly."
            ),
            "needs-confirmation" | "files" => {
                let report = self.scheduler.as_ref().and_then(|s| s.status().last_report);
                if code == "files" {
                    let n = report.as_ref().map_or(0, |r| r.errors.len());
                    tr!(
                        "brulion::shell::WorkspaceSync",
                        "%n file(s) could not be synced."
                    )
                    .replace("%n", &n.to_string())
                } else {
                    let n = report.as_ref().map_or(0, |r| r.pending_deletions.len());
                    tr!(
                        "brulion::shell::WorkspaceSync",
                        "%n file(s) would be deleted. Confirm in the sync center."
                    )
                    .replace("%n", &n.to_string())
                }
            }
            _ => {
                if fallback.is_empty() {
                    tr!("brulion::shell::WorkspaceSync", "Sync failed.")
                } else {
                    redact(fallback)
                }
            }
        }
    }

    pub(crate) fn status_text(&self) -> String {
        let folder = self.uses_device_folder();
        if folder {
            if self.scheduler.is_none() {
                return if self.vault.is_some() {
                    tr!(
                        "brulion::shell::WorkspaceSync",
                        "This device cannot reach the folder “%1”.",
                        &self.device_folder.name
                    )
                } else {
                    tr!("brulion::shell::WorkspaceSync", "No notebook open")
                };
            }
        } else if !self.nextcloud.is_complete() {
            return if self.nextcloud.enabled {
                tr!(
                    "brulion::shell::WorkspaceSync",
                    "Nextcloud is not set up completely"
                )
            } else {
                String::new()
            };
        }
        if self.locked() && self.encrypted_elsewhere {
            return tr!(
                "brulion::shell::WorkspaceSync",
                "The server folder is encrypted: turn on “Encrypt on the server” in the sync settings and enter its password"
            );
        }
        if self.locked() {
            return tr!(
                "brulion::shell::WorkspaceSync",
                "The server folder is encrypted: enter its password in the sync settings"
            );
        }
        let Some(scheduler) = &self.scheduler else {
            return if self.vault.is_some() && self.folder_shared() {
                self.shared_folder_text()
            } else {
                tr!("brulion::shell::WorkspaceSync", "No notebook open")
            };
        };
        let s = scheduler.status();
        match s.state {
            SyncState::Syncing => {
                if s.abandoning {
                    return if folder {
                        tr!(
                            "brulion::shell::WorkspaceSync",
                            "Stopping: the folder is not answering…"
                        )
                    } else {
                        tr!(
                            "brulion::shell::WorkspaceSync",
                            "Stopping: the server is not answering…"
                        )
                    };
                }
                if s.stalled {
                    let dur = self.duration_text(s.stalled_ms);
                    return if folder {
                        tr!(
                            "brulion::shell::WorkspaceSync",
                            "The folder has not answered for %1…",
                            dur
                        )
                    } else {
                        tr!(
                            "brulion::shell::WorkspaceSync",
                            "The server has not answered for %1…",
                            dur
                        )
                    };
                }
                let Some(p) = &s.progress else {
                    return tr!("brulion::shell::WorkspaceSync", "Connecting…");
                };
                match p.phase {
                    ProgressPhase::Connecting => {
                        tr!("brulion::shell::WorkspaceSync", "Connecting…")
                    }
                    ProgressPhase::Listing => {
                        if folder {
                            tr!(
                                "brulion::shell::WorkspaceSync",
                                "Checking files in the folder “%1”…",
                                &self.device_folder.name
                            )
                        } else {
                            tr!(
                                "brulion::shell::WorkspaceSync",
                                "Checking files on the server…"
                            )
                        }
                    }
                    ProgressPhase::ListingLocal => tr!(
                        "brulion::shell::WorkspaceSync",
                        "Checking files on this device…"
                    ),
                    ProgressPhase::Comparing => {
                        tr!("brulion::shell::WorkspaceSync", "Comparing changes…")
                    }
                    ProgressPhase::Syncing => {
                        if p.total > 0 {
                            tr!(
                                "brulion::shell::WorkspaceSync",
                                "Syncing… %1 of %2 checked",
                                p.done,
                                p.total
                            )
                        } else {
                            tr!("brulion::shell::WorkspaceSync", "Syncing…")
                        }
                    }
                    ProgressPhase::Saving => {
                        tr!("brulion::shell::WorkspaceSync", "Saving the sync state…")
                    }
                    ProgressPhase::Done => tr!("brulion::shell::WorkspaceSync", "Syncing…"),
                }
            }
            SyncState::Offline => tr!("brulion::shell::WorkspaceSync", "Offline — will sync later"),
            SyncState::Error => self.error_text(&s.last_error_code, &s.last_error),
            SyncState::Idle | SyncState::Disabled => {
                if !s.last_error_code.is_empty() {
                    return self.error_text(&s.last_error_code, &s.last_error);
                }
                match s.last_sync {
                    Some(ms) => tr!(
                        "brulion::shell::WorkspaceSync",
                        "Synced %1",
                        self.human_ms(Some(ms))
                    ),
                    None => tr!("brulion::shell::WorkspaceSync", "Not synced yet"),
                }
            }
        }
    }

    pub(crate) fn suspend_pdf_readers(&mut self, suspend: bool) {
        if suspend == self.pdf_readers_suspended {
            return;
        }
        self.pdf_readers_suspended = suspend;
        self.platform.set_pdf_readers_suspended(suspend);
    }

    pub(crate) fn cancel_timer(&self, handle: &mut i32) {
        let h = std::mem::take(handle);
        if h != 0 {
            self.runtime.cancel_timer(h);
        }
    }

    pub(crate) fn add_probe(&mut self, client: Rc<WebDavClient>) -> u64 {
        self.next_probe_id += 1;
        let id = self.next_probe_id;
        self.active_probes.insert(id, client);
        id
    }

    pub(crate) fn take_probe(&mut self, id: u64) -> Option<Rc<WebDavClient>> {
        self.active_probes.remove(&id)
    }

    pub(crate) fn probe(&self, id: u64) -> Option<Rc<WebDavClient>> {
        self.active_probes.get(&id).cloned()
    }
}

/// The WebDAV address for these settings (`""` when the server or user is missing).
pub fn dav_url_for(url: &str, user: &str, folder: &str) -> String {
    let url = url.trim();
    let user = user.trim();
    if url.is_empty() || user.is_empty() {
        return String::new();
    }
    nextcloud_dav_url(url, user, &default_folder(folder))
}

/// Workspace sync controller (`Workspace.sync`): Nextcloud/WebDAV (plain or E2EE), device folder,
/// Syncthing status, run history/live progress, and conflict resolution.
pub struct WorkspaceSync {
    pub(crate) inner: Rc<RefCell<Inner>>,
}

impl std::fmt::Debug for WorkspaceSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.inner.borrow();
        f.debug_struct("WorkspaceSync")
            .field("state", &inner.state())
            .field("configured", &inner.nextcloud.is_complete())
            .field("uses_device_folder", &inner.uses_device_folder())
            .field("active", &inner.scheduler.is_some())
            .finish_non_exhaustive()
    }
}

impl WorkspaceSync {
    /// Syncthing polling interval while app is active (60 s).
    pub const SYNCTHING_POLL_MS: i64 = 60 * 1000;
    /// Delay after settings change before automatic syncing starts (1.5 s).
    pub const START_DELAY_MS: i64 = 1500;

    /// Creates a new [`WorkspaceSync`] over `runtime` (with default platform and posted background
    /// runner).
    pub fn new(runtime: Rc<dyn SyncRuntime>) -> Self {
        let background: Rc<dyn BackgroundRunner> =
            Rc::new(PostedBackgroundRunner::new(Rc::clone(&runtime)));
        let platform: Rc<dyn SyncPlatform> = Rc::new(DefaultPlatform);
        Self::with_services(runtime, background, platform)
    }

    /// Creates a new [`WorkspaceSync`] with explicit runtime, background runner, and platform hooks.
    pub fn with_services(
        runtime: Rc<dyn SyncRuntime>,
        background: Rc<dyn BackgroundRunner>,
        platform: Rc<dyn SyncPlatform>,
    ) -> Self {
        let syncthing_status = SyncthingStatusView {
            enabled: false,
            folder: false,
            connected: -1,
            ..SyncthingStatusView::default()
        };
        Self {
            inner: Rc::new(RefCell::new(Inner {
                runtime,
                background,
                platform,
                vault: None,
                store: None,
                transport: None,
                folder_transport: None,
                device_folder: DeviceFolderSettings::default(),
                folder_opener: None,
                folder_notice: String::new(),
                encrypting: None,
                client: None,
                engine: None,
                scheduler: None,
                held: false,
                hold_ready: None,
                syncthing: None,
                nextcloud: NextcloudSettings::default(),
                syncthing_settings: SyncthingSettings::default(),
                device_name: String::new(),
                language: "pl".to_owned(),
                clock_override: Rc::new(RefCell::new(None)),
                online_check: None,
                automatic: true,
                pdf_readers_suspended: false,
                discovery: true,
                app_active: true,
                testing: 0,
                encryption_busy: 0,
                key_check: KeyCheck::None,
                encrypted_elsewhere: false,
                syncthing_status,
                syncthing_folder_id: String::new(),
                syncthing_generation: 0,
                conflicts: Vec::new(),
                history: None,
                live: None,
                last_status_text: String::new(),
                shared_notice: String::new(),
                start_timer: 0,
                syncthing_timer: 0,
                syncthing_timer_active: false,
                live_timer: 0,
                live_tick_timer: 0,
                live_tick_active: false,
                next_probe_id: 0,
                active_probes: HashMap::new(),
                kdf_iterations: brulion_sync::encryptionkeys::DEFAULT_ITERATIONS,
                events: Vec::new(),
            })),
        }
    }

    // ---- Events ---------------------------------------------------------------------------------

    /// Takes all pending [`SyncEvent`]s in emission order.
    pub fn take_events(&self) -> Vec<SyncEvent> {
        std::mem::take(&mut self.inner.borrow_mut().events)
    }

    // ---- Wiring ---------------------------------------------------------------------------------

    /// Sets the HTTP transport for WebDAV and Syncthing.
    pub fn set_transport(&self, transport: Option<Rc<dyn HttpTransport>>) {
        self.inner.borrow_mut().transport = transport;
        rebuild(&self.inner);
        rebuild_syncthing(&self.inner);
    }

    /// Sets the name of this device used in conflict copies.
    pub fn set_device_name(&self, name: &str) {
        let trimmed = name.trim();
        {
            let mut inner = self.inner.borrow_mut();
            if inner.device_name == trimmed {
                return;
            }
            inner.device_name = trimmed.to_owned();
        }
        rebuild(&self.inner);
    }

    pub fn device_name(&self) -> String {
        self.inner.borrow().device_name_sanitized()
    }

    /// Overrides the clock used for reports, human dates, and conflict copy names.
    pub fn set_clock(&self, clock: Option<Rc<dyn Fn() -> SyncTime>>) {
        let (engine, clock_cell, runtime) = {
            let inner = self.inner.borrow();
            (
                inner.engine.clone(),
                Rc::clone(&inner.clock_override),
                Rc::clone(&inner.runtime),
            )
        };
        *clock_cell.borrow_mut() = clock;
        if let Some(engine) = engine {
            let engine_clock = make_engine_clock(runtime, clock_cell);
            engine.set_clock(engine_clock);
        }
    }

    /// Sets the UI language (`"pl"` | `"en"` | `"de"`) for `status_text` and human times.
    pub fn set_language(&self, language: &str) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.language = ui_language(language).to_owned();
            inner.emit(SyncEvent::StatusChanged);
        }
        refresh_conflicts(&self.inner);
    }

    /// Enables or disables automatic syncing (default: on).
    pub fn set_automatic(&self, on: bool) {
        {
            let mut inner = self.inner.borrow_mut();
            if inner.automatic == on {
                return;
            }
            inner.automatic = on;
        }
        rebuild(&self.inner);
    }

    /// Overrides the online check (default: always online unless network_offline called).
    pub fn set_online_check(&self, is_online: Option<Rc<dyn Fn() -> bool>>) {
        let scheduler = {
            let mut inner = self.inner.borrow_mut();
            inner.online_check = is_online.clone();
            inner.scheduler.clone()
        };
        if let Some(scheduler) = scheduler {
            let needs_network = !self.inner.borrow().uses_device_folder();
            if needs_network {
                let boxed = is_online.map(|f| -> Box<dyn Fn() -> bool> { Box::new(move || f()) });
                scheduler.set_online_check(boxed);
            }
        }
    }

    /// Notifies the scheduler that network connectivity came back.
    pub fn network_online(&self) {
        let scheduler = self.inner.borrow().scheduler.clone();
        if let Some(scheduler) = scheduler {
            scheduler.network_online();
        }
    }

    /// Notifies the scheduler that network connectivity went away.
    pub fn network_offline(&self) {
        let scheduler = self.inner.borrow().scheduler.clone();
        if let Some(scheduler) = scheduler {
            scheduler.network_offline();
        }
    }

    /// Enables or disables discovering Syncthing's API key from its `config.xml` (default: on).
    pub fn set_syncthing_discovery(&self, on: bool) {
        self.inner.borrow_mut().discovery = on;
        rebuild_syncthing(&self.inner);
    }

    /// Overrides PBKDF2 iterations used when creating or changing E2EE key files (tests).
    pub fn set_kdf_iterations(&self, iterations: u32) {
        self.inner.borrow_mut().kdf_iterations = iterations;
    }

    pub fn set_nextcloud(&self, settings: NextcloudSettings) {
        {
            let mut inner = self.inner.borrow_mut();
            if inner.nextcloud == settings {
                return;
            }
            inner.nextcloud = settings;
        }
        rebuild(&self.inner);
    }

    pub fn nextcloud(&self) -> NextcloudSettings {
        self.inner.borrow().nextcloud.clone()
    }

    pub fn set_device_folder(&self, settings: DeviceFolderSettings) {
        {
            let mut inner = self.inner.borrow_mut();
            if inner.device_folder == settings {
                return;
            }
            inner.device_folder = settings;
            inner.folder_notice.clear();
        }
        rebuild(&self.inner);
    }

    pub fn device_folder_settings(&self) -> DeviceFolderSettings {
        self.inner.borrow().device_folder.clone()
    }

    pub fn set_folder_opener(&self, opener: Option<FolderOpener>) {
        self.inner.borrow_mut().folder_opener = opener;
        rebuild(&self.inner);
    }

    pub fn device_folder_url(&self) -> String {
        self.inner.borrow().device_folder_url()
    }

    pub fn set_syncthing(&self, settings: SyncthingSettings) {
        {
            let mut inner = self.inner.borrow_mut();
            if inner.syncthing_settings == settings {
                return;
            }
            inner.syncthing_settings = settings;
        }
        rebuild_syncthing(&self.inner);
    }

    /// Attaches an open vault and its `LocalStore` (`<device_state>/store.json`).
    pub fn attach(&self, vault: Rc<RefCell<Vault>>, store: Rc<RefCell<LocalStore>>) {
        self.detach();
        {
            let mut inner = self.inner.borrow_mut();
            inner.vault = Some(vault);
            inner.store = Some(store);
        }
        self.open_history();
        refresh_conflicts(&self.inner);
        rebuild(&self.inner);
        rebuild_syncthing(&self.inner);
    }

    /// Detaches the current vault, tearing down the engine, scheduler, Syncthing client and history.
    pub fn detach(&self) {
        teardown(&self.inner);
        let (syncthing, history_present) = {
            let mut inner = self.inner.borrow_mut();
            inner.shared_notice.clear();
            let syncthing = inner.syncthing.take();
            let mut st_handle = inner.syncthing_timer;
            inner.syncthing_timer = 0;
            inner.syncthing_timer_active = false;
            inner.cancel_timer(&mut st_handle);
            inner.syncthing_folder_id.clear();
            inner.syncthing_generation += 1;
            inner.vault = None;
            inner.store = None;
            inner.syncthing_status = SyncthingStatusView {
                enabled: false,
                folder: false,
                connected: -1,
                ..SyncthingStatusView::default()
            };
            inner.emit(SyncEvent::SyncthingChanged);
            let had_history = inner.history.take().is_some();
            (syncthing, had_history)
        };
        drop(syncthing);
        refresh_conflicts(&self.inner);
        if history_present {
            self.inner.borrow_mut().emit(SyncEvent::HistoryChanged);
        }
    }

    /// Foreground (`true`) or background (`false`).
    pub fn set_app_active(&self, active: bool) {
        let (scheduler, has_syncthing) = {
            let mut inner = self.inner.borrow_mut();
            inner.app_active = active;
            (inner.scheduler.clone(), inner.syncthing.is_some())
        };
        if let Some(scheduler) = scheduler {
            scheduler.set_app_active(active);
        }
        if has_syncthing {
            if active {
                self.refresh_syncthing();
                start_syncthing_timer(&self.inner);
            } else {
                stop_syncthing_timer(&self.inner);
            }
        }
    }

    /// Call when the attached vault reports changes (`VaultEvent::Changed`).
    pub fn on_vault_changed(&self, changes: &[VaultChange]) {
        let (engine, scheduler) = {
            let inner = self.inner.borrow();
            (inner.engine.clone(), inner.scheduler.clone())
        };
        if let Some(engine) = engine {
            engine.on_vault_changed(changes);
        }
        if let Some(scheduler) = scheduler {
            scheduler.notify_changes(changes);
        }
        let conflict_touched = changes.iter().any(|c| {
            contains_ignoring_case(&c.path, "conflict")
                || contains_ignoring_case(&c.old_path, "conflict")
        });
        if conflict_touched {
            refresh_conflicts(&self.inner);
        }
    }

    /// Notifies the scheduler of a local folder change (create/delete/rename).
    pub fn notify_local_change(&self) {
        let scheduler = self.inner.borrow().scheduler.clone();
        if let Some(scheduler) = scheduler {
            scheduler.notify_local_change();
        }
    }

    pub fn engine(&self) -> Option<Rc<SyncEngine>> {
        self.inner.borrow().engine.clone()
    }

    pub fn scheduler(&self) -> Option<SyncScheduler> {
        self.inner.borrow().scheduler.clone()
    }

    // ---- State accessors ------------------------------------------------------------------------

    pub fn configured(&self) -> bool {
        self.inner.borrow().nextcloud.is_complete()
    }

    pub fn uses_device_folder(&self) -> bool {
        self.inner.borrow().uses_device_folder()
    }

    pub fn device_folder_name(&self) -> String {
        let inner = self.inner.borrow();
        if inner.uses_device_folder() {
            inner.device_folder.name.clone()
        } else {
            String::new()
        }
    }

    pub fn active(&self) -> bool {
        self.inner.borrow().scheduler.is_some()
    }

    pub fn folder_shared(&self) -> bool {
        self.inner.borrow().folder_shared()
    }

    pub fn folder_shared_with(&self) -> String {
        self.inner.borrow().folder_shared_with()
    }

    pub fn current_dav_url(&self) -> String {
        self.inner.borrow().current_dav_url()
    }

    pub fn dav_url_for(&self, url: &str, user: &str, folder: &str) -> String {
        dav_url_for(url, user, folder)
    }

    pub fn locked(&self) -> bool {
        self.inner.borrow().locked()
    }

    pub fn state(&self) -> String {
        self.inner.borrow().state()
    }

    pub fn status_text(&self) -> String {
        self.inner.borrow().status_text()
    }

    pub fn last_sync(&self) -> String {
        let inner = self.inner.borrow();
        let Some(scheduler) = &inner.scheduler else {
            return String::new();
        };
        let Some(ms) = scheduler.status().last_sync else {
            return String::new();
        };
        let dt = inner.local_time_of(ms);
        iso_of(Some(&dt))
    }

    pub fn last_sync_text(&self) -> String {
        let inner = self.inner.borrow();
        let Some(scheduler) = &inner.scheduler else {
            return String::new();
        };
        inner.human_ms(scheduler.status().last_sync)
    }

    pub fn last_error(&self) -> String {
        let inner = self.inner.borrow();
        let Some(scheduler) = &inner.scheduler else {
            return if inner.vault.is_some() && inner.folder_shared() {
                inner.shared_folder_text()
            } else {
                String::new()
            };
        };
        let s = scheduler.status();
        if s.last_error_code.is_empty() && s.last_error.is_empty() {
            String::new()
        } else {
            inner.error_text(&s.last_error_code, &s.last_error)
        }
    }

    pub fn last_error_code(&self) -> String {
        let inner = self.inner.borrow();
        let Some(scheduler) = &inner.scheduler else {
            return if inner.vault.is_some() && inner.folder_shared() {
                "folder-shared".to_owned()
            } else {
                String::new()
            };
        };
        scheduler.status().last_error_code
    }

    pub fn progress(&self) -> f64 {
        let inner = self.inner.borrow();
        let Some(scheduler) = &inner.scheduler else {
            return -1.0;
        };
        let s = scheduler.status();
        if s.state != SyncState::Syncing {
            return -1.0;
        }
        let Some(p) = &s.progress else {
            return -1.0;
        };
        if p.total <= 0 || p.phase != ProgressPhase::Syncing {
            return -1.0;
        }
        (f64::from(p.done) / f64::from(p.total)).clamp(0.0, 1.0)
    }

    pub fn next_sync(&self) -> String {
        let inner = self.inner.borrow();
        let Some(scheduler) = &inner.scheduler else {
            return String::new();
        };
        let Some(ms) = scheduler.status().next_sync else {
            return String::new();
        };
        let dt = inner.local_time_of(ms);
        iso_of(Some(&dt))
    }

    pub fn last_report(&self) -> Option<SyncReportView> {
        let inner = self.inner.borrow();
        let scheduler = inner.scheduler.as_ref()?;
        let status = scheduler.status();
        let r = status.last_report.as_ref()?;
        let errors = r
            .errors
            .iter()
            .map(|e| SyncFileErrorView {
                path: e.path.clone(),
                title: if e.path.is_empty() {
                    String::new()
                } else {
                    paths::page_title(&e.path).to_owned()
                },
                code: e.code.clone(),
                text: inner.file_error_text(&e.code, e.status),
                message: redact(&e.message),
            })
            .collect();
        Some(SyncReportView {
            uploaded: r.uploaded,
            downloaded: r.downloaded,
            merged: r.merged,
            deleted_local: r.deleted_local,
            deleted_remote: r.deleted_remote,
            folders_created: r.folders_created,
            folders_deleted: r.folders_deleted,
            folders_moved: r.folders_moved,
            folders_moved_here: r.folders_moved_here,
            files_moved: r.files_moved,
            files_moved_here: r.files_moved_here,
            conflicts: r.conflicts.len() as i32,
            conflict_paths: r.conflicts.clone(),
            errors,
            skipped: r.skipped.len() as i32,
            changes: r.change_count() as i32,
            started: iso_of(r.started.as_ref()),
            finished: iso_of(r.finished.as_ref()),
            cancelled: r.cancelled,
            failed: r.failed(),
            failure: if r.failed() {
                inner.error_text(r.failure_code(), r.failure_message())
            } else {
                String::new()
            },
        })
    }

    pub fn needs_confirmation(&self) -> bool {
        let inner = self.inner.borrow();
        let Some(scheduler) = &inner.scheduler else {
            return false;
        };
        scheduler
            .status()
            .last_report
            .is_some_and(|r| r.needs_confirmation)
    }

    pub fn pending_deletions(&self) -> Vec<PendingDeletionView> {
        let inner = self.inner.borrow();
        let Some(scheduler) = &inner.scheduler else {
            return Vec::new();
        };
        let status = scheduler.status();
        let Some(report) = &status.last_report else {
            return Vec::new();
        };
        if !report.needs_confirmation {
            return Vec::new();
        }
        report
            .pending_deletions
            .iter()
            .map(|c| PendingDeletionView {
                path: c.path.clone(),
                action: sync_action_name(c.action).to_owned(),
            })
            .collect()
    }

    pub fn testing(&self) -> bool {
        self.inner.borrow().testing > 0
    }

    pub fn encryption_busy(&self) -> bool {
        self.inner.borrow().encryption_busy > 0
    }

    pub fn syncthing_status(&self) -> SyncthingStatusView {
        self.inner.borrow().syncthing_status.clone()
    }

    pub fn conflicts(&self) -> Vec<ConflictView> {
        self.inner.borrow().conflicts.clone()
    }

    pub fn conflict_count(&self) -> usize {
        self.inner.borrow().conflicts.len()
    }

    pub fn conflict_copies(&self) -> Vec<String> {
        self.inner
            .borrow()
            .conflicts
            .iter()
            .map(|c| c.copy.clone())
            .collect()
    }

    pub fn app_status(&self) -> AppStatus {
        AppStatus {
            state: self.state(),
            text: self.status_text(),
            last_sync: self.last_sync(),
        }
    }

    pub fn live(&self) -> Option<LiveSyncView> {
        self.inner.borrow().live.clone()
    }

    pub fn next_sync_ms(&self) -> i64 {
        let inner = self.inner.borrow();
        inner
            .scheduler
            .as_ref()
            .and_then(|s| s.status().next_sync)
            .unwrap_or(0)
    }

    pub fn retrying(&self) -> bool {
        self.inner
            .borrow()
            .scheduler
            .as_ref()
            .is_some_and(|s| s.status().retrying)
    }

    // ---- Server versions ------------------------------------------------------------------------

    /// True when syncing a plain Nextcloud folder (whose server may keep earlier versions).
    pub fn keeps_server_versions(&self) -> bool {
        let inner = self.inner.borrow();
        inner.client.is_some() && inner.encrypting.is_none() && inner.folder_transport.is_none()
    }

    /// Lists earlier versions Nextcloud keeps for `path` (newest first).
    pub fn server_versions(&self, path: &str, done: Box<dyn FnOnce(Vec<FileVersion>)>) {
        let client = {
            let inner = self.inner.borrow();
            if inner.client.is_some()
                && inner.encrypting.is_none()
                && inner.folder_transport.is_none()
            {
                inner.client.clone()
            } else {
                None
            }
        };
        let Some(client) = client else {
            done(Vec::new());
            return;
        };
        client.versions(
            path,
            Box::new(move |result| {
                if result.error.is_error() {
                    done(Vec::new());
                } else {
                    done(result.versions);
                }
            }),
        );
    }

    /// Fetches the bytes of one server version (`id` from [`Self::server_versions`]).
    pub fn server_version_text(&self, path: &str, id: &str, done: Box<dyn FnOnce(bool, Vec<u8>)>) {
        let client = {
            let inner = self.inner.borrow();
            if inner.client.is_some()
                && inner.encrypting.is_none()
                && inner.folder_transport.is_none()
            {
                inner.client.clone()
            } else {
                None
            }
        };
        let Some(client) = client else {
            done(false, Vec::new());
            return;
        };
        client.get_version(
            path,
            id,
            Box::new(move |result| {
                done(!result.error.is_error(), result.data);
            }),
        );
    }

    // ---- Actions --------------------------------------------------------------------------------

    /// Holds sync runs until [`Self::release_sync`], invoking `ready` on a later event-loop turn
    /// once no run is in flight.
    pub fn hold_sync(&self, ready: Box<dyn FnOnce()>) {
        let scheduler = {
            let mut inner = self.inner.borrow_mut();
            inner.held = true;
            inner.hold_ready = Some(ready);
            inner.scheduler.clone()
        };
        if let Some(scheduler) = scheduler {
            scheduler.set_held(true);
        }
        hold_ready_if_idle(&self.inner);
    }

    /// Releases a hold from [`Self::hold_sync`].
    pub fn release_sync(&self) {
        let (scheduler, blocked) = {
            let mut inner = self.inner.borrow_mut();
            inner.held = false;
            inner.hold_ready = None;
            (inner.scheduler.clone(), inner.sync_blocked())
        };
        if let Some(scheduler) = scheduler {
            scheduler.set_held(blocked);
        }
    }

    /// Syncs now (or joins a running sync).
    pub fn sync_now(&self) {
        ask_key_check(&self.inner);
        let scheduler = self.inner.borrow().scheduler.clone();
        let Some(scheduler) = scheduler else {
            let mut inner = self.inner.borrow_mut();
            if inner.vault.is_some() && inner.folder_shared() {
                let text = inner.shared_folder_text();
                inner.emit(SyncEvent::ErrorOccurred { message: text });
            } else if inner.nextcloud.enabled && !inner.nextcloud.is_complete() {
                inner.emit(SyncEvent::ErrorOccurred {
                    message: tr!(
                        "brulion::shell::WorkspaceSync",
                        "Nextcloud is not set up completely: server, user and app password are needed."
                    ),
                });
            }
            return;
        };
        scheduler.sync_now(None, SyncTrigger::Manual);
    }

    /// Confirms held-back deletions when `expected_paths` matches the pending list (empty = no check).
    pub fn confirm_deletions(&self, expected_paths: &[String]) {
        let scheduler = {
            let inner = self.inner.borrow();
            let Some(scheduler) = inner.scheduler.clone() else {
                return;
            };
            let status = scheduler.status();
            let Some(report) = &status.last_report else {
                return;
            };
            if !report.needs_confirmation {
                return;
            }
            let mut pending: Vec<String> = report
                .pending_deletions
                .iter()
                .map(|c| c.path.clone())
                .collect();
            let mut expected: Vec<String> = expected_paths.to_vec();
            pending.sort();
            expected.sort();
            if !expected_paths.is_empty() && pending != expected {
                drop(inner);
                let mut inner = self.inner.borrow_mut();
                inner.emit(SyncEvent::ErrorOccurred {
                    message: tr!(
                        "brulion::shell::WorkspaceSync",
                        "The list of files to delete has changed. Check it again."
                    ),
                });
                inner.emit(SyncEvent::StatusChanged);
                return;
            }
            scheduler
        };
        scheduler.sync_now_confirming_deletions(None);
    }

    /// Re-downloads from the server (or device folder) forgetting prior sync state (`start_over`).
    pub fn download_from_server(&self) {
        let scheduler = self.inner.borrow().scheduler.clone();
        let Some(scheduler) = scheduler else {
            self.sync_now();
            return;
        };
        scheduler.sync_now_starting_over(None);
    }

    /// Cancels an in-flight sync between files.
    pub fn cancel_sync(&self) {
        let engine = self.inner.borrow().engine.clone();
        if let Some(engine) = engine
            && engine.is_syncing()
        {
            engine.cancel();
        }
    }

    /// Tests Nextcloud credentials and folder without saving them (`SyncEvent::ConnectionTested`).
    pub fn test_connection(&self, url: &str, user: &str, password: &str, folder: &str) {
        let base = dav_url_for(url, user, folder);
        if base.is_empty() {
            self.inner.borrow_mut().emit(SyncEvent::ConnectionTested {
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceSync",
                    "Enter the server address and the user name."
                ),
            });
            return;
        }
        let (secret, transport, runtime) = {
            let inner = self.inner.borrow();
            let same_account =
                same_nextcloud_account(url, user, &inner.nextcloud.url, &inner.nextcloud.user);
            let secret = if !password.is_empty() {
                password.to_owned()
            } else if same_account {
                inner.nextcloud.password.clone()
            } else {
                String::new()
            };
            (secret, inner.transport.clone(), Rc::clone(&inner.runtime))
        };
        if secret.is_empty() {
            self.inner.borrow_mut().emit(SyncEvent::ConnectionTested {
                ok: false,
                message: tr!("brulion::shell::WorkspaceSync", "Enter an app password."),
            });
            return;
        }
        let post = post_from_runtime(&runtime);
        let now_ms = monotonic_from_runtime(&runtime);
        let client = Rc::new(WebDavClient::new(
            &base,
            user.trim(),
            &secret,
            transport,
            post,
            now_ms,
        ));
        let probe_id = {
            let mut inner = self.inner.borrow_mut();
            inner.testing += 1;
            inner.emit(SyncEvent::TestingChanged);
            inner.add_probe(Rc::clone(&client))
        };
        let weak = Rc::downgrade(&self.inner);
        client.test(Box::new(move |result| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            if result.ok {
                let probe = rc.borrow().probe(probe_id);
                let Some(probe) = probe else {
                    return;
                };
                let weak2 = Rc::downgrade(&rc);
                probe.stat(
                    KEY_FILE_PATH,
                    Box::new(move |key| {
                        let Some(rc) = weak2.upgrade() else {
                            return;
                        };
                        let dropped = {
                            let mut inner = rc.borrow_mut();
                            let dropped = inner.take_probe(probe_id);
                            inner.testing -= 1;
                            inner.emit(SyncEvent::TestingChanged);
                            let message = if key.entry.is_some() && !inner.nextcloud.encrypted {
                                tr!(
                                    "brulion::shell::WorkspaceSync",
                                    "Connected. This folder is encrypted: turn on “Encrypt on the server” and enter its password."
                                )
                            } else {
                                tr!(
                                    "brulion::shell::WorkspaceSync",
                                    "Connected. The folder is ready for syncing."
                                )
                            };
                            inner.emit(SyncEvent::ConnectionTested { ok: true, message });
                            dropped
                        };
                        drop(dropped);
                    }),
                );
                return;
            }
            let dropped = {
                let mut inner = rc.borrow_mut();
                let dropped = inner.take_probe(probe_id);
                inner.testing -= 1;
                inner.emit(SyncEvent::TestingChanged);
                if result.error.is(WebDavErrorCode::NotFound) {
                    inner.emit(SyncEvent::ConnectionTested {
                        ok: true,
                        message: tr!(
                            "brulion::shell::WorkspaceSync",
                            "Connected. The folder will be created by the first sync."
                        ),
                    });
                } else {
                    let message = inner.error_text(
                        web_dav_error_code_name(result.error.code),
                        &result.error.message,
                    );
                    inner.emit(SyncEvent::ConnectionTested { ok: false, message });
                }
                dropped
            };
            drop(dropped);
        }));
    }

    /// Queries Syncthing for the open vault's folder status now.
    pub fn refresh_syncthing(&self) {
        refresh_syncthing(&self.inner);
    }

    // ---- Conflicts ------------------------------------------------------------------------------

    /// Texts and metadata of a conflict copy for the merge view; `None` when unknown.
    pub fn conflict_details(&self, copy: &str) -> Option<ConflictDetailsView> {
        let (conflict, vault) = {
            let inner = self.inner.borrow();
            (conflict_for(&inner, copy)?, inner.vault.clone()?)
        };
        let mut ours = String::new();
        let mut original_exists = false;
        let mut theirs = String::new();
        if conflict.text {
            let mut v = vault.borrow_mut();
            if let Some(text) = v.read_text(&conflict.original) {
                ours = text;
                original_exists = true;
            }
            if let Some(text) = v.read_text(&conflict.copy) {
                theirs = text;
            }
        }
        Some(ConflictDetailsView {
            conflict,
            ours,
            original_exists,
            theirs,
        })
    }

    /// Writes `merged_text` into `original` (recording the old text in History unthrottled) and
    /// moves the conflict copy to the trash.
    pub fn resolve_conflict(&self, original: &str, copy: &str, merged_text: &str) -> bool {
        let o = paths::normalize(original);
        let vault = {
            let inner = self.inner.borrow();
            let Some(conflict) = conflict_for(&inner, copy) else {
                return false;
            };
            if conflict.original != o {
                return false;
            }
            let Some(vault) = inner.vault.clone() else {
                return false;
            };
            vault
        };
        let write_err = {
            let mut v = vault.borrow_mut();
            let current = v.read_text(&o);
            let unchanged = current.as_deref() == Some(merged_text);
            if !unchanged
                && !write_text_keeping_history(&mut v, &o, merged_text, ChangeSource::User)
            {
                Some(v.error_string().to_owned())
            } else {
                None
            }
        };
        if let Some(err) = write_err {
            self.inner.borrow_mut().emit(SyncEvent::ErrorOccurred {
                message: tr!(
                    "brulion::shell::WorkspaceSync",
                    "Could not save %1: %2",
                    paths::page_title(&o),
                    err
                ),
            });
            return false;
        }
        self.discard_conflict_copy(copy)
    }

    /// Writes `bytes` into `original` (recording replaced bytes in History unthrottled) and
    /// optionally moves `copy` to the trash.
    pub fn resolve_conflict_bytes(
        &self,
        original: &str,
        copy: &str,
        bytes: &[u8],
        remove_copy: bool,
    ) -> bool {
        let o = paths::normalize(original);
        let vault = {
            let inner = self.inner.borrow();
            let Some(conflict) = conflict_for(&inner, copy) else {
                return false;
            };
            if conflict.original != o {
                return false;
            }
            let Some(vault) = inner.vault.clone() else {
                return false;
            };
            vault
        };
        let write_err = {
            let mut v = vault.borrow_mut();
            let current = v.read_binary(&o);
            let unchanged = current.as_deref() == Some(bytes);
            if !unchanged {
                write_bytes_keeping_history(&mut v, &o, bytes, ChangeSource::User).err()
            } else {
                None
            }
        };
        if let Some(err) = write_err {
            self.inner.borrow_mut().emit(SyncEvent::ErrorOccurred {
                message: tr!(
                    "brulion::shell::WorkspaceSync",
                    "Could not save %1: %2",
                    paths::page_title(&o),
                    err
                ),
            });
            return false;
        }
        !remove_copy || self.discard_conflict_copy(copy)
    }

    /// Keeps the original as is and moves the conflict copy to the trash.
    pub fn discard_conflict_copy(&self, copy: &str) -> bool {
        let (copy_path, vault) = {
            let inner = self.inner.borrow();
            let Some(conflict) = conflict_for(&inner, copy) else {
                return false;
            };
            let Some(vault) = inner.vault.clone() else {
                return false;
            };
            (conflict.copy, vault)
        };
        let err = {
            let mut v = vault.borrow_mut();
            if v.remove(&copy_path, ChangeSource::User) {
                None
            } else {
                Some(v.error_string().to_owned())
            }
        };
        if let Some(err) = err {
            self.inner.borrow_mut().emit(SyncEvent::ErrorOccurred {
                message: tr!(
                    "brulion::shell::WorkspaceSync",
                    "Could not move the conflict copy to the trash: %1",
                    err
                ),
            });
            return false;
        }
        refresh_conflicts(&self.inner);
        true
    }
}

impl Drop for WorkspaceSync {
    fn drop(&mut self) {
        teardown(&self.inner);
        let (syncthing, probes) = {
            let mut inner = self.inner.borrow_mut();
            let mut st_handle = inner.syncthing_timer;
            inner.syncthing_timer = 0;
            inner.syncthing_timer_active = false;
            inner.cancel_timer(&mut st_handle);
            let syncthing = inner.syncthing.take();
            let probes = std::mem::take(&mut inner.active_probes);
            (syncthing, probes)
        };
        drop(syncthing);
        drop(probes);
    }
}

// -------------------------------------------------------------------------------------------------
// Internal lifecycle & wiring helpers

fn make_engine_clock(
    runtime: Rc<dyn SyncRuntime>,
    clock_override: Rc<RefCell<Option<Rc<dyn Fn() -> SyncTime>>>>,
) -> Rc<dyn Fn() -> SyncTime> {
    Rc::new(move || {
        let override_clock = clock_override.borrow().clone();
        match override_clock {
            Some(c) => c(),
            None => runtime.now(),
        }
    })
}

fn teardown(inner_rc: &Rc<RefCell<Inner>>) {
    let (had, scheduler, engine, client, encrypting, folder_transport) = {
        let mut inner = inner_rc.borrow_mut();
        let had = inner.scheduler.is_some();
        let mut start_h = inner.start_timer;
        inner.start_timer = 0;
        inner.cancel_timer(&mut start_h);

        let scheduler = inner.scheduler.take();
        let engine = inner.engine.take();
        let client = inner.client.take();
        let encrypting = inner.encrypting.take();
        inner.key_check = KeyCheck::None;
        inner.encrypted_elsewhere = false;
        let folder_transport = inner.folder_transport.take();
        inner.suspend_pdf_readers(false);

        let mut live_h = inner.live_timer;
        inner.live_timer = 0;
        inner.cancel_timer(&mut live_h);

        let mut tick_h = inner.live_tick_timer;
        inner.live_tick_timer = 0;
        inner.live_tick_active = false;
        inner.cancel_timer(&mut tick_h);

        if inner.live.take().is_some() {
            inner.emit(SyncEvent::LiveChanged);
        }
        (had, scheduler, engine, client, encrypting, folder_transport)
    };
    // Drop in strict order: scheduler -> engine -> client -> encrypting -> folder_transport.
    drop(scheduler);
    drop(engine);
    drop(client);
    drop(encrypting);
    drop(folder_transport);

    hold_ready_if_idle(inner_rc);
    if had {
        let mut inner = inner_rc.borrow_mut();
        inner.emit(SyncEvent::ConfigurationChanged);
        inner.emit(SyncEvent::StatusChanged);
    }
}

fn rebuild(inner_rc: &Rc<RefCell<Inner>>) {
    teardown(inner_rc);
    let uses_folder = inner_rc.borrow().uses_device_folder();
    if uses_folder {
        let (has_vault, address, name, opener, runtime) = {
            let inner = inner_rc.borrow();
            (
                inner.vault.is_some(),
                inner.device_folder.address.clone(),
                inner.device_folder.name.clone(),
                inner.folder_opener.clone(),
                Rc::clone(&inner.runtime),
            )
        };
        if !has_vault {
            let mut inner = inner_rc.borrow_mut();
            inner.emit(SyncEvent::ConfigurationChanged);
            inner.emit(SyncEvent::StatusChanged);
            return;
        }
        let storage = opener.and_then(|open| open(&address));
        let Some(storage) = storage else {
            let mut inner = inner_rc.borrow_mut();
            if inner.folder_notice != address {
                inner.folder_notice = address.clone();
                log::warn!(
                    target: "brulion.sync",
                    "Folder sync: this device cannot reach the folder {address}"
                );
            }
            inner.emit(SyncEvent::ConfigurationChanged);
            inner.emit(SyncEvent::StatusChanged);
            return;
        };
        let describe = storage.describe();
        let base = inner_rc.borrow().device_folder_url();
        let post = post_from_runtime(&runtime);
        let now_ms = monotonic_from_runtime(&runtime);
        let folder_transport = Rc::new(FolderDavTransport::new(Some(storage), &base, post.clone()));
        let client = Rc::new(WebDavClient::new(
            &base,
            "device",
            "",
            Some(Rc::clone(&folder_transport) as Rc<dyn HttpTransport>),
            post,
            now_ms,
        ));
        // One request at a time: the folder's storage answers them one after another anyway.
        client.set_list_concurrency(1);
        {
            let mut inner = inner_rc.borrow_mut();
            inner.folder_transport = Some(folder_transport);
            inner.client = Some(client);
        }
        start_engine(inner_rc, FOLDER_INTERVAL_MS, FOLDER_DEBOUNCE_MS, false);
        log::info!(
            target: "brulion.sync",
            "Folder sync: \"{name}\" ({describe})"
        );
        return;
    }

    // Check shared-folder guard before starting Nextcloud sync.
    {
        let mut inner = inner_rc.borrow_mut();
        if inner.vault.is_some() && inner.folder_shared() {
            let notice = format!(
                "{}\n{}",
                inner.nextcloud.shared_with,
                default_folder(&inner.nextcloud.folder)
            );
            if notice != inner.shared_notice {
                inner.shared_notice = notice;
                log::warn!(
                    target: "brulion.sync",
                    "Nextcloud sync stopped: the notebook \"{}\" on this device also syncs with the server folder {}",
                    file_name_of(&inner.nextcloud.shared_with),
                    default_folder(&inner.nextcloud.folder)
                );
                let msg = inner.shared_folder_text();
                inner.emit(SyncEvent::FolderSharingFound { message: msg });
            }
        } else {
            inner.shared_notice.clear();
        }
        if inner.vault.is_none() || !inner.nextcloud.is_complete() || inner.folder_shared() {
            inner.emit(SyncEvent::ConfigurationChanged);
            inner.emit(SyncEvent::StatusChanged);
            return;
        }
    }

    let (base, nc, transport, runtime) = {
        let inner = inner_rc.borrow();
        (
            inner.current_dav_url(),
            inner.nextcloud.clone(),
            inner.transport.clone(),
            Rc::clone(&inner.runtime),
        )
    };
    let mut to_server = transport;
    let mut encrypting: Option<Rc<EncryptingTransport>> = None;
    if nc.encrypted {
        let keys = Keys::from_notebook_key(&nc.notebook_key);
        if !keys.is_valid() {
            log::info!(
                target: "brulion.sync",
                "Nextcloud sync: the server folder is encrypted and this device has no key for it yet"
            );
            let mut inner = inner_rc.borrow_mut();
            inner.emit(SyncEvent::ConfigurationChanged);
            inner.emit(SyncEvent::StatusChanged);
            return;
        }
        let enc = Rc::new(EncryptingTransport::new(to_server, &base, keys));
        to_server = Some(Rc::clone(&enc) as Rc<dyn HttpTransport>);
        encrypting = Some(enc);
    }

    let post = post_from_runtime(&runtime);
    let now_ms = monotonic_from_runtime(&runtime);
    let client = Rc::new(WebDavClient::new(
        &base,
        nc.user.trim(),
        &nc.password,
        to_server,
        post,
        now_ms,
    ));
    let plain = encrypting.is_none();
    {
        let mut inner = inner_rc.borrow_mut();
        inner.encrypting = encrypting;
        inner.client = Some(client);
    }
    let interval_ms = if nc.interval_minutes > 0 {
        i64::from(nc.interval_minutes) * 60_000
    } else {
        DAILY_MS
    };
    start_engine(inner_rc, interval_ms, 0, true);

    let trimmed_url = nc.url.trim();
    let server = if trimmed_url.contains("://") {
        Url::parse(trimmed_url, ParsingMode::Tolerant)
    } else {
        Url::parse(&format!("https://{trimmed_url}"), ParsingMode::Tolerant)
    };
    let server_shown = server.to_string_removing(true, true, true);
    let cadence = if nc.interval_minutes > 0 {
        format!("{} min", nc.interval_minutes)
    } else {
        "day".to_owned()
    };
    let enc_suffix = if plain { "" } else { ", end-to-end encrypted" };
    log::info!(
        target: "brulion.sync",
        "Nextcloud sync: user {} at {server_shown}, folder {}, every {cadence}{enc_suffix}",
        nc.user.trim(),
        default_folder(&nc.folder)
    );
    if plain {
        check_not_encrypted(inner_rc);
    }
}

fn start_engine(
    inner_rc: &Rc<RefCell<Inner>>,
    interval_ms: i64,
    debounce_ms: i64,
    needs_network: bool,
) {
    let (
        vault,
        store,
        client,
        device,
        runtime,
        clock_override,
        next_run_number,
        held,
        online_check,
        automatic,
        store_locker,
    ) = {
        let inner = inner_rc.borrow();
        let (Some(vault), Some(store), Some(client)) = (
            inner.vault.clone(),
            inner.store.clone(),
            inner.client.clone(),
        ) else {
            return;
        };
        (
            vault,
            store,
            client,
            inner.device_name_sanitized(),
            Rc::clone(&inner.runtime),
            Rc::clone(&inner.clock_override),
            inner.history.as_ref().map(|h| h.next_number()),
            inner.held,
            inner.online_check.clone(),
            inner.automatic,
            inner.platform.store_locker(),
        )
    };

    let post = post_from_runtime(&runtime);
    let monotonic = monotonic_from_runtime(&runtime);
    let clock = make_engine_clock(Rc::clone(&runtime), Rc::clone(&clock_override));
    let remote: Rc<dyn Remote> = Rc::clone(&client) as Rc<dyn Remote>;
    let engine = Rc::new(SyncEngine::new(
        &vault, &remote, &store, &device, post, clock, monotonic,
    ));
    client.on_exchange(engine.exchange_sink());
    if let Some(locker) = store_locker {
        engine.set_store_locker(Some(locker));
    }
    if let Some(next_num) = next_run_number {
        engine.set_next_run_number(next_num);
    }
    if !needs_network {
        engine.set_concurrency(1);
    }

    let timers: Rc<dyn SchedulerTimers> =
        Rc::new(RuntimeTimers::new(Rc::clone(&runtime), clock_override));
    let runner: Rc<dyn SyncRunner> = Rc::clone(&engine) as Rc<dyn SyncRunner>;
    let scheduler = SyncScheduler::new(runner, timers);
    scheduler.set_held(held);
    scheduler.set_interval(interval_ms);
    if debounce_ms > 0 {
        scheduler.set_debounce(debounce_ms);
    }
    if !needs_network {
        scheduler.set_online_check(Some(Box::new(|| true)));
    } else if let Some(check) = online_check {
        scheduler.set_online_check(Some(Box::new(move || check())));
    }

    // Wire scheduler listeners.
    let w_status = Rc::downgrade(inner_rc);
    scheduler.on_status_changed(Box::new(move || {
        if let Some(rc) = w_status.upgrade() {
            {
                let mut inner = rc.borrow_mut();
                inner.last_status_text = inner.status_text();
                inner.emit(SyncEvent::StatusChanged);
            }
            crate::runs::schedule_live(&rc);
        }
    }));
    let w_prog = Rc::downgrade(inner_rc);
    scheduler.on_progress_changed(Box::new(move || {
        if let Some(rc) = w_prog.upgrade() {
            crate::runs::schedule_live(&rc);
        }
    }));
    let w_start = Rc::downgrade(inner_rc);
    scheduler.on_run_started(Box::new(move |_| {
        if let Some(rc) = w_start.upgrade() {
            rc.borrow_mut().suspend_pdf_readers(true);
            crate::runs::schedule_live(&rc);
        }
    }));
    let w_fin = Rc::downgrade(inner_rc);
    scheduler.on_run_finished(Box::new(move |report: &SyncReport, stalled: bool| {
        if let Some(rc) = w_fin.upgrade() {
            crate::runs::on_run_finished(&rc, report, stalled);
            let runtime = Rc::clone(&rc.borrow().runtime);
            let w_hold = Rc::downgrade(&rc);
            runtime.post(Box::new(move || {
                if let Some(rc) = w_hold.upgrade() {
                    hold_ready_if_idle(&rc);
                }
            }));
        }
    }));
    let w_synced = Rc::downgrade(inner_rc);
    scheduler.on_synced(Box::new(move |report: &SyncReport| {
        if let Some(rc) = w_synced.upgrade() {
            on_synced(&rc, report);
        }
    }));

    {
        let mut inner = inner_rc.borrow_mut();
        inner.engine = Some(engine);
        inner.scheduler = Some(scheduler);
    }

    if automatic {
        let weak = Rc::downgrade(inner_rc);
        let handle = runtime.start_timer(
            WorkspaceSync::START_DELAY_MS,
            Box::new(move || {
                if let Some(rc) = weak.upgrade() {
                    rc.borrow_mut().start_timer = 0;
                    ask_key_check(&rc);
                    let (scheduler, automatic) = {
                        let inner = rc.borrow();
                        (inner.scheduler.clone(), inner.automatic)
                    };
                    if automatic && let Some(scheduler) = scheduler {
                        scheduler.start();
                    }
                }
            }),
        );
        inner_rc.borrow_mut().start_timer = handle;
    }

    let mut inner = inner_rc.borrow_mut();
    inner.emit(SyncEvent::ConfigurationChanged);
    inner.emit(SyncEvent::StatusChanged);
}

fn check_not_encrypted(inner_rc: &Rc<RefCell<Inner>>) {
    let scheduler = {
        let mut inner = inner_rc.borrow_mut();
        inner.key_check = KeyCheck::Waiting;
        inner.scheduler.clone()
    };
    if let Some(scheduler) = scheduler {
        scheduler.set_held(true);
    }
}

fn ask_key_check(inner_rc: &Rc<RefCell<Inner>>) {
    let client = {
        let mut inner = inner_rc.borrow_mut();
        if inner.key_check != KeyCheck::Waiting {
            return;
        }
        let Some(client) = inner.client.clone() else {
            return;
        };
        inner.key_check = KeyCheck::Asking;
        client
    };
    let weak = Rc::downgrade(inner_rc);
    client.stat(
        KEY_FILE_PATH,
        Box::new(move |key| {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let (scheduler, held, encrypted_elsewhere) = {
                let mut inner = rc.borrow_mut();
                inner.key_check = KeyCheck::Done;
                inner.encrypted_elsewhere = key.entry.is_some();
                if inner.encrypted_elsewhere {
                    log::warn!(
                        target: "brulion.sync",
                        "Nextcloud sync stopped: the server folder is end-to-end encrypted, and encryption is off here"
                    );
                }
                (
                    inner.scheduler.clone(),
                    inner.held,
                    inner.encrypted_elsewhere,
                )
            };
            if !encrypted_elsewhere && let Some(scheduler) = scheduler {
                scheduler.set_held(held);
            }
            let mut inner = rc.borrow_mut();
            inner.emit(SyncEvent::ConfigurationChanged);
            inner.emit(SyncEvent::StatusChanged);
        }),
    );
}

pub(crate) fn hold_ready_if_idle(inner_rc: &Rc<RefCell<Inner>>) {
    let (ready, runtime) = {
        let mut inner = inner_rc.borrow_mut();
        if inner.hold_ready.is_none() || inner.scheduler.as_ref().is_some_and(|s| s.is_running()) {
            return;
        }
        (inner.hold_ready.take(), Rc::clone(&inner.runtime))
    };
    if let Some(ready) = ready {
        runtime.post(ready);
    }
}

fn on_synced(inner_rc: &Rc<RefCell<Inner>>, report: &SyncReport) {
    refresh_conflicts(inner_rc);
    if !report.conflicts.is_empty() {
        inner_rc.borrow_mut().emit(SyncEvent::ConflictsFound {
            count: report.conflicts.len() as i32,
        });
    }
}

// -------------------------------------------------------------------------------------------------
// Syncthing

fn stop_syncthing_timer(inner_rc: &Rc<RefCell<Inner>>) {
    let mut inner = inner_rc.borrow_mut();
    inner.syncthing_timer_active = false;
    let mut handle = inner.syncthing_timer;
    inner.syncthing_timer = 0;
    inner.cancel_timer(&mut handle);
}

fn start_syncthing_timer(inner_rc: &Rc<RefCell<Inner>>) {
    let runtime = {
        let mut inner = inner_rc.borrow_mut();
        let mut old = inner.syncthing_timer;
        inner.syncthing_timer = 0;
        inner.cancel_timer(&mut old);
        inner.syncthing_timer_active = true;
        Rc::clone(&inner.runtime)
    };
    let weak = Rc::downgrade(inner_rc);
    let handle = runtime.start_timer(
        WorkspaceSync::SYNCTHING_POLL_MS,
        Box::new(move || {
            let Some(rc) = weak.upgrade() else {
                return;
            };
            let still_active = {
                let mut inner = rc.borrow_mut();
                inner.syncthing_timer = 0;
                inner.syncthing_timer_active && inner.syncthing.is_some()
            };
            if still_active {
                refresh_syncthing(&rc);
                start_syncthing_timer(&rc);
            }
        }),
    );
    inner_rc.borrow_mut().syncthing_timer = handle;
}

fn rebuild_syncthing(inner_rc: &Rc<RefCell<Inner>>) {
    stop_syncthing_timer(inner_rc);
    let (old_syncthing, should_refresh, app_active) = {
        let mut inner = inner_rc.borrow_mut();
        let old = inner.syncthing.take();
        inner.syncthing_folder_id.clear();
        inner.syncthing_generation += 1;
        let folder_marker = inner.vault.as_ref().is_some_and(|v| {
            let v = v.borrow();
            let marker = format!("{}/.stfolder", v.root_path());
            v.fs().metadata(&marker).is_some_and(|m| m.exists())
        });
        inner.syncthing_status = SyncthingStatusView {
            enabled: false,
            folder: folder_marker,
            connected: -1,
            ..SyncthingStatusView::default()
        };
        if inner.vault.is_some() {
            let mut settings = inner.syncthing_settings.clone();
            // This machine's key goes to this machine's Syncthing only (its config's address or
            // loopback): an address typed into the settings may belong to another device.
            if settings.api_key.is_empty()
                && inner.discovery
                && let Some(found) = discover_syncthing_config(inner.platform.as_ref())
                && (settings.url.is_empty()
                    || settings.url == found.url
                    || is_loopback_url(&settings.url))
            {
                settings.api_key = found.api_key;
                if settings.url.is_empty() {
                    settings.url = found.url;
                }
            }
            if !settings.api_key.is_empty() {
                let post = post_from_runtime(&inner.runtime);
                let now_ms = monotonic_from_runtime(&inner.runtime);
                let client = Rc::new(SyncthingClient::new(
                    &settings.api_key,
                    inner.transport.clone(),
                    &settings.url,
                    post,
                    now_ms,
                ));
                client.set_home(&inner.platform.home_dir());
                inner.syncthing = Some(client);
                inner.syncthing_status.enabled = true;
                inner.syncthing_status.state = "unknown".to_owned();
            } else if folder_marker {
                inner.syncthing_status.text = tr!(
                    "brulion::shell::WorkspaceSync",
                    "Shared with Syncthing. Add its API key to see the sync status."
                );
            }
        }
        inner.emit(SyncEvent::SyncthingChanged);
        (old, inner.syncthing.is_some(), inner.app_active)
    };
    drop(old_syncthing);
    if should_refresh {
        refresh_syncthing(inner_rc);
        if app_active {
            start_syncthing_timer(inner_rc);
        }
    }
}

fn apply_syncthing_status(
    weak: &Weak<RefCell<Inner>>,
    generation: i32,
    st: &SyncthingStatus,
    label: &str,
) {
    let Some(rc) = weak.upgrade() else {
        return;
    };
    let mut inner = rc.borrow_mut();
    if generation != inner.syncthing_generation {
        return;
    }
    let mut m = inner.syncthing_status.clone();
    m.state = st.state.clone();
    m.completion = st.completion;
    m.need_bytes = st.need_bytes;
    m.global_bytes = st.global_bytes;
    m.connected = st.connected.unwrap_or(-1);
    m.errors = st.errors;
    m.folder_id = st.folder_id.clone();
    m.folder_label = label.to_owned();
    m.error = st.error.clone();
    m.text = if st.state == "offline" {
        tr!(
            "brulion::shell::WorkspaceSync",
            "Syncthing is not running on this device."
        )
    } else if st.state == "error" || st.errors > 0 {
        tr!(
            "brulion::shell::WorkspaceSync",
            "Syncthing reports errors in this folder."
        )
    } else if st.state == "syncing" || st.state == "sync-preparing" {
        tr!(
            "brulion::shell::WorkspaceSync",
            "Syncthing is syncing (%1 %).",
            number_f(st.completion, 0)
        )
    } else if st.state == "scanning" {
        tr!(
            "brulion::shell::WorkspaceSync",
            "Syncthing is scanning the folder."
        )
    } else if st.connected == Some(0) {
        tr!(
            "brulion::shell::WorkspaceSync",
            "Up to date. No other device is connected right now."
        )
    } else if let Some(connected) = st.connected {
        tr!(
            "brulion::shell::WorkspaceSync",
            "Up to date with %n device(s)."
        )
        .replace("%n", &connected.to_string())
    } else {
        tr!("brulion::shell::WorkspaceSync", "Up to date.")
    };
    if m != inner.syncthing_status {
        inner.syncthing_status = m;
        inner.emit(SyncEvent::SyncthingChanged);
    }
}

fn refresh_syncthing(inner_rc: &Rc<RefCell<Inner>>) {
    let (client, root_path, generation, folder_id, folder_label) = {
        let mut inner = inner_rc.borrow_mut();
        let (Some(client), Some(vault)) = (inner.syncthing.clone(), inner.vault.clone()) else {
            return;
        };
        inner.syncthing_generation += 1;
        let generation = inner.syncthing_generation;
        let root = vault.borrow().root_path().to_owned();
        let fid = inner.syncthing_folder_id.clone();
        let label = inner.syncthing_status.folder_label.clone();
        (client, root, generation, fid, label)
    };

    let weak = Rc::downgrade(inner_rc);
    if !folder_id.is_empty() {
        client.status(
            &folder_id,
            Box::new(move |st| {
                apply_syncthing_status(&weak, generation, &st, &folder_label);
            }),
        );
        return;
    }

    client.find_folder_for_path(
        &root_path,
        Box::new(
            move |(folder, error): (Option<SyncthingFolder>, SyncthingError)| {
                let Some(rc) = weak.upgrade() else {
                    return;
                };
                let (client_opt, label, fid) = {
                    let mut inner = rc.borrow_mut();
                    if generation != inner.syncthing_generation || inner.syncthing.is_none() {
                        return;
                    }
                    if error.is_error() || folder.is_none() {
                        let mut m = inner.syncthing_status.clone();
                        m.state = if error.is_error() {
                            "offline".to_owned()
                        } else {
                            "not-shared".to_owned()
                        };
                        m.error = error.message;
                        m.text = if error.is_error() {
                            if error.status == 401 || error.status == 403 {
                                tr!(
                                    "brulion::shell::WorkspaceSync",
                                    "Syncthing refused the API key."
                                )
                            } else {
                                tr!(
                                    "brulion::shell::WorkspaceSync",
                                    "Syncthing is not running on this device."
                                )
                            }
                        } else {
                            tr!(
                                "brulion::shell::WorkspaceSync",
                                "This notebook folder is not shared in Syncthing."
                            )
                        };
                        if m != inner.syncthing_status {
                            inner.syncthing_status = m;
                            inner.emit(SyncEvent::SyncthingChanged);
                        }
                        return;
                    }
                    let f = folder.expect("checked above");
                    inner.syncthing_folder_id = f.id.clone();
                    inner.syncthing_status.folder_label = f.label.clone();
                    (inner.syncthing.clone(), f.label, f.id)
                };
                if let Some(client) = client_opt {
                    let weak2 = Rc::downgrade(&rc);
                    client.status(
                        &fid,
                        Box::new(move |st| {
                            apply_syncthing_status(&weak2, generation, &st, &label);
                        }),
                    );
                }
            },
        ),
    );
}

// -------------------------------------------------------------------------------------------------
// Conflicts

fn refresh_conflicts(inner_rc: &Rc<RefCell<Inner>>) {
    let vault = inner_rc.borrow().vault.clone();
    let list = if let Some(vault) = vault {
        let v = vault.borrow();
        let files = v.files();
        let inner = inner_rc.borrow();
        let mut out = Vec::new();
        for c in find_conflicts(&files) {
            let parsed_time = date_time_from_iso(&c.time);
            let when = inner.human(parsed_time.as_ref());
            let drawing =
                local_file_is_drawing(&v, &c.copy) || local_file_is_drawing(&v, &c.original);
            out.push(ConflictView {
                title: paths::page_title(&c.original).to_owned(),
                when,
                source: match c.source {
                    ConflictSource::Syncthing => "syncthing".to_owned(),
                    ConflictSource::Brulion => "brulion".to_owned(),
                },
                text: is_sync_text_path(&c.copy),
                canvas: is_canvas_path(&c.original),
                drawing,
                original: c.original,
                copy: c.copy,
                time: c.time,
                device: c.device,
            });
        }
        out
    } else {
        Vec::new()
    };

    let mut inner = inner_rc.borrow_mut();
    if list == inner.conflicts {
        return;
    }
    inner.conflicts = list;
    inner.emit(SyncEvent::ConflictsChanged);
}

fn conflict_for(inner: &Inner, copy: &str) -> Option<ConflictView> {
    let c = paths::normalize(copy);
    inner.conflicts.iter().find(|item| item.copy == c).cloned()
}
