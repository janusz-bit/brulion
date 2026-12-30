//! Flashcards, FSRS fitting, habit tracking and reconciliation, and gym workout RPC handlers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use brulion_dates::iso_date;
use brulion_extensions::blockedit::plain_words;
use brulion_markdown::{
    Block, TaskStatus, find_tags, is_encrypted_note_path, journal_date_from_path, parse_note,
};
use brulion_notebook::dialect_config;
use brulion_text::fold_key;
use brulion_vault::VaultFs;
use jiff::tz::TimeZone;
use serde_json::Value as JsonValue;

use crate::gym::{
    build_gym_summary, log_gym_set, log_gym_weight, start_gym_plan, toggle_gym_exercise,
};
use crate::gym_catalog::search_gym_exercises;
use crate::methods::rpc_method;
use crate::protocol::{
    FlashcardReviewParams, FlashcardsFitParams, FlashcardsSaveOcclusionParams,
    FlashcardsSaveOcclusionResult, FlashcardsSaveSettingsParams, FlashcardsUndoParams,
    FlashcardsUndoResult, GymExercisesParams, GymLogSetParams, GymLogWeightParams,
    GymStartPlanParams, GymSummaryParams, GymToggleExerciseParams, HabitsCreateParams,
    HabitsDeleteParams, HabitsLogParams, HabitsToggleParams, HabitsUpdateParams, PageWriteParams,
    RpcError, ShellEvent, UiLanguage, VaultChangeReason,
};
use crate::store_file::{
    StoreFile, read_store, understand_store, with_newest, write_store, written,
};
use crate::study::{
    HabitOfPage, build_flashcards_due_at, build_flashcards_stats_at, build_habits_summary,
    create_habit, delete_habit, fit_flashcards_fsrs, get_flashcards_settings, log_habit,
    note_with_occlusion_masks, rename_habit_of_page, review_flashcard_with_undo,
    save_flashcards_settings, toggle_habit, undo_flashcard_review_with_overlay, update_habit,
    utc_offset_ms,
};
use crate::workspace_tools::conflict_copies;

use super::*;

/// After a page was renamed to `title`: its habit goes along. The page is renamed all the same when
/// that fails; the habit then stays under its old name.
pub(super) fn rename_habit_with_page(
    fs: &dyn VaultFs,
    open: &mut OpenVault,
    habit: Option<HabitOfPage>,
    title: &str,
    language: UiLanguage,
) {
    let Some(habit) = habit else {
        return;
    };
    let renamed = rename_habit_of_page(fs, &mut open.vault, &open.index, habit, title, language);
    if let Err(e) = renamed {
        log::warn!(
            "the habit of a renamed page keeps its old name: {}",
            e.message
        );
    }
}

pub(super) const HABITS_STORE_FILE: StoreFile = StoreFile {
    rel: ".brulion/habits.json",
    limit: 4 * 1024 * 1024,
};

pub(super) fn read_day_set(val: Option<&JsonValue>) -> std::collections::BTreeSet<String> {
    val.and_then(JsonValue::as_object)
        .into_iter()
        .flat_map(|months| {
            months.iter().flat_map(|(month, days)| {
                days.as_str().into_iter().flat_map(move |s| {
                    s.split_whitespace()
                        .map(move |day| format!("{month}-{day}"))
                })
            })
        })
        .collect()
}

pub(super) fn write_day_set(days: &std::collections::BTreeSet<String>) -> Option<JsonValue> {
    if days.is_empty() {
        return None;
    }
    let mut months: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (month, day) in days.iter().filter_map(|d| d.rsplit_once('-')) {
        months.entry(month.to_string()).or_default().push(day);
    }
    let map: serde_json::Map<String, JsonValue> = months
        .into_iter()
        .map(|(m, ds)| (m, JsonValue::String(ds.join(" "))))
        .collect();
    Some(JsonValue::Object(map))
}

