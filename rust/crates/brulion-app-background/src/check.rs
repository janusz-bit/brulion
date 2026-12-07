//! Headless background check of a notebook (`backgroundcheck.h`, `backgroundcheck.cpp`).
//!
//! One [`Check`] executes the exact sequence of `brulion::background::Check`:
//! 1. Validate the [`Target`] and open the notebook's [`Vault`] without creating missing folders;
//!    fail with `"empty"` if the folder holds no files (e.g. an unmounted SD card or revoked
//!    storage permission, so armed reminders are never wiped).
//! 2. Sync once: linked device folder (`Target::folder`, taking precedence over `nextcloud`) via
//!    [`FolderDavTransport`] + [`WebDavClient`] + [`SyncEngine`], or Nextcloud WebDAV
//!    (`Target::nextcloud`) via [`WebDavClient`] + [`SyncEngine`]. Sync failures or a busy
//!    inter-process lock (`OtherProcess`) never abort reminder computation.
//! 3. Sync CalDAV task calendars once when `calendars.json` has `syncTasks: true`, passwords,
//!    HTTP transport, and a [`CalendarSyncProvider`] are present.
//! 4. Load/update the [`VaultIndex`] (using `<stateDir>/index-cache.bin` when available), compute
//!    [`upcoming_for`] (identical to `ReminderScheduler`), serialise the Android reminder payload,
//!    save the index cache when appropriate, and deliver the JSON result.
//!
//! No Qt, no async runtime, and no direct I/O (R7): the event loop (`Post`), filesystem
//! (`VaultFs`), clock (`VaultClock`), timers (`BackgroundTimer`), HTTP transport, device-folder
//! opener, lock, and CalDAV seams are all lent in [`CheckEnv`].

use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brulion_dates::{add_days, ui_locale_or};
use brulion_index::VaultIndex;
use brulion_log::redact;
use brulion_notebook::{
    IndexCacheKeeper, IndexLoader, KeeperPolicy, LoaderOptions, LoaderStats, WorkerPool,
    dialect_config, follow_events,
};
use brulion_qtjson::{Object, Value};
use brulion_reminders::scheduler::{DEFAULT_HORIZON_DAYS, DEFAULT_MAX_SCHEDULED};
use brulion_reminders::{
    ScheduledNotification, local, merge_notifications, upcoming_notifications, without_note_text,
};
use brulion_sync::http::HttpTransport;
use brulion_sync::remote::{Post, Remote, StoreLocker};
use brulion_sync::{
    FolderDavTransport, SyncEngine, SyncErrorCode, SyncReport, SyncRunOptions, SyncTrigger,
    WebDavClient, device_folder_id, device_folder_url,
};
use brulion_vault::{LocalStore, Vault, VaultClock, VaultFs};
use jiff::civil::Time;
use jiff::{SignedDuration, ZonedDateTime};

use crate::caldav::{CaldavAlarmProvider, CaldavSyncProvider};
use crate::host::{
    BackgroundTimer, CalendarAlarmProvider, CalendarPasswords, CalendarSyncHandle,
    CalendarSyncProvider, CalendarSyncReport, FolderOpener, TimerHandle, calendars_have_task_sync,
    clock_sync_time, clock_zoned,
};
use crate::payload::android_reminder_payload;
use crate::target::{DEFAULT_SYNC_TIMEOUT_MS, Target};

