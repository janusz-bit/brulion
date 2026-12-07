//! [`WorkspaceCalendars`] — UI-free controller for external calendars of the open notebook
//! (`src/app/shell/workspacecalendars.{h,cpp}`): ICS subscriptions, CalDAV accounts, discovery,
//! sync orchestration over [`CalendarSync`] and [`SyncScheduler`], event CRUD, invitations,
//! free/busy queries, task-page change tracking, VALARM event alarms, and CLI inbox watching.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use brulion_app_planning::eventsource::{EventSource, ExternalEvent};
use brulion_caldav::calendarsync::CalendarSync;
use brulion_caldav::client::Discovery;
use brulion_caldav::eventalarms::{AlarmQuery, EventAlarmLimits, event_notifications};
use brulion_caldav::eventchange::{
    EventIntent, EventProblem, IntentKind, event_fields, events_of, inbox_folder,
    instance_from_text, instance_text, new_event_uid, planned_change, writable_problem,
};
use brulion_caldav::events::{
    CalendarData, ParseLimits, normalized_color, occurrences, parse_calendar_data,
};
use brulion_caldav::feed::feed_url;
use brulion_caldav::rrule::ExpandLimits;
use brulion_caldav::store::{
    Account, CalendarEntry, CalendarSettings, CalendarStore, ConflictPolicy, Subscription,
};
use brulion_caldav::taskmap::TodoContext;
use brulion_dates::{add_days, clock_time, days_to, iso_date, ui_locale_or};
use brulion_index::VaultIndex;
use brulion_io::ical::DateTimeValue;
use brulion_qt::{ends_with_ignoring_case, simplified};
use brulion_qurl::Url;
use brulion_reminders::ScheduledNotification;
use brulion_reminders::scheduler::{DEFAULT_HORIZON_DAYS, ExtraSource};
use brulion_sync::errors::web_dav_error_code_name;
use brulion_sync::http::HttpTransport;
use brulion_sync::scheduler::{SyncRunner, SyncScheduler};
use brulion_sync::synctypes::SyncTrigger;
use brulion_tr::tr;
use brulion_vault::Vault;
use brulion_vault::types::{ChangeSource, ChangeType, VaultChange};
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

use crate::format::{
    answer_of, apply_subscription_values, busy_range, busy_text, calendar_row, default_choice,
    default_task_page, dialog_patch, discovered_rows, error_text, host_from_user_input,
    invitation_details, journal_line_from_details, log_row, palette, saving_problem_text,
    status_text_for, subscription_row, when_text,
};
use crate::host::{CalendarsHost, Clock, WatchHandle, password_file_path};
use crate::types::{
    AccountRow, AccountUpdate, CalendarRow, CalendarUpdate, CalendarsEvent, CalendarsState,
    DiagnosticMessage, DiscoveredCalendarRow, EventDetails, EventSaveInput, EventScope, KEY_SEP,
    LogRow, PALETTE, SubscriptionUpdate, WritableCalendarRow,
};

/// Coalesce delay for `EventsChanged` (`m_eventsTimer`: 0 ms single-shot).
pub const EVENTS_COALESCE_MS: i64 = 0;
/// Debounce delay for CLI inbox watcher (`m_inboxTimer`: 100 ms single-shot).
pub const INBOX_DEBOUNCE_MS: i64 = 100;
/// Delay before automatic sync starts after open/configure (`m_startTimer`: 1500 ms single-shot).
pub const START_DELAY_MS: i64 = 1_500;
/// Retry base back-off configured on [`SyncScheduler`] (60 s).
pub const RETRY_BASE_MS: i64 = 60_000;
/// Minimum gap before a foreground activation triggers a sync (5 min).
pub const ACTIVE_SYNC_GAP_MS: i64 = 5 * 60_000;
/// Maximum day span answered by [`WorkspaceCalendars::events_between`].
pub const MAX_EVENTS_SPAN_DAYS: i64 = 800;

fn instance_opt_text(v: &Option<DateTimeValue>) -> String {
    v.as_ref().map_or_else(String::new, instance_text)
}

fn account_of_calendar<'a>(settings: &'a CalendarSettings, id: &str) -> Option<&'a Account> {
    let cal = settings.calendar(id)?;
    settings.account(&cal.account)
}

fn addresses_of(settings: &CalendarSettings, id: &str) -> Vec<String> {
    account_of_calendar(settings, id).map_or_else(Vec::new, |a| a.addresses.clone())
}

fn account_of_server_user<'a>(
    settings: &'a CalendarSettings,
    server: &str,
    user: &str,
) -> Option<&'a Account> {
    settings
        .accounts
        .iter()
        .rev()
        .find(|a| a.server == server && a.user == user)
}

fn put_account(settings: &mut CalendarSettings, account: Account) {
    if let Some(existing) = settings.accounts.iter_mut().find(|a| a.id == account.id) {
        *existing = account;
    } else {
        settings.accounts.push(account);
    }
}

struct Owner {
    name: String,
    color: String,
    read_only: bool,
}

fn owner_of(settings: &CalendarSettings, id: &str) -> Owner {
    if let Some(sub) = settings.subscription(id) {
        return Owner {
            name: sub.name.clone(),
            color: sub.color.clone(),
            read_only: true,
        };
    }
    if let Some(cal) = settings.calendar(id) {
        return Owner {
            name: cal.name.clone(),
            color: cal.color.clone(),
            read_only: cal.read_only,
        };
    }
    Owner {
        name: String::new(),
        color: String::new(),
        read_only: true,
    }
}

#[derive(Debug, Default)]
struct EventCaches {
    data: HashMap<String, Rc<CalendarData>>,
    cache_from: Option<Date>,
    cache_to: Option<Date>,
    cache: Vec<ExternalEvent>,
    alarm_cache_day: Option<Date>,
    alarm_cache: Vec<ScheduledNotification>,
}

#[derive(Debug, Clone, Default)]
struct LastDiscovery {
    server: String,
    user: String,
    principal: String,
    home: String,
    addresses: Vec<String>,
    outbox: String,
}

struct State {
    generation: u64,
    index: Option<Weak<RefCell<VaultIndex>>>,
    store: Option<Rc<RefCell<CalendarStore>>>,
    sync: Option<CalendarSync>,
    scheduler: Option<SyncScheduler>,
    caldav_transport: Option<Rc<dyn HttpTransport>>,
    feed_transport: Option<Rc<dyn HttpTransport>>,
    secrets: String,
    language: String,
    task_folder: String,
    clock: Option<Clock>,
    online_check: Option<Rc<dyn Fn() -> bool>>,
    zone: Option<TimeZone>,
    browser: bool,
    automatic: bool,
    app_active: bool,
    discovering: usize,
    revision: i32,
    events_timer: i32,
    start_timer: i32,
    inbox_timer: i32,
    _inbox_watcher: Option<Box<dyn WatchHandle>>,
    inbox_watched_folder: Option<String>,
    tracked_blocks: HashSet<String>,
    task_pages: HashSet<String>,
    last_discovery: Option<LastDiscovery>,
    last_found: Vec<DiscoveredCalendarRow>,
    last_run: Option<Timestamp>,
    last_error: String,
    needs_confirmation: bool,
    pending: Vec<String>,
}

struct Inner {
    host: Rc<dyn CalendarsHost>,
    state: RefCell<State>,
    caches: RefCell<EventCaches>,
    events: RefCell<Vec<CalendarsEvent>>,
    diagnostics: RefCell<Vec<DiagnosticMessage>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        let timers = self.host.timers();
        let (ev, st_t, in_t, scheduler, sync) = {
            let mut st = self.state.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            st._inbox_watcher = None;
            st.inbox_watched_folder = None;
            st.store = None;
            (
                std::mem::take(&mut st.events_timer),
                std::mem::take(&mut st.start_timer),
                std::mem::take(&mut st.inbox_timer),
                st.scheduler.take(),
                st.sync.take(),
            )
        };
        if ev != 0 {
            timers.cancel(ev);
        }
        if st_t != 0 {
            timers.cancel(st_t);
        }
        if in_t != 0 {
            timers.cancel(in_t);
        }
        if let Some(scheduler) = scheduler {
            scheduler.stop();
        }
        if let Some(sync) = sync {
            sync.cancel();
        }
    }
}

/// Controller for ICS subscriptions and CalDAV accounts of the open notebook
/// (`brulion::shell::WorkspaceCalendars`). Cheap to clone (shares state via `Rc`).
#[derive(Clone)]
pub struct WorkspaceCalendars {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for WorkspaceCalendars {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let st = self.inner.state.borrow();
        f.debug_struct("WorkspaceCalendars")
            .field("available", &st.store.is_some())
            .field("language", &st.language)
            .field("browser", &st.browser)
            .field("automatic", &st.automatic)
            .field("discovering", &st.discovering)
            .field("revision", &st.revision)
            .finish_non_exhaustive()
    }
}

impl WorkspaceCalendars {
    /// Colours offered to new calendars (`WorkspaceCalendars::palette`).
    pub fn palette() -> Vec<String> {
        palette()
    }

    /// The colours offered (`WorkspaceCalendars::colors`).
    pub fn colors(&self) -> Vec<String> {
        palette()
    }

