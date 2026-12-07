//! CSV as pages with properties (docs/IMPORT.md "CSV and Airtable"): the types of
//! `csvimport.h` — the mapping of a spreadsheet's columns to frontmatter properties that the "csv"
//! and "airtable" importers use, and the analysis the import screen and `brulion-cli import` show
//! before anything is written.
//!
//! Part A ports the data types only, because [`crate::importer::ImportOptions`] holds the
//! [`CsvImportOptions`]; part B adds the functions of `csvimport.cpp` (`analyze_csv`,
//! `looks_like_csv`, `csv_attachment_input_path`, `parse_attachment_cell`, `csv_cell_value`) to this
//! module.

use std::collections::HashMap;

pub const MAX_CSV_IMPORT_ROWS: usize = 100_000;
pub const MAX_CSV_IMPORT_COLUMNS: usize = 200;
pub const MAX_CSV_IMPORT_CELL_LENGTH: usize = 100_000;
/// Rows of the analysis' preview.
pub const CSV_PREVIEW_ROWS: usize = 8;

/// What a column becomes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CsvColumnType {
    /// Inferred from the values (the analysis says what).
    #[default]
    Auto,
    /// A text property.
    Text,
    /// A number property ("1 234,50" → 1234.5).
    Number,
    /// A date property (yyyy-MM-dd).
    Date,
    /// A date-time property (yyyy-MM-ddTHH:mm, wall-clock time).
    DateTime,
    /// true / false.
    Checkbox,
    /// A list, split by the list separator.
    List,
    /// Added to `tags` (each value a tag, split by the list separator).
    Tags,
    /// A list of wiki links "[[Title]]" (split by the list separator).
    Links,
    /// Left out.
    Skip,
    /// Attachments "photo.jpg (https://…)" (Airtable): links to the files (embedded in the page when
    /// they are pictures) when the files are in the input, else their web addresses.
    Attachments,
}

/// "auto", "text", "number", "date", "datetime", "checkbox", "list", "tags", "links", "skip",
/// "attachments".
pub fn csv_column_type_name(kind: CsvColumnType) -> &'static str {
    match kind {
        CsvColumnType::Auto => "auto",
        CsvColumnType::Text => "text",
        CsvColumnType::Number => "number",
        CsvColumnType::Date => "date",
        CsvColumnType::DateTime => "datetime",
        CsvColumnType::Checkbox => "checkbox",
        CsvColumnType::List => "list",
        CsvColumnType::Tags => "tags",
        CsvColumnType::Links => "links",
        CsvColumnType::Skip => "skip",
        CsvColumnType::Attachments => "attachments",
    }
}

/// The type named by [`csv_column_type_name`] (any letter case), `None` for another name.
pub fn csv_column_type_from_name(name: &str) -> Option<CsvColumnType> {
    const ALL: [CsvColumnType; 11] = [
        CsvColumnType::Auto,
        CsvColumnType::Text,
        CsvColumnType::Number,
        CsvColumnType::Date,
        CsvColumnType::DateTime,
        CsvColumnType::Checkbox,
        CsvColumnType::List,
        CsvColumnType::Tags,
        CsvColumnType::Links,
        CsvColumnType::Skip,
        CsvColumnType::Attachments,
    ];
    ALL.into_iter()
        .find(|&t| csv_column_type_name(t).eq_ignore_ascii_case(name))
}

/// The user's choice for one column (by its header text).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvColumnOptions {
    /// Frontmatter key; empty: from the header.
    pub property: String,
    /// Auto: inferred.
    pub kind: CsvColumnType,
}

