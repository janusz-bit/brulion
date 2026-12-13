//! Shared machinery of the importers (`importutil_p.h`, `importutil.cpp`): path claims (unique,
//! case-insensitive), the [`ImportContext`] collecting output files, the [`SourceTree`] mapping
//! source files to vault paths with link rewriting, text decoding and small formatting helpers.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use brulion_dates::{Date, QtLocale};
use brulion_markdown::frontmatter::stringify_frontmatter;
use brulion_markdown::journal::journal_path_for_date;
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::{LinkKind, Value, VariantMap};
use brulion_text::split_lines;
use brulion_util::paths;
use brulion_util::strings::utf16_cmp;
use brulion_util::unicode::{case_fold, is_digit, is_letter_or_number, is_space};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use regex::Regex;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

use crate::files::InputFile;
use crate::importer::{ImportOptions, ImportResult, ImportedFile, append_imported};
use crate::links::{
    FoundLink, encode_link_path, markdown_fragment, markdown_link, percent_decode, relative_path,
    replace_links, wiki_link,
};

/// A vault path (`types.h`).
pub type VaultPath = String;

const IMAGE_EXTENSIONS: [&str; 13] = [
    ".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".bmp", ".heic", ".heif", ".avif", ".tif",
    ".tiff", ".ico",
];
const EMBEDDABLE_EXTENSIONS: [&str; 13] = [
    ".pdf", ".mp3", ".m4a", ".wav", ".ogg", ".opus", ".flac", ".webm", ".mp4", ".mov", ".m4v",
    ".3gp", ".aac",
];

/// File systems allow 255 bytes per name (ext4, F2FS, exFAT): a segment keeps room for the
/// extension and a " 99" uniqueness suffix.
const MAX_SEGMENT_BYTES: usize = 200;

/// `s` shortened to at most `max_bytes` bytes of UTF-8, never inside a character.
fn fit_utf8(s: &str, max_bytes: usize) -> &str {
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if i + c.len_utf8() > max_bytes {
            break;
        }
        end = i + c.len_utf8();
    }
    &s[..end]
}

/// Case- and normalisation-insensitive key of a vault path.
pub fn path_key(path: &str) -> String {
    case_fold(&paths::normalize(path))
}

type Exists = Option<Rc<dyn Fn(&str) -> bool>>;

/// Paths taken by this import or by the vault ([`ImportOptions::exists`]).
pub struct PathClaims {
    keys: HashSet<String>,
    /// Path key → first suffix number not tried yet.
    next_suffix: HashMap<String, i32>,
    exists: Exists,
}

impl std::fmt::Debug for PathClaims {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PathClaims")
            .field("claimed", &self.keys.len())
            .finish()
    }
}

impl PathClaims {
    pub fn new(exists: Exists) -> PathClaims {
        PathClaims {
            keys: HashSet::new(),
            next_suffix: HashMap::new(),
            exists,
        }
    }

    pub fn is_taken(&self, path: &str) -> bool {
        self.keys.contains(&path_key(path))
            || self.exists.as_ref().is_some_and(|exists| exists(path))
    }

    /// `path` or a free variant ("Page 2.md", "photo 2.png"), now taken.
    pub fn claim(&mut self, path: &str) -> VaultPath {
        // Like `paths::unique_path` (" 2", " 3", … before the extension), but the search resumes
        // after the suffix found last time: claims only grow, so smaller numbers are still taken.
        // Thousands of "Untitled" notes stay linear.
        let mut free = path.to_owned();
        if self.is_taken(path) {
            // Where the extension starts as it is written: the last dot of the file name, none
            // for a hidden name (the rule of `paths::extension`, whose lower-cased answer can be
            // longer or shorter in bytes than the letters written: "İ" → "i̇", "ẞ" → "ß").
            let base = paths::basename(path);
            let stem_len = match base.rfind('.') {
                Some(dot) if dot > 0 => path.len() - base.len() + dot,
                _ => path.len(),
            };
            let stem = &path[..stem_len];
            let suffix_ext = &path[stem_len..]; // the extension as written
            let key = path_key(path);
            let mut i = (*self.next_suffix.get(&key).unwrap_or(&0)).max(2);
            loop {
                let candidate = format!("{stem} {i}{suffix_ext}");
                if !self.is_taken(&candidate) {
                    free = candidate;
                    self.next_suffix.insert(key, i + 1);
                    break;
                }
                i += 1;
            }
        }
        self.keys.insert(path_key(&free));
        free
    }

    /// Mark `path` as taken as it is (a daily note appended to an existing file).
    pub fn reserve(&mut self, path: &str) {
        self.keys.insert(path_key(path));
    }
}

static RESERVED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:CON|PRN|AUX|NUL|COM[0-9\x{B9}\x{B2}\x{B3}]|LPT[0-9\x{B9}\x{B2}\x{B3}])")
        .expect("valid pattern")
});

