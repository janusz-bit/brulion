//! Spaced-repetition flashcards (FSRS-6 via `brulion-fsrsfit` + review log + settings + parameter
//! fitting) and habit tracking persisted in `.brulion/habits.json` over `VaultFs` (plus Markdown
//! `habit::` / `nawyk::` discovery and optional Markdown export).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;

use brulion_dates::{Date, add_days, days_to, iso_date, parse_iso_date};
use brulion_fsrsfit::{
    Memory, Options as FsrsFitOptions, default_weights, fit as fsrs_fit, is_log_path,
    next as fsrs_next,
};
use brulion_index::VaultIndex;
use brulion_markdown::{TaskStatus, find_clozes};
use brulion_notebook::{append_block, notebook_weights, review_log};
use brulion_qtjson::{JsonString, Value as QtJsonValue};
use brulion_text::{fnv1a64_hex, fold_key};
use brulion_util::paths;
use brulion_vault::config::{FlashcardsConfig, normalize_flashcard_tags};
use brulion_vault::{ChangeSource, Vault, VaultFs};
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};

use crate::protocol::{
    FlashcardDayStats, FlashcardForecastDay, FlashcardItem, FlashcardReviewParams,
    FlashcardReviewResult, FlashcardsDueResult, FlashcardsFitParams, FlashcardsFitResult,
    FlashcardsSaveSettingsParams, FlashcardsSettingsDto, FlashcardsStatsResult, HabitEntry,
    HabitKind, HabitLogState, HabitScheduleKind, HabitsCreateParams, HabitsDeleteParams,
    HabitsDeleteResult, HabitsLogParams, HabitsSummaryResult, HabitsToggleParams,
    HabitsToggleResult, HabitsUpdateParams, RpcError, UiLanguage,
};
use crate::workspace_tools::is_any_conflict_copy;

const FLASHCARD_STATE_PREFIX: &str = "shell/flashcards/card/";
const FLASHCARD_REVIEWED_PREFIX: &str = "shell/flashcards/reviewed/";
const FLASHCARD_DAY_GRADES_PREFIX: &str = "shell/flashcards/grades/";
const MAX_HABITS_FILE_READ: u64 = 4 * 1024 * 1024;

// ---- Flashcards (FSRS-6) ------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredCardState {
    stability: f64,
    difficulty: f64,
    interval_days: u32,
    reps: u32,
    due_date: String,
    last_review_date: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDayGrades {
    again: usize,
    hard: usize,
    good: usize,
    easy: usize,
}

#[derive(Debug, Clone)]
struct ExtractedCard {
    id: String,
    deck: String,
    front: String,
    back: String,
    page_id: String,
}

fn compute_interval_previews(
    weights: &brulion_fsrsfit::Weights,
    prev: Option<&StoredCardState>,
    today: Date,
) -> Vec<u32> {
    let (before_mem, elapsed_days) = match prev {
        Some(st) if st.reps > 0 && st.stability > 0.0 => {
            let last_date = parse_iso_date(&st.last_review_date).unwrap_or(today);
            let days = days_to(last_date, today).max(0) as f64;
            (
                Some(Memory {
                    stability: st.stability,
                    difficulty: st.difficulty,
                }),
                days,
            )
        }
        _ => (None, 0.0),
    };

    (1..=4_i32)
        .map(|rating| {
            let next_mem = fsrs_next(weights, before_mem.as_ref(), rating, elapsed_days);
            let raw_days = next_mem.stability.ceil().clamp(1.0, 36_500.0) as u32;
            match rating {
                1 => 1,
                2 => raw_days.max(2),
                3 => raw_days.max(3),
                _ => raw_days.max(6),
            }
        })
        .collect()
}

fn card_state_label(prev: Option<&StoredCardState>) -> &'static str {
    match prev {
        None => "new",
        Some(st) if st.reps == 0 => "new",
        Some(st) if st.interval_days <= 1 => "learning",
        Some(_) => "review",
    }
}

/// Build the `flashcards.due` snapshot by extracting real flashcards from Markdown notes in
/// `vault` (honoring `vault.config().flashcards`) and filtering by each card's FSRS-6 due date.
pub fn build_flashcards_due(
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
) -> FlashcardsDueResult {
    let today_iso = iso_date(today);
    let weights = notebook_weights(&vault.config().flashcards);
    let extracted = extract_vault_flashcards(vault, index);
    let mut due_cards = Vec::new();

    for card in extracted {
        let state = load_card_state(vault, &card.id);
        let is_due = state
            .as_ref()
            .is_none_or(|st| st.due_date.as_str() <= today_iso.as_str());
        if is_due {
            let previews = compute_interval_previews(&weights, state.as_ref(), today);
            let state_name = card_state_label(state.as_ref()).to_string();
            let (interval_days, reps) = state.map_or((0, 0), |st| (st.interval_days, st.reps));
            due_cards.push(FlashcardItem {
                id: card.id,
                deck: card.deck,
                front: card.front,
                back: card.back,
                page_id: card.page_id,
                interval_days,
                reps,
                interval_previews: previews,
                state: Some(state_name),
            });
        }
    }

    let reviewed_today = load_reviewed_today(vault, &today_iso);
    FlashcardsDueResult {
        due_count: due_cards.len(),
        reviewed_today,
        cards: due_cards,
    }
}

/// Record a flashcard review (`flashcards.review`) using real FSRS-6 scheduling via
/// `brulion_fsrsfit::next`, persist updated card state + daily grade counters into `vault.store()`,
/// and append a canonical review-log line to `Flashcards/Reviews YYYY-MM.md` (or
/// `Fiszki/Powtórki YYYY-MM.md` in Polish) so `flashcards.fitFsrs` and `brulion-cli card fit`
/// can train personalized FSRS-6 parameters.
pub fn review_flashcard(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &FlashcardReviewParams,
    now_local: DateTime,
    language: UiLanguage,
) -> Result<FlashcardReviewResult, RpcError> {
    if !(1..=4).contains(&params.rating) {
        return Err(RpcError::invalid_params(format!(
            "Flashcard rating must be between 1 and 4, got {}",
            params.rating
        )));
    }

    let today = now_local.date();
    let extracted = extract_vault_flashcards(vault, index);
    let Some(card) = extracted.iter().find(|c| c.id == params.card_id) else {
        return Err(RpcError::not_found(format!(
            "Flashcard not found: {}",
            params.card_id
        )));
    };

    let today_iso = iso_date(today);
    let prev = load_card_state(vault, &params.card_id);
    let prev_state_label = card_state_label(prev.as_ref());
    let weights = notebook_weights(&vault.config().flashcards);

    let (before_mem, elapsed_days) = match &prev {
        Some(st) if st.reps > 0 && st.stability > 0.0 => {
            let last_date = parse_iso_date(&st.last_review_date).unwrap_or(today);
            let days = days_to(last_date, today).max(0) as f64;
            (
                Some(Memory {
                    stability: st.stability,
                    difficulty: st.difficulty,
                }),
                days,
            )
        }
        _ => (None, 0.0),
    };

    let next_mem = fsrs_next(
        &weights,
        before_mem.as_ref(),
        i32::from(params.rating),
        elapsed_days,
    );
    let raw_days = next_mem.stability.ceil().clamp(1.0, 36_500.0) as u32;
    let next_interval_days = match params.rating {
        1 => 1,
        2 => raw_days.max(2),
        3 => raw_days.max(3),
        _ => raw_days.max(6),
    };

    let due_date = add_days(today, i64::from(next_interval_days)).unwrap_or(today);
    let next_state = StoredCardState {
        stability: next_mem.stability,
        difficulty: next_mem.difficulty,
        interval_days: next_interval_days,
        reps: prev.map_or(1, |st| st.reps.saturating_add(1)),
        due_date: iso_date(due_date),
        last_review_date: today_iso.clone(),
    };

    save_card_state(vault, &params.card_id, &next_state)?;
    let reviewed = load_reviewed_today(vault, &today_iso).saturating_add(1);
    save_reviewed_today(vault, &today_iso, reviewed);
    record_day_grade(vault, &today_iso, params.rating);
    append_review_log_entry(
        vault,
        card,
        prev_state_label,
        params.rating,
        now_local,
        language,
    );

    let remaining = extracted
        .iter()
        .filter(|c| {
            load_card_state(vault, &c.id)
                .is_none_or(|st| st.due_date.as_str() <= today_iso.as_str())
        })
        .count();

    Ok(FlashcardReviewResult {
        card_id: params.card_id.clone(),
        next_interval_days,
        remaining,
    })
}

