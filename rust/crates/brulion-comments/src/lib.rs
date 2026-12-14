//! A shared notebook's comments (docs/SYNTAX.md "Comments") — the port of the C++ core module
//! `comments` (`src/core/comments`): a remark on a page or one of its blocks that is not part of
//! the note's text, one file each (`.brulion/comments/<id>.md`: Markdown with a frontmatter), so
//! two people commenting at once never write one file.
//!
//! ```text
//! ---
//! note: Projekty/Dom.md
//! block: k3f9ab
//! author: Ania Żółwińska
//! created: 2026-11-29T10:12:00
//! reply-to: 20261129-100500-jan-p2x1
//! resolved: true
//! kolor: zielony            ← a key Brulion does not know: kept when the file is written again
//! ---
//! Czy **parter** zostaje?
//! ```
//!
//! [`parse_comment`] / [`serialize_comment`] read and write one file, [`new_comment_id`] names a
//! new one ("20261129-101200-ania-k3f9"), [`threads_of`] groups comments into threads, and
//! [`CommentStore`] keeps them in a notebook through [`CommentFiles`] — the vault's calls the C++
//! store makes (`brulion_vault::Vault` implements it), so the comments go through the vault's
//! history, watchers and sync. No I/O of its own (R7).
//!
//! # Where it matches Qt on purpose
//!
//! * `created` is read by `QDateTime::fromString(value, Qt::ISODate)` ([`brulion_qt::date_time_from_iso`]):
//!   "T" or a space, fractions of any field, "24:00" as the next day, "Z" or `±hh[:mm]` — and
//!   written by `toString("yyyy-MM-ddTHH:mm:ss")`: the fields as given, in the zone the file named.
//! * Positions and cuts count UTF-16 units where the C++ does (the author's slug is ASCII by then).
//! * The store lists the folder as `QDir::entryList({"*.md"}, QDir::Files, QDir::Name)` does: the
//!   pattern in any letter case, hidden files left out, sorted by `QString`'s order (a sync's
//!   conflict copies aside: Differences).
//! * `trimmed()` is `str::trim` (the same white space), `toLower()` [`brulion_util::unicode::to_lower`],
//!   `foldDiacritics()` [`brulion_text::fold_diacritics`], `normalize()` [`brulion_util::paths::normalize`].
//!
//! # Differences
//!
//! * `created` is a civil date-time ([`jiff::civil::DateTime`]) plus the offset the file named
//!   ([`Comment::created_offset`]; `None`: local wall-clock time), where the C++ keeps a `QDateTime`.
//!   Its local zone is a parameter ([`threads_of`], [`CommentStore::new`]) instead of the system's.
//!   Comments are equal when every field is (the C++'s `QDateTime ==` compares instants: a local
//!   time and the same instant written with an offset are equal there).
//! * A local time inside a daylight-saving gap stays as written (Qt moves it on by the gap); one
//!   whose next day would be year 10000 ("9999-12-31T24:00") is no time (Qt writes "+10000-01-01").
//! * Hidden files of the comments folder are those whose names start with "." (Windows' hidden
//!   attribute is the implementor's to leave out).
//! * The random part of a new id comes from [`CommentStore::set_random`] (default: the thread's
//!   generator), not `QRandomGenerator::global()`.
//! * The C++'s `QDateTime` comparison of two local times close to a daylight-saving change may
//!   order them by their wall-clock fields; here they are ordered by their instants in `zone`.
//! * A sync's conflict copy of a comment's file ([`is_conflict_copy_id`]:
//!   `<id>.conflict-GitHub-<stamp>.md`, `<id>.sync-conflict-<stamp>-<device>.md`, …) is no comment
//!   of the store — not listed, counted, resolved or following a page's rename — until the two
//!   versions are merged; the C++ store listed each as one more comment, so a comment two devices
//!   wrote at once showed twice. ([`CommentStore::remove`] still puts one into the trash by its
//!   id, as it does any file of the folder: the way to discard a copy.)
//! * An answer joins the thread of the comment it answers wherever the two sort ([`threads_of`]): in
//!   the same second with its file's name first, or written earlier by a clock that was behind.
//!   The C++ walked the comments in order and started a thread of its own for an answer to a
//!   comment not seen yet, so such an answer showed apart from its question.
//! * [`CommentStore::add_with_extra`] writes a new comment together with keys Brulion does not
//!   know (the text it quotes: `quote`), in the one write of its file; the C++ store has `add`
//!   alone, and such a key took a second write of the file.
//!
//! # Found while porting (kept as the C++ has it)
//!
//! * A value written in quotes has its `"` and `\` escaped, but quotes are read back without undoing
//!   the escapes: an author `"Ania"` comes back as `\"Ania\"` and grows backslashes at each write.
//! * A frontmatter line of the previous file that has no key (white space only, "- item") counts as
//!   an unknown key and is kept — a white-space line comes back empty.
//! * The `*.md` names in any letter case are listed, but "X.MD" is read as "X.md": on a
//!   case-sensitive file system such a comment is never read.
//!
//! # Checked against the C++
//!
//! `tests/comments.rs` ports `tst_comments` (6 of 6 functions, 4 of 4 rows; the store over an
//! in-memory notebook) and adds the store's edges; `tests/props.rs` the properties;
//! `tests/qt_oracle.rs` 11 975 inputs (comment files and their mutations, serialisations over
//! previous files, ids, threads) the C++ module answered the same (`oracle/`, TZ=UTC).

