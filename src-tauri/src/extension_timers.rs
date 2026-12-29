//! Persistent, clock-injectable extension timers, 10-per-hour notification rate limiting, and
//! vault-jailed page target resolution for `brulion.notify` (`docs/EXTENSIONS.md` "Timers" &
//! "Notifications").
//!
//! Pure domain logic with zero OS I/O, zero `unsafe`, and explicit `now_ms` parameters so every
//! lifecycle edge (live expiry, replacement, stop, restart persistence, late expiration after app
//! restart, sliding 1-hour notification quota, and path-traversal refusal) is deterministically
//! unit-testable with a fake clock.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap, VecDeque};

use brulion_app_shell::one_line_label;
use brulion_extensions::TimerSpec;
use brulion_index::VaultIndex;
use brulion_qtjson::{Object as StoreObject, Value as StoreValue};
use brulion_reminders::native_id_for;
use brulion_util::paths as vault_paths;
use serde::{Deserialize, Serialize};

/// Tauri event emitted whenever active extension timers change or finish.
pub const EXTENSION_TIMERS_EVENT: &str = "brulion://extension-timers";
/// Tauri event emitted whenever `brulion.notify` genuinely delivers a notification.
pub const EXTENSION_NOTIFY_EVENT: &str = "brulion://extension-notify";

/// Default per-extension timer slot used by `brulion.timer(...)` and `brulion.stopTimer()`.
pub const DEFAULT_TIMER_ID: &str = "default";
/// Device-local `LocalStore` key keeping running extension timers across app restarts.
pub const TIMERS_KEY: &str = "extensions/timers";

/// Maximum age after expiry for a timer that ended while the app was closed to fire `late = true`.
pub const LATE_TIMER_MS: i64 = 24 * 60 * 60 * 1000;
/// Maximum allowed extension timer duration (24 hours), matching `docs/EXTENSIONS.md`.
pub const LONGEST_TIMER_SECS: i64 = 24 * 60 * 60;
/// Maximum notifications (and reaction toasts) allowed per extension inside a sliding 1-hour window.
pub const MAX_NOTIFICATIONS_PER_HOUR: usize = 10;
/// Sliding rate-limit window duration (1 hour in milliseconds).
pub const NOTIFICATIONS_WINDOW_MS: i64 = 60 * 60 * 1000;

const MAX_TIMER_LABEL_CHARS: usize = 100;
const MAX_TIMER_MESSAGE_CHARS: usize = 300;
const FUTURE_CLOCK_SLACK_MS: i64 = 60_000;

/// Active extension timer snapshot exposed to the frontend banner and `ext_vm_list_timers`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtRunningTimerDto {
    pub id: String,
    pub extension_id: String,
    pub timer_id: String,
    pub extension_title: String,
    pub label: String,
    pub message: String,
    pub total_seconds: i64,
    pub remaining_seconds: i64,
    pub started_at_ms: i64,
    pub end_at_ms: i64,
    pub native_armed: bool,
}

/// Event payload describing an extension timer that just finished (live or retroactively on start).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtTimerEndedDto {
    pub id: String,
    pub extension_id: String,
    pub timer_id: String,
    pub extension_title: String,
    pub label: String,
    pub message: String,
    pub seconds: i64,
    pub ended_at_ms: i64,
    pub late: bool,
}

/// Payload of `brulion://extension-timers`, `ext_vm_list_timers`, and `ext_vm_stop_timer`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtTimersEventDto {
    pub timers: Vec<ExtRunningTimerDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ended: Vec<ExtTimerEndedDto>,
}

/// Payload of `brulion://extension-notify` emitted when `brulion.notify` genuinely delivers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtNotificationEventDto {
    pub id: String,
    pub extension_id: String,
    pub extension_title: String,
    pub title: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_path: Option<String>,
    pub timestamp_ms: i64,
    pub delivered_os: bool,
}

/// Request handed to the platform adapter (Android `AlarmManager`) when a timer is armed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TimerArmRequest {
    pub notification_id: String,
    pub native_id: i32,
    pub extension_id: String,
    pub timer_id: String,
    pub title: String,
    pub body: String,
    pub end_ms: i64,
    pub vault_id: String,
}

