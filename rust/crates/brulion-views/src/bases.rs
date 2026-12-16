//! Obsidian Bases (bases.h / bases.cpp): `.base` files and ```` ```base ```` blocks — YAML with
//! filters (and / or / not of expressions), formulas, property display names, custom summaries
//! and views — read as Obsidian reads them and run through the views of [`crate::view`]: table,
//! cards (a gallery), list, kanban (a board); a map is shown as a table with a note, a plugin's
//! view type likewise. Expressions are Bases' JavaScript-like language (`brulion-dataview`,
//! `Syntax::Bases`). Changing a view's columns or sort writes the view's `order:` / `sort:` back —
//! those lines only, the rest of the YAML byte for byte (verified by reading the result).
//!
//! Limits: a base comes from anywhere (sync, a shared vault): its filters nest at most 64 levels,
//! its YAML is at most [`MAX_BASE_BYTES`], and its expressions keep Dataview's limits (a step
//! budget shared by the whole run: a base too costly stops with a message).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use brulion_dataview::eval::compare;
use brulion_dataview::{
    Expression, Syntax, Translate, Value as DvValue, canonical_key, parse_expression,
};
use brulion_index::VaultIndex;
use brulion_index::query::{MAX_QUERY_LIMIT, QueryType, query_property_key};
use brulion_markdown::Value;
use brulion_markdown::frontmatter::parse_yaml;
use brulion_util::paths;
use brulion_util::strings::{utf16_cmp, utf16_len};
use regex::Regex;

use crate::cells::CellReader;
use crate::map::{
    BaseMapConfig, Coordinates, extract_default_coordinates, parse_coordinates_dv_value,
    parse_coordinates_yaml_value, parse_default_zoom, parse_single_coord_dv_value,
    sanitize_marker_color, sanitize_marker_icon,
};
use crate::messages;
use crate::queryview::date_from_iso;
use crate::summary::{summarize, summary_label};
use crate::view::{Cell, Column, ColumnKind, Group, Row, ViewKind, ViewOptions, ViewResult};

/// The largest base read (a .base file or a ```base block): 1 MiB of YAML (in UTF-16 units, as
/// the C++ measures it).
pub const MAX_BASE_BYTES: usize = 1024 * 1024;
/// Filter groups nested in one another at most.
pub const MAX_BASE_FILTER_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BaseFilterKind {
    #[default]
    Statement,
    And,
    Or,
    Not,
}