#![forbid(unsafe_code)]

use std::collections::HashMap;

use brulion_qt::date_time_from_iso;
use brulion_util::paths;
use brulion_util::unicode::to_lower;
use jiff::civil::DateTime;

pub use brulion_vault::config::{COMMENTS_FOLDER, is_comment_path};

/// One comment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Comment {
    /// The file's base name.
    pub id: String,
    /// The commented page.
    pub note: String,
    /// Its block's id (no "^"); "" the page.
    pub block: String,
    pub author: String,
    /// As written (its fields, in the zone it was written in); `None`: missing or not a date-time.
    pub created: Option<DateTime>,
    /// Seconds ahead of UTC when `created` was written with "Z" or "±hh:mm"; `None`: local time.
    pub created_offset: Option<i32>,
    /// The id answered ("" a thread's first).
    pub reply_to: String,
    pub resolved: bool,
    /// Markdown.
    pub text: String,
}

/// A thread: its first comment (which carries `resolved`) and its answers, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Thread {
    pub first: Comment,
    pub replies: Vec<Comment>,
}

/// At most this many characters of the author in an id.
const MAX_AUTHOR_CHARS: usize = 32;

/// The keys Brulion writes, in this order.
const KNOWN_KEYS: [&str; 6] = ["note", "block", "author", "created", "reply-to", "resolved"];

fn unquoted(value: &str) -> String {
    let v = value.trim();
    if v.len() >= 2
        && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\'')))
    {
        return v[1..v.len() - 1].to_string();
    }
    v.to_string()
}

/// "---\n<lines>\n---\n<body>": the lines (trimmed, empty ones left out) and the body; `None`
/// without a frontmatter.
fn split(text: &str) -> Option<(Vec<String>, String)> {
    if !text.starts_with("---\n") && !text.starts_with("---\r\n") {
        return None;
    }
    let start = text.find('\n')? + 1;
    let mut at = start;
    while at < text.len() {
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
        if text[at..end].trim() == "---" {
            let lines = text[start..at]
                .split('\n')
                .filter(|l| !l.is_empty())
                .map(|l| l.trim().to_string())
                .collect();
            return Some((lines, text[(end + 1).min(text.len())..].to_string()));
        }
        at = end + 1;
    }
    None
}

/// The key of a frontmatter line ("" for none).
fn key_of(line: &str) -> String {
    match line.find(':') {
        Some(colon) if colon > 0 => to_lower(line[..colon].trim()),
        _ => String::new(),
    }
}

fn value_of(line: &str) -> String {
    unquoted(line.find(':').map_or(line, |colon| &line[colon + 1..]))
}

fn is_yes(value: &str) -> bool {
    matches!(to_lower(value).as_str(), "true" | "yes" | "tak")
}

