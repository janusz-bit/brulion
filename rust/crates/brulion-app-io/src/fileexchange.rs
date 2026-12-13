//! File gathering and URL/path helpers shared by import and export (`src/app/io/fileexchange.{h,cpp}`).
//!
//! No Qt or background threads live here (R7): [`FileGatherer`] lists and reads local files/folders
//! and [`DocumentProvider`] document trees in deterministic steps (`start` -> `step` -> `take_events`),
//! enforcing file-count, per-file, and total-byte limits and staging large archives on disk.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use brulion_dates::UiLocale;
use brulion_io::files::InputFile;
use brulion_qt::{clean_path, ends_with_ignoring_case, starts_with_ignoring_case};
use brulion_qurl::{ParsingMode, Url, from_percent_encoding};
use brulion_tr::tr;
use brulion_util::unicode::to_lower;

use crate::host::{data_size_text, local_file_url, plural};

/// Archives larger than this (16 MiB) stay on disk when a staging folder is set so `brulion-io`
/// unpacks them piece by piece instead of holding the whole archive in memory.
pub const DISK_ARCHIVE_BYTES: i64 = 16 * 1024 * 1024;
const BYTES_PER_BATCH: i64 = 32 * 1024 * 1024;
const READ_PIECE_BYTES: usize = 1 << 20;
const COPY_PIECE_BYTES: usize = 256 * 1024;
const MAX_DOC_DEPTH: usize = 64;

/// Bounds for [`FileGatherer`] (`GatherLimits`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatherLimits {
    pub max_files: usize,
    pub max_file_bytes: i64,
    pub max_total_bytes: i64,
}

impl Default for GatherLimits {
    fn default() -> Self {
        Self {
            max_files: 50_000,
            max_file_bytes: 512 * 1024 * 1024,
            max_total_bytes: 1536 * 1024 * 1024,
        }
    }
}

/// One entry of an Android / SAF-style [`DocumentProvider`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentEntry {
    pub uri: String,
    pub name: String,
    pub is_dir: bool,
    /// Size in bytes, or `-1` when unknown.
    pub size: i64,
    /// Virtual online-only document (e.g. Google Docs) that cannot be opened as a raw file.
    pub is_virtual: bool,
}

/// Abstraction over platform document providers (`content://` URIs on Android) and test doubles.
pub trait DocumentProvider {
    fn stat(&self, url: &Url) -> Result<DocumentEntry, String>;
    fn children(&self, folder: &DocumentEntry) -> Result<Vec<DocumentEntry>, String>;
    fn read(&self, file: &DocumentEntry, max_bytes: i64) -> Result<Vec<u8>, String>;
    fn copy(
        &self,
        file: &DocumentEntry,
        target: &mut dyn Write,
        max_bytes: i64,
    ) -> Result<i64, String> {
        let data = self.read(file, max_bytes)?;
        target.write_all(&data).map_err(|e| e.to_string())?;
        Ok(data.len() as i64)
    }
}

/// Default local-filesystem [`DocumentProvider`] fallback (`QtDocumentProvider`).
#[derive(Debug, Default)]
pub struct LocalDocumentProvider;

impl DocumentProvider for LocalDocumentProvider {
    fn stat(&self, url: &Url) -> Result<DocumentEntry, String> {
        let path = file_system_path_of(url);
        let meta =
            fs::metadata(&path).map_err(|_| tr!("brulion::ioviews::FileGatherer", "not found"))?;
        let is_dir = meta.is_dir();
        let name = Path::new(&path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_owned();
        Ok(DocumentEntry {
            uri: path,
            name,
            is_dir,
            size: if is_dir { -1 } else { meta.len() as i64 },
            is_virtual: false,
        })
    }

    fn children(&self, folder: &DocumentEntry) -> Result<Vec<DocumentEntry>, String> {
        let iter = fs::read_dir(&folder.uri)
            .map_err(|_| tr!("brulion::ioviews::FileGatherer", "not found"))?;
        let mut out = Vec::new();
        for entry in iter.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let is_dir = meta.is_dir();
            out.push(DocumentEntry {
                uri: path.to_string_lossy().into_owned(),
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir,
                size: if is_dir { -1 } else { meta.len() as i64 },
                is_virtual: false,
            });
        }
        Ok(out)
    }

