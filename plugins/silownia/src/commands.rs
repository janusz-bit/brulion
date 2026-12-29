//! Commands, inline macros, and template variables for the Gym Log plugin.

use std::collections::HashMap;

use brulion_plugin_sdk::prelude::*;

use crate::catalog::{Catalog, Filters, IdLookup, catalog_note_media, instructions_of};
use crate::i18n::{counted, fmt1};
use crate::media::MediaItem;
use crate::parser::{format_entry, format_load, parse_entry, parse_weighing};
use crate::util::{
    add_days_iso, ctx_arg, fold_text, format_mass, round_decimals, shown, trim_ascii, val_to_f64,
};
use crate::weight::{weight_summary, write_weighing};
use crate::workout::{
    average_before, best_of, days_from, plan_pages, rest_seconds, sessions_of, volume_report,
    workout_text,
};
use crate::{Env, SilowniaPlugin};

pub fn handle_command(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    name: &str,
    params: &Value,
) -> Result<Value, String> {
    match name {
        "start" => cmd_start(plugin, env),
        "tidy" => cmd_tidy(env, params),
        "add-set" => cmd_add_set(env, params),
        "from-catalog" => cmd_from_catalog(plugin, env),
        "weight" => cmd_weight(plugin, env, params),
        "catalog-search" => cmd_catalog_search(plugin, env, params),
        "volume-report" => cmd_volume_report(plugin, env, params),
        "weights" => cmd_weights(plugin, env, params),
        _ => Err(format!("unknown command: {name}")),
    }
}

pub fn handle_macro(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    name: &str,
    params: &Value,
) -> Result<Value, String> {
    match name {
        "rekord" => macro_rekord(plugin, env, params),
        "sesje" => macro_sesje(plugin, env, params),
        "waga" => macro_waga(plugin, env),
        _ => Err(format!("unknown macro: {name}")),
    }
}

pub fn handle_variable(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    name: &str,
    params: &Value,
) -> Result<Value, String> {
    match name {
        "plan" => var_plan(plugin, env, params),
        _ => Err(format!("unknown variable: {name}")),
    }
}

// ---- Commands ---------------------------------------------------------------------------------

/// Reads a whole-number count argument (`limit`, `weeks`) floored and clamped to `1..=max`;
/// `default` when the argument is missing or not a number.
fn count_arg(args: Option<&Value>, key: &str, default: f64, max: f64) -> usize {
    args.and_then(|a| a.get(key))
        .and_then(val_to_f64)
        .unwrap_or(default)
        .floor()
        .clamp(1.0, max) as usize
}

fn cmd_start(plugin: &mut SilowniaPlugin, env: &Env) -> Result<Value, String> {
    let plans = plan_pages(env.w)?;
    if plans.is_empty() {
        return Ok(json!(env.t.no_plans));
    }
    let Some(plan) = brulion::choose(env.t.which_plan, &plans)? else {
        return Ok(json!(env.t.cancelled));
    };
    let sessions = plugin.sessions.get(env.w)?;
    let markdown = workout_text(&plan, env.w, &env.unit, env.comma, sessions)?;
    let today = brulion::today()?;
    brulion::append_to_journal(&today, &markdown)?;
    Ok(json!(fmt1(env.t.started, &plan)))
}

fn cmd_tidy(env: &Env, params: &Value) -> Result<Value, String> {
    let block = params.get("block");
    let text = block.and_then(|b| b.get("text")).and_then(Value::as_str);
    let entry = text.and_then(parse_entry);
    let (Some(block), Some(text), Some(entry)) = (block, text, entry) else {
        return Ok(json!(env.t.not_exercise));
    };
    if crate::parser::loses_explicit_weight(text, &entry) {
        return Ok(json!(env.t.tidy_kept_weight));
    }
    let ref_str = block
        .get("ref")
        .and_then(Value::as_str)
        .ok_or_else(|| "tidy: missing block ref".to_string())?;
    let task = block.get("task").and_then(Value::as_str);
    let formatted = format_entry(&entry, env.w, &env.unit, env.comma);
    brulion::replace_block(ref_str, &formatted, task)?;
    Ok(Value::Null)
}

