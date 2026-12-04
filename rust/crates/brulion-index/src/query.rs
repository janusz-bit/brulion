//! STUB — replaced by fork B's port of `query.h` / `queryparse.cpp` on merge.
#![allow(dead_code, unused_variables)]
use brulion_markdown::ParsedNote;

/// The note has a ```query block.
pub fn has_query_blocks(_content: &str, note: &ParsedNote) -> bool {
    note.blocks.iter().any(|b| b.lang == "query")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryFilterKind {
    Status,
    Priority,
    Tag,
    Page,
    Path,
    #[default]
    Ref,
    Text,
    Date,
    Is,
    Property,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryNameRef {
    pub kind: QueryFilterKind,
    pub value: String,
    pub from: usize,
    pub to: usize,
    pub bracketed: bool,
    pub quote: Option<char>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct QueryNameEdit {
    pub from: usize,
    pub to: usize,
    pub value: String,
}

pub fn find_query_names(content: &str, parsed: Option<&ParsedNote>) -> Vec<QueryNameRef> {
    Vec::new()
}

pub fn format_query_name(name: &QueryNameRef, value: &str) -> String {
    value.to_owned()
}

pub fn retarget_query_names(content: &str, edits: &[QueryNameEdit]) -> (String, usize) {
    (content.to_owned(), 0)
}
