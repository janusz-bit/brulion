//! The text of the notebook's attachments in the whole-notebook search (`search.query`): PDFs,
//! documents (DOCX, PPTX, ODT, EPUB, XLSX, ODS, ODP, RTF, DOC, PPT) and, by their names, pictures.
//!
//! The indexing itself is `brulion_app_attachments::AttachmentIndexer` with its worker — the
//! record of each file by its content's hash, the notebook's manifest, the full-text index with
//! one document per page — and `brulion_attachments` reads the documents. This module is their
//! host over the shell's [`VaultFs`]: it lends the notebook's files, reads a PDF's text
//! ([`crate::pdf_text`]) and keeps the cache.
//!
//! # When the files are read
//!
//! The shell starts no thread and owns no timer (R7), so the reading is driven by the searches:
//! each `search.query` that looks at attachments first compares the notebook's files with what
//! is indexed ([`AttachmentTextSearch::sync`]) and then reads new and changed files for a short
//! while ([`AttachmentTextSearch::step`]). What is left is the result's `attachmentsPending`:
//! the interface asks again until it is gone. A file already read costs nothing: the manifest
//! names its record by size and modification time.
//!
//! # Where the cache lives
//!
//! * A host with a data folder of its own ([`crate::DeviceStateConfig`]: the Tauri app):
//!   `<device state>/attachments/` — `<sha256>.bat` records and `notebooks/<id>.manifest` —
//!   beside the notebook's index cache, never among the notes and never synced.
//! * A host without one (the browser build, whose notebook is in memory; tests): in memory only.
//!   Nothing is written into the notebook; the texts are read again after a restart.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use brulion_app_attachments::{
    AttachmentHost, AttachmentIndexer, CacheFileInfo, OcrImage, PdfDocument, PdfOpenResult,
    PixelSize, StepOutcome, is_searchable_attachment,
};
use brulion_attachments::{Hit, Kind, Scopes, manifest_file_name};
use brulion_host::Clock;
use brulion_qt::dir_file_path;
use brulion_qt::geom::Size;
use brulion_util::paths;
use brulion_vault::util::save_atomically;
use brulion_vault::{ChangeSource, ChangeType, FileStat, Vault, VaultChange, VaultFs};

use crate::pdf_text::{PdfText, PdfTextStatus, extract_pdf_text};
use crate::protocol::{SearchAttachment, SearchAttachmentFormat, SearchResult, SearchResultKind};

/// The folder of the cache inside a notebook's device state folder.
pub(crate) const ATTACHMENT_CACHE_FOLDER: &str = "attachments";
/// The cache's name when it is kept in memory (never a path of the file system).
const MEMORY_CACHE_DIR: &str = "memory:attachments";
/// A larger attachment is found by its name only (as a document over
/// `DocumentLimits::max_file_bytes` is): its bytes are never taken into memory.
const MAX_ATTACHMENT_BYTES: u64 = 256 << 20;
/// What the indexer is given in place of the bytes of a file over [`MAX_ATTACHMENT_BYTES`]: it
/// is hashed as any content and read as a PDF that is none, so the file gets the record
/// "unreadable" and is found by its name (a file the indexer gets no bytes of is left out
/// altogether).
const TOO_LARGE_CONTENT: &[u8] = b"brulion: an attachment too large to read";
/// The largest file of the cache read back (a record's own bound).
const MAX_CACHE_FILE_BYTES: u64 = brulion_attachments::MAX_RECORD_BYTES;
/// How long one `search.query` reads attachments not indexed yet before it answers.
pub(crate) const SEARCH_INDEX_BUDGET_MS: u64 = 200;

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A file of the notebook the indexer may read.
struct KnownFile {
    stat: FileStat,
    absolute: String,
}

/// The PDF being read: the worker opens it once for its page count and again for every lease
/// of pages, so its text is kept until the worker lets the file go.
struct OpenPdf {
    file: String,
    version: String,
    text: Arc<PdfText>,
}

/// What the indexer asks of the shell.
struct ShellAttachmentHost {
    fs: Arc<dyn VaultFs>,
    clock: Arc<dyn Clock>,
    root: String,
    /// [`MAX_ATTACHMENT_BYTES`] (less in tests).
    max_file_bytes: u64,
    /// The notebook's searchable attachments by vault path, as of the last
    /// [`AttachmentTextSearch::sync`].
    files: Mutex<HashMap<String, KnownFile>>,
    /// The cache's files when it is kept in memory; `None`: on the file system.
    memory: Option<Mutex<HashMap<String, Vec<u8>>>>,
    pdf: Mutex<Option<OpenPdf>>,
}

