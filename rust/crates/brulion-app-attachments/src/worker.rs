//! Background attachment extraction and OCR worker (`IndexerWorker` in
//! `src/app/attachments/attachmentindexer.cpp`), expressed as a thread-free, steppable state
//! machine (docs/RUST.md R7).
//!
//! A multi-threaded host (Qt or Tauri v2) drives [`AttachmentWorker::step`] on a low-priority
//! worker thread and forwards the emitted [`WorkerMessage`]s to
//! [`crate::AttachmentIndexer::apply_worker_message`] on the main thread. Single-threaded hosts
//! and tests drive it directly via [`crate::AttachmentIndexer::step_worker`] or
//! [`crate::AttachmentIndexer::run_until_idle`].

use std::collections::{HashSet, VecDeque};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use brulion_attachments::{
    AttachmentSearch, DocumentLimits, Kind, MAX_PAGE_TEXT, MAX_PAGES, ManifestEntry, Page,
    PageSource, Prepared, Record, decode_manifest, decode_record, document_format_of_kind,
    document_record, encode_record, hash_file, is_document_kind, record_file_name,
};
use brulion_qt::dir_file_path;

use crate::cache::{notebooks_dir, record_path, select_records_to_prune};
use crate::events::{
    FileJob, IndexerState, OcrJob, ProgressSnapshot, StepOutcome, WorkerMessage, WorkerSettings,
};
use crate::helpers::{
    EXTRACTOR_VERSION, ImageTransformation, MAX_PICTURE_BYTES, MIN_TEXT_LAYER_LETTERS, PixelSize,
    document_page_from_ocr, file_version, image_suffix, kind_of_file, letters_in, ocr_page_pixels,
    page_from_ocr, pages_for_ocr, pictures_on, upgraded_record, with_own_words,
};
use crate::host::{AttachmentHost, OcrEngine, OcrImage, OcrResult, PdfOpenResult};
use crate::indexer::SharedState;

/// Pages of one file posted to the main thread per turn (`PagesPerPost`).
pub const PAGES_PER_POST: usize = 24;

/// Maximum PDF pages read per reader lease (`PagesPerLease`).
pub const PAGES_PER_LEASE: usize = 16;

/// OCR'd pages accumulated before writing the updated record to disk (`OcrPagesPerSave`).
pub const OCR_PAGES_PER_SAVE: usize = 8;

/// Minimum interval between non-forced progress updates in milliseconds.
pub const PROGRESS_THROTTLE_MS: u64 = 250;

struct PdfForgetGuard<'a> {
    host: &'a dyn AttachmentHost,
    file: &'a str,
}

impl Drop for PdfForgetGuard<'_> {
    fn drop(&mut self) {
        self.host.forget_pdf(self.file);
    }
}

#[derive(Debug)]
struct ActiveOcr {
    job: OcrJob,
    index: usize,
    record: Record,
    languages: String,
    unsaved: usize,
}

/// One step of recognizing an OCR page (`IndexerWorker::OcrStep`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OcrStep {
    Done,
    Skipped,
    Later,
    Again,
    Stop,
}

/// Steppable background job queue for attachment text extraction, OCR, and cache pruning.
pub struct AttachmentWorker {
    generation: u64,
    cache_dir: String,
    cache_cap: Arc<AtomicI64>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<SharedState>>,
    host: Arc<dyn AttachmentHost>,

    text_queue: VecDeque<FileJob>,
    ocr_queue: VecDeque<OcrJob>,
    active_ocr: Option<ActiveOcr>,
    settings: WorkerSettings,
    text_queued: bool,
    working: bool,

    engine: Option<Box<dyn OcrEngine>>,
    engine_languages: String,
    engine_failed: bool,

