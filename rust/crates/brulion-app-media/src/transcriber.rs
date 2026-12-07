//! On-device speech transcription queue and Whisper model manager
//! (`src/app/media/transcriber.h`, `transcriber.cpp`).
//!
//! Manages the catalog of Whisper models ([`brulion_speech::speech_models`]), downloads and
//! removals through [`brulion_ai::localfiles::LocalModelFiles`], user speech settings
//! (`speech/model`, `speech/language`, `speech/automatic`, `speech/live`, `speech/liveSlow`), the
//! FIFO transcription queue for note voice attachments and standalone dictation files, and live
//! streaming windows for [`crate::livetranscript::LiveTranscript`].
//!
//! No threads or async runtime are created inside this crate (docs/RUST.md R7):
//! [`Transcriber`] emits [`WorkerCommand`]s (`take_worker_commands()`) that the host executes on a
//! background worker owning a [`TranscriberWorker`], reporting progress and results back via
//! [`Transcriber::on_job_progress`], [`Transcriber::on_job_done`], [`Transcriber::on_live_done`],
//! and [`Transcriber::on_model_closed_for_remove`].

use std::collections::VecDeque;
use std::fmt;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use brulion_ai::LocalModel;
use brulion_ai::localfiles::{FileTransport, FilesEvent, LocalModelFiles, TransferId};
use brulion_host::Clock;
use brulion_media::{
    ParagraphRules, SPEECH_SAMPLE_RATE, TimedText, resample, transcript_paragraphs, transcript_text,
};
use brulion_speech::{
    Options as SpeechOptions, Params, Segment, SpeechRunner, Status, has_speech_runner,
    known_language, speech_models, spoken_segments, spoken_texts,
};
use brulion_tr::tr;

use crate::host::{MediaFs, SpeechSettings, format_data_size};

/// Default time the speech model stays loaded in memory after the last job (5 minutes).
pub const DEFAULT_IDLE_MS: u64 = 5 * 60 * 1000;

/// One model option for a UI segmented control (`Transcriber::choices()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    pub value: String,
    pub text: String,
}

/// Identifier of one live-transcription window request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LiveRequestId(pub u64);

/// Scoped guard for a live-transcription request: dropping it suppresses delivery of the
/// corresponding [`TranscriberEvent::LiveHeard`] event (equivalent to `QPointer<QObject>`).
#[derive(Debug)]
pub struct LiveGuard(Rc<()>);

impl LiveGuard {
    pub fn new() -> Self {
        Self(Rc::new(()))
    }

    pub fn weak(&self) -> LiveWeak {
        LiveWeak(Rc::downgrade(&self.0))
    }
}

impl Default for LiveGuard {
    fn default() -> Self {
        Self::new()
    }
}

/// Non-owning liveness probe created from [`LiveGuard::weak`].
#[derive(Debug, Clone)]
pub struct LiveWeak(Weak<()>);

impl LiveWeak {
    pub fn is_alive(&self) -> bool {
        self.0.strong_count() > 0
    }
}

/// Ticket returned by [`Transcriber::hear_live`] holding the request id and its cancel flag.
#[derive(Debug, Clone)]
pub struct LiveTicket {
    pub id: LiveRequestId,
    pub cancel: Arc<AtomicBool>,
}

/// Result of hearing one live window (`Transcriber::LiveHeard`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveHeard {
    pub ok: bool,
    /// Segments with timestamps relative to the window's start.
    pub segments: Vec<Segment>,
    /// Detected or requested language code (e.g. `"pl"`).
    pub language: String,
    pub elapsed_ms: i64,
    pub model_id: String,
    pub error: String,
}

/// Full-recording transcription job dispatched to [`TranscriberWorker`].
#[derive(Debug, Clone)]
pub struct WorkerJob {
    pub attachment: String,
    pub file: String,
    pub model_path: String,
    pub model_id: String,
    pub language: String,
    pub cancel: Arc<AtomicBool>,
}

/// Live-window transcription job dispatched to [`TranscriberWorker`].
#[derive(Debug, Clone)]
pub struct LiveWorkerJob {
    pub id: LiveRequestId,
    pub samples: Vec<f32>,
    pub rate: i32,
    pub model_path: String,
    pub model_id: String,
    pub language: String,
    pub cancel: Arc<AtomicBool>,
}

/// Outcome of [`TranscriberWorker::run_job`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkerResult {
    pub ok: bool,
    pub text: String,
    pub paragraphs: Vec<TimedText>,
    pub audio_ms: i64,
    pub error: String,
}

