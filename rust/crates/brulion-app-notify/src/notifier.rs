//! Base notifier trait, shared state, events, and translated sound texts (`notifier.h` /
//! `notifier.cpp`).
//!
//! Every platform notifier implements [`Notifier`] (which extends
//! [`brulion_reminders::NotificationSink`]) and records its signals as [`NotifierEvent`] values
//! drained via [`Notifier::take_events`].

use brulion_qtjson::Object;
use brulion_reminders::{NotificationSink, ScheduledNotification};
use brulion_tr::tr;
use jiff::civil::Date;

use crate::soundchoice::{SoundChoice, SoundKind, SoundMode, normalized_sound};

/// The id prefix of the app's own messages shown now — an AI chat's answer, failure or question:
/// no "Snooze", no "Done"; a click opens `path`.
pub const MESSAGE_ID_PREFIX: &str = "brulion-message:";

/// The id prefix of an extension timer's end notification: "OK" alone, no "Snooze", no "Done".
pub const TIMER_ID_PREFIX: &str = "brulion-timer:";

/// Default snooze duration offered by notifications (minutes).
pub const DEFAULT_SNOOZE_MINUTES: i32 = 10;
/// Shortest allowed snooze duration (minutes).
pub const MIN_SNOOZE_MINUTES: i32 = 1;
/// Longest allowed snooze duration (minutes).
pub const MAX_SNOOZE_MINUTES: i32 = 120;

/// True when `notification` is an in-app message (such as an AI chat reply or question) rather
/// than a reminder occurrence.
pub fn is_message(notification: &ScheduledNotification) -> bool {
    notification.id.starts_with(MESSAGE_ID_PREFIX)
}

/// True when `notification` is an extension timer's end notification.
pub fn is_timer(notification: &ScheduledNotification) -> bool {
    notification.id.starts_with(TIMER_ID_PREFIX)
}

/// Translated texts shared by the notifiers' sound settings and errors (context
/// `"brulion::notify::Notifier"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundText {
    /// Title of a sample reminder notification: `"Reminder sound"`.
    ReminderSample,
    /// Title of a sample alarm notification: `"Alarm sound"`.
    AlarmSample,
    /// Body of a sample reminder notification: `"This is how reminders will sound."`.
    ReminderSampleBody,
    /// Body of a sample alarm notification: `"This is how alarms will sound."`.
    AlarmSampleBody,
    /// Linux: no notification service to play sounds.
    NoService,
    /// Android: no ringtone picker.
    NoPicker,
    /// Android: the sound cannot be played.
    CannotPlay,
    /// Android: the notification channels could not be changed.
    CannotApply,
    /// Browser: notifications are not allowed.
    BrowserRefused,
}

/// Returns the translated text for `text` (context `"brulion::notify::Notifier"`).
pub fn sound_text(text: SoundText) -> String {
    match text {
        SoundText::ReminderSample => tr!("brulion::notify::Notifier", "Reminder sound"),
        SoundText::AlarmSample => tr!("brulion::notify::Notifier", "Alarm sound"),
        SoundText::ReminderSampleBody => tr!(
            "brulion::notify::Notifier",
            "This is how reminders will sound."
        ),
        SoundText::AlarmSampleBody => {
            tr!(
                "brulion::notify::Notifier",
                "This is how alarms will sound."
            )
        }
        SoundText::NoService => tr!(
            "brulion::notify::Notifier",
            "No notification service on this desktop: sounds cannot be played."
        ),
        SoundText::NoPicker => {
            tr!(
                "brulion::notify::Notifier",
                "This phone has no ringtone picker."
            )
        }
        SoundText::CannotPlay => {
            tr!("brulion::notify::Notifier", "This sound cannot be played.")
        }
        SoundText::CannotApply => tr!(
            "brulion::notify::Notifier",
            "Could not change the sound of reminders."
        ),
        SoundText::BrowserRefused => tr!(
            "brulion::notify::Notifier",
            "The browser does not allow notifications for Brulion."
        ),
    }
}

/// Events emitted by a [`Notifier`] (replacing Qt signals, R7).
#[derive(Debug, Clone, PartialEq)]
pub enum NotifierEvent {
    /// The user opened the note from a notification (click, "Open" on the alarm screen).
    Activated { path: String, line: usize },
    /// The user chose "Snooze" on a notification: move the reminder `minutes` later.
    SnoozeRequested {
        notification: Box<ScheduledNotification>,
        minutes: i32,
    },
    /// The user chose "Done" on a task's reminder: mark the task done with `✅ day` (`None`:
    /// today). Android passes the day of the tap, which may precede the day the request arrives.
    DoneRequested {
        notification: Box<ScheduledNotification>,
        day: Option<Date>,
    },
    /// Arming or showing notifications failed (translated message).
    ErrorOccurred(String),
    /// The system's ringtone picker answered (`pick_sound`).
    SoundPicked {
        kind: SoundKind,
        choice: SoundChoice,
    },
    /// No notification service (or it refused): show this plain-text notification in the tray.
    TrayMessageRequested { title: String, body: String },
    /// Wayland/X11 activation token for the notification action currently being handled (the host
    /// applies it when raising the window, instead of mutating process environment variables).
    ActivationToken(String),
}

/// Shared base state of every [`Notifier`] implementation (`Notifier`'s protected fields).
#[derive(Debug, Clone)]
pub struct NotifierState {
    scheduled: Vec<ScheduledNotification>,
    timers: Vec<ScheduledNotification>,
    snooze_minutes: i32,
    reminder_sound: SoundChoice,
    alarm_sound: SoundChoice,
    events: Vec<NotifierEvent>,
}

