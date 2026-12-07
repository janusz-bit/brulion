//! JSON payloads exchanged with Android (`androidpayload.h` / `androidpayload.cpp`).
//!
//! Built on every platform so desktop tests cover the full wire format:
//! * [`android_reminder_item`], [`android_timer_item`], [`android_message_item`],
//!   [`android_reminder_payload`] — reminders, timers and AI messages handed to Kotlin's
//!   `AlarmManager` scheduler;
//! * [`android_done_requests`] — `"Done"` taps persisted by Kotlin's `DoneQueue.kt`, parsed back
//!   into [`AndroidDoneRequest`]s in local wall-clock time;
//! * [`android_sound_item`], [`android_sound_settings`], [`android_sound_preview`],
//!   [`android_picked_sound`] — sound choices for Android notification channels and the system
//!   ringtone picker.

use brulion_qtjson::{Object, Value};
use brulion_reminders::{ScheduledNotification, native_id_for};
use jiff::ZonedDateTime;
use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;

use crate::soundchoice::{
    SoundChoice, SoundKind, normalized_sound, sound_from_json, sound_kind_key, sound_mode_from_key,
    sound_to_json,
};

/// Formats the local wall-clock minute `"yyyy-MM-ddTHH:mm"`, never converted through UTC.
fn format_local_minute(t: &ZonedDateTime) -> String {
    let d = t.datetime();
    format!(
        "{}T{:02}:{:02}",
        brulion_dates::iso_date(d.date()),
        d.hour(),
        d.minute()
    )
}

/// Parses `"yyyy-MM-ddTHH:mm"` as local wall-clock time in `tz` (matching
/// `QDateTime::fromString(text, "yyyy-MM-ddTHH:mm")`).
fn parse_local_minute(text: &str, tz: &TimeZone) -> Option<ZonedDateTime> {
    let (date_str, time_str) = text.split_once('T')?;
    let date = brulion_dates::parse_iso_date(date_str)?;
    let (hour, minute) = brulion_qt::time_from_hh_mm(time_str)?;
    let time = Time::new(hour as i8, minute as i8, 0, 0).ok()?;
    brulion_reminders::local(date.to_datetime(time), tz)
}

/// One reminder JSON object (a missing `native_id` is derived via [`native_id_for`]).
pub fn android_reminder_item(n: &ScheduledNotification) -> Object {
    let id = if n.native_id > 0 {
        n.native_id
    } else {
        native_id_for(&n.id)
    };
    // `at` is local wall-clock time; its epoch ms is the instant that wall-clock time occurs here
    // (Android's AlarmManager works in epoch time).
    let mut item = Object::new();
    item.insert("id", id);
    item.insert("title", n.title.as_str());
    item.insert("body", n.body.as_str());
    item.insert("at", n.at.timestamp().as_millisecond());
    item.insert("alarm", n.alarm);
    item.insert("ringMinutes", n.ring_minutes.clamp(1, 60));
    item.insert("path", n.path.as_str());
    item.insert("line", i64::try_from(n.line).unwrap_or(i64::MAX));
    item.insert("key", n.id.as_str());
    item.insert("local", format_local_minute(&n.at));
    item.insert("task", n.task_line.is_some());
    item.insert("vault", n.vault.as_str());
    item
}

/// The end of an extension's timer (`TimerAlarms.kt`): a reminder item with `"timer": true`,
/// `"task": false`, and `"alarm": false`, keeping `at` to the millisecond.
pub fn android_timer_item(notification: &ScheduledNotification) -> Object {
    let mut n = notification.clone();
    n.task_line = None; // no "Done"
    n.alarm = false;
    let mut item = android_reminder_item(&n);
    item.insert("timer", true);
    item
}

/// A message of the app (AI chat answer, failure, or question) shown as a timer's end:
/// [`android_timer_item`] with `notification.alarm` preserved (for "Ring like an alarm when the
/// AI asks").
pub fn android_message_item(notification: &ScheduledNotification) -> Object {
    let mut item = android_timer_item(notification);
    item.insert("alarm", notification.alarm);
    item
}

/// All reminders as a JSON array, in order.
///
/// Unlike C++'s `QDateTime` (which can be invalid and is filtered out), [`ZonedDateTime`] in Rust
/// is always valid; every notification in `notifications` is emitted.
pub fn android_reminder_payload(notifications: &[ScheduledNotification]) -> Vec<Value> {
    notifications
        .iter()
        .map(|n| Value::Object(android_reminder_item(n)))
        .collect()
}

/// A `"Done"` tapped on Android: the notification (`id`, `at`, `path`, `line`, `title`, `vault`)
/// and the local day of the tap.
#[derive(Debug, Clone, PartialEq)]
pub struct AndroidDoneRequest {
    pub notification: ScheduledNotification,
    /// Local date of the tap (`None`: not given or malformed; completed with today's date).
    pub day: Option<Date>,
}

/// Parses `"Done"` requests returned by Android (`DoneQueue.kt`), in order, resolving `local`
/// wall-clock times in `tz`. Entries that are not objects or lack a `key`, a `path`, or a valid
/// `local` time are skipped.
pub fn android_done_requests(array: &[Value], tz: &TimeZone) -> Vec<AndroidDoneRequest> {
    let mut out = Vec::new();
    for value in array {
        let Some(o) = value.as_object() else {
            continue;
        };
        let id = o.value("key").to_qstring();
        let path = o.value("path").to_qstring();
        let Some(at) = parse_local_minute(&o.value("local").to_qstring(), tz) else {
            continue;
        };
        if id.is_empty() || path.is_empty() {
            continue;
        }
        let mut n = ScheduledNotification::new(id, at);
        n.path = path;
        n.line = usize::try_from(o.value("line").to_int().max(0)).unwrap_or(0);
        n.title = o.value("title").to_qstring();
        n.vault = o.value("vault").to_qstring(); // empty: armed by an older version
        let day = brulion_qt::date_from_iso(&o.value("day").to_qstring()).and_then(|(y, m, d)| {
            let y = i16::try_from(y).ok()?;
            Date::new(y, m as i8, d as i8).ok()
        });
        out.push(AndroidDoneRequest {
            notification: n,
            day,
        });
    }
    out
}

/// One sound: `{ "mode", "uri", "title" }` (normalised: a custom sound without a URI becomes
/// `"default"`).
pub fn android_sound_item(choice: &SoundChoice) -> Object {
    sound_to_json(&normalized_sound(choice.clone()))
}

/// Both sounds: `{ "alarm": {…}, "reminder": {…} }` (keys in Qt's sorted order).
pub fn android_sound_settings(reminder: &SoundChoice, alarm: &SoundChoice) -> Object {
    let mut settings = Object::new();
    settings.insert("reminder", Value::Object(android_sound_item(reminder)));
    settings.insert("alarm", Value::Object(android_sound_item(alarm)));
    settings
}

/// A sound to preview: `{ "kind": "reminder" | "alarm", "mode", "uri", "title" }`.
pub fn android_sound_preview(kind: SoundKind, choice: &SoundChoice) -> Object {
    let mut item = android_sound_item(choice);
    item.insert("kind", sound_kind_key(kind));
    item
}

/// Parses the system ringtone picker's JSON answer; returns `None` for an error object
/// (`{ "error": … }`) or an unknown/missing mode.
pub fn android_picked_sound(answer: &Object) -> Option<SoundChoice> {
    if answer.contains_key("error") {
        return None;
    }
    sound_mode_from_key(&answer.value("mode").to_qstring())?;
    Some(sound_from_json(answer))
}
