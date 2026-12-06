//! `chunker.h`/`chunker.cpp`: chunks of a note for the embedding model.

use brulion_util::unicode::{is_letter, to_lower};

/// One chunk of a note.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chunk {
    /// "<title>\n<text>": the title gives every chunk its context.
    pub text: String,
    /// 0-based line of the note where the chunk starts (the frontmatter counts).
    pub line: i32,
}

/// Default chunk size in words: about 200 tokens of Polish text, well inside the model's 512.
pub const DEFAULT_CHUNK_WORDS: usize = 120;

/// Bump when [`chunk_note`] (or [`crate::note_chunks`]) cuts notes differently: an index kept on
/// the device ([`crate::VectorIndex::save`]) of another version is built again.
pub const CHUNKER_VERSION: u32 = 1;

#[derive(Default)]
struct Part {
    text: String,
    line: i32,
    words: usize,
}

fn count_words(s: &str) -> usize {
    let mut n = 0;
    let mut inside = false;
    for c in s.chars() {
        let space = c.is_whitespace();
        if !space && !inside {
            n += 1;
        }
        inside = !space;
    }
    n
}

/// Index of the first line after the frontmatter (0 when there is none).
fn body_start(lines: &[&str]) -> usize {
    if lines.first().is_none_or(|l| l.trim() != "---") {
        return 0;
    }
    lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, l)| l.trim() == "---")
        .map_or(0, |(i, _)| i + 1)
}

/// The words a part is split into: what `\s+` of `QRegularExpression` (ASCII, without the Unicode
/// option) leaves between them.
fn split_ascii_words(text: &str) -> Vec<&str> {
    text.split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r'))
        .filter(|w| !w.is_empty())
        .collect()
}

fn flush(cur: &mut Part, parts: &mut Vec<Part>, max_words: usize) {
    let text = cur.text.trim().to_string();
    if !text.is_empty() {
        let words = count_words(&text);
        if words > max_words {
            for chunk in split_ascii_words(&text).chunks(max_words) {
                parts.push(Part {
                    text: chunk.join(" "),
                    line: cur.line,
                    words: chunk.len(),
                });
            }
        } else {
            parts.push(Part {
                text,
                line: cur.line,
                words,
            });
        }
    }
    *cur = Part::default();
}

/// Cut a note into chunks of at most `max_words` words. Parts end at blank lines and before
/// headings ('#') and top-level bullets ("- "); consecutive parts are joined while they fit, and a
/// part longer than `max_words` is split by words. YAML frontmatter is skipped. Never empty: a
/// note without text gives one chunk with the title alone.
pub fn chunk_note(title: &str, content: &str, max_words: usize) -> Vec<Chunk> {
    let max_words = max_words.max(1);
    let lines: Vec<&str> = content
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();

    // Parts: paragraphs, headings and top-level bullets.
    let mut parts: Vec<Part> = Vec::new();
    let mut cur = Part::default();
    for (i, l) in lines.iter().enumerate().skip(body_start(&lines)) {
        if l.trim().is_empty() {
            flush(&mut cur, &mut parts, max_words);
            continue;
        }
        if l.starts_with('#') || l.starts_with("- ") {
            flush(&mut cur, &mut parts, max_words);
        }
        if cur.text.is_empty() {
            cur.line = i as i32;
        } else {
            cur.text.push('\n');
        }
        cur.text.push_str(l);
    }
    flush(&mut cur, &mut parts, max_words);

    // Chunks: consecutive parts while they fit.
    let mut chunks = Vec::new();
    let head = format!("{title}\n");
    let mut text = String::new();
    let mut words = 0;
    let mut line = 0;
    for p in &parts {
        if !text.is_empty() && words + p.words > max_words {
            chunks.push(Chunk {
                text: format!("{head}{text}"),
                line,
            });
            text.clear();
            words = 0;
        }
        if text.is_empty() {
            line = p.line;
        } else {
            text.push(' ');
        }
        text.push_str(&p.text);
        words += p.words;
    }
    // The last chunk (every part has text); the title alone for a note without text.
    chunks.push(Chunk {
        text: format!("{head}{text}"),
        line,
    });
    chunks
}

const POLISH_WORDS: [&str; 9] = [
    "się", "jest", "nie", "że", "już", "jak", "przez", "oraz", "dla",
];
const ENGLISH_WORDS: [&str; 11] = [
    "the", "and", "is", "with", "for", "that", "this", "to", "of", "was", "have",
];
const POLISH_LETTERS: &str = "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ";

/// Whether a text reads as English rather than Polish (stop words and Polish letters counted);
/// used to estimate the language direction of [`crate::Calibration`]. A letter outside the basic
/// plane is no letter here (the C++ looks at UTF-16 units).
pub fn looks_english(text: &str) -> bool {
    let mut p = text.chars().filter(|&c| POLISH_LETTERS.contains(c)).count();
    let mut e = 0;
    let mut start: Option<usize> = None;
    let mut end_word = |from: usize, to: usize| {
        let word = to_lower(&text[from..to]);
        p += usize::from(POLISH_WORDS.contains(&word.as_str()));
        e += usize::from(ENGLISH_WORDS.contains(&word.as_str()));
    };
    for (i, c) in text.char_indices() {
        let letter = c.len_utf16() == 1 && is_letter(c);
        match (letter, start) {
            (true, None) => start = Some(i),
            (false, Some(from)) => {
                end_word(from, i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        end_word(from, text.len());
    }
    e > p
}
