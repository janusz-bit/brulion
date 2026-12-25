//! Which of a set of files a text names, when the text is not one the index reads links from: a
//! damaged canvas, a drawing, a base, a conflict copy, an encrypted note. It asks for the files'
//! names in the text, not for links, and rather finds one too many: a file kept without need costs
//! less than one thrown away that something uses.

use std::collections::HashMap;

use brulion_qt::percent_decoded;
use brulion_text::fold_key;
use zeroize::Zeroizing;

/// What the text is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Written {
    /// As people write: Markdown, YAML.
    Plainly,
    /// Within JSON strings, whose escapes (`\u017c`, `\/`) are read, also where they are broken.
    InJson,
}

/// Where the name of a page counts (the name of an attachment, with its extension, counts
/// anywhere).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PageNames {
    /// Any word of the text may be one: the text is damaged, and so may be its links.
    Anywhere,
    /// In brackets, quotes, a path or a tag: a title such as "Status" is also an ordinary word.
    InLinks,
}

/// Stands for any run of characters that are not ASCII, in names and in texts whose encoding is
/// not known.
const UNKNOWN: char = '\u{FFFD}';

#[derive(Debug)]
struct Name {
    key: String,
    /// Where the longest word of `key`, which it is filed under, starts.
    word_at: usize,
    /// The number of the file.
    file: usize,
    /// A title or an alias, which may be an ordinary word.
    is_title: bool,
}

/// Names by their longest word (the first of those), so a text is read once however many names there
/// are, also when they all begin alike ("Pasted image …").
#[derive(Debug, Default)]
struct Table {
    by_word: HashMap<String, Vec<Name>>,
    /// Names without a word ("🐢").
    wordless: Vec<Name>,
}

/// The words of `text` (runs of `is_word`): their byte ranges.
fn words<'a>(
    text: &'a str,
    is_word: fn(char) -> bool,
) -> impl Iterator<Item = (usize, usize)> + 'a {
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + text[at..].find(is_word)?;
        let end = text[start..]
            .find(|c| !is_word(c))
            .map_or(text.len(), |n| start + n);
        at = end;
        Some((start, end))
    })
}

fn is_ascii_word(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

impl Table {
    fn add(&mut self, key: String, file: usize, is_title: bool, is_word: fn(char) -> bool) {
        if key.trim().is_empty() {
            return;
        }
        let filed = words(&key, is_word).reduce(|best, word| {
            if word.1 - word.0 > best.1 - best.0 {
                word
            } else {
                best
            }
        });
        let name = Name {
            word_at: filed.map_or(0, |(start, _)| start),
            key,
            file,
            is_title,
        };
        match filed {
            Some((start, end)) => {
                let word = name.key[start..end].to_owned();
                self.by_word.entry(word).or_default().push(name);
            }
            None => self.wordless.push(name),
        }
    }

    fn find(
        &self,
        text: &str,
        is_word: fn(char) -> bool,
        pages: PageNames,
        found: &mut dyn FnMut(usize),
    ) {
        for (start, end) in words(text, is_word) {
            for name in self.by_word.get(&text[start..end]).into_iter().flatten() {
                let Some(from) = start.checked_sub(name.word_at) else {
                    continue;
                };
                let to = from + name.key.len();
                if text.get(from..to) != Some(name.key.as_str()) {
                    continue;
                }
                let starts_with_word = name.key.chars().next().is_some_and(is_word);
                if starts_with_word && text[..from].chars().next_back().is_some_and(is_word) {
                    continue;
                }
                // A name that ends with a word ends where that word does ("Plan", not "Planer").
                let ends_with_word = name.key.chars().next_back().is_some_and(is_word);
                if ends_with_word && text[to..].chars().next().is_some_and(is_word) {
                    continue;
                }
                if name.is_title && pages == PageNames::InLinks && !is_in_link(text, from, to) {
                    continue;
                }
                found(name.file);
            }
        }
        for name in &self.wordless {
            if text.contains(&name.key) {
                found(name.file);
            }
        }
    }
}

/// Do the characters around `text[from..to]` look like those of a link, a path, a tag or a quoted
/// name?
fn is_in_link(text: &str, from: usize, to: usize) -> bool {
    // A wiki link may have spaces around its target ("[[ Łąka |on]]").
    if text[..from].trim_end().ends_with("[[")
        && text[to..]
            .trim_start()
            .starts_with([']', '|', '#', '^', '.'])
    {
        return true;
    }
    let before = text[..from].chars().next_back();
    let after = text[to..].chars().next();
    match before {
        Some('#' | '/') => true,
        Some('[' | '(' | '"' | '\'' | '=' | '<') => matches!(
            after,
            Some('[' | ']' | ')' | '"' | '\'' | '|' | '#' | '^' | '.' | '\\' | '>')
        ),
        _ => false,
    }
}

/// `text` with every run of characters that are not ASCII as one [`UNKNOWN`], in lower case.
fn ascii_shape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with(UNKNOWN) {
            out.push(UNKNOWN);
        }
    }
    out
}

