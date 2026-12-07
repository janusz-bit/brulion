//! Microsoft To Do and OneNote device-code import controller (`src/app/io/mstodoimport.{h,cpp}`).
//!
//! Drives `brulion-mstodo` (`DeviceCodeLogin`, `TodoDownload`) and `brulion-cloudimport`
//! (`OneNoteDownload`) without Qt signals or timers (R7): the host calls [`MsTodoImport::pump`],
//! forwards timers from [`MsTodoImport::take_timers`] via [`MsTodoImport::timer_fired`], ticks the
//! 1-second code-expiry countdown via [`MsTodoImport::tick_countdown`], and drains
//! [`MsTodoImport::take_events`].

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use brulion_cloudimport::apiclient::CloudHost;
use brulion_cloudimport::onenote::{OneNoteDownload, OneNoteNotebook};
use brulion_host::{Clock, Http};
use brulion_io::files::InputFile;
use brulion_log::ScopedSecret;
use brulion_mstodo::Timer;
use brulion_mstodo::auth::{
    DEFAULT_AUTHORITY, DeviceCodeLogin, LoginEvent, NOTES_SCOPE, SCOPE, validate_authority,
    validate_client_id,
};
use brulion_mstodo::download::{DownloadEvent, TodoDownload};
use brulion_tr::tr;

use crate::host::{IoSettingsHost, plural};
use crate::importcontroller::{ImportController, ImportState};

/// Service handled by [`MsTodoImport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MsService {
    #[default]
    MsTodo,
    OneNote,
}

impl MsService {
    pub fn as_str(self) -> &'static str {
        match self {
            MsService::MsTodo => "mstodo",
            MsService::OneNote => "onenote",
        }
    }

    pub fn from_name(name: &str) -> Self {
        if name == "onenote" {
            MsService::OneNote
        } else {
            MsService::MsTodo
        }
    }
}

/// Lifecycle state of [`MsTodoImport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MsTodoState {
    #[default]
    Idle,
    Starting,
    Waiting,
    Listing,
    Choosing,
    Downloading,
    Error,
}

impl MsTodoState {
    pub fn as_str(self) -> &'static str {
        match self {
            MsTodoState::Idle => "idle",
            MsTodoState::Starting => "starting",
            MsTodoState::Waiting => "waiting",
            MsTodoState::Listing => "listing",
            MsTodoState::Choosing => "choosing",
            MsTodoState::Downloading => "downloading",
            MsTodoState::Error => "error",
        }
    }
}

/// One selectable OneNote notebook row (`MsTodoImport::notebooks`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneNoteNotebookItem {
    pub id: String,
    pub name: String,
    pub checked: bool,
}

/// Files ready to hand over to [`ImportController::set_input`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedImport {
    pub importer_id: String,
    pub source_name: String,
    pub files: Vec<InputFile>,
    pub warnings: Vec<String>,
}

/// Timer kind requested by [`MsTodoImport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsTodoTimerSource {
    Login,
    TodoDownload,
}

/// One timer requested from the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsTodoTimer {
    pub source: MsTodoTimerSource,
    pub ticket: u64,
    pub delay_ms: u64,
}

/// Events emitted by [`MsTodoImport`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MsTodoEvent {
    ClientIdChanged,
    AuthorityChanged,
    ValidationChanged,
    ServiceChanged,
    StateChanged,
    ProgressChanged,
    CodeChanged,
    SecondsLeftChanged,
    NotebooksChanged,
    StartCountdown,
    StopCountdown,
    CopyToClipboard(String),
    Downloaded(DownloadedImport),
}

/// Shared state touched by `OneNoteDownload` callbacks.
struct OneNoteSink {
    notebooks: Option<Vec<OneNoteNotebook>>,
    progress: Vec<(usize, usize, String)>,
    finished: Option<(Vec<InputFile>, Vec<String>)>,
    failed: Option<(String, String)>,
}

impl Default for OneNoteSink {
    fn default() -> Self {
        Self {
            notebooks: None,
            progress: Vec::new(),
            finished: None,
            failed: None,
        }
    }
}

