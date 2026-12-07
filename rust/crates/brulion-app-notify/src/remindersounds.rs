//! Sound settings controller for `⏰` reminders and `⏰!` alarms (`remindersounds.h` /
//! `remindersounds.cpp`).
//!
//! Device-local settings persisted through the narrow [`SoundStorage`] trait under:
//! * `reminders/sound/<reminder|alarm>/mode` (`default` | `custom` | `vibrate` | `silent`)
//! * `reminders/sound/<reminder|alarm>/uri`
//! * `reminders/sound/<reminder|alarm>/title`
//!
//! Every change is pushed immediately to the attached [`Notifier`] via [`Notifier::set_sounds`],
//! and Qt signals become [`ReminderSoundsEvent`]s drained via [`ReminderSounds::take_events`].

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use brulion_qtjson::Object;

use crate::notifier::{Notifier, NotifierEvent};
use crate::soundchoice::{
    SoundChoice, SoundKind, SoundMode, is_sound_file, normalized_sound, sound_file_name,
    sound_kind_from_key, sound_kind_key, sound_mode_from_key, sound_mode_key, sound_to_json,
};

const KINDS: [SoundKind; 2] = [SoundKind::Reminder, SoundKind::Alarm];

/// Persistence seam for [`ReminderSounds`] (`AppSettings::value` / `setValue` in C++).
pub trait SoundStorage {
    /// Reads the stored string for `key` (`None` when absent).
    fn load(&self, key: &str) -> Option<String>;
    /// Persists `value` under `key`.
    fn store(&mut self, key: &str, value: &str);
}

/// Events emitted by [`ReminderSounds`] (replacing Qt signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReminderSoundsEvent {
    Changed,
    CapabilitiesChanged,
    /// `preview()` asked the notifier to play `kind` (`"reminder"` or `"alarm"`).
    PreviewRequested(String),
}

/// Sound settings model for reminders and alarms (`ReminderSounds` in `remindersounds.h`).
pub struct ReminderSounds {
    storage: Option<Rc<RefCell<dyn SoundStorage>>>,
    notifier: Option<Rc<RefCell<dyn Notifier>>>,
    reminder: SoundChoice,
    alarm: SoundChoice,
    events: Vec<ReminderSoundsEvent>,
}

impl fmt::Debug for ReminderSounds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReminderSounds")
            .field("has_storage", &self.storage.is_some())
            .field("has_notifier", &self.notifier.is_some())
            .field("reminder", &self.reminder)
            .field("alarm", &self.alarm)
            .field("pending_events", &self.events.len())
            .finish()
    }
}

impl Default for ReminderSounds {
    fn default() -> Self {
        Self::new()
    }
}

impl ReminderSounds {
    pub fn new() -> Self {
        Self {
            storage: None,
            notifier: None,
            reminder: SoundChoice::default(),
            alarm: SoundChoice::default(),
            events: Vec::new(),
        }
    }

    /// Settings key of `field` (`"mode"`, `"uri"`, `"title"`) for `kind`.
    pub fn settings_key(kind: SoundKind, field: &str) -> String {
        format!("reminders/sound/{}/{field}", sound_kind_key(kind))
    }

    /// Attaches (or clears) the persistence backend; immediately reloads choices, emits
    /// [`ReminderSoundsEvent::Changed`], and applies them to the attached notifier.
    pub fn set_storage(&mut self, storage: Option<Rc<RefCell<dyn SoundStorage>>>) {
        self.storage = storage;
        self.load_choices();
        self.events.push(ReminderSoundsEvent::Changed);
        self.apply();
    }

    /// Attaches (or clears) the platform notifier; downgrades any stored mode not offered by this
    /// platform to [`SoundMode::Default`], emits `CapabilitiesChanged` and `Changed`, and applies
    /// the choices. No-op when re-attaching the same notifier instance.
    pub fn set_notifier(&mut self, notifier: Option<Rc<RefCell<dyn Notifier>>>) {
        let same = match (&self.notifier, &notifier) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.notifier = notifier;
        let offered = self.offered_modes();
        if !offered.contains(&self.reminder.mode) {
            self.reminder.mode = SoundMode::Default;
        }
        if !offered.contains(&self.alarm.mode) {
            self.alarm.mode = SoundMode::Default;
        }
        self.events.push(ReminderSoundsEvent::CapabilitiesChanged);
        self.events.push(ReminderSoundsEvent::Changed);
        self.apply();
    }