/// A PDF's text as the worker reads it page by page.
struct PdfPages(Arc<PdfText>);

impl PdfDocument for PdfPages {
    fn page_count(&self) -> i32 {
        i32::try_from(self.0.pages.len()).unwrap_or(i32::MAX)
    }

    fn page_text(&self, page: usize) -> String {
        page.checked_sub(1)
            .and_then(|i| self.0.pages.get(i))
            .cloned()
            .unwrap_or_default()
    }

    fn page_size(&self, _page: usize) -> Size {
        // Only OCR asks (none here): A4 in points.
        Size::new(595.0, 842.0)
    }

    fn render_page(&self, _page: usize, _pixels: PixelSize) -> Option<OcrImage> {
        None
    }
}

impl AttachmentHost for ShellAttachmentHost {
    fn monotonic_ms(&self) -> u64 {
        self.clock.monotonic_ms()
    }

    fn pdf_text_available(&self) -> bool {
        true
    }

    fn vault_files(&self) -> Vec<FileStat> {
        let mut files: Vec<FileStat> = locked(&self.files)
            .values()
            .map(|f| f.stat.clone())
            .collect();
        files.sort_by(|a, b| a.path.cmp(&b.path));
        files
    }

    fn vault_stat(&self, path: &str) -> Option<FileStat> {
        locked(&self.files).get(path).map(|f| f.stat.clone())
    }

    fn vault_reaches(&self, path: &str) -> bool {
        locked(&self.files).contains_key(path)
    }

    fn vault_absolute_path(&self, path: &str) -> String {
        match locked(&self.files).get(path) {
            Some(file) => file.absolute.clone(),
            None => dir_file_path(&self.root, path),
        }
    }

    fn is_symlink(&self, absolute_file: &str) -> bool {
        self.fs
            .metadata(absolute_file)
            .is_some_and(|meta| meta.is_symlink)
    }

    fn file_size(&self, absolute_file: &str) -> Option<i64> {
        self.fs
            .metadata(absolute_file)?
            .target
            .map(|target| target.size)
    }

    fn read_file_bytes(&self, absolute_file: &str) -> Option<Vec<u8>> {
        match self.fs.read(absolute_file, self.max_file_bytes) {
            Ok(Some(bytes)) => Some(bytes),
            // It holds more than the limit.
            Ok(None) => Some(TOO_LARGE_CONTENT.to_vec()),
            Err(_) => None,
        }
    }

    fn read_cache_file(&self, path: &str) -> Option<Vec<u8>> {
        match &self.memory {
            Some(files) => locked(files).get(path).cloned(),
            None => self.fs.read(path, MAX_CACHE_FILE_BYTES).ok().flatten(),
        }
    }

    fn write_cache_file(&self, path: &str, bytes: &[u8]) -> bool {
        match &self.memory {
            Some(files) => {
                locked(files).insert(path.to_owned(), bytes.to_vec());
                true
            }
            None => {
                self.fs.create_dir_all(paths::dirname(path))
                    && save_atomically(self.fs.as_ref(), path, bytes).is_ok()
            }
        }
    }

    fn remove_cache_file(&self, path: &str) -> bool {
        match &self.memory {
            Some(files) => locked(files).remove(path).is_some(),
            None => self.fs.remove_file(path),
        }
    }

