//! `semanticrunner.h`/`semanticrunner.cpp`: what turns text into vectors on the device. The one
//! implementation is the C++ `Embedder` (llama.cpp, library `brulion_semantic_llama`, not part of
//! this crate: the runner is the [`SemanticRunner`] trait here, implemented behind the bridge, R2);
//! the host loads it through a [`SemanticRunnerPlugin`] the first time a note or a query is
//! embedded, so an app that never searches by meaning loads none of it, and a build without it
//! (the browser, a build without `BRULION_LOCAL_AI`) simply has no such plugin: search stays full
//! text.
//!
//! Passages and queries have a model context each: `embed_passages` is called from one thread at a
//! time and `embed_query` from one thread at a time, and the two may run at once — a query is
//! never held up by a notebook being indexed (hence `&self`, `Send` and `Sync`: the implementation
//! keeps its two contexts apart).

use std::path::Path;

use crate::calibration::Vector;

/// Options of opening a model ([`SemanticRunnerPlugin::open`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Options {
    /// The model's file (GGUF, [`crate::semantic_models`]); "": nothing opens, only the plugin
    /// and llama.cpp's processor plugin are loaded (`brulion-cli version --plugins`).
    pub model_path: String,
    /// Threads for passages (0: half the processor's threads, at most 4); a query takes one.
    pub threads: i32,
    /// The folder of llama.cpp's processor plugins ("": found by name alone — Android).
    pub backend_dir: String,
}

/// An open embedding model.
pub trait SemanticRunner: Send + Sync {
    /// The vectors' size (384 for e5-small).
    fn dimension(&self) -> usize;
    /// What computes ("ggml-cpu-haswell, 4 threads").
    fn device(&self) -> String;
    /// Unit-length vectors of `passages` (the chunks' texts, [`crate::Chunk`]), in order; empty
    /// when the model fails. Blocks until done.
    fn embed_passages(&self, passages: &[String]) -> Vec<Vector>;
    /// The unit-length vector of a search query; empty when the model fails.
    fn embed_query(&self, query: &str) -> Vector;
}

/// What loads the runner's plugin (`loadSemanticRunner`): the host's, as the loading of a library
/// is not the core's (R11). The plugin stays loaded until the app ends.
pub trait SemanticRunnerPlugin {
    /// Opens a model with the plugin from the first of `plugin_dirs` that has it (a "": by its
    /// name); `options.backend_dir` is set to the plugin's folder when it is empty. `Ok(None)`:
    /// an empty `options.model_path` and the plugin and llama.cpp's processor plugin loaded. The
    /// error is [`NO_SEMANTIC_RUNNER`] when there is no plugin at all.
    fn open(
        &self,
        plugin_dirs: &[String],
        options: Options,
    ) -> Result<Option<Box<dyn SemanticRunner>>, String>;
}

/// The plugin's file name without "lib" and its extension, and the function it exports:
/// `extern "C" SemanticRunner *brulion_semantic_open(const Options *, QString *error)`.
pub const SEMANTIC_RUNNER_PLUGIN: &str = "brulion_semantic";
pub const SEMANTIC_RUNNER_OPEN: &str = "brulion_semantic_open";

/// What the loader says when there is no plugin (a Qt that loads no libraries, or none of the
/// folders has it).
pub const NO_SEMANTIC_RUNNER: &str =
    "this build of Brulion searches nothing by meaning on the device";

/// The plugin's file in `dir`, as this system names libraries ("": none there).
pub fn plugin_file_in(dir: &str) -> String {
    for file in [
        format!("lib{SEMANTIC_RUNNER_PLUGIN}.so"),
        format!("{SEMANTIC_RUNNER_PLUGIN}.dll"),
        format!("lib{SEMANTIC_RUNNER_PLUGIN}.dylib"),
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
pub fn has_semantic_runner(plugin_dirs: &[String]) -> bool {
    plugin_dirs
        .iter()
        .any(|dir| dir.is_empty() || !plugin_file_in(dir).is_empty())
}
