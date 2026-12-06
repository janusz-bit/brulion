//! Block references grouped by page (`refmodels.h/.cpp`) — the backlinks of a page (the side
//! panel: links, block references and tags naming the page; plain-text mentions in "unlinked"
//! mode) and the blocks carrying a tag (the Tags view's tag detail).
//!
//! Rows are page headers and the blocks under them (`rowType` "page" | "ref"), journals first
//! (newest first), then other pages:
//!
//! * page rows: `path`, `title`, `folder`, `journalDate` ("" for pages), `count` (refs in the
//!   group), `collapsed`, `pageLevel` (the page itself carries the tag);
//! * ref rows: `path`, `line` (first line of the block), `html` (the block's own text rendered
//!   by the `InlineRenderer`: escaped, links `page:` / `tag:` / `block:` / `ext:`), `text` (plain,
//!   one line), `blockId`, `breadcrumb` ("Project › Tasks"), `taskStatus`, `depth` (0).
//!
//! Groups listed in `collapsed_paths` keep their header (with the count) and hide their refs.
//! Unlinked references are plain-text mentions: `html` is the escaped excerpt with the mention
//! highlighted; [`BacklinksModel::link_mention`] turns it into a `[[link]]` in that file (through
//! the host, so open editors reload) and [`BacklinksModel::link_all`] does it for every mention.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use brulion_dates::{Date, UiLocale, ui_locale_or};
use brulion_index::{IndexChanges, VaultIndex};
use brulion_markdown::inlinerenderer::{Palette, RenderContext};
use brulion_markdown::{
    InlineRenderer, Locator, MacroView, PageIcon, TaskStatus, macros::MacroSpan,
};
use brulion_text::split_lines;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;

use crate::events::{ListView, ModelEvent};
use crate::host::ContentHost;
use crate::listcore::{ListBase, WorkspaceList};
use crate::util::{
    compare_names, effective_today, iso_date, link_mention as link_mention_edit, mention_link,
    mention_positions, normalize_tag, one_line, page_tags, palette_from_map, plain_text,
    render_context,
};

pub const ROLES: &[&str] = &[
    "rowType",
    "path",
    "title",
    "folder",
    "journalDate",
    "count",
    "collapsed",
    "pageLevel",
    "line",
    "html",
    "text",
    "blockId",
    "breadcrumb",
    "taskStatus",
    "depth",
];

/// A block listed under a page (or a mention, or a line outside any block).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefItem {
    pub line: usize,
    /// The block of the indexed note still to be rendered (only the rows shown are rendered).
    pending_block: Option<usize>,
    pub html: String,
    pub text: String,
    pub block_id: String,
    pub breadcrumb: String,
    pub task_status: String,
}

/// The page a group of refs is under.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefGroup {
    pub path: String,
    pub title: String,
    pub folder: String,
    pub journal_date: String,
    /// The page itself carries the tag (or a tag that names the page).
    pub page_level: bool,
    pub refs: Vec<RefItem>,
}

/// A row: a page header or a ref under it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RefRow {
    pub header: bool,
    pub path: String,
    pub title: String,
    pub folder: String,
    pub journal_date: String,
    pub count: usize,
    pub collapsed: bool,
    pub page_level: bool,
    pub item: RefItem,
    key: String,
}

impl RefRow {
    /// "page" | "ref".
    pub fn row_type(&self) -> &'static str {
        if self.header { "page" } else { "ref" }
    }

    /// The block's first line; -1 for a header.
    pub fn line(&self) -> i64 {
        if self.header {
            -1
        } else {
            self.item.line as i64
        }
    }

    pub fn text(&self) -> &str {
        if self.header {
            &self.title
        } else {
            &self.item.text
        }
    }
}

/// What a rendered row read from another note (a linked page's icon, the text of a
/// `[[Page#^id]]` block), by the note it was read from (the link's resolved path).
#[derive(Debug, Clone, PartialEq)]
struct RenderRead {
    from_path: String,
    target: String,
    /// Empty: the page's icon.
    block_id: String,
    icon: PageIcon,
    text: Option<String>,
}

/// What a rendered row's macros showed, by the note they are in.
#[derive(Debug, Clone)]
struct MacroRead {
    path: String,
    span: MacroSpan,
    view: MacroView,
}

type Reads = Rc<RefCell<Vec<(String, RenderRead)>>>;
type Macros = Rc<RefCell<Vec<MacroRead>>>;

/// Journals newest first, then other pages: less / greater when that orders `a` and `b`, equal
/// for two pages or two journals of one day.
fn compare_journals(a: Option<Date>, b: Option<Date>) -> Ordering {
    match (a, b) {
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (Some(x), Some(y)) if x != y => y.cmp(&x),
        _ => Ordering::Equal,
    }
}

fn journal_of(idx: &VaultIndex, path: &str) -> Option<Date> {
    idx.note(path).and_then(|n| n.journal_date)
}

