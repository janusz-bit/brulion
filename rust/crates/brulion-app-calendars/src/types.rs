//! Plain data types, JSON codecs, and events of [`crate::WorkspaceCalendars`]
//! (`src/app/shell/workspacecalendars.h`).

use brulion_caldav::store::ConflictPolicy;
use brulion_log::Level;
use brulion_qtjson::{Object, Value};

/// Unit separator (U+001F) joining `calendarId`, `uid`, and `instance` in an event key.
pub const KEY_SEP: char = '\u{1f}';

/// Colours offered to new calendars (the first one not taken; `WorkspaceCalendars::palette`).
pub const PALETTE: [&str; 10] = [
    "#1e88e5", "#43a047", "#e53935", "#fb8c00", "#8e24aa", "#00897b", "#6d4c41", "#3949ab",
    "#d81b60", "#546e7a",
];

/// Overall status of [`crate::WorkspaceCalendars`] (`WorkspaceCalendars::state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CalendarsState {
    #[default]
    Disabled,
    Idle,
    Syncing,
    Error,
    Offline,
}

impl CalendarsState {
    /// Stable QML/JSON name: `"disabled"`, `"idle"`, `"syncing"`, `"error"`, `"offline"`.
    pub fn as_str(self) -> &'static str {
        match self {
            CalendarsState::Disabled => "disabled",
            CalendarsState::Idle => "idle",
            CalendarsState::Syncing => "syncing",
            CalendarsState::Error => "error",
            CalendarsState::Offline => "offline",
        }
    }
}

/// Kind of calendar row (`"subscription"` or `"caldav"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CalendarKind {
    #[default]
    Subscription,
    CalDav,
}

impl CalendarKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CalendarKind::Subscription => "subscription",
            CalendarKind::CalDav => "caldav",
        }
    }
}

/// One row of `calendars()`, `subscriptions()`, or `AccountRow::calendars`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalendarRow {
    pub id: String,
    pub kind: CalendarKind,
    pub name: String,
    pub color: String,
    pub visible: bool,
    pub read_only: bool,
    pub events: bool,
    pub alarms: bool,
    pub tasks: bool,
    pub holds_events: bool,
    pub holds_tasks: bool,
    pub task_page: String,
    pub account: String,
    pub url: String,
    pub error: String,
    pub error_text: String,
    pub status_text: String,
    pub cors: bool,
    pub refresh_minutes: i32,
    pub event_count: i32,
    pub task_count: i32,
    pub outbox: i32,
}

impl CalendarRow {
    /// Serializes to the QML/JSON row shape used by `WorkspaceCalendars`.
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("id", self.id.as_str());
        o.insert("kind", self.kind.as_str());
        o.insert("name", self.name.as_str());
        o.insert("color", self.color.as_str());
        o.insert("visible", self.visible);
        o.insert("readOnly", self.read_only);
        o.insert("events", self.events);
        o.insert("alarms", self.alarms);
        o.insert("tasks", self.tasks);
        o.insert("taskPage", self.task_page.as_str());
        o.insert("account", self.account.as_str());
        o.insert("url", self.url.as_str());
        o.insert("error", self.error.as_str());
        o.insert("errorText", self.error_text.as_str());
        o.insert("statusText", self.status_text.as_str());
        o.insert("cors", self.cors);
        o.insert("refreshMinutes", self.refresh_minutes);
        o.insert("eventCount", self.event_count);
        if self.kind == CalendarKind::CalDav {
            o.insert("holdsEvents", self.holds_events);
            o.insert("holdsTasks", self.holds_tasks);
            o.insert("taskCount", self.task_count);
            o.insert("outbox", self.outbox);
        }
        o
    }
}

/// One row of `accounts()`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AccountRow {
    pub id: String,
    pub name: String,
    pub server: String,
    pub user: String,
    /// `"newer"` or `"both"`.
    pub conflicts: String,
    pub interval_minutes: i32,
    pub has_password: bool,
    pub calendars: Vec<CalendarRow>,
}

impl AccountRow {
    pub fn to_json(&self) -> Object {
        let cals: Vec<Value> = self
            .calendars
            .iter()
            .map(|c| Value::Object(c.to_json()))
            .collect();
        let mut o = Object::new();
        o.insert("id", self.id.as_str());
        o.insert("name", self.name.as_str());
        o.insert("server", self.server.as_str());
        o.insert("user", self.user.as_str());
        o.insert("conflicts", self.conflicts.as_str());
        o.insert("intervalMinutes", self.interval_minutes);
        o.insert("hasPassword", self.has_password);
        o.insert("calendars", Value::Array(cals));
        o
    }
}

