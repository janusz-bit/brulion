//! Importers: turn files exported by other apps into vault files (docs/SYNTAX.md dialect)
//! (`importer.h`, `importer.cpp`, `importers_p.h`).
//!
//! Path rules (enforced by [`run_import`]): pages go under [`ImportOptions::target_folder`],
//! daily notes to the vault's journal path (journal settings, appended to existing ones),
//! attachments under `<attachmentsFolder>/<subfolder>/` with links rewritten; output paths are
//! relative, never contain "..", never point into ignored folders (.brulion/, .trash/, …) and never
//! collide with each other or with [`ImportOptions::exists`]. Malformed input gives warnings, never
//! a failure.
//!
//! The registry of the built-in importers is part B's: here the [`Importer`] interface and
//! [`Registry`] (which part B fills in presentation order: obsidian, logseq, notion, evernote, keep,
//! onenote, applenotes, mstodo, todoist, joplin, simplenote, roam, trilium, bear, airtable,
//! markdown, html, csv, ics).

use std::collections::HashMap;
use std::rc::Rc;

use brulion_markdown::frontmatter::find_frontmatter;
use brulion_markdown::rename::rename_links;
use brulion_text::detect_eol;
use brulion_tr::tr;
use brulion_util::paths;
use brulion_util::unicode::is_space;
use brulion_vault::config::VaultConfig;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

use crate::csvimport::CsvImportOptions;
use crate::files::{InputFile, same_content};
use crate::importutil::{PathClaims, VaultPath, decode_text, normalize_newlines, path_key};
use crate::tar::{is_tar, read_tar, read_tar_file};
use crate::zip::{
    ZipReadOptions, file_head, is_zip, read_zip, read_zip_file, sanitize_archive_path,
};

/// A file to write into the vault.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportedFile {
    pub path: VaultPath,
    pub data: Vec<u8>,
    /// A daily note: when the file already exists in the vault, append `data` to it (see
    /// [`append_imported`]) instead of creating a copy. Files without the flag never exist yet (as
    /// far as [`ImportOptions::exists`] knows).
    pub append: bool,
    /// The bytes are in this file (an [`InputFile`] on disk passed on), not in `data`: written
    /// into the notebook in pieces. Never with `append`.
    pub file: String,
    pub file_size: i64,
}

impl ImportedFile {
    pub fn new(path: &str, data: Vec<u8>) -> ImportedFile {
        ImportedFile {
            path: path.to_owned(),
            data,
            ..ImportedFile::default()
        }
    }

    pub fn on_disk_file(path: &str, file: &str, size: i64) -> ImportedFile {
        ImportedFile {
            path: path.to_owned(),
            file: file.to_owned(),
            file_size: size,
            ..ImportedFile::default()
        }
    }

    pub fn size(&self) -> i64 {
        if self.file.is_empty() {
            self.data.len() as i64
        } else {
            self.file_size
        }
    }
}

/// Maximum size of a single imported configuration / CSS snippet file (512 KiB).
pub const MAX_CONFIG_IMPORT_BYTES: usize = 512 * 1024;

