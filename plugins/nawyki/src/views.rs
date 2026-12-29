//! Views (`month`, `dzien`), `set` view action, and `seria` macro.

use brulion_plugin_sdk::brulion::{self, ApiResult};
use brulion_plugin_sdk::{Map, Value, json, ui};

use crate::dates::{civil, date_of, day_of, days_in_month, from_civil};
use crate::i18n::{
    UiStrings, fmt_str, fmt_two_ints, plural, simplify, ui as ui_strings, ui_for, ui_language,
};
use crate::model::{DayState, Habit, Mark, Stats, days_of, stats_of};
use crate::notebook::{Habits, LowerCache, NotebookCache, set_check};
use crate::schedule::{Period, ScheduleKind, format_schedule_in};

fn next_mark(mark: Mark) -> Mark {
    match mark {
        Mark::Done | Mark::Skipped => Mark::Open,
        Mark::Open => Mark::Done,
    }
}

fn set_args(h: &Habit, date: &str, state: Mark) -> Value {
    let mut m = Map::new();
    m.insert("name".into(), Value::String(h.write_name.clone()));
    m.insert("page".into(), Value::Bool(h.is_page));
    m.insert("date".into(), Value::String(date.to_string()));
    m.insert("state".into(), Value::String(state.as_str().to_string()));
    Value::Object(m)
}

fn action_menu_item(label: &str, args: Value) -> Value {
    let mut m = Map::new();
    m.insert("label".into(), Value::String(label.to_string()));
    m.insert("action".into(), Value::String("set".into()));
    m.insert("args".into(), args);
    Value::Object(m)
}

fn journal_menu_item(label: &str, date: &str) -> Value {
    let mut m = Map::new();
    m.insert("label".into(), Value::String(label.to_string()));
    m.insert("journal".into(), Value::String(date.to_string()));
    Value::Object(m)
}

fn def_menu_item(label: &str, h: &Habit) -> Value {
    let mut m = Map::new();
    m.insert("label".into(), Value::String(label.to_string()));
    m.insert("page".into(), Value::String(h.path.clone()));
    m.insert("line".into(), Value::Number((h.line + 1).into()));
    Value::Object(m)
}

fn day_menu(t: &UiStrings, h: &Habit, date: &str) -> Vec<Value> {
    vec![
        action_menu_item(t.done, set_args(h, date, Mark::Done)),
        action_menu_item(t.skipped, set_args(h, date, Mark::Skipped)),
        action_menu_item(t.no_check, set_args(h, date, Mark::Open)),
        journal_menu_item(t.open_days_journal, date),
        def_menu_item(t.open_definition, h),
    ]
}

fn habit_menu(t: &UiStrings, h: &Habit, today: &str) -> Vec<Value> {
    vec![
        action_menu_item(t.done_today, set_args(h, today, Mark::Done)),
        action_menu_item(t.skip_today, set_args(h, today, Mark::Skipped)),
        action_menu_item(t.no_check_today, set_args(h, today, Mark::Open)),
        def_menu_item(t.open_definition, h),
        journal_menu_item(t.open_todays_journal, today),
    ]
}

fn rate_text(st: &Stats) -> Option<String> {
    if st.expected <= 0 {
        return None;
    }
    let pct = ((st.met as f64 / st.expected as f64) * 100.0 + 0.5).floor() as i64;
    Some(format!("{pct}%"))
}

pub fn streak_line(t: &UiStrings, h: &Habit, st: &Stats) -> String {
    let forms = st.unit.forms(&t.units);
    let mut parts = vec![
        fmt_str(t.streak, &plural(st.current, forms)),
        fmt_str(t.longest, &plural(st.longest, forms)),
    ];
    if let Some(rate) = rate_text(st) {
        parts.push(fmt_str(t.completed, &rate));
    }
    if let Some(s) = h.schedule.as_ref()
        && s.kind == ScheduleKind::Times
    {
        let form = if s.interval != 1 {
            t.periods.any
        } else {
            match s.period {
                Period::Week => t.periods.week,
                Period::Month => t.periods.month,
                Period::Year => t.periods.year,
            }
        };
        parts.push(fmt_two_ints(form, st.period_done, st.period_target));
    }
    parts.join(" · ")
}

/// A view action's or a command's toast message about a check written, with its Undo button.
pub fn check_message(
    name: &str,
    is_page: bool,
    date: &str,
    state: Mark,
    before: Option<Mark>,
) -> ApiResult<Value> {
    let t = ui_strings();
    let message = match state {
        Mark::Done => {
            let tpl = if date == brulion::today()? {
                t.marked_today
            } else {
                t.marked
            };
            fmt_str(tpl, name)
        }
        Mark::Skipped => fmt_str(t.day_skipped, name),
        Mark::Open => fmt_str(t.removed, name),
    };
    Ok(json!({
        "message": message,
        "tone": if state == Mark::Done { "success" } else { "info" },
        "button": {
            "label": t.undo,
            "action": "set",
            "args": {
                "name": name,
                "page": is_page,
                "date": date,
                "state": before.unwrap_or(Mark::Open).as_str(),
            },
        },
    }))
}

