//! Spreadsheet column mapping for CSV and Airtable imports (`src/app/io/importcsv.cpp`).

use std::collections::{BTreeMap, HashSet};

use brulion_io::csvimport::{
    CsvAnalysis, CsvColumnOptions, CsvColumnType, CsvImportMode, CsvImportOptions,
    csv_attachment_input_path, csv_column_type_from_name, csv_column_type_name,
};
use brulion_io::files::InputFile;
use brulion_qt::simplified;
use brulion_tr::tr;

const MAX_PREVIEW_CELL: usize = 60;

fn short_cell(cell: &str) -> String {
    let s = simplified(cell);
    let chars: Vec<char> = s.chars().collect();
    if chars.len() > MAX_PREVIEW_CELL {
        let mut out: String = chars[..MAX_PREVIEW_CELL - 1].iter().collect();
        out.push('…');
        out
    } else {
        s
    }
}

fn separator_name(c: char) -> String {
    if c == '\t' {
        "tab".to_owned()
    } else {
        c.to_string()
    }
}

/// One column override stored in [`CsvOptionsDraft`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvColumnDraft {
    pub property: String,
    pub kind: String,
}

impl CsvColumnDraft {
    pub fn is_empty(&self) -> bool {
        self.property.is_empty() && (self.kind.is_empty() || self.kind == "auto")
    }
}

/// Dynamic option value accepted by [`CsvOptionsDraft::set_option`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CsvOptionValue {
    Text(String),
    Bool(bool),
    Clear,
}

impl From<&str> for CsvOptionValue {
    fn from(s: &str) -> Self {
        CsvOptionValue::Text(s.to_owned())
    }
}

impl From<String> for CsvOptionValue {
    fn from(s: String) -> Self {
        CsvOptionValue::Text(s)
    }
}

impl From<bool> for CsvOptionValue {
    fn from(b: bool) -> Self {
        CsvOptionValue::Bool(b)
    }
}

/// User-edited CSV/Airtable mapping overrides (mirrors `ImportController::csvOptions` map).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvOptionsDraft {
    pub mode: Option<String>,
    pub encoding: Option<String>,
    pub separator: Option<String>,
    pub header: Option<String>,
    pub title_column: Option<String>,
    pub title_template: Option<String>,
    pub folder_template: Option<String>,
    pub body_column: Option<String>,
    pub list_separator: Option<String>,
    pub base: Option<bool>,
    pub attachments: Option<bool>,
    pub columns: BTreeMap<String, CsvColumnDraft>,
}

impl CsvOptionsDraft {
    pub fn is_empty(&self) -> bool {
        self.mode.is_none()
            && self.encoding.is_none()
            && self.separator.is_none()
            && self.header.is_none()
            && self.title_column.is_none()
            && self.title_template.is_none()
            && self.folder_template.is_none()
            && self.body_column.is_none()
            && self.list_separator.is_none()
            && self.base.is_none()
            && self.attachments.is_none()
            && self.columns.is_empty()
    }

    /// Set or remove one option by its UI key (`"mode"`, `"encoding"`, `"separator"`, `"header"`,
    /// `"titleColumn"`, `"titleTemplate"`, `"folderTemplate"`, `"bodyColumn"`, `"listSeparator"`,
    /// `"base"`, `"attachments"`).
    pub fn set_option(&mut self, key: &str, value: CsvOptionValue) {
        let remove = match &value {
            CsvOptionValue::Clear => true,
            CsvOptionValue::Text(s) => s.is_empty() && key != "bodyColumn",
            CsvOptionValue::Bool(_) => false,
        };
        let text = match &value {
            CsvOptionValue::Text(s) => Some(s.clone()),
            _ => None,
        };
        let flag = match &value {
            CsvOptionValue::Bool(b) => Some(*b),
            _ => None,
        };
        match key {
            "mode" => self.mode = if remove { None } else { text },
            "encoding" => self.encoding = if remove { None } else { text },
            "separator" => self.separator = if remove { None } else { text },
            "header" => self.header = if remove { None } else { text },
            "titleColumn" => self.title_column = if remove { None } else { text },
            "titleTemplate" => self.title_template = if remove { None } else { text },
            "folderTemplate" => self.folder_template = if remove { None } else { text },
            "bodyColumn" => self.body_column = if remove { None } else { text },
            "listSeparator" => self.list_separator = if remove { None } else { text },
            "base" => self.base = if remove { None } else { flag },
            "attachments" => self.attachments = if remove { None } else { flag },
            _ => {}
        }
    }

