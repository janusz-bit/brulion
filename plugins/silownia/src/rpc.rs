//! Non-interactive structured commands for Wave A / Wave B `AppShell` RPC delegation:
//! `summary`, `log-set`, `start-plan`, `toggle-exercise`, `exercises`, and structured `weight`.

use std::collections::{BTreeMap, BTreeSet};

use brulion_plugin_sdk::prelude::*;

use crate::catalog::{Catalog, CatalogItem, instructions_of};
use crate::edit::{
    DEFAULT_REST_SECONDS, GymSet, GymUnit, LogSetEditSpec, ParsedNoteWorkout, ParsedPlanExercise,
    SetEditError, apply_log_set_to_line, apply_log_set_to_note, build_last_perf_map, code_lines,
    convert_weight, exercise_name, fold_key_pure, format_set_fragment, leading_indent,
    line_is_done, parse_distance_arg, parse_duration_arg, parse_flexible_f64, parse_note_weigh_in,
    parse_note_workouts, parse_optional_unit, parse_plan_page_exercises, parse_rest_seconds_u32,
    round1, round2, split_lines_raw, top_level_rest_in_note,
};
use crate::i18n::fmt1;
use crate::media::{MEDIA_KEYS, MediaItem, note_media};
use crate::parser::parse_weighing;
use crate::util::{
    FastMap, FastSet, KG_PER_LB, add_days_iso, days_between_iso, parse_iso_date, round_decimals,
    shown, trim_ascii, week_of_iso,
};
use crate::weight::write_weighing;
use crate::workout::rest_seconds;
use crate::{Env, SilowniaPlugin};

const PLAN_TAGS: [&str; 5] = [
    "plan-treningowy",
    "plan_treningowy",
    "workout-plan",
    "workout-plans",
    "trainingsplan",
];

const MAX_MEDIA_NOTES: usize = 500;
const DEFAULT_EXERCISES_LIMIT: usize = 40;
const MAX_EXERCISES_LIMIT: usize = 2000;

pub fn command_args(params: &Value) -> &Value {
    static EMPTY: Value = Value::Null;
    if let Some(args) = params.get("args")
        && args.is_object()
    {
        return args;
    }
    if params.is_object() { params } else { &EMPTY }
}

pub fn has_structured_weight_args(params: &Value) -> bool {
    if let Some(args) = params.get("args").and_then(Value::as_object)
        && !args.is_empty()
    {
        return true;
    }
    if let Some(obj) = params.as_object() {
        const WEIGHT_KEYS: [&str; 9] = [
            "weight",
            "text",
            "unit",
            "fat",
            "bodyFatPct",
            "body_fat_pct",
            "note",
            "notes",
            "date",
        ];
        if WEIGHT_KEYS.iter().any(|k| obj.contains_key(*k)) {
            return true;
        }
    }
    false
}

fn err_json(code: &str, message: impl Into<String>) -> Value {
    json!({
        "ok": false,
        "error": code,
        "message": message.into(),
    })
}

fn err_modified(code: &str, message: impl Into<String>) -> Value {
    json!({
        "ok": false,
        "modified": false,
        "error": code,
        "message": message.into(),
    })
}

pub fn classify_write_error(err: &str) -> (&'static str, String) {
    let low = err.to_ascii_lowercase();
    if low.contains("encrypted") || low.contains(".mdenc") {
        ("encrypted", err.to_string())
    } else if low.contains("permission denied")
        || low.contains("read-only")
        || low.contains("readonly")
    {
        ("read_only", err.to_string())
    } else if low.contains("not valid utf-8") || low.contains("utf-8") {
        ("not_utf8", err.to_string())
    } else if low.contains("stale:") {
        ("stale", err.to_string())
    } else if low.contains("not a block reference") {
        ("bad_argument", err.to_string())
    } else {
        ("write_failed", err.to_string())
    }
}

fn has_line_break(s: &str) -> bool {
    s.contains(['\n', '\r'])
}

fn normalize_path(path: &str) -> String {
    let replaced = path.trim().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        parts.push(part);
    }
    parts.join("/")
}

fn strip_md_ext(path: &str) -> &str {
    path.strip_suffix(".md")
        .or_else(|| path.strip_suffix(".MD"))
        .unwrap_or(path)
}

fn page_title_from_path(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    strip_md_ext(file).to_string()
}

fn default_gym_unit(env: &Env) -> GymUnit {
    if env.unit == "lb" {
        GymUnit::Lb
    } else {
        GymUnit::Kg
    }
}

fn resolve_date_arg(v: Option<&Value>) -> Result<String, Value> {
    match v {
        None | Some(Value::Null) => brulion::today().map_err(|e| err_json("internal", e)),
        Some(Value::String(s)) => {
            let trimmed = trim_ascii(s);
            if trimmed.is_empty() {
                return brulion::today().map_err(|e| err_json("internal", e));
            }
            if parse_iso_date(trimmed).is_none() || brulion::weekday(trimmed).is_err() {
                return Err(err_json(
                    "bad_argument",
                    format!("invalid ISO date: {trimmed}"),
                ));
            }
            Ok(trimmed.to_string())
        }
        _ => Err(err_json(
            "bad_argument",
            "date must be an ISO YYYY-MM-DD string",
        )),
    }
}

fn gym_set_json(set: &GymSet) -> Value {
    let mut m = Map::new();
    if let Some(w) = set.weight {
        m.insert("weight".into(), json!(w));
    }
    if let Some(r) = set.reps {
        m.insert("reps".into(), json!(r));
    }
    if let Some(rpe) = set.rpe {
        m.insert("rpe".into(), json!(rpe));
    }
    m.insert("bodyweight".into(), json!(set.bodyweight));
    if let Some(sec) = set.duration_sec {
        m.insert("durationSec".into(), json!(sec));
    }
    if let Some(km) = set.distance_km {
        m.insert("distanceKm".into(), json!(km));
    }
    Value::Object(m)
}

// ---- Weigh-ins, Workouts, Rest, & Plans Collection --------------------------------------------

#[derive(Debug, Clone)]
struct DayWeighIn {
    date: String,
    weight_target: f64,
    trend_target: f64,
    body_fat_pct: Option<f64>,
    note: String,
    page_id: String,
}

impl DayWeighIn {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("date".into(), json!(self.date));
        m.insert("weight".into(), json!(self.weight_target));
        m.insert("trend".into(), json!(self.trend_target));
        if let Some(bf) = self.body_fat_pct {
            m.insert("bodyFatPct".into(), json!(bf));
        }
        m.insert("note".into(), json!(self.note));
        m.insert("pageId".into(), json!(self.page_id));
        Value::Object(m)
    }
}

fn collect_weigh_ins(
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> Result<Vec<DayWeighIn>, String> {
    let mut day_paths: BTreeMap<String, String> = BTreeMap::new();
    for tag in ["waga", "weight"] {
        for block in brulion::blocks(json!({ "tag": tag, "journal": true }))? {
            let Some(date) = block.get("date").and_then(Value::as_str) else {
                continue;
            };
            let Some(path) = block.get("path").and_then(Value::as_str) else {
                continue;
            };
            day_paths
                .entry(date.to_string())
                .or_insert_with(|| path.to_string());
        }
    }

    let mut out = Vec::with_capacity(day_paths.len());
    let mut prev_trend: Option<(String, f64)> = None;
    for (date, path) in day_paths {
        let Some(content) = brulion::read(&path)? else {
            continue;
        };
        let Some((kg, bf, note)) = parse_note_weigh_in(&content, default_unit) else {
            continue;
        };
        let weight_in_target = convert_weight(kg, GymUnit::Kg, target_unit);
        let trend = match &prev_trend {
            None => weight_in_target,
            Some((prev_date, prev_val)) => {
                let gap = days_between_iso(prev_date, &date)?.max(1);
                let alpha = 1.0 - 0.9_f64.powi(gap as i32);
                prev_val + alpha * (weight_in_target - prev_val)
            }
        };
        prev_trend = Some((date.clone(), trend));
        out.push(DayWeighIn {
            date,
            weight_target: round1(weight_in_target),
            trend_target: round1(trend),
            body_fat_pct: bf.map(round1),
            note,
            page_id: path,
        });
    }
    Ok(out)
}

fn bodyweight_for_date(weigh_ins: &[DayWeighIn], date_iso: &str) -> Option<f64> {
    if weigh_ins.is_empty() {
        return None;
    }
    weigh_ins
        .iter()
        .rev()
        .find(|w| w.date.as_str() <= date_iso)
        .or_else(|| weigh_ins.first())
        .map(|w| w.weight_target)
}

fn page_rest_seconds(page_meta: Option<&Value>, content: &str) -> Option<u32> {
    if let Some(props) = page_meta
        .and_then(|p| p.get("props"))
        .and_then(Value::as_object)
    {
        for key in ["przerwa", "rest"] {
            if let Some(raw) = props.get(key).and_then(Value::as_str)
                && let Some(secs) = parse_rest_seconds_u32(raw)
            {
                return Some(secs);
            }
        }
    }
    top_level_rest_in_note(content)
}

fn resolve_plan_rest(
    target: &str,
    from_path: &str,
    cache: &mut FastMap<String, Option<u32>>,
) -> Result<Option<u32>, String> {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return Ok(None);
    }
    let page_target = trimmed.split('#').next().unwrap_or("").trim();
    if page_target.is_empty() {
        return Ok(None);
    }
    let Some(page_obj) = brulion::page(page_target)? else {
        return Ok(None);
    };
    let Some(plan_path) = page_obj.get("path").and_then(Value::as_str) else {
        return Ok(None);
    };
    if normalize_path(plan_path) == normalize_path(from_path) {
        return Ok(None);
    }
    if let Some(&cached) = cache.get(plan_path) {
        return Ok(cached);
    }
    let content = brulion::read(plan_path)?.unwrap_or_default();
    let rest = page_rest_seconds(Some(&page_obj), &content);
    cache.insert(plan_path.to_string(), rest);
    Ok(rest)
}

struct FullWorkout {
    parsed: ParsedNoteWorkout,
    rest_seconds: u32,
}

fn collect_all_workouts(
    default_unit: GymUnit,
    target_unit: GymUnit,
    default_rest_seconds: u32,
    weigh_ins: &[DayWeighIn],
    plan_rests: &mut FastMap<String, Option<u32>>,
) -> Result<Vec<FullWorkout>, String> {
    let mut journal_pages: BTreeSet<(String, String)> = BTreeSet::new();
    for tag in ["trening", "workout"] {
        for block in brulion::blocks(json!({ "tag": tag, "journal": true }))? {
            let Some(date) = block.get("date").and_then(Value::as_str) else {
                continue;
            };
            let Some(path) = block.get("path").and_then(Value::as_str) else {
                continue;
            };
            journal_pages.insert((date.to_string(), path.to_string()));
        }
    }

    let mut workouts = Vec::new();
    for (date, path) in journal_pages {
        let Some(content) = brulion::read(&path)? else {
            continue;
        };
        let bw = bodyweight_for_date(weigh_ins, &date);
        for parsed in parse_note_workouts(&content, &path, &date, default_unit, target_unit, bw) {
            let rest_seconds = parsed
                .explicit_rest_seconds
                .or_else(|| {
                    parsed.plan_name.as_deref().and_then(|p| {
                        resolve_plan_rest(p, &parsed.page_id, plan_rests)
                            .ok()
                            .flatten()
                    })
                })
                .unwrap_or(default_rest_seconds);
            workouts.push(FullWorkout {
                parsed,
                rest_seconds,
            });
        }
    }
    Ok(workouts)
}

struct CollectedPlan {
    page_id: String,
    title: String,
    aliases: Vec<String>,
    rest_seconds: u32,
    exercises: Vec<(ParsedPlanExercise, String)>,
}