/// `text` with the escapes of JSON strings read wherever they stand; what is no escape stays.
pub(crate) fn json_unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let Some(c) = rest.chars().next() else {
            out.push('\\');
            break;
        };
        let known = match c {
            'n' | 'r' => Some('\n'),
            't' => Some('\t'),
            'b' | 'f' => Some(' '),
            '"' | '\\' | '/' => Some(c),
            _ => None,
        };
        if let Some(known) = known {
            out.push(known);
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let unit = |s: &str| {
            let hex = s.strip_prefix('u')?.get(..4)?;
            hex.bytes()
                .all(|b| b.is_ascii_hexdigit())
                .then(|| u16::from_str_radix(hex, 16).ok())?
        };
        let mut units = Vec::new();
        while let Some(u) = unit(rest) {
            units.push(u);
            rest = &rest[5..];
            match rest.strip_prefix('\\') {
                Some(next) if unit(next).is_some() => rest = next,
                _ => break,
            }
        }
        if units.is_empty() {
            out.push('\\');
        } else {
            out.push_str(&String::from_utf16_lossy(&units));
        }
    }
    out.push_str(rest);
    out
}

/// `text` without the backslashes that escape punctuation in Markdown (`foto\_1.png`).
fn markdown_unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' || !chars.peek().is_some_and(char::is_ascii_punctuation) {
            out.push(c);
        } else if let Some(next) = chars.next() {
            out.push(next);
        }
    }
    out
}

/// The names of a set of files.
#[derive(Debug, Default)]
pub(crate) struct FileNames {
    folded: Table,
    /// For a text whose encoding is not known: [`ascii_shape`]s.
    shapes: Table,
    /// The files with a name in an East Asian script: in the encodings of those (Shift JIS, GBK,
    /// Big5) a letter may hold an ASCII byte, so no shape of the name can be looked for.
    any_encoding: Vec<usize>,
}

impl FileNames {
    /// The attachment number `file` is called `name` (with its extension).
    pub(crate) fn add_attachment(&mut self, file: usize, name: &str) {
        self.add(file, name, false);
    }

    /// The note number `file` has this title or alias.
    pub(crate) fn add_title(&mut self, file: usize, title: &str) {
        self.add(file, title, true);
    }

    /// The note number `file` has a block of this id.
    pub(crate) fn add_block(&mut self, file: usize, id: &str) {
        self.add(file, &format!("(({id}))"), false);
    }

    fn add(&mut self, file: usize, name: &str, is_title: bool) {
        self.folded
            .add(fold_key(name), file, is_title, char::is_alphanumeric);
        if name.chars().any(|c| ('\u{2E80}'..'\u{1F000}').contains(&c)) {
            self.any_encoding.push(file);
        }
        self.shapes
            .add(ascii_shape(name), file, is_title, is_ascii_word);
    }

    /// Tells `found` the files `text` names, in any letter case, also percent-encoded.
    pub(crate) fn find(
        &self,
        text: &str,
        written: Written,
        pages: PageNames,
        found: &mut dyn FnMut(usize),
    ) {
        self.each_spelling(text, written, &mut |text| {
            let folded = Zeroizing::new(fold_key(text));
            self.folded
                .find(&folded, char::is_alphanumeric, pages, found);
        });
    }

