//! `localrunner.h` / `localrunner.cpp`: what runs a model on the device (the provider "local",
//! [`crate::local`]): a prompt's pieces in, the answer's pieces out. The one implementation is
//! llama.cpp (`llamarunner.h`, library `brulion_ai_llama`, not part of this crate: the runner is
//! the [`LocalRunner`] trait here, implemented behind the bridge, R2); the host loads it through a
//! [`RunnerPlugin`] the first time a model is asked.
//!
//! A runner is used from one thread at a time (the app: a worker thread; `generate` blocks until
//! the answer is written, `cancel` and `timeout_ms` end it early).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use brulion_util::strings::utf16_len;

use crate::ai::{Message, PartialCallback, Reply, Request, TIMEOUT_MS};
use crate::local::LocalModel;
use crate::localfmt::{Piece, Prompt, has_images, knows_format, partial, prompt, reply, shorten};

/// Options of opening a model ([`RunnerPlugin::open`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// The model's file (GGUF). "": no model is opened — only the plugin and llama.cpp's
    /// processor plugin are loaded: a check that this build's runner works on this machine.
    pub model_path: String,
    /// A LoRA adapter over its weights (GGUF; "": the model as it is).
    pub adapter_path: String,
    /// What lets it see pictures (GGUF; "": it reads text only).
    pub projector_path: String,
    /// The tokens it holds at once — the prompt and the answer together; memory grows with it.
    pub context_tokens: i32,
    /// The most tokens a picture may take (it is scaled down to fit).
    pub image_tokens: i32,
    /// 0: one per fast physical core ([`crate::cpus`]: a phone's slow cores, a PC's SMT siblings
    /// and efficiency cores left out), the threads kept on those cores; where the cores do not
    /// tell their speed (an older kernel), half the processor's threads; at most
    /// `MAX_COMPUTE_THREADS` ([`crate::cpus`]).
    pub threads: i32,
    /// The folder of llama.cpp's processor plugins ("": found by name alone — Android, where
    /// libraries stay inside the APK).
    pub backend_dir: String,
    /// Where the model's state after a prompt's stable part (the system text and the tools) is
    /// kept between runs ("": nowhere). A cache: its files can go at any time.
    pub state_dir: String,
    /// Between two steps (two tokens of an answer) the threads spin a while instead of going to
    /// sleep at once: for a system that keeps other work off the fast cores.
    pub spin_wait: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            model_path: String::new(),
            adapter_path: String::new(),
            projector_path: String::new(),
            context_tokens: 16384,
            image_tokens: 1024,
            threads: 0,
            backend_dir: String::new(),
            state_dir: String::new(),
            spin_wait: false,
        }
    }
}

/// Called after every token of the answer with what the model has written so far (its last
/// letters only once they are whole), the tokens written and the time writing them took, on the
/// thread that generates.
pub type WrittenCallback = Box<dyn FnMut(&[Piece], i32, i64) + Send>;

/// `LocalRunner::Params`.
pub struct Params {
    /// The most tokens of the answer (0: as many as the context has room for).
    pub max_tokens: i32,
    /// The room a prompt must leave for the answer: one that leaves less is `TooLong`.
    pub reserve_tokens: i32,
    pub temperature: f32,
    pub top_k: i32,
    pub repeat_penalty: f32,
    pub seed: u32,
    /// The longest it may go without getting anywhere — a batch of the prompt read, a token
    /// written — (0: no limit): a slow device writes on, a stuck one ends.
    pub timeout_ms: i32,
    /// Set from another thread: stop now.
    pub cancel: Option<Arc<AtomicBool>>,
    pub written: Option<WrittenCallback>,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            max_tokens: 0,
            reserve_tokens: 1024,
            temperature: 0.1,
            top_k: 50,
            repeat_penalty: 1.1,
            seed: 0xB201_1017,
            timeout_ms: 0,
            cancel: None,
            written: None,
        }
    }
}

impl std::fmt::Debug for Params {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Params")
            .field("max_tokens", &self.max_tokens)
            .field("reserve_tokens", &self.reserve_tokens)
            .field("timeout_ms", &self.timeout_ms)
            .finish_non_exhaustive()
    }
}

/// How a run ended (`LocalRunner::Status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    Ok,
    /// The prompt has `prompt_tokens`, more than `prompt_limit`: shorten the request.
    TooLong,
    /// `cancel` was set.
    Cancelled,
    TimedOut,
    /// `error` says why.
    #[default]
    Failed,
}