/// Completed timer ready for OS/toast delivery, frontend event emission, and `"timer"` hook dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EndedExtensionTimer {
    pub id: String,
    pub extension_id: String,
    pub timer_id: String,
    pub extension_title: String,
    pub spec: TimerSpec,
    pub end_ms: i64,
    pub late: bool,
    pub native_armed: bool,
    pub notification_id: String,
    pub heading: String,
    pub body: String,
    pub toast_message: String,
}

impl EndedExtensionTimer {
    pub fn to_dto(&self) -> ExtTimerEndedDto {
        let label = if self.spec.label.is_empty() {
            self.extension_title.clone()
        } else {
            self.spec.label.clone()
        };
        ExtTimerEndedDto {
            id: self.id.clone(),
            extension_id: self.extension_id.clone(),
            timer_id: self.timer_id.clone(),
            extension_title: self.extension_title.clone(),
            label,
            message: self.spec.message.clone(),
            seconds: self.spec.seconds,
            ended_at_ms: self.end_ms,
            late: self.late,
        }
    }
}

/// Stored timer record inside [`ExtensionTimerManager`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunningExtensionTimer {
    pub spec: TimerSpec,
    pub extension_title: String,
    pub started_at_ms: i64,
    pub end_ms: i64,
    pub native_armed: bool,
}

/// Stable notification id matching `brulion-app-notify::TIMER_ID_PREFIX` and `WorkspaceExtensions`.
pub fn timer_notification_id(vault_id: &str, extension_id: &str, timer_id: &str) -> String {
    if timer_id == DEFAULT_TIMER_ID || timer_id.is_empty() {
        format!("brulion-timer:{vault_id}:{extension_id}")
    } else {
        format!("brulion-timer:{vault_id}:{extension_id}:{timer_id}")
    }
}

/// Stable UI id identifying one `(extension_id, timer_id)` slot in banners and `ext_vm_stop_timer`.
pub fn timer_ui_id(extension_id: &str, timer_id: &str) -> String {
    if timer_id == DEFAULT_TIMER_ID || timer_id.is_empty() {
        format!("ext:{extension_id}")
    } else {
        format!("ext:{extension_id}:{timer_id}")
    }
}

fn store_entry_key(extension_id: &str, timer_id: &str) -> String {
    if timer_id == DEFAULT_TIMER_ID || timer_id.is_empty() {
        extension_id.to_owned()
    } else {
        format!("{extension_id}\u{0}{timer_id}")
    }
}

fn sanitize_single_line(raw: &str, max_chars: usize) -> String {
    let collapsed: String = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let keep = max_chars.saturating_sub(1);
        let mut out: String = collapsed.chars().take(keep).collect();
        out.push('…');
        out
    }
}

fn sanitize_timer_spec(mut spec: TimerSpec) -> TimerSpec {
    spec.seconds = spec.seconds.clamp(1, LONGEST_TIMER_SECS);
    spec.label = sanitize_single_line(&spec.label, MAX_TIMER_LABEL_CHARS);
    spec.message = sanitize_single_line(&spec.message, MAX_TIMER_MESSAGE_CHARS);
    spec
}

/// Localized `(heading, body, toast_message)` for a finished extension timer (`en`, `pl`, `de`).
pub fn localized_timer_words(
    extension_id: &str,
    extension_title: &str,
    spec: &TimerSpec,
    locale: &str,
) -> (String, String, String) {
    let title = one_line_label(extension_title, extension_id);
    let label = if spec.label.trim().is_empty() {
        title.clone()
    } else {
        one_line_label(&spec.label, &title)
    };
    let lang = locale.trim().to_ascii_lowercase();
    let (heading, default_body) = if lang.starts_with("pl") {
        let body = if extension_id == "silownia" {
            "Czas na kolejną serię.".to_owned()
        } else {
            format!("Minutnik rozszerzenia {title} dobiegł końca.")
        };
        (format!("Minutnik „{label}” zakończony"), body)
    } else if lang.starts_with("de") {
        let body = if extension_id == "silownia" {
            "Zeit für den nächsten Satz.".to_owned()
        } else {
            format!("Der Timer von {title} ist abgelaufen.")
        };
        (format!("Timer „{label}” abgelaufen"), body)
    } else {
        let body = if extension_id == "silownia" {
            "Time for the next set.".to_owned()
        } else {
            format!("The timer of {title} has ended.")
        };
        (format!("{label} is over"), body)
    };
    let body = if spec.message.trim().is_empty() {
        default_body
    } else {
        spec.message.clone()
    };
    let toast_message = if spec.message.trim().is_empty() {
        format!("{heading}: {body}")
    } else {
        spec.message.clone()
    };
    (heading, body, toast_message)
}

