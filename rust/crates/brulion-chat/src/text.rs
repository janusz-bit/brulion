//! The page's lines, fenced code, message starts, reminders, inline Markdown, picture embeds —
//! the small readers the conversation's functions share.

use std::sync::LazyLock;

use regex::Regex;

use crate::qt::{S, trimmed};

pub(crate) const USER: &str = "🧑";
pub(crate) const ASSISTANT: &str = "🤖";

pub(crate) fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the chat patterns compile")
}

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        pub(crate) static $name: std::sync::LazyLock<regex::Regex> =
            LazyLock::new(|| $crate::text::re(&$text));
    };
}
pub(crate) use pattern;

/// The page's lines without their line breaks ("\r\n" or "\n"); a last line without a line
/// break only when it is not empty.
pub(crate) fn split_lines(content: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut from = 0;
    loop {
        let end = content[from..].find('\n').map(|i| from + i);
        let raw = &content[from..end.unwrap_or(content.len())];
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        match end {
            None => {
                if !line.is_empty() {
                    lines.push(line);
                }
                break;
            }
            Some(e) => {
                lines.push(line);
                from = e + 1;
            }
        }
    }
    lines
}

pub(crate) fn is_blank(line: &str) -> bool {
    trimmed(line).is_empty()
}

/// The bytes of leading spaces and tabs.
pub(crate) fn indent_of(line: &str) -> usize {
    line.bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count()
}

/// A fence that opens or closes fenced code: its character and length, 0 for none. A list
/// marker may come before it (`- ````).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Fence {
    pub ch: u8,
    pub length: usize,
    /// Nothing but the fence (and white space) after it: it may close one.
    pub bare: bool,
}

pattern!(LIST_MARKER, r"^(?:[-*+]|[0-9]{1,9}[.)])[ \t]+");

pub(crate) fn fence_of(line: &str) -> Fence {
    let mut s = &line[indent_of(line)..];
    if let Some(m) = LIST_MARKER.find(s) {
        s = &s[m.end()..];
    }
    let Some(&ch) = s.as_bytes().first() else {
        return Fence::default();
    };
    if ch != b'`' && ch != b'~' {
        return Fence::default();
    }
    let n = s.bytes().take_while(|&b| b == ch).count();
    if n < 3 {
        return Fence::default();
    }
    let info = &s[n..];
    if ch == b'`' && info.contains('`') {
        return Fence::default(); // (a backtick fence's info string has no backtick)
    }
    Fence {
        ch,
        length: n,
        bare: trimmed(info).is_empty(),
    }
}

/// Follows fenced code line by line: `inside` while a fence is open.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FenceTracker {
    pub ch: u8,
    pub length: usize,
}

impl FenceTracker {
    pub fn inside(&self) -> bool {
        self.length > 0
    }

    pub fn feed(&mut self, line: &str) {
        let f = fence_of(line);
        if !self.inside() {
            if f.length > 0 {
                self.ch = f.ch;
                self.length = f.length;
            }
        } else if f.length >= self.length && f.ch == self.ch && f.bare {
            self.length = 0;
        }
    }
}

/// The marker a message's first line starts with: its role and where its text starts (bytes).
pub(crate) fn start_of(line: &str) -> Option<(crate::Role, usize)> {
    let b = line.as_bytes();
    if b.len() < 3 || !matches!(b[0], b'-' | b'*' | b'+') || !matches!(b[1], b' ' | b'\t') {
        return None;
    }
    let i = 1 + indent_of(&line[1..]);
    let rest = &line[i..];
    let role = if rest.starts_with(USER) {
        crate::Role::User
    } else if rest.starts_with(ASSISTANT) {
        crate::Role::Assistant
    } else {
        return None;
    };
    let after = i + USER.len();
    if after < b.len() && !matches!(b[after], b' ' | b'\t') {
        return None; // "🤖x": text that starts with the emoji, no message
    }
    Some((role, after + indent_of(&line[after..])))
}

/// The leading white space the indented lines have in common.
pub(crate) fn common_indent<'a>(lines: &[&'a str]) -> &'a str {
    let mut common: Option<&str> = None;
    for line in lines {
        if is_blank(line) {
            continue;
        }
        let indent = &line[..indent_of(line)];
        if indent.is_empty() {
            continue; // (a line at the start: another top-level line, kept as it is)
        }
        common = Some(match common {
            None => indent,
            Some(c) => {
                let n = c
                    .bytes()
                    .zip(indent.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                &c[..n]
            }
        });
    }
    common.unwrap_or("")
}

pattern!(
    REMINDER,
    r"⏰!?[ \t]*[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ T][0-9]{1,2}:[0-9]{2})?|\(@[0-9]{4}-[0-9]{2}-[0-9]{2}[^)\n]*\)"
);

/// The line's reminders (`⏰ 2026-11-16 09:00`, `⏰! …`, `(@2026-11-16 …)`) inside a code span,
/// outside the code spans it has.
pub(crate) fn quiet_reminders(line: &str) -> String {
    if !line.contains('⏰') && !line.contains("(@") {
        return line.to_owned();
    }
    let quiet = |text: &str| REMINDER.replace_all(text, "`${0}`").into_owned();
    let b = line.as_bytes();
    let mut out = String::with_capacity(line.len() + 8);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'`' {
            let run = b[i..].iter().take_while(|&&c| c == b'`').count();
            // The closing run of as many backticks, not part of a longer one.
            let mut close = None;
            let mut j = i + run;
            while j < b.len() {
                if b[j] != b'`' {
                    j += 1;
                    continue;
                }
                let k = b[j..].iter().take_while(|&&c| c == b'`').count();
                if k == run {
                    close = Some(j);
                    break;
                }
                j += k;
            }
            match close {
                None => {
                    out.push_str(&line[i..i + run]);
                    i += run;
                }
                Some(c) => {
                    out.push_str(&line[i..c + run]);
                    i = c + run;
                }
            }
            continue;
        }
        let end = line[i..].find('`').map_or(line.len(), |e| i + e);
        out += &quiet(&line[i..end]);
        i = end;
    }
    out
}