/// A comment's `created` read from `value` as the C++ reads it (`QDateTime::fromString(value,
/// Qt::ISODate)`): its fields and the offset it names ([`Comment::created`],
/// [`Comment::created_offset`]).
pub fn parse_created(value: &str) -> (Option<DateTime>, Option<i32>) {
    let Some(t) = date_time_from_iso(value) else {
        return (None, None);
    };
    let civil = i16::try_from(t.year).ok().and_then(|year| {
        DateTime::new(
            year,
            t.month as i8,
            t.day as i8,
            t.hour as i8,
            t.minute as i8,
            t.second as i8,
            i32::from(t.msec) * 1_000_000,
        )
        .ok()
    });
    match civil {
        Some(civil) => (Some(civil), t.offset_seconds()),
        None => (None, None),
    }
}

fn read_key(c: &mut Comment, key: &str, value: String) {
    match key {
        "note" => c.note = value,
        "block" => {
            c.block = match value.strip_prefix('^') {
                Some(rest) => rest.to_string(),
                None => value,
            }
        }
        "author" => c.author = value,
        "created" => (c.created, c.created_offset) = parse_created(&value),
        "reply-to" => c.reply_to = value,
        "resolved" => c.resolved = is_yes(&value),
        _ => {}
    }
}

/// A frontmatter value written so YAML reads it back as the same text.
fn yaml_value(value: &str) -> String {
    let plain = !value.is_empty()
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && !value.contains(": ")
        && !value.contains(" #")
        && !value.starts_with(|c: char| "\"'[]{}&*!|>%@`#,?-".contains(c));
    if plain {
        return value.to_string();
    }
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The author as a part of a file name: diacritics folded, lower case, every run of other
/// characters than a–z and 0–9 one "-", none at either end, at most 32; "anon" for none.
fn author_slug(author: &str) -> String {
    let folded = to_lower(&brulion_text::fold_diacritics(author));
    let mut slug = String::with_capacity(folded.len());
    let mut in_run = false;
    for c in folded.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
            in_run = false;
        } else if !in_run {
            slug.push('-');
            in_run = true;
        }
    }
    let mut slug = slug.trim_start_matches('-').to_string();
    slug.truncate(MAX_AUTHOR_CHARS); // (ASCII by now)
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "anon".to_string()
    } else {
        slug.to_string()
    }
}

/// A page's path as a file names it: a path of the notebook, never above it.
fn note_path(value: &str) -> Option<String> {
    if value.is_empty() || value.starts_with('/') || value.contains('\\') {
        return None;
    }
    if value
        .split('/')
        .any(|segment| segment == "." || segment == "..")
    {
        return None;
    }
    let path = paths::normalize(value);
    (!path.is_empty()).then_some(path)
}

/// `QDateTime::toString("yyyy-MM-ddTHH:mm:ss")`.
fn created_text(t: &DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        t.year(),
        t.month(),
        t.day(),
        t.hour(),
        t.minute(),
        t.second()
    )
}

/// Brulion's own keys of `c`, one line each, those without a value left out.
fn frontmatter_of(c: &Comment) -> String {
    let line = |key: &str, value: &str| {
        if value.is_empty() {
            String::new()
        } else {
            format!("{key}: {}\n", yaml_value(value))
        }
    };
    let mut out = line("note", &c.note);
    out += &line("block", &c.block);
    out += &line("author", &c.author);
    if let Some(created) = &c.created {
        out += &format!("created: {}\n", created_text(created));
    }
    out += &line("reply-to", &c.reply_to);
    if c.resolved {
        out += "resolved: true\n";
    }
    out
}

/// Frontmatter lines for keys Brulion does not know, written with a new comment
/// ([`CommentStore::add_with_extra`]): `key: "value"`, the value's `\` and `"` escaped and its
/// line breaks one space each, so a value never starts a line (a key) of its own. Left out: a
/// pair without a value, one whose key is no word (`[A-Za-z0-9][A-Za-z0-9_-]*`), and one whose
/// key is Brulion's own in any letter case — the comment's fields alone say those.
pub fn extra_frontmatter(extra: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (key, value) in extra {
        let is_word = key.starts_with(|c: char| c.is_ascii_alphanumeric())
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if !is_word || KNOWN_KEYS.contains(&to_lower(key).as_str()) {
            continue;
        }
        let one_line = value
            .replace('\r', "\n")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if one_line.is_empty() {
            continue;
        }
        out += &format!(
            "{key}: \"{}\"\n",
            one_line.replace('\\', "\\\\").replace('"', "\\\"")
        );
    }
    out
}