    /// Creates a new detached `WorkspaceCalendars` backed by `host`.
    pub fn new(host: Rc<dyn CalendarsHost>) -> Self {
        let zone = host.default_zone();
        Self {
            inner: Rc::new(Inner {
                host,
                state: RefCell::new(State {
                    generation: 0,
                    index: None,
                    store: None,
                    sync: None,
                    scheduler: None,
                    caldav_transport: None,
                    feed_transport: None,
                    secrets: String::new(),
                    language: "en".to_owned(),
                    task_folder: String::new(),
                    clock: None,
                    online_check: None,
                    zone,
                    browser: false,
                    automatic: true,
                    app_active: true,
                    discovering: 0,
                    revision: 0,
                    events_timer: 0,
                    start_timer: 0,
                    inbox_timer: 0,
                    _inbox_watcher: None,
                    inbox_watched_folder: None,
                    tracked_blocks: HashSet::new(),
                    task_pages: HashSet::new(),
                    last_discovery: None,
                    last_found: Vec::new(),
                    last_run: None,
                    last_error: String::new(),
                    needs_confirmation: false,
                    pending: Vec::new(),
                }),
                caches: RefCell::new(EventCaches::default()),
                events: RefCell::new(Vec::new()),
                diagnostics: RefCell::new(Vec::new()),
            }),
        }
    }

    /// Drains all events emitted since the last call, in order.
    pub fn take_events(&self) -> Vec<CalendarsEvent> {
        std::mem::take(&mut self.inner.events.borrow_mut())
    }

    /// Drains diagnostic log messages emitted by [`CalendarSync`].
    pub fn take_diagnostics(&self) -> Vec<DiagnosticMessage> {
        std::mem::take(&mut self.inner.diagnostics.borrow_mut())
    }

    /// Returns this controller as an [`EventSource`] handle suitable for
    /// `brulion_app_planning::CalendarModel::set_events`.
    pub fn as_event_source(&self) -> Rc<dyn EventSource> {
        Rc::new(self.clone()) as Rc<dyn EventSource>
    }

    /// Returns an [`ExtraSource`] callback for `brulion_reminders::ReminderScheduler` holding a
    /// weak reference so the reminder scheduler never keeps `WorkspaceCalendars` alive.
    pub fn as_alarm_source(&self) -> ExtraSource {
        let weak = Rc::downgrade(&self.inner);
        Box::new(move |from, to| {
            weak.upgrade().map_or_else(Vec::new, |inner| {
                WorkspaceCalendars { inner }.event_alarms_between(from, to)
            })
        })
    }

    // ---- wiring ---------------------------------------------------------------------------------

    /// Sets the HTTP transports for CalDAV and ICS feeds (tests: fakes; `None` falls back to the
    /// host's defaults).
    pub fn set_transports(
        &self,
        caldav: Option<Rc<dyn HttpTransport>>,
        feeds: Option<Rc<dyn HttpTransport>>,
    ) {
        let sync = {
            let mut st = self.inner.state.borrow_mut();
            st.caldav_transport = caldav.clone();
            st.feed_transport = feeds.clone();
            st.sync.clone()
        };
        if let Some(sync) = sync {
            let caldav_eff = caldav.or_else(|| self.inner.host.default_caldav_transport());
            let feeds_eff = feeds.or_else(|| self.inner.host.default_feed_transport());
            sync.set_transports(caldav_eff, feeds_eff);
        }
    }

    /// Sets the secrets directory holding `caldav-<account id>` password files.
    pub fn set_secrets_folder(&self, folder: impl Into<String>) {
        self.inner.state.borrow_mut().secrets = folder.into();
    }

    /// Installs a custom wall-clock instant provider (also used by [`CalendarSync`]).
    pub fn set_clock(&self, clock: impl Fn() -> Timestamp + 'static) {
        self.inner.state.borrow_mut().clock = Some(Rc::new(clock));
    }

    /// Clears a custom clock so the host's [`CalendarsHost::now`] is used again.
    pub fn clear_clock(&self) {
        self.inner.state.borrow_mut().clock = None;
    }

    /// Sets the device time zone (`None` mirrors an invalid `QTimeZone` / floating times).
    pub fn set_zone(&self, zone: Option<TimeZone>) {
        let sync = {
            let mut st = self.inner.state.borrow_mut();
            st.zone = zone.clone();
            st.sync.clone()
        };
        if let Some(sync) = sync {
            sync.set_zone(zone);
        }
        self.inner.caches.borrow_mut().data.clear();
        self.schedule_events_changed();
    }

    /// Sets the interface language code (`"en"`, `"pl"`, `"de"`).
    pub fn set_language(&self, language: impl Into<String>) {
        let language = language.into();
        {
            let mut st = self.inner.state.borrow_mut();
            if st.language == language {
                return;
            }
            st.language = language;
        }
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.emit(CalendarsEvent::StatusChanged);
        self.emit(CalendarsEvent::LogChanged);
        self.schedule_events_changed();
    }

    /// Marks whether the app runs in a browser (affects CORS handling and disables inbox watching).
    pub fn set_browser(&self, browser: bool) {
        let sync = {
            let mut st = self.inner.state.borrow_mut();
            st.browser = browser;
            st.sync.clone()
        };
        if let Some(sync) = sync {
            sync.set_browser(browser);
        }
        self.watch_inbox();
    }

    /// Enables or disables automatic scheduled syncs (default on; tests disable it).
    pub fn set_automatic(&self, on: bool) {
        let (start_timer, scheduler) = {
            let mut st = self.inner.state.borrow_mut();
            st.automatic = on;
            if !on {
                (std::mem::take(&mut st.start_timer), st.scheduler.clone())
            } else {
                (0, None)
            }
        };
        if start_timer != 0 {
            self.inner.host.timers().cancel(start_timer);
        }
        if let Some(scheduler) = scheduler {
            scheduler.stop();
        }
    }

    /// Installs a custom online reachability predicate.
    pub fn set_online_check(&self, is_online: impl Fn() -> bool + 'static) {
        self.inner.state.borrow_mut().online_check = Some(Rc::new(is_online));
    }

    /// Reverts online checks to [`CalendarsHost::is_online`].
    pub fn clear_online_check(&self) {
        self.inner.state.borrow_mut().online_check = None;
    }

    /// Sets the default folder for newly discovered calendars' task pages.
    pub fn set_task_folder(&self, folder: impl Into<String>) {
        self.inner.state.borrow_mut().task_folder = folder.into();
    }

    /// Attaches an open notebook's vault and optional index, rebuilding the store, sync runner,
    /// scheduler, and inbox watcher.
    pub fn attach(&self, vault: &Rc<RefCell<Vault>>, index: Option<&Rc<RefCell<VaultIndex>>>) {
        self.teardown();
        self.inner.state.borrow_mut().index = index.map(Rc::downgrade);
        self.rebuild(vault, index);
    }

    /// Detaches from the current notebook and clears all active calendar state.
    pub fn detach(&self) {
        self.teardown();
        self.inner.state.borrow_mut().index = None;
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.emit(CalendarsEvent::StatusChanged);
        self.emit(CalendarsEvent::LogChanged);
        self.schedule_events_changed();
    }

    /// Notifies whether the app is in the foreground (`true`) or background (`false`).
    pub fn set_app_active(&self, active: bool) {
        let scheduler = {
            let mut st = self.inner.state.borrow_mut();
            st.app_active = active;
            st.scheduler.clone()
        };
        if let Some(scheduler) = scheduler
            && scheduler.is_active()
        {
            scheduler.set_app_active(active);
        }
    }

    /// Whether the app is currently marked as active (foreground).
    pub fn app_active(&self) -> bool {
        self.inner.state.borrow().app_active
    }

    /// Handles vault changes: an edit of a task page or a note holding a tracked synced task
    /// schedules a debounced sync.
    pub fn notify_changes(&self, changes: &[VaultChange]) {
        let (scheduler, index_weak, task_pages, tracked_blocks) = {
            let st = self.inner.state.borrow();
            let Some(scheduler) = st.scheduler.clone() else {
                return;
            };
            if st.task_pages.is_empty() && st.tracked_blocks.is_empty() {
                return;
            }
            (
                scheduler,
                st.index.clone(),
                st.task_pages.clone(),
                st.tracked_blocks.clone(),
            )
        };
        if !scheduler.is_active() {
            return;
        }
        let index_rc = index_weak.and_then(|w| w.upgrade());
        for c in changes {
            if c.source == ChangeSource::Sync {
                continue;
            }
            let mut relevant = task_pages.contains(&c.path) || task_pages.contains(&c.old_path);
            if !relevant && let Some(index) = &index_rc {
                let idx = index.borrow();
                if let Some(note) = idx.note(&c.path) {
                    relevant = note.block_ids.keys().any(|id| tracked_blocks.contains(id));
                } else if c.kind == ChangeType::Deleted {
                    relevant = !tracked_blocks.is_empty();
                }
            }
            if relevant {
                scheduler.notify_local_change();
                return;
            }
        }
    }

