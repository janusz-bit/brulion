//! Every page of the notebook for All pages (`pagelistmodel.h/.cpp`), sortable and filterable,
//! built from the index and the notebook's file list in one pass (backlink counts come from one
//! walk over all resolved links).
//!
//! `sort_key`: "title" (default, Polish collation) | "folder" | "modified" | "backlinks" |
//! "tags"; descending reverses it (ties are always by title). `filter`: words that must all
//! occur in the title, an alias or the folder (case- and diacritic-insensitive). `folder`: only
//! pages in this folder and below — or only in it, without `recursive`. `include_journals`:
//! daily notes too; in the journals folder (or below it) they are listed regardless.
//!
//! Roles: `path`, `title`, `folder`, `aliases`, `modified` (ms since the epoch), `modifiedLabel`
//! ("today 09:12"), `size`, `backlinks` (pages linking here or carrying a tag that names the
//! page), `tags` (display spellings), `tagCount`, `journalDate` ("" for pages), `titleMatches`
//! (the filter words' positions in the title: byte offsets of the characters).

use std::collections::{HashMap, HashSet};

use brulion_dates::ui_locale_or;
use brulion_index::VaultIndex;
use brulion_qt::{eq_ignoring_case, starts_with_ignoring_case};
use brulion_text::{compare_name_keys, name_sort_key};
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use std::cmp::Ordering;

use crate::events::{ListView, ModelEvent, Roles};
use crate::listcore::{ListBase, WorkspaceList};
use crate::util::{
    contains_all, effective_today, human_time, iso_date, match_positions, search_terms,
};

pub const ROLES: &[&str] = &[
    "path",
    "title",
    "folder",
    "aliases",
    "modified",
    "modifiedLabel",
    "size",
    "backlinks",
    "tags",
    "tagCount",
    "journalDate",
    "titleMatches",
];
const MODIFIED_LABEL: usize = 5;

/// A row: every role of a page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PageRow {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub aliases: Vec<String>,
    pub modified: i64,
    pub size: i64,
    pub backlinks: usize,
    pub tags: Vec<String>,
    pub journal_date: String,
    pub title_matches: Vec<usize>,
}

/// Backlinks: distinct other pages linking to each page or carrying a tag that names it
/// (docs/SYNTAX.md §3), one walk over all links and tags.
pub fn backlink_counts<S: AsRef<str>>(idx: &VaultIndex, all: &[S]) -> HashMap<String, usize> {
    let mut backlinks: HashMap<String, usize> = HashMap::new();
    // tag -> the page it names ("" when none)
    let mut tag_targets: HashMap<String, String> = HashMap::new();
    for source in all {
        let source = source.as_ref();
        let mut targets: HashSet<String> = HashSet::new();
        for l in idx.outgoing_links(source) {
            if let Some(t) = l.target
                && &*t != source
            {
                targets.insert(t.to_string());
            }
        }
        if let Some(note) = idx.note(source) {
            for tag in &note.tags {
                let target = tag_targets.entry(tag.clone()).or_insert_with(|| {
                    idx.resolve_tag(tag)
                        .map(|p| p.to_string())
                        .unwrap_or_default()
                });
                if !target.is_empty() && target != source {
                    targets.insert(target.clone());
                }
            }
        }
        for t in targets {
            *backlinks.entry(t).or_insert(0) += 1;
        }
    }
    backlinks
}

#[derive(Debug)]
pub struct PageListModel {
    base: ListBase,
    rows: Vec<PageRow>,
    filter: String,
    folder: String,
    sort_key: String,
    descending: bool,
    include_journals: bool,
    recursive: bool,
    locale: String,
    today: String,
    total: usize,
    journals_folder_listed: bool,
    /// A sort change reorders everything: reset instead of diffing.
    reset_next: bool,
}

impl Default for PageListModel {
    fn default() -> Self {
        PageListModel::new()
    }
}