#[derive(Debug, Clone, Default)]
pub struct BaseFilter {
    pub kind: BaseFilterKind,
    /// Statement: as written.
    pub statement: String,
    /// Statement.
    pub expression: Expression,
    /// And / Or / Not.
    pub children: Vec<BaseFilter>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BaseSort {
    /// As the base names it ("file.name", "note.autor", "formula.x", "autor").
    pub property: String,
    pub descending: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BaseView {
    /// As written: "table", "cards", "list", "kanban", "map", a plugin's.
    pub type_name: String,
    pub kind: ViewKind,
    pub name: String,
    pub filters: Option<BaseFilter>,
    /// The columns (property ids).
    pub order: Vec<String>,
    pub sort: Vec<BaseSort>,
    pub group_by: Option<BaseSort>,
    /// Shown groups in order; "" stands for null (no value).
    pub group_order: Option<Vec<String>>,
    /// 0: no limit of its own.
    pub limit: usize,
    /// Property id -> summary name.
    pub summaries: Vec<(String, String)>,
    /// Cards / kanban: the image property.
    pub image: String,
    /// Map view configuration (`coordinates`, `lat`/`lon`, `markerIcon`, `markerColor`,
    /// `defaultZoom`, `defaultCenter`).
    pub map: BaseMapConfig,
    /// What Brulion shows differently (a plugin's view type, …), translated.
    pub notice: String,
}

#[derive(Debug, Clone, Default)]
pub struct Base {
    pub filters: Option<BaseFilter>,
    /// Formulas by canonical name, dependencies first (formulas referring to themselves are left
    /// out: a problem says so).
    pub formulas: Vec<(String, Expression)>,
    /// Property id (`base_property`) -> display name.
    pub display_names: HashMap<String, String>,
    /// Custom summaries by name.
    pub summaries: Vec<(String, Expression)>,
    pub views: Vec<BaseView>,
    /// What is left out (translated): formulas, filters, summaries that do not parse.
    pub problems: Vec<String>,
}

/// `QVariant::toString().trimmed()` (booleans "true" / "false").
fn text(v: &Value) -> String {
    match v {
        Value::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        _ => v.to_qstring().trim().to_owned(),
    }
}

/// `QVariant::toList()`. A string converts too — Qt 6 iterates a `QString` as a sequence of its
/// `QChar`s: `order: abc` is the columns "a", "b", "c" (found while porting, kept). A character
/// outside the BMP is two lone surrogates there, which cannot reach Rust: two nulls here.
fn to_list(v: &Value) -> Vec<Value> {
    match v {
        Value::List(l) => l.clone(),
        Value::StringList(l) => l.iter().map(|s| Value::String(s.clone())).collect(),
        Value::String(s) => s
            .chars()
            .flat_map(|c| {
                if (c as u32) < 0x10000 {
                    vec![Value::String(c.to_string())]
                } else {
                    vec![Value::Null, Value::Null]
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

static EMPTY_MAP: BTreeMap<String, Value> = BTreeMap::new();

/// `QVariant::toMap()`.
fn to_map(v: &Value) -> &BTreeMap<String, Value> {
    match v {
        Value::Map(m) => m,
        _ => &EMPTY_MAP,
    }
}

fn get<'v>(m: &'v BTreeMap<String, Value>, key: &str) -> &'v Value {
    static NULL: Value = Value::Null;
    m.get(key).unwrap_or(&NULL)
}

/// A filter of the YAML: a statement (a string), or { and | or | not: [filters] }.
fn read_filter(
    v: &Value,
    problems: &mut Vec<String>,
    depth: usize,
    tr: &dyn Translate,
) -> Option<BaseFilter> {
    if depth > MAX_BASE_FILTER_DEPTH {
        problems.push(messages::bad_filter(
            tr,
            "…",
            &messages::unsupported_key(tr, "filters"),
        ));
        return None;
    }
    if let Value::Map(m) = v {
        for (key, value) in m {
            let k = brulion_util::unicode::to_lower(key.trim());
            let kind = match k.as_str() {
                "and" => BaseFilterKind::And,
                "or" => BaseFilterKind::Or,
                "not" => BaseFilterKind::Not,
                _ => {
                    problems.push(messages::unsupported_key(tr, key));
                    continue;
                }
            };
            let items = match value {
                Value::List(l) => l.clone(),
                _ => vec![value.clone()],
            };
            let mut f = BaseFilter {
                kind,
                ..BaseFilter::default()
            };
            for item in &items {
                if let Some(child) = read_filter(item, problems, depth + 1, tr) {
                    f.children.push(child);
                }
            }
            return Some(f); // (a filter object holds one of and / or / not)
        }
        return None;
    }
    let statement = text(v);
    if statement.is_empty() {
        return None;
    }
    let expression = match parse_expression(&statement, Syntax::Bases) {
        Ok(e) => e,
        Err(m) => {
            problems.push(messages::bad_filter(tr, &statement, &m.text(tr)));
            // A statement that does not parse matches nothing (as Obsidian shows no results).
            parse_expression("false", Syntax::Bases).unwrap_or_default()
        }
    };
    Some(BaseFilter {
        statement,
        expression,
        ..BaseFilter::default()
    })
}

fn kind_of(kind: &str, notice: &mut String, tr: &dyn Translate) -> ViewKind {
    let t = brulion_util::unicode::to_lower(kind.trim());
    match t.as_str() {
        "table" | "" => ViewKind::Table,
        "cards" | "card" | "gallery" => ViewKind::Gallery,
        "list" => ViewKind::List,
        "kanban" | "board" => ViewKind::Board,
        "calendar" => ViewKind::Calendar,
        "map" => ViewKind::Map,
        _ => {
            *notice = messages::unknown_view_type(tr, kind);
            ViewKind::Table
        }
    }
}

fn read_sort(v: &Value) -> Option<BaseSort> {
    let s = if let Value::Map(m) = v {
        BaseSort {
            property: text(get(m, "property")),
            descending: brulion_qt::eq_ignoring_case(&text(get(m, "direction")), "desc"),
        }
    } else {
        BaseSort {
            property: text(v),
            descending: false,
        }
    };
    (!s.property.is_empty()).then_some(s)
}

fn first_nonempty_key(v: &BTreeMap<String, Value>, keys: &[&str]) -> String {
    for &key in keys {
        let val = text(get(v, key));
        if !val.is_empty() {
            return val;
        }
    }
    String::new()
}

fn first_present_value<'a>(v: &'a BTreeMap<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for &key in keys {
        if let Some(val) = v.get(key)
            && !val.is_null()
        {
            return Some(val);
        }
    }
    None
}

fn read_map_config(v: &BTreeMap<String, Value>) -> BaseMapConfig {
    BaseMapConfig {
        coordinates: first_nonempty_key(
            v,
            &["coordinates", "coordinate", "coords", "latlng", "location"],
        ),
        lat: first_nonempty_key(v, &["latitude", "lat"]),
        lon: first_nonempty_key(v, &["longitude", "lng", "lon"]),
        marker_icon: first_nonempty_key(v, &["markerIcon", "marker_icon"]),
        marker_color: first_nonempty_key(v, &["markerColor", "marker_color"]),
        default_zoom: first_present_value(v, &["defaultZoom", "default_zoom"])
            .and_then(parse_default_zoom),
        default_center: first_present_value(v, &["defaultCenter", "default_center"])
            .and_then(parse_coordinates_yaml_value),
    }
}

/// Formulas in an order that computes every formula after those it reads; a cycle's members out.
fn order_formulas(
    formulas: &[(String, Expression)],
    problems: &mut Vec<String>,
    tr: &dyn Translate,
) -> Vec<(String, Expression)> {
    let mut at: HashMap<&str, usize> = HashMap::new();
    for (i, (name, _)) in formulas.iter().enumerate() {
        at.insert(name, i);
    }
    // 0 new, 1 visiting, 2 done, 3 in a cycle
    let mut state = vec![0u8; formulas.len()];
    let mut out = Vec::new();
    // Iterative depth-first search (a base may hold thousands of formulas chained).
    for start in 0..formulas.len() {
        if state[start] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        state[start] = 1;
        while let Some(&(node, next)) = stack.last() {
            let deps = formulas[node].1.formulas();
            if next < deps.len() {
                stack.last_mut().expect("top").1 += 1;
                let Some(&dep) = at.get(deps[next].as_str()) else {
                    continue;
                };
                if state[dep] == 2 {
                    continue;
                }
                if state[dep] == 1 || state[dep] == 3 {
                    // A cycle: every formula on the stack from dep up is in it.
                    for &(n, _) in &stack {
                        if n == dep || state[n] == 3 {
                            state[n] = 3;
                        }
                    }
                    for k in (0..stack.len()).rev() {
                        if stack[k].0 == dep {
                            break;
                        }
                        state[stack[k].0] = 3;
                    }
                    state[dep] = 3;
                    continue;
                }
                state[dep] = 1;
                stack.push((dep, 0));
                continue;
            }
            if state[node] != 3 {
                // A formula reading one in a cycle is left out too.
                let broken = deps
                    .iter()
                    .any(|d| at.get(d.as_str()).is_some_and(|&i| state[i] == 3));
                state[node] = if broken { 3 } else { 2 };
                if !broken {
                    out.push(formulas[node].clone());
                }
            }
            stack.pop();
        }
    }
    for (i, (name, _)) in formulas.iter().enumerate() {
        if state[i] == 3 {
            problems.push(messages::circular_formula(tr, name));
        }
    }
    out
}

/// The default summaries of Bases by their names (case-insensitive) → the view's functions.
fn default_summary(name: &str) -> String {
    let n = brulion_util::unicode::to_lower(name.trim());
    match n.as_str() {
        "average" | "min" | "max" | "sum" | "range" | "median" | "stddev" | "earliest"
        | "latest" | "checked" | "unchecked" | "empty" | "filled" | "unique" | "count" => n,
        _ => String::new(),
    }
}

/// The expression reading a property id (`note.x` -> note["x"], `file.x`, `formula.x`).
fn property_expression(id: &str) -> Expression {
    let source = if let Some(rest) = id.strip_prefix("note.") {
        format!("note[\"{}\"]", rest.replace('"', "\\\""))
    } else if let Some(rest) = id.strip_prefix("formula.") {
        format!("formula[\"{}\"]", rest.replace('"', "\\\""))
    } else {
        id.to_owned()
    };
    parse_expression(&source, Syntax::Bases).unwrap_or_default()
}

/// A YAML scalar: plain when it reads back as the same string, else double-quoted.
fn scalar_yaml(s: &str) -> String {
    use brulion_util::unicode::{is_letter, is_letter_or_number, is_mark};
    const RESERVED: [&str; 8] = ["true", "false", "null", "yes", "no", "on", "off", "~"];
    // (QChar tests: a character outside the BMP is two surrogates, neither a letter nor a mark.)
    let bmp = |c: char| (c as u32) < 0x10000;
    let plain = s
        .chars()
        .next()
        .is_some_and(|c| bmp(c) && (is_letter(c) || c == '_'))
        && s.chars().all(|c| {
            bmp(c) && (is_letter_or_number(c) || matches!(c, '_' | '.' | '-' | '/') || is_mark(c))
        })
        && !RESERVED.contains(&brulion_util::unicode::to_lower(s).as_str());
    if plain {
        return s.to_owned();
    }
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

// ---- running a view -----------------------------------------------------------------------------

struct Candidate {
    path: String,
    row: DvValue,
    /// A map of the formulas' values (null until computed).
    formulas: DvValue,
}

struct Runner<'a> {
    base: &'a Base,
    view: &'a BaseView,
    index: &'a VaultIndex,
    options: &'a ViewOptions,
    cells: CellReader<'a>,
    out: ViewResult,
    error: String,
    /// The columns' property ids.
    ids: Vec<String>,
    /// One per column (null for properties and built-ins).
    column_exprs: Vec<Expression>,
}

/// What a group of a base is keyed by: a link's file, else its plain text.
struct G {
    key: String,
    value: DvValue,
    members: Vec<usize>,
}

impl<'a> Runner<'a> {
    fn tr(&self) -> std::rc::Rc<dyn Translate> {
        self.options.translate.clone()
    }

    fn formula_map(&mut self, c: &mut Candidate) -> DvValue {
        if !c.formulas.is_null() || self.base.formulas.is_empty() {
            return c.formulas.clone();
        }
        let tr = self.tr();
        let mut values: Vec<(String, DvValue)> = Vec::new();
        for (name, expr) in &self.base.formulas {
            // (The C++'s Value::map throws past the value limits, out of the view: here a null map.)
            let bound = vec![(
                "formula".to_owned(),
                DvValue::map(values.clone()).unwrap_or_default(),
            )];
            let e = self.cells.evaluator();
            match e.evaluate(expr, &c.row, &bound) {
                Err(m) => {
                    if e.exhausted() {
                        self.error = m.text(&*tr);
                    }
                    values.push((name.clone(), DvValue::Null));
                }
                Ok(v) => values.push((name.clone(), v)),
            }
        }
        c.formulas = DvValue::map(values).unwrap_or_default();
        c.formulas.clone()
    }

    fn eval(&mut self, e: &Expression, c: &mut Candidate) -> DvValue {
        if e.is_null() || !self.error.is_empty() {
            return DvValue::Null;
        }
        let mut bound = Vec::new();
        if !self.base.formulas.is_empty() {
            bound.push(("formula".to_owned(), self.formula_map(c)));
        }
        let tr = self.tr();
        let ev = self.cells.evaluator();
        match ev.evaluate(e, &c.row, &bound) {
            Err(m) => {
                if ev.exhausted() {
                    self.error = m.text(&*tr);
                }
                DvValue::Null
            }
            Ok(v) => v,
        }
    }

    fn truthy(&mut self, v: &DvValue) -> bool {
        let ctx = self.cells.evaluator().context();
        v.truthy(ctx).unwrap_or(false)
    }

    fn passes(&mut self, f: &BaseFilter, c: &mut Candidate) -> bool {
        match f.kind {
            BaseFilterKind::Statement => {
                let v = self.eval(&f.expression, c);
                self.truthy(&v)
            }
            BaseFilterKind::And => f.children.iter().all(|child| self.passes(child, c)),
            BaseFilterKind::Or => f.children.iter().any(|child| self.passes(child, c)),
            BaseFilterKind::Not => !f.children.iter().any(|child| self.passes(child, c)),
        }
    }

    fn columns(&mut self) {
        let tr = self.tr();
        let mut info: HashMap<String, String> = HashMap::new();
        for k in self.index.property_keys().iter() {
            info.insert(query_property_key(&k.key), k.type_name.clone());
        }
        let order = if self.view.order.is_empty() {
            vec!["file.name".to_owned()]
        } else {
            self.view.order.clone()
        };
        for written in &order {
            let id = base_property(written);
            let mut col = Column {
                id: id.clone(),
                sort_key: id.clone(),
                ..Column::default()
            };
            let mut expr = Expression::default();
            let display = self
                .base
                .display_names
                .get(&id)
                .cloned()
                .unwrap_or_default();
            if let Some(key) = id.strip_prefix("note.") {
                col.kind = ColumnKind::Property;
                col.property = key.to_owned();
                col.label = if display.is_empty() {
                    key.to_owned()
                } else {
                    display
                };
                col.type_name = match info.get(&query_property_key(key)) {
                    Some(t) if !t.is_empty() => t.clone(),
                    _ => "text".to_owned(),
                };
                col.editable = col.type_name != "unsupported";
            } else if let Some(rest) = id.strip_prefix("formula.") {
                let name = canonical_key(rest);
                col.kind = ColumnKind::Formula;
                col.label = if display.is_empty() {
                    rest.to_owned()
                } else {
                    display
                };
                for (n, e) in &self.base.formulas {
                    if *n == name {
                        expr = e.clone();
                    }
                }
            } else {
                let builtin = match id.as_str() {
                    "file.name" => Some(ColumnKind::Title),
                    "file.path" => Some(ColumnKind::Path),
                    "file.folder" => Some(ColumnKind::Folder),
                    "file.tags" => Some(ColumnKind::Tags),
                    "file.mtime" => Some(ColumnKind::Modified),
                    "file.size" => Some(ColumnKind::Size),
                    _ => None,
                };
                if let Some(k) = builtin {
                    col.kind = k;
                    col.label = if !display.is_empty() {
                        display
                    } else if k == ColumnKind::Title {
                        messages::file_name(&*tr)
                    } else {
                        messages::column_label(&*tr, k)
                    };
                } else {
                    col.kind = ColumnKind::Formula;
                    col.label = if display.is_empty() {
                        id.clone()
                    } else {
                        display
                    };
                    expr = property_expression(&id);
                }
            }
            self.out.columns.push(col);
            self.ids.push(id);
            self.column_exprs.push(expr);
        }
    }

    fn cells(&mut self, row: &mut Row, c: &mut Candidate) {
        for i in 0..self.out.columns.len() {
            let kind = self.out.columns[i].kind;
            let cell = match kind {
                ColumnKind::Property => {
                    let key = query_property_key(&self.out.columns[i].property);
                    let cell = self.cells.property_cell(row, &key);
                    if self.index.note(&row.path).is_none() {
                        Cell::default() // an attachment has no properties
                    } else {
                        cell
                    }
                }
                ColumnKind::Formula => {
                    let e = self.column_exprs[i].clone();
                    let v = self.eval(&e, c);
                    self.cells.value_cell(&v)
                }
                _ => self.cells.builtin_cell(row, kind),
            };
            row.cells.push(cell);
        }
        if matches!(self.out.kind, ViewKind::Gallery | ViewKind::Board) {
            if !self.view.image.is_empty() {
                let v = self.eval(&property_expression(&base_property(&self.view.image)), c);
                if !v.is_null() {
                    let tr = self.tr();
                    let md = self
                        .cells
                        .evaluator()
                        .to_markdown(&v)
                        .unwrap_or_else(|m| m.text(&*tr));
                    self.cells.cover_from(row, &md);
                }
            }
            if row.cover.is_empty() {
                self.cells.cover(row);
            }
        }
        self.resolve_map_row(row, c);
    }

    fn resolve_map_row(&mut self, row: &mut Row, c: &mut Candidate) {
        let Some(note) = self.index.note(&row.path) else {
            return;
        };
        let map = &self.view.map;
        let has_explicit =
            !map.coordinates.is_empty() || (!map.lat.is_empty() && !map.lon.is_empty());

        let mut coords: Option<Coordinates> = None;

        if self.out.kind == ViewKind::Map || has_explicit {
            if !map.coordinates.is_empty() {
                let expr = property_expression(&base_property(&map.coordinates));
                let val = self.eval(&expr, c);
                let ctx = self.cells.evaluator().context();
                coords = parse_coordinates_dv_value(&val, ctx);
            }
            if coords.is_none() && !map.lat.is_empty() && !map.lon.is_empty() {
                let lat_expr = property_expression(&base_property(&map.lat));
                let lon_expr = property_expression(&base_property(&map.lon));
                let lat_val = self.eval(&lat_expr, c);
                let lon_val = self.eval(&lon_expr, c);
                if let (Some(lat), Some(lon)) = (
                    parse_single_coord_dv_value(&lat_val, true),
                    parse_single_coord_dv_value(&lon_val, false),
                ) {
                    coords = Coordinates::new(lat, lon);
                }
            }
        }

        if coords.is_none() && !has_explicit {
            coords = extract_default_coordinates(&note.frontmatter, &note.properties);
        }

        row.coordinates = coords;

        if self.out.kind == ViewKind::Map {
            if !map.marker_icon.is_empty() {
                let expr = property_expression(&base_property(&map.marker_icon));
                let val = self.eval(&expr, c);
                if !val.is_null() {
                    row.marker_icon = sanitize_marker_icon(&self.plain(&val));
                }
            }
            if !map.marker_color.is_empty() {
                if map.marker_color.trim().starts_with('#') {
                    row.marker_color = sanitize_marker_color(&map.marker_color);
                } else {
                    let expr = property_expression(&base_property(&map.marker_color));
                    let val = self.eval(&expr, c);
                    if !val.is_null() {
                        row.marker_color = sanitize_marker_color(&self.plain(&val));
                    }
                }
            }
        }
    }

    fn compare(&mut self, a: &DvValue, b: &DvValue) -> Ordering {
        compare(a, b, self.cells.evaluator().context()).unwrap_or(Ordering::Equal)
    }

    fn plain(&mut self, v: &DvValue) -> String {
        let tr = self.tr();
        self.cells
            .evaluator()
            .to_plain_text(v)
            .unwrap_or_else(|m| m.text(&*tr))
    }

    fn group_key_of(&mut self, v: &DvValue) -> String {
        match v {
            DvValue::Null => String::new(),
            DvValue::Link(l) => l.path.clone(),
            _ => {
                let t = self.plain(v);
                brulion_text::fold_key(&t)
            }
        }
    }

    fn groups(&mut self, order: &mut Vec<usize>, candidates: &mut [Candidate]) {
        let Some(group_by) = self.view.group_by.clone() else {
            return;
        };
        let tr = self.tr();
        let id = base_property(&group_by.property);
        let expr = property_expression(&id);
        let mut groups: Vec<G> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for &i in order.iter() {
            let v = self.eval(&expr, &mut candidates[i]);
            // A list groups by its items (a note with tags a and b is in both groups).
            // An empty list is no value, as Null is.
            let values: Vec<DvValue> = match v.as_list() {
                Some(l) if !l.is_empty() => l.to_vec(),
                Some(_) => vec![DvValue::Null],
                None => vec![v],
            };
            for item in values {
                let key = self.group_key_of(&item);
                let g = match at.get(&key) {
                    Some(&g) => {
                        // An empty text shares the key of Null: the group is "No value" (its
                        // label and its place, last) whichever note comes first.
                        if item.is_null() {
                            groups[g].value = DvValue::Null;
                        }
                        g
                    }
                    None => {
                        at.insert(key.clone(), groups.len());
                        groups.push(G {
                            key,
                            value: item,
                            members: Vec::new(),
                        });
                        groups.len() - 1
                    }
                };
                // Items equal but for case or diacritics ("Pilne", "pilne") share a group:
                // the note is in it once.
                if groups[g].members.last() != Some(&i) {
                    groups[g].members.push(i);
                }
            }
        }
        // Groups by value (ascending or descending), the one without a value last.
        groups.sort_by(|a, b| {
            if a.value.is_null() != b.value.is_null() {
                return if a.value.is_null() {
                    Ordering::Greater
                } else {
                    Ordering::Less
                };
            }
            let c = self.compare(&a.value, &b.value);
            if group_by.descending { c.reverse() } else { c }
        });
        if let Some(group_order) = &self.view.group_order {
            // Only the groups listed, in that order ("" for the one without a value).
            let mut listed = Vec::new();
            for want in group_order {
                let key = if want.is_empty() || want == "null" {
                    String::new()
                } else {
                    brulion_text::fold_key(want)
                };
                let mut found = None;
                for (gi, g) in groups.iter().enumerate() {
                    if g.key == key {
                        found = Some(gi);
                        break;
                    }
                    if !g.value.is_null() {
                        let v = g.value.clone();
                        if brulion_text::fold_key(&self.plain(&v)) == key {
                            found = Some(gi);
                            break;
                        }
                    }
                }
                if let Some(gi) = found {
                    let g = &groups[gi];
                    listed.push(G {
                        key: g.key.clone(),
                        value: g.value.clone(),
                        members: g.members.clone(),
                    });
                } else if !key.is_empty() {
                    listed.push(G {
                        key: format!("new:{key}"),
                        value: DvValue::string(want.clone()),
                        members: Vec::new(),
                    });
                }
            }
            groups = listed;
        }
        // The column of the group's property; what dropping a card writes.
        self.out.group_column = self.ids.iter().position(|i| *i == id);
        if let Some(key) = id.strip_prefix("note.") {
            self.out.group_kind = "property".to_owned();
            self.out.group_property = key.to_owned();
        } else if self.view.kind == ViewKind::Board {
            self.out.notice = messages::board_without_drops(&*tr);
        }
        // The rows go group by group; each group lists its rows.
        let mut rows_order: Vec<usize> = Vec::new();
        let mut row_of: HashMap<usize, usize> = HashMap::new();
        for g in &groups {
            let mut out = Group {
                key: g.key.clone(),
                label: if g.value.is_null() {
                    messages::no_value(&*tr)
                } else {
                    let v = g.value.clone();
                    self.plain(&v)
                },
                ..Group::default()
            };
            if let DvValue::Link(l) = &g.value {
                let target = self
                    .index
                    .link_target(&l.path, "")
                    .unwrap_or_else(|| l.path.clone());
                out.value = format!("[[{target}]]");
                if let Some(note) = self.index.note(&l.path) {
                    out.label = note.title.clone();
                }
            } else if !g.value.is_null() {
                let v = g.value.clone();
                out.value = self.plain(&v);
            }
            out.droppable = self.out.group_kind == "property";
            for &member in &g.members {
                let r = *row_of.entry(member).or_insert_with(|| {
                    rows_order.push(member);
                    rows_order.len() - 1
                });
                out.rows.push(r);
            }
            self.out.groups.push(out);
        }
        // Rows outside every listed group are not shown.
        *order = rows_order;
    }

    fn summaries(&mut self) {
        let tr = self.tr();
        for (property, name) in &self.view.summaries {
            let Some(column) = self.ids.iter().position(|i| *i == base_property(property)) else {
                continue;
            };
            let function = default_summary(name);
            let custom = self
                .base
                .summaries
                .iter()
                .find(|s| brulion_qt::eq_ignoring_case(&s.0, name));
            let summary_of = |this: &mut Self, rows: &[usize]| -> String {
                if !function.is_empty() {
                    let values: Vec<Value> = rows
                        .iter()
                        .map(|&r| this.out.rows[r].cells[column].value.clone())
                        .collect();
                    return summarize(&function, &values, &*tr, &this.options.time_zone);
                }
                let Some(custom) = custom else {
                    return messages::unknown_summary(&*tr, name);
                };
                // A custom summary: its formula over `values`, the column's values.
                let mut values = Vec::new();
                for &r in rows {
                    let v = &this.out.rows[r].cells[column].value;
                    values.push(match v {
                        Value::Double(d) => DvValue::number(*d),
                        Value::Bool(b) => DvValue::boolean(*b),
                        Value::StringList(l) => {
                            DvValue::list(l.iter().map(|s| DvValue::string(s.clone())).collect())
                                .unwrap_or_default()
                        }
                        _ => {
                            let s = v.to_qstring();
                            match date_from_iso(brulion_qt::left(&s, 10)) {
                                Some(d) if utf16_len(&s) == 10 => DvValue::day(d),
                                _ if v.is_null() => DvValue::Null,
                                _ => DvValue::string(s),
                            }
                        }
                    });
                }
                let bound = vec![(
                    "values".to_owned(),
                    DvValue::list(values).unwrap_or_default(),
                )];
                let e = this.cells.evaluator();
                match e.evaluate(&custom.1, &DvValue::Null, &bound) {
                    Err(m) => m.text(&*tr),
                    Ok(v) => this.plain(&v),
                }
            };
            let all: Vec<usize> = (0..self.out.rows.len()).collect();
            let text = summary_of(self, &all);
            let n = self.out.columns.len();
            let mut group_texts = Vec::new();
            for gi in 0..self.out.groups.len() {
                let rows = self.out.groups[gi].rows.clone();
                group_texts.push(summary_of(self, &rows));
            }
            let col = &mut self.out.columns[column];
            col.summary = if function.is_empty() {
                name.clone()
            } else {
                function.clone()
            };
            col.summary_label = if function.is_empty() {
                name.clone()
            } else {
                summary_label(&function, &*tr)
            };
            col.summary_text = text;
            for (g, t) in self.out.groups.iter_mut().zip(group_texts) {
                while g.summary_texts.len() < n {
                    g.summary_texts.push(String::new());
                }
                g.summary_texts[column] = t;
            }
        }
    }

    fn new_row(&mut self) {
        static IN_FOLDER: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"^file\.inFolder\((?-u:\s)*["']([^"']+)["'](?-u:\s)*\)$"#).expect("regex")
        });
        static HAS_TAG: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"^file\.hasTag\((?-u:\s)*["']([^"']+)["'](?-u:\s)*\)$"#).expect("regex")
        });
        static EQUALS: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r#"^(?:note\.)?([\p{L}\p{N}_-]+)(?-u:\s)*==?=?(?-u:\s)*["']([^"']*)["']$"#)
                .expect("regex")
        });
        let n = &mut self.out.new_row;
        n.possible = true;
        n.folder = self.options.new_pages_folder.clone();
        // The view's own conditions on folders, tags and properties, where they are plain: a
        // top-level statement or an item of a top-level `and`.
        let mut take = |f: &BaseFilter| {
            if f.kind != BaseFilterKind::Statement || utf16_len(&f.statement) > 500 {
                return;
            }
            let s = f.statement.trim();
            if let Some(m) = IN_FOLDER.captures(s) {
                n.folder = m[1].to_owned();
            } else if let Some(t) = HAS_TAG.captures(s) {
                n.tags.push(t[1].to_owned());
            } else if let Some(e) = EQUALS.captures(s)
                && !e[1].starts_with("file")
            {
                n.properties.push((e[1].to_owned(), e[2].to_owned()));
            }
        };
        for f in [&self.base.filters, &self.view.filters]
            .into_iter()
            .flatten()
        {
            if f.kind == BaseFilterKind::And {
                for child in &f.children {
                    take(child);
                }
            } else {
                take(f);
            }
        }
    }

    fn run(mut self) -> Result<ViewResult, String> {
        let tr = self.tr();
        self.out.kind = self.view.kind;
        self.out.rows_type = QueryType::Pages;
        self.out.notice = self.view.notice.clone();
        if self.out.kind == ViewKind::Map {
            self.out.map_default_zoom = self.view.map.default_zoom;
            self.out.map_default_center = self.view.map.default_center;
        }
        if self.out.kind == ViewKind::Board && self.view.group_by.is_none() {
            self.out.kind = ViewKind::Table;
            self.out.notice = messages::board_needs_group(&*tr);
        }
        self.columns();
        // Every file of the notebook: notes and attachments, by path.
        let mut all: Vec<String> = self.index.paths().iter().map(|p| p.to_string()).collect();
        all.extend(self.index.attachments().iter().map(|p| p.to_string()));
        all.sort_by(|a, b| utf16_cmp(a, b));
        all.dedup();
        let mut candidates: Vec<Candidate> = Vec::new();
        for path in all {
            if path == self.options.current_path && path.ends_with(".base") {
                continue; // (a base does not list itself)
            }
            let row = self.cells.evaluator().file(&path);
            let mut c = Candidate {
                path,
                row,
                formulas: DvValue::Null,
            };
            if let Some(f) = &self.base.filters
                && !self.passes(f, &mut c)
            {
                continue;
            }
            if let Some(f) = &self.view.filters
                && !self.passes(f, &mut c)
            {
                continue;
            }
            if !self.error.is_empty() {
                return Err(self.error);
            }
            candidates.push(c);
        }
        if !self.error.is_empty() {
            return Err(self.error);
        }
        // Sort: the view's keys (a missing value last), then the file name.
        let sort_exprs: Vec<Expression> = self
            .view
            .sort
            .iter()
            .map(|s| property_expression(&base_property(&s.property)))
            .collect();
        let mut keys: Vec<Vec<DvValue>> = Vec::with_capacity(candidates.len());
        for c in &mut candidates {
            let mut k = Vec::new();
            for e in &sort_exprs {
                k.push(self.eval(e, c));
            }
            keys.push(k);
        }
        if !self.error.is_empty() {
            return Err(self.error);
        }
        let name_keys: Vec<String> = candidates
            .iter()
            .map(|c| brulion_text::name_sort_key(paths::basename(&c.path)))
            .collect();
        let mut order: Vec<usize> = (0..candidates.len()).collect();
        let descending: Vec<bool> = self.view.sort.iter().map(|s| s.descending).collect();
        order.sort_by(|&a, &b| {
            for k in 0..sort_exprs.len() {
                let (x, y) = (&keys[a][k], &keys[b][k]);
                if x.is_null() != y.is_null() {
                    return if x.is_null() {
                        Ordering::Greater
                    } else {
                        Ordering::Less
                    };
                }
                if x.is_null() {
                    continue;
                }
                let c = self.compare(x, y);
                if c != Ordering::Equal {
                    return if descending[k] { c.reverse() } else { c };
                }
            }
            brulion_text::compare_name_keys(
                &name_keys[a],
                paths::basename(&candidates[a].path),
                &name_keys[b],
                paths::basename(&candidates[b].path),
            )
        });
        self.out.total = order.len();
        let limit = if self.view.limit > 0 {
            self.view.limit.min(MAX_QUERY_LIMIT)
        } else {
            self.options.default_limit
        };
        if order.len() > limit {
            order.truncate(limit);
            self.out.limited = true;
        }
        self.groups(&mut order, &mut candidates);
        // Rows in order (grouped: group by group).
        for i in order {
            let c = &mut candidates[i];
            let mut row = Row {
                path: c.path.clone(),
                title: match self.index.note(&c.path) {
                    Some(n) => n.title.clone(),
                    None => paths::basename(&c.path).to_owned(),
                },
                ..Row::default()
            };
            self.cells(&mut row, c);
            if !self.error.is_empty() {
                return Err(self.error);
            }
            self.out.rows.push(row);
        }
        self.summaries();
        self.new_row();
        Ok(self.out)
    }
}

