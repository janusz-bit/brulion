//! What a notebook's calendars keep on the device (never in the notebook: a subscription's address
//! may hold a secret token, the caches are the server's): `<device state>/calendars/` —
//! calendars.json (accounts, their calendars, subscriptions and how each is shown), one
//! `<id>.ics` + `<id>.meta.json` per subscription (the feed as last fetched, its validators), one
//! `<id>.state.json` per CalDAV calendar (sync token, ctag, every member with its ETag and data,
//! the synced tasks with both sides' last fields, the events changed here and not sent yet) and
//! log.json (what the runs did: the sync center's "Calendars"). Written atomically through the
//! host's [`CalendarFiles`] (`store.h`, `store.cpp`).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use brulion_qt::{from_utf8, left};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};
use brulion_util::unicode::is_letter_or_number;
use jiff::Timestamp;

use crate::files::CalendarFiles;
use crate::ids::random_id;
use crate::taskmap::TaskFields;
use crate::util::{format_iso_ms, parse_iso_ms};

/// An ICS subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub id: String,
    /// `feed_url()` of what was typed.
    pub url: String,
    /// Chosen, else the feed's X-WR-CALNAME, else the host.
    pub name: String,
    /// "#rrggbb".
    pub color: String,
    pub visible: bool,
    /// How often it is fetched again (15 … 10 080; default 6 h).
    pub refresh_minutes: i32,
    /// The VALARMs of its events ring (eventalarms) — off until asked for: someone else's calendar
    /// (a school's, a team's) need not ring on this device.
    pub alarms: bool,
}

impl Default for Subscription {
    fn default() -> Self {
        Subscription {
            id: String::new(),
            url: String::new(),
            name: String::new(),
            color: String::new(),
            visible: true,
            refresh_minutes: 360,
            alarms: false,
        }
    }
}

/// What happens when a task changed in the notes and on the server since the last sync, in the
/// same field: the newer version wins, or both stay (the server's as another task line).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictPolicy {
    #[default]
    Newer,
    KeepBoth,
}

/// A CalDAV account. Its password lives in the app's secrets folder, never here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    /// The address as given ("https://chmura.example.pl").
    pub server: String,
    pub user: String,
    /// Found by discovery.
    pub principal_url: String,
    pub home_url: String,
    /// How invitations name the account (`Discovery::addresses`; `participant_address()` form).
    pub addresses: Vec<String>,
    /// The principal's schedule-outbox-URL (`Discovery::outbox_url`; "" none or not known yet).
    pub outbox_url: String,
    /// Shown ("jan @ chmura.example.pl").
    pub name: String,
    pub conflicts: ConflictPolicy,
    /// Automatic sync (5 … 1440).
    pub interval_minutes: i32,
}

impl Default for Account {
    fn default() -> Self {
        Account {
            id: String::new(),
            server: String::new(),
            user: String::new(),
            principal_url: String::new(),
            home_url: String::new(),
            addresses: Vec::new(),
            outbox_url: String::new(),
            name: String::new(),
            conflicts: ConflictPolicy::Newer,
            interval_minutes: 15,
        }
    }
}

impl Account {
    /// The account's server schedules (RFC 6638: it named a schedule-outbox-URL): an invitation's
    /// answer reaches its organizer, others' free/busy can be asked. False also for an account
    /// added before Brulion asked (added again, it is asked).
    pub fn sends_replies(&self) -> bool {
        !self.outbox_url.is_empty()
    }
}

/// A calendar of an account and what Brulion does with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEntry {
    pub id: String,
    pub account: String,
    pub url: String,
    pub name: String,
    pub color: String,
    /// "VEVENT", "VTODO" (empty: both).
    pub components: Vec<String>,
    pub read_only: bool,
    /// Its events in the calendar view.
    pub show_events: bool,
    /// The VALARMs of its events ring (eventalarms).
    pub alarms: bool,
    /// Its tasks ↔ task lines of `task_page`.
    pub sync_tasks: bool,
    /// The page new tasks of the server go to ("Kalendarze/Praca.md").
    pub task_page: String,
    /// Shown in the calendar view (the toggle of its colour dot).
    pub visible: bool,
}

