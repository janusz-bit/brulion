//! Notification center (`src/app/shell/notificationcenter.{h,cpp}`, docs/UI.md "Notifications"):
//! every notification of the open notebook — a reminder that rang, the AI chat's answers,
//! failures and questions, an AI agent's, an extension's or a script's own, an extension's timer —
//! kept on this device for the notebook (`LocalStore` `"notify/log"`, never in the notebook),
//! newest first, at most [`MAX_ENTRIES`] and none older than [`MAX_AGE_DAYS`].
//!
//! One that came while the app was in front counts as seen; the others are unread until the user
//! opens them, opens what they point to, or marks them all read.
//!
//! Also the single gate for notifications the app does not make itself ([`NotificationCenter::post`]):
//! checked against per-kind settings ([`NotificationCenter::set_allowed`]) and [`MAX_PER_HOUR`] of
//! one source, titled with who sends them, cleaned and cut, then emitted via
//! [`NotificationEvent::Shown`] and persisted in the log.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use brulion_host::Clock;
use brulion_qt::{date_time_from_iso, eq_ignoring_case, left};
use brulion_qtjson::{Object, Value};
use brulion_tr::tr;
use brulion_util::strings::{cut_length, utf16_len};
use brulion_util::unicode::to_lower;
use brulion_vault::LocalStore;
use jiff::Span;
use jiff::civil::{Date, DateTime};
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

/// Device state key of the notification log.
pub const LOG_KEY: &str = "notify/log";
/// How many entries are kept at most.
pub const MAX_ENTRIES: usize = 200;
/// Maximum age of kept entries, in days.
pub const MAX_AGE_DAYS: i64 = 30;
/// How many notifications one source (a conversation, an extension, the scripts) may post an hour.
pub const MAX_PER_HOUR: usize = 10;
/// Longest title of a posted notification (UTF-16 code units).
pub const MAX_TITLE: usize = 80;
/// Longest body text of a posted notification (UTF-16 code units).
pub const MAX_TEXT: usize = 1000;

const HOUR_MS: i64 = 3_600_000;

/// What sent a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotificationKind {
    Reminder,
    Chat,
    Agent,
    Extension,
    Script,
    Timer,
}

impl NotificationKind {
    /// Wire / storage name (`"reminder"`, `"chat"`, `"agent"`, `"extension"`, `"script"`, `"timer"`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Reminder => "reminder",
            Self::Chat => "chat",
            Self::Agent => "agent",
            Self::Extension => "extension",
            Self::Script => "script",
            Self::Timer => "timer",
        }
    }

    /// Parse a wire / storage name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "reminder" => Some(Self::Reminder),
            "chat" => Some(Self::Chat),
            "agent" => Some(Self::Agent),
            "extension" => Some(Self::Extension),
            "script" => Some(Self::Script),
            "timer" => Some(Self::Timer),
            _ => None,
        }
    }
}

/// A notification someone else (an agent, an extension, or a script) sends to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationPost {
    pub kind: NotificationKind,
    /// Whose hourly count it takes (a conversation's path, an extension's id; `""` for scripts).
    pub key: String,
    /// Who sends it, said in its title (`"Claude Code"`, an extension's name, a script's).
    pub who: String,
    pub title: String,
    pub text: String,
    /// What a click opens (`""` opens the app).
    pub open: String,
}

impl Default for NotificationPost {
    fn default() -> Self {
        Self {
            kind: NotificationKind::Agent,
            key: String::new(),
            who: String::new(),
            title: String::new(),
            text: String::new(),
            open: String::new(),
        }
    }
}

/// Result of [`NotificationCenter::post`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostResult {
    /// Posted and recorded.
    Shown,
    /// Refused: `reason` is `"off"`, `"empty"`, or `"limit"`. When `"limit"`, `retry_ms` is the
    /// milliseconds until the next post is allowed (at least 1000).
    Refused {
        reason: String,
        retry_ms: Option<i64>,
    },
}

impl PostResult {
    /// Empty string when shown, else `"off"` / `"empty"` / `"limit"` (matching C++ `post()`).
    pub fn error_code(&self) -> &str {
        match self {
            Self::Shown => "",
            Self::Refused { reason, .. } => reason.as_str(),
        }
    }

    pub fn retry_ms(&self) -> Option<i64> {
        match self {
            Self::Shown => None,
            Self::Refused { retry_ms, .. } => *retry_ms,
        }
    }
}