/// Clock-injectable manager for persistent per-notebook extension timers.
///
/// Keyed by `(extension_id, timer_id)` so starting a timer replaces only the matching slot while
/// allowing multiple extensions (or distinct timer ids) to count down simultaneously.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct ExtensionTimerManager {
    running: BTreeMap<(String, String), RunningExtensionTimer>,
}

impl ExtensionTimerManager {
    /// Restores timers persisted under [`TIMERS_KEY`].
    ///
    /// Accepts both legacy entries keyed solely by extension id (without `timerId`, `title`, or
    /// `startedAtMs`) and current entries. Damaged objects, entries that ended more than
    /// [`LATE_TIMER_MS`] ago, and implausible far-future deadlines are dropped.
    pub fn from_store(kept: &StoreValue, now_ms: i64) -> Self {
        let mut running = BTreeMap::new();
        let min_end = now_ms.saturating_sub(LATE_TIMER_MS);
        let max_end = now_ms
            .saturating_add(LONGEST_TIMER_SECS.saturating_mul(1000))
            .saturating_add(FUTURE_CLOCK_SLACK_MS);

        for (raw_key, value) in kept.as_object().into_iter().flat_map(StoreObject::iter) {
            let Some(obj) = value.as_object() else {
                continue;
            };
            let end_ms = obj.value("end").to_integer();
            if end_ms <= min_end || end_ms > max_end {
                continue;
            }
            let (fallback_ext, fallback_tid) = match raw_key.as_str().split_once('\u{0}') {
                Some((ext, tid)) => (ext, tid),
                None => (raw_key.as_str(), DEFAULT_TIMER_ID),
            };
            let stored_ext = obj.value("extension").to_qstring();
            let extension_id = if stored_ext.trim().is_empty() {
                fallback_ext.to_owned()
            } else {
                stored_ext
            };
            if extension_id.is_empty() {
                continue;
            }
            let stored_tid = obj.value("timerId").to_qstring();
            let timer_id = if stored_tid.trim().is_empty() {
                fallback_tid.to_owned()
            } else {
                stored_tid
            };
            let spec = sanitize_timer_spec(TimerSpec {
                seconds: obj.value("seconds").to_integer(),
                label: obj.value("label").to_qstring(),
                message: obj.value("message").to_qstring(),
            });
            let stored_title = obj.value("title").to_qstring();
            let extension_title = if stored_title.trim().is_empty() {
                extension_id.clone()
            } else {
                one_line_label(&stored_title, &extension_id)
            };
            let started_at_ms = if obj.contains_key("startedAtMs") {
                obj.value("startedAtMs").to_integer()
            } else {
                end_ms.saturating_sub(spec.seconds.saturating_mul(1000))
            };
            let native_armed = obj.value("native").to_bool();
            running.insert(
                (extension_id, timer_id),
                RunningExtensionTimer {
                    spec,
                    extension_title,
                    started_at_ms,
                    end_ms,
                    native_armed,
                },
            );
        }
        Self { running }
    }

    /// Serializes running timers for `LocalStore` (`None` clears [`TIMERS_KEY`]).
    pub fn to_store(&self) -> Option<StoreValue> {
        let mut kept = StoreObject::new();
        for ((extension_id, timer_id), timer) in &self.running {
            let mut item = StoreObject::new();
            item.insert("extension", extension_id.as_str());
            if timer_id != DEFAULT_TIMER_ID {
                item.insert("timerId", timer_id.as_str());
            }
            item.insert("title", timer.extension_title.as_str());
            item.insert("label", timer.spec.label.as_str());
            item.insert("message", timer.spec.message.as_str());
            item.insert("seconds", timer.spec.seconds);
            item.insert("startedAtMs", timer.started_at_ms);
            item.insert("end", timer.end_ms);
            if timer.native_armed {
                item.insert("native", true);
            }
            let key = store_entry_key(extension_id, timer_id);
            kept.insert(key.as_str(), StoreValue::Object(item));
        }
        (!kept.is_empty()).then_some(StoreValue::Object(kept))
    }

