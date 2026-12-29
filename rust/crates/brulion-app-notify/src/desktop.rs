//! Desktop notification builder and coordinator (`desktopnotifier.h` / `desktopnotifier.cpp`).
//!
//! Covers both Linux (`org.freedesktop.Notifications` over D-Bus) and Windows (WinRT toasts via
//! [`crate::toastxml`] and [`crate::wintoast`]):
//! * [`build_desktop_notification`] and [`build_sound_preview`] are pure functions constructing
//!   [`DesktopNotification`] payloads;
//! * [`NotificationBus`] is the narrow host trait abstracting the OS notification service;
//! * [`DesktopNotifier`] manages active notifications, replacement, action dispatch (`snooze`,
//!   `done`, `default`/`open`, `ok`), tray fallback, activation tokens, sound previews, and
//!   ringing alarms driven by the host's ring timer (`ring_timer_active` / `fire_ring_timer`, R7).

use std::collections::BTreeMap;
use std::fmt;

use brulion_reminders::{Clock, NotificationSink, ScheduledNotification};
use brulion_tr::tr;
use jiff::{SignedDuration, ZonedDateTime};

use crate::notifier::{
    MAX_SNOOZE_MINUTES, MIN_SNOOZE_MINUTES, Notifier, NotifierEvent, NotifierState, SoundText,
    is_message, is_timer, sound_text,
};
use crate::soundchoice::{
    HintValue, Hints, SoundChoice, SoundKind, SoundMode, apply_desktop_sound_hints,
    desktop_theme_sounds, normalized_sound,
};

/// Desktop entry / icon name of the app (`packaging/io.github.januszbit.brulion.desktop`).
pub const DESKTOP_APP_ID: &str = "io.github.januszbit.brulion";

/// Default interval between alarm re-rings (30 seconds).
pub const DEFAULT_RING_INTERVAL_MS: u32 = 30 * 1000;

/// Desktop entry / icon name of the app.
pub fn desktop_app_id() -> &'static str {
    DESKTOP_APP_ID
}

/// One `org.freedesktop.Notifications.Notify` call (also mapped onto Windows toast XML by
/// [`crate::toastxml::build_toast_xml`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopNotification {
    pub app_name: String,
    pub replaces_id: u32,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    /// Alternating `key`, `label`, `key`, `label`, …
    pub actions: Vec<String>,
    /// Freedesktop hints (`"urgency"` is [`HintValue::Byte`]).
    pub hints: Hints,
    /// Milliseconds; `-1` = server default, `0` = never expires.
    pub expire_timeout: i32,
}

impl Default for DesktopNotification {
    fn default() -> Self {
        Self {
            app_name: String::new(),
            replaces_id: 0,
            app_icon: String::new(),
            summary: String::new(),
            body: String::new(),
            actions: Vec::new(),
            hints: Hints::new(),
            expire_timeout: -1,
        }
    }
}

