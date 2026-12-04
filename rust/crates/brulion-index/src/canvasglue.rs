//! The canvas module as the index reads it (`canvas/indextext.h`): a canvas is indexed as a note
//! of its cards' Markdown text. STUB until brulion-canvas merges.
use brulion_markdown::{ParsedNote, VaultConfig};

/// Is `path` a canvas file by its name (".canvas", any case)?
pub fn is_canvas_path(path: &str) -> bool {
    path.len() >= 7
        && path.is_char_boundary(path.len() - 7)
        && path[path.len() - 7..].eq_ignore_ascii_case(".canvas")
}

/// The cards' text of a canvas file.
pub fn index_text_of_file(_file: &str) -> String {
    String::new()
}

/// The index's ParsedNote of a canvas's text.
pub fn index_note(path: &str, text: &str, config: &VaultConfig) -> ParsedNote {
    brulion_markdown::parse_note(path, text, config)
}
