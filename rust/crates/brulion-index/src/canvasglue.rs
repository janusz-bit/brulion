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

/// What the index does not know of a canvas that it read.
#[derive(Debug, Default)]
pub struct BesideIndex {
    /// The files named by nodes that are of none of the types Brulion knows, though they have a
    /// `file`.
    pub files: Vec<String>,
    /// The Markdown of the cards that leave a formula or a comment open. The index has it with the
    /// end that closes it, which makes code of what a note would read (`#tags`, queries).
    pub open_texts: Vec<String>,
}

/// (No guess from the text whether there is a node of another type: a card without a file, or a
/// `type` within a plugin's own data, looks like one, too.)
pub fn beside_index(file: &str) -> BesideIndex {
    let mut words = file.match_indices("\"file\"");
    let has_file = words.any(|(at, word)| file[at + word.len()..].trim_start().starts_with(':'));
    if !has_file && !["$$", "<!--", "\\u"].iter().any(|sign| file.contains(sign)) {
        return BesideIndex::default();
    }
    let mut out = BesideIndex::default();
    for node in brulion_canvas::read_canvas(file)
        .map(|c| c.nodes)
        .unwrap_or_default()
    {
        if !node.is_file() && !node.is_link() && !node.is_group() {
            out.open_texts.extend(brulion_canvas::open_text(&node.text));
        }
        if !node.is_file() && !node.file.is_empty() {
            out.files.push(node.file);
        }
    }
    out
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