    /// Starts or replaces the timer at `(extension_id, timer_id)`.
    pub fn start(
        &mut self,
        extension_id: &str,
        timer_id: &str,
        extension_title: &str,
        spec: TimerSpec,
        now_ms: i64,
    ) -> RunningExtensionTimer {
        let tid = if timer_id.trim().is_empty() {
            DEFAULT_TIMER_ID
        } else {
            timer_id.trim()
        };
        let spec = sanitize_timer_spec(spec);
        let end_ms = now_ms.saturating_add(spec.seconds.saturating_mul(1000));
        let timer = RunningExtensionTimer {
            spec,
            extension_title: one_line_label(extension_title, extension_id),
            started_at_ms: now_ms,
            end_ms,
            native_armed: false,
        };
        self.running
            .insert((extension_id.to_owned(), tid.to_owned()), timer.clone());
        timer
    }

    /// Records whether the platform alarm succeeded for the exact `(extension_id, timer_id, end_ms)`.
    pub fn set_native_armed(
        &mut self,
        extension_id: &str,
        timer_id: &str,
        end_ms: i64,
        armed: bool,
    ) {
        let tid = if timer_id.trim().is_empty() {
            DEFAULT_TIMER_ID
        } else {
            timer_id.trim()
        };
        if let Some(timer) = self
            .running
            .get_mut(&(extension_id.to_owned(), tid.to_owned()))
            && timer.end_ms == end_ms
        {
            timer.native_armed = armed;
        }
    }

    /// Builds platform alarm requests for every future timer (`end_ms > now_ms`).
    pub fn arm_requests(
        &self,
        now_ms: i64,
        vault_id: &str,
        locale: &str,
        title_lookup: impl Fn(&str) -> String,
    ) -> Vec<TimerArmRequest> {
        let mut out = Vec::new();
        for ((ext_id, timer_id), timer) in &self.running {
            if timer.end_ms <= now_ms {
                continue;
            }
            let title = {
                let live = title_lookup(ext_id);
                if live.trim().is_empty() {
                    timer.extension_title.clone()
                } else {
                    one_line_label(&live, ext_id)
                }
            };
            out.push(build_arm_request(
                ext_id, timer_id, &title, timer, vault_id, locale,
            ));
        }
        out.sort_by_key(|r| (r.end_ms, r.extension_id.clone(), r.timer_id.clone()));
        out
    }

    /// Cancels either one timer slot (`Some(timer_id)`) or every timer of `extension_id` (`None`).
    pub fn stop(&mut self, extension_id: &str, timer_id: Option<&str>) -> Vec<(String, String)> {
        let removed: Vec<(String, String)> = match timer_id {
            Some(raw_tid) => {
                let tid = if raw_tid.trim().is_empty() {
                    DEFAULT_TIMER_ID
                } else {
                    raw_tid.trim()
                };
                let key = (extension_id.to_owned(), tid.to_owned());
                if self.running.remove(&key).is_some() {
                    vec![key]
                } else {
                    Vec::new()
                }
            }
            None => {
                let keys: Vec<(String, String)> = self
                    .running
                    .keys()
                    .filter(|(ext, _)| ext == extension_id)
                    .cloned()
                    .collect();
                for k in &keys {
                    self.running.remove(k);
                }
                keys
            }
        };
        removed
    }

    /// Stops a timer matching its UI id (`"ext:<extId>"` / `"ext:<extId>:<timerId>"`) or raw
    /// extension id for the default slot.
    pub fn stop_by_id(&mut self, id: &str) -> Option<(String, String)> {
        let wanted = id.trim();
        if wanted.is_empty() {
            return None;
        }
        let key = self
            .running
            .keys()
            .find(|(ext, tid)| {
                timer_ui_id(ext, tid) == wanted || (tid == DEFAULT_TIMER_ID && ext == wanted)
            })
            .cloned()?;
        self.running.remove(&key);
        Some(key)
    }

    /// Returns the earliest deadline among running timers matching `filter`.
    pub fn next_end(&self, filter: impl Fn(&str) -> bool) -> Option<i64> {
        self.running
            .iter()
            .filter(|((ext, _), _)| filter(ext))
            .map(|(_, timer)| timer.end_ms)
            .min()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.running.is_empty()
    }

