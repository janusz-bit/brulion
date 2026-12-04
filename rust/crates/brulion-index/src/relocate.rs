//! Moving and renaming without breaking links (docs/SYNTAX.md §2 "Rewriting on rename and move",
//! `relocate.cpp`): the shortest name that reaches a file ([`VaultIndex::link_target`],
//! [`VaultIndex::tag_target`]) and the relocation plan.
//!
//! [`VaultIndex::link_target`]: crate::VaultIndex::link_target
//! [`VaultIndex::tag_target`]: crate::VaultIndex::tag_target

use brulion_markdown::tag_syntax;
use brulion_util::paths;

use crate::resolve::{NameTable, TargetForm};

fn is_note_path(path: &str) -> bool {
    paths::is_markdown(path)
}

/// A note's path without `.md`, an attachment's path.
fn stem_of(path: &str) -> &str {
    if is_note_path(path) {
        paths::strip_markdown_extension(path)
    } else {
        path
    }
}

/// Can a wiki link hold `target` (between `[[` and `#` / `|`)?
pub(crate) fn wiki_safe(target: &str) -> bool {
    !target.is_empty()
        && target.trim() == target
        && !target.contains('#')
        && !target.contains('|')
        && !target.contains("[[")
        && !target.contains("]]")
        && !target.contains('\n')
        && !target.contains('\r')
}

/// The candidates of a link or tag target: the title, longer path suffixes, the path.
pub(crate) fn suffixes(path: &str) -> Vec<String> {
    let segments: Vec<&str> = stem_of(path).split('/').collect();
    (1..=segments.len())
        .map(|n| segments[segments.len() - n..].join("/"))
        .collect()
}

pub(crate) fn shortest_link_target(table: &NameTable, path: &str, from: &str) -> Option<String> {
    for candidate in suffixes(path) {
        if wiki_safe(&candidate)
            && table
                .resolve(&candidate, from, TargetForm::Parsed)
                .as_deref()
                == Some(path)
        {
            return Some(candidate);
        }
    }
    if is_note_path(path)
        && wiki_safe(path)
        && table.resolve(path, from, TargetForm::Parsed).as_deref() == Some(path)
    {
        return Some(path.to_owned());
    }
    None
}

pub(crate) fn shortest_tag_target(table: &NameTable, path: &str) -> Option<String> {
    if !is_note_path(path) {
        return None;
    }
    suffixes(path).into_iter().find(|c| {
        !tag_syntax(c).is_empty()
            && table.resolve_note(c, TargetForm::Parsed).as_deref() == Some(path)
    })
}
