//! What the tests of embeds, attachments and transclusions add to `tests/common` (its `Fixture`):
//! a fixture on a host the test made ([`fixture_on`]), what they read of it ([`Embeds`]), readers
//! of the `ValueMap`s of the `embeds` and `transclusions` roles, small pictures.

#![allow(dead_code)]

use std::rc::Rc;

use brulion_app_editor::controller::{ControllerEvent, PageController};
use brulion_app_editor::fake_host::FakeEditorHost;
use brulion_app_editor::host::{EditorHost, ValueMap};
use brulion_app_editor::model::{BlockListModel, ModelEvent};
use brulion_markdown::Value;

#[allow(unused_imports)]
pub use crate::common::{Fixture, NOW, PAGE};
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

/// A page controller on `host` as it is (the C++ tests that build their own host).
pub fn fixture_on(host: Rc<FakeEditorHost>, path: &str) -> Fixture {
    let mut page = PageController::new();
    page.set_now(NOW);
    page.set_host(Some(host.clone() as Rc<dyn EditorHost>));
    page.set_path(path);
    host.take_events();
    page.take_events();
    page.take_model_events();
    let clipboard = crate::common::install_clipboard();
    Fixture { host, page, clipboard }
}

/// What these tests read of a [`Fixture`]: the `embeds` and `transclusions` roles, the
/// controller's events about attachments, the model's `dataChanged`.
pub trait Embeds {
    fn model(&self) -> &BlockListModel;
    fn embeds(&self, row: usize) -> Vec<ValueMap>;
    fn embed(&self, row: usize, k: usize) -> ValueMap;
    fn transclusions(&self, row: usize) -> Vec<ValueMap>;
    /// The fetches of pictures from the internet finished, their signals handed to the page.
    fn complete_fetches(&mut self);
    /// The names of `attachmentFailed` since the last call (the controller's other events are
    /// dropped).
    fn failed(&mut self) -> Vec<String>;
    /// `webPicturesDownloaded` since the last call: (stored, failed) of each.
    fn downloaded(&mut self) -> Vec<(usize, Vec<String>)>;
    /// The rows the model's `dataChanged` covered since the last call.
    fn changed_rows(&mut self) -> Vec<usize>;
    /// How many `dataChanged` since the last call.
    fn changed_count(&mut self) -> usize;
}

impl Embeds for Fixture {
    fn model(&self) -> &BlockListModel {
        self.page.blocks()
    }

    fn embeds(&self, row: usize) -> Vec<ValueMap> {
        self.model().embeds_at(row)
    }

    fn embed(&self, row: usize, k: usize) -> ValueMap {
        self.embeds(row).get(k).cloned().unwrap_or_default()
    }

    fn transclusions(&self, row: usize) -> Vec<ValueMap> {
        self.model().transclusions_at(row)
    }

    fn complete_fetches(&mut self) {
        self.pump();
        self.host.complete_fetches();
        self.pump();
    }

    fn failed(&mut self) -> Vec<String> {
        self.page
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                ControllerEvent::AttachmentFailed(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    fn downloaded(&mut self) -> Vec<(usize, Vec<String>)> {
        self.page
            .take_events()
            .into_iter()
            .filter_map(|e| match e {
                ControllerEvent::WebPicturesDownloaded { stored, failed } => Some((stored, failed)),
                _ => None,
            })
            .collect()
    }

    fn changed_rows(&mut self) -> Vec<usize> {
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

    fn changed_count(&mut self) -> usize {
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
