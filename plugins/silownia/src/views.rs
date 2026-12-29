//! Declarative UI views (`today`, `progress`, `volume`, `weight`, `catalog`, `exercise`)
//! and their interactive actions.

use std::collections::{HashMap, HashSet};

use brulion_plugin_sdk::prelude::*;

use crate::catalog::{Catalog, CatalogItem, Filters, catalog_note_media, instructions_of};
use crate::i18n::{counted, counted_number, fmt1, fmt4};
use crate::media::{MediaItem, MediaKind, exercise_note_media};
use crate::parser::{Entry, format_entry, parse_entry, parse_weighing};
use crate::util::{
    add_days_iso, fold_text, format_mass, format_number, round_decimals, short_date, shown,
    signed_mass, strip_inline_tags, trim_ascii, val_to_f64, val_to_str,
};
use crate::weight::{body_weight_on, weight_summary, write_weighing};
use crate::workout::{
    Session, average_before, days_from, e1rm, heaviest, record_of, rest_seconds, sessions_of,
    sets_volume, volume_report, workout_rest,
};
use crate::{Env, SilowniaPlugin};

const WEEK_CHOICES: [usize; 5] = [4, 8, 12, 26, 52];

pub fn handle_view(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    name: &str,
    params: &Value,
) -> Result<Value, String> {
    let inner = match name {
        "progress" => {
            if let Some(ex) = params
                .get("exercise")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                progress_view(plugin, env, ex)?
            } else {
                exercises_view(plugin, env)?
            }
        }
        "today" => today_view(plugin, env)?,
        "volume" => volume_view(plugin, env, params)?,
        "weight" => weight_view(plugin, env, params)?,
        "catalog" => catalog_view(plugin, env, params)?,
        "exercise" => exercise_view(plugin, env, params)?,
        _ => return Err(format!("unknown view: {name}")),
    };
    Ok(wrap_page(name, env, params, inner))
}

pub fn handle_action(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    view: &str,
    action: &str,
    args: &Value,
) -> Result<Value, String> {
    match (view, action) {
        ("today", "toggle") => today_toggle(args),
        ("today", "weight") => today_weight(env, args),
        ("today", "reps") => today_reps(env, args),
        ("today", "addSet") => today_add_set(env, args),
        ("today", "removeSet") => today_remove_set(env, args),
        ("volume", "weeks") => {
            plugin.volume_weeks = args
                .get("value")
                .and_then(val_to_f64)
                .unwrap_or(12.0)
                .floor()
                .clamp(2.0, 104.0) as usize;
            Ok(Value::Null)
        }
        ("weight", "add") => weight_add(plugin, env, args),
        ("weight", "remove") => weight_remove(env, args),
        ("weight", "range") => {
            let val = args
                .get("value")
                .map(val_to_str)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "90".into());
            plugin.weight_range = val;
            Ok(Value::Null)
        }
        ("catalog" | "exercise", act) => catalog_action(plugin, env, act, args),
        _ => Err(format!("unknown action {view}/{action}")),
    }
}

fn wrap_page(tab: &str, env: &Env, params: &Value, inner: Value) -> Value {
    if params.get("shown").and_then(Value::as_str) != Some("page") {
        return inner;
    }
    ui::column(vec![
        ui::header(
            env.t.page_title,
            Some(env.t.page_summary),
            Some(ui::run(env.t.start_workout, "start", None)),
        ),
        ui::tabs(
            vec![
                json!({ "label": env.t.tab_today, "view": "today", "icon": "dumbbell" }),
                json!({ "label": env.t.tab_progress, "view": "progress", "icon": "chart-column" }),
                json!({ "label": env.t.tab_volume, "view": "volume", "icon": "grid-3x3" }),
                json!({ "label": env.t.tab_weight, "view": "weight", "icon": "weight" }),
            ],
            Some(tab),
            Some(env.t.page_tabs),
        ),
        ui::timer_banner(Some(env.t.skip)),
        inner,
    ])
}

// ---- Progress view ----------------------------------------------------------------------------

fn progress_view(plugin: &mut SilowniaPlugin, env: &Env, exercise: &str) -> Result<Value, String> {
    let sessions = plugin.sessions.get(env.w)?;
    let days = days_from(&sessions_of(sessions, exercise)?);
    let (_, weighed) = plugin.weights.get(&env.unit)?;

    let mut labels: Vec<String> = Vec::with_capacity(days.len());
    let mut estimates: Vec<Option<f64>> = Vec::with_capacity(days.len());
    let mut tops: Vec<Option<f64>> = Vec::with_capacity(days.len());
    let mut rows: Vec<Vec<Value>> = Vec::with_capacity(days.len());

    for day in &days {
        let mut best: Option<f64> = None;
        for set in &day.sets {
            if let Some(e) = e1rm(set, &env.unit)
                && best.is_none_or(|b| e > b)
            {
                best = Some(e);
            }
        }
        let top = heaviest(&day.sets, &env.unit);
        labels.push(day.date.clone());
        estimates.push(best.map(|b| round_decimals(shown(b, &env.unit), 1)));
        tops.push(top.map(|t| round_decimals(shown(t, &env.unit), 1)));

        let dummy = Entry {
            exercise: String::new(),
            label: None,
            linked: false,
            sets: day.sets.clone(),
            notes: String::new(),
        };
        let sets_text = trim_ascii(&format_entry(&dummy, env.w, &env.unit, env.comma)).to_string();
        let vol = sets_volume(&day.sets, body_weight_on(weighed, &day.date), &env.unit);
        let vol_text = format_mass(vol, None, &env.unit, env.comma);
        let est_text = match best {
            Some(b) => format_mass(b, None, &env.unit, env.comma),
            None => "—".into(),
        };
        rows.push(vec![
            json!(day.date),
            json!(sets_text),
            json!(vol_text),
            json!(est_text),
        ]);
    }
    rows.reverse(); // newest first

    let mut items: Vec<Value> = vec![
        ui::open(env.t.all_exercises, "progress", json!({}), None),
        ui::heading(exercise),
    ];
    if let Some(record) = record_of(&days, env.w, env.t, &env.unit, env.comma) {
        items.push(ui::muted_text(record));
    }
    if labels.len() >= 2 {
        items.push(ui::chart(
            "line",
            "",
            labels,
            vec![
                json!({ "name": env.t.estimated, "values": estimates }),
                json!({ "name": env.t.heaviest, "values": tops }),
            ],
        ));
    }
    items.push(ui::table(
        vec![
            env.t.date.into(),
            env.t.sets.into(),
            env.t.volume.into(),
            env.t.estimated.into(),
        ],
        rows,
    ));
    items.push(ui::link(exercise, Some(env.t.open_page), None));
    Ok(ui::column(items))
}