/// One path segment for a page or folder name: `sanitize_file_name` without leading dots (hidden
/// files), trailing dots / spaces and names Windows reserves ("CON" → "CON_": vaults sync to
/// Windows too), without bidirectional controls (they disguise names), at most 200 bytes of UTF-8
/// (file systems allow 255 per name; room is left for the extension and a " 2" suffix) — "Untitled"
/// when nothing is left.
pub fn page_segment(name: &str) -> String {
    // Bidirectional controls (a right-to-left override makes "…exe.md" look like another name).
    let clean: String = name
        .chars()
        .filter(|&c| {
            let u = c as u32;
            !(u == 0x061C
                || u == 0x200E
                || u == 0x200F
                || (0x202A..=0x202E).contains(&u)
                || (0x2066..=0x2069).contains(&u)
                || u == 0xFEFF)
        })
        .collect();
    let sanitized = paths::sanitize_file_name(&clean);
    let fitted = fit_utf8(&sanitized, MAX_SEGMENT_BYTES);
    let stripped = fitted.trim_end_matches(|c: char| c == '.' || is_space(c));
    // "../x" → ".. x" after the cleanup: never a hidden file.
    let mut s = stripped
        .trim_start_matches(|c: char| c == '.' || is_space(c))
        .to_owned();
    if s.is_empty() {
        return "Untitled".to_owned();
    }
    // Names Windows reserves, with any extension ("nul.txt"): Syncthing and Nextcloud clients there
    // refuse them.
    if let Some(m) = RESERVED.find(&s) {
        let end = m.end();
        if end == s.len() || s[end..].starts_with('.') {
            s.insert(end, '_');
        }
    }
    s
}

/// `title` as frontmatter `aliases` when [`page_segment`] had to change it (characters that file
/// names cannot hold, length), so links and search still find the note by its real title.
pub fn add_title_alias(frontmatter: &mut VariantMap, title: &str) {
    let t = title.trim();
    if t.is_empty() || page_segment(t) == t {
        return;
    }
    let mut aliases = frontmatter
        .get("aliases")
        .map(Value::to_string_list)
        .unwrap_or_default();
    if !aliases.iter().any(|a| a == t) {
        aliases.insert(0, t.to_owned());
    }
    frontmatter.insert("aliases".to_owned(), Value::StringList(aliases));
}

static EXTENSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.([A-Za-z0-9]{1,10})$").expect("valid pattern"));

/// A file name for an attachment: the stem sanitised, the extension kept (lower-cased).
pub fn attachment_file_name(name: &str) -> String {
    let trimmed = name.trim();
    match EXTENSION.captures(trimmed) {
        Some(m) if m.get(0).expect("whole match").start() > 0 => {
            let start = m.get(0).expect("whole match").start();
            format!(
                "{}.{}",
                page_segment(&trimmed[..start]),
                m[1].to_ascii_lowercase()
            )
        }
        _ => page_segment(trimmed),
    }
}

/// Each segment of a relative path made safe (pages: [`page_segment`], the last one of an
/// attachment path: [`attachment_file_name`]).
pub fn safe_relative_path(relative: &str, attachment: bool) -> String {
    let unified = relative.replace('\\', "/");
    let mut parts: Vec<&str> = unified
        .split('/')
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
        .collect();
    let count = parts.len();
    let mut safe: Vec<String> = parts
        .drain(..)
        .enumerate()
        .map(|(k, part)| {
            if k + 1 == count && attachment {
                attachment_file_name(part)
            } else {
                page_segment(part)
            }
        })
        .collect();
    if safe.is_empty() {
        safe.push("Untitled".to_owned());
    }
    safe.join("/")
}

/// Collects the output of one importer run.
#[derive(Debug)]
pub struct ImportContext {
    options: ImportOptions,
    attachment_folder: String,
    claims: PathClaims,
    result: ImportResult,
    /// Path key → index in files.
    journal_index: HashMap<String, usize>,
    /// Requested → stored.
    attachments: HashMap<String, Vec<(Vec<u8>, VaultPath)>>,
    /// The same, files on disk.
    file_attachments: HashMap<String, Vec<(String, VaultPath)>>,
    /// Warnings given (each once).
    warned: HashSet<String>,
}

impl ImportContext {
    pub fn new(options: &ImportOptions, importer_name: &str) -> ImportContext {
        let mut options = options.clone();
        options.target_folder = paths::normalize(&options.target_folder);
        let fallback = if options.target_folder.is_empty() {
            importer_name.to_owned()
        } else {
            paths::basename(&options.target_folder).to_owned()
        };
        let subfolder = if options.attachment_subfolder.trim().is_empty() {
            page_segment(&fallback)
        } else {
            safe_relative_path(&options.attachment_subfolder, false)
        };
        let base = paths::normalize(&options.config.attachments_folder);
        let attachment_folder =
            paths::join(if base.is_empty() { "assets" } else { &base }, &subfolder);
        let claims = PathClaims::new(options.exists.clone());
        ImportContext {
            options,
            attachment_folder,
            claims,
            result: ImportResult::default(),
            journal_index: HashMap::new(),
            attachments: HashMap::new(),
            file_attachments: HashMap::new(),
            warned: HashSet::new(),
        }
    }