/// Build retention, 14-day review activity, 7-day forecast, and FSRS readiness statistics.
pub fn build_flashcards_stats(
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
) -> FlashcardsStatsResult {
    let today_iso = iso_date(today);
    let extracted = extract_vault_flashcards(vault, index);
    let total_cards = extracted.len();
    let mut due_count = 0usize;
    let mut new_count = 0usize;
    let mut learning_count = 0usize;
    let mut review_count = 0usize;
    let mut forecast_counts: BTreeMap<String, usize> = BTreeMap::new();

    for offset in 0..7_i64 {
        let d = add_days(today, offset).unwrap_or(today);
        forecast_counts.insert(iso_date(d), 0);
    }

    for card in &extracted {
        match load_card_state(vault, &card.id) {
            None => {
                new_count += 1;
                due_count += 1;
                if let Some(c) = forecast_counts.get_mut(&today_iso) {
                    *c += 1;
                }
            }
            Some(st) => {
                if st.reps == 0 {
                    new_count += 1;
                } else if st.interval_days <= 1 {
                    learning_count += 1;
                } else {
                    review_count += 1;
                }
                if st.due_date.as_str() <= today_iso.as_str() {
                    due_count += 1;
                    if let Some(c) = forecast_counts.get_mut(&today_iso) {
                        *c += 1;
                    }
                } else if let Some(c) = forecast_counts.get_mut(&st.due_date) {
                    *c += 1;
                }
            }
        }
    }

    let reviewed_today = load_reviewed_today(vault, &today_iso);

    // Combine persisted per-day grades across the last 30 days.
    let mut total_reviews_30d = 0usize;
    let mut passed_30d = 0usize;
    let mut daily_reviews = Vec::with_capacity(14);
    for days_ago in (0..30_i64).rev() {
        let d = add_days(today, -days_ago).unwrap_or(today);
        let iso = iso_date(d);
        let grades = load_day_grades(vault, &iso);
        let day_total = grades.again + grades.hard + grades.good + grades.easy;
        total_reviews_30d += day_total;
        passed_30d += grades.hard + grades.good + grades.easy;
        if days_ago < 14 {
            daily_reviews.push(FlashcardDayStats {
                date: iso,
                again: grades.again,
                hard: grades.hard,
                good: grades.good,
                easy: grades.easy,
            });
        }
    }

    let retention_30d_pct = if total_reviews_30d > 0 {
        ((passed_30d as f64 / total_reviews_30d as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    // Review streak: consecutive days ending today (or yesterday) with >= 1 review.
    let mut streak_days = 0u32;
    let mut cursor = if reviewed_today > 0 {
        Some(today)
    } else {
        add_days(today, -1)
    };
    while let Some(d) = cursor {
        let iso = iso_date(d);
        let g = load_day_grades(vault, &iso);
        let count = (g.again + g.hard + g.good + g.easy).max(load_reviewed_today(vault, &iso));
        if count == 0 {
            break;
        }
        streak_days = streak_days.saturating_add(1);
        cursor = add_days(d, -1);
    }

    let forecast_7d = forecast_counts
        .into_iter()
        .map(|(date, count)| FlashcardForecastDay { date, count })
        .collect();

    let log = review_log(vault);
    let using_custom_weights =
        vault.config().flashcards.fsrs_weights.len() == brulion_fsrsfit::PARAM_COUNT;

    FlashcardsStatsResult {
        total_cards,
        due_count,
        new_count,
        learning_count,
        review_count,
        reviewed_today,
        retention_30d_pct,
        total_reviews_30d,
        streak_days,
        daily_reviews,
        forecast_7d,
        using_custom_weights,
        logged_reviews: log.len(),
        min_reviews_for_fit: FsrsFitOptions::default().min_reviews,
    }
}

const FLASHCARD_NEW_PER_DAY_KEY: &str = "flashcards.newPerDay";
const FLASHCARD_DESIRED_RETENTION_KEY: &str = "flashcards.desiredRetention";

/// Read the vault's [`FlashcardsConfig`] as a typed DTO.
pub fn get_flashcards_settings(vault: &Vault) -> FlashcardsSettingsDto {
    let fc = &vault.config().flashcards;
    let weights = notebook_weights(fc);
    let new_per_day_raw = vault
        .store_ref()
        .get(FLASHCARD_NEW_PER_DAY_KEY)
        .to_integer();
    let new_per_day = if new_per_day_raw > 0 {
        i32::try_from(new_per_day_raw).unwrap_or(20).clamp(0, 999)
    } else if vault.store_ref().get(FLASHCARD_NEW_PER_DAY_KEY).is_double() {
        0
    } else {
        20
    };
    let retention_raw = vault
        .store_ref()
        .get(FLASHCARD_DESIRED_RETENTION_KEY)
        .to_integer();
    let desired_retention = if retention_raw >= 70 {
        i32::try_from(retention_raw).unwrap_or(90).clamp(70, 97)
    } else {
        90
    };
    FlashcardsSettingsDto {
        new_per_day,
        desired_retention,
        tags: if fc.tags.is_empty() {
            vec!["flashcards".to_string(), "fiszki".to_string()]
        } else {
            fc.tags.clone()
        },
        single_line_separator: fc.single_line_separator.clone(),
        single_line_reversed_separator: fc.single_line_reversed_separator.clone(),
        multiline_separator: fc.multiline_separator.clone(),
        multiline_reversed_separator: fc.multiline_reversed_separator.clone(),
        multiline_end_marker: fc.multiline_end_marker.clone(),
        cloze_highlights: fc.cloze_highlights,
        cloze_bold: fc.cloze_bold,
        cloze_curly: fc.cloze_curly,
        folders_as_decks: fc.folders_as_decks,
        type_answer: fc.clozes_as_inputs,
        open_random_note: fc.open_random_note,
        review_tags: fc.review_tags.clone(),
        tags_to_ignore: fc.tags_to_ignore.clone(),
        note_tags_to_ignore: fc.note_tags_to_ignore.clone(),
        folders_to_ignore: fc.folders_to_ignore.clone(),
        cloze_patterns: fc.cloze_patterns.clone(),
        base_ease: fc.base_ease,
        easy_bonus: fc.easy_bonus,
        lapses_interval_change: fc.lapses_interval_change,
        max_note_interval: fc.max_note_interval,
        load_balance: fc.load_balance,
        using_custom_weights: fc.fsrs_weights.len() == brulion_fsrsfit::PARAM_COUNT,
        fsrs_weights: weights.to_vec(),
    }
}

/// Persist updated [`FlashcardsConfig`] values into `.brulion/config.json`.
pub fn save_flashcards_settings(
    vault: &mut Vault,
    params: &FlashcardsSaveSettingsParams,
) -> Result<FlashcardsSettingsDto, RpcError> {
    if let Some(v) = params.new_per_day {
        let clamped = i64::from(v.clamp(0, 999));
        vault
            .store()
            .set(FLASHCARD_NEW_PER_DAY_KEY, QtJsonValue::Integer(clamped));
    }
    if let Some(v) = params.desired_retention {
        let clamped = i64::from(v.clamp(70, 97));
        vault.store().set(
            FLASHCARD_DESIRED_RETENTION_KEY,
            QtJsonValue::Integer(clamped),
        );
    }
    let mut cfg = vault.config().clone();
    let fc = &mut cfg.flashcards;

    if let Some(tags) = &params.tags {
        fc.tags = normalize_flashcard_tags(tags);
    }
    if let Some(sep) = params
        .single_line_separator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fc.single_line_separator = sep.to_string();
    }
    if let Some(sep) = params
        .single_line_reversed_separator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fc.single_line_reversed_separator = sep.to_string();
    }
    if let Some(sep) = params
        .multiline_separator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fc.multiline_separator = sep.to_string();
    }
    if let Some(sep) = params
        .multiline_reversed_separator
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fc.multiline_reversed_separator = sep.to_string();
    }
    if let Some(marker) = &params.multiline_end_marker {
        fc.multiline_end_marker = marker.trim().to_string();
    }
    if let Some(v) = params.cloze_highlights {
        fc.cloze_highlights = v;
    }
    if let Some(v) = params.cloze_bold {
        fc.cloze_bold = v;
    }
    if let Some(v) = params.cloze_curly {
        fc.cloze_curly = v;
    }
    if let Some(v) = params.folders_as_decks {
        fc.folders_as_decks = v;
    }
    if let Some(v) = params.type_answer {
        fc.clozes_as_inputs = v;
    }
    if let Some(v) = params.open_random_note {
        fc.open_random_note = v;
    }
    if let Some(tags) = &params.review_tags {
        fc.review_tags = normalize_flashcard_tags(tags);
    }
    if let Some(tags) = &params.tags_to_ignore {
        fc.tags_to_ignore = normalize_flashcard_tags(tags);
    }
    if let Some(tags) = &params.note_tags_to_ignore {
        fc.note_tags_to_ignore = normalize_flashcard_tags(tags);
    }
    if let Some(folders) = &params.folders_to_ignore {
        fc.folders_to_ignore = folders
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(patterns) = &params.cloze_patterns {
        fc.cloze_patterns = patterns
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(v) = params.base_ease {
        fc.base_ease = v.clamp(130, 1000);
    }
    if let Some(v) = params.easy_bonus
        && v.is_finite()
    {
        fc.easy_bonus = v.clamp(1.0, 5.0);
    }
    if let Some(v) = params.lapses_interval_change
        && v.is_finite()
    {
        fc.lapses_interval_change = v.clamp(0.1, 1.0);
    }
    if let Some(v) = params.max_note_interval {
        fc.max_note_interval = v.clamp(1, 36525);
    }
    if let Some(v) = params.load_balance {
        fc.load_balance = v;
    }

    if !vault.save_config(&cfg) {
        return Err(RpcError::io(vault.error_string().to_string()));
    }
    Ok(get_flashcards_settings(vault))
}

/// Fit FSRS-6's 21 parameters to the notebook's review log via `brulion_fsrsfit::fit` (or reset
/// back to FSRS-6 default weights when `params.reset_to_defaults` is true) and persist into
/// `.brulion/config.json`.
pub fn fit_flashcards_fsrs(
    vault: &mut Vault,
    params: &FlashcardsFitParams,
    language: UiLanguage,
) -> Result<FlashcardsFitResult, RpcError> {
    let options = FsrsFitOptions::default();
    let needed = options.min_reviews;

    if params.reset_to_defaults {
        let mut cfg = vault.config().clone();
        cfg.flashcards.fsrs_weights.clear();
        let saved = vault.save_config(&cfg);
        let summary = match language {
            UiLanguage::Pl => "Przywrócono domyślne parametry FSRS-6.".to_string(),
            UiLanguage::De => "Standard-FSRS-6-Parameter wiederhergestellt.".to_string(),
            UiLanguage::En => "Restored default FSRS-6 parameters.".to_string(),
        };
        return Ok(FlashcardsFitResult {
            fitted: false,
            saved,
            reset: true,
            cards: 0,
            reviews: 0,
            needed,
            loss_before: 0.0,
            loss_after: 0.0,
            improvement_pct: 0.0,
            weights: default_weights().to_vec(),
            summary,
        });
    }

    let log = review_log(vault);
    let start = if params.from_defaults {
        *default_weights()
    } else {
        notebook_weights(&vault.config().flashcards)
    };
    let res = fsrs_fit(&log, &start, &options);

    let saved = if res.fitted {
        let mut cfg = vault.config().clone();
        cfg.flashcards.fsrs_weights = res.weights.to_vec();
        vault.save_config(&cfg)
    } else {
        false
    };

    let improvement_pct = if res.fitted && res.loss_before > 0.0 {
        (((res.loss_before - res.loss_after) / res.loss_before) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let summary = if res.reviews < needed {
        match language {
            UiLanguage::Pl => format!(
                "Za mało powtórek: {} z {} wymaganych (powtórki co najmniej dzień po poprzedniej).",
                res.reviews, needed
            ),
            UiLanguage::De => format!(
                "Noch nicht genügend Wiederholungen: {} von {} erforderlich.",
                res.reviews, needed
            ),
            UiLanguage::En => format!(
                "Not enough reviews yet: {} of {} needed (reviews at least one day apart).",
                res.reviews, needed
            ),
        }
    } else if !res.fitted {
        match language {
            UiLanguage::Pl => format!(
                "Obecne parametry najlepiej pasują do {} powtórek.",
                res.reviews
            ),
            UiLanguage::De => format!(
                "Die aktuellen Parameter passen bereits optimal zu {} Wiederholungen.",
                res.reviews
            ),
            UiLanguage::En => format!(
                "The parameters in use already fit your {} reviews best.",
                res.reviews
            ),
        }
    } else if !saved {
        match language {
            UiLanguage::Pl => {
                "Nie udało się zapisać dopasowanych parametrów w ustawieniach notatnika."
                    .to_string()
            }
            UiLanguage::De => {
                "Die optimierten Parameter konnten nicht gespeichert werden.".to_string()
            }
            UiLanguage::En => "Could not save fitted parameters to notebook settings.".to_string(),
        }
    } else {
        match language {
            UiLanguage::Pl => format!(
                "Dopasowano do {} powtórek ({} fiszek): lepsza prognoza o {:.1}%.",
                res.reviews, res.cards, improvement_pct
            ),
            UiLanguage::De => format!(
                "An {} Wiederholungen ({} Karten) angepasst: {:.1}% bessere Vorhersage.",
                res.reviews, res.cards, improvement_pct
            ),
            UiLanguage::En => format!(
                "Fitted to {} reviews of {} cards: {:.1}% better prediction.",
                res.reviews, res.cards, improvement_pct
            ),
        }
    };

    Ok(FlashcardsFitResult {
        fitted: res.fitted,
        saved,
        reset: false,
        cards: res.cards,
        reviews: res.reviews,
        needed,
        loss_before: res.loss_before,
        loss_after: res.loss_after,
        improvement_pct,
        weights: res.weights.to_vec(),
        summary,
    })
}

fn load_card_state(vault: &Vault, card_id: &str) -> Option<StoredCardState> {
    let key = format!("{FLASHCARD_STATE_PREFIX}{card_id}");
    let raw = vault.store_ref().get(&key);
    raw.as_str()
        .and_then(|json| serde_json::from_str::<StoredCardState>(json).ok())
}

fn save_card_state(
    vault: &mut Vault,
    card_id: &str,
    state: &StoredCardState,
) -> Result<(), RpcError> {
    let key = format!("{FLASHCARD_STATE_PREFIX}{card_id}");
    let json = serde_json::to_string(state)
        .map_err(|e| RpcError::internal(format!("Failed to serialize flashcard state: {e}")))?;
    vault
        .store()
        .set(&key, QtJsonValue::String(JsonString::new(json)));
    Ok(())
}

fn load_reviewed_today(vault: &Vault, today_iso: &str) -> usize {
    let key = format!("{FLASHCARD_REVIEWED_PREFIX}{today_iso}");
    usize::try_from(vault.store_ref().get(&key).to_integer()).unwrap_or(0)
}

fn save_reviewed_today(vault: &mut Vault, today_iso: &str, count: usize) {
    let key = format!("{FLASHCARD_REVIEWED_PREFIX}{today_iso}");
    let value = i64::try_from(count).unwrap_or(i64::MAX);
    vault.store().set(&key, QtJsonValue::Integer(value));
}

fn load_day_grades(vault: &Vault, date_iso: &str) -> StoredDayGrades {
    let key = format!("{FLASHCARD_DAY_GRADES_PREFIX}{date_iso}");
    vault
        .store_ref()
        .get(&key)
        .as_str()
        .and_then(|json| serde_json::from_str::<StoredDayGrades>(json).ok())
        .unwrap_or_default()
}

fn record_day_grade(vault: &mut Vault, date_iso: &str, rating: u8) {
    let mut grades = load_day_grades(vault, date_iso);
    match rating {
        1 => grades.again = grades.again.saturating_add(1),
        2 => grades.hard = grades.hard.saturating_add(1),
        3 => grades.good = grades.good.saturating_add(1),
        _ => grades.easy = grades.easy.saturating_add(1),
    }
    if let Ok(json) = serde_json::to_string(&grades) {
        let key = format!("{FLASHCARD_DAY_GRADES_PREFIX}{date_iso}");
        vault
            .store()
            .set(&key, QtJsonValue::String(JsonString::new(json)));
    }
}

fn append_review_log_entry(
    vault: &mut Vault,
    card: &ExtractedCard,
    prev_state: &str,
    rating: u8,
    now_local: DateTime,
    language: UiLanguage,
) {
    let month = format!("{:04}-{:02}", now_local.year(), now_local.month());
    let log_path = match language {
        UiLanguage::Pl => format!("Fiszki/Powtórki {month}.md"),
        UiLanguage::En | UiLanguage::De => format!("Flashcards/Reviews {month}.md"),
    };
    let grade_word = match (language, rating) {
        (UiLanguage::Pl, 1) => "znowu",
        (UiLanguage::Pl, 2) => "trudne",
        (UiLanguage::Pl, 3) => "dobrze",
        (UiLanguage::Pl, _) => "łatwe",
        (_, 1) => "again",
        (_, 2) => "hard",
        (_, 3) => "good",
        (_, _) => "easy",
    };
    let state_word = match (language, prev_state) {
        (UiLanguage::Pl, "new") => "nowa",
        (UiLanguage::Pl, "learning") => "nauka",
        (UiLanguage::Pl, _) => "powtórka",
        (_, "new") => "new",
        (_, "learning") => "learning",
        (_, _) => "review",
    };
    let preview: String = card
        .front
        .replace(['\n', '\r', '·'], " ")
        .chars()
        .take(80)
        .collect();
    let line = format!(
        "- {:04}-{:02}-{:02} {:02}:{:02} {grade_word} · {state_word} · {} <!--{}-->",
        now_local.year(),
        now_local.month(),
        now_local.day(),
        now_local.hour(),
        now_local.minute(),
        preview.trim(),
        card.id
    );
    let existing = vault.read_text(&log_path).unwrap_or_default();
    let updated = append_block(&existing, &line);
    let _ = vault.write_text(&log_path, &updated, ChangeSource::User);
}

fn extract_vault_flashcards(vault: &mut Vault, index: &VaultIndex) -> Vec<ExtractedCard> {
    let fc = vault.config().flashcards.clone();
    let templates_folder = paths::normalize(&vault.config().templates_folder);
    let mut files = vault.markdown_files();
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut out = Vec::new();
    let mut seen_keys: HashMap<String, usize> = HashMap::new();

    for stat in files {
        let path = &stat.path;
        if is_any_conflict_copy(path) || is_log_path(path) {
            continue;
        }
        if !templates_folder.is_empty() && is_within_folder(path, &templates_folder) {
            continue;
        }
        let Some(content) = vault.read_text(path) else {
            continue;
        };

        let note = index.note(path);
        let page_title = note
            .map(|n| n.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| paths::page_title(path).to_string());
        let note_tags: &[String] = note.map_or(&[], |n| n.tags.as_slice());
        let is_flashcard_note = note_tags.iter().any(|t| is_flashcard_tag_cfg(t, &fc));
        let deck = if fc.folders_as_decks {
            let dir = paths::dirname(path);
            if dir.is_empty() {
                page_title.clone()
            } else {
                dir.to_string()
            }
        } else {
            derive_deck_name(note_tags, &page_title, &fc)
        };

        let pairs = extract_cards_from_markdown(&content, is_flashcard_note, &fc);
        for (front, back) in pairs {
            let base_key = format!("{path}\0{front}\0{back}");
            let occurrence = seen_keys.entry(base_key.clone()).or_insert(0);
            *occurrence += 1;
            let count = *occurrence;
            let unique_key = if count == 1 {
                base_key
            } else {
                format!("{base_key}#{count}")
            };
            let id = format!("fc-{}", fnv1a64_hex(unique_key.as_bytes()));
            out.push(ExtractedCard {
                id,
                deck: deck.clone(),
                front,
                back,
                page_id: path.clone(),
            });
        }
    }

    out
}

fn extract_cards_from_markdown(
    content: &str,
    is_flashcard_note: bool,
    fc: &FlashcardsConfig,
) -> Vec<(String, String)> {
    let lines: Vec<&str> = content.lines().collect();
    let mut cards = Vec::new();
    let mut i = skip_frontmatter(&lines);
    let mut in_fence = false;
    let mut in_leading_props = true;

    let ml_sep = if fc.multiline_separator.trim().is_empty() {
        "?"
    } else {
        fc.multiline_separator.trim()
    };
    let ml_rev_sep = if fc.multiline_reversed_separator.trim().is_empty() {
        "??"
    } else {
        fc.multiline_reversed_separator.trim()
    };

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();

        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            in_leading_props = false;
            i += 1;
            continue;
        }
        if in_fence {
            i += 1;
            continue;
        }
        if trimmed.is_empty() {
            i += 1;
            continue;
        }

        if in_leading_props && is_property_line_syntax(trimmed) {
            i += 1;
            continue;
        }
        in_leading_props = false;

        // 1. Logseq `#card` block: bullet with `#card` and indented children as the answer.
        if has_standalone_tag(trimmed, "card") && is_bullet_line(trimmed) {
            let base_indent = leading_indent_width(raw);
            let mut answer_lines = Vec::new();
            let mut j = i + 1;
            while j < lines.len() {
                let child = lines[j];
                if child.trim().is_empty() {
                    break;
                }
                if leading_indent_width(child) <= base_indent {
                    break;
                }
                let child_trim = child.trim();
                if !is_card_meta_property(child_trim) {
                    let cleaned = strip_bullet_prefix(child_trim).trim();
                    if !cleaned.is_empty() {
                        answer_lines.push(cleaned.to_string());
                    }
                }
                j += 1;
            }
            if !answer_lines.is_empty() {
                let front = clean_card_side(strip_bullet_prefix(trimmed), fc);
                let back = clean_card_side(&answer_lines.join("\n"), fc);
                if !front.is_empty() && !back.is_empty() {
                    cards.push((front, back));
                }
                i = j;
                continue;
            }
        }

        let without_comment = strip_sr_comment(trimmed);
        let line_has_fc_tag = has_flashcard_inline_tag(without_comment, fc);
        let content_line = strip_bullet_prefix(without_comment).trim();
        let active_fc = is_flashcard_note || line_has_fc_tag;

        // 2. Cloze cards: `{{c1::answer}}` / `{{cloze answer}}` (via `brulion_markdown`).
        let clozes = find_clozes(content_line);
        if !clozes.is_empty() {
            for span in clozes {
                let answer = content_line[span.text_from..span.text_to].trim();
                if answer.is_empty() {
                    continue;
                }
                let placeholder = match span.hint {
                    Some((hf, ht)) => {
                        let hint = content_line[hf..ht].trim();
                        if hint.is_empty() {
                            "[...]".to_string()
                        } else {
                            format!("[{hint}]")
                        }
                    }
                    None => "[...]".to_string(),
                };
                let mut prompt = String::with_capacity(content_line.len());
                prompt.push_str(&content_line[..span.from]);
                prompt.push_str(&placeholder);
                prompt.push_str(&content_line[span.to..]);
                let front = clean_card_side(&prompt, fc);
                let back = clean_card_side(answer, fc);
                if !front.is_empty() && !back.is_empty() {
                    cards.push((front, back));
                }
            }
            i += 1;
            continue;
        }

        // 3. Single-line `Q ::: A` (bidirectional) or `Q :: A` (basic) using configured separators.
        if let Some((q, a, reversed)) = split_inline_flashcard(content_line, active_fc, fc) {
            let front = clean_card_side(q, fc);
            let back = clean_card_side(a, fc);
            if !front.is_empty() && !back.is_empty() {
                cards.push((front.clone(), back.clone()));
                if reversed {
                    cards.push((back, front));
                }
            }
            i += 1;
            continue;
        }

        // 4. Multi-line `?` or `??` card in flashcard notes.
        let next_trim = lines.get(i + 1).map(|l| l.trim());
        let is_ml = next_trim == Some(ml_sep);
        let is_ml_rev = next_trim == Some(ml_rev_sep);
        if active_fc
            && !content_line.starts_with('#')
            && content_line != ml_sep
            && content_line != ml_rev_sep
            && (is_ml || is_ml_rev)
        {
            let mut answer_lines = Vec::new();
            let mut j = i + 2;
            while j < lines.len() {
                let ans = lines[j].trim();
                if ans.is_empty()
                    || ans.starts_with("```")
                    || ans.starts_with("~~~")
                    || ans.starts_with("<!--SR:")
                    || (!answer_lines.is_empty()
                        && (is_bullet_line(ans)
                            || !find_clozes(ans).is_empty()
                            || split_inline_flashcard(strip_bullet_prefix(ans), true, fc)
                                .is_some()))
                {
                    break;
                }
                answer_lines.push(strip_sr_comment(ans).trim().to_string());
                j += 1;
            }
            let front = clean_card_side(content_line, fc);
            let back = clean_card_side(&answer_lines.join("\n"), fc);
            if !front.is_empty() && !back.is_empty() {
                cards.push((front.clone(), back.clone()));
                if is_ml_rev {
                    cards.push((back, front));
                }
                i = j;
                continue;
            }
        }

        // 5. Configured cloze delimiters (`==answer==`, `**answer**`, `{{answer}}`).
        if active_fc {
            if fc.cloze_highlights
                && let Some((front, back)) = extract_delimited_cloze(content_line, "==", "==", fc)
            {
                cards.push((front, back));
            } else if fc.cloze_bold
                && let Some((front, back)) = extract_delimited_cloze(content_line, "**", "**", fc)
            {
                cards.push((front, back));
            } else if fc.cloze_curly
                && let Some((front, back)) = extract_delimited_cloze(content_line, "{{", "}}", fc)
            {
                cards.push((front, back));
            }
        }

        i += 1;
    }

    cards
}

fn split_inline_flashcard<'a>(
    line: &'a str,
    allow_tight: bool,
    fc: &FlashcardsConfig,
) -> Option<(&'a str, &'a str, bool)> {
    let rev = if fc.single_line_reversed_separator.trim().is_empty() {
        ":::"
    } else {
        fc.single_line_reversed_separator.trim()
    };
    let single = if fc.single_line_separator.trim().is_empty() {
        "::"
    } else {
        fc.single_line_separator.trim()
    };
    let spaced_rev = format!(" {rev} ");
    let spaced_single = format!(" {single} ");

    if let Some((q, a)) = line.split_once(&spaced_rev) {
        return Some((q, a, true));
    }
    if allow_tight && let Some((q, a)) = line.split_once(rev) {
        return Some((q, a, true));
    }
    if let Some((q, a)) = line.split_once(&spaced_single) {
        return Some((q, a, false));
    }
    if allow_tight
        && let Some((q, a)) = line.split_once(single)
        && (single != "::" || !is_reserved_property_key(q.trim()))
    {
        return Some((q, a, false));
    }
    None
}

