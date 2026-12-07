//! Android notification adapter (`androidnotifier.h` / `androidnotifier.cpp`) behind the narrow
//! [`AndroidBridge`] host trait (R7: no JNI or Kotlin calls in the crate).

use std::fmt;

use brulion_qtjson::{Object, Value};
use brulion_reminders::{Clock, NotificationSink, ScheduledNotification, native_id_for};
use brulion_tr::tr;
use jiff::SignedDuration;

use crate::androidpayload::{
    android_done_requests, android_message_item, android_picked_sound, android_reminder_payload,
    android_sound_item, android_sound_preview, android_sound_settings, android_timer_item,
};
use crate::notifier::{Notifier, NotifierEvent, NotifierState, SoundText, sound_text};
use crate::soundchoice::{SoundChoice, SoundKind, SoundMode};

fn kind_code(kind: SoundKind) -> i32 {
    match kind {
        SoundKind::Alarm => 1,
        SoundKind::Reminder => 0,
    }
}

/// Outcome returned by Kotlin's `AlarmManager` scheduler (`platform::ScheduleResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidScheduleResult {
    pub ok: bool,
    pub scheduled: i32,
    pub exact: bool,
    pub error: String,
}

impl Default for AndroidScheduleResult {
    fn default() -> Self {
        Self {
            ok: true,
            scheduled: 0,
            exact: true,
            error: String::new(),
        }
    }
}

/// Narrow host trait abstracting Android's Kotlin bridge (`platform::AndroidBridge` / Tauri
/// Android plugin).
pub trait AndroidBridge {
    fn notification_permission(&self) -> bool;
    fn schedule_reminders(&mut self, payload: &[Value]) -> AndroidScheduleResult;
    fn schedule_timer(&mut self, item: &Object) -> AndroidScheduleResult;
    fn cancel_timer(&mut self, native_id: i32);
    fn set_reminder_sounds(&mut self, settings: &Object) -> Object;
    fn pick_sound(&mut self, kind_code: i32, current: &Object) -> bool;
    fn preview_sound(&mut self, payload: &Object) -> bool;
    fn open_sound_settings(&mut self, kind_code: i32);
    fn take_done_requests(&mut self, vault: &str) -> Vec<Value>;
    fn set_background_check(&mut self, target: &Object) -> Object;
    fn background_check_status(&self) -> Object;
}

/// Android reminder and alarm notifier (`AndroidNotifier` in `androidnotifier.h`).
///
/// Alarms fire via Android's `AlarmManager` even while Brulion is closed (`fires_when_closed() ==
/// true`). Inbound callbacks from Kotlin arrive via [`Self::on_activated`],
/// [`Self::on_sound_picked`], and [`Self::on_done_requests_queued`].
pub struct AndroidNotifier {
    state: NotifierState,
    bridge: Box<dyn AndroidBridge>,
    clock: Clock,
    done_target: String,
    background_target: Option<Object>,
}

impl fmt::Debug for AndroidNotifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AndroidNotifier")
            .field("done_target", &self.done_target)
            .field("has_background_target", &self.background_target.is_some())
            .field("scheduled_count", &self.state.scheduled().len())
            .field("timers_count", &self.state.timers().len())
            .finish_non_exhaustive()
    }
}

impl AndroidNotifier {
    pub fn new(bridge: Box<dyn AndroidBridge>, clock: Clock) -> Self {
        Self {
            state: NotifierState::new(),
            bridge,
            clock,
            done_target: String::new(),
            background_target: None,
        }
    }

    /// Replaces the clock used for `show_now`, `show_message`, and resolving queued `"Done"`
    /// wall-clock times.
    pub fn set_clock(&mut self, clock: Clock) {
        self.clock = clock;
    }

    /// Inbound callback when the user taps an Android notification.
    pub fn on_activated(&mut self, path: impl Into<String>, line: usize) {
        self.state.push_event(NotifierEvent::Activated {
            path: path.into(),
            line,
        });
    }

