//! What the app does with text and files shared to Brulion from another app (`share.h`: "Share →
//! Brulion" on Android, docs/ANDROID.md; the browser version's share target, docs/WASM.md; files
//! opened with Brulion on a desktop — "Open with", `--open` —, docs/WINDOWS.md and docs/NIXOS.md;
//! the `--share` developer option): the shared content as the platform hands it over (JSON, the
//! share target's query, the files of a launch), one capture text from a shared title, text and
//! link, the title and the content of a new page made from a shared file, the journal block of a
//! shared file, and the page of the open notebook an opened file already is. Pure functions:
//! nothing here reads the clock, looks at a file or writes one.
//!
//! The PCRE2 patterns of the C++ read `\s`, `\d` and `\S` as ASCII's; the `regex` patterns here
//! spell those classes out.

use std::collections::HashSet;
use std::sync::LazyLock;

use brulion_qtjson::{Object, Value, qt_double};
use brulion_qurl::{Url, clean_path};
use brulion_text::decode_text;
use brulion_util::paths;
use brulion_util::strings::{cut_length, utf16_len};
use regex::Regex;

use crate::support::trimmed;

/// Largest shared file Brulion saves (bytes); bigger ones are refused ([`SharedFileProblem::TooLarge`]).
pub const SHARED_FILE_MAX_BYTES: i64 = 2 * 1024 * 1024;
/// Most files one share saves; the rest are listed as refused ("tooMany").
pub const SHARED_FILES_MAX: usize = 20;
/// Most entries one share lists (a forged share or a launch with thousands of files must not make
/// the dialog list them all); the rest are dropped.
pub const SHARED_ENTRIES_MAX: usize = 100;
/// Most characters (UTF-16 units) of shared text kept (Android's `ShareIntent.MAX_TEXT_CHARS`);
/// longer text is cut, never inside a surrogate pair.
pub const SHARED_TEXT_MAX_CHARS: usize = 1_000_000;

/// One shared file. On Android a copy in the app's files (files/share-in/<stamp>/<n>): the
/// sending app's read permission ends with the receiving activity; elsewhere any local file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedFile {
    /// The local copy to read ("" when it could not be copied: `error`).
    pub path: String,
    /// Display name as the sending app gave it ("Lista zakupów.md"; may be "").
    pub name: String,
    /// Its MIME type ("text/markdown"; may be "").
    pub mime: String,
    /// Bytes (-1 = unknown).
    pub size: i64,
    /// Why it cannot be saved: "tooLarge", "notText", "binary", "unreadable", "tooMany" or "".
    pub error: String,
}

impl Default for SharedFile {
    fn default() -> Self {
        Self {
            path: String::new(),
            name: String::new(),
            mime: String::new(),
            size: -1,
            error: String::new(),
        }
    }
}

/// A share as it reaches the app.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SharedContent {
    /// EXTRA_SUBJECT (a web page's title).
    pub subject: String,
    /// EXTRA_TEXT (plain text; a link when a browser shares a page).
    pub text: String,
    /// A separate link (the developer option; Android puts links into `text`).
    pub url: String,
    /// Folder of the local copies, removed once the share is saved or dismissed.
    pub dir: String,
    pub files: Vec<SharedFile>,
    /// Where it came from: "open" — files opened with Brulion on a desktop ("Open with", a
    /// launcher: `--open`); "" — another app's share (Android, the web share target, `--share`).
    pub source: String,
}

impl SharedContent {
    /// Nothing to save: no text, no link and no file.
    pub fn is_empty(&self) -> bool {
        trimmed(&self.subject).is_empty()
            && trimmed(&self.text).is_empty()
            && trimmed(&self.url).is_empty()
            && self.files.is_empty()
    }
}

fn string_value(object: &Object, key: &str) -> String {
    match object.value(key) {
        Value::String(s) => s.as_str().to_owned(),
        _ => String::new(),
    }
}