fn extract_delimited_cloze(
    line: &str,
    open: &str,
    close: &str,
    fc: &FlashcardsConfig,
) -> Option<(String, String)> {
    let start = line.find(open)?;
    let rest = &line[start + open.len()..];
    let rel_end = rest.find(close)?;
    let answer = rest[..rel_end].trim();
    if answer.is_empty() {
        return None;
    }
    let mut prompt = String::with_capacity(line.len());
    prompt.push_str(&line[..start]);
    prompt.push_str("[...]");
    prompt.push_str(&rest[rel_end + close.len()..]);
    let front = clean_card_side(&prompt, fc);
    let back = clean_card_side(answer, fc);
    if front.is_empty() || back.is_empty() {
        None
    } else {
        Some((front, back))
    }
}

fn skip_frontmatter(lines: &[&str]) -> usize {
    if lines.first().map(|l| l.trim()) != Some("---") {
        return 0;
    }
    for (idx, line) in lines.iter().enumerate().skip(1) {
        if line.trim() == "---" {
            return idx + 1;
        }
    }
    0
}

fn is_property_line_syntax(trimmed: &str) -> bool {
    let Some((key, _)) = trimmed.split_once("::") else {
        return false;
    };
    !key.is_empty()
        && !key.contains(' ')
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_reserved_property_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "habit"
            | "nawyk"
            | "tags"
            | "alias"
            | "aliases"
            | "icon"
            | "status"
            | "title"
            | "type"
            | "brulion"
            | "tasks"
            | "sr-due"
            | "sr-interval"
            | "sr-ease"
    ) || lower.starts_with("card-")
}