    /// Inbound callback when the Android ringtone picker returns an answer JSON object.
    pub fn on_sound_picked(&mut self, code: i32, answer: &Object) {
        let Some(picked) = android_picked_sound(answer) else {
            log::warn!(
                target: "brulion.notify.android",
                "Ringtone picker: {}",
                answer.value("error").to_qstring()
            );
            self.state
                .push_event(NotifierEvent::ErrorOccurred(sound_text(
                    SoundText::NoPicker,
                )));
            return;
        };
        let kind = if code == 1 {
            SoundKind::Alarm
        } else {
            SoundKind::Reminder
        };
        self.state.push_event(NotifierEvent::SoundPicked {
            kind,
            choice: picked,
        });
    }

    /// Inbound callback when Kotlin notifies that `"Done"` taps are queued (`doneRequestsQueued`).
    /// Drains the queue only while a notebook is ready (`set_done_target`).
    pub fn on_done_requests_queued(&mut self) {
        self.take_done_requests();
    }

    fn take_done_requests(&mut self) {
        if self.done_target.is_empty() {
            return; // kept in the persisted queue until a notebook can write them
        }
        let raw = self.bridge.take_done_requests(&self.done_target);
        let tz = (self.clock)().time_zone().clone();
        let requests = android_done_requests(&raw, &tz);
        for request in requests {
            log::info!(
                target: "brulion.notify.android",
                "Done tapped for {} on {:?}",
                request.notification.path,
                request.day
            );
            self.state.push_event(NotifierEvent::DoneRequested {
                notification: Box::new(request.notification),
                day: request.day,
            });
        }
    }

    fn arm(&mut self, notifications: &[ScheduledNotification]) {
        let result = self
            .bridge
            .schedule_reminders(&android_reminder_payload(notifications));
        if !result.ok {
            log::warn!(
                target: "brulion.notify.android",
                "Could not arm reminders: {}",
                result.error
            );
            self.state.push_event(NotifierEvent::ErrorOccurred(tr!(
                "brulion::notify::AndroidNotifier",
                "Could not schedule reminders: %1",
                result.error
            )));
        }
    }
}

impl NotificationSink for AndroidNotifier {
    fn fires_when_closed(&self) -> bool {
        true
    }

    fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        self.state.schedule(notifications);
        self.arm(notifications);
    }

    fn show_now(&mut self, notification: &ScheduledNotification) {
        let mut now = notification.clone();
        let current = (self.clock)();
        let soon = current
            .checked_add(SignedDuration::from_secs(2))
            .unwrap_or(current);
        if now.at.timestamp() < soon.timestamp() {
            now.at = soon;
        }
        if now.native_id <= 0 {
            now.native_id = native_id_for(&now.id);
        }
        let mut all = self.state.scheduled().to_vec();
        all.retain(|n| n.native_id != now.native_id);
        all.push(now);
        self.arm(&all);
    }
}

impl Notifier for AndroidNotifier {
    fn backend(&self) -> String {
        "android".to_owned()
    }

    fn can_show(&self) -> bool {
        self.bridge.notification_permission()
    }

    fn snooze_minutes(&self) -> i32 {
        self.state.snooze_minutes()
    }

    fn set_snooze_minutes(&mut self, minutes: i32) {
        self.state.set_snooze_minutes(minutes);
    }

    fn scheduled(&self) -> &[ScheduledNotification] {
        self.state.scheduled()
    }

    fn set_done_target(&mut self, vault: &str) {
        self.done_target = vault.to_owned();
        self.take_done_requests();
    }

    fn set_background_check(&mut self, target: &Object) {
        if self.background_target.as_ref() == Some(target) {
            return;
        }
        let answer = self.bridge.set_background_check(target);
        if answer.is_empty() || answer.contains_key("error") {
            log::warn!(
                target: "brulion.notify.android",
                "Could not set up the background check"
            );
            return; // tried again with the next change
        }
        self.background_target = Some(target.clone());
        let interval = answer.value("interval").to_int();
        if interval > 0 {
            log::info!(
                target: "brulion.notify.android",
                "Background check of the notes every {interval} min"
            );
        } else {
            log::info!(
                target: "brulion.notify.android",
                "Background check of the notes off"
            );
        }
    }