fn exercises_view(plugin: &mut SilowniaPlugin, env: &Env) -> Result<Value, String> {
    let sessions = plugin.sessions.get(env.w)?;
    let mut names: Vec<String> = Vec::new();
    let mut by_key: HashMap<String, Vec<&Session>> = HashMap::new();
    let mut key_of: HashMap<String, String> = HashMap::new();

    for s in sessions {
        let key = if let Some(k) = key_of.get(&s.entry.exercise) {
            k.clone()
        } else {
            let k = fold_text(&s.entry.exercise)?;
            key_of.insert(s.entry.exercise.clone(), k.clone());
            k
        };
        if !by_key.contains_key(&key) {
            names.push(s.entry.exercise.clone());
        }
        by_key.entry(key).or_default().push(s);
    }

    if names.is_empty() {
        return Ok(ui::column(vec![
            ui::empty(env.t.no_exercises, env.t.no_exercises_text, None),
            ui::run(env.t.start_button, "start", None),
        ]));
    }

    let sorted = brulion::sorted(&names)?;
    let mut items: Vec<Value> = Vec::with_capacity(sorted.len());
    for name in sorted {
        let key = &key_of[&name];
        let days = days_from(&by_key[key]);
        let record = record_of(&days, env.w, env.t, &env.unit, env.comma);
        let count = counted(env.t.sessions, days.len());
        let subtitle = match record {
            Some(r) => format!("{r} · {count}"),
            None => count,
        };
        items.push(ui::row(vec![
            ui::open(&name, "progress", json!({ "exercise": name }), None),
            ui::muted_text(subtitle),
        ]));
    }
    Ok(ui::column(items))
}

// ---- Today view & actions ---------------------------------------------------------------------

fn today_view(plugin: &mut SilowniaPlugin, env: &Env) -> Result<Value, String> {
    let today = brulion::today()?;
    let mut items: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut attachments: Option<Vec<String>> = None;
    let mut media_targets: HashMap<String, Option<Value>> = HashMap::new();

    for &tag in env.w.workout_tags {
        let workouts = brulion::blocks(json!({
            "tag": tag,
            "journal": true,
            "from": today,
            "to": today,
        }))?;
        for workout in workouts {
            let Some(ref_str) = workout.get("ref").and_then(Value::as_str) else {
                continue;
            };
            if !seen.insert(ref_str.to_string()) {
                continue;
            }
            let rest = workout_rest(&workout)?;
            let mut rows: Vec<Value> = Vec::new();
            let line_refs: Vec<&Value> = match workout.get("children").and_then(Value::as_array) {
                Some(children) if !children.is_empty() => children.iter().collect(),
                _ => vec![&workout],
            };

            for line in line_refs {
                let text = line.get("text").and_then(Value::as_str).unwrap_or("");
                let Some(entry) = parse_entry(text) else {
                    continue;
                };
                let Some(last) = entry.sets.last() else {
                    continue;
                };
                let line_ref = line.get("ref").and_then(Value::as_str).unwrap_or("");
                let task = line.get("task").and_then(Value::as_str);
                let args = json!({
                    "ref": line_ref,
                    "text": text,
                    "task": task.unwrap_or(""),
                    "rest": rest,
                });

                let checked = matches!(task, None | Some("x") | Some("X"));
                let sets_summary = {
                    let dummy = Entry {
                        exercise: String::new(),
                        label: None,
                        linked: false,
                        sets: entry.sets.clone(),
                        notes: String::new(),
                    };
                    trim_ascii(&format_entry(&dummy, env.w, &env.unit, env.comma)).to_string()
                };

                let mut card_lines: Vec<Value> = vec![ui::row(vec![
                    ui::check(
                        if checked { "done" } else { "open" },
                        "toggle",
                        args.clone(),
                        None,
                        None,
                    ),
                    ui::link(&entry.exercise, entry.label.as_deref(), None),
                    ui::muted_text(sets_summary),
                ])];

                if let Some(last_reps) = last.reps {
                    let mut steppers: Vec<Value> = Vec::new();
                    if !last.bodyweight {
                        let u = last.unit.as_deref().unwrap_or(&env.unit);
                        let step = if u == "lb" { 5.0 } else { 2.5 };
                        steppers.push(ui::stepper(json!({
                            "value": last.weight.unwrap_or(0.0),
                            "step": step,
                            "unit": u,
                            "action": "weight",
                            "args": args,
                        })));
                    }
                    steppers.push(ui::stepper(json!({
                        "value": last_reps,
                        "step": 1,
                        "action": "reps",
                        "args": args,
                    })));
                    card_lines.push(ui::row(steppers));
                }

                let mut buttons: Vec<Value> = vec![ui::button(
                    env.t.add_set_button,
                    "addSet",
                    args.clone(),
                    None,
                )];
                if entry.sets.len() > 1 {
                    buttons.push(ui::button(env.t.remove_set_button, "removeSet", args, None));
                }
                // Photos and videos of the exercise (its catalog frames, its note's media): one
                // quiet button to the exercise's detail, not the pictures in every card.
                let key = fold_text(&entry.exercise)?;
                if !media_targets.contains_key(&key) {
                    let target = media_target(plugin, &entry.exercise, &mut attachments)?;
                    media_targets.insert(key.clone(), target);
                }
                if let Some(Some(params)) = media_targets.get(&key) {
                    buttons.push(ui::open(
                        env.t.media_open,
                        "exercise",
                        params.clone(),
                        Some(json!({ "icon": "image" })),
                    ));
                }
                card_lines.push(ui::row(buttons));
                rows.push(ui::card(card_lines));
            }

            if !rows.is_empty() {
                let heading_text =
                    strip_inline_tags(workout.get("text").and_then(Value::as_str).unwrap_or(""));
                items.push(ui::heading(heading_text));
                items.extend(rows);
            }
        }
    }

    if items.is_empty() {
        return Ok(ui::column(vec![
            ui::empty(env.t.no_workout, env.t.no_workout_text, None),
            ui::run(env.t.start_button, "start", None),
            ui::open(
                env.t.catalog,
                "catalog",
                json!({}),
                Some(json!({ "icon": "search" })),
            ),
        ]));
    }
    items.push(ui::open(
        env.t.catalog,
        "catalog",
        json!({}),
        Some(json!({ "icon": "search" })),
    ));
    Ok(ui::column(items))
}

