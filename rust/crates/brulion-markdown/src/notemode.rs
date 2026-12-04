//! Note mode (docs/SYNTAX.md §4 "Note mode"; `notemode.h`): whether a note is shown as a
//! Logseq-like outline (a bullet per block) or as an Obsidian-like continuous document.
//!
//! An explicit choice is stored with the note: the YAML frontmatter key `brulion: document` /
//! `brulion: outline`. Resolution order ([`resolve_note_mode`]):
//!   1. frontmatter `brulion` with a valid value (case-insensitive)      → Frontmatter
//!   2. journal pages                       → `VaultConfig::journal_mode` → JournalDefault
//!   3. other pages: the top-level blocks without frontmatter / page properties; with at least two
//!      of them, ≥ 70 % list items → outline, ≤ 30 % → document           → Heuristic
//!   4. otherwise (empty, one block, mixed) → `VaultConfig::page_mode`    → PageDefault
//!
//! The key is written only on an explicit user choice ([`with_note_mode_choice`] for a new note,
//! [`set_note_mode_key`] for a toggle). Changing the mode never touches anything but the `brulion`
//! entry of the frontmatter.
//!
//! # Differences from the C++
//!
//! * [`NoteMode`] is a Rust enum: no invalid value can reach [`resolve_note_mode`], so the C++'s
//!   sanitising of out-of-range config values (`resolveSanitisesConfig`) has nothing to do.

use brulion_text::{detect_eol, split_lines};
use brulion_util::unicode::eq_ignore_case;

use crate::frontmatter::{
    FrontmatterBlock, find_frontmatter, frontmatter_entries_of, is_yaml_mapping, parse_yaml,
    rebuild_lines, starts_with_bom, stringify_yaml,
};
use crate::lines::is_blank;
use crate::structure::{StructureOptions, parse_structure};
use crate::types::{BlockKind, NoteMode, VaultConfig};
use crate::value::Value;

/// The frontmatter key holding an explicit note mode.
pub const NOTE_MODE_KEY: &str = "brulion";

/// Where a resolved note mode comes from (resolution steps 1-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteModeSource {
    Frontmatter,
    JournalDefault,
    Heuristic,
    PageDefault,
}

/// A note's mode and where it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedNoteMode {
    pub mode: NoteMode,
    pub source: NoteModeSource,
}

impl Default for ResolvedNoteMode {
    fn default() -> Self {
        ResolvedNoteMode {
            mode: NoteMode::Document,
            source: NoteModeSource::PageDefault,
        }
    }
}

impl ResolvedNoteMode {
    /// True when the note itself names its mode (frontmatter key).
    pub fn is_explicit(&self) -> bool {
        self.source == NoteModeSource::Frontmatter
    }
}

/// "outline" / "document" — the value written to the frontmatter and to config.json.
pub fn note_mode_name(mode: NoteMode) -> &'static str {
    match mode {
        NoteMode::Outline => "outline",
        NoteMode::Document => "document",
    }
}

/// Inverse of [`note_mode_name`], case-insensitive and ignoring surrounding whitespace; `None`
/// for any other text.
pub fn parse_note_mode(name: &str) -> Option<NoteMode> {
    let t = name.trim();
    if eq_ignore_case(t, "outline") {
        Some(NoteMode::Outline)
    } else if eq_ignore_case(t, "document") {
        Some(NoteMode::Document)
    } else {
        None
    }
}

fn entry_line(mode: NoteMode) -> String {
    format!("{NOTE_MODE_KEY}: {}", note_mode_name(mode))
}

fn bom_of(content: &str) -> &'static str {
    if starts_with_bom(content) {
        "\u{feff}"
    } else {
        ""
    }
}

fn mode_of_value(value: Option<&Value>) -> Option<NoteMode> {
    match value {
        Some(Value::String(s)) => parse_note_mode(s),
        _ => None,
    }
}

/// The frontmatter mapping without the mode key, in a canonical form so that values compare
/// reliably (also NaN or nested lists).
fn other_keys(yaml: &str) -> String {
    let mut data = parse_yaml(yaml);
    data.remove(NOTE_MODE_KEY);
    stringify_yaml(&data, &[])
}

/// Checks an edit of `before` (with frontmatter `fm`): the body is byte-identical, every other key
/// parses to the same value, and the key reads back as `mode` (absent for `None`).
fn verified_edit(before: &str, fm: &FrontmatterBlock, after: &str, mode: Option<NoteMode>) -> bool {
    let body = &before[fm.body_start..];
    let Some(edited) = find_frontmatter(after) else {
        // The whole block was removed: only legal when removing the key left nothing else.
        return mode.is_none()
            && after == format!("{}{body}", bom_of(before))
            && other_keys(&fm.yaml).is_empty();
    };
    if &after[edited.body_start..] != body || other_keys(&edited.yaml) != other_keys(&fm.yaml) {
        return false;
    }
    let data = parse_yaml(&edited.yaml);
    match mode {
        Some(m) => mode_of_value(data.get(NOTE_MODE_KEY)) == Some(m),
        None => !data.contains_key(NOTE_MODE_KEY),
    }
}

/// The mode named by the frontmatter key `brulion` (a string value, see [`parse_note_mode`]), or
/// `None` without frontmatter, without the key or with an invalid value.
pub fn frontmatter_note_mode(content: &str) -> Option<NoteMode> {
    let fm = find_frontmatter(content)?;
    mode_of_value(parse_yaml(&fm.yaml).get(NOTE_MODE_KEY))
}