// ---- YAML write-back ----------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct YLine {
    text: String,
    eol: String,
    indent: usize,
    /// Empty, only blanks, or only a comment.
    blank: bool,
}

fn yaml_lines(yaml: &str) -> Vec<YLine> {
    let b = yaml.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let mut end = start;
        while end < b.len() && b[end] != b'\n' && b[end] != b'\r' {
            end += 1;
        }
        let mut l = YLine {
            text: yaml[start..end].to_owned(),
            ..YLine::default()
        };
        if end < b.len() {
            l.eol = if b[end] == b'\r' && end + 1 < b.len() && b[end + 1] == b'\n' {
                "\r\n".to_owned()
            } else {
                (b[end] as char).to_string()
            };
        }
        l.indent = l.text.bytes().take_while(|&c| c == b' ').count();
        let rest = &l.text[l.indent..];
        l.blank = rest.trim().is_empty() || rest.starts_with('#');
        let eol_len = l.eol.len();
        out.push(l);
        if end >= b.len() {
            break;
        }
        start = end + eol_len;
    }
    out
}

fn join_lines(lines: &[YLine]) -> String {
    let mut out = String::new();
    for l in lines {
        out.push_str(&l.text);
        out.push_str(&l.eol);
    }
    out
}

/// Does the line (from `from`) hold the key `key` of a mapping: `key:` / `"key":`?
fn is_key_line(l: &YLine, from: usize, key: &str) -> bool {
    let mut rest = &l.text[from.min(l.text.len())..];
    if let Some(q) = rest.chars().next().filter(|&c| c == '"' || c == '\'') {
        let Some(close) = rest[1..].find(q).map(|i| i + 1) else {
            return false;
        };
        if &rest[1..close] != key {
            return false;
        }
        rest = &rest[close + 1..];
    } else {
        let Some(r) = rest.strip_prefix(key) else {
            return false;
        };
        rest = r;
    }
    let rest = rest.trim();
    let mut chars = rest.chars();
    chars.next() == Some(':') && chars.next().is_none_or(char::is_whitespace)
}

