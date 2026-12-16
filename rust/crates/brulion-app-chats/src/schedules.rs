//! Scheduled conversations of the AI chat (`src/app/shell/chatschedules.{h,cpp}`).
//!
//! Stores per-notebook schedules via the host's local storage (never inside synced notes),
//! checks due schedules, masks webhook tokens in [`brulion_log::SecretRegistry`], validates
//! natural-language rules (`brulion-schedule`), and executes webhook triggers (`brulion-webhook`).
//!
//! Pure single-threaded controller: timers are driven via [`ChatSchedules::run_due`], storage
//! and conversation launching are passed as narrow callbacks/traits, and signals are drained
//! through [`ChatSchedules::take_events`].

use brulion_dates::{Now, UiLocale, format_human, ui_locale_or};
use brulion_log::{ScopedSecret, SecretRegistry};
use brulion_qt::{left, simplified};
use brulion_qtjson::{Object, Value};
use brulion_schedule::{
    MAX_PROMPT_CHARS, MAX_SCHEDULES, MAX_TITLE_CHARS, MIN_INTERVAL_MINUTES, Schedule, When,
    WhenError, describe_when, parse_schedules, parse_when, serialize_schedules, wall_clock,
};
use brulion_tr::tr;
use brulion_util::strings::random_text;
use brulion_webhook::{
    Body, MIN_INTERVAL_MS, RateLimit, SEGMENT, find_token, is_token, masked, message, new_token,
};

/// How often due schedules should be checked by the host timer (30 seconds).
pub const CHECK_INTERVAL_MS: u64 = 30 * 1000;

/// Partial patch of fields used by [`ChatSchedules::add`] and [`ChatSchedules::update`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScheduleFields {
    pub title: Option<String>,
    pub prompt: Option<String>,
    pub partner: Option<String>,
    pub when: Option<String>,
    pub continues: Option<bool>,
    pub enabled: Option<bool>,
    pub hook: Option<String>,
}

/// UI row representation of a scheduled conversation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScheduleRow {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub partner: String,
    pub partner_name: String,
    pub when: String,
    pub rule: String,
    pub next: String,
    pub continues: bool,
    pub enabled: bool,
    pub by: String,
    pub last_run: String,
    pub last_conversation: String,
    pub last_error: String,
    pub webhook: bool,
    pub hook_token: String,
    pub last_hook: String,
}

/// Result of checking a natural-language `when` rule via [`ChatSchedules::check`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CheckResult {
    pub ok: bool,
    pub text: String,
    pub next: String,
    pub error: String,
}

/// Incoming webhook trigger request.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HookRequest {
    pub token: String,
    pub body: Body,
}

/// Result of handling a webhook trigger via [`ChatSchedules::run_hook`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HookOutcome {
    /// `"started"`, `"unknown"`, `"busy"`, `"unavailable"`.
    pub status: String,
    /// Conversation display name when `status == "started"`.
    pub name: String,
    /// Milliseconds to wait before retrying when `status == "busy"`.
    pub wait_ms: i64,
}

/// Result returned by a schedule launch callback when starting or continuing a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchResult {
    /// Conversation started or continued at `path`, with display name `name`.
    Started { path: String, name: String },
    /// Conversation could not be started (e.g. partner unavailable, busy, or error).
    Failed(String),
}

/// Narrow launcher callback context for [`ChatSchedules::run_now`], [`ChatSchedules::run_due`],
/// and [`ChatSchedules::run_hook`].
pub trait ScheduleRunner {
    /// Whether a notebook is open and ready to create/update conversations.
    fn ready(&self) -> bool;
    /// Whether `partner` can answer on this device.
    fn partner_available(&self, partner: &str) -> bool;
    /// Whether a conversation note at `path` exists in the notebook.
    fn conversation_exists(&self, path: &str) -> bool;
    /// Whether `path` currently has a running turn.
    fn is_running(&self, path: &str) -> bool;
    /// Sends `message` to an existing conversation `path` (when `Some`) or starts a new one
    /// with `partner` and `parent`.
    fn launch(
        &mut self,
        existing_path: Option<&str>,
        message: &str,
        partner: &str,
        parent: &str,
    ) -> LaunchResult;
}

