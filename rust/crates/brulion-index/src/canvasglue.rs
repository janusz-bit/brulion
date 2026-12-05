//! The canvas module as the index reads it (`canvas/indextext.h`, `brulion-canvas`): a canvas is
//! indexed as a note of its cards' Markdown text, and a move rewrites its file's paths and links.

use brulion_markdown::{ParsedNote, VaultConfig};

/// Is `path` a canvas file by its name (".canvas", any case)?
pub fn is_canvas_path(path: &str) -> bool {
    brulion_canvas::is_canvas_path(path)
}

/// The cards' text of a canvas file ("" for a file that is no canvas).
pub fn index_text_of_file(file: &str) -> String {
    brulion_canvas::index_text_of_file(file).text
}

/// The index's ParsedNote of a canvas's text.
pub fn index_note(path: &str, text: &str, config: &VaultConfig) -> ParsedNote {
    brulion_canvas::index_note(path, text, config)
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