/// The value after `key:` on a key line ("" for a block value; a comment is no value).
fn inline_value(l: &YLine) -> String {
    let colon = l.text.find(':').map_or(0, |c| c + 1);
    let rest = l.text[colon..].trim();
    if rest.starts_with('#') {
        return String::new();
    }
    rest.to_owned()
}

fn is_dash(l: &YLine) -> bool {
    let rest = &l.text[l.indent..];
    rest.starts_with("- ") || rest == "-"
}

/// Replace (or add) `key`'s value in view `view` of `yaml` by `block` (lines under `key:` at the
/// key's indentation + 2, without line endings; empty: `key: []` — or, `remove`, no key at all).
#[allow(clippy::needless_range_loop)]
fn set_view_key(
    yaml: &str,
    view: usize,
    key: &str,
    block: &[String],
    remove: bool,
) -> Option<String> {
    let mut lines = yaml_lines(yaml);
    let eol = if yaml.contains("\r\n") { "\r\n" } else { "\n" };
    // `views:` at the top level, a block value.
    let views_line = lines
        .iter()
        .position(|l| l.indent == 0 && !l.blank && is_key_line(l, 0, "views"))?;
    if !inline_value(&lines[views_line]).is_empty() {
        return None;
    }
    // Its items: `- ` lines at one indentation.
    let mut seq_indent: Option<usize> = None;
    let mut items = Vec::new();
    let mut end = lines.len();
    for (i, l) in lines.iter().enumerate().skip(views_line + 1) {
        if l.blank {
            continue;
        }
        let dash = is_dash(l);
        let si = match seq_indent {
            Some(s) => s,
            None => {
                if !dash {
                    return None;
                }
                seq_indent = Some(l.indent);
                l.indent
            }
        };
        if l.indent < si || (l.indent == si && !dash) {
            end = i;
            break;
        }
        if l.indent == si && dash {
            items.push(i);
        }
    }
    let seq_indent = seq_indent?;
    if view >= items.len() {
        return None;
    }
    let first = items[view];
    let mut last = if view + 1 < items.len() {
        items[view + 1] - 1
    } else {
        end - 1
    };
    while last > first && lines[last].blank {
        last -= 1;
    }
    // The item's keys start right after "- ".
    let mut key_indent = seq_indent + 1;
    let fb = lines[first].text.as_bytes();
    while key_indent < fb.len() && fb[key_indent] == b' ' {
        key_indent += 1;
    }
    let first_rest = &lines[first].text[key_indent.min(fb.len())..];
    if first_rest.starts_with('{') || first_rest.starts_with('[') {
        return None; // a flow mapping: not edited
    }
    if is_key_line(&lines[first], key_indent, key) {
        return None; // (the key on the item's first line: unusual, not edited)
    }
    let mut key_line = None;
    for i in first + 1..=last {
        let l = &lines[i];
        if !l.blank && l.indent == key_indent && is_key_line(l, key_indent, key) {
            key_line = Some(i);
            break;
        }
        if !l.blank && l.indent < key_indent {
            return None;
        }
    }
    let pad = " ".repeat(key_indent);
    let mut replacement: Vec<YLine> = Vec::new();
    let line_eol = if lines[first].eol.is_empty() {
        eol.to_owned()
    } else {
        lines[first].eol.clone()
    };
    if !remove {
        replacement.push(YLine {
            text: format!("{pad}{key}{}", if block.is_empty() { ": []" } else { ":" }),
            eol: line_eol.clone(),
            ..YLine::default()
        });
        for b in block {
            replacement.push(YLine {
                text: format!("{pad}  {b}"),
                eol: line_eol.clone(),
                ..YLine::default()
            });
        }
    }
    if let Some(key_line) = key_line {
        // The key's value: its line, and lines below it indented deeper (or block items at its
        // indent).
        let mut value_end = key_line;
        for i in key_line + 1..=last {
            let l = &lines[i];
            if l.blank
                || l.indent > key_indent
                || (l.indent == key_indent && l.text[l.indent..].starts_with("- "))
            {
                if !l.blank {
                    value_end = i;
                }
            } else {
                break;
            }
        }
        let kept_eol = lines[value_end].eol.clone();
        lines.drain(key_line..=value_end);
        if let Some(l) = replacement.last_mut() {
            l.eol = kept_eol;
        }
        for (k, r) in replacement.into_iter().enumerate() {
            lines.insert(key_line + k, r);
        }
    } else if !remove {
        // A new key after the item's last line.
        if lines[last].eol.is_empty() {
            lines[last].eol = eol.to_owned();
            if let Some(l) = replacement.last_mut() {
                l.eol.clear();
            }
        }
        for (k, r) in replacement.into_iter().enumerate() {
            lines.insert(last + 1 + k, r);
        }
    }
    Some(join_lines(&lines))
}