/// One row of `writable_calendars()`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WritableCalendarRow {
    pub id: String,
    pub name: String,
    pub color: String,
}

impl WritableCalendarRow {
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("id", self.id.as_str());
        o.insert("name", self.name.as_str());
        o.insert("color", self.color.as_str());
        o
    }
}

/// One calendar returned by `discover()` in [`CalendarsEvent::Discovered`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscoveredCalendarRow {
    pub url: String,
    pub name: String,
    pub color: String,
    pub events: bool,
    pub tasks: bool,
    pub read_only: bool,
    pub components: Vec<String>,
    pub task_page: String,
}

impl DiscoveredCalendarRow {
    pub fn to_json(&self) -> Object {
        let comps: Vec<Value> = self
            .components
            .iter()
            .map(|c| Value::from(c.as_str()))
            .collect();
        let mut o = Object::new();
        o.insert("url", self.url.as_str());
        o.insert("name", self.name.as_str());
        o.insert("color", self.color.as_str());
        o.insert("events", self.events);
        o.insert("tasks", self.tasks);
        o.insert("readOnly", self.read_only);
        o.insert("components", Value::Array(comps));
        o.insert("taskPage", self.task_page.as_str());
        o
    }
}

/// One row of `log()`, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LogRow {
    /// ISO-8601 UTC timestamp (`yyyy-MM-ddTHH:mm:ssZ`), or `""` when invalid.
    pub when: String,
    /// Human-formatted local time in the UI language.
    pub when_text: String,
    /// `"refreshed"`, `"synced"`, `"conflict"`, `"deleted"`, `"error"`.
    pub kind: String,
    /// `"success"`, `"warning"`, `"danger"`.
    pub tone: String,
    pub name: String,
    pub text: String,
    /// Technical error detail (non-empty only for `"error"` entries).
    pub detail: String,
}

impl LogRow {
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("when", self.when.as_str());
        o.insert("whenText", self.when_text.as_str());
        o.insert("kind", self.kind.as_str());
        o.insert("tone", self.tone.as_str());
        o.insert("name", self.name.as_str());
        o.insert("text", self.text.as_str());
        o.insert("detail", self.detail.as_str());
        o
    }
}

/// One attendee entry in [`EventDetails::attendees`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AttendeeDetail {
    pub name: String,
    pub address: String,
    /// `"needs-action"`, `"accepted"`, `"declined"`, `"tentative"`, `"delegated"`.
    pub answer: String,
    pub role: String,
    pub me: bool,
}

impl AttendeeDetail {
    pub fn to_json(&self) -> Object {
        let mut o = Object::new();
        o.insert("name", self.name.as_str());
        o.insert("address", self.address.as_str());
        o.insert("answer", self.answer.as_str());
        o.insert("role", self.role.as_str());
        o.insert("me", self.me);
        o
    }
}

/// Full details of one event occurrence (`WorkspaceCalendars::eventDetails`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventDetails {
    pub key: String,
    pub calendar_id: String,
    pub calendar_name: String,
    pub color: String,
    pub title: String,
    pub location: String,
    pub description: String,
    pub url: String,
    pub start_date: String,
    pub start_time: String,
    pub end_date: String,
    pub end_time: String,
    pub all_day: bool,
    pub recurring: bool,
    pub rule: String,
    pub rule_text: String,
    pub read_only: bool,
    pub can_edit: bool,
    pub when_text: String,
    pub reminder_minutes: i32,
    pub instance: String,
    pub organizer: String,
    pub attendees: Vec<AttendeeDetail>,
    pub my_answer: String,
    pub can_answer: bool,
    pub answer_reaches_organizer: bool,
    pub invitees: String,
    pub can_invite: bool,
}

impl Default for EventDetails {
    fn default() -> Self {
        Self {
            key: String::new(),
            calendar_id: String::new(),
            calendar_name: String::new(),
            color: String::new(),
            title: String::new(),
            location: String::new(),
            description: String::new(),
            url: String::new(),
            start_date: String::new(),
            start_time: String::new(),
            end_date: String::new(),
            end_time: String::new(),
            all_day: false,
            recurring: false,
            rule: String::new(),
            rule_text: String::new(),
            read_only: true,
            can_edit: false,
            when_text: String::new(),
            reminder_minutes: -1,
            instance: String::new(),
            organizer: String::new(),
            attendees: Vec::new(),
            my_answer: String::new(),
            can_answer: false,
            answer_reaches_organizer: false,
            invitees: String::new(),
            can_invite: false,
        }
    }
}