/// Controller for Microsoft To Do and OneNote imports (`MsTodoImport`).
pub struct MsTodoImport {
    http: Rc<dyn Http>,
    clock: Arc<dyn Clock>,
    service: MsService,
    client_id: String,
    authority: String,
    show_errors: bool,
    state: MsTodoState,
    error_code: String,
    error_text: String,
    progress_text: String,
    user_code: String,
    verification_url: String,
    seconds_left: i32,
    time_unit_ms: i64,
    token: String,
    _secret: Option<ScopedSecret<'static>>,
    notebooks: Vec<OneNoteNotebookItem>,
    login: DeviceCodeLogin,
    download: TodoDownload,
    onenote: OneNoteDownload,
    onenote_sink: Rc<RefCell<OneNoteSink>>,
    timers: Vec<MsTodoTimer>,
    events: Vec<MsTodoEvent>,
}

impl std::fmt::Debug for MsTodoImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MsTodoImport")
            .field("service", &self.service)
            .field("state", &self.state)
            .field("client_id", &self.client_id)
            .field("authority", &self.authority)
            .finish_non_exhaustive()
    }
}

impl MsTodoImport {
    pub fn new(http: Rc<dyn Http>, cloud_host: CloudHost, clock: Arc<dyn Clock>) -> Self {
        let onenote_sink = Rc::new(RefCell::new(OneNoteSink::default()));
        let onenote = Self::make_onenote(cloud_host, Rc::clone(&onenote_sink));
        Self {
            http,
            clock: Arc::clone(&clock),
            service: MsService::MsTodo,
            client_id: String::new(),
            authority: DEFAULT_AUTHORITY.to_owned(),
            show_errors: false,
            state: MsTodoState::Idle,
            error_code: String::new(),
            error_text: String::new(),
            progress_text: String::new(),
            user_code: String::new(),
            verification_url: String::new(),
            seconds_left: 0,
            time_unit_ms: 1000,
            token: String::new(),
            _secret: None,
            notebooks: Vec::new(),
            login: DeviceCodeLogin::new(Arc::clone(&clock)),
            download: TodoDownload::new(clock),
            onenote,
            onenote_sink,
            timers: Vec::new(),
            events: Vec::new(),
        }
    }

