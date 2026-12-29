//! Pure-Rust Gym workout tracker, plans, Epley 1RM progress, weekly muscle volume, body weight
//! log with Hacker's Diet exponential trend, and built-in exercise catalog (`docs/SYNTAX.md` §5).
//!
//! Works identically across Desktop Tauri, Android Tauri, and WebAssembly PWA by reading and
//! writing standard Markdown daily-note `#trening` / `#workout`, `#plan-treningowy` /
//! `#workout-plan` / `#trainingsplan`, and `#waga` / `#weight` blocks through `Vault` + `VaultIndex`.

use std::collections::{BTreeMap, HashMap, HashSet};

use brulion_dates::{Date, add_days, days_to, iso_date, parse_iso_date};
use brulion_index::VaultIndex;
use brulion_markdown::{TaskStatus, set_task_status};
use brulion_notebook::{append_block, day_note};
use brulion_text::{fold_key, preferred_eol, split_lines};
use brulion_util::paths;
use brulion_vault::Vault;

use crate::extensions_m9b::stored_extension_settings;
use crate::gym_media::{CatalogPictures, collect_exercise_media, media_for};
use crate::open_notes::OpenNotes;
use crate::planning::PlanningContext;
use crate::protocol::{
    GymCatalogExerciseDto, GymExerciseEntryDto, GymExerciseMediaDto, GymExerciseProgressDto,
    GymLogSetParams, GymLogWeightParams, GymMuscleWeekDto, GymMutationResult, GymPlanDto,
    GymPlanExerciseDto, GymProgressPointDto, GymSetDto, GymStartPlanParams, GymSummaryParams,
    GymSummaryResult, GymToggleExerciseParams, GymUnit, GymVolumeRowDto, GymWeighInDto,
    GymWorkoutDto, RpcError, UiLanguage,
};
use crate::rich_blocks::fenced_lines;

const LB_PER_KG: f64 = 2.204_622_621_8;
const DEFAULT_REST_SECONDS: u32 = 120;

/// The gym's unit and rest time: the extension's `unit` and `rest` settings on this device, which
/// "Settings of Gym" and the Gym view write and the plugin reads with `brulion.setting`.
struct GymSettings {
    unit: GymUnit,
    rest_seconds: u32,
}

/// A value that no longer fits reads as the default, as the plugin reads it.
fn gym_settings(vault: &mut Vault) -> GymSettings {
    let stored = stored_extension_settings(vault, "silownia");
    let unit = match stored.get("unit").and_then(|v| v.as_str()) {
        Some("lb") => GymUnit::Lb,
        _ => GymUnit::Kg,
    };
    let rest_seconds = stored
        .get("rest")
        .and_then(|v| v.as_f64())
        .map_or(DEFAULT_REST_SECONDS, |secs| {
            secs.round().clamp(1.0, 86_400.0) as u32
        });
    GymSettings { unit, rest_seconds }
}

/// An exercise of the notebook, with the set its next one starts from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OwnExercise {
    pub name: String,
    pub last: Option<GymSetDto>,
}

/// The notebook's own exercises and the unit of their weights. The one done last today comes
/// first, then those today's workout still plans, in its order, then the others done, the last one
/// first, then those only a plan's page has. Each has its last set, or the one planned for today.
pub(crate) fn own_exercises(
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
) -> (GymUnit, Vec<OwnExercise>) {
    let GymSettings { unit, rest_seconds } = gym_settings(vault);
    let workouts = collect_workouts(vault, index, unit, unit, rest_seconds, &[], &HashMap::new());
    let plans = collect_plans_internal(vault, index, unit, unit, rest_seconds, &workouts);
    let today = iso_date(today);
    // An open line is a plan: today's comes next, one of a day gone by was never done. A line with
    // neither a link nor a set is a remark in the workout.
    let (done, open): (Vec<_>, Vec<_>) = workouts
        .iter()
        .flat_map(|w| w.exercises.iter().map(|e| (w.date == today, e)))
        .filter(|(_, e)| e.linked || !e.sets.is_empty())
        .partition(|(_, e)| e.done);
    let last_done = |(_, e): &(bool, &GymExerciseEntryDto)| OwnExercise {
        name: e.name.clone(),
        last: e.sets.last().cloned(),
    };
    let just_done = done.iter().rev().find(|(is_today, _)| *is_today);
    let planned_today = open.iter().filter(|(is_today, _)| *is_today);
    let only_planned = plans.iter().flat_map(|p| &p.exercises);

    let mut own: Vec<OwnExercise> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for exercise in just_done
        .into_iter()
        .map(last_done)
        .chain(planned_today.map(|(_, e)| OwnExercise {
            name: e.name.clone(),
            last: e.sets.first().cloned(),
        }))
        .chain(done.iter().rev().map(last_done))
        .chain(only_planned.map(|e| OwnExercise {
            name: e.dto.name.clone(),
            last: e.template_set.clone(),
        }))
    {
        let place = *places.entry(fold_key(&exercise.name)).or_insert(own.len());
        match own.get_mut(place) {
            // Its newest line may have no set that can be read, and an older one have.
            Some(known) => known.last = known.last.take().or(exercise.last),
            None => own.push(exercise),
        }
    }
    (unit, own)
}