impl CollectedPlan {
    fn to_json(&self) -> Value {
        let exs: Vec<Value> = self
            .exercises
            .iter()
            .map(|(ex, _)| {
                let mut m = Map::new();
                m.insert("name".into(), json!(ex.name));
                m.insert("targetSets".into(), json!(ex.target_sets));
                m.insert("targetReps".into(), json!(ex.target_reps));
                if let Some(sw) = ex.suggested_weight {
                    m.insert("suggestedWeight".into(), json!(sw));
                }
                m.insert("progressionStep".into(), json!(ex.progression_step));
                if let Some(dur) = ex.target_duration_sec {
                    m.insert("targetDurationSec".into(), json!(dur));
                }
                if let Some(dist) = ex.target_distance_km {
                    m.insert("targetDistanceKm".into(), json!(dist));
                }
                if !ex.sets.is_empty() {
                    m.insert(
                        "sets".into(),
                        Value::Array(ex.sets.iter().map(gym_set_json).collect()),
                    );
                }
                if let Some(summary) = &ex.sets_summary {
                    m.insert("setsSummary".into(), json!(summary));
                }
                Value::Object(m)
            })
            .collect();
        json!({
            "pageId": self.page_id,
            "title": self.title,
            "restSeconds": self.rest_seconds,
            "exercises": exs,
        })
    }
}

fn split_prop_list(raw: &str) -> Vec<String> {
    raw.split([',', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn extract_aliases(page_meta: Option<&Value>) -> Vec<String> {
    let Some(props) = page_meta
        .and_then(|p| p.get("props"))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    for key in ["aliases", "alias"] {
        if let Some(raw) = props.get(key).and_then(Value::as_str) {
            return split_prop_list(raw);
        }
    }
    Vec::new()
}

fn collect_all_plans(
    default_unit: GymUnit,
    target_unit: GymUnit,
    default_rest_seconds: u32,
    comma: bool,
    polish_bw: bool,
    workouts: &[FullWorkout],
) -> Result<Vec<CollectedPlan>, String> {
    let mut plan_paths: Vec<String> = Vec::new();
    let mut seen: FastSet<String> = FastSet::default();
    for tag in PLAN_TAGS {
        for path in brulion::pages(Some(json!({ "tag": tag, "paths": true })))? {
            if seen.insert(path.clone()) {
                plan_paths.push(path);
            }
        }
        // Also discover non-journal pages tagged with an inline `#plan-treningowy` / `#workout-plan`
        // hashtag (e.g. `#plan-treningowy` on a paragraph line without `tags::`).
        for block in brulion::blocks(json!({ "tag": tag }))? {
            if block.get("date").is_some() {
                continue;
            }
            if let Some(path) = block.get("path").and_then(Value::as_str)
                && seen.insert(path.to_string())
            {
                plan_paths.push(path.to_string());
            }
        }
    }

    let raw_workouts: Vec<ParsedNoteWorkout> = workouts.iter().map(|w| w.parsed.clone()).collect();
    let last_perf = build_last_perf_map(&raw_workouts, default_unit, target_unit);

    let mut plans = Vec::new();
    for path in plan_paths {
        let Some(content) = brulion::read(&path)? else {
            continue;
        };
        let page_meta = brulion::page(&path)?;
        let title = page_meta
            .as_ref()
            .and_then(|p| p.get("name"))
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| page_title_from_path(&path));
        let aliases = extract_aliases(page_meta.as_ref());
        let rest_seconds =
            page_rest_seconds(page_meta.as_ref(), &content).unwrap_or(default_rest_seconds);
        let exercises = parse_plan_page_exercises(
            &content,
            &path,
            default_unit,
            target_unit,
            comma,
            polish_bw,
            &last_perf,
        );
        if !exercises.is_empty() {
            plans.push(CollectedPlan {
                page_id: path,
                title,
                aliases,
                rest_seconds,
                exercises,
            });
        }
    }
    plans.sort_by_key(|p| p.title.to_lowercase());
    Ok(plans)
}

// ---- Exercise Media & Curated Starter Catalog -------------------------------------------------

#[derive(Debug, Clone)]
struct ExerciseMediaNote {
    name: String,
    page_id: String,
    catalog_id: Option<String>,
    aliases: Vec<String>,
    media: Vec<MediaItem>,
}

impl ExerciseMediaNote {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("name".into(), json!(self.name));
        m.insert("pageId".into(), json!(self.page_id));
        if let Some(cid) = &self.catalog_id {
            m.insert("catalogId".into(), json!(cid));
        }
        if !self.aliases.is_empty() {
            m.insert("aliases".into(), json!(self.aliases));
        }
        m.insert(
            "media".into(),
            Value::Array(self.media.iter().map(MediaItem::to_json).collect()),
        );
        Value::Object(m)
    }
}

fn collect_exercise_media_notes(
    workouts: &[FullWorkout],
    starter_names: &[String],
) -> Result<Vec<ExerciseMediaNote>, String> {
    let mut query_props: Vec<&str> = Vec::with_capacity(MEDIA_KEYS.len() + 2);
    query_props.push("katalog");
    query_props.push("catalog");
    query_props.extend_from_slice(MEDIA_KEYS);

    let mut candidate_paths: Vec<String> = Vec::new();
    let mut seen_paths: FastSet<String> = FastSet::default();
    for path in brulion::pages(Some(json!({ "prop": query_props, "paths": true })))? {
        if seen_paths.insert(path.clone()) {
            candidate_paths.push(path);
        }
    }

    let mut seen_names: FastSet<String> = FastSet::default();
    for name in starter_names.iter().chain(
        workouts
            .iter()
            .flat_map(|w| w.parsed.exercises.iter().map(|e| &e.name)),
    ) {
        let key = fold_key_pure(name);
        if !seen_names.insert(key) {
            continue;
        }
        if let Some(p) = brulion::page(name)?
            && let Some(path) = p.get("path").and_then(Value::as_str)
            && seen_paths.insert(path.to_string())
        {
            candidate_paths.push(path.to_string());
        }
    }

    let mut exercise_keys: FastSet<String> =
        starter_names.iter().map(|s| fold_key_pure(s)).collect();
    for w in workouts {
        for e in &w.parsed.exercises {
            exercise_keys.insert(fold_key_pure(&e.name));
        }
    }

    let mut attachments: Option<Vec<String>> = None;
    let mut out = Vec::new();
    for path in candidate_paths {
        if out.len() >= MAX_MEDIA_NOTES {
            break;
        }
        let Some(page_obj) = brulion::page(&path)? else {
            continue;
        };
        if page_obj.get("date").is_some() {
            continue;
        }
        let title = page_obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| page_title_from_path(&path));
        let aliases = extract_aliases(Some(&page_obj));
        let mut props_list: Vec<(String, String)> = Vec::new();
        let mut catalog_id: Option<String> = None;
        let mut has_media_key = false;

        if let Some(props_obj) = page_obj.get("props").and_then(Value::as_object) {
            for (k, v) in props_obj {
                let low = k.trim().to_lowercase();
                if matches!(low.as_str(), "katalog" | "catalog") {
                    catalog_id = v
                        .as_str()
                        .and_then(|s| s.split(',').next())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                }
                if crate::media::is_media_key(&low)
                    && let Some(val_str) = v.as_str()
                {
                    has_media_key = true;
                    props_list.push((low, val_str.to_string()));
                }
            }
        }

        let about_exercise = catalog_id.is_some()
            || exercise_keys.contains(&fold_key_pure(&title))
            || aliases
                .iter()
                .any(|a| exercise_keys.contains(&fold_key_pure(a)));
        if !has_media_key && !about_exercise {
            continue;
        }
        let Some(content) = brulion::read(&path)? else {
            continue;
        };
        if !has_media_key && !content.contains("![") {
            continue;
        }
        let att_ref = match &attachments {
            Some(list) => list.as_slice(),
            None => {
                attachments = Some(brulion::attachments()?);
                attachments.as_deref().unwrap_or(&[])
            }
        };
        let media = note_media(&props_list, &content, &path, att_ref);
        if media.is_empty() {
            continue;
        }
        out.push(ExerciseMediaNote {
            name: title,
            page_id: path,
            catalog_id,
            aliases,
            media,
        });
    }
    Ok(out)
}

fn find_note_media<'a>(
    notes: &'a [ExerciseMediaNote],
    name: &str,
    catalog_id: Option<&str>,
) -> Option<&'a [MediaItem]> {
    let key = fold_key_pure(name);
    notes
        .iter()
        .find(|n| {
            fold_key_pure(&n.name) == key || n.aliases.iter().any(|a| fold_key_pure(a) == key)
        })
        .or_else(|| {
            let cid = catalog_id?;
            notes.iter().find(|n| n.catalog_id.as_deref() == Some(cid))
        })
        .map(|n| n.media.as_slice())
}

fn starter_catalog(ui_lang: &str, cat: &Catalog, media_notes: &[ExerciseMediaNote]) -> Vec<Value> {
    type Row<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a str,
        &'a [&'a str],
        &'a [&'a str],
        &'a str,
        &'a str,
        &'a str,
    );
    let pl = ui_lang.starts_with("pl");
    let de = ui_lang.starts_with("de");
    let entries: &[Row<'_>] = &[
        (
            "back-squat",
            "Przysiad ze sztangą",
            "Back Squat",
            "Kniebeuge",
            &["Quads", "Glutes"],
            &["Hamstrings", "Core"],
            "barbell",
            "strength",
            "intermediate",
        ),
        (
            "bench-press",
            "Wyciskanie leżąc",
            "Bench Press",
            "Bankdrücken",
            &["Chest"],
            &["Triceps", "Shoulders"],
            "barbell",
            "strength",
            "intermediate",
        ),
        (
            "deadlift",
            "Martwy ciąg",
            "Deadlift",
            "Kreuzheben",
            &["Back", "Hamstrings"],
            &["Glutes", "Forearms"],
            "barbell",
            "strength",
            "intermediate",
        ),
        (
            "overhead-press",
            "Wyciskanie żołnierskie",
            "Overhead Press",
            "Schulterdrücken",
            &["Shoulders"],
            &["Triceps", "Core"],
            "barbell",
            "strength",
            "intermediate",
        ),
        (
            "pull-up",
            "Podciąganie",
            "Pull-Up",
            "Klimmzug",
            &["Back"],
            &["Biceps", "Forearms"],
            "bodyweight",
            "strength",
            "intermediate",
        ),
        (
            "barbell-row",
            "Wiosłowanie sztangą",
            "Barbell Row",
            "Langhantelrudern",
            &["Back"],
            &["Biceps", "Rear Delts"],
            "barbell",
            "strength",
            "intermediate",
        ),
        (
            "dip",
            "Dipy",
            "Parallel Bar Dip",
            "Dips",
            &["Chest", "Triceps"],
            &["Shoulders"],
            "bodyweight",
            "strength",
            "intermediate",
        ),
        (
            "romanian-deadlift",
            "Rumuński martwy ciąg",
            "Romanian Deadlift",
            "Rumänisches Kreuzheben",
            &["Hamstrings", "Glutes"],
            &["Lower Back"],
            "barbell",
            "strength",
            "beginner",
        ),
        (
            "bulgarian-split-squat",
            "Przysiad bułgarski",
            "Bulgarian Split Squat",
            "Bulgarische Kniebeuge",
            &["Quads", "Glutes"],
            &["Core"],
            "dumbbell",
            "strength",
            "intermediate",
        ),
        (
            "incline-dumbbell-press",
            "Wyciskanie hantli na skosie",
            "Incline Dumbbell Press",
            "Schrägbankdrücken Kurzhantel",
            &["Chest"],
            &["Shoulders", "Triceps"],
            "dumbbell",
            "strength",
            "beginner",
        ),
        (
            "lateral-raise",
            "Wznosy bokiem",
            "Lateral Raise",
            "Seitheben",
            &["Shoulders"],
            &[],
            "dumbbell",
            "strength",
            "beginner",
        ),
        (
            "bicep-curl",
            "Uginanie ramion",
            "Dumbbell Curl",
            "Bizepscurls",
            &["Biceps"],
            &["Forearms"],
            "dumbbell",
            "strength",
            "beginner",
        ),
        (
            "tricep-pushdown",
            "Prostowanie na wyciągu",
            "Cable Tricep Pushdown",
            "Trizepsdrücken am Kabel",
            &["Triceps"],
            &[],
            "cable",
            "strength",
            "beginner",
        ),
        (
            "plank",
            "Deska",
            "Plank",
            "Unterarmstütz",
            &["Core"],
            &["Shoulders"],
            "bodyweight",
            "core",
            "beginner",
        ),
        (
            "hip-thrust",
            "Hip Thrust",
            "Barbell Hip Thrust",
            "Hip Thrust",
            &["Glutes"],
            &["Hamstrings"],
            "barbell",
            "strength",
            "beginner",
        ),
        (
            "running",
            "Bieg",
            "Running",
            "Laufen",
            &["Cardio"],
            &["Legs"],
            "none",
            "cardio",
            "beginner",
        ),
    ];

    entries
        .iter()
        .copied()
        .map(
            |(id, name_pl, name_en, name_de, prim, sec, equip, cat_name, level)| {
                let name = if pl {
                    name_pl
                } else if de {
                    name_de
                } else {
                    name_en
                };
                let matched_item = cat
                    .item_named(id)
                    .or_else(|| cat.item_named(name_en))
                    .or_else(|| cat.item_named(name));
                let pictures = matched_item
                    .map(|item| cat.picture_urls(item))
                    .unwrap_or_default();
                let resolved_cid = matched_item.map(|item| item.id.as_str());
                let media = find_note_media(media_notes, name, resolved_cid).unwrap_or(&[]);

                let mut m = Map::new();
                m.insert("id".into(), json!(id));
                m.insert("name".into(), json!(name));
                m.insert("primaryMuscles".into(), json!(prim));
                m.insert("secondaryMuscles".into(), json!(sec));
                m.insert("equipment".into(), json!(equip));
                m.insert("category".into(), json!(cat_name));
                m.insert("level".into(), json!(level));
                m.insert("instructions".into(), json!(Vec::<String>::new()));
                if !pictures.is_empty() {
                    m.insert("pictures".into(), json!(pictures));
                }
                if !media.is_empty() {
                    m.insert(
                        "media".into(),
                        Value::Array(media.iter().map(MediaItem::to_json).collect()),
                    );
                }
                Value::Object(m)
            },
        )
        .collect()
}

