//! Obsidian-compatible Markdown footnotes parser (`[^id]`, `[^id]: multi-line definition`,
//! and inline `^[text]` footnotes).
//!
//! Pure, bounded, UTF-8 byte-offset parser with zero unsafe code.

use std::collections::{BTreeMap, BTreeSet};

use brulion_text::split_lines;

use crate::lines::mask_inline_code;

/// One footnote definition (either explicit `[^id]: ...` or generated from inline `^[...]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteDef {
    /// Identifier (`"1"`, `"note"`, or `"inline-1"` for inline footnotes).
    pub id: String,
    /// 1-based display number assigned in order of first reference (or definition if unreferenced).
    pub index: usize,
    /// Full body text of the footnote definition.
    pub text: String,
    /// 0-based line index where the definition (or inline footnote) starts.
    pub line: usize,
    /// True for Pandoc/Obsidian inline footnotes `^[...]`.
    pub inline: bool,
    /// 0-based line indices where this footnote is referenced in the note.
    pub ref_lines: Vec<usize>,
}

/// One footnote reference occurrence inside note text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteRef {
    pub id: String,
    pub index: usize,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub inline_text: Option<String>,
}

/// Complete footnote analysis for a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FootnotesDocument {
    pub definitions: Vec<FootnoteDef>,
    pub references: Vec<FootnoteRef>,
}

fn is_valid_footnote_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '[' | ']' | '^' | ':' | '\r' | '\n'))
}

/// Match a footnote definition header line `[^id]: text`, returning `(id, first_line_body)`.
pub fn match_footnote_definition_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = line
        .strip_prefix("   ")
        .or_else(|| line.strip_prefix("  "))
        .or_else(|| line.strip_prefix(' '))
        .unwrap_or(line);
    let rest = trimmed.strip_prefix("[^")?;
    let close = rest.find("]:")?;
    let id = &rest[..close];
    if !is_valid_footnote_id(id) {
        return None;
    }
    let body = rest[close + 2..].trim_start_matches([' ', '\t']);
    Some((id, body))
}

fn is_fence_open(trimmed: &str) -> Option<(char, usize)> {
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    (count >= 3).then_some((first, count))
}

fn is_fence_close(trimmed: &str, ch: char, min_len: usize) -> bool {
    let count = trimmed.chars().take_while(|&c| c == ch).count();
    count >= min_len && trimmed[count..].trim().is_empty()
}