/// Builds the desktop notification payload for `notification`.
///
/// * `capabilities` are the server's (`GetCapabilities`): `"actions"` adds action buttons
///   (`"done"` only when `notification.task_line.is_some()` and not [`is_message`]), and
///   `"body-markup"` HTML-escapes the body so note text never becomes markup.
/// * `snooze_minutes` is clamped to `1..=120` for the `"Snooze %n min"` label.
/// * `sound` is normalised and mapped into freedesktop sound hints.
/// * User-facing labels are translated in context `"brulion::notify::DesktopNotifier"`.
pub fn build_desktop_notification(
    notification: &ScheduledNotification,
    capabilities: &[String],
    snooze_minutes: i32,
    replaces_id: u32,
    sound: &SoundChoice,
) -> DesktopNotification {
    let mut d = DesktopNotification {
        app_name: "Brulion".to_owned(),
        replaces_id,
        app_icon: desktop_app_id().to_owned(),
        ..DesktopNotification::default()
    };

    let mut title = brulion_qt::simplified(&notification.title);
    if title.is_empty() {
        title = brulion_qt::simplified(&notification.body);
    }
    if title.is_empty() {
        title = if notification.alarm {
            tr!("brulion::notify::DesktopNotifier", "Alarm")
        } else {
            tr!("brulion::notify::DesktopNotifier", "Reminder")
        };
    }
    d.summary = if notification.alarm {
        format!("⏰ {title}")
    } else {
        title
    };

    // The body may be interpreted as (a small subset of) HTML: note text must never become
    // markup there ("<b>" in a note is text, "&" must not start an entity).
    let has_cap = |cap: &str| capabilities.iter().any(|c| c == cap);
    d.body = if has_cap("body-markup") {
        brulion_qt::to_html_escaped(&notification.body).into_owned()
    } else {
        notification.body.clone()
    };

    if has_cap("actions") {
        if is_timer(notification) {
            // Extension timer end: "OK" alone, never "Snooze" or "Done".
            d.actions = vec![
                "ok".to_owned(),
                tr!("brulion::notify::DesktopNotifier", "OK"),
            ];
        } else if is_message(notification) {
            // A message of the app (an AI chat's answer): nothing to snooze or mark done.
            d.actions = vec![
                "default".to_owned(),
                tr!("brulion::notify::DesktopNotifier", "Open"),
                "ok".to_owned(),
                tr!("brulion::notify::DesktopNotifier", "OK"),
            ];
        } else {
            let clamped = snooze_minutes.clamp(MIN_SNOOZE_MINUTES, MAX_SNOOZE_MINUTES);
            let snooze_label = tr!("brulion::notify::DesktopNotifier", "Snooze %n min")
                .replace("%n", &clamped.to_string());
            d.actions = vec![
                "default".to_owned(),
                tr!("brulion::notify::DesktopNotifier", "Open note"),
                "snooze".to_owned(),
                snooze_label,
            ];
            // A task's reminder: "Done" marks the task done without opening the note.
            if notification.task_line.is_some() {
                d.actions.push("done".to_owned());
                d.actions
                    .push(tr!("brulion::notify::DesktopNotifier", "Done"));
            }
            d.actions.push("ok".to_owned());
            d.actions
                .push(tr!("brulion::notify::DesktopNotifier", "OK"));
        }
    }

    d.hints.insert(
        "urgency".to_owned(),
        HintValue::Byte(if notification.alarm { 2 } else { 1 }),
    );
    d.hints.insert(
        "desktop-entry".to_owned(),
        HintValue::String(desktop_app_id().to_owned()),
    );
    apply_desktop_sound_hints(
        &mut d.hints,
        &normalized_sound(sound.clone()),
        if notification.alarm {
            SoundKind::Alarm
        } else {
            SoundKind::Reminder
        },
    );
    if notification.alarm {
        d.hints.insert("resident".to_owned(), HintValue::Bool(true));
        d.expire_timeout = 0; // never expires: an alarm waits for the user
    } else {
        d.expire_timeout = -1; // the server's default
    }
    d
}

/// Builds the redacted desktop notification payload shown while App Lock is engaged.
///
/// Replaces the title and body with generic localized placeholder text, omits note-opening and
/// mutation actions (`"default"`, `"open"`, `"snooze"`, `"done"`), and preserves sound, urgency,
/// and alarm residency hints so reminders and alarms still alert the user.
pub fn build_redacted_desktop_notification(
    notification: &ScheduledNotification,
    capabilities: &[String],
    title: &str,
    body: &str,
    replaces_id: u32,
    sound: &SoundChoice,
) -> DesktopNotification {
    let mut d = DesktopNotification {
        app_name: "Brulion".to_owned(),
        replaces_id,
        app_icon: desktop_app_id().to_owned(),
        ..DesktopNotification::default()
    };

    let clean_title = brulion_qt::simplified(title);
    d.summary = if clean_title.is_empty() {
        "Brulion".to_owned()
    } else {
        clean_title
    };

    let has_cap = |cap: &str| capabilities.iter().any(|c| c == cap);
    d.body = if has_cap("body-markup") {
        brulion_qt::to_html_escaped(body).into_owned()
    } else {
        body.to_owned()
    };

    if has_cap("actions") {
        d.actions = vec![
            "ok".to_owned(),
            tr!("brulion::notify::DesktopNotifier", "OK"),
        ];
    }

    d.hints.insert(
        "urgency".to_owned(),
        HintValue::Byte(if notification.alarm { 2 } else { 1 }),
    );
    d.hints.insert(
        "desktop-entry".to_owned(),
        HintValue::String(desktop_app_id().to_owned()),
    );
    apply_desktop_sound_hints(
        &mut d.hints,
        &normalized_sound(sound.clone()),
        if notification.alarm {
            SoundKind::Alarm
        } else {
            SoundKind::Reminder
        },
    );
    if notification.alarm {
        d.hints.insert("resident".to_owned(), HintValue::Bool(true));
        d.expire_timeout = 0; // never expires: an alarm waits for the user
    } else {
        d.expire_timeout = -1; // the server's default
    }
    d
}