    pub fn options(&self) -> &ImportOptions {
        &self.options
    }

    /// Vault path for a page at `relative` (e.g. "Folder/Title") under the target folder: segments
    /// made safe, ".md" added. Not claimed.
    pub fn page_path(&self, relative: &str) -> VaultPath {
        let rel = safe_relative_path(paths::strip_markdown_extension(relative), false);
        paths::join(&self.options.target_folder, &format!("{rel}.md"))
    }

    /// [`page_path`](Self::page_path), made unique and claimed.
    pub fn claim_page(&mut self, relative: &str) -> VaultPath {
        let path = self.page_path(relative);
        self.claims.claim(&path)
    }

    /// A file that is no page ("Books.base") at `relative` under the target folder: segments made
    /// safe (the last one keeps its extension), unique and claimed.
    pub fn claim_file(&mut self, relative: &str) -> VaultPath {
        let path = paths::join(
            &self.options.target_folder,
            &safe_relative_path(relative, true),
        );
        self.claims.claim(&path)
    }

    /// `<attachmentsFolder>/<subfolder>/<relative>` made safe, unique and claimed.
    pub fn claim_attachment(&mut self, relative: &str) -> VaultPath {
        let path = paths::join(&self.attachment_folder, &safe_relative_path(relative, true));
        self.claims.claim(&path)
    }

    /// Mark a vault path as taken (a daily note the import writes): later claims avoid it.
    pub fn reserve_path(&mut self, path: &str) {
        self.claims.reserve(path);
    }

    /// The folder receiving attachments.
    pub fn attachment_folder(&self) -> &str {
        &self.attachment_folder
    }

    /// Daily-note path of `date` (the notebook's journal settings).
    pub fn journal_path(&self, date: Date) -> VaultPath {
        let dialect = brulion_notebook::dialect_config(&self.options.config);
        journal_path_for_date(date, &dialect, QtLocale::C)
    }

    /// Wiki-link target of the daily note of `date`: its title ("2026-10-14"), or its path without
    /// ".md" when the title alone names no single day (a format with folders, "yyyy/MM/dd").
    pub fn journal_link_target(&self, date: Date) -> String {
        let path = self.journal_path(date);
        let title = paths::page_title(&path);
        // The title is unique when it holds the whole date (it parses back to `date`).
        let last_section = self
            .options
            .config
            .journal_file_format
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_owned();
        for format in [last_section.as_str(), "yyyy-MM-dd", "yyyy_MM_dd"] {
            if !format.is_empty()
                && brulion_dates::qt_format::parse_date(title, format, QtLocale::C, 1900)
                    == Some(date)
            {
                return title.to_owned();
            }
        }
        paths::strip_markdown_extension(&path).to_owned()
    }

    /// Add a page (UTF-8, "\n" line endings as given).
    pub fn add_page(&mut self, path: &str, content: &str) {
        self.result
            .files
            .push(ImportedFile::new(path, content.as_bytes().to_vec()));
    }

    /// Add (or extend) the daily note of `date`; returns its path.
    pub fn add_journal(&mut self, date: Date, content: &str) -> VaultPath {
        let path = self.journal_path(date);
        let key = path_key(&path);
        if let Some(&index) = self.journal_index.get(&key) {
            let file = &mut self.result.files[index];
            file.data = append_imported(&file.data, content.as_bytes());
            return path;
        }
        self.journal_index.insert(key, self.result.files.len());
        let mut file = ImportedFile::new(&path, content.as_bytes().to_vec());
        file.append = true;
        self.result.files.push(file);
        path
    }

    /// Add an attachment under the attachment folder; identical data under the same requested name
    /// is stored once. Returns its vault path.
    pub fn add_attachment(&mut self, relative: &str, data: &[u8]) -> VaultPath {
        let key = path_key(&safe_relative_path(relative, true));
        if let Some(stored) = self.attachments.get(&key)
            && let Some((_, path)) = stored.iter().find(|(bytes, _)| bytes == data)
        {
            return path.clone();
        }
        let path = self.claim_attachment(relative);
        self.attachments
            .entry(key)
            .or_default()
            .push((data.to_vec(), path.clone()));
        self.add_file(&path, data);
        path
    }

    /// [`add_attachment`](Self::add_attachment) of an input file as it is: its data, or its file on
    /// disk (passed on, never read; the same file under the same requested name is stored once).
    pub fn add_attachment_file(&mut self, relative: &str, file: &InputFile) -> VaultPath {
        if !file.on_disk() {
            return self.add_attachment(relative, &file.data);
        }
        let key = path_key(&safe_relative_path(relative, true));
        if let Some(stored) = self.file_attachments.get(&key)
            && let Some((_, path)) = stored.iter().find(|(source, _)| *source == file.file)
        {
            return path.clone();
        }
        let path = self.claim_attachment(relative);
        self.file_attachments
            .entry(key)
            .or_default()
            .push((file.file.clone(), path.clone()));
        self.add_input_file(&path, file);
        path
    }