/// Events emitted by [`ChatSchedules`] (replacing Qt signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleEvent {
    /// Schedule list changed; host should persist [`ChatSchedules::serialize`] if needed.
    Changed,
    /// A scheduled conversation started a run.
    Ran {
        id: String,
        title: String,
        path: String,
    },
}

fn new_schedule_id() -> String {
    format!("s{}", random_text("0123456789abcdef", 12))
}

/// Controller for scheduled AI conversations and their webhook triggers.
#[derive(Debug)]
pub struct ChatSchedules {
    schedules: Vec<Schedule>,
    loaded: bool,
    running: bool,
    last_error: String,
    hook_limit: RateLimit,
    hook_secrets: Vec<ScopedSecret<'static>>,
    registry: &'static SecretRegistry,
    events: Vec<ScheduleEvent>,
}

impl Default for ChatSchedules {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatSchedules {
    /// Creates an unattached controller (call [`Self::load`] when a notebook opens).
    pub fn new() -> Self {
        Self::with_registry(brulion_log::secrets())
    }

    /// Creates a controller using a specific [`SecretRegistry`] (useful in tests).
    pub fn with_registry(registry: &'static SecretRegistry) -> Self {
        Self {
            schedules: Vec::new(),
            loaded: false,
            running: false,
            last_error: String::new(),
            hook_limit: RateLimit::default(),
            hook_secrets: Vec::new(),
            registry,
            events: Vec::new(),
        }
    }

    /// Drains emitted events in order.
    pub fn take_events(&mut self) -> Vec<ScheduleEvent> {
        std::mem::take(&mut self.events)
    }

    /// Loads persisted schedule bytes for the current notebook.
    pub fn load(&mut self, json: &[u8]) {
        self.schedules = parse_schedules(json);
        self.loaded = true;
        self.mask_hooks();
        self.events.push(ScheduleEvent::Changed);
    }

    /// Clears all schedules when the notebook closes.
    pub fn unload(&mut self) {
        self.schedules.clear();
        self.loaded = false;
        self.hook_secrets.clear();
        self.events.push(ScheduleEvent::Changed);
    }

    /// Serializes the current schedules to compact JSON bytes for device-local persistence.
    pub fn serialize(&self) -> Vec<u8> {
        serialize_schedules(&self.schedules)
    }

    /// Whether a notebook's schedules are loaded.
    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// Number of configured schedules.
    pub fn len(&self) -> usize {
        self.schedules.len()
    }

    /// Whether no schedules exist.
    pub fn is_empty(&self) -> bool {
        self.schedules.is_empty()
    }

    /// All schedules in storage order.
    pub fn schedules(&self) -> &[Schedule] {
        &self.schedules
    }

    /// Finds a schedule by id.
    pub fn find(&self, id: &str) -> Option<&Schedule> {
        self.schedules.iter().find(|s| s.id == id)
    }

    /// Last user-facing validation error from [`Self::save`].
    pub fn last_error(&self) -> &str {
        &self.last_error
    }

    /// Localized explanation for a [`WhenError`].
    pub fn error_text(error: WhenError) -> String {
        match error {
            WhenError::Empty => tr!(
                "brulion::shell::ChatSchedules",
                "Say when it runs: “every day at 7:30”, “every 3 hours”, “tomorrow at 8”."
            ),
            WhenError::NotUnderstood => tr!(
                "brulion::shell::ChatSchedules",
                "Not understood. Write it as “every day at 7:30”, “on mondays at 9:00”, “every 3 hours” or “tomorrow at 8” (in Polish: “codziennie o 7:30”, “w poniedziałki o 9:00”, “co 3 godziny”, “jutro o 8”)."
            ),
            WhenError::TooOften => tr!(
                "brulion::shell::ChatSchedules",
                "At most every %1 minutes, at least once a month.",
                MIN_INTERVAL_MINUTES
            ),
            WhenError::Past => tr!("brulion::shell::ChatSchedules", "That time has passed."),
            WhenError::WhenDone => tr!(
                "brulion::shell::ChatSchedules",
                "A conversation is never done: leave out “when done”."
            ),
        }
    }