/// The exercise `written` names, as a `[[link]]` holds it: of a link the page it leads to, else the
/// text on one line, without the characters that end a link.
pub(crate) fn exercise_name(written: &str) -> String {
    let written = written.trim();
    let name = match written
        .strip_prefix("[[")
        .and_then(|link| link.split_once("]]"))
    {
        Some((link, _)) => link.split('|').next().unwrap_or(link),
        None => written,
    };
    name.split(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '[' | ']' | '|'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Build the complete `gym.summary` snapshot from daily notes (`#trening` / `#workout`, `#waga` /
/// `#weight`) and workout plans (`#plan-treningowy` / `#workout-plan`).
pub fn build_gym_summary(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &GymSummaryParams,
    today: Date,
    language: UiLanguage,
) -> GymSummaryResult {
    let settings = gym_settings(vault);
    let unit = params.unit.unwrap_or(settings.unit);
    let weeks = params.weeks.unwrap_or(6).clamp(1, 26);
    let today_iso = iso_date(today);
    let mut catalog = builtin_catalog(language);

    // 1. Collect all body weigh-ins from daily notes (chronological) and compute Hacker's Diet trend.
    let weigh_ins = collect_weigh_ins(vault, index, settings.unit, unit);

    // 2. Collect muscle mapping from catalog + vault exercise pages (`miesnie::` / `muscles::`).
    let muscle_map = collect_exercise_muscles(vault, index, &catalog);

    // 3. Collect all workouts across daily notes (resolving plan rest times lazily via the index).
    let all_workouts = collect_workouts(
        vault,
        index,
        settings.unit,
        unit,
        settings.rest_seconds,
        &weigh_ins,
        &muscle_map,
    );

    let mut today_workouts: Vec<GymWorkoutDto> = all_workouts
        .iter()
        .filter(|w| w.date == today_iso)
        .cloned()
        .collect();

    let mut recent_workouts: Vec<GymWorkoutDto> = all_workouts.clone();
    recent_workouts.sort_by(|a, b| b.date.cmp(&a.date));
    recent_workouts.truncate(16);

    // 5. Exercise progression & PRs (Epley 1RM for 1..=12 reps).
    let progress = compute_exercise_progress(&all_workouts);

    // 6. Workout plans (`#plan-treningowy` / `#workout-plan`) with auto-progressed weights.
    let plans = collect_plans(
        vault,
        index,
        settings.unit,
        unit,
        settings.rest_seconds,
        &all_workouts,
    );

    // 7. Weekly volume per muscle group over the last `weeks` weeks.
    let volume = compute_weekly_volume(&all_workouts, today, weeks);

    // 7. Photos and videos: the catalog's frames and the exercise notes' media.
    let mut exercise_keys: HashSet<String> = catalog.iter().map(|c| fold_key(&c.name)).collect();
    for w in &all_workouts {
        for e in &w.exercises {
            exercise_keys.insert(fold_key(&e.name));
        }
    }
    let exercise_media = collect_exercise_media(index, &exercise_keys);
    let pictures = CatalogPictures::bundled();
    for item in &mut catalog {
        let found = pictures
            .lookup(&item.id)
            .or_else(|| pictures.lookup(&item.name));
        if let Some((id, urls)) = found {
            item.pictures = urls.to_vec();
            if let Some(note) = media_for(&exercise_media, &item.name, Some(id)) {
                item.media = note.media.clone();
            }
        } else if let Some(note) = media_for(&exercise_media, &item.name, None) {
            item.media = note.media.clone();
        }
    }
    for w in today_workouts.iter_mut().chain(recent_workouts.iter_mut()) {
        for e in &mut w.exercises {
            attach_exercise_media(e, pictures, &exercise_media);
        }
    }

    GymSummaryResult {
        today: today_iso,
        unit,
        rest_seconds: settings.rest_seconds,
        today_workouts,
        recent_workouts,
        plans,
        progress,
        volume,
        weigh_ins,
        catalog,
        exercise_media,
    }
}

/// A workout's exercise with its catalog frames and its note's photos and videos.
fn attach_exercise_media(
    entry: &mut GymExerciseEntryDto,
    pictures: &CatalogPictures,
    notes: &[GymExerciseMediaDto],
) {
    let found = pictures.lookup(&entry.name);
    entry.catalog_id = found.map(|(id, _)| id.to_string());
    entry.pictures = found.map(|(_, urls)| urls.to_vec()).unwrap_or_default();
    entry.media = media_for(notes, &entry.name, entry.catalog_id.as_deref())
        .map(|note| note.media.clone())
        .unwrap_or_default();
}

/// Log or append a set for an exercise into the target day's `#trening` / `#workout` block.
pub fn log_gym_set(
    notes: &mut OpenNotes<'_>,
    params: &GymLogSetParams,
    ctx: &PlanningContext,
) -> Result<GymMutationResult, RpcError> {
    let exercise = exercise_name(&params.exercise);
    if exercise.is_empty() {
        return Err(RpcError::invalid_params("Exercise name cannot be empty"));
    }

    let today = ctx.now_local.date();
    let target_day = params
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(parse_iso_date)
        .unwrap_or(today);
    let unit = params
        .unit
        .unwrap_or_else(|| gym_settings(notes.vault).unit);
    let set_spec = format_set_fragment(params, unit, ctx.language);
    let done = params.done.unwrap_or(true);
    let check_mark = if done { "[x]" } else { "[ ]" };
    let ex_key = fold_key(&exercise);
    let day = notes.change_day(target_day, ctx, |path, existing| {
        // Each line with its own terminator: the edit below splices into `existing`, so every other
        // byte of the note stays as it was.
        let lines = split_lines(existing);

        let target = find_workout_target(existing, &lines, path, unit, &ex_key);

        Ok(if let Some(target) = target {
            let mut out = existing.to_owned();
            let set_line = if let Some((ex_idx, entry)) = target.matched {
                let line = lines[ex_idx];
                out.replace_range(
                    line.start..line.start + line.text.len(),
                    &with_set(line.text, &entry, &set_spec, done, ctx.language),
                );
                ex_idx
            } else {
                let child_indent = " ".repeat(target.base_indent + 2);
                let new_line = format!("{child_indent}- {check_mark} [[{exercise}]] {set_spec}");
                let eol = preferred_eol(&lines, target.end_idx - 1).as_str();
                match lines.get(target.end_idx) {
                    Some(next) => out.insert_str(next.start, &format!("{new_line}{eol}")),
                    // The block ends a note without a trailing newline: it stays without one.
                    None => {
                        out.push_str(eol);
                        out.push_str(&new_line);
                    }
                }
                target.end_idx
            };
            (out, set_line)
        } else {
            let tag = workout_tag(ctx.language);
            let default_title = match ctx.language {
                UiLanguage::Pl => "Trening",
                UiLanguage::De => "Training",
                UiLanguage::En => "Workout",
            };
            let title = params
                .workout_title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(default_title);
            let block = format!("- {title} {tag}\n  - {check_mark} [[{exercise}]] {set_spec}");
            let out = append_block(existing, &block);
            let set_line = out.lines().count() - 1;
            (out, set_line)
        })
    })?;

    let summary = build_gym_summary(
        notes.vault,
        notes.index,
        &GymSummaryParams {
            unit: Some(unit),
            weeks: None,
        },
        today,
        ctx.language,
    );

    let rest_seconds = summary
        .today_workouts
        .iter()
        .find(|w| w.page_id == day.path && w.exercises.iter().any(|e| e.line == day.made))
        .map(|w| w.rest_seconds);

    Ok(GymMutationResult {
        ok: true,
        page_id: day.path,
        summary,
        rest_seconds,
    })
}

struct WorkoutTarget {
    end_idx: usize,
    base_indent: usize,
    matched: Option<(usize, GymExerciseEntryDto)>,
}

/// Where a set of `ex_key` goes: into the last workout that has or plans the exercise, the one that
/// is only its line (`- [[Bieg]] 5 km 27:30 #trening`) too; else under the last workout that is no
/// exercise itself; else under an empty `- [[link]] #trening`; else `None`, a new workout. A
/// cancelled workout and what stands in a code block take no set.
fn find_workout_target(
    content: &str,
    lines: &[brulion_text::Line<'_>],
    path: &str,
    unit: GymUnit,
    ex_key: &str,
) -> Option<WorkoutTarget> {
    let read = |idx: usize| {
        parse_exercise_line(
            lines[idx].text,
            idx,
            path,
            unit,
            unit,
            None,
            &HashMap::new(),
        )
    };
    // Sets that stand behind a tag (`- [[Bieg]] #trening 5 km 27:30`) cannot take one more:
    // `with_set` would write it before the tag, into the middle of what is read as one set.
    let takes_set = |idx: usize, entry: &GymExerciseEntryDto| {
        fold_key(&exercise_name(&entry.name)) == ex_key
            && parse_sets_spec(split_sets(lines[idx].text, entry.linked).1, unit, unit)
                == entry.sets
    };
    let code = fenced_lines(content);
    let (mut with_exercise, mut heading, mut link) = (None, None, None);
    let mut end_idx = 0usize;
    while end_idx < lines.len() {
        let header_idx = end_idx;
        let header = lines[header_idx].text;
        end_idx += 1;
        if code.contains(&header_idx) || !is_workout_header_line(header) {
            continue;
        }
        let base_indent = leading_indent(header);
        let mut has_plan = false;
        let mut has_exercises = false;
        let mut matched = None;
        while let Some(child) = lines.get(end_idx).map(|line| line.text)
            && !child.trim().is_empty()
            && leading_indent(child) > base_indent
        {
            if !code.contains(&end_idx) {
                has_plan |= child.trim().to_ascii_lowercase().starts_with("plan::");
                if let Some(entry) = read(end_idx) {
                    has_exercises = true;
                    if takes_set(end_idx, &entry) {
                        matched = Some((end_idx, entry));
                    }
                }
            }
            end_idx += 1;
        }
        if exercise_text(header).is_none() {
            continue; // `- [-] …`
        }
        // The line is an exercise itself while none is under it, as `collect_workouts` reads it; a
        // name alone is not, nor is a plan's (`- Dzień 1 #trening` over `plan:: [[Dzień 1]]`).
        let own = read(header_idx).filter(|own| {
            let has_sets = !own.sets.is_empty();
            match (has_exercises, has_plan) {
                (true, _) => false,
                (false, true) => own.linked && has_sets,
                (false, false) => own.linked || has_sets,
            }
        });
        let place = match own {
            None if matched.is_some() => &mut with_exercise,
            None => &mut heading,
            Some(own) if takes_set(header_idx, &own) => {
                matched = Some((header_idx, own));
                &mut with_exercise
            }
            Some(own) if own.sets.is_empty() => &mut link,
            Some(_) => continue,
        };
        *place = Some(WorkoutTarget {
            end_idx,
            base_indent,
            matched,
        });
    }
    with_exercise.or(heading).or(link)
}

/// The `line` of an exercise up to the end of its name, its sets, and what ends it: the remarks,
/// dates, tags or block id, with the space before them.
fn split_sets(line: &str, linked: bool) -> (&str, &str, &str) {
    let text = exercise_text(line).map_or(line, |(_, text)| text);
    let name_end = match text.find("]]") {
        Some(close) if linked => close + 2,
        _ => unlinked_name_end(text),
    };
    let (name, rest) = line.split_at(line.len() - text.len() + name_end);
    let sets = strip_exercise_trailing_meta(rest);
    let sets_end = match sets {
        "" => 0,
        _ => rest.len() - rest.trim_start().len() + sets.len(),
    };
    (name, sets, &rest[sets_end..])
}

/// `line` of a workout, which `entry` was read from, with one more set. The set goes after the
/// others, before the remarks, dates, tags or block id that end the line. The first set done of an
/// open line makes it history (docs/SYNTAX.md "Gym"), so the sets it planned, which nobody did,
/// become a remark: `- [ ] [[Przysiad]] 80 kg 3×5` → `- [x] [[Przysiad]] 80 kg × 5 (plan: 80 kg 3×5)`.
fn with_set(
    line: &str,
    entry: &GymExerciseEntryDto,
    set: &str,
    done: bool,
    language: UiLanguage,
) -> String {
    let (name, sets, ending) = split_sets(line, entry.linked);
    if done && !entry.done {
        let name = name.replacen("[ ]", "[x]", 1);
        let plan = match (sets, language) {
            ("", _) => String::new(),
            (_, UiLanguage::De) => format!(" (Plan: {sets})"),
            (_, UiLanguage::Pl | UiLanguage::En) => format!(" (plan: {sets})"),
        };
        return format!("{name} {set}{plan}{ending}");
    }
    let before = if sets.is_empty() { " " } else { "; " };
    let end = line.len() - ending.len();
    format!("{}{before}{set}{ending}", &line[..end])
}

/// Start a workout from a `#plan-treningowy` / `#workout-plan` page by appending its exercises
/// with auto-progressed weights into today's journal.
pub fn start_gym_plan(
    notes: &mut OpenNotes<'_>,
    params: &GymStartPlanParams,
    ctx: &PlanningContext,
) -> Result<GymMutationResult, RpcError> {
    let today = ctx.now_local.date();
    let target_day = params
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(parse_iso_date)
        .unwrap_or(today);
    let (vault, index) = (&mut *notes.vault, &mut *notes.index);
    let settings = gym_settings(vault);
    let unit = params.unit.unwrap_or(settings.unit);
    let plan_norm = paths::normalize(params.plan_page_id.trim());

    let weigh_ins = collect_weigh_ins(vault, index, settings.unit, unit);
    let all_workouts = collect_workouts(
        vault,
        index,
        settings.unit,
        unit,
        settings.rest_seconds,
        &weigh_ins,
        &HashMap::new(),
    );
    let plan = collect_plans_internal(
        vault,
        index,
        settings.unit,
        unit,
        settings.rest_seconds,
        &all_workouts,
    )
    .into_iter()
    .find(|p| paths::normalize(&p.dto.page_id) == plan_norm || p.dto.page_id == params.plan_page_id)
    .ok_or_else(|| {
        RpcError::not_found(format!("Workout plan not found: {}", params.plan_page_id))
    })?;

    let mut exercise_lines = Vec::with_capacity(plan.exercises.len());
    for ex in &plan.exercises {
        let spec = if let Some(template) = &ex.template_set {
            format_set_fragment(
                &GymLogSetParams {
                    exercise: ex.dto.name.clone(),
                    weight: template.weight,
                    reps: template.reps,
                    sets_count: Some(ex.dto.target_sets),
                    rpe: None,
                    bodyweight: template.bodyweight,
                    duration_sec: template.duration_sec,
                    distance_km: template.distance_km,
                    unit: Some(unit),
                    done: Some(false),
                    workout_title: None,
                    date: None,
                },
                unit,
                ctx.language,
            )
        } else if let Some(w) = ex.dto.suggested_weight {
            format!(
                "{} {} {}×{}",
                format_num(w, ctx.language),
                unit_label(unit),
                ex.dto.target_sets,
                ex.dto.target_reps
            )
        } else {
            format!("{}×{}", ex.dto.target_sets, ex.dto.target_reps)
        };
        exercise_lines.push(format!("  - [ ] [[{}]] {spec}", ex.dto.name));
    }

    // The link from the page the workout goes to, by the index as it is now.
    let day_file = day_note(vault, target_day).to_open().to_owned();
    let plan_link = index
        .link_target(&plan.dto.page_id, &day_file)
        .unwrap_or_else(|| plan.dto.title.clone());
    let block = [
        format!("- {} {}", plan.dto.title, workout_tag(ctx.language)),
        format!("  plan:: [[{plan_link}]]"),
    ]
    .into_iter()
    .chain(exercise_lines)
    .collect::<Vec<_>>()
    .join("\n");
    let day = notes.change_day(target_day, ctx, |_, existing| {
        Ok((append_block(existing, &block), ()))
    })?;

    let summary = build_gym_summary(
        notes.vault,
        notes.index,
        &GymSummaryParams {
            unit: Some(unit),
            weeks: None,
        },
        today,
        ctx.language,
    );

    Ok(GymMutationResult {
        ok: true,
        page_id: day.path,
        summary,
        rest_seconds: None,
    })
}

/// Toggle `[ ]` / `[x]` on an exercise line inside a workout daily note.
pub fn toggle_gym_exercise(
    notes: &mut OpenNotes<'_>,
    params: &GymToggleExerciseParams,
    ctx: &PlanningContext,
) -> Result<GymMutationResult, RpcError> {
    let path = paths::normalize(params.page_id.trim());
    if !notes.vault.exists(&path) && notes.vault.read_binary(&path).is_none() {
        return Err(RpcError::not_found(format!(
            "Workout note not found: {path}"
        )));
    }

    let today = ctx.now_local.date();
    notes.change_note(&path, |_, content| {
        let target_status = match params.done {
            Some(true) => TaskStatus::Done,
            Some(false) => TaskStatus::Todo,
            None => {
                let is_done = content.lines().nth(params.line).is_some_and(|l| {
                    l.trim_start().starts_with("- [x]") || l.trim_start().starts_with("- [X]")
                });
                if is_done {
                    TaskStatus::Todo
                } else {
                    TaskStatus::Done
                }
            }
        };
        let updated = set_task_status(content, params.line, target_status, today);
        Ok((updated, ()))
    })?;

    let summary = build_gym_summary(
        notes.vault,
        notes.index,
        &GymSummaryParams::default(),
        today,
        ctx.language,
    );

    Ok(GymMutationResult {
        ok: true,
        page_id: path,
        summary,
        rest_seconds: None,
    })
}

/// Append a body weigh-in block (`- 82,5 kg 18 % note #waga` / `#weight`) to the day's journal.
pub fn log_gym_weight(
    notes: &mut OpenNotes<'_>,
    params: &GymLogWeightParams,
    ctx: &PlanningContext,
) -> Result<GymMutationResult, RpcError> {
    if !params.weight.is_finite() || params.weight <= 0.0 || params.weight > 500.0 {
        return Err(RpcError::invalid_params("Weight must be a positive number"));
    }

    let today = ctx.now_local.date();
    let target_day = params
        .date
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(parse_iso_date)
        .unwrap_or(today);
    let unit = params
        .unit
        .unwrap_or_else(|| gym_settings(notes.vault).unit);

    let mut parts = vec![format!(
        "{} {}",
        format_num(params.weight, ctx.language),
        unit_label(unit)
    )];
    if let Some(bf) = params.body_fat_pct
        && bf.is_finite()
        && (1.0..=75.0).contains(&bf)
    {
        parts.push(format!("{}%", format_num(bf, ctx.language)));
    }
    if let Some(note) = params
        .note
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(note.to_string());
    }
    let tag = match ctx.language {
        UiLanguage::Pl => "#waga",
        UiLanguage::En | UiLanguage::De => "#weight",
    };
    let line = format!("- {} {tag}", parts.join(" "));

    let day = notes.change_day(target_day, ctx, |_, existing| {
        Ok((append_block(existing, &line), ()))
    })?;

    let summary = build_gym_summary(
        notes.vault,
        notes.index,
        &GymSummaryParams {
            unit: Some(unit),
            weeks: None,
        },
        today,
        ctx.language,
    );

    Ok(GymMutationResult {
        ok: true,
        page_id: day.path,
        summary,
        rest_seconds: None,
    })
}

// ---- Parsing & analytics helpers ----------------------------------------------------------------

fn workout_tag(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "#trening",
        UiLanguage::En | UiLanguage::De => "#workout",
    }
}

fn unit_label(unit: GymUnit) -> &'static str {
    match unit {
        GymUnit::Kg => "kg",
        GymUnit::Lb => "lb",
    }
}

fn convert_weight(val: f64, from: GymUnit, to: GymUnit) -> f64 {
    match (from, to) {
        (GymUnit::Kg, GymUnit::Kg) | (GymUnit::Lb, GymUnit::Lb) => val,
        (GymUnit::Kg, GymUnit::Lb) => val * LB_PER_KG,
        (GymUnit::Lb, GymUnit::Kg) => val / LB_PER_KG,
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// `v` as the notes have it: two decimals are as fine as small plates (61,25 kg) and measured
/// distances (5,25 km) go.
pub(crate) fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub(crate) fn format_num(v: f64, language: UiLanguage) -> String {
    // (`+ 0.0`: no "-0".)
    let raw = (round2(v) + 0.0).to_string();
    if matches!(language, UiLanguage::Pl | UiLanguage::De) {
        raw.replace('.', ",")
    } else {
        raw
    }
}

/// A set as it is written in the note: `100 kg × 5`, `MC+10 kg × 8`, `45 s`, `5 km 27:30`.
pub(crate) fn format_set_fragment(
    params: &GymLogSetParams,
    unit: GymUnit,
    language: UiLanguage,
) -> String {
    let sets_n = params.sets_count.unwrap_or(1).clamp(1, 50);
    let mut out = if let Some(km) = params.distance_km.filter(|v| v.is_finite() && *v > 0.0) {
        let mut s = format!("{} km", format_num(km, language));
        if let Some(sec) = params.duration_sec.filter(|&v| v > 0) {
            let mins = sec / 60;
            let rem = sec % 60;
            s.push_str(&format!(" {mins}:{rem:02}"));
        }
        s
    } else if let Some(sec) = params.duration_sec.filter(|&v| v > 0) {
        if sets_n > 1 {
            format!("{sets_n}×{sec} s")
        } else {
            format!("{sec} s")
        }
    } else if params.bodyweight {
        let reps = params.reps.unwrap_or(8).max(1);
        let bw = match language {
            UiLanguage::Pl => "MC",
            UiLanguage::En | UiLanguage::De => "BW",
        };
        let load = match params.weight.filter(|v| v.is_finite() && v.abs() > 0.01) {
            Some(delta) if delta > 0.0 => {
                format!("{bw}+{} {}", format_num(delta, language), unit_label(unit))
            }
            Some(delta) => {
                format!("{bw}{} {}", format_num(delta, language), unit_label(unit))
            }
            None => bw.to_string(),
        };
        if sets_n > 1 {
            format!("{load} {sets_n}×{reps}")
        } else {
            format!("{load} × {reps}")
        }
    } else {
        let reps = params.reps.unwrap_or(8).max(1);
        if let Some(w) = params.weight.filter(|v| v.is_finite() && *v > 0.0) {
            if sets_n > 1 {
                format!(
                    "{} {} {sets_n}×{reps}",
                    format_num(w, language),
                    unit_label(unit)
                )
            } else {
                format!("{} {} × {reps}", format_num(w, language), unit_label(unit))
            }
        } else if sets_n > 1 {
            format!("{sets_n}×{reps}")
        } else {
            format!("1×{reps}")
        }
    };

    if let Some(rpe) = params
        .rpe
        .filter(|v| v.is_finite() && (1.0..=10.0).contains(v))
    {
        out.push_str(&format!(" @{}", format_num(rpe, language)));
    }
    out
}

fn leading_indent(line: &str) -> usize {
    let mut n = 0usize;
    for b in line.bytes() {
        match b {
            b' ' => n += 1,
            b'\t' => n += 2,
            _ => break,
        }
    }
    n
}

fn has_tag(line: &str, tag: &str) -> bool {
    line.split_whitespace().any(|tok| {
        tok.trim_end_matches([',', '.', ';', ':', ')', ']'])
            .strip_prefix('#')
            .is_some_and(|t| t.eq_ignore_ascii_case(tag))
    })
}

fn is_workout_header_line(line: &str) -> bool {
    let trimmed = line.trim();
    (trimmed.starts_with("- ") || trimmed.starts_with("* "))
        && (has_tag(trimmed, "trening") || has_tag(trimmed, "workout"))
}

fn is_weigh_in_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() <= 2000 && (has_tag(trimmed, "waga") || has_tag(trimmed, "weight"))
}

fn parse_float(s: &str) -> Option<f64> {
    s.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

fn collect_weigh_ins(
    vault: &mut Vault,
    index: &VaultIndex,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> Vec<GymWeighInDto> {
    let mut journals: Vec<_> = index.journals().iter().cloned().collect();
    journals.sort_by_key(|j| j.date);

    let mut raw_entries: Vec<(Date, String, f64, Option<f64>, String, String)> = Vec::new();
    for j in journals {
        let Some(content) = vault.read_text(&j.path) else {
            continue;
        };
        let mut last_for_day: Option<(f64, Option<f64>, String)> = None;
        for line in content.lines() {
            if !is_weigh_in_line(line) {
                continue;
            }
            if let Some(parsed) = parse_weigh_in_line(line, default_unit, target_unit) {
                last_for_day = Some(parsed);
            }
        }
        if let Some((w, bf, note)) = last_for_day {
            raw_entries.push((j.date, iso_date(j.date), w, bf, note, j.path.to_string()));
        }
    }

    // Hacker's Diet exponential smoothing: alpha = 1 - 0.9^gap_days.
    let mut out = Vec::with_capacity(raw_entries.len());
    let mut prev_trend: Option<(Date, f64)> = None;
    for (date, iso, weight, body_fat_pct, note, page_id) in raw_entries {
        let trend = match prev_trend {
            None => weight,
            Some((prev_date, prev_val)) => {
                let gap = days_to(prev_date, date).max(1) as f64;
                let alpha = 1.0 - 0.9_f64.powf(gap);
                prev_val + alpha * (weight - prev_val)
            }
        };
        prev_trend = Some((date, trend));
        out.push(GymWeighInDto {
            date: iso,
            weight: round1(weight),
            trend: round1(trend),
            body_fat_pct: body_fat_pct.map(round1),
            note,
            page_id,
        });
    }
    out
}

fn parse_weigh_in_line(
    line: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> Option<(f64, Option<f64>, String)> {
    let mut body = line.trim();
    if let Some(rest) = body.strip_prefix("- ").or_else(|| body.strip_prefix("* ")) {
        body = rest.trim();
    }
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let mut weight_val: Option<f64> = None;
    let mut body_fat: Option<f64> = None;
    let mut note_parts: Vec<&str> = Vec::new();

    let mut i = 0usize;
    while i < tokens.len() {
        let tok = tokens[i];
        if tok.starts_with('#') {
            i += 1;
            continue;
        }
        let lower = tok.to_ascii_lowercase();
        // Attached unit e.g. `82,5kg`, `181lb`, `18%`
        if let Some(num_s) = lower.strip_suffix("kg")
            && let Some(v) = parse_float(num_s)
            && v > 0.0
        {
            weight_val = Some(convert_weight(v, GymUnit::Kg, target_unit));
            i += 1;
            continue;
        }
        if let Some(num_s) = lower
            .strip_suffix("lbs")
            .or_else(|| lower.strip_suffix("lb"))
            && let Some(v) = parse_float(num_s)
            && v > 0.0
        {
            weight_val = Some(convert_weight(v, GymUnit::Lb, target_unit));
            i += 1;
            continue;
        }
        if let Some(num_s) = lower.strip_suffix('%')
            && let Some(v) = parse_float(num_s)
            && (1.0..=75.0).contains(&v)
        {
            body_fat = Some(v);
            i += 1;
            continue;
        }
        // Standalone number possibly followed by unit token
        if let Some(v) = parse_float(tok)
            && v > 0.0
        {
            let next_lower = tokens.get(i + 1).map(|s| s.to_ascii_lowercase());
            match next_lower.as_deref() {
                Some("kg") => {
                    weight_val = Some(convert_weight(v, GymUnit::Kg, target_unit));
                    i += 2;
                    continue;
                }
                Some("lb") | Some("lbs") => {
                    weight_val = Some(convert_weight(v, GymUnit::Lb, target_unit));
                    i += 2;
                    continue;
                }
                Some("%") if (1.0..=75.0).contains(&v) => {
                    body_fat = Some(v);
                    i += 2;
                    continue;
                }
                _ if weight_val.is_none() => {
                    weight_val = Some(convert_weight(v, default_unit, target_unit));
                    i += 1;
                    continue;
                }
                _ => {}
            }
        }
        note_parts.push(tok);
        i += 1;
    }

    let weight = weight_val?;
    Some((weight, body_fat, note_parts.join(" ")))
}

fn bodyweight_for_date(weigh_ins: &[GymWeighInDto], date_iso: &str) -> Option<f64> {
    if weigh_ins.is_empty() {
        return None;
    }
    weigh_ins
        .iter()
        .rev()
        .find(|w| w.date.as_str() <= date_iso)
        .or_else(|| weigh_ins.first())
        .map(|w| w.weight)
}

fn collect_exercise_muscles(
    vault: &mut Vault,
    index: &VaultIndex,
    catalog: &[GymCatalogExerciseDto],
) -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for item in catalog {
        let key = fold_key(&item.name);
        map.insert(key, item.primary_muscles.clone());
        map.insert(fold_key(&item.id), item.primary_muscles.clone());
    }
    for stat in vault.markdown_files() {
        let Some(content) = vault.read_text(&stat.path) else {
            continue;
        };
        let mut primary: Vec<String> = Vec::new();
        for line in content.lines().take(24) {
            let trimmed = line.trim();
            let lower = trimmed.to_ascii_lowercase();
            if let Some(rest) = lower
                .strip_prefix("miesnie::")
                .or_else(|| lower.strip_prefix("mięśnie::"))
                .or_else(|| lower.strip_prefix("muscles::"))
            {
                let start = trimmed.len() - rest.len();
                for m in trimmed[start..].split(',') {
                    let clean = m.trim();
                    if !clean.is_empty() {
                        primary.push(clean.to_string());
                    }
                }
            }
        }
        if !primary.is_empty() {
            let title = index
                .note(&stat.path)
                .map(|n| n.title.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| paths::page_title(&stat.path).to_string());
            map.insert(fold_key(&title), primary);
        }
    }
    map
}

fn value_to_rest_raw(val: &brulion_markdown::Value) -> Option<String> {
    match val {
        brulion_markdown::Value::String(s) => Some(s.clone()),
        brulion_markdown::Value::Int(n) => Some(n.to_string()),
        brulion_markdown::Value::Double(d) => Some(d.to_string()),
        _ => None,
    }
}

fn note_rest_seconds(note: &brulion_markdown::ParsedNote, content: &str) -> Option<u32> {
    for map in [&note.properties, &note.frontmatter] {
        for key in ["przerwa", "rest"] {
            if let Some(val) = map.get(key)
                && let Some(raw) = value_to_rest_raw(val)
                && let Some(secs) = parse_rest_seconds(&raw)
            {
                return Some(secs);
            }
        }
    }
    let mut fence: Option<(u8, usize)> = None;
    for raw in content.lines() {
        let trimmed = raw.trim_start();
        if let Some((fc, flen)) = fence {
            let count = trimmed.bytes().take_while(|&b| b == fc).count();
            if count >= flen && trimmed[count..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some(&first) = trimmed.as_bytes().first()
            && matches!(first, b'`' | b'~')
        {
            let count = trimmed.bytes().take_while(|&b| b == first).count();
            if count >= 3 {
                fence = Some((first, count));
                continue;
            }
        }
        if leading_indent(raw) > 0 {
            continue;
        }
        let lower = raw.trim().to_ascii_lowercase();
        if let Some(rest) = lower
            .strip_prefix("przerwa::")
            .or_else(|| lower.strip_prefix("rest::"))
            && let Some(secs) = parse_rest_seconds(rest)
        {
            return Some(secs);
        }
    }
    None
}

/// The rest time of the plan `target` names, resolved as every link of the journal page `from`.
fn plan_rest_seconds(
    vault: &mut Vault,
    index: &VaultIndex,
    target: &str,
    from: &str,
    known: &mut HashMap<String, Option<u32>>,
) -> Option<u32> {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let path = index.resolve_link(trimmed, from)?.to_string();
    if paths::normalize(&path) == paths::normalize(from) {
        return None;
    }
    if let Some(rest) = known.get(&path) {
        return *rest;
    }
    let rest = index.note(&path).and_then(|note| {
        let content = vault.read_text(&path)?;
        note_rest_seconds(note, &content)
    });
    known.insert(path, rest);
    rest
}

#[allow(clippy::too_many_arguments)]
fn collect_workouts(
    vault: &mut Vault,
    index: &VaultIndex,
    default_unit: GymUnit,
    target_unit: GymUnit,
    default_rest_seconds: u32,
    weigh_ins: &[GymWeighInDto],
    muscle_map: &HashMap<String, Vec<String>>,
) -> Vec<GymWorkoutDto> {
    let mut journals: Vec<_> = index.journals().iter().cloned().collect();
    journals.sort_by_key(|j| j.date);

    let mut plan_rests: HashMap<String, Option<u32>> = HashMap::new();
    let mut workouts = Vec::new();
    for j in journals {
        let Some(content) = vault.read_text(&j.path) else {
            continue;
        };
        let date_iso = iso_date(j.date);
        let bw = bodyweight_for_date(weigh_ins, &date_iso);
        let lines: Vec<&str> = content.lines().collect();
        let mut i = 0usize;

        while i < lines.len() {
            let line = lines[i];
            if !is_workout_header_line(line) {
                i += 1;
                continue;
            }
            let base_indent = leading_indent(line);
            let title = clean_workout_title(line);
            let mut plan_name: Option<String> = None;
            let mut explicit_rest_seconds: Option<u32> = None;
            let mut exercises = Vec::new();

            let mut k = i + 1;
            while k < lines.len() {
                let child = lines[k];
                if child.trim().is_empty() {
                    break;
                }
                if leading_indent(child) <= base_indent {
                    break;
                }
                let ct = child.trim();
                let cl = ct.to_ascii_lowercase();
                if let Some(rest) = cl.strip_prefix("plan::") {
                    let raw = ct[ct.len() - rest.len()..].trim();
                    let target = if let Some(at) = raw.find("[[") {
                        raw[at + 2..].split(['|', ']']).next().unwrap_or("")
                    } else {
                        raw
                    }
                    .trim();
                    if !target.is_empty() {
                        plan_name = Some(target.to_string());
                    }
                } else if let Some(rest) = cl
                    .strip_prefix("przerwa::")
                    .or_else(|| cl.strip_prefix("rest::"))
                {
                    if let Some(secs) = parse_rest_seconds(rest) {
                        explicit_rest_seconds = Some(secs);
                    }
                } else if (ct.starts_with("- ") || ct.starts_with("* "))
                    && let Some(entry) = parse_exercise_line(
                        child,
                        k,
                        &j.path,
                        default_unit,
                        target_unit,
                        bw,
                        muscle_map,
                    )
                {
                    exercises.push(entry);
                }
                k += 1;
            }

            // Single-line workout without children (e.g. `- [[Bieg]] 5 km 27:30 #trening`).
            if exercises.is_empty()
                && let Some(entry) =
                    parse_exercise_line(line, i, &j.path, default_unit, target_unit, bw, muscle_map)
            {
                exercises.push(entry);
            }

            let rest_seconds = explicit_rest_seconds
                .or_else(|| {
                    plan_name
                        .as_deref()
                        .and_then(|p| plan_rest_seconds(vault, index, p, &j.path, &mut plan_rests))
                })
                .unwrap_or(default_rest_seconds);

            let total_sets: usize = exercises.iter().map(|e| e.sets.len()).sum();
            let total_volume: f64 = round1(exercises.iter().map(|e| e.volume).sum());
            workouts.push(GymWorkoutDto {
                date: date_iso.clone(),
                page_id: j.path.to_string(),
                title,
                plan_name,
                rest_seconds,
                exercises,
                total_sets,
                total_volume,
            });
            i = k;
        }
    }

    workouts
}

fn clean_workout_title(line: &str) -> String {
    let mut s = line.trim();
    if let Some(rest) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
        s = rest.trim();
    }
    for prefix in ["[x] ", "[X] ", "[ ] ", "[-] "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
        }
    }
    let cleaned: Vec<&str> = s
        .split_whitespace()
        .filter(|tok| {
            !tok.strip_prefix('#').is_some_and(|t| {
                t.eq_ignore_ascii_case("trening") || t.eq_ignore_ascii_case("workout")
            })
        })
        .collect();
    let title = cleaned.join(" ");
    if title.is_empty() {
        "Workout".to_string()
    } else {
        title
    }
}

fn parse_rest_seconds(raw: &str) -> Option<u32> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains(':') {
        let parts: Vec<&str> = lower.split(':').collect();
        let valid_clock = match parts.as_slice() {
            [m, s] => {
                !m.is_empty()
                    && m.bytes().all(|b| b.is_ascii_digit())
                    && s.len() == 2
                    && s.bytes().all(|b| b.is_ascii_digit())
            }
            [h, m, s] => {
                !h.is_empty()
                    && h.bytes().all(|b| b.is_ascii_digit())
                    && m.len() == 2
                    && m.bytes().all(|b| b.is_ascii_digit())
                    && s.len() == 2
                    && s.bytes().all(|b| b.is_ascii_digit())
            }
            _ => false,
        };
        if valid_clock && let Some(secs) = parse_mm_ss(&lower) {
            return (secs > 0).then(|| secs.clamp(1, 86_400));
        }
        return None;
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
        let val = parse_float(&lower[num_start..pos]).filter(|&v| v.is_finite() && v > 0.0)?;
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
    Some(total.round().clamp(1.0, 86_400.0) as u32)
}

fn parse_exercise_line(
    line: &str,
    line_idx: usize,
    page_id: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
    bodyweight: Option<f64>,
    muscle_map: &HashMap<String, Vec<String>>,
) -> Option<GymExerciseEntryDto> {
    if line.len() > 2000 {
        return None;
    }
    let (done, s) = exercise_text(line)?;

    // Strip `#trening` / `#workout` tag if single-line workout.
    let s_owned: String = s
        .split_whitespace()
        .filter(|tok| {
            !tok.strip_prefix('#').is_some_and(|t| {
                t.eq_ignore_ascii_case("trening") || t.eq_ignore_ascii_case("workout")
            })
        })
        .collect::<Vec<_>>()
        .join(" ");
    let s = s_owned.trim();

    let link = s
        .strip_prefix("[[")
        .and_then(|after_open| after_open.split_once("]]"));
    let linked = link.is_some();
    let (name, rest) = match link {
        Some((inner, rest)) => {
            let target = inner.split('|').next().unwrap_or(inner);
            (target.trim().to_string(), rest.trim())
        }
        None => {
            let (name, rest) = s.split_at(unlinked_name_end(s));
            (name.trim().to_string(), rest.trim())
        }
    };

    if name.is_empty() {
        return None;
    }

    let sets = parse_sets_spec(rest, default_unit, target_unit);
    let mut volume = 0.0_f64;
    let mut best_1rm: Option<f64> = None;
    let mut last_weight: Option<f64> = None;
    let mut last_reps: Option<u32> = None;

    for set in &sets {
        let effective_w = if set.bodyweight {
            bodyweight.map(|bw| (bw + set.weight.unwrap_or(0.0)).max(0.0))
        } else {
            set.weight
        };
        if let Some(w) = set.weight {
            last_weight = Some(round2(w));
        }
        if let Some(r) = set.reps {
            last_reps = Some(r);
        }
        if let (Some(w), Some(r)) = (effective_w, set.reps) {
            volume += w * f64::from(r);
            if !set.bodyweight && (1..=12).contains(&r) {
                let epley = if r == 1 {
                    w
                } else {
                    w * (1.0 + f64::from(r) / 30.0)
                };
                best_1rm = Some(best_1rm.map_or(epley, |cur| cur.max(epley)));
            }
        }
    }

    let muscles = muscle_map
        .get(&fold_key(&name))
        .cloned()
        .unwrap_or_else(|| vec!["Other".to_string()]);

    Some(GymExerciseEntryDto {
        id: format!("{page_id}#L{line_idx}"),
        name,
        page_id: page_id.to_string(),
        line: line_idx,
        done,
        linked,
        raw_summary: rest.to_string(),
        sets,
        volume: round1(volume),
        est_1rm: best_1rm.map(round1),
        last_weight,
        last_reps,
        muscles,
        catalog_id: None,
        pictures: Vec::new(),
        media: Vec::new(),
    })
}

/// The text of an exercise's line after its bullet and its box, and whether the exercise is done:
/// `None` when the line is no list item, or a cancelled one.
fn exercise_text(line: &str) -> Option<(bool, &str)> {
    let item = line.trim_start();
    let text = item
        .strip_prefix("- ")
        .or_else(|| item.strip_prefix("* "))?
        .trim_start();
    if let Some(open) = text.strip_prefix("[ ] ") {
        return Some((false, open.trim_start()));
    }
    if text.starts_with("[-] ") {
        return None;
    }
    let ticked = text
        .strip_prefix("[x] ")
        .or_else(|| text.strip_prefix("[X] "));
    Some((true, ticked.unwrap_or(text).trim_start()))
}

/// Where the name of an exercise written without a link ends in its `text`: before the first
/// number, `MC`/`BW`, or `@`.
fn unlinked_name_end(text: &str) -> usize {
    for (idx, _) in text.match_indices(char::is_whitespace) {
        let first = text[idx..].split_whitespace().next().unwrap_or("");
        let fl = first.to_ascii_lowercase();
        if first.chars().next().is_some_and(|c| c.is_ascii_digit())
            || first.starts_with('@')
            || fl == "mc"
            || fl == "bw"
            || fl.starts_with("mc+")
            || fl.starts_with("mc-")
            || fl.starts_with("bw+")
            || fl.starts_with("bw-")
        {
            return idx;
        }
    }
    text.trim_end().len()
}

fn strip_exercise_trailing_meta(spec: &str) -> &str {
    let mut end = spec.len();
    for marker in [
        "✅", "❌", "📅", "⏳", "🛫", "⏰", "🔁", "//", " — ", " (", " ^", " #",
    ] {
        if let Some(pos) = spec.find(marker) {
            end = end.min(pos);
        }
    }
    spec[..end].trim()
}

/// Whether an integer `a` in a new `;` group `a × b` should be read as a weight because a
/// non-bodyweight load `prev_w` is already in force on the line (e.g. `72,5 × 5; 75 × 5`).
fn is_pyramid_weight(prev_w: f64, a: f64, b: f64) -> bool {
    prev_w > 0.0 && (a >= prev_w || (a >= prev_w * 0.5 && a > b && a >= 20.0))
}

fn remainder_has_own_sets(after_load: &str) -> bool {
    let mut s = after_load.trim_start();
    if let Some(rest) = s.strip_prefix('×').or_else(|| rest_strip_ascii_x(s)) {
        s = rest.trim_start();
    }
    let digits_len = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 {
        return false;
    }
    let after_digits = &s[digits_len..];
    if after_digits.starts_with([':', '%', '/', '-', '.']) {
        return false;
    }
    let trimmed = after_digits.trim_start();
    if trimmed.starts_with(|c: char| c.is_ascii_alphabetic()) {
        let word_end = trimmed
            .bytes()
            .take_while(|b| b.is_ascii_alphabetic())
            .count();
        let word = trimmed[..word_end].to_ascii_lowercase();
        if matches!(
            word.as_str(),
            "s" | "sec" | "sek" | "min" | "h" | "m" | "km"
        ) {
            return false;
        }
        return word == "x";
    }
    if trimmed.starts_with('×') {
        return true;
    }
    trimmed.is_empty()
        || trimmed.starts_with([',', ';', '@'])
        || trimmed.as_bytes()[0].is_ascii_digit()
}

fn rest_strip_ascii_x(s: &str) -> Option<&str> {
    let first = *s.as_bytes().first()?;
    matches!(first, b'x' | b'X' | b'*').then(|| &s[1..])
}

fn starts_new_load_group(tail: &str, has_load: bool, max_rep: u32, prev_w: Option<f64>) -> bool {
    let s = tail.trim_start();
    if s.is_empty() {
        return false;
    }
    // `MC` / `BW` (with optional `±N[unit]`) followed by its own sets.
    if let Some(head) = s.get(..2)
        && (head.eq_ignore_ascii_case("mc") || head.eq_ignore_ascii_case("bw"))
    {
        let mut rest = &s[2..];
        let next_ok = rest
            .as_bytes()
            .first()
            .is_none_or(|b| !b.is_ascii_alphabetic());
        if next_ok {
            let rs = rest.trim_start();
            if let Some(after_sign) = rs.strip_prefix('+').or_else(|| rs.strip_prefix('-')) {
                let ns = after_sign.trim_start();
                let num_end = ns
                    .bytes()
                    .take_while(|b| b.is_ascii_digit() || *b == b',' || *b == b'.')
                    .count();
                if num_end > 0 {
                    let after_num = ns[num_end..].trim_start();
                    let u_end = after_num
                        .bytes()
                        .take_while(|b| b.is_ascii_alphabetic())
                        .count();
                    let unit = after_num[..u_end].to_ascii_lowercase();
                    if matches!(unit.as_str(), "kg" | "lb" | "lbs") {
                        rest = &after_num[u_end..];
                    } else if after_sign.len() == ns.len() {
                        rest = &ns[num_end..];
                    }
                }
            }
            return remainder_has_own_sets(rest);
        }
    }
    // Leading number token.
    let num_end = s
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b',' || *b == b'.')
        .count();
    if num_end == 0 {
        return false;
    }
    let raw_num = s[..num_end].trim_end_matches([',', '.']);
    if raw_num.is_empty() {
        return false;
    }
    let Some(val) = parse_nonneg_weight(raw_num) else {
        return false;
    };
    let after_num = &s[raw_num.len()..];
    let after_ws = after_num.trim_start();
    // Explicit weight unit (`kg`/`lb`/`lbs`) followed by its own sets.
    let u_end = after_ws
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    if u_end > 0 {
        let unit = after_ws[..u_end].to_ascii_lowercase();
        if matches!(unit.as_str(), "kg" | "lb" | "lbs") {
            return remainder_has_own_sets(&after_ws[u_end..]);
        }
        return false;
    }
    // Decimal unitless weight followed by `×` or sets (e.g. `82,5 × 8`, `82,5 5×5`).
    if raw_num.contains([',', '.']) && remainder_has_own_sets(after_num) {
        return true;
    }
    // Integer unitless weight followed by `N×M` (e.g. `80 5×5`, `10 3×12, 12 3×12`).
    // When a load is already in force, require `val > max_rep` (so `100 kg 5, 5, 4 3×8` does not
    // split) or `val >= prev_w` (so dumbbell ladders like `10 3×12, 12 3×12` split).
    if after_num.len() != after_ws.len()
        && (!has_load
            || max_rep == 0
            || val > f64::from(max_rep)
            || prev_w.is_some_and(|pw| pw > 0.0 && val >= pw))
    {
        let norm = after_ws.replace(['×', 'X', '*'], "x");
        let toks = split_weight_tokens(&norm);
        if toks.len() >= 3
            && toks[1] == "x"
            && is_pos_int(&toks[0])
            && is_pos_int(toks[2].trim_end_matches(','))
        {
            return true;
        }
    }
    false
}

/// Update `(has_load, max_rep, prev_w)` with a comma-separated chunk of `split_set_groups`.
fn track_group_chunk(
    chunk: &str,
    has_load: &mut bool,
    max_rep: &mut u32,
    prev_w: &mut Option<f64>,
) {
    let norm = chunk.replace(['×', 'X', '*'], "x");
    let toks = split_weight_tokens(&norm);
    for (idx, tok) in toks.iter().enumerate() {
        let lower = tok.to_ascii_lowercase();
        if lower == "mc"
            || lower == "bw"
            || lower.starts_with("mc+")
            || lower.starts_with("mc-")
            || lower.starts_with("bw+")
            || lower.starts_with("bw-")
        {
            *has_load = true;
            *max_rep = 0;
            *prev_w = None;
            continue;
        }
        if let Some(num) = lower
            .strip_suffix("kg")
            .or_else(|| lower.strip_suffix("lbs"))
            .or_else(|| lower.strip_suffix("lb"))
        {
            *has_load = true;
            *max_rep = 0;
            *prev_w = if num.is_empty() {
                idx.checked_sub(1)
                    .and_then(|p| parse_nonneg_weight(toks[p].trim_end_matches(',')))
            } else {
                parse_nonneg_weight(num)
            };
            continue;
        }
        if tok == "x" {
            if idx + 1 < toks.len()
                && let Ok(r) = toks[idx + 1].trim_end_matches(',').parse::<u32>()
            {
                *max_rep = (*max_rep).max(r);
            }
            continue;
        }
        if let Ok(r) = tok.trim_end_matches(',').parse::<u32>() {
            if idx + 1 < toks.len() && toks[idx + 1] == "x" {
                continue;
            }
            if idx + 2 < toks.len() && toks[idx + 2] == "x" {
                // Unitless `<weight> <sets>x<reps>` at the start of a group.
                *has_load = true;
                *max_rep = 0;
                *prev_w = Some(f64::from(r));
                continue;
            }
            *max_rep = (*max_rep).max(r);
        } else if let Some(w) = parse_nonneg_weight(tok.trim_end_matches(','))
            && tok.contains([',', '.'])
        {
            *has_load = true;
            *max_rep = 0;
            *prev_w = Some(w);
        }
    }
}

/// Splits a workout line on `;` and on `, ` before a new load with its own sets
/// (`docs/SYNTAX.md`: "groups at different weights (also `,` before a new weight)").
fn split_set_groups(spec: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for segment in spec.split(';') {
        let seg = segment.trim();
        if seg.is_empty() {
            continue;
        }
        let mut start = 0usize;
        let mut chunk_start = 0usize;
        let mut has_load = false;
        let mut max_rep = 0u32;
        let mut prev_w: Option<f64> = None;
        let bytes = seg.as_bytes();
        for (idx, &b) in bytes.iter().enumerate() {
            if b == b',' && idx + 1 < bytes.len() && bytes[idx + 1].is_ascii_whitespace() {
                track_group_chunk(
                    &seg[chunk_start..idx],
                    &mut has_load,
                    &mut max_rep,
                    &mut prev_w,
                );
                chunk_start = idx + 1;
                if starts_new_load_group(&seg[idx + 1..], has_load, max_rep, prev_w) {
                    let part = seg[start..idx].trim();
                    if !part.is_empty() {
                        out.push(part);
                    }
                    start = idx + 1;
                    has_load = false;
                    max_rep = 0;
                    prev_w = None;
                }
            }
        }
        let tail = seg[start..].trim();
        if !tail.is_empty() {
            out.push(tail);
        }
    }
    out
}

fn is_bw_token(tok: &str) -> bool {
    let tl = tok.trim_end_matches(',').to_ascii_lowercase();
    tl == "mc"
        || tl == "bw"
        || tl.starts_with("mc+")
        || tl.starts_with("mc-")
        || tl.starts_with("bw+")
        || tl.starts_with("bw-")
}

/// Splits a trailing bodyweight marker (`MC`, `BW`, `MC+10`, `MC+10 kg`, `MC +10 kg`) from `tokens`.
fn split_trailing_bw(tokens: &[&str]) -> Option<(String, String)> {
    let len = tokens.len();
    if len == 0 {
        return None;
    }
    let last = tokens[len - 1].trim_end_matches(',');
    let last_low = last.to_ascii_lowercase();
    let is_unit = matches!(last_low.as_str(), "kg" | "lb" | "lbs");
    if is_bw_token(last) {
        let rest = tokens[..len - 1].join(" ");
        return Some((last.to_string(), rest));
    }
    if is_unit && len >= 2 {
        let prev = tokens[len - 2].trim_end_matches(',');
        if is_bw_token(prev) && (prev.contains('+') || prev.contains('-')) {
            let rest = tokens[..len - 2].join(" ");
            return Some((format!("{prev} {last}"), rest));
        }
        if len >= 3
            && (prev.starts_with('+') || prev.starts_with('-'))
            && is_bw_token(tokens[len - 3])
            && !tokens[len - 3].contains('+')
            && !tokens[len - 3].contains('-')
        {
            let bw = tokens[len - 3].trim_end_matches(',');
            let rest = tokens[..len - 3].join(" ");
            return Some((format!("{bw}{prev} {last}"), rest));
        }
    }
    if len >= 2
        && (last.starts_with('+') || last.starts_with('-'))
        && is_bw_token(tokens[len - 2])
        && !tokens[len - 2].contains('+')
        && !tokens[len - 2].contains('-')
    {
        let bw = tokens[len - 2].trim_end_matches(',');
        let rest = tokens[..len - 2].join(" ");
        return Some((format!("{bw}{last}"), rest));
    }
    None
}

/// Extracts only an explicit load (`MC`/`BW` or a number with `kg`/`lb`/`lbs`), leaving unitless
/// numbers untouched so timed (`3×60 s`) and distance (`5 km`) sets never misread their values.
fn extract_explicit_load_and_rest(
    clean: &str,
    tokens: &[&str],
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> (Option<f64>, bool, String) {
    if tokens.first().is_some_and(|t| is_bw_token(t)) {
        let (w, rest) = extract_bw_weight_and_rest(clean, default_unit, target_unit);
        return (w, true, rest);
    }
    if let Some((bw_text, rest)) = split_trailing_bw(tokens) {
        let (w, _) = extract_bw_weight_and_rest(&bw_text, default_unit, target_unit);
        return (w, true, rest);
    }
    for (idx, tok) in tokens.iter().enumerate() {
        let lower = tok.to_ascii_lowercase();
        if let Some(num) = lower.strip_suffix("kg")
            && let Some(v) = parse_float(num)
        {
            let mut rest: Vec<&str> = tokens[..idx].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (
                Some(convert_weight(v, GymUnit::Kg, target_unit)),
                false,
                rest.join(" "),
            );
        }
        if let Some(num) = lower
            .strip_suffix("lbs")
            .or_else(|| lower.strip_suffix("lb"))
            && let Some(v) = parse_float(num)
        {
            let mut rest: Vec<&str> = tokens[..idx].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (
                Some(convert_weight(v, GymUnit::Lb, target_unit)),
                false,
                rest.join(" "),
            );
        }
        if (lower == "kg" || lower == "lb" || lower == "lbs")
            && idx > 0
            && let Some(v) = parse_float(tokens[idx - 1])
        {
            let src = if lower == "kg" {
                GymUnit::Kg
            } else {
                GymUnit::Lb
            };
            let mut rest: Vec<&str> = tokens[..idx - 1].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (
                Some(convert_weight(v, src, target_unit)),
                false,
                rest.join(" "),
            );
        }
    }
    (None, false, clean.to_string())
}

fn parse_sets_spec(spec: &str, default_unit: GymUnit, target_unit: GymUnit) -> Vec<GymSetDto> {
    let spec = strip_exercise_trailing_meta(spec);
    let mut out = Vec::new();
    let mut prev_load: Option<(Option<f64>, bool)> = None;
    let mut counted = false;
    for seg in split_set_groups(spec) {
        let mut rpe: Option<f64> = None;
        let mut clean_tokens: Vec<&str> = Vec::new();
        for tok in seg.split_whitespace() {
            if let Some(r_str) = tok.strip_prefix('@')
                && let Some(v) = parse_float(r_str)
            {
                rpe = Some(v);
                continue;
            }
            if let Some((head, r_str)) = tok.split_once('@')
                && !head.is_empty()
                && let Some(v) = parse_float(r_str)
            {
                rpe = Some(v);
                clean_tokens.push(head);
                continue;
            }
            clean_tokens.push(tok);
        }
        let clean = clean_tokens.join(" ");
        let (exp_w, exp_bw, exp_body) =
            extract_explicit_load_and_rest(&clean, &clean_tokens, default_unit, target_unit);
        let body_lower = exp_body.to_ascii_lowercase();
        let body_tokens: Vec<&str> = exp_body.split_whitespace().collect();

        // Distance (e.g. `5 km 27:30`, `32 kg 40 m`, `MC+10 kg 40 m 0:30`)
        if body_lower.contains(" km")
            || body_lower.ends_with("km")
            || body_lower.ends_with(" m")
            || (body_lower.ends_with('m') && body_tokens.len() <= 2)
        {
            let mut dist_km = None;
            let mut dur = None;
            let mut ti = 0usize;
            while ti < body_tokens.len() {
                let tok = body_tokens[ti];
                let tl = tok.to_ascii_lowercase();
                if tok.contains(':') {
                    dur = parse_mm_ss(tok);
                    ti += 1;
                    continue;
                }
                if let Some(num) = tl.strip_suffix("km")
                    && dist_km.is_none()
                {
                    if num.is_empty() {
                        if ti > 0
                            && let Some(v) = parse_float(body_tokens[ti - 1])
                        {
                            dist_km = Some(v);
                        }
                    } else if let Some(v) = parse_float(num) {
                        dist_km = Some(v);
                    }
                    ti += 1;
                    continue;
                }
                if let Some(num) = tl.strip_suffix('m')
                    && dist_km.is_none()
                {
                    if num.is_empty() {
                        if ti > 0
                            && let Some(v) = parse_float(body_tokens[ti - 1])
                        {
                            dist_km = Some(v / 1000.0);
                        }
                    } else if let Some(v) = parse_float(num) {
                        dist_km = Some(v / 1000.0);
                    }
                    ti += 1;
                    continue;
                }
                ti += 1;
            }
            if let Some(km) = dist_km {
                if exp_w.is_some() || exp_bw {
                    prev_load = Some((exp_w, exp_bw));
                }
                out.push(GymSetDto {
                    weight: exp_w,
                    reps: None,
                    rpe,
                    bodyweight: exp_bw,
                    duration_sec: dur,
                    distance_km: Some(km),
                });
                continue;
            }
        }

        // Timed sets (e.g. `3×60 s`, `MC+10 kg 3×60 s`, `45 s`, `10 min`)
        let timed_suffix = [
            (" min", 60.0_f64),
            (" sek", 1.0),
            (" sec", 1.0),
            (" s", 1.0),
            (" h", 3600.0),
        ]
        .into_iter()
        .find(|(suf, _)| body_lower.ends_with(suf));
        if let Some((suf, scale)) = timed_suffix {
            let without_unit = exp_body[..exp_body.len() - suf.len()].trim();
            let norm_x = without_unit.replace(['×', 'X', '*'], "x");
            if let Some((a, b)) = norm_x.split_once('x')
                && let (Some(sets_n), Some(val)) = (a.trim().parse::<u32>().ok(), parse_float(b))
            {
                let secs = (val * scale).round() as u32;
                if exp_w.is_some() || exp_bw {
                    prev_load = Some((exp_w, exp_bw));
                }
                for _ in 0..sets_n.min(100) {
                    out.push(GymSetDto {
                        weight: exp_w,
                        reps: None,
                        rpe,
                        bodyweight: exp_bw,
                        duration_sec: Some(secs),
                        distance_km: None,
                    });
                }
                continue;
            } else if let Some(val) = parse_float(without_unit) {
                let secs = (val * scale).round() as u32;
                if exp_w.is_some() || exp_bw {
                    prev_load = Some((exp_w, exp_bw));
                }
                out.push(GymSetDto {
                    weight: exp_w,
                    reps: None,
                    rpe,
                    bodyweight: exp_bw,
                    duration_sec: Some(secs),
                    distance_km: None,
                });
                continue;
            }
        }

        // Bodyweight (`MC`, `BW`, `MC+10 kg`, `BW-20 lb`, or trailing `3×8 MC+20` / `3×8, MC`)
        let (has_own_load, weight, is_bw, reps_part) = if exp_bw {
            (true, exp_w, true, exp_body)
        } else if exp_w.is_some() {
            (true, exp_w, false, exp_body)
        } else {
            let (uw, rest) = extract_weight_and_rest(&clean, default_unit, target_unit);
            (uw.is_some(), uw, false, rest)
        };
        if has_own_load {
            prev_load = Some((weight, is_bw));
        }

        let norm_reps = reps_part.replace(['×', 'X', '*'], "x");
        let norm_reps = norm_reps
            .trim()
            .trim_start_matches('x')
            .trim_end_matches('x')
            .trim();

        let counted_before = counted;
        // (A group that is a remark or a single set leaves the load and how its sets were written.)
        counted = norm_reps.contains('x') || (counted && !has_own_load);

        let (eff_weight, eff_is_bw) = if has_own_load {
            (weight, is_bw)
        } else {
            prev_load.unwrap_or((None, false))
        };

        // Single `sets x reps` e.g. `5x5`, or unitless pyramid `<weight> × <reps>` when a weight is already in force.
        let single_toks = split_weight_tokens(norm_reps);
        if !norm_reps.contains(',')
            && let [a, x, b] = single_toks.as_slice()
            && x == "x"
            && let (Ok(sets_n), Ok(r)) = (a.parse::<u32>(), b.parse::<u32>())
            && sets_n > 0
            && r > 0
        {
            if !has_own_load
                && let Some((Some(pw), false)) = prev_load
                && (sets_n >= 10 || !counted_before)
                && is_pyramid_weight(
                    convert_weight(pw, target_unit, default_unit),
                    f64::from(sets_n),
                    f64::from(r),
                )
            {
                counted = false;
                let w = convert_weight(f64::from(sets_n), default_unit, target_unit);
                prev_load = Some((Some(w), false));
                out.push(GymSetDto {
                    weight: Some(w),
                    reps: Some(r),
                    rpe,
                    bodyweight: false,
                    duration_sec: None,
                    distance_km: None,
                });
                continue;
            }
            for _ in 0..sets_n.min(100) {
                out.push(GymSetDto {
                    weight: eff_weight,
                    reps: Some(r),
                    rpe,
                    bodyweight: eff_is_bw,
                    duration_sec: None,
                    distance_km: None,
                });
            }
            continue;
        }

        // Comma- or space-separated reps e.g. `5, 5, 4`, `3×5, 3`, `1 3×5`, or `5, 5, 4 3×8`
        if norm_reps.contains(',') || norm_reps.contains(' ') {
            for part in norm_reps.split(',') {
                // The first word ends the sets of a part (`, przerwa 3 min`), and so does a number
                // with a unit of its own (`, 90 s`, `, 2 RIR`, `, 80 kg`): the rest is a remark.
                let toks = split_weight_tokens(part);
                let mut ti = 0usize;
                while ti < toks.len() {
                    if toks[ti] == "x" {
                        ti += 1;
                        continue;
                    }
                    if ti + 2 < toks.len()
                        && toks[ti + 1] == "x"
                        && let (Ok(count), Ok(r)) =
                            (toks[ti].parse::<u32>(), toks[ti + 2].parse::<u32>())
                    {
                        if is_unit_word(toks.get(ti + 3)) {
                            break;
                        }
                        let count = if r > 0 { count.min(100) } else { 0 };
                        for _ in 0..count {
                            out.push(GymSetDto {
                                weight: eff_weight,
                                reps: Some(r),
                                rpe,
                                bodyweight: eff_is_bw,
                                duration_sec: None,
                                distance_km: None,
                            });
                        }
                        ti += 3;
                        continue;
                    }
                    let Ok(r) = toks[ti].parse::<u32>() else {
                        break;
                    };
                    if is_unit_word(toks.get(ti + 1)) {
                        break;
                    }
                    if r > 0 {
                        out.push(GymSetDto {
                            weight: eff_weight,
                            reps: Some(r),
                            rpe,
                            bodyweight: eff_is_bw,
                            duration_sec: None,
                            distance_km: None,
                        });
                    }
                    ti += 1;
                }
            }
            continue;
        }

        // Single rep count e.g. `10`
        if let Ok(r) = norm_reps.parse::<u32>()
            && r > 0
        {
            out.push(GymSetDto {
                weight: eff_weight,
                reps: Some(r),
                rpe,
                bodyweight: eff_is_bw,
                duration_sec: None,
                distance_km: None,
            });
        }
    }
    out
}

fn parse_mm_ss(tok: &str) -> Option<u32> {
    let parts: Vec<u32> = tok
        .split(':')
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    match parts.as_slice() {
        [m, s] => Some(m * 60 + s),
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        _ => None,
    }
}

fn extract_bw_weight_and_rest(
    clean: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> (Option<f64>, String) {
    let after_bw = clean[2..].trim();
    if let Some(first) = after_bw.chars().next()
        && (first == '+' || first == '-')
    {
        let tokens: Vec<&str> = after_bw.split_whitespace().collect();
        if let Some(first_tok) = tokens.first() {
            let trimmed_tok = first_tok.trim_end_matches(',');
            let lower = trimmed_tok.to_ascii_lowercase();
            if let Some(num) = lower.strip_suffix("kg")
                && let Some(v) = parse_float(num)
            {
                return (
                    Some(convert_weight(v, GymUnit::Kg, target_unit)),
                    tokens[1..].join(" "),
                );
            }
            if let Some(num) = lower
                .strip_suffix("lbs")
                .or_else(|| lower.strip_suffix("lb"))
                && let Some(v) = parse_float(num)
            {
                return (
                    Some(convert_weight(v, GymUnit::Lb, target_unit)),
                    tokens[1..].join(" "),
                );
            }
            if let Some(v) = parse_float(trimmed_tok) {
                if tokens.get(1).is_some_and(|u| u.eq_ignore_ascii_case("kg")) {
                    return (
                        Some(convert_weight(v, GymUnit::Kg, target_unit)),
                        tokens[2..].join(" "),
                    );
                }
                if tokens
                    .get(1)
                    .is_some_and(|u| u.eq_ignore_ascii_case("lb") || u.eq_ignore_ascii_case("lbs"))
                {
                    return (
                        Some(convert_weight(v, GymUnit::Lb, target_unit)),
                        tokens[2..].join(" "),
                    );
                }
                return (
                    Some(convert_weight(v, default_unit, target_unit)),
                    tokens[1..].join(" "),
                );
            }
        }
    }
    (None, after_bw.to_string())
}

fn parse_nonneg_weight(tok: &str) -> Option<f64> {
    let bytes = tok.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return None;
    }
    let mut sep_count = 0usize;
    for (idx, &b) in bytes.iter().enumerate() {
        if b.is_ascii_digit() {
            continue;
        }
        if (b == b'.' || b == b',')
            && sep_count == 0
            && idx > 0
            && idx + 1 < bytes.len()
            && bytes[idx + 1].is_ascii_digit()
        {
            sep_count += 1;
            continue;
        }
        return None;
    }
    parse_float(tok).filter(|&v| v.is_finite() && v >= 0.0)
}

fn is_pos_int(tok: &str) -> bool {
    tok.parse::<u32>().is_ok_and(|v| v > 0)
}

fn is_comma_rep_list(tokens: &[&str]) -> bool {
    let joined = tokens.join(" ");
    let parts: Vec<&str> = joined
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    joined.contains(',') && parts.len() >= 2 && parts.iter().all(|p| is_pos_int(p))
}

/// Tokenizes `clean` normalizing `×`/`X`/`*` into standalone `"x"` tokens.
fn split_weight_tokens(norm: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in norm.split_whitespace() {
        let mut start = 0usize;
        for (idx, ch) in part.char_indices() {
            if ch == 'x' {
                if idx > start {
                    out.push(part[start..idx].to_string());
                }
                out.push("x".to_string());
                start = idx + 1;
            }
        }
        if start < part.len() {
            out.push(part[start..].to_string());
        }
    }
    out
}

/// Whether `token` says what the number before it measures, so that it counts no repetitions.
fn is_unit_word(token: Option<&String>) -> bool {
    token.is_some_and(|t| {
        matches!(
            t.trim_end_matches('.').to_ascii_lowercase().as_str(),
            "s" | "sec"
                | "sek"
                | "min"
                | "h"
                | "m"
                | "km"
                | "kg"
                | "lb"
                | "lbs"
                | "rir"
                | "rpe"
                | "%"
        )
    })
}

/// Extracts an unambiguous load written without `kg`/`lb`/`lbs` (`docs/SYNTAX.md` "Numbers"):
/// - `<weight> [x] <sets> x <reps>` (e.g. `60 5×5`, `72,5 5×5`, `60 × 5×5`)
/// - `<sets> x <reps> [x] <weight>` (e.g. `5×5 60`, `5 × 5 × 60`, `5×5 72,5`)
/// - `<weight> x <rep1>, <rep2>...` (e.g. `60 × 5, 5, 4`, `72,5 × 5,5,4`)
/// - `<decimal_weight> [x] <rep_or_list>` (e.g. `72,5 10`, `72,5 5, 5, 4`)
fn extract_unitless_weight_and_rest(
    clean: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> Option<(f64, String)> {
    let norm = clean.replace(['×', 'X', '*'], "x");
    let owned = split_weight_tokens(&norm);
    let toks: Vec<&str> = owned.iter().map(String::as_str).collect();

    let convert = |w: f64| convert_weight(w, default_unit, target_unit);

    // Pattern A/B (4+ tokens): `<weight> <sets> x <reps>[, <more>]` (e.g. `60 5×5`, `60 5×5, 3`)
    // or `<sets> x <reps> <weight>`.
    if toks.len() >= 4
        && toks[2] == "x"
        && let Some(val) = parse_nonneg_weight(toks[0])
        && is_pos_int(toks[1])
    {
        let r_head = toks[3].split(',').next().unwrap_or("");
        if toks.len() == 4 && is_pos_int(toks[3]) {
            return Some((convert(val), format!("{}x{}", toks[1], toks[3])));
        }
        if is_pos_int(r_head)
            && (toks[3].contains(',') || toks.get(4).is_some_and(|t| t.starts_with(',')))
            && let Some((_, rest)) = clean.split_once(char::is_whitespace)
        {
            return Some((convert(val), rest.trim().to_string()));
        }
    }
    if let [s, "x", r, w] = toks.as_slice()
        && is_pos_int(s)
        && is_pos_int(r)
        && let Some(val) = parse_nonneg_weight(w)
    {
        return Some((convert(val), format!("{s}x{r}")));
    }

    // Pattern A/B (5 tokens): `<a> x <b> x <c>` (e.g. `5 × 5 × 60`, `60 × 5×5`, `60 × 5 × 5`).
    // Prefer attached `s×r` pair, then a decimal operand, then weight-last unless `a > c`.
    if let [a, "x", b, "x", c] = toks.as_slice()
        && is_pos_int(b)
    {
        let a_lead_decimal = a.contains('.') || a.contains(',');
        let c_trail_decimal = c.contains('.') || c.contains(',');
        // Which `x` stands with no space beside it: `5×5 × 60`, `60 × 5×5`.
        let attached: Vec<bool> = norm
            .match_indices('x')
            .map(|(at, _)| {
                !norm[..at].ends_with(char::is_whitespace)
                    && !norm[at + 1..].starts_with(char::is_whitespace)
            })
            .collect();
        let (ab_attached, bc_attached) = (attached[0], attached[1]);

        let a_is_weight = if bc_attached && !ab_attached {
            true
        } else if ab_attached && !bc_attached {
            false
        } else if a_lead_decimal && !c_trail_decimal {
            true
        } else if c_trail_decimal && !a_lead_decimal {
            false
        } else if let (Some(av), Some(cv)) = (parse_nonneg_weight(a), parse_nonneg_weight(c)) {
            av > cv
        } else {
            false
        };

        if a_is_weight
            && let Some(val) = parse_nonneg_weight(a)
            && is_pos_int(c)
        {
            return Some((convert(val), format!("{b}x{c}")));
        }
        if !a_is_weight
            && is_pos_int(a)
            && let Some(val) = parse_nonneg_weight(c)
        {
            return Some((convert(val), format!("{a}x{b}")));
        }
    }

    // Pattern C: `<weight> x <rep1>, <rep2>...` (only when `<weight>` exceeds every rep, and >= 10 for integers)
    if toks.len() >= 3
        && toks[1] == "x"
        && let Some(val) = parse_nonneg_weight(toks[0])
        && (val >= 10.0 || !is_pos_int(toks[0]))
        && is_comma_rep_list(&toks[2..])
        && toks[2..]
            .join(" ")
            .split(',')
            .filter_map(|p| p.trim().parse::<u32>().ok())
            .all(|r| val > f64::from(r))
    {
        return Some((convert(val), toks[2..].join(" ")));
    }

    // Pattern D: `<decimal_weight> [x] <rep_or_list>`
    if toks.len() >= 2
        && (toks[0].contains('.') || toks[0].contains(','))
        && let Some(val) = parse_nonneg_weight(toks[0])
    {
        let tail = if toks[1] == "x" {
            &toks[2..]
        } else {
            &toks[1..]
        };
        // `10,10 8,8` are repetitions in pairs, not 10,1 kg.
        let pairs = toks[1] != "x" && tail[0].matches(',').count() == 1 && !tail[0].ends_with(',');
        if (tail.len() == 1 && is_pos_int(tail[0])) || (!pairs && is_comma_rep_list(tail)) {
            return Some((convert(val), tail.join(" ")));
        }
    }

    None
}

fn extract_weight_and_rest(
    clean: &str,
    default_unit: GymUnit,
    target_unit: GymUnit,
) -> (Option<f64>, String) {
    let tokens: Vec<&str> = clean.split_whitespace().collect();
    for (idx, tok) in tokens.iter().enumerate() {
        let lower = tok.to_ascii_lowercase();
        if let Some(num) = lower.strip_suffix("kg")
            && let Some(v) = parse_float(num)
        {
            let mut rest: Vec<&str> = tokens[..idx].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (
                Some(convert_weight(v, GymUnit::Kg, target_unit)),
                rest.join(" "),
            );
        }
        if let Some(num) = lower
            .strip_suffix("lbs")
            .or_else(|| lower.strip_suffix("lb"))
            && let Some(v) = parse_float(num)
        {
            let mut rest: Vec<&str> = tokens[..idx].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (
                Some(convert_weight(v, GymUnit::Lb, target_unit)),
                rest.join(" "),
            );
        }
        if (lower == "kg" || lower == "lb" || lower == "lbs")
            && idx > 0
            && let Some(v) = parse_float(tokens[idx - 1])
        {
            let src = if lower == "kg" {
                GymUnit::Kg
            } else {
                GymUnit::Lb
            };
            let mut rest: Vec<&str> = tokens[..idx - 1].to_vec();
            rest.extend_from_slice(&tokens[idx + 1..]);
            return (Some(convert_weight(v, src, target_unit)), rest.join(" "));
        }
    }
    if let Some((w, rest)) = extract_unitless_weight_and_rest(clean, default_unit, target_unit) {
        return (Some(w), rest);
    }
    (None, clean.to_string())
}

fn compute_exercise_progress(workouts: &[GymWorkoutDto]) -> Vec<GymExerciseProgressDto> {
    let mut by_key: BTreeMap<String, (String, Vec<GymProgressPointDto>)> = BTreeMap::new();
    for w in workouts {
        for ex in &w.exercises {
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
            let key = fold_key(&ex.name);
            let entry = by_key
                .entry(key)
                .or_insert_with(|| (ex.name.clone(), Vec::new()));
            entry.1.push(GymProgressPointDto {
                date: w.date.clone(),
                top_weight: round1(top_weight),
                est_1rm: round1(est_1rm),
                volume: ex.volume,
                sets: ex.sets.len(),
                summary: ex.raw_summary.clone(),
            });
        }
    }

    let mut out: Vec<GymExerciseProgressDto> = by_key
        .into_values()
        .map(|(name, mut history)| {
            history.sort_by(|a, b| a.date.cmp(&b.date));
            let pr_weight = history.iter().map(|p| p.top_weight).fold(0.0_f64, f64::max);
            let pr_1rm = history.iter().map(|p| p.est_1rm).fold(0.0_f64, f64::max);
            let last_date = history.last().map(|p| p.date.clone()).unwrap_or_default();
            let sessions = history.len();
            GymExerciseProgressDto {
                name,
                pr_weight: round1(pr_weight),
                pr_1rm: round1(pr_1rm),
                sessions,
                last_date,
                history,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.sessions
            .cmp(&a.sessions)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

fn parse_progression_step(raw: &str) -> Option<(f64, Option<GymUnit>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let lower = trimmed
        .strip_prefix('+')
        .unwrap_or(trimmed)
        .trim()
        .to_ascii_lowercase();
    let (num_str, unit) = if let Some(n) = lower.strip_suffix("kg") {
        (n, Some(GymUnit::Kg))
    } else if let Some(n) = lower
        .strip_suffix("lbs")
        .or_else(|| lower.strip_suffix("lb"))
    {
        (n, Some(GymUnit::Lb))
    } else {
        (lower.as_str(), None)
    };
    let val = parse_float(num_str).filter(|&v| v.is_finite() && v >= 0.0)?;
    Some((val, unit))
}

struct PlannedExercise {
    dto: GymPlanExerciseDto,
    /// Full set template from the plan line (with progression applied only to non-bodyweight
    /// strength exercises) so Log set and Start plan preserve time, distance, bodyweight, and
    /// two decimal places without changing `GymPlanExerciseDto`.
    template_set: Option<GymSetDto>,
}

struct CollectedPlan {
    dto: GymPlanDto,
    exercises: Vec<PlannedExercise>,
}

fn collect_plans(
    vault: &mut Vault,
    index: &VaultIndex,
    default_unit: GymUnit,
    target_unit: GymUnit,
    default_rest_seconds: u32,
    workouts: &[GymWorkoutDto],
) -> Vec<GymPlanDto> {
    collect_plans_internal(
        vault,
        index,
        default_unit,
        target_unit,
        default_rest_seconds,
        workouts,
    )
    .into_iter()
    .map(|plan| plan.dto)
    .collect()
}

fn collect_plans_internal(
    vault: &mut Vault,
    index: &VaultIndex,
    default_unit: GymUnit,
    target_unit: GymUnit,
    default_rest_seconds: u32,
    workouts: &[GymWorkoutDto],
) -> Vec<CollectedPlan> {
    let default_step = match target_unit {
        GymUnit::Kg => 2.5,
        GymUnit::Lb => 5.0,
    };

    // Map exercise key -> last completed session (top weight, sets count, min reps achieved).
    let mut last_perf: HashMap<String, (f64, usize, u32)> = HashMap::new();
    for w in workouts {
        for ex in &w.exercises {
            if !ex.done {
                continue;
            }
            let top_w = ex
                .sets
                .iter()
                .filter_map(|s| if s.bodyweight { None } else { s.weight })
                .fold(0.0_f64, f64::max);
            if top_w > 0.0 {
                let min_r = ex.sets.iter().filter_map(|s| s.reps).min().unwrap_or(0);
                last_perf.insert(fold_key(&ex.name), (top_w, ex.sets.len(), min_r));
            }
        }
    }

    let mut plans = Vec::new();
    for stat in vault.markdown_files() {
        let Some(note) = index.note(&stat.path) else {
            continue;
        };
        let is_plan = note.tags.iter().any(|t| is_workout_plan_tag(t));
        if !is_plan {
            continue;
        }
        let Some(content) = vault.read_text(&stat.path) else {
            continue;
        };
        let title = if note.title.is_empty() {
            paths::page_title(&stat.path).to_string()
        } else {
            note.title.clone()
        };

        let rest_seconds = note_rest_seconds(note, &content).unwrap_or(default_rest_seconds);
        let mut exercises: Vec<PlannedExercise> = Vec::new();
        let lines: Vec<&str> = content.lines().collect();
        for (idx, raw) in lines.iter().enumerate() {
            let trimmed = raw.trim();
            if leading_indent(raw) == 0
                && (trimmed.starts_with("- ") || trimmed.starts_with("* "))
                && let Some(parsed) = parse_exercise_line(
                    raw,
                    idx,
                    &stat.path,
                    default_unit,
                    target_unit,
                    None,
                    &HashMap::new(),
                )
            {
                // Look for nested `progresja::` / `progression::` on subsequent indented lines.
                let mut step = default_step;
                let mut j = idx + 1;
                while j < lines.len() && leading_indent(lines[j]) > 0 {
                    let sub = lines[j].trim().to_ascii_lowercase();
                    if let Some(rest) = sub
                        .strip_prefix("progresja::")
                        .or_else(|| sub.strip_prefix("progression::"))
                        && let Some((val, parsed_unit)) = parse_progression_step(rest)
                    {
                        let step_unit = parsed_unit.unwrap_or(default_unit);
                        step = convert_weight(val, step_unit, target_unit);
                    }
                    j += 1;
                }

                let target_sets = u32::try_from(parsed.sets.len()).unwrap_or(3).max(1);
                let target_reps = parsed.last_reps.unwrap_or(8).max(1);
                // The set `target_reps` and the weight are read from: `100 kg 3×5; 30 s` ends with a
                // hold and is a plan of repetitions all the same.
                let counted = parsed.sets.iter().rfind(|s| s.reps.is_some());
                let raw_template = counted.or(parsed.sets.last()).cloned();
                let is_timed_or_distance = raw_template
                    .as_ref()
                    .is_some_and(|s| s.duration_sec.is_some() || s.distance_km.is_some());
                let is_bodyweight = raw_template.as_ref().is_some_and(|s| s.bodyweight);
                let suggested_weight = if is_timed_or_distance || is_bodyweight {
                    None
                } else {
                    match last_perf.get(&fold_key(&parsed.name)) {
                        Some(&(prev_w, prev_sets, prev_min_reps)) => {
                            if prev_sets >= target_sets as usize && prev_min_reps >= target_reps {
                                Some(round2(prev_w + step))
                            } else {
                                Some(round2(prev_w))
                            }
                        }
                        None => parsed.last_weight.map(round2),
                    }
                };
                let template_set = raw_template.map(|mut set| {
                    set.rpe = None;
                    if let Some(w) = set.weight {
                        set.weight = Some(round2(w));
                    }
                    if let Some(d) = set.distance_km {
                        set.distance_km = Some(round2(d));
                    }
                    if !is_timed_or_distance && !is_bodyweight && suggested_weight.is_some() {
                        set.weight = suggested_weight;
                    }
                    set
                });

                exercises.push(PlannedExercise {
                    dto: GymPlanExerciseDto {
                        name: parsed.name,
                        target_sets,
                        target_reps,
                        suggested_weight,
                        progression_step: round2(step),
                    },
                    template_set,
                });
            }
        }

        if !exercises.is_empty() {
            let dto = GymPlanDto {
                page_id: stat.path.clone(),
                title,
                rest_seconds,
                exercises: exercises.iter().map(|ex| ex.dto.clone()).collect(),
            };
            plans.push(CollectedPlan { dto, exercises });
        }
    }

    plans.sort_by_key(|a| a.dto.title.to_lowercase());
    plans
}

fn compute_weekly_volume(
    workouts: &[GymWorkoutDto],
    today: Date,
    weeks: u32,
) -> Vec<GymVolumeRowDto> {
    let weeks_usize = weeks as usize;
    // Anchor Monday of current week.
    let days_since_mon = i64::from(today.weekday().to_monday_zero_offset());
    let this_mon = add_days(today, -days_since_mon).unwrap_or(today);
    let week_starts: Vec<Date> = (0..weeks_usize)
        .rev()
        .map(|w| add_days(this_mon, -(w as i64) * 7).unwrap_or(this_mon))
        .collect();

    let mut matrix: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    for w in workouts {
        let Some(w_date) = parse_iso_date(&w.date) else {
            continue;
        };
        let Some(week_idx) = week_starts.iter().position(|&start| {
            let diff = days_to(start, w_date);
            (0..7).contains(&diff)
        }) else {
            continue;
        };

        for ex in &w.exercises {
            if !ex.done {
                continue;
            }
            let set_count = ex.sets.len() as f64;
            if set_count <= 0.0 {
                continue;
            }
            for muscle in &ex.muscles {
                let row = matrix
                    .entry(muscle.clone())
                    .or_insert_with(|| vec![(0.0, 0.0); weeks_usize]);
                row[week_idx].0 += set_count;
                row[week_idx].1 += ex.volume;
            }
        }
    }

    let mut rows: Vec<GymVolumeRowDto> = matrix
        .into_iter()
        .map(|(muscle, buckets)| {
            let last = buckets.last().copied().unwrap_or((0.0, 0.0));
            let sum_sets: f64 = buckets.iter().map(|b| b.0).sum();
            let sum_vol: f64 = buckets.iter().map(|b| b.1).sum();
            let denom = weeks_usize.max(1) as f64;
            let week_dtos = week_starts
                .iter()
                .zip(buckets.iter())
                .map(|(start, &(sets, vol))| GymMuscleWeekDto {
                    week_label: iso_date(*start)[5..].to_string(),
                    sets: round1(sets),
                    volume: round1(vol),
                })
                .collect();
            GymVolumeRowDto {
                muscle,
                this_week_sets: round1(last.0),
                this_week_volume: round1(last.1),
                avg_weekly_sets: round1(sum_sets / denom),
                avg_weekly_volume: round1(sum_vol / denom),
                weeks: week_dtos,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        b.this_week_volume
            .total_cmp(&a.this_week_volume)
            .then_with(|| a.muscle.cmp(&b.muscle))
    });
    rows
}

/// Curated built-in offline exercise catalog available on all platforms (Desktop, Android, WASM).
fn builtin_catalog(language: UiLanguage) -> Vec<GymCatalogExerciseDto> {
    type CatalogRow<'a> = (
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
    let pl = language == UiLanguage::Pl;
    let de = language == UiLanguage::De;
    let entries: &[CatalogRow<'_>] = &[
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
            |(id, name_pl, name_en, name_de, prim, sec, equip, cat, level)| GymCatalogExerciseDto {
                id: id.to_string(),
                name: if pl {
                    name_pl.to_string()
                } else if de {
                    name_de.to_string()
                } else {
                    name_en.to_string()
                },
                primary_muscles: prim.iter().map(|s| (*s).to_string()).collect(),
                secondary_muscles: sec.iter().map(|s| (*s).to_string()).collect(),
                equipment: equip.to_string(),
                category: cat.to_string(),
                level: level.to_string(),
                instructions: Vec::new(),
                pictures: Vec::new(),
                media: Vec::new(),
            },
        )
        .collect()
}

fn is_workout_plan_tag(tag: &str) -> bool {
    let clean = tag.trim().trim_start_matches('#');
    clean.eq_ignore_ascii_case("plan-treningowy")
        || clean.eq_ignore_ascii_case("plan_treningowy")
        || clean.eq_ignore_ascii_case("workout-plan")
        || clean.eq_ignore_ascii_case("workout-plans")
        || clean.eq_ignore_ascii_case("trainingsplan")
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use brulion_notebook::day_note;
    use brulion_vault::{MemFs, SystemClock, Vault, VaultFs};
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::{
        format_set_fragment, is_workout_plan_tag, log_gym_set, parse_exercise_line, with_set,
    };
    use crate::open_notes::tests::OwnNotes;
    use crate::planning::PlanningContext;
    use crate::protocol::{GymLogSetParams, GymMutationResult, GymUnit, RpcError, UiLanguage};

    /// A notebook whose journal of 2026-12-17 holds `note`, byte for byte.
    struct Day {
        fs: MemFs,
        own: OwnNotes,
        path: String,
    }

    impl Day {
        fn new(note: &[u8]) -> Self {
            let fs = MemFs::new();
            fs.mkdir_p("/vault");
            let mut vault = Vault::new(
                "/vault",
                "test",
                Arc::new(fs.clone()),
                Arc::new(SystemClock),
            );
            assert!(vault.open().is_ok());
            let path = day_note(&mut vault, date(2026, 12, 17))
                .to_open()
                .to_owned();
            assert!(fs.write_file(&format!("/vault/{path}"), note, None));
            Day {
                fs,
                own: OwnNotes::new(vault),
                path,
            }
        }

        fn log(&mut self, exercise: &str, weight: f64) -> Result<GymMutationResult, RpcError> {
            let params = GymLogSetParams {
                exercise: exercise.to_owned(),
                weight: Some(weight),
                reps: Some(5),
                sets_count: None,
                rpe: None,
                bodyweight: false,
                duration_sec: None,
                distance_km: None,
                unit: None,
                done: None,
                workout_title: None,
                date: None,
            };
            let ctx = PlanningContext {
                now_local: date(2026, 12, 17).at(18, 0, 0, 0),
                tz: TimeZone::UTC,
                language: UiLanguage::Pl,
                waiting_agents_count: 0,
            };
            log_gym_set(&mut self.own.notes(), &params, &ctx)
        }

        fn bytes(&self) -> Vec<u8> {
            let mut out = Vec::new();
            let mut file = self
                .fs
                .open_read(&format!("/vault/{}", self.path))
                .expect("journal");
            std::io::Read::read_to_end(&mut file, &mut out).expect("read");
            out
        }

        fn text(&self) -> String {
            String::from_utf8(self.bytes()).expect("UTF-8")
        }
    }

    #[test]
    fn logging_sets_keeps_a_crlf_journal_crlf() {
        let mut day = Day::new(
            "- Trening #trening\r\n  - [ ] [[Przysiad]] 60 kg 5×5\r\n- Zażółć gęślą jaźń  \r\n"
                .as_bytes(),
        );

        day.log("Przysiad", 70.0).expect("first set");
        day.log("Przysiad", 75.0).expect("second set");
        day.log("Martwy ciąg ąćęłńóśźż", 100.0)
            .expect("new exercise");

        assert_eq!(
            day.text(),
            "- Trening #trening\r\n  \
             - [x] [[Przysiad]] 70 kg × 5; 75 kg × 5 (plan: 60 kg 5×5)\r\n  \
             - [x] [[Martwy ciąg ąćęłńóśźż]] 100 kg × 5\r\n\
             - Zażółć gęślą jaźń  \r\n"
        );
    }

    #[test]
    fn logging_sets_adds_no_trailing_newline_to_a_crlf_journal() {
        let mut day = Day::new(
            "- Trening #trening\r\n  - [ ] [[Przysiad]] 60 kg 5×5\r\n- Zażółć gęślą jaźń"
                .as_bytes(),
        );

        day.log("Przysiad", 70.0).expect("existing exercise");
        day.log("Wiosłowanie", 40.0).expect("new exercise");

        assert_eq!(
            day.text(),
            "- Trening #trening\r\n  \
             - [x] [[Przysiad]] 70 kg × 5 (plan: 60 kg 5×5)\r\n  \
             - [x] [[Wiosłowanie]] 40 kg × 5\r\n\
             - Zażółć gęślą jaźń"
        );
    }

    #[test]
    fn logging_a_set_at_the_end_of_a_journal_without_a_trailing_newline() {
        let mut day =
            Day::new("- Zażółć\r\n- Trening #trening\r\n  - [ ] [[Przysiad]] 60 kg 5×5".as_bytes());

        day.log("Przysiad", 70.0).expect("existing exercise");
        day.log("Wiosłowanie", 40.0).expect("new exercise");

        assert_eq!(
            day.text(),
            "- Zażółć\r\n- Trening #trening\r\n  \
             - [x] [[Przysiad]] 70 kg × 5 (plan: 60 kg 5×5)\r\n  \
             - [x] [[Wiosłowanie]] 40 kg × 5"
        );
    }

    /// The one exercise of a workout with `line`, after a set of 70 kg is logged to it: its line,
    /// and how many sets the Gym reads there.
    fn after_a_set(exercise: &str, line: &str) -> (String, usize) {
        let mut day = Day::new(format!("- Trening #trening\n  {line}\n- Żółw\n").as_bytes());
        let logged = day.log(exercise, 70.0).expect(line);
        let [workout] = logged.summary.today_workouts.as_slice() else {
            panic!("{line}: {:?}", logged.summary.today_workouts);
        };
        let [entry] = workout.exercises.as_slice() else {
            panic!("{line}: {:?}", workout.exercises);
        };
        assert!(entry.done, "{line}");
        let text = day.text();
        let written = text
            .strip_prefix("- Trening #trening\n  ")
            .and_then(|rest| rest.strip_suffix("\n- Żółw\n"))
            .unwrap_or_else(|| panic!("{line}: {text}"));
        (written.to_owned(), entry.sets.len())
    }

    #[test]
    fn a_set_is_written_after_the_others_and_before_what_ends_the_line() {
        for (line, written, sets) in [
            // As the Gym view's tick leaves it, with a link to the block.
            (
                "- [x] [[Przysiad]] 60 kg 3×5 ✅ 2026-12-17 ^ab12cd",
                "- [x] [[Przysiad]] 60 kg 3×5; 70 kg × 5 ✅ 2026-12-17 ^ab12cd",
                4,
            ),
            (
                "* [X] [[przysiad|Siady]]  60 kg × 5  (lekko) #nogi  ",
                "* [X] [[przysiad|Siady]]  60 kg × 5; 70 kg × 5  (lekko) #nogi  ",
                2,
            ),
            (
                "- Przysiad 60 kg 2x5 — późno",
                "- Przysiad 60 kg 2x5; 70 kg × 5 — późno",
                3,
            ),
            (
                "- [[Przysiad]] (boli kolano)",
                "- [[Przysiad]] 70 kg × 5 (boli kolano)",
                1,
            ),
            // The first set done of a planned exercise: the planned ones were not.
            (
                "- [ ] [[Przysiad]] 60 kg 3×5",
                "- [x] [[Przysiad]] 70 kg × 5 (plan: 60 kg 3×5)",
                1,
            ),
            (
                "* [ ] Przysiad 60 kg × 10; 80 kg × 5, 5 (wolno) ^ab12cd",
                "* [x] Przysiad 70 kg × 5 (plan: 60 kg × 10; 80 kg × 5, 5) (wolno) ^ab12cd",
                1,
            ),
            ("- [ ] [[Przysiad]]", "- [x] [[Przysiad]] 70 kg × 5", 1),
        ] {
            assert_eq!(
                after_a_set("Przysiad", line),
                (written.to_owned(), sets),
                "{line}"
            );
        }
        // The next one joins the first, and the plan stays a remark.
        assert_eq!(
            after_a_set("Przysiad", "- [x] [[Przysiad]] 70 kg × 5 (plan: 60 kg 3×5)"),
            (
                "- [x] [[Przysiad]] 70 kg × 5; 70 kg × 5 (plan: 60 kg 3×5)".to_owned(),
                2
            )
        );
        let line = "- [ ] [[Kniebeuge]] 80 kg 3×5";
        let entry =
            parse_exercise_line(line, 0, "", GymUnit::Kg, GymUnit::Kg, None, &HashMap::new())
                .unwrap();
        assert_eq!(
            with_set(line, &entry, "80 kg × 5", true, UiLanguage::De),
            "- [x] [[Kniebeuge]] 80 kg × 5 (Plan: 80 kg 3×5)"
        );
        // A name that starts with a number is no set.
        assert_eq!(
            after_a_set("5 kroków", "- [ ] 5 kroków").0,
            "- [x] 5 kroków 70 kg × 5"
        );
    }

    #[test]
    fn an_exercise_gets_a_name_that_a_link_can_hold() {
        for (typed, written) in [
            ("[[Przysiad]]", "[[Przysiad]]"),
            (" [[Przysiad|Siady]] ", "[[Przysiad]]"),
            ("[[Przysiad]] 100 kg 3×5", "[[Przysiad]]"),
            ("Żuraw [z gumą]", "[[Żuraw z gumą]]"),
            ("Żuraw|wolno]]", "[[Żuraw wolno]]"),
            ("Martwy\n  - [x] ciąg", "[[Martwy - x ciąg]]"),
        ] {
            let mut day = Day::new("".as_bytes());
            let logged = day.log(typed, 60.0).expect(typed);
            assert_eq!(
                day.text(),
                format!("- Trening #trening\n  - [x] {written} 60 kg × 5\n"),
                "{typed}"
            );
            let name = written.trim_matches(['[', ']']);
            assert_eq!(logged.summary.today_workouts[0].exercises[0].name, name);
            // Named the same way again, it is the same exercise.
            day.log(typed, 65.0).expect(typed);
            assert_eq!(
                day.text(),
                format!("- Trening #trening\n  - [x] {written} 60 kg × 5; 65 kg × 5\n"),
                "{typed}"
            );
        }
        for nothing in ["", "  ", "[[]]", "[[ |Siady]]", "|"] {
            let mut day = Day::new("- Żółw\n".as_bytes());
            assert!(day.log(nothing, 60.0).is_err(), "{nothing:?}");
            assert_eq!(day.text(), "- Żółw\n");
        }
    }

    #[test]
    fn a_set_keeps_the_two_decimals_of_its_numbers() {
        let written = |set: GymLogSetParams, language| {
            format_set_fragment(&set, GymUnit::Kg, language).to_owned()
        };
        let weight = |weight: f64| GymLogSetParams {
            weight: Some(weight),
            reps: Some(5),
            ..GymLogSetParams::default()
        };
        assert_eq!(written(weight(61.25), UiLanguage::Pl), "61,25 kg × 5");
        assert_eq!(written(weight(61.25), UiLanguage::En), "61.25 kg × 5");
        assert_eq!(written(weight(82.5), UiLanguage::De), "82,5 kg × 5");
        assert_eq!(written(weight(100.0), UiLanguage::Pl), "100 kg × 5");
        assert_eq!(
            written(weight(102.058_283), UiLanguage::Pl),
            "102,06 kg × 5"
        );
        let run = GymLogSetParams {
            distance_km: Some(5.25),
            duration_sec: Some(1_650),
            ..GymLogSetParams::default()
        };
        assert_eq!(written(run, UiLanguage::Pl), "5,25 km 27:30");
    }

    #[test]
    fn logging_a_set_starts_a_workout_block_with_crlf() {
        let note = "- Zażółć gęślą jaźń  \r\n\t- wcięcie\r\n";
        let mut day = Day::new(note.as_bytes());

        day.log("Przysiad", 60.0).expect("new block");

        assert_eq!(
            day.text(),
            format!("{note}- Trening #trening\r\n  - [x] [[Przysiad]] 60 kg × 5\r\n")
        );
    }

    #[test]
    fn logging_sets_keeps_the_bom_and_lf_of_a_journal() {
        let mut day = Day::new(
            "\u{feff}- Trening #trening\n  - [ ] [[Przysiad]] 60 kg 5×5\n- Zażółć\n".as_bytes(),
        );

        day.log("Przysiad", 70.0).expect("existing exercise");
        day.log("Wiosłowanie", 40.0).expect("new exercise");

        assert_eq!(
            day.text(),
            "\u{feff}- Trening #trening\n  \
             - [x] [[Przysiad]] 70 kg × 5 (plan: 60 kg 5×5)\n  \
             - [x] [[Wiosłowanie]] 40 kg × 5\n\
             - Zażółć\n"
        );
    }

    #[test]
    fn logging_a_set_refuses_a_journal_that_is_not_utf8() {
        // "- Zażółć" in Windows-1250.
        let note: &[u8] = b"- Trening #trening\r\n- Za\xBF\xF3\xB3\xE6\r\n";
        let mut day = Day::new(note);

        let result = day.log("Przysiad", 60.0);

        assert_eq!(day.bytes(), note);
        let error = result.expect_err("a note that is not UTF-8 is refused");
        assert!(error.message.contains("not valid UTF-8"), "{error:?}");
    }

    #[test]
    fn recognizes_localized_workout_plan_tags() {
        for tag in [
            "trainingsplan",
            "#trainingsplan",
            "#Trainingsplan",
            "TRAININGSPLAN",
            "workout-plan",
            "#workout-plan",
            "workout-plans",
            "plan-treningowy",
            "#plan-treningowy",
            "plan_treningowy",
        ] {
            assert!(
                is_workout_plan_tag(tag),
                "expected {tag} to match as workout plan tag"
            );
        }

        for other in ["", "#", "trening", "workout", "waga", "plan"] {
            assert!(
                !is_workout_plan_tag(other),
                "expected {other} NOT to match as workout plan tag"
            );
        }
    }

    #[test]
    fn logs_sets_into_matching_or_last_non_single_exercise_workout() {
        let ctx = PlanningContext {
            now_local: date(2026, 12, 17).at(18, 0, 0, 0),
            tz: TimeZone::UTC,
            language: UiLanguage::Pl,
            waiting_agents_count: 0,
        };
        let log_set = |day: &mut Day, params: GymLogSetParams| {
            log_gym_set(&mut day.own.notes(), &params, &ctx)
        };

        // Order A: W1 has Przysiad, W2 has Wyciskanie.
        let mut day_a = Day::new(
            concat!(
                "- Trening A #trening\n",
                "  - [ ] [[Przysiad]] 60 kg 3×5\n",
                "- Trening B #trening\n",
                "  - [ ] [[Wyciskanie]] 50 kg 3×8\n",
            )
            .as_bytes(),
        );
        day_a.log("Przysiad", 65.0).expect("squat into W1");
        day_a.log("Wyciskanie", 55.0).expect("bench into W2");
        day_a.log("Martwy ciąg", 100.0).expect("new into W2");
        assert_eq!(
            day_a.text(),
            concat!(
                "- Trening A #trening\n",
                "  - [x] [[Przysiad]] 65 kg × 5 (plan: 60 kg 3×5)\n",
                "- Trening B #trening\n",
                "  - [x] [[Wyciskanie]] 55 kg × 5 (plan: 50 kg 3×8)\n",
                "  - [x] [[Martwy ciąg]] 100 kg × 5\n",
            )
        );

        // Order B: W1 has Wyciskanie, W2 has Przysiad.
        let mut day_b = Day::new(
            concat!(
                "- Trening B #trening\n",
                "  - [ ] [[Wyciskanie]] 50 kg 3×8\n",
                "- Trening A #trening\n",
                "  - [ ] [[Przysiad]] 60 kg 3×5\n",
            )
            .as_bytes(),
        );
        day_b.log("Przysiad", 65.0).expect("squat into W2");
        day_b.log("Wyciskanie", 55.0).expect("bench into W1");
        day_b.log("Martwy ciąg", 100.0).expect("new into W2");
        assert_eq!(
            day_b.text(),
            concat!(
                "- Trening B #trening\n",
                "  - [x] [[Wyciskanie]] 55 kg × 5 (plan: 50 kg 3×8)\n",
                "- Trening A #trening\n",
                "  - [x] [[Przysiad]] 65 kg × 5 (plan: 60 kg 3×5)\n",
                "  - [x] [[Martwy ciąg]] 100 kg × 5\n",
            )
        );

        // Single-line run before a planned workout: run stays a run, squat updates W2, new goes to W2, run appends to W1.
        let mut run_first = Day::new(
            concat!(
                "- [[Bieg]] 5 km 27:30 #trening\n",
                "- Trening siłowy #trening\n",
                "  - [ ] [[Przysiad]] 60 kg 3×5\n",
            )
            .as_bytes(),
        );
        let after_squat = run_first.log("Przysiad", 60.0).expect("squat into W2");
        assert_eq!(after_squat.summary.today_workouts.len(), 2);
        assert_eq!(
            after_squat.summary.today_workouts[0].exercises[0].name,
            "Bieg"
        );
        assert_eq!(
            after_squat.summary.today_workouts[0].exercises[0].sets[0].distance_km,
            Some(5.0)
        );
        run_first.log("Martwy ciąg", 90.0).expect("new into W2");
        log_set(
            &mut run_first,
            GymLogSetParams {
                exercise: "Bieg".to_owned(),
                distance_km: Some(6.0),
                duration_sec: Some(1_800),
                ..GymLogSetParams::default()
            },
        )
        .expect("run into W1");
        assert_eq!(
            run_first.text(),
            concat!(
                "- [[Bieg]] 5 km 27:30; 6 km 30:00 #trening\n",
                "- Trening siłowy #trening\n",
                "  - [x] [[Przysiad]] 60 kg × 5 (plan: 60 kg 3×5)\n",
                "  - [x] [[Martwy ciąg]] 90 kg × 5\n",
            )
        );

        // Single-line run after a multi-line workout: unrelated exercise skips the run.
        let mut run_last = Day::new(
            concat!(
                "- Trening siłowy #trening\n",
                "  - [ ] [[Przysiad]] 60 kg 3×5\n",
                "- [[Bieg]] 5 km 27:30 #trening\n",
            )
            .as_bytes(),
        );
        run_last.log("Wiosłowanie", 45.0).expect("skip run");
        assert_eq!(
            run_last.text(),
            concat!(
                "- Trening siłowy #trening\n",
                "  - [ ] [[Przysiad]] 60 kg 3×5\n",
                "  - [x] [[Wiosłowanie]] 45 kg × 5\n",
                "- [[Bieg]] 5 km 27:30 #trening\n",
            )
        );

        // Only a single-line run exists: unrelated exercise creates a new workout block.
        let mut only_run = Day::new("- [[Bieg]] 5 km 27:30 #trening\n".as_bytes());
        only_run.log("Przysiad", 60.0).expect("new workout block");
        assert_eq!(
            only_run.text(),
            concat!(
                "- [[Bieg]] 5 km 27:30 #trening\n",
                "- Trening #trening\n",
                "  - [x] [[Przysiad]] 60 kg × 5\n",
            )
        );
    }

    #[test]
    fn a_set_stays_out_of_a_run_a_cancelled_workout_and_a_code_block() {
        let strength = "- Siłownia #trening\n  - [x] [[Wyciskanie]] 50 kg × 8\n";
        let squat = "  - [x] [[Przysiad]] 60 kg × 5\n";
        // Beside each of these the squat goes under the strength workout, on either side of it.
        for other in [
            "- [[Bieg]] 5 km 27:30 #trening\n  tętno:: 150\n",
            "- [[Bieg]] 5 km 27:30 #trening\n  spokojnie, bo późno\n",
            "- [[Bieg]] 5 km 27:30 #trening\n  plan:: [[Półmaraton]]\n",
            "- [-] [[Bieg]] 5 km #trening\n",
            "- [-] Trening B #trening\n",
            "- [-] Trening B #trening\n  - [ ] [[Przysiad]] 60 kg 3×5\n",
            "- [[Bieg]] #trening\n",
            "```md\n- Trening B #trening\n  - [ ] [[Przysiad]] 60 kg 3×5\n```\n",
        ] {
            let mut after = Day::new(format!("{strength}{other}").as_bytes());
            after.log("Przysiad", 60.0).expect("logged");
            assert_eq!(after.text(), format!("{strength}{squat}{other}"));
            let mut before = Day::new(format!("{other}{strength}").as_bytes());
            before.log("Przysiad", 60.0).expect("logged");
            assert_eq!(before.text(), format!("{other}{strength}{squat}"));
        }
        for (note, logged) in [
            // A workout with a name and nothing in it yet, its plan's link too.
            ("- Dzień nóg #trening\n", squat),
            ("- [[Trening A]] #trening\n", squat),
            ("- Dzień 1 #trening\n  plan:: [[Dzień 1]]\n", squat),
            // Code under a workout: no exercise of it, and closed where it ends.
            (
                "- Siłownia #trening\n  ```md\n  - [ ] [[Przysiad]] 60 kg 3×5\n  ```\n",
                squat,
            ),
            (
                "- Rano #trening\n  ```\n  a\n\n  b\n  ```\n- Wieczorem #trening\n",
                squat,
            ),
            // Nothing the squat could go into.
            (
                "- [[Bieg]] 5 km 27:30 #trening\n  tętno:: 150\n",
                "- Trening #trening\n  - [x] [[Przysiad]] 60 kg × 5\n",
            ),
            (
                "- [-] Trening B #trening\n",
                "- Trening #trening\n  - [x] [[Przysiad]] 60 kg × 5\n",
            ),
        ] {
            let mut day = Day::new(note.as_bytes());
            day.log("Przysiad", 60.0).expect("logged");
            assert_eq!(day.text(), format!("{note}{logged}"));
        }
    }

    #[test]
    fn one_more_run_leaves_the_numbers_of_the_first() {
        let ctx = PlanningContext {
            now_local: date(2026, 12, 17).at(18, 0, 0, 0),
            tz: TimeZone::UTC,
            language: UiLanguage::Pl,
            waiting_agents_count: 0,
        };
        let params = GymLogSetParams {
            exercise: "Bieg".to_owned(),
            distance_km: Some(6.0),
            duration_sec: Some(1_800),
            ..GymLogSetParams::default()
        };
        let own = "- Trening #trening\n  - [x] [[Bieg]] 6 km 30:00\n";
        for (note, expected) in [
            (
                "- [[Bieg]] 5 km 27:30 #trening\n  tętno:: 150\n",
                "- [[Bieg]] 5 km 27:30; 6 km 30:00 #trening\n  tętno:: 150\n".to_owned(),
            ),
            (
                "- #trening [[Bieg]] 5 km 27:30\n",
                "- #trening [[Bieg]] 5 km 27:30; 6 km 30:00\n".to_owned(),
            ),
            // Sets behind a tag cannot take one more: the run gets a line of its own.
            (
                "- Siłownia #trening\n  - [x] [[Bieg]] #trening 5 km 27:30\n",
                "- Siłownia #trening\n  - [x] [[Bieg]] #trening 5 km 27:30\n  - [x] [[Bieg]] 6 km 30:00\n"
                    .to_owned(),
            ),
            (
                "- [[Bieg]] #trening 5 km 27:30\n",
                format!("- [[Bieg]] #trening 5 km 27:30\n{own}"),
            ),
            (
                "- [[Bieg]] 5 km #trening 27:30\n",
                format!("- [[Bieg]] 5 km #trening 27:30\n{own}"),
            ),
            (
                "- [[Bieg]] #park 5 km 27:30 #trening\n",
                format!("- [[Bieg]] #park 5 km 27:30 #trening\n{own}"),
            ),
        ] {
            let mut day = Day::new(note.as_bytes());
            let result = log_gym_set(
                &mut day.own.notes(),
                &params,
                &ctx,
            )
            .expect("logged");
            assert_eq!(day.text(), expected);
            let runs: Vec<_> = result
                .summary
                .today_workouts
                .iter()
                .flat_map(|w| &w.exercises)
                .flat_map(|e| &e.sets)
                .map(|s| (s.distance_km, s.duration_sec))
                .collect();
            assert_eq!(
                runs,
                [(Some(5.0), Some(1_650)), (Some(6.0), Some(1_800))],
                "{note}"
            );
        }
    }

    #[test]
    fn a_plan_of_repetitions_that_ends_with_a_hold_keeps_its_weight() {
        let mut day = Day::new(b"");
        let plan = "tags:: plan-treningowy\n\n- [[Martwy ciąg]] 100 kg 3×5; 30 s\n";
        assert!(day.fs.write_file("/vault/Plan.md", plan.as_bytes(), None));
        assert!(day.own.vault.open().is_ok());
        day.own.index.update("Plan.md", plan);
        super::start_gym_plan(
            &mut day.own.notes(),
            &crate::protocol::GymStartPlanParams {
                plan_page_id: "Plan.md".to_owned(),
                date: None,
                unit: None,
            },
            &PlanningContext {
                now_local: date(2026, 12, 17).at(18, 0, 0, 0),
                tz: TimeZone::UTC,
                language: UiLanguage::Pl,
                waiting_agents_count: 0,
            },
        )
        .expect("start plan");
        // (The hold is still counted as one of its sets.)
        assert_eq!(
            day.text(),
            "- Plan #trening\n  plan:: [[Plan]]\n  - [ ] [[Martwy ciąg]] 100 kg 4×5\n"
        );
    }

    #[test]
    fn plans_keep_time_distance_bodyweight_and_two_decimals() {
        let mut day = Day::new("".as_bytes());
        let plan_md = concat!(
            "tags:: plan-treningowy\n\n",
            "- [[Deska]] 3×60 s\n",
            "- [[Bieg]] 5,25 km 27:30\n",
            "- [[Wyciskanie]] 61,25 kg 3×5\n",
            "  progresja:: +0,5 kg\n",
            "- [[Podciąganie]] MC+10 kg 3×8\n",
        );
        assert!(
            day.fs
                .write_file("/vault/Plan.md", plan_md.as_bytes(), None)
        );
        assert!(day.own.vault.open().is_ok());
        day.own.index.update("Plan.md", plan_md);
        let ctx = PlanningContext {
            now_local: date(2026, 12, 17).at(18, 0, 0, 0),
            tz: TimeZone::UTC,
            language: UiLanguage::Pl,
            waiting_agents_count: 0,
        };

        // Log set form offers time for Deska, distance+clock for Bieg, 61.25 kg for Wyciskanie, added weight for Podciąganie.
        let (unit, own) =
            super::own_exercises(&mut day.own.vault, &day.own.index, ctx.now_local.date());
        assert_eq!(unit, GymUnit::Kg);
        for (name, expected_fields, expected_written) in [
            ("Deska", vec![("hold", 60.0)], "60 s"),
            (
                "Bieg",
                vec![("distance", 5.25), ("minutes", 27.0), ("seconds", 30.0)],
                "5,25 km 27:30",
            ),
            (
                "Wyciskanie",
                vec![("weight", 61.25), ("reps", 5.0)],
                "61,25 kg × 5",
            ),
            (
                "Podciąganie",
                vec![("added", 10.0), ("reps", 8.0)],
                "MC+10 kg × 8",
            ),
        ] {
            let chosen = serde_json::json!(name);
            let Ok(crate::gym_set_item::Step::Ask(form)) =
                crate::gym_set_item::next(&own, unit, &[&chosen], UiLanguage::Pl)
            else {
                panic!("{name}: expected form");
            };
            let fields: Vec<(String, f64)> = form["fields"]
                .as_array()
                .expect("fields")
                .iter()
                .map(|f| {
                    (
                        f["key"].as_str().expect("key").to_owned(),
                        f["value"].as_f64().expect("value"),
                    )
                })
                .collect();
            let expected: Vec<(String, f64)> = expected_fields
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v))
                .collect();
            assert_eq!(fields, expected, "{name}");

            let values = serde_json::Value::Object(
                fields
                    .iter()
                    .map(|(k, v)| (k.clone(), serde_json::json!(v)))
                    .collect(),
            );
            let Ok(crate::gym_set_item::Step::Log(set)) =
                crate::gym_set_item::next(&own, unit, &[&chosen, &values], UiLanguage::Pl)
            else {
                panic!("{name}: expected logged set");
            };
            assert_eq!(
                format_set_fragment(&set, unit, UiLanguage::Pl),
                expected_written,
                "{name}"
            );
        }

        // Start plan writes the exact time, distance, 61,25 kg, and MC+10 kg lines.
        let started = super::start_gym_plan(
            &mut day.own.notes(),
            &crate::protocol::GymStartPlanParams {
                plan_page_id: "Plan.md".to_owned(),
                date: None,
                unit: None,
            },
            &ctx,
        )
        .expect("start plan");
        assert_eq!(
            day.text(),
            concat!(
                "- Plan #trening\n",
                "  plan:: [[Plan]]\n",
                "  - [ ] [[Deska]] 3×60 s\n",
                "  - [ ] [[Bieg]] 5,25 km 27:30\n",
                "  - [ ] [[Wyciskanie]] 61,25 kg 3×5\n",
                "  - [ ] [[Podciąganie]] MC+10 kg 3×8\n",
            )
        );
        let bench = started.summary.plans[0]
            .exercises
            .iter()
            .find(|e| e.name == "Wyciskanie")
            .expect("Wyciskanie in plan");
        assert_eq!(bench.suggested_weight, Some(61.25));
        assert_eq!(bench.progression_step, 0.5);
    }
}