/// Did the edit change only `key` of view `view`, to `wanted`?
fn verify_edit(
    before: &str,
    after: &str,
    view: usize,
    key: &str,
    wanted: Option<&[Value]>,
) -> bool {
    let mut a = parse_yaml(before);
    let mut b = parse_yaml(after);
    let va = a.remove("views").map(|v| to_list(&v)).unwrap_or_default();
    let vb = b.remove("views").map(|v| to_list(&v)).unwrap_or_default();
    if a != b || va.len() != vb.len() || view >= va.len() {
        return false;
    }
    for i in 0..va.len() {
        let mut ma = to_map(&va[i]).clone();
        let mut mb = to_map(&vb[i]).clone();
        if i == view {
            let got = mb.remove(key);
            ma.remove(key);
            match wanted {
                Some(w) => {
                    if to_list(got.as_ref().unwrap_or(&Value::Null)) != w {
                        return false;
                    }
                }
                None => {
                    if got.is_some_and(|g| !g.is_null()) {
                        return false;
                    }
                }
            }
        }
        if ma != mb {
            return false;
        }
    }
    true
}

/// `yaml` with view `view`'s `order:` set to `order` (a block list at the view's indentation;
/// added when missing), every other line byte for byte; `None` when the YAML cannot be changed
/// safely (flow-style views, a view that is not a mapping, a result that does not read back).
pub fn set_base_view_order(yaml: &str, view: usize, order: &[String]) -> Option<String> {
    let block: Vec<String> = order
        .iter()
        .map(|id| format!("- {}", scalar_yaml(id)))
        .collect();
    let wanted: Vec<Value> = order.iter().map(|id| Value::String(id.clone())).collect();
    let out = set_view_key(yaml, view, "order", &block, false)?;
    verify_edit(yaml, &out, view, "order", Some(&wanted)).then_some(out)
}