/// Computes the upcoming reminders for `index` at `now` matching the app's `ReminderScheduler`
/// (`upcomingFor()` in `backgroundcheck.cpp`).
///
/// When `calendars_folder` is non-empty, `<calendars_folder>/calendars.json` exists (checked
/// through `fs` when provided), and `calendar_alarms` is supplied, calendar event alarms within
/// `[now - 60s, today + 14 days 23:59:59]` are merged in with the same limit
/// (`DEFAULT_MAX_SCHEDULED`).
///
/// Every returned notification gets `target.hide_text` applied (via [`without_note_text`]),
/// `target.ring_minutes`, and `target.vault`.
pub fn upcoming_for(
    index: &VaultIndex,
    now: &ZonedDateTime,
    target: &Target,
    calendars_folder: Option<&str>,
    calendar_alarms: Option<&dyn CalendarAlarmProvider>,
    fs: Option<&dyn VaultFs>,
) -> Vec<ScheduledNotification> {
    let locale = ui_locale_or(&target.language);
    let mut list = upcoming_notifications(
        index,
        now,
        DEFAULT_HORIZON_DAYS,
        DEFAULT_MAX_SCHEDULED,
        locale,
    )
    .notifications;

    if let (Some(folder), Some(provider)) = (calendars_folder, calendar_alarms)
        && !folder.is_empty()
    {
        let settings_file = brulion_qt::dir_file_path(folder, "calendars.json");
        let has_settings =
            fs.is_none_or(|f| f.metadata(&settings_file).is_some_and(|m| m.exists()));
        if has_settings {
            let tz = index.time_zone();
            let today = now.with_time_zone(tz.clone());
            let from = today
                .checked_add(SignedDuration::from_secs(-60))
                .unwrap_or_else(|_| today.clone());
            let end_date =
                add_days(today.date(), i64::from(DEFAULT_HORIZON_DAYS)).unwrap_or(today.date());
            let to = local(end_date.to_datetime(Time::constant(23, 59, 59, 0)), tz)
                .unwrap_or_else(|| today.clone());
            let extra = provider.event_notifications(folder, &from, &to, locale);
            let mut dropped = 0usize;
            merge_notifications(
                &mut list,
                &extra,
                Some(DEFAULT_MAX_SCHEDULED as usize),
                &mut dropped,
            );
        }
    }

    for n in &mut list {
        if target.hide_text {
            *n = without_note_text(n, locale);
        }
        n.ring_minutes = target.ring_minutes;
        n.vault = target.vault.clone();
    }
    list
}

/// Host dependencies lent to a [`Check`] run (R7).
pub struct CheckEnv {
    pub fs: Arc<dyn VaultFs>,
    pub clock: Arc<dyn VaultClock>,
    pub monotonic_ms: Rc<dyn Fn() -> i64>,
    pub post: Post,
    pub timer: Option<Rc<dyn BackgroundTimer>>,
    pub transport: Option<Rc<dyn HttpTransport>>,
    pub folder_opener: Option<FolderOpener>,
    pub store_locker: Option<StoreLocker>,
    pub calendar_passwords: Option<CalendarPasswords>,
    pub calendar_sync: Option<Rc<dyn CalendarSyncProvider>>,
    pub calendar_alarms: Option<Rc<dyn CalendarAlarmProvider>>,
    pub workers: WorkerPool,
}

impl std::fmt::Debug for CheckEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckEnv")
            .field("has_timer", &self.timer.is_some())
            .field("has_transport", &self.transport.is_some())
            .field("has_folder_opener", &self.folder_opener.is_some())
            .field("has_store_locker", &self.store_locker.is_some())
            .field("has_calendar_passwords", &self.calendar_passwords.is_some())
            .field("has_calendar_sync", &self.calendar_sync.is_some())
            .field("has_calendar_alarms", &self.calendar_alarms.is_some())
            .finish_non_exhaustive()
    }
}

impl CheckEnv {
    /// Minimal environment without network, timers, folder sync, or CalDAV.
    pub fn new(
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn VaultClock>,
        monotonic_ms: Rc<dyn Fn() -> i64>,
        post: Post,
    ) -> Self {
        Self {
            fs,
            clock,
            monotonic_ms,
            post,
            timer: None,
            transport: None,
            folder_opener: None,
            store_locker: None,
            calendar_passwords: None,
            calendar_sync: None,
            calendar_alarms: None,
            workers: WorkerPool::default(),
        }
    }

    /// Installs the concrete [`brulion_caldav`] providers ([`CaldavSyncProvider`] and
    /// [`CaldavAlarmProvider`]) over this environment's `fs`, `clock`, `post`, and current
    /// `store_locker`.
    ///
    /// Configure `store_locker` before calling this helper if CalDAV runs should share the host's
    /// inter-process lock on `<stateDir>/calendars/sync.lock`.
    pub fn with_caldav_providers(mut self) -> Self {
        let sync: Rc<dyn CalendarSyncProvider> = Rc::new(
            CaldavSyncProvider::new(
                Arc::clone(&self.fs),
                Arc::clone(&self.clock),
                Rc::clone(&self.post),
            )
            .with_locker(self.store_locker.clone()),
        );
        let alarms: Rc<dyn CalendarAlarmProvider> =
            Rc::new(CaldavAlarmProvider::new(Arc::clone(&self.fs)));
        self.calendar_sync = Some(sync);
        self.calendar_alarms = Some(alarms);
        self
    }
}