    /// Add a file at a claimed path.
    pub fn add_file(&mut self, path: &str, data: &[u8]) {
        self.result
            .files
            .push(ImportedFile::new(path, data.to_vec()));
    }

    /// [`add_file`](Self::add_file) of an input file as it is (on disk: passed on, never read).
    pub fn add_input_file(&mut self, path: &str, file: &InputFile) {
        if !file.on_disk() {
            self.add_file(path, &file.data);
            return;
        }
        self.result
            .files
            .push(ImportedFile::on_disk_file(path, &file.file, file.file_size));
    }

    /// Add an allowlisted configuration/metadata file (e.g. `.brulion/bookmarks.json`,
    /// `.brulion/snippets/custom.css`) to [`ImportResult::config_files`].
    pub fn add_config_file(&mut self, path: &str, data: Vec<u8>) {
        self.result.config_files.push(ImportedFile::new(path, data));
    }

    pub fn warn(&mut self, message: &str) {
        if self.warned.insert(message.to_owned()) {
            self.result.warnings.push(message.to_owned());
        }
    }

    pub fn take(&mut self) -> ImportResult {
        self.journal_index.clear();
        self.attachments.clear();
        self.file_attachments.clear();
        self.warned.clear();
        std::mem::take(&mut self.result)
    }
}

/// How the links of pages are written when they move.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageLinks {
    /// Link style kept (wiki stays wiki, Markdown stays Markdown).
    #[default]
    Keep,
    /// Markdown links to pages become wiki links `[[Page|label]]`.
    Wiki,
}

/// Maps the files of a tree-shaped source (a vault, an export folder) to their vault paths and
/// rewrites path-based links of pages moved by the import.
#[derive(Debug, Default)]
pub struct SourceTree {
    /// Title key → destination keys.
    pages_by_title: HashMap<String, HashSet<String>>,
    /// Source key → vault path.
    destinations: HashMap<String, String>,
    /// Source key → source path as given.
    sources: HashMap<String, String>,
    /// Base name key (with and without .md) → sources.
    by_base_name: HashMap<String, Vec<String>>,
    /// `resolve` of bare names, cleared by `add`.
    best_by_base_name: RefCell<HashMap<String, Option<String>>>,
}

impl SourceTree {
    pub fn new() -> SourceTree {
        SourceTree::default()
    }

    pub fn add(&mut self, source: &str, destination: &str) {
        self.best_by_base_name.borrow_mut().clear();
        let key = path_key(source);
        if !self.sources.contains_key(&key) {
            let base = path_key(paths::basename(source));
            self.by_base_name
                .entry(base.clone())
                .or_default()
                .push(source.to_owned());
            let stripped = path_key(paths::strip_markdown_extension(paths::basename(source)));
            if stripped != base {
                self.by_base_name
                    .entry(stripped)
                    .or_default()
                    .push(source.to_owned());
            }
        }
        self.sources.insert(key.clone(), source.to_owned());
        self.destinations.insert(key, destination.to_owned());
        if paths::is_markdown(destination) {
            self.pages_by_title
                .entry(path_key(paths::page_title(destination)))
                .or_default()
                .insert(path_key(destination));
        }
    }

    /// Wiki-link target of a page destination: its title when no other page of the tree has the
    /// same title, else the vault path without ".md".
    pub fn wiki_target(&self, destination: &str) -> String {
        let title = paths::page_title(destination);
        let shared = self
            .pages_by_title
            .get(&path_key(title))
            .is_some_and(|set| set.len() > 1);
        if shared {
            paths::strip_markdown_extension(destination).to_owned()
        } else {
            title.to_owned()
        }
    }

    pub fn contains(&self, source: &str) -> bool {
        self.sources.contains_key(&path_key(source))
    }

    pub fn destination(&self, source: &str) -> VaultPath {
        self.destinations
            .get(&path_key(source))
            .cloned()
            .unwrap_or_default()
    }

    fn lookup(&self, p: &str) -> Option<String> {
        if p.is_empty() {
            return None;
        }
        if let Some(found) = self.sources.get(&path_key(p)) {
            return Some(found.clone());
        }
        if !paths::is_markdown(p) {
            return self.sources.get(&path_key(&format!("{p}.md"))).cloned();
        }
        None
    }

    fn best(candidates: &[String]) -> Option<String> {
        candidates
            .iter()
            .min_by(|a, b| utf16_len_cmp(a, b))
            .cloned()
    }