/// Commands queued by [`Transcriber`] for the host's worker thread (`TranscriberWorker`).
#[derive(Debug, Clone)]
pub enum WorkerCommand {
    Transcribe(WorkerJob),
    HearLive(LiveWorkerJob),
    /// Close any open recognizer first, then call [`Transcriber::on_model_closed_for_remove`].
    CloseAndRemoveModel {
        model: Box<LocalModel>,
    },
}

/// Signals emitted by [`Transcriber`] (drained with [`Transcriber::take_events`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriberEvent {
    ModelChanged,
    ModelsChanged,
    DownloadChanged,
    SettingsChanged,
    JobsChanged,
    LiveReadyChanged,
    /// A note voice attachment transcription finished (`error` is `""` when cancelled).
    Transcribed {
        attachment: String,
        page: String,
        ok: bool,
        text: String,
        error: String,
    },
    /// A standalone file (`transcribe_file`, e.g. dictation) transcription finished.
    Heard {
        file: String,
        ok: bool,
        text: String,
        error: String,
    },
    /// A live window finished and its [`LiveGuard`] is still alive.
    LiveHeard {
        id: LiveRequestId,
        heard: LiveHeard,
    },
}

/// Opens a [`SpeechRunner`] on the worker thread.
pub type SpeechOpener =
    Box<dyn FnMut(&SpeechOptions) -> Result<Box<dyn SpeechRunner>, String> + Send>;

/// Decodes an audio file into 16 kHz mono float samples on the worker thread.
pub type AudioDecoder = Box<
    dyn FnMut(&str, Option<&AtomicBool>, &mut dyn FnMut(i32)) -> Result<Vec<f32>, String> + Send,
>;

/// Writes a finished transcript into `page` under the block embedding `target` nearest to `line`.
/// Returns `false` if the note no longer contains the recording.
pub type Placer = Box<dyn FnMut(&str, &str, Option<usize>, &[TimedText], i64) -> bool>;

/// Maps a vault attachment path to its local filesystem path.
pub type FilePathResolver = Box<dyn Fn(&str) -> String>;

/// Worker-side progress callback (`stage`: `"decoding"` | `"loading"` | `"hearing"`, `progress` in
/// `[0.0, 1.0]`).
pub type WorkerProgress = Arc<dyn Fn(&str, f64) + Send + Sync>;

fn format_seconds(ms: i64) -> String {
    brulion_qt::number_f(ms as f64 / 1000.0, 1)
}

/// Worker-thread state holding the open Whisper recognizer across jobs until it sits idle for
/// `idle_ms` (`TranscriberWorker`).
pub struct TranscriberWorker {
    open: SpeechOpener,
    decode: AudioDecoder,
    clock: Arc<dyn Clock + Send + Sync>,
    runner: Option<Box<dyn SpeechRunner>>,
    open_path: String,
    idle_ms: u64,
    last_used_ms: Option<u64>,
}

impl fmt::Debug for TranscriberWorker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TranscriberWorker")
            .field("is_open", &self.runner.is_some())
            .field("open_path", &self.open_path)
            .field("idle_ms", &self.idle_ms)
            .finish_non_exhaustive()
    }
}