/// Callback invoked once when a [`Check`] finishes.
pub type CheckDoneCallback = Box<dyn FnOnce(&Object)>;

/// Internal state of one [`Check`].
///
/// Field declaration order controls drop order: timers and active sync runs drop before the
/// client/transport, which drop before the store, index, and vault.
struct CheckState {
    // Active handles dropped first.
    sync_timer: Option<Box<dyn TimerHandle>>,
    cal_handle: Option<Box<dyn CalendarSyncHandle>>,
    engine: Option<SyncEngine>,
    client: Option<Rc<WebDavClient>>,
    folder_transport: Option<Rc<FolderDavTransport>>,

    // Notebook state dropped after sync handles.
    keeper: Option<IndexCacheKeeper>,
    index: Option<Rc<RefCell<VaultIndex>>>,
    index_stats: LoaderStats,
    store: Option<Rc<RefCell<LocalStore>>>,
    vault: Option<Rc<RefCell<Vault>>>,

    // Configuration and dependencies.
    target: Target,
    password: String,
    env: CheckEnv,
    sync_timeout_ms: i32,
    cache_min_notes: usize,
    on_finished: Option<CheckDoneCallback>,

    // Run progress and result.
    started: bool,
    finished: bool,
    started_ms: i64,
    result: Object,
}

impl CheckState {
    fn index_cache_path(&self) -> String {
        if self.target.state_dir.is_empty() {
            return String::new();
        }
        format!(
            "{}/index-cache.bin",
            brulion_qt::clean_path(&self.target.state_dir)
        )
    }

    fn ensure_index(&mut self) {
        if self.index.is_some() {
            self.sync_vault_to_index();
            return;
        }
        let Some(vault_rc) = self.vault.clone() else {
            return;
        };
        let mut vault = vault_rc.borrow_mut();
        let mut index = VaultIndex::new(dialect_config(vault.config()));
        index.set_time_zone(self.env.clock.time_zone());
        let cache_path = self.index_cache_path();
        let options = LoaderOptions {
            first_folder: vault.config().journals_folder.clone(),
            cache_path: cache_path.clone(),
            ..LoaderOptions::default()
        };
        let mut loader = IndexLoader::new(self.env.workers.clone(), options);
        let files = vault.files();
        loader.start(&mut vault, &mut index, &files);
        loader.finish(&mut vault, &mut index);
        self.index_stats = loader.stats(&vault);
        let _ = vault.take_events();
        if !cache_path.is_empty() {
            let policy = KeeperPolicy {
                min_notes: self.cache_min_notes,
                ..KeeperPolicy::default()
            };
            self.keeper = Some(IndexCacheKeeper::new(
                self.env.workers.clone(),
                &cache_path,
                policy,
                None,
            ));
        }
        self.index = Some(Rc::new(RefCell::new(index)));
    }

    fn sync_vault_to_index(&mut self) {
        let (Some(vault_rc), Some(index_rc)) = (self.vault.clone(), self.index.clone()) else {
            return;
        };
        let mut vault = vault_rc.borrow_mut();
        let events = vault.take_events();
        if !events.is_empty() {
            let mut index = index_rc.borrow_mut();
            let _ = follow_events(&mut vault, &mut index, events);
        }
    }

    fn close_notebook(&mut self) {
        if let (Some(keeper), Some(vault_rc), Some(index_rc)) = (
            self.keeper.as_mut(),
            self.vault.as_ref(),
            self.index.as_ref(),
        ) {
            let notes = self
                .index_stats
                .total
                .saturating_sub(self.index_stats.attachments);
            let no_cache = self.index_stats.cache != "used";
            let many_parsed = self.index_stats.parsed >= std::cmp::max(50, notes / 50);
            if no_cache || many_parsed || keeper.is_dirty() {
                let mut vault = vault_rc.borrow_mut();
                let mut index = index_rc.borrow_mut();
                let _ = keeper.save_now(&mut vault, &mut index);
            }
        }
        if let Some(store_rc) = self.store.as_ref() {
            let _ = store_rc.borrow_mut().flush();
        }
        self.keeper = None;
        self.index = None;
        self.store = None;
        self.vault = None;
    }

