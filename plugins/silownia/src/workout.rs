//! Workout sessions history, PR/1RM math, plans with auto-progression, rest timers, and weekly volume.

use brulion_plugin_sdk::prelude::*;

use crate::catalog::Catalog;
use crate::i18n::{Interface, Written, fmt3};
use crate::parser::{Entry, Set, Step, format_entry, format_load, parse_entry, parse_step};
use crate::util::{
    FastMap, FastSet, KG_PER_LB, add_days_iso, fold_text, format_mass, round_decimals, trim_ascii,
    val_to_f64, week_of_iso,
};
use crate::weight::{WeightDay, body_weight_on};

#[derive(Debug, Clone)]
pub struct Session {
    pub date: String,
    pub entry: Entry,
}

#[derive(Debug, Clone)]
pub struct Day {
    pub date: String,
    pub sets: Vec<Set>,
}

#[derive(Debug, Clone)]
pub struct Best {
    pub set: Set,
    pub estimate: f64,
    pub date: String,
}

pub struct MuscleWeeks {
    pub id: String,
    pub volume: Vec<f64>,
    pub sets: Vec<f64>,
}

pub struct VolumeReport {
    pub weeks: Vec<String>,
    pub muscles: Vec<MuscleWeeks>,
    pub totals: Vec<f64>,
    pub sets: Vec<i64>,
    /// 0-based index of the first week containing any workout (`>= weeks.len()` means none).
    pub first: usize,
    pub unassigned: Vec<String>,
}

pub struct SessionsCache {
    revision: i64,
    sessions: Vec<Session>,
}

impl Default for SessionsCache {
    fn default() -> Self {
        Self {
            revision: -1,
            sessions: Vec::new(),
        }
    }
}

pub fn kilograms(set: &Set, default_unit: &str) -> Option<f64> {
    let w = set.weight?;
    if set.bodyweight {
        return None;
    }
    if set.unit.as_deref().unwrap_or(default_unit) == "lb" {
        Some(w * KG_PER_LB)
    } else {
        Some(w)
    }
}

/// Epley 1RM estimate in kg; `None` above 12 reps.
pub fn e1rm(set: &Set, default_unit: &str) -> Option<f64> {
    let w = kilograms(set, default_unit)?;
    let r = set.reps?;
    if !(1..=12).contains(&r) {
        return None;
    }
    if r == 1 {
        Some(w)
    } else {
        Some(w * (1.0 + (r as f64) / 30.0))
    }
}

pub fn set_volume(set: &Set, body_kg: Option<f64>, default_unit: &str) -> f64 {
    let Some(reps) = set.reps else {
        return 0.0;
    };
    if reps <= 0 {
        return 0.0;
    }
    if set.bodyweight {
        let Some(bkg) = body_kg else {
            return 0.0;
        };
        let mut added = set.weight.unwrap_or(0.0);
        if set.unit.as_deref().unwrap_or(default_unit) == "lb" {
            added *= KG_PER_LB;
        }
        return (bkg + added).max(0.0) * (reps as f64);
    }
    kilograms(set, default_unit).unwrap_or(0.0) * (reps as f64)
}

pub fn sets_volume(sets: &[Set], body_kg: Option<f64>, default_unit: &str) -> f64 {
    sets.iter()
        .map(|s| set_volume(s, body_kg, default_unit))
        .sum()
}

pub fn is_done(task: Option<&str>) -> bool {
    matches!(task, None | Some("x") | Some("X"))
}

impl SessionsCache {
    pub fn get(&mut self, w: &Written) -> Result<&[Session], String> {
        let rev = brulion::revision()?;
        if self.revision == rev {
            return Ok(&self.sessions);
        }

        let mut out: Vec<Session> = Vec::new();
        let mut seen: FastSet<String> = FastSet::default();
        for &tag in w.workout_tags {
            for workout in brulion::blocks(json!({ "tag": tag, "journal": true }))? {
                let Some(date) = workout.get("date").and_then(Value::as_str) else {
                    continue;
                };
                let Some(ref_str) = workout.get("ref").and_then(Value::as_str) else {
                    continue;
                };
                if !seen.insert(ref_str.to_string()) {
                    continue;
                }
                match workout.get("children").and_then(Value::as_array) {
                    Some(children) if !children.is_empty() => {
                        for line in children {
                            collect_session_line(line, date, &mut out);
                        }
                    }
                    _ => collect_session_line(&workout, date, &mut out),
                }
            }
        }
        // Stable sort by date preserves note order within each day.
        out.sort_by(|x, y| x.date.cmp(&y.date));

        self.revision = rev;
        self.sessions = out;
        Ok(&self.sessions)
    }
}