/// Journals newest first, then other pages by title (Polish collation), then path.
fn sort_notes(list: &mut [String], idx: &VaultIndex) {
    list.sort_by(|a, b| {
        let j = compare_journals(journal_of(idx, a), journal_of(idx, b));
        if j != Ordering::Equal {
            return j;
        }
        let c = compare_names(paths::page_title(a), paths::page_title(b));
        if c != Ordering::Equal {
            c
        } else {
            utf16_cmp(a, b)
        }
    });
}

fn status_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Todo => "todo",
        TaskStatus::Doing => "doing",
        TaskStatus::Done => "done",
        TaskStatus::Cancelled => "cancelled",
        TaskStatus::Deferred => "deferred",
    }
}

/// Escaped rich text of `text` with the characters at `positions` (byte offsets, ascending) on
/// a highlight background.
fn highlight_html(text: &str, positions: &[usize], background: &str) -> String {
    if positions.is_empty() {
        return InlineRenderer::escape(text);
    }
    let mut out = String::new();
    let mut i = 0usize;
    let mut p = 0usize;
    while i < text.len() {
        // (A position inside what was written already is skipped.)
        while p < positions.len() && positions[p] < i {
            p += 1;
        }
        if p < positions.len() && positions[p] == i {
            let mut end = i;
            while p < positions.len() && positions[p] == end {
                end += text[end..].chars().next().map_or(1, char::len_utf8);
                p += 1;
            }
            out.push_str(&format!(
                "<span style=\"background-color:{background}\">{}</span>",
                InlineRenderer::escape(&text[i..end])
            ));
            i = end;
            continue;
        }
        let next = if p < positions.len() {
            positions[p].min(text.len())
        } else {
            text.len()
        };
        out.push_str(&InlineRenderer::escape(&text[i..next]));
        i = next;
    }
    out
}

/// What the grouped lists share.
#[derive(Debug)]
struct RefsState {
    base: ListBase,
    rows: Vec<RefRow>,
    /// The notes of every group of the last refresh (shown or past the limit).
    sources: HashSet<String>,
    render_reads: Reads,
    macro_reads: Macros,
    palette_map: BTreeMap<String, String>,
    palette: Palette,
    locale: String,
    today: String,
    collapsed: Vec<String>,
    limit: usize,
    ref_count: usize,
    page_count: usize,
    hidden: usize,
    /// `refCount` counts a page-level group as one reference more.
    page_level_counts: bool,
}

impl RefsState {
    fn new(page_level_counts: bool) -> Self {
        RefsState {
            base: ListBase::new(200),
            rows: Vec::new(),
            sources: HashSet::new(),
            render_reads: Rc::new(RefCell::new(Vec::new())),
            macro_reads: Rc::new(RefCell::new(Vec::new())),
            palette_map: BTreeMap::new(),
            palette: Palette::default(),
            locale: "pl".to_string(),
            today: String::new(),
            collapsed: Vec::new(),
            limit: 0,
            ref_count: 0,
            page_count: 0,
            hidden: 0,
            page_level_counts,
        }
    }

    fn ui_locale(&self) -> UiLocale {
        ui_locale_or(&self.locale)
    }

    fn effective_today(&self, host: &dyn ContentHost) -> Date {
        effective_today(&self.today, host.now())
    }

    /// A group for `path` with title, folder and journal date filled in.
    fn group_for(idx: &VaultIndex, path: &str) -> RefGroup {
        let note = idx.note(path);
        RefGroup {
            path: path.to_string(),
            title: note
                .map(|n| n.title.clone())
                .unwrap_or_else(|| paths::page_title(path).to_string()),
            folder: paths::dirname(path).to_string(),
            journal_date: note
                .and_then(|n| n.journal_date)
                .map(iso_date)
                .unwrap_or_default(),
            page_level: false,
            refs: Vec::new(),
        }
    }

    /// A ref for block `block` of the indexed note `path`: its line now, its text (rendered the
    /// way the editor shows it) when the row is listed ([`Self::fill_ref`]).
    fn ref_for_block(idx: &VaultIndex, path: &str, block: usize) -> RefItem {
        let mut r = RefItem::default();
        let Some(b) = idx.note(path).and_then(|n| n.blocks.get(block)) else {
            return r;
        };
        r.line = b.line;
        r.pending_block = Some(block);
        r
    }

    /// A ref for line `line` of `path` that is not inside a block (e.g. frontmatter).
    fn ref_for_line(idx: &VaultIndex, path: &str, line: usize) -> RefItem {
        let content = idx.content(path).unwrap_or_default();
        let lines = split_lines(&content);
        let mut r = RefItem {
            line,
            ..RefItem::default()
        };
        if let Some(l) = lines.get(line) {
            r.text = one_line(&plain_text(l.text, Some(idx)), 240);
        }
        r.html = InlineRenderer::escape(&r.text);
        r
    }

