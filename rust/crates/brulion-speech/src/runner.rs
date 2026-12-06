//! `speechrunner.h`/`speechrunner.cpp`: what recognizes speech on the device: 16 kHz mono samples
//! in, the segments heard out. The one implementation is whisper.cpp (`whisperrunner.h`, library
//! `brulion_speech_whisper`, not part of this crate: the recognizer is the [`SpeechRunner`] trait
//! here, implemented behind the bridge, R2); the host loads it through a [`SpeechRunnerPlugin`]
//! the first time something is transcribed, so an app that never transcribes loads none of it,
//! and a build without it simply has no such plugin.
//!
//! A runner is used from one thread at a time (the app: a worker thread; `transcribe` blocks
//! until the whole recording is heard, [`Params::cancel`] ends it early).

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::speech::Segment;

/// Options of opening a model ([`SpeechRunnerPlugin::open`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// The model's file (whisper.cpp's ggml .bin); "": nothing opens, only the plugin and ggml's
    /// processor plugin are loaded (`brulion-cli version --plugins`).
    pub model_path: String,
    /// 0: chosen for each recording ([`crate::speech_threads`]: one per fast physical core, at
    /// most four, no more than the processor has free from other programs then); more: that many.
    pub threads: i32,
    /// The folder of ggml's processor plugins ("": found by name alone — Android).
    pub backend_dir: String,
}

/// A callback of the recognizer: how much is heard (0–100).
pub type ProgressFn = Box<dyn FnMut(i32) + Send>;

/// A callback of the recognizer: a segment as it is heard.
pub type HeardFn = Box<dyn FnMut(&Segment) + Send>;

/// What one recording is heard with.
pub struct Params {
    /// [`crate::SPEECH_LANGUAGES`]: "auto", "pl", "en".
    pub language: String,
    /// Set from another thread: stop now.
    pub cancel: Option<Arc<AtomicBool>>,
    /// Called now and then with how much of the recording is heard (0–100), on the thread that
    /// transcribes.
    pub progress: Option<ProgressFn>,
    /// Called with each segment as it is heard, on the thread that transcribes.
    pub heard: Option<HeardFn>,
    /// A window of a recording still going (text while recording, [`crate::LiveWindows`]): heard
    /// fast rather than best — one greedy pass without fallbacks, no text of earlier windows.
    pub live: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            cancel: None,
            progress: None,
            heard: None,
            live: false,
        }
    }
}

impl fmt::Debug for Params {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Params")
            .field("language", &self.language)
            .field("cancel", &self.cancel)
            .field("progress", &self.progress.is_some())
            .field("heard", &self.heard.is_some())
            .field("live", &self.live)
            .finish()
    }
}

/// How a transcription ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    Ok,
    /// `cancel` was set.
    Cancelled,
    /// `error` says why.
    #[default]
    Failed,
}

/// What a transcription gave (`SpeechRunner::Result`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Transcription {
    pub status: Status,
    pub error: String,
    pub segments: Vec<Segment>,
    /// What it heard ("pl"; the asked one unless "auto").
    pub language: String,
    /// The recording's length.
    pub audio_ms: i64,
    /// The time it took.
    pub elapsed_ms: i64,
    /// The threads it computed with.
    pub threads: i32,
}

/// An open recognizer.
pub trait SpeechRunner: Send {
    /// What computes ("ggml-cpu-haswell, up to 4 threads").
    fn device(&self) -> String;
    /// Hears `samples` (16 kHz mono, `brulion_media::SPEECH_SAMPLE_RATE`). Blocks until done.
    fn transcribe(&mut self, samples: &[f32], params: &mut Params) -> Transcription;
}

/// What loads the recognizer's plugin (`loadSpeechRunner`): the host's, as the loading of a
/// library is not the core's (R11). The plugin stays loaded until the app ends.
pub trait SpeechRunnerPlugin {
    /// Opens a model with the plugin from the first of `plugin_dirs` that has it (a "": by its
    /// name); `options.backend_dir` is set to the plugin's folder when it is empty. `Ok(None)`:
    /// an empty `options.model_path` and the plugin and ggml's processor plugin loaded. The error
    /// is [`NO_SPEECH_RUNNER`] when there is no plugin at all.
    fn open(
        &self,
        plugin_dirs: &[String],
        options: Options,
    ) -> Result<Option<Box<dyn SpeechRunner>>, String>;
}

/// The plugin's file name without "lib" and its extension, and the function it exports:
/// `extern "C" SpeechRunner *brulion_speech_open(const Options *, QString *error)`.
pub const SPEECH_RUNNER_PLUGIN: &str = "brulion_speech";
pub const SPEECH_RUNNER_OPEN: &str = "brulion_speech_open";

/// What the loader says when there is no plugin (a Qt that loads no libraries, or none of the
/// folders has it).
pub const NO_SPEECH_RUNNER: &str = "this build of Brulion recognizes no speech on the device";

/// The plugin's file in `dir`, as this system names libraries ("": none there).
pub fn plugin_file_in(dir: &str) -> String {
    for file in [
        format!("lib{SPEECH_RUNNER_PLUGIN}.so"),
        format!("{SPEECH_RUNNER_PLUGIN}.dll"),
        format!("lib{SPEECH_RUNNER_PLUGIN}.dylib"),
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
pub fn has_speech_runner(plugin_dirs: &[String]) -> bool {
    plugin_dirs
        .iter()
        .any(|dir| dir.is_empty() || !plugin_file_in(dir).is_empty())
}
