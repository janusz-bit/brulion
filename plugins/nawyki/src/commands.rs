//! Commands: `list`, `set`, `schedule`, `update`, `delete` (`palette: false`),
//! plus `tick` (interactive) and `add` (interactive when called without params, deterministic
//! structured creation when params are provided).

use std::collections::BTreeSet;
use std::rc::Rc;

use brulion_plugin_sdk::brulion::{self, ApiResult};
use brulion_plugin_sdk::{Map, Value, json};

use crate::dates::{civil, date_of, day_of, days_in_month, from_civil};
use crate::edit::{
    EditError, HabitEditPatch, PropPatch, delete_block_habit_in_text, delete_page_habit_in_text,
    format_goal_number, habit_id, insert_habit_in_section, is_encrypted_path,
    update_block_habit_in_text, update_page_habit_in_text,
};
use crate::i18n::{
    UiStrings, fmt_str, simplify, ui as ui_strings, ui_language, written, written_for,
};
use crate::model::{Habit, MAX_GRID_DAYS, Mark, Marks, days_of, effective_start, stats_of};
use crate::notebook::{HabitLookup, Habits, LowerCache, NotebookCache, marks_on, set_check};
use crate::schedule::{
    MAX_INTERVAL, Period, Schedule, ScheduleKind, format_schedule_in, is_scheduled, parse_schedule,
    schedule_json,
};
use crate::syntax::{extract_inline_tags, is_check_tag};
use crate::views::check_message;

fn args_of(ctx: &Value) -> &Value {
    static EMPTY: Value = Value::Null;
    match ctx.get("args") {
        Some(v) if v.is_object() => v,
        _ => &EMPTY,
    }
}

/// Resolves structured command arguments: prefers a non-empty `ctx["args"]` object, otherwise
/// falls back to `ctx` itself if it is an object.
fn mutation_args(ctx: &Value) -> &Value {
    static EMPTY: Value = Value::Null;
    if let Some(a) = ctx.get("args").and_then(Value::as_object)
        && !a.is_empty()
    {
        return ctx.get("args").unwrap_or(&EMPTY);
    }
    if ctx.is_object() { ctx } else { &EMPTY }
}

/// Returns `Some(args)` when `add` was called non-interactively with structured params;
/// returns `None` when called interactively (empty `args` and no habit-creation keys on `ctx`).
fn add_structured_args(ctx: &Value) -> Option<&Value> {
    if let Some(a) = ctx.get("args").and_then(Value::as_object)
        && !a.is_empty()
    {
        return ctx.get("args");
    }
    if let Some(obj) = ctx.as_object() {
        const STRUCTURED_KEYS: [&str; 6] = [
            "name",
            "schedule",
            "scheduleKind",
            "schedule_kind",
            "goal",
            "targetValue",
        ];
        if STRUCTURED_KEYS.iter().any(|k| obj.contains_key(*k)) {
            return Some(ctx);
        }
    }
    None
}

fn value_as_display_str(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

fn parse_days_arg(v: Option<&Value>) -> i64 {
    let raw = match v {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    match raw {
        Some(f) if f.is_finite() => (f.floor() as i64).clamp(0, MAX_GRID_DAYS),
        _ => 7,
    }
}

fn err_json(code: &str, message: impl Into<String>) -> Value {
    json!({
        "ok": false,
        "error": code,
        "message": message.into(),
    })
}

fn classify_write_error(err: &str, t: &UiStrings) -> (&'static str, String) {
    let low = err.to_ascii_lowercase();
    if low.contains("permission denied") || low.contains("read-only") || low.contains("readonly") {
        ("read_only", t.read_only_note.to_string())
    } else if low.contains("encrypted") || low.contains(".mdenc") {
        ("encrypted", err.to_string())
    } else {
        ("write_failed", err.to_string())
    }
}

fn has_line_break(s: &str) -> bool {
    s.contains(['\n', '\r'])
}

/// Validates and parses an optional `tag` / `tags` field into clean tag names (without `#`).
fn parse_tags_value(v: &Value) -> Result<Vec<String>, String> {
    let mut raw_list: Vec<String> = Vec::new();
    match v {
        Value::Null => return Ok(Vec::new()),
        Value::String(s) => {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                raw_list.push(trimmed.to_string());
            }
        }
        Value::Array(arr) => {
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err("tags must be strings".to_string());
                };
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    raw_list.push(trimmed.to_string());
                }
            }
        }
        _ => return Err("tag must be a string or array of strings".to_string()),
    }
    let mut out = Vec::new();
    for raw in raw_list {
        let stripped = raw.strip_prefix('#').unwrap_or(&raw).trim();
        if stripped.is_empty() {
            continue;
        }
        if has_line_break(stripped)
            || stripped
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '[' | ']' | '|' | '#'))
        {
            return Err(format!("invalid tag: {raw}"));
        }
        if !is_check_tag(stripped)
            && !out
                .iter()
                .any(|t: &String| t.eq_ignore_ascii_case(stripped))
        {
            out.push(stripped.to_string());
        }
    }
    Ok(out)
}

