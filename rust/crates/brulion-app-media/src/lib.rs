//! Media area logic without Qt and without drawing (`src/app/media`, docs/RUST.md Phase 7).
//!
//! Covers audio and video playback orchestration, `#t=` time-fragment seeking and end-pausing,
//! video surface stacking and poster caching, voice note recording state and pure-Rust WAV
//! recording, on-device Whisper transcription queues and model management, live text while
//! recording, AI chat dictation, and browser HTML media element helpers.
//!
//! No Qt, no async runtime, `#![forbid(unsafe_code)]` (R7, R11). Platform playback, audio
//! capture, hardware encoding, Whisper worker execution, file I/O, settings, and clocks come in
//! through narrow host traits; Qt signals become plain events drained with `take_events()`.
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`host`] | — | [`host::MediaFs`], [`host::StdMediaFs`], [`host::SpeechSettings`], [`host::InMemorySettings`], [`host::SharedSettings`], [`host::format_data_size`], [`host::local_file_url`] |
//! | [`htmlmedia`] | `htmlmedia.h`, `htmlmedia.cpp` | [`htmlmedia::HtmlMediaState`], [`htmlmedia::HtmlMediaChanges`], [`htmlmedia::position_ms`], [`htmlmedia::duration_ms`], [`htmlmedia::is_loading`], [`htmlmedia::is_playing`], [`htmlmedia::has_picture`], [`htmlmedia::error_text`], [`htmlmedia::changes_between`], [`htmlmedia::media_mime_type`], [`htmlmedia::recording_type_of`] |
//! | [`engine`] | `mediaengine.h`, `mediaengine_none.cpp`, `decodewav.cpp` | [`engine::MediaEngine`], [`engine::MediaProber`], [`engine::NoMediaEngine`], [`engine::NoMediaProber`], [`engine::ProberQueue`], [`engine::MediaInfo`], [`engine::SurfaceId`], [`engine::decode_wav_bytes`], [`engine::decode_wav_only`] |
//! | [`playback`] | `mediaplayback.h`, `mediaplayback.cpp` | [`playback::MediaPlayback`], [`playback::PlaybackEvent`], [`playback::MediaInfoView`], [`playback::MediaInfoState`], [`playback::RATES`] |
//! | [`recorder`] | `voicerecorder.h`, `voicerecorder_p.h`, `voicerecorder.cpp`, `voicerecorder_none.cpp` | [`recorder::VoiceRecorder`], [`recorder::RecorderBackend`], [`recorder::NoRecorderBackend`], [`recorder::WavRecorderBackend`], [`recorder::WavEncoder`], [`recorder::RecorderState`], [`recorder::RecorderEvent`], [`recorder::system_records`], [`recorder::test_voice_chunk`] |
//! | [`transcriber`] | `transcriber.h`, `transcriber.cpp` | [`transcriber::Transcriber`], [`transcriber::TranscriberWorker`], [`transcriber::TranscriberOptions`], [`transcriber::TranscriberEvent`], [`transcriber::WorkerCommand`], [`transcriber::LiveHeard`], [`transcriber::LiveGuard`] |
//! | [`livetranscript`] | `livetranscript.h`, `livetranscript.cpp` | [`livetranscript::LiveTranscript`], [`livetranscript::LiveStatus`], [`livetranscript::LiveEvent`] |
//! | [`dictation`] | `dictation.h`, `dictation.cpp` | [`dictation::Dictation`], [`dictation::DictationState`], [`dictation::DictationEvent`] |
//! | [`testing`] | — | [`testing::MemoryMediaFs`], [`testing::FakeEngine`], [`testing::FakeProber`], [`testing::FakeFileTransport`], [`testing::ScriptedWavEncoder`] |
//!
//! # What stays in the host
//!
//! * `mediaengine_qt.cpp` (`QMediaPlayer`, `QAudioOutput`, `QMediaDevices`, `QVideoSink`,
//!   `QAudioDecoder`) and `mediaengine_wasm.cpp` (DOM `<audio>`/`<video>` placement over canvas).
//! * `voicerecorder_qt.cpp` (`QAudioSource`, `QAudioBufferInput`, `QMediaRecorder`,
//!   `QMicrophonePermission`) and `voicerecorder_wasm.cpp` (`MediaRecorder`, `getUserMedia`).
//! * `mediaqml.h` (`QML_FOREIGN` registration and QML singleton wiring) and the QML views
//!   (`MediaEmbedTile`, `ContentMediaView`, `MediaNowPlaying`, `VoiceRecorderDialog`,
//!   `MediaSpeechSettings`).
//! * Worker thread ownership (`QThread` / Tauri background worker driving [`transcriber::TranscriberWorker`])
//!   and timer ticks (Windows cancelled-file retry timer, test-voice 100 ms timer, worker idle
//!   unload timer).
//!
//! # Differences from the C++
//!
//! * Playback positions, durations, and fragment bounds are `i64` milliseconds (`Option<i64>` for
//!   optional fragment start/end) instead of QML `double`; line numbers in [`transcriber::Placer`]
//!   are `Option<usize>` instead of `-1`-sentineled `int`.
//! * Video surfaces are opaque [`engine::SurfaceId`]s instead of `QObject *`; video posters are
//!   PNG byte buffers (`Option<Vec<u8>>`) instead of `QImage`; [`playback::MediaPlayback::info`]
//!   returns a typed [`playback::MediaInfoView`] instead of `QVariantMap`.
//! * Signals are typed event enums drained via `take_events()`; worker jobs are queued
//!   [`transcriber::WorkerCommand`]s executed by the host's worker thread; timers are state the
//!   host drives.
//! * `rate_text` and `format_data_size` use `QLocale::c()` formatting (dot decimal separator,
//!   traditional base-1024 byte units).
//! * Interface texts go through `brulion_tr::tr!` with the exact C++ contexts
//!   (`brulion::media::VoiceRecorder`, `brulion::media::Transcriber`, `brulion::media::Dictation`)
//!   and source strings so existing `.ts` catalog translations match verbatim.