    /// Notifies that the CLI inbox directory changed (starts/restarts the 100 ms debounce timer).
    pub fn on_inbox_directory_changed(&self) {
        let (attach_gen, old_timer) = {
            let mut st = self.inner.state.borrow_mut();
            if st.store.is_none() {
                return;
            }
            (st.generation, std::mem::take(&mut st.inbox_timer))
        };
        let timers = self.inner.host.timers();
        if old_timer != 0 {
            timers.cancel(old_timer);
        }
        let weak = Rc::downgrade(&self.inner);
        let handle = timers.start(
            INBOX_DEBOUNCE_MS,
            Box::new(move || {
                if let Some(inner) = weak.upgrade() {
                    let me = WorkspaceCalendars { inner };
                    let active = {
                        let mut st = me.inner.state.borrow_mut();
                        if st.generation != attach_gen {
                            false
                        } else {
                            st.inbox_timer = 0;
                            true
                        }
                    };
                    if active {
                        me.take_inbox();
                    }
                }
            }),
        );
        let mut st = self.inner.state.borrow_mut();
        if st.generation == attach_gen {
            st.inbox_timer = handle;
        } else {
            drop(st);
            timers.cancel(handle);
        }
    }

    /// Takes pending CLI event-change intents from `<state>/calendars/inbox`, triggering a sync
    /// if at least one intent was queued.
    pub fn take_inbox(&self) {
        let (sync, scheduler) = {
            let st = self.inner.state.borrow();
            (st.sync.clone(), st.scheduler.clone())
        };
        if let Some(sync) = sync
            && sync.take_inbox() > 0
            && let Some(scheduler) = scheduler
        {
            scheduler.sync_now(None, SyncTrigger::Manual);
        }
    }

    pub fn calendar_sync(&self) -> Option<CalendarSync> {
        self.inner.state.borrow().sync.clone()
    }

    pub fn store(&self) -> Option<Rc<RefCell<CalendarStore>>> {
        self.inner.state.borrow().store.clone()
    }

    pub fn scheduler(&self) -> Option<SyncScheduler> {
        self.inner.state.borrow().scheduler.clone()
    }

    // ---- EventSource & event alarms -------------------------------------------------------------

    /// Occurrences across `[from, to]` (inclusive), one entry per covered day, sorted all-day and
    /// continued first, then by start time (`WorkspaceCalendars::eventsBetween`).
    pub fn events_between(&self, from: Date, to: Date) -> Vec<ExternalEvent> {
        if from > to || days_to(from, to) > MAX_EVENTS_SPAN_DAYS {
            return Vec::new();
        }
        let Some(store) = self.store() else {
            return Vec::new();
        };
        {
            let c = self.inner.caches.borrow();
            if let (Some(cf), Some(ct)) = (c.cache_from, c.cache_to)
                && from >= cf
                && to <= ct
            {
                return c
                    .cache
                    .iter()
                    .filter(|e| e.date >= from && e.date <= to)
                    .cloned()
                    .collect();
            }
        }
        let settings = store.borrow().settings();
        struct Source {
            id: String,
            name: String,
            color: String,
            read_only: bool,
        }
        let mut sources = Vec::new();
        for sub in &settings.subscriptions {
            if sub.visible {
                sources.push(Source {
                    id: sub.id.clone(),
                    name: sub.name.clone(),
                    color: sub.color.clone(),
                    read_only: true,
                });
            }
        }
        for c in &settings.calendars {
            if c.visible && c.show_events {
                sources.push(Source {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    color: c.color.clone(),
                    read_only: c.read_only,
                });
            }
        }
        let zone = self.effective_zone();
        let mut out = Vec::new();
        for src in &sources {
            let Some(data) = self.data_of(&src.id) else {
                continue;
            };
            if data.events.is_empty() {
                continue;
            }
            let (list, _) = occurrences(&data, from, to, &zone, &ExpandLimits::default());
            for o in list {
                let e = &data.events[o.event];
                let first_day = o.start.date;
                let last_day = o.last_day();
                let color = if !e.color.is_empty() {
                    e.color.clone()
                } else if !src.color.is_empty() {
                    src.color.clone()
                } else {
                    PALETTE[0].to_owned()
                };
                let title = if e.summary.is_empty() {
                    tr!("brulion::shell::WorkspaceCalendars", "(no title)")
                } else {
                    e.summary.clone()
                };
                let base = ExternalEvent {
                    key: format!(
                        "{}{KEY_SEP}{}{KEY_SEP}{}",
                        src.id,
                        e.uid,
                        instance_opt_text(&o.instance)
                    ),
                    calendar_id: src.id.clone(),
                    calendar_name: src.name.clone(),
                    color,
                    title,
                    location: e.location.clone(),
                    date: first_day,
                    first_day,
                    last_day,
                    start: (!o.all_day).then_some(o.start.time),
                    end: (!o.all_day && o.end.time != Time::midnight()).then_some(o.end.time),
                    all_day: o.all_day,
                    recurring: o.recurring,
                    read_only: src.read_only,
                };
                let first = from.max(first_day);
                let last = to.min(last_day);
                let mut d = first;
                while d <= last {
                    let mut entry = base.clone();
                    entry.date = d;
                    out.push(entry);
                    if d == last {
                        break;
                    }
                    let Some(next) = add_days(d, 1) else {
                        break;
                    };
                    d = next;
                }
            }
        }
        out.sort_by(|a, b| {
            a.date.cmp(&b.date).then_with(|| {
                let at = !a.all_day && a.date == a.first_day;
                let bt = !b.all_day && b.date == b.first_day;
                if at != bt {
                    at.cmp(&bt)
                } else if at {
                    a.start.cmp(&b.start)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
        });
        {
            let mut c = self.inner.caches.borrow_mut();
            c.cache_from = Some(from);
            c.cache_to = Some(to);
            c.cache = out.clone();
        }
        out
    }

    /// VALARM notifications ringing within `[from, to]` (inclusive, local wall-clock time) for all
    /// CalDAV calendars showing events with alarms enabled and subscriptions with alarms enabled
    /// (`WorkspaceCalendars::eventAlarmsBetween`).
    pub fn event_alarms_between(
        &self,
        from: &ZonedDateTime,
        to: &ZonedDateTime,
    ) -> Vec<ScheduledNotification> {
        if !self.available() || from > to {
            return Vec::new();
        }
        let zone = self.effective_zone();
        let today = self.now_zoned().date();
        let window_from = add_days(today, -9).and_then(|d| {
            d.to_datetime(Time::midnight())
                .to_zoned_datetime(zone.clone())
                .ok()
        });
        let window_to = add_days(today, i64::from(DEFAULT_HORIZON_DAYS) + 2).and_then(|d| {
            let end_time = Time::new(23, 59, 0, 0).ok()?;
            d.to_datetime(end_time).to_zoned_datetime(zone).ok()
        });
        let (Some(wf), Some(wt)) = (window_from, window_to) else {
            return self.alarms_within(from, to);
        };
        if *from < wf || *to > wt {
            return self.alarms_within(from, to);
        }
        let need_recompute = self.inner.caches.borrow().alarm_cache_day != Some(today);
        if need_recompute {
            let computed = self.alarms_within(&wf, &wt);
            let mut c = self.inner.caches.borrow_mut();
            c.alarm_cache = computed;
            c.alarm_cache_day = Some(today);
        }
        self.inner
            .caches
            .borrow()
            .alarm_cache
            .iter()
            .filter(|n| n.at >= *from && n.at <= *to)
            .cloned()
            .collect()
    }

    // ---- state ----------------------------------------------------------------------------------

    pub fn available(&self) -> bool {
        self.inner.state.borrow().store.is_some()
    }

    pub fn has_calendars(&self) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        let s = store.borrow().settings();
        !s.subscriptions.is_empty() || !s.calendars.is_empty()
    }

    /// Calendars shown in the calendar view: all subscriptions plus CalDAV calendars with
    /// `show_events == true`.
    pub fn calendars(&self) -> Vec<CalendarRow> {
        let Some(store) = self.store() else {
            return Vec::new();
        };
        let settings = store.borrow().settings();
        let zone = self.effective_zone();
        let locale = ui_locale_or(&self.language());
        let today = self.now_zoned().date();
        let mut out = Vec::new();
        for sub in &settings.subscriptions {
            let meta = store.borrow().feed_meta(&sub.id);
            out.push(subscription_row(sub, &meta, &zone, locale, today));
        }
        for cal in &settings.calendars {
            if cal.show_events {
                let st = store.borrow().state(&cal.id);
                out.push(calendar_row(&settings, cal, &st, &zone, locale, today));
            }
        }
        out
    }

    /// All ICS subscriptions.
    pub fn subscriptions(&self) -> Vec<CalendarRow> {
        let Some(store) = self.store() else {
            return Vec::new();
        };
        let settings = store.borrow().settings();
        let zone = self.effective_zone();
        let locale = ui_locale_or(&self.language());
        let today = self.now_zoned().date();
        settings
            .subscriptions
            .iter()
            .map(|sub| {
                let meta = store.borrow().feed_meta(&sub.id);
                subscription_row(sub, &meta, &zone, locale, today)
            })
            .collect()
    }

    /// All CalDAV accounts with their calendars.
    pub fn accounts(&self) -> Vec<AccountRow> {
        let Some(store) = self.store() else {
            return Vec::new();
        };
        let settings = store.borrow().settings();
        let zone = self.effective_zone();
        let locale = ui_locale_or(&self.language());
        let today = self.now_zoned().date();
        let mut out = Vec::with_capacity(settings.accounts.len());
        for a in &settings.accounts {
            let mut cals = Vec::new();
            for c in &settings.calendars {
                if c.account == a.id {
                    let st = store.borrow().state(&c.id);
                    cals.push(calendar_row(&settings, c, &st, &zone, locale, today));
                }
            }
            out.push(AccountRow {
                id: a.id.clone(),
                name: a.name.clone(),
                server: a.server.clone(),
                user: a.user.clone(),
                conflicts: if a.conflicts == ConflictPolicy::KeepBoth {
                    "both".to_owned()
                } else {
                    "newer".to_owned()
                },
                interval_minutes: a.interval_minutes,
                has_password: !self.password(&a.id).is_empty(),
                calendars: cals,
            });
        }
        out
    }

    /// Calendars in which new events can be created.
    pub fn writable_calendars(&self) -> Vec<WritableCalendarRow> {
        let Some(store) = self.store() else {
            return Vec::new();
        };
        let settings = store.borrow().settings();
        settings
            .calendars
            .iter()
            .filter(|c| writable_problem(&settings, &c.id) == EventProblem::None)
            .map(|c| WritableCalendarRow {
                id: c.id.clone(),
                name: c.name.clone(),
                color: c.color.clone(),
            })
            .collect()
    }

    /// Sync log entries, newest first.
    pub fn log(&self) -> Vec<LogRow> {
        let Some(store) = self.store() else {
            return Vec::new();
        };
        let entries = store.borrow().log();
        let zone = self.effective_zone();
        let locale = ui_locale_or(&self.language());
        let today = self.now_zoned().date();
        entries
            .iter()
            .rev()
            .map(|e| log_row(e, &zone, locale, today))
            .collect()
    }

    pub fn state(&self) -> CalendarsState {
        let (scheduler, sync, last_error) = {
            let st = self.inner.state.borrow();
            (st.scheduler.clone(), st.sync.clone(), st.last_error.clone())
        };
        let Some(scheduler) = scheduler else {
            return CalendarsState::Disabled;
        };
        if !self.has_calendars() {
            return CalendarsState::Disabled;
        }
        if sync.is_some_and(|s| s.is_running()) {
            return CalendarsState::Syncing;
        }
        if !scheduler.is_online() {
            return CalendarsState::Offline;
        }
        if last_error.is_empty() {
            CalendarsState::Idle
        } else {
            CalendarsState::Error
        }
    }

    pub fn state_name(&self) -> &'static str {
        self.state().as_str()
    }

    pub fn status_text(&self) -> String {
        let state = self.state();
        let (last_error, last_run, language) = {
            let st = self.inner.state.borrow();
            (st.last_error.clone(), st.last_run, st.language.clone())
        };
        let zone = self.effective_zone();
        let locale = ui_locale_or(&language);
        let today = self.now_zoned().date();
        status_text_for(state, &last_error, last_run, &zone, locale, today)
    }

    pub fn running(&self) -> bool {
        let sync = self.inner.state.borrow().sync.clone();
        sync.is_some_and(|s| s.is_running())
    }

    pub fn needs_confirmation(&self) -> bool {
        self.inner.state.borrow().needs_confirmation
    }

    pub fn pending_deletions(&self) -> Vec<String> {
        self.inner.state.borrow().pending.clone()
    }

    pub fn discovering(&self) -> bool {
        self.inner.state.borrow().discovering > 0
    }

    pub fn browser(&self) -> bool {
        self.inner.state.borrow().browser
    }

    pub fn revision(&self) -> i32 {
        self.inner.state.borrow().revision
    }

    // ---- subscriptions --------------------------------------------------------------------------

    /// Subscribes to `url` (`http://`, `https://`, `webcal://`, `webcals://`), fetches it at once,
    /// and returns its id (`""` on error, emitting [`CalendarsEvent::ErrorOccurred`]).
    pub fn add_subscription(&self, url: &str, name: &str, color: &str) -> String {
        let Some(store) = self.store() else {
            self.emit(CalendarsEvent::ErrorOccurred(tr!(
                "brulion::shell::WorkspaceCalendars",
                "Open a notebook first."
            )));
            return String::new();
        };
        let feed = match feed_url(url) {
            Ok(u) => u,
            Err(problem) => {
                self.emit(CalendarsEvent::ErrorOccurred(problem));
                return String::new();
            }
        };
        let mut settings = store.borrow().settings();
        if settings
            .subscriptions
            .iter()
            .any(|sub| Url::new(&sub.url) == feed)
        {
            self.emit(CalendarsEvent::ErrorOccurred(tr!(
                "brulion::shell::WorkspaceCalendars",
                "This calendar is subscribed already."
            )));
            return String::new();
        }
        let mut norm_color = normalized_color(color);
        if norm_color.is_empty() {
            norm_color = self.next_color_for(&settings);
        }
        let id = CalendarStore::new_id('s');
        settings.subscriptions.push(Subscription {
            id: id.clone(),
            url: feed.to_encoded(),
            name: simplified(name),
            color: norm_color,
            ..Subscription::default()
        });
        let saved = store.borrow_mut().save_settings(&settings);
        if !saved {
            self.emit(CalendarsEvent::ErrorOccurred(tr!(
                "brulion::shell::WorkspaceCalendars",
                "The calendars could not be saved."
            )));
            return String::new();
        }
        self.configure();
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.refresh(&id);
        id
    }

    /// Updates a subscription's name, colour, refresh interval, alarms flag, and/or URL.
    pub fn update_subscription(&self, id: &str, values: &SubscriptionUpdate) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        let mut settings = store.borrow().settings();
        let Some(sub) = settings.subscriptions.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        apply_subscription_values(sub, values);
        let mut refetch = false;
        if let Some(new_url) = &values.url {
            match feed_url(new_url) {
                Ok(feed) => {
                    let encoded = feed.to_encoded();
                    refetch = encoded != sub.url;
                    sub.url = encoded;
                }
                Err(problem) => {
                    self.emit(CalendarsEvent::ErrorOccurred(problem));
                    return false;
                }
            }
        }
        store.borrow_mut().save_settings(&settings);
        if refetch {
            store.borrow_mut().forget(id);
            self.refresh(id);
        }
        self.configure();
        self.invalidate(id);
        true
    }