    /// Set or clear one column's property name and type override (`setCsvColumn`).
    pub fn set_column(&mut self, column: &str, property: &str, kind: &str) {
        let draft = CsvColumnDraft {
            property: property.trim().to_owned(),
            kind: if kind == "auto" {
                String::new()
            } else {
                kind.to_owned()
            },
        };
        if draft.is_empty() {
            self.columns.remove(column);
        } else {
            self.columns.insert(column.to_owned(), draft);
        }
    }

    /// Convert UI option overrides into [`CsvImportOptions`] (`ImportController::csvImportOptions`).
    pub fn to_import_options(&self) -> CsvImportOptions {
        let mut out = CsvImportOptions::default();
        if self.mode.as_deref() == Some("table") {
            out.mode = CsvImportMode::Table;
        }
        if let Some(enc) = &self.encoding {
            out.encoding = enc.clone();
        }
        if let Some(sep) = &self.separator {
            if sep == "tab" || sep == "\t" {
                out.separator = Some('\t');
            } else {
                let mut chars = sep.chars();
                if let (Some(c), None) = (chars.next(), chars.next()) {
                    out.separator = Some(c);
                }
            }
        }
        match self.header.as_deref() {
            Some("yes") => out.header = Some(true),
            Some("no") => out.header = Some(false),
            _ => {}
        }
        if let Some(v) = &self.title_column {
            out.title_column = v.clone();
        }
        if let Some(v) = &self.title_template {
            out.title_template = v.clone();
        }
        if let Some(v) = &self.folder_template {
            out.folder_template = v.clone();
        }
        if let Some(v) = &self.body_column {
            out.body_column = v.clone();
        }
        if let Some(list) = &self.list_separator {
            out.list_separator = if list == "newline" {
                "\n".to_owned()
            } else {
                list.clone()
            };
        }
        if let Some(base) = self.base {
            out.base = base;
        }
        if let Some(attachments) = self.attachments {
            out.attachments = attachments;
        }
        for (name, col) in &self.columns {
            let co = CsvColumnOptions {
                property: col.property.clone(),
                kind: csv_column_type_from_name(&col.kind).unwrap_or(CsvColumnType::Auto),
            };
            out.columns.insert(name.clone(), co);
        }
        out
    }
}

/// One choice in a dropdown (`value` / `text`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvChoice {
    pub value: String,
    pub text: String,
}

/// One file tab in [`CsvMappingView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvFileTab {
    pub index: usize,
    pub text: String,
}

/// One column row in [`CsvFileMappingView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvColumnMappingView {
    pub name: String,
    pub property: String,
    pub chosen_property: String,
    pub kind: String,
    pub type_text: String,
    pub inferred_text: String,
    pub is_title: bool,
    pub is_body: bool,
    pub filled: i32,
    pub sample: String,
}

/// One preview table row in [`CsvFileMappingView`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvPreviewRowView {
    pub title: String,
    pub cells: Vec<String>,
}

/// Analyzed file view inside [`CsvMappingView`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvFileMappingView {
    pub name: String,
    pub path: String,
    pub encoding: String,
    pub encoding_detected: bool,
    pub separator: String,
    pub header: bool,
    pub row_count: i32,
    pub truncated: bool,
    pub title_column: String,
    pub body_column: String,
    pub detected_title: String,
    pub detected_body: String,
    pub columns: Vec<CsvColumnMappingView>,
    pub header_cells: Vec<String>,
    pub rows: Vec<CsvPreviewRowView>,
    pub titles: Vec<String>,
    pub sample_page: String,
}

/// Complete CSV mapping card view model (`ImportController::csvMapping`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvMappingView {
    pub available: bool,
    pub files: Vec<CsvFileTab>,
    pub file_index: usize,
    pub attachments: usize,
    pub downloaded_attachments: usize,
    pub warnings: Vec<String>,
    pub customized: bool,
    pub file: Option<CsvFileMappingView>,
}