    fn list_cache_files(&self, dir: &str, suffix: &str) -> Vec<CacheFileInfo> {
        let mut out: Vec<CacheFileInfo> = match &self.memory {
            Some(files) => {
                let prefix = format!("{}/", dir.trim_end_matches('/'));
                locked(files)
                    .iter()
                    .filter_map(|(path, bytes)| {
                        let name = path.strip_prefix(&prefix)?;
                        (!name.contains('/') && name.ends_with(suffix)).then(|| CacheFileInfo {
                            name: name.to_owned(),
                            size: i64::try_from(bytes.len()).unwrap_or(i64::MAX),
                            modified_ms: 0,
                        })
                    })
                    .collect()
            }
            None => self
                .fs
                .read_dir(dir)
                .unwrap_or_default()
                .into_iter()
                .filter(|name| name.ends_with(suffix))
                .filter_map(|name| {
                    let target = self.fs.metadata(&dir_file_path(dir, &name))?.target?;
                    Some(CacheFileInfo {
                        name,
                        size: target.size,
                        modified_ms: target.mtime_ms,
                    })
                })
                .collect(),
        };
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    fn open_pdf(&self, absolute_file: &str, version: &str) -> PdfOpenResult {
        let mut open = locked(&self.pdf);
        let text = match open.as_ref() {
            Some(pdf) if pdf.file == absolute_file && pdf.version == version => {
                Arc::clone(&pdf.text)
            }
            _ => {
                let Some(bytes) = self.read_file_bytes(absolute_file) else {
                    return PdfOpenResult::Unreadable;
                };
                let text = Arc::new(extract_pdf_text(&bytes));
                *open = Some(OpenPdf {
                    file: absolute_file.to_owned(),
                    version: version.to_owned(),
                    text: Arc::clone(&text),
                });
                text
            }
        };
        match text.status {
            PdfTextStatus::Ok => PdfOpenResult::Open(Box::new(PdfPages(text))),
            PdfTextStatus::Locked => PdfOpenResult::Locked,
            PdfTextStatus::Unreadable => PdfOpenResult::Unreadable,
        }
    }

    fn forget_pdf(&self, absolute_file: &str) {
        let mut open = locked(&self.pdf);
        if open.as_ref().is_some_and(|pdf| pdf.file == absolute_file) {
            *open = None;
        }
    }
}

/// The attachments' full-text index of the open notebook.
pub(crate) struct AttachmentTextSearch {
    host: Arc<ShellAttachmentHost>,
    indexer: AttachmentIndexer,
    /// What the indexer was told of: vault path → size and modification time.
    known: HashMap<String, (i64, i64)>,
    started: bool,
}

impl AttachmentTextSearch {
    /// The index of `vault`'s attachments with its cache in `cache_dir` (a folder outside the
    /// notebook), or in memory when there is none. Nothing is read before the first
    /// [`Self::sync`].
    pub(crate) fn new(
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        vault: &Vault,
        cache_dir: Option<String>,
    ) -> Self {
        let in_memory = cache_dir.is_none();
        let cache_dir = cache_dir.unwrap_or_else(|| MEMORY_CACHE_DIR.to_owned());
        let host = Arc::new(ShellAttachmentHost {
            fs,
            clock,
            root: vault.root_path().to_owned(),
            max_file_bytes: MAX_ATTACHMENT_BYTES,
            files: Mutex::new(HashMap::new()),
            memory: in_memory.then(|| Mutex::new(HashMap::new())),
            pdf: Mutex::new(None),
        });
        let mut indexer = AttachmentIndexer::new(Arc::clone(&host) as Arc<dyn AttachmentHost>);
        let manifest = dir_file_path(&cache_dir, &manifest_file_name(vault.id()));
        indexer.attach(cache_dir, manifest);
        Self {
            host,
            indexer,
            known: HashMap::new(),
            started: false,
        }
    }

    /// Tells the indexer what changed among the notebook's attachments since the last call (all
    /// of them the first time): new and changed files are queued for reading, deleted ones
    /// leave the index.
    pub(crate) fn sync(&mut self, vault: &Vault) {
        let mut now: HashMap<String, KnownFile> = HashMap::new();
        for stat in vault.files() {
            if stat.is_dir || !is_searchable_attachment(&stat.path) {
                continue;
            }
            let absolute = vault.absolute_path(&stat.path);
            now.insert(stat.path.clone(), KnownFile { stat, absolute });
        }
        let mut changes: Vec<VaultChange> = Vec::new();
        for (path, file) in &now {
            let kind = match self.known.get(path) {
                Some(&(size, mtime)) if size == file.stat.size && mtime == file.stat.mtime => {
                    continue;
                }
                Some(_) => ChangeType::Modified,
                None => ChangeType::Created,
            };
            changes.push(VaultChange::new(kind, path.clone(), ChangeSource::System));
        }
        for path in self.known.keys() {
            if !now.contains_key(path) {
                changes.push(VaultChange::new(
                    ChangeType::Deleted,
                    path.clone(),
                    ChangeSource::System,
                ));
            }
        }
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        self.known = now
            .iter()
            .map(|(path, file)| (path.clone(), (file.stat.size, file.stat.mtime)))
            .collect();
        *locked(&self.host.files) = now;
        if !self.started {
            // The first time: every file, the ones the manifest knows straight from the cache.
            self.started = true;
            self.indexer.start(0);
            self.indexer.fire_start_timer();
        } else if !changes.is_empty() {
            self.indexer.on_vault_changed(&changes);
        }
        self.settle();
    }

