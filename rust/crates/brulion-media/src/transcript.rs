//! Where the transcript of a recording goes (C++ `media/transcript.h`): right under the block that
//! embeds it, as text of its own the user edits like any other (docs/SYNTAX.md §2 "Voice notes and
//! transcripts"), and how it is written: what a recognizer heard, its segments made sentences and
//! the sentences paragraphs, each paragraph of a longer recording starting with a link to its
//! moment (`[[Nagranie.m4a#t=83|1:23]]`) that plays the recording from there. Content in, content
//! out (`BlockDocument`): every other byte of the note stays.

use brulion_markdown::{BlockDocument, LinkKind, extract_inline};
use brulion_util::paths;
use brulion_util::strings::utf16_len;
use unicode_general_category::{GeneralCategory, get_general_category};

use crate::media::{TimeRange, format_time, time_fragment};

/// A stretch of a recording and what was said in it: a recognizer's segment, a sentence, a
/// paragraph. Times in milliseconds from the recording's start.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimedText {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

impl TimedText {
    pub fn new(start_ms: i64, end_ms: i64, text: impl Into<String>) -> Self {
        Self {
            start_ms,
            end_ms,
            text: text.into(),
        }
    }
}

/// The start of a line that would make it more than a paragraph — a heading, a list item, a
/// quote, a table row, a fence, a rule, a display formula, a container: where a backslash keeps
/// it a paragraph (before the character that makes it one).
fn block_marker(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let first = *b.first()?;
    if b"#>|-+*=_`~$:".contains(&first) {
        return Some(0);
    }
    // "1." / "1)" — an ordered list: "1\.".
    let digits = b.iter().take(10).take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits < b.len() && (b[digits] == b'.' || b[digits] == b')') {
        return Some(digits);
    }
    None
}

/// `QUrl::fromPercentEncoding()` of the text, NFC.
fn decoded(target: &str) -> String {
    let text = brulion_qt::from_utf8(&brulion_qt::from_percent_encoding(target.as_bytes()));
    brulion_util::unicode::nfc(&text).into_owned()
}

/// How well `link` names `target`: 2 exactly as written, 1 the same after decoding or by the
/// file's name alone, 0 not at all.
fn match_of(link: &str, target: &str) -> u8 {
    if link == target {
        return 2;
    }
    let a = decoded(link);
    let b = decoded(target);
    if a == b {
        return 1;
    }
    let an = paths::normalize(&a);
    let bn = paths::normalize(&b);
    let an = paths::basename(&an);
    u8::from(!an.is_empty() && brulion_qt::eq_ignoring_case(an, paths::basename(&bn)))
}

/// How the transcript links its moments to the recording: the way the embed above it names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MomentLinks {
    /// `[[target#t=83|1:23]]` (an embed `![[…]]`); false: `[1:23](target#t=83)` (an embed
    /// `![](…)`, the target percent-encoded where Markdown needs it).
    pub wiki: bool,
    /// The recording as the embed names it, without a fragment.
    pub target: String,
    /// Its length: the times have hours when it is an hour or longer (-1: unknown).
    pub duration_ms: i64,
}

impl Default for MomentLinks {
    fn default() -> Self {
        Self {
            wiki: true,
            target: String::new(),
            duration_ms: -1,
        }
    }
}

/// How well block `body` embeds `target`: the match of its best embed, and how it names it.
fn embed_match(body: &str, target: &str) -> (u8, MomentLinks) {
    let mut best = (0, MomentLinks::default());
    if !body.contains('!') {
        return best;
    }
    let scan = extract_inline(body, 0, 0);
    for link in &scan.links {
        let markdown =
            link.kind == LinkKind::Markdown && body.as_bytes().get(link.from) == Some(&b'!');
        if link.kind != LinkKind::Embed && !markdown {
            continue;
        }
        let m = match_of(&link.target, target);
        if m > best.0 {
            best = (
                m,
                MomentLinks {
                    wiki: !markdown,
                    target: link.target.clone(),
                    duration_ms: -1,
                },
            );
        }
    }
    best
}