/// Add `file` to `files` under the caps every share has ([`shared_content_from_json`],
/// [`opened_files_share`], [`merge_opened_shares`]): an entry with nothing in it is skipped, a
/// file without a path is "unreadable", readable files after the first [`SHARED_FILES_MAX`] are
/// "tooMany" (counted in `accepted`). False once [`SHARED_ENTRIES_MAX`] entries are listed
/// (nothing added).
fn append_file(files: &mut Vec<SharedFile>, mut file: SharedFile, accepted: &mut usize) -> bool {
    if files.len() >= SHARED_ENTRIES_MAX {
        return false;
    }
    if file.path.is_empty() && file.name.is_empty() && file.error.is_empty() {
        return true;
    }
    if file.error.is_empty() && file.path.is_empty() {
        file.error = "unreadable".into();
    }
    if file.error.is_empty() {
        *accepted += 1;
        if *accepted > SHARED_FILES_MAX {
            file.error = "tooMany".into();
            file.path.clear();
        }
    }
    files.push(file);
    true
}

/// `text` cut to [`SHARED_TEXT_MAX_CHARS`], never between the two halves of a surrogate pair.
fn limit_shared_text(text: String) -> String {
    if utf16_len(&text) <= SHARED_TEXT_MAX_CHARS {
        return text;
    }
    let keep = cut_length(&text, SHARED_TEXT_MAX_CHARS);
    text[..keep].to_owned()
}

fn hex_value(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// One name or value of an application/x-www-form-urlencoded query: "+" is a space, "%XX" a
/// byte, the rest its UTF-8; the bytes read as UTF-8 (invalid sequences: U+FFFD). A "%" without
/// two hex digits after it stays as it is. (`QUrlQuery` keeps "+" and decodes differently.)
fn form_decode(value: &str) -> String {
    let b = value.as_bytes();
    let mut bytes: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => bytes.push(b' '),
            b'%' if i + 2 < b.len()
                && hex_value(b[i + 1]).is_some()
                && hex_value(b[i + 2]).is_some() =>
            {
                bytes
                    .push(hex_value(b[i + 1]).unwrap_or(0) * 16 + hex_value(b[i + 2]).unwrap_or(0));
                i += 2;
            }
            c => bytes.push(c),
        }
        i += 1;
    }
    brulion_qt::from_utf8(&bytes)
}

/// A command line argument that is a URL rather than a path: "file:" (any form), or a scheme with
/// "://" ("smb://", "sftp://", "https://"). "C:/x.md" and a Linux name with a colon are paths.
fn is_url_argument(argument: &str) -> bool {
    static WITH_AUTHORITY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]+://").expect("valid pattern"));
    brulion_qt::starts_with_ignoring_case(argument, "file:") || WITH_AUTHORITY.is_match(argument)
}

/// The last segment of `path` ("/a/b.md" → "b.md").
fn last_segment(path: &str) -> &str {
    let mut trimmed_path = path;
    while trimmed_path.len() > 1 && trimmed_path.ends_with('/') {
        trimmed_path = &trimmed_path[..trimmed_path.len() - 1];
    }
    trimmed_path
        .rfind('/')
        .map_or(trimmed_path, |i| &trimmed_path[i + 1..])
}

/// Text extensions a shared file may have (lower case, without the dot).
fn is_text_extension(suffix: &str) -> bool {
    matches!(
        brulion_util::unicode::to_lower(suffix).as_str(),
        "md" | "markdown" | "mdown" | "mkd" | "txt" | "text"
    )
}

/// `name` without a text extension ("Lista.md" → "Lista"); other names unchanged.
fn without_text_extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if is_text_extension(&name[dot + 1..]) => &name[..dot],
        _ => name,
    }
}

/// The lines of a text without a leading YAML frontmatter ("---" … "---").
fn without_frontmatter(lines: Vec<String>) -> Vec<String> {
    if lines.first().is_none_or(|l| trimmed(l) != "---") {
        return lines;
    }
    for (i, line) in lines.iter().enumerate().skip(1) {
        let line = trimmed(line);
        if line == "---" || line == "..." {
            return lines[i + 1..].to_vec();
        }
    }
    lines // not closed: not a frontmatter
}