/// Removes inline `#tag` tokens (preserving wikilinks and plain words) so tags can be cleanly
/// replaced on a habit headline.
fn strip_inline_tags_from_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let b = text.as_bytes();
    let n = b.len();
    let mut i = 0;
    while i < n {
        if b[i] == b'['
            && i + 1 < n
            && b[i + 1] == b'['
            && let Some(close) = text[i + 2..].find("]]")
        {
            let end = i + 2 + close + 2;
            out.push_str(&text[i..end]);
            i = end;
            continue;
        }
        if b[i] == b'#' {
            let prev_ok = i == 0
                || text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| !c.is_alphanumeric() && !matches!(c, '_' | '/' | '#' | '&'));
            if prev_ok {
                if text[i + 1..].starts_with("[[")
                    && let Some(close) = text[i + 3..].find("]]")
                {
                    i = i + 3 + close + 2;
                    continue;
                }
                let start = i + 1;
                let mut end = start;
                let mut has_non_digit = false;
                for ch in text[start..].chars() {
                    if ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/') {
                        if !ch.is_ascii_digit() {
                            has_non_digit = true;
                        }
                        end += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if end > start && has_non_digit {
                    i = end;
                    continue;
                }
            }
        }
        if let Some(ch) = text[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    simplify(&out)
}

/// Appends `#tag` tokens to `base_name` unless already present in `base_name`.
fn append_tags_to_name(base_name: &str, tags: &[String]) -> String {
    let existing = extract_inline_tags(base_name);
    let mut out = simplify(base_name);
    for tag in tags {
        if !existing.iter().any(|e| e.eq_ignore_ascii_case(tag)) {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push('#');
            out.push_str(tag);
        }
    }
    out
}

fn effective_write_lang(args: &Value) -> Result<String, (&'static str, String)> {
    match args.get("language") {
        None | Some(Value::Null) => {
            let l = brulion::lang().map_err(|e| ("write_failed", e))?;
            Ok(if l == "pl" || l == "de" {
                l
            } else {
                "en".to_string()
            })
        }
        Some(Value::String(s)) => {
            let low = s.trim().to_ascii_lowercase();
            match low.as_str() {
                "" => {
                    let l = brulion::lang().map_err(|e| ("write_failed", e))?;
                    Ok(if l == "pl" || l == "de" {
                        l
                    } else {
                        "en".to_string()
                    })
                }
                "pl" | "en" | "de" => Ok(low),
                _ => Err((
                    "bad_argument",
                    format!("unsupported language \"{s}\" (expected pl, en, or de)"),
                )),
            }
        }
        _ => Err(("bad_argument", "language must be a string".to_string())),
    }
}

fn parse_u32_field(args: &Value, keys: &[&str]) -> Result<Option<i64>, (&'static str, String)> {
    for &key in keys {
        if let Some(v) = args.get(key) {
            if v.is_null() {
                return Ok(None);
            }
            if let Some(n) = v.as_i64() {
                return Ok(Some(n));
            }
            return Err(("bad_argument", format!("{key} must be an integer")));
        }
    }
    Ok(None)
}

fn parse_weekdays_field(args: &Value) -> Result<Option<Vec<i64>>, (&'static str, String)> {
    let Some(v) = args.get("weekdays") else {
        return Ok(None);
    };
    if v.is_null() {
        return Ok(None);
    }
    let Some(arr) = v.as_array() else {
        return Err(("bad_argument", "weekdays must be an array".to_string()));
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(d) = item.as_i64() else {
            return Err((
                "bad_argument",
                "weekday entries must be integers 1..=7".to_string(),
            ));
        };
        if !(1..=7).contains(&d) {
            return Err((
                "bad_argument",
                format!("weekday {d} out of range (expected 1..=7)"),
            ));
        }
        out.push(d);
    }
    out.sort_unstable();
    out.dedup();
    Ok(Some(out))
}

fn parse_period_field(args: &Value) -> Result<Option<Period>, (&'static str, String)> {
    for key in ["schedulePeriod", "schedule_period", "period"] {
        if let Some(v) = args.get(key) {
            if v.is_null() {
                return Ok(None);
            }
            let Some(s) = v.as_str() else {
                return Err(("bad_argument", format!("{key} must be a string")));
            };
            return match s.trim().to_ascii_lowercase().as_str() {
                "week" => Ok(Some(Period::Week)),
                "month" => Ok(Some(Period::Month)),
                "year" => Ok(Some(Period::Year)),
                other => Err((
                    "invalid_schedule",
                    format!("unknown schedule period \"{other}\""),
                )),
            };
        }
    }
    Ok(None)
}

/// Parses either a free-text `schedule` string OR structured `HabitsCreateParams`/`HabitsUpdateParams`
/// fields (`scheduleKind`, `targetPerWeek`, `weekdays`, `scheduleInterval`, `monthDay`,
/// `schedulePeriod`, `scheduleTimes`), returning the validated Markdown schedule text.
fn resolve_schedule_arg(
    args: &Value,
    lang: &str,
    t: &UiStrings,
) -> Result<Option<String>, (&'static str, String)> {
    if let Some(v) = args.get("schedule") {
        match v {
            Value::Null => {}
            Value::String(s) => {
                if has_line_break(s) {
                    return Err(("bad_argument", t.schedule_not_understood.to_string()));
                }
                let words = simplify(s);
                if words.is_empty() {
                    return Ok(None);
                }
                let parsed = parse_schedule(&words).map_err(|e| ("write_failed", e))?;
                if parsed.is_none() {
                    return Err(("invalid_schedule", t.schedule_not_understood.to_string()));
                }
                return Ok(Some(words));
            }
            _ => return Err(("bad_argument", "schedule must be a string".to_string())),
        }
    }

    let kind_val = args
        .get("scheduleKind")
        .or_else(|| args.get("schedule_kind"));
    let target_per_week = parse_u32_field(args, &["targetPerWeek", "target_per_week"])?;
    let weekdays = parse_weekdays_field(args)?;
    let interval = parse_u32_field(args, &["scheduleInterval", "schedule_interval", "interval"])?;
    let month_day = parse_u32_field(args, &["monthDay", "month_day"])?;
    let period = parse_period_field(args)?;
    let times = parse_u32_field(args, &["scheduleTimes", "schedule_times", "times"])?;

    let has_structured = kind_val.is_some_and(|v| !v.is_null())
        || target_per_week.is_some()
        || weekdays.is_some()
        || interval.is_some()
        || month_day.is_some()
        || period.is_some()
        || times.is_some();

    if !has_structured {
        return Ok(None);
    }

    let kind_str = match kind_val {
        None | Some(Value::Null) => {
            if weekdays.is_some() {
                "weekdays"
            } else if month_day.is_some() {
                "monthday"
            } else if period.is_some() || times.is_some() {
                "timesperperiod"
            } else if target_per_week.is_some() {
                "timesperweek"
            } else if interval.is_some() {
                "everyndays"
            } else {
                "daily"
            }
        }
        Some(Value::String(s)) => s.trim(),
        _ => return Err(("bad_argument", "scheduleKind must be a string".to_string())),
    };

    let iv = interval.unwrap_or(1);
    if !(1..=MAX_INTERVAL).contains(&iv) {
        return Err(("invalid_schedule", t.schedule_not_understood.to_string()));
    }

    let sched = match kind_str.to_ascii_lowercase().as_str() {
        "daily" => Schedule {
            kind: ScheduleKind::Days,
            interval: 1,
            ..Schedule::default()
        },
        "everyndays" | "every_n_days" | "days" => Schedule {
            kind: ScheduleKind::Days,
            interval: iv,
            ..Schedule::default()
        },
        "timesperweek" | "times_per_week" => {
            let n = target_per_week.or(times).unwrap_or(3);
            if !(1..=7).contains(&n) {
                return Err(("invalid_schedule", t.schedule_not_understood.to_string()));
            }
            Schedule {
                kind: ScheduleKind::Times,
                interval: 1,
                times: n,
                period: Period::Week,
                ..Schedule::default()
            }
        }
        "weekdays" => {
            let wd = match weekdays {
                Some(w) if !w.is_empty() => w,
                _ => vec![1, 3, 5],
            };
            Schedule {
                kind: ScheduleKind::Weekdays,
                interval: iv,
                weekdays: wd,
                ..Schedule::default()
            }
        }
        "monthday" | "month_day" => {
            let md = month_day.unwrap_or(1);
            if !(0..=31).contains(&md) {
                return Err(("invalid_schedule", t.schedule_not_understood.to_string()));
            }
            Schedule {
                kind: ScheduleKind::MonthDay,
                interval: iv,
                month_day: md,
                ..Schedule::default()
            }
        }
        "timesperperiod" | "times_per_period" | "times" => {
            let p = period.unwrap_or(Period::Week);
            let n = times.or(target_per_week).unwrap_or(1);
            if n < 1 || n > p.max_days() * iv {
                return Err(("invalid_schedule", t.schedule_not_understood.to_string()));
            }
            Schedule {
                kind: ScheduleKind::Times,
                interval: iv,
                times: n,
                period: p,
                ..Schedule::default()
            }
        }
        _ => return Err(("invalid_schedule", t.schedule_not_understood.to_string())),
    };

    let formatted = format_schedule_in(&sched, lang).map_err(|e| ("write_failed", e))?;
    Ok(Some(formatted))
}

/// Checks whether creating/writing `page_name` would shadow an encrypted `.mdenc`/`.encrypted` note.
fn page_is_encrypted(page_name: &str) -> ApiResult<bool> {
    if is_encrypted_path(page_name) {
        return Ok(true);
    }
    if brulion::page(page_name)?.is_some() {
        return Ok(false);
    }
    let stem = page_name
        .trim()
        .strip_suffix(".md")
        .unwrap_or(page_name.trim());
    if stem.is_empty() {
        return Ok(false);
    }
    for att in brulion::attachments()? {
        if is_encrypted_path(&att) {
            let att_stem = att.rsplit_once('.').map_or(att.as_str(), |(base, _)| base);
            if att_stem.eq_ignore_ascii_case(stem) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Compact metadata summary of a habit (used by `add` and `update` responses).
fn habit_meta_json(lang: &str, h: &Habit) -> ApiResult<Value> {
    let mut o = Map::new();
    o.insert("id".into(), json!(h.id));
    o.insert("name".into(), json!(h.name));
    o.insert("writeName".into(), json!(h.write_name));
    o.insert("key".into(), json!(h.key));
    o.insert("schedule".into(), json!(h.schedule_text));
    if let Some(s) = h.schedule.as_ref() {
        o.insert("scheduleText".into(), json!(format_schedule_in(s, lang)?));
    }
    o.insert("valid".into(), json!(h.valid()));
    o.insert("path".into(), json!(h.path));
    o.insert("line".into(), json!(h.line));
    o.insert("ref".into(), json!(h.reference));
    o.insert("isPage".into(), json!(h.is_page));
    o.insert(
        "tags".into(),
        Value::Array(h.tags.iter().map(|t| json!(t)).collect()),
    );
    if let Some(start) = h.start {
        o.insert("start".into(), json!(date_of(start)));
    }
    if let Some(goal) = h.goal {
        o.insert("goal".into(), json!(goal));
    }
    if let Some(unit) = &h.unit {
        o.insert("unit".into(), json!(unit));
    }
    if let Some(icon) = &h.icon {
        o.insert("icon".into(), json!(icon));
    }
    o.insert("paused".into(), json!(h.paused));
    o.insert("archived".into(), json!(h.archived));
    Ok(Value::Object(o))
}

/// One habit as `brulion-cli habit list` gives it.
#[allow(clippy::too_many_arguments)]
fn habit_json(
    lang: &str,
    nb: &NotebookCache,
    idx: usize,
    h: &Habit,
    today: i64,
    days: i64,
    week_start: i64,
    include_marks: bool,
) -> ApiResult<Value> {
    let mut o = Map::new();
    o.insert("id".into(), json!(h.id));
    o.insert("name".into(), json!(h.name));
    if include_marks {
        o.insert("writeName".into(), json!(h.write_name));
    }
    o.insert("key".into(), json!(h.key));
    o.insert("schedule".into(), json!(h.schedule_text));
    o.insert("valid".into(), json!(h.valid()));
    o.insert("path".into(), json!(h.path));
    o.insert("line".into(), json!(h.line));
    o.insert("ref".into(), json!(h.reference));
    o.insert("isPage".into(), json!(h.is_page));
    if !h.tags.is_empty() {
        o.insert(
            "tags".into(),
            Value::Array(h.tags.iter().map(|t| json!(t)).collect()),
        );
    }
    if let Some(goal) = h.goal {
        o.insert("goal".into(), json!(goal));
    }
    if let Some(unit) = &h.unit {
        o.insert("unit".into(), json!(unit));
    }
    if let Some(icon) = &h.icon {
        o.insert("icon".into(), json!(icon));
    }
    if h.paused {
        o.insert("paused".into(), json!(true));
    }
    if h.archived {
        o.insert("archived".into(), json!(true));
    }

    if h.duplicate {
        o.insert("problem".into(), json!("duplicate"));
        return Ok(Value::Object(o));
    }
    let m = nb.marks_of(idx);
    if include_marks {
        let mut completed_dates = Vec::new();
        let mut skipped_dates = Vec::new();
        let mut open_dates = Vec::new();
        for (&day, &mark) in &m.days {
            match mark {
                Mark::Done => completed_dates.push(json!(date_of(day))),
                Mark::Skipped => skipped_dates.push(json!(date_of(day))),
                Mark::Open => open_dates.push(json!(date_of(day))),
            }
        }
        o.insert("completedDates".into(), Value::Array(completed_dates));
        o.insert("skippedDates".into(), Value::Array(skipped_dates));
        o.insert("openDates".into(), Value::Array(open_dates));
    }
    let Some(s) = h.schedule.as_ref() else {
        o.insert("problem".into(), json!("schedule_not_understood"));
        return Ok(Value::Object(o));
    };

    let st = stats_of(h, m, today, week_start);
    o.insert("scheduleText".into(), json!(format_schedule_in(s, lang)?));
    o.insert("start".into(), json!(date_of(st.start)));
    o.insert(
        "today".into(),
        json!({
            "date": date_of(today),
            "mark": if st.today_recorded { st.today_mark.as_str() } else { "" },
            "due": st.due_today && !h.paused && !h.archived,
        }),
    );
    o.insert(
        "streak".into(),
        json!({
            "current": st.current,
            "longest": st.longest,
            "unit": st.unit.as_str(),
        }),
    );
    o.insert("done".into(), json!(st.done));
    o.insert("met".into(), json!(st.met));
    o.insert("expected".into(), json!(st.expected));
    if st.expected > 0 {
        let rate = ((st.met as f64 / st.expected as f64) * 1000.0 + 0.5).floor() / 1000.0;
        o.insert("rate".into(), json!(rate));
    }
    if s.kind == ScheduleKind::Times {
        o.insert(
            "period".into(),
            json!({ "done": st.period_done, "target": st.period_target }),
        );
    }
    if let Some(last_done) = st.last_done {
        o.insert("lastDone".into(), json!(date_of(last_done)));
    }
    if days > 0 {
        let from = today - (days - 1);
        let states = days_of(h, m, from, today, today, week_start);
        let list: Vec<Value> = states
            .into_iter()
            .enumerate()
            .map(|(i, state)| {
                json!({
                    "date": date_of(from + i as i64),
                    "state": state.as_str(),
                })
            })
            .collect();
        o.insert("days".into(), Value::Array(list));
    }
    Ok(Value::Object(o))
}

pub fn cmd_list(nb: &NotebookCache, ctx: &Value) -> ApiResult<Value> {
    let args = args_of(ctx);
    let date_val = args.get("date");
    let date_str = match date_val {
        None | Some(Value::Null) => brulion::today()?,
        Some(Value::String(s)) if s.is_empty() => brulion::today()?,
        Some(Value::String(s)) => s.clone(),
        other => {
            return Ok(json!({
                "error": "bad_argument",
                "message": fmt_str(ui_strings().bad_date, &value_as_display_str(other)),
            }));
        }
    };
    let Some(today) = day_of(&date_str) else {
        return Ok(json!({
            "error": "bad_argument",
            "message": fmt_str(ui_strings().bad_date, &date_str),
        }));
    };
    let include_archived = args
        .get("includeArchived")
        .or_else(|| args.get("include_archived"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let include_marks = args
        .get("includeMarks")
        .or_else(|| args.get("include_marks"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let lang = ui_language();
    let days = parse_days_arg(args.get("days"));
    let week_start = brulion::week_start()?;
    let mut list = Vec::with_capacity(nb.habits.len());
    for (idx, h) in nb.habits.iter().enumerate() {
        if h.archived && !include_archived {
            continue;
        }
        list.push(habit_json(
            lang,
            nb,
            idx,
            h,
            today,
            days,
            week_start,
            include_marks,
        )?);
    }
    let undefined_raw: Vec<String> = nb.undefined.iter().cloned().collect();
    let undefined = brulion::sorted(&undefined_raw)?;
    let mut o = Map::new();
    o.insert("date".into(), json!(date_of(today)));
    o.insert("habits".into(), Value::Array(list));
    o.insert("undefined".into(), json!(undefined));
    Ok(Value::Object(o))
}

/// `brulion-cli habit set`: `{ name, state, date? }` -> what was written, or `{ error, message, … }`.
pub fn cmd_set(lower: &mut LowerCache, nb: &Habits, ctx: &Value) -> ApiResult<Value> {
    let t = ui_strings();
    let args = args_of(ctx);
    let state_val = args.get("state");
    let Some(state) = lower.state_of(state_val)? else {
        let mut o = Map::new();
        o.insert("error".into(), json!("bad_argument"));
        o.insert("message".into(), json!(t.state_words));
        if let Some(sv) = state_val
            && !sv.is_null()
        {
            o.insert("state".into(), sv.clone());
        }
        return Ok(Value::Object(o));
    };

    let raw = args.get("name").and_then(Value::as_str).unwrap_or("");
    let name = simplify(raw);
    let Some(idx) = nb.find_habit(lower, raw)? else {
        let names: Vec<&str> = nb
            .habits
            .iter()
            .filter(|other| !other.duplicate && !other.archived)
            .map(|other| other.name.as_str())
            .collect();
        return Ok(json!({
            "error": "habit_not_found",
            "message": fmt_str(t.no_such_habit, &name),
            "name": name,
            "habits": names,
        }));
    };
    let h = &nb.habits[idx];

    let date_val = args.get("date");
    let date = match date_val {
        None | Some(Value::Null) => brulion::today()?,
        Some(Value::String(s)) if s.is_empty() => brulion::today()?,
        Some(Value::String(s)) => s.clone(),
        other => {
            return Ok(json!({
                "error": "bad_argument",
                "message": fmt_str(t.bad_date, &value_as_display_str(other)),
            }));
        }
    };
    if day_of(&date).is_none() {
        return Ok(json!({
            "error": "bad_argument",
            "message": fmt_str(t.bad_date, &date),
        }));
    }

    let Some(res) = set_check(
        lower,
        Some(nb),
        Some(idx),
        &h.write_name,
        h.is_page,
        &date,
        state,
    )?
    else {
        return Ok(json!({
            "error": "bad_name",
            "message": t.bad_name,
            "problem": "refused",
        }));
    };

    let mut o = Map::new();
    o.insert("habit".into(), json!(h.name));
    o.insert("key".into(), json!(h.key));
    o.insert("date".into(), json!(date));
    o.insert("mark".into(), json!(state.as_str()));
    o.insert("before".into(), json!(res.before.map_or("", Mark::as_str)));
    o.insert("changed".into(), json!(res.changed));
    o.insert("created".into(), json!(res.created));
    if let Some(line) = res.line {
        o.insert("line".into(), json!(line));
    }
    o.insert("isPage".into(), json!(h.is_page));
    Ok(Value::Object(o))
}

/// What a habit's schedule reads as: `{ kind, interval, weekdays, monthDay, times, period, words }`.
pub fn cmd_schedule(ctx: &Value) -> ApiResult<Value> {
    let args = args_of(ctx);
    let text = args.get("text").and_then(Value::as_str).unwrap_or("");
    match parse_schedule(text)? {
        Some(s) => schedule_json(&s),
        None => Ok(json!({ "error": "not_understood" })),
    }
}

fn schedule_from_spec(spec: &Value) -> Option<Schedule> {
    let kind = spec.get("kind").and_then(Value::as_str)?;
    let interval = spec
        .get("interval")
        .and_then(Value::as_i64)
        .unwrap_or(1)
        .clamp(1, MAX_INTERVAL);
    match kind {
        "daily" => Some(Schedule {
            kind: ScheduleKind::Days,
            interval: 1,
            ..Schedule::default()
        }),
        "days" | "everyNDays" => Some(Schedule {
            kind: ScheduleKind::Days,
            interval,
            ..Schedule::default()
        }),
        "weekdays" => {
            let mut weekdays: Vec<i64> = spec
                .get("weekdays")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_i64)
                        .filter(|d| (1..=7).contains(d))
                        .collect()
                })
                .unwrap_or_default();
            weekdays.sort_unstable();
            weekdays.dedup();
            if weekdays.is_empty() {
                weekdays = vec![1, 3, 5];
            }
            Some(Schedule {
                kind: ScheduleKind::Weekdays,
                interval,
                weekdays,
                ..Schedule::default()
            })
        }
        "monthDay" => {
            let month_day = spec
                .get("monthDay")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .clamp(0, 31);
            Some(Schedule {
                kind: ScheduleKind::MonthDay,
                interval,
                month_day,
                ..Schedule::default()
            })
        }
        "timesPerWeek" => {
            let times = spec
                .get("times")
                .or_else(|| spec.get("targetPerWeek"))
                .and_then(Value::as_i64)
                .unwrap_or(3)
                .clamp(1, 7);
            Some(Schedule {
                kind: ScheduleKind::Times,
                interval: 1,
                times,
                period: Period::Week,
                ..Schedule::default()
            })
        }
        "times" | "timesPerPeriod" => {
            let period = match spec.get("period").and_then(Value::as_str) {
                Some("week") => Period::Week,
                Some("year") => Period::Year,
                _ => Period::Month,
            };
            let times = spec
                .get("times")
                .and_then(Value::as_i64)
                .unwrap_or(1)
                .clamp(1, period.max_days() * interval);
            Some(Schedule {
                kind: ScheduleKind::Times,
                interval,
                times,
                period,
                ..Schedule::default()
            })
        }
        _ => None,
    }
}

fn record_dates_list(marks: &mut Marks, value: Option<&Value>, mark: Mark) {
    let Some(items) = value.and_then(Value::as_array) else {
        return;
    };
    for item in items {
        if let Some(s) = item.as_str()
            && let Some(day) = day_of(s)
        {
            marks.record(day, mark);
        }
    }
}

/// Pure stateless habit projection over caller-supplied records (used by `brulion-app-shell`
/// after reconciling `.brulion/habits.json`, conflict copies, and encrypted days).
pub fn cmd_stats(ctx: &Value) -> ApiResult<Value> {
    let args = args_of(ctx);
    let date_str = match args.get("date") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => brulion::today()?,
    };
    let Some(today) = day_of(&date_str) else {
        return Ok(json!({
            "error": "bad_argument",
            "message": fmt_str(ui_strings().bad_date, &date_str),
        }));
    };
    let week_start = args
        .get("weekStart")
        .and_then(Value::as_i64)
        .filter(|d| (1..=7).contains(d))
        .unwrap_or_else(|| brulion::week_start().unwrap_or(1));
    let lang = match args.get("lang").and_then(Value::as_str) {
        Some("pl") => "pl",
        Some("de") => "de",
        Some("en") => "en",
        _ => ui_language(),
    };
    let (ty, tm, _) = civil(today);
    let end_of_month = from_civil(ty, tm, days_in_month(ty, tm));

    let items = args
        .get("habits")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let raw_schedule = item.get("schedule").and_then(Value::as_str);
        let schedule = if let Some(spec) = item.get("scheduleSpec").filter(|v| !v.is_null()) {
            schedule_from_spec(spec)
        } else if let Some(text) = raw_schedule {
            parse_schedule(text)?
        } else {
            None
        };
        let Some(sched) = schedule else {
            let mut o = Map::new();
            o.insert("id".into(), json!(id));
            o.insert("valid".into(), json!(false));
            if let Some(raw) = raw_schedule {
                o.insert("scheduleRaw".into(), json!(raw));
            }
            out.push(Value::Object(o));
            continue;
        };

        let start = item.get("start").and_then(Value::as_str).and_then(day_of);
        let mut marks = Marks::default();
        record_dates_list(&mut marks, item.get("completedDates"), Mark::Done);
        record_dates_list(&mut marks, item.get("skippedDates"), Mark::Skipped);
        record_dates_list(&mut marks, item.get("openDates"), Mark::Open);
        record_dates_list(&mut marks, item.get("clearedDates"), Mark::Open);

        let habit = Habit {
            id: id.to_string(),
            name: String::new(),
            write_name: String::new(),
            key: String::new(),
            tags: BTreeSet::new(),
            schedule_text: raw_schedule.unwrap_or("").to_string(),
            schedule: Some(sched.clone()),
            start,
            goal: None,
            unit: None,
            icon: None,
            paused: false,
            archived: false,
            path: String::new(),
            line: 0,
            reference: String::new(),
            is_page: false,
            duplicate: false,
        };
        let st = stats_of(&habit, &marks, today, week_start);
        let anchor = effective_start(&habit, &marks, today);
        let last14: Vec<Value> = (today - 13..=today)
            .map(|d| json!(marks.days.get(&d) == Some(&Mark::Done)))
            .collect();
        let completed_today = marks.days.get(&today) == Some(&Mark::Done);
        let completion_rate = (st.expected > 0)
            .then(|| ((st.met as f64 / st.expected as f64) * 100.0).round() as i64);
        let scheduled_dates = if sched.kind == ScheduleKind::Times {
            Value::Null
        } else if anchor > end_of_month {
            Value::Array(Vec::new())
        } else {
            let from = anchor.max(today - MAX_GRID_DAYS);
            let mut dates = Vec::new();
            for d in from..=end_of_month {
                if is_scheduled(&sched, anchor, d, week_start) {
                    dates.push(json!(date_of(d)));
                }
            }
            Value::Array(dates)
        };
        let schedule_label = format_schedule_in(&sched, lang)?;
        let sched_obj = json!({
            "kind": sched.kind.as_str(),
            "interval": sched.interval,
            "weekdays": sched.weekdays,
            "monthDay": sched.month_day,
            "times": sched.times,
            "period": sched.period.as_str(),
            "words": schedule_label,
        });

        out.push(json!({
            "id": id,
            "valid": true,
            "schedule": sched_obj,
            "scheduleLabel": schedule_label,
            "streak": st.current,
            "bestStreak": st.longest,
            "streakUnit": st.unit.as_str(),
            "completionRate": completion_rate,
            "completedToday": completed_today,
            "last14Days": last14,
            "scheduledDates": scheduled_dates,
            "start": date_of(st.start),
        }));
    }

    Ok(json!({
        "date": date_of(today),
        "habits": out,
    }))
}

pub fn cmd_tick(lower: &mut LowerCache, nb: &Habits) -> ApiResult<Value> {
    let t = ui_strings();
    if nb.habits.iter().all(|h| h.archived) {
        return Ok(json!(t.no_habits));
    }
    // What was done on other days takes nothing off the list: only today is read.
    let marks = marks_on(lower, nb, &brulion::today()?)?;
    let open: Vec<(usize, &Habit)> = nb
        .habits
        .iter()
        .enumerate()
        .filter(|(idx, h)| h.valid() && !h.paused && marks.get(idx) != Some(&Mark::Done))
        .collect();
    if open.is_empty() {
        return Ok(json!(t.all_done));
    }
    let names: Vec<String> = open.iter().map(|(_, h)| h.name.clone()).collect();
    let Some(chosen) = brulion::choose(t.which_habit, &names)? else {
        return Ok(Value::Null);
    };
    let Some(&(idx, h)) = open.iter().find(|(_, h)| h.name == chosen) else {
        return Ok(Value::Null);
    };
    let date = brulion::today()?;
    let Some(res) = set_check(
        lower,
        Some(nb),
        Some(idx),
        &h.write_name,
        h.is_page,
        &date,
        Mark::Done,
    )?
    else {
        return Ok(json!({ "message": t.not_saved, "tone": "error" }));
    };
    if !res.changed {
        return Ok(Value::Null);
    }
    check_message(&h.name, h.is_page, &date, Mark::Done, res.before)
}

/// Resolves the default page where a new habit block is appended (first active block habit's page,
/// else `Nawyki` / `Habits`, avoiding extension/plugin pages).
fn default_habits_page(nb: &Habits, lang: &str) -> ApiResult<(String, String)> {
    let w = written_for(lang);
    let mut page = w.page.to_string();
    let mut title2 = w.page.to_string();
    if let Some(named) = brulion::page(&page)? {
        let is_ext_page = named
            .get("tags")
            .and_then(Value::as_array)
            .is_some_and(|tags| {
                tags.iter().any(|tag| {
                    matches!(
                        tag.as_str(),
                        Some("extension" | "rozszerzenie" | "plugin" | "wtyczka")
                    )
                })
            });
        if is_ext_page {
            page = w.list_page.to_string();
            title2 = w.list_page.to_string();
        }
    }
    for h in &nb.habits {
        if !h.is_page && !h.archived {
            page = h.path.strip_suffix(".md").unwrap_or(&h.path).to_string();
            title2 = brulion::page(&page)?
                .and_then(|p| p.get("name").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_else(|| page.clone());
            break;
        }
    }
    Ok((page, title2))
}

fn cmd_add_non_interactive(
    lower: &mut LowerCache,
    args: &Value,
    mut refresh_notebook: impl FnMut(&mut LowerCache) -> ApiResult<Rc<Habits>>,
) -> ApiResult<Value> {
    let t = ui_strings();
    let write_lang = match effective_write_lang(args) {
        Ok(l) => l,
        Err((code, msg)) => {
            let mut o = err_json(code, msg);
            o.as_object_mut()
                .unwrap()
                .insert("created".into(), json!(false));
            return Ok(o);
        }
    };
    let w = written_for(&write_lang);

    let raw_name = match args.get("name") {
        Some(Value::String(s)) => s.as_str(),
        _ => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": "bad_argument",
                "message": t.no_name,
            }));
        }
    };
    if has_line_break(raw_name) {
        return Ok(json!({
            "ok": false,
            "created": false,
            "error": "bad_argument",
            "message": t.no_name,
        }));
    }

    // Optional `tag` / `tags`
    let mut extra_tags: Vec<String> = Vec::new();
    for key in ["tag", "tags"] {
        if let Some(v) = args.get(key) {
            match parse_tags_value(v) {
                Ok(parsed) => {
                    for tag in parsed {
                        if !extra_tags.iter().any(|e| e.eq_ignore_ascii_case(&tag)) {
                            extra_tags.push(tag);
                        }
                    }
                }
                Err(msg) => {
                    return Ok(json!({
                        "ok": false,
                        "created": false,
                        "error": "bad_argument",
                        "message": msg,
                    }));
                }
            }
        }
    }

    let combined_raw = if extra_tags.is_empty() {
        simplify(raw_name)
    } else {
        append_tags_to_name(raw_name, &extra_tags)
    };
    let clean = brulion::plain(&combined_raw)?;
    if clean.is_empty() {
        return Ok(json!({
            "ok": false,
            "created": false,
            "error": "bad_argument",
            "message": t.no_name,
        }));
    }
    let plain_key = lower.key_of(&clean)?;
    let tags = lower.non_check_tags_in(&combined_raw)?;
    let written_name = if tags.is_empty() {
        clean.clone()
    } else {
        combined_raw
    };

    // Schedule: explicit text, structured HabitsCreateParams, or default every-day in `write_lang`.
    let schedule_words = match resolve_schedule_arg(args, &write_lang, t) {
        Ok(Some(s)) => s,
        Ok(None) => w.every_day.to_string(),
        Err((code, msg)) => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": code,
                "message": msg,
            }));
        }
    };

    // Optional `property`: `"habit"` (default per docs/SYNTAX.md) or `"nawyk"`.
    let prop_key = match args.get("property") {
        None | Some(Value::Null) => "habit",
        Some(Value::String(s)) if s.eq_ignore_ascii_case("habit") => "habit",
        Some(Value::String(s)) if s.eq_ignore_ascii_case("nawyk") => "nawyk",
        _ => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": "bad_argument",
                "message": "property must be \"habit\" or \"nawyk\"",
            }));
        }
    };

    // Optional `start`
    let start_date: Option<String> = match args.get("start") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.trim().is_empty() => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if day_of(trimmed).is_none() {
                return Ok(json!({
                    "ok": false,
                    "created": false,
                    "error": "bad_argument",
                    "message": fmt_str(t.bad_date, trimmed),
                }));
            }
            Some(trimmed.to_string())
        }
        other => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": "bad_argument",
                "message": fmt_str(t.bad_date, &value_as_display_str(other)),
            }));
        }
    };

    // Optional `kind`, `goal` / `targetValue`, `unit`, `icon`.
    let kind_is_boolean = args
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|k| k.eq_ignore_ascii_case("boolean"));
    let kind_is_numeric = args
        .get("kind")
        .and_then(Value::as_str)
        .is_some_and(|k| k.eq_ignore_ascii_case("numeric"));
    if let Some(Value::String(k)) = args.get("kind")
        && !k.is_empty()
        && !k.eq_ignore_ascii_case("boolean")
        && !k.eq_ignore_ascii_case("numeric")
    {
        return Ok(json!({
            "ok": false,
            "created": false,
            "error": "bad_argument",
            "message": format!("unknown habit kind \"{k}\""),
        }));
    }

    let raw_goal = args
        .get("goal")
        .or_else(|| args.get("targetValue"))
        .or_else(|| args.get("target_value"));
    let goal_val: Option<f64> = match raw_goal {
        None | Some(Value::Null) => {
            if kind_is_numeric {
                Some(1.0)
            } else {
                None
            }
        }
        Some(Value::Number(n)) => {
            let Some(f) = n.as_f64().filter(|f| f.is_finite() && *f > 0.0) else {
                return Ok(json!({
                    "ok": false,
                    "created": false,
                    "error": "bad_argument",
                    "message": "goal must be a positive number",
                }));
            };
            if kind_is_boolean { None } else { Some(f) }
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": "bad_argument",
                "message": "goal must be a positive number",
            }));
        }
    };

    let unit_val: Option<String> = match args.get("unit") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if has_line_break(s) {
                return Ok(json!({
                    "ok": false,
                    "created": false,
                    "error": "bad_argument",
                    "message": "unit cannot contain line breaks",
                }));
            }
            let trimmed = s.trim();
            if trimmed.is_empty() || kind_is_boolean {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": "bad_argument",
                "message": "unit must be a string",
            }));
        }
    };

    let icon_val: Option<String> = match args.get("icon") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if has_line_break(s) {
                return Ok(json!({
                    "ok": false,
                    "created": false,
                    "error": "bad_argument",
                    "message": "icon cannot contain line breaks",
                }));
            }
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": "bad_argument",
                "message": "icon must be a string",
            }));
        }
    };

    let section_val: Option<String> = match args.get("section") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if has_line_break(s) {
                return Ok(json!({
                    "ok": false,
                    "created": false,
                    "error": "bad_argument",
                    "message": "section cannot contain line breaks",
                }));
            }
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": "bad_argument",
                "message": "section must be a string",
            }));
        }
    };

    // Deduplicate against active definitions (exact identity AND canonical/shown name).
    let nb = refresh_notebook(lower)?;
    if nb.has_active_conflict(lower, None, &plain_key, &tags, true)? {
        return Ok(json!({
            "ok": false,
            "created": false,
            "error": "duplicate_habit",
            "message": t.taken,
            "name": written_name,
        }));
    }

    // Resolve target page and verify it is not encrypted.
    let (page, title2, path) = match args.get("page") {
        Some(Value::String(raw_page)) if !raw_page.trim().is_empty() => {
            let raw_page = raw_page.trim();
            if has_line_break(raw_page) {
                return Ok(json!({
                    "ok": false,
                    "created": false,
                    "error": "bad_argument",
                    "message": "page cannot contain line breaks",
                }));
            }
            if page_is_encrypted(raw_page)? {
                return Ok(json!({
                    "ok": false,
                    "created": false,
                    "error": "encrypted",
                    "message": fmt_str(t.encrypted_note, raw_page),
                }));
            }
            let page_no_ext = raw_page.strip_suffix(".md").unwrap_or(raw_page).to_string();
            if let Some(existing) = brulion::page(&page_no_ext)? {
                let p = existing
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{page_no_ext}.md"));
                let title = existing
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| page_no_ext.clone());
                let page_rel = p.strip_suffix(".md").unwrap_or(&p).to_string();
                (page_rel, title, p)
            } else {
                let p = if raw_page.ends_with(".md") {
                    raw_page.to_string()
                } else {
                    format!("{page_no_ext}.md")
                };
                (page_no_ext.clone(), page_no_ext, p)
            }
        }
        None | Some(Value::Null) | Some(Value::String(_)) => {
            let (p, title) = default_habits_page(&nb, &write_lang)?;
            if page_is_encrypted(&p)? {
                return Ok(json!({
                    "ok": false,
                    "created": false,
                    "error": "encrypted",
                    "message": fmt_str(t.encrypted_note, &p),
                }));
            }
            let full_path = format!("{p}.md");
            (p, title, full_path)
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "created": false,
                "error": "bad_argument",
                "message": "page must be a string",
            }));
        }
    };

    // Build docs/SYNTAX.md Markdown block.
    let mut block_lines = vec![
        format!("- {written_name}"),
        format!("  {prop_key}:: {schedule_words}"),
    ];
    if let Some(start) = &start_date {
        block_lines.push(format!("  start:: {start}"));
    }
    if let Some(g) = goal_val {
        block_lines.push(format!("  goal:: {}", format_goal_number(g)));
    }
    if let Some(u) = &unit_val {
        block_lines.push(format!("  unit:: {u}"));
    }
    if let Some(ic) = &icon_val {
        block_lines.push(format!("  icon:: {ic}"));
    }
    let block_md = block_lines.join("\n");

    let write_res = if let Some(section) = &section_val {
        let before = brulion::read(&path)?.unwrap_or_default();
        let after = insert_habit_in_section(&before, section, &block_md);
        let write_target = if brulion::page(&path)?.is_some() {
            path.as_str()
        } else {
            page.as_str()
        };
        brulion::write(write_target, &after).map(|_| ())
    } else {
        brulion::append_to_page(&page, &block_md)
    };

    if let Err(err) = write_res {
        let (code, msg) = classify_write_error(&err, t);
        return Ok(json!({
            "ok": false,
            "created": false,
            "error": code,
            "message": msg,
        }));
    }

    // Re-read definitions (cheap — never scans check history) so we return the indexed habit DTO.
    let ui_lang = ui_language();
    let refreshed = refresh_notebook(lower)?;
    let habit_val = if let Some(&idx) = refreshed
        .by_identity
        .get(&(plain_key.clone(), tags.clone()))
    {
        habit_meta_json(ui_lang, &refreshed.habits[idx])?
    } else {
        // Dry-run host does not update the index: build the exact DTO from what we wrote.
        let id_key = lower.key_of(&written_name)?;
        let sched = lower.parse_schedule_cached(&schedule_words)?;
        let synthetic = Habit {
            id: habit_id(&id_key),
            name: clean,
            write_name: written_name,
            key: plain_key,
            tags,
            schedule_text: schedule_words,
            schedule: sched,
            start: start_date.as_deref().and_then(day_of),
            goal: goal_val,
            unit: unit_val,
            icon: icon_val,
            paused: false,
            archived: false,
            path: path.clone(),
            line: 0,
            reference: String::new(),
            is_page: false,
            duplicate: false,
        };
        habit_meta_json(ui_lang, &synthetic)?
    };

    Ok(json!({
        "ok": true,
        "created": true,
        "page": page,
        "path": path,
        "habit": habit_val,
        "message": fmt_str(t.added, &title2),
    }))
}

