//! Flashcards (FSRS settings, occlusion, stats, fitting) and habits RPC payloads.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::settings::default_true;

// ---- Phase 9 M3 & M4: Flashcards, Habits, Canvas, Conflicts, Replace, Attachments, Lock & Notifications ----

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardDeckSummary {
    pub id: String,
    pub name: String,
    pub depth: usize,
    pub total_count: usize,
    pub due_count: usize,
    pub new_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardItem {
    pub id: String,
    pub deck: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decks: Vec<String>,
    pub front: String,
    pub back: String,
    pub page_id: String,
    pub interval_days: u32,
    pub reps: u32,
    #[serde(default)]
    pub interval_previews: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// A picture occlusion card's picture and masks (`docs/SYNTAX.md` §15 "Picture occlusion
    /// cards"); `None` for every other card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occlusion: Option<FlashcardOcclusion>,
}

/// One mask of a picture occlusion card: its group (a card each), its rectangle in hundredths of a
/// per cent of the picture's width and height (`0..=10000`), its label (the answer) and hint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardOcclusionMask {
    pub group: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub hint: String,
}

/// The picture of a picture occlusion card: the picture's link as written, the 0-based line it is
/// on, the group this card asks, every mask of the picture and the caption above it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardOcclusion {
    pub image: String,
    pub image_line: usize,
    pub group: u32,
    pub masks: Vec<FlashcardOcclusionMask>,
    /// The paragraph's other lines (Markdown), shown above the picture.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
}

/// A picture alone on its line in a deck note, which masks can be drawn over (with the masks it
/// has).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardOcclusionImage {
    pub page_id: String,
    pub image: String,
    pub image_line: usize,
    pub masks: Vec<FlashcardOcclusionMask>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsDueResult {
    pub due_count: usize,
    pub reviewed_today: usize,
    pub cards: Vec<FlashcardItem>,
    #[serde(default)]
    pub decks: Vec<FlashcardDeckSummary>,
    /// The pictures of the deck notes masks can be drawn over (the picture occlusion editor).
    #[serde(default)]
    pub occlusion_images: Vec<FlashcardOcclusionImage>,
}

