//! A settings file read into memory and written back: what `QSettings(path, IniFormat)` keeps
//! (`QConfFileSettingsPrivate`: `readIniFile`, `readIniSection`, `writeIniFile`).

use std::cmp::Ordering;
use std::collections::HashMap;

use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::to_lower;

use crate::ini;
use crate::value::Value;

/// How the lines of a written file end (`QSettings` writes `\r\n` on Windows, `\n` elsewhere).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LineEnding {
    #[default]
    Lf,
    CrLf,
}

#[derive(Clone, Debug)]
struct Entry {
    /// The key as it was first written (the case is kept; lookups ignore it).
    key: String,
    /// Where the key was in the file it was read from; keys set since have none and follow the
    /// others (`QSettingsIniKey::position`).
    position: Option<u32>,
    value: Value,
}

/// A settings file in memory. Keys are `/`-separated paths (`vaults/current`) compared without
/// regard to case, as `QSettings`' INI keys are.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    entries: HashMap<String, Entry>,
    next_position: u32,
    format_error: bool,
}

/// `QSettingsPrivate::normalizedKey`: a backslash is a `/` (`a\b` is `a/b`), empty segments
/// (`a//b`, `/a`, `a/`) left out.
pub fn normalized_key(key: &str) -> String {
    key.split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

impl Settings {
    /// No keys.
    pub fn new() -> Settings {
        Settings::default()
    }

    /// Reads a file's bytes (`QConfFileSettingsPrivate::readIniFile`): a UTF-8 byte order mark is
    /// skipped; lines starting with `;` are comments; a line without `=` outside a section header
    /// is ignored and raises [`Settings::format_error`] (`QSettings::status() == FormatError`);
    /// a section written twice contributes both its keys (of one key twice the later wins).
    pub fn parse(data: &[u8]) -> Settings {
        let mut settings = Settings::new();
        let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
        let mut pos = 0;
        let mut section = String::new();
        while let Some(line) = read_line(data, &mut pos) {
            let text = &data[line.start..line.start + line.len];
            if text[0] == b'[' {
                let end = text.iter().position(|&b| b == b']');
                let name = match end {
                    Some(end) => &text[1..end],
                    None => {
                        settings.format_error = true;
                        &text[1..]
                    }
                };
                let name = trim_ascii(name);
                section = if name.eq_ignore_ascii_case(b"general") {
                    String::new()
                } else {
                    let mut s = if name.eq_ignore_ascii_case(b"%general") {
                        String::from_utf8_lossy(&name[1..]).into_owned()
                    } else {
                        ini::unescaped_key(name)
                    };
                    s.push('/');
                    s
                };
                continue;
            }
            let Some(equals) = line.equals else {
                settings.format_error = true;
                continue;
            };
            let key = ini::unescaped_key(trim_ascii(&data[line.start..equals]));
            let value = ini::unescaped_value(&data[equals + 1..line.start + line.len]);
            let full = format!("{section}{key}");
            let position = settings.next_position;
            settings.next_position += 1;
            settings.entries.insert(
                to_lower(&full),
                Entry {
                    key: full,
                    position: Some(position),
                    value,
                },
            );
        }
        settings
    }

    /// `QSettings::status() == FormatError` after reading: a line was malformed (and skipped).
    pub fn format_error(&self) -> bool {
        self.format_error
    }

    /// `QSettings::value(key)`: `None` for a key that is not there (Qt's invalid `QVariant`).
    pub fn value(&self, key: &str) -> Option<&Value> {
        self.entries
            .get(&to_lower(&normalized_key(key)))
            .map(|e| &e.value)
    }

    /// `QSettings::contains(key)`.
    pub fn contains(&self, key: &str) -> bool {
        self.value(key).is_some()
    }

    /// `QSettings::setValue(key, value)`: a key that is there keeps its place and its case.
    pub fn set(&mut self, key: &str, value: Value) {
        let key = normalized_key(key);
        if key.is_empty() {
            return;
        }
        match self.entries.get_mut(&to_lower(&key)) {
            Some(entry) => entry.value = value,
            None => {
                self.entries.insert(
                    to_lower(&key),
                    Entry {
                        key,
                        position: None,
                        value,
                    },
                );
            }
        }
    }

    /// `QSettings::remove(key)`: the key and everything below it as a group; an empty `key`
    /// removes every key.
    pub fn remove(&mut self, key: &str) {
        let key = to_lower(&normalized_key(key));
        if key.is_empty() {
            self.entries.clear();
            return;
        }
        let prefix = format!("{key}/");
        self.entries
            .retain(|k, _| *k != key && !k.starts_with(&prefix));
    }

    /// `QSettings::allKeys()`: every key (its case as first written) in `QMap`'s order — by the
    /// key in lower case, UTF-16 unit by unit.
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<&String> = self.entries.keys().collect();
        keys.sort_by(|a, b| utf16_cmp(a, b));
        keys.into_iter()
            .map(|k| self.entries[k].key.clone())
            .collect()
    }

    /// `QSettings::childKeys()` inside `group` ("" the top level).
    pub fn child_keys(&self, group: &str) -> Vec<String> {
        self.children(group, false)
    }

    /// `QSettings::childGroups()` inside `group`.
    pub fn child_groups(&self, group: &str) -> Vec<String> {
        self.children(group, true)
    }

    fn children(&self, group: &str, groups: bool) -> Vec<String> {
        let group = normalized_key(group);
        let depth = if group.is_empty() {
            0
        } else {
            group.split('/').count()
        };
        let prefix = if group.is_empty() {
            String::new()
        } else {
            format!("{}/", to_lower(&group))
        };
        let mut out: Vec<(String, String)> = Vec::new();
        for (lower, entry) in &self.entries {
            if !lower.starts_with(&prefix) {
                continue;
            }
            let segments: Vec<&str> = entry.key.split('/').collect();
            let Some(rest) = segments.get(depth..) else {
                continue;
            };
            let wanted = if groups {
                rest.len() >= 2
            } else {
                rest.len() == 1
            };
            if wanted {
                out.push((to_lower(rest[0]), rest[0].to_owned()));
            }
        }
        out.sort_by(|a, b| utf16_cmp(&a.0, &b.0));
        out.dedup_by(|a, b| a.0 == b.0);
        out.into_iter().map(|(_, original)| original).collect()
    }

    /// `QSettings::isEmpty()` for this file: no keys.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The file `writeIniFile` writes: `[General]` for the keys without a group, then a section
    /// for each group (the part before the first `/`), sections in `QString` order; in a section
    /// the keys in the order they were read in, the ones set since after them in `QString`
    /// order; a blank line between sections; nothing at all for no keys.
    pub fn to_bytes(&self, ending: LineEnding) -> Vec<u8> {
        let eol = match ending {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        };
        let mut sections: Vec<Section<'_>> = Vec::new();
        for entry in self.entries.values() {
            let (section, key) = match entry.key.find('/') {
                Some(slash) => (&entry.key[..slash], &entry.key[slash + 1..]),
                None => ("", entry.key.as_str()),
            };
            match sections.iter_mut().find(|(name, _)| *name == section) {
                Some((_, keys)) => keys.push((entry.position, key, &entry.value)),
                None => sections.push((section, vec![(entry.position, key, &entry.value)])),
            }
        }
        sections.sort_by(|a, b| utf16_cmp(a.0, b.0));
        let mut out = String::new();
        for (i, (section, mut keys)) in sections.into_iter().enumerate() {
            keys.sort_by(|a, b| compare_keys(*a, *b));
            if i != 0 {
                out.push_str(eol);
            }
            let name = ini::escaped_key(section);
            if name.is_empty() {
                out.push_str("[General]");
            } else if name.eq_ignore_ascii_case("general") {
                out.push_str("[%General]");
            } else {
                out.push('[');
                out.push_str(&name);
                out.push(']');
            }
            out.push_str(eol);
            for (_, key, value) in keys {
                out.push_str(&ini::escaped_key(key));
                out.push('=');
                out.push_str(&ini::escaped_value(value));
                out.push_str(eol);
            }
        }
        out.into_bytes()
    }
}

