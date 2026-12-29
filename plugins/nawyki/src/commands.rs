//! Commands: `list`, `set`, `schedule` (palette: false), plus `tick` and `add` (interactive).

use std::rc::Rc;

use brulion_plugin_sdk::brulion::{self, ApiResult};
use brulion_plugin_sdk::{Map, Value, json};

use crate::dates::{date_of, day_of};
use crate::i18n::{fmt_str, simplify, ui as ui_strings, ui_language, written};
use crate::model::{Habit, MAX_GRID_DAYS, Mark, days_of, stats_of};
use crate::notebook::{Habits, LowerCache, NotebookCache, marks_on, set_check};
use crate::schedule::{ScheduleKind, format_schedule_in, parse_schedule, schedule_json};
use crate::views::check_message;

fn args_of(ctx: &Value) -> &Value {
    static EMPTY: Value = Value::Null;
    match ctx.get("args") {
        Some(v) if v.is_object() => v,
        _ => &EMPTY,
    }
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

/// One habit as `brulion-cli habit list` gives it.
fn habit_json(
    lang: &str,
    nb: &NotebookCache,
    idx: usize,
    h: &Habit,
    today: i64,
    days: i64,
    week_start: i64,
) -> ApiResult<Value> {
    let mut o = Map::new();
    o.insert("name".into(), json!(h.name));
    o.insert("key".into(), json!(h.key));
    o.insert("schedule".into(), json!(h.schedule_text));
    o.insert("valid".into(), json!(h.valid()));
    o.insert("path".into(), json!(h.path));
    o.insert("line".into(), json!(h.line));
    o.insert("ref".into(), json!(h.reference));

    if h.duplicate {
        o.insert("problem".into(), json!("duplicate"));
        return Ok(Value::Object(o));
    }
    let Some(s) = h.schedule.as_ref() else {
        o.insert("problem".into(), json!("schedule_not_understood"));
        return Ok(Value::Object(o));
    };

    let m = nb.marks_of(idx);
    let st = stats_of(h, m, today, week_start);
    o.insert("scheduleText".into(), json!(format_schedule_in(s, lang)?));
    o.insert("start".into(), json!(date_of(st.start)));
    o.insert(
        "today".into(),
        json!({
            "date": date_of(today),
            "mark": if st.today_recorded { st.today_mark.as_str() } else { "" },
            "due": st.due_today,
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
    let lang = ui_language();
    let days = parse_days_arg(args.get("days"));
    let week_start = brulion::week_start()?;
    let mut list = Vec::with_capacity(nb.habits.len());
    for (idx, h) in nb.habits.iter().enumerate() {
        list.push(habit_json(lang, nb, idx, h, today, days, week_start)?);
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
            .filter(|other| !other.duplicate)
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

pub fn cmd_tick(lower: &mut LowerCache, nb: &Habits) -> ApiResult<Value> {
    let t = ui_strings();
    if nb.habits.is_empty() {
        return Ok(json!(t.no_habits));
    }
    // What was done on other days takes nothing off the list: only today is read.
    let marks = marks_on(lower, nb, &brulion::today()?)?;
    let open: Vec<(usize, &Habit)> = nb
        .habits
        .iter()
        .enumerate()
        .filter(|(idx, h)| h.valid() && marks.get(idx) != Some(&Mark::Done))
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

pub fn cmd_add(
    lower: &mut LowerCache,
    mut refresh_notebook: impl FnMut(&mut LowerCache) -> ApiResult<Rc<Habits>>,
) -> ApiResult<Value> {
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
            // The page of the first habit defined by a block, else "Nawyki" / "Habits".
            let mut page = w.page.to_string();
            let mut title2 = w.page.to_string();
            // "Nawyki" may name this extension's own code (Rozszerzenia/Nawyki.md or Wtyczki/Nawyki.md):
            // habits never go into an extension/plugin page.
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
                if !h.is_page {
                    page = h.path.strip_suffix(".md").unwrap_or(&h.path).to_string();
                    title2 = brulion::page(&page)?
                        .and_then(|p| p.get("name").and_then(Value::as_str).map(str::to_string))
                        .unwrap_or_else(|| page.clone());
                    break;
                }
            }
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
