//! Spaced-repetition flashcards (FSRS-6 via `brulion-fsrsfit` + review log + settings + parameter
//! fitting) and habit tracking persisted in `.brulion/habits.json` over `VaultFs` (plus Markdown
//! `habit::` / `nawyk::` discovery and optional Markdown export).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, Weak};

use brulion_dates::{
    Date, Now, Weekday, add_days, days_to, iso_date, parse_iso_date, sanitize_week_start,
};
use brulion_extensions::DataValue;
use brulion_extensions::blockedit::{
    Placement, block_line_text, insert_block_lines, plain_words, task_character,
};
use brulion_extensions::builtin::builtin_for;
use brulion_extensions::host::{
    BlockQuery, Host, HostError, InsertAt, PageQuery, Variant, VariantExt, VariantMap, vtext,
};
use brulion_extensions::notebookhost::{DryWrite, NotebookHost, Options as HostOptions};
use brulion_extensions::pageextension::page_tags;
use brulion_fsrsfit::{
    Memory, Options as FsrsFitOptions, Weights, default_weights, fit as fsrs_fit, is_log_path,
    next as fsrs_next,
};
use brulion_index::VaultIndex;
use brulion_markdown::frontmatter::{split_yaml_key_line, yaml_comment_start};
use brulion_markdown::lines::{doc_comment_ranges, fence_open, is_fence_close};
use brulion_markdown::properties::{frontmatter_properties, parse_property_value};
use brulion_markdown::types::{NoteMode, ParsedNote};
use brulion_markdown::value::Value;
use brulion_markdown::{
    Block, BlockKind, TaskStatus, VaultConfig as DialectConfig, block_id_at_end, find_frontmatter,
    find_math_spans, find_tags, is_encrypted_note_path, journal_date_from_path, mask_inline_code,
    parse_frontmatter, parse_note, set_task_status, status_char, status_from_checkbox,
};
use brulion_notebook::{
    append_block, build_index, dialect_config, encrypted_note_of, format_line_ref,
    journal_file_for, new_journal_text, notebook_weights, review_log,
};
use brulion_qt::simplified;
use brulion_qtjson::{JsonString, Value as QtJsonValue};
use brulion_text::{Eol, Line, fnv1a64_hex, fold_key, join_lines, split_lines};
use brulion_util::paths;
use brulion_vault::config::{FlashcardsConfig, normalize_flashcard_tags};
use brulion_vault::{ChangeSource, Vault, VaultClock, VaultFs, WriteOutcome};
use brulion_wasm_plugins::{
    WasmEngine, WasmLimits, WasmPlugin, WasmiEngine, WasmiModule, builtin_wasm_plugin,
    compile_module, is_wasm_plugin_folder, is_wasm_plugin_page, new_wasmi_engine,
};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::editor_extras::not_written;
use crate::ext_overlay::builtin_module_hash;
use crate::extensions_m9b::{ExtensionApproval, verify_extension_approval};
use crate::protocol::{
    FlashcardDayStats, FlashcardDeckSummary, FlashcardForecastDay, FlashcardItem,
    FlashcardOcclusion, FlashcardOcclusionImage, FlashcardOcclusionMask, FlashcardReviewParams,
    FlashcardReviewResult, FlashcardsDueResult, FlashcardsFitParams, FlashcardsFitResult,
    FlashcardsSaveOcclusionParams, FlashcardsSaveSettingsParams, FlashcardsSettingsDto,
    FlashcardsStatsResult, HabitEntry, HabitKind, HabitLogState, HabitScheduleKind,
    HabitSchedulePeriod, HabitStreakUnit, HabitsCreateParams, HabitsDeleteParams,
    HabitsDeleteResult, HabitsLogParams, HabitsSummaryResult, HabitsToggleParams,
    HabitsToggleResult, HabitsUpdateParams, RpcError, UiLanguage,
};
use crate::store_file::{
    Kept, STORE_CHANGED, StoreFile, Stored, UnreadStore, put_back_store, read_store,
    understand_store, with_newest, write_store, written,
};
use crate::unwritten::{on_disk, read_utf8_for_edit};
use crate::vault_ops::sync_vault_events;
use crate::workspace_tools::{conflict_original, is_any_conflict_copy};

const FLASHCARD_STATE_PREFIX: &str = "shell/flashcards/card/";
const FLASHCARD_REVIEWED_PREFIX: &str = "shell/flashcards/reviewed/";
const FLASHCARD_DAY_GRADES_PREFIX: &str = "shell/flashcards/grades/";
const HABITS_FILE: StoreFile = StoreFile {
    rel: ".brulion/habits.json",
    limit: 4 * 1024 * 1024,
};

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
    occlusion: Option<FlashcardOcclusion>,
    /// The index in the recall fork's `tracked_files.json` `items` of this card's side.
    tracked_item: Option<usize>,
    /// The state that item keeps.
    tracked_state: Option<StoredCardState>,
}

/// What a pass over the notebook's cards found.
struct Extraction {
    cards: Vec<ExtractedCard>,
    /// The pictures of deck notes masks can be drawn over.
    images: Vec<FlashcardOcclusionImage>,
    /// The recall fork's store, its path in the notebook and its text.
    tracked: Option<(String, tracked::Store)>,
}

/// The latest of the states the app keeps, the note's comment and the recall fork's store keep.
fn effective_card_state(vault: &Vault, card: &ExtractedCard) -> Option<StoredCardState> {
    let mut best = load_card_state(vault, &card.id);
    for candidate in [&card.note_state, &card.tracked_state]
        .into_iter()
        .flatten()
    {
        if best
            .as_ref()
            .is_none_or(|b| candidate.last_review_date.as_str() > b.last_review_date.as_str())
        {
            best = Some(candidate.clone());
        }
    }
    best
}

/// The local wall clock's offset from UTC in ms (rounded to the minute), from the clock's two
/// readings.
pub fn utc_offset_ms(now_local: DateTime, now_utc_ms: i64) -> i64 {
    let date = now_local.date();
    let days = parse_iso_date("1970-01-01").map_or(0, |epoch| days_to(epoch, date));
    let local_as_utc = days * 86_400_000
        + ((i64::from(now_local.hour()) * 60 + i64::from(now_local.minute())) * 60
            + i64::from(now_local.second()))
            * 1000;
    let diff = local_as_utc - now_utc_ms;
    (diff as f64 / 60_000.0).round() as i64 * 60_000
}

/// The local day of UTC ms.
fn local_date_of_ms(ms: i64, utc_offset_ms: i64) -> Option<Date> {
    let day = (ms + utc_offset_ms).div_euclid(86_400_000);
    add_days(parse_iso_date("1970-01-01")?, day)
}

/// A state of the recall fork's store as the app keeps states.
fn stored_state_of_tracked(
    item: &tracked::ItemState,
    weights: &Weights,
    utc_offset_ms: i64,
) -> Option<StoredCardState> {
    let (stability, difficulty) = match (item.stability, item.difficulty) {
        (Some(s), Some(d)) => (s, d),
        _ => memory_from_sm2(
            weights,
            item.ease.unwrap_or(250.0) / 100.0,
            f64::from(item.interval_days.max(1)),
        ),
    };
    let due = local_date_of_ms(item.due_ms, utc_offset_ms)?;
    let last = local_date_of_ms(item.last_ms, utc_offset_ms).unwrap_or(due);
    Some(StoredCardState {
        stability,
        difficulty,
        interval_days: item.interval_days.max(1),
        reps: item.reps.max(1),
        due_date: iso_date(due),
        last_review_date: iso_date(last),
    })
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
    utc_offset_ms: i64,
) -> FlashcardsDueResult {
    let today_iso = iso_date(today);
    let weights = notebook_weights(&vault.config().flashcards);
    let Extraction {
        cards: extracted,
        images: occlusion_images,
        ..
    } = extract_vault_flashcards(vault, index, &weights, utc_offset_ms);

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
                occlusion: card.occlusion,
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
        occlusion_images,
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
    now_utc_ms: i64,
    language: UiLanguage,
) -> Result<FlashcardReviewResult, RpcError> {
    if !(1..=4).contains(&params.rating) {
        return Err(RpcError::invalid_params(format!(
            "Flashcard rating must be between 1 and 4, got {}",
            params.rating
        )));
    }

    let today = now_local.date();
    let offset = utc_offset_ms(now_local, now_utc_ms);
    let weights = notebook_weights(&vault.config().flashcards);
    let Extraction {
        cards: extracted,
        tracked: tracked_store,
        ..
    } = extract_vault_flashcards(vault, index, &weights, offset);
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
    if let (Some(item), Some((store_path, store))) = (card.tracked_item, tracked_store.as_ref()) {
        let was_review = prev
            .as_ref()
            .is_some_and(|st| st.reps > 0 && st.interval_days > 1);
        let review = tracked::Review {
            grade: params.rating,
            stability: next_mem.stability,
            difficulty: next_mem.difficulty,
            state: match (params.rating, was_review) {
                (1, true) => 3,
                (1, false) => 1,
                _ => 2,
            },
            was_review,
            interval_days: next_interval_days,
            elapsed_days: elapsed_days.max(0.0) as u32,
            now_ms: now_utc_ms,
            due_ms: now_utc_ms + i64::from(next_interval_days) * 86_400_000,
            sm2_ease: 130.0 + (10.0 - next_mem.difficulty.clamp(1.0, 10.0)) / 9.0 * 170.0,
        };
        let text = store.reviewed(item, &review);
        if text != store.text && !write_dot_file(vault, store_path, &text) {
            return Err(RpcError::io(format!(
                "Cannot write the review to {store_path}"
            )));
        }
    }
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
    utc_offset_ms: i64,
) -> FlashcardsStatsResult {
    let today_iso = iso_date(today);
    let weights = notebook_weights(&vault.config().flashcards);
    let extracted = extract_vault_flashcards(vault, index, &weights, utc_offset_ms).cards;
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
    // This device's values only once the notebook's are saved: a failed call changes nothing.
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
    // Best effort, read strictly: a log that cannot be read is never taken for an empty one, and
    // one that is not UTF-8 would be written back with U+FFFD in its letters. Either is left as
    // it is; the review itself is kept in the card's state.
    let Ok(existing) = read_utf8_for_edit(vault, &log_path) else {
        return;
    };
    let updated = append_block(&existing.unwrap_or_default(), &line);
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
    /// A picture and its `%%occlusion …%%` masks.
    Occlusion,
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
    /// The card's lines as written (the recall fork's card text hash).
    raw_text: String,
    /// A block id ending the card (`^abc123`, without `^`).
    block_id: Option<String>,
    /// What the card's id is made from instead of its two sides.
    key: Option<String>,
    occlusion: Option<FlashcardOcclusion>,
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
    utc_offset_ms: i64,
) -> Extraction {
    let fc = vault.config().flashcards.clone();
    let templates_folder = paths::normalize(&vault.config().templates_folder);
    let mut files = vault.markdown_files();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let tracked = load_tracked_store(vault);

    let mut out = Vec::new();
    let mut images: Vec<FlashcardOcclusionImage> = Vec::new();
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

        let mut note_images: Vec<(usize, String, Vec<occlusion::Mask>)> = Vec::new();
        let drafts = extract_cards_from_note(
            path,
            &content,
            &page_level_tags,
            &fc,
            weights,
            &mut note_images,
        );
        for (image_line, image, masks) in note_images {
            if images.len() < MAX_OCCLUSION_IMAGES {
                images.push(FlashcardOcclusionImage {
                    page_id: path.clone(),
                    image,
                    image_line,
                    masks: masks.iter().map(mask_dto).collect(),
                });
            }
        }
        let deck_tags = effective_deck_tags(&fc);
        for draft in drafts {
            let deck = primary_display_deck(&draft.decks, draft.folder_deck, &deck_tags);
            let (tracked_item, tracked_state) = tracked
                .as_ref()
                .and_then(|(_, store)| {
                    let key = tracked::CardKey {
                        path,
                        line: draft.line,
                        text: &draft.raw_text,
                        block_id: draft.block_id.as_deref(),
                    };
                    let item = *store.card_items(&key).get(draft.sibling)?;
                    let state = store
                        .state(item)
                        .and_then(|st| stored_state_of_tracked(&st, weights, utc_offset_ms));
                    Some((Some(item), state))
                })
                .unwrap_or((None, None));
            let base_key = draft
                .key
                .clone()
                .unwrap_or_else(|| format!("{path}\0{}\0{}", draft.front, draft.back));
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
                occlusion: draft.occlusion,
                tracked_item,
                tracked_state,
            });
        }
    }

    Extraction {
        cards: out,
        images,
        tracked,
    }
}

/// The most pictures `flashcards.due` lists for the occlusion editor.
const MAX_OCCLUSION_IMAGES: usize = 1000;

fn mask_dto(m: &occlusion::Mask) -> FlashcardOcclusionMask {
    FlashcardOcclusionMask {
        group: m.group,
        x: m.x,
        y: m.y,
        width: m.width,
        height: m.height,
        label: m.label.clone(),
        hint: m.hint.clone(),
    }
}

fn mask_of_dto(m: &FlashcardOcclusionMask) -> occlusion::Mask {
    occlusion::Mask {
        group: m.group,
        x: m.x,
        y: m.y,
        width: m.width,
        height: m.height,
        label: m.label.clone(),
        hint: m.hint.clone(),
    }
}

/// The note's text with the masks of `params`' picture replaced (`flashcards.saveOcclusion`): a
/// pure edit of `content` (`occlusion::with_masks`).
pub fn note_with_occlusion_masks(
    content: &str,
    params: &FlashcardsSaveOcclusionParams,
) -> Result<String, RpcError> {
    let masks: Vec<occlusion::Mask> = params.masks.iter().map(mask_of_dto).collect();
    occlusion::with_masks(content, params.image_line, &params.image, &masks)
        .map_err(RpcError::invalid_params)
}

fn read_dot_file(vault: &Vault, rel: &str) -> Option<String> {
    let abs = vault.absolute_path(rel);
    let bytes = vault.fs().read(&abs, 64 * 1024 * 1024).ok().flatten()?;
    String::from_utf8(bytes).ok()
}

/// Writes a file of the notebook the vault does not track (`.obsidian/…`) through a temporary
/// file and a replace, so a crash never leaves it half written.
fn write_dot_file(vault: &Vault, rel: &str, text: &str) -> bool {
    let fs = vault.fs();
    let abs = vault.absolute_path(rel);
    let tmp = format!("{abs}.brulion-tmp");
    let Ok(mut w) = fs.create_truncate(&tmp) else {
        return false;
    };
    if w.write_all(text.as_bytes()).is_err() || w.sync().is_err() {
        drop(w);
        fs.remove_file(&tmp);
        return false;
    }
    drop(w);
    match fs.replace(&tmp, &abs) {
        brulion_vault::Replaced::Done => true,
        _ => {
            fs.remove_file(&tmp);
            false
        }
    }
}

/// The recall fork's `tracked_files.json` of the notebook, if there is one: where its
/// `data.json` says, else in its plugin folder, else at the notebook's root.
fn load_tracked_store(vault: &Vault) -> Option<(String, tracked::Store)> {
    let mut candidates: Vec<String> = Vec::new();
    for dir in tracked::PLUGIN_DIRS {
        let data = read_dot_file(vault, &format!("{dir}/data.json"));
        let path = tracked::store_path_of(dir, data.as_deref());
        if !candidates.contains(&path) {
            candidates.push(path);
        }
    }
    let root = tracked::FILE_NAME.to_string();
    if !candidates.contains(&root) {
        candidates.push(root);
    }
    candidates.into_iter().find_map(|path| {
        let text = read_dot_file(vault, &path)?;
        let store = tracked::Store::parse(&text)?;
        Some((path, store))
    })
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

        if occlusion::mask_of_line(line).is_some() {
            if matches!(kind, None | Some(FoundKind::Cloze)) {
                kind = Some(FoundKind::Occlusion);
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
                    raw_text: lines[i..=last.min(n.saturating_sub(1))].join("\n"),
                    block_id: None,
                    key: None,
                    occlusion: None,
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
    images: &mut Vec<(usize, String, Vec<occlusion::Mask>)>,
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
    collect_note_images(&lines, from, &logseq_skip, images);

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
            FoundKind::Occlusion => {
                let raw_text = lines[f.first..=f.last].join("\n");
                for (idx, draft) in occlusion_drafts(
                    path,
                    &lines,
                    f,
                    (state_own, state_line),
                    &deck_tags,
                    folder_deck,
                    &mut card_decks,
                )
                .into_iter()
                .enumerate()
                {
                    let note_state = segments
                        .get(idx)
                        .and_then(|seg| parse_sr_segment_state(seg, weights));
                    drafts.push(ParsedCardDraft {
                        line: f.first,
                        sibling: idx,
                        decks: card_decks.clone(),
                        folder_deck,
                        note_state,
                        raw_text: raw_text.clone(),
                        block_id: None,
                        ..draft
                    });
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

        let raw_text = lines[f.first..=f.last.min(lines.len() - 1)].join("\n");
        let block_id = split_trailing_block_id(&strip_sr_comment_owned(lines[f.last]))
            .map(|(_, id)| id.trim().trim_start_matches('^').to_string());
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
                raw_text: raw_text.clone(),
                block_id: block_id.clone(),
                key: None,
                occlusion: None,
            });
        }
    }

    drafts.sort_by_key(|d| (d.line, d.sibling));
    drafts
}

/// The cards of a picture occlusion paragraph `f`: one per group of its masks, ascending (their
/// state segments in this order). No picture, no mask: none.
fn occlusion_drafts(
    path: &str,
    lines: &[&str],
    f: &FoundCard,
    (state_own, state_line): (bool, usize),
    deck_tags: &[String],
    folder_deck: bool,
    card_decks: &mut Vec<String>,
) -> Vec<ParsedCardDraft> {
    let in_card: Vec<usize> = (f.first..=f.last.min(lines.len().saturating_sub(1)))
        .filter(|&i| !(state_own && i == state_line))
        .collect();
    let Some((image_line, image)) = in_card
        .iter()
        .find_map(|&i| occlusion::image_of_line(lines[i]).map(|img| (i, img)))
    else {
        return Vec::new();
    };
    let masks: Vec<occlusion::Mask> = in_card
        .iter()
        .filter(|&&i| i > image_line)
        .filter_map(|&i| occlusion::mask_of_line(lines[i]))
        .collect();
    if masks.is_empty() {
        return Vec::new();
    }
    let mut caption: Vec<String> = in_card
        .iter()
        .filter(|&&i| i != image_line && occlusion::mask_of_line(lines[i]).is_none())
        .map(|&i| lines[i].to_string())
        .collect();
    if let Some(first) = caption.first()
        && let Some((lead_tag, rest)) = leading_deck_tag(first, deck_tags)
    {
        if !folder_deck {
            *card_decks = vec![lead_tag];
        }
        caption[0] = rest;
    }
    let caption = clean_card_lines(&caption, deck_tags);
    let picture = lines[image_line].trim().to_string();
    let front = if caption.is_empty() {
        picture
    } else {
        format!("{caption}\n\n{picture}")
    };
    let mask_dtos: Vec<FlashcardOcclusionMask> = masks.iter().map(mask_dto).collect();
    occlusion::groups(&masks)
        .into_iter()
        .map(|group| {
            let labels: Vec<&str> = masks
                .iter()
                .filter(|m| m.group == group && !m.label.is_empty())
                .map(|m| m.label.as_str())
                .collect();
            ParsedCardDraft {
                line: f.first,
                sibling: 0,
                front: front.clone(),
                back: labels.join(", "),
                decks: Vec::new(),
                folder_deck,
                note_state: None,
                raw_text: String::new(),
                block_id: None,
                key: Some(format!("{path}\0occlusion\0{image}\0{group}")),
                occlusion: Some(FlashcardOcclusion {
                    image: image.clone(),
                    image_line,
                    group,
                    masks: mask_dtos.clone(),
                    caption: caption.clone(),
                }),
            }
        })
        .collect()
}

/// The pictures alone on their lines in a deck note (outside code, comments and Logseq cards),
/// with the masks after each.
fn collect_note_images(
    lines: &[&str],
    from: usize,
    skip: &HashSet<usize>,
    out: &mut Vec<(usize, String, Vec<occlusion::Mask>)>,
) {
    let mut i = from;
    while i < lines.len() {
        let line = lines[i];
        if let Some(open) = fence_open(line) {
            i += 1;
            while i < lines.len() && !is_fence_close(lines[i], &open) {
                i += 1;
            }
            i += 1;
            continue;
        }
        let trimmed = line.trim();
        if trimmed.starts_with("<!--") && !trimmed.starts_with("<!--SR:") {
            while i < lines.len() && !lines[i].contains("-->") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if !skip.contains(&i)
            && let Some(image) = occlusion::image_of_line(line)
        {
            out.push((i, image, occlusion::masks_after(lines, i)));
        }
        i += 1;
    }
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

/// Whether the line gives the property `key`, in letters of either case.
fn is_property_line_of(trimmed: &str, key: &str) -> bool {
    let name = trimmed.split_once("::").map(|(name, _)| name);
    name.is_some_and(|name| name.eq_ignore_ascii_case(key))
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

// ---- Obsidian Spaced Repetition (recall fork) `tracked_files.json` -----------------------------

/// Reading and updating the FSRS state that Obsidian Spaced Repetition's recall fork
/// (open-spaced-repetition/obsidian-spaced-repetition-recall) keeps in `tracked_files.json`
/// (`docs/SYNTAX.md` §15 "The recall fork's `tracked_files.json`").
///
/// The file is never re-serialised: a review replaces only the bytes of the values Brulion owns
/// (`nextReview`, `timesReviewed`, `timesCorrect`, `errorStreak` and the FSRS fields of `data`),
/// so every other field, entry, key order, number spelling and the indentation stay byte for byte.
pub(crate) mod tracked {
    /// The plugin folders whose store is looked for, the recall fork's first.
    pub const PLUGIN_DIRS: [&str; 2] = [
        ".obsidian/plugins/obsidian-spaced-repetition-recall",
        ".obsidian/plugins/obsidian-spaced-repetition",
    ];
    /// The store's file name (the fork's `ROOT_DATA_PATH`).
    pub const FILE_NAME: &str = "tracked_files.json";
    const MAX_DEPTH: usize = 128;
    const DAY_MS: i64 = 86_400_000;

    /// A JSON value with the byte span it was read from.
    #[derive(Debug, Clone)]
    pub struct Node {
        pub start: usize,
        pub end: usize,
        pub value: Json,
    }

    #[derive(Debug, Clone)]
    pub enum Json {
        Null,
        Bool,
        Number(f64),
        Text(String),
        Array(Vec<Node>),
        Object(Vec<(String, Node)>),
    }

    impl Node {
        pub fn get(&self, key: &str) -> Option<&Node> {
            match &self.value {
                Json::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
                _ => None,
            }
        }
        pub fn number(&self) -> Option<f64> {
            match self.value {
                Json::Number(n) => Some(n),
                _ => None,
            }
        }
        pub fn text(&self) -> Option<&str> {
            match &self.value {
                Json::Text(s) => Some(s),
                _ => None,
            }
        }
        pub fn items(&self) -> &[Node] {
            match &self.value {
                Json::Array(items) => items,
                _ => &[],
            }
        }
    }

    struct Reader<'a> {
        bytes: &'a [u8],
        at: usize,
    }

    impl Reader<'_> {
        fn ws(&mut self) {
            while self.at < self.bytes.len()
                && matches!(self.bytes[self.at], b' ' | b'\t' | b'\n' | b'\r')
            {
                self.at += 1;
            }
        }

        fn value(&mut self, depth: usize) -> Option<Node> {
            if depth > MAX_DEPTH {
                return None;
            }
            self.ws();
            let start = self.at;
            let value = match *self.bytes.get(self.at)? {
                b'{' => {
                    self.at += 1;
                    let mut fields = Vec::new();
                    self.ws();
                    if self.bytes.get(self.at) == Some(&b'}') {
                        self.at += 1;
                    } else {
                        loop {
                            self.ws();
                            let key = self.string()?;
                            self.ws();
                            if self.bytes.get(self.at) != Some(&b':') {
                                return None;
                            }
                            self.at += 1;
                            let v = self.value(depth + 1)?;
                            fields.push((key, v));
                            self.ws();
                            match self.bytes.get(self.at) {
                                Some(b',') => self.at += 1,
                                Some(b'}') => {
                                    self.at += 1;
                                    break;
                                }
                                _ => return None,
                            }
                        }
                    }
                    Json::Object(fields)
                }
                b'[' => {
                    self.at += 1;
                    let mut items = Vec::new();
                    self.ws();
                    if self.bytes.get(self.at) == Some(&b']') {
                        self.at += 1;
                    } else {
                        loop {
                            items.push(self.value(depth + 1)?);
                            self.ws();
                            match self.bytes.get(self.at) {
                                Some(b',') => self.at += 1,
                                Some(b']') => {
                                    self.at += 1;
                                    break;
                                }
                                _ => return None,
                            }
                        }
                    }
                    Json::Array(items)
                }
                b'"' => Json::Text(self.string()?),
                b't' => {
                    self.word(b"true")?;
                    Json::Bool
                }
                b'f' => {
                    self.word(b"false")?;
                    Json::Bool
                }
                b'n' => {
                    self.word(b"null")?;
                    Json::Null
                }
                _ => Json::Number(self.number()?),
            };
            Some(Node {
                start,
                end: self.at,
                value,
            })
        }

        fn word(&mut self, w: &[u8]) -> Option<()> {
            if self.bytes.get(self.at..self.at + w.len())? == w {
                self.at += w.len();
                Some(())
            } else {
                None
            }
        }

        fn number(&mut self) -> Option<f64> {
            let start = self.at;
            while self.at < self.bytes.len()
                && matches!(
                    self.bytes[self.at],
                    b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
                )
            {
                self.at += 1;
            }
            let text = std::str::from_utf8(&self.bytes[start..self.at]).ok()?;
            let n: f64 = text.parse().ok()?;
            n.is_finite().then_some(n)
        }

        fn hex4(&mut self) -> Option<u32> {
            let text = std::str::from_utf8(self.bytes.get(self.at..self.at + 4)?).ok()?;
            self.at += 4;
            u32::from_str_radix(text, 16).ok()
        }

        fn string(&mut self) -> Option<String> {
            if self.bytes.get(self.at) != Some(&b'"') {
                return None;
            }
            self.at += 1;
            let mut out: Vec<u8> = Vec::new();
            loop {
                let b = *self.bytes.get(self.at)?;
                self.at += 1;
                match b {
                    b'"' => break,
                    b'\\' => {
                        let e = *self.bytes.get(self.at)?;
                        self.at += 1;
                        match e {
                            b'"' => out.push(b'"'),
                            b'\\' => out.push(b'\\'),
                            b'/' => out.push(b'/'),
                            b'b' => out.push(8),
                            b'f' => out.push(12),
                            b'n' => out.push(b'\n'),
                            b'r' => out.push(b'\r'),
                            b't' => out.push(b'\t'),
                            b'u' => {
                                let mut c = self.hex4()?;
                                if (0xD800..0xDC00).contains(&c)
                                    && self.bytes.get(self.at..self.at + 2) == Some(b"\\u")
                                {
                                    self.at += 2;
                                    let lo = self.hex4()?;
                                    if (0xDC00..0xE000).contains(&lo) {
                                        c = 0x10000 + ((c - 0xD800) << 10) + (lo - 0xDC00);
                                    } else {
                                        c = 0xFFFD;
                                    }
                                }
                                let ch = char::from_u32(c).unwrap_or('\u{FFFD}');
                                let mut buf = [0u8; 4];
                                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                            }
                            _ => return None,
                        }
                    }
                    0..=0x1F => return None,
                    _ => out.push(b),
                }
            }
            String::from_utf8(out).ok()
        }
    }

    /// Parses JSON text, keeping each value's byte span; `None`: not JSON.
    pub fn parse(text: &str) -> Option<Node> {
        let bytes = text.as_bytes();
        let skip = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            3
        } else {
            0
        };
        let mut r = Reader { bytes, at: skip };
        let root = r.value(0)?;
        r.ws();
        (r.at == bytes.len()).then_some(root)
    }

    /// The recall fork's 6-character card text hash (`BlockUtils.getTxtHash`: cyrb53 of the text
    /// without its `<!--SR:…-->` comments and trailing white space, in UTF-16 code units).
    pub fn text_hash(card_text: &str) -> String {
        let mut cleaned = String::with_capacity(card_text.len());
        // `/<!--SR:.+-->/gm`: per line, greedy from the first `<!--SR:` to the last `-->`.
        let mut first = true;
        for line in card_text.split('\n') {
            if !first {
                cleaned.push('\n');
            }
            first = false;
            match (line.find("<!--SR:"), line.rfind("-->")) {
                (Some(s), Some(e)) if e >= s + 8 => {
                    cleaned.push_str(&line[..s]);
                    cleaned.push_str(&line[e + 3..]);
                }
                _ => cleaned.push_str(line),
            }
        }
        let trimmed = cleaned.trim_end();
        let hash = cyrb53(trimmed);
        hash.chars().take(6).collect()
    }

    /// cyrb53 (`src/utils/strings.ts`), seed 0, as lower-case hex.
    pub fn cyrb53(text: &str) -> String {
        let mut h1: u32 = 0xdead_beef;
        let mut h2: u32 = 0x41c6_ce57;
        for unit in text.encode_utf16() {
            let ch = u32::from(unit);
            h1 = (h1 ^ ch).wrapping_mul(2_654_435_761);
            h2 = (h2 ^ ch).wrapping_mul(1_597_334_677);
        }
        h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2_246_822_507)
            ^ (h2 ^ (h2 >> 13)).wrapping_mul(3_266_489_909);
        h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2_246_822_507)
            ^ (h1 ^ (h1 >> 13)).wrapping_mul(3_266_489_909);
        let value = 4_294_967_296u64 * u64::from(2_097_151 & h2) + u64::from(h1);
        format!("{value:x}")
    }

    /// Where a card is written in its note, to find its entry.
    #[derive(Debug, Clone, Default)]
    pub struct CardKey<'a> {
        /// The note's path in the notebook (`/`-separated).
        pub path: &'a str,
        /// 0-based line of the card's first line (the fork's `firstLineNum`).
        pub line: usize,
        /// The card's text as written (its lines joined with `\n`).
        pub text: &'a str,
        /// A block id ending the card (`^abc123` without `^`), if any.
        pub block_id: Option<&'a str>,
    }

    /// The state of one card side, read from its item.
    #[derive(Debug, Clone, PartialEq)]
    pub struct ItemState {
        /// FSRS memory; `None` for an item of another algorithm (SM-2/Anki: `ease`).
        pub stability: Option<f64>,
        pub difficulty: Option<f64>,
        /// SM-2 ease × 100 when the item is not FSRS.
        pub ease: Option<f64>,
        pub interval_days: u32,
        pub reps: u32,
        /// UTC ms of the next review.
        pub due_ms: i64,
        /// UTC ms of the last review.
        pub last_ms: i64,
    }

    /// A parsed store.
    #[derive(Debug, Clone)]
    pub struct Store {
        pub text: String,
        pub root: Node,
    }

    impl Store {
        /// `None`: not the recall fork's store (no `items` and `trackedFiles` arrays) or not JSON.
        pub fn parse(text: &str) -> Option<Store> {
            let root = parse(text)?;
            if !matches!(root.get("items")?.value, Json::Array(_))
                || !matches!(root.get("trackedFiles")?.value, Json::Array(_))
            {
                return None;
            }
            Some(Store {
                text: text.to_string(),
                root,
            })
        }

        fn items(&self) -> &[Node] {
            self.root.get("items").map_or(&[], Node::items)
        }

        /// The indexes in `items` of a card's sides (in the card's sibling order); empty: the fork
        /// does not track the card.
        pub fn card_items(&self, key: &CardKey<'_>) -> Vec<usize> {
            let Some(files) = self.root.get("trackedFiles") else {
                return Vec::new();
            };
            let Some(file) = files
                .items()
                .iter()
                .find(|f| f.get("path").and_then(Node::text) == Some(key.path))
            else {
                return Vec::new();
            };
            let cards = file.get("cardItems").map_or(&[][..], Node::items);
            let hash = text_hash(key.text);
            // `TrackedFile.getCardInfo`: the block id, then the text's hash, then the line.
            let found = key
                .block_id
                .and_then(|id| {
                    cards
                        .iter()
                        .find(|c| c.get("blockID").and_then(Node::text) == Some(id))
                })
                .or_else(|| {
                    cards.iter().find(|c| {
                        c.get("cardTextHash")
                            .and_then(Node::text)
                            .is_some_and(|h| !hash.is_empty() && h.contains(&hash))
                    })
                })
                .or_else(|| {
                    cards
                        .iter()
                        .find(|c| c.get("lineNo").and_then(Node::number) == Some(key.line as f64))
                });
            let Some(card) = found else {
                return Vec::new();
            };
            let items = self.items();
            card.get("itemIds")
                .map_or(&[][..], Node::items)
                .iter()
                .filter_map(Node::number)
                .filter_map(|id| {
                    items
                        .iter()
                        .position(|it| it.get("ID").and_then(Node::number) == Some(id))
                })
                .collect()
        }

        /// The state of `items[index]`; `None` while it is new (never reviewed) or unreadable.
        pub fn state(&self, index: usize) -> Option<ItemState> {
            let item = self.items().get(index)?;
            let data = item.get("data");
            let num = |n: &str| data.and_then(|d| d.get(n)).and_then(Node::number);
            let time = |names: &[&str]| {
                names.iter().find_map(|n| {
                    let v = data?.get(n)?;
                    match &v.value {
                        Json::Text(t) => utc_ms_of_iso(t),
                        Json::Number(ms) => Some(*ms as i64),
                        _ => None,
                    }
                })
            };
            let next_review = item.get("nextReview").and_then(Node::number).unwrap_or(0.0) as i64;
            let reviewed = item
                .get("timesReviewed")
                .and_then(Node::number)
                .unwrap_or(0.0)
                .max(0.0) as u32;
            if let Some(state) = num("state") {
                // FSRS (ts-fsrs's card: `dueAt`/`lastReviewAt`, before them `due`/`last_review`).
                if state < 1.0 {
                    return None;
                }
                let stability = num("stability").filter(|s| *s > 0.0)?;
                let difficulty = num("difficulty").filter(|d| *d > 0.0)?.clamp(1.0, 10.0);
                let due_ms = time(&["dueAt", "due"]).unwrap_or(next_review);
                let interval = num("scheduledDays")
                    .or_else(|| num("scheduled_days"))
                    .unwrap_or(0.0)
                    .max(0.0) as u32;
                let last_ms = time(&["lastReviewAt", "last_review"])
                    .unwrap_or(due_ms - i64::from(interval) * DAY_MS);
                let reps = num("reps").map_or(reviewed, |r| r.max(1.0) as u32).max(1);
                return Some(ItemState {
                    stability: Some(stability),
                    difficulty: Some(difficulty),
                    ease: None,
                    interval_days: interval,
                    reps,
                    due_ms,
                    last_ms,
                });
            }
            // SM-2 / Anki (`ease`, `lastInterval`, `iteration`).
            if next_review <= 0 || reviewed == 0 && num("iteration").unwrap_or(0.0) <= 0.0 {
                return None;
            }
            let mut ease = num("ease").filter(|e| *e > 0.0).unwrap_or(250.0);
            if ease < 10.0 {
                ease *= 100.0;
            }
            let interval = num("lastInterval").unwrap_or(1.0).max(0.0);
            Some(ItemState {
                stability: None,
                difficulty: None,
                ease: Some(ease),
                interval_days: interval.round() as u32,
                reps: reviewed.max(1),
                due_ms: next_review,
                last_ms: next_review - (interval * DAY_MS as f64) as i64,
            })
        }

        /// The store's text after a review of `items[index]` (an unknown index: unchanged).
        pub fn reviewed(&self, index: usize, review: &Review) -> String {
            let Some(item) = self.items().get(index) else {
                return self.text.clone();
            };
            let mut edits: Vec<(usize, usize, String)> = Vec::new();
            let mut set = |node: Option<&Node>, value: String| {
                if let Some(n) = node {
                    edits.push((n.start, n.end, value));
                }
            };
            let count = |n: Option<&Node>| n.and_then(Node::number).unwrap_or(0.0).max(0.0) as u64;
            set(item.get("nextReview"), review.due_ms.to_string());
            set(
                item.get("timesReviewed"),
                (count(item.get("timesReviewed")) + 1).to_string(),
            );
            if review.grade > 1 {
                set(
                    item.get("timesCorrect"),
                    (count(item.get("timesCorrect")) + 1).to_string(),
                );
                set(item.get("errorStreak"), "0".to_string());
            } else {
                set(
                    item.get("errorStreak"),
                    (count(item.get("errorStreak")) + 1).to_string(),
                );
            }
            if let Some(data) = item.get("data") {
                let is_fsrs = data.get("state").is_some();
                let iso = |ms: i64| format!("\"{}\"", iso_of_utc_ms(ms));
                if is_fsrs {
                    set(data.get("stability"), number(review.stability));
                    set(data.get("difficulty"), number(review.difficulty));
                    set(data.get("state"), review.state.to_string());
                    set(data.get("reps"), (count(data.get("reps")) + 1).to_string());
                    if review.grade == 1 && review.was_review {
                        set(
                            data.get("lapses"),
                            (count(data.get("lapses")) + 1).to_string(),
                        );
                    }
                    for k in ["scheduledDays", "scheduled_days"] {
                        set(data.get(k), review.interval_days.to_string());
                    }
                    for k in ["elapsedDays", "elapsed_days"] {
                        set(data.get(k), review.elapsed_days.to_string());
                    }
                    for k in ["learningStep", "learning_steps"] {
                        set(data.get(k), "0".to_string());
                    }
                    for k in ["dueAt", "due"] {
                        set(data.get(k), iso(review.due_ms));
                    }
                    for k in ["lastReviewAt", "last_review"] {
                        set(data.get(k), iso(review.now_ms));
                    }
                    if let Some(status) = data.get("scheduleStatus")
                        && matches!(status.value, Json::Text(_))
                    {
                        let word = if review.state == 2 {
                            "review"
                        } else {
                            "learning"
                        };
                        edits.push((status.start, status.end, format!("\"{word}\"")));
                    }
                } else {
                    set(data.get("lastInterval"), review.interval_days.to_string());
                    set(
                        data.get("iteration"),
                        (count(data.get("iteration")) + 1).to_string(),
                    );
                    if let Some(e) = data.get("ease").and_then(Node::number) {
                        let ease = review.sm2_ease;
                        let v = if e < 10.0 { ease / 100.0 } else { ease };
                        set(data.get("ease"), number((v * 100.0).round() / 100.0));
                    }
                }
            }
            edits.sort_by_key(|e| std::cmp::Reverse(e.0));
            let mut out = self.text.clone();
            for (start, end, value) in edits {
                out.replace_range(start..end, &value);
            }
            out
        }
    }

    /// What a review changes in an item.
    #[derive(Debug, Clone, PartialEq)]
    pub struct Review {
        /// 1 Again … 4 Easy.
        pub grade: u8,
        pub stability: f64,
        pub difficulty: f64,
        /// ts-fsrs's state after it: 1 learning, 2 review, 3 relearning.
        pub state: u8,
        /// The card was in review before (an Again then counts a lapse).
        pub was_review: bool,
        pub interval_days: u32,
        pub elapsed_days: u32,
        pub now_ms: i64,
        pub due_ms: i64,
        /// The SM-2 ease × 100 for an item of another algorithm.
        pub sm2_ease: f64,
    }

    /// JavaScript's spelling of a number (integers without a fraction).
    pub fn number(v: f64) -> String {
        if !v.is_finite() {
            return "0".to_string();
        }
        if v.fract() == 0.0 && v.abs() < 1e15 {
            format!("{}", v as i64)
        } else {
            format!("{v}")
        }
    }

    fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    fn civil_from_days(z: i64) -> (i64, i64, i64) {
        let z = z + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (if m <= 2 { y + 1 } else { y }, m, d)
    }

    /// `2026-11-23T08:00:00.000Z` (JavaScript's `toISOString`) of UTC ms.
    pub fn iso_of_utc_ms(ms: i64) -> String {
        let days = ms.div_euclid(DAY_MS);
        let rest = ms.rem_euclid(DAY_MS);
        let (y, m, d) = civil_from_days(days);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
            rest / 3_600_000,
            rest / 60_000 % 60,
            rest / 1000 % 60,
            rest % 1000
        )
    }

    /// UTC ms of `YYYY-MM-DD`, `YYYY-MM-DDTHH:MM[:SS[.fff]]` with `Z` or `±HH:MM` (no zone: UTC).
    pub fn utc_ms_of_iso(text: &str) -> Option<i64> {
        let t = text.trim();
        let b = t.as_bytes();
        let num = |r: std::ops::Range<usize>| -> Option<i64> {
            let s = t.get(r)?;
            s.bytes()
                .all(|c| c.is_ascii_digit())
                .then(|| s.parse().ok())?
        };
        if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
        if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
            return None;
        }
        let mut ms = days_from_civil(y, mo, d) * DAY_MS;
        if b.len() == 10 {
            return Some(ms);
        }
        if b[10] != b'T' && b[10] != b' ' {
            return None;
        }
        let h = num(11..13)?;
        let mi = num(14..16)?;
        if b.get(13) != Some(&b':') {
            return None;
        }
        let mut at = 16;
        let mut sec = 0;
        let mut frac = 0;
        if b.get(at) == Some(&b':') {
            sec = num(at + 1..at + 3)?;
            at += 3;
            if b.get(at) == Some(&b'.') {
                let start = at + 1;
                let mut end = start;
                while end < b.len() && b[end].is_ascii_digit() {
                    end += 1;
                }
                let digits = t.get(start..end)?;
                let three: String = digits.chars().chain("000".chars()).take(3).collect();
                frac = three.parse().ok()?;
                at = end;
            }
        }
        ms += ((h * 60 + mi) * 60 + sec) * 1000 + frac;
        match b.get(at) {
            None | Some(b'Z') | Some(b'z') => Some(ms),
            Some(sign @ (b'+' | b'-')) => {
                let oh = num(at + 1..at + 3)?;
                let om = if b.get(at + 3) == Some(&b':') {
                    num(at + 4..at + 6)?
                } else {
                    num(at + 3..at + 5).unwrap_or(0)
                };
                let off = (oh * 60 + om) * 60_000;
                Some(if *sign == b'+' { ms - off } else { ms + off })
            }
            _ => None,
        }
    }

    /// The store's path a plugin's `data.json` names (the fork's `getStorePath`).
    pub fn store_path_of(plugin_dir: &str, data_json: Option<&str>) -> String {
        let default = format!("{plugin_dir}/{FILE_NAME}");
        let Some(root) = data_json.and_then(parse) else {
            return default;
        };
        let settings = root.get("settings").unwrap_or(&root);
        let location = settings
            .get("dataLocation")
            .and_then(Node::text)
            .unwrap_or("");
        match location {
            "In Vault Folder" => FILE_NAME.to_string(),
            "In the folder specified below" => {
                let custom = settings
                    .get("customFolder")
                    .and_then(Node::text)
                    .unwrap_or("")
                    .trim()
                    .trim_matches('/');
                if custom.is_empty() || custom.split('/').any(|s| s == "..") {
                    default
                } else if custom.to_ascii_lowercase().ends_with(".json") {
                    custom.to_string()
                } else {
                    format!("{custom}/{FILE_NAME}")
                }
            }
            _ => default,
        }
    }
}