pub(super) fn read_iso_date_array(val: Option<&JsonValue>) -> std::collections::BTreeSet<String> {
    val.and_then(JsonValue::as_array)
        .into_iter()
        .flatten()
        .filter_map(JsonValue::as_str)
        .map(str::to_owned)
        .collect()
}

pub(super) fn write_iso_date_array(days: &std::collections::BTreeSet<String>) -> JsonValue {
    JsonValue::Array(days.iter().cloned().map(JsonValue::String).collect())
}

pub(super) fn day_of_any_note(
    path: &str,
    dialect: &brulion_markdown::VaultConfig,
) -> Option<brulion_dates::Date> {
    if !is_encrypted_note_path(path) {
        return journal_date_from_path(path, dialect);
    }
    let (stem, _) = path.rsplit_once('.')?;
    journal_date_from_path(&format!("{stem}.md"), dialect)
}

pub(super) fn is_habit_check_tag(tag: &str) -> bool {
    matches!(fold_key(tag).as_str(), "nawyk" | "habit")
}

pub(super) fn habit_check_of_block(block: &Block) -> Option<(&str, u8)> {
    let task = block.task.as_ref()?;
    if !block.tags.iter().any(|t| is_habit_check_tag(t))
        || block.properties.contains_key("habit")
        || block.properties.contains_key("nawyk")
    {
        return None;
    }
    let rank = match task.status {
        TaskStatus::Done => 2,
        TaskStatus::Cancelled => 1,
        _ => 0,
    };
    Some((&task.text, rank))
}

pub(super) fn habit_check_identity(text: &str) -> (String, std::collections::BTreeSet<String>) {
    let key = fold_key(&plain_words(text));
    let tags = find_tags(text)
        .iter()
        .filter(|tag| !is_habit_check_tag(&tag.name))
        .map(|tag| fold_key(&tag.name))
        .collect();
    (key, tags)
}

/// Habit IDs explicitly cleared for `day_iso` in `.brulion/habits.json` while their daily note
/// was encrypted (and not re-ticked since).
pub(super) fn cleared_habit_ids_for_day(
    fs: &dyn VaultFs,
    vault_root: &str,
    day_iso: &str,
) -> Vec<String> {
    let Ok(read) = read_store(fs, vault_root, HABITS_STORE_FILE) else {
        return Vec::new();
    };
    let Some(file) = read.json else {
        return Vec::new();
    };
    let Some(habits) = file.get("habits").and_then(JsonValue::as_array) else {
        return Vec::new();
    };
    habits
        .iter()
        .filter_map(|habit| {
            let id = habit.get("id")?.as_str()?;
            let cleared = read_day_set(habit.get("clearedDates"));
            if !cleared.contains(day_iso) {
                return None;
            }
            let completed = read_iso_date_array(habit.get("completedDates"));
            let skipped = read_iso_date_array(habit.get("skippedDates"));
            if completed.contains(day_iso) || skipped.contains(day_iso) {
                return None;
            }
            Some(id.to_owned())
        })
        .collect()
}

