//! Token-based cloud import (`TokenImport`: Todoist, Airtable) and CSV attachment downloader
//! (`ImportAttachments`) (`src/app/io/tokenimport.{h,cpp}`).
//!
//! Todoist's download ([`TodoistDownload`]) brings the active tasks and, page after page, the
//! completed ones (with their `completed_at`) and their comments, which the `todoist` importer
//! writes as `- [x] … ✅ 2026-10-20` with the comments under them; a failure of the completed
//! tasks or of their comments is one of the download's warnings, handed over with its files
//! (docs/IMPORT.md "Todoist").

use std::cell::RefCell;
use std::rc::Rc;

use brulion_cloudimport::airtable::{AirtableBase, AirtableDownload, AirtableTable};
use brulion_cloudimport::apiclient::CloudHost;
use brulion_cloudimport::todoist::TodoistDownload;
use brulion_cloudimport::urlfiles::UrlFilesDownload;
use brulion_io::files::InputFile;
use brulion_log::ScopedSecret;
use brulion_tr::tr;

use crate::importcontroller::ImportState;
use crate::mstodoimport::DownloadedImport;

/// Service handled by [`TokenImport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TokenService {
    #[default]
    Todoist,
    Airtable,
}

impl TokenService {
    pub fn as_str(self) -> &'static str {
        match self {
            TokenService::Todoist => "todoist",
            TokenService::Airtable => "airtable",
        }
    }

    pub fn from_name(name: &str) -> Self {
        if name == "airtable" {
            TokenService::Airtable
        } else {
            TokenService::Todoist
        }
    }
}

/// Lifecycle state of [`TokenImport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TokenImportState {
    #[default]
    Idle,
    Connecting,
    Choosing,
    Downloading,
    Error,
}

impl TokenImportState {
    pub fn as_str(self) -> &'static str {
        match self {
            TokenImportState::Idle => "idle",
            TokenImportState::Connecting => "connecting",
            TokenImportState::Choosing => "choosing",
            TokenImportState::Downloading => "downloading",
            TokenImportState::Error => "error",
        }
    }
}

/// One Airtable base choice (`TokenImport::bases`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AirtableBaseItem {
    pub id: String,
    pub name: String,
}

/// One selectable Airtable table row (`TokenImport::tables`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AirtableTableItem {
    pub id: String,
    pub name: String,
    pub fields: usize,
    pub checked: bool,
}

/// Events emitted by [`TokenImport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenImportEvent {
    ServiceChanged,
    TokenChanged,
    StateChanged,
    ProgressChanged,
    ChoicesChanged,
    Downloaded(DownloadedImport),
}

#[derive(Default)]
struct TokenSink {
    progress: Vec<(usize, usize, String)>,
    bases: Option<Vec<AirtableBase>>,
    tables: Option<(String, Vec<AirtableTable>)>,
    todoist_finished: Option<(Vec<InputFile>, Vec<String>)>,
    airtable_finished: Option<(Vec<InputFile>, Vec<String>)>,
    failed: Option<(String, String)>,
}

/// Controller for Todoist and Airtable token-authenticated imports (`TokenImport`).
pub struct TokenImport {
    service: TokenService,
    token: String,
    _secret: Option<ScopedSecret<'static>>,
    state: TokenImportState,
    error_code: String,
    error_text: String,
    progress_text: String,
    bases: Vec<AirtableBaseItem>,
    base_id: String,
    tables: Vec<AirtableTableItem>,
    time_unit_ms: i32,
    todoist: TodoistDownload,
    airtable: AirtableDownload,
    sink: Rc<RefCell<TokenSink>>,
    events: Vec<TokenImportEvent>,
}

impl std::fmt::Debug for TokenImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenImport")
            .field("service", &self.service)
            .field("state", &self.state)
            .field("base_id", &self.base_id)
            .finish_non_exhaustive()
    }
}

impl TokenImport {
    pub fn new(cloud_host: CloudHost) -> Self {
        let sink = Rc::new(RefCell::new(TokenSink::default()));
        let (todoist, airtable) = Self::make_clients(cloud_host, Rc::clone(&sink));
        Self {
            service: TokenService::Todoist,
            token: String::new(),
            _secret: None,
            state: TokenImportState::Idle,
            error_code: String::new(),
            error_text: String::new(),
            progress_text: String::new(),
            bases: Vec::new(),
            base_id: String::new(),
            tables: Vec::new(),
            time_unit_ms: 1000,
            todoist,
            airtable,
            sink,
            events: Vec::new(),
        }
    }