fn split_lines(text: &str) -> Vec<String> {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    let unified = unified.strip_prefix('\u{FEFF}').unwrap_or(&unified);
    unified.split('\n').map(str::to_owned).collect()
}

/// A link destination that stays one destination inside "[title](…)" and "<…>".
fn safe_destination(url: &str) -> String {
    url.replace('(', "%28")
        .replace(')', "%29")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace(' ', "%20")
}

/// `text` without `length` bytes at `from`, the blanks around them joined into one space (a line
/// break kept), trimmed.
fn without_part(text: &str, from: usize, length: usize) -> String {
    let left = text[..from].trim_end_matches([' ', '\t']);
    let right = text[from + length..].trim_start_matches([' ', '\t']);
    // No space before what closes the sentence or a bracket: "(zob. <link>)" leaves "(zob.)".
    let space = !left.is_empty()
        && !right.is_empty()
        && !left.ends_with('\n')
        && !right.starts_with('\n')
        && !right.starts_with(['.', ',', ';', ':', '!', '?', ')', ']', '>']);
    trimmed(&format!("{left}{}{right}", if space { " " } else { "" })).to_owned()
}

macro_rules! pattern {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).expect("valid pattern"));
    };
}

/// One line of a text as a page title: Markdown markers dropped.
fn plain_title_line(line: &str) -> String {
    pattern!(HEADING, r"^#{1,6}[ \t\n\x0B\x0C\r]+");
    pattern!(QUOTE, r"^(?:>[ \t\n\x0B\x0C\r]*)+");
    pattern!(LIST_MARKER, r"^(?:[-*+]|[0-9]+[.)])[ \t\n\x0B\x0C\r]+");
    pattern!(CHECKBOX, r"^\[[ xX/-]\][ \t\n\x0B\x0C\r]+");
    pattern!(WIKI_LINK, r"\[\[(?:[^\]|]*\|)?([^\]]*)\]\]");
    pattern!(MD_LINK, r"!?\[([^\]]*)\]\([^)]*\)");
    pattern!(AUTO_LINK, r"<https?://[^>]*>");
    pattern!(BARE_LINK, r"https?://[^ \t\n\x0B\x0C\r]+");
    pattern!(EMPHASIS, r"\*\*|__|~~|==|\*|`");
    pattern!(SPACES, r"[ \t\n\x0B\x0C\r]+");
    pattern!(
        EDGE_PUNCTUATION,
        r"^[ \t\n\x0B\x0C\r—–:;,|-]+|[ \t\n\x0B\x0C\r—–:;,|-]+$"
    );
    let mut line = trimmed(line).to_owned();
    let remove = |line: &mut String, re: &Regex| {
        *line = re.replace_all(line, "").into_owned();
    };
    remove(&mut line, &QUOTE);
    remove(&mut line, &HEADING);
    remove(&mut line, &LIST_MARKER);
    remove(&mut line, &CHECKBOX);
    line = WIKI_LINK.replace_all(&line, "${1}").into_owned();
    line = MD_LINK.replace_all(&line, "${1}").into_owned();
    remove(&mut line, &AUTO_LINK);
    remove(&mut line, &BARE_LINK); // a link is no title: the text around it is
    remove(&mut line, &EMPHASIS);
    line = SPACES.replace_all(&line, " ").into_owned();
    remove(&mut line, &EDGE_PUNCTUATION); // what was left beside a dropped link
    trimmed(&line).to_owned()
}