/// The block of `doc` that embeds `target` nearest to `near_line` (`None`: the first), and how it
/// names it.
fn embedding_block(
    doc: &BlockDocument,
    target: &str,
    near_line: Option<usize>,
) -> Option<(usize, MomentLinks)> {
    let mut found: Option<(usize, u8, usize, MomentLinks)> = None;
    for i in 0..doc.count() {
        let e = doc.at(i);
        let (m, links) = embed_match(&e.body, target);
        if m == 0 {
            continue;
        }
        let distance = near_line.map_or(0, |near| e.line.abs_diff(near));
        // The nearest block; at the same distance the one that names it as written.
        let better = match &found {
            None => true,
            Some((_, fm, fd, _)) => distance < *fd || (distance == *fd && m > *fm),
        };
        if better {
            found = Some((i, m, distance, links));
        }
    }
    found.map(|(i, _, _, links)| (i, links))
}

/// `blocks` right under block `found` of `doc`, in order: a list item's first children, else
/// paragraphs after it. The line of the first one.
fn insert_blocks(doc: &mut BlockDocument, found: usize, blocks: &[String]) -> Option<usize> {
    let block = doc.at(found);
    let list_item = !block.prefix.is_empty();
    let depth = block.depth + 1;
    let mut first = None;
    let mut after = found;
    for text in blocks {
        let edit = if list_item {
            doc.insert_after(Some(after), text, depth, true)
        } else {
            doc.insert_after(Some(after), text, 0, false)
        };
        let focus = edit.focus.filter(|_| edit.changed())?;
        first.get_or_insert(focus);
        after = focus;
    }
    first.map(|f| doc.at(f).line)
}

/// The characters a Markdown link's destination cannot hold as they are, percent-encoded: white
/// space, brackets, `<`, `>`, `#`, `%`, `\`, control characters. Letters stay (Obsidian writes
/// `%20` for spaces alone).
fn markdown_destination(target: &str) -> String {
    let mut out = String::with_capacity(target.len() + 8);
    for c in target.chars() {
        let encode = matches!(
            c,
            '\0'..=' ' | '\x7f' | '(' | ')' | '[' | ']' | '<' | '>' | '#' | '%' | '\\'
        );
        if encode {
            out += &format!("%{:02X}", c as u32);
        } else {
            out.push(c);
        }
    }
    out
}

/// The characters a sentence may end with before its last `.`, `!`, `?`: closing quotes and
/// brackets.
fn is_closing(c: char) -> bool {
    matches!(
        c,
        '"' | '\'' | ')' | ']' | '}' | '\u{201D}' | '\u{2019}' | '\u{00BB}' | '\u{201C}'
    )
}

/// `a` and `b` joined by one space.
fn joined(a: &str, b: &str) -> String {
    if a.is_empty() {
        return b.to_owned();
    }
    if b.is_empty() {
        return a.to_owned();
    }
    format!("{a} {b}")
}

/// `text` ends a sentence: its last character (before closing quotes and brackets) is `.`, `!`,
/// `?`, `…` (or a full-width one).
pub fn ends_sentence(text: &str) -> bool {
    let last = text
        .chars()
        .rev()
        .find(|&c| !(c.is_whitespace() || is_closing(c)));
    matches!(
        last,
        Some('.' | '!' | '?' | '\u{2026}' | '\u{3002}' | '\u{FF01}' | '\u{FF1F}' | '\u{FF0E}')
    )
}

/// Segments as sentences: a segment whose text does not end a sentence runs on into the next
/// one — Whisper cuts a long sentence where it likes —, a sentence starting where its first
/// segment does and ending where its last one does, the texts joined by single spaces (trimmed).
/// A run without an end of a sentence (speech Whisper writes without punctuation) is cut at the
/// first segment's end `longest_ms` after its start. Blank segments are left out.
pub fn transcript_sentences(segments: &[TimedText], longest_ms: i64) -> Vec<TimedText> {
    let mut out = Vec::new();
    let mut current: Option<TimedText> = None;
    for s in segments {
        let text = brulion_qt::simplified(&s.text);
        if text.is_empty() {
            continue;
        }
        let c = match current.as_mut() {
            None => current.insert(TimedText::new(s.start_ms, s.end_ms, text)),
            Some(c) => {
                c.text = joined(&c.text, &text);
                c.end_ms = c.end_ms.max(s.end_ms);
                c
            }
        };
        if ends_sentence(&c.text) || c.end_ms - c.start_ms >= longest_ms {
            out.extend(current.take());
        }
    }
    out.extend(current);
    out
}

