//! Spaced-repetition flashcards (FSRS-6 via `brulion-fsrsfit`) and habit tracking persisted in
//! `.brulion/habits.json` over `VaultFs` (plus Markdown `habit::` / `nawyk::` discovery).

use std::collections::{BTreeSet, HashMap};
use std::io::Write;

use brulion_dates::{Date, add_days, days_to, iso_date, parse_iso_date};
use brulion_fsrsfit::{Memory, is_log_path, next as fsrs_next};
use brulion_index::VaultIndex;
use brulion_markdown::{TaskStatus, find_clozes};
use brulion_notebook::notebook_weights;
use brulion_qtjson::{JsonString, Value as QtJsonValue};
use brulion_text::{fnv1a64_hex, fold_key};
use brulion_util::paths;
use brulion_vault::{Vault, VaultFs};
use serde::{Deserialize, Serialize};

use crate::protocol::{
    FlashcardItem, FlashcardReviewParams, FlashcardReviewResult, FlashcardsDueResult, HabitEntry,
    HabitsSummaryResult, HabitsToggleParams, HabitsToggleResult, RpcError,
};
use crate::workspace_tools::is_any_conflict_copy;

const FLASHCARD_STATE_PREFIX: &str = "shell/flashcards/card/";
const FLASHCARD_REVIEWED_PREFIX: &str = "shell/flashcards/reviewed/";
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

#[derive(Debug, Clone)]
struct ExtractedCard {
    id: String,
    deck: String,
    front: String,
    back: String,
    page_id: String,
}

/// Build the `flashcards.due` snapshot by extracting real flashcards from Markdown notes in
/// `vault` and filtering by each card's FSRS-6 due date stored in `vault.store_ref()`.
pub fn build_flashcards_due(
    vault: &mut Vault,
    index: &VaultIndex,
    today: Date,
) -> FlashcardsDueResult {
    let today_iso = iso_date(today);
    let extracted = extract_vault_flashcards(vault, index);
    let mut due_cards = Vec::new();

    for card in extracted {
        let state = load_card_state(vault, &card.id);
        let is_due = state
            .as_ref()
            .is_none_or(|st| st.due_date.as_str() <= today_iso.as_str());
        if is_due {
            let (interval_days, reps) = state.map_or((0, 0), |st| (st.interval_days, st.reps));
            due_cards.push(FlashcardItem {
                id: card.id,
                deck: card.deck,
                front: card.front,
                back: card.back,
                page_id: card.page_id,
                interval_days,
                reps,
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
/// `brulion_fsrsfit::next` and the vault's configured FSRS weights, persisting updated card state
/// into `vault.store()`.
pub fn review_flashcard(
    vault: &mut Vault,
    index: &VaultIndex,
    params: &FlashcardReviewParams,
    today: Date,
) -> Result<FlashcardReviewResult, RpcError> {
    if !(1..=4).contains(&params.rating) {
        return Err(RpcError::invalid_params(format!(
            "Flashcard rating must be between 1 and 4, got {}",
            params.rating
        )));
    }

    let extracted = extract_vault_flashcards(vault, index);
    if !extracted.iter().any(|c| c.id == params.card_id) {
        return Err(RpcError::not_found(format!(
            "Flashcard not found: {}",
            params.card_id
        )));
    }

    let today_iso = iso_date(today);
    let prev = load_card_state(vault, &params.card_id);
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

    let remaining = extracted
        .iter()
        .filter(|card| {
            load_card_state(vault, &card.id)
                .is_none_or(|st| st.due_date.as_str() <= today_iso.as_str())
        })
        .count();

    Ok(FlashcardReviewResult {
        card_id: params.card_id.clone(),
        next_interval_days,
        remaining,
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

fn extract_vault_flashcards(vault: &mut Vault, index: &VaultIndex) -> Vec<ExtractedCard> {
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
        let is_flashcard_note = note_tags.iter().any(|t| is_flashcard_tag(t));
        let deck = derive_deck_name(note_tags, &page_title);

        let pairs = extract_cards_from_markdown(&content, is_flashcard_note);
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

fn extract_cards_from_markdown(content: &str, is_flashcard_note: bool) -> Vec<(String, String)> {
    let lines: Vec<&str> = content.lines().collect();
    let mut cards = Vec::new();
    let mut i = skip_frontmatter(&lines);
    let mut in_fence = false;
    let mut in_leading_props = true;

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
                let front = clean_card_side(strip_bullet_prefix(trimmed));
                let back = clean_card_side(&answer_lines.join("\n"));
                if !front.is_empty() && !back.is_empty() {
                    cards.push((front, back));
                }
                i = j;
                continue;
            }
        }

        let without_comment = strip_sr_comment(trimmed);
        let line_has_fc_tag = has_flashcard_inline_tag(without_comment);
        let content_line = strip_bullet_prefix(without_comment).trim();

        // 2. Cloze cards: `{{c1::answer}}` / `{{cloze answer}}` (via `brulion_markdown`) run
        //    before `::` splitting so `{{c1::Lima}}` is not split on its inner `::`.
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
                let front = clean_card_side(&prompt);
                let back = clean_card_side(answer);
                if !front.is_empty() && !back.is_empty() {
                    cards.push((front, back));
                }
            }
            i += 1;
            continue;
        }

        // 3. Single-line `Q ::: A` (bidirectional) or `Q :: A` (basic).
        if let Some((q, a, reversed)) =
            split_inline_flashcard(content_line, is_flashcard_note || line_has_fc_tag)
        {
            let front = clean_card_side(q);
            let back = clean_card_side(a);
            if !front.is_empty() && !back.is_empty() {
                cards.push((front.clone(), back.clone()));
                if reversed {
                    cards.push((back, front));
                }
            }
            i += 1;
            continue;
        }

        // 4. Multi-line `?` card in `#fiszki` / `#flashcards` notes.
        if (is_flashcard_note || line_has_fc_tag)
            && !content_line.starts_with('#')
            && content_line != "?"
            && lines.get(i + 1).is_some_and(|next| next.trim() == "?")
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
                            || split_inline_flashcard(strip_bullet_prefix(ans), true).is_some()))
                {
                    break;
                }
                answer_lines.push(strip_sr_comment(ans).trim().to_string());
                j += 1;
            }
            let front = clean_card_side(content_line);
            let back = clean_card_side(&answer_lines.join("\n"));
            if !front.is_empty() && !back.is_empty() {
                cards.push((front, back));
                i = j;
                continue;
            }
        }

        // 5. Highlight cloze `==answer==` inside `#fiszki` / `#flashcards` notes.
        if (is_flashcard_note || line_has_fc_tag)
            && let Some((front, back)) = extract_highlight_cloze(content_line)
        {
            cards.push((front, back));
        }

        i += 1;
    }

    cards
}

