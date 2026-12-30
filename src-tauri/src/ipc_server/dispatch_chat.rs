//! Remote control dispatch handlers for chats, schedules, notifications, webhooks, and secrets.

use std::sync::Mutex;
use std::time::Instant;

use brulion_app_shell::{NotificationKind, ShellEvent, ToastTone, UiLanguage};
use brulion_dates::{Freq, UiLocale};
use brulion_extensions::events::Origin;
use brulion_ipc::protocol::control_error;
use brulion_schedule::{When, WhenError, describe_when, parse_when};
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::automation::{
    AutomationRuntime, ScheduleRuleDto, ScheduleRuleInput, WebhookTriggerContext, current_now,
    current_now_ms, run_webhook_trigger_pipeline, to_brulion_schedule,
};
use crate::backend::AppBackend;
use crate::paths::{AutomationTargetMode, ScheduleCadenceKind};
use crate::rpc::SHELL_EVENT;

use super::bridge::MethodFailure;
use super::params::map_rpc_error;
use super::runtime::{IpcShared, effective_who};

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn ui_locale_from_language(lang: UiLanguage) -> UiLocale {
    match lang {
        UiLanguage::Pl => UiLocale::Polish,
        UiLanguage::En => UiLocale::English,
        UiLanguage::De => UiLocale::German,
    }
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn parse_when_multi_locale(
    text: &str,
    now: &brulion_dates::Now,
    primary: UiLocale,
) -> Result<When, WhenError> {
    let locales = match primary {
        UiLocale::Polish => [UiLocale::Polish, UiLocale::English, UiLocale::German],
        UiLocale::English => [UiLocale::English, UiLocale::Polish, UiLocale::German],
        UiLocale::German => [UiLocale::German, UiLocale::English, UiLocale::Polish],
    };
    let mut first_err = WhenError::NotUnderstood;
    for (idx, loc) in locales.into_iter().enumerate() {
        match parse_when(text, now, loc) {
            Ok(when) => return Ok(when),
            Err(err) => {
                if idx == 0 {
                    first_err = err;
                }
                // Deterministic rejections (empty, too often, past, when-done) do not depend on locale.
                if !matches!(err, WhenError::NotUnderstood) {
                    return Err(err);
                }
            }
        }
    }
    Err(first_err)
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn apply_when_to_schedule_input(
    input: &mut ScheduleRuleInput,
    when_text: &str,
    now: &brulion_dates::Now,
    locale: UiLocale,
) -> Result<(), MethodFailure> {
    let parsed = parse_when_multi_locale(when_text, now, locale).map_err(|err| {
        let msg = match err {
            WhenError::Empty => "Schedule `when` must not be empty".to_owned(),
            WhenError::TooOften => {
                "Schedule interval must be between 15 minutes and 31 days".to_owned()
            }
            WhenError::Past => "Schedule time is in the past".to_owned(),
            WhenError::WhenDone => {
                "A scheduled conversation cannot use a 'when done' rule".to_owned()
            }
            WhenError::NotUnderstood => format!("Could not understand schedule rule `{when_text}`"),
        };
        MethodFailure::new(control_error::BAD_PARAMS, msg)
            .with_details(serde_json::json!({ "param": "when" }))
    })?;
    match parsed {
        When::Interval { minutes } => {
            input.kind = ScheduleCadenceKind::Interval;
            input.interval_minutes = u32::try_from(minutes).unwrap_or(60);
        }
        When::Repeat { rule, time } => {
            input.hour = u8::try_from(time.hour()).unwrap_or(9);
            input.minute = u8::try_from(time.minute()).unwrap_or(0);
            match rule.freq {
                Freq::Day => {
                    input.kind = ScheduleCadenceKind::Daily;
                }
                Freq::Week => {
                    input.kind = ScheduleCadenceKind::Weekly;
                    let wd = rule
                        .weekdays
                        .first()
                        .copied()
                        .unwrap_or_else(|| i64::from(brulion_dates::day_of_week(now.date())));
                    input.weekday = u8::try_from(wd.clamp(1, 7)).unwrap_or(1);
                }
                Freq::Month => {
                    input.kind = ScheduleCadenceKind::Monthly;
                    let dom = rule
                        .month_day
                        .unwrap_or_else(|| i64::from(now.date().day()));
                    input.day_of_month = u8::try_from(dom.clamp(1, 31)).unwrap_or(1);
                }
                Freq::Year => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "Yearly schedules are not yet supported; use daily, weekly, monthly, or interval rules",
                    )
                    .with_details(serde_json::json!({ "param": "when" })));
                }
            }
        }
        When::Once { .. } | When::None => {
            return Err(MethodFailure::new(
                control_error::BAD_PARAMS,
                "One-shot schedules are not persisted by the desktop scheduler yet; use a recurring or interval rule (for example \"every day at 8:00\" or \"every 2 hours\")",
            )
            .with_details(serde_json::json!({ "param": "when" })));
        }
    }
    Ok(())
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn format_schedule_entry(
    dto: &ScheduleRuleDto,
    now: &brulion_dates::Now,
    locale: UiLocale,
) -> serde_json::Value {
    let persisted = crate::paths::PersistedScheduleRule {
        id: dto.id.clone(),
        name: dto.name.clone(),
        enabled: dto.enabled,
        prompt: dto.prompt.clone(),
        kind: dto.kind,
        hour: dto.hour,
        minute: dto.minute,
        weekday: dto.weekday,
        day_of_month: dto.day_of_month,
        interval_minutes: dto.interval_minutes,
        target_mode: dto.target_mode,
        target_page_title: dto.target_page_title.clone(),
        created_at: String::new(),
        last_run_at: dto.last_run_at.clone(),
        last_status: dto.last_status.clone(),
        last_error: dto.last_error.clone(),
    };
    let when_label = to_brulion_schedule(&persisted, brulion_schedule::wall_clock(now))
        .map(|s| describe_when(&s.when, locale, Some(now.date())))
        .unwrap_or_default();
    let destination = match dto.target_mode {
        AutomationTargetMode::Page => "continue",
        AutomationTargetMode::Journal => "new",
    };
    serde_json::json!({
        "id": dto.id,
        "title": dto.name,
        "name": dto.name,
        "prompt": dto.prompt,
        "partner": "",
        "when": when_label,
        "rule": when_label,
        "next": dto.next_run_at,
        "nextRunAt": dto.next_run_at,
        "isDue": dto.is_due,
        "destination": destination,
        "targetMode": dto.target_mode,
        "targetPageTitle": dto.target_page_title,
        "enabled": dto.enabled,
        "lastRunAt": dto.last_run_at,
        "lastStatus": dto.last_status,
        "lastError": dto.last_error,
    })
}