/// The same for `sort:` (a list of { property, direction: ASC | DESC }; an empty list removes it).
pub fn set_base_view_sort(yaml: &str, view: usize, sort: &[BaseSort]) -> Option<String> {
    let mut block = Vec::new();
    let mut wanted = Vec::new();
    for s in sort {
        let direction = if s.descending { "DESC" } else { "ASC" };
        block.push(format!("- property: {}", scalar_yaml(&s.property)));
        block.push(format!("  direction: {direction}"));
        let mut m = BTreeMap::new();
        m.insert("property".to_owned(), Value::String(s.property.clone()));
        m.insert("direction".to_owned(), Value::String(direction.to_owned()));
        wanted.push(Value::Map(m));
    }
    let out = set_view_key(yaml, view, "sort", &block, sort.is_empty())?;
    verify_edit(
        yaml,
        &out,
        view,
        "sort",
        (!sort.is_empty()).then_some(wanted.as_slice()),
    )
    .then_some(out)
}

// ---- reading a base -----------------------------------------------------------------------------

/// `QVariant::toInt(&ok)`.
fn to_int(v: &Value) -> Option<i64> {
    let n = match v {
        Value::Int(n) => *n,
        Value::Bool(b) => i64::from(*b),
        Value::Double(d) if d.is_finite() => d.round() as i64,
        Value::String(s) => return brulion_qt::string_to_i32(s).map(i64::from),
        _ => return None,
    };
    i32::try_from(n).ok().map(i64::from)
}