impl Default for CalendarEntry {
    fn default() -> Self {
        CalendarEntry {
            id: String::new(),
            account: String::new(),
            url: String::new(),
            name: String::new(),
            color: String::new(),
            components: Vec::new(),
            read_only: false,
            show_events: true,
            alarms: true,
            sync_tasks: false,
            task_page: String::new(),
            visible: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CalendarSettings {
    pub accounts: Vec<Account>,
    pub calendars: Vec<CalendarEntry>,
    pub subscriptions: Vec<Subscription>,
}

fn policy_name(p: ConflictPolicy) -> &'static str {
    match p {
        ConflictPolicy::KeepBoth => "both",
        ConflictPolicy::Newer => "newer",
    }
}

fn strings(list: &[String]) -> Value {
    Value::Array(list.iter().map(|s| Value::from(s.as_str())).collect())
}

fn string_list(v: &Value) -> Vec<String> {
    v.to_array().iter().map(Value::to_qstring).collect()
}

impl CalendarSettings {
    pub fn account(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn calendar(&self, id: &str) -> Option<&CalendarEntry> {
        self.calendars.iter().find(|c| c.id == id)
    }

    pub fn subscription(&self, id: &str) -> Option<&Subscription> {
        self.subscriptions.iter().find(|s| s.id == id)
    }

    pub fn to_json(&self) -> Object {
        let accounts: Vec<Value> = self
            .accounts
            .iter()
            .map(|a| {
                let mut o = Object::new();
                o.insert("id", a.id.as_str());
                o.insert("server", a.server.as_str());
                o.insert("user", a.user.as_str());
                o.insert("principal", a.principal_url.as_str());
                o.insert("home", a.home_url.as_str());
                o.insert("addresses", strings(&a.addresses));
                o.insert("outbox", a.outbox_url.as_str());
                o.insert("name", a.name.as_str());
                o.insert("conflicts", policy_name(a.conflicts));
                o.insert("interval", a.interval_minutes);
                Value::Object(o)
            })
            .collect();
        let calendars: Vec<Value> = self
            .calendars
            .iter()
            .map(|c| {
                let mut o = Object::new();
                o.insert("id", c.id.as_str());
                o.insert("account", c.account.as_str());
                o.insert("url", c.url.as_str());
                o.insert("name", c.name.as_str());
                o.insert("color", c.color.as_str());
                o.insert("components", strings(&c.components));
                o.insert("readOnly", c.read_only);
                o.insert("showEvents", c.show_events);
                o.insert("alarms", c.alarms);
                o.insert("syncTasks", c.sync_tasks);
                o.insert("taskPage", c.task_page.as_str());
                o.insert("visible", c.visible);
                Value::Object(o)
            })
            .collect();
        let subscriptions: Vec<Value> = self
            .subscriptions
            .iter()
            .map(|s| {
                let mut o = Object::new();
                o.insert("id", s.id.as_str());
                o.insert("url", s.url.as_str());
                o.insert("name", s.name.as_str());
                o.insert("color", s.color.as_str());
                o.insert("visible", s.visible);
                o.insert("refresh", s.refresh_minutes);
                o.insert("alarms", s.alarms);
                Value::Object(o)
            })
            .collect();
        let mut root = Object::new();
        root.insert("version", 1);
        root.insert("accounts", Value::Array(accounts));
        root.insert("calendars", Value::Array(calendars));
        root.insert("subscriptions", Value::Array(subscriptions));
        root
    }

    pub fn from_json(json: &Object) -> CalendarSettings {
        let mut s = CalendarSettings::default();
        for v in json.value("accounts").to_array() {
            let a = account_from_json(&v.to_object());
            if !a.id.is_empty() {
                s.accounts.push(a);
            }
        }
        for v in json.value("calendars").to_array() {
            let c = calendar_from_json(&v.to_object());
            if !c.id.is_empty() && s.account(&c.account).is_some() {
                s.calendars.push(c);
            }
        }
        for v in json.value("subscriptions").to_array() {
            let sub = subscription_from_json(&v.to_object());
            if !sub.id.is_empty() && !sub.url.is_empty() {
                s.subscriptions.push(sub);
            }
        }
        s
    }
}

fn account_from_json(o: &Object) -> Account {
    Account {
        id: o.value("id").to_qstring(),
        server: o.value("server").to_qstring(),
        user: o.value("user").to_qstring(),
        principal_url: o.value("principal").to_qstring(),
        home_url: o.value("home").to_qstring(),
        addresses: string_list(o.value("addresses")),
        outbox_url: o.value("outbox").to_qstring(),
        name: o.value("name").to_qstring(),
        conflicts: if o.value("conflicts").to_qstring() == "both" {
            ConflictPolicy::KeepBoth
        } else {
            ConflictPolicy::Newer
        },
        interval_minutes: o.value("interval").to_int_or(15).clamp(5, 1440),
    }
}

fn calendar_from_json(o: &Object) -> CalendarEntry {
    CalendarEntry {
        id: o.value("id").to_qstring(),
        account: o.value("account").to_qstring(),
        url: o.value("url").to_qstring(),
        name: o.value("name").to_qstring(),
        color: o.value("color").to_qstring(),
        components: string_list(o.value("components")),
        read_only: o.value("readOnly").to_bool(),
        show_events: o.value("showEvents").to_bool_or(true),
        alarms: o.value("alarms").to_bool_or(true),
        sync_tasks: o.value("syncTasks").to_bool(),
        task_page: o.value("taskPage").to_qstring(),
        visible: o.value("visible").to_bool_or(true),
    }
}

fn subscription_from_json(o: &Object) -> Subscription {
    Subscription {
        id: o.value("id").to_qstring(),
        url: o.value("url").to_qstring(),
        name: o.value("name").to_qstring(),
        color: o.value("color").to_qstring(),
        visible: o.value("visible").to_bool_or(true),
        refresh_minutes: o.value("refresh").to_int_or(360).clamp(15, 10_080),
        alarms: o.value("alarms").to_bool_or(false),
    }
}

fn date_text(t: Option<Timestamp>) -> String {
    t.map_or_else(String::new, format_iso_ms)
}

fn date_from(v: &Value) -> Option<Timestamp> {
    let s = v.to_qstring();
    if s.is_empty() {
        return None;
    }
    parse_iso_ms(&s)
}

/// A subscription's cached copy.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FeedMeta {
    pub etag: String,
    pub last_modified: String,
    /// The last successful fetch (also a 304).
    pub fetched_at: Option<Timestamp>,
    /// The last attempt.
    pub attempted_at: Option<Timestamp>,
    /// `error_code_name()` of the last failure ("" none).
    pub error: String,
    /// Its technical message.
    pub error_text: String,
    /// The failure looks like the browser's CORS.
    pub cors: bool,
    pub bytes: i64,
    pub events: i32,
}

impl FeedMeta {
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("etag", self.etag.as_str());
        o.insert("lastModified", self.last_modified.as_str());
        o.insert("fetchedAt", date_text(self.fetched_at));
        o.insert("attemptedAt", date_text(self.attempted_at));
        o.insert("error", self.error.as_str());
        o.insert("errorText", self.error_text.as_str());
        o.insert("cors", self.cors);
        o.insert("bytes", self.bytes);
        o.insert("events", self.events);
        o
    }

    pub fn from_json(o: &Object) -> FeedMeta {
        FeedMeta {
            etag: o.value("etag").to_qstring(),
            last_modified: o.value("lastModified").to_qstring(),
            fetched_at: date_from(o.value("fetchedAt")),
            attempted_at: date_from(o.value("attemptedAt")),
            error: o.value("error").to_qstring(),
            error_text: o.value("errorText").to_qstring(),
            cors: o.value("cors").to_bool(),
            bytes: o.value("bytes").to_integer(),
            events: o.value("events").to_int(),
        }
    }
}

/// One member of a CalDAV calendar as last seen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Resource {
    pub etag: String,
    pub uid: String,
    /// "VTODO", "VEVENT", "" (anything else).
    pub kind: String,
    pub data: Vec<u8>,
}