fn starter_names(ui_lang: &str) -> Vec<String> {
    let pl = ui_lang.starts_with("pl");
    let de = ui_lang.starts_with("de");
    [
        ("Przysiad ze sztangą", "Back Squat", "Kniebeuge"),
        ("Wyciskanie leżąc", "Bench Press", "Bankdrücken"),
        ("Martwy ciąg", "Deadlift", "Kreuzheben"),
        (
            "Wyciskanie żołnierskie",
            "Overhead Press",
            "Schulterdrücken",
        ),
        ("Podciąganie", "Pull-Up", "Klimmzug"),
        ("Wiosłowanie sztangą", "Barbell Row", "Langhantelrudern"),
        ("Dipy", "Parallel Bar Dip", "Dips"),
        (
            "Rumuński martwy ciąg",
            "Romanian Deadlift",
            "Rumänisches Kreuzheben",
        ),
        (
            "Przysiad bułgarski",
            "Bulgarian Split Squat",
            "Bulgarische Kniebeuge",
        ),
        (
            "Wyciskanie hantli na skosie",
            "Incline Dumbbell Press",
            "Schrägbankdrücken Kurzhantel",
        ),
        ("Wznosy bokiem", "Lateral Raise", "Seitheben"),
        ("Uginanie ramion", "Dumbbell Curl", "Bizepscurls"),
        (
            "Prostowanie na wyciągu",
            "Cable Tricep Pushdown",
            "Trizepsdrücken am Kabel",
        ),
        ("Deska", "Plank", "Unterarmstütz"),
        ("Hip Thrust", "Barbell Hip Thrust", "Hip Thrust"),
        ("Bieg", "Running", "Laufen"),
    ]
    .into_iter()
    .map(|(p, e, d)| {
        if pl {
            p.to_string()
        } else if de {
            d.to_string()
        } else {
            e.to_string()
        }
    })
    .collect()
}

fn workout_to_json(
    w: &FullWorkout,
    cat: &Catalog,
    ui_lang: &str,
    muscle_cache: &FastMap<String, (Vec<String>, Vec<String>)>,
    media_notes: &[ExerciseMediaNote],
    attach_media: bool,
) -> Value {
    let exercises: Vec<Value> = w
        .parsed
        .exercises
        .iter()
        .map(|ex| {
            let key = fold_key_pure(&ex.name);
            let primary_ids = muscle_cache
                .get(&key)
                .map(|(p, _)| p.as_slice())
                .unwrap_or(&[]);
            let muscles: Vec<String> = if primary_ids.is_empty() {
                vec!["Other".to_string()]
            } else {
                primary_ids
                    .iter()
                    .map(|id| cat.name_in(&cat.muscles, id, ui_lang).to_string())
                    .collect()
            };

            let mut m = Map::new();
            m.insert("id".into(), json!(ex.id));
            m.insert("name".into(), json!(ex.name));
            m.insert("pageId".into(), json!(ex.page_id));
            m.insert("line".into(), json!(ex.line));
            m.insert("done".into(), json!(ex.done));
            m.insert("rawSummary".into(), json!(ex.raw_summary));
            m.insert(
                "sets".into(),
                Value::Array(ex.sets.iter().map(gym_set_json).collect()),
            );
            m.insert("volume".into(), json!(ex.volume));
            if let Some(est) = ex.est_1rm {
                m.insert("est1rm".into(), json!(est));
            }
            if let Some(lw) = ex.last_weight {
                m.insert("lastWeight".into(), json!(lw));
            }
            if let Some(lr) = ex.last_reps {
                m.insert("lastReps".into(), json!(lr));
            }
            m.insert("muscles".into(), json!(muscles));

            if attach_media {
                let matched_cat = cat.item_named(&ex.name);
                if let Some(item) = matched_cat {
                    m.insert("catalogId".into(), json!(item.id));
                    let pics = cat.picture_urls(item);
                    if !pics.is_empty() {
                        m.insert("pictures".into(), json!(pics));
                    }
                }
                let cid = matched_cat.map(|item| item.id.as_str());
                if let Some(media) = find_note_media(media_notes, &ex.name, cid)
                    && !media.is_empty()
                {
                    m.insert(
                        "media".into(),
                        Value::Array(media.iter().map(MediaItem::to_json).collect()),
                    );
                }
            }
            Value::Object(m)
        })
        .collect();

    let mut wm = Map::new();
    wm.insert("date".into(), json!(w.parsed.date));
    wm.insert("pageId".into(), json!(w.parsed.page_id));
    wm.insert("title".into(), json!(w.parsed.title));
    if let Some(pn) = &w.parsed.plan_name {
        wm.insert("planName".into(), json!(pn));
    }
    wm.insert("restSeconds".into(), json!(w.rest_seconds));
    wm.insert("exercises".into(), Value::Array(exercises));
    wm.insert("totalSets".into(), json!(w.parsed.total_sets));
    wm.insert("totalVolume".into(), json!(w.parsed.total_volume));
    Value::Object(wm)
}

