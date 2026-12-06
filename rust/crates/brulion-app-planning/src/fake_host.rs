//! An in-memory [`PlanningHost`] for tests (`planningtest.h`'s `makeIndex`): a vault index built
//! from (path, content) pairs and a clock the test moves. The test edits the index with
//! [`FakePlanningHost::edit`], which says whether the index's `changed()` would have fired; the
//! test then tells each model (`index_changed()`).

use std::cell::{Cell, RefCell};

use brulion_index::{Links, VaultIndex};
use brulion_markdown::VaultConfig;
use jiff::civil::{Date, DateTime, date};

use crate::host::PlanningHost;

/// A host over a [`VaultIndex`] of its own.
#[derive(Debug)]
pub struct FakePlanningHost {
    index: RefCell<Option<VaultIndex>>,
    now: Cell<DateTime>,
}

impl FakePlanningHost {
    /// An index with `files` (path, content), the default config, at 2026-10-15 12:00.
    pub fn new(files: &[(&str, &str)]) -> Self {
        Self::with_config(files, VaultConfig::default())
    }

    pub fn with_config(files: &[(&str, &str)], config: VaultConfig) -> Self {
        let mut index = VaultIndex::new(config);
        index.begin_batch(Links::Now);
        for (path, content) in files {
            index.update(path, content);
        }
        index.end_batch(Links::Now);
        index.take_changed();
        FakePlanningHost {
            index: RefCell::new(Some(index)),
            now: Cell::new(date(2026, 10, 15).at(12, 0, 0, 0)),
        }
    }

    /// The vault is closed: no index.
    pub fn close(&self) {
        *self.index.borrow_mut() = None;
    }

    /// Edits the index in one batch; true when `changed()` would fire (the models then get
    /// `index_changed()`).
    pub fn edit(&self, f: impl FnOnce(&mut VaultIndex)) -> bool {
        let mut slot = self.index.borrow_mut();
        let Some(index) = slot.as_mut() else {
            return false;
        };
        index.begin_batch(Links::Now);
        f(index);
        index.end_batch(Links::Now);
        index.take_changed()
    }

    /// Sets the host's clock.
    pub fn set_now(&self, now: DateTime) {
        self.now.set(now);
    }

    /// Sets the host's clock to noon of a day.
    pub fn set_today(&self, day: Date) {
        self.now.set(day.at(12, 0, 0, 0));
    }

    /// Reads the index in a test.
    pub fn read<R>(&self, f: impl FnOnce(&VaultIndex) -> R) -> Option<R> {
        self.index.borrow().as_ref().map(f)
    }
}

impl PlanningHost for FakePlanningHost {
    fn with_index(&self, f: &mut dyn FnMut(Option<&VaultIndex>)) {
        f(self.index.borrow().as_ref());
    }

    fn now(&self) -> DateTime {
        self.now.get()
    }
}
