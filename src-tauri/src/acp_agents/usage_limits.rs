//! Token usage history & API-equivalent cost calculation (`brulion-agentusage`) and subscription
//! rate-limit probing (`brulion-agentlimits`).

use std::collections::{BTreeMap, HashMap};

use brulion_agentlimits::{
    Failure as LimitsFailure, Kind as LimitWindowKind, Level as LimitLevel, Limits, MAX_BODY_BYTES,
    Provider, credentials_file, failure_code, level_of, read_credentials, usage_from_result,
    usage_request,
};
use brulion_agentusage::{
    PRICES_AS_OF, ReadOptions, cache_file_for, last_days, normalized_model, price_of, read_history,
    report, source_of,
};
use brulion_host::{Header as HostHeader, HttpError, HttpResponse, HttpResult};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::dto::{
    AgentLimitAccountDto, AgentLimitWindowDto, AgentLimitsStatusDto, AgentUsageDayDto,
    AgentUsageModelDto, AgentUsageProviderDto, AgentUsageSummaryDto,
};
use super::{LIMITS_HTTP_TIMEOUT_MS, MAX_USAGE_DAYS, format_utc_iso, i64_to_u64_clamped};
use crate::sync::{build_http_client, execute_http_request};

pub(super) fn scan_usage_for_home(
    home: &str,
    env_map: &HashMap<String, String>,
    cache_dir: &str,
    days: u32,
    now_ms: i64,
    tz: TimeZone,
) -> AgentUsageSummaryDto {
    let clamped_days = days.clamp(1, MAX_USAGE_DAYS);
    let today = Timestamp::from_millisecond(now_ms)
        .map(|ts| tz.to_datetime(ts).date())
        .unwrap_or_else(|_| tz.to_datetime(Timestamp::now()).date());
    let query = last_days(today, i32::try_from(clamped_days).unwrap_or(30), "");

    let mut total_input: u64 = 0;
    let mut total_output: u64 = 0;
    let mut total_cache_read: u64 = 0;
    let mut total_cache_write: u64 = 0;
    let mut total_reasoning: u64 = 0;
    let mut total_requests: u64 = 0;
    let mut total_cost: f64 = 0.0;
    let mut all_costs_known = true;

    let mut providers_out: Vec<AgentUsageProviderDto> = Vec::new();
    let mut models_out: Vec<AgentUsageModelDto> = Vec::new();
    let mut daily_map: BTreeMap<String, (u64, u64, f64)> = BTreeMap::new();

    for provider in [Provider::Claude, Provider::Codex] {
        let empty_cmd: [&str; 0] = [];
        let src = source_of(provider, &empty_cmd, env_map, home);
        let mut opts = ReadOptions::new(now_ms);
        opts.time_zone = tz.clone();
        if !cache_dir.is_empty() && src.valid() {
            opts.cache_file = cache_file_for(cache_dir, &src);
        }
        let history = read_history(&src, &opts);
        let rep = report(&history, &query);

        let p_in = i64_to_u64_clamped(rep.total.tokens.input);
        let p_out = i64_to_u64_clamped(rep.total.tokens.output);
        let p_cr = i64_to_u64_clamped(rep.total.tokens.cache_read);
        let p_cw = i64_to_u64_clamped(rep.total.tokens.cache_write());
        let p_reas = i64_to_u64_clamped(rep.total.tokens.reasoning);
        let p_req = i64_to_u64_clamped(rep.total.tokens.requests);
        let p_tot = i64_to_u64_clamped(rep.total.tokens.total());

        total_input = total_input.saturating_add(p_in);
        total_output = total_output.saturating_add(p_out);
        total_cache_read = total_cache_read.saturating_add(p_cr);
        total_cache_write = total_cache_write.saturating_add(p_cw);
        total_reasoning = total_reasoning.saturating_add(p_reas);
        total_requests = total_requests.saturating_add(p_req);
        total_cost += rep.total.cost;
        if !rep.total.cost_known() {
            all_costs_known = false;
        }

        providers_out.push(AgentUsageProviderDto {
            provider: provider.name().to_owned(),
            found: history.found,
            files: u32::try_from(history.files.max(0)).unwrap_or(0),
            input_tokens: p_in,
            output_tokens: p_out,
            cache_read_tokens: p_cr,
            cache_write_tokens: p_cw,
            total_tokens: p_tot,
            requests: p_req,
            estimated_cost_usd: rep.total.cost,
        });

        for m in rep.models {
            let norm = normalized_model(&m.name);
            let known = m.totals.cost_known() || price_of(&m.name).is_some();
            models_out.push(AgentUsageModelDto {
                model: if m.name.is_empty() {
                    "unknown".to_owned()
                } else {
                    m.name
                },
                normalized_model: norm,
                provider: provider.name().to_owned(),
                input_tokens: i64_to_u64_clamped(m.totals.tokens.input),
                output_tokens: i64_to_u64_clamped(m.totals.tokens.output),
                cache_read_tokens: i64_to_u64_clamped(m.totals.tokens.cache_read),
                cache_write_tokens: i64_to_u64_clamped(m.totals.tokens.cache_write()),
                reasoning_tokens: i64_to_u64_clamped(m.totals.tokens.reasoning),
                total_tokens: i64_to_u64_clamped(m.totals.tokens.total()),
                requests: i64_to_u64_clamped(m.totals.tokens.requests),
                estimated_cost_usd: m.totals.cost,
                cost_known: known,
            });
        }

        for d in rep.days {
            let key = d.date.to_string();
            let entry = daily_map.entry(key).or_insert((0, 0, 0.0));
            entry.0 = entry
                .0
                .saturating_add(i64_to_u64_clamped(d.totals.tokens.total()));
            entry.1 = entry
                .1
                .saturating_add(i64_to_u64_clamped(d.totals.tokens.requests));
            entry.2 += d.totals.cost;
        }
    }

    models_out.sort_by(|a, b| {
        b.estimated_cost_usd
            .total_cmp(&a.estimated_cost_usd)
            .then_with(|| b.total_tokens.cmp(&a.total_tokens))
            .then_with(|| a.model.cmp(&b.model))
    });

    let daily = daily_map
        .into_iter()
        .map(
            |(date, (total_tokens, requests, estimated_cost_usd))| AgentUsageDayDto {
                date,
                total_tokens,
                requests,
                estimated_cost_usd,
            },
        )
        .collect();

    let cached_tokens = total_cache_read.saturating_add(total_cache_write);
    let total_tokens = total_input
        .saturating_add(total_output)
        .saturating_add(cached_tokens);

    AgentUsageSummaryDto {
        days: clamped_days,
        prices_as_of: PRICES_AS_OF.to_owned(),
        input_tokens: total_input,
        output_tokens: total_output,
        cached_tokens,
        cache_read_tokens: total_cache_read,
        cache_write_tokens: total_cache_write,
        reasoning_tokens: total_reasoning,
        total_tokens,
        requests: total_requests,
        estimated_cost_usd: total_cost,
        cost_known: all_costs_known,
        providers: providers_out,
        models: models_out,
        daily,
    }
}

