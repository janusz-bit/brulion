//! Windows toast notification bus state machine (`windowstoastbus.h` / `windowstoastbus.cpp`)
//! behind the narrow [`WinToastHost`] host trait (R7: no WinRT or registry I/O in the crate).
//!
//! Handles tag/id allocation, toast XML generation ([`build_toast_xml`]), generation tracking so
//! a replaced toast's late `Dismissed`/`Failed` event cannot close its replacement, keeping
//! timed-out toasts clickable in the Action Center (`reason == 1`), and clearing history on quit.

use std::collections::BTreeMap;
use std::fmt;

use crate::desktop::{BusEvent, DesktopNotification, NotificationBus, NotifyOutcome};
use crate::toastxml::{
    ToastSetting, build_toast_xml, parse_toast_arguments, toast_loops_its_sound, toasts_allowed,
    windows_toast_sounds,
};

/// Toast history group name used for Brulion's notifications on Windows.
pub const WIN_TOAST_GROUP: &str = "brulion";

/// Narrow host trait abstracting WinRT `ToastNotificationManager` / `ToastNotifier` / `History`
/// and the `AppUserModelId` registry check.
pub trait WinToastHost {
    /// True when the WinRT `ToastNotifier` was created successfully.
    fn has_notifier(&self) -> bool;
    /// True when `app_user_model_id` is registered under
    /// `HKCU\Software\Classes\AppUserModelId`.
    fn is_aumid_registered(&self, app_user_model_id: &str) -> bool;
    /// Current `ToastNotifier::Setting()` ([`ToastSetting::Unknown`] if WinRT threw
    /// `ERROR_NOT_FOUND` before the app's first toast).
    fn notifier_setting(&self) -> ToastSetting;
    /// Displays toast `xml` with `tag` and `group`.
    fn show_toast(&mut self, tag: &str, group: &str, xml: &str) -> Result<(), String>;
    /// Removes toast `(tag, group)` from Action Center history.
    fn remove_toast(&mut self, tag: &str, group: &str) -> Result<(), String>;
    /// Clears all of this app's toasts from Action Center history.
    fn clear_history(&mut self) -> Result<(), String>;
    /// Returns tags of this app's toasts currently in Action Center history.
    fn history_tags(&self) -> Vec<String>;
}

/// Pure state machine of `WindowsToastBus`.
pub struct WindowsToastBus {
    host: Box<dyn WinToastHost>,
    app_user_model_id: String,
    last_error: String,
    last_id: u32,
    generation: u64,
    shown: BTreeMap<u32, u64>,
    events: Vec<BusEvent>,
}

impl fmt::Debug for WindowsToastBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WindowsToastBus")
            .field("app_user_model_id", &self.app_user_model_id)
            .field("last_error", &self.last_error)
            .field("last_id", &self.last_id)
            .field("shown_count", &self.shown.len())
            .finish_non_exhaustive()
    }
}

impl WindowsToastBus {
    pub fn new(app_user_model_id: impl Into<String>, host: Box<dyn WinToastHost>) -> Self {
        Self {
            host,
            app_user_model_id: app_user_model_id.into(),
            last_error: String::new(),
            last_id: 0,
            generation: 0,
            shown: BTreeMap::new(),
            events: Vec::new(),
        }
    }

    pub fn app_user_model_id(&self) -> &str {
        &self.app_user_model_id
    }

    /// Why the last call failed (`""` after a successful `notify`).
    pub fn last_error(&self) -> &str {
        &self.last_error
    }

    /// Removes every toast of this app from the screen and Action Center.
    pub fn clear_all(&mut self) {
        self.shown.clear();
        if !self.host.has_notifier() {
            return;
        }
        if let Err(error) = self.host.clear_history() {
            self.last_error = error;
        }
    }

    /// Tags of this app's toasts currently in Action Center history.
    pub fn history_tags(&self) -> Vec<String> {
        self.host.history_tags()
    }

    /// The active generation counter of a shown toast `id` (passed back to `on_dismissed` /
    /// `on_failed` so replaced toasts ignore stale WinRT callbacks).
    pub fn generation_of(&self, id: u32) -> Option<u64> {
        self.shown.get(&id).copied()
    }