/// A key of a section as it is written: its place in the file it was read from, its name, its value.
type SectionKey<'a> = (Option<u32>, &'a str, &'a Value);

/// A section with its keys.
type Section<'a> = (&'a str, Vec<SectionKey<'a>>);

/// `QSettingsIniKey`'s order: by position (none last), then by name.
fn compare_keys(a: SectionKey<'_>, b: SectionKey<'_>) -> Ordering {
    match (a.0, b.0) {
        (Some(x), Some(y)) if x != y => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => utf16_cmp(a.1, b.1),
    }
}

/// The first of `layers` (the user's file, then the system's fallbacks: [`crate::settings_files`])
/// that holds `key`.
pub fn layered_value<'a>(layers: &[&'a Settings], key: &str) -> Option<&'a Value> {
    layers.iter().find_map(|s| s.value(key))
}

// ---- Reading lines -------------------------------------------------------------------------------

struct Line {
    start: usize,
    len: usize,
    equals: Option<usize>,
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|&b| !is_space(b))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|&b| !is_space(b))
        .map_or(start, |p| p + 1);
    &bytes[start..end]
}

/// `readIniLine`: the next line that is not blank or a comment. A quoted string may run over
/// several lines, a backslash before a line break joins two, `\"` does not end a quote.
fn read_line(data: &[u8], pos: &mut usize) -> Option<Line> {
    let n = data.len();
    loop {
        let mut start = *pos;
        while start < n && is_space(data[start]) {
            start += 1;
        }
        if start >= n {
            *pos = n;
            return None;
        }
        let mut i = start;
        let mut in_quotes = false;
        let mut equals = None;
        while i < n {
            match data[i] {
                b'=' if equals.is_none() => equals = Some(i),
                b'\n' | b'\r' if !in_quotes => break,
                b'\\' if i + 1 < n => {
                    // The character after a backslash is part of the escape (`\"` does not end a
                    // quote, `\\` is a pair); a line break after one joins the next line.
                    let next = data[i + 1];
                    i += 1;
                    if next == b'=' && equals.is_none() {
                        equals = Some(i);
                    } else if matches!(next, b'\n' | b'\r')
                        && i + 1 < n
                        && matches!(data[i + 1], b'\n' | b'\r')
                        && data[i + 1] != next
                    {
                        i += 1;
                    }
                }
                b'"' => in_quotes = !in_quotes,
                _ => {}
            }
            i += 1;
        }
        *pos = i;
        let mut end = i;
        while end > start && is_space(data[end - 1]) {
            end -= 1;
        }
        if data[start] == b';' {
            continue;
        }
        return Some(Line {
            start,
            len: end - start,
            equals: equals.filter(|&e| e < end),
        });
    }
}