/// Optional redaction callback evaluated right before dispatching a notification, alarm re-ring,
/// or tray fallback. Returning `Some((title, body))` hides sensitive note content while App Lock
/// is engaged; returning `None` shows the full notification.
pub type DesktopRedactor = Box<dyn Fn(&ScheduledNotification) -> Option<(String, String)>>;

/// Builds the sample notification of "Play sample": `choice` as `kind` sounds, no actions,
/// transient, expiring after 5 seconds (replacing `replaces_id`).
pub fn build_sound_preview(
    kind: SoundKind,
    choice: &SoundChoice,
    replaces_id: u32,
) -> DesktopNotification {
    let mut d = DesktopNotification {
        app_name: "Brulion".to_owned(),
        replaces_id,
        app_icon: desktop_app_id().to_owned(),
        summary: match kind {
            SoundKind::Alarm => format!("⏰ {}", sound_text(SoundText::AlarmSample)),
            SoundKind::Reminder => sound_text(SoundText::ReminderSample),
        },
        body: sound_text(match kind {
            SoundKind::Alarm => SoundText::AlarmSampleBody,
            SoundKind::Reminder => SoundText::ReminderSampleBody,
        }),
        actions: Vec::new(),
        hints: Hints::new(),
        expire_timeout: 5000,
    };
    // A normal, passing notification: a sample must not stay on screen like a real alarm.
    d.hints.insert("urgency".to_owned(), HintValue::Byte(1));
    d.hints.insert(
        "desktop-entry".to_owned(),
        HintValue::String(desktop_app_id().to_owned()),
    );
    d.hints
        .insert("transient".to_owned(), HintValue::Bool(true));
    apply_desktop_sound_hints(&mut d.hints, &normalized_sound(choice.clone()), kind);
    d
}

/// Result of calling [`NotificationBus::notify`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyOutcome {
    /// The bus completed synchronously and assigned `id` (`0` = failed).
    Immediate(u32),
    /// The bus started an asynchronous request and will deliver the reply via
    /// [`DesktopNotifier::on_notify_reply`] using the ticket passed to `notify`.
    Pending,
}

/// Inbound events from a [`NotificationBus`] to [`DesktopNotifier`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusEvent {
    /// The user invoked an action (`"default"` for clicking the notification).
    ActionInvoked { id: u32, action: String },
    /// Notification closed: `1` expired, `2` dismissed by user, `3` closed by `close`, `4` other.
    NotificationClosed { id: u32, reason: u32 },
    /// Wayland/X11 activation token of the action about to be invoked.
    ActivationTokenReceived { id: u32, token: String },
    /// Reply to an asynchronous [`NotificationBus::notify`] call (`0` = failed).
    NotifyReplied { ticket: u64, id: u32 },
}

/// The OS notification service as [`DesktopNotifier`] sees it (Linux D-Bus, Windows toasts,
/// Tauri notification plugin, or a fake in tests).
pub trait NotificationBus {
    /// The service can be reached (as far as currently known).
    fn is_available(&self) -> bool;
    /// Server capabilities (`"actions"`, `"body-markup"`, `"sound"`, `"persistence"`, …).
    fn capabilities(&self) -> Vec<String>;
    /// Send `notification` with correlation `ticket` (used only when returning
    /// [`NotifyOutcome::Pending`]).
    fn notify(&mut self, ticket: u64, notification: &DesktopNotification) -> NotifyOutcome;
    /// Close a shown notification.
    fn close(&mut self, id: u32);

