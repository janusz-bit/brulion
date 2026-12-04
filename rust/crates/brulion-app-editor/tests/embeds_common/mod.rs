//! What the tests of embeds, attachments and transclusions share (`tst_editor_controller.cpp`'s
//! `Fixture`): a `PageController` over a `FakeEditorHost` with a fixed clock, `Inna.md` beside the
//! page, and readers of the `ValueMap`s of the `embeds` and `transclusions` roles. (Kept apart
//! from `tests/common`, which other streams of the port grow.)

#![allow(dead_code)]

use std::rc::Rc;

use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, ValueMap};
use brulion_app_editor::model::{BlockListModel, ModelEvent};
use brulion_markdown::Value;

pub const PAGE: &str = "Notatki/Strona.md";
pub const NOW: &str = "2026-10-15 10:00";
/// A 1×1 PNG (the C++ tests' base64 one).
pub const PNG_1X1: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0b, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x60, 0x00, 0x02, 0x00,
    0x00, 0x05, 0x00, 0x01, 0xe9, 0xfa, 0xdc, 0xd8, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44,
    0xae, 0x42, 0x60, 0x82,
];

/// A PNG header of a `width` × `height` picture (enough for its size; not decodable).
pub fn png_of_size(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R',
    ];
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
    out
}

pub struct Fixture {
    pub host: Rc<FakeEditorHost>,
    pub page: PageController,
}

impl Fixture {
    pub fn new(content: &str) -> Self {
        Self::at(content, 0, PAGE)
    }

    pub fn with_delay(content: &str, save_delay: u32) -> Self {
        Self::at(content, save_delay, PAGE)
    }

    pub fn at(content: &str, save_delay: u32, path: &str) -> Self {
        let host = Rc::new(FakeEditorHost::new());
        host.set_file(path, content);
        host.set_file(
            "Inna.md",
            "- Blok z innej strony #inne ^inny1\n- Drugi blok\n",
        );
        let mut page = PageController::new();
        page.set_now(NOW);
        page.set_save_delay(save_delay);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(path);
        host.take_events();
        page.take_events();
        page.take_model_events();
        Fixture { host, page }
    }

    /// A controller on the host as it is (no files set: the C++ tests that build their own).
    pub fn on(host: Rc<FakeEditorHost>, path: &str) -> Self {
        let mut page = PageController::new();
        page.set_now(NOW);
        page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
        page.set_path(path);
        host.take_events();
        page.take_events();
        page.take_model_events();
        Fixture { host, page }
    }

    pub fn model(&self) -> &BlockListModel {
        self.page.blocks()
    }

    pub fn edit(&self, row: usize) -> String {
        self.model().edit_text_at(row)
    }

    pub fn text(&self) -> String {
        self.page.text()
    }

    pub fn count(&self) -> usize {
        self.model().count()
    }

    pub fn embeds(&self, row: usize) -> Vec<ValueMap> {
        self.model().embeds_at(row)
    }

    pub fn embed(&self, row: usize, k: usize) -> ValueMap {
        self.embeds(row).get(k).cloned().unwrap_or_default()
    }

    pub fn transclusions(&self, row: usize) -> Vec<ValueMap> {
        self.model().transclusions_at(row)
    }

    /// The host's signals handed to the page until there are none (what a QTRY_* waited for).
    pub fn pump(&mut self) {
        loop {
            let events = self.host.take_events();
            if events.is_empty() {
                return;
            }
            for e in &events {
                self.page.handle_host_event(e);
            }
        }
    }

    /// The fetches of pictures from the internet finished, their signals handed to the page.
    pub fn complete_fetches(&mut self) {
        self.pump();
        self.host.complete_fetches();
        self.pump();
    }

    /// The names of `attachmentFailed` since the last call (the controller's other events are
    /// dropped).
    pub fn failed(&mut self) -> Vec<String> {
        self.page
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                ControllerEvent::AttachmentFailed(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    /// `webPicturesDownloaded` since the last call: (stored, failed) of each.
    pub fn downloaded(&mut self) -> Vec<(usize, Vec<String>)> {
        self.page
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                ControllerEvent::WebPicturesDownloaded { stored, failed } => Some((stored, failed)),
                _ => None,
            })
            .collect()
    }

    /// The rows the model's `dataChanged` covered since the last call.
    pub fn changed_rows(&mut self) -> Vec<usize> {
        let mut rows = Vec::new();
        for e in self.page.take_model_events() {
            if let ModelEvent::Changed { first, last, .. } = e {
                rows.extend(first..=last);
            }
        }
        rows.sort_unstable();
        rows.dedup();
        rows
    }

    /// How many `dataChanged` since the last call.
    pub fn changed_count(&mut self) -> usize {
        self.page
            .take_model_events()
            .iter()
            .filter(|e| matches!(e, ModelEvent::Changed { .. }))
            .count()
    }
}

/// A string value of a map ("" when missing).
pub fn st(m: &ValueMap, key: &str) -> String {
    match m.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_qstring(),
        None => String::new(),
    }
}

/// A boolean value of a map (false when missing).
pub fn bo(m: &ValueMap, key: &str) -> bool {
    matches!(m.get(key), Some(Value::Bool(true)))
}

/// A number of a map (0 when missing).
pub fn int(m: &ValueMap, key: &str) -> i64 {
    match m.get(key) {
        Some(Value::Int(i)) => *i,
        Some(Value::Double(d)) => *d as i64,
        _ => 0,
    }
}

pub fn dbl(m: &ValueMap, key: &str) -> f64 {
    match m.get(key) {
        Some(Value::Int(i)) => *i as f64,
        Some(Value::Double(d)) => *d,
        _ => 0.0,
    }
}

/// The list of maps under `key`.
pub fn maps(m: &ValueMap, key: &str) -> Vec<ValueMap> {
    match m.get(key) {
        Some(Value::List(l)) => l
            .iter()
            .map(|v| match v {
                Value::Map(m) => m.clone(),
                _ => ValueMap::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `QUrl::fromLocalFile(path)` as text.
pub fn file_url(path: &str) -> String {
    format!(
        "file://{}",
        path.replace('%', "%25")
            .replace(' ', "%20")
            .replace('#', "%23")
    )
}