    fn clear_sync_timer(&mut self) {
        if let Some(timer) = self.sync_timer.take() {
            timer.cancel();
        }
    }
}

impl Drop for CheckState {
    fn drop(&mut self) {
        self.clear_sync_timer();
        if let Some(handle) = self.cal_handle.take() {
            handle.cancel();
        }
    }
}

/// One headless background check of a notebook (`brulion::background::Check`).
///
/// Call [`Check::start`] once; the completion callback (registered via [`Check::on_finished`]) is
/// always invoked asynchronously through the host's [`Post`] queue — never synchronously inside
/// [`Check::start`].
pub struct Check {
    inner: Rc<RefCell<CheckState>>,
}

impl std::fmt::Debug for Check {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = self.inner.borrow();
        f.debug_struct("Check")
            .field("vault", &s.target.vault)
            .field("started", &s.started)
            .field("finished", &s.finished)
            .finish_non_exhaustive()
    }
}

impl Check {
    /// Creates a new background check for `target`.
    ///
    /// `password` is the Nextcloud app password (only used when `target.nextcloud` is set and
    /// `target.folder` is absent).
    pub fn new(target: Target, password: impl Into<String>, env: CheckEnv) -> Self {
        Self {
            inner: Rc::new(RefCell::new(CheckState {
                sync_timer: None,
                cal_handle: None,
                engine: None,
                client: None,
                folder_transport: None,
                keeper: None,
                index: None,
                index_stats: LoaderStats::default(),
                store: None,
                vault: None,
                target,
                password: password.into(),
                env,
                sync_timeout_ms: DEFAULT_SYNC_TIMEOUT_MS,
                cache_min_notes: 200,
                on_finished: None,
                started: false,
                finished: false,
                started_ms: 0,
                result: Object::new(),
            })),
        }
    }

    /// Sets the timeout for each sync phase (default 3 minutes).
    pub fn set_sync_timeout(&self, msec: i32) {
        self.inner.borrow_mut().sync_timeout_ms = msec.max(0);
    }

    /// Sets how a linked device folder address is opened into a [`brulion_sync::FolderStorage`].
    pub fn set_folder_opener(&self, opener: Option<FolderOpener>) {
        self.inner.borrow_mut().env.folder_opener = opener;
    }

    /// Sets the inter-process lock for `<stateDir>/store.json.sync-lock`.
    pub fn set_store_locker(&self, locker: Option<StoreLocker>) {
        self.inner.borrow_mut().env.store_locker = locker;
    }

    /// Sets the CalDAV account password lookup.
    pub fn set_calendar_passwords(&self, passwords: Option<CalendarPasswords>) {
        self.inner.borrow_mut().env.calendar_passwords = passwords;
    }

    /// Sets the CalDAV task sync provider.
    pub fn set_calendar_sync(&self, provider: Option<Rc<dyn CalendarSyncProvider>>) {
        self.inner.borrow_mut().env.calendar_sync = provider;
    }

    /// Sets the CalDAV event alarm provider.
    pub fn set_calendar_alarms(&self, provider: Option<Rc<dyn CalendarAlarmProvider>>) {
        self.inner.borrow_mut().env.calendar_alarms = provider;
    }

    /// Installs the concrete [`brulion_caldav`] providers ([`CaldavSyncProvider`] and
    /// [`CaldavAlarmProvider`]) using this check's `fs`, `clock`, `post`, and current
    /// `store_locker`.
    pub fn use_caldav_providers(&self) {
        let mut s = self.inner.borrow_mut();
        let sync: Rc<dyn CalendarSyncProvider> = Rc::new(
            CaldavSyncProvider::new(
                Arc::clone(&s.env.fs),
                Arc::clone(&s.env.clock),
                Rc::clone(&s.env.post),
            )
            .with_locker(s.env.store_locker.clone()),
        );
        let alarms: Rc<dyn CalendarAlarmProvider> =
            Rc::new(CaldavAlarmProvider::new(Arc::clone(&s.env.fs)));
        s.env.calendar_sync = Some(sync);
        s.env.calendar_alarms = Some(alarms);
    }

    /// Tests: smallest note count that writes an index cache on close (default 200).
    pub fn set_index_cache_min_notes(&self, min_notes: usize) {
        self.inner.borrow_mut().cache_min_notes = min_notes;
    }