// ---- Picture occlusion cards --------------------------------------------------------------------

/// Picture occlusion cards (`docs/SYNTAX.md` §15 "Picture occlusion cards"): a picture embedded
/// alone on its line in a deck note and, in its paragraph, one `%%occlusion …%%` line per mask —
/// `%%occlusion <group> <x> <y> <width> <height>[;;<label>[;;<hint>]]%%`, the four numbers per cent
/// of the picture's width and height. One card per group.
pub(crate) mod occlusion {
    /// The highest group number (as numbered clozes).
    pub const MAX_GROUP: u32 = 100;
    /// The most masks one picture keeps.
    pub const MAX_MASKS: usize = 200;
    /// 100 % in the units masks are kept in (hundredths of a per cent).
    pub const FULL: u32 = 10_000;
    const IMAGE_EXTENSIONS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "avif"];

    /// One mask: its group, its rectangle in hundredths of a per cent of the picture, its label
    /// (the answer) and hint.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    pub struct Mask {
        pub group: u32,
        pub x: u32,
        pub y: u32,
        pub width: u32,
        pub height: u32,
        pub label: String,
        pub hint: String,
    }

    fn is_image_target(target: &str) -> bool {
        let t = target.trim();
        // A picture in the notebook only: no scheme (`https:`, `data:`, `javascript:`).
        if t.is_empty() || t.contains(':') {
            return false;
        }
        let lower = t.to_ascii_lowercase();
        let path = lower.split(['?', '#']).next().unwrap_or("");
        path.rsplit_once('.')
            .is_some_and(|(_, ext)| IMAGE_EXTENSIONS.contains(&ext))
    }

    /// The picture a line embeds when the line is nothing but one embed of a picture in the
    /// notebook — `![[Serce.png]]`, `![[Serce.png|300]]`, `![serce](Obrazy/Serce.png)` — as the
    /// link is written (a wiki link's part before `|`); `None` otherwise (a web address too).
    pub fn image_of_line(line: &str) -> Option<String> {
        let t = line.trim().trim_start_matches('\u{feff}').trim();
        if let Some(inner) = t.strip_prefix("![[").and_then(|r| r.strip_suffix("]]")) {
            if inner.contains("[[") || inner.contains("]]") {
                return None;
            }
            let target = inner.split('|').next().unwrap_or("").trim();
            return is_image_target(target).then(|| target.to_string());
        }
        let rest = t.strip_prefix("![")?;
        let close = rest.find("](")?;
        if rest[..close].contains(']') {
            return None;
        }
        let inner = rest[close + 2..].strip_suffix(')')?;
        let inner = inner.trim();
        let target = if let Some(angled) = inner.strip_prefix('<') {
            angled.split_once('>')?.0.trim()
        } else {
            inner.split_whitespace().next().unwrap_or("")
        };
        is_image_target(target).then(|| target.to_string())
    }

    /// A per cent with up to two decimals (`12`, `12.5`, `12.25`) in hundredths; `None` past 100.
    fn percent(text: &str) -> Option<u32> {
        let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
        if whole.is_empty() && frac.is_empty()
            || whole.len() > 3
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || !frac.bytes().all(|b| b.is_ascii_digit())
            || text.ends_with('.')
        {
            return None;
        }
        let w: u32 = if whole.is_empty() {
            0
        } else {
            whole.parse().ok()?
        };
        let digits: Vec<u32> = frac.bytes().map(|b| u32::from(b - b'0')).collect();
        let mut hundredths =
            digits.first().copied().unwrap_or(0) * 10 + digits.get(1).copied().unwrap_or(0);
        if digits.get(2).copied().unwrap_or(0) >= 5 {
            hundredths += 1;
        }
        let v = w * 100 + hundredths;
        (v <= FULL).then_some(v)
    }

    /// The text of a mask line without a scheduling comment after it.
    fn without_comment(line: &str) -> (&str, Option<&str>) {
        if let Some(at) = line.find("<!--SR:")
            && line[at..].contains("-->")
        {
            let end = at + line[at..].find("-->").unwrap_or(0) + 3;
            if line[end..].trim().is_empty() {
                return (line[..at].trim_end(), Some(&line[at..end]));
            }
        }
        (line, None)
    }

    /// A mask line's mask: the line holds `%%occlusion …%%` alone (a scheduling comment may
    /// follow it).
    pub fn mask_of_line(line: &str) -> Option<Mask> {
        let (text, _) = without_comment(line);
        let inner = text
            .trim()
            .strip_prefix("%%occlusion")?
            .strip_suffix("%%")?;
        if !inner.starts_with([' ', '\t']) || inner.contains("%%") {
            return None;
        }
        let mut parts = inner.splitn(3, ";;");
        let spec = parts.next().unwrap_or("");
        let label = parts.next().unwrap_or("").trim().to_string();
        let hint = parts.next().unwrap_or("").trim().to_string();
        let fields: Vec<&str> = spec.split_whitespace().collect();
        if fields.len() != 5 {
            return None;
        }
        let group: u32 = fields[0]
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| fields[0].parse().ok())??;
        if !(1..=MAX_GROUP).contains(&group) {
            return None;
        }
        let x = percent(fields[1])?;
        let y = percent(fields[2])?;
        let width = percent(fields[3])?;
        let height = percent(fields[4])?;
        if width == 0 || height == 0 || x >= FULL || y >= FULL {
            return None;
        }
        Some(Mask {
            group,
            x,
            y,
            width: width.min(FULL - x),
            height: height.min(FULL - y),
            label,
            hint,
        })
    }

    fn format_percent(v: u32) -> String {
        let whole = v / 100;
        let frac = v % 100;
        if frac == 0 {
            whole.to_string()
        } else if frac.is_multiple_of(10) {
            format!("{whole}.{}", frac / 10)
        } else {
            format!("{whole}.{frac:02}")
        }
    }

    /// A label or a hint as it can stand in a mask line: one line, no `;;` or `%%`.
    pub fn clean_text(text: &str) -> String {
        let one_line: String = text
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let mut s = one_line.trim().to_string();
        while s.contains(";;") {
            s = s.replace(";;", ";");
        }
        while s.contains("%%") {
            s = s.replace("%%", "%");
        }
        while s.contains("<!--") {
            s = s.replace("<!--", "<!-");
        }
        s.trim().to_string()
    }

    /// A mask as its line (numbers kept in range, the texts cleaned).
    pub fn mask_line(m: &Mask) -> String {
        let m = normalized(m);
        let mut out = format!(
            "%%occlusion {} {} {} {} {}",
            m.group,
            format_percent(m.x),
            format_percent(m.y),
            format_percent(m.width),
            format_percent(m.height)
        );
        if !m.label.is_empty() || !m.hint.is_empty() {
            out.push_str(";;");
            out.push_str(&m.label);
        }
        if !m.hint.is_empty() {
            out.push_str(";;");
            out.push_str(&m.hint);
        }
        out.push_str("%%");
        out
    }

    /// `m` with its numbers in range and its texts cleaned.
    pub fn normalized(m: &Mask) -> Mask {
        let x = m.x.min(FULL - 1);
        let y = m.y.min(FULL - 1);
        Mask {
            group: m.group.clamp(1, MAX_GROUP),
            x,
            y,
            width: m.width.clamp(1, FULL - x),
            height: m.height.clamp(1, FULL - y),
            label: clean_text(&m.label),
            hint: clean_text(&m.hint),
        }
    }

    /// The groups of `masks`, ascending (a card each, in this order).
    pub fn groups(masks: &[Mask]) -> Vec<u32> {
        let mut g: Vec<u32> = masks.iter().map(|m| m.group).collect();
        g.sort_unstable();
        g.dedup();
        g
    }

    /// A note's lines with their line endings (`\n`, `\r\n`, none for a last line without one).
    fn lines_with_endings(content: &str) -> Vec<(&str, &str)> {
        let mut out = Vec::new();
        let mut rest = content;
        while !rest.is_empty() {
            match rest.find('\n') {
                Some(at) => {
                    let (line, eol) = if at > 0 && rest.as_bytes()[at - 1] == b'\r' {
                        (&rest[..at - 1], &rest[at - 1..=at])
                    } else {
                        (&rest[..at], &rest[at..=at])
                    };
                    out.push((line, eol));
                    rest = &rest[at + 1..];
                }
                None => {
                    out.push((rest, ""));
                    rest = "";
                }
            }
        }
        out
    }

    /// The masks of the picture on line `image_line` (0-based, as `str::lines` counts): the mask
    /// lines of its paragraph after it.
    pub fn masks_after(lines: &[&str], image_line: usize) -> Vec<Mask> {
        let mut out = Vec::new();
        for line in lines.iter().skip(image_line + 1) {
            if line.trim().is_empty() {
                break;
            }
            if let Some(m) = mask_of_line(line) {
                out.push(m);
            }
        }
        out
    }

    /// `content` with the masks of the picture on line `image_line` (0-based) replaced by
    /// `masks`: its paragraph's mask lines go, the new ones take the first one's place (or follow
    /// the picture). A mask equal to the one already in its place keeps its line as written; a
    /// scheduling comment of the mask lines moves to the last new one (and goes with the last
    /// mask). Every other byte — other lines, the line endings (CRLF stays), a BOM, a missing last
    /// line break — stays. `Err` when the line is no longer that picture.
    pub fn with_masks(
        content: &str,
        image_line: usize,
        image: &str,
        masks: &[Mask],
    ) -> Result<String, String> {
        if masks.len() > MAX_MASKS {
            return Err(format!("At most {MAX_MASKS} masks a picture"));
        }
        let parts = lines_with_endings(content);
        let Some((line, _)) = parts.get(image_line) else {
            return Err("The picture is no longer in the note".to_string());
        };
        if image_of_line(line).as_deref() != Some(image.trim()) {
            return Err("The picture is no longer on that line of the note".to_string());
        }
        let eol = match parts[image_line].1 {
            "" => parts
                .iter()
                .map(|(_, e)| *e)
                .find(|e| !e.is_empty())
                .unwrap_or("\n"),
            e => e,
        };
        let mut old: Vec<usize> = Vec::new();
        let mut comment: Option<String> = None;
        for (idx, (text, _)) in parts.iter().enumerate().skip(image_line + 1) {
            if text.trim().is_empty() {
                break;
            }
            if mask_of_line(text).is_some() {
                old.push(idx);
                if comment.is_none() {
                    comment = without_comment(text).1.map(str::to_string);
                }
            }
        }
        let final_eol = parts.last().map_or("", |(_, e)| *e);
        let mut new_lines: Vec<String> = masks
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let m = normalized(m);
                match old.get(i) {
                    Some(&idx) if mask_of_line(parts[idx].0).as_ref() == Some(&m) => {
                        without_comment(parts[idx].0).0.to_string()
                    }
                    _ => mask_line(&m),
                }
            })
            .collect();
        if let (Some(c), Some(last)) = (comment, new_lines.last_mut()) {
            last.push(' ');
            last.push_str(&c);
        }
        let insert_at = old.first().copied().unwrap_or(image_line + 1);
        let mut out: Vec<(String, String)> = parts
            .iter()
            .map(|(t, e)| ((*t).to_string(), (*e).to_string()))
            .collect();
        for &idx in old.iter().rev() {
            out.remove(idx);
        }
        for (k, text) in new_lines.into_iter().enumerate() {
            out.insert(insert_at + k, (text, eol.to_string()));
        }
        let count = out.len();
        for (idx, (_, e)) in out.iter_mut().enumerate() {
            if idx + 1 == count {
                *e = final_eol.to_string();
            } else if e.is_empty() {
                *e = eol.to_string();
            }
        }
        let mut text = String::with_capacity(content.len() + 64);
        for (t, e) in out {
            text.push_str(&t);
            text.push_str(&e);
        }
        Ok(text)
    }
}

// ---- Habits (.brulion/habits.json + Markdown habit:: / nawyk:: discovery) -----------------------

/// `.brulion/habits.json`: its habits, and what of it this version could not read.
#[derive(Debug, Clone, Default)]
struct HabitsStoreFile {
    habits: Vec<Stored<StoredHabit>>,
    /// Tombstones of deleted habits (canonical IDs and folded names) so Markdown-discovered habits
    /// (`#nawyk` / `#habit` journal check-ins) never resurrect after deletion. It also holds what
    /// [`remember_schedule`] writes: Brulion 0.53.0 drops every field it does not know when it
    /// saves this file, but carries this list along as it is.
    deleted_ids: BTreeSet<String>,
    /// What that list has in the file beside texts. Kept apart, not with the list as a whole:
    /// nearly every habit read in a note changes it.
    unread_ids: Vec<serde_json::Value>,
    kept: Kept,
}

/// The file as it is written, with a habit as `H`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HabitsFileJson<H> {
    #[serde(default = "Vec::new")]
    habits: Vec<H>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deleted_ids: Vec<serde_json::Value>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule_interval: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    month_day: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule_period: Option<HabitSchedulePeriod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule_times: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule_raw: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start_date: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    schedule_edited: bool,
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
    /// Days with an open check (`[ ]`, `[/]`, `TODO`, …) in a daily note, all of them copies: a
    /// habit without `start::` starts on its first recorded day (docs/SYNTAX.md "Habits"), and a
    /// note that is encrypted later says no more what it was. Where the note can be read, or is
    /// gone, there is no such copy. Not in `journal_dates`: older versions know that list.
    #[serde(
        default,
        skip_serializing_if = "BTreeSet::is_empty",
        with = "days_by_month"
    )]
    open_dates: BTreeSet<String>,
    /// Days whose tick was taken back in the view and that no note has a check for: the file's own
    /// open days, so that taking the earliest tick back does not move the start. Brulion 0.54.0
    /// writes this list back as it is.
    #[serde(
        default,
        skip_serializing_if = "BTreeSet::is_empty",
        with = "days_by_month"
    )]
    cleared_dates: BTreeSet<String>,
    /// The days of `completed_dates` and `skipped_dates` that are copies of a check in a daily
    /// note: for older versions, which read this file alone, and for a day whose note cannot be
    /// read (it is encrypted, or not synced yet). Where there is a note, it says what such a day
    /// is. A day without this mark is this file's own, also when an older version has dropped the
    /// marks: nothing is lost by it.
    #[serde(
        default,
        skip_serializing_if = "BTreeSet::is_empty",
        with = "days_by_month"
    )]
    journal_dates: BTreeSet<String>,
    #[serde(default)]
    values_by_date: BTreeMap<String, f64>,
}

/// [`StoredHabit::open_dates`] in the file.
const OPEN_DATES: &str = "openDates";
/// [`StoredHabit::cleared_dates`] in the file.
const CLEARED_DATES: &str = "clearedDates";
/// [`StoredHabit::journal_dates`] in the file.
const JOURNAL_DATES: &str = "journalDates";
/// What of a habit in the file changes with the checks in the notes ([`apply_journal_checks`]).
const DAYS_FROM_NOTES: [&str; 5] = [
    "completedDates",
    "skippedDates",
    OPEN_DATES,
    CLEARED_DATES,
    JOURNAL_DATES,
];

/// Days as `{"2026-12": "03 05"}`. One string a day would, with ten years of thirty habits, take
/// `.brulion/habits.json` past the 4 MB up to which Brulion 0.53.0 reads it.
mod days_by_month {
    use std::collections::{BTreeMap, BTreeSet};

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(days: &BTreeSet<String>, to: S) -> Result<S::Ok, S::Error> {
        let mut months: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (month, day) in days.iter().filter_map(|day| day.rsplit_once('-')) {
            months.entry(month).or_default().push(day);
        }
        let months: BTreeMap<_, _> = months.iter().map(|(m, days)| (m, days.join(" "))).collect();
        months.serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<BTreeSet<String>, D::Error> {
        let months = BTreeMap::<String, String>::deserialize(from)?;
        Ok(months
            .iter()
            .flat_map(|(month, days)| {
                days.split_whitespace()
                    .map(move |day| format!("{month}-{day}"))
            })
            .collect())
    }
}

const fn default_target_per_week() -> u32 {
    7
}

fn is_false(value: &bool) -> bool {
    !*value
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

const HABITS_PLUGIN_ID: &str = "nawyki";

/// Instruction budget for `nawyki` `list`/`stats` calls (matching `brulion-cli/src/commands/habits.rs`).
const HABITS_LIST_FUEL: u64 = 10_000_000_000;

struct HabitsModuleCache {
    entries: HashMap<(String, String), WasmiModule>,
}

fn habits_wasmi_engine() -> &'static WasmiEngine {
    static ENGINE: OnceLock<WasmiEngine> = OnceLock::new();
    ENGINE.get_or_init(new_wasmi_engine)
}

fn compile_habits_module(id: &str, hash: &str, bytes: &[u8]) -> Result<WasmiModule, RpcError> {
    static CACHE: OnceLock<Mutex<HabitsModuleCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(HabitsModuleCache {
            entries: HashMap::new(),
        })
    });
    let key = (id.to_string(), hash.to_string());
    if let Ok(guard) = cache.lock()
        && let Some(module) = guard.entries.get(&key)
    {
        return Ok(module.clone());
    }
    let module = compile_module(habits_wasmi_engine(), id, bytes)
        .map_err(|e| RpcError::internal(format!("Failed to compile habits plugin: {e}")))?;
    if let Ok(mut guard) = cache.lock() {
        if guard.entries.len() >= 16 {
            guard.entries.clear();
        }
        guard.entries.insert(key, module.clone());
    }
    Ok(module)
}

fn habits_schedule_cache() -> &'static Mutex<HashMap<(String, String), ParsedHabitSchedule>> {
    static CACHE: OnceLock<Mutex<HashMap<(String, String), ParsedHabitSchedule>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone)]
struct ResolvedHabitsPlugin {
    id: String,
    title: String,
    hash: String,
    permissions: Vec<String>,
    bytes: Vec<u8>,
    data: BTreeMap<String, DataValue>,
    is_override: bool,
}

fn resolve_builtin_habits_plugin() -> Result<ResolvedHabitsPlugin, RpcError> {
    let plugin = builtin_wasm_plugin(HABITS_PLUGIN_ID)
        .ok_or_else(|| RpcError::internal("Built-in habits plugin (nawyki) is unavailable"))?;
    let hash = builtin_module_hash(HABITS_PLUGIN_ID, &plugin);
    Ok(ResolvedHabitsPlugin {
        id: HABITS_PLUGIN_ID.to_string(),
        title: "Nawyki".to_string(),
        hash,
        permissions: plugin.permissions,
        bytes: plugin.bytes,
        data: plugin.data,
        is_override: false,
    })
}

/// Resolves the active habits WASM plugin: checks for an approved user WASM plugin note in
/// `Plugins/` / `Wtyczki/` / `Erweiterungen/` with `overrides: nawyki`, otherwise falls back
/// to the built-in `nawyki.wasm`. Unapproved or tampered override pages are never executed.
fn resolve_habits_plugin(
    fs: &dyn VaultFs,
    vault_root: &str,
    index: &VaultIndex,
    language: UiLanguage,
) -> Result<ResolvedHabitsPlugin, RpcError> {
    let mut candidates: Vec<String> = Vec::new();
    for path in index.paths().iter() {
        let rel = path.as_ref();
        if !is_wasm_plugin_folder(rel) {
            continue;
        }
        let Some(note) = index.note(rel) else {
            continue;
        };
        let content_arc = index.content(rel);
        let content = content_arc.as_deref().unwrap_or("");
        if is_wasm_plugin_page(rel, note, content) {
            candidates.push(rel.to_string());
        }
    }
    candidates.sort();
    for rel in candidates {
        let ExtensionApproval::Approved(approved) =
            verify_extension_approval(fs, vault_root, &rel, Some(index))
        else {
            continue;
        };
        let Ok((wp, bytes, hash)) = approved.into_verified_wasm() else {
            continue;
        };
        if builtin_for(&wp.overrides) == HABITS_PLUGIN_ID {
            let mut title = wp.title;
            if title.is_empty() {
                title = paths::page_title(&rel).to_string();
            }
            return Ok(ResolvedHabitsPlugin {
                id: HABITS_PLUGIN_ID.to_string(),
                title,
                hash,
                permissions: wp.permissions,
                bytes,
                data: BTreeMap::new(),
                is_override: true,
            });
        }
    }
    let mut builtin = resolve_builtin_habits_plugin()?;
    builtin.title = match language {
        UiLanguage::Pl => "Nawyki",
        UiLanguage::En => "Habits",
        UiLanguage::De => "Gewohnheiten",
    }
    .to_string();
    Ok(builtin)
}

fn lang_code(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

/// Minimal clock/language/week-start `Host` for stateless plugin calls (`schedule`, `stats`)
/// with zero vault I/O or index scanning.
struct StatelessHabitsHost {
    today: Date,
    language: UiLanguage,
    week_start: i64,
}

impl Host for StatelessHabitsHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        Vec::new()
    }
    fn read(&mut self, _page: &str) -> Option<String> {
        None
    }
    fn page(&mut self, _page: &str) -> VariantMap {
        VariantMap::new()
    }
    fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
        Vec::new()
    }
    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }
    fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, HostError> {
        Err("not available in stateless habits call".into())
    }
    fn write(&mut self, _ext: &str, _page: &str, _content: &str) -> Result<(), HostError> {
        Err("read-only stateless habits call".into())
    }
    fn append_to_journal(&mut self, _ext: &str, _date: &str, _md: &str) -> Result<(), HostError> {
        Err("read-only stateless habits call".into())
    }
    fn replace_block(
        &mut self,
        _ext: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, HostError> {
        Err("read-only stateless habits call".into())
    }
    fn today(&mut self) -> String {
        iso_date(self.today)
    }
    fn week_start(&mut self) -> i64 {
        self.week_start
    }
    fn language(&mut self) -> String {
        lang_code(self.language).to_string()
    }
    fn ui_language(&mut self) -> String {
        lang_code(self.language).to_string()
    }
    fn timer(&mut self, _ext: &str, _seconds: i64, _label: &str) {}
    fn log(&mut self, _ext: &str, _message: &str) {}
}

struct FixedVaultClock {
    now_ms: i64,
    time_zone: TimeZone,
}

impl VaultClock for FixedVaultClock {
    fn now_ms(&self) -> i64 {
        self.now_ms
    }
    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}

fn habits_property_text(value: &Value) -> String {
    match value {
        Value::StringList(_) | Value::List(_) => value.to_string_list().join(", "),
        other => other.to_qstring(),
    }
}

fn habits_props_map(props: &brulion_markdown::types::Properties) -> Variant {
    Variant::Map(
        props
            .iter()
            .map(|(k, v)| (k.clone(), vtext(habits_property_text(v))))
            .collect(),
    )
}