pattern!(
    BLOCK,
    r"^(?:```|~~~|#{1,6}(?:[ \t]|$)|\||>|(?:[-*+]|[0-9]{1,9}[.)])(?:[ \t]|$))"
);

/// The line opens a block of its own (code, a list, a heading, a table, a quote): a message
/// starting with it has its marker on a line of its own.
pub(crate) fn opens_block(line: &str) -> bool {
    BLOCK.is_match(line)
}

pattern!(WIKI, r"!?\[\[([^\]|]*)(?:\|([^\]]*))?\]\]");
pattern!(MD_LINK, r"!?\[([^\]]*)\]\([^)]*\)");
pattern!(MARKS, r"\*\*|__|~~|==|`+");

/// Inline Markdown as readable text: links by their shown text, emphasis and code marks out.
pub(crate) fn plain_inline(s: &str) -> String {
    let out = WIKI.replace_all(s, |c: &regex::Captures<'_>| {
        let alias = c.get(2).map_or("", |m| m.as_str());
        if alias.is_empty() {
            let target = &c[1];
            target[..target.find('#').unwrap_or(target.len())].to_owned()
        } else {
            alias.to_owned()
        }
    });
    let out = MD_LINK.replace_all(&out, "${1}");
    MARKS.replace_all(&out, "").into_owned()
}

/// A picture embed of a text: `![[name]]` and `![alt](path)` of the notebook's own pictures.
#[derive(Debug, Clone)]
pub(crate) struct Embed {
    pub start: usize,
    pub length: usize,
    pub name: String,
}

pub(crate) fn is_picture_name(name: &str) -> bool {
    use brulion_qt::{
        ends_with_ignoring_case as ends_with_ci, starts_with_ignoring_case as starts_with_ci,
    };
    if name.is_empty() || name.contains("://") || starts_with_ci(name, "data:") {
        return false;
    }
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
        .iter()
        .any(|kind| ends_with_ci(name, kind))
}

pattern!(
    EMBED,
    format!(
        r#"!\[\[([^\[\]|#^\n]+?)(?:[|#^][^\[\]\n]*)?\]\]|!\[[^\]\n]*\]\(<?([^){S}>]+)>?(?:[ \t]+"[^"\n]*")?\)"#
    )
);

pub(crate) fn embeds_in(markdown: &str) -> Vec<Embed> {
    let mut out = Vec::new();
    let mut fence = FenceTracker::default();
    let mut at = 0;
    loop {
        let end = markdown[at..].find('\n').map_or(markdown.len(), |e| at + e);
        let line = &markdown[at..end];
        let code = fence.inside();
        fence.feed(line);
        if !code && fence_of(line).length == 0 && line.contains('!') {
            for c in EMBED.captures_iter(line) {
                let m = c.get(0).expect("group 0");
                // (Not inside a code span: an odd number of backticks before it.)
                if line[..m.start()].bytes().filter(|&b| b == b'`').count() % 2 != 0 {
                    continue;
                }
                let name = trimmed(c.get(1).or_else(|| c.get(2)).map_or("", |g| g.as_str()));
                if is_picture_name(name) {
                    out.push(Embed {
                        start: at + m.start(),
                        length: m.len(),
                        name: name.to_owned(),
                    });
                }
            }
        }
        if end >= markdown.len() {
            break;
        }
        at = end + 1;
    }
    out
}

/// `markdown` without the embeds of `names` (a line that held nothing else goes too).
pub(crate) fn without_embeds(markdown: &str, names: &[String]) -> String {
    const MARK: char = '\u{ffff}';
    let mut out = String::with_capacity(markdown.len());
    let mut at = 0;
    for e in embeds_in(markdown) {
        if !names.contains(&e.name) {
            continue;
        }
        out.push_str(&markdown[at..e.start]);
        out.push(MARK); // (where it was: a line of nothing else goes below)
        at = e.start + e.length;
    }
    out.push_str(&markdown[at..]);
    let mut lines: Vec<String> = Vec::new();
    for line in out.split('\n') {
        if !line.contains(MARK) {
            lines.push(line.to_owned());
            continue;
        }
        let kept: String = line.chars().filter(|&c| c != MARK).collect();
        let kept = kept.trim_end_matches(crate::qt::is_space);
        if !trimmed(kept).is_empty() {
            lines.push(kept.to_owned());
        }
    }
    trimmed(&lines.join("\n")).to_owned()
}

/// The page a frontmatter's link value names: `[[AI/x|y]]` → "AI/x" (an alias, a heading or a
/// block part left out; a value that is no link as written).
pub(crate) fn link_target(value: &str) -> String {
    let mut target = trimmed(value);
    if target.starts_with("[[") && target.ends_with("]]") {
        target = &target[2..target.len() - 2];
    }
    for cut in ['|', '#', '^'] {
        if let Some(at) = target.find(cut) {
            target = &target[..at];
        }
    }
    crate::qt::without_md(trimmed(target)).to_owned()
}