    /// Registers the completion callback invoked once when the check finishes.
    pub fn on_finished(&self, callback: CheckDoneCallback) {
        self.inner.borrow_mut().on_finished = Some(callback);
    }

    /// True once the check has finished.
    pub fn is_finished(&self) -> bool {
        self.inner.borrow().finished
    }

    /// Result JSON object (populated as the check progresses and complete once [`Self::is_finished`]
    /// is true).
    pub fn result(&self) -> Object {
        self.inner.borrow().result.clone()
    }

    /// Cancels an active sync phase (Nextcloud, device folder, or CalDAV); reminders are still
    /// computed afterwards from whatever notes are already on disk.
    pub fn cancel_sync(&self) {
        cancel_sync_inner(&self.inner);
    }

    /// Starts the check. Idempotent: calling a second time is a no-op.
    pub fn start(&self) {
        let next_step: Option<(Post, bool)> = {
            let mut s = self.inner.borrow_mut();
            if s.started {
                return;
            }
            s.started = true;
            s.started_ms = (s.env.monotonic_ms)();
            let vault = s.target.vault.clone();
            s.result = Object::new();
            s.result.insert("vault", vault.as_str());
            s.result.insert("sync", "off");

            if !s.target.is_valid() {
                set_failure(&mut s.result, "invalid", "no notebook to check");
                Some((s.env.post.clone(), false))
            } else {
                let clean = brulion_qt::clean_path(&s.target.root);
                let meta = if s.target.root.trim().is_empty() {
                    None
                } else {
                    s.env.fs.metadata(&clean).filter(|m| m.exists())
                };
                match meta {
                    None => {
                        set_failure(
                            &mut s.result,
                            "missing",
                            &format!("No notebook folder at {clean}"),
                        );
                        Some((s.env.post.clone(), false))
                    }
                    Some(m) if !m.is_dir() => {
                        set_failure(
                            &mut s.result,
                            "not-a-folder",
                            &format!("{clean} is not a folder"),
                        );
                        Some((s.env.post.clone(), false))
                    }
                    Some(_) => {
                        let mut vault = Vault::new(
                            &clean,
                            &s.target.state_dir,
                            s.env.fs.clone(),
                            s.env.clock.clone(),
                        );
                        vault.set_follows_outside_links(s.target.follow_outside_links);
                        vault.set_history_reason("sync");
                        if let Some(history) = vault.history() {
                            let mut policy = history.policy();
                            policy.throttle_seconds = 0;
                            history.set_policy(policy);
                        }
                        if let Err(error) = vault.open() {
                            set_failure(&mut s.result, "failed", &error);
                            Some((s.env.post.clone(), false))
                        } else if vault.files().is_empty() {
                            // An unmounted card or revoked storage permission reads as empty:
                            // arming an empty folder would wipe every reminder.
                            set_failure(
                                &mut s.result,
                                "empty",
                                "the notebook folder holds no files",
                            );
                            Some((s.env.post.clone(), false))
                        } else {
                            let _ = vault.take_events();
                            let store_path = if s.target.state_dir.is_empty() {
                                String::new()
                            } else {
                                format!(
                                    "{}/store.json",
                                    brulion_qt::clean_path(&s.target.state_dir)
                                )
                            };
                            let store = LocalStore::new(s.env.fs.clone(), &store_path);
                            s.vault = Some(Rc::new(RefCell::new(vault)));
                            s.store = Some(Rc::new(RefCell::new(store)));
                            Some((s.env.post.clone(), true))
                        }
                    }
                }
            }
        };

        if let Some((post, opened)) = next_step {
            let weak = Rc::downgrade(&self.inner);
            post(Box::new(move || {
                let Some(state) = weak.upgrade() else {
                    return;
                };
                if opened {
                    sync_then_read(&state);
                } else {
                    finish(&state);
                }
            }));
        }
    }
}

fn set_failure(result: &mut Object, error: &str, message: &str) {
    result.insert("ok", false);
    result.insert("error", error);
    if !message.is_empty() {
        result.insert("message", redact(message));
    }
}