    /// Returns remaining seconds and spec for `extension_id`'s default slot when still active.
    pub fn active_for(&self, extension_id: &str, now_ms: i64) -> Option<(i64, &TimerSpec)> {
        let timer = self
            .running
            .get(&(extension_id.to_owned(), DEFAULT_TIMER_ID.to_owned()))?;
        if timer.end_ms <= now_ms {
            return None;
        }
        let rem = (timer.end_ms.saturating_sub(now_ms).saturating_add(999) / 1000)
            .clamp(1, timer.spec.seconds);
        Some((rem, &timer.spec))
    }

    /// Returns active (not-yet-expired) timers sorted soonest-first for UI banners.
    pub fn active_dtos(
        &self,
        now_ms: i64,
        title_lookup: impl Fn(&str) -> String,
    ) -> Vec<ExtRunningTimerDto> {
        let mut items: Vec<(&str, &str, &RunningExtensionTimer)> = self
            .running
            .iter()
            .filter(|(_, timer)| timer.end_ms > now_ms)
            .map(|((ext, tid), timer)| (ext.as_str(), tid.as_str(), timer))
            .collect();
        items.sort_by(|a, b| {
            a.2.end_ms
                .cmp(&b.2.end_ms)
                .then_with(|| (a.0, a.1).cmp(&(b.0, b.1)))
        });
        items
            .into_iter()
            .map(|(ext_id, timer_id, timer)| {
                let looked_up = title_lookup(ext_id);
                let extension_title = if looked_up.trim().is_empty() {
                    timer.extension_title.clone()
                } else {
                    one_line_label(&looked_up, ext_id)
                };
                let label = if timer.spec.label.is_empty() {
                    extension_title.clone()
                } else {
                    timer.spec.label.clone()
                };
                let remaining_seconds = (timer.end_ms.saturating_sub(now_ms).saturating_add(999)
                    / 1000)
                    .clamp(1, timer.spec.seconds);
                ExtRunningTimerDto {
                    id: timer_ui_id(ext_id, timer_id),
                    extension_id: ext_id.to_owned(),
                    timer_id: timer_id.to_owned(),
                    extension_title,
                    label,
                    message: timer.spec.message.clone(),
                    total_seconds: timer.spec.seconds,
                    remaining_seconds,
                    started_at_ms: timer.started_at_ms,
                    end_at_ms: timer.end_ms,
                    native_armed: timer.native_armed,
                }
            })
            .collect()
    }

    /// Removes and returns every timer with `end_ms <= now_ms` matching `predicate`, sorted
    /// chronologically. Removing immediately guarantees each timer fires at most once.
    pub fn take_ended(
        &mut self,
        now_ms: i64,
        opened_ms: i64,
        vault_id: &str,
        locale: &str,
        predicate: impl Fn(&str) -> bool,
        title_lookup: impl Fn(&str) -> String,
    ) -> Vec<EndedExtensionTimer> {
        let keys: Vec<(String, String)> = self
            .running
            .iter()
            .filter(|((ext, _), timer)| timer.end_ms <= now_ms && predicate(ext))
            .map(|(key, _)| key.clone())
            .collect();
        let mut out = Vec::with_capacity(keys.len());
        for key in keys {
            let Some(timer) = self.running.remove(&key) else {
                continue;
            };
            let (extension_id, timer_id) = key;
            let looked_up = title_lookup(&extension_id);
            let extension_title = if looked_up.trim().is_empty() {
                timer.extension_title
            } else {
                one_line_label(&looked_up, &extension_id)
            };
            let (heading, body, toast_message) =
                localized_timer_words(&extension_id, &extension_title, &timer.spec, locale);
            let notification_id = timer_notification_id(vault_id, &extension_id, &timer_id);
            out.push(EndedExtensionTimer {
                id: timer_ui_id(&extension_id, &timer_id),
                extension_id,
                timer_id,
                extension_title,
                spec: timer.spec,
                end_ms: timer.end_ms,
                late: timer.end_ms < opened_ms,
                native_armed: timer.native_armed,
                notification_id,
                heading,
                body,
                toast_message,
            });
        }
        out.sort_by(|a, b| {
            a.end_ms
                .cmp(&b.end_ms)
                .then_with(|| (&a.extension_id, &a.timer_id).cmp(&(&b.extension_id, &b.timer_id)))
        });
        out
    }