fn problem_card(t: &UiStrings, h: &Habit) -> Value {
    let problem = if h.duplicate {
        t.duplicate.to_string()
    } else {
        fmt_str(t.not_understood, &h.schedule_text)
    };
    ui::card(vec![
        ui::text(&h.name),
        ui::styled_text(problem, false, None, Some("danger")),
        ui::link(&h.path, Some(t.open_definition), Some(h.line + 1)),
    ])
}

#[allow(clippy::too_many_arguments)]
fn habit_card(
    lang: &str,
    t: &UiStrings,
    nb: &NotebookCache,
    idx: usize,
    h: &Habit,
    st: &Stats,
    today: i64,
    first: i64,
    last: i64,
    week_start: i64,
) -> ApiResult<Value> {
    let m = nb.marks_of(idx);
    let today_date = date_of(today);
    let mark = if st.today_recorded {
        st.today_mark
    } else {
        Mark::Open
    };
    let states = days_of(h, m, first, last, today, week_start);
    let mut days = Map::with_capacity(states.len());
    for (i, state) in states.into_iter().enumerate() {
        let date = date_of(first + i as i64);
        let mut cell = Map::new();
        cell.insert("state".into(), Value::String(state.as_str().into()));
        if state != DayState::Future {
            cell.insert("action".into(), Value::String("set".into()));
            cell.insert("args".into(), set_args(h, &date, state.next_mark()));
            cell.insert("menu".into(), Value::Array(day_menu(t, h, &date)));
        }
        days.insert(date, Value::Object(cell));
    }
    let (y, mo, _) = civil(first);
    let sched = h
        .schedule
        .as_ref()
        .expect("habit_card requires valid habit");
    let h_menu = habit_menu(t, h, &today_date);
    Ok(ui::card(vec![
        ui::row(vec![
            ui::check(
                mark.as_str(),
                "set",
                set_args(h, &today_date, next_mark(mark)),
                Some(&h.name),
                Some(h_menu.clone()),
            ),
            ui::text(&h.name),
            ui::muted_text(format_schedule_in(sched, lang)?),
            ui::menu(h_menu, Some(t.more)),
        ]),
        ui::styled_text(streak_line(t, h, st), true, Some("flame"), None),
        ui::month(format!("{y:04}-{mo:02}"), Value::Object(days), None),
    ]))
}

/// The month shown: `params.month` `"YYYY-MM"` (none, or invalid: this month).
fn shown_month(params: &Value, ty: i64, tm: i64) -> (i64, i64) {
    if let Some(s) = params.get("month").and_then(Value::as_str) {
        let b = s.as_bytes();
        if b.len() == 7
            && b[4] == b'-'
            && b[0..4].iter().all(u8::is_ascii_digit)
            && b[5..7].iter().all(u8::is_ascii_digit)
            && let (Ok(y), Ok(m)) = (s[0..4].parse::<i64>(), s[5..7].parse::<i64>())
            && y >= 1
            && (1..=12).contains(&m)
        {
            return (y, m);
        }
    }
    (ty, tm)
}

fn on_its_page(
    t: &UiStrings,
    params: &Value,
    y: i64,
    m: i64,
    ty: i64,
    tm: i64,
    lines: Vec<Value>,
) -> ApiResult<Value> {
    if params.get("shown").and_then(Value::as_str) != Some("page") {
        return Ok(ui::column(lines));
    }
    let month_from = |k: i64| -> String {
        let n = y * 12 + (m - 1) + k;
        format!("{:04}-{:02}", n.div_euclid(12), n.rem_euclid(12) + 1)
    };
    let header = ui::header(
        t.title,
        Some(t.page_summary),
        Some(ui::run(t.add_habit, "add", Some("plus"))),
    );
    let reset = if y != ty || m != tm {
        Some(json!({ "label": t.this_month, "params": {} }))
    } else {
        None
    };
    let pager = ui::pager(
        format!("{} {y}", brulion::month_name(m, None)?),
        Some(json!({ "label": t.previous_month, "params": { "month": month_from(-1) } })),
        Some(json!({ "label": t.next_month, "params": { "month": month_from(1) } })),
        reset,
    );
    let mut nodes = Vec::with_capacity(lines.len() + 2);
    nodes.push(header);
    nodes.push(pager);
    nodes.extend(lines);
    Ok(ui::column(nodes))
}

