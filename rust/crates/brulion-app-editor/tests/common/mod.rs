//! What the controller's tests share (`tst_editor_controller.cpp`'s namespace): the `Fixture` — a
//! `PageController` over a `FakeEditorHost` with a fixed clock —, a `ViewMirror` that follows the
//! model's events as a view does (and checks them as `QAbstractItemModelTester` would), and the
//! helpers `blocks_of`, `indexed_of`, `verify_reload`.
//!
//! The C++'s tester and mirror run inside each signal; here the model's events are replayed when a
//! test looks (`stale()`), every row a view fetches read then. Ranges are checked against the rows
//! the mirror knows at each event.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use brulion_app_editor::controller::PageController;
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::{BlockListModel, ModelEvent, Role, RowData};
use brulion_markdown::{BlockDocument, VaultConfig, parse_note};

pub mod script;

pub const PAGE: &str = "Notatki/Strona.md";
pub const NOW: &str = "2026-10-15 10:00";

/// A UTF-16 position of `text` (the C++ row's) as a byte offset.
pub fn u8at(text: &str, utf16: isize) -> isize {
    if utf16 < 0 {
        return utf16;
    }
    brulion_text_offsets::utf8_offset(text, utf16 as usize) as isize
}

/// `text`'s length in UTF-16 units (`QString::size()`).
pub fn u16len(text: &str) -> usize {
    brulion_text_offsets::utf16_len(text)
}

/// Every role a view reads (`roleNames()`, without `uid`: no view shows it).
pub const VIEW_ROLES: [Role; 42] = [
    Role::Raw,
    Role::Body,
    Role::EditText,
    Role::EditOffset,
    Role::Html,
    Role::Depth,
    Role::DocDepth,
    Role::Kind,
    Role::View,
    Role::HeadingLevel,
    Role::Lang,
    Role::HasChildren,
    Role::Collapsed,
    Role::Visible,
    Role::TaskStatus,
    Role::BlockId,
    Role::IsEditing,
    Role::IsSelected,
    Role::IsZoomRoot,
    Role::CalcResults,
    Role::TableData,
    Role::ChartData,
    Role::Embeds,
    Role::OnlyEmbeds,
    Role::Properties,
    Role::Query,
    Role::CalloutType,
    Role::CalloutFolded,
    Role::Line,
    Role::PlainText,
    Role::Transclusions,
    Role::ListMarker,
    Role::PrevKind,
    Role::NoteModeOnly,
    Role::SelectionEdge,
    Role::PropertiesInfo,
    Role::TaskDated,
    Role::Shown,
    Role::TagTint,
    Role::TagTintMode,
    Role::MarginTicks,
    Role::Display,
];

