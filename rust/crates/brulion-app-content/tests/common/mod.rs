//! The fixtures of the content models' tests (`tests/app/content/tst_content_models.cpp`): a
//! [`FakeContentHost`] in place of the real `Workspace` on a temporary folder, and a
//! [`ViewMirror`] that follows a model's events as a view does (the C++'s
//! `QAbstractItemModelTester`): after every refresh what the view was told must be what the model
//! holds.

#![allow(dead_code)]

use std::rc::Rc;

use brulion_app_content::events::{ListView, ModelEvent};
use brulion_app_content::fake_host::FakeContentHost;
use brulion_app_content::host::ContentHost;
use brulion_app_content::listcore::WorkspaceList;

/// A notebook with these files.
pub fn open(files: &[(&str, &str)]) -> Rc<FakeContentHost> {
    Rc::new(FakeContentHost::with_files(files))
}

/// The host as the models hold it.
pub fn dynhost(host: &Rc<FakeContentHost>) -> Rc<dyn ContentHost> {
    host.clone()
}

/// A model on `host` with its mirror.
pub fn start<M: WorkspaceList + ListView>(
    mut model: M,
    host: &Rc<FakeContentHost>,
) -> (M, ViewMirror) {
    model.set_host(Some(dynhost(host)));
    let mirror = ViewMirror::new(&model);
    (model, mirror)
}

/// Recomputes the rows now and checks the view followed.
pub fn refresh<M: WorkspaceList + ListView>(model: &mut M, mirror: &mut ViewMirror) {
    model.refresh_now();
    mirror.assert_current(&*model);
}

/// The host tells the models what the real one does after a write: the revision and the index.
pub fn changed<M: WorkspaceList>(model: &mut M) {
    model.on_revision_changed();
    model.on_index_changed();
}

pub fn role(m: &dyn ListView, name: &str) -> usize {
    m.role_names()
        .iter()
        .position(|n| *n == name)
        .unwrap_or_else(|| panic!("no role {name}"))
}

/// A role of every row.
pub fn col(m: &dyn ListView, name: &str) -> Vec<String> {
    let r = role(m, name);
    (0..m.row_count()).map(|i| m.role_value(i, r)).collect()
}

/// A role of one row.
pub fn val(m: &dyn ListView, row: usize, name: &str) -> String {
    m.role_value(row, role(m, name))
}

pub fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// How many of the model's events are `ev`.
pub fn count(m: &dyn ListView, ev: &ModelEvent) -> usize {
    m.events().iter().filter(|e| *e == ev).count()
}

/// How many times the model told `name` (a property's signal).
pub fn signals(m: &dyn ListView, name: &str) -> usize {
    m.events()
        .iter()
        .filter(|e| matches!(e, ModelEvent::Signal(n) if *n == name))
        .count()
}

pub fn resets(m: &dyn ListView) -> usize {
    count(m, &ModelEvent::Reset)
}

pub fn removals(m: &dyn ListView) -> usize {
    m.events()
        .iter()
        .filter(|e| matches!(e, ModelEvent::Removed { .. }))
        .count()
}

/// What a view knows of the model from its events (`ViewMirror`), and the checks
/// `QAbstractItemModelTester` makes of each event's range.
pub struct ViewMirror {
    /// The values a view shows; `None`: (re)fetched at the next look.
    rows: Vec<Vec<Option<String>>>,
    seen: usize,
    roles: usize,
}

impl ViewMirror {
    pub fn new(model: &dyn ListView) -> Self {
        let mut m = ViewMirror {
            rows: Vec::new(),
            seen: model.events().len(),
            roles: model.role_names().len(),
        };
        m.reset(model.row_count());
        m.fetch(model);
        m
    }

    fn reset(&mut self, count: usize) {
        self.rows = vec![vec![None; self.roles]; count];
    }

    fn fetch(&mut self, model: &dyn ListView) {
        for (r, row) in self.rows.iter_mut().enumerate() {
            if r >= model.row_count() {
                continue;
            }
            for (k, cell) in row.iter_mut().enumerate() {
                if cell.is_none() {
                    *cell = Some(model.role_value(r, k));
                }
            }
        }
    }

    /// Replays the model's events since the last look; panics on an event no model may send.
    pub fn follow(&mut self, model: &dyn ListView) {
        let events = model.events();
        if self.seen > events.len() {
            // Taken elsewhere: what the view was told is unknown, it starts over.
            *self = ViewMirror::new(model);
            return;
        }
        for e in &events[self.seen..] {
            let n = self.rows.len();
            match e {
                ModelEvent::Reset => self.reset(model.row_count()),
                ModelEvent::Inserted { first, last } => {
                    let (first, last) = (*first, *last);
                    assert!(
                        first <= n && first <= last,
                        "rowsInserted({first}, {last}) with {n} rows"
                    );
                    for r in first..=last {
                        self.rows.insert(r, vec![None; self.roles]);
                    }
                }
                ModelEvent::Removed { first, last } => {
                    let (first, last) = (*first, *last);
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
                    let (first, last, destination) = (*first, *last, *destination);
                    assert!(
                        first <= last && last < n && destination <= n,
                        "rowsMoved({first}, {last}, {destination}) with {n} rows"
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
                    let (first, last) = (*first, *last);
                    assert!(
                        first <= last && last < n,
                        "dataChanged({first}, {last}) with {n} rows"
                    );
                    for row in &mut self.rows[first..=last] {
                        if roles.is_all() {
                            row.iter_mut().for_each(|v| *v = None);
                        } else {
                            for (k, cell) in row.iter_mut().enumerate() {
                                if roles.has(k) {
                                    *cell = None;
                                }
                            }
                        }
                    }
                }
                ModelEvent::CountChanged | ModelEvent::Signal(_) => {}
            }
        }
        self.seen = events.len();
        self.fetch(model);
    }

    /// "row/role: shown → actual" for every stale value (empty: the view is current).
    pub fn stale(&mut self, model: &dyn ListView) -> Vec<String> {
        self.follow(model);
        let mut out = Vec::new();
        if self.rows.len() != model.row_count() {
            out.push(format!("rows: {} → {}", self.rows.len(), model.row_count()));
        }
        for (r, shown) in self.rows.iter().enumerate().take(model.row_count()) {
            for (k, name) in model.role_names().iter().enumerate() {
                let actual = model.role_value(r, k);
                if shown[k].as_deref() != Some(actual.as_str()) {
                    out.push(format!("{r}/{name}: {:?} → {actual}", shown[k]));
                }
            }
        }
        out
    }

    /// The view shows what the model holds.
    pub fn assert_current(&mut self, model: &dyn ListView) {
        let stale = self.stale(model);
        assert!(stale.is_empty(), "the view is stale: {stale:?}");
    }
}

/// The characters of `text` at `positions` (byte offsets), joined (to check highlights readably).
pub fn marked(text: &str, positions: &[usize]) -> String {
    let mut out = String::new();
    let mut last_end: Option<usize> = None;
    for &p in positions {
        if last_end != Some(p) && !out.is_empty() {
            out.push('|');
        }
        let c = text[p..].chars().next().expect("a position at a character");
        out.push(c);
        last_end = Some(p + c.len_utf8());
    }
    out
}