pub fn month_view(nb: &NotebookCache, params: &Value) -> ApiResult<Value> {
    let lang = ui_language();
    let t = ui_for(lang);
    let today_str = brulion::today()?;
    let today = day_of(&today_str).ok_or_else(|| format!("invalid today date: {today_str}"))?;
    let (ty, tm, _) = civil(today);
    let (y, m) = shown_month(params, ty, tm);
    let has_visible = nb.habits.iter().any(|h| !h.archived);
    if !has_visible {
        return on_its_page(
            t,
            params,
            y,
            m,
            ty,
            tm,
            vec![
                ui::empty(t.no_habits, t.no_habits_text, Some("flame")),
                ui::run(t.add_habit, "add", None),
            ],
        );
    }
    let week_start = brulion::week_start()?;
    let first = from_civil(y, m, 1);
    let last = first + days_in_month(y, m) - 1;
    let mut done = 0;
    let mut due = 0;
    let mut problems = 0;
    let mut cards = Vec::with_capacity(nb.habits.len());
    for (idx, h) in nb.habits.iter().enumerate() {
        if h.archived {
            continue;
        }
        if !h.valid() {
            problems += 1;
            cards.push(problem_card(t, h));
            continue;
        }
        let st = stats_of(h, nb.marks_of(idx), today, week_start);
        if st.today_recorded && st.today_mark == Mark::Done {
            done += 1;
        } else if st.due_today && !h.paused {
            due += 1;
        }
        cards.push(habit_card(
            lang, t, nb, idx, h, &st, today, first, last, week_start,
        )?);
    }
    let mut summary = fmt_two_ints(t.done_of, done, done + due);
    if problems > 0 {
        summary.push_str(" · ");
        summary.push_str(&plural(problems, t.with_problem));
    }
    let mut nodes = Vec::with_capacity(cards.len() + 1);
    nodes.push(ui::muted_text(summary));
    nodes.extend(cards);
    on_its_page(t, params, y, m, ty, tm, nodes)
}

/// The side panel beside a day of the journal (`dzien` view): that day's checks.
pub fn day_panel(nb: &NotebookCache, params: &Value) -> ApiResult<Value> {
    let t = ui_strings();
    let today_str = brulion::today()?;
    let date = match params.get("date").and_then(Value::as_str) {
        Some(d) if day_of(d).is_some() => d.to_string(),
        _ => today_str.clone(),
    };
    let day = day_of(&date).ok_or_else(|| format!("invalid date: {date}"))?;
    let today = day_of(&today_str).ok_or_else(|| format!("invalid today date: {today_str}"))?;
    let week_start = brulion::week_start()?;
    let mut rows = Vec::new();
    for (idx, h) in nb.habits.iter().enumerate() {
        if !h.valid() {
            continue;
        }
        let m = nb.marks_of(idx);
        let mark = m.days.get(&day).copied().unwrap_or(Mark::Open);
        let st = stats_of(h, m, today, week_start);
        rows.push(ui::row(vec![
            ui::check(
                mark.as_str(),
                "set",
                set_args(h, &date, next_mark(mark)),
                Some(&h.name),
                Some(day_menu(t, h, &date)),
            ),
            ui::text(&h.name),
            ui::styled_text(
                plural(st.current, st.unit.forms(&t.units)),
                true,
                Some("flame"),
                None,
            ),
        ]));
    }
    Ok(ui::column(rows))
}

/// View action `set` (used by both `month` and `dzien` views).
pub fn action_set(lower: &mut LowerCache, habits: &Habits, args: &Value) -> ApiResult<Value> {
    let name = args.get("name").and_then(Value::as_str).unwrap_or("");
    let date = match args.get("date").and_then(Value::as_str) {
        Some(d) => d.to_string(),
        None => brulion::today()?,
    };
    let state = lower.state_of(args.get("state"))?.unwrap_or(Mark::Done);
    let is_page = args.get("page").and_then(Value::as_bool) == Some(true);
    let target_idx = habits.find_habit(lower, name)?;
    let (write_name, shown_name, effective_page) = match target_idx {
        Some(idx) => {
            let h = &habits.habits[idx];
            (h.write_name.as_str(), h.name.as_str(), h.is_page)
        }
        None => (name, name, is_page),
    };
    match set_check(
        lower,
        Some(habits),
        target_idx,
        write_name,
        effective_page,
        &date,
        state,
    ) {
        Ok(Some(res)) => {
            if !res.changed {
                Ok(Value::Null)
            } else {
                check_message(shown_name, effective_page, &date, state, res.before)
            }
        }
        Ok(None) => Ok(json!({ "message": ui_strings().not_saved, "tone": "error" })),
        Err(err) => {
            let _ = brulion::log(&err);
            Ok(json!({ "message": ui_strings().not_saved, "tone": "error" }))
        }
    }
}

/// Inline macro `seria`: `{{ext:nawyki/seria Czytanie}}` — a habit's streak in any note.
pub fn macro_seria(lower: &mut LowerCache, nb: &NotebookCache, ctx: &Value) -> ApiResult<Value> {
    let t = ui_strings();
    let raw_name = ctx
        .get("args")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or("");
    let name = simplify(raw_name);
    let Some(idx) = nb
        .find_habit(lower, raw_name)?
        .filter(|&i| nb.habits[i].valid())
    else {
        return Ok(ui::muted_text(fmt_str(t.macro_unknown, &name)));
    };
    let h = &nb.habits[idx];
    let today_str = brulion::today()?;
    let today = day_of(&today_str).ok_or_else(|| format!("invalid today date: {today_str}"))?;
    let week_start = brulion::week_start()?;
    let st = stats_of(h, nb.marks_of(idx), today, week_start);
    let tone = if st.current > 0 {
        Some("success")
    } else {
        None
    };
    Ok(ui::styled_text(streak_line(t, h, &st), false, None, tone))
}