    /// Describes `s`'s recurrence rule in `language` relative to `now`.
    pub fn describe(s: &Schedule, now: &Now, language: &str) -> String {
        describe_when(&s.when, ui_locale_or(language), Some(now.date()))
    }

    /// Human-readable next run time for `s` (`""` if none).
    pub fn next_text(s: &Schedule, now: &Now, language: &str) -> String {
        let Some(next) = s.next(&now.time_zone) else {
            return String::new();
        };
        format_human(&next, ui_locale_or(language), Some(now.date()))
    }

    /// Description text for a webhook-only schedule in `language`.
    pub fn hook_only_text(language: &str) -> String {
        describe_when(&When::None, ui_locale_or(language), None)
    }

    /// Generates a new cryptographically random 43-character base64url webhook token.
    pub fn new_hook_token() -> String {
        new_token()
    }

    /// Full webhook URL given `base_url` and `token` (`""` if `token` is invalid).
    pub fn hook_url(base_url: &str, token: &str) -> String {
        if !is_token(token) {
            return String::new();
        }
        format!("{}/{SEGMENT}/{token}", base_url.trim_end_matches('/'))
    }

    /// Masked webhook URL for display (`""` if `token` is invalid).
    pub fn masked_hook_url(base_url: &str, token: &str) -> String {
        if !is_token(token) {
            return String::new();
        }
        format!(
            "{}/{SEGMENT}/{}",
            base_url.trim_end_matches('/'),
            masked(token)
        )
    }

    /// Builds UI rows for all schedules.
    pub fn rows(
        &self,
        now: &Now,
        language: &str,
        mut partner_label: impl FnMut(&str) -> String,
    ) -> Vec<ScheduleRow> {
        let locale = ui_locale_or(language);
        let today = Some(now.date());
        self.schedules
            .iter()
            .map(|s| {
                let label = partner_label(&s.partner);
                ScheduleRow {
                    id: s.id.clone(),
                    title: s.title.clone(),
                    prompt: s.prompt.clone(),
                    partner: s.partner.clone(),
                    partner_name: if label.is_empty() {
                        s.partner.clone()
                    } else {
                        label
                    },
                    when: s.when_text.clone(),
                    rule: describe_when(&s.when, locale, today),
                    next: if s.enabled {
                        Self::next_text(s, now, language)
                    } else {
                        String::new()
                    },
                    continues: s.continues,
                    enabled: s.enabled,
                    by: s.by.clone(),
                    last_run: s
                        .last_run
                        .as_ref()
                        .map(|d| format_human(d, locale, today))
                        .unwrap_or_default(),
                    last_conversation: s.last_conversation.clone(),
                    last_error: s.last_error.clone(),
                    webhook: !s.hook.is_empty(),
                    hook_token: s.hook.clone(),
                    last_hook: s
                        .last_hook
                        .as_ref()
                        .map(|d| format_human(d, locale, today))
                        .unwrap_or_default(),
                }
            })
            .collect()
    }

    /// Serializes a schedule into the public remote-control JSON format (never exposing the
    /// webhook token, only a boolean `webhook` flag).
    pub fn to_json(s: &Schedule, now: &Now, language: &str) -> Object {
        let next = if s.enabled {
            s.next(&now.time_zone)
        } else {
            None
        };
        let mut out = Object::new();
        out.insert("id", s.id.as_str());
        out.insert("title", s.title.as_str());
        out.insert("prompt", s.prompt.as_str());
        out.insert("partner", s.partner.as_str());
        out.insert("when", s.when_text.as_str());
        out.insert("rule", Self::describe(s, now, language));
        if let Some(n) = next {
            out.insert("next", n.to_string());
        } else {
            out.insert("next", Value::Null);
        }
        out.insert("destination", if s.continues { "continue" } else { "new" });
        out.insert("enabled", s.enabled);

        let put = |obj: &mut Object, k: &str, v: &str| {
            if !v.is_empty() {
                obj.insert(k, v);
            }
        };
        put(&mut out, "conversation", &s.conversation);
        put(&mut out, "by", &s.by);
        put(&mut out, "parent", &s.parent);
        if let Some(ref d) = s.last_run {
            out.insert("lastRun", d.to_string());
        }
        put(&mut out, "lastConversation", &s.last_conversation);
        put(&mut out, "lastError", &s.last_error);
        // Never expose the webhook token to agents or remote control callers.
        out.insert("webhook", !s.hook.is_empty());
        if let Some(ref d) = s.last_hook {
            out.insert("lastHook", d.to_string());
        }
        out
    }

