//! Links in a terminal's output that the program did not mark with OSC 8: web and file addresses,
//! and file paths as compilers, test runners, grep and git print them — `src/main.cpp`,
//! `src/main.cpp:12`, `src/main.cpp:12:5`, `main.cpp(12,5)`, `./a.out`, `~/notes.md`,
//! `a/src/x.h` of a diff. The view looks for them only in the line under the pointer while Ctrl is
//! held, and opens a path only once [`resolve_path`] found the file. Positions are byte offsets.

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

/// What a link is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LinkKind {
    #[default]
    Url,
    Path,
}

/// A link in a line of text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextLink {
    pub kind: LinkKind,
    /// Where it is in the text (bytes): the whole match, a path's :line:column included.
    pub start: usize,
    pub length: usize,
    /// The URL (http, https, file), or the path as written (without its line and column).
    pub target: String,
    /// A path's line and column (1-based; 0: none given).
    pub line: u32,
    pub column: u32,
}

fn group(c: char) -> GeneralCategoryGroup {
    c.general_category_group()
}

fn is_letter_or_number(c: char) -> bool {
    matches!(
        group(c),
        GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number
    )
}

/// White space as `QChar::isSpace`.
fn is_space(c: char) -> bool {
    c == ' '
        || ('\t'..='\r').contains(&c)
        || c == '\u{85}'
        || c == '\u{A0}'
        || (c as u32 > 127 && group(c) == GeneralCategoryGroup::Separator)
}

/// What a URL cannot hold: it ends there.
fn ends_url(c: char) -> bool {
    is_space(c) || (c as u32) < 0x20 || matches!(c, '"' | '\'' | '`' | '<' | '>' | '\u{7f}')
}

/// What paths are made of (letters of any script, digits, and a few marks): anything else ends
/// one.
fn is_path_char(c: char) -> bool {
    is_letter_or_number(c)
        || group(c) == GeneralCategoryGroup::Mark
        || matches!(c, '_' | '-' | '.' | '/' | '~' | '+' | '@')
}

fn scheme_length(text: &str, at: usize) -> Option<usize> {
    let rest = &text.as_bytes()[at..];
    ["https://", "http://", "file://"]
        .into_iter()
        .find(|s| rest.len() >= s.len() && rest[..s.len()].eq_ignore_ascii_case(s.as_bytes()))
        .map(str::len)
}

/// The end of the URL starting at `start`: up to what ends it, then without trailing punctuation
/// and closing brackets it does not open.
fn url_end(text: &str, start: usize) -> usize {
    let mut end = text[start..]
        .find(ends_url)
        .map_or(text.len(), |e| start + e);
    while end > start {
        let last = text[..end].chars().next_back().unwrap_or(' ');
        if ".,;:!?".contains(last) {
            end -= 1;
            continue;
        }
        let open = match last {
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            _ => None,
        };
        if let Some(open) = open {
            let url = &text[start..end];
            if url.matches(open).count() < url.matches(last).count() {
                end -= 1;
                continue;
            }
        }
        break;
    }
    end
}

/// ASCII digits at `at`: their value (capped), and where they end.
fn read_number(text: &str, at: usize) -> Option<(u32, usize)> {
    let digits = text
        .as_bytes()
        .get(at..)?
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits == 0 {
        return None;
    }
    let mut value: u64 = 0;
    for &b in &text.as_bytes()[at..at + digits] {
        value = (value * 10 + u64::from(b - b'0')).min(1_000_000_000);
    }
    Some((value as u32, at + digits))
}