/// Strictly allowlisted vault metadata paths that an importer may emit in
/// [`ImportResult::config_files`]. Keeping these separate from [`ImportResult::files`] ensures
/// untrusted archive entries can never bypass [`paths::is_ignored`].
pub fn is_allowed_config_import_path(path: &str) -> bool {
    let norm = paths::normalize(path);
    if matches!(
        norm.as_str(),
        ".brulion/types.json"
            | ".brulion/bookmarks.json"
            | ".brulion/graph.json"
            | ".brulion/hotkeys.json"
            | ".brulion/workspaces.json"
            | ".brulion/unique-note.json"
            | ".brulion/appearance.json"
            | ".brulion/obsidian-compat.json"
    ) {
        return true;
    }
    if let Some(rest) = norm.strip_prefix(".brulion/snippets/") {
        return !rest.is_empty()
            && !rest.contains('/')
            && !rest.starts_with('.')
            && rest.len() <= 200
            && brulion_qt::ends_with_ignoring_case(rest, ".css");
    }
    false
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportResult {
    pub files: Vec<ImportedFile>,
    /// Safe allowlisted vault configuration/metadata files (e.g. `.brulion/bookmarks.json`,
    /// `.brulion/types.json`, `.brulion/graph.json`, `.brulion/snippets/*.css`) extracted from
    /// source app configuration such as `.obsidian/`.
    pub config_files: Vec<ImportedFile>,
    /// User-visible (translated) messages.
    pub warnings: Vec<String>,
}

/// Does a vault path exist already ([`ImportOptions::exists`])?
pub type ExistsFn = Rc<dyn Fn(&str) -> bool>;

/// What an import is told.
#[derive(Clone)]
pub struct ImportOptions {
    /// Vault folder receiving the pages: "" = vault root, e.g. "Import/Notion".
    pub target_folder: String,
    /// Vault settings: journals folder / journal file format (daily notes), attachments folder.
    pub config: VaultConfig,
    /// Folder inside the attachments folder for the attachments. Empty: the last segment of
    /// `target_folder`, else the importer's name ("assets/Notion/…").
    pub attachment_subfolder: String,
    /// Time zone of the wall-clock times written into notes; UTC timestamps of the sources
    /// (created/updated, reminders, calendar events) are converted to it.
    pub time_zone: TimeZone,
    /// Does a vault path exist already (compare case-insensitively)? New pages and attachments then
    /// get a unique name ("Page 2.md"). `None`: the vault is treated as empty.
    pub exists: Option<ExistsFn>,
    /// The mapping of spreadsheet columns ("csv" and "airtable" importers).
    pub csv: CsvImportOptions,
    /// "Now" for relative dates in the source ("tomorrow" in a Todoist template), wall-clock time;
    /// `None`: such dates are left out (the io module never reads the clock).
    pub now: Option<DateTime>,
    /// The files given to [`run_import`] are [`prepare_import_files`]'s output already (the app and
    /// the command line prepare an input once, unpacking its archives to their staging folder, and
    /// import it as often as the options change): not prepared again.
    pub input_prepared: bool,
}

impl Default for ImportOptions {
    fn default() -> Self {
        ImportOptions {
            target_folder: String::new(),
            config: VaultConfig::default(),
            attachment_subfolder: String::new(),
            time_zone: TimeZone::system(),
            exists: None,
            csv: CsvImportOptions::default(),
            now: None,
            input_prepared: false,
        }
    }
}

impl std::fmt::Debug for ImportOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportOptions")
            .field("target_folder", &self.target_folder)
            .field("attachment_subfolder", &self.attachment_subfolder)
            .field("exists", &self.exists.is_some())
            .field("now", &self.now)
            .field("input_prepared", &self.input_prepared)
            .finish_non_exhaustive()
    }
}

/// One supported source app or format. Implementations are stateless.
pub trait Importer {
    /// Stable identifier: "obsidian", "logseq", "notion", "evernote", "keep", "onenote",
    /// "applenotes", "mstodo", "todoist", "joplin", "simplenote", "roam", "trilium", "bear",
    /// "airtable", "markdown", "html", "csv", "ics".
    fn id(&self) -> &str;
    /// Display name of the app or format ("Obsidian", "Google Keep", "iCalendar").
    fn name(&self) -> String;
    /// File name patterns for file pickers ("*.enex", "*.zip").
    fn file_types(&self) -> Vec<String>;
    /// How sure the importer is that `files` (prepared, see [`prepare_import_files`]) come from its
    /// app: 0 = not at all, 100 = certain.
    fn detect(&self, files: &[InputFile]) -> i32;
    /// Convert prepared `files`. Use [`run_import`], which prepares the input and enforces the
    /// path rules on the result.
    fn run(&self, files: &[InputFile], options: &ImportOptions) -> ImportResult;
}

/// The importers in presentation order.
#[derive(Default)]
pub struct Registry {
    list: Vec<Box<dyn Importer>>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.list.iter().map(|i| i.id()))
            .finish()
    }
}

impl Registry {
    pub fn new(list: Vec<Box<dyn Importer>>) -> Registry {
        Registry { list }
    }

    /// All importers, in presentation order.
    pub fn importers(&self) -> &[Box<dyn Importer>] {
        &self.list
    }

    /// Importer with the given id.
    pub fn by_id(&self, id: &str) -> Option<&dyn Importer> {
        self.list.iter().find(|i| i.id() == id).map(|i| i.as_ref())
    }