/// Read a base (`yaml`: a .base file's text or a ```base block's body). A translated message for
/// text that is no YAML mapping or is too large; every other mistake (an expression that does not
/// parse, an unknown view type) is a problem or a notice and the rest still works. A base without
/// views gets one table.
pub fn parse_base(yaml: &str, tr: &dyn Translate) -> Result<Base, String> {
    if utf16_len(yaml) > MAX_BASE_BYTES {
        return Err(messages::not_yaml(tr));
    }
    let mut base = Base::default();
    let data = parse_yaml(yaml);
    if data.is_empty() && !yaml.trim().is_empty() && !yaml.trim().starts_with('#') {
        return Err(messages::not_yaml(tr));
    }
    if let Some(f) = data.get("filters") {
        base.filters = read_filter(f, &mut base.problems, 0, tr);
    }
    let mut formulas = Vec::new();
    for (name, value) in to_map(get(&data, "formulas")) {
        match parse_expression(&text(value), Syntax::Bases) {
            Ok(e) => formulas.push((canonical_key(name), e)),
            Err(m) => base
                .problems
                .push(messages::bad_formula(tr, name, &m.text(tr))),
        }
    }
    base.formulas = order_formulas(&formulas, &mut base.problems, tr);
    for (id, value) in to_map(get(&data, "properties")) {
        let display = text(get(to_map(value), "displayName"));
        if !display.is_empty() {
            base.display_names.insert(base_property(id), display);
        }
    }
    for (name, value) in to_map(get(&data, "summaries")) {
        match parse_expression(&text(value), Syntax::Bases) {
            Ok(e) => base.summaries.push((name.clone(), e)),
            Err(m) => base
                .problems
                .push(messages::bad_formula(tr, name, &m.text(tr))),
        }
    }
    for (i, v) in to_list(get(&data, "views")).iter().enumerate() {
        let v = to_map(v);
        let mut view = BaseView {
            type_name: text(get(v, "type")),
            ..BaseView::default()
        };
        view.kind = kind_of(&view.type_name, &mut view.notice, tr);
        view.name = text(get(v, "name"));
        if view.name.is_empty() {
            view.name = if view.type_name.is_empty() {
                "Table".to_owned()
            } else {
                let mut chars = view.type_name.chars();
                let first = chars.next().expect("not empty");
                if (first as u32) < 0x10000 {
                    brulion_util::unicode::to_upper(&first.to_string()) + chars.as_str()
                } else {
                    view.type_name.clone()
                }
            };
        }
        if let Some(f) = v.get("filters") {
            let mut problems = Vec::new();
            view.filters = read_filter(f, &mut problems, 0, tr);
            for p in problems {
                base.problems.push(messages::bad_view(tr, i + 1, &p));
            }
        }
        match get(v, "order") {
            Value::String(s) => {
                let id = s.trim();
                if !id.is_empty() {
                    view.order.push(id.to_owned());
                }
            }
            other => {
                for o in to_list(other) {
                    let id = text(&o);
                    if !id.is_empty() {
                        view.order.push(id);
                    }
                }
            }
        }
        for s in to_list(get(v, "sort")) {
            if let Some(sort) = read_sort(&s) {
                view.sort.push(sort);
            }
        }
        if let Some(g) = v.get("groupBy") {
            view.group_by = read_sort(g);
        }
        if let Some(g) = v.get("groupOrder") {
            view.group_order = Some(to_list(g).iter().map(text).collect());
        }
        view.limit = match to_int(get(v, "limit")) {
            Some(n) if n > 0 => n as usize,
            _ => 0,
        };
        for (property, name) in to_map(get(v, "summaries")) {
            view.summaries.push((property.clone(), text(name)));
        }
        view.image = text(get(v, "image"));
        view.map = read_map_config(v);
        base.views.push(view);
    }
    if base.views.is_empty() {
        base.views.push(BaseView {
            type_name: "table".to_owned(),
            name: "Table".to_owned(),
            ..BaseView::default()
        });
    }
    Ok(base)
}