    // ---- CalDAV ---------------------------------------------------------------------------------

    /// Queries a CalDAV server for an account's calendars; emits [`CalendarsEvent::Discovered`].
    pub fn discover(&self, server: &str, user: &str, pass: &str) {
        let Some(sync) = self.calendar_sync() else {
            self.emit(CalendarsEvent::Discovered {
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "Open a notebook first."
                ),
                calendars: Vec::new(),
            });
            return;
        };
        let srv = server.trim().to_owned();
        let usr = user.trim().to_owned();
        let used_password = if pass.is_empty() {
            self.saved_password(&srv, &usr)
        } else {
            pass.to_owned()
        };
        let attach_gen = {
            let mut st = self.inner.state.borrow_mut();
            st.discovering += 1;
            st.generation
        };
        self.emit(CalendarsEvent::DiscoveringChanged);
        let weak = Rc::downgrade(&self.inner);
        let srv_cb = srv.clone();
        let usr_cb = usr.clone();
        sync.discover(&srv, &usr, &used_password, move |d| {
            if let Some(inner) = weak.upgrade() {
                let me = WorkspaceCalendars { inner };
                let current = me.inner.state.borrow().generation;
                if current == attach_gen {
                    me.discovery_done(&d, &srv_cb, &usr_cb);
                }
            }
        });
    }

    /// Adds (or updates) a CalDAV account and the calendars chosen from the last `discover()`.
    /// Returns the account's id, or `""` on failure.
    pub fn add_account(
        &self,
        server: &str,
        user: &str,
        pass: &str,
        event_calendars: &[String],
        task_calendars: &[String],
    ) -> String {
        let Some(store) = self.store() else {
            return String::new();
        };
        let mut settings = store.borrow().settings();
        let account = self.account_for(&settings, server.trim(), user.trim());
        if !pass.is_empty() && !self.write_password(&account.id, pass) {
            self.emit(CalendarsEvent::ErrorOccurred(tr!(
                "brulion::shell::WorkspaceCalendars",
                "The password could not be saved."
            )));
            return String::new();
        }
        put_account(&mut settings, account.clone());
        let chosen = self.chosen_calendars(event_calendars, task_calendars);
        for (row, show_events, sync_tasks) in chosen {
            if !row.url.is_empty() && !settings.calendars.iter().any(|c| c.url == row.url) {
                settings.calendars.push(self.calendar_entry(
                    &row,
                    &account.id,
                    show_events,
                    sync_tasks,
                ));
            }
        }
        let saved = store.borrow_mut().save_settings(&settings);
        if !saved {
            self.emit(CalendarsEvent::ErrorOccurred(tr!(
                "brulion::shell::WorkspaceCalendars",
                "The calendars could not be saved."
            )));
            return String::new();
        }
        self.configure();
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.refresh("");
        account.id
    }

    /// Updates a CalDAV account's conflict policy, sync interval, and/or stored password.
    pub fn update_account(&self, id: &str, values: &AccountUpdate) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        let mut settings = store.borrow().settings();
        let Some(account) = settings.accounts.iter_mut().find(|a| a.id == id) else {
            return false;
        };
        if let Some(conflicts) = values.conflicts {
            account.conflicts = conflicts;
        }
        if let Some(minutes) = values.interval_minutes {
            account.interval_minutes = minutes.clamp(5, 1440);
        }
        if let Some(p) = &values.password
            && !p.is_empty()
            && !self.write_password(id, p)
        {
            self.emit(CalendarsEvent::ErrorOccurred(tr!(
                "brulion::shell::WorkspaceCalendars",
                "The password could not be saved."
            )));
            return false;
        }
        store.borrow_mut().save_settings(&settings);
        if let Some(sync) = self.calendar_sync() {
            let weak = Rc::downgrade(&self.inner);
            sync.set_passwords(move |acc| {
                weak.upgrade().map_or_else(String::new, |inner| {
                    WorkspaceCalendars { inner }.password(acc)
                })
            });
        }
        self.configure();
        self.emit(CalendarsEvent::ConfigurationChanged);
        true
    }

    /// Removes a CalDAV account, its calendars, their cached states, and its password file
    /// (keeping all notebook notes untouched).
    pub fn remove_account(&self, id: &str) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        let mut settings = store.borrow().settings();
        if settings.account(id).is_none() {
            return false;
        }
        let cal_ids: Vec<String> = settings
            .calendars
            .iter()
            .filter(|c| c.account == id)
            .map(|c| c.id.clone())
            .collect();
        for cal_id in &cal_ids {
            store.borrow_mut().forget(cal_id);
            self.inner.caches.borrow_mut().data.remove(cal_id);
        }
        settings.calendars.retain(|c| c.account != id);
        settings.accounts.retain(|a| a.id != id);
        store.borrow_mut().save_settings(&settings);
        self.write_password(id, "");
        self.configure();
        self.refresh_tracked();
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.schedule_events_changed();
        true
    }

    /// Updates a CalDAV calendar's settings (falling back to [`Self::update_subscription`] when
    /// `id` names a subscription).
    pub fn update_calendar(&self, id: &str, values: &CalendarUpdate) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        let mut settings = store.borrow().settings();
        let Some(cal) = settings.calendars.iter_mut().find(|c| c.id == id) else {
            return self.update_subscription(id, &values.to_subscription_update());
        };
        if let Some(name) = &values.name {
            cal.name = simplified(name);
        }
        if let Some(color) = &values.color {
            let norm = normalized_color(color);
            if !norm.is_empty() {
                cal.color = norm;
            }
        }
        if let Some(show_events) = values.show_events {
            cal.show_events = show_events;
        }
        if let Some(alarms) = values.alarms {
            cal.alarms = alarms;
        }
        if let Some(sync_tasks) = values.sync_tasks {
            cal.sync_tasks = sync_tasks;
        }
        if let Some(visible) = values.visible {
            cal.visible = visible;
        }
        if let Some(raw_page) = &values.task_page {
            let mut page = raw_page.trim().to_owned();
            if !page.is_empty() && !ends_with_ignoring_case(&page, ".md") {
                page.push_str(".md");
            }
            if !page.is_empty() {
                cal.task_page = page;
            }
        }
        let trigger_sync = values.sync_tasks.is_some() && cal.sync_tasks;
        store.borrow_mut().save_settings(&settings);
        self.configure();
        self.invalidate(id);
        if trigger_sync && let Some(scheduler) = self.scheduler() {
            scheduler.sync_now(None, SyncTrigger::Manual);
        }
        true
    }

    /// Default URL selection among discovered calendars (`WorkspaceCalendars::defaultChoice`).
    pub fn default_choice(&self, found: &[DiscoveredCalendarRow], tasks: bool) -> Vec<String> {
        default_choice(found, tasks)
    }

    /// Default task page path for a calendar name (`WorkspaceCalendars::defaultTaskPage`).
    pub fn default_task_page(&self, calendar_name: &str) -> String {
        let st = self.inner.state.borrow();
        default_task_page(calendar_name, &st.task_folder, &st.language)
    }

    // ---- both -----------------------------------------------------------------------------------

    /// Removes a subscription or CalDAV calendar (its cache and state; notes stay).
    pub fn remove_calendar(&self, id: &str) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        let mut settings = store.borrow().settings();
        let before = settings.subscriptions.len() + settings.calendars.len();
        settings.subscriptions.retain(|s| s.id != id);
        settings.calendars.retain(|c| c.id != id);
        if settings.subscriptions.len() + settings.calendars.len() == before {
            return false;
        }
        store.borrow_mut().save_settings(&settings);
        store.borrow_mut().forget(id);
        self.inner.caches.borrow_mut().data.remove(id);
        self.configure();
        self.refresh_tracked();
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.schedule_events_changed();
        true
    }

    /// Shows or hides a subscription or CalDAV calendar in the calendar view.
    pub fn set_calendar_visible(&self, id: &str, visible: bool) {
        let Some(store) = self.store() else {
            return;
        };
        let mut settings = store.borrow().settings();
        let mut changed = false;
        for sub in &mut settings.subscriptions {
            if sub.id == id && sub.visible != visible {
                sub.visible = visible;
                changed = true;
            }
        }
        for c in &mut settings.calendars {
            if c.id == id && c.visible != visible {
                c.visible = visible;
                changed = true;
            }
        }
        if !changed {
            return;
        }
        store.borrow_mut().save_settings(&settings);
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.schedule_events_changed();
    }

    /// Refreshes one subscription or calendar now (`""` syncs all calendars).
    pub fn refresh(&self, id: &str) {
        let Some(sync) = self.calendar_sync() else {
            return;
        };
        if id.is_empty() {
            self.sync_now();
            return;
        }
        sync.run_one(id, |_| {});
        self.emit(CalendarsEvent::StatusChanged);
    }

    /// Triggers an immediate sync of all calendars through [`SyncScheduler`].
    pub fn sync_now(&self) {
        if let Some(scheduler) = self.scheduler() {
            scheduler.sync_now(None, SyncTrigger::Manual);
        }
    }

    /// Runs a sync confirming deletions previously held back by the mass-deletion guard.
    pub fn confirm_deletions(&self) {
        if let Some(scheduler) = self.scheduler() {
            scheduler.sync_now_confirming_deletions(None);
        }
    }

    /// Clears the calendars sync log.
    pub fn clear_log(&self) {
        if let Some(store) = self.store() {
            store.borrow_mut().clear_log();
        }
        self.emit(CalendarsEvent::LogChanged);
    }

    // ---- events ---------------------------------------------------------------------------------

    /// Detailed fields of one event occurrence (`WorkspaceCalendars::eventDetails`), or `None`
    /// when unknown.
    pub fn event_details(&self, key: &str) -> Option<EventDetails> {
        let parts: Vec<&str> = key.split(KEY_SEP).collect();
        if parts.len() != 3 {
            return None;
        }
        let store = self.store()?;
        let id = parts[0];
        let data = self.data_of(id)?;
        let zone = self.effective_zone();
        let instance = instance_from_text(parts[2]);
        let fields = event_fields(&data, parts[1], instance.as_ref(), &zone).ok()?;
        let e = &data.events[fields.event];
        let f = &fields.edit;
        let settings = store.borrow().settings();
        let owner = owner_of(&settings, id);
        let can_edit = !owner.read_only && !e.href.is_empty();
        let locale = ui_locale_or(&self.language());
        let year = i32::from(self.now_zoned().date().year());
        let inv = invitation_details(e, account_of_calendar(&settings, id), can_edit);
        let start_time = f.start_time.map_or_else(String::new, clock_time);
        let end_time = match f.start_time {
            None => String::new(),
            Some(st) => clock_time(f.end_time.unwrap_or(st)),
        };
        Some(EventDetails {
            key: key.to_owned(),
            calendar_id: id.to_owned(),
            calendar_name: owner.name,
            color: if !e.color.is_empty() {
                e.color.clone()
            } else {
                owner.color
            },
            title: f.title.clone(),
            location: f.location.clone(),
            description: f.description.clone(),
            url: e.url.clone(),
            start_date: iso_date(f.start_date),
            start_time,
            end_date: f.end_date.map_or_else(String::new, iso_date),
            end_time,
            all_day: f.all_day(),
            recurring: fields.recurring,
            rule: f.rule.clone(),
            rule_text: fields.rule_text,
            read_only: owner.read_only,
            can_edit,
            when_text: when_text(f, locale, year),
            reminder_minutes: f.reminder_minutes,
            instance: parts[2].to_owned(),
            organizer: inv.organizer,
            attendees: inv.attendees,
            my_answer: inv.my_answer,
            can_answer: inv.can_answer,
            answer_reaches_organizer: inv.answer_reaches_organizer,
            invitees: inv.invitees,
            can_invite: inv.can_invite,
        })
    }

    /// Creates (`values.key.is_empty()`) or edits an event; shown at once and pushed by a sync run.
    pub fn save_event(&self, values: &EventSaveInput) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        if self.calendar_sync().is_none() {
            return false;
        }
        if values.key.is_empty() {
            let settings = store.borrow().settings();
            let intent = EventIntent {
                kind: IntentKind::Create,
                calendar_id: values.calendar_id.clone(),
                uid: new_event_uid(),
                patch: dialog_patch(values, None, false),
                addresses: addresses_of(&settings, &values.calendar_id),
                ..EventIntent::default()
            };
            return self.queue_intent(intent, true);
        }
        let parts: Vec<&str> = values.key.split(KEY_SEP).collect();
        if parts.len() != 3 {
            return false;
        }
        let Some(before) = self.event_details(&values.key) else {
            return false;
        };
        if !before.can_edit {
            return false;
        }
        let instance = if values.scope == EventScope::This {
            instance_from_text(parts[2])
        } else {
            None
        };
        let one_occurrence = instance.is_some();
        let settings = store.borrow().settings();
        let intent = EventIntent {
            kind: IntentKind::Change,
            calendar_id: parts[0].to_owned(),
            uid: parts[1].to_owned(),
            instance,
            patch: dialog_patch(values, Some(&before), one_occurrence),
            addresses: addresses_of(&settings, parts[0]),
            ..EventIntent::default()
        };
        self.queue_intent(intent, true)
    }

    /// Whether a new event in `calendar_id` can invite people.
    pub fn can_invite(&self, calendar_id: &str) -> bool {
        let Some(store) = self.store() else {
            return false;
        };
        let settings = store.borrow().settings();
        writable_problem(&settings, calendar_id) == EventProblem::None
            && !addresses_of(&settings, calendar_id).is_empty()
    }

    /// Deletes an event or excludes a single occurrence (`EXDATE`).
    pub fn delete_event(&self, key: &str, this_occurrence_only: bool) -> bool {
        let parts: Vec<&str> = key.split(KEY_SEP).collect();
        if parts.len() != 3 || self.calendar_sync().is_none() {
            return false;
        }
        let Some(before) = self.event_details(key) else {
            return false;
        };
        if !before.can_edit {
            return false;
        }
        let intent = EventIntent {
            kind: IntentKind::Delete,
            calendar_id: parts[0].to_owned(),
            uid: parts[1].to_owned(),
            instance: if this_occurrence_only {
                instance_from_text(parts[2])
            } else {
                None
            },
            ..EventIntent::default()
        };
        self.queue_intent(intent, false)
    }

    /// Answers an invitation (`"accepted"`, `"declined"`, or `"tentative"`) for the event/series
    /// or one occurrence.
    pub fn answer_event(&self, key: &str, answer: &str, this_occurrence_only: bool) -> bool {
        let parts: Vec<&str> = key.split(KEY_SEP).collect();
        let Some(value) = answer_of(answer) else {
            return false;
        };
        let Some(store) = self.store() else {
            return false;
        };
        if parts.len() != 3 || self.calendar_sync().is_none() {
            return false;
        }
        let Some(details) = self.event_details(key) else {
            return false;
        };
        if !details.can_answer {
            return false;
        }
        let settings = store.borrow().settings();
        let intent = EventIntent {
            kind: IntentKind::Answer,
            calendar_id: parts[0].to_owned(),
            uid: parts[1].to_owned(),
            answer: Some(value),
            addresses: addresses_of(&settings, parts[0]),
            instance: if this_occurrence_only {
                instance_from_text(parts[2])
            } else {
                None
            },
            ..EventIntent::default()
        };
        self.queue_intent(intent, false)
    }

    /// Queries free/busy for `calendar_id` and `attendees` in the local time window; emits
    /// [`CalendarsEvent::BusyChecked`] with a translated summary.
    #[allow(clippy::too_many_arguments)]
    pub fn check_busy(
        &self,
        calendar_id: &str,
        attendees: &str,
        start_date: &str,
        start_time: &str,
        end_date: &str,
        end_time: &str,
        all_day: bool,
    ) {
        let (store, sync, attach_gen) = {
            let st = self.inner.state.borrow();
            (st.store.clone(), st.sync.clone(), st.generation)
        };
        let entry = store
            .as_ref()
            .and_then(|s| s.borrow().settings().calendar(calendar_id).cloned());
        let zone = self.effective_zone();
        let range = busy_range(start_date, start_time, end_date, end_time, all_day, &zone);
        let (Some(sync), Some(entry), Some((start, end))) = (sync, entry, range) else {
            self.emit(CalendarsEvent::BusyChecked(tr!(
                "brulion::shell::WorkspaceCalendars",
                "Free/busy cannot be asked for this calendar."
            )));
            return;
        };
        let people: Vec<String> = attendees
            .split(|c: char| {
                matches!(
                    c,
                    ',' | ';' | ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r'
                )
            })
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let name = entry.name;
        let first = start.date();
        let weak = Rc::downgrade(&self.inner);
        sync.busy(
            calendar_id,
            &people,
            start.timestamp(),
            end.timestamp(),
            move |check| {
                if let Some(inner) = weak.upgrade() {
                    let me = WorkspaceCalendars { inner };
                    let current = me.inner.state.borrow().generation;
                    if current == attach_gen {
                        let text = busy_text(&check, &name, first, &me.effective_zone());
                        me.emit(CalendarsEvent::BusyChecked(text));
                    }
                }
            },
        );
    }

    /// Formats a journal bullet line for event `key` (`""` when unknown).
    pub fn journal_line(&self, key: &str) -> String {
        self.event_details(key)
            .map_or_else(String::new, |e| journal_line_from_details(&e))
    }

    // ---- internals ------------------------------------------------------------------------------

    fn emit(&self, event: CalendarsEvent) {
        self.inner.events.borrow_mut().push(event);
    }

    fn language(&self) -> String {
        self.inner.state.borrow().language.clone()
    }

    fn now(&self) -> Timestamp {
        let clock = self.inner.state.borrow().clock.clone();
        clock.map_or_else(|| self.inner.host.now(), |c| c())
    }

    fn effective_zone(&self) -> TimeZone {
        self.inner
            .state
            .borrow()
            .zone
            .clone()
            .unwrap_or_else(TimeZone::system)
    }

    fn now_zoned(&self) -> ZonedDateTime {
        self.now().to_zoned_datetime(self.effective_zone())
    }

    fn is_online(&self) -> bool {
        let check = self.inner.state.borrow().online_check.clone();
        check.map_or_else(|| self.inner.host.is_online(), |f| f())
    }

    fn password_file(&self, account_id: &str) -> String {
        let secrets = self.inner.state.borrow().secrets.clone();
        password_file_path(&secrets, account_id)
    }

    fn password(&self, account_id: &str) -> String {
        let file = self.password_file(account_id);
        if file.is_empty() {
            String::new()
        } else {
            self.inner.host.read_secret(&file)
        }
    }

    fn write_password(&self, account_id: &str, value: &str) -> bool {
        let file = self.password_file(account_id);
        self.inner.host.write_secret(&file, value)
    }

    fn teardown(&self) {
        let (start_timer, inbox_timer, scheduler, sync, was_discovering) = {
            let mut st = self.inner.state.borrow_mut();
            st.generation = st.generation.wrapping_add(1);
            st._inbox_watcher = None;
            st.inbox_watched_folder = None;
            st.store = None;
            st.tracked_blocks.clear();
            st.task_pages.clear();
            st.needs_confirmation = false;
            st.pending.clear();
            st.last_run = None;
            st.last_error.clear();
            let was_disc = st.discovering > 0;
            st.discovering = 0;
            (
                std::mem::take(&mut st.start_timer),
                std::mem::take(&mut st.inbox_timer),
                st.scheduler.take(),
                st.sync.take(),
                was_disc,
            )
        };
        {
            let mut c = self.inner.caches.borrow_mut();
            c.data.clear();
            c.cache_from = None;
            c.cache_to = None;
            c.cache.clear();
            c.alarm_cache_day = None;
            c.alarm_cache.clear();
        }
        let timers = self.inner.host.timers();
        if start_timer != 0 {
            timers.cancel(start_timer);
        }
        if inbox_timer != 0 {
            timers.cancel(inbox_timer);
        }
        if let Some(scheduler) = scheduler {
            scheduler.stop();
        }
        if let Some(sync) = sync {
            sync.cancel();
        }
        if was_discovering {
            self.emit(CalendarsEvent::DiscoveringChanged);
        }
    }

    fn rebuild(&self, vault: &Rc<RefCell<Vault>>, index: Option<&Rc<RefCell<VaultIndex>>>) {
        let state_dir = vault.borrow().device_state_path().to_owned();
        let cal_dir = if state_dir.is_empty() {
            String::new()
        } else {
            format!("{state_dir}/calendars")
        };
        let store = Rc::new(RefCell::new(CalendarStore::new(
            &cal_dir,
            self.inner.host.calendar_files(),
        )));
        let sync = CalendarSync::new(Rc::clone(&store), self.inner.host.post());
        sync.set_vault(Some(vault), index);

        let (attach_gen, caldav_tr, feed_tr, zone, browser) = {
            let st = self.inner.state.borrow();
            (
                st.generation,
                st.caldav_transport.clone(),
                st.feed_transport.clone(),
                st.zone.clone(),
                st.browser,
            )
        };
        sync.set_transports(
            caldav_tr.or_else(|| self.inner.host.default_caldav_transport()),
            feed_tr.or_else(|| self.inner.host.default_feed_transport()),
        );
        sync.set_locker(self.inner.host.locker());
        sync.set_zone(zone);
        sync.set_browser(browser);

        {
            let weak = Rc::downgrade(&self.inner);
            sync.set_passwords(move |id| {
                weak.upgrade().map_or_else(String::new, |inner| {
                    WorkspaceCalendars { inner }.password(id)
                })
            });
        }
        {
            let weak = Rc::downgrade(&self.inner);
            sync.set_clock(move || {
                weak.upgrade()
                    .map_or_else(Timestamp::now, |inner| WorkspaceCalendars { inner }.now())
            });
        }
        {
            let weak = Rc::downgrade(&self.inner);
            sync.on_calendar_changed(move |id| {
                if let Some(inner) = weak.upgrade() {
                    let me = WorkspaceCalendars { inner };
                    let current = me.inner.state.borrow().generation;
                    if current == attach_gen {
                        me.invalidate(id);
                    }
                }
            });
        }
        {
            let weak = Rc::downgrade(&self.inner);
            sync.on_log_changed(move || {
                if let Some(inner) = weak.upgrade() {
                    let me = WorkspaceCalendars { inner };
                    let current = me.inner.state.borrow().generation;
                    if current == attach_gen {
                        me.emit(CalendarsEvent::LogChanged);
                    }
                }
            });
        }
        {
            let weak = Rc::downgrade(&self.inner);
            sync.on_running_changed(move || {
                if let Some(inner) = weak.upgrade() {
                    let me = WorkspaceCalendars { inner };
                    let current = me.inner.state.borrow().generation;
                    if current == attach_gen {
                        if !me.running() {
                            me.on_run_finished();
                        }
                        me.emit(CalendarsEvent::StatusChanged);
                    }
                }
            });
        }
        {
            let weak = Rc::downgrade(&self.inner);
            sync.on_diagnostic(move |level, text| {
                if let Some(inner) = weak.upgrade() {
                    let current = inner.state.borrow().generation;
                    if current == attach_gen {
                        inner.diagnostics.borrow_mut().push(DiagnosticMessage {
                            level,
                            text: text.to_owned(),
                        });
                    }
                }
            });
        }

        let runner: Rc<dyn SyncRunner> = Rc::new(sync.clone()) as Rc<dyn SyncRunner>;
        let scheduler = SyncScheduler::new(runner, self.inner.host.timers());
        {
            let weak = Rc::downgrade(&self.inner);
            scheduler.set_online_check(Some(Box::new(move || {
                weak.upgrade()
                    .is_some_and(|inner| WorkspaceCalendars { inner }.is_online())
            })));
        }
        scheduler.set_retry_base(RETRY_BASE_MS);
        scheduler.set_active_sync_gap(ACTIVE_SYNC_GAP_MS);
        {
            let weak = Rc::downgrade(&self.inner);
            scheduler.on_status_changed(Box::new(move || {
                if let Some(inner) = weak.upgrade() {
                    let me = WorkspaceCalendars { inner };
                    let current = me.inner.state.borrow().generation;
                    if current == attach_gen {
                        me.emit(CalendarsEvent::StatusChanged);
                    }
                }
            }));
        }
        {
            let weak = Rc::downgrade(&self.inner);
            sync.on_local_change(move || {
                if let Some(inner) = weak.upgrade() {
                    let sched = {
                        let st = inner.state.borrow();
                        if st.generation == attach_gen {
                            st.scheduler.clone()
                        } else {
                            None
                        }
                    };
                    if let Some(sched) = sched {
                        sched.notify_local_change();
                    }
                }
            });
        }

        {
            let mut st = self.inner.state.borrow_mut();
            st.store = Some(store);
            st.sync = Some(sync);
            st.scheduler = Some(scheduler);
        }
        self.configure();
        self.refresh_tracked();
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.emit(CalendarsEvent::StatusChanged);
        self.emit(CalendarsEvent::LogChanged);
        self.schedule_events_changed();
    }

    fn configure(&self) {
        let (store, scheduler, automatic, attach_gen) = {
            let st = self.inner.state.borrow();
            let (Some(store), Some(scheduler)) = (st.store.clone(), st.scheduler.clone()) else {
                return;
            };
            (store, scheduler, st.automatic, st.generation)
        };
        let settings = store.borrow().settings();
        let mut minutes = 60i32;
        for a in &settings.accounts {
            minutes = minutes.min(a.interval_minutes);
        }
        for sub in &settings.subscriptions {
            minutes = minutes.min(sub.refresh_minutes);
        }
        scheduler.set_interval(i64::from(minutes.max(5)) * 60_000);
        self.refresh_task_pages(&settings);
        let any = !settings.subscriptions.is_empty() || !settings.calendars.is_empty();
        if !any {
            scheduler.stop();
        } else if automatic && !scheduler.is_active() {
            let old = std::mem::take(&mut self.inner.state.borrow_mut().start_timer);
            let timers = self.inner.host.timers();
            if old != 0 {
                timers.cancel(old);
            }
            let weak = Rc::downgrade(&self.inner);
            let handle = timers.start(
                START_DELAY_MS,
                Box::new(move || {
                    if let Some(inner) = weak.upgrade() {
                        let me = WorkspaceCalendars { inner };
                        let sched = {
                            let mut st = me.inner.state.borrow_mut();
                            if st.generation != attach_gen {
                                None
                            } else {
                                st.start_timer = 0;
                                if st.automatic {
                                    st.scheduler.clone()
                                } else {
                                    None
                                }
                            }
                        };
                        if let Some(sched) = sched {
                            sched.start();
                        }
                    }
                }),
            );
            let mut st = self.inner.state.borrow_mut();
            if st.generation == attach_gen {
                st.start_timer = handle;
            } else {
                drop(st);
                timers.cancel(handle);
            }
        }
        self.watch_inbox();
    }

    fn refresh_task_pages(&self, settings: &CalendarSettings) {
        let mut st = self.inner.state.borrow_mut();
        st.task_pages.clear();
        for c in &settings.calendars {
            if c.sync_tasks && !c.task_page.is_empty() {
                st.task_pages.insert(c.task_page.clone());
            }
        }
    }

    fn watch_inbox(&self) {
        let (store, browser, already_watching, attach_gen) = {
            let st = self.inner.state.borrow();
            (
                st.store.clone(),
                st.browser,
                st.inbox_watched_folder.is_some(),
                st.generation,
            )
        };
        let (folder, has_caldav) = match &store {
            Some(s) => {
                let b = s.borrow();
                (b.folder().to_owned(), !b.settings().calendars.is_empty())
            }
            None => (String::new(), false),
        };
        if store.is_none() || folder.is_empty() || browser || !has_caldav {
            let mut st = self.inner.state.borrow_mut();
            st._inbox_watcher = None;
            st.inbox_watched_folder = None;
            return;
        }
        if already_watching {
            return;
        }
        let inbox = inbox_folder(&folder);
        self.inner.host.calendar_files().make_private_folder(&inbox);
        let weak = Rc::downgrade(&self.inner);
        let handle = self.inner.host.watch_directory(
            &inbox,
            Box::new(move || {
                if let Some(inner) = weak.upgrade() {
                    let me = WorkspaceCalendars { inner };
                    let current = me.inner.state.borrow().generation;
                    if current == attach_gen {
                        me.on_inbox_directory_changed();
                    }
                }
            }),
        );
        {
            let mut st = self.inner.state.borrow_mut();
            if st.generation != attach_gen {
                return;
            }
            st._inbox_watcher = handle;
            st.inbox_watched_folder = Some(inbox);
        }
        self.on_inbox_directory_changed();
    }

    fn refresh_tracked(&self) {
        let Some(store) = self.store() else {
            self.inner.state.borrow_mut().tracked_blocks.clear();
            return;
        };
        let mut tracked = HashSet::new();
        let settings = store.borrow().settings();
        for c in &settings.calendars {
            if !c.sync_tasks {
                continue;
            }
            let st = store.borrow().state(&c.id);
            for t in st.tasks.values() {
                tracked.insert(t.block_id.clone());
            }
        }
        self.inner.state.borrow_mut().tracked_blocks = tracked;
    }

    fn on_run_finished(&self) {
        let Some(sync) = self.calendar_sync() else {
            return;
        };
        let report = sync.last_report();
        let last_error = if report.error.is_error() {
            web_dav_error_code_name(report.error.code).to_owned()
        } else {
            String::new()
        };
        {
            let mut st = self.inner.state.borrow_mut();
            st.last_run = report.finished;
            st.last_error = last_error;
            st.needs_confirmation = report.needs_confirmation;
            st.pending = report.pending_deletions.clone();
        }
        self.inner.caches.borrow_mut().data.clear();
        self.schedule_events_changed();
        self.refresh_tracked();
        if !report.conflicts.is_empty() {
            self.emit(CalendarsEvent::ConflictsFound(report.conflicts));
        }
        if report.needs_confirmation {
            self.emit(CalendarsEvent::DeletionsHeld(
                report.pending_deletions.len(),
            ));
        }
        self.emit(CalendarsEvent::ConfigurationChanged);
        self.emit(CalendarsEvent::StatusChanged);
    }

    fn invalidate(&self, id: &str) {
        self.inner.caches.borrow_mut().data.remove(id);
        self.schedule_events_changed();
        self.emit(CalendarsEvent::ConfigurationChanged);
    }

    fn schedule_events_changed(&self) {
        {
            let mut c = self.inner.caches.borrow_mut();
            c.alarm_cache_day = None;
            c.alarm_cache.clear();
            c.cache_from = None;
            c.cache_to = None;
            c.cache.clear();
        }
        let old = std::mem::take(&mut self.inner.state.borrow_mut().events_timer);
        let timers = self.inner.host.timers();
        if old != 0 {
            timers.cancel(old);
        }
        let weak = Rc::downgrade(&self.inner);
        let handle = timers.start(
            EVENTS_COALESCE_MS,
            Box::new(move || {
                if let Some(inner) = weak.upgrade() {
                    let me = WorkspaceCalendars { inner };
                    {
                        let mut st = me.inner.state.borrow_mut();
                        st.events_timer = 0;
                        st.revision += 1;
                    }
                    me.emit(CalendarsEvent::EventsChanged);
                }
            }),
        );
        self.inner.state.borrow_mut().events_timer = handle;
    }

    fn data_of(&self, id: &str) -> Option<Rc<CalendarData>> {
        let store = self.store()?;
        if let Some(cached) = self.inner.caches.borrow().data.get(id) {
            return Some(Rc::clone(cached));
        }
        let settings = store.borrow().settings();
        let data = if settings.subscription(id).is_some() {
            let bytes = store.borrow().feed_data(id);
            parse_calendar_data(&bytes, &ParseLimits::default())
        } else if settings.calendar(id).is_some() {
            let state = store.borrow().state(id);
            events_of(&state)
        } else {
            CalendarData::default()
        };
        let rc = Rc::new(data);
        self.inner
            .caches
            .borrow_mut()
            .data
            .insert(id.to_owned(), Rc::clone(&rc));
        Some(rc)
    }

    fn alarms_within(
        &self,
        from: &ZonedDateTime,
        to: &ZonedDateTime,
    ) -> Vec<ScheduledNotification> {
        let Some(store) = self.store() else {
            return Vec::new();
        };
        let locale = ui_locale_or(&self.language());
        let zone = self.effective_zone();
        let settings = store.borrow().settings();
        let query = AlarmQuery {
            from,
            to,
            zone: &zone,
            locale,
            limits: EventAlarmLimits::default(),
        };
        let mut out = Vec::new();
        for c in &settings.calendars {
            if c.show_events
                && c.alarms
                && let Some(data) = self.data_of(&c.id)
            {
                out.extend(event_notifications(&data, &c.id, &c.name, &query));
            }
        }
        for sub in &settings.subscriptions {
            if sub.alarms
                && let Some(data) = self.data_of(&sub.id)
            {
                out.extend(event_notifications(&data, &sub.id, &sub.name, &query));
            }
        }
        out.sort_by(|x, y| {
            x.at.timestamp()
                .cmp(&y.at.timestamp())
                .then_with(|| x.id.cmp(&y.id))
        });
        out
    }

    fn queue_intent(&self, mut intent: EventIntent, say_why: bool) -> bool {
        let (store, sync, scheduler, zone) = {
            let st = self.inner.state.borrow();
            let (Some(store), Some(sync)) = (st.store.clone(), st.sync.clone()) else {
                return false;
            };
            (store, sync, st.scheduler.clone(), st.zone.clone())
        };
        let now_ts = self.now();
        intent.at = Some(now_ts);
        let tz = zone.clone().unwrap_or_else(TimeZone::system);
        let context = TodoContext::new(now_ts.to_zoned_datetime(tz), zone);
        let settings = store.borrow().settings();
        let entry = settings.calendar(&intent.calendar_id).cloned();
        let (planned, why) = match &entry {
            Some(e) => {
                let cal_state = store.borrow().state(&e.id);
                match planned_change(e, &cal_state, &intent, &context) {
                    Ok(p) => (Some(p.change), EventProblem::None),
                    Err(problem) => (None, problem),
                }
            }
            None => (None, EventProblem::NoCalendar),
        };
        let ok = match (entry, planned) {
            (Some(e), Some(change)) => sync.queue_event(&e.id, change),
            _ => false,
        };
        if !ok {
            if say_why {
                self.emit(CalendarsEvent::ErrorOccurred(saving_problem_text(why)));
            }
            return false;
        }
        if let Some(scheduler) = scheduler {
            scheduler.sync_now(None, SyncTrigger::Manual);
        }
        true
    }

    fn next_color_for(&self, settings: &CalendarSettings) -> String {
        let mut taken = HashSet::new();
        for sub in &settings.subscriptions {
            taken.insert(sub.color.as_str());
        }
        for c in &settings.calendars {
            taken.insert(c.color.as_str());
        }
        for &c in &PALETTE {
            if !taken.contains(c) {
                return c.to_owned();
            }
        }
        PALETTE[taken.len() % PALETTE.len()].to_owned()
    }

    fn used_colors(&self) -> HashSet<String> {
        let mut used = HashSet::new();
        if let Some(store) = self.store() {
            let settings = store.borrow().settings();
            for sub in &settings.subscriptions {
                used.insert(sub.color.clone());
            }
            for c in &settings.calendars {
                used.insert(c.color.clone());
            }
        }
        used
    }

    fn saved_password(&self, server: &str, user: &str) -> String {
        let Some(store) = self.store() else {
            return String::new();
        };
        let settings = store.borrow().settings();
        let Some(account) = account_of_server_user(&settings, server, user) else {
            return String::new();
        };
        self.password(&account.id)
    }

    fn discovery_done(&self, d: &Discovery, server: &str, user: &str) {
        {
            let mut st = self.inner.state.borrow_mut();
            st.discovering = st.discovering.saturating_sub(1);
        }
        self.emit(CalendarsEvent::DiscoveringChanged);
        if d.error.is_error() {
            self.emit(CalendarsEvent::Discovered {
                ok: false,
                message: error_text(web_dav_error_code_name(d.error.code)),
                calendars: Vec::new(),
            });
            return;
        }
        {
            let mut st = self.inner.state.borrow_mut();
            st.last_discovery = Some(LastDiscovery {
                server: server.to_owned(),
                user: user.to_owned(),
                principal: d.principal_url.clone(),
                home: d.home_url.clone(),
                addresses: d.addresses.clone(),
                outbox: d.outbox_url.clone(),
            });
        }
        let existing = self.used_colors();
        let (task_folder, language) = {
            let st = self.inner.state.borrow();
            (st.task_folder.clone(), st.language.clone())
        };
        let calendars = discovered_rows(&d.calendars, &existing, &task_folder, &language);
        if calendars.is_empty() {
            self.emit(CalendarsEvent::Discovered {
                ok: false,
                message: tr!(
                    "brulion::shell::WorkspaceCalendars",
                    "The account has no calendars."
                ),
                calendars: Vec::new(),
            });
            return;
        }
        self.inner.state.borrow_mut().last_found = calendars.clone();
        self.emit(CalendarsEvent::Discovered {
            ok: true,
            message: String::new(),
            calendars,
        });
    }

    fn chosen_calendars(
        &self,
        event_calendars: &[String],
        task_calendars: &[String],
    ) -> Vec<(DiscoveredCalendarRow, bool, bool)> {
        let last_found = self.inner.state.borrow().last_found.clone();
        let mut chosen = Vec::new();
        for row in last_found {
            let events = event_calendars.iter().any(|u| u == &row.url);
            let tasks = task_calendars.iter().any(|u| u == &row.url);
            if !events && !tasks {
                continue;
            }
            chosen.push((row, events, tasks));
        }
        chosen
    }

    fn account_for(&self, settings: &CalendarSettings, server: &str, user: &str) -> Account {
        let known = account_of_server_user(settings, server, user);
        let mut account = match known {
            Some(a) => a.clone(),
            None => Account {
                id: CalendarStore::new_id('a'),
                server: server.to_owned(),
                user: user.to_owned(),
                name: format!("{user} @ {}", host_from_user_input(server)),
                ..Account::default()
            },
        };
        if let Some(last) = &self.inner.state.borrow().last_discovery
            && last.server == account.server
            && last.user == account.user
        {
            account.principal_url = last.principal.clone();
            account.home_url = last.home.clone();
            account.addresses = last.addresses.clone();
            account.outbox_url = last.outbox.clone();
        }
        account
    }

    fn calendar_entry(
        &self,
        row: &DiscoveredCalendarRow,
        account_id: &str,
        show_events: bool,
        sync_tasks: bool,
    ) -> CalendarEntry {
        let name = simplified(&row.name);
        let mut task_page = row.task_page.trim().to_owned();
        if task_page.is_empty() {
            task_page = self.default_task_page(&name);
        }
        if !ends_with_ignoring_case(&task_page, ".md") {
            task_page.push_str(".md");
        }
        CalendarEntry {
            id: CalendarStore::new_id('c'),
            account: account_id.to_owned(),
            url: row.url.clone(),
            name,
            color: normalized_color(&row.color),
            components: row.components.clone(),
            read_only: row.read_only,
            show_events,
            sync_tasks,
            task_page,
            ..CalendarEntry::default()
        }
    }
}

impl EventSource for WorkspaceCalendars {
    fn events_between(&self, from: Date, to: Date) -> Vec<ExternalEvent> {
        WorkspaceCalendars::events_between(self, from, to)
    }
}