fn habits_block_map(
    path: &str,
    note: &ParsedNote,
    lines: &[Line<'_>],
    block_idx: usize,
) -> Variant {
    let block = &note.blocks[block_idx];
    let line = lines.get(block.line).map(|l| l.text).unwrap_or("");
    let mut map = VariantMap::new();
    map.insert("ref".into(), vtext(format_line_ref(path, block.line, line)));
    map.insert("page".into(), vtext(&note.title));
    map.insert("path".into(), vtext(path));
    map.insert("line".into(), Variant::Int(block.line as i64 + 1));
    map.insert("text".into(), vtext(block_line_text(line)));
    map.insert("tags".into(), Variant::StringList(block.tags.clone()));
    map.insert("props".into(), habits_props_map(&block.properties));
    let plain_source: &str = match &block.task {
        Some(task) => &task.text,
        None => &block.text,
    };
    map.insert("plain".into(), vtext(plain_words(plain_source)));
    if let Some(date) = note.journal_date {
        map.insert("date".into(), vtext(iso_date(date)));
    }
    if let Some(task) = &block.task {
        let status = task_character(line).unwrap_or_else(|| status_char(task.status).to_string());
        map.insert("task".into(), vtext(status));
    }
    map.insert("children".into(), Variant::List(Vec::new()));
    Variant::Map(map)
}

/// Fast in-memory `Host` snapshot built directly from `&VaultIndex` containing only
/// habit-defining notes, `#nawyk`/`#habit` journal check blocks, and (for `set`) the target
/// day's note(s) and journal template — avoiding re-reading or re-parsing a 10k-note vault.
struct HabitsPluginHost {
    today: Date,
    now_local: DateTime,
    tz: TimeZone,
    language: UiLanguage,
    week_start: i64,
    dialect: DialectConfig,
    journals_folder: String,
    journal_file_format: String,
    journal_template: String,
    new_journal_content: Option<(Date, String, String)>,
    pages_with_def: Vec<String>,
    page_meta: HashMap<String, VariantMap>,
    page_texts: HashMap<String, String>,
    def_blocks: Vec<Variant>,
    check_blocks: Vec<(Date, String, Variant)>,
    encrypted_target_day: Option<Date>,
    dry_writes: Vec<DryWrite>,
    dry_write_idx: HashMap<String, usize>,
}

impl HabitsPluginHost {
    #[allow(clippy::too_many_arguments)]
    fn from_index(
        vault: &mut Vault,
        index: &VaultIndex,
        now_local: DateTime,
        tz: &TimeZone,
        language: UiLanguage,
        target_day: Option<Date>,
    ) -> Self {
        let cfg = vault.config().clone();
        let dialect = dialect_config(&cfg);
        let week_start =
            sanitize_week_start(i64::from(cfg.week_starts_on)).to_monday_one_offset() as i64;
        let mut pages_with_def = Vec::new();
        let mut page_meta = HashMap::new();
        let mut page_texts = HashMap::new();
        let mut def_blocks = Vec::new();
        let mut check_blocks = Vec::new();

        index.for_each_note(|path, note| {
            let has_page_def =
                note.properties.contains_key("habit") || note.properties.contains_key("nawyk");
            let is_journal = note.journal_date.is_some();
            let wants_blocks = has_page_def
                || note.blocks.iter().any(|b| {
                    (b.kind != BlockKind::Frontmatter
                        && (b.properties.contains_key("habit")
                            || b.properties.contains_key("nawyk")))
                        || (is_journal && b.tags.iter().any(|t| is_check_tag(t)))
                });
            if !has_page_def && !wants_blocks {
                return;
            }
            let content = index.content(path).unwrap_or_else(|| "".into());
            let lines = split_lines(&content);
            if has_page_def {
                pages_with_def.push(path.to_string());
                let mut map = VariantMap::new();
                map.insert("name".into(), vtext(&note.title));
                map.insert("path".into(), vtext(path));
                map.insert("tags".into(), Variant::StringList(page_tags(note)));
                map.insert("props".into(), habits_props_map(&note.properties));
                if let Some(date) = note.journal_date {
                    map.insert("date".into(), vtext(iso_date(date)));
                }
                page_meta.insert(path.to_string(), map);
                page_texts.insert(path.to_string(), content.to_string());
            }
            for (i, block) in note.blocks.iter().enumerate() {
                if block.kind != BlockKind::Frontmatter
                    && (block.properties.contains_key("habit")
                        || block.properties.contains_key("nawyk"))
                {
                    def_blocks.push(habits_block_map(path, note, &lines, i));
                }
                if let Some(day) = note.journal_date
                    && block.tags.iter().any(|t| is_check_tag(t))
                {
                    check_blocks.push((
                        day,
                        path.to_string(),
                        habits_block_map(path, note, &lines, i),
                    ));
                }
            }
        });
        pages_with_def.sort();
        check_blocks.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut encrypted_target_day = None;
        let mut new_journal_content = None;
        if let Some(day) = target_day {
            if encrypted_note_of(vault, day).is_some() {
                encrypted_target_day = Some(day);
            } else {
                let paths = journal_paths_for_date(vault, day);
                for path in paths {
                    if let Some(text) = vault.read_text(&path) {
                        let title = index
                            .note(&path)
                            .map(|n| n.title.clone())
                            .unwrap_or_else(|| paths::page_title(&path).to_string());
                        let mut map = VariantMap::new();
                        map.insert("name".into(), vtext(&title));
                        map.insert("path".into(), vtext(&path));
                        map.insert("date".into(), vtext(iso_date(day)));
                        page_meta.entry(path.clone()).or_insert(map);
                        page_texts.insert(path, text);
                    }
                }
                let day_file = journal_file_for(vault, day);
                let rendered = new_journal_text(
                    vault,
                    day,
                    &Now::new(now_local, tz.clone()),
                    language.to_dates_locale(),
                );
                new_journal_content = Some((day, day_file, rendered));
            }
            if !cfg.journal_template.trim().is_empty()
                && let Some(tpl) = vault.read_text(cfg.journal_template.trim())
            {
                page_texts.insert(cfg.journal_template.trim().to_string(), tpl);
            }
        }

        Self {
            today: now_local.date(),
            now_local,
            tz: tz.clone(),
            language,
            week_start,
            dialect,
            journals_folder: cfg.journals_folder,
            journal_file_format: cfg.journal_file_format,
            journal_template: cfg.journal_template,
            new_journal_content,
            pages_with_def,
            page_meta,
            page_texts,
            def_blocks,
            check_blocks,
            encrypted_target_day,
            dry_writes: Vec::new(),
            dry_write_idx: HashMap::new(),
        }
    }

    fn current_text(&self, path: &str) -> Option<&str> {
        if let Some(&idx) = self.dry_write_idx.get(path) {
            return Some(&self.dry_writes[idx].after);
        }
        self.page_texts.get(path).map(String::as_str)
    }

    fn record_write(&mut self, path: &str, existed: bool, before: String, after: String) {
        if let Some(&idx) = self.dry_write_idx.get(path) {
            self.dry_writes[idx].after = after;
        } else {
            let idx = self.dry_writes.len();
            self.dry_writes.push(DryWrite {
                path: path.to_string(),
                before,
                after,
                existed,
            });
            self.dry_write_idx.insert(path.to_string(), idx);
        }
    }

    fn resolve_ref(&self, reference: &str) -> Result<(String, String, usize), HostError> {
        let (path, rest) = reference
            .split_once("#L")
            .ok_or_else(|| format!("stale: {reference}"))?;
        let line_str = rest.split('@').next().unwrap_or(rest);
        let line_1based: usize = line_str
            .parse()
            .map_err(|_| format!("stale: {reference}"))?;
        let line = line_1based
            .checked_sub(1)
            .ok_or_else(|| format!("stale: {reference}"))?;
        let content = self
            .current_text(path)
            .ok_or_else(|| format!("stale: {reference}"))?
            .to_string();
        Ok((path.to_string(), content, line))
    }

    fn block_of_line(&self, path: &str, content: &str, line: usize) -> Option<(usize, usize)> {
        let note = parse_note(path, content, &self.dialect, &self.tz);
        note.blocks
            .iter()
            .find(|b| b.line == line)
            .map(|b| (b.line, b.end_line))
    }
}

impl Host for HabitsPluginHost {
    fn pages(&mut self, _tag: &str) -> Vec<String> {
        self.pages_with_def.clone()
    }

    fn find_pages(&mut self, query: &PageQuery) -> Vec<String> {
        let wants_def = query
            .props
            .iter()
            .any(|p| p.eq_ignore_ascii_case("habit") || p.eq_ignore_ascii_case("nawyk"));
        if wants_def {
            self.pages_with_def.clone()
        } else {
            Vec::new()
        }
    }

    fn read(&mut self, page: &str) -> Option<String> {
        self.current_text(page).map(str::to_string)
    }

    fn page(&mut self, page: &str) -> VariantMap {
        if let Some(meta) = self.page_meta.get(page) {
            return meta.clone();
        }
        let key = fold_key(page);
        self.page_meta
            .values()
            .find(|meta| {
                meta.get("name")
                    .is_some_and(|v| fold_key(&v.to_qstring()) == key)
            })
            .cloned()
            .unwrap_or_default()
    }

    fn blocks(&mut self, query: &BlockQuery) -> Vec<Variant> {
        let tag = query.tag.trim().to_ascii_lowercase();
        let wants_def = query
            .props
            .iter()
            .any(|p| p.eq_ignore_ascii_case("habit") || p.eq_ignore_ascii_case("nawyk"));
        if wants_def && tag.is_empty() {
            return self.def_blocks.clone();
        }
        if !tag.is_empty() {
            let from = (!query.from.is_empty())
                .then(|| parse_iso_date(&query.from))
                .flatten();
            let to = (!query.to.is_empty())
                .then(|| parse_iso_date(&query.to))
                .flatten();
            return self
                .check_blocks
                .iter()
                .filter(|(day, _, v)| {
                    if from.is_some_and(|f| *day < f) || to.is_some_and(|t| *day > t) {
                        return false;
                    }
                    v.get("tags")
                        .to_string_list()
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case(&tag))
                })
                .map(|(_, _, v)| v.clone())
                .collect();
        }
        Vec::new()
    }

    fn search(&mut self, _query: &str, _limit: usize) -> Vec<Variant> {
        Vec::new()
    }

    fn query(&mut self, source: &str, limit: usize) -> Result<VariantMap, HostError> {
        let tokens: Vec<&str> = source.split_whitespace().collect();
        let wants_pages = tokens.iter().any(|t| t.eq_ignore_ascii_case("type:pages"));
        let date_filter = tokens
            .iter()
            .find_map(|t| t.strip_prefix("date:"))
            .and_then(parse_iso_date);
        if wants_pages
            && let Some(day) = date_filter
            && tokens.len() == 2
        {
            let day_iso = iso_date(day);
            let mut items = Vec::new();
            for (path, meta) in &self.page_meta {
                if journal_date_from_path(path, &self.dialect) == Some(day)
                    || meta.get("date").is_some_and(|v| v.to_qstring() == day_iso)
                {
                    let mut item = VariantMap::new();
                    let name = meta
                        .get("name")
                        .map(Variant::to_qstring)
                        .unwrap_or_else(|| paths::page_title(path).to_string());
                    item.insert("page".into(), vtext(name));
                    item.insert("path".into(), vtext(path));
                    items.push(Variant::Map(item));
                    if limit > 0 && items.len() >= limit {
                        break;
                    }
                }
            }
            let mut out = VariantMap::new();
            out.insert("items".into(), Variant::List(items));
            return Ok(out);
        }
        Err("not available here".into())
    }

    fn write(&mut self, _ext: &str, _page: &str, _content: &str) -> Result<(), HostError> {
        Err("not available here".into())
    }

    fn append_to_journal(
        &mut self,
        _ext: &str,
        date: &str,
        markdown: &str,
    ) -> Result<(), HostError> {
        let day = parse_iso_date(date).ok_or_else(|| format!("bad date: {date}"))?;
        if self.encrypted_target_day == Some(day) {
            return Err(format!(
                "the daily note of {date} is encrypted: nothing was written"
            ));
        }
        let existing_path = self
            .dry_writes
            .iter()
            .find(|w| journal_date_from_path(&w.path, &self.dialect) == Some(day))
            .map(|w| w.path.clone())
            .or_else(|| {
                self.page_texts
                    .keys()
                    .find(|p| journal_date_from_path(p, &self.dialect) == Some(day))
                    .cloned()
            });
        let (path, existed, before) = if let Some(path) = existing_path {
            let text = self.current_text(&path).unwrap_or_default().to_string();
            let existed = !self
                .dry_write_idx
                .get(&path)
                .is_some_and(|&i| !self.dry_writes[i].existed);
            (path, existed, text)
        } else if let Some((target_day, day_file, rendered)) = self.new_journal_content.clone()
            && target_day == day
        {
            (day_file, false, rendered)
        } else {
            return Err(format!("cannot open the daily note of {date}"));
        };
        let after = if markdown.is_empty() {
            before.clone()
        } else {
            append_block(&before, markdown)
        };
        let orig_before = if existed {
            self.page_texts.get(&path).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        self.record_write(&path, existed, orig_before, after);
        Ok(())
    }

    fn replace_block(
        &mut self,
        _ext: &str,
        _reference: &str,
        _text: &str,
        _task: Option<&str>,
    ) -> Result<String, HostError> {
        Err("not available here".into())
    }

    fn insert_block(
        &mut self,
        _ext: &str,
        reference: &str,
        markdown: &str,
        at: InsertAt,
    ) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let (start_line, end_line) = self
            .block_of_line(&path, &content, line)
            .ok_or_else(|| format!("stale: {reference}"))?;
        let placement = match at {
            InsertAt::Before => Placement::Before,
            InsertAt::After => Placement::After,
            InsertAt::Child => Placement::Child,
        };
        let (edited, first) =
            insert_block_lines(&content, start_line, end_line, markdown, placement, "")
                .ok_or_else(|| "nothing to insert".to_string())?;
        let existed = !self
            .dry_write_idx
            .get(&path)
            .is_some_and(|&i| !self.dry_writes[i].existed);
        let orig_before = if existed {
            self.page_texts.get(&path).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        self.record_write(&path, existed, orig_before, edited.clone());
        let line_text = split_lines(&edited)
            .get(first)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        Ok(format_line_ref(&path, first, &line_text))
    }

    fn set_task(&mut self, _ext: &str, reference: &str, status: &str) -> Result<String, HostError> {
        let (path, content, line) = self.resolve_ref(reference)?;
        let wanted = status_from_checkbox(status.chars().next().unwrap_or(' '));
        let line_text = split_lines(&content)
            .get(line)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        let current = task_character(&line_text);
        let differs = match current {
            None => true,
            Some(c) => status_from_checkbox(c.chars().next().unwrap_or(' ')) != wanted,
        };
        let edited = if differs {
            // Update repeating habit checks in place (matching `docs/SYNTAX.md`).
            set_habit_check_status(&content, line, wanted, self.today)
        } else {
            content.clone()
        };
        if edited != content {
            let existed = !self
                .dry_write_idx
                .get(&path)
                .is_some_and(|&i| !self.dry_writes[i].existed);
            let orig_before = if existed {
                self.page_texts.get(&path).cloned().unwrap_or_default()
            } else {
                String::new()
            };
            self.record_write(&path, existed, orig_before, edited.clone());
        }
        let after_line = split_lines(&edited)
            .get(line)
            .map(|l| l.text.to_string())
            .unwrap_or_default();
        Ok(format_line_ref(&path, line, &after_line))
    }

    fn today(&mut self) -> String {
        iso_date(self.today)
    }

    fn now(&mut self) -> String {
        format!(
            "{} {:02}:{:02}",
            iso_date(self.now_local.date()),
            self.now_local.hour(),
            self.now_local.minute()
        )
    }

    fn week_start(&mut self) -> i64 {
        self.week_start
    }

    fn language(&mut self) -> String {
        lang_code(self.language).to_string()
    }

    fn ui_language(&mut self) -> String {
        lang_code(self.language).to_string()
    }

    fn timer(&mut self, _ext: &str, _seconds: i64, _label: &str) {}
    fn log(&mut self, _ext: &str, _message: &str) {}

    fn app(
        &mut self,
        _ext: &str,
        operation: &str,
        args: &VariantMap,
    ) -> Result<Variant, HostError> {
        if operation == "get" {
            let key = args.get("key").map(Variant::to_qstring).unwrap_or_default();
            return match key.as_str() {
                "journalsFolder" => Ok(vtext(&self.journals_folder)),
                "journalFileFormat" => Ok(vtext(&self.journal_file_format)),
                "journalTemplate" => Ok(vtext(&self.journal_template)),
                _ => Ok(Variant::Null),
            };
        }
        Ok(Variant::Null)
    }
}

fn run_habits_plugin_stateless(
    plugin: &ResolvedHabitsPlugin,
    command: &str,
    args: VariantMap,
    today: Date,
    language: UiLanguage,
    week_start: Weekday,
) -> Result<VariantMap, RpcError> {
    let module = compile_habits_module(&plugin.id, &plugin.hash, &plugin.bytes)?;
    let host = Rc::new(RefCell::new(StatelessHabitsHost {
        today,
        language,
        week_start: week_start.to_monday_one_offset() as i64,
    }));
    let engine = WasmEngine::new();
    let limits = WasmLimits {
        fuel: HABITS_LIST_FUEL,
        ..WasmLimits::default()
    };
    engine
        .start_with_engine(
            habits_wasmi_engine().clone(),
            host as Rc<RefCell<dyn Host>>,
            limits,
        )
        .map_err(|e| RpcError::internal(format!("Habits WASM engine failed to start: {e}")))?;
    let mut wp = WasmPlugin::new(&plugin.id, Vec::new()).permissions(plugin.permissions.clone());
    wp.name = plugin.title.clone();
    wp.data = plugin.data.clone();
    let loaded = engine.load_compiled(&wp, module);
    if !loaded.ok() {
        return Err(RpcError::internal(format!(
            "Habits plugin failed to load: {}",
            loaded.error
        )));
    }
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert("args".into(), Variant::Map(args));
    let res = engine.run_command(&plugin.id, command, &ctx);
    if !res.ok() {
        return Err(RpcError::internal(format!(
            "Habits plugin command `{command}` failed: {}",
            res.error
        )));
    }
    Ok(res.value.to_map())
}

#[allow(clippy::too_many_arguments)]
fn run_habits_plugin_indexed(
    plugin: &ResolvedHabitsPlugin,
    vault: &mut Vault,
    index: &VaultIndex,
    command: &str,
    args: VariantMap,
    target_day: Option<Date>,
    now_local: DateTime,
    tz: &TimeZone,
    language: UiLanguage,
) -> Result<(VariantMap, Vec<DryWrite>), RpcError> {
    let module = compile_habits_module(&plugin.id, &plugin.hash, &plugin.bytes)?;
    let limits = WasmLimits {
        fuel: HABITS_LIST_FUEL,
        ..WasmLimits::default()
    };
    let mut wp = WasmPlugin::new(&plugin.id, Vec::new()).permissions(plugin.permissions.clone());
    wp.name = plugin.title.clone();
    wp.data = plugin.data.clone();
    let mut ctx = VariantMap::new();
    ctx.insert("page".into(), vtext(""));
    ctx.insert("selection".into(), vtext(""));
    ctx.insert("args".into(), Variant::Map(args));

    if plugin.is_override {
        // User overrides get a full dry-run `NotebookHost` so they can inspect any page/block.
        let mut host_vault = Vault::new(
            vault.root_path(),
            vault.device_state_path(),
            vault.fs(),
            Arc::new(FixedVaultClock {
                now_ms: 0,
                time_zone: tz.clone(),
            }),
        );
        host_vault
            .open()
            .map_err(|e| RpcError::internal(format!("Habits override vault open failed: {e}")))?;
        let host_index = build_index(&mut host_vault);
        let cfg = vault.config().clone();
        let rc_vault = Rc::new(RefCell::new(host_vault));
        let rc_index = Rc::new(RefCell::new(host_index));
        let mut raw_host = NotebookHost::new(
            rc_vault,
            rc_index,
            HostOptions {
                now: Some(Rc::new(move || now_local)),
                language: lang_code(language).to_string(),
                ui_language: lang_code(language).to_string(),
                dry_run: true,
                update_index: false,
                ..HostOptions::default()
            },
        );
        raw_host.on_app = Some(Box::new(move |_, operation, op_args| {
            if operation == "get" {
                let key = op_args
                    .get("key")
                    .map(Variant::to_qstring)
                    .unwrap_or_default();
                return match key.as_str() {
                    "journalsFolder" => Ok(vtext(&cfg.journals_folder)),
                    "journalFileFormat" => Ok(vtext(&cfg.journal_file_format)),
                    "journalTemplate" => Ok(vtext(&cfg.journal_template)),
                    _ => Ok(Variant::Null),
                };
            }
            Ok(Variant::Null)
        }));
        let host = Rc::new(RefCell::new(raw_host));
        let engine = WasmEngine::new();
        engine
            .start_with_engine(
                habits_wasmi_engine().clone(),
                Rc::clone(&host) as Rc<RefCell<dyn Host>>,
                limits,
            )
            .map_err(|e| RpcError::internal(format!("Habits WASM engine failed to start: {e}")))?;
        let loaded = engine.load_compiled(&wp, module);
        if !loaded.ok() {
            return Err(RpcError::internal(format!(
                "Habits override plugin failed to load: {}",
                loaded.error
            )));
        }
        let res = engine.run_command(&plugin.id, command, &ctx);
        if !res.ok() {
            return Err(RpcError::internal(format!(
                "Habits override command `{command}` failed: {}",
                res.error
            )));
        }
        let writes = host.borrow().dry_writes().to_vec();
        return Ok((res.value.to_map(), writes));
    }

    let host = Rc::new(RefCell::new(HabitsPluginHost::from_index(
        vault, index, now_local, tz, language, target_day,
    )));
    let engine = WasmEngine::new();
    engine
        .start_with_engine(
            habits_wasmi_engine().clone(),
            Rc::clone(&host) as Rc<RefCell<dyn Host>>,
            limits,
        )
        .map_err(|e| RpcError::internal(format!("Habits WASM engine failed to start: {e}")))?;
    let loaded = engine.load_compiled(&wp, module);
    if !loaded.ok() {
        return Err(RpcError::internal(format!(
            "Habits plugin failed to load: {}",
            loaded.error
        )));
    }
    let res = engine.run_command(&plugin.id, command, &ctx);
    if !res.ok() {
        return Err(RpcError::internal(format!(
            "Habits plugin command `{command}` failed: {}",
            res.error
        )));
    }
    let writes = host.borrow().dry_writes.clone();
    Ok((res.value.to_map(), writes))
}

fn map_override_list_to_summary(listed: &VariantMap, today: Date) -> HabitsSummaryResult {
    let today_iso = iso_date(today);
    let items = listed
        .get("habits")
        .map(Variant::to_list)
        .unwrap_or_default();
    let mut habits = Vec::with_capacity(items.len());
    for item in items {
        let m = item.to_map();
        let id = m.get("id").map(Variant::to_qstring).unwrap_or_default();
        let name = m.get("name").map(Variant::to_qstring).unwrap_or_default();
        if id.is_empty() && name.is_empty() {
            continue;
        }
        let valid = m.get("valid").map(Variant::to_bool).unwrap_or(true);
        let streak_obj = m.get("streak").map(Variant::to_map).unwrap_or_default();
        let streak = streak_obj
            .get("current")
            .map(Variant::to_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let best_streak = streak_obj
            .get("longest")
            .map(Variant::to_i64)
            .unwrap_or(0)
            .max(0) as u32;
        let streak_unit = match streak_obj.get("unit").map(Variant::to_qstring).as_deref() {
            Some("days") => Some(HabitStreakUnit::Days),
            Some("times") => Some(HabitStreakUnit::Times),
            Some("weeks") => Some(HabitStreakUnit::Weeks),
            Some("months") => Some(HabitStreakUnit::Months),
            Some("years") => Some(HabitStreakUnit::Years),
            _ => None,
        };
        let completed_today = m
            .get("today")
            .map(|t| t.get("mark").to_qstring() == "done")
            .unwrap_or(false);
        let completion_rate = m.get("rate").and_then(|v| {
            let r = v.to_f64();
            (v.is_number() && r.is_finite()).then(|| (r * 100.0).round().clamp(0.0, 100.0) as u32)
        });
        let days = m.get("days").map(Variant::to_list).unwrap_or_default();
        let last14_days: Vec<bool> = days
            .iter()
            .rev()
            .take(14)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|d| d.get("state").to_qstring() == "done")
            .collect();
        let completed_dates: Vec<String> = m
            .get("completedDates")
            .map(|v| {
                v.to_list()
                    .into_iter()
                    .map(|x| x.to_qstring())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let skipped_dates: Vec<String> = m
            .get("skippedDates")
            .map(|v| {
                v.to_list()
                    .into_iter()
                    .map(|x| x.to_qstring())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let schedule_kind = if !valid {
            HabitScheduleKind::Invalid
        } else {
            HabitScheduleKind::Daily
        };
        let schedule_raw = (!valid)
            .then(|| m.get("schedule").map(Variant::to_qstring))
            .flatten();
        habits.push(HabitEntry {
            id,
            name,
            target_per_week: if valid { 7 } else { 0 },
            streak,
            completed_today,
            last14_days,
            schedule_kind,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_label: m
                .get("scheduleText")
                .map(Variant::to_qstring)
                .filter(|s| !s.is_empty()),
            schedule_raw,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            today_value: None,
            best_streak,
            streak_unit,
            completion_rate_30d: completion_rate.unwrap_or(0),
            completion_rate,
            scheduled_dates: None,
            completed_dates,
            skipped_dates,
            values_by_date: BTreeMap::new(),
        });
    }
    HabitsSummaryResult {
        today: listed
            .get("date")
            .map(Variant::to_qstring)
            .filter(|s| !s.is_empty())
            .unwrap_or(today_iso),
        habits,
        file_problem: None,
    }
}

/// Build the `habits.summary` snapshot relative to `today`, delegating habit discovery,
/// schedule parsing/formatting, and statistics to the active `nawyki` WASM plugin (or an
/// approved `overrides: nawyki` user WASM plugin) while reconciling `.brulion/habits.json`,
/// sync-conflict copies, and encrypted days in the host.
pub fn build_habits_summary(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
    language: UiLanguage,
) -> HabitsSummaryResult {
    clear_pending_toggle();
    let plugin = match resolve_habits_plugin(fs, vault.root_path(), index, language) {
        Ok(p) => p,
        Err(err) => {
            return HabitsSummaryResult {
                today: iso_date(today),
                habits: Vec::new(),
                file_problem: Some(err.message),
            };
        }
    };
    if plugin.is_override {
        let mut args = VariantMap::new();
        args.insert("date".into(), vtext(iso_date(today)));
        args.insert("days".into(), Variant::Int(14));
        args.insert("includeArchived".into(), Variant::Bool(false));
        args.insert("includeMarks".into(), Variant::Bool(true));
        return match run_habits_plugin_indexed(
            &plugin,
            vault,
            index,
            "list",
            args,
            None,
            today.at(12, 0, 0, 0),
            index.time_zone(),
            language,
        ) {
            Ok((listed, _)) => map_override_list_to_summary(&listed, today),
            Err(err) => HabitsSummaryResult {
                today: iso_date(today),
                habits: Vec::new(),
                file_problem: Some(err.message),
            },
        };
    }

    let week_start = sanitize_week_start(i64::from(vault.config().week_starts_on));
    // Without the file no habit has its ticks: none is shown rather than each with an empty
    // history.
    let (habits, file_problem) = match load_merged_habits(fs, vault, index) {
        Ok(merged) => {
            let names = shown_names(&merged.store, &merged.defined, None);
            let refs: Vec<&StoredHabit> = merged.store.habits.iter().map(|h| &**h).collect();
            match project_habits_via_plugin(&plugin, &refs, today, language, week_start) {
                Ok(projected) => {
                    let habits = projected
                        .into_iter()
                        .zip(names)
                        .map(|(habit, name)| HabitEntry { name, ..habit })
                        .collect();
                    (habits, None)
                }
                Err(err) => (Vec::new(), Some(err.message)),
            }
        }
        Err(unread) => (Vec::new(), Some(unread.message(language))),
    };
    HabitsSummaryResult {
        today: iso_date(today),
        habits,
        file_problem,
    }
}

fn habit_id(key: &str) -> String {
    format!("hab-{}", fnv1a64_hex(key.as_bytes()))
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
    clear_pending_toggle();
    let name = params.name.trim();
    if name.is_empty() {
        return Err(RpcError::invalid_params("Habit name cannot be empty"));
    }
    if params.schedule_kind == HabitScheduleKind::Invalid {
        return Err(RpcError::invalid_params("Habit schedule is not understood"));
    }

    let week_start = sanitize_week_start(i64::from(vault.config().week_starts_on));
    let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
    let MergedHabits {
        mut store, defined, ..
    } = merged;
    let name = name_of_definition_shown_as(&store, &defined, name);
    let key = fold_key(name);
    let defined_id = habit_id(&key);
    let id = store.free_id(&key);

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
        HabitScheduleKind::EveryNDays
        | HabitScheduleKind::MonthDay
        | HabitScheduleKind::TimesPerPeriod
        | HabitScheduleKind::Invalid => {
            return Err(RpcError::invalid_params(
                "Unsupported habit schedule kind for create",
            ));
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
        schedule_interval: None,
        month_day: None,
        schedule_period: None,
        schedule_times: None,
        schedule_raw: None,
        start_date: None,
        schedule_edited: false,
        kind: params.kind,
        target_value,
        unit,
        completed_dates: BTreeSet::new(),
        skipped_dates: BTreeSet::new(),
        open_dates: BTreeSet::new(),
        cleared_dates: BTreeSet::new(),
        journal_dates: BTreeSet::new(),
        values_by_date: BTreeMap::new(),
    };

    if params.write_to_markdown {
        remember_schedule(&mut store.deleted_ids, &new_habit);
    }
    let schedule_text = format_habit_schedule_md(&new_habit, language);
    let def = defined.iter().find(|def| def.key == key);
    let is_new_page = def.is_some_and(|def| def.new_to_view);
    let is_held_back = def.is_some_and(|def| store.is_held_back(def));
    let follower = store.follower(&defined_id, &key);
    let habit_idx = store.habits.len();
    store.keep_days_of_name(name);
    store.habits.push(new_habit.into());

    let mut to_write = None;
    match (def, follower) {
        // No note defines the name: the first definition written is this habit's, also when a habit
        // of the same name was made without one. A hidden one may be in a note that is not here
        // yet: it stays hidden from a habit that writes none.
        // If an active definition is already shown under this plain name (e.g. `- Bieg #zdrowie`
        // or `- [[Bieg]]`), recognize it instead of appending a duplicate block.
        (None, _) => {
            let mut others = store.habits[..habit_idx].iter();
            let is_free = !store.deleted_ids.contains(&hidden_name(&key))
                && !others.any(|h| fold_key(&h.name) == key);
            let already_defined_as_shown = defined.iter().any(|d| {
                !store.is_held_back(d)
                    && fold_key(&d.shown_name) == key
                    && store.follower(&d.habit.id, &d.key).is_some()
            });
            if (params.write_to_markdown && !already_defined_as_shown) || is_free {
                store.follow(habit_idx, &defined_id, &key);
            }
            if params.write_to_markdown && !already_defined_as_shown {
                to_write = Some(DefinitionWrite::Append);
            }
        }
        // It is another habit's, of this name or renamed in the view: one definition stays, for
        // nothing would read a second one, and this habit has its own schedule.
        (Some(_), Some(_)) => {}
        // A deleted habit's: it stays hidden from this one until it says what was chosen here. A
        // page that is held back is nobody's, and nobody deleted it: it is not changed.
        (Some(def), None) => {
            if is_held_back {
                store.hold_back(&key);
            }
            if params.write_to_markdown {
                let habit = &store.habits[habit_idx];
                match definition_in_line(vault, def, habit, &schedule_text) {
                    Some(change) if change.before == change.after => {
                        store.follow(habit_idx, &defined_id, &key);
                        store.note_page(habit_idx, def);
                    }
                    change => {
                        if !is_held_back {
                            store.hide_definitions(&key);
                            to_write = change.map(DefinitionWrite::InLine);
                        }
                    }
                }
            }
        }
    }

    // The notes may have checks of this name already.
    apply_journal_checks(&mut store, vault, index);
    let habit = &store.habits[habit_idx];
    let mut projected = project_habit_entry_checked(habit, today, language, week_start)?;
    save_habits_store(fs, vault.root_path(), &store, language)?;

    // Best effort: a note that cannot be read or written, or is not UTF-8, is left as it is. The
    // habit is in `.brulion/habits.json` all the same, with the schedule chosen here.
    let mut is_appended = false;
    match to_write {
        Some(DefinitionWrite::Append) => {
            let block = format!("- {}\n  habit:: {schedule_text}", habit.name);
            is_appended = append_definition(vault, habits_page(language), &block);
        }
        Some(DefinitionWrite::InLine(change)) => {
            let written = vault.write_text_if_unchanged(
                &change.path,
                &change.after,
                &change.before,
                ChangeSource::User,
            );
            if written == WriteOutcome::Written {
                let id = habit.id.clone();
                // Should this fail, the habit follows no note and keeps what it has.
                let _ = with_newest(|| {
                    let store = load_habits_file(fs, vault.root_path());
                    let mut store = store.map_err(|e| e.refusal(language))?;
                    let idx = store.habits.iter().position(|h| h.id == id);
                    if let Some(idx) = idx {
                        store.follow(idx, &defined_id, &key);
                        if is_new_page {
                            store.deleted_ids.insert(page_entry(&id));
                        }
                        save_habits_store(fs, vault.root_path(), &store, language)?;
                    }
                    Ok(())
                });
            }
        }
        None => {}
    }

    // The block written just now shows the name as any other does.
    let shown = is_appended.then(|| (key, plain_words(&store.habits[habit_idx].name)));
    projected.name = shown_names(&store, &defined, shown).swap_remove(habit_idx);
    Ok(HabitsToggleResult { habit: projected })
}

/// The name of the habit to make for `typed`: a definition no habit follows, which the view shows
/// under that name (without its tags, a link as its label), is that habit's, and it takes its whole
/// name with the days checked under it. Where two are shown so, the view shows their tags, and what
/// was typed stands for itself; so does a name that was itself deleted or renamed in the view. A page
/// that is held back beside such a definition is not shown, and has no say.
fn name_of_definition_shown_as<'a>(
    store: &HabitsStoreFile,
    defined: &'a [NoteHabit],
    typed: &'a str,
) -> &'a str {
    let key = fold_key(typed);
    let was_typed = [hidden_name(&key), format!("{FORMER_NAME_PREFIX}{key}")];
    if was_typed
        .iter()
        .any(|entry| store.deleted_ids.contains(entry))
    {
        return typed;
    }
    let is_shown = defined.iter().filter(|def| !store.is_held_back(def));
    if is_shown.clone().any(|def| def.key == key) {
        return typed;
    }
    let mut shown_so = is_shown.filter(|def| fold_key(&def.shown_name) == key);
    match (shown_so.next(), shown_so.next()) {
        (Some(def), None) if store.follower(&def.habit.id, &def.key).is_none() => &def.habit.name,
        _ => typed,
    }
}

/// The page new habits are defined on.
fn habits_page(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Pl => "Nawyki.md",
        UiLanguage::En | UiLanguage::De => "Habits.md",
    }
}

/// How the definition of a new habit comes into the notes.
enum DefinitionWrite {
    /// As the last block of the page new habits are defined on.
    Append,
    /// By changing the one that stands there.
    InLine(DefinitionChange),
}

/// A change of a note that brings a habit's definition in line with the habit.
struct DefinitionChange {
    path: String,
    before: String,
    after: String,
}

/// The change with which `def` says what `habit` shows, its schedule written as `schedule`: none
/// when it says so already. `None`: it cannot be made (the note is not UTF-8, the text is no
/// definition to the parser, has a comment or is gone by now, or would be read as something else).
fn definition_in_line(
    vault: &mut Vault,
    def: &NoteHabit,
    habit: &StoredHabit,
    schedule: &str,
) -> Option<DefinitionChange> {
    let before = read_utf8_for_edit(vault, &def.path).ok()??;
    let dialect = dialect_config(vault.config());
    let find = |text: &str| {
        let defs = scan_markdown_habit_defs(&def.path, text, &def.page_title, &dialect);
        defs.into_iter()
            .find(|found| found.key == def.key && found.is_proper && found.is_page == def.is_page)
    };
    let note_of = |text: &str| parse_note(&def.path, text, &dialect, &TimeZone::UTC);
    // What a page is as a habit, its two blocks of properties taken together.
    let of_page = |text: &str| page_habit(&note_of(text)).map(|page| page.to_habit());
    let is_page = def.is_page && def.is_proper;
    // A page's leading line that the frontmatter overrules is not the one to change.
    let changeable =
        |text: &str| find(text).filter(|found| !is_page || makes_the_page(found, &note_of(text)));
    let after = if is_page && shows_same(&of_page(&before)?, habit) {
        before.clone()
    } else if let Some(standing) = changeable(&before) {
        if standing.has_comment {
            return None;
        }
        if shows_same(&standing.to_habit(), habit) && !is_page {
            before.clone()
        } else {
            let after = update_habit_definition_in_text(&before, &standing, schedule)?;
            let read_back = find(&after)?;
            if read_back.block_id != standing.block_id || !shows_same(&read_back.to_habit(), habit)
            {
                return None;
            }
            after
        }
    } else if is_page {
        update_habit_in_frontmatter(&before, schedule)?
    } else {
        return None;
    };
    // The other block of properties has a say in what the page is: a `start:` there, say.
    if is_page && !shows_same(&of_page(&after)?, habit) {
        return None;
    }
    Some(DefinitionChange {
        path: def.path.clone(),
        before,
        after,
    })
}

/// `content` with `schedule` in place of the value of `habit` (else `nawyk`) in its frontmatter,
/// no other byte changed: the value stands on the key's line, plain or in quotes, which stay.
/// `None`: it is written otherwise (a list, over several lines, twice, with a comment or an anchor).
fn update_habit_in_frontmatter(content: &str, schedule: &str) -> Option<String> {
    let block = find_frontmatter(content)?;
    let lines = split_lines(content);
    let inner = lines.get(1..block.end_line)?;
    let of_key = |name: &str| -> Vec<usize> {
        let found = inner.iter().enumerate().filter(|(_, line)| {
            !line.text.starts_with([' ', '\t', '#'])
                && split_yaml_key_line(line.text)
                    .is_some_and(|key| key.key.eq_ignore_ascii_case(name))
        });
        found.map(|(at, _)| at + 1).collect()
    };
    let mut found = of_key("habit");
    if found.is_empty() {
        found = of_key("nawyk");
    }
    let [at] = found[..] else {
        return None;
    };
    let line = lines[at].text;
    let key = split_yaml_key_line(line)?;
    if yaml_comment_start(line, key.rest) < line.len() {
        return None;
    }
    let end = line.trim_end().len();
    // An anchor, an alias or a tag before the value (`&a pn`, `*a`, `!!str pn`) is none of it, and
    // another line may need it.
    let value = line
        .get(key.rest..end)
        .filter(|value| !value.is_empty() && !value.starts_with(['&', '*', '!']))?;
    let quote = ['"', '\'']
        .into_iter()
        .find(|&q| value.len() > 1 && value.starts_with(q) && value.ends_with(q))
        .map_or("", |q| if q == '"' { "\"" } else { "'" });
    let changed = format!(
        "{}{quote}{schedule}{quote}{}",
        &line[..key.rest],
        &line[end..]
    );
    let mut after = lines.clone();
    after[at].text = &changed;
    let after = join_lines(&after);

    // Read back: the value was all of the key's, and the new one is the schedule. Every other
    // property stays as it was.
    let text_of = |content: &str| {
        let properties = parse_frontmatter(content).data;
        let mut rest = properties.clone();
        let value = rest.remove(key.key.as_str()).map(|v| v.to_qstring());
        (value, rest)
    };
    let (old, rest_before) = text_of(content);
    let (new, rest_after) = text_of(&after);
    let inner = &value[quote.len()..value.len() - quote.len()];
    (old.as_deref() == Some(inner) && new.as_deref() == Some(schedule) && rest_before == rest_after)
        .then_some(after)
}

/// Puts `block` at the end of the note `path`, once more when another program changed the note
/// between the reading and the writing.
fn append_definition(vault: &mut Vault, path: &str, block: &str) -> bool {
    for _ in 0..2 {
        let Ok(existing) = read_utf8_for_edit(vault, path) else {
            return false;
        };
        let before = existing.unwrap_or_default();
        let after = append_block(&before, block);
        let outcome = vault.write_text_if_unchanged(path, &after, &before, ChangeSource::User);
        if outcome != WriteOutcome::Changed {
            return outcome == WriteOutcome::Written;
        }
    }
    false
}

/// Update an existing habit's name, schedule, or numeric goal in `.brulion/habits.json`.
pub fn update_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsUpdateParams,
    today: Date,
    language: UiLanguage,
) -> Result<HabitsToggleResult, RpcError> {
    clear_pending_toggle();
    if let Some(sk) = params.schedule_kind {
        match sk {
            HabitScheduleKind::Daily
            | HabitScheduleKind::TimesPerWeek
            | HabitScheduleKind::Weekdays => {}
            HabitScheduleKind::Invalid => {
                return Err(RpcError::invalid_params("Habit schedule is not understood"));
            }
            HabitScheduleKind::EveryNDays
            | HabitScheduleKind::MonthDay
            | HabitScheduleKind::TimesPerPeriod => {
                return Err(RpcError::invalid_params(
                    "Unsupported habit schedule kind for update",
                ));
            }
        }
    }
    let validated_name = if let Some(raw_name) = params.name.as_deref().map(str::trim) {
        if raw_name.is_empty() {
            return Err(RpcError::invalid_params("Habit name cannot be empty"));
        }
        Some(raw_name.to_string())
    } else {
        None
    };

    let week_start = sanitize_week_start(i64::from(vault.config().week_starts_on));
    let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
    let MergedHabits {
        mut store,
        defined,
        passed_over,
    } = merged;
    let habit_idx = store
        .habits
        .iter()
        .position(|h| h.id == params.habit_id)
        .ok_or_else(|| RpcError::not_found(format!("Habit not found: {}", params.habit_id)))?;
    let habit = &mut store.habits[habit_idx];

    let is_extended_schedule = matches!(
        habit.schedule_kind,
        HabitScheduleKind::EveryNDays
            | HabitScheduleKind::MonthDay
            | HabitScheduleKind::TimesPerPeriod
            | HabitScheduleKind::Invalid
    ) || (habit.schedule_kind == HabitScheduleKind::Weekdays
        && habit.schedule_interval.unwrap_or(1) > 1);
    if params.schedule_kind.is_none()
        && is_extended_schedule
        && (params.weekdays.is_some() || params.target_per_week.is_some())
    {
        return Err(RpcError::invalid_params(
            "Specify a basic scheduleKind when replacing an extended habit schedule",
        ));
    }

    // The form sends the name it shows: that is no other one.
    let shown = shown_names(&store, &defined, None).swap_remove(habit_idx);
    let habit = &mut store.habits[habit_idx];
    if let Some(name) = validated_name.filter(|name| *name != habit.name && *name != shown) {
        let former = habit.name.clone();
        let followers = store.followers(&defined);
        store.give_name(habit_idx, name);
        store.hold_pages_back(&defined, &former);
        store.keep_followers(&defined, &followers);
        store.remember_former_name(habit_idx, &former);
    }
    let habit = &mut store.habits[habit_idx];

    let has_schedule_change = params.schedule_kind.is_some()
        || params.weekdays.is_some()
        || params.target_per_week.is_some();
    if has_schedule_change {
        let before_schedule = (
            habit.schedule_kind,
            habit.target_per_week,
            habit.weekdays.clone(),
            habit.schedule_interval,
            habit.month_day,
            habit.schedule_period,
            habit.schedule_times,
            habit.schedule_raw.clone(),
        );
        if let Some(sk) = params.schedule_kind {
            habit.schedule_kind = sk;
            if matches!(
                sk,
                HabitScheduleKind::Daily
                    | HabitScheduleKind::TimesPerWeek
                    | HabitScheduleKind::Weekdays
            ) {
                habit.schedule_interval = None;
                habit.month_day = None;
                habit.schedule_period = None;
                habit.schedule_times = None;
                habit.schedule_raw = None;
            }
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
                habit.target_per_week = if habit.schedule_interval.unwrap_or(1) > 1 {
                    0
                } else {
                    u32::try_from(habit.weekdays.len()).unwrap_or(3).clamp(1, 7)
                };
            }
            HabitScheduleKind::EveryNDays
            | HabitScheduleKind::MonthDay
            | HabitScheduleKind::TimesPerPeriod
            | HabitScheduleKind::Invalid => {}
        }
        let after_schedule = (
            habit.schedule_kind,
            habit.target_per_week,
            habit.weekdays.clone(),
            habit.schedule_interval,
            habit.month_day,
            habit.schedule_period,
            habit.schedule_times,
            habit.schedule_raw.clone(),
        );
        if after_schedule != before_schedule {
            // The one the definition it follows writes, chosen again, is no other one: an edit of
            // the note is followed from here on. A page the older view did not read counts when
            // the habit says what it says by now.
            let taken = passed_over.iter().find(|page| {
                store.follower(&page.habit.id, &page.key) == Some(habit_idx)
                    && shows_same(&page.habit, &store.habits[habit_idx])
            });
            if let Some(page) = taken {
                store.note_page(habit_idx, page);
            }
            let followed = taken.or_else(|| {
                defined
                    .iter()
                    .find(|def| store.follower(&def.habit.id, &def.key) == Some(habit_idx))
            });
            let is_its_own =
                followed.is_some_and(|def| same_schedule(&def.habit, &store.habits[habit_idx]));
            let habit = &mut store.habits[habit_idx];
            habit.schedule_edited = !is_its_own;
            remember_schedule(&mut store.deleted_ids, habit);
        }
    }
    let habit = &mut store.habits[habit_idx];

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

    apply_journal_checks(&mut store, vault, index);
    let mut projected =
        project_habit_entry_checked(&store.habits[habit_idx], today, language, week_start)?;
    projected.name = shown_names(&store, &defined, None).swap_remove(habit_idx);
    save_habits_store(fs, vault.root_path(), &store, language)?;
    Ok(HabitsToggleResult { habit: projected })
}

