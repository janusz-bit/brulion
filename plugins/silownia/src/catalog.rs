//! Exercise catalog loading, indexing, search/ranking, instructions, and page generation.

use std::cell::RefCell;
use std::collections::BTreeMap;

use brulion_plugin_sdk::prelude::*;

use crate::i18n::{Interface, Written, fmt1};
use crate::media::{MediaItem, exercise_note_media, picture_urls};
use crate::parser::parse_entry;
use crate::util::{FastMap, fold_text, lower_text, trim_ascii};

#[derive(Debug, Clone)]
pub struct CatalogItem {
    pub id: String,
    pub pl: String,
    pub en: String,
    pub aliases: Vec<String>,
    pub primary: Vec<String>,
    pub secondary: Vec<String>,
    pub equipment: Option<String>,
    pub category: String,
    pub level: Option<String>,
    pub source: Option<String>,
    pub pictures: usize,
}

#[derive(Debug, Clone)]
pub struct Names {
    pub pl: String,
    pub en: String,
    pub names: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Filters<'a> {
    pub muscle: Option<&'a str>,
    pub equipment: Option<&'a str>,
    pub category: Option<&'a str>,
}

pub enum IdLookup {
    Empty,
    Found(String),
    Unknown,
}

pub struct Catalog {
    pub pictures_base: Option<String>,
    pub muscles: BTreeMap<String, Names>,
    pub equipment: BTreeMap<String, Names>,
    pub categories: BTreeMap<String, Names>,
    pub levels: BTreeMap<String, Names>,
    pub exercises: Vec<CatalogItem>,
    pub by_id: FastMap<String, usize>,
    pub by_name: FastMap<String, usize>,
    pub search_text: Vec<String>,
    pub folded_pl: Vec<String>,
    pub folded_en: Vec<String>,
    pub muscle_by_name: FastMap<String, String>,
    sorted_pos_pl: RefCell<Option<Vec<usize>>>,
    sorted_pos_en: RefCell<Option<Vec<usize>>>,
    extra_index: RefCell<Option<ExtraSearchIndex>>,
}

pub struct ExtraSearchIndex {
    pub folded_id: Vec<String>,
    pub folded_aliases: Vec<Vec<String>>,
    pub extra_search: Vec<String>,
    pub muscles_facets_pl: Vec<Value>,
    pub muscles_facets_en: Vec<Value>,
    pub equipment_facets_pl: Vec<Value>,
    pub equipment_facets_en: Vec<Value>,
}