/// An entry formatted for the UI list (`NotificationCenter::entries`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationEntryView {
    pub entry_id: i32,
    pub kind: String,
    pub source: String,
    pub title: String,
    pub text: String,
    pub open: String,
    pub read: bool,
    /// `"yyyy-MM-ddTHH:mm"`.
    pub at: String,
    /// `"HH:mm"`.
    pub time: String,
    /// `"yyyy-MM-dd"`.
    pub day: String,
    /// `"today"`, `"yesterday"`, or `"yyyy-MM-dd"`.
    pub section: String,
}

/// Signals emitted by [`NotificationCenter`] (drained with [`NotificationCenter::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationEvent {
    /// Entries, unread count, or revision changed.
    Changed,
    /// A posted notification should be shown as a system notification or in-app toast.
    Shown {
        kind: String,
        open: String,
        title: String,
        text: String,
        in_app: bool,
    },
}

#[derive(Debug, Clone)]
struct Entry {
    id: i32,
    kind: NotificationKind,
    source: String,
    title: String,
    text: String,
    open: String,
    at: DateTime,
    read: bool,
}

fn format_iso_seconds(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second(),
    )
}

fn format_iso_minutes(dt: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
    )
}

fn format_hh_mm(dt: DateTime) -> String {
    format!("{:02}:{:02}", dt.hour(), dt.minute())
}

fn format_day(day: Date) -> String {
    format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day())
}

fn parse_stored_datetime(text: &str) -> Option<DateTime> {
    let t = date_time_from_iso(text)?;
    let year = i16::try_from(t.year).ok()?;
    DateTime::new(
        year,
        t.month as i8,
        t.day as i8,
        t.hour as i8,
        t.minute as i8,
        t.second as i8,
        i32::from(t.msec) * 1_000_000,
    )
    .ok()
}

/// In-memory + `LocalStore`-backed notification log and posting gate.
pub struct NotificationCenter {
    clock: Arc<dyn Clock>,
    app_active: Option<Box<dyn Fn() -> bool>>,
    store: Option<Rc<RefCell<LocalStore>>>,
    entries: Vec<Entry>,
    next_id: i32,
    unread: usize,
    revision: i32,
    agents: bool,
    extensions: bool,
    posted: HashMap<String, Vec<i64>>,
    events: Vec<NotificationEvent>,
}

impl fmt::Debug for NotificationCenter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NotificationCenter")
            .field("count", &self.entries.len())
            .field("unread", &self.unread)
            .field("revision", &self.revision)
            .field("agents", &self.agents)
            .field("extensions", &self.extensions)
            .finish_non_exhaustive()
    }
}