    /// Renders a ref of [`Self::ref_for_block`] (nothing for a filled one).
    fn fill_ref(
        &self,
        host: &Rc<dyn ContentHost>,
        idx: &VaultIndex,
        r: &mut RefItem,
        path: &str,
        locators: &mut HashMap<String, Locator>,
    ) {
        let Some(block_index) = r.pending_block.take() else {
            return;
        };
        let Some(note) = idx.note(path) else { return };
        let Some(block) = note.blocks.get(block_index) else {
            return;
        };
        r.line = block.line;
        r.text = one_line(&plain_text(block.text.as_str(), Some(idx)), 240);
        r.block_id = block.id.clone();
        if let Some(task) = &block.task {
            r.task_status = status_name(task.status).to_string();
        }
        let mut crumbs: Vec<String> = Vec::new();
        let mut p = block.parent;
        while let Some(pi) = p {
            let Some(parent) = note.blocks.get(pi) else {
                break;
            };
            crumbs.insert(
                0,
                one_line(&plain_text(parent.text.as_str(), Some(idx)), 48),
            );
            p = parent.parent;
        }
        crumbs.retain(|c| !c.is_empty());
        r.breadcrumb = crumbs.join(" › ");

        let content = idx.content(path).unwrap_or_default();
        let locator = locators
            .entry(path.to_string())
            .or_insert_with(|| Locator::new(&content, note));
        // The block as the editor holds it (BlockDocument): only that block of the note parsed.
        if let Some(entry) = locator.entry_at_line(block.line) {
            let today = self.effective_today(host.as_ref());
            let mut ctx: RenderContext<'_> = render_context(
                Some(host.as_ref()),
                Some(idx),
                path,
                Some(today),
                self.ui_locale(),
                self.palette.clone(),
            );
            // The row draws the editor's checkbox for tasks (ContentRefRow), not a text glyph.
            ctx.task_checkbox = false;
            // What the row reads from other notes, remembered for affected_by().
            if let Some(inner) = ctx.page_icon.clone() {
                let reads = self.render_reads.clone();
                let from = path.to_string();
                ctx.page_icon = Some(Rc::new(move |target: &str| {
                    let icon = inner(target);
                    if let Some(to) = idx.resolve_link(target, &from) {
                        reads.borrow_mut().push((
                            to.to_string(),
                            RenderRead {
                                from_path: from.clone(),
                                target: target.to_string(),
                                block_id: String::new(),
                                icon: icon.clone(),
                                text: None,
                            },
                        ));
                    }
                    icon
                }));
            }
            if let Some(inner) = ctx.linked_block_text.clone() {
                let reads = self.render_reads.clone();
                let from = path.to_string();
                ctx.linked_block_text = Some(Rc::new(move |target: &str, id: &str| {
                    let text = inner(target, id);
                    let to = if target.is_empty() {
                        Some(from.clone())
                    } else {
                        idx.resolve_link(target, &from).map(|p| p.to_string())
                    };
                    if let Some(to) = to {
                        reads.borrow_mut().push((
                            to,
                            RenderRead {
                                from_path: from.clone(),
                                target: target.to_string(),
                                block_id: id.to_string(),
                                icon: PageIcon::default(),
                                text: text.clone(),
                            },
                        ));
                    }
                    text
                }));
            }
            // Macros of extensions: what the host computed for this note (never computed here).
            if host.renders_macros() {
                let macros = self.macro_reads.clone();
                let host = host.clone();
                let from = path.to_string();
                ctx.macro_view = Some(Rc::new(move |span: &MacroSpan| {
                    let view = host.macro_view(span, &from);
                    macros.borrow_mut().push(MacroRead {
                        path: from.clone(),
                        span: span.clone(),
                        view: view.clone(),
                    });
                    view
                }));
            }
            r.html = InlineRenderer::new(ctx).render_block(&entry.body, entry.kind);
        }
        if r.html.is_empty() {
            r.html = InlineRenderer::escape(&r.text);
        }
    }

    /// Whether a row would read something else from `note` now.
    fn render_reads_changed(&self, host: &dyn ContentHost, idx: &VaultIndex, note: &str) -> bool {
        let reads: Vec<RenderRead> = self
            .render_reads
            .borrow()
            .iter()
            .filter(|(to, _)| to == note)
            .map(|(_, r)| r.clone())
            .collect();
        let today = self.effective_today(host);
        reads.iter().any(|read| {
            // (The link resolves as before: a change of names refreshes without asking.)
            let at = render_context(
                Some(host),
                Some(idx),
                &read.from_path,
                Some(today),
                self.ui_locale(),
                self.palette.clone(),
            );
            if read.block_id.is_empty() {
                match &at.page_icon {
                    Some(f) => f(&read.target) != read.icon,
                    None => false,
                }
            } else {
                match &at.linked_block_text {
                    Some(f) => f(&read.target, &read.block_id) != read.text,
                    None => false,
                }
            }
        })
    }

    /// The changes of the notes the rows came from, or of notes that may now add rows.
    fn affected_by(
        &self,
        changes: &IndexChanges,
        may_now_reference: &dyn Fn(&str) -> bool,
    ) -> bool {
        let Some(host) = self.base.host.clone() else {
            return true;
        };
        let Some(idx) = host.index() else {
            return true;
        };
        changes.notes.iter().any(|note| {
            self.sources.contains(&**note)
                || may_now_reference(note)
                || self.render_reads_changed(host.as_ref(), &idx, note)
        })
    }

    /// Publishes the groups as rows (the C++'s `refresh()` after `collect()`).
    fn publish(&mut self, groups: Vec<RefGroup>) {
        let host = self.base.host.clone();
        let mut locators: HashMap<String, Locator> = HashMap::new();
        self.sources.clear();
        self.render_reads.borrow_mut().clear();
        self.macro_reads.borrow_mut().clear();
        for g in &groups {
            self.sources.insert(g.path.clone());
        }

        let mut next: Vec<RefRow> = Vec::new();
        let mut keys: HashSet<String> = HashSet::new();
        let mut refs = 0usize;
        let mut shown = 0usize;
        let mut hidden = 0usize;
        let idx_guard = host.as_ref().and_then(|h| h.index());
        for g in &groups {
            let collapsed = self.collapsed.contains(&g.path);
            // A page tagged as a whole is one reference: its header.
            let whole = usize::from(self.page_level_counts && g.page_level);
            // Past the limit: count what is left out ("show more" lists it), list no more groups.
            if self.limit > 0 && shown >= self.limit {
                refs += g.refs.len() + whole;
                hidden += (if collapsed { 0 } else { g.refs.len() }) + whole;
                continue;
            }
            let header = RefRow {
                header: true,
                path: g.path.clone(),
                title: g.title.clone(),
                folder: g.folder.clone(),
                journal_date: g.journal_date.clone(),
                count: g.refs.len(),
                collapsed,
                page_level: g.page_level,
                item: RefItem::default(),
                key: format!("p\n{}", g.path),
            };
            if keys.contains(&header.key) {
                continue;
            }
            keys.insert(header.key.clone());
            refs += header.count + whole;
            next.push(header);
            if collapsed {
                continue;
            }
            for r in &g.refs {
                if self.limit > 0 && shown >= self.limit {
                    hidden += 1;
                    continue;
                }
                shown += 1;
                let mut item = r.clone();
                // (Only the listed rows are rendered.)
                if let (Some(host), Some(idx)) = (host.as_ref(), idx_guard.as_ref()) {
                    self.fill_ref(host, idx, &mut item, &g.path, &mut locators);
                }
                let base = format!("r\n{}\n{}", g.path, item.line);
                let mut key = base.clone();
                let mut n = 2;
                while keys.contains(&key) {
                    key = format!("{base}#{n}");
                    n += 1;
                }
                keys.insert(key.clone());
                next.push(RefRow {
                    header: false,
                    path: g.path.clone(),
                    title: g.title.clone(),
                    folder: g.folder.clone(),
                    journal_date: g.journal_date.clone(),
                    count: 0,
                    collapsed: false,
                    page_level: false,
                    item,
                    key,
                });
            }
        }
        drop(idx_guard);
        self.base
            .core
            .apply_rows(&mut self.rows, next, |r| r.key.clone(), |a, b| a == b);
        let pages = groups.len();
        if refs != self.ref_count || pages != self.page_count || hidden != self.hidden {
            self.ref_count = refs;
            self.page_count = pages;
            self.hidden = hidden;
            self.base.core.signal("totalsChanged");
        }
    }

    fn set_palette(&mut self, palette: &BTreeMap<String, String>) {
        if self.palette_map == *palette {
            return;
        }
        self.palette_map = palette.clone();
        self.palette = palette_from_map(palette);
        self.base.core.signal("paletteChanged");
        self.base.schedule(0);
    }

    fn set_locale(&mut self, locale: &str) {
        if self.locale == locale {
            return;
        }
        self.locale = locale.to_string();
        self.base.core.signal("localeChanged");
        self.base.schedule(0);
    }

    fn set_today(&mut self, today: &str) {
        if self.today == today {
            return;
        }
        self.today = today.to_string();
        self.base.core.signal("todayChanged");
        self.base.schedule(0);
    }

    fn set_collapsed(&mut self, paths: Vec<String>) {
        if self.collapsed == paths {
            return;
        }
        self.collapsed = paths;
        self.base.core.signal("collapsedPathsChanged");
        self.base.schedule(0);
    }

    fn set_limit(&mut self, limit: usize) {
        if self.limit == limit {
            return;
        }
        self.limit = limit;
        self.base.core.signal("limitChanged");
        self.base.schedule(0);
    }

    /// The ref row `row` when it is a task and there is a host to change it in.
    fn task_row(&self, row: usize) -> Option<&RefRow> {
        self.base.host.as_ref()?;
        let r = self.rows.get(row)?;
        (!r.header && !r.item.task_status.is_empty()).then_some(r)
    }

    fn toggle_task(&self, row: usize) -> bool {
        let (Some(r), Some(host)) = (self.task_row(row), self.base.host.as_ref()) else {
            return false;
        };
        let closed = r.item.task_status == "done" || r.item.task_status == "cancelled";
        host.set_task_status(&r.path, r.item.line, if closed { "todo" } else { "done" })
    }

    fn set_task_status(&self, row: usize, status: &str) -> bool {
        let (Some(r), Some(host)) = (self.task_row(row), self.base.host.as_ref()) else {
            return false;
        };
        if r.item.task_status == status {
            return false;
        }
        host.set_task_status(&r.path, r.item.line, status)
    }

    /// Whether a macro a row shows has another value now.
    fn macros_changed(&self) -> bool {
        let Some(host) = self.base.host.as_ref() else {
            return false;
        };
        self.macro_reads
            .borrow()
            .iter()
            .any(|read| host.macro_view(&read.span, &read.path) != read.view)
    }

    fn role_value(&self, row: usize, role: usize) -> String {
        let Some(r) = self.rows.get(row) else {
            return String::new();
        };
        match role {
            0 => r.row_type().to_string(),
            1 => r.path.clone(),
            2 => r.title.clone(),
            3 => r.folder.clone(),
            4 => r.journal_date.clone(),
            5 => r.count.to_string(),
            6 => r.collapsed.to_string(),
            7 => r.page_level.to_string(),
            8 => r.line().to_string(),
            9 => r.item.html.clone(),
            10 => r.text().to_string(),
            11 => r.item.block_id.clone(),
            12 => r.item.breadcrumb.clone(),
            13 => r.item.task_status.clone(),
            14 => "0".to_string(),
            _ => String::new(),
        }
    }
}

