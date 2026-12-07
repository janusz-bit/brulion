//! `localai.{h,cpp}`: local on-device GGUF model manager and [`brulion_ai::LocalBackend`]
//! (`LocalAi`).
//!
//! Manages the built-in model catalog, file downloads through [`brulion_ai::localfiles::LocalModelFiles`],
//! user-supplied GGUF models and vision projectors (`own-models.json`), picture-model fallback,
//! idle unloading, Android foreground notification text ([`Notice`]), and queued worker jobs for
//! opening/answering/probing/copying models without blocking the UI thread.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Weak as SyncWeak};

use brulion_ai::ai::{DoneCallback, LocalBackend, PartialCallback, Reply, Request, Settings};
use brulion_ai::gguf::{device_memory, memory_needed, read_gguf};
use brulion_ai::local::{LocalModel, local_models};
use brulion_ai::localfiles::{FileTransport, FilesEvent, FreeSpace, LocalModelFiles, TransferId};
use brulion_ai::localfmt::{Prompt, format_name, has_images};
use brulion_ai::localrunner::{
    LocalRunner, Options as RunnerOptions, Params, RunResult, answer_locally, has_local_runner,
};
use brulion_ai::ownmodels::{
    OWN_MODELS_FILE, OwnModel, is_projector, local_model_of, own_model_from, read_own_models,
    write_own_models,
};
use brulion_host::Clock;
use brulion_qt::{clean_path, contains_ignoring_case, ends_with_ignoring_case, left, simplified};
use brulion_qurl::Url;
use brulion_tr::tr;

use crate::types::format_data_size;

/// Default maximum context tokens on this device (`LocalAi::ContextTokens`).
pub const CONTEXT_TOKENS: i32 = 16384;
/// Default idle timeout before unloading an open model from memory (`Options::idleMs`).
pub const DEFAULT_IDLE_MS: u64 = 10 * 60 * 1000;
/// Former default model kept by [`LocalAi::kept_choice`] when already downloaded.
pub const DEFAULT_FORMER_DEFAULT: &str = "lfm3-vl-2b";

/// Opens a [`LocalRunner`] for `options`.
pub type Opener = Arc<dyn Fn(&RunnerOptions) -> Result<Box<dyn LocalRunner>, String> + Send + Sync>;
/// Checks whether the runner can load a GGUF file at `path`.
pub type Prober = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;
/// Queries available disk space in bytes for a folder (`None` if unknown).
pub type FreeSpaceFn = Arc<dyn Fn(&Path) -> Option<i64> + Send + Sync>;

/// Construction options for [`LocalAi`] (`LocalAi::Options`).
pub struct LocalAiOptions {
    pub folder: String,
    pub state_folder: String,
    pub spin_wait: bool,
    pub plugin_dirs: Vec<String>,
    pub models: Vec<LocalModel>,
    pub open: Option<Opener>,
    pub probe: Option<Prober>,
    pub idle_ms: u64,
    pub former_default: String,
    pub copy_files: bool,
    /// Device RAM in bytes (`< 0`: read from `/proc/meminfo`; `0`: unknown / no limit).
    pub memory: i64,
    /// Free disk space oracle for downloads and own-model copies (optional).
    pub free_space: Option<FreeSpaceFn>,
}

impl std::fmt::Debug for LocalAiOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalAiOptions")
            .field("folder", &self.folder)
            .field("state_folder", &self.state_folder)
            .field("spin_wait", &self.spin_wait)
            .field("idle_ms", &self.idle_ms)
            .field("former_default", &self.former_default)
            .field("copy_files", &self.copy_files)
            .field("memory", &self.memory)
            .finish_non_exhaustive()
    }
}

impl Default for LocalAiOptions {
    fn default() -> Self {
        Self {
            folder: String::new(),
            state_folder: String::new(),
            spin_wait: false,
            plugin_dirs: Vec::new(),
            models: Vec::new(),
            open: None,
            probe: None,
            idle_ms: DEFAULT_IDLE_MS,
            former_default: DEFAULT_FORMER_DEFAULT.to_owned(),
            copy_files: false,
            memory: -1,
            free_space: None,
        }
    }
}

/// Foreground notification status (e.g. Android service notification, `LocalAi::Notice`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub text: String,
    /// `0..=100`, or `-1` for an indeterminate / absent progress bar.
    pub progress: i32,
}

impl Default for Notice {
    fn default() -> Self {
        Self {
            title: String::new(),
            text: String::new(),
            progress: -1,
        }
    }
}

impl Notice {
    pub fn is_empty(&self) -> bool {
        self.title.is_empty()
    }
}

/// One model choice entry (`LocalAi::choices`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelChoice {
    pub value: String,
    pub text: String,
}

/// One user-added model entry (`LocalAi::ownModelsList`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OwnModelRow {
    pub id: String,
    pub name: String,
    pub details: String,
    pub path: String,
    pub sees: bool,
    pub here: bool,
    pub chosen: bool,
}

/// Events emitted by [`LocalAi`] (the C++ signals).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalAiEvent {
    ModelChanged,
    ModelsChanged,
    OwnModelsChanged,
    DownloadChanged,
    DownloadFinished { id: String, ok: bool, error: String },
    BusyChanged,
    AddingChanged,
    WorkingChanged,
    NoticeChanged,
    OwnModelAdded(String),
    OwnModelRemoved(String),
}

/// Image token budget for a given context length (`LocalAi::imageTokensFor`).
pub fn image_tokens_for(context_tokens: i32) -> i32 {
    (context_tokens / 8).clamp(256, 1024)
}

/// Sanitizes a file name for copying into the own-models folder (`safeName`).
pub fn safe_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    if !ends_with_ignoring_case(&out, ".gguf") {
        out.push_str(".gguf");
    }
    let chars: Vec<char> = out.chars().collect();
    if chars.len() > 120 {
        chars[chars.len() - 120..].iter().collect()
    } else {
        out
    }
}

fn size_text(bytes: i64) -> String {
    format_data_size(bytes, 1)
}

fn complete_base_name(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.rfind('.').map_or(file, |dot| &file[..dot]).to_owned()
}

fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned()
}