    /// Removes expired timers matching `predicate` without firing them (e.g. Restricted Mode).
    pub fn drop_expired(
        &mut self,
        now_ms: i64,
        predicate: impl Fn(&str) -> bool,
    ) -> Vec<(String, String)> {
        let keys: Vec<(String, String)> = self
            .running
            .iter()
            .filter(|((ext, _), timer)| timer.end_ms <= now_ms && predicate(ext))
            .map(|(key, _)| key.clone())
            .collect();
        for key in &keys {
            self.running.remove(key);
        }
        keys
    }
}

pub(crate) fn build_arm_request(
    extension_id: &str,
    timer_id: &str,
    extension_title: &str,
    timer: &RunningExtensionTimer,
    vault_id: &str,
    locale: &str,
) -> TimerArmRequest {
    let notification_id = timer_notification_id(vault_id, extension_id, timer_id);
    let (heading, body, _) =
        localized_timer_words(extension_id, extension_title, &timer.spec, locale);
    TimerArmRequest {
        native_id: native_id_for(&notification_id),
        notification_id,
        extension_id: extension_id.to_owned(),
        timer_id: timer_id.to_owned(),
        title: heading,
        body,
        end_ms: timer.end_ms,
        vault_id: vault_id.to_owned(),
    }
}

/// Per-extension sliding-window rate limiter enforcing at most [`MAX_NOTIFICATIONS_PER_HOUR`]
/// notifications per hour, parameterized by `now_ms` so tests use a fake clock.
#[derive(Debug, Default)]
pub(crate) struct ExtensionNotifyLimiter(HashMap<String, VecDeque<i64>>);

impl ExtensionNotifyLimiter {
    fn prune(times: &mut VecDeque<i64>, now_ms: i64) {
        // Drop timestamps older than the 1-hour sliding window as well as any future entries
        // caused by a backward wall-clock jump so a clock reset cannot permanently lock delivery.
        times.retain(|then| *then <= now_ms && now_ms - *then < NOTIFICATIONS_WINDOW_MS);
    }

    /// Checks whether `extension` has quota remaining without consuming a slot.
    pub fn check_available(&mut self, extension: &str, now_ms: i64) -> Result<(), String> {
        let times = self.0.entry(extension.to_owned()).or_default();
        Self::prune(times, now_ms);
        if times.len() >= MAX_NOTIFICATIONS_PER_HOUR {
            return Err(format!(
                "too many: at most {MAX_NOTIFICATIONS_PER_HOUR} an hour"
            ));
        }
        Ok(())
    }

    /// Records a successfully delivered notification at `now_ms`.
    pub fn record(&mut self, extension: &str, now_ms: i64) {
        let times = self.0.entry(extension.to_owned()).or_default();
        Self::prune(times, now_ms);
        times.push_back(now_ms);
    }

    /// Atomically checks quota and consumes one slot (used for reaction toasts).
    pub fn one_more(&mut self, extension: &str, now_ms: i64) -> Result<(), String> {
        self.check_available(extension, now_ms)?;
        self.record(extension, now_ms);
        Ok(())
    }

    #[cfg(test)]
    pub fn count_for(&self, extension: &str) -> usize {
        self.0.get(extension).map_or(0, VecDeque::len)
    }
}