fn collect_session_line(line: &Value, date: &str, out: &mut Vec<Session>) {
    let task = line.get("task").and_then(Value::as_str);
    if !is_done(task) {
        return;
    }
    let text = line.get("text").and_then(Value::as_str).unwrap_or("");
    if let Some(entry) = parse_entry(text) {
        out.push(Session {
            date: date.to_string(),
            entry,
        });
    }
}

pub fn sessions_of<'a>(
    sessions: &'a [Session],
    exercise: &str,
) -> Result<Vec<&'a Session>, String> {
    let key = fold_text(exercise)?;
    let mut out = Vec::new();
    for s in sessions {
        if fold_text(&s.entry.exercise)? == key {
            out.push(s);
        }
    }
    Ok(out)
}

pub fn days_from(sessions: &[&Session]) -> Vec<Day> {
    let mut days: Vec<Day> = Vec::new();
    for s in sessions {
        if let Some(last) = days.last_mut()
            && last.date == s.date
        {
            last.sets.extend(s.entry.sets.iter().cloned());
        } else {
            days.push(Day {
                date: s.date.clone(),
                sets: s.entry.sets.clone(),
            });
        }
    }
    days
}

pub fn best_of(days: &[Day], default_unit: &str) -> Option<Best> {
    let mut best: Option<Best> = None;
    for day in days {
        for set in &day.sets {
            if let Some(est) = e1rm(set, default_unit)
                && best.as_ref().is_none_or(|b| est > b.estimate)
            {
                best = Some(Best {
                    set: set.clone(),
                    estimate: est,
                    date: day.date.clone(),
                });
            }
        }
    }
    best
}

pub fn heaviest(sets: &[Set], default_unit: &str) -> Option<f64> {
    let mut top: Option<f64> = None;
    for set in sets {
        if let Some(w) = kilograms(set, default_unit)
            && top.is_none_or(|t| w > t)
        {
            top = Some(w);
        }
    }
    top
}

pub fn record_of(
    days: &[Day],
    w: &Written,
    t: &Interface,
    default_unit: &str,
    comma: bool,
) -> Option<String> {
    let best = best_of(days, default_unit)?;
    let load = format_load(&best.set, w, default_unit, comma);
    let reps = best.set.reps.unwrap_or(0);
    let best_str = format!("{load} × {reps}");
    let est_str = format_mass(best.estimate, None, default_unit, comma);
    Some(fmt3(t.record, &best_str, &est_str, &best.date))
}

// ---- Plans & progression ----------------------------------------------------------------------

pub fn plan_pages(w: &Written) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = Vec::new();
    let mut seen: FastSet<String> = FastSet::default();
    for &tag in w.plan_tags {
        for name in brulion::pages(Some(json!({ "tag": tag })))? {
            if seen.insert(name.clone()) {
                names.push(name);
            }
        }
    }
    brulion::sorted(&names)
}

pub fn next_entry(
    item: &Entry,
    step: Option<Step>,
    default_unit: &str,
    sessions: &[Session],
) -> Result<Entry, String> {
    let days = days_from(&sessions_of(sessions, &item.exercise)?);
    let last = days.last();
    let planned = &item.sets;
    let mut weight = planned
        .first()
        .filter(|s| !s.bodyweight)
        .and_then(|s| s.weight);
    let mut unit = planned
        .first()
        .filter(|s| !s.bodyweight)
        .and_then(|s| s.unit.clone());

    if let Some(last_day) = last {
        let mut top: Option<(f64, f64, Option<String>)> = None;
        for set in &last_day.sets {
            if let Some(sw) = set.weight
                && let Some(kg) = kilograms(set, default_unit)
                && top.as_ref().is_none_or(|(_, best_kg, _)| kg > *best_kg)
            {
                top = Some((sw, kg, set.unit.clone()));
            }
        }
        if let Some((top_w, _, top_unit)) = top {
            let effective_top_unit = top_unit.as_deref().unwrap_or(default_unit);
            let mut done = 0usize;
            let target = planned.first().and_then(|s| s.reps).unwrap_or(0);
            for set in &last_day.sets {
                if !set.bodyweight
                    && set.unit.as_deref().unwrap_or(default_unit) == effective_top_unit
                    && set.weight == Some(top_w)
                    && set.reps.unwrap_or(0) >= target
                {
                    done += 1;
                }
            }
            let success = done >= planned.len();
            let (increment, converted) = match step {
                Some(Step {
                    amount,
                    unit: step_unit,
                }) => {
                    let s_unit = step_unit.unwrap_or(default_unit);
                    if s_unit == effective_top_unit {
                        (amount, false)
                    } else if s_unit == "kg" && effective_top_unit == "lb" {
                        (amount / KG_PER_LB, true)
                    } else if s_unit == "lb" && effective_top_unit == "kg" {
                        (amount * KG_PER_LB, true)
                    } else {
                        (amount, false)
                    }
                }
                None => (if effective_top_unit == "lb" { 5.0 } else { 2.5 }, false),
            };
            weight = Some(if success {
                let raw = top_w + increment;
                if converted {
                    round_decimals(raw, 1)
                } else {
                    raw
                }
            } else {
                top_w
            });
            unit = Some(effective_top_unit.to_string());
        }
    }

    let sets: Vec<Set> = planned
        .iter()
        .map(|p| {
            let mut set = p.clone();
            if let Some(wt) = weight {
                set.weight = Some(wt);
                set.unit = unit.clone();
                set.bodyweight = false;
            }
            set
        })
        .collect();

    Ok(Entry {
        exercise: item.exercise.clone(),
        label: item.label.clone(),
        linked: item.linked,
        sets,
        notes: String::new(),
    })
}

