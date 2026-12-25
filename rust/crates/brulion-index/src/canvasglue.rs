//! The canvas module as the index reads it (`canvas/indextext.h`, `brulion-canvas`): a canvas is
//! indexed as a note of its cards' Markdown text, and a move rewrites its file's paths and links.

use std::sync::Arc;

pub use brulion_canvas::ReadError as CanvasError;
use brulion_canvas::{IndexSegment, IndexText};
use brulion_markdown::{ParsedNote, VaultConfig};

/// Is `path` a canvas file by its name (".canvas", any case)?
pub fn is_canvas_path(path: &str) -> bool {
    brulion_canvas::is_canvas_path(path)
}

/// Why a file's text is no canvas; `None` for one.
pub fn read_error(file: &str) -> Option<CanvasError> {
    brulion_canvas::read_canvas(file).err()
}

/// The cards' text of a canvas file and which lines are whose (empty for a file that is no
/// canvas).
pub fn index_text_of_file(file: &str) -> IndexText {
    brulion_canvas::index_text_of_file(file)
}

/// The index's ParsedNote of a canvas's text: each card parsed on its own.
pub fn index_note(
    path: &str,
    text: &Arc<str>,
    segments: &[IndexSegment],
    config: &VaultConfig,
) -> ParsedNote {
    brulion_canvas::index_note(path, text, segments, config)
}

/// The canvas file with each text node's text through `text` and each file path through `path`,
/// and the number of paths changed; `None` when it is no canvas.
pub fn rewrite_canvas(
    file_text: &str,
    text: &mut dyn FnMut(&str) -> String,
    path: &mut dyn FnMut(&str) -> String,
) -> Option<(String, usize)> {
    brulion_canvas::rewrite_canvas(file_text, text, path)
}