/// `LocalRunner::Result`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RunResult {
    pub status: Status,
    pub error: String,
    /// What the model wrote, without the token that ended its turn.
    pub pieces: Vec<Piece>,
    /// It ended its turn itself (false: out of tokens).
    pub complete: bool,
    pub prompt_tokens: i32,
    /// The most tokens a prompt may have (with the room for the answer left).
    pub prompt_limit: i32,
    /// Of the prompt: already in the model's memory from the last requests.
    pub reused_tokens: i32,
    /// Of the prompt: its stable part, from the state kept on disk ([`Options::state_dir`]).
    pub stored_tokens: i32,
    pub output_tokens: i32,
    /// Reading the prompt.
    pub prompt_ms: i64,
    /// Writing the answer.
    pub output_ms: i64,
}

/// `ai::LocalRunner`.
pub trait LocalRunner {
    fn context_tokens(&self) -> i32;
    /// Can it take pictures (it was opened with a projector)?
    fn sees(&self) -> bool;
    /// What computes: llama.cpp's processor plugin ("ggml-cpu-haswell"), the threads used and the
    /// cores they are kept on.
    fn device(&self) -> String;
    fn generate(&mut self, prompt: &Prompt, params: Params) -> RunResult;
}

/// What loads the runner's plugin (`loadLocalRunner`, `probeLocalModel`): the host's, as the
/// loading of a library is not the core's (R11). The plugin stays loaded until the app ends.
pub trait RunnerPlugin {
    /// Opens a model with the plugin from the first of `plugin_dirs` that has it (a "": by its
    /// name); `options.backend_dir` is set to the plugin's folder when it is empty. `Ok(None)`:
    /// an empty `options.model_path` and the plugin and llama.cpp's processor plugin loaded.
    fn open(
        &self,
        plugin_dirs: &[String],
        options: Options,
    ) -> Result<Option<Box<dyn LocalRunner>>, String>;

    /// Can the plugin's llama.cpp load the model file at `path` (a model of the user's own: its
    /// architecture one it knows, its vocabulary whole)? Reads the file's header and vocabulary
    /// only. `Err`: no plugin, or why not.
    fn probe(&self, plugin_dirs: &[String], path: &str) -> Result<(), String>;
}

/// The plugin's file name without "lib" and its extension, and the function it exports.
pub const LOCAL_RUNNER_PLUGIN: &str = "brulion_localai";
pub const LOCAL_RUNNER_OPEN: &str = "brulion_localai_open";
pub const LOCAL_RUNNER_PROBE: &str = "brulion_localai_probe";

/// A plugin file's name as the log gives it: without its folder, "lib" and its extension, its own
/// dots kept — "libggml-cpu-android_armv8.6_1.so" is "ggml-cpu-android_armv8.6_1".
pub fn plugin_name(file: &str) -> String {
    let mut name = file.rsplit(['/', '\\']).next().unwrap_or(file).to_string();
    if let Some(dot) = name.rfind('.')
        && dot > 0
    {
        name.truncate(dot);
    }
    if name.chars().count() > 3 && name.starts_with("lib") {
        name[3..].to_string()
    } else {
        name
    }
}

/// The path of llama.cpp's processor plugin `file` in `dir` ("": by its name alone) as
/// `ggml_backend_load()` takes it — in the 8-bit encoding of the system's file functions. UTF-8
/// here: the code-page encoding of Windows (a folder that encoding cannot spell gives the file's
/// name alone) is the host's.
pub fn backend_plugin_path(dir: &str, file: &str) -> Vec<u8> {
    if dir.is_empty() {
        return file.as_bytes().to_vec();
    }
    format!("{dir}/{file}").into_bytes()
}

/// The plugin's file in `dir`, as this system names libraries ("": none there).
pub fn plugin_file_in(dir: &str) -> String {
    for file in [
        format!("lib{LOCAL_RUNNER_PLUGIN}.so"),
        format!("{LOCAL_RUNNER_PLUGIN}.dll"),
        format!("lib{LOCAL_RUNNER_PLUGIN}.dylib"),
    ] {
        let path = format!("{dir}/{file}");
        if Path::new(&path).is_file() {
            return path;
        }
    }
    String::new()
}

/// Is the plugin there: in one of `plugin_dirs`, or (with a "" among them) wherever the system
/// finds a library by its name — Android. Does not load it.
pub fn has_local_runner(plugin_dirs: &[String]) -> bool {
    plugin_dirs
        .iter()
        .any(|dir| dir.is_empty() || !plugin_file_in(dir).is_empty())
}