pub fn workout_text(
    plan: &str,
    w: &Written,
    default_unit: &str,
    comma: bool,
    sessions: &[Session],
) -> Result<String, String> {
    let mut lines = vec![
        format!("- {plan} #{}", w.tag),
        format!("  plan:: [[{plan}]]"),
    ];
    for block in brulion::blocks(json!({ "page": plan }))? {
        let text = block.get("text").and_then(Value::as_str).unwrap_or("");
        if let Some(item) = parse_entry(text) {
            let props = block.get("props").and_then(Value::as_object);
            let prog = props.and_then(|p| {
                p.get("progresja")
                    .or_else(|| p.get("progression"))
                    .and_then(Value::as_str)
            });
            let step = parse_step(prog);
            let next = next_entry(&item, step, default_unit, sessions)?;
            lines.push(format!(
                "  - [ ] {}",
                format_entry(&next, w, default_unit, comma)
            ));
        }
    }
    Ok(lines.join("\n"))
}

// ---- Rest timer -------------------------------------------------------------------------------

fn parse_rest_number(s: &str) -> Option<f64> {
    if s.is_empty() {
        return None;
    }
    let val = s.replace(',', ".").parse::<f64>().ok()?;
    (val.is_finite() && val > 0.0).then_some(val)
}

fn parse_clock_seconds(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split(':').collect();
    let total = match parts.as_slice() {
        [m, sec]
            if !m.is_empty()
                && m.bytes().all(|b| b.is_ascii_digit())
                && sec.len() == 2
                && sec.bytes().all(|b| b.is_ascii_digit()) =>
        {
            m.parse::<i64>().ok()? * 60 + sec.parse::<i64>().ok()?
        }
        [h, m, sec]
            if !h.is_empty()
                && h.bytes().all(|b| b.is_ascii_digit())
                && m.len() == 2
                && m.bytes().all(|b| b.is_ascii_digit())
                && sec.len() == 2
                && sec.bytes().all(|b| b.is_ascii_digit()) =>
        {
            h.parse::<i64>().ok()? * 3600 + m.parse::<i64>().ok()? * 60 + sec.parse::<i64>().ok()?
        }
        _ => return None,
    };
    (total > 0).then(|| total.clamp(1, 86_400))
}

fn parse_rest_seconds(raw: &str) -> Option<i64> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains(':') {
        return parse_clock_seconds(&lower);
    }
    // Single bare positive number (seconds) or sum of `<number><s|sec|sek|min|h>` parts
    // (e.g. `90`, `3 min 30 s`, `3min30s`, `1 h 30 min`).
    let bytes = lower.as_bytes();
    let n = bytes.len();
    let mut pos = 0usize;
    let mut total = 0.0_f64;
    let mut parts = 0usize;
    let mut saw_unitless = false;
    while pos < n {
        while pos < n && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= n {
            break;
        }
        let num_start = pos;
        while pos < n && (bytes[pos].is_ascii_digit() || bytes[pos] == b',' || bytes[pos] == b'.') {
            pos += 1;
        }
        if pos == num_start {
            return None;
        }
        let val = parse_rest_number(&lower[num_start..pos])?;
        while pos < n && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let u_start = pos;
        while pos < n && bytes[pos].is_ascii_alphabetic() {
            pos += 1;
        }
        if pos > u_start {
            let scale = match &lower[u_start..pos] {
                "h" => 3600.0,
                "min" => 60.0,
                "s" | "sec" | "sek" => 1.0,
                _ => return None,
            };
            total += val * scale;
            parts += 1;
        } else {
            saw_unitless = true;
            total += val;
            parts += 1;
        }
    }
    if parts == 0 || (saw_unitless && parts > 1) || !total.is_finite() || total <= 0.0 {
        return None;
    }
    Some(total.round().clamp(1.0, 86_400.0) as i64)
}