/// When [`transcript_paragraphs`] starts a new paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParagraphRules {
    /// A silence this long after a sentence's end.
    pub pause_ms: i64,
    /// At a sentence's end this long after the paragraph's start.
    pub length_ms: i64,
    /// At a sentence's end once the paragraph has this many characters (UTF-16 units).
    pub length_chars: usize,
    /// At a segment's end this long after its start, sentence or not.
    pub longest_ms: i64,
}

impl Default for ParagraphRules {
    fn default() -> Self {
        Self {
            pause_ms: 2000,
            length_ms: 30000,
            length_chars: 600,
            longest_ms: 60000,
        }
    }
}

/// What a recognizer heard as paragraphs of whole sentences ([`transcript_sentences`]): a new one
/// after a pause, or once the paragraph is long — about one every half minute of speech. Each
/// one's start and end are its first and last segments'; its text the raw words (not yet
/// [`transcript_text`]).
pub fn transcript_paragraphs(segments: &[TimedText], rules: &ParagraphRules) -> Vec<TimedText> {
    let mut out = Vec::new();
    let mut current: Option<TimedText> = None;
    for sentence in transcript_sentences(segments, rules.longest_ms) {
        if let Some(c) = &current {
            let whole = ends_sentence(&c.text);
            let pause = sentence.start_ms - c.end_ms >= rules.pause_ms;
            let longer = sentence.start_ms - c.start_ms >= rules.length_ms
                || utf16_len(&c.text) >= rules.length_chars;
            let longest = sentence.start_ms - c.start_ms >= rules.longest_ms;
            if (whole && (pause || longer)) || longest {
                out.extend(current.take());
            }
        }
        match current.as_mut() {
            None => current = Some(sentence),
            Some(c) => {
                c.text = joined(&c.text, &sentence.text);
                c.end_ms = c.end_ms.max(sentence.end_ms);
            }
        }
    }
    out.extend(current);
    out
}

/// The link to the moment `ms` of the recording, in whole seconds: `[[Nagranie.m4a#t=83|1:23]]`,
/// `[1:23](assets/Nagranie%201.m4a#t=83)`; the start is `#t=0`. "" without a target.
pub fn moment_link(links: &MomentLinks, ms: i64) -> String {
    if links.target.trim().is_empty() {
        return String::new();
    }
    let at = ms.max(0) / 1000 * 1000;
    let fragment = time_fragment(&TimeRange {
        start_ms: Some(at),
        end_ms: None,
    });
    let time = format_time(at, links.duration_ms);
    if links.wiki {
        format!("[[{}#{fragment}|{time}]]", links.target)
    } else {
        format!(
            "[{time}]({}#{fragment})",
            markdown_destination(&links.target)
        )
    }
}

/// The blocks of a transcript of `paragraphs` ([`transcript_paragraphs`]): one paragraph — its
/// text alone ([`transcript_text`]), as a short voice note has always been written; more — each
/// one its moment link, a space and its text. Blank paragraphs are left out.
pub fn transcript_blocks(paragraphs: &[TimedText], links: &MomentLinks) -> Vec<String> {
    let spoken: Vec<(&TimedText, String)> = paragraphs
        .iter()
        .map(|p| (p, transcript_text(&[&p.text])))
        .filter(|(_, text)| !text.is_empty())
        .collect();
    if spoken.len() == 1 {
        return vec![spoken[0].1.clone()];
    }
    spoken
        .into_iter()
        .map(|(p, text)| {
            let link = moment_link(links, p.start_ms);
            if link.is_empty() {
                text
            } else {
                format!("{link} {text}")
            }
        })
        .collect()
}

/// `QChar::isLetter` of one UTF-16 unit: a character above U+FFFF (two units) is none.
fn is_bmp_letter(c: char) -> bool {
    c.len_utf16() == 1 && brulion_util::unicode::is_letter(c)
}