/// `title` cut on a word to at most `max` characters (UTF-16 units; a single long word is cut
/// inside).
fn cut_on_word(title: &str, max: usize) -> String {
    if utf16_len(title) <= max {
        return title.to_owned();
    }
    let with_one_more = brulion_qt::left(title, max + 1);
    let cut = match with_one_more.rfind(' ') {
        Some(space) if utf16_len(&with_one_more[..space]) > max / 3 => &with_one_more[..space],
        _ => brulion_qt::left(title, max),
    };
    // Trailing punctuation of a cut sentence reads badly in a file name.
    cut.trim_end_matches(|c: char| {
        brulion_util::unicode::is_space(c) || matches!(c, ',' | ';' | ':' | '-' | '—')
    })
    .to_owned()
}

/// `{"subject", "text", "url", "dir", "source", "files": [{"path", "name", "mime", "size",
/// "error"}]}`; missing keys and values of the wrong type count as absent, a source other than
/// "open" is "", a file without a path is "unreadable", readable files after the first
/// [`SHARED_FILES_MAX`] are "tooMany" (at most [`SHARED_ENTRIES_MAX`] entries are kept). Never
/// fails.
pub fn shared_content_from_json(object: &Object) -> SharedContent {
    let mut share = SharedContent {
        subject: string_value(object, "subject"),
        text: string_value(object, "text"),
        url: string_value(object, "url"),
        dir: string_value(object, "dir"),
        ..SharedContent::default()
    };
    if string_value(object, "source") == "open" {
        share.source = "open".into();
    }
    let mut accepted = 0;
    if let Value::Array(files) = object.value("files") {
        for value in files {
            let Value::Object(entry) = value else {
                continue;
            };
            // Unknown (-1) unless an i64 holds it: converting 2^63 or more (a forged share) is
            // undefined.
            let size = entry.value("size").to_double_or(-1.0);
            let file = SharedFile {
                path: string_value(entry, "path"),
                name: string_value(entry, "name"),
                mime: string_value(entry, "mime"),
                size: if size > -1.0 && size < 9_223_372_036_854_775_808.0 {
                    size as i64
                } else {
                    -1
                },
                error: string_value(entry, "error"),
            };
            if !append_file(&mut share.files, file, &mut accepted) {
                break;
            }
        }
    }
    share
}

/// [`shared_content_from_json`] of a JSON text: anything that is not a JSON object is an empty
/// share.
pub fn shared_content_from_json_bytes(json: &[u8]) -> SharedContent {
    match brulion_qtjson::parse(json) {
        Ok(Value::Object(object)) => shared_content_from_json(&object),
        _ => SharedContent::default(),
    }
}

/// The JSON [`shared_content_from_json`] reads: `shared_content_from_json(shared_content_to_json(x))`
/// equals `x` for a share it made. Empty strings, a size of -1 and an empty source are left out.
pub fn shared_content_to_json(share: &SharedContent) -> Object {
    fn put(target: &mut Object, key: &str, value: &str) {
        if !value.is_empty() {
            target.insert(key, value);
        }
    }
    let mut object = Object::new();
    put(&mut object, "subject", &share.subject);
    put(&mut object, "text", &share.text);
    put(&mut object, "url", &share.url);
    put(&mut object, "dir", &share.dir);
    put(&mut object, "source", &share.source);
    let mut files: Vec<Value> = Vec::new();
    for file in &share.files {
        let mut entry = Object::new();
        put(&mut entry, "path", &file.path);
        put(&mut entry, "name", &file.name);
        put(&mut entry, "mime", &file.mime);
        if file.size >= 0 {
            entry.insert("size", qt_double(file.size as f64));
        }
        put(&mut entry, "error", &file.error);
        files.push(Value::Object(entry));
    }
    if !files.is_empty() {
        object.insert("files", Value::Array(files));
    }
    object
}