    fn make_clients(
        cloud_host: CloudHost,
        sink: Rc<RefCell<TokenSink>>,
    ) -> (TodoistDownload, AirtableDownload) {
        let todoist = TodoistDownload::new(cloud_host.clone());
        {
            let s = Rc::clone(&sink);
            todoist.on_progress(move |done, total, what| {
                s.borrow_mut().progress.push((done, total, what.to_owned()));
            });
        }
        {
            let s = Rc::clone(&sink);
            todoist.on_failed(move |code, msg| {
                s.borrow_mut().failed = Some((code.to_owned(), msg.to_owned()));
            });
        }
        {
            let s = Rc::clone(&sink);
            todoist.on_finished(move |files, warnings| {
                s.borrow_mut().todoist_finished = Some((files.to_vec(), warnings.to_vec()));
            });
        }

        let airtable = AirtableDownload::new(cloud_host);
        {
            let s = Rc::clone(&sink);
            airtable.on_progress(move |done, total, what| {
                s.borrow_mut().progress.push((done, total, what.to_owned()));
            });
        }
        {
            let s = Rc::clone(&sink);
            airtable.on_failed(move |code, msg| {
                s.borrow_mut().failed = Some((code.to_owned(), msg.to_owned()));
            });
        }
        {
            let s = Rc::clone(&sink);
            airtable.on_bases_listed(move |bases| {
                s.borrow_mut().bases = Some(bases.to_vec());
            });
        }
        {
            let s = Rc::clone(&sink);
            airtable.on_tables_listed(move |base_id, tables| {
                s.borrow_mut().tables = Some((base_id.to_owned(), tables.to_vec()));
            });
        }
        {
            let s = Rc::clone(&sink);
            airtable.on_finished(move |files, warnings| {
                s.borrow_mut().airtable_finished = Some((files.to_vec(), warnings.to_vec()));
            });
        }

        (todoist, airtable)
    }

    pub fn set_transport(&mut self, cloud_host: CloudHost) {
        self.cancel();
        self.sink = Rc::new(RefCell::new(TokenSink::default()));
        let (todoist, airtable) = Self::make_clients(cloud_host, Rc::clone(&self.sink));
        self.todoist = todoist;
        self.airtable = airtable;
        self.apply_time_unit();
    }

    pub fn set_time_unit_ms(&mut self, ms: i32) {
        self.time_unit_ms = ms.max(1);
        self.apply_time_unit();
    }

    fn apply_time_unit(&self) {
        self.todoist.client().set_time_unit_ms(self.time_unit_ms);
        self.airtable.client().set_time_unit_ms(self.time_unit_ms);
    }

    pub fn service(&self) -> TokenService {
        self.service
    }

    pub fn set_service(&mut self, service: TokenService) {
        if self.service == service {
            return;
        }
        self.cancel();
        self.service = service;
        self.events.push(TokenImportEvent::ServiceChanged);
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn set_token(&mut self, token: &str) {
        if self.token == token {
            return;
        }
        self.token = token.to_owned();
        let trimmed = token.trim();
        self._secret = (!trimmed.is_empty()).then(|| ScopedSecret::new(trimmed));
        self.events.push(TokenImportEvent::TokenChanged);
    }

    pub fn state(&self) -> TokenImportState {
        self.state
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.state,
            TokenImportState::Connecting
                | TokenImportState::Choosing
                | TokenImportState::Downloading
        )
    }

    pub fn error_code(&self) -> &str {
        &self.error_code
    }

    pub fn error_text(&self) -> &str {
        &self.error_text
    }

    pub fn progress_text(&self) -> &str {
        &self.progress_text
    }

    pub fn bases(&self) -> &[AirtableBaseItem] {
        &self.bases
    }

    pub fn base_id(&self) -> &str {
        &self.base_id
    }

    pub fn tables(&self) -> &[AirtableTableItem] {
        &self.tables
    }