pub fn cmd_add(
    lower: &mut LowerCache,
    ctx: &Value,
    mut refresh_notebook: impl FnMut(&mut LowerCache) -> ApiResult<Rc<Habits>>,
) -> ApiResult<Value> {
    if let Some(args) = add_structured_args(ctx) {
        return cmd_add_non_interactive(lower, args, refresh_notebook);
    }

    let t = ui_strings();
    let w = written();
    let mut name = String::new();
    let mut schedule = String::new();
    let mut why: Option<&'static str> = None;

    loop {
        let title = match why {
            Some(reason) => format!("{}\n{reason}", t.new_habit),
            None => t.new_habit.to_string(),
        };
        let fields = json!([
            {
                "key": "name",
                "label": t.name,
                "kind": "text",
                "value": name,
                "placeholder": t.name_placeholder,
            },
            {
                "key": "schedule",
                "label": t.how_often,
                "kind": "text",
                "value": schedule,
                "placeholder": t.schedule_placeholder,
            },
        ]);
        let Some(answer) = brulion::form(&title, fields)? else {
            return Ok(Value::Null);
        };
        name = value_as_display_str(answer.get("name"));
        schedule = value_as_display_str(answer.get("schedule"));
        let clean = brulion::plain(&name)?;
        let tags = lower.non_check_tags_in(&name)?;
        let mut words = simplify(&schedule);
        let nb = refresh_notebook(lower)?;

        if clean.is_empty() {
            why = Some(t.no_name);
        } else if nb.has_identity(&lower.key_of(&clean)?, &tags) {
            why = Some(t.taken);
        } else if !words.is_empty() && parse_schedule(&words)?.is_none() {
            why = Some(t.schedule_not_understood);
        } else {
            let lang = brulion::lang().unwrap_or_default();
            let (page, title2) = default_habits_page(&nb, &lang)?;
            if words.is_empty() {
                words = w.every_day.to_string();
            }
            let written_name = if tags.is_empty() {
                clean
            } else {
                simplify(&name)
            };
            brulion::append_to_page(&page, &format!("- {written_name}\n  habit:: {words}"))?;
            return Ok(json!({
                "message": fmt_str(t.added, &title2),
                "tone": "success",
                "button": { "label": t.open, "page": page },
            }));
        }
    }
}

