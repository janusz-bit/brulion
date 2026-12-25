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

/// The files named by nodes that are of none of the types Brulion knows, though they have a `file`.
/// The canvas is read only when its text has such a node.
pub fn files_of_unknown_nodes(file: &str) -> Vec<String> {
    let is_after = |text: &str, sign: char| text.trim_end().strip_suffix(sign).map(str::len);
    let (mut keys, mut types) = (0, 0);
    for (at, word) in file.match_indices("\"file\"") {
        if file[at + word.len()..].trim_start().starts_with(':') {
            keys += 1;
        } else if is_after(&file[..at], ':')
            .is_some_and(|end| file[..end].trim_end().ends_with("\"type\""))
        {
            types += 1;
        }
    }
    if keys <= types {
        return Vec::new();
    }
    brulion_canvas::read_canvas(file)
        .map(|c| c.nodes)
        .unwrap_or_default()
        .into_iter()
        .filter(|n| !n.is_file() && !n.file.is_empty())
        .map(|n| n.file)
        .collect()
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