    /// [`Self::find`] in a text that is not UTF-8, decoded as far as it goes: a name counts when
    /// its ASCII characters stand there, with anything for the others.
    pub(crate) fn find_in_unknown_encoding(
        &self,
        text: &str,
        written: Written,
        pages: PageNames,
        found: &mut dyn FnMut(usize),
    ) {
        self.find(text, written, pages, found);
        self.any_encoding.iter().for_each(|&file| found(file));
        self.each_spelling(text, written, &mut |text| {
            self.shapes
                .find(&ascii_shape(text), is_ascii_word, pages, found);
        });
    }

    /// The files whose names a text that was cut may hold a piece of, at its end or its start.
    pub(crate) fn find_at_cuts(&self, text: &str, found: &mut dyn FnMut(usize)) {
        // What a cut leaves of a letter, of an escape or of a percent-encoded byte goes first.
        let end = |c: char| c.is_whitespace() || c == UNKNOWN;
        let mut text = text.trim_end_matches(end);
        if let Some(at) = text.rfind('\\').filter(|&at| {
            let rest = &text[at + 1..];
            rest.is_empty()
                || (rest.len() < 5
                    && rest.starts_with('u')
                    && rest[1..].bytes().all(|b| b.is_ascii_hexdigit()))
        }) {
            text = &text[..at];
        }
        if let Some(at) = text.rfind('%').filter(|&at| text.len() - at < 3) {
            text = &text[..at];
        }
        let text = json_unescaped(text);
        self.find_pieces(&text, found);
        if text.contains('%') {
            self.find_pieces(percent_decoded(&text).trim_end_matches(end), found);
        }
    }

    fn find_pieces(&self, text: &str, found: &mut dyn FnMut(usize)) {
        const BOUNDS: &[char] = &['"', '/', '[', ']', '|', '\n', '(', '<', '#', '='];
        const LEAST: usize = 2; // characters; one fits too many names
        let start = text.split(BOUNDS).next().unwrap_or_default();
        let end = text.rsplit(BOUNDS).next().unwrap_or_default();
        let mut look = |table: &Table, spelled: fn(&str) -> String| {
            let piece = |p| Some(spelled(p)).filter(|p| p.trim().chars().count() >= LEAST);
            let (start, end) = (piece(start), piece(end));
            for name in table.by_word.values().flatten().chain(&table.wordless) {
                if end.as_ref().is_some_and(|p| name.key.starts_with(p))
                    || start.as_ref().is_some_and(|p| name.key.ends_with(p))
                {
                    found(name.file);
                }
            }
        };
        look(&self.folded, fold_key);
        if text.contains(UNKNOWN) {
            look(&self.shapes, ascii_shape);
        }
    }