fn arm_sync_timer(state: &Rc<RefCell<CheckState>>) {
    let (timer, timeout_ms) = {
        let mut s = state.borrow_mut();
        s.clear_sync_timer();
        (s.env.timer.clone(), s.sync_timeout_ms)
    };
    let Some(timer) = timer else {
        return;
    };
    let weak = Rc::downgrade(state);
    let handle = timer.start_once(
        timeout_ms,
        Box::new(move || {
            if let Some(state) = weak.upgrade() {
                cancel_sync_inner(&state);
            }
        }),
    );
    let mut s = state.borrow_mut();
    if s.finished {
        handle.cancel();
    } else {
        s.sync_timer = Some(handle);
    }
}

fn cancel_sync_inner(state: &Rc<RefCell<CheckState>>) {
    let cal_handle = {
        let mut s = state.borrow_mut();
        if s.finished {
            return;
        }
        s.clear_sync_timer();
        log::warn!(target: "brulion.background", "Sync took too long: cancelled");
        if let Some(engine) = &s.engine {
            engine.cancel();
        }
        s.cal_handle.take()
    };
    if let Some(handle) = cal_handle {
        handle.cancel();
        // Keep the handle alive until `calendars_done` or `finish` drops it so an in-flight
        // `CalendarSync` (whose event-loop callbacks hold only a `Weak`) can still finish with
        // `cancelled = true` and invoke its completion callback.
        let mut s = state.borrow_mut();
        if !s.finished && s.cal_handle.is_none() {
            s.cal_handle = Some(handle);
        }
    }
}

fn sync_then_read(state: &Rc<RefCell<CheckState>>) {
    enum Action {
        Folder {
            address: String,
            device: String,
            opener: Option<FolderOpener>,
            vault: Rc<RefCell<Vault>>,
            store: Rc<RefCell<LocalStore>>,
            post: Post,
            clock: Arc<dyn VaultClock>,
            monotonic: Rc<dyn Fn() -> i64>,
            locker: Option<StoreLocker>,
        },
        Nextcloud {
            dav_url: String,
            user: String,
            device: String,
            password: String,
            transport: Rc<dyn HttpTransport>,
            vault: Rc<RefCell<Vault>>,
            store: Rc<RefCell<LocalStore>>,
            post: Post,
            clock: Arc<dyn VaultClock>,
            monotonic: Rc<dyn Fn() -> i64>,
            locker: Option<StoreLocker>,
        },
        Proceed,
    }

    let action = {
        let mut s = state.borrow_mut();
        if s.finished {
            return;
        }
        let (Some(vault), Some(store)) = (s.vault.clone(), s.store.clone()) else {
            return;
        };
        if let Some(folder) = s.target.folder.clone() {
            Action::Folder {
                address: folder.address,
                device: folder.device,
                opener: s.env.folder_opener.clone(),
                vault,
                store,
                post: s.env.post.clone(),
                clock: s.env.clock.clone(),
                monotonic: s.env.monotonic_ms.clone(),
                locker: s.env.store_locker.clone(),
            }
        } else if let Some(nc) = s.target.nextcloud.clone() {
            if let Some(transport) = s.env.transport.clone()
                && !s.password.is_empty()
            {
                Action::Nextcloud {
                    dav_url: nc.dav_url,
                    user: nc.user,
                    device: nc.device,
                    password: s.password.clone(),
                    transport,
                    vault,
                    store,
                    post: s.env.post.clone(),
                    clock: s.env.clock.clone(),
                    monotonic: s.env.monotonic_ms.clone(),
                    locker: s.env.store_locker.clone(),
                }
            } else {
                // No transport or no password on this device (any more).
                s.result.insert("sync", "skipped");
                Action::Proceed
            }
        } else {
            Action::Proceed
        }
    };

    match action {
        Action::Proceed => sync_calendars(state),
        Action::Folder {
            address,
            device,
            opener,
            vault,
            store,
            post,
            clock,
            monotonic,
            locker,
        } => {
            let storage = opener.and_then(|open| open(&address));
            let Some(storage) = storage else {
                state.borrow_mut().result.insert("sync", "skipped");
                sync_calendars(state);
                return;
            };
            let base = device_folder_url(&device_folder_id(&address));
            let folder_transport =
                Rc::new(FolderDavTransport::new(Some(storage), &base, post.clone()));
            let http: Rc<dyn HttpTransport> = folder_transport.clone();
            let client = Rc::new(WebDavClient::new(
                &base,
                "device",
                "",
                Some(http),
                post.clone(),
                monotonic.clone(),
            ));
            client.set_list_concurrency(1);
            let dev_name = if device.is_empty() {
                "Android"
            } else {
                device.as_str()
            };
            let remote: Rc<dyn Remote> = client.clone();
            let sync_clock: Rc<dyn Fn() -> brulion_sync::remote::SyncTime> =
                Rc::new(move || clock_sync_time(clock.as_ref()));
            let engine = SyncEngine::new(
                &vault,
                &remote,
                &store,
                dev_name,
                post.clone(),
                sync_clock,
                monotonic,
            );
            engine.set_concurrency(1);
            engine.set_store_locker(locker);
            client.on_exchange(engine.exchange_sink());

            start_engine_sync(state, Some(folder_transport), client, engine, post);
        }
        Action::Nextcloud {
            dav_url,
            user,
            device,
            password,
            transport,
            vault,
            store,
            post,
            clock,
            monotonic,
            locker,
        } => {
            let client = Rc::new(WebDavClient::new(
                &dav_url,
                &user,
                &password,
                Some(transport),
                post.clone(),
                monotonic.clone(),
            ));
            let dev_name = if device.is_empty() {
                "Android"
            } else {
                device.as_str()
            };
            let remote: Rc<dyn Remote> = client.clone();
            let sync_clock: Rc<dyn Fn() -> brulion_sync::remote::SyncTime> =
                Rc::new(move || clock_sync_time(clock.as_ref()));
            let engine = SyncEngine::new(
                &vault,
                &remote,
                &store,
                dev_name,
                post.clone(),
                sync_clock,
                monotonic,
            );
            engine.set_store_locker(locker);
            client.on_exchange(engine.exchange_sink());

            start_engine_sync(state, None, client, engine, post);
        }
    }
}