/// Parse all Obsidian footnotes (`[^id]`, `[^id]: ...` with multi-line indented continuations,
/// and inline `^[...]`) from a Markdown note while skipping YAML frontmatter and fenced/inline
/// code.
pub fn parse_footnotes(content: &str) -> FootnotesDocument {
    let lines: Vec<&str> = split_lines(content).into_iter().map(|l| l.text).collect();
    if lines.is_empty() {
        return FootnotesDocument::default();
    }

    // Skip YAML frontmatter at top of file.
    let mut start_line = 0usize;
    if lines[0].trim() == "---" {
        for (idx, line) in lines.iter().enumerate().skip(1) {
            let t = line.trim();
            if t == "---" || t == "..." {
                start_line = idx + 1;
                break;
            }
        }
    }

    // Pass 1: collect explicit `[^id]:` definitions (with indented continuation lines).
    let mut def_map: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut def_order: Vec<String> = Vec::new();
    let mut def_lines: BTreeSet<usize> = BTreeSet::new();

    let mut fence: Option<(char, usize)> = None;
    let mut i = start_line;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if let Some((fc, flen)) = fence {
            if is_fence_close(trimmed, fc, flen) {
                fence = None;
            }
            i += 1;
            continue;
        }
        if let Some(f) = is_fence_open(trimmed) {
            fence = Some(f);
            i += 1;
            continue;
        }
        if let Some((id, first_body)) = match_footnote_definition_line(line) {
            let mut body_parts: Vec<String> = Vec::new();
            if !first_body.is_empty() {
                body_parts.push(first_body.to_owned());
            }
            def_lines.insert(i);
            let def_start = i;
            i += 1;
            while i < lines.len() {
                let next = lines[i];
                if next.starts_with("    ") || next.starts_with('\t') {
                    let cont = next
                        .strip_prefix("    ")
                        .or_else(|| next.strip_prefix('\t'))
                        .unwrap_or(next);
                    body_parts.push(cont.to_owned());
                    def_lines.insert(i);
                    i += 1;
                } else if next.trim().is_empty()
                    && i + 1 < lines.len()
                    && (lines[i + 1].starts_with("    ") || lines[i + 1].starts_with('\t'))
                {
                    body_parts.push(String::new());
                    def_lines.insert(i);
                    i += 1;
                } else {
                    break;
                }
            }
            let key = id.to_owned();
            def_map.entry(key.clone()).or_insert_with(|| {
                def_order.push(key);
                (def_start, body_parts.join("\n").trim().to_owned())
            });
            continue;
        }
        i += 1;
    }

    // Pass 2: collect `[^id]` references and inline `^[...]` footnotes outside code & def lines.
    let mut references: Vec<FootnoteRef> = Vec::new();
    let mut id_to_index: BTreeMap<String, usize> = BTreeMap::new();
    let mut ref_lines_by_id: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut inline_defs: Vec<FootnoteDef> = Vec::new();
    let mut next_index = 1usize;
    let mut inline_seq = 0usize;

    fence = None;
    for (line_idx, &line) in lines.iter().enumerate().skip(start_line) {
        let trimmed = line.trim();
        if let Some((fc, flen)) = fence {
            if is_fence_close(trimmed, fc, flen) {
                fence = None;
            }
            continue;
        }
        if let Some(f) = is_fence_open(trimmed) {
            fence = Some(f);
            continue;
        }
        if def_lines.contains(&line_idx) {
            continue;
        }

        let masked = mask_inline_code(line);
        let bytes = masked.as_bytes();
        let mut pos = 0usize;
        while pos + 2 < bytes.len() {
            // Skip escaped brackets `\[` or `\^`
            if bytes[pos] == b'\\' {
                pos += 2;
                continue;
            }
            // Standard footnote ref `[^id]` (not followed by `:`)
            if bytes[pos] == b'['
                && bytes[pos + 1] == b'^'
                && let Some(rel_close) = masked[pos + 2..].find(']')
            {
                let close = pos + 2 + rel_close;
                let is_def = bytes.get(close + 1) == Some(&b':');
                let id = &line[pos + 2..close];
                if !is_def && is_valid_footnote_id(id) {
                    let idx = *id_to_index.entry(id.to_owned()).or_insert_with(|| {
                        let assigned = next_index;
                        next_index += 1;
                        assigned
                    });
                    ref_lines_by_id
                        .entry(id.to_owned())
                        .or_default()
                        .push(line_idx);
                    references.push(FootnoteRef {
                        id: id.to_owned(),
                        index: idx,
                        line: line_idx,
                        start: pos,
                        end: close + 1,
                        inline_text: None,
                    });
                    pos = close + 1;
                    continue;
                }
            }
            // Inline footnote `^[text]` (supports nested `[...]`)
            if bytes[pos] == b'^' && bytes[pos + 1] == b'[' {
                let mut depth = 1usize;
                let mut j = pos + 2;
                let mut found_end = None;
                while j < bytes.len() {
                    if bytes[j] == b'\\' && j + 1 < bytes.len() {
                        j += 2;
                        continue;
                    }
                    if bytes[j] == b'[' {
                        depth += 1;
                    } else if bytes[j] == b']' {
                        depth -= 1;
                        if depth == 0 {
                            found_end = Some(j);
                            break;
                        }
                    }
                    j += 1;
                }
                if let Some(close) = found_end {
                    let inner = line[pos + 2..close].trim();
                    if !inner.is_empty() {
                        inline_seq += 1;
                        let id = format!("inline-{inline_seq}");
                        let idx = next_index;
                        next_index += 1;
                        id_to_index.insert(id.clone(), idx);
                        inline_defs.push(FootnoteDef {
                            id: id.clone(),
                            index: idx,
                            text: inner.to_owned(),
                            line: line_idx,
                            inline: true,
                            ref_lines: vec![line_idx],
                        });
                        references.push(FootnoteRef {
                            id,
                            index: idx,
                            line: line_idx,
                            start: pos,
                            end: close + 1,
                            inline_text: Some(inner.to_owned()),
                        });
                        pos = close + 1;
                        continue;
                    }
                }
            }
            pos += 1;
        }
    }

    // Build ordered definitions list: referenced defs + inline defs first (by assigned index),
    // followed by any unreferenced explicit definitions in file order.
    let mut definitions: Vec<FootnoteDef> = inline_defs;
    for id in def_order {
        if let Some((def_line, text)) = def_map.remove(&id) {
            let index = *id_to_index.entry(id.clone()).or_insert_with(|| {
                let assigned = next_index;
                next_index += 1;
                assigned
            });
            let ref_lines = ref_lines_by_id.remove(&id).unwrap_or_default();
            definitions.push(FootnoteDef {
                id,
                index,
                text,
                line: def_line,
                inline: false,
                ref_lines,
            });
        }
    }
    definitions.sort_by_key(|d| d.index);

    FootnotesDocument {
        definitions,
        references,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_multiline_and_inline_footnotes() {
        let md = "---\ntitle: Test\n---\nTekst z przypisem[^pierwszy] i inline^[Uwaga z [linkiem](https://x.pl)].\n\nDrugi[^2] oraz kod `[^nie]`.\n\n[^pierwszy]: Pierwsza linia definicji\n    druga linia z żółcią.\n[^2]: Druga definicja\n[^sierota]: Niepodlinkowany\n";
        let doc = parse_footnotes(md);
        assert_eq!(doc.references.len(), 3);
        assert_eq!(doc.references[0].id, "pierwszy");
        assert_eq!(doc.references[0].index, 1);
        assert_eq!(doc.references[1].id, "inline-1");
        assert_eq!(doc.references[1].index, 2);
        assert_eq!(
            doc.references[1].inline_text.as_deref(),
            Some("Uwaga z [linkiem](https://x.pl)")
        );
        assert_eq!(doc.references[2].id, "2");
        assert_eq!(doc.references[2].index, 3);

        assert_eq!(doc.definitions.len(), 4);
        assert_eq!(doc.definitions[0].id, "pierwszy");
        assert_eq!(
            doc.definitions[0].text,
            "Pierwsza linia definicji\ndruga linia z żółcią."
        );
        assert_eq!(doc.definitions[1].id, "inline-1");
        assert!(doc.definitions[1].inline);
        assert_eq!(doc.definitions[2].id, "2");
        assert_eq!(doc.definitions[3].id, "sierota");
        assert!(doc.definitions[3].ref_lines.is_empty());
    }
}