#![forbid(unsafe_code)]

pub mod dictation;
pub mod engine;
pub mod host;
pub mod htmlmedia;
pub mod livetranscript;
pub mod playback;
pub mod recorder;
pub mod testing;
pub mod transcriber;

pub use dictation::{Dictation, DictationEvent, DictationState};
pub use engine::{
    EngineEvent, MediaEngine, MediaInfo, MediaProber, NoMediaEngine, NoMediaProber, ProberQueue,
    SurfaceId, VideoSize, decode_wav_bytes, decode_wav_only,
};
pub use host::{
    FileStat, InMemorySettings, MediaFs, SharedSettings, SpeechSettings, StdMediaFs,
    format_data_size, local_file_url,
};
pub use htmlmedia::{
    HtmlMediaChanges, HtmlMediaState, RecordingType, changes_between, duration_ms, error_text,
    has_picture, is_loading, is_playing, media_mime_type, position_ms, recording_type_of,
};
pub use livetranscript::{LiveEvent, LiveStatus, LiveTranscript};
pub use playback::{MediaInfoState, MediaInfoView, MediaPlayback, PlaybackEvent};
pub use recorder::{
    BackendEvent, NoRecorderBackend, OpenOptions, OpenedRecording, RecorderBackend, RecorderEvent,
    RecorderState, VoiceRecorder, WavEncoder, WavRecorderBackend, system_records, test_voice_chunk,
};
pub use transcriber::{
    LiveGuard, LiveHeard, LiveRequestId, LiveTicket, LiveWeak, ModelChoice, Transcriber,
    TranscriberEvent, TranscriberOptions, TranscriberWorker, WorkerCommand, WorkerJob,
    WorkerResult,
};
