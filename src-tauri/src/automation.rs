//! Scheduled AI conversations (`brulion-schedule`) and loopback webhook automation
//! (`brulion-webhook`) for the native Tauri shell (desktop + Android).
//!
//! Security and cross-platform invariants:
//! * Zero unsafe code (`#![forbid(unsafe_code)]`) and zero desktop-only APIs — builds identically
//!   on `x86_64-unknown-linux-gnu` and `aarch64-linux-android`.
//! * Webhook secrets are generated via [`brulion_webhook::new_token`], compared in constant time
//!   via [`brulion_webhook::find_token`] / [`brulion_webhook::same_token`], persisted only inside
//!   `shell-state.json` (`0o600` on Unix), redacted in `Debug` via [`brulion_webhook::masked`],
//!   and masked in logs via [`brulion_webhook::mask_paths`].
//! * The optional local HTTP webhook listener binds strictly to loopback (`127.0.0.1`), enforcing
//!   [`brulion_webhook::MAX_BODY_BYTES`], per-client [`brulion_webhook::Window`], and per-hook
//!   [`brulion_webhook::RateLimit`].

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use brulion_dates::{
    DateSpec, Freq, Now, RecurrenceRule, UiLocale, make_time, normalize_rule, parse_date_spec,
};
use brulion_notebook::{ensure_journal, new_page_path};
use brulion_schedule::{
    MAX_INTERVAL_MINUTES, MAX_PROMPT_CHARS, MAX_SCHEDULES, MAX_TITLE_CHARS, MIN_INTERVAL_MINUTES,
    Schedule, When, describe_when, wall_clock,
};
use brulion_vault::{ChangeSource, StdFs, SystemClock, Vault, VaultClock, VaultFs};
use brulion_webhook::{
    Body, BodyError, MAX_BODY_BYTES, MIN_INTERVAL_MS, RateLimit, Window, find_token, is_token,
    kind_name, mask_paths, masked, message as webhook_message, new_token, read_body, same_token,
    token_of_path,
};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::ai::{run_prompt_with_config, truncate_chars};
use crate::backend::AppBackend;
use crate::paths::{
    AiProviderKind, AutomationTargetMode, DEFAULT_SCHEDULE_HOUR, DEFAULT_SCHEDULE_INTERVAL_MINUTES,
    MIN_WEBHOOK_INTERVAL_SECONDS, PersistedAiConfig, PersistedAutomationState,
    PersistedScheduleRule, PersistedWebhookRule, ScheduleCadenceKind, load_automation_state,
    normalize_root_str, save_automation_state, validate_root,
};
use crate::rpc::SHELL_EVENT;

/// Maximum bytes accepted for HTTP request headers on the local webhook listener (16 KiB).
const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;

/// Maximum incoming HTTP requests per client address within one 60-second window.
const MAX_HTTP_REQUESTS_PER_WINDOW: usize = 60;

/// Sliding window duration in milliseconds for per-client HTTP request throttling.
const HTTP_WINDOW_MS: i64 = 60_000;

/// Read/write socket timeout for accepted loopback webhook connections.
const HTTP_IO_TIMEOUT: Duration = Duration::from_secs(5);

/// Poll interval for the non-blocking loopback accept loop so shutdown finishes quickly.
const LISTENER_POLL_INTERVAL: Duration = Duration::from_millis(40);

/// Maximum preview characters returned in IPC run/trigger responses.
const MAX_PREVIEW_CHARS: usize = 240;

type WebhookRequestHandler =
    Arc<dyn Fn(WebhookHttpRequest) -> WebhookHttpResponse + Send + Sync + 'static>;

fn default_true() -> bool {
    true
}

fn default_schedule_hour() -> u8 {
    DEFAULT_SCHEDULE_HOUR
}

fn default_schedule_weekday() -> u8 {
    1
}

fn default_schedule_day_of_month() -> u8 {
    1
}

fn default_schedule_interval_minutes() -> u32 {
    DEFAULT_SCHEDULE_INTERVAL_MINUTES
}

fn default_webhook_min_interval_seconds() -> u32 {
    MIN_WEBHOOK_INTERVAL_SECONDS
}

/// Returns the current local wall-clock moment in the host system time zone.
pub fn current_now() -> Now {
    let tz = TimeZone::system();
    let dt = tz.to_datetime(Timestamp::now());
    Now::new(dt, tz)
}

/// Returns the current Unix timestamp in milliseconds.
pub fn current_now_ms() -> i64 {
    Timestamp::now().as_millisecond()
}

fn generate_rule_id(prefix: &str) -> String {
    let suffix: String = new_token().chars().take(12).collect();
    format!("{prefix}_{suffix}")
}

fn base_url_for_port(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

fn endpoint_preview_for(port: u16, token: &str) -> String {
    let redacted = if token.is_empty() {
        "…".to_owned()
    } else {
        masked(token)
    };
    format!("http://127.0.0.1:{port}/hooks/{redacted}")
}

fn endpoint_url_for(port: u16, token: &str) -> String {
    format!("http://127.0.0.1:{port}/hooks/{token}")
}

fn wait_ms_to_retry_secs(wait_ms: i64) -> u64 {
    u64::try_from(wait_ms.max(1)).unwrap_or(1).div_ceil(1000)
}

// ---------------------------------------------------------------------------
// Public IPC DTOs
// ---------------------------------------------------------------------------

/// Simple `{ ok: boolean }` acknowledgment DTO for deletion commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationOkDto {
    pub ok: bool,
}

/// Scheduled AI conversation rule returned to the webview, including computed `nextRunAt` and
/// `isDue` from [`brulion_schedule::Schedule`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRuleDto {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub prompt: String,
    pub kind: ScheduleCadenceKind,
    pub hour: u8,
    pub minute: u8,
    pub weekday: u8,
    pub day_of_month: u8,
    pub interval_minutes: u32,
    pub target_mode: AutomationTargetMode,
    pub target_page_title: String,
    pub next_run_at: String,
    pub is_due: bool,
    pub last_run_at: String,
    pub last_status: String,
    pub last_error: String,
}

/// Response of `schedule_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleListDto {
    pub rules: Vec<ScheduleRuleDto>,
    pub due_count: usize,
}

/// Input accepted by `schedule_save`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRuleInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub kind: ScheduleCadenceKind,
    #[serde(default = "default_schedule_hour")]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
    #[serde(default = "default_schedule_weekday")]
    pub weekday: u8,
    #[serde(default = "default_schedule_day_of_month")]
    pub day_of_month: u8,
    #[serde(default = "default_schedule_interval_minutes")]
    pub interval_minutes: u32,
    #[serde(default)]
    pub target_mode: AutomationTargetMode,
    #[serde(default)]
    pub target_page_title: String,
}

/// Response of `schedule_run_now`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRunResultDto {
    pub ok: bool,
    pub output_page_path: String,
    pub reply_preview: String,
    pub message: String,
}

/// Response of `schedule_check_due`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleDueResultDto {
    pub due_ids: Vec<String>,
    pub rules: Vec<ScheduleRuleDto>,
}

/// Redacted webhook rule returned in `webhook_list` (never includes the raw secret token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookRuleDto {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub masked_token: String,
    pub endpoint_preview: String,
    pub prompt: String,
    pub target_mode: AutomationTargetMode,
    pub target_page_title: String,
    pub min_interval_seconds: u32,
    pub last_triggered_at: String,
    pub trigger_count: u64,
    pub last_status: String,
}

/// Response of `webhook_list` and `webhook_set_listener`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookListDto {
    pub listener_enabled: bool,
    pub listener_running: bool,
    pub listen_port: u16,
    pub base_url: String,
    pub hooks: Vec<WebhookRuleDto>,
}

/// Input accepted by `webhook_save`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookRuleInput {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub target_mode: AutomationTargetMode,
    #[serde(default)]
    pub target_page_title: String,
    #[serde(default = "default_webhook_min_interval_seconds")]
    pub min_interval_seconds: u32,
    #[serde(default)]
    pub rotate_token: bool,
}

/// Response of `webhook_save` (returns the raw token and full endpoint URL ONLY when freshly
/// created or explicitly rotated).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookSaveResultDto {
    pub rule: WebhookRuleDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_url: Option<String>,
}

impl fmt::Debug for WebhookSaveResultDto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let created_token = self.created_token.as_deref().map(masked);
        let endpoint_url = self.endpoint_url.as_deref().map(mask_paths);
        f.debug_struct("WebhookSaveResultDto")
            .field("rule", &self.rule)
            .field("created_token", &created_token)
            .field("endpoint_url", &endpoint_url)
            .finish()
    }
}

/// Response of `webhook_test_trigger`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookTriggerResultDto {
    pub ok: bool,
    pub status_code: u16,
    pub output_page_path: String,
    pub body_kind: String,
    pub preview: String,
    pub message: String,
}

// ---------------------------------------------------------------------------
// Schedule conversion & evaluation via `brulion-schedule`
// ---------------------------------------------------------------------------