/// Reconciles `.brulion/habits.json` and `VaultIndex` after `old_path` was relocated to
/// `new_path`, handling `.mdenc -> .mdenc` daily-note renames without dropping or duplicating days.
pub(super) fn reconcile_habits_after_relocation(
    fs: &dyn VaultFs,
    open: &mut OpenVault,
    old_path: &str,
    new_path: &str,
    enc_plaintext: Option<&str>,
    language: UiLanguage,
) {
    if is_encrypted_note_path(old_path) && is_encrypted_note_path(new_path) {
        let dialect = dialect_config(open.vault.config());
        if let (Some(old_date), Some(new_date)) = (
            day_of_any_note(old_path, &dialect),
            day_of_any_note(new_path, &dialect),
        ) {
            if old_date == new_date {
                open.sync_events();
                return;
            }
            let old_iso = iso_date(old_date);
            let new_iso = iso_date(new_date);
            let other_encrypted_on_old = open.vault.files().into_iter().any(|f| {
                f.path != old_path
                    && is_encrypted_note_path(&f.path)
                    && day_of_any_note(&f.path, &dialect) == Some(old_date)
            });
            if enc_plaintext.is_none() && other_encrypted_on_old {
                open.sync_notes_gone(fs, &[old_path.to_string()]);
                return;
            }
            let mut sibling_checks: Vec<(String, u8)> = Vec::new();
            for journal in open.index.journals().iter() {
                if journal.date == old_date
                    && journal.path.as_ref() != old_path
                    && let Some(note) = open.index.note(&journal.path)
                {
                    for (text, rank) in note.blocks.iter().filter_map(habit_check_of_block) {
                        sibling_checks.push((text.to_string(), rank));
                    }
                }
            }
            for (copy_path, original_path) in conflict_copies(&mut open.vault) {
                if journal_date_from_path(&original_path, &dialect) == Some(old_date)
                    && let Some(text) = open.vault.read_text(&copy_path)
                {
                    let parsed = parse_note(&copy_path, &text, &dialect, &TimeZone::UTC);
                    for (text, rank) in parsed.blocks.iter().filter_map(habit_check_of_block) {
                        sibling_checks.push((text.to_string(), rank));
                    }
                }
            }
            let moved_checks: Option<Vec<(String, u8)>> = enc_plaintext.map(|text| {
                let parsed = parse_note(old_path, text, &dialect, &TimeZone::UTC);
                parsed
                    .blocks
                    .iter()
                    .filter_map(habit_check_of_block)
                    .map(|(t, r)| (t.to_string(), r))
                    .collect()
            });
            let vault_root = open.vault.root_path().to_string();
            let _ = with_newest(|| {
                let read = read_store(fs, &vault_root, HABITS_STORE_FILE)
                    .map_err(|e| e.refusal(language))?;
                let Some(json) = read.json else {
                    return Ok(());
                };
                #[derive(serde::Serialize, serde::Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct RawHabitsFile {
                    #[serde(default)]
                    habits: Vec<JsonValue>,
                    #[serde(default, skip_serializing_if = "Vec::is_empty")]
                    deleted_ids: Vec<JsonValue>,
                }
                let (mut file, kept_file): (RawHabitsFile, _) =
                    understand_store(HABITS_STORE_FILE, &json, &["habits"])
                        .map_err(|e| e.refusal(language))?;
                let mut by_name: HashMap<String, Vec<(usize, std::collections::BTreeSet<String>)>> =
                    HashMap::new();
                for (idx, h) in file.habits.iter().enumerate() {
                    if let Some(name) = h.get("name").and_then(JsonValue::as_str) {
                        let (key, tags) = habit_check_identity(name);
                        by_name.entry(key).or_default().push((idx, tags));
                    }
                }
                let former: HashSet<(String, std::collections::BTreeSet<String>)> = file
                    .deleted_ids
                    .iter()
                    .filter_map(JsonValue::as_str)
                    .filter_map(|entry| entry.strip_prefix("renamed:"))
                    .map(habit_check_identity)
                    .collect();
                let owner_of = |text: &str| -> Option<usize> {
                    let id = habit_check_identity(text);
                    let habits = by_name.get(&id.0)?;
                    habits
                        .iter()
                        .find(|(_, own)| *own == id.1)
                        .or_else(|| habits.first().filter(|_| !former.contains(&id)))
                        .map(|(idx, _)| *idx)
                };
                let mut sibling_by_owner: HashMap<usize, u8> = HashMap::new();
                for (text, rank) in &sibling_checks {
                    if let Some(idx) = owner_of(text) {
                        sibling_by_owner
                            .entry(idx)
                            .and_modify(|prev| *prev = (*prev).max(*rank))
                            .or_insert(*rank);
                    }
                }
                let moved_by_owner: Option<HashMap<usize, u8>> =
                    moved_checks.as_ref().map(|list| {
                        let mut map: HashMap<usize, u8> = HashMap::new();
                        for (text, rank) in list {
                            if let Some(idx) = owner_of(text) {
                                map.entry(idx)
                                    .and_modify(|prev| *prev = (*prev).max(*rank))
                                    .or_insert(*rank);
                            }
                        }
                        map
                    });
                let mut changed = false;
                for (idx, habit_val) in file.habits.iter_mut().enumerate() {
                    let Some(obj) = habit_val.as_object_mut() else {
                        continue;
                    };
                    let mut completed = read_iso_date_array(obj.get("completedDates"));
                    let mut skipped = read_iso_date_array(obj.get("skippedDates"));
                    let mut open_dates = read_day_set(obj.get("openDates"));
                    let mut cleared_dates = read_day_set(obj.get("clearedDates"));
                    let mut journal_dates = read_day_set(obj.get("journalDates"));

                    let had_old_journal = journal_dates.contains(&old_iso);
                    let old_state = if completed.contains(&old_iso) {
                        2
                    } else if skipped.contains(&old_iso) {
                        1
                    } else {
                        0
                    };
                    let sibling_state = sibling_by_owner.get(&idx).copied();
                    let before = (
                        completed.clone(),
                        skipped.clone(),
                        open_dates.clone(),
                        cleared_dates.clone(),
                        journal_dates.clone(),
                    );

                    let apply_state = |day: &str,
                                       state: u8,
                                       completed: &mut std::collections::BTreeSet<String>,
                                       skipped: &mut std::collections::BTreeSet<String>,
                                       open_dates: &mut std::collections::BTreeSet<String>,
                                       cleared_dates: &mut std::collections::BTreeSet<String>,
                                       journal_dates: &mut std::collections::BTreeSet<String>| {
                        let is_done = completed.contains(day);
                        let is_taken = match state {
                            0 => !is_done && !skipped.contains(day),
                            1 => !is_done,
                            _ => true,
                        };
                        if !is_taken {
                            return;
                        }
                        completed.remove(day);
                        skipped.remove(day);
                        open_dates.remove(day);
                        cleared_dates.remove(day);
                        journal_dates.remove(day);
                        match state {
                            2 => {
                                completed.insert(day.to_string());
                                journal_dates.insert(day.to_string());
                            }
                            1 => {
                                skipped.insert(day.to_string());
                                journal_dates.insert(day.to_string());
                            }
                            _ => {
                                open_dates.insert(day.to_string());
                            }
                        }
                    };

                    if let Some(moved_map) = &moved_by_owner {
                        if other_encrypted_on_old {
                            journal_dates.remove(&old_iso);
                            open_dates.remove(&old_iso);
                        } else {
                            if journal_dates.remove(&old_iso) {
                                completed.remove(&old_iso);
                                skipped.remove(&old_iso);
                            }
                            open_dates.remove(&old_iso);
                            if let Some(s) = sibling_state {
                                apply_state(
                                    &old_iso,
                                    s,
                                    &mut completed,
                                    &mut skipped,
                                    &mut open_dates,
                                    &mut cleared_dates,
                                    &mut journal_dates,
                                );
                            }
                        }
                        if let Some(s) = moved_map.get(&idx).copied() {
                            apply_state(
                                &new_iso,
                                s,
                                &mut completed,
                                &mut skipped,
                                &mut open_dates,
                                &mut cleared_dates,
                                &mut journal_dates,
                            );
                        }
                    } else if had_old_journal {
                        journal_dates.remove(&old_iso);
                        completed.remove(&old_iso);
                        skipped.remove(&old_iso);
                        open_dates.remove(&old_iso);
                        if let Some(s) = sibling_state {
                            apply_state(
                                &old_iso,
                                s,
                                &mut completed,
                                &mut skipped,
                                &mut open_dates,
                                &mut cleared_dates,
                                &mut journal_dates,
                            );
                        } else if old_state > 0 {
                            apply_state(
                                &new_iso,
                                old_state,
                                &mut completed,
                                &mut skipped,
                                &mut open_dates,
                                &mut cleared_dates,
                                &mut journal_dates,
                            );
                        }
                    } else {
                        open_dates.remove(&old_iso);
                    }

                    if (
                        completed.clone(),
                        skipped.clone(),
                        open_dates.clone(),
                        cleared_dates.clone(),
                        journal_dates.clone(),
                    ) != before
                    {
                        obj.insert("completedDates".into(), write_iso_date_array(&completed));
                        obj.insert("skippedDates".into(), write_iso_date_array(&skipped));
                        match write_day_set(&open_dates) {
                            Some(v) => {
                                obj.insert("openDates".into(), v);
                            }
                            None => {
                                obj.remove("openDates");
                            }
                        }
                        match write_day_set(&cleared_dates) {
                            Some(v) => {
                                obj.insert("clearedDates".into(), v);
                            }
                            None => {
                                obj.remove("clearedDates");
                            }
                        }
                        match write_day_set(&journal_dates) {
                            Some(v) => {
                                obj.insert("journalDates".into(), v);
                            }
                            None => {
                                obj.remove("journalDates");
                            }
                        }
                        changed = true;
                    }
                }
                if changed {
                    write_store(
                        fs,
                        &vault_root,
                        HABITS_STORE_FILE,
                        Some(&read.mark),
                        &written(&file, &kept_file),
                        language,
                    )?;
                }
                Ok(())
            });
            open.sync_events();
            return;
        }
    }
    open.sync_notes_gone(fs, &[old_path.to_string()]);
}

