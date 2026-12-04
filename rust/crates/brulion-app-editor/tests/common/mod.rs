//! The tests' fixture (the C++ tests' `Fixture`): a controller on one page of a [`FakeEditorHost`].
#![allow(dead_code)]

use std::rc::Rc;

use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::EditorHost;
use brulion_app_editor::model::{ModelEvent, RowData};

/// A controller showing `path` of its own host (saved at once: no save delay).
pub struct Fixture {
    pub host: Rc<FakeEditorHost>,
    pub page: PageController,
    pub path: String,
}

impl Fixture {
    /// The page `path` holding `content`, the clock fixed at `now` ("" = none).
    pub fn new(path: &str, content: &str, now: &str) -> Self {
        Self::with(path, content, now, |_, _| {})
    }

    /// [`Fixture::new`] with `prepare` run before the host is set (the vault's settings, the
    /// controller's locale).
    pub fn with(
        path: &str,
        content: &str,
        now: &str,
        prepare: impl FnOnce(&FakeEditorHost, &mut PageController),
    ) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(path, content);
        let mut page = PageController::new();
        if !now.is_empty() {
            page.set_now(now);
        }
        page.set_save_delay(0);
        prepare(&host, &mut page);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(path);
        let mut f = Fixture {
            host,
            page,
            path: path.to_owned(),
        };
        f.page.take_events();
        f.page.take_model_events();
        f
    }

    pub fn text(&self) -> String {
        self.page.text()
    }

    pub fn file(&self) -> String {
        self.host.file(&self.path)
    }

    pub fn row(&self, row: usize) -> RowData {
        self.page
            .blocks()
            .row(row)
            .unwrap_or_else(|| panic!("no row {row}"))
    }

    pub fn count(&self) -> usize {
        self.page.blocks().count()
    }

    /// The host's signals delivered (what Qt's direct connections did at once).
    pub fn pump(&mut self) {
        for e in self.host.take_events() {
            self.page.handle_host_event(&e);
        }
    }

    /// Another program wrote the file (the host's signal delivered).
    pub fn external_write(&mut self, content: &str) {
        let path = self.path.clone();
        self.host.external_write(&path, content);
        self.pump();
    }

    /// The controller's signals since the last call, of the kind `matches` picks.
    pub fn count_events(&mut self, matches: impl Fn(&ControllerEvent) -> bool) -> usize {
        self.page
            .take_events()
            .iter()
            .filter(|e| matches(e))
            .count()
    }

    pub fn model_events(&mut self) -> Vec<ModelEvent> {
        self.page.take_model_events()
    }
}