    /// The source file a link `target` written in `from_source` points to: relative to the linking
    /// file, from the source root, then (wiki links only) by unique base name — shortest path
    /// first —, with or without ".md".
    pub fn resolve(&self, target: &str, from_source: &str, wiki: bool) -> Option<String> {
        let t = target.trim().replace('\\', "/");
        if t.is_empty() {
            return None;
        }
        let rooted = t.starts_with('/');
        if !rooted && let Some(found) = self.lookup(&paths::join(paths::dirname(from_source), &t)) {
            return Some(found);
        }
        if let Some(found) = self.lookup(&paths::normalize(&t)) {
            return Some(found);
        }
        if !wiki {
            return None;
        }
        let normalized = paths::normalize(&t);
        if !normalized.contains('/') {
            // Many pages may share a base name ("Untitled", "README"): the pick is cached.
            let key = path_key(&normalized);
            if let Some(cached) = self.best_by_base_name.borrow().get(&key) {
                return cached.clone();
            }
            let picked = self.by_base_name.get(&key).and_then(|c| Self::best(c));
            self.best_by_base_name
                .borrow_mut()
                .insert(key, picked.clone());
            return picked;
        }
        // A path suffix ("Folder/Page" for "Vault/Folder/Page.md"): candidates share the base name.
        let suffix = format!("/{}", path_key(&normalized));
        let suffix_md = format!("{suffix}.md");
        let candidates: Vec<String> = self
            .by_base_name
            .get(&path_key(paths::basename(&normalized)))
            .map(|list| {
                list.iter()
                    .filter(|source| {
                        let key = path_key(source);
                        key.ends_with(&suffix) || key.ends_with(&suffix_md)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        Self::best(&candidates)
    }

    /// Rewrite the links of a page that moved from `source` to `destination(source)`. Bare wiki
    /// names keep working by base name and stay as written unless the file was renamed.
    pub fn rewrite(&self, content: &str, source: &str, style: PageLinks) -> String {
        let own = self.destination(source);
        let own_dir = paths::dirname(&own).to_owned();
        replace_links(content, &|l: &FoundLink| -> Option<String> {
            if l.target.is_empty() {
                return None;
            }
            match l.kind {
                LinkKind::Wiki | LinkKind::Embed => {
                    let src = self.resolve(&l.target, source, true)?;
                    let to = self.destination(&src);
                    let page = paths::is_markdown(&to);
                    let new_target = if page {
                        paths::strip_markdown_extension(&to).to_owned()
                    } else {
                        to.clone()
                    };
                    if !l.target.contains('/') && !l.target.contains('\\') {
                        let written = if page {
                            paths::strip_markdown_extension(&l.target).to_owned()
                        } else {
                            l.target.clone()
                        };
                        if path_key(paths::basename(&new_target)) == path_key(&written) {
                            return None; // a bare name still resolves by base name
                        }
                    }
                    Some(wiki_link(
                        &new_target,
                        &l.heading,
                        &l.block_id,
                        &l.display,
                        l.kind == LinkKind::Embed,
                    ))
                }
                LinkKind::Markdown => {
                    if l.has_url_scheme {
                        return None;
                    }
                    let src = self.resolve(&l.target, source, false)?;
                    let to = self.destination(&src);
                    if style == PageLinks::Wiki && paths::is_markdown(&to) && !l.image {
                        let mut label = l.display.trim().to_owned();
                        let target = self.wiki_target(&to);
                        if label.contains("]]") || label.contains('|') || label.contains('[') {
                            label = String::new();
                        }
                        let same = brulion_qt::eq_ignoring_case(&label, paths::basename(&target));
                        return Some(wiki_link(
                            &target,
                            &l.heading,
                            &l.block_id,
                            if same { "" } else { &label },
                            false,
                        ));
                    }
                    let relative = relative_path(&own_dir, &to);
                    let mut written = l.destination.as_str();
                    if written.starts_with('<') && written.ends_with('>') && written.len() >= 2 {
                        written = &written[1..written.len() - 1];
                    }
                    let path_part = match written.find('#') {
                        Some(hash) => &written[..hash],
                        None => written,
                    };
                    if percent_decode(path_part) == relative {
                        return None;
                    }
                    Some(markdown_link(
                        &l.display,
                        &format!(
                            "{}{}",
                            encode_link_path(&relative),
                            markdown_fragment(&l.heading, &l.block_id)
                        ),
                        l.image,
                        &l.title,
                    ))
                }
                _ => None,
            }
        })
    }
}

/// `a.size() != b.size() ? a.size() < b.size() : a < b` with sizes in UTF-16 units and `<` by UTF-16
/// code units.
fn utf16_len_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    brulion_util::strings::utf16_len(a)
        .cmp(&brulion_util::strings::utf16_len(b))
        .then_with(|| utf16_cmp(a, b))
}

// --- small helpers -------------------------------------------------------------------------------

/// Text of a file: UTF-8 (BOM skipped), UTF-16 with BOM, else 8-bit Windows text — windows-1250
/// when Polish letters dominate (old Notepad files on Polish Windows), otherwise windows-1252
/// (`brulion_text::decode_text`: files shared from other apps are decoded the same way).
pub fn decode_text(data: &[u8]) -> String {
    brulion_text::decode_text(data)
}

/// "yyyy-MM-dd HH:mm" wall-clock time of `instant` in `zone`.
pub fn wall_clock(instant: &Timestamp, zone: &TimeZone) -> String {
    let local = instant.to_zoned_datetime(zone.clone()).datetime();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.year(),
        local.month(),
        local.day(),
        local.hour(),
        local.minute()
    )
}

/// A note: frontmatter (keys of `order` first; nothing when `data` is empty) + body; ends with a
/// line break.
pub fn note_with_frontmatter(data: &VariantMap, order: &[String], body: &str) -> String {
    let mut out = if data.is_empty() {
        String::new()
    } else {
        stringify_frontmatter(data, order)
    };
    let trimmed_body = normalize_newlines(body);
    if !trimmed_body.is_empty() {
        out.push_str(&trimmed_body);
        out.push('\n');
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Normalise line endings to "\n" and trim trailing blank lines.
pub fn normalize_newlines(text: &str) -> String {
    let unified = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = unified
        .split('\n')
        .map(|l| {
            let mut l = l.to_owned();
            while (l.ends_with(' ') || l.ends_with('\t')) && !l.ends_with("  ") {
                l.pop();
            }
            l
        })
        .collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let lead = lines.iter().take_while(|l| l.trim().is_empty()).count();
    lines.drain(..lead);
    lines.join("\n")
}

/// Markdown linking to an imported attachment: an embed `![[path]]` for images, audio, video and
/// PDF, else a link `[[path|label]]` (label = file name when empty).
pub fn attachment_link(path: &str, label: &str) -> String {
    let ext = paths::extension(path);
    if IMAGE_EXTENSIONS.contains(&ext.as_str()) || EMBEDDABLE_EXTENSIONS.contains(&ext.as_str()) {
        return wiki_link(path, "", "", "", true);
    }
    wiki_link(
        path,
        "",
        "",
        if label.is_empty() {
            paths::basename(path)
        } else {
            label
        },
        false,
    )
}

/// MIME type → file extension with dot (".png"), empty when unknown.
pub fn extension_for_mime(mime: &str) -> String {
    let key = mime.trim().to_lowercase();
    let key = key.split(';').next().unwrap_or("").trim();
    let ext = match key {
        "image/png" => ".png",
        "image/jpeg" | "image/jpg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "image/svg+xml" => ".svg",
        "image/bmp" => ".bmp",
        "image/heic" => ".heic",
        "image/tiff" => ".tif",
        "application/pdf" => ".pdf",
        "audio/mpeg" | "audio/mp3" => ".mp3",
        "audio/mp4" | "audio/x-m4a" => ".m4a",
        "audio/aac" => ".aac",
        "audio/wav" | "audio/x-wav" => ".wav",
        "audio/ogg" => ".ogg",
        "audio/amr" => ".amr",
        "audio/3gpp" => ".3gp",
        "video/mp4" => ".mp4",
        "video/quicktime" => ".mov",
        "video/webm" => ".webm",
        "text/plain" => ".txt",
        "text/html" => ".html",
        "text/csv" => ".csv",
        "application/json" => ".json",
        "application/zip" => ".zip",
        "application/msword" => ".doc",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => ".docx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => ".xlsx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => ".pptx",
        "application/vnd.oasis.opendocument.text" => ".odt",
        "application/vnd.oasis.opendocument.spreadsheet" => ".ods",
        _ => "",
    };
    ext.to_owned()
}

static DATA_URI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)^data:([^;,]*)((?:;[^;,]*)*),(.*)$").expect("valid pattern")
});

/// A decoded `data:` URI: {MIME type (lower case, "text/plain" when not given), bytes}; `None`
/// when malformed or empty.
pub fn decode_data_uri(uri: &str) -> Option<(String, Vec<u8>)> {
    let m = DATA_URI.captures(uri.trim())?;
    let mime = m[1].trim().to_lowercase();
    let base64 = m[2].to_ascii_lowercase().contains(";base64");
    let payload = m[3].as_bytes();
    let data = if base64 {
        let cleaned: Vec<u8> = payload
            .iter()
            .copied()
            .filter(|&b| b != b' ' && b != b'\n')
            .collect();
        brulion_qt::base64::decode_strict(&cleaned)?
    } else {
        brulion_qt::from_percent_encoding(payload)
    };
    if data.is_empty() {
        return None;
    }
    Some((
        if mime.is_empty() {
            "text/plain".to_owned()
        } else {
            mime
        },
        data,
    ))
}

/// A tag name from free text (labels, categories): whitespace → '-', characters not allowed in
/// tags removed; empty when nothing usable is left (or only digits).
pub fn tag_name(text: &str) -> String {
    let t = text.trim().trim_start_matches('#');
    let mut joined = String::with_capacity(t.len());
    let mut in_space = false;
    for c in t.chars() {
        if is_space(c) {
            if !in_space {
                joined.push('-');
            }
            in_space = true;
        } else {
            joined.push(c);
            in_space = false;
        }
    }
    let kept: String = joined
        .chars()
        .filter(|&c| {
            is_letter_or_number(c)
                || c == '_'
                || c == '-'
                || c == '/'
                || c.general_category() == GeneralCategory::NonspacingMark
        })
        .collect();
    let trimmed = kept.trim_start_matches(['/', '-']).trim_end_matches('/');
    if trimmed.chars().all(is_digit) {
        String::new()
    } else {
        trimmed.to_owned()
    }
}

static TITLE_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:#{1,6}[ \t\n\x0B\x0C\r]+|[-*+][ \t\n\x0B\x0C\r]+(?:\[.\][ \t\n\x0B\x0C\r]+)?|\[.\][ \t\n\x0B\x0C\r]+)")
        .expect("valid pattern")
});