    /// Reads queued files for about `budget_ms` (at least one); returns how many are left.
    pub(crate) fn step(&mut self, budget_ms: u64) -> usize {
        let clock = Arc::clone(&self.host.clock);
        let deadline = clock.monotonic_ms().saturating_add(budget_ms);
        loop {
            if self.indexer.step_worker() != StepOutcome::Progressed
                || clock.monotonic_ms() >= deadline
            {
                break;
            }
        }
        self.settle();
        self.pending()
    }

    /// Files queued and not read yet.
    pub(crate) fn pending(&self) -> usize {
        self.indexer
            .worker()
            .map_or(0, brulion_app_attachments::AttachmentWorker::text_queue_len)
    }

    /// The indexer's timers are the host's to fire: there is none here, so what they wait for
    /// happens now — the manifest is saved, the coalesced "content changed" is let go.
    fn settle(&mut self) {
        if self.indexer.manifest_timer_active() {
            self.indexer.fire_manifest_timer();
        }
        if self.indexer.content_timer_active() {
            self.indexer.fire_content_timer();
        }
        self.indexer.take_events();
    }

    /// The best `limit` files for `query` among the kinds `scopes` lets through.
    pub(crate) fn search(&self, query: &str, limit: usize, scopes: Scopes) -> Vec<Hit> {
        self.indexer.search(query, limit, scopes)
    }
}

fn format_of(kind: Kind) -> SearchAttachmentFormat {
    match kind {
        Kind::Pdf => SearchAttachmentFormat::Pdf,
        Kind::Picture => SearchAttachmentFormat::Picture,
        Kind::Docx => SearchAttachmentFormat::Docx,
        Kind::Pptx => SearchAttachmentFormat::Pptx,
        Kind::Odt => SearchAttachmentFormat::Odt,
        Kind::Epub => SearchAttachmentFormat::Epub,
        Kind::Xlsx => SearchAttachmentFormat::Xlsx,
        Kind::Ods => SearchAttachmentFormat::Ods,
        Kind::Odp => SearchAttachmentFormat::Odp,
        Kind::Rtf => SearchAttachmentFormat::Rtf,
        Kind::Doc => SearchAttachmentFormat::Doc,
        Kind::Ppt => SearchAttachmentFormat::Ppt,
    }
}

/// A file found as a result of `search.query`: `folder_name` is the folder's name as the
/// notes' results give theirs, `matched_terms` the words of the query.
pub(crate) fn attachment_result(
    hit: Hit,
    folder_name: String,
    matched_terms: Vec<String>,
) -> SearchResult {
    let name = paths::basename(&hit.path).to_owned();
    let snippet = if hit.excerpt.trim().is_empty() {
        name.clone()
    } else {
        hit.excerpt
    };
    SearchResult {
        id: format!("sr-attachment-{}", hit.path),
        page_id: hit.path.clone(),
        page_title: name,
        folder_name,
        kind: SearchResultKind::Attachment,
        snippet,
        matched_terms,
        tags: Vec::new(),
        extra_matches: hit.matched_pages.saturating_sub(1),
        line: None,
        attachment: Some(SearchAttachment {
            path: hit.path,
            format: format_of(hit.kind),
            page: (!hit.name_only).then_some(hit.page),
            page_count: usize::try_from(hit.page_count).ok().filter(|&n| n > 0),
        }),
    }
}

#[cfg(test)]
mod tests {
    use brulion_host::testing::FixedClock;
    use brulion_vault::MemFs;

    use super::*;

    const WYKLAD: &[u8] = include_bytes!("../../../../tests/data/pdf/wyklad.pdf");

    fn host(fs: Arc<MemFs>, memory: bool) -> ShellAttachmentHost {
        ShellAttachmentHost {
            fs,
            clock: Arc::new(FixedClock::new(
                jiff::civil::date(2026, 12, 15).at(12, 0, 0, 0),
                0,
            )),
            root: "/n".to_owned(),
            max_file_bytes: MAX_ATTACHMENT_BYTES,
            files: Mutex::new(HashMap::new()),
            memory: memory.then(|| Mutex::new(HashMap::new())),
            pdf: Mutex::new(None),
        }
    }