/// What a recognizer heard as one paragraph of note text: its segments joined by single spaces,
/// white space (line breaks too) collapsed, control and format characters dropped, and Markdown
/// at its start escaped so that it stays a plain paragraph — a heading's `#`, a list's `-` / `+`
/// / `*` / `1.` / `1)`, a quote's `>`, a table's `|`, a fence's ``` / `~~~`, a rule, `$$`, `:::`
/// get a backslash. Inside, `[[`, `((`, `{{` and a `#` before a letter are escaped too (a word
/// heard is no link, embed, template or tag). "" for blank text.
pub fn transcript_text(segments: &[&str]) -> String {
    let mut joined = String::new();
    let space = |joined: &mut String| {
        if !joined.is_empty() && !joined.ends_with(' ') {
            joined.push(' ');
        }
    };
    for segment in segments {
        for c in segment.chars() {
            // (Each UTF-16 unit of a character above U+FFFF is a surrogate to the C++: kept.)
            let category = if c.len_utf16() == 1 {
                get_general_category(c)
            } else {
                GeneralCategory::Surrogate
            };
            if c.is_whitespace() || category == GeneralCategory::Control {
                space(&mut joined);
            } else if category != GeneralCategory::Format || c == '\u{200D}' {
                // (a ZWJ joins an emoji)
                joined.push(c);
            }
        }
        space(&mut joined);
    }
    let joined = joined.trim();
    if joined.is_empty() {
        return String::new();
    }
    // Inside: no link, embed, block reference, template or tag out of words heard.
    let mut out = String::with_capacity(joined.len() + 8);
    let mut chars = joined.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        if (matches!(c, '[' | '(' | '{') && next == Some(c))
            || (c == '#' && next.is_some_and(is_bmp_letter))
            || c == '\\'
        {
            out.push('\\');
        }
        out.push(c);
    }
    // At the start: a plain paragraph, not a heading, a list, a quote… (`#` before a letter is
    // escaped already).
    if !out.starts_with('\\')
        && let Some(marker) = block_marker(&out)
    {
        out.insert(marker, '\\');
    }
    out
}

/// A transcript placed into a note ([`place_transcript`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptPlace {
    /// The note with the transcript.
    pub content: String,
    /// The first line of the transcript's block in `content`.
    pub line: usize,
}

/// `content` with `text` ([`transcript_text`]) as a block right under the block that embeds
/// `target` — `![[target]]` or `![…](target)` as written, without a `#t=` fragment; a decoded
/// percent-encoding and the file's name alone also match: a list item's first child (one level
/// deeper, before its other children), a paragraph's (or another top-level block's) next
/// paragraph. Of several blocks that embed it, the one nearest to `near_line` (the line the
/// recording was inserted at; `None`: the first). `None`: no such embed, or `text` blank.
pub fn place_transcript(
    content: &str,
    target: &str,
    near_line: Option<usize>,
    text: &str,
) -> Option<TranscriptPlace> {
    if text.trim().is_empty() || target.trim().is_empty() {
        return None;
    }
    let mut doc = BlockDocument::new(content);
    let (found, _) = embedding_block(&doc, target, near_line)?;
    let line = insert_blocks(&mut doc, found, &[text.to_owned()])?;
    Some(TranscriptPlace {
        content: doc.text(),
        line,
    })
}

/// [`place_transcript`] of a transcript with its times: the blocks of [`transcript_blocks`]
/// right under the block that embeds `target`, in order — a list item's children (its first
/// ones), else paragraphs after it — their moment links written the way that embed names the
/// recording. `duration_ms` is the recording's length (`None`: the last paragraph's end).
/// `line` is the first block's.
pub fn place_timed_transcript(
    content: &str,
    target: &str,
    near_line: Option<usize>,
    paragraphs: &[TimedText],
    duration_ms: Option<i64>,
) -> Option<TranscriptPlace> {
    if target.trim().is_empty() {
        return None;
    }
    let mut doc = BlockDocument::new(content);
    let (found, mut links) = embedding_block(&doc, target, near_line)?;
    links.duration_ms = duration_ms.unwrap_or_else(|| paragraphs.last().map_or(-1, |p| p.end_ms));
    let blocks = transcript_blocks(paragraphs, &links);
    if blocks.is_empty() {
        return None;
    }
    let line = insert_blocks(&mut doc, found, &blocks)?;
    Some(TranscriptPlace {
        content: doc.text(),
        line,
    })
}