/// The exercise view's params showing the photos and videos of the workout's exercise `name`
/// (`{id, name}` for a catalog exercise with frames, `{name}` for a note with media); `None`
/// when it has neither.
fn media_target(
    plugin: &mut SilowniaPlugin,
    name: &str,
    attachments: &mut Option<Vec<String>>,
) -> Result<Option<Value>, String> {
    let cat = plugin.catalog()?;
    let catalog_id = cat
        .item_named(name)
        .filter(|item| !cat.picture_urls(item).is_empty())
        .map(|item| item.id.clone());
    if let Some(id) = catalog_id {
        return Ok(Some(json!({ "id": id, "name": name })));
    }
    if exercise_note_media(name, attachments)?.is_empty() {
        return Ok(None);
    }
    Ok(Some(json!({ "name": name })))
}

fn edit_line(env: &Env, args: &Value, change: impl FnOnce(&mut Entry)) -> Result<bool, String> {
    let text = args.get("text").and_then(Value::as_str).unwrap_or("");
    let Some(mut entry) = parse_entry(text) else {
        return Ok(true);
    };
    if crate::parser::loses_explicit_weight(text, &entry) {
        return Ok(false);
    }
    change(&mut entry);
    let ref_str = args
        .get("ref")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing ref".to_string())?;
    let task = args.get("task").and_then(Value::as_str).unwrap_or("");
    let task_opt = if task.is_empty() { None } else { Some(task) };
    let formatted = format_entry(&entry, env.w, &env.unit, env.comma);
    brulion::replace_block(ref_str, &formatted, task_opt)?;
    Ok(true)
}

fn kept_weight_message(env: &Env) -> Value {
    json!({ "message": env.t.tidy_kept_weight, "tone": "warning" })
}

fn today_toggle(args: &Value) -> Result<Value, String> {
    let ref_str = args
        .get("ref")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing ref".to_string())?;
    let text = args.get("text").and_then(Value::as_str).unwrap_or("");
    let task = args.get("task").and_then(Value::as_str).unwrap_or("");
    let done = task == "x" || task == "X" || task.is_empty();
    brulion::replace_block(ref_str, text, Some(if done { " " } else { "x" }))?;
    Ok(Value::Null)
}

fn today_weight(env: &Env, args: &Value) -> Result<Value, String> {
    let value = args
        .get("value")
        .and_then(val_to_f64)
        .unwrap_or(0.0)
        .max(0.0);
    let edited = edit_line(env, args, |entry| {
        let unloaded = entry
            .sets
            .iter()
            .all(|s| s.weight.is_none() && !s.bodyweight);
        let last_idx = entry.sets.len().saturating_sub(1);
        for (i, set) in entry.sets.iter_mut().enumerate() {
            if unloaded || i == last_idx {
                set.weight = Some(value);
                set.bodyweight = false;
                if set.unit.is_none() {
                    set.unit = Some(env.unit.clone());
                }
            }
        }
    })?;
    if !edited {
        return Ok(kept_weight_message(env));
    }
    Ok(Value::Null)
}

fn today_reps(env: &Env, args: &Value) -> Result<Value, String> {
    let value = args
        .get("value")
        .and_then(val_to_f64)
        .unwrap_or(0.0)
        .floor()
        .max(0.0) as i64;
    let edited = edit_line(env, args, |entry| {
        if let Some(last) = entry.sets.last_mut() {
            last.reps = Some(value);
        }
    })?;
    if !edited {
        return Ok(kept_weight_message(env));
    }
    Ok(Value::Null)
}