fn compute_progress_json(workouts: &[FullWorkout], exercise_filter: Option<&str>) -> Vec<Value> {
    let mut by_key: BTreeMap<String, (String, Vec<Value>, f64, f64)> = BTreeMap::new();
    for w in workouts {
        for ex in &w.parsed.exercises {
            if !ex.done || ex.sets.is_empty() {
                continue;
            }
            let top_weight = ex
                .sets
                .iter()
                .filter_map(|s| if s.bodyweight { None } else { s.weight })
                .fold(0.0_f64, f64::max);
            let est_1rm = ex.est_1rm.unwrap_or(top_weight);
            if top_weight <= 0.0 && ex.volume <= 0.0 {
                continue;
            }
            let key = fold_key_pure(&ex.name);
            if let Some(wanted) = exercise_filter
                && key != wanted
            {
                continue;
            }
            let top_r = round1(top_weight);
            let est_r = round1(est_1rm);
            let entry = by_key
                .entry(key)
                .or_insert_with(|| (ex.name.clone(), Vec::new(), 0.0, 0.0));
            entry.2 = entry.2.max(top_r);
            entry.3 = entry.3.max(est_r);
            entry.1.push(json!({
                "date": w.parsed.date,
                "topWeight": top_r,
                "est1rm": est_r,
                "volume": ex.volume,
                "sets": ex.sets.len(),
                "summary": ex.raw_summary,
            }));
        }
    }

    let mut rows: Vec<(usize, String, Value)> = by_key
        .into_values()
        .map(|(name, history, pr_weight, pr_1rm)| {
            let sessions = history.len();
            let last_date = history
                .last()
                .and_then(|p| p.get("date"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let sort_name = name.to_lowercase();
            let dto = json!({
                "name": name,
                "prWeight": round1(pr_weight),
                "pr1rm": round1(pr_1rm),
                "sessions": sessions,
                "lastDate": last_date,
                "history": history,
            });
            (sessions, sort_name, dto)
        })
        .collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    rows.into_iter().map(|(_, _, dto)| dto).collect()
}

fn compute_weekly_volume_json(
    workouts: &[FullWorkout],
    today: &str,
    weeks: usize,
    cat: &Catalog,
    ui_lang: &str,
    muscle_cache: &FastMap<String, (Vec<String>, Vec<String>)>,
) -> Result<Vec<Value>, String> {
    let week_start = brulion::week_start()?;
    let current_week = week_of_iso(today, week_start)?;
    let first_week = add_days_iso(&current_week, -7 * (weeks as i64 - 1))?;

    let mut week_starts: Vec<String> = Vec::with_capacity(weeks);
    let mut week_index: FastMap<String, usize> = FastMap::default();
    for i in 0..weeks {
        let ws = add_days_iso(&first_week, 7 * (i as i64))?;
        week_index.insert(ws.clone(), i);
        week_starts.push(ws);
    }

    let mut matrix: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    let mut date_to_week: FastMap<String, Option<usize>> = FastMap::default();

    for w in workouts {
        if w.parsed.date < first_week {
            continue;
        }
        let wk_opt = if let Some(&cached) = date_to_week.get(&w.parsed.date) {
            cached
        } else {
            let ws = week_of_iso(&w.parsed.date, week_start)?;
            let idx = week_index.get(&ws).copied();
            date_to_week.insert(w.parsed.date.clone(), idx);
            idx
        };
        let Some(wk_idx) = wk_opt else {
            continue;
        };

        for ex in &w.parsed.exercises {
            if !ex.done || ex.sets.is_empty() {
                continue;
            }
            let set_count = ex.sets.len() as f64;
            let key = fold_key_pure(&ex.name);
            let (primary, secondary) = muscle_cache
                .get(&key)
                .map(|(p, s)| (p.as_slice(), s.as_slice()))
                .unwrap_or((&[], &[]));

            if primary.is_empty() && secondary.is_empty() {
                let row = matrix
                    .entry("Other".to_string())
                    .or_insert_with(|| vec![(0.0, 0.0); weeks]);
                row[wk_idx].0 += set_count;
                row[wk_idx].1 += ex.volume;
                continue;
            }

            for id in primary {
                let label = cat.name_in(&cat.muscles, id, ui_lang).to_string();
                let row = matrix
                    .entry(label)
                    .or_insert_with(|| vec![(0.0, 0.0); weeks]);
                row[wk_idx].0 += set_count;
                row[wk_idx].1 += ex.volume;
            }
            for id in secondary {
                let label = cat.name_in(&cat.muscles, id, ui_lang).to_string();
                let row = matrix
                    .entry(label)
                    .or_insert_with(|| vec![(0.0, 0.0); weeks]);
                row[wk_idx].0 += set_count * 0.5;
                row[wk_idx].1 += ex.volume * 0.5;
            }
        }
    }

    let denom = weeks.max(1) as f64;
    let mut rows: Vec<(f64, f64, String, Value)> = matrix
        .into_iter()
        .map(|(muscle, buckets)| {
            let last = buckets.last().copied().unwrap_or((0.0, 0.0));
            let sum_sets: f64 = buckets.iter().map(|b| b.0).sum();
            let sum_vol: f64 = buckets.iter().map(|b| b.1).sum();
            let this_week_vol = round1(last.1);
            let avg_vol = round1(sum_vol / denom);
            let week_dtos: Vec<Value> = week_starts
                .iter()
                .zip(buckets.iter())
                .map(|(ws, &(sets, vol))| {
                    json!({
                        "weekLabel": ws.get(5..).unwrap_or(ws.as_str()),
                        "sets": round1(sets),
                        "volume": round1(vol),
                    })
                })
                .collect();
            let dto = json!({
                "muscle": muscle,
                "thisWeekSets": round1(last.0),
                "thisWeekVolume": this_week_vol,
                "avgWeeklySets": round1(sum_sets / denom),
                "avgWeeklyVolume": avg_vol,
                "weeks": week_dtos,
            });
            (this_week_vol, avg_vol, muscle, dto)
        })
        .collect();

    rows.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    Ok(rows.into_iter().map(|(_, _, _, dto)| dto).collect())
}

fn compute_own_exercises_json(
    workouts: &[FullWorkout],
    plans: &[CollectedPlan],
    today: &str,
) -> Vec<Value> {
    let (done, open): (Vec<_>, Vec<_>) = workouts
        .iter()
        .flat_map(|w| {
            w.parsed
                .exercises
                .iter()
                .map(move |e| (w.parsed.date == today, e))
        })
        .filter(|(_, e)| e.linked || !e.sets.is_empty())
        .partition(|(_, e)| e.done);

    let just_done = done.iter().rev().find(|(is_today, _)| *is_today);
    let planned_today = open.iter().filter(|(is_today, _)| *is_today);
    let only_planned = plans
        .iter()
        .flat_map(|p| p.exercises.iter().map(|(e, _)| e));

    let mut own: Vec<(String, Option<GymSet>)> = Vec::new();
    let mut places: FastMap<String, usize> = FastMap::default();

    for (name, set) in just_done
        .into_iter()
        .map(|(_, e)| (e.name.clone(), e.sets.last().copied()))
        .chain(planned_today.map(|(_, e)| (e.name.clone(), e.sets.first().copied())))
        .chain(
            done.iter()
                .rev()
                .map(|(_, e)| (e.name.clone(), e.sets.last().copied())),
        )
        .chain(only_planned.map(|e| (e.name.clone(), e.template_set)))
    {
        let place = *places.entry(fold_key_pure(&name)).or_insert(own.len());
        match own.get_mut(place) {
            Some(known) => known.1 = known.1.take().or(set),
            None => own.push((name, set)),
        }
    }

    own.into_iter()
        .map(|(name, last)| {
            let mut m = Map::new();
            m.insert("name".into(), json!(name));
            if let Some(s) = last {
                m.insert("last".into(), gym_set_json(&s));
            }
            Value::Object(m)
        })
        .collect()
}

// ---- Command 1: `summary` ---------------------------------------------------------------------

pub fn cmd_summary(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    params: &Value,
) -> Result<Value, String> {
    let args = command_args(params);
    let today = match resolve_date_arg(args.get("date")) {
        Ok(d) => d,
        Err(err) => return Ok(err),
    };
    let default_unit = default_gym_unit(env);
    let target_unit = match parse_optional_unit(args.get("unit"), default_unit) {
        Ok(u) => u,
        Err(msg) => return Ok(err_json("bad_argument", msg)),
    };
    let weeks = match args.get("weeks") {
        None | Some(Value::Null) => 6usize,
        Some(v) => match parse_flexible_f64(v) {
            Some(n) if n >= 1.0 => n.floor().clamp(1.0, 104.0) as usize,
            _ => return Ok(err_json("bad_argument", "weeks must be a positive integer")),
        },
    };
    let weight_days: Option<i64> = match args.get("weightDays").or_else(|| args.get("weight_days"))
    {
        None | Some(Value::Null) => None,
        Some(Value::String(s))
            if trim_ascii(s).is_empty() || trim_ascii(s).eq_ignore_ascii_case("all") =>
        {
            None
        }
        Some(v) => match parse_flexible_f64(v) {
            Some(n) if n >= 1.0 => Some(n.floor().clamp(1.0, 36_500.0) as i64),
            _ => {
                return Ok(err_json(
                    "bad_argument",
                    "weightDays must be a positive integer",
                ));
            }
        },
    };
    let exercise_filter: Option<String> = match args.get("exercise") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let clean = exercise_name(s);
            (!clean.is_empty()).then(|| fold_key_pure(&clean))
        }
        _ => return Ok(err_json("bad_argument", "exercise must be a string")),
    };

    let default_rest_seconds = rest_seconds(None)
        .map(|s| s.clamp(1, 86_400) as u32)
        .unwrap_or(DEFAULT_REST_SECONDS);

    let all_weigh_ins = collect_weigh_ins(default_unit, target_unit)?;
    let mut plan_rests: FastMap<String, Option<u32>> = FastMap::default();
    let all_workouts = collect_all_workouts(
        default_unit,
        target_unit,
        default_rest_seconds,
        &all_weigh_ins,
        &mut plan_rests,
    )?;

    let cat = crate::loaded_catalog(&mut plugin.catalog)?;
    let mut muscle_cache: FastMap<String, (Vec<String>, Vec<String>)> = FastMap::default();
    for w in &all_workouts {
        for ex in &w.parsed.exercises {
            let key = fold_key_pure(&ex.name);
            if let std::collections::hash_map::Entry::Vacant(e) = muscle_cache.entry(key) {
                let resolved = cat.muscles_of(&ex.name)?;
                e.insert(resolved);
            }
        }
    }

    let starter = starter_names(&env.ui_lang);
    let media_notes = collect_exercise_media_notes(&all_workouts, &starter)?;
    let catalog_json = starter_catalog(&env.ui_lang, cat, &media_notes);

    let today_workouts_json: Vec<Value> = all_workouts
        .iter()
        .filter(|w| w.parsed.date == today)
        .map(|w| workout_to_json(w, cat, &env.ui_lang, &muscle_cache, &media_notes, true))
        .collect();

    let mut recent_indices: Vec<usize> = (0..all_workouts.len()).collect();
    recent_indices.sort_by(|&a, &b| {
        all_workouts[b]
            .parsed
            .date
            .cmp(&all_workouts[a].parsed.date)
    });
    recent_indices.truncate(16);
    let recent_workouts_json: Vec<Value> = recent_indices
        .into_iter()
        .map(|idx| {
            workout_to_json(
                &all_workouts[idx],
                cat,
                &env.ui_lang,
                &muscle_cache,
                &media_notes,
                true,
            )
        })
        .collect();

    let plans = collect_all_plans(
        default_unit,
        target_unit,
        default_rest_seconds,
        env.comma,
        env.lang == "pl",
        &all_workouts,
    )?;
    let plans_json: Vec<Value> = plans.iter().map(CollectedPlan::to_json).collect();

    let progress_json = compute_progress_json(&all_workouts, exercise_filter.as_deref());
    let volume_json = compute_weekly_volume_json(
        &all_workouts,
        &today,
        weeks,
        cat,
        &env.ui_lang,
        &muscle_cache,
    )?;

    let weigh_ins_json: Vec<Value> = if let Some(days) = weight_days {
        let cutoff = add_days_iso(&today, -(days - 1))?;
        all_weigh_ins
            .iter()
            .filter(|w| w.date >= cutoff && w.date <= today)
            .map(DayWeighIn::to_json)
            .collect()
    } else {
        all_weigh_ins.iter().map(DayWeighIn::to_json).collect()
    };

    let own_exercises_json = compute_own_exercises_json(&all_workouts, &plans, &today);

    let mut out = Map::new();
    out.insert("ok".into(), json!(true));
    out.insert("today".into(), json!(today));
    out.insert("unit".into(), json!(target_unit.as_str()));
    out.insert("restSeconds".into(), json!(default_rest_seconds));
    out.insert("todayWorkouts".into(), Value::Array(today_workouts_json));
    out.insert("recentWorkouts".into(), Value::Array(recent_workouts_json));
    out.insert("plans".into(), Value::Array(plans_json));
    out.insert("progress".into(), Value::Array(progress_json));
    out.insert("volume".into(), Value::Array(volume_json));
    out.insert("weighIns".into(), Value::Array(weigh_ins_json));
    out.insert("catalog".into(), Value::Array(catalog_json));
    if !media_notes.is_empty() {
        out.insert(
            "exerciseMedia".into(),
            Value::Array(media_notes.iter().map(ExerciseMediaNote::to_json).collect()),
        );
    }
    out.insert("ownExercises".into(), Value::Array(own_exercises_json));
    Ok(Value::Object(out))
}

// ---- Command 2: `log-set` ---------------------------------------------------------------------