    /// Validates a natural-language `when` expression and previews its description and next run.
    pub fn check(when: &str, now: &Now, language: &str) -> CheckResult {
        let locale = ui_locale_or(language);
        match parse_when(when, now, locale) {
            Err(err) => CheckResult {
                ok: false,
                text: String::new(),
                next: String::new(),
                error: Self::error_text(err),
            },
            Ok(w) => {
                let s = Schedule {
                    when: w,
                    created: Some(wall_clock(now)),
                    ..Schedule::default()
                };
                CheckResult {
                    ok: true,
                    text: Self::describe(&s, now, language),
                    next: Self::next_text(&s, now, language),
                    error: String::new(),
                }
            }
        }
    }

    /// Adds a new schedule, returning its generated id or an error message.
    pub fn add(
        &mut self,
        fields: ScheduleFields,
        by: &str,
        parent: &str,
        now: &Now,
        language: &str,
    ) -> Result<String, String> {
        if !self.loaded {
            return Err(tr!(
                "brulion::shell::ChatSchedules",
                "Open a notebook of yours first: scheduled conversations are kept for it."
            ));
        }
        if self.schedules.len() >= MAX_SCHEDULES {
            return Err(tr!(
                "brulion::shell::ChatSchedules",
                "At most %1 scheduled conversations: delete one first.",
                MAX_SCHEDULES
            ));
        }
        let id = new_schedule_id();
        let s = Schedule {
            id: id.clone(),
            enabled: true,
            by: left(&simplified(by), 64).to_owned(),
            parent: parent.to_owned(),
            created: Some(wall_clock(now)),
            ..Schedule::default()
        };
        self.schedules.push(s);
        if let Err(err) = self.update(&id, fields, now, language) {
            self.schedules.pop();
            return Err(err);
        }
        Ok(id)
    }

    /// Updates an existing schedule by `id`.
    pub fn update(
        &mut self,
        id: &str,
        fields: ScheduleFields,
        now: &Now,
        language: &str,
    ) -> Result<(), String> {
        let Some(pos) = self.schedules.iter().position(|s| s.id == id) else {
            return Err(tr!(
                "brulion::shell::ChatSchedules",
                "There is no such scheduled conversation."
            ));
        };
        let mut s = self.schedules[pos].clone();
        if let Some(prompt) = fields.prompt {
            s.prompt = left(prompt.trim(), MAX_PROMPT_CHARS).to_owned();
        }
        if s.prompt.is_empty() {
            return Err(tr!(
                "brulion::shell::ChatSchedules",
                "Write what to send each time."
            ));
        }
        if let Some(title) = fields.title {
            s.title = left(&simplified(&title), MAX_TITLE_CHARS).to_owned();
        }
        if s.title.is_empty() {
            s.title = left(&simplified(&s.prompt), 60).to_owned();
        }
        if let Some(partner) = fields.partner {
            s.partner = partner.trim().to_owned();
        }
        if let Some(hook_raw) = fields.hook {
            let hook = hook_raw.trim().to_owned();
            if !hook.is_empty() && !is_token(&hook) {
                return Err(tr!(
                    "brulion::shell::ChatSchedules",
                    "That is no webhook's address: make a new one."
                ));
            }
            s.hook = hook;
        }

        if let Some(when_raw) = fields.when {
            if when_raw.trim().is_empty() && !s.hook.is_empty() {
                if s.when != When::None {
                    s.when = When::None;
                    s.when_text.clear();
                    s.created = Some(wall_clock(now));
                    s.last_run = None;
                }
            } else {
                let locale = ui_locale_or(language);
                let parsed = parse_when(&when_raw, now, locale).map_err(Self::error_text)?;
                let simp = simplified(&when_raw);
                if parsed != s.when || s.when_text != simp {
                    s.when = parsed;
                    s.when_text = simp;
                    s.created = Some(wall_clock(now));
                    s.last_run = None;
                }
            }
        }

        if !s.when.is_valid() {
            return Err(Self::error_text(WhenError::Empty));
        }
        if s.when == When::None && s.hook.is_empty() {
            return Err(tr!(
                "brulion::shell::ChatSchedules",
                "Say when it runs, or keep its webhook: without either it never runs."
            ));
        }
        if let Some(continues) = fields.continues {
            if s.continues != continues {
                s.conversation.clear();
            }
            s.continues = continues;
        }
        if let Some(enabled) = fields.enabled {
            s.enabled = enabled;
        }

        // (Only a change that is saved starts a new token's rate limit afresh: a refused one
        // leaves the old token within its one run a minute.)
        if s.hook != self.schedules[pos].hook {
            self.hook_limit.forget(&s.id);
        }
        self.schedules[pos] = s;
        self.save_changed();
        Ok(())
    }

