//! In-memory fakes for testing notification logic without OS services, timers, or I/O.

use std::cell::{Ref, RefCell, RefMut};
use std::collections::BTreeMap;
use std::rc::Rc;

use brulion_qtjson::{Object, Value};
use brulion_reminders::{Clock, NotificationSink, ScheduledNotification};
use jiff::{SignedDuration, ZonedDateTime};

use crate::android::{AndroidBridge, AndroidScheduleResult};
use crate::dbus::DBusTransport;
use crate::desktop::{DesktopNotification, NotificationBus, NotifyOutcome};
use crate::notifier::{Notifier, NotifierEvent, NotifierState};
use crate::remindersounds::SoundStorage;
use crate::soundchoice::{SoundChoice, SoundKind, SoundMode, desktop_theme_sounds};
use crate::toastxml::{ToastSetting, toast_loops_its_sound, windows_toast_sounds};
use crate::web::{WebNotificationHost, WebPermission};
use crate::wintoast::WinToastHost;

/// Mutable wall clock for deterministic tests.
#[derive(Debug, Clone)]
pub struct FakeClock(Rc<RefCell<ZonedDateTime>>);

impl FakeClock {
    pub fn new(start: ZonedDateTime) -> Self {
        Self(Rc::new(RefCell::new(start)))
    }

    pub fn now(&self) -> ZonedDateTime {
        self.0.borrow().clone()
    }

    pub fn set(&self, time: ZonedDateTime) {
        *self.0.borrow_mut() = time;
    }

    pub fn advance_secs(&self, secs: i64) {
        let next = self
            .0
            .borrow()
            .checked_add(SignedDuration::from_secs(secs))
            .expect("valid test clock advance");
        *self.0.borrow_mut() = next;
    }

    pub fn clock(&self) -> Clock {
        let cell = self.0.clone();
        Box::new(move || cell.borrow().clone())
    }
}

/// Inner state of [`FakeBus`].
#[derive(Debug, Clone)]
pub struct FakeBusState {
    pub available: bool,
    pub fail: bool,
    /// When `true`, `notify` returns [`NotifyOutcome::Pending`] and pushes `(ticket, planned_id)`
    /// into `pending_tickets` instead of completing synchronously.
    pub async_mode: bool,
    pub caps: Vec<String>,
    pub sent: Vec<DesktopNotification>,
    pub closed: Vec<u32>,
    pub next_id: u32,
    pub bus_name: String,
    pub sounds: Vec<String>,
    pub sound_files: bool,
    pub self_ringing: bool,
    pub pending_tickets: Vec<(u64, u32)>,
}

impl Default for FakeBusState {
    fn default() -> Self {
        Self {
            available: true,
            fail: false,
            async_mode: false,
            caps: vec![
                "actions".to_owned(),
                "body".to_owned(),
                "body-markup".to_owned(),
            ],
            sent: Vec::new(),
            closed: Vec::new(),
            next_id: 100,
            bus_name: "dbus".to_owned(),
            sounds: desktop_theme_sounds(),
            sound_files: true,
            self_ringing: false,
            pending_tickets: Vec::new(),
        }
    }
}

/// Shared handle to an in-memory [`NotificationBus`] recording every call.
#[derive(Debug, Clone, Default)]
pub struct FakeBus(Rc<RefCell<FakeBusState>>);

impl FakeBus {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a [`FakeBus`] configured like `WindowsToastBus` (`"toast"`, Windows notification
    /// sounds, no sound files, self-ringing looping alarm toasts, no `"body-markup"`).
    pub fn windows_like() -> Self {
        let bus = Self::new();
        {
            let mut s = bus.borrow_mut();
            s.bus_name = "toast".to_owned();
            s.sounds = windows_toast_sounds();
            s.sound_files = false;
            s.self_ringing = true;
            s.caps = vec![
                "actions".to_owned(),
                "body".to_owned(),
                "sound".to_owned(),
                "persistence".to_owned(),
            ];
        }
        bus
    }

    pub fn borrow(&self) -> Ref<'_, FakeBusState> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> RefMut<'_, FakeBusState> {
        self.0.borrow_mut()
    }

    pub fn boxed(&self) -> Box<dyn NotificationBus> {
        Box::new(self.clone())
    }
}

impl NotificationBus for FakeBus {
    fn is_available(&self) -> bool {
        self.0.borrow().available
    }