/// Converts a persisted schedule rule into a validated [`brulion_schedule::Schedule`].
pub fn to_brulion_schedule(
    rule: &PersistedScheduleRule,
    fallback_created: DateSpec,
) -> Result<Schedule, String> {
    let when = match rule.kind {
        ScheduleCadenceKind::Daily => {
            let time =
                make_time(i64::from(rule.hour), i64::from(rule.minute)).ok_or_else(|| {
                    format!("Invalid schedule time {:02}:{:02}", rule.hour, rule.minute)
                })?;
            When::Repeat {
                rule: RecurrenceRule::new(Freq::Day, 1),
                time,
            }
        }
        ScheduleCadenceKind::Weekly => {
            if !(1..=7).contains(&rule.weekday) {
                return Err("Weekday must be between 1 (Monday) and 7 (Sunday)".to_owned());
            }
            let time =
                make_time(i64::from(rule.hour), i64::from(rule.minute)).ok_or_else(|| {
                    format!("Invalid schedule time {:02}:{:02}", rule.hour, rule.minute)
                })?;
            let mut rec = RecurrenceRule::new(Freq::Week, 1);
            rec.weekdays = vec![i64::from(rule.weekday)];
            When::Repeat {
                rule: normalize_rule(&rec),
                time,
            }
        }
        ScheduleCadenceKind::Monthly => {
            if !(1..=31).contains(&rule.day_of_month) {
                return Err("Day of month must be between 1 and 31".to_owned());
            }
            let time =
                make_time(i64::from(rule.hour), i64::from(rule.minute)).ok_or_else(|| {
                    format!("Invalid schedule time {:02}:{:02}", rule.hour, rule.minute)
                })?;
            let mut rec = RecurrenceRule::new(Freq::Month, 1);
            rec.month_day = Some(i64::from(rule.day_of_month));
            When::Repeat {
                rule: normalize_rule(&rec),
                time,
            }
        }
        ScheduleCadenceKind::Interval => {
            let minutes = i64::from(rule.interval_minutes);
            if !(MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES).contains(&minutes) {
                return Err(format!(
                    "Interval must be between {MIN_INTERVAL_MINUTES} and {MAX_INTERVAL_MINUTES} minutes"
                ));
            }
            When::Interval { minutes }
        }
    };

    if !when.is_valid() {
        return Err("Invalid schedule cadence rule".to_owned());
    }

    let created = parse_date_spec(&rule.created_at)
        .filter(DateSpec::has_time)
        .or(Some(fallback_created));
    let last_run = parse_date_spec(&rule.last_run_at).filter(DateSpec::has_time);
    let when_text = describe_when(&when, UiLocale::English, None);

    Ok(Schedule {
        id: rule.id.clone(),
        title: rule.name.clone(),
        prompt: rule.prompt.clone(),
        when_text,
        when,
        enabled: rule.enabled,
        created,
        last_run,
        last_error: rule.last_error.clone(),
        ..Schedule::default()
    })
}

/// Converts a persisted rule into a [`ScheduleRuleDto`] using [`brulion_schedule::Schedule::next`]
/// and [`brulion_schedule::Schedule::is_due`] at `now`.
pub fn schedule_rule_to_dto(rule: &PersistedScheduleRule, now: &Now) -> ScheduleRuleDto {
    let fallback_created = wall_clock(now);
    let (next_run_at, is_due) = match to_brulion_schedule(rule, fallback_created) {
        Ok(sched) => {
            let next = sched
                .next(&now.time_zone)
                .map(|spec| spec.to_string())
                .unwrap_or_default();
            (next, sched.is_due(now))
        }
        Err(_) => (String::new(), false),
    };

    ScheduleRuleDto {
        id: rule.id.clone(),
        name: rule.name.clone(),
        enabled: rule.enabled,
        prompt: rule.prompt.clone(),
        kind: rule.kind,
        hour: rule.hour,
        minute: rule.minute,
        weekday: rule.weekday,
        day_of_month: rule.day_of_month,
        interval_minutes: rule.interval_minutes,
        target_mode: rule.target_mode,
        target_page_title: rule.target_page_title.clone(),
        next_run_at,
        is_due,
        last_run_at: rule.last_run_at.clone(),
        last_status: rule.last_status.clone(),
        last_error: rule.last_error.clone(),
    }
}

/// Validates and converts incoming `ScheduleRuleInput` into a [`PersistedScheduleRule`].
pub fn build_validated_schedule_rule(
    input: ScheduleRuleInput,
    existing: Option<&PersistedScheduleRule>,
    now: &Now,
) -> Result<PersistedScheduleRule, String> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err("Schedule name is required".to_owned());
    }
    if name.encode_utf16().count() > MAX_TITLE_CHARS {
        return Err(format!(
            "Schedule name exceeds {MAX_TITLE_CHARS} characters"
        ));
    }

    let prompt = input.prompt.trim();
    if prompt.is_empty() {
        return Err("Schedule prompt is required".to_owned());
    }
    if prompt.encode_utf16().count() > MAX_PROMPT_CHARS {
        return Err(format!(
            "Schedule prompt exceeds {MAX_PROMPT_CHARS} characters"
        ));
    }

    if input.hour > 23 || input.minute > 59 {
        return Err("Schedule time must be between 00:00 and 23:59".to_owned());
    }
    if input.kind == ScheduleCadenceKind::Weekly && !(1..=7).contains(&input.weekday) {
        return Err("Weekday must be between 1 (Monday) and 7 (Sunday)".to_owned());
    }
    if input.kind == ScheduleCadenceKind::Monthly && !(1..=31).contains(&input.day_of_month) {
        return Err("Day of month must be between 1 and 31".to_owned());
    }
    if input.kind == ScheduleCadenceKind::Interval
        && !(MIN_INTERVAL_MINUTES..=MAX_INTERVAL_MINUTES)
            .contains(&i64::from(input.interval_minutes))
    {
        return Err(format!(
            "Interval must be between {MIN_INTERVAL_MINUTES} and {MAX_INTERVAL_MINUTES} minutes"
        ));
    }

    let now_str = wall_clock(now).to_string();
    let id = existing
        .map(|e| e.id.clone())
        .or_else(|| {
            input
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| generate_rule_id("sched"));

    let cadence_changed = existing.is_some_and(|prev| {
        prev.kind != input.kind
            || prev.hour != input.hour
            || prev.minute != input.minute
            || prev.weekday != input.weekday
            || prev.day_of_month != input.day_of_month
            || prev.interval_minutes != input.interval_minutes
    });

    let created_at = match existing {
        Some(prev) if !prev.created_at.is_empty() && !cadence_changed => prev.created_at.clone(),
        _ => now_str,
    };

    let mut rule = PersistedScheduleRule {
        id,
        name: name.to_owned(),
        enabled: input.enabled,
        prompt: prompt.to_owned(),
        kind: input.kind,
        hour: input.hour,
        minute: input.minute,
        weekday: input.weekday.clamp(1, 7),
        day_of_month: input.day_of_month.clamp(1, 31),
        interval_minutes: input.interval_minutes,
        target_mode: input.target_mode,
        target_page_title: input.target_page_title.trim().to_owned(),
        created_at,
        last_run_at: existing.map_or_else(String::new, |e| e.last_run_at.clone()),
        last_status: existing.map_or_else(String::new, |e| e.last_status.clone()),
        last_error: existing.map_or_else(String::new, |e| e.last_error.clone()),
    };
    rule.normalize();
    let _ = to_brulion_schedule(&rule, wall_clock(now))?;
    Ok(rule)
}

/// Converts a persisted webhook rule into a redacted [`WebhookRuleDto`].
pub fn webhook_rule_to_dto(rule: &PersistedWebhookRule, listen_port: u16) -> WebhookRuleDto {
    let masked_token = if rule.token.is_empty() {
        "…".to_owned()
    } else {
        masked(&rule.token)
    };
    WebhookRuleDto {
        id: rule.id.clone(),
        name: rule.name.clone(),
        enabled: rule.enabled,
        masked_token,
        endpoint_preview: endpoint_preview_for(listen_port, &rule.token),
        prompt: rule.prompt.clone(),
        target_mode: rule.target_mode,
        target_page_title: rule.target_page_title.clone(),
        min_interval_seconds: rule.min_interval_seconds,
        last_triggered_at: rule.last_triggered_at.clone(),
        trigger_count: rule.trigger_count,
        last_status: rule.last_status.clone(),
    }
}

// ---------------------------------------------------------------------------
// Managed state and runtime
// ---------------------------------------------------------------------------

/// Inner automation state persisted to `shell-state.json` (`0600` on Unix) plus in-memory
/// webhook rate limiters (`brulion_webhook::RateLimit` and `brulion_webhook::Window`).
#[derive(Debug)]
pub struct AutomationState {
    state_path: Option<PathBuf>,
    persisted: PersistedAutomationState,
    hook_rate_limits: HashMap<String, (u32, RateLimit)>,
    http_window: Window,
}

impl Default for AutomationState {
    fn default() -> Self {
        Self::with_state_path(None)
    }
}

impl AutomationState {
    /// Loads existing `schedules` and `webhooks` state from `state_path` (when provided).
    pub fn with_state_path(state_path: Option<PathBuf>) -> Self {
        let persisted = state_path
            .as_deref()
            .map(load_automation_state)
            .unwrap_or_default();
        Self {
            state_path,
            persisted,
            hook_rate_limits: HashMap::new(),
            http_window: Window::new(MAX_HTTP_REQUESTS_PER_WINDOW, HTTP_WINDOW_MS),
        }
    }

    pub fn persisted(&self) -> &PersistedAutomationState {
        &self.persisted
    }

    pub fn persist(&self) -> Result<(), String> {
        if let Some(path) = self.state_path.as_deref() {
            save_automation_state(path, &self.persisted)?;
        }
        Ok(())
    }

    pub fn schedule_list_dto(&self, now: &Now) -> ScheduleListDto {
        let rules: Vec<ScheduleRuleDto> = self
            .persisted
            .schedules
            .iter()
            .map(|r| schedule_rule_to_dto(r, now))
            .collect();
        let due_count = rules.iter().filter(|r| r.is_due).count();
        ScheduleListDto { rules, due_count }
    }

    pub fn schedule_due_dto(&self, now: &Now) -> ScheduleDueResultDto {
        let rules: Vec<ScheduleRuleDto> = self
            .persisted
            .schedules
            .iter()
            .map(|r| schedule_rule_to_dto(r, now))
            .collect();
        let due_ids = rules
            .iter()
            .filter(|r| r.is_due)
            .map(|r| r.id.clone())
            .collect();
        ScheduleDueResultDto { due_ids, rules }
    }