fn create_separated_list(items: &[String]) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        n => format!("{}, and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

fn details_of(o: &OwnModel) -> String {
    let mut name = o.name.clone();
    if !o.size_label.is_empty() && !contains_ignoring_case(&name, &o.size_label) {
        name.push(' ');
        name.push_str(&o.size_label);
    }
    let mut parts = vec![name];
    if !o.quantization.is_empty() {
        parts.push(o.quantization.clone());
    }
    parts.push(size_text(o.bytes + o.projector_bytes));
    if o.context_length > 0 {
        parts.push(tr!(
            "brulion::shell::LocalAi",
            "context %1",
            o.context_length
        ));
    }
    let family = format_name(&o.format);
    if !family.is_empty() {
        parts.push(family.to_owned());
    }
    parts.join(" · ")
}

/// Shared progress / cancellation state for an own-model addition (`LocalAiAdding`).
struct AddingJob {
    id: u64,
    projector: bool,
    source: String,
    name: String,
    folder: String,
    target: String,
    memory: i64,
    context_tokens: i32,
    cancel: AtomicBool,
    probing: AtomicBool,
    done: AtomicI64,
    total: AtomicI64,
    free_space: Option<FreeSpaceFn>,
}

impl std::fmt::Debug for AddingJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AddingJob")
            .field("id", &self.id)
            .field("projector", &self.projector)
            .field("name", &self.name)
            .field("probing", &self.probing.load(Ordering::SeqCst))
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct AddCopyOutcome {
    projector: bool,
    target: String,
    error: String,
    model: OwnModel,
    path: String,
    bytes: i64,
    copied: bool,
}

fn run_adding_copy(job: &AddingJob) -> AddCopyOutcome {
    let mut out = AddCopyOutcome {
        projector: job.projector,
        target: job.target.clone(),
        error: String::new(),
        model: OwnModel::default(),
        path: String::new(),
        bytes: 0,
        copied: false,
    };
    let mut input = match File::open(&job.source) {
        Ok(f) => f,
        Err(e) => {
            out.error = tr!(
                "brulion::shell::LocalAi",
                "The file cannot be read (%1).",
                e
            );
            return out;
        }
    };
    let file_bytes = input.metadata().map(|m| m.len() as i64).unwrap_or(0);
    let info = read_gguf(&mut input, file_bytes);
    if job.projector {
        if let Err(why) = is_projector(&info) {
            out.error = why;
            return out;
        }
    } else {
        let mut model = match own_model_from(&job.source, &info, "") {
            Ok(m) => m,
            Err(why) => {
                out.error = why;
                return out;
            }
        };
        let context = if model.context_length > 0 {
            model.context_length.clamp(2048, job.context_tokens)
        } else {
            job.context_tokens
        };
        model.memory = memory_needed(&info, context);
        if job.memory > 0 && model.memory > job.memory * 85 / 100 {
            out.error = tr!(
                "brulion::shell::LocalAi",
                "It needs some %1 of memory, and this device has %2: too much for it.",
                size_text(model.memory),
                size_text(job.memory)
            );
            return out;
        }
        if model.name == complete_base_name(&job.source) && !job.name.is_empty() {
            model.name = left(&complete_base_name(&job.name), 80).to_owned();
        }
        out.model = model;
    }
    out.bytes = info.file_bytes;
    out.path = std::fs::canonicalize(&job.source)
        .map(|p| clean_path(&p.to_string_lossy()))
        .unwrap_or_else(|_| clean_path(&job.source));

    if job.folder.is_empty() {
        return out;
    }

    if std::fs::create_dir_all(&job.folder).is_err() {
        out.error = tr!(
            "brulion::shell::LocalAi",
            "The models folder cannot be made."
        );
        return out;
    }
    const SPARE: i64 = 64 * 1024 * 1024;
    if let Some(free) = job
        .free_space
        .as_ref()
        .and_then(|f| f(Path::new(&job.folder)))
        && free >= 0
        && free < info.file_bytes + SPARE
    {
        out.error = tr!(
            "brulion::shell::LocalAi",
            "Not enough free space: it takes %1, and %2 is free.",
            size_text(info.file_bytes),
            size_text((free - SPARE).max(0))
        );
        return out;
    }
    let id = if job.projector {
        job.target.as_str()
    } else {
        out.model.id.as_str()
    };
    let name = if job.name.is_empty() {
        "model"
    } else {
        job.name.as_str()
    };
    let target = format!("{}/{}-{}", job.folder, id, safe_name(name));
    let part = format!("{target}.part");
    drop(input);
    let mut reader = match File::open(&job.source) {
        Ok(f) => f,
        Err(e) => {
            out.error = tr!(
                "brulion::shell::LocalAi",
                "The file cannot be copied (%1).",
                e
            );
            return out;
        }
    };
    let mut writer = match OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&part)
    {
        Ok(f) => f,
        Err(e) => {
            out.error = tr!(
                "brulion::shell::LocalAi",
                "The file cannot be copied (%1).",
                e
            );
            return out;
        }
    };
    job.total.store(info.file_bytes, Ordering::SeqCst);
    let mut buf = vec![0u8; 4 * 1024 * 1024];
    while !job.cancel.load(Ordering::SeqCst) {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = writer.write_all(&buf[..n]) {
                    out.error = tr!("brulion::shell::LocalAi", "The copy broke off (%1).", e);
                    break;
                }
                job.done.fetch_add(n as i64, Ordering::SeqCst);
            }
            Err(e) => {
                out.error = tr!("brulion::shell::LocalAi", "The copy broke off (%1).", e);
                break;
            }
        }
    }
    drop(writer);
    if job.cancel.load(Ordering::SeqCst)
        || !out.error.is_empty()
        || job.done.load(Ordering::SeqCst) != info.file_bytes
    {
        if out.error.is_empty() && !job.cancel.load(Ordering::SeqCst) {
            out.error = tr!(
                "brulion::shell::LocalAi",
                "The copy broke off: the file is shorter than it says."
            );
        }
        let _ = std::fs::remove_file(&part);
        return out;
    }
    let _ = std::fs::remove_file(&target);
    if std::fs::rename(&part, &target).is_err() {
        out.error = tr!(
            "brulion::shell::LocalAi",
            "The copy cannot be given its name."
        );
        let _ = std::fs::remove_file(&part);
        return out;
    }
    out.path = target;
    out.copied = true;
    out
}