fn is_card_meta_property(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("card-") && lower.contains("::")
}

fn is_flashcard_tag_cfg(tag: &str, fc: &FlashcardsConfig) -> bool {
    let lower = tag.trim_start_matches('#').to_ascii_lowercase();
    if lower == "fiszki"
        || lower == "flashcards"
        || lower == "card"
        || lower.starts_with("fiszki/")
        || lower.starts_with("flashcards/")
    {
        return true;
    }
    fc.tags.iter().any(|configured| {
        let cfg = configured.trim_start_matches('#').to_ascii_lowercase();
        !cfg.is_empty() && (lower == cfg || lower.starts_with(&format!("{cfg}/")))
    })
}

fn has_flashcard_inline_tag(line: &str, fc: &FlashcardsConfig) -> bool {
    line.split_whitespace()
        .any(|tok| tok.starts_with('#') && is_flashcard_tag_cfg(tok, fc))
}

fn has_standalone_tag(line: &str, wanted: &str) -> bool {
    line.split_whitespace().any(|tok| {
        tok.strip_prefix('#')
            .is_some_and(|t| t.eq_ignore_ascii_case(wanted))
    })
}

fn derive_deck_name(note_tags: &[String], page_title: &str, fc: &FlashcardsConfig) -> String {
    for tag in note_tags {
        let clean = tag.trim_start_matches('#');
        if let Some(sub) = strip_prefix_ignore_ascii_case(clean, "fiszki/")
            .or_else(|| strip_prefix_ignore_ascii_case(clean, "flashcards/"))
            && !sub.is_empty()
        {
            return sub.to_string();
        }
        for configured in &fc.tags {
            let prefix = format!("{}/", configured.trim_start_matches('#'));
            if let Some(sub) = strip_prefix_ignore_ascii_case(clean, &prefix)
                && !sub.is_empty()
            {
                return sub.to_string();
            }
        }
    }
    if page_title.is_empty() {
        "Ogólne".to_string()
    } else {
        page_title.to_string()
    }
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn strip_sr_comment(line: &str) -> &str {
    match line.find("<!--SR:") {
        Some(idx) => line[..idx].trim_end(),
        None => line,
    }
}

fn is_bullet_line(trimmed: &str) -> bool {
    trimmed.starts_with("- ") || trimmed.starts_with("* ")
}

fn strip_bullet_prefix(trimmed: &str) -> &str {
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
    {
        rest
    } else {
        trimmed
    }
}

fn leading_indent_width(line: &str) -> usize {
    let mut width = 0;
    for b in line.bytes() {
        match b {
            b' ' => width += 1,
            b'\t' => width += 2,
            _ => break,
        }
    }
    width
}

fn clean_card_side(raw: &str, fc: &FlashcardsConfig) -> String {
    let without_sr = strip_sr_comment(raw);
    let mut cleaned_lines = Vec::new();
    for line in without_sr.lines() {
        let kept: Vec<&str> = line
            .split_whitespace()
            .filter(|tok| !(tok.starts_with('#') && is_flashcard_tag_cfg(tok, fc)))
            .collect();
        let joined = kept.join(" ");
        if !joined.is_empty() {
            cleaned_lines.push(joined);
        }
    }
    cleaned_lines.join("\n").trim().to_string()
}

fn is_within_folder(path: &str, folder: &str) -> bool {
    let dir = paths::dirname(path);
    dir.eq_ignore_ascii_case(folder)
        || (dir.len() > folder.len()
            && dir.is_char_boundary(folder.len())
            && dir[..folder.len()].eq_ignore_ascii_case(folder)
            && dir.as_bytes().get(folder.len()) == Some(&b'/'))
}

// ---- Habits (.brulion/habits.json + Markdown habit:: / nawyk:: discovery) -----------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HabitsStoreFile {
    #[serde(default)]
    habits: Vec<StoredHabit>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredHabit {
    id: String,
    name: String,
    #[serde(default = "default_target_per_week")]
    target_per_week: u32,
    #[serde(default)]
    schedule_kind: HabitScheduleKind,
    #[serde(default)]
    weekdays: Vec<u8>,
    #[serde(default)]
    kind: HabitKind,
    #[serde(default)]
    target_value: Option<f64>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    completed_dates: BTreeSet<String>,
    #[serde(default)]
    skipped_dates: BTreeSet<String>,
    #[serde(default)]
    values_by_date: BTreeMap<String, f64>,
}

const fn default_target_per_week() -> u32 {
    7
}

fn normalize_weekdays(days: &[u8]) -> Vec<u8> {
    let mut set: BTreeSet<u8> = BTreeSet::new();
    for &d in days {
        if (1..=7).contains(&d) {
            set.insert(d);
        }
    }
    set.into_iter().collect()
}

/// Build the `habits.summary` snapshot relative to `today`, merging persisted check-ins from
/// `.brulion/habits.json` over `VaultFs` with any `habit::` / `nawyk::` definitions in the vault.
pub fn build_habits_summary(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
) -> HabitsSummaryResult {
    let store = load_merged_habits(fs, vault, index);
    let habits = store
        .habits
        .iter()
        .map(|h| project_habit_entry(h, today))
        .collect();
    HabitsSummaryResult {
        today: iso_date(today),
        habits,
    }
}

/// Create a new habit (daily / N times per week / specific weekdays; boolean or numeric target)
/// and persist it into `.brulion/habits.json` (and optionally append to `Habits.md` / `Nawyki.md`).
pub fn create_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsCreateParams,
    today: Date,
    language: UiLanguage,
) -> Result<HabitsToggleResult, RpcError> {
    let name = params.name.trim();
    if name.is_empty() {
        return Err(RpcError::invalid_params("Habit name cannot be empty"));
    }

    let mut store = load_merged_habits(fs, vault, index);
    let key = fold_key(name);
    let base_id = format!("hab-{}", fnv1a64_hex(key.as_bytes()));
    let id = if store.habits.iter().any(|h| h.id == base_id) {
        format!(
            "hab-{}",
            fnv1a64_hex(format!("{key}#{}", store.habits.len() + 1).as_bytes())
        )
    } else {
        base_id
    };

    let weekdays = normalize_weekdays(&params.weekdays);
    let (schedule_kind, target_per_week, norm_weekdays) = match params.schedule_kind {
        HabitScheduleKind::Daily => (HabitScheduleKind::Daily, 7, Vec::new()),
        HabitScheduleKind::TimesPerWeek => (
            HabitScheduleKind::TimesPerWeek,
            params.target_per_week.unwrap_or(3).clamp(1, 7),
            Vec::new(),
        ),
        HabitScheduleKind::Weekdays => {
            let wd = if weekdays.is_empty() {
                vec![1, 3, 5]
            } else {
                weekdays
            };
            (
                HabitScheduleKind::Weekdays,
                u32::try_from(wd.len()).unwrap_or(3).clamp(1, 7),
                wd,
            )
        }
    };

    let (target_value, unit) = match params.kind {
        HabitKind::Boolean => (None, None),
        HabitKind::Numeric => {
            let tv = params
                .target_value
                .filter(|v| v.is_finite() && *v > 0.0)
                .unwrap_or(1.0);
            let u = params
                .unit
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            (Some(tv), u)
        }
    };

    let new_habit = StoredHabit {
        id,
        name: name.to_string(),
        target_per_week,
        schedule_kind,
        weekdays: norm_weekdays,
        kind: params.kind,
        target_value,
        unit,
        completed_dates: BTreeSet::new(),
        skipped_dates: BTreeSet::new(),
        values_by_date: BTreeMap::new(),
    };

    let projected = project_habit_entry(&new_habit, today);
    store.habits.push(new_habit.clone());
    save_habits_store(fs, vault.root_path(), &store)?;

    if params.write_to_markdown {
        let md_path = match language {
            UiLanguage::Pl => "Nawyki.md",
            UiLanguage::En | UiLanguage::De => "Habits.md",
        };
        let schedule_text = format_habit_schedule_md(&new_habit, language);
        let block = format!("- {}\n  habit:: {schedule_text}", new_habit.name);
        let existing = vault.read_text(md_path).unwrap_or_default();
        let updated = append_block(&existing, &block);
        let _ = vault.write_text(md_path, &updated, ChangeSource::User);
    }

    Ok(HabitsToggleResult { habit: projected })
}

