//! `gym.exercises`: a search of the full bundled exercise catalog — the 879 exercises of
//! `brulion-extensions/builtin/exercises.json` (Brulion's own and free-exercise-db's, Unlicense),
//! their English (`exercise-instructions.json`) and Polish (`exercise-instructions-pl.json`)
//! instructions and their free-exercise-db frames (docs/SYNTAX.md §5 "Gym").
//!
//! Pure and offline: the same answer in the Tauri apps and the browser WASM build, with no
//! notebook open. Queries and filters ignore case and diacritics (`brulion_text::fold_key`), so
//! `wyciskanie lezac` finds "Wyciskanie sztangi leżąc".

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use brulion_extensions::builtin::builtin_extension;
use brulion_text::fold_key;
use serde::Deserialize;

use crate::gym_media::picture_urls;
use crate::protocol::{
    GymExerciseFacetDto, GymExerciseItemDto, GymExercisesParams, GymExercisesResult, UiLanguage,
};

/// Items returned when the caller names no limit.
pub const DEFAULT_EXERCISES_LIMIT: usize = 40;
/// The most items one call returns (more than the whole catalog).
pub const MAX_EXERCISES_LIMIT: usize = 1000;

#[derive(Debug, Clone, Default, Deserialize)]
struct RawLabel {
    #[serde(default)]
    pl: String,
    #[serde(default)]
    en: String,
    #[serde(default)]
    names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawExercise {
    #[serde(default)]
    id: String,
    #[serde(default)]
    pl: String,
    #[serde(default)]
    en: String,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    primary: Vec<String>,
    #[serde(default)]
    secondary: Vec<String>,
    #[serde(default)]
    equipment: Option<String>,
    #[serde(default)]
    category: String,
    #[serde(default)]
    level: String,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    pictures: usize,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct RawSource {
    #[serde(default)]
    pictures: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
struct RawCatalog {
    #[serde(default)]
    source: RawSource,
    #[serde(default)]
    muscles: BTreeMap<String, RawLabel>,
    #[serde(default)]
    equipment: BTreeMap<String, RawLabel>,
    #[serde(default)]
    categories: BTreeMap<String, RawLabel>,
    #[serde(default)]
    levels: BTreeMap<String, RawLabel>,
    #[serde(default)]
    exercises: Vec<RawExercise>,
}

type Instructions = HashMap<String, Vec<String>>;

/// One exercise with the folded keys a search compares.
#[derive(Debug)]
struct Indexed {
    entry: RawExercise,
    id: String,
    pl: String,
    en: String,
    aliases: Vec<String>,
    /// Muscles, equipment and category: ids, labels and synonyms.
    extra: String,
}

impl Indexed {
    fn names_contain(&self, needle: &str) -> bool {
        self.id.contains(needle)
            || self.pl.contains(needle)
            || self.en.contains(needle)
            || self.aliases.iter().any(|a| a.contains(needle))
    }

    /// 0 exact, 1 prefix, 2 every word in a name, 3 every word anywhere; `None` no match.
    fn rank(&self, words: &[String], phrase: &str) -> Option<u8> {
        if words.is_empty() {
            return Some(3);
        }
        if self.id == phrase
            || self.pl == phrase
            || self.en == phrase
            || self.aliases.iter().any(|a| a == phrase)
        {
            return Some(0);
        }
        if self.pl.starts_with(phrase)
            || self.en.starts_with(phrase)
            || self.aliases.iter().any(|a| a.starts_with(phrase))
        {
            return Some(1);
        }
        if words.iter().all(|w| self.names_contain(w)) {
            return Some(2);
        }
        if words
            .iter()
            .all(|w| self.names_contain(w) || self.extra.contains(w.as_str()))
        {
            return Some(3);
        }
        None
    }
}

/// The parsed, indexed bundled catalog.
#[derive(Debug, Default)]
struct Catalog {
    pictures_base: String,
    muscles: BTreeMap<String, RawLabel>,
    equipment: BTreeMap<String, RawLabel>,
    categories: BTreeMap<String, RawLabel>,
    levels: BTreeMap<String, RawLabel>,
    muscle_counts: HashMap<String, usize>,
    equipment_counts: HashMap<String, usize>,
    exercises: Vec<Indexed>,
    instructions_en: Instructions,
    instructions_pl: Instructions,
}

impl Catalog {
    /// The bundled catalog's, inflated and parsed once, when first asked for.
    fn bundled() -> &'static Catalog {
        static CATALOG: OnceLock<Catalog> = OnceLock::new();
        CATALOG.get_or_init(|| {
            let gym = builtin_extension("silownia");
            let text = |key: &str| {
                gym.data
                    .get(key)
                    .and_then(|d| d.embedded_text())
                    .unwrap_or_default()
            };
            Catalog::from_json(
                &text("exercises"),
                &text("instructions"),
                &text("instructions-pl"),
            )
        })
    }

    /// Parses the three files; malformed text gives an empty part.
    fn from_json(exercises: &str, instructions_en: &str, instructions_pl: &str) -> Catalog {
        let raw: RawCatalog = serde_json::from_str(exercises).unwrap_or_default();
        let mut muscle_counts: HashMap<String, usize> = HashMap::new();
        let mut equipment_counts: HashMap<String, usize> = HashMap::new();
        let mut indexed = Vec::with_capacity(raw.exercises.len());
        for entry in raw.exercises {
            if entry.id.trim().is_empty() {
                continue;
            }
            for m in &entry.primary {
                *muscle_counts.entry(m.clone()).or_insert(0) += 1;
            }
            if let Some(eq) = entry.equipment.as_deref() {
                *equipment_counts.entry(eq.to_string()).or_insert(0) += 1;
            }
            let mut extra: Vec<&str> = Vec::new();
            for m in entry.primary.iter().chain(&entry.secondary) {
                extra.push(m);
                if let Some(label) = raw.muscles.get(m) {
                    extra.extend([label.pl.as_str(), label.en.as_str()]);
                    extra.extend(label.names.iter().map(String::as_str));
                }
            }
            if let Some(eq) = entry.equipment.as_deref() {
                extra.push(eq);
                if let Some(label) = raw.equipment.get(eq) {
                    extra.extend([label.pl.as_str(), label.en.as_str()]);
                }
            }
            if !entry.category.is_empty() {
                extra.push(&entry.category);
                if let Some(label) = raw.categories.get(&entry.category) {
                    extra.extend([label.pl.as_str(), label.en.as_str()]);
                }
            }
            let extra = fold_key(&extra.join(" "));
            indexed.push(Indexed {
                id: fold_key(&entry.id),
                pl: fold_key(&entry.pl),
                en: fold_key(&entry.en),
                aliases: entry.aliases.iter().map(|a| fold_key(a)).collect(),
                extra,
                entry,
            });
        }
        Catalog {
            pictures_base: raw.source.pictures,
            muscles: raw.muscles,
            equipment: raw.equipment,
            categories: raw.categories,
            levels: raw.levels,
            muscle_counts,
            equipment_counts,
            exercises: indexed,
            instructions_en: serde_json::from_str(instructions_en).unwrap_or_default(),
            instructions_pl: serde_json::from_str(instructions_pl).unwrap_or_default(),
        }
    }
}

/// `pl`, `en` or `de` of a caller's locale (`pl-PL`, `EN`); the shell's language otherwise.
fn locale_of(raw: Option<&str>, fallback: UiLanguage) -> &'static str {
    let lower = raw
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if lower.starts_with("pl") {
        "pl"
    } else if lower.starts_with("en") {
        "en"
    } else if lower.starts_with("de") {
        "de"
    } else {
        match fallback {
            UiLanguage::Pl => "pl",
            UiLanguage::En => "en",
            UiLanguage::De => "de",
        }
    }
}

/// A table's label of `key` (Polish for `pl`, English otherwise), else the key itself.
fn label(table: &BTreeMap<String, RawLabel>, key: &str, polish: bool) -> String {
    match table.get(key) {
        Some(l) if polish && !l.pl.is_empty() => l.pl.clone(),
        Some(l) if !l.en.is_empty() => l.en.clone(),
        _ => key.to_string(),
    }
}

/// The id of a table's entry named `raw` (its id, Polish or English label or a synonym, any case
/// and diacritics); an unknown name stays as its folded self, which no exercise has.
fn resolve(table: &BTreeMap<String, RawLabel>, raw: &str) -> Option<String> {
    let folded = fold_key(raw.trim());
    if folded.is_empty() {
        return None;
    }
    let found = table.iter().find(|(id, l)| {
        fold_key(id) == folded
            || fold_key(&l.pl) == folded
            || fold_key(&l.en) == folded
            || l.names.iter().any(|n| fold_key(n) == folded)
    });
    Some(found.map_or(folded, |(id, _)| id.clone()))
}

fn resolve_all(table: &BTreeMap<String, RawLabel>, raw: &[String]) -> Vec<String> {
    raw.iter().filter_map(|r| resolve(table, r)).collect()
}

fn facets(
    table: &BTreeMap<String, RawLabel>,
    counts: &HashMap<String, usize>,
    polish: bool,
) -> Vec<GymExerciseFacetDto> {
    let mut out: Vec<GymExerciseFacetDto> = table
        .keys()
        .map(|id| GymExerciseFacetDto {
            id: id.clone(),
            label: label(table, id, polish),
            count: counts.get(id).copied().unwrap_or(0),
        })
        .collect();
    out.sort_by_cached_key(|f| (fold_key(&f.label), f.id.clone()));
    out
}

/// `gym.exercises`: the exercises of the bundled catalog matching `params`, best first.
pub fn search_gym_exercises(
    params: &GymExercisesParams,
    language: UiLanguage,
) -> GymExercisesResult {
    search_catalog(Catalog::bundled(), params, language)
}

fn search_catalog(
    catalog: &Catalog,
    params: &GymExercisesParams,
    language: UiLanguage,
) -> GymExercisesResult {
    let locale = locale_of(params.locale.as_deref(), language);
    let polish = locale == "pl";
    let limit = params
        .limit
        .unwrap_or(DEFAULT_EXERCISES_LIMIT)
        .clamp(1, MAX_EXERCISES_LIMIT);

    let muscles = resolve_all(&catalog.muscles, &params.muscles);
    let any_muscle = params
        .muscle_group
        .as_deref()
        .and_then(|m| resolve(&catalog.muscles, m));
    let equipment = resolve_all(&catalog.equipment, &params.equipment);
    let words: Vec<String> = params
        .query
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .map(fold_key)
        .filter(|w| !w.is_empty())
        .collect();
    let phrase = words.join(" ");

    let mut ranked: Vec<(u8, usize)> = Vec::new();
    for (at, ex) in catalog.exercises.iter().enumerate() {
        let e = &ex.entry;
        if !muscles.is_empty() && !e.primary.iter().any(|m| muscles.contains(m)) {
            continue;
        }
        if let Some(m) = any_muscle.as_deref()
            && !e.primary.iter().chain(&e.secondary).any(|x| x == m)
        {
            continue;
        }
        if !equipment.is_empty()
            && !e
                .equipment
                .as_deref()
                .is_some_and(|eq| equipment.iter().any(|x| x == eq))
        {
            continue;
        }
        if let Some(rank) = ex.rank(&words, &phrase) {
            ranked.push((rank, at));
        }
    }
    ranked.sort_unstable();
    let total = ranked.len();

    let items = ranked
        .into_iter()
        .take(limit)
        .map(|(_, at)| item_dto(catalog, &catalog.exercises[at].entry, polish))
        .collect();

    GymExercisesResult {
        total,
        locale: locale.to_string(),
        muscles: facets(&catalog.muscles, &catalog.muscle_counts, polish),
        equipment: facets(&catalog.equipment, &catalog.equipment_counts, polish),
        items,
    }
}

fn item_dto(catalog: &Catalog, e: &RawExercise, polish: bool) -> GymExerciseItemDto {
    let name = if polish && !e.pl.is_empty() {
        e.pl.clone()
    } else if !e.en.is_empty() {
        e.en.clone()
    } else {
        e.id.clone()
    };
    let (first, second) = if polish {
        (&catalog.instructions_pl, &catalog.instructions_en)
    } else {
        (&catalog.instructions_en, &catalog.instructions_pl)
    };
    let instructions = first
        .get(&e.id)
        .or_else(|| second.get(&e.id))
        .cloned()
        .unwrap_or_default();
    let equipment = e.equipment.clone().unwrap_or_default();
    let equipment_label = if equipment.is_empty() {
        String::new()
    } else {
        label(&catalog.equipment, &equipment, polish)
    };
    GymExerciseItemDto {
        id: e.id.clone(),
        name,
        name_pl: e.pl.clone(),
        name_en: e.en.clone(),
        aliases: e.aliases.clone(),
        primary_muscle_labels: e
            .primary
            .iter()
            .map(|m| label(&catalog.muscles, m, polish))
            .collect(),
        primary_muscles: e.primary.clone(),
        secondary_muscle_labels: e
            .secondary
            .iter()
            .map(|m| label(&catalog.muscles, m, polish))
            .collect(),
        secondary_muscles: e.secondary.clone(),
        equipment,
        equipment_label,
        category: e.category.clone(),
        category_label: label(&catalog.categories, &e.category, polish),
        level: e.level.clone(),
        level_label: label(&catalog.levels, &e.level, polish),
        instructions,
        pictures: e
            .source
            .as_deref()
            .map(|source| picture_urls(&catalog.pictures_base, source, e.pictures))
            .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXERCISES: &str = r#"{
        "source": { "pictures": "https://example.org/db/" },
        "muscles": { "chest": { "pl": "klatka piersiowa", "en": "chest", "names": ["klata"] } },
        "equipment": { "barbell": { "pl": "sztanga", "en": "barbell" } },
        "levels": { "beginner": { "pl": "początkujący", "en": "beginner" } },
        "exercises": [
            { "id": "", "pl": "Bez id" },
            { "id": "a", "pl": "Ćwiczenie źółć", "en": "Bile", "primary": ["chest"],
              "equipment": "barbell", "level": "beginner", "source": "../evil", "pictures": 2 },
            { "id": "b", "pl": "Żaba", "en": "Frog", "aliases": ["Ćwiczenie"], "source": "Frog",
              "pictures": 99 }
        ]
    }"#;

    #[test]
    fn a_small_catalog_ranks_folds_and_guards_pictures() {
        let catalog = Catalog::from_json(EXERCISES, r#"{"a":["Step"]}"#, "{ not json");
        assert_eq!(
            catalog.exercises.len(),
            2,
            "an exercise without an id is dropped"
        );
        let params = GymExercisesParams {
            query: Some("CWICZENIE".into()),
            ..GymExercisesParams::default()
        };
        let found = search_catalog(&catalog, &params, UiLanguage::Pl);
        // The exact alias of `b` before the prefix of `a`'s name.
        let ids: Vec<&str> = found.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["b", "a"]);
        // A path in `source` gives no frames; a count is capped.
        assert!(found.items[1].pictures.is_empty());
        assert_eq!(found.items[0].pictures.len(), 8);
        // Polish instructions missing (malformed file): English ones.
        assert_eq!(found.items[1].instructions, ["Step"]);
        let by_synonym = GymExercisesParams {
            muscles: vec!["KLATA".into()],
            ..GymExercisesParams::default()
        };
        assert_eq!(
            search_catalog(&catalog, &by_synonym, UiLanguage::En).total,
            1
        );
        let empty = Catalog::from_json("[]", "", "");
        let none = search_catalog(&empty, &GymExercisesParams::default(), UiLanguage::De);
        assert_eq!((none.total, none.locale.as_str()), (0, "de"));
    }
}