pub fn cmd_log_set(
    _plugin: &mut SilowniaPlugin,
    env: &Env,
    params: &Value,
) -> Result<Value, String> {
    let args = command_args(params);

    let raw_exercise = args
        .get("exercise")
        .or_else(|| args.get("ćwiczenie"))
        .or_else(|| args.get("cwiczenie"));
    let Some(raw_ex_str) = raw_exercise.and_then(Value::as_str) else {
        return Ok(err_modified(
            "bad_argument",
            "exercise name cannot be empty",
        ));
    };
    let exercise = exercise_name(raw_ex_str);
    if exercise.is_empty() {
        return Ok(err_modified(
            "bad_argument",
            "exercise name cannot be empty",
        ));
    }

    let today = brulion::today()?;
    let target_date = match resolve_date_arg(args.get("date").or_else(|| args.get("data"))) {
        Ok(d) => d,
        Err(mut err) => {
            if let Some(obj) = err.as_object_mut() {
                obj.insert("modified".into(), json!(false));
            }
            return Ok(err);
        }
    };

    let default_unit = default_gym_unit(env);
    let unit = match parse_optional_unit(
        args.get("unit").or_else(|| args.get("jednostka")),
        default_unit,
    ) {
        Ok(u) => u,
        Err(msg) => return Ok(err_modified("bad_argument", msg)),
    };

    let bodyweight = match args
        .get("bodyweight")
        .or_else(|| args.get("mc"))
        .or_else(|| args.get("bw"))
    {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        _ => return Ok(err_modified("bad_argument", "bodyweight must be a boolean")),
    };

    let weight = match args
        .get("weight")
        .or_else(|| args.get("ciężar"))
        .or_else(|| args.get("ciezar"))
    {
        None | Some(Value::Null) => None,
        Some(v) => {
            let Some(w) = parse_flexible_f64(v) else {
                return Ok(err_modified(
                    "bad_argument",
                    "weight must be a finite number",
                ));
            };
            if (!bodyweight && w < 0.0) || w.abs() > 10_000.0 {
                return Ok(err_modified(
                    "bad_argument",
                    "weight must be a non-negative number",
                ));
            }
            Some(w)
        }
    };

    let reps = match args
        .get("reps")
        .or_else(|| args.get("powtórzenia"))
        .or_else(|| args.get("powtorzenia"))
    {
        None | Some(Value::Null) => None,
        Some(v) => {
            let Some(r) = parse_flexible_f64(v) else {
                return Ok(err_modified(
                    "bad_argument",
                    "reps must be a positive integer",
                ));
            };
            if r < 1.0 || r > 10_000.0 || r.fract() != 0.0 {
                return Ok(err_modified(
                    "bad_argument",
                    "reps must be a positive integer",
                ));
            }
            Some(r as u32)
        }
    };

    let sets_count = match args
        .get("setsCount")
        .or_else(|| args.get("sets_count"))
        .or_else(|| args.get("sets"))
        .or_else(|| args.get("serie"))
    {
        None | Some(Value::Null) => None,
        Some(v) => {
            let Some(sc) = parse_flexible_f64(v) else {
                return Ok(err_modified(
                    "bad_argument",
                    "setsCount must be a positive integer",
                ));
            };
            if sc < 1.0 || sc > 100.0 || sc.fract() != 0.0 {
                return Ok(err_modified(
                    "bad_argument",
                    "setsCount must be an integer between 1 and 100",
                ));
            }
            Some(sc as u32)
        }
    };

    let rpe = match args.get("rpe") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let Some(val) = parse_flexible_f64(v) else {
                return Ok(err_modified("bad_argument", "rpe must be a finite number"));
            };
            if !(1.0..=10.0).contains(&val) {
                return Ok(err_modified("bad_argument", "rpe must be between 1 and 10"));
            }
            Some(val)
        }
    };

    let duration = match args
        .get("duration")
        .or_else(|| args.get("durationSec"))
        .or_else(|| args.get("duration_sec"))
        .or_else(|| args.get("czas"))
    {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if trim_ascii(s).is_empty() => None,
        Some(v) => match parse_duration_arg(v) {
            Some(d) => Some(d),
            None => return Ok(err_modified("bad_argument", "invalid duration")),
        },
    };

    let distance = match args
        .get("distance")
        .or_else(|| args.get("distanceKm"))
        .or_else(|| args.get("distance_km"))
        .or_else(|| args.get("dystans"))
    {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if trim_ascii(s).is_empty() => None,
        Some(v) => match parse_distance_arg(v) {
            Some(d) => Some(d),
            None => return Ok(err_modified("bad_argument", "invalid distance")),
        },
    };

    let note = match args
        .get("note")
        .or_else(|| args.get("notes"))
        .or_else(|| args.get("notatka"))
    {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if has_line_break(s) {
                return Ok(err_modified(
                    "bad_argument",
                    "note cannot contain line breaks",
                ));
            }
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        _ => return Ok(err_modified("bad_argument", "note must be a string")),
    };

    let workout_title = match args
        .get("workoutTitle")
        .or_else(|| args.get("workout_title"))
        .or_else(|| args.get("title"))
        .or_else(|| args.get("trening"))
    {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if has_line_break(s) {
                return Ok(err_modified(
                    "bad_argument",
                    "workoutTitle cannot contain line breaks",
                ));
            }
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_string())
        }
        _ => {
            return Ok(err_modified(
                "bad_argument",
                "workoutTitle must be a string",
            ));
        }
    };

    let (done, task_keyword) = match (args.get("done"), args.get("task")) {
        (_, Some(Value::String(t))) => match trim_ascii(t) {
            "DONE" => (true, true),
            "TODO" => (false, true),
            "x" | "X" | "done" => (true, false),
            "" | " " | "todo" | "open" => {
                if t == " "
                    || trim_ascii(t).eq_ignore_ascii_case("todo")
                    || trim_ascii(t).eq_ignore_ascii_case("open")
                {
                    (false, false)
                } else {
                    (true, false)
                }
            }
            _ => return Ok(err_modified("bad_argument", "invalid task status")),
        },
        (_, Some(v)) if !v.is_null() => {
            return Ok(err_modified("bad_argument", "task must be a string"));
        }
        (Some(Value::Bool(b)), _) => (*b, false),
        (Some(v), _) if !v.is_null() => {
            return Ok(err_modified("bad_argument", "done must be a boolean"));
        }
        _ => (true, false),
    };

    let set_spec = format_set_fragment(
        weight,
        reps,
        sets_count,
        rpe,
        bodyweight,
        duration,
        distance,
        unit,
        env.comma,
        env.lang == "pl",
    );
    let edit_spec = LogSetEditSpec {
        exercise: exercise.clone(),
        set_spec: set_spec.clone(),
        note,
        done,
        task_keyword,
        unit,
        german_plan_word: env.ui_lang.starts_with("de"),
    };

    let default_rest_seconds = rest_seconds(None)
        .map(|s| s.clamp(1, 86_400) as u32)
        .unwrap_or(DEFAULT_REST_SECONDS);

    // Mode A: explicit `blockRef`
    if let Some(raw_ref) = args
        .get("blockRef")
        .or_else(|| args.get("block_ref"))
        .or_else(|| args.get("ref"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some((ref_path, loc)) = raw_ref.split_once("#L") else {
            return Ok(err_modified(
                "bad_argument",
                format!("invalid blockRef: {raw_ref}"),
            ));
        };
        if !loc.contains('@') {
            return Ok(err_modified(
                "bad_argument",
                format!("invalid blockRef: {raw_ref}"),
            ));
        }
        let path = normalize_path(ref_path);
        if path.ends_with(".mdenc") {
            return Ok(err_modified(
                "encrypted",
                format!("note is encrypted: {path}"),
            ));
        }
        let Some(lines) = brulion::lines(&path)? else {
            return Ok(err_modified("not_found", format!("note not found: {path}")));
        };
        let Some((line_idx, line_obj)) = find_line_by_ref(&lines, raw_ref) else {
            return Ok(err_modified("stale", format!("stale blockRef: {raw_ref}")));
        };
        let raw_line = line_obj.get("text").and_then(Value::as_str).unwrap_or("");
        let updated_line = match apply_log_set_to_line(raw_line, &edit_spec) {
            Ok(updated) => updated,
            Err(SetEditError::GuardedWeight) => {
                return Ok(err_modified("guarded_weight", env.t.tidy_kept_weight));
            }
            Err(_) => {
                return Ok(err_modified("bad_argument", env.t.not_exercise));
            }
        };
        let new_ref = match brulion::replace_line(raw_ref, &updated_line) {
            Ok(r) => r,
            Err(err) => {
                let (code, msg) = classify_write_error(&err);
                return Ok(err_modified(code, msg));
            }
        };
        let page_date = brulion::page(&path)?
            .and_then(|p| p.get("date").and_then(Value::as_str).map(str::to_string));
        let rest_val = if page_date.as_deref() == Some(today.as_str()) {
            let content = brulion::read(&path)?.unwrap_or_default();
            json!(workout_rest_for_line(
                &content,
                &path,
                &today,
                unit,
                default_rest_seconds,
                line_idx,
            )?)
        } else {
            Value::Null
        };
        return Ok(json!({
            "ok": true,
            "modified": true,
            "path": path,
            "pageId": path,
            "line": line_idx,
            "ref": new_ref,
            "exercise": exercise,
            "formatted": updated_line,
            "set": set_spec,
            "restSeconds": rest_val,
        }));
    }

    // Mode B: target `date`'s journal note
    if let Some(existing_path) = find_workout_journal_path(&target_date)?
        && let Some(existing) = brulion::read(&existing_path)?
    {
        match apply_log_set_to_note(&existing, &existing_path, &edit_spec) {
            Ok(Some((edited, line_idx, formatted_line))) => {
                if let Err(err) = brulion::write(&existing_path, &edited) {
                    let (code, msg) = classify_write_error(&err);
                    return Ok(err_modified(code, msg));
                }
                let rest_val = if target_date == today {
                    json!(workout_rest_for_line(
                        &edited,
                        &existing_path,
                        &target_date,
                        unit,
                        default_rest_seconds,
                        line_idx,
                    )?)
                } else {
                    Value::Null
                };
                return Ok(json!({
                    "ok": true,
                    "modified": true,
                    "path": existing_path,
                    "pageId": existing_path,
                    "date": target_date,
                    "line": line_idx,
                    "exercise": exercise,
                    "formatted": formatted_line,
                    "set": set_spec,
                    "restSeconds": rest_val,
                }));
            }
            Ok(None) => {}
            Err(SetEditError::GuardedWeight) => {
                return Ok(err_modified("guarded_weight", env.t.tidy_kept_weight));
            }
            Err(_) => {
                return Ok(err_modified("bad_argument", "invalid exercise"));
            }
        }
    }

    // Append a fresh `#trening` / `#workout` block to `target_date`'s journal note.
    let default_title = if env.lang == "pl" {
        "Trening"
    } else if env.ui_lang.starts_with("de") {
        "Training"
    } else {
        "Workout"
    };
    let title = workout_title.as_deref().unwrap_or(default_title);
    let tag = if env.lang == "pl" {
        "#trening"
    } else {
        "#workout"
    };
    let formatted_bullet = edit_spec.formatted_new_bullet("  ");
    let block = format!("- {title} {tag}\n{formatted_bullet}");

    if let Err(err) = brulion::append_to_journal(&target_date, &block) {
        let (code, msg) = classify_write_error(&err);
        return Ok(err_modified(code, msg));
    }

    let written_path = resolve_journal_path_after_write(&target_date, tag.trim_start_matches('#'))?;
    let line_idx = brulion::read(&written_path)?
        .map(|c| split_lines_raw(&c).len().saturating_sub(1))
        .unwrap_or(1);
    let rest_val = if target_date == today {
        json!(default_rest_seconds)
    } else {
        Value::Null
    };

    Ok(json!({
        "ok": true,
        "modified": true,
        "path": written_path,
        "pageId": written_path,
        "date": target_date,
        "line": line_idx,
        "exercise": exercise,
        "formatted": formatted_bullet,
        "set": set_spec,
        "restSeconds": rest_val,
    }))
}

fn find_line_by_ref<'a>(lines: &'a [Value], target_ref: &str) -> Option<(usize, &'a Value)> {
    if let Some(exact) = lines
        .iter()
        .enumerate()
        .find(|(_, l)| l.get("ref").and_then(Value::as_str) == Some(target_ref))
    {
        return Some(exact);
    }
    let (_, loc) = target_ref.split_once("#L")?;
    let (line_str, hash) = loc.split_once('@')?;
    let line_1based: usize = line_str.parse().ok()?;
    let idx = line_1based.checked_sub(1)?;
    let suffix = format!("@{hash}");
    for delta in 0..=50usize {
        for cand in [idx.checked_sub(delta), idx.checked_add(delta)] {
            if let Some(c) = cand
                && let Some(obj) = lines.get(c)
                && obj
                    .get("ref")
                    .and_then(Value::as_str)
                    .is_some_and(|r| r.ends_with(&suffix))
            {
                return Some((c, obj));
            }
        }
    }
    None
}

fn find_workout_journal_path(date: &str) -> Result<Option<String>, String> {
    for tag in ["trening", "workout"] {
        let blocks = brulion::blocks(json!({
            "tag": tag,
            "journal": true,
            "from": date,
            "to": date,
        }))?;
        if let Some(path) = blocks
            .first()
            .and_then(|b| b.get("path"))
            .and_then(Value::as_str)
        {
            return Ok(Some(path.to_string()));
        }
    }
    Ok(None)
}

fn resolve_journal_path_after_write(date: &str, tag: &str) -> Result<String, String> {
    let blocks = brulion::blocks(json!({
        "tag": tag,
        "journal": true,
        "from": date,
        "to": date,
    }))?;
    if let Some(path) = blocks
        .last()
        .and_then(|b| b.get("path"))
        .and_then(Value::as_str)
    {
        return Ok(path.to_string());
    }
    if let Some(p) = brulion::page(date)?
        && let Some(path) = p.get("path").and_then(Value::as_str)
    {
        return Ok(path.to_string());
    }
    Ok(format!("journals/{date}.md"))
}

fn workout_rest_for_line(
    content: &str,
    path: &str,
    date: &str,
    unit: GymUnit,
    default_rest_seconds: u32,
    line_idx: usize,
) -> Result<u32, String> {
    let mut plan_rests = FastMap::default();
    for parsed in parse_note_workouts(content, path, date, unit, unit, None) {
        if parsed.exercises.iter().any(|e| e.line == line_idx) {
            let rest = parsed
                .explicit_rest_seconds
                .or_else(|| {
                    parsed
                        .plan_name
                        .as_deref()
                        .and_then(|p| resolve_plan_rest(p, path, &mut plan_rests).ok().flatten())
                })
                .unwrap_or(default_rest_seconds);
            return Ok(rest);
        }
    }
    Ok(default_rest_seconds)
}

// ---- Command 3: `start-plan` ------------------------------------------------------------------