/// Update an existing habit's name, schedule, or numeric goal in `.brulion/habits.json`.
pub fn update_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsUpdateParams,
    today: Date,
) -> Result<HabitsToggleResult, RpcError> {
    let mut store = load_merged_habits(fs, vault, index);
    let habit = store
        .habits
        .iter_mut()
        .find(|h| h.id == params.habit_id)
        .ok_or_else(|| RpcError::not_found(format!("Habit not found: {}", params.habit_id)))?;

    if let Some(raw_name) = params.name.as_deref().map(str::trim) {
        if raw_name.is_empty() {
            return Err(RpcError::invalid_params("Habit name cannot be empty"));
        }
        habit.name = raw_name.to_string();
    }

    if let Some(sk) = params.schedule_kind {
        habit.schedule_kind = sk;
    }
    if let Some(wd) = &params.weekdays {
        habit.weekdays = normalize_weekdays(wd);
    }
    match habit.schedule_kind {
        HabitScheduleKind::Daily => {
            habit.target_per_week = 7;
            habit.weekdays.clear();
        }
        HabitScheduleKind::TimesPerWeek => {
            if let Some(tpw) = params.target_per_week {
                habit.target_per_week = tpw.clamp(1, 7);
            }
            habit.weekdays.clear();
        }
        HabitScheduleKind::Weekdays => {
            if habit.weekdays.is_empty() {
                habit.weekdays = vec![1, 3, 5];
            }
            habit.target_per_week = u32::try_from(habit.weekdays.len()).unwrap_or(3).clamp(1, 7);
        }
    }

    if let Some(kind) = params.kind {
        habit.kind = kind;
    }
    if habit.kind == HabitKind::Boolean {
        habit.target_value = None;
        habit.unit = None;
    } else {
        if let Some(tv) = params.target_value
            && tv.is_finite()
            && tv > 0.0
        {
            habit.target_value = Some(tv);
        }
        if habit.target_value.is_none() {
            habit.target_value = Some(1.0);
        }
        if let Some(u) = &params.unit {
            let trimmed = u.trim();
            habit.unit = (!trimmed.is_empty()).then(|| trimmed.to_string());
        }
    }

    let projected = project_habit_entry(habit, today);
    save_habits_store(fs, vault.root_path(), &store)?;
    Ok(HabitsToggleResult { habit: projected })
}