/// Resolution step 3 alone: the mode suggested by the top-level blocks of `content` (frontmatter
/// and Logseq page properties excluded, headings count as non-list blocks), or `None` when the
/// content does not decide (fewer than two blocks, or between 30 % and 70 % list items).
pub fn heuristic_note_mode(content: &str) -> Option<NoteMode> {
    // parse_structure gives exactly the top-level blocks of parse_note (one block per root node,
    // same kinds) without its inline work.
    let st = parse_structure(content, StructureOptions::default());
    let mut blocks = 0usize;
    let mut lists = 0usize;
    for &n in &st.roots {
        let kind = st.nodes[n].kind;
        if kind == BlockKind::Frontmatter {
            continue; // YAML frontmatter and Logseq page properties
        }
        blocks += 1;
        if kind == BlockKind::ListItem {
            lists += 1;
        }
    }
    if blocks < 2 {
        return None;
    }
    if lists * 10 >= blocks * 7 {
        Some(NoteMode::Outline)
    } else if lists * 10 <= blocks * 3 {
        Some(NoteMode::Document)
    } else {
        None
    }
}

/// The mode of a note (resolution order in the module docs). `is_journal`: the note is a daily
/// note. Never fails; linear in the size of `content`.
pub fn resolve_note_mode(
    content: &str,
    is_journal: bool,
    config: &VaultConfig,
) -> ResolvedNoteMode {
    if let Some(mode) = frontmatter_note_mode(content) {
        return ResolvedNoteMode {
            mode,
            source: NoteModeSource::Frontmatter,
        };
    }
    if is_journal {
        return ResolvedNoteMode {
            mode: config.journal_mode,
            source: NoteModeSource::JournalDefault,
        };
    }
    if let Some(mode) = heuristic_note_mode(content) {
        return ResolvedNoteMode {
            mode,
            source: NoteModeSource::Heuristic,
        };
    }
    ResolvedNoteMode {
        mode: config.page_mode,
        source: NoteModeSource::PageDefault,
    }
}

/// Set (`Some(mode)`) or remove (`None`) the frontmatter key `brulion` — content in, content out.
///
/// * Setting: an existing entry is replaced in place (its line ending kept; duplicate entries are
///   dropped), a missing key is appended before the closing delimiter, and a note without
///   frontmatter gets `---\nbrulion: <mode>\n---\n` in front (after a BOM, with the document's
///   line ending). Unchanged content when the key already names `mode`.
/// * Removing: every `brulion` entry is removed; when the frontmatter then holds nothing but blank
///   lines, the whole block goes.
///
/// Every other byte is preserved. Each edit is verified; frontmatter that cannot be edited safely
/// (malformed YAML, a key not on a line of its own at column 0, YAML that is no mapping) gives the
/// unchanged content.
pub fn set_note_mode_key(content: &str, mode: Option<NoteMode>) -> String {
    let Some(fm) = find_frontmatter(content) else {
        let Some(mode) = mode else {
            return content.to_string();
        };
        let eol = detect_eol(content).as_str();
        let bom = bom_of(content);
        return format!(
            "{bom}---{eol}{}{eol}---{eol}{}",
            entry_line(mode),
            &content[bom.len()..]
        );
    };
    let data = parse_yaml(&fm.yaml);
    if let Some(m) = mode
        && mode_of_value(data.get(NOTE_MODE_KEY)) == Some(m)
    {
        return content.to_string();
    }

    let lines = split_lines(content);
    let entries = frontmatter_entries_of(&lines, fm.end_line, NOTE_MODE_KEY);
    let verified = |edited: &str| verified_edit(content, &fm, edited, mode);
    if let Some(m) = mode {
        let line = entry_line(m);
        if let Some(first) = entries.first() {
            // Replace the first entry in place (keeping its line ending), drop duplicates.
            let at = first.first;
            let edited = rebuild_lines(
                &lines,
                &entries,
                Some(at),
                &format!("{line}{}", lines[at].eol.as_str()),
            );
            if verified(&edited) {
                return edited;
            }
        }
        // A new last entry before the closing delimiter, with the line ending of the line above it
        // — only while the mapping has no `brulion` key, and only into a mapping.
        if data.contains_key(NOTE_MODE_KEY) || !is_yaml_mapping(&fm.yaml) {
            return content.to_string();
        }
        let edited = rebuild_lines(
            &lines,
            &[],
            Some(fm.end_line),
            &format!("{line}{}", lines[fm.end_line - 1].eol.as_str()),
        );
        return if verified(&edited) {
            edited
        } else {
            content.to_string()
        };
    }
    if entries.is_empty() {
        return content.to_string();
    }
    // Nothing but blank lines left: drop the whole block — unless the body would then start a
    // frontmatter of its own (an empty block is kept in that case).
    let removed_or_blank =
        |i: usize| is_blank(lines[i].text) || entries.iter().any(|e| i >= e.first && i < e.last);
    if (1..fm.end_line).all(removed_or_blank) {
        let whole = format!("{}{}", bom_of(content), &content[fm.body_start..]);
        if verified(&whole) {
            return whole;
        }
    }
    let edited = rebuild_lines(&lines, &entries, None, "");
    if verified(&edited) {
        edited
    } else {
        content.to_string()
    }
}

/// The initial content of a new note for which the user chose `chosen` (new-page dialog): the
/// key is written only when [`resolve_note_mode`] of `content` would not give `chosen` anyway.
pub fn with_note_mode_choice(
    content: &str,
    chosen: NoteMode,
    is_journal: bool,
    config: &VaultConfig,
) -> String {
    if resolve_note_mode(content, is_journal, config).mode == chosen {
        return content.to_string();
    }
    set_note_mode_key(content, Some(chosen))
}