    pub fn save_schedule(
        &mut self,
        input: ScheduleRuleInput,
        now: &Now,
    ) -> Result<ScheduleRuleDto, String> {
        let existing_idx = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .and_then(|id| self.persisted.schedules.iter().position(|r| r.id == id));

        if existing_idx.is_none() && self.persisted.schedules.len() >= MAX_SCHEDULES {
            return Err(format!("Maximum of {MAX_SCHEDULES} schedules reached"));
        }

        let existing = existing_idx.map(|i| &self.persisted.schedules[i]);
        let saved = build_validated_schedule_rule(input, existing, now)?;
        let dto = schedule_rule_to_dto(&saved, now);

        if let Some(idx) = existing_idx {
            self.persisted.schedules[idx] = saved;
        } else {
            self.persisted.schedules.push(saved);
        }
        self.persist()?;
        Ok(dto)
    }

    pub fn delete_schedule(&mut self, id: &str) -> Result<bool, String> {
        let trimmed = id.trim();
        let before = self.persisted.schedules.len();
        self.persisted.schedules.retain(|r| r.id != trimmed);
        let removed = self.persisted.schedules.len() != before;
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    pub fn find_schedule(&self, id: &str) -> Option<PersistedScheduleRule> {
        let trimmed = id.trim();
        self.persisted
            .schedules
            .iter()
            .find(|r| r.id == trimmed)
            .cloned()
    }

    pub fn record_schedule_run(
        &mut self,
        id: &str,
        run_at: &str,
        status: &str,
        error: &str,
    ) -> Result<(), String> {
        if let Some(rule) = self.persisted.schedules.iter_mut().find(|r| r.id == id) {
            rule.last_run_at = run_at.to_owned();
            rule.last_status = status.to_owned();
            rule.last_error = error.to_owned();
            self.persist()?;
        }
        Ok(())
    }

    pub fn webhook_list_dto(&self, listener_running: bool) -> WebhookListDto {
        let port = self.persisted.webhooks.listen_port;
        let hooks = self
            .persisted
            .webhooks
            .hooks
            .iter()
            .map(|h| webhook_rule_to_dto(h, port))
            .collect();
        WebhookListDto {
            listener_enabled: self.persisted.webhooks.listener_enabled,
            listener_running,
            listen_port: port,
            base_url: base_url_for_port(port),
            hooks,
        }
    }

    pub fn save_webhook(
        &mut self,
        input: WebhookRuleInput,
    ) -> Result<WebhookSaveResultDto, String> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err("Webhook name is required".to_owned());
        }
        if name.encode_utf16().count() > MAX_TITLE_CHARS {
            return Err(format!("Webhook name exceeds {MAX_TITLE_CHARS} characters"));
        }
        let prompt = input.prompt.trim();
        if prompt.encode_utf16().count() > MAX_PROMPT_CHARS {
            return Err(format!(
                "Webhook prompt exceeds {MAX_PROMPT_CHARS} characters"
            ));
        }

        let min_sec = u32::try_from(MIN_INTERVAL_MS / 1000).unwrap_or(MIN_WEBHOOK_INTERVAL_SECONDS);
        let min_interval_seconds = input.min_interval_seconds.max(min_sec);

        let existing_idx = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .and_then(|id| {
                self.persisted
                    .webhooks
                    .hooks
                    .iter()
                    .position(|h| h.id == id)
            });

        if existing_idx.is_none() && self.persisted.webhooks.hooks.len() >= MAX_SCHEDULES {
            return Err(format!("Maximum of {MAX_SCHEDULES} webhooks reached"));
        }

        let (rule, created_token) = if let Some(idx) = existing_idx {
            let prev = &self.persisted.webhooks.hooks[idx];
            let needs_new_token = input.rotate_token || !is_token(&prev.token);
            let (token, revealed) = if needs_new_token {
                let fresh = new_token();
                (fresh.clone(), Some(fresh))
            } else {
                (prev.token.clone(), None)
            };
            let mut updated = PersistedWebhookRule {
                id: prev.id.clone(),
                name: name.to_owned(),
                enabled: input.enabled,
                token,
                prompt: prompt.to_owned(),
                target_mode: input.target_mode,
                target_page_title: input.target_page_title.trim().to_owned(),
                min_interval_seconds,
                last_triggered_at: prev.last_triggered_at.clone(),
                trigger_count: prev.trigger_count,
                last_status: prev.last_status.clone(),
            };
            updated.normalize();
            self.persisted.webhooks.hooks[idx] = updated.clone();
            (updated, revealed)
        } else {
            let fresh = new_token();
            let id = input
                .id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| generate_rule_id("wh"));
            let mut created = PersistedWebhookRule {
                id,
                name: name.to_owned(),
                enabled: input.enabled,
                token: fresh.clone(),
                prompt: prompt.to_owned(),
                target_mode: input.target_mode,
                target_page_title: input.target_page_title.trim().to_owned(),
                min_interval_seconds,
                last_triggered_at: String::new(),
                trigger_count: 0,
                last_status: String::new(),
            };
            created.normalize();
            self.persisted.webhooks.hooks.push(created.clone());
            (created, Some(fresh))
        };

        self.persist()?;
        let port = self.persisted.webhooks.listen_port;
        let endpoint_url = created_token
            .as_deref()
            .map(|tok| endpoint_url_for(port, tok));
        Ok(WebhookSaveResultDto {
            rule: webhook_rule_to_dto(&rule, port),
            created_token,
            endpoint_url,
        })
    }

    pub fn delete_webhook(&mut self, id: &str) -> Result<bool, String> {
        let trimmed = id.trim();
        let before = self.persisted.webhooks.hooks.len();
        self.persisted.webhooks.hooks.retain(|h| h.id != trimmed);
        let removed = self.persisted.webhooks.hooks.len() != before;
        if let Some((_, limiter)) = self.hook_rate_limits.get_mut(trimmed) {
            limiter.forget(trimmed);
        }
        self.hook_rate_limits.remove(trimmed);
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    pub fn find_webhook(&self, id: &str) -> Option<PersistedWebhookRule> {
        let trimmed = id.trim();
        self.persisted
            .webhooks
            .hooks
            .iter()
            .find(|h| h.id == trimmed)
            .cloned()
    }

    /// Looks up an enabled webhook matching `given_token` in constant time via
    /// [`brulion_webhook::find_token`] and [`brulion_webhook::same_token`].
    pub fn find_enabled_webhook_by_token(&self, given_token: &str) -> Option<PersistedWebhookRule> {
        let known: Vec<&str> = self
            .persisted
            .webhooks
            .hooks
            .iter()
            .map(|h| if h.enabled { h.token.as_str() } else { "" })
            .collect();
        let idx = find_token(&known, given_token)?;
        let candidate = self.persisted.webhooks.hooks.get(idx)?;
        if candidate.enabled && same_token(&candidate.token, given_token) {
            Some(candidate.clone())
        } else {
            None
        }
    }

    pub fn allow_http_peer(&mut self, peer_key: &str, now_ms: i64) -> bool {
        self.http_window.allow(peer_key, now_ms)
    }

    /// Returns how many milliseconds `hook_id` must wait before running again (`0` = allowed now).
    pub fn webhook_wait_ms(
        &mut self,
        hook_id: &str,
        min_interval_seconds: u32,
        now_ms: i64,
    ) -> i64 {
        let min_sec = u32::try_from(MIN_INTERVAL_MS / 1000).unwrap_or(MIN_WEBHOOK_INTERVAL_SECONDS);
        let clamped_sec = min_interval_seconds.max(min_sec);
        let interval_ms = i64::from(clamped_sec) * 1000;
        let entry = self
            .hook_rate_limits
            .entry(hook_id.to_owned())
            .or_insert_with(|| (clamped_sec, RateLimit::new(interval_ms)));
        if entry.0 != clamped_sec {
            *entry = (clamped_sec, RateLimit::new(interval_ms));
        }
        entry.1.wait(hook_id, now_ms)
    }

    /// Marks `hook_id` as having run at `now_ms`, updates stats, and persists `shell-state.json`.
    pub fn record_webhook_trigger(
        &mut self,
        hook_id: &str,
        min_interval_seconds: u32,
        now_ms: i64,
        triggered_at: &str,
        status: &str,
    ) -> Result<(), String> {
        let min_sec = u32::try_from(MIN_INTERVAL_MS / 1000).unwrap_or(MIN_WEBHOOK_INTERVAL_SECONDS);
        let clamped_sec = min_interval_seconds.max(min_sec);
        let interval_ms = i64::from(clamped_sec) * 1000;
        let entry = self
            .hook_rate_limits
            .entry(hook_id.to_owned())
            .or_insert_with(|| (clamped_sec, RateLimit::new(interval_ms)));
        if entry.0 != clamped_sec {
            *entry = (clamped_sec, RateLimit::new(interval_ms));
        }
        entry.1.ran(hook_id, now_ms);

        if let Some(hook) = self
            .persisted
            .webhooks
            .hooks
            .iter_mut()
            .find(|h| h.id == hook_id)
        {
            hook.last_triggered_at = triggered_at.to_owned();
            hook.trigger_count = hook.trigger_count.saturating_add(1);
            hook.last_status = status.to_owned();
            self.persist()?;
        }
        Ok(())
    }

    pub fn set_listener_settings(&mut self, enabled: bool, port: u16) -> Result<(), String> {
        self.persisted.webhooks.listener_enabled = enabled;
        if port > 0 {
            self.persisted.webhooks.listen_port = port;
        }
        self.persist()
    }
}

struct RunningFlagGuard(Arc<AtomicBool>);

impl Drop for RunningFlagGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Active loopback webhook TCP listener handle; dropping stops and joins the worker thread.
pub struct WebhookListenerHandle {
    port: u16,
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl fmt::Debug for WebhookListenerHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebhookListenerHandle")
            .field("port", &self.port)
            .field("running", &self.is_running())
            .finish()
    }
}

impl WebhookListenerHandle {
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for WebhookListenerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Managed Tauri state owning persisted automation rules and the optional loopback webhook HTTP
/// listener.
#[derive(Debug, Default)]
pub struct AutomationRuntime {
    state: Arc<Mutex<AutomationState>>,
    listener: Mutex<Option<WebhookListenerHandle>>,
}

impl AutomationRuntime {
    pub fn with_state_path(state_path: Option<PathBuf>) -> Self {
        Self {
            state: Arc::new(Mutex::new(AutomationState::with_state_path(state_path))),
            listener: Mutex::new(None),
        }
    }