/// Delete a habit by id from `.brulion/habits.json`.
pub fn delete_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsDeleteParams,
) -> Result<HabitsDeleteResult, RpcError> {
    let mut store = load_merged_habits(fs, vault, index);
    let before = store.habits.len();
    store.habits.retain(|h| h.id != params.habit_id);
    let deleted = store.habits.len() < before;
    if deleted {
        save_habits_store(fs, vault.root_path(), &store)?;
    }
    Ok(HabitsDeleteResult {
        deleted,
        habit_id: params.habit_id.clone(),
    })
}

/// Log a habit check-in state (`done | skipped | clear`) or numeric `value` for any date.
pub fn log_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsLogParams,
    today: Date,
) -> Result<HabitsToggleResult, RpcError> {
    let target_date = match params.date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => parse_iso_date(raw)
            .ok_or_else(|| RpcError::invalid_params(format!("Invalid habit date: {raw}")))?,
        _ => today,
    };
    let target_iso = iso_date(target_date);

    let mut store = load_merged_habits(fs, vault, index);
    let habit = store
        .habits
        .iter_mut()
        .find(|h| h.id == params.habit_id)
        .ok_or_else(|| RpcError::not_found(format!("Habit not found: {}", params.habit_id)))?;

    if let Some(val) = params.value
        && val.is_finite()
    {
        if val <= 0.0 {
            habit.values_by_date.remove(&target_iso);
            habit.completed_dates.remove(&target_iso);
        } else {
            let rounded = (val * 100.0).round() / 100.0;
            habit.values_by_date.insert(target_iso.clone(), rounded);
            habit.skipped_dates.remove(&target_iso);
            let target = habit.target_value.unwrap_or(1.0);
            if rounded >= target {
                habit.completed_dates.insert(target_iso);
            } else {
                habit.completed_dates.remove(&target_iso);
            }
        }
    } else if let Some(state) = params.state {
        match state {
            HabitLogState::Done => {
                habit.skipped_dates.remove(&target_iso);
                habit.completed_dates.insert(target_iso.clone());
                if habit.kind == HabitKind::Numeric
                    && let Some(tv) = habit.target_value
                {
                    habit
                        .values_by_date
                        .entry(target_iso)
                        .and_modify(|v| {
                            if *v < tv {
                                *v = tv;
                            }
                        })
                        .or_insert(tv);
                }
            }
            HabitLogState::Skipped => {
                habit.completed_dates.remove(&target_iso);
                habit.values_by_date.remove(&target_iso);
                habit.skipped_dates.insert(target_iso);
            }
            HabitLogState::Clear => {
                habit.completed_dates.remove(&target_iso);
                habit.skipped_dates.remove(&target_iso);
                habit.values_by_date.remove(&target_iso);
            }
        }
    } else {
        // Default toggle semantics when neither value nor state is supplied.
        habit.skipped_dates.remove(&target_iso);
        if !habit.completed_dates.remove(&target_iso) {
            habit.completed_dates.insert(target_iso.clone());
            if habit.kind == HabitKind::Numeric
                && let Some(tv) = habit.target_value
            {
                habit.values_by_date.insert(target_iso, tv);
            }
        } else {
            habit.values_by_date.remove(&target_iso);
        }
    }

    let projected = project_habit_entry(habit, today);
    save_habits_store(fs, vault.root_path(), &store)?;

    Ok(HabitsToggleResult { habit: projected })
}