#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn dispatch_chat_method<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    method: &str,
    client: &str,
    params: &serde_json::Value,
) -> Result<serde_json::Value, MethodFailure> {
    match method {
        // Chat / Agent methods backed by `brulion-app-shell` + live ACP / AI runtime (`remote_threads`).
        "chats" => crate::remote_threads::host_chat_list(app, params).map_err(MethodFailure::from),
        "chatRead" => {
            crate::remote_threads::host_chat_read(app, params).map_err(MethodFailure::from)
        }
        "chatStart" => {
            crate::remote_threads::host_chat_start(app, params).map_err(MethodFailure::from)
        }
        "chatSend" => {
            crate::remote_threads::host_chat_send(app, params).map_err(MethodFailure::from)
        }
        "chatStop" => {
            crate::remote_threads::host_chat_stop(app, params).map_err(MethodFailure::from)
        }
        "chatAnswer" => {
            crate::remote_threads::host_chat_answer(app, params).map_err(MethodFailure::from)
        }
        "chatOption" => {
            crate::remote_threads::host_chat_option(app, params).map_err(MethodFailure::from)
        }
        "chatResume" => {
            crate::remote_threads::host_chat_resume(app, params).map_err(MethodFailure::from)
        }
        "chatDelete" => {
            crate::remote_threads::host_chat_delete(app, params).map_err(MethodFailure::from)
        }
        "chatRename" => {
            crate::remote_threads::host_chat_rename(app, params).map_err(MethodFailure::from)
        }
        "chatPartners" => {
            crate::remote_threads::host_chat_partners(app).map_err(MethodFailure::from)
        }
        "chatLive" => {
            let path = params
                .get("path")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            Ok(crate::remote_threads::host_chat_live(app, path))
        }

        "chatSchedules" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let locale = app
                .try_state::<Mutex<AppBackend>>()
                .map(|s| {
                    ui_locale_from_language(
                        s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings_snapshot()
                            .language,
                    )
                })
                .unwrap_or(UiLocale::Polish);
            let now = current_now();
            let state_arc = automation.state_arc();
            let list = state_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .schedule_list_dto(&now);
            let schedules: Vec<serde_json::Value> = list
                .rules
                .iter()
                .map(|r| format_schedule_entry(r, &now, locale))
                .collect();
            Ok(serde_json::json!({
                "schedules": schedules,
                "dueCount": list.due_count,
                "available": true,
            }))
        }

        "chatScheduleAdd" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let prompt = params
                .get("prompt")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleAdd requires non-empty `prompt`",
                    )
                    .with_details(serde_json::json!({ "param": "prompt" }))
                })?;
            let when_text = params
                .get("when")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleAdd requires non-empty `when`",
                    )
                    .with_details(serde_json::json!({ "param": "when" }))
                })?;
            let title = params
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    let first_line = prompt.lines().next().unwrap_or(prompt).trim();
                    first_line.chars().take(48).collect()
                });
            let destination = params
                .get("destination")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("new");
            let target_mode = match destination {
                "new" | "" => AutomationTargetMode::Journal,
                "continue" => AutomationTargetMode::Page,
                other => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        format!("Unknown destination `{other}` (expected `new` or `continue`)"),
                    )
                    .with_details(serde_json::json!({ "param": "destination" })));
                }
            };
            let enabled = params
                .get("enabled")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            let locale = app
                .try_state::<Mutex<AppBackend>>()
                .map(|s| {
                    ui_locale_from_language(
                        s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings_snapshot()
                            .language,
                    )
                })
                .unwrap_or(UiLocale::Polish);
            let now = current_now();
            let mut input = ScheduleRuleInput {
                id: None,
                name: title.clone(),
                enabled,
                prompt: prompt.to_owned(),
                kind: ScheduleCadenceKind::Daily,
                hour: 9,
                minute: 0,
                weekday: 1,
                day_of_month: 1,
                interval_minutes: 60,
                target_mode,
                target_page_title: if target_mode == AutomationTargetMode::Page {
                    title
                } else {
                    String::new()
                },
            };
            apply_when_to_schedule_input(&mut input, when_text, &now, locale)?;
            let state_arc = automation.state_arc();
            let saved = state_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .save_schedule(input, &now)
                .map_err(|e| MethodFailure::new(control_error::BAD_PARAMS, e))?;
            Ok(format_schedule_entry(&saved, &now, locale))
        }

        "chatScheduleSet" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleSet requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let locale = app
                .try_state::<Mutex<AppBackend>>()
                .map(|s| {
                    ui_locale_from_language(
                        s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings_snapshot()
                            .language,
                    )
                })
                .unwrap_or(UiLocale::Polish);
            let now = current_now();
            let state_arc = automation.state_arc();
            let mut guard = state_arc.lock().unwrap_or_else(|e| e.into_inner());
            let Some(existing) = guard.find_schedule(id) else {
                return Err(MethodFailure::new(
                    control_error::NOT_FOUND,
                    format!("Schedule `{id}` not found"),
                ));
            };
            let mut input = ScheduleRuleInput {
                id: Some(existing.id),
                name: existing.name,
                enabled: existing.enabled,
                prompt: existing.prompt,
                kind: existing.kind,
                hour: existing.hour,
                minute: existing.minute,
                weekday: existing.weekday,
                day_of_month: existing.day_of_month,
                interval_minutes: existing.interval_minutes,
                target_mode: existing.target_mode,
                target_page_title: existing.target_page_title,
            };
            if let Some(prompt) = params.get("prompt").and_then(serde_json::Value::as_str) {
                let p = prompt.trim();
                if p.is_empty() {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "prompt must not be empty",
                    )
                    .with_details(serde_json::json!({ "param": "prompt" })));
                }
                input.prompt = p.to_owned();
            }
            if let Some(title) = params.get("title").and_then(serde_json::Value::as_str) {
                let t = title.trim();
                if !t.is_empty() {
                    input.name = t.to_owned();
                }
            }
            if let Some(enabled) = params.get("enabled").and_then(serde_json::Value::as_bool) {
                input.enabled = enabled;
            }
            if let Some(dest) = params
                .get("destination")
                .and_then(serde_json::Value::as_str)
            {
                match dest.trim() {
                    "new" => {
                        input.target_mode = AutomationTargetMode::Journal;
                        input.target_page_title.clear();
                    }
                    "continue" => {
                        input.target_mode = AutomationTargetMode::Page;
                        if input.target_page_title.is_empty() {
                            input.target_page_title = input.name.clone();
                        }
                    }
                    other => {
                        return Err(MethodFailure::new(
                            control_error::BAD_PARAMS,
                            format!("Unknown destination `{other}` (expected `new` or `continue`)"),
                        )
                        .with_details(serde_json::json!({ "param": "destination" })));
                    }
                }
            }
            if let Some(when_text) = params.get("when").and_then(serde_json::Value::as_str) {
                apply_when_to_schedule_input(&mut input, when_text, &now, locale)?;
            }
            let saved = guard
                .save_schedule(input, &now)
                .map_err(|e| MethodFailure::new(control_error::BAD_PARAMS, e))?;
            Ok(format_schedule_entry(&saved, &now, locale))
        }

        "chatScheduleRemove" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleRemove requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let state_arc = automation.state_arc();
            let removed = state_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .delete_schedule(id)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            if !removed {
                return Err(MethodFailure::new(
                    control_error::NOT_FOUND,
                    format!("Schedule `{id}` not found"),
                ));
            }
            Ok(serde_json::json!({ "id": id, "removed": true }))
        }

        "chatScheduleRun" => {
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let id = params
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatScheduleRun requires non-empty `id`",
                    )
                    .with_details(serde_json::json!({ "param": "id" }))
                })?;
            let exists = automation
                .state_arc()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .find_schedule(id)
                .is_some();
            if !exists {
                return Err(MethodFailure::new(
                    control_error::NOT_FOUND,
                    format!("Schedule `{id}` not found"),
                ));
            }
            let has_vault = app.try_state::<Mutex<AppBackend>>().is_some_and(|s| {
                s.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active_vault_path()
                    .is_some()
            });
            if !has_vault {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Open a notebook before running a scheduled conversation",
                ));
            }
            let run_res = tauri::async_runtime::block_on(crate::automation::schedule_run_now(
                app.clone(),
                id.to_owned(),
            ))
            .map_err(|e| MethodFailure::new(control_error::FAILED, e))?;
            if !run_res.ok {
                return Err(MethodFailure::new(control_error::FAILED, run_res.message));
            }
            let locale = app
                .try_state::<Mutex<AppBackend>>()
                .map(|s| {
                    ui_locale_from_language(
                        s.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .settings_snapshot()
                            .language,
                    )
                })
                .unwrap_or(UiLocale::Polish);
            let now = current_now();
            let updated_schedule = automation
                .state_arc()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .schedule_list_dto(&now)
                .rules
                .into_iter()
                .find(|r| r.id == id)
                .map(|r| format_schedule_entry(&r, &now, locale));
            let mut out = serde_json::json!({
                "ok": true,
                "id": id,
                "path": run_res.output_page_path,
                "replyPreview": run_res.reply_preview,
                "message": run_res.message,
            });
            if let Some(sched) = updated_schedule {
                out["schedule"] = sched;
            }
            Ok(out)
        }

        "chatNotify" => {
            let text = params
                .get("text")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatNotify requires non-empty `text`",
                    )
                    .with_details(serde_json::json!({ "param": "text" }))
                })?;
            let title = params
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Brulion");
            let conversation = params
                .get("path")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let page_ref = params
                .get("page")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());

            // Check user setting before rate-limiting or dispatching.
            let notifications_enabled = app.try_state::<Mutex<AppBackend>>().is_none_or(|s| {
                s.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .settings_snapshot()
                    .extension_notifications
            });
            if !notifications_enabled {
                return Err(MethodFailure::new(
                    control_error::REFUSED,
                    "Notifications are disabled in settings",
                )
                .with_details(serde_json::json!({ "reason": "off" })));
            }

            // Resolve optional target page first so an invalid page does not burn rate-limit quota.
            let resolved_page = if let Some(raw_page) = page_ref {
                let state = app.state::<Mutex<AppBackend>>();
                let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                let resolved = backend
                    .resolve_open_ref(raw_page, None, None, None)
                    .map_err(map_rpc_error)
                    .map_err(MethodFailure::from)?;
                Some(resolved.path)
            } else {
                None
            };

            let bucket = conversation
                .map(str::to_owned)
                .unwrap_or_else(|| format!("client:{}", effective_who(client)));
            if let Err(retry_after_ms) =
                shared.check_chat_notify_rate_limit(&bucket, Instant::now())
            {
                return Err(MethodFailure::new(
                    control_error::REFUSED,
                    "Notification rate limit reached (at most 10 per hour)",
                )
                .with_details(serde_json::json!({
                    "reason": "limit",
                    "retryAfterMs": retry_after_ms,
                })));
            }

            let notif_id = format!("chat-notify-{}", jiff::Timestamp::now().as_millisecond());
            let toast_message = if title == "Brulion" {
                text.to_owned()
            } else {
                format!("{title}: {text}")
            };
            let _ = app.emit(
                SHELL_EVENT,
                ShellEvent::Toast {
                    id: notif_id.clone(),
                    message: toast_message,
                    tone: Some(ToastTone::Neutral),
                    action_label: None,
                    action_command_id: None,
                },
            );

            if let Some(state) = app.try_state::<Mutex<AppBackend>>() {
                let events = {
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.record_runtime_notification(
                        notif_id,
                        NotificationKind::Agent,
                        title.to_owned(),
                        text.to_owned(),
                        resolved_page.clone(),
                    );
                    backend.drain_events()
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
            }

            shared.record_event(
                "toast",
                serde_json::json!({
                    "title": title,
                    "text": text,
                    "conversation": conversation,
                    "opens": resolved_page,
                }),
            );

            let mut out = serde_json::json!({
                "sent": true,
                "title": title,
                "text": text,
            });
            if let Some(conv) = conversation {
                out["conversation"] = serde_json::Value::String(conv.to_owned());
            }
            if let Some(opens) = resolved_page {
                out["opens"] = serde_json::Value::String(opens);
            }
            Ok(out)
        }

        "chatHook" => {
            let token = params
                .get("token")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatHook requires non-empty `token`",
                    )
                    .with_details(serde_json::json!({ "param": "token" }))
                })?;
            let Some(automation) = app.try_state::<AutomationRuntime>() else {
                return Err(MethodFailure::new(
                    control_error::NOT_READY,
                    "Automation runtime is not ready",
                ));
            };
            let state_arc = automation.state_arc();
            let matched = state_arc
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .find_enabled_webhook_by_token(token);
            let Some(hook) = matched else {
                return Ok(serde_json::json!({ "status": "unknown" }));
            };

            let vault_root = app.try_state::<Mutex<AppBackend>>().and_then(|s| {
                s.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .active_vault_path()
                    .map(str::to_owned)
            });
            let Some(vault_root) = vault_root else {
                return Ok(serde_json::json!({ "status": "unavailable" }));
            };

            let text = params
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let kind = params
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("text");
            let content_type = match kind {
                "json" => "application/json; charset=utf-8",
                "form" => "application/x-www-form-urlencoded; charset=utf-8",
                "empty" | "text" | "" => "text/plain; charset=utf-8",
                other => {
                    return Err(MethodFailure::new(
                        control_error::BAD_PARAMS,
                        format!("Unknown chatHook payload kind `{other}` (expected empty, text, json, or form)"),
                    )
                    .with_details(serde_json::json!({ "param": "kind" })));
                }
            };

            let now = current_now();
            let now_ms = current_now_ms();
            let ctx = WebhookTriggerContext {
                payload: text.as_bytes(),
                content_type,
                vault_root: &vault_root,
                now: &now,
                now_ms,
                ai_reply: None,
            };
            let res = run_webhook_trigger_pipeline(&state_arc, &hook, &ctx);
            if res.status_code == 429 {
                let wait_ms = state_arc
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .webhook_wait_ms(&hook.id, hook.min_interval_seconds, now_ms)
                    .max(1000);
                return Ok(serde_json::json!({
                    "status": "busy",
                    "retryAfterMs": wait_ms,
                    "message": res.message,
                }));
            }
            if !res.ok {
                return Err(MethodFailure::new(control_error::FAILED, res.message));
            }
            if let Some(state) = app.try_state::<Mutex<AppBackend>>() {
                let events = {
                    let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
                    backend.on_external_change(&vault_root, Origin::App);
                    backend.drain_events()
                };
                for ev in events {
                    let _ = app.emit(SHELL_EVENT, ev);
                }
            }
            shared.record_event(
                "notes",
                serde_json::json!({ "paths": [res.output_page_path] }),
            );
            Ok(serde_json::json!({
                "status": "started",
                "conversation": res.output_page_path,
                "outputPagePath": res.output_page_path,
                "bodyKind": res.body_kind,
            }))
        }

        "chatRequestSecret" => {
            let label = params
                .get("label")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    MethodFailure::new(
                        control_error::BAD_PARAMS,
                        "chatRequestSecret requires non-empty `label`",
                    )
                    .with_details(serde_json::json!({ "param": "label" }))
                })?;
            if let Some(url) = params
                .get("url")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                && !(url.starts_with("http://") || url.starts_with("https://"))
            {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "chatRequestSecret `url` must use http:// or https://",
                )
                .with_details(serde_json::json!({ "param": "url" })));
            }
            let delivery = params
                .get("delivery")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .unwrap_or("file");
            if !matches!(delivery, "file" | "value") {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    format!("Unknown delivery `{delivery}` (expected `file` or `value`)"),
                )
                .with_details(serde_json::json!({ "param": "delivery" })));
            }
            if let Some(ms) = params.get("ms").and_then(serde_json::Value::as_i64)
                && !(0..=900_000).contains(&ms)
            {
                return Err(MethodFailure::new(
                    control_error::BAD_PARAMS,
                    "chatRequestSecret `ms` must be between 0 and 900000",
                )
                .with_details(serde_json::json!({ "param": "ms" })));
            }
            // The Tauri desktop shell does not yet render an interactive conversation secret card
            // awaiting user input: fail explicitly instead of faking success.
            Err(MethodFailure::new(
                control_error::REFUSED,
                "Interactive chatRequestSecret cards are not yet supported in this Tauri desktop shell; create an ephemeral Secret Drop from Agents -> Security instead",
            )
            .with_details(serde_json::json!({
                "reason": "unavailable",
                "label": label,
                "delivery": delivery,
            })))
        }
        other => Err(MethodFailure::new(
            control_error::UNKNOWN_METHOD,
            format!("Unknown IPC chat method `{other}`"),
        )),
    }
}