    pub fn state_arc(&self) -> Arc<Mutex<AutomationState>> {
        Arc::clone(&self.state)
    }

    pub fn is_listener_running(&self) -> bool {
        let guard = self.listener.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .as_ref()
            .is_some_and(WebhookListenerHandle::is_running)
    }

    pub fn persisted_listener_config(&self) -> (bool, u16) {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        (
            guard.persisted().webhooks.listener_enabled,
            guard.persisted().webhooks.listen_port,
        )
    }

    pub fn stop_listener(&self) {
        let mut guard = self.listener.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut handle) = guard.take() {
            handle.stop();
        }
    }

    pub fn start_listener_for_app<R: Runtime>(
        &self,
        app: AppHandle<R>,
        port: u16,
    ) -> Result<(), String> {
        let state_arc = self.state_arc();
        let rt_handle = tauri::async_runtime::handle();
        let handler: WebhookRequestHandler = Arc::new(move |req| {
            let now = current_now();
            let now_ms = current_now_ms();
            process_webhook_http_request(&state_arc, &req, &now, now_ms, |hook, formatted, body| {
                execute_webhook_for_app(&app, &rt_handle, hook, formatted, body, &now)
            })
        });

        let mut guard = self.listener.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut existing) = guard.take() {
            existing.stop();
        }
        let handle = spawn_loopback_webhook_listener(port, handler)?;
        *guard = Some(handle);
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Vault note writer & Backend refresh
// ---------------------------------------------------------------------------

/// Appends a dated Markdown section produced by a scheduled AI run or webhook trigger into today's
/// journal or the configured target page inside `vault_root`.
pub fn write_automation_output_to_vault(
    vault_root: &str,
    target_mode: AutomationTargetMode,
    target_page_title: &str,
    section_heading: &str,
    body_markdown: &str,
    now: &Now,
) -> Result<String, String> {
    let vault_path = validate_root(vault_root)?;
    let vault_root_norm = normalize_root_str(&vault_path.to_string_lossy());

    let fs: Arc<dyn VaultFs> = Arc::new(StdFs::new());
    let clock: Arc<dyn VaultClock> = Arc::new(SystemClock);
    let mut vault = Vault::new(&vault_root_norm, "", fs, clock);
    vault
        .open()
        .map_err(|e| format!("Cannot open active vault: {e}"))?;

    let target_path = match target_mode {
        AutomationTargetMode::Journal => {
            let ensured = ensure_journal(
                &mut vault,
                now.date(),
                now,
                UiLocale::English,
                ChangeSource::System,
            );
            if ensured.path.is_empty() {
                let err_msg = if ensured.error.is_empty() {
                    "Could not resolve today's journal path".to_owned()
                } else {
                    ensured.error
                };
                return Err(err_msg);
            }
            ensured.path
        }
        AutomationTargetMode::Page => {
            let title = if target_page_title.trim().is_empty() {
                "Automations"
            } else {
                target_page_title.trim()
            };
            let path = new_page_path(&vault, title);
            if path.is_empty() {
                return Err("Invalid target page title".to_owned());
            }
            path
        }
    };

    let existing = vault.read_text(&target_path).unwrap_or_default();
    let timestamp = wall_clock(now).to_string();
    let clean_heading = section_heading.trim().replace(['\r', '\n'], " ");
    let clean_body = body_markdown.trim();
    let section = format!("## {clean_heading} ({timestamp})\n\n{clean_body}");
    let next_content = if existing.trim().is_empty() {
        format!("{section}\n")
    } else {
        format!("{}\n\n{section}\n", existing.trim_end())
    };

    if !vault.write_text(&target_path, &next_content, ChangeSource::System) {
        return Err(format!(
            "Cannot write automation note {target_path}: {}",
            vault.error_string()
        ));
    }

    Ok(target_path)
}

fn refresh_backend_sync<R: Runtime>(app: &AppHandle<R>, vault_root: &str) {
    let events = {
        let state = app.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_external_change(vault_root);
        backend.drain_events()
    };
    for ev in events {
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT}: {e}");
        }
    }
}

async fn refresh_backend_async<R: Runtime>(
    app: &AppHandle<R>,
    vault_root: String,
) -> Result<(), String> {
    let app_clone = app.clone();
    let events = tauri::async_runtime::spawn_blocking(move || {
        let state = app_clone.state::<Mutex<AppBackend>>();
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        backend.on_external_change(&vault_root);
        backend.drain_events()
    })
    .await
    .map_err(|e| format!("Vault refresh task failed: {e}"))?;

    for ev in events {
        if let Err(e) = app.emit(SHELL_EVENT, ev) {
            log::warn!("cannot emit {SHELL_EVENT}: {e}");
        }
    }
    Ok(())
}

fn format_webhook_note_markdown(
    hook: &PersistedWebhookRule,
    formatted_message: &str,
    body: &Body,
    ai_reply: Option<&crate::ai::AiSendResultDto>,
) -> (String, bool) {
    match ai_reply {
        Some(reply) if reply.ok && !reply.text.trim().is_empty() => {
            let model_note = if reply.model.trim().is_empty() {
                String::new()
            } else {
                format!("_Model: {}_\n\n", reply.model.trim())
            };
            let kind = kind_name(body.kind);
            let out = format!(
                "{model_note}{}\n\n> Webhook `{}` payload ({kind}, {} B)",
                reply.text.trim(),
                hook.name,
                body.bytes
            );
            (out, true)
        }
        Some(reply) => {
            let err_msg = reply
                .error
                .as_deref()
                .unwrap_or("AI provider call failed; captured raw webhook payload");
            let out = format!("> AI provider error: {err_msg}\n\n{formatted_message}");
            (out, false)
        }
        None => (formatted_message.to_owned(), true),
    }
}

fn execute_webhook_for_app<R: Runtime>(
    app: &AppHandle<R>,
    rt_handle: &tauri::async_runtime::RuntimeHandle,
    hook: &PersistedWebhookRule,
    formatted_message: &str,
    body: &Body,
    now: &Now,
) -> Result<String, String> {
    let (vault_root, ai_cfg): (Option<String>, PersistedAiConfig) = {
        let state = app.state::<Mutex<AppBackend>>();
        let backend = state.lock().unwrap_or_else(|e| e.into_inner());
        (
            backend.active_vault_path().map(str::to_owned),
            backend.ai_config(),
        )
    };

    let Some(vault_root) = vault_root else {
        return Err("No active vault is open".to_owned());
    };

    let ai_reply = if ai_cfg.provider != AiProviderKind::None && !hook.prompt.trim().is_empty() {
        Some(rt_handle.block_on(run_prompt_with_config(
            &ai_cfg,
            formatted_message,
            Some("notes"),
        )))
    } else {
        None
    };

    let (markdown, _ai_ok) =
        format_webhook_note_markdown(hook, formatted_message, body, ai_reply.as_ref());
    let heading = format!("Webhook: {}", hook.name);
    let output_path = write_automation_output_to_vault(
        &vault_root,
        hook.target_mode,
        &hook.target_page_title,
        &heading,
        &markdown,
        now,
    )?;
    refresh_backend_sync(app, &vault_root);
    Ok(output_path)
}

// ---------------------------------------------------------------------------
// Loopback-only HTTP Webhook Listener (`127.0.0.1`)
// ---------------------------------------------------------------------------

/// Parsed incoming HTTP request handled by the local webhook server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookHttpRequest {
    pub method: String,
    pub path: String,
    pub content_type: String,
    pub body: Vec<u8>,
    pub peer_addr: String,
}

/// JSON HTTP response produced by the local webhook server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebhookHttpResponse {
    pub status: u16,
    pub reason: &'static str,
    pub retry_after_secs: Option<u64>,
    pub json_body: String,
}

impl WebhookHttpResponse {
    fn json(
        status: u16,
        reason: &'static str,
        retry_after_secs: Option<u64>,
        val: serde_json::Value,
    ) -> Self {
        Self {
            status,
            reason,
            retry_after_secs,
            json_body: val.to_string(),
        }
    }

    fn error(status: u16, reason: &'static str, message: &str) -> Self {
        Self::json(
            status,
            reason,
            None,
            serde_json::json!({ "ok": false, "error": message }),
        )
    }
}