pub fn rest_seconds(props: Option<&Map<String, Value>>) -> Result<i64, String> {
    if let Some(p) = props
        && let Some(text) = p
            .get("przerwa")
            .or_else(|| p.get("rest"))
            .and_then(Value::as_str)
        && let Some(secs) = parse_rest_seconds(text)
    {
        return Ok(secs);
    }
    let val = brulion::setting("rest")?;
    Ok(rest_from_setting(&val))
}

/// The `rest` setting in whole seconds, clamped to 1 s .. 24 h; 120 s when it is not a number.
fn rest_from_setting(val: &Value) -> i64 {
    let secs = val_to_f64(val).unwrap_or(120.0).clamp(1.0, 86_400.0);
    secs.round() as i64
}

pub fn workout_rest(workout: &Value) -> Result<i64, String> {
    let props = workout.get("props").and_then(Value::as_object);
    if let Some(p) = props {
        if p.contains_key("przerwa") || p.contains_key("rest") {
            return rest_seconds(Some(p));
        }
        if let Some(plan) = p.get("plan").and_then(Value::as_str) {
            let target = extract_link_target(plan);
            if !target.is_empty()
                && let Some(page) = brulion::page(target)?
            {
                let page_props = page.get("props").and_then(Value::as_object);
                return rest_seconds(page_props);
            }
        }
    }
    rest_seconds(None)
}

fn extract_link_target(text: &str) -> &str {
    if let Some(start) = text.find("[[") {
        let after = &text[start + 2..];
        let end = after.find([']', '|']).unwrap_or(after.len());
        let inner = &after[..end];
        if !inner.is_empty() {
            return inner;
        }
    }
    trim_ascii(text)
}

// ---- Weekly volume ----------------------------------------------------------------------------

pub fn volume_report(
    weeks: usize,
    sessions: &[Session],
    weight_days: &[WeightDay],
    catalog: &Catalog,
    default_unit: &str,
) -> Result<VolumeReport, String> {
    let today = brulion::today()?;
    let week_start = brulion::week_start()?;
    let current = week_of_iso(&today, week_start)?;
    let first = add_days_iso(&current, -7 * (weeks as i64 - 1))?;

    let mut week_list: Vec<String> = Vec::with_capacity(weeks);
    let mut index: FastMap<String, usize> =
        FastMap::with_capacity_and_hasher(weeks, Default::default());
    for i in 0..weeks {
        let d = add_days_iso(&first, 7 * (i as i64))?;
        index.insert(d.clone(), i);
        week_list.push(d);
    }

    let mut totals = vec![0.0; weeks];
    let mut set_counts = vec![0i64; weeks];
    let mut by_muscle: FastMap<String, usize> = FastMap::default();
    let mut muscles: Vec<MuscleWeeks> = Vec::new();
    let mut known: FastMap<String, (Vec<String>, Vec<String>)> = FastMap::default();
    let mut unassigned: Vec<String> = Vec::new();
    let mut missing: FastSet<String> = FastSet::default();
    let mut first_week = weeks;
    let mut week_cache: FastMap<String, Option<usize>> = FastMap::default();

    let mut add_muscle = |id: &str, week: usize, amount: f64, count: f64| {
        let idx = if let Some(&existing) = by_muscle.get(id) {
            existing
        } else {
            let new_idx = muscles.len();
            muscles.push(MuscleWeeks {
                id: id.to_string(),
                volume: vec![0.0; weeks],
                sets: vec![0.0; weeks],
            });
            by_muscle.insert(id.to_string(), new_idx);
            new_idx
        };
        muscles[idx].volume[week] += amount;
        muscles[idx].sets[week] += count;
    };

    for s in sessions {
        if s.date < first {
            continue;
        }
        let week_opt = if let Some(&cached) = week_cache.get(&s.date) {
            cached
        } else {
            let w_start = week_of_iso(&s.date, week_start)?;
            let found = index.get(&w_start).copied();
            week_cache.insert(s.date.clone(), found);
            found
        };
        let Some(week) = week_opt else {
            continue; // date after current week
        };
        if week < first_week {
            first_week = week;
        }
        let key = fold_text(&s.entry.exercise)?;
        let (primary, secondary) = if let Some(m) = known.get(&key) {
            m.clone()
        } else {
            let m = catalog.muscles_of(&s.entry.exercise)?;
            known.insert(key.clone(), m.clone());
            m
        };
        let body_kg = body_weight_on(weight_days, &s.date);
        let amount = sets_volume(&s.entry.sets, body_kg, default_unit);
        let count = s.entry.sets.len() as f64;
        totals[week] += amount;
        set_counts[week] += s.entry.sets.len() as i64;
        if primary.is_empty() && missing.insert(key) {
            unassigned.push(s.entry.exercise.clone());
        }
        for id in &primary {
            add_muscle(id, week, amount, count);
        }
        for id in &secondary {
            add_muscle(id, week, amount / 2.0, count / 2.0);
        }
    }

    // Sort busiest first: this week's volume + period average.
    let weights: FastMap<String, f64> = muscles
        .iter()
        .map(|row| {
            let sum: f64 = row.volume.iter().sum();
            let score = row.volume[weeks - 1] + sum / (weeks as f64);
            (row.id.clone(), score)
        })
        .collect();

    muscles.sort_by(|x, y| {
        let wx = weights[&x.id];
        let wy = weights[&y.id];
        wy.total_cmp(&wx).then_with(|| x.id.cmp(&y.id))
    });

    Ok(VolumeReport {
        weeks: week_list,
        muscles,
        totals,
        sets: set_counts,
        first: first_week,
        unassigned: brulion::sorted(&unassigned)?,
    })
}