    fn capabilities(&self) -> Vec<String> {
        self.0.borrow().caps.clone()
    }

    fn name(&self) -> String {
        self.0.borrow().bus_name.clone()
    }

    fn theme_sounds(&self) -> Vec<String> {
        self.0.borrow().sounds.clone()
    }

    fn supports_sound_files(&self) -> bool {
        self.0.borrow().sound_files
    }

    fn rings_itself(&self, notification: &DesktopNotification) -> bool {
        self.0.borrow().self_ringing && toast_loops_its_sound(notification)
    }

    fn notify(&mut self, ticket: u64, notification: &DesktopNotification) -> NotifyOutcome {
        let mut s = self.0.borrow_mut();
        s.sent.push(notification.clone());
        let id = if s.fail {
            0
        } else if notification.replaces_id != 0 {
            notification.replaces_id
        } else {
            s.next_id += 1;
            s.next_id
        };
        if s.async_mode {
            s.pending_tickets.push((ticket, id));
            NotifyOutcome::Pending
        } else {
            NotifyOutcome::Immediate(id)
        }
    }

    fn close(&mut self, id: u32) {
        self.0.borrow_mut().closed.push(id);
    }
}

/// Configurable fake [`Notifier`] for testing [`crate::remindersounds::ReminderSounds`].
#[derive(Debug, Clone)]
pub struct FakeNotifier {
    pub modes: Vec<SoundMode>,
    pub picker: bool,
    pub files: bool,
    pub themes: Vec<String>,
    pub applied: usize,
    pub picks: Vec<SoundKind>,
    pub previews: Vec<(SoundKind, SoundChoice)>,
    pub settings_opened: Vec<SoundKind>,
    state: NotifierState,
}

impl Default for FakeNotifier {
    fn default() -> Self {
        Self {
            modes: vec![
                SoundMode::Default,
                SoundMode::Custom,
                SoundMode::VibrateOnly,
                SoundMode::Silent,
            ],
            picker: true,
            files: true,
            themes: Vec::new(),
            applied: 0,
            picks: Vec::new(),
            previews: Vec::new(),
            settings_opened: Vec::new(),
            state: NotifierState::new(),
        }
    }
}

impl FakeNotifier {
    pub fn new() -> Self {
        Self::default()
    }

    /// Simulates a ringtone picker response, recording and returning [`NotifierEvent::SoundPicked`].
    pub fn answer(&mut self, kind: SoundKind, choice: SoundChoice) -> NotifierEvent {
        let event = NotifierEvent::SoundPicked { kind, choice };
        self.state.push_event(event.clone());
        event
    }
}

impl NotificationSink for FakeNotifier {
    fn fires_when_closed(&self) -> bool {
        true
    }

    fn schedule(&mut self, notifications: &[ScheduledNotification]) {
        self.state.schedule(notifications);
    }

    fn show_now(&mut self, _notification: &ScheduledNotification) {}
}

impl Notifier for FakeNotifier {
    fn backend(&self) -> String {
        "fake".to_owned()
    }

    fn can_show(&self) -> bool {
        true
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
        self.applied += 1;
    }

    fn sound(&self, kind: SoundKind) -> SoundChoice {
        self.state.sound(kind).clone()
    }

    fn sound_modes(&self) -> Vec<SoundMode> {
        self.modes.clone()
    }

    fn has_system_sound_picker(&self) -> bool {
        self.picker
    }

    fn has_system_sound_settings(&self) -> bool {
        self.picker
    }

    fn supports_sound_files(&self) -> bool {
        !self.picker && self.files
    }

    fn theme_sounds(&self) -> Vec<String> {
        self.themes.clone()
    }