/// Processes a single incoming webhook HTTP request using `brulion_webhook` validation,
/// constant-time token matching, per-address [`Window`], and per-hook [`RateLimit`].
pub fn process_webhook_http_request<F>(
    state: &Arc<Mutex<AutomationState>>,
    req: &WebhookHttpRequest,
    now: &Now,
    now_ms: i64,
    execute_hook: F,
) -> WebhookHttpResponse
where
    F: FnOnce(&PersistedWebhookRule, &str, &Body) -> Result<String, String>,
{
    if !req.method.eq_ignore_ascii_case("POST") {
        return WebhookHttpResponse::error(405, "Method Not Allowed", "Only POST is allowed");
    }

    let hook = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.allow_http_peer(&req.peer_addr, now_ms) {
            return WebhookHttpResponse::json(
                429,
                "Too Many Requests",
                Some(60),
                serde_json::json!({
                    "ok": false,
                    "error": "Too many requests from this address",
                    "retryAfterSeconds": 60,
                }),
            );
        }

        let given = token_of_path(req.path.as_bytes());
        let Some(hook) = guard.find_enabled_webhook_by_token(&given) else {
            log::warn!(
                "webhook unauthorized request for path {}",
                mask_paths(&req.path)
            );
            return WebhookHttpResponse::error(401, "Unauthorized", "Unauthorized webhook token");
        };

        let wait_ms = guard.webhook_wait_ms(&hook.id, hook.min_interval_seconds, now_ms);
        if wait_ms > 0 {
            let retry_secs = wait_ms_to_retry_secs(wait_ms);
            return WebhookHttpResponse::json(
                429,
                "Too Many Requests",
                Some(retry_secs),
                serde_json::json!({
                    "ok": false,
                    "error": format!("Webhook rate limited; retry in {retry_secs}s"),
                    "retryAfterSeconds": retry_secs,
                }),
            );
        }

        hook
    };

    let parsed_body = match read_body(&req.body, req.content_type.as_bytes()) {
        Ok(b) => b,
        Err(BodyError::TooLarge) => {
            return WebhookHttpResponse::error(
                413,
                "Payload Too Large",
                "Payload exceeds maximum allowed size (1 MiB)",
            );
        }
        Err(BodyError::NotUtf8) => {
            return WebhookHttpResponse::error(400, "Bad Request", "Body must be valid UTF-8");
        }
        Err(BodyError::Charset) => {
            return WebhookHttpResponse::error(
                400,
                "Bad Request",
                "Only UTF-8 / US-ASCII charsets are supported",
            );
        }
        Err(BodyError::Binary) => {
            return WebhookHttpResponse::error(
                400,
                "Bad Request",
                "Binary control characters are not allowed in webhook payloads",
            );
        }
    };

    let formatted = webhook_message(&hook.prompt, &parsed_body, false);
    let timestamp = wall_clock(now).to_string();

    match execute_hook(&hook, &formatted, &parsed_body) {
        Ok(output_page_path) => {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(e) = guard.record_webhook_trigger(
                &hook.id,
                hook.min_interval_seconds,
                now_ms,
                &timestamp,
                "ok",
            ) {
                log::warn!("cannot persist webhook trigger stats: {e}");
            }
            WebhookHttpResponse::json(
                200,
                "OK",
                None,
                serde_json::json!({
                    "ok": true,
                    "outputPagePath": output_page_path,
                    "bodyKind": kind_name(parsed_body.kind),
                }),
            )
        }
        Err(err_msg) => {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            let _ = guard.record_webhook_trigger(
                &hook.id,
                hook.min_interval_seconds,
                now_ms,
                &timestamp,
                "error",
            );
            WebhookHttpResponse::error(500, "Internal Server Error", &err_msg)
        }
    }
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some((pos, pos + 4));
    }
    if let Some(pos) = buf.windows(2).position(|w| w == b"\n\n") {
        return Some((pos, pos + 2));
    }
    None
}

fn read_http_request(
    stream: &mut TcpStream,
    peer_addr: String,
) -> Result<WebhookHttpRequest, WebhookHttpResponse> {
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];

    let (header_end, body_start) = loop {
        if let Some(bounds) = find_header_end(&buf) {
            break bounds;
        }
        if buf.len() >= MAX_HTTP_HEADER_BYTES {
            return Err(WebhookHttpResponse::error(
                431,
                "Request Header Fields Too Large",
                "HTTP headers exceed maximum size",
            ));
        }
        let n = stream.read(&mut chunk).map_err(|_| {
            WebhookHttpResponse::error(400, "Bad Request", "Failed to read HTTP request")
        })?;
        if n == 0 {
            return Err(WebhookHttpResponse::error(
                400,
                "Bad Request",
                "Incomplete HTTP request",
            ));
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let header_str = std::str::from_utf8(&buf[..header_end]).map_err(|_| {
        WebhookHttpResponse::error(400, "Bad Request", "HTTP headers must be valid UTF-8")
    })?;

    let mut lines = header_str.lines();
    let request_line = lines.next().ok_or_else(|| {
        WebhookHttpResponse::error(400, "Bad Request", "Missing HTTP request line")
    })?;
    let mut parts = request_line.split_ascii_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| WebhookHttpResponse::error(400, "Bad Request", "Missing HTTP method"))?
        .to_owned();
    let raw_target = parts
        .next()
        .ok_or_else(|| WebhookHttpResponse::error(400, "Bad Request", "Missing request path"))?;
    let path = raw_target
        .split('?')
        .next()
        .unwrap_or(raw_target)
        .to_owned();

    let mut content_length: Option<usize> = None;
    let mut content_type = String::new();

    for line in lines {
        let Some((raw_name, raw_val)) = line.split_once(':') else {
            continue;
        };
        let name = raw_name.trim();
        let val = raw_val.trim();
        if name.eq_ignore_ascii_case("content-length") {
            let parsed = val.parse::<usize>().map_err(|_| {
                WebhookHttpResponse::error(400, "Bad Request", "Invalid Content-Length header")
            })?;
            if parsed > MAX_BODY_BYTES {
                return Err(WebhookHttpResponse::error(
                    413,
                    "Payload Too Large",
                    "Payload exceeds maximum allowed size (1 MiB)",
                ));
            }
            content_length = Some(parsed);
        } else if name.eq_ignore_ascii_case("content-type") {
            content_type = val.to_owned();
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            && val.to_ascii_lowercase().contains("chunked")
        {
            return Err(WebhookHttpResponse::error(
                411,
                "Length Required",
                "Chunked transfer encoding is not supported; include Content-Length",
            ));
        }
    }

    let leftover = &buf[body_start..];
    let body = match content_length {
        Some(expected) => {
            let mut body = Vec::with_capacity(expected);
            let initial = leftover.len().min(expected);
            body.extend_from_slice(&leftover[..initial]);
            while body.len() < expected {
                let remaining = expected - body.len();
                let to_read = remaining.min(chunk.len());
                let n = stream.read(&mut chunk[..to_read]).map_err(|_| {
                    WebhookHttpResponse::error(
                        400,
                        "Bad Request",
                        "Failed while reading request body",
                    )
                })?;
                if n == 0 {
                    return Err(WebhookHttpResponse::error(
                        400,
                        "Bad Request",
                        "Unexpected EOF while reading request body",
                    ));
                }
                body.extend_from_slice(&chunk[..n]);
            }
            body
        }
        None => {
            if leftover.len() > MAX_BODY_BYTES {
                return Err(WebhookHttpResponse::error(
                    413,
                    "Payload Too Large",
                    "Payload exceeds maximum allowed size (1 MiB)",
                ));
            }
            leftover.to_vec()
        }
    };

    Ok(WebhookHttpRequest {
        method,
        path,
        content_type,
        body,
        peer_addr,
    })
}

fn write_http_response(stream: &mut TcpStream, resp: &WebhookHttpResponse) {
    let mut header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n",
        resp.status,
        resp.reason,
        resp.json_body.len()
    );
    if let Some(secs) = resp.retry_after_secs {
        header.push_str(&format!("Retry-After: {secs}\r\n"));
    }
    header.push_str("\r\n");
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(resp.json_body.as_bytes());
    let _ = stream.flush();
}

/// Spawns a loopback-only (`127.0.0.1:<port>`) HTTP webhook listener thread.
pub fn spawn_loopback_webhook_listener(
    port: u16,
    handler: WebhookRequestHandler,
) -> Result<WebhookListenerHandle, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr)
        .map_err(|e| format!("Cannot bind local webhook listener on 127.0.0.1:{port}: {e}"))?;
    let bound_port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Cannot configure non-blocking webhook listener: {e}"))?;

    let stop = Arc::new(AtomicBool::new(false));
    let running = Arc::new(AtomicBool::new(true));
    let stop_flag = Arc::clone(&stop);
    let running_flag = Arc::clone(&running);

    let join = thread::Builder::new()
        .name(format!("brulion-webhook-{bound_port}"))
        .spawn(move || {
            let _guard = RunningFlagGuard(running_flag);
            while !stop_flag.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, peer)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(HTTP_IO_TIMEOUT));
                        let _ = stream.set_write_timeout(Some(HTTP_IO_TIMEOUT));
                        let peer_key = peer.ip().to_string();
                        let response = match read_http_request(&mut stream, peer_key) {
                            Ok(req) => handler(req),
                            Err(err_resp) => err_resp,
                        };
                        write_http_response(&mut stream, &response);
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(LISTENER_POLL_INTERVAL);
                    }
                    Err(e) => {
                        log::warn!("webhook listener accept error on 127.0.0.1:{bound_port}: {e}");
                        thread::sleep(LISTENER_POLL_INTERVAL);
                    }
                }
            }
        })
        .map_err(|e| format!("Cannot spawn webhook listener thread: {e}"))?;

    Ok(WebhookListenerHandle {
        port: bound_port,
        stop,
        running,
        join: Some(join),
    })
}

/// Inputs for running the in-process webhook trigger pipeline ([`run_webhook_trigger_pipeline`]).
#[derive(Debug)]
pub struct WebhookTriggerContext<'a> {
    pub payload: &'a [u8],
    pub content_type: &'a str,
    pub vault_root: &'a str,
    pub now: &'a Now,
    pub now_ms: i64,
    pub ai_reply: Option<&'a crate::ai::AiSendResultDto>,
}