    /// Backend name for settings and logs (`"dbus"` by default, `"toast"` on Windows).
    fn name(&self) -> String {
        "dbus".to_owned()
    }
    /// Theme/system sounds offered as custom sounds.
    fn theme_sounds(&self) -> Vec<String> {
        desktop_theme_sounds()
    }
    /// True when local sound files can be played (Windows unpackaged toasts return `false`).
    fn supports_sound_files(&self) -> bool {
        true
    }
    /// True when the notification loops its sound itself while on screen (Windows alarm toasts
    /// with a `Looping.*` sound).
    fn rings_itself(&self, _notification: &DesktopNotification) -> bool {
        false
    }
}

#[derive(Debug, Clone)]
struct Shown {
    notification: ScheduledNotification,
    ring_until: Option<ZonedDateTime>,
    looping: bool,
}

#[derive(Debug)]
enum PendingNotify {
    Show {
        notification: Box<ScheduledNotification>,
        looping: bool,
    },
    Preview {
        unavailable_message: String,
    },
    Ring {
        old_id: u32,
    },
}

/// Desktop reminder and alarm notifier (`DesktopNotifier` in `desktopnotifier.h`).
///
/// The host drives the ring timer: while [`Self::ring_timer_active`] is `true`, call
/// [`Self::fire_ring_timer`] every [`Self::ring_interval_ms`] milliseconds. Inbound signals from
/// the OS bus are fed via [`Self::handle_bus_event`] (or the individual `on_*` methods), and
/// outbound signals are drained via [`Notifier::take_events`].
pub struct DesktopNotifier {
    state: NotifierState,
    bus: Option<Box<dyn NotificationBus>>,
    tray_available: bool,
    shown: BTreeMap<u32, Shown>,
    pending: BTreeMap<u64, PendingNotify>,
    next_ticket: u64,
    ring_interval_ms: u32,
    ring_timer_active: bool,
    clock: Clock,
    activation_token: String,
    preview_id: u32,
    redactor: Option<DesktopRedactor>,
}

impl fmt::Debug for DesktopNotifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DesktopNotifier")
            .field("backend", &self.backend())
            .field("tray_available", &self.tray_available)
            .field("shown_count", &self.shown.len())
            .field("ringing_count", &self.ringing_count())
            .field("ring_interval_ms", &self.ring_interval_ms)
            .field("ring_timer_active", &self.ring_timer_active)
            .field("preview_id", &self.preview_id)
            .finish_non_exhaustive()
    }
}

impl DesktopNotifier {
    /// Creates a desktop notifier backed by `bus` (`None` = tray-only fallback) and `clock`.
    pub fn new(bus: Option<Box<dyn NotificationBus>>, clock: Clock) -> Self {
        Self {
            state: NotifierState::new(),
            bus,
            tray_available: false,
            shown: BTreeMap::new(),
            pending: BTreeMap::new(),
            next_ticket: 0,
            ring_interval_ms: DEFAULT_RING_INTERVAL_MS,
            ring_timer_active: false,
            clock,
            activation_token: String::new(),
            preview_id: 0,
            redactor: None,
        }
    }

    /// Installs (or clears) a redaction callback evaluated before every notification dispatch,
    /// alarm re-ring, tray fallback, and action callback.
    pub fn set_redactor(&mut self, redactor: Option<DesktopRedactor>) {
        self.redactor = redactor;
    }

    fn build_message(
        &self,
        notification: &ScheduledNotification,
        capabilities: &[String],
        replaces_id: u32,
        sound: &SoundChoice,
    ) -> DesktopNotification {
        if let Some((title, body)) = self.redactor.as_ref().and_then(|f| f(notification)) {
            build_redacted_desktop_notification(
                notification,
                capabilities,
                &title,
                &body,
                replaces_id,
                sound,
            )
        } else {
            build_desktop_notification(
                notification,
                capabilities,
                self.state.snooze_minutes(),
                replaces_id,
                sound,
            )
        }
    }