impl TranscriberWorker {
    pub fn new(
        open: SpeechOpener,
        decode: AudioDecoder,
        clock: Arc<dyn Clock + Send + Sync>,
        idle_ms: u64,
    ) -> Self {
        Self {
            open,
            decode,
            clock,
            runner: None,
            open_path: String::new(),
            idle_ms,
            last_used_ms: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.runner.is_some()
    }

    pub fn open_path(&self) -> &str {
        &self.open_path
    }

    /// Monotonic timestamp (ms) at which the loaded recognizer may be closed if no work arrives.
    pub fn idle_deadline_ms(&self) -> Option<u64> {
        self.runner.as_ref()?;
        self.last_used_ms.map(|t| t.saturating_add(self.idle_ms))
    }

    /// Closes the recognizer if it has been idle for at least `idle_ms`. Returns `true` if closed.
    pub fn check_idle(&mut self) -> bool {
        if let Some(deadline) = self.idle_deadline_ms()
            && self.clock.monotonic_ms() >= deadline
        {
            self.close();
            return true;
        }
        false
    }

    /// Releases the loaded recognizer from memory immediately.
    pub fn close(&mut self) {
        if self.runner.is_none() {
            return;
        }
        self.last_used_ms = None;
        log::info!(target: "brulion.speech", "the speech model left memory");
        self.runner = None;
        self.open_path.clear();
    }

    fn open_model(
        &mut self,
        model_path: &str,
        model_id: &str,
        on_opening: &mut dyn FnMut(),
    ) -> Result<(), String> {
        if self.runner.is_some() && self.open_path == model_path {
            return Ok(());
        }
        on_opening();
        self.close();
        let opts = SpeechOptions {
            model_path: model_path.to_owned(),
            ..SpeechOptions::default()
        };
        let started = self.clock.monotonic_ms();
        match (self.open)(&opts) {
            Ok(runner) => {
                let elapsed = self.clock.monotonic_ms().saturating_sub(started) as i64;
                log::info!(
                    target: "brulion.speech",
                    "{model_id} opened: {}, in {} s",
                    runner.device(),
                    format_seconds(elapsed)
                );
                self.runner = Some(runner);
                self.open_path = model_path.to_owned();
                Ok(())
            }
            Err(why) => {
                log::warn!(target: "brulion.speech", "cannot open {model_id}: {why}");
                Err(if why.is_empty() {
                    "the speech model cannot be opened".to_owned()
                } else {
                    why
                })
            }
        }
    }

    /// Runs one full-recording transcription job synchronously on the worker thread.
    pub fn run_job(&mut self, job: &WorkerJob, progress: WorkerProgress) -> WorkerResult {
        let mut result = WorkerResult::default();
        self.last_used_ms = None;
        let started = self.clock.monotonic_ms();
        progress("decoding", 0.0);
        let samples = {
            let p = Arc::clone(&progress);
            (self.decode)(&job.file, Some(&job.cancel), &mut move |percent| {
                p("decoding", f64::from(percent) / 100.0);
            })
        };
        if job.cancel.load(Ordering::Relaxed) {
            self.last_used_ms = Some(self.clock.monotonic_ms());
            return result;
        }
        let samples = match samples {
            Ok(s) => s,
            Err(err) => {
                result.error = err;
                self.last_used_ms = Some(self.clock.monotonic_ms());
                return result;
            }
        };
        let decoded_ms = self.clock.monotonic_ms().saturating_sub(started) as i64;
        if let Err(err) = self.open_model(&job.model_path, &job.model_id, &mut || {
            progress("loading", 0.0);
        }) {
            result.error = err;
            self.last_used_ms = Some(self.clock.monotonic_ms());
            return result;
        }
        let p = Arc::clone(&progress);
        let mut params = Params {
            language: job.language.clone(),
            cancel: Some(Arc::clone(&job.cancel)),
            progress: Some(Box::new(move |percent| {
                p("hearing", f64::from(percent) / 100.0);
            })),
            heard: None,
            live: false,
        };
        progress("hearing", 0.0);
        let heard = match self.runner.as_mut() {
            Some(runner) => runner.transcribe(&samples, &mut params),
            None => return result,
        };
        self.last_used_ms = Some(self.clock.monotonic_ms());
        if heard.status == Status::Cancelled || job.cancel.load(Ordering::Relaxed) {
            return result;
        }
        if heard.status != Status::Ok {
            result.error = heard.error;
            return result;
        }
        let spoken = spoken_segments(&heard.segments);
        let texts = spoken_texts(&spoken);
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        result.text = transcript_text(&refs);
        result.paragraphs = transcript_paragraphs(&spoken, &ParagraphRules::default());
        result.audio_ms = heard.audio_ms;
        result.ok = true;
        log::info!(
            target: "brulion.speech",
            "{} heard {} s of sound ({}) in {} s (decoded in {} s): {} characters",
            job.model_id,
            format_seconds(heard.audio_ms),
            heard.language,
            format_seconds(heard.elapsed_ms),
            format_seconds(decoded_ms),
            result.text.chars().count()
        );
        result
    }

    /// Runs one live-window transcription job synchronously on the worker thread.
    pub fn hear_live(&mut self, job: &LiveWorkerJob) -> LiveHeard {
        let mut result = LiveHeard {
            model_id: job.model_id.clone(),
            ..LiveHeard::default()
        };
        self.last_used_ms = None;
        if job.cancel.load(Ordering::Relaxed) {
            self.last_used_ms = Some(self.clock.monotonic_ms());
            return result;
        }
        if let Err(err) = self.open_model(&job.model_path, &job.model_id, &mut || {}) {
            result.error = err;
            self.last_used_ms = Some(self.clock.monotonic_ms());
            return result;
        }
        let speech = resample(&job.samples, job.rate, SPEECH_SAMPLE_RATE);
        let mut params = Params {
            language: job.language.clone(),
            cancel: Some(Arc::clone(&job.cancel)),
            progress: None,
            heard: None,
            live: true,
        };
        let heard = match self.runner.as_mut() {
            Some(runner) => runner.transcribe(&speech, &mut params),
            None => return result,
        };
        self.last_used_ms = Some(self.clock.monotonic_ms());
        if heard.status != Status::Ok || job.cancel.load(Ordering::Relaxed) {
            result.error = heard.error;
            return result;
        }
        result.ok = true;
        result.segments = heard.segments;
        result.language = heard.language;
        result.elapsed_ms = heard.elapsed_ms;
        log::debug!(
            target: "brulion.speech",
            "{} heard a window of {} s live ({} threads) in {} s",
            job.model_id,
            format_seconds(heard.audio_ms),
            heard.threads,
            format_seconds(heard.elapsed_ms)
        );
        result
    }
}

/// Configuration for [`Transcriber::new`].
pub struct TranscriberOptions {
    /// Directory where speech model files are stored.
    pub folder: String,
    /// Directories searched for the `brulion_speech` plugin library.
    pub plugin_dirs: Vec<String>,
    /// Model catalog (`empty` defaults to [`brulion_speech::speech_models`]).
    pub models: Vec<LocalModel>,
    /// Override for [`Transcriber::available`] (`Some(true)` when a custom worker opener is wired,
    /// `None` checks [`has_speech_runner`] over `plugin_dirs`).
    pub available_override: Option<bool>,
    pub idle_ms: u64,
    pub transport: Rc<dyn FileTransport>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub fs: Rc<dyn MediaFs>,
    pub settings: Box<dyn SpeechSettings>,
    /// Resolves a vault attachment path to a local filesystem path (`None` uses the path as-is).
    pub file_path: Option<FilePathResolver>,
}

impl fmt::Debug for TranscriberOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TranscriberOptions")
            .field("folder", &self.folder)
            .field("plugin_dirs", &self.plugin_dirs)
            .field("models", &self.models.len())
            .field("available_override", &self.available_override)
            .field("idle_ms", &self.idle_ms)
            .finish_non_exhaustive()
    }
}