/// Toggle one habit completion for `params.date` (or `today` when omitted) and persist the
/// updated habit store cleanly into `<vault>/.brulion/habits.json` over `VaultFs`.
pub fn toggle_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsToggleParams,
    today: Date,
) -> Result<HabitsToggleResult, RpcError> {
    log_habit(
        fs,
        vault,
        index,
        &HabitsLogParams {
            habit_id: params.habit_id.clone(),
            date: params.date.clone(),
            state: None,
            value: None,
        },
        today,
    )
}

fn format_habit_schedule_md(habit: &StoredHabit, language: UiLanguage) -> String {
    match habit.schedule_kind {
        HabitScheduleKind::Daily => match language {
            UiLanguage::Pl => "codziennie".to_string(),
            UiLanguage::De => "täglich".to_string(),
            UiLanguage::En => "every day".to_string(),
        },
        HabitScheduleKind::TimesPerWeek => match language {
            UiLanguage::Pl => format!("{} razy w tygodniu", habit.target_per_week),
            UiLanguage::De => format!("{} mal pro Woche", habit.target_per_week),
            UiLanguage::En => format!("{} times a week", habit.target_per_week),
        },
        HabitScheduleKind::Weekdays => {
            let names: [&str; 7] = match language {
                UiLanguage::Pl => ["pn", "wt", "śr", "czw", "pt", "sob", "nd"],
                UiLanguage::De => ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
                UiLanguage::En => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
            };
            habit
                .weekdays
                .iter()
                .filter_map(|&d| names.get(usize::from(d.saturating_sub(1))).copied())
                .collect::<Vec<_>>()
                .join(", ")
        }
    }
}

fn habits_file_path(vault_root: &str) -> String {
    let root = vault_root.trim_end_matches('/');
    if root.is_empty() {
        "/.brulion/habits.json".to_string()
    } else {
        format!("{root}/.brulion/habits.json")
    }
}

fn habits_dir_path(vault_root: &str) -> String {
    let root = vault_root.trim_end_matches('/');
    if root.is_empty() {
        "/.brulion".to_string()
    } else {
        format!("{root}/.brulion")
    }
}

fn load_habits_file(fs: &dyn VaultFs, vault_root: &str) -> HabitsStoreFile {
    let path = habits_file_path(vault_root);
    let Ok(Some(bytes)) = fs.read(&path, MAX_HABITS_FILE_READ) else {
        return HabitsStoreFile::default();
    };
    serde_json::from_slice::<HabitsStoreFile>(&bytes).unwrap_or_default()
}

fn save_habits_store(
    fs: &dyn VaultFs,
    vault_root: &str,
    store: &HabitsStoreFile,
) -> Result<(), RpcError> {
    let dir = habits_dir_path(vault_root);
    if !fs.create_dir_all(&dir) {
        return Err(RpcError::io(format!(
            "Could not create .brulion folder: {dir}"
        )));
    }
    let path = habits_file_path(vault_root);
    let bytes = serde_json::to_vec_pretty(store)
        .map_err(|e| RpcError::internal(format!("Failed to serialize habits store: {e}")))?;
    let mut writer = fs.create_truncate(&path).map_err(RpcError::io)?;
    writer
        .write_all(&bytes)
        .map_err(|e| RpcError::io(format!("Failed writing habits store: {e}")))?;
    writer.sync().map_err(RpcError::io)?;
    Ok(())
}

fn load_merged_habits(fs: &dyn VaultFs, vault: &mut Vault, index: &VaultIndex) -> HabitsStoreFile {
    let mut store = load_habits_file(fs, vault.root_path());
    let discovered = discover_markdown_habits(vault, index);
    for candidate in discovered {
        let candidate_key = fold_key(&candidate.name);
        let exists = store
            .habits
            .iter()
            .any(|h| h.id == candidate.id || fold_key(&h.name) == candidate_key);
        if !exists {
            store.habits.push(candidate);
        }
    }
    store
}