impl NotificationCenter {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            app_active: None,
            store: None,
            entries: Vec::new(),
            next_id: 1,
            unread: 0,
            revision: 0,
            agents: true,
            extensions: true,
            posted: HashMap::new(),
            events: Vec::new(),
        }
    }

    /// Wire name of `kind`.
    pub const fn kind_name(kind: NotificationKind) -> &'static str {
        kind.name()
    }

    /// Drain queued events in the order they occurred.
    pub fn take_events(&mut self) -> Vec<NotificationEvent> {
        std::mem::take(&mut self.events)
    }

    /// Attach the notebook's device state store (`None` detaches; nothing is kept).
    pub fn attach(&mut self, store: Option<Rc<RefCell<LocalStore>>>) {
        self.store = store;
        self.entries.clear();
        self.posted.clear();
        self.load();
        self.recount();
    }

    /// Detach the current store and clear the in-memory log.
    pub fn detach(&mut self) {
        self.attach(None);
    }

    /// Set the predicate reporting whether the app window is currently active/foreground.
    pub fn set_app_active(&mut self, active: impl Fn() -> bool + 'static) {
        self.app_active = Some(Box::new(active));
    }

    /// Whether the app is currently active (defaults to `false` when no predicate is installed).
    pub fn app_active(&self) -> bool {
        self.app_active.as_ref().is_some_and(|f| f())
    }

    /// Whether posts of `kind` (`Agent` or `Extension`) may show; scripts and app-owned kinds are
    /// always allowed.
    pub fn set_allowed(&mut self, kind: NotificationKind, allowed: bool) {
        match kind {
            NotificationKind::Agent => self.agents = allowed,
            NotificationKind::Extension => self.extensions = allowed,
            _ => {}
        }
    }

    pub fn allowed(&self, kind: NotificationKind) -> bool {
        match kind {
            NotificationKind::Agent => self.agents,
            NotificationKind::Extension => self.extensions,
            _ => true,
        }
    }

    /// Clean `text` by dropping control characters (except `\n` and `\t`), trimming outer
    /// whitespace, collapsing runs of 3+ newlines into `\n\n`, and cutting to at most `max`
    /// UTF-16 code units (never splitting a surrogate pair; appending `…` when cut).
    pub fn clean(text: &str, max: usize) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if c == '\n' || c == '\t' || c.general_category() != GeneralCategory::Control {
                out.push(c);
            }
        }
        let mut out = out.trim().to_owned();
        while out.contains("\n\n\n") {
            out = out.replace("\n\n\n", "\n\n");
        }
        if utf16_len(&out) <= max {
            return out;
        }
        if max == 0 {
            return String::new();
        }
        let cut = out[..cut_length(&out, max - 1)].trim();
        format!("{cut}…")
    }

    /// Record a notification the app showed by itself (a reminder, a chat answer, a timer).
    /// Returns its assigned entry id.
    pub fn record(
        &mut self,
        kind: NotificationKind,
        source: &str,
        title: &str,
        text: &str,
        open: &str,
    ) -> i32 {
        let entry = Entry {
            id: 0,
            kind,
            source: source.to_owned(),
            title: Self::clean(title, 200).replace('\n', " "),
            text: Self::clean(text, 4000),
            open: open.to_owned(),
            at: self.clock.now_local(),
            read: self.app_active(),
        };
        self.add(entry)
    }

    /// Validate, rate-limit, record, and emit [`NotificationEvent::Shown`] for an external post.
    pub fn post(&mut self, post: &NotificationPost) -> PostResult {
        if !self.allowed(post.kind) {
            return PostResult::Refused {
                reason: "off".to_owned(),
                retry_ms: None,
            };
        }
        let body = Self::clean(&post.text, MAX_TEXT);
        if body.is_empty() {
            return PostResult::Refused {
                reason: "empty".to_owned(),
                retry_ms: None,
            };
        }
        let now_ms = self.clock.now_utc_ms();
        let bucket = format!("{}:{}", post.kind.name(), to_lower(&post.key));
        let times = self.posted.entry(bucket).or_default();
        times.retain(|&at| now_ms - at < HOUR_MS && at <= now_ms);
        if times.len() >= MAX_PER_HOUR {
            let retry_ms = (times[0] + HOUR_MS - now_ms).max(1000);
            return PostResult::Refused {
                reason: "limit".to_owned(),
                retry_ms: Some(retry_ms),
            };
        }
        times.push(now_ms);

        let heading = Self::clean(&post.title, MAX_TITLE).replace('\n', " ");
        let who = Self::clean(&post.who, MAX_TITLE).replace('\n', " ");
        let title = if !who.is_empty() {
            if heading.is_empty() {
                who.clone()
            } else {
                tr!(
                    "brulion::shell::NotificationCenter",
                    "%1: %2",
                    disambiguation = "a notification's title: who sends it, its title",
                    who,
                    heading
                )
            }
        } else if heading.is_empty() {
            "Brulion".to_owned()
        } else {
            heading
        };

        let in_app = self.app_active();
        let entry = Entry {
            id: 0,
            kind: post.kind,
            source: who,
            title: title.clone(),
            text: body.clone(),
            open: post.open.clone(),
            at: self.clock.now_local(),
            read: in_app,
        };
        self.add(entry);
        self.events.push(NotificationEvent::Shown {
            kind: post.kind.name().to_owned(),
            open: post.open.clone(),
            title,
            text: body,
            in_app,
        });
        PostResult::Shown
    }

    pub fn unread(&self) -> usize {
        self.unread
    }

    pub fn revision(&self) -> i32 {
        self.revision
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    /// Entries newest first, optionally filtered to unread only.
    pub fn entries(&self, unread_only: bool) -> Vec<NotificationEntryView> {
        let today = self.clock.now_local().date();
        let yesterday = today.yesterday().ok();
        let mut out = Vec::new();
        for e in &self.entries {
            if unread_only && e.read {
                continue;
            }
            let day = e.at.date();
            let section = if day == today {
                "today".to_owned()
            } else if Some(day) == yesterday {
                "yesterday".to_owned()
            } else {
                format_day(day)
            };
            out.push(NotificationEntryView {
                entry_id: e.id,
                kind: e.kind.name().to_owned(),
                source: e.source.clone(),
                title: e.title.clone(),
                text: e.text.clone(),
                open: e.open.clone(),
                read: e.read,
                at: format_iso_minutes(e.at),
                time: format_hh_mm(e.at),
                day: format_day(day),
                section,
            });
        }
        out
    }

    pub fn mark_read(&mut self, id: i32) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id && !e.read) {
            entry.read = true;
            self.save();
            self.recount();
        }
    }

    pub fn mark_all_read(&mut self) {
        let mut any = false;
        for entry in &mut self.entries {
            if !entry.read {
                entry.read = true;
                any = true;
            }
        }
        if any {
            self.save();
            self.recount();
        }
    }

    /// Mark read every entry whose `open` target matches `open` (case-insensitively).
    pub fn mark_opened(&mut self, open: &str) {
        if open.is_empty() {
            return;
        }
        let mut any = false;
        for entry in &mut self.entries {
            if !entry.read && eq_ignoring_case(&entry.open, open) {
                entry.read = true;
                any = true;
            }
        }
        if any {
            self.save();
            self.recount();
        }
    }

    pub fn remove(&mut self, id: i32) {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        if self.entries.len() != before {
            self.save();
            self.recount();
        }
    }

    pub fn clear(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        self.entries.clear();
        self.save();
        self.recount();
    }

    fn add(&mut self, mut entry: Entry) -> i32 {
        let id = self.next_id;
        self.next_id += 1;
        entry.id = id;
        entry.at = self.clock.now_local();
        self.entries.insert(0, entry);
        self.prune();
        self.save();
        self.recount();
        id
    }

    fn prune(&mut self) {
        let now = self.clock.now_local();
        let oldest = now
            .date()
            .checked_sub(Span::new().days(MAX_AGE_DAYS))
            .map_or(now, |d| d.to_datetime(now.time()));
        self.entries.retain(|e| e.at >= oldest);
        if self.entries.len() > MAX_ENTRIES {
            self.entries.truncate(MAX_ENTRIES);
        }
    }

    fn recount(&mut self) {
        self.unread = self.entries.iter().filter(|e| !e.read).count();
        self.revision += 1;
        self.events.push(NotificationEvent::Changed);
    }

    fn load(&mut self) {
        let raw = match &self.store {
            Some(store) => store.borrow().get(LOG_KEY),
            None => return,
        };
        let Some(items) = raw.as_array() else {
            return;
        };
        for v in items {
            let Some(o) = v.as_object() else {
                continue;
            };
            let Some(kind) = NotificationKind::from_name(&o.value("kind").to_qstring()) else {
                continue;
            };
            let Some(at) = parse_stored_datetime(&o.value("at").to_qstring()) else {
                continue;
            };
            let id = self.next_id;
            self.next_id += 1;
            let source = left(&o.value("source").to_qstring(), MAX_TITLE).to_owned();
            let title = left(&o.value("title").to_qstring(), 200).to_owned();
            let text = left(&o.value("text").to_qstring(), 4000).to_owned();
            let open = o.value("open").to_qstring();
            let read = o.value("read").to_bool();
            self.entries.push(Entry {
                id,
                kind,
                source,
                title,
                text,
                open,
                at,
                read,
            });
        }
        self.entries.sort_by_key(|e| std::cmp::Reverse(e.at));
        self.prune();
    }

    fn save(&self) {
        let Some(store) = &self.store else {
            return;
        };
        let mut all = Vec::with_capacity(self.entries.len());
        for e in &self.entries {
            let mut o = Object::new();
            o.insert("kind", e.kind.name());
            o.insert("title", e.title.clone());
            o.insert("text", e.text.clone());
            o.insert("at", format_iso_seconds(e.at));
            if !e.source.is_empty() {
                o.insert("source", e.source.clone());
            }
            if !e.open.is_empty() {
                o.insert("open", e.open.clone());
            }
            if e.read {
                o.insert("read", true);
            }
            all.push(Value::Object(o));
        }
        let value = if all.is_empty() {
            Value::Undefined
        } else {
            Value::Array(all)
        };
        store.borrow_mut().set(LOG_KEY, value);
    }
}