    pub fn checked_tables(&self) -> usize {
        self.tables.iter().filter(|t| t.checked).count()
    }

    pub fn take_events(&mut self) -> Vec<TokenImportEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn on_importer_state_changed(&mut self, importer_state: ImportState) {
        if self.busy() && importer_state != ImportState::Empty {
            self.cancel();
        }
    }

    pub fn connect_service(&mut self) {
        if matches!(
            self.state,
            TokenImportState::Connecting | TokenImportState::Downloading
        ) {
            return;
        }
        let trimmed = self.token.trim().to_owned();
        if trimmed.is_empty() {
            self.set_state(
                TokenImportState::Error,
                "no-token".to_owned(),
                tr!("brulion::ioviews::TokenImport", "Paste the token first."),
            );
            return;
        }
        self.apply_time_unit();
        if self.service == TokenService::Todoist {
            self.set_progress(tr!(
                "brulion::ioviews::TokenImport",
                "Downloading the projects…"
            ));
            self.set_state(TokenImportState::Downloading, String::new(), String::new());
            self.todoist.start(&trimmed);
        } else {
            self.set_progress(tr!("brulion::ioviews::TokenImport", "Listing the bases…"));
            self.set_state(TokenImportState::Connecting, String::new(), String::new());
            self.airtable.list_bases(&trimmed);
        }
        self.poll();
    }

    pub fn choose_base(&mut self, id: &str) {
        if id.is_empty() {
            return;
        }
        self.base_id = id.to_owned();
        self.tables.clear();
        self.events.push(TokenImportEvent::ChoicesChanged);
        self.set_progress(tr!("brulion::ioviews::TokenImport", "Listing the tables…"));
        self.set_state(TokenImportState::Connecting, String::new(), String::new());
        let trimmed = self.token.trim().to_owned();
        self.airtable.list_tables(&trimmed, id);
        self.poll();
    }

    pub fn set_table_checked(&mut self, id: &str, checked: bool) {
        if let Some(table) = self.tables.iter_mut().find(|t| t.id == id)
            && table.checked != checked
        {
            table.checked = checked;
            self.events.push(TokenImportEvent::ChoicesChanged);
        }
    }