/// A page title from free text: first non-empty line, Markdown heading marks removed, shortened to
/// `max_length` characters (UTF-16 units; at a word boundary).
pub fn title_from_text(text: &str, max_length: usize) -> String {
    for raw_line in normalize_newlines(text).split('\n') {
        let trimmed = raw_line.trim();
        let line = TITLE_PREFIX.replace(trimmed, "").trim().to_owned();
        if line.is_empty() {
            continue;
        }
        if brulion_util::strings::utf16_len(&line) > max_length {
            // The last space within the first `max_length` + 1 units, if past the middle.
            let window = brulion_util::strings::cut_length(&line, max_length + 1);
            let space = line[..window].rfind(' ');
            let cut = match space {
                Some(s) if brulion_util::strings::utf16_len(&line[..s]) > max_length / 2 => s,
                _ => brulion_util::strings::cut_length(&line, max_length),
            };
            return line[..cut].trim().to_owned();
        }
        return line;
    }
    String::new()
}

/// Does `files` contain a path for which `pred` holds?
pub fn any_path(files: &[InputFile], pred: &dyn Fn(&str) -> bool) -> bool {
    files.iter().any(|f| pred(&f.path))
}

/// Remove a folder shared by all paths ("Export/a.md", "Export/b/c.md" → "a.md", "b/c.md") unless
/// `keep` says the folder is meaningful (e.g. a ".textbundle").
pub fn strip_common_root(
    files: &[InputFile],
    keep: Option<&dyn Fn(&str) -> bool>,
) -> Vec<InputFile> {
    let mut out = files.to_vec();
    loop {
        if out.is_empty() {
            return out;
        }
        let mut root = String::new();
        for f in &out {
            let Some(slash) = f.path.find('/').filter(|&s| s > 0) else {
                return out;
            };
            let first = &f.path[..slash];
            if root.is_empty() {
                root = first.to_owned();
            } else if root != first {
                return out;
            }
        }
        if keep.is_some_and(|keep| keep(&root)) {
            return out;
        }
        for f in &mut out {
            f.path = f.path[root.len() + 1..].to_owned();
        }
    }
}