    fn make_onenote(cloud_host: CloudHost, sink: Rc<RefCell<OneNoteSink>>) -> OneNoteDownload {
        let dl = OneNoteDownload::new(cloud_host);
        {
            let s = Rc::clone(&sink);
            dl.on_notebooks_listed(move |list| {
                s.borrow_mut().notebooks = Some(list.to_vec());
            });
        }
        {
            let s = Rc::clone(&sink);
            dl.on_progress(move |done, total, what| {
                s.borrow_mut().progress.push((done, total, what.to_owned()));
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
            dl.on_failed(move |code, message| {
                s.borrow_mut().failed = Some((code.to_owned(), message.to_owned()));
            });
        }
        dl
    }

    /// Replace the HTTP and cloud transports (cancels any active flow).
    pub fn set_transport(&mut self, http: Rc<dyn Http>, cloud_host: CloudHost) {
        self.cancel();
        self.http = http;
        self.login = DeviceCodeLogin::new(Arc::clone(&self.clock));
        self.download = TodoDownload::new(Arc::clone(&self.clock));
        self.onenote_sink = Rc::new(RefCell::new(OneNoteSink::default()));
        self.onenote = Self::make_onenote(cloud_host, Rc::clone(&self.onenote_sink));
        self.apply_time_unit();
    }

    /// Load persisted `clientId` and `authority` from `settings`.
    pub fn load_settings(&mut self, settings: &dyn IoSettingsHost) {
        let id = settings.ms_todo_client_id();
        let auth_raw = settings.ms_todo_authority();
        let auth = if auth_raw.is_empty() {
            DEFAULT_AUTHORITY.to_owned()
        } else {
            auth_raw
        };
        if id != self.client_id {
            self.client_id = id;
            self.events.push(MsTodoEvent::ClientIdChanged);
        }
        if auth != self.authority {
            self.authority = auth;
            self.events.push(MsTodoEvent::AuthorityChanged);
        }
        self.events.push(MsTodoEvent::ValidationChanged);
    }

    pub fn set_time_unit_ms(&mut self, ms: i64) {
        self.time_unit_ms = ms.max(1);
        self.apply_time_unit();
    }

    fn apply_time_unit(&mut self) {
        self.login.set_time_unit_ms(self.time_unit_ms);
        self.download.set_time_unit_ms(self.time_unit_ms);
        self.onenote
            .client()
            .set_time_unit_ms(i32::try_from(self.time_unit_ms).unwrap_or(i32::MAX));
    }

    // ---- properties ----------------------------------------------------------------------------

    pub fn service(&self) -> MsService {
        self.service
    }

    pub fn set_service(&mut self, service: MsService) {
        if self.service == service {
            return;
        }
        self.cancel();
        self.service = service;
        self.events.push(MsTodoEvent::ServiceChanged);
    }

    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    pub fn set_client_id(&mut self, id: &str, settings: Option<&mut dyn IoSettingsHost>) {
        let trimmed = id.trim();
        if trimmed == self.client_id {
            return;
        }
        self.client_id = trimmed.to_owned();
        if let Some(s) = settings {
            s.set_ms_todo_client_id(&self.client_id);
        }
        self.events.push(MsTodoEvent::ClientIdChanged);
        self.events.push(MsTodoEvent::ValidationChanged);
    }

    pub fn authority(&self) -> &str {
        &self.authority
    }

    pub fn set_authority(&mut self, authority: &str, settings: Option<&mut dyn IoSettingsHost>) {
        let trimmed = authority.trim();
        if trimmed == self.authority {
            return;
        }
        self.authority = trimmed.to_owned();
        if let Some(s) = settings {
            s.set_ms_todo_authority(&self.authority);
        }
        self.events.push(MsTodoEvent::AuthorityChanged);
        self.events.push(MsTodoEvent::ValidationChanged);
    }

    pub fn default_authority() -> &'static str {
        DEFAULT_AUTHORITY
    }

    pub fn show_errors(&self) -> bool {
        self.show_errors
    }

    pub fn set_show_errors(&mut self, on: bool) {
        if self.show_errors == on {
            return;
        }
        self.show_errors = on;
        self.events.push(MsTodoEvent::ValidationChanged);
    }

    pub fn client_id_error(&self) -> String {
        if self.show_errors {
            validate_client_id(&self.client_id)
        } else {
            String::new()
        }
    }

    pub fn authority_error(&self) -> String {
        if self.show_errors {
            validate_authority(&self.authority)
        } else {
            String::new()
        }
    }

    pub fn state(&self) -> MsTodoState {
        self.state
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.state,
            MsTodoState::Starting
                | MsTodoState::Waiting
                | MsTodoState::Listing
                | MsTodoState::Choosing
                | MsTodoState::Downloading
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

    pub fn user_code(&self) -> &str {
        &self.user_code
    }

    pub fn verification_url(&self) -> &str {
        &self.verification_url
    }

    pub fn verification_text(&self) -> &str {
        self.verification_url
            .strip_prefix("https://")
            .unwrap_or(&self.verification_url)
    }

    pub fn seconds_left(&self) -> i32 {
        self.seconds_left
    }

    pub fn notebooks(&self) -> &[OneNoteNotebookItem] {
        &self.notebooks
    }

    pub fn checked_notebooks(&self) -> usize {
        self.notebooks.iter().filter(|n| n.checked).count()
    }

    pub fn set_notebook_checked(&mut self, id: &str, checked: bool) {
        if let Some(nb) = self.notebooks.iter_mut().find(|n| n.id == id)
            && nb.checked != checked
        {
            nb.checked = checked;
            self.events.push(MsTodoEvent::NotebooksChanged);
        }
    }

    pub fn take_events(&mut self) -> Vec<MsTodoEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn take_timers(&mut self) -> Vec<MsTodoTimer> {
        std::mem::take(&mut self.timers)
    }

    // ---- actions -------------------------------------------------------------------------------

    /// Cancel an active sign-in / download if the user switched to file input in `ImportController`.
    pub fn on_importer_state_changed(&mut self, importer_state: ImportState) {
        if self.busy() && importer_state != ImportState::Empty {
            self.cancel();
        }
    }

    pub fn sign_in(&mut self) {
        if self.busy() {
            return;
        }
        if !validate_client_id(&self.client_id).is_empty()
            || !validate_authority(&self.authority).is_empty()
        {
            self.set_show_errors(true);
            return;
        }
        self.set_show_errors(false);
        self.apply_time_unit();
        self.set_progress(tr!(
            "brulion::ioviews::MsTodoImport",
            "Asking Microsoft for a sign-in code…"
        ));
        self.set_state(MsTodoState::Starting, String::new(), String::new());
        let scope = match self.service {
            MsService::OneNote => NOTES_SCOPE,
            MsService::MsTodo => SCOPE,
        };
        self.login.set_scope(scope);
        self.login.start(&self.client_id, &self.authority);
        self.pump();
    }

    pub fn download_notebooks(&mut self) {
        if self.state != MsTodoState::Choosing {
            return;
        }
        let ids: Vec<String> = self
            .notebooks
            .iter()
            .filter(|n| n.checked)
            .map(|n| n.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        self.set_progress(tr!(
            "brulion::ioviews::MsTodoImport",
            "Downloading the notebooks…"
        ));
        self.set_state(MsTodoState::Downloading, String::new(), String::new());
        let token = std::mem::take(&mut self.token);
        self._secret = None;
        self.onenote.start(&token, &ids);
        self.pump();
    }

    pub fn cancel(&mut self) {
        self.login.cancel();
        self.download.cancel();
        self.onenote.cancel();
        *self.onenote_sink.borrow_mut() = OneNoteSink::default();
        self.token.clear();
        self._secret = None;
        self.timers.clear();
        if !self.notebooks.is_empty() {
            self.notebooks.clear();
            self.events.push(MsTodoEvent::NotebooksChanged);
        }
        self.set_code(String::new(), String::new(), 0);
        self.set_progress(String::new());
        self.set_state(MsTodoState::Idle, String::new(), String::new());
    }

    pub fn copy_code(&mut self) -> bool {
        if self.user_code.is_empty() {
            return false;
        }
        self.events
            .push(MsTodoEvent::CopyToClipboard(self.user_code.clone()));
        true
    }

    /// Tick the 1-second device-code expiry countdown.
    pub fn tick_countdown(&mut self) {
        if self.seconds_left <= 0 {
            self.events.push(MsTodoEvent::StopCountdown);
            return;
        }
        self.seconds_left -= 1;
        self.events.push(MsTodoEvent::SecondsLeftChanged);
    }

    /// Notify that a timer returned by [`Self::take_timers`] fired.
    pub fn timer_fired(&mut self, source: MsTodoTimerSource, ticket: u64) {
        match source {
            MsTodoTimerSource::Login => self.login.timer_fired(ticket),
            MsTodoTimerSource::TodoDownload => self.download.timer_fired(ticket),
        }
        self.pump();
    }

    /// Pump underlying state machines, drain their events, and collect newly requested timers.
    pub fn pump(&mut self) {
        self.login.pump(self.http.as_ref());
        for ev in self.login.take_events() {
            match ev {
                LoginEvent::CodeReady {
                    user_code,
                    verification_uri,
                    expires_in_seconds,
                } => {
                    self.set_code(user_code, verification_uri, expires_in_seconds);
                    self.set_progress(tr!(
                        "brulion::ioviews::MsTodoImport",
                        "Waiting for the sign-in…"
                    ));
                    self.set_state(MsTodoState::Waiting, String::new(), String::new());
                }
                LoginEvent::SignedIn { access_token } => {
                    self.set_code(String::new(), String::new(), 0);
                    if self.service == MsService::OneNote {
                        self._secret = Some(ScopedSecret::new(&access_token));
                        self.token = access_token.clone();
                        self.set_progress(tr!(
                            "brulion::ioviews::MsTodoImport",
                            "Signed in. Listing the notebooks…"
                        ));
                        self.set_state(MsTodoState::Listing, String::new(), String::new());
                        self.onenote.list_notebooks(&access_token);
                    } else {
                        self.set_progress(tr!(
                            "brulion::ioviews::MsTodoImport",
                            "Signed in. Downloading the lists…"
                        ));
                        self.set_state(MsTodoState::Downloading, String::new(), String::new());
                        self.download.start(&access_token);
                    }
                }
                LoginEvent::Failed { code, message } => {
                    self.set_code(String::new(), String::new(), 0);
                    self.set_state(MsTodoState::Error, code, message);
                }
            }
        }
        if let Some(Timer { ticket, delay_ms }) = self.login.take_timer() {
            self.timers.push(MsTodoTimer {
                source: MsTodoTimerSource::Login,
                ticket,
                delay_ms,
            });
        }

        self.download.pump(self.http.as_ref());
        for ev in self.download.take_events() {
            match ev {
                DownloadEvent::Progress {
                    lists_done,
                    lists,
                    tasks,
                } => {
                    let left = tr!(
                        "brulion::ioviews::MsTodoImport",
                        "Downloading the lists… %1 of %2",
                        lists_done,
                        lists
                    );
                    let right = plural(
                        "brulion::ioviews::MsTodoImport",
                        "%n task(s)",
                        i64::from(tasks),
                    );
                    self.set_progress(format!("{left} · {right}"));
                }
                DownloadEvent::Finished { bundle, warnings } => {
                    self.set_progress(String::new());
                    self.set_state(MsTodoState::Idle, String::new(), String::new());
                    self.events.push(MsTodoEvent::Downloaded(DownloadedImport {
                        importer_id: "mstodo".to_owned(),
                        source_name: "Microsoft To Do".to_owned(),
                        files: vec![InputFile::new("Microsoft To Do.json", bundle)],
                        warnings,
                    }));
                }
                DownloadEvent::Failed { code, message } => {
                    self.set_progress(String::new());
                    self.set_state(MsTodoState::Error, code, message);
                }
            }
        }
        for Timer { ticket, delay_ms } in self.download.take_timers() {
            self.timers.push(MsTodoTimer {
                source: MsTodoTimerSource::TodoDownload,
                ticket,
                delay_ms,
            });
        }

        self.drain_onenote_sink();
    }

    fn drain_onenote_sink(&mut self) {
        let (notebooks, progress, finished, failed) = {
            let mut s = self.onenote_sink.borrow_mut();
            (
                s.notebooks.take(),
                std::mem::take(&mut s.progress),
                s.finished.take(),
                s.failed.take(),
            )
        };
        if let Some(list) = notebooks {
            self.notebooks = list
                .into_iter()
                .map(|n| OneNoteNotebookItem {
                    id: n.id,
                    name: n.name,
                    checked: true,
                })
                .collect();
            self.events.push(MsTodoEvent::NotebooksChanged);
            self.set_progress(String::new());
            if self.notebooks.is_empty() {
                self.token.clear();
                self._secret = None;
                self.set_state(
                    MsTodoState::Error,
                    "no-notebooks".to_owned(),
                    tr!(
                        "brulion::ioviews::MsTodoImport",
                        "This account has no OneNote notebooks."
                    ),
                );
            } else {
                self.set_state(MsTodoState::Choosing, String::new(), String::new());
            }
        }
        for (done, total, what) in progress {
            let head = tr!(
                "brulion::ioviews::MsTodoImport",
                "Downloading the notebooks… %1 of %2",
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
        if let Some((files, warnings)) = finished {
            self.set_progress(String::new());
            self.set_state(MsTodoState::Idle, String::new(), String::new());
            self.notebooks.clear();
            self.events.push(MsTodoEvent::NotebooksChanged);
            self.events.push(MsTodoEvent::Downloaded(DownloadedImport {
                importer_id: "onenote".to_owned(),
                source_name: "OneNote".to_owned(),
                files,
                warnings,
            }));
        }
        if let Some((code, message)) = failed {
            self.token.clear();
            self._secret = None;
            self.set_progress(String::new());
            self.set_state(MsTodoState::Error, code, message);
        }
    }

    fn set_state(&mut self, state: MsTodoState, error_code: String, error_text: String) {
        if self.state == state && self.error_code == error_code && self.error_text == error_text {
            return;
        }
        self.state = state;
        self.error_code = error_code;
        self.error_text = error_text;
        self.events.push(MsTodoEvent::StateChanged);
    }

    fn set_progress(&mut self, text: String) {
        if self.progress_text == text {
            return;
        }
        self.progress_text = text;
        self.events.push(MsTodoEvent::ProgressChanged);
    }

    fn set_code(&mut self, code: String, url: String, seconds: i32) {
        self.user_code = code;
        self.verification_url = url;
        self.events.push(MsTodoEvent::CodeChanged);
        self.seconds_left = seconds;
        self.events.push(MsTodoEvent::SecondsLeftChanged);
        if seconds > 0 {
            self.events.push(MsTodoEvent::StartCountdown);
        } else {
            self.events.push(MsTodoEvent::StopCountdown);
        }
    }
}

/// Convenience helper: deliver a [`DownloadedImport`] into an [`ImportController`].
pub fn hand_over_download(
    downloaded: DownloadedImport,
    importer: &mut ImportController,
    workspace: Option<&dyn crate::host::WorkspaceHost>,
) {
    importer.set_importer_id(&downloaded.importer_id, workspace);
    importer.set_input(
        downloaded.files,
        &downloaded.source_name,
        downloaded.warnings,
        workspace,
    );
}