/// Run view `view` (0-based; out of range: the first) of `base`. `options.current_path`: the page
/// showing it (`this`) — the .base file itself, or the note embedding it. Rows: every file of the
/// notebook (attachments too, with their file properties) the filters keep.
pub fn run_base(
    base: &Base,
    view: usize,
    index: &VaultIndex,
    options: &ViewOptions,
) -> Result<ViewResult, String> {
    let v = base.views.get(view).unwrap_or(&base.views[0]);
    Runner {
        base,
        view: v,
        index,
        options,
        cells: CellReader::new(index, options),
        out: ViewResult::default(),
        error: String::new(),
        ids: Vec::new(),
        column_exprs: Vec::new(),
    }
    .run()
}

/// The view named `name` (`![[Books.base#Reading]]`, case-insensitive), else 0.
pub fn base_view_named(base: &Base, name: &str) -> usize {
    base.views
        .iter()
        .position(|v| brulion_qt::eq_ignoring_case(&v.name, name.trim()))
        .unwrap_or(0)
}

/// A property id in its full form: "status" -> "note.status"; "file.…", "formula.…", "note.…" kept.
pub fn base_property(id: &str) -> String {
    let t = id.trim();
    if t.starts_with("note.") || t.starts_with("file.") || t.starts_with("formula.") || t == "file"
    {
        t.to_owned()
    } else {
        format!("note.{t}")
    }
}