/// Updates an existing habit definition in place (rename, schedule, start, goal, unit, icon,
/// tag, pause/resume, archive/unarchive), preserving surrounding Markdown intact.
pub fn cmd_update(
    lower: &mut LowerCache,
    ctx: &Value,
    mut refresh_notebook: impl FnMut(&mut LowerCache) -> ApiResult<Rc<Habits>>,
) -> ApiResult<Value> {
    let t = ui_strings();
    let args = mutation_args(ctx);
    let write_lang = match effective_write_lang(args) {
        Ok(l) => l,
        Err((code, msg)) => {
            let mut o = err_json(code, msg);
            o.as_object_mut()
                .unwrap()
                .insert("updated".into(), json!(false));
            return Ok(o);
        }
    };

    let target_id = args
        .get("id")
        .or_else(|| args.get("habitId"))
        .or_else(|| args.get("habit_id"))
        .and_then(Value::as_str);
    let target_ref = args
        .get("ref")
        .or_else(|| args.get("reference"))
        .and_then(Value::as_str);
    let explicit_target_name = args
        .get("target")
        .or_else(|| args.get("currentName"))
        .or_else(|| args.get("oldName"))
        .and_then(Value::as_str);
    let name_arg = args.get("name").and_then(Value::as_str);
    let new_name_arg = args
        .get("newName")
        .or_else(|| args.get("new_name"))
        .or_else(|| args.get("rename"))
        .and_then(Value::as_str);

    let has_explicit_selector =
        target_id.is_some() || target_ref.is_some() || explicit_target_name.is_some();

    let lookup_name = if has_explicit_selector {
        explicit_target_name
    } else {
        name_arg
    };
    let rename_to: Option<&str> = if has_explicit_selector {
        new_name_arg.or(name_arg)
    } else {
        new_name_arg
    };

    // Parse optional disambiguating tag vs updated tag set.
    let explicit_disambig_val = args.get("currentTag").or_else(|| args.get("targetTag"));
    let explicit_new_tag_val = args
        .get("newTag")
        .or_else(|| args.get("new_tag"))
        .or_else(|| args.get("newTags"))
        .or_else(|| args.get("new_tags"))
        .or_else(|| args.get("setTags"));
    let generic_tag_val = args.get("tag").or_else(|| args.get("tags"));

    let mut disambig_tags: BTreeSet<String> = BTreeSet::new();
    if let Some(v) = explicit_disambig_val {
        match parse_tags_value(v) {
            Ok(list) => {
                disambig_tags = lower.non_check_tags(&list)?;
            }
            Err(msg) => {
                return Ok(json!({
                    "ok": false,
                    "updated": false,
                    "error": "bad_argument",
                    "message": msg,
                }));
            }
        }
    }

    let nb = refresh_notebook(lower)?;

    // Determine target habit and whether `tag`/`tags` was disambiguation or an update.
    let mut tag_update: Option<Vec<String>> = None;
    if let Some(v) = explicit_new_tag_val {
        match parse_tags_value(v) {
            Ok(list) => tag_update = Some(list),
            Err(msg) => {
                return Ok(json!({
                    "ok": false,
                    "updated": false,
                    "error": "bad_argument",
                    "message": msg,
                }));
            }
        }
    }

    let lookup_result = if has_explicit_selector {
        if tag_update.is_none()
            && let Some(v) = generic_tag_val
        {
            match parse_tags_value(v) {
                Ok(list) => tag_update = Some(list),
                Err(msg) => {
                    return Ok(json!({
                        "ok": false,
                        "updated": false,
                        "error": "bad_argument",
                        "message": msg,
                    }));
                }
            }
        }
        nb.find_for_mutation(lower, target_id, target_ref, lookup_name, &disambig_tags)?
    } else if explicit_new_tag_val.is_some() || explicit_disambig_val.is_some() {
        if explicit_disambig_val.is_none()
            && let Some(v) = generic_tag_val
        {
            match parse_tags_value(v) {
                Ok(list) => disambig_tags = lower.non_check_tags(&list)?,
                Err(msg) => {
                    return Ok(json!({
                        "ok": false,
                        "updated": false,
                        "error": "bad_argument",
                        "message": msg,
                    }));
                }
            }
        }
        nb.find_for_mutation(lower, None, None, lookup_name, &disambig_tags)?
    } else if let Some(v) = generic_tag_val {
        match parse_tags_value(v) {
            Ok(list) if !list.is_empty() => {
                let candidate_tags = lower.non_check_tags(&list)?;
                match nb.find_for_mutation(lower, None, None, lookup_name, &candidate_tags)? {
                    HabitLookup::Found(idx) => HabitLookup::Found(idx),
                    HabitLookup::Ambiguous(m) => HabitLookup::Ambiguous(m),
                    HabitLookup::NotFound => {
                        tag_update = Some(list);
                        nb.find_for_mutation(lower, None, None, lookup_name, &BTreeSet::new())?
                    }
                }
            }
            Ok(empty_list) => {
                // Explicit `tag: null` / `tag: ""` / `tags: []` clears tags.
                tag_update = Some(empty_list);
                nb.find_for_mutation(lower, None, None, lookup_name, &BTreeSet::new())?
            }
            Err(msg) => {
                return Ok(json!({
                    "ok": false,
                    "updated": false,
                    "error": "bad_argument",
                    "message": msg,
                }));
            }
        }
    } else {
        nb.find_for_mutation(lower, None, None, lookup_name, &BTreeSet::new())?
    };

    let target_idx = match lookup_result {
        HabitLookup::Found(idx) => idx,
        HabitLookup::NotFound => {
            let label = target_id.or(target_ref).or(lookup_name).unwrap_or("");
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "habit_not_found",
                "message": fmt_str(t.no_such_habit, label),
            }));
        }
        HabitLookup::Ambiguous(matches) => {
            let label = lookup_name.or(target_id).unwrap_or("");
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "ambiguous_habit",
                "message": fmt_str(t.ambiguous_habit, label),
                "matches": matches,
            }));
        }
    };

    let target = &nb.habits[target_idx];
    if is_encrypted_path(&target.path) {
        return Ok(json!({
            "ok": false,
            "updated": false,
            "error": "encrypted",
            "message": fmt_str(t.encrypted_note, &target.path),
        }));
    }

    // Validate rename + tag changes.
    let mut final_write_name: Option<String> = None;
    if let Some(new_raw) = rename_to {
        if has_line_break(new_raw) {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "bad_argument",
                "message": t.no_name,
            }));
        }
        let cleaned_plain = brulion::plain(new_raw)?;
        if cleaned_plain.is_empty() {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "bad_argument",
                "message": t.no_name,
            }));
        }
        let candidate = if let Some(ref new_tags) = tag_update {
            let base = strip_inline_tags_from_name(new_raw);
            append_tags_to_name(&base, new_tags)
        } else {
            simplify(new_raw)
        };
        if candidate != target.write_name {
            final_write_name = Some(candidate);
        }
    } else if let Some(ref new_tags) = tag_update {
        let base = strip_inline_tags_from_name(&target.write_name);
        let candidate = append_tags_to_name(&base, new_tags);
        if candidate != target.write_name {
            final_write_name = Some(candidate);
        }
    }

    if target.is_page && final_write_name.is_some() {
        return Ok(json!({
            "ok": false,
            "updated": false,
            "error": "page_habit_rename_unsupported",
            "message": t.page_habit_rename_unsupported,
        }));
    }

    // Parse schedule update if requested.
    let new_schedule = match resolve_schedule_arg(args, &write_lang, t) {
        Ok(s) => s,
        Err((code, msg)) => {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": code,
                "message": msg,
            }));
        }
    };

    // Parse `start` patch.
    let start_patch = match args.get("start") {
        None => PropPatch::Keep,
        Some(Value::Null) => PropPatch::Clear,
        Some(Value::String(s)) if s.trim().is_empty() => PropPatch::Clear,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if day_of(trimmed).is_none() {
                return Ok(json!({
                    "ok": false,
                    "updated": false,
                    "error": "bad_argument",
                    "message": fmt_str(t.bad_date, trimmed),
                }));
            }
            PropPatch::Set(trimmed.to_string())
        }
        other => {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "bad_argument",
                "message": fmt_str(t.bad_date, &value_as_display_str(other)),
            }));
        }
    };

    // Parse `kind`, `goal` / `targetValue`, `unit`, `icon`.
    let kind_val = args.get("kind").and_then(Value::as_str);
    if let Some(k) = kind_val
        && !k.is_empty()
        && !k.eq_ignore_ascii_case("boolean")
        && !k.eq_ignore_ascii_case("numeric")
    {
        return Ok(json!({
            "ok": false,
            "updated": false,
            "error": "bad_argument",
            "message": format!("unknown habit kind \"{k}\""),
        }));
    }
    let switching_to_boolean = kind_val.is_some_and(|k| k.eq_ignore_ascii_case("boolean"));
    let switching_to_numeric = kind_val.is_some_and(|k| k.eq_ignore_ascii_case("numeric"));

    let raw_goal = args
        .get("goal")
        .or_else(|| args.get("targetValue"))
        .or_else(|| args.get("target_value"));
    let goal_patch = if switching_to_boolean {
        PropPatch::Clear
    } else {
        match raw_goal {
            None => {
                if switching_to_numeric && target.goal.is_none() {
                    PropPatch::Set("1".to_string())
                } else {
                    PropPatch::Keep
                }
            }
            Some(Value::Null) => PropPatch::Clear,
            Some(Value::Number(n)) => {
                let Some(f) = n.as_f64().filter(|f| f.is_finite() && *f > 0.0) else {
                    return Ok(json!({
                        "ok": false,
                        "updated": false,
                        "error": "bad_argument",
                        "message": "goal must be a positive number",
                    }));
                };
                PropPatch::Set(format_goal_number(f))
            }
            _ => {
                return Ok(json!({
                    "ok": false,
                    "updated": false,
                    "error": "bad_argument",
                    "message": "goal must be a positive number",
                }));
            }
        }
    };

    let unit_patch = if switching_to_boolean {
        PropPatch::Clear
    } else {
        match args.get("unit") {
            None => PropPatch::Keep,
            Some(Value::Null) => PropPatch::Clear,
            Some(Value::String(s)) => {
                if has_line_break(s) {
                    return Ok(json!({
                        "ok": false,
                        "updated": false,
                        "error": "bad_argument",
                        "message": "unit cannot contain line breaks",
                    }));
                }
                let trimmed = s.trim();
                if trimmed.is_empty() {
                    PropPatch::Clear
                } else {
                    PropPatch::Set(trimmed.to_string())
                }
            }
            _ => {
                return Ok(json!({
                    "ok": false,
                    "updated": false,
                    "error": "bad_argument",
                    "message": "unit must be a string",
                }));
            }
        }
    };

    let icon_patch = match args.get("icon") {
        None => PropPatch::Keep,
        Some(Value::Null) => PropPatch::Clear,
        Some(Value::String(s)) => {
            if has_line_break(s) {
                return Ok(json!({
                    "ok": false,
                    "updated": false,
                    "error": "bad_argument",
                    "message": "icon cannot contain line breaks",
                }));
            }
            let trimmed = s.trim();
            if trimmed.is_empty() {
                PropPatch::Clear
            } else {
                PropPatch::Set(trimmed.to_string())
            }
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "bad_argument",
                "message": "icon must be a string",
            }));
        }
    };

    let paused_patch = match args.get("paused") {
        None => PropPatch::Keep,
        Some(Value::Null) => PropPatch::Clear,
        Some(Value::Bool(b)) => PropPatch::Set(*b),
        _ => {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "bad_argument",
                "message": "paused must be a boolean",
            }));
        }
    };

    let archived_patch = match args.get("archived") {
        None => PropPatch::Keep,
        Some(Value::Null) => PropPatch::Clear,
        Some(Value::Bool(b)) => PropPatch::Set(*b),
        _ => {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "bad_argument",
                "message": "archived must be a boolean",
            }));
        }
    };

    let will_be_archived = match archived_patch {
        PropPatch::Keep => target.archived,
        PropPatch::Set(b) => b,
        PropPatch::Clear => false,
    };

    // Collision check against other active habits (on rename, tag change, or unarchive).
    let resulting_write_name = final_write_name
        .clone()
        .unwrap_or_else(|| target.write_name.clone());
    let resulting_plain = brulion::plain(&resulting_write_name)?;
    let resulting_key = lower.key_of(&resulting_plain)?;
    let resulting_tags = lower.non_check_tags_in(&resulting_write_name)?;
    if !will_be_archived
        && (final_write_name.is_some() || target.archived)
        && nb.has_active_conflict(
            lower,
            Some(target_idx),
            &resulting_key,
            &resulting_tags,
            false,
        )?
    {
        return Ok(json!({
            "ok": false,
            "updated": false,
            "error": "duplicate_habit",
            "message": t.taken,
            "name": resulting_write_name,
        }));
    }

    let Some(before) = brulion::read(&target.path)? else {
        return Ok(json!({
            "ok": false,
            "updated": false,
            "error": "habit_not_found",
            "message": fmt_str(t.no_such_habit, &target.name),
        }));
    };

    let patch = HabitEditPatch {
        new_write_name: final_write_name,
        schedule: new_schedule,
        start: start_patch,
        goal: goal_patch,
        unit: unit_patch,
        icon: icon_patch,
        paused: paused_patch,
        archived: archived_patch,
    };

    let edited_res = if target.is_page {
        update_page_habit_in_text(&before, &patch)
    } else {
        let line = usize::try_from(target.line).map_err(|_| "invalid line number".to_string())?;
        update_block_habit_in_text(&before, line, &patch)
    };

    let after = match edited_res {
        Ok(text) => text,
        Err(EditError::UnsupportedFrontmatter) => {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "unsupported_frontmatter",
                "message": t.unsupported_frontmatter,
            }));
        }
        Err(EditError::LineOutOfRange | EditError::NotEditableDefinition) => {
            return Ok(json!({
                "ok": false,
                "updated": false,
                "error": "not_editable",
                "message": t.unsupported_frontmatter,
            }));
        }
    };

    let changed = after != before;
    if changed && let Err(err) = brulion::write(&target.path, &after) {
        let (code, msg) = classify_write_error(&err, t);
        return Ok(json!({
            "ok": false,
            "updated": false,
            "error": code,
            "message": msg,
        }));
    }

    let target_path = target.path.clone();
    let target_line = target.line;
    let target_is_page = target.is_page;
    let page = target_path
        .strip_suffix(".md")
        .unwrap_or(&target_path)
        .to_string();

    let ui_lang = ui_language();
    let refreshed = refresh_notebook(lower)?;
    let updated_habit = refreshed
        .habits
        .iter()
        .find(|h| h.path == target_path && h.line == target_line && h.is_page == target_is_page);
    let habit_val = if let Some(h) = updated_habit {
        habit_meta_json(ui_lang, h)?
    } else {
        let id_key = lower.key_of(&resulting_write_name)?;
        let sched_text = patch
            .schedule
            .as_deref()
            .unwrap_or(&nb.habits[target_idx].schedule_text)
            .to_string();
        let sched = lower.parse_schedule_cached(&sched_text)?;
        let synthetic = Habit {
            id: habit_id(&id_key),
            name: if resulting_tags.is_empty() {
                resulting_plain
            } else {
                resulting_write_name.clone()
            },
            write_name: resulting_write_name,
            key: resulting_key,
            tags: resulting_tags,
            schedule_text: sched_text,
            schedule: sched,
            start: match &patch.start {
                PropPatch::Keep => nb.habits[target_idx].start,
                PropPatch::Clear => None,
                PropPatch::Set(s) => day_of(s),
            },
            goal: match &patch.goal {
                PropPatch::Keep => nb.habits[target_idx].goal,
                PropPatch::Clear => None,
                PropPatch::Set(s) => s.parse().ok(),
            },
            unit: match &patch.unit {
                PropPatch::Keep => nb.habits[target_idx].unit.clone(),
                PropPatch::Clear => None,
                PropPatch::Set(s) => Some(s.clone()),
            },
            icon: match &patch.icon {
                PropPatch::Keep => nb.habits[target_idx].icon.clone(),
                PropPatch::Clear => None,
                PropPatch::Set(s) => Some(s.clone()),
            },
            paused: match patch.paused {
                PropPatch::Keep => nb.habits[target_idx].paused,
                PropPatch::Clear => false,
                PropPatch::Set(b) => b,
            },
            archived: will_be_archived,
            path: target_path.clone(),
            line: target_line,
            reference: nb.habits[target_idx].reference.clone(),
            is_page: target_is_page,
            duplicate: false,
        };
        habit_meta_json(ui_lang, &synthetic)?
    };

    Ok(json!({
        "ok": true,
        "updated": true,
        "changed": changed,
        "page": page,
        "path": target_path,
        "habit": habit_val,
    }))
}