    pub fn download(&mut self) {
        if self.service != TokenService::Airtable
            || self.state != TokenImportState::Choosing
            || self.base_id.is_empty()
        {
            return;
        }
        let ids: Vec<String> = self
            .tables
            .iter()
            .filter(|t| t.checked)
            .map(|t| t.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let base_name = self
            .bases
            .iter()
            .find(|b| b.id == self.base_id)
            .map(|b| b.name.clone())
            .unwrap_or_default();
        self.set_progress(tr!(
            "brulion::ioviews::TokenImport",
            "Downloading the tables…"
        ));
        self.set_state(TokenImportState::Downloading, String::new(), String::new());
        let trimmed = self.token.trim().to_owned();
        self.airtable
            .start(&trimmed, &self.base_id, &base_name, &ids);
        self.poll();
    }

    pub fn cancel(&mut self) {
        self.todoist.cancel();
        self.airtable.cancel();
        *self.sink.borrow_mut() = TokenSink::default();
        self.bases.clear();
        self.tables.clear();
        self.base_id.clear();
        self.events.push(TokenImportEvent::ChoicesChanged);
        self.set_progress(String::new());
        self.set_state(TokenImportState::Idle, String::new(), String::new());
    }

    /// Drain callbacks delivered by the underlying HTTP transport into controller state and events.
    pub fn poll(&mut self) {
        loop {
            let (progress, bases, tables, todoist_done, airtable_done, failed) = {
                let mut s = self.sink.borrow_mut();
                (
                    std::mem::take(&mut s.progress),
                    s.bases.take(),
                    s.tables.take(),
                    s.todoist_finished.take(),
                    s.airtable_finished.take(),
                    s.failed.take(),
                )
            };
            let any = !progress.is_empty()
                || bases.is_some()
                || tables.is_some()
                || todoist_done.is_some()
                || airtable_done.is_some()
                || failed.is_some();
            if !any {
                break;
            }
            for (done, total, what) in progress {
                let head = tr!(
                    "brulion::ioviews::TokenImport",
                    "Downloading… %1 of %2",
                    done + 1,
                    total.max(1)
                );
                let text = if what.is_empty() {
                    head
                } else {
                    format!("{head} · {what}")
                };
                self.set_progress(text);
            }
            if let Some(list) = bases {
                self.bases = list
                    .into_iter()
                    .map(|b| AirtableBaseItem {
                        id: b.id,
                        name: b.name,
                    })
                    .collect();
                self.tables.clear();
                self.base_id.clear();
                self.events.push(TokenImportEvent::ChoicesChanged);
                self.set_progress(String::new());
                if self.bases.is_empty() {
                    self.set_state(
                        TokenImportState::Error,
                        "no-bases".to_owned(),
                        tr!(
                            "brulion::ioviews::TokenImport",
                            "The token sees no base: add the bases to its access in Airtable's builder hub."
                        ),
                    );
                } else {
                    self.set_state(TokenImportState::Choosing, String::new(), String::new());
                    if self.bases.len() == 1 {
                        let only_id = self.bases[0].id.clone();
                        self.choose_base(&only_id);
                    }
                }
            }
            if let Some((base, list)) = tables
                && base == self.base_id
            {
                self.tables = list
                    .into_iter()
                    .map(|t| AirtableTableItem {
                        id: t.id,
                        name: t.name,
                        fields: t.fields,
                        checked: true,
                    })
                    .collect();
                self.events.push(TokenImportEvent::ChoicesChanged);
                self.set_progress(String::new());
                self.set_state(TokenImportState::Choosing, String::new(), String::new());
            }
            if let Some((files, warnings)) = todoist_done {
                self.hand_over(files, warnings, "todoist", "Todoist");
            }
            if let Some((files, warnings)) = airtable_done {
                self.hand_over(files, warnings, "airtable", "Airtable");
            }
            if let Some((code, message)) = failed {
                self.set_progress(String::new());
                self.set_state(TokenImportState::Error, code, message);
            }
        }
    }

    fn hand_over(
        &mut self,
        files: Vec<InputFile>,
        warnings: Vec<String>,
        importer_id: &str,
        source_name: &str,
    ) {
        self.set_progress(String::new());
        self.set_state(TokenImportState::Idle, String::new(), String::new());
        self.set_token("");
        self.bases.clear();
        self.tables.clear();
        self.base_id.clear();
        self.events.push(TokenImportEvent::ChoicesChanged);
        self.events
            .push(TokenImportEvent::Downloaded(DownloadedImport {
                importer_id: importer_id.to_owned(),
                source_name: source_name.to_owned(),
                files,
                warnings,
            }));
    }

    fn set_state(&mut self, state: TokenImportState, code: String, text: String) {
        if self.state == state && self.error_code == code && self.error_text == text {
            return;
        }
        self.state = state;
        self.error_code = code;
        self.error_text = text;
        self.events.push(TokenImportEvent::StateChanged);
    }

    fn set_progress(&mut self, text: String) {
        if self.progress_text == text {
            return;
        }
        self.progress_text = text;
        self.events.push(TokenImportEvent::ProgressChanged);
    }
}

// ---- ImportAttachments ------------------------------------------------------------------------

/// Lifecycle state of [`ImportAttachments`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportAttachmentsState {
    #[default]
    Idle,
    Downloading,
    Error,
}

impl ImportAttachmentsState {
    pub fn as_str(self) -> &'static str {
        match self {
            ImportAttachmentsState::Idle => "idle",
            ImportAttachmentsState::Downloading => "downloading",
            ImportAttachmentsState::Error => "error",
        }
    }
}

/// Events emitted by [`ImportAttachments`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportAttachmentsEvent {
    StateChanged,
    ProgressChanged,
    Downloaded {
        files: Vec<InputFile>,
        warnings: Vec<String>,
    },
}

#[derive(Default)]
struct AttachmentsSink {
    progress: Vec<(usize, usize)>,
    finished: Option<(Vec<InputFile>, Vec<String>)>,
    failed: Option<String>,
}

/// Downloader for pending remote attachments referenced by CSV cells (`ImportAttachments`).
pub struct ImportAttachments {
    download: UrlFilesDownload,
    sink: Rc<RefCell<AttachmentsSink>>,
    state: ImportAttachmentsState,
    progress_text: String,
    events: Vec<ImportAttachmentsEvent>,
}