    /// Whether a tray icon exists for fallback notifications.
    pub fn set_tray_available(&mut self, available: bool) {
        self.tray_available = available;
    }

    pub fn tray_available(&self) -> bool {
        self.tray_available
    }

    /// Sets how often a ringing alarm is sent again (clamped to at least 10 ms).
    pub fn set_ring_interval_ms(&mut self, msec: u32) {
        self.ring_interval_ms = msec.max(10);
    }

    pub fn ring_interval_ms(&self) -> u32 {
        self.ring_interval_ms
    }

    /// True while at least one alarm is actively ringing and the host should fire
    /// [`Self::fire_ring_timer`] every [`Self::ring_interval_ms`].
    pub fn ring_timer_active(&self) -> bool {
        self.ring_timer_active
    }

    /// Replaces the clock used for alarm ring windows.
    pub fn set_clock(&mut self, clock: Clock) {
        self.clock = clock;
    }

    /// Notifications currently shown on the bus and not yet closed.
    pub fn shown_count(&self) -> usize {
        self.shown.len()
    }

    /// Alarms currently ringing.
    pub fn ringing_count(&self) -> usize {
        self.shown
            .values()
            .filter(|s| s.ring_until.is_some())
            .count()
    }

    /// Dispatches one event from the [`NotificationBus`].
    pub fn handle_bus_event(&mut self, event: BusEvent) {
        match event {
            BusEvent::ActionInvoked { id, action } => self.on_action_invoked(id, &action),
            BusEvent::NotificationClosed { id, reason } => self.on_notification_closed(id, reason),
            BusEvent::ActivationTokenReceived { id, token } => {
                self.on_activation_token(id, &token);
            }
            BusEvent::NotifyReplied { ticket, id } => self.on_notify_reply(ticket, id),
        }
    }

    /// Handles an asynchronous reply to [`NotificationBus::notify`].
    pub fn on_notify_reply(&mut self, ticket: u64, id: u32) {
        let Some(pending) = self.pending.remove(&ticket) else {
            return;
        };
        self.apply_notify_reply(pending, id);
    }

    /// Handles an action invoked on notification `id` (`"default"`, `"open"`, `"snooze"`,
    /// `"done"`, `"ok"`). Notifications belonging to other programs are ignored.
    pub fn on_action_invoked(&mut self, id: u32, action: &str) {
        let Some(shown) = self.shown.remove(&id) else {
            return;
        };
        let notification = shown.notification;
        self.update_ring_timer();
        // Wayland: hand the activation token to the host so the raised window can present it.
        if !self.activation_token.is_empty() {
            let token = std::mem::take(&mut self.activation_token);
            self.state.push_event(NotifierEvent::ActivationToken(token));
        }
        // Resident alarms stay on screen after an action: close them (no-op for the others).
        if let Some(bus) = self.bus.as_mut() {
            bus.close(id);
        }
        let redacted = self
            .redactor
            .as_ref()
            .and_then(|f| f(&notification))
            .is_some();
        match action {
            "snooze" if !redacted => self.state.push_event(NotifierEvent::SnoozeRequested {
                notification: Box::new(notification),
                minutes: self.state.snooze_minutes(),
            }),
            "done" if !redacted => self.state.push_event(NotifierEvent::DoneRequested {
                notification: Box::new(notification),
                day: None,
            }),
            "default" | "open" => {
                if redacted {
                    self.state.push_event(NotifierEvent::Activated {
                        path: String::new(),
                        line: 0,
                    });
                } else {
                    self.state.push_event(NotifierEvent::Activated {
                        path: notification.path,
                        line: notification.line,
                    });
                }
            }
            _ => {}
        }
    }

    /// Handles `NotificationClosed(id, reason)` from the bus.
    pub fn on_notification_closed(&mut self, id: u32, _reason: u32) {
        if self.shown.remove(&id).is_some() {
            self.update_ring_timer();
        }
    }

    /// Records the Wayland/X11 activation token when `id` belongs to this notifier.
    pub fn on_activation_token(&mut self, id: u32, token: &str) {
        if self.shown.contains_key(&id) {
            self.activation_token = token.to_owned();
        }
    }