/// A page's habit, read before the page is renamed ([`habit_of_page`]).
pub(crate) struct HabitOfPage {
    /// The habits as they were then, with the days checked in the notes.
    store: HabitsStoreFile,
    idx: usize,
    /// The page's name as names are compared.
    key: String,
}

/// The habit of `.brulion/habits.json` that follows the page `path`, before that page is renamed.
/// `None` also when the file has no such habit yet: the page then is one under its new name.
pub(crate) fn habit_of_page(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    path: &str,
) -> Option<HabitOfPage> {
    index.note(path).and_then(page_habit)?;
    let stored = load_habits_file(fs, vault.root_path()).ok()?;
    let in_file = stored.habits.len();
    let MergedHabits { store, defined, .. } = merged_with_notes(stored, vault, index, None);
    let def = defined.iter().find(|def| def.is_page && def.path == path)?;
    let idx = store.follower(&def.habit.id, &def.key)?;
    let key = def.key.clone();
    (idx < in_file).then_some(HabitOfPage { store, idx, key })
}

/// After its page was renamed to `title`: the habit goes on following it, is called so as well and
/// keeps its days. One that was renamed in the view keeps the name typed there. Nothing is changed
/// where another habit has the page's new name.
pub(crate) fn rename_habit_of_page(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    habit: HabitOfPage,
    title: &str,
    language: UiLanguage,
) -> Result<(), RpcError> {
    let HabitOfPage {
        mut store,
        idx,
        key: old_key,
    } = habit;
    let title = title.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    let key = fold_key(&title);
    let mut others = store.habits.iter().enumerate();
    if key.is_empty() || others.any(|(at, h)| at != idx && fold_key(&h.name) == key) {
        return Ok(());
    }
    let former = store.habits[idx].name.clone();
    // A habit renamed in the view keeps the name typed there, but the page's checks, which may be
    // its as well ("Bieg #rano" of the page "Bieg"), have another one now: its days stay with it.
    let is_named_like_the_page = fold_key(&former) == old_key;
    let name = if is_named_like_the_page {
        title
    } else {
        former.clone()
    };
    store.give_name(idx, name);
    if is_named_like_the_page {
        store.remember_former_name(idx, &former);
    }
    if key != old_key {
        // A page that gets the old name later defines another habit.
        let old = habit_id(&old_key);
        if store.habits[idx].id == old {
            let id = store.free_id(&key);
            store.give_id(idx, id);
        }
        let followed = follows_entry(&store.habits[idx].id, &old);
        store.deleted_ids.remove(&followed);
        store.follow(idx, &habit_id(&key), &key);
    }
    // The checks that were links to the page have its new name by now: they are the habit's, and
    // their days are copies again, not the file's own.
    apply_journal_checks(&mut store, vault, index);
    save_habits_store(fs, vault.root_path(), &store, language).map(|_| ())
}

/// Delete a habit by id from `.brulion/habits.json`.
pub fn delete_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsDeleteParams,
    language: UiLanguage,
) -> Result<HabitsDeleteResult, RpcError> {
    clear_pending_toggle();
    let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
    let MergedHabits {
        mut store,
        defined,
        passed_over,
    } = merged;
    let followers = store.followers(&defined);
    let beside_pages = store.followers(&passed_over);
    let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut store.habits)
        .into_iter()
        .partition(|h| h.id == params.habit_id);
    store.habits = kept;
    let deleted = !gone.is_empty();
    if deleted {
        // The definitions it followed bring no habit back.
        for (def, follower) in defined.iter().zip(&followers) {
            let is_gone = store.habits.iter().all(|h| h.id != def.habit.id);
            if is_gone && follower.as_ref() == Some(&params.habit_id) {
                store.deleted_ids.insert(def.habit.id.clone());
            }
        }
        store.deleted_ids.insert(params.habit_id.clone());
        let memories = [
            schedule_memory_prefix(&params.habit_id),
            follows_entry(&params.habit_id, ""),
            page_entry(&params.habit_id),
        ];
        store
            .deleted_ids
            .retain(|entry| !memories.iter().any(|memory| entry.starts_with(memory)));
        for key in gone.iter().map(|h| fold_key(&h.name)) {
            if key.is_empty() || store.habits.iter().any(|h| fold_key(&h.name) == key) {
                continue;
            }
            // A renamed habit may follow the definition of this name: it goes on doing so.
            let def = defined.iter().find(|def| def.key == key);
            if def.is_some_and(|def| store.follower(&def.habit.id, &key).is_some()) {
                let former = format!("{FORMER_NAME_PREFIX}{key}");
                store.deleted_ids.insert(former);
            } else {
                store.hide_definitions(&key);
            }
        }
        // It followed another definition of the name than this page: added again, it does so again.
        for (page, follower) in passed_over.iter().zip(&beside_pages) {
            if follower.as_ref() == Some(&params.habit_id) {
                store.hold_back(&page.key);
            }
        }
        for habit in &gone {
            store.hold_pages_back(&defined, &habit.name);
        }
        store.keep_followers(&defined, &followers);
        save_habits_store(fs, vault.root_path(), &store, language)?;
    }
    Ok(HabitsDeleteResult {
        deleted,
        habit_id: params.habit_id.clone(),
    })
}

/// Remembered toggle decision across a single `with_newest` retry so a concurrent sync bringing
/// the same tick in between does not make `habits.toggle` flip the day back.
struct PendingToggle {
    fs: Weak<dyn VaultFs>,
    vault_root: String,
    habit_id: String,
    target_iso: String,
    now_local: DateTime,
    state: HabitLogState,
}

thread_local! {
    static PENDING_TOGGLE: RefCell<Option<PendingToggle>> = const { RefCell::new(None) };
}

fn clear_pending_toggle() {
    PENDING_TOGGLE.with(|slot| {
        slot.borrow_mut().take();
    });
}

fn take_matching_pending_toggle(
    vault: &Vault,
    habit_id: &str,
    target_iso: &str,
    now_local: DateTime,
) -> Option<HabitLogState> {
    let pending = PENDING_TOGGLE.with(|slot| slot.borrow_mut().take())?;
    let fs_weak = Arc::downgrade(&vault.fs());
    if pending.fs.strong_count() > 0
        && Weak::ptr_eq(&pending.fs, &fs_weak)
        && pending.vault_root == vault.root_path()
        && pending.habit_id == habit_id
        && pending.target_iso == target_iso
        && pending.now_local == now_local
    {
        Some(pending.state)
    } else {
        None
    }
}

/// Log a habit check-in state (`done | skipped | clear`) or numeric `value` for any date, writing
/// the day's check into its daily note(s) per `docs/SYNTAX.md` ("Habits", "What Brulion writes").
/// Returns the updated [`HabitsToggleResult`] together with any modified daily-note `(path, text)`
/// pairs so open editor sessions can stay synchronized.
pub fn log_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &HabitsLogParams,
    now_local: DateTime,
    tz: &TimeZone,
    language: UiLanguage,
) -> Result<(HabitsToggleResult, Vec<(String, String)>), RpcError> {
    let today = now_local.date();
    let target_date = match params.date.as_deref().map(str::trim) {
        Some(raw) if !raw.is_empty() => parse_iso_date(raw)
            .ok_or_else(|| RpcError::invalid_params(format!("Invalid habit date: {raw}")))?,
        _ => today,
    };
    let target_iso = iso_date(target_date);

    if params.state.is_some() || params.value.is_some() {
        clear_pending_toggle();
        let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
        return log_habit_with_merged(
            fs,
            vault,
            index,
            merged,
            params,
            params.state,
            target_date,
            now_local,
            tz,
            language,
        );
    }

    let pending = take_matching_pending_toggle(vault, &params.habit_id, &target_iso, now_local);
    let is_retry = pending.is_some();
    let merged = load_merged_habits(fs, vault, index).map_err(|e| e.refusal(language))?;
    let decided_state = match pending {
        Some(state) => state,
        None => {
            let habit = merged
                .store
                .habits
                .iter()
                .find(|h| h.id == params.habit_id)
                .ok_or_else(|| {
                    RpcError::not_found(format!("Habit not found: {}", params.habit_id))
                })?;
            if habit.schedule_kind == HabitScheduleKind::Invalid {
                return Err(RpcError::invalid_params("Habit schedule is not understood"));
            }
            if habit.completed_dates.contains(&target_iso) {
                HabitLogState::Clear
            } else {
                HabitLogState::Done
            }
        }
    };

    let result = log_habit_with_merged(
        fs,
        vault,
        index,
        merged,
        params,
        Some(decided_state),
        target_date,
        now_local,
        tz,
        language,
    );
    if !is_retry && matches!(&result, Err(e) if e.code == STORE_CHANGED) {
        PENDING_TOGGLE.with(|slot| {
            *slot.borrow_mut() = Some(PendingToggle {
                fs: Arc::downgrade(&vault.fs()),
                vault_root: vault.root_path().to_string(),
                habit_id: params.habit_id.clone(),
                target_iso,
                now_local,
                state: decided_state,
            });
        });
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn log_habit_with_merged(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    merged: MergedHabits,
    params: &HabitsLogParams,
    explicit_state: Option<HabitLogState>,
    target_date: Date,
    now_local: DateTime,
    tz: &TimeZone,
    language: UiLanguage,
) -> Result<(HabitsToggleResult, Vec<(String, String)>), RpcError> {
    let today = now_local.date();
    let target_iso = iso_date(target_date);
    let week_start = sanitize_week_start(i64::from(vault.config().week_starts_on));
    let MergedHabits {
        mut store, defined, ..
    } = merged;
    let habit_idx = store
        .habits
        .iter()
        .position(|h| h.id == params.habit_id)
        .ok_or_else(|| RpcError::not_found(format!("Habit not found: {}", params.habit_id)))?;
    let habit_name = store.habits[habit_idx].name.clone();
    let habit_kind = store.habits[habit_idx].kind;
    let target_value = store.habits[habit_idx].target_value;
    let schedule_kind = store.habits[habit_idx].schedule_kind;
    let was_done = store.habits[habit_idx]
        .completed_dates
        .contains(&target_iso);
    let was_recorded = store.habits[habit_idx].is_recorded(&target_iso);
    if schedule_kind == HabitScheduleKind::Invalid {
        return Err(RpcError::invalid_params("Habit schedule is not understood"));
    }

    let mut value_update: Option<Option<f64>> = None;
    let desired_state = if let Some(val) = params.value
        && val.is_finite()
    {
        if val <= 0.0 {
            value_update = Some(None);
            HabitDayState::Open
        } else {
            let rounded = (val * 100.0).round() / 100.0;
            value_update = Some(Some(rounded));
            let target = target_value.unwrap_or(1.0);
            if rounded >= target {
                HabitDayState::Done
            } else {
                HabitDayState::Open
            }
        }
    } else if let Some(state) = explicit_state {
        match state {
            HabitLogState::Done => {
                if habit_kind == HabitKind::Numeric
                    && let Some(tv) = target_value
                {
                    let existing_val = store.habits[habit_idx]
                        .values_by_date
                        .get(&target_iso)
                        .copied();
                    if existing_val.is_none_or(|v| v < tv) {
                        value_update = Some(Some(tv));
                    }
                }
                HabitDayState::Done
            }
            HabitLogState::Skipped => {
                value_update = Some(None);
                HabitDayState::Skipped
            }
            HabitLogState::Clear => {
                value_update = Some(None);
                HabitDayState::Open
            }
        }
    } else {
        // Default toggle semantics when neither value nor state is supplied.
        if !was_done {
            if habit_kind == HabitKind::Numeric
                && let Some(tv) = target_value
            {
                value_update = Some(Some(tv));
            }
            HabitDayState::Done
        } else {
            value_update = Some(None);
            HabitDayState::Open
        }
    };

    let checks = HabitChecks::new(&store);
    let wanted = WantedCheck {
        habit_idx,
        is_page: defined
            .iter()
            .any(|def| def.is_page && def.key == fold_key(&habit_name)),
        habit_name: &habit_name,
        day: target_date,
        state: desired_state,
    };
    let has_conflict_copy_for_day = conflict_copies_of_days(vault)
        .iter()
        .any(|(day, _)| *day == target_date);
    let has_former_collision = checks
        .former
        .iter()
        .any(|(k, _)| *k == habit_check_key(&habit_name));
    let defined_in_notes = defined.iter().any(|def| def.key == fold_key(&habit_name));
    let is_encrypted_day = encrypted_note_of(vault, target_date).is_some();
    let plugin = resolve_habits_plugin(fs, vault.root_path(), index, language)?;

    let planned = if plugin.is_override {
        let state_word = match desired_state {
            HabitDayState::Done => "done",
            HabitDayState::Skipped => "skipped",
            HabitDayState::Open => "open",
        };
        let mut args = VariantMap::new();
        args.insert("name".into(), vtext(&habit_name));
        args.insert("state".into(), vtext(state_word));
        args.insert("date".into(), vtext(&target_iso));
        let (resp, dry_writes) = run_habits_plugin_indexed(
            &plugin,
            vault,
            index,
            "set",
            args,
            Some(target_date),
            now_local,
            tz,
            language,
        )?;
        let error = resp
            .get("error")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if error == "bad_name" {
            None
        } else if !error.is_empty() {
            plan_habit_check(
                vault,
                &checks,
                &wanted,
                &Now::new(now_local, tz.clone()),
                language,
            )?
        } else if is_encrypted_day && dry_writes.iter().any(|w| !w.existed) {
            None
        } else {
            let edits: Vec<NoteEdit> = dry_writes
                .into_iter()
                .filter(|w| w.before != w.after || !w.existed)
                .map(|w| NoteEdit {
                    path: w.path,
                    before: w.existed.then_some(w.before),
                    after: w.after,
                })
                .collect();
            Some(PlannedCheck {
                in_note: desired_state != HabitDayState::Open || !edits.is_empty(),
                edits,
            })
        }
    } else if !is_encrypted_day
        && !has_conflict_copy_for_day
        && !has_former_collision
        && defined_in_notes
    {
        let state_word = match desired_state {
            HabitDayState::Done => "done",
            HabitDayState::Skipped => "skipped",
            HabitDayState::Open => "open",
        };
        let mut args = VariantMap::new();
        args.insert("name".into(), vtext(&habit_name));
        args.insert("state".into(), vtext(state_word));
        args.insert("date".into(), vtext(&target_iso));
        let (resp, dry_writes) = run_habits_plugin_indexed(
            &plugin,
            vault,
            index,
            "set",
            args,
            Some(target_date),
            now_local,
            tz,
            language,
        )?;
        let error = resp
            .get("error")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        if error == "bad_name" {
            None
        } else if error == "habit_not_found" {
            plan_habit_check(
                vault,
                &checks,
                &wanted,
                &Now::new(now_local, tz.clone()),
                language,
            )?
        } else if !error.is_empty() {
            return Err(RpcError::internal(format!(
                "Habits plugin `set` failed: {error}"
            )));
        } else {
            let existed_check = resp
                .get("before")
                .is_some_and(|v| !v.to_qstring().is_empty());
            let dialect = dialect_config(vault.config());
            let edits: Vec<NoteEdit> = dry_writes
                .into_iter()
                .filter(|w| w.before != w.after)
                .map(|w| NoteEdit {
                    path: w.path,
                    before: w.existed.then_some(w.before),
                    after: w.after,
                })
                .collect();
            let read_back_ok = desired_state == HabitDayState::Open
                || if edits.is_empty() {
                    existed_check
                } else {
                    edits.iter().any(|edit| {
                        parse_note(&edit.path, &edit.after, &dialect, tz)
                            .blocks
                            .iter()
                            .filter_map(check_of)
                            .any(|(name, state)| {
                                state == wanted.state
                                    && checks.owner(name) == Some(wanted.habit_idx)
                                    && (!wanted.is_page
                                        || fold_key(&plain_words(name))
                                            == fold_key(wanted.habit_name))
                            })
                    })
                };
            if !read_back_ok {
                None
            } else {
                Some(PlannedCheck {
                    in_note: desired_state != HabitDayState::Open
                        || existed_check
                        || !edits.is_empty(),
                    edits,
                })
            }
        }
    } else {
        plan_habit_check(
            vault,
            &checks,
            &wanted,
            &Now::new(now_local, tz.clone()),
            language,
        )?
    };

    let in_note = planned.as_ref().is_some_and(|p| p.in_note);
    if planned
        .iter()
        .flat_map(|p| p.edits.iter())
        .any(|note| note.before.is_none())
    {
        // The day's first note has only this check: what other habits have on that day, copied from
        // a note that is not here (deleted, not synced yet), is the file's own from now on.
        store.own_day(&target_iso);
    }
    let habit = &mut store.habits[habit_idx];
    match desired_state {
        HabitDayState::Open if !in_note => {
            // Of a note that cannot be read the copy stays; else the day is the file's own.
            habit.completed_dates.remove(&target_iso);
            habit.skipped_dates.remove(&target_iso);
            habit.journal_dates.remove(&target_iso);
            if was_recorded && !habit.open_dates.contains(&target_iso) {
                habit.cleared_dates.insert(target_iso.clone());
            }
        }
        _ => habit.set_day(&target_iso, desired_state, in_note),
    }
    match value_update {
        Some(Some(v)) => {
            habit.values_by_date.insert(target_iso, v);
        }
        Some(None) => {
            habit.values_by_date.remove(&target_iso);
        }
        None => {}
    }
    let mut projected = project_habit_entry_checked(habit, today, language, week_start)?;
    projected.name = shown_names(&store, &defined, None).swap_remove(habit_idx);

    // The file first, for it can be put back without touching a note of the person: the day is set
    // in both or in neither.
    let in_file = save_habits_store(fs, vault.root_path(), &store, language)?;
    let edits = planned.map_or_else(Vec::new, |p| p.edits);
    let in_notes = write_note_edits(vault, &edits);
    sync_vault_events(vault, index);
    if let Err(error) = in_notes {
        // Failing as well, it leaves a copy no check of the note bears out: the note wins.
        if let Some(before) = &store.kept.mark {
            put_back_store(fs, vault.root_path(), HABITS_FILE, before, &in_file);
        }
        return Err(error);
    }
    let modified = edits.into_iter().map(|note| (note.path, note.after));
    Ok((HabitsToggleResult { habit: projected }, modified.collect()))
}

/// Before the daily note `path` is encrypted: its checks go into `.brulion/habits.json`, also those
/// written by hand since the last tick in the view. The index does not read an encrypted note. A
/// file that cannot take them keeps the note as it is: its ticks would be gone from the view. The
/// file is plain: a habit defined in that note alone is not put into it.
pub(crate) fn keep_habit_days_of(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    path: &str,
    language: UiLanguage,
) -> Result<(), RpcError> {
    let Some(day) = day_of_note(path, &dialect_config(vault.config())).map(iso_date) else {
        return Ok(());
    };
    let store = match load_habits_file(fs, vault.root_path()) {
        Ok(store) => store,
        Err(unread) if has_ticks(index, path) => return Err(unread.refusal(language)),
        Err(_) => return Ok(()),
    };
    // A copy whose check was taken out by hand goes now: nothing contradicts it later.
    let had = (store.has_copies(&day), store.has_open_copies(&day));
    let store = merged_with_notes(store, vault, index, Some(path)).store;
    if had.0 || store.has_copies(&day) {
        save_habits_store(fs, vault.root_path(), &store, language)?;
    } else if had.1 || store.has_open_copies(&day) {
        // An open check is no tick: without its copy only a start may move, so a file that cannot
        // take it does not keep the note from being encrypted.
        let saved = save_habits_store(fs, vault.root_path(), &store, language);
        if let Err(error) = saved
            && error.code == STORE_CHANGED
        {
            return Err(error);
        }
    }
    Ok(())
}

/// Whether the note `path` has a done or skipped check of a habit.
fn has_ticks(index: &VaultIndex, path: &str) -> bool {
    index.note(path).is_some_and(|note| {
        let mut checks = note.blocks.iter().filter_map(check_of);
        checks.any(|(_, state)| state != HabitDayState::Open)
    })
}

/// The day of a sync conflict copy of a daily note.
fn conflict_day_of_note(path: &str, dialect: &DialectConfig) -> Option<Date> {
    let original = conflict_original(path)?;
    day_of_note(&original, dialect)
}

/// If exactly one plain daily note exists in `vault` that is not yet in `index`, returns its day.
fn renamed_to_daily_note(
    vault: &mut Vault,
    index: &VaultIndex,
    dialect: &DialectConfig,
) -> Option<Date> {
    let candidates: Vec<(String, Date)> = vault
        .markdown_files()
        .into_iter()
        .filter(|file| !is_any_conflict_copy(&file.path) && index.note(&file.path).is_none())
        .filter_map(|file| Some((file.path.clone(), day_of_note(&file.path, dialect)?)))
        .collect();
    let mut readable = None;
    for (path, date) in candidates {
        if vault.read_text(&path).is_some() {
            if readable.is_some() {
                return None;
            }
            readable = Some(date);
        }
    }
    readable
}

/// Non-open habit checks from a conflict copy that has just been deleted or moved out of conflict.
fn checks_of_gone_conflict_copy(
    vault: &mut Vault,
    trash: &[brulion_vault::FileStat],
    copy_path: &str,
    dialect: &DialectConfig,
) -> Vec<(String, HabitDayState)> {
    let norm = paths::normalize(copy_path);
    let trashed = trash
        .iter()
        .filter_map(|item| {
            let info = vault.trash_info(&item.path);
            (info.original == norm).then_some((info.deleted_at_ms.unwrap_or(0), &item.path))
        })
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)))
        .map(|(_, path)| path.clone());
    let cached = take_cached_conflict_copy_checks(vault, copy_path);
    let checks = if let Some(trash_path) = trashed
        && let Some(text) = vault.read_text(&trash_path)
    {
        extract_checks_from_text(copy_path, &text, dialect)
    } else {
        cached.unwrap_or_default()
    };
    invalidate_conflict_copy_cache(vault, copy_path);
    checks
        .into_iter()
        .filter(|(_, state)| *state != HabitDayState::Open)
        .collect()
}

/// After the notes `paths` were deleted or given other names, before the index hears of it: the
/// days ticked in the daily ones are `.brulion/habits.json`'s own from now on, as a new note of
/// such a day says nothing of them. When a single plain daily note is renamed to another day, its
/// own journal-backed ticks move off the old day while leaving file-owned ticks and sibling notes
/// untouched. Deleting a conflict copy preserves ticks that only that copy carried. A file that
/// cannot take them stays as it is: the checks are in the notes still, in the trash or under their
/// other names.
pub(crate) fn own_habit_days_of(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    paths: &[String],
) {
    let dialect = dialect_config(vault.config());
    let gone: Vec<&String> = paths.iter().filter(|path| !vault.exists(path)).collect();
    let language = UiLanguage::default(); // Of a reason nobody hears.

    // A single plain daily note renamed to another day moves its own ticks off the old day.
    if gone.len() == 1
        && let Some(old_path) = gone.first().copied()
        && !is_encrypted_note_path(old_path)
        && let Some(old_date) = day_of_note(old_path, &dialect)
        && let Some(new_date) = renamed_to_daily_note(vault, index, &dialect)
    {
        if new_date == old_date {
            return;
        }
        let old_day = iso_date(old_date);
        let _ = with_newest(|| {
            let store = load_habits_file(fs, vault.root_path());
            let store = store.map_err(|e| e.refusal(language))?;
            let mentions_old = store.habits.iter().any(|h| {
                h.completed_dates.contains(&old_day)
                    || h.skipped_dates.contains(&old_day)
                    || h.open_dates.contains(&old_day)
                    || h.journal_dates.contains(&old_day)
            });
            if !mentions_old {
                return Ok(());
            }
            let mut store = merged_with_notes(store, vault, index, None).store;
            if encrypted_days(vault).contains(&old_date) {
                return Ok(());
            }
            for habit in &mut store.habits {
                if habit.journal_dates.remove(&old_day) {
                    habit.completed_dates.remove(&old_day);
                    habit.skipped_dates.remove(&old_day);
                }
                habit.open_dates.remove(&old_day);
                habit.follow_notes(&DAYS_FROM_NOTES);
            }
            // Restore checks from any sibling notes or conflict copies still standing on old_date.
            let checks = HabitChecks::new(&store);
            let mut owners: HashMap<String, Option<usize>> = HashMap::new();
            let mut found: Vec<Option<HabitDayState>> = vec![None; store.habits.len()];
            for journal in index.journals().iter() {
                if journal.date == old_date
                    && journal.path.as_ref() != old_path.as_str()
                    && let Some(note) = index.note(&journal.path)
                {
                    for (text, state) in note.blocks.iter().filter_map(check_of) {
                        let owner = *owners
                            .entry(text.to_string())
                            .or_insert_with(|| checks.owner(text));
                        if let Some(owner) = owner {
                            found[owner] = Some(found[owner].map_or(state, |prev| state.max(prev)));
                        }
                    }
                }
            }
            for (date, copy_checks) in conflict_copy_checks_of_days(vault, &dialect) {
                if date == old_date {
                    for (text, state) in copy_checks {
                        let owner = *owners
                            .entry(text.clone())
                            .or_insert_with(|| checks.owner(&text));
                        if let Some(owner) = owner {
                            found[owner] = Some(found[owner].map_or(state, |prev| state.max(prev)));
                        }
                    }
                }
            }
            for (owner, state) in found.into_iter().enumerate() {
                if let Some(state) = state {
                    let habit = &mut store.habits[owner];
                    let is_done = habit.completed_dates.contains(&old_day);
                    let is_taken = match state {
                        HabitDayState::Open => !is_done && !habit.skipped_dates.contains(&old_day),
                        HabitDayState::Skipped => !is_done,
                        HabitDayState::Done => true,
                    };
                    if is_taken {
                        habit.set_day(&old_day, state, true);
                    }
                    habit.follow_notes(&DAYS_FROM_NOTES);
                }
            }
            save_habits_store(fs, vault.root_path(), &store, language)?;
            Ok(())
        });
        return;
    }

    let mut days: Vec<(String, &String)> = Vec::new();
    let mut conflict_days: Vec<(Date, &String)> = Vec::new();
    for path in gone {
        if let Some(date) = day_of_note(path, &dialect) {
            days.push((iso_date(date), path));
        } else if let Some(date) = conflict_day_of_note(path, &dialect) {
            conflict_days.push((date, path));
        }
    }
    if days.is_empty() && conflict_days.is_empty() {
        return;
    }
    let deleted_conflict_checks: Vec<(Date, Vec<(String, HabitDayState)>)> =
        if conflict_days.is_empty() {
            Vec::new()
        } else {
            let trash = vault.trash();
            conflict_days
                .iter()
                .map(|(date, path)| {
                    (
                        *date,
                        checks_of_gone_conflict_copy(vault, &trash, path, &dialect),
                    )
                })
                .collect()
        };
    let _ = with_newest(|| {
        let store = load_habits_file(fs, vault.root_path());
        let mut store = store.map_err(|e| e.refusal(language))?;
        let had_copies = days.iter().any(|(day, _)| store.has_copies(day))
            || conflict_days
                .iter()
                .any(|(day, _)| store.has_copies(&iso_date(*day)));
        let any_regular_ticks = days.iter().any(|(_, path)| has_ticks(index, path));
        let any_conflict_ticks = deleted_conflict_checks
            .iter()
            .any(|(_, checks)| !checks.is_empty());
        // Merging reads every note: not for days without a tick.
        if !had_copies && !any_regular_ticks && !any_conflict_ticks {
            return Ok(());
        }
        // The index has no encrypted note: what was ticked in it is in the file alone.
        for (day, _) in days.iter().filter(|(_, path)| is_encrypted_note_path(path)) {
            store.own_day(day);
        }
        let mut store = merged_with_notes(store, vault, index, None).store;
        let owned = days.iter().filter(|(day, _)| store.own_day(day)).count();
        let mut conflict_owned = false;
        if any_conflict_ticks {
            let checks = HabitChecks::new(&store);
            for (date, checks_in_copy) in &deleted_conflict_checks {
                if checks_in_copy.is_empty() {
                    continue;
                }
                let mut best_by_owner: HashMap<usize, HabitDayState> = HashMap::new();
                for (text, state) in checks_in_copy {
                    if let Some(owner) = checks.owner(text) {
                        best_by_owner
                            .entry(owner)
                            .and_modify(|prev| *prev = (*prev).max(*state))
                            .or_insert(*state);
                    }
                }
                let day = iso_date(*date);
                for (owner, state) in best_by_owner {
                    let habit = &mut store.habits[owner];
                    let current = if habit.completed_dates.contains(&day) {
                        HabitDayState::Done
                    } else if habit.skipped_dates.contains(&day) {
                        HabitDayState::Skipped
                    } else {
                        HabitDayState::Open
                    };
                    if state > current {
                        habit.set_day(&day, state, false);
                        habit.follow_notes(&DAYS_FROM_NOTES);
                        conflict_owned = true;
                    }
                }
            }
        }
        // A copy whose check was taken out by hand goes, or it would count again without the note.
        if had_copies || owned > 0 || conflict_owned {
            save_habits_store(fs, vault.root_path(), &store, language)?;
        }
        Ok(())
    });
}

