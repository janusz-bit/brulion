//! STUB — replaced by fork B's port of `query.h` / `queryparse.cpp` on merge.
use brulion_markdown::ParsedNote;

/// The note has a ```query block.
pub fn has_query_blocks(_content: &str, note: &ParsedNote) -> bool {
    note.blocks.iter().any(|b| b.lang == "query")
}