    fn background_check_status(&self) -> Object {
        self.bridge.background_check_status()
    }

    fn show_message(&mut self, notification: &ScheduledNotification) {
        let mut now = notification.clone();
        let current = (self.clock)();
        now.at = current
            .checked_add(SignedDuration::from_secs(1))
            .unwrap_or(current);
        if now.native_id <= 0 {
            now.native_id = native_id_for(&now.id);
        }
        let result = self.bridge.schedule_timer(&android_message_item(&now));
        if !result.ok {
            log::warn!(
                target: "brulion.notify.android",
                "Could not show the message as a timer's end: {}",
                result.error
            );
            self.show_now(notification);
        }
    }

    fn arm_timer(&mut self, notification: ScheduledNotification) -> bool {
        let item = android_timer_item(&notification);
        let id = notification.id.clone();
        self.state.arm_timer(notification);
        let result = self.bridge.schedule_timer(&item);
        if !result.ok {
            log::warn!(
                target: "brulion.notify.android",
                "Could not arm the timer's notification: {}",
                result.error
            );
            return false; // the app shows it when the timer ends, if it still runs then
        }
        if !result.exact {
            log::info!(
                target: "brulion.notify.android",
                "Timer {id} armed inexactly (no exact-alarm permission)"
            );
        }
        // Inexact (the permission is off): the app, while it runs, shows it on time itself and
        // cancels the late one; closed, the late one comes at least.
        result.scheduled == 1 && result.exact
    }

    fn cancel_timer(&mut self, id: &str) {
        let native_id = self.state.timers().iter().find(|n| n.id == id).map_or_else(
            || native_id_for(id),
            |n| {
                if n.native_id > 0 {
                    n.native_id
                } else {
                    native_id_for(id)
                }
            },
        );
        self.state.cancel_timer(id);
        self.bridge.cancel_timer(native_id);
    }

    fn timers(&self) -> &[ScheduledNotification] {
        self.state.timers()
    }

    fn set_sounds(&mut self, reminder: SoundChoice, alarm: SoundChoice) {
        self.state.set_sounds(reminder, alarm);
        let settings = android_sound_settings(
            self.state.sound(SoundKind::Reminder),
            self.state.sound(SoundKind::Alarm),
        );
        let answer = self.bridge.set_reminder_sounds(&settings);
        if answer.is_empty() || answer.contains_key("error") {
            log::warn!(
                target: "brulion.notify.android",
                "Could not apply the reminder sounds"
            );
            self.state
                .push_event(NotifierEvent::ErrorOccurred(sound_text(
                    SoundText::CannotApply,
                )));
        }
    }

    fn sound(&self, kind: SoundKind) -> SoundChoice {
        self.state.sound(kind).clone()
    }

    fn sound_modes(&self) -> Vec<SoundMode> {
        vec![
            SoundMode::Default,
            SoundMode::Custom,
            SoundMode::VibrateOnly,
            SoundMode::Silent,
        ]
    }

    fn has_system_sound_picker(&self) -> bool {
        true
    }

    fn has_system_sound_settings(&self) -> bool {
        true
    }

    fn pick_sound(&mut self, kind: SoundKind) -> bool {
        let current = android_sound_item(self.state.sound(kind));
        self.bridge.pick_sound(kind_code(kind), &current)
    }

    fn preview_sound(&mut self, kind: SoundKind, choice: &SoundChoice) -> bool {
        if self
            .bridge
            .preview_sound(&android_sound_preview(kind, choice))
        {
            return true;
        }
        if choice.mode != SoundMode::Silent {
            self.state
                .push_event(NotifierEvent::ErrorOccurred(sound_text(
                    SoundText::CannotPlay,
                )));
        }
        false
    }

    fn open_system_sound_settings(&mut self, kind: SoundKind) -> bool {
        self.bridge.open_sound_settings(kind_code(kind));
        true
    }

    fn take_events(&mut self) -> Vec<NotifierEvent> {
        self.state.take_events()
    }
}