    /// Runs one tick of the alarm ring timer (re-sends non-looping ringing alarms, and replaces
    /// expired looping alarms with a silent copy).
    pub fn fire_ring_timer(&mut self) {
        if self.bus.is_none() {
            return;
        }
        let current = (self.clock)();
        let capabilities = self
            .bus
            .as_ref()
            .map(|b| b.capabilities())
            .unwrap_or_default();
        let alarm_sound = self.state.sound(SoundKind::Alarm).clone();
        let silent = SoundChoice::new(SoundMode::Silent, "", "");

        let mut again: Vec<(u32, DesktopNotification)> = Vec::new();
        let ids: Vec<u32> = self.shown.keys().copied().collect();
        for id in ids {
            let Some(shown) = self.shown.get(&id) else {
                continue;
            };
            let Some(ring_until) = shown.ring_until.as_ref() else {
                continue;
            };
            let expired = current.timestamp() >= ring_until.timestamp();
            let notification = shown.notification.clone();
            let was_looping = shown.looping;
            // A notification looping its own sound (Windows alarm toasts with a Looping.* sound)
            // is left alone while it rings and replaced by a silent one when the time is over;
            // any other is sent again (and once more if switched to a looping sound meanwhile).
            if expired {
                if let Some(s) = self.shown.get_mut(&id) {
                    s.ring_until = None; // rang long enough: stays on screen, silently
                    s.looping = false;
                }
                if was_looping {
                    again.push((
                        id,
                        self.build_message(&notification, &capabilities, id, &silent),
                    ));
                }
                continue;
            }
            let loud = self.build_message(&notification, &capabilities, id, &alarm_sound);
            let loops = self.bus.as_ref().is_some_and(|b| b.rings_itself(&loud));
            if !loops || !was_looping {
                if let Some(s) = self.shown.get_mut(&id) {
                    s.looping = loops;
                }
                again.push((id, loud));
            }
        }
        for (old_id, message) in again {
            let ticket = self.allocate_ticket();
            let outcome = self
                .bus
                .as_mut()
                .map_or(NotifyOutcome::Immediate(0), |b| b.notify(ticket, &message));
            self.finish_or_defer(ticket, outcome, PendingNotify::Ring { old_id });
        }
        self.update_ring_timer();
    }

    fn allocate_ticket(&mut self) -> u64 {
        self.next_ticket = self.next_ticket.wrapping_add(1);
        if self.next_ticket == 0 {
            self.next_ticket = 1;
        }
        self.next_ticket
    }

    fn finish_or_defer(&mut self, ticket: u64, outcome: NotifyOutcome, pending: PendingNotify) {
        match outcome {
            NotifyOutcome::Immediate(id) => self.apply_notify_reply(pending, id),
            NotifyOutcome::Pending => {
                self.pending.insert(ticket, pending);
            }
        }
    }

    fn apply_notify_reply(&mut self, pending: PendingNotify, id: u32) {
        match pending {
            PendingNotify::Show {
                notification,
                looping,
            } => {
                if id == 0 {
                    self.fallback(&notification);
                    return;
                }
                let ring_until = if notification.alarm && notification.ring_minutes > 0 {
                    (self.clock)()
                        .checked_add(SignedDuration::from_secs(
                            i64::from(notification.ring_minutes) * 60,
                        ))
                        .ok()
                } else {
                    None
                };
                self.shown.insert(
                    id,
                    Shown {
                        notification: *notification,
                        ring_until,
                        looping,
                    },
                );
                self.update_ring_timer();
            }
            PendingNotify::Preview {
                unavailable_message,
            } => {
                self.preview_id = id;
                if id == 0 {
                    self.state
                        .push_event(NotifierEvent::ErrorOccurred(unavailable_message));
                }
            }
            PendingNotify::Ring { old_id } => {
                // Refused, or the server assigned a new id: stop tracking the old id.
                if id == old_id {
                    return;
                }
                if let Some(shown) = self.shown.remove(&old_id) {
                    if id != 0 {
                        self.shown.insert(id, shown);
                    }
                    self.update_ring_timer();
                }
            }
        }
    }