fn today_add_set(env: &Env, args: &Value) -> Result<Value, String> {
    let edited = edit_line(env, args, |entry| {
        if let Some(last) = entry.sets.last().cloned() {
            let mut set = last;
            set.rpe = None;
            entry.sets.push(set);
        }
    })?;
    if !edited {
        return Ok(kept_weight_message(env));
    }
    let rest = match args.get("rest").and_then(val_to_f64) {
        Some(r) => r.round() as i64,
        None => rest_seconds(None)?,
    };
    brulion::timer(rest.clamp(1, 86_400), env.t.rest, env.t.next_set)?;
    Ok(Value::Null)
}

fn today_remove_set(env: &Env, args: &Value) -> Result<Value, String> {
    let edited = edit_line(env, args, |entry| {
        if entry.sets.len() > 1 {
            entry.sets.pop();
        }
    })?;
    if !edited {
        return Ok(kept_weight_message(env));
    }
    Ok(Value::Null)
}

// ---- Volume view ------------------------------------------------------------------------------

fn volume_view(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let weeks = params
        .get("weeks")
        .and_then(val_to_f64)
        .map(|v| v.floor() as usize)
        .unwrap_or(plugin.volume_weeks)
        .clamp(2, 104);

    let sessions = plugin.sessions.get(env.w)?;
    let (_, weight_days) = plugin.weights.get(&env.unit)?;
    let cat = crate::loaded_catalog(&mut plugin.catalog)?;
    let r = volume_report(weeks, sessions, weight_days, cat, &env.unit)?;

    let options: Vec<Value> = WEEK_CHOICES
        .iter()
        .map(|&n| json!({ "label": counted(env.t.weeks_count, n), "value": n.to_string() }))
        .collect();

    let mut items: Vec<Value> = vec![
        ui::heading(env.t.volume_title),
        ui::muted_text(env.t.volume_note),
        ui::select(json!({
            "options": options,
            "value": weeks.to_string(),
            "label": env.t.period,
            "action": "weeks",
        })),
    ];

    if r.first >= weeks {
        items.push(ui::empty(
            env.t.no_volume,
            env.t.no_volume_text,
            Some("chart-column"),
        ));
        return Ok(ui::column(items));
    }

    let current = r.totals[weeks - 1];
    let average = average_before(&r.totals, r.first);
    let avg_weeks = (weeks - 1).saturating_sub(r.first).max(1);
    let mut stats: Vec<Value> = vec![
        json!({
            "label": env.t.this_week,
            "value": format_mass(current, Some(0), &env.unit, env.comma),
            "tone": "accent",
        }),
        json!({
            "label": fmt1(env.t.average_of, &counted(env.t.weeks_count, avg_weeks)),
            "value": match average {
                Some(avg) => format_mass(avg, Some(0), &env.unit, env.comma),
                None => "—".into(),
            },
        }),
        json!({
            "label": env.t.sets_this_week,
            "value": format_number(r.sets[weeks - 1] as f64, None, env.comma),
        }),
    ];
    if let Some(avg) = average
        && avg > 0.0
    {
        let change = (current / avg - 1.0) * 100.0;
        let sign = if change >= 0.0 { "+" } else { "−" };
        let pct = format!(
            "{sign}{}{}",
            format_number(change.abs(), Some(0), env.comma),
            env.w.percent
        );
        stats.push(json!({
            "label": env.t.against_average,
            "value": pct,
            "tone": if change >= 0.0 { "success" } else { "warning" },
        }));
    }
    items.push(ui::stats(stats));

    let labels: Vec<String> = r
        .weeks
        .iter()
        .map(|w| plugin.short_date(w, &env.ui_lang))
        .collect();
    let totals: Vec<f64> = r
        .totals
        .iter()
        .map(|&v| round_decimals(shown(v, &env.unit), 0))
        .collect();
    items.push(ui::chart(
        "bar",
        "",
        labels.clone(),
        vec![json!({ "name": env.t.volume, "values": totals })],
    ));

    if !r.muscles.is_empty() {
        let cat = plugin.catalog()?;
        let mut heat_rows: Vec<Value> = Vec::with_capacity(r.muscles.len());
        let mut table_rows: Vec<Vec<Value>> = Vec::with_capacity(r.muscles.len());

        for row in &r.muscles {
            let name = cat.name_in(&cat.muscles, &row.id, &env.ui_lang);
            let any: f64 = row.volume.iter().sum();
            let mut values: Vec<Option<f64>> = Vec::with_capacity(weeks);
            let mut texts: Vec<String> = Vec::with_capacity(weeks);

            for i in 0..weeks {
                let amount = if any > 0.0 {
                    row.volume[i]
                } else {
                    row.sets[i]
                };
                values.push(if amount > 0.0 { Some(amount) } else { None });
                let week_label = fmt1(env.t.week_of, &labels[i]);
                let vol_str = format_mass(row.volume[i], Some(0), &env.unit, env.comma);
                let sets_str = counted_number(
                    env.t.sets_count,
                    row.sets[i],
                    |n| format_number(n, None, env.comma),
                    |n| format_number(n, Some(1), env.comma),
                );
                texts.push(fmt4(
                    env.t.cell_text,
                    name,
                    &week_label,
                    &vol_str,
                    &sets_str,
                ));
            }
            let note = if any > 0.0 {
                format_mass(row.volume[weeks - 1], Some(0), &env.unit, env.comma)
            } else {
                counted_number(
                    env.t.sets_count,
                    row.sets[weeks - 1],
                    |n| format_number(n, None, env.comma),
                    |n| format_number(n, Some(1), env.comma),
                )
            };
            heat_rows.push(json!({
                "label": name,
                "values": values,
                "texts": texts,
                "note": note,
            }));

            let avg = average_before(&row.volume, r.first);
            table_rows.push(vec![
                json!(format_number(row.sets[weeks - 1], Some(1), env.comma)),
                json!(name),
                json!(format_mass(
                    row.volume[weeks - 1],
                    Some(0),
                    &env.unit,
                    env.comma
                )),
                json!(match avg {
                    Some(a) => format_mass(a, Some(0), &env.unit, env.comma),
                    None => "—".into(),
                }),
            ]);
        }

        items.push(ui::heatmap(json!({
            "columns": labels,
            "rows": heat_rows,
            "scale": "row",
            "label": env.t.volume_title,
        })));
        items.push(ui::table(
            vec![
                env.t.sets_column.into(),
                env.t.muscle_column.into(),
                env.t.this_week.into(),
                env.t.average_column.into(),
            ],
            table_rows,
        ));
    }

    if !r.unassigned.is_empty() {
        items.push(ui::styled_text(
            fmt1(env.t.unassigned, &r.unassigned.join(", ")),
            true,
            Some("info"),
            None,
        ));
        let links: Vec<Value> = r
            .unassigned
            .iter()
            .take(12)
            .map(|name| ui::link(name, None, None))
            .collect();
        items.push(ui::row(links));
    }

    Ok(ui::column(items))
}

