//! Gym workout log, plans, progress, volume, body weight, and exercise catalog RPC payloads.

use serde::{Deserialize, Serialize};

// ---- Gym (Workout Log, Plans, Progress, Volume, Body Weight & Catalog) --------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum GymUnit {
    #[default]
    Kg,
    Lb,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymSetDto {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reps: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpe: Option<f64>,
    #[serde(default)]
    pub bodyweight: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub distance_km: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseEntryDto {
    pub id: String,
    pub name: String,
    pub page_id: String,
    pub line: usize,
    pub done: bool,
    /// Whether the line names it with a `[[link]]` (kept in the shell, not sent).
    #[serde(skip)]
    pub linked: bool,
    pub raw_summary: String,
    pub sets: Vec<GymSetDto>,
    pub volume: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub est_1rm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_weight: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reps: Option<u32>,
    #[serde(default)]
    pub muscles: Vec<String>,
    /// The bundled catalog exercise this one is (by name or alias), when it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    /// The catalog's free-exercise-db frames (start, end) as `https://` addresses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
    /// Photos, videos and links of the exercise's note (`video::` / `media::`, embeds).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<GymMediaDto>,
}

/// What a Gym exercise's media item is: a photo, a video, or an `https://` link opened in the
/// browser (a video site's page).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum GymMediaKind {
    Image,
    Video,
    Link,
}

/// A photo, video or link of an exercise note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymMediaDto {
    pub kind: GymMediaKind,
    /// A notebook-relative attachment path (`remote == false`) or an `https://` address.
    pub src: String,
    pub remote: bool,
    /// A notebook file the note names that the notebook does not have.
    pub missing: bool,
    /// The file's name, or the address's host.
    pub label: String,
}