pub fn cmd_start_plan(
    _plugin: &mut SilowniaPlugin,
    env: &Env,
    params: &Value,
) -> Result<Value, String> {
    let args = command_args(params);
    let raw_plan = args
        .get("plan")
        .or_else(|| args.get("planPageId"))
        .or_else(|| args.get("plan_page_id"));
    let Some(raw_plan_str) = raw_plan.and_then(Value::as_str) else {
        return Ok(err_modified("bad_argument", "plan name cannot be empty"));
    };
    let wanted_raw = raw_plan_str
        .trim()
        .strip_prefix("[[")
        .and_then(|s| s.strip_suffix("]]"))
        .unwrap_or_else(|| raw_plan_str.trim())
        .trim();
    if wanted_raw.is_empty() {
        return Ok(err_modified("bad_argument", "plan name cannot be empty"));
    }

    let target_date = match resolve_date_arg(args.get("date")) {
        Ok(d) => d,
        Err(mut err) => {
            if let Some(obj) = err.as_object_mut() {
                obj.insert("modified".into(), json!(false));
            }
            return Ok(err);
        }
    };

    let default_unit = default_gym_unit(env);
    let target_unit = match parse_optional_unit(args.get("unit"), default_unit) {
        Ok(u) => u,
        Err(msg) => return Ok(err_modified("bad_argument", msg)),
    };
    let default_rest_seconds = rest_seconds(None)
        .map(|s| s.clamp(1, 86_400) as u32)
        .unwrap_or(DEFAULT_REST_SECONDS);

    let weigh_ins = collect_weigh_ins(default_unit, target_unit)?;
    let mut plan_rests = FastMap::default();
    let workouts = collect_all_workouts(
        default_unit,
        target_unit,
        default_rest_seconds,
        &weigh_ins,
        &mut plan_rests,
    )?;
    let plans = collect_all_plans(
        default_unit,
        target_unit,
        default_rest_seconds,
        env.comma,
        env.lang == "pl",
        &workouts,
    )?;

    let Some(plan) = find_matching_plan(&plans, wanted_raw) else {
        return Ok(err_modified(
            "not_found",
            format!("Workout plan not found: {wanted_raw}"),
        ));
    };

    // Use unambiguous link target when two pages share `plan.title`.
    let plan_link = match brulion::page(&plan.title)? {
        Some(p)
            if p.get("path")
                .and_then(Value::as_str)
                .is_some_and(|resolved| {
                    normalize_path(resolved) == normalize_path(&plan.page_id)
                }) =>
        {
            plan.title.clone()
        }
        _ => strip_md_ext(&plan.page_id).to_string(),
    };

    let tag = if env.lang == "pl" {
        "#trening"
    } else {
        "#workout"
    };
    let mut md_lines = Vec::with_capacity(plan.exercises.len() + 2);
    md_lines.push(format!("- {} {tag}", plan.title));
    md_lines.push(format!("  plan:: [[{plan_link}]]"));
    for (_, md_line) in &plan.exercises {
        md_lines.push(md_line.clone());
    }
    let markdown = md_lines.join("\n");

    if let Err(err) = brulion::append_to_journal(&target_date, &markdown) {
        let (code, msg) = classify_write_error(&err);
        return Ok(err_modified(code, msg));
    }

    let written_path = resolve_journal_path_after_write(&target_date, tag.trim_start_matches('#'))?;

    Ok(json!({
        "ok": true,
        "modified": true,
        "path": written_path,
        "pageId": written_path,
        "date": target_date,
        "plan": plan.title,
        "planPageId": plan.page_id,
        "restSeconds": plan.rest_seconds,
        "markdown": markdown,
    }))
}

fn find_matching_plan<'a>(plans: &'a [CollectedPlan], wanted: &str) -> Option<&'a CollectedPlan> {
    let norm_wanted = normalize_path(wanted);
    let norm_no_md = strip_md_ext(&norm_wanted);
    let folded_path = fold_key_pure(norm_no_md);
    let folded_wanted = fold_key_pure(wanted);

    // 1. Exact normalized path match (with or without `.md`).
    if let Some(hit) = plans.iter().find(|p| {
        let np = normalize_path(&p.page_id);
        np == norm_wanted || strip_md_ext(&np) == norm_no_md
    }) {
        return Some(hit);
    }
    // 2. Case/diacritic-folded path match.
    if let Some(hit) = plans
        .iter()
        .find(|p| fold_key_pure(strip_md_ext(&normalize_path(&p.page_id))) == folded_path)
    {
        return Some(hit);
    }
    // 3. Exact title match (prefer shallowest/shortest path, e.g. root `Trening A.md` over `Zapas/Trening A.md`).
    if let Some(hit) = plans
        .iter()
        .filter(|p| p.title == norm_no_md || p.title == wanted)
        .min_by_key(|p| (p.page_id.matches('/').count(), p.page_id.len()))
    {
        return Some(hit);
    }
    // 4. Case/diacritic-folded title match (prefer shallowest/shortest path).
    if let Some(hit) = plans
        .iter()
        .filter(|p| {
            fold_key_pure(&p.title) == folded_wanted || fold_key_pure(&p.title) == folded_path
        })
        .min_by_key(|p| (p.page_id.matches('/').count(), p.page_id.len()))
    {
        return Some(hit);
    }
    // 5. Case/diacritic-folded alias match.
    plans
        .iter()
        .find(|p| p.aliases.iter().any(|a| fold_key_pure(a) == folded_wanted))
}

// ---- Command 4: `toggle-exercise` -------------------------------------------------------------