    fn read(&self, file: &DocumentEntry, max_bytes: i64) -> Result<Vec<u8>, String> {
        read_local_file(&file.uri, max_bytes, file.size)
    }

    fn copy(
        &self,
        file: &DocumentEntry,
        target: &mut dyn Write,
        max_bytes: i64,
    ) -> Result<i64, String> {
        copy_local_file(&file.uri, target, max_bytes)
    }
}

// ---- URL & path helpers -----------------------------------------------------------------------

/// True when `url` is a platform document URI (`content://…`).
pub fn is_document_url(url: &Url) -> bool {
    url.scheme() == "content"
}

/// Convert `url` into the path or encoded URI passed to file APIs (`fileSystemPathOf`).
pub fn file_system_path_of(url: &Url) -> String {
    if url.is_local_file() {
        return clean_path(&url.to_local_file());
    }
    if url.scheme().is_empty() {
        return clean_path(&url.to_display_string());
    }
    url.to_encoded()
}

/// Interpret user text as a `Url`: keeps `content:` and `file:` URLs and wraps local paths.
pub fn url_from_user_input(path_or_url: &str) -> Url {
    let text = path_or_url.trim();
    if text.is_empty() {
        return Url::new("");
    }
    if starts_with_ignoring_case(text, "content:") || starts_with_ignoring_case(text, "file:") {
        return Url::parse(text, ParsingMode::Tolerant);
    }
    Url::parse(&local_file_url(text), ParsingMode::Tolerant)
}

fn name_in_uri(url: &Url) -> String {
    let encoded_path = url.path_fully_encoded();
    let last_seg = encoded_path.rsplit('/').next().unwrap_or("");
    let decoded = from_percent_encoding(last_seg);
    let after_colon = decoded.rsplit(':').next().unwrap_or(&decoded);
    after_colon
        .rsplit('/')
        .next()
        .unwrap_or(after_colon)
        .to_owned()
}

/// Human-readable display name of a local path or document URI (`displayNameOf`).
pub fn display_name_of(url: &Url) -> String {
    let fs_path = file_system_path_of(url);
    let mut name = fs_path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_owned();
    let local = url.is_local_file() || url.scheme().is_empty();
    if !local && (name.is_empty() || name.contains('%') || name.contains(':')) {
        name = name_in_uri(url);
    }
    if name.is_empty() {
        url.to_string_removing(true, false, false)
    } else {
        name
    }
}

/// Folders skipped while walking an import source folder (`isSkippedFolder`).
pub fn is_skipped_folder(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".hg"
            | ".svn"
            | "node_modules"
            | ".trash"
            | ".Trash"
            | ".stversions"
            | ".stfolder"
            | "__MACOSX"
            | ".brulion"
            | ".brulion-backups"
            | ".cache"
    ) || name.starts_with(".Trash-")
}

/// Write `data` atomically to a local `file:` URL (creating parent directories).
pub fn write_to_local_url(url: &Url, data: &[u8]) -> Result<(), String> {
    let path = file_system_path_of(url);
    if path.is_empty() {
        return Err(tr!("brulion::ioviews::FileGatherer", "No file was chosen."));
    }
    if let Some(parent) = Path::new(&path).parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    static NEXT_TMP: AtomicU64 = AtomicU64::new(0);
    let seq = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
    let temp = format!("{path}.{}.{seq}.tmp", std::process::id());
    let write_res = (|| -> std::io::Result<()> {
        let mut f = File::create(&temp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, path)
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(temp);
        return Err(err.to_string());
    }
    Ok(())
}

// ---- Internal local file helpers --------------------------------------------------------------

fn safe_segment(name: &str) -> String {
    let cleaned = name.replace(['/', '\\'], "_");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        String::new()
    } else {
        trimmed.to_owned()
    }
}

