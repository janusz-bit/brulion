//! `notes.h`/`notes.cpp`: keeping a notebook's vector index up to date, as pure functions.
//!
//! * [`note_chunks`]: what a note is embedded from
//! * [`note_key`]: the version of a note its vectors are kept under
//! * [`diff_index`]: which notes to embed (new or changed) and which to drop (gone)
//!
//! The app and `brulion-cli` agree on all three: a note whose key the index keeps is current, any
//! other is embedded again (the app) or searched by its words alone (the CLI).

use std::collections::HashSet;
use std::sync::LazyLock;

use brulion_markdown::{mask_encrypted_fragments, may_contain_encrypted};
use brulion_text::Fnv1a64;
use brulion_util::strings::{utf16_cmp, utf16_len};
use regex::Regex;

use crate::chunker::{Chunk, DEFAULT_CHUNK_WORDS, chunk_note};
use crate::vectorindex::VectorIndex;

/// The most chunks of one note embedded (some 30,000 words): a huge pasted log or book in a note
/// is searched by meaning through its beginning, and does not hold the rest of the notebook up.
pub const MAX_CHUNKS_PER_NOTE: usize = 256;

/// The chunks a note is embedded from: [`chunk_note`] of its text with every encrypted fragment
/// blanked first (ciphertext means nothing, and the device's cache never keeps anything of what
/// it hides), at most [`MAX_CHUNKS_PER_NOTE`].
pub fn note_chunks(title: &str, content: &str) -> Vec<Chunk> {
    let mut chunks = if may_contain_encrypted(content) {
        chunk_note(
            title,
            &mask_encrypted_fragments(content),
            DEFAULT_CHUNK_WORDS,
        )
    } else {
        chunk_note(title, content, DEFAULT_CHUNK_WORDS)
    };
    chunks.truncate(MAX_CHUNKS_PER_NOTE);
    chunks
}

// (`\s` and `\d` of the line markers are ASCII's: `QRegularExpression` without the Unicode
// option.)
static MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:#{1,6}(?-u:\s)+|>(?-u:\s)*|[-*+](?-u:\s)+(?:\[.\](?-u:\s)+)?|[0-9]+[.)](?-u:\s)+)",
    )
    .expect("a pattern")
});

/// The text of a note found by meaning alone, for its search result: from `line` (where its
/// closest chunk starts) on, at least `chars` characters (UTF-16 units; the C++'s default: 260) of
/// it when the note has them — blank lines, code fences and the markers that begin a line
/// (headings, list bullets, task boxes, quotes) left out, the lines joined by spaces. Encrypted
/// fragments are blanked.
pub fn passage_excerpt(content: &str, line: usize, chars: usize) -> String {
    let masked = if may_contain_encrypted(content) {
        mask_encrypted_fragments(content)
    } else {
        content.to_string()
    };
    let mut out = String::new();
    for l in masked.split('\n').skip(line) {
        let mut t = l.trim().to_string();
        if t.is_empty() || t.starts_with("```") || t.starts_with("~~~") {
            continue;
        }
        // (Repeated: a quoted list item, a task in a quote.)
        for _ in 0..3 {
            let end = match MARKER.find(&t) {
                Some(m) if m.end() > 0 => m.end(),
                _ => break,
            };
            t = t[end..].trim().to_string();
        }
        if t.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&t);
        if utf16_len(&out) >= chars {
            break;
        }
    }
    out
}

/// The version of a note its vectors are kept under: FNV-1a 64 over its title and its text (the
/// title begins every chunk), each UTF-16 unit as two bytes, low first — never 0, which
/// [`VectorIndex::key`] gives for an unknown note.
pub fn note_key(title: &str, content: &str) -> u64 {
    let mut hash = Fnv1a64::new();
    let mut add = |text: &str| {
        for unit in text.encode_utf16() {
            hash.add(&unit.to_le_bytes());
        }
    };
    add(title);
    // (A separator no title has — a file name: "ab" + "c" is not "a" + "bc".)
    add("\n");
    add(content);
    match hash.value() {
        0 => 1,
        h => h,
    }
}

/// What brings an index up to date with the notebook's notes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IndexDiff {
    /// Notes to embed — new ones and those whose key changed —, in the order `notes` gives them.
    pub embed: Vec<String>,
    /// Notes the index has that the notebook no longer has, sorted.
    pub remove: Vec<String>,
}

/// `notes`: every note of the notebook (its id — the vault path — and [`note_key`]), in the order
/// to embed them (the app: the most recently changed first).
pub fn diff_index(notes: &[(String, u64)], index: &VectorIndex) -> IndexDiff {
    let mut diff = IndexDiff::default();
    let mut present: HashSet<&str> = HashSet::with_capacity(notes.len());
    for (id, key) in notes {
        present.insert(id);
        if index.key(id) != *key || !index.contains(id) {
            diff.embed.push(id.clone());
        }
    }
    for id in index.ids() {
        if !present.contains(id.as_str()) {
            diff.remove.push(id);
        }
    }
    diff.remove.sort_by(|a, b| utf16_cmp(a, b));
    diff
}