/// Toggle one habit completion for `params.date` (or `today` when omitted) and write the check
/// into that day's daily note(s) and `.brulion/habits.json` over `VaultFs`.
pub fn toggle_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &mut VaultIndex,
    params: &HabitsToggleParams,
    now_local: DateTime,
    tz: &TimeZone,
    language: UiLanguage,
) -> Result<(HabitsToggleResult, Vec<(String, String)>), RpcError> {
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
        now_local,
        tz,
        language,
    )
}

fn format_habit_schedule_md(habit: &StoredHabit, language: UiLanguage) -> String {
    if habit.schedule_kind == HabitScheduleKind::Invalid {
        return habit.schedule_raw.clone().unwrap_or_default();
    }
    if let Ok(plugin) = resolve_builtin_habits_plugin() {
        let mut item = VariantMap::new();
        item.insert("id".into(), vtext(&habit.id));
        item.insert("scheduleSpec".into(), schedule_spec_variant(habit));
        let mut args = VariantMap::new();
        args.insert("date".into(), vtext("2026-01-01"));
        args.insert("lang".into(), vtext(lang_code(language)));
        args.insert("habits".into(), Variant::List(vec![Variant::Map(item)]));
        if let Ok(resp) = run_habits_plugin_stateless(
            &plugin,
            "stats",
            args,
            jiff::civil::date(2026, 1, 1),
            language,
            Weekday::Monday,
        ) && let Some(first) = resp
            .get("habits")
            .and_then(|v| v.to_list().into_iter().next())
        {
            let label = first.get("scheduleLabel").to_qstring();
            if !label.is_empty() {
                return label;
            }
        }
    }
    habit.schedule_raw.clone().unwrap_or_default()
}

/// The habits of `.brulion/habits.json`; an empty store only when there is no such file.
fn load_habits_file(fs: &dyn VaultFs, vault_root: &str) -> Result<HabitsStoreFile, UnreadStore> {
    let read = read_store(fs, vault_root, HABITS_FILE)?;
    let mut store = HabitsStoreFile::default();
    store.kept.mark = Some(read.mark);
    let Some(json) = read.json else {
        return Ok(store);
    };
    let (file, unread): (HabitsFileJson<serde_json::Value>, _) =
        understand_store(HABITS_FILE, &json, &["habits"])?;
    store.kept.file = unread;
    store.habits = store.kept.read_list(file.habits, &["id", "name"]);
    for id in file.deleted_ids {
        if let serde_json::Value::String(id) = id {
            store.deleted_ids.insert(id);
        } else {
            store.unread_ids.push(id);
        }
    }
    Ok(store)
}

/// Writes the habits and gives what the file holds now ([`write_store`]).
fn save_habits_store(
    fs: &dyn VaultFs,
    vault_root: &str,
    store: &HabitsStoreFile,
    language: UiLanguage,
) -> Result<Vec<u8>, RpcError> {
    // Keep `.brulion/habits.json` readable by Brulion 0.53.0, whose `HabitScheduleKind` knows
    // only `daily`, `timesPerWeek`, and `weekdays`. Newer kinds come from the note on every load,
    // so writing `daily` here preserves history on older synced devices without losing anything.
    let mut compat = store.clone();
    for h in &mut compat.habits {
        if !matches!(
            h.schedule_kind,
            HabitScheduleKind::Daily
                | HabitScheduleKind::TimesPerWeek
                | HabitScheduleKind::Weekdays
        ) {
            h.schedule_kind = HabitScheduleKind::Daily;
            h.target_per_week = default_target_per_week();
            h.weekdays.clear();
        }
    }
    let file = HabitsFileJson {
        habits: compat.kept.write_list(&compat.habits),
        deleted_ids: compat
            .deleted_ids
            .iter()
            .map(|id| serde_json::Value::from(id.as_str()))
            .chain(compat.unread_ids.iter().cloned())
            .collect(),
    };
    write_store(
        fs,
        vault_root,
        HABITS_FILE,
        compat.kept.mark.as_ref(),
        &written(&file, &compat.kept.file),
        language,
    )
}

/// What a day is for a habit, the weakest first: of several checks of one day the strongest counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum HabitDayState {
    Open,
    Skipped,
    Done,
}

/// The state of a day a block of its daily note tells, when it is a habit's check: a task tagged
/// `#nawyk` / `#habit` that does not define a habit itself (docs/SYNTAX.md "Habits").
fn check_of(block: &Block) -> Option<(&str, HabitDayState)> {
    let task = block.task.as_ref()?;
    let defines = |property: &str| block.properties.contains_key(property);
    if !block.tags.iter().any(|tag| is_check_tag(tag)) || defines("habit") || defines("nawyk") {
        return None;
    }
    let state = match task.status {
        TaskStatus::Done => HabitDayState::Done,
        TaskStatus::Cancelled => HabitDayState::Skipped,
        _ => HabitDayState::Open,
    };
    Some((&task.text, state))
}

fn is_check_tag(tag: &str) -> bool {
    tag.eq_ignore_ascii_case("nawyk") || tag.eq_ignore_ascii_case("habit")
}

/// What a check and a habit are compared by: the name without its tags, links as their labels.
fn habit_check_key(name: &str) -> String {
    fold_key(&plain_words(name))
}

/// The tags of a habit's name, or of a check beside the one that makes it a check.
fn tags_of_name(name: &str) -> BTreeSet<String> {
    find_tags(name)
        .iter()
        .filter(|tag| !is_check_tag(&tag.name))
        .map(|tag| fold_key(&tag.name))
        .collect()
}

/// Whose check a task of a daily note is. By docs/SYNTAX.md a tag is no part of a name, yet the
/// form lets "Leki #rano" and "Leki #wieczór" be two habits: such a check is that of the habit with
/// its very tags, else of the first one, unless it has the name and tags of a habit that was deleted
/// or renamed. A habit no check is of (the second one of one name, one named by a tag alone) has its
/// days in `.brulion/habits.json`.
struct HabitChecks {
    by_name: HashMap<String, Vec<(usize, BTreeSet<String>)>>,
    /// The names of deleted and renamed habits, as `by_name` has them.
    former: HashSet<(String, BTreeSet<String>)>,
}

/// What an entry of [`HabitsStoreFile::deleted_ids`] with a renamed habit's former name begins with.
const FORMER_NAME_PREFIX: &str = "renamed:";

impl HabitChecks {
    fn new(store: &HabitsStoreFile) -> Self {
        let former = store.deleted_ids.iter().filter_map(|entry| {
            let deleted = entry.strip_prefix("name:");
            let name = deleted.or_else(|| entry.strip_prefix(FORMER_NAME_PREFIX))?;
            Some((habit_check_key(name), tags_of_name(name)))
        });
        let former = former.collect();
        let mut by_name: HashMap<_, Vec<_>> = HashMap::new();
        for (idx, habit) in store.habits.iter().enumerate() {
            let key = habit_check_key(&habit.name);
            if !key.is_empty() {
                let of_one_name = by_name.entry(key).or_default();
                of_one_name.push((idx, tags_of_name(&habit.name)));
            }
        }
        HabitChecks { by_name, former }
    }

    fn owner(&self, check_text: &str) -> Option<usize> {
        let name = (habit_check_key(check_text), tags_of_name(check_text));
        let habits = self.by_name.get(&name.0)?;
        let of_its_tags = habits.iter().find(|(_, own)| *own == name.1);
        let of_its_name = habits.first().filter(|_| !self.former.contains(&name));
        of_its_tags.or(of_its_name).map(|(idx, _)| *idx)
    }
}

impl HabitsStoreFile {
    /// Whether a habit has a copy of a done or skipped check of `day`.
    fn has_copies(&self, day: &str) -> bool {
        self.habits.iter().any(|h| h.journal_dates.contains(day))
    }

    /// Whether a habit has a copy of an open check of `day`.
    fn has_open_copies(&self, day: &str) -> bool {
        self.habits.iter().any(|h| h.open_dates.contains(day))
    }

    /// The copies of done and skipped checks of `day` are days of the file's own from now on;
    /// `false`: it has none. An open check goes with its note.
    fn own_day(&mut self, day: &str) -> bool {
        let mut had_copies = false;
        for habit in &mut self.habits {
            had_copies |= habit.journal_dates.remove(day);
            habit.open_dates.remove(day);
            habit.follow_notes(&DAYS_FROM_NOTES);
        }
        had_copies
    }

    /// Before a habit gets `name`, and with it the checks that have its very tags: the habit of the
    /// same name but for a tag they were of keeps those days as the file's own. Open checks are no
    /// days of its own: they go with the check.
    fn keep_days_of_name(&mut self, name: &str) {
        let key = habit_check_key(name);
        for habit in &mut self.habits {
            if habit_check_key(&habit.name) == key {
                habit.journal_dates.clear();
                habit.forget_unread(JOURNAL_DATES);
            }
        }
    }

    /// An id for a new habit of the name `key`: a deleted habit's, or that of an entry that could
    /// not be read, is not free.
    fn free_id(&self, key: &str) -> String {
        let taken = |id: &str| {
            self.habits.iter().any(|h| h.id == id)
                || self.deleted_ids.contains(id)
                || self.kept.entries.iter().any(|raw| raw["id"] == *id)
        };
        let mut id = habit_id(key);
        let mut number = 1;
        while taken(&id) {
            number += 1;
            id = habit_id(&format!("{key}#{number}"));
        }
        id
    }

    /// The habit at `idx` is called `name` from now on. The checks in the notes keep the old name:
    /// its days become the file's own, and none of another habit that is called the same but for a
    /// tag. So does its start.
    fn give_name(&mut self, idx: usize, name: String) {
        self.keep_days_of_name(&name);
        let habit = &mut self.habits[idx];
        habit.name = name;
        habit.journal_dates.clear();
        habit.forget_unread(JOURNAL_DATES);
        let ticked = [&habit.completed_dates, &habit.skipped_dates];
        let ticked = ticked.iter().filter_map(|days| days.first()).min().cloned();
        if let Some(first) = habit.open_dates.first().cloned()
            && ticked.is_none_or(|day| first < day)
        {
            habit.cleared_dates.insert(first);
        }
    }

    /// After [`Self::give_name`]: the checks of the name `former` are no other habit's.
    fn remember_former_name(&mut self, idx: usize, former: &str) {
        if HabitChecks::new(self).owner(former) != Some(idx) {
            let former = format!("{FORMER_NAME_PREFIX}{}", fold_key(former));
            self.deleted_ids.insert(former);
        }
    }

    /// The habit at `idx` has the id `id` from now on, also in what is kept of it beside the
    /// tombstones.
    fn give_id(&mut self, idx: usize, id: String) {
        let old = std::mem::replace(&mut self.habits[idx].id, id.clone());
        let page = page_entry(&old);
        let prefixes = [
            (schedule_memory_prefix(&old), schedule_memory_prefix(&id)),
            (follows_entry(&old, ""), follows_entry(&id, "")),
        ];
        let entries = std::mem::take(&mut self.deleted_ids).into_iter();
        let entries = entries.map(|entry| {
            if entry == page {
                return page_entry(&id);
            }
            let mut of_old = prefixes.iter().filter_map(|(old, new)| {
                let rest = entry.strip_prefix(old.as_str())?;
                Some(format!("{new}{rest}"))
            });
            of_old.next().unwrap_or(entry)
        });
        self.deleted_ids = entries.collect();
    }

    /// The habit that takes its schedule and start from the notes' definition of the name `key`,
    /// whose habit has the id `definition`: the one that was given it ([`Self::follow`]), else the
    /// first one with that id, also under another name, or with that name. No habit does while the
    /// name is hidden or its page is held back, nor by itself when that id is a deleted habit's.
    fn follower(&self, definition: &str, key: &str) -> Option<usize> {
        let set_aside = [hidden_name(key), held_back_page(key)];
        if set_aside.iter().any(|e| self.deleted_ids.contains(e)) {
            return None;
        }
        let mut habits = self.habits.iter();
        let given = habits.position(|h| {
            let entry = follows_entry(&h.id, definition);
            self.deleted_ids.contains(&entry)
        });
        given.or_else(|| {
            let mut habits = self.habits.iter();
            habits
                .position(|h| h.id == definition || fold_key(&h.name) == key)
                .filter(|_| !self.deleted_ids.contains(definition))
        })
    }

    /// The id of the follower of each of `defined`.
    fn followers(&self, defined: &[NoteHabit]) -> Vec<Option<String>> {
        let follower = |def: &NoteHabit| self.follower(&def.habit.id, &def.key);
        defined
            .iter()
            .map(|def| follower(def).map(|idx| self.habits[idx].id.clone()))
            .collect()
    }

    /// The habit at `idx`, and no other, follows the notes' definition of the name `key` from now
    /// on, also when that is the one of a deleted habit.
    fn follow(&mut self, idx: usize, definition: &str, key: &str) {
        self.deleted_ids.remove(&hidden_name(key));
        self.deleted_ids.remove(&held_back_page(key));
        let given = format!(":{definition}");
        self.deleted_ids
            .retain(|entry| !(entry.starts_with(FOLLOWS_PREFIX) && entry.ends_with(&given)));
        if self.follower(definition, key) != Some(idx) {
            let entry = follows_entry(&self.habits[idx].id, definition);
            self.deleted_ids.insert(entry);
        }
    }

    /// The habit at `idx` follows `def`: of a page the older view did not read, that is kept.
    fn note_page(&mut self, idx: usize, def: &NoteHabit) {
        if def.new_to_view {
            let entry = page_entry(&self.habits[idx].id);
            self.deleted_ids.insert(entry);
        }
    }

    /// No habit follows the notes' definitions of the name `key`, and they bring none.
    fn hide_definitions(&mut self, key: &str) {
        self.deleted_ids.insert(hidden_name(key));
    }

    /// Whether `def`, read with these habits, is a page that brings no habit because another one is
    /// called so but for a tag or a link, or was when it was deleted or renamed. The view has never
    /// shown it. (A page that is neither followed nor hidden is one [`merged_with_notes`] held back.)
    fn is_held_back(&self, def: &NoteHabit) -> bool {
        def.new_to_view
            && (self.deleted_ids.contains(&held_back_page(&def.key))
                || (self.follower(&def.habit.id, &def.key).is_none() && self.was_never_shown(def)))
    }

    /// Whether `def` is a page older versions did not read, whose habit was not deleted either.
    fn was_never_shown(&self, def: &NoteHabit) -> bool {
        def.new_to_view
            && !self.deleted_ids.contains(&def.habit.id)
            && !self.deleted_ids.contains(&hidden_name(&def.key))
    }

    /// The page of the name `key` stays held back whatever other habits there are.
    fn hold_back(&mut self, key: &str) {
        self.deleted_ids.insert(held_back_page(key));
    }

    /// The names of the pages older versions did not read that a habit would follow for its name
    /// alone, although it follows another definition of `defined`: it was renamed to that name.
    fn pages_named_like_a_follower(&self, defined: &[NoteHabit]) -> Vec<String> {
        let of = |def: &NoteHabit| self.follower(&def.habit.id, &def.key);
        let by_name_alone = defined.iter().filter(|def| {
            def.new_to_view
                && def.before.is_none()
                && of(def).is_some_and(|idx| {
                    let id = &self.habits[idx].id;
                    let mut others = defined.iter().filter(|other| other.key != def.key);
                    *id != def.habit.id
                        && !self.deleted_ids.contains(&follows_entry(id, &def.habit.id))
                        && others.any(|other| of(other) == Some(idx))
                })
        });
        by_name_alone.map(|def| def.key.clone()).collect()
    }

    /// After the habit `former` was renamed or deleted: a page that was held back beside it takes
    /// no place of it.
    fn hold_pages_back(&mut self, defined: &[NoteHabit], former: &str) {
        let name = habit_check_key(former);
        if self.has_check_name(&name) {
            return;
        }
        for def in defined {
            if habit_check_key(&def.key) == name && self.is_held_back(def) {
                self.hold_back(&def.key);
            }
        }
    }

    /// Whether a habit is called `name`, as checks have it.
    fn has_check_name(&self, name: &str) -> bool {
        let mut habits = self.habits.iter();
        habits.any(|h| habit_check_key(&h.name) == name)
    }

    /// After a habit was renamed or deleted: each of `defined` is followed by the habit that did so
    /// `before`. When that one is gone, another one of the name takes its place only if it shows
    /// what the definition says; else it keeps what it has, and the definition is hidden.
    fn keep_followers(&mut self, defined: &[NoteHabit], before: &[Option<String>]) {
        for (def, before) in defined.iter().zip(before) {
            let definition = &def.habit.id;
            let now = self.follower(definition, &def.key);
            if now.map(|idx| &self.habits[idx].id) == before.as_ref() {
                continue;
            }
            let standing = before
                .as_ref()
                .and_then(|id| self.habits.iter().position(|h| h.id == *id));
            if let Some(idx) = standing {
                self.follow(idx, definition, &def.key);
                continue;
            }
            let next = now.or_else(|| {
                let mut habits = self.habits.iter();
                habits.position(|h| fold_key(&h.name) == def.key)
            });
            let Some(next) = next else {
                continue;
            };
            if shows_same(&def.habit, &self.habits[next]) {
                self.follow(next, definition, &def.key);
                self.note_page(next, def);
                self.habits[next].schedule_edited = false;
                remember_schedule(&mut self.deleted_ids, &self.habits[next]);
            } else if before.is_none() && self.was_never_shown(def) {
                self.hold_back(&def.key);
            } else {
                self.hide_definitions(&def.key);
            }
        }
    }
}

/// The entry of [`HabitsStoreFile::deleted_ids`] that hides the notes' definitions of the name `key`
/// from every habit: it was deleted, or a habit of that name keeps what it has. Brulion 0.54.0 and
/// older leave it there when a habit is added again.
fn hidden_name(key: &str) -> String {
    format!("name:{key}")
}

/// What [`follows_entry`] begins with.
const FOLLOWS_PREFIX: &str = "follows:";

/// The entry of [`HabitsStoreFile::deleted_ids`] that says that the habit `habit_id` follows the
/// definition whose habit has the id `definition`, where that does not go without saying: that one
/// was deleted, or another habit has the name as well. Older versions carry it along; to them a
/// habit in the place of a deleted one follows no note.
fn follows_entry(habit_id: &str, definition: &str) -> String {
    format!("{FOLLOWS_PREFIX}{habit_id}:{definition}")
}

/// The entry of [`HabitsStoreFile::deleted_ids`] that says that the habit `habit_id` has followed
/// a page's frontmatter. Brulion 0.54.0 and older did not read one, and carry the entry along.
fn page_entry(habit_id: &str) -> String {
    format!("page:{habit_id}")
}

/// The entry of [`HabitsStoreFile::deleted_ids`] that says that the page of the name `key` is held
/// back ([`HabitsStoreFile::is_held_back`]). Not [`hidden_name`]: no habit was deleted here, so the
/// page is not to be changed for a new one. Older versions, which read no such page, carry it along.
fn held_back_page(key: &str) -> String {
    format!("held:{key}")
}

/// Whether two habits have the same schedule and the same `start::`.
fn shows_same(a: &StoredHabit, b: &StoredHabit) -> bool {
    same_schedule(a, b) && a.start_date == b.start_date
}

fn same_schedule(a: &StoredHabit, b: &StoredHabit) -> bool {
    let schedule = |h: &StoredHabit| {
        let is_invalid = h.schedule_kind == HabitScheduleKind::Invalid;
        (
            h.schedule_kind,
            schedule_in_file(h.schedule_kind, h.target_per_week, &h.weekdays),
            h.schedule_interval,
            h.month_day,
            h.schedule_period,
            h.schedule_times,
            h.schedule_raw.clone().filter(|_| is_invalid),
        )
    };
    schedule(a) == schedule(b)
}

impl StoredHabit {
    /// Whether anything is known of `day`: a check of any state, or a number.
    fn is_recorded(&self, day: &str) -> bool {
        let days = [
            &self.completed_dates,
            &self.skipped_dates,
            &self.open_dates,
            &self.cleared_dates,
        ];
        let number = self.values_by_date.get(day);
        days.iter().any(|days| days.contains(day))
            || number.is_some_and(|value| value.is_finite() && *value > 0.0)
    }

    /// Set `day` to `state`; `in_journal`: as the copy of a check in the day's note, as every open
    /// one is.
    fn set_day(&mut self, day: &str, state: HabitDayState, in_journal: bool) {
        for days in [
            &mut self.completed_dates,
            &mut self.skipped_dates,
            &mut self.open_dates,
            &mut self.cleared_dates,
            &mut self.journal_dates,
        ] {
            days.remove(day);
        }
        match state {
            HabitDayState::Done => self.completed_dates.insert(day.to_string()),
            HabitDayState::Skipped => self.skipped_dates.insert(day.to_string()),
            HabitDayState::Open => self.open_dates.insert(day.to_string()),
        };
        if in_journal && state != HabitDayState::Open {
            self.journal_dates.insert(day.to_string());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ConflictCopyStamp {
    size: i64,
    mtime_ms: i64,
    fine_mtime: Option<i64>,
    ctime_ms: Option<i64>,
}

type HabitCheckList = Vec<(String, HabitDayState)>;

struct CachedConflictChecks {
    stamp: ConflictCopyStamp,
    checks: HabitCheckList,
}

struct VaultConflictCache {
    fs: Weak<dyn VaultFs>,
    vault_root: String,
    journal_mode: NoteMode,
    entries: HashMap<String, CachedConflictChecks>,
}

const MAX_CACHED_CONFLICT_VAULTS: usize = 16;
const MAX_CACHED_CONFLICT_COPIES: usize = 4096;

static CONFLICT_COPY_CACHE: OnceLock<Mutex<Vec<VaultConflictCache>>> = OnceLock::new();

fn conflict_copy_cache() -> &'static Mutex<Vec<VaultConflictCache>> {
    CONFLICT_COPY_CACHE.get_or_init(|| Mutex::new(Vec::new()))
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let needle_bytes = needle.as_bytes();
    if needle_bytes.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle_bytes.len())
        .any(|window| window.eq_ignore_ascii_case(needle_bytes))
}

fn conflict_copy_stamp(vault: &Vault, path: &str) -> Option<ConflictCopyStamp> {
    let abs = vault.absolute_path(path);
    let meta = vault.fs().metadata(&abs)?;
    if meta.is_symlink {
        return None;
    }
    let target = meta.target?;
    Some(ConflictCopyStamp {
        size: target.size,
        mtime_ms: target.mtime_ms,
        fine_mtime: target.fine_mtime,
        ctime_ms: target.ctime_ms,
    })
}

fn extract_checks_from_text(
    path: &str,
    text: &str,
    dialect: &DialectConfig,
) -> Vec<(String, HabitDayState)> {
    if !contains_ascii_ci(text, "nawyk") && !contains_ascii_ci(text, "habit") {
        return Vec::new();
    }
    let note = parse_note(path, text, dialect, &TimeZone::UTC);
    note.blocks
        .iter()
        .filter_map(check_of)
        .map(|(text, state)| (text.to_string(), state))
        .collect()
}

fn invalidate_conflict_copy_cache(vault: &Vault, path: &str) {
    let fs_weak = Arc::downgrade(&vault.fs());
    let vault_root = vault.root_path();
    if let Ok(mut buckets) = conflict_copy_cache().lock() {
        buckets.retain(|b| b.fs.strong_count() > 0);
        for bucket in buckets.iter_mut() {
            if Weak::ptr_eq(&bucket.fs, &fs_weak) && bucket.vault_root == vault_root {
                bucket.entries.remove(path);
            }
        }
    }
}

fn take_cached_conflict_copy_checks(
    vault: &Vault,
    path: &str,
) -> Option<Vec<(String, HabitDayState)>> {
    let fs_weak = Arc::downgrade(&vault.fs());
    let vault_root = vault.root_path();
    let mut found = None;
    if let Ok(mut buckets) = conflict_copy_cache().lock() {
        buckets.retain(|b| b.fs.strong_count() > 0);
        for bucket in buckets.iter_mut() {
            if Weak::ptr_eq(&bucket.fs, &fs_weak)
                && bucket.vault_root == vault_root
                && let Some(entry) = bucket.entries.remove(path)
            {
                found = Some(entry.checks);
            }
        }
    }
    found
}

fn conflict_copy_checks_of_days(
    vault: &mut Vault,
    dialect: &DialectConfig,
) -> Vec<(Date, Vec<(String, HabitDayState)>)> {
    let copies = conflict_copies_of_days(vault);
    let fs_weak = Arc::downgrade(&vault.fs());
    let vault_root = vault.root_path().to_string();
    let journal_mode = dialect.journal_mode;

    if copies.is_empty() {
        if let Ok(mut buckets) = conflict_copy_cache().lock() {
            buckets.retain(|b| {
                b.fs.strong_count() > 0
                    && !(Weak::ptr_eq(&b.fs, &fs_weak)
                        && b.vault_root == vault_root
                        && b.journal_mode == journal_mode)
            });
        }
        return Vec::new();
    }

    let mut results: Vec<(Date, Option<HabitCheckList>)> = Vec::with_capacity(copies.len());
    let mut misses: Vec<(usize, String, Option<ConflictCopyStamp>)> = Vec::new();
    if let Ok(mut buckets) = conflict_copy_cache().lock() {
        buckets.retain(|b| b.fs.strong_count() > 0);
        let bucket = buckets.iter().find(|b| {
            Weak::ptr_eq(&b.fs, &fs_weak)
                && b.vault_root == vault_root
                && b.journal_mode == journal_mode
        });
        for (date, path) in &copies {
            let stamp = conflict_copy_stamp(vault, path);
            if let (Some(stamp), Some(entry)) = (stamp, bucket.and_then(|b| b.entries.get(path)))
                && entry.stamp == stamp
            {
                results.push((*date, Some(entry.checks.clone())));
            } else {
                let idx = results.len();
                results.push((*date, None));
                misses.push((idx, path.clone(), stamp));
            }
        }
    } else {
        for (date, path) in &copies {
            let idx = results.len();
            results.push((*date, None));
            misses.push((idx, path.clone(), None));
        }
    }

    let mut to_store: Vec<(String, ConflictCopyStamp, HabitCheckList)> =
        Vec::with_capacity(misses.len());
    for (idx, path, stamp) in misses {
        let Some(text) = vault.read_text(&path) else {
            continue;
        };
        let checks = extract_checks_from_text(&path, &text, dialect);
        results[idx].1 = Some(checks.clone());
        if let Some(stamp) = stamp {
            to_store.push((path, stamp, checks));
        }
    }

    if let Ok(mut buckets) = conflict_copy_cache().lock() {
        buckets.retain(|b| b.fs.strong_count() > 0);
        let pos = buckets.iter().position(|b| {
            Weak::ptr_eq(&b.fs, &fs_weak)
                && b.vault_root == vault_root
                && b.journal_mode == journal_mode
        });
        let bucket = match pos {
            Some(pos) => &mut buckets[pos],
            None => {
                if buckets.len() >= MAX_CACHED_CONFLICT_VAULTS {
                    buckets.remove(0);
                }
                buckets.push(VaultConflictCache {
                    fs: fs_weak,
                    vault_root,
                    journal_mode,
                    entries: HashMap::new(),
                });
                buckets.last_mut().expect("just pushed bucket")
            }
        };
        let live: HashSet<&str> = copies.iter().map(|(_, p)| p.as_str()).collect();
        bucket
            .entries
            .retain(|path, _| live.contains(path.as_str()));
        for (path, stamp, checks) in to_store {
            if bucket.entries.contains_key(&path)
                || bucket.entries.len() < MAX_CACHED_CONFLICT_COPIES
            {
                bucket
                    .entries
                    .insert(path, CachedConflictChecks { stamp, checks });
            }
        }
    }

    results
        .into_iter()
        .filter_map(|(date, checks)| Some((date, checks?)))
        .collect()
}

/// Bring the checks of the daily notes into `store`, the open ones too: without `start::` the first
/// check of any state starts the habit. An open check takes nothing from a day
/// `.brulion/habits.json` has of its own: a journal template writes `- [ ] Name #nawyk` into every
/// day, also into those ticked in an older version, which wrote no notes. Nor does a skipped one
/// from a day that is done there. A copy goes with its check; it stays while its day has no note, or
/// one that cannot be read — that of an open check only for the latter.
fn apply_journal_checks(store: &mut HabitsStoreFile, vault: &mut Vault, index: &VaultIndex) {
    if store.habits.is_empty() {
        return;
    }
    let checks = HabitChecks::new(store);
    let journals = index.journals();
    let notes: Vec<_> = journals
        .iter()
        .filter_map(|day| Some((day.date, index.note(&day.path)?)))
        .collect();
    let dialect = dialect_config(vault.config());
    let copies = conflict_copy_checks_of_days(vault, &dialect);
    // A habit's checks have the same text in all the notes: whose they are is asked once.
    let mut owners: HashMap<&str, Option<usize>> = HashMap::new();
    let mut found: Vec<BTreeMap<Date, HabitDayState>> = vec![BTreeMap::new(); store.habits.len()];
    for (date, note) in notes.iter().copied() {
        for (text, state) in note.blocks.iter().filter_map(check_of) {
            let owner = owners.entry(text).or_insert_with(|| checks.owner(text));
            if let Some(owner) = *owner {
                let known = found[owner].entry(date).or_insert(state);
                *known = state.max(*known);
            }
        }
    }
    for (date, copy_checks) in &copies {
        for (text, state) in copy_checks {
            let owner = owners
                .entry(text.as_str())
                .or_insert_with(|| checks.owner(text));
            if let Some(owner) = *owner {
                let known = found[owner].entry(*date).or_insert(*state);
                *known = (*state).max(*known);
            }
        }
    }
    let encrypted = encrypted_days(vault);
    let read: HashSet<String> = notes
        .iter()
        .filter(|(date, _)| !encrypted.contains(date))
        .map(|(date, _)| iso_date(*date))
        .collect();
    // Listing the notes that are not read is for an open copy without a note alone.
    let mut unread: Option<HashSet<String>> = None;
    for (habit, found) in store.habits.iter_mut().zip(found) {
        for day in std::mem::take(&mut habit.journal_dates) {
            if read.contains(&day) {
                habit.completed_dates.remove(&day);
                habit.skipped_dates.remove(&day);
            } else {
                habit.journal_dates.insert(day);
            }
        }
        habit.open_dates.retain(|day| {
            !read.contains(day)
                && unread
                    .get_or_insert_with(|| unread_days(vault, index, &encrypted))
                    .contains(day)
        });
        for (date, state) in found {
            let day = iso_date(date);
            let is_done = habit.completed_dates.contains(&day);
            let is_taken = match state {
                HabitDayState::Open => !is_done && !habit.skipped_dates.contains(&day),
                HabitDayState::Skipped => !is_done,
                HabitDayState::Done => true,
            };
            if is_taken {
                habit.set_day(&day, state, true);
            }
        }
        // An older version, which carries these lists along, may have ticked such a day.
        let StoredHabit {
            completed_dates: done,
            skipped_dates: skipped,
            open_dates,
            cleared_dates,
            ..
        } = &mut **habit;
        for days in [open_dates, cleared_dates] {
            days.retain(|day| !done.contains(day) && !skipped.contains(day));
        }
        habit.follow_notes(&DAYS_FROM_NOTES);
    }
}

/// The days that have a daily note nobody can read: the `encrypted` ones, and those of notes the
/// index does not have.
fn unread_days(vault: &Vault, index: &VaultIndex, encrypted: &HashSet<Date>) -> HashSet<String> {
    let dialect = dialect_config(vault.config());
    let files = vault.markdown_files().into_iter();
    files
        .filter(|file| index.note(&file.path).is_none())
        .filter_map(|file| journal_date_from_path(&file.path, &dialect))
        .chain(encrypted.iter().copied())
        .map(iso_date)
        .collect()
}

/// The copies a sync left of daily notes that two devices changed; the index has none of them. A
/// tick may be in such a copy alone until somebody puts the two into one.
fn conflict_copies_of_days(vault: &Vault) -> Vec<(Date, String)> {
    let dialect = dialect_config(vault.config());
    let files = vault.markdown_files().into_iter();
    files
        .filter_map(|file| {
            let original = conflict_original(&file.path)?;
            Some((journal_date_from_path(&original, &dialect)?, file.path))
        })
        .collect()
}

/// The day of the daily note `path`, also of an encrypted one.
fn day_of_note(path: &str, dialect: &DialectConfig) -> Option<Date> {
    if !is_encrypted_note_path(path) {
        return journal_date_from_path(path, dialect);
    }
    let (stem, _) = path.rsplit_once('.')?;
    journal_date_from_path(&format!("{stem}.md"), dialect)
}

/// The days that have an encrypted note, under any name a daily note may have.
fn encrypted_days(vault: &Vault) -> HashSet<Date> {
    let dialect = dialect_config(vault.config());
    let files = vault.files().into_iter();
    files
        .filter(|file| is_encrypted_note_path(&file.path))
        .filter_map(|file| day_of_note(&file.path, &dialect))
        .collect()
}

fn journal_paths_for_date(vault: &mut Vault, date: Date) -> Vec<String> {
    let config = vault.config();
    let dialect = dialect_config(config);
    let preferred = if config.journals_folder.is_empty() {
        String::new()
    } else {
        format!("{}/", config.journals_folder)
    };
    let in_preferred = |path: &str| !preferred.is_empty() && path.starts_with(&preferred);
    let mut paths: Vec<String> = vault
        .markdown_files()
        .into_iter()
        .filter(|f| journal_date_from_path(&f.path, &dialect) == Some(date))
        .map(|f| f.path)
        .collect();
    paths.sort_by(|a, b| (!in_preferred(a), a).cmp(&(!in_preferred(b), b)));
    if paths.is_empty() {
        let candidate = journal_file_for(vault, date);
        if !candidate.is_empty() && (vault.exists(&candidate) || on_disk(vault, &candidate)) {
            paths.push(candidate);
        }
    }
    paths
}

/// What the Habits view asks of a day's note.
struct WantedCheck<'a> {
    habit_idx: usize,
    habit_name: &'a str,
    /// The habit is a page: its check is written `[[Name]]`.
    is_page: bool,
    day: Date,
    state: HabitDayState,
}