/// A task synced between a line of the notes and a VTODO.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrackedTask {
    /// The resource on the server.
    pub path: String,
    /// The line's block id.
    pub block_id: String,
    /// The note it was last seen in.
    pub note: String,
    /// The line's fields after the last sync.
    pub local: TaskFields,
    /// The VTODO's fields after the last sync.
    pub remote: TaskFields,
}

/// What an [`EventChange`] does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventChangeKind {
    Create,
    #[default]
    Update,
    Delete,
}

/// An event created, changed or deleted in Brulion, waiting to reach the server.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventChange {
    pub kind: EventChangeKind,
    pub path: String,
    pub uid: String,
    /// The new resource (Create, Update).
    pub data: Vec<u8>,
    /// The ETag it was changed from (Update, Delete).
    pub if_match: String,
    /// When (the newer one wins a conflict).
    pub at: Option<Timestamp>,
}

fn kind_name(k: EventChangeKind) -> &'static str {
    match k {
        EventChangeKind::Create => "create",
        EventChangeKind::Update => "update",
        EventChangeKind::Delete => "delete",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalendarState {
    pub sync_token: String,
    pub ctag: String,
    /// By path.
    pub resources: BTreeMap<String, Resource>,
    /// By UID.
    pub tasks: BTreeMap<String, TrackedTask>,
    pub outbox: Vec<EventChange>,
    pub synced_at: Option<Timestamp>,
    /// The last run's failure code ("" none).
    pub error: String,
    pub error_text: String,
}

impl CalendarState {
    pub fn to_json(&self) -> Object {
        let mut res = Object::new();
        for (path, r) in &self.resources {
            let mut o = Object::new();
            o.insert("etag", r.etag.as_str());
            o.insert("uid", r.uid.as_str());
            o.insert("kind", r.kind.as_str());
            o.insert("data", from_utf8(&r.data));
            res.insert(path.as_str(), Value::Object(o));
        }
        let mut tasks = Object::new();
        for (uid, t) in &self.tasks {
            let mut o = Object::new();
            o.insert("path", t.path.as_str());
            o.insert("blockId", t.block_id.as_str());
            o.insert("note", t.note.as_str());
            o.insert("local", Value::Object(t.local.to_json()));
            o.insert("remote", Value::Object(t.remote.to_json()));
            tasks.insert(uid.as_str(), Value::Object(o));
        }
        let outbox: Vec<Value> = self
            .outbox
            .iter()
            .map(|c| {
                let mut o = Object::new();
                o.insert("kind", kind_name(c.kind));
                o.insert("path", c.path.as_str());
                o.insert("uid", c.uid.as_str());
                o.insert("data", from_utf8(&c.data));
                o.insert("ifMatch", c.if_match.as_str());
                o.insert("at", date_text(c.at));
                Value::Object(o)
            })
            .collect();
        let mut root = Object::new();
        root.insert("version", 1);
        root.insert("syncToken", self.sync_token.as_str());
        root.insert("ctag", self.ctag.as_str());
        root.insert("resources", Value::Object(res));
        root.insert("tasks", Value::Object(tasks));
        root.insert("outbox", Value::Array(outbox));
        root.insert("syncedAt", date_text(self.synced_at));
        root.insert("error", self.error.as_str());
        root.insert("errorText", self.error_text.as_str());
        root
    }

    pub fn from_json(o: &Object) -> CalendarState {
        let mut s = CalendarState {
            sync_token: o.value("syncToken").to_qstring(),
            ctag: o.value("ctag").to_qstring(),
            ..CalendarState::default()
        };
        let res = o.value("resources").to_object();
        for (key, value) in res.iter() {
            let r = value.to_object();
            s.resources.insert(
                key.as_str().to_owned(),
                Resource {
                    etag: r.value("etag").to_qstring(),
                    uid: r.value("uid").to_qstring(),
                    kind: r.value("kind").to_qstring(),
                    data: r.value("data").to_qstring().into_bytes(),
                },
            );
        }
        let tasks = o.value("tasks").to_object();
        for (key, value) in tasks.iter() {
            let r = value.to_object();
            s.tasks.insert(
                key.as_str().to_owned(),
                TrackedTask {
                    path: r.value("path").to_qstring(),
                    block_id: r.value("blockId").to_qstring(),
                    note: r.value("note").to_qstring(),
                    local: TaskFields::from_json(&r.value("local").to_object()),
                    remote: TaskFields::from_json(&r.value("remote").to_object()),
                },
            );
        }
        for v in o.value("outbox").to_array() {
            let c = v.to_object();
            let kind = c.value("kind").to_qstring();
            let change = EventChange {
                kind: match kind.as_str() {
                    "create" => EventChangeKind::Create,
                    "delete" => EventChangeKind::Delete,
                    _ => EventChangeKind::Update,
                },
                path: c.value("path").to_qstring(),
                uid: c.value("uid").to_qstring(),
                data: c.value("data").to_qstring().into_bytes(),
                if_match: c.value("ifMatch").to_qstring(),
                at: date_from(c.value("at")),
            };
            if !change.path.is_empty() {
                s.outbox.push(change);
            }
        }
        s.synced_at = date_from(o.value("syncedAt"));
        s.error = o.value("error").to_qstring();
        s.error_text = o.value("errorText").to_qstring();
        s
    }
}

/// What a line of the log is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogKind {
    /// A subscription fetched (or unchanged).
    Refreshed,
    /// A CalDAV calendar synced: counts in the entry.
    #[default]
    Synced,
    /// A task or event changed on both sides.
    Conflict,
    /// Deletions held back or done.
    Deleted,
    Error,
}