/// The browser version's share target launch (wasm/manifest.webmanifest "share_target", GET): the
/// query "share-title=…&share-text=…&share-url=…" as subject, text and url. Read as
/// application/x-www-form-urlencoded: "+" is a space, %XX are UTF-8 bytes (a "%" not followed by
/// two hex digits stays as it is, invalid UTF-8 becomes U+FFFD), a leading "?" is skipped.
/// Unknown keys are ignored, keys are case-sensitive, a repeated key keeps its first value, each
/// value is cut to [`SHARED_TEXT_MAX_CHARS`]. No files, source "". Never fails.
pub fn shared_content_from_query(query: &str) -> SharedContent {
    let mut share = SharedContent::default();
    let query = query.strip_prefix('?').unwrap_or(query);
    let (mut title, mut text, mut url) = (false, false, false);
    for part in query.split('&') {
        let Some(equals) = part.find('=') else {
            continue; // a name alone: no value
        };
        let key = form_decode(&part[..equals]);
        let take = |seen: &mut bool, field: &mut String| {
            if *seen {
                return; // a repeated key keeps its first value
            }
            *seen = true;
            *field = limit_shared_text(form_decode(&part[equals + 1..]));
        };
        match key.as_str() {
            "share-title" => take(&mut title, &mut share.subject),
            "share-text" => take(&mut text, &mut share.text),
            "share-url" => take(&mut url, &mut share.url),
            _ => {}
        }
    }
    share
}

/// A launch's command line split at the first "--open" ([`split_open_arguments`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpenArguments {
    pub options: Vec<String>,
    pub files: Vec<String>,
}

/// A launch's command line split at the first "--open": `options` before it (the program name
/// first), `files` after it — every argument after "--open" is a file, also one that starts with
/// "-". Without "--open" `files` is empty.
pub fn split_open_arguments(arguments: &[String]) -> OpenArguments {
    match arguments.iter().position(|a| a == "--open") {
        None => OpenArguments {
            options: arguments.to_vec(),
            files: Vec::new(),
        },
        Some(open) => OpenArguments {
            options: arguments[..open].to_vec(),
            files: arguments[open + 1..].to_vec(),
        },
    }
}

/// `QDir::isRelativePath` (a Windows drive path counts as absolute everywhere).
fn is_relative_path(path: &str) -> bool {
    let b = path.as_bytes();
    let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    !(path.starts_with('/') || drive)
}