/// A word that may be a path: one with a '/' (not only slashes and dots, no "//" of a URL), or a
/// file name with an extension of letters and digits that is not a number ("1.5", "3.14.2").
fn looks_like_path(word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    if word.contains('/') {
        return !word.contains("//") && word.chars().any(|c| c != '/' && c != '.');
    }
    if !word
        .chars()
        .any(|c| group(c) == GeneralCategoryGroup::Letter)
    {
        return false;
    }
    let Some(dot) = word.rfind('.') else {
        return false;
    };
    if dot == 0 || dot == word.len() - 1 {
        return false;
    }
    let extension = &word[dot + 1..];
    extension.chars().count() <= 12 && extension.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The links of one line of text, in order. URLs: `http://`, `https://`, `file://` up to a space,
/// a quote or an angle bracket, without trailing punctuation or a closing bracket that has no
/// opening one in them. Paths: words with a `/` or a file name extension (`name.ext`), optionally
/// followed by `:line`, `:line:column`, `(line)` or `(line,column)` — candidates only: whether
/// such a file exists is [`resolve_path`]'s question.
pub fn find_links(text: &str) -> Vec<TextLink> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < text.len() {
        let c = text[i..].chars().next().unwrap_or(' ');
        let word_start = text[..i]
            .chars()
            .next_back()
            .is_none_or(|p| !is_letter_or_number(p));
        if word_start
            && matches!(c, 'h' | 'H' | 'f' | 'F')
            && let Some(scheme) = scheme_length(text, i)
        {
            let end = url_end(text, i);
            if end > i + scheme {
                out.push(TextLink {
                    kind: LinkKind::Url,
                    start: i,
                    length: end - i,
                    target: text[i..end].to_owned(),
                    line: 0,
                    column: 0,
                });
                i = end;
                continue;
            }
        }
        if !is_path_char(c) {
            i += c.len_utf8();
            continue;
        }
        // A word of path characters; trailing dots (the end of a sentence) are not the path's.
        let end = text[i..]
            .find(|c: char| !is_path_char(c))
            .map_or(text.len(), |e| i + e);
        let mut word_end = end;
        while word_end > i
            && bytes[word_end - 1] == b'.'
            && &text[i..word_end] != ".."
            && &text[i..word_end] != "."
        {
            word_end -= 1;
        }
        let word = &text[i..word_end];
        // (A '~' only as the home folder's.)
        let tilde_ok =
            !word.contains('~') || (word.starts_with("~/") && word.matches('~').count() == 1);
        if tilde_ok && looks_like_path(word) && word != "~/" {
            let mut link = TextLink {
                kind: LinkKind::Path,
                start: i,
                target: word.to_owned(),
                ..TextLink::default()
            };
            let mut after = word_end;
            if after + 1 < text.len() && bytes[after] == b':' {
                // path:line, path:line:column
                if let Some((line, number_end)) = read_number(text, after + 1)
                    && line > 0
                {
                    link.line = line;
                    after = number_end;
                    if after + 1 < text.len()
                        && bytes[after] == b':'
                        && let Some((column, number_end)) = read_number(text, after + 1)
                        && column > 0
                    {
                        link.column = column;
                        after = number_end;
                    }
                }
            } else if after + 1 < text.len() && bytes[after] == b'(' {
                // path(line), path(line,column), path(line, column) — MSVC, TypeScript
                if let Some((line, number_end)) = read_number(text, after + 1)
                    && line > 0
                {
                    let mut at = Some(number_end);
                    let mut column = 0;
                    if bytes.get(number_end) == Some(&b',') {
                        let mut k = number_end + 1;
                        while bytes.get(k) == Some(&b' ') {
                            k += 1;
                        }
                        at = match read_number(text, k) {
                            Some((c, e)) if c > 0 => {
                                column = c;
                                Some(e)
                            }
                            _ => None,
                        };
                    }
                    if let Some(at) = at
                        && bytes.get(at) == Some(&b')')
                    {
                        link.line = line;
                        link.column = column;
                        after = at + 1;
                    }
                }
            } else if text[after..].starts_with("\", line ") {
                // Python's tracebacks: File "x.py", line 12
                if let Some((line, number_end)) = read_number(text, after + 8)
                    && line > 0
                {
                    link.line = line;
                    after = number_end;
                }
            }
            link.length = after - i;
            out.push(link);
            i = after;
            continue;
        }
        i = end;
    }
    out
}

/// The link of `links` that covers byte `index` of the text.
pub fn link_at(links: &[TextLink], index: usize) -> Option<usize> {
    links
        .iter()
        .position(|l| index >= l.start && index < l.start + l.length)
}

/// `path` with "." and ".." resolved and no doubled separators (as QDir::cleanPath).
pub fn clean_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|p| *p != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            p => parts.push(p),
        }
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{joined}")
    } else if joined.is_empty() {
        ".".into()
    } else {
        joined
    }
}

/// An absolute path: "/…" and, on Windows, "C:/…" or "C:\…".
fn is_absolute(path: &str) -> bool {
    let b = path.as_bytes();
    path.starts_with('/')
        || (b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'/' || b[2] == b'\\'))
}

/// The absolute path of the file `path` names, "" when there is no such file (or it is a folder):
/// `~/…` in `home`, an absolute path as it is, anything else relative to `working_directory` —
/// and, when nothing is there, without a diff's `a/` or `b/` in front. `file://` URLs are not
/// paths. Whether a file is there is `is_file`'s question (the host's: the crate does no I/O).
pub fn resolve_path(
    path: &str,
    working_directory: &str,
    home: &str,
    is_file: &dyn Fn(&str) -> bool,
) -> String {
    if path.is_empty() || path.contains("://") {
        return String::new();
    }
    let existing = |candidate: &str| -> String {
        if is_file(candidate) {
            clean_path(candidate)
        } else {
            String::new()
        }
    };
    if let Some(rest) = path.strip_prefix('~').filter(|r| r.starts_with('/')) {
        return if home.is_empty() {
            String::new()
        } else {
            existing(&format!("{home}{rest}"))
        };
    }
    if is_absolute(path) {
        return existing(path);
    }
    if working_directory.is_empty() || !is_absolute(working_directory) {
        return String::new();
    }
    let found = existing(&format!("{working_directory}/{path}"));
    if !found.is_empty() {
        return found;
    }
    // git's diff names: a/src/x.h, b/src/x.h.
    if path.len() > 2 && (path.starts_with("a/") || path.starts_with("b/")) {
        return existing(&format!("{working_directory}/{}", &path[2..]));
    }
    String::new()
}