/// One line of the calendars' log (the sync center).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LogEntry {
    pub at: Option<Timestamp>,
    pub kind: LogKind,
    /// Its id.
    pub calendar: String,
    /// Its name then.
    pub name: String,
    /// Error code, conflict policy ("newer", "both").
    pub code: String,
    /// Technical detail (English) or the task's summary.
    pub text: String,
    pub downloaded: i32,
    pub uploaded: i32,
    pub deleted: i32,
}

fn log_kind_name(k: LogKind) -> &'static str {
    match k {
        LogKind::Refreshed => "refreshed",
        LogKind::Synced => "synced",
        LogKind::Conflict => "conflict",
        LogKind::Deleted => "deleted",
        LogKind::Error => "error",
    }
}

impl LogEntry {
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("at", date_text(self.at));
        o.insert("kind", log_kind_name(self.kind));
        o.insert("calendar", self.calendar.as_str());
        o.insert("name", self.name.as_str());
        o.insert("code", self.code.as_str());
        o.insert("text", self.text.as_str());
        o.insert("down", self.downloaded);
        o.insert("up", self.uploaded);
        o.insert("deleted", self.deleted);
        o
    }

    pub fn from_json(o: &Object) -> LogEntry {
        let kind = o.value("kind").to_qstring();
        LogEntry {
            at: date_from(o.value("at")),
            kind: match kind.as_str() {
                "refreshed" => LogKind::Refreshed,
                "conflict" => LogKind::Conflict,
                "deleted" => LogKind::Deleted,
                "error" => LogKind::Error,
                _ => LogKind::Synced,
            },
            calendar: o.value("calendar").to_qstring(),
            name: o.value("name").to_qstring(),
            code: o.value("code").to_qstring(),
            text: o.value("text").to_qstring(),
            downloaded: o.value("down").to_int(),
            uploaded: o.value("up").to_int(),
            deleted: o.value("deleted").to_int(),
        }
    }
}