// ---- Body weight view & actions ---------------------------------------------------------------

fn weight_view(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let range = params
        .get("range")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| plugin.weight_range.clone());

    let (entries_ref, days_ref) = plugin.weights.get(&env.unit)?;
    let entries = entries_ref.to_vec();
    let days = days_ref.to_vec();

    let mut items: Vec<Value> = vec![
        ui::heading(env.t.body_weight),
        ui::input(json!({
            "label": env.t.weigh_in,
            "placeholder": env.t.weigh_in_placeholder,
            "action": "add",
            "submit": env.t.save,
        })),
    ];

    if days.is_empty() {
        items.push(ui::empty(
            env.t.no_weights,
            env.t.no_weights_text,
            Some("weight"),
        ));
        return Ok(ui::column(items));
    }

    let s = weight_summary(&days)?;
    let Some(last) = s.last.as_ref() else {
        items.push(ui::empty(
            env.t.no_weights,
            env.t.no_weights_text,
            Some("weight"),
        ));
        return Ok(ui::column(items));
    };
    let mut stats: Vec<Value> = vec![
        json!({
            "label": format!("{} · {}", env.t.latest, plugin.short_date(&last.date, &env.ui_lang)),
            "value": format_mass(last.kg, None, &env.unit, env.comma),
            "tone": "accent",
        }),
        json!({
            "label": env.t.trend,
            "value": format_mass(last.trend, None, &env.unit, env.comma),
        }),
        json!({
            "label": env.t.change7,
            "value": match s.change7 {
                Some(c) => signed_mass(c, &env.unit, env.comma),
                None => "—".into(),
            },
        }),
        json!({
            "label": env.t.change30,
            "value": match s.change30 {
                Some(c) => signed_mass(c, &env.unit, env.comma),
                None => "—".into(),
            },
        }),
    ];
    if let Some(f) = s.fat {
        stats.push(json!({
            "label": env.t.body_fat,
            "value": format!("{}{}", format_number(f, Some(1), env.comma), env.w.percent),
        }));
    }
    items.push(ui::stats(stats));

    let from = if range == "all" {
        String::new()
    } else {
        let n_days: i64 = range.parse().unwrap_or(90);
        add_days_iso(&brulion::today()?, -(n_days - 1))?
    };

    let mut labels: Vec<String> = Vec::new();
    let mut weights_vals: Vec<Option<f64>> = Vec::new();
    let mut trend_vals: Vec<Option<f64>> = Vec::new();
    let mut fat_vals: Vec<Option<f64>> = Vec::new();
    let mut fat_count = 0usize;

    for day in &days {
        if day.date >= from {
            labels.push(plugin.short_date(&day.date, &env.ui_lang));
            weights_vals.push(Some(round_decimals(shown(day.kg, &env.unit), 2)));
            trend_vals.push(Some(round_decimals(shown(day.trend, &env.unit), 2)));
            fat_vals.push(day.fat);
            if day.fat.is_some() {
                fat_count += 1;
            }
        }
    }

    let options: Vec<Value> = env
        .t
        .ranges
        .iter()
        .map(|&(label, value)| json!({ "label": label, "value": value }))
        .collect();
    items.push(ui::select(json!({
        "options": options,
        "value": range,
        "label": env.t.range,
        "action": "range",
    })));

    if !labels.is_empty() {
        items.push(ui::chart(
            "line",
            "",
            labels.clone(),
            vec![
                json!({ "name": env.t.body_weight, "values": weights_vals }),
                json!({ "name": env.t.trend, "values": trend_vals }),
            ],
        ));
    }
    if fat_count >= 2 {
        items.push(ui::chart(
            "line",
            env.t.body_fat,
            labels,
            vec![json!({ "name": env.t.body_fat, "values": fat_vals })],
        ));
    }

    items.push(ui::heading(env.t.history));
    for e in entries.iter().rev().take(14) {
        let mut text = format!("{} {}", format_number(e.weight, None, env.comma), e.unit);
        if let Some(f) = e.fat {
            text.push_str(&format!(
                " · {}{}",
                format_number(f, Some(1), env.comma),
                env.w.percent
            ));
        }
        let mut row_items = vec![ui::muted_text(&e.date), ui::text(text)];
        if !e.notes.is_empty() {
            row_items.push(ui::muted_text(&e.notes));
        }
        row_items.push(ui::menu(
            vec![
                json!({ "label": env.t.open_day, "journal": e.date }),
                json!({
                    "label": env.t.remove,
                    "action": "remove",
                    "args": { "ref": e.block_ref, "date": e.date },
                    "icon": "trash-2",
                }),
            ],
            None,
        ));
        items.push(ui::row(row_items));
    }

    Ok(ui::column(items))
}