    /// Handles WinRT `ToastNotification::Activated` arguments.
    pub fn on_activated(&mut self, arguments: &str) -> Option<BusEvent> {
        let activation = parse_toast_arguments(arguments);
        if !activation.valid {
            log::warn!(
                target: "brulion.reminders",
                "Ignoring a malformed toast activation"
            );
            return None;
        }
        let event = BusEvent::ActionInvoked {
            id: activation.id,
            action: activation.action,
        };
        self.events.push(event.clone());
        Some(event)
    }

    /// Handles WinRT `ToastNotification::Dismissed`: `reason` `1` = TimedOut (ignored so the
    /// toast remains clickable in Action Center), `2` = UserCanceled, `3` = ApplicationHidden,
    /// `4` = other. Stale generations are ignored.
    pub fn on_dismissed(&mut self, id: u32, generation: u64, reason: u32) -> Option<BusEvent> {
        if self.shown.get(&id).copied() != Some(generation) {
            return None; // replaced or closed meanwhile
        }
        // Timed out: it waits in the Action Center, where a click still opens the note.
        if reason == 1 {
            return None;
        }
        self.shown.remove(&id);
        let event = BusEvent::NotificationClosed { id, reason };
        self.events.push(event.clone());
        Some(event)
    }

    /// Handles WinRT `ToastNotification::Failed`. Stale generations are ignored.
    pub fn on_failed(&mut self, id: u32, generation: u64, error: &str) -> Option<BusEvent> {
        if self.shown.get(&id).copied() != Some(generation) {
            return None;
        }
        self.last_error = error.to_owned();
        log::warn!(
            target: "brulion.reminders",
            "Windows notification failed: {error}"
        );
        self.shown.remove(&id);
        let event = BusEvent::NotificationClosed { id, reason: 4 };
        self.events.push(event.clone());
        Some(event)
    }

    /// Drains queued [`BusEvent`]s for [`crate::desktop::DesktopNotifier::handle_bus_event`].
    pub fn take_events(&mut self) -> Vec<BusEvent> {
        std::mem::take(&mut self.events)
    }
}

impl NotificationBus for WindowsToastBus {
    fn is_available(&self) -> bool {
        if !self.host.has_notifier() {
            return false;
        }
        let registered = !self.app_user_model_id.is_empty()
            && self.host.is_aumid_registered(&self.app_user_model_id);
        toasts_allowed(registered, self.host.notifier_setting())
    }

    fn capabilities(&self) -> Vec<String> {
        // No "body-markup": toast text is never markup (build_toast_xml escapes everything).
        vec![
            "actions".to_owned(),
            "body".to_owned(),
            "sound".to_owned(),
            "persistence".to_owned(),
        ]
    }

    fn name(&self) -> String {
        "toast".to_owned()
    }

    fn theme_sounds(&self) -> Vec<String> {
        windows_toast_sounds()
    }

    fn supports_sound_files(&self) -> bool {
        false
    }

    fn rings_itself(&self, notification: &DesktopNotification) -> bool {
        toast_loops_its_sound(notification)
    }

    fn notify(&mut self, _ticket: u64, notification: &DesktopNotification) -> NotifyOutcome {
        let id = if notification.replaces_id != 0 {
            notification.replaces_id
        } else {
            self.last_id = self.last_id.wrapping_add(1);
            if self.last_id == 0 {
                self.last_id = 1;
            }
            self.last_id
        };
        if !self.is_available() {
            return NotifyOutcome::Immediate(0);
        }
        let xml = build_toast_xml(notification, id);
        let tag = id.to_string();
        self.shown.remove(&id);
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.shown.insert(id, generation);
        match self.host.show_toast(&tag, WIN_TOAST_GROUP, &xml) {
            Ok(()) => {
                self.last_error.clear();
                NotifyOutcome::Immediate(id)
            }
            Err(error) => {
                self.shown.remove(&id);
                self.last_error = error;
                log::warn!(
                    target: "brulion.reminders",
                    "Windows notification not shown: {}",
                    self.last_error
                );
                NotifyOutcome::Immediate(0)
            }
        }
    }

    fn close(&mut self, id: u32) {
        self.shown.remove(&id);
        if let Err(error) = self.host.remove_toast(&id.to_string(), WIN_TOAST_GROUP) {
            self.last_error = error;
        }
    }
}