fn unique_relative(used: &mut HashSet<String>, relative: &str) -> String {
    let slash = relative.rfind('/');
    let dot = relative.rfind('.');
    let stem_end = match (slash, dot) {
        (Some(s), Some(d)) if d > s + 1 => d,
        (None, Some(d)) if d > 0 => d,
        _ => relative.len(),
    };
    let mut candidate = relative.to_owned();
    let mut key = to_lower(&candidate);
    let mut n = 2usize;
    while used.contains(&key) {
        candidate = format!("{} {n}{}", &relative[..stem_end], &relative[stem_end..]);
        key = to_lower(&candidate);
        n += 1;
    }
    used.insert(key);
    candidate
}

fn is_zip_archive_name(name: &str) -> bool {
    ends_with_ignoring_case(name, ".zip")
        || ends_with_ignoring_case(name, ".bear2bk")
        || ends_with_ignoring_case(name, ".textpack")
}

fn read_local_file(path: &str, max_bytes: i64, size_hint: i64) -> Result<Vec<u8>, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let cap_limit = usize::try_from(max_bytes.saturating_add(1).max(0)).unwrap_or(usize::MAX);
    let mut data = Vec::new();
    if size_hint > 0 && size_hint <= max_bytes {
        data.reserve(
            usize::try_from(size_hint)
                .unwrap_or(0)
                .min(16 * 1024 * 1024),
        );
    }
    let mut buf = vec![0u8; READ_PIECE_BYTES];
    while data.len() < cap_limit {
        let want = buf.len().min(cap_limit - data.len());
        let n = file.read(&mut buf[..want]).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
    }
    Ok(data)
}

fn copy_local_file(path: &str, target: &mut dyn Write, max_bytes: i64) -> Result<i64, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let cap_limit = max_bytes.saturating_add(1).max(0);
    let mut copied: i64 = 0;
    let mut buf = vec![0u8; COPY_PIECE_BYTES];
    while copied < cap_limit {
        let remain = usize::try_from(cap_limit - copied).unwrap_or(usize::MAX);
        let want = buf.len().min(remain);
        let n = file.read(&mut buf[..want]).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        target.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        copied += n as i64;
    }
    Ok(copied)
}

// ---- FileGatherer -----------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct PendingFile {
    fs_path: String,
    relative: String,
    size: i64,
    document: bool,
}

#[derive(Debug, Default)]
struct Listing {
    pending: Vec<PendingFile>,
    warnings: Vec<String>,
    source_name: String,
}

#[derive(Debug, Default)]
struct ReadOutcome {
    data: Option<Vec<u8>>,
    on_disk: String,
    disk_size: i64,
    error: String,
}

/// Events emitted by [`FileGatherer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GatherEvent {
    Progress {
        done: usize,
        total: usize,
    },
    Finished {
        files: Vec<InputFile>,
        warnings: Vec<String>,
        source_name: String,
        total_bytes: i64,
    },
    Cancelled,
}

/// Steppable gatherer for picked local files, folders, and Android document trees (`FileGatherer`).
pub struct FileGatherer {
    limits: GatherLimits,
    chunk: usize,
    locale: UiLocale,
    staging_folder: String,
    documents: Rc<dyn DocumentProvider>,
    running: bool,
    listed: bool,
    stopped: bool,
    urls: Vec<Url>,
    pending: Vec<PendingFile>,
    next: usize,
    files: Vec<InputFile>,
    warnings: Vec<String>,
    source_name: String,
    bytes: i64,
    events: Vec<GatherEvent>,
}

impl std::fmt::Debug for FileGatherer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileGatherer")
            .field("limits", &self.limits)
            .field("chunk", &self.chunk)
            .field("running", &self.running)
            .field("next", &self.next)
            .field("pending", &self.pending.len())
            .finish_non_exhaustive()
    }
}

impl Default for FileGatherer {
    fn default() -> Self {
        Self::new()
    }
}

