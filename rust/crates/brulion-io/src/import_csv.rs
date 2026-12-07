//! CSV and Airtable importers (docs/IMPORT.md "CSV and Airtable"): spreadsheets as pages with
//! properties — one page per row with the columns as typed frontmatter properties and an Obsidian
//! base showing them as a table, or one page with the whole table (`csvmap` has the mapping).
//! Airtable adds its export's specifics: attachments "photo.jpg (https://…)" (downloaded into the
//! input beforehand, see [`csv_attachment_input_path`](crate::csvimport::csv_attachment_input_path),
//! else linked), "checked" checkboxes, linked records as links to the rows' pages, and the bundle
//! of Brulion's Airtable download (`import_csv.cpp`).

use std::collections::HashMap;
use std::sync::LazyLock;

use brulion_qt::{number_g, simplified};
use brulion_qtjson::{Object, Value as Json};
use brulion_text::decode_text;
use brulion_tr::tr;
use brulion_util::paths;
use regex::Regex;

use crate::csvimport::{
    CsvColumnType, CsvFlavor, CsvImportOptions, MAX_CSV_IMPORT_CELL_LENGTH, MAX_CSV_IMPORT_COLUMNS,
    MAX_CSV_IMPORT_ROWS, looks_like_csv,
};
use crate::csvmap::{CsvColumnPlan, CsvData, CsvFilePlan, import_csv_plans, plan_csv, plan_data};
use crate::files::InputFile;
use crate::importer::{ImportOptions, ImportResult, Importer};
use crate::importutil::{ImportContext, any_path, page_segment};
use brulion_util::strings::{cut_length, utf16_len};

/// A list cell of the bundle: its items joined by a character no value has.
const BUNDLE_LIST_SEPARATOR: char = '\u{1F}';

fn is_airtable_bundle(o: &Object) -> bool {
    o.value("brulion").to_qstring() == "airtable-export" && o.value("bases").is_array()
}

fn is_note_file(path: &str) -> bool {
    let ext = paths::extension(path);
    paths::is_markdown(path) || matches!(ext.as_str(), ".html" | ".htm" | ".enex")
}

/// The header of a Todoist template ("TYPE,CONTENT,…"): the Todoist importer's.
fn is_todoist_template(data: &[u8]) -> bool {
    let head = data[..data.len().min(200)]
        .trim_ascii()
        .to_ascii_uppercase();
    head.starts_with(b"TYPE,CONTENT")
        || head.starts_with(b"\xEF\xBB\xBFTYPE,CONTENT")
        || head.starts_with(b"TYPE;CONTENT")
        || head.starts_with(b"\"TYPE\",\"CONTENT\"")
}

/// Notion's database exports carry a 32-character id in the name ("Tasks 0123…cdef.csv").
fn has_notion_id(path: &str) -> bool {
    static ID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)[ _-][0-9a-f]{32}(?:_all)?\.csv$").expect("valid"));
    ID.is_match(path)
}

/// How sure is it an Airtable CSV export: its attachment addresses or its file name.
fn airtable_csv_score(file: &InputFile) -> i32 {
    static URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\((https://(?:dl\.airtable\.com|[a-z0-9-]+\.airtableusercontent\.com)/[^ \t\n\x0B\x0C\r)]+)\)",
        )
        .expect("valid")
    });
    if brulion_qt::contains_ignoring_case(paths::basename(&file.path), "-Grid view") {
        return 85;
    }
    let head = decode_text(&file.data[..file.data.len().min(256 * 1024)]);
    if URL.is_match(&head) { 90 } else { 0 }
}

struct CsvImporter;

impl Importer for CsvImporter {
    fn id(&self) -> &str {
        "csv"
    }
    fn name(&self) -> String {
        "CSV".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.csv", "*.tsv", "*.zip"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        let (mut csv, mut notes) = (0, 0);
        for f in files {
            if f.path.starts_with("_attachments/") {
                continue;
            }
            if looks_like_csv(f) {
                if has_notion_id(&f.path) || is_todoist_template(&f.data) {
                    return 0;
                }
                csv += 1;
            } else if is_note_file(&f.path) {
                notes += 1;
            }
        }
        if csv == 0 {
            return 0;
        }
        if notes > 0 { 5 } else { 55 }
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let mut warnings = Vec::new();
        let plans = plan_csv(files, &options.csv, CsvFlavor::Generic, &mut warnings);
        for w in &warnings {
            ctx.warn(w);
        }
        if plans.is_empty() {
            ctx.warn(&tr!("IoMessages", "No CSV file with rows was found."));
            return ctx.take();
        }
        import_csv_plans(&plans, &options.csv, &mut ctx, files, "");
        ctx.take()
    }
}