    fn pick_sound(&mut self, kind: SoundKind) -> bool {
        self.picks.push(kind);
        true
    }

    fn preview_sound(&mut self, kind: SoundKind, choice: &SoundChoice) -> bool {
        self.previews.push((kind, choice.clone()));
        choice.mode != SoundMode::Silent
    }

    fn open_system_sound_settings(&mut self, kind: SoundKind) -> bool {
        self.settings_opened.push(kind);
        true
    }

    fn take_events(&mut self) -> Vec<NotifierEvent> {
        self.state.take_events()
    }
}

/// In-memory [`SoundStorage`] backed by a sorted map.
#[derive(Debug, Clone, Default)]
pub struct MemorySoundStorage {
    pub values: BTreeMap<String, String>,
}

impl MemorySoundStorage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.values.insert(key.into(), value.into());
    }
}

impl SoundStorage for MemorySoundStorage {
    fn load(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }

    fn store(&mut self, key: &str, value: &str) {
        self.values.insert(key.to_owned(), value.to_owned());
    }
}

/// Inner state of [`FakeAndroidBridge`].
#[derive(Debug, Clone)]
pub struct FakeAndroidBridgeState {
    pub permission: bool,
    pub schedule_result: AndroidScheduleResult,
    pub timer_result: AndroidScheduleResult,
    pub sounds_answer: Object,
    pub pick_ok: bool,
    pub preview_ok: bool,
    pub background_answer: Object,
    pub background_status: Object,
    pub done_queues: BTreeMap<String, Vec<Value>>,
    pub scheduled_payloads: Vec<Vec<Value>>,
    pub scheduled_timers: Vec<Object>,
    pub cancelled_timers: Vec<i32>,
    pub applied_sounds: Vec<Object>,
    pub picks: Vec<(i32, Object)>,
    pub previews: Vec<Object>,
    pub opened_settings: Vec<i32>,
    pub background_targets: Vec<Object>,
}

impl Default for FakeAndroidBridgeState {
    fn default() -> Self {
        let mut ok_sounds = Object::new();
        ok_sounds.insert("ok", true);
        let mut ok_bg = Object::new();
        ok_bg.insert("interval", 15);
        Self {
            permission: true,
            schedule_result: AndroidScheduleResult {
                ok: true,
                scheduled: 1,
                exact: true,
                error: String::new(),
            },
            timer_result: AndroidScheduleResult {
                ok: true,
                scheduled: 1,
                exact: true,
                error: String::new(),
            },
            sounds_answer: ok_sounds,
            pick_ok: true,
            preview_ok: true,
            background_answer: ok_bg,
            background_status: Object::new(),
            done_queues: BTreeMap::new(),
            scheduled_payloads: Vec::new(),
            scheduled_timers: Vec::new(),
            cancelled_timers: Vec::new(),
            applied_sounds: Vec::new(),
            picks: Vec::new(),
            previews: Vec::new(),
            opened_settings: Vec::new(),
            background_targets: Vec::new(),
        }
    }
}

/// Shared handle to an in-memory [`AndroidBridge`].
#[derive(Debug, Clone, Default)]
pub struct FakeAndroidBridge(Rc<RefCell<FakeAndroidBridgeState>>);

impl FakeAndroidBridge {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn borrow(&self) -> Ref<'_, FakeAndroidBridgeState> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> RefMut<'_, FakeAndroidBridgeState> {
        self.0.borrow_mut()
    }

    pub fn boxed(&self) -> Box<dyn AndroidBridge> {
        Box::new(self.clone())
    }
}

impl AndroidBridge for FakeAndroidBridge {
    fn notification_permission(&self) -> bool {
        self.0.borrow().permission
    }

    fn schedule_reminders(&mut self, payload: &[Value]) -> AndroidScheduleResult {
        let mut s = self.0.borrow_mut();
        s.scheduled_payloads.push(payload.to_vec());
        s.schedule_result.clone()
    }

    fn schedule_timer(&mut self, item: &Object) -> AndroidScheduleResult {
        let mut s = self.0.borrow_mut();
        s.scheduled_timers.push(item.clone());
        s.timer_result.clone()
    }