    fn fallback(&mut self, notification: &ScheduledNotification) {
        // No notification service (or it refused): the tray shows it as plain text.
        let message = self.build_message(notification, &[], 0, &SoundChoice::default());
        self.state.push_event(NotifierEvent::TrayMessageRequested {
            title: message.summary,
            body: message.body,
        });
    }

    fn update_ring_timer(&mut self) {
        self.ring_timer_active = self.ringing_count() > 0;
    }
}

impl NotificationSink for DesktopNotifier {
    fn fires_when_closed(&self) -> bool {
        false
    }

    fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        self.state.schedule(notifications);
    }

    fn show_now(&mut self, notification: &ScheduledNotification) {
        if self.bus.is_none() {
            self.fallback(notification);
            return;
        }
        // The same reminder again (shown late after a re-plan): replace its notification.
        let replaces = self
            .shown
            .iter()
            .find(|(_, s)| s.notification.id == notification.id)
            .map_or(0, |(&id, _)| id);
        let capabilities = self
            .bus
            .as_ref()
            .map(|b| b.capabilities())
            .unwrap_or_default();
        let sound = self
            .state
            .sound(if notification.alarm {
                SoundKind::Alarm
            } else {
                SoundKind::Reminder
            })
            .clone();
        let message = self.build_message(notification, &capabilities, replaces, &sound);
        let looping = self.bus.as_ref().is_some_and(|b| b.rings_itself(&message));
        let ticket = self.allocate_ticket();
        let outcome = self
            .bus
            .as_mut()
            .map_or(NotifyOutcome::Immediate(0), |b| b.notify(ticket, &message));
        self.finish_or_defer(
            ticket,
            outcome,
            PendingNotify::Show {
                notification: Box::new(notification.clone()),
                looping,
            },
        );
    }
}

impl Notifier for DesktopNotifier {
    fn backend(&self) -> String {
        if let Some(bus) = self.bus.as_ref()
            && bus.is_available()
        {
            return bus.name();
        }
        if self.tray_available {
            "tray".to_owned()
        } else {
            "none".to_owned()
        }
    }

    fn can_show(&self) -> bool {
        self.bus.as_ref().is_some_and(|b| b.is_available()) || self.tray_available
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

    fn arm_timer(&mut self, notification: ScheduledNotification) -> bool {
        self.state.arm_timer(notification)
    }

    fn cancel_timer(&mut self, id: &str) {
        self.state.cancel_timer(id);
    }

    fn timers(&self) -> &[ScheduledNotification] {
        self.state.timers()
    }

    fn set_sounds(&mut self, reminder: SoundChoice, alarm: SoundChoice) {
        self.state.set_sounds(reminder, alarm);
    }

    fn sound(&self, kind: SoundKind) -> SoundChoice {
        self.state.sound(kind).clone()
    }

    fn sound_modes(&self) -> Vec<SoundMode> {
        vec![SoundMode::Default, SoundMode::Custom, SoundMode::Silent]
    }

    fn supports_sound_files(&self) -> bool {
        self.bus.as_ref().is_none_or(|b| b.supports_sound_files())
    }

    fn theme_sounds(&self) -> Vec<String> {
        self.bus
            .as_ref()
            .map_or_else(desktop_theme_sounds, |b| b.theme_sounds())
    }

    fn preview_sound(&mut self, kind: SoundKind, choice: &SoundChoice) -> bool {
        let unavailable = sound_text(SoundText::NoService);
        if !self.bus.as_ref().is_some_and(|b| b.is_available()) {
            self.state
                .push_event(NotifierEvent::ErrorOccurred(unavailable));
            return false;
        }
        let message = build_sound_preview(kind, choice, self.preview_id);
        let ticket = self.allocate_ticket();
        let outcome = self
            .bus
            .as_mut()
            .map_or(NotifyOutcome::Immediate(0), |b| b.notify(ticket, &message));
        self.finish_or_defer(
            ticket,
            outcome,
            PendingNotify::Preview {
                unavailable_message: unavailable,
            },
        );
        true
    }

    fn take_events(&mut self) -> Vec<NotifierEvent> {
        self.state.take_events()
    }
}