/// Resolves `raw_page` strictly to an existing, non-ignored Markdown note inside `index`.
///
/// Rejects absolute paths, Windows drive prefixes, `..` traversal, control characters, and
/// hidden/ignored folders (`.brulion/`, `.git/`, `.trash/`). Returns the documented
/// `brulion.notify` reason string when missing or invalid.
pub fn resolve_notify_page_path(index: &VaultIndex, raw_page: &str) -> Result<String, String> {
    let trimmed = raw_page.trim();
    let missing = || format!("no page “{trimmed}” in the notebook");
    if trimmed.is_empty()
        || trimmed.contains(['\0', '\r', '\n'])
        || trimmed.starts_with(['/', '\\'])
        || (trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':')
        || trimmed.split(['/', '\\']).any(|seg| seg == "..")
    {
        return Err(missing());
    }

    let candidate = [raw_page, trimmed]
        .into_iter()
        .find(|path| vault_paths::is_markdown(path) && index.note(path).is_some())
        .map(str::to_owned)
        .or_else(|| {
            let resolved = index.resolve_link(trimmed, "")?;
            (vault_paths::is_markdown(&resolved) && index.note(&resolved).is_some())
                .then_some(resolved.as_ref().to_owned())
        })
        .ok_or_else(missing)?;

    let normalized = vault_paths::normalize(&candidate);
    if normalized.is_empty()
        || normalized.starts_with(['/', '\\'])
        || normalized.split('/').any(|seg| seg == "..")
        || vault_paths::is_ignored(&normalized)
        || !vault_paths::is_markdown(&normalized)
        || index.note(&normalized).is_none()
    {
        return Err(missing());
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use brulion_index::Links;
    use brulion_notebook::{dialect_config, index_file};
    use brulion_vault::config::VaultConfig;
    use brulion_vault::{MemFs, SystemClock, Vault};
    use jiff::tz::TimeZone;

    use super::*;

    const BASE_MS: i64 = 1_790_000_000_000;

    fn spec(seconds: i64, label: &str, message: &str) -> TimerSpec {
        TimerSpec {
            seconds,
            label: label.to_owned(),
            message: message.to_owned(),
        }
    }

    #[test]
    fn start_replace_stop_and_coexistence() {
        let mut mgr = ExtensionTimerManager::default();
        mgr.start(
            "skupienie",
            DEFAULT_TIMER_ID,
            "Skupienie",
            spec(1_500, "Pierwsza sesja", "Koniec 1"),
            BASE_MS,
        );
        mgr.start(
            "herbata",
            DEFAULT_TIMER_ID,
            "Herbata",
            spec(180, "Zielona herbata", "Gotowa ąćęłńóśźż"),
            BASE_MS,
        );
        // Replace same (extension, timer_id): old deadline must never fire.
        mgr.start(
            "herbata",
            DEFAULT_TIMER_ID,
            "Herbata",
            spec(300, "Żółta herbata", "Gotowa teraz"),
            BASE_MS,
        );
        // Distinct timer_id under the same extension coexists cleanly.
        mgr.start(
            "herbata",
            "parzenie-2",
            "Herbata",
            spec(60, "Drugie parzenie", "Smacznego"),
            BASE_MS,
        );
        assert_eq!(mgr.next_end(|_| true), Some(BASE_MS + 60_000));
        // Advancing past replaced 180 s deadline must NOT fire the replaced timer.
        let ended_at_200 = mgr.take_ended(
            BASE_MS + 200_000,
            BASE_MS,
            "v1",
            "pl",
            |_| true,
            |_| String::new(),
        );
        assert_eq!(ended_at_200.len(), 1);
        assert_eq!(ended_at_200[0].timer_id, "parzenie-2");
        assert!(!ended_at_200[0].late);

        // Stop by UI id cancels cleanly.
        assert_eq!(
            mgr.stop_by_id("ext:skupienie"),
            Some(("skupienie".to_owned(), DEFAULT_TIMER_ID.to_owned()))
        );
        assert_eq!(mgr.stop_by_id("ext:skupienie"), None);

        let active = mgr.active_dtos(BASE_MS + 200_000, |_| String::new());
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].label, "Żółta herbata");
        assert_eq!(active[0].remaining_seconds, 100);
    }

    #[test]
    fn persistence_round_trip_late_expiry_and_malformed_entries() {
        let mut mgr = ExtensionTimerManager::default();
        mgr.start(
            "min",
            DEFAULT_TIMER_ID,
            "Minutnik ąćęłńóśźż",
            spec(120, "Sesja żółwia", "Przerwa na kawę łódź"),
            BASE_MS,
        );
        mgr.set_native_armed("min", DEFAULT_TIMER_ID, BASE_MS + 120_000, true);
        let kept = mgr.to_store().expect("serialized timers");

        let restored = ExtensionTimerManager::from_store(&kept, BASE_MS + 30_000);
        let active = restored.active_dtos(BASE_MS + 30_000, |_| String::new());
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].extension_title, "Minutnik ąćęłńóśźż");
        assert_eq!(active[0].label, "Sesja żółwia");
        assert_eq!(active[0].message, "Przerwa na kawę łódź");
        assert_eq!(active[0].remaining_seconds, 90);
        assert!(active[0].native_armed);

        // Expired while app was closed (within 24 h): fires once with `late = true`.
        let mut reopened = ExtensionTimerManager::from_store(&kept, BASE_MS + 125_000);
        let first = reopened.take_ended(
            BASE_MS + 125_000,
            BASE_MS + 125_000,
            "vault-żółć",
            "pl",
            |_| true,
            |_| String::new(),
        );
        assert_eq!(first.len(), 1);
        assert!(first[0].late);
        assert_eq!(first[0].notification_id, "brulion-timer:vault-żółć:min");
        assert_eq!(first[0].heading, "Minutnik „Sesja żółwia” zakończony");
        assert_eq!(first[0].toast_message, "Przerwa na kawę łódź");
        assert!(reopened.to_store().is_none());
        let second = reopened.take_ended(
            BASE_MS + 130_000,
            BASE_MS + 125_000,
            "vault-żółć",
            "pl",
            |_| true,
            |_| String::new(),
        );
        assert!(second.is_empty(), "expired timer must never fire twice");

        // Older than 24 h, far future, or corrupted entries are ignored.
        assert!(
            ExtensionTimerManager::from_store(&kept, BASE_MS + LATE_TIMER_MS + 120_000).is_empty()
        );
        assert!(ExtensionTimerManager::from_store(&kept, 0).is_empty());
        for bad in [
            StoreValue::Null,
            StoreValue::from("żółw"),
            StoreValue::Object(StoreObject::new()),
        ] {
            assert!(ExtensionTimerManager::from_store(&bad, BASE_MS).is_empty());
        }
    }

    #[test]
    fn notify_limiter_enforces_ten_per_hour_sliding_window() {
        let mut limiter = ExtensionNotifyLimiter::default();
        for i in 0..10 {
            limiter
                .check_available("ext-a", BASE_MS + i * 1_000)
                .expect("quota available");
            limiter.record("ext-a", BASE_MS + i * 1_000);
        }
        // 11th inside the hour is refused with exact documented reason.
        assert_eq!(
            limiter.check_available("ext-a", BASE_MS + 10_000),
            Err("too many: at most 10 an hour".to_owned())
        );
        // Another extension has its own independent quota.
        assert!(limiter.check_available("ext-b", BASE_MS + 10_000).is_ok());
        // Still refused 1 ms before the oldest entry ages out.
        assert!(
            limiter
                .check_available("ext-a", BASE_MS + NOTIFICATIONS_WINDOW_MS - 1)
                .is_err()
        );
        // Oldest entry expires at exactly 1 hour -> 1 slot opens, then blocked again.
        assert!(
            limiter
                .check_available("ext-a", BASE_MS + NOTIFICATIONS_WINDOW_MS)
                .is_ok()
        );
        limiter.record("ext-a", BASE_MS + NOTIFICATIONS_WINDOW_MS);
        assert!(
            limiter
                .check_available("ext-a", BASE_MS + NOTIFICATIONS_WINDOW_MS + 500)
                .is_err()
        );
    }

    #[test]
    fn resolve_notify_page_path_resolves_polish_and_blocks_traversal() {
        let fs = std::sync::Arc::new(MemFs::new());
        assert!(fs.write_file(
            "/vault/Żółć/Łódź.md",
            "---\naliases: [Łódeczka]\n---\nTreść\n".as_bytes(),
            None,
        ));
        let mut vault = Vault::new("/vault", "/state", fs, std::sync::Arc::new(SystemClock));
        vault.open().expect("open mem vault");
        let mut index = VaultIndex::new(dialect_config(&VaultConfig::default()));
        index.set_time_zone(TimeZone::UTC);
        index.begin_batch(Links::AtEnd);
        index_file(&mut vault, &mut index, "Żółć/Łódź.md");
        index.end_batch(Links::AtEnd);

        assert_eq!(
            resolve_notify_page_path(&index, "Żółć/Łódź.md"),
            Ok("Żółć/Łódź.md".to_owned())
        );
        assert_eq!(
            resolve_notify_page_path(&index, "Łódź"),
            Ok("Żółć/Łódź.md".to_owned())
        );
        assert_eq!(
            resolve_notify_page_path(&index, "Łódeczka"),
            Ok("Żółć/Łódź.md".to_owned())
        );
        for bad in [
            "Brak.md",
            "../etc/passwd",
            "/etc/passwd",
            "C:\\Windows\\win.ini",
            ".brulion/config.json",
            ".git/config",
            "Łódź\nInjected",
        ] {
            let err = resolve_notify_page_path(&index, bad).expect_err(bad);
            assert!(err.starts_with("no page “"), "{bad} -> {err}");
        }
    }
}