    fn cancel_timer(&mut self, native_id: i32) {
        self.0.borrow_mut().cancelled_timers.push(native_id);
    }

    fn set_reminder_sounds(&mut self, settings: &Object) -> Object {
        let mut s = self.0.borrow_mut();
        s.applied_sounds.push(settings.clone());
        s.sounds_answer.clone()
    }

    fn pick_sound(&mut self, kind_code: i32, current: &Object) -> bool {
        let mut s = self.0.borrow_mut();
        s.picks.push((kind_code, current.clone()));
        s.pick_ok
    }

    fn preview_sound(&mut self, payload: &Object) -> bool {
        let mut s = self.0.borrow_mut();
        s.previews.push(payload.clone());
        s.preview_ok
    }

    fn open_sound_settings(&mut self, kind_code: i32) {
        self.0.borrow_mut().opened_settings.push(kind_code);
    }

    fn take_done_requests(&mut self, vault: &str) -> Vec<Value> {
        self.0
            .borrow_mut()
            .done_queues
            .remove(vault)
            .unwrap_or_default()
    }

    fn set_background_check(&mut self, target: &Object) -> Object {
        let mut s = self.0.borrow_mut();
        s.background_targets.push(target.clone());
        s.background_answer.clone()
    }

    fn background_check_status(&self) -> Object {
        self.0.borrow().background_status.clone()
    }
}

/// Inner state of [`FakeDBusTransport`].
#[derive(Debug, Clone)]
pub struct FakeDBusTransportState {
    pub connected: bool,
    pub capability_tickets: Vec<u64>,
    pub notified: Vec<(u64, DesktopNotification)>,
    pub closed: Vec<u32>,
}

impl Default for FakeDBusTransportState {
    fn default() -> Self {
        Self {
            connected: true,
            capability_tickets: Vec::new(),
            notified: Vec::new(),
            closed: Vec::new(),
        }
    }
}

/// Shared handle to an in-memory [`DBusTransport`].
#[derive(Debug, Clone, Default)]
pub struct FakeDBusTransport(Rc<RefCell<FakeDBusTransportState>>);

impl FakeDBusTransport {
    pub fn new(connected: bool) -> Self {
        let t = Self::default();
        t.borrow_mut().connected = connected;
        t
    }

    pub fn borrow(&self) -> Ref<'_, FakeDBusTransportState> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> RefMut<'_, FakeDBusTransportState> {
        self.0.borrow_mut()
    }

    pub fn boxed(&self) -> Box<dyn DBusTransport> {
        Box::new(self.clone())
    }
}

impl DBusTransport for FakeDBusTransport {
    fn is_connected(&self) -> bool {
        self.0.borrow().connected
    }

    fn get_capabilities(&mut self, ticket: u64) {
        self.0.borrow_mut().capability_tickets.push(ticket);
    }

    fn notify(&mut self, ticket: u64, notification: &DesktopNotification) {
        self.0
            .borrow_mut()
            .notified
            .push((ticket, notification.clone()));
    }

    fn close_notification(&mut self, id: u32) {
        self.0.borrow_mut().closed.push(id);
    }
}

/// Inner state of [`FakeWinToastHost`].
#[derive(Debug, Clone)]
pub struct FakeWinToastHostState {
    pub has_notifier: bool,
    pub registered_aumids: Vec<String>,
    pub setting: ToastSetting,
    pub show_error: Option<String>,
    /// Recorded `(tag, group, xml)` passed to `show_toast`.
    pub shown_toasts: Vec<(String, String, String)>,
    /// Active `(tag, group)` entries in the simulated Action Center.
    pub history: Vec<(String, String)>,
    pub removed: Vec<(String, String)>,
    pub cleared_count: usize,
}

impl Default for FakeWinToastHostState {
    fn default() -> Self {
        Self {
            has_notifier: true,
            registered_aumids: Vec::new(),
            setting: ToastSetting::Enabled,
            show_error: None,
            shown_toasts: Vec::new(),
            history: Vec::new(),
            removed: Vec::new(),
            cleared_count: 0,
        }
    }
}