    fn each_spelling(&self, text: &str, written: Written, read: &mut dyn FnMut(&str)) {
        let unescaped;
        let text = match written {
            Written::InJson if text.contains('\\') => {
                unescaped = Zeroizing::new(json_unescaped(text));
                unescaped.as_str()
            }
            _ => text,
        };
        read(text);
        if text.contains('\\') {
            read(&Zeroizing::new(markdown_unescaped(text)));
        }
        if text.contains('%') {
            read(&Zeroizing::new(percent_decoded(text)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: &[&str] = &[
        "Żółw.md",
        "Plan.md",
        "assets/tło.png",
        "🐢.md",
        "(Szkic).png",
    ];

    fn names() -> FileNames {
        let mut names = FileNames::default();
        for (i, path) in FILES.iter().enumerate() {
            let name = brulion_util::paths::basename(path);
            match name.strip_suffix(".md") {
                Some(title) => names.add_title(i, title),
                None => names.add_attachment(i, name),
            }
        }
        names.add_title(1, "Zamiar na jutro");
        names.add_block(1, "a1b2");
        names
    }

    fn named(text: &str, written: Written, pages: PageNames) -> Vec<&'static str> {
        let mut out = Vec::new();
        names().find(text, written, pages, &mut |i| out.push(FILES[i]));
        out.sort_unstable();
        out.dedup();
        out
    }

    #[test]
    fn a_name_is_a_whole_word_in_any_spelling() {
        use PageNames::Anywhere;
        use Written::{InJson, Plainly};
        let rows: &[(&str, Written, &[&str])] = &[
            ("zob. żółw i spółka", Plainly, &["Żółw.md"]),
            ("ŻÓŁW", Plainly, &["Żółw.md"]),
            ("z\u{307}o\u{301}łw", Plainly, &["Żółw.md"]), // decomposed
            ("żółwie", Plainly, &[]),
            ("przedplan planowania", Plainly, &[]),
            ("a/Plan.md", Plainly, &["Plan.md"]),
            ("zamiar na JUTRO", Plainly, &["Plan.md"]),
            ("((a1b2))", Plainly, &["Plan.md"]),
            ("a1b2", Plainly, &[]),
            ("assets/t%C5%82o.png", Plainly, &["assets/tło.png"]),
            ("nietło.png", Plainly, &[]),
            ("tło.pngx", Plainly, &[]),
            (r"t\u0142o.png", InJson, &["assets/tło.png"]),
            (r"\u017b\u00F3\u0142w", InJson, &["Żółw.md"]),
            (r"assets\/t\u0142o.png\n", InJson, &["assets/tło.png"]),
            (r"\ud83d\udc22", InJson, &["🐢.md"]),
            (r"\nPlan\n", InJson, &["Plan.md"]),
            (r"\", InJson, &[]),
            (r"\u01", InJson, &[]),
            (r"\ud83d", InJson, &[]),
            ("x (Szkic).png", Plainly, &["(Szkic).png"]),
            ("", Plainly, &[]),
        ];
        for (text, written, expected) in rows {
            assert_eq!(named(text, *written, Anywhere), *expected, "{text}");
        }
    }

    #[test]
    fn an_ordinary_word_is_no_link() {
        use PageNames::InLinks;
        for text in [
            "[[Plan]]",
            "[[Plan|on]]",
            "[[ Plan ]]",
            "[[Plan |on]]",
            "[[ Plan|on]]",
            "[[Praca/Plan#Cel]]",
            "[on](Plan.md)",
            "#plan ",
            "link(\"Plan\")",
            "file.path == 'Praca/Plan.md'",
        ] {
            assert_eq!(
                named(text, Written::Plainly, InLinks),
                ["Plan.md"],
                "{text}"
            );
        }
        for text in ["Plan na jutro", "- plan", "\"Plan budowy\"", "plan: x"] {
            assert!(named(text, Written::Plainly, InLinks).is_empty(), "{text}");
        }
        // The name of an attachment is no ordinary word.
        assert_eq!(
            named("okładka: tło.png", Written::Plainly, InLinks),
            ["assets/tło.png"]
        );
    }

    /// Each word of a text is compared with the names filed under it: names that begin alike must
    /// not all be under the word they share, or a large text takes minutes.
    #[test]
    fn names_that_begin_alike_are_filed_apart() {
        let mut names = FileNames::default();
        for i in 0..500 {
            names.add_attachment(i, &format!("Wklejony obraz {}.png", 20_251_210_100_000 + i));
        }
        for table in [&names.folded, &names.shapes] {
            assert_eq!(table.by_word.len(), 500);
            assert!(table.wordless.is_empty());
        }
        let mut out = Vec::new();
        names.find(
            "![[Wklejony obraz 20251210100007.png]]",
            Written::Plainly,
            PageNames::InLinks,
            &mut |i| out.push(i),
        );
        assert_eq!(out, [7]);
    }

    #[test]
    fn names_in_a_text_of_an_unknown_encoding() {
        // "[[Żółw]] ![[tło.png]] Plan" in Windows-1250.
        let bytes = b"[[\xAF\xF3\xB3w]] ![[t\xB3o.png]] Plan";
        let text = String::from_utf8_lossy(bytes);
        let mut out = Vec::new();
        names().find_in_unknown_encoding(&text, Written::Plainly, PageNames::Anywhere, &mut |i| {
            out.push(FILES[i])
        });
        out.sort_unstable();
        out.dedup();
        // (A name without one ASCII character may be any of the others there.)
        assert_eq!(out, ["Plan.md", "assets/tło.png", "Żółw.md", "🐢.md"]);
    }
}