/// File names hold only safe characters (ids are ours, but a config from a broken file is not).
fn safe_name(id: &str) -> String {
    let out: String = id
        .chars()
        .filter(|&c| is_letter_or_number(c) || c == '-' || c == '_')
        .collect();
    left(&out, 64).to_owned()
}

/// The calendars' state on the device.
pub struct CalendarStore {
    folder: String,
    files: Rc<dyn CalendarFiles>,
    settings: CalendarSettings,
    /// Memory only (no folder) and the read cache.
    states: RefCell<HashMap<String, CalendarState>>,
    /// Memory only.
    feeds: HashMap<String, Vec<u8>>,
    /// Memory only.
    metas: HashMap<String, FeedMeta>,
    log: Vec<LogEntry>,
}

impl std::fmt::Debug for CalendarStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalendarStore")
            .field("folder", &self.folder)
            .finish_non_exhaustive()
    }
}

impl CalendarStore {
    pub const MAX_LOG_ENTRIES: usize = 200;

    /// `folder`: `<device state>/calendars` ("" = nothing kept: memory only).
    pub fn new(folder: &str, files: Rc<dyn CalendarFiles>) -> CalendarStore {
        let mut store = CalendarStore {
            folder: folder.to_owned(),
            files,
            settings: CalendarSettings::default(),
            states: RefCell::new(HashMap::new()),
            feeds: HashMap::new(),
            metas: HashMap::new(),
            log: Vec::new(),
        };
        store.reload();
        store
    }