    /// Convenience form for creating or updating a schedule from UI form fields (sets [`Self::last_error`]).
    #[allow(clippy::too_many_arguments)]
    pub fn save(
        &mut self,
        id: &str,
        title: &str,
        prompt: &str,
        partner: &str,
        when: &str,
        continues: bool,
        enabled: bool,
        hook: Option<&str>,
        now: &Now,
        language: &str,
    ) -> Option<String> {
        self.last_error.clear();
        let fields = ScheduleFields {
            title: Some(title.to_owned()),
            prompt: Some(prompt.to_owned()),
            partner: Some(partner.to_owned()),
            when: Some(when.to_owned()),
            continues: Some(continues),
            enabled: Some(enabled),
            hook: hook.map(str::to_owned),
        };
        let res = if id.is_empty() {
            self.add(fields, "", "", now, language)
        } else {
            self.update(id, fields, now, language)
                .map(|()| id.to_owned())
        };
        match res {
            Ok(saved_id) => Some(saved_id),
            Err(err) => {
                self.last_error = err;
                None
            }
        }
    }

    /// Enables or disables a schedule.
    pub fn set_enabled(&mut self, id: &str, enabled: bool, now: &Now, language: &str) -> bool {
        let fields = ScheduleFields {
            enabled: Some(enabled),
            ..ScheduleFields::default()
        };
        self.update(id, fields, now, language).is_ok()
    }

    /// Removes a schedule by id. Returns true if one was removed.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.schedules.len();
        self.schedules.retain(|s| s.id != id);
        if self.schedules.len() == before {
            return false;
        }
        self.hook_limit.forget(id);
        self.save_changed();
        true
    }

    /// Immediately runs the schedule with `id`, returning the conversation path if started.
    pub fn run_now(&mut self, id: &str, now: &Now, runner: &mut dyn ScheduleRunner) -> String {
        let Some(pos) = self.schedules.iter().position(|s| s.id == id) else {
            return String::new();
        };
        let path = self.run_index(pos, now, runner);
        self.save_changed();
        path
    }

    /// Runs every enabled schedule that is due at `now`. Returns how many schedules were triggered.
    pub fn run_due(&mut self, now: &Now, runner: &mut dyn ScheduleRunner) -> usize {
        if self.running || !self.loaded || !runner.ready() {
            return 0;
        }
        self.running = true;
        let mut ran = 0usize;
        let count = self.schedules.len();
        for i in 0..count {
            if !self.schedules[i].is_due(now) {
                continue;
            }
            let _ = self.run_index(i, now, runner);
            ran += 1;
        }
        self.running = false;
        if ran > 0 {
            self.save_changed();
        }
        ran
    }