/// The comment in a file's `text`; `None` without a frontmatter, a `note`, or with a note that is
/// no path of the notebook.
pub fn parse_comment(id: &str, text: &str) -> Option<Comment> {
    let (lines, body) = split(text)?;
    let mut c = Comment {
        id: id.to_string(),
        ..Default::default()
    };
    for line in &lines {
        read_key(&mut c, &key_of(line), value_of(line));
    }
    c.note = note_path(&c.note)?;
    c.text = body;
    Some(c)
}

/// The file of `comment`; the keys of `previous` (the file as it was, "" none) Brulion does not
/// know stay, after its own.
pub fn serialize_comment(comment: &Comment, previous: &str) -> String {
    let mut out = format!("---\n{}", frontmatter_of(comment));
    if let Some((lines, _)) = split(previous) {
        for line in &lines {
            if !KNOWN_KEYS.contains(&key_of(line).as_str()) {
                out += line;
                out.push('\n');
            }
        }
    }
    out += "---\n";
    out += &comment.text;
    if !comment.text.is_empty() && !comment.text.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// "yyyyMMdd-HHmmss-<author as a name: a–z, 0–9, '-', at most 32; "anon" none>-<4 letters of random>".
pub fn new_comment_id(when: &DateTime, author: &str, random: u32) -> String {
    let mut random = random;
    let mut tail = [b'a'; 4];
    for letter in tail.iter_mut().rev() {
        *letter = b'a' + (random % 26) as u8;
        random /= 26;
    }
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}-{}-{}",
        when.year(),
        when.month(),
        when.day(),
        when.hour(),
        when.minute(),
        when.second(),
        author_slug(author),
        std::str::from_utf8(&tail).expect("ASCII")
    )
}

/// `.brulion/comments/<id>.md`
pub fn comment_file(id: &str) -> String {
    format!("{COMMENTS_FOLDER}/{id}.md")
}

/// Whether `id` — the base name of a file in the comments folder — names a sync's conflict copy
/// of a comment's file instead of a comment: the version of another device kept beside
/// `.brulion/comments/<id>.md` until the two are merged. The store has no comment of such an id
/// ([`CommentStore::all`]).
///
/// The rule is the notebook's one rule for its Markdown files,
/// [`brulion_util::paths::is_conflict_copy`] on `<id>.md` — the index, the page list, replace,
/// export, publishing and GitHub sync leave the same files out by it:
///
/// * Syncthing's `<id>.sync-conflict-<yyyyMMdd>-<HHmmss>-<DEVICE>.md` (`<DEVICE>`: 7 capitals
///   and digits of the device's id);
/// * Brulion's own `<id>.conflict-<device>-<yyyyMMdd>-<HHmmss>.md`
///   (`brulion_sync::conflict_copy_path`): Nextcloud/WebDAV and device-to-device sync name the
///   other device, GitHub sync "GitHub" (`<id>.conflict-GitHub-<stamp>.md`), the editor "local";
///   a name taken already gains " 2". Told by its marker alone, in any letter case:
///   ".conflict-" anywhere before the ".md".
///
/// Both markers need their leading dot and their hyphen, so the ids the store makes
/// ([`new_comment_id`]: digits, ASCII letters and "-") are never taken for one, and neither are
/// names with ordinary dots, hyphens or letters beyond ASCII ("notatka.v2", "zażółć-gęślą.jaźń",
/// "sync-conflict-…" without the dot).
pub fn is_conflict_copy_id(id: &str) -> bool {
    paths::is_conflict_copy(&comment_file(id))
}

/// The instant of a comment's time in ms (`None` sorts first, as an invalid `QDateTime`): a
/// local time in `zone`.
fn instant_ms(c: &Comment, zone: &jiff::tz::TimeZone) -> Option<i64> {
    let t = c.created?;
    let ts = match c.created_offset {
        Some(seconds) => jiff::tz::Offset::from_seconds(seconds)
            .ok()?
            .to_timestamp(t)
            .ok()?,
        None => zone
            .to_ambiguous_zoned_datetime(t)
            .compatible()
            .ok()?
            .timestamp(),
    };
    Some(ts.as_millisecond())
}

