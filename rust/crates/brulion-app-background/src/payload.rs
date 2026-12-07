//! Android reminder scheduling payload (`src/app/notify/androidpayload.h`).
//!
//! Converts [`ScheduledNotification`] items into the JSON shape consumed by
//! `AndroidBridge::scheduleReminders()` (and emitted in `Check`'s `"reminders"` result array).

use brulion_dates::iso_date;
use brulion_qtjson::{Object, Value};
use brulion_reminders::{ScheduledNotification, native_id_for};

/// Serialises one scheduled notification into the Android reminder JSON object.
///
/// A missing `native_id` (`<= 0`) is derived stably from `notification.id` via [`native_id_for`].
pub fn android_reminder_item(notification: &ScheduledNotification) -> Object {
    let id = if notification.native_id > 0 {
        notification.native_id
    } else {
        native_id_for(&notification.id)
    };
    let local = format!(
        "{}T{:02}:{:02}",
        iso_date(notification.at.date()),
        notification.at.hour(),
        notification.at.minute(),
    );
    let mut item = Object::new();
    item.insert("id", id);
    item.insert("title", notification.title.as_str());
    item.insert("body", notification.body.as_str());
    item.insert("at", notification.at.timestamp().as_millisecond());
    item.insert("alarm", notification.alarm);
    item.insert("ringMinutes", notification.ring_minutes.clamp(1, 60));
    item.insert("path", notification.path.as_str());
    item.insert("line", i64::try_from(notification.line).unwrap_or(i64::MAX));
    item.insert("key", notification.id.as_str());
    item.insert("local", local);
    item.insert("task", notification.task_line.is_some());
    item.insert("vault", notification.vault.as_str());
    item
}

/// Serialises a slice of scheduled notifications into the JSON array for `scheduleReminders()`.
pub fn android_reminder_payload(notifications: &[ScheduledNotification]) -> Vec<Value> {
    notifications
        .iter()
        .map(|n| Value::Object(android_reminder_item(n)))
        .collect()
}