/// Shared handle to an in-memory [`WinToastHost`].
#[derive(Debug, Clone, Default)]
pub struct FakeWinToastHost(Rc<RefCell<FakeWinToastHostState>>);

impl FakeWinToastHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn borrow(&self) -> Ref<'_, FakeWinToastHostState> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> RefMut<'_, FakeWinToastHostState> {
        self.0.borrow_mut()
    }

    pub fn boxed(&self) -> Box<dyn WinToastHost> {
        Box::new(self.clone())
    }
}

impl WinToastHost for FakeWinToastHost {
    fn has_notifier(&self) -> bool {
        self.0.borrow().has_notifier
    }

    fn is_aumid_registered(&self, app_user_model_id: &str) -> bool {
        self.0
            .borrow()
            .registered_aumids
            .iter()
            .any(|id| id == app_user_model_id)
    }

    fn notifier_setting(&self) -> ToastSetting {
        self.0.borrow().setting
    }

    fn show_toast(&mut self, tag: &str, group: &str, xml: &str) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        if let Some(err) = s.show_error.clone() {
            return Err(err);
        }
        s.shown_toasts
            .push((tag.to_owned(), group.to_owned(), xml.to_owned()));
        s.history.retain(|(t, g)| !(t == tag && g == group));
        s.history.push((tag.to_owned(), group.to_owned()));
        Ok(())
    }

    fn remove_toast(&mut self, tag: &str, group: &str) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.removed.push((tag.to_owned(), group.to_owned()));
        s.history.retain(|(t, g)| !(t == tag && g == group));
        Ok(())
    }

    fn clear_history(&mut self) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.cleared_count += 1;
        s.history.clear();
        Ok(())
    }

    fn history_tags(&self) -> Vec<String> {
        self.0
            .borrow()
            .history
            .iter()
            .map(|(tag, _)| tag.clone())
            .collect()
    }
}

/// One browser notification recorded by [`FakeWebHost`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebShownNotification {
    pub id: String,
    pub title: String,
    pub body: String,
    pub path: String,
    pub line: Option<usize>,
    pub alarm: bool,
    pub silent: bool,
}

/// Inner state of [`FakeWebHost`].
#[derive(Debug, Clone)]
pub struct FakeWebHostState {
    pub permission: WebPermission,
    pub shown: Vec<WebShownNotification>,
    pub tones: Vec<bool>,
}

impl Default for FakeWebHostState {
    fn default() -> Self {
        Self {
            permission: WebPermission::Granted,
            shown: Vec::new(),
            tones: Vec::new(),
        }
    }
}

/// Shared handle to an in-memory [`WebNotificationHost`].
#[derive(Debug, Clone, Default)]
pub struct FakeWebHost(Rc<RefCell<FakeWebHostState>>);

impl FakeWebHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn borrow(&self) -> Ref<'_, FakeWebHostState> {
        self.0.borrow()
    }

    pub fn borrow_mut(&self) -> RefMut<'_, FakeWebHostState> {
        self.0.borrow_mut()
    }

    pub fn boxed(&self) -> Box<dyn WebNotificationHost> {
        Box::new(self.clone())
    }
}

impl WebNotificationHost for FakeWebHost {
    fn permission(&self) -> WebPermission {
        self.0.borrow().permission
    }

    fn show_now(
        &mut self,
        id: &str,
        title: &str,
        body: &str,
        path: &str,
        line: Option<usize>,
        alarm: bool,
        silent: bool,
    ) -> bool {
        let mut s = self.0.borrow_mut();
        if s.permission != WebPermission::Granted {
            return false;
        }
        s.shown.push(WebShownNotification {
            id: id.to_owned(),
            title: title.to_owned(),
            body: body.to_owned(),
            path: path.to_owned(),
            line,
            alarm,
            silent,
        });
        true
    }

    fn play_tone(&mut self, alarm: bool) {
        self.0.borrow_mut().tones.push(alarm);
    }
}
