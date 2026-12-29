//! Shared fixtures and mock `AppHostBridge` for reaction, timer, and notification tests.

use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use brulion_extensions::events::Origin;
use brulion_extensions::{Variant, VariantMap};
use tempfile::tempdir;

use crate::extension_timers::{
    EndedExtensionTimer, ExtNotificationEventDto, ExtTimersEventDto, TimerArmRequest,
};
use crate::reactions::News;

use super::super::EnabledMap;
use super::super::app_bridge::{AppHostBridge, DeviceSettingOutcome, PendingAppAction};
use super::super::calls::ReactionRound;
use super::super::dto::ExtConsoleLineDto;
use super::super::session::{SharedVmState, VmNotebook, VmSession};
use super::approve;

// ---- reactions (`brulion.on`, docs/EXTENSIONS.md "Hooks") -----------------------------------

/// The text of the console that begins with `begins` in every language, with `args`: which one is
/// set is the whole process's, and other tests set it.
pub(super) fn in_every_language(begins: &str, args: &[&str]) -> Vec<String> {
    let keys = brulion_tr::source_keys(include_str!("../../reactions.rs"));
    let key = keys.iter().find(|key| key.text.starts_with(begins));
    let key = key.expect("a text of reactions.rs");
    let translated = brulion_tr::CatalogLanguage::ALL
        .into_iter()
        .filter_map(|language| key.translation(language).map(str::to_owned));
    std::iter::once(key.text.clone())
        .chain(translated)
        .map(|text| {
            let with =
                |text: String, (n, arg): (usize, &&str)| text.replace(&format!("%{}", n + 1), arg);
            args.iter().enumerate().fold(text, with)
        })
        .collect()
}

/// Writes what each event says of itself to the console, one line for each: `key=value; …`.
pub(super) const LISTENER: &str = r#"
local function told(e)
local keys = {}
for key in e do table.insert(keys, key) end
table.sort(keys)
for i, key in keys do
    local value = e[key]
    keys[i] = key .. "=" .. (if type(value) == "table" then table.concat(value, "+") else tostring(value))
end
return table.concat(keys, "; ")
end
for _, event in { "save", "change", "task", "journal", "open", "day", "timer", "route" } do
brulion.on(event, function(e) return event .. ": " .. told(e) end)
end
brulion.command("start", function() brulion.timer(1, { label = "Sesja żółwia" }) end)
"#;

#[derive(Default)]
pub(super) struct RecordedBridgeState {
    pub(super) locked: bool,
    pub(super) notifications_enabled: bool,
    pub(super) available: bool,
    pub(super) delivered_os: bool,
    pub(super) native_exact_alarms: bool,
    pub(super) delivered_notifications: Vec<ExtNotificationEventDto>,
    pub(super) timer_updates: Vec<ExtTimersEventDto>,
    pub(super) armed_alarms: Vec<TimerArmRequest>,
    pub(super) cancelled_alarms: Vec<String>,
    pub(super) ended_timers: Vec<EndedExtensionTimer>,
}

#[derive(Clone)]
pub(super) struct TestAppHostBridge(Arc<Mutex<RecordedBridgeState>>);

impl TestAppHostBridge {
    pub(super) fn new() -> Self {
        Self(Arc::new(Mutex::new(RecordedBridgeState {
            notifications_enabled: true,
            available: true,
            delivered_os: true,
            ..RecordedBridgeState::default()
        })))
    }

    pub(super) fn state(&self) -> std::sync::MutexGuard<'_, RecordedBridgeState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl AppHostBridge for TestAppHostBridge {
    fn app_state(&self, _locale: &str) -> Result<VariantMap, String> {
        Ok(VariantMap::new())
    }

    fn app_commands(&self) -> Result<Vec<VariantMap>, String> {
        Ok(Vec::new())
    }

    fn app_device_settings(&self) -> Result<Vec<Variant>, String> {
        Ok(Vec::new())
    }

    fn app_get_device_setting(&self, _key: &str) -> Result<Option<Variant>, String> {
        Ok(None)
    }

    fn app_set_device_setting(
        &self,
        _key: &str,
        _value: &Variant,
    ) -> Result<DeviceSettingOutcome, String> {
        Ok(DeviceSettingOutcome::NotFound)
    }

    fn apply_app_actions(&self, _actions: Vec<PendingAppAction>) -> Result<(), String> {
        Ok(())
    }

    fn is_locked(&self) -> bool {
        self.state().locked
    }

    fn extension_notifications_enabled(&self) -> bool {
        self.state().notifications_enabled
    }

    fn can_deliver_notifications(&self) -> bool {
        self.state().available
    }

    fn deliver_extension_notification(
        &self,
        delivery: &ExtNotificationEventDto,
    ) -> Result<bool, String> {
        let mut st = self.state();
        if st.locked {
            return Err("locked".to_owned());
        }
        if !st.notifications_enabled {
            return Err("turned off".to_owned());
        }
        if !st.available {
            return Err("not available here".to_owned());
        }
        let delivered_os = st.delivered_os;
        let mut recorded = delivery.clone();
        recorded.delivered_os = delivered_os;
        st.delivered_notifications.push(recorded);
        Ok(delivered_os)
    }