/// Core in-process webhook test trigger pipeline (used by `webhook_test_trigger` and unit tests).
pub fn run_webhook_trigger_pipeline(
    state: &Arc<Mutex<AutomationState>>,
    hook: &PersistedWebhookRule,
    ctx: &WebhookTriggerContext<'_>,
) -> WebhookTriggerResultDto {
    let wait_ms = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        guard.webhook_wait_ms(&hook.id, hook.min_interval_seconds, ctx.now_ms)
    };
    if wait_ms > 0 {
        let retry_secs = wait_ms_to_retry_secs(wait_ms);
        return WebhookTriggerResultDto {
            ok: false,
            status_code: 429,
            output_page_path: String::new(),
            body_kind: String::new(),
            preview: String::new(),
            message: format!("Rate limited — wait {retry_secs}s before triggering again"),
        };
    }

    let parsed_body = match read_body(ctx.payload, ctx.content_type.as_bytes()) {
        Ok(b) => b,
        Err(BodyError::TooLarge) => {
            return WebhookTriggerResultDto {
                ok: false,
                status_code: 413,
                output_page_path: String::new(),
                body_kind: String::new(),
                preview: String::new(),
                message: "Payload exceeds maximum allowed size (1 MiB)".to_owned(),
            };
        }
        Err(BodyError::NotUtf8) => {
            return WebhookTriggerResultDto {
                ok: false,
                status_code: 400,
                output_page_path: String::new(),
                body_kind: String::new(),
                preview: String::new(),
                message: "Payload must be valid UTF-8".to_owned(),
            };
        }
        Err(BodyError::Charset) => {
            return WebhookTriggerResultDto {
                ok: false,
                status_code: 400,
                output_page_path: String::new(),
                body_kind: String::new(),
                preview: String::new(),
                message: "Only UTF-8 / US-ASCII charsets are supported".to_owned(),
            };
        }
        Err(BodyError::Binary) => {
            return WebhookTriggerResultDto {
                ok: false,
                status_code: 400,
                output_page_path: String::new(),
                body_kind: String::new(),
                preview: String::new(),
                message: "Payload contains disallowed binary control characters".to_owned(),
            };
        }
    };

    let formatted = webhook_message(&hook.prompt, &parsed_body, false);
    let (markdown, ai_ok) =
        format_webhook_note_markdown(hook, &formatted, &parsed_body, ctx.ai_reply);
    let heading = format!("Webhook: {}", hook.name);
    let timestamp = wall_clock(ctx.now).to_string();

    match write_automation_output_to_vault(
        ctx.vault_root,
        hook.target_mode,
        &hook.target_page_title,
        &heading,
        &markdown,
        ctx.now,
    ) {
        Ok(output_page_path) => {
            let status = if ai_ok { "ok" } else { "error" };
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            let _ = guard.record_webhook_trigger(
                &hook.id,
                hook.min_interval_seconds,
                ctx.now_ms,
                &timestamp,
                status,
            );
            WebhookTriggerResultDto {
                ok: true,
                status_code: 200,
                output_page_path: output_page_path.clone(),
                body_kind: kind_name(parsed_body.kind).to_owned(),
                preview: truncate_chars(&markdown, MAX_PREVIEW_CHARS),
                message: format!("Webhook processed and saved to {output_page_path}"),
            }
        }
        Err(err_msg) => {
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            let _ = guard.record_webhook_trigger(
                &hook.id,
                hook.min_interval_seconds,
                ctx.now_ms,
                &timestamp,
                "error",
            );
            WebhookTriggerResultDto {
                ok: false,
                status_code: 500,
                output_page_path: String::new(),
                body_kind: kind_name(parsed_body.kind).to_owned(),
                preview: String::new(),
                message: err_msg,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tauri commands — Scheduled AI Conversations (`brulion-schedule`)
// ---------------------------------------------------------------------------

/// Lists all persisted scheduled AI conversation rules with computed `nextRunAt` and `dueCount`.
#[tauri::command]
pub async fn schedule_list<R: Runtime>(app: AppHandle<R>) -> Result<ScheduleListDto, String> {
    let runtime = app.state::<AutomationRuntime>();
    let state_arc = runtime.state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let now = current_now();
        let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        Ok::<_, String>(guard.schedule_list_dto(&now))
    })
    .await
    .map_err(|e| format!("Schedule list task failed: {e}"))?
}

/// Validates via `brulion-schedule`, persists to `shell-state.json`, and returns the saved rule.
#[tauri::command]
pub async fn schedule_save<R: Runtime>(
    app: AppHandle<R>,
    rule: ScheduleRuleInput,
) -> Result<ScheduleRuleDto, String> {
    let runtime = app.state::<AutomationRuntime>();
    let state_arc = runtime.state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let now = current_now();
        let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        guard.save_schedule(rule, &now)
    })
    .await
    .map_err(|e| format!("Schedule save task failed: {e}"))?
}

/// Deletes a scheduled AI conversation rule by ID and persists the updated state.
#[tauri::command]
pub async fn schedule_delete<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<AutomationOkDto, String> {
    let runtime = app.state::<AutomationRuntime>();
    let state_arc = runtime.state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        let ok = guard.delete_schedule(&id)?;
        Ok::<_, String>(AutomationOkDto { ok })
    })
    .await
    .map_err(|e| format!("Schedule delete task failed: {e}"))?
}

/// Executes a scheduled AI conversation rule immediately against the configured real AI provider,
/// appends the reply to today's journal or target page inside the active vault, refreshes
/// `AppBackend`, and emits `vault.changed`.
#[tauri::command]
pub async fn schedule_run_now<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<ScheduleRunResultDto, String> {
    let state_arc = app.state::<AutomationRuntime>().state_arc();
    let app_for_read = app.clone();
    let state_for_read = Arc::clone(&state_arc);
    let rule_id = id.trim().to_owned();

    let (rule, vault_root, ai_cfg) = tauri::async_runtime::spawn_blocking(move || {
        let rule = {
            let guard = state_for_read.lock().unwrap_or_else(|e| e.into_inner());
            guard.find_schedule(&rule_id)
        };
        let (vault_root, ai_cfg) = {
            let backend_state = app_for_read.state::<Mutex<AppBackend>>();
            let backend = backend_state.lock().unwrap_or_else(|e| e.into_inner());
            (
                backend.active_vault_path().map(str::to_owned),
                backend.ai_config(),
            )
        };
        (rule, vault_root, ai_cfg)
    })
    .await
    .map_err(|e| format!("Schedule lookup task failed: {e}"))?;

    let Some(rule) = rule else {
        return Err(format!("Schedule '{id}' not found"));
    };

    let now = current_now();
    let now_str = wall_clock(&now).to_string();

    let Some(vault_root) = vault_root else {
        let msg = "Open a vault before running a scheduled AI conversation".to_owned();
        let state_for_err = Arc::clone(&state_arc);
        let id_clone = rule.id.clone();
        let now_clone = now_str.clone();
        let msg_clone = msg.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let mut guard = state_for_err.lock().unwrap_or_else(|e| e.into_inner());
            let _ = guard.record_schedule_run(&id_clone, &now_clone, "error", &msg_clone);
        })
        .await;
        return Ok(ScheduleRunResultDto {
            ok: false,
            output_page_path: String::new(),
            reply_preview: String::new(),
            message: msg,
        });
    };

    let ai_result = run_prompt_with_config(&ai_cfg, &rule.prompt, Some("notes")).await;
    if !ai_result.ok {
        let err_msg = ai_result
            .error
            .unwrap_or_else(|| "Configure an AI provider in Settings → AI first".to_owned());
        let state_for_err = Arc::clone(&state_arc);
        let id_clone = rule.id.clone();
        let now_clone = now_str.clone();
        let err_clone = err_msg.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let mut guard = state_for_err.lock().unwrap_or_else(|e| e.into_inner());
            let _ = guard.record_schedule_run(&id_clone, &now_clone, "error", &err_clone);
        })
        .await;
        return Ok(ScheduleRunResultDto {
            ok: false,
            output_page_path: String::new(),
            reply_preview: String::new(),
            message: err_msg,
        });
    }

    let model_line = if ai_result.model.trim().is_empty() {
        String::new()
    } else {
        format!("_Model: {}_\n\n", ai_result.model.trim())
    };
    let markdown = format!("{model_line}{}", ai_result.text.trim());
    let heading = format!("AI Schedule: {}", rule.name);
    let preview = truncate_chars(ai_result.text.trim(), MAX_PREVIEW_CHARS);

    let vault_for_write = vault_root.clone();
    let target_mode = rule.target_mode;
    let target_page_title = rule.target_page_title.clone();
    let now_for_write = now.clone();
    let write_res = tauri::async_runtime::spawn_blocking(move || {
        write_automation_output_to_vault(
            &vault_for_write,
            target_mode,
            &target_page_title,
            &heading,
            &markdown,
            &now_for_write,
        )
    })
    .await
    .map_err(|e| format!("Schedule write task failed: {e}"))?;

    match write_res {
        Ok(output_page_path) => {
            refresh_backend_async(&app, vault_root).await?;
            let state_for_ok = Arc::clone(&state_arc);
            let id_clone = rule.id.clone();
            let now_clone = now_str.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let mut guard = state_for_ok.lock().unwrap_or_else(|e| e.into_inner());
                let _ = guard.record_schedule_run(&id_clone, &now_clone, "ok", "");
            })
            .await;

            Ok(ScheduleRunResultDto {
                ok: true,
                output_page_path: output_page_path.clone(),
                reply_preview: preview,
                message: format!("Saved scheduled AI response to {output_page_path}"),
            })
        }
        Err(err_msg) => {
            let state_for_err = Arc::clone(&state_arc);
            let id_clone = rule.id.clone();
            let now_clone = now_str.clone();
            let err_clone = err_msg.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let mut guard = state_for_err.lock().unwrap_or_else(|e| e.into_inner());
                let _ = guard.record_schedule_run(&id_clone, &now_clone, "error", &err_clone);
            })
            .await;

            Ok(ScheduleRunResultDto {
                ok: false,
                output_page_path: String::new(),
                reply_preview: String::new(),
                message: err_msg,
            })
        }
    }
}

/// Evaluates all enabled scheduled AI rules via `brulion_schedule::Schedule::is_due`.
#[tauri::command]
pub async fn schedule_check_due<R: Runtime>(
    app: AppHandle<R>,
) -> Result<ScheduleDueResultDto, String> {
    let runtime = app.state::<AutomationRuntime>();
    let state_arc = runtime.state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let now = current_now();
        let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        Ok::<_, String>(guard.schedule_due_dto(&now))
    })
    .await
    .map_err(|e| format!("Schedule due-check task failed: {e}"))?
}

// ---------------------------------------------------------------------------
// Tauri commands — Webhook Automation (`brulion-webhook`)
// ---------------------------------------------------------------------------

/// Lists persisted webhook rules (with masked token previews only) and loopback listener status.
#[tauri::command]
pub async fn webhook_list<R: Runtime>(app: AppHandle<R>) -> Result<WebhookListDto, String> {
    let runtime = app.state::<AutomationRuntime>();
    let running = runtime.is_listener_running();
    let state_arc = runtime.state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        Ok::<_, String>(guard.webhook_list_dto(running))
    })
    .await
    .map_err(|e| format!("Webhook list task failed: {e}"))?
}