/// Average of `values[first .. values.len() - 1]` (weeks before the current week).
pub fn average_before(values: &[f64], first: usize) -> Option<f64> {
    if values.is_empty() || first + 1 >= values.len() {
        return None;
    }
    let slice = &values[first..values.len() - 1];
    let sum: f64 = slice.iter().sum();
    Some(sum / (slice.len() as f64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{INTERFACE_EN, WRITTEN_EN, WRITTEN_PL};

    fn set(weight: Option<f64>, unit: Option<&str>, reps: Option<i64>) -> Set {
        let mut s = Set::empty(None);
        s.weight = weight;
        s.unit = unit.map(str::to_string);
        s.reps = reps;
        s
    }

    fn session(date: &str, line: &str) -> Session {
        Session {
            date: date.into(),
            entry: parse_entry(line).unwrap(),
        }
    }

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn kilograms_converts_pounds_and_skips_bodyweight() {
        assert_eq!(
            kilograms(&set(Some(100.0), Some("kg"), Some(5)), "lb"),
            Some(100.0)
        );
        assert!(approx(
            kilograms(&set(Some(100.0), Some("lb"), Some(5)), "kg").unwrap(),
            45.359_237
        ));
        assert!(approx(
            kilograms(&set(Some(100.0), None, Some(5)), "lb").unwrap(),
            45.359_237
        ));
        assert_eq!(
            kilograms(&set(Some(100.0), None, Some(5)), "kg"),
            Some(100.0)
        );
        assert_eq!(kilograms(&set(None, Some("kg"), Some(5)), "kg"), None);
        let mut bw = set(Some(10.0), Some("kg"), Some(5));
        bw.bodyweight = true;
        assert_eq!(kilograms(&bw, "kg"), None);
    }

    #[test]
    fn epley_one_rep_max() {
        assert_eq!(e1rm(&set(Some(100.0), None, Some(1)), "kg"), Some(100.0));
        assert!(approx(
            e1rm(&set(Some(100.0), None, Some(5)), "kg").unwrap(),
            100.0 * (1.0 + 5.0 / 30.0)
        ));
        assert!(approx(
            e1rm(&set(Some(100.0), None, Some(12)), "kg").unwrap(),
            140.0
        ));
        assert_eq!(e1rm(&set(Some(100.0), None, Some(13)), "kg"), None);
        assert_eq!(e1rm(&set(Some(100.0), None, Some(0)), "kg"), None);
        assert_eq!(e1rm(&set(Some(100.0), None, Some(-3)), "kg"), None);
        assert_eq!(e1rm(&set(Some(100.0), None, None), "kg"), None);
        assert_eq!(e1rm(&set(None, None, Some(5)), "kg"), None);
        assert!(approx(
            e1rm(&set(Some(225.0), Some("lb"), Some(1)), "kg").unwrap(),
            225.0 * KG_PER_LB
        ));
    }

    #[test]
    fn set_and_session_volume() {
        assert_eq!(
            set_volume(&set(Some(100.0), None, Some(5)), None, "kg"),
            500.0
        );
        assert!(approx(
            set_volume(&set(Some(100.0), Some("lb"), Some(10)), None, "kg"),
            1000.0 * KG_PER_LB
        ));
        assert_eq!(
            set_volume(&set(None, None, Some(10)), Some(80.0), "kg"),
            0.0
        );
        assert_eq!(set_volume(&set(Some(100.0), None, None), None, "kg"), 0.0);
        assert_eq!(
            set_volume(&set(Some(100.0), None, Some(0)), None, "kg"),
            0.0
        );
        assert_eq!(
            set_volume(&set(Some(100.0), None, Some(-5)), None, "kg"),
            0.0
        );

        let mut bw = set(None, None, Some(10));
        bw.bodyweight = true;
        assert_eq!(set_volume(&bw, None, "kg"), 0.0);
        assert_eq!(set_volume(&bw, Some(80.0), "kg"), 800.0);
        bw.weight = Some(10.0);
        bw.unit = Some("kg".into());
        assert_eq!(set_volume(&bw, Some(80.0), "kg"), 900.0);
        bw.weight = Some(-20.0);
        bw.unit = Some("lb".into());
        assert!(approx(
            set_volume(&bw, Some(80.0), "kg"),
            (80.0 - 20.0 * KG_PER_LB) * 10.0
        ));
        // Assistance heavier than the body counts as nothing, never negative.
        bw.weight = Some(-100.0);
        bw.unit = Some("kg".into());
        assert_eq!(set_volume(&bw, Some(80.0), "kg"), 0.0);
        // A bodyweight set's added load without a unit follows `default_unit` (docs/SYNTAX.md).
        bw.weight = Some(10.0);
        bw.unit = None;
        assert!(approx(
            set_volume(&bw, Some(80.0), "lb"),
            (80.0 + 10.0 * KG_PER_LB) * 10.0
        ));

        let e = parse_entry("Przysiad 100 kg 3×5 MC 2×10").unwrap();
        assert_eq!(sets_volume(&e.sets, Some(70.0), "kg"), 1500.0 + 1400.0);
        assert_eq!(sets_volume(&[], Some(70.0), "kg"), 0.0);
    }

    #[test]
    fn task_states() {
        assert!(is_done(None));
        assert!(is_done(Some("x")));
        assert!(is_done(Some("X")));
        assert!(!is_done(Some(" ")));
        assert!(!is_done(Some("-")));
        assert!(!is_done(Some("")));
    }

    #[test]
    fn sessions_are_matched_without_case_or_diacritics() {
        let sessions = vec![
            session("2026-11-02", "Wyciskanie leżąc 80 kg 5"),
            session("2026-11-02", "Przysiad 100 kg 5"),
            session("2026-11-02", "[[WYCISKANIE LEZAC]] 82,5 kg 3"),
            session("2026-11-05", "wyciskanie  leżąc 85 kg 1"),
        ];
        let found = sessions_of(&sessions, "Wyciskanie Leżąc").unwrap();
        assert_eq!(found.len(), 3);
        let days = days_from(&found);
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].date, "2026-11-02");
        assert_eq!(days[0].sets.len(), 2);
        assert_eq!(days[1].sets.len(), 1);
        assert!(sessions_of(&sessions, "Martwy ciąg").unwrap().is_empty());
        assert!(days_from(&[]).is_empty());
    }

    #[test]
    fn best_and_heaviest() {
        let days = vec![
            Day {
                date: "2026-11-02".into(),
                sets: parse_entry("Przysiad 100 kg 5; 120 kg 1; 60 kg 20")
                    .unwrap()
                    .sets,
            },
            Day {
                date: "2026-11-09".into(),
                sets: parse_entry("Przysiad 110 kg 3; MC 30").unwrap().sets,
            },
        ];
        let best = best_of(&days, "kg").unwrap();
        // 100×5 → 116.67, 120×1 → 120, 110×3 → 121: the later, higher estimate wins.
        assert_eq!(best.date, "2026-11-09");
        assert!(approx(best.estimate, 121.0));
        assert_eq!(best.set.weight, Some(110.0));
        // A tie keeps the earlier best.
        let tie = vec![
            days[0].clone(),
            Day {
                date: "2026-12-01".into(),
                sets: vec![set(Some(120.0), None, Some(1))],
            },
        ];
        assert_eq!(best_of(&tie, "kg").unwrap().date, "2026-11-02");
        assert!(best_of(&[], "kg").is_none());
        assert!(
            best_of(
                &[Day {
                    date: "x".into(),
                    sets: parse_entry("Deska 3×60 s").unwrap().sets
                }],
                "kg"
            )
            .is_none()
        );

        assert_eq!(heaviest(&days[0].sets, "kg"), Some(120.0));
        assert_eq!(heaviest(&days[1].sets, "kg"), Some(110.0));
        assert!(approx(
            heaviest(
                &[
                    set(Some(300.0), Some("lb"), Some(1)),
                    set(Some(130.0), Some("kg"), Some(1))
                ],
                "kg"
            )
            .unwrap(),
            300.0 * KG_PER_LB
        ));
        assert_eq!(heaviest(&[], "kg"), None);

        let text = record_of(&days, &WRITTEN_EN, &INTERFACE_EN, "kg", false).unwrap();
        assert!(text.contains("110 kg × 3"), "{text}");
        assert!(text.contains("121 kg"), "{text}");
        assert!(text.contains("2026-11-09"), "{text}");
        assert!(record_of(&[], &WRITTEN_EN, &INTERFACE_EN, "kg", false).is_none());
    }

    #[test]
    fn progression_adds_a_step_only_after_a_full_success() {
        let plan = parse_entry("[[Przysiad]] 100 kg 3×5").unwrap();
        // No history: the plan as written, notes dropped.
        let next = next_entry(&plan, None, "kg", &[]).unwrap();
        assert_eq!(
            format_entry(&next, &WRITTEN_PL, "kg", true),
            "[[Przysiad]] 100 kg 3×5"
        );

        let done = [session("2026-11-02", "Przysiad 100 kg 3×5")];
        let next = next_entry(&plan, None, "kg", &done).unwrap();
        assert_eq!(
            format_entry(&next, &WRITTEN_PL, "kg", true),
            "[[Przysiad]] 102,5 kg 3×5"
        );
        let next = next_entry(
            &plan,
            Some(Step {
                amount: 5.0,
                unit: Some("kg"),
            }),
            "kg",
            &done,
        )
        .unwrap();
        assert_eq!(next.sets[0].weight, Some(105.0));

        // Cross-unit step: +5 lb on 100 kg -> 102.3 kg; +5 kg on 225 lb -> 236 lb.
        let next_lb_step = next_entry(
            &plan,
            Some(Step {
                amount: 5.0,
                unit: Some("lb"),
            }),
            "kg",
            &done,
        )
        .unwrap();
        assert_eq!(
            format_entry(&next_lb_step, &WRITTEN_PL, "kg", true),
            "[[Przysiad]] 102,3 kg 3×5"
        );

        let failed = [session("2026-11-02", "Przysiad 100 kg 5, 5, 4")];
        let next = next_entry(&plan, None, "kg", &failed).unwrap();
        assert_eq!(next.sets[0].weight, Some(100.0));

        // The last day only, and its heaviest load.
        let history = [
            session("2026-11-02", "Przysiad 90 kg 3×5"),
            session("2026-11-05", "Przysiad 60 kg 1×5; 105 kg 3×6"),
        ];
        let next = next_entry(&plan, None, "kg", &history).unwrap();
        assert_eq!(next.sets[0].weight, Some(107.5));
        assert_eq!(next.sets.len(), 3);

        // Mixed-unit day picks the truly heaviest set (100 kg > 200 lb).
        let mixed = [session("2026-11-05", "Przysiad 200 lb 3×5; 100 kg 3×5")];
        let next = next_entry(&plan, None, "kg", &mixed).unwrap();
        assert_eq!(
            format_entry(&next, &WRITTEN_PL, "kg", true),
            "[[Przysiad]] 102,5 kg 3×5"
        );

        // Pounds step by 5 and keep their unit even when the gym setting is kg.
        let pounds = [session("2026-11-02", "Squat 225 lb 3×5")];
        let squat = parse_entry("Squat 200 lb 3×5").unwrap();
        let next = next_entry(&squat, None, "kg", &pounds).unwrap();
        assert_eq!(
            format_entry(&next, &WRITTEN_EN, "kg", false),
            "Squat 230 lb 3×5"
        );

        let next_lb = next_entry(&squat, None, "lb", &pounds).unwrap();
        assert_eq!(
            format_entry(&next_lb, &WRITTEN_EN, "lb", false),
            "Squat 230 lb 3×5"
        );

        let next_kg_step = next_entry(
            &squat,
            Some(Step {
                amount: 5.0,
                unit: Some("kg"),
            }),
            "lb",
            &pounds,
        )
        .unwrap();
        assert_eq!(
            format_entry(&next_kg_step, &WRITTEN_EN, "lb", false),
            "Squat 236 lb 3×5"
        );

        // `progresja:: 0 kg` holds the weight instead of falling back to the default step.
        let next_hold = next_entry(
            &plan,
            Some(Step {
                amount: 0.0,
                unit: Some("kg"),
            }),
            "kg",
            &done,
        )
        .unwrap();
        assert_eq!(
            format_entry(&next_hold, &WRITTEN_PL, "kg", true),
            "[[Przysiad]] 100 kg 3×5"
        );

        // Unitless history follows `default_unit`.
        let unitless_lb = [session("2026-11-02", "Squat 225 3×5")];
        let next_unitless = next_entry(
            &squat,
            Some(Step {
                amount: 2.5,
                unit: None,
            }),
            "lb",
            &unitless_lb,
        )
        .unwrap();
        assert_eq!(
            format_entry(&next_unitless, &WRITTEN_EN, "lb", false),
            "Squat 227.5 lb 3×5"
        );

        // Bodyweight-only history leaves a bodyweight plan alone.
        let pullups = parse_entry("Podciąganie MC 3×8").unwrap();
        let bw = [session("2026-11-02", "Podciąganie MC 3×8")];
        let next = next_entry(&pullups, None, "kg", &bw).unwrap();
        assert!(next.sets.iter().all(|s| s.bodyweight && s.weight.is_none()));

        // Weighted/assisted bodyweight plans (`MC-20 3×8`, `MC+10 3×8`) keep bodyweight with no history.
        let assisted = parse_entry("[[Wspomagane]] MC-20 3×8").unwrap();
        let next_assisted = next_entry(&assisted, None, "kg", &[]).unwrap();
        assert_eq!(
            format_entry(&next_assisted, &WRITTEN_PL, "kg", true),
            "[[Wspomagane]] MC-20 kg 3×8"
        );
        let weighted_bw = parse_entry("[[Dipy]] MC+10 3×8").unwrap();
        let next_weighted_bw = next_entry(&weighted_bw, None, "kg", &[]).unwrap();
        assert_eq!(
            format_entry(&next_weighted_bw, &WRITTEN_PL, "kg", true),
            "[[Dipy]] MC+10 kg 3×8"
        );
    }

    #[test]
    fn rest_from_plan_properties() {
        let props = |k: &str, v: &str| -> Map<String, Value> {
            let mut m = Map::new();
            m.insert(k.into(), json!(v));
            m
        };
        assert_eq!(rest_seconds(Some(&props("przerwa", "90 s"))).unwrap(), 90);
        assert_eq!(rest_seconds(Some(&props("rest", "2 min"))).unwrap(), 120);
        assert_eq!(rest_seconds(Some(&props("przerwa", "1:30"))).unwrap(), 90);
        assert_eq!(
            rest_seconds(Some(&props("przerwa", "2,5 min"))).unwrap(),
            150
        );
        assert_eq!(rest_seconds(Some(&props("przerwa", "90"))).unwrap(), 90);
        assert_eq!(
            rest_seconds(Some(&props("rest", "3 min 30 s"))).unwrap(),
            210
        );
        assert_eq!(rest_seconds(Some(&props("rest", "3min30s"))).unwrap(), 210);
        assert_eq!(
            rest_seconds(Some(&props("rest", "1 h 30 min"))).unwrap(),
            5400
        );
        assert_eq!(rest_seconds(Some(&props("przerwa", "0,4 s"))).unwrap(), 1);
        // Without a valid duration it falls back to the setting: no host natively.
        assert!(rest_seconds(Some(&props("przerwa", "dużo"))).is_err());
        assert!(rest_seconds(Some(&props("przerwa", "0 s"))).is_err());
        assert!(rest_seconds(Some(&props("przerwa", "90 kg"))).is_err());
        assert!(rest_seconds(Some(&props("przerwa", "3 min szybko"))).is_err());
        assert!(rest_seconds(Some(&props("przerwa", "3 min 30"))).is_err());
        assert!(rest_seconds(None).is_err());
    }

    #[test]
    fn rest_setting_is_clamped_to_a_day() {
        assert_eq!(rest_from_setting(&json!(90)), 90);
        assert_eq!(rest_from_setting(&json!("45")), 45);
        assert_eq!(rest_from_setting(&json!(89.5)), 90);
        assert_eq!(rest_from_setting(&json!(0)), 1);
        assert_eq!(rest_from_setting(&json!(-30)), 1);
        assert_eq!(rest_from_setting(&json!(1e12)), 86_400);
        assert_eq!(rest_from_setting(&json!(86_400)), 86_400);
        assert_eq!(rest_from_setting(&json!("abc")), 120);
        assert_eq!(rest_from_setting(&Value::Null), 120);
        assert_eq!(rest_from_setting(&json!(true)), 120);
    }

    #[test]
    fn rest_setting_ignores_non_finite_text() {
        // `NaN.clamp(1, 86400).round() as i64` is 0: a zero-second timer.
        assert_eq!(rest_from_setting(&json!("NaN")), 120);
        assert_eq!(rest_from_setting(&json!("inf")), 120);
        assert_eq!(rest_from_setting(&json!("-inf")), 120);
    }

    #[test]
    fn link_targets() {
        assert_eq!(extract_link_target("[[Plan A]]"), "Plan A");
        assert_eq!(extract_link_target("[[Plan nóg|nogi]]"), "Plan nóg");
        assert_eq!(extract_link_target("zobacz [[Żółw]] tu"), "Żółw");
        assert_eq!(extract_link_target("  Plan B "), "Plan B");
        assert_eq!(extract_link_target("[[]]"), "[[]]");
        assert_eq!(extract_link_target("[[Bez końca"), "Bez końca");
        assert_eq!(extract_link_target(""), "");
    }

    #[test]
    fn averages_before_the_current_week() {
        assert_eq!(average_before(&[10.0, 20.0, 30.0, 99.0], 0), Some(20.0));
        assert_eq!(average_before(&[10.0, 20.0, 30.0, 99.0], 2), Some(30.0));
        assert_eq!(average_before(&[10.0, 20.0, 30.0, 99.0], 3), None);
        assert_eq!(average_before(&[10.0, 20.0], 5), None);
        assert_eq!(average_before(&[99.0], 0), None);
        assert_eq!(average_before(&[], 0), None);
    }
}