/// A change of a daily note, not written yet.
struct NoteEdit {
    path: String,
    /// `None`: the day has no note.
    before: Option<String>,
    after: String,
}

impl NoteEdit {
    /// The note `path` as it is; `None` when it is not there.
    fn of(vault: &mut Vault, path: String) -> Result<Option<Self>, RpcError> {
        let text = read_utf8_for_edit(vault, &path)?;
        Ok(text.map(|text| NoteEdit {
            path,
            before: Some(text.clone()),
            after: text,
        }))
    }

    fn text_before(&self) -> &str {
        self.before.as_deref().unwrap_or("")
    }
}

/// A check of any habit in the notes of a day.
struct DayCheck {
    /// Its note, as an index in the notes of the day.
    note: usize,
    line: usize,
    end_line: usize,
    state: HabitDayState,
    is_mine: bool,
}

/// Outcome of planning daily-note edits for a habit check.
struct PlannedCheck {
    edits: Vec<NoteEdit>,
    /// Whether at least one daily note holds a check of this habit for the day after `edits`.
    in_note: bool,
}

/// The changes that give the day's notes the check asked for, by docs/SYNTAX.md ("What Brulion
/// writes"); nothing is written here. `None`: the notes have no place for it, the day belongs in
/// `.brulion/habits.json`. So it is when the day's note is encrypted (nothing plain goes beside
/// it), and when the new line would not be read as this habit's check: at the end of an unclosed
/// code block or comment, or because of the name ("Leki ⏫" is a task "Leki" of a high priority).
fn plan_habit_check(
    vault: &mut Vault,
    checks: &HabitChecks,
    wanted: &WantedCheck<'_>,
    now: &Now,
    language: UiLanguage,
) -> Result<Option<PlannedCheck>, RpcError> {
    let dialect = dialect_config(vault.config());
    let mut notes: Vec<NoteEdit> = Vec::new();
    for path in journal_paths_for_date(vault, wanted.day) {
        notes.extend(NoteEdit::of(vault, path)?);
    }
    let takes_new_line =
        wanted.state != HabitDayState::Open && encrypted_note_of(vault, wanted.day).is_none();
    let day_file = journal_file_for(vault, wanted.day);
    if notes.is_empty() && takes_new_line {
        // The day begins with the journal template, which may list the habit already.
        notes.push(NoteEdit {
            path: day_file.clone(),
            before: None,
            after: new_journal_text(vault, wanted.day, now, language.to_dates_locale()),
        });
    }
    // A check in a conflict copy is taken back with the others, but nothing new goes there.
    let own_notes = notes.len();
    for (day, path) in conflict_copies_of_days(vault) {
        if day == wanted.day {
            notes.extend(NoteEdit::of(vault, path)?);
        }
    }

    let mut day_checks: Vec<DayCheck> = Vec::new();
    for (note, edit) in notes.iter().enumerate() {
        let parsed = parse_note(&edit.path, &edit.after, &dialect, &now.time_zone);
        for block in &parsed.blocks {
            if let Some((text, state)) = check_of(block)
                && !habit_check_key(text).is_empty()
            {
                day_checks.push(DayCheck {
                    note,
                    line: block.line,
                    end_line: block.end_line,
                    state,
                    is_mine: checks.owner(text) == Some(wanted.habit_idx),
                });
            }
        }
    }

    let mine: Vec<&DayCheck> = day_checks.iter().filter(|c| c.is_mine).collect();
    let status = match wanted.state {
        HabitDayState::Open => TaskStatus::Todo,
        HabitDayState::Skipped => TaskStatus::Cancelled,
        HabitDayState::Done => TaskStatus::Done,
    };
    // Done wins over skipped, skipped over open: a check stronger than the state asked for would
    // still be the day's.
    let mut to_set: Vec<&DayCheck> = mine
        .iter()
        .copied()
        .filter(|c| c.state > wanted.state)
        .collect();
    let is_so_already = mine.iter().any(|c| c.state == wanted.state);
    if to_set.is_empty() && !is_so_already {
        to_set.extend(mine.iter().find(|c| c.note < own_notes));
    }
    // From the last line up: a repeating check is updated in place without spawning a new copy.
    for check in to_set.iter().rev() {
        let edit = &mut notes[check.note];
        edit.after = set_habit_check_status(&edit.after, check.line, status, now.date());
    }

    if to_set.is_empty() && !is_so_already && wanted.state != HabitDayState::Open {
        if !takes_new_line {
            return Ok(None);
        }
        let line = new_check_line(wanted, now.date(), language);
        // After the last check of any habit in the first note that has one, else as the last block
        // of the day's note.
        let anchor = day_checks
            .first()
            .filter(|first| first.note < own_notes)
            .and_then(|first| day_checks.iter().rfind(|c| c.note == first.note));
        let at = match anchor {
            Some(anchor) => anchor.note,
            None => notes.iter().position(|n| n.path == day_file).unwrap_or(0),
        };
        let edit = &mut notes[at];
        let text = match anchor {
            Some(c) => {
                insert_block_lines(&edit.after, c.line, c.end_line, &line, Placement::After, "")
                    .map(|(text, _)| text)
            }
            None => Some(append_block(&edit.after, &line)),
        };
        let read_back = |text: &String| {
            parse_note(&edit.path, text, &dialect, &now.time_zone)
                .blocks
                .iter()
                .filter_map(check_of)
                .any(|(name, state)| {
                    // The extension knows a page by its whole title.
                    state == wanted.state
                        && checks.owner(name) == Some(wanted.habit_idx)
                        && (!wanted.is_page
                            || fold_key(&plain_words(name)) == fold_key(wanted.habit_name))
                })
        };
        let Some(text) = text.filter(read_back) else {
            return Ok(None);
        };
        edit.after = text;
    }
    let in_note = wanted.state != HabitDayState::Open || !mine.is_empty();
    // The day's first note is not made for a check that stands in a conflict copy alone.
    let mut standing = mine.iter().filter(|c| c.state >= wanted.state);
    let is_in_a_copy = standing.next().is_some_and(|c| c.note >= own_notes);
    notes.retain(|note| match &note.before {
        Some(before) => *before != note.after,
        None => !is_in_a_copy,
    });
    Ok(Some(PlannedCheck {
        edits: notes,
        in_note,
    }))
}

fn new_check_line(wanted: &WantedCheck<'_>, today: Date, language: UiLanguage) -> String {
    let name = simplified(wanted.habit_name);
    let shown = if wanted.is_page {
        format!("[[{name}]]")
    } else {
        name
    };
    let tag = if language == UiLanguage::Pl {
        "nawyk"
    } else {
        "habit"
    };
    let (mark, sign) = if wanted.state == HabitDayState::Done {
        ("[x]", "✅")
    } else {
        ("[-]", "❌")
    };
    format!("- {mark} {shown} #{tag} {sign} {}", iso_date(today))
}

/// Like [`set_task_status`], except a repeating habit check is updated in place instead of
/// inserting a fresh open occurrence above it on every completion.
fn set_habit_check_status(content: &str, line: usize, status: TaskStatus, today: Date) -> String {
    let after = set_task_status(content, line, status, today);
    if status != TaskStatus::Done {
        return after;
    }
    let before_lines = split_lines(content);
    let after_lines = split_lines(&after);
    if after_lines.len() <= before_lines.len() {
        return after;
    }
    let inserted = after_lines.len() - before_lines.len();
    if line >= before_lines.len()
        || line + inserted >= after_lines.len()
        || !before_lines[..line]
            .iter()
            .zip(&after_lines[..line])
            .all(|(a, b)| a.text == b.text)
    {
        return after;
    }
    let orig = &before_lines[line];
    let updated_text = after_lines[line + inserted].text;
    let body = updated_text
        .strip_prefix('\u{feff}')
        .unwrap_or(updated_text);
    let bom = if line == 0 && content.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    format!(
        "{}{bom}{body}{}",
        &content[..orig.start],
        &content[orig.start + orig.text.len()..]
    )
}

/// Write `edits`, all or none: a note that cannot be written, or that another program has just
/// changed, leaves the others as they were.
fn write_note_edits(vault: &mut Vault, edits: &[NoteEdit]) -> Result<(), RpcError> {
    for (at, edit) in edits.iter().enumerate() {
        let there = edit.text_before();
        match vault.write_text_if_unchanged(&edit.path, &edit.after, there, ChangeSource::User) {
            WriteOutcome::Written => {
                if is_any_conflict_copy(&edit.path) {
                    invalidate_conflict_copy_cache(vault, &edit.path);
                }
            }
            outcome => {
                let error = not_written(vault, &edit.path, outcome);
                for done in &edits[..at] {
                    vault.write_text_if_unchanged(
                        &done.path,
                        done.text_before(),
                        &done.after,
                        ChangeSource::User,
                    );
                    if is_any_conflict_copy(&done.path) {
                        invalidate_conflict_copy_cache(vault, &done.path);
                    }
                }
                return Err(error);
            }
        }
    }
    Ok(())
}

fn load_merged_habits(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
) -> Result<MergedHabits, UnreadStore> {
    let store = load_habits_file(fs, vault.root_path())?;
    Ok(merged_with_notes(store, vault, index, None))
}

/// The names, as checks have them, of the habits there are without the pages whose frontmatter older
/// versions did not read: those of `store`, and those a definition of `defined` is about to bring.
fn names_beside_pages(store: &HabitsStoreFile, defined: &[NoteHabit]) -> HashSet<String> {
    let new = defined.iter().filter(|def| {
        !def.new_to_view
            && def.is_proper
            && !store.deleted_ids.contains(&def.habit.id)
            && !store.deleted_ids.contains(&hidden_name(&def.key))
            && store.follower(&def.habit.id, &def.key).is_none()
    });
    let new = new.map(|def| habit_check_key(&def.key));
    let stored = store.habits.iter().map(|h| habit_check_key(&h.name));
    stored.chain(new).collect()
}

/// The name each habit of `store` is shown with: that of its definition's block without tags, as
/// `brulion-cli habit list` has it. A habit renamed in the view keeps what was typed, and so does
/// one that only its tags tell apart from another habit, also a deleted or renamed one. The file
/// and the checks keep the whole name. `appended`: the key and shown name of a definition written
/// after the notes were read.
fn shown_names(
    store: &HabitsStoreFile,
    defined: &[NoteHabit],
    appended: Option<(String, String)>,
) -> Vec<String> {
    let mut shown: HashMap<&str, &str> = defined
        .iter()
        .map(|def| (def.key.as_str(), def.shown_name.as_str()))
        .collect();
    if let Some((key, name)) = &appended {
        shown.entry(key).or_insert(name);
    }
    let keys: Vec<String> = store
        .habits
        .iter()
        .map(|habit| habit_check_key(&habit.name))
        .collect();
    let mut of_key: HashMap<&str, usize> = HashMap::new();
    for key in &keys {
        *of_key.entry(key).or_default() += 1;
    }
    let former = HabitChecks::new(store).former;
    let habits = store.habits.iter().zip(&keys);
    habits
        .map(|(habit, key)| {
            let of_definition = shown.get(fold_key(&habit.name).as_str());
            let alone = of_key.get(key.as_str()) == Some(&1)
                && !former
                    .iter()
                    .any(|(other, tags)| other == key && *tags != tags_of_name(&habit.name));
            of_definition
                .filter(|_| alone)
                .map_or_else(|| habit.name.clone(), |name| (*name).to_string())
        })
        .collect()
}

/// The habits of the notebook and where the notes define them, read in one pass over the notes.
struct MergedHabits {
    store: HabitsStoreFile,
    /// The first definition of each name, by path and then document order; one that only looks like
    /// a definition ([`MarkdownHabitDef::is_proper`]) only where the name has no other.
    defined: Vec<NoteHabit>,
    /// The frontmatters that count before a definition of `defined`, which a habit follows that
    /// was made before the view read them.
    passed_over: Vec<NoteHabit>,
}

/// What `habit` says once it follows `def`: the note is the source of truth for `start::` and
/// (unless another one was chosen in the habit form) for the schedule.
fn follow_definition(
    habit: &mut Stored<StoredHabit>,
    def: &NoteHabit,
    deleted_ids: &BTreeSet<String>,
) {
    let candidate = &def.habit;
    habit.schedule_edited =
        schedule_chosen_in_form(habit, candidate, &def.read_by_053, deleted_ids);
    habit.start_date.clone_from(&candidate.start_date);
    if !habit.schedule_edited {
        habit.target_per_week = candidate.target_per_week;
        habit.schedule_kind = candidate.schedule_kind;
        habit.weekdays.clone_from(&candidate.weekdays);
        habit.schedule_interval = candidate.schedule_interval;
        habit.month_day = candidate.month_day;
        habit.schedule_period = candidate.schedule_period;
        habit.schedule_times = candidate.schedule_times;
        habit.schedule_raw.clone_from(&candidate.schedule_raw);
    }
}

/// `store` with the habits the notes define, except for the note `except`, and with the checks of
/// the daily notes.
fn merged_with_notes(
    mut store: HabitsStoreFile,
    vault: &mut Vault,
    index: &VaultIndex,
    except: Option<&str>,
) -> MergedHabits {
    let mut defined = discover_markdown_habits(vault, index, except);
    let mut passed_over = Vec::new();
    let initial_len = store.habits.len();
    let mut matched = vec![false; initial_len];
    let beside_pages = names_beside_pages(&store, &defined);
    for key in store.pages_named_like_a_follower(&defined) {
        store.hold_back(&key);
    }

    for def in &mut defined {
        // A habit that was there before the view read a page's frontmatter goes on with the
        // definition it had until that one and the page say the same, schedule and start: nothing
        // of it is lost.
        if def.before.is_some()
            && let Some(idx) = store.follower(&def.habit.id, &def.key)
            && idx < initial_len
            && !store
                .deleted_ids
                .contains(&page_entry(&store.habits[idx].id))
            && let Some(before) = def.before.take()
        {
            let mut followed = store.habits[idx].clone();
            follow_definition(&mut followed, &before, &store.deleted_ids);
            if !shows_same(&def.habit, &followed) {
                passed_over.push(std::mem::replace(def, *before));
            }
        }
        // A page called like another habit but for a tag or a link brings no second one. That it
        // overrules a block of its very name is then void as well. (One that was deleted stays the
        // definition to change when it is added again.)
        let is_held = def.new_to_view && store.deleted_ids.contains(&held_back_page(&def.key));
        if is_held
            || (store.was_never_shown(def)
                && store.follower(&def.habit.id, &def.key).is_none()
                && beside_pages.contains(&habit_check_key(&def.key)))
        {
            match def.before.take() {
                Some(before) => passed_over.push(std::mem::replace(def, *before)),
                None => continue,
            }
        }
        // The page alone is held back: a block of its name defines a habit as ever, unless one was
        // deleted that followed it. (Then the page stays apart for when it is added again.)
        if !def.new_to_view
            && !store.deleted_ids.contains(&def.habit.id)
            && !store.deleted_ids.contains(&hidden_name(&def.key))
        {
            store.deleted_ids.remove(&held_back_page(&def.key));
        }
        let candidate = &def.habit;
        if let Some(idx) = store.follower(&candidate.id, &def.key) {
            if idx < matched.len() {
                matched[idx] = true;
            }
            let existing = &mut store.habits[idx];
            follow_definition(existing, def, &store.deleted_ids);
            remember_schedule(&mut store.deleted_ids, existing);
            store.note_page(idx, def);
        } else if !store.deleted_ids.contains(&candidate.id)
            && !store.deleted_ids.contains(&hidden_name(&def.key))
            && !store.deleted_ids.contains(&held_back_page(&def.key))
        {
            remember_schedule(&mut store.deleted_ids, candidate);
            store.habits.push(candidate.clone().into());
            store.note_page(store.habits.len() - 1, def);
        }
    }

    // Stored habits whose note definition is missing (deleted, renamed, or synced habits.json
    // arriving before the note) still carry `schedule_raw` from when they were saved under the
    // 0.53.0-compatible `daily` kind; re-parse `schedule_raw` so extended and invalid schedules
    // do not silently turn into daily habits.
    for (idx, habit) in store.habits.iter_mut().enumerate() {
        if idx >= initial_len || matched[idx] {
            continue;
        }
        if habit.schedule_kind == HabitScheduleKind::Daily
            && !habit.schedule_edited
            && let Some(raw) = habit.schedule_raw.clone()
        {
            let parsed = parse_habit_schedule(&raw);
            habit.target_per_week = parsed.target_per_week;
            habit.schedule_kind = parsed.schedule_kind;
            habit.weekdays = parsed.weekdays;
            habit.schedule_interval = parsed.schedule_interval;
            habit.month_day = parsed.month_day;
            habit.schedule_period = parsed.schedule_period;
            habit.schedule_times = parsed.schedule_times;
            habit.schedule_raw = if matches!(
                parsed.schedule_kind,
                HabitScheduleKind::EveryNDays
                    | HabitScheduleKind::MonthDay
                    | HabitScheduleKind::TimesPerPeriod
                    | HabitScheduleKind::Invalid
            ) {
                Some(raw)
            } else {
                None
            };
        }
    }
    apply_journal_checks(&mut store, vault, index);

    MergedHabits {
        store,
        defined,
        passed_over,
    }
}

/// A habit's schedule as `.brulion/habits.json` holds it for Brulion 0.53.0, which knows three
/// kinds ([`save_habits_store`] writes `daily` for the others).
fn schedule_in_file(kind: HabitScheduleKind, target_per_week: u32, weekdays: &[u8]) -> String {
    match kind {
        HabitScheduleKind::TimesPerWeek => format!("{target_per_week}x"),
        HabitScheduleKind::Weekdays => weekdays
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(","),
        _ => "daily".to_string(),
    }
}

/// The start of the entry [`remember_schedule`] keeps for a habit; no tombstone starts like it.
fn schedule_memory_prefix(habit_id: &str) -> String {
    format!("schedule:{habit_id}:")
}

/// Keep beside the tombstones where the schedule of `habit` comes from: `form`, or, as the note
/// gave it, what is written in the file. A record that comes back from a device with 0.53.0 has
/// lost `scheduleEdited`; with this a choice made here is not undone by it, and a schedule chosen
/// there is told from an older one of the note.
fn remember_schedule(deleted_ids: &mut BTreeSet<String>, habit: &StoredHabit) {
    let prefix = schedule_memory_prefix(&habit.id);
    let source = if habit.schedule_edited {
        "form".to_string()
    } else {
        schedule_in_file(habit.schedule_kind, habit.target_per_week, &habit.weekdays)
    };
    deleted_ids.retain(|entry| !entry.starts_with(&prefix));
    deleted_ids.insert(format!("{prefix}{source}"));
}

/// Whether the schedule stored for a habit was chosen in the habit form and is another one than
/// the note's (`candidate`). A record this version has never written says nothing about that:
/// there, a schedule that is not what 0.53.0 read in the note (`read_by_053`) was chosen.
fn schedule_chosen_in_form(
    stored: &Stored<StoredHabit>,
    candidate: &StoredHabit,
    read_by_053: &str,
    deleted_ids: &BTreeSet<String>,
) -> bool {
    let prefix = schedule_memory_prefix(&stored.id);
    let remembered = deleted_ids
        .iter()
        .find_map(|entry| entry.strip_prefix(&prefix));
    // Of a schedule that is not understood `stored` has a default, which nobody chose.
    if ["scheduleKind", "targetPerWeek", "weekdays"]
        .iter()
        .any(|key| stored.is_unread(key))
    {
        return stored.schedule_edited || remembered == Some("form");
    }
    let of = |h: &StoredHabit| schedule_in_file(h.schedule_kind, h.target_per_week, &h.weekdays);
    let in_file = of(stored);
    if stored.schedule_kind == candidate.schedule_kind
        && stored.schedule_interval == candidate.schedule_interval
        && in_file == of(candidate)
    {
        return false;
    }
    let from_note = remembered.unwrap_or(read_by_053);
    // Brulion 0.43.0 and older had no form and stored the times a week alone, read as `daily`.
    let before_the_form = stored.schedule_kind == HabitScheduleKind::Daily
        && stored.target_per_week != default_target_per_week();
    stored.schedule_edited || (in_file != from_note && !before_the_form)
}

/// A definition of a habit in the text of a note.
struct MarkdownHabitDef {
    name: String,
    /// The name as it is shown: of a block's definition without tags, links as their labels.
    shown_name: String,
    key: String,
    /// The value of `habit::` / `nawyk::`, without the block's id.
    schedule: String,
    /// That value with everything on its line, as Brulion 0.53.0 read it.
    written: String,
    start_date: Option<String>,
    is_page: bool,
    /// 0-based line index of the `habit::` / `nawyk::` line.
    habit_line: usize,
    /// 0-based line indices of all `start::` / `od::` property lines belonging to this definition.
    start_lines: Vec<usize>,
    /// The block's id (`^id`), "" for none.
    block_id: String,
    /// The line that gets that id when the `start::` line it stands on goes.
    id_moves_to: Option<usize>,
    /// The parser has the property too, in a block with this name or as a page's: so it defines a
    /// habit for the habits extension (`brulion-cli habit list`). Others are shown as they always
    /// were (a table's cell, a sentence, code in a list item, a line below a heading), but the text
    /// is no definition, and nothing is written into it.
    is_proper: bool,
    /// A line that would change has a comment or stands in one (`<!-- … -->`, `%%…%%`).
    has_comment: bool,
    /// Its line is a `nawyk::` one.
    is_nawyk: bool,
}

/// The `<!-- … -->` of `text`, over any number of lines.
fn html_comment_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find("<!--") {
        let from = at + open;
        let Some(close) = text[from + 4..].find("-->") else {
            break;
        };
        at = from + 4 + close + 3;
        ranges.push((from, at));
    }
    ranges
}

/// `line` without the id of its block at its end; with any other text there it stays as it is.
fn without_block_id<'a>(line: &'a str, block_id: &str) -> &'a str {
    match block_id_at_end(line) {
        Some(found) if found.id == block_id => &line[..found.from],
        _ => line,
    }
}

/// Strips an ATX heading prefix/suffix (`1..=6` `#` followed by space/tab, never a leading `#tag`)
/// and normalizes whitespace while keeping task signifiers and inline comments intact so
/// `new_check_line` / `read_back` refuses unroundtrippable names (matching `plugins/nawyki`).
fn clean_block_habit_name(raw_text: &str) -> String {
    let mut s = raw_text.trim();
    let hashes = s.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) && matches!(s.as_bytes().get(hashes), Some(b' ' | b'\t')) {
        s = s[hashes..].trim_start_matches([' ', '\t']);
        let trimmed = s.trim_end_matches([' ', '\t']);
        let without_hashes = trimmed.trim_end_matches('#');
        if without_hashes.len() < trimmed.len()
            && (without_hashes.is_empty()
                || without_hashes.ends_with(' ')
                || without_hashes.ends_with('\t'))
        {
            s = without_hashes.trim_end_matches([' ', '\t']);
        }
    }
    simplified(s)
}