impl FileGatherer {
    pub fn new() -> Self {
        Self {
            limits: GatherLimits::default(),
            chunk: 32,
            locale: UiLocale::English,
            staging_folder: String::new(),
            documents: Rc::new(LocalDocumentProvider),
            running: false,
            listed: false,
            stopped: false,
            urls: Vec::new(),
            pending: Vec::new(),
            next: 0,
            files: Vec::new(),
            warnings: Vec::new(),
            source_name: String::new(),
            bytes: 0,
            events: Vec::new(),
        }
    }

    pub fn limits(&self) -> GatherLimits {
        self.limits
    }

    pub fn set_limits(&mut self, limits: GatherLimits) {
        self.limits = limits;
    }

    pub fn set_chunk_size(&mut self, chunk: usize) {
        self.chunk = chunk.max(1);
    }

    pub fn set_locale(&mut self, locale: UiLocale) {
        self.locale = locale;
    }

    pub fn set_staging_folder(&mut self, folder: &str) {
        self.staging_folder = folder.to_owned();
    }

    pub fn set_document_provider(&mut self, provider: Option<Rc<dyn DocumentProvider>>) {
        self.documents = provider.unwrap_or_else(|| Rc::new(LocalDocumentProvider));
    }

    pub fn running(&self) -> bool {
        self.running
    }

    pub fn source_name(&self) -> &str {
        &self.source_name
    }

    pub fn take_events(&mut self) -> Vec<GatherEvent> {
        std::mem::take(&mut self.events)
    }

    /// Display name for a pick of `count` files (`single` when `count == 1`).
    pub fn source_name_for(count: usize, single: &str) -> String {
        if count == 1 {
            single.to_owned()
        } else {
            plural("brulion::ioviews::FileGatherer", "%n file(s)", count as i64)
        }
    }

    pub fn too_large_warning(name: &str, bytes: i64, locale: UiLocale) -> String {
        tr!(
            "brulion::ioviews::FileGatherer",
            "“%1” (%2) is too large and was skipped.",
            name,
            data_size_text(bytes, locale)
        )
    }

    pub fn total_limit_warning(max_total_bytes: i64, locale: UiLocale) -> String {
        tr!(
            "brulion::ioviews::FileGatherer",
            "Only the first %1 were read: the selection is too large to import at once.",
            data_size_text(max_total_bytes, locale)
        )
    }

    /// Begin gathering `urls`. Drive forward with [`Self::step`] or [`Self::run_to_completion`].
    pub fn start(&mut self, urls: Vec<Url>) {
        self.cancel();
        self.running = true;
        self.listed = false;
        self.stopped = false;
        self.pending.clear();
        self.next = 0;
        self.files.clear();
        self.warnings.clear();
        self.bytes = 0;

        let single = if urls.len() == 1 {
            if is_document_url(&urls[0]) {
                name_in_uri(&urls[0])
            } else {
                display_name_of(&urls[0])
            }
        } else {
            String::new()
        };
        self.source_name = Self::source_name_for(urls.len(), &single);
        self.urls = urls;
        self.events
            .push(GatherEvent::Progress { done: 0, total: 0 });
    }

    /// Advance one step (listing on the first step, then one chunk of files per call).
    /// Returns `true` while work remains.
    pub fn step(&mut self) -> bool {
        if !self.running {
            return false;
        }
        if !self.listed {
            let urls = std::mem::take(&mut self.urls);
            let listing = Self::list(&urls, self.limits, self.documents.as_ref());
            self.pending = listing.pending;
            self.warnings = listing.warnings;
            if !listing.source_name.is_empty() {
                self.source_name = listing.source_name;
            }
            self.listed = true;
            self.events.push(GatherEvent::Progress {
                done: 0,
                total: self.pending.len(),
            });
            return self.running;
        }

        let mut batch_bytes: i64 = 0;
        let mut planned: usize = 0;
        let mut batch: Vec<PendingFile> = Vec::new();
        while self.next < self.pending.len()
            && planned < self.chunk
            && batch_bytes < BYTES_PER_BATCH
            && !self.stopped
        {
            let p = self.pending[self.next].clone();
            self.next += 1;
            planned += 1;
            if p.size > self.limits.max_file_bytes {
                self.warnings
                    .push(Self::too_large_warning(&p.relative, p.size, self.locale));
                continue;
            }
            let known = p.size.max(0);
            if self.bytes + batch_bytes + known > self.limits.max_total_bytes {
                self.stop_for_total();
                break;
            }
            batch.push(p);
            batch_bytes += known;
        }

        let reads = Self::read_batch(
            &batch,
            self.limits.max_file_bytes,
            self.documents.as_ref(),
            &self.staging_folder,
        );
        self.merge_batch(&batch, reads);
        self.running
    }