/// How a CSV is imported.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CsvImportMode {
    /// One page per row, the columns as properties.
    #[default]
    Pages,
    /// One page per file with the whole table.
    Table,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvImportOptions {
    pub mode: CsvImportMode,
    /// "" = detected; else "utf-8", "utf-16le", "utf-16be", "windows-1250", "windows-1252" or
    /// "iso-8859-2" (`brulion_text::encoding_from_name`: also "cp1250", "latin2" …).
    pub encoding: String,
    /// `None`: detected.
    pub separator: Option<char>,
    /// `None`: detected.
    pub header: Option<bool>,
    /// The column naming the page (its header text); empty: Name, Title, Nazwa, Tytuł … or the
    /// first column with distinct values. Ignored when `title_template` is set.
    pub title_column: String,
    /// "{{Name}} – {{Date}}": `{{Column}}` is a cell (header text, any letter case), `{{row}}` the
    /// row's number; overrides `title_column`.
    pub title_template: String,
    /// Folder of the page under the import folder, e.g. "{{Category}}/{{Subcategory}}" (empty: none).
    pub folder_template: String,
    /// The column that becomes the page's text; "" = detected (a long text column named Notes,
    /// Description, Notatki, Opis …), "-" = none.
    pub body_column: String,
    /// Separator of list, tag and link cells; empty: detected per column (", " ";" "|" newline).
    pub list_separator: String,
    /// By header text.
    pub columns: HashMap<String, CsvColumnOptions>,
    /// Pages mode: an Obsidian base (`<name>.base`) showing the imported pages as a table.
    pub base: bool,
    /// Pages mode: cells with web addresses of attachments ("photo.jpg (https://…)", Airtable)
    /// become embedded attachments when the file is in the input (downloaded beforehand, see
    /// `csv_attachment_input_path`); else links.
    pub attachments: bool,
}

impl Default for CsvImportOptions {
    fn default() -> Self {
        CsvImportOptions {
            mode: CsvImportMode::Pages,
            encoding: String::new(),
            separator: None,
            header: None,
            title_column: String::new(),
            title_template: String::new(),
            folder_template: String::new(),
            body_column: String::new(),
            list_separator: String::new(),
            columns: HashMap::new(),
            base: true,
            attachments: true,
        }
    }
}

/// One attachment cell entry: Airtable writes "photo.jpg (https://dl.airtable.com/…)", several
/// separated by ", ".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvAttachmentRef {
    pub name: String,
    pub url: String,
}

/// One column as analysed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvColumnInfo {
    /// Header text (or "Column 3" without a header row).
    pub name: String,
    /// The frontmatter key used.
    pub property: String,
    pub inferred: CsvColumnType,
    /// What is used (the choice or the inferred type).
    pub kind: CsvColumnType,
    /// For List / Tags / Links.
    pub list_separator: String,
    /// Holds attachment cells ("name (https://…)").
    pub attachments: bool,
    /// Non-empty cells.
    pub filled: i32,
    /// The first non-empty cell (shortened).
    pub sample: String,
}

/// One CSV file as analysed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsvFileAnalysis {
    /// As in the input.
    pub path: String,
    /// The file name without ".csv" ("Książki").
    pub name: String,
    /// The one used (`brulion_text::encoding_name`).
    pub encoding: String,
    pub encoding_detected: bool,
    pub separator: char,
    pub header: bool,
    pub columns: Vec<CsvColumnInfo>,
    /// The first [`CSV_PREVIEW_ROWS`] rows (cells as read).
    pub rows: Vec<Vec<String>>,
    pub row_count: i32,
    /// The column naming the pages ("" with a template).
    pub title_column: String,
    /// "" when none.
    pub body_column: String,
    /// Titles of the preview rows as the pages will be named.
    pub titles: Vec<String>,
    /// The first row's page as it will be written (Pages mode), or the table page (Table mode) —
    /// shortened.
    pub sample_page: String,
    /// The attachment cells' files (Pages mode with `attachments`), each address once.
    pub attachments: Vec<CsvAttachmentRef>,
    /// Rows, columns or cells over the bounds were left out.
    pub truncated: bool,
}

impl Default for CsvFileAnalysis {
    fn default() -> Self {
        CsvFileAnalysis {
            path: String::new(),
            name: String::new(),
            encoding: "utf-8".to_owned(),
            encoding_detected: true,
            separator: ',',
            header: true,
            columns: Vec::new(),
            rows: Vec::new(),
            row_count: 0,
            title_column: String::new(),
            body_column: String::new(),
            titles: Vec::new(),
            sample_page: String::new(),
            attachments: Vec::new(),
            truncated: false,
        }
    }
}

/// The analysis of the CSV files of an input.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvAnalysis {
    pub files: Vec<CsvFileAnalysis>,
    pub warnings: Vec<String>,
}

/// The kind of spreadsheet export (the importer).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CsvFlavor {
    /// "csv".
    #[default]
    Generic,
    /// "airtable": attachments "name (url)", "checked", linked records.
    Airtable,
}

pub use crate::csvmap::{
    analyze_csv, csv_attachment_input_path, csv_cell_value, looks_like_csv, parse_attachment_cell,
};