/// The properties and rows both grouped lists have.
macro_rules! grouped_refs_api {
    ($model:ty) => {
        impl $model {
            /// Renderer colours (see `BlockEditor.rendererPalette`).
            pub fn palette(&self) -> &BTreeMap<String, String> {
                &self.st.palette_map
            }

            pub fn set_palette(&mut self, palette: &BTreeMap<String, String>) {
                self.st.set_palette(palette);
            }

            pub fn locale(&self) -> &str {
                &self.st.locale
            }

            /// "pl" (default) | "en" | "de": dates in chips.
            pub fn set_locale(&mut self, locale: &str) {
                self.st.set_locale(locale);
            }

            pub fn today(&self) -> &str {
                &self.st.today
            }

            /// "YYYY-MM-DD" for "today"/"tomorrow" and overdue chips; "" = the workspace clock.
            pub fn set_today(&mut self, today: &str) {
                self.st.set_today(today);
            }

            pub fn collapsed_paths(&self) -> &[String] {
                &self.st.collapsed
            }

            /// Paths of the groups shown collapsed (header only).
            pub fn set_collapsed_paths(&mut self, paths: Vec<String>) {
                self.st.set_collapsed(paths);
            }

            pub fn limit(&self) -> usize {
                self.st.limit
            }

            /// Most ref rows listed (0 = all): long lists show the first ones and "show more".
            pub fn set_limit(&mut self, limit: usize) {
                self.st.set_limit(limit);
            }

            /// References left out by `limit` (not counting collapsed groups' rows; a page
            /// tagged as a whole counts as one in the backlinks).
            pub fn hidden_count(&self) -> usize {
                self.st.hidden
            }

            /// References (ref rows, also of collapsed groups) and pages (groups).
            pub fn ref_count(&self) -> usize {
                self.st.ref_count
            }

            pub fn page_count(&self) -> usize {
                self.st.page_count
            }

            /// Collapses / expands the group of `path`.
            pub fn toggle_collapsed(&mut self, path: &str) {
                let mut paths = self.st.collapsed.clone();
                let before = paths.len();
                paths.retain(|p| p != path);
                if paths.len() == before {
                    paths.push(path.to_string());
                }
                self.set_collapsed_paths(paths);
                self.refresh_now();
            }

            /// Every role of a row (`None` for a bad row).
            pub fn row(&self, row: usize) -> Option<&RefRow> {
                self.st.rows.get(row)
            }

            /// Checks / unchecks the task of a ref row: done <-> todo.
            pub fn toggle_task(&self, row: usize) -> bool {
                self.st.toggle_task(row)
            }

            /// The status menu of a ref row's task: "todo", "doing", "done", "deferred",
            /// "cancelled", or "" (no status: the marker goes). False when it is no task or
            /// nothing changed.
            pub fn set_task_status(&self, row: usize, status: &str) -> bool {
                self.st.set_task_status(row, status)
            }

            /// The host's macros changed (`EditorHost::macrosChanged`): the rows follow when a
            /// row's macro shows something else now.
            pub fn follow_macros(&mut self) {
                if self.st.macros_changed() {
                    self.mark_shown_changed();
                }
            }
        }

        impl ListView for $model {
            fn row_count(&self) -> usize {
                self.st.rows.len()
            }

            fn role_names(&self) -> &'static [&'static str] {
                ROLES
            }

            fn role_value(&self, row: usize, role: usize) -> String {
                self.st.role_value(row, role)
            }

            fn events(&self) -> &[ModelEvent] {
                self.st.base.core.events()
            }
        }
    };
}