/// A value of the Airtable API as cell text: lists joined by [`BUNDLE_LIST_SEPARATOR`],
/// attachments as "name (url)", collaborators by name, linked records by the titles of their rows.
fn api_cell_text(v: &Json, kind: &str, record_titles: &HashMap<String, String>) -> String {
    let join_list = |items: &[Json]| -> String {
        let parts: Vec<String> = items
            .iter()
            .map(|item| api_cell_text(item, "", record_titles).trim().to_owned())
            .filter(|t| !t.is_empty())
            .collect();
        parts.join(&BUNDLE_LIST_SEPARATOR.to_string())
    };
    if kind == "multipleRecordLinks" {
        let mut titles: Vec<String> = Vec::new();
        for item in v.items() {
            let id = if item.is_object() {
                item.get("id").to_qstring()
            } else {
                item.to_qstring()
            };
            let fallback = if item.is_object() {
                item.get("name").to_qstring()
            } else {
                String::new()
            };
            let title = record_titles.get(&id).cloned().unwrap_or(fallback);
            if !title.trim().is_empty() {
                titles.push(simplified(&title));
            }
        }
        return titles.join(&BUNDLE_LIST_SEPARATOR.to_string());
    }
    if kind == "multipleAttachments" {
        let mut refs: Vec<String> = Vec::new();
        for item in v.items() {
            let url = item.get("url").to_qstring();
            if url.is_empty() {
                continue;
            }
            let mut name = simplified(&item.get("filename").to_qstring());
            name.retain(|c| c != '(' && c != ')');
            refs.push(format!(
                "{} ({url})",
                if name.is_empty() { "attachment" } else { &name }
            ));
        }
        return refs.join(", ");
    }
    match v {
        Json::String(s) => s.as_str().to_owned(),
        Json::Integer(_) | Json::Double(_) => {
            let d = v.to_double();
            if d == d.floor() && d.abs() < 1e15 {
                (d as i64).to_string()
            } else {
                number_g(d, 15)
            }
        }
        Json::Bool(b) => if *b { "true" } else { "false" }.to_owned(),
        Json::Array(a) => join_list(a),
        Json::Object(o) => {
            // Collaborators {id, email, name}; AI text {state, value}; buttons {label, url}; errors.
            if o.contains_key("name") {
                return o.value("name").to_qstring();
            }
            if o.contains_key("value") {
                return api_cell_text(o.value("value"), "", record_titles);
            }
            if o.contains_key("label") {
                return o.value("label").to_qstring();
            }
            if o.contains_key("email") {
                return o.value("email").to_qstring();
            }
            String::new()
        }
        _ => String::new(),
    }
}

/// The column plan of an Airtable field type (`None` for types left to inference).
fn field_plan(field: &Json) -> Option<CsvColumnPlan> {
    let kind = field.get("type").to_qstring();
    let mut p = CsvColumnPlan {
        list_separator: BUNDLE_LIST_SEPARATOR.to_string(),
        ..CsvColumnPlan::default()
    };
    let set = |p: &mut CsvColumnPlan, t: CsvColumnType| {
        p.inferred = t;
        p.kind = t;
    };
    match kind.as_str() {
        "number" | "currency" | "percent" | "rating" | "count" | "autoNumber" | "duration" => {
            set(&mut p, CsvColumnType::Number)
        }
        "checkbox" => set(&mut p, CsvColumnType::Checkbox),
        "date" => set(&mut p, CsvColumnType::Date),
        "dateTime" | "createdTime" | "lastModifiedTime" => set(&mut p, CsvColumnType::DateTime),
        "multipleSelects" => set(&mut p, CsvColumnType::List),
        "multipleRecordLinks" => set(&mut p, CsvColumnType::Links),
        "multipleAttachments" => {
            p.attachments = true;
            p.list_separator = ", ".to_owned();
            set(&mut p, CsvColumnType::Attachments);
        }
        "multipleCollaborators" | "multipleLookupValues" => set(&mut p, CsvColumnType::List),
        "button" => set(&mut p, CsvColumnType::Skip),
        "singleLineText" | "email" | "url" | "phoneNumber" | "singleSelect" | "multilineText"
        | "richText" | "singleCollaborator" | "createdBy" | "lastModifiedBy" | "barcode"
        | "aiText" => set(&mut p, CsvColumnType::Text),
        _ => return None, // formula, rollup, lookup …: inferred from the values
    }
    Some(p)
}

fn primary_field_name(table: &Json) -> String {
    let primary_id = table.get("primaryFieldId").to_qstring();
    let fields = table.get("fields");
    for f in fields.items() {
        if f.get("id").to_qstring() == primary_id {
            return f.get("name").to_qstring();
        }
    }
    fields.at(0).get("name").to_qstring()
}