    #[test]
    fn the_cache_in_memory_and_on_the_file_system_answer_alike() {
        for memory in [true, false] {
            let fs = Arc::new(MemFs::new());
            let host = host(Arc::clone(&fs), memory);
            let dir = if memory {
                MEMORY_CACHE_DIR
            } else {
                "/cache/attachments"
            };
            let record = dir_file_path(dir, "ab.bat");
            let manifest = dir_file_path(dir, "notebooks/n.manifest");
            assert_eq!(host.read_cache_file(&record), None);
            assert!(host.list_cache_files(dir, ".bat").is_empty());
            assert!(host.write_cache_file(&record, b"record"));
            assert!(host.write_cache_file(&manifest, b"manifest"));
            assert!(host.write_cache_file(&record, b"record 2"));
            assert_eq!(
                host.read_cache_file(&record).as_deref(),
                Some(&b"record 2"[..])
            );
            let records = host.list_cache_files(dir, ".bat");
            assert_eq!(records.len(), 1, "memory: {memory}");
            assert_eq!((records[0].name.as_str(), records[0].size), ("ab.bat", 8));
            let manifests = host.list_cache_files(&dir_file_path(dir, "notebooks"), ".manifest");
            assert_eq!(manifests.len(), 1);
            assert_eq!(manifests[0].name, "n.manifest");
            assert!(host.remove_cache_file(&record));
            assert!(!host.remove_cache_file(&record));
            assert_eq!(host.read_cache_file(&record), None);
            // In memory nothing reaches the file system.
            assert_eq!(fs.metadata("/cache").is_some(), !memory);
        }
    }

    #[test]
    fn a_pdf_is_read_once_for_all_its_leases_and_let_go() {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/n");
        fs.write_file("/n/w.pdf", WYKLAD, None);
        fs.write_file("/n/not.pdf", b"not a pdf", None);
        let host = host(Arc::clone(&fs), true);
        let PdfOpenResult::Open(first) = host.open_pdf("/n/w.pdf", "1-1") else {
            panic!("the lecture opens");
        };
        assert_eq!(first.page_count(), 3);
        assert_eq!(first.page_text(3), "Strona trzecia: żółw");
        assert_eq!(first.page_text(0), "");
        assert_eq!(first.page_text(4), "");
        // The same version: the text read before, though the file is gone meanwhile.
        fs.remove_file("/n/w.pdf");
        assert!(matches!(
            host.open_pdf("/n/w.pdf", "1-1"),
            PdfOpenResult::Open(_)
        ));
        // Another version, or after the worker let it go: read again.
        assert!(matches!(
            host.open_pdf("/n/w.pdf", "2-2"),
            PdfOpenResult::Unreadable
        ));
        assert!(matches!(
            host.open_pdf("/n/not.pdf", "1-1"),
            PdfOpenResult::Unreadable
        ));
        host.forget_pdf("/n/not.pdf");
        assert!(locked(&host.pdf).is_none());
    }

    #[test]
    fn a_file_over_the_limit_is_never_read_and_counts_as_unreadable() {
        let fs = Arc::new(MemFs::new());
        fs.mkdir_p("/n");
        fs.write_file("/n/w.pdf", WYKLAD, None);
        let mut host = host(Arc::clone(&fs), true);
        host.max_file_bytes = WYKLAD.len() as u64 - 1;
        // The indexer hashes this in place of the file's bytes and gives the file a record …
        assert_eq!(
            host.read_file_bytes("/n/w.pdf").as_deref(),
            Some(TOO_LARGE_CONTENT)
        );
        // … which says "unreadable": the file is then found by its name.
        assert!(matches!(
            host.open_pdf("/n/w.pdf", "1-1"),
            PdfOpenResult::Unreadable
        ));
        // A file that is not there gives nothing (and is left out).
        assert_eq!(host.read_file_bytes("/n/gone.pdf"), None);
        host.max_file_bytes = WYKLAD.len() as u64;
        assert_eq!(host.read_file_bytes("/n/w.pdf").as_deref(), Some(WYKLAD));
    }
}