    /// The importer most likely meant for `files` (raw, or `prepared` by
    /// [`prepare_import_files`]): highest `detect` score, or `None` when no importer recognises
    /// them.
    pub fn detect_importer(
        &self,
        files: &[InputFile],
        already_prepared: bool,
    ) -> Option<&dyn Importer> {
        let prepared = if already_prepared {
            files.to_vec()
        } else {
            prepare_import_files(files, &mut Vec::new(), &ZipReadOptions::default())
        };
        let mut best: Option<&dyn Importer> = None;
        let mut best_score = 0;
        for importer in &self.list {
            let score = importer.detect(&prepared);
            if score > best_score {
                best = Some(importer.as_ref());
                best_score = score;
            }
        }
        best
    }
}

const MAX_ARCHIVE_DEPTH: usize = 4;

fn is_junk(path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    if segments.contains(&"__MACOSX") {
        return true;
    }
    let name = segments.last().copied().unwrap_or("");
    name == ".DS_Store" || name == "Thumbs.db" || name == "desktop.ini" || name.starts_with("._")
}

/// A file holding notes (Markdown, text, HTML, an Evernote or calendar export).
fn is_note(path: &str) -> bool {
    let ext = paths::extension(path);
    paths::is_markdown(path) || matches!(ext.as_str(), ".txt" | ".html" | ".htm" | ".enex" | ".ics")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArchiveKind {
    None,
    Zip,
    Tar,
}

fn archive_kind(file: &InputFile) -> ArchiveKind {
    let ext = paths::extension(&file.path);
    let zip_name = matches!(ext.as_str(), ".zip" | ".bear2bk" | ".textpack");
    let tar_name = matches!(ext.as_str(), ".jex" | ".tar");
    if !zip_name && !tar_name {
        return ArchiveKind::None;
    }
    let head;
    let start: &[u8] = if file.on_disk() {
        head = file_head(&file.file, 512);
        &head
    } else {
        &file.data
    };
    if zip_name && is_zip(start) {
        return ArchiveKind::Zip;
    }
    if tar_name && is_tar(start) {
        return ArchiveKind::Tar;
    }
    ArchiveKind::None
}

/// A file of the staging folder (not the user's own picked file).
fn is_staged(file: &InputFile, staging_folder: &str) -> bool {
    if !file.on_disk() || staging_folder.is_empty() {
        return false;
    }
    let absolute = std::path::absolute(staging_folder).unwrap_or_else(|_| staging_folder.into());
    file.file.starts_with(&format!(
        "{}/",
        absolute.to_string_lossy().trim_end_matches('/')
    ))
}

struct Item {
    file: InputFile,
    depth: usize,
    /// False: an archive inside an archive of notes (an attachment).
    unpack: bool,
}

/// Unpack archives in place (.zip, .jex / .tar, .bear2bk, .textpack: their files appear in the
/// archive's folder; archives inside an archive only when it holds no notes of its own — Notion's
/// multi-part export is a ZIP of ZIPs, while a .zip in a vault is an attachment and stays one),
/// make paths safe ([`sanitize_archive_path`]), drop junk (`__MACOSX/`, `.DS_Store`, `Thumbs.db`,
/// `desktop.ini`, `._*` resource forks) and exact duplicates. Damaged archives are kept as plain
/// files and reported in `warnings`. `limits` bound the unpacking (see [`ZipReadOptions`]);
/// `max_total_size` and `max_entries` hold for all archives of the input together — archives
/// inside archives included —, so a few small archive bombs cannot add up. An archive over the
/// remaining budget is kept as a plain file. An input file on disk ([`InputFile::file`]: a picked
/// archive not read in) is read from there piece by piece; with `limits.staging_folder` set, large
/// attachments are unpacked into files there (entries on disk) instead of into memory, and an
/// archive staged there is removed once unpacked.
pub fn prepare_import_files(
    files: &[InputFile],
    warnings: &mut Vec<String>,
    limits: &ZipReadOptions,
) -> Vec<InputFile> {
    let mut out: Vec<InputFile> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut add = |file: InputFile, out: &mut Vec<InputFile>, warnings: &mut Vec<String>| {
        let key = path_key(&file.path);
        match seen.get(&key) {
            None => {
                seen.insert(key, out.len());
                out.push(file);
            }
            Some(&at) => {
                if !same_content(&out[at], &file) {
                    warnings.push(tr!(
                        "IoMessages",
                        "“%1” appears twice in the input; the first copy was used.",
                        file.path
                    ));
                }
            }
        }
    };
    // What all archives of this input may unpack together (archives inside archives too).
    let mut unpacked_bytes: i64 = 0;
    let mut unpacked_entries: i64 = 0;
    // Depth-first in input order: an archive's files take its place.
    let mut stack: Vec<Item> = files
        .iter()
        .rev()
        .map(|f| Item {
            file: f.clone(),
            depth: 0,
            unpack: true,
        })
        .collect();
    while let Some(item) = stack.pop() {
        let mut file = item.file;
        file.path = sanitize_archive_path(&file.path);
        if file.path.is_empty() {
            file.path = "file".to_owned();
        }
        if is_junk(&file.path) {
            continue;
        }
        let kind = if item.unpack && item.depth < MAX_ARCHIVE_DEPTH {
            archive_kind(&file)
        } else {
            ArchiveKind::None
        };
        if kind == ArchiveKind::None {
            add(file, &mut out, warnings);
            continue;
        }
        let mut archive_warnings: Vec<String> = Vec::new();
        let mut budget = limits.clone();
        budget.max_total_size = (limits.max_total_size - unpacked_bytes).max(0);
        budget.max_entries = (i64::from(limits.max_entries) - unpacked_entries).max(0) as i32;
        budget.expand_nested = false; // nesting is decided here, level by level
        // (An archive on disk is read piece by piece, its large attachments staged.)
        let entries = match (kind, file.on_disk()) {
            (ArchiveKind::Zip, true) => read_zip_file(&file.file, &mut archive_warnings, &budget),
            (ArchiveKind::Zip, false) => read_zip(&file.data, &mut archive_warnings, &budget),
            (_, true) => read_tar_file(&file.file, &mut archive_warnings, &budget),
            (_, false) => read_tar(&file.data, &mut archive_warnings, &budget),
        };
        unpacked_bytes += entries.iter().map(|e| e.size()).sum::<i64>();
        unpacked_entries += entries.len() as i64;
        let damaged = entries.is_empty() && !archive_warnings.is_empty();
        warnings.extend(archive_warnings);
        if damaged {
            add(file, &mut out, warnings); // damaged: kept as a plain file
            continue;
        }
        if is_staged(&file, &limits.staging_folder) {
            let _ = std::fs::remove_file(&file.file); // unpacked: its files take its place
        }
        // Archives inside an archive are unpacked only when it holds no notes of its own (Notion's
        // multi-part export: a ZIP of ZIPs); in a vault or an export of notes they are attachments.
        let unpack_nested = !entries.iter().any(|e| is_note(&e.path));
        let folder = paths::dirname(&file.path).to_owned();
        for e in entries.into_iter().rev() {
            let mut unpacked = e;
            if !folder.is_empty() {
                unpacked.path = format!("{folder}/{}", unpacked.path);
            }
            stack.push(Item {
                file: unpacked,
                depth: item.depth + 1,
                unpack: unpack_nested,
            });
        }
    }
    out
}

/// Prepare `files` (unless [`ImportOptions::input_prepared`]), run `importer` and enforce the path
/// rules on its output (files on disk passed on as they are): paths normalised (no absolute paths,
/// no ".."), files in ignored folders dropped, daily notes for the same date merged, other
/// duplicate or existing paths renamed (" 2") with links to renamed pages rewritten, and a warning
/// for every such fix.
pub fn run_import(
    importer: &dyn Importer,
    files: &[InputFile],
    options: &ImportOptions,
) -> ImportResult {
    let mut warnings: Vec<String> = Vec::new();
    let prepared = if options.input_prepared {
        files.to_vec()
    } else {
        prepare_import_files(files, &mut warnings, &ZipReadOptions::default())
    };
    let raw = importer.run(&prepared, options);
    warnings.extend(raw.warnings);

    let mut out = ImportResult::default();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut claims = PathClaims::new(options.exists.clone());
    let mut renamed_pages: Vec<(VaultPath, VaultPath)> = Vec::new();
    for mut file in raw.files {
        let path = paths::normalize(&sanitize_archive_path(&file.path));
        if path.is_empty() {
            continue;
        }
        if paths::is_ignored(&path) {
            warnings.push(tr!(
                "IoMessages",
                "“%1” would be saved in a protected folder and was skipped.",
                path
            ));
            continue;
        }
        let key = path_key(&path);
        if file.append {
            if let Some(&at) = index.get(&key) {
                let existing = &mut out.files[at];
                existing.data = append_imported(&existing.data, &file.data);
                existing.append = true;
                continue;
            }
            index.insert(key, out.files.len());
            claims.reserve(&path); // a page with the same path gets another name
            file.path = path;
            out.files.push(file);
            continue;
        }
        let duplicate = index.contains_key(&key);
        let renamed = duplicate || claims.is_taken(&path);
        let target = claims.claim(&path); // `path` itself when it is free
        if renamed {
            warnings.push(tr!(
                "IoMessages",
                "“%1” already exists; it was saved as “%2”.",
                path,
                target
            ));
            if !duplicate && paths::is_markdown(&path) {
                renamed_pages.push((path.clone(), target.clone()));
            }
        }
        index.insert(path_key(&target), out.files.len());
        file.path = target;
        file.append = false;
        out.files.push(file);
    }
    if !renamed_pages.is_empty() {
        for file in &mut out.files {
            if !paths::is_markdown(&file.path) {
                continue;
            }
            let before = decode_text(&file.data);
            let mut content = before.clone();
            for (from, to) in &renamed_pages {
                content = rename_links(
                    &content,
                    paths::page_title(from),
                    paths::page_title(to),
                    from,
                    to,
                );
            }
            if content != before {
                file.data = content.into_bytes();
            }
        }
    }
    // Validate and deduplicate allowlisted config/metadata files separately from user content.
    let mut seen_config: std::collections::HashSet<String> = std::collections::HashSet::new();
    for mut cfg in raw.config_files {
        let norm = paths::normalize(&cfg.path);
        if !is_allowed_config_import_path(&norm) {
            warnings.push(tr!(
                "IoMessages",
                "“%1” would be saved in a protected folder and was skipped.",
                norm
            ));
            continue;
        }
        if cfg.data.len() > MAX_CONFIG_IMPORT_BYTES || !cfg.file.is_empty() {
            warnings.push(format!(
                "Skipped oversized or external config file “{norm}”."
            ));
            continue;
        }
        let key = path_key(&norm);
        if seen_config.insert(key) {
            cfg.path = norm;
            cfg.append = false;
            out.config_files.push(cfg);
        }
    }
    // The first occurrence of each warning stays, in order.
    let mut seen_warnings: std::collections::HashSet<String> = std::collections::HashSet::new();
    warnings.retain(|w| seen_warnings.insert(w.clone()));
    out.warnings = warnings;
    out
}

/// Content of an existing note with imported content appended (for [`ImportedFile::append`]): a
/// blank line between them, the imported frontmatter dropped when `existing` has content, and the
/// line endings of `existing` kept.
pub fn append_imported(existing: &[u8], imported: &[u8]) -> Vec<u8> {
    let current = decode_text(existing);
    if current.trim().is_empty() {
        return imported.to_vec();
    }
    let mut addition = decode_text(imported);
    if let Some(fm) = find_frontmatter(&addition) {
        addition = addition[fm.body_start..].to_owned();
    }
    addition = normalize_newlines(&addition);
    if addition.is_empty() {
        return existing.to_vec();
    }
    let eol = detect_eol(&current).as_str();
    // Drop the trailing blank lines only; the last line itself stays as written (a hard line break
    // "  " included).
    let mut end = current.len();
    while let Some(c) = current[..end].chars().next_back().filter(|&c| is_space(c)) {
        end -= c.len_utf8();
    }
    while end < current.len() && !current[end..].starts_with(['\n', '\r']) {
        end += current[end..].chars().next().map_or(1, char::len_utf8);
    }
    let body = &current[..end];
    if eol != "\n" {
        addition = addition.replace('\n', eol);
    }
    let mut out = Vec::new();
    if existing.starts_with(b"\xEF\xBB\xBF") {
        out.extend_from_slice(b"\xEF\xBB\xBF");
    }
    out.extend_from_slice(format!("{body}{eol}{eol}{addition}{eol}").as_bytes());
    out
}