/// Files opened with Brulion (`arguments` as a launcher passes them: paths absolute or relative
/// to `working_directory`, or file:// URLs) as a share with source "open": absolute clean paths
/// ("/" separators), the file name as its name, no mime or size (the app reads the files), the
/// same path once, at most [`SHARED_ENTRIES_MAX`] entries, files after the first
/// [`SHARED_FILES_MAX`] "tooMany" (as [`shared_content_from_json`]). A URL that is no local file
/// (smb://, https://) is an entry with error "unreadable" named after its last path segment;
/// empty arguments are skipped. Pure: no file is looked at. An empty `working_directory` is the
/// process's.
pub fn opened_files_share(arguments: &[String], working_directory: &str) -> SharedContent {
    let mut share = SharedContent {
        source: "open".into(),
        ..SharedContent::default()
    };
    let base = if working_directory.is_empty() {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default()
    } else {
        working_directory.to_owned()
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut accepted = 0;
    for argument in arguments {
        if argument.is_empty() {
            continue;
        }
        let mut file = SharedFile::default();
        let mut key = String::new();
        let mut path = String::new();
        if is_url_argument(argument) {
            let url = Url::new(argument);
            if url.is_local_file() {
                path = url.to_local_file();
            } else {
                // A file of another computer (smb://, sftp://, a web address): none Brulion reads.
                file.name = last_segment(&url.path_decoded()).to_owned();
                if file.name.is_empty() {
                    file.name = argument.clone();
                }
                file.error = "unreadable".into();
                key = argument.clone();
            }
        } else {
            path = argument.replace('\\', "/");
        }
        if !path.is_empty() {
            if is_relative_path(&path) {
                path = if base.is_empty() || base.ends_with('/') {
                    format!("{base}{path}")
                } else {
                    format!("{base}/{path}")
                };
            }
            path = clean_path(&path); // native separators become "/" too
            file.path = path.clone();
            file.name = last_segment(&path).to_owned();
            key = path;
        }
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        if !append_file(&mut share.files, file, &mut accepted) {
            break;
        }
    }
    share
}

/// A newer "open" share joined to one still waiting in the share dialog (Windows starts Brulion
/// once per selected file; two "Open with" in a row): the waiting files, then the newer ones not
/// listed yet (the same path; an entry without a path: the same name and error), the caps applied
/// again as in [`shared_content_from_json`]. Subject, text and url from `newer` when it has any,
/// else from `waiting`. Source "open", no dir.
pub fn merge_opened_shares(waiting: &SharedContent, newer: &SharedContent) -> SharedContent {
    let mut merged = SharedContent {
        source: "open".into(),
        ..SharedContent::default()
    };
    let newer_text = !newer.subject.is_empty() || !newer.text.is_empty() || !newer.url.is_empty();
    let text = if newer_text { newer } else { waiting };
    merged.subject = text.subject.clone();
    merged.text = text.text.clone();
    merged.url = text.url.clone();
    // The same file once: by its path, or — an entry without one (another computer's file, one
    // over the cap) — by its name and reason.
    let mut seen: HashSet<String> = HashSet::new();
    let mut accepted = 0;
    for share in [waiting, newer] {
        for file in &share.files {
            let key = if file.path.is_empty() {
                format!("e:{}:{}", file.error, file.name)
            } else {
                format!("p:{}", file.path)
            };
            if !seen.insert(key) {
                continue;
            }
            if !append_file(&mut merged.files, file.clone(), &mut accepted) {
                return merged;
            }
        }
    }
    merged
}

/// The page of the notebook at `vault_root` that `file` is ("Projekty/Plan.md"), "" when it is
/// none: outside the folder (also "/v2/a.md" for the root "/v"), the folder itself, not Markdown
/// or ignored (`paths::is_ignored`: .trash, .obsidian, logseq… — the notebook's own rule, so
/// ".szkice/Pomysł.md" is a page). Both paths absolute and clean, "/" separators; symbolic links
/// are compared as written (the caller tries them resolved and as given). `ignore_case`: the
/// folder part is compared ignoring letter case (where the file system does, Windows); the page
/// keeps the letters of `file`.
pub fn page_for_opened_file(file: &str, vault_root: &str, ignore_case: bool) -> String {
    if file.is_empty() || vault_root.is_empty() {
        return String::new();
    }
    let mut root = vault_root;
    while root.len() > 1 && root.ends_with('/') {
        root = &root[..root.len() - 1];
    }
    let prefix = if root.ends_with('/') {
        root.to_owned()
    } else {
        format!("{root}/")
    };
    if utf16_len(file) <= utf16_len(&prefix) {
        return String::new();
    }
    let starts = if ignore_case {
        brulion_qt::starts_with_ignoring_case(file, &prefix)
    } else {
        file.starts_with(&prefix)
    };
    if !starts {
        return String::new();
    }
    // (The prefix's characters, one for one: letter case does not change their number.)
    let skip: usize = file
        .chars()
        .take(prefix.chars().count())
        .map(char::len_utf8)
        .sum();
    let page = &file[skip..];
    for segment in page.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return String::new(); // not a clean path
        }
    }
    // The vault's rule (`vaultutil::isTracked`): a folder starting with "." (".szkice") holds
    // pages too, only the folders `paths::is_ignored` names (.trash, .obsidian, logseq…) do not.
    if !paths::is_markdown(page) || paths::is_ignored(page) {
        return String::new();
    }
    page.to_owned()
}