/// Replaces byte ranges of `comments` overlapping `[line_start, line_start + line.len())` with
/// ASCII spaces while preserving valid UTF-8 boundaries.
fn mask_line_comments(line: &str, line_start: usize, comments: &[(usize, usize)]) -> String {
    let line_end = line_start + line.len();
    if !comments
        .iter()
        .any(|&(from, to)| from < line_end && line_start < to)
    {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    for (idx, ch) in line.char_indices() {
        let pos = line_start + idx;
        if comments.iter().any(|&(from, to)| from <= pos && pos < to) {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn strip_quote_prefix(s: &str) -> &str {
    let mut rest = s.trim_start();
    while let Some(after) = rest.strip_prefix('>') {
        rest = after.trim_start();
    }
    rest
}

fn parse_start_value(value: &Value) -> Option<String> {
    let written = match value {
        Value::StringList(items) => items.join(", "),
        other => other.to_qstring(),
    };
    let written = written.trim();
    let day = written
        .strip_prefix("[[")
        .and_then(|s| s.strip_suffix("]]"));
    parse_iso_date(day.unwrap_or(written).trim()).map(iso_date)
}

/// Scans `body` (the text of the note `path`, without any leading UTF-8 BOM) for block and
/// leading-property `habit::` / `nawyk::` definitions using `brulion_markdown::parse_note`,
/// matching `brulion-cli habit list` / `plugins/nawyki` semantics.
fn scan_markdown_habit_defs(
    path: &str,
    body: &str,
    page_title: &str,
    dialect: &DialectConfig,
) -> Vec<MarkdownHabitDef> {
    if !contains_ascii_ci(body, "habit::") && !contains_ascii_ci(body, "nawyk::") {
        return Vec::new();
    }
    let split = split_lines(body);
    let lines: Vec<&str> = split.iter().map(|line| line.text).collect();
    let fm_end = skip_frontmatter(&lines);
    let note = parse_note(path, body, dialect, &TimeZone::UTC);
    let mut comments = doc_comment_ranges(body, &split);
    comments.extend(html_comment_ranges(body));
    let math_spans = find_math_spans(body);

    let own_block_of = |line: usize| {
        note.blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.line <= line && line <= b.own_end_line)
            .max_by_key(|(_, b)| b.line)
            .map(|(at, _)| at)
    };

    let mut out: Vec<MarkdownHabitDef> = Vec::new();
    for (block_idx, block) in note.blocks.iter().enumerate() {
        if block.kind == BlockKind::Frontmatter && block.line < fm_end {
            continue;
        }
        let (prop_key, prop_val) = if let Some(v) = block.properties.get("habit") {
            ("habit", v)
        } else if let Some(v) = block.properties.get("nawyk") {
            ("nawyk", v)
        } else {
            continue;
        };

        let block_id = block.id.as_str();
        let is_page = block.kind == BlockKind::Frontmatter;
        let (name, shown_name) = if is_page {
            let name = page_title
                .split_ascii_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            (name.clone(), name)
        } else {
            let plain_source: &str = match &block.task {
                Some(task) => &task.text,
                None => &block.text,
            };
            let plain_first = plain_source.lines().next().unwrap_or_default().trim();
            let shown_name = plain_words(plain_first);
            if shown_name.is_empty() {
                continue;
            }
            let raw_first = lines
                .get(block.line)
                .copied()
                .map(|raw| {
                    let unquoted = strip_quote_prefix(raw);
                    let without_id = without_block_id(unquoted, block_id);
                    clean_block_habit_name(&block_line_text(without_id))
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| plain_first.to_string());
            (raw_first, shown_name)
        };
        let key = fold_key(&name);
        if key.is_empty() {
            continue;
        }

        let mut in_fence = None;
        let mut habit_match: Option<(usize, String)> = None;
        let mut start_lines: Vec<usize> = Vec::new();

        for (line_idx, split_line) in split
            .iter()
            .enumerate()
            .take(block.own_end_line.saturating_add(1))
            .skip(block.line)
        {
            if own_block_of(line_idx) != Some(block_idx) {
                continue;
            }
            let raw_line = split_line.text;
            let fence_text = strip_quote_prefix(raw_line);
            if let Some(open) = in_fence.as_ref() {
                if is_fence_close(fence_text, open) {
                    in_fence = None;
                }
                continue;
            }
            if let Some(open) = fence_open(fence_text) {
                in_fence = Some(open);
                continue;
            }
            let line_start = split_line.start;
            let line_end = line_start + raw_line.len();
            if math_spans
                .iter()
                .any(|span| span.from <= line_start && line_end <= span.to)
            {
                continue;
            }
            let uncommented = mask_line_comments(raw_line, line_start, &comments);
            let at_an_end = line_idx == block.line || line_idx == block.own_end_line;
            let id_for_line = if at_an_end { block_id } else { "" };
            let without_id = without_block_id(&uncommented, id_for_line);
            let trimmed = strip_quote_prefix(without_id).trim();
            if is_property_line_of(trimmed, prop_key) {
                let val = trimmed
                    .split_once("::")
                    .map(|(_, v)| v.trim())
                    .unwrap_or("");
                // `brulion-markdown` preserves inline comments in `block.properties` values, so
                // compare against the raw (comment-intact) value too while keeping `schedule`
                // comment-free and `has_comment` set so commented lines are never rewritten.
                let raw_without_id = without_block_id(raw_line, id_for_line);
                let raw_val = strip_quote_prefix(raw_without_id)
                    .trim()
                    .split_once("::")
                    .map(|(_, v)| v.trim())
                    .unwrap_or("");
                if parse_property_value(prop_key, val) == *prop_val
                    || parse_property_value(prop_key, raw_val) == *prop_val
                {
                    habit_match = Some((line_idx, val.to_string()));
                }
            }
            if (is_page || line_idx > block.line) && extract_habit_start_property(trimmed).is_some()
            {
                start_lines.push(line_idx);
            }
        }

        let Some((habit_line, schedule)) = habit_match else {
            continue;
        };
        let written = {
            let raw = lines[habit_line];
            let lower = raw.to_ascii_lowercase();
            let marker = format!("{prop_key}::");
            lower
                .rfind(&marker)
                .map_or(schedule.as_str(), |pos| raw[pos + marker.len()..].trim())
                .to_string()
        };
        let start_date = block
            .properties
            .get("start")
            .or_else(|| block.properties.get("od"))
            .and_then(parse_start_value);

        let has_id = |line: &usize| without_block_id(lines[*line], block_id) != lines[*line];
        let id_moves_to = (!block_id.is_empty() && start_lines.iter().any(has_id))
            .then(|| {
                (block.line..=block.own_end_line).rfind(|&line| {
                    own_block_of(line) == Some(block_idx) && !start_lines.contains(&line)
                })
            })
            .flatten();
        let has_comment = [habit_line]
            .iter()
            .chain(&start_lines)
            .chain(&id_moves_to)
            .any(|&line| {
                let (start, end) = (split[line].start, split[line].start + lines[line].len());
                comments.iter().any(|&(from, to)| from < end && start < to)
            });

        out.push(MarkdownHabitDef {
            name,
            shown_name,
            key,
            schedule,
            written,
            start_date,
            is_page,
            habit_line,
            start_lines,
            block_id: block_id.to_string(),
            id_moves_to,
            is_proper: true,
            has_comment,
            is_nawyk: prop_key != "habit",
        });
    }

    out
}

impl MarkdownHabitDef {
    /// The habit it defines, with nothing recorded.
    fn to_habit(&self) -> StoredHabit {
        defined_habit(
            &self.name,
            &self.key,
            &self.schedule,
            self.start_date.clone(),
        )
    }
}

/// The habit a definition with these says, with nothing recorded.
fn defined_habit(name: &str, key: &str, schedule: &str, start_date: Option<String>) -> StoredHabit {
    let parsed = parse_habit_schedule(schedule);
    // Retain the raw schedule text for extended/invalid kinds so `.brulion/habits.json`
    // (which writes `daily` for 0.53.0 compatibility) can restore the schedule if
    // the note definition disappears or syncs later.
    let schedule_raw = if matches!(
        parsed.schedule_kind,
        HabitScheduleKind::EveryNDays
            | HabitScheduleKind::MonthDay
            | HabitScheduleKind::TimesPerPeriod
            | HabitScheduleKind::Invalid
    ) {
        parsed
            .schedule_raw
            .or_else(|| Some(schedule.trim().to_string()))
    } else {
        None
    };
    // Always retain journal checks/skips in the store even when the schedule is
    // invalid so fixing the note restores history; `project_habit_entry` hides
    // statistics for invalid schedules.
    StoredHabit {
        id: habit_id(key),
        name: name.to_string(),
        target_per_week: parsed.target_per_week,
        schedule_kind: parsed.schedule_kind,
        weekdays: parsed.weekdays,
        schedule_interval: parsed.schedule_interval,
        month_day: parsed.month_day,
        schedule_period: parsed.schedule_period,
        schedule_times: parsed.schedule_times,
        schedule_raw,
        start_date,
        schedule_edited: false,
        kind: HabitKind::Boolean,
        target_value: None,
        unit: None,
        completed_dates: BTreeSet::new(),
        skipped_dates: BTreeSet::new(),
        open_dates: BTreeSet::new(),
        cleared_dates: BTreeSet::new(),
        journal_dates: BTreeSet::new(),
        values_by_date: BTreeMap::new(),
    }
}

/// Whether `def`, of the leading lines of `note`, is what makes its page a habit: of the two blocks
/// of properties `habit` counts before `nawyk`, and a leading line before the frontmatter's.
fn makes_the_page(def: &MarkdownHabitDef, note: &ParsedNote) -> bool {
    def.is_page
        && def.is_proper
        && (!def.is_nawyk || !frontmatter_properties(&note.frontmatter).contains_key("habit"))
}

/// The habit a page is by its properties.
struct PageHabit {
    name: String,
    key: String,
    schedule: String,
    start_date: Option<String>,
}

impl PageHabit {
    fn to_habit(&self) -> StoredHabit {
        defined_habit(
            &self.name,
            &self.key,
            &self.schedule,
            self.start_date.clone(),
        )
    }
}

/// The habit `note` is by its page properties (the frontmatter and the leading `key:: value`
/// lines, as the parser puts them together), read as the habits extension reads them: `habit`,
/// else `nawyk`; `start`, else `od`; the name is the page's title.
fn page_habit(note: &ParsedNote) -> Option<PageHabit> {
    let text = |key: &str| {
        note.properties.get(key).map(|value| match value {
            Value::StringList(items) => items.join(", "),
            other => other.to_qstring(),
        })
    };
    let schedule = text("habit").or_else(|| text("nawyk"))?;
    let name = note.title.split_ascii_whitespace().collect::<Vec<_>>();
    let name = name.join(" ");
    let key = fold_key(&name);
    let start_date = text("start")
        .or_else(|| text("od"))
        .and_then(|written| parse_start_value(&Value::String(written)));
    (!key.is_empty()).then(|| PageHabit {
        name,
        key,
        schedule: schedule.trim().to_string(),
        start_date,
    })
}

/// `line` with `new` in place of `old`, the value of its `habit::` / `nawyk::`; what is around the
/// value stays, also the block's id at the end.
fn replace_habit_property_value(line: &str, old: &str, new: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let after_marker = ["habit::", "nawyk::"]
        .into_iter()
        .find_map(|marker| Some(lower.find(marker)? + marker.len()))?;
    let (head, rest) = line.split_at(after_marker);
    if old.is_empty() {
        let behind = if rest.trim().is_empty() { "" } else { rest };
        return Some(format!("{head} {new}{behind}"));
    }
    let value = rest.trim_start();
    let blank = &rest[..rest.len() - value.len()];
    Some(format!("{head}{blank}{new}{}", value.strip_prefix(old)?))
}

/// Replaces `def`'s `habit::` / `nawyk::` value in `content` with `new_schedule` and removes its
/// `start::` / `od::` property lines, keeping every other byte (CRLF, missing trailing newline,
/// tables, code blocks) intact; the block's id on a removed line goes to the block's last line.
/// `None`: there is no place for that id.
fn update_habit_definition_in_text(
    content: &str,
    def: &MarkdownHabitDef,
    new_schedule: &str,
) -> Option<String> {
    let lines = split_lines(content);
    let is_removed = |line: usize| def.start_lines.contains(&line);
    let habit_line = lines.get(def.habit_line)?.text;
    let mut changed = vec![(
        def.habit_line,
        replace_habit_property_value(habit_line, &def.schedule, new_schedule)?,
    )];

    if let Some(last) = def.id_moves_to {
        let text = lines.get(last)?.text;
        if block_id_at_end(text).is_some() {
            return None;
        }
        if last != def.habit_line {
            changed.push((last, text.to_string()));
        }
        let (_, text) = changed.last_mut()?;
        *text = format!("{} ^{}", text.trim_end(), def.block_id);
    }

    let removes_last = is_removed(lines.len() - 1);
    let mut kept: Vec<Line<'_>> = Vec::with_capacity(lines.len());
    for (at, line) in lines.into_iter().enumerate() {
        if is_removed(at) {
            continue;
        }
        let new = changed.iter().find(|(changed, _)| *changed == at);
        let text = new.map_or(line.text, |(_, text)| text.as_str());
        kept.push(Line { text, ..line });
    }
    if removes_last && let Some(last) = kept.last_mut() {
        last.eol = Eol::None;
    }
    Some(join_lines(&kept))
}

/// A habit as a note defines it, and where.
#[derive(Clone)]
struct NoteHabit {
    /// With nothing recorded; its id is the one a habit made of the definition has.
    habit: StoredHabit,
    /// Its name as names are compared.
    key: String,
    /// See [`MarkdownHabitDef::shown_name`].
    shown_name: String,
    /// The schedule Brulion 0.53.0 read in its text ([`schedule_in_file`]).
    read_by_053: String,
    /// It is a page: `[[Name]]` in journal checks.
    is_page: bool,
    /// See [`MarkdownHabitDef::is_proper`].
    is_proper: bool,
    path: String,
    page_title: String,
    /// A page's frontmatter, which the view of Brulion 0.54.0 and older did not read.
    new_to_view: bool,
    /// The definition of the name the view read before this one, which counts first by path.
    before: Option<Box<NoteHabit>>,
}

/// The habits defined in notes, except for the note `except`: the first definition of each name, a
/// proper one before one that is not. A page's own goes before those of its blocks.
fn discover_markdown_habits(
    vault: &mut Vault,
    index: &VaultIndex,
    except: Option<&str>,
) -> Vec<NoteHabit> {
    let dialect = dialect_config(vault.config());
    let mut files = vault.markdown_files();
    files.sort_by(|a, b| a.path.cmp(&b.path));

    // Of each note, in the order of their paths: its own as a page, then its definitions.
    let mut of_notes: Vec<(Option<NoteHabit>, Vec<NoteHabit>)> = Vec::new();

    for stat in files {
        let path = &stat.path;
        if is_any_conflict_copy(path) || Some(path.as_str()) == except {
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
        let body = content.strip_prefix('\u{feff}').unwrap_or(&content);
        let defs = scan_markdown_habit_defs(path, body, &page_title, &dialect);
        let note_habit = |def: &MarkdownHabitDef| {
            let (kind, target, weekdays) = parse_habit_schedule_053(&def.written);
            NoteHabit {
                habit: def.to_habit(),
                key: def.key.clone(),
                shown_name: def.shown_name.clone(),
                read_by_053: schedule_in_file(kind, target, &weekdays),
                is_page: def.is_page,
                is_proper: def.is_proper,
                path: path.clone(),
                page_title: page_title.clone(),
                new_to_view: false,
                before: None,
            }
        };

        let own = note.and_then(|note| {
            let page = page_habit(note)?;
            // Its leading lines, the older view read as well.
            let leading = defs.iter().find(|def| makes_the_page(def, note));
            let leading = leading.map(note_habit);
            Some(NoteHabit {
                habit: page.to_habit(),
                shown_name: page.name,
                key: page.key,
                // 0.53.0 read no frontmatter: no schedule of a file is taken for its reading.
                new_to_view: leading.is_none(),
                read_by_053: leading.map_or_else(|| "-".to_string(), |def| def.read_by_053),
                is_page: true,
                is_proper: true,
                path: path.clone(),
                page_title: page_title.clone(),
                before: None,
            })
        });
        of_notes.push((own, defs.iter().map(note_habit).collect()));
    }

    // Without the frontmatters: what the older view read.
    let mut before = FirstOfName::default();
    for def in of_notes.iter().flat_map(|(_, defs)| defs) {
        before.add(def.clone());
    }
    let mut found = FirstOfName::default();
    for (own, defs) in of_notes {
        for def in own.into_iter().chain(defs) {
            found.add(def);
        }
    }

    let mut out = found.habits;
    for def in &mut out {
        if def.new_to_view {
            def.before = before
                .at
                .get(&def.key)
                .map(|&at| Box::new(before.habits[at].clone()));
        }
    }
    out
}

/// The first definition of each name, a proper one before one that is not.
#[derive(Default)]
struct FirstOfName {
    habits: Vec<NoteHabit>,
    /// The index in `habits` of each name.
    at: HashMap<String, usize>,
}

impl FirstOfName {
    fn add(&mut self, found: NoteHabit) {
        match self.at.get(&found.key) {
            Some(&at) => {
                if !self.habits[at].is_proper && found.is_proper {
                    self.habits[at] = found;
                }
            }
            None => {
                self.at.insert(found.key.clone(), self.habits.len());
                self.habits.push(found);
            }
        }
    }
}

fn extract_habit_start_property(trimmed: &str) -> Option<String> {
    let lower = trimmed.to_ascii_lowercase();
    for marker in ["start::", "od::"] {
        if let Some(rest) = lower.strip_prefix(marker) {
            let raw = trimmed[trimmed.len() - rest.len()..].trim();
            let cleaned = raw
                .strip_prefix("[[")
                .and_then(|s| s.strip_suffix("]]"))
                .unwrap_or(raw)
                .trim();
            if let Some(d) = parse_iso_date(cleaned) {
                return Some(iso_date(d));
            }
        }
    }
    None
}

/// Parsed habit schedule matching `docs/SYNTAX.md` "Habits" and `plugins/nawyki/src/schedule.rs`,
/// delegated to the `nawyki` WASM plugin rather than re-implemented in the host.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedHabitSchedule {
    schedule_kind: HabitScheduleKind,
    target_per_week: u32,
    weekdays: Vec<u8>,
    schedule_interval: Option<u32>,
    month_day: Option<u8>,
    schedule_period: Option<HabitSchedulePeriod>,
    schedule_times: Option<u32>,
    schedule_raw: Option<String>,
}

impl ParsedHabitSchedule {
    fn daily() -> Self {
        Self {
            schedule_kind: HabitScheduleKind::Daily,
            target_per_week: 7,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
        }
    }

    fn every_n_days(interval: u32) -> Self {
        if interval <= 1 {
            return Self::daily();
        }
        Self {
            schedule_kind: HabitScheduleKind::EveryNDays,
            target_per_week: 0,
            weekdays: Vec::new(),
            schedule_interval: Some(interval),
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
        }
    }

    fn weekdays(weekdays: Vec<u8>, interval: u32) -> Self {
        let interval = interval.max(1);
        let target_per_week = if interval == 1 {
            u32::try_from(weekdays.len()).unwrap_or(1).clamp(1, 7)
        } else {
            0
        };
        Self {
            schedule_kind: HabitScheduleKind::Weekdays,
            target_per_week,
            weekdays,
            schedule_interval: (interval > 1).then_some(interval),
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
        }
    }

    fn month_day(month_day: u8, interval: u32) -> Self {
        let interval = interval.max(1);
        Self {
            schedule_kind: HabitScheduleKind::MonthDay,
            target_per_week: 0,
            weekdays: Vec::new(),
            schedule_interval: (interval > 1).then_some(interval),
            month_day: Some(month_day),
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
        }
    }

    fn times(times: u32, period: HabitSchedulePeriod, interval: u32) -> Self {
        let interval = interval.max(1);
        if period == HabitSchedulePeriod::Week && interval == 1 {
            return Self {
                schedule_kind: HabitScheduleKind::TimesPerWeek,
                target_per_week: times.clamp(1, 7),
                weekdays: Vec::new(),
                schedule_interval: None,
                month_day: None,
                schedule_period: None,
                schedule_times: None,
                schedule_raw: None,
            };
        }
        Self {
            schedule_kind: HabitScheduleKind::TimesPerPeriod,
            target_per_week: 0,
            weekdays: Vec::new(),
            schedule_interval: (interval > 1).then_some(interval),
            month_day: None,
            schedule_period: Some(period),
            schedule_times: Some(times),
            schedule_raw: None,
        }
    }

    fn invalid(raw: &str) -> Self {
        Self {
            schedule_kind: HabitScheduleKind::Invalid,
            target_per_week: 0,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: Some(raw.trim().to_string()),
        }
    }
}

fn parsed_schedule_from_plugin_map(map: &VariantMap, raw: &str) -> ParsedHabitSchedule {
    if map.contains_key("error") {
        return ParsedHabitSchedule::invalid(raw);
    }
    let kind = map.get("kind").map(Variant::to_qstring).unwrap_or_default();
    let interval = map.get("interval").map(Variant::to_i64).unwrap_or(1).max(1) as u32;
    match kind.as_str() {
        "days" | "daily" => ParsedHabitSchedule::every_n_days(interval),
        "weekdays" => {
            let weekdays: Vec<u8> = map
                .get("weekdays")
                .map(|v| {
                    v.to_list()
                        .into_iter()
                        .filter_map(|d| {
                            u8::try_from(d.to_i64())
                                .ok()
                                .filter(|v| (1..=7).contains(v))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if weekdays.is_empty() {
                ParsedHabitSchedule::invalid(raw)
            } else {
                ParsedHabitSchedule::weekdays(weekdays, interval)
            }
        }
        "monthDay" => {
            let md = map
                .get("monthDay")
                .map(Variant::to_i64)
                .unwrap_or(0)
                .clamp(0, 31) as u8;
            ParsedHabitSchedule::month_day(md, interval)
        }
        "times" => {
            let period = match map.get("period").map(Variant::to_qstring).as_deref() {
                Some("week") => HabitSchedulePeriod::Week,
                Some("year") => HabitSchedulePeriod::Year,
                Some("month") => HabitSchedulePeriod::Month,
                _ => return ParsedHabitSchedule::invalid(raw),
            };
            let times = map.get("times").map(Variant::to_i64).unwrap_or(0);
            if times < 1 {
                return ParsedHabitSchedule::invalid(raw);
            }
            ParsedHabitSchedule::times(times as u32, period, interval)
        }
        _ => ParsedHabitSchedule::invalid(raw),
    }
}

fn parse_habit_schedule_via_plugin(
    plugin: &ResolvedHabitsPlugin,
    schedule: &str,
) -> ParsedHabitSchedule {
    let key = (plugin.hash.clone(), schedule.to_string());
    if let Ok(guard) = habits_schedule_cache().lock()
        && let Some(cached) = guard.get(&key)
    {
        return cached.clone();
    }
    let mut args = VariantMap::new();
    args.insert("text".into(), vtext(schedule));
    let parsed = match run_habits_plugin_stateless(
        plugin,
        "schedule",
        args,
        jiff::civil::date(2026, 1, 1),
        UiLanguage::En,
        Weekday::Monday,
    ) {
        Ok(resp) => parsed_schedule_from_plugin_map(&resp, schedule),
        Err(_) => ParsedHabitSchedule::invalid(schedule),
    };
    if let Ok(mut guard) = habits_schedule_cache().lock() {
        if guard.len() >= 512 {
            guard.clear();
        }
        guard.insert(key, parsed.clone());
    }
    parsed
}

fn parse_habit_schedule(schedule: &str) -> ParsedHabitSchedule {
    let Ok(plugin) = resolve_builtin_habits_plugin() else {
        return ParsedHabitSchedule::invalid(schedule);
    };
    parse_habit_schedule_via_plugin(&plugin, schedule)
}

/// The schedule parser of Brulion 0.44.0 to 0.53.0, unchanged. Its records do not say whether a
/// schedule was read in the note or chosen in the form; [`schedule_chosen_in_form`] compares.
fn parse_habit_schedule_053(schedule: &str) -> (HabitScheduleKind, u32, Vec<u8>) {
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

fn schedule_spec_variant(habit: &StoredHabit) -> Variant {
    let mut spec = VariantMap::new();
    match habit.schedule_kind {
        HabitScheduleKind::Daily => {
            spec.insert("kind".into(), vtext("daily"));
        }
        HabitScheduleKind::EveryNDays => {
            spec.insert("kind".into(), vtext("everyNDays"));
            spec.insert(
                "interval".into(),
                Variant::Int(i64::from(habit.schedule_interval.unwrap_or(1).max(1))),
            );
        }
        HabitScheduleKind::Weekdays => {
            spec.insert("kind".into(), vtext("weekdays"));
            spec.insert(
                "interval".into(),
                Variant::Int(i64::from(habit.schedule_interval.unwrap_or(1).max(1))),
            );
            spec.insert(
                "weekdays".into(),
                Variant::List(
                    habit
                        .weekdays
                        .iter()
                        .map(|&d| Variant::Int(i64::from(d)))
                        .collect(),
                ),
            );
        }
        HabitScheduleKind::MonthDay => {
            spec.insert("kind".into(), vtext("monthDay"));
            spec.insert(
                "interval".into(),
                Variant::Int(i64::from(habit.schedule_interval.unwrap_or(1).max(1))),
            );
            spec.insert(
                "monthDay".into(),
                Variant::Int(i64::from(habit.month_day.unwrap_or(0))),
            );
        }
        HabitScheduleKind::TimesPerWeek => {
            spec.insert("kind".into(), vtext("timesPerWeek"));
            spec.insert(
                "times".into(),
                Variant::Int(i64::from(habit.target_per_week.clamp(1, 7))),
            );
        }
        HabitScheduleKind::TimesPerPeriod => {
            spec.insert("kind".into(), vtext("timesPerPeriod"));
            let period = match habit.schedule_period.unwrap_or(HabitSchedulePeriod::Month) {
                HabitSchedulePeriod::Week => "week",
                HabitSchedulePeriod::Month => "month",
                HabitSchedulePeriod::Year => "year",
            };
            spec.insert("period".into(), vtext(period));
            spec.insert(
                "interval".into(),
                Variant::Int(i64::from(habit.schedule_interval.unwrap_or(1).max(1))),
            );
            spec.insert(
                "times".into(),
                Variant::Int(i64::from(habit.schedule_times.unwrap_or(1).max(1))),
            );
        }
        HabitScheduleKind::Invalid => {
            spec.insert("kind".into(), vtext("invalid"));
        }
    }
    Variant::Map(spec)
}

fn habit_start_hint(habit: &StoredHabit, today: Date) -> Option<String> {
    if let Some(start) = habit.start_date.as_deref()
        && parse_iso_date(start).is_some()
    {
        return Some(start.to_string());
    }
    // Preserve host compatibility for habits whose earliest activity is a positive numeric value
    // without a corresponding mark date in completed/skipped/open/cleared.
    let earliest_value = habit
        .values_by_date
        .iter()
        .filter(|(_, v)| v.is_finite() && **v > 0.0)
        .find_map(|(s, _)| parse_iso_date(s));
    let val_date = earliest_value.filter(|&d| d <= today)?;
    let earliest_mark = [
        habit.completed_dates.iter().find_map(|s| parse_iso_date(s)),
        habit.skipped_dates.iter().find_map(|s| parse_iso_date(s)),
        habit.open_dates.iter().find_map(|s| parse_iso_date(s)),
        habit.cleared_dates.iter().find_map(|s| parse_iso_date(s)),
    ]
    .into_iter()
    .flatten()
    .min();
    match earliest_mark {
        Some(m) if m <= val_date => None,
        _ => Some(iso_date(val_date)),
    }
}

fn invalid_habit_entry(habit: &StoredHabit) -> HabitEntry {
    HabitEntry {
        id: habit.id.clone(),
        name: habit.name.clone(),
        target_per_week: 0,
        streak: 0,
        completed_today: false,
        last14_days: Vec::new(),
        schedule_kind: HabitScheduleKind::Invalid,
        weekdays: Vec::new(),
        schedule_interval: None,
        month_day: None,
        schedule_period: None,
        schedule_times: None,
        schedule_label: None,
        schedule_raw: habit.schedule_raw.clone(),
        kind: habit.kind,
        target_value: habit.target_value,
        unit: habit.unit.clone(),
        today_value: None,
        best_streak: 0,
        streak_unit: None,
        completion_rate_30d: 0,
        completion_rate: None,
        scheduled_dates: None,
        completed_dates: Vec::new(),
        skipped_dates: Vec::new(),
        values_by_date: BTreeMap::new(),
    }
}

fn project_habits_via_plugin(
    plugin: &ResolvedHabitsPlugin,
    habits: &[&StoredHabit],
    today: Date,
    language: UiLanguage,
    week_start: Weekday,
) -> Result<Vec<HabitEntry>, RpcError> {
    if habits.is_empty() {
        return Ok(Vec::new());
    }
    let today_iso = iso_date(today);
    let cutoff_365 = iso_date(add_days(today, -365).unwrap_or(today));
    let mut payload = Vec::with_capacity(habits.len());
    for habit in habits {
        let mut item = VariantMap::new();
        item.insert("id".into(), vtext(&habit.id));
        if habit.schedule_kind == HabitScheduleKind::Invalid {
            item.insert(
                "schedule".into(),
                vtext(habit.schedule_raw.as_deref().unwrap_or("")),
            );
        } else {
            item.insert("scheduleSpec".into(), schedule_spec_variant(habit));
        }
        if let Some(start) = habit_start_hint(habit, today) {
            item.insert("start".into(), vtext(start));
        }
        item.insert(
            "completedDates".into(),
            Variant::List(habit.completed_dates.iter().map(vtext).collect()),
        );
        item.insert(
            "skippedDates".into(),
            Variant::List(habit.skipped_dates.iter().map(vtext).collect()),
        );
        item.insert(
            "openDates".into(),
            Variant::List(habit.open_dates.iter().map(vtext).collect()),
        );
        item.insert(
            "clearedDates".into(),
            Variant::List(habit.cleared_dates.iter().map(vtext).collect()),
        );
        payload.push(Variant::Map(item));
    }

    let mut args = VariantMap::new();
    args.insert("date".into(), vtext(&today_iso));
    args.insert("lang".into(), vtext(lang_code(language)));
    args.insert(
        "weekStart".into(),
        Variant::Int(week_start.to_monday_one_offset() as i64),
    );
    args.insert("habits".into(), Variant::List(payload));

    let resp = run_habits_plugin_stateless(plugin, "stats", args, today, language, week_start)?;
    if resp.contains_key("error") {
        let msg = resp
            .get("message")
            .map(Variant::to_qstring)
            .unwrap_or_default();
        return Err(RpcError::internal(if msg.is_empty() {
            "Habits plugin stats command failed".to_string()
        } else {
            msg
        }));
    }
    let stats_list = resp.get("habits").map(Variant::to_list).unwrap_or_default();

    let mut out = Vec::with_capacity(habits.len());
    for (habit, stats_val) in habits.iter().zip(stats_list) {
        if habit.schedule_kind == HabitScheduleKind::Invalid || !stats_val.get("valid").to_bool() {
            out.push(invalid_habit_entry(habit));
            continue;
        }
        let streak = stats_val.get("streak").to_i64().max(0) as u32;
        let best_streak = stats_val.get("bestStreak").to_i64().max(0) as u32;
        let streak_unit = match stats_val.get("streakUnit").to_qstring().as_str() {
            "days" => Some(HabitStreakUnit::Days),
            "times" => Some(HabitStreakUnit::Times),
            "weeks" => Some(HabitStreakUnit::Weeks),
            "months" => Some(HabitStreakUnit::Months),
            "years" => Some(HabitStreakUnit::Years),
            _ => None,
        };
        let completion_rate = {
            let v = stats_val.get("completionRate");
            v.is_number().then(|| v.to_i64().clamp(0, 100) as u32)
        };
        let completed_today = stats_val.get("completedToday").to_bool();
        let last14_days: Vec<bool> = stats_val
            .get("last14Days")
            .to_list()
            .into_iter()
            .map(|v| v.to_bool())
            .collect();
        let scheduled_dates = {
            let v = stats_val.get("scheduledDates");
            if v.is_null() {
                None
            } else {
                Some(
                    v.to_list()
                        .into_iter()
                        .map(|d| d.to_qstring())
                        .filter(|s| !s.is_empty())
                        .collect(),
                )
            }
        };
        let schedule_label = match habit.schedule_kind {
            HabitScheduleKind::Daily | HabitScheduleKind::TimesPerWeek => None,
            HabitScheduleKind::Weekdays if habit.schedule_interval.unwrap_or(1) <= 1 => None,
            _ => {
                let s = stats_val.get("scheduleLabel").to_qstring();
                (!s.is_empty()).then_some(s)
            }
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
            .filter(|d| d.as_str() >= cutoff_365.as_str() && !habit.completed_dates.contains(*d))
            .cloned()
            .collect();
        let values_by_date: BTreeMap<String, f64> = habit
            .values_by_date
            .iter()
            .filter(|(d, _)| d.as_str() >= cutoff_365.as_str())
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        let today_value = habit.values_by_date.get(&today_iso).copied();

        let target_per_week = match habit.schedule_kind {
            HabitScheduleKind::Daily | HabitScheduleKind::TimesPerWeek => {
                habit.target_per_week.clamp(1, 7)
            }
            HabitScheduleKind::Weekdays if habit.schedule_interval.unwrap_or(1) <= 1 => {
                habit.target_per_week.clamp(1, 7)
            }
            _ => 0,
        };

        out.push(HabitEntry {
            id: habit.id.clone(),
            name: habit.name.clone(),
            target_per_week,
            streak,
            completed_today,
            last14_days,
            schedule_kind: habit.schedule_kind,
            weekdays: habit.weekdays.clone(),
            schedule_interval: habit.schedule_interval,
            month_day: habit.month_day,
            schedule_period: habit.schedule_period,
            schedule_times: habit.schedule_times,
            schedule_label,
            schedule_raw: None,
            kind: habit.kind,
            target_value: habit.target_value,
            unit: habit.unit.clone(),
            today_value,
            best_streak,
            streak_unit,
            completion_rate_30d: completion_rate.unwrap_or(0),
            completion_rate,
            scheduled_dates,
            completed_dates,
            skipped_dates,
            values_by_date,
        });
    }
    if out.len() != habits.len() {
        return Err(RpcError::internal(format!(
            "Habits plugin returned {} entries for {} habits",
            out.len(),
            habits.len()
        )));
    }
    Ok(out)
}

fn project_habit_entry_checked(
    habit: &StoredHabit,
    today: Date,
    language: UiLanguage,
    week_start: Weekday,
) -> Result<HabitEntry, RpcError> {
    let plugin = resolve_builtin_habits_plugin()?;
    project_habits_via_plugin(&plugin, &[habit], today, language, week_start)?
        .into_iter()
        .next()
        .ok_or_else(|| RpcError::internal("Habits plugin returned no projected entry"))
}

#[cfg(test)]
fn project_habit_entry(
    habit: &StoredHabit,
    today: Date,
    language: UiLanguage,
    week_start: Weekday,
) -> HabitEntry {
    project_habit_entry_checked(habit, today, language, week_start).expect("nawyki stats command")
}

#[cfg(test)]
mod occlusion_and_tracked_tests {
    use super::occlusion::{self, Mask};
    use super::tracked::{self, CardKey, Review, Store};

    fn mask(group: u32, x: u32, y: u32, w: u32, h: u32, label: &str) -> Mask {
        Mask {
            group,
            x,
            y,
            width: w,
            height: h,
            label: label.to_string(),
            hint: String::new(),
        }
    }

    // ---- Picture occlusion --------------------------------------------------------------------

    #[test]
    fn a_picture_alone_on_its_line_is_an_image_of_the_notebook_only() {
        assert_eq!(
            occlusion::image_of_line("![[Serce człowieka.png]]").as_deref(),
            Some("Serce człowieka.png")
        );
        assert_eq!(
            occlusion::image_of_line("  ![[Obrazy/Płuca.JPG|300]]  ").as_deref(),
            Some("Obrazy/Płuca.JPG")
        );
        assert_eq!(
            occlusion::image_of_line("![serce](Obrazy/Serce.webp)").as_deref(),
            Some("Obrazy/Serce.webp")
        );
        assert_eq!(
            occlusion::image_of_line("![serce](<Obrazy/Żółw morski.png> \"tytuł\")").as_deref(),
            Some("Obrazy/Żółw morski.png")
        );
        for none in [
            "![[Notatka]]",
            "![[plik.pdf]]",
            "![x](https://example.com/a.png)",
            "![x](data:image/png;base64,AAAA)",
            "![x](javascript:alert(1).png)",
            "Tekst ![[a.png]]",
            "![[a.png]] tekst",
            "[[a.png]]",
            "",
        ] {
            assert_eq!(occlusion::image_of_line(none), None, "{none}");
        }
    }

    #[test]
    fn a_mask_line_is_read_with_its_group_rectangle_label_and_hint() {
        let m = occlusion::mask_of_line("%%occlusion 2 12.5 30 20 8.25;;Lewa komora;;pompuje%%")
            .unwrap();
        assert_eq!(
            m,
            Mask {
                group: 2,
                x: 1250,
                y: 3000,
                width: 2000,
                height: 825,
                label: "Lewa komora".into(),
                hint: "pompuje".into(),
            }
        );
        // A scheduling comment after it; a rectangle past the edge is cut at it.
        let m = occlusion::mask_of_line("  %%occlusion 1 90 0 30 5%% <!--SR:!2026-12-01,3,250-->")
            .unwrap();
        assert_eq!((m.x, m.width, m.label.as_str()), (9000, 1000, ""));
        for none in [
            "%%occlusion 0 1 1 1 1%%",
            "%%occlusion 101 1 1 1 1%%",
            "%%occlusion 1 1 1 1%%",
            "%%occlusion 1 1 1 0 5%%",
            "%%occlusion 1 100 1 5 5%%",
            "%%occlusion 1 -1 1 5 5%%",
            "%%occlusion 1 1,5 1 5 5%%",
            "%%occlusion 1 101 1 5 5%%",
            "%%occlusionx 1 1 1 5 5%%",
            "%%occlusion 1 1 1 5 5",
            "- %%occlusion 1 1 1 5 5%%",
            "%%occlusion 1 1 1 5 5%% tekst",
        ] {
            assert_eq!(occlusion::mask_of_line(none), None, "{none}");
        }
    }

    #[test]
    fn a_mask_is_written_back_as_it_is_read() {
        let m = Mask {
            group: 3,
            x: 1250,
            y: 5,
            width: 2001,
            height: 10_000,
            label: "Prawy;;przedsionek %%".into(),
            hint: "ząb\nkolano".into(),
        };
        let line = occlusion::mask_line(&m);
        assert_eq!(
            line,
            "%%occlusion 3 12.5 0.05 20.01 99.95;;Prawy;przedsionek %;;ząb kolano%%"
        );
        let back = occlusion::mask_of_line(&line).unwrap();
        assert_eq!(back.label, "Prawy;przedsionek %");
        assert_eq!(back.height, 9995);
        assert_eq!(
            occlusion::mask_line(&mask(1, 0, 0, 100, 100, "")),
            "%%occlusion 1 0 0 1 1%%"
        );
    }

    #[test]
    fn masks_replace_only_their_lines_keeping_crlf_bom_and_other_bytes() {
        let note = "\u{feff}#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n%%occlusion 1 10.50 10 5 5;;Aorta%%\r\n%%occlusion 2 50 50 10 10;;Komora%% <!--SR:!fsrs,2026-12-20T08:00:00.000Z,3,3.17,5.28,2,4,0,0,2026-12-17T08:00:00.000Z-->\r\n\r\nżółw::turtle\r\n";
        // The first mask kept as written (`10.50`), the second moved, a third added.
        let out = occlusion::with_masks(
            note,
            3,
            "Serce.png",
            &[
                mask(1, 1050, 1000, 500, 500, "Aorta"),
                mask(2, 5100, 5000, 1000, 1000, "Komora"),
                mask(3, 0, 0, 2000, 2000, "Przedsionek"),
            ],
        )
        .unwrap();
        assert_eq!(
            out,
            "\u{feff}#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n%%occlusion 1 10.50 10 5 5;;Aorta%%\r\n%%occlusion 2 51 50 10 10;;Komora%%\r\n%%occlusion 3 0 0 20 20;;Przedsionek%% <!--SR:!fsrs,2026-12-20T08:00:00.000Z,3,3.17,5.28,2,4,0,0,2026-12-17T08:00:00.000Z-->\r\n\r\nżółw::turtle\r\n"
        );
        // Every mask removed: the lines and the comment go, the rest stays.
        let none = occlusion::with_masks(note, 3, "Serce.png", &[]).unwrap();
        assert_eq!(
            none,
            "\u{feff}#fiszki\r\n\r\nSerce — budowa\r\n![[Serce.png]]\r\n\r\nżółw::turtle\r\n"
        );
    }

    #[test]
    fn masks_after_a_last_picture_without_a_line_break_keep_it_missing() {
        let note = "#flashcards\n\n![[Mapa Polski.png]]";
        let out = occlusion::with_masks(
            note,
            2,
            "Mapa Polski.png",
            &[mask(1, 4000, 2000, 1000, 800, "Łódź")],
        )
        .unwrap();
        assert_eq!(
            out,
            "#flashcards\n\n![[Mapa Polski.png]]\n%%occlusion 1 40 20 10 8;;Łódź%%"
        );
        // The same masks again: nothing changes.
        assert_eq!(
            occlusion::with_masks(
                &out,
                2,
                "Mapa Polski.png",
                &[mask(1, 4000, 2000, 1000, 800, "Łódź")]
            )
            .unwrap(),
            out
        );
        // A line that is no longer the picture.
        assert!(occlusion::with_masks(note, 0, "Mapa Polski.png", &[]).is_err());
        assert!(occlusion::with_masks(note, 9, "Mapa Polski.png", &[]).is_err());
        assert!(occlusion::with_masks(note, 2, "Inna.png", &[]).is_err());
    }

    // ---- The recall fork's tracked_files.json ------------------------------------------------

    const STORE: &str = r##"{
  "queues": {"queue": [7], "repeatQueue": [], "cramQueue": []},
  "reviewedCounts": {"2026-12-14": {"new": 1, "due": 2}},
  "items": [
    {"nextReview": 0, "ID": 0, "fileIndex": 0, "itemType": "note", "deckName": "default", "timesReviewed": 0, "timesCorrect": 0, "errorStreak": 0, "data": {}},
    {
      "nextReview": 1797148800000,
      "ID": 7,
      "fileIndex": 0,
      "itemType": "card",
      "deckName": "fiszki/hiszpański",
      "timesReviewed": 3,
      "timesCorrect": 2,
      "errorStreak": 1,
      "data": {"dueAt": "2026-12-12T08:00:00.000Z", "stability": 4.5, "difficulty": 6.25, "state": 2, "scheduledDays": 4, "learningStep": 0, "reps": 3, "lapses": 1, "lastReviewAt": "2026-12-08T08:00:00.000Z", "cardId": "7", "scheduleStatus": "review", "przyszłość": {"klucz": "wartość \u017c\ud83d\udc22"}}
    },
    {"nextReview": 1797400000000, "ID": 8, "fileIndex": 0, "itemType": "card", "deckName": "x", "timesReviewed": 2, "timesCorrect": 2, "errorStreak": 0, "data": {"due": "2026-12-15T09:00:00.000Z", "stability": 9, "difficulty": 4, "elapsed_days": 3, "scheduled_days": 9, "reps": 2, "lapses": 0, "state": 2, "last_review": "2026-12-06T09:00:00.000Z"}},
    {"nextReview": 1797400000000, "ID": 9, "fileIndex": 0, "itemType": "card", "deckName": "x", "timesReviewed": 1, "timesCorrect": 1, "errorStreak": 0, "data": {"ease": 2.5, "lastInterval": 10, "iteration": 1}}
  ],
  "trackedFiles": [
    {"path": "Nauka/Hiszpański — słówka.md", "items": {"file": 0}, "tags": ["#fiszki"], "cardItems": [
      {"lineNo": 4, "cardTextHash": "000000", "itemIds": [7]},
      {"lineNo": 9, "cardTextHash": "14b8d4", "itemIds": [8, 9]},
      {"lineNo": 12, "cardTextHash": "abcdef", "blockID": "ab12", "itemIds": [9]}
    ]}
  ],
  "mtime": 1797000000000,
  "nieznane": [1.50, true, null, "ą"]
}"##;

    #[test]
    fn cyrb53_and_the_card_text_hash_are_the_forks() {
        assert_eq!(tracked::cyrb53("a"), "1c2ba782c97901");
        assert_eq!(tracked::cyrb53("revenge"), "e64cc3b748385");
        assert_eq!(tracked::cyrb53("Zażółć gęślą jaźń 🐢"), "119f69ab31bae3");
        assert_eq!(tracked::text_hash("Stolica Peru::Lima"), "14b8d4");
        assert_eq!(
            tracked::text_hash("Stolica Peru::Lima <!--SR:!2026-12-10,4,250-->  \n"),
            tracked::text_hash("Stolica Peru::Lima ")
        );
    }

    #[test]
    fn a_card_is_found_by_block_id_text_hash_then_line_in_a_polish_path() {
        let store = Store::parse(STORE).unwrap();
        let path = "Nauka/Hiszpański — słówka.md";
        let by_line = CardKey {
            path,
            line: 4,
            text: "el perro::pies",
            block_id: None,
        };
        assert_eq!(store.card_items(&by_line), vec![1]);
        let by_hash = CardKey {
            path,
            line: 30,
            text: "Stolica Peru::Lima",
            block_id: None,
        };
        assert_eq!(store.card_items(&by_hash), vec![2, 3]);
        let by_block = CardKey {
            path,
            line: 4,
            text: "x",
            block_id: Some("ab12"),
        };
        assert_eq!(store.card_items(&by_block), vec![3]);
        // Another note, an untracked card.
        assert!(
            store
                .card_items(&CardKey {
                    path: "Nauka/Hiszpanski — slowka.md",
                    line: 4,
                    text: "el perro::pies",
                    block_id: None
                })
                .is_empty()
        );
        assert!(
            store
                .card_items(&CardKey {
                    path,
                    line: 5,
                    text: "nic",
                    block_id: None
                })
                .is_empty()
        );
    }

    #[test]
    fn items_states_read_fsrs_both_spellings_and_sm2() {
        let store = Store::parse(STORE).unwrap();
        assert_eq!(store.state(0), None);
        let fsrs = store.state(1).unwrap();
        assert_eq!(fsrs.stability, Some(4.5));
        assert_eq!(fsrs.difficulty, Some(6.25));
        assert_eq!(fsrs.interval_days, 4);
        assert_eq!(fsrs.reps, 3);
        assert_eq!(
            tracked::iso_of_utc_ms(fsrs.due_ms),
            "2026-12-12T08:00:00.000Z"
        );
        assert_eq!(
            tracked::iso_of_utc_ms(fsrs.last_ms),
            "2026-12-08T08:00:00.000Z"
        );
        let legacy = store.state(2).unwrap();
        assert_eq!((legacy.stability, legacy.interval_days), (Some(9.0), 9));
        assert_eq!(
            tracked::iso_of_utc_ms(legacy.last_ms),
            "2026-12-06T09:00:00.000Z"
        );
        let sm2 = store.state(3).unwrap();
        assert_eq!(
            (sm2.ease, sm2.stability, sm2.interval_days),
            (Some(250.0), None, 10)
        );
        assert_eq!(store.state(99), None);
    }

    fn review(grade: u8) -> Review {
        Review {
            grade,
            stability: 11.75,
            difficulty: 5.5,
            state: 2,
            was_review: true,
            interval_days: 12,
            elapsed_days: 7,
            now_ms: 1_797_235_200_000,
            due_ms: 1_797_235_200_000 + 12 * 86_400_000,
            sm2_ease: 260.0,
        }
    }

    /// `after` is `before` but for the spans replaced.
    fn changed_spans(before: &str, after: &str) -> (String, String) {
        let prefix = before
            .bytes()
            .zip(after.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        let suffix = before
            .bytes()
            .rev()
            .zip(after.bytes().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(before.len() - prefix)
            .min(after.len() - prefix);
        (
            before[prefix..before.len() - suffix].to_string(),
            after[prefix..after.len() - suffix].to_string(),
        )
    }

    #[test]
    fn a_review_changes_only_the_values_brulion_owns_byte_for_byte() {
        let store = Store::parse(STORE).unwrap();
        let out = store.reviewed(1, &review(3));
        let expected = STORE
            .replace("\"nextReview\": 1797148800000", "\"nextReview\": 1798272000000")
            .replace("\"timesReviewed\": 3", "\"timesReviewed\": 4")
            .replace("\"timesCorrect\": 2,\n      \"errorStreak\": 1", "\"timesCorrect\": 3,\n      \"errorStreak\": 0")
            .replace(
                r#""dueAt": "2026-12-12T08:00:00.000Z", "stability": 4.5, "difficulty": 6.25, "state": 2, "scheduledDays": 4, "learningStep": 0, "reps": 3, "lapses": 1, "lastReviewAt": "2026-12-08T08:00:00.000Z""#,
                r#""dueAt": "2026-12-26T08:00:00.000Z", "stability": 11.75, "difficulty": 5.5, "state": 2, "scheduledDays": 12, "learningStep": 0, "reps": 4, "lapses": 1, "lastReviewAt": "2026-12-14T08:00:00.000Z""#,
            );
        assert_eq!(out, expected);
        // Unknown fields, escapes and Polish text are as they were.
        assert!(out.contains(r#""przyszłość": {"klucz": "wartość \u017c\ud83d\udc22"}"#));
        assert!(out.contains(r#""nieznane": [1.50, true, null, "ą"]"#));
        assert!(Store::parse(&out).is_some());
        // The other items are untouched.
        let (b, a) = changed_spans(STORE, &out);
        assert!(!b.contains("\"ID\": 8") && !a.contains("\"ID\": 8"));
    }

    #[test]
    fn again_counts_an_error_and_a_lapse_and_legacy_and_sm2_items_keep_their_spelling() {
        let store = Store::parse(STORE).unwrap();
        let mut again = review(1);
        again.state = 3;
        let out = store.reviewed(2, &again);
        assert!(out.contains(r#""timesReviewed": 3, "timesCorrect": 2, "errorStreak": 1"#));
        assert!(out.contains(r#""due": "2026-12-26T08:00:00.000Z", "stability": 11.75, "difficulty": 5.5, "elapsed_days": 7, "scheduled_days": 12, "reps": 3, "lapses": 1, "state": 3, "last_review": "2026-12-14T08:00:00.000Z""#));
        let sm2 = store.reviewed(3, &review(4));
        assert!(sm2.contains(r#""data": {"ease": 2.6, "lastInterval": 12, "iteration": 2}"#));
        assert_eq!(store.reviewed(42, &review(3)), STORE);
    }

    #[test]
    fn malformed_or_foreign_json_is_no_store() {
        for bad in [
            "",
            "{",
            "[]",
            "{\"items\": [], \"trackedFiles\": {}}",
            "{\"items\": []}",
            "{\"items\": [], \"trackedFiles\": []} x",
            "{\"items\": [1,], \"trackedFiles\": []}",
            "{\"items\": [\"\u{1}\"], \"trackedFiles\": []}",
            "{\"items\": [\"\\x\"], \"trackedFiles\": []}",
        ] {
            assert!(Store::parse(bad).is_none(), "{bad:?}");
        }
        let deep = format!("{}{}", "[".repeat(10_000), "]".repeat(10_000));
        assert!(tracked::parse(&deep).is_none());
        let bom = "\u{feff}{\"items\": [], \"trackedFiles\": []}";
        assert!(Store::parse(bom).is_some());
        // A tracked file without cardItems, an item without data.
        let store = Store::parse(
            r#"{"items": [{"ID": 1, "nextReview": 5}], "trackedFiles": [{"path": "a.md"}]}"#,
        )
        .unwrap();
        assert!(
            store
                .card_items(&CardKey {
                    path: "a.md",
                    line: 0,
                    text: "a::b",
                    block_id: None
                })
                .is_empty()
        );
        assert_eq!(store.state(0), None);
        assert!(
            store
                .reviewed(0, &review(3))
                .contains("\"nextReview\": 1798272000000")
        );
    }

    #[test]
    fn times_and_the_store_path_follow_the_fork() {
        assert_eq!(tracked::iso_of_utc_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            tracked::utc_ms_of_iso("2026-12-12T08:00:00.123Z"),
            Some(1_797_062_400_123)
        );
        assert_eq!(
            tracked::utc_ms_of_iso("2026-12-12T10:00:00+02:00"),
            Some(1_797_062_400_000)
        );
        assert_eq!(
            tracked::utc_ms_of_iso("2026-12-12"),
            Some(1_797_033_600_000)
        );
        assert_eq!(tracked::utc_ms_of_iso("jutro"), None);
        assert_eq!(tracked::utc_ms_of_iso("2026-13-01"), None);
        let dir = tracked::PLUGIN_DIRS[0];
        assert_eq!(
            tracked::store_path_of(dir, None),
            format!("{dir}/tracked_files.json")
        );
        assert_eq!(
            tracked::store_path_of(
                dir,
                Some(r#"{"settings": {"dataLocation": "In Vault Folder"}}"#)
            ),
            "tracked_files.json"
        );
        assert_eq!(
            tracked::store_path_of(
                dir,
                Some(
                    r#"{"settings": {"dataLocation": "In the folder specified below", "customFolder": "Nauka/Powtórki"}}"#
                )
            ),
            "Nauka/Powtórki/tracked_files.json"
        );
        assert_eq!(
            tracked::store_path_of(
                dir,
                Some(
                    r#"{"settings": {"dataLocation": "In the folder specified below", "customFolder": "../poza.json"}}"#
                )
            ),
            format!("{dir}/tracked_files.json")
        );
        assert_eq!(
            tracked::store_path_of(dir, Some("{zepsute")),
            format!("{dir}/tracked_files.json")
        );
    }
}

#[cfg(test)]
mod habit_schedule_tests {
    use super::*;

    #[test]
    fn parses_every_row_of_syntax_md_table_in_pl_en_and_de() {
        // Row 1: every (n-th) day from the start
        for daily in [
            "",
            "   ",
            "codziennie",
            "daily",
            "every day",
            "täglich",
            "tak",
            "yes",
        ] {
            assert_eq!(
                parse_habit_schedule(daily),
                ParsedHabitSchedule::daily(),
                "{daily:?}"
            );
        }
        assert_eq!(
            parse_habit_schedule("co 2 dni"),
            ParsedHabitSchedule::every_n_days(2)
        );
        assert_eq!(
            parse_habit_schedule("every 3 days"),
            ParsedHabitSchedule::every_n_days(3)
        );
        assert_eq!(
            parse_habit_schedule("alle 3 Tage"),
            ParsedHabitSchedule::every_n_days(3)
        );

        // Row 2: weekdays (every n-th week)
        assert_eq!(
            parse_habit_schedule("pn, śr, pt"),
            ParsedHabitSchedule::weekdays(vec![1, 3, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("poniedziałek i czwartek"),
            ParsedHabitSchedule::weekdays(vec![1, 4], 1)
        );
        assert_eq!(
            parse_habit_schedule("mon, fri"),
            ParsedHabitSchedule::weekdays(vec![1, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("w dni robocze"),
            ParsedHabitSchedule::weekdays(vec![1, 2, 3, 4, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("every weekday"),
            ParsedHabitSchedule::weekdays(vec![1, 2, 3, 4, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("werktags"),
            ParsedHabitSchedule::weekdays(vec![1, 2, 3, 4, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("co tydzień w poniedziałek, piątek"),
            ParsedHabitSchedule::weekdays(vec![1, 5], 1)
        );
        assert_eq!(
            parse_habit_schedule("every 2 weeks on Monday"),
            ParsedHabitSchedule::weekdays(vec![1], 2)
        );
        assert_eq!(
            parse_habit_schedule("Mo, Mi, Fr"),
            ParsedHabitSchedule::weekdays(vec![1, 3, 5], 1)
        );

        // Row 3: day of the month
        assert_eq!(
            parse_habit_schedule("co miesiąc 15."),
            ParsedHabitSchedule::month_day(15, 1)
        );
        assert_eq!(
            parse_habit_schedule("every month on the 15th"),
            ParsedHabitSchedule::month_day(15, 1)
        );
        assert_eq!(
            parse_habit_schedule("co miesiąc ostatniego"),
            ParsedHabitSchedule::month_day(0, 1)
        );
        assert_eq!(
            parse_habit_schedule("every month on the last"),
            ParsedHabitSchedule::month_day(0, 1)
        );
        assert_eq!(
            parse_habit_schedule("co 2 miesiące 31."),
            ParsedHabitSchedule::month_day(31, 2)
        );

        // Row 4: N times per week/month/year or block of n periods
        for three_wk in [
            "3 razy w tygodniu",
            "3x w tygodniu",
            "3/tydz",
            "3 dni w tygodniu",
            "3 times a week",
            "3x/week",
            "3-mal pro Woche",
        ] {
            assert_eq!(
                parse_habit_schedule(three_wk),
                ParsedHabitSchedule::times(3, HabitSchedulePeriod::Week, 1),
                "{three_wk:?}"
            );
        }
        assert_eq!(
            parse_habit_schedule("raz w miesiącu"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("dwa razy w miesiącu"),
            ParsedHabitSchedule::times(2, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("twice a month"),
            ParsedHabitSchedule::times(2, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("einmal im Monat"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("5 razy na 2 tygodnie"),
            ParsedHabitSchedule::times(5, HabitSchedulePeriod::Week, 2)
        );
        assert_eq!(
            parse_habit_schedule("5-mal in 2 Wochen"),
            ParsedHabitSchedule::times(5, HabitSchedulePeriod::Week, 2)
        );
        assert_eq!(
            parse_habit_schedule("co tydzień"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Week, 1)
        );
        assert_eq!(
            parse_habit_schedule("every week"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Week, 1)
        );
        assert_eq!(
            parse_habit_schedule("co miesiąc"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Month, 1)
        );
        assert_eq!(
            parse_habit_schedule("every year"),
            ParsedHabitSchedule::times(1, HabitSchedulePeriod::Year, 1)
        );

        // `when done` / `po wykonaniu` is ignored
        assert_eq!(
            parse_habit_schedule("co miesiąc 15. po wykonaniu"),
            ParsedHabitSchedule::month_day(15, 1)
        );
        assert_eq!(
            parse_habit_schedule("3 times a week when done"),
            ParsedHabitSchedule::times(3, HabitSchedulePeriod::Week, 1)
        );
    }

    #[test]
    fn rejects_unknown_and_impossible_schedules_without_defaulting_to_daily() {
        for bad in [
            "co drugi wtorek",
            "every other Tuesday",
            "8 razy w tygodniu",
            "8 times a week",
            "0 razy w tygodniu",
            "32 razy w miesiącu",
            "367 razy w roku",
            "every month on the 2nd Tuesday",
            "every 2 weekdays",
            "coś zupełnie nieznanego",
        ] {
            let parsed = parse_habit_schedule(bad);
            assert_eq!(
                parsed.schedule_kind,
                HabitScheduleKind::Invalid,
                "expected Invalid for {bad:?}, got {parsed:?}"
            );
            assert_eq!(parsed.target_per_week, 0, "{bad:?}");
            assert_eq!(parsed.schedule_raw.as_deref(), Some(bad), "{bad:?}");
        }
    }

    #[test]
    fn invalid_habit_projection_produces_no_statistics() {
        let mut completed = BTreeSet::new();
        completed.insert("2026-12-07".to_string());
        let habit = StoredHabit {
            id: "hab-bad".to_string(),
            name: "Zły nawyk".to_string(),
            target_per_week: 0,
            schedule_kind: HabitScheduleKind::Invalid,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: None,
            schedule_period: None,
            schedule_times: None,
            schedule_raw: Some("every other Tuesday".to_string()),
            start_date: None,
            schedule_edited: false,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            completed_dates: completed,
            skipped_dates: BTreeSet::new(),
            open_dates: BTreeSet::new(),
            cleared_dates: BTreeSet::new(),
            journal_dates: BTreeSet::new(),
            values_by_date: BTreeMap::new(),
        };
        let entry = project_habit_entry(
            &habit,
            jiff::civil::date(2026, 12, 7),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(entry.schedule_kind, HabitScheduleKind::Invalid);
        assert_eq!(entry.schedule_raw.as_deref(), Some("every other Tuesday"));
        assert_eq!(entry.target_per_week, 0);
        assert_eq!(entry.streak, 0);
        assert_eq!(entry.best_streak, 0);
        assert_eq!(entry.completion_rate_30d, 0);
        assert!(!entry.completed_today);
        assert!(entry.last14_days.is_empty());
        assert!(entry.completed_dates.is_empty());
        assert!(entry.skipped_dates.is_empty());
    }

    #[test]
    fn monthly_day_and_interval_schedules_compute_due_days_and_labels() {
        // MonthDay(31) clamps to Feb 28 in non-leap 2026 and Feb 29 in leap 2028.
        let m31 = StoredHabit {
            id: "hab-m31".to_string(),
            name: "Rachunki".to_string(),
            target_per_week: 0,
            schedule_kind: HabitScheduleKind::MonthDay,
            weekdays: Vec::new(),
            schedule_interval: None,
            month_day: Some(31),
            schedule_period: None,
            schedule_times: None,
            schedule_raw: None,
            start_date: Some("2026-01-31".to_string()),
            schedule_edited: false,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            completed_dates: BTreeSet::from(["2026-01-31".to_string(), "2026-02-28".to_string()]),
            skipped_dates: BTreeSet::new(),
            open_dates: BTreeSet::new(),
            cleared_dates: BTreeSet::new(),
            journal_dates: BTreeSet::new(),
            values_by_date: BTreeMap::new(),
        };
        let proj_pl = project_habit_entry(
            &m31,
            jiff::civil::date(2026, 2, 28),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(proj_pl.streak, 2);
        assert_eq!(
            proj_pl.scheduled_dates.as_deref(),
            Some(&["2026-01-31".to_string(), "2026-02-28".to_string()][..])
        );
        assert!(proj_pl.schedule_label.is_some());

        let proj_leap = project_habit_entry(
            &m31,
            jiff::civil::date(2028, 2, 29),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        let leap_dates = proj_leap.scheduled_dates.unwrap_or_default();
        assert!(leap_dates.iter().any(|d| d == "2028-02-29"));
        assert!(!leap_dates.iter().any(|d| d == "2028-02-28"));
    }

    #[test]
    fn trailing_period_in_recurrence_schedule_is_accepted() {
        assert_eq!(
            parse_habit_schedule("Codziennie."),
            ParsedHabitSchedule::daily()
        );
        assert_eq!(
            parse_habit_schedule("every day."),
            ParsedHabitSchedule::daily()
        );
        assert_eq!(
            parse_habit_schedule("co 2 dni."),
            ParsedHabitSchedule::every_n_days(2)
        );
        assert_eq!(
            parse_habit_schedule("co miesiąc 15."),
            ParsedHabitSchedule::month_day(15, 1)
        );
    }

    #[test]
    fn stats_count_from_start_ignore_off_days_and_handle_times_per_week() {
        let make = |parsed: ParsedHabitSchedule,
                    start: Option<&str>,
                    done: &[&str],
                    skipped: &[&str]| StoredHabit {
            id: "hab-test".to_string(),
            name: "Test".to_string(),
            target_per_week: parsed.target_per_week,
            schedule_kind: parsed.schedule_kind,
            weekdays: parsed.weekdays,
            schedule_interval: parsed.schedule_interval,
            month_day: parsed.month_day,
            schedule_period: parsed.schedule_period,
            schedule_times: parsed.schedule_times,
            schedule_raw: parsed.schedule_raw,
            start_date: start.map(ToOwned::to_owned),
            schedule_edited: false,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            completed_dates: done.iter().map(|s| (*s).to_string()).collect(),
            skipped_dates: skipped.iter().map(|s| (*s).to_string()).collect(),
            open_dates: BTreeSet::new(),
            cleared_dates: BTreeSet::new(),
            journal_dates: BTreeSet::new(),
            values_by_date: BTreeMap::new(),
        };

        // Point 4a: `co 2 dni`, start 2026-12-18, done 18/20/22 on 2026-12-22 -> 100%, streak 3.
        let h_2d = make(
            parse_habit_schedule("co 2 dni"),
            Some("2026-12-18"),
            &["2026-12-18", "2026-12-20", "2026-12-22"],
            &[],
        );
        let p_2d = project_habit_entry(
            &h_2d,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_2d.streak, 3);
        assert_eq!(p_2d.best_streak, 3);
        assert_eq!(p_2d.streak_unit, Some(HabitStreakUnit::Times));
        assert_eq!(p_2d.completion_rate, Some(100));
        assert_eq!(p_2d.completion_rate_30d, 100);
        assert_eq!(
            p_2d.scheduled_dates.as_deref(),
            Some(
                &[
                    "2026-12-18".to_string(),
                    "2026-12-20".to_string(),
                    "2026-12-22".to_string(),
                    "2026-12-24".to_string(),
                    "2026-12-26".to_string(),
                    "2026-12-28".to_string(),
                    "2026-12-30".to_string(),
                ][..]
            )
        );

        // Point 4b: `co miesiąc 15.` done 13/14/15 Dec on 2026-12-22 -> streak 1 (off-days ignored).
        let h_m15 = make(
            parse_habit_schedule("co miesiąc 15."),
            None,
            &["2026-12-13", "2026-12-14", "2026-12-15"],
            &[],
        );
        let p_m15 = project_habit_entry(
            &h_m15,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_m15.streak, 1);
        assert_eq!(p_m15.best_streak, 1);
        assert_eq!(p_m15.streak_unit, Some(HabitStreakUnit::Times));
        assert_eq!(p_m15.completion_rate, Some(100));
        assert_eq!(p_m15.completion_rate_30d, 100);

        // Point 4c: `co 2 miesiące 1.` start 2026-09-01, done Sep 1 & Nov 1 on Dec 22 -> 100%, streak 2.
        let h_2m = make(
            parse_habit_schedule("co 2 miesiące 1."),
            Some("2026-09-01"),
            &["2026-09-01", "2026-11-01"],
            &[],
        );
        let p_2m = project_habit_entry(
            &h_2m,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_2m.streak, 2);
        assert_eq!(p_2m.best_streak, 2);
        assert_eq!(p_2m.streak_unit, Some(HabitStreakUnit::Times));
        assert_eq!(p_2m.completion_rate, Some(100));
        assert_eq!(p_2m.completion_rate_30d, 100);
        // December 2026 has NO due date for `co 2 miesiące 1.` anchored on Sep 1.
        assert_eq!(
            p_2m.scheduled_dates.as_deref(),
            Some(&["2026-09-01".to_string(), "2026-11-01".to_string()][..])
        );

        // Point 4d: No due date in the window -> `completion_rate: None` (not 0%).
        let h_no_due = make(
            parse_habit_schedule("co miesiąc 15."),
            Some("2026-12-16"),
            &[],
            &[],
        );
        let p_no_due = project_habit_entry(
            &h_no_due,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_no_due.completion_rate, None);
        assert_eq!(p_no_due.scheduled_dates.as_deref(), Some(&[][..]));

        // Point 5: `co tydzień` done 5 weeks running -> streak 5, 100%, unit = Weeks.
        let h_wk = make(
            parse_habit_schedule("co tydzień"),
            Some("2026-11-23"),
            &[
                "2026-11-25",
                "2026-12-02",
                "2026-12-09",
                "2026-12-16",
                "2026-12-22",
            ],
            &[],
        );
        let p_wk = project_habit_entry(
            &h_wk,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(p_wk.streak, 5);
        assert_eq!(p_wk.best_streak, 5);
        assert_eq!(p_wk.streak_unit, Some(HabitStreakUnit::Weeks));
        assert_eq!(p_wk.completion_rate, Some(100));
        assert_eq!(p_wk.completion_rate_30d, 100);
        assert_eq!(p_wk.scheduled_dates, None);
    }

    #[test]
    fn times_per_period_stats_cover_partial_periods_skips_year_turn_and_week_start() {
        let make = |parsed: ParsedHabitSchedule,
                    start: Option<&str>,
                    done: &[&str],
                    skipped: &[&str]| StoredHabit {
            id: "hab-tpp".to_string(),
            name: "Period".to_string(),
            target_per_week: parsed.target_per_week,
            schedule_kind: parsed.schedule_kind,
            weekdays: parsed.weekdays,
            schedule_interval: parsed.schedule_interval,
            month_day: parsed.month_day,
            schedule_period: parsed.schedule_period,
            schedule_times: parsed.schedule_times,
            schedule_raw: parsed.schedule_raw,
            start_date: start.map(ToOwned::to_owned),
            schedule_edited: false,
            kind: HabitKind::Boolean,
            target_value: None,
            unit: None,
            completed_dates: done.iter().map(|s| (*s).to_string()).collect(),
            skipped_dates: skipped.iter().map(|s| (*s).to_string()).collect(),
            open_dates: BTreeSet::new(),
            cleared_dates: BTreeSet::new(),
            journal_dates: BTreeSet::new(),
            values_by_date: BTreeMap::new(),
        };

        // 1. First partial week cut by start (Wed 2026-03-04): unmet partial week is not missed;
        //    met partial week counts toward streak and rate.
        let h_unmet_partial = make(
            parse_habit_schedule("2 times a week"),
            Some("2026-03-04"),
            &["2026-03-04", "2026-03-10", "2026-03-11"],
            &[],
        );
        let p = project_habit_entry(
            &h_unmet_partial,
            jiff::civil::date(2026, 3, 16),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p.streak, p.best_streak, p.completion_rate),
            (1, 1, Some(100))
        );
        assert_eq!(p.streak_unit, Some(HabitStreakUnit::Weeks));

        let h_met_partial = make(
            parse_habit_schedule("2 times a week"),
            Some("2026-03-04"),
            &["2026-03-04", "2026-03-06", "2026-03-10", "2026-03-11"],
            &[],
        );
        let p = project_habit_entry(
            &h_met_partial,
            jiff::civil::date(2026, 3, 16),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p.streak, p.best_streak, p.completion_rate),
            (2, 2, Some(100))
        );

        // 2. Skips lower the period target and excuse a period (never negative; excused keeps streak).
        let h_skips = make(
            parse_habit_schedule("2 razy w tygodniu"),
            Some("2026-03-02"),
            &["2026-03-02", "2026-03-23"],
            &[
                "2026-03-03", // week 1: 1 done + 1 skip -> target 1, met
                "2026-03-09",
                "2026-03-10", // week 2: 2 skips -> excused
                "2026-03-16",
                "2026-03-17",
                "2026-03-18", // week 3: 3 skips -> excused (never negative)
                "2026-03-30", // week 5 (current): pending
            ],
        );
        // On 2026-03-22 (end of week 3): week 1 met, weeks 2 & 3 excused -> streak 1, 100%.
        let p_w3 = project_habit_entry(
            &h_skips,
            jiff::civil::date(2026, 3, 22),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(
            (p_w3.streak, p_w3.best_streak, p_w3.completion_rate),
            (1, 1, Some(100))
        );
        // On 2026-04-01 (week 5): week 4 had 1/2 -> missed -> streak 0, best 1, rate 50% (1/2).
        let p_w5 = project_habit_entry(
            &h_skips,
            jiff::civil::date(2026, 4, 1),
            UiLanguage::Pl,
            Weekday::Monday,
        );
        assert_eq!(
            (p_w5.streak, p_w5.best_streak, p_w5.completion_rate),
            (0, 1, Some(50))
        );

        // 3. Turn of the year & leap February (2027-12 -> 2028-01 -> 2028-02-29).
        let h_turn = make(
            parse_habit_schedule("once a month"),
            Some("2027-12-10"),
            &["2027-12-20", "2028-01-15", "2028-02-29"],
            &[],
        );
        let p_leap = project_habit_entry(
            &h_turn,
            jiff::civil::date(2028, 3, 1),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p_leap.streak, p_leap.best_streak, p_leap.completion_rate),
            (3, 3, Some(100))
        );
        assert_eq!(p_leap.streak_unit, Some(HabitStreakUnit::Months));

        // Yearly habit across year boundary.
        let h_yr = make(
            parse_habit_schedule("every year"),
            Some("2024-01-01"),
            &["2024-06-01", "2025-07-01"],
            &[],
        );
        let p_yr = project_habit_entry(
            &h_yr,
            jiff::civil::date(2026, 12, 16),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p_yr.streak, p_yr.best_streak, p_yr.completion_rate),
            (2, 2, Some(100))
        );
        assert_eq!(p_yr.streak_unit, Some(HabitStreakUnit::Years));

        // 4. Week start: Monday vs Sunday (Saturday 2026-03-07 and Sunday 2026-03-08).
        let h_ws = make(
            parse_habit_schedule("every week"),
            Some("2026-03-02"),
            &["2026-03-07", "2026-03-08"],
            &[],
        );
        // Monday weeks: Sat 03-07 and Sun 03-08 are in the SAME week -> streak 1.
        let p_mon = project_habit_entry(
            &h_ws,
            jiff::civil::date(2026, 3, 8),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(p_mon.streak, 1);
        // Sunday weeks: Sun 03-08 opens a NEW week -> streak 2.
        let p_sun = project_habit_entry(
            &h_ws,
            jiff::civil::date(2026, 3, 8),
            UiLanguage::En,
            Weekday::Sunday,
        );
        assert_eq!(p_sun.streak, 2);

        // 5. Future start -> zero streak, no completion rate.
        let h_future = make(
            parse_habit_schedule("once a month"),
            Some("2027-01-01"),
            &["2026-12-20"],
            &[],
        );
        let p_fut = project_habit_entry(
            &h_future,
            jiff::civil::date(2026, 12, 22),
            UiLanguage::En,
            Weekday::Monday,
        );
        assert_eq!(
            (p_fut.streak, p_fut.best_streak, p_fut.completion_rate),
            (0, 0, None)
        );
    }

    #[test]
    fn save_habits_store_writes_all_new_kinds_readable_by_0_53_0_struct() {
        use brulion_vault::MemFs;

        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        enum OldScheduleKind {
            Daily,
            TimesPerWeek,
            Weekdays,
        }

        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct OldStoredHabit {
            id: String,
            schedule_kind: OldScheduleKind,
        }

        #[derive(Debug, Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct OldStore {
            habits: Vec<OldStoredHabit>,
        }

        let kinds = [
            ("daily", parse_habit_schedule("codziennie")),
            ("everyNDays", parse_habit_schedule("co 3 dni")),
            ("timesPerWeek", parse_habit_schedule("3 razy w tygodniu")),
            ("weekdays", parse_habit_schedule("pn, śr, pt")),
            (
                "weekdays2w",
                parse_habit_schedule("every 2 weeks on Monday"),
            ),
            ("monthDay", parse_habit_schedule("co miesiąc 15.")),
            ("timesPerPeriod", parse_habit_schedule("raz w miesiącu")),
            ("invalid", parse_habit_schedule("every other Tuesday")),
        ];
        let store = HabitsStoreFile {
            kept: Kept::default(),
            habits: kinds
                .into_iter()
                .map(|(id, p)| StoredHabit {
                    id: id.to_string(),
                    name: id.to_string(),
                    target_per_week: p.target_per_week,
                    schedule_kind: p.schedule_kind,
                    weekdays: p.weekdays,
                    schedule_interval: p.schedule_interval,
                    month_day: p.month_day,
                    schedule_period: p.schedule_period,
                    schedule_times: p.schedule_times,
                    schedule_raw: p.schedule_raw,
                    start_date: None,
                    schedule_edited: false,
                    kind: HabitKind::Boolean,
                    target_value: None,
                    unit: None,
                    completed_dates: BTreeSet::from(["2026-12-01".to_string()]),
                    skipped_dates: BTreeSet::new(),
                    open_dates: BTreeSet::new(),
                    cleared_dates: BTreeSet::new(),
                    journal_dates: BTreeSet::new(),
                    values_by_date: BTreeMap::new(),
                })
                .map(Stored::from)
                .collect(),
            deleted_ids: BTreeSet::new(),
            unread_ids: Vec::new(),
        };

        let fs = MemFs::new();
        save_habits_store(&fs, "/vault", &store, UiLanguage::En).unwrap();
        let raw = fs
            .read("/vault/.brulion/habits.json", 1_000_000)
            .unwrap()
            .unwrap();
        let parsed: OldStore = serde_json::from_slice(&raw)
            .expect("0.53.0 3-variant enum must deserialize every saved habit");
        assert_eq!(parsed.habits.len(), 8);
        assert!(matches!(
            parsed.habits[0].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert!(matches!(
            parsed.habits[1].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert!(matches!(
            parsed.habits[2].schedule_kind,
            OldScheduleKind::TimesPerWeek
        ));
        assert!(matches!(
            parsed.habits[3].schedule_kind,
            OldScheduleKind::Weekdays
        ));
        assert!(matches!(
            parsed.habits[4].schedule_kind,
            OldScheduleKind::Weekdays
        ));
        assert!(matches!(
            parsed.habits[5].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert!(matches!(
            parsed.habits[6].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert!(matches!(
            parsed.habits[7].schedule_kind,
            OldScheduleKind::Daily
        ));
        assert_eq!(parsed.habits[7].id, "invalid");
    }

    #[test]
    fn clean_block_habit_name_strips_atx_headings_and_keeps_tags_and_signifiers() {
        assert_eq!(
            clean_block_habit_name("## Ćwiczenia żółć ##"),
            "Ćwiczenia żółć"
        );
        assert_eq!(clean_block_habit_name("###   Bieg   ###"), "Bieg");
        assert_eq!(clean_block_habit_name("#sport"), "#sport");
        assert_eq!(clean_block_habit_name("Leki #rano"), "Leki #rano");
        assert_eq!(clean_block_habit_name("Leki ⏫"), "Leki ⏫");
        assert_eq!(clean_block_habit_name("Joga %%ukryte%%"), "Joga %%ukryte%%");
        assert_eq!(clean_block_habit_name("##   ##"), "");
    }
}