fn split_inline_flashcard(line: &str, allow_tight: bool) -> Option<(&str, &str, bool)> {
    if let Some((q, a)) = line.split_once(" ::: ") {
        return Some((q, a, true));
    }
    if allow_tight && let Some((q, a)) = line.split_once(":::") {
        return Some((q, a, true));
    }
    if let Some((q, a)) = line.split_once(" :: ") {
        return Some((q, a, false));
    }
    if allow_tight
        && let Some((q, a)) = line.split_once("::")
        && !is_reserved_property_key(q.trim())
    {
        return Some((q, a, false));
    }
    None
}

fn extract_highlight_cloze(line: &str) -> Option<(String, String)> {
    let start = line.find("==")?;
    let rest = &line[start + 2..];
    let rel_end = rest.find("==")?;
    let answer = rest[..rel_end].trim();
    if answer.is_empty() {
        return None;
    }
    let mut prompt = String::with_capacity(line.len());
    prompt.push_str(&line[..start]);
    prompt.push_str("[...]");
    prompt.push_str(&rest[rel_end + 2..]);
    let front = clean_card_side(&prompt);
    let back = clean_card_side(answer);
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

fn is_flashcard_tag(tag: &str) -> bool {
    let lower = tag.trim_start_matches('#').to_ascii_lowercase();
    lower == "fiszki"
        || lower == "flashcards"
        || lower == "card"
        || lower.starts_with("fiszki/")
        || lower.starts_with("flashcards/")
}

fn has_flashcard_inline_tag(line: &str) -> bool {
    line.split_whitespace()
        .any(|tok| tok.starts_with('#') && is_flashcard_tag(tok))
}

fn has_standalone_tag(line: &str, wanted: &str) -> bool {
    line.split_whitespace().any(|tok| {
        tok.strip_prefix('#')
            .is_some_and(|t| t.eq_ignore_ascii_case(wanted))
    })
}

fn derive_deck_name(note_tags: &[String], page_title: &str) -> String {
    for tag in note_tags {
        let clean = tag.trim_start_matches('#');
        if let Some(sub) = strip_prefix_ignore_ascii_case(clean, "fiszki/")
            .or_else(|| strip_prefix_ignore_ascii_case(clean, "flashcards/"))
            && !sub.is_empty()
        {
            return sub.to_string();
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

fn clean_card_side(raw: &str) -> String {
    let without_sr = strip_sr_comment(raw);
    let mut cleaned_lines = Vec::new();
    for line in without_sr.lines() {
        let kept: Vec<&str> = line
            .split_whitespace()
            .filter(|tok| !(tok.starts_with('#') && is_flashcard_tag(tok)))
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
    completed_dates: BTreeSet<String>,
}

const fn default_target_per_week() -> u32 {
    7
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

/// Toggle one habit completion for `params.date` (or `today` when omitted) and persist the
/// updated habit store cleanly into `<vault>/.brulion/habits.json` over `VaultFs`.
pub fn toggle_habit(
    fs: &dyn VaultFs,
    vault: &mut Vault,
    index: &VaultIndex,
    params: &HabitsToggleParams,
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

    if !habit.completed_dates.remove(&target_iso) {
        habit.completed_dates.insert(target_iso);
    }
    let projected = project_habit_entry(habit, today);
    save_habits_store(fs, vault.root_path(), &store)?;

    Ok(HabitsToggleResult { habit: projected })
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
    for j in index.journals().iter() {
        let date_str = iso_date(j.date);
        let Some(note) = index.note(&j.path) else {
            continue;
        };
        for block in &note.blocks {
            let Some(task) = &block.task else {
                continue;
            };
            if task.status != TaskStatus::Done {
                continue;
            }
            let has_habit_tag = block
                .tags
                .iter()
                .any(|t| t.eq_ignore_ascii_case("nawyk") || t.eq_ignore_ascii_case("habit"));
            if !has_habit_tag {
                continue;
            }
            let name_key = fold_key(&strip_habit_tags(&task.text));
            if !name_key.is_empty() {
                journal_checks
                    .entry(name_key)
                    .or_default()
                    .insert(date_str.clone());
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
                    out.push(StoredHabit {
                        id: format!("hab-{}", fnv1a64_hex(key.as_bytes())),
                        name,
                        target_per_week: parse_target_per_week(schedule),
                        completed_dates,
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

fn parse_target_per_week(schedule: &str) -> u32 {
    let folded = fold_key(schedule);
    if folded.is_empty()
        || folded.contains("codziennie")
        || folded.contains("every day")
        || folded.contains("daily")
        || folded.contains("taglich")
    {
        return 7;
    }

    if folded.contains("tygodn") || folded.contains("week") || folded.contains("woche") {
        for tok in folded.split(|c: char| !c.is_ascii_digit()) {
            if let Ok(n) = tok.parse::<u32>()
                && n > 0
            {
                return n.clamp(1, 7);
            }
        }
    }

    let weekdays = [
        "pn", "pon", "wt", "sr", "czw", "pt", "sob", "nd", "mon", "tue", "wed", "thu", "fri",
        "sat", "sun", "mo", "di", "mi", "do", "fr", "sa", "so",
    ];
    let day_hits: u32 = folded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| weekdays.contains(tok))
        .count()
        .try_into()
        .unwrap_or(7);
    if day_hits > 0 {
        return day_hits.clamp(1, 7);
    }

    7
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

fn project_habit_entry(habit: &StoredHabit, today: Date) -> HabitEntry {
    let mut last14_days = Vec::with_capacity(14);
    for days_ago in (0..14_i64).rev() {
        let day = add_days(today, -days_ago).unwrap_or(today);
        last14_days.push(habit.completed_dates.contains(&iso_date(day)));
    }
    let completed_today = last14_days.last().copied().unwrap_or(false);

    let mut cursor = if completed_today {
        Some(today)
    } else {
        add_days(today, -1)
    };
    let mut streak = 0u32;
    while let Some(day) = cursor {
        if !habit.completed_dates.contains(&iso_date(day)) {
            break;
        }
        streak = streak.saturating_add(1);
        cursor = add_days(day, -1);
    }

    HabitEntry {
        id: habit.id.clone(),
        name: habit.name.clone(),
        target_per_week: habit.target_per_week.clamp(1, 7),
        streak,
        completed_today,
        last14_days,
    }
}