fn provider_display_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude Code",
        Provider::Codex => "Codex",
        Provider::None => "Unknown",
    }
}

fn limit_kind_name(kind: LimitWindowKind) -> &'static str {
    match kind {
        LimitWindowKind::Session => "session",
        LimitWindowKind::Weekly => "weekly",
        LimitWindowKind::Model => "model",
        LimitWindowKind::Monthly => "monthly",
    }
}

fn limit_level_name(level: LimitLevel) -> &'static str {
    match level {
        LimitLevel::Normal => "normal",
        LimitLevel::Warning => "warning",
        LimitLevel::Danger => "danger",
    }
}

fn limit_window_label(kind: LimitWindowKind, model: &str, id: &str) -> String {
    match kind {
        LimitWindowKind::Session => "5h Session".to_owned(),
        LimitWindowKind::Weekly => "7d Weekly".to_owned(),
        LimitWindowKind::Model => {
            if model.is_empty() {
                format!("Model ({id})")
            } else {
                format!("{model} (Weekly)")
            }
        }
        LimitWindowKind::Monthly => {
            if id == "extra_usage" {
                "Extra Usage (Monthly)".to_owned()
            } else {
                "Monthly".to_owned()
            }
        }
    }
}

fn limits_to_account_dto(
    provider: Provider,
    fallback_plan: &str,
    signed_in: bool,
    limits: &Limits,
) -> AgentLimitAccountDto {
    let plan = if limits.plan.is_empty() {
        fallback_plan.to_owned()
    } else {
        limits.plan.clone()
    };
    let display = provider_display_name(provider);
    let account_label = if plan.is_empty() {
        display.to_owned()
    } else {
        format!("{display} ({plan})")
    };
    let status = if limits.ok() {
        "ok".to_owned()
    } else {
        failure_code(limits.failure).to_owned()
    };
    let windows = limits
        .windows
        .iter()
        .map(|w| AgentLimitWindowDto {
            id: w.id.clone(),
            label: limit_window_label(w.kind, &w.model, &w.id),
            kind: limit_kind_name(w.kind).to_owned(),
            used_percent: w.used_percent,
            level: limit_level_name(level_of(w.used_percent)).to_owned(),
            resets_at: w.resets_at_ms.and_then(format_utc_iso),
            resets_at_ms: w.resets_at_ms,
        })
        .collect();
    AgentLimitAccountDto {
        provider: provider.name().to_owned(),
        account_label,
        plan,
        signed_in,
        status,
        windows,
    }
}