/// The value of `role` in a row's data, as text.
pub fn role_value(d: &RowData, role: Role) -> String {
    match role {
        Role::Display | Role::PlainText => format!("{:?}", d.plain_text),
        Role::Raw => format!("{:?}", d.raw),
        Role::Body => format!("{:?}", d.body),
        Role::EditText => format!("{:?}", d.edit_text),
        Role::EditOffset => d.edit_offset.to_string(),
        Role::Html => d.html.clone(),
        Role::Depth => d.depth.to_string(),
        Role::DocDepth => d.doc_depth.to_string(),
        Role::Kind => d.kind.to_owned(),
        Role::View => d.view.to_owned(),
        Role::HeadingLevel => d.heading_level.to_string(),
        Role::Lang => d.lang.clone(),
        Role::HasChildren => d.has_children.to_string(),
        Role::Collapsed => d.collapsed.to_string(),
        Role::Visible | Role::Shown => d.visible.to_string(),
        Role::TaskStatus => d.task_status.to_owned(),
        Role::BlockId => d.block_id.clone(),
        Role::IsEditing => d.is_editing.to_string(),
        Role::IsSelected => d.is_selected.to_string(),
        Role::IsZoomRoot => d.is_zoom_root.to_string(),
        Role::CalcResults => format!("{:?}", d.calc_results),
        Role::TableData => format!("{:?}", d.table_data),
        Role::ChartData => format!("{:?}", d.chart_data),
        Role::Embeds => format!("{:?}", d.embeds),
        Role::OnlyEmbeds => d.only_embeds.to_string(),
        Role::Properties => format!("{:?}", d.properties),
        Role::Query => format!("{:?}", d.query),
        Role::CalloutType => d.callout_type.clone(),
        Role::CalloutFolded => d.callout_folded.to_string(),
        Role::Line => d.line.to_string(),
        Role::Uid => d.uid.to_string(),
        Role::Transclusions => format!("{:?}", d.transclusions),
        Role::ListMarker => d.list_marker.clone(),
        Role::PrevKind => d.prev_kind.to_owned(),
        Role::NoteModeOnly => d.note_mode_only.to_string(),
        Role::SelectionEdge => d.selection_edge.name().to_owned(),
        Role::PropertiesInfo => format!("{:?}", d.properties_info),
        Role::TaskDated => d.task_dated.to_string(),
        Role::RenderedText => String::new(),
        Role::TagTint => d.tag_tint.clone(),
        Role::TagTintMode => d.tag_tint_mode.to_string(),
        Role::MarginTicks => format!("{:?}", d.margin_ticks),
    }
}

/// Every view role of `row`.
pub fn row_values(model: &BlockListModel, row: usize) -> Vec<String> {
    let d = model.row(row).expect("a row of the model");
    VIEW_ROLES.iter().map(|r| role_value(&d, *r)).collect()
}

fn role_index(role: Role) -> Option<usize> {
    VIEW_ROLES.iter().position(|r| *r == role)
}

/// What a view knows of the model from its events (`ViewMirror`), and the checks
/// `QAbstractItemModelTester` makes of each event's range.
pub struct ViewMirror {
    /// The values a view shows; `None`: (re)fetched at the next look.
    rows: Vec<Vec<Option<String>>>,
    seen: usize,
}

impl ViewMirror {
    pub fn new(model: &BlockListModel) -> Self {
        let mut m = ViewMirror {
            rows: Vec::new(),
            seen: model.events().len(),
        };
        m.reset(model.count());
        m.fetch(model);
        m
    }

    fn reset(&mut self, count: usize) {
        self.rows = vec![vec![None; VIEW_ROLES.len()]; count];
    }

    fn fetch(&mut self, model: &BlockListModel) {
        for (r, row) in self.rows.iter_mut().enumerate() {
            if row.iter().all(Option::is_some) || r >= model.count() {
                continue;
            }
            let values = row_values(model, r);
            for (k, v) in values.into_iter().enumerate() {
                if row[k].is_none() {
                    row[k] = Some(v);
                }
            }
        }
    }