/// An exercise note with media: its title, aliases and the catalog exercise it names, so the
/// view finds it for any exercise of that name (`gym.summary`'s `exerciseMedia`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseMediaDto {
    pub name: String,
    pub page_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    pub media: Vec<GymMediaDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymWorkoutDto {
    pub date: String,
    pub page_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_name: Option<String>,
    pub rest_seconds: u32,
    pub exercises: Vec<GymExerciseEntryDto>,
    pub total_sets: usize,
    pub total_volume: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymPlanExerciseDto {
    pub name: String,
    pub target_sets: u32,
    pub target_reps: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_weight: Option<f64>,
    pub progression_step: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_duration_sec: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_distance_km: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sets: Vec<GymSetDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sets_summary: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymPlanDto {
    pub page_id: String,
    pub title: String,
    pub rest_seconds: u32,
    pub exercises: Vec<GymPlanExerciseDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymProgressPointDto {
    pub date: String,
    pub top_weight: f64,
    pub est_1rm: f64,
    pub volume: f64,
    pub sets: usize,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseProgressDto {
    pub name: String,
    pub pr_weight: f64,
    pub pr_1rm: f64,
    pub sessions: usize,
    pub last_date: String,
    pub history: Vec<GymProgressPointDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymMuscleWeekDto {
    pub week_label: String,
    pub sets: f64,
    pub volume: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymVolumeRowDto {
    pub muscle: String,
    pub this_week_sets: f64,
    pub this_week_volume: f64,
    pub avg_weekly_sets: f64,
    pub avg_weekly_volume: f64,
    pub weeks: Vec<GymMuscleWeekDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymWeighInDto {
    pub date: String,
    pub weight: f64,
    pub trend: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_fat_pct: Option<f64>,
    #[serde(default)]
    pub note: String,
    pub page_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymCatalogExerciseDto {
    pub id: String,
    pub name: String,
    pub primary_muscles: Vec<String>,
    pub secondary_muscles: Vec<String>,
    pub equipment: String,
    pub category: String,
    pub level: String,
    pub instructions: Vec<String>,
    /// The catalog's free-exercise-db frames (start, end) as `https://` addresses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
    /// Photos, videos and links of the exercise's note.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<GymMediaDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymSummaryParams {
    #[serde(default)]
    pub unit: Option<GymUnit>,
    #[serde(default)]
    pub weeks: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymSummaryResult {
    pub today: String,
    pub unit: GymUnit,
    /// The gym's rest time between sets (the extension's `rest` setting): what a workout or a
    /// plan without a `rest::` of its own rests.
    pub rest_seconds: u32,
    pub today_workouts: Vec<GymWorkoutDto>,
    pub recent_workouts: Vec<GymWorkoutDto>,
    pub plans: Vec<GymPlanDto>,
    pub progress: Vec<GymExerciseProgressDto>,
    pub volume: Vec<GymVolumeRowDto>,
    pub weigh_ins: Vec<GymWeighInDto>,
    pub catalog: Vec<GymCatalogExerciseDto>,
    /// Every exercise note with media, for exercises of the full catalog the view loads itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exercise_media: Vec<GymExerciseMediaDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymLogSetParams {
    pub exercise: String,
    #[serde(default)]
    pub weight: Option<f64>,
    #[serde(default)]
    pub reps: Option<u32>,
    #[serde(default)]
    pub sets_count: Option<u32>,
    #[serde(default)]
    pub rpe: Option<f64>,
    #[serde(default)]
    pub bodyweight: bool,
    #[serde(default)]
    pub duration_sec: Option<u32>,
    #[serde(default)]
    pub distance_km: Option<f64>,
    #[serde(default)]
    pub unit: Option<GymUnit>,
    #[serde(default)]
    pub done: Option<bool>,
    #[serde(default)]
    pub workout_title: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymStartPlanParams {
    pub plan_page_id: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub unit: Option<GymUnit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymToggleExerciseParams {
    pub page_id: String,
    pub line: usize,
    #[serde(default)]
    pub done: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymLogWeightParams {
    pub weight: f64,
    #[serde(default)]
    pub unit: Option<GymUnit>,
    #[serde(default)]
    pub body_fat_pct: Option<f64>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymMutationResult {
    pub ok: bool,
    pub page_id: String,
    pub summary: GymSummaryResult,
    /// `gym.logSet`: the rest between sets, in seconds, of the workout the set went into; none
    /// when it is not one of today's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_seconds: Option<u32>,
}

/// `gym.exercises`: a search of the full bundled exercise catalog (`exercises.json`, 879
/// exercises, with their instructions and free-exercise-db frames). Needs no open notebook.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExercisesParams {
    /// Words every one of which an exercise's id, Polish or English name, alias, muscles,
    /// equipment or category contains (any case, any diacritics); exact and prefix name matches
    /// first.
    #[serde(default)]
    pub query: Option<String>,
    /// Primary muscle groups, any of which an exercise works (an id such as `chest`, or a Polish
    /// or English label or synonym such as `klatka piersiowa`).
    #[serde(default)]
    pub muscles: Vec<String>,
    /// One muscle group an exercise works as a primary or a secondary muscle.
    #[serde(default)]
    pub muscle_group: Option<String>,
    /// Equipment ids (`barbell`, `kettlebell`, `body-only`), any of which an exercise uses.
    #[serde(default)]
    pub equipment: Vec<String>,
    /// `pl`, `en` or `de` (German labels fall back to English); the shell's language when absent.
    #[serde(default)]
    pub locale: Option<String>,
    /// At most this many items (1–1000, default 40); `total` counts them all.
    #[serde(default)]
    pub limit: Option<usize>,
}

/// One value of a catalog filter (a muscle group, a piece of equipment): its id, its label in the
/// result's language and how many exercises have it (as a primary muscle).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseFacetDto {
    pub id: String,
    pub label: String,
    pub count: usize,
}

/// One exercise of the bundled catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExerciseItemDto {
    pub id: String,
    /// The name in the result's language.
    pub name: String,
    pub name_pl: String,
    pub name_en: String,
    pub aliases: Vec<String>,
    pub primary_muscles: Vec<String>,
    pub primary_muscle_labels: Vec<String>,
    pub secondary_muscles: Vec<String>,
    pub secondary_muscle_labels: Vec<String>,
    pub equipment: String,
    pub equipment_label: String,
    pub category: String,
    pub category_label: String,
    pub level: String,
    pub level_label: String,
    /// The steps in the result's language (Polish, else English).
    pub instructions: Vec<String>,
    /// The free-exercise-db frames (start, end) as `https://` addresses.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct GymExercisesResult {
    /// How many exercises match (all of them, not only the items returned).
    pub total: usize,
    /// The language of names, labels and instructions: `pl`, `en` or `de`.
    pub locale: String,
    /// Every muscle group of the catalog, by label.
    pub muscles: Vec<GymExerciseFacetDto>,
    /// Every piece of equipment of the catalog, by label.
    #[serde(default)]
    pub equipment: Vec<GymExerciseFacetDto>,
    pub items: Vec<GymExerciseItemDto>,
}