/// The tables of a download as plans: field types decide the columns' types, linked records name
/// the rows they link to.
fn bundle_plans(
    bundle: &Json,
    options: &CsvImportOptions,
    warnings: &mut Vec<String>,
) -> Vec<CsvFilePlan> {
    let mut out = Vec::new();
    let bases = bundle.get("bases");
    // Every record's title (its primary field), for the links of other tables.
    let mut record_titles: HashMap<String, String> = HashMap::new();
    for b in bases.items() {
        for table in b.get("tables").items() {
            let primary = primary_field_name(table);
            for record in table.get("records").items() {
                let title = simplified(&api_cell_text(
                    record.get("fields").get(&primary),
                    "",
                    &HashMap::new(),
                ));
                record_titles.insert(record.get("id").to_qstring(), title);
            }
        }
    }
    let table_count: usize = bases
        .items()
        .iter()
        .map(|b| b.get("tables").items().len())
        .sum();
    for b in bases.items() {
        let base_name = simplified(&b.get("name").to_qstring());
        for table in b.get("tables").items() {
            let mut data = CsvData {
                name: simplified(&table.get("name").to_qstring()),
                ..CsvData::default()
            };
            if data.name.is_empty() {
                data.name = "Table".to_owned();
            }
            data.path = if base_name.is_empty() {
                data.name.clone()
            } else {
                format!("{base_name}/{}", data.name)
            };
            let primary = primary_field_name(table);
            let mut fixed: HashMap<String, CsvColumnPlan> = HashMap::new();
            let mut types: HashMap<String, String> = HashMap::new();
            for field in table.get("fields").items() {
                let name = field.get("name").to_qstring();
                if name.is_empty()
                    || data.columns.contains(&name)
                    || data.columns.len() >= MAX_CSV_IMPORT_COLUMNS
                {
                    continue;
                }
                data.columns.push(name.clone());
                types.insert(name.clone(), field.get("type").to_qstring());
                if let Some(mut plan) = field_plan(field) {
                    plan.primary = name == primary;
                    fixed.insert(name, plan);
                } else if name == primary {
                    fixed.insert(
                        name,
                        CsvColumnPlan {
                            primary: true,
                            ..CsvColumnPlan::default()
                        },
                    );
                }
            }
            for r in table.get("records").items() {
                if data.rows.len() >= MAX_CSV_IMPORT_ROWS {
                    data.truncated = true;
                    break;
                }
                let fields = r.get("fields");
                let mut row: Vec<String> = Vec::new();
                for c in &data.columns {
                    let mut cell = api_cell_text(
                        fields.get(c),
                        types.get(c).map_or("", String::as_str),
                        &record_titles,
                    );
                    if utf16_len(&cell) > MAX_CSV_IMPORT_CELL_LENGTH {
                        cell.truncate(cut_length(&cell, MAX_CSV_IMPORT_CELL_LENGTH));
                        data.truncated = true;
                    }
                    row.push(cell);
                }
                data.rows.push(row);
            }
            let Some(mut plan) = plan_data(data, options, CsvFlavor::Airtable, warnings, &fixed)
            else {
                continue;
            };
            // Folders: <base>/<table> when there are several tables.
            if table_count > 1 {
                plan.folder = if bases.items().len() > 1 && !base_name.is_empty() {
                    format!(
                        "{}/{}",
                        page_segment(&base_name),
                        page_segment(&plan.data.name)
                    )
                } else {
                    page_segment(&plan.data.name)
                };
            }
            out.push(plan);
        }
    }
    out
}

struct AirtableImporter;

impl Importer for AirtableImporter {
    fn id(&self) -> &str {
        "airtable"
    }
    fn name(&self) -> String {
        "Airtable".to_owned()
    }
    fn file_types(&self) -> Vec<String> {
        ["*.csv", "*.json", "*.zip"].map(String::from).to_vec()
    }

    fn detect(&self, files: &[InputFile]) -> i32 {
        let mut best = 0;
        let mut checked = 0;
        for f in files {
            if f.path.starts_with("_attachments/") {
                continue;
            }
            if paths::extension(&f.path) == ".json"
                && f.data.windows(15).any(|w| w == b"airtable-export")
                && let Ok(doc) = brulion_qtjson::parse(&f.data)
                && is_airtable_bundle(&doc.to_object())
            {
                return 95;
            }
            if looks_like_csv(f) && !has_notion_id(&f.path) {
                checked += 1;
                if checked <= 20 {
                    best = best.max(airtable_csv_score(f));
                }
            }
        }
        if best > 0 && any_path(files, &is_note_file) {
            return 10;
        }
        best
    }

    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult {
        let mut ctx = ImportContext::new(options, &self.name());
        let mut warnings = Vec::new();
        let mut plans = plan_csv(files, &options.csv, CsvFlavor::Airtable, &mut warnings);
        for f in files {
            if paths::extension(&f.path) != ".json" || f.path.starts_with("_attachments/") {
                continue;
            }
            match brulion_qtjson::parse(&f.data) {
                Ok(doc) if is_airtable_bundle(&doc.to_object()) => {
                    plans.extend(bundle_plans(&doc, &options.csv, &mut warnings));
                }
                _ => warnings.push(tr!(
                    "IoMessages",
                    "“%1” is not an Airtable download and was skipped.",
                    f.path
                )),
            }
        }
        for w in &warnings {
            ctx.warn(w);
        }
        if plans.is_empty() {
            ctx.warn(&tr!(
                "IoMessages",
                "No Airtable table with records was found."
            ));
            return ctx.take();
        }
        import_csv_plans(&plans, &options.csv, &mut ctx, files, &self.name());
        ctx.take()
    }
}

pub fn make_csv_importer() -> Box<dyn Importer> {
    Box::new(CsvImporter)
}

pub fn make_airtable_importer() -> Box<dyn Importer> {
    Box::new(AirtableImporter)
}
