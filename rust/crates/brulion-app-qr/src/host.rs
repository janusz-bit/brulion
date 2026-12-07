//! Narrow host trait for [`crate::QrShare`]: resolves `((id))` block references when formatting
//! a note as plain text (`EditorHost::blockText`).

use std::collections::HashMap;

/// What [`crate::QrShare`] asks of the notebook host.
pub trait QrHost {
    /// The text of the block a `((id))` reference names (`EditorHost::blockText`); an empty string
    /// means unknown (the reference stays as written).
    fn block_text(&self, id: &str) -> String;
}

/// An in-memory [`QrHost`] backed by a map of block id → block text (for tests and callers that
/// pre-resolve referenced blocks).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MapQrHost {
    pub blocks: HashMap<String, String>,
}

impl MapQrHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, id: impl Into<String>, text: impl Into<String>) {
        self.blocks.insert(id.into(), text.into());
    }
}

impl QrHost for MapQrHost {
    fn block_text(&self, id: &str) -> String {
        self.blocks.get(id).cloned().unwrap_or_default()
    }
}