    /// Run all remaining steps to completion and return all emitted events.
    pub fn run_to_completion(&mut self) -> Vec<GatherEvent> {
        while self.step() {}
        self.take_events()
    }

    pub fn cancel(&mut self) {
        if !self.running {
            return;
        }
        self.running = false;
        self.listed = false;
        self.urls.clear();
        self.pending.clear();
        self.files.clear();
        self.events.push(GatherEvent::Cancelled);
    }

    fn stop_for_total(&mut self) {
        if !self.stopped {
            self.warnings.push(Self::total_limit_warning(
                self.limits.max_total_bytes,
                self.locale,
            ));
        }
        self.stopped = true;
    }

    fn merge_batch(&mut self, batch: &[PendingFile], reads: Vec<ReadOutcome>) {
        for (p, r) in batch.iter().zip(reads) {
            if !r.on_disk.is_empty() {
                if r.disk_size > self.limits.max_file_bytes {
                    self.warnings.push(Self::too_large_warning(
                        &p.relative,
                        r.disk_size,
                        self.locale,
                    ));
                    continue;
                }
                if self.bytes + r.disk_size > self.limits.max_total_bytes {
                    self.stop_for_total();
                    break;
                }
                self.bytes += r.disk_size;
                self.files.push(InputFile::on_disk_file(
                    &p.relative,
                    &r.on_disk,
                    r.disk_size,
                ));
                continue;
            }
            let Some(data) = r.data else {
                self.warnings.push(tr!(
                    "brulion::ioviews::FileGatherer",
                    "“%1” could not be read: %2",
                    p.relative,
                    r.error
                ));
                continue;
            };
            let size = data.len() as i64;
            if size > self.limits.max_file_bytes {
                self.warnings
                    .push(Self::too_large_warning(&p.relative, size, self.locale));
                continue;
            }
            if self.bytes + size > self.limits.max_total_bytes {
                self.stop_for_total();
                break;
            }
            self.bytes += size;
            self.files.push(InputFile::new(&p.relative, data));
        }

        self.events.push(GatherEvent::Progress {
            done: self.next,
            total: self.pending.len(),
        });
        if !self.running {
            return;
        }
        if self.next < self.pending.len() && !self.stopped {
            return;
        }
        self.running = false;
        let files = std::mem::take(&mut self.files);
        let warnings = std::mem::take(&mut self.warnings);
        let source_name = self.source_name.clone();
        let total_bytes = self.bytes;
        self.pending.clear();
        self.events.push(GatherEvent::Finished {
            files,
            warnings,
            source_name,
            total_bytes,
        });
    }

    fn list(urls: &[Url], limits: GatherLimits, documents: &dyn DocumentProvider) -> Listing {
        let mut out = Listing::default();
        for url in urls {
            if is_document_url(url) {
                Self::collect_document(url, limits, documents, &mut out);
            } else {
                Self::collect_local(url, limits, &mut out);
            }
        }
        let mut used: HashSet<String> = HashSet::new();
        for p in &mut out.pending {
            p.relative = unique_relative(&mut used, &p.relative);
        }
        if urls.len() == 1 && is_document_url(&urls[0]) && !out.pending.is_empty() {
            let first = &out.pending[0].relative;
            out.source_name = if out.pending.len() == 1 {
                first.clone()
            } else {
                first.split('/').next().unwrap_or(first).to_owned()
            };
        }
        out
    }