// ---- BacklinksModel -----------------------------------------------------------------------------------

/// The backlinks of one page.
#[derive(Debug)]
pub struct BacklinksModel {
    st: RefsState,
    path: String,
    mode: String,
    tagged_count: usize,
}

impl Default for BacklinksModel {
    fn default() -> Self {
        BacklinksModel::new()
    }
}

/// Groups in the order their pages were first seen.
#[derive(Default)]
struct Groups {
    list: Vec<RefGroup>,
    index_of: HashMap<String, usize>,
}

impl Groups {
    /// The group of `path`, added when it is not there yet.
    fn group_in(&mut self, idx: &VaultIndex, path: &str) -> &mut RefGroup {
        let gi = match self.index_of.get(path) {
            Some(i) => *i,
            None => {
                let i = self.list.len();
                self.list.push(RefsState::group_for(idx, path));
                self.index_of.insert(path.to_string(), i);
                i
            }
        };
        &mut self.list[gi]
    }
}

impl BacklinksModel {
    pub fn new() -> Self {
        BacklinksModel {
            // A page tagged as a whole is one reference.
            st: RefsState::new(true),
            path: String::new(),
            mode: "linked".to_string(),
            tagged_count: 0,
        }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// The page whose references are listed.
    pub fn set_path(&mut self, path: &str) {
        if self.path == path {
            return;
        }
        self.path = path.to_string();
        self.st.base.core.signal("pathChanged");
        self.st.base.schedule(0);
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }

    /// "linked" (default: links, embeds, block references and the blocks and pages tagged with
    /// a tag naming the page) | "unlinked" (plain-text mentions).
    pub fn set_mode(&mut self, mode: &str) {
        let m = if mode == "unlinked" {
            "unlinked"
        } else {
            "linked"
        };
        if self.mode == m {
            return;
        }
        self.mode = m.to_string();
        self.st.base.core.signal("modeChanged");
        self.st.base.schedule(0);
    }

    /// Linked mode: blocks and pages tagged with a tag naming the page.
    pub fn tagged_count(&self) -> usize {
        self.tagged_count
    }

    /// The page's names searched for mentions: its title and aliases.
    pub fn names(&self) -> Vec<String> {
        let host = self.st.base.host.clone();
        let idx = host.as_ref().and_then(|h| h.index());
        let path = paths::normalize(&self.path);
        let note = idx.as_ref().and_then(|i| i.note(&path));
        let mut out = vec![match note {
            Some(n) => n.title.clone(),
            None => paths::page_title(&self.path).to_string(),
        }];
        if let Some(n) = note {
            out.extend(n.aliases.iter().cloned());
        }
        out.retain(|n| !n.is_empty());
        out
    }

    /// Linked: the note links to the page or has a tag naming it (a page not written yet: any
    /// note may). Unlinked: any other note (mentions are looked for outside the page only).
    fn may_now_reference(&self, note: &str) -> bool {
        let Some(host) = self.st.base.host.clone() else {
            return false;
        };
        let Some(idx) = host.index() else {
            return false;
        };
        let target = paths::normalize(&self.path);
        if target.is_empty() {
            return false; // no page: no rows
        }
        if self.mode == "unlinked" {
            return note != target;
        }
        if idx.note(&target).is_none() {
            return true; // a page not written yet: unresolved links name it, not its path
        }
        // (A link of the page to itself — `[[#heading]]`, its own name — is no backlink:
        // backlinks() leaves it out, so typing in the page computes nothing.)
        if note != target
            && idx
                .outgoing_links(note)
                .iter()
                .any(|l| l.target.as_deref() == Some(target.as_str()))
        {
            return true;
        }
        idx.note(note).is_some_and(|parsed| {
            parsed
                .tags
                .iter()
                .any(|tag| idx.resolve_tag(tag).as_deref() == Some(target.as_str()))
        })
    }

    fn collect(&mut self, idx: &VaultIndex) -> Vec<RefGroup> {
        if self.path.is_empty() {
            return Vec::new();
        }
        if self.mode == "unlinked" {
            self.collect_unlinked(idx)
        } else {
            self.collect_linked(idx)
        }
    }

    fn collect_linked(&mut self, idx: &VaultIndex) -> Vec<RefGroup> {
        let path = paths::normalize(&self.path);
        let mut groups = Groups::default();
        // One row per referencing block (a block may link several times, and also carry a tag).
        let mut seen: HashSet<String> = HashSet::new();
        for b in idx.backlinks(&path) {
            let g = groups.group_in(idx, &b.path);
            let key = match b.block {
                Some(i) => format!("{}\n{i}", b.path),
                None => format!("{}\nL{}", b.path, b.link.line),
            };
            if !seen.insert(key) {
                continue;
            }
            g.refs.push(match b.block {
                Some(i) => RefsState::ref_for_block(idx, &b.path, i),
                None => RefsState::ref_for_line(idx, &b.path, b.link.line),
            });
        }
        // A tag names a page (docs/SYNTAX.md §3): the tagged blocks join their page's group; a
        // page tagged as a whole marks its group ("whole page").
        let tagged = idx.tag_references(&path);
        for r in &tagged {
            let g = groups.group_in(idx, &r.path);
            let Some(block) = r.block else {
                g.page_level = true;
                continue;
            };
            if !seen.insert(format!("{}\n{block}", r.path)) {
                continue;
            }
            g.refs.push(RefsState::ref_for_block(idx, &r.path, block));
        }
        if !tagged.is_empty() {
            // Journals first (newest first), then the other pages by path — the order of both
            // lists — and the references of a page in document order.
            groups.list.sort_by(|a, b| {
                let j = compare_journals(journal_of(idx, &a.path), journal_of(idx, &b.path));
                if j != Ordering::Equal {
                    j
                } else {
                    utf16_cmp(&a.path, &b.path)
                }
            });
            for g in &mut groups.list {
                g.refs.sort_by_key(|r| r.line);
            }
        }
        if self.tagged_count != tagged.len() {
            self.tagged_count = tagged.len();
            self.st.base.core.signal("taggedCountChanged");
        }
        groups.list
    }

    fn collect_unlinked(&mut self, idx: &VaultIndex) -> Vec<RefGroup> {
        let names = self.names();
        let mut groups = Groups::default();
        for u in idx.unlinked_references(&paths::normalize(&self.path)) {
            let r = RefItem {
                line: u.line,
                text: u.excerpt.clone(),
                html: highlight_html(
                    &u.excerpt,
                    &mention_positions(&u.excerpt, &names),
                    &self.st.palette.highlight_background,
                ),
                ..RefItem::default()
            };
            groups.group_in(idx, &u.path).refs.push(r);
        }
        groups.list
    }

    /// Links the first mention on `line` of `content` (from `source`). The new content ("" when
    /// nothing was found).
    fn linked_content(
        &self,
        idx: Option<&VaultIndex>,
        source: &str,
        content: &str,
        line: usize,
    ) -> String {
        let target = paths::normalize(&self.path);
        let names = self.names();
        let edit = link_mention_edit(
            content,
            line as i64,
            &names,
            Some(&|mention: &str| mention_link(idx, mention, &target, source)),
        );
        if edit.ok() {
            edit.content
        } else {
            String::new()
        }
    }

    /// Unlinked mode: turns the mention of ref row `row` into a `[[link]]` to `path` in its
    /// file. False when the mention is no longer there (the file changed) or the write failed.
    pub fn link_mention(&mut self, row: usize) -> bool {
        let Some(host) = self.st.base.host.clone() else {
            return false;
        };
        let Some(r) = self.st.rows.get(row).cloned() else {
            return false;
        };
        if self.mode != "unlinked" || r.header {
            return false;
        }
        let content = host.read_file(&r.path);
        let linked = {
            let idx = host.index();
            self.linked_content(idx.as_deref(), &r.path, &content, r.item.line)
        };
        if linked.is_empty() || linked == content {
            self.st.base.schedule(0); // the mention is gone: the list is out of date
            return false;
        }
        let ok = host.write_file(&r.path, &linked);
        self.st.base.schedule(0);
        ok
    }

    /// Unlinked mode: links every listed mention; returns how many were linked.
    pub fn link_all(&mut self) -> usize {
        let Some(host) = self.st.base.host.clone() else {
            return 0;
        };
        if self.mode != "unlinked" {
            return 0;
        }
        // Every listed mention, also of collapsed groups: from the index, grouped by file.
        let mut lines: HashMap<String, Vec<usize>> = HashMap::new();
        let mut order: Vec<String> = Vec::new();
        {
            let Some(idx) = host.index() else {
                return 0;
            };
            for u in idx.unlinked_references(&paths::normalize(&self.path)) {
                let p = u.path.to_string();
                if !lines.contains_key(&p) {
                    order.push(p.clone());
                }
                lines.entry(p).or_default().push(u.line);
            }
        }
        let mut linked = 0usize;
        for source in order {
            let original = host.read_file(&source);
            let mut content = original.clone();
            let mut here = 0usize;
            for line in lines.get(&source).cloned().unwrap_or_default() {
                let next = {
                    let idx = host.index();
                    self.linked_content(idx.as_deref(), &source, &content, line)
                };
                if !next.is_empty() && next != content {
                    content = next;
                    here += 1;
                }
            }
            if here > 0 && content != original && host.write_file(&source, &content) {
                linked += here;
            }
        }
        self.st.base.schedule(0);
        linked
    }
}

grouped_refs_api!(BacklinksModel);

impl WorkspaceList for BacklinksModel {
    fn base(&self) -> &ListBase {
        &self.st.base
    }