/// Apply `f(line, masked)` to every line outside fenced code (`masked` = the line with inline code
/// and comments blanked, same length) and join the results with the original line endings.
pub fn map_lines_outside_code(content: &str, f: &dyn Fn(&str, &str) -> String) -> String {
    let mut out = String::with_capacity(content.len());
    let mut fence = String::new();
    for l in split_lines(content) {
        let mut bare = l.text.trim();
        // A fence may follow a list marker or quote prefix ("- ```js", "1. ```js", "> ```").
        loop {
            if let Some(rest) = bare.strip_prefix('>') {
                bare = rest.trim();
                continue;
            }
            if bare.starts_with("- ") || bare.starts_with("* ") || bare.starts_with("+ ") {
                bare = bare[2..].trim();
                continue;
            }
            let digits = bare.bytes().take(9).take_while(u8::is_ascii_digit).count();
            let b = bare.as_bytes();
            if digits > 0
                && digits + 1 < b.len()
                && (b[digits] == b'.' || b[digits] == b')')
                && b[digits + 1] == b' '
            {
                bare = bare[digits + 2..].trim();
                continue;
            }
            break;
        }
        if !fence.is_empty() {
            let first = fence.chars().next().unwrap_or('`');
            if bare.starts_with(&fence)
                && bare.trim().chars().count() == bare.chars().filter(|&c| c == first).count()
            {
                fence.clear();
            }
            out.push_str(l.text);
            out.push_str(l.eol.as_str());
            continue;
        }
        if bare.starts_with("```") || bare.starts_with("~~~") {
            let first = bare.chars().next().unwrap_or('`');
            fence = bare.chars().take_while(|&c| c == first).collect();
            out.push_str(l.text);
            out.push_str(l.eol.as_str());
            continue;
        }
        out.push_str(&f(l.text, &mask_inline_code(l.text)));
        out.push_str(l.eol.as_str());
    }
    out
}

