//! Browser notification adapter (`wasmnotifiersink.h` / `wasmnotifiersink.cpp`) behind the
//! narrow [`WebNotificationHost`] trait (R7: no Web API / Emscripten calls in the crate).

use std::fmt;

use brulion_reminders::{NotificationSink, ScheduledNotification};

use crate::notifier::{Notifier, NotifierEvent, NotifierState, SoundText, sound_text};
use crate::soundchoice::{SoundChoice, SoundKind, SoundMode};

/// Browser Notification API permission state (`platform::WasmNotifier::Permission`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WebPermission {
    Default,
    Granted,
    Denied,
}

/// Narrow host trait abstracting the browser's `Notification` API and Web Audio tone playback
/// (`platform::WasmNotifier` / WebAssembly frontend bridge).
pub trait WebNotificationHost {
    fn permission(&self) -> WebPermission;
    #[allow(clippy::too_many_arguments)]
    fn show_now(
        &mut self,
        id: &str,
        title: &str,
        body: &str,
        path: &str,
        line: Option<usize>,
        alarm: bool,
        silent: bool,
    ) -> bool;
    fn play_tone(&mut self, alarm: bool);
}

/// Browser reminder and alarm notifier (`WasmNotifierSink` in `wasmnotifiersink.h`).
///
/// Browsers deliver nothing once the page is closed (`fires_when_closed() == false`). Sounds offer
/// only [`SoundMode::Default`] and [`SoundMode::Silent`]; alarms with the default sound also play
/// an in-page Web Audio tone.
pub struct WebNotifierSink {
    state: NotifierState,
    host: Box<dyn WebNotificationHost>,
}

impl fmt::Debug for WebNotifierSink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebNotifierSink")
            .field("permission", &self.host.permission())
            .field("scheduled_count", &self.state.scheduled().len())
            .field("timers_count", &self.state.timers().len())
            .finish_non_exhaustive()
    }
}

impl WebNotifierSink {
    pub fn new(host: Box<dyn WebNotificationHost>) -> Self {
        Self {
            state: NotifierState::new(),
            host,
        }
    }

    /// Inbound callback when the user clicks a browser notification (`WasmNotifier::activated`).
    /// Empty `path` (such as clicking a sound preview) is ignored.
    pub fn on_activated(&mut self, path: &str, line: usize) {
        if !path.is_empty() {
            self.state.push_event(NotifierEvent::Activated {
                path: path.to_owned(),
                line,
            });
        }
    }
}

impl NotificationSink for WebNotifierSink {
    fn fires_when_closed(&self) -> bool {
        false
    }

    fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        self.state.schedule(notifications);
    }

    fn show_now(&mut self, n: &ScheduledNotification) {
        let tone = self.state.sound(if n.alarm {
            SoundKind::Alarm
        } else {
            SoundKind::Reminder
        });
        let silent = matches!(tone.mode, SoundMode::Silent | SoundMode::VibrateOnly);
        if n.alarm && !silent {
            self.host.play_tone(true);
        }
        let title = if n.alarm {
            format!("⏰ {}", n.title)
        } else {
            n.title.clone()
        };
        if !self.host.show_now(
            &n.id,
            &title,
            &n.body,
            &n.path,
            Some(n.line),
            n.alarm,
            silent,
        ) {
            log::info!(
                target: "brulion.notify.web",
                "Browser notification not shown (no permission)"
            );
        }
    }
}

impl Notifier for WebNotifierSink {
    fn backend(&self) -> String {
        "browser".to_owned()
    }

    fn can_show(&self) -> bool {
        self.host.permission() == WebPermission::Granted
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

    fn preview_sound(&mut self, kind: SoundKind, choice: &SoundChoice) -> bool {
        let silent = matches!(choice.mode, SoundMode::Silent | SoundMode::VibrateOnly);
        if kind == SoundKind::Alarm {
            if !silent {
                self.host.play_tone(true);
            }
            return !silent;
        }
        // Reminders sound as the browser's notifications do: show a sample.
        if !self.host.show_now(
            "brulion-sound-sample",
            &sound_text(SoundText::ReminderSample),
            &sound_text(SoundText::ReminderSampleBody),
            "",
            None,
            false,
            silent,
        ) {
            self.state
                .push_event(NotifierEvent::ErrorOccurred(sound_text(
                    SoundText::BrowserRefused,
                )));
            return false;
        }
        true
    }

    fn take_events(&mut self) -> Vec<NotifierEvent> {
        self.state.take_events()
    }
}