/// Threads of `comments`: an answer joins the thread of the comment it answers (an answer to an
/// answer too), wherever the two sort — in the same second, its file's name before its parent's,
/// or written earlier by a clock that was behind; an answer to a comment that is not in
/// `comments` (gone) starts a thread of its own.
///
/// The order: comments sort by their instant (a local time in `zone`; no time first), equal ones
/// keeping the order given (the store's: by file name). Threads follow in that order of their
/// first comments, and the answers of a thread in that order too — except that an answer never
/// comes before the comment it answers: one that sorts before it follows it directly (its own
/// such answers after it), ahead of the comments sorted after it.
///
/// `reply-to` names the comment of that id sorted last before the answer, else the first after
/// it (ids are file names: one each in a store). Damaged files that answer each other round in a
/// circle (or a file itself) make one thread, started by the one of them sorted first.
pub fn threads_of(mut comments: Vec<Comment>, zone: &jiff::tz::TimeZone) -> Vec<Thread> {
    comments.sort_by_cached_key(|c| instant_ms(c, zone)); // (stable)
    let n = comments.len();
    // The positions of each id, ascending.
    let mut at_of: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, c) in comments.iter().enumerate() {
        at_of.entry(c.id.as_str()).or_default().push(i);
    }
    // The comment each answers, by position.
    let mut parent: Vec<Option<usize>> = comments
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if c.reply_to.is_empty() {
                return None;
            }
            let at = at_of.get(c.reply_to.as_str())?;
            let before = at.partition_point(|&j| j < i); // at[..before] sort before it
            let after = before + usize::from(at.get(before) == Some(&i)); // (not itself)
            before
                .checked_sub(1)
                .map(|k| at[k])
                .or_else(|| at.get(after).copied())
        })
        .collect();
    drop(at_of);
    // Each one's thread's first comment, breaking circles at their first member.
    let mut root: Vec<Option<usize>> = vec![None; n];
    let mut on_path = vec![false; n];
    for start in 0..n {
        let mut path = Vec::new();
        let mut cur = start;
        let first = loop {
            if let Some(r) = root[cur] {
                break r;
            }
            if on_path[cur] {
                let circle = path.iter().position(|&p| p == cur).unwrap_or(0);
                let first = path[circle..].iter().copied().min().unwrap_or(cur);
                parent[first] = None;
                break first;
            }
            on_path[cur] = true;
            path.push(cur);
            match parent[cur] {
                None => break cur,
                Some(p) => cur = p,
            }
        };
        for p in path {
            on_path[p] = false;
            root[p] = Some(first);
        }
    }
    // The threads, then their answers: each placed once the comment it answers is.
    let mut thread_at: Vec<usize> = vec![0; n];
    let mut threads: Vec<Thread> = Vec::new();
    let mut slots: Vec<Option<Comment>> = comments.into_iter().map(Some).collect();
    for i in 0..n {
        if parent[i].is_none() {
            thread_at[i] = threads.len();
            threads.push(Thread {
                first: slots[i].take().unwrap_or_default(),
                replies: Vec::new(),
            });
        }
    }
    let mut placed = vec![false; n];
    let mut waiting: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        if let Some(p) = parent[i]
            && !placed[p]
        {
            waiting[p].push(i);
            continue;
        }
        let mut stack = vec![i];
        while let Some(x) = stack.pop() {
            placed[x] = true;
            if parent[x].is_some() {
                let thread = thread_at[root[x].unwrap_or(x)];
                if let Some(c) = slots[x].take() {
                    threads[thread].replies.push(c);
                }
            }
            stack.extend(std::mem::take(&mut waiting[x]).into_iter().rev());
        }
    }
    threads
}

/// What the store needs of the notebook: the C++ `CommentStore`'s calls of its `Vault`. Paths are
/// vault paths ([`comment_file`]).
pub trait CommentFiles {
    /// The names of the files in the comments folder ([`COMMENTS_FOLDER`]) — files and links to
    /// files, in any order; none when it is missing. (`QDir(vault->rootPath() + "/.brulion/comments")`
    /// with `QDir::Files`; the store picks the `*.md` names that are not hidden and sorts them.)
    fn comment_folder_files(&self) -> Vec<String>;
    /// `Vault::readText(path, &ok)`: the file's text, `None` when it cannot be read.
    fn read_text(&mut self, path: &str) -> Option<String>;
    /// `Vault::writeText(path, text)` (`ChangeSource::User`).
    fn write_text(&mut self, path: &str, text: &str) -> bool;
    /// `Vault::exists(path)`.
    fn exists(&mut self, path: &str) -> bool;
    /// `Vault::remove(path)`: into the trash.
    fn remove(&mut self, path: &str) -> bool;
}