pub fn cmd_toggle_exercise(
    _plugin: &mut SilowniaPlugin,
    _env: &Env,
    params: &Value,
) -> Result<Value, String> {
    let args = command_args(params);

    let explicit_done: Option<bool> = match (args.get("done"), args.get("task")) {
        (Some(Value::Bool(b)), _) => Some(*b),
        (Some(v), _) if !v.is_null() => {
            return Ok(err_modified("bad_argument", "done must be a boolean"));
        }
        (_, Some(Value::String(t))) => match trim_ascii(t) {
            "x" | "X" | "DONE" | "done" => Some(true),
            " " | "TODO" | "todo" | "open" => {
                if t == " " || !trim_ascii(t).is_empty() {
                    Some(false)
                } else {
                    None
                }
            }
            "" => None,
            _ => return Ok(err_modified("bad_argument", "invalid task target")),
        },
        (_, Some(v)) if !v.is_null() => {
            return Ok(err_modified("bad_argument", "task must be a string"));
        }
        _ => None,
    };

    let raw_ref = args
        .get("ref")
        .or_else(|| args.get("blockRef"))
        .or_else(|| args.get("reference"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let (path, line_idx, line_ref, before_text) = if let Some(ref_str) = raw_ref {
        let Some((ref_path, loc)) = ref_str.split_once("#L") else {
            return Ok(err_modified(
                "bad_argument",
                format!("invalid block ref: {ref_str}"),
            ));
        };
        if !loc.contains('@') {
            return Ok(err_modified(
                "bad_argument",
                format!("invalid block ref: {ref_str}"),
            ));
        }
        let norm_path = normalize_path(ref_path);
        if norm_path.ends_with(".mdenc") {
            return Ok(err_modified(
                "encrypted",
                format!("Workout note is encrypted: {norm_path}"),
            ));
        }
        let Some(lines) = brulion::lines(&norm_path)? else {
            return Ok(err_modified(
                "not_found",
                format!("Workout note not found: {norm_path}"),
            ));
        };
        let Some((idx, obj)) = find_line_by_ref(&lines, ref_str) else {
            return Ok(err_modified("stale", format!("stale block ref: {ref_str}")));
        };
        let text = obj
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        (norm_path, idx, ref_str.to_string(), text)
    } else {
        let raw_path = args
            .get("path")
            .or_else(|| args.get("pageId"))
            .or_else(|| args.get("page_id"))
            .or_else(|| args.get("page"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(raw_path) = raw_path else {
            return Ok(err_modified(
                "bad_argument",
                "toggle-exercise requires either `ref` or `path` + `line`",
            ));
        };
        let norm_path = normalize_path(raw_path);
        if norm_path.ends_with(".mdenc") {
            return Ok(err_modified(
                "encrypted",
                format!("Workout note is encrypted: {norm_path}"),
            ));
        }
        let Some(line_val) = args.get("line") else {
            return Ok(err_modified("bad_argument", "missing 0-based `line`"));
        };
        let Some(line_f) = parse_flexible_f64(line_val) else {
            return Ok(err_modified(
                "bad_argument",
                "line must be a non-negative integer",
            ));
        };
        if line_f < 0.0 || line_f.fract() != 0.0 || line_f > 1_000_000.0 {
            return Ok(err_modified(
                "bad_argument",
                "line must be a non-negative integer",
            ));
        }
        let idx = line_f as usize;

        let resolved_path = match brulion::page(&norm_path)? {
            Some(p) => p
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or(&norm_path)
                .to_string(),
            None => {
                return Ok(err_modified(
                    "not_found",
                    format!("Workout note not found: {norm_path}"),
                ));
            }
        };
        let Some(lines) = brulion::lines(&resolved_path)? else {
            return Ok(err_modified(
                "not_found",
                format!("Workout note not found: {resolved_path}"),
            ));
        };
        let Some(line_obj) = lines.get(idx) else {
            return Ok(err_modified(
                "bad_argument",
                format!("line {idx} out of range (note has {} lines)", lines.len()),
            ));
        };
        let Some(r) = line_obj.get("ref").and_then(Value::as_str) else {
            return Ok(err_modified("internal", "missing line ref"));
        };
        let text = line_obj
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        (resolved_path, idx, r.to_string(), text)
    };

    let current_done = line_is_done(&before_text).unwrap_or(false);
    let target_done = explicit_done.unwrap_or(!current_done);
    let status_char = if target_done { "x" } else { " " };

    let new_ref = match brulion::set_task(&line_ref, status_char) {
        Ok(r) => r,
        Err(err) => {
            let (code, msg) = classify_write_error(&err);
            return Ok(err_modified(code, msg));
        }
    };

    let after_text = brulion::lines(&path)?
        .and_then(|lines| {
            lines
                .get(line_idx)
                .and_then(|l| l.get("text"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| before_text.clone());
    let modified = after_text != before_text || new_ref != line_ref;

    Ok(json!({
        "ok": true,
        "modified": modified,
        "path": path,
        "pageId": path,
        "line": line_idx,
        "ref": new_ref,
        "done": target_done,
        "task": status_char,
        "status": if target_done { "DONE" } else { "TODO" },
    }))
}

// ---- Command 5: `exercises` -------------------------------------------------------------------

struct SearchCandidate {
    rank: u8,
    is_custom: bool,
    order: usize,
    item: Value,
}

fn resolve_locale(raw: Option<&str>, ui_lang: &str) -> &'static str {
    let s = raw.unwrap_or(ui_lang).trim().to_ascii_lowercase();
    if s.starts_with("pl") {
        "pl"
    } else if s.starts_with("de") {
        "de"
    } else {
        "en"
    }
}

fn parse_string_or_list(v: Option<&Value>) -> Result<Vec<String>, &'static str> {
    match v {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(s)) => {
            let t = s.trim();
            Ok(if t.is_empty() {
                Vec::new()
            } else {
                vec![t.to_string()]
            })
        }
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(s) = item.as_str() else {
                    return Err("filter array elements must be strings");
                };
                let t = s.trim();
                if !t.is_empty() {
                    out.push(t.to_string());
                }
            }
            Ok(out)
        }
        _ => Err("filter must be a string or array of strings"),
    }
}

fn resolve_table_filter(
    table: &BTreeMap<String, crate::catalog::Names>,
    synonyms: Option<&FastMap<String, String>>,
    raw: &str,
) -> Option<String> {
    let folded = fold_key_pure(raw);
    if folded.is_empty() {
        return None;
    }
    for (id, names) in table {
        if fold_key_pure(id) == folded
            || fold_key_pure(&names.pl) == folded
            || fold_key_pure(&names.en) == folded
            || names.names.iter().any(|n| fold_key_pure(n) == folded)
        {
            return Some(id.clone());
        }
    }
    if let Some(syns) = synonyms
        && let Some(id) = syns.get(&folded)
    {
        return Some(id.clone());
    }
    Some(folded)
}

fn candidate_rank(
    words: &[String],
    phrase: &str,
    name_keys: &[String],
    extra_text: &str,
) -> Option<u8> {
    if words.is_empty() {
        return Some(3);
    }
    if name_keys.iter().any(|n| n == phrase) {
        return Some(0);
    }
    if name_keys.iter().any(|n| n.starts_with(phrase)) {
        return Some(1);
    }
    if words
        .iter()
        .all(|w| name_keys.iter().any(|n| n.contains(w.as_str())))
    {
        return Some(2);
    }
    if words.iter().all(|w| {
        name_keys.iter().any(|n| n.contains(w.as_str())) || extra_text.contains(w.as_str())
    }) {
        return Some(3);
    }
    None
}

fn catalog_item_to_dto(cat: &Catalog, item: &CatalogItem, polish: bool) -> Result<Value, String> {
    let lang = if polish { "pl" } else { "en" };
    let name = if polish && !item.pl.is_empty() {
        item.pl.clone()
    } else if !item.en.is_empty() {
        item.en.clone()
    } else {
        item.id.clone()
    };
    let instructions = if polish {
        match instructions_of(&item.id, "pl")? {
            Some(steps) => steps,
            None => instructions_of(&item.id, "en")?.unwrap_or_default(),
        }
    } else {
        match instructions_of(&item.id, "en")? {
            Some(steps) => steps,
            None => instructions_of(&item.id, "pl")?.unwrap_or_default(),
        }
    };
    let equipment = item.equipment.clone().unwrap_or_default();
    let equipment_label = if equipment.is_empty() {
        String::new()
    } else {
        cat.name_in(&cat.equipment, &equipment, lang).to_string()
    };
    let level = item.level.clone().unwrap_or_default();
    let level_label = if level.is_empty() {
        String::new()
    } else {
        cat.name_in(&cat.levels, &level, lang).to_string()
    };
    let pictures = cat.picture_urls(item);

    let mut m = Map::new();
    m.insert("id".into(), json!(item.id));
    m.insert("name".into(), json!(name));
    m.insert("namePl".into(), json!(item.pl));
    m.insert("nameEn".into(), json!(item.en));
    m.insert("aliases".into(), json!(item.aliases));
    m.insert("primaryMuscles".into(), json!(item.primary));
    m.insert(
        "primaryMuscleLabels".into(),
        json!(
            item.primary
                .iter()
                .map(|id| cat.name_in(&cat.muscles, id, lang))
                .collect::<Vec<_>>()
        ),
    );
    m.insert("secondaryMuscles".into(), json!(item.secondary));
    m.insert(
        "secondaryMuscleLabels".into(),
        json!(
            item.secondary
                .iter()
                .map(|id| cat.name_in(&cat.muscles, id, lang))
                .collect::<Vec<_>>()
        ),
    );
    m.insert("equipment".into(), json!(equipment));
    m.insert("equipmentLabel".into(), json!(equipment_label));
    m.insert("category".into(), json!(item.category));
    m.insert(
        "categoryLabel".into(),
        json!(cat.name_in(&cat.categories, &item.category, lang)),
    );
    m.insert("level".into(), json!(level));
    m.insert("levelLabel".into(), json!(level_label));
    m.insert("instructions".into(), json!(instructions));
    if !pictures.is_empty() {
        m.insert("pictures".into(), json!(pictures));
    }
    Ok(Value::Object(m))
}

fn parse_note_instructions(content: &str) -> Vec<String> {
    let code = code_lines(content);
    let mut steps = Vec::new();
    for (idx, line) in split_lines_raw(content).into_iter().enumerate() {
        if code.contains(&idx) || leading_indent(line.text) > 0 {
            continue;
        }
        let trimmed = line.text.trim();
        let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0
            && trimmed
                .as_bytes()
                .get(digits)
                .is_some_and(|&c| c == b'.' || c == b')')
            && trimmed
                .as_bytes()
                .get(digits + 1)
                .is_some_and(u8::is_ascii_whitespace)
        {
            let step = trimmed[digits + 2..].trim();
            if !step.is_empty() {
                steps.push(step.to_string());
            }
        }
    }
    steps
}

struct VaultCustomExercise {
    name_keys: Vec<String>,
    extra: String,
    primary: Vec<String>,
    secondary: Vec<String>,
    equipment: String,
    category: String,
    dto: Value,
}

fn collect_vault_custom_exercises(
    cat: &Catalog,
    polish: bool,
    own_exercises: &[Value],
) -> Result<Vec<VaultCustomExercise>, String> {
    let lang = if polish { "pl" } else { "en" };
    let props_query = [
        "miesnie",
        "muscles",
        "mięśnie",
        "miesnie-pomocnicze",
        "secondary-muscles",
        "sprzet",
        "sprzęt",
        "equipment",
        "kategoria",
        "category",
        "poziom",
        "level",
    ];
    let mut paths: Vec<String> = Vec::new();
    let mut seen_paths: FastSet<String> = FastSet::default();
    for p in brulion::pages(Some(json!({ "prop": props_query, "paths": true })))? {
        if seen_paths.insert(p.clone()) {
            paths.push(p);
        }
    }

    let mut seen_folded_names: FastSet<String> = FastSet::default();
    let mut custom_list = Vec::new();

    for path in paths {
        let Some(page_obj) = brulion::page(&path)? else {
            continue;
        };
        if page_obj.get("date").is_some() {
            continue;
        }
        let title = page_obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| page_title_from_path(&path));
        let props = page_obj.get("props").and_then(Value::as_object);

        // Skip pages that explicitly alias a built-in catalog item (`katalog:: back-squat`) or share its name.
        let explicit_cid = props.and_then(|p| {
            p.get("katalog")
                .or_else(|| p.get("catalog"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
        if explicit_cid.is_some_and(|cid| cat.by_id.contains_key(cid))
            || cat.item_named(&title).is_some()
        {
            continue;
        }

        let key = fold_key_pure(&title);
        if key.is_empty() || !seen_folded_names.insert(key.clone()) {
            continue;
        }
        let aliases = extract_aliases(Some(&page_obj));
        let (primary, secondary) = cat.muscles_of(&title)?;

        let raw_eq = props
            .and_then(|p| {
                p.get("sprzet")
                    .or_else(|| p.get("sprzęt"))
                    .or_else(|| p.get("equipment"))
            })
            .and_then(Value::as_str)
            .unwrap_or("");
        let equipment = resolve_table_filter(&cat.equipment, None, raw_eq).unwrap_or_default();
        let equipment_label = if equipment.is_empty() {
            String::new()
        } else {
            cat.name_in(&cat.equipment, &equipment, lang).to_string()
        };

        let raw_cat = props
            .and_then(|p| p.get("kategoria").or_else(|| p.get("category")))
            .and_then(Value::as_str)
            .unwrap_or("");
        let category = resolve_table_filter(&cat.categories, None, raw_cat)
            .unwrap_or_else(|| "strength".into());
        let category_label = cat.name_in(&cat.categories, &category, lang).to_string();

        let raw_lvl = props
            .and_then(|p| p.get("poziom").or_else(|| p.get("level")))
            .and_then(Value::as_str)
            .unwrap_or("");
        let level = resolve_table_filter(&cat.levels, None, raw_lvl).unwrap_or_default();
        let level_label = if level.is_empty() {
            String::new()
        } else {
            cat.name_in(&cat.levels, &level, lang).to_string()
        };

        let content = brulion::read(&path)?.unwrap_or_default();
        let instructions = parse_note_instructions(&content);
        let id = format!("vault:{}", key.replace(' ', "-"));

        let mut name_keys = vec![fold_key_pure(&id), key.clone()];
        name_keys.extend(aliases.iter().map(|a| fold_key_pure(a)));

        let mut extra_parts: Vec<String> = Vec::new();
        for m in primary.iter().chain(&secondary) {
            extra_parts.push(fold_key_pure(m));
            extra_parts.push(fold_key_pure(cat.name_in(&cat.muscles, m, "pl")));
            extra_parts.push(fold_key_pure(cat.name_in(&cat.muscles, m, "en")));
        }
        if !equipment.is_empty() {
            extra_parts.push(fold_key_pure(&equipment));
            extra_parts.push(fold_key_pure(&equipment_label));
        }
        if !category.is_empty() {
            extra_parts.push(fold_key_pure(&category));
            extra_parts.push(fold_key_pure(&category_label));
        }

        let dto = json!({
            "id": id,
            "name": title,
            "namePl": title,
            "nameEn": title,
            "aliases": aliases,
            "primaryMuscles": primary,
            "primaryMuscleLabels": primary.iter().map(|m| cat.name_in(&cat.muscles, m, lang)).collect::<Vec<_>>(),
            "secondaryMuscles": secondary,
            "secondaryMuscleLabels": secondary.iter().map(|m| cat.name_in(&cat.muscles, m, lang)).collect::<Vec<_>>(),
            "equipment": equipment,
            "equipmentLabel": equipment_label,
            "category": category,
            "categoryLabel": category_label,
            "level": level,
            "levelLabel": level_label,
            "instructions": instructions,
            "custom": true,
            "pageId": path,
        });

        custom_list.push(VaultCustomExercise {
            name_keys,
            extra: extra_parts.join(" "),
            primary,
            secondary,
            equipment,
            category,
            dto,
        });
    }

    // Also include custom exercises used in workouts/plans that have no dedicated page and aren't in the catalog.
    for own in own_exercises {
        let Some(name) = own.get("name").and_then(Value::as_str) else {
            continue;
        };
        if cat.item_named(name).is_some() {
            continue;
        };
        let key = fold_key_pure(name);
        if key.is_empty() || !seen_folded_names.insert(key.clone()) {
            continue;
        }
        let id = format!("vault:{}", key.replace(' ', "-"));
        let name_keys = vec![fold_key_pure(&id), key];
        let mut dto = json!({
            "id": id,
            "name": name,
            "namePl": name,
            "nameEn": name,
            "aliases": Vec::<String>::new(),
            "primaryMuscles": Vec::<String>::new(),
            "primaryMuscleLabels": Vec::<String>::new(),
            "secondaryMuscles": Vec::<String>::new(),
            "secondaryMuscleLabels": Vec::<String>::new(),
            "equipment": "",
            "equipmentLabel": "",
            "category": "strength",
            "categoryLabel": cat.name_in(&cat.categories, "strength", lang),
            "level": "",
            "levelLabel": "",
            "instructions": Vec::<String>::new(),
            "custom": true,
        });
        if let Some(last) = own.get("last") {
            dto.as_object_mut()
                .unwrap()
                .insert("lastSet".into(), last.clone());
        }
        custom_list.push(VaultCustomExercise {
            name_keys,
            extra: String::new(),
            primary: Vec::new(),
            secondary: Vec::new(),
            equipment: String::new(),
            category: "strength".to_string(),
            dto,
        });
    }

    Ok(custom_list)
}

pub fn cmd_exercises(
    plugin: &mut SilowniaPlugin,
    env: &Env,
    params: &Value,
) -> Result<Value, String> {
    let args = command_args(params);

    let locale_raw = match args.get("locale") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.as_str()),
        _ => return Ok(err_json("bad_argument", "locale must be a string")),
    };
    let locale = resolve_locale(locale_raw, &env.ui_lang);
    let polish = locale == "pl";

    let query_raw = match args.get("query") {
        None | Some(Value::Null) => "",
        Some(Value::String(s)) => s.as_str(),
        _ => return Ok(err_json("bad_argument", "query must be a string")),
    };
    let words: Vec<String> = query_raw
        .split_whitespace()
        .map(fold_key_pure)
        .filter(|w| !w.is_empty())
        .collect();
    let phrase = words.join(" ");

    let include_vault = match args
        .get("includeVault")
        .or_else(|| args.get("include_vault"))
    {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => *b,
        _ => return Ok(err_json("bad_argument", "includeVault must be a boolean")),
    };

    let limit = match args.get("limit") {
        None | Some(Value::Null) => DEFAULT_EXERCISES_LIMIT,
        Some(v) => match parse_flexible_f64(v) {
            Some(n) => n.floor().clamp(1.0, MAX_EXERCISES_LIMIT as f64) as usize,
            None => DEFAULT_EXERCISES_LIMIT,
        },
    };

    let mut raw_muscles = match parse_string_or_list(args.get("muscles")) {
        Ok(list) => list,
        Err(msg) => return Ok(err_json("bad_argument", msg)),
    };
    match parse_string_or_list(args.get("muscle")) {
        Ok(more) => raw_muscles.extend(more),
        Err(msg) => return Ok(err_json("bad_argument", msg)),
    }
    let raw_muscle_group = match args.get("muscleGroup").or_else(|| args.get("muscle_group")) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(Value::String(_)) => None,
        _ => return Ok(err_json("bad_argument", "muscleGroup must be a string")),
    };
    let raw_equipment = match parse_string_or_list(args.get("equipment")) {
        Ok(list) => list,
        Err(msg) => return Ok(err_json("bad_argument", msg)),
    };
    let mut raw_categories = match parse_string_or_list(args.get("category")) {
        Ok(list) => list,
        Err(msg) => return Ok(err_json("bad_argument", msg)),
    };
    if let Ok(more) = parse_string_or_list(args.get("kind")) {
        raw_categories.extend(more);
    }

    let cat = crate::loaded_catalog(&mut plugin.catalog)?;

    let muscles_filter: Vec<String> = raw_muscles
        .iter()
        .filter_map(|m| resolve_table_filter(&cat.muscles, Some(&cat.muscle_by_name), m))
        .collect();
    let any_muscle_filter: Option<String> = raw_muscle_group
        .as_deref()
        .and_then(|m| resolve_table_filter(&cat.muscles, Some(&cat.muscle_by_name), m));
    let equipment_filter: Vec<String> = raw_equipment
        .iter()
        .filter_map(|eq| resolve_table_filter(&cat.equipment, None, eq))
        .collect();
    let category_filter: Vec<String> = raw_categories
        .iter()
        .filter_map(|c| resolve_table_filter(&cat.categories, None, c))
        .collect();

    let mut candidates: Vec<SearchCandidate> = Vec::new();
    let own_exercises_json = if include_vault {
        let today = brulion::today()?;
        let default_unit = default_gym_unit(env);
        let default_rest = rest_seconds(None)
            .map(|s| s.clamp(1, 86_400) as u32)
            .unwrap_or(DEFAULT_REST_SECONDS);
        let mut plan_rests = FastMap::default();
        let workouts = collect_all_workouts(
            default_unit,
            default_unit,
            default_rest,
            &[],
            &mut plan_rests,
        )?;
        let plans = collect_all_plans(
            default_unit,
            default_unit,
            default_rest,
            env.comma,
            env.lang == "pl",
            &workouts,
        )?;
        let own = compute_own_exercises_json(&workouts, &plans, &today);
        let custom_items = collect_vault_custom_exercises(cat, polish, &own)?;
        for (idx, c) in custom_items.into_iter().enumerate() {
            if !muscles_filter.is_empty() && !c.primary.iter().any(|m| muscles_filter.contains(m)) {
                continue;
            }
            if let Some(am) = any_muscle_filter.as_deref()
                && !c.primary.iter().chain(&c.secondary).any(|m| m == am)
            {
                continue;
            }
            if !equipment_filter.is_empty() && !equipment_filter.contains(&c.equipment) {
                continue;
            }
            if !category_filter.is_empty() && !category_filter.contains(&c.category) {
                continue;
            }
            if let Some(rank) = candidate_rank(&words, &phrase, &c.name_keys, &c.extra) {
                candidates.push(SearchCandidate {
                    rank,
                    is_custom: true,
                    order: idx,
                    item: c.dto,
                });
            }
        }
        own
    } else {
        Vec::new()
    };

    // Rank bundled catalog items using lazily cached `ExtraSearchIndex` (zero per-item folding allocations!).
    let (catalog_hits, muscles_facets, equipment_facets) = cat.with_extra_index(|extra_idx| {
        let rank_catalog_item = |at: usize| -> Option<u8> {
            if words.is_empty() {
                return Some(3);
            }
            let id_k = &extra_idx.folded_id[at];
            let pl_k = &cat.folded_pl[at];
            let en_k = &cat.folded_en[at];
            let aliases_k = &extra_idx.folded_aliases[at];
            if id_k == &phrase
                || pl_k == &phrase
                || en_k == &phrase
                || aliases_k.iter().any(|a| a == &phrase)
            {
                return Some(0);
            }
            if pl_k.starts_with(&phrase)
                || en_k.starts_with(&phrase)
                || aliases_k.iter().any(|a| a.starts_with(&phrase))
            {
                return Some(1);
            }
            let in_names = |w: &str| {
                id_k.contains(w)
                    || pl_k.contains(w)
                    || en_k.contains(w)
                    || aliases_k.iter().any(|a| a.contains(w))
            };
            if words.iter().all(|w| in_names(w)) {
                return Some(2);
            }
            let extra = &extra_idx.extra_search[at];
            if words
                .iter()
                .all(|w| in_names(w) || extra.contains(w.as_str()))
            {
                return Some(3);
            }
            None
        };

        let mut hits: Vec<(u8, usize)> = Vec::new();
        for (at, item) in cat.exercises.iter().enumerate() {
            if !muscles_filter.is_empty()
                && !item.primary.iter().any(|m| muscles_filter.contains(m))
            {
                continue;
            }
            if let Some(am) = any_muscle_filter.as_deref()
                && !item.primary.iter().chain(&item.secondary).any(|m| m == am)
            {
                continue;
            }
            if !equipment_filter.is_empty()
                && !item
                    .equipment
                    .as_ref()
                    .is_some_and(|eq| equipment_filter.contains(eq))
            {
                continue;
            }
            if !category_filter.is_empty() && !category_filter.contains(&item.category) {
                continue;
            }
            if let Some(rank) = rank_catalog_item(at) {
                hits.push((rank, at));
            }
        }

        if polish {
            (
                hits,
                extra_idx.muscles_facets_pl.clone(),
                extra_idx.equipment_facets_pl.clone(),
            )
        } else {
            (
                hits,
                extra_idx.muscles_facets_en.clone(),
                extra_idx.equipment_facets_en.clone(),
            )
        }
    });

    let total = candidates.len() + catalog_hits.len();

    // Merge custom candidates and catalog hits ordered by `(rank, !is_custom, order)`.
    enum MergedEntry {
        Custom(Value),
        Catalog(usize),
    }
    let mut merged: Vec<(u8, u8, usize, MergedEntry)> =
        Vec::with_capacity(candidates.len() + catalog_hits.len());
    for c in candidates {
        merged.push((
            c.rank,
            if c.is_custom { 0 } else { 1 },
            c.order,
            MergedEntry::Custom(c.item),
        ));
    }
    for (rank, at) in catalog_hits {
        merged.push((rank, 1, at, MergedEntry::Catalog(at)));
    }
    merged.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });

    let mut items = Vec::with_capacity(merged.len().min(limit));
    for (_, _, _, entry) in merged.into_iter().take(limit) {
        match entry {
            MergedEntry::Custom(v) => items.push(v),
            MergedEntry::Catalog(at) => {
                items.push(catalog_item_to_dto(cat, &cat.exercises[at], polish)?);
            }
        }
    }

    let mut out = Map::new();
    out.insert("ok".into(), json!(true));
    out.insert("total".into(), json!(total));
    out.insert("locale".into(), json!(locale));
    out.insert("muscles".into(), Value::Array(muscles_facets));
    out.insert("equipment".into(), Value::Array(equipment_facets));
    out.insert("items".into(), Value::Array(items));
    if include_vault {
        out.insert("unit".into(), json!(env.unit));
        out.insert("ownExercises".into(), Value::Array(own_exercises_json));
    }
    Ok(Value::Object(out))
}