/// Holds the currently loaded [`LocalRunner`] (can be driven from a worker thread or inline).
struct WorkerInner {
    open: Option<Opener>,
    runner: Option<Box<dyn LocalRunner>>,
    open_id: String,
}

impl WorkerInner {
    fn close(&mut self, id: &str) {
        if self.runner.is_none() || (!id.is_empty() && id != self.open_id) {
            return;
        }
        self.runner = None;
        self.open_id.clear();
    }

    fn answer(
        &mut self,
        model: &LocalModel,
        options: &RunnerOptions,
        request: Request,
        stopped: Arc<AtomicBool>,
        partial: Option<PartialCallback>,
    ) -> Reply {
        if stopped.load(Ordering::SeqCst) {
            return Reply::failed("stopped");
        }
        if self.runner.is_none() || self.open_id != model.id {
            self.close("");
            let Some(open) = &self.open else {
                return Reply::failed("the model cannot be opened");
            };
            match open(options) {
                Ok(runner) => {
                    self.runner = Some(runner);
                    self.open_id = model.id.clone();
                }
                Err(err) => {
                    return Reply::failed(if err.is_empty() {
                        "the model cannot be opened".to_owned()
                    } else {
                        err
                    });
                }
            }
        }
        let mut run = RunResult::default();
        match self.runner.as_mut() {
            Some(runner) => {
                let mut runner_ref = RunnerRef(runner.as_mut());
                answer_locally(
                    Some(&mut runner_ref),
                    model,
                    request,
                    Some(stopped),
                    Some(&mut run),
                    partial,
                )
            }
            None => answer_locally(None, model, request, Some(stopped), Some(&mut run), partial),
        }
    }
}

/// Re-borrows a `'static` runner trait object under a shorter local lifetime for `answer_locally`.
struct RunnerRef<'r>(&'r mut (dyn LocalRunner + 'static));

impl LocalRunner for RunnerRef<'_> {
    fn context_tokens(&self) -> i32 {
        self.0.context_tokens()
    }

    fn sees(&self) -> bool {
        self.0.sees()
    }

    fn device(&self) -> String {
        self.0.device()
    }

    fn generate(&mut self, prompt: &Prompt, params: Params) -> RunResult {
        self.0.generate(prompt, params)
    }
}

struct DeferredReplyWork {
    done: DoneCallback,
    reply: Reply,
}

struct AnswerWork {
    model: LocalModel,
    options: RunnerOptions,
    request: Request,
    stopped: Arc<AtomicBool>,
    partial: Option<PartialCallback>,
    done: DoneCallback,
}

struct CloseModelWork {
    id: String,
    clear_state_dir: Option<String>,
    then_remove_catalog: Option<LocalModel>,
    then_forget_own: Option<String>,
}

struct ProbeOwnWork {
    job: Arc<AddingJob>,
    outcome: AddCopyOutcome,
}

enum WorkItem {
    DeferredReply(Box<DeferredReplyWork>),
    Answer(Box<AnswerWork>),
    CloseModel(Box<CloseModelWork>),
    AddCopy(Arc<AddingJob>),
    ProbeOwn(Box<ProbeOwnWork>),
}

struct State {
    models: Vec<LocalModel>,
    own: Vec<OwnModel>,
    own_models: Vec<LocalModel>,
    files: LocalModelFiles,
    clock: Arc<dyn Clock + Send + Sync>,
    state_folder: String,
    spin_wait: bool,
    available: bool,
    copy_files: bool,
    memory: i64,
    context_tokens: i32,
    former_default: String,
    idle_ms: u64,
    idle_at_ms: Option<u64>,
    chosen: String,
    download_error: String,
    download_error_id: String,
    pending: i32,
    stops: Vec<SyncWeak<AtomicBool>>,
    adding: Option<Arc<AddingJob>>,
    next_add_id: u64,
    add_error: String,
    working: bool,
    free_space: Option<FreeSpaceFn>,
    probe: Option<Prober>,
    worker: Rc<RefCell<WorkerInner>>,
    work_queue: VecDeque<WorkItem>,
    events: Vec<LocalAiEvent>,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State")
            .field("chosen", &self.chosen)
            .field("available", &self.available)
            .field("pending", &self.pending)
            .field("working", &self.working)
            .finish_non_exhaustive()
    }
}

impl State {
    fn find(&self, id: &str) -> Option<&LocalModel> {
        if id.is_empty() {
            return self.models.first();
        }
        self.models
            .iter()
            .find(|m| m.id == id)
            .or_else(|| self.own_models.iter().find(|m| m.id == id))
    }

    fn own_entry(&self, id: &str) -> Option<&OwnModel> {
        self.own.iter().find(|m| m.id == id)
    }

    fn has(&self, id: &str) -> bool {
        let Some(m) = self.find(id) else {
            return false;
        };
        if m.own {
            Path::new(&m.file.path).is_file()
        } else {
            self.files.has(m)
        }
    }

    fn seer(&self, here: bool) -> Option<&LocalModel> {
        self.models
            .iter()
            .chain(self.own_models.iter())
            .find(|m| m.sees() && (!here || self.has(&m.id)))
    }

    fn context_tokens_of(&self, model: &LocalModel) -> i32 {
        if model.trained_context > 0 {
            self.context_tokens.min(model.trained_context.max(2048))
        } else {
            self.context_tokens
        }
    }

    fn own_folder(&self) -> String {
        format!("{}/own", self.files.folder())
    }

    fn load_own(&mut self) {
        let path = format!("{}/{OWN_MODELS_FILE}", self.files.folder());
        self.own = std::fs::read(&path)
            .map(|bytes| read_own_models(&bytes))
            .unwrap_or_default();
        self.own_models = self.own.iter().map(local_model_of).collect();
    }

    fn save_own(&self) {
        let _ = std::fs::create_dir_all(self.files.folder());
        let path = format!("{}/{OWN_MODELS_FILE}", self.files.folder());
        let _ = std::fs::write(path, write_own_models(&self.own));
    }

    fn emit_own_changed(&mut self) {
        self.own_models = self.own.iter().map(local_model_of).collect();
        self.events.push(LocalAiEvent::OwnModelsChanged);
        self.events.push(LocalAiEvent::ModelChanged);
        self.events.push(LocalAiEvent::ModelsChanged);
    }