struct QueuedJob {
    attachment: String,
    file: String,
    page: String,
    target: String,
    line: Option<usize>,
    cancel: Arc<AtomicBool>,
    place: bool,
    language: String,
}

/// Main-thread speech recognition controller (`brulion::media::Transcriber`).
pub struct Transcriber {
    models: Vec<LocalModel>,
    files: LocalModelFiles,
    available: bool,
    chosen: String,
    download_error: String,
    download_error_id: String,
    fs: Rc<dyn MediaFs>,
    settings: Box<dyn SpeechSettings>,
    file_path: Option<FilePathResolver>,
    place: Option<Placer>,
    jobs: VecDeque<QueuedJob>,
    running: bool,
    job_progress: f64,
    job_stage: String,
    live_busy: bool,
    live_cancel: Option<Arc<AtomicBool>>,
    live_pending: Option<(LiveRequestId, LiveWeak)>,
    next_live_id: u64,
    worker_commands: VecDeque<WorkerCommand>,
    events: VecDeque<TranscriberEvent>,
}

impl fmt::Debug for Transcriber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transcriber")
            .field("available", &self.available)
            .field("chosen", &self.chosen)
            .field("ready", &self.ready())
            .field("busy", &self.busy())
            .field("live_busy", &self.live_busy)
            .finish_non_exhaustive()
    }
}

impl Drop for Transcriber {
    fn drop(&mut self) {
        for job in &self.jobs {
            job.cancel.store(true, Ordering::SeqCst);
        }
        self.cancel_live();
    }
}

impl Transcriber {
    pub fn new(options: TranscriberOptions) -> Self {
        let models = if options.models.is_empty() {
            speech_models().to_vec()
        } else {
            options.models
        };
        let available = options
            .available_override
            .unwrap_or_else(|| has_speech_runner(&options.plugin_dirs));
        let mut files = LocalModelFiles::new(&options.folder, options.transport, options.clock);
        let mut chosen = models.first().map_or_else(String::new, |m| m.id.clone());
        let saved = options.settings.get_string("speech/model", "");
        if !saved.is_empty() && models.iter().any(|m| m.id == saved) {
            chosen = saved;
        }
        files.adopt(&models);
        let mut t = Self {
            models,
            files,
            available,
            chosen,
            download_error: String::new(),
            download_error_id: String::new(),
            fs: options.fs,
            settings: options.settings,
            file_path: options.file_path,
            place: None,
            jobs: VecDeque::new(),
            running: false,
            job_progress: 0.0,
            job_stage: String::new(),
            live_busy: false,
            live_cancel: None,
            live_pending: None,
            next_live_id: 1,
            worker_commands: VecDeque::new(),
            events: VecDeque::new(),
        };
        t.drain_file_events();
        t
    }

