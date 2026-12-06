//! An in-memory [`PlanningHost`] for tests (`planningtest.h`'s `makeIndex`): a vault index built
//! from (path, content) pairs and a clock the test moves. The test edits the index with
//! [`FakePlanningHost::edit`], which says whether the index's `changed()` would have fired; the
//! test then tells each model (`index_changed()`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use brulion_index::{Links, VaultIndex};
use brulion_markdown::{MacroSpan, MacroView, MacroViewState, VaultConfig};
use jiff::civil::{Date, DateTime, date};

use crate::host::PlanningHost;

/// A host over a [`VaultIndex`] of its own.
#[derive(Debug)]
pub struct FakePlanningHost {
    index: RefCell<Option<VaultIndex>>,
    now: Cell<DateTime>,
    mono: Cell<i64>,
    mono_step: Cell<i64>,
    macros_on: Cell<bool>,
    macro_views: RefCell<HashMap<String, MacroView>>,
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
            mono: Cell::new(0),
            mono_step: Cell::new(0),
            macros_on: Cell::new(false),
            macro_views: RefCell::new(HashMap::new()),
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
        // (`end_batch` hands the coalesced notification over when it ends the outermost batch.)
        let ended = index.end_batch(Links::Now);
        index.take_changed() || ended
    }

    /// Sets the host's clock.
    pub fn set_now(&self, now: DateTime) {
        self.now.set(now);
    }

    /// Sets the host's clock to noon of a day.
    pub fn set_today(&self, day: Date) {
        self.now.set(day.at(12, 0, 0, 0));
    }

    /// What the macro `extension/name[ arguments]` shows; the host computes macros from now on and
    /// says so (the test tells the model: `macros_changed()`). A macro not set is pending.
    pub fn set_macro_view(&self, macro_name: &str, view: MacroView) {
        self.macros_on.set(true);
        self.macro_views
            .borrow_mut()
            .insert(macro_name.to_owned(), view);
    }

    /// Every reading of the monotonic clock moves it on by `ns` (what a step "costs" in a test).
    pub fn set_clock_step_ns(&self, ns: i64) {
        self.mono_step.set(ns);
    }

    /// Moves the monotonic clock on.
    pub fn advance_ns(&self, ns: i64) {
        self.mono.set(self.mono.get() + ns);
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

    fn monotonic_ns(&self) -> i64 {
        let now = self.mono.get();
        self.mono.set(now + self.mono_step.get());
        now
    }

    fn renders_macros(&self) -> bool {
        self.macros_on.get()
    }

    fn macro_view(&self, span: &MacroSpan, _path: &str) -> MacroView {
        // By "extension/name arguments", as the editor's fake host keys them.
        let mut name = format!("{}/{}", span.extension, span.name);
        if !span.arguments.is_empty() {
            name.push(' ');
            name.push_str(&span.arguments);
        }
        self.macro_views
            .borrow()
            .get(&name)
            .cloned()
            .unwrap_or(MacroView {
                state: MacroViewState::Pending,
                ..MacroView::default()
            })
    }
}