fn weight_add(plugin: &mut SilowniaPlugin, env: &Env, args: &Value) -> Result<Value, String> {
    let raw = args.get("value").map(val_to_str).unwrap_or_default();
    let Some(parsed) = parse_weighing(&raw, &env.unit) else {
        return Ok(json!({ "message": env.t.weight_not_understood, "tone": "warning" }));
    };
    if parsed.weight > 2000.0 {
        return Ok(json!({ "message": env.t.weight_not_understood, "tone": "warning" }));
    }
    let fat = parsed.fat.filter(|&f| f > 0.0 && f < 100.0);
    let today = brulion::today()?;
    let line = write_weighing(
        &today,
        parsed.weight,
        &parsed.unit,
        fat,
        &parsed.notes,
        env.w,
        env.comma,
    )?;

    let (entries, _) = plugin.weights.get(&env.unit)?;
    let undo = entries
        .iter()
        .rev()
        .find(|e| e.date == today && e.text == line)
        .map(|e| {
            json!({
                "label": env.t.undo,
                "action": "remove",
                "args": { "ref": e.block_ref, "date": e.date },
            })
        });

    let mut out = Map::new();
    out.insert("message".into(), json!(fmt1(env.t.weight_saved, &line)));
    out.insert("tone".into(), json!("success"));
    if let Some(btn) = undo {
        out.insert("button".into(), btn);
    }
    Ok(Value::Object(out))
}

fn weight_remove(env: &Env, args: &Value) -> Result<Value, String> {
    let ref_str = args
        .get("ref")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing ref".to_string())?;
    let date = args.get("date").map(val_to_str).unwrap_or_default();
    brulion::remove_block(ref_str)?;
    Ok(json!({
        "message": fmt1(env.t.removed, &date),
        "tone": "success",
    }))
}

// ---- Catalog & Exercise views & actions -------------------------------------------------------

