//! Spaced-repetition flashcards (FSRS-6 via `brulion-fsrsfit` + review log + settings + parameter
//! fitting) and habit tracking persisted in `.brulion/habits.json` over `VaultFs` (plus Markdown
//! `habit::` / `nawyk::` discovery and optional Markdown export).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;

use brulion_dates::{Date, add_days, days_to, iso_date, parse_iso_date};
use brulion_extensions::pageextension::page_tags;
use brulion_fsrsfit::{
    Memory, Options as FsrsFitOptions, Weights, default_weights, fit as fsrs_fit, is_log_path,
    next as fsrs_next,
};
use brulion_index::VaultIndex;
use brulion_markdown::lines::{fence_open, is_fence_close};
use brulion_markdown::{TaskStatus, find_math_spans, mask_inline_code};
use brulion_notebook::{append_block, notebook_weights, review_log};
use brulion_qtjson::{JsonString, Value as QtJsonValue};
use brulion_text::{fnv1a64_hex, fold_key};
use brulion_util::paths;
use brulion_vault::config::{FlashcardsConfig, normalize_flashcard_tags};
use brulion_vault::{ChangeSource, Vault, VaultFs};
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};

use crate::protocol::{
    FlashcardDayStats, FlashcardDeckSummary, FlashcardForecastDay, FlashcardItem,
    FlashcardReviewParams, FlashcardReviewResult, FlashcardsDueResult, FlashcardsFitParams,
    FlashcardsFitResult, FlashcardsSaveSettingsParams, FlashcardsSettingsDto,
    FlashcardsStatsResult, HabitEntry, HabitKind, HabitLogState, HabitScheduleKind,
    HabitsCreateParams, HabitsDeleteParams, HabitsDeleteResult, HabitsLogParams,
    HabitsSummaryResult, HabitsToggleParams, HabitsToggleResult, HabitsUpdateParams, RpcError,
    UiLanguage,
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
    decks: Vec<String>,
    folder_deck: bool,
    front: String,
    back: String,
    page_id: String,
    note_state: Option<StoredCardState>,
}

fn effective_card_state(vault: &Vault, card: &ExtractedCard) -> Option<StoredCardState> {
    let stored = load_card_state(vault, &card.id);
    match (stored, &card.note_state) {
        (Some(s), Some(n)) => {
            if n.last_review_date.as_str() > s.last_review_date.as_str() {
                Some(n.clone())
            } else {
                Some(s)
            }
        }
        (Some(s), None) => Some(s),
        (None, Some(n)) => Some(n.clone()),
        (None, None) => None,
    }
}