    pub fn take_events(&mut self) -> Vec<TranscriberEvent> {
        self.events.drain(..).collect()
    }

    pub fn take_worker_commands(&mut self) -> Vec<WorkerCommand> {
        self.worker_commands.drain(..).collect()
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn choices(&self) -> Vec<ModelChoice> {
        self.models
            .iter()
            .map(|m| ModelChoice {
                value: m.id.clone(),
                text: if m.label.is_empty() {
                    m.name.clone()
                } else {
                    m.label.clone()
                },
            })
            .collect()
    }

    fn model(&self, id: &str) -> Option<&LocalModel> {
        if id.is_empty() {
            return self.models.first();
        }
        self.models.iter().find(|m| m.id == id)
    }

    fn usable(&self) -> Option<&LocalModel> {
        if let Some(m) = self.model(&self.chosen)
            && self.files.has(m)
        {
            return Some(m);
        }
        self.models.iter().find(|m| self.files.has(m))
    }

    pub fn chosen(&self) -> &str {
        &self.chosen
    }

    pub fn set_chosen(&mut self, id: &str) {
        let m = self.model(id).or_else(|| self.model(""));
        let chosen = m.map_or_else(String::new, |m| m.id.clone());
        if chosen == self.chosen {
            return;
        }
        self.chosen = chosen.clone();
        self.settings.set_string("speech/model", &chosen);
        self.events.push_back(TranscriberEvent::ModelChanged);
        self.events.push_back(TranscriberEvent::LiveReadyChanged);
        self.events.push_back(TranscriberEvent::ModelsChanged);
        self.events.push_back(TranscriberEvent::DownloadChanged);
    }

    pub fn model_name(&self) -> &str {
        self.model(&self.chosen).map_or("", |m| m.name.as_str())
    }

    pub fn model_size(&self) -> String {
        self.model(&self.chosen)
            .map_or_else(String::new, |m| format_data_size(m.bytes()))
    }

    pub fn model_license(&self) -> &str {
        self.model(&self.chosen).map_or("", |m| m.license.as_str())
    }

    pub fn model_license_url(&self) -> &str {
        self.model(&self.chosen)
            .map_or("", |m| m.license_url.as_str())
    }

    pub fn model_page_url(&self) -> &str {
        self.model(&self.chosen).map_or("", |m| m.page_url.as_str())
    }

    pub fn model_here(&self) -> bool {
        self.model(&self.chosen).is_some_and(|m| self.files.has(m))
    }

    pub fn ready(&self) -> bool {
        self.available && self.usable().is_some()
    }

    pub fn downloading_chosen(&self) -> bool {
        self.model(&self.chosen)
            .is_some_and(|m| self.files.downloading() == m.id)
    }

    pub fn downloading_other(&self) -> bool {
        !self.files.downloading().is_empty() && !self.downloading_chosen()
    }

    pub fn progress(&self) -> f64 {
        if !self.downloading_chosen() {
            return 0.0;
        }
        let total = self.files.total();
        if total > 0 {
            self.files.received() as f64 / total as f64
        } else {
            0.0
        }
    }

    pub fn progress_text(&self) -> String {
        if !self.downloading_chosen() {
            return String::new();
        }
        tr!(
            "brulion::media::Transcriber",
            "%1 of %2",
            format_data_size(self.files.received()),
            format_data_size(self.files.total())
        )
    }

    pub fn checking(&self) -> bool {
        self.files.checking()
    }

    pub fn download_error(&self) -> &str {
        match self.model(&self.chosen) {
            Some(m) if m.id == self.download_error_id => &self.download_error,
            _ => "",
        }
    }

    pub fn language(&self) -> String {
        known_language(&self.settings.get_string("speech/language", "auto"))
    }

    pub fn set_language(&mut self, language: &str) {
        let value = known_language(language);
        if value == self.language() {
            return;
        }
        self.settings.set_string("speech/language", &value);
        self.events.push_back(TranscriberEvent::SettingsChanged);
        self.events.push_back(TranscriberEvent::LiveReadyChanged);
    }

    pub fn automatic(&self) -> bool {
        self.settings.get_bool("speech/automatic", true)
    }

    pub fn set_automatic(&mut self, on: bool) {
        if on == self.automatic() {
            return;
        }
        self.settings.set_bool("speech/automatic", on);
        self.events.push_back(TranscriberEvent::SettingsChanged);
        self.events.push_back(TranscriberEvent::LiveReadyChanged);
    }

    pub fn live(&self) -> bool {
        self.settings.get_bool("speech/live", true)
    }

    pub fn set_live(&mut self, on: bool) {
        if on == self.live() {
            return;
        }
        self.settings.set_bool("speech/live", on);
        self.events.push_back(TranscriberEvent::SettingsChanged);
        self.events.push_back(TranscriberEvent::LiveReadyChanged);
    }

    fn slow_models(&self) -> Vec<String> {
        self.settings.get_string_list("speech/liveSlow")
    }

    pub fn live_slow(&self) -> bool {
        let m = self.usable().or_else(|| self.model(&self.chosen));
        m.is_some_and(|m| self.slow_models().contains(&m.id))
    }

    pub fn live_ready(&self) -> bool {
        self.live() && self.ready() && !self.live_slow()
    }

    pub fn mark_live_slow(&mut self, model_id: &str) {
        let mut slow = self.slow_models();
        if model_id.is_empty() || slow.iter().any(|s| s == model_id) {
            return;
        }
        log::info!(
            target: "brulion.speech",
            "{model_id} hears too slowly on this device for text while recording"
        );
        slow.push(model_id.to_owned());
        self.settings.set_string_list("speech/liveSlow", &slow);
        self.events.push_back(TranscriberEvent::SettingsChanged);
        self.events.push_back(TranscriberEvent::LiveReadyChanged);
    }

    pub fn retry_live(&mut self) {
        let Some(id) = self
            .usable()
            .or_else(|| self.model(&self.chosen))
            .map(|m| m.id.clone())
        else {
            return;
        };
        let mut slow = self.slow_models();
        let before = slow.len();
        slow.retain(|s| s != &id);
        if slow.len() == before {
            return;
        }
        self.settings.set_string_list("speech/liveSlow", &slow);
        self.events.push_back(TranscriberEvent::SettingsChanged);
        self.events.push_back(TranscriberEvent::LiveReadyChanged);
    }

    pub fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    pub fn queue(&self) -> Vec<String> {
        self.jobs.iter().map(|j| j.attachment.clone()).collect()
    }

    pub fn job_progress(&self) -> f64 {
        self.job_progress
    }

    pub fn job_stage(&self) -> &str {
        &self.job_stage
    }

    pub fn set_placer(&mut self, place: Option<Placer>) {
        self.place = place;
    }

    pub fn download(&mut self) {
        let Some(model) = self.model(&self.chosen).cloned() else {
            return;
        };
        if !self.files.downloading().is_empty() {
            return;
        }
        self.download_error.clear();
        self.download_error_id.clear();
        self.files.download(&model);
        self.drain_file_events();
        self.events.push_back(TranscriberEvent::DownloadChanged);
    }

    pub fn cancel_download(&mut self) {
        self.files.cancel();
        self.drain_file_events();
    }

    /// Feeds network bytes for an active model download.
    pub fn on_download_data(&mut self, id: TransferId, status: u16, bytes: &[u8]) {
        self.files.on_data(id, status, bytes);
        self.drain_file_events();
    }

    /// Reports completion of an active model download request.
    pub fn on_download_finished(&mut self, id: TransferId, status: u16, error: Option<&str>) {
        self.files.on_finished(id, status, error);
        self.drain_file_events();
    }

    pub fn check_pending(&self) -> bool {
        self.files.check_pending()
    }

    pub fn step_check(&mut self) {
        self.files.step_check();
        self.drain_file_events();
    }

    /// Removes the chosen model's files. If a worker is active, cancels running jobs and asks the
    /// worker to close its recognizer first via [`WorkerCommand::CloseAndRemoveModel`].
    pub fn remove(&mut self) {
        let Some(removed) = self.model(&self.chosen).cloned() else {
            return;
        };
        for job in &self.jobs {
            job.cancel.store(true, Ordering::SeqCst);
        }
        if !self.available {
            self.files.remove(&removed, &self.models);
            self.drain_file_events();
            return;
        }
        self.worker_commands
            .push_back(WorkerCommand::CloseAndRemoveModel {
                model: Box::new(removed),
            });
    }

    /// Called on the main thread after the worker closed its recognizer for
    /// [`WorkerCommand::CloseAndRemoveModel`].
    pub fn on_model_closed_for_remove(&mut self, model: &LocalModel) {
        self.files.remove(model, &self.models);
        self.drain_file_events();
    }

    fn drain_file_events(&mut self) {
        for event in self.files.take_events() {
            match event {
                FilesEvent::Progress => {
                    self.events.push_back(TranscriberEvent::DownloadChanged);
                }
                FilesEvent::Changed => {
                    self.events.push_back(TranscriberEvent::ModelsChanged);
                    self.events.push_back(TranscriberEvent::LiveReadyChanged);
                }
                FilesEvent::Finished { id, ok, error } => {
                    if ok {
                        log::info!(target: "brulion.speech", "{id} downloaded");
                    } else if !error.is_empty() {
                        log::warn!(target: "brulion.speech", "{id} download failed: {error}");
                    }
                    self.download_error = if ok { String::new() } else { error };
                    self.download_error_id = id;
                    self.events.push_back(TranscriberEvent::DownloadChanged);
                    self.events.push_back(TranscriberEvent::ModelsChanged);
                    self.events.push_back(TranscriberEvent::LiveReadyChanged);
                }
            }
        }
    }

    pub fn is_queued(&self, attachment: &str) -> bool {
        self.jobs.iter().any(|j| j.attachment == attachment)
    }

    /// Queues transcription of a note attachment (`attachment` vault path) to be placed under
    /// `target` nearest to `line` in `page`.
    pub fn transcribe(
        &mut self,
        attachment: &str,
        page: &str,
        target: &str,
        line: Option<usize>,
    ) -> bool {
        let file = self
            .file_path
            .as_ref()
            .map_or_else(|| attachment.to_owned(), |resolver| resolver(attachment));
        if !self.available
            || self.usable().is_none()
            || attachment.is_empty()
            || self.is_queued(attachment)
            || !self.fs.is_file(&file)
        {
            return false;
        }
        self.jobs.push_back(QueuedJob {
            attachment: attachment.to_owned(),
            file,
            page: page.to_owned(),
            target: target.to_owned(),
            line,
            cancel: Arc::new(AtomicBool::new(false)),
            place: true,
            language: String::new(),
        });
        self.events.push_back(TranscriberEvent::JobsChanged);
        self.start_next();
        true
    }

    /// Queues transcription of a standalone audio file (for dictation: emits
    /// [`TranscriberEvent::Heard`], places nothing into any note).
    pub fn transcribe_file(&mut self, file: &str, language: &str) -> bool {
        if !self.available
            || self.usable().is_none()
            || file.is_empty()
            || self.is_queued(file)
            || !self.fs.is_file(file)
        {
            return false;
        }
        self.jobs.push_back(QueuedJob {
            attachment: file.to_owned(),
            file: file.to_owned(),
            page: String::new(),
            target: String::new(),
            line: None,
            cancel: Arc::new(AtomicBool::new(false)),
            place: false,
            language: language.to_owned(),
        });
        self.events.push_back(TranscriberEvent::JobsChanged);
        self.start_next();
        true
    }

    /// Cancels a queued or active transcription job. Waiting jobs are dropped immediately; the
    /// active job stops once the worker observes its cancel flag.
    pub fn cancel(&mut self, attachment: &str) {
        let Some(index) = self.jobs.iter().position(|j| j.attachment == attachment) else {
            return;
        };
        self.jobs[index].cancel.store(true, Ordering::SeqCst);
        if index > 0 || !self.running {
            let job = self.jobs.remove(index).expect("index in bounds");
            self.events.push_back(TranscriberEvent::JobsChanged);
            if job.place {
                self.events.push_back(TranscriberEvent::Transcribed {
                    attachment: attachment.to_owned(),
                    page: String::new(),
                    ok: false,
                    text: String::new(),
                    error: String::new(),
                });
            } else {
                self.events.push_back(TranscriberEvent::Heard {
                    file: job.file,
                    ok: false,
                    text: String::new(),
                    error: String::new(),
                });
            }
        }
    }

    /// Queues a fast live-transcription window on the worker thread. Returns `None` when live
    /// transcription is not ready, a full transcription is queued/running, or another live window
    /// is already in flight.
    pub fn hear_live(
        &mut self,
        samples: Vec<f32>,
        rate: i32,
        language: &str,
        context: LiveWeak,
    ) -> Option<LiveTicket> {
        if !self.live_ready()
            || self.live_busy
            || !self.jobs.is_empty()
            || samples.is_empty()
            || rate <= 0
        {
            return None;
        }
        let m = self.usable()?;
        let model_path = self.files.path_of(&m.file);
        let model_id = m.id.clone();
        let lang = known_language(language);
        let id = LiveRequestId(self.next_live_id);
        self.next_live_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        self.live_busy = true;
        self.live_cancel = Some(Arc::clone(&cancel));
        self.live_pending = Some((id, context));
        self.worker_commands
            .push_back(WorkerCommand::HearLive(LiveWorkerJob {
                id,
                samples,
                rate,
                model_path,
                model_id,
                language: lang,
                cancel: Arc::clone(&cancel),
            }));
        Some(LiveTicket { id, cancel })
    }

    /// Signals the in-flight live window (if any) to stop early.
    pub fn cancel_live(&mut self) {
        if let Some(cancel) = &self.live_cancel {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn hearing_live(&self) -> bool {
        self.live_busy
    }

    /// Delivers the worker's completion of a [`WorkerCommand::HearLive`] job.
    pub fn on_live_done(&mut self, id: LiveRequestId, heard: LiveHeard) {
        self.live_busy = false;
        self.live_cancel = None;
        let deliver = self
            .live_pending
            .take()
            .is_some_and(|(expected, ctx)| expected == id && ctx.is_alive());
        if deliver {
            self.events
                .push_back(TranscriberEvent::LiveHeard { id, heard });
        }
        self.start_next();
    }

    /// Delivers a progress update from [`TranscriberWorker::run_job`] (throttled to 1% steps).
    pub fn on_job_progress(&mut self, stage: &str, progress: f64) {
        if !self.running {
            return;
        }
        if stage == self.job_stage && (progress - self.job_progress).abs() < 0.01 && progress < 1.0
        {
            return;
        }
        self.job_stage = stage.to_owned();
        self.job_progress = progress;
        self.events.push_back(TranscriberEvent::JobsChanged);
    }

    /// Delivers the worker's completion of a [`WorkerCommand::Transcribe`] job.
    pub fn on_job_done(&mut self, attachment: &str, result: WorkerResult) {
        self.running = false;
        let job = if self
            .jobs
            .front()
            .is_some_and(|j| j.attachment == attachment)
        {
            self.jobs.pop_front()
        } else {
            None
        };
        self.job_progress = 0.0;
        self.job_stage.clear();
        self.events.push_back(TranscriberEvent::JobsChanged);

        if let Some(job) = job {
            let cancelled = job.cancel.load(Ordering::SeqCst);
            if cancelled {
                self.emit_done(&job, false, String::new(), String::new());
            } else if !result.ok {
                self.emit_done(&job, false, String::new(), result.error);
            } else if result.text.is_empty() {
                self.emit_done(
                    &job,
                    false,
                    String::new(),
                    tr!(
                        "brulion::media::Transcriber",
                        "No speech was heard in the recording."
                    ),
                );
            } else if !job.place {
                self.emit_done(&job, true, result.text, String::new());
            } else {
                let placed = self.place.as_mut().is_none_or(|place| {
                    place(
                        &job.page,
                        &job.target,
                        job.line,
                        &result.paragraphs,
                        result.audio_ms,
                    )
                });
                if !placed {
                    self.emit_done(
                        &job,
                        false,
                        result.text,
                        tr!(
                            "brulion::media::Transcriber",
                            "The note no longer has the recording."
                        ),
                    );
                } else {
                    self.emit_done(&job, true, result.text, String::new());
                }
            }
        }
        self.start_next();
    }

    fn emit_done(&mut self, job: &QueuedJob, ok: bool, text: String, error: String) {
        if job.place {
            self.events.push_back(TranscriberEvent::Transcribed {
                attachment: job.attachment.clone(),
                page: job.page.clone(),
                ok,
                text,
                error,
            });
        } else {
            self.events.push_back(TranscriberEvent::Heard {
                file: job.file.clone(),
                ok,
                text,
                error,
            });
        }
    }

    fn start_next(&mut self) {
        if self.running || self.jobs.is_empty() {
            return;
        }
        let Some((model_path, model_id)) = self
            .usable()
            .map(|m| (self.files.path_of(&m.file), m.id.clone()))
        else {
            let jobs = std::mem::take(&mut self.jobs);
            self.events.push_back(TranscriberEvent::JobsChanged);
            let msg = tr!(
                "brulion::media::Transcriber",
                "No speech model is on this device."
            );
            for job in jobs {
                self.emit_done(&job, false, String::new(), msg.clone());
            }
            return;
        };
        self.running = true;
        self.job_progress = 0.0;
        self.job_stage = "decoding".to_owned();
        self.events.push_back(TranscriberEvent::JobsChanged);
        let default_lang = self.language();
        let job = self.jobs.front().expect("non-empty queue");
        let language = if job.language.is_empty() {
            default_lang
        } else {
            known_language(&job.language)
        };
        self.worker_commands
            .push_back(WorkerCommand::Transcribe(WorkerJob {
                attachment: job.attachment.clone(),
                file: job.file.clone(),
                model_path,
                model_id,
                language,
                cancel: Arc::clone(&job.cancel),
            }));
    }
}