/// Creates a new webhook (generating a 32-byte `brulion_webhook::new_token`) or updates an
/// existing one (optionally rotating the token), returning the raw token ONLY on create/rotate.
#[tauri::command]
pub async fn webhook_save<R: Runtime>(
    app: AppHandle<R>,
    input: WebhookRuleInput,
) -> Result<WebhookSaveResultDto, String> {
    let runtime = app.state::<AutomationRuntime>();
    let state_arc = runtime.state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        guard.save_webhook(input)
    })
    .await
    .map_err(|e| format!("Webhook save task failed: {e}"))?
}

/// Deletes a webhook rule by ID and forgets its in-memory rate-limit state.
#[tauri::command]
pub async fn webhook_delete<R: Runtime>(
    app: AppHandle<R>,
    id: String,
) -> Result<AutomationOkDto, String> {
    let runtime = app.state::<AutomationRuntime>();
    let state_arc = runtime.state_arc();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        let ok = guard.delete_webhook(&id)?;
        Ok::<_, String>(AutomationOkDto { ok })
    })
    .await
    .map_err(|e| format!("Webhook delete task failed: {e}"))?
}

/// Starts or stops the local loopback-only (`127.0.0.1:<port>`) HTTP webhook listener and persists
/// the setting to `shell-state.json`.
#[tauri::command]
pub async fn webhook_set_listener<R: Runtime>(
    app: AppHandle<R>,
    enabled: bool,
    port: u16,
) -> Result<WebhookListDto, String> {
    if (enabled && port < 1024) || (!enabled && port != 0 && port < 1024) {
        return Err("Webhook port must be between 1024 and 65535".to_owned());
    }

    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = app_clone.state::<AutomationRuntime>();
        let effective_port = if port >= 1024 {
            port
        } else {
            runtime.persisted_listener_config().1
        };

        if enabled {
            runtime.start_listener_for_app(app_clone.clone(), effective_port)?;
        } else {
            runtime.stop_listener();
        }

        let running = runtime.is_listener_running();
        let state_arc = runtime.state_arc();
        let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        guard.set_listener_settings(enabled, effective_port)?;
        Ok::<_, String>(guard.webhook_list_dto(running))
    })
    .await
    .map_err(|e| format!("Webhook listener task failed: {e}"))?
}