impl std::fmt::Debug for ImportAttachments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImportAttachments")
            .field("state", &self.state)
            .field("progress_text", &self.progress_text)
            .finish_non_exhaustive()
    }
}

impl ImportAttachments {
    pub fn new(cloud_host: CloudHost) -> Self {
        let sink = Rc::new(RefCell::new(AttachmentsSink::default()));
        let download = Self::make_download(cloud_host, Rc::clone(&sink));
        Self {
            download,
            sink,
            state: ImportAttachmentsState::Idle,
            progress_text: String::new(),
            events: Vec::new(),
        }
    }

    fn make_download(
        cloud_host: CloudHost,
        sink: Rc<RefCell<AttachmentsSink>>,
    ) -> UrlFilesDownload {
        let dl = UrlFilesDownload::new(cloud_host);
        {
            let s = Rc::clone(&sink);
            dl.on_progress(move |done, total, _| {
                s.borrow_mut().progress.push((done, total));
            });
        }
        {
            let s = Rc::clone(&sink);
            dl.on_finished(move |files, warnings| {
                s.borrow_mut().finished = Some((files.to_vec(), warnings.to_vec()));
            });
        }
        {
            let s = Rc::clone(&sink);
            dl.on_failed(move |_, msg| {
                s.borrow_mut().failed = Some(msg.to_owned());
            });
        }
        dl
    }

    pub fn set_transport(&mut self, cloud_host: CloudHost) {
        self.cancel();
        self.sink = Rc::new(RefCell::new(AttachmentsSink::default()));
        self.download = Self::make_download(cloud_host, Rc::clone(&self.sink));
    }

    pub fn state(&self) -> ImportAttachmentsState {
        self.state
    }

    pub fn busy(&self) -> bool {
        self.state == ImportAttachmentsState::Downloading
    }

    pub fn progress_text(&self) -> &str {
        &self.progress_text
    }

    pub fn take_events(&mut self) -> Vec<ImportAttachmentsEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn on_importer_input_changed(&mut self, importer_state: ImportState) {
        if self.busy() && importer_state == ImportState::Reading {
            self.cancel();
        }
    }

    /// Start downloading `(url, file_name)` attachment pairs (from `ImportController::pending_attachments`).
    pub fn download(&mut self, pending: &[(String, String)]) {
        if self.busy() || pending.is_empty() {
            return;
        }
        self.set_progress(tr!(
            "brulion::ioviews::ImportAttachments",
            "Downloading the attachments…"
        ));
        self.set_state(ImportAttachmentsState::Downloading);
        self.download.start(pending);
        self.poll();
    }

    pub fn cancel(&mut self) {
        self.download.cancel();
        *self.sink.borrow_mut() = AttachmentsSink::default();
        self.set_progress(String::new());
        self.set_state(ImportAttachmentsState::Idle);
    }

    /// Drain callbacks delivered by the underlying HTTP transport into controller state and events.
    pub fn poll(&mut self) {
        let (progress, finished, failed) = {
            let mut s = self.sink.borrow_mut();
            (
                std::mem::take(&mut s.progress),
                s.finished.take(),
                s.failed.take(),
            )
        };
        for (done, total) in progress {
            self.set_progress(tr!(
                "brulion::ioviews::ImportAttachments",
                "Downloading the attachments… %1 of %2",
                done + 1,
                total
            ));
        }
        if let Some((files, warnings)) = finished {
            self.set_progress(String::new());
            self.set_state(ImportAttachmentsState::Idle);
            self.events
                .push(ImportAttachmentsEvent::Downloaded { files, warnings });
        }
        if let Some(msg) = failed {
            self.set_progress(msg);
            self.set_state(ImportAttachmentsState::Error);
        }
    }

    fn set_state(&mut self, state: ImportAttachmentsState) {
        if self.state == state {
            return;
        }
        self.state = state;
        self.events.push(ImportAttachmentsEvent::StateChanged);
    }

    fn set_progress(&mut self, text: String) {
        if self.progress_text == text {
            return;
        }
        self.progress_text = text;
        self.events.push(ImportAttachmentsEvent::ProgressChanged);
    }
}