/// Removes (or archives when `archive: true` / `mode: "archive"`) a habit definition cleanly from
/// its defining note without corrupting surrounding Markdown blocks, nested lists, or other habits.
pub fn cmd_delete(
    lower: &mut LowerCache,
    ctx: &Value,
    mut refresh_notebook: impl FnMut(&mut LowerCache) -> ApiResult<Rc<Habits>>,
) -> ApiResult<Value> {
    let t = ui_strings();
    let args = mutation_args(ctx);

    let target_id = args
        .get("id")
        .or_else(|| args.get("habitId"))
        .or_else(|| args.get("habit_id"))
        .and_then(Value::as_str);
    let target_ref = args
        .get("ref")
        .or_else(|| args.get("reference"))
        .and_then(Value::as_str);
    let target_name = args
        .get("name")
        .or_else(|| args.get("target"))
        .and_then(Value::as_str);

    let mut disambig_tags: BTreeSet<String> = BTreeSet::new();
    if let Some(v) = args.get("tag").or_else(|| args.get("tags")) {
        match parse_tags_value(v) {
            Ok(list) => disambig_tags = lower.non_check_tags(&list)?,
            Err(msg) => {
                return Ok(json!({
                    "ok": false,
                    "deleted": false,
                    "error": "bad_argument",
                    "message": msg,
                }));
            }
        }
    }

    let archive_mode = args
        .get("archive")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || args
            .get("mode")
            .and_then(Value::as_str)
            .is_some_and(|m| m.eq_ignore_ascii_case("archive"));

    let nb = refresh_notebook(lower)?;
    let target_idx =
        match nb.find_for_mutation(lower, target_id, target_ref, target_name, &disambig_tags)? {
            HabitLookup::Found(idx) => idx,
            HabitLookup::NotFound => {
                let label = target_id.or(target_ref).or(target_name).unwrap_or("");
                return Ok(json!({
                    "ok": false,
                    "deleted": false,
                    "error": "habit_not_found",
                    "message": fmt_str(t.no_such_habit, label),
                }));
            }
            HabitLookup::Ambiguous(matches) => {
                let label = target_name.or(target_id).unwrap_or("");
                return Ok(json!({
                    "ok": false,
                    "deleted": false,
                    "error": "ambiguous_habit",
                    "message": fmt_str(t.ambiguous_habit, label),
                    "matches": matches,
                }));
            }
        };

    let target = &nb.habits[target_idx];
    if is_encrypted_path(&target.path) {
        return Ok(json!({
            "ok": false,
            "deleted": false,
            "error": "encrypted",
            "message": fmt_str(t.encrypted_note, &target.path),
        }));
    }

    let Some(before) = brulion::read(&target.path)? else {
        return Ok(json!({
            "ok": false,
            "deleted": false,
            "error": "habit_not_found",
            "message": fmt_str(t.no_such_habit, &target.name),
        }));
    };

    let edited_res = if archive_mode {
        let patch = HabitEditPatch {
            archived: PropPatch::Set(true),
            ..HabitEditPatch::default()
        };
        if target.is_page {
            update_page_habit_in_text(&before, &patch)
        } else {
            let line =
                usize::try_from(target.line).map_err(|_| "invalid line number".to_string())?;
            update_block_habit_in_text(&before, line, &patch)
        }
    } else if target.is_page {
        delete_page_habit_in_text(&before)
    } else {
        let line = usize::try_from(target.line).map_err(|_| "invalid line number".to_string())?;
        delete_block_habit_in_text(&before, line)
    };

    let after = match edited_res {
        Ok(text) => text,
        Err(EditError::UnsupportedFrontmatter) => {
            return Ok(json!({
                "ok": false,
                "deleted": false,
                "error": "unsupported_frontmatter",
                "message": t.unsupported_frontmatter,
            }));
        }
        Err(EditError::LineOutOfRange | EditError::NotEditableDefinition) => {
            return Ok(json!({
                "ok": false,
                "deleted": false,
                "error": "not_editable",
                "message": t.unsupported_frontmatter,
            }));
        }
    };

    if after != before
        && let Err(err) = brulion::write(&target.path, &after)
    {
        let (code, msg) = classify_write_error(&err, t);
        return Ok(json!({
            "ok": false,
            "deleted": false,
            "error": code,
            "message": msg,
        }));
    }

    let page = target
        .path
        .strip_suffix(".md")
        .unwrap_or(&target.path)
        .to_string();

    Ok(json!({
        "ok": true,
        "deleted": true,
        "archived": archive_mode,
        "habitId": target.id,
        "name": target.name,
        "page": page,
        "path": target.path,
    }))
}