impl EventDetails {
    /// Builds an [`EventSaveInput`] pre-filled with this occurrence's fields (mirrors cloning the
    /// `eventDetails()` map in QML before mutating edited fields).
    pub fn to_save_input(&self) -> EventSaveInput {
        EventSaveInput {
            key: self.key.clone(),
            calendar_id: self.calendar_id.clone(),
            title: self.title.clone(),
            location: self.location.clone(),
            description: self.description.clone(),
            start_date: self.start_date.clone(),
            start_time: self.start_time.clone(),
            end_date: self.end_date.clone(),
            end_time: self.end_time.clone(),
            all_day: self.all_day,
            rule: self.rule.clone(),
            reminder_minutes: self.reminder_minutes,
            scope: EventScope::All,
            invite: None,
            invitees: self.invitees.clone(),
        }
    }

    pub fn to_json(&self) -> Object {
        let people: Vec<Value> = self
            .attendees
            .iter()
            .map(|a| Value::Object(a.to_json()))
            .collect();
        let mut o = Object::new();
        o.insert("key", self.key.as_str());
        o.insert("calendarId", self.calendar_id.as_str());
        o.insert("calendarName", self.calendar_name.as_str());
        o.insert("color", self.color.as_str());
        o.insert("title", self.title.as_str());
        o.insert("location", self.location.as_str());
        o.insert("description", self.description.as_str());
        o.insert("url", self.url.as_str());
        o.insert("startDate", self.start_date.as_str());
        o.insert("startTime", self.start_time.as_str());
        o.insert("endDate", self.end_date.as_str());
        o.insert("endTime", self.end_time.as_str());
        o.insert("allDay", self.all_day);
        o.insert("recurring", self.recurring);
        o.insert("rule", self.rule.as_str());
        o.insert("ruleText", self.rule_text.as_str());
        o.insert("readOnly", self.read_only);
        o.insert("canEdit", self.can_edit);
        o.insert("whenText", self.when_text.as_str());
        o.insert("reminderMinutes", self.reminder_minutes);
        o.insert("instance", self.instance.as_str());
        o.insert("organizer", self.organizer.as_str());
        o.insert("attendees", Value::Array(people));
        o.insert("myAnswer", self.my_answer.as_str());
        o.insert("canAnswer", self.can_answer);
        o.insert("answerReachesOrganizer", self.answer_reaches_organizer);
        o.insert("invitees", self.invitees.as_str());
        o.insert("canInvite", self.can_invite);
        o
    }
}

/// Which occurrences of a recurring event an edit applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EventScope {
    #[default]
    All,
    This,
}

impl EventScope {
    pub fn parse(text: &str) -> Self {
        if text == "this" {
            EventScope::This
        } else {
            EventScope::All
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            EventScope::All => "all",
            EventScope::This => "this",
        }
    }
}

/// Partial update for `update_subscription()` (`None` leaves the field unchanged).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubscriptionUpdate {
    pub name: Option<String>,
    pub color: Option<String>,
    pub refresh_minutes: Option<i32>,
    pub alarms: Option<bool>,
    pub url: Option<String>,
}

impl SubscriptionUpdate {
    pub fn from_json(o: &Object) -> Self {
        Self {
            name: o.get("name").map(Value::to_qstring),
            color: o.get("color").map(Value::to_qstring),
            refresh_minutes: o.get("refreshMinutes").map(Value::to_int),
            alarms: o.get("alarms").map(Value::to_bool),
            url: o.get("url").map(Value::to_qstring),
        }
    }
}

/// Partial update for `update_account()` (`None` leaves the field unchanged).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AccountUpdate {
    pub conflicts: Option<ConflictPolicy>,
    pub interval_minutes: Option<i32>,
    pub password: Option<String>,
}

impl AccountUpdate {
    pub fn from_json(o: &Object) -> Self {
        Self {
            conflicts: o.get("conflicts").map(|v| {
                if v.to_qstring() == "both" {
                    ConflictPolicy::KeepBoth
                } else {
                    ConflictPolicy::Newer
                }
            }),
            interval_minutes: o.get("intervalMinutes").map(Value::to_int),
            password: o.get("password").map(Value::to_qstring),
        }
    }
}

/// Partial update for `update_calendar()` (`None` leaves the field unchanged).
/// Also carries `refresh_minutes` and `url` so updating a subscription id through
/// `update_calendar` matches C++'s fallback to `updateSubscription`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalendarUpdate {
    pub name: Option<String>,
    pub color: Option<String>,
    pub show_events: Option<bool>,
    pub alarms: Option<bool>,
    pub sync_tasks: Option<bool>,
    pub visible: Option<bool>,
    pub task_page: Option<String>,
    pub refresh_minutes: Option<i32>,
    pub url: Option<String>,
}