/// One capture text from a share (port of the previous app's share target): a link becomes
/// "[Title](url)" (brackets dropped from the title) or "<url>" without a title, a link inside the
/// text is taken out of it as the link (Android puts it there), parts already contained in
/// another part are dropped, the rest of the text follows after " — " with its lines kept. ""
/// when there is nothing. "Wideo" + "Zobacz to https://yt.be/abc" → "[Wideo](https://yt.be/abc)
/// — Zobacz to".
pub fn compose_shared_text(subject: &str, text: &str, url: &str) -> String {
    pattern!(SPACES, r"[ \t\n\x0B\x0C\r]+");
    pattern!(URL_IN_TEXT, r"https?://[^ \t\n\x0B\x0C\r]+");
    let mut title = trimmed(&SPACES.replace_all(subject, " ")).to_owned();
    let mut body = trimmed(text).to_owned();
    let mut link = trimmed(url).to_owned();
    if link.is_empty() {
        // Android puts a shared page's link into the text: it becomes the link.
        if let Some(found) = URL_IN_TEXT.find(&body) {
            let matched = found.as_str().to_owned();
            link = matched.clone();
            // A sentence's closing punctuation is not part of the link, and neither is a bracket
            // around it: ")" or "]" without its opening one in the link (Wikipedia's
            // "Kraków_(ujednoznacznienie)" keeps its own), or ">".
            let unbalanced = |link: &str, close: char, open: char| {
                link.ends_with(close) && link.matches(open).count() < link.matches(close).count()
            };
            let mut closer: Option<usize> = None; // the bracket that ended the link, in the match
            while let Some(last) = link.chars().next_back() {
                if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'') {
                    link.pop();
                } else if unbalanced(&link, ')', '(') || unbalanced(&link, ']', '[') || last == '>'
                {
                    link.pop();
                    closer = Some(link.len());
                } else {
                    break;
                }
            }
            let mut from = found.start();
            let mut length = found.len();
            if let Some(closer) = closer {
                // "(<link>)" goes with its brackets; otherwise the bracket stays in the text.
                let close = matched[closer..].chars().next().unwrap_or(')');
                let open = match close {
                    ')' => '(',
                    ']' => '[',
                    _ => '<',
                };
                if from > 0 && body[..from].ends_with(open) {
                    from -= 1;
                    length = closer + 2;
                } else {
                    length = closer;
                }
            }
            body = without_part(&body, from, length);
        }
    } else if let Some(at) = body.find(&link) {
        body = without_part(&body, at, link.len());
    }
    if !title.is_empty()
        && (title == link || body == title || (link.is_empty() && body.contains(&title)))
    {
        title.clear();
    }
    let head = if link.is_empty() {
        title
    } else {
        let title = trimmed(&title.replace(['[', ']'], "")).to_owned();
        if title.is_empty() {
            format!("<{}>", safe_destination(&link))
        } else {
            format!("[{title}]({})", safe_destination(&link))
        }
    };
    if head.is_empty() {
        return body;
    }
    if body.is_empty() {
        return head;
    }
    format!("{head} — {body}")
}

/// Why a shared file cannot be saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedFileProblem {
    None,
    NotText,
    TooLarge,
    Binary,
}

/// A file named `name` of type `mime` and `size` bytes (-1 unknown): a text file by its extension
/// (.md, .markdown, .txt, …) or by a "text/" type, at most [`SHARED_FILE_MAX_BYTES`].
pub fn check_shared_file(name: &str, mime: &str, size: i64) -> SharedFileProblem {
    let text_name = name
        .rfind('.')
        .is_some_and(|dot| is_text_extension(&name[dot + 1..]));
    let text_type = brulion_util::unicode::to_lower(trimmed(mime)).starts_with("text/");
    if !text_name && !text_type {
        return SharedFileProblem::NotText;
    }
    if size > SHARED_FILE_MAX_BYTES {
        return SharedFileProblem::TooLarge;
    }
    SharedFileProblem::None
}

/// Bytes that are not text: a NUL byte outside UTF-16 (which has a byte-order mark).
pub fn looks_binary(bytes: &[u8]) -> bool {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return false;
    }
    bytes.contains(&0)
}