    fn update_working_and_notice(&mut self) {
        let working =
            self.pending > 0 || !self.files.downloading().is_empty() || self.adding.is_some();
        if working != self.working {
            self.working = working;
            self.events.push(LocalAiEvent::WorkingChanged);
        }
        self.events.push(LocalAiEvent::NoticeChanged);
    }

    fn drain_file_events(&mut self) {
        for ev in self.files.take_events() {
            match ev {
                FilesEvent::Progress => {
                    self.events.push(LocalAiEvent::DownloadChanged);
                    self.update_working_and_notice();
                }
                FilesEvent::Changed => {
                    self.events.push(LocalAiEvent::ModelsChanged);
                }
                FilesEvent::Finished { id, ok, error } => {
                    self.download_error = if ok { String::new() } else { error.clone() };
                    self.download_error_id = id.clone();
                    self.events.push(LocalAiEvent::DownloadChanged);
                    self.events.push(LocalAiEvent::ModelsChanged);
                    self.events
                        .push(LocalAiEvent::DownloadFinished { id, ok, error });
                    self.update_working_and_notice();
                }
            }
        }
    }

    fn set_chosen(&mut self, id: &str) {
        let chosen = self
            .find(id)
            .or_else(|| self.find(""))
            .map(|m| m.id.clone())
            .unwrap_or_default();
        if chosen == self.chosen {
            return;
        }
        self.chosen = chosen;
        self.events.push(LocalAiEvent::ModelChanged);
        self.events.push(LocalAiEvent::ModelsChanged);
        self.events.push(LocalAiEvent::DownloadChanged);
        self.update_working_and_notice();
    }