    fn base_mut(&mut self) -> &mut ListBase {
        &mut self.st.base
    }

    fn rows(&self) -> usize {
        self.st.rows.len()
    }

    fn workspace_reset(&mut self) {
        self.st.macro_reads.borrow_mut().clear();
    }

    fn affected_by(&self, changes: &IndexChanges) -> bool {
        self.st.affected_by(changes, &|n| self.may_now_reference(n))
    }

    fn refresh(&mut self) {
        let host = self.host();
        let mut groups = Vec::new();
        if let Some(h) = host.as_ref()
            && h.is_open()
            && let Some(idx) = h.index()
        {
            groups = self.collect(&idx);
        }
        self.st.publish(groups);
    }
}

// ---- TagBlocksModel -----------------------------------------------------------------------------------

/// A sub-tag of the tag listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubTag {
    pub tag: String,
    pub display: String,
    pub count: usize,
}

/// The blocks and pages carrying a tag (and its sub-tags).
#[derive(Debug)]
pub struct TagBlocksModel {
    st: RefsState,
    tag: String,
    display: String,
    sub_tags: Vec<SubTag>,
}

impl Default for TagBlocksModel {
    fn default() -> Self {
        TagBlocksModel::new()
    }
}

impl TagBlocksModel {
    pub fn new() -> Self {
        TagBlocksModel {
            st: RefsState::new(false),
            tag: String::new(),
            display: String::new(),
            sub_tags: Vec::new(),
        }
    }

    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// The tag (without '#'; any case); sub-tags ("praca/projekt" under "praca") are included.
    pub fn set_tag(&mut self, tag: &str) {
        let key = normalize_tag(tag);
        if self.tag == key {
            return;
        }
        self.tag = key.clone();
        self.display = key;
        self.st.base.core.signal("tagChanged");
        self.st.base.schedule(0);
    }

