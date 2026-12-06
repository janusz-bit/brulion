//! AI — the port of the C++ core module `ai` (`src/core/ai`, 6.9 k lines): `brulion.ai`'s requests
//! to a model the user chose — Anthropic's Messages API, any OpenAI-compatible chat API, or a
//! model on the device itself — and what runs that model. UI-free, no I/O of its own (R7), no
//! async runtime, `#![forbid(unsafe_code)]`; texts are UTF-8 (R5), persisted files and JSON byte
//! for byte as the C++ writes them (R8).
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`ai`] | `ai.h`, `ai.cpp` | [`Settings`], [`Request`] ([`request_from`]: a script's table), [`http_request`], [`read_reply`], [`StreamReader`] and [`read_stream`] (server-sent events), [`Reply`], [`Partial`], [`Client`] and [`Pending`], the [`LocalBackend`] the provider "local" is handed to |
//! | [`local`] | `local.h`, `local.cpp` | [`LocalModel`], [`LocalFile`], the models the app knows ([`local_models`], [`local_model`]), [`is_small`], [`model_info`] |
//! | [`localfmt`] | `local.h` (`ai::local`), `local.cpp`, `local_p.h` | a request as a model's [`localfmt::prompt`] (pieces: control tokens and plain text, [`localfmt::Piece`]), its answer read back ([`localfmt::reply`], [`localfmt::partial`]), [`localfmt::shorten`], tool calls as a [`localfmt::Grammar`] and [`localfmt::bind_grammar`], [`localfmt::detect_format`] |
//! | `lfm3`, `localformats`, `localdetail` | `local.cpp`, `localformats.cpp`, `local_p.h` | LFM3's format; ChatML, Phi-4, Llama 3, Gemma, Phi-3, Mistral, DeepSeek with the Hermes convention of tool calls; what they share |
//! | [`gguf`] | `gguf.h`, `gguf.cpp` | [`gguf::read_gguf`]: a GGUF header with bounds checks, [`gguf::quantization_name`], [`gguf::size_name`], [`gguf::memory_needed`], [`gguf::device_memory`] |
//! | [`ownmodels`] | `ownmodels.h`, `ownmodels.cpp` | [`ownmodels::own_model_from`], [`ownmodels::OwnModel`] and its `own-models.json` ([`ownmodels::read_own_models`], [`ownmodels::write_own_models`]) |
//! | [`localfiles`] | `localfiles.h`, `localfiles.cpp` | [`localfiles::LocalModelFiles`]: the models' files in the models folder, downloads that go on where they stopped, checked by SHA-256, shared files |
//! | [`localrunner`] | `localrunner.h`, `localrunner.cpp` | the [`localrunner::LocalRunner`] trait (llama.cpp behind the bridge implements it), [`localrunner::answer_locally`], [`localrunner::RunnerPlugin`] |
//! | [`cpus`] | `cpus.h`, `cpus.cpp` | [`cpus::compute_cores`]: the cores a model computes on |
//!
//! Not ported (and not in the crate): `llamarunner.h/.cpp` and `localplugin.cpp`, the llama.cpp
//! binding — a later step behind `cxx` (R2): the runner is [`localrunner::LocalRunner`] here.
//!
//! # How the host is lent (R7)
//!
//! * HTTP goes through `brulion-host`'s [`brulion_host::Http`]; a provider's streamed answer needs
//!   its body piece by piece, which that trait does not give, so a host that can implements
//!   [`StreamingHttp`] as well ([`Transport::Streaming`]); with a plain [`Transport::Plain`] the
//!   answer comes whole at the end (as with the C++'s transport that hands nothing to `onData`).
//! * One thread, as the other crates: the host calls every callback ([`DoneCallback`],
//!   [`DataCallback`], [`Task`], and `brulion-host`'s `HttpCallback`, which is not `Send`) on its
//!   main thread (R7), so the client, its [`Transport`] (`Rc<dyn Http>`), its [`Post`]
//!   (`Rc<dyn Fn(Task)>`) and a [`LocalBackend`] are `Rc`s and not `Send`. `Send` stays where
//!   work really crosses threads: [`PartialCallback`], which a model's worker thread calls (and
//!   the partial answer's lock in a [`Pending`] with it), and [`localrunner`]'s callbacks.
//! * What the C++ does "from the event loop" (`QTimer::singleShot(0, …)`) is a task given to the
//!   host's [`Post`]; [`Pending::stop`] cancels the request through the host's `cancel`.
//! * [`localfiles::LocalModelFiles`] is a plain struct: the host starts its downloads
//!   ([`localfiles::FileTransport`]) and reports back ([`localfiles::LocalModelFiles::on_data`],
//!   [`localfiles::LocalModelFiles::on_finished`]), drives the checksum
//!   ([`localfiles::LocalModelFiles::step_check`]) and takes its signals as
//!   [`localfiles::FilesEvent`]s.
//! * Loading the runner's plugin is the host's ([`localrunner::RunnerPlugin`]).
//!
//! # Differences from the C++
//!
//! * A `QVariant` of a script's table or a tool call's input is `brulion-markdown`'s `Value`
//!   (the crates' one `QVariant`); a JSON `null` in a tool call's input is its null (the C++ has
//!   a null-pointer variant there).
//! * [`HttpCall`] and [`Response`] stand for `sync::HttpRequest` and `HttpResponse` (the fields
//!   this module uses); a request's URL is `QUrl::toEncoded()`.
//! * [`LocalFile::url`] and the other addresses of [`LocalModel`] are `String`s; the URL of a file
//!   of the user's own is `file://` and its path.
//! * A tool's name is checked as `QRegularExpression` checks `^[A-Za-z0-9_-]{1,64}$`: a final
//!   `"\n"` is allowed (`$`): pinned by `a_tool_name_with_a_final_newline_is_one`.
//! * A provider's message is cut at 400 UTF-16 units; a letter outside the basic plane the cut
//!   would split is left out whole, where the C++ keeps its first half (a lone surrogate no
//!   `String` holds): `a_long_provider_message_is_cut_between_letters`.
//! * [`gguf::GgufInfo::common_tensor_type`]: of two types with as many elements the lowest, where
//!   the C++ takes either (a `QHash`'s order): `the_type_most_of_the_parameters_are_in_…`.
//! * [`gguf::read_gguf`] reads a `Read + Seek`; the OS's own error text of an unreadable file is
//!   Rust's, without its number.
//! * [`localrunner::backend_plugin_path`] is UTF-8 (the Windows code page and a folder it cannot
//!   spell are the host's); the test row with a lone surrogate has no counterpart.
//! * [`localfiles::LocalModelFiles`]'s signals are events, its network, free space and clock are
//!   lent; cancelling reports at once (the C++ `QNetworkReply::abort()` does too).
//!
//! # Tests
//!
//! `tests/` carries every test function and `_data()` row of `tests/core/ai` that does not need
//! llama.cpp itself: `tst_ai` 18 of 18, `tst_ai_local` 38 of 38 (its goldens,
//! `tests/data/lfm3-prompts.json`, from `lfm3_goldens.py`), `tst_ai_gguf` 13 of 13,
//! `tst_ai_cpus` 3 of 3, `tst_ai_localfiles` 14 of 15 (over a file server in memory; not ported:
//! `whileTheAppStandsStillTheNetworkWaits`, which measures Qt's read-ahead on a real socket), plus
//! property tests. Not ported: `tst_ai_llama`, `tst_ai_llama_formats` and `tst_ai_localplugin`
//! (they run llama.cpp, its chat templates and GBNF parser, or load the plugin; the formats' rows
//! they compare with are in `tst_ai_local`'s `turns_as_llama_cpp_writes_them`).
#![forbid(unsafe_code)]

pub mod ai;
pub mod cpus;
pub mod gguf;
mod lfm3;
pub mod local;
mod localdetail;
pub mod localfiles;
pub mod localfmt;
mod localformats;
pub mod localrunner;
pub mod ownmodels;

pub use ai::*;
pub use local::*;