/// Dropdown options for column types (`ImportController::csvTypeChoices`).
pub fn csv_type_choices() -> Vec<CsvChoice> {
    vec![
        CsvChoice {
            value: "auto".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Detect"),
        },
        CsvChoice {
            value: "text".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Text"),
        },
        CsvChoice {
            value: "number".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Number"),
        },
        CsvChoice {
            value: "date".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Date"),
        },
        CsvChoice {
            value: "datetime".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Date and time"),
        },
        CsvChoice {
            value: "checkbox".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Checkbox"),
        },
        CsvChoice {
            value: "list".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "List"),
        },
        CsvChoice {
            value: "tags".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Tags"),
        },
        CsvChoice {
            value: "links".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Links to pages"),
        },
        CsvChoice {
            value: "attachments".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Attachments"),
        },
        CsvChoice {
            value: "skip".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Leave out"),
        },
    ]
}

/// Dropdown options for file encodings (`ImportController::csvEncodingChoices`).
pub fn csv_encoding_choices() -> Vec<CsvChoice> {
    let mut out = vec![CsvChoice {
        value: String::new(),
        text: tr!("brulion::ioviews::ImportController", "Detect"),
    }];
    for enc in [
        "utf-8",
        "utf-16le",
        "utf-16be",
        "windows-1250",
        "iso-8859-2",
        "windows-1252",
    ] {
        let text = match enc {
            "windows-1250" => tr!(
                "brulion::ioviews::ImportController",
                "Windows-1250 (Polish Windows)"
            ),
            "iso-8859-2" => tr!("brulion::ioviews::ImportController", "ISO-8859-2 (Latin-2)"),
            "windows-1252" => tr!(
                "brulion::ioviews::ImportController",
                "Windows-1252 (Western)"
            ),
            _ => enc.to_ascii_uppercase(),
        };
        out.push(CsvChoice {
            value: enc.to_owned(),
            text,
        });
    }
    out
}

/// Dropdown options for column separators (`ImportController::csvSeparatorChoices`).
pub fn csv_separator_choices() -> Vec<CsvChoice> {
    vec![
        CsvChoice {
            value: String::new(),
            text: tr!("brulion::ioviews::ImportController", "Detect"),
        },
        CsvChoice {
            value: ",".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Comma ,"),
        },
        CsvChoice {
            value: ";".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Semicolon ;"),
        },
        CsvChoice {
            value: "tab".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Tab"),
        },
        CsvChoice {
            value: "|".to_owned(),
            text: tr!("brulion::ioviews::ImportController", "Vertical bar |"),
        },
    ]
}

/// Dropdown options for the title column of the active CSV file.
pub fn csv_title_choices(mapping: &CsvMappingView) -> Vec<CsvChoice> {
    let mut out = Vec::new();
    let detected = mapping
        .file
        .as_ref()
        .map_or("", |f| f.detected_title.as_str());
    out.push(CsvChoice {
        value: String::new(),
        text: if detected.is_empty() {
            tr!("brulion::ioviews::ImportController", "Detect")
        } else {
            tr!(
                "brulion::ioviews::ImportController",
                "Detect (%1)",
                detected
            )
        },
    });
    if let Some(file) = &mapping.file {
        for col in &file.columns {
            out.push(CsvChoice {
                value: col.name.clone(),
                text: col.name.clone(),
            });
        }
    }
    out
}

/// Dropdown options for the body column of the active CSV file.
pub fn csv_body_choices(mapping: &CsvMappingView) -> Vec<CsvChoice> {
    let mut out = Vec::new();
    let detected = mapping
        .file
        .as_ref()
        .map_or("", |f| f.detected_body.as_str());
    out.push(CsvChoice {
        value: String::new(),
        text: if detected.is_empty() {
            tr!("brulion::ioviews::ImportController", "Detect (none)")
        } else {
            tr!(
                "brulion::ioviews::ImportController",
                "Detect (%1)",
                detected
            )
        },
    });
    out.push(CsvChoice {
        value: "-".to_owned(),
        text: tr!(
            "brulion::ioviews::ImportController",
            "None: every column is a property"
        ),
    });
    if let Some(file) = &mapping.file {
        for col in &file.columns {
            out.push(CsvChoice {
                value: col.name.clone(),
                text: col.name.clone(),
            });
        }
    }
    out
}