    /// The tag's display spelling as first written ("Praca").
    pub fn display(&self) -> &str {
        &self.display
    }

    /// The direct and deeper sub-tags.
    pub fn sub_tags(&self) -> &[SubTag] {
        &self.sub_tags
    }

    /// The parent tag ("praca" for "praca/projekt"; "" at the top).
    pub fn parent_tag(&self) -> String {
        match self.tag.rfind('/') {
            Some(slash) if slash > 0 => self.tag[..slash].to_string(),
            _ => String::new(),
        }
    }

    fn collect(&mut self, idx: &VaultIndex) -> Vec<RefGroup> {
        let old_sub = std::mem::take(&mut self.sub_tags);
        let old_display = self.display.clone();
        let groups = self.collect_groups(idx);
        // The display spelling and the sub-tags are published with the totals.
        if self.sub_tags != old_sub || self.display != old_display {
            self.st.base.core.signal("totalsChanged");
        }
        groups
    }

    fn collect_groups(&mut self, idx: &VaultIndex) -> Vec<RefGroup> {
        let mut groups = Vec::new();
        if self.tag.is_empty() {
            return groups;
        }
        let prefix = format!("{}/", self.tag);
        let tag = self.tag.clone();
        let matches = |t: &str| t == tag || t.starts_with(&prefix);
        let mut notes: HashSet<String> = HashSet::new();
        for tc in idx.tags().iter() {
            let exact = tc.tag == self.tag;
            if !exact && !tc.tag.starts_with(&prefix) {
                continue;
            }
            if exact {
                self.display = if tc.display.is_empty() {
                    tc.tag.clone()
                } else {
                    tc.display.clone()
                };
            } else {
                self.sub_tags.push(SubTag {
                    tag: tc.tag.clone(),
                    display: tc.display.clone(),
                    count: tc.count,
                });
            }
            for p in &tc.paths {
                notes.insert(p.to_string());
            }
        }
        let mut ordered: Vec<String> = notes.into_iter().collect();
        sort_notes(&mut ordered, idx);
        for path in &ordered {
            let Some(note) = idx.note(path) else { continue };
            let mut g = RefsState::group_for(idx, path);
            for (i, block) in note.blocks.iter().enumerate() {
                if block.tags.iter().any(|t| matches(t.as_str())) {
                    g.refs.push(RefsState::ref_for_block(idx, path, i));
                }
            }
            g.page_level = page_tags(note).iter().any(|t| matches(t.as_str())) || g.refs.is_empty();
            groups.push(g);
        }
        groups
    }
}

grouped_refs_api!(TagBlocksModel);

impl WorkspaceList for TagBlocksModel {
    fn base(&self) -> &ListBase {
        &self.st.base
    }

    fn base_mut(&mut self) -> &mut ListBase {
        &mut self.st.base
    }

    fn rows(&self) -> usize {
        self.st.rows.len()
    }

    fn workspace_reset(&mut self) {
        self.st.macro_reads.borrow_mut().clear();
    }

    fn affected_by(&self, changes: &IndexChanges) -> bool {
        self.st.affected_by(changes, &|_| true)
    }

    fn refresh(&mut self) {
        let host = self.host();
        let mut groups = Vec::new();
        if let Some(h) = host.as_ref()
            && h.is_open()
            && let Some(idx) = h.index()
        {
            groups = self.collect(&idx);
        }
        self.st.publish(groups);
    }
}