/// Answers `request` with the model `model` open in `runner`: writes its prompt, cuts the request
/// ([`shorten`]) for as long as the runner finds it too long for its context, lets the model
/// write and reads the answer. A model that does not see refuses a request with pictures; no
/// answer within [`TIMEOUT_MS`] is an error, as for a provider on the network. `cancel` (set from
/// another thread) stops it. Blocks until the answer is there. `run`, when given, gets what the
/// runner said of its last try — the counts and the times the app's log tells an answer by.
/// `partial_callback`, when given, gets the answer while it is written, each time it changes, on
/// the runner's thread.
pub fn answer_locally(
    runner: Option<&mut dyn LocalRunner>,
    model: &LocalModel,
    mut request: Request,
    cancel: Option<Arc<AtomicBool>>,
    mut run: Option<&mut RunResult>,
    partial_callback: Option<PartialCallback>,
) -> Reply {
    if let Some(run) = run.as_deref_mut() {
        *run = RunResult::default();
    }
    let Some(runner) = runner else {
        return Reply::failed("no model is open");
    };
    if !knows_format(&model.format) {
        return Reply::failed(format!("unknown model format \"{}\"", model.format));
    }
    if has_images(&request) && !runner.sees() {
        return Reply::failed(format!(
            "the model on this device ({}) does not see pictures: choose one that does (Settings → AI)",
            model.name
        ));
    }

    let mut base = Params {
        // The answer's length: what the request asks for, at most the model's own limit.
        max_tokens: if request.max_tokens > 0 {
            (request.max_tokens as i32).min(model.answer_tokens)
        } else {
            model.answer_tokens
        },
        temperature: model.temperature,
        top_k: model.top_k,
        repeat_penalty: model.repeat_penalty,
        seed: model.seed,
        timeout_ms: TIMEOUT_MS as i32,
        cancel: cancel.clone(),
        ..Params::default()
    };
    // Room for the answer: what the request asks for, at most a quarter of the context.
    let wanted = if request.max_tokens > 0 {
        request.max_tokens as i32
    } else {
        1024
    };
    base.reserve_tokens = wanted.clamp(256, 256.max(runner.context_tokens() / 4));
    let shown = Arc::new(Mutex::new(crate::ai::Partial::default())); // (what `partial` got last)

    let mut result = RunResult::default();
    for attempt in 0..12 {
        let mut params = clone_params(&base);
        if let Some(partial_callback) = &partial_callback {
            // (Of the request as it is now: a shortened one is another.)
            let partial_callback = partial_callback.clone();
            let shown = shown.clone();
            let format = model.format.clone();
            let request = request.clone();
            params.written = Some(Box::new(move |written, tokens, writing_ms| {
                let mut now = partial(&format, written, &request);
                now.tokens = tokens;
                now.writing_ms = writing_ms;
                let changed = {
                    let mut shown = shown.lock().unwrap_or_else(|e| e.into_inner());
                    let changed = now != *shown;
                    if changed {
                        *shown = now.clone();
                    }
                    changed
                };
                if changed {
                    partial_callback(&now);
                }
            }));
        }
        result = runner.generate(&prompt(&model.format, &request), params);
        if result.status != Status::TooLong {
            break;
        }
        // Too long by so many tokens: as many characters as those are in this request, off its
        // longest texts.
        let mut chars = utf16_len(&request.system) as i64;
        for m in &request.messages {
            chars += message_chars(m);
        }
        let per_token = chars.max(1) as f64 / f64::from(result.prompt_tokens.max(1));
        let excess = (result.prompt_tokens - result.prompt_limit).max(1);
        // Tokens are counted, characters cut: a little under the limit, and more with every try.
        let cut = f64::from(excess) * per_token * (1.0 + 0.2 * f64::from(attempt))
            + 0.03 * f64::from(result.prompt_limit) * per_token
            + 64.0;
        if shorten(&mut request, cut.min(1.0e9) as i32) == 0 {
            break; // nothing left to cut: the error says how long it is
        }
    }

    if let Some(run) = run {
        *run = result.clone();
        run.pieces.clear(); // the reply has them
    }
    match result.status {
        Status::Ok => {}
        Status::TimedOut => {
            return Reply::failed(format!(
                "the model on this device got nowhere for {} minutes",
                TIMEOUT_MS / 60_000
            ));
        }
        Status::Cancelled => return Reply::failed("stopped"),
        Status::TooLong | Status::Failed => {
            return Reply::failed(if result.error.is_empty() {
                "the model on this device gave no answer".to_string()
            } else {
                result.error
            });
        }
    }
    let mut answer = reply(&model.format, &result.pieces, &request, result.complete);
    answer.model = model.id.clone();
    answer.input_tokens = i64::from(result.prompt_tokens);
    answer.output_tokens = i64::from(result.output_tokens);
    answer
}

fn message_chars(m: &Message) -> i64 {
    let mut chars = utf16_len(&m.content) as i64 + m.raw.len() as i64;
    for r in &m.results {
        chars += utf16_len(&r.content) as i64;
    }
    chars
}

/// `Params` without its callback (a copy for one run).
fn clone_params(params: &Params) -> Params {
    Params {
        max_tokens: params.max_tokens,
        reserve_tokens: params.reserve_tokens,
        temperature: params.temperature,
        top_k: params.top_k,
        repeat_penalty: params.repeat_penalty,
        seed: params.seed,
        timeout_ms: params.timeout_ms,
        cancel: params.cancel.clone(),
        written: None,
    }
}