fn take_str_vec(val: Value) -> Vec<String> {
    match val {
        Value::Array(arr) => arr
            .into_iter()
            .filter_map(|v| match v {
                Value::String(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn take_names_table(val: Value) -> BTreeMap<String, Names> {
    let mut out = BTreeMap::new();
    let Value::Object(entries) = val else {
        return out;
    };
    for (id, v) in entries {
        if let Value::Object(obj) = v {
            let mut pl = None;
            let mut en = None;
            let mut names = Vec::new();
            for (k, fv) in obj {
                match k.as_str() {
                    "pl" => {
                        if let Value::String(s) = fv {
                            pl = Some(s);
                        }
                    }
                    "en" => {
                        if let Value::String(s) = fv {
                            en = Some(s);
                        }
                    }
                    "names" => names = take_str_vec(fv),
                    _ => {}
                }
            }
            let pl = pl.unwrap_or_else(|| id.clone());
            let en = en.unwrap_or_else(|| id.clone());
            out.insert(id, Names { pl, en, names });
        }
    }
    out
}

impl Catalog {
    pub fn load() -> Result<Self, String> {
        let raw = brulion::data("exercises")?;
        let mut pictures_base = None;
        let mut muscles = BTreeMap::new();
        let mut equipment = BTreeMap::new();
        let mut categories = BTreeMap::new();
        let mut levels = BTreeMap::new();
        let mut exercises = Vec::new();

        if let Value::Object(root) = raw {
            for (k, v) in root {
                match k.as_str() {
                    "source" => {
                        if let Value::Object(src) = v {
                            for (sk, sv) in src {
                                if sk == "pictures"
                                    && let Value::String(s) = sv
                                {
                                    pictures_base = Some(s);
                                }
                            }
                        }
                    }
                    "muscles" => muscles = take_names_table(v),
                    "equipment" => equipment = take_names_table(v),
                    "categories" => categories = take_names_table(v),
                    "levels" => levels = take_names_table(v),
                    "exercises" => {
                        if let Value::Array(arr) = v {
                            exercises.reserve(arr.len());
                            for item in arr {
                                let Value::Object(obj) = item else {
                                    continue;
                                };
                                let mut id = String::new();
                                let mut pl = String::new();
                                let mut en = String::new();
                                let mut aliases = Vec::new();
                                let mut primary = Vec::new();
                                let mut secondary = Vec::new();
                                let mut eq = None;
                                let mut category = String::new();
                                let mut level = None;
                                let mut source = None;
                                let mut pictures = 0usize;
                                for (fk, fv) in obj {
                                    match fk.as_str() {
                                        "id" => {
                                            if let Value::String(s) = fv {
                                                id = s;
                                            }
                                        }
                                        "pl" => {
                                            if let Value::String(s) = fv {
                                                pl = s;
                                            }
                                        }
                                        "en" => {
                                            if let Value::String(s) = fv {
                                                en = s;
                                            }
                                        }
                                        "aliases" => aliases = take_str_vec(fv),
                                        "primary" => primary = take_str_vec(fv),
                                        "secondary" => secondary = take_str_vec(fv),
                                        "equipment" => {
                                            if let Value::String(s) = fv {
                                                eq = Some(s);
                                            }
                                        }
                                        "category" => {
                                            if let Value::String(s) = fv {
                                                category = s;
                                            }
                                        }
                                        "level" => {
                                            if let Value::String(s) = fv {
                                                level = Some(s);
                                            }
                                        }
                                        "source" => {
                                            if let Value::String(s) = fv {
                                                source = Some(s);
                                            }
                                        }
                                        "pictures" => {
                                            pictures = fv.as_u64().unwrap_or(0) as usize;
                                        }
                                        _ => {}
                                    }
                                }
                                exercises.push(CatalogItem {
                                    id,
                                    pl,
                                    en,
                                    aliases,
                                    primary,
                                    secondary,
                                    equipment: eq,
                                    category,
                                    level,
                                    source,
                                    pictures,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let len = exercises.len();
        let mut by_id: FastMap<String, usize> =
            FastMap::with_capacity_and_hasher(len, Default::default());
        let mut by_name: FastMap<String, usize> =
            FastMap::with_capacity_and_hasher(len * 3, Default::default());
        let mut folded_pl = Vec::with_capacity(len);
        let mut folded_en = Vec::with_capacity(len);

        // Pass 1: primary names (PL & EN) before aliases, Brulion's own 51 before the rest.
        for (i, item) in exercises.iter().enumerate() {
            by_id.insert(item.id.clone(), i);
            let pl = fold_text(&item.pl)?;
            let en = fold_text(&item.en)?;
            by_name.entry(pl.clone()).or_insert(i);
            by_name.entry(en.clone()).or_insert(i);
            folded_pl.push(pl);
            folded_en.push(en);
        }

        // Pass 2: aliases and searchable text.
        let mut search_text = Vec::with_capacity(len);
        for (i, item) in exercises.iter().enumerate() {
            let mut text = String::with_capacity(
                folded_pl[i].len() + folded_en[i].len() + item.aliases.len() * 16 + 4,
            );
            text.push(' ');
            text.push_str(&folded_pl[i]);
            text.push(' ');
            text.push_str(&folded_en[i]);
            for alias in &item.aliases {
                let key = fold_text(alias)?;
                text.push(' ');
                text.push_str(&key);
                by_name.entry(key).or_insert(i);
            }
            search_text.push(text);
        }

        // Pass 3: muscle lookup by id, PL/EN name, and synonyms.
        let mut muscle_by_name: FastMap<String, String> = FastMap::default();
        for (id, names) in &muscles {
            muscle_by_name.insert(fold_text(id)?, id.clone());
            muscle_by_name.insert(fold_text(&names.pl)?, id.clone());
            muscle_by_name.insert(fold_text(&names.en)?, id.clone());
            for syn in &names.names {
                muscle_by_name.insert(fold_text(syn)?, id.clone());
            }
        }

        Ok(Self {
            pictures_base,
            muscles,
            equipment,
            categories,
            levels,
            exercises,
            by_id,
            by_name,
            search_text,
            folded_pl,
            folded_en,
            muscle_by_name,
            sorted_pos_pl: RefCell::new(None),
            sorted_pos_en: RefCell::new(None),
            extra_index: RefCell::new(None),
        })
    }

    pub fn with_extra_index<R>(&self, f: impl FnOnce(&ExtraSearchIndex) -> R) -> R {
        if self.extra_index.borrow().is_none() {
            let fold = crate::edit::fold_key_pure;
            let muscle_blobs: FastMap<&str, String> = self
                .muscles
                .iter()
                .map(|(id, n)| {
                    let mut s = format!(" {id} {} {}", fold(&n.pl), fold(&n.en));
                    for syn in &n.names {
                        s.push(' ');
                        s.push_str(&fold(syn));
                    }
                    (id.as_str(), s)
                })
                .collect();
            let eq_blobs: FastMap<&str, String> = self
                .equipment
                .iter()
                .map(|(id, n)| {
                    (
                        id.as_str(),
                        format!(" {id} {} {}", fold(&n.pl), fold(&n.en)),
                    )
                })
                .collect();
            let cat_blobs: FastMap<&str, String> = self
                .categories
                .iter()
                .map(|(id, n)| {
                    (
                        id.as_str(),
                        format!(" {id} {} {}", fold(&n.pl), fold(&n.en)),
                    )
                })
                .collect();

            let len = self.exercises.len();
            let mut folded_id = Vec::with_capacity(len);
            let mut folded_aliases = Vec::with_capacity(len);
            let mut extra_search = Vec::with_capacity(len);
            let mut muscle_counts: FastMap<String, usize> = FastMap::default();
            let mut equipment_counts: FastMap<String, usize> = FastMap::default();

            for item in &self.exercises {
                folded_id.push(fold(&item.id));
                folded_aliases.push(item.aliases.iter().map(|a| fold(a)).collect());
                for m in &item.primary {
                    *muscle_counts.entry(m.clone()).or_insert(0) += 1;
                }
                if let Some(eq) = &item.equipment {
                    *equipment_counts.entry(eq.clone()).or_insert(0) += 1;
                }
                let mut extra = String::with_capacity(96);
                for m in item.primary.iter().chain(&item.secondary) {
                    if let Some(blob) = muscle_blobs.get(m.as_str()) {
                        extra.push_str(blob);
                    } else {
                        extra.push(' ');
                        extra.push_str(m);
                    }
                }
                if let Some(eq) = &item.equipment {
                    if let Some(blob) = eq_blobs.get(eq.as_str()) {
                        extra.push_str(blob);
                    } else {
                        extra.push(' ');
                        extra.push_str(eq);
                    }
                }
                if !item.category.is_empty() {
                    if let Some(blob) = cat_blobs.get(item.category.as_str()) {
                        extra.push_str(blob);
                    } else {
                        extra.push(' ');
                        extra.push_str(&item.category);
                    }
                }
                extra_search.push(extra);
            }
            let build_facets =
                |table: &BTreeMap<String, Names>, counts: &FastMap<String, usize>, lang: &str| {
                    let mut list: Vec<(String, String, Value)> = table
                        .keys()
                        .map(|id| {
                            let label = self.name_in(table, id, lang).to_string();
                            let count = counts.get(id).copied().unwrap_or(0);
                            let dto = json!({
                                "id": id,
                                "label": label,
                                "count": count,
                            });
                            (fold(&label), id.clone(), dto)
                        })
                        .collect();
                    list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                    list.into_iter().map(|(_, _, dto)| dto).collect::<Vec<_>>()
                };
            let muscles_facets_pl = build_facets(&self.muscles, &muscle_counts, "pl");
            let muscles_facets_en = build_facets(&self.muscles, &muscle_counts, "en");
            let equipment_facets_pl = build_facets(&self.equipment, &equipment_counts, "pl");
            let equipment_facets_en = build_facets(&self.equipment, &equipment_counts, "en");
            *self.extra_index.borrow_mut() = Some(ExtraSearchIndex {
                folded_id,
                folded_aliases,
                extra_search,
                muscles_facets_pl,
                muscles_facets_en,
                equipment_facets_pl,
                equipment_facets_en,
            });
        }
        let guard = self.extra_index.borrow();
        f(guard.as_ref().expect("initialized"))
    }

    fn sorted_positions(&self, ui_lang: &str) -> Result<Vec<usize>, String> {
        let cell = if ui_lang == "pl" {
            &self.sorted_pos_pl
        } else {
            &self.sorted_pos_en
        };
        if let Some(cached) = cell.borrow().as_ref() {
            return Ok(cached.clone());
        }
        let all_names: Vec<String> = self
            .exercises
            .iter()
            .map(|e| Self::exercise_name(e, ui_lang).to_string())
            .collect();
        let sorted = brulion::sorted(&all_names)?;
        let mut by_name: FastMap<String, usize> =
            FastMap::with_capacity_and_hasher(sorted.len(), Default::default());
        for (pos, name) in sorted.into_iter().enumerate() {
            by_name.entry(name).or_insert(pos);
        }
        let positions: Vec<usize> = self
            .exercises
            .iter()
            .map(|e| {
                by_name
                    .get(Self::exercise_name(e, ui_lang))
                    .copied()
                    .unwrap_or(usize::MAX)
            })
            .collect();
        *cell.borrow_mut() = Some(positions.clone());
        Ok(positions)
    }

    pub fn name_in<'a>(
        &'a self,
        table: &'a BTreeMap<String, Names>,
        id: &'a str,
        lang: &str,
    ) -> &'a str {
        match table.get(id) {
            Some(names) => {
                if lang == "pl" {
                    &names.pl
                } else {
                    &names.en
                }
            }
            None => id,
        }
    }

    pub fn exercise_name<'a>(item: &'a CatalogItem, lang: &str) -> &'a str {
        if lang == "pl" { &item.pl } else { &item.en }
    }

    pub fn muscle_names(&self, ids: &[String], lang: &str) -> String {
        ids.iter()
            .map(|id| self.name_in(&self.muscles, id, lang))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Searches and ranks catalog exercises matching `query` and `filters`.
    pub fn search(
        &self,
        query: &str,
        filters: &Filters<'_>,
        ui_lang: &str,
    ) -> Result<Vec<usize>, String> {
        let q = fold_text(query)?;
        let words: Vec<&str> = q.split_whitespace().collect();
        let exact = self.by_name.get(&q).copied();
        let spaced_q = if q.is_empty() {
            String::new()
        } else {
            format!(" {q}")
        };

        let mut found: Vec<(usize, u32)> = Vec::new();
        for (idx, item) in self.exercises.iter().enumerate() {
            if let Some(eq) = filters.equipment
                && item.equipment.as_deref() != Some(eq)
            {
                continue;
            }
            if let Some(cat) = filters.category
                && item.category != cat
            {
                continue;
            }
            if let Some(m) = filters.muscle
                && !item.primary.iter().any(|p| p == m)
            {
                continue;
            }
            let text = &self.search_text[idx];
            if !words.iter().all(|w| text.contains(w)) {
                continue;
            }
            let name = if ui_lang == "pl" {
                &self.folded_pl[idx]
            } else {
                &self.folded_en[idx]
            };
            let rank = if q.is_empty() {
                3
            } else if exact == Some(idx) {
                0
            } else if name.starts_with(&q) {
                1
            } else if name.contains(&spaced_q) {
                2
            } else {
                3
            };
            let own = u32::from(idx >= 51);
            let translated = u32::from(ui_lang == "pl" && item.pl == item.en);
            let score = rank * 4 + own * 2 + translated;
            found.push((idx, score));
        }

        if found.len() > 50 {
            let positions = self.sorted_positions(ui_lang)?;
            found.sort_by(|&(ix, sx), &(iy, sy)| {
                sx.cmp(&sy)
                    .then_with(|| positions[ix].cmp(&positions[iy]))
                    .then_with(|| ix.cmp(&iy))
            });
        } else if found.len() > 1 {
            let sorted_names_input: Vec<String> = found
                .iter()
                .map(|&(idx, _)| Self::exercise_name(&self.exercises[idx], ui_lang).to_string())
                .collect();
            let sorted_names = brulion::sorted(&sorted_names_input)?;
            let mut by_name_pos: FastMap<String, usize> =
                FastMap::with_capacity_and_hasher(sorted_names.len(), Default::default());
            for (i, name) in sorted_names.into_iter().enumerate() {
                by_name_pos.entry(name).or_insert(i);
            }
            found.sort_by(|&(ix, sx), &(iy, sy)| {
                sx.cmp(&sy)
                    .then_with(|| {
                        let nx = by_name_pos
                            .get(Self::exercise_name(&self.exercises[ix], ui_lang))
                            .copied()
                            .unwrap_or(usize::MAX);
                        let ny = by_name_pos
                            .get(Self::exercise_name(&self.exercises[iy], ui_lang))
                            .copied()
                            .unwrap_or(usize::MAX);
                        nx.cmp(&ny)
                    })
                    .then_with(|| ix.cmp(&iy))
            });
        }

        Ok(found.into_iter().map(|(idx, _)| idx).collect())
    }

    pub fn id_named(
        table: &BTreeMap<String, Names>,
        text: Option<&str>,
        synonyms: Option<&FastMap<String, String>>,
    ) -> Result<IdLookup, String> {
        let Some(raw) = text else {
            return Ok(IdLookup::Empty);
        };
        if trim_ascii(raw).is_empty() {
            return Ok(IdLookup::Empty);
        }
        let key = fold_text(raw)?;
        for (id, names) in table {
            if fold_text(id)? == key || fold_text(&names.pl)? == key || fold_text(&names.en)? == key
            {
                return Ok(IdLookup::Found(id.clone()));
            }
        }
        if let Some(syns) = synonyms
            && let Some(id) = syns.get(&key)
        {
            return Ok(IdLookup::Found(id.clone()));
        }
        Ok(IdLookup::Unknown)
    }

    pub fn catalog_row(&self, item: &CatalogItem, lang: &str) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("id".into(), json!(item.id));
        m.insert("name".into(), json!(Self::exercise_name(item, lang)));
        m.insert("pl".into(), json!(item.pl));
        m.insert("en".into(), json!(item.en));
        m.insert("aliases".into(), json!(item.aliases));
        m.insert("primary".into(), json!(item.primary));
        m.insert("secondary".into(), json!(item.secondary));
        m.insert(
            "muscles".into(),
            json!(self.muscle_names(&item.primary, lang)),
        );
        m.insert(
            "secondaryMuscles".into(),
            json!(self.muscle_names(&item.secondary, lang)),
        );
        if let Some(eq) = &item.equipment {
            m.insert("equipment".into(), json!(eq));
            m.insert(
                "equipmentName".into(),
                json!(self.name_in(&self.equipment, eq, lang)),
            );
        }
        m.insert("category".into(), json!(item.category));
        m.insert(
            "categoryName".into(),
            json!(self.name_in(&self.categories, &item.category, lang)),
        );
        if let Some(level) = &item.level {
            m.insert("level".into(), json!(level));
        }
        if let Some(src) = &item.source {
            m.insert("source".into(), json!(src));
        }
        m.insert("pictures".into(), json!(self.picture_urls(item)));
        m
    }

    /// The free-exercise-db frames of `item` (start, end), empty when it has none.
    pub fn picture_urls(&self, item: &CatalogItem) -> Vec<String> {
        match (&self.pictures_base, &item.source) {
            (Some(base), Some(source)) => picture_urls(base, source, item.pictures),
            _ => Vec::new(),
        }
    }

    /// The catalog exercise named `name` (its Polish or English name, an alias, or its id).
    pub fn item_named(&self, name: &str) -> Option<&CatalogItem> {
        if let Some(&idx) = self.by_id.get(trim_ascii(name)) {
            return self.exercises.get(idx);
        }
        let key = fold_text(name).ok()?;
        self.by_name
            .get(&key)
            .and_then(|&idx| self.exercises.get(idx))
    }

    pub fn exercise_page_text(
        &self,
        item: &CatalogItem,
        lang: &str,
        w: &Written,
    ) -> Result<String, String> {
        let mut lines = vec![
            format!("{}:: {}", w.catalog, item.id),
            format!("{}:: {}", w.muscles, self.muscle_names(&item.primary, lang)),
        ];
        if !item.secondary.is_empty() {
            lines.push(format!(
                "{}:: {}",
                w.secondary_muscles,
                self.muscle_names(&item.secondary, lang)
            ));
        }
        if let Some(eq) = &item.equipment {
            lines.push(format!(
                "{}:: {}",
                w.equipment,
                self.name_in(&self.equipment, eq, lang)
            ));
        }
        lines.push(format!(
            "{}:: {}",
            w.category,
            self.name_in(&self.categories, &item.category, lang)
        ));
        if let Some(level) = &item.level {
            lines.push(format!(
                "{}:: {}",
                w.level,
                self.name_in(&self.levels, level, lang)
            ));
        }
        if let Some(steps) = instructions_of(&item.id, lang)? {
            lines.push(String::new());
            lines.push(format!("## {}", w.instructions));
            lines.push(String::new());
            for (i, step) in steps.iter().enumerate() {
                lines.push(format!("{}. {step}", i + 1));
            }
        }
        let mut out = lines.join("\n");
        out.push('\n');
        Ok(out)
    }

    pub fn create_exercise_page(
        &self,
        item: &CatalogItem,
        lang: &str,
        w: &Written,
        t: &Interface,
    ) -> Result<String, String> {
        let name = Self::exercise_name(item, lang);
        if brulion::read(name)?.is_some() {
            return Ok(fmt1(t.exists, name));
        }
        let content = self.exercise_page_text(item, lang, w)?;
        brulion::write(name, &content)?;
        Ok(fmt1(t.created, name))
    }

    pub fn add_to_today(
        &self,
        item: &CatalogItem,
        lang: &str,
        w: &Written,
    ) -> Result<String, String> {
        let name = Self::exercise_name(item, lang);
        let sets = if item.category == "cardio" {
            "20 min"
        } else if item.category == "stretching" {
            "2×30 s"
        } else {
            "3×10"
        };
        let line = format!("- [ ] [[{name}]] {sets}");
        let today = brulion::today()?;
        for &tag in w.workout_tags {
            let workouts = brulion::blocks(json!({
                "tag": tag,
                "journal": true,
                "from": today,
                "to": today,
            }))?;
            if let Some(workout) = workouts.last() {
                let has_children = workout
                    .get("children")
                    .and_then(Value::as_array)
                    .is_some_and(|c| !c.is_empty());
                let text = workout.get("text").and_then(Value::as_str).unwrap_or("");
                if (has_children || parse_entry(text).is_none())
                    && let Some(ref_str) = workout.get("ref").and_then(Value::as_str)
                {
                    brulion::insert_block(ref_str, &line, Some("child"))?;
                    return Ok(name.to_string());
                }
            }
        }
        brulion::append_to_journal(&today, &format!("- {} #{}\n  {line}", w.workout, w.tag))?;
        Ok(name.to_string())
    }

    pub fn choices(
        table: &BTreeMap<String, Names>,
        any_label: &str,
        lang: &str,
    ) -> Result<Vec<Value>, String> {
        let mut names: Vec<String> = Vec::with_capacity(table.len());
        let mut by_name: FastMap<String, String> =
            FastMap::with_capacity_and_hasher(table.len(), Default::default());
        for (id, n) in table {
            let name = if lang == "pl" { &n.pl } else { &n.en };
            names.push(name.clone());
            by_name.insert(name.clone(), id.clone());
        }
        let mut out = vec![json!({ "label": any_label, "value": "" })];
        for name in brulion::sorted(&names)? {
            if let Some(id) = by_name.get(&name) {
                out.push(json!({ "label": name, "value": id }));
            }
        }
        Ok(out)
    }

    /// Resolves muscles of an exercise from its page properties, legacy pre-0.24 Polish lines,
    /// catalog property, or catalog name.
    pub fn muscles_of(&self, exercise: &str) -> Result<(Vec<String>, Vec<String>), String> {
        let page = brulion::page(exercise)?;
        let mut props: FastMap<String, String> = page
            .as_ref()
            .and_then(|p| p.get("props"))
            .and_then(Value::as_object)
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();

        if page.is_some() && !props.contains_key("miesnie") && !props.contains_key("muscles") {
            let old = old_muscle_lines(exercise)?;
            if let Some(m) = old.get("miesnie") {
                props.insert("miesnie".into(), m.clone());
                if let Some(sec) = old.get("miesnie-pomocnicze") {
                    props.insert("miesnie-pomocnicze".into(), sec.clone());
                }
            }
        }

        if let Some(own) = props.get("miesnie").or_else(|| props.get("muscles")) {
            let mut primary = Vec::new();
            let mut secondary = Vec::new();
            for name in split_list(own) {
                let id = match self.muscle_by_name.get(&fold_text(&name)?) {
                    Some(found) => found.clone(),
                    None => lower_text(&name)?,
                };
                if !primary.contains(&id) {
                    primary.push(id);
                }
            }
            if let Some(sec_text) = props
                .get("miesnie-pomocnicze")
                .or_else(|| props.get("secondary-muscles"))
            {
                for name in split_list(sec_text) {
                    let id = match self.muscle_by_name.get(&fold_text(&name)?) {
                        Some(found) => found.clone(),
                        None => lower_text(&name)?,
                    };
                    if !primary.contains(&id) && !secondary.contains(&id) {
                        secondary.push(id);
                    }
                }
            }
            return Ok((primary, secondary));
        }

        let catalog_id = props.get("katalog").or_else(|| props.get("catalog"));
        let item_idx = catalog_id
            .and_then(|id| self.by_id.get(trim_ascii(id)).copied())
            .or_else(|| {
                fold_text(exercise)
                    .ok()
                    .and_then(|k| self.by_name.get(&k).copied())
            });
        if let Some(idx) = item_idx {
            let item = &self.exercises[idx];
            return Ok((item.primary.clone(), item.secondary.clone()));
        }
        Ok((Vec::new(), Vec::new()))
    }
}

pub fn instructions_of(id: &str, lang: &str) -> Result<Option<Vec<String>>, String> {
    let dataset = if lang == "pl" {
        "instructions-pl"
    } else {
        "instructions"
    };
    let val = brulion::data_key(dataset, id)?;
    if let Some(arr) = val.as_array()
        && !arr.is_empty()
    {
        let steps: Vec<String> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if !steps.is_empty() {
            return Ok(Some(steps));
        }
    }
    Ok(None)
}

/// The exercise note of a catalog exercise that has media, with them: a note whose `katalog::` /
/// `catalog::` names the exercise first, then the note named as the exercise in the notebook's
/// language, under its Polish or English name.
pub fn catalog_note_media(
    item: &CatalogItem,
    lang: &str,
    attachments: &mut Option<Vec<String>>,
) -> Result<Option<(String, Vec<MediaItem>)>, String> {
    let mut names: Vec<String> = Vec::new();
    for page in brulion::pages(Some(json!({ "prop": ["katalog", "catalog"] })))? {
        let linked = brulion::page(&page)?
            .as_ref()
            .and_then(|p| p.get("props"))
            .and_then(Value::as_object)
            .is_some_and(|props| {
                ["katalog", "catalog"].iter().any(|k| {
                    props
                        .get(*k)
                        .and_then(Value::as_str)
                        .is_some_and(|v| trim_ascii(v) == item.id)
                })
            });
        if linked {
            names.push(page);
        }
    }
    for name in [Catalog::exercise_name(item, lang), &item.pl, &item.en] {
        if !names.iter().any(|n| n == name) {
            names.push(name.to_string());
        }
    }
    for name in names {
        let media = exercise_note_media(&name, attachments)?;
        if !media.is_empty() {
            return Ok(Some((name, media)));
        }
    }
    Ok(None)
}

fn split_list(text: &str) -> Vec<String> {
    text.split([',', ';'])
        .map(trim_ascii)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Reads legacy pre-0.24 non-ASCII property lines (`mięśnie:: …`, `mięśnie-pomocnicze:: …`)
/// from the first 12 lines of an exercise page.
fn old_muscle_lines(exercise: &str) -> Result<FastMap<String, String>, String> {
    let mut out = FastMap::default();
    let Some(lines) = brulion::lines(exercise)? else {
        return Ok(out);
    };
    for line in lines.iter().take(12) {
        let text = line.get("text").and_then(Value::as_str).unwrap_or("");
        let trimmed = trim_ascii(text);
        if let Some((key, val)) = trimmed.split_once("::") {
            if key == "mięśnie" {
                out.insert("miesnie".into(), trim_ascii(val).to_string());
            } else if key == "mięśnie-pomocnicze" {
                out.insert("miesnie-pomocnicze".into(), trim_ascii(val).to_string());
            }
        }
    }
    Ok(out)
}