    fn emit_timers_update(&self, event: &ExtTimersEventDto) {
        self.state().timer_updates.push(event.clone());
    }

    fn arm_platform_timer(&self, req: &TimerArmRequest) -> bool {
        let mut st = self.state();
        st.armed_alarms.push(req.clone());
        st.native_exact_alarms
    }

    fn cancel_platform_timer(&self, notification_id: &str) {
        self.state()
            .cancelled_alarms
            .push(notification_id.to_owned());
    }

    fn deliver_timer_ended(&self, ended: &EndedExtensionTimer) {
        let mut st = self.state();
        if ended.late && !ended.native_armed {
            st.cancelled_alarms.push(ended.notification_id.clone());
        }
        st.ended_timers.push(ended.clone());
    }
}

/// The session of a notebook whose extension pages are approved and switched on.
pub(super) struct Notebook {
    pub(super) session: VmSession,
    pub(super) dir: tempfile::TempDir,
    pub(super) bridge: TestAppHostBridge,
    /// The console's lines read so far.
    pub(super) read: u64,
}

impl Notebook {
    /// `pages`: the name, the permissions and the code of each.
    pub(super) fn new(pages: &[(&str, &str, &str)]) -> Self {
        let dir = tempdir().expect("temp vault");
        for (name, permissions, code) in pages {
            let rel = format!("{name}.md");
            fs::write(
                dir.path().join(&rel),
                format!(
                    "---\ntags: [extension]\npermissions: [{permissions}]\n---\n\n\
                     ```luau\n{code}\n```\n"
                ),
            )
            .expect("write the page");
            approve(dir.path(), &rel);
        }
        let on = pages
            .iter()
            .map(|(name, _, _)| (format!("page:{name}.md"), true))
            .collect();
        Self::opened(dir, on)
    }

    pub(super) fn opened(dir: tempfile::TempDir, on: EnabledMap) -> Self {
        Self::opened_with_bridge(dir, on, TestAppHostBridge::new())
    }

    pub(super) fn opened_with_bridge(
        dir: tempfile::TempDir,
        on: EnabledMap,
        bridge: TestAppHostBridge,
    ) -> Self {
        let root = dir.path().to_string_lossy().into_owned();
        let shared = SharedVmState {
            host_bridge: Arc::new(Mutex::new(Some(Arc::new(bridge.clone())))),
            ..SharedVmState::default()
        };
        let mut session = VmSession::open_with_shared(
            &VmNotebook::in_notebook_state(&root),
            "pl",
            on,
            shared,
            BTreeMap::new(),
        )
        .expect("open VM session");
        session.switches_known = true;
        session.feed.notebook_opened(Some(session.notebook()));
        session.feed.window(false, None);
        session.settle(1);
        Self {
            session,
            dir,
            bridge,
            read: 0,
        }
    }

    pub(super) fn attach_fake_clock(&self, start_ms: i64) -> Arc<std::sync::atomic::AtomicI64> {
        let clock = Arc::new(std::sync::atomic::AtomicI64::new(start_ms));
        let c = Arc::clone(&clock);
        *self.session.wall_now_ms.borrow_mut() = Box::new(move || c.load(Ordering::Relaxed));
        clock
    }

    pub(super) fn write(&self, path: &str, text: &str) {
        let file = self.dir.path().join(path);
        fs::create_dir_all(file.parent().expect("a folder")).expect("create the folder");
        fs::write(file, text).expect("write the note");
    }

    pub(super) fn text(&self, path: &str) -> String {
        fs::read_to_string(self.dir.path().join(path)).unwrap_or_default()
    }

    /// The files at `paths` changed, by `origin`, and the burst is over.
    pub(super) fn changed(&mut self, paths: &[&str], origin: Origin) -> ReactionRound {
        self.react(News {
            named: paths.iter().map(|p| ((*p).to_owned(), origin)).collect(),
            settled: true,
            ..News::default()
        })
    }

    pub(super) fn react(&mut self, news: News) -> ReactionRound {
        let mut round = self.session.react(Vec::new(), news);
        self.session.settle(1);
        // (A slow machine makes the calls in more than one slice of time.)
        while self.session.feed.may_go_on(&self.session.notebook()) && self.session.report().turns {
            let more = self.session.react(Vec::new(), News::default());
            self.session.settle(1);
            round.mutated_paths.extend(more.mutated_paths);
            round.notices.extend(more.notices);
            round.notifications.extend(more.notifications);
            round.ended_timers.extend(more.ended_timers);
            round.waiting.extend(more.waiting);
        }
        round
    }

    /// The lines the console got since the last time.
    pub(super) fn console(&mut self) -> Vec<ExtConsoleLineDto> {
        let told = self
            .session
            .console_log
            .lock()
            .unwrap()
            .query(Some(self.read), 1000);
        self.read = told.last;
        told.lines
    }

    /// … of these, their texts.
    pub(super) fn heard(&mut self) -> Vec<String> {
        self.console().into_iter().map(|line| line.text).collect()
    }
}