    /// Replays the model's events since the last look; panics on an event no model may send.
    pub fn follow(&mut self, model: &BlockListModel) {
        let events = model.events();
        if self.seen > events.len() {
            self.seen = 0; // taken by someone else: what is left is new
        }
        for e in &events[self.seen..] {
            let n = self.rows.len();
            match *e {
                ModelEvent::Reset => self.reset(model.count()),
                ModelEvent::Inserted { first, last } => {
                    assert!(
                        first <= n && first <= last,
                        "rowsInserted({first}, {last}) with {n} rows"
                    );
                    for r in first..=last {
                        self.rows.insert(r, vec![None; VIEW_ROLES.len()]);
                    }
                }
                ModelEvent::Removed { first, last } => {
                    assert!(
                        first <= last && last < n,
                        "rowsRemoved({first}, {last}) with {n} rows"
                    );
                    self.rows.drain(first..=last);
                }
                ModelEvent::Moved {
                    first,
                    last,
                    destination,
                } => {
                    assert!(
                        first <= last && last < n && destination <= n,
                        "rowsMoved({first}, {last}, {destination})"
                    );
                    assert!(
                        destination < first || destination > last + 1,
                        "rowsMoved onto itself"
                    );
                    let part: Vec<_> = self.rows.drain(first..=last).collect();
                    let dest = if destination > first {
                        destination - part.len()
                    } else {
                        destination
                    };
                    for (k, row) in part.into_iter().enumerate() {
                        self.rows.insert(dest + k, row);
                    }
                }
                ModelEvent::Changed { first, last, roles } => {
                    assert!(
                        first <= last && last < n,
                        "dataChanged({first}, {last}) with {n} rows"
                    );
                    for row in &mut self.rows[first..=last] {
                        if roles.is_all() {
                            row.iter_mut().for_each(|v| *v = None);
                        } else {
                            for role in roles.roles() {
                                if let Some(k) = role_index(role) {
                                    row[k] = None;
                                }
                            }
                        }
                    }
                }
                ModelEvent::CountChanged | ModelEvent::VisibleCountChanged => {}
            }
        }
        self.seen = events.len();
        self.fetch(model);
    }

    /// "row/role: shown → actual" for every stale value (empty: the view is current).
    pub fn stale(&mut self, model: &BlockListModel) -> Vec<String> {
        self.follow(model);
        let mut out = Vec::new();
        if self.rows.len() != model.count() {
            out.push(format!("rows: {} → {}", self.rows.len(), model.count()));
        }
        for r in 0..self.rows.len().min(model.count()) {
            let actual = row_values(model, r);
            for (k, v) in actual.iter().enumerate() {
                if self.rows[r][k].as_deref() != Some(v.as_str()) {
                    out.push(format!(
                        "{r}/{:?}: {:?} → {v}",
                        VIEW_ROLES[k], self.rows[r][k]
                    ));
                }
            }
        }
        out
    }
}

/// A controller on `content` (with a mirror of the model following every event, unless made
/// without one).
pub struct Fixture {
    pub host: Rc<FakeEditorHost>,
    pub page: PageController,
    mirror: RefCell<Option<ViewMirror>>,
    /// The model events `model_events` has handed out.
    events_seen: Cell<usize>,
}

impl Fixture {
    pub fn new(content: &str) -> Self {
        Self::build(content, 0, PAGE, &[], true)
    }

    pub fn with_delay(content: &str, save_delay: u32) -> Self {
        Self::build(content, save_delay, PAGE, &[], true)
    }

    /// No mirror: on pages of thousands of blocks it would take most of the time.
    pub fn without_tester(content: &str, save_delay: u32) -> Self {
        Self::build(content, save_delay, PAGE, &[], false)
    }