    fn stop_all(&mut self) {
        for weak in self.stops.drain(..) {
            if let Some(flag) = weak.upgrade() {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }

    fn end_adding(&mut self, error: String) {
        self.adding = None;
        self.add_error = error;
        self.events.push(LocalAiEvent::AddingChanged);
        self.update_working_and_notice();
    }

    fn forget_own(&mut self, id: &str) {
        let Some(pos) = self.own.iter().position(|o| o.id == id) else {
            return;
        };
        let removed = self.own.remove(pos);
        if removed.copied {
            let _ = std::fs::remove_file(&removed.path);
            if !removed.projector.is_empty() {
                let _ = std::fs::remove_file(&removed.projector);
            }
        }
        self.save_own();
        if self.chosen == id {
            self.set_chosen("");
        }
        self.emit_own_changed();
        self.events
            .push(LocalAiEvent::OwnModelRemoved(id.to_owned()));
    }

    fn notice(&self) -> Notice {
        if self.pending > 0 {
            let name = self
                .find(&self.chosen)
                .map(|m| m.name.clone())
                .unwrap_or_default();
            return Notice {
                title: tr!(
                    "brulion::shell::LocalAi",
                    "The model on this device is answering…"
                ),
                text: name,
                progress: -1,
            };
        }
        if !self.files.downloading().is_empty() {
            let dl_id = self.files.downloading();
            let name = self.find(dl_id).map(|m| m.name.as_str()).unwrap_or(dl_id);
            if self.files.checking() {
                return Notice {
                    title: tr!("brulion::shell::LocalAi", "Checking %1…", name),
                    text: String::new(),
                    progress: -1,
                };
            }
            let total = self.files.total();
            let received = self.files.received();
            let percent = if total > 0 {
                (received * 100 / total) as i32
            } else {
                0
            };
            return Notice {
                title: tr!(
                    "brulion::shell::LocalAi",
                    "Downloading %1… %2 %",
                    name,
                    percent
                ),
                text: tr!(
                    "brulion::shell::LocalAi",
                    "%1 of %2",
                    size_text(received),
                    size_text(total)
                ),
                progress: percent,
            };
        }
        if let Some(job) = &self.adding {
            let total = job.total.load(Ordering::SeqCst);
            if total > 0 && !job.probing.load(Ordering::SeqCst) {
                let done = job.done.load(Ordering::SeqCst);
                let percent = (done * 100 / total) as i32;
                return Notice {
                    title: tr!(
                        "brulion::shell::LocalAi",
                        "Copying %1… %2 %",
                        job.name,
                        percent
                    ),
                    text: tr!(
                        "brulion::shell::LocalAi",
                        "%1 of %2",
                        size_text(done),
                        size_text(total)
                    ),
                    progress: percent,
                };
            }
            return Notice {
                title: tr!("brulion::shell::LocalAi", "Adding %1…", job.name),
                text: String::new(),
                progress: -1,
            };
        }
        Notice::default()
    }
}

/// On-device local AI controller implementing [`LocalBackend`] (`brulion::shell::LocalAi`).
#[derive(Debug)]
pub struct LocalAi {
    state: RefCell<State>,
}

impl Drop for LocalAi {
    fn drop(&mut self) {
        let mut s = self.state.borrow_mut();
        if let Some(job) = &s.adding {
            job.cancel.store(true, Ordering::SeqCst);
        }
        s.stop_all();
        s.worker.borrow_mut().close("");
    }
}

impl LocalAi {
    pub fn new(
        options: LocalAiOptions,
        transport: Rc<dyn FileTransport>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        let models = if options.models.is_empty() {
            local_models().to_vec()
        } else {
            options.models
        };
        let available = options.open.is_some() || has_local_runner(&options.plugin_dirs);
        let memory = if options.memory < 0 {
            device_memory(Path::new("/proc/meminfo"))
        } else {
            options.memory
        };
        let mut files = LocalModelFiles::new(&options.folder, transport, Arc::clone(&clock));
        if let Some(fs) = &options.free_space {
            let fs_clone = Arc::clone(fs);
            let boxed: FreeSpace = Box::new(move |p| fs_clone(p));
            files.set_free_space(Some(boxed));
        }
        files.adopt(&models);
        let chosen = models.first().map(|m| m.id.clone()).unwrap_or_default();
        let mut state = State {
            models,
            own: Vec::new(),
            own_models: Vec::new(),
            files,
            clock,
            state_folder: options.state_folder,
            spin_wait: options.spin_wait,
            available,
            copy_files: options.copy_files,
            memory,
            context_tokens: CONTEXT_TOKENS,
            former_default: options.former_default,
            idle_ms: options.idle_ms,
            idle_at_ms: None,
            chosen,
            download_error: String::new(),
            download_error_id: String::new(),
            pending: 0,
            stops: Vec::new(),
            adding: None,
            next_add_id: 0,
            add_error: String::new(),
            working: false,
            free_space: options.free_space,
            probe: options.probe,
            worker: Rc::new(RefCell::new(WorkerInner {
                open: options.open,
                runner: None,
                open_id: String::new(),
            })),
            work_queue: VecDeque::new(),
            events: Vec::new(),
        };
        state.load_own();
        Self {
            state: RefCell::new(state),
        }
    }

    pub fn available(&self) -> bool {
        self.state.borrow().available
    }

    pub fn chosen(&self) -> String {
        self.state.borrow().chosen.clone()
    }

    pub fn set_chosen(&self, id: &str) {
        self.state.borrow_mut().set_chosen(id);
    }

    pub fn choices(&self) -> Vec<ModelChoice> {
        self.state
            .borrow()
            .models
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

    pub fn kept_choice(&self) -> String {
        let s = self.state.borrow();
        if s.former_default.is_empty() {
            return String::new();
        }
        let Some(former) = s.find(&s.former_default) else {
            return String::new();
        };
        if s.find("").is_some_and(|def| def.id == former.id) {
            return String::new();
        }
        if s.has(&s.former_default) && !s.has("") {
            s.former_default.clone()
        } else {
            String::new()
        }
    }

    pub fn model_name(&self) -> String {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .map(|m| m.name.clone())
            .unwrap_or_default()
    }

    pub fn model_maker(&self) -> String {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .map(|m| m.maker.clone())
            .unwrap_or_default()
    }

    pub fn model_size(&self) -> String {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .map(|m| size_text(m.bytes()))
            .unwrap_or_default()
    }

    pub fn model_sees(&self) -> bool {
        let s = self.state.borrow();
        s.find(&s.chosen).is_some_and(LocalModel::sees)
    }

    pub fn picture_model(&self) -> String {
        let s = self.state.borrow();
        let Some(m) = s.find(&s.chosen) else {
            return String::new();
        };
        if m.sees() {
            return String::new();
        }
        s.seer(false).map(|o| o.name.clone()).unwrap_or_default()
    }

    pub fn picture_model_here(&self) -> bool {
        let s = self.state.borrow();
        s.find(&s.chosen).is_some_and(|m| !m.sees()) && s.seer(true).is_some()
    }

    pub fn model_adapted(&self) -> bool {
        let s = self.state.borrow();
        s.find(&s.chosen).is_some_and(LocalModel::adapted)
    }

    pub fn model_base(&self) -> String {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .map(|m| m.base_name.clone())
            .unwrap_or_default()
    }

    pub fn model_base_maker(&self) -> String {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .map(|m| m.base_maker.clone())
            .unwrap_or_default()
    }

    pub fn model_license(&self) -> String {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .map(|m| m.license.clone())
            .unwrap_or_default()
    }

    pub fn model_license_url(&self) -> String {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .map(|m| m.license_url.clone())
            .unwrap_or_default()
    }

    pub fn model_page_url(&self) -> String {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .map(|m| m.page_url.clone())
            .unwrap_or_default()
    }

    pub fn model_left(&self) -> String {
        let s = self.state.borrow();
        let Some(m) = s.find(&s.chosen) else {
            return String::new();
        };
        if m.own {
            return String::new();
        }
        let left = m.bytes() - s.files.bytes_here(m);
        if left > 0 {
            size_text(left)
        } else {
            String::new()
        }
    }

    pub fn model_shares_with(&self) -> String {
        let s = self.state.borrow();
        let Some(m) = s.find(&s.chosen) else {
            return String::new();
        };
        if m.own {
            return String::new();
        }
        let files = m.files();
        let mut names = Vec::new();
        for other in &s.models {
            if other.id == m.id {
                continue;
            }
            let its = other.files();
            if files
                .iter()
                .any(|file| its.iter().any(|f| f.name == file.name))
            {
                names.push(other.name.clone());
            }
        }
        create_separated_list(&names)
    }

    pub fn has(&self, id: &str) -> bool {
        self.state.borrow().has(id)
    }

    pub fn downloading(&self) -> bool {
        !self.state.borrow().files.downloading().is_empty()
    }

    pub fn downloading_chosen(&self) -> bool {
        let s = self.state.borrow();
        s.find(&s.chosen)
            .is_some_and(|m| s.files.downloading() == m.id)
    }

    pub fn downloading_other(&self) -> bool {
        let s = self.state.borrow();
        let dl = s.files.downloading();
        !dl.is_empty() && !s.find(&s.chosen).is_some_and(|m| dl == m.id)
    }

    pub fn checking(&self) -> bool {
        self.state.borrow().files.checking()
    }

    pub fn progress(&self) -> f64 {
        let s = self.state.borrow();
        if !s
            .find(&s.chosen)
            .is_some_and(|m| s.files.downloading() == m.id)
        {
            return 0.0;
        }
        let total = s.files.total();
        if total > 0 {
            s.files.received() as f64 / total as f64
        } else {
            0.0
        }
    }

    pub fn progress_text(&self) -> String {
        let s = self.state.borrow();
        if !s
            .find(&s.chosen)
            .is_some_and(|m| s.files.downloading() == m.id)
        {
            return String::new();
        }
        tr!(
            "brulion::shell::LocalAi",
            "%1 of %2",
            size_text(s.files.received()),
            size_text(s.files.total())
        )
    }

    pub fn download_error(&self) -> String {
        let s = self.state.borrow();
        if s.find(&s.chosen)
            .is_some_and(|m| m.id == s.download_error_id)
        {
            s.download_error.clone()
        } else {
            String::new()
        }
    }

    pub fn busy(&self) -> bool {
        self.state.borrow().pending > 0
    }

    pub fn working(&self) -> bool {
        self.state.borrow().working
    }

    pub fn notice(&self) -> Notice {
        self.state.borrow().notice()
    }

    pub fn own_models_list(&self) -> Vec<OwnModelRow> {
        let s = self.state.borrow();
        s.own
            .iter()
            .map(|o| OwnModelRow {
                id: o.id.clone(),
                name: o.name.clone(),
                details: details_of(o),
                path: o.path.clone(),
                sees: !o.projector.is_empty(),
                here: Path::new(&o.path).is_file(),
                chosen: o.id == s.chosen,
            })
            .collect()
    }

    pub fn model_own(&self) -> bool {
        let s = self.state.borrow();
        s.own_entry(&s.chosen).is_some()
    }

    pub fn model_details(&self) -> String {
        let s = self.state.borrow();
        s.own_entry(&s.chosen).map(details_of).unwrap_or_default()
    }

    pub fn model_path(&self) -> String {
        let s = self.state.borrow();
        s.own_entry(&s.chosen)
            .map(|o| o.path.clone())
            .unwrap_or_default()
    }

    pub fn model_projector(&self) -> String {
        let s = self.state.borrow();
        s.own_entry(&s.chosen)
            .map(|o| o.projector.clone())
            .unwrap_or_default()
    }

    pub fn memory_note(&self) -> String {
        let s = self.state.borrow();
        let Some(o) = s.own_entry(&s.chosen) else {
            return String::new();
        };
        if o.memory <= 0 || s.memory <= 0 || o.memory * 2 <= s.memory {
            return String::new();
        }
        tr!(
            "brulion::shell::LocalAi",
            "It takes some %1 of this device's %2 of memory while it answers: other apps may be closed meanwhile, and it may answer slowly.",
            size_text(o.memory),
            size_text(s.memory)
        )
    }

    pub fn adding(&self) -> bool {
        self.state.borrow().adding.is_some()
    }

    pub fn add_error(&self) -> String {
        self.state.borrow().add_error.clone()
    }

    pub fn add_progress(&self) -> f64 {
        let s = self.state.borrow();
        let Some(job) = &s.adding else {
            return -1.0;
        };
        if job.probing.load(Ordering::SeqCst) {
            return -1.0;
        }
        let total = job.total.load(Ordering::SeqCst);
        if total > 0 {
            job.done.load(Ordering::SeqCst) as f64 / total as f64
        } else {
            -1.0
        }
    }

    pub fn add_text(&self) -> String {
        let s = self.state.borrow();
        let Some(job) = &s.adding else {
            return String::new();
        };
        if job.probing.load(Ordering::SeqCst) {
            return tr!(
                "brulion::shell::LocalAi",
                "Checking that %1 loads…",
                job.name
            );
        }
        let total = job.total.load(Ordering::SeqCst);
        if total > 0 {
            return tr!(
                "brulion::shell::LocalAi",
                "Copying %1: %2 of %3",
                job.name,
                size_text(job.done.load(Ordering::SeqCst)),
                size_text(total)
            );
        }
        tr!("brulion::shell::LocalAi", "Reading %1…", job.name)
    }

    pub fn take_events(&self) -> Vec<LocalAiEvent> {
        std::mem::take(&mut self.state.borrow_mut().events)
    }

    /// Starts downloading `id` (`""` downloads the default model).
    pub fn download(&self, id: &str) {
        let mut s = self.state.borrow_mut();
        let Some(m) = s.find(id).cloned() else {
            return;
        };
        if m.own || !s.files.downloading().is_empty() {
            return;
        }
        s.download_error.clear();
        s.download_error_id.clear();
        s.files.download(&m);
        s.events.push(LocalAiEvent::DownloadChanged);
        s.drain_file_events();
        s.update_working_and_notice();
    }

    pub fn cancel_download(&self) {
        let mut s = self.state.borrow_mut();
        s.files.cancel();
        s.drain_file_events();
    }

    /// Feeds downloaded bytes into the underlying [`LocalModelFiles`].
    pub fn on_download_data(&self, id: TransferId, status: u16, bytes: &[u8]) {
        let mut s = self.state.borrow_mut();
        s.files.on_data(id, status, bytes);
        s.drain_file_events();
    }

    /// Reports transfer completion to [`LocalModelFiles`].
    pub fn on_download_finished(&self, id: TransferId, status: u16, error: Option<&str>) {
        let mut s = self.state.borrow_mut();
        s.files.on_finished(id, status, error);
        s.drain_file_events();
    }

    /// Advances SHA-256 verification by one chunk while [`Self::check_pending`] is true.
    pub fn step_download_check(&self) {
        let mut s = self.state.borrow_mut();
        s.files.step_check();
        s.drain_file_events();
    }

    pub fn check_pending(&self) -> bool {
        self.state.borrow().files.check_pending()
    }

    /// Removes a downloaded catalog model or forgets an own model (closing it first if open).
    pub fn remove(&self, id: &str) {
        let mut s = self.state.borrow_mut();
        let Some(removed) = s.find(id).cloned() else {
            return;
        };
        if removed.own {
            if !s.available {
                s.forget_own(&removed.id);
                return;
            }
            s.stop_all();
            s.work_queue
                .push_back(WorkItem::CloseModel(Box::new(CloseModelWork {
                    id: removed.id.clone(),
                    clear_state_dir: None,
                    then_remove_catalog: None,
                    then_forget_own: Some(removed.id),
                })));
            return;
        }
        if !s.available {
            let models = s.models.clone();
            s.files.remove(&removed, &models);
            s.drain_file_events();
            return;
        }
        s.stop_all();
        let state_dir = if s.state_folder.is_empty() {
            None
        } else {
            Some(s.state_folder.clone())
        };
        s.work_queue
            .push_back(WorkItem::CloseModel(Box::new(CloseModelWork {
                id: removed.id.clone(),
                clear_state_dir: state_dir,
                then_remove_catalog: Some(removed),
                then_forget_own: None,
            })));
    }

    /// Adds a user-supplied GGUF model file (local path or `file://` URL).
    pub fn add_model_file(&self, file: &Url) {
        let source = source_from_url(file);
        self.start_adding(&source, false);
    }

    /// Adds a vision projector GGUF to the currently chosen own model.
    pub fn add_projector(&self, file: &Url) {
        if !self.model_own() {
            return;
        }
        let source = source_from_url(file);
        self.start_adding(&source, true);
    }

    fn start_adding(&self, source: &str, projector: bool) {
        let mut s = self.state.borrow_mut();
        if s.adding.is_some() || source.is_empty() {
            return;
        }
        if !s.available {
            s.end_adding("this build of Brulion runs no model on the device".to_owned());
            return;
        }
        s.next_add_id += 1;
        let mut name = file_name_of(source);
        if name.is_empty() || name.contains(':') {
            name = if projector {
                "mmproj.gguf".to_owned()
            } else {
                "model.gguf".to_owned()
            };
        }
        let job = Arc::new(AddingJob {
            id: s.next_add_id,
            projector,
            source: source.to_owned(),
            name,
            folder: if s.copy_files {
                s.own_folder()
            } else {
                String::new()
            },
            target: if projector {
                s.chosen.clone()
            } else {
                String::new()
            },
            memory: s.memory,
            context_tokens: s.context_tokens,
            cancel: AtomicBool::new(false),
            probing: AtomicBool::new(false),
            done: AtomicI64::new(0),
            total: AtomicI64::new(0),
            free_space: s.free_space.clone(),
        });
        s.adding = Some(Arc::clone(&job));
        s.add_error.clear();
        s.events.push(LocalAiEvent::AddingChanged);
        s.update_working_and_notice();
        s.work_queue.push_back(WorkItem::AddCopy(job));
    }

    pub fn cancel_adding(&self) {
        let s = self.state.borrow();
        if let Some(job) = &s.adding {
            job.cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn remove_projector(&self) {
        let mut s = self.state.borrow_mut();
        let chosen = s.chosen.clone();
        let Some(pos) = s.own.iter().position(|o| o.id == chosen) else {
            return;
        };
        if s.own[pos].projector.is_empty() {
            return;
        }
        if s.own[pos].copied {
            let _ = std::fs::remove_file(&s.own[pos].projector);
        }
        s.own[pos].projector.clear();
        s.own[pos].projector_bytes = 0;
        s.save_own();
        if s.available {
            s.work_queue
                .push_back(WorkItem::CloseModel(Box::new(CloseModelWork {
                    id: chosen,
                    clear_state_dir: None,
                    then_remove_catalog: None,
                    then_forget_own: None,
                })));
        }
        s.emit_own_changed();
    }

    pub fn rename_model(&self, name: &str) {
        let mut s = self.state.borrow_mut();
        let chosen = s.chosen.clone();
        let Some(pos) = s.own.iter().position(|o| o.id == chosen) else {
            return;
        };
        let named = left(&simplified(name), 80).to_owned();
        s.own[pos].name = if named.is_empty() {
            complete_base_name(&s.own[pos].path)
        } else {
            named
        };
        s.save_own();
        s.emit_own_changed();
    }

    /// Stops all in-flight answers, downloads, and model additions (`LocalAi::stopWork`).
    pub fn stop_work(&self) {
        {
            let mut s = self.state.borrow_mut();
            s.stop_all();
            if let Some(job) = &s.adding {
                job.cancel.store(true, Ordering::SeqCst);
            }
        }
        self.cancel_download();
    }

    /// Releases an idle open runner immediately (e.g. when the app goes to the background).
    pub fn close_idle(&self) {
        let s = self.state.borrow();
        if s.idle_at_ms.is_some() {
            s.worker.borrow_mut().close("");
        }
    }

    /// Earliest idle-unload deadline in monotonic milliseconds.
    pub fn next_timer_ms(&self) -> Option<u64> {
        self.state.borrow().idle_at_ms
    }

    /// Checks idle-unload timeout against `clock.monotonic_ms()`.
    pub fn run_timers(&self) {
        let mut s = self.state.borrow_mut();
        let now = s.clock.monotonic_ms();
        if let Some(at) = s.idle_at_ms
            && now >= at
        {
            s.idle_at_ms = None;
            s.worker.borrow_mut().close("");
        }
    }

    /// Executes one queued work item (answer, add-file copy, probe, close, or deferred refusal).
    /// Returns `true` if a work item was executed.
    pub fn step_work(&self) -> bool {
        let item = {
            let mut s = self.state.borrow_mut();
            s.work_queue.pop_front()
        };
        let Some(item) = item else {
            return false;
        };
        match item {
            WorkItem::DeferredReply(work) => {
                let DeferredReplyWork { done, reply } = *work;
                done(&reply);
            }
            WorkItem::Answer(work) => {
                let AnswerWork {
                    model,
                    options,
                    request,
                    stopped,
                    partial,
                    done,
                } = *work;
                let worker = Rc::clone(&self.state.borrow().worker);
                {
                    self.state.borrow_mut().idle_at_ms = None;
                }
                let reply = {
                    let mut guard = worker.borrow_mut();
                    guard.answer(&model, &options, request, stopped, partial)
                };
                {
                    let mut s = self.state.borrow_mut();
                    let now = s.clock.monotonic_ms();
                    s.idle_at_ms = Some(now.saturating_add(s.idle_ms));
                    s.pending = (s.pending - 1).max(0);
                    s.events.push(LocalAiEvent::BusyChanged);
                    s.update_working_and_notice();
                }
                done(&reply);
            }
            WorkItem::CloseModel(work) => {
                let CloseModelWork {
                    id,
                    clear_state_dir,
                    then_remove_catalog,
                    then_forget_own,
                } = *work;
                let worker = Rc::clone(&self.state.borrow().worker);
                {
                    let mut guard = worker.borrow_mut();
                    guard.close(&id);
                }
                if let Some(dir) = clear_state_dir {
                    let _ = std::fs::remove_dir_all(dir);
                }
                let mut s = self.state.borrow_mut();
                s.idle_at_ms = None;
                if let Some(removed) = then_remove_catalog {
                    let models = s.models.clone();
                    s.files.remove(&removed, &models);
                    s.drain_file_events();
                }
                if let Some(own_id) = then_forget_own {
                    s.forget_own(&own_id);
                }
            }
            WorkItem::AddCopy(job) => {
                let outcome = run_adding_copy(&job);
                let mut s = self.state.borrow_mut();
                if s.adding.as_ref().is_none_or(|cur| cur.id != job.id) {
                    if outcome.copied {
                        let _ = std::fs::remove_file(&outcome.path);
                    }
                    return true;
                }
                if job.cancel.load(Ordering::SeqCst) {
                    s.end_adding(String::new());
                    return true;
                }
                if !outcome.error.is_empty() {
                    s.end_adding(outcome.error);
                    return true;
                }
                if outcome.projector {
                    if let Some(pos) = s.own.iter().position(|o| o.id == outcome.target) {
                        if s.own[pos].copied
                            && !s.own[pos].projector.is_empty()
                            && s.own[pos].projector != outcome.path
                        {
                            let _ = std::fs::remove_file(&s.own[pos].projector);
                        }
                        s.own[pos].projector = outcome.path;
                        s.own[pos].projector_bytes = outcome.bytes;
                        s.save_own();
                        if s.available {
                            s.work_queue.push_back(WorkItem::CloseModel(Box::new(
                                CloseModelWork {
                                    id: outcome.target,
                                    clear_state_dir: None,
                                    then_remove_catalog: None,
                                    then_forget_own: None,
                                },
                            )));
                        }
                        s.emit_own_changed();
                    } else if outcome.copied {
                        let _ = std::fs::remove_file(&outcome.path);
                    }
                    s.end_adding(String::new());
                    return true;
                }
                job.probing.store(true, Ordering::SeqCst);
                s.events.push(LocalAiEvent::AddingChanged);
                s.update_working_and_notice();
                s.work_queue
                    .push_back(WorkItem::ProbeOwn(Box::new(ProbeOwnWork { job, outcome })));
            }
            WorkItem::ProbeOwn(work) => {
                let ProbeOwnWork { job, outcome } = *work;
                let probe = self.state.borrow().probe.clone();
                let res = match probe {
                    Some(p) => p(&outcome.path),
                    None => Ok(()),
                };
                let mut s = self.state.borrow_mut();
                if s.adding.as_ref().is_none_or(|cur| cur.id != job.id) {
                    if outcome.copied {
                        let _ = std::fs::remove_file(&outcome.path);
                    }
                    return true;
                }
                let cancelled = job.cancel.load(Ordering::SeqCst);
                if cancelled || res.is_err() {
                    if outcome.copied {
                        let _ = std::fs::remove_file(&outcome.path);
                    }
                    let err = if cancelled {
                        String::new()
                    } else {
                        let why = res.err().unwrap_or_default();
                        if why.is_empty() {
                            tr!("brulion::shell::LocalAi", "The model cannot be loaded.")
                        } else {
                            why
                        }
                    };
                    s.end_adding(err);
                    return true;
                }
                let mut model = outcome.model;
                model.path = outcome.path;
                model.copied = outcome.copied;
                model.bytes = outcome.bytes;
                if let Some(before) = s.own_entry(&model.id).cloned() {
                    model.name = before.name;
                    model.projector = before.projector;
                    model.projector_bytes = before.projector_bytes;
                }
                let id = model.id.clone();
                s.own.retain(|o| o.id != id);
                s.own.push(model);
                s.save_own();
                s.emit_own_changed();
                s.end_adding(String::new());
                s.events.push(LocalAiEvent::OwnModelAdded(id));
            }
        }
        true
    }

    /// Runs all currently queued work items to completion.
    pub fn drain_work(&self) {
        while self.step_work() {}
    }

    /// True if a runner is currently open in memory (useful for tests/diagnostics).
    pub fn runner_open(&self) -> bool {
        self.state.borrow().worker.borrow().runner.is_some()
    }
}

fn source_from_url(file: &Url) -> String {
    if file.is_local_file() {
        clean_path(&file.to_local_file())
    } else if file.scheme().is_empty() {
        file.to_display_string()
    } else {
        file.to_encoded()
    }
}

impl LocalBackend for LocalAi {
    fn send(
        &self,
        settings: &Settings,
        request: &Request,
        done: DoneCallback,
        partial: Option<PartialCallback>,
        stopped: Arc<AtomicBool>,
    ) {
        let mut s = self.state.borrow_mut();
        let refuse = |s: &mut State, done: DoneCallback, why: String| {
            s.work_queue
                .push_back(WorkItem::DeferredReply(Box::new(DeferredReplyWork {
                    done,
                    reply: Reply::failed(why),
                })));
        };
        let Some(mut model) = s.find(&settings.model).cloned() else {
            let msg = format!(
                "no such model on this device: \"{}\" (Settings → AI)",
                settings.model
            );
            refuse(&mut s, done, msg);
            return;
        };
        if !s.available {
            refuse(
                &mut s,
                done,
                "this build of Brulion runs no model on the device".to_owned(),
            );
            return;
        }
        if has_images(request) && !model.sees() {
            let Some(other) = s.seer(true).cloned() else {
                let msg = match s.seer(false) {
                    Some(any) => format!(
                        "the model on this device ({}) does not see pictures: download {} too in Settings → AI, and it looks at them in its place",
                        model.name, any.name
                    ),
                    None => format!(
                        "the model on this device ({}) does not see pictures",
                        model.name
                    ),
                };
                refuse(&mut s, done, msg);
                return;
            };
            model = other;
        }
        if model.own && !s.has(&model.id) {
            let msg = format!(
                "the file of the model {} is not there any more ({}): add it again in Settings → AI",
                model.name, model.file.path
            );
            refuse(&mut s, done, msg);
            return;
        }
        if !s.has(&model.id) {
            let msg = format!(
                "the model {} is not on this device yet: download it in Settings → AI",
                model.name
            );
            refuse(&mut s, done, msg);
            return;
        }

        let mut options = RunnerOptions {
            model_path: s.files.path_of(&model.file),
            context_tokens: s.context_tokens_of(&model),
            state_dir: s.state_folder.clone(),
            spin_wait: s.spin_wait,
            ..RunnerOptions::default()
        };
        options.image_tokens = image_tokens_for(options.context_tokens);
        if model.adapted() {
            options.adapter_path = s.files.path_of(&model.adapter);
        }
        if model.sees() && (!model.own || Path::new(&model.projector.path).is_file()) {
            options.projector_path = s.files.path_of(&model.projector);
        }

        let mut req = request.clone();
        if !model.thinks {
            req.effort = "low".to_owned();
        }
        s.stops.retain(|w| w.strong_count() > 0);
        s.stops.push(Arc::downgrade(&stopped));
        s.pending += 1;
        s.events.push(LocalAiEvent::BusyChanged);
        s.update_working_and_notice();
        s.work_queue
            .push_back(WorkItem::Answer(Box::new(AnswerWork {
                model,
                options,
                request: req,
                stopped,
                partial,
                done,
            })));
    }

    fn model(&self, id: &str) -> Option<LocalModel> {
        self.state.borrow().find(id).cloned()
    }

    fn context_tokens(&self, model: &LocalModel) -> i32 {
        self.state.borrow().context_tokens_of(model)
    }
}