/// Runs the exact `brulion-webhook` `read_body` + `message` + `RateLimit` + vault-write pipeline
/// in-process so users can test a webhook directly inside Brulion without external HTTP tools.
#[tauri::command]
pub async fn webhook_test_trigger<R: Runtime>(
    app: AppHandle<R>,
    id: String,
    payload: String,
    content_type: Option<String>,
) -> Result<WebhookTriggerResultDto, String> {
    let state_arc = app.state::<AutomationRuntime>().state_arc();
    let app_for_read = app.clone();
    let state_for_read = Arc::clone(&state_arc);
    let hook_id = id.trim().to_owned();

    let (hook, vault_root, ai_cfg) = tauri::async_runtime::spawn_blocking(move || {
        let hook = {
            let guard = state_for_read.lock().unwrap_or_else(|e| e.into_inner());
            guard.find_webhook(&hook_id)
        };
        let (vault_root, ai_cfg) = {
            let backend_state = app_for_read.state::<Mutex<AppBackend>>();
            let backend = backend_state.lock().unwrap_or_else(|e| e.into_inner());
            (
                backend.active_vault_path().map(str::to_owned),
                backend.ai_config(),
            )
        };
        (hook, vault_root, ai_cfg)
    })
    .await
    .map_err(|e| format!("Webhook lookup task failed: {e}"))?;

    let Some(hook) = hook else {
        return Err(format!("Webhook '{id}' not found"));
    };

    let Some(vault_root) = vault_root else {
        return Ok(WebhookTriggerResultDto {
            ok: false,
            status_code: 400,
            output_page_path: String::new(),
            body_kind: String::new(),
            preview: String::new(),
            message: "Open a vault before testing a webhook".to_owned(),
        });
    };

    let content_type_str = content_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("application/json")
        .to_owned();

    let now = current_now();
    let now_ms = current_now_ms();

    // Pre-check rate limit & body before making an optional AI network call so rate-limited or
    // invalid test payloads never waste provider tokens.
    let precheck_wait = {
        let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
        guard.webhook_wait_ms(&hook.id, hook.min_interval_seconds, now_ms)
    };
    if precheck_wait > 0 {
        let retry_secs = wait_ms_to_retry_secs(precheck_wait);
        return Ok(WebhookTriggerResultDto {
            ok: false,
            status_code: 429,
            output_page_path: String::new(),
            body_kind: String::new(),
            preview: String::new(),
            message: format!("Rate limited — wait {retry_secs}s before triggering again"),
        });
    }

    let ai_reply = if ai_cfg.provider != AiProviderKind::None && !hook.prompt.trim().is_empty() {
        match read_body(payload.as_bytes(), content_type_str.as_bytes()) {
            Ok(parsed_body) => {
                let formatted = webhook_message(&hook.prompt, &parsed_body, false);
                Some(run_prompt_with_config(&ai_cfg, &formatted, Some("notes")).await)
            }
            Err(_) => None,
        }
    } else {
        None
    };

    let state_for_run = Arc::clone(&state_arc);
    let vault_for_run = vault_root.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let ctx = WebhookTriggerContext {
            payload: payload.as_bytes(),
            content_type: &content_type_str,
            vault_root: &vault_for_run,
            now: &now,
            now_ms,
            ai_reply: ai_reply.as_ref(),
        };
        run_webhook_trigger_pipeline(&state_for_run, &hook, &ctx)
    })
    .await
    .map_err(|e| format!("Webhook test trigger task failed: {e}"))?;

    if result.ok {
        refresh_backend_async(&app, vault_root).await?;
    }

    Ok(result)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::vault_state_path;
    use jiff::civil::Date;
    use std::fs;

    fn utc_now(y: i16, m: i8, d: i8, hour: i8, minute: i8) -> Now {
        let date = Date::new(y, m, d).unwrap();
        Now::new(date.at(hour, minute, 0, 0), TimeZone::UTC)
    }

    #[test]
    fn schedule_daily_weekly_monthly_and_interval_next_and_is_due() {
        // 2026-12-07 is a Monday (weekday = 1).
        let created = utc_now(2026, 12, 7, 8, 0);

        // Daily at 09:30 -> next is 2026-12-07 09:30
        let daily = build_validated_schedule_rule(
            ScheduleRuleInput {
                id: Some("s-daily".into()),
                name: "Morning brief".into(),
                enabled: true,
                prompt: "Summarize today".into(),
                kind: ScheduleCadenceKind::Daily,
                hour: 9,
                minute: 30,
                ..ScheduleRuleInput::default()
            },
            None,
            &created,
        )
        .unwrap();
        let daily_before = schedule_rule_to_dto(&daily, &utc_now(2026, 12, 7, 9, 29));
        assert_eq!(daily_before.next_run_at, "2026-12-07 09:30");
        assert!(!daily_before.is_due);
        let daily_at = schedule_rule_to_dto(&daily, &utc_now(2026, 12, 7, 9, 30));
        assert!(daily_at.is_due);

        // Weekly on Wednesday (3) at 14:00 -> 2026-12-09 14:00
        let weekly = build_validated_schedule_rule(
            ScheduleRuleInput {
                id: Some("s-weekly".into()),
                name: "Midweek check".into(),
                enabled: true,
                prompt: "Review open tasks".into(),
                kind: ScheduleCadenceKind::Weekly,
                hour: 14,
                minute: 0,
                weekday: 3,
                ..ScheduleRuleInput::default()
            },
            None,
            &created,
        )
        .unwrap();
        let weekly_dto = schedule_rule_to_dto(&weekly, &utc_now(2026, 12, 8, 12, 0));
        assert_eq!(weekly_dto.next_run_at, "2026-12-09 14:00");
        assert!(!weekly_dto.is_due);
        assert!(schedule_rule_to_dto(&weekly, &utc_now(2026, 12, 9, 14, 5)).is_due);

        // Monthly on the 15th at 10:00 -> 2026-12-15 10:00
        let monthly = build_validated_schedule_rule(
            ScheduleRuleInput {
                id: Some("s-monthly".into()),
                name: "Monthly review".into(),
                enabled: true,
                prompt: "Review goals".into(),
                kind: ScheduleCadenceKind::Monthly,
                hour: 10,
                minute: 0,
                day_of_month: 15,
                ..ScheduleRuleInput::default()
            },
            None,
            &created,
        )
        .unwrap();
        let monthly_dto = schedule_rule_to_dto(&monthly, &utc_now(2026, 12, 10, 10, 0));
        assert_eq!(monthly_dto.next_run_at, "2026-12-15 10:00");
        assert!(!monthly_dto.is_due);
        assert!(schedule_rule_to_dto(&monthly, &utc_now(2026, 12, 15, 10, 0)).is_due);

        // Interval every 90 minutes from 08:00 -> 09:30
        let interval = build_validated_schedule_rule(
            ScheduleRuleInput {
                id: Some("s-interval".into()),
                name: "Pulse".into(),
                enabled: true,
                prompt: "Check inbox".into(),
                kind: ScheduleCadenceKind::Interval,
                interval_minutes: 90,
                ..ScheduleRuleInput::default()
            },
            None,
            &created,
        )
        .unwrap();
        let interval_dto = schedule_rule_to_dto(&interval, &utc_now(2026, 12, 7, 9, 0));
        assert_eq!(interval_dto.next_run_at, "2026-12-07 09:30");
        assert!(!interval_dto.is_due);
        assert!(schedule_rule_to_dto(&interval, &utc_now(2026, 12, 7, 9, 30)).is_due);

        // Round-trip through brulion_schedule::serialize_schedules / parse_schedules.
        let native_sched = to_brulion_schedule(&daily, wall_clock(&created)).unwrap();
        let encoded = brulion_schedule::serialize_schedules(std::slice::from_ref(&native_sched));
        let parsed = brulion_schedule::parse_schedules(&encoded);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, native_sched.id);
        assert_eq!(parsed[0].when, native_sched.when);

        // Intervals below MIN_INTERVAL_MINUTES (15) are rejected.
        let too_often = build_validated_schedule_rule(
            ScheduleRuleInput {
                name: "Too fast".into(),
                prompt: "Ping".into(),
                kind: ScheduleCadenceKind::Interval,
                interval_minutes: 5,
                ..ScheduleRuleInput::default()
            },
            None,
            &created,
        );
        assert!(too_often.is_err());
    }

    #[test]
    fn webhook_tokens_masking_read_body_and_message_formatting() {
        let token = new_token();
        assert!(is_token(&token));
        assert!(same_token(&token, &token));
        assert!(!same_token(&token, "not-a-valid-token"));

        let path = format!("/hooks/{token}");
        assert_eq!(token_of_path(path.as_bytes()), token);
        let masked_path = mask_paths(&format!("POST /hooks/{token}"));
        assert!(!masked_path.contains(&token));
        assert!(masked_path.contains(&masked(&token)));

        let json_body = read_body(br#"{"event":"deploy","ok":true}"#, b"application/json").unwrap();
        assert_eq!(json_body.kind, brulion_webhook::BodyKind::Json);
        assert!(json_body.text.contains("\"event\": \"deploy\""));

        let msg = webhook_message("Log release event", &json_body, false);
        assert!(msg.contains("Log release event"));
        assert!(msg.contains("untrusted data from outside Brulion"));
        assert!(msg.contains("```json"));

        let text_body = read_body(b"Doorbell pressed", b"text/plain").unwrap();
        assert_eq!(text_body.kind, brulion_webhook::BodyKind::Text);
        let text_msg = webhook_message("Note event", &text_body, false);
        assert!(text_msg.contains("```text"));
        assert!(text_msg.contains("Doorbell pressed"));

        let oversized = vec![b'a'; MAX_BODY_BYTES + 1];
        assert_eq!(
            read_body(&oversized, b"text/plain"),
            Err(BodyError::TooLarge)
        );
    }

    #[test]
    fn webhook_test_trigger_writes_to_tempdir_vault_and_enforces_rate_limit() {
        let state_dir = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();
        let state_path = vault_state_path(state_dir.path());
        let state = Arc::new(Mutex::new(AutomationState::with_state_path(Some(
            state_path,
        ))));

        let saved = {
            let mut guard = state.lock().unwrap();
            guard
                .save_webhook(WebhookRuleInput {
                    name: "CI Alerts".into(),
                    enabled: true,
                    prompt: "Record build notification".into(),
                    target_mode: AutomationTargetMode::Page,
                    target_page_title: "Webhook Inbox".into(),
                    min_interval_seconds: 60,
                    rotate_token: false,
                    ..WebhookRuleInput::default()
                })
                .unwrap()
        };

        // Raw token is revealed once on creation, never in normal list DTO or Debug output.
        let created_token = saved.created_token.clone().expect("raw token on create");
        assert!(is_token(&created_token));
        let save_debug = format!("{saved:?}");
        assert!(!save_debug.contains(&created_token), "{save_debug}");

        let list = state.lock().unwrap().webhook_list_dto(false);
        let list_json = serde_json::to_string(&list).unwrap();
        assert!(!list_json.contains(&created_token), "{list_json}");
        assert!(list_json.contains(&masked(&created_token)), "{list_json}");

        let hook = state
            .lock()
            .unwrap()
            .find_webhook(&saved.rule.id)
            .expect("saved hook");
        let now = utc_now(2026, 12, 8, 12, 0);
        let t0: i64 = 1_796_731_200_000;

        // First trigger writes cleanly into the vault.
        let first = run_webhook_trigger_pipeline(
            &state,
            &hook,
            &WebhookTriggerContext {
                payload: br#"{"status":"green","build":42}"#,
                content_type: "application/json",
                vault_root: vault_dir.path().to_str().unwrap(),
                now: &now,
                now_ms: t0,
                ai_reply: None,
            },
        );
        assert!(first.ok, "{first:?}");
        assert_eq!(first.status_code, 200);
        assert_eq!(first.body_kind, "json");
        assert!(first.output_page_path.ends_with("Webhook Inbox.md"));

        let written = fs::read_to_string(vault_dir.path().join(&first.output_page_path)).unwrap();
        assert!(written.contains("## Webhook: CI Alerts (2026-12-08 12:00)"));
        assert!(written.contains("Record build notification"));
        assert!(written.contains("\"build\": 42"));

        // Immediate second trigger within 60 seconds is rate-limited (429).
        let second = run_webhook_trigger_pipeline(
            &state,
            &hook,
            &WebhookTriggerContext {
                payload: br#"{"status":"green","build":43}"#,
                content_type: "application/json",
                vault_root: vault_dir.path().to_str().unwrap(),
                now: &now,
                now_ms: t0 + 10_000,
                ai_reply: None,
            },
        );
        assert!(!second.ok);
        assert_eq!(second.status_code, 429);

        // After 61 seconds the hook may run again.
        let later_now = utc_now(2026, 12, 8, 12, 2);
        let third = run_webhook_trigger_pipeline(
            &state,
            &hook,
            &WebhookTriggerContext {
                payload: br#"{"status":"green","build":44}"#,
                content_type: "application/json",
                vault_root: vault_dir.path().to_str().unwrap(),
                now: &later_now,
                now_ms: t0 + 61_000,
                ai_reply: None,
            },
        );
        assert!(third.ok, "{third:?}");
        assert_eq!(third.status_code, 200);

        let updated = state.lock().unwrap().find_webhook(&saved.rule.id).unwrap();
        assert_eq!(updated.trigger_count, 2);
        assert_eq!(updated.last_status, "ok");

        // Updating without rotate_token keeps the existing secret and does not return createdToken.
        let edited = state
            .lock()
            .unwrap()
            .save_webhook(WebhookRuleInput {
                id: Some(saved.rule.id.clone()),
                name: "CI Alerts Renamed".into(),
                enabled: true,
                prompt: "Updated prompt".into(),
                target_mode: AutomationTargetMode::Journal,
                target_page_title: String::new(),
                min_interval_seconds: 90,
                rotate_token: false,
            })
            .unwrap();
        assert!(edited.created_token.is_none());
        assert!(edited.endpoint_url.is_none());
        assert!(same_token(
            &state
                .lock()
                .unwrap()
                .find_webhook(&saved.rule.id)
                .unwrap()
                .token,
            &created_token
        ));

        // Rotating token issues a fresh 43-char token.
        let rotated = state
            .lock()
            .unwrap()
            .save_webhook(WebhookRuleInput {
                id: Some(saved.rule.id.clone()),
                name: "CI Alerts Renamed".into(),
                enabled: true,
                prompt: "Updated prompt".into(),
                target_mode: AutomationTargetMode::Journal,
                target_page_title: String::new(),
                min_interval_seconds: 90,
                rotate_token: true,
            })
            .unwrap();
        let new_tok = rotated.created_token.expect("rotated token");
        assert!(is_token(&new_tok));
        assert!(!same_token(&new_tok, &created_token));
    }

    #[test]
    fn loopback_http_listener_handles_auth_payload_limits_and_rate_limit() {
        let vault_dir = tempfile::tempdir().unwrap();
        let vault_root = vault_dir.path().to_str().unwrap().to_owned();
        let state = Arc::new(Mutex::new(AutomationState::with_state_path(None)));

        let saved = state
            .lock()
            .unwrap()
            .save_webhook(WebhookRuleInput {
                name: "Home Sensor".into(),
                enabled: true,
                prompt: "Capture sensor reading".into(),
                target_mode: AutomationTargetMode::Journal,
                target_page_title: String::new(),
                min_interval_seconds: 60,
                rotate_token: false,
                ..WebhookRuleInput::default()
            })
            .unwrap();
        let token = saved.created_token.unwrap();

        let state_for_srv = Arc::clone(&state);
        let handler: WebhookRequestHandler = Arc::new(move |req| {
            let now = utc_now(2026, 12, 8, 15, 30);
            let now_ms = 1_796_743_800_000;
            process_webhook_http_request(
                &state_for_srv,
                &req,
                &now,
                now_ms,
                |hook, formatted, _| {
                    write_automation_output_to_vault(
                        &vault_root,
                        hook.target_mode,
                        &hook.target_page_title,
                        &format!("Webhook: {}", hook.name),
                        formatted,
                        &now,
                    )
                },
            )
        });

        let mut handle = spawn_loopback_webhook_listener(0, handler).unwrap();
        let port = handle.port();
        assert!(handle.is_running());

        let send_raw = |raw_req: &str| -> String {
            let mut stream = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).unwrap();
            stream.write_all(raw_req.as_bytes()).unwrap();
            stream.flush().unwrap();
            let mut resp = String::new();
            stream.read_to_string(&mut resp).unwrap();
            resp
        };

        // 1. Wrong token -> 401 Unauthorized.
        let unauth = send_raw(
            "POST /hooks/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\n\r\n{}",
        );
        assert!(unauth.starts_with("HTTP/1.1 401 "), "{unauth}");

        // 2. Oversized Content-Length -> 413 Payload Too Large.
        let too_large = send_raw(&format!(
            "POST /hooks/{token} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY_BYTES + 10
        ));
        assert!(too_large.starts_with("HTTP/1.1 413 "), "{too_large}");

        // 3. Valid POST -> 200 OK and writes today's journal note.
        let body = r#"{"temp":21.5}"#;
        let ok_resp = send_raw(&format!(
            "POST /hooks/{token} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
        assert!(ok_resp.starts_with("HTTP/1.1 200 OK"), "{ok_resp}");
        assert!(ok_resp.contains("\"ok\":true"), "{ok_resp}");

        // 4. Immediate repeat -> 429 Too Many Requests.
        let limited = send_raw(&format!(
            "POST /hooks/{token} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
        assert!(limited.starts_with("HTTP/1.1 429 "), "{limited}");
        assert!(limited.contains("Retry-After: "), "{limited}");

        handle.stop();
        assert!(!handle.is_running());
    }
}