fn start_engine_sync(
    state: &Rc<RefCell<CheckState>>,
    folder_transport: Option<Rc<FolderDavTransport>>,
    client: Rc<WebDavClient>,
    engine: SyncEngine,
    post: Post,
) {
    {
        let mut s = state.borrow_mut();
        if s.finished {
            return;
        }
        s.folder_transport = folder_transport;
        s.client = Some(client);
        s.engine = Some(engine);
    }
    arm_sync_timer(state);

    let weak: Weak<RefCell<CheckState>> = Rc::downgrade(state);
    let post_done = post;
    let options = SyncRunOptions {
        trigger: SyncTrigger::Timer,
        ..SyncRunOptions::default()
    };
    let done = Box::new(move |report: &SyncReport| {
        let report = report.clone();
        // Leave the engine's call stack before tearing it down.
        post_done(Box::new(move || {
            if let Some(state) = weak.upgrade() {
                sync_done(&state, report);
            }
        }));
    });

    // Borrow engine only long enough to call `sync()`. `SyncEngine::sync` starts the run and
    // posts all callbacks via `post`, never synchronously re-entering `CheckState`.
    let started = {
        let s = state.borrow();
        if let Some(engine) = &s.engine {
            engine.sync(options, Some(done))
        } else {
            false
        }
    };
    if !started {
        sync_calendars(state);
    }
}

fn sync_done(state: &Rc<RefCell<CheckState>>, report: SyncReport) {
    {
        let mut s = state.borrow_mut();
        if s.finished {
            return;
        }
        s.clear_sync_timer();
        let outcome = if report.sync_error.is(SyncErrorCode::OtherProcess) {
            "busy"
        } else if report.failed() || report.cancelled {
            "failed"
        } else {
            "ok"
        };
        s.result.insert("sync", outcome);
        if report.failed() {
            s.result.insert("syncError", report.failure_code());
        }
        s.result.insert("uploaded", report.uploaded);
        s.result
            .insert("downloaded", report.downloaded + report.merged);
        s.engine = None;
        s.client = None;
        s.folder_transport = None;
    }
    // A failed sync changes nothing about the notes already here: their reminders still count.
    sync_calendars(state);
}