impl AppShell {
    /// The daily notes a habit's check has changed: their open editors follow, the windows hear.
    pub(super) fn follow_habit_check(&mut self, modified: &[(String, String)]) {
        for (path, text) in modified {
            if let Some(session) = self.sessions.get_mut(path) {
                session.sync_from_source(text);
            }
        }
        if let Some(open) = &self.open
            && !modified.is_empty()
        {
            let vault_path = open.vault.root_path().to_string();
            self.emit(ShellEvent::VaultChanged {
                vault_path,
                reason: VaultChangeReason::Journal,
            });
        }
    }

    pub(super) fn dispatch_study_habits(
        &mut self,
        method: &str,
        params: JsonValue,
    ) -> Result<JsonValue, RpcError> {
        match method {
            "flashcards.due" => {
                let now_local = self.clock.now_local();
                let offset = utc_offset_ms(now_local, self.clock.now_utc_ms());
                let language = self.settings.language;
                let overlays = self.unlocked_flashcard_overlays()?;
                let overlay_refs: Vec<(&str, &str)> = overlays
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .collect();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::FlashcardsDue>(
                    method,
                    build_flashcards_due_at(
                        &mut open.vault,
                        &open.index,
                        now_local,
                        offset,
                        language,
                        &overlay_refs,
                    ),
                )
            }
            "flashcards.review" => {
                let p: FlashcardReviewParams =
                    parse_params::<rpc_method::FlashcardsReview>(method, params)?;
                let now_local = self.clock.now_local();
                let now_utc_ms = self.clock.now_utc_ms();
                let language = self.settings.language;
                let overlays = self.unlocked_flashcard_overlays()?;
                let overlay_refs: Vec<(&str, &str)> = overlays
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .collect();
                let outcome = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let outcome = review_flashcard_with_undo(
                        &mut open.vault,
                        &open.index,
                        &p,
                        now_local,
                        now_utc_ms,
                        language,
                        &overlay_refs,
                    )?;
                    open.sync_events();
                    outcome
                };
                for (enc_path, plaintext) in outcome.unlocked_updates {
                    let _ = self.encrypt_and_write_unlocked_note(&enc_path, &plaintext)?;
                }
                reply::<rpc_method::FlashcardsReview>(method, outcome.result)
            }
            "flashcards.undo" => {
                let p: FlashcardsUndoParams =
                    parse_params::<rpc_method::FlashcardsUndo>(method, params)?;
                let now_local = self.clock.now_local();
                let now_utc_ms = self.clock.now_utc_ms();
                let language = self.settings.language;
                let overlays = self.unlocked_flashcard_overlays()?;
                let overlay_refs: Vec<(&str, &str)> = overlays
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .collect();
                let (outcome, unlocked_updates) = {
                    let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                    let res = undo_flashcard_review_with_overlay(
                        &mut open.vault,
                        &open.index,
                        &p.steps,
                        now_local,
                        now_utc_ms,
                        language,
                        &overlay_refs,
                    )?;
                    open.sync_events();
                    res
                };
                for (enc_path, plaintext) in unlocked_updates {
                    let _ = self.encrypt_and_write_unlocked_note(&enc_path, &plaintext)?;
                }
                reply::<rpc_method::FlashcardsUndo>(
                    method,
                    FlashcardsUndoResult {
                        undone: outcome.undone,
                        steps_undone: outcome.steps_undone,
                    },
                )
            }
            "flashcards.stats" => {
                let now_local = self.clock.now_local();
                let offset = utc_offset_ms(now_local, self.clock.now_utc_ms());
                let language = self.settings.language;
                let overlays = self.unlocked_flashcard_overlays()?;
                let overlay_refs: Vec<(&str, &str)> = overlays
                    .iter()
                    .map(|(p, t)| (p.as_str(), t.as_str()))
                    .collect();
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::FlashcardsStats>(
                    method,
                    build_flashcards_stats_at(
                        &mut open.vault,
                        &open.index,
                        now_local,
                        offset,
                        language,
                        &overlay_refs,
                    ),
                )
            }
            "flashcards.getSettings" => {
                let open = self.require_vault()?;
                reply::<rpc_method::FlashcardsGetSettings>(
                    method,
                    get_flashcards_settings(&open.vault),
                )
            }
            "flashcards.saveSettings" => {
                let p: FlashcardsSaveSettingsParams =
                    parse_params::<rpc_method::FlashcardsSaveSettings>(method, params)?;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::FlashcardsSaveSettings>(
                    method,
                    save_flashcards_settings(&mut open.vault, &p)?,
                )
            }
            "flashcards.fitFsrs" => {
                let p: FlashcardsFitParams =
                    parse_optional_params::<rpc_method::FlashcardsFitFsrs>(method, params)?;
                let language = self.settings.language;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::FlashcardsFitFsrs>(
                    method,
                    fit_flashcards_fsrs(&mut open.vault, &p, language)?,
                )
            }
            "flashcards.saveOcclusion" => {
                let p: FlashcardsSaveOcclusionParams =
                    parse_params::<rpc_method::FlashcardsSaveOcclusion>(method, params)?;
                let norm = normalize_page_id(&p.page_id)?;
                let (current, _) = self.page_text_for_write(&norm)?;
                let next = note_with_occlusion_masks(&current, &p)?;
                let changed = next != current;
                if changed {
                    self.page_write(&PageWriteParams {
                        page_id: norm.clone(),
                        content: next,
                        title: None,
                        base_content: Some(current),
                        vault_path: None,
                    })?;
                }
                reply::<rpc_method::FlashcardsSaveOcclusion>(
                    method,
                    FlashcardsSaveOcclusionResult {
                        page_id: norm,
                        image_line: p.image_line,
                        masks: p.masks.len(),
                        changed,
                    },
                )
            }
            "habits.summary" => {
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HabitsSummary>(
                    method,
                    build_habits_summary(
                        fs.as_ref(),
                        &mut open.vault,
                        &open.index,
                        today,
                        language,
                    ),
                )
            }
            "habits.toggle" => {
                let p: HabitsToggleParams =
                    parse_params::<rpc_method::HabitsToggle>(method, params)?;
                let ctx = self.planning_context();
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let (result, modified) = with_newest(|| {
                    toggle_habit(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &p,
                        ctx.now_local,
                        &ctx.tz,
                        ctx.language,
                    )
                })?;
                self.follow_habit_check(&modified);
                reply::<rpc_method::HabitsToggle>(method, result)
            }
            "habits.create" => {
                let p: HabitsCreateParams =
                    parse_params::<rpc_method::HabitsCreate>(method, params)?;
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let result = with_newest(|| {
                    create_habit(
                        fs.as_ref(),
                        &mut open.vault,
                        &open.index,
                        &p,
                        today,
                        language,
                    )
                })?;
                if p.write_to_markdown {
                    open.sync_events();
                }
                reply::<rpc_method::HabitsCreate>(method, result)
            }
            "habits.update" => {
                let p: HabitsUpdateParams =
                    parse_params::<rpc_method::HabitsUpdate>(method, params)?;
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HabitsUpdate>(
                    method,
                    with_newest(|| {
                        update_habit(
                            fs.as_ref(),
                            &mut open.vault,
                            &open.index,
                            &p,
                            today,
                            language,
                        )
                    })?,
                )
            }
            "habits.delete" => {
                let p: HabitsDeleteParams =
                    parse_params::<rpc_method::HabitsDelete>(method, params)?;
                let language = self.settings.language;
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::HabitsDelete>(
                    method,
                    with_newest(|| {
                        delete_habit(fs.as_ref(), &mut open.vault, &open.index, &p, language)
                    })?,
                )
            }
            "habits.log" => {
                let p: HabitsLogParams = parse_params::<rpc_method::HabitsLog>(method, params)?;
                let ctx = self.planning_context();
                let fs = Arc::clone(&self.fs);
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                let (result, modified) = with_newest(|| {
                    log_habit(
                        fs.as_ref(),
                        &mut open.vault,
                        &mut open.index,
                        &p,
                        ctx.now_local,
                        &ctx.tz,
                        ctx.language,
                    )
                })?;
                self.follow_habit_check(&modified);
                reply::<rpc_method::HabitsLog>(method, result)
            }
            "gym.summary" => {
                let p: GymSummaryParams =
                    parse_optional_params::<rpc_method::GymSummary>(method, params)?;
                let today = self.clock.now_local().date();
                let language = self.settings.language;
                let open = self.open.as_mut().ok_or_else(RpcError::vault_not_open)?;
                reply::<rpc_method::GymSummary>(
                    method,
                    build_gym_summary(&mut open.vault, &open.index, &p, today, language),
                )
            }
            "gym.logSet" => {
                let p: GymLogSetParams = parse_params::<rpc_method::GymLogSet>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = log_gym_set(&mut notes, &p, &ctx)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Journal,
                });
                reply::<rpc_method::GymLogSet>(method, result)
            }
            "gym.startPlan" => {
                let p: GymStartPlanParams =
                    parse_params::<rpc_method::GymStartPlan>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = start_gym_plan(&mut notes, &p, &ctx)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Journal,
                });
                reply::<rpc_method::GymStartPlan>(method, result)
            }
            "gym.toggleExercise" => {
                let p: GymToggleExerciseParams =
                    parse_params::<rpc_method::GymToggleExercise>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = toggle_gym_exercise(&mut notes, &p, &ctx)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Journal,
                });
                reply::<rpc_method::GymToggleExercise>(method, result)
            }
            "gym.logWeight" => {
                let p: GymLogWeightParams =
                    parse_params::<rpc_method::GymLogWeight>(method, params)?;
                let ctx = self.planning_context();
                let mut notes = self.open_notes()?;
                let vault_path = notes.vault.root_path().to_string();
                let result = log_gym_weight(&mut notes, &p, &ctx)?;
                self.emit(ShellEvent::VaultChanged {
                    vault_path,
                    reason: VaultChangeReason::Journal,
                });
                reply::<rpc_method::GymLogWeight>(method, result)
            }
            "gym.exercises" => {
                let p: GymExercisesParams =
                    parse_optional_params::<rpc_method::GymExercises>(method, params)?;
                reply::<rpc_method::GymExercises>(
                    method,
                    search_gym_exercises(&p, self.settings.language),
                )
            }
            _ => Err(RpcError::unknown_method(method)),
        }
    }
}