impl Default for NotifierState {
    fn default() -> Self {
        Self {
            scheduled: Vec::new(),
            timers: Vec::new(),
            snooze_minutes: DEFAULT_SNOOZE_MINUTES,
            reminder_sound: SoundChoice::default(),
            alarm_sound: SoundChoice::default(),
            events: Vec::new(),
        }
    }
}

impl NotifierState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snooze_minutes(&self) -> i32 {
        self.snooze_minutes
    }

    /// Sets the snooze length, clamped to `1..=120` minutes.
    pub fn set_snooze_minutes(&mut self, minutes: i32) {
        self.snooze_minutes = minutes.clamp(MIN_SNOOZE_MINUTES, MAX_SNOOZE_MINUTES);
    }

    /// Records the last scheduled reminder set.
    pub fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        self.scheduled = notifications.to_vec();
    }

    pub fn scheduled(&self) -> &[ScheduledNotification] {
        &self.scheduled
    }

    /// Inserts or replaces a timer notification by `id`, kept soonest-first (stable). Returns
    /// `false` (base default: the app fires the timer itself).
    pub fn arm_timer(&mut self, notification: ScheduledNotification) -> bool {
        self.timers.retain(|n| n.id != notification.id);
        self.timers.push(notification);
        self.timers.sort_by_key(|n| n.at.timestamp());
        false
    }

    /// Removes the armed timer with `id`, if any.
    pub fn cancel_timer(&mut self, id: &str) {
        self.timers.retain(|n| n.id != id);
    }

    pub fn timers(&self) -> &[ScheduledNotification] {
        &self.timers
    }

    /// Stores normalised sounds for reminders and alarms.
    pub fn set_sounds(&mut self, reminder: SoundChoice, alarm: SoundChoice) {
        self.reminder_sound = normalized_sound(reminder);
        self.alarm_sound = normalized_sound(alarm);
    }

    pub fn sound(&self, kind: SoundKind) -> &SoundChoice {
        match kind {
            SoundKind::Alarm => &self.alarm_sound,
            SoundKind::Reminder => &self.reminder_sound,
        }
    }

    pub fn push_event(&mut self, event: NotifierEvent) {
        self.events.push(event);
    }

    pub fn take_events(&mut self) -> Vec<NotifierEvent> {
        std::mem::take(&mut self.events)
    }
}

/// Platform notification adapter (`Notifier` in `notifier.h`), extending [`NotificationSink`].
pub trait Notifier: NotificationSink {
    /// `"dbus"`, `"toast"`, `"tray"`, `"android"`, `"browser"` or `"none"`.
    fn backend(&self) -> String;
    /// Notifications can be shown right now (a notification service or tray exists, or permission
    /// is granted).
    fn can_show(&self) -> bool;

    /// Snooze length offered by the "Snooze" action (`1..=120` minutes, default 10).
    fn snooze_minutes(&self) -> i32;
    fn set_snooze_minutes(&mut self, minutes: i32);

    /// The reminder set last handed to [`NotificationSink::schedule`].
    fn scheduled(&self) -> &[ScheduledNotification];

    /// The notebook id whose "Done" requests the shell applies now; empty: none. Android drains
    /// its persisted queue only then; desktop notifiers ignore it.
    fn set_done_target(&mut self, _vault: &str) {}

    /// Android's periodic background check target JSON (empty object turns it off).
    fn set_background_check(&mut self, _target: &Object) {}

    /// The last background check status JSON (`{}` for none).
    fn background_check_status(&self) -> Object {
        Object::new()
    }

    /// Shows a message of the app now ([`is_message`]). Defaults to
    /// [`NotificationSink::show_now`].
    fn show_message(&mut self, notification: &ScheduledNotification) {
        self.show_now(notification);
    }

    /// Arms an extension timer notification apart from reminders. Returns `true` when the
    /// platform delivers it even while the app is closed.
    fn arm_timer(&mut self, notification: ScheduledNotification) -> bool;
    /// Cancels an armed timer notification by `id`.
    fn cancel_timer(&mut self, id: &str);
    /// The armed timers, soonest first.
    fn timers(&self) -> &[ScheduledNotification];

    /// Sets the sounds of `⏰` reminders and `⏰!` alarms (normalised) and applies them at once.
    fn set_sounds(&mut self, reminder: SoundChoice, alarm: SoundChoice);
    fn sound(&self, kind: SoundKind) -> SoundChoice;

    /// The sound modes this platform offers (default: `Default` and `Silent`).
    fn sound_modes(&self) -> Vec<SoundMode> {
        vec![SoundMode::Default, SoundMode::Silent]
    }
    /// `pick_sound` opens the system's ringtone picker (Android).
    fn has_system_sound_picker(&self) -> bool {
        false
    }
    /// `open_system_sound_settings` opens the system's notification settings (Android).
    fn has_system_sound_settings(&self) -> bool {
        false
    }
    /// A sound file may be used as the custom sound (Linux).
    fn supports_sound_files(&self) -> bool {
        false
    }
    /// Sound-theme / notification sound names offered as custom sounds.
    fn theme_sounds(&self) -> Vec<String> {
        Vec::new()
    }
    /// Opens the system's ringtone picker for `kind`; answer arrives as
    /// [`NotifierEvent::SoundPicked`].
    fn pick_sound(&mut self, _kind: SoundKind) -> bool {
        false
    }
    /// Plays `choice` briefly as `kind` would sound.
    fn preview_sound(&mut self, _kind: SoundKind, _choice: &SoundChoice) -> bool {
        false
    }
    /// Opens the system's notification settings for `kind`.
    fn open_system_sound_settings(&mut self, _kind: SoundKind) -> bool {
        false
    }

    /// Drains pending events emitted since the last call.
    fn take_events(&mut self) -> Vec<NotifierEvent>;
}