    /// Handles an incoming webhook request (constant-time token lookup, 1/min rate limit,
    /// untrusted-data framing via [`brulion_webhook::message`]).
    pub fn run_hook(
        &mut self,
        request: &HookRequest,
        now: &Now,
        now_utc_ms: i64,
        language: &str,
        runner: &mut dyn ScheduleRunner,
    ) -> HookOutcome {
        let tokens: Vec<&str> = self.schedules.iter().map(|s| s.hook.as_str()).collect();
        let found = if self.loaded {
            find_token(&tokens, &request.token)
        } else {
            None
        };
        let Some(idx) = found.filter(|&i| self.schedules[i].enabled) else {
            return HookOutcome {
                status: "unknown".to_owned(),
                ..HookOutcome::default()
            };
        };

        let id = self.schedules[idx].id.clone();
        let wait = self.hook_limit.wait(&id, now_utc_ms);
        if wait > 0 {
            return HookOutcome {
                status: "busy".to_owned(),
                name: String::new(),
                wait_ms: wait,
            };
        }
        if !runner.ready() {
            return HookOutcome {
                status: "unavailable".to_owned(),
                ..HookOutcome::default()
            };
        }
        if self.schedules[idx].continues
            && !self.schedules[idx].conversation.is_empty()
            && runner.is_running(&self.schedules[idx].conversation)
        {
            return HookOutcome {
                status: "busy".to_owned(),
                name: String::new(),
                wait_ms: MIN_INTERVAL_MS,
            };
        }

        let polish = ui_locale_or(language) == UiLocale::Polish;
        let msg = message(&self.schedules[idx].prompt, &request.body, polish);
        let launched = self.start_index(idx, &msg, runner);
        let Some((_path, name)) = launched else {
            self.save_changed();
            return HookOutcome {
                status: "unavailable".to_owned(),
                ..HookOutcome::default()
            };
        };
        self.hook_limit.ran(&id, now_utc_ms);
        self.schedules[idx].last_hook = Some(wall_clock(now));
        self.save_changed();
        HookOutcome {
            status: "started".to_owned(),
            name,
            wait_ms: 0,
        }
    }

    fn run_index(&mut self, idx: usize, now: &Now, runner: &mut dyn ScheduleRunner) -> String {
        self.schedules[idx].last_run = Some(wall_clock(now));
        let prompt = self.schedules[idx].prompt.clone();
        self.start_index(idx, &prompt, runner)
            .map(|(path, _)| path)
            .unwrap_or_default()
    }

    fn start_index(
        &mut self,
        idx: usize,
        msg: &str,
        runner: &mut dyn ScheduleRunner,
    ) -> Option<(String, String)> {
        self.schedules[idx].last_error.clear();
        if !runner.ready() {
            self.schedules[idx].last_error =
                tr!("brulion::shell::ChatSchedules", "No notebook was open.");
            return None;
        }
        let partner = self.schedules[idx].partner.clone();
        if !runner.partner_available(&partner) {
            self.schedules[idx].last_error = tr!(
                "brulion::shell::ChatSchedules",
                "Its partner does not answer on this device."
            );
            return None;
        }
        let continues = self.schedules[idx].continues;
        let existing = self.schedules[idx].conversation.clone();
        let parent = self.schedules[idx].parent.clone();
        let goes_on = continues && !existing.is_empty() && runner.conversation_exists(&existing);
        if goes_on && runner.is_running(&existing) {
            self.schedules[idx].last_error = tr!(
                "brulion::shell::ChatSchedules",
                "Its conversation was still answering the last run."
            );
            return None;
        }
        let res = if goes_on {
            runner.launch(Some(&existing), msg, &partner, &parent)
        } else {
            runner.launch(None, msg, &partner, &parent)
        };
        match res {
            LaunchResult::Started { path, name } => {
                if continues && !goes_on {
                    self.schedules[idx].conversation = path.clone();
                }
                self.schedules[idx].last_conversation = path.clone();
                let id = self.schedules[idx].id.clone();
                let title = self.schedules[idx].title.clone();
                self.events.push(ScheduleEvent::Ran {
                    id,
                    title,
                    path: path.clone(),
                });
                Some((path, name))
            }
            LaunchResult::Failed(why) => {
                self.schedules[idx].last_error = if why.is_empty() {
                    tr!(
                        "brulion::shell::ChatSchedules",
                        "The conversation did not start."
                    )
                } else {
                    why
                };
                None
            }
        }
    }

    fn save_changed(&mut self) {
        self.mask_hooks();
        self.events.push(ScheduleEvent::Changed);
    }

    fn mask_hooks(&mut self) {
        let mut secrets = Vec::new();
        for s in &self.schedules {
            if !s.hook.is_empty() {
                secrets.push(ScopedSecret::in_registry(self.registry, &s.hook));
            }
        }
        self.hook_secrets = secrets;
    }
}