    pub fn choice(&self, kind: SoundKind) -> SoundChoice {
        match kind {
            SoundKind::Alarm => self.alarm.clone(),
            SoundKind::Reminder => self.reminder.clone(),
        }
    }

    /// Sets, persists, and applies `choice` (normalised); returns `false` when its mode is not
    /// offered on this platform.
    pub fn set_choice(&mut self, kind: SoundKind, choice: SoundChoice) -> bool {
        let c = normalized_sound(choice);
        if !self.offers(c.mode) {
            return false;
        }
        let current = match kind {
            SoundKind::Alarm => &mut self.alarm,
            SoundKind::Reminder => &mut self.reminder,
        };
        if *current == c {
            return true;
        }
        *current = c;
        self.save_choice(kind);
        self.events.push(ReminderSoundsEvent::Changed);
        self.apply();
        true
    }

    /// `{ "mode", "uri", "title" }` of reminders.
    pub fn reminder(&self) -> Object {
        sound_to_json(&self.reminder)
    }

    /// `{ "mode", "uri", "title" }` of alarms.
    pub fn alarm(&self) -> Object {
        sound_to_json(&self.alarm)
    }

    /// Offered mode keys in display order.
    pub fn modes(&self) -> Vec<String> {
        self.offered_modes()
            .into_iter()
            .map(|m| sound_mode_key(m).to_owned())
            .collect()
    }

    pub fn system_picker(&self) -> bool {
        self.notifier
            .as_ref()
            .is_some_and(|n| n.borrow().has_system_sound_picker())
    }

    pub fn system_settings(&self) -> bool {
        self.notifier
            .as_ref()
            .is_some_and(|n| n.borrow().has_system_sound_settings())
    }

    pub fn sound_files(&self) -> bool {
        self.notifier
            .as_ref()
            .is_some_and(|n| n.borrow().supports_sound_files())
    }

    pub fn theme_sounds(&self) -> Vec<String> {
        self.notifier
            .as_ref()
            .map(|n| n.borrow().theme_sounds())
            .unwrap_or_default()
    }

    /// Selects a mode by key. `"custom"` restores a previously chosen custom sound; with none yet
    /// it changes nothing and returns `false`.
    pub fn set_mode(&mut self, kind: &str, mode: &str) -> bool {
        let (Some(k), Some(m)) = (sound_kind_from_key(kind), sound_mode_from_key(mode)) else {
            return false;
        };
        let mut c = self.choice(k);
        if m == SoundMode::Custom && c.uri.is_empty() {
            return false; // nothing chosen yet: the page opens the picker
        }
        c.mode = m;
        self.set_choice(k, c)
    }

    /// Sets `uri` as the custom sound and selects it (`title` `""` derives the file name for sound
    /// files). Rejects unoffered theme names or sound files on platforms that forbid them.
    pub fn set_custom(&mut self, kind: &str, uri: &str, title: &str) -> bool {
        let Some(k) = sound_kind_from_key(kind) else {
            return false;
        };
        let mut c = SoundChoice {
            mode: SoundMode::Custom,
            uri: uri.trim().to_owned(),
            title: brulion_qt::simplified(title),
        };
        if c.uri.is_empty() {
            return false;
        }
        let file = is_sound_file(&c.uri);
        if file && c.title.is_empty() {
            c.title = sound_file_name(&c.uri);
        }
        // Linux: a sound file or one of the offered theme sounds; Windows: one of its
        // notification sounds, no files (Android: any ringtone URI).
        let names = self.theme_sounds();
        let offered = if file {
            self.sound_files()
        } else {
            names.iter().any(|name| name == &c.uri)
        };
        if !names.is_empty() && !offered {
            return false;
        }
        self.set_choice(k, c)
    }