fn cmd_add_set(env: &Env, params: &Value) -> Result<Value, String> {
    let block = params.get("block");
    let text = block.and_then(|b| b.get("text")).and_then(Value::as_str);
    let entry = text.and_then(parse_entry);
    let (Some(block), Some(text), Some(mut entry)) = (block, text, entry) else {
        return Ok(json!(env.t.not_exercise));
    };
    if crate::parser::loses_explicit_weight(text, &entry) {
        return Ok(json!(env.t.tidy_kept_weight));
    }
    let last = entry
        .sets
        .last()
        .cloned()
        .ok_or_else(|| "add-set: entry has no sets".to_string())?;
    let last_unit = last.unit.as_deref().unwrap_or(&env.unit);
    let step = if last_unit == "lb" { 5.0 } else { 2.5 };

    let fields = json!([
        {
            "key": "weight",
            "label": env.t.weight,
            "kind": "number",
            "value": last.weight.unwrap_or(0.0),
            "step": step,
            "unit": last_unit,
        },
        {
            "key": "reps",
            "label": env.t.reps,
            "kind": "number",
            "value": last.reps.unwrap_or(0),
            "step": 1,
        }
    ]);
    let Some(answer) = brulion::form(env.t.set, fields)? else {
        return Ok(json!(env.t.cancelled));
    };

    let mut set = last.clone();
    set.weight = answer.get("weight").and_then(val_to_f64).or(last.weight);
    let answered_reps = answer.get("reps").and_then(val_to_f64).map(|v| v as i64);
    set.reps = match (last.reps, answered_reps) {
        (None, Some(0)) => None,
        (_, Some(r)) => Some(r),
        (prev, None) => prev,
    };
    set.rpe = None;
    if set.weight.is_some_and(|w| w != 0.0) && set.bodyweight && last.weight.is_none() {
        set.bodyweight = false;
        if set.unit.is_none() {
            set.unit = Some(env.unit.clone());
        }
    }
    entry.sets.push(set);

    let ref_str = block
        .get("ref")
        .and_then(Value::as_str)
        .ok_or_else(|| "add-set: missing block ref".to_string())?;
    let task = block.get("task").and_then(Value::as_str);
    let formatted = format_entry(&entry, env.w, &env.unit, env.comma);
    brulion::replace_block(ref_str, &formatted, task)?;

    let props = block.get("props").and_then(Value::as_object);
    let rest = rest_seconds(props)?.clamp(1, 86_400);
    brulion::timer(rest, env.t.rest, env.t.next_set)?;
    Ok(Value::Null)
}

fn cmd_from_catalog(plugin: &mut SilowniaPlugin, env: &Env) -> Result<Value, String> {
    let query = brulion::ask(env.t.which_exercise)?;
    if trim_ascii(&query).is_empty() {
        return Ok(json!(env.t.cancelled));
    }
    let cat = plugin.catalog()?;
    let found = cat.search(&query, &Filters::default(), &env.ui_lang)?;
    if found.is_empty() {
        return Ok(json!(env.t.nothing_found));
    }
    let mut names: Vec<String> = Vec::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();
    for idx in found {
        let name = Catalog::exercise_name(&cat.exercises[idx], &env.lang).to_string();
        if !by_name.contains_key(&name) {
            by_name.insert(name.clone(), idx);
            names.push(name);
        }
        if names.len() >= 50 {
            break;
        }
    }
    let chosen = if names.len() == 1 {
        names[0].clone()
    } else {
        match brulion::choose(env.t.pick_exercise, &names)? {
            Some(c) => c,
            None => return Ok(json!(env.t.cancelled)),
        }
    };
    let Some(&idx) = by_name.get(&chosen) else {
        return Ok(json!(env.t.cancelled));
    };
    let msg = cat.create_exercise_page(&cat.exercises[idx], &env.lang, env.w, env.t)?;
    Ok(json!(msg))
}