/// Content conversion of a tree import: (path, content) → the content to import.
pub type ConvertContent<'a> = &'a dyn Fn(&str, &str) -> String;

/// Rewriting of a non-Markdown vault file (e.g. `.canvas`, `.base`) after paths are mapped:
/// `(content, source_path, tree) -> updated_content`.
pub type RewriteVaultFile<'a> = &'a dyn Fn(&str, &str, &SourceTree) -> String;

/// Import of a tree of Markdown pages and attachments (a vault, an export folder).
#[derive(Default)]
pub struct TreeImport<'a> {
    /// Is a (kept) source file a page? Default: .md / .markdown.
    pub is_page: Option<&'a dyn Fn(&str) -> bool>,
    /// Is a (kept) non-page file a first-class vault document that should stay under
    /// `target_folder` alongside notes instead of moving into `assets/` (e.g. `.canvas`, `.base`)?
    pub is_vault_file: Option<&'a dyn Fn(&str) -> bool>,
    /// Optional content rewriter for files matched by `is_vault_file` (e.g. updating `.canvas`
    /// node paths and links or `.base` folder filters).
    pub rewrite_vault_file: Option<RewriteVaultFile<'a>>,
    /// Source files to leave out (ignored folders such as .obsidian/ are always left out).
    pub skip: Option<&'a dyn Fn(&str) -> bool>,
    /// Page path (relative to the target folder, without extension) for a page source. Default:
    /// the source path without its extension.
    pub page_relative: Option<&'a dyn Fn(&str) -> String>,
    /// Attachment path (relative to the attachment folder) for an attachment source. Default: the
    /// source path.
    pub attachment_relative: Option<&'a dyn Fn(&str) -> String>,
    /// Content conversion before links are rewritten (default: none).
    pub convert: Option<ConvertContent<'a>>,
    pub links: PageLinks,
}

impl std::fmt::Debug for TreeImport<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TreeImport")
            .field("links", &self.links)
            .finish_non_exhaustive()
    }
}

/// Add the pages (links rewritten for their new places) and attachments of `files` to `ctx`.
/// Returns the mapping used (source → vault path).
pub fn import_tree(
    files: &[InputFile],
    ctx: &mut ImportContext,
    options: &TreeImport<'_>,
) -> SourceTree {
    let mut tree = SourceTree::new();
    let mut pages: Vec<(&InputFile, VaultPath)> = Vec::new();
    let mut vault_files: Vec<(&InputFile, VaultPath)> = Vec::new();
    let mut attachments: Vec<(&InputFile, VaultPath)> = Vec::new();
    for f in files {
        if paths::is_ignored(&f.path) || options.skip.is_some_and(|skip| skip(&f.path)) {
            continue;
        }
        let page = match options.is_page {
            Some(is_page) => is_page(&f.path),
            None => paths::is_markdown(&f.path),
        };
        if page {
            let mut rel = match options.page_relative {
                Some(page_relative) => page_relative(&f.path),
                None => f.path.clone(),
            };
            if options.page_relative.is_none()
                && let Some(dot) = rel.rfind('.')
                && rel.rfind('/').is_none_or(|slash| dot > slash)
            {
                rel.truncate(dot);
            }
            let path = ctx.claim_page(&rel);
            pages.push((f, path));
        } else if options
            .is_vault_file
            .is_some_and(|is_vault_file| is_vault_file(&f.path))
        {
            let path = ctx.claim_file(&f.path);
            vault_files.push((f, path));
        } else {
            let rel = match options.attachment_relative {
                Some(attachment_relative) => attachment_relative(&f.path),
                None => f.path.clone(),
            };
            let path = ctx.claim_attachment(&rel);
            attachments.push((f, path));
        }
    }
    for (f, path) in &pages {
        tree.add(&f.path, path);
    }
    for (f, path) in &vault_files {
        tree.add(&f.path, path);
    }
    for (f, path) in &attachments {
        tree.add(&f.path, path);
    }
    for (f, path) in &pages {
        let mut content = decode_text(&f.data);
        if let Some(convert) = options.convert {
            content = convert(&content, &f.path);
        }
        ctx.add_page(path, &tree.rewrite(&content, &f.path, options.links));
    }
    for (f, path) in &vault_files {
        if let Some(rewrite) = options.rewrite_vault_file
            && !f.on_disk()
        {
            let content = decode_text(&f.data);
            let rewritten = rewrite(&content, &f.path, &tree);
            ctx.add_file(path, rewritten.as_bytes());
        } else {
            ctx.add_input_file(path, f);
        }
    }
    for (f, path) in &attachments {
        ctx.add_input_file(path, f);
    }
    tree
}
