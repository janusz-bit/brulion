//! Every tag of the notebook for the Tags view, with usage counts (`taglistmodel.h/.cpp`).
//!
//! `sort_key`: "count" (default: most used first) | "name" (Polish collation; nested tags right
//! after their parent, so "praca/projekt" follows "praca"). `filter`: words that must all occur
//! in the tag (case- and diacritic-insensitive).
//!
//! Roles: `tag` (canonical key, lower case), `display` (as first written: "Praca"), `count`
//! (tagged blocks, plus one per page tagged only at page level), `pageCount`, `depth` (0 for
//! "praca", 1 for "praca/projekt"), `leaf` ("projekt"), `parent` ("praca"), `matches` (positions
//! of the filter words in `display`: byte offsets of the characters), `page` (the note the tag
//! names — docs/SYNTAX.md §3 — "" when it names none yet), `pageTitle` (its title).

use std::cmp::Ordering;

use brulion_util::paths;

use crate::events::{ListView, ModelEvent};
use crate::listcore::{ListBase, WorkspaceList};
use crate::util::{compare_names, contains_all, match_positions, search_terms};

pub const ROLES: &[&str] = &[
    "tag",
    "display",
    "count",
    "pageCount",
    "depth",
    "leaf",
    "parent",
    "matches",
    "page",
    "pageTitle",
];

/// A row: a tag as the last refresh read it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TagRow {
    pub tag: String,
    pub display: String,
    pub count: usize,
    pub page_count: usize,
    pub matches: Vec<usize>,
    pub page: String,
}

impl TagRow {
    /// Nesting: 0 for "praca", 1 for "praca/projekt".
    pub fn depth(&self) -> usize {
        self.tag.matches('/').count()
    }

    /// "projekt" of "Praca/Projekt".
    pub fn leaf(&self) -> &str {
        match self.display.rfind('/') {
            Some(slash) => &self.display[slash + 1..],
            None => &self.display,
        }
    }

    /// "praca" of "praca/projekt" ("" at the top).
    pub fn parent(&self) -> String {
        if self.display.contains('/') {
            match self.tag.rfind('/') {
                Some(i) => self.tag[..i].to_string(),
                None => self.tag.clone(),
            }
        } else {
            String::new()
        }
    }

    pub fn page_title(&self) -> String {
        if self.page.is_empty() {
            String::new()
        } else {
            paths::page_title(&self.page).to_string()
        }
    }
}

/// Segment by segment, so "praca/projekt" sorts right after "praca" (not after "praca-dom").
fn compare_segments(a: &str, b: &str) -> Ordering {
    let mut ia = a.split('/');
    let mut ib = b.split('/');
    loop {
        match (ia.next(), ib.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => match compare_names(x, y) {
                Ordering::Equal => continue,
                other => return other,
            },
        }
    }
}

#[derive(Debug)]
pub struct TagListModel {
    base: ListBase,
    rows: Vec<TagRow>,
    filter: String,
    sort_key: String,
    total: usize,
    reset_next: bool,
}

impl Default for TagListModel {
    fn default() -> Self {
        TagListModel::new()
    }
}

impl TagListModel {
    pub fn new() -> Self {
        TagListModel {
            base: ListBase::new(300),
            rows: Vec::new(),
            filter: String::new(),
            sort_key: "count".to_string(),
            total: 0,
            reset_next: false,
        }
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    pub fn set_filter(&mut self, filter: &str) {
        if self.filter == filter {
            return;
        }
        self.filter = filter.to_string();
        self.base.core.signal("filterChanged");
        self.schedule_refresh(0);
    }

    pub fn sort_key(&self) -> &str {
        &self.sort_key
    }

    pub fn set_sort_key(&mut self, key: &str) {
        let k = if key == "name" { "name" } else { "count" };
        if self.sort_key == k {
            return;
        }
        self.sort_key = k.to_string();
        self.reset_next = true;
        self.base.core.signal("sortKeyChanged");
        self.schedule_refresh(0);
    }

    /// Tags before the filter.
    pub fn total_count(&self) -> usize {
        self.total
    }

    pub fn tag(&self, row: usize) -> Option<&TagRow> {
        self.rows.get(row)
    }
}

impl WorkspaceList for TagListModel {
    fn base(&self) -> &ListBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut ListBase {
        &mut self.base
    }

    fn rows(&self) -> usize {
        self.rows.len()
    }

    fn refresh(&mut self) {
        let mut next: Vec<TagRow> = Vec::new();
        let mut total = 0usize;
        let host = self.host();
        if let Some(host) = host.as_ref()
            && host.is_open()
            && let Some(idx) = host.index()
        {
            let terms = search_terms(&self.filter);
            let all = idx.tags();
            total = all.len();
            for t in all.iter() {
                let display = if t.display.is_empty() {
                    &t.tag
                } else {
                    &t.display
                };
                if !contains_all(display, &terms) {
                    continue;
                }
                next.push(TagRow {
                    tag: t.tag.clone(),
                    display: display.clone(),
                    count: t.count,
                    page_count: t.paths.len(),
                    matches: match_positions(display, &terms, false),
                    page: idx
                        .resolve_tag(&t.tag)
                        .map(|p| p.to_string())
                        .unwrap_or_default(),
                });
            }
            if self.sort_key == "name" {
                next.sort_by(|a, b| compare_segments(&a.display, &b.display));
            }
        }
        if self.reset_next {
            self.reset_next = false;
            self.base.core.reset(&mut self.rows, next);
        } else {
            self.base
                .core
                .apply_rows(&mut self.rows, next, |t| t.tag.clone(), |a, b| a == b);
        }
        if total != self.total {
            self.total = total;
            self.base.core.signal("totalCountChanged");
        }
    }
}

impl ListView for TagListModel {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn role_names(&self) -> &'static [&'static str] {
        ROLES
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(t) = self.rows.get(row) else {
            return String::new();
        };
        match role {
            0 => t.tag.clone(),
            1 => t.display.clone(),
            2 => t.count.to_string(),
            3 => t.page_count.to_string(),
            4 => t.depth().to_string(),
            5 => t.leaf().to_string(),
            6 => t.parent(),
            7 => format!("{:?}", t.matches),
            8 => t.page.clone(),
            9 => t.page_title(),
            _ => String::new(),
        }
    }

    fn events(&self) -> &[ModelEvent] {
        self.base.core.events()
    }
}