    /// Memory only.
    pub fn in_memory() -> CalendarStore {
        CalendarStore::new("", Rc::new(crate::files::MemFiles::new()))
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn files(&self) -> &Rc<dyn CalendarFiles> {
        &self.files
    }

    /// Read everything from the files again (another process — Android's background check — may
    /// have synced meanwhile).
    pub fn reload(&mut self) {
        if self.folder.is_empty() {
            return;
        }
        self.states.borrow_mut().clear();
        self.settings = CalendarSettings::from_json(&self.read_object("calendars.json"));
        self.log = self
            .read_value("log.json")
            .to_array()
            .iter()
            .map(|v| LogEntry::from_json(&v.to_object()))
            .collect();
    }

    pub fn settings(&self) -> CalendarSettings {
        self.settings.clone()
    }

    pub fn save_settings(&mut self, settings: &CalendarSettings) -> bool {
        self.settings = settings.clone();
        self.write(
            "calendars.json",
            to_json(&Value::Object(settings.to_json()), JsonFormat::Indented).as_bytes(),
        )
    }

    pub fn feed_data(&self, id: &str) -> Vec<u8> {
        if self.folder.is_empty() {
            return self.feeds.get(id).cloned().unwrap_or_default();
        }
        self.read(&format!("{}.ics", safe_name(id)))
    }

    pub fn feed_meta(&self, id: &str) -> FeedMeta {
        if self.folder.is_empty() {
            return self.metas.get(id).cloned().unwrap_or_default();
        }
        FeedMeta::from_json(&self.read_object(&format!("{}.meta.json", safe_name(id))))
    }

    pub fn save_feed(&mut self, id: &str, data: Option<&[u8]>, meta: &FeedMeta) -> bool {
        if self.folder.is_empty() {
            if let Some(data) = data {
                self.feeds.insert(id.to_owned(), data.to_vec());
            }
            self.metas.insert(id.to_owned(), meta.clone());
            return true;
        }
        let mut ok = true;
        if let Some(data) = data {
            ok = self.write(&format!("{}.ics", safe_name(id)), data);
        }
        self.write(
            &format!("{}.meta.json", safe_name(id)),
            to_json(&Value::Object(meta.to_json()), JsonFormat::Compact).as_bytes(),
        ) && ok
    }

    pub fn state(&self, calendar_id: &str) -> CalendarState {
        if let Some(s) = self.states.borrow().get(calendar_id) {
            return s.clone();
        }
        let mut s = CalendarState::default();
        if !self.folder.is_empty() {
            s = CalendarState::from_json(
                &self.read_object(&format!("{}.state.json", safe_name(calendar_id))),
            );
        }
        self.states
            .borrow_mut()
            .insert(calendar_id.to_owned(), s.clone());
        s
    }

    pub fn save_state(&mut self, calendar_id: &str, state: &CalendarState) -> bool {
        self.states
            .borrow_mut()
            .insert(calendar_id.to_owned(), state.clone());
        self.write(
            &format!("{}.state.json", safe_name(calendar_id)),
            to_json(&Value::Object(state.to_json()), JsonFormat::Compact).as_bytes(),
        )
    }

    /// Everything of a subscription or calendar removed (its cache, its state).
    pub fn forget(&mut self, id: &str) {
        self.states.borrow_mut().remove(id);
        self.feeds.remove(id);
        self.metas.remove(id);
        if self.folder.is_empty() {
            return;
        }
        let name = safe_name(id);
        self.files.remove(&self.path(&format!("{name}.ics")));
        self.files.remove(&self.path(&format!("{name}.meta.json")));
        self.files.remove(&self.path(&format!("{name}.state.json")));
    }

    pub fn log(&self) -> Vec<LogEntry> {
        self.log.clone()
    }

    pub fn append(&mut self, entry: LogEntry) {
        self.log.push(entry);
        while self.log.len() > Self::MAX_LOG_ENTRIES {
            self.log.remove(0);
        }
        let list: Vec<Value> = self
            .log
            .iter()
            .map(|e| Value::Object(e.to_json()))
            .collect();
        self.write(
            "log.json",
            to_json(&Value::Array(list), JsonFormat::Compact).as_bytes(),
        );
    }

    pub fn clear_log(&mut self) {
        self.log.clear();
        self.write("log.json", b"[]");
    }

    /// A new id ("s-…" for subscriptions, "a-…" accounts, "c-…" calendars).
    pub fn new_id(kind: char) -> String {
        format!("{kind}-{}", random_id(10))
    }

    fn path(&self, name: &str) -> String {
        format!("{}/{name}", self.folder)
    }

    fn write(&self, name: &str, data: &[u8]) -> bool {
        if self.folder.is_empty() {
            return true;
        }
        if !self.files.make_private_folder(&self.folder) {
            return false;
        }
        self.files.write_private(&self.path(name), data)
    }

    fn read(&self, name: &str) -> Vec<u8> {
        if self.folder.is_empty() {
            return Vec::new();
        }
        self.files.read(&self.path(name)).unwrap_or_default()
    }

    fn read_value(&self, name: &str) -> Value {
        parse(&self.read(name)).unwrap_or_default()
    }

    fn read_object(&self, name: &str) -> Object {
        self.read_value(name).to_object()
    }
}