fn compare_deck_ids(a: &str, b: &str) -> std::cmp::Ordering {
    let mut a_parts = a.split('/');
    let mut b_parts = b.split('/');
    loop {
        match (a_parts.next(), b_parts.next()) {
            (Some(ap), Some(bp)) => {
                let ord = fold_key(ap).cmp(&fold_key(bp)).then_with(|| ap.cmp(bp));
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, None) => return std::cmp::Ordering::Equal,
        }
    }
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
    let extracted = extract_vault_flashcards(vault, index, &weights);

    let mut due_review_cards: Vec<(String, FlashcardItem)> = Vec::new();
    let mut new_cards: Vec<FlashcardItem> = Vec::new();
    let mut deck_map: HashMap<String, FlashcardDeckSummary> = HashMap::new();

    for card in extracted {
        let state = effective_card_state(vault, &card);
        let is_new = state.as_ref().is_none_or(|st| st.reps == 0);
        let is_due_review = !is_new
            && state
                .as_ref()
                .is_some_and(|st| st.due_date.as_str() <= today_iso.as_str());

        let mut seen_deck_ids: HashSet<String> = HashSet::new();
        for full_deck in &card.decks {
            let mut prefix = String::with_capacity(full_deck.len());
            for (depth, part) in full_deck.split('/').enumerate() {
                if part.is_empty() {
                    continue;
                }
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(part);
                if !seen_deck_ids.insert(prefix.clone()) {
                    continue;
                }
                let entry =
                    deck_map
                        .entry(prefix.clone())
                        .or_insert_with(|| FlashcardDeckSummary {
                            id: prefix.clone(),
                            name: if depth == 0 && !card.folder_deck {
                                format!("#{part}")
                            } else {
                                part.to_string()
                            },
                            depth,
                            total_count: 0,
                            due_count: 0,
                            new_count: 0,
                        });
                entry.total_count += 1;
                if is_new {
                    entry.new_count += 1;
                } else if is_due_review {
                    entry.due_count += 1;
                }
            }
        }

        if is_new || is_due_review {
            let previews = compute_interval_previews(&weights, state.as_ref(), today);
            let state_name = card_state_label(state.as_ref()).to_string();
            let due_key = state
                .as_ref()
                .map(|st| st.due_date.clone())
                .unwrap_or_default();
            let (interval_days, reps) = state.map_or((0, 0), |st| (st.interval_days, st.reps));
            let item = FlashcardItem {
                id: card.id,
                deck: card.deck,
                decks: card.decks,
                front: card.front,
                back: card.back,
                page_id: card.page_id,
                interval_days,
                reps,
                interval_previews: previews,
                state: Some(state_name),
            };
            if is_due_review {
                due_review_cards.push((due_key, item));
            } else {
                new_cards.push(item);
            }
        }
    }

    due_review_cards.sort_by(|a, b| a.0.cmp(&b.0));
    let mut due_cards: Vec<FlashcardItem> =
        Vec::with_capacity(due_review_cards.len() + new_cards.len());
    due_cards.extend(due_review_cards.into_iter().map(|(_, item)| item));
    due_cards.extend(new_cards);

    let mut decks: Vec<FlashcardDeckSummary> = deck_map.into_values().collect();
    decks.sort_by(|a, b| compare_deck_ids(&a.id, &b.id));

    let reviewed_today = load_reviewed_today(vault, &today_iso);
    FlashcardsDueResult {
        due_count: due_cards.len(),
        reviewed_today,
        cards: due_cards,
        decks,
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
    let weights = notebook_weights(&vault.config().flashcards);
    let extracted = extract_vault_flashcards(vault, index, &weights);
    let Some(card) = extracted.iter().find(|c| c.id == params.card_id) else {
        return Err(RpcError::not_found(format!(
            "Flashcard not found: {}",
            params.card_id
        )));
    };

    let today_iso = iso_date(today);
    let prev = effective_card_state(vault, card);
    let prev_state_label = card_state_label(prev.as_ref());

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
            effective_card_state(vault, c)
                .is_none_or(|st| st.reps == 0 || st.due_date.as_str() <= today_iso.as_str())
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
    let weights = notebook_weights(&vault.config().flashcards);
    let extracted = extract_vault_flashcards(vault, index, &weights);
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
        match effective_card_state(vault, card) {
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
                if st.reps == 0 || st.due_date.as_str() <= today_iso.as_str() {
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

#[derive(Debug, Clone)]
struct InlineSep {
    sep: String,
    reversed: bool,
}

#[derive(Debug, Clone)]
struct ClozePattern {
    open: String,
    close: String,
}

#[derive(Debug, Clone)]
struct ClozeDeletion {
    from: usize,
    to: usize,
    answer: String,
    number: usize,
    hint: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FoundKind {
    Basic,
    Reversed,
    Multiline,
    MultiReversed,
    Cloze,
}

#[derive(Debug, Clone)]
struct FoundCard {
    kind: FoundKind,
    /// 0-based inclusive line index.
    first: usize,
    /// 0-based inclusive line index.
    last: usize,
    /// For single-line cards: `(sep_byte_offset, sep_len)` on line `first`.
    inline_sep: Option<(usize, usize)>,
}

#[derive(Debug, Clone)]
struct ParsedCardDraft {
    line: usize,
    sibling: usize,
    front: String,
    back: String,
    decks: Vec<String>,
    folder_deck: bool,
    note_state: Option<StoredCardState>,
}

fn effective_deck_tags(fc: &FlashcardsConfig) -> Vec<String> {
    let mut tags: Vec<String> = fc
        .tags
        .iter()
        .map(|t| t.trim().trim_start_matches('#').to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if tags.is_empty() {
        tags.push("flashcards".to_string());
        tags.push("fiszki".to_string());
    }
    tags
}

fn is_tag_under(tag_lower: &str, roots: &[String]) -> bool {
    roots.iter().any(|root| {
        tag_lower == root
            || (tag_lower.len() > root.len()
                && tag_lower.starts_with(root.as_str())
                && tag_lower.as_bytes()[root.len()] == b'/')
    })
}

fn is_deck_tag(tag: &str, deck_tags: &[String]) -> bool {
    let clean = tag.trim().trim_start_matches('#').to_lowercase();
    !clean.is_empty() && is_tag_under(&clean, deck_tags)
}

fn is_ignored_tag(tag: &str, ignored: &[String]) -> bool {
    if ignored.is_empty() {
        return false;
    }
    let clean = tag.trim().trim_start_matches('#').to_lowercase();
    !clean.is_empty() && is_tag_under(&clean, ignored)
}

fn inline_separators(fc: &FlashcardsConfig) -> Vec<InlineSep> {
    let single = if fc.single_line_separator.trim().is_empty() {
        "::".to_string()
    } else {
        fc.single_line_separator.trim().to_string()
    };
    let reversed = if fc.single_line_reversed_separator.trim().is_empty() {
        ":::".to_string()
    } else {
        fc.single_line_reversed_separator.trim().to_string()
    };
    let mut out = Vec::with_capacity(2);
    if reversed.len() > single.len() {
        out.push(InlineSep {
            sep: reversed,
            reversed: true,
        });
        out.push(InlineSep {
            sep: single,
            reversed: false,
        });
    } else {
        out.push(InlineSep {
            sep: single,
            reversed: false,
        });
        if reversed != out[0].sep {
            out.push(InlineSep {
                sep: reversed,
                reversed: true,
            });
        }
    }
    out
}

fn custom_cloze_patterns(fc: &FlashcardsConfig) -> Vec<ClozePattern> {
    let mut out = Vec::new();
    for raw in &fc.cloze_patterns {
        let line = raw.trim();
        let Some(pos) = line.find("answer") else {
            continue;
        };
        let mut open = &line[..pos];
        let mut close = &line[pos + "answer".len()..];
        if let Some(bracket) = open.rfind('[')
            && open.ends_with(']')
        {
            open = &open[..bracket];
        }
        if close.starts_with('[')
            && let Some(end_bracket) = close.find(']')
        {
            close = &close[end_bracket + 1..];
        }
        if !open.is_empty() && !close.is_empty() {
            out.push(ClozePattern {
                open: open.to_string(),
                close: close.to_string(),
            });
        }
    }
    out
}

fn primary_display_deck(decks: &[String], folder_deck: bool, deck_tags: &[String]) -> String {
    let Some(first) = decks.first() else {
        return "Ogólne".to_string();
    };
    if folder_deck {
        return first.clone();
    }
    for root in deck_tags {
        if first.len() > root.len() + 1
            && first.starts_with(root.as_str())
            && first.as_bytes()[root.len()] == b'/'
        {
            return first[root.len() + 1..].to_string();
        }
    }
    first.clone()
}

fn extract_vault_flashcards(
    vault: &mut Vault,
    index: &VaultIndex,
    weights: &Weights,
) -> Vec<ExtractedCard> {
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
        if is_ignored_folder(&fc.folders_to_ignore, path) {
            continue;
        }
        let Some(content) = vault.read_text(path) else {
            continue;
        };

        let page_level_tags: Vec<String> = index.note(path).map(page_tags).unwrap_or_default();

        let drafts = extract_cards_from_note(path, &content, &page_level_tags, &fc, weights);
        let deck_tags = effective_deck_tags(&fc);
        for draft in drafts {
            let deck = primary_display_deck(&draft.decks, draft.folder_deck, &deck_tags);
            let base_key = format!("{path}\0{}\0{}", draft.front, draft.back);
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
                deck,
                decks: draft.decks,
                folder_deck: draft.folder_deck,
                front: draft.front,
                back: draft.back,
                page_id: path.clone(),
                note_state: draft.note_state,
            });
        }
    }

    out
}

fn split_note_lines(content: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = content.lines().collect();
    if let Some(first) = lines.first_mut() {
        *first = first.strip_prefix('\u{FEFF}').unwrap_or(first);
    }
    lines
}

/// Mask inline code spans, `%%comments%%`, `<!-- html comments -->`, and `$...$` / `$$...$$`
/// math spans with equal-byte-length ASCII spaces so byte offsets remain 1-to-1 with `line`.
fn mask_non_card_spans(line: &str) -> String {
    let masked = mask_inline_code(line);
    let math_spans = find_math_spans(&masked);
    if math_spans.is_empty() {
        return masked;
    }
    let mut bytes = masked.into_bytes();
    for span in math_spans {
        let end = span.to.min(bytes.len());
        for b in &mut bytes[span.from..end] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| line.to_string())
}

fn anki_prefix_len(b: &[u8]) -> Option<usize> {
    let mut i = 0;
    if i < b.len() && (b[i] == b'c' || b[i] == b'C') {
        i += 1;
    }
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == digits_start || i + 2 > b.len() || &b[i..i + 2] != b"::" {
        return None;
    }
    Some(i + 2)
}

fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from + needle.len() > haystack.len() {
        return None;
    }
    let first = needle[0];
    let limit = haystack.len() - needle.len();
    let mut i = from;
    while i <= limit {
        if haystack[i] == first && &haystack[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Replace `{{[cC]?\d+::.*?}}` spans with equal-length ASCII spaces so Anki cloze `::` is never
/// mistaken for a single-line flashcard separator.
fn blank_anki_clozes_bytes(src: &[u8]) -> Vec<u8> {
    let mut out = src.to_vec();
    let mut i = 0;
    while let Some(pos) = find_bytes(src, b"{{", i) {
        if let Some(pref) = anki_prefix_len(&src[pos + 2..])
            && let Some(close) = find_bytes(src, b"}}", pos + 2 + pref)
        {
            for slot in &mut out[pos..close + 2] {
                *slot = b' ';
            }
            i = close + 2;
            continue;
        }
        i = pos + 1;
    }
    out
}

fn is_property_line(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut start = 0;
    while start < bytes.len() && bytes[start].is_ascii_whitespace() {
        start += 1;
    }
    let Some(colon_abs) = find_bytes(bytes, b"::", start) else {
        return false;
    };
    let key_bytes = &bytes[start..colon_abs];
    if key_bytes.is_empty()
        || key_bytes
            .iter()
            .any(|&b| b.is_ascii_whitespace() || b == b':')
    {
        return false;
    }
    let after = &bytes[colon_abs + 2..];
    if !after.is_empty() && !after[0].is_ascii_whitespace() {
        return false;
    }
    if key_bytes.len() == 1 && matches!(key_bytes[0], b'-' | b'*' | b'+') {
        return false;
    }
    !(key_bytes.len() >= 2
        && matches!(key_bytes[key_bytes.len() - 1], b'.' | b')')
        && key_bytes[..key_bytes.len() - 1]
            .iter()
            .all(u8::is_ascii_digit))
}

fn is_atx_heading(line: &str) -> bool {
    let trimmed = line.trim_start();
    let bytes = trimmed.as_bytes();
    let mut hashes = 0;
    while hashes < bytes.len() && bytes[hashes] == b'#' {
        hashes += 1;
    }
    (1..=6).contains(&hashes)
        && (hashes == bytes.len() || bytes[hashes] == b' ' || bytes[hashes] == b'\t')
}

fn is_display_math_open(trimmed: &str) -> bool {
    if let Some(rest) = trimmed.strip_prefix("$$") {
        !rest.contains("$$")
    } else {
        false
    }
}

fn is_tag_break(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'#' | b'[' | b']' | b'(' | b')' | b',' | b';' | b'!' | b'?' | b'"' | b'\''
        )
}

/// Extract all `#tags` (lowercased, without `#`) from `line` outside inline code, comments, and math.
fn tags_in_line(line: &str, masked: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = masked.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let prev_ok = i == 0
                || bytes[i - 1].is_ascii_whitespace()
                || matches!(bytes[i - 1], b'(' | b'[' | b',' | b';');
            if prev_ok {
                let mut end = i + 1;
                while end < bytes.len() && !is_tag_break(bytes[end]) {
                    end += 1;
                }
                if end > i + 1 && line.is_char_boundary(i + 1) && line.is_char_boundary(end) {
                    let raw = line[i + 1..end].trim_end_matches(['.', ':', '/']);
                    let t = raw.to_lowercase();
                    if !t.is_empty() && !t.bytes().all(|b| b.is_ascii_digit()) {
                        out.push(t);
                    }
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// True when `line` contains only flashcard deck tags (and whitespace), e.g. `#fiszki/hiszpański/liczby`.
fn is_standalone_deck_tag_line(line: &str, masked: &str, deck_tags: &[String]) -> bool {
    let trimmed = masked.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut any = false;
    for tok in trimmed.split_whitespace() {
        let Some(after_hash) = tok.strip_prefix('#') else {
            return false;
        };
        let clean = after_hash.trim_end_matches(['.', ':', '/']);
        if clean.is_empty() || !is_deck_tag(clean, deck_tags) {
            return false;
        }
        any = true;
    }
    let _ = line;
    any
}

fn find_inline_separator(
    line: &str,
    masked: &str,
    inline_seps: &[InlineSep],
) -> Option<(usize, usize, bool)> {
    if is_property_line(line) || line.trim_start().starts_with("<!--SR:") {
        return None;
    }
    let raw_bytes = line.as_bytes();
    let masked_bytes = masked.as_bytes();
    let has_braces = find_bytes(raw_bytes, b"{{", 0).is_some();
    let raw_cow;
    let masked_cow;
    let (raw_scan, masked_scan): (&[u8], &[u8]) = if has_braces {
        raw_cow = blank_anki_clozes_bytes(raw_bytes);
        masked_cow = blank_anki_clozes_bytes(masked_bytes);
        (&raw_cow, &masked_cow)
    } else {
        (raw_bytes, masked_bytes)
    };

    for s in inline_seps {
        let sb = s.sep.as_bytes();
        if let Some(at) = find_bytes(raw_scan, sb, 0)
            && at + sb.len() <= masked_scan.len()
            && &masked_scan[at..at + sb.len()] == sb
        {
            return Some((at, sb.len(), s.reversed));
        }
    }
    None
}

fn parse_deletion_inside(inner: &str, is_anki: bool) -> (String, usize, Option<String>) {
    let sep = if is_anki { "::" } else { ";;" };
    let (number, rest) = if is_anki {
        let b = inner.as_bytes();
        if let Some(pref) = anki_prefix_len(b)
            && pref < b.len()
        {
            let digits_start = usize::from(b[0] == b'c' || b[0] == b'C');
            let n = inner[digits_start..pref - 2].parse::<usize>().unwrap_or(0);
            (n, &inner[pref..])
        } else {
            (0, inner)
        }
    } else {
        let b = inner.as_bytes();
        let mut i = 0;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i > 0 && i + 2 < b.len() && &b[i..i + 2] == b";;" {
            let n = inner[..i].parse::<usize>().unwrap_or(0);
            (n, &inner[i + 2..])
        } else {
            (0, inner)
        }
    };
    if let Some(h) = rest.find(sep) {
        (
            rest[..h].to_string(),
            number,
            Some(rest[h + sep.len()..].to_string()),
        )
    } else {
        (rest.to_string(), number, None)
    }
}

fn deletions_in_line(
    line: &str,
    masked: &str,
    fc: &FlashcardsConfig,
    custom_patterns: &[ClozePattern],
) -> Vec<ClozeDeletion> {
    let mut out = Vec::new();
    if !(fc.cloze_highlights
        || fc.cloze_bold
        || fc.cloze_curly
        || !custom_patterns.is_empty()
        || line.contains("{{"))
    {
        return out;
    }
    let scan = masked.as_bytes();

    let mut delimited = |open: &str, close: &str| {
        let ob = open.as_bytes();
        let cb = close.as_bytes();
        let mut at = 0;
        while let Some(a) = find_bytes(scan, ob, at) {
            let Some(z) = find_bytes(scan, cb, a + ob.len() + 1) else {
                break;
            };
            let inner_start = a + ob.len();
            if line.is_char_boundary(a)
                && line.is_char_boundary(inner_start)
                && line.is_char_boundary(z)
                && line.is_char_boundary(z + cb.len())
            {
                let (answer, number, hint) = parse_deletion_inside(&line[inner_start..z], false);
                if !answer.trim().is_empty() {
                    out.push(ClozeDeletion {
                        from: a,
                        to: z + cb.len(),
                        answer,
                        number,
                        hint,
                    });
                }
            }
            at = z + cb.len();
        }
    };

    if fc.cloze_highlights {
        delimited("==", "==");
    }
    if fc.cloze_bold {
        delimited("**", "**");
    }
    for pat in custom_patterns {
        delimited(&pat.open, &pat.close);
    }

    let mut at = 0;
    while let Some(a) = find_bytes(scan, b"{{", at) {
        let Some(z) = find_bytes(scan, b"}}", a + 2) else {
            break;
        };
        if line.is_char_boundary(a + 2) && line.is_char_boundary(z) {
            let inner = &line[a + 2..z];
            let ib = inner.as_bytes();
            if let Some(pref) = anki_prefix_len(ib)
                && pref < ib.len()
            {
                let (answer, number, hint) = parse_deletion_inside(inner, true);
                if !answer.trim().is_empty() {
                    out.push(ClozeDeletion {
                        from: a,
                        to: z + 2,
                        answer,
                        number,
                        hint,
                    });
                }
            } else if fc.cloze_curly
                && !(ib.starts_with(b"cloze")
                    && ib
                        .get(5)
                        .is_some_and(|&c| c.is_ascii_whitespace() || c == b':'))
            {
                let (answer, number, hint) = parse_deletion_inside(inner, false);
                if !answer.trim().is_empty() {
                    out.push(ClozeDeletion {
                        from: a,
                        to: z + 2,
                        answer,
                        number,
                        hint,
                    });
                }
            }
        }
        at = z + 2;
    }

    out.sort_by_key(|d| d.from);
    let mut kept = Vec::with_capacity(out.len());
    let mut stop = 0;
    for d in out {
        if d.from >= stop {
            stop = d.to;
            kept.push(d);
        }
    }
    kept
}

struct DeckScanRules<'a> {
    fc: &'a FlashcardsConfig,
    deck_tags: &'a [String],
    inline_seps: &'a [InlineSep],
    custom_patterns: &'a [ClozePattern],
}

fn find_deck_cards(
    lines: &[&str],
    masked_lines: &[String],
    from: usize,
    skip: &HashSet<usize>,
    rules: &DeckScanRules<'_>,
) -> Vec<FoundCard> {
    let fc = rules.fc;
    let deck_tags = rules.deck_tags;
    let inline_seps = rules.inline_seps;
    let custom_patterns = rules.custom_patterns;
    let mut found = Vec::new();
    let n = lines.len();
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
    let end_marker = fc.multiline_end_marker.trim();

    let mut kind: Option<FoundKind> = None;
    let mut first = from;
    let mut count = 0usize;

    let close = |found: &mut Vec<FoundCard>,
                 kind: &mut Option<FoundKind>,
                 count: &mut usize,
                 first: usize,
                 last_opt: Option<usize>| {
        if let Some(k) = *kind
            && *count > 0
            && let Some(mut last) = last_opt
            && last >= first
        {
            while last > first && lines[last].trim().is_empty() {
                last -= 1;
            }
            found.push(FoundCard {
                kind: k,
                first,
                last,
                inline_sep: None,
            });
        }
        *kind = None;
        *count = 0;
    };

    let mut i = from;
    while i < n {
        let line = lines[i];
        let masked = &masked_lines[i];
        let trimmed = line.trim();

        if skip.contains(&i)
            || is_property_line(line)
            || (!end_marker.is_empty() && trimmed == end_marker)
        {
            close(&mut found, &mut kind, &mut count, first, i.checked_sub(1));
            first = i + 1;
            i += 1;
            continue;
        }

        if trimmed.is_empty() {
            if kind.is_some() && !end_marker.is_empty() {
                count += 1;
            } else {
                close(&mut found, &mut kind, &mut count, first, i.checked_sub(1));
                first = i + 1;
            }
            i += 1;
            continue;
        }

        if trimmed.starts_with("<!--") && !trimmed.starts_with("<!--SR:") {
            close(&mut found, &mut kind, &mut count, first, i.checked_sub(1));
            while i < n && !lines[i].contains("-->") {
                i += 1;
            }
            first = i + 1;
            i += 1;
            continue;
        }

        // ATX headings and standalone deck-tag lines separate paragraphs outside an open card.
        if kind.is_none()
            && (is_atx_heading(line) || is_standalone_deck_tag_line(line, masked, deck_tags))
        {
            close(&mut found, &mut kind, &mut count, first, i.checked_sub(1));
            first = i + 1;
            i += 1;
            continue;
        }

        if count == 0 {
            first = i;
        }
        count += 1;

        if let Some(open) = fence_open(line) {
            while i + 1 < n && !is_fence_close(lines[i + 1], &open) {
                i += 1;
                count += 1;
            }
            if i + 1 < n {
                i += 1;
                count += 1;
            }
            i += 1;
            continue;
        }

        if is_display_math_open(trimmed) {
            while i + 1 < n && !lines[i + 1].contains("$$") {
                i += 1;
                count += 1;
            }
            if i + 1 < n {
                i += 1;
                count += 1;
            }
            i += 1;
            continue;
        }

        if let Some((sep_at, sep_len, reversed)) = find_inline_separator(line, masked, inline_seps)
        {
            let mut last = i;
            if i + 1 < n && lines[i + 1].trim_start().starts_with("<!--SR:") {
                last = i + 1;
            }
            found.push(FoundCard {
                kind: if reversed {
                    FoundKind::Reversed
                } else {
                    FoundKind::Basic
                },
                first: i,
                last,
                inline_sep: Some((sep_at, sep_len)),
            });
            kind = None;
            count = 0;
            i = last + 1;
            first = i;
            continue;
        }

        if trimmed == ml_sep {
            if count > 1 && kind.is_none() {
                kind = Some(FoundKind::Multiline);
            }
        } else if trimmed == ml_rev_sep {
            if count > 1 && kind.is_none() {
                kind = Some(FoundKind::MultiReversed);
            }
        } else if kind.is_none() && !deletions_in_line(line, masked, fc, custom_patterns).is_empty()
        {
            kind = Some(FoundKind::Cloze);
        }

        i += 1;
    }

    close(&mut found, &mut kind, &mut count, first, n.checked_sub(1));
    found
}

fn sr_comment_span(line: &str) -> Option<(usize, usize)> {
    let bytes = line.as_bytes();
    let start = find_bytes(bytes, b"<!--SR:", 0)?;
    let stop = find_bytes(bytes, b"-->", start + 7)?;
    Some((start, stop + 3))
}

fn parse_sr_segments(line: &str) -> Vec<String> {
    let Some((start, end)) = sr_comment_span(line) else {
        return Vec::new();
    };
    let inner = &line[start + 7..end - 3];
    inner
        .split('!')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn strip_sr_comment_owned(line: &str) -> String {
    let Some((start, end)) = sr_comment_span(line) else {
        return line.to_string();
    };
    let mut before = &line[..start];
    let after = &line[end..];
    if let Some(stripped) = before.strip_suffix(' ') {
        before = stripped;
    }
    let mut out = String::with_capacity(before.len() + after.len());
    out.push_str(before);
    out.push_str(after);
    out
}

fn memory_from_sm2(w: &Weights, ease: f64, interval: f64) -> (f64, f64) {
    let sm2_scale = w[8].exp() * (((1.0 - 0.9) * w[10]).exp() - 1.0);
    let s = interval.max(0.01);
    let d = (11.0 - (ease - 1.0) / (sm2_scale * s.powf(-w[9]))).clamp(1.0, 10.0);
    (s, d)
}

fn parse_sr_segment_state(segment: &str, weights: &Weights) -> Option<StoredCardState> {
    if let Some(rest) = segment.strip_prefix("fsrs,") {
        let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
        let due_raw = parts.first().copied().unwrap_or("");
        let due_prefix = due_raw.get(..10)?;
        let due_date = parse_iso_date(due_prefix)?;
        let state_num = parts
            .get(4)
            .and_then(|s| s.parse::<f64>().ok())
            .map(|x| x.floor() as i32)
            .unwrap_or(2);
        if state_num == 0 {
            return None;
        }
        let interval_days = parts
            .get(1)
            .and_then(|s| s.parse::<f64>().ok())
            .map(|x| x.floor().max(0.0) as u32)
            .unwrap_or(1);
        let mut stability = parts
            .get(2)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|x| x.is_finite() && *x > 0.0)
            .unwrap_or_else(|| f64::from(interval_days.max(1)));
        if stability <= 0.0 {
            stability = f64::from(interval_days.max(1));
        }
        let difficulty = parts
            .get(3)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|x| x.is_finite() && *x > 0.0)
            .unwrap_or(5.0)
            .clamp(1.0, 10.0);
        let reps = parts
            .get(5)
            .and_then(|s| s.parse::<f64>().ok())
            .map(|x| x.floor().max(1.0) as u32)
            .unwrap_or(1);
        let last_date = parts
            .get(8)
            .and_then(|s| s.get(..10))
            .and_then(parse_iso_date)
            .or_else(|| add_days(due_date, -i64::from(interval_days)))
            .unwrap_or(due_date);
        return Some(StoredCardState {
            stability,
            difficulty,
            interval_days,
            reps,
            due_date: iso_date(due_date),
            last_review_date: iso_date(last_date),
        });
    }

    // SM-2 format: `YYYY-MM-DD,interval,ease` (e.g. `2026-12-10,4,250`).
    let mut parts = segment.split(',').map(str::trim);
    let due_text = parts.next().unwrap_or("");
    if due_text == "2000-01-01" {
        return None;
    }
    let due_date = parse_iso_date(due_text)?;
    let interval_days = parts
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .map(|x| x.floor().max(0.0) as u32)
        .unwrap_or(1);
    let mut ease = parts
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|x| x.is_finite() && *x > 0.0)
        .unwrap_or(250.0)
        / 100.0;
    if !ease.is_finite() || ease <= 0.0 {
        ease = 2.5;
    }
    let (stability, difficulty) = memory_from_sm2(weights, ease, f64::from(interval_days));
    let reps = ((f64::from(interval_days) + 1.0).log2().round().max(1.0)) as u32;
    let last_date = add_days(due_date, -i64::from(interval_days)).unwrap_or(due_date);
    Some(StoredCardState {
        stability,
        difficulty,
        interval_days,
        reps,
        due_date: iso_date(due_date),
        last_review_date: iso_date(last_date),
    })
}

fn split_trailing_block_id(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let end_non_ws = line.trim_end().len();
    let mut id_start = end_non_ws;
    while id_start > 0 {
        let b = bytes[id_start - 1];
        if b.is_ascii_alphanumeric() || b == b'-' {
            id_start -= 1;
        } else {
            break;
        }
    }
    if id_start == end_non_ws || id_start == 0 || bytes[id_start - 1] != b'^' {
        return None;
    }
    let caret = id_start - 1;
    if caret == 0 || !bytes[caret - 1].is_ascii_whitespace() {
        return None;
    }
    let mut ws_start = caret;
    while ws_start > 0 && bytes[ws_start - 1].is_ascii_whitespace() {
        ws_start -= 1;
    }
    Some((&line[..ws_start], &line[ws_start..]))
}

fn is_list_marker_line(line: &str) -> bool {
    let b = line.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1].is_ascii_whitespace() {
        return true;
    }
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    i > 0 && i + 1 < b.len() && matches!(b[i], b'.' | b')') && b[i + 1].is_ascii_whitespace()
}

fn strip_leading_list_marker(line: &str) -> &str {
    let b = line.as_bytes();
    if b.len() >= 2 && matches!(b[0], b'-' | b'*' | b'+') && b[1].is_ascii_whitespace() {
        let mut i = 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i + 3 < b.len()
            && b[i] == b'['
            && let Some(ch) = line[i + 1..].chars().next()
        {
            let close = i + 1 + ch.len_utf8();
            if close < b.len()
                && b[close] == b']'
                && close + 1 < b.len()
                && b[close + 1].is_ascii_whitespace()
            {
                let mut j = close + 1;
                while j < b.len() && b[j].is_ascii_whitespace() {
                    j += 1;
                }
                return &line[j..];
            }
        }
        return &line[i..];
    }
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i + 1 < b.len() && matches!(b[i], b'.' | b')') && b[i + 1].is_ascii_whitespace() {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        return &line[j..];
    }
    line
}

fn dedent_lines(texts: &[String]) -> Vec<String> {
    if texts.len() == 1 {
        let line = &texts[0];
        let trimmed = line.trim_start_matches([' ', '\t']);
        return vec![strip_leading_list_marker(trimmed).to_string()];
    }
    let mut indent: Option<usize> = None;
    for t in texts {
        if !t.trim().is_empty() {
            let w = t
                .as_bytes()
                .iter()
                .take_while(|&&b| b == b' ' || b == b'\t')
                .count();
            indent = Some(indent.map_or(w, |cur| cur.min(w)));
        }
    }
    let ind = indent.unwrap_or(0);
    let mut items = 0usize;
    for t in texts {
        let sliced = t.get(ind..).unwrap_or("");
        if is_list_marker_line(sliced) {
            items += 1;
        }
    }
    texts
        .iter()
        .enumerate()
        .map(|(idx, t)| {
            let mut line = t.get(ind..).unwrap_or("");
            if idx == 0 && items <= 1 {
                line = strip_leading_list_marker(line);
            }
            line.to_string()
        })
        .collect()
}

fn strip_deck_tags_from_line(line: &str, deck_tags: &[String]) -> String {
    if !line.contains('#') {
        return line.to_string();
    }
    let masked = mask_non_card_spans(line);
    let mb = masked.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < mb.len() {
        if mb[i] == b'#' {
            let prev_ok = i == 0
                || mb[i - 1].is_ascii_whitespace()
                || matches!(mb[i - 1], b'(' | b'[' | b',' | b';');
            if prev_ok {
                let mut end = i + 1;
                while end < mb.len() && !is_tag_break(mb[end]) {
                    end += 1;
                }
                if end > i + 1 && line.is_char_boundary(i + 1) && line.is_char_boundary(end) {
                    let raw = line[i + 1..end].trim_end_matches(['.', ':', '/']);
                    let lower = raw.to_lowercase();
                    if is_tag_under(&lower, deck_tags) || lower == "card" {
                        if out.as_bytes().last().is_some_and(u8::is_ascii_whitespace) {
                            out.pop();
                        }
                        i = end;
                        continue;
                    }
                }
                out.push_str(&line[i..end]);
                i = end;
                continue;
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn clean_card_lines(texts: &[String], deck_tags: &[String]) -> String {
    let mut out = Vec::new();
    for t in dedent_lines(texts) {
        if is_property_line(&t) {
            continue;
        }
        let mut line = if sr_comment_span(&t).is_some() {
            strip_sr_comment_owned(&t)
        } else {
            t
        };
        if line.contains('^')
            && let Some((body, _)) = split_trailing_block_id(&line)
        {
            line = body.to_string();
        }
        if line.contains('#') {
            line = strip_deck_tags_from_line(&line, deck_tags);
        }
        out.push(line.trim_end().to_string());
    }
    while out.last().is_some_and(|s| s.trim().is_empty()) {
        out.pop();
    }
    let start = out
        .iter()
        .position(|s| !s.trim().is_empty())
        .unwrap_or(out.len());
    let joined = out[start..].join("\n");
    if out.len().saturating_sub(start) == 1 {
        joined.trim().to_string()
    } else {
        joined
    }
}

fn leading_deck_tag(line: &str, deck_tags: &[String]) -> Option<(String, String)> {
    let stripped = strip_leading_list_marker(line.trim_start());
    let after_hash = stripped.strip_prefix('#')?;
    let end = after_hash
        .as_bytes()
        .iter()
        .position(|&b| is_tag_break(b))
        .unwrap_or(after_hash.len());
    if end == 0 || !after_hash.is_char_boundary(end) {
        return None;
    }
    let raw = after_hash[..end].trim_end_matches(['.', ':', '/']);
    let lower = raw.to_lowercase();
    if is_tag_under(&lower, deck_tags) {
        let rest = after_hash[end..].trim_start().to_string();
        Some((lower, rest))
    } else {
        None
    }
}

fn render_cloze_front(
    texts: &[String],
    fc: &FlashcardsConfig,
    custom_patterns: &[ClozePattern],
    wanted: impl Fn(&ClozeDeletion, usize) -> bool,
) -> (Vec<String>, Vec<String>) {
    let mut out_lines = Vec::with_capacity(texts.len());
    let mut answers = Vec::new();
    let mut ordinal = 0usize;
    for t in texts {
        let masked = mask_non_card_spans(t);
        let ds = deletions_in_line(t, &masked, fc, custom_patterns);
        if ds.is_empty() {
            out_lines.push(t.clone());
            continue;
        }
        let mut built = String::with_capacity(t.len() + 16);
        let mut at = 0usize;
        for d in &ds {
            ordinal += 1;
            built.push_str(&t[at..d.from]);
            if wanted(d, ordinal) {
                answers.push(d.answer.trim().to_string());
                if let Some(ref hint) = d.hint
                    && !hint.trim().is_empty()
                {
                    built.push('[');
                    built.push_str(hint.trim());
                    built.push(']');
                } else {
                    built.push_str("[…]");
                }
            } else {
                built.push_str(&d.answer);
            }
            at = d.to;
        }
        built.push_str(&t[at..]);
        out_lines.push(built);
    }
    (out_lines, answers)
}

fn extract_frontmatter_tags(lines: &[&str], body_start: usize) -> Vec<String> {
    if body_start < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut in_tags_list = false;
    for &line in &lines[1..body_start - 1] {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if in_tags_list {
            if let Some(item) = trimmed.strip_prefix("- ") {
                let clean = item
                    .trim()
                    .trim_matches(|c| c == '"' || c == '\'')
                    .trim_start_matches('#')
                    .to_lowercase();
                if !clean.is_empty() && !out.contains(&clean) {
                    out.push(clean);
                }
                continue;
            }
            if !line.starts_with(' ') && !line.starts_with('\t') {
                in_tags_list = false;
            }
        }
        if let Some((key, val)) = trimmed.split_once(':') {
            let key_lower = key.trim().to_ascii_lowercase();
            if key_lower == "tags" || key_lower == "tag" {
                let val_trim = val.trim();
                if val_trim.is_empty() {
                    in_tags_list = true;
                } else {
                    let inner = val_trim
                        .strip_prefix('[')
                        .and_then(|s| s.strip_suffix(']'))
                        .unwrap_or(val_trim);
                    for part in inner.split([',', ' ', '\t']) {
                        let clean = part
                            .trim()
                            .trim_matches(|c| c == '"' || c == '\'')
                            .trim_start_matches('#')
                            .to_lowercase();
                        if !clean.is_empty() && !out.contains(&clean) {
                            out.push(clean);
                        }
                    }
                }
            }
        }
    }
    out
}

fn parse_tags_property_line(line: &str) -> Vec<String> {
    let Some((key, val)) = line.trim().split_once("::") else {
        return Vec::new();
    };
    if !key.trim().eq_ignore_ascii_case("tags") {
        return Vec::new();
    }
    val.split([',', ' ', '\t'])
        .map(|part| {
            part.trim()
                .trim_matches(|c| c == '"' || c == '\'' || c == '[' || c == ']')
                .trim_start_matches('#')
                .to_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn render_logseq_clozes(text: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(text.len());
    let mut answers = Vec::new();
    let mut at = 0usize;
    while let Some(rel) = text[at..].find("{{cloze") {
        let start = at + rel;
        let after_kw = start + 7;
        let bytes = text.as_bytes();
        if after_kw >= bytes.len() || !bytes[after_kw].is_ascii_whitespace() {
            out.push_str(&text[at..after_kw]);
            at = after_kw;
            continue;
        }
        let mut inner_start = after_kw;
        while inner_start < bytes.len() && bytes[inner_start].is_ascii_whitespace() {
            inner_start += 1;
        }
        let Some(close_rel) = text[inner_start..].find("}}") else {
            break;
        };
        let close = inner_start + close_rel;
        out.push_str(&text[at..start]);
        let inner = &text[inner_start..close];
        let (answer, cue) = match inner.rfind("\\\\") {
            Some(pos) => (&inner[..pos], Some(&inner[pos + 2..])),
            None => (inner, None),
        };
        answers.push(answer.trim().to_string());
        if let Some(c) = cue
            && !c.trim().is_empty()
        {
            out.push('(');
            out.push_str(c.trim());
            out.push(')');
        } else {
            out.push_str("[…]");
        }
        at = close + 2;
    }
    out.push_str(&text[at..]);
    (out, answers)
}

fn extract_logseq_cards(
    lines: &[&str],
    masked_lines: &[String],
    from: usize,
    deck_tags: &[String],
    weights: &Weights,
) -> (Vec<ParsedCardDraft>, HashSet<usize>) {
    let mut drafts = Vec::new();
    let mut skip = HashSet::new();
    let n = lines.len();
    let mut i = from;

    while i < n {
        let line = lines[i];
        let trimmed = line.trim();

        if let Some(open) = fence_open(line) {
            i += 1;
            while i < n && !is_fence_close(lines[i], &open) {
                i += 1;
            }
            i += 1;
            continue;
        }
        if is_display_math_open(trimmed) {
            i += 1;
            while i < n && !lines[i].contains("$$") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if trimmed.starts_with("<!--") && !trimmed.starts_with("<!--SR:") {
            while i < n && !lines[i].contains("-->") {
                i += 1;
            }
            i += 1;
            continue;
        }

        let is_bullet = is_list_marker_line(trimmed);
        let tags = tags_in_line(line, &masked_lines[i]);
        let has_card_tag = tags.iter().any(|t| t == "card")
            || masked_lines[i].to_lowercase().contains("#[[card]]");

        if is_bullet && has_card_tag {
            let base_indent = leading_indent_width(line);
            let mut own_end = i;
            let mut last = i;
            let mut in_children = false;
            let mut j = i + 1;
            while j < n {
                let child = lines[j];
                if child.trim().is_empty() {
                    break;
                }
                if leading_indent_width(child) <= base_indent {
                    break;
                }
                if is_list_marker_line(child.trim()) {
                    in_children = true;
                }
                if !in_children {
                    own_end = j;
                }
                last = j;
                j += 1;
            }

            let mut props: HashMap<String, String> = HashMap::new();
            for &block_line in &lines[i..=last] {
                let bt = block_line.trim();
                if is_property_line(bt)
                    && let Some((k, v)) = bt.split_once("::")
                {
                    props.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }

            let own_lines: Vec<String> = lines[i..=own_end]
                .iter()
                .map(|l| l.replace("#[[card]]", "").replace("#[[Card]]", ""))
                .collect();
            let child_lines: Vec<String> = if own_end < last {
                lines[own_end + 1..=last]
                    .iter()
                    .map(|&l| l.to_string())
                    .collect()
            } else {
                Vec::new()
            };

            let raw_front = clean_card_lines(&own_lines, deck_tags);
            let raw_back = clean_card_lines(&child_lines, deck_tags);
            let (front, cloze_answers) = render_logseq_clozes(&raw_front);
            let back = if !cloze_answers.is_empty() {
                let joined_answers = cloze_answers.join(", ");
                if raw_back.is_empty() {
                    joined_answers
                } else {
                    format!("{joined_answers}\n\n{raw_back}")
                }
            } else {
                raw_back
            };

            if !front.is_empty() && !back.is_empty() {
                for line_idx in i..=last {
                    skip.insert(line_idx);
                }
                let mut decks = vec!["card".to_string()];
                for t in tags {
                    if t != "card" && !decks.contains(&t) {
                        decks.push(t);
                    }
                }
                let note_state = parse_logseq_props_state(&props, weights);
                drafts.push(ParsedCardDraft {
                    line: i,
                    sibling: 0,
                    front,
                    back,
                    decks,
                    folder_deck: false,
                    note_state,
                });
                i = last + 1;
                continue;
            }
        }

        i += 1;
    }

    (drafts, skip)
}

fn parse_logseq_props_state(
    props: &HashMap<String, String>,
    weights: &Weights,
) -> Option<StoredCardState> {
    if let Some(fsrs) = props.get("card-fsrs")
        && let Some(st) = parse_sr_segment_state(&format!("fsrs,{fsrs}"), weights)
    {
        return Some(st);
    }
    let repeats = props
        .get("card-repeats")
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    if repeats < 1.0 {
        return None;
    }
    let next_sched = props
        .get("card-next-schedule")
        .and_then(|s| s.get(..10))
        .and_then(parse_iso_date)?;
    let interval_days = props
        .get("card-last-interval")
        .and_then(|s| s.parse::<f64>().ok())
        .map(|x| x.round().max(0.0) as u32)
        .unwrap_or(1);
    let ease = props
        .get("card-ease-factor")
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|x| x.is_finite() && *x > 0.0)
        .unwrap_or(2.5);
    let (stability, difficulty) = memory_from_sm2(weights, ease, f64::from(interval_days));
    let last_date = props
        .get("card-last-reviewed")
        .and_then(|s| s.get(..10))
        .and_then(parse_iso_date)
        .or_else(|| add_days(next_sched, -i64::from(interval_days)))
        .unwrap_or(next_sched);
    Some(StoredCardState {
        stability,
        difficulty,
        interval_days,
        reps: repeats.floor().max(1.0) as u32,
        due_date: iso_date(next_sched),
        last_review_date: iso_date(last_date),
    })
}

fn extract_cards_from_note(
    path: &str,
    content: &str,
    indexed_page_tags: &[String],
    fc: &FlashcardsConfig,
    weights: &Weights,
) -> Vec<ParsedCardDraft> {
    let lines = split_note_lines(content);
    if lines.is_empty() {
        return Vec::new();
    }
    let from = skip_frontmatter(&lines);
    let deck_tags = effective_deck_tags(fc);
    let ignored_tags: Vec<String> = fc
        .tags_to_ignore
        .iter()
        .map(|t| t.trim().trim_start_matches('#').to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    let mut page_level_tags: Vec<String> = extract_frontmatter_tags(&lines, from);
    for t in indexed_page_tags {
        let lower = t.trim().trim_start_matches('#').to_lowercase();
        if !lower.is_empty() && !page_level_tags.contains(&lower) {
            page_level_tags.push(lower);
        }
    }

    let masked_lines: Vec<String> = lines.iter().map(|l| mask_non_card_spans(l)).collect();

    // Check ignored tags in page-level tags.
    if page_level_tags
        .iter()
        .any(|t| is_ignored_tag(t, &ignored_tags))
    {
        return Vec::new();
    }

    // Scan body outside code fences / HTML comments / display math for ignored tags and deck tags.
    let mut front_decks: Vec<String> = page_level_tags
        .iter()
        .filter(|t| is_deck_tag(t, &deck_tags))
        .cloned()
        .collect();
    let mut has_body_deck_tag = false;
    {
        let mut i = from;
        while i < lines.len() {
            let line = lines[i];
            let trimmed = line.trim();
            if let Some(open) = fence_open(line) {
                i += 1;
                while i < lines.len() && !is_fence_close(lines[i], &open) {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if is_display_math_open(trimmed) {
                i += 1;
                while i < lines.len() && !lines[i].contains("$$") {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if trimmed.starts_with("<!--") && !trimmed.starts_with("<!--SR:") {
                while i < lines.len() && !lines[i].contains("-->") {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if is_property_line(line) {
                for t in parse_tags_property_line(line) {
                    if is_ignored_tag(&t, &ignored_tags) {
                        return Vec::new();
                    }
                    if is_deck_tag(&t, &deck_tags) && !front_decks.contains(&t) {
                        front_decks.push(t);
                    }
                }
                i += 1;
                continue;
            }
            for t in tags_in_line(line, &masked_lines[i]) {
                if is_ignored_tag(&t, &ignored_tags) {
                    return Vec::new();
                }
                if is_deck_tag(&t, &deck_tags) {
                    has_body_deck_tag = true;
                }
            }
            i += 1;
        }
    }

    let (mut drafts, logseq_skip) =
        extract_logseq_cards(&lines, &masked_lines, from, &deck_tags, weights);

    let folder = paths::dirname(path);
    let folder_deck = fc.folders_as_decks && !folder.is_empty();
    let is_deck_note = folder_deck || !front_decks.is_empty() || has_body_deck_tag;
    if !is_deck_note {
        return drafts;
    }

    let inline_seps = inline_separators(fc);
    let custom_patterns = custom_cloze_patterns(fc);
    let rules = DeckScanRules {
        fc,
        deck_tags: &deck_tags,
        inline_seps: &inline_seps,
        custom_patterns: &custom_patterns,
    };
    let found = find_deck_cards(&lines, &masked_lines, from, &logseq_skip, &rules);

    let mut in_card = vec![false; lines.len()];
    for f in &found {
        for flag in &mut in_card[f.first..=f.last.min(lines.len().saturating_sub(1))] {
            *flag = true;
        }
    }

    // Collect non-card lines containing flashcard deck tags (outside fences/comments/math).
    let mut tag_lines: Vec<(usize, Vec<String>)> = Vec::new();
    let mut first_deck_tag: Option<String> = front_decks.first().cloned();
    {
        let mut i = from;
        while i < lines.len() {
            let line = lines[i];
            let trimmed = line.trim();
            if let Some(open) = fence_open(line) {
                i += 1;
                while i < lines.len() && !is_fence_close(lines[i], &open) {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if is_display_math_open(trimmed) {
                i += 1;
                while i < lines.len() && !lines[i].contains("$$") {
                    i += 1;
                }
                i += 1;
                continue;
            }
            if trimmed.starts_with("<!--") && !trimmed.starts_with("<!--SR:") {
                while i < lines.len() && !lines[i].contains("-->") {
                    i += 1;
                }
                i += 1;
                continue;
            }
            let card_tags: Vec<String> = tags_in_line(line, &masked_lines[i])
                .into_iter()
                .filter(|t| is_deck_tag(t, &deck_tags))
                .collect();
            if !card_tags.is_empty() {
                if first_deck_tag.is_none() {
                    first_deck_tag = card_tags.first().cloned();
                }
                if !in_card[i] {
                    tag_lines.push((i, card_tags));
                }
            }
            i += 1;
        }
    }

    let folder_decks = if folder_deck {
        Some(vec![folder.to_lowercase()])
    } else {
        None
    };
    let fallback_decks = vec![first_deck_tag.unwrap_or_else(|| deck_tags[0].clone())];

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

    for f in &found {
        let mut card_decks = if let Some(ref fd) = folder_decks {
            fd.clone()
        } else {
            tag_lines
                .iter()
                .rev()
                .find(|(line_idx, _)| *line_idx < f.first)
                .map(|(_, tags)| tags.clone())
                .unwrap_or_else(|| {
                    if !front_decks.is_empty() {
                        front_decks.clone()
                    } else {
                        fallback_decks.clone()
                    }
                })
        };

        // Locate scheduling comment `<!--SR:...-->` on the card's lines (preferring own line at end).
        let mut state_line = f.last;
        let mut state_own = false;
        let mut segments = Vec::new();
        if lines[f.last].trim_start().starts_with("<!--SR:") && f.last > f.first {
            state_own = true;
            segments = parse_sr_segments(lines[f.last]);
        } else {
            for idx in (f.first..=f.last).rev() {
                if let Some((cs, ce)) = sr_comment_span(lines[idx]) {
                    state_line = idx;
                    state_own =
                        lines[idx][..cs].trim().is_empty() && lines[idx][ce..].trim().is_empty();
                    segments = parse_sr_segments(lines[idx]);
                    break;
                }
            }
        }

        let mut sides: Vec<(String, String)> = Vec::new();
        match f.kind {
            FoundKind::Basic | FoundKind::Reversed => {
                if let Some((sep_at, sep_len)) = f.inline_sep {
                    let line = lines[f.first];
                    let q_raw = &line[..sep_at];
                    let a_raw = &line[sep_at + sep_len..];
                    let q_text = if let Some((lead_tag, rest)) = leading_deck_tag(q_raw, &deck_tags)
                    {
                        if !folder_deck {
                            card_decks = vec![lead_tag];
                        }
                        rest
                    } else {
                        q_raw.to_string()
                    };
                    let front = clean_card_lines(&[q_text], &deck_tags);
                    let back = clean_card_lines(&[a_raw.to_string()], &deck_tags);
                    if !front.is_empty() && !back.is_empty() {
                        sides.push((front.clone(), back.clone()));
                        if f.kind == FoundKind::Reversed {
                            sides.push((back, front));
                        }
                    }
                }
            }
            FoundKind::Multiline | FoundKind::MultiReversed => {
                let mut body: Vec<String> = Vec::new();
                for (idx, line) in lines.iter().enumerate().take(f.last + 1).skip(f.first) {
                    if !(state_own && idx == state_line) {
                        body.push((*line).to_string());
                    }
                }
                if let Some(first_line) = body.first()
                    && let Some((lead_tag, rest)) = leading_deck_tag(first_line, &deck_tags)
                {
                    if !folder_deck {
                        card_decks = vec![lead_tag];
                    }
                    body[0] = rest;
                }
                let mark = if f.kind == FoundKind::MultiReversed {
                    ml_rev_sep
                } else {
                    ml_sep
                };
                if let Some(split_idx) = body.iter().position(|t| t.trim() == mark) {
                    let qs = &body[..split_idx];
                    let as_ = if split_idx + 1 < body.len() {
                        &body[split_idx + 1..]
                    } else {
                        &[]
                    };
                    let front = clean_card_lines(qs, &deck_tags);
                    let back = clean_card_lines(as_, &deck_tags);
                    if !front.is_empty() && !back.is_empty() {
                        sides.push((front.clone(), back.clone()));
                        if f.kind == FoundKind::MultiReversed {
                            sides.push((back, front));
                        }
                    }
                }
            }
            FoundKind::Cloze => {
                let mut body: Vec<String> = Vec::new();
                for (idx, line) in lines.iter().enumerate().take(f.last + 1).skip(f.first) {
                    if !(state_own && idx == state_line) {
                        body.push((*line).to_string());
                    }
                }
                if let Some(first_line) = body.first()
                    && let Some((lead_tag, rest)) = leading_deck_tag(first_line, &deck_tags)
                {
                    if !folder_deck {
                        card_decks = vec![lead_tag];
                    }
                    body[0] = rest;
                }
                let mut all = Vec::new();
                let mut numbered = false;
                for t in &body {
                    let masked = mask_non_card_spans(t);
                    for d in deletions_in_line(t, &masked, fc, &custom_patterns) {
                        numbered = numbered || d.number > 0;
                        all.push(d);
                    }
                }
                if numbered {
                    let mut numbers: BTreeSet<usize> = BTreeSet::new();
                    for d in &all {
                        if d.number > 0 && d.number <= 100 {
                            numbers.insert(d.number);
                        }
                    }
                    for k in numbers {
                        let (front_lines, ans_list) =
                            render_cloze_front(&body, fc, &custom_patterns, |d, _| d.number == k);
                        let front = clean_card_lines(&front_lines, &deck_tags);
                        let back = clean_card_lines(&[ans_list.join(", ")], &deck_tags);
                        if !front.is_empty() && !back.is_empty() {
                            sides.push((front, back));
                        }
                    }
                } else {
                    let count = all.len().min(100);
                    for k in 1..=count {
                        let (front_lines, ans_list) =
                            render_cloze_front(&body, fc, &custom_patterns, |_, ord| ord == k);
                        let front = clean_card_lines(&front_lines, &deck_tags);
                        let back = clean_card_lines(&[ans_list.join(", ")], &deck_tags);
                        if !front.is_empty() && !back.is_empty() {
                            sides.push((front, back));
                        }
                    }
                }
            }
        }

        for (idx, (front, back)) in sides.into_iter().enumerate() {
            let note_state = segments
                .get(idx)
                .and_then(|seg| parse_sr_segment_state(seg, weights));
            drafts.push(ParsedCardDraft {
                line: f.first,
                sibling: idx,
                front,
                back,
                decks: card_decks.clone(),
                folder_deck,
                note_state,
            });
        }
    }

    drafts.sort_by_key(|d| (d.line, d.sibling));
    drafts
}

fn glob_matches(glob: &str, text: &str) -> bool {
    #[derive(Clone, Copy)]
    enum Tok {
        DoubleStar,
        Star,
        Quest,
        Lit(char),
    }
    let mut toks = Vec::new();
    let chars: Vec<char> = glob.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '*' {
            if i + 1 < chars.len() && chars[i + 1] == '*' {
                toks.push(Tok::DoubleStar);
                i += 2;
            } else {
                toks.push(Tok::Star);
                i += 1;
            }
        } else if chars[i] == '?' {
            toks.push(Tok::Quest);
            i += 1;
        } else {
            toks.push(Tok::Lit(chars[i]));
            i += 1;
        }
    }
    let tc: Vec<char> = text.chars().collect();
    let m = tc.len();
    let mut dp = vec![false; m + 1];
    dp[0] = true;
    for tok in &toks {
        let mut next = vec![false; m + 1];
        match *tok {
            Tok::DoubleStar => {
                let mut any = false;
                for j in 0..=m {
                    any = any || dp[j];
                    next[j] = any;
                }
            }
            Tok::Star => {
                for j in 0..=m {
                    if dp[j] {
                        next[j] = true;
                        let mut k = j;
                        while k < m && tc[k] != '/' {
                            k += 1;
                            next[k] = true;
                        }
                    }
                }
            }
            Tok::Quest => {
                for j in 0..m {
                    if dp[j] && tc[j] != '/' {
                        next[j + 1] = true;
                    }
                }
            }
            Tok::Lit(c) => {
                for j in 0..m {
                    if dp[j] && tc[j] == c {
                        next[j + 1] = true;
                    }
                }
            }
        }
        dp = next;
    }
    dp[m]
}

fn is_ignored_folder(folders: &[String], path: &str) -> bool {
    folders
        .iter()
        .any(|f| !f.is_empty() && (path.starts_with(f.as_str()) || glob_matches(f, path)))
}

fn skip_frontmatter(lines: &[&str]) -> usize {
    if lines.first().map(|l| l.trim()) != Some("---") {
        return 0;
    }
    for (idx, line) in lines.iter().enumerate().skip(1) {
        let trimmed = line.trim();
        if trimmed == "---" || trimmed == "..." {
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
    /// Tombstones of deleted habits (canonical IDs and folded names) so Markdown-discovered habits
    /// (`#nawyk` / `#habit` journal check-ins) never resurrect after deletion.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    deleted_ids: BTreeSet<String>,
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
    for h in &store.habits {
        if h.id == params.habit_id {
            store.deleted_ids.insert(h.id.clone());
            let key = fold_key(&h.name);
            if !key.is_empty() {
                store.deleted_ids.insert(format!("name:{key}"));
            }
        }
    }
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
        if store.deleted_ids.contains(&candidate.id)
            || store.deleted_ids.contains(&format!("name:{candidate_key}"))
        {
            continue;
        }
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