impl<T: CommentFiles + ?Sized> CommentFiles for &mut T {
    fn comment_folder_files(&self) -> Vec<String> {
        (**self).comment_folder_files()
    }
    fn read_text(&mut self, path: &str) -> Option<String> {
        (**self).read_text(path)
    }
    fn write_text(&mut self, path: &str, text: &str) -> bool {
        (**self).write_text(path, text)
    }
    fn exists(&mut self, path: &str) -> bool {
        (**self).exists(path)
    }
    fn remove(&mut self, path: &str) -> bool {
        (**self).remove(path)
    }
}

/// The vault itself: what the C++ `CommentStore` asks of its `Vault *`.
impl CommentFiles for brulion_vault::Vault {
    fn comment_folder_files(&self) -> Vec<String> {
        let fs = self.fs();
        let folder = self.absolute_path(COMMENTS_FOLDER);
        let Ok(names) = fs.read_dir(&folder) else {
            return Vec::new();
        };
        // `QDir::Files`: files and links to files (followed), no folders.
        names
            .into_iter()
            .filter(|name| {
                fs.metadata(&format!("{folder}/{name}"))
                    .is_some_and(|m| m.is_file())
            })
            .collect()
    }
    fn read_text(&mut self, path: &str) -> Option<String> {
        brulion_vault::Vault::read_text(self, path)
    }
    fn write_text(&mut self, path: &str, text: &str) -> bool {
        brulion_vault::Vault::write_text(self, path, text, brulion_vault::ChangeSource::User)
    }
    fn exists(&mut self, path: &str) -> bool {
        brulion_vault::Vault::exists(self, path)
    }
    fn remove(&mut self, path: &str) -> bool {
        brulion_vault::Vault::remove(self, path, brulion_vault::ChangeSource::User)
    }
}

/// The comments of a notebook. Reads the folder each time (comments are few and small); writes
/// through the notebook's files (its history, its watchers, the sync).
pub struct CommentStore<F: CommentFiles> {
    files: F,
    zone: jiff::tz::TimeZone,
    random: Box<dyn FnMut() -> u32 + Send>,
}

impl<F: CommentFiles> std::fmt::Debug for CommentStore<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommentStore").finish_non_exhaustive()
    }
}

impl<F: CommentFiles> CommentStore<F> {
    /// The comments in `files`; local times in `zone` (the system's in the app).
    pub fn new(files: F, zone: jiff::tz::TimeZone) -> Self {
        Self {
            files,
            zone,
            random: Box::new(rand::random::<u32>),
        }
    }

    /// Where the random part of new ids comes from.
    pub fn set_random(&mut self, random: impl FnMut() -> u32 + Send + 'static) {
        self.random = Box::new(random);
    }

    pub fn files(&self) -> &F {
        &self.files
    }

    pub fn files_mut(&mut self) -> &mut F {
        &mut self.files
    }

    /// The comment `id` and its file's text; none of a conflict copy ([`is_conflict_copy_id`]).
    fn read(&mut self, id: &str) -> Option<(Comment, String)> {
        if is_conflict_copy_id(id) {
            return None;
        }
        let text = self.files.read_text(&comment_file(id))?;
        let comment = parse_comment(id, &text)?;
        Some((comment, text))
    }

    /// Every comment, by its file's name. A sync's conflict copies of comment files are left out
    /// ([`is_conflict_copy_id`]), and so are they from [`Self::threads`], [`Self::count`],
    /// [`Self::open_threads`] and [`Self::follow_rename`], which all list the comments here.
    pub fn all(&mut self) -> Vec<Comment> {
        let mut names: Vec<String> = self
            .files
            .comment_folder_files()
            .into_iter()
            .filter(|name| {
                !name.starts_with('.')
                    && name.len() >= 3
                    && name.is_char_boundary(name.len() - 3)
                    && name[name.len() - 3..].eq_ignore_ascii_case(".md")
            })
            .collect();
        names.sort_by(|a, b| brulion_util::strings::utf16_cmp(a, b));
        names
            .iter()
            .filter_map(|name| self.read(&name[..name.len() - 3]).map(|(c, _)| c))
            .collect()
    }