#[cfg(test)]
pub(super) fn inspect_limits_local_for_home(
    home: &str,
    env_map: &HashMap<String, String>,
    now_ms: i64,
) -> AgentLimitsStatusDto {
    let mut accounts = Vec::new();
    let empty_cmd: [&str; 0] = [];
    for provider in [Provider::Claude, Provider::Codex] {
        let cred_path = credentials_file(provider, &empty_cmd, env_map, home);
        let creds = read_credentials(provider, &cred_path);
        let expired = creds.expires_at_ms.is_some_and(|at| at <= now_ms);
        let failure = if !creds.ok() {
            if creds.failure == LimitsFailure::None {
                LimitsFailure::NoCredentials
            } else {
                creds.failure
            }
        } else if expired {
            LimitsFailure::Expired
        } else {
            LimitsFailure::None
        };
        let limits = Limits {
            provider,
            plan: creds.plan.clone(),
            windows: Vec::new(),
            checked_at_ms: Some(now_ms),
            failure,
            status: 0,
        };
        accounts.push(limits_to_account_dto(
            provider,
            &creds.plan,
            creds.ok() && !expired,
            &limits,
        ));
    }
    AgentLimitsStatusDto { accounts }
}

pub(super) async fn inspect_limits_live_for_home(
    home: &str,
    env_map: &HashMap<String, String>,
    now_ms: i64,
) -> AgentLimitsStatusDto {
    let client = build_http_client().ok();
    let mut accounts = Vec::new();
    let empty_cmd: [&str; 0] = [];

    for provider in [Provider::Claude, Provider::Codex] {
        let cred_path = credentials_file(provider, &empty_cmd, env_map, home);
        let creds = read_credentials(provider, &cred_path);
        let expired = creds.expires_at_ms.is_some_and(|at| at <= now_ms);
        if !creds.ok() || expired {
            let failure = if !creds.ok() {
                if creds.failure == LimitsFailure::None {
                    LimitsFailure::NoCredentials
                } else {
                    creds.failure
                }
            } else {
                LimitsFailure::Expired
            };
            let limits = Limits {
                provider,
                plan: creds.plan.clone(),
                windows: Vec::new(),
                checked_at_ms: Some(now_ms),
                failure,
                status: 0,
            };
            accounts.push(limits_to_account_dto(provider, &creds.plan, false, &limits));
            continue;
        }

        let Some(http_client) = client.as_ref() else {
            let limits = Limits {
                provider,
                plan: creds.plan.clone(),
                windows: Vec::new(),
                checked_at_ms: Some(now_ms),
                failure: LimitsFailure::Offline,
                status: 0,
            };
            accounts.push(limits_to_account_dto(provider, &creds.plan, true, &limits));
            continue;
        };

        let req = usage_request(provider, &creds);
        let headers: Vec<(String, String)> =
            req.headers.into_iter().map(|h| (h.name, h.value)).collect();
        let max_bytes = i64::try_from(MAX_BODY_BYTES).unwrap_or(1024 * 1024);
        let resp = execute_http_request(
            http_client.clone(),
            req.method,
            req.url,
            headers,
            req.body,
            LIMITS_HTTP_TIMEOUT_MS,
            max_bytes,
        )
        .await;

        let http_result: HttpResult = if resp.timed_out {
            Err(HttpError::Timeout)
        } else if resp.too_large || resp.status == 0 {
            Err(HttpError::Network(resp.network_error))
        } else {
            Ok(HttpResponse {
                status: u16::try_from(resp.status).unwrap_or(0),
                headers: resp
                    .headers
                    .into_iter()
                    .map(|(k, v)| HostHeader::new(k, v))
                    .collect(),
                body: resp.body,
            })
        };

        let limits = usage_from_result(provider, &http_result, Some(now_ms));
        let signed_in = limits.failure != LimitsFailure::SignedOut;
        accounts.push(limits_to_account_dto(
            provider,
            &creds.plan,
            signed_in,
            &limits,
        ));
    }

    AgentLimitsStatusDto { accounts }
}