// ---- Command 6: `weight` (structured + interactive + CLI `gym weigh` compatible) --------------

pub fn cmd_weight(plugin: &mut SilowniaPlugin, env: &Env, params: &Value) -> Result<Value, String> {
    let structured = has_structured_weight_args(params);
    let args = command_args(params);

    let date = match args.get("date") {
        None | Some(Value::Null) => brulion::today()?,
        Some(Value::String(s)) if trim_ascii(s).is_empty() => brulion::today()?,
        Some(Value::String(s)) => {
            let trimmed = trim_ascii(s);
            if parse_iso_date(trimmed).is_none() || brulion::weekday(trimmed).is_err() {
                return Ok(json!({
                    "ok": false,
                    "modified": false,
                    "error": "bad_argument",
                    "message": format!("{trimmed}?"),
                    "tone": "error",
                }));
            }
            trimmed.to_string()
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "modified": false,
                "error": "bad_argument",
                "message": "date?",
                "tone": "error",
            }));
        }
    };

    let default_unit = default_gym_unit(env);
    let mut weight_unit = match parse_optional_unit(args.get("unit"), default_unit) {
        Ok(u) => u.as_str().to_string(),
        Err(msg) => {
            return Ok(json!({
                "ok": false,
                "modified": false,
                "error": "bad_argument",
                "message": msg,
                "tone": "error",
            }));
        }
    };

    let raw_weight_arg = args.get("weight");
    let raw_text_arg = args.get("text");
    let raw_fat_arg = args
        .get("bodyFatPct")
        .or_else(|| args.get("body_fat_pct"))
        .or_else(|| args.get("fat"));
    let raw_note_arg = args.get("note").or_else(|| args.get("notes"));

    let mut weight = match raw_weight_arg {
        None | Some(Value::Null) => None,
        Some(v) => match parse_flexible_f64(v) {
            Some(w) => Some(w),
            None => {
                return Ok(json!({
                    "ok": false,
                    "modified": false,
                    "error": "bad_argument",
                    "message": env.t.weight_not_understood,
                    "tone": "warning",
                }));
            }
        },
    };

    let mut fat = match raw_fat_arg {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if trim_ascii(s).is_empty() => None,
        Some(v) => {
            let parsed = if let Some(s) = v.as_str() {
                parse_flexible_f64(&Value::String(s.trim_end_matches('%').trim().to_string()))
            } else {
                parse_flexible_f64(v)
            };
            match parsed {
                Some(f) => Some(f),
                None => {
                    return Ok(json!({
                        "ok": false,
                        "modified": false,
                        "error": "bad_argument",
                        "message": "bodyFatPct must be a finite number",
                        "tone": "warning",
                    }));
                }
            }
        }
    };

    let mut notes = match raw_note_arg {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => {
            if has_line_break(s) {
                return Ok(json!({
                    "ok": false,
                    "modified": false,
                    "error": "bad_argument",
                    "message": "note cannot contain line breaks",
                    "tone": "error",
                }));
            }
            trim_ascii(s).to_string()
        }
        _ => {
            return Ok(json!({
                "ok": false,
                "modified": false,
                "error": "bad_argument",
                "message": "note must be a string",
                "tone": "error",
            }));
        }
    };

    if weight.is_none()
        && let Some(text) = raw_text_arg.and_then(Value::as_str)
    {
        if has_line_break(text) {
            return Ok(json!({
                "ok": false,
                "modified": false,
                "error": "bad_argument",
                "message": env.t.weight_not_understood,
                "tone": "warning",
            }));
        }
        if let Some(p) = parse_weighing(text, &env.unit) {
            weight = Some(p.weight);
            weight_unit = p.unit;
            if fat.is_none() {
                fat = p.fat;
            }
            let combined = format!("{} {notes}", p.notes);
            notes = trim_ascii(&combined).to_string();
        } else {
            weight = None;
            fat = None;
        }
    }

    if !structured
        && weight.is_none()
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
        weight = answer.get("weight").and_then(parse_flexible_f64);
        fat = answer.get("fat").and_then(parse_flexible_f64);
        weight_unit = env.unit.clone();
    }

    let Some(w_val) = weight.filter(|&w| w.is_finite() && w > 0.0 && w <= 2000.0) else {
        return Ok(json!({
            "ok": false,
            "modified": false,
            "error": "bad_argument",
            "message": env.t.weight_not_understood,
            "tone": "warning",
        }));
    };
    if let Some(f) = fat
        && (!f.is_finite() || f <= 0.0 || f >= 100.0)
    {
        fat = None;
    }

    let line = match write_weighing(&date, w_val, &weight_unit, fat, &notes, env.w, env.comma) {
        Ok(l) => l,
        Err(err) => {
            let (code, msg) = classify_write_error(&err);
            return Ok(json!({
                "ok": false,
                "modified": false,
                "error": code,
                "message": msg,
                "tone": "error",
            }));
        }
    };

    let weight_tag = if env.lang == "pl" { "waga" } else { "weight" };
    let path = resolve_journal_path_after_write(&date, weight_tag)?;
    let kg_val = if weight_unit == "lb" {
        w_val * KG_PER_LB
    } else {
        w_val
    };

    let mut out = Map::new();
    out.insert("ok".into(), json!(true));
    out.insert("modified".into(), json!(true));
    out.insert("message".into(), json!(fmt1(env.t.weight_saved, &line)));
    out.insert("tone".into(), json!("success"));
    out.insert("date".into(), json!(date));
    out.insert("path".into(), json!(path.clone()));
    out.insert("pageId".into(), json!(path));
    out.insert("line".into(), json!(line));
    out.insert("formatted".into(), json!(format!("- {line}")));
    out.insert("weight".into(), json!(round2(w_val)));
    out.insert("unit".into(), json!(weight_unit));
    out.insert("kg".into(), json!(round2(kg_val)));
    if let Some(f) = fat {
        let rf = round1(f);
        out.insert("bodyFatPct".into(), json!(rf));
        out.insert("fat".into(), json!(rf));
    }
    if !notes.is_empty() {
        out.insert("note".into(), json!(notes));
    }
    Ok(Value::Object(out))
}