    /// The threads of `note`.
    pub fn threads(&mut self, note: &str) -> Vec<Thread> {
        let mine = self.all().into_iter().filter(|c| c.note == note).collect();
        threads_of(mine, &self.zone)
    }

    /// How many comments `note` has.
    pub fn count(&mut self, note: &str) -> usize {
        self.all().iter().filter(|c| c.note == note).count()
    }

    /// How many of `note`'s threads are not resolved.
    pub fn open_threads(&mut self, note: &str) -> usize {
        self.threads(note)
            .iter()
            .filter(|t| !t.first.resolved)
            .count()
    }

    fn write(&mut self, comment: &Comment, previous: &str) -> bool {
        self.files.write_text(
            &comment_file(&comment.id),
            &serialize_comment(comment, previous),
        )
    }

    /// A new comment (`text` trimmed; `None` for an empty one or a failed write).
    pub fn add(
        &mut self,
        note: &str,
        block: &str,
        author: &str,
        text: &str,
        reply_to: &str,
        now: DateTime,
    ) -> Option<Comment> {
        self.add_with_extra(note, block, author, text, reply_to, now, &[])
    }

    /// A new comment whose file also carries `extra` — keys Brulion does not know, as the text a
    /// comment quotes (`quote`) — from its one write: the notebook (its history, its watchers,
    /// the sync) never holds the comment without them. They stand after Brulion's own keys, where
    /// [`serialize_comment`] keeps them at every later write; each value is one line in double
    /// quotes with its `\` and `"` escaped ([`extra_frontmatter`]).
    #[allow(clippy::too_many_arguments)]
    pub fn add_with_extra(
        &mut self,
        note: &str,
        block: &str,
        author: &str,
        text: &str,
        reply_to: &str,
        now: DateTime,
        extra: &[(&str, &str)],
    ) -> Option<Comment> {
        let said = text.trim();
        if said.is_empty() || note.is_empty() {
            return None;
        }
        let mut c = Comment {
            id: String::new(),
            note: note.to_string(),
            block: block.to_string(),
            author: author.trim().to_string(),
            created: Some(now),
            created_offset: None,
            reply_to: reply_to.to_string(),
            resolved: false,
            text: format!("{said}\n"),
        };
        // (A new name: never over another comment, even of the same second and author.)
        loop {
            c.id = new_comment_id(&now, author, (self.random)());
            if !self.files.exists(&comment_file(&c.id)) {
                break;
            }
        }
        let extra = extra_frontmatter(extra);
        let previous = if extra.is_empty() {
            String::new()
        } else {
            format!("---\n{extra}---\n")
        };
        self.write(&c, &previous).then_some(c)
    }

    /// Marks the thread of `id` resolved or open again (`false`: no such comment, a conflict
    /// copy's id, or a failed write).
    pub fn set_resolved(&mut self, id: &str, resolved: bool) -> bool {
        let Some((mut c, file)) = self.read(id) else {
            return false;
        };
        if c.resolved == resolved {
            return true;
        }
        c.resolved = resolved;
        self.write(&c, &file)
    }

    /// Into the trash, as any file of the notebook — whatever `.brulion/comments/<id>.md` holds:
    /// a comment, a file that is none, or a conflict copy ([`is_conflict_copy_id`]; removing it
    /// discards that version, the comment beside it stays).
    pub fn remove(&mut self, id: &str) -> bool {
        let file = comment_file(id);
        self.files.exists(&file) && self.files.remove(&file)
    }

    /// The comments of `from` now name `to` (one file each); how many. Conflict copies stay as
    /// the sync wrote them (GitHub sync knows its copy by its content).
    pub fn follow_rename(&mut self, from: &str, to: &str) -> usize {
        let mut moved = 0;
        for c in self.all() {
            if c.note != from {
                continue;
            }
            let Some((mut current, file)) = self.read(&c.id) else {
                continue;
            };
            current.note = to.to_string();
            if self.write(&current, &file) {
                moved += 1;
            }
        }
        moved
    }
}