/// The error code of `problem` as in [`SharedFile::error`] ("" for None).
pub fn shared_file_error(problem: SharedFileProblem) -> &'static str {
    match problem {
        SharedFileProblem::None => "",
        SharedFileProblem::NotText => "notText",
        SharedFileProblem::TooLarge => "tooLarge",
        SharedFileProblem::Binary => "binary",
    }
}

/// A shared file's bytes as text: UTF-8 (BOM skipped), UTF-16 with BOM, else windows-1250/1252
/// (`brulion_text::decode_text`). Line endings are kept.
pub fn decode_shared_bytes(bytes: &[u8]) -> String {
    decode_text(bytes)
}

/// Title of a new page from a share: the file's name without its text extension ("Lista
/// zakupów.md" → "Lista zakupów", "notatka.TXT" → "notatka"), else the text's first line (after a
/// frontmatter; heading, list and checkbox markers, a link's target, bare links and emphasis
/// dropped), cut on a word to at most 60 characters; sanitised for a file name (no "/": one page,
/// no folders). `fallback` when neither gives a name.
pub fn shared_page_title(file_name: &str, text: &str, fallback: &str) -> String {
    const MAX_TITLE: usize = 60;
    pattern!(WORD_CHARACTER, r"[\p{L}\p{N}]");
    let usable = |candidate: &str| -> String {
        let candidate = trimmed(candidate);
        // sanitize_file_name names an empty result "Untitled", and markers alone ("-", "---")
        // are no title: a title has a letter or a digit.
        if !WORD_CHARACTER.is_match(candidate) {
            return String::new();
        }
        paths::sanitize_file_name(candidate)
    };
    // A display name may carry a folder ("Download/Lista.md" from some file managers).
    let base_start = file_name.rfind(['/', '\\']).map_or(0, |i| i + 1);
    let base = &file_name[base_start..];
    let from_name = usable(without_text_extension(base));
    if !from_name.is_empty() {
        return from_name;
    }
    for line in without_frontmatter(split_lines(text)) {
        let plain = plain_title_line(&line);
        if plain.is_empty() {
            continue;
        }
        let from_text = usable(&cut_on_word(&plain, MAX_TITLE));
        if !from_text.is_empty() {
            return cut_on_word(&from_text, MAX_TITLE);
        }
    }
    fallback.to_owned()
}

/// Content of a new page made from a shared file's text: the text as it is (a .txt is not
/// re-formatted; line endings and every byte kept) with a line break at the end when it has none
/// (in the text's own line ending). "" for blank text.
pub fn shared_page_content(text: &str) -> String {
    if trimmed(text).is_empty() {
        return String::new();
    }
    if text.ends_with('\n') || text.ends_with('\r') {
        return text.to_owned();
    }
    format!(
        "{text}{}",
        if text.contains("\r\n") { "\r\n" } else { "\n" }
    )
}

/// The journal block of a shared file (several files to the journal: one block each): its title
/// in bold as the block's first line ("- **Lista zakupów**"), the file's lines below as the
/// block's continuation lines (indented by two spaces, their own indentation kept: a list in the
/// file stays nested), a frontmatter dropped, runs of blank lines kept as one. Lines joined with
/// "\n" (`append_block` writes the note's own line ending). "- **title**" alone for an empty
/// file.
pub fn shared_file_block(title: &str, text: &str) -> String {
    let clean_title = trimmed(&title.replace('*', "")).to_owned();
    let mut block = if clean_title.is_empty() {
        "- ".to_owned()
    } else {
        format!("- **{clean_title}**")
    };
    let mut lines = without_frontmatter(split_lines(text));
    while lines.first().is_some_and(|l| trimmed(l).is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| trimmed(l).is_empty()) {
        lines.pop();
    }
    let mut previous_blank = false;
    for line in &lines {
        let kept = line.trim_end_matches(brulion_util::unicode::is_space);
        if kept.is_empty() {
            if !previous_blank {
                block.push('\n');
            }
            previous_blank = true;
            continue;
        }
        previous_blank = false;
        block.push_str("\n  ");
        block.push_str(kept);
    }
    block
}