    pub fn build(
        content: &str,
        save_delay: u32,
        path: &str,
        others: &[&str],
        tester: bool,
    ) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(path, content);
        host.set_file(
            "Inna.md",
            "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
        );
        for other in others {
            host.set_file(other, "- inna strona o tej nazwie\n");
        }
        let mut page = PageController::new();
        page.set_now(NOW);
        page.set_save_delay(save_delay);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(path);
        let mirror = tester.then(|| ViewMirror::new(page.blocks()));
        let f = Fixture {
            host,
            page,
            mirror: RefCell::new(mirror),
            events_seen: Cell::new(0),
        };
        f.events_seen.set(f.model().events().len());
        f
    }

    pub fn model(&self) -> &BlockListModel {
        self.page.blocks()
    }

    pub fn row(&self, r: usize) -> RowData {
        self.follow();
        self.model().row(r).unwrap_or_else(|| panic!("no row {r}"))
    }

    pub fn edit(&self, r: usize) -> String {
        self.model().edit_text_at(r)
    }

    pub fn text(&self) -> String {
        self.page.text()
    }

    pub fn count(&self) -> usize {
        self.model().count()
    }

    pub fn visible(&self) -> Vec<bool> {
        (0..self.count())
            .map(|r| self.model().is_row_visible(r))
            .collect()
    }

    pub fn uid(&self, r: usize) -> u64 {
        self.model().uid_at(r)
    }

    /// The mirror's checks of the events so far.
    pub fn follow(&self) {
        if let Some(m) = self.mirror.borrow_mut().as_mut() {
            m.follow(self.model());
        }
    }

    /// What the mirror of the model shows wrongly (`view.stale()`; empty: the view is current).
    pub fn stale(&self) -> Vec<String> {
        match self.mirror.borrow_mut().as_mut() {
            Some(m) => m.stale(self.model()),
            None => Vec::new(),
        }
    }

    /// The model's events since the last call (a `QSignalSpy` on its signals), checked by the
    /// mirror first.
    pub fn model_events(&self) -> Vec<ModelEvent> {
        self.follow();
        let events = self.model().events();
        let seen = self.events_seen.get().min(events.len());
        self.events_seen.set(events.len());
        events[seen..].to_vec()
    }

    /// Forgets the model events so far (`spy.clear()`).
    pub fn clear_model_events(&self) {
        let _ = self.model_events();
    }

    /// Pumps the host's signals into the page (what a QTRY_* waited for).
    pub fn pump(&mut self) {
        for e in self.host.take_events() {
            self.page.handle_host_event(&e);
        }
    }

    pub fn external_write(&mut self, path: &str, content: &str) {
        self.host.external_write(path, content);
        self.pump();
    }
}

/// A view's mirror over a fixture made without one (`const ViewMirror view(f.model())`).
pub fn mirror(f: &Fixture) -> ViewMirror {
    f.follow();
    ViewMirror::new(f.model())
}

/// The blocks of a document: kind, depth, block id and body of each.
pub fn blocks_of(doc: &BlockDocument) -> Vec<String> {
    (0..doc.count())
        .map(|i| {
            let e = doc.at(i);
            format!(
                "{}/{}/{}/{}",
                brulion_app_editor::blocktext::kind_name(e.kind),
                e.depth,
                e.block_id,
                e.body
            )
        })
        .collect()
}

/// What the index takes from a note: tasks, block ids, links, tags and reminders.
pub fn indexed_of(content: &str) -> String {
    let n = parse(content);
    let tasks: Vec<&str> = n.tasks.iter().map(|t| t.text.as_str()).collect();
    let ids: Vec<&str> = n.block_ids.keys().map(String::as_str).collect();
    let links: Vec<&str> = n.links.iter().map(|l| l.target.as_str()).collect();
    let reminders: Vec<&str> = n.reminders.iter().map(|r| r.text.as_str()).collect();
    format!(
        "tasks={} ids={} links={} tags={} reminders={}",
        tasks.join("|"),
        ids.join(","),
        links.join(","),
        n.tags.join(","),
        reminders.join("|")
    )
}

pub fn parse(content: &str) -> brulion_markdown::ParsedNote {
    parse_note(
        PAGE,
        content,
        &VaultConfig::default(),
        &jiff::tz::TimeZone::UTC,
    )
}

/// The page saved and opened again in a new controller: its blocks are the ones the editor had.
pub fn verify_reload(f: &mut Fixture) {
    assert!(f.page.save());
    let saved = f.host.file(PAGE);
    assert_eq!(saved, f.text());
    assert_eq!(
        blocks_of(&BlockDocument::new(&saved)),
        blocks_of(f.model().document())
    );
    let mut reopened = PageController::new();
    reopened.set_now(NOW);
    reopened.set_host(Some(f.host.clone() as Rc<dyn EditorHost>));
    reopened.set_path(PAGE);
    assert_eq!(reopened.blocks().count(), f.count());
    for r in 0..f.count() {
        assert_eq!(reopened.blocks().edit_text_at(r), f.edit(r));
    }
}