    fn collect_local(url: &Url, limits: GatherLimits, out: &mut Listing) {
        let root = file_system_path_of(url);
        let Ok(root_meta) = fs::metadata(&root) else {
            out.warnings.push(tr!(
                "brulion::ioviews::FileGatherer",
                "“%1” could not be found.",
                display_name_of(url)
            ));
            return;
        };
        if !root_meta.is_dir() {
            out.pending.push(PendingFile {
                fs_path: root,
                relative: display_name_of(url),
                size: root_meta.len() as i64,
                document: false,
            });
            return;
        }

        let canonical_root = fs::canonicalize(&root).ok();
        let mut stack: Vec<(String, String)> = vec![(root, display_name_of(url))];
        while let Some((dir_path, dir_rel)) = stack.pop() {
            let Ok(iter) = fs::read_dir(dir_path) else {
                continue;
            };
            let mut entries: Vec<_> = iter.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                let name = entry.file_name().to_string_lossy().into_owned();
                let relative = format!("{dir_rel}/{name}");
                let entry_path = entry.path();
                let Ok(symlink_meta) = fs::symlink_metadata(&entry_path) else {
                    continue;
                };
                let is_symlink = symlink_meta.file_type().is_symlink();
                let Ok(meta) = fs::metadata(&entry_path) else {
                    // Broken symlink: skip like a non-file, or report outside if symlink.
                    if is_symlink {
                        out.warnings.push(tr!(
                            "brulion::ioviews::FileGatherer",
                            "“%1” is a link to a file outside the chosen folder and was skipped.",
                            relative
                        ));
                    }
                    continue;
                };
                if meta.is_dir() {
                    if !is_symlink && !is_skipped_folder(&name) {
                        stack.push((entry_path.to_string_lossy().into_owned(), relative));
                    }
                    continue;
                }
                if !meta.is_file() {
                    continue;
                }
                if is_symlink {
                    let inside = canonical_root.as_ref().is_some_and(|root_canon| {
                        fs::canonicalize(&entry_path)
                            .is_ok_and(|target| target.starts_with(root_canon))
                    });
                    if !inside {
                        out.warnings.push(tr!(
                            "brulion::ioviews::FileGatherer",
                            "“%1” is a link to a file outside the chosen folder and was skipped.",
                            relative
                        ));
                        continue;
                    }
                }
                if out.pending.len() >= limits.max_files {
                    out.warnings.push(plural(
                        "brulion::ioviews::FileGatherer",
                        "The folder has more than %n file(s); only the first ones were read.",
                        limits.max_files as i64,
                    ));
                    return;
                }
                out.pending.push(PendingFile {
                    fs_path: entry_path.to_string_lossy().into_owned(),
                    relative,
                    size: meta.len() as i64,
                    document: false,
                });
            }
        }
    }

    fn collect_document(
        url: &Url,
        limits: GatherLimits,
        documents: &dyn DocumentProvider,
        out: &mut Listing,
    ) {
        let root = match documents.stat(url) {
            Ok(entry) => entry,
            Err(error) => {
                out.warnings.push(tr!(
                    "brulion::ioviews::FileGatherer",
                    "“%1” could not be opened: %2",
                    display_name_of(url),
                    error
                ));
                return;
            }
        };
        let mut root_name = safe_segment(&root.name);
        if root_name.is_empty() {
            root_name = safe_segment(&display_name_of(url));
        }
        if root_name.is_empty() {
            root_name = tr!("brulion::ioviews::FileGatherer", "Picked folder");
        }
        if !root.is_dir {
            if root.is_virtual {
                out.warnings.push(tr!(
                    "brulion::ioviews::FileGatherer",
                    "“%1” exists only online (like a Google Docs file) and was skipped: export it as a file first.",
                    root_name
                ));
            } else {
                out.pending.push(PendingFile {
                    fs_path: root.uri,
                    relative: root_name,
                    size: root.size,
                    document: true,
                });
            }
            return;
        }

        let mut seen: HashSet<String> = HashSet::from([root.uri.clone()]);
        let mut stack: Vec<(DocumentEntry, String, usize)> = vec![(root, root_name, 0)];
        while let Some((dir_entry, dir_rel, depth)) = stack.pop() {
            let mut entries = match documents.children(&dir_entry) {
                Ok(list) => list,
                Err(error) => {
                    out.warnings.push(tr!(
                        "brulion::ioviews::FileGatherer",
                        "The folder “%1” could not be read: %2",
                        dir_rel,
                        error
                    ));
                    continue;
                }
            };
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            for entry in entries {
                let name = safe_segment(&entry.name);
                if name.is_empty() {
                    continue;
                }
                let relative = format!("{dir_rel}/{name}");
                if entry.is_dir {
                    if !is_skipped_folder(&name)
                        && depth < MAX_DOC_DEPTH
                        && seen.insert(entry.uri.clone())
                    {
                        stack.push((entry, relative, depth + 1));
                    }
                    continue;
                }
                if entry.is_virtual {
                    out.warnings.push(tr!(
                        "brulion::ioviews::FileGatherer",
                        "“%1” exists only online (like a Google Docs file) and was skipped: export it as a file first.",
                        relative
                    ));
                    continue;
                }
                if out.pending.len() >= limits.max_files {
                    out.warnings.push(plural(
                        "brulion::ioviews::FileGatherer",
                        "The folder has more than %n file(s); only the first ones were read.",
                        limits.max_files as i64,
                    ));
                    return;
                }
                out.pending.push(PendingFile {
                    fs_path: entry.uri,
                    relative,
                    size: entry.size,
                    document: true,
                });
            }
        }
    }

    fn read_batch(
        batch: &[PendingFile],
        max_file_bytes: i64,
        documents: &dyn DocumentProvider,
        staging_folder: &str,
    ) -> Vec<ReadOutcome> {
        static NEXT_STAGED: AtomicU64 = AtomicU64::new(0);
        let mut out = Vec::with_capacity(batch.len());
        for p in batch {
            let mut outcome = ReadOutcome::default();
            if !staging_folder.is_empty()
                && p.size > DISK_ARCHIVE_BYTES
                && p.size <= max_file_bytes
                && is_zip_archive_name(&p.relative)
            {
                if !p.document {
                    if let Ok(meta) = fs::metadata(&p.fs_path)
                        && File::open(&p.fs_path).is_ok()
                    {
                        let abs = fs::canonicalize(&p.fs_path)
                            .unwrap_or_else(|_| Path::new(&p.fs_path).to_path_buf());
                        outcome.on_disk = abs.to_string_lossy().into_owned();
                        outcome.disk_size = meta.len() as i64;
                        out.push(outcome);
                        continue;
                    }
                } else {
                    let seq = NEXT_STAGED.fetch_add(1, Ordering::Relaxed);
                    let dest = format!("{staging_folder}/picked-{}-{seq}", std::process::id());
                    let entry = DocumentEntry {
                        uri: p.fs_path.clone(),
                        name: p.relative.rsplit('/').next().unwrap_or("").to_owned(),
                        is_dir: false,
                        size: p.size,
                        is_virtual: false,
                    };
                    if let Ok(mut f) = File::create(&dest)
                        && let Ok(copied) = documents.copy(&entry, &mut f, max_file_bytes)
                        && f.flush().is_ok()
                    {
                        outcome.on_disk = dest;
                        outcome.disk_size = copied;
                        out.push(outcome);
                        continue;
                    }
                    let _ = fs::remove_file(dest);
                }
            }

            let read_res = if p.document {
                let entry = DocumentEntry {
                    uri: p.fs_path.clone(),
                    name: p.relative.rsplit('/').next().unwrap_or("").to_owned(),
                    is_dir: false,
                    size: p.size,
                    is_virtual: false,
                };
                documents.read(&entry, max_file_bytes)
            } else {
                read_local_file(&p.fs_path, max_file_bytes, p.size)
            };
            match read_res {
                Ok(data) => outcome.data = Some(data),
                Err(error) => outcome.error = error,
            }
            out.push(outcome);
        }
        out
    }
}