    /// Opens the system ringtone picker for `kind`; returns `false` when unavailable.
    pub fn pick(&mut self, kind: &str) -> bool {
        let Some(k) = sound_kind_from_key(kind) else {
            return false;
        };
        let Some(notifier) = self.notifier.as_ref() else {
            return false;
        };
        let mut n = notifier.borrow_mut();
        n.has_system_sound_picker() && n.pick_sound(k)
    }

    /// Plays the current sound of `kind` briefly; always emits
    /// [`ReminderSoundsEvent::PreviewRequested`] for valid `kind` keys.
    pub fn preview(&mut self, kind: &str) -> bool {
        let Some(k) = sound_kind_from_key(kind) else {
            return false;
        };
        self.events
            .push(ReminderSoundsEvent::PreviewRequested(kind.to_owned()));
        let choice = self.choice(k);
        self.notifier
            .as_ref()
            .is_some_and(|n| n.borrow_mut().preview_sound(k, &choice))
    }

    /// Opens the system notification settings for `kind`; returns `false` when unavailable.
    pub fn open_system_settings(&mut self, kind: &str) -> bool {
        let Some(k) = sound_kind_from_key(kind) else {
            return false;
        };
        let Some(notifier) = self.notifier.as_ref() else {
            return false;
        };
        let mut n = notifier.borrow_mut();
        n.has_system_sound_settings() && n.open_system_sound_settings(k)
    }

    /// Applies a [`NotifierEvent::SoundPicked`] answer directly.
    pub fn on_sound_picked(&mut self, kind: SoundKind, choice: SoundChoice) -> bool {
        self.set_choice(kind, choice)
    }

    /// Forwards an event emitted by `source` to this controller, ignoring events from a notifier
    /// that is no longer attached (matching Qt's disconnected `soundPicked` signal).
    pub fn handle_notifier_event(
        &mut self,
        source: &Rc<RefCell<dyn Notifier>>,
        event: &NotifierEvent,
    ) -> bool {
        let is_current = self
            .notifier
            .as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, source));
        if !is_current {
            return false;
        }
        if let NotifierEvent::SoundPicked { kind, choice } = event {
            return self.set_choice(*kind, choice.clone());
        }
        false
    }

    /// Drains pending events emitted since the last call.
    pub fn take_events(&mut self) -> Vec<ReminderSoundsEvent> {
        std::mem::take(&mut self.events)
    }

    fn load_choices(&mut self) {
        let offered = self.offered_modes();
        let has_notifier = self.notifier.is_some();
        for kind in KINDS {
            let mut c = SoundChoice::default();
            if let Some(storage) = self.storage.as_ref() {
                let s = storage.borrow();
                if let Some(mode) = s.load(&Self::settings_key(kind, "mode")) {
                    c.mode = sound_mode_from_key(&mode).unwrap_or_default();
                }
                if let Some(uri) = s.load(&Self::settings_key(kind, "uri")) {
                    c.uri = uri;
                }
                if let Some(title) = s.load(&Self::settings_key(kind, "title")) {
                    c.title = title;
                }
            }
            c = normalized_sound(c);
            if has_notifier && !offered.contains(&c.mode) {
                c.mode = SoundMode::Default;
            }
            match kind {
                SoundKind::Alarm => self.alarm = c,
                SoundKind::Reminder => self.reminder = c,
            }
        }
    }

    fn save_choice(&self, kind: SoundKind) {
        let Some(storage) = self.storage.as_ref() else {
            return;
        };
        let c = self.choice(kind);
        let mut s = storage.borrow_mut();
        s.store(&Self::settings_key(kind, "mode"), sound_mode_key(c.mode));
        s.store(&Self::settings_key(kind, "uri"), &c.uri);
        s.store(&Self::settings_key(kind, "title"), &c.title);
    }

    fn apply(&self) {
        if let Some(notifier) = self.notifier.as_ref() {
            notifier
                .borrow_mut()
                .set_sounds(self.reminder.clone(), self.alarm.clone());
        }
    }

    fn offered_modes(&self) -> Vec<SoundMode> {
        self.notifier.as_ref().map_or_else(
            || vec![SoundMode::Default, SoundMode::Silent],
            |n| n.borrow().sound_modes(),
        )
    }

    fn offers(&self, mode: SoundMode) -> bool {
        self.offered_modes().contains(&mode)
    }
}