fn discover_markdown_habits(vault: &mut Vault, index: &VaultIndex) -> Vec<StoredHabit> {
    let mut files = vault.markdown_files();
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let mut journal_checks: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut journal_skips: HashMap<String, BTreeSet<String>> = HashMap::new();
    for j in index.journals().iter() {
        let date_str = iso_date(j.date);
        let Some(note) = index.note(&j.path) else {
            continue;
        };
        for block in &note.blocks {
            let Some(task) = &block.task else {
                continue;
            };
            let has_habit_tag = block
                .tags
                .iter()
                .any(|t| t.eq_ignore_ascii_case("nawyk") || t.eq_ignore_ascii_case("habit"));
            if !has_habit_tag {
                continue;
            }
            let name_key = fold_key(&strip_habit_tags(&task.text));
            if name_key.is_empty() {
                continue;
            }
            match task.status {
                TaskStatus::Done => {
                    journal_checks
                        .entry(name_key)
                        .or_default()
                        .insert(date_str.clone());
                }
                TaskStatus::Cancelled => {
                    journal_skips
                        .entry(name_key)
                        .or_default()
                        .insert(date_str.clone());
                }
                _ => {}
            }
        }
    }

    let mut out = Vec::new();
    let mut seen_names: BTreeSet<String> = BTreeSet::new();

    for stat in files {
        let path = &stat.path;
        if is_any_conflict_copy(path) {
            continue;
        }
        let Some(content) = vault.read_text(path) else {
            continue;
        };
        let page_title = index
            .note(path)
            .map(|n| n.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| paths::page_title(path).to_string());

        let lines: Vec<&str> = content.lines().collect();
        let mut i = skip_frontmatter(&lines);
        let mut in_fence = false;
        let mut prev_label: Option<String> = None;

        while i < lines.len() {
            let trimmed = lines[i].trim();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                in_fence = !in_fence;
                prev_label = None;
                i += 1;
                continue;
            }
            if in_fence || trimmed.is_empty() {
                if trimmed.is_empty() {
                    prev_label = None;
                }
                i += 1;
                continue;
            }

            if let Some((prefix, schedule)) = extract_habit_property(trimmed) {
                let raw_name = if !prefix.is_empty() {
                    prefix
                } else if let Some(prev) = &prev_label {
                    prev.clone()
                } else {
                    page_title.clone()
                };
                let name = raw_name.trim().to_string();
                let key = fold_key(&name);
                if !key.is_empty() && seen_names.insert(key.clone()) {
                    let completed_dates = journal_checks.get(&key).cloned().unwrap_or_default();
                    let skipped_dates = journal_skips.get(&key).cloned().unwrap_or_default();
                    let (schedule_kind, target_per_week, weekdays) = parse_habit_schedule(schedule);
                    out.push(StoredHabit {
                        id: format!("hab-{}", fnv1a64_hex(key.as_bytes())),
                        name,
                        target_per_week,
                        schedule_kind,
                        weekdays,
                        kind: HabitKind::Boolean,
                        target_value: None,
                        unit: None,
                        completed_dates,
                        skipped_dates,
                        values_by_date: BTreeMap::new(),
                    });
                }
            } else if !is_property_line_syntax(trimmed) {
                let label = strip_bullet_prefix(trimmed)
                    .trim_start_matches('#')
                    .trim()
                    .to_string();
                prev_label = (!label.is_empty()).then_some(label);
            }
            i += 1;
        }
    }

    out
}

fn extract_habit_property(trimmed: &str) -> Option<(String, &str)> {
    let lower = trimmed.to_ascii_lowercase();
    for marker in ["habit::", "nawyk::"] {
        if let Some(pos) = lower.find(marker) {
            let before = strip_bullet_prefix(trimmed[..pos].trim()).trim();
            let after = trimmed[pos + marker.len()..].trim();
            return Some((before.to_string(), after));
        }
    }
    None
}

fn parse_habit_schedule(schedule: &str) -> (HabitScheduleKind, u32, Vec<u8>) {
    let folded = fold_key(schedule);
    if folded.is_empty()
        || folded.contains("codziennie")
        || folded.contains("every day")
        || folded.contains("daily")
        || folded.contains("taglich")
    {
        return (HabitScheduleKind::Daily, 7, Vec::new());
    }

    if folded.contains("tygodn") || folded.contains("week") || folded.contains("woche") {
        for tok in folded.split(|c: char| !c.is_ascii_digit()) {
            if let Ok(n) = tok.parse::<u32>()
                && n > 0
            {
                return (HabitScheduleKind::TimesPerWeek, n.clamp(1, 7), Vec::new());
            }
        }
    }

    let mut days: BTreeSet<u8> = BTreeSet::new();
    for tok in folded.split(|c: char| !c.is_ascii_alphanumeric()) {
        let day_num = match tok {
            "pn" | "pon" | "mon" | "monday" | "mo" => Some(1),
            "wt" | "tue" | "tuesday" | "di" => Some(2),
            "sr" | "wed" | "wednesday" | "mi" => Some(3),
            "czw" | "thu" | "thursday" | "do" => Some(4),
            "pt" | "fri" | "friday" | "fr" => Some(5),
            "sob" | "sat" | "saturday" | "sa" => Some(6),
            "nd" | "sun" | "sunday" | "so" => Some(7),
            _ => None,
        };
        if let Some(d) = day_num {
            days.insert(d);
        }
    }
    if !days.is_empty() {
        let list: Vec<u8> = days.into_iter().collect();
        let count = u32::try_from(list.len()).unwrap_or(1).clamp(1, 7);
        return (HabitScheduleKind::Weekdays, count, list);
    }

    (HabitScheduleKind::Daily, 7, Vec::new())
}

fn strip_habit_tags(text: &str) -> String {
    text.split_whitespace()
        .filter(|tok| {
            !tok.strip_prefix('#')
                .is_some_and(|t| t.eq_ignore_ascii_case("nawyk") || t.eq_ignore_ascii_case("habit"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_scheduled_day(habit: &StoredHabit, day: Date) -> bool {
    if habit.schedule_kind == HabitScheduleKind::Weekdays && !habit.weekdays.is_empty() {
        let iso_wd = day.weekday().to_monday_one_offset() as u8;
        habit.weekdays.contains(&iso_wd)
    } else {
        true
    }
}

fn project_habit_entry(habit: &StoredHabit, today: Date) -> HabitEntry {
    let today_iso = iso_date(today);
    let mut last14_days = Vec::with_capacity(14);
    for days_ago in (0..14_i64).rev() {
        let day = add_days(today, -days_ago).unwrap_or(today);
        last14_days.push(habit.completed_dates.contains(&iso_date(day)));
    }
    let completed_today = last14_days.last().copied().unwrap_or(false);

    // Current streak: skips and non-scheduled weekdays bridge across without breaking or adding.
    let mut cursor = if completed_today {
        Some(today)
    } else {
        add_days(today, -1)
    };
    let mut streak = 0u32;
    let mut guard = 0u32;
    while let Some(day) = cursor {
        if guard > 3650 {
            break;
        }
        guard += 1;
        let iso = iso_date(day);
        if habit.completed_dates.contains(&iso) {
            streak = streak.saturating_add(1);
        } else if habit.skipped_dates.contains(&iso) || !is_scheduled_day(habit, day) {
            // Preserve streak on skipped or off-schedule days.
        } else {
            break;
        }
        cursor = add_days(day, -1);
    }

    // Best streak & 30-day completion rate across the last 365 days.
    let cutoff_365 = iso_date(add_days(today, -365).unwrap_or(today));
    let mut best_streak = streak;
    let mut running = 0u32;
    let mut scheduled_30 = 0u32;
    let mut completed_30 = 0u32;
    for days_ago in (0..365_i64).rev() {
        let day = add_days(today, -days_ago).unwrap_or(today);
        let iso = iso_date(day);
        let done = habit.completed_dates.contains(&iso);
        let skipped = habit.skipped_dates.contains(&iso);
        let sched = is_scheduled_day(habit, day);
        if done {
            running = running.saturating_add(1);
            best_streak = best_streak.max(running);
        } else if !skipped && sched {
            running = 0;
        }
        if days_ago < 30 && sched && !skipped {
            scheduled_30 += 1;
            if done {
                completed_30 += 1;
            }
        }
    }

    let completion_rate_30d = if scheduled_30 > 0 {
        ((f64::from(completed_30) / f64::from(scheduled_30)) * 100.0).round() as u32
    } else {
        0
    };

    let completed_dates: Vec<String> = habit
        .completed_dates
        .iter()
        .filter(|d| d.as_str() >= cutoff_365.as_str())
        .cloned()
        .collect();
    let skipped_dates: Vec<String> = habit
        .skipped_dates
        .iter()
        .filter(|d| d.as_str() >= cutoff_365.as_str())
        .cloned()
        .collect();
    let values_by_date: BTreeMap<String, f64> = habit
        .values_by_date
        .iter()
        .filter(|(d, _)| d.as_str() >= cutoff_365.as_str())
        .map(|(k, v)| (k.clone(), *v))
        .collect();
    let today_value = habit.values_by_date.get(&today_iso).copied();

    HabitEntry {
        id: habit.id.clone(),
        name: habit.name.clone(),
        target_per_week: habit.target_per_week.clamp(1, 7),
        streak,
        completed_today,
        last14_days,
        schedule_kind: habit.schedule_kind,
        weekdays: habit.weekdays.clone(),
        kind: habit.kind,
        target_value: habit.target_value,
        unit: habit.unit.clone(),
        today_value,
        best_streak,
        completion_rate_30d,
        completed_dates,
        skipped_dates,
        values_by_date,
    }
}