impl PageListModel {
    pub fn new() -> Self {
        PageListModel {
            // Rebuilding walks every note: wait for a burst of changes to settle.
            base: ListBase::new(400),
            rows: Vec::new(),
            filter: String::new(),
            folder: String::new(),
            sort_key: "title".to_string(),
            descending: false,
            include_journals: false,
            recursive: true,
            locale: "pl".to_string(),
            today: String::new(),
            total: 0,
            journals_folder_listed: false,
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

    pub fn folder(&self) -> &str {
        &self.folder
    }

    pub fn set_folder(&mut self, folder: &str) {
        let f = paths::normalize(folder);
        if self.folder == f {
            return;
        }
        self.folder = f;
        self.base.core.signal("folderChanged");
        self.reset_next = true;
        self.schedule_refresh(0);
    }

    pub fn sort_key(&self) -> &str {
        &self.sort_key
    }

    pub fn set_sort_key(&mut self, key: &str) {
        let k = if ["title", "folder", "modified", "backlinks", "tags"].contains(&key) {
            key
        } else {
            "title"
        };
        if self.sort_key == k {
            return;
        }
        self.sort_key = k.to_string();
        self.reset_next = true;
        self.base.core.signal("sortChanged");
        self.schedule_refresh(0);
    }

    pub fn descending(&self) -> bool {
        self.descending
    }

    pub fn set_descending(&mut self, on: bool) {
        if self.descending == on {
            return;
        }
        self.descending = on;
        self.reset_next = true;
        self.base.core.signal("sortChanged");
        self.schedule_refresh(0);
    }

    pub fn include_journals(&self) -> bool {
        self.include_journals
    }

    pub fn set_include_journals(&mut self, on: bool) {
        if self.include_journals == on {
            return;
        }
        self.include_journals = on;
        self.base.core.signal("includeJournalsChanged");
        self.schedule_refresh(0);
    }

    pub fn recursive(&self) -> bool {
        self.recursive
    }

    /// With `folder` (or at the root): the pages of subfolders too (default) or only its own.
    pub fn set_recursive(&mut self, on: bool) {
        if self.recursive == on {
            return;
        }
        self.recursive = on;
        self.base.core.signal("recursiveChanged");
        self.schedule_refresh(0);
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_string();
        self.base.core.signal("localeChanged");
        let n = self.rows.len();
        self.base
            .core
            .changed_all(n, Roles::Some(vec![MODIFIED_LABEL]));
    }

    pub fn today(&self) -> &str {
        &self.today
    }

    /// "YYYY-MM-DD" for "today"/"yesterday"; "" = the workspace clock.
    pub fn set_today(&mut self, today: &str) {
        if self.today == today {
            return;
        }
        self.today = today.to_string();
        self.base.core.signal("todayChanged");
        let n = self.rows.len();
        self.base
            .core
            .changed_all(n, Roles::Some(vec![MODIFIED_LABEL]));
    }

    /// Pages in scope (folder, journals) before the text filter.
    pub fn total_count(&self) -> usize {
        self.total
    }

    /// `folder` is the journals folder or inside it: daily notes listed whatever
    /// `include_journals` says.
    pub fn journals_folder_listed(&self) -> bool {
        self.journals_folder_listed
    }

    pub fn page(&self, row: usize) -> Option<&PageRow> {
        self.rows.get(row)
    }

    /// The row of `path` (`None` when not listed).
    pub fn row_of(&self, path: &str) -> Option<usize> {
        self.rows.iter().position(|p| p.path == path)
    }

    /// The label of a row's `modified` ("today 09:12").
    pub fn modified_label(&self, row: usize) -> String {
        let (Some(p), Some(host)) = (self.rows.get(row), self.host()) else {
            return String::new();
        };
        let today = effective_today(&self.today, host.now());
        human_time(
            p.modified,
            host.local_datetime(p.modified),
            Some(today),
            ui_locale_or(&self.locale),
        )
    }

    /// By `sort_key` / `descending`, ties by title (daily notes by date).
    fn sort_pages(&self, pages: Vec<PageRow>) -> Vec<PageRow> {
        // The names' sort keys are computed once per page.
        struct Keyed {
            title_key: String,
            folder_key: String,
            page: PageRow,
        }
        let by_folder = self.sort_key == "folder";
        let mut keyed: Vec<Keyed> = pages
            .into_iter()
            .map(|p| Keyed {
                title_key: name_sort_key(&p.title),
                folder_key: if by_folder {
                    name_sort_key(&p.folder)
                } else {
                    String::new()
                },
                page: p,
            })
            .collect();
        // Daily notes in date order, whatever their file name format ("16.05.2026").
        let by_title = |ka: &Keyed, kb: &Keyed| -> bool {
            let (a, b) = (&ka.page, &kb.page);
            let c = if !a.journal_date.is_empty() && !b.journal_date.is_empty() {
                utf16_cmp(&a.journal_date, &b.journal_date)
            } else {
                compare_name_keys(&ka.title_key, &a.title, &kb.title_key, &b.title)
            };
            if c != Ordering::Equal {
                c == Ordering::Less
            } else {
                utf16_cmp(&a.path, &b.path) == Ordering::Less
            }
        };
        let key = self.sort_key.as_str();
        let by_key = |ka: &Keyed, kb: &Keyed| -> Ordering {
            let (a, b) = (&ka.page, &kb.page);
            if by_folder {
                return compare_name_keys(&ka.folder_key, &a.folder, &kb.folder_key, &b.folder);
            }
            match key {
                "modified" => a.modified.cmp(&b.modified),
                "backlinks" => a.backlinks.cmp(&b.backlinks),
                "tags" => a.tags.len().cmp(&b.tags.len()),
                _ => Ordering::Equal,
            }
        };
        let descending = self.descending;
        let reverse_title = descending && key == "title";
        let less = |a: &Keyed, b: &Keyed| -> bool {
            let c = by_key(a, b);
            if c != Ordering::Equal {
                return if descending {
                    c == Ordering::Greater
                } else {
                    c == Ordering::Less
                };
            }
            // Ties (and the title sort itself) by title; reversed only when sorting by title.
            if reverse_title {
                by_title(b, a)
            } else {
                by_title(a, b)
            }
        };
        keyed.sort_by(|a, b| {
            if less(a, b) {
                Ordering::Less
            } else if less(b, a) {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        });
        keyed.into_iter().map(|k| k.page).collect()
    }
}

impl WorkspaceList for PageListModel {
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
        let mut next: Vec<PageRow> = Vec::new();
        let mut total = 0usize;
        let mut journals_listed = false;
        let host = self.host();
        if let Some(host) = host.as_ref()
            && host.is_open()
            && let Some(idx) = host.index()
        {
            // Listing the journals folder (or a year inside it): its daily notes are its pages.
            let journals_folder = paths::normalize(&idx.config().journals_folder);
            journals_listed = !self.folder.is_empty()
                && !journals_folder.is_empty()
                && (eq_ignoring_case(&self.folder, &journals_folder)
                    || starts_with_ignoring_case(&self.folder, &format!("{journals_folder}/")));
            let with_journals = self.include_journals || journals_listed;
            let stats: HashMap<String, brulion_vault::FileStat> = host
                .markdown_files()
                .into_iter()
                .map(|f| (f.path.clone(), f))
                .collect();
            let tag_display: HashMap<String, String> = idx
                .tags()
                .iter()
                .map(|t| {
                    (
                        t.tag.clone(),
                        if t.display.is_empty() {
                            t.tag.clone()
                        } else {
                            t.display.clone()
                        },
                    )
                })
                .collect();
            let all = idx.paths();
            let backlinks = backlink_counts(&idx, all.as_slice());

            let terms = search_terms(&self.filter);
            for path in all.iter() {
                let path: &str = path;
                let Some(note) = idx.note(path) else { continue };
                let journal = note.journal_date.is_some();
                if journal && !with_journals {
                    continue;
                }
                let folder = paths::dirname(path);
                if !self.recursive && folder != self.folder {
                    continue;
                }
                if !self.folder.is_empty()
                    && folder != self.folder
                    && !folder.starts_with(&format!("{}/", self.folder))
                {
                    continue;
                }
                total += 1;
                if !terms.is_empty()
                    && !contains_all(
                        &format!("{} {} {}", note.title, note.aliases.join(" "), folder),
                        &terms,
                    )
                {
                    continue;
                }
                // (A page that is not Markdown — a canvas, a base — is not among
                // markdown_files(): its own stat.)
                let st = stats
                    .get(path)
                    .cloned()
                    .or_else(|| host.stat(path))
                    .unwrap_or_default();
                next.push(PageRow {
                    path: path.to_string(),
                    title: note.title.clone(),
                    folder: folder.to_string(),
                    aliases: note.aliases.clone(),
                    modified: st.mtime,
                    size: st.size,
                    backlinks: backlinks.get(path).copied().unwrap_or(0),
                    tags: note
                        .tags
                        .iter()
                        .map(|t| tag_display.get(t).cloned().unwrap_or_else(|| t.clone()))
                        .collect(),
                    journal_date: note.journal_date.map(iso_date).unwrap_or_default(),
                    title_matches: match_positions(&note.title, &terms, false),
                });
            }
            next = self.sort_pages(next);
        }

        if self.reset_next {
            self.reset_next = false;
            self.base.core.reset(&mut self.rows, next);
        } else {
            self.base
                .core
                .apply_rows(&mut self.rows, next, |p| p.path.clone(), |a, b| a == b);
        }
        if total != self.total {
            self.total = total;
            self.base.core.signal("totalCountChanged");
        }
        if journals_listed != self.journals_folder_listed {
            self.journals_folder_listed = journals_listed;
            self.base.core.signal("journalsFolderListedChanged");
        }
    }
}

impl ListView for PageListModel {
    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn role_names(&self) -> &'static [&'static str] {
        ROLES
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(p) = self.rows.get(row) else {
            return String::new();
        };
        match role {
            0 => p.path.clone(),
            1 => p.title.clone(),
            2 => p.folder.clone(),
            3 => format!("{:?}", p.aliases),
            4 => p.modified.to_string(),
            MODIFIED_LABEL => self.modified_label(row),
            6 => p.size.to_string(),
            7 => p.backlinks.to_string(),
            8 => format!("{:?}", p.tags),
            9 => p.tags.len().to_string(),
            10 => p.journal_date.clone(),
            11 => format!("{:?}", p.title_matches),
            _ => String::new(),
        }
    }

    fn events(&self) -> &[ModelEvent] {
        self.base.core.events()
    }
}