#[cfg(test)]
mod stats_tests {
    use super::*;

    #[test]
    fn schedule_from_spec_covers_all_kinds_and_rejects_unknown() {
        assert_eq!(
            schedule_from_spec(&json!({ "kind": "daily" })),
            Some(Schedule {
                kind: ScheduleKind::Days,
                interval: 1,
                ..Schedule::default()
            })
        );
        assert_eq!(
            schedule_from_spec(&json!({ "kind": "everyNDays", "interval": 3 })),
            Some(Schedule {
                kind: ScheduleKind::Days,
                interval: 3,
                ..Schedule::default()
            })
        );
        assert_eq!(
            schedule_from_spec(&json!({ "kind": "weekdays", "weekdays": [5, 1, 5, 9] })),
            Some(Schedule {
                kind: ScheduleKind::Weekdays,
                interval: 1,
                weekdays: vec![1, 5],
                ..Schedule::default()
            })
        );
        assert_eq!(
            schedule_from_spec(&json!({ "kind": "monthDay", "monthDay": 0, "interval": 2 })),
            Some(Schedule {
                kind: ScheduleKind::MonthDay,
                interval: 2,
                month_day: 0,
                ..Schedule::default()
            })
        );
        assert_eq!(
            schedule_from_spec(&json!({ "kind": "timesPerWeek", "targetPerWeek": 4 })),
            Some(Schedule {
                kind: ScheduleKind::Times,
                interval: 1,
                times: 4,
                period: Period::Week,
                ..Schedule::default()
            })
        );
        assert_eq!(
            schedule_from_spec(
                &json!({ "kind": "timesPerPeriod", "times": 5, "period": "month", "interval": 2 })
            ),
            Some(Schedule {
                kind: ScheduleKind::Times,
                interval: 2,
                times: 5,
                period: Period::Month,
                ..Schedule::default()
            })
        );
        assert_eq!(schedule_from_spec(&json!({ "kind": "unknown" })), None);
    }

    #[test]
    fn record_dates_list_preserves_strongest_mark_and_open_start() {
        let mut marks = Marks::default();
        record_dates_list(
            &mut marks,
            Some(&json!(["2026-12-01", "2026-12-02"])),
            Mark::Open,
        );
        record_dates_list(&mut marks, Some(&json!(["2026-12-02"])), Mark::Skipped);
        record_dates_list(&mut marks, Some(&json!(["2026-12-02"])), Mark::Done);
        record_dates_list(&mut marks, Some(&json!(["2026-12-02"])), Mark::Open);
        assert_eq!(marks.first_day(), day_of("2026-12-01"));
        assert_eq!(
            marks.days.get(&day_of("2026-12-01").unwrap()),
            Some(&Mark::Open)
        );
        assert_eq!(
            marks.days.get(&day_of("2026-12-02").unwrap()),
            Some(&Mark::Done)
        );
    }
}