impl CalendarUpdate {
    pub fn from_json(o: &Object) -> Self {
        Self {
            name: o.get("name").map(Value::to_qstring),
            color: o.get("color").map(Value::to_qstring),
            show_events: o.get("showEvents").map(Value::to_bool),
            alarms: o.get("alarms").map(Value::to_bool),
            sync_tasks: o.get("syncTasks").map(Value::to_bool),
            visible: o.get("visible").map(Value::to_bool),
            task_page: o.get("taskPage").map(Value::to_qstring),
            refresh_minutes: o.get("refreshMinutes").map(Value::to_int),
            url: o.get("url").map(Value::to_qstring),
        }
    }

    /// Projects the subscription-relevant fields for fallback when the id is a subscription.
    pub fn to_subscription_update(&self) -> SubscriptionUpdate {
        SubscriptionUpdate {
            name: self.name.clone(),
            color: self.color.clone(),
            refresh_minutes: self.refresh_minutes,
            alarms: self.alarms,
            url: self.url.clone(),
        }
    }
}

/// Input to `save_event()` (`WorkspaceCalendars::saveEvent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventSaveInput {
    /// Empty for creating a new event; event key for editing an existing occurrence.
    pub key: String,
    pub calendar_id: String,
    pub title: String,
    pub location: String,
    pub description: String,
    pub start_date: String,
    pub start_time: String,
    pub end_date: String,
    pub end_time: String,
    pub all_day: bool,
    pub rule: String,
    /// Reminder lead time in minutes; `-1` means none.
    pub reminder_minutes: i32,
    pub scope: EventScope,
    /// `None` leaves invitees untouched; `Some(true)` invites `invitees`; `Some(false)` invites nobody.
    pub invite: Option<bool>,
    pub invitees: String,
}

impl Default for EventSaveInput {
    fn default() -> Self {
        Self {
            key: String::new(),
            calendar_id: String::new(),
            title: String::new(),
            location: String::new(),
            description: String::new(),
            start_date: String::new(),
            start_time: String::new(),
            end_date: String::new(),
            end_time: String::new(),
            all_day: false,
            rule: String::new(),
            reminder_minutes: -1,
            scope: EventScope::All,
            invite: None,
            invitees: String::new(),
        }
    }
}

impl EventSaveInput {
    pub fn from_json(o: &Object) -> Self {
        Self {
            key: o.value("key").to_qstring(),
            calendar_id: o.value("calendarId").to_qstring(),
            title: o.value("title").to_qstring(),
            location: o.value("location").to_qstring(),
            description: o.value("description").to_qstring(),
            start_date: o.value("startDate").to_qstring(),
            start_time: o.value("startTime").to_qstring(),
            end_date: o.value("endDate").to_qstring(),
            end_time: o.value("endTime").to_qstring(),
            all_day: o.value("allDay").to_bool(),
            rule: o.value("rule").to_qstring(),
            reminder_minutes: o.value("reminderMinutes").to_int_or(-1),
            scope: EventScope::parse(&o.value("scope").to_qstring()),
            invite: o.get("invite").map(Value::to_bool),
            invitees: o.value("invitees").to_qstring(),
        }
    }
}

/// Diagnostic log record forwarded from [`brulion_caldav::calendarsync::CalendarSync`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticMessage {
    pub level: Level,
    pub text: String,
}

/// Signals emitted by [`crate::WorkspaceCalendars`], drained in order via `take_events()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarsEvent {
    /// `EventSource::eventsChanged`: the events/alarms shown changed and `revision` incremented.
    EventsChanged,
    /// `configurationChanged`: subscriptions, accounts, calendars, or row statuses changed.
    ConfigurationChanged,
    /// `logChanged`: the sync log changed.
    LogChanged,
    /// `statusChanged`: state, status text, running flag, or confirmation state changed.
    StatusChanged,
    /// `discoveringChanged`: `discovering()` counter changed.
    DiscoveringChanged,
    /// `discovered(ok, message, calendars)`: answer to `discover()`.
    Discovered {
        ok: bool,
        message: String,
        calendars: Vec<DiscoveredCalendarRow>,
    },
    /// `errorOccurred(message)`: user-facing translated error message.
    ErrorOccurred(String),
    /// `conflictsFound(titles)`: a run met tasks/events changed on both sides.
    ConflictsFound(Vec<String>),
    /// `deletionsHeld(count)`: a run held deletions back behind the mass-deletion guard.
    DeletionsHeld(usize),
    /// `busyChecked(text)`: answer to `check_busy()` in words.
    BusyChecked(String),
}