/// `flashcards.saveOcclusion`: the masks of the picture on line `image_line` of a note, written
/// back into its Markdown (`image` must still be the picture there).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsSaveOcclusionParams {
    pub page_id: String,
    pub image: String,
    pub image_line: usize,
    pub masks: Vec<FlashcardOcclusionMask>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsSaveOcclusionResult {
    pub page_id: String,
    pub image_line: usize,
    /// The masks written.
    pub masks: usize,
    /// Whether the note changed.
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardReviewParams {
    pub card_id: String,
    pub rating: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardReviewResult {
    pub card_id: String,
    pub next_interval_days: u32,
    pub remaining: usize,
    /// Opaque serialized undo steps returned by `fiszki.wasm` (passed back to `flashcards.undo`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undo_steps: Vec<serde_json::Value>,
}

/// `flashcards.undo`: reverses the serialized undo steps returned by `flashcards.review`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsUndoParams {
    pub steps: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsUndoResult {
    pub undone: bool,
    pub steps_undone: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardDayStats {
    pub date: String,
    pub again: usize,
    pub hard: usize,
    pub good: usize,
    pub easy: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardForecastDay {
    pub date: String,
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsStatsResult {
    pub total_cards: usize,
    pub due_count: usize,
    pub new_count: usize,
    pub learning_count: usize,
    pub review_count: usize,
    pub reviewed_today: usize,
    pub retention_30d_pct: f64,
    pub total_reviews_30d: usize,
    pub streak_days: u32,
    pub daily_reviews: Vec<FlashcardDayStats>,
    pub forecast_7d: Vec<FlashcardForecastDay>,
    pub using_custom_weights: bool,
    pub logged_reviews: usize,
    pub min_reviews_for_fit: usize,
}

fn default_base_ease() -> i32 {
    250
}

fn default_easy_bonus() -> f64 {
    1.3
}

fn default_lapses_interval_change() -> f64 {
    0.5
}

fn default_max_note_interval() -> i32 {
    36525
}

fn default_new_per_day() -> i32 {
    20
}

fn default_desired_retention() -> i32 {
    90
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsSettingsDto {
    #[serde(default = "default_new_per_day")]
    pub new_per_day: i32,
    #[serde(default = "default_desired_retention")]
    pub desired_retention: i32,
    pub tags: Vec<String>,
    pub single_line_separator: String,
    pub single_line_reversed_separator: String,
    pub multiline_separator: String,
    pub multiline_reversed_separator: String,
    #[serde(default)]
    pub multiline_end_marker: String,
    pub cloze_highlights: bool,
    pub cloze_bold: bool,
    pub cloze_curly: bool,
    pub folders_as_decks: bool,
    pub type_answer: bool,
    #[serde(default)]
    pub open_random_note: bool,
    #[serde(default)]
    pub review_tags: Vec<String>,
    #[serde(default)]
    pub tags_to_ignore: Vec<String>,
    #[serde(default)]
    pub note_tags_to_ignore: Vec<String>,
    #[serde(default)]
    pub folders_to_ignore: Vec<String>,
    #[serde(default)]
    pub cloze_patterns: Vec<String>,
    #[serde(default = "default_base_ease")]
    pub base_ease: i32,
    #[serde(default = "default_easy_bonus")]
    pub easy_bonus: f64,
    #[serde(default = "default_lapses_interval_change")]
    pub lapses_interval_change: f64,
    #[serde(default = "default_max_note_interval")]
    pub max_note_interval: i32,
    #[serde(default = "default_true")]
    pub load_balance: bool,
    pub using_custom_weights: bool,
    pub fsrs_weights: Vec<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsSaveSettingsParams {
    #[serde(default)]
    pub new_per_day: Option<i32>,
    #[serde(default)]
    pub desired_retention: Option<i32>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub single_line_separator: Option<String>,
    #[serde(default)]
    pub single_line_reversed_separator: Option<String>,
    #[serde(default)]
    pub multiline_separator: Option<String>,
    #[serde(default)]
    pub multiline_reversed_separator: Option<String>,
    #[serde(default)]
    pub multiline_end_marker: Option<String>,
    #[serde(default)]
    pub cloze_highlights: Option<bool>,
    #[serde(default)]
    pub cloze_bold: Option<bool>,
    #[serde(default)]
    pub cloze_curly: Option<bool>,
    #[serde(default)]
    pub folders_as_decks: Option<bool>,
    #[serde(default)]
    pub type_answer: Option<bool>,
    #[serde(default)]
    pub open_random_note: Option<bool>,
    #[serde(default)]
    pub review_tags: Option<Vec<String>>,
    #[serde(default)]
    pub tags_to_ignore: Option<Vec<String>>,
    #[serde(default)]
    pub note_tags_to_ignore: Option<Vec<String>>,
    #[serde(default)]
    pub folders_to_ignore: Option<Vec<String>>,
    #[serde(default)]
    pub cloze_patterns: Option<Vec<String>>,
    #[serde(default)]
    pub base_ease: Option<i32>,
    #[serde(default)]
    pub easy_bonus: Option<f64>,
    #[serde(default)]
    pub lapses_interval_change: Option<f64>,
    #[serde(default)]
    pub max_note_interval: Option<i32>,
    #[serde(default)]
    pub load_balance: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsFitParams {
    #[serde(default)]
    pub from_defaults: bool,
    #[serde(default)]
    pub reset_to_defaults: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct FlashcardsFitResult {
    pub fitted: bool,
    pub saved: bool,
    pub reset: bool,
    pub cards: usize,
    pub reviews: usize,
    pub needed: usize,
    pub loss_before: f64,
    pub loss_after: f64,
    pub improvement_pct: f64,
    pub weights: Vec<f64>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum HabitScheduleKind {
    #[default]
    Daily,
    EveryNDays,
    TimesPerWeek,
    Weekdays,
    MonthDay,
    TimesPerPeriod,
    Invalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum HabitSchedulePeriod {
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum HabitStreakUnit {
    #[default]
    Days,
    Times,
    Weeks,
    Months,
    Years,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum HabitKind {
    #[default]
    Boolean,
    Numeric,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum HabitLogState {
    Done,
    Skipped,
    Clear,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitEntry {
    pub id: String,
    /// The name it is shown with: without the tags and links of its definition, unless they tell it
    /// apart from another habit. Calls go by `id`.
    pub name: String,
    pub target_per_week: u32,
    pub streak: u32,
    pub completed_today: bool,
    #[serde(rename = "last14Days")]
    pub last14_days: Vec<bool>,
    #[serde(default)]
    pub schedule_kind: HabitScheduleKind,
    #[serde(default)]
    pub weekdays: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_interval: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_day: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_period: Option<HabitSchedulePeriod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_times: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_raw: Option<String>,
    #[serde(default)]
    pub kind: HabitKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub today_value: Option<f64>,
    #[serde(default)]
    pub best_streak: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streak_unit: Option<HabitStreakUnit>,
    /// Legacy-named overall completion rate (0–100) since the habit's start (up to 3660 days);
    /// `0` when no due day or period lies in the window (see `completion_rate` for the nullable
    /// form).
    #[serde(default)]
    pub completion_rate_30d: u32,
    /// Overall completion rate (0–100) since the habit's start (up to 3660 days), or `None` when
    /// no due day or period lies in the window (or the schedule is invalid).
    #[serde(default)]
    pub completion_rate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_dates: Option<Vec<String>>,
    #[serde(default)]
    pub completed_dates: Vec<String>,
    #[serde(default)]
    pub skipped_dates: Vec<String>,
    #[serde(default)]
    pub values_by_date: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsSummaryResult {
    pub today: String,
    pub habits: Vec<HabitEntry>,
    /// Why `.brulion/habits.json` could not be read, in the user's words; `habits` is empty then
    /// and every change is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsToggleParams {
    pub habit_id: String,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsToggleResult {
    pub habit: HabitEntry,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsCreateParams {
    pub name: String,
    #[serde(default)]
    pub schedule_kind: HabitScheduleKind,
    #[serde(default)]
    pub target_per_week: Option<u32>,
    #[serde(default)]
    pub weekdays: Vec<u8>,
    #[serde(default)]
    pub kind: HabitKind,
    #[serde(default)]
    pub target_value: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub write_to_markdown: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsUpdateParams {
    pub habit_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub schedule_kind: Option<HabitScheduleKind>,
    #[serde(default)]
    pub target_per_week: Option<u32>,
    #[serde(default)]
    pub weekdays: Option<Vec<u8>>,
    #[serde(default)]
    pub kind: Option<HabitKind>,
    #[serde(default)]
    pub target_value: Option<f64>,
    #[serde(default)]
    pub unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsDeleteParams {
    pub habit_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsDeleteResult {
    pub deleted: bool,
    pub habit_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct HabitsLogParams {
    pub habit_id: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub state: Option<HabitLogState>,
    #[serde(default)]
    pub value: Option<f64>,
}