    pass_total: i32,
    pass_done: i32,
    ocr_done: i32,
    ocr_left: i32,
    current_file: String,
    current_page: i32,
    current_pages: i32,
    last_progress_ms: Option<u64>,
    last_state: Option<IndexerState>,
    /// Records were written since the cache was last measured (true initially so first idle measures).
    written: bool,
    waiting_reported: bool,
    idle_reported: bool,
}

impl std::fmt::Debug for AttachmentWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentWorker")
            .field("generation", &self.generation)
            .field("cache_dir", &self.cache_dir)
            .field("text_queued_len", &self.text_queue.len())
            .field("ocr_queued_len", &self.ocr_queue.len())
            .field("active_ocr", &self.active_ocr.is_some())
            .field("settings", &self.settings)
            .field("working", &self.working)
            .field("pass_total", &self.pass_total)
            .field("pass_done", &self.pass_done)
            .field("ocr_done", &self.ocr_done)
            .field("ocr_left", &self.ocr_left)
            .finish()
    }
}

impl AttachmentWorker {
    pub fn new(
        generation: u64,
        cache_dir: String,
        cache_cap: Arc<AtomicI64>,
        paused: Arc<AtomicBool>,
        shared: Arc<Mutex<SharedState>>,
        host: Arc<dyn AttachmentHost>,
        settings: WorkerSettings,
    ) -> Self {
        AttachmentWorker {
            generation,
            cache_dir,
            cache_cap,
            paused,
            stop: Arc::new(AtomicBool::new(false)),
            shared,
            host,
            text_queue: VecDeque::new(),
            ocr_queue: VecDeque::new(),
            active_ocr: None,
            settings,
            text_queued: false,
            working: false,
            engine: None,
            engine_languages: String::new(),
            engine_failed: false,
            pass_total: 0,
            pass_done: 0,
            ocr_done: 0,
            ocr_left: 0,
            current_file: String::new(),
            current_page: 0,
            current_pages: 0,
            last_progress_ms: None,
            last_state: None,
            written: true,
            waiting_reported: false,
            idle_reported: false,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Queue a file for text extraction, deduplicating any pending text or OCR job for the same
    /// path (`IndexerWorker::enqueue`).
    pub fn enqueue(&mut self, job: FileJob, front: bool) {
        let path = job.path.clone();
        self.text_queue.retain(|j| j.path != path);
        self.ocr_queue.retain(|j| j.job.path != path);
        if self
            .active_ocr
            .as_ref()
            .is_some_and(|active| active.job.job.path == path)
        {
            self.active_ocr = None;
            self.ocr_left = 0;
        }
        if front {
            self.text_queue.push_front(job);
        } else {
            self.text_queue.push_back(job);
        }
        self.pass_total += 1;
        self.text_queued = true;
        self.idle_reported = false;
    }

    /// Remove any queued or active work for `path` (`IndexerWorker::drop`).
    pub fn drop_path(&mut self, path: &str) {
        self.text_queue.retain(|j| j.path != path);
        self.ocr_queue.retain(|j| j.job.path != path);
        if self
            .active_ocr
            .as_ref()
            .is_some_and(|active| active.job.job.path == path)
        {
            self.active_ocr = None;
            self.ocr_left = 0;
        }
    }

    /// Update OCR settings (`IndexerWorker::setSettings`).
    pub fn set_settings(&mut self, settings: WorkerSettings) {
        let ocr_changed = self.settings != settings;
        self.settings = settings;
        if ocr_changed && (!self.settings.ocr || self.settings.languages.is_empty()) {
            self.active_ocr = None;
            self.ocr_left = 0;
        }
        if self.settings.ocr && !self.ocr_queue.is_empty() {
            self.idle_reported = false;
        }
    }

    /// Request the worker to stop (`IndexerWorker::stopAndWait`).
    pub fn request_stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.engine = None;
        self.active_ocr = None;
        self.ocr_left = 0;
        self.working = false;
    }

    /// Whether the worker is actively working or still has runnable jobs (`IndexerWorker::busy`).
    pub fn busy(&self) -> bool {
        self.working
            || !self.text_queue.is_empty()
            || (self.settings.ocr && (self.active_ocr.is_some() || !self.ocr_queue.is_empty()))
    }

    /// Number of queued text extraction jobs (inspection / testing).
    pub fn text_queue_len(&self) -> usize {
        self.text_queue.len()
    }

    /// Number of queued OCR jobs (inspection / testing).
    pub fn ocr_queue_len(&self) -> usize {
        self.ocr_queue.len()
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    fn cancelled(&self) -> bool {
        self.stopped() || self.is_paused()
    }

    /// Execute one unit of work (one text file, one OCR page, or cache pruning + idle transition)
    /// and append any main-thread messages to `out`.
    pub fn step(&mut self, out: &mut Vec<WorkerMessage>) -> StepOutcome {
        if self.stopped() {
            self.engine = None;
            self.working = false;
            return StepOutcome::Stopped;
        }

        let has_ocr_work =
            self.settings.ocr && (self.active_ocr.is_some() || !self.ocr_queue.is_empty());
        if self.text_queue.is_empty() && !has_ocr_work {
            self.working = false;
            self.waiting_reported = false;
            if self.written {
                self.written = false;
                self.prune_cache(out);
            }
            self.pass_total = 0;
            self.pass_done = 0;
            self.ocr_done = 0;
            self.ocr_left = 0;
            self.current_file.clear();
            self.current_page = 0;
            self.current_pages = 0;
            if !self.idle_reported {
                self.idle_reported = true;
                self.emit_progress(IndexerState::Idle, true, out);
            }
            return StepOutcome::Idle;
        }

        self.idle_reported = false;

        if self.is_paused() || self.host.pdf_idle_suspended() {
            if !self.waiting_reported {
                self.waiting_reported = true;
                let state = if self.is_paused() {
                    IndexerState::Paused
                } else {
                    IndexerState::Waiting
                };
                self.emit_progress(state, true, out);
            }
            return StepOutcome::Waiting;
        }
        self.waiting_reported = false;
        self.working = true;

        // If an OCR job is active and new text jobs arrived, preempt OCR (text always comes first).
        if self.active_ocr.is_some() && (self.text_queued || !self.text_queue.is_empty()) {
            self.preempt_active_ocr(false, out);
        }

        // Priority 1: text extraction of queued files.
        if let Some(job) = self.text_queue.pop_front() {
            self.text_queued = !self.text_queue.is_empty();
            if !self.process_text(&job, out)
                && !self.stopped()
                && (self.is_paused() || self.host.pdf_idle_suspended())
            {
                // Interrupted mid-PDF by pause or sync: put the file back at the front.
                self.text_queue.push_front(job);
                self.text_queued = true;
                return StepOutcome::Waiting;
            }
            self.pass_done += 1;
            return StepOutcome::Progressed;
        }

        // Priority 2: active OCR job, one page per step.
        if self.active_ocr.is_some() {
            return self.step_active_ocr(out);
        }

        // Start the next queued OCR job.
        if self.settings.ocr
            && let Some(job) = self.ocr_queue.pop_front()
        {
            if !self.ocr_ready() {
                return StepOutcome::Progressed;
            }
            let Some(record) = self.read_record_file(&job.hash) else {
                return StepOutcome::Progressed;
            };
            self.current_file = job.job.path.clone();
            self.current_pages = record.page_count;
            self.active_ocr = Some(ActiveOcr {
                job,
                index: 0,
                record,
                languages: self.settings.languages.clone(),
                unsaved: 0,
            });
            return self.step_active_ocr(out);
        }

        StepOutcome::Progressed
    }

    fn emit_progress(&mut self, state: IndexerState, force: bool, out: &mut Vec<WorkerMessage>) {
        let now = self.host.monotonic_ms();
        if !force
            && self.last_state == Some(state)
            && let Some(prev) = self.last_progress_ms
            && now.saturating_sub(prev) < PROGRESS_THROTTLE_MS
        {
            return;
        }
        self.last_state = Some(state);
        self.last_progress_ms = Some(now);
        let queued_ocr: i32 = self.ocr_queue.iter().map(|j| j.pages.len() as i32).sum();
        out.push(WorkerMessage::ApplyProgress {
            generation: self.generation,
            progress: ProgressSnapshot {
                state,
                files_total: self.pass_total,
                files_done: self.pass_done,
                current_file: self.current_file.clone(),
                current_page: self.current_page,
                current_pages: self.current_pages,
                pages_to_recognize: self.ocr_done + queued_ocr + self.ocr_left,
                pages_recognized: self.ocr_done,
            },
        });
    }

    fn known_entry(&self, job: &FileJob) -> Option<ManifestEntry> {
        let shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
        shared
            .manifest
            .get(&job.path)
            .filter(|e| e.size == job.size && e.mtime == job.mtime)
            .cloned()
    }

    fn read_record_file(&self, hash: &[u8]) -> Option<Record> {
        let bytes = self
            .host
            .read_cache_file(&record_path(&self.cache_dir, hash))?;
        decode_record(&bytes)
    }

    fn write_record_file(&mut self, hash: &[u8], record: &Record) -> bool {
        let path = record_path(&self.cache_dir, hash);
        if self.host.write_cache_file(&path, &encode_record(record)) {
            self.written = true;
            true
        } else {
            false
        }
    }

    fn cached_record(&mut self, job: &FileJob, kind: Kind, hash: &[u8]) -> Option<Record> {
        let mut record = self.read_record_file(hash)?;
        let was = record.extractor;
        let transform = if kind == Kind::Picture && was == 1 {
            self.host.exif_transformation(&job.file)
        } else {
            ImageTransformation::NONE
        };
        record = upgraded_record(record, transform);
        if record.extractor != was {
            self.write_record_file(hash, &record);
        }
        Some(record)
    }

    fn record_of(
        &mut self,
        job: &FileJob,
        kind: Kind,
        hash: &[u8],
        out: &mut Vec<WorkerMessage>,
    ) -> Option<Record> {
        if let Some(record) = self.cached_record(job, kind, hash)
            && record.extractor == EXTRACTOR_VERSION
            && record.kind == kind
        {
            return Some(record);
        }
        let record = self.extract(job, kind, out)?;
        self.write_record_file(hash, &record);
        Some(record)
    }

    fn hash_of(&self, file: &str) -> Option<Vec<u8>> {
        let bytes = self.host.read_file_bytes(file)?;
        let mut cursor = Cursor::new(bytes);
        let stop = &self.stop;
        hash_file(&mut cursor, &mut || stop.load(Ordering::Acquire))
    }

    fn name_only_record(
        &self,
        job: &FileJob,
        kind: Kind,
        known: bool,
        ocr: bool,
    ) -> Option<Record> {
        if known {
            return None;
        }
        let size = self.host.file_size(&job.file).unwrap_or(job.size);
        let mut name = Record {
            kind,
            ..Record::default()
        };
        if is_document_kind(kind) && size > DocumentLimits::default().max_file_bytes as i64 {
            return Some(name);
        }
        if kind != Kind::Picture {
            return None;
        }
        name.page_count = 1;
        let suffix = image_suffix(&job.path);
        let decodable = !suffix.is_empty() && self.host.can_decode_image_format(&suffix);
        if !ocr || !decodable || size > MAX_PICTURE_BYTES {
            return Some(name);
        }
        None
    }

    fn extract(
        &mut self,
        job: &FileJob,
        kind: Kind,
        out: &mut Vec<WorkerMessage>,
    ) -> Option<Record> {
        if let Some(format) = document_format_of_kind(kind) {
            let stop = &self.stop;
            let text = self.host.extract_document_text(
                &job.file,
                format,
                &DocumentLimits::default(),
                &mut || stop.load(Ordering::Acquire),
            )?;
            return Some(document_record(format, &text, EXTRACTOR_VERSION));
        }
        if kind == Kind::Picture {
            return Some(Record {
                kind,
                extractor: EXTRACTOR_VERSION,
                page_count: 1,
                pages: vec![Page {
                    source: PageSource::NeedsOcr,
                    ..Page::default()
                }],
                ..Record::default()
            });
        }
        // PDF: release idle readers as soon as extraction finishes so external renames are never blocked.
        let host = Arc::clone(&self.host);
        let _let_go = PdfForgetGuard {
            host: host.as_ref(),
            file: &job.file,
        };
        let version = file_version(job.size, job.mtime);
        let pages = match self.host.open_pdf(&job.file, &version) {
            PdfOpenResult::Open(doc) => doc.page_count(),
            PdfOpenResult::Locked => {
                return Some(Record {
                    kind,
                    extractor: EXTRACTOR_VERSION,
                    locked: true,
                    ..Record::default()
                });
            }
            PdfOpenResult::Unreadable => {
                return Some(Record {
                    kind,
                    extractor: EXTRACTOR_VERSION,
                    unreadable: true,
                    ..Record::default()
                });
            }
        };
        let stored = (pages.max(0) as usize).min(MAX_PAGES);
        let mut record = Record {
            kind,
            extractor: EXTRACTOR_VERSION,
            page_count: pages,
            pages: Vec::with_capacity(stored),
            ..Record::default()
        };
        self.current_pages = pages;
        let mut page = 1usize;
        while page <= stored {
            if self.cancelled() || self.host.pdf_idle_suspended() {
                return None;
            }
            let PdfOpenResult::Open(doc) = self.host.open_pdf(&job.file, &version) else {
                break;
            };
            for _ in 0..PAGES_PER_LEASE {
                if page > stored {
                    break;
                }
                let text = brulion_qt::left(&doc.page_text(page), MAX_PAGE_TEXT).to_owned();
                let source = if letters_in(&text) >= MIN_TEXT_LAYER_LETTERS {
                    PageSource::TextLayer
                } else {
                    PageSource::NeedsOcr
                };
                record.pages.push(Page {
                    source,
                    text,
                    ..Page::default()
                });
                self.current_page = page as i32;
                page += 1;
            }
            drop(doc);
            self.emit_progress(IndexerState::Reading, false, out);
        }
        while record.pages.len() < stored {
            record.pages.push(Page::default());
        }
        Some(record)
    }

    fn post_prepared(
        &self,
        path: &str,
        entry: ManifestEntry,
        mut prepared: Prepared,
        out: &mut Vec<WorkerMessage>,
    ) {
        let rest = if prepared.pages.len() > PAGES_PER_POST {
            prepared.pages.split_off(PAGES_PER_POST)
        } else {
            Vec::new()
        };
        out.push(WorkerMessage::ApplyFile {
            generation: self.generation,
            path: path.to_owned(),
            entry,
            prepared,
        });
        for chunk in rest.chunks(PAGES_PER_POST) {
            out.push(WorkerMessage::ApplyPages {
                generation: self.generation,
                path: path.to_owned(),
                pages: chunk.to_vec(),
            });
        }
    }

    /// Process one text-extraction job. Returns `true` when finished (or skipped), `false` if
    /// aborted mid-extraction by cancellation / pause / sync suspension.
    fn process_text(&mut self, job: &FileJob, out: &mut Vec<WorkerMessage>) -> bool {
        if self.host.is_symlink(&job.file) {
            return true;
        }
        let kind = kind_of_file(&job.path);
        self.current_file = job.path.clone();
        self.current_page = 0;
        self.current_pages = 0;
        self.emit_progress(IndexerState::Reading, false, out);

        let known = self.known_entry(job);
        let ocr = self.settings.ocr_wanted() && self.host.ocr_available();
        if let Some(name) = self.name_only_record(job, kind, known.is_some(), ocr) {
            self.post_prepared(
                &job.path,
                ManifestEntry::default(),
                AttachmentSearch::prepare(&job.path, &name),
                out,
            );
            return true;
        }
        let Some(hash) = known
            .as_ref()
            .map(|e| e.hash.clone())
            .or_else(|| self.hash_of(&job.file))
        else {
            return !self.stopped();
        };
        let entry = ManifestEntry {
            size: job.size,
            mtime: job.mtime,
            hash,
        };
        let Some(record) = self.record_of(job, kind, &entry.hash, out) else {
            return false;
        };
        let wanted = if ocr {
            pages_for_ocr(&record, &self.settings.languages)
        } else {
            Vec::new()
        };
        self.post_prepared(
            &job.path,
            entry.clone(),
            AttachmentSearch::prepare(&job.path, &record),
            out,
        );
        if !wanted.is_empty() {
            self.ocr_queue.push_back(OcrJob {
                job: job.clone(),
                hash: entry.hash,
                kind,
                pages: wanted,
            });
        }
        true
    }

    fn ocr_ready(&mut self) -> bool {
        self.settings.ocr_wanted() && self.engine_for(&self.settings.languages.clone())
    }

    fn engine_for(&mut self, languages: &str) -> bool {
        if self.engine.is_some() && self.engine_languages == languages {
            return true;
        }
        self.engine = None;
        self.engine_languages = languages.to_owned();
        match self.host.create_ocr_engine(languages) {
            Ok(engine) => {
                self.engine = Some(engine);
                self.engine_failed = false;
                true
            }
            Err(error) => {
                if !self.engine_failed {
                    log::warn!(target: "brulion.index", "OCR: no engine for {languages}: {error}");
                }
                self.engine_failed = true;
                false
            }
        }
    }

    fn ocr_picture(&self, job: &OcrJob, page: usize) -> (Option<OcrImage>, i32) {
        if job.kind == Kind::Picture {
            return (self.host.decode_ocr_image_file(&job.job.file), 0);
        }
        let version = file_version(job.job.size, job.job.mtime);
        let _let_go = PdfForgetGuard {
            host: self.host.as_ref(),
            file: &job.job.file,
        };
        let PdfOpenResult::Open(doc) = self.host.open_pdf(&job.job.file, &version) else {
            return (None, 0);
        };
        if page < 1 || page > doc.page_count().max(0) as usize {
            return (None, 0);
        }
        let points = doc.page_size(page);
        let pixels = ocr_page_pixels(points);
        if pixels.is_empty() {
            return (None, 0);
        }
        let dpi = (f64::from(pixels.width) / (points.width / 72.0)).round() as i32;
        (doc.render_page(page, pixels), dpi)
    }

    fn recognize_document_picture(
        &mut self,
        file: &str,
        entry: &str,
        languages: &str,
    ) -> Option<Option<Page>> {
        let Some(bytes) = self.host.read_document_picture(file, entry) else {
            return Some(None);
        };
        if bytes.len() as i64 > MAX_PICTURE_BYTES {
            return Some(None);
        }
        let Some(image) = self.host.decode_ocr_image_bytes(&bytes) else {
            return Some(None);
        };
        if image.is_empty() {
            return Some(None);
        }
        let Some(engine) = self.engine.as_mut() else {
            return Some(None);
        };
        let stop = &self.stop;
        let paused = &self.paused;
        let result = engine.recognize(&image, 0, &mut || {
            stop.load(Ordering::Acquire) || paused.load(Ordering::Acquire)
        });
        if result.cancelled {
            return None;
        }
        Some(Some(page_from_ocr(&result, image.size, languages)))
    }

    fn recognize_document_page(
        &mut self,
        job: &OcrJob,
        page: usize,
        languages: &str,
    ) -> Option<Page> {
        let format = document_format_of_kind(job.kind)?;
        let stop = &self.stop;
        let paused = &self.paused;
        let text = self.host.extract_document_text(
            &job.job.file,
            format,
            &DocumentLimits::default(),
            &mut || stop.load(Ordering::Acquire) || paused.load(Ordering::Acquire),
        );
        let Some(text) = text else {
            if self.cancelled() {
                return None;
            }
            return Some(document_page_from_ocr("", &[], false, languages));
        };
        let mut read = Vec::new();
        let mut any_read = false;
        for entry in pictures_on(&text, page) {
            let maybe_page = self.recognize_document_picture(&job.job.file, &entry, languages)?;
            if let Some(p) = maybe_page
                && p.source == PageSource::Ocr
            {
                any_read = true;
                read.push(p.text.trim().to_owned());
            }
        }
        if !any_read {
            log::info!(
                target: "brulion.index",
                "OCR: no picture of page {page} of {} read",
                job.job.path
            );
        }
        let own = text.pages.get(page - 1).map_or("", String::as_str);
        Some(document_page_from_ocr(own, &read, any_read, languages))
    }

    fn recognize_page(
        &mut self,
        job: &OcrJob,
        page: usize,
        before: &Page,
        languages: &str,
    ) -> Option<Page> {
        if is_document_kind(job.kind) {
            return self.recognize_document_page(job, page, languages);
        }
        let (image, dpi) = self.ocr_picture(job, page);
        let mut result = OcrResult::default();
        let size = image.as_ref().map_or(PixelSize::default(), |img| img.size);
        if let Some(img) = image.as_ref().filter(|img| !img.is_empty())
            && let Some(engine) = self.engine.as_mut()
        {
            let stop = &self.stop;
            let paused = &self.paused;
            result = engine.recognize(img, dpi, &mut || {
                stop.load(Ordering::Acquire) || paused.load(Ordering::Acquire)
            });
        }
        if result.cancelled {
            return None;
        }
        let read = with_own_words(page_from_ocr(&result, size, languages), before);
        if read.source == PageSource::OcrFailed {
            let reason = if size.is_empty() {
                "no picture"
            } else {
                result.error.as_str()
            };
            log::info!(
                target: "brulion.index",
                "OCR: page {page} of {} not read: {reason}",
                job.job.path
            );
        }
        Some(read)
    }

    fn write_ocr_record(&mut self, job: &OcrJob, record: &Record, out: &mut Vec<WorkerMessage>) {
        if !self.write_record_file(&job.hash, record) {
            return;
        }
        out.push(WorkerMessage::RecordSaved {
            generation: self.generation,
            path: job.job.path.clone(),
        });
    }

    fn preempt_active_ocr(&mut self, front: bool, out: &mut Vec<WorkerMessage>) {
        let Some(active) = self.active_ocr.take() else {
            return;
        };
        if active.unsaved > 0 {
            self.write_ocr_record(&active.job, &active.record, out);
        }
        self.ocr_left = 0;
        if !self.stopped() && active.index < active.job.pages.len() {
            let rest = OcrJob {
                job: active.job.job,
                hash: active.job.hash,
                kind: active.job.kind,
                pages: active.job.pages[active.index..].to_vec(),
            };
            if front {
                self.ocr_queue.push_front(rest);
            } else {
                self.ocr_queue.push_back(rest);
            }
        }
    }

    fn step_active_ocr(&mut self, out: &mut Vec<WorkerMessage>) -> StepOutcome {
        let Some(mut active) = self.active_ocr.take() else {
            return StepOutcome::Progressed;
        };
        if active.index >= active.job.pages.len() {
            if active.unsaved > 0 {
                self.write_ocr_record(&active.job, &active.record, out);
            }
            self.ocr_left = 0;
            return StepOutcome::Progressed;
        }

        let step = if self.stopped() {
            OcrStep::Stop
        } else if self.text_queued || !self.text_queue.is_empty() {
            OcrStep::Later
        } else if self.is_paused() || self.host.pdf_idle_suspended() {
            OcrStep::Again
        } else {
            let page = active.job.pages[active.index];
            if page < 1 || page > active.record.pages.len() {
                OcrStep::Skipped
            } else {
                self.current_file = active.job.job.path.clone();
                self.current_pages = active.record.page_count;
                self.current_page = page as i32;
                self.ocr_left = (active.job.pages.len() - active.index) as i32;
                self.emit_progress(IndexerState::Recognizing, true, out);

                let before = active.record.pages[page - 1].clone();
                match self.recognize_page(&active.job, page, &before, &active.languages) {
                    None => OcrStep::Again,
                    Some(read) => {
                        active.record.pages[page - 1] = read.clone();
                        self.ocr_done += 1;
                        let prepared = AttachmentSearch::prepare_page(page, &read, active.job.kind);
                        out.push(WorkerMessage::PublishPage {
                            generation: self.generation,
                            path: active.job.job.path.clone(),
                            page,
                            prepared,
                            read,
                        });
                        OcrStep::Done
                    }
                }
            }
        };

        match step {
            OcrStep::Stop => {
                self.ocr_left = 0;
                return StepOutcome::Stopped;
            }
            OcrStep::Later => {
                self.active_ocr = Some(active);
                self.preempt_active_ocr(false, out);
                return StepOutcome::Progressed;
            }
            OcrStep::Again => {
                self.active_ocr = Some(active);
                self.preempt_active_ocr(true, out);
                return if self.is_paused() || self.host.pdf_idle_suspended() {
                    StepOutcome::Waiting
                } else {
                    StepOutcome::Progressed
                };
            }
            OcrStep::Skipped => {
                active.index += 1;
            }
            OcrStep::Done => {
                active.index += 1;
                active.unsaved += 1;
                if active.unsaved >= OCR_PAGES_PER_SAVE {
                    self.write_ocr_record(&active.job, &active.record, out);
                    active.unsaved = 0;
                }
            }
        }

        if active.index >= active.job.pages.len() {
            if active.unsaved > 0 {
                self.write_ocr_record(&active.job, &active.record, out);
            }
            self.ocr_left = 0;
        } else {
            self.ocr_left = (active.job.pages.len() - active.index) as i32;
            self.active_ocr = Some(active);
        }
        StepOutcome::Progressed
    }

    fn prune_cache(&mut self, out: &mut Vec<WorkerMessage>) {
        let records = self.host.list_cache_files(&self.cache_dir, ".bat");
        let mut total: i64 = records.iter().map(|r| r.size).sum();
        let cap = self.cache_cap.load(Ordering::Acquire);
        if total > cap {
            let mut used = HashSet::new();
            let nb_dir = notebooks_dir(&self.cache_dir);
            for mf in self.host.list_cache_files(&nb_dir, ".manifest") {
                let path = dir_file_path(&nb_dir, &mf.name);
                if let Some(bytes) = self.host.read_cache_file(&path)
                    && let Some(manifest) = decode_manifest(&bytes)
                {
                    for entry in manifest.values() {
                        used.insert(record_file_name(&entry.hash));
                    }
                }
            }
            {
                let shared = self.shared.lock().unwrap_or_else(|p| p.into_inner());
                for entry in shared.manifest.values() {
                    used.insert(record_file_name(&entry.hash));
                }
            }
            for name in select_records_to_prune(&records, &used, cap) {
                let path = dir_file_path(&self.cache_dir, &name);
                if self.host.remove_cache_file(&path)
                    && let Some(info) = records.iter().find(|r| r.name == name)
                {
                    total -= info.size;
                }
            }
        }
        out.push(WorkerMessage::CacheMeasured {
            generation: self.generation,
            bytes: total,
        });
    }
}
