//! Speech recognition on the device (`src/core/speech`, docs/UI.md "Voice notes"): the Whisper
//! models the app downloads ([`speech_models`]: files, sizes, licence; `brulion_ai`'s
//! `LocalModelFiles` downloads them), the languages it is asked to hear, what it heard
//! ([`spoken_segments`]), text while recording — a recording heard in windows as it grows
//! ([`LiveWindows`]) —, how many threads it computes with on a busy processor ([`speech_threads`])
//! and the recognizer behind an interface ([`SpeechRunner`]). UI-free, no I/O but the two /proc
//! files [`sample_cpu`] reads, no async runtime, `#![forbid(unsafe_code)]`; texts are UTF-8 (R5).
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`speech`] | `speech.h`, `speech.cpp` | [`speech_models`], [`speech_model`], [`SPEECH_LANGUAGES`], [`known_language`], [`Segment`], [`spoken_segments`], [`spoken_texts`] |
//! | [`live`] | `live.h`, `live.cpp` | [`LiveWindows`] ([`LiveRules`], [`Window`]), [`text_tail`], [`without_loops`], [`without_repeat`] |
//! | [`load`] | `load.h`, `load.cpp` | [`parse_proc_stat`], [`parse_process_time`], [`sample_cpu`] ([`CpuSample`]), [`others_busy`], [`speech_threads`] |
//! | [`runner`] | `speechrunner.h`, `speechrunner.cpp` | the [`SpeechRunner`] trait ([`Params`], [`Transcription`]), [`SpeechRunnerPlugin`], [`has_speech_runner`] |
//!
//! Not ported (and not in the crate): `whisperrunner.h/.cpp` and `speechplugin.cpp`, the
//! whisper.cpp binding and the plugin's one exported function — a later step behind `cxx` (R2): the
//! recognizer is the [`SpeechRunner`] trait here, and loading the plugin library is the host's
//! ([`SpeechRunnerPlugin`], R11).
//!
//! # Differences from the C++
//!
//! * `SpeechRunner::Result` is [`Transcription`]; [`Params`] holds `Arc<AtomicBool>` for the
//!   cancel flag (a pointer in the C++) and `FnMut` boxes for the two callbacks; the runner is
//!   `&mut self` (used from one thread at a time) and `Send`.
//! * [`sample_cpu`] reads the two files with `std::fs` and the time from a lent
//!   `brulion_host::Clock` (the C++'s own `QElapsedTimer`); [`CpuSample::own`] is the C++'s `self`.
//! * [`LiveWindows::append`] takes a slice: the C++'s `append(nullptr, n)` has no counterpart; the
//!   rates and counts are `i64` where the C++ mixes `int` and `qint64`.
//! * A letter outside the basic plane is no letter for the words' comparison ([`without_loops`],
//!   [`without_repeat`]) — the C++ looks at UTF-16 units; pinned by
//!   `a_letter_outside_the_basic_plane_is_no_letter_of_a_word`.
//! * [`spoken_segments`]'s regular expressions are the `regex` crate's with ASCII `\s` and `\b`
//!   as `QRegularExpression` has them without the Unicode option (so the credit "wykonał" needs a
//!   word letter after it: pinned by `the_credits_word_boundaries_are_ascii`).
//! * Lone surrogates cannot reach Rust (R5).
//!
//! # Tests
//!
//! `tests/` carries every function and `_data()` row of `tst_speech` (4 of 4) and
//! `tst_speech_live` (16 of 16), and property tests. Not ported: `tst_speech_plugin` (4) — it
//! loads the plugin and whisper.cpp; its `hasSpeechRunner` rows are in `tests/runner.rs` over a
//! fake plugin file.
#![forbid(unsafe_code)]

pub mod live;
pub mod load;
pub mod runner;
pub mod speech;

pub use live::{LiveRules, LiveWindows, Window, text_tail, without_loops, without_repeat};
pub use load::{
    CpuSample, CpuTimes, MAX_SPEECH_THREADS, SELF_FILE, STAT_FILE, others_busy, parse_proc_stat,
    parse_process_time, sample_cpu, speech_threads,
};
pub use runner::{
    HeardFn, NO_SPEECH_RUNNER, Options, Params, ProgressFn, SPEECH_RUNNER_OPEN,
    SPEECH_RUNNER_PLUGIN, SpeechRunner, SpeechRunnerPlugin, Status, Transcription,
    has_speech_runner, plugin_file_in,
};
pub use speech::{
    SPEECH_LANGUAGES, Segment, known_language, speech_model, speech_models, spoken_segments,
    spoken_texts,
};