/// Pending remote attachments referenced by CSV cells that are not yet present in `input`.
pub fn pending_csv_attachments(
    input: &[InputFile],
    analysis: &CsvAnalysis,
) -> Vec<(String, String)> {
    let have: HashSet<&str> = input.iter().map(|f| f.path.as_str()).collect();
    let mut out = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for file in &analysis.files {
        for att in &file.attachments {
            if !seen.insert(att.url.as_str()) {
                continue;
            }
            let path = csv_attachment_input_path(&att.url, &att.name);
            if have.contains(path.as_str()) {
                continue;
            }
            out.push((att.url.clone(), att.name.clone()));
        }
    }
    out
}

/// Build the [`CsvMappingView`] from the current analysis, options, and input files.
pub fn build_csv_mapping_view(
    effective_id: &str,
    input: &[InputFile],
    analysis: &CsvAnalysis,
    options: &CsvOptionsDraft,
    file_index: &mut usize,
) -> CsvMappingView {
    let is_csv = effective_id == "csv" || effective_id == "airtable";
    if *file_index >= analysis.files.len() {
        *file_index = 0;
    }

    let have: HashSet<&str> = input.iter().map(|f| f.path.as_str()).collect();
    let mut files = Vec::with_capacity(analysis.files.len());
    let mut attachments = 0usize;
    let mut downloaded_attachments = 0usize;
    for (i, f) in analysis.files.iter().enumerate() {
        files.push(CsvFileTab {
            index: i,
            text: f.name.clone(),
        });
        for att in &f.attachments {
            attachments += 1;
            let path = csv_attachment_input_path(&att.url, &att.name);
            if have.contains(path.as_str()) {
                downloaded_attachments += 1;
            }
        }
    }

    let file = if !analysis.files.is_empty() {
        let f = &analysis.files[*file_index];
        let type_choices = csv_type_choices();
        let type_text = |kind: CsvColumnType| -> String {
            let name = csv_column_type_name(kind);
            type_choices
                .iter()
                .find(|c| c.value == name)
                .map_or_else(|| name.to_owned(), |c| c.text.clone())
        };
        let mut columns = Vec::with_capacity(f.columns.len());
        let mut header_cells = Vec::with_capacity(f.columns.len());
        for c in &f.columns {
            let own = options.columns.get(&c.name);
            let chosen_property = own.map_or_else(String::new, |o| o.property.clone());
            let kind = own
                .map(|o| o.kind.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("auto")
                .to_owned();
            columns.push(CsvColumnMappingView {
                name: c.name.clone(),
                property: c.property.clone(),
                chosen_property,
                kind,
                type_text: type_text(c.kind),
                inferred_text: type_text(c.inferred),
                is_title: c.name == f.title_column,
                is_body: c.name == f.body_column,
                filled: c.filled,
                sample: c.sample.clone(),
            });
            header_cells.push(short_cell(&c.name));
        }

        let mut rows = Vec::with_capacity(f.rows.len());
        for (r, row) in f.rows.iter().enumerate() {
            let cells = row.iter().map(|cell| short_cell(cell)).collect();
            let title = f.titles.get(r).cloned().unwrap_or_default();
            rows.push(CsvPreviewRowView { title, cells });
        }

        let explicit_title = options.title_column.as_deref().unwrap_or("");
        let explicit_body = options.body_column.as_deref().unwrap_or("");
        Some(CsvFileMappingView {
            name: f.name.clone(),
            path: f.path.clone(),
            encoding: f.encoding.clone(),
            encoding_detected: f.encoding_detected,
            separator: separator_name(f.separator),
            header: f.header,
            row_count: f.row_count,
            truncated: f.truncated,
            title_column: f.title_column.clone(),
            body_column: f.body_column.clone(),
            detected_title: if explicit_title.is_empty() {
                f.title_column.clone()
            } else {
                String::new()
            },
            detected_body: if explicit_body.is_empty() {
                f.body_column.clone()
            } else {
                String::new()
            },
            columns,
            header_cells,
            rows,
            titles: f.titles.clone(),
            sample_page: f.sample_page.clone(),
        })
    } else {
        None
    };

    CsvMappingView {
        available: is_csv && !analysis.files.is_empty(),
        files,
        file_index: *file_index,
        attachments,
        downloaded_attachments,
        warnings: analysis.warnings.clone(),
        customized: !options.is_empty(),
        file,
    }
}
