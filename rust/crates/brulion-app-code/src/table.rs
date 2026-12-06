//! A CSV or TSV file of the viewer as a table — the port of `CodeFileTable`
//! (`src/app/codefiles/codefiletable.cpp`, docs/CODE-FILES.md "Tables"): the rows of the
//! document's text (`parse_csv` with `table_separator`), at most [`MAX_ROWS`] rows and
//! [`MAX_COLUMNS`] columns, each cell at most [`MAX_CELL_LENGTH`] characters (one line: its line
//! breaks shown as spaces). Read again whenever the document is: [`CodeFileTable::read`].

use brulion_codefiles::table_separator;

use crate::document::CodeFileDocument;
use crate::host::DocServices;
use std::rc::Rc;

pub const MAX_ROWS: usize = 10_000;
pub const MAX_COLUMNS: usize = 200;
pub const MAX_CELL_LENGTH: usize = 500;

/// The table of `text` of the file `path` (pure): its rows as shown, and whether some were left
/// out. No table (a file that is no CSV or TSV): no rows.
pub fn table_of(services: &dyn DocServices, path: &str, text: &str) -> (Vec<Vec<String>>, bool) {
    let first_line = &text[..text.find('\n').unwrap_or(text.len())];
    let Some(separator) = table_separator(path, first_line) else {
        return (Vec::new(), false);
    };
    let mut cut = false;
    let mut rows = services.parse_csv(text, separator);
    if rows.len() > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        cut = true;
    }
    for row in &mut rows {
        if row.len() > MAX_COLUMNS {
            row.truncate(MAX_COLUMNS);
            cut = true;
        }
        for cell in row.iter_mut() {
            *cell = cell.replace(['\r', '\n'], " ");
            if cell.chars().map(char::len_utf16).sum::<usize>() > MAX_CELL_LENGTH {
                *cell = format!("{}…", brulion_qt::left(cell, MAX_CELL_LENGTH));
            }
        }
    }
    (rows, cut)
}

/// What the table tells (`tableChanged`, the model's reset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableEvent {
    /// `modelReset`.
    Reset,
    /// `tableChanged`.
    Changed,
}

/// A table model over a document.
pub struct CodeFileTable {
    services: Rc<dyn DocServices>,
    rows: Vec<Vec<String>>,
    columns: usize,
    available: bool,
    cut: bool,
    events: Vec<TableEvent>,
}

impl std::fmt::Debug for CodeFileTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodeFileTable")
            .field("rows", &self.rows.len())
            .field("columns", &self.columns)
            .finish()
    }
}

impl CodeFileTable {
    pub fn new(services: Rc<dyn DocServices>) -> Self {
        Self {
            services,
            rows: Vec::new(),
            columns: 0,
            available: false,
            cut: false,
            events: Vec::new(),
        }
    }

    /// Reads the table of `document` (call it when the document is set and whenever it has
    /// `Loaded`).
    pub fn read(&mut self, document: Option<&CodeFileDocument>) {
        self.rows.clear();
        self.columns = 0;
        self.cut = false;
        let mut text_path = None;
        if let Some(doc) = document
            && doc.kind() == "text"
            && !doc.truncated()
        {
            // (Its lines joined: the viewer's lines are the file's, line breaks inside quotes too.)
            let lines: Vec<String> = (1..=doc.line_count() as i32)
                .map(|n| doc.line_text(n))
                .collect();
            let path = doc.path();
            let (rows, cut) = table_of(self.services.as_ref(), &path, &lines.join("\n"));
            self.rows = rows;
            self.cut = cut;
            text_path = Some(path);
        }
        self.columns = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        self.available = text_path.is_some_and(|p| table_separator(&p, "").is_some());
        self.events.push(TableEvent::Reset);
        self.events.push(TableEvent::Changed);
    }

    pub fn take_events(&mut self) -> Vec<TableEvent> {
        std::mem::take(&mut self.events)
    }

    /// The document is a table file read whole (a .csv or .tsv).
    pub fn available(&self) -> bool {
        self.available
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    /// More rows or columns than shown.
    pub fn cut(&self) -> bool {
        self.cut
    }

    /// The `display` role of a cell ("" outside the table).
    pub fn display(&self, row: usize, column: usize) -> String {
        self.rows
            .get(row)
            .and_then(|r| r.get(column))
            .cloned()
            .unwrap_or_default()
    }
}