fn cmd_weight(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let args = params.get("args");
    let date = match args
        .and_then(|a| a.get("date"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        Some(d) => d.to_string(),
        None => brulion::today()?,
    };
    if brulion::weekday(&date).is_err() {
        return Ok(json!({ "message": format!("{date}?"), "tone": "error" }));
    }

    let raw_weight_arg = args.and_then(|a| a.get("weight"));
    let raw_text_arg = args.and_then(|a| a.get("text"));
    let mut weight = raw_weight_arg.and_then(val_to_f64);
    let mut weight_unit = match args.and_then(|a| a.get("unit")).and_then(Value::as_str) {
        Some("lb") => "lb".to_string(),
        Some("kg") => "kg".to_string(),
        _ => env.unit.clone(),
    };
    let mut fat = args.and_then(|a| a.get("fat")).and_then(val_to_f64);
    let mut notes = args
        .and_then(|a| a.get("notes"))
        .and_then(Value::as_str)
        .map(|s| trim_ascii(s).to_string())
        .unwrap_or_default();

    if weight.is_none()
        && let Some(text) = raw_text_arg.and_then(Value::as_str)
    {
        if let Some(p) = parse_weighing(text, &env.unit) {
            weight = Some(p.weight);
            weight_unit = p.unit;
            fat = p.fat;
            let combined = format!("{} {notes}", p.notes);
            notes = trim_ascii(&combined).to_string();
        } else {
            weight = None;
            fat = None;
        }
    }

    if weight.is_none()
        && raw_weight_arg.is_none_or(Value::is_null)
        && raw_text_arg.is_none_or(Value::is_null)
    {
        let (_, days) = plugin.weights.get(&env.unit)?;
        let last = days.last();
        let default_w = match last {
            Some(d) => round_decimals(shown(d.kg, &env.unit), 1),
            None => {
                if env.unit == "lb" {
                    180.0
                } else {
                    80.0
                }
            }
        };
        let default_fat = last.and_then(|d| d.fat).unwrap_or(0.0);
        let fields = json!([
            {
                "key": "weight",
                "label": env.t.weight_field,
                "value": default_w,
                "step": 0.1,
                "unit": env.unit,
            },
            {
                "key": "fat",
                "label": env.t.fat_field,
                "value": default_fat,
                "step": 0.5,
                "unit": "%",
            }
        ]);
        let Some(answer) = brulion::form(env.t.body_weight, fields)? else {
            return Ok(json!(env.t.cancelled));
        };
        weight = answer.get("weight").and_then(val_to_f64);
        fat = answer.get("fat").and_then(val_to_f64);
        weight_unit = env.unit.clone();
    }

    let Some(w_val) = weight.filter(|&w| w > 0.0 && w <= 2000.0) else {
        return Ok(json!({ "message": env.t.weight_not_understood, "tone": "warning" }));
    };
    if let Some(f) = fat
        && (f <= 0.0 || f >= 100.0)
    {
        fat = None;
    }

    let line = write_weighing(&date, w_val, &weight_unit, fat, &notes, env.w, env.comma)?;
    Ok(json!({
        "message": fmt1(env.t.weight_saved, &line),
        "tone": "success",
        "date": date,
        "line": line,
    }))
}

fn cmd_catalog_search(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    params: &Value,
) -> Result<Value, String> {
    let args = params.get("args");
    let cat = plugin.catalog()?;
    if let Some(id) = args.and_then(|a| a.get("id")).and_then(Value::as_str) {
        let Some(&idx) = cat.by_id.get(id) else {
            return Ok(json!({ "error": env.t.unknown_exercise, "unknown": "id" }));
        };
        let item = &cat.exercises[idx];
        let mut row = cat.catalog_row(item, &env.lang);
        let steps = instructions_of(&item.id, &env.lang)?.unwrap_or_default();
        row.insert("instructions".into(), json!(steps));
        let mut attachments = None;
        let (page, media) =
            catalog_note_media(item, &env.lang, &mut attachments)?.unwrap_or_default();
        let media: Vec<Value> = media.iter().map(MediaItem::to_json).collect();
        row.insert("media".into(), json!(media));
        if !page.is_empty() {
            row.insert("mediaPage".into(), json!(page));
        }
        return Ok(json!({ "total": 1, "exercises": [Value::Object(row)] }));
    }

    let raw_muscle = args.and_then(|a| a.get("muscle")).and_then(Value::as_str);
    let raw_equipment = args
        .and_then(|a| a.get("equipment"))
        .and_then(Value::as_str);
    let raw_category = args.and_then(|a| a.get("category")).and_then(Value::as_str);

    let muscle = match Catalog::id_named(&cat.muscles, raw_muscle, Some(&cat.muscle_by_name))? {
        IdLookup::Empty => None,
        IdLookup::Found(id) => Some(id),
        IdLookup::Unknown => {
            return Ok(json!({
                "error": format!("{}?", raw_muscle.unwrap_or("")),
                "unknown": "muscle",
            }));
        }
    };
    let equipment = match Catalog::id_named(&cat.equipment, raw_equipment, None)? {
        IdLookup::Empty => None,
        IdLookup::Found(id) => Some(id),
        IdLookup::Unknown => {
            return Ok(json!({
                "error": format!("{}?", raw_equipment.unwrap_or("")),
                "unknown": "equipment",
            }));
        }
    };
    let category = match Catalog::id_named(&cat.categories, raw_category, None)? {
        IdLookup::Empty => None,
        IdLookup::Found(id) => Some(id),
        IdLookup::Unknown => {
            return Ok(json!({
                "error": format!("{}?", raw_category.unwrap_or("")),
                "unknown": "category",
            }));
        }
    };

    let filters = Filters {
        muscle: muscle.as_deref(),
        equipment: equipment.as_deref(),
        category: category.as_deref(),
    };
    let query = args
        .and_then(|a| a.get("query"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let found = cat.search(query, &filters, &env.ui_lang)?;
    let limit = count_arg(args, "limit", 20.0, 2000.0);

    let rows: Vec<Value> = found
        .iter()
        .take(limit)
        .map(|&idx| Value::Object(cat.catalog_row(&cat.exercises[idx], &env.lang)))
        .collect();
    Ok(json!({ "total": found.len(), "exercises": rows }))
}

fn cmd_volume_report(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    params: &Value,
) -> Result<Value, String> {
    let args = params.get("args");
    let weeks = count_arg(args, "weeks", 12.0, 104.0);

    let sessions = plugin.sessions.get(env.w)?;
    let (_, weight_days) = plugin.weights.get(&env.unit)?;
    let cat = crate::loaded_catalog(&mut plugin.catalog)?;
    let r = volume_report(weeks, sessions, weight_days, cat, &env.unit)?;

    let mut muscles_out: Vec<Value> = Vec::with_capacity(r.muscles.len());
    for row in &r.muscles {
        let volumes: Vec<f64> = row
            .volume
            .iter()
            .map(|&v| round_decimals(shown(v, &env.unit), 1))
            .collect();
        let average = average_before(&row.volume, r.first);
        let mut m = Map::new();
        m.insert("id".into(), json!(row.id));
        m.insert(
            "name".into(),
            json!(cat.name_in(&cat.muscles, &row.id, &env.ui_lang)),
        );
        m.insert("volume".into(), json!(volumes));
        m.insert("sets".into(), json!(row.sets));
        m.insert("current".into(), json!(volumes[weeks - 1]));
        m.insert("currentSets".into(), json!(row.sets[weeks - 1]));
        if let Some(avg) = average {
            m.insert(
                "average".into(),
                json!(round_decimals(shown(avg, &env.unit), 1)),
            );
        }
        muscles_out.push(Value::Object(m));
    }

    let totals: Vec<f64> = r
        .totals
        .iter()
        .map(|&v| round_decimals(shown(v, &env.unit), 1))
        .collect();
    let average = average_before(&r.totals, r.first);

    let mut out = Map::new();
    out.insert("unit".into(), json!(env.unit));
    out.insert("weeks".into(), json!(r.weeks));
    out.insert("totals".into(), json!(totals));
    out.insert("sets".into(), json!(r.sets));
    out.insert("current".into(), json!(totals[weeks - 1]));
    if let Some(avg) = average {
        out.insert(
            "average".into(),
            json!(round_decimals(shown(avg, &env.unit), 1)),
        );
    }
    out.insert("muscles".into(), Value::Array(muscles_out));
    out.insert("unassigned".into(), json!(r.unassigned));
    Ok(Value::Object(out))
}

fn cmd_weights(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let args = params.get("args");
    let from = args
        .and_then(|a| a.get("from"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let to = args
        .and_then(|a| a.get("to"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("9999-12-31");

    let (entries, days) = plugin.weights.get(&env.unit)?;
    let trend_of: HashMap<&str, f64> = days.iter().map(|d| (d.date.as_str(), d.trend)).collect();

    let mut list: Vec<Value> = Vec::new();
    for e in entries {
        if e.date.as_str() >= from && e.date.as_str() <= to {
            let mut item = Map::new();
            item.insert("date".into(), json!(e.date));
            item.insert("weight".into(), json!(e.weight));
            item.insert("unit".into(), json!(e.unit));
            item.insert("kg".into(), json!(round_decimals(e.kg, 2)));
            if let Some(f) = e.fat {
                item.insert("fat".into(), json!(f));
            }
            item.insert("notes".into(), json!(e.notes));
            let tr = trend_of.get(e.date.as_str()).copied().unwrap_or(e.kg);
            item.insert(
                "trend".into(),
                json!(round_decimals(shown(tr, &env.unit), 2)),
            );
            item.insert("line".into(), json!(e.line));
            item.insert("text".into(), json!(e.text));
            list.push(Value::Object(item));
        }
    }

    let s = weight_summary(days)?;
    let mut out = Map::new();
    out.insert("unit".into(), json!(env.unit));
    out.insert("entries".into(), Value::Array(list));
    if let Some(last) = &s.last {
        out.insert(
            "latest".into(),
            json!(round_decimals(shown(last.kg, &env.unit), 2)),
        );
        out.insert("latestDate".into(), json!(last.date));
    }
    if let Some(tr) = s.trend {
        out.insert(
            "trend".into(),
            json!(round_decimals(shown(tr, &env.unit), 2)),
        );
    }
    if let Some(c7) = s.change7 {
        out.insert(
            "change7".into(),
            json!(round_decimals(shown(c7, &env.unit), 2)),
        );
    }
    if let Some(c30) = s.change30 {
        out.insert(
            "change30".into(),
            json!(round_decimals(shown(c30, &env.unit), 2)),
        );
    }
    if let Some(f) = s.fat {
        out.insert("fat".into(), json!(f));
    }
    Ok(Value::Object(out))
}

// ---- Macros & Template Variables --------------------------------------------------------------

fn macro_rekord(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let exercise = trim_ascii(ctx_arg(params, 0));
    if exercise.is_empty() {
        return Ok(ui::muted_text(env.t.macro_no_exercise));
    }
    let sessions = plugin.sessions.get(env.w)?;
    let days = days_from(&sessions_of(sessions, exercise)?);
    let Some(best) = best_of(&days, &env.unit) else {
        return Ok(ui::muted_text(env.t.no_history));
    };
    let load = format_load(&best.set, env.w, &env.unit, env.comma);
    let reps = best.set.reps.unwrap_or(0);
    let est = format_mass(best.estimate, None, &env.unit, env.comma);
    Ok(json!([
        ui::heading(format!("{load} × {reps}")),
        ui::muted_text(format!(" (1RM ≈ {est}, {})", best.date)),
    ]))
}

fn macro_sesje(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let exercise = trim_ascii(ctx_arg(params, 0));
    if exercise.is_empty() {
        return Ok(ui::muted_text(env.t.macro_no_exercise));
    }
    let days_arg = params
        .get("args")
        .and_then(Value::as_array)
        .and_then(|arr| arr.get(1))
        .and_then(val_to_f64);
    let from = if let Some(d) = days_arg
        && d > 0.0
    {
        add_days_iso(&brulion::today()?, -(d.floor() as i64) + 1)?
    } else {
        String::new()
    };
    let sessions = plugin.sessions.get(env.w)?;
    let days = days_from(&sessions_of(sessions, exercise)?);
    let count = days.iter().filter(|d| d.date >= from).count();
    Ok(json!(counted(env.t.sessions, count)))
}

fn macro_waga(plugin: &mut SilowniaPlugin, env: &Env) -> Result<Value, String> {
    let (_, days) = plugin.weights.get(&env.unit)?;
    let summary = weight_summary(days)?;
    let Some(last) = summary.last else {
        return Ok(ui::muted_text(env.t.no_history));
    };
    let mass = format_mass(last.kg, None, &env.unit, env.comma);
    let trend = format_mass(last.trend, None, &env.unit, env.comma);
    let note = fmt1(env.t.trend_note, &trend);
    Ok(json!([
        ui::heading(mass),
        ui::muted_text(format!(" ({note}, {})", last.date)),
    ]))
}

fn var_plan(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let wanted = fold_text(ctx_arg(params, 0))?;
    let plans = plan_pages(env.w)?;
    let sessions = plugin.sessions.get(env.w)?;
    for plan in plans {
        if wanted.is_empty() || fold_text(&plan)? == wanted {
            let text = workout_text(&plan, env.w, &env.unit, env.comma, sessions)?;
            return Ok(json!(text));
        }
    }
    Ok(json!(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(key: &str, value: Value) -> Value {
        json!({ key: value })
    }

    #[test]
    fn count_arg_defaults_floors_and_clamps() {
        assert_eq!(count_arg(None, "limit", 20.0, 2000.0), 20);
        assert_eq!(count_arg(Some(&json!({})), "limit", 20.0, 2000.0), 20);
        assert_eq!(
            count_arg(Some(&args("limit", json!(50))), "limit", 20.0, 2000.0),
            50
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!(7.9))), "limit", 20.0, 2000.0),
            7
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!("12"))), "limit", 20.0, 2000.0),
            12
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!(0))), "limit", 20.0, 2000.0),
            1
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!(0.5))), "limit", 20.0, 2000.0),
            1
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!(-3))), "limit", 20.0, 2000.0),
            1
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!(2000))), "limit", 20.0, 2000.0),
            2000
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!(1e300))), "limit", 20.0, 2000.0),
            2000
        );
        assert_eq!(
            count_arg(Some(&args("weeks", json!(105))), "weeks", 12.0, 104.0),
            104
        );
        // Not a number: the default.
        assert_eq!(
            count_arg(Some(&args("limit", json!("dużo"))), "limit", 20.0, 2000.0),
            20
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!("2,5"))), "limit", 20.0, 2000.0),
            20
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!(null))), "limit", 20.0, 2000.0),
            20
        );
        assert_eq!(
            count_arg(Some(&args("limit", json!([5]))), "limit", 20.0, 2000.0),
            20
        );
        assert_eq!(
            count_arg(Some(&args("weeks", json!(true))), "weeks", 12.0, 104.0),
            12
        );
        // The key is looked up as given.
        assert_eq!(
            count_arg(Some(&args("Limit", json!(5))), "limit", 20.0, 2000.0),
            20
        );
    }

    #[test]
    fn count_arg_is_never_zero_for_non_finite_text() {
        // `f64::NAN.clamp(1.0, max)` is NaN and `NaN as usize` is 0: `weeks: "NaN"` made
        // `volume-report` index `totals[weeks - 1]` and trap.
        for text in ["NaN", "nan", "inf", "-inf", "Infinity", "1e999"] {
            assert_eq!(
                count_arg(Some(&args("weeks", json!(text))), "weeks", 12.0, 104.0),
                12,
                "{text}"
            );
            assert_eq!(
                count_arg(Some(&args("limit", json!(text))), "limit", 20.0, 2000.0),
                20,
                "{text}"
            );
        }
    }
}