fn sync_calendars(state: &Rc<RefCell<CheckState>>) {
    let run_args = {
        let mut s = state.borrow_mut();
        if s.finished {
            return;
        }
        s.result.insert("calendars", "off");
        let folder =
            brulion_qt::dir_file_path(&brulion_qt::clean_path(&s.target.state_dir), "calendars");
        let can_sync = s.env.calendar_passwords.is_some()
            && s.env.transport.is_some()
            && s.env.calendar_sync.is_some()
            && calendars_have_task_sync(s.env.fs.as_ref(), &folder);
        if !can_sync {
            None
        } else {
            s.ensure_index();
            let (Some(vault), Some(index), Some(transport), Some(passwords), Some(provider)) = (
                s.vault.clone(),
                s.index.clone(),
                s.env.transport.clone(),
                s.env.calendar_passwords.clone(),
                s.env.calendar_sync.clone(),
            ) else {
                return;
            };
            let now = clock_zoned(s.env.clock.as_ref());
            let post = s.env.post.clone();
            Some((
                folder, vault, index, transport, passwords, provider, now, post,
            ))
        }
    };

    let Some((folder, vault, index, transport, passwords, provider, now, post)) = run_args else {
        read_reminders(state);
        return;
    };

    arm_sync_timer(state);

    let weak = Rc::downgrade(state);
    let post_done = post;
    let handle = provider.sync_tasks(
        &folder,
        &vault,
        &index,
        transport,
        passwords,
        &now,
        Box::new(move |report| {
            post_done(Box::new(move || {
                if let Some(state) = weak.upgrade() {
                    calendars_done(&state, report);
                }
            }));
        }),
    );

    let mut s = state.borrow_mut();
    if s.finished {
        handle.cancel();
    } else {
        s.cal_handle = Some(handle);
    }
}

fn calendars_done(state: &Rc<RefCell<CheckState>>, report: CalendarSyncReport) {
    {
        let mut s = state.borrow_mut();
        if s.finished {
            return;
        }
        s.clear_sync_timer();
        s.cal_handle = None;
        let status = if report.cancelled {
            "busy"
        } else if report.failed {
            "failed"
        } else {
            "ok"
        };
        s.result.insert("calendars", status);
        s.result.insert("calendarsDownloaded", report.downloaded);
        s.result.insert("calendarsUploaded", report.uploaded);
        s.sync_vault_to_index();
    }
    read_reminders(state);
}

fn read_reminders(state: &Rc<RefCell<CheckState>>) {
    {
        let mut s = state.borrow_mut();
        if s.finished {
            return;
        }
        s.ensure_index();
        s.sync_vault_to_index();
        let Some(index_rc) = s.index.clone() else {
            return;
        };
        let now = clock_zoned(s.env.clock.as_ref());
        let calendars_folder =
            brulion_qt::dir_file_path(&brulion_qt::clean_path(&s.target.state_dir), "calendars");
        let index = index_rc.borrow();
        let upcoming = upcoming_for(
            &index,
            &now,
            &s.target,
            Some(&calendars_folder),
            s.env.calendar_alarms.as_deref(),
            Some(s.env.fs.as_ref()),
        );
        let notes = i64::try_from(index.paths().len()).unwrap_or(i64::MAX);
        s.result.insert("ok", true);
        s.result.insert("notes", notes);
        s.result.insert(
            "reminders",
            Value::Array(android_reminder_payload(&upcoming)),
        );
    }
    finish(state);
}

fn finish(state: &Rc<RefCell<CheckState>>) {
    let done_info = {
        let mut s = state.borrow_mut();
        if s.finished {
            return;
        }
        s.finished = true;
        s.clear_sync_timer();
        if let Some(handle) = s.cal_handle.take() {
            handle.cancel();
        }
        s.engine = None;
        s.client = None;
        s.folder_transport = None;

        let elapsed = ((s.env.monotonic_ms)() - s.started_ms).max(0);
        s.result.insert("elapsedMs", elapsed);

        if s.result.value("ok").to_bool() {
            let notes = s.result.value("notes").to_int();
            let reminders = s.result.value("reminders").as_array().map_or(0, Vec::len);
            let sync = s.result.value("sync").to_qstring();
            log::info!(
                target: "brulion.background",
                "Checked {notes} note(s): {reminders} reminder(s), sync {sync} ({elapsed} ms)"
            );
        } else {
            let error = s.result.value("error").to_qstring();
            let message = s.result.value("message").to_qstring();
            log::warn!(
                target: "brulion.background",
                "Check failed ({error}): {message}"
            );
        }

        // Close the notebook before notifying: writes the index cache when many notes were parsed.
        s.close_notebook();

        (s.on_finished.take(), s.result.clone())
    };

    if let (Some(callback), result) = done_info {
        callback(&result);
    }
}