fn catalog_view(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let query = plugin.catalog_state.query.clone();
    let pick_filter = |state_val: &str, key: &str| -> Option<String> {
        if !state_val.is_empty() {
            return Some(state_val.to_string());
        }
        params
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let f_muscle = pick_filter(&plugin.catalog_state.muscle, "muscle");
    let f_equipment = pick_filter(&plugin.catalog_state.equipment, "equipment");
    let f_category = pick_filter(&plugin.catalog_state.category, "category");
    let limit = plugin.catalog_state.limit;

    let cat = plugin.catalog()?;
    let filters = Filters {
        muscle: f_muscle.as_deref(),
        equipment: f_equipment.as_deref(),
        category: f_category.as_deref(),
    };
    let found = cat.search(&query, &filters, &env.ui_lang)?;

    let mut items: Vec<Value> = vec![
        ui::heading(env.t.catalog),
        ui::muted_text(env.t.catalog_note),
        ui::input(json!({
            "label": env.t.search_label,
            "placeholder": env.t.search_placeholder,
            "value": query,
            "keep": true,
            "action": "search",
            "submit": env.t.search,
        })),
        ui::row(vec![
            ui::select(json!({
                "options": Catalog::choices(&cat.muscles, env.t.any_muscle, &env.ui_lang)?,
                "value": f_muscle.as_deref().unwrap_or(""),
                "label": env.t.muscle,
                "action": "filter",
                "args": { "key": "muscle" },
            })),
            ui::select(json!({
                "options": Catalog::choices(&cat.equipment, env.t.any_equipment, &env.ui_lang)?,
                "value": f_equipment.as_deref().unwrap_or(""),
                "label": env.t.equipment_label,
                "action": "filter",
                "args": { "key": "equipment" },
            })),
            ui::select(json!({
                "options": Catalog::choices(&cat.categories, env.t.any_kind, &env.ui_lang)?,
                "value": f_category.as_deref().unwrap_or(""),
                "label": env.t.kind,
                "action": "filter",
                "args": { "key": "category" },
            })),
        ]),
    ];

    let filtered =
        !query.is_empty() || f_muscle.is_some() || f_equipment.is_some() || f_category.is_some();

    if found.is_empty() {
        items.push(ui::empty(
            env.t.nothing_matches,
            env.t.nothing_matches_text,
            Some("search"),
        ));
        items.push(ui::button(env.t.clear_filters, "clear", json!({}), None));
        return Ok(ui::column(items));
    }

    items.push(ui::muted_text(counted(env.t.exercises_count, found.len())));
    if filtered {
        items.push(ui::button(
            env.t.clear_filters,
            "clear",
            json!({}),
            Some(json!({ "icon": "x" })),
        ));
    }

    for &idx in found.iter().take(limit) {
        let item = &cat.exercises[idx];
        let mut what = cat.muscle_names(&item.primary, &env.ui_lang);
        if let Some(eq) = &item.equipment {
            what.push_str(" · ");
            what.push_str(cat.name_in(&cat.equipment, eq, &env.ui_lang));
        }
        items.push(ui::card(vec![
            ui::row(vec![
                ui::open(
                    Catalog::exercise_name(item, &env.lang),
                    "exercise",
                    json!({ "id": item.id }),
                    None,
                ),
                ui::menu(
                    vec![
                        json!({
                            "label": env.t.add_to_today,
                            "action": "addToToday",
                            "args": { "id": item.id },
                            "icon": "plus",
                        }),
                        json!({
                            "label": env.t.create_page,
                            "action": "createPage",
                            "args": { "id": item.id },
                            "icon": "file-text",
                        }),
                        json!({
                            "label": env.t.details,
                            "view": "exercise",
                            "params": { "id": item.id },
                        }),
                    ],
                    None,
                ),
            ]),
            ui::muted_text(what),
        ]));
    }

    if found.len() > limit {
        items.push(ui::button(env.t.show_more, "more", json!({}), None));
    }

    Ok(ui::column(items))
}

fn exercise_pictures(cat: &Catalog, item: &CatalogItem, name: &str, env: &Env) -> Vec<Value> {
    let urls = cat.picture_urls(item);
    let start_end = urls.len() == 2;
    urls.into_iter()
        .enumerate()
        .map(|(i, src)| {
            let caption = match (start_end, i) {
                (true, 0) => env.t.picture_start,
                (true, _) => env.t.picture_end,
                _ => "",
            };
            let alt = if caption.is_empty() {
                format!("{name} ({})", i + 1)
            } else {
                format!("{name}: {caption}")
            };
            json!({ "src": src, "caption": caption, "alt": alt })
        })
        .collect()
}

/// An exercise note's media as view nodes: its photos as a pictures node, each video, link and
/// missing file as a line, and a link to the note (where its videos play).
fn note_media_nodes(media: &[MediaItem], name: &str, page: &str, env: &Env) -> Vec<Value> {
    if media.is_empty() {
        return Vec::new();
    }
    let mut pictures: Vec<Value> = Vec::new();
    let mut lines: Vec<Value> = Vec::new();
    for item in media {
        if item.missing {
            lines.push(ui::muted_text(fmt1(env.t.media_missing, &item.label)));
            continue;
        }
        match item.kind {
            MediaKind::Image => pictures.push(json!({
                "src": item.src,
                "caption": item.label,
                "alt": format!("{name}: {}", item.label),
            })),
            MediaKind::Video => lines.push(ui::styled_text(
                fmt1(env.t.media_video, &item.label),
                false,
                Some("video"),
                None,
            )),
            MediaKind::Link => lines.push(ui::styled_text(
                fmt1(env.t.media_link, &item.label),
                false,
                Some("external-link"),
                None,
            )),
        }
    }
    let mut out: Vec<Value> = Vec::new();
    if !pictures.is_empty() {
        out.push(json!({
            "type": "pictures",
            "items": pictures,
            "label": env.t.note_media,
        }));
    } else {
        out.push(ui::muted_text(env.t.note_media));
    }
    out.extend(lines);
    out.push(ui::link(page, Some(env.t.open_page), None));
    out
}

/// The detail of an exercise that is not in the catalog: the photos and videos of its note.
fn note_exercise_view(env: &Env, name: &str) -> Result<Value, String> {
    let mut attachments = None;
    let media = exercise_note_media(name, &mut attachments)?;
    let mut items: Vec<Value> = vec![
        ui::open(
            env.t.catalog,
            "catalog",
            json!({}),
            Some(json!({ "icon": "arrow-left" })),
        ),
        ui::heading(name),
    ];
    if media.is_empty() {
        items.push(ui::empty(env.t.unknown_exercise, "", Some("search")));
        if brulion::read(name)?.is_some() {
            items.push(ui::link(name, Some(env.t.open_page), None));
        }
    } else {
        items.extend(note_media_nodes(&media, name, name, env));
    }
    Ok(ui::column(items))
}

fn exercise_view(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let id = params.get("id").and_then(Value::as_str).unwrap_or("");
    let note_name = params
        .get("name")
        .and_then(Value::as_str)
        .map(trim_ascii)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let cat = plugin.catalog()?;
    let item_opt = cat.by_id.get(id).copied();
    let Some(idx) = item_opt else {
        if let Some(name) = note_name {
            return note_exercise_view(env, &name);
        }
        return Ok(ui::column(vec![
            ui::empty(env.t.unknown_exercise, "", Some("search")),
            ui::open(env.t.catalog, "catalog", json!({}), None),
        ]));
    };

    let (name, other, primary_str, secondary_str, facts_str, pictures, item_id, note_media) = {
        let item = &cat.exercises[idx];
        let name = Catalog::exercise_name(item, &env.lang).to_string();
        let other = if env.lang == "pl" {
            item.en.clone()
        } else {
            item.pl.clone()
        };
        let primary_str = cat.muscle_names(&item.primary, &env.ui_lang);
        let secondary_str = if item.secondary.is_empty() {
            None
        } else {
            Some(cat.muscle_names(&item.secondary, &env.ui_lang))
        };
        let mut facts = Vec::new();
        if let Some(eq) = &item.equipment {
            facts.push(format!(
                "{}: {}",
                env.t.equipment_label,
                cat.name_in(&cat.equipment, eq, &env.ui_lang)
            ));
        }
        facts.push(format!(
            "{}: {}",
            env.t.kind,
            cat.name_in(&cat.categories, &item.category, &env.ui_lang)
        ));
        if let Some(level) = &item.level {
            facts.push(format!(
                "{}: {}",
                env.t.level,
                cat.name_in(&cat.levels, level, &env.ui_lang)
            ));
        }
        let pictures = exercise_pictures(cat, item, &name, env);
        // The note the workout names (a param) first, else the catalog exercise's own note.
        let mut attachments = None;
        let mut note_media = (String::new(), Vec::new());
        if let Some(n) = &note_name {
            note_media = (n.clone(), exercise_note_media(n, &mut attachments)?);
        }
        if note_media.1.is_empty()
            && let Some(found) = catalog_note_media(item, &env.lang, &mut attachments)?
        {
            note_media = found;
        }
        (
            name,
            other,
            primary_str,
            secondary_str,
            facts.join(" · "),
            pictures,
            item.id.clone(),
            note_media,
        )
    };

    let mut items: Vec<Value> = vec![
        ui::open(
            env.t.catalog,
            "catalog",
            json!({}),
            Some(json!({ "icon": "arrow-left" })),
        ),
        ui::heading(&name),
    ];
    if other != name {
        items.push(ui::muted_text(&other));
    }
    items.push(ui::styled_text(
        format!("{}: {primary_str}", env.t.primary_muscles),
        false,
        Some("dumbbell"),
        None,
    ));
    if let Some(sec) = secondary_str {
        items.push(ui::muted_text(format!(
            "{}: {sec}",
            env.t.secondary_muscles
        )));
    }
    items.push(ui::muted_text(facts_str));
    if !pictures.is_empty() {
        items.push(json!({
            "type": "pictures",
            "items": pictures,
            "label": env.t.pictures_source,
        }));
    }
    let (note_page, media) = &note_media;
    items.extend(note_media_nodes(media, &name, note_page, env));

    let page_control = if brulion::read(&name)?.is_some() {
        ui::link(&name, Some(env.t.open_page), None)
    } else {
        ui::button(
            env.t.create_page,
            "createPage",
            json!({ "id": item_id }),
            Some(json!({ "icon": "file-text" })),
        )
    };
    items.push(ui::row(vec![
        ui::button(
            env.t.add_to_today,
            "addToToday",
            json!({ "id": item_id }),
            Some(json!({ "primary": true, "icon": "plus" })),
        ),
        page_control,
    ]));

    let sessions = plugin.sessions.get(env.w)?;
    let days = days_from(&sessions_of(sessions, &name)?);
    if !days.is_empty() {
        let label = record_of(&days, env.w, env.t, &env.unit, env.comma)
            .unwrap_or_else(|| counted(env.t.sessions, days.len()));
        items.push(ui::open(
            label,
            "progress",
            json!({ "exercise": name }),
            Some(json!({ "icon": "chart-column" })),
        ));
    }

    items.push(ui::divider());
    items.push(ui::heading(env.t.instructions));
    if let Some(steps) = instructions_of(&item_id, &env.ui_lang)? {
        let lines: Vec<String> = steps
            .iter()
            .enumerate()
            .map(|(i, s)| format!("{}. {s}", i + 1))
            .collect();
        items.push(ui::markdown(lines.join("\n"), None));
    } else {
        items.push(ui::muted_text(env.t.no_instructions));
    }

    Ok(ui::column(items))
}

fn catalog_action(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    action: &str,
    args: &Value,
) -> Result<Value, String> {
    match action {
        "search" => {
            let v = args.get("value").map(val_to_str).unwrap_or_default();
            plugin.catalog_state.query = trim_ascii(&v).to_string();
            plugin.catalog_state.limit = 30;
            Ok(Value::Null)
        }
        "filter" => {
            let key = args.get("key").and_then(Value::as_str).unwrap_or("");
            let val = args.get("value").map(val_to_str).unwrap_or_default();
            match key {
                "muscle" => {
                    plugin.catalog_state.muscle = val;
                    plugin.catalog_state.limit = 30;
                }
                "equipment" => {
                    plugin.catalog_state.equipment = val;
                    plugin.catalog_state.limit = 30;
                }
                "category" => {
                    plugin.catalog_state.category = val;
                    plugin.catalog_state.limit = 30;
                }
                _ => {}
            }
            Ok(Value::Null)
        }
        "clear" => {
            plugin.catalog_state.query.clear();
            plugin.catalog_state.muscle.clear();
            plugin.catalog_state.equipment.clear();
            plugin.catalog_state.category.clear();
            plugin.catalog_state.limit = 30;
            Ok(Value::Null)
        }
        "more" => {
            plugin.catalog_state.limit += 30;
            Ok(Value::Null)
        }
        "addToToday" => {
            let id = args.get("id").map(val_to_str).unwrap_or_default();
            let cat = plugin.catalog()?;
            let Some(&idx) = cat.by_id.get(&id) else {
                return Ok(json!({ "message": env.t.unknown_exercise, "tone": "warning" }));
            };
            let name = cat.add_to_today(&cat.exercises[idx], &env.lang, env.w)?;
            Ok(json!({
                "message": fmt1(env.t.added_to_today, &name),
                "tone": "success",
            }))
        }
        "createPage" => {
            let id = args.get("id").map(val_to_str).unwrap_or_default();
            let cat = plugin.catalog()?;
            let Some(&idx) = cat.by_id.get(&id) else {
                return Ok(json!({ "message": env.t.unknown_exercise, "tone": "warning" }));
            };
            let item = &cat.exercises[idx];
            let name = Catalog::exercise_name(item, &env.lang);
            let msg = cat.create_exercise_page(item, &env.lang, env.w, env.t)?;
            Ok(json!({
                "message": msg,
                "button": { "label": env.t.open_page, "page": name },
            }))
        }
        _ => Err(format!("unknown catalog action: {action}")),
    }
}

impl SilowniaPlugin {
    pub fn short_date(&mut self, date: &str, ui_lang: &str) -> String {
        if self.month_cache_lang != ui_lang {
            self.month_cache_lang = ui_lang.to_string();
            self.month_cache = Default::default();
        }
        short_date(date, ui_lang, &mut self.month_cache)
    }
}
