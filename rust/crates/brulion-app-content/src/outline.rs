//! The headings of the page being edited (`outlinemodel.h/.cpp`; the side panel's "Outline"),
//! live from the block editor's list model: any [`OutlineSource`] with a heading level and a plain
//! text per row. Edits show up at once, without waiting for the save; a change of other roles only
//! (html rendered again, selection, folds) changes nothing.
//!
//! Roles: `row` (the row in the source: `revealRow`), `level` (1–6), `depth` (the level relative
//! to the shallowest heading: 0 …), `text` (plain), `line` (first line in the file, -1 when
//! unknown).

use std::rc::Rc;

use crate::events::{ListView, ModelEvent, Roles};
use crate::listcore::ListCore;

pub const ROLES: &[&str] = &["row", "level", "depth", "text", "line"];

/// What the outline reads of a model of blocks.
pub trait OutlineSource {
    fn row_count(&self) -> usize;
    /// The row's `headingLevel` (0 for no heading).
    fn heading_level(&self, row: usize) -> i64;
    /// The row's `plainText`.
    fn plain_text(&self, row: usize) -> String;
    /// The row's `view` ("heading" …); `None` when the source has no such role.
    fn view(&self, _row: usize) -> Option<String> {
        None
    }
    /// The row's `line`; `None` when the source has no such role.
    fn line(&self, _row: usize) -> Option<i64> {
        None
    }
}

/// The roles of the source a `dataChanged` can name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceRole {
    HeadingLevel,
    PlainText,
    View,
    Line,
    /// Any other role.
    Other,
}

/// A row: a heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
    /// The row in the source.
    pub row: usize,
    pub level: i64,
    pub depth: i64,
    pub text: String,
    pub line: i64,
}

impl std::fmt::Debug for dyn OutlineSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OutlineSource({} rows)", self.row_count())
    }
}

#[derive(Debug, Default)]
pub struct OutlineModel {
    core: ListCore,
    source: Option<Rc<dyn OutlineSource>>,
    rows: Vec<OutlineEntry>,
    /// The coalesced rebuild is pending (the C++'s zero-interval timer).
    pending: bool,
}

impl OutlineModel {
    pub fn new() -> Self {
        OutlineModel::default()
    }

    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn source(&self) -> Option<&Rc<dyn OutlineSource>> {
        self.source.as_ref()
    }

    /// Sets the model of blocks the outline follows (`None`: no rows).
    pub fn set_source(&mut self, source: Option<Rc<dyn OutlineSource>>) {
        self.pending = false;
        self.source = source;
        self.core.signal("sourceChanged");
        self.rebuild();
    }

    /// The source's rows were inserted, removed or moved, or it was reset, laid out again or
    /// destroyed: the outline is rebuilt on the next turn.
    pub fn source_structure_changed(&mut self) {
        self.schedule();
    }

    /// The source's `dataChanged`: only the roles the outline reads count (none named: all of
    /// them changed).
    pub fn source_data_changed(&mut self, roles: &[SourceRole]) {
        if roles.is_empty() || roles.iter().any(|r| *r != SourceRole::Other) {
            self.schedule();
        }
    }

    fn schedule(&mut self) {
        self.pending = true;
    }

    /// A rebuild is pending.
    pub fn is_pending(&self) -> bool {
        self.pending
    }

    /// The timer fired: the pending rebuild runs.
    pub fn fire_timer(&mut self) {
        if self.pending {
            self.rebuild();
        }
    }

    /// Recomputes now (tests; normally coalesced after source changes).
    pub fn rebuild(&mut self) {
        self.pending = false;
        let mut next: Vec<OutlineEntry> = Vec::new();
        let mut min_level = 6i64;
        if let Some(source) = &self.source {
            for i in 0..source.row_count() {
                let level = source.heading_level(i);
                if level <= 0 {
                    continue;
                }
                if let Some(view) = source.view(i)
                    && view != "heading"
                {
                    continue;
                }
                let text = brulion_qt::simplified(&source.plain_text(i));
                if text.is_empty() {
                    continue;
                }
                let line = source.line(i).unwrap_or(-1);
                next.push(OutlineEntry {
                    row: i,
                    level,
                    depth: 0,
                    text,
                    line,
                });
                min_level = min_level.min(level);
            }
        }
        for e in &mut next {
            e.depth = (e.level - min_level).max(0);
        }
        if next == self.rows {
            return;
        }
        let count_change = next.len() != self.rows.len();
        if count_change {
            self.rows = next;
            self.core.push(ModelEvent::Reset);
            self.core.signal("countChanged");
            return;
        }
        // Same number of headings (typing in one): update in place, the list keeps its delegates.
        self.rows = next;
        let n = self.rows.len();
        self.core.changed_all(n, Roles::All);
    }

    /// The outline entry for a source row: the heading the row belongs to (the last heading at
    /// or above it), `None` before the first heading — to highlight where the caret is.
    pub fn entry_for_source_row(&self, source_row: usize) -> Option<usize> {
        self.rows
            .partition_point(|e| e.row <= source_row)
            .checked_sub(1)
    }

    pub fn entry(&self, row: usize) -> Option<&OutlineEntry> {
        self.rows.get(row)
    }

    pub fn take_events(&mut self) -> Vec<ModelEvent> {
        self.core.take_events()
    }
}

impl ListView for OutlineModel {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn role_names(&self) -> &'static [&'static str] {
        ROLES
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(e) = self.rows.get(row) else {
            return String::new();
        };
        match role {
            0 => e.row.to_string(),
            1 => e.level.to_string(),
            2 => e.depth.to_string(),
            3 => e.text.clone(),
            4 => e.line.to_string(),
            _ => String::new(),
        }
    }

    fn events(&self) -> &[ModelEvent] {
        self.core.events()
    }
}
